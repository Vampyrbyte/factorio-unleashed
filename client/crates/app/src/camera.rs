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
/// The zoom the map opens at, and the zoom at which it shows the chart (and below it). The world's own zoom goes
/// down to the same value here.
pub const MAP_ZOOM: f64 = MIN_ZOOM;
/// The least zoom on the map: 1/256, as the game's map goes.
const MAP_MIN_ZOOM: f64 = 1.0 / 256.0;
/// Zoom factor per mouse-wheel notch: 2^(1/3) on the map (three notches to a doubling), 2^(1/7) in the world, as the
/// game's measured steps.
fn zoom_step(map: bool) -> f64 {
    2f64.powf(if map { 1.0 / 3.0 } else { 1.0 / 7.0 })
}
/// How fast an animated zoom closes on its target, in log space (1/s): most of a notch in
/// ~100 ms, like the game's.
const ZOOM_RATE: f64 = 20.0;

/// Keyboard and edge-scroll pan speed, in physical pixels per second (so it feels the same at
/// any zoom). On the map it is faster, as the game's.
const PAN_SPEED_PX: f64 = 1600.0;
const MAP_PAN_SPEED_PX: f64 = 2750.0;
/// How fast the pan velocity reaches the keys' (1/s): a ~100 ms ramp at start and a short
/// glide at release, instead of a jolt that reads as a dropped frame.
const PAN_RATE: f64 = 30.0;
/// Edge-scroll band at the screen border, in physical pixels.
pub const EDGE_SCROLL_PX: f64 = 4.0;

/// Stiffness of the follow spring (rad/s). Critically damped: settles in ~0.3 s without
/// overshoot, so the camera's motion stays smooth.
const FOLLOW_OMEGA: f64 = 15.0;
/// A target further than this (tiles) is jumped to: a teleport or a new surface.
const FOLLOW_JUMP: f64 = 64.0;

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
    fn dir(&self) -> DVec2 {
        DVec2::new((self.right as i32 - self.left as i32) as f64, (self.down as i32 - self.up as i32) as f64)
    }
}

