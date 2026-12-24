//! Shooting's effects: the explosions of a shot's flash and hit, projectiles in flight with their trails and
//! the explosions where they end, and the shell casings a gun throws. Pure logic: `Game` hands over the
//! messages (`shot`, `flying`) and the clock (`advance_to`), and the scene draws what `drawn` gives.
//! Randomness is seeded by unit or id, tick and index, so the same input gives the same effects.
//!
//! Explosions the game reports are played too, unless the client played one like them just before (see
//! `Effects::flying`): then the client's own is the one shown.

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

use unleashed_assets::{EffectSpawn, GraphicsDb, ParticleSpawn, ShellSpawn};
use unleashed_protocol::{Flying, Shot};
use unleashed_world::motion::{Sample, Track};

use crate::movers::aim_orientation;
use crate::particles::{Particles, SpawnAt, particle_seed};
use crate::smoke::{Smoke, random};

/// Most explosions playing at once: a new one past this takes the place of the oldest.
pub const MAX_EXPLOSIONS: usize = 512;
/// Ticks the projectiles are drawn behind the clock while the movers glide (see `Game::scene`): a message's
/// position is drawn that many ticks after it arrives.
pub const PROJECTILE_LAG: u32 = 2;
/// Ticks after its message that a projectile's end plays, while it is live (its drawn place reaches it then).
const END_DELAY: u64 = PROJECTILE_LAG as u64;
/// A reported explosion is left out when the client played one of its name this close (tiles) this
/// recently (ticks). A shot's flash and hit allow `SAME_TICKS`; a projectile's end allows `END_SLACK`
/// around the projectile's last travel.
const SAME_TILES: f64 = 1.5;
const SAME_TICKS: u64 = 20;
const END_SLACK: u64 = 2;
/// A flight whose newest position is this many ticks older than the clock has gone: it has no effects.
const STALE_FLIGHT: u64 = 10;
/// Most ticks of trail one `advance_to` makes up (further back is skipped).
const MAX_TRAIL_CATCH_UP: u64 = 120;
/// The y of a muzzle, shell and round's start is scaled by this (the game's measured 0.7071).
const SQUASH: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// An explosion's own smoke puffs start this far (tiles, each way per axis, at random) from its place.
const SMOKE_SPREAD: f64 = 0.2;

/// An explosion playing: which variation, where, and when it started (game ticks).
#[derive(Clone, Debug, PartialEq)]
struct Playing {
    name: Arc<str>,
    variation: usize,
    pos: [f64; 2],
    height: f64,
    turns: f64,
    scale: f64,
    start: f64,
    length: f64,
}

/// An explosion to draw this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnExplosion {
    /// The explosion's prototype name.
    pub name: Arc<str>,
    /// Which of its variations to draw.
    pub variation: usize,
    /// Ground position (tiles); drawn `height` tiles up.
    pub pos: [f64; 2],
    pub height: f64,
    /// Turns (0 north, clockwise) for an explosion that rotates; 0 otherwise.
    pub turns: f64,
    pub scale: f64,
    /// Ticks since it started. Negative before it starts: then it shows its first frame.
    pub age: f64,
}

/// A projectile to draw this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnProjectile {
    /// The projectile's prototype name.
    pub name: Arc<str>,
    /// Ground position (tiles).
    pub pos: [f64; 2],
    /// Turns (0 north, clockwise) along its movement; 0 for one that doesn't rotate.
    pub turns: f64,
    /// Its animation time (ticks).
    pub ticks: f64,
}

/// A projectile in flight: its id, prototype name, positions over time, and how far its trail is made.
struct Flight {
    id: u64,
    name: Arc<str>,
    track: Track,
    /// Positions received. One alone isn't drawn while live: its direction isn't known yet.
    samples: u32,
    /// The tick the trail has been made up to.
    trail_at: u64,
    /// The tick of its newest position.
    newest: u64,
    /// Its newest position, tiles.
    pos: [f64; 2],
    /// How far it moved between its last two positions, tiles. Its end can be that far from where the game
    /// reports it, the reports coming every other tick.
    step: f64,
}

/// What a pending start is: the end effects a projectile leaves for the client to play (its
/// `only_when_visible` spawns), or a reported explosion.
enum Due {
    Ends(Vec<EffectSpawn>),
    Report(Arc<str>),
}

/// Effects that start at `due` (a tick), at `at`.
struct Pending {
    due: u64,
    at: [f64; 2],
    turns: f64,
    seed: u64,
    what: Due,
}

/// An explosion the client played, remembered so that the game's report of it isn't played again. It
/// matches a report within `SAME_TILES` plus `reach` tiles of `pos`, and within `slack` ticks of `tick`.
/// `reach` is 0 for a shot's own, and a projectile's step for its end's.
#[derive(Clone, Debug)]
struct Played {
    name: Arc<str>,
    pos: [f64; 2],
    tick: u64,
    slack: u64,
    reach: f64,
}

/// Where a burst of explosions starts: the place, the turns (for rotating explosions), when they start,
/// and the seed of their random picks.
#[derive(Clone, Copy)]
struct Burst {
    at: [f64; 2],
    turns: f64,
    start: f64,
    tick: u64,
    seed: u64,
    /// Whether the client's own plays of these are remembered (see `Played`).
    remember: bool,
}

