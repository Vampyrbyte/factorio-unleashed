//! Factorio Unleashed client.
//!
//! Phase 0: a Wayland window with display settings and a free camera; the live game from the
//! bridge, drawn as tiles and entity boxes in their map colours (sprites come next).

mod belts;
mod camera;
mod game;
mod graphics;
mod offscreen;
mod stats;
mod terrain;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use glam::DVec2;
use unleashed_render::{PresentMode, Renderer};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowId};

use camera::Camera;
use game::Game;
use stats::FrameStats;

const USAGE: &str = "\
Usage: unleashed [options]

  --list-outputs            List monitors (Wayland outputs) and exit
  --fullscreen[=OUTPUT]     Start fullscreen, on OUTPUT (a name from --list-outputs) or the current one
  --present-mode MODE       fifo (vsync, default) | mailbox (low latency) | immediate (tearing) | fifo-relaxed
  --frame-latency N         Frames the GPU may queue ahead of the display (default 2)
  --zoom Z                  Start at zoom Z (1 = Factorio's default, 32 pixels per tile)
  --auto-pan PX_PER_SEC     Pan east at a constant speed (for judging smoothness)
  --bridge PORT             The bridge's UDP port (Factorio's --enable-lua-udp; default 34200)
  --offline                 Don't connect to the bridge (test grid only)
  --factorio PATH           The Factorio install whose graphics to use (default ~/factorio)
  --json                    Ask the bridge for JSON text instead of binary frames (for debugging)
  --offscreen OUT.png       No window: draw one view once it has loaded, write it to OUT.png, exit
                            (for comparing with the game's screenshots; see tools/capture)
    --at X,Y                  The view's centre in tiles (default 0,0)
    --size WxH                The image size in pixels (default 1024x1024)
    --timeout SECONDS         Give up if the view hasn't loaded by then (default 60)
  --help                    Show this

Keys: WASD/arrows pan, drag with left or middle mouse, wheel zooms, Home recentres,
      F follows the player, F11 fullscreen, F10 next present mode, Ctrl+Q quits.";

struct Options {
    list_outputs: bool,
    /// `Some(None)`: fullscreen on the current output; `Some(Some(name))`: on that output.
    fullscreen: Option<Option<String>>,
    present_mode: PresentMode,
    frame_latency: u32,
    auto_pan_px: f64,
    zoom: f64,
    bridge_port: u16,
    offline: bool,
    json: bool,
    factorio: Option<std::path::PathBuf>,
    offscreen: Option<std::path::PathBuf>,
    at: DVec2,
    size: (u32, u32),
    timeout: f64,
}

fn parse_args() -> Result<Options> {
    let mut opts = Options {
        list_outputs: false,
        fullscreen: None,
        present_mode: PresentMode::Fifo,
        frame_latency: 2,
        auto_pan_px: 0.0,
        zoom: 1.0,
        bridge_port: unleashed_protocol::DEFAULT_BRIDGE_PORT,
        offline: false,
        json: false,
        factorio: None,
        offscreen: None,
        at: DVec2::ZERO,
        size: (1024, 1024),
        timeout: 60.0,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--list-outputs" => opts.list_outputs = true,
            "--fullscreen" => opts.fullscreen = Some(None),
            s if s.starts_with("--fullscreen=") => opts.fullscreen = Some(Some(s["--fullscreen=".len()..].to_string())),
            "--present-mode" => {
                let Some(v) = args.next() else { bail!("--present-mode needs a value") };
                opts.present_mode = parse_present_mode(&v)?;
            }
            "--auto-pan" => {
                let Some(v) = args.next() else { bail!("--auto-pan needs a value") };
                opts.auto_pan_px = v.parse()?;
            }
            "--offline" => opts.offline = true,
            "--zoom" => {
                let Some(v) = args.next() else { bail!("--zoom needs a value") };
                opts.zoom = v.parse()?;
            }
            "--json" => opts.json = true,
            "--factorio" => {
                let Some(v) = args.next() else { bail!("--factorio needs a path") };
                opts.factorio = Some(v.into());
            }
            "--bridge" => {
                let Some(v) = args.next() else { bail!("--bridge needs a port") };
                opts.bridge_port = v.parse()?;
            }
            "--offscreen" => {
                let Some(v) = args.next() else { bail!("--offscreen needs an output path") };
                opts.offscreen = Some(v.into());
            }
            "--at" => {
                let Some(v) = args.next() else { bail!("--at needs X,Y") };
                let Some((x, y)) = v.split_once(',') else { bail!("--at needs X,Y, got {v:?}") };
                opts.at = DVec2::new(x.trim().parse()?, y.trim().parse()?);
            }
            "--size" => {
                let Some(v) = args.next() else { bail!("--size needs WxH") };
                let Some((w, h)) = v.split_once('x') else { bail!("--size needs WxH, got {v:?}") };
                opts.size = (w.parse()?, h.parse()?);
            }
            "--timeout" => {
                let Some(v) = args.next() else { bail!("--timeout needs seconds") };
                opts.timeout = v.parse()?;
            }
            "--frame-latency" => {
                let Some(v) = args.next() else { bail!("--frame-latency needs a value") };
                opts.frame_latency = v.parse()?;
            }
            other => bail!("unknown option {other:?}\n\n{USAGE}"),
        }
    }
    Ok(opts)
}