/// Follow mode's state: the camera's own velocity, in tiles per second.
struct Follow {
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
    /// The zoom target is `zoom_base * zoom_step^zoom_notches`: counting notches, not
    /// multiplying, brings the zoom back to exactly where it started (1 stays exactly 1).
    zoom_base: f64,
    zoom_notches: f64,
    /// The screen point (physical pixels from the top-left) that stays put while zooming.
    zoom_anchor: DVec2,
    follow: Option<Follow>,
    /// Whether the map view is on (see `set_map`).
    map: bool,
    /// The world's zoom target when the map opened, which comes back when it closes.
    map_kept: f64,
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
            map: false,
            map_kept: 1.0,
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
        self.zoom_base * zoom_step(self.map).powf(self.zoom_notches)
    }

    /// Turns the map view on or off. On: the world's zoom target is kept aside and the zoom goes to `MAP_ZOOM` at once;
    /// the limits become 1/256 to `MAX_ZOOM`. Off: the kept zoom comes back at once. Nothing happens when it is
    /// already so.
    pub fn set_map(&mut self, on: bool) {
        if on == self.map {
            return;
        }
        if on {
            self.map_kept = self.zoom_target();
            self.map = true;
            self.set_zoom(MAP_ZOOM);
        } else {
            self.map = false;
            self.set_zoom(self.map_kept);
        }
    }

    /// Whether the map shows the chart: the map view is on, at the map's zoom or further out. Above it the map shows the
    /// world, as the free camera does.
    pub fn shows_chart(&self) -> bool {
        self.map && self.zoom <= MAP_ZOOM * 1.0001
    }

    pub fn pixels_per_tile(&self) -> f64 {
        PIXELS_PER_TILE_AT_ZOOM_1 * self.zoom
    }

    /// Advances panning and the zoom animation by `dt` seconds, for a `viewport`-sized target
    /// (physical pixels).
    pub fn update(&mut self, dt: f64, viewport: DVec2) {
        self.animate_zoom(dt, viewport);

        let dir = self.keys.dir() + self.edge;
        let speed = if self.map { MAP_PAN_SPEED_PX } else { PAN_SPEED_PX };
        let want = dir.normalize_or_zero() * speed;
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
        let step = zoom_step(self.map).ln();
        let floor = if self.map { MAP_MIN_ZOOM } else { MIN_ZOOM };
        let lo = (floor / self.zoom_base).ln() / step;
        let hi = (MAX_ZOOM / self.zoom_base).ln() / step;
        // Whole notches land exactly on whole notches; a touchpad's fractions pass through.
        let mut n = self.zoom_notches + steps;
        if (n - n.round()).abs() < 1e-9 {
            n = n.round();
        }
        self.zoom_notches = n.clamp(lo.min(hi), hi.max(lo));
        self.zoom_anchor = anchor;
    }

    /// Puts the zoom at `zoom` at once, with no animation (the map's history goes back and forth to its places). The zoom
    /// base stays, and the notches become the ones that give `zoom`, so that the wheel goes on from there on the same
    /// steps: whole notches when `zoom` is on one.
    pub fn jump_zoom(&mut self, zoom: f64) {
        let n = (zoom / self.zoom_base).ln() / zoom_step(self.map).ln();
        self.zoom_notches = if (n - n.round()).abs() < 1e-9 { n.round() } else { n };
        self.zoom = zoom;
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

    /// Follows a target already predicted to the time shown: `target` where it is now (tiles), `velocity`
    /// its velocity (tiles per second), `dt` the frame time in seconds. Used when the target's track is
    /// predicted per frame, so there is no tick to lead from.
    pub fn follow_now(&mut self, target: DVec2, velocity: DVec2, dt: f64) {
        if self.follow.is_none() {
            self.follow = Some(Follow {
                // Carry on from a hand pan rather than stopping dead.
                velocity: self.pan_velocity / self.pixels_per_tile(),
            });
        }
        self.pan_velocity = DVec2::ZERO;
        self.spring(target, velocity, dt);
    }

    /// Moves the camera towards `goal` (tiles) by a critically damped spring over `dt` seconds, for a
    /// target moving at `v_t` (tiles per second). Jumps when the camera is further than `FOLLOW_JUMP`.
    fn spring(&mut self, goal: DVec2, v_t: DVec2, dt: f64) {
        let Some(f) = self.follow.as_mut() else { return };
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

    /// The window pixel showing world point `w`: the inverse of `screen_to_world`.
    pub fn world_to_screen(&self, w: DVec2, viewport: DVec2) -> DVec2 {
        (w - self.centre) * self.pixels_per_tile() + viewport * 0.5
    }

    /// The view to render (at tick 0: the caller sets the animation time), snapped so world
    /// pixel edges fall on physical pixel edges: sprites stay crisp and don't shimmer while
    /// panning. `viewport` is the render target size in pixels.
    pub fn view(&self, viewport: DVec2) -> View {
        snapped_view(self.centre, self.pixels_per_tile(), viewport)
    }
}

/// The view of `centre` at `pixels_per_tile`, snapped as `Camera::view` snaps its own.
pub fn snapped_view(centre: DVec2, pixels_per_tile: f64, viewport: DVec2) -> View {
    let ppt = pixels_per_tile;
    // The world's position of the target's top-left corner, in pixels, rounded to whole pixels.
    let corner_px = (centre * ppt - viewport * 0.5).round();
    View { centre: (corner_px + viewport * 0.5) / ppt, pixels_per_tile: ppt, ticks: 0.0 }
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
    fn world_to_screen_undoes_screen_to_world() {
        let mut cam = Camera::new();
        cam.centre = DVec2::new(12.5, -7.25);
        let p = DVec2::new(333.0, 901.5);
        for zoom in [1.0, 2.0] {
            cam.set_zoom(zoom);
            let w = cam.screen_to_world(p, VIEWPORT);
            assert!(cam.world_to_screen(w, VIEWPORT).distance(p) < 1e-9, "zoom {zoom}");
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
        let step = zoom_step(false);
        assert!(cam.zoom() > 1.0 && cam.zoom() < step, "part of the way after one frame");
        for _ in 0..120 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert!((cam.zoom() - step).abs() < 1e-12, "settled exactly within half a second");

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
        assert!((cam.zoom() - zoom_step(false).powi(4)).abs() < 1e-12);
    }

    /// The map opens at 0.25 at once, and its limits are 1/256 and `MAX_ZOOM`.
    #[test]
    fn map_opens_at_its_zoom_and_has_its_limits() {
        let mut cam = Camera::new();
        cam.set_zoom(0.6);
        cam.set_map(true);
        assert_eq!(cam.zoom(), MAP_ZOOM);
        assert!(cam.shows_chart());
        cam.zoom_at(1000.0, VIEWPORT * 0.5);
        assert!((cam.zoom_target() - MAX_ZOOM).abs() < 1e-9);
        cam.zoom_at(-1000.0, VIEWPORT * 0.5);
        assert!((cam.zoom_target() - 1.0 / 256.0).abs() < 1e-9);
    }

    /// The map's wheel step is 2^(1/3), the world's 2^(1/7); three notches down and three up come back to 0.25
    /// exactly.
    #[test]
    fn map_steps_are_the_games() {
        let mut cam = Camera::new();
        cam.set_map(true);
        cam.zoom_at(1.0, VIEWPORT * 0.5);
        assert!((cam.zoom_target() - MAP_ZOOM * 2f64.powf(1.0 / 3.0)).abs() < 1e-12);
        cam.zoom_at(-4.0, VIEWPORT * 0.5);
        cam.zoom_at(3.0, VIEWPORT * 0.5);
        assert_eq!(cam.zoom_target(), MAP_ZOOM);
        for _ in 0..240 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert_eq!(cam.zoom(), MAP_ZOOM);
        cam.zoom_at(-3.0, VIEWPORT * 0.5);
        cam.zoom_at(3.0, VIEWPORT * 0.5);
        assert_eq!(cam.zoom_target(), MAP_ZOOM, "three down and three up: exactly 0.25");
    }

    /// Opening, zooming and closing the map gives the world's zoom back exactly.
    #[test]
    fn closing_the_map_gives_the_world_zoom_back() {
        let mut cam = Camera::new();
        cam.zoom_at(2.0, VIEWPORT * 0.5);
        for _ in 0..240 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        let before = cam.zoom();
        cam.set_map(true);
        cam.zoom_at(-5.0, VIEWPORT * 0.5);
        cam.update(1.0 / 60.0, VIEWPORT);
        cam.set_map(false);
        assert_eq!(cam.zoom(), before);
        assert_eq!(cam.zoom_target(), before);
        assert!(!cam.shows_chart());
        cam.set_map(false);
        assert_eq!(cam.zoom(), before, "a second close does nothing");
    }

    /// The chart shows at the map's zoom and below it, and not above it.
    #[test]
    fn the_chart_shows_at_the_map_zoom_and_below() {
        let mut cam = Camera::new();
        cam.set_map(true);
        assert!(cam.shows_chart());
        cam.zoom_at(1.0, VIEWPORT * 0.5);
        for _ in 0..240 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert!(!cam.shows_chart(), "zoomed in from the map: the world");
        cam.zoom_at(-1.0, VIEWPORT * 0.5);
        for _ in 0..240 {
            cam.update(1.0 / 240.0, VIEWPORT);
        }
        assert!(cam.shows_chart());
        cam.set_map(false);
        assert!(!cam.shows_chart(), "the world never shows the chart");
    }

    /// The map pans at 2750 pixels a second, the world at 1600.
    #[test]
    fn map_pans_faster() {
        let dt = 1.0 / 240.0;
        // The pixels panned on the last frame of a two-second run at full speed.
        let run = |map: bool| {
            let mut cam = Camera::new();
            cam.set_map(map);
            cam.keys.right = true;
            for _ in 0..480 {
                cam.update(dt, VIEWPORT);
            }
            let before = cam.centre.x;
            cam.update(dt, VIEWPORT);
            (cam.centre.x - before) * cam.pixels_per_tile() / dt
        };
        assert!((run(true) - MAP_PAN_SPEED_PX).abs() < 1e-6, "map: {}", run(true));
        assert!((run(false) - PAN_SPEED_PX).abs() < 1e-6, "world: {}", run(false));
    }

    /// The snapped view of a centre is the camera's own view of it.
    #[test]
    fn snapped_view_matches_the_camera_view() {
        let mut cam = Camera::new();
        cam.set_zoom(0.25);
        cam.centre = DVec2::new(3.3, -7.9);
        let a = cam.view(VIEWPORT);
        let b = snapped_view(cam.centre, cam.pixels_per_tile(), VIEWPORT);
        assert_eq!(a.centre, b.centre);
        assert_eq!(a.pixels_per_tile, b.pixels_per_tile);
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

    /// A player running east at 9 tiles/s, predicted exactly each frame at 240 Hz: the camera's per-frame
    /// step must be nearly constant and it must stay centred on the player.
    #[test]
    fn follow_now_is_smooth() {
        let speed = 9.0;
        let dt = 1.0 / 240.0;
        let mut cam = Camera::new();
        let mut steps = Vec::new();
        let mut offsets = Vec::new();
        let mut prev = cam.centre.x;
        for frame in 0..(240 * 4) {
            let t = frame as f64 * dt;
            cam.follow_now(DVec2::new(speed * t, 3.0), DVec2::new(speed, 0.0), dt);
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
    }

    /// The camera springs in to a still target and lands exactly on it; a camera held off by a hand pan
    /// glides back rather than teleporting; a far target is jumped to.
    #[test]
    fn follow_now_settles_exactly_and_jumps_far() {
        let mut cam = Camera::new();
        let target = DVec2::new(5.25, -2.75);
        for _ in 0..480 {
            cam.follow_now(target, DVec2::ZERO, 1.0 / 240.0);
        }
        assert_eq!(cam.centre, target, "settles on a still target");

        cam.stop_following();
        cam.centre = DVec2::new(15.0, -2.75);
        cam.follow_now(target, DVec2::ZERO, 1.0 / 240.0);
        assert!(cam.centre.x > 14.0, "glides back from a hand pan: {}", cam.centre.x);

        let far = DVec2::new(1000.0, 1000.0);
        cam.follow_now(far, DVec2::ZERO, 1.0 / 240.0);
        assert_eq!(cam.centre, far);
    }

    /// A predicted target running east at 6 tiles/s, the camera one frame behind it and at its speed
    /// (where the spring is in step): it stays within 0.01 tiles on every frame.
    #[test]
    fn follow_now_keeps_up_with_a_predicted_target() {
        let mut cam = Camera::new();
        let dt = 1.0 / 240.0;
        cam.centre = DVec2::new(-6.0 * dt, 0.0);
        cam.follow = Some(Follow { velocity: DVec2::new(6.0, 0.0) });
        for frame in 0..240 {
            let target = DVec2::new(6.0 * frame as f64 * dt, 0.0);
            cam.follow_now(target, DVec2::new(6.0, 0.0), dt);
            assert!(cam.centre.distance(target) < 0.01, "frame {frame}: {} tiles off", cam.centre.distance(target));
        }
    }

    /// A standing start: the camera on a target running east at 6 tiles/s, with no velocity of its own.
    /// It lags by up to 0.15 tiles while it catches up, and is within 0.01 tiles after half a second.
    #[test]
    fn follow_now_from_a_standing_start_catches_up() {
        let mut cam = Camera::new();
        let dt = 1.0 / 240.0;
        cam.centre = DVec2::ZERO;
        let mut worst: f64 = 0.0;
        for frame in 0..240 {
            let target = DVec2::new(6.0 * frame as f64 * dt, 0.0);
            cam.follow_now(target, DVec2::new(6.0, 0.0), dt);
            let error = cam.centre.distance(target);
            worst = worst.max(error);
            assert!(error < 0.15, "frame {frame}: {error} tiles off");
            if frame + 1 == 120 {
                assert!(error < 0.01, "after 0.5 s: {error} tiles off");
            }
        }
        assert!(worst > 0.05, "it does lag at the start: {worst}");
    }

    /// The same run at 60 Hz and 240 Hz ends in the same place: the spring's path doesn't depend on the
    /// frame rate.
    #[test]
    fn follow_now_path_does_not_depend_on_frame_rate() {
        let run = |hz: u32| {
            let mut cam = Camera::new();
            let dt = 1.0 / hz as f64;
            cam.centre = DVec2::new(-6.0 * dt, 0.0);
            cam.follow = Some(Follow { velocity: DVec2::new(6.0, 0.0) });
            for frame in 0..=hz {
                let t = frame as f64 * dt;
                cam.follow_now(DVec2::new(6.0 * t, 0.0), DVec2::new(6.0, 0.0), dt);
            }
            cam.centre.x
        };
        let (a, b) = (run(60), run(240));
        assert!((a - b).abs() < 0.01, "60 Hz {a} vs 240 Hz {b}");
    }

    /// A jump puts the zoom at once, and the wheel goes on from it on the map's steps: three notches out, a jump to
    /// 0.25 and back, then a notch lands on the map's steps exactly.
    #[test]
    fn a_jump_zoom_keeps_the_wheel_on_the_map_steps() {
        let mut cam = Camera::new();
        cam.set_map(true);
        cam.zoom_at(-3.0, DVec2::ZERO);
        assert!((cam.zoom_target() - MAP_ZOOM / 2.0).abs() < 1e-12, "three notches out halve the zoom");
        cam.jump_zoom(0.25);
        assert_eq!(cam.zoom(), 0.25, "at once");
        assert!((cam.zoom_target() - 0.25).abs() < 1e-12);
        cam.jump_zoom(0.125);
        assert_eq!(cam.zoom(), 0.125);
        cam.zoom_at(1.0, DVec2::ZERO);
        let one_notch_in = MAP_ZOOM * 2f64.powf(-2.0 / 3.0);
        assert!((cam.zoom_target() - one_notch_in).abs() < 1e-12, "a notch from the jump is on the map's steps");
        cam.zoom_at(-1.0, DVec2::ZERO);
        assert!((cam.zoom_target() - 0.125).abs() < 1e-12, "and back, on the step");
    }
}
