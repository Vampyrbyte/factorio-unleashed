//! Walking: one tick of a character's movement, and the predicted controlled character.
//!
//! The client moves its own character at once from its own keys. The bridge's `me` is the game's
//! word on where it was; the inputs the game hasn't acted on yet are replayed on top of it.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use crate::motion::{CORRECTION_TICKS, Pose, SNAP};

/// The most ticks replayed past the game's last word.
const MAX_REPLAY: u64 = 60;
/// Latency observations kept.
const LAG_KEEP: usize = 5;
/// The latency assumed until one is measured (ticks).
const DEFAULT_LAG: u64 = 2;
/// The largest latency taken as an observation (ticks).
const MAX_LAG: u64 = 30;

/// An axis-aligned box in tiles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Rect {
    /// Whether the two overlap with some area (touching edges don't).
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.min[0] < o.max[0] && o.min[0] < self.max[0] && self.min[1] < o.max[1] && o.min[1] < self.max[1]
    }
}

/// A box turned about its own centre, in tiles (a cliff's collision box).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurnedBox {
    pub centre: [f64; 2],
    /// Half its width and height, before the turn.
    pub half: [f64; 2],
    /// Clockwise, in turns.
    pub turn: f64,
}

impl TurnedBox {
    /// Whether it overlaps `r` with some area (touching doesn't count). Two boxes overlap when neither has
    /// an axis that separates them: the upright ones' axes, then the turned box's own. The turned box's
    /// own axes need a 1/256 tile more than touching, as the game's grid does: a contact there is no overlap.
    pub fn overlaps(&self, r: &Rect) -> bool {
        const SLACK: f64 = 1.0 / 256.0;
        let angle = self.turn * TAU;
        let (s, c) = (angle.sin(), angle.cos());
        let (abs_s, abs_c) = (s.abs(), c.abs());
        let d = [(r.min[0] + r.max[0]) / 2.0 - self.centre[0], (r.min[1] + r.max[1]) / 2.0 - self.centre[1]];
        let h = [(r.max[0] - r.min[0]) / 2.0, (r.max[1] - r.min[1]) / 2.0];
        let b = self.half;
        d[0].abs() < h[0] + b[0] * abs_c + b[1] * abs_s
            && d[1].abs() < h[1] + b[0] * abs_s + b[1] * abs_c
            && (d[0] * c + d[1] * s).abs() < b[0] + h[0] * abs_c + h[1] * abs_s - SLACK
            && (-d[0] * s + d[1] * c).abs() < b[1] + h[0] * abs_s + h[1] * abs_c - SLACK
    }

    /// The smallest upright box round it.
    pub fn bounds(&self) -> Rect {
        let angle = self.turn * TAU;
        let (abs_s, abs_c) = (angle.sin().abs(), angle.cos().abs());
        let ext = [self.half[0] * abs_c + self.half[1] * abs_s, self.half[0] * abs_s + self.half[1] * abs_c];
        Rect {
            min: [self.centre[0] - ext[0], self.centre[1] - ext[1]],
            max: [self.centre[0] + ext[0], self.centre[1] + ext[1]],
        }
    }
}

/// What the character walks on and into.
pub trait Ground {
    /// Whether the box hits something that blocks a character (a building, a tree, water...).
    fn blocked(&self, r: &Rect) -> bool;
    /// The walking speed modifier of the tile at `pos` (1 for most).
    fn speed_modifier(&self, pos: [f64; 2]) -> f64;
    /// The turn of a turned box (a cliff's) that `r` overlaps, in turns; None when it overlaps none, or only
    /// upright ones. A character that walks into a slope slides along it (see `step`).
    fn slope(&self, _r: &Rect) -> Option<f64> {
        None
    }
}

/// The walking character: its speed before the tile's modifier (tiles per tick: the prototype's
/// `running_speed` times `World::run_factor`) and its collision box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walker {
    pub speed: f64,
    pub collision_box: [[f64; 2]; 2],
}

/// Snaps a position to the game's 1/256 tile.
pub fn snap(p: [f64; 2]) -> [f64; 2] {
    [(p[0] * 256.0).round() / 256.0, (p[1] * 256.0).round() / 256.0]
}

fn box_at(p: [f64; 2], w: &Walker) -> Rect {
    Rect {
        min: [p[0] + w.collision_box[0][0], p[1] + w.collision_box[0][1]],
        max: [p[0] + w.collision_box[1][0], p[1] + w.collision_box[1][1]],
    }
}

