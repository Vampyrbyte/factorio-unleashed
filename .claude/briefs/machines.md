# Machines: task briefs

Machine working states, animation and belts. Branch `machines` already has the scaffold every brief
builds on (commits c8bb2ee, f108a0f):
- `client/crates/assets/src/graphics.rs`: `Layer::anim: Option<Arc<LayerAnim>>` (always None so
  far), `LayerAnim { frames, speed }`, `Layer::rect_at(progress)` (done), and
  `EntityGraphics::working: Option<Arc<WorkingGraphics>>`.
- `client/crates/assets/src/machines.rs`: the `WorkingGraphics` and `Visualisation` types, with
  `WorkingGraphics::from_prototype` returning None. `GraphicsDb::from_dump` already calls it for every
  entity.
- `client/crates/app/src/machines.rs`: `MachineLook`, `MachineClocks` (stub bodies), `FADE_TICKS`.
- `client/crates/app/src/graphics.rs`: `Placed::machine: Option<MachineLook>` (always None so far).
- The bridge's `u.sp` message (crafting speeds) decoded into `World::speeds` (protocol and world crates).

**What was decided (with the user):**
- An entity animates by its state only if its prototype has an `energy_source`. While its state is
  non-zero it animates from its first frame (a random one for `animation_random_start_frame`). When
  it stops it goes **back to its first frame**.
- Animation speed is the layer's `animation_speed` times the machine's **live crafting speed**
  (modules and beacons included), which the bridge sends as `u.sp`. Until that arrives, the
  prototype's `crafting_speed` is used, and 1 for machines without one. `constant_speed`
  visualisations ignore the machine's speed.
- `fadeout` visualisations fade in and out over 30 ticks (`FADE_TICKS`). Others switch at once.
- Visualisations whose colour comes from the recipe or the resource (`apply_recipe_tint`, an
  `apply_tint` other than `"status"`) are left out: we don't know those colours.
- Belts scroll after the machines work is merged (B1).

**Order:**
- **Wave 1, all in parallel:** M1, M2, M3, M4, M5, S1 and BR1. Each runs on its own branch from
  `machines` (BR1 in the bridge repo). They touch different files.
  - M4 and M5 compile against the scaffold's types. They do something visible only once M1 to M3
    are merged too.
- **Wave 2:** B1, on `machines` after all of wave 1 is merged. It changes the same drawing code as
  M4 and M5.

Running cargo in a worktree: `export CARGO_TARGET_DIR=/home/jim/repos/Factorio-Unleashed/client/target`
first, so the build is shared and fast. Every client brief ends with `cargo fmt`,
`cargo clippy --workspace --all-targets` (no warnings) and `cargo test --workspace` in `client/`.

---

## M1: Animation frames on layers

**Goal:** every animated layer the graphics database resolves carries its frames in play order, so
`Layer::rect_at` can pick a frame.

**Context:** read `client/crates/assets/src/graphics.rs` in full: `resolve`, `resolve_sheet`,
`resolve_leaf`, `LeafPick`, `frame_count`, `Layer::rect_at`, `LayerAnim`.

**Files:** `client/crates/assets/src/graphics.rs` only.

**Interfaces:**
```rust
/// Where an animated leaf's frames are: frame k at `LeafPick::Index(base + k)`, or at
/// `LeafPick::Cell { col: k, row }`.
enum FrameBase {
    Index(u32),
    Row(u32),
}

/// The frames of a leaf in the order they play, as frame numbers 0..frame_count.
fn play_order(v: &Value) -> Vec<u32>;

/// Resolves an animated leaf: its first played frame as the layer (as `resolve_leaf` does), with
/// `anim` set when it plays more than one frame. Returns false if nothing could be resolved.
fn resolve_animated(v: &Value, base: FrameBase, out: &mut Vec<Layer>) -> bool;
```

**Steps:**
1. `play_order`:
   - `fc = frame_count(v).max(1)`.
   - `seq`: when `frame_sequence` is an array, each entry as an integer minus 1 (the data counts
     from 1), keeping only entries `< fc`. Otherwise `0..fc`. If `seq` ends up empty, use `[0]`.
   - Then by `run_mode` (a string):
     - `"backward"`: reverse `seq`.
     - `"forward-then-backward"`: when `seq.len() > 2`, append `seq[1..len-1]` reversed (fc 4 gives
       0,1,2,3,2,1).
     - Anything else or missing: unchanged.
   - `repeat_count` is ignored: frames wrap round `frames.len()`, so a repeated layer stays in step.
2. `resolve_animated`:
   - `order = play_order(v)`.
   - `pick(k)` is `LeafPick::Index(b + k)` for `FrameBase::Index(b)`, and
     `LeafPick::Cell { col: k, row: r }` for `FrameBase::Row(r)`.
   - If `!resolve_leaf(v, pick(order[0]), out)`, return false.
   - If `order.len() > 1`, resolve each `k` in `order` into a scratch `Vec` with `resolve_leaf` and
     collect each one's `rect`. If any fails, give up on the animation (leave `anim` None).
     Otherwise set the pushed layer's `anim` to
     `Some(Arc::new(LayerAnim { frames, speed: num(v, "animation_speed").unwrap_or(1.0) as f32 }))`.
   - Return true.
