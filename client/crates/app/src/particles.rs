//! The movement-particle simulation: `ParticleSpawn` effects turned into particles that fly, land,
//! slide to a stop and fade by their `optimized-particle` prototype (see
//! `.claude/briefs/phase2-leftovers.md`). Pure logic; the scene decides when movers fire their
//! triggers, and `Graphics::place_particles` draws the particles.

use std::collections::HashMap;
use std::sync::Arc;

use unleashed_assets::{ParticleLook, ParticleSpawn};

use crate::smoke::random;

/// Most particles alive at once; spawns beyond are dropped.
const MAX_PARTICLES: usize = 4000;
/// The most ticks one `advance_to` simulates.
const MAX_CATCH_UP: u64 = 120;

/// Where and how to make one effect's particles.
pub struct SpawnAt<'a> {
    pub spawn: &'a ParticleSpawn,
    /// The mover's centre (tiles): offsets are from here, and speed_from_center points away from it.
    pub origin: [f64; 2],
    /// Turns, 0 north, clockwise (offsets are turned by it when `rotate_offsets`).
    pub orientation: f64,
    /// The mover's velocity, tiles a tick.
    pub velocity: [f64; 2],
    /// The tile's particle tints (primary, secondary), when it has them.
    pub tile_tints: Option<[[f32; 4]; 2]>,
    /// A fixed variation and frame (footprints): placed at `origin` exactly, not moving, not animated.
    pub fixed: Option<(u32, u32)>,
    /// Randomness: the same seed gives the same particles.
    pub seed: u64,
}

/// A particle to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnParticle {
    pub name: Arc<str>,
    /// Ground position (tiles); the picture is drawn `height` tiles above it, the shadow at it.
    pub pos: [f64; 2],
    pub height: f64,
    pub variation: u32,
    /// Animation ticks (age x frame_speed); 0 for a fixed frame.
    pub progress: f64,
    /// 1, falling to 0 over the last `fade_away` ticks.
    pub opacity: f64,
    pub on_ground: bool,
    pub tint: [f32; 4],
    /// A fixed frame: draw this frame index of each layer (overrides `progress`).
    pub frame: Option<u32>,
}

#[derive(Clone, Debug)]
struct Particle {
    name: Arc<str>,
    pos: [f64; 2],
    prev_pos: [f64; 2],
    height: f64,
    prev_height: f64,
    velocity: [f64; 2],
    vertical_speed: f64,
    age: u32,
    variation: u32,
    frame_speed: f64,
    tint: [f32; 4],
    on_ground: bool,
    fixed_frame: Option<u32>,
}

/// Every live particle, simulated tick by tick.
#[derive(Default)]
pub struct Particles {
    list: Vec<Particle>,
    tick: Option<u64>,
}

/// The seed for the `i`th effect of `unit`'s particles at tick `tick`: the same inputs, the same particles.
pub fn particle_seed(unit: u64, tick: u64, i: u64) -> u64 {
    unit.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ tick.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ i.wrapping_mul(0x1656_67B1_9E37_79F9)
}

/// `p` turned by `orientation` turns (0 north, clockwise).
pub fn turned(p: [f64; 2], orientation: f64) -> [f64; 2] {
    let (sin, cos) = (orientation * std::f64::consts::TAU).sin_cos();
    [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]
}

/// Whether a foot came down while a character's running frame (1-based, of `count`) went from `prev` to
/// `now`: Some(false) for the left foot, Some(true) for the right. Going forwards, the frames entered are
/// `(prev, now]`; going backwards (a row the game plays in reverse), they are `[now, prev)`. Each wraps round
/// the cycle when `now` is on the other side of it. The later foot wins. None when no foot did, or `prev` is unknown.
pub fn foot_event(
    prev: Option<u32>,
    now: u32,
    count: u32,
    backwards: bool,
    left: &[f32],
    right: &[f32],
) -> Option<bool> {
    let prev = prev?;
    if prev == now {
        return None;
    }
    let is = |list: &[f32], f: u32| list.iter().any(|x| (*x - f as f32).abs() < 0.5);
    let frames: Vec<u32> = match (backwards, now > prev) {
        (false, true) => (prev + 1..=now).collect(),
        (false, false) => (prev + 1..=count).chain(1..=now).collect(),
        (true, false) => (now..prev).collect(),
        (true, true) => (1..prev).chain(now..=count).collect(),
    };
    let mut found = None;
    for f in frames {
        if is(left, f) {
            found = Some(false);
        }
        if is(right, f) {
            found = Some(true);
        }
    }
    found
}

