//! The overlay: a picture laid over the finished frame, with the frame under it darkened first (the
//! death screen). Drawn through the frame's non-sRGB view, so the picture's values are display values.

use crate::Overlay;

/// The uniform the shader reads: the picture's corner, the dim and padding to 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    at: [f32; 2],
    dim: f32,
    _pad: f32,
}

pub(crate) struct OverlayPass {
    dim_pipeline: wgpu::RenderPipeline,
    picture_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    /// The picture's bind group while one is set; None draws nothing.
    picture: Option<wgpu::BindGroup>,
}

impl OverlayPass {
    /// `format`: the frame's format without its sRGB suffix (the pass writes display values).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("overlay"),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // The colour is blended over the frame; its alpha stays (the frame is opaque).
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent::OVER,
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            dim_pipeline: pipeline("fs_dim"),
            picture_pipeline: pipeline("fs_picture"),
            layout,
            params,
            picture: None,
        }
    }

    /// Whether a picture is set (so the pass has something to draw).
    pub(crate) fn is_set(&self) -> bool {
        self.picture.is_some()
    }

    /// Sets the overlay's picture and dim (or none). A picture whose bytes don't match its size is
    /// logged and taken as none.
    pub(crate) fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, overlay: Option<&Overlay>) {
        let Some(overlay) = overlay else {
            self.picture = None;
            return;
        };
        let (w, h) = overlay.size;
        if w == 0 || h == 0 || overlay.rgba.len() != w as usize * h as usize * 4 {
            log::warn!(
                "overlay: a {w} x {h} picture needs {} bytes, not {}",
                w as usize * h as usize * 4,
                overlay.rgba.len()
            );
            self.picture = None;
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("overlay picture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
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
            &overlay.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        let params =
            Params { at: [overlay.at.0 as f32, overlay.at.1 as f32], dim: overlay.dim.clamp(0.0, 1.0), _pad: 0.0 };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        self.picture = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: self.params.as_entire_binding() },
            ],
        }));
    }

    /// Darkens the frame and lays the picture over it, in `target` (the frame's non-sRGB view). Nothing
    /// when no picture is set.
    pub(crate) fn apply(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let Some(bind_group) = &self.picture else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_pipeline(&self.dim_pipeline);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.picture_pipeline);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    /// The overlay shader parses as WGSL and validates: a shader error would only show at run time in wgpu.
    #[test]
    fn overlay_shader_validates() {
        let source = include_str!("overlay.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("overlay.wgsl: {e}"));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("overlay.wgsl: {e:?}"));
    }
}