3. In `resolve`, the leaf branch (`if is_leaf(v)`):
   - With `direction_count > 1`: `d` as now, then `resolve_animated(v, FrameBase::Index(d * fc), out)`
     with `fc = frame_count(v).max(1)`.
   - Otherwise: `resolve_animated(v, FrameBase::Index(0), out)`.
   - `sel.frame` is no longer used here.
4. In `resolve_sheet`, the `variation_count` case with `frames > 1`:
   `resolve_animated(v, FrameBase::Row(variation), out)`. The other cases stay as they are.
5. Leave the belt branch of `EntityGraphics::resolve`, `single_layer` and `InserterArm` as they are.
   Belts keep choosing their frame through `Selector::frame`. Update `Selector::frame`'s doc comment
   to: "Transport belts: the animation frame, taken modulo the frame count (other animations carry
   their frames, see `Layer::anim`)."

**Out of scope:** drawing; belts; `max_advance`, `allow_reducing_frames`; any other file.

**Acceptance:** tests in `graphics.rs`, built with `serde_json::json!` and resolved through
`resolve(&v, Selector::default(), &mut out)` unless stated otherwise:
- `{"filename":"a.png","width":10,"height":20,"frame_count":4,"line_length":2,"animation_speed":0.5}`:
  - `anim.frames` (x, y) are (0,0), (10,0), (0,20), (10,20), and `speed == 0.5`.
  - `rect_at(3.0)` is at (10,0); `rect_at(16.0)` at (0,0); `rect_at(-1.0)` at (10,20).
- The same with `"run_mode":"backward"`: frames start (10,20), and `out[0].rect` is at (10,20).
- With `"run_mode":"forward-then-backward"`: 6 frames, x 0,10,0,10,0,10 and y 0,0,20,20,20,0.
- With `"frame_sequence":[1,3,2]`: frames (0,0), (0,20), (10,0). With `[1,9,2]`: 2 frames.
- `{"filename":"a.png","width":10,"height":10,"frame_count":3,"line_length":3,"direction_count":2}`
  with `Selector { dir16: 8, ..Default::default() }`: frames (0,10), (10,10), (20,10).
- A sheet `{"sheet":{"filename":"a.png","width":10,"height":10,"frame_count":3,"variation_count":2}}`
  with `variation: 1`: frames (0,10), (10,10), (20,10).
- Stripes:
  `{"stripes":[{"filename":"s1.png","width_in_frames":2,"height_in_frames":1},{"filename":"s2.png","width_in_frames":2,"height_in_frames":1}],"width":10,"height":10,"frame_count":4}`:
  frame files s1, s1, s2, s2 and x 0, 10, 0, 10.
- One frame (no `frame_count`): `anim` None. `"repeat_count":64` without `frame_count`: `anim` None.
  No `animation_speed`: `speed == 1.0`.
- `{"layers":[<the 4-frame leaf>, {"filename":"b.png","width":5,"height":5}]}`: `out[0].anim` Some
  with 4 frames, and `out[1].anim` None.
- The existing tests still pass.

---

## M2: What a machine's state changes

**Goal:** `WorkingGraphics::from_prototype` reads, from a machine prototype, the pictures that
replace its main one in some states, its working visualisations, its status colours and its speed.

**Context:** read `client/crates/assets/src/machines.rs` (the types; this brief fills in
`from_prototype`), `client/crates/assets/src/graphics.rs` (`resolve`, `Selector`, `num`, `vec2`,
`colour`: all `pub(crate)`), and `client/crates/assets/src/lighting.rs` (`LightDef::from_value`, and
its tests for the style).

**Files:** `client/crates/assets/src/machines.rs` only.

**Interfaces:** the scaffold's types stay as they are. Private helpers:
```rust
const DIRS: [&str; 4] = ["north", "east", "south", "west"];

/// `v` resolved for each direction (`Selector { dir16: d * 4, ..Default::default() }`).
fn by_dir(v: &Value) -> [Vec<Layer>; 4];

/// One `working_visualisations` entry, or None when it's left out (see the steps).
fn visualisation(w: &Value, default_light: Option<&Layer>) -> Option<Visualisation>;
```

**Steps:**
1. `from_prototype`: return None if `proto.get("energy_source")` is None. Otherwise build the
   struct as below and return it. Return it even when `replace` and `visualisations` are empty.
2. `replace`, in this order:
   - When the prototype has both `on_animation` and `off_animation`: `(1, by_dir(&proto["on_animation"]))`.
   - `chargable_graphics.charge_animation` → `(1, ...)` and `chargable_graphics.discharge_animation`
     → `(2, ...)`, each when present.