fn parse_present_mode(s: &str) -> Result<PresentMode> {
    Ok(match s {
        "fifo" => PresentMode::Fifo,
        "fifo-relaxed" => PresentMode::FifoRelaxed,
        "mailbox" => PresentMode::Mailbox,
        "immediate" => PresentMode::Immediate,
        _ => bail!("unknown present mode {s:?} (fifo, fifo-relaxed, mailbox, immediate)"),
    })
}

fn describe_monitor(m: &MonitorHandle) -> String {
    let size = m.size();
    let hz = m.refresh_rate_millihertz().map_or("?".to_string(), |mhz| format!("{:.2}", mhz as f64 / 1000.0));
    format!(
        "{}: {}x{} @ {} Hz, scale {}",
        m.name().unwrap_or_else(|| "(unnamed)".into()),
        size.width,
        size.height,
        hz,
        m.scale_factor()
    )
}

struct App {
    opts: Options,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: Camera,
    stats: FrameStats,
    last_tick: Instant,
    modifiers: ModifiersState,
    cursor: DVec2,
    dragging: bool,
    game: Option<Game>,
    /// The camera follows the controlled character.
    follow: bool,
    error: Option<anyhow::Error>,
}

impl App {
    fn new(opts: Options) -> Self {
        let mut camera = Camera::new();
        camera.auto_pan_px = opts.auto_pan_px;
        camera.zoom = opts.zoom;
        Self {
            opts,
            window: None,
            renderer: None,
            camera,
            stats: FrameStats::new(),
            last_tick: Instant::now(),
            modifiers: ModifiersState::empty(),
            cursor: DVec2::ZERO,
            dragging: false,
            game: None,
            follow: true,
            error: None,
        }
    }

