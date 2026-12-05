# Phase 2 leftovers: task briefs

Everything is on branch `leftovers` (from `main`). See PLAN.md, "Phase 2", "To do later".

**What was decided (with the user, 2026-12-05):** the start-up flicker has two causes, and the user
saw both.
- **Sprites:** pictures load the first time they're needed, so things blink until their frames come.
  Fix all three ways: hold the first picture of the world (black) until what's on screen has loaded
  (at most 5 s); when an animated layer is first needed, ask for all its frames at once; movers keep
  their last picture while a new one loads, as other entities already do.
- **Splitters:** the client doesn't know which output the game's alternation will use next. Until it
  has seen the game's answer for a splitter side, it **waits for the game**: it doesn't send items
  across, and each item shows on its output when the bridge's read puts it there.

**Order:** SU1 and SW1 in parallel (different files). Then tester, user look.py.

Running cargo in a worktree: `export CARGO_TARGET_DIR=<worktree>/target-own` (a shared target serves
stale builds across worktrees). Checks for both: `cargo test -p unleashed`, `cargo clippy
--workspace --all-targets -- -D warnings` clean, `cargo fmt --check` clean.

## SU1: No blinking sprites at start-up

Goal: the window shows black until the first view's sprites and terrain have loaded (at most 5 s
after the graphics and the bridge are ready); an animated layer's frames are all asked for together;
movers keep their last picture while a new one loads.

