//! The wgpu renderer.
//!
//! Phase 0: surface setup, present modes and resizing; a test grid (shown until the world has
//! chunks); chunk tiles in their map colours; entities as boxes in their map colours.

mod sprite_pass;
mod world_pass;

use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use bytemuck::{Pod, Zeroable};
use glam::DVec2;

pub use sprite_pass::{AtlasRegion, SPRITE_SHADOW, SpriteInstance};
pub use wgpu::PresentMode;
pub use world_pass::BoxInstance;

use sprite_pass::SpritePass;
use world_pass::WorldPass;

/// Pixels per tile at Factorio's zoom 1.
pub const PIXELS_PER_TILE_AT_ZOOM_1: f64 = 32.0;

/// What a frame should show. World positions are in tiles (f64), as Factorio's map positions.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// World position at the centre of the render target.
    pub centre: DVec2,
    /// Physical pixels per tile.
    pub pixels_per_tile: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    tile: [i32; 2],
    frac: [f32; 2],
    pixels_per_tile: f32,
    _pad: f32,
    viewport: [f32; 2],
}

/// An image acquired from the swapchain, to draw into with [`Renderer::draw`].
pub struct Frame(wgpu::SurfaceTexture);

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    supported_present_modes: Vec<PresentMode>,
    adapter_info: wgpu::AdapterInfo,
    grid_pipeline: wgpu::RenderPipeline,
    world: WorldPass,
    sprites: SpritePass,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
}

impl Renderer {
    /// Creates the renderer for a window. `window` must provide both window and display handles
    /// (a winit `Arc<Window>` does).
    pub fn new<W>(window: Arc<W>, size: (u32, u32), present_mode: PresentMode, frame_latency: u32) -> Result<Self>
    where
        W: wgpu::WindowHandle + raw_window_handle::HasDisplayHandle + std::fmt::Debug + 'static,
    {
        let mut instance_desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()));
        // Linux target is Wayland + Vulkan only (PLAN.md, "Display and presentation").
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);

        let surface = instance.create_surface(window).context("creating the window surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no Vulkan adapter can present to this window")?;
        let adapter_info = adapter.get_info();

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("unleashed"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context("creating the GPU device")?;

        let caps = surface.get_capabilities(&adapter);
        let supported_present_modes = caps.present_modes.clone();
        let mut config = surface
            .get_default_config(&adapter, size.0.max(1), size.1.max(1))
            .ok_or_else(|| anyhow!("the surface isn't supported by the adapter"))?;
        // Prefer an sRGB format, so shader colours are linear and blending is correct.
        if let Some(srgb) = caps.formats.iter().copied().find(|f| f.is_srgb()) {
            config.format = srgb;
        }
        config.present_mode = pick_present_mode(&supported_present_modes, present_mode);
        // Frames the GPU may queue ahead of the display. Lower is less input-to-screen latency.
        config.desired_maximum_frame_latency = frame_latency.max(1);
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grid"),
            source: wgpu::ShaderSource::Wgsl(include_str!("grid.wgsl").into()),
        });
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grid"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid"),
            layout: Some(&layout),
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
                targets: &[Some(config.format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });

        let world = WorldPass::new(&device, &camera_layout, config.format);
        let sprites = SpritePass::new(&device, &camera_layout, config.format);

        Ok(Self {
            world,
            sprites,
            surface,
            device,
            queue,
            config,
            supported_present_modes,
            adapter_info,
            grid_pipeline,
            camera_buffer,
            camera_bind_group,
        })
    }

    pub fn adapter_summary(&self) -> String {
        format!(
            "{} ({:?}, driver {})",
            self.adapter_info.name, self.adapter_info.backend, self.adapter_info.driver_info
        )
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn present_mode(&self) -> PresentMode {
        self.config.present_mode
    }

    pub fn supported_present_modes(&self) -> &[PresentMode] {
        &self.supported_present_modes
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || (width, height) == self.size() {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Switches present mode, falling back to Fifo (always supported) when the wanted one isn't.
    /// Returns the mode actually in use.
    pub fn set_present_mode(&mut self, wanted: PresentMode) -> PresentMode {
        let mode = pick_present_mode(&self.supported_present_modes, wanted);
        if mode != self.config.present_mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
        mode
    }

    /// Uploads a chunk's tile colours: 32x32 sRGB RGBA texels, row by row.
    pub fn set_chunk_tiles(&mut self, chunk: (i32, i32), rgba: &[u8]) {
        self.world.set_chunk_tiles(&self.queue, chunk, rgba);
    }

    pub fn remove_chunk(&mut self, chunk: (i32, i32)) {
        self.world.remove_chunk(chunk);
    }

    pub fn clear_chunks(&mut self) {
        self.world.clear_chunks();
    }

    /// Draws a frame: the world's chunks and `boxes`, or the test grid while there are no chunks.
    /// Adds a sprite's pixels (straight-alpha sRGB RGBA8) to the atlas; `None` if it can't fit.
    pub fn add_sprite(&mut self, w: u32, h: u32, rgba: &[u8]) -> Option<AtlasRegion> {
        self.sprites.insert(&self.device, &self.queue, w, h, rgba)
    }

    /// Waits for the next image to draw into. Call this *before* gathering the frame's content
    /// (input, network messages, camera), so the frame shows the newest state when it's submitted.
    /// `None`: nothing to draw into this time (window hidden, or the surface being reconfigured).
    pub fn acquire(&mut self) -> Result<Option<Frame>> {
        Ok(Some(Frame(match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(None),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok(None);
            }
            other => return Err(anyhow!("couldn't get a frame to draw into: {other:?}")),
        })))
    }

    /// Draws into an acquired frame and presents it: chunk tiles, then `sprites` in the order
    /// given, then `boxes`. The test grid shows while there are no chunks.
    pub fn draw(&mut self, frame: Frame, view: &View, sprites: &[SpriteInstance], boxes: &[BoxInstance]) {
        let frame = frame.0;
        let tile = view.centre.floor();
        let uniform = CameraUniform {
            tile: [tile.x as i32, tile.y as i32],
            frac: [(view.centre.x - tile.x) as f32, (view.centre.y - tile.y) as f32],
            pixels_per_tile: view.pixels_per_tile as f32,
            _pad: 0.0,
            viewport: [self.config.width as f32, self.config.height as f32],
        };
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
        self.world.prepare(&self.device, &self.queue, boxes);
        self.sprites.prepare(&self.device, &self.queue, sprites);

        let target = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if self.world.has_chunks() {
                self.world.draw_chunks(&mut pass, &self.camera_bind_group);
            } else {
                pass.set_pipeline(&self.grid_pipeline);
                pass.set_bind_group(0, &self.camera_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
            self.sprites.draw(&mut pass, &self.camera_bind_group);
            self.world.draw_boxes(&mut pass, &self.camera_bind_group);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }
}

fn pick_present_mode(supported: &[PresentMode], wanted: PresentMode) -> PresentMode {
    if supported.contains(&wanted) { wanted } else { PresentMode::Fifo }
}