/// How much stronger than its picture a footprint is drawn. The sprites blend in display values now (as the
/// game's do), so the picture is drawn as it is: its black at most 27% opaque.
const FOOTPRINT_STRENGTH: f32 = 1.0;

/// A footprint's effect: just the particle (the rest is the effect's defaults).
pub fn footprint_spawn(particle: &Arc<str>) -> ParticleSpawn {
    ParticleSpawn {
        particle: particle.clone(),
        repeat_count: 1,
        repeat_count_deviation: 0,
        probability: 1.0,
        initial_height: 0.0,
        initial_height_deviation: 0.0,
        initial_vertical_speed: 0.0,
        initial_vertical_speed_deviation: 0.0,
        speed_from_center: 0.0,
        speed_from_center_deviation: 0.0,
        frame_speed: 1.0,
        frame_speed_deviation: 0.0,
        movement_multiplier: 0.0,
        offsets: vec![],
        offset_deviation: [[0.0; 2]; 2],
        rotate_offsets: false,
        tint: [1.0, 1.0, 1.0, FOOTPRINT_STRENGTH],
        tile_tint: None,
    }
}

/// `v` plus or minus up to `d`, uniformly.
fn spread(v: f32, d: f32, r: f64) -> f64 {
    v as f64 + (2.0 * r - 1.0) * d as f64
}

impl Particles {
    /// Makes one effect's particles now (they move from the next tick). Unknown particle: nothing.
    pub fn spawn(&mut self, at: SpawnAt, looks: &HashMap<String, ParticleLook>) {
        let s = at.spawn;
        let Some(look) = looks.get(&*s.particle) else {
            return;
        };
        if let Some((variation, frame)) = at.fixed {
            self.push(Particle {
                name: s.particle.clone(),
                pos: at.origin,
                prev_pos: at.origin,
                height: 0.0,
                prev_height: 0.0,
                velocity: [0.0; 2],
                vertical_speed: 0.0,
                age: 0,
                variation,
                frame_speed: 0.0,
                tint: s.tint,
                on_ground: true,
                fixed_frame: Some(frame),
            });
            return;
        }
        let rnd = |k: u64, j: u64| random(at.seed, k, j);
        let extra = (rnd(u64::MAX, 0) * (s.repeat_count_deviation as f64 + 1.0)).floor() as u64;
        let count = s.repeat_count as u64 + extra;
        let angle = at.orientation * std::f64::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        // Each kept particle appears at every offset (a car's four wheels), each with its own
        // deviations; with no offsets, once at the origin.
        let spots: Vec<[f64; 2]> = if s.offsets.is_empty() {
            vec![[0.0; 2]]
        } else {
            s.offsets.iter().map(|o| [o[0] as f64, o[1] as f64]).collect()
        };
        for k in 0..count {
            if rnd(k, 0) >= s.probability as f64 {
                continue;
            }
            for (j, spot) in spots.iter().enumerate() {
                // (Each spot's own random numbers: key k for the first spot, as before offsets were
                // all used, then past every repeat's.)
                let q = if j == 0 { k } else { count + k * spots.len() as u64 + j as u64 };
                self.spawn_one(&at, s, look, *spot, q, sin, cos);
            }
        }
    }