    fn find_output(event_loop: &ActiveEventLoop, name: &str) -> Option<MonitorHandle> {
        event_loop.available_monitors().find(|m| m.name().as_deref() == Some(name))
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if self.opts.list_outputs {
            for m in event_loop.available_monitors() {
                println!("{}", describe_monitor(&m));
            }
            event_loop.exit();
            return Ok(());
        }

        let mut attrs = Window::default_attributes().with_title("Factorio Unleashed");
        if let Some(output) = &self.opts.fullscreen {
            let monitor = match output {
                Some(name) => match Self::find_output(event_loop, name) {
                    Some(m) => Some(m),
                    None => bail!("no output named {name:?} (see --list-outputs)"),
                },
                None => None,
            };
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(monitor)));
        }
        let window = Arc::new(event_loop.create_window(attrs)?);
        let size = window.inner_size();
        let renderer =
            Renderer::new(window.clone(), (size.width, size.height), self.opts.present_mode, self.opts.frame_latency)?;
        log::info!("GPU: {}", renderer.adapter_summary());
        log::info!("present mode {:?} (supported: {:?})", renderer.present_mode(), renderer.supported_present_modes());
        if let Some(m) = window.current_monitor() {
            log::info!("output {}", describe_monitor(&m));
        }
        if !self.opts.offline {
            let graphics = match unleashed_assets::Install::find(self.opts.factorio.clone()) {
                Ok(install) => Some(graphics::Graphics::new(install)),
                Err(e) => {
                    log::warn!("no sprites, drawing boxes: {e:#}");
                    None
                }
            };
            self.game = Some(Game::connect(self.opts.bridge_port, !self.opts.json, graphics)?);
        }
        self.window = Some(window);
        self.renderer = Some(renderer);
        self.last_tick = Instant::now();
        Ok(())
    }

    fn toggle_fullscreen(&self) {
        if let Some(w) = &self.window {
            let next = if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(w.current_monitor())) };
            w.set_fullscreen(next);
        }
    }

    fn next_present_mode(&mut self) {
        let Some(r) = self.renderer.as_mut() else { return };
        let order = [PresentMode::Fifo, PresentMode::Mailbox, PresentMode::Immediate, PresentMode::FifoRelaxed];
        let supported: Vec<_> = order.into_iter().filter(|m| r.supported_present_modes().contains(m)).collect();
        let i = supported.iter().position(|m| *m == r.present_mode()).unwrap_or(0);
        let mode = r.set_present_mode(supported[(i + 1) % supported.len()]);
        log::info!("present mode {mode:?}");
    }

    fn key(&mut self, code: KeyCode, pressed: bool, event_loop: &ActiveEventLoop) {
        let keys = &mut self.camera.keys;
        match code {
            KeyCode::KeyA | KeyCode::ArrowLeft => keys.left = pressed,
            KeyCode::KeyD | KeyCode::ArrowRight => keys.right = pressed,
            KeyCode::KeyW | KeyCode::ArrowUp => keys.up = pressed,
            KeyCode::KeyS | KeyCode::ArrowDown => keys.down = pressed,
            KeyCode::Home if pressed => self.camera.centre = DVec2::ZERO,
            KeyCode::KeyF if pressed => {
                self.follow = !self.follow;
                log::info!("follow player: {}", self.follow);
            }
            KeyCode::F11 if pressed => self.toggle_fullscreen(),
            KeyCode::F10 if pressed => self.next_present_mode(),
            KeyCode::KeyQ if pressed && self.modifiers.control_key() => event_loop.exit(),
            _ => {}
        }
    }

    fn redraw(&mut self) -> Result<()> {
        let (Some(window), Some(renderer)) = (&self.window, self.renderer.as_mut()) else { return Ok(()) };
        // Wait for an image first, then gather the newest state: less latency than the other
        // way round (the wait is up to a frame).
        let Some(frame) = renderer.acquire()? else {
            self.stats.skipped();
            window.request_redraw();
            return Ok(());
        };
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f64().min(0.1);
        self.last_tick = now;
        let manual = self.camera.keys.any() || self.dragging || self.camera.auto_pan_px != 0.0;
        if manual && self.follow {
            self.follow = false;
            log::info!("follow player: off (moved by hand; F turns it back on)");
        }
        self.camera.update(dt);

        let (w, h) = renderer.size();
        let viewport = DVec2::new(w as f64, h as f64);
        let half_extent = viewport * 0.5 / self.camera.pixels_per_tile();
        let mut boxes: &[unleashed_render::BoxInstance] = &[];
        let mut sprites: &[unleashed_render::SpriteInstance] = &[];
        let mut applied = None;
        let mut ticks = 0.0;
        if let Some(game) = self.game.as_mut() {
            ticks = game.animation_ticks(now);
            if let Some(p) = game.update(renderer) {
                self.camera.centre = p;
            }
            applied = game.oldest_applied.take();
            if self.follow
                && let Some(p) = game.player_position()
            {
                self.camera.follow(p, dt);
            }
            game.follow_camera(self.camera.centre, half_extent);
            (sprites, boxes) = game.scene(self.camera.centre, half_extent);
        }
        let mut view = self.camera.view(viewport);
        view.ticks = ticks;
        renderer.draw(frame, &view, sprites, boxes);
        let submitted = Instant::now();
        self.stats.presented(submitted);
        if let Some(received) = applied {
            self.stats.net_applied(received, submitted);
        }
        if let Some(line) = self.stats.report(Instant::now()) {
            let net = match &self.game {
                None => "offline".to_string(),
                Some(g) if !g.connected() => "waiting for the bridge".to_string(),
                Some(g) => format!("tick {} | {} chunks", g.world.tick, g.world.chunks.len()),
            };
            log::info!("{line} | {:?} {}x{} zoom {:.3} | {net}", renderer.present_mode(), w, h, self.camera.zoom);
        }
        window.request_redraw();
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && self.error.is_none()
            && let Err(e) = self.init(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && !event.repeat
                {
                    self.key(code, event.state == ElementState::Pressed, event_loop);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = DVec2::new(position.x, position.y);
                if self.dragging {
                    self.camera.drag(p - self.cursor);
                }
                self.cursor = p;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left | MouseButton::Middle, .. } => {
                self.dragging = state == ElementState::Pressed;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 50.0,
                };
                if let Some(r) = &self.renderer {
                    let (w, h) = r.size();
                    self.camera.zoom_at(steps, self.cursor, DVec2::new(w as f64, h as f64));
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.error = Some(e);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn"))
        .init();
    let opts = parse_args()?;
    if let Some(out) = opts.offscreen.clone() {
        return offscreen::run(offscreen::Request {
            out,
            at: opts.at,
            zoom: opts.zoom,
            size: opts.size,
            timeout: Duration::from_secs_f64(opts.timeout),
            bridge_port: opts.bridge_port,
            binary: !opts.json,
            factorio: opts.factorio,
        });
    }
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(opts);
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