/// The effects of shooting that are playing: explosions, projectiles in flight and what they leave.
#[derive(Default)]
pub struct Effects {
    explosions: Vec<Playing>,
    /// By projectile id (ordered, so that the same input draws the same way).
    flights: BTreeMap<u64, Flight>,
    /// Starts that are not due yet, in the order they were made.
    pending: Vec<Pending>,
    played: Vec<Played>,
    /// Whether the last `flying` was live (projectiles are drawn only while live with two positions).
    live: bool,
}

impl Effects {
    /// Plays a round a character fired. `from`: where the character is (None: unknown, so only the target's
    /// effects play). `tick`: when the effects start (the game tick, or the clock while live).
    pub fn shot(
        &mut self,
        shot: &Shot,
        from: Option<[f64; 2]>,
        tick: f64,
        db: &GraphicsDb,
        particles: &mut Particles,
        smoke: &mut Smoke,
    ) {
        let tick_u = tick.max(0.0) as u64;
        let seed = particle_seed(shot.unit, tick_u, 0);
        let target = [shot.x as f64 / 256.0, shot.y as f64 / 256.0];
        let aim = from.and_then(|f| aim_orientation(f, target));
        let gun = db.guns.get(&shot.gun);
        let ammo = db.ammo.get(&shot.ammo);
        if let (Some(f), Some(a), Some(g)) = (from, aim, gun) {
            let (sin, cos) = (a * TAU).sin_cos();
            // The round starts `distance` along the aim, from the gun's centre.
            let muzzle = [
                f[0] + g.centre[0] as f64 + g.distance as f64 * sin,
                f[1] + g.centre[1] as f64 - g.distance as f64 * cos * SQUASH,
            ];
            if let Some(ammo) = ammo {
                let burst = Burst { at: muzzle, turns: a, start: tick, tick: tick_u, seed, remember: true };
                self.play(&ammo.source, burst, db, smoke);
            }
            if let Some(shell) = &g.shell {
                throw_shell(shell, f, a, tick_u, seed, db, particles);
            }
        }
        if let Some(ammo) = ammo {
            let seed = particle_seed(shot.unit, tick_u, 1);
            let burst =
                Burst { at: target, turns: aim.unwrap_or(0.0), start: tick, tick: tick_u, seed, remember: true };
            self.play(&ammo.target, burst, db, smoke);
        }
    }

    /// The projectiles and explosions the bridge sent (`pj`), at `tick`. `live`: the view shows the game now.
    ///
    /// Every projectile it lists is fed its place (streams are not, and projectiles that are in neither its
    /// `projectiles` nor its `ended` lose their effects). A projectile that ended plays its end's spawns that
    /// are `only_when_visible` (`END_DELAY` ticks after the message while live, else at once); the others are
    /// the game's, and come as reports. A report plays unless the client played one of that name within
    /// `SAME_TILES` of it and the slack of that play (`SAME_TICKS` for a shot, `END_SLACK` for an end).
    pub fn flying(&mut self, f: &Flying, tick: u64, live: bool, db: &GraphicsDb) {
        self.live = live;
        let mut listed = Vec::new();
        for rec in &f.projectiles {
            if !db.projectiles.contains_key(&*rec.name) {
                continue;
            }
            let flight = self.flights.entry(rec.id).or_insert_with(|| Flight {
                id: rec.id,
                name: Arc::from(rec.name.as_str()),
                track: Track::default(),
                samples: 0,
                trail_at: tick,
                newest: tick,
                pos: [0.0; 2],
                step: 0.0,
            });
            let pos = [rec.x as f64 / 256.0, rec.y as f64 / 256.0];
            if flight.samples > 0 {
                flight.step = (pos[0] - flight.pos[0]).hypot(pos[1] - flight.pos[1]);
            }
            flight.pos = pos;
            flight.track.push(Sample { tick, pos, orientation: None });
            flight.samples += 1;
            flight.newest = tick;
            listed.push(rec.id);
        }
        // Ended ones first: their end effects are remembered before the reports of the same message are looked at.
        for &(id, x, y) in &f.ended {
            let Some(flight) = self.flights.remove(&id) else { continue };
            let at = [x as f64 / 256.0, y as f64 / 256.0];
            let turns = flight.track.at(tick as f64).map_or(0.0, |p| p.orientation);
            let due = if live { tick + END_DELAY } else { tick };
            // Only the spawns that are for when the player sees them are played here. The game makes the
            // others itself and reports them, so they are not played twice.
            let visible: Vec<EffectSpawn> = match db.projectiles.get(&*flight.name) {
                Some(look) => look.end.iter().filter(|s| s.only_when_visible).cloned().collect(),
                None => Vec::new(),
            };
            for spawn in &visible {
                self.played.push(Played {
                    name: spawn.explosion.clone(),
                    pos: at,
                    tick: flight.newest,
                    slack: END_SLACK,
                    reach: flight.step,
                });
            }
            self.pending.push(Pending { due, at, turns, seed: particle_seed(id, due, 0), what: Due::Ends(visible) });
        }
        self.flights.retain(|id, _| listed.contains(id));
        for (name, x, y) in &f.explosions {
            if !db.explosions.contains_key(name.as_str()) {
                continue;
            }
            let at = [*x as f64 / 256.0, *y as f64 / 256.0];
            if self.take_played(name, at, tick) {
                continue;
            }
            let seed = particle_seed(*x as u64, tick, *y as u64);
            let what = Due::Report(Arc::from(name.as_str()));
            self.pending.push(Pending { due: tick, at, turns: 0.0, seed, what });
        }
    }