    /// One particle of `s` at `spot` (an offset from `at.origin`, turned when the spawn says),
    /// with random numbers keyed by `k`.
    #[allow(clippy::too_many_arguments)]
    fn spawn_one(
        &mut self,
        at: &SpawnAt,
        s: &ParticleSpawn,
        look: &ParticleLook,
        spot: [f64; 2],
        k: u64,
        sin: f64,
        cos: f64,
    ) {
        let rnd = |k: u64, j: u64| random(at.seed, k, j);
        let mut offset = spot;
        if s.rotate_offsets {
            offset = [offset[0] * cos - offset[1] * sin, offset[0] * sin + offset[1] * cos];
        }
        let [[left, top], [right, bottom]] = s.offset_deviation;
        offset[0] += left as f64 + rnd(k, 2) * (right - left) as f64;
        offset[1] += top as f64 + rnd(k, 3) * (bottom - top) as f64;
        let pos = [at.origin[0] + offset[0], at.origin[1] + offset[1]];
        let speed = spread(s.speed_from_center, s.speed_from_center_deviation, rnd(k, 4));
        let (dx, dy) = (pos[0] - at.origin[0], pos[1] - at.origin[1]);
        let length = dx.hypot(dy);
        let dir = if length < 1e-6 {
            let a = rnd(k, 5) * std::f64::consts::TAU;
            [a.cos(), a.sin()]
        } else {
            [dx / length, dy / length]
        };
        let m = s.movement_multiplier as f64;
        let height = spread(s.initial_height, s.initial_height_deviation, rnd(k, 6));
        let variation = ((rnd(k, 9) * look.variations.len() as f64) as u32).min(look.variations.len() as u32 - 1);
        let tint = match (s.tile_tint, at.tile_tints) {
            (Some(i), Some(tints)) => tints[(i as usize).min(1)],
            _ => s.tint,
        };
        self.push(Particle {
            name: s.particle.clone(),
            pos,
            prev_pos: pos,
            height,
            prev_height: height,
            velocity: [dir[0] * speed + at.velocity[0] * m, dir[1] * speed + at.velocity[1] * m],
            vertical_speed: spread(s.initial_vertical_speed, s.initial_vertical_speed_deviation, rnd(k, 7)),
            age: 0,
            variation,
            frame_speed: spread(s.frame_speed, s.frame_speed_deviation, rnd(k, 8)).max(0.0),
            tint,
            on_ground: false,
            fixed_frame: None,
        });
    }

    fn push(&mut self, p: Particle) {
        if self.list.len() < MAX_PARTICLES {
            self.list.push(p);
        }
    }

    /// Moves every particle on to `tick` (at most 120 ticks at once; further back is skipped), and drops
    /// the dead. The first call only sets the tick.
    pub fn advance_to(&mut self, tick: u64, looks: &HashMap<String, ParticleLook>) {
        let Some(now) = self.tick else {
            self.tick = Some(tick);
            return;
        };
        if tick <= now {
            if tick + MAX_CATCH_UP < now {
                self.list.clear();
                self.tick = Some(tick);
            }
            return;
        }
        let steps = (tick - now).min(MAX_CATCH_UP);
        for _ in 0..steps {
            self.step(looks);
        }
        self.tick = Some(tick);
    }

    fn step(&mut self, looks: &HashMap<String, ParticleLook>) {
        self.list.retain_mut(|p| {
            let Some(look) = looks.get(&*p.name) else {
                return false;
            };
            p.prev_pos = p.pos;
            p.prev_height = p.height;
            p.age += 1;
            if p.age >= look.life_time {
                return false;
            }
            if p.fixed_frame.is_some() {
                return true;
            }
            if !p.on_ground {
                p.pos[0] += p.velocity[0] * look.movement_modifier as f64;
                p.pos[1] += p.velocity[1] * look.movement_modifier as f64;
                p.vertical_speed += look.vertical_acceleration as f64;
                p.height += p.vertical_speed;
                if p.height <= 0.0 {
                    p.height = 0.0;
                    p.on_ground = true;
                }
            }
            if p.on_ground {
                p.velocity[0] *= look.ground_modifier as f64;
                p.velocity[1] *= look.ground_modifier as f64;
                p.pos[0] += p.velocity[0];
                p.pos[1] += p.velocity[1];
            }
            true
        });
    }

