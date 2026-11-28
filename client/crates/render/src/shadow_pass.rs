//! Shadows as the game composites them: every shadow sprite goes into a frame-sized buffer of
//! coverage first (max-blended, so overlaps don't add up), then the buffer darkens the frame once,
//! over the terrain and ground entities and under everything else.

use crate::sprite_pass::SHADOW_FORMAT;

pub(crate) struct ShadowPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The shadow buffer and its bind group, at the frame's size (made on first use).
    buffer: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl ShadowPass {
    /// `format`: the frame's format without its sRGB suffix (the darkening is on display values).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadows"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shadow.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow buffer"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadows"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadows"),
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
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout, buffer: None }
    }

    /// The shadow buffer, (re)made at `size` when it isn't that size already.
    pub(crate) fn buffer(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::Texture {
        if !self.buffer.as_ref().is_some_and(|(t, _)| (t.width(), t.height()) == size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow buffer"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SHADOW_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow buffer"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            self.buffer = Some((texture, bind_group));
        }
        &self.buffer.as_ref().expect("just made").0
    }

    /// Darkens the frame by the shadow buffer (filled this frame, after [`ShadowPass::buffer`]).
    pub(crate) fn apply(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, bind_group)) = &self.buffer else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
