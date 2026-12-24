//! The smoke simulation: smoke sources turned into puffs that rise, drift, grow and fade by their
//! `trivial-smoke` prototype (see `.claude/briefs/phase1-rest.md`, SM2). Pure logic; the scene
//! builds the emitters from working machines and draws the puffs (SM3).

use std::collections::HashMap;
use std::sync::Arc;

use unleashed_assets::SmokeLook;

/// The most puffs alive at once; emitters skip spawning beyond it. A steam engine keeps up to about
/// 190 in the air.
pub const MAX_PUFFS: usize = 16384;
/// A puff reaches its `end_scale` after this fraction of its smoke's `spread_duration` (measured: the
/// game's plumes are about twice as wide as drawing the growth over the whole spread gives).
pub const GROW_FRACTION: f64 = 0.5;
/// How much a puff's own drift differs from the wind's, as a fraction of the wind's speed (each way, per
/// axis, chosen at random): the game's plumes fan out and wander where ours stayed a straight column.
pub const DRIFT_SPREAD: f64 = 0.1;
/// Every puff is drawn this much as opaque: "our smoke still appears too thick".
pub const SMOKE_OPACITY: f64 = 0.7;
/// A puff's speed (its rise and its drift) is this much faster or slower than the source's, chosen
/// at random: "some puffs of smoke in the game are slower than others".
pub const SPEED_SPREAD: f64 = 0.25;
/// A puff lives up to this fraction shorter than its smoke's `duration`, chosen at random: "there
/// needs to be some variance in the speed, and potentially also the life of a puff".
pub const LIFE_SPREAD: f64 = 0.3;
/// The most ticks one `advance_to` simulates.
const MAX_CATCH_UP: u64 = 300;

/// One smoke source of one entity, placed on the map.
#[derive(Clone, Debug)]
pub struct Emitter {
    /// Unique per entity and source (SM3: unit * 8 + source index).
    pub id: u64,
    /// Where puffs start, tiles (the entity's position plus the source's position for its direction).
    pub at: [f64; 2],
    pub smoke: Arc<str>,
    /// Puffs per tick while it is on.
    pub rate: f64,
    /// Whether it puffs now. An emitter that is off is known but idle: its first puffs come when it starts.
    pub on: bool,
    pub deviation: [f64; 2],
    pub vertical_speed: f64,
    pub vertical_speed_deviation: f64,
    /// How much a puff's rise slows each tick (the source's `vertical_speed_slowdown`).
    pub vertical_slowdown: f64,
    pub frame_deviation: f64,
    pub height: f64,
}

/// One puff in the air.
#[derive(Clone, Debug)]
struct Puff {
    smoke: Arc<str>,
    /// The id of the emitter that puffed it.
    source: u64,
    pos: [f64; 2],
    prev: [f64; 2],
    height: f64,
    prev_height: f64,
    vz: f64,
    /// Its drift, tiles per tick: the wind's when it was puffed out (the smoke is carried at the
    /// wind's speed, not slowed: the game's boiler plumes reach about 7 tiles in 480 ticks).
    vel: [f64; 2],
    /// How much `vz` shrinks each tick (from the emitter).
    slowdown: f64,
    age: u32,
    duration: u32,
    frame0: f64,
}

/// A puff to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnPuff {
    pub smoke: Arc<str>,
    /// Map position of its centre, tiles, raised by its height.
    pub pos: [f64; 2],
    pub scale: f64,
    /// 0-1, times the smoke's own colour alpha when drawn.
    pub opacity: f64,
    /// Animation time for its frame (`Layer::rect_at`).
    pub progress: f64,
}

/// The puffs of every emitter, simulated tick by tick.
#[derive(Default)]
pub struct Smoke {
    /// The wind, tiles per tick (east, south): what moves smoke `affected_by_wind` (see `set_wind`).
    wind: [f64; 2],
    puffs: Vec<Puff>,
    /// Puffs owed per emitter id (fractional), for the emitters seen lately.
    owed: HashMap<u64, f64>,
    tick: Option<u64>,
    /// The current emitters' ids, sorted. Kept here to reuse its memory each tick.
    ids: Vec<u64>,
}