    /// The particles to draw, `frac` (0..1) of the way to the next tick.
    pub fn drawn(&self, frac: f64, looks: &HashMap<String, ParticleLook>, out: &mut Vec<DrawnParticle>) {
        for p in &self.list {
            let Some(look) = looks.get(&*p.name) else {
                continue;
            };
            let lerp = |a: f64, b: f64| a + (b - a) * frac;
            let left = look.life_time as f64 - p.age as f64 - frac;
            out.push(DrawnParticle {
                name: p.name.clone(),
                pos: [lerp(p.prev_pos[0], p.pos[0]), lerp(p.prev_pos[1], p.pos[1])],
                height: lerp(p.prev_height, p.height),
                variation: p.variation,
                progress: if p.fixed_frame.is_some() { 0.0 } else { (p.age as f64 + frac) * p.frame_speed },
                opacity: (left / look.fade_away as f64).clamp(0.0, 1.0),
                on_ground: p.on_ground,
                tint: p.tint,
                frame: p.fixed_frame,
            });
        }
    }

    /// How many particles are alive.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.list.len()
    }
}

#[cfg(test)]
mod tests {
    use unleashed_assets::graphics::RenderLayer;

    use super::*;

    #[test]
    fn a_foot_fires_when_the_frame_arrives_at_its_frame() {
        let (left, right) = ([5.0], [11.0]);
        assert_eq!(foot_event(Some(4), 5, 22, false, &left, &right), Some(false));
        assert_eq!(foot_event(Some(5), 5, 22, false, &left, &right), None);
        assert_eq!(foot_event(Some(10), 11, 22, false, &left, &right), Some(true));
        assert_eq!(foot_event(Some(5), 6, 22, false, &left, &right), None);
        assert_eq!(foot_event(None, 5, 22, false, &left, &right), None);
    }

    #[test]
    fn a_backwards_row_fires_its_feet_as_the_frames_run_down() {
        let (left, right) = ([5.0], [11.0]);
        // Down from 6 to 4: frames 4 and 5 are entered, the left foot's 5 among them.
        assert_eq!(foot_event(Some(6), 4, 22, true, &left, &right), Some(false));
        // Down from 12 to 10: frames 10 and 11 are entered, the right foot's 11 among them.
        assert_eq!(foot_event(Some(12), 10, 22, true, &left, &right), Some(true));
        // Forwards from 4 to 6 enters 5 and 6, the left foot's 5.
        assert_eq!(foot_event(Some(4), 6, 22, false, &left, &right), Some(false));
        // Backwards from 4 to 6 goes round the cycle the long way: 3, 2, 1, 22 ... 6 are entered, the right
        // foot's 11 among them.
        assert_eq!(foot_event(Some(4), 6, 22, true, &left, &right), Some(true));
    }

    #[test]
    fn a_backwards_row_wraps_round_the_cycle_downwards() {
        // Down from 2 to 21 of 22: frames 1, then 22, then 21 are entered, so the feet at 22 and 21 fire.
        assert_eq!(foot_event(Some(2), 21, 22, true, &[22.0], &[10.0]), Some(false));
        assert_eq!(foot_event(Some(2), 21, 22, true, &[10.0], &[21.0]), Some(true));
        assert_eq!(foot_event(Some(2), 21, 22, true, &[10.0], &[15.0]), None);
        // The same move forwards is the long way round: 3 to 21 enters 4 to 21 only.
        assert_eq!(foot_event(Some(3), 21, 22, false, &[10.0], &[15.0]), Some(true));
    }

    #[test]
    fn turning_a_quarter_east_sends_north_east() {
        let [x, y] = turned([0.0, -1.0], 0.25);
        assert!((x - 1.0).abs() < 1e-9 && y.abs() < 1e-9);
    }

