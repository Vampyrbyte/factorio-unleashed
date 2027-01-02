//! The map's pictures: the game's charts, one chunk to a slot of one texture, and what a panel of the map draws over the
//! lit scene: black, then its chunks, then its dots, all cut to the panel's rectangle (see `chart.wgsl`). The view's
//! panel is drawn before the interface's quads, the minimap's between two runs of them.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};

/// Picture slots in the chart texture: a square of 64 by 64 chunks.
pub const CHART_SLOTS: u32 = 4096;

/// Tiles along a chunk's side, and the slots along one row of the texture.
const CHUNK: u32 = 32;
const ROW: u32 = 64;

/// The texture's side in texels: `ROW` chunks of `CHUNK` tiles.
const SIDE: u32 = ROW * CHUNK;

/// The slot value that means black (the rectangle under a panel's chunks).
const BLACK: u32 = u32::MAX;

/// One chunk's picture, drawn as a rectangle of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartQuad {
    /// The top left corner in window pixels.
    pub at: [f32; 2],
    /// The width and height in window pixels.
    pub size: [f32; 2],
    /// The chunk's slot in the chart texture (below `CHART_SLOTS`).
    pub slot: u32,
    /// What the colours are multiplied by: 1 for a chunk seen now, 0.6 for one that isn't.
    pub bright: f32,
}

/// A dot drawn over a panel's chunks: a disc with a soft edge one pixel wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartDot {
    /// The centre in window pixels.
    pub at: [f32; 2],
    /// The radius in window pixels.
    pub radius: f32,
    /// Straight-alpha RGBA, each 0 to 1.
    pub colour: [f32; 4],
}

/// A map drawn in one rectangle of the window: black, the chunks' quads, then the dots, all cut to `rect`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPanel {
    /// `[x, y, w, h]` in window pixels; the drawing is cut to it.
    pub rect: [u32; 4],
    pub quads: Vec<ChartQuad>,
    pub dots: Vec<ChartDot>,
}

/// A quad as the vertex buffer holds it (one instance per quad).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct QuadInstance {
    at: [f32; 2],
    size: [f32; 2],
    slot: u32,
    bright: f32,
}

/// A dot as the vertex buffer holds it (one instance per dot).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct DotInstance {
    at: [f32; 2],
    radius: f32,
    colour: [f32; 4],
}

/// The window's size, for the shader's pixels to clip space (padded to 16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Screen {
    size: [f32; 2],
    _pad: [f32; 2],
}

const QUAD_ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32];

const DOT_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32x4];

/// Where one panel's instances are in the buffers, and its rectangle.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    rect: [u32; 4],
    quads: Range<u32>,
    dots: Range<u32>,
}

impl Shown {
    /// Adds a panel's instances to the lists (its black first, then its chunks, and its dots) and says where they are.
    /// A chunk whose slot isn't in the texture is left out.
    fn push(panel: &ChartPanel, quads: &mut Vec<QuadInstance>, dots: &mut Vec<DotInstance>) -> Self {
        let first = quads.len() as u32;
        let [x, y, w, h] = panel.rect.map(|v| v as f32);
        quads.push(QuadInstance { at: [x, y], size: [w, h], slot: BLACK, bright: 0.0 });
        quads.extend(panel.quads.iter().filter(|q| q.slot < CHART_SLOTS).map(|q| QuadInstance {
            at: q.at,
            size: q.size,
            slot: q.slot,
            bright: q.bright,
        }));
        let first_dot = dots.len() as u32;
        dots.extend(panel.dots.iter().map(|d| DotInstance { at: d.at, radius: d.radius, colour: d.colour }));
        Self { rect: panel.rect, quads: first..quads.len() as u32, dots: first_dot..dots.len() as u32 }
    }
}

