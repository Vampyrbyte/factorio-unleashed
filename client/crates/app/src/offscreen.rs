//! `--offscreen`: draws one view with no window and writes it to a PNG, for comparing against the
//! game's own screenshot of the same view (tools/capture).
//!
//! The view is fixed (`--at`, `--zoom`, `--size`), as `game.take_screenshot` takes it. The picture is
//! taken once the world in view has settled: every chunk the view touches has its tiles, no sprite is
//! still loading, and nothing of that has changed for `SETTLE`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glam::DVec2;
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
    let mut game = Game::connect(req.bridge_port, req.binary, Some(Graphics::new(install)))?;
    game.daytime = req.daytime;
    // Captures compare against the game's own frame of the same tick: movers are drawn at the tick.
    game.glide_movers = false;
    game.playing = false;
    game.hand.item = req.hand.clone();

    let mut camera = Camera::new();
    camera.centre = req.at;
    camera.set_zoom(req.zoom);
    let viewport = DVec2::new(req.size.0 as f64, req.size.1 as f64);
    let half_extent = viewport * 0.5 / camera.pixels_per_tile();
    let view = camera.view(viewport);

    let started = Instant::now();
    let mut last: Option<(Progress, Instant)> = None;
    let mut last_log = Instant::now();
    loop {
        // The camera stays where it was asked to be, whatever the session's player position.
        let _ = game.update(&mut renderer);
        game.follow_camera(view.centre, half_extent);
        if req.hand.is_some() {
            let me = game.player_pose(game.world.tick as f64).map(|p| p.pos);
            let cursor = req.cursor.unwrap_or(req.at);
            game.preview = game.work_out_preview(cursor.into(), me, false);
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
                    break;
                }
            }
            _ => last = Some((progress, now)),
        }
        if now - last_log >= Duration::from_secs(2) {
            log::info!("waiting for the view: {progress:?}");
            last_log = now;
        }
        if now - started > req.timeout {
            bail!("the view didn't settle within {:?}: {progress:?}", req.timeout);
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    if req.hand.is_some() {
        let me = game.player_pose(game.world.tick as f64).map(|p| p.pos);
        game.preview = game.work_out_preview(req.cursor.unwrap_or(req.at).into(), me, false);
    }
    let (sprites, boxes, lighting) = game.scene(view.centre, half_extent, game.world.tick as f64);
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
        game.world.tick,
        started.elapsed().as_secs_f64()
    );
    Ok(())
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
