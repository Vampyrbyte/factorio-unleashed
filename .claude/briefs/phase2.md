# Phase 2, motion prediction: task briefs

Everything is on branch `phase2` (from `main`). See PLAN.md, "Phase 2: motion prediction".

**What was decided (with the user, 2026-12-05):**
- **Movers are interpolated, the player is extrapolated.** Other movers (`mv`: biters, cars, other
  characters) are drawn `p` ticks behind the animation clock, gliding between the samples they were
  sent at. Your own character (`me`) is drawn at the animation clock: extrapolated from its last two
  samples while walking, with corrections blended in (no jump when a sample disagrees).
- **Animations come with the motion:** characters (idle, running, with a gun, mining), units
  (biters: run, attack) and cars (body and turret) get their real animations. Walk and run cycles
  follow the distance travelled (`distance_per_frame`), so feet don't slide.
- Out of Phase 2: spiders (`legs`), trains (`tr`), cargo pods, robots' own looks, armour sets
  (characters use the first set, no armour).

**Order:**
- **Wave 1, in parallel:** MP1 (protocol + world fields), MO1 (motion tracks), MA1 (mover
  animations in the assets), CS2 (capture `movers` scene). Different files, except one line each
  in `client/crates/world/src/lib.rs` (MP1 fields, MO1 `pub mod motion;`), resolved at merge.
- **Wave 2** (briefed once wave 1 is merged, against the merged code): MW1 the game draws movers
  and the player from the tracks (and the camera follows the predicted player); MW2 poses and
  animation frames.
- **Wave 3:** tester (`movers` scene), user look.py.

Running cargo in a worktree: `export CARGO_TARGET_DIR=<worktree>/target-own` (a shared target serves
stale builds across worktrees).

Positions here are in tiles (`f64`); the protocol's are fixed point, 1/256 tile. Orientations are in
turns (`0..1`, 0 north, clockwise; east 0.25).

# Wave 1

## MP1: The rest of `me`, and `mv`'s period

Goal: the client decodes `me`'s walking, angle, shooting, mining and vehicle fields and `mv`'s `p`,
and the world keeps them.

Context: `client/crates/protocol/src/messages.rs` (`Me`, `Mover`, the `"mv"` arm of the decoder,
around line 470; binary `mv` frames are turned into the same JSON map in `binary.rs`, which already
inserts `"p"`), `client/crates/world/src/lib.rs` (`World`, `World::apply`). The bridge's
`docs/PROTOCOL.md` rows for `me` and `mv` (in `~/repos/Unleashed-Bridge`) describe the fields.

Files: `client/crates/protocol/src/messages.rs`, `client/crates/world/src/lib.rs`.

Interfaces:
```rust
// messages.rs: Me gets (all #[serde(default)]):
pub struct Me {
    pub u: u64, pub x: i64, pub y: i64,
    #[serde(default)] pub d: u8,
    /// 1 while walking.
    #[serde(default)] pub w: u8,
    /// An angled walk's angle, thousandths of a turn (only while walking at an angle).
    #[serde(default)] pub a: Option<i64>,
    /// 1 while shooting.
    #[serde(default)] pub sh: u8,
    /// Mining progress 0-100, only while mining.
    #[serde(default)] pub m: Option<u32>,
    /// The vehicle the character sits in (its unit number); `x`, `y` are then the vehicle's.
    #[serde(default)] pub v: Option<u64>,
    /// The vehicle's speed, thousandths of a tile per tick (negative in reverse).
    #[serde(default)] pub vs: Option<i64>,
}
// ServerMsg::Movers gets `period: u32`: `p`, ticks between mover updates (2 when absent or 0).
ServerMsg::Movers { part: u32, parts: u32, period: u32, movers: Vec<Mover> }

// world/src/lib.rs:
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerState {
    pub walking: bool,
    /// Turns, when walking at an angle.
    pub angle: Option<f64>,
    pub shooting: bool,
    /// Mining progress 0-1.
    pub mining: Option<f32>,
    pub vehicle: Option<u64>,
    /// Tiles per tick.
    pub vehicle_speed: Option<f64>,
}
// World gets:
pub player_state: PlayerState,
/// Ticks between mover updates (`mv`'s `p`), from the latest complete round. 2 until one comes.
pub mover_period: u32,
/// The tick of the latest complete `mv` round (the tick its last part was sent at).
pub movers_tick: u64,
```