impl Smoke {
    /// Simulates to `tick`, emitting from `emitters` on every tick in between. A tick further
    /// than `MAX_CATCH_UP` behind the last one (a save load, a new session) clears the puffs
    /// first; a smaller step back does nothing.
    ///
    /// An emitter that is on and comes into view already working (no owed puffs yet, as after a
    /// clear or a stop) gets the puffs it would have in the air had it been working all along, so
    /// its plume is there at once.
    pub fn advance_to(&mut self, tick: u64, emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) {
        let Some(now) = self.tick else {
            self.begin(tick, emitters, looks);
            return;
        };
        if tick + MAX_CATCH_UP < now {
            self.clear();
            self.begin(tick, emitters, looks);
            return;
        }
        if tick <= now {
            return;
        }
        // Far behind (say, after a pause): simulate only the last few ticks.
        let from = if tick - now > MAX_CATCH_UP { tick - MAX_CATCH_UP } else { now };
        for e in emitters {
            if e.on && !self.owed.contains_key(&e.id) {
                self.prefill(from, e, looks);
            }
        }
        for n in from + 1..=tick {
            self.step(n, emitters, looks);
        }
        self.tick = Some(tick);
    }

    /// Starts the simulation at `tick`, with no puffs yet: the emitters that are on are prefilled,
    /// the ones that are off wait.
    fn begin(&mut self, tick: u64, emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) {
        for e in emitters {
            if e.on {
                self.prefill(tick, e, looks);
            } else {
                self.wait(e, looks);
            }
        }
        self.tick = Some(tick);
    }

    /// Gives an idle emitter its owed start (the same random start as a new working one), if it has a look.
    fn wait(&mut self, e: &Emitter, looks: &HashMap<String, SmokeLook>) {
        if looks.contains_key(&*e.smoke) {
            self.owed.entry(e.id).or_insert_with(|| random(e.id, 0, 1));
        }
    }

    /// Adds the puffs `e` would have in the air at `tick` had it been working all along. Its puffs
    /// from an earlier time in view are removed first. Its owed puffs carry on from the simulation.
    fn prefill(&mut self, tick: u64, e: &Emitter, looks: &HashMap<String, SmokeLook>) {
        let Some(look) = looks.get(&*e.smoke) else {
            return;
        };
        self.puffs.retain(|p| p.source != e.id);
        let mut fresh = Smoke { wind: self.wind, ..Default::default() };
        for n in tick.saturating_sub(look.duration as u64) + 1..=tick {
            fresh.step(n, std::slice::from_ref(e), looks);
        }
        if let Some(&due) = fresh.owed.get(&e.id) {
            self.owed.insert(e.id, due);
        }
        let room = MAX_PUFFS.saturating_sub(self.puffs.len());
        self.puffs.extend(fresh.puffs.into_iter().take(room));
    }

    /// Appends every puff to `out`, `frac` of the way from its previous tick to its current one.
    pub fn puffs(&self, frac: f64, looks: &HashMap<String, SmokeLook>, out: &mut Vec<DrawnPuff>) {
        for p in &self.puffs {
            let Some(look) = looks.get(&*p.smoke) else {
                continue;
            };
            let duration = p.duration as f64;
            // frac 0 is the previous tick, 1 the current one: a puff is one tick younger at 0.
            let a = (p.age as f64 - 1.0 + frac).max(0.0).min(duration);
            let x = lerp(p.prev[0], p.pos[0], frac);
            let y = lerp(p.prev[1], p.pos[1], frac) - lerp(p.prev_height, p.height, frac);
            let grown = if look.spread == 0 { 1.0 } else { (a / (look.spread as f64 * GROW_FRACTION)).min(1.0) };
            let scale = look.start_scale as f64 + (look.end_scale as f64 - look.start_scale as f64) * grown;
            let fade_in = if look.fade_in == 0 { 1.0 } else { (a / look.fade_in as f64).min(1.0) };
            let fade_away = if look.fade_away == 0 { 1.0 } else { ((duration - a) / look.fade_away as f64).min(1.0) };
            out.push(DrawnPuff {
                smoke: p.smoke.clone(),
                pos: [x, y],
                scale,
                opacity: (fade_in * fade_away).clamp(0.0, 1.0) * SMOKE_OPACITY,
                progress: a + p.frame0,
            });
        }
    }

