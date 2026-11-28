//! The client's own camera. It runs at the display's refresh rate, independent of game ticks
//! (PLAN.md, "Presentation first").
//!
//! Everything that moves it (keys, edge scroll, zoom, follow) eases continuously and then
//! settles exactly, so a still camera is bit-for-bit still: sub-pixel creep would make the pixel
//! snapping flick between two positions.

use glam::DVec2;
use unleashed_render::{PIXELS_PER_TILE_AT_ZOOM_1, View};

/// Zoom limits, roughly Factorio's game view: zoomed in, a tile is 128 pixels (twice the size
/// of its high-resolution sprites); zoomed out, a 1440-pixel-high view shows 180 tiles, about
/// where the game switches to the map. (Further out the bridge would stream too much.)
pub const MIN_ZOOM: f64 = 0.25;
pub const MAX_ZOOM: f64 = 4.0;
/// Zoom factor per mouse-wheel notch.
const ZOOM_STEP: f64 = 1.1;
/// How fast an animated zoom closes on its target, in log space (1/s): most of a notch in
/// ~100 ms, like the game's.
const ZOOM_RATE: f64 = 20.0;

/// Keyboard and edge-scroll pan speed, in physical pixels per second (so it feels the same at
/// any zoom).
const PAN_SPEED_PX: f64 = 1600.0;
/// How fast the pan velocity reaches the keys' (1/s): a ~100 ms ramp at start and a short
/// glide at release, instead of a jolt that reads as a dropped frame.
const PAN_RATE: f64 = 30.0;
/// Edge-scroll band at the screen border, in physical pixels.
pub const EDGE_SCROLL_PX: f64 = 4.0;

/// Stiffness of the follow spring (rad/s). Critically damped: settles in ~0.3 s without
/// overshoot, and filters the target's 60 Hz steps out of the camera's motion.
const FOLLOW_OMEGA: f64 = 15.0;
/// A target further than this (tiles) is jumped to: a teleport or a new surface.
const FOLLOW_JUMP: f64 = 64.0;
/// Samples further apart than this (ticks) give no velocity: the player was still in between.
const FOLLOW_MAX_GAP: u64 = 30;

/// Settling thresholds: below these the motion is finished and snapped to its end.
const SETTLE_TILES: f64 = 1e-4;
const SETTLE_TILES_PER_SEC: f64 = 1e-3;
const SETTLE_PX_PER_SEC: f64 = 1.0;
const SETTLE_ZOOM: f64 = 1e-4;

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

    fn dir(&self) -> DVec2 {
        DVec2::new((self.right as i32 - self.left as i32) as f64, (self.down as i32 - self.up as i32) as f64)
    }
}

/// Follow mode's state: the target's latest tick sample, and the camera's own velocity.
struct Follow {
    sample: DVec2,
    tick: u64,
    /// The target's velocity from its last two samples, in tiles per second.
    target_velocity: DVec2,
    velocity: DVec2,
}

pub struct Camera {
    /// World position at the screen centre, in tiles, before pixel snapping.
    pub centre: DVec2,
    zoom: f64,
    pub keys: PanKeys,
    /// Edge-scroll direction (-1, 0 or 1 per axis), set by the app from the cursor.
    pub edge: DVec2,
    /// Constant pan to the east, in physical pixels per second (testing smoothness by eye or by tool).
    pub auto_pan_px: f64,
    /// Keyboard/edge pan velocity, in physical pixels per second.
    pan_velocity: DVec2,
    /// The zoom target is `zoom_base * ZOOM_STEP^zoom_notches`: counting notches, not
    /// multiplying, brings the zoom back to exactly where it started (1 stays exactly 1).
    zoom_base: f64,
    zoom_notches: f64,
    /// The screen point (physical pixels from the top-left) that stays put while zooming.
    zoom_anchor: DVec2,
    follow: Option<Follow>,
}

impl Camera {
    pub fn new() -> Self {
        Self {
            centre: DVec2::ZERO,
            zoom: 1.0,
            keys: PanKeys::default(),
            edge: DVec2::ZERO,
            auto_pan_px: 0.0,
            pan_velocity: DVec2::ZERO,
            zoom_base: 1.0,
            zoom_notches: 0.0,
            zoom_anchor: DVec2::ZERO,
            follow: None,
        }
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Sets the zoom at once, without animation or limits (start-up and offscreen captures).
    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom = zoom;
        self.zoom_base = zoom;
        self.zoom_notches = 0.0;
    }

    pub fn zoom_target(&self) -> f64 {
        self.zoom_base * ZOOM_STEP.powf(self.zoom_notches)
    }