Steps:
1. Add the `Me` fields above. Add `period` to `ServerMsg::Movers`, read in the `"mv"` arm as
   `v.get("p").and_then(Value::as_u64).filter(|p| *p > 0).unwrap_or(2) as u32`. Fix every place that
   builds or matches `ServerMsg::Movers` (`..` in patterns that don't need it).
2. In `World`, add the fields; `Default` must give `mover_period` 2 (write `impl Default` by hand or
   set it in a `World::new()`; keep `World::default()` working, as callers use it).
3. `World::apply`, `ServerMsg::Me`: as now, plus `player_state = PlayerState { walking: w == 1,
   angle: a.map(|a| a as f64 / 1000.0), shooting: sh == 1, mining: m.map(|m| m.min(100) as f32 /
   100.0), vehicle: v, vehicle_speed: vs.map(|s| s as f64 / 1000.0) }`.
4. `ServerMsg::Movers`: when `part == parts` (the round is complete), also set `mover_period =
   period` and `movers_tick = tick.unwrap_or(self.tick)` (the `tick` argument of `apply`).
5. `clear_world`: `player_state = PlayerState::default()`; leave `mover_period` and `movers_tick`.

Out of scope: drawing, the app crate (except compile fixes for the new `Movers` field), the motion
module (MO1).

Acceptance (unit tests; `cargo test -p unleashed-protocol -p unleashed-world`, `cargo clippy
--workspace --all-targets` clean):
- protocol: `{"t":"me","u":5,"x":256,"y":-512,"d":4,"w":1,"a":125,"sh":1,"m":40,"v":9,"vs":-150}`
  decodes to `Me { u: 5, x: 256, y: -512, d: 4, w: 1, a: Some(125), sh: 1, m: Some(40), v: Some(9),
  vs: Some(-150) }`; `{"t":"me","u":5,"x":0,"y":0}` to all defaults (`w` 0, `a` None, ...).
- protocol: an `mv` line with `"p":6` gives `period` 6; without `p`, 2; with `"p":0`, 2.
- world: applying that full `me` gives `player_state` `{ walking: true, angle: Some(0.125), shooting:
  true, mining: Some(0.4), vehicle: Some(9), vehicle_speed: Some(-0.15) }`.
- world: `World::default().mover_period == 2`; applying a 2-part `mv` round with `period` 4 at ticks
  100 (part 1) and 101 (part 2): after part 1 `mover_period` is still 2 and `movers_tick` 0; after
  part 2, 4 and 101.

## MO1: Motion tracks

Goal: a pure, tested module that turns timed position samples into a smooth pose at any fractional
tick: interpolated for movers, extrapolated with blended corrections for the player.

Context: `client/crates/world/src/lib.rs` (the crate's style; no other crate is needed). Read this
brief's numbers carefully: the tests check them.

Files: `client/crates/world/src/motion.rs` (new), `client/crates/world/src/lib.rs` (only the line
`pub mod motion;`).

Interfaces:
```rust
use std::collections::{HashMap, VecDeque};

/// Samples kept per track.
pub const KEEP: usize = 8;
/// Past the last sample, a track goes on at its last velocity for at most this many ticks, then holds.
pub const EXTRAPOLATE_TICKS: f64 = 3.0;
/// A sample further from the one before than `TELEPORT_BASE + TELEPORT_PER_TICK * ticks between them`
/// tiles starts the track again (no gliding across, no distance travelled).
pub const TELEPORT_BASE: f64 = 2.0;
pub const TELEPORT_PER_TICK: f64 = 1.0;
/// The player is extrapolated at most this many ticks past its last sample.
pub const MAX_AHEAD: f64 = 6.0;
/// A correction fades as exp(-ticks / CORRECTION_TICKS).
pub const CORRECTION_TICKS: f64 = 4.0;
/// A correction larger than this (tiles) is not blended: the player jumps.
pub const SNAP: f64 = 2.0;
/// Below this movement (tiles) a sample without an orientation keeps the last one.
const STILL: f64 = 0.001;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub tick: u64,
    pub pos: [f64; 2],
    /// Turns, when the bridge sends one.
    pub orientation: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pos: [f64; 2],
    /// Turns, 0..1.
    pub orientation: f64,
    /// Tiles travelled along the track up to this time (for walk cycles).
    pub distance: f64,
    /// Tiles per tick at this time.
    pub speed: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Track { /* samples: VecDeque<(Sample, f64 /* odometer at it */, f64 /* orientation */)> */ }
impl Track {
    pub fn push(&mut self, s: Sample);
    /// None when the track has no samples.
    pub fn at(&self, t: f64) -> Option<Pose>;
    pub fn last(&self) -> Option<Sample>;
}

/// Every mover's track, by unit number.
#[derive(Debug, Default)]
pub struct Tracks { pub map: HashMap<u64, Track> }
impl Tracks {
    /// A complete `mv` round at `tick`: each listed mover's track gets the sample; movers not listed are
    /// forgotten.
    pub fn round(&mut self, tick: u64, movers: impl IntoIterator<Item = (u64, [f64; 2], Option<f64>)>);
    pub fn at(&self, unit: u64, t: f64) -> Option<Pose>;
    pub fn clear(&mut self);
}

/// The player: extrapolated to the clock while walking, corrections blended in.
#[derive(Debug, Default)]
pub struct Predicted { /* track: Track, walking: bool, fresh: bool, offset: [f64;2],
                          prev: Option<(f64 /* t */, [f64;2] /* shown */)>, distance: f64 */ }
impl Predicted {
    pub fn push(&mut self, s: Sample, walking: bool);
    /// The pose to show at `t`. Call with non-decreasing `t` (a smaller `t` is treated as the previous one).
    pub fn at(&mut self, t: f64) -> Option<Pose>;
    pub fn clear(&mut self);
}

/// Orientation (turns) of a movement by `d` (x east, y south): 0 north, 0.25 east.
pub fn heading(d: [f64; 2]) -> f64; // (d[0].atan2(-d[1]) / TAU).rem_euclid(1.0)
```

Steps:
1. `Track::push(s)`:
   - If there is a last sample and `s.tick < last.tick`: ignore `s`. If `s.tick == last.tick`: replace
     the last sample by `s` (recompute its odometer and orientation from the one before it, or as a
     first sample).
   - Let `gap = (s.tick - last.tick)` and `dist = |s.pos - last.pos|`. If `dist > TELEPORT_BASE +
     TELEPORT_PER_TICK * gap`: clear the samples, keep the odometer value of the last sample, and push
     `s` as a first sample with that odometer.
   - Otherwise odometer = last odometer + `dist`.
   - Orientation stored with the sample: `s.orientation` if Some; else `heading(s.pos - last.pos)` if
     `dist > STILL`; else the last sample's orientation. A first sample with no orientation gets 0.0
     (or, after a teleport, the last orientation).
   - Keep at most `KEEP` samples (drop the oldest).
2. `Track::at(t)`:
   - No samples: None. `t <= first.tick`, or one sample: the first sample's pose with speed 0.
   - `t` between samples `i` and `i+1` (`tick_i <= t <= tick_i+1`): `f = (t - tick_i) / (tick_i+1 -
     tick_i)`; pos = lerp, distance = lerp of the odometers, orientation = `o_i + f * d` where `d` is
     the shortest arc from `o_i` to `o_i+1` (`((o_b - o_a + 0.5).rem_euclid(1.0)) - 0.5`), wrapped
     into 0..1; speed = segment length / tick gap.
   - `t > last.tick`: with two or more samples, `v` = the last segment's velocity (tiles per tick),
     `e = min(t - last.tick, EXTRAPOLATE_TICKS)`; pos = last.pos + v * e, distance = last odometer +
     |v| * e, orientation the last one, speed |v| if `t - last.tick <= EXTRAPOLATE_TICKS` else 0.
3. `Tracks::round`: push each sample; then remove every unit not in the round.
4. `Predicted::push(s, walking)`: `track.push(s)`, store `walking`, set `fresh = true`.
5. `Predicted::raw(t)` (private): if `walking` and the track has two or more samples: as `Track::at`
   but extrapolating up to `MAX_AHEAD` instead of `EXTRAPOLATE_TICKS` (pos only); when not walking and
   `t > last.tick`: the last sample's pos. For `t <= last.tick`: `Track::at(t)`'s pos.
6. `Predicted::at(t)`:
   - None if the track is empty. `t = max(t, prev t)`.
   - If `fresh` and there is a `prev = (pt, shown)`: `offset = shown - raw(pt)`; if `|offset| > SNAP`
     then `offset = [0, 0]`. Clear `fresh`. (The new samples change where the player "should" have
     been at the last frame; the offset keeps the picture where it was.)
   - Fade: `offset *= exp(-(t - pt) / CORRECTION_TICKS)` (no fade on the first call).
   - pos = `raw(t) + offset`. distance += `|pos - prev shown|` unless that step is over `SNAP` (then
     add nothing). speed = that step / `(t - pt)` when `t > pt`, else the last speed (0 at first).
     orientation: `track.at(t)`'s orientation (the caller may use `me`'s direction instead).
   - Store `prev = (t, pos)`; return the pose.
7. `clear()` on both: forget everything.

Out of scope: wiring into the game (wave 2), the protocol.

Acceptance (unit tests in `motion.rs`, `cargo test -p unleashed-world`; clippy clean). Compare
floats with 1e-6 tolerance:
- Track, samples `(10, [0,0])`, `(12, [2,0])`, no orientations: `at(11.0)` → pos `[1,0]`, distance 1,
  speed 1, orientation 0.25. `at(10.0)` → `[0,0]`, distance 0. `at(9.0)` → `[0,0]`, speed 0.
  `at(13.0)` → `[3,0]`, distance 3, speed 1. `at(20.0)` → `[5,0]` (3 ticks on), distance 5, speed 0.
- Track, orientations given 0.95 at tick 0 and 0.05 at tick 2 (positions `[0,0]`, `[0,0]`):
  `at(1.0)` orientation 0.0 (shortest arc, not 0.5).
- Track, `(0,[0,0])`, `(2,[50,0])` (a teleport): `at(1.0)` → `[50,0]`, distance 0.
- Track: pushing tick 5 after tick 6 changes nothing; pushing tick 6 again with another position
  replaces it. Pushing 10 samples keeps 8 (`at` before the 3rd sample's tick gives the 3rd sample).
- Track, no orientations, `(0,[0,0])`, `(2,[1,0])` (moving east), `(4,[1,0])` (standing still):
  `at(4.0)` orientation 0.25 (kept from the move). Another track `(0,[0,0])`, `(2,[0,-1])`: `at(2.0)`
  orientation 0.0 (north).
- `heading([0,1])` = 0.5, `heading([-1,0])` = 0.75.
- Tracks: round at tick 1 with units 1 and 2, then a round at tick 3 with only unit 2: `at(1, 2.0)` is
  None, `at(2, 2.0)` is Some.
- Predicted, not walking, samples `(0,[0,0])`, `(2,[0,0])`: `at(5.0)` → `[0,0]`.
- Predicted, walking, samples `(0,[0,0])`, `(2,[0.3,0])`: `at(3.0)` → `[0.45,0]`; a fresh
  Predicted with the same samples: `at(10.0)` → `[1.2,0]` (6 ticks on).
- Predicted correction: walking, samples `(0,[0,0])`, `(2,[0.3,0])`; `at(3.0)` → `[0.45,0]`; push
  `(4,[0.5,0])` walking; `at(4.0)` → x = `0.5 + 0.05 * exp(-0.25)` = 0.538940 (raw(3) under the new
  samples is 0.4, so the offset is 0.05).
- Predicted snap: walking, `(0,[0,0])`, `(2,[0.3,0])`, `at(3.0)`; push `(4,[10,0])`: `at(4.0)` →
  `[10,0]` (the teleport restarts the track; offset over SNAP is dropped).

## MA1: Mover animations in the assets

Goal: characters, units and cars carry their named animations (poses), and a `Selector` with a pose
resolves to that animation's layers at the selector's orientation.

Context: `client/crates/assets/src/graphics.rs`: `Selector`, `EntityGraphics`, `from_prototype`,
`EntityGraphics::resolve`, the free `resolve(v, sel, out)` (handles `layers`, stripes and
`direction_count` with `sel.orientation`) and the test helpers (`resolve_all`). The data (vanilla
dump): `character.animations` is a list of armour sets, each with `idle`, `idle_with_gun`, `running`,
`running_with_gun`, `mining_with_tool` (and `flipped_shadow_running_with_gun`, not used);
`character.distance_per_frame` 0.13. A `unit` has `run_animation`, `attack_parameters.animation` and
`distance_per_frame` (small biter 0.125). A `car` has `animation` (64 directions, `layers`, the first
layer's `animation_speed` 8) and `turret_animation`.

Files: `client/crates/assets/src/movers.rs` (new), `client/crates/assets/src/graphics.rs`,
`client/crates/assets/src/lib.rs` (`mod movers; pub use movers::{MoverAnims, MoverKind, pose};`).

Interfaces:
```rust
// movers.rs
/// Pose ids for `Selector::pose` (0: the entity's main picture, as today).
pub mod pose {
    pub const MAIN: u8 = 0;
    pub const IDLE: u8 = 1;
    pub const RUNNING: u8 = 2;
    pub const IDLE_GUN: u8 = 3;
    pub const RUNNING_GUN: u8 = 4;
    pub const MINING: u8 = 5;
    pub const ATTACK: u8 = 6;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverKind { Character, Unit, Car }

#[derive(Clone, Debug)]
pub struct MoverAnims {
    pub kind: MoverKind,
    /// (pose id, the animation's prototype data), in the order listed in step 2.
    poses: Vec<(u8, Value)>,
    /// Drawn on top of every pose at the same orientation (cars: `turret_animation`).
    overlay: Option<Value>,
    /// Tiles travelled per animation frame for poses that follow distance.
    pub distance_per_frame: f64,
}
impl MoverAnims {
    pub fn from_prototype(proto: &Value) -> Option<Self>;
    /// Appends the layers of pose `sel.pose` (falling back RUNNING, then IDLE, when it's missing)
    /// and the overlay. False when nothing resolved.
    pub fn resolve(&self, sel: Selector, out: &mut Vec<Layer>) -> bool;
    pub fn has(&self, pose: u8) -> bool;
}

// graphics.rs
pub struct Selector { ..., /// A mover's pose (`movers::pose`); 0 the main picture.
    pub pose: u8 }
pub struct EntityGraphics { ..., /// Characters, units and cars: their poses.
    pub mover: Option<Arc<MoverAnims>> }
```

Steps:
1. `MoverAnims::from_prototype(proto)` by `proto["type"]`:
   - `"character"`: the set `animations[0]` (None if missing). Poses, in this order, each only if
     the key exists: IDLE `idle`, RUNNING `running`, IDLE_GUN `idle_with_gun`, RUNNING_GUN
     `running_with_gun`, MINING `mining_with_tool`. `distance_per_frame` = `proto.distance_per_frame`
     or 0.13. No overlay.
   - `"unit"`: RUNNING `run_animation`, IDLE `run_animation` (same value), ATTACK
     `attack_parameters.animation` (if present). `distance_per_frame` = `proto.distance_per_frame` or
     0.125. No overlay.
   - `"car"`: RUNNING and IDLE both `animation`; overlay `turret_animation` if present.
     `distance_per_frame` = `1 / s`, where `s` is `animation.layers[0].animation_speed` (or
     `animation.animation_speed` when there are no layers), or 1 when absent or not above 0.
   - Any other type, or no poses found: None.
2. `MoverAnims::resolve(sel, out)`: find the pose `sel.pose`; else RUNNING; else IDLE; else return
   false. Call the free `graphics::resolve(value, sel, out)` (make it `pub(crate)` if needed, it is
   already). If that resolved and there is an overlay, also `resolve(overlay, sel, out)`. Return
   whether the pose resolved.
3. `Selector`: add `pub pose: u8` (default 0; it is part of the derived `Hash`/`Eq`, so the app's
   layer cache keys on it with no change).
4. `EntityGraphics`: add `pub mover: Option<Arc<MoverAnims>>`, set in `from_prototype` with
   `MoverAnims::from_prototype(proto).map(Arc::new)` (build it once per prototype, before the keys
   loop, and put it in `g`). Every other constructor of `EntityGraphics` (search for `EntityGraphics {`)
   gets `mover: None`.
5. `EntityGraphics::resolve(sel, out)`: at the start, `if sel.pose != 0 && let Some(m) = &self.mover
   && m.resolve(sel, out) { return true; }`; otherwise go on as today (the main picture).

Out of scope: choosing poses or frames (the app, wave 2); armour sets other than the first; the
character's `flipped_shadow_running_with_gun`; spiders.

Acceptance (unit tests in `movers.rs`, `cargo test -p unleashed-assets`; clippy clean). Use small
JSON leaves like the existing tests (`{"filename":"r.png","width":10,"height":10,"direction_count":8,
"frame_count":4}`), a different filename per animation so results can be told apart:
- character `{"type":"character","distance_per_frame":0.13,"animations":[{"idle":I,"running":R,
  "mining_with_tool":M}]}`: kind Character, dpf 0.13, `has(RUNNING)`, `!has(IDLE_GUN)`. With
  `Selector { pose: RUNNING, orientation: Some(16384), ..Default::default() }`, `resolve` gives the
  same layers as the free `resolve(&R, sel_without_pose)` (east = direction 2 of 8). Pose IDLE_GUN
  falls back to RUNNING's layers.
- unit `{"type":"unit","distance_per_frame":0.125,"run_animation":R,"attack_parameters":
  {"animation":A}}`: kind Unit, dpf 0.125, ATTACK resolves A, IDLE resolves R.
- car `{"type":"car","animation":{"layers":[{..."animation_speed":8, "direction_count":64}]},
  "turret_animation":T}`: dpf 0.125; RUNNING gives the animation's layers followed by T's.
- `{"type":"assembling-machine",...}` → None.
- `EntityGraphics::from_prototype` of the character above: `mover` is Some, and `resolve` with pose 0
  gives exactly what it gave before this change (the main picture), with pose RUNNING R's layers.

## CS2: The capture mod's `movers` scene

Goal: a capture scene with things that keep moving: biters walking to and fro, a car driving in a
circle, and a character walking a square, so the tester and look.py can judge motion.

Context: `tools/capture/unleashed-capture/control.lua` (the header comment lists the scenes; see
`logistics_scene` for clearing the ground and remembering what it built in `storage`, `keep_working`,
the reset that sets `storage.machines = nil`, and the `on_tick` handler near the end),
`tools/capture/cases.json` (the `scenes` and `cases` lists). Factorio 2.x API: `LuaEntity.commandable`
(`set_command`), `LuaControl.walking_state`, `LuaEntity.speed` and `orientation` for cars.

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/cases.json`.

Steps:
1. Header comment: add `-- "movers" biters walking to and fro, a car driving a circle and a character
   walking a square, kept moving by the mod.`
2. `movers_scene(msg, surface)` at X,Y (the scene's `x`, `y`): clear and floor a 40x30 area centred
   there as `logistics_scene` does. Then:
   - The force `capture-critters` (create it if `game.forces["capture-critters"]` is nil), with
     `set_cease_fire` true both ways against `player` and `enemy`, and `set_friend` true both ways with
     `player`.
   - Biters on that force: `small-biter` at (X-12+3i, Y-8) for i = 0..3 and `medium-biter` at
     (X-12, Y-4) and (X-6, Y-4). Each remembers two spots: its own start (A) and the same spot 14 tiles
     east (B).
   - A `car` at (X+6, Y+6), force `player`, with 50 `coal` in its fuel inventory
     (`get_fuel_inventory().insert`).
   - A `character` at (X-10, Y+6), force `player` (no player attached).
   - `storage.movers = { biters = {{e=..., a={x,y}, b={x,y}, to_b=true}, ...}, car = car, character =
     character, start = game.tick }`.
3. Per tick, from the existing `on_tick` handler: `if storage.movers then tick_movers() end`:
   - Biters: every 300 ticks (`(game.tick - start) % 300 == 0`), for each valid biter: set command
     `{type = defines.command.go_to_location, destination = to_b and b or a, distraction =
     defines.distraction.none, radius = 1}` and flip `to_b`.
   - Car (if valid): `car.speed = 0.15`; `car.orientation = (car.orientation + 0.004) % 1`.
   - Character (if valid): `walking_state = { walking = true, direction = DIRS[1 + floor((game.tick -
     start) / 90) % 4] }` with `DIRS = { defines.direction.north, defines.direction.east,
     defines.direction.south, defines.direction.west }`.
4. The scene reset (where `storage.machines = nil` is): also `storage.movers = nil`.
5. Register the scene by name `"movers"` wherever the other scenes are dispatched.
6. `cases.json`: scene `{"name": "movers", "at": "170,-80"}`; case `{"name": "movers", "at":
   "170,-80", "size": "1536x1024", "look": "biters walk to and fro with running legs, the car drives
   a circle with its wheels turning, a character walks a square: all move smoothly (no 30 Hz
   stepping) and face where they go"}`.

Out of scope: the client; the bridge; harness tolerances (the planner sets the baseline later).

Acceptance: `luac -p tools/capture/unleashed-capture/control.lua` (or `lua -e 'loadfile(...)'` if
`luac` is missing) parses; `python3 -c "import json; json.load(open('tools/capture/cases.json'))"`
passes; the existing scenes' code is unchanged apart from the reset line and the dispatch entry. The
tester runs it in the game afterwards.

# Wave 2

Against `phase2` with MP1, MO1, MA1 and CS2 merged. MW1 first, then MW2 on top of it (both change
`game.rs`).

## MW1: Movers and the player drawn from the motion tracks

Goal: movers glide `p` ticks behind the clock, the player is drawn at the clock from `Predicted`, and the
follow camera tracks the predicted player.

Context: `client/crates/app/src/game.rs` (`Game`, `update`, `scene`: the `draw` closure and the loops
"for m in w.movers.values()" and "The controlled character"; `player_position`),
`client/crates/app/src/main.rs` (around `animation_ticks` and `camera.follow`),
`client/crates/app/src/camera.rs` (`follow` and its tests), `client/crates/app/src/offscreen.rs`,
`client/crates/world/src/motion.rs` (`Tracks`, `Predicted`, `Pose`, `Sample`), `World::player_state`,
`mover_period`, `movers_tick` (MP1).

Files: `client/crates/app/src/game.rs`, `client/crates/app/src/camera.rs`, `client/crates/app/src/main.rs`,
`client/crates/app/src/offscreen.rs`.

Interfaces:
```rust
// game.rs, Game gets:
tracks: unleashed_world::motion::Tracks,
predicted: unleashed_world::motion::Predicted,
/// Draw movers `mover_period` ticks behind the clock (true), or at it (false: offscreen captures, which
/// compare against the game's own frame of the same tick).
pub glide_movers: bool,   // true in `connect`
pub fn player_pose(&mut self, ticks: f64) -> Option<Pose>;   // replaces player_position()
/// The animation time movers are drawn at.
fn mover_time(ticks: f64, period: u32, glide: bool) -> f64;   // glide ? ticks - period : ticks
/// A pose's velocity in tiles per second (x east, y south).
pub fn pose_velocity(p: &Pose) -> DVec2;   // speed * 60 * (sin(2π o), -cos(2π o))

// camera.rs:
/// Follows a target already predicted to the time shown: `target` where it is now (tiles), `velocity`
/// its velocity (tiles per second).
pub fn follow_now(&mut self, target: DVec2, velocity: DVec2, dt: f64);
```

Steps:
1. `update()`: after `self.world.apply(env.tick, &env.msg)`:
   - `ServerMsg::Movers { part, parts, .. }` with `part == parts`: `self.tracks.round(self.world.movers_tick,
     self.world.movers.iter().map(|(u, m)| (*u, [m.x as f64 / 256.0, m.y as f64 / 256.0],
     m.orientation.map(|o| o as f64 / 1000.0))))`.
   - `ServerMsg::Me(_)`: if `self.world.player` is Some((_, pos)): `self.predicted.push(Sample { tick:
     env.tick.unwrap_or(self.world.tick), pos, orientation: None }, walking)` with `walking =
     player_state.walking || player_state.vehicle_speed.is_some_and(|s| s.abs() > 1e-6)`.
   - `ServerMsg::Welcome(_) | ServerMsg::Surface(_)`: `self.tracks.clear(); self.predicted.clear();`.
2. `player_pose(ticks)`: `self.predicted.at(ticks)`, or, when that is None, a pose at `self.world.player`'s
   position (orientation 0, distance 0, speed 0); None without a player. Calling it twice with the same
   `ticks` gives the same pose (MO1's `at` with an unchanged `t`).
3. `scene()`: before the `draw` closure is made (it borrows `self`), compute
   - `let mt = mover_time(ticks, w.mover_period, self.glide_movers);` and
     `let mover_poses: Vec<(u32 /*proto*/, Pose)> = w.movers.iter().map(|(u, m)| (m.proto,
     self.tracks.at(*u, mt).unwrap_or(<pose at m.x/256, m.y/256, orientation from m.orientation or 0>)))`
   - `let player_pose = self.player_pose(ticks);` (take `w` after it, or restructure the borrows as
     needed: `player_pose` needs `&mut self`).
   Then draw each mover at `x = (pos[0] * 256.0).round() as i64` (same for y) with `dir16 =
   ((orientation * 16.0).round() as u32 % 16) as u8`; and the player at its pose's position with
   `w.player_dir` as today. Skip the player character when `w.player_state.vehicle.is_some()` (it sits in
   the vehicle, which is a mover). Leave everything else in the loop as it is.
4. `camera.rs`: split the spring out of `follow`: a private `fn spring(&mut self, goal: DVec2, v_t: DVec2,
   dt: f64)` holding everything from `if self.centre.distance(goal) > FOLLOW_JUMP` to the end of `follow`
   (it needs `self.follow`'s `velocity`; keep it in `Follow`). `follow` computes `goal` and `v_t` as now
   and calls it. `follow_now(target, velocity, dt)`: if `self.follow` is None, create it as `follow` does
   (sample target, tick 0, carrying on from the hand pan); then `self.pan_velocity = ZERO` and
   `self.spring(target, velocity, dt)`.
5. `main.rs`: replace `game.player_position()` + `self.camera.follow(p, game.world.tick, ticks, dt)` with
   `game.player_pose(ticks)` + `self.camera.follow_now(DVec2::from(pose.pos), pose_velocity(&pose), dt)`.
   Fix any other `player_position` caller (offscreen) to use `player_pose(<its ticks>)`.
6. `offscreen.rs`: set `game.glide_movers = false` after connecting.

Out of scope: poses and animation frames (MW2); the protocol; `motion.rs`.

Acceptance (`cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check`):
- game.rs tests: `mover_time(100.5, 2, true)` = 98.5; `mover_time(100.5, 2, false)` = 100.5.
  `pose_velocity` of orientation 0.25, speed 0.1 → (6, 0) (1e-9); orientation 0.5, speed 0.1 → (0, 6).
- camera.rs test: `follow_now` with a target moving east at 6 tiles/s (target = 6 t, velocity (6, 0)), 240
  frames at dt 1/240 starting with the camera on the target: the centre stays within 0.01 tiles of the
  target on every frame. The existing `follow` tests still pass unchanged.
- `cargo build --release -p unleashed-app` (or the app crate's name) builds.

## MW2: Poses and animation frames for movers and the player

Goal: characters, units and cars are drawn in their pose (idle, running, gun, mining; run; body and turret)
at their smooth orientation, with walk cycles following the distance travelled.

Context: MW1 merged. `client/crates/assets/src/movers.rs` (`pose`, `MoverKind`, `MoverAnims`,
`distance_per_frame`), `client/crates/assets/src/graphics.rs` (`Selector::pose`, `Layer::rect_at`:
frame = floor(progress * anim.speed)), `client/crates/app/src/graphics.rs` (`Placed`, `place`, where
`progress` is computed and passed to `push_frame`), `client/crates/app/src/game.rs` (the `draw` closure,
the mover and player drawing from MW1).

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`, `client/crates/app/src/movers.rs`
(new; `mod movers;` in `main.rs`).

Interfaces:
```rust
// app/src/movers.rs
use unleashed_assets::{pose, MoverKind};
use unleashed_world::{motion::Pose, PlayerState};

/// Faster than this (tiles per tick) a character counts as moving.
pub const MOVING: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverLook {
    /// `unleashed_assets::pose` id.
    pub pose: u8,
    /// Distance-driven poses: the animation frame (fractional; frames advance one per
    /// `distance_per_frame` tiles). None: the pose plays by time.
    pub frame: Option<f64>,
    /// The animation clock (ticks), for poses that play by time.
    pub ticks: f64,
    /// Orientation in 1/65536 turns.
    pub orientation: u16,
}

/// The look of a mover of `kind` at `p`. `state`: the player's (`me`), None for other movers.
/// `facing`: an orientation (turns) that overrides `p.orientation`, for the player.
pub fn mover_look(kind: MoverKind, distance_per_frame: f64, p: &Pose, ticks: f64,
                  state: Option<&PlayerState>, facing: Option<f64>) -> MoverLook;

/// The progress to give `Layer::rect_at` for a layer of a mover (its animation speed `speed`).
pub fn layer_progress(look: &MoverLook, speed: f32) -> f64;

// app/src/graphics.rs
pub struct Placed<'a> { ..., /// Movers and the player: pose, frame and orientation.
    pub mover: Option<crate::movers::MoverLook> }
impl Graphics { /// A prototype's mover animations, if it has any.
    pub fn mover_anims(&self, name: &str) -> Option<Arc<unleashed_assets::MoverAnims>>; }
```

Steps:
1. `mover_look`:
   - `orientation` = `((facing.unwrap_or(p.orientation).rem_euclid(1.0) * 65536.0).round() as u32 % 65536)
     as u16`.
   - Character: `moving = p.speed > MOVING`; `shooting = state.is_some_and(|s| s.shooting)`; `mining =
     state.is_some_and(|s| s.mining.is_some())`. Pose: `mining && !moving` → MINING (frame None);
     moving → RUNNING_GUN if shooting else RUNNING, frame `Some(p.distance / dpf)`; else IDLE_GUN if
     shooting else IDLE (frame None).
   - Unit and Car: RUNNING, frame `Some(p.distance / dpf)`.
   - `ticks` = the `ticks` argument. A `dpf` not above 0 counts as 1.
2. `layer_progress(look, speed)`: `match look.frame { Some(f) if speed > 0.0 => f / speed as f64, Some(_) =>
   0.0, None => look.ticks }`.
3. `graphics.rs`:
   - `Placed` gets `mover: Option<MoverLook>` (every existing `Placed { .. }` literal gets `mover: None`, or
     takes it from `..placed`).
   - `place()`: `sel.pose = e.mover.map_or(0, |m| m.pose)`, and when `e.mover` is Some, `sel.orientation
     = Some(m.orientation)` (overrides `e.orientation`).
   - Where `place()` passes `progress` to `push_frame` for the entity's own layers: with `e.mover` Some,
     pass `layer_progress(&m, layer.anim.as_ref().map_or(1.0, |a| a.speed))` per layer instead.
   - `mover_anims(name)`: `self.db.as_ref()?.entities.get(name)?.mover.clone()`.
4. `game.rs`:
   - Give the `draw` closure one more parameter, `mover: Option<MoverLook>`, put into `placed.mover`
     (every existing call passes None).
   - Movers: look up `g.mover_anims(&proto_name)`; with Some(a), `mover_look(a.kind, a.distance_per_frame,
     &pose, mt, None, None)` (`mt` the mover time from MW1); pass it. Without, draw as MW1 does.
   - The player: same with `Some(&w.player_state)` and `facing = Some(match w.player_state.angle { Some(a)
     if w.player_state.walking => a, _ => w.player_dir as f64 / 16.0 })`, at `ticks`.
   - Look up the graphics before the closure borrows `self` if needed (collect the looks into the
     `mover_poses` vector from MW1).

Out of scope: armour sets, attack poses for biters (no attack signal yet: units always RUNNING), car
lights, spiders.

Acceptance (`cargo test --workspace`, clippy, fmt; unit tests in `app/src/movers.rs`):
- Character, speed 0.15, distance 1.3, dpf 0.13, no state: RUNNING, frame Some(10.0) (1e-9).
- Character, speed 0, state mining Some(0.5): MINING, frame None. State shooting, speed 0: IDLE_GUN.
  Shooting, speed 0.15: RUNNING_GUN. Speed 0, no state: IDLE, frame None, ticks as given.
- Unit, speed 0, distance 0.25, dpf 0.125: RUNNING, frame Some(2.0).
- Orientation 0.25 → 16384; facing Some(0.5) with p.orientation 0.25 → 32768; orientation 1.0 → 0.
- `layer_progress` with frame Some(10.0) and speed 0.6 → 16.6667 (1e-4), and `floor(16.6667 * 0.6)` = 10;
  frame None, ticks 42.5 → 42.5; frame Some(3.0), speed 0 → 0.
- `cargo build --release` builds.