3. `visualisations`:
   1. Each entry of `graphics_set.working_visualisations` (an array) through `visualisation`, keeping
      the Some ones. `visualisation(w)`:
      - None if `w` has an `apply_recipe_tint` key, or its `apply_tint` is a string other than
        `"status"`.
      - `status = apply_tint == "status"`, and `always = always_draw == true`.
      - None if `always && !status`: those are drawn with the main picture already
        (`resolve_visualisations` in graphics.rs).
      - `fadeout = fadeout == true || synced_fadeout == true`, and `constant_speed = constant_speed == true`.
      - For each direction `d`, `pos = vec2(w.get("<dir>_position"))` (zero when missing).
        - `layers[d]`: resolve `w["<dir>_animation"]` if present, else `w["animation"]`, with the
          direction's selector, then add `pos` to each layer's `shift`.
        - `lights[d]`: `LightDef::from_value(&w["light"], default_light)` when `w` has a `light`,
          with `pos` added to its `shift`.
      - None if every `layers[d]` is empty and every `lights[d]` is None.
   2. A boiler-style `pictures`: when `proto["pictures"]` is an object with a `north` key, and the
      direction objects have a `fire` or `fire_glow`. Make one `Visualisation` (all flags false):
      for each direction, the object is `pictures[<dir>]`, else `pictures["north"]`. `layers[d]` is
      `resolve` of its `fire`, then of its `fire_glow`, each when present. Add it only if some
      `layers[d]` isn't empty.
   3. Each entry of `graphics_set.animation_list` (an array) without `always_draw: true` that has an
      `animation`: one `Visualisation` (all flags false) with `layers = by_dir(&entry["animation"])`.
4. `status_working` and `status_idle`: `colour(Some(v))` of `graphics_set.status_colors.working` and
   `.idle` when present, else `[1.0; 4]`.
5. `base_speed = num(proto, "crafting_speed").unwrap_or(1.0) as f32`, and
   `random_start = animation_random_start_frame == true`.

**Out of scope:** drawing; `effect` (flicker); `render_layer` and `secondary_draw_order` of
visualisations; `animated_shift`, `align_to_waypoint`; other files.

**Acceptance:** tests in `machines.rs`, prototypes built with `json!`. `leaf(w)` is
`{"filename":"x.png","width":w,"height":w}`. Every prototype has `"energy_source":{"type":"electric"}`
unless stated otherwise.
- No `energy_source`: None. Only an `energy_source`: Some, with everything empty, `base_speed == 1.0`,
  `random_start == false` and status colours `[1.0; 4]`.
- `"crafting_speed":0.75,"animation_random_start_frame":true`: `base_speed == 0.75`, `random_start`.
- A `graphics_set.working_visualisations` list with:
  1. `{"fadeout":true,"animation":leaf(10),"north_position":[0,-1]}`
  2. `{"always_draw":true,"animation":leaf(11)}`
  3. `{"always_draw":true,"apply_tint":"status","animation":leaf(12)}`
  4. `{"apply_tint":"resource-color","animation":leaf(13)}`
  5. `{"apply_recipe_tint":"primary","animation":leaf(14)}`
  6. `{"constant_speed":true,"north_animation":leaf(15),"animation":leaf(16)}`

  Expected: three visualisations.
  - The first has `fadeout`, not `always`; `layers[0][0].shift == [0.0, -1.0]` and
    `layers[1][0].shift == [0.0, 0.0]`.
  - The second has `always` and `status`; `layers[0][0].rect.w == 12`.
  - The third has `constant_speed`; `layers[0][0].rect.w == 15` and `layers[1][0].rect.w == 16`.
- A visualisation with `"light":{"intensity":0.5,"size":8},"north_position":[1,0]` and a default
  light layer (`leaf(300)`): `lights[0]` is Some with `size == 8.0` and `shift == [1.0, 0.0]`.
  `lights[2]` is Some with `shift == [0.0, 0.0]`.
- `"graphics_set":{"status_colors":{"working":[0,1,0,1],"idle":[1,1,0,1]}}`:
  `status_working == [0.0,1.0,0.0,1.0]` and `status_idle == [1.0,1.0,0.0,1.0]`.
- A lab: `"off_animation":leaf(20),"on_animation":leaf(21)`: `replace.len() == 1`, `replace[0].0 == 1`,
  `replace[0].1[2][0].rect.w == 21`. Only `on_animation`: `replace` empty.
- An accumulator: `"chargable_graphics":{"picture":leaf(30),"charge_animation":leaf(31),"discharge_animation":leaf(32)}`:
  `replace` states `[1, 2]` and widths 31 and 32.
- A boiler: `"pictures":{"north":{"structure":leaf(40),"fire":leaf(41),"fire_glow":leaf(42)},"east":{"structure":leaf(43),"fire":leaf(44)}}`:
  - One visualisation.
  - `layers[0]` widths `[41, 42]`, `layers[1]` `[44]`, `layers[2]` `[41, 42]` (falls back to north).
- A beacon: `"graphics_set":{"animation_list":[{"always_draw":true,"animation":leaf(50)},{"animation":leaf(51)}]}`:
  one visualisation, `layers[0][0].rect.w == 51`.

---

## M3: Machine clocks

**Goal:** `MachineClocks` keeps each machine's animation progress and fade, by the rules below.