/// The character's position after one tick walking in 16-way direction `dir` (None: standing).
///
/// Straight on if the way is free, else along each axis in turn (sliding along what it walks into). Where a
/// slope (a cliff's turned box) is still in the way, the step goes along the slope's own axes instead, by
/// its projection on each.
pub fn step(pos: [f64; 2], dir: Option<u8>, w: &Walker, g: &impl Ground) -> [f64; 2] {
    let Some(dir) = dir else { return pos };
    if w.speed <= 0.0 {
        return pos;
    }
    let a = dir as f64 / 16.0 * TAU;
    let k = w.speed * g.speed_modifier(pos);
    let mut v = [a.sin() * k, -a.cos() * k];
    for c in &mut v {
        if c.abs() < 1e-9 {
            *c = 0.0;
        }
    }
    if g.blocked(&box_at(pos, w)) {
        return snap([pos[0] + v[0], pos[1] + v[1]]);
    }
    // Straight on, else along x alone, else along y alone (a zero component's try is the same as
    // the straight one, already refused).
    let tries = [[pos[0] + v[0], pos[1] + v[1]], [pos[0] + v[0], pos[1]], [pos[0], pos[1] + v[1]]];
    for (i, t) in tries.into_iter().enumerate() {
        if (i == 1 && v[0] == 0.0) || (i == 2 && v[1] == 0.0) {
            continue;
        }
        let t = snap(t);
        if !g.blocked(&box_at(t, w)) {
            return t;
        }
    }
    // Still refused, and a slope is in the way: slide along the slope's own axes, the one the step
    // projects longer on first (`[c, s]` when they are equal), each by its projection.
    if let Some(turn) = g.slope(&box_at([pos[0] + v[0], pos[1] + v[1]], w)) {
        let angle = turn * TAU;
        let (s, c) = (angle.sin(), angle.cos());
        let axes = [[c, s], [-s, c]];
        let dots = axes.map(|u| v[0] * u[0] + v[1] * u[1]);
        let order = if dots[1].abs() > dots[0].abs() + 1e-9 { [1, 0] } else { [0, 1] };
        for i in order {
            let (u, d) = (axes[i], dots[i]);
            if d.abs() <= 1e-6 {
                continue;
            }
            let t = snap([pos[0] + d * u[0], pos[1] + d * u[1]]);
            if !g.blocked(&box_at(t, w)) {
                return t;
            }
        }
    }
    pos
}

/// The controlled character, predicted from the client's own input.
#[derive(Debug, Default)]
pub struct WalkPredictor {
    /// Clock tick and direction the client asked for, oldest first.
    inputs: VecDeque<(u64, Option<u8>)>,
    /// The game's newest word: tick and position.
    base: Option<(u64, [f64; 2])>,
    /// Observed latencies, newest last.
    lag_obs: VecDeque<u64>,
    /// The clock tick a walk started from standing, until the game shows walking.
    walk_asked: Option<u64>,
    /// A push came in since the last `at`.
    fresh: bool,
    /// The difference between the shown position and the replay's, fading out.
    offset: [f64; 2],
    /// The time and position last shown.
    prev: Option<(f64, [f64; 2])>,
    distance: f64,
    speed: f64,
    orientation: f64,
}

impl WalkPredictor {
    /// From clock tick `clock_tick` on, the client asks to walk `dir` (None: stand).
    pub fn set_input(&mut self, clock_tick: u64, dir: Option<u8>) {
        if let Some(&(_, last)) = self.inputs.back()
            && last == dir
        {
            return;
        }
        let standing = self.inputs.back().is_none_or(|&(_, d)| d.is_none());
        // Ticks never go backwards.
        let tick = self.inputs.back().map_or(clock_tick, |&(t, _)| t.max(clock_tick));
        if standing && dir.is_some() {
            self.walk_asked = Some(tick);
        }
        self.inputs.push_back((tick, dir));
        self.prune();
    }

    /// The game's word: the character was at `pos` on game tick `tick`, walking or not.
    pub fn push(&mut self, tick: u64, pos: [f64; 2], walking: bool) {
        if self.base.is_some_and(|(bt, _)| tick < bt) {
            return;
        }
        self.base = Some((tick, pos));
        self.fresh = true;
        if walking
            && let Some(c0) = self.walk_asked
            && tick >= c0
        {
            self.lag_obs.push_back((tick - c0).min(MAX_LAG));
            while self.lag_obs.len() > LAG_KEEP {
                self.lag_obs.pop_front();
            }
            self.walk_asked = None;
        }
        self.prune();
    }

