//! The wgpu renderer.
//!
//! Phase 0: surface setup, present modes and resizing; a test grid (shown until the world has
//! chunks); chunk tiles in their map colours; entities as boxes in their map colours.
//!
//! The same renderer also draws offscreen ([`Renderer::new_offscreen`], [`Renderer::capture`]) for
//! comparing against the game's own screenshots: both go through one encoding path, so a capture
//! is exactly what the window would show.

mod chart_pass;
pub mod game_shader;
mod ghost_pass;
mod light_pass;
mod overlay_pass;
mod shadow_pass;
mod sprite_pass;
mod ui_pass;
mod water_pass;
mod world_pass;

use std::ops::Range;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use bytemuck::{Pod, Zeroable};
use glam::DVec2;

pub use chart_pass::{CHART_SLOTS, ChartDot, ChartPanel, ChartQuad};
pub use sprite_pass::{
    AtlasRegion, SPRITE_ADDITIVE, SPRITE_AREA, SPRITE_DISC, SPRITE_DISPLAY, SPRITE_GHOST, SPRITE_GHOST_PLACED,
    SPRITE_LIGHT, SPRITE_MASKED, SPRITE_SHADOW, SPRITE_SMOOTH, SpriteInstance,
};
pub use ui_pass::{UiQuad, UiRegion};
pub use water_pass::{WaterEffect, WaterTile};
pub use wgpu::PresentMode;
pub use world_pass::BoxInstance;

use ghost_pass::GhostPass;
use light_pass::LightPass;
use shadow_pass::ShadowPass;
use sprite_pass::SpritePass;
use water_pass::WaterPass;
use world_pass::WorldPass;

/// Pixels per tile at Factorio's zoom 1.
pub const PIXELS_PER_TILE_AT_ZOOM_1: f64 = 32.0;

/// Tiles per chunk side.
const CHUNK_TILES: f64 = 32.0;

/// What a frame should show. World positions are in tiles (f64), as Factorio's map positions.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// World position at the centre of the render target.
    pub centre: DVec2,
    /// Physical pixels per tile.
    pub pixels_per_tile: f64,
    /// Game time in ticks, with the fraction since the last one (animations run at display rate).
    pub ticks: f64,
}

/// The game time, in ticks, at which the placed ghosts' wobble (sprite.wgsl) starts again. A multiple of
/// the wobble's time cells (32 and 64 ticks), so the wrap has no jump.
const SMEAR_WRAP: f64 = 65536.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    tile: [i32; 2],
    frac: [f32; 2],
    pixels_per_tile: f32,
    /// Game time in ticks, wrapped at `SMEAR_WRAP`.
    ticks: f32,
    viewport: [f32; 2],
}

/// A part of the window drawn from a camera of its own: the sprites of the panel show the world around `centre`,
/// with `pixels_per_tile`, in the middle of `rect`. They are drawn over the interface's first `after` quads, so
/// the quads from `after` on lie over them. Clipped to `rect`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// How many of the interface's quads are drawn before the panel.
    pub after: usize,
    /// `[x, y, w, h]` in window pixels.
    pub rect: [f32; 4],
    /// The world place at the middle of `rect`, in tiles.
    pub centre: DVec2,
    /// Physical pixels per tile in the panel.
    pub pixels_per_tile: f64,
}

/// The camera uniform for a view centred on `centre` in a window of `size`, at `ticks` of game time.
fn camera_uniform(centre: DVec2, pixels_per_tile: f64, ticks: f64, size: (u32, u32)) -> CameraUniform {
    let tile = centre.floor();
    CameraUniform {
        tile: [tile.x as i32, tile.y as i32],
        frac: [(centre.x - tile.x) as f32, (centre.y - tile.y) as f32],
        pixels_per_tile: pixels_per_tile as f32,
        ticks: ticks.rem_euclid(SMEAR_WRAP) as f32,
        viewport: [size.0 as f32, size.1 as f32],
    }
}

/// The centre of a panel's camera, so that its `centre` is drawn at the middle of its rectangle. The camera keeps
/// the whole window as its viewport.
fn panel_camera(panel: &Panel, size: (u32, u32)) -> DVec2 {
    let [x, y, w, h] = panel.rect.map(f64::from);
    let rect_middle = DVec2::new(x + w / 2.0, y + h / 2.0);
    let window_middle = DVec2::new(f64::from(size.0), f64::from(size.1)) / 2.0;
    panel.centre - (rect_middle - window_middle) / panel.pixels_per_tile
}

/// The scissor rectangle `[x, y, w, h]` of a panel's `rect`: each edge rounded, then clamped to the window. None
/// when nothing of it is in the window.
fn panel_scissor(rect: [f32; 4], size: (u32, u32)) -> Option<[u32; 4]> {
    let edge = |v: f32, max: u32| v.round().clamp(0.0, max as f32) as u32;
    let (left, top) = (edge(rect[0], size.0), edge(rect[1], size.1));
    let (right, bottom) = (edge(rect[0] + rect[2], size.0), edge(rect[1] + rect[3], size.1));
    (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
}

/// How a frame is lit. All zero by day.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lighting {
    /// How much of the night colour table shows (0 by day, 1 at night).
    pub lut_weight: f32,
    /// Without a table: unlit pixels are multiplied by `1 - grey` (the darkness).
    pub grey: f32,
}

impl Lighting {
    /// Whether the night passes run.
    pub fn is_night(&self) -> bool {
        self.lut_weight > 0.0 || self.grey > 0.0
    }
}

/// An image acquired from the swapchain, to draw into with [`Renderer::draw`].
pub struct Frame(wgpu::SurfaceTexture);

/// A picture laid over the finished frame, in the window's pixels (not lit, not zoomed).
#[derive(Clone, Debug)]
pub struct Overlay {
    /// How much the frame under it is darkened, 0 to 1.
    pub dim: f32,
    pub size: (u32, u32),
    /// The picture's top left corner in the window.
    pub at: (i32, i32),
    /// Straight-alpha sRGB, RGBA8, `size` pixels.
    pub rgba: Vec<u8>,
}