Context: `client/crates/app/src/graphics.rs` (`push_frame`, `pick_rect`, `last_drawn`,
`LAST_DRAWN_LIMIT`, `request`, `place`'s main layers loop near "(Not for movers: ..."),
`client/crates/app/src/movers.rs` (`MoverLook`, `mover_look`), `client/crates/app/src/game.rs`
(`scene`: `mover_poses`, the mover draw loop "for (proto, pose, look) in &mover_poses", the controlled
character's draw; `look_of`; `connected`, `graphics_ready`, `pending_sprites`, `terrain_pending`),
`client/crates/app/src/main.rs` (the frame: `game.scene(...)` then `renderer.draw(frame, ...)`),
`client/crates/render/src/lib.rs` (`draw`, `encode`, how `encode` makes the frame texture's view),
`client/crates/assets/src/graphics.rs` (`Layer`, `LayerAnim`).

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/movers.rs`,
`client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`, `client/crates/render/src/lib.rs`.

Interfaces:
```rust
// render/src/lib.rs, Renderer:
/// Clears an acquired frame to black and presents it (nothing else drawn).
pub fn draw_blank(&mut self, frame: Frame);

// movers.rs, MoverLook gets a last field:
/// The mover's unit number (the player's character's for the player), so its pictures can be kept
/// while new ones load. 0: none.
pub unit: u64,

// graphics.rs: last_drawn keeps the size each picture was drawn at
last_drawn: HashMap<(i64, i64, u16), (SpriteRect, [f32; 2])>,

// game.rs
/// Start-up: the window stays black until the first view has loaded.
enum Reveal { Waiting { since: Option<std::time::Instant> }, Shown }
// Game gets `reveal: Reveal` (starts `Waiting { since: None }`) and:
/// Whether the world is drawn yet. Until it is, `main.rs` shows black (see `Reveal`).
pub fn revealed(&mut self, now: std::time::Instant) -> bool;

/// Whether the first view can be shown: everything on screen has loaded, or the wait is over.
/// `waited`: time since the graphics and the bridge were both ready (None: not both ready yet).
fn reveal_now(has_chunks: bool, pending_sprites: usize, terrain_pending: usize, waited: Option<std::time::Duration>) -> bool;
const REVEAL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
```

Steps:
1. **Whole animations.** In `push_frame`, before `self.request(rect)`: if `layer.anim` is Some and
   `layer.rect` is not in `self.regions` yet (never asked for), call `self.request(f)` for every `f` in
   `anim.frames`. (`frames[0]` is `layer.rect`, so this happens once per layer.)
2. **Last pictures keep their size.** Change `last_drawn` to store `(SpriteRect, [f32; 2])`: the rect
   and the `size` it was pushed with. In `push_frame`, when the picture chosen is the kept one (not
   `rect` and not `layer.rect`), push it with its stored size instead of `size`. Store `(chosen, size
   used)` as now (only when it changed). `pick_rect` keeps its signature: pass it `kept.map(|(r, _)| r)`.
3. **Movers keep theirs.** Add `unit: u64` to `MoverLook` (`mover_look` sets 0; fix any literal in
   tests). In `game.rs`, `mover_poses` takes the mover's unit (`*u`) into its look:
   `look.map(|l| MoverLook { unit: *u, ..l })`; the controlled character's look gets the player's unit
   (`w.player`'s `.0`) the same way. In `place`'s layers loop, the `last` key becomes:
   `match e.mover { Some(m) if m.unit != 0 => Some((m.unit as i64, i64::MIN, i as u16)), Some(_) => None,
   None => Some((e.x, e.y, i as u16)) }` (update the comment: keyed by unit, a mover's key stays put as
   it moves). `i64::MIN` is never an entity's y, so mover keys can't clash with placed entities.
4. **draw_blank.** In `render/src/lib.rs`, `draw_blank`: create a command encoder, begin one render pass
   on the frame texture's view (made the way `encode` makes it) with `LoadOp::Clear(wgpu::Color::BLACK)`
   and `StoreOp::Store`, end it, submit, present.
5. **Reveal.** `reveal_now` returns true when `waited` is Some and either `waited >= REVEAL_WAIT`, or
   `has_chunks && pending_sprites == 0 && terrain_pending == 0`; false when `waited` is None.
   `revealed(now)`: if `Shown`, true. Else, when `self.connected() && self.graphics_ready() &&
   self.world.tick > 0` (the bridge's welcome is in) and `since` is None, set `since = Some(now)`. Then
   call `reveal_now(!self.world.chunks.is_empty(), self.pending_sprites(), self.terrain_pending(),
   since.map(|s| now - s))`; if true, set `Shown`, log `log::info!("first view shown after {:.0} ms
   ({} sprites still loading)", ms, pending)` and return true. (Check `World`'s field for the tick;
   if `tick` is not 0-before-welcome, use the field `connected()` already relies on instead, and say so
   in the commit message.)
6. **main.rs.** Keep everything up to and including `game.scene(...)` as it is (the scene must still run
   so its sprites are asked for). Then, where `renderer.draw(frame, &view, sprites, boxes)` is called:
   when there is a game and `game.revealed(now)` is false, call `renderer.draw_blank(frame)` instead.
   Offline (no game) and `offscreen.rs` are unchanged.

Out of scope: the belt simulation; the loader; preloading a mover's other poses or orientations;
the offscreen wait (it already waits for the sprites).

Acceptance:
- Unit tests in `game.rs` for `reveal_now`: `(true, 0, 0, Some(0 ms))` → true; `(true, 3, 0, Some(1 s))`
  → false; `(true, 0, 2, Some(1 s))` → false; `(false, 0, 0, Some(1 s))` → false; `(true, 3, 2, Some(5
  s))` → true; `(true, 0, 0, None)` → false.
- Existing `pick_rect` tests pass unchanged.
- `cargo run --release -p unleashed -- --help` still runs (no live check: the tester runs it later).

## SW1: Splitters wait for the game until they know its alternation

Goal: a full splitter's side that alternates doesn't send items across until a read of one of its
outputs has shown which output the game used last; from then on it alternates as now.

Context: `client/crates/app/src/belt_sim.rs`: `BeltSim` (`toggle`, `learned`, `crossed`, `hinted`,
`where_uid`), `hand_on_split`, `learn_half`, `apply_read` (the block "An item read on a splitter's
output shows which output the game sent it to"), `split_output`, `unit_of`, `line_of`,
`is_lane_splitter`; the tests `splitter`, `feed`, `uids`, `splitter_alternates_between_its_outputs`,
`item_leaving_each_output_stays_on_it`.

Files: `client/crates/app/src/belt_sim.rs` only.

Interfaces:
```rust
// BeltSim gets:
/// Splitter sides (unit, side) whose alternation is known from the game: a read of one of their
/// outputs showed an item that had just crossed. Until then, an alternating side sends nothing
/// across (the reads put its items on the outputs).
known: HashSet<(u64, u8)>,

/// Tests: marks a side's alternation as known, its next item going to `half`.
#[cfg(test)]
fn know_toggle(&mut self, unit: u64, side: u8, half: u8);
```

Steps:
1. **Wait.** In `hand_on_split`, in the alternation case only (no hint, no filter, no output priority,
   and not a lane splitter): if `(unit, side)` is not in `known`, return without moving the item.
   Hinted items, filters, priorities and lane splitters work as now.
2. **Learn from a read.** In `apply_read`, for a read of a full splitter's output (`kind == 6 &&
   line_of(key) >= 5`), *before* the old items are unrecorded and `where_uid` is updated: side =
   `((line_of(key) - 5) % 2) as u8`, half = `((line_of(key) - 5) / 2) as u8`. An item of the read is
   *fresh* when `where_uid` has it on no lane, or on a lane that is not a kind-6 lane of the same unit.
   If `(unit, side)` is not in `known` and the read has fresh items: take the fresh item with the largest
   `pos` (nearest the entry: the newest crossing); the game's next item goes to the other output, so set
   `toggle[(unit, side)] = 1 - half` and insert `(unit, side)` into `known`. (Once known, `learn_half`
   goes on correcting the toggle as now.)
3. **Forget.** In `remove`, when the removed lane is a splitter's (kind 5 or 6), remove both sides of its
   unit from `known`.
4. `know_toggle` inserts into `known` and sets `toggle[(unit, side)] = half`.
5. Existing tests that rely on the alternation crossing straight away (at least
   `splitter_alternates_between_its_outputs`, `item_leaving_each_output_stays_on_it`, and the toggle
   learning tests such as `hint_for_an_item_the_toggle_sent_the_other_way_turns_the_toggle`,
   `hint_in_step_with_the_toggle_leaves_it`, `items_sent_before_the_toggle_was_turned_do_not_turn_it_back`,
   `read_of_an_output_turns_the_toggle_too`, `resync_of_the_input_does_not_send_a_crossed_item_across`):
   call `sim.know_toggle(10, 0, 0)` (and side 1 where the test feeds lane 83) right after `splitter(0)`.
   Don't change what they assert. Any other test that fails only because of the wait gets the same line;
   say which in the commit message.

Out of scope: hints (`sx`) marking a side known; lane splitters; `game.rs`.

Acceptance (new tests, splitter 10 as in `splitter(0)`, without `know_toggle`):
- `unknown_alternation_waits_at_the_exit`: feed item 1 on 81 → after a tick it's still on 81 at pos 0,
  85 and 87 empty.
- `read_of_a_fresh_item_makes_the_side_known`: feed item 1 on 81; then `set_items(87, now, &[(1, 5, 60,
  1)])` and advance a tick → item 1 is on 87 only; then feed item 2 on 81 (with room: advance 10 ticks
  first) → item 2 goes to 85 (the toggle is 1 - half 1 = half 0).
- `newest_fresh_item_sets_the_toggle`: read 85 with items 1 at pos 20 and 2 at pos 100, both fresh → the
  side's next item (fed on 81) goes to 87.
- `item_already_on_an_output_is_not_fresh`: `put_item(85, 50, 1, 5, 1)` (item 1 is on output 85
  without a read), then `set_items(87, now, &[(1, 5, 40, 1)])` → the side stays unknown: item 2 fed on
  81 waits at its exit.
- `removing_a_splitter_lane_forgets_its_sides`: `know_toggle(10, 0, 0)`, `remove(85)` → feeding 81 no
  longer crosses (re-add 85 with `set_shape(short_lane(85, 6, -1, 0))` first so only `known` differs).

# Movement particles (car dust; the user chose the full version, 2026-12-05)

The game's cars and tanks have `track_particle_triggers` and characters `synced_footstep_particle_triggers`
and `footprint_particles`: per-tile lists of `create-particle` effects (dust, mud, splashes, stones,
footprints) made at the wheels or feet. The particles are `optimized-particle` prototypes. The API docs
give the fields and defaults but not the firing rules, so these are **our rules** (plausible, tuned by
look.py later):
- A car or tank fires its tile's trigger **once per tick while moving** (speed above 0.005 tiles/tick).
- Each effect makes `repeat_count` (+ a random 0..=`repeat_count_deviation`) particles, each kept with
  `probability`; each kept particle appears **at every offset** in `offsets` (turned by the mover's
  orientation when `rotate_offsets`), each with its own uniform random point of `offset_deviation`
  (changed after the user's look: one random offset made the game's dust look bigger than ours).
- Footprints are drawn at twice their picture's opacity (ours: the game's look darker).
- A value with a `_deviation` is uniform in `[v - d, v + d]`.
- `speed_from_center`: horizontal speed away from the mover's centre, through the particle's offset (a
  random direction when the offset is zero); plus the mover's velocity times `movement_multiplier`.
- Each tick: in the air, position += velocity x `movement_modifier`, vertical speed += `vertical_acceleration`,
  height += vertical speed; at height <= 0 it is on the ground (height 0), and from then on velocity x=
  `movement_modifier_when_on_ground` each tick, position += velocity. It dies at `life_time`; the last
  `fade_away_duration` ticks it fades out linearly.
- Characters: when the running walk cycle's frame (1-based, `floor(distance / distance_per_frame) %
  frame_count + 1`) becomes one of `left_footprint_frames` / `right_footprint_frames`, the synced trigger
  for the tile fires at that foot (`left/right_footprint_offset` turned by orientation), and the tile's
  footprint particle is put there: variation `round(orientation x 8) % 8`, frame 0 for left and 1 for
  right, held (not animated).

Order: PT1 (assets), then PT2 (simulation), then PT3 (wiring and drawing). Each is based on the merged
result of the one before.

## PT1: Particle and movement-trigger data in the assets

Goal: the graphics database has every `optimized-particle`'s look, every entity's movement triggers,
and the tiles' particle tints.

Context: `client/crates/assets/src/lib.rs` (`GraphicsDb`, the loading loops, `entity_smoke` as the
pattern), `client/crates/assets/src/smoke.rs` (a similar IR), `client/crates/assets/src/graphics.rs`
(`Layer`, `LayerKind`, `RenderLayer::parse`, `resolve_variation`, `num`), `client/crates/assets/src/movers.rs`
(`MoverAnims`, `pose`). Dump examples: `sand-1-dust-vehicle-particle`, `sand-1-stone-vehicle-particle-tiny`
(10 variations of 12 frames, with `shadows`), `character-footprint-particle` (8 variations of 2 frames);
`car.track_particle_triggers` (entries with `actions`), `character.synced_footstep_particle_triggers`
(entries with `actions`, one may have the effect's fields directly), `character.footprint_particles`.

Files: new `client/crates/assets/src/particles.rs`; `client/crates/assets/src/lib.rs`;
`client/crates/assets/src/graphics.rs` (one parse line); `client/crates/assets/src/movers.rs` (one method).

Interfaces:
```rust
// particles.rs
/// An `optimized-particle`'s look and motion.
#[derive(Clone, Debug)]
pub struct ParticleLook {
    /// Each variation's layers (`pictures`), animated layers carrying their frames.
    pub variations: Vec<Vec<Layer>>,
    /// Each variation's shadow layers (`shadows`; empty when none). Marked `LayerKind::Shadow`.
    pub shadows: Vec<Vec<Layer>>,
    pub life_time: u32,
    /// `fade_away_duration`, else min(life_time / 5, 60); at least 1.
    pub fade_away: u32,
    /// `movement_modifier` (1).
    pub movement_modifier: f32,
    /// `movement_modifier_when_on_ground` (0.8).
    pub ground_modifier: f32,
    /// `vertical_acceleration` (-0.004).
    pub vertical_acceleration: f32,
    /// `render_layer` ("object") and `render_layer_when_on_ground` ("lower-object").
    pub render_layer: RenderLayer,
    pub ground_layer: RenderLayer,
    /// `draw_shadow_when_on_ground` (true).
    pub shadow_on_ground: bool,
}
impl ParticleLook { pub fn from_prototype(proto: &Value) -> Option<Self>; } // None without life_time or pictures

/// One `create-particle` effect (defaults as the API's: repeat_count 1, probability 1, frame_speed 1,
/// the rest 0, tint white).
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSpawn {
    pub particle: Arc<str>,
    pub repeat_count: u16, pub repeat_count_deviation: u16,
    pub probability: f32,
    pub initial_height: f32, pub initial_height_deviation: f32,
    pub initial_vertical_speed: f32, pub initial_vertical_speed_deviation: f32,
    pub speed_from_center: f32, pub speed_from_center_deviation: f32,
    pub frame_speed: f32, pub frame_speed_deviation: f32,
    pub movement_multiplier: f32,
    pub offsets: Vec<[f32; 2]>,
    /// `offset_deviation` as [[left, top], [right, bottom]] ([[0, 0], [0, 0]] when absent).
    pub offset_deviation: [[f32; 2]; 2],
    pub rotate_offsets: bool,
    pub tint: [f32; 4],
    /// `apply_tile_tint`: Some(0) "primary", Some(1) "secondary".
    pub tile_tint: Option<u8>,
}
impl ParticleSpawn { pub fn from_value(v: &Value) -> Option<Self>; } // None unless type is create-particle (or absent) and particle_name is set

/// One `FootstepTriggerEffectItem`: the effects for some tiles (`actions`, else the item itself).
#[derive(Clone, Debug, PartialEq)]
pub struct TileTrigger { pub tiles: Vec<Arc<str>>, pub default: bool, pub spawns: Vec<ParticleSpawn> }

/// A footprint: the particle put down on these tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Footprint { pub tiles: Vec<Arc<str>>, pub default: bool, pub particle: Option<Arc<str>> }

/// An entity's movement particles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovementParticles {
    /// `track_particle_triggers` (cars, tanks).
    pub track: Vec<TileTrigger>,
    /// `synced_footstep_particle_triggers` (characters).
    pub footsteps: Vec<TileTrigger>,
    pub footprints: Vec<Footprint>,
    pub left_frames: Vec<f32>, pub right_frames: Vec<f32>,
    pub left_offset: [f32; 2], pub right_offset: [f32; 2],
}
impl MovementParticles { pub fn from_prototype(proto: &Value) -> Option<Self>; } // None when track, footsteps and footprints are all empty

/// The trigger for a tile: the one listing it, else the default one. None: nothing on this tile.
pub fn trigger_for<'a>(list: &'a [TileTrigger], tile: &str) -> Option<&'a TileTrigger>;
/// The same for footprints (and only one with a particle).
pub fn footprint_for<'a>(list: &'a [Footprint], tile: &str) -> Option<&'a Arc<str>>;

// lib.rs: GraphicsDb gets
/// Particle looks (`optimized-particle` prototypes), by name.
pub particles: HashMap<String, ParticleLook>,
/// Entities' movement particles, by prototype name (entities with any).
pub entity_movement: HashMap<String, Arc<MovementParticles>>,
/// Tiles' `particle_tints` (primary, secondary), by tile name (tiles with them).
pub tile_particle_tints: HashMap<String, [[f32; 4]; 2]>,
// lib.rs: `pub mod particles;` and re-export ParticleLook, ParticleSpawn, TileTrigger, Footprint,
// MovementParticles, trigger_for, footprint_for.

// movers.rs, MoverAnims:
/// The running pose's frame count (`frame_count` of its first layer), 0 without a running pose.
pub fn running_frames(&self) -> u32;
```

Steps:
1. Colours in the dump come as arrays `[r, g, b]`/`[r, g, b, a]` or objects `{r, g, b, a}` (a defaults
   to 1); write one `fn colour(v: &Value) -> Option<[f32; 4]>` for both (reuse one in the crate if there is
   one). Vectors as `[x, y]` or `{x, y}`; boxes as `[[x, y], [x, y]]` or `{left_top, right_bottom}`.
2. Variations: `variation_count` from the `sheet`/`sheets` object, or the length of the array when
   `pictures` is a list, else 1; layers of variation i via `graphics::resolve_variation(pictures, i, ..)`
   (for a `{sheet: ...}` value pass the sheet). Shadows the same, each layer's kind set to
   `LayerKind::Shadow`.
3. `RenderLayer::parse`: add `"corpse" | "remnants"` → `Decorative`.
4. `TileTrigger`: `tiles` (a list; `{}` counts as empty), `use_as_default`; `spawns` from each of
   `actions` when present, else the item itself as one `ParticleSpawn`. Skip effects that don't parse.
5. `MoverAnims::running_frames`: the running pose's value; its first layer (follow `layers[0]`,
   `animations` per the existing `pose_value` data) `frame_count`, default 1 when absent.
6. Load: every `optimized-particle` into `particles`; for every entity, `MovementParticles::from_prototype`
   into `entity_movement`; every tile's `particle_tints` (`primary`, `secondary`, both required) into
   `tile_particle_tints`.

Out of scope: the simulation, drawing, the app crate.

Acceptance (unit tests with `json!` prototypes shaped like the dump's):
- `sand-1-stone-vehicle-particle-tiny` (copy its JSON from the brief's Context into the test) → 10
  variations each with one layer whose `anim` has 12 frames, 10 shadow variations, life 30, fade 6,
  render_layer LowerObject, ground_layer Decorative, modifiers 1 / 0.8, acceleration -0.004.
- `character-footprint-particle` → 8 variations, fade 125, both layers Decals.
- A car trigger list with `sand-1` (two actions) and a `{"tiles": {}, "use_as_default": true, "actions":
  [...]}` entry: `trigger_for(.., "sand-1")` has 2 spawns, `trigger_for(.., "grass-1")` is the default,
  a list without a default gives None for an unlisted tile.
- A footstep item with its fields directly (no `actions`) → one spawn; `offset_deviation`
  `[[-0.2, -0.2], [0.2, 0.2]]`, `apply_tile_tint: "primary"` → `tile_tint == Some(0)`.
- `ParticleSpawn::from_value` defaults: only `particle_name` set → repeat 1, probability 1, frame_speed 1,
  tint white, no offsets.
- `cargo run --release -p unleashed-assets --bin <the crate's dump/report bin, if any>` is not needed;
  `cargo test -p unleashed-assets` passes.

## PT2: The particle simulation

Goal: `client/crates/app/src/particles.rs` makes particles from `ParticleSpawn`s and moves them tick by
tick by the rules at the top of this section, and lists them for drawing between ticks.

Context: PT1's `particles.rs` in the assets crate; `client/crates/app/src/smoke.rs` (the same shape:
`advance_to`, drawing with a fraction, `random(a, b, c)`).

