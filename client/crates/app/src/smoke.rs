//! The smoke simulation: smoke sources turned into puffs that rise, drift, grow and fade by their
//! `trivial-smoke` prototype (see `.claude/briefs/phase1-rest.md`, SM2). Pure logic; the scene
//! builds the emitters from machines and draws the puffs (SM3).
//!
//! A puff's flight is worked out from its birth, not stepped: where it is `a` ticks after it is
//! born follows from its start, its speed and its rise. Which puffs an emitter puffs out on a tick
//! follows from the emitter's id and the tick alone, so a plume is the same whenever its machine
//! comes into view, and filling one costs little.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use unleashed_assets::SmokeLook;

/// The most puffs drawn at once. Near it (past 95 %) every plume is thinned alike when drawn (see `Smoke::puffs`).
/// A steam engine keeps up to about 190 in the air.
pub const MAX_PUFFS: usize = 16384;
/// The most puffs kept in the air: about 800 steam engines' plumes. Past it the plumes are thinned as
/// they are made (see `share_kept`).
pub const MAX_KEPT: usize = 131_072;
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
/// A puff without an emitter is carried at the wind's speed times a factor from this range, chosen at random.
pub const PUFF_WIND_LOW: f64 = 0.55;
pub const PUFF_WIND_HIGH: f64 = 1.1;
/// A puff without an emitter also drifts at up to this many tiles a tick on each axis, chosen at random.
pub const PUFF_DRIFT: f64 = 0.007;
/// A jump of more ticks than this, back or forward, starts the smoke afresh (see `Smoke::advance_to`).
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

/// One puff in the air. Its flight is fixed at its birth: `place` says where it is `a` ticks later.
#[derive(Clone, Debug)]
struct Puff {
    smoke: Arc<str>,
    /// The id of the emitter that puffed it.
    source: u64,
    /// The tick it was puffed out on.
    born: u64,
    /// A random number in [0, 1): the puff is kept while the share kept is above it (see `share_kept`).
    share: f64,
    /// A random number in [0, 1): the puff is drawn while it is below the draw share (see `puffs`).
    show: f64,
    /// Where it was puffed out, tiles.
    at: [f64; 2],
    /// Its height when it was puffed out, tiles.
    height: f64,
    /// Its rise when it was puffed out, tiles a tick (it slows by `slowdown` each tick).
    vz: f64,
    /// Its drift, tiles per tick: the wind's when it was puffed out (the smoke is carried at the
    /// wind's speed, not slowed: the game's boiler plumes reach about 7 tiles in 480 ticks).
    vel: [f64; 2],
    /// How much `vz` shrinks each tick (from the emitter).
    slowdown: f64,
    /// How long it lives, ticks.
    duration: u32,
    /// Where its animation starts, in ticks (its smoke's frames over the speed).
    frame0: f64,
    /// The ticks the fade is counted over (a puff without an emitter fades over its smoke's full duration,
    /// even when it expires sooner).
    fade_span: f64,
    /// The opacity it is drawn at (`SMOKE_OPACITY` for an emitter's, 1 for a puff without one).
    opacity: f64,
    /// The latest progress its animation may show: short of the animation's wrap back to its first frame.
    last_progress: f64,
}

impl Puff {
    /// Its age at `tick`, in ticks.
    fn age(&self, tick: u64) -> u64 {
        tick.saturating_sub(self.born)
    }

    /// Its ground position and its height, `a` ticks after its birth.
    fn place(&self, a: f64) -> ([f64; 2], f64) {
        let pos = [self.at[0] + self.vel[0] * a, self.at[1] + self.vel[1] * a];
        (pos, self.height + self.vz * risen(self.slowdown, a))
    }
}

/// How far a puff that rises at 1 a tick, and slows by `slowdown` each tick, has risen after `a`
/// ticks: the sum of `slowdown^i` for i in 0..`a`.
fn risen(slowdown: f64, a: f64) -> f64 {
    let s = slowdown.max(0.0);
    if (1.0 - s).abs() < 1e-9 { a } else { (1.0 - s.powf(a)) / (1.0 - s) }
}

/// How many puffs `e` puffs out on tick `n`. Its start is a random point between its puffs (so
/// sources don't puff in step), and the puffs are spread evenly by its rate after that.
fn births(e: &Emitter, n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let whole = |t: u64| (random(e.id, 0, 1) + e.rate * t as f64).floor();
    (whole(n) - whole(n - 1)).clamp(0.0, MAX_KEPT as f64) as u64
}

/// About how many puffs the emitters on keep in the air between them: their rate times the life of
/// their puffs, for each one with a look.
fn expected(emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) -> f64 {
    emitters
        .iter()
        .filter(|e| e.on)
        .filter_map(|e| {
            let look = looks.get(&*e.smoke)?;
            Some(e.rate.min(MAX_KEPT as f64) * look.duration as f64 * (1.0 - LIFE_SPREAD / 2.0))
        })
        .sum()
}

