//! The interface's pictures: textured rectangles in window pixels, drawn in the order given over the lit scene
//! and under the overlay, through the frame's non-sRGB view (so the values are display values). Their atlas is
//! its own: square pages of `PAGE` pixels, Rgba8Unorm (the colours are not decoded), linear filtering, each
//! picture extruded by a pixel as the sprites are.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};

use crate::sprite_pass::{PAD, Page, extrude};

/// A page of the interface atlas, in pixels (the sprite atlas's pages are 4096).
const PAGE: u32 = 2048;

/// Where a picture sits in the interface atlas: its layer and its texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRegion {
    pub layer: u32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}

/// One rectangle to draw: its top left corner and size in the window's pixels, the part of the atlas its
/// picture is in, and a tint multiplied with the picture (straight alpha).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiQuad {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub region: UiRegion,
    pub tint: [f32; 4],
    /// Turns the picture's colours round (`1 - rgb`, alpha kept) before the tint: a shortcut that can't be used.
    pub invert: bool,
    /// The turn: an angle in radians (clockwise on the screen) and the window point it turns round. `[0.0; 3]` is no
    /// turn.
    pub turn: [f32; 3],
}

/// One quad as the vertex buffer holds it (one instance per quad).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct UiInstance {
    at: [f32; 2],
    size: [f32; 2],
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    layer: u32,
    tint: [f32; 4],
    invert: f32,
    turn: [f32; 3],
}

/// The window's size, for the shader's pixels to clip space (padded to 16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Screen {
    size: [f32; 2],
    _pad: [f32; 2],
}

const ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x2,
    3 => Float32x2,
    4 => Uint32,
    5 => Float32x4,
    6 => Float32,
    7 => Float32x3,
];

pub(crate) struct UiPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    pages: Vec<Page>,
    max_layers: u32,
    screen: wgpu::Buffer,
    instances: wgpu::Buffer,
    /// How many quads the last [`UiPass::set`] gave.
    count: u32,
}

fn make_texture(device: &wgpu::Device, layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("interface atlas"),
        size: wgpu::Extent3d { width: PAGE, height: PAGE, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
    sampler: &wgpu::Sampler,
    screen: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("interface atlas"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: screen.as_entire_binding() },
        ],
    })
}