Files: new `client/crates/app/src/particles.rs`; `client/crates/app/src/main.rs` (`mod particles;`);
`client/crates/app/src/smoke.rs` (make `random` `pub(crate)`).

Interfaces:
```rust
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
    /// Animation ticks (age x frame_speed), or for a fixed frame `frame / speed` of its layer (so
    /// `Layer::rect_at` gives that frame): see step 5.
    pub progress: f64,
    /// 1, falling to 0 over the last `fade_away` ticks.
    pub opacity: f64,
    pub on_ground: bool,
    pub tint: [f32; 4],
    /// A fixed frame: draw this frame index of each layer (overrides `progress`).
    pub frame: Option<u32>,
}

#[derive(Default)]
pub struct Particles { /* list, tick: Option<u64> */ }
impl Particles {
    /// Makes one effect's particles now (they move from the next tick). Unknown particle: nothing.
    pub fn spawn(&mut self, at: SpawnAt, looks: &HashMap<String, ParticleLook>);
    /// Moves every particle on to `tick` (at most 120 ticks at once; further back is skipped), and drops
    /// the dead. The first call only sets the tick.
    pub fn advance_to(&mut self, tick: u64, looks: &HashMap<String, ParticleLook>);
    /// The particles to draw, `frac` (0..1) of the way to the next tick.
    pub fn drawn(&self, frac: f64, looks: &HashMap<String, ParticleLook>, out: &mut Vec<DrawnParticle>);
    pub fn len(&self) -> usize;
}
/// Most particles alive at once; spawns beyond are dropped.
const MAX_PARTICLES: usize = 4000;
```