**Context:** read `client/crates/app/src/machines.rs` (the scaffold: types, doc comments,
`FADE_TICKS`; replace the stub bodies, and remove the `#![allow(dead_code)]` line only if clippy stays
clean without it, which it won't until M5 is merged, so leave it).

**Files:** `client/crates/app/src/machines.rs` only.

**Interfaces:** as in the scaffold, plus:
```rust
/// A stable start for a machine first seen already working (its real phase can't be known), in
/// ticks: under 3600, different per unit.
pub(crate) fn start_offset(unit: u64) -> f64 {
    ((unit.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) % 3600) as f64
}
```

**Steps:** `look(unit, state, speed, random_start, now)`. A clock "works" when its state isn't 0.
1. No clock for `unit` yet:
   - Insert `Clock { state, changed: now - FADE_TICKS, progress: p, ticks: p, last: now }`, where
     `p = start_offset(unit)` if `state != 0`, else 0.
   - `changed` is in the past, so the fade is already complete.
2. A clock exists:
   - `dt = (now - last).max(0.0)`.
   - If working changed (`(state != 0) != (clock.state != 0)`): set `changed = now`. On a start, set
     `progress` and `ticks` to `start_offset(unit)` if `random_start`, else 0. On a stop, set both
     to 0.
   - Else, if it works: `progress += dt * speed` and `ticks += dt`.
   - Then `state = state` and `last = now`.
3. Fade: `t = ((now - changed) / FADE_TICKS).clamp(0.0, 1.0)`. `fade = t` if it works, else `1 - t`.
4. Return `MachineLook { state, progress, ticks, fade: fade as f32 }`.
5. `forget_older(before)`: keep only clocks with `last >= before`.

**Out of scope:** any other file.

**Acceptance:** tests in `machines.rs` (compare floats within 1e-9):
- A new working unit 7 at `now = 100`: `progress == start_offset(7)`, `progress < 3600`, `fade == 1.0`.
  A new idle unit: `progress == 0`, `fade == 0.0`.
- Unit 1, speed 1, `random_start` false:
  - idle at 0, then working at 10: `progress == 0` and `fade == 0`.
  - At 25: `progress == 15`, `ticks == 15`, `fade == 0.5`.
  - At 40: `fade == 1` and `progress == 30`.
- Speed: started at 10, then a look at 20 with speed 2: `progress == 20`, `ticks == 10`.
- Stop: working from 10 to 40, then idle at 50: `progress == 0` and `fade == 1`. At 65: `fade == 0.5`.
  At 80: `fade == 0`.
- `random_start` true: a start at 10 gives `progress == start_offset(1)`.
- Time going backwards: a look at 40 then at 39 (working) leaves `progress` unchanged.
- `forget_older`: unit 1 looked at 0 and unit 2 at 100, then `forget_older(50.0)`. Unit 1 then acts as
  new: working at 100 gives `progress == start_offset(1)` and `fade == 1`.

---

## M4: Drawing machines by their state

**Goal:** `Graphics::place` draws a machine with a `MachineLook` by its state: the frame its progress
reaches, the pictures its state replaces, and its working visualisations, faded and status-tinted.

**Context:**
- Read `client/crates/app/src/graphics.rs` in full: `place`, `push_layer`, `layers`, `light_layers`,
  `place_wires`, the lamp drawing.
- Read `client/crates/app/src/machines.rs` (`MachineLook`) and `client/crates/assets/src/machines.rs`
  (`WorkingGraphics`, `Visualisation`).
- Read `Layer::rect_at` in `client/crates/assets/src/graphics.rs`.
- Until M1 to M3 are merged, `anim` is always None and the stubs return fixed looks. That's fine:
  this brief needs only the types.

**Files:** `client/crates/app/src/graphics.rs` only.

**Interfaces:**
```rust
// push_layer takes the rectangle to draw instead of the layer (callers pass `&layer.rect`,
// `layer.rect_at(p)`, `&look.strip.rect`...):
fn push_layer(&mut self, rect: &SpriteRect, centre: (f64, f64), size: [f32; 2], rotation: f32,
              tint: [f32; 4], key: SortKey, out: &mut Vec<(SortKey, SpriteInstance)>) -> bool;

/// Draws `layer` at the frame `progress` reaches; while that frame's picture is still loading, its
/// first frame instead (so animations don't blink while their frames load).
#[allow(clippy::too_many_arguments)]
fn push_frame(&mut self, layer: &Layer, progress: f64, centre: (f64, f64), size: [f32; 2],
              tint: [f32; 4], key: SortKey, out: &mut Vec<(SortKey, SpriteInstance)>) -> bool;

/// How strongly a visualisation shows: None when hidden.
fn visualisation_alpha(v: &Visualisation, m: &MachineLook) -> Option<f32>;

/// The status light's tint: working or idle.
fn status_tint(w: &WorkingGraphics, m: &MachineLook) -> [f32; 4];
```

**Steps:**
1. Change `push_layer` as above. It reads the region of `rect` instead of `layer.rect`; nothing else
   changes. Update every caller.
2. `push_frame`:
   - `let rect = layer.rect_at(progress);`
   - If `push_layer(rect, ...)` succeeds, return true.
   - Else, if `rect != &layer.rect`, return `push_layer(&layer.rect, ...)`.
   - Else return false.
   - Rotation is always 0.
3. `visualisation_alpha`:
   - `always` → `Some(1.0)`.
   - `m.working()` → `Some(if v.fadeout { m.fade } else { 1.0 })`.
   - Not working → `Some(m.fade)` if `v.fadeout && m.fade > 0.0`, else None.
4. `status_tint`: `w.status_working` if `m.working()`, else `w.status_idle`.
5. In `place`:
   - `progress = e.machine.map_or(0.0, |m| m.progress)`.
   - `working = db entity's working.clone()` (an `Option<Arc<WorkingGraphics>>`, taken where `arm`
     and `lamp` are).
   - `d = crate::belts::dir4(e.dir16) as usize`.
   1. **Replaced main picture:** if `working` and `e.machine` are both Some and `w.replace` has an
      entry whose state equals `m.state`, its `layers[d]` replace the main layers:
      - For drawing: `Arc::new` of those without `kind == LayerKind::Light` and not `additive` (the
        same filter as `layers()`).
      - For the night light pass: those with kind `Light` or `Glow` (the filter of `light_layers()`).
      - Otherwise use `self.layers(..)` and `self.light_layers(..)` as now.
   2. Draw the main layers and the night light layers with `push_frame(layer, progress, ...)`
      instead of `push_layer(layer, ...)`. The inserter arm, the lamp and wires stay on `push_layer`
      with their layer's `rect`.
   3. **Visualisations:** after the lamp block, when `working` and `e.machine` are both Some:
      - Keep a sort index `k`, starting at `layers.len() as u16 + 16`. Add 1 per sprite pushed.
      - For each `v` in `w.visualisations` with `Some(alpha) = visualisation_alpha(v, &m)`, let
        `p = if v.constant_speed { m.ticks } else { m.progress }`. For each layer in `v.layers[d]`:
        - The tint is `layer.tint`, times `status_tint(w, &m)` per channel when `v.status`. Then its
          alpha (index 3) times `alpha`.
        - The centre is the entity's position plus `layer.shift`, and the size `layer.size_tiles()`.
        - `LayerKind::Shadow`: `push_frame` with key `(SHADOW_PASS, render_layer, e.y, e.x, k)`.
        - `LayerKind::Light`: only when `self.night`, with `LIGHT_PASS`.
        - `LayerKind::Glow`: with `pass(false)` unless `layer.additive`, and also with `LIGHT_PASS`
          when `self.night`.
        - `LayerKind::Normal`: with `pass(false)`, skipped when `layer.additive`.
      - When `self.night` and `v.lights[d]` is Some: draw it as the lamp's light is drawn
        (`push_layer(&light.picture.rect, ...)`, size `[light.size, light.size]`, `LIGHT_PASS`). Its
        colour is `light.color[c] * light.intensity * alpha`, with alpha 1.
6. Remove the `#[allow(dead_code)]` on `Placed::machine`.

**Out of scope:** `game.rs` (M5 fills `Placed::machine`); belts; flicker; visualisations'
`render_layer`; other files.

**Acceptance:**
- Unit tests in `graphics.rs` for the two helpers, with `Visualisation { always, fadeout, ..Default::default() }`
  and `MachineLook { state, fade, ..Default::default() }`:
  - `always` → `Some(1.0)` whatever the state.
  - Working, fadeout, fade 0.25 → `Some(0.25)`. Working, no fadeout, fade 0.25 → `Some(1.0)`.
  - Idle, fadeout, fade 0.5 → `Some(0.5)`. Idle, fadeout, fade 0 → None. Idle, no fadeout → None.
  - `status_tint`: state 1 gives `status_working`, state 0 gives `status_idle`, and state 2 counts as
    working.
- `cargo build --release` succeeds. Frames stay the same while `Placed::machine` is None (nothing sets
  it until M5).

---

## M5: Machine looks in the scene

**Goal:** each frame, every entity whose prototype has `WorkingGraphics` gets a `MachineLook` from
its state, speed and the animation clock, and `scene` takes the animation time.

**Context:**
- Read `client/crates/app/src/game.rs` (`Game`, `animation_ticks`, `scene`: the `lamps` map built
  before the graphics are borrowed, the `draw` closure, the entity loop).
- Read `client/crates/app/src/machines.rs` (`MachineClocks::look`, `forget_older`).
- Read the callers of `scene` in `client/crates/app/src/main.rs` (around line 372: `ticks` is already
  computed there) and `client/crates/app/src/offscreen.rs` (two calls).
- Read `World::states` and `World::speeds` in `client/crates/world/src/lib.rs`.

**Files:** `client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`,
`client/crates/app/src/offscreen.rs`.

**Interfaces:**
```rust
// game.rs
pub struct Game {
    // ...
    /// Machines' animation clocks (see `machines`).
    machines: crate::machines::MachineClocks,
}
/// `ticks`: the animation time (`animation_ticks`; offscreen, the world's tick).
pub fn scene(&mut self, centre: DVec2, half_extent: DVec2, ticks: f64)
    -> (&[SpriteInstance], &[BoxInstance], Lighting);
```

**Steps:**
1. Add the field (`MachineClocks::default()` in `connect`) and the `ticks` parameter.
2. Next to the `lamps` map, build `machine_protos: HashMap<u32, (f32, bool)>`: for each entity
   prototype id whose `db.entities[name].working` is Some, `(w.base_speed, w.random_start)`.
3. In the entity loop (not for movers or the player), for an entity with `e.unit != 0` whose proto is
   in `machine_protos`:
   - `state = w.states.get(&e.unit).copied().unwrap_or(0)`.
   - `speed = w.speeds.get(&e.unit).copied().unwrap_or(base_speed) as f64`.
   - `machine = Some(self.machines.look(e.unit, state, speed, random_start, ticks))`.
   - Otherwise `machine = None`.
   - Pass it to `draw` as a new last-but-one parameter (before `boxes`), and set `placed.machine`.
     Belt caps keep `machine: None`. Movers and the player pass None.
   - `self.machines` is a field apart from those the `draw` closure borrows. If the borrow checker
     objects, compute each entity's look before calling `draw`, in the same loop.
4. After the loops: `self.machines.forget_older(ticks - 600.0)`.
5. `main.rs`: pass `ticks` to `scene`. `offscreen.rs`: pass `game.world.tick as f64` to both calls.
6. Remove the `#![allow(dead_code)]` line from `client/crates/app/src/machines.rs` only if clippy
   stays clean without it. It does once M3 and M4 are merged too, so on this branch leave it.

**Out of scope:** drawing (M4); the clocks' rules (M3); belts; other files.

**Acceptance:**
- fmt, clippy and tests clean.
- `cargo build --release` succeeds.
- `grep -n "fn scene" client/crates/app/src/game.rs` shows the `ticks: f64` parameter.

---

## S1: The capture mod's `machines` scene

**Goal:** `capture.py --scene machines` paints a block of working machines (kept working by the
capture mod), a row of the same machines idle, and a steam engine on its own network.

**Context:**
- Read `tools/capture/unleashed-capture/control.lua`: the header comment, `lamps_scene` (the pattern
  to follow: clearing, sand, `put`, the `electric-energy-interface` power source) and `scene`.
- Read `tools/capture/capture.py` (`--scene` choices) and `tools/capture/cases.json`.

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`,
`tools/capture/cases.json`.

**Steps:**
1. `machines_scene(msg, surface)`, centred on `cx, cy` (integers, from `msg.x`, `msg.y`):
   - Clear and sand the area `cx-26 .. cx+40` by `cy-16 .. cy+12`, as `lamps_scene` does.
   - Use `put` from `lamps_scene` (copy it locally).
   - Below, "3x3" entities go at `(x + 0.5, y + 0.5)` and "2x2" at `(x, y)`, for the `x, y` given.
   - `xs = {cx-18, cx-12, cx-6, cx, cx+6, cx+12}`.
   1. **Power:**
      - An `electric-energy-interface` at `(cx-20, cy-6)` with `power_production = 1e9` and
        `electric_buffer_size = 1e9`.
      - `substation`s at `(cx-12, cy-6)` and `(cx+4, cy-6)`.
   2. **Row A1** (`y = cy-10`), one per `xs` in order:
      - `assembling-machine-1` (3x3).
      - `assembling-machine-2` (3x3), with 2 `speed-module` in `get_module_inventory()`.
      - `assembling-machine-3` (3x3), plus a `beacon` (3x3) right above it at `(cx-6, cy-13)` holding
        2 `speed-module` (in `get_module_inventory()`).
      - `stone-furnace` (2x2).
      - `steel-furnace` (2x2).
      - `electric-furnace` (3x3).
      - Assemblers get `set_recipe("iron-gear-wheel")`.
   3. **Row A2** (`y = cy-2`), one per `xs` in order:
      - `lab` (3x3).
      - `electric-mining-drill` (3x3): create `iron-ore` (`amount = 100000`) on the 5x5 tiles
        `x-2..x+2`, `y-2..y+2` first (the tile centres, `+0.5`). Put an `infinity-chest` at the
        drill's `drop_position` with `remove_unfiltered_items = true`.
      - `burner-mining-drill` (2x2): ore on the tiles `x-1..x`, `y-1..y`, and an `infinity-chest`
        at its drop position, as for the electric drill.
      - `accumulator` (2x2).
      - `radar` (3x3).
      - `boiler` (3x3 rules, at `(x + 0.5, y)`, direction north).
   4. **Row B, idle** (`y = cy+8`), unpowered, nothing inserted, one per `xs` in order:
      `assembling-machine-1`, `assembling-machine-2`, `stone-furnace`, `electric-furnace`, `lab`,
      `electric-mining-drill`.
   5. **Steam engine on its own network:**
      - A `steam-engine` (direction north) at `(cx+30.5, cy-1.5)`.
      - A `small-electric-pole` at `(cx+33.5, cy-1.5)`.
      - An `electric-energy-interface` at `(cx+35, cy-2)` with `power_production = 0`,
        `power_usage = 15000` and `electric_buffer_size = 1e6` (a load, so the engine runs).
   6. Remember every Row A machine and the steam engine in `storage.machines` (a list of entities).
      Make sure research can run: when `game.forces.player.current_research` is nil, set
      `technologies["automation"].researched = false` and call `add_research("automation")`.
   7. Return `{t = "scene_done", id = msg.id, placed = placed, failed = failed}`.
2. Keeping them working: `script.on_nth_tick(60, keep_working)`. `keep_working` returns at once
   when `storage.machines` is nil. For each valid entity, each step inside `pcall`:
   - `assembling-machine`: `insert{name = "iron-plate", count = 20}`, then
     `get_output_inventory().clear()`.
   - `furnace`:
     - When `get_fuel_inventory()` isn't nil (a burner furnace), insert 5 `coal`.
     - Insert 20 `iron-ore`, then `get_output_inventory().clear()`.
   - `lab`: insert 10 `automation-science-pack`. Do the research step from step 1.6.
   - `mining-drill`: insert 5 `coal` (an electric drill refuses it, which is fine).
   - `boiler`: insert 5 `coal`, then `clear_fluid_inside()` and
     `insert_fluid{name = "water", amount = 200}`.
   - `generator`: `insert_fluid{name = "steam", amount = 200, temperature = 165}`.
3. Add `machines` to `scene`'s dispatch and to the header comment's list of scenes. Add it to
   `capture.py`'s `--scene` choices.
4. `cases.json`:
   - Add `{"name": "machines", "at": "80,-80"}` to `scenes`, last.
   - Add the cases
     `{"name": "machines", "at": "80,-80", "size": "1536x1152", "look": "machines working (top two rows) and idle (bottom row): animation speed, fire and glow, status lights, beacon and modules speed assemblers up"}`
     and
     `{"name": "steam-engine", "at": "112,-82", "size": "512x384", "look": "the steam engine runs"}`.

**Out of scope:** the client; other scenes.

**Acceptance:** `python3 -m py_compile tools/capture/capture.py`;
`python3 -c "import json; json.load(open('tools/capture/cases.json'))"`; `luac -p` on
`control.lua` if `luac` exists (`command -v luac luac5.2 luac5.4`), else say so in the report.
Running the scene in the game is the tester's job.

---

## BR1 (bridge repo): `u.sp`, crafting machines' live speed

**This brief is in `/home/jim/repos/Unleashed-Bridge`** (worktree from its `main`), not the client
repo. Its checks are `tools/run-tests.sh` instead of cargo.

**Goal:** the bridge tells the client each working crafting machine's current crafting speed
(modules, beacons and quality included), so the client animates it as fast as the game does.

**Context:**
- Read `mod/scripts/movers.lua`: `send_states` (around line 766) and `state_region` (around line
  902), where each found entity's `on` (its state) is worked out, and `lamp_change` as an example of
  a per-client side list.
- Read `mod/scripts/transport.lua` (`M.send_reliable`).
- Read `docs/PROTOCOL.md` ("Mod → client", the `st` row) and `PLAN.md` in the client repo
  ("Our code in our own files": new modules are `scripts/u2d_*.lua`, hook lines in upstream files are
  tagged `-- unleashed:`, our JSON types start with `u.`).
- Read `tests/world/01_world_belts_inserters.py` around line 1282 (the lamp tests: `spawn`, `tick`,
  `take`, `of_type`, `check`, `send`) and `tests/fake_factorio.lua` around line 2360 (the
  `writable` table).

**Files:** create `mod/scripts/u2d_speeds.lua` and `tests/world/10_u2d_speeds.py`; change
`mod/scripts/movers.lua` (hook lines only), `tests/fake_factorio.lua` (one key), `docs/PROTOCOL.md`
and `mod/changelog.txt`.

**Interfaces:**
```lua
-- mod/scripts/u2d_speeds.lua
local M = {}
--- Notes one found entity's state for this client (`s`, as movers.lua's), appending
--- `unit, speed in thousandths` to `out` when its speed should go to the client.
function M.note(s, e, unit, on, out) end
--- Sends `out` as one `u.sp` message, when it isn't empty.
function M.send(out) end
return M
```

**Steps:**
1. `u2d_speeds.lua`, with a header comment saying it is an unleashed-bridge addition and what `u.sp`
   is for:
   - Constants: `CRAFTING = { ["assembling-machine"] = true, ["furnace"] = true, ["rocket-silo"] = true }`,
     `CHECK_TICKS = 300` (how often a working machine's speed is read again) and
     `RESEND_TICKS = 1800` (how often an unchanged speed is sent again, for a resynced client).
   - `M.note(s, e, unit, on, out)`:
     1. `known = s.u2d_speed`, created as `{}` when nil.
     2. If `on ~= 1`: `known[unit] = nil` and return.
     3. If `not CRAFTING[e.type]`: return.
     4. `now = game.tick`, `k = known[unit]`. If `k` and `now - k.read < CHECK_TICKS`: return.
     5. `ok, v = pcall(function() return e.crafting_speed end)`. Return unless `ok` and `v` is a
        number.
     6. `milli = math.floor(v * 1000 + 0.5)`.
     7. If `not k` or `k.milli ~= milli` or `now - k.sent >= RESEND_TICKS`: append `unit, milli` to
        `out` and set `known[unit] = { milli = milli, read = now, sent = now }`. Else set
        `k.read = now`.
   - `M.send(out)`: when `#out > 0`, `transport.send_reliable({ t = "u.sp", l = out })`.