    /// Whether the client's newest input asks to walk.
    pub fn asking(&self) -> bool {
        self.inputs.back().is_some_and(|&(_, d)| d.is_some())
    }

    /// Ticks between the client asking and the game acting (measured; 2 until measured).
    pub fn lag(&self) -> u64 {
        if self.lag_obs.is_empty() {
            return DEFAULT_LAG;
        }
        let mut v: Vec<u64> = self.lag_obs.iter().copied().collect();
        v.sort_unstable();
        v[(v.len() - 1) / 2]
    }

    /// Drops inputs older than the one in effect at the base.
    fn prune(&mut self) {
        let Some((bt, _)) = self.base else { return };
        let limit = bt as i64 - self.lag() as i64 - 1;
        while self.inputs.len() >= 2 && self.inputs[1].0 as i64 <= limit {
            self.inputs.pop_front();
        }
    }

    /// The direction asked for at clock tick `c`.
    fn input_at(&self, c: i64) -> Option<u8> {
        self.inputs.iter().rev().find(|&&(t, _)| t as i64 <= c).and_then(|&(_, d)| d)
    }

    /// The positions `n` and `n + 1` ticks after the base, replaying the inputs.
    fn replay(&self, n: u64, w: &Walker, g: &impl Ground) -> ([f64; 2], [f64; 2]) {
        let (bt, mut pos) = self.base.expect("replay needs a base");
        let lag = self.lag() as i64;
        let n = n.min(MAX_REPLAY);
        let mut at_n = pos;
        for i in 1..=(n + 1).min(MAX_REPLAY) {
            pos = step(pos, self.input_at((bt + i) as i64 - lag), w, g);
            if i == n {
                at_n = pos;
            }
        }
        if n >= MAX_REPLAY {
            at_n = pos;
        }
        (at_n, pos)
    }

    /// The replayed position at time `t`.
    fn raw(&self, t: f64, w: &Walker, g: &impl Ground) -> Option<[f64; 2]> {
        let (bt, bpos) = self.base?;
        let b = bt as f64;
        if t <= b {
            return Some(bpos);
        }
        let i = (t - b).floor();
        let f = t - b - i;
        let (p0, p1) = self.replay(i as u64, w, g);
        Some([p0[0] + (p1[0] - p0[0]) * f, p0[1] + (p1[1] - p0[1]) * f])
    }

    /// The pose to show at clock time `t` (ticks). None before the first `push`.
    pub fn at(&mut self, t: f64, w: &Walker, g: &impl Ground) -> Option<Pose> {
        let (bt, _) = self.base?;
        let t = match self.prev {
            _ if t.is_nan() => self.prev.map_or(bt as f64, |(pt, _)| pt),
            Some((pt, _)) => t.max(pt),
            None => t,
        };
        if self.fresh {
            self.fresh = false;
            if let Some((pt, shown)) = self.prev {
                let raw = self.raw(pt, w, g)?;
                let offset = [shown[0] - raw[0], shown[1] - raw[1]];
                self.offset = if offset[0].hypot(offset[1]) > SNAP { [0.0, 0.0] } else { offset };
            }
        }
        if let Some((pt, _)) = self.prev {
            let k = (-(t - pt) / CORRECTION_TICKS).exp();
            self.offset = [self.offset[0] * k, self.offset[1] * k];
        }
        let raw = self.raw(t, w, g)?;
        let pos = [raw[0] + self.offset[0], raw[1] + self.offset[1]];
        if let Some((pt, shown)) = self.prev {
            let step = (pos[0] - shown[0]).hypot(pos[1] - shown[1]);
            // Asking to walk: the legs run at the walking speed even when blocked or sliding.
            let asking = t > pt && self.input_at(t.floor() as i64 - self.lag() as i64).is_some() && w.speed > 0.0;
            if step > SNAP {
                self.speed = 0.0;
            } else if asking {
                let k = w.speed * g.speed_modifier(pos);
                let run = k * (t - pt);
                self.distance += step.max(run);
                self.speed = (step / (t - pt)).max(k);
            } else {
                self.distance += step;
                if t > pt {
                    self.speed = step / (t - pt);
                }
            }
        }
        if let Some(d) = self.input_at(t.floor() as i64 - self.lag() as i64) {
            self.orientation = d as f64 / 16.0;
        }
        self.prev = Some((t, pos));
        Some(Pose { pos, orientation: self.orientation, distance: self.distance, speed: self.speed })
    }