Steps:
1. A particle keeps: name, pos, prev_pos, height, prev_height, velocity, vertical speed, age, variation,
   frame speed, tint, on_ground, fixed frame.
2. `spawn`: draw randoms from `random(seed, k, j)` (k the particle's index, j a counter per use). Count =
   `repeat_count + floor(r x (repeat_count_deviation + 1))`; each kept when `r < probability`. Offset:
   `offsets[floor(r x len)]` (none: [0, 0]); when `rotate_offsets`, turned by `orientation`: angle `a =
   orientation x 2π`, `(x cos a - y sin a, x sin a + y cos a)` (map y points down: east of north is
   clockwise, so a north-pointing offset [0, -1] at orientation 0.25 becomes [1, 0]); plus a uniform point
   of `offset_deviation` (not turned). `pos = origin + offset`. Horizontal speed `s = speed_from_center ±
   deviation`, direction the unit vector origin → pos (random angle when shorter than 1e-6); velocity =
   direction x s + `velocity` x `movement_multiplier`. height = initial ± dev, vertical speed = initial ±
   dev, frame speed = frame_speed ± dev (at least 0). Variation: random over the look's variations. Tint:
   the tile's tint (`tile_tint` index) when `tile_tints` is Some and the spawn asks for one, else the
   spawn's `tint`. `fixed`: one particle only (ignore repeat and probability), at `origin`, velocity 0,
   height 0, on the ground, variation and frame as given.
3. `advance_to`: per tick, for each particle: prev = current; age += 1; dead when age >= life_time. Not
   fixed: in the air, pos += velocity x movement_modifier, vertical speed += vertical_acceleration,
   height += vertical speed, and when height <= 0: height 0, on_ground; on the ground (that tick on),
   velocity x= ground_modifier, pos += velocity.
4. `drawn`: pos and height lerped prev → current by `frac`; opacity `min(1, (life_time - age - frac) /
   fade_away)` clamped to [0, 1]; progress = (age + frac) x frame speed.
5. Fixed frames: `frame: Some(f)`, progress 0.

Out of scope: drawing, which tile a mover is on, when triggers fire (PT3).

Acceptance (unit tests, with a `ParticleLook` built in the test: one variation, one layer, life 20,
fade 4, modifiers 0.1 / 0.8, acceleration -0.004):
- Same seed → same particles; another seed → a different position.
- repeat_count 7, deviation 0, probability 1 → 7 particles; probability 0.3 over seeds 0..1000 → mean
  count between 1.9 and 2.3.
- Offset [0, -1] with rotate_offsets at orientation 0.25 and no deviation → particle at origin + [1, 0];
  without rotate_offsets → origin + [0, -1].
- speed_from_center 0.01, offset [1, 0], height 0.2, vertical speed 0.02: after 1 tick x = origin + 1 +
  0.001, height 0.2 + 0.016; it lands (on_ground) on the tick height first goes <= 0 (work out the tick
  in the test from the formula), and after that x moves by velocity x 0.8, x 0.8 ... per tick.
- Dies at age 20: present after 19 ticks, gone after 20. Opacity at age 16, frac 0 → 1; at age 18 → 0.5.
- Fixed: a footprint stays at origin with frame Some(1) until it dies.
- MAX_PARTICLES: spawning 5000 keeps 4000.

## PT3: Movers make particles, and they are drawn

Goal: moving cars and tanks throw their tile's particles, running characters their footstep particles and
footprints, and the particles are drawn (with shadows) in their render layers.

Context: PT1, PT2; `client/crates/app/src/game.rs` (`scene`: `mover_poses`, the smoke block "The smoke
simulation runs at the animation clock", `belt_time`, `Game` fields), `client/crates/app/src/graphics.rs`
(`place_smoke` as the pattern, `push_frame`, `pass`, `SortKey`), `client/crates/world/src/lib.rs`
(`Chunk::tiles`, `tile_protos`, `CHUNK_SIZE`), `client/crates/world/src/motion.rs` (`Pose`:
`distance`, `speed` in tiles a tick).

Files: `client/crates/app/src/game.rs`, `client/crates/app/src/graphics.rs`, `client/crates/world/src/lib.rs`.

Interfaces:
```rust
// world/src/lib.rs, World:
/// The tile prototype id at a map position (tiles), if its chunk's tiles are in.
pub fn tile_at(&self, x: f64, y: f64) -> Option<u32>;

// graphics.rs, Graphics:
/// Adds the particles' pictures (and shadows) to `out`.
pub fn place_particles(&mut self, particles: &[crate::particles::DrawnParticle], out: &mut Vec<(SortKey, SpriteInstance)>);

// game.rs, Game gets:
particles: crate::particles::Particles,
particle_scratch: Vec<crate::particles::DrawnParticle>,
/// The last tick movers made particles for.
particle_tick: Option<u64>,
/// Each character's running frame (1-based) the last time it was looked at, by unit.
foot_frames: HashMap<u64, u32>,
```

Steps:
1. `tile_at`: chunk `(floor(x / CHUNK_SIZE), floor(y / CHUNK_SIZE))`; tile index `(ty - cy x CHUNK_SIZE) x
   CHUNK_SIZE + (tx - cx x CHUNK_SIZE)` with `tx = floor(x)`, `ty = floor(y)`; None when the chunk is
   missing or its `tiles` is empty. Test it.
2. In `scene`, next to the smoke block (graphics ready, db available): `let (t, frac) = belt_time(ticks)`.
   For each tick `s` in `(particle_tick, t]` (at most the last 10; the first call only sets `particle_tick`),
   for each mover in `mover_poses` (and the controlled character, with its pose) whose prototype has
   `db.entity_movement`:
   - `track` not empty and `pose.speed > 0.005`: tile name at `pose.pos` (`tile_at` → `tile_protos` name);
     `trigger_for(track, tile)`; for each spawn i: `particles.spawn(SpawnAt { origin: pose.pos,
     orientation: pose.orientation, velocity: pose_velocity(&pose) , tile_tints:
     db.tile_particle_tints.get(tile), fixed: None, seed: hash of (unit, s, i) })`. Use the pose at `s`
     only if it is cheap to get from the tracks; else the frame's pose for every `s` (say which in the
     commit).
   - Characters (`footsteps` or `footprints` not empty, `running_frames() > 0`, pose RUNNING or
     RUNNING_GUN): frame = `floor(pose.distance / distance_per_frame) % running_frames + 1`. When it differs
     from `foot_frames[unit]` and is in `left_frames` (or `right_frames`): foot point = pose.pos + the
     foot offset turned by orientation (as PT2's rule); the tile there; `trigger_for(footsteps, tile)` spawns
     at the foot point (origin = foot point); `footprint_for(footprints, tile)` → one `fixed` spawn at the
     foot point with variation `round(orientation x 8) % 8`, frame 0 left / 1 right (a `ParticleSpawn` with
     just that particle name). Store the frame in `foot_frames`. Do this once per frame, not per tick.
   The movers need their unit here: carry it in `mover_poses` if it isn't already.
3. Then `particles.advance_to(t, &db.particles)`, `particles.drawn(frac, ..)` into `particle_scratch`, and
   `g.place_particles(&particle_scratch, &mut self.sorted)`.
4. `place_particles`: for each particle, its look; the variation's layers drawn at `(x + shift, y - height
   + shift)` (tiles), size `layer.size_tiles()`, tint = layer.tint x particle tint, all four channels x
   opacity (premultiplied); progress as given, or for `frame: Some(f)` push that frame (`anim.frames[f %
   len]`, or `layer.rect`). Render layer: `ground_layer` when on the ground, else `render_layer`; sort key
   `(pass(false), layer, (y x 256) floor, (x x 256) floor, k)`. Shadows: when the look has them and (not on
   the ground or `shadow_on_ground`), the shadow variation's layers at `(x, y)` with the shadow pass key,
   same opacity.
5. Footprints and dust must not pile up when nobody looks: `foot_frames` entries for units not seen this
   frame are removed.

Out of scope: water/mud tile effects beyond their particles, `regular_trigger_effect`,
`ended_on_ground_trigger_effect`, `tail_length`, spiders, trains.

Acceptance:
- `tile_at` test; a test that a character crossing frame 4 → 5 fires a left foot and 5 → 5 doesn't (factor
  the frame-crossing check into a pure fn `fn foot_event(prev: Option<u32>, now: u32, left: &[f32], right:
  &[f32]) -> Option<bool>` (Some(false) left, Some(true) right), and test it).
- `cargo test --workspace`, clippy, fmt clean. Live check by the tester (`movers` scene: the car circles).

---

## SW2 (bridge): `bsx`, the client asks for a splitter side's hints

**Why:** the client's splitter waits until it knows which output a side's next item goes to. Hints
(`sx`) tell it, but the bridge sends none for a side packed with one kind of item (`split_packed`), so
such a side never crosses in the client and its outputs run dry. The user's rule: the client never
guesses, so the bridge must send what the game shows. The client will ask, side by side, while it
doesn't know a side; the bridge answers with that side's hints even when it is packed.

**Repo:** `~/repos/Unleashed-Bridge`, worktree `~/repos/ub-wt/sw2` on branch `sw2-hint-asks` from `main`.

**Files:** `mod/scripts/belt_sim.lua`, `mod/scripts/belt_items.lua`, `mod/scripts/session.lua`,
`docs/PROTOCOL.md`, a test in `tests/test_binary.py` (or `tests/test_bridge.py`, wherever `bre` and `sx`
are tested; follow the nearest existing test).

**Steps:**
1. `belt_sim.lua`: the state `b` gains `sxa = {}` (a set: `unit * 2 + side` → true). Add it to the table
   made at the `b = { belts = {}, ... bre = {}, ...}` line (~347). Don't add it to the shape check at ~341;
   wherever it is used, treat a missing `b.sxa` as empty (`b.sxa = b.sxa or {}` in the handler).
2. `belt_sim.lua`: a new `function M.ask_hints(cmd)` next to `M.resend`:
   `cmd.s` is a flat list `[unit, side, unit, side, ...]`. Return at once unless `storage.f3d.bs` exists and
   `type(cmd.s) == "table"`. Read at most `ASK_MAX = 64` pairs. Keep a pair only when `unit` is a positive
   whole number, `side` is 0 or 1, and `b.belts[unit]` exists (a loaded belt). For a kept pair:
   `b.sxa[unit * 2 + side] = true` and `b.wake[unit] = true` (so a quiet splitter is checked next update).
3. `belt_items.lua`: `function M.ask_hints(cmd) belt_sim.ask_hints(cmd) end` beside `M.resend`.
   `session.lua`: `handlers.bsx = belt_items.ask_hints` beside `handlers.bre`.
4. `belt_sim.lua`, the hint loop in `step_watch` (~1058: `for side = 0, sides - 1 do ... if moved and
   not H.split_packed(...)`): let `asked = b.sxa and b.sxa[v * 2 + side]`. Emit when
   `asked or (moved and not H.split_packed(b, v, lines, side))`. If it emits (hint units left), clear
   `b.sxa[v * 2 + side] = nil`. If no hint units are left, keep the ask (the next update tries again), and
   count `sx_skipped` as now. Count asked emissions in `M.counts.sx_asked`.
5. When a belt is dropped from the bridge's set (where its `b.belts[unit]` is cleared), also clear
   `b.sxa[unit * 2]` and `b.sxa[unit * 2 + 1]`.
6. `docs/PROTOCOL.md`: in the client → mod table, after the `bre` row, a row:
   `| \`bsx\` | \`s\`: \`[splitter unit, side, ...]\` (at most 64 pairs) | For a \`bs\` client with crossing hints: splitter sides whose alternation it doesn't know yet (an item waits at an input's exit for the game's word). The mod sends each side's \`sx\` hint in its next update, even a side packed with one kind of item (which otherwise gets none), while hint units last; the client asks again while it still doesn't know |`
   and in the `sx` paragraph, after "with one kind of item, stacked or not;", add: "such a side gets its hint
   when the client asks for it (`bsx`);".

**Acceptance:**
- A test: a loaded splitter whose side is packed with one kind and flowing gets no `sx`; after a `bsx` for
  that side, the next `bs` carries an `sx` record for it, and the ask is gone afterwards (a later update
  without a new ask sends none). Pairs with a bad side (2) or unknown unit are ignored.
- The whole test suite passes (see README "Development" for how to run it); report the counts.
- Commit on `sw2-hint-asks` with a clear message; don't merge.

---

## SW3 (client): ask for hints instead of guessing

**Why:** see SW2. Commit b912da4 made an unknown splitter side guess after 15 ticks; the user rejected
guessing. The client asks the bridge (`bsx`) while a side is unknown, and a hint that sends an item across
makes the side known.

**Worktree:** `~/repos/fu-wt/sw3` on branch `leftovers-sw3` from `leftovers`
(`CARGO_TARGET_DIR=~/repos/fu-wt/sw3/target-own`). Package name `unleashed` (`-p unleashed`).

**Files:** `client/crates/app/src/belt_sim.rs`, `client/crates/protocol/src/lib.rs`,
`client/crates/app/src/game.rs`.

**Steps:**
1. `belt_sim.rs`: remove `SPLIT_WAIT`, the `waiting` field and every use, and the test
   `unknown_alternation_guesses_after_the_wait`. `hand_on_split` returns again as soon as an alternating
   side isn't known (as before b912da4), but first records the ask (step 2). Fix the `known` field's doc
   (drop "for at most `SPLIT_WAIT` ticks"; say a hint or a read makes it known).
2. Asks: new field `asked: HashMap<(u64, u8), u64>` (the tick the side was last asked for) and
   `asks: Vec<(u64, u8)>`. `const ASK_EVERY: u64 = 30;` (doc: "How many ticks apart the client asks again
   for an unknown splitter side's hints (`bsx`), while it still doesn't know it."). In `hand_on_split`,
   when it returns because `alternates && !self.known.contains(&(unit, side))`: with `now =
   self.tick.unwrap_or(0)`, if `asked` has no entry for the side or `now >= entry + ASK_EVERY`, set
   `asked[(unit, side)] = now` and push `(unit, side)` to `asks`.
   `pub fn take_hint_asks(&mut self) -> Vec<(u64, u8)>` returns `std::mem::take(&mut self.asks)`.
   In `remove` (where `known` is cleared for a splitter's unit) also remove both sides from `asked`.
   Where `known` is inserted (the read rule), remove the side from `asked`.
3. A hint makes a side known: in `hand_on_split`, at the end where `filter == 0 && out_priority == 0`
   updates the toggle, when `hinted.is_some() && !lane_split` also `self.known.insert((unit, side))` and
   `self.asked.remove(&(unit, side))`.
4. `protocol/src/lib.rs`: `Command::HintAsks { sides: Vec<(u64, u8)> }` with doc "Ask the bridge for these
   splitter sides' crossing hints (`bsx`): the client doesn't know their alternation yet. Not resent after
   a new session." It encodes as `json!({"t": "bsx", "s": [unit, side, unit, side, ...]})`, at most 64 pairs
   a message (chunk like `Reread` does with `REREAD_BATCH`; add `const HINT_ASK_BATCH: usize = 64`).
5. `game.rs`, `scene`: right after the `take_rereads` block, `let sides =
   self.belt_sim.take_hint_asks(); if !sides.is_empty() { log::debug!("bsx: {} splitter sides",
   sides.len()); self.conn.send(Command::HintAsks { sides }); }`.

**Tests (belt_sim.rs):**
- `unknown_side_asks_for_hints_once_then_again_later`: `splitter(0)`, feed 81, advance one tick:
  `take_hint_asks()` has exactly the side of lane 81 (unit and side as the splitter helper sets them; read
  them off the existing tests); advancing 1 more tick gives none; advancing to `ASK_EVERY` ticks after the
  first ask gives it again.
- `a_hint_makes_the_side_known`: `splitter(0)`; feed item 1 on 81, hint it to half 0 (`sim.hint(...)` as
  the existing hint tests do), advance until it crosses; then feed item 2 on the same input: it crosses to
  half 1 without a hint, and no further ask comes for the side.
- `unknown_alternation_waits_at_the_exit` still passes (it waits; nothing crosses).
- A protocol test (where `Reread`'s encoding is tested, or a new one): 65 pairs → two `bsx` messages, the
  first with 128 numbers.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean.
  Commit on `leftovers-sw3`; don't merge.

---

# Belts keep pace with the game (user chose "option 1", 2026-12-05)

The user's look.py (look/20261205-125813): items shift around on saturated moving belts, smooth in the
game. Measured (TEMP log of every `sl` read vs the client's items, splitters scene): the client always
lags the game, and each read drags items forward. Causes:
1. A loader's lane side-loaded back onto the belt feeding it (fixed, 78f805d).
2. Loaders aren't simulated: an input loader's items wait at its exit until a read removes them (the game
   takes each as it reaches the end), and an output loader's new items appear only with reads.
3. Splitters with saturated inputs: outputs get items from the other input, and the input's front waits
   5-20 units longer than the game's (SP5).
The rule stays: the client never guesses game state; the bridge sends what the rules need.

Order: LD1 (bridge) and LD2 (client) in parallel against the interface below; DU1 (dust) in parallel;
SP5 after LD1+LD2 are merged.

**Interface (`la`, new in `bs`):** `[lane key, active, item id, stack, ...]`, 4 integers a record, for loader
lanes (kind 7). `lm`'s `extra` for kind 7: 1 an input loader (belt → container), 2 an output loader
(container → belt), 0 neither (no loader type). `active` 1: the loader moves items on that lane now (input:
it has a container that takes the item at the lane's front, by its filters, or any item when the lane is
empty; output: its container holds an item its filters let out). `item`, `stack`: for an output loader the
item and stack size it puts next (0, 0 otherwise). Sent for a lane whenever any of the three changes, and with
the lane's first `lm` (and every time its `lm` is sent again). Binary: one more block after `sx` (lane-keyed
records as `of`... i.e. the key split into unit and line like every keyed list, so 5 numbers a record), for a
client of wire version 6 or later; when a part has `la` but no hints, the `sx` block is written empty before it.

---

## LD1 (bridge): loader lanes' mode and state (`la`)

**Why:** the client will move items into and out of loaders itself (LD2), but it must not guess whether a
loader is working or what it puts: the bridge sends that, as it sends `of` for switched-off belts.

**Repo:** `~/repos/Unleashed-Bridge`, worktree `~/repos/ub-wt/ld1` on branch `ld1-loader-states` from
`sw2-hint-asks` (not main: that branch has `bsx`, not merged yet).

**Files:** `mod/scripts/belt_sim_read.lua` (lm extra; reading the state), `mod/scripts/belt_sim.lua` /
`belt_sim_watch.lua` (where each update visits loaded loaders: follow how `rec[5]` / `p.of` is done in
`belt_sim_read.lua` ~848), `mod/scripts/belt_sim_write.lua` (PART_FIELDS, the binary block after sx),
`mod/scripts/session.lua` / `transport.lua` (wire version: whatever gates sx at 5 gates `la` at 6),
`docs/PROTOCOL.md`, tests in `tests/` next to the nearest `of` / `sx` tests.

**Steps:**
1. `lm` extra for kind 7 (`belt_sim_read.lua` ~192, where splitters get `splitter_extra`): 1 when
   `belt.loader_type == "input"`, 2 when `"output"`, else 0 (pcall the read).
2. Each update, for every loaded loader belt (the `H.LOADERS` types) and each of its lanes with kind 7,
   compute `(active, item, stack)` as in the interface above:
   - input: `c = belt.loader_container`; active when `c` and the lane's front item (from the lane's
     contents you read anyway, or `line[1]`) passes the loader's filters (`belt.filter_slot_count`,
     `belt.get_filter(i)`, `belt.loader_filter_mode` "whitelist"/"blacklist"/"none") and
     `c.can_insert{name = it.name, quality = it.quality}` is true. Empty lane: active when `c` exists and
     its main inventory isn't full (`c.get_inventory(defines.inventory.chest)` or the entity's first
     inventory; an infinity chest counts as never full).
   - output: active when `c` holds an item passing the filters; `item` = the first such stack in
     inventory order (`registry.item_id`), `stack` = `belt.loader_belt_stack_size_override` when > 0,
     else `min(proto.max_belt_stack_size, 1 + force.belt_stack_size_bonus)` (at least 1). pcall all of it.
   Keep the last sent triple per lane key in the belt's record; add `[key, active, item, stack]` to
   `p.la` when it differs, and always when the lane's `lm` is written. Count work units like a lane check
   (`H.CHECK_UNITS`) per loader.
3. Text frames: `la` is a new flat list in the part (PART_FIELDS). Binary (`part_bin`): for a client of
   wire version >= 6, after the sx block write an `la` block (lane key as unit + line, then active, item,
   stack); if `la` is non-empty and sx is empty, still write the empty sx block first. Bump the wire
   version the bridge accepts/sends to 6 the same way 5 was added (find where 5 is checked).
4. `docs/PROTOCOL.md`: the `lm` row's extra gets "for kind 7: 1 input loader, 2 output loader"; a new
   paragraph for `la` (copy the interface text above), and the binary frames section gets the block.

**Acceptance:**
- Tests: a loader pair (output loader on an infinity/iron chest feeding a belt into an input loader on a
  chest) in the fake world: the first update has `lm` extra 2 and 1 and an `la` record per lane; an
  update with nothing changed sends no `la`; emptying the source chest sends `active` 0 for its lanes;
  binary decode round-trips `la` (wire 6) and a wire-5 client gets no `la` block.
- The whole suite passes (README "Development"); report counts. Commit on `ld1-loader-states`; don't merge.

---

## LD2 (client): loaders take and put items

**Why:** see above; the client simulates loaders from LD1's `la` and `lm` extra instead of waiting for reads.

**Repo:** client, worktree `~/repos/fu-wt/lo-ld2` on `leftovers-ld2` from `leftovers`. Own target dir
`<wt>/target-own`.

**Files:** `client/crates/protocol/src/messages.rs` (BeltSimMsg `loaders`, parse `la`), `binary.rs`
(block after sx for version >= 6; the client's advertised wire version to 6, wherever 5 is set),
`client/crates/app/src/belt_sim.rs`, `client/crates/app/src/game.rs` (`apply_belt_sim`).

**Steps:**
1. Protocol: `pub struct LoaderState { pub key: i64, pub active: bool, pub item: u32, pub stack: u8 }`;
   `BeltSimMsg.loaders: Vec<LoaderState>` from `la` (records of 4). Binary: after the sx block, when bytes
   remain and version >= 6, an `la` block keyed like `of`-style lists but with a lane key (use
   `bs_join` with stride 4, keys `&[0]`). Advertise wire 6.
2. `BeltSim::set_loader(&mut self, key, active, item, stack)`: stores it on the lane (`Lane.loader:
   Option<LoaderState-like struct>`); applied in message order like `set_off` (game.rs, after `switched`).
   A lane removed or its shape re-sent keeps the state only if the key is the same (it is re-sent anyway).
3. Input loader lane (kind 7, `extra == 1`) while active: its `front_limit` is 0 and walls (`set_wall`)
   don't move it; in `step`, before the chains move, remove the lane's front item if it is at pos 0 (it
   stays drawn at 0 for one tick, as heads keep an item that landed on 0 for a tick), via the same helpers
   that keep `where_uid` right (`unrecord`). Inactive or no state: as now.
4. Output loader lane (`extra == 2`) while active with `item > 0`: in `step`, after the chains move,
   if the lane is empty put an item at `pos = length`, else if `back.pos + GAP <= length` put one at
   `back.pos + GAP`; `prev = pos`. Its uid is a client one: `CLIENT_UID | n` (const `CLIENT_UID: u64 =
   1 << 62`, `n` a counter on the sim). Use `insert_item`. Reads replace them as any item (the game's ids
   come with the next read).
5. A packed check (`compare_packed`) whose lane's front or back uid is a client one is not a mismatch by
   that alone: compare only when both ids are game ids (else skip; the count/front/back `pc` still checks).

**Acceptance:**
- Unit tests: an active input loader lane consumes items reaching 0 one tick after they arrive, and an
  inactive one holds them; an active output loader lane feeding a belt keeps it packed (gaps of 64) tick
  after tick with client uids; a read then replaces them; `la` text and binary parse (wire 6), and a
  wire-5 frame without the block still parses.
- `cargo test` (app + protocol) and `cargo clippy` clean; commit on `leftovers-ld2`; don't merge.

---

## DU1: dust colour (investigate, then fix)

**Why:** the user's look.py (movers): our car dust is too dark; its size is about right (6c8462f puffs at
every wheel). Footprints were made stronger earlier (FOOTPRINT_STRENGTH 2).

**Repo:** client, worktree `~/repos/fu-wt/lo-du1` on `leftovers-du1` from `leftovers`. Uses the capture
instance: take the lock (`flock ~/.cache/factorio-unleashed/capture.lock ...`) around every run.

**What to do:** compare the game's car dust with ours on the `movers` scene (`tools/capture/capture.py
--scene movers --at 170,-80 --game-only --burst N --every K` for the game; the client's offscreen render or a
windowed run for ours). Find why ours is darker: the particle's tint (tile `particle_tints` via
`apply_tile_tint`, `crates/app/src/particles.rs` ~230), the tint's colour space (sprite.wgsl
`display_tint` keeps the tint's brightness linear), the sprite's blend mode or premultiplied alpha, the
`opacity` fade, or the draw layer (under shadows?). Measure pixel colours of the dust over the same tile in
both. Fix the cause in the client with the simplest rule that makes it plausible (not pixel perfect). Don't
port game shader code (load only game files at runtime).

**Acceptance:** before/after crops with measured colours in the report; `cargo test` and `cargo clippy`
clean; commit on `leftovers-du1`; don't merge.

---

## SP5: splitters with saturated inputs (after LD1+LD2)

**Why:** with both inputs packed (splitters scene, bottom row), the client sends items from the wrong
input to an output (its uids are the other input's) and the input's front waits 5-20 units longer than the
game's, so every read moves items. Rows: top output priority north, middle south output blocked, bottom both
inputs saturated (scene `splitters` at -60,-110).

**Method:** TEMP log in `apply_read` (old vs new items per lane, steps) as in the measurement above; the
game's crossings per tick from `--burst` or from `sx` hints logged by the client. Work out the game's rule
for which input half each output takes from when both are packed, and when the input's front item leaves;
fix `hand_on_split` / `split_entry` / `can_take`. Acceptance: in a 30 s run of the splitters scene, reads of
splitter input/output lanes and the belts after them move items the client already had in under 5% of reads;
tests for the rule; TEMP logs removed.
