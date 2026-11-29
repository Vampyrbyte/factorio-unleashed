//! Night lighting: the frame is multiplied by the night tint, lifted to full colour where lights
//! fell. Lights go into a frame-sized buffer first (added up, see [`crate::sprite_pass::SPRITE_LIGHT`]),
//! then the buffer lifts the tint once, as the shadow buffer darkens the frame once.

use crate::sprite_pass::LIGHT_FORMAT;

pub(crate) struct LightPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The tint, as `[r, g, b, 0]`.
    uniform: wgpu::Buffer,
    /// The light buffer and its bind group, at the frame's size (made on first use).
    buffer: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl LightPass {
    /// `format`: the frame's format without its sRGB suffix (the tint is on display values).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lighting"),
            source: wgpu::ShaderSource::Wgsl(include_str!("light.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light buffer"),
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
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lighting tint"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lighting"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The frame times the output: the tint's factor multiplies what's there; alpha is kept.
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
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
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(multiply),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout, uniform, buffer: None }
    }

    /// The light buffer, (re)made at `size` when it isn't that size already.
    pub(crate) fn buffer(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::Texture {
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
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("light buffer"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: self.uniform.as_entire_binding() },
                ],
            });
            self.buffer = Some((texture, bind_group));
        }
        &self.buffer.as_ref().expect("just made").0
    }

    /// Sets the night tint (`[1, 1, 1]` for none) that [`LightPass::apply`] lifts.
    pub(crate) fn set_tint(&self, queue: &wgpu::Queue, tint: [f32; 3]) {
        let data: [f32; 4] = [tint[0], tint[1], tint[2], 0.0];
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&data));
    }

    /// Multiplies the frame by the tint, lifted by the light buffer (filled this frame, after
    /// [`LightPass::buffer`]).
    pub(crate) fn apply(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, bind_group)) = &self.buffer else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