pub struct Renderer {
    /// The window's surface; `None` for an offscreen renderer.
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    supported_present_modes: Vec<PresentMode>,
    adapter_info: wgpu::AdapterInfo,
    grid_pipeline: wgpu::RenderPipeline,
    world: WorldPass,
    sprites: SpritePass,
    shadows: ShadowPass,
    ghosts: GhostPass,
    lights: LightPass,
    overlay: overlay_pass::OverlayPass,
    /// The interface's pictures and their quads (see [`Renderer::set_ui`]).
    ui: ui_pass::UiPass,
    /// The game's charts and the map's panels (see [`Renderer::set_charts`]).
    charts: chart_pass::ChartPass,
    /// The lighting for the next frames drawn or captured.
    lighting: Lighting,
    /// The game's water shader, one pass per water effect, once [`Renderer::enable_water`] succeeds.
    /// Empty: water is off.
    water: Vec<WaterPass>,
    /// The frame-sized target the shoreline effect maps are drawn into, for the water shader.
    water_mask: Option<wgpu::Texture>,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    /// The panel drawn over the interface, if any (see [`Renderer::set_panel`]).
    panel: Option<Panel>,
    /// The panel's sprites, drawn with the panel's own camera.
    panel_sprites: Vec<SpriteInstance>,
    panel_camera_buffer: wgpu::Buffer,
    panel_camera_bind_group: wgpu::BindGroup,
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
        // The game's shaders write display values: they draw through a non-sRGB view.
        config.view_formats = vec![config.format.remove_srgb_suffix()];
        // Frames the GPU may queue ahead of the display. Lower is less input-to-screen latency.
        config.desired_maximum_frame_latency = frame_latency.max(1);
        surface.configure(&device, &config);
        Ok(Self::build(device, queue, config, Some(surface), supported_present_modes, adapter_info))
    }

    /// Creates a renderer with no window, drawing `size` pixel images for [`Renderer::capture`].
    pub fn new_offscreen(size: (u32, u32)) -> Result<Self> {
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no Vulkan adapter")?;
        let adapter_info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("unleashed offscreen"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context("creating the GPU device")?;
        // RGBA, sRGB-encoded like the window's format, so a capture's bytes are what a screen shows.
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: vec![wgpu::TextureFormat::Rgba8Unorm],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        Ok(Self::build(device, queue, config, None, Vec::new(), adapter_info))
    }

    fn build(
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: wgpu::SurfaceConfiguration,
        surface: Option<wgpu::Surface<'static>>,
        supported_present_modes: Vec<PresentMode>,
        adapter_info: wgpu::AdapterInfo,
    ) -> Self {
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
        let panel_camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("panel camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let panel_camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("panel camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: panel_camera_buffer.as_entire_binding() }],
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
        let shadows = ShadowPass::new(&device, config.format.remove_srgb_suffix());
        let ghosts = GhostPass::new(&device, config.format);
        let lights = LightPass::new(&device, &queue, config.format.remove_srgb_suffix());
        let overlay = overlay_pass::OverlayPass::new(&device, config.format.remove_srgb_suffix());
        let ui = ui_pass::UiPass::new(&device, config.format.remove_srgb_suffix());
        let charts = chart_pass::ChartPass::new(&device, config.format.remove_srgb_suffix());

        Self {
            world,
            sprites,
            shadows,
            ghosts,
            lights,
            overlay,
            ui,
            charts,
            lighting: Lighting::default(),
            water: Vec::new(),
            water_mask: None,
            surface,
            device,
            queue,
            config,
            supported_present_modes,
            adapter_info,
            grid_pipeline,
            camera_buffer,
            camera_bind_group,
            panel: None,
            panel_sprites: Vec::new(),
            panel_camera_buffer,
            panel_camera_bind_group,
        }
    }

    /// Sets the lighting for the next frames drawn or captured.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        self.lighting = lighting;
    }

    /// Sets the panel drawn over the interface from now on, with its sprites (None drops the panel and its
    /// sprites). Kept until the next call.
    pub fn set_panel(&mut self, panel: Option<Panel>, sprites: Vec<SpriteInstance>) {
        self.panel_sprites = if panel.is_some() { sprites } else { Vec::new() };
        self.panel = panel;
    }

    /// Sets the overlay drawn over the frames from now on (None: no overlay, and it costs nothing). It is
    /// kept until the next call.
    pub fn set_overlay(&mut self, overlay: Option<&Overlay>) {
        self.overlay.set(&self.device, &self.queue, overlay);
    }

    /// Adds an interface picture (straight-alpha sRGB RGBA8, `w` by `h`) to the interface atlas, and returns where
    /// it is: the region its quads draw. Kept for the renderer's life, so it is added once. None for an empty
    /// picture, one too big for a page (2048 pixels), or when the device has no room for another page.
    pub fn add_ui_picture(&mut self, w: u32, h: u32, rgba: &[u8]) -> Option<UiRegion> {
        self.ui.add(&self.device, &self.queue, w, h, rgba)
    }

    /// Sets the interface's quads, drawn over the lit scene from now on in the order given (later ones over earlier
    /// ones), and under the overlay. Kept until the next call; an empty list draws nothing.
    pub fn set_ui(&mut self, quads: &[UiQuad]) {
        self.ui.set(&self.device, &self.queue, quads);
    }

    /// Writes a chunk's chart picture (RGBA8, 32 by 32, row by row from the north-west) into `slot`, which is below
    /// [`CHART_SLOTS`]. A slot past that is left out.
    pub fn upload_chart(&mut self, slot: u32, pixels: &[u8; 4096]) {
        self.charts.upload(&self.queue, slot, pixels);
    }

    /// Sets the map's panels from now on. `view` is drawn over the lit scene and under the interface's quads. `mini`
    /// is drawn after the first `n` of the interface's quads, and before the rest (`n` is cut to the panel's number,
    /// when there is one). None drops a panel. Kept until the next call.
    pub fn set_charts(&mut self, view: Option<ChartPanel>, mini: Option<(usize, ChartPanel)>) {
        self.charts.set(&self.device, &self.queue, view, mini);
    }

    /// Sets the night colour table: 256 x 16 RGBA8, as in the game's files (the pixel at (x, y) is
    /// the colour that input red `x % 16`, green `y`, blue `x / 16` becomes, in steps of 17). Until
    /// it's set the table is the identity. Errors if the size isn't 256 x 16.
    pub fn set_night_lut(&mut self, rgba: &[u8], w: u32, h: u32) -> Result<()> {
        if (w, h) != (256, 16) || rgba.len() != 256 * 16 * 4 {
            return Err(anyhow!("the night table must be 256 x 16 RGBA8, not {w} x {h} with {} bytes", rgba.len()));
        }
        self.lights.set_lut(&self.device, &self.queue, &lut_texels(rgba));
        Ok(())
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
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
    }

    /// Switches present mode, falling back to Fifo (always supported) when the wanted one isn't.
    /// Returns the mode actually in use.
    pub fn set_present_mode(&mut self, wanted: PresentMode) -> PresentMode {
        let mode = pick_present_mode(&self.supported_present_modes, wanted);
        if mode != self.config.present_mode {
            self.config.present_mode = mode;
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
        }
        mode
    }

    /// Uploads a chunk's tile colours: 32x32 sRGB RGBA texels, row by row.
    pub fn set_chunk_tiles(&mut self, chunk: (i32, i32), rgba: &[u8]) {
        self.world.set_chunk_tiles(&self.queue, chunk, rgba);
    }

    pub fn remove_chunk(&mut self, chunk: (i32, i32)) {
        self.world.remove_chunk(chunk);
        self.sprites.remove_chunk(chunk);
        for w in &mut self.water {
            w.remove_chunk(chunk);
        }
    }

    pub fn clear_chunks(&mut self) {
        self.world.clear_chunks();
        self.sprites.clear_chunks();
        for w in &mut self.water {
            w.clear();
        }
    }

    /// Draws water with the game's own water shader pair (see `water_pass`), one pass for each of
    /// `effects`, in their order: a tile's `WaterTile::effect` is its effect's place here. When one
    /// fails, none is kept, water is off and the error is returned: the tiles stay as their pictures.
    pub fn enable_water(
        &mut self,
        vert: &unleashed_assets::shaders::Compiled,
        frag: &unleashed_assets::shaders::Compiled,
        effects: &[WaterEffect],
    ) -> Result<()> {
        anyhow::ensure!(!effects.is_empty(), "no water effects");
        let format = self.config.format.remove_srgb_suffix();
        self.water_mask = None;
        self.water.clear();
        self.water = effects
            .iter()
            .map(|e| WaterPass::new(&self.device, &self.queue, vert, frag, format, e))
            .collect::<Result<Vec<WaterPass>>>()?;
        if let Err(e) = self.ensure_water_mask() {
            self.water.clear();
            return Err(e);
        }
        Ok(())
    }

    /// (Re)creates the water mask at the frame's size, and binds it to every water pass.
    fn ensure_water_mask(&mut self) -> Result<()> {
        if self.water.is_empty() {
            return Ok(());
        }
        let (w, h) = (self.config.width, self.config.height);
        if self.water_mask.as_ref().is_some_and(|t| (t.width(), t.height()) == (w, h)) {
            return Ok(());
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water mask"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: sprite_pass::WATER_MASK_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[sprite_pass::WATER_MASK_FORMAT.remove_srgb_suffix()],
        });
        let raw = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(sprite_pass::WATER_MASK_FORMAT.remove_srgb_suffix()),
            ..Default::default()
        });
        for water in &mut self.water {
            water.set_water_mask(&self.device, &self.queue, &raw)?;
        }
        self.water_mask = Some(texture);
        Ok(())
    }

    pub fn water_enabled(&self) -> bool {
        !self.water.is_empty()
    }

    /// Replaces a chunk's water tiles (drawn by the water shader, over its terrain) and
    /// shoreline effect maps (drawn into the water mask it reads). Each water pass gets the tiles of
    /// its own effect; a pass without any removes the chunk.
    pub fn set_chunk_water(&mut self, chunk: (i32, i32), tiles: &[WaterTile], effects: &[SpriteInstance]) {
        if self.water.is_empty() {
            return;
        }
        let split = water_pass::split_by_effect(tiles, self.water.len());
        for (w, own) in self.water.iter_mut().zip(&split) {
            w.set_chunk(&self.device, &self.queue, chunk, own);
        }
        self.sprites.set_chunk_effects(&self.device, &self.queue, chunk, effects);
    }

    /// Replaces a chunk's terrain: sprites drawn after its map colours and before everything else,
    /// in the order given. Kept until replaced or the chunk is removed.
    pub fn set_chunk_terrain(&mut self, chunk: (i32, i32), instances: &[SpriteInstance]) {
        self.sprites.set_chunk(&self.device, &self.queue, chunk, instances);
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
        let Some(surface) = &self.surface else {
            return Err(anyhow!("an offscreen renderer has no frames to acquire"));
        };
        Ok(Some(Frame(match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(None),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.device, &self.config);
                return Ok(None);
            }
            other => return Err(anyhow!("couldn't get a frame to draw into: {other:?}")),
        })))
    }

    /// Draws into an acquired frame and presents it: chunk tiles, then `sprites` in the order
    /// given, then `boxes`. The test grid shows while there are no chunks.
    ///
    /// `sprites` are the ground sprites, then the shadows ([`SPRITE_SHADOW`]), then the supply areas
    /// ([`SPRITE_AREA`]), then the rest, placed ghosts ([`SPRITE_GHOST_PLACED`]) among them in their sort order,
    /// then the display previews ([`SPRITE_DISPLAY`]), then the ghost previews ([`SPRITE_GHOST`]), then the lights
    /// ([`SPRITE_LIGHT`]): the shadows are composited together and darken the frame once, between the ground
    /// and the rest. The sprites are blended in display values, as is the supply areas' overlay; the boxes are
    /// drawn over them. The display previews are blended in display values, over the objects. The ghost previews
    /// are laid over the frame once, in the frame's linear light. At night (see [`Renderer::set_lighting`])
    /// the frame is drawn into a night scene, and the lighting pass writes the frame from it, lifted by the
    /// lights.
    pub fn draw(&mut self, frame: Frame, view: &View, sprites: &[SpriteInstance], boxes: &[BoxInstance]) {
        let frame = frame.0;
        let encoder = self.encode(&frame.texture, view, sprites, boxes);
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }

    /// Clears an acquired frame to black and presents it (nothing else drawn).
    pub fn draw_blank(&mut self, frame: Frame) {
        let frame = frame.0;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("blank") });
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blank"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        }));
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }

    /// Draws one image offscreen, as [`Renderer::draw`] would, and returns its pixels: RGBA8,
    /// sRGB-encoded, `size()` wide and high, rows top to bottom with no padding.
    pub fn capture(&mut self, view: &View, sprites: &[SpriteInstance], boxes: &[BoxInstance]) -> Result<Vec<u8>> {
        let (w, h) = self.size();
        let format = self.config.format;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[format.remove_srgb_suffix()],
        });
        let mut encoder = self.encode(&texture, view, sprites, boxes);
        let row = w * 4;
        let padded_row = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture readback"),
            size: padded_row as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).context("waiting for the capture")?;
        rx.recv().context("the capture's readback was dropped")?.context("reading the capture back")?;
        let mapped = buffer.get_mapped_range(..).map_err(|e| anyhow!("mapping the capture: {e:?}"))?;
        let mut out = Vec::with_capacity((row * h) as usize);
        for y in 0..h as usize {
            let start = y * padded_row as usize;
            out.extend_from_slice(&mapped[start..start + row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        if matches!(format, wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Bgra8Unorm) {
            for px in out.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        Ok(out)
    }

    /// Draws the ghost sprites in `range` into the ghost buffer, cleared first, then lays the buffer
    /// over `target` once, so overlapping ghosts don't darken each other. `label` names the pass.
    fn draw_ghost_layer(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        label: &str,
        range: Range<u32>,
    ) {
        let size = (self.config.width, self.config.height);
        let buffer = self.ghosts.buffer(&self.device, size).create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ghost buffer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &buffer,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.sprites.draw_ghosts(&mut pass, &self.camera_bind_group, range);
        }
        let mut pass = begin(encoder, label, target, false, 1);
        self.ghosts.apply(&mut pass);
    }

    /// Records a frame's drawing into `frame`: chunk tiles, terrain, water, then `sprites`, then
    /// `boxes`. At night the drawing goes into the night scene instead, and the lighting pass writes
    /// `frame` from it.
    fn encode(
        &mut self,
        frame: &wgpu::Texture,
        view: &View,
        sprites: &[SpriteInstance],
        boxes: &[BoxInstance],
    ) -> wgpu::CommandEncoder {
        let night = self.lighting.is_night();
        let size = (self.config.width, self.config.height);
        let scene = if night { Some(self.lights.scene(&self.device, size, frame.format())) } else { None };
        let drawn = scene.as_ref().unwrap_or(frame);
        let target = drawn.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform = camera_uniform(view.centre, view.pixels_per_tile, view.ticks, size);
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
        let panel = self.panel;
        if let Some(panel) = panel {
            let centre = panel_camera(&panel, size);
            let uniform = camera_uniform(centre, panel.pixels_per_tile, view.ticks, size);
            self.queue.write_buffer(&self.panel_camera_buffer, 0, bytemuck::bytes_of(&uniform));
        }
        self.world.prepare(&self.device, &self.queue, boxes);
        // The panel's sprites follow the frame's in the instance buffer.
        if self.panel_sprites.is_empty() {
            self.sprites.prepare(&self.device, &self.queue, sprites);
        } else {
            let all: Vec<SpriteInstance> = sprites.iter().chain(&self.panel_sprites).copied().collect();
            self.sprites.prepare(&self.device, &self.queue, &all);
        }
        // Chunks in view (a big tile picture never reaches past its chunk).
        let half = DVec2::new(self.config.width as f64, self.config.height as f64) * 0.5 / view.pixels_per_tile;
        let lo = ((view.centre - half) / CHUNK_TILES).floor();
        let hi = ((view.centre + half) / CHUNK_TILES).floor();
        let (xs, ys) = ((lo.x as i32, hi.x as i32), (lo.y as i32, hi.y as i32));
        if let Err(e) = self.ensure_water_mask() {
            log::warn!("water drawn without its mask: {e:#}");
        }
        let world_chunks = self.world.has_chunks();
        let viewport = (self.config.width, self.config.height);
        for w in self.water.iter_mut().filter(|w| w.has_chunks() && world_chunks) {
            w.prepare(&self.queue, view.centre, view.pixels_per_tile, viewport, view.ticks);
        }
        let water_chunks = self.water.iter().any(WaterPass::has_chunks);

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        // The shoreline effect maps into the water mask.
        if let Some(mask) = &self.water_mask
            && water_chunks
            && world_chunks
        {
            let view = mask.create_view(&Default::default());
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("water mask"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.sprites.draw_effect_chunks(&mut pass, &self.camera_bind_group, xs, ys);
        }
        // The map colours (or the test grid), then the terrain.
        {
            let mut pass = begin(&mut encoder, "world", &target, true, 1);
            if self.world.has_chunks() {
                self.world.draw_chunks(&mut pass, &self.camera_bind_group);
                self.sprites.draw_chunks(&mut pass, &self.camera_bind_group, xs, ys);
            } else {
                pass.set_pipeline(&self.grid_pipeline);
                pass.set_bind_group(0, &self.camera_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        // Water over the terrain (the land's edges show through it near shores, as in the game),
        // through a non-sRGB view: the game's shader writes display values.
        if water_chunks && world_chunks {
            let raw = drawn.create_view(&wgpu::TextureViewDescriptor {
                format: Some(drawn.format().remove_srgb_suffix()),
                ..Default::default()
            });
            for w in self.water.iter().filter(|w| w.has_chunks()) {
                let mut pass = begin(&mut encoder, "water", &raw, false, w.outputs);
                w.draw(&mut pass, xs, ys);
            }
        }
        // Through a non-sRGB view: the shadows and the lighting are factors on display values.
        let raw = drawn.create_view(&wgpu::TextureViewDescriptor {
            format: Some(drawn.format().remove_srgb_suffix()),
            ..Default::default()
        });
        // Ground sprites, the shadows over them, the supply areas over those, then the rest (placed ghosts
        // among them) and boxes, then the display previews, then the ghost previews over those.
        let lights = light_start(sprites);
        let over = ghost_runs(sprites, lights);
        let display = display_run(&sprites[..over.0 as usize]);
        debug_assert!(
            display.is_none_or(|d| d.1 == over.0),
            "the display previews come right before the ghost previews"
        );
        let end = rest_end(sprites, over.0);
        let areas = area_run(&sprites[..end as usize]);
        let (ground, shadows) = shadow_run(&sprites[..areas.map_or(end, |a| a.0) as usize]);
        {
            let mut pass = begin(&mut encoder, "ground sprites", &raw, false, 1);
            self.sprites.draw(&mut pass, &self.camera_bind_group, 0..ground);
        }
        if shadows > ground {
            let size = (self.config.width, self.config.height);
            let buffer = self.shadows.buffer(&self.device, size).create_view(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow buffer"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &buffer,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                self.sprites.draw_shadows(&mut pass, &self.camera_bind_group, ground..shadows);
            }
            // The darkening is a factor on display values, as measured.
            let mut pass = begin(&mut encoder, "shadows", &raw, false, 1);
            self.shadows.apply(&mut pass);
        }
        // The supply areas over the ground and shadows, under everything else: blended in display values.
        if let Some((a0, a1)) = areas {
            let mut pass = begin(&mut encoder, "supply areas", &raw, false, 1);
            self.sprites.draw_display(&mut pass, &self.camera_bind_group, a0..a1);
        }
        // The rest of the sprites, the placed ghosts among them, then the boxes over them.
        {
            let mut pass = begin(&mut encoder, "sprites", &raw, false, 1);
            self.sprites.draw(&mut pass, &self.camera_bind_group, shadows.max(areas.map_or(0, |a| a.1))..end);
        }
        {
            let mut pass = begin(&mut encoder, "boxes", &target, false, 1);
            self.world.draw_boxes(&mut pass, &self.camera_bind_group);
        }
        // The out-of-reach preview over the objects: blended in display values, as the game's too-far tint is.
        if let Some((d0, d1)) = display {
            let mut pass = begin(&mut encoder, "display previews", &raw, false, 1);
            self.sprites.draw_display(&mut pass, &self.camera_bind_group, d0..d1);
        }
        // The ghost previews go over the objects.
        if over.1 > over.0 {
            self.draw_ghost_layer(&mut encoder, &target, "ghost previews", over.0..over.1);
        }
        // Night: the lights into their buffer, then the frame written from the scene, lifted by them.
        if night {
            self.lights.set_params(&self.queue, self.lighting);
            let buffer = self.lights.buffer(&self.device, size).create_view(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("light buffer"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &buffer,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                self.sprites.draw_lights(&mut pass, &self.camera_bind_group, lights..sprites.len() as u32);
            }
            let frame_raw = frame.create_view(&wgpu::TextureViewDescriptor {
                format: Some(frame.format().remove_srgb_suffix()),
                ..Default::default()
            });
            let mut pass = begin(&mut encoder, "lighting", &frame_raw, false, 1);
            self.lights.apply(&self.device, &mut pass);
        }
        // The map's view over the lit scene, then the interface's quads over it and under the overlay, in display
        // values. The minimap lies between two runs of the quads, and the panel's sprites over the quads before its
        // number.
        {
            let frame_raw = frame.create_view(&wgpu::TextureViewDescriptor {
                format: Some(frame.format().remove_srgb_suffix()),
                ..Default::default()
            });
            self.ui.write_screen(&self.queue, size);
            self.charts.write_screen(&self.queue, size);
            self.charts.draw_view(&mut encoder, &frame_raw, size);
            let quads = self.ui.len();
            let after = panel.map_or(quads, |p| p.after.min(quads as usize) as u32);
            let mut from = 0;
            if let Some(mini) = self.charts.mini_at() {
                // The minimap's number is never past the panel's.
                let mini = mini.min(after as usize) as u32;
                self.ui.draw(&mut encoder, &frame_raw, 0..mini);
                self.charts.draw_mini(&mut encoder, &frame_raw, size);
                from = mini;
            }
            self.ui.draw(&mut encoder, &frame_raw, from..after);
            if let Some(panel) = panel
                && let Some([x, y, w, h]) = panel_scissor(panel.rect, size)
            {
                let mut pass = begin(&mut encoder, "panel", &frame_raw, false, 1);
                pass.set_scissor_rect(x, y, w, h);
                let first = sprites.len() as u32;
                let end = first + self.panel_sprites.len() as u32;
                self.sprites.draw(&mut pass, &self.panel_camera_bind_group, first..end);
            }
            self.ui.draw(&mut encoder, &frame_raw, after..quads);
        }
        // The overlay over the finished frame, after the night's lighting, in display values.
        if self.overlay.is_set() {
            let frame_raw = frame.create_view(&wgpu::TextureViewDescriptor {
                format: Some(frame.format().remove_srgb_suffix()),
                ..Default::default()
            });
            self.overlay.apply(&mut encoder, &frame_raw);
        }
        encoder
    }
}

/// Reorders the game's night table (256 x 16 RGBA8, see [`Renderer::set_night_lut`]) into 16 x 16 x 16
/// texels for the 3D table texture: red is the fastest axis, then green, then blue. Input colour
/// `(r, g, b)` is the strip's pixel `(b * 16 + r, g)`.
fn lut_texels(rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 16 * 16 * 16 * 4];
    for b in 0..16 {
        for g in 0..16 {
            for r in 0..16 {
                let src = (g * 256 + b * 16 + r) * 4;
                let dst = ((b * 16 + g) * 16 + r) * 4;
                out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
    }
    out
}

/// A render pass into `view` (its first attachment; `outputs` attachments in all, the rest unused).
fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    clear: bool,
    outputs: usize,
) -> wgpu::RenderPass<'e> {
    let mut attachments = vec![Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: if clear { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load },
            store: wgpu::StoreOp::Store,
        },
    })];
    attachments.resize(outputs.max(1), None);
    encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
        .forget_lifetime()
}

/// Where the light sprites start in a frame's sprites (ground, shadows, the rest, lights): the end
/// when there are none.
fn light_start(sprites: &[SpriteInstance]) -> u32 {
    let is_light = |s: &SpriteInstance| s.flags & SPRITE_LIGHT != 0;
    let start = sprites.iter().position(is_light).unwrap_or(sprites.len());
    debug_assert!(sprites[start..].iter().all(is_light), "lights must be the last run of sprites");
    start as u32
}

/// Where the supply areas ([`SPRITE_AREA`]) start and end in a frame's sprites (ground, shadows, areas,
/// the rest, ...), or None when there are none.
fn area_run(sprites: &[SpriteInstance]) -> Option<(u32, u32)> {
    run_of(sprites, |s| s.flags & SPRITE_AREA != 0)
}

/// Where the display previews ([`SPRITE_DISPLAY`]) start and end in a frame's sprites, or None when there
/// are none.
fn display_run(sprites: &[SpriteInstance]) -> Option<(u32, u32)> {
    run_of(sprites, |s| s.flags & SPRITE_DISPLAY != 0)
}

/// Where the shadows start and end in a frame's sprites (ground, shadows, the rest): both at the end
/// when there are none.
fn shadow_run(sprites: &[SpriteInstance]) -> (u32, u32) {
    let is_shadow = |s: &SpriteInstance| s.flags & SPRITE_SHADOW != 0;
    let start = sprites.iter().position(is_shadow).unwrap_or(sprites.len());
    let end = start + sprites[start..].iter().take_while(|s| is_shadow(s)).count();
    debug_assert!(!sprites[end..].iter().any(is_shadow), "shadows must be one run, between ground and objects");
    (start as u32, end as u32)
}

/// Where the sprites before the display previews end: the display previews' start, or the ghost previews'
/// start (`over`) when there are none. The ground, shadows and supply areas are looked for before this, so the
/// display previews are never drawn twice.
fn rest_end(sprites: &[SpriteInstance], over: u32) -> u32 {
    display_run(&sprites[..over as usize]).map_or(over, |d| d.0)
}

/// Where the ghost previews ([`SPRITE_GHOST`]) start and end in a frame's sprites (ground, shadows, the rest,
/// previews, lights). The placed ghosts are not in it: they are drawn among the frame's sprites. A missing run is
/// `(lights, lights)`.
fn ghost_runs(sprites: &[SpriteInstance], lights: u32) -> (u32, u32) {
    let lights = lights as usize;
    let is_preview = |s: &SpriteInstance| s.flags & SPRITE_GHOST != 0;
    run_of(&sprites[..lights], is_preview).unwrap_or((lights as u32, lights as u32))
}

/// Where the one run of sprites matching `is` starts and ends, or None when there is none. The run is
/// contiguous (checked in debug builds).
fn run_of(sprites: &[SpriteInstance], is: impl Fn(&SpriteInstance) -> bool) -> Option<(u32, u32)> {
    let start = sprites.iter().position(&is)?;
    let end = start + sprites[start..].iter().take_while(|s| is(s)).count();
    debug_assert!(!sprites[end..].iter().any(&is), "a ghost run must be contiguous");
    Some((start as u32, end as u32))
}

fn pick_present_mode(supported: &[PresentMode], wanted: PresentMode) -> PresentMode {
    if supported.contains(&wanted) { wanted } else { PresentMode::Fifo }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(flags: u32) -> SpriteInstance {
        SpriteInstance { flags, ..Default::default() }
    }

    #[test]
    fn ghost_runs_are_the_previews() {
        // P: a placed ghost (drawn among the objects), G: a preview, S: a shadow, L: a light, 0: an object.
        let placed = SPRITE_GHOST_PLACED;
        let preview = SPRITE_GHOST;
        assert_eq!(ghost_runs(&[], 0), (0, 0));
        let frame =
            [sprite(SPRITE_SHADOW), sprite(placed), sprite(0), sprite(preview), sprite(preview), sprite(SPRITE_LIGHT)];
        assert_eq!(ghost_runs(&frame, 5), (3, 5));
        assert_eq!(ghost_runs(&[sprite(0), sprite(placed)], 2), (2, 2), "placed ghosts are not previews");
        assert_eq!(ghost_runs(&[sprite(0), sprite(preview)], 2), (1, 2));
    }

    #[test]
    fn rest_end_stops_at_the_display_previews() {
        // Ground, the display previews, then the ghost previews (over = 3).
        let frame = [sprite(0), sprite(SPRITE_DISPLAY), sprite(SPRITE_DISPLAY), sprite(SPRITE_GHOST)];
        assert_eq!(rest_end(&frame, 3), 1, "the display previews are not part of the rest");
        // No display previews: the rest ends where the ghost previews start.
        assert_eq!(rest_end(&[sprite(0), sprite(0), sprite(SPRITE_GHOST)], 2), 2);
        // No shadows and no areas: the ground's search stops before the display previews too.
        let shadows = shadow_run(&frame[..rest_end(&frame, 3) as usize]);
        assert_eq!(shadows, (1, 1), "no shadow in the ground, and no display preview in it");
    }

    #[test]
    fn display_run_is_the_display_previews() {
        let frame = [
            sprite(0),
            sprite(SPRITE_SHADOW),
            sprite(0),
            sprite(SPRITE_DISPLAY),
            sprite(SPRITE_DISPLAY),
            sprite(SPRITE_GHOST),
            sprite(SPRITE_LIGHT),
        ];
        assert_eq!(display_run(&frame), Some((3, 5)));
        assert_eq!(display_run(&[sprite(0), sprite(SPRITE_GHOST)]), None);
    }

    #[test]
    fn light_start_is_the_first_light_or_the_end() {
        assert_eq!(light_start(&[]), 0);
        assert_eq!(light_start(&[sprite(0), sprite(0)]), 2);
        assert_eq!(light_start(&[sprite(0), sprite(0), sprite(SPRITE_LIGHT), sprite(SPRITE_LIGHT)]), 2);
        assert_eq!(light_start(&[sprite(SPRITE_LIGHT)]), 0);
        assert_eq!(light_start(&[sprite(SPRITE_SHADOW), sprite(0), sprite(SPRITE_LIGHT)]), 2);
    }

    #[test]
    fn area_run_is_the_supply_areas() {
        let frame = [sprite(0), sprite(SPRITE_SHADOW), sprite(SPRITE_AREA), sprite(SPRITE_AREA), sprite(0)];
        assert_eq!(area_run(&frame), Some((2, 4)));
        assert_eq!(area_run(&[sprite(0), sprite(SPRITE_SHADOW), sprite(0)]), None);
    }

    /// The identity table strip, 256 x 16: pixel (x, y) is the colour that input `(x % 16, y, x / 16)`
    /// maps to.
    pub(crate) fn identity_strip() -> Vec<u8> {
        (0..256 * 16)
            .flat_map(|i| {
                let (x, y) = (i % 256, i / 256);
                [((x % 16) * 17) as u8, (y * 17) as u8, ((x / 16) * 17) as u8, 255]
            })
            .collect()
    }

    #[test]
    fn lut_texels_keeps_each_input_colour_at_its_texel() {
        let texels = lut_texels(&identity_strip());
        assert_eq!(texels.len(), 16 * 16 * 16 * 4);
        let texel = |r: usize, g: usize, b: usize| {
            let at = ((b * 16 + g) * 16 + r) * 4;
            [texels[at], texels[at + 1], texels[at + 2], texels[at + 3]]
        };
        assert_eq!(texel(3, 5, 7), [51, 85, 119, 255]);
        assert_eq!(texel(15, 0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn lighting_is_night_only_with_a_weight_or_darkness() {
        assert!(!Lighting::default().is_night());
        assert!(Lighting { lut_weight: 0.5, grey: 0.0 }.is_night());
        assert!(Lighting { lut_weight: 0.0, grey: 0.1 }.is_night());
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn night_table_keeps_day_colours_and_blacks_out_unlit_pixels() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        let region = renderer.add_sprite(1, 1, &[255, 255, 255, 255]).expect("room in the atlas");
        // A white sprite covering the 64 x 64 view (2 x 2 tiles at 32 pixels per tile, centred on 0).
        let sprite = SpriteInstance {
            tile: [-1, -1],
            size: [2.0, 2.0],
            uv_min: region.uv_min,
            uv_max: region.uv_max,
            layer: region.layer,
            tint: [1.0; 4],
            ..Default::default()
        };
        let view = View { centre: glam::DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 };
        let day = renderer.capture(&view, std::slice::from_ref(&sprite), &[]).expect("a day capture");

        // The identity table with full weight gives the day colours back, to a level.
        renderer.set_night_lut(&identity_strip(), 256, 16).expect("the table size");
        renderer.set_lighting(Lighting { lut_weight: 1.0, grey: 0.0 });
        let night = renderer.capture(&view, std::slice::from_ref(&sprite), &[]).expect("a night capture");
        assert!(day.iter().zip(&night).all(|(a, b)| a.abs_diff(*b) <= 1), "identity night differs from day");

        // A table that maps everything to black: with no lights, the night capture is black.
        let black: Vec<u8> = (0..256 * 16).flat_map(|_| [0, 0, 0, 255]).collect();
        renderer.set_night_lut(&black, 256, 16).expect("the table size");
        let dark = renderer.capture(&view, std::slice::from_ref(&sprite), &[]).expect("a dark capture");
        assert!(dark.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]), "unlit pixels aren't black");
    }

    /// Checks an overlay over a white 64 x 64 capture: a 16 x 16 picture at (8, 8), its left half opaque red
    /// and its right half transparent. The picture's opaque pixels are exact; every other pixel is the
    /// undimmed capture's colour halved, to a level, alpha kept.
    fn check_overlay(renderer: &mut Renderer) {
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
        let view = View { centre: glam::DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 };
        let sprites = std::slice::from_ref(&sprite);
        let base = renderer.capture(&view, sprites, &[]).expect("an undimmed capture");
        let rgba: Vec<u8> =
            (0..16 * 16).flat_map(|i| if i % 16 < 8 { [200, 10, 30, 255] } else { [0, 0, 0, 0] }).collect();
        renderer.set_overlay(Some(&Overlay { dim: 0.5, size: (16, 16), at: (8, 8), rgba }));
        let over = renderer.capture(&view, sprites, &[]).expect("a capture with the overlay");
        renderer.set_overlay(None);
        let back = renderer.capture(&view, sprites, &[]).expect("a capture after the overlay is cleared");
        assert!(base == back, "clearing the overlay leaves the frame as it was");
        for (i, px) in over.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 64, i / 64);
            let opaque = (8..16).contains(&x) && (8..24).contains(&y);
            if opaque {
                assert_eq!(px[..3], [200, 10, 30], "the picture's opaque pixel at ({x}, {y})");
            } else {
                for c in 0..3 {
                    let want = f32::from(base[i * 4 + c]) * 0.5;
                    assert!((f32::from(px[c]) - want).abs() <= 1.0, "({x}, {y}) channel {c}: {} not {want}", px[c]);
                }
            }
            assert_eq!(px[3], base[i * 4 + 3], "the alpha is kept at ({x}, {y})");
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn overlay_dims_the_frame_and_lays_the_picture_over_it() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        check_overlay(&mut renderer);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn overlay_works_at_night_too() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        renderer.set_night_lut(&identity_strip(), 256, 16).expect("the table size");
        renderer.set_lighting(Lighting { lut_weight: 1.0, grey: 0.0 });
        check_overlay(&mut renderer);
    }

    fn panel_at(rect: [f32; 4], centre: DVec2, pixels_per_tile: f64) -> Panel {
        Panel { after: 0, rect, centre, pixels_per_tile }
    }

    #[test]
    fn a_panel_centre_in_the_middle_of_the_window_keeps_its_camera() {
        let centre = DVec2::new(3.0, -2.0);
        let panel = panel_at([168.0, 118.0, 64.0, 64.0], centre, 64.0);
        assert_eq!(panel_camera(&panel, (400, 300)), centre);
    }

    #[test]
    fn a_panel_64_pixels_right_of_the_middle_is_one_tile_less_in_x() {
        let centre = DVec2::new(3.0, -2.0);
        let panel = panel_at([232.0, 118.0, 64.0, 64.0], centre, 64.0);
        assert_eq!(panel_camera(&panel, (400, 300)), centre - DVec2::new(1.0, 0.0));
    }

    #[test]
    fn a_panel_scissor_rounds_its_edges_and_keeps_what_is_inside() {
        assert_eq!(panel_scissor([10.4, 20.6, 30.0, 40.0], (100, 100)), Some([10, 21, 30, 40]));
    }

    #[test]
    fn a_panel_scissor_over_an_edge_is_clamped_to_the_window() {
        assert_eq!(panel_scissor([-10.0, 80.0, 30.0, 40.0], (100, 100)), Some([0, 80, 20, 20]));
    }

    #[test]
    fn a_panel_scissor_wholly_outside_the_window_is_none() {
        assert_eq!(panel_scissor([120.0, 10.0, 20.0, 20.0], (100, 100)), None);
        assert_eq!(panel_scissor([-30.0, 10.0, 20.0, 20.0], (100, 100)), None);
        assert_eq!(panel_scissor([10.0, 10.0, 0.0, 20.0], (100, 100)), None);
    }

    /// Checks a panel over a 64 x 64 window: a red sprite, larger than the panel's 32 x 32 rectangle at (16, 16),
    /// shows inside the rectangle only, and the interface quads lie around it: the green quad before the panel
    /// under it, the blue quad after the panel over it. A frame sprite off the window comes first in the buffer.
    fn check_panel(renderer: &mut Renderer) {
        let white = renderer.add_sprite(1, 1, &[255, 255, 255, 255]).expect("room in the atlas");
        let sprite = SpriteInstance {
            tile: [-1, -1],
            size: [2.0, 2.0],
            uv_min: white.uv_min,
            uv_max: white.uv_max,
            layer: white.layer,
            tint: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        };
        // A frame sprite of another colour, far off the window: the panel's sprites must follow it in the buffer.
        let frame = SpriteInstance { tile: [40, 40], tint: [0.0, 1.0, 0.0, 1.0], ..sprite };
        let view = View { centre: glam::DVec2::ZERO, pixels_per_tile: 32.0, ticks: 0.0 };
        let rect = [16.0, 16.0, 32.0, 32.0];
        let panel = Panel { after: 1, rect, centre: glam::DVec2::ZERO, pixels_per_tile: 32.0 };
        let region = renderer.add_ui_picture(1, 1, &[255, 255, 255, 255]).expect("a picture");
        let quad = |at: [f32; 2], size: [f32; 2], tint: [f32; 4]| UiQuad {
            at,
            size,
            region,
            tint,
            invert: false,
            turn: [0.0; 3],
        };
        renderer.set_ui(&[
            quad([0.0, 0.0], [64.0, 64.0], [0.0, 1.0, 0.0, 1.0]),
            quad([24.0, 24.0], [16.0, 16.0], [0.0, 0.0, 1.0, 1.0]),
        ]);
        renderer.set_panel(None, Vec::new());
        let without = renderer.capture(&view, &[frame], &[]).expect("a capture without the panel");
        renderer.set_panel(Some(panel), vec![sprite]);
        let with = renderer.capture(&view, &[frame], &[]).expect("a capture with the panel");
        renderer.set_panel(None, Vec::new());
        renderer.set_ui(&[]);
        let at = |px: &[u8], x: usize, y: usize| -> [u8; 3] {
            let i = (y * 64 + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 2);
        assert!(near(at(&with, 20, 20), [255, 0, 0]), "the sprite over the quad before the panel");
        assert!(near(at(&with, 32, 32), [0, 0, 255]), "the quad after the panel over the sprite");
        assert!(near(at(&with, 4, 4), [0, 255, 0]), "outside the panel, the quad only");
        for y in 0..64 {
            for x in 0..64 {
                let inside = (16..48).contains(&x) && (16..48).contains(&y);
                if !inside {
                    assert_eq!(at(&with, x, y), at(&without, x, y), "the pixel ({x}, {y}) outside the panel");
                }
            }
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_panel_shows_its_sprites_inside_its_rectangle_under_the_later_quads() {
        let mut renderer = Renderer::new_offscreen((64, 64)).expect("a Vulkan adapter");
        check_panel(&mut renderer);
    }
}
