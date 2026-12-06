//! Factorio Unleashed client.
//!
//! Phase 0: a Wayland window with display settings and a free camera; the live game from the
//! bridge, drawn as tiles and entity boxes in their map colours (sprites come next).

mod belt_sim;
mod belts;
mod camera;
mod game;
mod graphics;
mod ground;
mod inserters;
mod keybinds;
mod lighting;
mod machines;
mod movers;
mod offscreen;
mod particles;
mod pick;
mod smoke;
mod stats;
mod terrain;
mod wires;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use glam::DVec2;
use unleashed_render::{Lighting, PresentMode, Renderer};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowId};

use camera::Camera;
use game::{Game, pose_velocity};
use stats::{FrameLog, FrameStats};

const USAGE: &str = "\
Usage: unleashed [options]

  --list-outputs            List monitors (Wayland outputs) and exit
  --fullscreen[=OUTPUT]     Start fullscreen, on OUTPUT (a name from --list-outputs) or the current one
  --present-mode MODE       fifo (vsync, default) | mailbox (low latency) | immediate (tearing) | fifo-relaxed
  --frame-latency N         Frames the GPU may queue ahead of the display (default 2)
  --zoom Z                  Start at zoom Z (1 = Factorio's default, 32 pixels per tile)
  --auto-pan PX_PER_SEC     Pan east at a constant speed (for judging smoothness)
  --stats-csv PATH          Write one CSV row per presented frame (timing, camera step) to PATH
  --exit-after SECONDS      Quit cleanly that long after the first frame is drawn (for tests)
  --bridge PORT             The bridge's UDP port (Factorio's --enable-lua-udp; default 34200)
  --offline                 Don't connect to the bridge (test grid only)
  --factorio PATH           The Factorio install whose graphics to use (default ~/factorio)
  --json                    Ask the bridge for JSON text instead of binary frames (for debugging)
  --offscreen OUT.png       No window: draw one view once it has loaded, write it to OUT.png, exit
                            (for comparing with the game's screenshots; see tools/capture)
    --at X,Y                  The view's centre in tiles (default 0,0)
    --size WxH                The image size in pixels (default 1024x1024)
    --timeout SECONDS         Give up if the view hasn't loaded by then (default 60)
  --daytime D               Draw this time of day (0 noon, 0.5 midnight) instead of the game's
  --help                    Show this

Keys: WASD/arrows pan, drag with left or middle mouse, the screen edges pan (fullscreen),
      wheel zooms (about the cursor; about the player when following), Home recentres,
      F follows the player, F11 fullscreen, F10 next present mode, Ctrl+Q quits.";

struct Options {
    list_outputs: bool,
    /// `Some(None)`: fullscreen on the current output; `Some(Some(name))`: on that output.
    fullscreen: Option<Option<String>>,
    present_mode: PresentMode,
    frame_latency: u32,
    auto_pan_px: f64,
    /// `--stats-csv`: the per-frame log's file.
    stats_csv: Option<std::path::PathBuf>,
    /// `--exit-after`: quit this many seconds after the first frame.
    exit_after: Option<f64>,
    zoom: f64,
    bridge_port: u16,
    offline: bool,
    json: bool,
    factorio: Option<std::path::PathBuf>,
    offscreen: Option<std::path::PathBuf>,
    at: DVec2,
    size: (u32, u32),
    timeout: f64,
    /// `--daytime`: draw this time of day instead of the game's.
    daytime: Option<f32>,
}

fn parse_args() -> Result<Options> {
    let mut opts = Options {
        list_outputs: false,
        fullscreen: None,
        present_mode: PresentMode::Fifo,
        frame_latency: 2,
        auto_pan_px: 0.0,
        stats_csv: None,
        exit_after: None,
        zoom: 1.0,
        bridge_port: unleashed_protocol::DEFAULT_BRIDGE_PORT,
        offline: false,
        json: false,
        factorio: None,
        offscreen: None,
        at: DVec2::ZERO,
        size: (1024, 1024),
        timeout: 60.0,
        daytime: None,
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
            "--stats-csv" => {
                let Some(v) = args.next() else { bail!("--stats-csv needs a path") };
                opts.stats_csv = Some(v.into());
            }
            "--exit-after" => {
                let Some(v) = args.next() else { bail!("--exit-after needs seconds") };
                opts.exit_after = Some(v.parse()?);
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
            "--daytime" => {
                let Some(v) = args.next() else { bail!("--daytime needs a value") };
                opts.daytime = Some(v.parse()?);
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

/// The refresh interval frames are paced to, in seconds: only under vsync, where each frame is
/// shown for whole intervals.
fn vsync_interval(window: &Window, renderer: &Renderer) -> Option<f64> {
    if !matches!(renderer.present_mode(), PresentMode::Fifo | PresentMode::FifoRelaxed) {
        return None;
    }
    let mhz = window.current_monitor()?.refresh_rate_millihertz()?;
    (mhz > 0).then(|| 1000.0 / mhz as f64)
}

struct App {
    opts: Options,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: Camera,
    stats: FrameStats,
    /// `--stats-csv`'s per-frame log, once the window is up.
    frame_log: Option<FrameLog>,
    last_tick: Instant,
    modifiers: ModifiersState,
    cursor: DVec2,
    /// Whether the cursor is over the window (for edge scrolling).
    cursor_inside: bool,
    dragging: bool,
    /// The display's refresh interval in seconds, if known (for pacing camera motion).
    refresh: Option<f64>,
    /// The last frame's camera centre (unsnapped and snapped) and zoom, for the pan stats.
    last_view: Option<(DVec2, DVec2, f64)>,
    game: Option<Game>,
    /// The camera follows the controlled character.
    follow: bool,
    error: Option<anyhow::Error>,
}

impl App {
    fn new(opts: Options) -> Self {
        let mut camera = Camera::new();
        camera.auto_pan_px = opts.auto_pan_px;
        camera.set_zoom(opts.zoom);
        Self {
            opts,
            window: None,
            renderer: None,
            camera,
            stats: FrameStats::new(),
            frame_log: None,
            last_tick: Instant::now(),
            modifiers: ModifiersState::empty(),
            cursor: DVec2::ZERO,
            cursor_inside: false,
            dragging: false,
            refresh: None,
            last_view: None,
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

        if let Some(path) = &self.opts.stats_csv {
            self.frame_log = Some(FrameLog::create(path)?);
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
            let mut game = Game::connect(self.opts.bridge_port, !self.opts.json, graphics)?;
            game.daytime = self.opts.daytime;
            self.game = Some(game);
        }
        self.refresh = vsync_interval(&window, &renderer);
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
            KeyCode::Home if pressed => {
                self.follow = false;
                self.camera.jump_to(DVec2::ZERO);
            }
            KeyCode::KeyF if pressed => {
                self.follow = !self.follow;
                self.camera.stop_following();
                log::info!("follow player: {}", self.follow);
            }
            KeyCode::F11 if pressed => self.toggle_fullscreen(),
            KeyCode::F10 if pressed => self.next_present_mode(),
            KeyCode::KeyQ if pressed && self.modifiers.control_key() => event_loop.exit(),
            _ => {}
        }
    }

    /// Whether `--exit-after` has passed, `now` being after the first frame was presented.
    fn exit_due(&self, now: Instant) -> bool {
        match (self.opts.exit_after, self.stats.first_presented()) {
            (Some(limit), Some(t0)) => (now - t0).as_secs_f64() >= limit,
            _ => false,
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
        let dt = stats::paced_dt((now - self.last_tick).as_secs_f64(), self.refresh).min(0.1);
        self.last_tick = now;

        let (w, h) = renderer.size();
        let viewport = DVec2::new(w as f64, h as f64);
        // Edge scrolling only fullscreen: in a window, the cursor crosses the edges on its way
        // elsewhere.
        self.camera.edge = DVec2::ZERO;
        if self.cursor_inside && !self.dragging && window.fullscreen().is_some() {
            let e = camera::EDGE_SCROLL_PX;
            let axis = |p: f64, size: f64| -> f64 {
                if p < e {
                    -1.0
                } else if p >= size - e {
                    1.0
                } else {
                    0.0
                }
            };
            self.camera.edge = DVec2::new(axis(self.cursor.x, viewport.x), axis(self.cursor.y, viewport.y));
        }
        if (self.camera.panning() || self.dragging) && self.follow {
            self.follow = false;
            self.camera.stop_following();
            log::info!("follow player: off (moved by hand; F turns it back on)");
        }
        self.camera.update(dt, viewport);
        let half_extent = viewport * 0.5 / self.camera.pixels_per_tile();
        let mut boxes: &[unleashed_render::BoxInstance] = &[];
        let mut sprites: &[unleashed_render::SpriteInstance] = &[];
        let mut lighting = Lighting::default();
        let mut shown = true;
        let mut applied = None;
        let mut ticks = 0.0;
        if let Some(game) = self.game.as_mut() {
            ticks = game.animation_ticks(now);
            if let Some(p) = game.update(renderer) {
                self.camera.jump_to(p);
            }
            applied = game.oldest_applied.take();
            if self.follow
                && let Some(pose) = game.player_pose(ticks)
            {
                self.camera.follow_now(DVec2::from(pose.pos), pose_velocity(&pose), dt);
            }
            game.follow_camera(self.camera.centre, half_extent);
            lighting = game.scene(self.camera.centre, half_extent, ticks).2;
            // After the scene, so what it asked for counts as pending.
            shown = game.revealed(now);
            (sprites, boxes) = game.last_scene();
        }
        let mut view = self.camera.view(viewport);
        view.ticks = ticks;
        let zoom = self.camera.zoom();
        // The camera's step this frame, if measured (not on the first frame or after a zoom).
        let mut step = None;
        if let Some((raw, snapped, z)) = self.last_view
            && z == zoom
        {
            let ppt = view.pixels_per_tile;
            let measured = ((self.camera.centre - raw).length() * ppt, (view.centre - snapped).length() * ppt);
            self.stats.camera_step(measured.0, measured.1);
            step = Some(measured);
        }
        self.last_view = Some((self.camera.centre, view.centre, zoom));
        renderer.set_lighting(lighting);
        if !shown {
            renderer.draw_blank(frame);
        } else {
            renderer.draw(frame, &view, sprites, boxes);
        }
        let submitted = Instant::now();
        let interval = self.stats.presented(submitted);
        if let Some(log) = self.frame_log.as_mut() {
            let t0 = self.stats.first_presented().unwrap_or(submitted);
            let (raw, snapped) = step.unwrap_or((0.0, 0.0));
            let skipped = self.stats.take_skipped_row();
            log.row((submitted - t0).as_secs_f64() * 1000.0, interval * 1000.0, raw, snapped, skipped);
        }
        if let Some(received) = applied {
            self.stats.net_applied(received, submitted);
        }
        if let Some(line) = self.stats.report(Instant::now()) {
            let net = match &self.game {
                None => "offline".to_string(),
                Some(g) if !g.connected() => "waiting for the bridge".to_string(),
                Some(g) => format!("tick {} | {} chunks", g.world.tick, g.world.chunks.len()),
            };
            log::info!("{line} | {:?} {}x{} zoom {:.3} | {net}", renderer.present_mode(), w, h, zoom);
            // Present mode and output can change at run time.
            self.refresh = vsync_interval(window, renderer);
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
                self.cursor_inside = true;
            }
            WindowEvent::CursorEntered { .. } => self.cursor_inside = true,
            WindowEvent::CursorLeft { .. } => self.cursor_inside = false,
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
                    // Following, zoom about the player (the centre), as the game does.
                    let anchor = if self.follow { DVec2::new(w as f64, h as f64) * 0.5 } else { self.cursor };
                    self.camera.zoom_at(steps, anchor);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.error = Some(e);
                    event_loop.exit();
                } else if self.exit_due(Instant::now()) {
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
            daytime: opts.daytime,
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