    /// Forgets everything (a new session or character).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_1_SQRT_2;

    use super::*;

    struct Test {
        rects: Vec<Rect>,
        modifier: f64,
    }

    impl Ground for Test {
        fn blocked(&self, r: &Rect) -> bool {
            self.rects.iter().any(|o| o.overlaps(r))
        }
        fn speed_modifier(&self, _: [f64; 2]) -> f64 {
            self.modifier
        }
    }

    const W: Walker = Walker { speed: 0.15, collision_box: [[-0.2, -0.2], [0.2, 0.2]] };

    fn open() -> Test {
        Test { rects: vec![], modifier: 1.0 }
    }

    fn wall() -> Test {
        Test { rects: vec![Rect { min: [-10.0, -1.0], max: [10.0, -0.5] }], modifier: 1.0 }
    }

    #[test]
    fn steps_north_and_snaps() {
        assert_eq!(step([0.5, 0.5], Some(0), &W, &open()), [0.5, 90.0 / 256.0]);
    }

    #[test]
    fn steps_diagonally() {
        assert_eq!(step([0.0, 0.0], Some(2), &W, &open()), [27.0 / 256.0, -27.0 / 256.0]);
    }

    #[test]
    fn standing_stays() {
        assert_eq!(step([0.0, 0.0], None, &W, &open()), [0.0, 0.0]);
    }

    #[test]
    fn tile_modifier_scales_speed() {
        let g = Test { rects: vec![], modifier: 1.4 };
        assert_eq!(step([0.0, 0.0], Some(0), &W, &g), [0.0, -54.0 / 256.0]);
    }

    #[test]
    fn slides_along_a_wall() {
        assert_eq!(step([0.0, -0.25], Some(2), &W, &wall()), [27.0 / 256.0, -0.25]);
        assert_eq!(step([0.0, -0.25], Some(0), &W, &wall()), [0.0, -0.25]);
    }

    #[test]
    fn inside_a_wall_moves_freely() {
        assert_eq!(step([0.0, -0.75], Some(0), &W, &wall()), [0.0, -230.0 / 256.0]);
    }

    #[test]
    fn rect_overlap() {
        let a = Rect { min: [0.0, 0.0], max: [1.0, 1.0] };
        let b = Rect { min: [1.0, 0.0], max: [2.0, 1.0] };
        let c = Rect { min: [0.5, 0.5], max: [2.0, 2.0] };
        assert!(!a.overlaps(&b));
        assert!(a.overlaps(&c));
    }

    #[test]
    fn turned_box_overlaps_a_turned_box_by_its_own_axes() {
        // An east-to-south cliff at the origin, turned 45 degrees.
        let cliff = TurnedBox { centre: [0.75, 1.25], half: [FRAC_1_SQRT_2, 1.7678], turn: 0.125 };
        let probe = |x: f64, y: f64| cliff.overlaps(&Rect { min: [x - 0.2, y - 0.2], max: [x + 0.2, y + 0.2] });
        assert!(probe(1.5, 0.5));
        assert!(probe(0.0, 2.0));
        assert!(!probe(0.0, 0.0));
        assert!(!probe(2.0, 2.5));
    }

    #[test]
    fn unturned_turned_box_is_an_upright_box() {
        let b = TurnedBox { centre: [0.0, 0.0], half: [1.0, 1.0], turn: 0.0 };
        let r = |min: [f64; 2], max: [f64; 2]| Rect { min, max };
        assert!(!b.overlaps(&r([1.0, 0.0], [2.0, 1.0])), "touching doesn't count");
        assert!(b.overlaps(&r([0.5, 0.5], [1.5, 1.5])));
        assert!(!b.overlaps(&r([2.0, 2.0], [3.0, 3.0])));
    }