    #[test]
    fn a_foot_frame_skipped_over_still_fires() {
        assert_eq!(foot_event(Some(4), 6, 22, false, &[5.0], &[11.0]), Some(false));
        // Round the cycle's end; the later foot wins.
        assert_eq!(foot_event(Some(20), 1, 21, false, &[5.0, 16.0], &[10.0, 21.0]), Some(true));
        assert_eq!(foot_event(Some(20), 6, 21, false, &[5.0], &[21.0]), Some(false));
    }

    fn looks() -> HashMap<String, ParticleLook> {
        let look = ParticleLook {
            variations: vec![vec![]],
            shadows: vec![],
            life_time: 20,
            fade_away: 4,
            movement_modifier: 0.1,
            ground_modifier: 0.8,
            vertical_acceleration: -0.004,
            render_layer: RenderLayer::Object,
            ground_layer: RenderLayer::LowerObject,
            shadow_on_ground: true,
        };
        HashMap::from([("p".to_string(), look)])
    }

    fn spawn() -> ParticleSpawn {
        ParticleSpawn {
            particle: Arc::from("p"),
            repeat_count: 1,
            repeat_count_deviation: 0,
            probability: 1.0,
            initial_height: 0.0,
            initial_height_deviation: 0.0,
            initial_vertical_speed: 0.0,
            initial_vertical_speed_deviation: 0.0,
            speed_from_center: 0.0,
            speed_from_center_deviation: 0.0,
            frame_speed: 1.0,
            frame_speed_deviation: 0.0,
            movement_multiplier: 0.0,
            offsets: vec![],
            offset_deviation: [[0.0; 2]; 2],
            rotate_offsets: false,
            tint: [1.0; 4],
            tile_tint: None,
        }
    }