    pub fn pixels_per_tile(&self) -> f64 {
        PIXELS_PER_TILE_AT_ZOOM_1 * self.zoom
    }

    /// Whether the user is moving the camera by hand (which ends follow mode).
    pub fn panning(&self) -> bool {
        self.keys.any() || self.edge != DVec2::ZERO || self.auto_pan_px != 0.0
    }

    /// Advances panning and the zoom animation by `dt` seconds, for a `viewport`-sized target
    /// (physical pixels).
    pub fn update(&mut self, dt: f64, viewport: DVec2) {
        self.animate_zoom(dt, viewport);

        let dir = self.keys.dir() + self.edge;
        let want = dir.normalize_or_zero() * PAN_SPEED_PX;
        self.pan_velocity += (want - self.pan_velocity) * (1.0 - (-PAN_RATE * dt).exp());
        if want == DVec2::ZERO && self.pan_velocity.length() < SETTLE_PX_PER_SEC {
            self.pan_velocity = DVec2::ZERO;
        }
        let ppt = self.pixels_per_tile();
        self.centre += self.pan_velocity * dt / ppt;
        self.centre.x += self.auto_pan_px * dt / ppt;
    }

    fn animate_zoom(&mut self, dt: f64, viewport: DVec2) {
        let target = self.zoom_target();
        if self.zoom == target {
            return;
        }
        let before = self.screen_to_world(self.zoom_anchor, viewport);
        let (from, to) = (self.zoom.ln(), target.ln());
        if (to - from).abs() < SETTLE_ZOOM {
            self.zoom = target;
        } else {
            self.zoom = (from + (to - from) * (1.0 - (-ZOOM_RATE * dt).exp())).exp();
        }
        let after = self.screen_to_world(self.zoom_anchor, viewport);
        self.centre += before - after;
    }

    /// Zooms by `steps` notches (animated by `update`), keeping the world point under `anchor`
    /// (physical pixels from the top-left) where it is. In follow mode the anchor should be the
    /// screen centre, where the target is.
    pub fn zoom_at(&mut self, steps: f64, anchor: DVec2) {
        let step = ZOOM_STEP.ln();
        let lo = (MIN_ZOOM / self.zoom_base).ln() / step;
        let hi = (MAX_ZOOM / self.zoom_base).ln() / step;
        // Whole notches land exactly on whole notches; a touchpad's fractions pass through.
        let mut n = self.zoom_notches + steps;
        if (n - n.round()).abs() < 1e-9 {
            n = n.round();
        }
        self.zoom_notches = n.clamp(lo.min(hi), hi.max(lo));
        self.zoom_anchor = anchor;
    }

    /// Moves the camera by a mouse drag of `delta` physical pixels (the world follows the cursor).
    pub fn drag(&mut self, delta: DVec2) {
        self.centre -= delta / self.pixels_per_tile();
        self.pan_velocity = DVec2::ZERO;
    }

    /// Puts the camera at `p` at once (a new session), ending any motion.
    pub fn jump_to(&mut self, p: DVec2) {
        self.centre = p;
        self.pan_velocity = DVec2::ZERO;
        self.follow = None;
    }

    pub fn stop_following(&mut self) {
        self.follow = None;
    }

    /// Follows a target that moves once a game tick: `target` is its position (tiles) as of
    /// `tick`, `now_ticks` the game time being shown (fractional ticks, from the animation
    /// clock), `dt` the frame time in seconds.
    ///
    /// The camera never steps with the target. It springs towards where the target is now,
    /// extrapolated from its last two samples, with the target's velocity fed forward so a
    /// running player stays centred instead of lagging behind. The world then pans smoothly at
    /// display rate; the player itself still steps at 60 Hz until Phase 2.
    pub fn follow(&mut self, target: DVec2, tick: u64, now_ticks: f64, dt: f64) {
        if !matches!(&self.follow, Some(f) if tick >= f.tick) {
            self.follow = Some(Follow {
                sample: target,
                tick,
                target_velocity: DVec2::ZERO,
                // Carry on from a hand pan rather than stopping dead.
                velocity: self.pan_velocity / self.pixels_per_tile(),
            });
        }
        let Some(f) = self.follow.as_mut() else { return };
        if tick > f.tick {
            let gap = tick - f.tick;
            f.target_velocity =
                if gap <= FOLLOW_MAX_GAP { (target - f.sample) * 60.0 / gap as f64 } else { DVec2::ZERO };
            f.tick = tick;
        }
        f.sample = target;
        self.pan_velocity = DVec2::ZERO;

        let v_t = f.target_velocity;
        let lead = (now_ticks - f.tick as f64).clamp(-2.0, 2.0) / 60.0;
        let goal = f.sample + v_t * lead;
        if self.centre.distance(goal) > FOLLOW_JUMP {
            self.centre = goal;
            f.velocity = v_t;
            return;
        }
        // Exact solution of the critically damped spring over `dt` for a target moving at
        // constant velocity (so any frame rate gives the same path): error e = x - T(t) obeys
        // e'' = -w^2 e - 2w e'.
        let w = FOLLOW_OMEGA;
        let e0 = self.centre - (goal - v_t * dt);
        let de0 = f.velocity - v_t;
        let k = (-w * dt).exp();
        let c = de0 + e0 * w;
        let e = (e0 + c * dt) * k;
        let de = (de0 - c * (w * dt)) * k;
        self.centre = goal + e;
        f.velocity = v_t + de;
        if v_t == DVec2::ZERO && e.length() < SETTLE_TILES && de.length() < SETTLE_TILES_PER_SEC {
            self.centre = goal;
            f.velocity = DVec2::ZERO;
        }
    }

