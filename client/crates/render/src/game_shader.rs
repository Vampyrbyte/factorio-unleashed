//! Running the game's own shaders (converted by `unleashed_assets::shaders`): a pipeline built
//! from a vertex and fragment pair's reflected interface, with no knowledge of any particular
//! shader. Uniform-block members are set by name, vertices are packed by attribute name, and
//! textures, samplers and storage buffers are bound by the names the shader uses.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use naga::{ImageClass, ScalarKind, TypeInner, VectorSize};
use unleashed_assets::shaders::{BindingKind, Compiled};

/// One uniform block, kept on the CPU and uploaded before drawing.
struct Block {
    binding: u32,
    buffer: wgpu::Buffer,
    data: Vec<u8>,
    /// Member name: (offset, scalar kind, component count).
    members: HashMap<String, (usize, ScalarKind, usize)>,
    dirty: bool,
}

/// A vertex attribute: name, byte offset, scalar kind, components.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub offset: usize,
    pub kind: ScalarKind,
    pub components: usize,
}

/// What can be bound by name.
pub enum Resource<'a> {
    Texture(&'a wgpu::TextureView),
    Sampler(&'a wgpu::Sampler),
    Buffer(&'a wgpu::Buffer),
}

pub struct GameProgram {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    blocks: Vec<Block>,
    /// Binding number to (name, kind), for everything but uniform blocks.
    others: Vec<(u32, String, BindingKind)>,
    pub attributes: Vec<Attribute>,
    pub stride: usize,
}

fn components(inner: &TypeInner) -> Option<(ScalarKind, usize)> {
    let size = |s: VectorSize| s as usize;
    Some(match inner {
        TypeInner::Scalar(s) => (s.kind, 1),
        TypeInner::Vector { size: n, scalar } => (scalar.kind, size(*n)),
        TypeInner::Matrix { columns, rows, scalar } => {
            // std140: every column takes four components.
            let _ = rows;
            (scalar.kind, size(*columns) * 4)
        }
        _ => return None,
    })
}

fn vertex_format(kind: ScalarKind, n: usize) -> Result<wgpu::VertexFormat> {
    use wgpu::VertexFormat::*;
    Ok(match (kind, n) {
        (ScalarKind::Float, 1) => Float32,
        (ScalarKind::Float, 2) => Float32x2,
        (ScalarKind::Float, 3) => Float32x3,
        (ScalarKind::Float, 4) => Float32x4,
        (ScalarKind::Uint, 1) => Uint32,
        (ScalarKind::Uint, 2) => Uint32x2,
        (ScalarKind::Uint, 3) => Uint32x3,
        (ScalarKind::Uint, 4) => Uint32x4,
        (ScalarKind::Sint, 1) => Sint32,
        (ScalarKind::Sint, 2) => Sint32x2,
        (ScalarKind::Sint, 3) => Sint32x3,
        (ScalarKind::Sint, 4) => Sint32x4,
        _ => bail!("no vertex format for {n} x {kind:?}"),
    })
}

/// A global's type by binding number, in either stage's module.
fn global_type(c: &Compiled, binding: u32) -> Option<&TypeInner> {
    c.module
        .global_variables
        .iter()
        .find(|(_, g)| g.binding.as_ref().is_some_and(|b| b.group == 0 && b.binding == binding))
        .map(|(_, g)| &c.module.types[g.ty].inner)
}

impl GameProgram {
    /// Builds the pipeline for a converted pair. `targets` are the fragment outputs' targets in
    /// location order (`None` discards one).
    pub fn new(
        device: &wgpu::Device,
        label: &str,
        vert: &Compiled,
        frag: &Compiled,
        targets: &[Option<wgpu::ColorTargetState>],
    ) -> Result<Self> {
        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let mut entries = Vec::new();
        let mut blocks = Vec::new();
        let mut others = Vec::new();
        for c in [vert, frag] {
            for b in &c.interface.bindings {
                let inner = global_type(c, b.binding).with_context(|| format!("{}: no global at binding", b.name))?;
                let ty = match (&b.kind, inner) {
                    (BindingKind::UniformBlock { .. }, TypeInner::Struct { members, span }) => {
                        let mut m = HashMap::new();
                        for member in members {
                            let Some(name) = &member.name else { continue };
                            if let Some((kind, n)) = components(&c.module.types[member.ty].inner) {
                                m.insert(name.clone(), (member.offset as usize, kind, n));
                            }
                            if let TypeInner::Array { base, size: naga::ArraySize::Constant(len), stride: 16 } =
                                &c.module.types[member.ty].inner
                                && let Some((kind, 4)) = components(&c.module.types[*base].inner)
                            {
                                m.insert(name.clone(), (member.offset as usize, kind, 4 * len.get() as usize));
                            }
                        }
                        let size = (*span as usize).max(16);
                        blocks.push(Block {
                            binding: b.binding,
                            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                                label: Some(&b.name),
                                size: size as u64,
                                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                                mapped_at_creation: false,
                            }),
                            data: vec![0; size],
                            members: m,
                            dirty: true,
                        });
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        }
                    }
                    (BindingKind::Texture { .. }, TypeInner::Image { dim, arrayed, class }) => {
                        let sample_type = match class {
                            ImageClass::Sampled { kind: ScalarKind::Uint, .. } => wgpu::TextureSampleType::Uint,
                            ImageClass::Sampled { kind: ScalarKind::Sint, .. } => wgpu::TextureSampleType::Sint,
                            ImageClass::Depth { .. } => wgpu::TextureSampleType::Depth,
                            _ => wgpu::TextureSampleType::Float { filterable: true },
                        };
                        let view_dimension = match (dim, arrayed) {
                            (naga::ImageDimension::D1, _) => wgpu::TextureViewDimension::D1,
                            (naga::ImageDimension::D2, false) => wgpu::TextureViewDimension::D2,
                            (naga::ImageDimension::D2, true) => wgpu::TextureViewDimension::D2Array,
                            (naga::ImageDimension::D3, _) => wgpu::TextureViewDimension::D3,
                            (naga::ImageDimension::Cube, false) => wgpu::TextureViewDimension::Cube,
                            (naga::ImageDimension::Cube, true) => wgpu::TextureViewDimension::CubeArray,
                        };
                        others.push((b.binding, b.name.clone(), b.kind.clone()));
                        wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false }
                    }
                    (BindingKind::Sampler { comparison }, _) => {
                        others.push((b.binding, b.name.clone(), b.kind.clone()));
                        wgpu::BindingType::Sampler(if *comparison {
                            wgpu::SamplerBindingType::Comparison
                        } else {
                            wgpu::SamplerBindingType::Filtering
                        })
                    }
                    (BindingKind::TexelBuffer { .. }, _) => {
                        others.push((b.binding, b.name.clone(), b.kind.clone()));
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        }
                    }
                    (kind, _) => bail!("{}: {kind:?} doesn't match its type", b.name),
                };
                entries.push(wgpu::BindGroupLayoutEntry { binding: b.binding, visibility: both, ty, count: None });
            }
        }
        let layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries });

        // Vertex attributes in location order, packed tightly.
        let ep = vert.module.entry_points.first().context("vertex shader without an entry point")?;
        let mut located = Vec::new();
        for arg in &ep.function.arguments {
            let Some(naga::Binding::Location { location, .. }) = arg.binding else { continue };
            let (kind, n) = components(&vert.module.types[arg.ty].inner).context("vertex input type")?;
            located.push((location, arg.name.clone().unwrap_or_default(), kind, n));
        }
        located.sort_by_key(|a| a.0);
        let mut attributes = Vec::new();
        let mut attrs = Vec::new();
        let mut offset = 0;
        for (location, name, kind, n) in located {
            attrs.push(wgpu::VertexAttribute {
                format: vertex_format(kind, n)?,
                offset: offset as u64,
                shader_location: location,
            });
            attributes.push(Attribute { name, offset, kind, components: n });
            offset += 4 * n;
        }
        let stride = offset;

        let module = |c: &Compiled, l: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(l),
                source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(c.module.clone())),
            })
        };
        let vs = module(vert, label);
        let fs = module(frag, label);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vs,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: stride as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &fs,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Self { pipeline, layout, blocks, others, attributes, stride })
    }

    /// Sets a uniform-block member by name (any block). Values are converted to the member's
    /// scalar kind; extra values are ignored, missing ones left as they were. False when no block
    /// has the member.
    pub fn set(&mut self, member: &str, values: &[f64]) -> bool {
        for b in &mut self.blocks {
            let Some(&(offset, kind, n)) = b.members.get(member) else { continue };
            for (k, v) in values.iter().take(n).enumerate() {
                let bytes = match kind {
                    ScalarKind::Uint => (*v as u32).to_le_bytes(),
                    ScalarKind::Sint => (*v as i32).to_le_bytes(),
                    ScalarKind::Bool => ((*v != 0.0) as u32).to_le_bytes(),
                    _ => (*v as f32).to_le_bytes(),
                };
                b.data[offset + 4 * k..offset + 4 * k + 4].copy_from_slice(&bytes);
            }
            b.dirty = true;
            return true;
        }
        false
    }

    /// Every uniform-block member name, for reports.
    pub fn members(&self) -> Vec<&str> {
        self.blocks.iter().flat_map(|b| b.members.keys().map(String::as_str)).collect()
    }

    /// Appends one vertex: values by attribute name, converted to its kind; unnamed ones are zero.
    pub fn push_vertex(&self, values: &[(&str, &[f64])], out: &mut Vec<u8>) {
        let start = out.len();
        out.resize(start + self.stride, 0);
        for a in &self.attributes {
            let Some((_, v)) = values.iter().find(|(n, _)| *n == a.name) else { continue };
            for (k, x) in v.iter().take(a.components).enumerate() {
                let bytes = match a.kind {
                    ScalarKind::Uint => (*x as u32).to_le_bytes(),
                    ScalarKind::Sint => (*x as i32).to_le_bytes(),
                    _ => (*x as f32).to_le_bytes(),
                };
                let at = start + a.offset + 4 * k;
                out[at..at + 4].copy_from_slice(&bytes);
            }
        }
    }

    /// Uploads changed uniforms (the bind group refers to the same buffers, so it stays valid).
    pub fn upload(&mut self, queue: &wgpu::Queue) {
        for b in &mut self.blocks {
            if b.dirty {
                queue.write_buffer(&b.buffer, 0, &b.data);
                b.dirty = false;
            }
        }
    }

    /// Uploads changed uniforms and binds everything; `resources` by the shader's names (a split
    /// sampler's texture and sampler share one name: give both).
    pub fn bind_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        textures: &HashMap<&str, &wgpu::TextureView>,
        samplers: &HashMap<&str, &wgpu::Sampler>,
        buffers: &HashMap<&str, &wgpu::Buffer>,
    ) -> Result<wgpu::BindGroup> {
        self.upload(queue);
        let mut entries: Vec<wgpu::BindGroupEntry> = self
            .blocks
            .iter()
            .map(|b| wgpu::BindGroupEntry { binding: b.binding, resource: b.buffer.as_entire_binding() })
            .collect();
        for (binding, name, kind) in &self.others {
            let resource = match kind {
                BindingKind::Texture { .. } => wgpu::BindingResource::TextureView(
                    textures.get(name.as_str()).with_context(|| format!("no texture {name}"))?,
                ),
                BindingKind::Sampler { .. } => wgpu::BindingResource::Sampler(
                    samplers.get(name.as_str()).with_context(|| format!("no sampler {name}"))?,
                ),
                BindingKind::TexelBuffer { .. } => {
                    buffers.get(name.as_str()).with_context(|| format!("no buffer {name}"))?.as_entire_binding()
                }
                BindingKind::UniformBlock { .. } => continue,
            };
            entries.push(wgpu::BindGroupEntry { binding: *binding, resource });
        }
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &entries,
        }))
    }

    pub fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }
}