    /// How many puffs are alive.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.puffs.len()
    }

    /// Sets the wind from the bridge's speed (tiles per tick) and orientation (turns, 0 north,
    /// clockwise: the way it blows towards).
    pub fn set_wind(&mut self, speed: f64, orientation: f64) {
        let a = orientation * std::f64::consts::TAU;
        self.wind = [speed * a.sin(), -speed * a.cos()];
    }

    /// Forgets every puff and every owed puff. The next `advance_to` starts afresh.
    pub fn clear(&mut self) {
        self.puffs.clear();
        self.owed.clear();
        self.tick = None;
    }

    /// Simulates one tick, `n`: the puffs move and age, then the emitters spawn.
    fn step(&mut self, n: u64, emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) {
        let wind = self.wind;
        for p in &mut self.puffs {
            p.prev = p.pos;
            p.prev_height = p.height;
            p.age += 1;
            p.pos[0] += p.vel[0];
            p.pos[1] += p.vel[1];
            p.height += p.vz;
            p.vz *= p.slowdown;
        }
        self.puffs.retain(|p| p.age < p.duration);

        // Only the emitters given now keep their owed puffs; the others are dropped.
        self.ids.clear();
        self.ids.extend(emitters.iter().map(|e| e.id));
        self.ids.sort_unstable();
        let ids = &self.ids;
        self.owed.retain(|id, _| ids.binary_search(id).is_ok());

        for e in emitters {
            let Some(look) = looks.get(&*e.smoke) else {
                self.owed.remove(&e.id);
                continue;
            };
            if !e.on {
                self.wait(e, looks);
                continue;
            }
            // A new source starts at a random point between its puffs, so sources don't puff in step.
            let mut due = *self.owed.entry(e.id).or_insert_with(|| random(e.id, 0, 1));
            due += e.rate;
            let mut k = 0;
            while due >= 1.0 && self.puffs.len() < MAX_PUFFS {
                let base = k * 8;
                let r = |i: u64| random(e.id, n, base + i);
                let pos =
                    [e.at[0] + e.deviation[0] * (2.0 * r(0) - 1.0), e.at[1] + e.deviation[1] * (2.0 * r(1) - 1.0)];
                // This puff's speed, a little faster or slower than its source's.
                let pace = 1.0 + SPEED_SPREAD * (2.0 * r(6) - 1.0);
                let vz = (e.vertical_speed + e.vertical_speed_deviation * (2.0 * r(2) - 1.0)) * pace;
                let speed = wind[0].hypot(wind[1]);
                let drift = [
                    (wind[0] + speed * DRIFT_SPREAD * (2.0 * r(4) - 1.0)) * pace,
                    (wind[1] + speed * DRIFT_SPREAD * (2.0 * r(5) - 1.0)) * pace,
                ];
                self.puffs.push(Puff {
                    smoke: e.smoke.clone(),
                    source: e.id,
                    pos,
                    prev: pos,
                    height: e.height,
                    prev_height: e.height,
                    vz,
                    vel: if look.affected_by_wind { drift } else { [0.0, 0.0] },
                    slowdown: e.vertical_slowdown,
                    age: 0,
                    duration: ((look.duration as f64) * (1.0 - LIFE_SPREAD * r(7))).round().max(1.0) as u32,
                    frame0: e.frame_deviation * r(3),
                });
                due -= 1.0;
                k += 1;
            }
            if due >= 1.0 {
                // The cap stopped the spawns: drop the rest, or the emitter would burst once there is room.
                due = 0.999;
            }
            self.owed.insert(e.id, due);
        }
    }
}