    /// Plays what is due by `tick` (the animation clock, whole ticks), moves the trails on, and ends the
    /// explosions that are over. `projectile_tick`: the whole tick the projectiles are drawn at, so the trails
    /// are never laid ahead of them. The smoke of the explosions and trails goes to `smoke`.
    ///
    /// Flights whose newest position is `STALE_FLIGHT` ticks older than `received` (the latest game tick the
    /// client has) go without effects. `received` is not the clock: the clock runs ahead of the game when it is
    /// slow or paused, and a live flight must not go for that.
    pub fn advance_to(&mut self, tick: u64, projectile_tick: u64, received: u64, db: &GraphicsDb, smoke: &mut Smoke) {
        self.flights.retain(|_, f| f.newest + STALE_FLIGHT >= received);
        let trail_to = tick.min(projectile_tick);
        for flight in self.flights.values_mut() {
            let Some(look) = db.projectiles.get(&*flight.name) else { continue };
            let from = flight.trail_at.max(trail_to.saturating_sub(MAX_TRAIL_CATCH_UP));
            for n in from + 1..=trail_to {
                let Some(pose) = flight.track.at(n as f64) else { continue };
                for (i, trail) in look.smoke.iter().enumerate() {
                    // Puffs a tick at `frequency`: the whole ones between this tick and the last.
                    let f = trail.frequency as f64;
                    let r = random(flight.id, i as u64, 0);
                    let count = ((f * n as f64 + r).floor() - (f * (n - 1) as f64 + r).floor()).max(0.0) as u64;
                    for k in 0..count {
                        let seed = particle_seed(flight.id, n, i as u64 * 16 + k);
                        let jitter = |j: u64, d: f32| (2.0 * random(seed, j, 1) - 1.0) * d as f64;
                        let local = [
                            trail.position[0] as f64 + jitter(0, trail.deviation[0]),
                            trail.position[1] as f64 + jitter(1, trail.deviation[1]),
                        ];
                        let turned = crate::particles::turned(local, pose.orientation);
                        let place = [pose.pos[0] + turned[0], pose.pos[1] + turned[1]];
                        let frame = trail.starting_frame as f64 + jitter(2, trail.starting_frame_deviation);
                        smoke.puff(&trail.name, place, look.height as f64, frame, n, seed, &db.smokes);
                    }
                }
            }
            flight.trail_at = flight.trail_at.max(trail_to);
        }
        let pending = std::mem::take(&mut self.pending);
        let (due, later): (Vec<Pending>, Vec<Pending>) = pending.into_iter().partition(|p| p.due <= tick);
        self.pending = later;
        for p in due {
            // Live, a start that comes due late begins now, not in the past (where it would be over at once).
            // Offscreen, it starts at its own tick, whatever frame takes it.
            let start = if self.live { tick.max(p.due) } else { p.due } as f64;
            let burst = Burst { at: p.at, turns: p.turns, start, tick: p.due, seed: p.seed, remember: false };
            match p.what {
                Due::Ends(spawns) => self.play(&spawns, burst, db, smoke),
                Due::Report(name) => {
                    let spawn = EffectSpawn {
                        explosion: name,
                        offsets: vec![],
                        deviation: [[0.0; 2]; 2],
                        only_when_visible: false,
                    };
                    self.play(std::slice::from_ref(&spawn), burst, db, smoke);
                }
            }
        }
        self.explosions.retain(|e| e.start + e.length > tick as f64);
        self.played.retain(|p| p.tick + p.slack >= tick);
    }

    /// What to draw: the explosions playing at `ticks` (their animation clock), and the projectiles in flight
    /// at `projectile_time`. Appended to the two lists.
    pub fn drawn(
        &self,
        ticks: f64,
        projectile_time: f64,
        db: &GraphicsDb,
        explosions: &mut Vec<DrawnExplosion>,
        projectiles: &mut Vec<DrawnProjectile>,
    ) {
        for e in &self.explosions {
            let age = ticks - e.start;
            if age >= e.length {
                continue;
            }
            explosions.push(DrawnExplosion {
                name: e.name.clone(),
                variation: e.variation,
                pos: e.pos,
                height: e.height,
                turns: e.turns,
                scale: e.scale,
                age,
            });
        }
        for flight in self.flights.values() {
            if self.live && flight.samples < 2 {
                continue;
            }
            let Some(look) = db.projectiles.get(&*flight.name) else { continue };
            let Some(pose) = flight.track.at(projectile_time) else { continue };
            let turns = if look.rotatable { pose.orientation } else { 0.0 };
            projectiles.push(DrawnProjectile {
                name: flight.name.clone(),
                pos: pose.pos,
                turns,
                ticks: projectile_time,
            });
        }
    }

    /// Forgets everything playing (a new session or surface).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How many explosions are playing.
    #[cfg(test)]
    fn explosion_count(&self) -> usize {
        self.explosions.len()
    }