/// The rectangle cut to a target of `size`; None when nothing of it is in the target.
fn cut(rect: [u32; 4], size: (u32, u32)) -> Option<[u32; 4]> {
    let x = rect[0].min(size.0);
    let y = rect[1].min(size.1);
    let w = rect[2].min(size.0 - x);
    let h = rect[3].min(size.1 - y);
    (w > 0 && h > 0).then_some([x, y, w, h])
}

fn make_texture(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("map charts"),
        size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
    screen: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("map charts"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
        ],
    })
}

/// Writes instances into a vertex buffer, growing it to the next power of two when they don't fit.
fn write_instances<T: Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    label: &str,
    items: &[T],
) {
    let bytes: &[u8] = bytemuck::cast_slice(items);
    if bytes.len() as u64 > buffer.size() {
        *buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (bytes.len() as u64).next_power_of_two(),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    if !bytes.is_empty() {
        queue.write_buffer(buffer, 0, bytes);
    }
}

pub(crate) struct ChartPass {
    quads: wgpu::RenderPipeline,
    dots: wgpu::RenderPipeline,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    screen: wgpu::Buffer,
    quad_instances: wgpu::Buffer,
    dot_instances: wgpu::Buffer,
    /// The view's panel, drawn before the interface's quads.
    view: Option<Shown>,
    /// The minimap's panel, and how many of the interface's quads are drawn before it.
    mini: Option<(usize, Shown)>,
}

impl ChartPass {
    /// `format`: the frame's format without its sRGB suffix (the pass writes display values).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl(include_str!("chart.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The chunks replace what is under them (their black first, then their colours).
        let quads = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map chunks"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_quad"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<QuadInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &QUAD_ATTRIBUTES,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_quad"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // The dots are ordinary alpha over the chunks, as the interface's quads are.
        let dots = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map dots"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_dot"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<DotInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &DOT_ATTRIBUTES,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_dot"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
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
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("map screen"),
            size: std::mem::size_of::<Screen>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = make_texture(device);
        let bind_group = make_bind_group(device, &layout, &texture, &screen);
        let instances = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 256,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            quads,
            dots,
            texture,
            bind_group,
            screen,
            quad_instances: instances("map quads"),
            dot_instances: instances("map dots"),
            view: None,
            mini: None,
        }
    }

    /// Writes one chunk's picture (`pixels`, RGBA8, 32 by 32) into its slot. A slot past `CHART_SLOTS` is left out.
    pub(crate) fn upload(&self, queue: &wgpu::Queue, slot: u32, pixels: &[u8; 4096]) {
        if slot >= CHART_SLOTS {
            log::warn!("chart slot {slot} is past the {CHART_SLOTS} slots");
            return;
        }
        let (x, y) = ((slot % ROW) * CHUNK, (slot / ROW) * CHUNK);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(CHUNK * 4), rows_per_image: None },
            wgpu::Extent3d { width: CHUNK, height: CHUNK, depth_or_array_layers: 1 },
        );
    }

    /// Sets the panels drawn from now on (None: nothing).
    pub(crate) fn set(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: Option<ChartPanel>,
        mini: Option<(usize, ChartPanel)>,
    ) {
        let mut quads = Vec::new();
        let mut dots = Vec::new();
        self.view = view.as_ref().map(|panel| Shown::push(panel, &mut quads, &mut dots));
        self.mini = mini.as_ref().map(|(before, panel)| (*before, Shown::push(panel, &mut quads, &mut dots)));
        write_instances(device, queue, &mut self.quad_instances, "map quads", &quads);
        write_instances(device, queue, &mut self.dot_instances, "map dots", &dots);
    }

    /// How many of the interface's quads are drawn before the minimap, if there is one.
    pub(crate) fn mini_at(&self) -> Option<usize> {
        self.mini.as_ref().map(|(before, _)| *before)
    }

    /// Writes the window's size, for the panels' positions. Once a frame, before the first draw.
    pub(crate) fn write_screen(&self, queue: &wgpu::Queue, size: (u32, u32)) {
        let screen = Screen { size: [size.0 as f32, size.1 as f32], _pad: [0.0; 2] };
        queue.write_buffer(&self.screen, 0, bytemuck::bytes_of(&screen));
    }

    /// Draws the view's panel into `target` (the frame's non-sRGB view). Nothing when there is none.
    pub(crate) fn draw_view(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, size: (u32, u32)) {
        if let Some(shown) = &self.view {
            self.draw(encoder, target, shown, size);
        }
    }

    /// Draws the minimap's panel into `target`. Nothing when there is none.
    pub(crate) fn draw_mini(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, size: (u32, u32)) {
        if let Some((_, shown)) = &self.mini {
            self.draw(encoder, target, shown, size);
        }
    }

    /// Draws one panel, cut to its rectangle. Nothing when the rectangle is empty in the target.
    fn draw(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, shown: &Shown, size: (u32, u32)) {
        let Some([x, y, w, h]) = cut(shown.rect, size) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("map"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_scissor_rect(x, y, w, h);
        pass.set_bind_group(0, &self.bind_group, &[]);
        if !shown.quads.is_empty() {
            pass.set_pipeline(&self.quads);
            pass.set_vertex_buffer(0, self.quad_instances.slice(..));
            pass.draw(0..6, shown.quads.clone());
        }
        if !shown.dots.is_empty() {
            pass.set_pipeline(&self.dots);
            pass.set_vertex_buffer(0, self.dot_instances.slice(..));
            pass.draw(0..6, shown.dots.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec2;

    use super::*;
    use crate::{Renderer, View};

    /// The chart shader parses as WGSL and validates: a shader error would only show at run time in wgpu.
    #[test]
    fn chart_shader_validates() {
        let source = include_str!("chart.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("chart.wgsl: {e}"));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("chart.wgsl: {e:?}"));
    }

    fn quad(slot: u32) -> ChartQuad {
        ChartQuad { at: [1.0, 2.0], size: [32.0, 32.0], slot, bright: 0.6 }
    }

    #[test]
    fn a_panel_is_black_then_its_chunks_then_its_dots() {
        let panel = ChartPanel {
            rect: [1, 2, 3, 4],
            quads: vec![quad(5)],
            dots: vec![ChartDot { at: [7.0, 8.0], radius: 3.0, colour: [1.0; 4] }],
        };
        let (mut quads, mut dots) = (Vec::new(), Vec::new());
        let shown = Shown::push(&panel, &mut quads, &mut dots);
        assert_eq!((shown.quads, shown.dots), (0..2, 0..1));
        assert_eq!((quads[0].slot, quads[0].size), (BLACK, [3.0, 4.0]), "the black first, over the rectangle");
        assert_eq!((quads[1].slot, quads[1].bright), (5, 0.6));
        assert_eq!((dots[0].at, dots[0].radius), ([7.0, 8.0], 3.0));
    }

    #[test]
    fn a_chunk_past_the_texture_is_left_out() {
        let panel = ChartPanel { rect: [0, 0, 8, 8], quads: vec![quad(CHART_SLOTS)], dots: vec![] };
        let (mut quads, mut dots) = (Vec::new(), Vec::new());
        let shown = Shown::push(&panel, &mut quads, &mut dots);
        assert_eq!(shown.quads, 0..1, "only the black");
    }

    #[test]
    fn a_rectangle_is_cut_to_the_target() {
        assert_eq!(cut([8, 8, 100, 100], (64, 64)), Some([8, 8, 56, 56]));
        assert_eq!(cut([64, 0, 4, 4], (64, 64)), None, "outside");
        assert_eq!(cut([0, 0, 0, 5], (64, 64)), None, "empty");
    }

    /// A 32 x 32 chunk whose texel (x, y) is (8x, 8y, 0), so each pixel shows its own place.
    fn places() -> [u8; 4096] {
        let mut px = [0u8; 4096];
        for y in 0..32 {
            for x in 0..32 {
                let i = (y * 32 + x) * 4;
                px[i] = (x * 8) as u8;
                px[i + 1] = (y * 8) as u8;
                px[i + 3] = 255;
            }
        }
        px
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_chart_slot_is_drawn_cut_to_its_rect_with_a_dot_over_it() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let view = View { centre: DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 };
        let base = renderer.capture(&view, &[], &[]).expect("an undrawn capture");
        renderer.upload_chart(3, &places());
        // The chunk at (8, 8) in the window, cut to the rectangle 8..24 on both axes.
        let panel = ChartPanel {
            rect: [8, 8, 16, 16],
            quads: vec![ChartQuad { at: [8.0, 8.0], size: [32.0, 32.0], slot: 3, bright: 1.0 }],
            dots: vec![ChartDot { at: [16.0, 16.0], radius: 3.0, colour: [1.0, 0.0, 1.0, 1.0] }],
        };
        renderer.set_charts(Some(panel), None);
        let drawn = renderer.capture(&view, &[], &[]).expect("a capture with the panel");
        let pixel = |img: &[u8], x: usize, y: usize| img[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3].to_vec();
        assert_eq!(pixel(&drawn, 10, 12), [16, 32, 0], "the chunk's texel (2, 4)");
        assert_eq!(pixel(&drawn, 16, 16), [255, 0, 255], "the dot's centre");
        assert_eq!(pixel(&drawn, 22, 16), [112, 64, 0], "outside the dot, the chunk shows");
        for (i, (got, want)) in drawn.chunks(4).zip(base.chunks(4)).enumerate() {
            let (x, y) = (i % 64, i / 64);
            if !((8..24).contains(&x) && (8..24).contains(&y)) {
                assert_eq!(got, want, "outside the rectangle, the pixel at ({x}, {y}) is the frame's");
            }
        }
        renderer.set_charts(None, None);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_minimap_is_drawn_between_the_interface_quads_before_and_after_it() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let view = View { centre: DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 };
        let base = renderer.capture(&view, &[], &[]).expect("an undrawn capture");
        // Slot 0 is all green; the interface has a red quad (drawn before the minimap) and a blue one (after it).
        let mut green = [0u8; 4096];
        for px in green.as_chunks_mut::<4>().0 {
            *px = [0, 255, 0, 255];
        }
        renderer.upload_chart(0, &green);
        let red = renderer.add_ui_picture(16, 16, &[255, 0, 0, 255].repeat(256)).expect("room in the atlas");
        let blue = renderer.add_ui_picture(16, 16, &[0, 0, 255, 255].repeat(256)).expect("room in the atlas");
        let ui_quad = |region, at: f32| crate::UiQuad {
            at: [at, at],
            size: [16.0, 16.0],
            region,
            tint: [1.0; 4],
            invert: false,
            turn: [0.0; 3],
        };
        renderer.set_ui(&[ui_quad(red, 0.0), ui_quad(blue, 8.0)]);
        let minimap = ChartPanel {
            rect: [0, 0, 32, 32],
            quads: vec![ChartQuad { at: [0.0, 0.0], size: [32.0, 32.0], slot: 0, bright: 1.0 }],
            dots: vec![],
        };
        renderer.set_charts(None, Some((1, minimap)));
        let drawn = renderer.capture(&view, &[], &[]).expect("a capture with the minimap");
        let pixel = |img: &[u8], x: usize, y: usize| img[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3].to_vec();
        assert_eq!(pixel(&drawn, 2, 2), [0, 255, 0], "the red quad before the minimap is under it");
        assert_eq!(pixel(&drawn, 10, 10), [0, 0, 255], "the blue quad after it is over it");
        assert_eq!(pixel(&drawn, 28, 28), [0, 255, 0], "the minimap alone");
        assert_eq!(pixel(&drawn, 40, 40), pixel(&base, 40, 40), "outside it, the frame");
        renderer.set_charts(None, None);
        renderer.set_ui(&[]);
    }
}
