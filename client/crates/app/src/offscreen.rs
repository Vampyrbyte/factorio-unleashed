//! `--offscreen`: draws one view with no window and writes it to a PNG, for comparing against the
//! game's own screenshot of the same view (tools/capture).
//!
//! The view is fixed (`--at`, `--zoom`, `--size`), as `game.take_screenshot` takes it. The picture is
//! taken once the world in view has settled: every chunk the view touches has its tiles, no sprite is
//! still loading, and nothing of that has changed for `SETTLE`.
//!
//! With `--sync`, the client prints `ready N` once the view has settled, then reads a tick from stdin
//! and draws the world as the bridge had it at that tick (messages of later ticks are skipped). A
//! caller can then take the game's own screenshot of the same tick.

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glam::DVec2;
use unleashed_protocol::ItemId;
use unleashed_render::Renderer;
use unleashed_world::CHUNK_SIZE;

use crate::camera::Camera;
use crate::game::Game;
use crate::graphics::Graphics;

/// How long the view must stay unchanged before it's taken.
const SETTLE: Duration = Duration::from_millis(1000);

pub struct Request {
    pub out: PathBuf,
    /// The view's centre, in tiles (Factorio's map position).
    pub at: DVec2,
    pub zoom: f64,
    pub size: (u32, u32),
    pub timeout: Duration,
    pub bridge_port: u16,
    pub binary: bool,
    pub factorio: Option<PathBuf>,
    /// `--daytime`: draw this time of day instead of the game's.
    pub daytime: Option<f32>,
    /// `--hand`: an item to hold, with its building preview shown.
    pub hand: Option<String>,
    /// `--cursor`: the preview's tile (default: `at`).
    pub cursor: Option<DVec2>,
    /// `--sync`: draw the tick read from stdin, once the view has settled (see the module docs).
    pub sync: bool,
}

/// What's known of the view so far; the picture is taken once this stops changing.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
struct Progress {
    chunks_with_tiles: usize,
    chunks_in_view: usize,
    sprites: usize,
    boxes: usize,
    pending: usize,
    terrain_pending: usize,
    graphics_ready: bool,
}

impl Progress {
    /// Whether the view is unchanged since `before`. The sprite count may wobble a little: items on
    /// belts, inserter hands and smoke come and go every tick (2% or 8 sprites, whichever is more).
    fn same_as(&self, before: &Progress) -> bool {
        let slack = (before.sprites / 50).max(8);
        Progress { sprites: before.sprites, ..*self } == *before && self.sprites.abs_diff(before.sprites) <= slack
    }

    fn complete(&self) -> bool {
        self.chunks_with_tiles == self.chunks_in_view
            && self.pending == 0
            && self.terrain_pending == 0
            && self.graphics_ready
    }
}

