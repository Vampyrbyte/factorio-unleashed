//! Phase 0 world drawing: chunk tiles in map colours, and entities as boxes.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

/// Chunks per atlas row; the atlas holds `ATLAS_SLOTS²` chunks of 32x32 texels.
const ATLAS_SLOTS: u32 = 64;
const CHUNK_TEXELS: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ChunkInstance {
    chunk: [i32; 2],
    slot: u32,
    _pad: u32,
}

/// An axis-aligned box in world space: `tile` + `min_offset` is its north-west corner (tiles).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BoxInstance {
    pub tile: [i32; 2],
    pub min_offset: [f32; 2],
    pub size: [f32; 2],
    /// Linear RGBA.
    pub colour: [f32; 4],
}

pub(crate) struct WorldPass {
    chunk_pipeline: wgpu::RenderPipeline,
    box_pipeline: wgpu::RenderPipeline,
    atlas: wgpu::Texture,
    atlas_bind_group: wgpu::BindGroup,
    slots: HashMap<(i32, i32), u32>,
    free_slots: Vec<u32>,
    chunk_instances: GrowBuffer,
    box_instances: GrowBuffer,
    chunks_dirty: bool,
    chunk_count: u32,
    box_count: u32,
}

/// A vertex buffer that grows as needed.
struct GrowBuffer {
    buffer: wgpu::Buffer,
    label: &'static str,
}

impl GrowBuffer {
    fn new(device: &wgpu::Device, label: &'static str) -> Self {
        Self { buffer: Self::make(device, label, 64 * 1024), label }
    }

    fn make(device: &wgpu::Device, label: &'static str, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        if data.len() as u64 > self.buffer.size() {
            self.buffer = Self::make(device, self.label, (data.len() as u64).next_power_of_two());
        }
        if !data.is_empty() {
            queue.write_buffer(&self.buffer, 0, data);
        }
    }
}

impl WorldPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        camera_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world"),
            source: wgpu::ShaderSource::Wgsl(include_str!("world.wgsl").into()),
        });
        let size = ATLAS_SLOTS * CHUNK_TEXELS;
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tile colour atlas"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tile colours"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tile atlas"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let atlas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile atlas"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chunks"),
            bind_group_layouts: &[Some(camera_layout), Some(&atlas_layout)],
            immediate_size: 0,
        });
        let box_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("boxes"),
            bind_group_layouts: &[Some(camera_layout)],
            immediate_size: 0,
        });

        let chunk_attrs = wgpu::vertex_attr_array![0 => Sint32x2, 1 => Uint32];
        let box_attrs = wgpu::vertex_attr_array![0 => Sint32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4];
        let pipeline =
            |label, layout: &wgpu::PipelineLayout, vs, fs, stride, attrs: &[wgpu::VertexAttribute], blend| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: stride,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: attrs,
                        })],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let chunk_pipeline = pipeline(
            "chunks",
            &chunk_layout,
            "vs_chunk",
            "fs_chunk",
            std::mem::size_of::<ChunkInstance>() as u64,
            &chunk_attrs,
            None,
        );
        let box_pipeline = pipeline(
            "boxes",
            &box_layout,
            "vs_box",
            "fs_box",
            std::mem::size_of::<BoxInstance>() as u64,
            &box_attrs,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );

        Self {
            chunk_pipeline,
            box_pipeline,
            atlas,
            atlas_bind_group,
            slots: HashMap::new(),
            free_slots: (0..ATLAS_SLOTS * ATLAS_SLOTS).rev().collect(),
            chunk_instances: GrowBuffer::new(device, "chunk instances"),
            box_instances: GrowBuffer::new(device, "box instances"),
            chunks_dirty: true,
            chunk_count: 0,
            box_count: 0,
        }
    }

    /// Uploads a chunk's tile colours: 32x32 sRGB RGBA texels, row by row (4096 bytes).
    pub(crate) fn set_chunk_tiles(&mut self, queue: &wgpu::Queue, chunk: (i32, i32), rgba: &[u8]) {
        assert_eq!(rgba.len(), (CHUNK_TEXELS * CHUNK_TEXELS * 4) as usize);
        let slot = match self.slots.get(&chunk) {
            Some(&s) => s,
            None => {
                let Some(s) = self.free_slots.pop() else {
                    log::warn!("tile atlas full; chunk {chunk:?} not drawn");
                    return;
                };
                self.slots.insert(chunk, s);
                self.chunks_dirty = true;
                s
            }
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: (slot % ATLAS_SLOTS) * CHUNK_TEXELS,
                    y: (slot / ATLAS_SLOTS) * CHUNK_TEXELS,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(CHUNK_TEXELS * 4), rows_per_image: None },
            wgpu::Extent3d { width: CHUNK_TEXELS, height: CHUNK_TEXELS, depth_or_array_layers: 1 },
        );
    }

    pub(crate) fn remove_chunk(&mut self, chunk: (i32, i32)) {
        if let Some(s) = self.slots.remove(&chunk) {
            self.free_slots.push(s);
            self.chunks_dirty = true;
        }
    }

    pub(crate) fn clear_chunks(&mut self) {
        self.free_slots.extend(self.slots.drain().map(|(_, s)| s));
        self.chunks_dirty = true;
    }

    pub(crate) fn has_chunks(&self) -> bool {
        !self.slots.is_empty()
    }

    pub(crate) fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, boxes: &[BoxInstance]) {
        if self.chunks_dirty {
            let instances: Vec<ChunkInstance> =
                self.slots.iter().map(|(&(cx, cy), &slot)| ChunkInstance { chunk: [cx, cy], slot, _pad: 0 }).collect();
            self.chunk_instances.write(device, queue, bytemuck::cast_slice(&instances));
            self.chunk_count = instances.len() as u32;
            self.chunks_dirty = false;
        }
        self.box_instances.write(device, queue, bytemuck::cast_slice(boxes));
        self.box_count = boxes.len() as u32;
    }

    pub(crate) fn draw_chunks(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        if self.chunk_count > 0 {
            pass.set_pipeline(&self.chunk_pipeline);
            pass.set_bind_group(0, camera, &[]);
            pass.set_bind_group(1, &self.atlas_bind_group, &[]);
            pass.set_vertex_buffer(0, self.chunk_instances.buffer.slice(..));
            pass.draw(0..6, 0..self.chunk_count);
        }
    }

    pub(crate) fn draw_boxes(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        if self.box_count > 0 {
            pass.set_pipeline(&self.box_pipeline);
            pass.set_bind_group(0, camera, &[]);
            pass.set_vertex_buffer(0, self.box_instances.buffer.slice(..));
            pass.draw(0..6, 0..self.box_count);
        }
    }
}