    /// Starts the explosions of `spawns` at `burst`: each spawn's explosion (with a variation, a place and a
    /// scale picked at random from the burst's seed and the spawn's index), and its smoke.
    fn play(&mut self, spawns: &[EffectSpawn], burst: Burst, db: &GraphicsDb, smoke: &mut Smoke) {
        for (i, spawn) in spawns.iter().enumerate() {
            let Some(look) = db.explosions.get(&*spawn.explosion) else { continue };
            let n = look.variations.len();
            if n == 0 {
                continue;
            }
            let r = |k: u64| random(burst.seed, i as u64, k);
            let pick = |k: u64, len: usize| ((r(k) * len as f64) as usize).min(len - 1);
            let offset = match spawn.offsets.len() {
                0 => [0.0; 2],
                len => {
                    let o = spawn.offsets[pick(0, len)];
                    [o[0] as f64, o[1] as f64]
                }
            };
            let [[left, top], [right, bottom]] = spawn.deviation;
            let pos = [
                burst.at[0] + offset[0] + left as f64 + r(1) * (right - left) as f64,
                burst.at[1] + offset[1] + top as f64 + r(2) * (bottom - top) as f64,
            ];
            let variation = pick(3, n);
            let scale = look.scale as f64 + look.scale_deviation as f64 * (2.0 * r(4) - 1.0);
            let height = look.height as f64;
            if burst.remember {
                self.played.push(Played {
                    name: spawn.explosion.clone(),
                    pos,
                    tick: burst.tick,
                    slack: SAME_TICKS,
                    reach: 0.0,
                });
            }
            if let Some(name) = &look.smoke {
                // The puffs start half way through their smoke's animation (its frames, by the frame count).
                let start = db
                    .smokes
                    .get(&**name)
                    .and_then(|s| s.layers.first())
                    .and_then(|l| l.anim.as_ref())
                    .map_or(0.0, |a| a.frames.len() as f64 / 2.0);
                for k in 0..look.smoke_count as u64 {
                    let seed = particle_seed(burst.seed, i as u64, k);
                    let spread = |j: u64| SMOKE_SPREAD * (2.0 * random(seed, 5, j) - 1.0);
                    let at = [pos[0] + spread(0), pos[1] + spread(1)];
                    smoke.puff(name, at, height, start, burst.tick, seed, &db.smokes);
                }
            }
            if self.explosions.len() >= MAX_EXPLOSIONS {
                self.explosions.remove(0);
            }
            self.explosions.push(Playing {
                name: spawn.explosion.clone(),
                variation,
                pos,
                height,
                turns: if look.rotate { burst.turns } else { 0.0 },
                scale,
                start: burst.start,
                length: look.length(variation),
            });
        }
    }

    /// Takes the client's remembered play that the report of `name` at `pos` (tiles) and `tick` is of: true when
    /// there was one (it is used up), false when the report is new.
    fn take_played(&mut self, name: &str, pos: [f64; 2], tick: u64) -> bool {
        let found = self.played.iter().position(|p| {
            &*p.name == name
                && (p.pos[0] - pos[0]).hypot(p.pos[1] - pos[1]) <= SAME_TILES + p.reach
                && p.tick.abs_diff(tick) <= p.slack
        });
        match found {
            Some(i) => {
                self.played.remove(i);
                true
            }
            None => false,
        }
    }
}

/// Throws a gun's shell casing: it starts from the character (`from`) with the shell's centre and creation
/// distance along the aim, and flies at the aim plus its direction, at its speed (both varied at random).
fn throw_shell(
    shell: &ShellSpawn,
    from: [f64; 2],
    aim: f64,
    tick: u64,
    seed: u64,
    db: &GraphicsDb,
    particles: &mut Particles,
) {
    let (sin, cos) = (aim * TAU).sin_cos();
    let distance = shell.creation_distance as f64;
    let origin =
        [from[0] + shell.center[0] as f64 + distance * sin, from[1] + shell.center[1] as f64 - distance * cos * SQUASH];
    let r = |k: u64| random(seed, 1, k);
    let direction = aim + shell.direction as f64 + shell.direction_deviation as f64 * (2.0 * r(0) - 1.0);
    let speed = shell.speed as f64 + shell.speed_deviation as f64 * (2.0 * r(1) - 1.0);
    let (sin_d, cos_d) = (direction * TAU).sin_cos();
    particles.advance_to(tick, &db.particles);
    let spawn = shell_spawn(shell);
    let at = SpawnAt {
        spawn: &spawn,
        origin,
        orientation: 0.0,
        velocity: [speed * sin_d, -speed * cos_d],
        tile_tints: None,
        fixed: None,
        seed,
    };
    particles.spawn(at, &db.particles);
}