    #[test]
    fn bounds_of_a_turned_box_enclose_it() {
        let cliff = TurnedBox { centre: [0.75, 1.25], half: [FRAC_1_SQRT_2, 1.7678], turn: 0.125 };
        let bounds = cliff.bounds();
        // Half the extent each way: 0.7071 x 0.7071 + 1.7678 x 0.7071 (about 1.75), on both axes.
        assert!((bounds.min[0] - (0.75 - 1.75)).abs() < 0.01 && (bounds.max[0] - (0.75 + 1.75)).abs() < 0.01);
        assert!((bounds.min[1] - (1.25 - 1.75)).abs() < 0.01 && (bounds.max[1] - (1.25 + 1.75)).abs() < 0.01);
        let flat = TurnedBox { centre: [2.0, 2.0], half: [1.0, 0.5], turn: 0.0 };
        assert_eq!(flat.bounds(), Rect { min: [1.0, 1.5], max: [3.0, 2.5] });
    }

    /// Only an east-to-south cliff blocks, and it is a slope for the step to slide along.
    struct Slope {
        cliff: TurnedBox,
    }

    impl Ground for Slope {
        fn blocked(&self, r: &Rect) -> bool {
            self.cliff.overlaps(r)
        }
        fn speed_modifier(&self, _: [f64; 2]) -> f64 {
            1.0
        }
        fn slope(&self, r: &Rect) -> Option<f64> {
            (self.cliff.turn != 0.0 && self.cliff.overlaps(r)).then_some(self.cliff.turn)
        }
    }

    fn slope_ground() -> Slope {
        Slope { cliff: TurnedBox { centre: [0.75, 1.25], half: [FRAC_1_SQRT_2, 1.76776695], turn: 0.125 } }
    }

    fn walker() -> Walker {
        Walker { speed: 0.15, collision_box: [[-0.2, -0.2], [0.2, 0.2]] }
    }

    #[test]
    fn walking_east_into_a_slope_slides_along_it() {
        let (g, w) = (slope_ground(), walker());
        let first = step([-0.78515625, 1.3203125], Some(4), &w, &g);
        assert_eq!(first, [-0.7109375, 1.24609375]);
        assert_eq!(step(first, Some(4), &w, &g), [-0.63671875, 1.171875]);
    }

    #[test]
    fn walking_north_into_a_slope_slides_along_it() {
        let (g, w) = (slope_ground(), walker());
        let first = step([1.02734375, 2.390625], Some(0), &w, &g);
        assert_eq!(first, [1.1015625, 2.31640625]);
        assert_eq!(step(first, Some(0), &w, &g), [1.17578125, 2.2421875]);
    }

    #[test]
    fn walking_into_the_face_of_a_slope_stays() {
        let (g, w) = (slope_ground(), walker());
        assert_eq!(step([-0.59375, 2.8046875], Some(2), &w, &g), [-0.59375, 2.8046875]);
    }

    #[test]
    fn an_upright_box_in_the_way_still_stops_the_step() {
        struct Wall(Rect);
        impl Ground for Wall {
            fn blocked(&self, r: &Rect) -> bool {
                self.0.overlaps(r)
            }
            fn speed_modifier(&self, _: [f64; 2]) -> f64 {
                1.0
            }
        }
        let g = Wall(Rect { min: [0.3, -10.0], max: [10.0, 10.0] });
        assert_eq!(step([0.0, 0.0], Some(4), &walker(), &g), [0.0, 0.0]);
    }

    #[test]
    fn a_contact_on_the_slope_axes_is_not_an_overlap() {
        // A unit box turned 45 degrees, and a small box put along its own axis so that they touch: a
        // projection 1/256 tile short of the touching point is still a contact, a bit more is an overlap.
        let b = TurnedBox { centre: [0.0, 0.0], half: [1.0, 1.0], turn: 0.125 };
        let angle = 0.125 * TAU;
        let (s, c) = (angle.sin(), angle.cos());
        let reach = 1.0 + 0.25 * (s.abs() + c.abs());
        let at = |short: f64| {
            let d = [(reach - short) * c, (reach - short) * s];
            Rect { min: [d[0] - 0.25, d[1] - 0.25], max: [d[0] + 0.25, d[1] + 0.25] }
        };
        assert!(!b.overlaps(&at(0.002)), "a contact on the grid");
        assert!(b.overlaps(&at(0.01)));
    }

    fn walking_east() -> WalkPredictor {
        let mut p = WalkPredictor::default();
        p.push(100, [0.0, 0.0], false);
        p.set_input(100, Some(4));
        p
    }

    #[test]
    fn predicts_ahead_of_the_game() {
        let mut p = walking_east();
        let g = open();
        assert_eq!(p.at(105.0, &W, &g).unwrap().pos, [152.0 / 256.0, 0.0]);
        let q = p.at(105.5, &W, &g).unwrap();
        assert!((q.pos[0] - 171.0 / 256.0).abs() < 1e-9);
        assert_eq!(q.orientation, 0.25);
    }