pub fn run(req: Request) -> Result<()> {
    let mut renderer = Renderer::new_offscreen(req.size)?;
    log::info!("offscreen GPU: {}", renderer.adapter_summary());
    let install = unleashed_assets::Install::find(req.factorio.clone()).context("finding the Factorio install")?;
    // No config is read here, so the language is the locale variables' (the captures' own config is not known).
    let language = install.language(None);
    let mut game = Game::connect(req.bridge_port, req.binary, false, Some(Graphics::new(install, language)))?;
    game.daytime = req.daytime;
    // Captures compare against the game's own frame of the same tick: movers are drawn at the tick.
    game.glide_movers = false;
    game.playing = false;
    game.hand.item = req.hand.as_deref().map(ItemId::normal);

    let mut camera = Camera::new();
    camera.centre = req.at;
    camera.set_zoom(req.zoom);
    let viewport = DVec2::new(req.size.0 as f64, req.size.1 as f64);
    let half_extent = viewport * 0.5 / camera.pixels_per_tile();
    let view = camera.view(viewport);

    let started = Instant::now();
    let mut last: Option<(Progress, Instant)> = None;
    let mut last_log = Instant::now();
    // `--sync`: the tick line from stdin (once asked for), and the tick it gave.
    let mut asked: Option<Receiver<std::io::Result<String>>> = None;
    let mut target: Option<u64> = None;
    loop {
        // The camera stays where it was asked to be, whatever the session's player position.
        let _ = game.update(&mut renderer);
        game.follow_camera(view.centre, half_extent);
        if req.hand.is_some() {
            let me = game.player_pose(game.world.tick as f64).map(|p| p.pos);
            let cursor = req.cursor.unwrap_or(req.at);
            game.preview = game.preview_as(cursor.into(), me, false);
            game.floor = game.floor_preview(cursor.into(), me, false);
        }
        let (sprites, boxes, _) = game.scene(view.centre, half_extent, game.world.tick as f64);
        let (n_sprites, n_boxes) = (sprites.len(), boxes.len());
        let progress = Progress {
            chunks_with_tiles: chunks_with_tiles(&game, view.centre, half_extent),
            chunks_in_view: chunks_in_view(view.centre, half_extent),
            sprites: n_sprites,
            boxes: n_boxes,
            pending: game.pending_sprites(),
            terrain_pending: game.terrain_pending(),
            graphics_ready: game.graphics_ready(),
        };
        let now = Instant::now();
        match last {
            Some((p, since)) if progress.same_as(&p) => {
                if progress.complete() && now - since >= SETTLE {
                    if !req.sync {
                        break;
                    }
                    if asked.is_none() {
                        println!("ready {}", game.world.tick);
                        std::io::stdout().flush().context("flushing the ready line")?;
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let mut line = String::new();
                            let read = std::io::stdin().read_line(&mut line).map(|_| line);
                            let _ = tx.send(read);
                        });
                        asked = Some(rx);
                    }
                }
            }
            _ => last = Some((progress, now)),
        }
        if target.is_none()
            && let Some(rx) = &asked
        {
            match rx.try_recv() {
                Ok(read) => {
                    let line = read.context("reading the tick from stdin")?;
                    let tick = parse_tick(&line)?;
                    if tick < game.world.tick {
                        bail!("the world is at tick {}, already past the tick {tick} asked for", game.world.tick);
                    }
                    target = Some(tick);
                    game.stop_at = Some(tick);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => bail!("reading the tick from stdin: the reader stopped"),
            }
        }
        // With a tick asked for, the view is drawn once the world has reached it.
        if target.is_some() && game.stopped() && progress.complete() {
            break;
        }
        if now - last_log >= Duration::from_secs(2) {
            log::info!("waiting for the view: {progress:?}");
            last_log = now;
        }
        if now - started > req.timeout {
            match target {
                Some(t) if !game.stopped() => bail!("no message past tick {t} arrived within {:?}", req.timeout),
                _ => bail!("the view didn't settle within {:?}: {progress:?}", req.timeout),
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let ticks = target.unwrap_or(game.world.tick);

    if req.hand.is_some() {
        let me = game.player_pose(ticks as f64).map(|p| p.pos);
        game.preview = game.preview_as(req.cursor.unwrap_or(req.at).into(), me, false);
        game.floor = game.floor_preview(req.cursor.unwrap_or(req.at).into(), me, false);
    }
    let (sprites, boxes, lighting) = game.scene(view.centre, half_extent, ticks as f64);
    renderer.set_lighting(lighting);
    let pixels = renderer.capture(&view, sprites, boxes)?;
    let (w, h) = req.size;
    let image = image::RgbaImage::from_raw(w, h, pixels).context("the capture's size doesn't match")?;
    image.save(&req.out).with_context(|| format!("writing {}", req.out.display()))?;
    log::info!(
        "wrote {} ({w}x{h}, centre {:.4},{:.4}, zoom {}, tick {}) after {:.1}s",
        req.out.display(),
        view.centre.x,
        view.centre.y,
        req.zoom,
        ticks,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// The tick a `--sync` client reads from stdin: a line holding a whole number, spaces and the line
/// end aside.
fn parse_tick(line: &str) -> Result<u64> {
    line.trim().parse().with_context(|| format!("the tick on stdin isn't a number: {line:?}"))
}

/// The chunks the view touches, as (x, y) ranges.
fn chunk_range(centre: DVec2, half_extent: DVec2) -> ((i32, i32), (i32, i32)) {
    let lo = ((centre - half_extent) / CHUNK_SIZE as f64).floor();
    // The far edge is exclusive: a view ending exactly on a chunk boundary doesn't touch the next one.
    let hi = ((centre + half_extent) / CHUNK_SIZE as f64).ceil() - 1.0;
    ((lo.x as i32, hi.x as i32), (lo.y as i32, hi.y as i32))
}

fn chunks_in_view(centre: DVec2, half_extent: DVec2) -> usize {
    let ((x0, x1), (y0, y1)) = chunk_range(centre, half_extent);
    ((x1 - x0 + 1) * (y1 - y0 + 1)) as usize
}

fn chunks_with_tiles(game: &Game, centre: DVec2, half_extent: DVec2) -> usize {
    let ((x0, x1), (y0, y1)) = chunk_range(centre, half_extent);
    let mut n = 0;
    for cy in y0..=y1 {
        for cx in x0..=x1 {
            if game.world.chunks.get(&(cx, cy)).is_some_and(|c| !c.tiles.is_empty()) {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tick_is_a_whole_number_on_its_line() {
        assert_eq!(parse_tick("123\n").unwrap(), 123);
        assert!(parse_tick("").is_err(), "an empty line (stdin closed) isn't a tick");
        assert!(parse_tick("x").is_err());
    }
}