/// The particle effect of a shell casing: one particle, its start and speed from the shell.
fn shell_spawn(shell: &ShellSpawn) -> ParticleSpawn {
    ParticleSpawn {
        particle: shell.name.clone(),
        repeat_count: 1,
        repeat_count_deviation: 0,
        probability: 1.0,
        initial_height: shell.height,
        initial_height_deviation: shell.height_deviation,
        initial_vertical_speed: shell.vertical_speed,
        initial_vertical_speed_deviation: shell.vertical_speed_deviation,
        speed_from_center: 0.0,
        speed_from_center_deviation: 0.0,
        frame_speed: shell.starting_frame_speed,
        frame_speed_deviation: shell.starting_frame_speed_deviation,
        movement_multiplier: 1.0,
        offsets: vec![],
        offset_deviation: [[0.0; 2]; 2],
        rotate_offsets: false,
        tint: [1.0; 4],
        tile_tint: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use unleashed_assets::{AmmoLook, ExplosionLook, GunLook, ParticleLook, ProjectileLook, SmokeLook, TrailSmoke};
    use unleashed_protocol::FlyingRec;

    use super::*;

    fn explosion(name: &str) -> ExplosionLook {
        ExplosionLook::from_prototype(&json!({"type": "explosion", "name": name, "animations": {
            "filename": "x.png", "width": 4, "height": 4, "frame_count": 4, "animation_speed": 1.0}}))
        .expect("explosion")
    }

    /// An effect that starts an explosion at `offset`, for the client to play or not (`visible`).
    fn spawn_at(name: &str, offset: [f32; 2], visible: bool) -> EffectSpawn {
        EffectSpawn {
            explosion: name.into(),
            offsets: vec![offset],
            deviation: [[0.0; 2]; 2],
            only_when_visible: visible,
        }
    }

    fn spawn(name: &str, offset: [f32; 2]) -> EffectSpawn {
        spawn_at(name, offset, false)
    }

    /// A small database: a submachine gun and a rocket launcher, their magazine and rocket, and the rocket.
    /// The rocket's end is a visible `explosion`, then the game's own `explosion-hit`.
    fn db() -> GraphicsDb {
        let mut db = GraphicsDb::default();
        for name in ["explosion-gunshot", "explosion-hit", "explosion"] {
            db.explosions.insert(name.to_string(), explosion(name));
        }
        db.guns.insert("submachine-gun".into(), GunLook { centre: [0.0; 2], distance: 1.125, shell: None });
        db.guns.insert("rocket-launcher".into(), GunLook { centre: [-0.17, 0.0], distance: 0.6, shell: None });
        db.ammo.insert(
            "firearm-magazine".into(),
            AmmoLook {
                source: vec![spawn("explosion-gunshot", [0.0; 2])],
                target: vec![spawn("explosion-hit", [0.0, 1.0])],
            },
        );
        db.ammo.insert("rocket".into(), AmmoLook { source: vec![spawn("explosion-hit", [0.0; 2])], target: vec![] });
        db.projectiles.insert(
            "rocket".into(),
            ProjectileLook {
                layers: vec![],
                shadow: vec![],
                height: 1.0,
                rotatable: true,
                smoke: vec![],
                end: vec![spawn_at("explosion", [0.0; 2], true), spawn("explosion-hit", [0.0; 2])],
            },
        );
        db
    }

    fn shot(gun: &str, ammo: &str, target: [f64; 2]) -> Shot {
        Shot {
            unit: 1,
            gun: gun.into(),
            ammo: ammo.into(),
            x: (target[0] * 256.0).round() as i32,
            y: (target[1] * 256.0).round() as i32,
        }
    }

    /// Advances to the animation clock `clock`, as the scene does: the whole ticks of the clock, and of the
    /// projectiles' time (two ticks behind it, as they are drawn).
    fn frame(effects: &mut Effects, db: &GraphicsDb, smoke: &mut Smoke, clock: f64) {
        // The tests' game is as far on as the clock (see `stale_is_measured_from_the_received_tick` for the rest).
        let whole = clock.floor() as u64;
        effects.advance_to(whole, (clock - 2.0).floor().max(0.0) as u64, whole, db, smoke);
    }

    /// Everything drawn at the animation clock `clock`, as the scene draws it (projectiles at two ticks before).
    fn drawn_at(effects: &Effects, db: &GraphicsDb, clock: f64) -> (Vec<DrawnExplosion>, Vec<DrawnProjectile>) {
        let (mut ex, mut pr) = (Vec::new(), Vec::new());
        effects.drawn(clock, clock - 2.0, db, &mut ex, &mut pr);
        (ex, pr)
    }

    fn named(list: &[DrawnExplosion], name: &str) -> usize {
        list.iter().filter(|e| &*e.name == name).count()
    }

    fn rocket_at(id: u64, x: i32) -> Flying {
        Flying { projectiles: vec![FlyingRec { id, name: "rocket".into(), x, y: 0 }], ..Default::default() }
    }

    /// Where the first explosion named `name` is, after a shot from the origin at `target`.
    fn muzzle(gun: &str, ammo: &str, target: [f64; 2], name: &str) -> [f64; 2] {
        let db = db();
        let mut effects = Effects::default();
        effects.shot(
            &shot(gun, ammo, target),
            Some([0.0; 2]),
            0.0,
            &db,
            &mut Particles::default(),
            &mut Smoke::default(),
        );
        let (ex, _) = drawn_at(&effects, &db, 0.0);
        ex.iter().find(|e| &*e.name == name).expect("the flash").pos
    }

    #[test]
    fn muzzles_are_where_the_game_puts_them() {
        // Measured in the game: submachine gun east (1.125, 0), north (0, -0.79) and south-east (0.79, 0.56);
        // rocket launcher north (-0.17, -0.42).
        let within = |got: [f64; 2], want: [f64; 2]| (got[0] - want[0]).abs() < 0.01 && (got[1] - want[1]).abs() < 0.01;
        let east = muzzle("submachine-gun", "firearm-magazine", [10.0, 0.0], "explosion-gunshot");
        assert!(within(east, [1.125, 0.0]), "east: {east:?}");
        let north = muzzle("submachine-gun", "firearm-magazine", [0.0, -10.0], "explosion-gunshot");
        assert!(within(north, [0.0, -0.79]), "north: {north:?}");
        let south_east = muzzle("submachine-gun", "firearm-magazine", [7.0710678, 7.0710678], "explosion-gunshot");
        assert!(within(south_east, [0.79, 0.56]), "south-east: {south_east:?}");
        let launcher = muzzle("rocket-launcher", "rocket", [0.0, -10.0], "explosion-hit");
        assert!(within(launcher, [-0.17, -0.42]), "rocket launcher north: {launcher:?}");
    }

    #[test]
    fn a_shot_plays_one_flash_and_one_hit_and_they_end() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        let mut particles = Particles::default();
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 0.0]),
            Some([0.0; 2]),
            100.0,
            &db,
            &mut particles,
            &mut smoke,
        );
        let (now, _) = drawn_at(&effects, &db, 100.0);
        assert_eq!((named(&now, "explosion-gunshot"), named(&now, "explosion-hit")), (1, 1));
        let hit = now.iter().find(|e| &*e.name == "explosion-hit").expect("the hit");
        assert_eq!(hit.pos, [10.0, 1.0], "the hit is one tile south of the target");
        // Four frames at speed 1: four ticks, then gone. The clock at 104.5 has advanced to tick 104.
        let (later, _) = drawn_at(&effects, &db, 103.5);
        assert_eq!(later.len(), 2);
        frame(&mut effects, &db, &mut smoke, 104.5);
        assert!(drawn_at(&effects, &db, 104.5).0.is_empty());
        assert_eq!(effects.explosion_count(), 0);
    }

    #[test]
    fn a_flash_of_one_and_a_third_ticks_is_drawn_at_age_one() {
        let mut db = db();
        let flash = ExplosionLook::from_prototype(&json!({"type": "explosion", "name": "explosion-gunshot",
            "animations": {"filename": "x.png", "width": 4, "height": 4, "frame_count": 4, "animation_speed": 3.0}}))
        .expect("flash");
        db.explosions.insert("explosion-gunshot".into(), flash);
        let mut effects = Effects::default();
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 0.0]),
            Some([0.0; 2]),
            100.0,
            &db,
            &mut Particles::default(),
            &mut Smoke::default(),
        );
        let (at_one, _) = drawn_at(&effects, &db, 101.0);
        let flash = at_one.iter().find(|e| &*e.name == "explosion-gunshot").expect("the flash at age 1");
        assert_eq!(flash.age, 1.0);
        let (later, _) = drawn_at(&effects, &db, 101.4);
        assert_eq!(named(&later, "explosion-gunshot"), 0, "over after 1.33 ticks");
    }

    #[test]
    fn a_reported_flash_the_client_played_is_not_played_again() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 0.0]),
            Some([0.0; 2]),
            100.0,
            &db,
            &mut Particles::default(),
            &mut smoke,
        );
        // The game reports the flash where the client played it, a tick later: it is the same one.
        let report = Flying { explosions: vec![("explosion-gunshot".into(), 288, 0)], ..Default::default() };
        effects.flying(&report, 101, true, &db);
        frame(&mut effects, &db, &mut smoke, 101.0);
        assert_eq!(named(&drawn_at(&effects, &db, 101.0).0, "explosion-gunshot"), 1);
        // Another report of it, with nothing of the client's to match, is played.
        effects.flying(&report, 101, true, &db);
        frame(&mut effects, &db, &mut smoke, 101.0);
        assert_eq!(named(&drawn_at(&effects, &db, 101.0).0, "explosion-gunshot"), 2);
    }

    #[test]
    fn a_rocket_plays_its_visible_explosion_where_it_ends() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(5, 0), 10, true, &db);
        effects.flying(&rocket_at(5, 512), 11, true, &db);
        // Two tiles on, it ends at 1024 (4 tiles): its end plays two ticks after the message.
        let ended = Flying { ended: vec![(5, 1024, 0)], ..Default::default() };
        effects.flying(&ended, 12, true, &db);
        frame(&mut effects, &db, &mut smoke, 13.0);
        assert_eq!(named(&drawn_at(&effects, &db, 13.0).0, "explosion"), 0);
        frame(&mut effects, &db, &mut smoke, 14.0);
        let (now, projectiles) = drawn_at(&effects, &db, 14.0);
        assert_eq!(named(&now, "explosion"), 1);
        assert_eq!(named(&now, "explosion-hit"), 0, "the game's own end is reported, not played");
        assert!(projectiles.is_empty(), "the rocket is gone once it ended");
        assert_eq!(now.iter().find(|e| &*e.name == "explosion").expect("end").pos, [4.0, 0.0]);
    }

    #[test]
    fn an_end_the_game_reports_is_played_once_with_the_clients_own() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(5, 0), 10, true, &db);
        effects.flying(&rocket_at(5, 512), 11, true, &db);
        // The game's message of the end has both explosions: the visible one matches the client's own,
        // the other is the game's and is played.
        let ended = Flying {
            ended: vec![(5, 1024, 0)],
            explosions: vec![("explosion".into(), 1024, 0), ("explosion-hit".into(), 1024, 0)],
            ..Default::default()
        };
        effects.flying(&ended, 12, true, &db);
        frame(&mut effects, &db, &mut smoke, 14.0);
        let (now, _) = drawn_at(&effects, &db, 14.0);
        assert_eq!(named(&now, "explosion"), 1, "the client's own, not a second one");
        assert_eq!(named(&now, "explosion-hit"), 1, "the game's, reported");
    }

    #[test]
    fn a_rockets_end_is_matched_by_a_report_one_step_away_but_not_by_one_further() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        // Two positions two ticks apart, 1.7 tiles apart (0.85 a tick): the rocket's step is 1.7 tiles.
        effects.flying(&rocket_at(5, 0), 10, true, &db);
        effects.flying(&rocket_at(5, 435), 12, true, &db);
        // It ends at 3.4 tiles. The game's report of the end is 2.5 tiles on (one step and 1.5 tiles allow 3.2),
        // and another report 5 tiles on is an explosion of its own.
        let ended = Flying {
            ended: vec![(5, 870, 0)],
            explosions: vec![("explosion".into(), 1510, 0), ("explosion".into(), 2150, 0)],
            ..Default::default()
        };
        effects.flying(&ended, 13, true, &db);
        frame(&mut effects, &db, &mut smoke, 15.0);
        let (now, _) = drawn_at(&effects, &db, 15.0);
        let mut xs: Vec<f64> = now.iter().filter(|e| &*e.name == "explosion").map(|e| e.pos[0]).collect();
        xs.sort_by(f64::total_cmp);
        assert_eq!(xs.len(), 2, "the client's end and the report 5 tiles on: {xs:?}");
        assert!((xs[0] - 870.0 / 256.0).abs() < 1e-9, "the client's own end: {xs:?}");
        assert!((xs[1] - 2150.0 / 256.0).abs() < 1e-9, "the far report: {xs:?}");
    }

    #[test]
    fn offscreen_an_end_starts_at_its_own_tick() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(5, 0), 10, false, &db);
        effects.flying(&rocket_at(5, 512), 11, false, &db);
        effects.flying(&Flying { ended: vec![(5, 1024, 0)], ..Default::default() }, 12, false, &db);
        // Taken by a frame three ticks on: it started at tick 12, so it is three ticks old.
        frame(&mut effects, &db, &mut smoke, 15.0);
        let (now, _) = drawn_at(&effects, &db, 15.0);
        let end = now.iter().find(|e| &*e.name == "explosion").expect("the end");
        assert_eq!(end.age, 3.0);
    }

    #[test]
    fn a_projectile_alone_is_not_drawn_while_live() {
        let db = db();
        let mut effects = Effects::default();
        effects.flying(&rocket_at(7, 0), 10, true, &db);
        assert!(drawn_at(&effects, &db, 12.0).1.is_empty());
        effects.flying(&rocket_at(7, 256), 11, false, &db);
        assert_eq!(drawn_at(&effects, &db, 12.0).1.len(), 1, "offscreen it is drawn");
    }

    #[test]
    fn a_projectile_no_longer_listed_loses_its_effects_without_an_end() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(9, 0), 10, false, &db);
        assert_eq!(drawn_at(&effects, &db, 12.0).1.len(), 1, "it is there before it is left out");
        effects.flying(&Flying::default(), 11, false, &db);
        frame(&mut effects, &db, &mut smoke, 20.0);
        assert!(drawn_at(&effects, &db, 20.0).1.is_empty());
        assert_eq!(effects.explosion_count(), 0, "it left without a report of its end");
    }

    #[test]
    fn a_flight_whose_newest_position_is_stale_goes_without_effects() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(4, 0), 10, true, &db);
        effects.flying(&rocket_at(4, 256), 11, true, &db);
        assert_eq!(drawn_at(&effects, &db, 12.0).1.len(), 1, "fresh, it is drawn");
        // Eleven ticks after its newest position, the flight is gone, with no end.
        frame(&mut effects, &db, &mut smoke, 22.0);
        assert!(drawn_at(&effects, &db, 22.0).1.is_empty());
        assert_eq!(effects.explosion_count(), 0);
    }

    #[test]
    fn stale_is_measured_from_the_received_tick_not_the_clock() {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        // Newest position at tick 100, the game's latest tick 100: the clock 19 ticks ahead (paused game).
        effects.flying(&rocket_at(4, 0), 99, true, &db);
        effects.flying(&rocket_at(4, 256), 100, true, &db);
        effects.advance_to(119, 117, 100, &db, &mut smoke);
        assert_eq!(drawn_at(&effects, &db, 119.0).1.len(), 1, "live: kept while the game is at its newest sample");
        // Newest position 80, the game's latest tick 100: over STALE_FLIGHT behind, so it goes.
        let mut late = Effects::default();
        late.flying(&rocket_at(4, 0), 79, true, &db);
        late.flying(&rocket_at(4, 256), 80, true, &db);
        late.advance_to(81, 79, 100, &db, &mut smoke);
        assert!(drawn_at(&late, &db, 81.0).1.is_empty(), "stale against the game's tick, it goes");
    }

    #[test]
    fn trails_leave_smoke_at_the_frequency_while_the_projectile_flies() {
        let mut db = db();
        db.smokes.insert(
            "smoke-fast".into(),
            SmokeLook::from_prototype(
                &json!({"animation": {"filename": "s.png", "width": 4, "height": 4}, "duration": 60}),
            )
            .expect("smoke"),
        );
        if let Some(look) = db.projectiles.get_mut("rocket") {
            look.smoke = vec![TrailSmoke {
                name: "smoke-fast".into(),
                frequency: 1.0,
                position: [0.0; 2],
                deviation: [0.0; 2],
                starting_frame: 0.0,
                starting_frame_deviation: 0.0,
            }];
        }
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        effects.flying(&rocket_at(5, 0), 10, true, &db);
        effects.flying(&rocket_at(5, 256), 11, true, &db);
        effects.flying(&rocket_at(5, 512), 12, true, &db);
        // The trail is laid where the projectile is drawn: at clock 13 that is tick 11, one puff.
        frame(&mut effects, &db, &mut smoke, 13.0);
        assert_eq!(smoke.len(), 1);
        frame(&mut effects, &db, &mut smoke, 14.0);
        assert_eq!(smoke.len(), 2);
    }

    #[test]
    fn a_gun_with_a_shell_throws_one_casing() {
        let mut db = db();
        db.guns.insert(
            "submachine-gun".into(),
            GunLook {
                centre: [0.0; 2],
                distance: 1.125,
                shell: Some(ShellSpawn {
                    name: "shell-particle".into(),
                    center: [0.0, 0.1],
                    creation_distance: -0.5,
                    direction: 0.25,
                    direction_deviation: 0.1,
                    speed: 0.1,
                    speed_deviation: 0.03,
                    height: 1.0,
                    height_deviation: 0.0,
                    vertical_speed: 0.0,
                    vertical_speed_deviation: 0.0,
                    starting_frame_speed: 0.4,
                    starting_frame_speed_deviation: 0.1,
                }),
            },
        );
        db.particles.insert(
            "shell-particle".into(),
            ParticleLook {
                variations: vec![vec![]],
                shadows: vec![],
                life_time: 20,
                fade_away: 4,
                movement_modifier: 1.0,
                ground_modifier: 0.8,
                vertical_acceleration: -0.004,
                render_layer: unleashed_assets::RenderLayer::Object,
                ground_layer: unleashed_assets::RenderLayer::LowerObject,
                shadow_on_ground: true,
            },
        );
        let mut effects = Effects::default();
        let mut particles = Particles::default();
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 0.0]),
            Some([0.0; 2]),
            100.0,
            &db,
            &mut particles,
            &mut Smoke::default(),
        );
        assert_eq!(particles.len(), 1);
    }

    /// Runs one fixed sequence of messages and returns what it draws at clock 55.
    fn run() -> (Vec<DrawnExplosion>, Vec<DrawnProjectile>) {
        let db = db();
        let mut effects = Effects::default();
        let mut smoke = Smoke::default();
        let mut particles = Particles::default();
        effects.shot(
            &shot("rocket-launcher", "rocket", [0.0, -10.0]),
            Some([0.0; 2]),
            50.0,
            &db,
            &mut particles,
            &mut smoke,
        );
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 3.0]),
            Some([0.0; 2]),
            51.0,
            &db,
            &mut particles,
            &mut smoke,
        );
        let fly = Flying {
            projectiles: vec![FlyingRec { id: 3, name: "rocket".into(), x: 0, y: 0 }],
            explosions: vec![("explosion".into(), 512, 512)],
            ..Default::default()
        };
        effects.flying(&fly, 52, true, &db);
        effects.flying(&rocket_at(3, 256), 53, true, &db);
        frame(&mut effects, &db, &mut smoke, 55.0);
        drawn_at(&effects, &db, 55.0)
    }

    #[test]
    fn the_same_input_gives_the_same_effects() {
        let (first_ex, first_pr) = run();
        // Something is drawn, so the comparison is not of two empty lists.
        assert!(!first_ex.is_empty() && !first_pr.is_empty());
        assert_eq!((first_ex, first_pr), run());
    }

    #[test]
    fn an_explosions_own_puffs_start_half_way_through_their_smoke_near_its_place() {
        let mut db = db();
        let smoke = SmokeLook::from_prototype(&json!({"type": "trivial-smoke", "name": "smoke-fast", "duration": 60,
            "animation": {"filename": "s.png", "width": 4, "height": 4, "frame_count": 16, "animation_speed": 0.25}}))
        .expect("smoke");
        db.smokes.insert("smoke-fast".into(), smoke);
        let hit = db.explosions.get_mut("explosion-hit").expect("the hit");
        hit.smoke = Some(Arc::from("smoke-fast"));
        hit.smoke_count = 3;
        let mut effects = Effects::default();
        let mut particles = Particles::default();
        let mut smoke = Smoke::default();
        smoke.advance_to(100, &[], &db.smokes);
        effects.shot(
            &shot("submachine-gun", "firearm-magazine", [10.0, 0.0]),
            Some([0.0; 2]),
            100.0,
            &db,
            &mut particles,
            &mut smoke,
        );
        let (now, _) = drawn_at(&effects, &db, 100.0);
        let place = now.iter().find(|e| &*e.name == "explosion-hit").expect("the hit").pos;
        smoke.advance_to(101, &[], &db.smokes);
        let mut out = Vec::new();
        smoke.puffs(0.0, &db.smokes, &mut out);
        assert_eq!(out.len(), 3);
        // Eight of sixteen frames in, at a quarter of a frame a tick: 32 ticks.
        for p in &out {
            assert!((p.progress - 32.0).abs() < 1e-9, "progress {}", p.progress);
            // Across the ground the puffs start within 0.2 tiles of the explosion's place (x shown here).
            assert!((p.pos[0] - place[0]).abs() <= 0.2 + 1e-9, "x {} from {}", p.pos[0], place[0]);
        }
    }
}