    #[test]
    fn nothing_before_a_push() {
        let mut p = WalkPredictor::default();
        assert!(p.at(1.0, &W, &open()).is_none());
    }

    #[test]
    fn measures_lag() {
        let mut p = WalkPredictor::default();
        assert_eq!(p.lag(), 2);
        p.set_input(10, Some(4));
        p.push(14, [0.1, 0.0], true);
        assert_eq!(p.lag(), 4);
        for (c, seen) in [(20, 26), (30, 33)] {
            p.set_input(c - 1, None);
            p.set_input(c, Some(4));
            p.push(seen, [0.0, 0.0], true);
        }
        assert_eq!(p.lag(), 4);
    }

    #[test]
    fn corrections_blend_in() {
        let mut p = walking_east();
        let g = open();
        let before = p.at(105.0, &W, &g).unwrap().pos;
        p.push(104, [0.5, 0.0], true);
        assert_eq!(p.lag(), 4);
        let after = p.at(105.0, &W, &g).unwrap().pos;
        assert_eq!(before, after);
        let late = p.at(125.0, &W, &g).unwrap().pos;
        let raw = p.raw(125.0, &W, &g).unwrap();
        assert!((late[0] - raw[0]).abs() < 0.01);
    }

    #[test]
    fn big_corrections_snap() {
        let mut p = walking_east();
        let g = open();
        p.at(105.0, &W, &g).unwrap();
        p.push(105, [5.0, 0.0], true);
        let pos = p.at(105.0, &W, &g).unwrap().pos;
        assert!((pos[0] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_clock_going_back_counts_as_the_newest_tick() {
        let mut p = WalkPredictor::default();
        p.push(100, [0.0, 0.0], false);
        p.set_input(100, Some(4));
        p.set_input(98, None);
        p.set_input(97, Some(4));
        // Walk asked again at 100 (clamped), seen walking at 103.
        p.push(103, [0.0, 0.0], true);
        assert_eq!(p.lag(), 3);
    }

    #[test]
    fn replay_holds_after_sixty_ticks() {
        let mut p = WalkPredictor::default();
        p.push(0, [0.0, 0.0], false);
        p.set_input(0, Some(4));
        let a = p.at(70.0, &W, &open()).unwrap().pos;
        let b = p.at(90.0, &W, &open()).unwrap().pos;
        assert_eq!(a, b);
    }

    #[test]
    fn runs_on_the_spot_against_a_wall() {
        let mut p = WalkPredictor::default();
        p.push(100, [0.0, -0.25], false);
        p.set_input(100, Some(0));
        p.push(100, [0.0, -0.25], true);
        let g = wall();
        let a = p.at(110.0, &W, &g).unwrap();
        let b = p.at(111.0, &W, &g).unwrap();
        assert_eq!(a.pos, [0.0, -0.25]);
        assert_eq!(b.pos, [0.0, -0.25]);
        assert!((b.distance - a.distance - 0.15).abs() < 1e-9);
        assert!((b.speed - 0.15).abs() < 1e-9);
    }

    #[test]
    fn standing_still_has_no_speed_or_distance() {
        let mut p = WalkPredictor::default();
        p.push(100, [0.0, 0.0], false);
        let g = open();
        p.at(110.0, &W, &g).unwrap();
        let b = p.at(111.0, &W, &g).unwrap();
        assert_eq!(b.speed, 0.0);
        assert_eq!(b.distance, 0.0);
    }

    #[test]
    fn walking_free_counts_the_distance_moved() {
        let mut p = walking_east();
        let g = open();
        let a = p.at(105.0, &W, &g).unwrap();
        let b = p.at(106.0, &W, &g).unwrap();
        assert!((b.distance - a.distance - 0.15).abs() < 1.0 / 256.0);
        assert!((b.pos[0] - a.pos[0] - 0.15).abs() < 1.0 / 256.0);
    }

    #[test]
    fn an_older_sample_is_ignored_and_before_the_base_is_the_base() {
        let mut p = WalkPredictor::default();
        p.push(50, [1.0, 2.0], false);
        p.push(40, [9.0, 9.0], false);
        assert_eq!(p.at(45.0, &W, &open()).unwrap().pos, [1.0, 2.0]);
    }
}
