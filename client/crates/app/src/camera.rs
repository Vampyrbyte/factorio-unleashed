//! The client's own camera. It runs at the display's refresh rate, independent of game ticks
//! (PLAN.md, "Presentation first").

use glam::DVec2;
use unleashed_render::{PIXELS_PER_TILE_AT_ZOOM_1, View};

/// Zoom limits and step. Placeholders: Factorio's exact zoom steps and limits are still to be
/// measured from the game and matched.
const MIN_ZOOM: f64 = 0.03125;
const MAX_ZOOM: f64 = 8.0;
const ZOOM_STEP: f64 = 1.1;

/// Keyboard pan speed, in physical pixels per second (so it feels the same at any zoom).
const PAN_SPEED_PX: f64 = 1600.0;

#[derive(Default, Clone, Copy)]
pub struct PanKeys {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
}

impl PanKeys {
    pub fn any(&self) -> bool {
        self.left || self.right || self.up || self.down
    }
}

/// How quickly the camera catches up with a followed target (1/s). The target only moves once a
/// tick, so the camera eases toward it instead of stepping with it.
const FOLLOW_RATE: f64 = 25.0;

pub struct Camera {
    /// World position at the screen centre, in tiles, before pixel snapping.
    pub centre: DVec2,
    pub zoom: f64,
    pub keys: PanKeys,
    /// Constant pan to the east, in physical pixels per second (testing smoothness by eye or by tool).
    pub auto_pan_px: f64,
}

impl Camera {
    pub fn new() -> Self {
        Self { centre: DVec2::ZERO, zoom: 1.0, keys: PanKeys::default(), auto_pan_px: 0.0 }
    }

    pub fn pixels_per_tile(&self) -> f64 {
        PIXELS_PER_TILE_AT_ZOOM_1 * self.zoom
    }

    /// Advances keyboard panning by `dt` seconds.
    pub fn update(&mut self, dt: f64) {
        let k = self.keys;
        let dir = DVec2::new((k.right as i32 - k.left as i32) as f64, (k.down as i32 - k.up as i32) as f64);
        if dir != DVec2::ZERO {
            self.centre += dir.normalize() * PAN_SPEED_PX * dt / self.pixels_per_tile();
        }
        self.centre.x += self.auto_pan_px * dt / self.pixels_per_tile();
    }

    /// Eases the camera toward `target` (tiles) over `dt` seconds. Far jumps (teleports, a new
    /// session) are taken at once.
    pub fn follow(&mut self, target: DVec2, dt: f64) {
        if self.centre.distance(target) > 64.0 {
            self.centre = target;
        } else {
            self.centre += (target - self.centre) * (1.0 - (-FOLLOW_RATE * dt).exp());
        }
    }

    /// Moves the camera by a mouse drag of `delta` physical pixels (the world follows the cursor).
    pub fn drag(&mut self, delta: DVec2) {
        self.centre -= delta / self.pixels_per_tile();
    }

    /// Zooms by `steps` notches, keeping the world point under `cursor` (physical pixels from the
    /// top-left of a `viewport`-sized target) where it is.
    pub fn zoom_at(&mut self, steps: f64, cursor: DVec2, viewport: DVec2) {
        let before = self.screen_to_world(cursor, viewport);
        self.zoom = (self.zoom * ZOOM_STEP.powf(steps)).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.screen_to_world(cursor, viewport);
        self.centre += before - after;
    }

    fn screen_to_world(&self, p: DVec2, viewport: DVec2) -> DVec2 {
        self.centre + (p - viewport * 0.5) / self.pixels_per_tile()
    }

    /// The view to render (at tick 0: the caller sets the animation time), snapped so world pixel edges fall on physical pixel edges: sprites stay
    /// crisp and don't shimmer while panning. `viewport` is the render target size in pixels.
    pub fn view(&self, viewport: DVec2) -> View {
        let ppt = self.pixels_per_tile();
        // The world's position of the target's top-left corner, in pixels, rounded to whole pixels.
        let corner_px = (self.centre * ppt - viewport * 0.5).round();
        View { centre: (corner_px + viewport * 0.5) / ppt, pixels_per_tile: ppt, ticks: 0.0 }
    }
}