/// `a + (b - a) * t`.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// A number in [0, 1) from three integers (splitmix64 of their mix).
pub(crate) fn random(a: u64, b: u64, c: u64) -> f64 {
    let mut x = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use unleashed_assets::graphics::{Layer, LayerKind, SpriteRect};

    use super::*;

    fn placeholder() -> Layer {
        Layer {
            rect: SpriteRect { file: Arc::from("__base__/smoke.png"), x: 0, y: 0, w: 32, h: 32 },
            scale: 1.0,
            shift: [0.0; 2],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
        }
    }

    fn look() -> SmokeLook {
        SmokeLook {
            layers: vec![placeholder()],
            duration: 100,
            fade_in: 10,
            fade_away: 50,
            spread: 100,
            start_scale: 0.2,
            end_scale: 1.0,
            colour: [1.0; 4],
            cyclic: false,
            affected_by_wind: true,
        }
    }

    fn looks() -> HashMap<String, SmokeLook> {
        HashMap::from([("s".to_string(), look())])
    }

    /// An emitter that is on, puffing `rate` a tick.
    fn emitter(id: u64, rate: f64) -> Emitter {
        Emitter {
            id,
            at: [0.0, 0.0],
            smoke: Arc::from("s"),
            rate,
            on: true,
            deviation: [0.0, 0.0],
            vertical_speed: 0.1,
            vertical_speed_deviation: 0.0,
            vertical_slowdown: 1.0,
            frame_deviation: 0.0,
            height: 0.0,
        }
    }

    fn drawn(smoke: &Smoke, frac: f64) -> Vec<DrawnPuff> {
        let mut out = Vec::new();
        smoke.puffs(frac, &looks(), &mut out);
        out
    }

    #[test]
    fn a_frequency_of_one_a_tick_spawns_about_one_a_tick() {
        let mut smoke = Smoke::default();
        let emitters = [emitter(1, 1.0)];
        smoke.advance_to(0, &emitters, &looks());
        smoke.advance_to(10, &emitters, &looks());
        assert!((9..=11).contains(&smoke.len()), "got {}", smoke.len());
    }

    #[test]
    fn puffs_expire_at_their_duration() {
        let mut smoke = Smoke::default();
        let emitters = [emitter(1, 1.0)];
        smoke.advance_to(0, &emitters, &looks());
        smoke.advance_to(200, &emitters, &looks());
        assert!(smoke.len() <= 101, "got {}", smoke.len());
    }

    #[test]
    fn a_puff_at_age_ten_is_drawn_where_the_wind_and_rise_put_it() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        assert_eq!(smoke.len(), 1);
        smoke.advance_to(11, &[], &looks());
        let out = drawn(&smoke, 1.0);
        assert_eq!(out.len(), 1);
        let p = &out[0];
        let expected = 0.2 + 0.8 * 10.0 / (100.0 * GROW_FRACTION);
        assert!((p.scale - expected).abs() < 1e-6, "scale {}", p.scale);
        assert!((p.opacity - SMOKE_OPACITY).abs() < 1e-9, "opacity {}", p.opacity);
        assert!(p.pos[0].abs() < 1e-9, "x {}", p.pos[0]);
        // Ten ticks of rise at 0.1 a tick, give or take the puff's own pace.
        assert!((-(1.0 + SPEED_SPREAD)..=-(1.0 - SPEED_SPREAD)).contains(&p.pos[1]), "y {}", p.pos[1]);
        assert!((p.progress - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_puff_reaches_its_end_scale_after_a_fraction_of_the_spread() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1 + (100.0 * GROW_FRACTION) as u64, &[], &looks());
        let out = drawn(&smoke, 1.0);
        assert_eq!(out.len(), 1);
        assert!((out[0].scale - 1.0).abs() < 1e-9, "scale {}", out[0].scale);
    }

    #[test]
    fn puffs_drift_a_little_differently_from_the_wind_and_each_other() {
        let mut smoke = Smoke::default();
        smoke.set_wind(0.02, 0.0);
        let e = [emitter(1, 1.0)];
        smoke.advance_to(0, &e, &looks());
        smoke.advance_to(20, &e, &looks());
        smoke.advance_to(30, &[], &looks());
        let out = drawn(&smoke, 1.0);
        assert!(out.len() >= 15);
        // Each puff is at most DRIFT_SPREAD of the wind's speed off its drift on each axis, and they differ.
        // Its pace scales the wind and that spread too, so the wind's own speed counts SPEED_SPREAD more.
        let tol_x = 0.02 * DRIFT_SPREAD * (1.0 + SPEED_SPREAD) + 1e-12;
        let tol_y = 0.02 * (SPEED_SPREAD + DRIFT_SPREAD * (1.0 + SPEED_SPREAD)) + 1e-12;
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for p in &smoke.puffs {
            let age = p.age as f64;
            // North is up (-y): the wind is (0, -0.02).
            let dx = p.pos[0] / age;
            let dy = p.pos[1] / age + 0.02;
            assert!(dx.abs() <= tol_x, "dx {dx}");
            assert!(dy.abs() <= tol_y, "dy {dy}");
            lo = lo.min(dx);
            hi = hi.max(dx);
        }
        assert!(hi - lo > 1e-4, "no spread: {lo}..{hi}");
    }

    #[test]
    fn still_air_gives_no_drift() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(0, &e, &looks());
        smoke.advance_to(20, &e, &looks());
        assert!(smoke.puffs.iter().all(|p| p.pos == [0.0, 0.0]));
    }

    #[test]
    fn a_puff_fades_away_over_its_last_ticks() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        // The puff's own duration (its life varies): stop 25 ticks before it is gone.
        let duration = smoke.puffs[0].duration as u64;
        smoke.advance_to(duration - 24, &[], &looks());
        let out = drawn(&smoke, 1.0);
        assert_eq!(out.len(), 1);
        let want = 0.5 * SMOKE_OPACITY;
        assert!((out[0].opacity - want).abs() < 1e-9, "opacity {}", out[0].opacity);
    }

    #[test]
    fn the_same_calls_give_the_same_puffs() {
        let run = || {
            let mut smoke = Smoke::default();
            let mut e = emitter(7, 45.0 / 106.0);
            e.deviation = [0.3, 0.2];
            e.vertical_speed_deviation = 0.05;
            e.frame_deviation = 20.0;
            smoke.advance_to(0, std::slice::from_ref(&e), &looks());
            smoke.advance_to(50, std::slice::from_ref(&e), &looks());
            drawn(&smoke, 0.5)
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn the_puff_cap_holds_with_a_huge_frequency() {
        let mut smoke = Smoke::default();
        let emitters = [emitter(1, 1.0e6)];
        smoke.advance_to(0, &emitters, &looks());
        smoke.advance_to(10, &emitters, &looks());
        assert_eq!(smoke.len(), MAX_PUFFS);
    }

    #[test]
    fn an_emitter_without_a_look_spawns_nothing() {
        let mut smoke = Smoke::default();
        let mut e = emitter(1, 1.0);
        e.smoke = Arc::from("missing");
        smoke.advance_to(0, std::slice::from_ref(&e), &looks());
        smoke.advance_to(10, std::slice::from_ref(&e), &looks());
        assert_eq!(smoke.len(), 0);
    }

    #[test]
    fn random_stays_in_unit_range() {
        for i in 0..10_000u64 {
            let r = random(i, i.wrapping_mul(7), i.wrapping_mul(13));
            assert!((0.0..1.0).contains(&r), "random gave {r}");
        }
    }

    #[test]
    fn sources_start_at_random_points_in_their_cycle() {
        // At half a puff a tick an emitter spawns every other tick; where it starts is random.
        let first_spawn = |id: u64| {
            let mut smoke = Smoke::default();
            let e = [emitter(id, 0.5)];
            smoke.advance_to(0, &e, &looks());
            for t in 1..=2 {
                smoke.advance_to(t, &e, &looks());
                if smoke.len() > 0 {
                    return t;
                }
            }
            panic!("no spawn by tick 2");
        };
        let firsts: Vec<u64> = (1..=16).map(first_spawn).collect();
        assert!(firsts.contains(&1) && firsts.contains(&2), "first spawns {firsts:?}");
    }

    #[test]
    fn a_removed_emitter_loses_its_owed_puffs() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 30.0 / 106.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 30.0 / 106.0)], &looks());
        assert!(smoke.owed.contains_key(&1));
        smoke.advance_to(2, &[], &looks());
        assert!(smoke.owed.is_empty());
    }

    #[test]
    fn a_gap_simulates_only_the_last_catch_up_ticks() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(0, &e, &looks());
        smoke.advance_to(1000, &e, &looks());
        assert!(smoke.puffs.iter().all(|p| p.age <= MAX_CATCH_UP as u32));
        // One spawn a tick over the last 300 ticks. Each puff lives 70 to 100 ticks (its life varies),
        // so the ones under 70 ticks old are all alive and the ones 100 or more are all gone.
        assert!((70..=100).contains(&smoke.len()), "got {}", smoke.len());
    }

    #[test]
    fn puffs_are_gone_at_their_duration() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        let duration = smoke.puffs[0].duration as u64;
        smoke.advance_to(duration, &[], &looks());
        assert_eq!(smoke.len(), 1, "age {} is still alive", duration - 1);
        smoke.advance_to(duration + 1, &[], &looks());
        assert_eq!(smoke.len(), 0, "age {duration} is gone");
    }

    #[test]
    fn frac_zero_is_the_previous_tick() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(11, &[], &looks());
        let out = drawn(&smoke, 0.0);
        assert_eq!(out.len(), 1);
        let p = &out[0];
        // Nine wind steps and nine ticks of rise: the state at age 9.
        assert!(p.pos[0].abs() < 1e-9, "x {}", p.pos[0]);
        // Nine ticks of rise at 0.1 a tick, give or take the puff's own pace.
        assert!((-(0.9 * (1.0 + SPEED_SPREAD))..=-(0.9 * (1.0 - SPEED_SPREAD))).contains(&p.pos[1]), "y {}", p.pos[1]);
        let expected = 0.2 + 0.8 * 9.0 / (100.0 * GROW_FRACTION);
        assert!((p.scale - expected).abs() < 1e-6, "scale {}", p.scale);
        assert!((p.opacity - 0.9 * SMOKE_OPACITY).abs() < 1e-9, "opacity {}", p.opacity);
        assert!((p.progress - 9.0).abs() < 1e-9, "progress {}", p.progress);
    }

    #[test]
    fn a_small_step_back_does_nothing() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(400, &e, &looks());
        smoke.advance_to(410, &e, &looks());
        let before = smoke.len();
        smoke.advance_to(200, &e, &looks());
        assert_eq!(smoke.len(), before);
        assert_eq!(smoke.tick, Some(410));
    }

    #[test]
    fn a_big_step_back_starts_afresh() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(1000, &e, &looks());
        smoke.advance_to(1010, &e, &looks());
        assert!(smoke.len() > 0);
        // Seen idle at 500: it has no puffs, and it starts afresh when it turns on.
        let off = Emitter { on: false, ..emitter(1, 1.0) };
        smoke.advance_to(500, std::slice::from_ref(&off), &looks());
        assert_eq!(smoke.tick, Some(500));
        assert_eq!(smoke.len(), 0);
        smoke.advance_to(501, &e, &looks());
        assert_eq!(smoke.len(), 1);
    }

    #[test]
    fn clear_forgets_everything_and_the_tick() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(0, &e, &looks());
        smoke.advance_to(10, &e, &looks());
        smoke.clear();
        assert_eq!(smoke.len(), 0);
        assert!(smoke.owed.is_empty());
        assert_eq!(smoke.tick, None);
        // The next call only sets the tick, as on a fresh Smoke (here the emitter is idle).
        let off = Emitter { on: false, ..emitter(1, 1.0) };
        smoke.advance_to(5, std::slice::from_ref(&off), &looks());
        assert_eq!(smoke.len(), 0);
    }

    #[test]
    fn a_capped_emitter_does_not_burst_when_there_is_room() {
        let mut smoke = Smoke::default();
        let big = emitter(2, 1.0e6);
        let small = emitter(1, 600.0 / 106.0);
        // The big emitter fills the cap on tick 1; its puffs all expire on tick 101.
        smoke.advance_to(0, &[big.clone(), small.clone()], &looks());
        smoke.advance_to(1, &[big, small.clone()], &looks());
        for t in 2..=130 {
            smoke.advance_to(t, std::slice::from_ref(&small), &looks());
            // Spawns this tick are the puffs of age 0.
            let spawned = smoke.puffs.iter().filter(|p| p.age == 0).count();
            assert!(spawned <= 11, "tick {t} spawned {spawned}");
        }
    }

    #[test]
    fn the_wind_carries_puffs_its_way() {
        let mut smoke = Smoke::default();
        // East at 0.005 tiles a tick: orientation a quarter turn.
        smoke.set_wind(0.005, 0.25);
        assert!((smoke.wind[0] - 0.005).abs() < 1e-12 && smoke.wind[1].abs() < 1e-12, "{:?}", smoke.wind);
        // North: y goes negative.
        smoke.set_wind(0.01, 0.0);
        assert!(smoke.wind[0].abs() < 1e-12 && (smoke.wind[1] + 0.01).abs() < 1e-12, "{:?}", smoke.wind);
    }

    #[test]
    fn a_puff_drifts_with_the_wind_at_its_speed() {
        let looks = looks();
        let mut smoke = Smoke::default();
        smoke.set_wind(0.02, 0.25);
        smoke.advance_to(0, &[], &looks);
        // One puff, then nothing more.
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks);
        smoke.advance_to(90, &[], &looks);
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        assert_eq!(out.len(), 1);
        // 0.02 a tick for the 89 ticks after its birth, give or take the puff's own pace and drift.
        let want = 0.02 * 89.0;
        let slack = want * (SPEED_SPREAD + DRIFT_SPREAD * (1.0 + SPEED_SPREAD)) + 1e-9;
        assert!((out[0].pos[0] - want).abs() <= slack, "x {} want {want}", out[0].pos[0]);
    }

    #[test]
    fn game_rate_is_frequency_per_106_ticks() {
        // Measured in the game: a steel furnace (frequency 10) puffs every 10.6 ticks.
        let mut looks = looks();
        looks.get_mut("s").unwrap().duration = 2000;
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[], &looks);
        smoke.advance_to(212, &[emitter(1, 10.0 / 106.0)], &looks);
        assert!((19..=21).contains(&smoke.len()), "{}", smoke.len());
    }

    #[test]
    fn puffs_differ_in_pace() {
        // 50 puffs from one emitter in one tick; one tick on, each has risen by its own speed.
        let mut e = emitter(1, 50.0);
        e.vertical_speed_deviation = 0.02;
        let mut smoke = Smoke::default();
        smoke.advance_to(0, std::slice::from_ref(&e), &looks());
        smoke.advance_to(1, std::slice::from_ref(&e), &looks());
        assert_eq!(smoke.len(), 50);
        smoke.advance_to(2, &[], &looks());
        let heights: Vec<f64> = smoke.puffs.iter().map(|p| p.height).collect();
        // The rise is 0.1 a tick, times the pace, plus the deviation (scaled by the pace too).
        let tol = 0.1 * SPEED_SPREAD + 0.02 * (1.0 + SPEED_SPREAD) + 1e-12;
        for h in &heights {
            assert!((h - 0.1).abs() <= tol, "rise {h}");
        }
        let lo = heights.iter().copied().fold(f64::MAX, f64::min);
        let hi = heights.iter().copied().fold(f64::MIN, f64::max);
        assert!(hi - lo > 1e-6, "all alike: {lo}..{hi}");
    }

    #[test]
    fn puffs_differ_in_life() {
        let mut e = emitter(1, 50.0);
        e.vertical_speed = 0.0;
        let mut smoke = Smoke::default();
        smoke.advance_to(0, std::slice::from_ref(&e), &looks());
        smoke.advance_to(1, std::slice::from_ref(&e), &looks());
        assert_eq!(smoke.len(), 50);
        let lo = (100.0 * (1.0 - LIFE_SPREAD)).round() as u32;
        let durations: Vec<u32> = smoke.puffs.iter().map(|p| p.duration).collect();
        assert!(durations.iter().all(|d| (lo..=100).contains(d)), "durations {durations:?}");
        assert!(durations.iter().any(|&d| d != durations[0]), "all alike: {durations:?}");
    }

    #[test]
    fn opacity_is_scaled() {
        // Past its fade-in and well before its fade-away: drawn at SMOKE_OPACITY.
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(21, &[], &looks());
        let out = drawn(&smoke, 1.0);
        assert_eq!(out.len(), 1);
        assert!((out[0].opacity - SMOKE_OPACITY).abs() < 1e-9, "opacity {}", out[0].opacity);
    }

    #[test]
    fn an_idle_emitter_puffs_nothing() {
        let off = Emitter { on: false, ..emitter(1, 1.0) };
        let mut smoke = Smoke::default();
        smoke.advance_to(0, std::slice::from_ref(&off), &looks());
        smoke.advance_to(10, std::slice::from_ref(&off), &looks());
        assert_eq!(smoke.len(), 0);
    }

    #[test]
    fn a_machine_seen_working_has_its_plume_at_once() {
        // Its puffs of the last 100 ticks are in the air at the first frame (each lives 70 to 100 ticks).
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &[emitter(1, 1.0)], &looks());
        assert!((70..=100).contains(&smoke.len()), "got {}", smoke.len());
    }

    #[test]
    fn a_machine_seen_idle_then_working_starts_afresh() {
        let off = Emitter { on: false, ..emitter(1, 1.0) };
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, std::slice::from_ref(&off), &looks());
        smoke.advance_to(1001, &[emitter(1, 1.0)], &looks());
        assert!(smoke.len() <= 2, "got {}", smoke.len());
    }

    #[test]
    fn an_emitter_that_joins_later_is_prefilled_too() {
        let mut smoke = Smoke::default();
        let e1 = emitter(1, 1.0);
        let e2 = emitter(2, 1.0);
        smoke.advance_to(1000, std::slice::from_ref(&e1), &looks());
        smoke.advance_to(1001, &[e1, e2], &looks());
        let joined = smoke.puffs.iter().filter(|p| p.source == 2).count();
        assert!((70..=100).contains(&joined), "got {joined}");
    }

    #[test]
    fn an_emitter_that_comes_back_has_at_most_a_full_plume() {
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1001, &[], &looks());
        smoke.advance_to(1011, &[emitter(1, 1.0)], &looks());
        assert!(smoke.len() <= 100, "got {}", smoke.len());
    }

    #[test]
    fn prefilled_puffs_are_the_same_each_time() {
        let run = || {
            let mut smoke = Smoke::default();
            let mut e = emitter(3, 1.0);
            e.deviation = [0.3, 0.2];
            e.vertical_speed_deviation = 0.05;
            smoke.advance_to(1000, std::slice::from_ref(&e), &looks());
            smoke.advance_to(1001, std::slice::from_ref(&e), &looks());
            drawn(&smoke, 0.5)
        };
        assert_eq!(run(), run());
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;
    use unleashed_assets::graphics::{Layer, LayerKind, SpriteRect};

    fn look(duration: u32) -> SmokeLook {
        SmokeLook {
            layers: vec![Layer {
                rect: SpriteRect { file: Arc::from("__base__/smoke.png"), x: 0, y: 0, w: 32, h: 32 },
                scale: 1.0,
                shift: [0.0; 2],
                kind: LayerKind::Normal,
                tint: [1.0; 4],
                additive: false,
                runtime_tint: false,
                leaves: false,
                render_layer: None,
                anim: None,
            }],
            duration,
            fade_in: 0,
            fade_away: 0,
            spread: 100,
            start_scale: 0.2,
            end_scale: 1.0,
            colour: [1.0; 4],
            cyclic: false,
            affected_by_wind: false,
        }
    }

    #[test]
    fn a_stone_furnace_puffs_about_every_21_ticks() {
        // The stone furnace's frequency is 5: a puff every 106 / 5 = 21.2 ticks (measured in the game).
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let e = Emitter {
            id: 1,
            at: [0.0, 0.0],
            smoke: Arc::from("s"),
            rate: 5.0 / 106.0,
            on: true,
            deviation: [0.1, 0.1],
            vertical_speed: 0.08,
            vertical_speed_deviation: 0.0,
            vertical_slowdown: 0.965,
            frame_deviation: 60.0,
            height: 0.0,
        };
        let mut smoke = Smoke::default();
        smoke.advance_to(0, std::slice::from_ref(&e), &looks);
        let mut spawns = 0;
        for t in 1..=240 {
            smoke.advance_to(t, std::slice::from_ref(&e), &looks);
            spawns += smoke.puffs.iter().filter(|p| p.age == 0).count();
        }
        // 240 / 21.2 = 11.3 spawns in 240 ticks, within a spawn either way.
        assert!((10..=13).contains(&spawns), "spawns {spawns}");
    }

    #[test]
    fn a_puff_grows_from_its_start_scale_to_its_end_scale_at_its_spread() {
        let looks = HashMap::from([("s".to_string(), look(300))]);
        let e = Emitter {
            id: 1,
            at: [0.0, 0.0],
            smoke: Arc::from("s"),
            rate: 1.0,
            on: true,
            deviation: [0.0, 0.0],
            vertical_speed: 0.1,
            vertical_speed_deviation: 0.0,
            vertical_slowdown: 1.0,
            frame_deviation: 0.0,
            height: 0.0,
        };
        let mut smoke = Smoke::default();
        smoke.advance_to(0, std::slice::from_ref(&e), &looks);
        smoke.advance_to(1, std::slice::from_ref(&e), &looks);
        let mut out = Vec::new();
        smoke.puffs(0.0, &looks, &mut out);
        assert!((out[0].scale - 0.2).abs() < 1e-6, "age 0 scale {}", out[0].scale);
        // The spread is 100 ticks here: by then the puff has reached its end scale.
        smoke.advance_to(101, &[], &looks);
        out.clear();
        smoke.puffs(1.0, &looks, &mut out);
        assert!((out[0].scale - 1.0).abs() < 1e-6, "spread scale {}", out[0].scale);
    }

    /// A puff at its birth, rising at `vz` and slowing by `slowdown` each tick, with no drift.
    fn rising(vz: f64, slowdown: f64) -> Puff {
        Puff {
            smoke: Arc::from("s"),
            source: 1,
            pos: [0.0; 2],
            prev: [0.0; 2],
            height: 0.0,
            prev_height: 0.0,
            vz,
            vel: [0.0; 2],
            slowdown,
            age: 0,
            duration: 600,
            frame0: 0.0,
        }
    }

    #[test]
    fn a_furnace_puffs_are_about_three_quarters_of_a_tile_apart_at_their_base() {
        // Puffs 12 ticks apart: the older is 24 ticks old, the younger 12. The game's column shows
        // about 0.73 tile: 0.5 of rise (0.08 a tick slowing by 0.965) and 0.24 of wind (0.02 a tick).
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let mut smoke = Smoke::default();
        smoke.set_wind(0.02, 0.0);
        let mut old = rising(0.08, 0.965);
        old.vel = [0.0, -0.02];
        smoke.puffs.push(old);
        for n in 1..=12 {
            smoke.step(n, &[], &looks);
        }
        let mut young = rising(0.08, 0.965);
        young.vel = [0.0, -0.02];
        smoke.puffs.push(young);
        for n in 13..=24 {
            smoke.step(n, &[], &looks);
        }
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        assert_eq!(out.len(), 2);
        let spacing = (out[0].pos[1] - out[1].pos[1]).abs();
        assert!((0.6..=0.85).contains(&spacing), "spacing {spacing} tiles");
    }

    #[test]
    fn a_puff_stops_rising_after_about_two_tiles_without_wind() {
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let mut smoke = Smoke::default();
        smoke.puffs.push(rising(0.08, 0.965));
        for n in 1..=300 {
            smoke.step(n, &[], &looks);
        }
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        let up = -out[0].pos[1];
        // 0.08 / (1 - 0.965) = 2.29 tiles.
        assert!((2.1..=2.4).contains(&up), "height {up} tiles");
    }
}