    pub fn screen_to_world(&self, p: DVec2, viewport: DVec2) -> DVec2 {
        self.centre + (p - viewport * 0.5) / self.pixels_per_tile()
    }

    /// The view to render (at tick 0: the caller sets the animation time), snapped so world
    /// pixel edges fall on physical pixel edges: sprites stay crisp and don't shimmer while
    /// panning. `viewport` is the render target size in pixels.
    pub fn view(&self, viewport: DVec2) -> View {
        let ppt = self.pixels_per_tile();
        // The world's position of the target's top-left corner, in pixels, rounded to whole pixels.
        let corner_px = (self.centre * ppt - viewport * 0.5).round();
        View { centre: (corner_px + viewport * 0.5) / ppt, pixels_per_tile: ppt, ticks: 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: DVec2 = DVec2::new(2561.0, 1439.0);

    fn std_dev(v: &[f64]) -> (f64, f64) {
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64;
        (mean, var.sqrt())
    }

    #[test]
    fn view_corner_lands_on_whole_pixels() {
        let mut cam = Camera::new();
        for (i, zoom) in [1.0, 2.0, 0.5, 1.1f64.powi(5), 0.3].into_iter().enumerate() {
            cam.set_zoom(zoom);
            cam.centre = DVec2::new(123.456 + i as f64 * 0.0371, -98.765 - i as f64 * 0.113);
            let view = cam.view(VIEWPORT);
            let corner = view.centre * view.pixels_per_tile - VIEWPORT * 0.5;
            assert!((corner - corner.round()).abs().max_element() < 1e-6, "zoom {zoom}: corner {corner}");
            let moved_px = (view.centre - cam.centre) * view.pixels_per_tile;
            assert!(moved_px.abs().max_element() <= 0.5 + 1e-9);
        }
    }

    #[test]
    fn whole_notches_return_exactly_to_the_start() {
        let mut cam = Camera::new();
        for steps in [3.0, -1.0, 2.0, -4.0] {
            cam.zoom_at(steps, VIEWPORT * 0.5);
        }
        assert_eq!(cam.zoom_target(), 1.0);
        for _ in 0..240 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert_eq!(cam.zoom(), 1.0, "the animation settles exactly");
    }

    #[test]
    fn zoom_is_animated_and_limited() {
        let mut cam = Camera::new();
        cam.zoom_at(1.0, VIEWPORT * 0.5);
        cam.update(1.0 / 240.0, VIEWPORT);
        assert!(cam.zoom() > 1.0 && cam.zoom() < ZOOM_STEP, "part of the way after one frame");
        for _ in 0..120 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert!((cam.zoom() - ZOOM_STEP).abs() < 1e-12, "settled exactly within half a second");

        cam.zoom_at(1000.0, VIEWPORT * 0.5);
        assert!((cam.zoom_target() - MAX_ZOOM).abs() < 1e-9);
        cam.zoom_at(-2000.0, VIEWPORT * 0.5);
        assert!((cam.zoom_target() - MIN_ZOOM).abs() < 1e-9);
        // Back in from the limit straight away, not after unwinding the excess notches.
        cam.zoom_at(1.0, VIEWPORT * 0.5);
        assert!(cam.zoom_target() > MIN_ZOOM * 1.05);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut cam = Camera::new();
        cam.centre = DVec2::new(10.0, -5.0);
        let cursor = DVec2::new(300.0, 1100.0);
        let under = cam.screen_to_world(cursor, VIEWPORT);
        cam.zoom_at(4.0, cursor);
        for frame in 0..120 {
            cam.update(1.0 / 240.0, VIEWPORT);
            let now = cam.screen_to_world(cursor, VIEWPORT);
            assert!(under.distance(now) < 1e-9, "frame {frame}: {under} -> {now}");
        }
        assert!((cam.zoom() - ZOOM_STEP.powi(4)).abs() < 1e-12);
    }

    #[test]
    fn keyboard_pan_ramps_and_settles_still() {
        let mut cam = Camera::new();
        cam.keys.right = true;
        let dt = 1.0 / 240.0;
        let mut prev = cam.centre.x;
        let mut steps = Vec::new();
        for _ in 0..240 {
            cam.update(dt, VIEWPORT);
            steps.push((cam.centre.x - prev) * cam.pixels_per_tile());
            prev = cam.centre.x;
        }
        assert!(steps.windows(2).all(|w| w[1] >= w[0] - 1e-9), "speeds up without a jolt");
        assert!((steps[239] - PAN_SPEED_PX * dt).abs() < 1e-6, "then pans at full speed");
        cam.keys.right = false;
        for _ in 0..240 {
            cam.update(dt, VIEWPORT);
        }
        let still = cam.centre;
        cam.update(dt, VIEWPORT);
        assert_eq!(cam.centre, still, "and stops exactly");
    }

    /// A player running east at 9 tiles/s (the game's base running speed, 0.15 tiles a tick), sampled
    /// once a tick and seen at 240 Hz through a tick clock with jitter: the camera's per-frame
    /// step must be nearly constant, where stepping with the samples moves every fourth frame.
    #[test]
    fn follow_is_smooth_between_ticks() {
        let speed = 9.0;
        let dt = 1.0 / 240.0;
        let mut cam = Camera::new();
        let mut steps = Vec::new();
        let mut offsets = Vec::new();
        let mut prev = cam.centre.x;
        for frame in 0..(240 * 4) {
            let t = frame as f64 * dt;
            let true_ticks = t * 60.0;
            // The latest tick received, arriving up to a third of a tick late.
            let jitter = ((frame * 7919) % 13) as f64 / 13.0 * 0.33;
            let tick = (true_ticks - jitter).floor().max(0.0) as u64;
            let target = DVec2::new(speed * tick as f64 / 60.0, 3.0);
            // The animation clock runs a little behind and wobbles.
            let now_ticks = true_ticks - 0.5 + 0.05 * (frame as f64 * 0.37).sin();
            cam.follow(target, tick, now_ticks, dt);
            if frame >= 240 {
                steps.push((cam.centre.x - prev) * PIXELS_PER_TILE_AT_ZOOM_1);
                offsets.push(cam.centre.x - speed * t);
            }
            prev = cam.centre.x;
        }
        let (mean, sd) = std_dev(&steps);
        let expected = speed * PIXELS_PER_TILE_AT_ZOOM_1 * dt;
        assert!((mean - expected).abs() < 1e-3, "mean step {mean} px, expected {expected}");
        assert!(sd < 0.02 * expected, "step sd {sd} px of {mean}");
        let (lag, _) = std_dev(&offsets);
        assert!(lag.abs() < 0.2, "stays centred on the player: {lag} tiles off");
        assert!((cam.centre.y - 3.0).abs() < 1e-9);
    }

    #[test]
    fn follow_settles_exactly_and_jumps_far() {
        let mut cam = Camera::new();
        let target = DVec2::new(5.25, -2.75);
        for frame in 0..480 {
            cam.follow(target, 100, 100.0 + frame as f64 / 4.0, 1.0 / 240.0);
        }
        assert_eq!(cam.centre, target, "settles on a still target");

        // From a hand-panned stop the camera glides back, it doesn't teleport.
        cam.stop_following();
        cam.centre = DVec2::new(15.0, -2.75);
        cam.follow(target, 200, 200.0, 1.0 / 240.0);
        assert!(cam.centre.x > 14.0);

        let far = DVec2::new(1000.0, 1000.0);
        cam.follow(far, 201, 201.0, 1.0 / 240.0);
        assert_eq!(cam.centre, far);
    }

    #[test]
    fn follow_path_does_not_depend_on_frame_rate() {
        let run = |hz: u32| {
            let mut cam = Camera::new();
            let dt = 1.0 / hz as f64;
            for frame in 0..=hz {
                let ticks = (frame * 60) as f64 / hz as f64;
                let tick = ticks.floor() as u64;
                cam.follow(DVec2::new(tick as f64 * 0.1, 0.0), tick, ticks, dt);
            }
            cam.centre.x
        };
        let (a, b) = (run(60), run(240));
        assert!((a - b).abs() < 0.01, "60 Hz {a} vs 240 Hz {b}");
    }
}
