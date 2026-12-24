# Shooting: what you see

Five commits, in this order: SE1a, SE1b, SE2, SE3a, SE3b. Where a brief's "Details" differ from its steps, the details win.

Three briefs on `auto/shoot-effects` in the client worktree `se` (from `auto/shoot`), one after the other: SE1 (the character with a gun), SE2 (messages and prototype data of effects), SE3 (playing and drawing them, and a case). The bridge needs no change.

## What the game does

Measured 2026-12-24 in the hidden game (2.1): 64 photographs of the character aiming and walking in every pair of the 8 directions, matched to the sheet's frames (mean difference 3 of 255), and the positions of every explosion and projectile entity logged each tick.

**The character**
- Leg frames advance `distance / distance_per_frame * animation_speed` (0.69 frames a tick at 0.15 tiles a tick, 0.13 and 0.6), with and without a gun. The client leaves out `animation_speed`: its legs run 1.67 times too fast. (Units' run animations have no `animation_speed`: 1.)
- `running_with_gun` has 18 directions: five aims (N, NE, E, SE, S) with 3, 4, 4, 4 and 3 walking directions. Aims to the west are the eastern ones mirrored, with the shadow from `flipped_shadow_running_with_gun` (drawn as it is, not mirrored). Rows, `m` mirrored, `-` played backwards:

| aim / walk | N | NE | E | SE | S | SW | W | NW |
|---|---|---|---|---|---|---|---|---|
| N | 0 | 1 | 2 | 1m- | 0- | 1- | 2- | 1m |
| NE | 4 | 5 | 6 | 3 | 4- | 5- | 6- | 3- |
| E | 7 | 8 | 9 | 10 | 7- | 8- | 9- | 10- |
| SE | 14- | 11- | 12 | 13 | 14 | 11 | 12- | 13- |
| S | 17- | 16m- | 15 | 16 | 17 | 16m | 15- | 16- |
| SW | 14m- | 13m- | 12m- | 11m | 14m | 13m | 12m | 11m- |
| W | 7m | 10m- | 9m- | 8m- | 7m- | 10m | 9m | 8m |
| NW | 4m | 3m- | 6m- | 5m- | 4m- | 3m | 6m | 5m |

- After the last shot the aim is kept for `ticks_to_keep_aiming_direction` (100) and the gun stays up for `ticks_to_keep_gun` (600), standing or walking. Between the two the gun points where the character walks or faces.

**The effects** (x east, y south, from the character's position; aim angle `a`, 0 north, clockwise)
- The muzzle is at `projectile_center + projectile_creation_distance * (sin a, -cos a * 0.7071)`; `projectile_center` isn't turned. Submachine gun east (1.125, 0), north (0, -0.79), south-east (0.79, 0.56); rocket launcher north (-0.17, -0.42).
- Every round makes the ammo's source effects at the muzzle (`explosion-gunshot`; the rocket launcher `explosion-hit`), and with bullets its target effects at the target: `explosion-hit` at the target's position + (0, 1), each axis varied by up to 0.5.
- Explosions, projectiles and shell particles are drawn `height` tiles above their place; `height` is 1 when the prototype has none.
- A rocket starts at the muzzle and flies with `starting_speed` and `acceleration`; where it ends, `explosion` plays at the target's position. The bridge sends the projectiles (`pj`).

## SE1: the character with a gun

**Files:** `client/crates/assets/src/{movers,graphics}.rs`, `app/src/{movers,game,graphics}.rs`, `protocol/src/messages.rs`, `world/src/lib.rs` (its ignore arm).

1. `MoverAnims.distance_per_frame` of a character is `distance_per_frame / animation_speed` of the running pose's first layer (missing or 0: 1), as cars do it. Units the same. Its doc says so; the existing tests get their new values. Footsteps follow, as they read the same field.
2. `ServerMsg::Shot(Shot)` from `shot`: `pub struct Shot { pub unit: u64, pub gun: String, pub ammo: String, pub x: i32, pub y: i32 }` (`u`, `g`, `a`, `x`, `y`; 1/256 tiles). `World` ignores it.
3. `MoverAnims` keeps from a character's prototype `pub keep_gun: f64` (`ticks_to_keep_gun`, 600 when missing) and `pub keep_aim: f64` (`ticks_to_keep_aiming_direction`, 100).
4. `Game.aim: Option<Aim>`, `struct Aim { tick: f64, orientation: f64 }`: set by a `Shot` of the player's unit from the character's position to the target (turns, 0 north, clockwise; a target at the character's own position keeps the old one), with the message's tick; None after the welcome.
5. `mover_look` takes `gun: Option<GunPose>` in place of reading `state.shooting`: `pub struct GunPose { pub aim: Option<f64> }`, made by a pure function `gun_pose(aim: Option<Aim>, shooting: bool, ticks: f64, keep_gun: f64, keep_aim: f64) -> Option<GunPose>`: Some while less than `keep_gun` after the last shot, `aim` Some while less than `keep_aim` after it; without a recent shot, `shooting` (the flamethrower sends no `shot`) gives Some with no aim. Mining and repairing keep their poses.
   - Standing with a gun: IDLE_GUN, at the aim when there is one, else at the facing.
   - Walking with a gun, when the pose has 18 directions: the table above, with the aim (else the walking direction itself) and the walking direction each rounded to 8. A const table in `assets/src/movers.rs` and `pub fn running_gun_row(aim: u8, walk: u8) -> GunRow { row: u32, mirrored: bool, backwards: bool }` (0..8, clockwise from north). The look's `orientation` is the row's (`row / 18` turns, which `resolve` turns back into the row: a test over all 18), and backwards negates `frame` (`rect_at` wraps negative frames).
   - Any other number of directions: as now, at the aim or else the facing.
6. Mirrored: a further pose id `RUNNING_GUN_MIRRORED`, resolved from `running_with_gun`'s layers that aren't shadows with `Layer.mirrored = true` (new field, false everywhere else) and `shift.x` negated, then `flipped_shadow_running_with_gun` as it is. `Graphics` draws a mirrored layer's picture mirrored left to right. In `push_frame`, after `mark_additive(layer, out)`: when `layer.mirrored`, swap `uv_min[0]` and `uv_max[0]` of the sprite just pushed (`sprite.wgsl` takes such a rect already). `push_layer`, the size and the shader stay.
7. Tests: the table's 64 entries against its own symmetry (a mirrored aim and walk give the same row and direction with `mirrored` turned round, except where the aim is N or S); six entries by hand; `gun_pose` at 0, 99, 100, 599 and 600 ticks; the leg speed 0.69 frames a tick at 0.15.

**Details**
- Two commits: **SE1a** leg speed, `Shot`, `keep_gun`/`keep_aim`, `Aim`, `gun_pose`, and `mover_look` with `GunPose` at today's directions; **SE1b** the table, `heading`, the mirrored pose and its drawing.
- Further files: `assets/src/{lib,items,wires}.rs` and `app/src/smoke.rs` (literals of `Layer`; `pub use movers::{GunRow, running_gun_row}`).
- `MoverAnims::gun_directions(&self) -> u32`: `direction_count` of the first layer of `RUNNING_GUN`, else 1. `mover_look(kind, distance_per_frame, gun_directions: u32, p, ticks, state: Option<&PlayerState>, gun: Option<GunPose>, facing: Option<f64>)`; `look_of` gets `gun` too, None for other movers. The walking direction is `facing.unwrap_or(p.orientation)`.
- `MoverLook.heading: u16`: the walking or facing direction, as `orientation` is made today. The two places in `game.rs` that turn footsteps and footprints by the look's orientation use `heading`, and both tests for "running" count `RUNNING_GUN_MIRRORED`.
- `pub const RUNNING_GUN_MIRRORED: u8 = 7`. `MoverAnims` keeps `flipped_shadow_running_with_gun` in a field of its own, used only by `resolve` for that pose; without it the mirrored pose has no shadow.
- `Aim` is in `app/src/movers.rs`. The character's position is `world.player`'s; `tick = env.tick.unwrap_or(world.tick)`, always updated; `orientation = (dx.atan2(-dy) / TAU).rem_euclid(1.0)`; with dx = dy = 0 the old orientation stays (0 without one). `gun_pose` compares `ticks - aim.tick < keep`; a negative difference is recent.
- Tests: no existing value changes (their data has no `animation_speed`); a new one with 0.6. Entries by hand (aim, walk): (N,N) 0, (NE,W) 6-, (E,SE) 10, (SE,N) 14-, (S,NE) 16m-, (W,E) 9m-. The symmetry test: with `mirror(d) = (8 - d) % 8`, for aims other than N and S, `(mirror(aim), mirror(walk))` has the same row and `backwards` and the other `mirrored`.

## SE2: messages and data

**Files:** `protocol/src/messages.rs`, `world/src/lib.rs` (its ignore arm), `assets/src/effects.rs` (new), `assets/src/lib.rs`.

1. `ServerMsg::Flying(Flying)` from `pj`: `pub struct Flying { pub projectiles: Vec<FlyingRec>, pub explosions: Vec<(String, i32, i32)>, pub ended: Vec<(u64, i32, i32)> }`, `pub struct FlyingRec { pub id: u64, pub name: String, pub x: i32, pub y: i32 }`, from the flat lists `p` `[id, name, x, y, …]`, `x` `[name, x, y, …]`, `e` `[id, x, y, …]`; an incomplete last record is left out. Beams (`b`) are out of scope.
2. `assets/src/effects.rs`, everything read from fields; `GraphicsDb` gets a map by name for each (`explosions`, `projectiles`, `guns`, `ammo`):
   - `ExplosionLook { variations: Vec<Vec<Layer>>, height: f32, rotate: bool, scale: f32, scale_deviation: f32, smoke: Option<Arc<str>>, smoke_count: u32 }` from `explosion` prototypes: `animations` (one animation or a list of them), `height` 1, `scale` 1. One whose pictures are all empty is kept with no variations.
   - `ProjectileLook { layers: Vec<Layer>, shadow: Vec<Layer>, height: f32, rotatable: bool, smoke: Vec<TrailSmoke>, end: Vec<EffectSpawn> }` from `projectile` prototypes: `height` 1, `rotatable` true; `TrailSmoke { name: Arc<str>, frequency: f32, position: [f32; 2], deviation: [f32; 2], starting_frame: f32, starting_frame_deviation: f32 }` from `smoke`; `end` the explosions its `action` and `final_action` make.
   - `GunLook { centre: [f32; 2], distance: f32, shell: Option<ShellSpawn> }` from `gun` prototypes' `attack_parameters` (`projectile_center`, `projectile_creation_distance`, `shell_particle`), `ShellSpawn` with the documented fields and defaults of `CircularParticleCreationSpecification` (`doc-html/prototype-api.json`: `name`, `center`, `creation_distance`, `creation_distance_orientation` 0, `direction` 0.25, `direction_deviation`, `speed` 0.1, `speed_deviation`, `height` 1, `height_deviation`, `vertical_speed` 0, `vertical_speed_deviation`, `starting_frame_speed`, `starting_frame_speed_deviation`).
   - `AmmoLook { source: Vec<EffectSpawn>, target: Vec<EffectSpawn> }` from `ammo` prototypes' `ammo_type`.
   - `EffectSpawn { explosion: Arc<str>, offsets: Vec<[f32; 2]>, deviation: [[f32; 2]; 2] }`: a `create-explosion` or `create-entity` trigger effect whose `entity_name` is an `explosion` prototype (others are left out); `offsets` `[[0, 0]]` and `deviation` zero when missing.
   - One reader walks `action` → `action_delivery` → `source_effects` / `target_effects`; each of the four, and `ammo_type`, may be one table or a list. Only deliveries of type `instant` give an ammo's target effects (a projectile brings its own `end`); source effects come from any. Effects inside a `nested-result` are followed for a projectile's `end`, not for an ammo's target.
3. Tests with small JSON (a bullet, a rocket, one table and a list) and one over the real dump when it is there, as the existing dump tests do.

**Details**
- Signatures: `ExplosionLook::from_prototype(&Value) -> Option<Self>`, `GunLook::from_prototype(&Value) -> Option<Self>`, `ProjectileLook::from_prototype(&Value, explosions: &HashSet<&str>) -> Option<Self>`, `AmmoLook::from_prototype(&Value, explosions: &HashSet<&str>) -> Option<Self>`.
- A variation whose every layer's file is `__core__/graphics/empty.png` is dropped. `ExplosionLook::length(&self, variation: usize) -> f64`: frames / speed of the variation's first layer in ticks, 1 when it has no `anim`.
- `ShellSpawn { name: Arc<str>, center: [f32; 2], creation_distance: f32, direction: f32, direction_deviation: f32, speed: f32, speed_deviation: f32, height: f32, height_deviation: f32, vertical_speed: f32, vertical_speed_deviation: f32, starting_frame_speed: f32, starting_frame_speed_deviation: f32 }`; `creation_distance_orientation` is left out (no gun uses it).
- No tests read the dump today, and none is added: no machine's paths in the repo. The coder checks the readers once against the dump with a throwaway test that isn't committed and reports: `guns["submachine-gun"].distance` 1.125; `ammo["firearm-magazine"]` one source and one target spawn; `projectiles["rocket"].end` has `explosion`; `shotgun-pellet`'s `small-explosion-hit`.

## SE3: playing and drawing

**Files:** `app/src/effects.rs` (new), `app/src/{game,graphics,smoke,particles}.rs`, `tools/capture/cases.json`.

1. `Effects` (pure logic, `effects.rs`): the explosions playing now, the projectiles in flight, and the smoke puffs and shell particles they start. Fed by `shot`, `pj` and the clock; the same input gives the same result (`random` and `particle_seed` for all variation, seeded by unit or id, tick and index).
   - `shot`: from the shooter's position (the player's drawn position; another unit's mover position; unknown: only the target effects), aim and muzzle as measured above. The ammo's `source` at the muzzle, turned by the aim when the explosion has `rotate`; its `target` effects at the target; the gun's shell particle through `Particles::spawn`: from the character's position + `center` + `creation_distance` along the aim (y times 0.7071), thrown at the aim + `direction` turns.
   - An explosion plays its variation (random) once, `frames / animation_speed` ticks, then ends; `smoke_count` puffs of its smoke start with it. An unknown or empty one does nothing.
   - `pj`: a projectile is drawn between its last two positions, two ticks behind the newest, turned along its movement when `rotatable`, its shadow on the ground. Trail smoke at `frequency` a tick at `position` turned with it. In `e`: it goes, and its `end` effects play where it ended.
   - `pj.x`: explosions the game itself reports are played too, unless the client played one of that name within 1.5 tiles in the last 20 ticks (each played one swallows one report).
   - At most 512 explosions at once; `clear` with the smoke and particles (welcome, surface).
2. `Smoke` gets `pub fn puff(&mut self, name: &Arc<str>, pos: [f64; 2], start_frame: f64, tick: u64, seed: u64)`: one puff without an emitter, moved and faded as the others.
3. `Graphics::place_explosions` and `place_projectiles`: object pass on the `explosion` render layer and `projectile` render layer (a layer the client's `RenderLayer` hasn't is added in the order of the prototype docs), `height` tiles up, rotation passed on, the glow at night as other Glow layers.
4. Case `play-shoot-look`, "Shots, hits and shells look like the game's" after `play-next-weapon`: the setup of `play-shoot-enemy` with a rocket launcher and 10 rockets as a third gun, `controls` shoot-enemy and next-weapon, status "needs play test". Play: "In our window, hold your shoot-enemy key for a few seconds: muzzle flash and smoke at the gun, yellow hits on the turret, shell casings on the ground." / "Press next-weapon twice and shoot again: a rocket flies with a smoke trail and explodes."
5. Tests: the measured muzzle positions (four of them, within 0.01); a shot plays one flash and one hit, gone after their time; `pj.x` for the same flash isn't played again, a second one is; a rocket's end plays its explosion; the same input twice gives the same result.

**Details**
- Two commits: **SE3a** `effects.rs`, `Smoke::puff` and the tests; **SE3b** render layers, `place_*`, the wiring in `game.rs`, the case. Further files: `app/src/main.rs` (`mod effects;`), `assets/src/graphics.rs` (render layers). `particles.rs` stays as it is.
- `Effects`: `shot(&mut self, shot: &Shot, from: Option<[f64; 2]>, tick: f64, db: &GraphicsDb, particles: &mut Particles, smoke: &mut Smoke)`, `flying(&mut self, f: &Flying, tick: u64, live: bool, db: &GraphicsDb)`, `advance_to(&mut self, tick: u64, db: &GraphicsDb, smoke: &mut Smoke)` (trail puffs, ends that are due, explosions that are over), `drawn(&self, ticks: f64, projectile_time: f64, db: &GraphicsDb, explosions: &mut Vec<DrawnExplosion>, projectiles: &mut Vec<DrawnProjectile>)`, `clear()`. `DrawnExplosion { name: Arc<str>, variation: usize, pos: [f64; 2], height: f64, turns: f64, scale: f64, age: f64 }`, `DrawnProjectile { name: Arc<str>, pos: [f64; 2], turns: f64, ticks: f64 }`.
- `Game::update` only queues `Shot` and `Flying` with their ticks; `scene` hands them over, where the drawn position of the player and the data are. Without the data yet they are dropped.
- **When an explosion starts:** live (`glide_movers`), at the later of the message's tick and the animation clock of the frame that takes it, as a flash lasts 1.3 ticks and would else be missed; offscreen, at the message's tick. A negative age draws the first frame.
- **Projectiles:** one `unleashed_world::motion::Track` per id, fed the positions with the message's tick, drawn at `mover_time(ticks, 2.0, glide_movers)`; one with a single sample isn't drawn while live. The turn is the track's orientation. Each `pj` is the whole set: an id in neither `projectiles` nor `ended` goes without effects; names not in `db.projectiles` (streams) are ignored. All of `pj` is drawn, whoever fired it.
- **Ends:** live, a projectile goes and its `end` plays 2 ticks after the message's tick; offscreen at once. `ended` is handled before `explosions` of the same message, and what the client plays is remembered (name, place on the ground, tick) when the message is taken, for the rule against playing twice.
- `Smoke::puff(&mut self, name: &Arc<str>, pos: [f64; 2], height: f64, start_frame: f64, tick: u64, seed: u64, looks: &HashMap<String, SmokeLook>)`: source `u64::MAX`, share, show and upward speed 0, slowdown 1, the wind's velocity when the look says so. An explosion's puffs and a trail's start at the explosion's or projectile's `height`.
- **Shell:** `SpawnAt` with `origin` = the character's position + `center` + `creation_distance * (sin a, -cos a * 0.7071)`, `velocity` = `v * (sin b, -cos b)`, `b` the aim + `direction` ± `direction_deviation` turns, `v` = `speed` ± `speed_deviation` from `random`; `orientation` 0, no tints, not fixed. Its `ParticleSpawn`: `repeat_count` 1, probability 1, `initial_height`, `initial_vertical_speed` and `frame_speed` with their deviations from the shell's, `movement_multiplier` 1, `speed_from_center` 0, no offsets, tint 1. Spawned after `particles.advance_to(shot tick)`.
- `RenderLayer` gets `Explosion` and `Projectile` between `Wires` and `AirObject`; `"explosion"` and `"projectile"` map to them. Smoke stays on `AirObject`.
- `Graphics::place_explosions(&mut self, explosions: &[DrawnExplosion], out: &mut Vec<(SortKey, SpriteInstance)>)`, `place_projectiles` likewise. Through `push_frame`; when it returns true, the sprite's `rotation` is set to `turns * TAU`; `layer.shift` is turned with `particles::turned` first (explosions with `rotate`, projectiles with `rotatable`). Glow layers in the object pass, and once more in `LIGHT_PASS` when `self.night`. A projectile's shadow in `SHADOW_PASS` at its place on the ground.
- The welcome and surface arm clears the effects; the particles and `particle_tick` too, which only the welcome does today.
- The case has no `auto` and no `expect`.

**Out of scope for all:** beams, streams and fire (flamethrower), dying enemies and blood, stickers, scorch marks, sounds, vehicles' and turrets' shots.