/// The share of each emitter's puffs kept, given the `expected` total. Puffs kept are those whose
/// `share` is below it, so the same puffs stay as the share falls. The kept puffs come to about
/// `0.95 * MAX_KEPT` at most: past that every plume thins alike. 1.0 when nothing is expected.
fn share_kept(total: f64) -> f64 {
    if total > 0.0 { (0.95 * MAX_KEPT as f64 / total).min(1.0) } else { 1.0 }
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

/// The puffs of every emitter, at the last tick they were simulated to.
#[derive(Default)]
pub struct Smoke {
    /// The wind, tiles per tick (east, south): what moves smoke `affected_by_wind` (see `set_wind`).
    wind: [f64; 2],
    /// Whether the bridge has sent the wind (see `follow_wind`).
    wind_known: bool,
    puffs: Vec<Puff>,
    /// The emitters given last time that have a look (on or off).
    seen: HashSet<u64>,
    tick: Option<u64>,
    /// The current emitters' ids, sorted. Kept here to reuse its memory each tick.
    ids: Vec<u64>,
}

impl Smoke {
    /// Simulates to `tick`. A tick more than `MAX_CATCH_UP` away from the last one, back or forward,
    /// clears the puffs first; a tick not past the last one does nothing. Past `MAX_KEPT` the puffs
    /// made are thinned alike (see `share_kept`).
    ///
    /// Each emitter that is on spawns the puffs of the ticks since the last one. One that was not
    /// given last time (new in view, or back after leaving the list) was already working when it came
    /// into view: it gets the puffs it would have in the air had it been working all along, so its
    /// plume is there at once. An emitter that drops out of the list and comes back counts as having
    /// worked all along, so one that had just started then gets a full plume (accepted: rare).
    /// An emitter that is off spawns nothing.
    ///
    /// `on` is the last state the bridge sent, so a machine that stopped while out of the bridge's
    /// area can show a plume for a moment.
    pub fn advance_to(&mut self, tick: u64, emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) {
        if self.tick.is_some_and(|last| tick.abs_diff(last) > MAX_CATCH_UP) {
            self.clear();
        }
        let last = self.tick;
        if last.is_some_and(|last| tick <= last) {
            return;
        }
        self.ids.clear();
        self.ids.extend(emitters.iter().map(|e| e.id));
        self.ids.sort_unstable();
        let expected_total = expected(emitters, looks);
        let keep = share_kept(expected_total);

        // Puffs that are gone, or cut by the share kept.
        self.puffs.retain(|p| p.share < keep && p.age(tick) < p.duration as u64);
        // Puffs of emitters out of view or gone make room for the emitters in view, once the draw is near
        // its cap. An engine coming back is filled in with the same puffs, so nothing is lost.
        let ids = &self.ids;
        // Puffs without an emitter (see `puff`) are not any emitter's, so they stay.
        let absent =
            self.puffs.iter().filter(|p| p.source != u64::MAX && ids.binary_search(&p.source).is_err()).count();
        if keep < 1.0 || absent as f64 + expected_total > 0.95 * MAX_PUFFS as f64 {
            self.puffs.retain(|p| p.source == u64::MAX || ids.binary_search(&p.source).is_ok());
        }

        // The emitters that came into view already working lose their old puffs in one pass.
        let mut joined: Vec<u64> = emitters
            .iter()
            .filter(|e| e.on && looks.contains_key(&*e.smoke) && !self.seen.contains(&e.id))
            .map(|e| e.id)
            .collect();
        if !joined.is_empty() {
            joined.sort_unstable();
            self.puffs.retain(|p| joined.binary_search(&p.source).is_err());
        }

        for e in emitters {
            let Some(look) = looks.get(&*e.smoke) else {
                continue;
            };
            if !e.on {
                continue;
            }
            let from = match last {
                Some(last) if self.seen.contains(&e.id) => last + 1,
                _ => tick.saturating_sub(look.duration as u64) + 1,
            };
            for n in from..=tick {
                self.spawn(n, e, look, keep, tick);
            }
        }

        self.seen.clear();
        self.seen.extend(emitters.iter().filter(|e| looks.contains_key(&*e.smoke)).map(|e| e.id));
        self.tick = Some(tick);
    }

    /// Adds the puffs `e` puffs out on tick `n` that are still in the air at `now`, keeping those whose
    /// share is below `keep`.
    fn spawn(&mut self, n: u64, e: &Emitter, look: &SmokeLook, keep: f64, now: u64) {
        let wind = self.wind;
        for k in 0..births(e, n) {
            if self.puffs.len() >= MAX_KEPT {
                break;
            }
            let base = k * 16;
            let r = |i: u64| random(e.id, n, base + i);
            let share = r(8);
            let show = r(9);
            let duration = ((look.duration as f64) * (1.0 - LIFE_SPREAD * r(7))).round().max(1.0) as u32;
            if share >= keep || now.saturating_sub(n) >= duration as u64 {
                continue;
            }
            let at = [e.at[0] + e.deviation[0] * (2.0 * r(0) - 1.0), e.at[1] + e.deviation[1] * (2.0 * r(1) - 1.0)];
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
                born: n,
                share,
                show,
                at,
                height: e.height,
                vz,
                vel: if look.affected_by_wind { drift } else { [0.0, 0.0] },
                slowdown: e.vertical_slowdown,
                duration,
                frame0: e.frame_deviation * r(3),
                fade_span: duration as f64,
                opacity: SMOKE_OPACITY,
                last_progress: f64::INFINITY,
            });
        }
    }

    /// Appends the puffs to draw to `out`, `frac` of the way from the previous tick to the current one.
    /// Past `0.95 * MAX_PUFFS` in the air every plume is thinned alike, so at most `MAX_PUFFS` are drawn.
    pub fn puffs(&self, frac: f64, looks: &HashMap<String, SmokeLook>, out: &mut Vec<DrawnPuff>) {
        let Some(tick) = self.tick else {
            return;
        };
        let shown = (0.95 * MAX_PUFFS as f64 / self.puffs.len() as f64).min(1.0);
        let start = out.len();
        for p in &self.puffs {
            if p.show >= shown || out.len() - start >= MAX_PUFFS {
                continue;
            }
            let Some(look) = looks.get(&*p.smoke) else {
                continue;
            };
            let duration = p.duration as f64;
            // frac 0 is the previous tick, 1 the current one: a puff is one tick younger at 0.
            let a = (p.age(tick) as f64 - 1.0 + frac).clamp(0.0, duration);
            let (ground, height) = p.place(a);
            let grown = if look.spread == 0 { 1.0 } else { (a / (look.spread as f64 * GROW_FRACTION)).min(1.0) };
            let scale = look.start_scale as f64 + (look.end_scale as f64 - look.start_scale as f64) * grown;
            let fade_in = if look.fade_in == 0 { 1.0 } else { (a / look.fade_in as f64).min(1.0) };
            let fade_away =
                if look.fade_away == 0 { 1.0 } else { ((p.fade_span - a) / look.fade_away as f64).min(1.0) };
            out.push(DrawnPuff {
                smoke: p.smoke.clone(),
                pos: [ground[0], ground[1] - height],
                scale,
                opacity: (fade_in * fade_away).clamp(0.0, 1.0) * p.opacity,
                progress: (a + p.frame0).min(p.last_progress),
            });
        }
    }

    /// Adds one puff of smoke `name` at `pos` (tiles), `height` tiles up, born at `tick` with no emitter. It
    /// drifts with the wind when its look says so, and is drawn and fades as the others are. `seed` gives its
    /// random numbers and `start_frame` the frame it starts at. Nothing for an unknown smoke, or once `MAX_KEPT`
    /// puffs are kept (its emitter-less puffs count towards that like the others).
    #[allow(clippy::too_many_arguments)]
    pub fn puff(
        &mut self,
        name: &Arc<str>,
        pos: [f64; 2],
        height: f64,
        start_frame: f64,
        tick: u64,
        seed: u64,
        looks: &HashMap<String, SmokeLook>,
    ) {
        let Some(look) = looks.get(&**name) else { return };
        if self.puffs.len() >= MAX_KEPT {
            return;
        }
        let r = |i: u64| random(seed, tick, i);
        // The animation's speed in frames a tick (1 for a picture that doesn't animate). The start frame is in
        // frames; progress counts ticks, so it is turned into ticks here.
        let speed = look.layers.first().and_then(|l| l.anim.as_ref()).map_or(1.0, |a| a.speed as f64);
        let speed = if speed > 0.0 { speed } else { 1.0 };
        // A start before the first frame (a rocket's trail starts at -2 with its random spread) is the first
        // frame: a negative one would wrap round to the end of the animation when it is drawn.
        let start = start_frame.max(0.0) / speed;
        let (duration, last_progress) = match look.length {
            // A puff of a smoke that plays once lives until its animation has played: from its start frame on.
            // Its life is not spread. Its progress stops short of the wrap back to the first frame.
            Some(length) => ((length - start).max(1.0).floor() as u32, length - 1e-9),
            None => {
                let life = ((look.duration as f64) * (1.0 - LIFE_SPREAD * r(7))).round().max(1.0) as u32;
                (life, f64::INFINITY)
            }
        };
        // Its drift: the wind's speed times a random factor (when the smoke is affected by wind), and a little
        // of its own on each axis, so that puffs of one plume fan out.
        let factor = PUFF_WIND_LOW + (PUFF_WIND_HIGH - PUFF_WIND_LOW) * r(10);
        let wind = if look.affected_by_wind { self.wind } else { [0.0; 2] };
        let vel =
            [wind[0] * factor + PUFF_DRIFT * (2.0 * r(11) - 1.0), wind[1] * factor + PUFF_DRIFT * (2.0 * r(12) - 1.0)];
        self.puffs.push(Puff {
            smoke: name.clone(),
            source: u64::MAX,
            born: tick,
            share: r(8),
            show: r(9),
            at: pos,
            height,
            vz: 0.0,
            vel,
            slowdown: 1.0,
            duration,
            frame0: start,
            fade_span: look.duration as f64,
            opacity: 1.0,
            last_progress,
        });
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

    /// Takes the bridge's wind (speed and orientation, as `set_wind`), or none while it hasn't come:
    /// still air. Puffs keep the drift of the tick they were puffed out on, so when the wind comes the
    /// ones made before it are forgotten, and `advance_to` fills every plume in again with the wind.
    pub fn follow_wind(&mut self, wind: Option<(f64, f64)>) {
        if wind.is_some() && !self.wind_known {
            self.clear();
        }
        self.wind_known = wind.is_some();
        let (speed, orientation) = wind.unwrap_or((0.0, 0.0));
        self.set_wind(speed, orientation);
    }

    /// Forgets every puff and every emitter seen. The next `advance_to` starts afresh.
    pub fn clear(&mut self) {
        self.puffs.clear();
        self.seen.clear();
        self.tick = None;
    }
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
            mirrored: false,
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
            length: None,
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

    /// The drawn puffs, sorted by position, so that two simulations can be compared.
    fn sorted_drawn(smoke: &Smoke, frac: f64) -> Vec<DrawnPuff> {
        let mut out = drawn(smoke, frac);
        out.sort_by(|a, b| a.pos[0].total_cmp(&b.pos[0]).then(a.pos[1].total_cmp(&b.pos[1])));
        out
    }

    /// How many puffs each source has in the air.
    fn per_source(smoke: &Smoke) -> HashMap<u64, usize> {
        let mut counts = HashMap::new();
        for p in &smoke.puffs {
            *counts.entry(p.source).or_insert(0) += 1;
        }
        counts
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
        let tick = smoke.tick.unwrap();
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for p in &smoke.puffs {
            let age = p.age(tick) as f64;
            let ground = p.place(age).0;
            // North is up (-y): the wind is (0, -0.02).
            let dx = ground[0] / age;
            let dy = ground[1] / age + 0.02;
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
        let tick = smoke.tick.unwrap();
        assert!(smoke.puffs.iter().all(|p| p.place(p.age(tick) as f64).0 == [0.0, 0.0]));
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
        smoke.advance_to(1000, &emitters, &looks());
        assert!(smoke.len() <= MAX_KEPT, "got {}", smoke.len());
        assert!(smoke.len() > MAX_KEPT / 2, "got {}", smoke.len());
        let shown = drawn(&smoke, 1.0).len();
        assert!(shown <= MAX_PUFFS, "drew {shown}");
        assert!(shown > MAX_PUFFS / 2, "drew {shown}");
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
    fn a_removed_emitter_is_forgotten() {
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[emitter(1, 30.0 / 106.0)], &looks());
        smoke.advance_to(1, &[emitter(1, 30.0 / 106.0)], &looks());
        assert!(smoke.seen.contains(&1));
        smoke.advance_to(2, &[], &looks());
        assert!(smoke.seen.is_empty());
    }

    #[test]
    fn a_big_jump_starts_afresh_with_a_full_plume() {
        let mut smoke = Smoke::default();
        let e = [emitter(1, 1.0)];
        smoke.advance_to(0, &e, &looks());
        smoke.advance_to(1000, &e, &looks());
        // One spawn a tick over the last 100 ticks. Each puff lives 70 to 100 ticks (its life varies),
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
        assert!(smoke.seen.is_empty());
        assert_eq!(smoke.tick, None);
        // The next call only sets the tick, as on a fresh Smoke (here the emitter is idle).
        let off = Emitter { on: false, ..emitter(1, 1.0) };
        smoke.advance_to(5, std::slice::from_ref(&off), &looks());
        assert_eq!(smoke.len(), 0);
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
    fn a_plume_filled_in_before_the_wind_came_is_filled_in_again_with_it() {
        let looks = looks();
        let e = [emitter(1, 1.0)];
        let drawn = |smoke: &Smoke| {
            let mut out = Vec::new();
            smoke.puffs(1.0, &looks, &mut out);
            out.iter().map(|p| p.pos).collect::<Vec<_>>()
        };
        let wind = Some((0.02, 0.25));
        let mut known = Smoke::default();
        known.follow_wind(wind);
        known.advance_to(1001, &e, &looks);

        let mut late = Smoke::default();
        late.follow_wind(None);
        late.advance_to(1000, &e, &looks);
        assert!(late.len() > 1, "a plume in still air");
        late.follow_wind(wind);
        late.advance_to(1001, &e, &looks);
        assert_eq!(drawn(&late), drawn(&known), "as if the wind had been known all along");

        // Later changes of the wind leave the puffs in the air alone.
        let before = late.len();
        late.follow_wind(Some((0.03, 0.5)));
        assert_eq!(late.len(), before);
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
        let tick = smoke.tick.unwrap();
        let heights: Vec<f64> = smoke.puffs.iter().map(|p| p.place(p.age(tick) as f64).1).collect();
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
    fn an_emitter_that_comes_back_has_a_full_plume() {
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &[emitter(1, 1.0)], &looks());
        smoke.advance_to(1001, &[], &looks());
        smoke.advance_to(1011, &[emitter(1, 1.0)], &looks());
        assert!((70..=100).contains(&smoke.len()), "got {}", smoke.len());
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

    #[test]
    fn risen_sums_the_slowing_rise() {
        assert!((risen(1.0, 5.0) - 5.0).abs() < 1e-9);
        assert!((risen(0.5, 3.0) - 1.75).abs() < 1e-9);
        assert!((risen(0.0, 3.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn births_spread_the_rate_over_the_ticks() {
        let e = emitter(9, 0.3125);
        let total: u64 = (1..=1000).map(|n| births(&e, n)).sum();
        assert!((312..=313).contains(&total), "got {total}");
    }

    #[test]
    fn share_kept_thins_only_past_the_cap() {
        let lk = looks();
        assert_eq!(share_kept(expected(&[emitter(1, 1.0)], &lk)), 1.0);
        assert_eq!(share_kept(expected(&[], &lk)), 1.0);
        let crowd: Vec<Emitter> = (1..=2000).map(|id| emitter(id, 1.0)).collect();
        let want = 0.95 * MAX_KEPT as f64 / (2000.0 * 100.0 * (1.0 - LIFE_SPREAD / 2.0));
        assert!((share_kept(expected(&crowd, &lk)) - want).abs() < 1e-9);
    }

    #[test]
    fn a_plume_does_not_depend_on_when_it_came_into_view() {
        let plume = |first: u64| {
            let mut smoke = Smoke::default();
            let mut e = emitter(5, 0.3125);
            e.deviation = [0.3, 0.2];
            e.vertical_speed_deviation = 0.05;
            e.frame_deviation = 20.0;
            let es = std::slice::from_ref(&e);
            smoke.advance_to(first, es, &looks());
            for t in first + 1..=1300 {
                smoke.advance_to(t, es, &looks());
            }
            sorted_drawn(&smoke, 0.5)
        };
        let a = plume(1000);
        assert!(!a.is_empty());
        assert_eq!(a, plume(1007));
    }

    #[test]
    fn a_one_tick_dropout_leaves_the_same_puffs() {
        let run = |dropout: bool| {
            let mut e = emitter(5, 0.3125);
            e.deviation = [0.3, 0.2];
            let mut smoke = Smoke::default();
            smoke.advance_to(1000, std::slice::from_ref(&e), &looks());
            for t in 1001..=1006 {
                let given: &[Emitter] = if dropout && t == 1005 { &[] } else { std::slice::from_ref(&e) };
                smoke.advance_to(t, given, &looks());
            }
            sorted_drawn(&smoke, 0.5)
        };
        let a = run(false);
        assert!(!a.is_empty());
        assert_eq!(a, run(true));
    }

    #[test]
    fn a_crowd_over_the_cap_still_gets_a_plume_each() {
        let crowd: Vec<Emitter> = (1..=2000).map(|id| emitter(id, 1.0)).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &crowd, &looks());
        let check = |smoke: &Smoke| {
            assert!(smoke.len() <= MAX_KEPT, "got {}", smoke.len());
            let counts = per_source(smoke);
            for id in 1..=2000 {
                let n = counts.get(&id).copied().unwrap_or(0);
                assert!(n >= 15, "emitter {id} has {n} puffs");
            }
        };
        check(&smoke);
        for t in 1001..=1200 {
            smoke.advance_to(t, &crowd, &looks());
        }
        check(&smoke);
    }

    #[test]
    fn emitters_leaving_make_room_for_the_new_ones() {
        let old: Vec<Emitter> = (1..=2000).map(|id| emitter(id, 1.0)).collect();
        let new: Vec<Emitter> = (2001..=4000).map(|id| emitter(id, 1.0)).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &old, &looks());
        smoke.advance_to(1001, &new, &looks());
        assert!(smoke.len() <= MAX_KEPT, "got {}", smoke.len());
        let counts = per_source(&smoke);
        for id in 2001..=4000 {
            let n = counts.get(&id).copied().unwrap_or(0);
            assert!(n >= 15, "emitter {id} has {n} puffs");
        }
    }

    #[test]
    fn ninety_new_plumes_are_kept_in_full() {
        // A pan from one set of engines to another: the new ones came into view already working.
        let mut e = emitter(0, 0.3125);
        e.vertical_speed_deviation = 0.02;
        let looks = HashMap::from([("s".to_string(), SmokeLook { duration: 600, ..look() })]);
        let set = |ids: std::ops::RangeInclusive<u64>| -> Vec<Emitter> {
            ids.map(|id| Emitter { id, ..e.clone() }).collect()
        };
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &set(1..=90), &looks);
        smoke.advance_to(1001, &set(91..=180), &looks);
        let counts = per_source(&smoke);
        for id in 91..=180 {
            let n = counts.get(&id).copied().unwrap_or(0);
            assert!(n >= 100, "emitter {id} has {n} puffs");
        }
    }

    #[test]
    fn a_draw_over_the_cap_shows_a_plume_for_nearly_every_emitter() {
        // Each emitter has its own x, so the draw shows which emitters have a puff in it.
        let crowd: Vec<Emitter> = (1..=1600).map(|id| Emitter { at: [id as f64, 0.0], ..emitter(id, 1.0) }).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &crowd, &looks());
        let out = drawn(&smoke, 1.0);
        assert!(out.len() <= MAX_PUFFS, "drew {}", out.len());
        let shown: HashSet<i64> = out.iter().map(|p| p.pos[0].round() as i64).collect();
        assert!(shown.len() * 100 >= 1600 * 95, "{} of 1600 have a puff drawn", shown.len());
    }

    #[test]
    fn crowding_passes_keep_the_same_puffs_for_the_first_engines() {
        // 150 emitters at 1000 to 1010; in one run 150 more are in the list at 1005 only.
        let kept = |visitors: bool| {
            let first: Vec<Emitter> = (1..=150).map(|id| emitter(id, 0.3125)).collect();
            let visiting: Vec<Emitter> =
                (151..=300).map(|id| Emitter { at: [1000.0, 0.0], ..emitter(id, 0.3125) }).collect();
            let looks = HashMap::from([("s".to_string(), SmokeLook { duration: 600, ..look() })]);
            let mut smoke = Smoke::default();
            smoke.advance_to(1000, &first, &looks);
            for t in 1001..=1010 {
                let mut now = first.clone();
                if visitors && t == 1005 {
                    now.extend(visiting.iter().cloned());
                }
                smoke.advance_to(t, &now, &looks);
            }
            let mut out: Vec<(u64, u64)> =
                smoke.puffs.iter().filter(|p| p.source <= 150).map(|p| (p.source, p.born)).collect();
            out.sort_unstable();
            out
        };
        let alone = kept(false);
        assert!(!alone.is_empty());
        assert_eq!(alone, kept(true));
    }

    /// An engine of rate 0.3125 with a 600-tick life, at x = `id` (so the draw counts per engine by x).
    fn engine(id: u64) -> Emitter {
        Emitter { at: [id as f64, 0.0], ..emitter(id, 0.3125) }
    }

    fn long_looks() -> HashMap<String, SmokeLook> {
        HashMap::from([("s".to_string(), SmokeLook { duration: 600, ..look() })])
    }

    /// The puffs drawn at `smoke`'s tick, by the x they are drawn at (each engine has its own x).
    fn drawn_per_x(smoke: &Smoke, looks: &HashMap<String, SmokeLook>) -> HashMap<i64, usize> {
        let mut out = Vec::new();
        smoke.puffs(1.0, looks, &mut out);
        let mut counts = HashMap::new();
        for p in &out {
            *counts.entry(p.pos[0].round() as i64).or_insert(0) += 1;
        }
        counts
    }

    /// The (source, born) of the puffs in the air, and of those the draw rule passes (as `puffs` decides).
    struct Shares {
        kept: HashSet<(u64, u64)>,
        pass: HashSet<(u64, u64)>,
    }

    fn shares(smoke: &Smoke) -> Shares {
        let shown = (0.95 * MAX_PUFFS as f64 / smoke.puffs.len() as f64).min(1.0);
        let mut kept = HashSet::new();
        let mut pass = HashSet::new();
        for p in &smoke.puffs {
            kept.insert((p.source, p.born));
            if p.show < shown {
                pass.insert((p.source, p.born));
            }
        }
        Shares { kept, pass }
    }

    #[test]
    fn new_engines_out_of_view_do_not_thin_the_ones_on_screen() {
        // A pan: 90 engines are replaced by 90 others, which come into view already working.
        let looks = long_looks();
        let old: Vec<Emitter> = (1..=90).map(engine).collect();
        let new: Vec<Emitter> = (91..=180).map(engine).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &old, &looks);
        smoke.advance_to(1001, &new, &looks);
        let counts = drawn_per_x(&smoke, &looks);
        for id in 91..=180i64 {
            let n = counts.get(&id).copied().unwrap_or(0);
            assert!(n >= 140, "engine {id} has {n} drawn");
        }
    }

    #[test]
    fn visitors_do_not_thin_the_engines_that_stay() {
        // 40 visitors are in the list at tick 1005 only; the 80 that stay are drawn in full at 1010.
        let looks = long_looks();
        let stay: Vec<Emitter> = (1..=80).map(engine).collect();
        let visitors: Vec<Emitter> = (81..=120).map(engine).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &stay, &looks);
        for t in 1001..=1010 {
            let mut now = stay.clone();
            if t == 1005 {
                now.extend(visitors.iter().cloned());
            }
            smoke.advance_to(t, &now, &looks);
        }
        let counts = drawn_per_x(&smoke, &looks);
        for id in 1..=80i64 {
            let n = counts.get(&id).copied().unwrap_or(0);
            assert!(n >= 140, "engine {id} has {n} drawn");
        }
    }

    #[test]
    fn the_draw_rule_changes_few_puffs_a_tick_over_a_crowd() {
        // 103 engines every tick: the puffs older than a tick that are kept on both ticks change draw rule rarely.
        let looks = long_looks();
        let crowd: Vec<Emitter> = (1..=103).map(engine).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &crowd, &looks);
        let mut before = shares(&smoke);
        for t in 1001..=1200 {
            smoke.advance_to(t, &crowd, &looks);
            let now = shares(&smoke);
            let changed = now
                .kept
                .iter()
                .filter(|&&(_, born)| born + 1 < t)
                .filter(|key| before.kept.contains(key) && before.pass.contains(*key) != now.pass.contains(*key))
                .count();
            assert!(changed <= 60, "tick {t}: {changed} puffs changed");
            before = now;
        }
    }

    #[test]
    fn engines_that_stay_keep_their_draw_when_a_bigger_crowd_leaves() {
        // 2000 engines, then the first 400 alone: each of the 400 is drawn at least 10 times.
        let looks = long_looks();
        let all: Vec<Emitter> = (1..=2000).map(engine).collect();
        let first: Vec<Emitter> = (1..=400).map(engine).collect();
        let mut smoke = Smoke::default();
        smoke.advance_to(1000, &all, &looks);
        smoke.advance_to(1001, &first, &looks);
        let counts = drawn_per_x(&smoke, &looks);
        for id in 1..=400i64 {
            let n = counts.get(&id).copied().unwrap_or(0);
            assert!(n >= 10, "engine {id} has {n} drawn");
        }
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
                mirrored: false,
            }],
            duration,
            fade_in: 0,
            fade_away: 0,
            spread: 100,
            start_scale: 0.2,
            end_scale: 1.0,
            colour: [1.0; 4],
            cyclic: false,
            length: None,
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
            spawns += smoke.puffs.iter().filter(|p| p.born == t).count();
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

    /// A puff born at tick `born`, rising at `vz` and slowing by `slowdown` each tick, with no drift.
    fn rising(vz: f64, slowdown: f64, born: u64) -> Puff {
        Puff {
            smoke: Arc::from("s"),
            source: 1,
            born,
            share: 0.0,
            show: 0.0,
            at: [0.0; 2],
            height: 0.0,
            vz,
            vel: [0.0; 2],
            slowdown,
            duration: 600,
            frame0: 0.0,
            fade_span: 600.0,
            opacity: SMOKE_OPACITY,
            last_progress: f64::INFINITY,
        }
    }

    #[test]
    fn a_furnace_puffs_are_about_three_quarters_of_a_tile_apart_at_their_base() {
        // Puffs 12 ticks apart: the older is 24 ticks old, the younger 12. The game's column shows
        // about 0.73 tile: 0.5 of rise (0.08 a tick slowing by 0.965) and 0.24 of wind (0.02 a tick).
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let mut smoke = Smoke::default();
        smoke.set_wind(0.02, 0.0);
        let mut old = rising(0.08, 0.965, 0);
        old.vel = [0.0, -0.02];
        smoke.puffs.push(old);
        let mut young = rising(0.08, 0.965, 12);
        young.vel = [0.0, -0.02];
        smoke.puffs.push(young);
        smoke.tick = Some(24);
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
        smoke.puffs.push(rising(0.08, 0.965, 0));
        smoke.tick = Some(300);
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        let up = -out[0].pos[1];
        // 0.08 / (1 - 0.965) = 2.29 tiles.
        assert!((2.1..=2.4).contains(&up), "height {up} tiles");
    }

    #[test]
    fn a_puff_without_an_emitter_is_drawn_where_it_is_made() {
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        smoke.advance_to(10, &[], &looks);
        smoke.puff(&name, [3.0, 4.0], 1.5, 0.0, 10, 7, &looks);
        assert_eq!(smoke.len(), 1);
        let mut out = Vec::new();
        smoke.puffs(0.0, &looks, &mut out);
        assert_eq!(out.len(), 1);
        // At its height: the picture is drawn `height` tiles above the ground spot.
        assert!((out[0].pos[0] - 3.0).abs() < 1e-9 && (out[0].pos[1] - (4.0 - 1.5)).abs() < 1e-9, "{:?}", out[0].pos);
        // An unknown smoke makes nothing.
        smoke.puff(&Arc::from("unknown"), [0.0; 2], 0.0, 0.0, 10, 7, &looks);
        assert_eq!(smoke.len(), 1);
    }

    #[test]
    fn emitterless_puffs_survive_the_thinning_of_the_emitters_puffs() {
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        // Past the point where the emitters' puffs are thinned, the puffs without an emitter are not
        // taken for absent emitters' and stay.
        let count = (0.95 * MAX_PUFFS as f64) as usize + 10;
        for k in 0..count {
            smoke.puff(&name, [0.0; 2], 0.0, 0.0, 10, k as u64, &looks);
        }
        smoke.advance_to(11, &[], &looks);
        assert_eq!(smoke.len(), count);
    }

    #[test]
    fn no_emitterless_puff_is_made_past_the_cap() {
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        for k in 0..MAX_KEPT {
            smoke.puff(&name, [0.0; 2], 0.0, 0.0, 10, k as u64, &looks);
        }
        assert_eq!(smoke.len(), MAX_KEPT);
        smoke.puff(&name, [0.0; 2], 0.0, 0.0, 10, 0, &looks);
        assert_eq!(smoke.len(), MAX_KEPT, "the cap holds");
    }

    #[test]
    fn a_puff_started_before_the_first_frame_starts_at_the_first_frame() {
        let look = look(60);
        let looks = HashMap::from([("s".to_string(), look)]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        smoke.advance_to(10, &[], &looks);
        smoke.puff(&name, [0.0; 2], 0.0, -5.0, 10, 3, &looks);
        smoke.advance_to(11, &[], &looks);
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        assert_eq!(out.len(), 1);
        // One tick old, so one tick into the animation: near the first frame, not the animation's end.
        assert!(out[0].progress >= 0.0 && out[0].progress < 2.0, "progress {}", out[0].progress);
    }

    #[test]
    fn a_puff_of_a_smoke_that_plays_once_lives_for_the_rest_of_its_animation() {
        let mut look = look(600);
        // 100 ticks to play once: a puff that starts at frame 20 (one frame a tick) lives 80 ticks.
        look.length = Some(100.0);
        let looks = HashMap::from([("s".to_string(), look)]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        smoke.advance_to(10, &[], &looks);
        smoke.puff(&name, [0.0; 2], 0.0, 20.0, 10, 3, &looks);
        smoke.advance_to(89, &[], &looks);
        assert_eq!(smoke.len(), 1, "still playing at 79 ticks");
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        assert!(out[0].progress < 100.0, "progress {} short of the wrap", out[0].progress);
        assert!(out[0].progress > 20.0, "progress {} past its start frame", out[0].progress);
        smoke.advance_to(90, &[], &looks);
        assert_eq!(smoke.len(), 0, "expired once the animation has played");
    }

    #[test]
    fn a_puff_fades_over_its_smokes_full_duration_not_its_life() {
        let mut look = look(100);
        look.length = Some(80.0);
        look.fade_away = 40;
        let looks = HashMap::from([("s".to_string(), look)]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[], &looks);
        smoke.puff(&name, [0.0; 2], 0.0, 0.0, 0, 5, &looks);
        smoke.advance_to(70, &[], &looks);
        let mut out = Vec::new();
        smoke.puffs(1.0, &looks, &mut out);
        // (100 - 70) / 40 over the full duration; over its 80-tick life it would be (80 - 70) / 40.
        assert!((out[0].opacity - 0.75).abs() < 1e-9, "opacity {}", out[0].opacity);
    }

    #[test]
    fn a_puff_without_an_emitter_is_drawn_without_the_emitters_opacity() {
        let looks = HashMap::from([("s".to_string(), look(600))]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        smoke.advance_to(0, &[], &looks);
        smoke.puff(&name, [0.0; 2], 0.0, 0.0, 0, 9, &looks);
        smoke.advance_to(1, &[], &looks);
        let mut out = Vec::new();
        smoke.puffs(0.0, &looks, &mut out);
        assert!((out[0].opacity - 1.0).abs() < 1e-9, "opacity {}", out[0].opacity);
    }

    #[test]
    fn a_puffs_drift_is_the_wind_times_a_factor_and_a_little_more() {
        let mut look = look(600);
        look.affected_by_wind = true;
        let looks = HashMap::from([("s".to_string(), look)]);
        let name: Arc<str> = Arc::from("s");
        let mut smoke = Smoke::default();
        // Blowing east (a quarter turn): the wind is along x.
        smoke.set_wind(0.1, 0.25);
        let wind = smoke.wind;
        assert!(wind[0].abs() > 0.0, "the wind blows");
        let mut factors = Vec::new();
        for seed in 0..50 {
            smoke.puff(&name, [0.0; 2], 0.0, 0.0, 0, seed, &looks);
            let vel = smoke.puffs.last().expect("a puff").vel;
            // The wind times a factor from 0.55 to 1.1, and up to PUFF_DRIFT an axis more.
            let factor = vel[0] / wind[0];
            let slack = PUFF_DRIFT / wind[0].abs();
            assert!(factor >= PUFF_WIND_LOW - slack && factor <= PUFF_WIND_HIGH + slack, "factor {factor}");
            assert!(vel[1].abs() <= PUFF_DRIFT + 1e-12, "drift across the wind {}", vel[1]);
            factors.push(factor);
        }
        let (lo, hi) = factors.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &f| (lo.min(f), hi.max(f)));
        assert!(hi - lo > 0.1, "the factors vary: {lo}..{hi}");
    }
}
