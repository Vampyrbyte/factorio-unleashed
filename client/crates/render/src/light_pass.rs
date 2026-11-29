//! Night lighting. At night the frame is drawn into a night scene texture, then one pass writes the
//! frame from it: each pixel goes through the night colour table (by the table's weight at the time
//! of day), is multiplied by the darkness when there's no table, and is lifted back towards its
//! colour where lights fell. Lights go into a frame-sized buffer first (added up, see
//! [`crate::sprite_pass::SPRITE_LIGHT`]), in display values, as the shadows darken the frame once.

use crate::Lighting;
use crate::sprite_pass::LIGHT_FORMAT;

/// The night colour table's side in texels: 16 steps of each channel, as the game's table.
const TABLE_SIDE: u32 = 16;

pub(crate) struct LightPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The night colour table (16 x 16 x 16 texels, display values) and its view.
    table: (wgpu::Texture, wgpu::TextureView),
    /// The lighting's weights, as `[lut_weight, grey, 0, 0]`.
    uniform: wgpu::Buffer,
    /// The light buffer and its view, at the frame's size (made on first use).
    buffer: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The night scene and its non-sRGB view, at the frame's size (made on first use).
    scene: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The bind group over the buffer, scene and table; `None` when one of them has changed since
    /// it was made.
    bind_group: Option<wgpu::BindGroup>,
}

impl LightPass {
    /// `format`: the frame's format without its sRGB suffix (the final pass writes display values).
    /// The table starts as the identity, so the night colours are the scene's own.
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lighting"),
            source: wgpu::ShaderSource::Wgsl(include_str!("light.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("night lighting"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("night table"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let table = make_table(device, queue, &identity_texels());
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lighting weights"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lighting"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The pass writes every pixel of the frame, so it doesn't blend.
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lighting"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout, sampler, table, uniform, buffer: None, scene: None, bind_group: None }
    }

    /// Replaces the night colour table with `texels` (16 x 16 x 16 RGBA8 texels, x = red fastest,
    /// then green, then blue; see `lut_texels` in `lib.rs`).
    pub(crate) fn set_lut(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, texels: &[u8]) {
        self.table = make_table(device, queue, texels);
        self.bind_group = None;
    }

    /// The night scene texture at `size`, in the frame's (sRGB) `format`, (re)made when needed.
    /// The frame is drawn into it through its sRGB and non-sRGB views.
    pub(crate) fn scene(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        if !self.scene.as_ref().is_some_and(|(t, _)| (t.width(), t.height()) == size && t.format() == format) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("night scene"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[format.remove_srgb_suffix()],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(format.remove_srgb_suffix()),
                ..Default::default()
            });
            self.scene = Some((texture, view));
            self.bind_group = None;
        }
        self.scene.as_ref().expect("just made").0.clone()
    }

    /// The light buffer, (re)made at `size` when it isn't that size already.
    pub(crate) fn buffer(&mut self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::Texture {
        if !self.buffer.as_ref().is_some_and(|(t, _)| (t.width(), t.height()) == size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("light buffer"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: LIGHT_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.buffer = Some((texture, view));
            self.bind_group = None;
        }
        self.buffer.as_ref().expect("just made").0.clone()
    }

    /// Sets the lighting that [`LightPass::apply`] uses.
    pub(crate) fn set_params(&self, queue: &wgpu::Queue, lighting: Lighting) {
        let data: [f32; 4] = [lighting.lut_weight, lighting.grey, 0.0, 0.0];
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&data));
    }

    /// Writes the frame from the night scene, through the table and the darkness, lifted by the
    /// light buffer (filled this frame, after [`LightPass::buffer`]). Does nothing until both the
    /// buffer and the scene exist.
    pub(crate) fn apply(&mut self, device: &wgpu::Device, pass: &mut wgpu::RenderPass<'_>) {
        let (Some((_, light)), Some((_, scene))) = (&self.buffer, &self.scene) else { return };
        let bind_group = self.bind_group.get_or_insert_with(|| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("night lighting"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(light) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(scene) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.table.1) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: self.uniform.as_entire_binding() },
                ],
            })
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &*bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Uploads texels (16 x 16 x 16 RGBA8, x = red fastest, then green, then blue) to a 3D texture.
fn make_table(device: &wgpu::Device, queue: &wgpu::Queue, texels: &[u8]) -> (wgpu::Texture, wgpu::TextureView) {
    debug_assert_eq!(texels.len(), (TABLE_SIDE * TABLE_SIDE * TABLE_SIDE * 4) as usize);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("night table"),
        size: wgpu::Extent3d { width: TABLE_SIDE, height: TABLE_SIDE, depth_or_array_layers: TABLE_SIDE },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        // Display values, not sRGB: the table is applied to the scene's display colours.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(TABLE_SIDE * 4),
            rows_per_image: Some(TABLE_SIDE),
        },
        wgpu::Extent3d { width: TABLE_SIDE, height: TABLE_SIDE, depth_or_array_layers: TABLE_SIDE },
    );
    let view = texture.create_view(&Default::default());
    (texture, view)
}

/// The identity table: each texel is its own input colour.
fn identity_texels() -> Vec<u8> {
    let mut texels = Vec::with_capacity((TABLE_SIDE * TABLE_SIDE * TABLE_SIDE * 4) as usize);
    for b in 0..TABLE_SIDE {
        for g in 0..TABLE_SIDE {
            for r in 0..TABLE_SIDE {
                texels.extend_from_slice(&[(r * 17) as u8, (g * 17) as u8, (b * 17) as u8, 255]);
            }
        }
    }
    texels
}