impl UiPass {
    /// `format`: the frame's format without its sRGB suffix (the pass writes display values).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("interface"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("interface"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
            label: Some("interface"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("interface"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ATTRIBUTES,
                })],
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
                    // Ordinary alpha over the frame. The frame's alpha stays, as the overlay's does.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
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
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("interface"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("interface screen"),
            size: std::mem::size_of::<Screen>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = make_texture(device, 1);
        let bind_group = make_bind_group(device, &layout, &texture, &sampler, &screen);
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("interface quads"),
            size: 256,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            texture,
            bind_group,
            pages: vec![Page::default()],
            max_layers: device.limits().max_texture_array_layers,
            screen,
            instances,
            count: 0,
        }
    }

    /// Doubles the atlas's layers (up to the device's limit), copying what's there. False when it can't grow.
    fn grow(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let old = self.pages.len() as u32;
        let new = (old * 2).min(self.max_layers);
        if new <= old {
            return false;
        }
        let texture = make_texture(device, new);
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("interface grow") });
        encoder.copy_texture_to_texture(
            self.texture.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d { width: PAGE, height: PAGE, depth_or_array_layers: old },
        );
        queue.submit([encoder.finish()]);
        self.texture = texture;
        self.bind_group = make_bind_group(device, &self.layout, &self.texture, &self.sampler, &self.screen);
        self.pages.resize_with(new as usize, Page::default);
        log::info!("interface atlas grown to {new} pages of {PAGE}x{PAGE}");
        true
    }

    /// Adds a picture's straight-alpha sRGB RGBA8 pixels (`w` by `h`) to the atlas, on the first page with room
    /// (a new page when all are full). None for an empty picture, one too big for a page, bytes that don't match
    /// its size, or no room left on the device.
    pub(crate) fn add(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> Option<UiRegion> {
        let (pw, ph) = (w + 2 * PAD, h + 2 * PAD);
        if w == 0 || h == 0 || pw > PAGE || ph > PAGE || rgba.len() != (w * h * 4) as usize {
            return None;
        }
        let (layer, (x, y)) = loop {
            if let Some(found) =
                self.pages.iter_mut().enumerate().find_map(|(i, p)| p.place(PAGE, pw, ph).map(|at| (i, at)))
            {
                break found;
            }
            if !self.grow(device, queue) {
                return None;
            }
        };
        let padded = extrude(rgba, w, h);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: layer as u32 },
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pw * 4), rows_per_image: None },
            wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        );
        let p = PAGE as f32;
        Some(UiRegion {
            layer: layer as u32,
            uv_min: [(x + PAD) as f32 / p, (y + PAD) as f32 / p],
            uv_max: [(x + PAD + w) as f32 / p, (y + PAD + h) as f32 / p],
        })
    }

    /// Sets the quads to draw from now on, in the order given. An empty list draws nothing.
    pub(crate) fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, quads: &[UiQuad]) {
        let instances: Vec<UiInstance> = quads
            .iter()
            .map(|q| UiInstance {
                at: q.at,
                size: q.size,
                uv_min: q.region.uv_min,
                uv_max: q.region.uv_max,
                layer: q.region.layer,
                tint: q.tint,
                invert: if q.invert { 1.0 } else { 0.0 },
                turn: q.turn,
            })
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("interface quads"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.instances, 0, bytes);
        }
        self.count = instances.len() as u32;
    }

    /// Writes the window's size, for the quads' positions. Once a frame, before the first [`UiPass::draw`].
    pub(crate) fn write_screen(&self, queue: &wgpu::Queue, size: (u32, u32)) {
        let screen = Screen { size: [size.0 as f32, size.1 as f32], _pad: [0.0; 2] };
        queue.write_buffer(&self.screen, 0, bytemuck::bytes_of(&screen));
    }

    /// How many quads the last [`UiPass::set`] gave.
    pub(crate) fn len(&self) -> u32 {
        self.count
    }

    /// Draws the quads in `range` (instance indices, in the order set) into `target` (the frame's non-sRGB
    /// view). Nothing when none. [`UiPass::write_screen`] must have been called this frame.
    pub(crate) fn draw(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, range: Range<u32>) {
        let range = range.start..range.end.min(self.count);
        if range.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("interface"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..6, range);
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec2;

    use super::*;
    use crate::{Lighting, Renderer, SpriteInstance, View};

    /// The interface shader parses as WGSL and validates: a shader error would only show at run time in wgpu.
    #[test]
    fn ui_shader_validates() {
        let source = include_str!("ui.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("ui.wgsl: {e}"));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("ui.wgsl: {e:?}"));
    }

    #[test]
    fn extrusion_repeats_the_edges_by_a_pixel() {
        // A 2 x 1 picture: A then B. Each row becomes A A B B.
        let (a, b) = ([1, 2, 3, 4], [5, 6, 7, 8]);
        let padded = extrude(&[a, b].concat(), 2, 1);
        assert_eq!(padded.len(), 4 * 3 * 4);
        for row in padded.chunks(16) {
            assert_eq!(row, [a, a, b, b].concat());
        }
    }

    #[test]
    fn a_page_is_full_when_the_next_picture_does_not_fit() {
        let mut page = Page::default();
        assert_eq!(page.place(PAGE, 2002, 2002), Some((0, 0)));
        assert_eq!(page.place(PAGE, 2002, 2002), None, "a second one is for a new page");
        assert_eq!(page.place(PAGE, PAGE + 1, 1), None, "wider than a page");
    }

    /// A white 64 x 64 capture's frame: a white sprite over the whole view, as the overlay's tests use.
    fn white(renderer: &mut Renderer) -> (View, SpriteInstance) {
        let region = renderer.add_sprite(1, 1, &[255, 255, 255, 255]).expect("room in the atlas");
        let sprite = SpriteInstance {
            tile: [-1, -1],
            size: [2.0, 2.0],
            uv_min: region.uv_min,
            uv_max: region.uv_max,
            layer: region.layer,
            tint: [1.0; 4],
            ..Default::default()
        };
        (View { centre: DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 }, sprite)
    }

    /// A 16 x 16 picture: its left half `left`, its right half `right`.
    fn halves(renderer: &mut Renderer, left: [u8; 4], right: [u8; 4]) -> UiRegion {
        let rgba: Vec<u8> = (0..16 * 16).flat_map(|i| if i % 16 < 8 { left } else { right }).collect();
        renderer.add_ui_picture(16, 16, &rgba).expect("room in the atlas")
    }

    /// A quad of the 16 x 16 picture at (8, 8).
    fn quad_at(region: UiRegion, x: f32, y: f32) -> UiQuad {
        UiQuad { at: [x, y], size: [16.0, 16.0], region, tint: [1.0; 4], invert: false, turn: [0.0; 3] }
    }

    /// Checks a quad of a half-red, half-clear picture at (8, 8) over a white 64 x 64 capture: the red half is
    /// exact, the clear half and everything else is the capture's own colour.
    fn check_quad(renderer: &mut Renderer) {
        let (view, sprite) = white(renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let region = halves(renderer, [200, 10, 30, 255], [0, 0, 0, 0]);
        renderer.set_ui(&[quad_at(region, 8.0, 8.0)]);
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        for (i, px) in over.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 64, i / 64);
            let red = (8..16).contains(&x) && (8..24).contains(&y);
            let want = if red { [200, 10, 30] } else { [base[i * 4], base[i * 4 + 1], base[i * 4 + 2]] };
            assert_eq!(px[..3], want, "the pixel at ({x}, {y})");
            assert_eq!(px[3], base[i * 4 + 3], "the alpha at ({x}, {y})");
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_quad_is_drawn_exactly_where_it_is() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        check_quad(&mut renderer);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn an_inverted_quad_turns_its_colours_round_and_keeps_its_alpha() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let region = halves(&mut renderer, [200, 10, 30, 255], [0, 0, 0, 0]);
        let mut quad = quad_at(region, 8.0, 8.0);
        quad.invert = true;
        renderer.set_ui(&[quad]);
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        // The red half is 1 - rgb: about (55, 245, 225); the clear half is the capture's own colour.
        let i = (10 * 64 + 10) * 4;
        for c in 0..3 {
            let want = [55i32, 245, 225][c];
            assert!((i32::from(over[i + c]) - want).abs() <= 1, "channel {c} of the inverted red: {}", over[i + c]);
        }
        let clear = (10 * 64 + 20) * 4;
        assert_eq!(over[clear..clear + 4], base[clear..clear + 4], "the clear half is not drawn");
        renderer.set_ui(&[]);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_turned_quad_turns_round_its_point() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let region = halves(&mut renderer, [200, 10, 30, 255], [0, 0, 0, 0]);
        // The quad of (8, 8) to (24, 24) turned a quarter clockwise round its middle: its red left half is now the
        // top half, rows 8 to 15, and the clear half the bottom.
        let mut quad = quad_at(region, 8.0, 8.0);
        quad.turn = [std::f32::consts::FRAC_PI_2, 16.0, 16.0];
        renderer.set_ui(&[quad]);
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        let pixel = |c: &[u8], x: usize, y: usize| c[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3].to_vec();
        assert_eq!(pixel(&over, 12, 10), [200, 10, 30], "the red half is on top");
        assert_eq!(pixel(&over, 20, 12), [200, 10, 30], "across the top");
        assert_eq!(pixel(&over, 12, 20), pixel(&base, 12, 20), "the clear half is at the bottom");
        assert_eq!(pixel(&over, 20, 20), pixel(&base, 20, 20), "and across it");
        renderer.set_ui(&[]);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn quads_are_drawn_the_same_at_night() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        // A table that changes every colour to black: the scene goes black, the interface must not.
        let black = [0, 0, 0, 255].repeat(256 * 16);
        renderer.set_night_lut(&black, 256, 16).expect("the table size");
        renderer.set_lighting(Lighting { lut_weight: 1.0, grey: 0.0 });
        check_quad(&mut renderer);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_checker_added_before_two_growths_is_exact_after_them() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        // An 8 by 8 checker of single pixels, red and blue, added while the atlas has its first page.
        let checker: Vec<u8> =
            (0..64).flat_map(|i| if (i % 8 + i / 8) % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let region = renderer.add_ui_picture(8, 8, &checker).expect("room in the atlas");
        // Big pictures, one page each, until the atlas has grown twice (layer 2 is in its fourth page).
        let big = vec![128u8; 2000 * 2000 * 4];
        let mut layer = 0;
        while layer < 2 {
            layer = renderer.add_ui_picture(2000, 2000, &big).expect("room in the atlas").layer;
        }
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let quad = UiQuad { at: [8.0, 8.0], size: [8.0, 8.0], region, tint: [1.0; 4], invert: false, turn: [0.0; 3] };
        renderer.set_ui(&[quad]);
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        for (i, px) in over.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 64, i / 64);
            let inside = (8..16).contains(&x) && (8..16).contains(&y);
            let want = if inside {
                if ((x - 8) + (y - 8)) % 2 == 0 { [255, 0, 0] } else { [0, 0, 255] }
            } else {
                [base[i * 4], base[i * 4 + 1], base[i * 4 + 2]]
            };
            assert_eq!(px[..3], want, "the pixel at ({x}, {y})");
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn later_quads_are_drawn_over_earlier_ones() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let red = halves(&mut renderer, [255, 0, 0, 255], [255, 0, 0, 255]);
        let blue = halves(&mut renderer, [0, 0, 255, 255], [0, 0, 255, 255]);
        let (a, b) = (quad_at(red, 8.0, 8.0), quad_at(blue, 16.0, 16.0));
        let pixel = |c: &[u8], x: usize, y: usize| c[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3].to_vec();
        renderer.set_ui(&[a, b]);
        let blue_last = renderer.capture(&view, sprites, &[]).expect("a capture");
        assert_eq!(pixel(&blue_last, 20, 20), [0, 0, 255], "the overlap shows the later quad");
        assert_eq!(pixel(&blue_last, 10, 10), [255, 0, 0], "the earlier quad alone");
        renderer.set_ui(&[b, a]);
        let red_last = renderer.capture(&view, sprites, &[]).expect("a capture");
        assert_eq!(pixel(&red_last, 20, 20), [255, 0, 0], "the order given decides");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn ordinary_alpha_blends_over_the_frame() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let region = halves(&mut renderer, [200, 10, 30, 128], [200, 10, 30, 128]);
        renderer.set_ui(&[quad_at(region, 8.0, 8.0)]);
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        // Half-transparent red over white: colour * a + white * (1 - a), with a = 128 / 255.
        let a = 128.0 / 255.0;
        let pixel = (12 * 64 + 12) * 4;
        for (c, colour) in [200.0_f32, 10.0, 30.0].into_iter().enumerate() {
            let want = colour * a + f32::from(base[pixel + c]) * (1.0 - a);
            assert!((f32::from(over[pixel + c]) - want).abs() <= 2.0, "channel {c}: {} not {want}", over[pixel + c]);
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn an_empty_list_draws_nothing_and_quads_stay_until_the_next_call() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let (view, sprite) = white(&mut renderer);
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undrawn capture");
        let region = halves(&mut renderer, [200, 10, 30, 255], [0, 0, 0, 0]);
        renderer.set_ui(&[quad_at(region, 8.0, 8.0)]);
        let drawn = renderer.capture(&view, sprites, &[]).expect("a capture with the quad");
        assert!(drawn != base, "the quad is drawn");
        let kept = renderer.capture(&view, sprites, &[]).expect("a capture without a new call");
        assert!(kept == drawn, "the quad stays until the next call");
        renderer.set_ui(&[]);
        let empty = renderer.capture(&view, sprites, &[]).expect("a capture with no quads");
        assert!(empty == base, "an empty list draws nothing");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_atlas_takes_a_new_page_when_one_is_full_and_refuses_what_cannot_fit() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let big = vec![128u8; 2000 * 2000 * 4];
        let first = renderer.add_ui_picture(2000, 2000, &big).expect("the first page");
        let second = renderer.add_ui_picture(2000, 2000, &big).expect("a second page");
        assert_eq!((first.layer, second.layer), (0, 1));
        assert!(renderer.add_ui_picture(PAGE + 1, 1, &vec![0u8; (PAGE + 1) as usize * 4]).is_none());
        assert!(renderer.add_ui_picture(0, 4, &[]).is_none(), "an empty picture");
    }
}