2. `movers.lua`, hook lines only, each ending with `-- unleashed: u.sp`:
   1. `local u2d_speeds = require("scripts.u2d_speeds")` with the other requires at the top.
   2. In `send_states` and in `state_region`: `local sp = {}` right after
      `local changes, lc, ao = {}, {}, {}`.
   3. In both loops: `u2d_speeds.note(s, e, unit, on, sp)` right after the `if SPLITTER_TYPES ...
      end` block that sets `on`.
   4. In both: `u2d_speeds.send(sp)` right after the `send_state_changes(...)` call at the end.
3. `tests/fake_factorio.lua`: add `crafting_speed = "harness"` to the `writable` table, so tests can
   set it.
4. `tests/world/10_u2d_speeds.py` (slices share one namespace and run in file order):
   1. Send a fresh hello first, as `lamp_colors` does (`send({"t": "hello", "v": 1, "sid": "s1", "w": 1})`).
   2. Spawn an `assembling-machine-1` near where slice 01 put the lamp (`14.5, 2.5`), e.g. at
      `18.5, 2.5`. Set `asm.status = g.defines.entity_status.working` and
      `asm.crafting_speed = 1.25`. `tick(120)` and collect `(unit, milli)` pairs from
      `of_type(take(), "u.sp")`.
   3. Check:
      - `(asm.unit_number, 1250)` is among them.
      - After `asm.crafting_speed = 2.0` and `tick(400)`: `(unit, 2000)` is sent.
      - With `status` set to `no_power` for 120 ticks and then `working` again (speed unchanged):
        it's sent again within 120 ticks.
      - An `electric-mining-drill` set working sends no `u.sp`.
   4. If the machine isn't reported at all (its `st` never comes), the focus has moved by this
      slice. Then put the same checks at the end of slice 01's lamp section instead, and say so in
      the report.
