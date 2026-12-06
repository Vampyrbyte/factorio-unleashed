//! Ghosts as a layer: every ghost piece goes into a frame-sized buffer first, premultiplied and
//! blended over each other, then the buffer is laid over the frame once, translucent. Pieces that
//! overlap (a machine's layers, a belt's frames) don't darken each other.

pub(crate) struct GhostPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The format of the frame (and so of the buffer).
    format: wgpu::TextureFormat,
    /// The ghost buffer and its bind group, at the frame's size (made on first use).
    buffer: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl GhostPass {
    /// `format`: the frame's format; the buffer has it too, and the layer is blended in its linear light.
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ghosts"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ghost.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ghost buffer"),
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
            label: Some("ghosts"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ghosts"),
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
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout, format, buffer: None }
    }

    /// The ghost buffer, (re)made at `size` when it isn't that size already.
    pub(crate) fn buffer(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::Texture {
        if !self.buffer.as_ref().is_some_and(|(t, _)| (t.width(), t.height()) == size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ghost buffer"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ghost buffer"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            self.buffer = Some((texture, bind_group));
        }
        &self.buffer.as_ref().expect("just made").0
    }

    /// Lays the ghost buffer over the frame (filled this frame, after [`GhostPass::buffer`]).
    pub(crate) fn apply(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, bind_group)) = &self.buffer else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    /// The ghost shaders parse as WGSL and validate: a shader error would only show at run time in wgpu.
    #[test]
    fn ghost_and_sprite_shaders_validate() {
        for (name, source) in [("ghost.wgsl", include_str!("ghost.wgsl")), ("sprite.wgsl", include_str!("sprite.wgsl"))]
        {
            let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{name}: {e}"));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