    fn at(spawn: &ParticleSpawn, seed: u64) -> SpawnAt<'_> {
        SpawnAt {
            spawn,
            origin: [10.0, 20.0],
            orientation: 0.0,
            velocity: [0.0; 2],
            tile_tints: None,
            fixed: None,
            seed,
        }
    }

    fn drawn(p: &Particles, frac: f64) -> Vec<DrawnParticle> {
        let mut out = Vec::new();
        p.drawn(frac, &looks(), &mut out);
        out
    }

    #[test]
    fn same_seed_same_particles() {
        let mut s = spawn();
        s.offset_deviation = [[-1.0, -1.0], [1.0, 1.0]];
        let make = |seed| {
            let mut p = Particles::default();
            p.spawn(at(&s, seed), &looks());
            drawn(&p, 0.0)
        };
        assert_eq!(make(3), make(3));
        assert_ne!(make(3)[0].pos, make(4)[0].pos);
    }

    #[test]
    fn counts_follow_repeat_and_probability() {
        let mut s = spawn();
        s.repeat_count = 7;
        let mut p = Particles::default();
        p.spawn(at(&s, 1), &looks());
        assert_eq!(p.len(), 7);

        s.probability = 0.3;
        let mut total = 0;
        for seed in 0..1000 {
            let mut p = Particles::default();
            p.spawn(at(&s, seed), &looks());
            total += p.len();
        }
        let mean = total as f64 / 1000.0;
        assert!((1.9..2.3).contains(&mean), "mean {mean}");
    }

    #[test]
    fn offsets_turn_with_orientation() {
        let mut s = spawn();
        s.offsets = vec![[0.0, -1.0]];
        s.rotate_offsets = true;
        let mut a = at(&s, 1);
        a.orientation = 0.25;
        let mut p = Particles::default();
        p.spawn(a, &looks());
        let d = drawn(&p, 0.0)[0].pos;
        assert!((d[0] - 11.0).abs() < 1e-9 && (d[1] - 20.0).abs() < 1e-9, "{d:?}");
    }

    #[test]
    fn a_kept_particle_appears_at_every_offset() {
        let mut s = spawn();
        s.offsets = vec![[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];
        s.repeat_count = 3;
        let mut p = Particles::default();
        p.spawn(at(&s, 1), &looks());
        let d = drawn(&p, 0.0);
        assert_eq!(d.len(), 12);
        for o in &s.offsets {
            let n = d
                .iter()
                .filter(|q| {
                    (q.pos[0] - 10.0 - o[0] as f64).abs() < 1e-9 && (q.pos[1] - 20.0 - o[1] as f64).abs() < 1e-9
                })
                .count();
            assert_eq!(n, 3, "{o:?}");
        }
    }

    #[test]
    fn footprints_are_drawn_stronger_than_their_picture() {
        let name: Arc<str> = "print".into();
        assert_eq!(footprint_spawn(&name).tint, [1.0, 1.0, 1.0, FOOTPRINT_STRENGTH]);
    }

    #[test]
    fn unrotated_offset_stays() {
        let mut s = spawn();
        s.offsets = vec![[0.0, -1.0]];
        let mut a = at(&s, 1);
        a.orientation = 0.25;
        let mut p = Particles::default();
        p.spawn(a, &looks());
        let d = drawn(&p, 0.0)[0].pos;
        assert!((d[0] - 10.0).abs() < 1e-9 && (d[1] - 19.0).abs() < 1e-9, "{d:?}");
    }

    #[test]
    fn flies_lands_and_slides() {
        let mut s = spawn();
        s.offsets = vec![[1.0, 0.0]];
        s.speed_from_center = 0.01;
        s.initial_height = 0.2;
        s.initial_vertical_speed = 0.02;
        let mut p = Particles::default();
        let l = looks();
        p.advance_to(0, &l);
        p.spawn(at(&s, 1), &l);
        p.advance_to(1, &l);
        let d = &drawn(&p, 1.0)[0];
        assert!((d.pos[0] - 11.001).abs() < 1e-9, "{:?}", d.pos);
        assert!((d.height - 0.216).abs() < 1e-6, "{}", d.height);
        assert!(!d.on_ground);

        // The landing tick, from the formula.
        let (mut h, mut vz, mut tick) = (0.2, 0.02, 0);
        while h > 0.0 {
            vz += -0.004;
            h += vz;
            tick += 1;
        }
        let mut x = 11.0;
        let mut v = 0.01;
        for _ in 0..tick - 1 {
            x += v * 0.1;
        }
        p.advance_to(tick - 1, &l);
        assert!(!drawn(&p, 1.0)[0].on_ground);
        p.advance_to(tick, &l);
        let d = &drawn(&p, 1.0)[0];
        assert!(d.on_ground);
        assert_eq!(d.height, 0.0);
        x += v * 0.1;
        v *= 0.8;
        x += v;
        assert!((d.pos[0] - x).abs() < 1e-9, "{} vs {x}", d.pos[0]);
        p.advance_to(tick + 1, &l);
        v *= 0.8;
        x += v;
        assert!((drawn(&p, 1.0)[0].pos[0] - x).abs() < 1e-9);
    }

    #[test]
    fn dies_and_fades() {
        let s = spawn();
        let l = looks();
        let mut p = Particles::default();
        p.advance_to(0, &l);
        p.spawn(at(&s, 1), &l);
        p.advance_to(16, &l);
        assert_eq!(drawn(&p, 0.0)[0].opacity, 1.0);
        p.advance_to(18, &l);
        assert!((drawn(&p, 0.0)[0].opacity - 0.5).abs() < 1e-9);
        p.advance_to(19, &l);
        assert_eq!(p.len(), 1);
        p.advance_to(20, &l);
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn fixed_footprints_stay() {
        let s = spawn();
        let l = looks();
        let mut p = Particles::default();
        p.advance_to(0, &l);
        let mut a = at(&s, 1);
        a.fixed = Some((2, 1));
        p.spawn(a, &l);
        p.advance_to(10, &l);
        let d = &drawn(&p, 0.5)[0];
        assert_eq!((d.pos, d.frame, d.variation, d.progress), ([10.0, 20.0], Some(1), 2, 0.0));
        p.advance_to(20, &l);
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn particle_count_is_capped() {
        let mut s = spawn();
        s.repeat_count = 5000;
        let mut p = Particles::default();
        p.spawn(at(&s, 1), &looks());
        assert_eq!(p.len(), MAX_PARTICLES);
    }
}