5. `docs/PROTOCOL.md`: add a section `## Unleashed additions` at the end. Its row for `u.sp`: `l`:
   `[unit, speed, ...]`, a working crafting machine's (assembling machine, furnace, rocket silo)
   current crafting speed in thousandths (`LuaEntity.crafting_speed`: modules, beacons and quality
   included). It's sent with the machine's first state of working, when it changes (read every 300
   ticks), and every 1,800 ticks while unchanged, for machines in the `st` square.
6. `mod/changelog.txt`: an entry in the file's own format: "Added `u.sp`: crafting machines' current
   crafting speed, so the client animates them at the game's speed."

**Out of scope:** binary frames for `u.sp` (JSON only); other entity types; anything else in
upstream files.

**Acceptance:** `tools/run-tests.sh`: every suite passes, the new checks included, in text and
`--binary` modes. Report the counts it prints.

---

## B1 (wave 2): Belts scroll

**Goal:** transport belts animate at their speed, every belt of a type in step (as in the game),
and stand still while switched off (state 5).

**Context:**
- Read `client/crates/assets/src/graphics.rs` (`EntityGraphics::resolve`'s belt branch,
  `EntityGraphics::from_prototype`, `Selector::frame`).
- Read `client/crates/app/src/game.rs` (`scene`'s `draw` closure, which sets belt pieces and caps,
  and the `lamps` map built before the graphics are borrowed).

The data: `transport-belt` prototypes have `speed` (tiles per tick: 0.03125, 0.0625, 0.09375) and
`animation_speed_coefficient` (32 in vanilla; Factorio's default is 1). Their
`belt_animation_set.animation_set.frame_count` is 16 or 32. The rule (plausible, not measured): the
belt advances `speed * animation_speed_coefficient` frames per tick, from the game tick.

**Files:** `client/crates/assets/src/graphics.rs`, `client/crates/app/src/game.rs`.

**Interfaces:**
```rust
// EntityGraphics
/// Transport belts: frames their animation advances per tick (`speed` x `animation_speed_coefficient`).
pub belt_frames_per_tick: Option<f32>,
/// Transport belts: their animation's frame count.
pub belt_frame_count: u32,
```

**Steps:**
1. In `EntityGraphics::from_prototype`, for `kind == "transport-belt"`:
   - `belt_frames_per_tick = Some(num(proto, "speed")? * num(proto, "animation_speed_coefficient").unwrap_or(1.0))`
     (None when `speed` is missing).
   - `belt_frame_count = frame_count(source).max(1)`.
   - For other kinds, None and 1.
2. In the belt branch of `resolve`, take the frame modulo the frame count:
   `LeafPick::Index(row * fc + sel.frame % fc)`, with `fc = frame_count(&self.source).max(1)`.
3. In `game.rs`, next to the `lamps` map, build `belt_rates: HashMap<u32, (f32, u32)>` (proto id →
   frames per tick, frame count) from the database.
4. In `draw`, for a transport belt: `frame = (ticks * rate).floor() as i64).rem_euclid(count)` as
   u32, or 0 when `w.states.get(&unit) == Some(&5)` (switched off). `draw` needs the unit: add it as
   a parameter (0 for movers and the player). Set `Selector::frame` through a new `Placed::frame: u32`
   (0 by default), which `Graphics::place` puts in its `Selector`. Its caps use the same frame.

**Out of scope:** splitters', undergrounds' and loaders' belts; belt items; other files.

**Acceptance:**
- In `graphics.rs`, a belt prototype test:
  - `"speed": 0.0625, "animation_speed_coefficient": 32` gives `belt_frames_per_tick == Some(2.0)`.
  - With a frame count of 16, the selectors with `frame: 3` and `frame: 19` resolve to the same rect.
- The existing belt tests still pass.
