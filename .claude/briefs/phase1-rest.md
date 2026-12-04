# Phase 1, the rest: task briefs

Everything Phase 1 still needs (PLAN.md, "Phase 1: the rest"). Branch `phase1` (from `main`) has the
scaffold every brief builds on (commit 0cb6b84):
- `client/crates/assets/src/graphics.rs`: `RenderLayer::Decorative` (after `Resource`; `decorative`,
  `ground-patch*` and the `optimized-decorative` type map to it) and `RenderLayer::Item` (after
  `TransportBeltEndings`; `item`), and
  `pub(crate) fn resolve_variation(v: &Value, variation: u32, out: &mut Vec<Layer>) -> bool`: the
  layers of one variation of any picture (a sheet with `variation_count`, a list of variations, or
  anything `resolve` takes). It carries `#[allow(dead_code)]` until A1 uses it.
- `client/crates/app/src/belt_sim.rs` and `client/crates/app/src/inserters.rs`: empty modules
  (`#![allow(dead_code)]`), declared in `main.rs`.

**What was decided (with the user, 2026-12-03):**
- **Items on belts come from the client's own belt simulation** (`bs`, hello `bs: 1`): lanes and items
  as the bridge reads them, moved on tick by tick by the belt rules, re-read when a drift check
  disagrees (`bre`). The display runs the simulation at the animation clock, so items are where the
  game has them at that tick.
- **Inserter hands are replayed from events** (`ie`, hello `ie: 1`): each swing starts at its pick or
  drop tick and moves at the prototype's rotation and extension speeds, round the inserter's base.
- **Smoke v1 is machine smoke only:** burner energy sources' `smoke` and generators' `smoke`, with
  each `trivial-smoke` prototype's own parameters. No event particles.
- **Decoratives** come from `dprotos`/`dec` (hello `dc: 1`, `dd: 96`), drawn at their tile with a
  stable per-position variation and jitter.
- **Additive layers** are drawn by day too, in the main sprite pass (premultiplied blending, alpha 0).
- **Machine statuses and modules** come from two new bridge messages, `u.ss` and `u.md` (BR1).
- Item pictures on belts: `pictures` at half their own scale, icons 0.5 tiles wide. The tester
  checks the size against the game.

**Order:**
- **Wave 1, all in parallel** (each on its own branch from `phase1`; BR1 in the bridge repo): P1, R1,
  A1, A2, A3, SM1, BS1, IE1, PS1, BR1, CS1. They touch different files, except one-line conflicts
  in `assets/src/lib.rs` (A1, SM1) that the planner resolves at merge.
- **Wave 2** (briefed once wave 1 is merged, against the merged code): W1 (the game takes in the new
  messages: decoratives, item names, `bs` into the belt sim, `ie` into the hands, `u.ss`, `u.md`, and
  sends `bre`), BS2 (splitters, holds, hints, stacks), SM2 (the smoke simulation).
- **Wave 3:** drawing: D1 decoratives, BI1 belt items, IH1 inserter hands with held items, SM3
  smoke, MV1 module visualisations and status lights, RD1 radar rotation.

Running cargo in a worktree: `export CARGO_TARGET_DIR=/home/jim/repos/Factorio-Unleashed/client/target`
first, so the build is shared and fast. Every client brief ends with `cargo fmt`,
`cargo clippy --workspace --all-targets` (no warnings) and `cargo test --workspace` in `client/`.

Positions: the bridge sends map positions in 1/256 tile (`FIXED_ONE`), and so do these briefs unless
they say "tiles".

---

## P1: Decoding the new streams, and asking for them

**Goal:** the protocol crate decodes `iprotos`, `dprotos`, `dec`, `ie`, `bs`, `u.ss` and `u.md`, asks
for decoratives, the belt simulation and inserter events in its hello, and can send `bre`.

**Context:** read `client/crates/protocol/src/messages.rs` in full (`ServerMsg`, `parse_value`,
`States::parse`, the `u.sp` arm and its test) and `client/crates/protocol/src/lib.rs` (`Command`,
`hello`, `command`). The binary decoder (`binary.rs`) already turns binary `bs` frames into the same
JSON value a text `bs` message has, so parse from the JSON value only. The bridge's spec is
`~/repos/Unleashed-Bridge/docs/PROTOCOL.md` (rows `iprotos`, `dprotos`, `dec`, `bs`, `ie`); don't
change the bridge.

**Files:** `client/crates/protocol/src/messages.rs`, `client/crates/protocol/src/lib.rs`.

**Interfaces** (all in `messages.rs`, `#[derive(Debug, Clone, Default, PartialEq)]` unless noted):
```rust
/// `iprotos` / `dprotos`: prototype ids and names, in parts.
pub struct NamedProtos { pub part: u32, pub parts: u32, pub list: Vec<(u32, String)> }

/// One decorative: its prototype id, the tile within its chunk (0-31) and its amount (1-255).
pub struct Decorative { pub id: u32, pub x: u8, pub y: u8, pub amount: u8 }
/// `dec`: a chunk's decoratives (part `part` of `parts`; the first part replaces the chunk's list).
pub struct DecorativesMsg { pub cx: i32, pub cy: i32, pub part: u32, pub parts: u32, pub list: Vec<Decorative> }

/// One `ie` record: `kind` 1 picked, 2 dropped, 3 status, 4 sync, 5 gone, 6 placed.
pub struct HandEvent {
    pub kind: u8,
    pub unit: u64,
    pub tick: u64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
    /// The hand's position, 1/256 tile.
    pub hand: [i64; 2],
    pub belt: u64,
}

/// `bs` `lm`: one lane's shape.
pub struct LaneMeta {
    pub key: i64,
    pub kind: u8,
    pub length: i32,
    pub step: i32,
    /// Line positions 0 (exit end), length / 2 and length (entry end) on the map.
    pub points: [[i64; 2]; 3],
    pub extra: i64,
    pub next: i64,
}
/// `bs` `sl`: one item of a lane read in full.
pub struct LaneItem { pub uid: u64, pub item: u32, pub pos: i32, pub stack: u8 }
pub struct LaneRead { pub key: i64, pub tick: u64, pub items: Vec<LaneItem> }
/// `bs` `ew`: a lane leading out, its front item and where it was at `tick`.
pub struct LaneWall { pub key: i64, pub tick: u64, pub uid: u64, pub pos: i32 }
/// `bs` `pc`: a drift check (front and back -1 when empty).
pub struct LaneCheck { pub key: i64, pub tick: u64, pub count: u32, pub front: i32, pub back: i32 }
/// `bs` `sx`: a splitter crossing hint.
pub struct SplitHint { pub unit: u64, pub side: u8, pub tick: u64, pub out: [u64; 2], pub inputs: [u64; 2] }
/// `bs`: one part of a belt simulation update.
pub struct BeltSimMsg {
    pub part: u32,
    pub parts: u32,
    /// `p`: ticks between updates.
    pub period: Option<u32>,
    /// `fx`, `fy`, `fr`: the simulated square's centre (1/256 tile) and half side (tiles).
    pub square: Option<([i64; 2], u32)>,
    pub meta: Vec<LaneMeta>,
    pub reads: Vec<LaneRead>,
    pub walls: Vec<LaneWall>,
    /// `sh`: (key, tick).
    pub holds: Vec<(i64, u64)>,
    pub checks: Vec<LaneCheck>,
    /// `pu`: (key, front uid, back uid).
    pub packed: Vec<(i64, u64, u64)>,
    /// `dl`.
    pub dropped: Vec<i64>,
    /// `of`: (belt unit, switched off).
    pub switched: Vec<(u64, bool)>,
    pub hints: Vec<SplitHint>,
}
```
New `ServerMsg` variants: `ItemProtos(NamedProtos)`, `DecorativeProtos(NamedProtos)`,
`Decoratives(DecorativesMsg)`, `HandEvents(Vec<HandEvent>)`, `BeltSim(BeltSimMsg)`,
`Statuses(Vec<(u64, u8)>)` (`u.ss`) and `Modules(Vec<(u64, Vec<u32>)>)` (`u.md`).

In `lib.rs`: `Command::Reread { keys: Vec<i64> }`, and `pub const DECORATIVE_DISTANCE: u32 = 96;`.

**Steps:**
1. Parse arms in `parse_value` (missing lists count as empty; a record with a non-integer field is
   skipped, as `u.sp` does with `filter_map`; integers read with `as_i64` and cast):
   - `iprotos`, `dprotos`: `part`, `parts` (default 1), `l`: `[[id, name, ...], ...]`: the first two
     fields; rows that aren't `[int, string, ...]` are skipped.
   - `dec`: `cx`, `cy` (required, `context` error as `ents`), `part`, `parts` (default 1), `l` flat in
     fours `[id, x, y, amount]`.
   - `ie`: `l` flat in nines `[kind, unit, tick, a, b, c, hand x, hand y, belt]` (`part`/`parts`
     ignored).
   - `bs`: `part`, `parts` (default 1), `p` (optional), `fx`, `fy`, `fr` (`square` is `Some` only
     when all three are there), then the lists:
     - `lm` flat in twelves: `[key, kind, length, step, x0, y0, xm, ym, x1, y1, extra, next]`:
       `points = [[x0, y0], [xm, ym], [x1, y1]]`.
     - `sl`: `[key, tick, n, then n x (uid, item, pos, stack)], key, ...`: walk it with an index;
       stop at the first record that runs past the end.
     - `ew` in fours, `sh` in twos, `pc` in fives, `pu` in threes, `dl` single, `of` in twos (`1` is
       off), `sx` in sevens `[unit, side, tick, out0, out1, in0, in1]`. `qu` is ignored.
   - `u.ss`: `l` flat in twos `[unit, status]`.
   - `u.md`: `l`: `[unit, n, item id x n, unit, n, ...]`, walked like `sl`.
2. `hello()` in `lib.rs` always adds `"dc": 1, "dd": DECORATIVE_DISTANCE, "bs": 1, "ie": 1`.
3. `command()`: `Command::Reread { keys }` sends `{"t": "bre", "l": [...]}`, in messages of at most
   512 keys each (several sends for more). Not remembered for resends (unlike `sub`).

**Out of scope:** the world and app crates (W1 takes the messages in); binary decoding; `bi`, `ih`,
`bfar`.

**Acceptance:** unit tests in `messages.rs` (parse with `parse_line`):
- `{"t":"iprotos","part":1,"parts":2,"l":[[3,"iron-plate"],[4,"rail","straight-rail"],["x"]]}` →
  `ItemProtos` with list `[(3,"iron-plate"),(4,"rail")]`, part 1, parts 2.
- `{"t":"dec","cx":-1,"cy":2,"l":[5,0,31,200,6,3,4,1]}` → two decoratives `{5,0,31,200}`,
  `{6,3,4,1}`, parts 1.
- `{"t":"ie","l":[1,77,1000,2,9,0,512,-256,33, 5,78,1001,0,0,0,0,0,0]}` → two events; the first
  `{kind 1, unit 77, tick 1000, a 2, b 9, c 0, hand [512,-256], belt 33}`.
- `{"t":"bs","k":50,"p":6,"fx":0,"fy":256,"fr":24,"lm":[81,1,256,8,0,128,128,128,256,128,0,0],
  "sl":[81,48,2,10,3,0,1,11,3,64,2, 82,49,0],"pc":[81,48,2,0,64],"dl":[90],"of":[10,1,11,0]}` →
  `square Some(([0,256],24))`, `period Some(6)`, one meta (key 81, points `[[0,128],[128,128],[256,128]]`),
  two reads (key 81 with items `{10,3,0,1}` and `{11,3,64,2}`; key 82 with none), one check
  `{81,48,2,0,64}`, dropped `[90]`, switched `[(10,true),(11,false)]`.
- `{"t":"u.ss","l":[7,3,8,1]}` → `Statuses([(7,3),(8,1)])`.
- `{"t":"u.md","l":[7,2,40,41,8,0]}` → `Modules([(7,[40,41]),(8,[])])`.
- In `lib.rs`, a test that `hello()`'s value has `dc` 1, `dd` 96, `bs` 1 and `ie` 1 (build the
  sender the way the existing code does; if `hello` can't be reached from a test without a socket,
  move the field-adding into a free function `fn hello_fields(m: &mut Value)` and test that).

---

## R1: Additive layers by day

**Goal:** layers marked `blend_mode: additive` (the boiler's fire glow, some working
visualisations) are drawn in daylight too, added onto the frame, not only into the night's light
buffer.

**Context:** read `client/crates/render/src/sprite.wgsl` (`fs_main`, `fs_light`),
`client/crates/render/src/sprite_pass.rs` (the flags, `SpriteInstance`, `new`'s `make_pipeline`
calls), and `client/crates/app/src/graphics.rs` (`layers`, `place`, `push_layer`, `push_frame`).

**Files:** `client/crates/render/src/sprite.wgsl`, `client/crates/render/src/sprite_pass.rs`,
`client/crates/render/src/lib.rs` (the re-export only), `client/crates/app/src/graphics.rs`.

**Interfaces:**
```rust
// sprite_pass.rs, beside the other flags; re-exported from lib.rs with them.
/// Added onto the frame (the layer's `blend_mode: additive`), not blended over it.
pub const SPRITE_ADDITIVE: u32 = 8;
```

**Steps:**
1. `sprite.wgsl`: add `const FLAG_ADDITIVE: u32 = 8u;` and a fragment entry point:
   ```wgsl
   // The frame's sprites, premultiplied: an additive sprite has alpha 0, so the blend adds it.
   @fragment
   fn fs_sprite(in: Out) -> @location(0) vec4<f32> {
       let t = masked_texel(in) * in.tint;
       let a = select(t.a, 0.0, (in.flags & FLAG_ADDITIVE) != 0u);
       return vec4<f32>(t.rgb * t.a, a);
   }
   ```
   Keep `fs_main` as it is (the effect-map pipeline still uses it).
2. `sprite_pass.rs`: the `"sprites"` pipeline uses `"fs_sprite"` and
   `wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING`. The other pipelines don't change.
3. `graphics.rs`:
   - `layers()`: keep additive layers: `out.retain(|l| l.kind != LayerKind::Light)`.
   - In `place`, the `replaced` list's filter likewise drops only `LayerKind::Light`.
   - `push_frame`: after a successful push, when `layer.additive` and the pushed sprite's flags are
     0 (not a shadow or light pass), set `SPRITE_ADDITIVE` on it
     (`out.last_mut().unwrap().1.flags |= SPRITE_ADDITIVE`). Put this in a small helper used by
     both of `push_frame`'s push attempts.
   - Working visualisations in `place`: draw `LayerKind::Glow` and `LayerKind::Normal` layers in the
     object pass whether additive or not (remove the two `if !layer.additive` guards; `push_frame`
     sets the flag). Keep the night light-pass push for glow layers as it is.

**Out of scope:** the shadow and light passes; terrain (it goes through the same pipeline; its
sprites have no additive flag, so it looks the same).

**Acceptance:**
- All existing tests pass; no new warnings.
- A unit test in `graphics.rs`'s tests for the helper: given an `out` with one pushed sprite of flags
  0 and an additive layer, the flag is set; with flags `SPRITE_SHADOW`, it isn't. (Make the helper a
  free function `fn mark_additive(layer: &Layer, out: &mut [(SortKey, SpriteInstance)])` if that
  makes it testable.)
- `cargo run --release -p unleashed -- --offline --offscreen /tmp/r1.png --size 256x256` still
  writes an image (the test grid).

---

## A1: Item graphics

**Goal:** the graphics database has every item's look on a belt or in a hand: its picture
variations (or its icon), and a module's tier and tints.

**Context:** read `client/crates/assets/src/lib.rs` (`GraphicsDb`, `from_dump`),
`client/crates/assets/src/graphics.rs` (`Layer`, `LayerKind`, `PIXELS_PER_TILE`, `colour`, `vec2`,
`resolve_variation`). In the data dump, an item is any prototype with a `stack_size` (types `item`,
`capsule`, `module`, `ammo`, `tool`, `rail-planner`, ...). An item has `pictures` (a list of
variations, or one picture), else `icons` (a list of `{icon, icon_size?, tint?}`), else `icon` with
`icon_size` (default 64). A module has `tier` and `beacon_tint: {primary, secondary, tertiary,
quaternary}` (colours, any may be missing) and `art_style`.

**Files:** create `client/crates/assets/src/items.rs`; change `client/crates/assets/src/lib.rs`
(module, re-export, field, loop) and `client/crates/assets/src/graphics.rs` (remove the scaffold's
`#[allow(dead_code)]` and its comment line on `resolve_variation`, nothing else).

**Interfaces:**
```rust
// items.rs
/// How wide an icon is drawn on a belt or in a hand, in tiles.
pub const ICON_TILES: f32 = 0.5;
/// Item `pictures` are drawn at this fraction of their own scale on belts.
pub const PICTURE_SCALE: f32 = 0.5;

/// A module's look in a machine's or beacon's module slots.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleLook {
    pub tier: u32,
    pub art_style: String,
    /// `beacon_tint` primary, secondary, tertiary, quaternary; white where missing.
    pub tints: [[f32; 4]; 4],
}

#[derive(Clone, Debug)]
pub struct ItemGraphics {
    /// One list of layers per picture variation (at least one).
    pub variations: Vec<Vec<Layer>>,
    pub module: Option<ModuleLook>,
}

impl ItemGraphics {
    /// None when the prototype has no `stack_size` or nothing drawable.
    pub fn from_prototype(proto: &Value) -> Option<Self>;
    /// The layers of variation `n` (taken modulo the count).
    pub fn variation(&self, n: u32) -> &[Layer];
}
```
`GraphicsDb` gets `pub items: HashMap<String, ItemGraphics>`, filled in `from_dump` from every
type's prototypes that have a `stack_size` (a loop of its own, before or after the entities loop).

**Steps:**
1. `from_prototype`:
   - Return None without `stack_size`.
   - `pictures`: if an array, each element is one variation: `resolve_variation(element, 0, &mut v)`.
     Otherwise one variation per index `0..variation_count` when the picture (or its `sheet`) has a
     `variation_count`, else just variation 0: `resolve_variation(pictures, k, &mut v)`. Variations
     that resolve to nothing are dropped. For every layer: `scale *= PICTURE_SCALE` and
     `shift[i] *= PICTURE_SCALE`.
   - Else `icons`: one variation whose layers are one per icon entry: rect `(icon file, 0, 0, size,
     size)` with `size = icon_size` (default 64), `scale = ICON_TILES * PIXELS_PER_TILE / size`,
     shift `[0, 0]`, `tint = colour(entry.get("tint"))`, kind Normal, the other flags false, `anim`
     None. (Mipmapped icons hold smaller copies to the right; the rect takes the full-size one.)
   - Else `icon`: one variation of one such layer (tint white).
   - None if `variations` is empty.
   - `module`: when `tier` is present: `tier` as u32, `art_style` (default `""`), tints from
     `beacon_tint` keys in order (`colour(...)` of each present key, else `[1.0; 4]`).
2. `variation(n)`: `&self.variations[n as usize % self.variations.len()]`.

**Out of scope:** drawing items (BI1, IH1); item outlines.

**Acceptance:** unit tests in `items.rs` with hand-made JSON:
- `{"stack_size":100,"icon":"__base__/graphics/icons/iron-plate.png"}` → one variation of one
  layer, rect 64x64 at (0,0), `size_tiles() == [0.5, 0.5]`.
- `icons` `[{"icon":"a.png","icon_size":32,"tint":[1,0,0,1]},{"icon":"b.png"}]` → one variation,
  two layers; the first's `size_tiles() == [0.5, 0.5]` and tint `[1,0,0,1]`.
- `pictures` as an array of two `{"filename":"x.png","size":64,"scale":0.5,"shift":[0.1,0]}` → two
  variations; each layer's `size_tiles() == [0.5, 0.5]` and shift `[0.05, 0]`.
- A module `{"stack_size":50,"icon":"m.png","tier":2,"art_style":"vanilla","beacon_tint":
  {"primary":[0.5,0.5,1,1]}}` → `ModuleLook { tier: 2, art_style: "vanilla", tints: [[0.5,0.5,1,1],
  [1;4], [1;4], [1;4]] }`.
- No `stack_size` → None.

---

## A2: Inserter swing data

**Goal:** an inserter's graphics carry what the hand replay needs: its drop position, rotation and
extension speeds, and the closed-hand pictures.

**Context:** read `client/crates/assets/src/graphics.rs`: `InserterArm` and its `from_prototype`.
Prototype keys: `insert_position` (like `pickup_position`), `rotation_speed` (turns per tick),
`extension_speed` (tiles per tick), `hand_closed_picture`, `hand_closed_shadow`.

**Files:** `client/crates/assets/src/graphics.rs` (only `InserterArm`, its `from_prototype` and new
tests).

**Interfaces:** `InserterArm` gains
```rust
    pub hand_closed: Layer,
    pub hand_closed_shadow: Option<Layer>,
    /// Where the hand drops, for a north-facing inserter (tiles from its position).
    pub drop: [f32; 2],
    /// Turns per tick.
    pub rotation_speed: f32,
    /// Tiles per tick.
    pub extension_speed: f32,
```

**Steps:**
1. In `from_prototype`: `hand_closed` from `hand_closed_picture`, falling back to the open hand's
   layer when missing; `hand_closed_shadow` from `hand_closed_shadow` (optional). `drop` from
   `insert_position` (required, like `pickup`). `rotation_speed` default 0.01, `extension_speed`
   default 0.03 when missing.

**Out of scope:** drawing (IH1).

**Acceptance:** a unit test building an `EntityGraphics` from a hand-made inserter prototype (type
`inserter`, `platform_picture` as a plain picture, the four hand pictures as plain pictures,
`pickup_position [0,-1]`, `insert_position [0,1.2]`, `rotation_speed 0.014`, `extension_speed
0.035`) → `inserter` is Some with `drop == [0.0, 1.2]`, `rotation_speed == 0.014`; without
`hand_closed_picture`, `hand_closed.rect == hand_open.rect`.

---

## A3: Module visualisations and status colours

**Goal:** a machine's working graphics carry its module slots' pictures and its full status colour
table, so module visuals and status lights can follow the bridge's modules and statuses.

**Context:** read `client/crates/assets/src/machines.rs` in full (`WorkingGraphics`,
`from_prototype`, how `status_working`/`status_idle` are read), and in `graphics.rs`:
`resolve_variation`, `RenderLayer` (its `parse` is private: add `pub(crate)` to it, the only change
there), `colour`. Prototype data (the beacon's, also assemblers' and drills' in Space Age):
```
graphics_set.module_visualisations: [ { art_style, use_for_empty_slots, tier_offset,
  slots: [ [ { has_empty_slot?, render_layer?, apply_module_tint?, pictures: {filename, width,
  height, line_length, variation_count, scale, shift, draw_as_light?} }, ... ] per slot ] } ]
graphics_set.status_colors: { working, idle, no_minable_resources, insufficient_input, full_output,
  disabled, no_power, low_power }   (each a colour)
```

**Files:** `client/crates/assets/src/machines.rs`, `client/crates/assets/src/graphics.rs` (the one
`pub(crate)`).

**Interfaces:**
```rust
/// The bridge's machine status codes (`u.ss`), in this order: 0 working, 1 idle, 2 no power,
/// 3 low power, 4 no fuel, 5 insufficient input, 6 full output, 7 no minable resources, 8 disabled.
pub const STATUS_COUNT: usize = 9;

/// One picture drawn in a module slot.
#[derive(Clone, Debug)]
pub struct ModulePart {
    pub has_empty_slot: bool,
    /// Which `beacon_tint` colour tints it (0 primary .. 3 quaternary); None: untinted.
    pub tint: Option<u8>,
    pub render_layer: Option<crate::RenderLayer>,
    /// One layer list per variation (index 0 .. variation_count).
    pub variations: Vec<Vec<Layer>>,
}

#[derive(Clone, Debug)]
pub struct ModuleVisuals {
    pub art_style: String,
    pub use_for_empty_slots: bool,
    pub tier_offset: i32,
    /// Per slot, its parts.
    pub slots: Vec<Vec<ModulePart>>,
}

impl ModulePart {
    /// The variation to draw for a module of `tier` (None: an empty slot), given the set's
    /// `tier_offset` and `use_for_empty_slots`. None when nothing is drawn.
    pub fn pick(&self, tier: Option<u32>, tier_offset: i32, use_for_empty_slots: bool) -> Option<&[Layer]>;
}
```
`WorkingGraphics` gains `pub modules: Vec<ModuleVisuals>` and
`pub status_colours: [Option<[f32; 4]>; STATUS_COUNT]` (indexed by the status code; from
`status_colors` keys `working, idle, no_power, low_power, no_fuel, insufficient_input, full_output,
no_minable_resources, disabled`; a missing key is None). Keep `status_working` and `status_idle` as
they are.

**Steps:**
1. Parse `graphics_set.module_visualisations` into `modules` (missing: empty).
   - `apply_module_tint`: `"primary"` 0, `"secondary"` 1, `"tertiary"` 2, `"quaternary"` 3, anything
     else (or missing) None.
   - `render_layer` through `RenderLayer::parse`.
   - `variations`: for `k in 0..variation_count` (default 1), `resolve_variation(&pictures, k, ...)`.
   - `tier_offset` default 0, `use_for_empty_slots` default false, `has_empty_slot` default false.
2. `pick`: with a module: index `tier + tier_offset - 1`, plus 1 when `has_empty_slot`; without
   (`tier` None): index 0 only when `has_empty_slot && use_for_empty_slots`, else None. An index
   below 0 or past the end gives None.
3. `status_colours` as above.
4. A machine with module visualisations but nothing else that makes `WorkingGraphics` must still get
   one: if `from_prototype` returns None today for a prototype with `module_visualisations`, make it
   return Some (with its other fields at their "nothing" values) — check how a beacon fares now and
   say in the report what you found.

**Out of scope:** drawing (MV1); module icons over the machine (`icons_positioning`).

**Acceptance:** unit tests with hand-made JSON:
- A part with `has_empty_slot: true`, 4 variations: `pick(Some(1), 0, true)` → variation 1;
  `pick(None, 0, true)` → variation 0; `pick(None, 0, false)` → None; `pick(Some(4), 0, true)` → None
  (index 4 is past the end).
- A part without `has_empty_slot`, 3 variations: `pick(Some(1), 0, true)` → variation 0;
  `pick(Some(3), 0, true)` → variation 2; `pick(None, 0, true)` → None.
- `status_colors {"working":[0,1,0,1],"no_power":[0,0,0,0]}` → `status_colours[0] == Some([0,1,0,1])`,
  `[2] == Some([0,0,0,0])`, `[1] == None`.

---

## SM1: Smoke data

**Goal:** the graphics database has each `trivial-smoke` prototype's look and behaviour, and each
entity's smoke sources.

**Context:** read `client/crates/assets/src/lib.rs` (`GraphicsDb`, `from_dump`) and
`client/crates/assets/src/graphics.rs` (`Layer`, `resolve`, `Selector`, `colour`, `vec2`, `num`,
`RenderLayer`; `resolve` and `num` are `pub(crate)`). Data:
```
trivial-smoke: { name, animation (any animation), duration, fade_in_duration?, fade_away_duration?,
  spread_duration?, start_scale?, end_scale?, color?, cyclic?, affected_by_wind?,
  movement_slow_down_factor?, render_layer? }
An entity's smoke sources: `energy_source.smoke` (burner and fluid energy sources) and a
generator's top-level `smoke`, each a list of
  { name, frequency, position?, north_position?, east_position?, south_position?, west_position?,
    deviation?, starting_vertical_speed?, starting_vertical_speed_deviation?,
    starting_frame_deviation?, height?, vertical_speed_slowdown? }
```

**Files:** create `client/crates/assets/src/smoke.rs`; change `client/crates/assets/src/lib.rs`
(module, re-exports, two fields, filling them).

**Interfaces:**
```rust
// smoke.rs
#[derive(Clone, Debug)]
pub struct SmokeLook {
    /// The animation's frames (one layer with `anim` frames, as resolved).
    pub layers: Vec<Layer>,
    pub duration: u32,
    pub fade_in: u32,
    pub fade_away: u32,
    pub spread: u32,
    pub start_scale: f32,
    pub end_scale: f32,
    pub colour: [f32; 4],
    pub cyclic: bool,
    pub affected_by_wind: bool,
    pub slow_down: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SmokeSource {
    pub name: String,
    /// Puffs per second (Factorio's `frequency`).
    pub frequency: f32,
    /// Where puffs start, by direction (north, east, south, west), tiles from the entity.
    pub positions: [[f32; 2]; 4],
    pub deviation: [f32; 2],
    pub vertical_speed: f32,
    pub vertical_speed_deviation: f32,
    pub frame_deviation: f32,
    pub height: f32,
    pub vertical_slowdown: f32,
}

impl SmokeLook { pub fn from_prototype(proto: &Value) -> Option<Self>; }
impl SmokeSource { pub fn from_value(v: &Value) -> Option<Self>; }
/// An entity prototype's smoke sources (energy source's and generator's), empty when none.
pub fn entity_smoke(proto: &Value) -> Vec<SmokeSource>;
```
`GraphicsDb` gains `pub smokes: HashMap<String, SmokeLook>` (from the `trivial-smoke` type) and
`pub entity_smoke: HashMap<String, Vec<SmokeSource>>` (entities with at least one source; fill it in
the entities loop, for every entity whether it has pictures or not).

**Steps:**
1. `SmokeLook::from_prototype`: layers from `resolve(&proto["animation"], Selector::default(), ..)`
   (None if empty). Defaults: `fade_in` 0, `fade_away` 0, `spread` 0, `start_scale` 1, `end_scale` 1,
   `colour` white (via `colour`), `cyclic` false, `affected_by_wind` true, `slow_down` 1.
   `duration` required (None without).
2. `SmokeSource::from_value`: `name` and `frequency` required. Positions: when `north_position` is
   present, each direction uses its own key, and a missing east/south/west is the north position
   turned clockwise (east `[-y, x]`, south `[-x, -y]`, west `[y, -x]` of north `[x, y]`). Otherwise
   all four are `position` (default `[0, 0]`), unturned. Defaults: `deviation [0, 0]`,
   `vertical_speed` 0 (`starting_vertical_speed`), `vertical_speed_deviation` 0, `frame_deviation` 0
   (`starting_frame_deviation`), `height` 0, `vertical_slowdown` 0.965.
3. `entity_smoke`: `energy_source.smoke` then `smoke`, each a list; invalid entries skipped.

**Out of scope:** simulating or drawing smoke (SM2, SM3).

**Acceptance:** unit tests with hand-made JSON:
- The boiler's source (`north_position [-1.1875,-1.484375]`, `south_position [1.203125,-1]`,
  `east_position [0.625,-2.1875]`, `west_position [-0.59375,-0.265625]`, `frequency 15`) → those four
  positions in order N, E, S, W.
- `{"name":"smoke","frequency":5,"north_position":[1,2]}` → positions `[[1,2],[-2,1],[-1,-2],[2,-1]]`.
- `{"name":"smoke","frequency":3,"deviation":[0.1,0.1]}` → all four positions `[0,0]`, deviation
  `[0.1,0.1]`, `vertical_slowdown` 0.965.
- `entity_smoke` of `{"energy_source":{"smoke":[{"name":"a","frequency":1}]},"smoke":[{"name":"b",
  "frequency":2}]}` → names `["a","b"]`.
- A `trivial-smoke` with `duration 600`, `start_scale 0.2`, `color {"r":0.4,"g":0.4,"b":0.4,"a":0.4}`
  and a one-file animation (`filename`, `width`, `height`, `frame_count 60`, `line_length 5`) →
  `duration 600`, `start_scale 0.2`, `colour [0.4;4]`, `end_scale 1`, one layer.

---

## BS1: The belt simulation core

**Goal:** `app/src/belt_sim.rs` holds belt lanes and their items and moves them on tick by tick:
along a lane, into the lane it feeds (by the bridge's `next`, or by geometry, including
side-loading), held at a wall where a lane leads out, stopped while switched off; it takes reads at
past or future ticks, and flags lanes whose drift checks disagree.

**Context:** read the bridge's `bs` row in `~/repos/Unleashed-Bridge/docs/PROTOCOL.md` for the
meaning of the fields (only the parts this brief names matter). Read the empty
`client/crates/app/src/belt_sim.rs` (keep its header and allow). This module is pure logic: no
protocol or render types; W1 feeds it.

**Files:** `client/crates/app/src/belt_sim.rs`.

**Interfaces:**
```rust
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// The least distance between two items on a lane, 1/256 tile.
pub const GAP: i32 = 64;
/// How far a lane's exit may be from another lane's entry to feed it, 1/256 tile.
const JOIN_ENTRY: f64 = 64.0;
/// How far a lane's exit may be from another lane's line to side-load onto it, 1/256 tile.
const JOIN_SIDE: f64 = 128.0;
/// Ticks of lane summaries kept for drift checks.
const HISTORY: usize = 120;
/// The most ticks one `advance_to` simulates; further back is skipped.
const MAX_CATCH_UP: u64 = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct LaneShape {
    pub key: i64,
    pub kind: u8,
    pub length: i32,
    pub step: i32,
    /// Line positions 0 (exit), length / 2 and length (entry), 1/256 tile.
    pub points: [[i64; 2]; 3],
    pub extra: i64,
    pub next: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimItem {
    pub uid: u64,
    pub item: u32,
    /// Line position, 1/256 tile (0 at the exit).
    pub pos: i32,
    pub stack: u8,
    /// Where it was a tick before (for drawing between ticks); its own `pos` after a jump.
    pub prev: i32,
}

/// A lane's count and front and back positions (-1, -1 when empty), as the bridge's drift checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary { pub count: u32, pub front: i32, pub back: i32 }

/// An item to draw: its map position (tiles), item id and stack size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnItem { pub pos: [f64; 2], pub item: u32, pub stack: u8 }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Join {
    /// Into the entry end of this lane.
    Back(i64),
    /// Onto this lane at this line position (side-loading).
    Side(i64, i32),
}

struct Lane {
    shape: LaneShape,
    /// Front first (smallest `pos` first).
    items: Vec<SimItem>,
    /// The front item stops here: 0, or the wall of a lane leading out.
    front_limit: i32,
    off: bool,
    join: Option<Join>,
    history: VecDeque<(u64, Summary)>,
}

enum Pending {
    Items(i64, Vec<SimItem>),
    Wall(i64, u64, i32),
    Check(i64, Summary),
}

#[derive(Default)]
pub struct BeltSim {
    lanes: HashMap<i64, Lane>,
    /// Lane keys in order (rebuilt when lanes come or go): the order lanes are stepped in.
    order: Vec<i64>,
    /// The tick the lanes' state is for; None before anything is known.
    tick: Option<u64>,
    pending: BTreeMap<u64, Vec<Pending>>,
    joins_dirty: bool,
    rereads: BTreeSet<i64>,
    /// Belt units switched off (`of`), applied to lanes that come later too.
    off_units: BTreeSet<u64>,
}

impl BeltSim {
    pub fn tick(&self) -> Option<u64>;
    /// Adds or replaces a lane's shape, keeping its items if it had any.
    pub fn set_shape(&mut self, shape: LaneShape);
    pub fn remove(&mut self, key: i64);
    /// The lane's items as the bridge read them on `tick`: (uid, item, pos, stack), front first.
    pub fn set_items(&mut self, key: i64, tick: u64, items: &[(u64, u32, i32, u8)]);
    /// A lane leading out: its front item `uid` was at `pos` on `tick` (`ew`).
    pub fn set_wall(&mut self, key: i64, tick: u64, uid: u64, pos: i32);
    /// A belt unit's lanes switched off (true) or on.
    pub fn set_off(&mut self, unit: u64, off: bool);
    /// A drift check (`pc`): asks for a re-read when it disagrees with the simulation at `tick`.
    pub fn check(&mut self, key: i64, tick: u64, summary: Summary);
    /// Simulates on to `tick` (nothing when already there or past).
    pub fn advance_to(&mut self, tick: u64);
    /// Lanes to re-read (`bre`), emptied.
    pub fn take_rereads(&mut self) -> Vec<i64>;
    /// Every item, `frac` (0..1) of the way from its previous position to its current one.
    pub fn items(&self, frac: f64, out: &mut Vec<DrawnItem>);
    pub fn lane_count(&self) -> usize;
    /// The items of one lane (for tests and debugging).
    pub fn lane_items(&self, key: i64) -> Option<&[SimItem]>;
}

/// A line position's place on the map (1/256 tile): along exit → middle for the first half,
/// middle → entry for the second.
pub fn lane_point(shape: &LaneShape, pos: f64) -> [f64; 2];
```

**Steps:**
1. `lane_point`: `half = length / 2` (as f64). If `pos <= half`: lerp `points[0]` → `points[1]` by
   `pos / half`; else lerp `points[1]` → `points[2]` by `(pos - half) / (length - half)`. A length
   of 0 gives `points[0]`. Clamp `pos` to `0..=length`.
2. A lane's unit is `key.div_euclid(8)`.
3. `set_shape`: insert or replace (keep `items`, `off`, `history` of an existing lane; a new lane has
   `front_limit` 0, `off = off_units.contains(unit)`); set `joins_dirty`; rebuild `order` (sorted
   keys) when the key is new. If `shape.next >= 0`, reset `front_limit` to 0 (no longer leading out).
4. `remove`: drop the lane, rebuild `order`, set `joins_dirty`.
5. `set_items(key, t, items)`: items become `SimItem`s with `prev = pos`, sorted by `pos`.
   - Unknown lane: ignore.
   - `self.tick` None: set it to `t`, then apply now.
   - `t <= tick`: apply now: replace the lane's items; when the lane's `shape.next < 0`,
     `front_limit` = the first item's `pos` (0 when empty); then step this lane alone
     `min(tick - t, MAX_CATCH_UP)` times (moving only, step 2a below: no joins).
   - `t > tick`: queue `Pending::Items` at `t`.
6. `set_wall(key, t, uid, pos)`: applied at `t` like `set_items` (now when `t <= tick`, else
   queued): set `front_limit = pos`, and the item with that `uid`, if any, to `pos` (prev too).
   When applied late (`t < tick`) nothing is stepped.
7. `set_off`: add/remove the unit in `off_units`; set `off` on every lane of that unit.
8. `check(key, t, s)`: when `t > tick` (or tick None) queue `Pending::Check`. Otherwise look up the
   lane's history entry for `t`: none (unknown lane, or too old): nothing. Found: it disagrees when
   the counts differ, or `|front - s.front| > 8`, or `|back - s.back| > 8`; then insert `key` into
   `rereads`.
9. `advance_to(t)`: if `tick` is None, set it to `t` and return. If `t <= tick`, return. If
   `t - tick > MAX_CATCH_UP`, set `tick = t - MAX_CATCH_UP` first. Then, when `joins_dirty`, work
   out joins (step 10). Then for each tick `tick+1 ..= t`: set `tick` to it, step every lane (step
   a then b, below), apply that tick's pending entries (and drop older ones still queued), then push
   each lane's summary for that tick onto its history (pop the front past `HISTORY` entries).
   a. **Move** (every lane in `order`, skipped when `off`): first set every item's `prev = pos`.
      Then for `i` in `0..n`: `limit = front_limit` for `i == 0`, else `items[i-1].pos + GAP`;
      `new = max(pos - step, limit)`; if `new < pos` then `pos = new`. (An item never moves back.)
   b. **Hand on** (every lane in `order`, skipped when `off` or `shape.next < 0` or no join): if the
      front item's `pos == 0`:
      - `Join::Back(k)`: target lane `k` (skip if gone). Room when it has no items or its last
        item's `pos <= length - GAP`. Then remove the item and push it at the back of `k` with
        `pos = prev = k.length`.
      - `Join::Side(k, p)`: room when no item of `k` has `|item.pos - p| < GAP`. Then remove it and
        insert it into `k` at `pos = prev = p`, keeping `k`'s items sorted.
10. Joins, for every lane A (in `order`):
    - `next > 0`: `Back(next)` if that lane exists, else None.
    - `next < 0`: None.
    - `next == 0`, and A's kind is not 4 or 5 (hidden underground lines and splitter inputs are
      left to BS2): the lanes B of another unit: first, the B (kind not 4) whose entry
      `points[2]` is nearest A's exit `points[0]`, if within `JOIN_ENTRY` → `Back(B)`. Else the B
      of kind 1 or 2 nearest A's exit by distance to its two segments (exit→middle,
      middle→entry), if within `JOIN_SIDE` → `Side(B, p)`, with `p` the line position of the
      nearest point on B (`pos = half * t` on the first segment, `half + (length - half) * t` on
      the second, `t` the projection fraction), rounded. Ties: the smaller key.
    - Clear `joins_dirty`. (A plain all-pairs search is fine; lanes number in the thousands at
      most. If it's simple to do, bucket lanes by the tile of their entry and line points.)
11. `items(frac, out)`: for each lane and item: `lane_point(shape, prev + (pos - prev) * frac)`,
    divided by 256 → `DrawnItem`.
12. A summary: `count = items.len()`, `front = items[0].pos`, `back = items.last().pos`, or
    `(0, -1, -1)` when empty.

**Out of scope:** splitters' crossing (kind 5 lanes, BS2), `sh` holds, `sx` hints, `pu` packed
checks, stacks' heights, anything about the protocol or drawing.

**Acceptance:** unit tests (keys: unit `u`, line `l` → `u * 8 + l`). Helper: a straight lane east
of length 256, step 8, from `x0` to `x0 + 256` at `y = 128`: entry `points[2] = [x0, 128]`, middle
`[x0 + 128, 128]`, exit `points[0] = [x0 + 256, 128]`, `next` as given.
- `lane_point` of that lane (x0 0) at 128 → `[128, 128]`; at 0 → `[256, 128]`; at 256 → `[0, 128]`.
- Moving: lane 9 (x0 0, next -1 is not wanted here: next 0, no other lanes), `set_items(9, 0,
  [(1, 5, 100, 1)])`, `advance_to(5)` → item at 60.
- Gap: items at 0 and 100, `advance_to(10)` from 0 → front 0, second 64.
- Back join: lane 9 (x0 0) and lane 17 (x0 256), both next 0. Item at 0 on lane 9 at tick 0,
  `advance_to(1)` → lane 9 empty, lane 17 has it at 256; `advance_to(2)` → at 248.
- No room: as above, but lane 17 also has an item at 210 at tick 0. On tick 1 it moves to 202
  first, which is past `256 - GAP = 192`, so the item on lane 9 stays at 0 after `advance_to(1)`.
- Leading out: lane 9 with `next -1`, items at 40 and 200 set at tick 0 → after `advance_to(100)`:
  40 and 104.
- Wall: then `set_wall(9, 100, uid of the first item, 20)` → front_limit 20; after `advance_to(110)`
  the first item is at 20, the second at 84.
- Side-loading: lane 9 east, `points[0] = [320, 128]` (x0 64), and lane 25 going south through
  x = 384: entry `[384, 0]`, middle `[384, 128]`, exit `[384, 256]`, length 256. Lane 9's item at 0
  at tick 0 → after `advance_to(1)` lane 25 has it at 128.
- Past read: sim at tick 10 (`advance_to(10)` after a first read at 0), `set_items(9, 5, [(1,5,100,1)])`
  → the item is at 60.
- Future read: sim at 10, `set_items(9, 12, [(2,5,200,1)])`, `advance_to(11)` → lane 9 still has
  its old items; `advance_to(12)` → exactly one item, at 200.
- Checks: after a read at tick 0 of one item at 100 and `advance_to(5)`: `check(9, 5, {1, 60, 60})`
  → `take_rereads()` is empty; `check(9, 5, {1, 80, 80})` → `[9]`; then empty again.
- Off: `set_off(1, true)` → lane 9's item doesn't move over `advance_to(+5)`; `set_off(1, false)`
  → it moves again.
- Drawing: one item with `prev` 100 and `pos` 92 on lane 9 (x0 0): `items(0.5)` → one item at
  `[(256 - 96) / 256, 0.5]`.
- Catch-up: `advance_to(10_000)` from 0 finishes, with `tick() == Some(10_000)`.

---

## IE1: Inserter hands from events

**Goal:** `app/src/inserters.rs` replays each inserter's hand from the bridge's events: where the
hand is at any (fractional) tick, and what it holds.

**Context:** read the bridge's `ie` row in `~/repos/Unleashed-Bridge/docs/PROTOCOL.md` (kinds,
fields). Read the empty `client/crates/app/src/inserters.rs` (keep its header and allow). Pure
logic, no protocol types: W1 converts the protocol's events into this module's `Event`.

**Files:** `client/crates/app/src/inserters.rs`.

**Interfaces:**
```rust
use std::collections::{HashMap, VecDeque};

/// The legs an arm keeps (older ones are dropped).
const MAX_LEGS: usize = 4;
/// Events an arm remembers, to skip the bridge's repeats.
const SEEN: usize = 16;
/// Swings within this of half a turn go the leg's own way round (radians).
const HALF_TURN_SLACK: f64 = 0.05;

/// One `ie` record, in tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// 1 picked, 2 dropped, 3 status, 4 sync, 5 gone, 6 placed.
    pub kind: u8,
    pub tick: u64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
    /// The hand's map position, tiles.
    pub hand: [f64; 2],
    pub belt: u64,
}

/// An inserter's fixed geometry and speeds, in map tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmSpec {
    pub base: [f64; 2],
    /// Where the hand picks up and drops, on the map.
    pub pickup: [f64; 2],
    pub drop: [f64; 2],
    /// Turns per tick.
    pub rotation_speed: f64,
    /// Tiles per tick.
    pub extension_speed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandLook {
    pub pos: [f64; 2],
    /// (item id, count) while holding something.
    pub held: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target { Pickup, Drop, Stay }

#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    start: u64,
    from: [f64; 2],
    to: Target,
    /// +1: the long way goes clockwise on screen; -1: anticlockwise.
    dir: f64,
    held: Option<(u32, u32)>,
}

#[derive(Default)]
struct Arm {
    legs: Vec<Leg>,
    seen: VecDeque<(u64, u8, i64)>,
    /// Whether the last pick came from a belt.
    from_belt: bool,
}

#[derive(Default)]
pub struct Hands { arms: HashMap<u64, Arm> }

impl Hands {
    pub fn apply(&mut self, unit: u64, e: &Event);
    pub fn forget(&mut self, unit: u64);
    /// The hand at tick `t`; None for an inserter no event has come for.
    pub fn hand(&self, unit: u64, spec: &ArmSpec, t: f64) -> Option<HandLook>;
    pub fn len(&self) -> usize;
}
```

**Steps:**
1. `apply`:
   - Kind 5 (gone): remove the arm; return. Kind 6 (placed) and unknown kinds: ignore.
   - Skip the event when `(tick, kind, a)` is in the arm's `seen`; else push it (pop the oldest past
     `SEEN`).
   - The leg in force at `tick`: the last leg with `start <= tick` (None if none).
   - Kind 1 (picked): `Leg { start: tick, from: hand, to: Drop, dir: 1.0, held: Some((b, a)) }`
     (`b` the item, `a` the count, as u32); `from_belt = belt != 0`.
   - Kind 2 (dropped): `Leg { start: tick, from: hand, to: Pickup, dir: if from_belt { -1.0 } else
     { 1.0 }, held: if a > 0 { Some((b, a)) } else { None } }`.
   - Kinds 3 and 4: `to` = `Stay` when kind 3 and `c` is not 0 (working) or 3 (filling); otherwise
     the leg in force's `to` (Pickup when none). `dir` = the leg in force's (1.0 when none). `held`
     as for kind 2.
   - Insert the new leg keeping `legs` sorted by `start` (a leg with the same start replaces the
     old one); drop the oldest past `MAX_LEGS`.
2. `hand(unit, spec, t)`: no arm or no legs → None. The leg: the last with `start as f64 <= t`, else
   the first leg (then use elapsed 0). `e = t - start` (≥ 0).
   - Target point: Pickup `spec.pickup`, Drop `spec.drop`, Stay the leg's `from`.
   - Polar about `spec.base`, angles by `atan2(dy, dx)` (y points down, so a growing angle turns
     clockwise on screen): `a0, r0` of `from`, `a1, r1` of the target.
   - `short` = `a1 - a0` wrapped into `(-π, π]`. If `|short| > π - HALF_TURN_SLACK`: `delta = dir *
     |short|`, else `delta = short`.
   - `a = a0 + delta.signum() * min(rotation_speed * 2π * e, |delta|)`;
     `r = r0 + (r1 - r0).signum() * min(extension_speed * e, |r1 - r0|)`.
   - `pos = base + r * (cos a, sin a)`; `held` from the leg.
3. `forget`, `len`: as named.

**Out of scope:** drawing (IH1); kind 6 hand-offs to the belt simulation; mid-swing `belt` 1 syncs
(treated as plain syncs).

**Acceptance:** unit tests with `spec = { base [0,0], pickup [0,-1], drop [0,1.2], rotation_speed
0.014, extension_speed 0.035 }`, `q = 0.25 / 0.014` (ticks for a quarter turn):
- No events → `hand(...)` is None.
- Picked at 100, hand `[0,-1]`, belt 0, a 1, b 7: at t 100 → `[0,-1]`, held `Some((7,1))`;
  at `100 + q` → `[1.2, 0]` (within 1e-6); at 200 (no drop applied yet) → `[0, 1.2]`.
- Then dropped at 140, hand `[0,1.2]`, a 0: at `140 + q` → `[-1.0, 0]` (clockwise on round:
  the pick was from a chest), held None.
- With the pick from a belt (belt 33) instead: at `140 + q` → `[1.0, 0]`.
- At t 50 (before the first event) → `[0,-1]`.
- The picked event applied three times → one leg (check through behaviour: a later drop still
  works, and `len()` is 1).
- Status at 150, c 2, hand `[0,1.2]` → at 300 still `[0,1.2]`.
- Gone → `hand` None and `len()` 0.

---

## PS1: Pan-smoothness check

**Goal:** a repeatable check that panning is smooth: the client writes every frame's timing and
camera step to a CSV while auto-panning, and `tools/capture/pan.py` runs it and reports pass/fail.

**Context:** read `client/crates/app/src/main.rs` (`USAGE`, `Options`, `parse_args`, `redraw`, the
`--auto-pan` option) and `client/crates/app/src/stats.rs` (`FrameStats::presented`,
`camera_step`, `skipped`). Read `tools/capture/look.py` for how the tools start the client (paths,
build, logging) and match its style.

**Files:** `client/crates/app/src/main.rs`, `client/crates/app/src/stats.rs`; create
`tools/capture/pan.py`.

**Interfaces:**
- New options: `--stats-csv PATH` (write one line per presented frame) and `--exit-after SECONDS`
  (quit cleanly that long after the window first draws).
- `stats.rs`: `pub struct FrameLog { file: std::io::BufWriter<std::fs::File> }` with
  `pub fn create(path: &Path) -> Result<Self>` (writes the header
  `t_ms,interval_ms,raw_step_px,snapped_step_px,skipped`) and
  `pub fn row(&mut self, t_ms: f64, interval_ms: f64, raw: f64, snapped: f64, skipped: u32)`.
  Flushed on drop.

**Steps:**
1. `redraw` writes a row per presented frame: time since the first frame (ms), the interval from
   `presented` (ms; 0 for the first), the raw and snapped camera steps this frame (px; 0 when not
   measured: zoom changed or first frame), and the frames skipped since the last row. Keep the
   numbers the same ones `FrameStats` already gets (call sites, not new measurements).
2. `--exit-after`: when the time since the first presented frame passes it, `event_loop.exit()`.
3. `pan.py` (argparse): `--speed PX_PER_SEC` (default 960), `--seconds` (default 20), `--warmup`
   (seconds left out at the start, default 3), `--offline` (pass through; default: connect to the
   bridge as look.py does), `--present-mode` (pass through), `--out DIR` (default
   `~/.cache/factorio-unleashed/pan/<timestamp>`). It builds the release client, runs it with
   `--auto-pan`, `--stats-csv`, `--exit-after`, waits, then reads the CSV (rows after the warmup) and
   reports in `report.md` and on stdout:
   - Frame interval: median, p99, max (ms); the refresh interval = the median; **hitches**: frames
     with interval > 1.5 x median, as a count and share.
   - Camera step: expected step = speed x median interval / 1000 px. **Step errors**: frames where
     `|snapped - expected| > 1.0` px, count and share; the mean and standard deviation of `snapped`.
   - **Verdict:** pass when hitches ≤ 0.5% and step errors ≤ 1%; else fail, naming which.
   Exit status 0 on pass, 1 on fail.

**Out of scope:** exact present times (`wp_presentation`), changing the camera.

**Acceptance:**
- `cargo run --release -p unleashed -- --offline --auto-pan 960 --stats-csv /tmp/ps1.csv
  --exit-after 3` exits by itself within ~5 s and the CSV has a header and >= 60 rows (needs a
  display; if there's none in your environment, say so in your report and check `--help` lists both
  options instead).
- `python3 -m py_compile tools/capture/pan.py`; `python3 tools/capture/pan.py --help` works.
- A unit test in `pan.py`-free form: put the report maths in a function
  `analyse(rows, speed, warmup_ms) -> dict` and add a `--self-test` flag that feeds it a synthetic
  list (60 rows at 16.67 ms with steps of 16.0 px, one row at 40 ms) and asserts hitches == 1 and
  step errors == 0 at speed 960; `python3 tools/capture/pan.py --self-test` prints `ok`.

---

## BR1 (bridge repo): `u.ss` statuses and `u.md` modules

**This brief is in `/home/jim/repos/Unleashed-Bridge`** (worktree from its `main`), not the client
repo. Its checks are `tools/run-tests.sh` instead of cargo.

**Goal:** the bridge tells the client each machine's status (for status lights) and the modules in
each machine's and beacon's module slots (for module visuals).

**Context:** follow `mod/scripts/u2d_speeds.lua` and its hooks in `mod/scripts/movers.lua` (the
lines tagged `-- unleashed: u.sp`, around 821, 859, 960, 989) exactly as the pattern, and its test
`tests/world/10_u2d_speeds.py`. Read `docs/PROTOCOL.md` (the `u.sp` row) and how `registry.item_id`
gives item ids (`mod/scripts/registry.lua`). The client repo's PLAN.md "Our code in our own files"
rules apply: new modules `scripts/u2d_*.lua`, hook lines tagged `-- unleashed:`.

**Files:** create `mod/scripts/u2d_status.lua`, `mod/scripts/u2d_modules.lua`,
`tests/world/11_u2d_status_modules.py`; change `mod/scripts/movers.lua` (tagged hook lines next to
the `u2d_speeds` ones), `tests/fake_factorio.lua` (only if a field the tests set isn't writable
yet: `status` already is), `docs/PROTOCOL.md` (two rows after `u.sp`), `mod/changelog.txt`.

**Interfaces:** each module as `u2d_speeds`: `M.note(s, e, unit, on, out)` and `M.send(out)`.

**Steps:**
1. `u2d_status.lua` (`u.ss`, `l: [unit, code, ...]`):
   - Codes: 0 working, 1 idle (any status not listed), 2 no_power, 3 low_power, 4 no_fuel,
     5 insufficient_input (also `no_ingredients`, `no_input_fluid`), 6 full_output
     (also `output_full`), 7 no_minable_resources, 8 disabled (also `disabled_by_control_behavior`,
     `disabled_by_script`, `marked_for_deconstruction`). Map from `defines.entity_status` names
     with a table built once (skip names this game version lacks).
   - For every noted entity whose `e.status` reads (pcall) and that has a `graphics_set` worth it:
     types `assembling-machine`, `furnace`, `mining-drill`, `lab`, `rocket-silo`, `beacon`,
     `radar`. Send `unit, code` when the code differs from the last sent for that unit, or
     `RESEND_TICKS = 1800` passed. Forget units whose `on` isn't known any more the way
     `u2d_speeds` forgets (`on ~= 1` there clears; here keep notes for both on and off, since an
     idle machine's status matters: only `e.valid == false` clears).
   - `M.send`: `transport.send_reliable({ t = "u.ss", l = out })` when not empty.
2. `u2d_modules.lua` (`u.md`, `l: [unit, n, item id x n, ...]`):
   - Types with a module inventory: read `e.get_module_inventory()` (pcall; nil → skip). The list
     is each slot in order, the item id of its module or 0 for an empty slot (so `n` is the slot
     count). Read again every `CHECK_TICKS = 300` per unit; send when the list differs from the
     last sent, or `RESEND_TICKS = 1800` passed.
   - `M.send` sends `{ t = "u.md", l = out }` reliably when not empty.
3. Hooks in `movers.lua` beside each `u2d_speeds.note`/`send` pair, tagged
   `-- unleashed: u.ss` / `-- unleashed: u.md`. If the `u2d_speeds.note` call sits inside a branch
   that only runs for working machines, put the new notes where every found entity passes
   (describe where in the report).
4. `docs/PROTOCOL.md`: rows for `u.ss` and `u.md` in "Mod → client", reliable, after `u.sp`, in the
   same style (the PROTOCOL checker reads that table).
5. `mod/changelog.txt`: one line each, as the `u.sp` entry.

**Out of scope:** the client.

**Acceptance:** `tests/world/11_u2d_status_modules.py` in the style of `10_u2d_speeds.py`:
- An assembler with `status = working` → `(unit, 0)` in `u.ss`; set to `no_power` → `(unit, 2)` sent
  within 120 ticks; unchanged for 400 ticks → no repeat in that window.
- A beacon with two speed modules (whatever the fake supports; if `get_module_inventory` isn't
  faked, add the least fake needed and say so) → `u.md` has `[unit, 2, id, id]`; remove one →
  `[unit, 2, id, 0]` sent again.
- `tools/run-tests.sh` passes in full, and `tools/protocol.py` (if the run doesn't include it)
  accepts the new rows.

---

## CS1: The capture mod's `logistics` scene

**Goal:** `capture.py --scene logistics` paints belts carrying items, fed and emptied by inserters,
with a splitter, an underground pair, side-loading and a turn, kept running by the capture mod.

**Context:** read `tools/capture/unleashed-capture/control.lua` (`machines_scene` for the pattern:
clearing, sand, `put`, power from an `electric-energy-interface`, `storage.machines`,
`keep_working`), `tools/capture/capture.py` (`--scene` choices) and `tools/capture/cases.json`.

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`,
`tools/capture/cases.json`.

**Steps:**
1. `logistics_scene(msg, surface)`, centred on `cx, cy` (integers from `msg.x`, `msg.y`). Clear and
   sand `cx-20 .. cx+20` by `cy-12 .. cy+12` as `machines_scene` does (entities but the character,
   decoratives). Power: an `electric-energy-interface` at `(cx-18, cy-10)` with
   `power_production = 1e9`, `electric_buffer_size = 1e9`, and `substation`s at `(cx-10, cy-6)`,
   `(cx+7, cy-4)`, `(cx-10, cy+10)`, `(cx+8, cy+6)`. Belt tiles go at `(x + 0.5, y + 0.5)`.
   1. **Main line** (`y = cy-8`, going east): an `iron-chest` at `(cx-16, cy-10)` with 3200
      `iron-plate`, an `inserter` at `(cx-16, cy-9)` that takes from the chest above and drops onto
      the belt below. Factorio 2.x inserters face the way they pick up from: create it with
      `direction = defines.direction.north`, and afterwards check `inserter.pickup_position.y <
      inserter.position.y`; if it isn't, destroy it and create it facing south. Do the same check
      for every inserter below (the pickup side named in each step),
      `transport-belt`s from `x = cx-16` to `cx-9`, an `underground-belt` pair (entrance `cx-8`
      type "input", exit `cx-5` type "output"), belts `cx-4 .. cx-1`, a `splitter` at `x = cx`
      spanning `y = cy-8 .. cy-7` (its position `(cx + 0.5, cy - 7)`, direction east), then two
      belt lines `cx+1 .. cx+10` at `y = cy-8` and `y = cy-7` (going east), each ending in a `fast-inserter`
      at `x = cx+11` (pickup west: the belt's last tile) dropping into a `wooden-chest` at `x = cx+12`.
   2. **Side-load:** an `iron-chest` at `(cx-3, cy-12)` with 3200 `copper-plate`, an `inserter` at
      `(cx-3, cy-11)` (pickup north) dropping onto a `transport-belt` going south at
      `(cx-3, cy-10)` and `(cx-3, cy-9)`, which runs into the side of the main line's belt at
      `(cx-3, cy-8)`.
   3. **A loop** (`fast-transport-belt`, clockwise): the rectangle whose corner tiles are
      `(cx-12, cy+2)`, `(cx-2, cy+2)`, `(cx-2, cy+6)`, `(cx-12, cy+6)`: the top side going east, the
      right side south, the bottom side west, the left side north (each corner tile takes the
      direction of the side it starts, so the turns form by themselves). An `iron-chest` at
      `(cx-7, cy-2)` with 1600 `iron-gear-wheel` and 800 `coal`, and a `long-handed-inserter` at
      `(cx-7, cy)` (pickup north, two tiles away) dropping two tiles south onto the loop's top side
      at `(cx-7, cy+2)`. A `bulk-inserter` at `(cx-7, cy+7)` (pickup north: the loop's bottom side)
      into a `wooden-chest` at `(cx-7, cy+8)`.
   4. **A turn on its own:** `transport-belt`s going east at `y = cy+4` for `x = cx+2 .. cx+5`, then
      going south at `x = cx+6` for `y = cy+4 .. cy+8` (the tile `(cx+6, cy+4)` faces south, so it
      turns). An `iron-chest` at `(cx+2, cy+2)` with 3200 `iron-plate` and an `inserter` at
      `(cx+2, cy+3)` (pickup north) feed it; an `inserter` at `(cx+6, cy+9)` (pickup north) empties it
      into a `wooden-chest` at `(cx+6, cy+10)`.
   5. Remember every chest that is filled and every chest that is emptied in `storage.logistics =
      {fill = {{entity, item, count}...}, empty = {entities}}`.
   6. Return `{t = "scene_done", id = msg.id, placed = placed, failed = failed}`.
   (Filled chests are `iron-chest`s, 32 slots: the counts fit, with 16 slots each for the loop
   chest's gears and coal. Emptied chests stay `wooden-chest`s.)
2. Keeping it running: extend `keep_working` (it runs every 60 ticks): for each `fill` entry top
   the chest up to its count (`insert` the difference), for each `empty` chest `clear()` its
   inventory. Return early when `storage.logistics` is nil as for machines.
3. `scene(msg)`: dispatch `"logistics"`. `capture.py`: add `logistics` to the `--scene` choices.
4. `cases.json`: the scene `{"name": "logistics", "at": "-60,-80"}` (after `machines`) and a case
   `{"name": "logistics", "at": "-60,-80", "size": "1536x1024", "look": "items move along belts at
   the game's speed and spacing; through the underground, splitter, turn and side-load; inserter
   hands swing and carry items"}`.

**Out of scope:** the client; other scenes.

**Acceptance:** `luac -p` (or `lua -e 'loadfile(...)'` if luac isn't installed) on control.lua
passes; `python3 -m py_compile tools/capture/capture.py`; `python3 -c "import json;
json.load(open('tools/capture/cases.json'))"`. The scene itself is checked by the tester afterwards.

---

# Wave 2

Branch from `phase1` after wave 1's merge. W1a, W1b, BS2 and SM2 run in parallel (different files).
The bridge's `u.ss`/`u.md` (BR1) needn't be merged for these: the protocol crate already decodes
them. **Use your own cargo target dir** (`export CARGO_TARGET_DIR=<your worktree>/target-own`): the
shared one served stale builds across worktrees in wave 1. Delete it before you finish.

## W1a: The world keeps item and decorative names, decoratives, statuses and modules

**Goal:** `World` takes in `iprotos`, `dprotos`, `dec`, `u.ss` and `u.md`.

**Context:** `client/crates/world/src/lib.rs` (`World`, `apply`, `clear_world`, the tests) and the
new `ServerMsg` variants and types in `client/crates/protocol/src/messages.rs` (`NamedProtos`,
`DecorativesMsg`, `Decorative`, `Statuses`, `Modules`).

**Files:** `client/crates/world/src/lib.rs` only.

**Interfaces:** new `World` fields:
```rust
    /// Item prototype names by id (`iprotos`).
    pub item_protos: HashMap<u32, String>,
    /// Decorative prototype names by id (`dprotos`).
    pub decorative_protos: HashMap<u32, String>,
    /// Each chunk's decoratives (`dec`), by chunk.
    pub decoratives: HashMap<(i32, i32), Vec<unleashed_protocol::Decorative>>,
    /// Machine statuses by unit number (`u.ss`: 0 working, 1 idle, 2 no power, ...).
    pub statuses: HashMap<u64, u8>,
    /// The modules in each machine's slots by unit number (`u.md`: item ids, 0 an empty slot).
    pub modules: HashMap<u64, Vec<u32>>,
```

**Steps:**
1. `apply`: `ItemProtos` / `DecorativeProtos` insert their pairs. `Decoratives`: part 1 replaces
   the chunk's list, later parts append. `Statuses` and `Modules` insert/replace per unit. Remove
   those five from the ignore arm (leave `HandEvents`, `BeltSim` and `Other` there: the app takes
   those).
2. `Welcome` also clears `item_protos` and `decorative_protos`. `clear_world` also clears
   `decoratives`, `statuses` and `modules`.

**Acceptance:** tests: two `dec` parts for one chunk → 3 decoratives (2 + 1), then a new part 1 →
only its own; `u.ss` then a newer `u.ss` for the same unit → the newer status; `iprotos` → names by
id; a `Welcome` empties item names, decoratives, statuses and modules.

---

## W1b: The game runs the belt simulation and the inserter hands

**Goal:** `Game` feeds `bs` into a `BeltSim` and `ie` into `Hands`, advances the simulation with the
animation clock, and sends the simulation's re-reads to the bridge.

**Context:** `client/crates/app/src/game.rs` (`Game`, `connect`, `update`, `scene`),
`client/crates/app/src/belt_sim.rs` (the public API: `set_shape`, `remove`, `set_off`,
`set_items`, `set_wall`, `check`, `advance_to`, `take_rereads`, `LaneShape`, `Summary`),
`client/crates/app/src/inserters.rs` (`Hands::apply`, `Event`), and in
`client/crates/protocol/src/messages.rs`: `BeltSimMsg` (held as `ServerMsg::BeltSim(Box<..>)`),
`HandEvent`; `Command::Reread` in `protocol/src/lib.rs`.

**Files:** `client/crates/app/src/game.rs` only.

**Interfaces:** new `Game` fields `pub belt_sim: crate::belt_sim::BeltSim` and
`pub hands: crate::inserters::Hands`, and
```rust
/// The belt simulation's tick for animation time `ticks`, and how far between its previous tick
/// and it the frame is (for `BeltSim::items`): the state after tick `floor(ticks) + 1`, `frac` of
/// the way from the tick before.
pub fn belt_time(ticks: f64) -> (u64, f64);
```

**Steps:**
1. `update()`, for each message (after `self.world.apply`):
   - `Welcome`: `self.belt_sim = Default::default(); self.hands = Default::default();`
   - `BeltSim(b)`: in this order: each `meta` → `set_shape(LaneShape { key, kind, length, step,
     points, extra, next })`; each `dropped` → `remove`; each `switched` → `set_off(unit, off)`;
     each `reads` → `set_items(key, tick, &items)` (items as `(uid, item, pos, stack)` tuples);
     each `walls` → `set_wall`; each `checks` → `check(key, tick, Summary { count, front, back })`.
     Leave `holds`, `hints` and `packed` (BS2 adds them).
   - `HandEvents(list)`: each → `self.hands.apply(e.unit, &Event { kind, tick, a, b, c, hand:
     [hand[0] as f64 / 256.0, hand[1] as f64 / 256.0], belt })`.
2. `scene()`, before drawing (the belt items are drawn in wave 3): `let (t, _) = belt_time(ticks);
   self.belt_sim.advance_to(t);` then `let keys = self.belt_sim.take_rereads();` and when not
   empty `self.conn.send(Command::Reread { keys })` with a `log::debug!` of how many.
3. `belt_time(ticks)`: `(ticks.floor().max(0.0) as u64 + 1, ticks - ticks.floor())`.
4. Log at debug level, on each `bs` message with `meta` in it, `"bs: {} lanes"` with
   `belt_sim.lane_count()`.

**Out of scope:** drawing (wave 3); BS2's messages.

**Acceptance:** a unit test for `belt_time`: `1000.25` → `(1001, 0.25)`; `0.0` → `(1, 0.0)`. The
rest is wiring, checked in wave 3 with the game.

---

## BS2: Splitters, holds, hints and packed checks in the belt simulation

**Goal:** items cross splitters (by input and output priority, filter, or alternating), lanes the
bridge says are held don't cross until read again, crossing hints steer items, and packed-lane
checks compare item ids.

**Context:** read `client/crates/app/src/belt_sim.rs` in full (as merged: `Join`, `hand_on`,
`step`, `compare`, `restate`, `Pending`, the history), and the `bs` row of
`~/repos/Unleashed-Bridge/docs/PROTOCOL.md` for `lm` kinds 5 and 6, `extra`, `sh`, `sx`, `pu`.

**Files:** `client/crates/app/src/belt_sim.rs` only.

**Splitter lanes** (from a lane's key: `unit = key / 8`, `line = key % 8`; `line` 1-8):
- A **splitter** has inputs (kind 5) on lines 1-4 and outputs (kind 6) on lines 5-8. Side
  `s = (line - 1) % 2` (lines 1, 3, 5, 7 are side 0). Half `h`: inputs 1-2 half 0, 3-4 half 1;
  outputs 5-6 half 0, 7-8 half 1. The output for side `s`, half `h` is line `5 + 2h + s`.
- A **lane splitter** (its unit has no lane on lines 5-8) has inputs on lines 1-2 and outputs on
  lines 3-4 (kind 6), one half: side `s = line - 1` for inputs, the output for side `s` is line
  `3 + s`.
- `extra` (any of the unit's lanes): input priority `extra % 3`, output priority `(extra / 3) % 3`
  (0 none, 1 left = half 0, 2 right = half 1), filter item `extra / 9` (0 none).

**Interfaces:**
```rust
impl BeltSim {
    /// `sh`: the lane (a splitter's input) is held as its last read had it: its items don't cross
    /// until its next read is applied.
    pub fn set_hold(&mut self, key: i64);
    /// `sx`: on `tick`, splitter `unit`'s side `side` had item `out[0]` on its half 0 output and
    /// `out[1]` on its half 1 output (0: none).
    pub fn hint(&mut self, unit: u64, side: u8, tick: u64, out: [u64; 2]);
    /// `pu`: a packed lane's front and back item ids on `tick`; asks for a re-read when they differ.
    pub fn check_packed(&mut self, key: i64, tick: u64, front_uid: u64, back_uid: u64);
}
```
New `Join::Split { unit: u64, side: u8, half: u8 }` for kind 5 lanes (set in `join_for`, instead
of nothing). `Lane` gains `held: bool`. `BeltSim` gains `toggle: HashMap<(u64, u8), u8>` (the
half a side tries first) and `hinted: HashMap<u64, (u8, u64)>` (item uid → (half, tick)).
History entries gain the front and back items' uids (0 when empty): `(u64, Summary, u64, u64)`.
`Pending` gains `Packed(i64, u64, u64)`.

**Steps:**
1. `join_for`: a kind 5 lane gets `Split` with its unit, side and half (lane splitter: half 0).
2. `hand_on`: handle `Split` lanes in a pass of their own **before** the others, ordered by
   `(unit, side)` and, within a side, the priority input half first (input priority 1 → half 0
   first, 2 → half 1 first, 0 → half 0 first). For each such lane whose front item is at 0 and
   that isn't `held` or `off`:
   - Candidate halves, in order:
     - the item's uid is in `hinted` → only that half;
     - else a filter is set: the item matches → only the output-priority half (half 0 when the
       priority is 0); it doesn't → only the other half;
     - else an output priority is set → that half, then the other;
     - else (alternating) → `toggle[(unit, side)]` (default 0), then the other.
     For a lane splitter, only half 0 exists: drop half 1 from the list.
   - Take the first candidate whose output lane exists and has room at its back (as `Back` joins:
     no item past `length - GAP`), move the item there at `pos = prev = length`. When alternating,
     set `toggle[(unit, side)]` to the other half from the one used. Remove a used `hinted` entry.
3. `set_hold`: sets `held`; `apply_read` (any read of that lane) clears it.
4. `hint`: insert `(out[0] → (0, tick))` and `(out[1] → (1, tick))` for non-zero ids.
   `advance_to` drops `hinted` entries older than 600 ticks before the current tick.
5. `check_packed`: like `check` (queued when ahead; compared against the history entry for `tick`
   otherwise): a re-read when the entry's front or back uid differs.
6. Every history push (in `step` and `restate`) records the uids too.

**Out of scope:** the `sx` inputs (`in0`, `in1`); `/f3d-bs crossings game`; quality; stack heights.

**Acceptance:** tests with a splitter (unit 10) going east: input lanes 81 (line 1), 83 (line 3),
output lanes 85 (line 5), 87 (line 7), each a straight lane of length 128, step 8, joins worked out
from kinds; items placed at pos 0 on the inputs:
- Alternating: three items one after another on lane 81 (each reaching 0 on successive hand-ons:
  put one at 0, advance, put the next at 0, ...) go to 85, 87, 85.
- Output priority left (`extra = 3`): an item goes to 85; when 85 has no room (an item at its
  back past `128 - GAP`), the next one goes to 87.
- Filter (`extra = 9 * 7 + 3 * 1`, item 7 to the left): item 7 goes to 85, item 8 to 87; with 87
  full, item 8 waits.
- Held: `set_hold(81)` → the front item stays at 0 over 5 ticks; a new read of 81 → it crosses.
- Hint: `hint(10, 0, t, [0, 55])` → item 55 at the front of 81 goes to 87 even when the toggle says
  85.
- Lane splitter (unit 11, inputs 89, 90 kind 5, outputs 91, 92 kind 6): an item on 89 goes to 91,
  one on 90 to 92.
- Packed check: matching uids → no re-read; a different front uid → re-read.

---

## SM2: The smoke simulation

**Goal:** `app/src/smoke.rs` turns smoke emitters into puffs that rise, drift, grow and fade by
their `trivial-smoke` prototype, deterministically for a given tick.

**Context:** `client/crates/assets/src/smoke.rs` (`SmokeLook`, `SmokeSource`, merged). Pure logic;
SM3 builds emitters from working machines and draws the puffs.

**Files:** create `client/crates/app/src/smoke.rs`; `client/crates/app/src/main.rs` (`mod smoke;`).
Start the module with `#![allow(dead_code)]` and a comment that SM3 uses it.

**Interfaces:**
```rust
use std::collections::HashMap;
use std::sync::Arc;
use unleashed_assets::SmokeLook;

/// The most puffs alive at once; emitters skip spawning beyond it.
pub const MAX_PUFFS: usize = 4096;
/// Wind drift for smoke `affected_by_wind`, tiles per tick (east). Tuned against captures.
pub const WIND: [f64; 2] = [0.005, 0.0];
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
    pub frequency: f64,
    pub deviation: [f64; 2],
    pub vertical_speed: f64,
    pub vertical_speed_deviation: f64,
    pub frame_deviation: f64,
    pub height: f64,
    pub vertical_slowdown: f64,
}

#[derive(Clone, Debug)]
struct Puff {
    smoke: Arc<str>,
    pos: [f64; 2],
    prev: [f64; 2],
    height: f64,
    prev_height: f64,
    vz: f64,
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

#[derive(Default)]
pub struct Smoke {
    puffs: Vec<Puff>,
    /// Puffs owed per emitter id (fractional).
    owed: HashMap<u64, f64>,
    tick: Option<u64>,
}

impl Smoke {
    /// Simulates to `tick`, emitting from `emitters` on every tick in between.
    pub fn advance_to(&mut self, tick: u64, emitters: &[Emitter], looks: &HashMap<String, SmokeLook>);
    /// Every puff, `frac` of the way from its previous tick.
    pub fn puffs(&self, frac: f64, looks: &HashMap<String, SmokeLook>, out: &mut Vec<DrawnPuff>);
    pub fn len(&self) -> usize;
}

/// A number in [0, 1) from three integers (splitmix64 of their mix).
fn random(a: u64, b: u64, c: u64) -> f64;
```

**Steps:**
1. `random`: `x = a ^ b.wrapping_mul(0x9E3779B97F4A7C15) ^ c.wrapping_mul(0xC2B2AE3D27D4EB4F)`, then
   splitmix64 (`x += 0x9E3779B97F4A7C15; z = x; z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9; z = (z ^ (z
   >> 27)) * 0x94D049BB133111EB; z ^ (z >> 31)`, all wrapping), and `(z >> 11) as f64 / 2^53`.
2. `advance_to(t, ...)`: tick None → set to `t`, return. `t <= tick` → return. Further than
   `MAX_CATCH_UP` → jump to `t - MAX_CATCH_UP`. Then for each tick `n` up to `t`:
   a. **Step puffs:** for each: `prev = pos`, `prev_height = height`, `age += 1`; if its look is
      `affected_by_wind`, `pos += WIND`; `height += vz`; `vz *= vertical_slowdown` (from the
      emitter, stored on the puff at spawn: add a `slowdown: f64` field); then drop puffs with
      `age >= duration`.
   b. **Emit:** drop `owed` entries for ids not in `emitters`. For each emitter (skipped when its
      `smoke` has no look): a new id starts with `owed = random(id, 0, 1)` (so sources don't puff in
      step); `owed += frequency / 60`; while `owed >= 1` and fewer than `MAX_PUFFS` puffs: spawn
      with `k` counting spawns this tick, `r(i) = random(id, n, k * 8 + i)`:
      `pos = at + [deviation[0] * (2 r(0) - 1), deviation[1] * (2 r(1) - 1)]`, `prev = pos`,
      `height = prev_height = emitter.height`, `vz = vertical_speed + vertical_speed_deviation *
      (2 r(2) - 1)`, `age 0`, `duration` from the look, `frame0 = frame_deviation * r(3)`; `owed -= 1`.
3. `puffs(frac, ...)`: for each puff with a look: `a = (age - 1 + frac).max(0)` (capped at duration; frac 0 is the previous tick, 1 the current one);
   position `lerp(prev, pos, frac)` with y minus `lerp(prev_height, height, frac)`; `scale =
   start + (end - start) * min(a / spread, 1)` (spread 0 → end scale); `opacity = fade_in_factor *
   fade_away_factor` with `fade_in_factor = min(a / fade_in, 1)` (1 when fade_in is 0) and
   `fade_away_factor = min((duration - a) / fade_away, 1)` (1 when fade_away is 0), clamped 0..1;
   `progress = a + frame0`.

**Acceptance:** tests with a hand-made `SmokeLook` ("s": duration 100, fade_in 10, fade_away 50,
spread 100, start 0.2, end 1.0, affected_by_wind true, one placeholder layer) and an emitter of
frequency 60 (one puff a tick), no deviations, vertical speed 0.1, slowdown 1.0, height 0, at
`[0, 0]`:
- `advance_to(0)` then `advance_to(10)` → 10 puffs (`len()`; the first tick's `owed` may round to
  one more or less: assert 9..=11).
- After 200 ticks, at most 100 + 1 alive (they expire at age 100).
- One puff (frequency so low that exactly one spawned: test by emitting with frequency 60 for a
  single tick, then an empty emitter list): at age 10, `puffs(1.0)`: scale `0.2 + 0.8 * 0.1 =
  0.28`, opacity 1.0 (fade_in reached, fade_away (100-10)/50 capped 1), position `[0.05, -1.0]`
  (wind 0.005 x 10; height 0.1 x 10).
- At age 75 its opacity is `(100 - 75) / 50 = 0.5`.
- Determinism: two `Smoke`s fed the same calls give equal `puffs` output.
- `MAX_PUFFS` holds with a huge frequency.
- `random` stays in [0, 1) over 10,000 inputs.

---

# Wave 3: drawing

Branch from `phase1` after wave 2's merge. The scaffold (commit "Wave 3 scaffold") gave `Placed`
(`client/crates/app/src/graphics.rs`) five fields every brief here fills: `status`, `modules`,
`orientation`, `hand`, `held_item`, all None/empty in the one place `Placed` is built
(`Game::scene`'s `draw` closure, `client/crates/app/src/game.rs`). Leave the struct's
`#[allow(dead_code)]` alone (the planner removes it).

**Order:** D1, BI1, SM3, MV1 and RD1 in parallel (they touch the same two files in different
places; the planner merges); IH1 after BI1 is merged (it uses BI1's `place_item`). **Use your own
cargo target dir** (`<worktree>/target-own`, deleted before you finish).

Common context for all: read `Game::scene` in `game.rs` in full (the per-prototype tables built
before the `draw` closure, `let mut graphics = ...`, the `draw` closure, the entity loop, movers,
the player, wires, the sort) and `Graphics::place`, `push_layer`, `push_frame` in `graphics.rs`.
`SortKey` is `(pass, RenderLayer, row, column, index)`: pass 0 ground, 1 shadows, 2 objects, 3
lights (night only); row and column in 1/256 tiles.

## D1: Decoratives

**Goal:** the world's decoratives are drawn at their tiles, with a stable variation and a small
jitter per tile.

**Files:** `client/crates/app/src/game.rs`.

**Interfaces:**
```rust
/// Where a decorative on tile (`tx`, `ty`) is drawn (1/256 tiles, the tile's centre moved up to
/// 0.3 tiles each way) and its picture variation (0..60), stable per tile.
fn decorative_spot(tx: i64, ty: i64) -> (i64, i64, u32);
```

**Steps:**
1. `decorative_spot`: `h = position_variation(tx, ty)`; `jx = ((h & 0xff) as i64 - 128) * 77 / 128`,
   `jy = (((h >> 8) & 0xff) as i64 - 128) * 77 / 128`; position `(tx * 256 + 128 + jx, ty * 256 +
   128 + jy)`; variation `(h >> 16) % 60` (60 suits the usual counts of 12, 15, 20 and 30, and
   keeps the picture cache small).
2. In `scene`, right after `let mut graphics = ...` and before the `draw` closure: when
   `graphics` is Some, for every chunk in `lo..=hi` (as the entity loop) and each of its
   decoratives in `w.decoratives`: the name from `w.decorative_protos` (skip unknown ids), the tile
   `(cx * 32 + x, cy * 32 + y)`, `decorative_spot`, and
   `g.place(&Placed { name, x, y, dir16: 0, variation, belt: BeltShape::Straight, frame: 0, lit: None,
   machine: None, status: None, modules: &[], orientation: None, hand: None, held_item: None },
   &mut self.sorted)`. No box when it isn't drawn. (Decoratives are in the graphics database's
   entities already, with their `Decorative`/`Decals` render layer, so `place` draws them on the
   ground pass.)

**Acceptance:** a test of `decorative_spot`: for 1000 tiles, the position is within ±77 of the
tile's centre on each axis, the variation is below 60, and the same tile gives the same result.

## BI1: Items on belts

**Goal:** the belt simulation's items are drawn on the belts, with their pictures or icons.

**Files:** `client/crates/app/src/belt_sim.rs` (`DrawnItem` gains `pub uid: u64`, filled in
`items`), `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`.

**Interfaces:**
```rust
// graphics.rs
impl Graphics {
    /// Adds an item's picture (variation `variation`) centred on `centre` (tiles), with sort keys
    /// `key` whose last part counts up from `key.4` for its layers. False when it has no picture
    /// or it is still loading.
    pub fn place_item(&mut self, name: &str, variation: u32, centre: (f64, f64), key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>) -> bool;
}
/// How far up (tiles) each item of a stack is drawn: 0, -0.08, -0.16, ...
pub fn stack_offsets(stack: u8) -> impl Iterator<Item = f64>;
```
`Game` gains `item_scratch: Vec<crate::belt_sim::DrawnItem>`.

**Steps:**
1. `place_item`: the layers of `db.items[name].variation(variation)` (clone them out of the
   database first, as `place` does with its `Arc`s, so `self` can be borrowed mutably); skip
   `LayerKind::Light` and `LayerKind::Shadow` layers; each other layer with `push_frame(layer, 0.0,
   centre + layer.shift, layer.size_tiles(), layer.tint, key with index key.4 + i, out)`.
2. `stack_offsets(stack)`: `(0..stack.max(1)).map(|s| -0.08 * s as f64)`.
3. In `scene`, after the player is drawn and before the wires: `let (_, frac) = belt_time(ticks);`,
   fill `item_scratch` from `self.belt_sim.items(frac, ..)` (clear it first), and for each item
   within the view (`centre ± half_extent`, plus one tile) whose name is known
   (`w.item_protos`): for each `dy` of `stack_offsets(stack)`, `g.place_item(name, (uid % 16) as
   u32, (x, y + dy), (0, RenderLayer::Item, (y * 256.0) as i64, (x * 256.0) as i64, s * 8),
   &mut self.sorted)` (`s` the stack index). Pass 0: items lie on the belts, under the buildings'
   shadows.

**Acceptance:** `stack_offsets(1)` → `[0.0]`; `stack_offsets(3)` → `[0.0, -0.08, -0.16]`;
`stack_offsets(0)` → `[0.0]`. The belt_sim tests still pass with `uid` in `DrawnItem` (update the
drawing test's expected value). The rest is checked against the game.

## SM3: Drawing machine smoke

**Goal:** working machines with smoke sources emit puffs that are simulated (SM2) and drawn.

**Context:** also `client/crates/app/src/smoke.rs` (`Smoke`, `Emitter`, `DrawnPuff`) and
`client/crates/assets/src/smoke.rs` (`SmokeSource`, `SmokeLook`; `GraphicsDb::smokes`,
`GraphicsDb::entity_smoke`).

**Files:** `client/crates/app/src/game.rs`, `client/crates/app/src/graphics.rs`,
`client/crates/app/src/smoke.rs` (only to remove its `#![allow(dead_code)]` if nothing is left
unused; keep it otherwise).

**Interfaces:**
```rust
// game.rs
/// An entity's emitters: one per smoke source, at its position for the entity's direction.
fn emitters_for(unit: u64, pos: [f64; 2], dir4: usize, sources: &[unleashed_assets::SmokeSource],
    out: &mut Vec<crate::smoke::Emitter>);
// graphics.rs
impl Graphics {
    /// Adds the puffs' sprites (their smoke's animation frame, scaled, tinted by its colour and
    /// faded by their opacity) on the air-object layer.
    pub fn place_smoke(&mut self, puffs: &[crate::smoke::DrawnPuff],
        out: &mut Vec<(SortKey, SpriteInstance)>);
}
```
`Game` gains `smoke: crate::smoke::Smoke`, `emitters: Vec<Emitter>` and
`puff_scratch: Vec<DrawnPuff>`.
On a `Welcome` (in `update`, next to the belt simulation's reset) call `self.smoke.clear()`.

**Steps:**
1. Before the `draw` closure, a table `smoke_sources: HashMap<u32, Vec<SmokeSource>>` by entity
   prototype id from `db.entity_smoke` (as `machine_protos` is built). Clear `self.emitters`.
2. In the entity loop, for an entity with a unit, sources, and a state other than 0
   (`w.states`): `emitters_for(e.unit, [e.x / 256, e.y / 256], belts::dir4(e.dir) as usize,
   sources, &mut self.emitters)`. `emitters_for`: id `unit * 8 + i`, `at = pos + positions[dir4]`,
   the other fields from the source (`smoke` as `Arc<str>` of its name).
3. After the entity loop (before the wires), when the graphics database is ready:
   `let (t, frac) = belt_time(ticks); self.smoke.advance_to(t, &self.emitters, &db.smokes);`
   then `self.smoke.puffs(frac, &db.smokes, &mut self.puff_scratch)` (cleared first) and
   `g.place_smoke(&self.puff_scratch, &mut self.sorted)`. Arrange the borrows so the database is
   read before `g` is borrowed mutably (clone what you need, or make `place_smoke` look the
   looks up itself).
4. `place_smoke`: for each puff: its look's first layer (skip a puff whose smoke has none); size
   `layer.size_tiles() * scale`; centre `pos + layer.shift * scale`; tint `[r, g, b, a * opacity]`
   from the look's `colour`; frame `layer.rect_at(progress)`; `push_layer(rect, centre, size, 0.0,
   tint, (2, RenderLayer::AirObject, (y * 256) as i64, (x * 256) as i64, 0), out)`.

**Acceptance:** a test of `emitters_for` with a source of positions N `[1, 2]`, E `[-2, 1]` …: unit
7, pos `[10, 10]`, dir 1 → one emitter, id 56, `at == [8, 11]`. The rest is checked against the
game (boilers, furnaces, burner drills and the steam engine smoke while working).

## MV1: Module visualisations and status lights

**Goal:** machines and beacons show their modules in their slots, and status lights take the
colour of the machine's status from the bridge.

**Context:** also `client/crates/assets/src/machines.rs` (`ModuleVisuals`, `ModulePart::pick`,
`WorkingGraphics::modules`, `status_colours`, `STATUS_COUNT`) and `client/crates/assets/src/items.rs`
(`ModuleLook`), and `World::statuses`, `World::modules`.

**Files:** `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`.

**Interfaces:**
```rust
// graphics.rs
/// The status light's tint: the colour of the bridge's status when the prototype has one, else
/// the working tint while working and the idle tint otherwise.
fn status_tint(w: &WorkingGraphics, m: &MachineLook, status: Option<u8>) -> [f32; 4];
/// The layers to draw in a machine's module slots, each with its tint and render layer (None: the
/// entity's own).
fn module_layers(w: &WorkingGraphics, modules: &[Option<ModuleLook>])
    -> Vec<(Layer, [f32; 4], Option<RenderLayer>)>;
```

**Steps:**
1. `status_tint`: `status` Some(c) with `w.status_colours[c]` (c < `STATUS_COUNT`) Some → that
   colour; else as now. Pass `e.status` at its call.
2. `module_layers`: for each slot index `i` (up to the most slots any set has): `module =
   modules.get(i).cloned().flatten()`; the set: with a module, the first set whose `art_style`
   equals the module's, else the first set; without, the first set with `use_for_empty_slots`
   (none: skip the slot). For each part of that set's slot `i`: `part.pick(module tier,
   set.tier_offset, set.use_for_empty_slots)`; for each layer: tint = the module's
   `tints[part.tint]` when both are Some, else white; push `(layer.clone(), tint, part.render_layer)`.
3. In `place`, after the working visualisations, when the entity has working graphics with
   `modules`: for each of `module_layers(w, e.modules)`: `Light` layers only at night into the light
   pass; `Shadow` into the shadow pass; others in the object pass (`pass(false)`), with the part's
   render layer or the entity's; sort index counting up from `layers.len() + 200`;
   `push_frame(layer, progress, centre + shift, size, layer.tint × tint, key, out)`.
4. In `scene`: before the `draw` closure, `module_looks: HashMap<u64, Vec<Option<ModuleLook>>>`
   from `w.modules` (each id → `w.item_protos` name → `db.items[name].module.clone()`; 0 or unknown
   → None). Pass `status: w.statuses.get(&unit).copied()` and `modules:
   module_looks.get(&unit).map_or(&[][..], Vec::as_slice)` into the entity's `Placed` (add
   parameters to the `draw` closure as needed; movers and the player pass None and `&[]`).

**Acceptance:** tests: `status_tint` with `status_colours[2] = Some([0,0,0,0])` and status 2 →
`[0,0,0,0]`; status 1 with no colour for it → the idle tint. `module_layers` with a one-slot set
(part A: `has_empty_slot`, 4 variations, untinted; part B: tint 0, 3 variations) and a tier-2 module
tinted `[0.5, 0.5, 1, 1]` → two layers: A's variation 2 white, B's variation 1 tinted; with an empty
slot and `use_for_empty_slots` → one layer, A's variation 0.

## RD1: Radar rotation

**Goal:** a working radar's dish turns at its prototype's `rotation_speed`.

**Files:** `client/crates/assets/src/graphics.rs`, `client/crates/app/src/graphics.rs`,
`client/crates/app/src/game.rs`.

**Interfaces:**
```rust
// assets graphics.rs
pub struct Selector { ..., /// Pictures with many directions (a radar's 64): the orientation in
    /// 1/65536 turns, used instead of `dir16` when set.
    pub orientation: Option<u16>, }
pub struct EntityGraphics { ..., /// Radars: turns per tick of the dish while working.
    pub rotation_speed: Option<f32>, }
// game.rs
/// A radar's orientation after `ticks` of work at `speed` turns per tick, in 1/65536 turns, in
/// steps of 1/64 turn (the radar's pictures).
fn radar_orientation(ticks: f64, speed: f32) -> u16;
```

**Steps:**
1. `resolve`'s leaf branch with `direction_count` n > 1: with `sel.orientation` Some(o), `d =
   ((o as f64 / 65536.0 * n as f64).round() as u32) % n`; else as now.
2. `EntityGraphics::from_prototype`: `rotation_speed` from the prototype's `rotation_speed` when
   its type is `radar`, else None.
3. `radar_orientation`: `k = ((ticks * speed as f64).rem_euclid(1.0) * 64.0 + 1e-3).floor() as u16 % 64`
   (the epsilon absorbs f32 rounding of the speed: 0.01 as f32 is a hair under 0.01);
   return `k * 1024`.
4. `place` builds its `Selector` with `orientation: e.orientation`.
5. `scene`: before the `draw` closure, `radar_speeds: HashMap<u32, f32>` by prototype id (from
   `db.entities[name].rotation_speed`). For an entity with one, a machine look, and a state other
   than 0: `orientation: Some(radar_orientation(machine.ticks, speed))`; else None (add a `draw`
   parameter as needed).

**Acceptance:** tests: `radar_orientation(0.0, 0.01) == 0`; `(25.0, 0.01) == 16 * 1024`;
`(150.0, 0.01) == 32 * 1024` (1.5 turns → half). An assets test: a leaf with `direction_count 64`,
`line_length 8`, width 10, height 10, resolved with `orientation Some(16384)` → its rect at
`x = 0`, `y = 20` (index 16: column 0, row 2).

## IH1 (after BI1): Inserter hands and what they hold

**Goal:** inserter arms reach to where the bridge's events put the hand, close it while holding,
and draw the held item at the hand.

**Context:** also `client/crates/app/src/inserters.rs` (`Hands::hand`, `ArmSpec`, `HandLook`),
`client/crates/assets/src/graphics.rs` (`InserterArm`: `pickup`, `drop`, `rotation_speed`,
`extension_speed`, `hand_closed`, `hand_closed_shadow`), and BI1's `place_item`.

**Files:** `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`.

**Interfaces:**
```rust
// game.rs
/// An inserter's swing spec on the map: its base, and its pickup and drop points turned by its
/// direction (`dir4`, 0 north .. 3 west), as the arm drawing turns the pickup point.
fn arm_spec(pos: [f64; 2], dir4: u8, arm: &unleashed_assets::InserterArm) -> crate::inserters::ArmSpec;
```

**Steps:**
1. `arm_spec`: turn `pickup` and `drop` exactly as `place` turns the pickup today (`0 → (x, y)`,
   `1 → (-y, x)`, `2 → (-x, -y)`, `3 → (y, -x)`), add `pos`; speeds as f64.
2. `scene`: before the `draw` closure, `arms: HashMap<u32, InserterArm>` by prototype id (clone
   from `db.entities[name].inserter`). For an entity with a unit and an arm:
   `hand = self.hands.hand(e.unit, &arm_spec(...), ticks)`, and `held_item` = the name of
   `hand.held`'s item from `w.item_protos`. Pass both into its `Placed`.
3. `place`'s arm: with `e.hand` Some(h), the hand point is `h.pos` (map tiles) for both the arm
   and its shadow, instead of the turned pickup offset; the hand pictures are `hand_closed` /
   `hand_closed_shadow` (falling back to the open ones) while `h.held` is Some. After the arm (not
   the shadow), with `e.held_item` Some(name): `self.place_item(name, 0, hand point (lifted by
   ARM_HAND_HEIGHT as the hand is), (2, render_layer, e.y, e.x, n + 8), out)`.

**Acceptance:** a test of `arm_spec`: pos `[10, 10]`, dir4 1, pickup `[0, -1]`, drop `[0, 1.2]` →
pickup `[11, 10]`, drop `[8.8, 10]`. The rest is checked against the game (the `logistics` scene).

---

# Wave 4: fixes from the live check (2026-12-03)

The user's `look.py` run failed `logistics` and `machines`: underground belts (always the entrance
picture, no belt under them), splitters (half drawn, items over them), items duplicated or left on
belts, inserter arms without an elbow, smoke pooling with no wind; and trees' colours differ. The user
chose: belts and inserters, wind from the bridge, tree colours from the bridge (not the start-up
flicker). Same rules as before: own cargo target dir (`<worktree>/target-own`, deleted at the end),
fmt, clippy with no warnings (read the whole output), tests.

**Order:** wave 4a in parallel: BR2 (bridge), F1, F2a, F3, F4. Then F2b (needs F1 and F2a). The
planner wires F3's hand-offs and the wind into `game.rs` and `smoke.rs` himself.

## BR2 (bridge repo): tree and rock variants, and the wind

**In `/home/jim/repos/Unleashed-Bridge`** (worktree from its `main`). Checks: `PYTHON=/home/jim/repos/Unleashed-Bridge/.venv/bin/python tools/run-tests.sh`.
Follow the `u2d_*` pattern and BR1's (`u2d_status.lua`, its hooks, tests, `tools/protocol.py` and
`tools/mock_server` updates, PROTOCOL rows, changelog).

1. **Variants** (`mod/scripts/u2d_variants.lua`, `M.add(entity, t, x) -> x`): for `t == "tree"`:
   `x.tv = entity.graphics_variation`, `x.tc = entity.tree_color_index`; for `t == "simple-entity"`:
   `x.tv = entity.graphics_variation`. Each read in a pcall (skip on error or nil); creates `x` when
   nil; returns it. Hook it (one tagged line each) in `mod/scripts/world_chunk.lua` right after
   `local x = extra_of_type(entity, t)` in `natural_record` and after `local x = extra(entity, t)` in
   `record_of`: `x = u2d_variants.add(entity, t, x) -- unleashed: tree and rock variants`. Document
   `tv` (1-based picture variation) and `tc` (1-based tree colour index) in PROTOCOL.md's entity
   record paragraph, as an unleashed addition. Test: a tree's record has `tv` and `tc`; a rock's has
   `tv`; a belt's has neither.
2. **Wind** (`mod/scripts/u2d_wind.lua`, `M.note_round(s)`): per client `s`, once per `send_states`
   round (hook a tagged call where `u2d_speeds.send` is called in `send_states`): read the client's
   surface's `wind_speed` (tiles per tick) and `wind_orientation` (turns, 0 north, clockwise; the way
   the wind blows towards); send reliably `{t = "u.wd", s = round(speed * 100000), o = round(
   orientation * 1000)}` when not sent yet, when `s` differs by more than 2% or `o` by more than 5, or
   1800 ticks passed. Clear `s.u2d_wind` at both resync sites in `session.lua` (tagged, as BR1 did).
   PROTOCOL row for `u.wd` (reliable). Tests: first round sends it; unchanged for 400 ticks sends
   nothing; a changed speed sends again; a resync sends again.

## F1: The client takes in the wind, variants, underground ends and hand-offs

**Files:** `client/crates/protocol/src/messages.rs`, `client/crates/protocol/src/lib.rs`,
`client/crates/world/src/lib.rs`.

1. Protocol: `ServerMsg::Wind { speed: f32, orientation: f32 }` from `u.wd` (`s / 100000` tiles per
   tick, `o / 1000` turns). The hello adds `"ho": 1` (inserters' placed items, `ie` kind 6).
2. World: `pub wind: Option<(f32, f32)>` (speed, orientation), set by `Wind`, kept across
   `clear_world`, cleared on `Welcome`. `Entity` gains `pub variation: Option<u32>` (`extra.tv - 1`),
   `pub tree_colour: Option<u32>` (`extra.tc - 1`), `pub belt_output: bool` (`extra.u == "o"`).
3. Tests: `u.wd` decodes (`s 2000, o 250` → 0.02, 0.25); the hello has `ho`; a record with
   `{"tv":3,"tc":2,"u":"o"}` gives variation 2, tree colour 1, belt_output true; none → None, None,
   false.

## F2a: Underground and splitter graphics data

**Files:** `client/crates/assets/src/graphics.rs`.

1. `Selector` gains `pub belt_output: bool`. In `resolve`'s object branch, before the `ALTERNATIVES`
   loop: when `sel.belt_output` and the object has `direction_out`, resolve that and return.
2. `RenderLayer::default_for`: `"splitter" | "underground-belt" | "loader" | "loader-1x1" |
   "linked-belt"` → `Object` (their structures stand over the belt and its items; their belts are
   drawn separately, step 4). Only `transport-belt` stays `TransportBelt`.
3. `type_parts("splitter")` → `&["structure_patch"]`.
4. `EntityGraphics` gains `pub belt_under: Option<BeltUnder>` for the belt-like types other than
   `transport-belt` that have a `belt_animation_set`:
   ```rust
   /// The belt drawn under a splitter, underground belt or loader: its animation set's straight
   /// pieces, and how fast it runs.
   #[derive(Clone, Debug)]
   pub struct BeltUnder { set: Value, pub frames_per_tick: f32, pub frame_count: u32 }
   impl BeltUnder {
       /// The straight belt piece moving `dir16`, at `frame` (modulo the frame count).
       pub fn resolve(&self, dir16: u8, frame: u32, out: &mut Vec<Layer>) -> bool;
   }
   ```
   `frames_per_tick` = `speed * animation_speed_coefficient` (as transport belts); `resolve` uses
   `belt_row(Some(set), BeltShape::Straight, dir4(dir16))` and `resolve_leaf(animation, Index(row *
   frame_count + frame % frame_count))` on `set.animation_set`, as `EntityGraphics::resolve` does for
   belts.
5. Tests: an underground-belt prototype with `structure.direction_in` / `direction_out` sheets
   (different `y`) resolves `direction_out`'s rect with `belt_output: true` and `direction_in`'s
   without; a splitter resolves its `structure` and `structure_patch` layers; `render_layer` of a
   splitter is `Object`; `belt_under` is Some for a splitter with a `belt_animation_set`.

## F2b (after F1, F2a): Drawing underground ends, splitter belts and tree variants

**Files:** `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`.

1. `Placed` gains `belt_output: bool` and `tree_colour: Option<u32>`; the selector takes
   `belt_output`. `Game::scene`: an entity's `variation` is `e.variation.unwrap_or(position_variation(x,
   y))`, `tree_colour: e.tree_colour`, `belt_output: e.belt_output`.
2. Leaf tint in `place`: with `tree_colour` Some(i), `colors[i % len]`; else as now.
3. Belts under: in `place`, when the entity's graphics have `belt_under`: resolve its straight piece
   for `e.dir16` and `e.frame`, and push its layers on the ground pass with `RenderLayer::TransportBelt`
   at the entity's tile; for a splitter at its two tiles (the position ± half a tile across its
   direction, as `belts::Belts::add` places them). `Game::scene` sets `frame` for these entities as
   for transport belts (from `belt_under.frames_per_tick` and `frame_count`; standing still when the
   bridge says switched off).
4. Tests: a helper `splitter_tiles(x, y, dir16) -> [(i64, i64); 2]` (positions in 1/256 tiles) for
   east (dir 4) at (256*10 + 128, 256*5) → `[(2688, 1152), (2688, 1408)]`; north (dir 0) at (256*5,
   256*10+128) → `[(1152, 2688), (1408, 2688)]`.

## F3: Belt simulation: one place per item, and inserters' hand-offs

**Files:** `client/crates/app/src/belt_sim.rs` only.

1. **One lane per item:** `BeltSim` keeps `where_uid: HashMap<u64, i64>` (uid → lane key), kept up to
   date wherever items are added, moved between lanes, or removed (reads, walls, hand-on, splitters,
   `remove`, catch-up). Applying a read of lane K removes every read uid from any other lane it is in
   (via `where_uid`) before setting K's items (the read is the game's truth at its tick). Test: the
   simulation has uid 7 on lane A; a read of lane B lists uid 7 → uid 7 is on B only, and the drawn
   items have no duplicate uid.
2. `pub fn take_item(&mut self, belt_unit: u64, item: u32, near: [f64; 2]) -> bool`: an inserter
   picked `item` from that belt: remove, from the unit's lanes (keys `unit * 8 + 1 ..= unit * 8 + 8`
   that exist), the item with that id nearest to `near` (tiles; `lane_point / 256` of its position),
   if within 1.0 tile; true if one was removed. Tests: picks the nearer of two; nothing within a tile
   → false.
3. `pub fn put_item(&mut self, key: i64, pos: i32, uid: u64, item: u32, stack: u8)`: an inserter put
   an item on lane `key` at `pos` (`ie` kind 6): when `uid` is on no lane, insert it there (keeping
   the order; `prev = pos`), even within `GAP` of another (the game says it is there). Test.

## F4: Inserter arms with an elbow

**Files:** `client/crates/app/src/graphics.rs` (the arm in `place`, and a new function).

```rust
/// Where an arm's elbow is drawn (tiles, screen-space: height drawn as an upward offset), for a base
/// at `base` raised `base_h`, a hand at `hand` raised `hand_h`, and arm segments `l1` (base to elbow)
/// and `l2` (elbow to hand) long. The two segments keep their lengths and the elbow bends upward;
/// when the hand is out of reach, the elbow sits on the straight line, `l1 / (l1 + l2)` along it.
fn elbow(base: (f64, f64), base_h: f64, hand: (f64, f64), hand_h: f64, l1: f64, l2: f64) -> (f64, f64);
```
1. Work in the vertical plane through base and hand: `d` = ground distance, points `P0 = (0, base_h)`,
   `P1 = (d, hand_h)`, `D = |P1 - P0|`, unit `u = (P1 - P0) / D`, upward normal `n = (-u.1, u.0)` if
   that has a positive height component, else its negation. `a = (D² + l1² - l2²) / (2D)`,
   `h = sqrt(max(l1² - a², 0))`; when `D >= l1 + l2` (or `D` ~ 0) use `a = D * l1 / (l1 + l2)`, `h = 0`.
   Elbow in the plane `E = P0 + a u + h n` = (along, height). Screen: `base + dir * along` (dir the
   unit ground vector base → hand; any when d ~ 0) with y minus height.
2. The arm: `l1 = hand_base.size_tiles()[1]`, `l2` = the hand picture's `size_tiles()[1]`. The
   non-shadow arm draws `hand_base` from the screen base (raised by `ARM_BASE_HEIGHT`) to the elbow
   (stretched to that length, as now), and the hand picture with its tip at the hand point (raised by
   `ARM_HAND_HEIGHT`) and its length along elbow → hand (not stretched). The shadow keeps today's
   straight drawing.
3. Tests of `elbow`: base (0,0) h 0, hand (1.2, 0) h 0, l1 = l2 = 1 → `(0.6, -0.8)`; hand (3, 0)
   (out of reach) → `(1.5, 0)`; hand straight south (0, 1.2) → `(0, 0.6 - 0.8)` = `(0, -0.2)`.

# Wave 5: fixes from the second live check (2026-12-03 evening)

The user's `look.py` run (~/.cache/factorio-unleashed/look/20261203-191758) failed all three cases.
Smoke is left for the next run (the wind fix wasn't in the build they ran). Same rules as before: own
cargo target dir (`<worktree>/target-own`, deleted at the end), fmt, clippy with no warnings (read the
whole output), tests. Evidence pictures: `~/.cache/factorio-unleashed/harness/20261203-191210/<case>/
compare.png` (game | ours | diff).

## T1 (investigation, needs the capture instance): trees get the wrong colour

The same tree shows red in the game and light brown/green/grey-blue in ours (natural compare.png: the
game's tree area has ~10x the red pixels of ours). Tint maths is ruled out (the game's reds are as
dark as a plain multiply of the grey leaves). The bridge sends `tc` = `tree_color_index` (1-based)
and `tv` (`mod/scripts/u2d_variants.lua`, hooked in `world_chunk.lua`); the client takes `tc - 1`
(`world/src/lib.rs` `index`) and picks `colors[i % len]` (`app/src/graphics.rs` `tree_colour_index`).
Shapes match (tree-08 / -red / -brown share pictures and differ only in `colors`), so either the
prototype name, the colour index or its use is wrong. Find which with ground truth from the game
(names, positions, `graphics_variation`, `tree_color_index` of trees around -150,100) against what
the client receives and draws, fix it, and report the cause.

## B1: Beacon module slots not drawn

The bridge's `u.md` covers beacons (`u2d_modules.lua` MODULE_TYPES). The beacon prototype's
`graphics_set.module_visualisations` has slots with `render_layer: "lower-object"`, `pictures` with
`variation_count` (one per module tier) and `has_empty_slot` / `apply_module_tint: "primary"`.
**Files:** `client/crates/assets/src/machines.rs`, `client/crates/app/src/graphics.rs` (module
drawing near "Module slots"), `client/crates/app/src/game.rs` (where `modules` comes from `u.md`).
Find why a beaconed scene (capture `machines`: a beacon with speed modules) draws no module slots:
parsing (`WorkingGraphics` for the beacon type, its `modules`), the `u.md` lookup by unit, or the
draw (layer order, variation pick). Fix; add a test with the beacon prototype's shape (from
`~/factorio/script-output/data-raw-dump.json`, `beacon.beacon`) that a beacon with two speed modules
yields module layers.

## U1: Underground belt exit drawn the wrong way round

Still wrong after F2a/F2b: the exit end looks like an entrance / faces backwards. **Files:**
`client/crates/assets/src/graphics.rs` (`Selector.belt_output`, `direction_out`), `app/src/graphics.rs`,
`app/src/game.rs` (`belt_output` from `extra.u == "o"`). Check against the game's sprite sheets
(`~/factorio/data/base/graphics/entity/underground-belt/`, open them) and `logistics/compare.png`:
which sheet (`direction_in` / `direction_out`) and which row (direction, and whether an output's row
is its direction or the opposite) the game uses for each end, and whether the `u` field arrives for
the exit. Fix with a unit test for an east-running pair: entrance and exit rects.

## S1: Items after a splitter wander and change belt

In the client's belt simulation (`client/crates/app/src/belts.rs` and its splitter code from BS2/F3)
items leaving a splitter move around, sometimes onto the other belt. Find the cause (lane mapping on
the splitter's two outputs, positions handed to the next belt, re-sorting by `where_uid`, or the
`bs` resync moving them) and fix. Tests: an item leaving each splitter output stays on that output's
belt and its lane, and moves only along the belt; a resync with the same items doesn't move them
sideways.

## I1: Inserter arms too tall, and come apart at the elbow

**File:** `client/crates/app/src/graphics.rs` (the arm in `place`, `elbow`). Two faults:
1. Too tall: `l1`, `l2` are the sprites' heights (1.06 and 1.28 tiles) for a reach of 1-1.2 tiles,
   so the elbow rises ~1 tile. Use arm lengths from the reach instead: `l1 = l2 = 0.55 * R`, `R` the
   larger of |pickup| and |drop| (from `ArmSpec` / `InserterArm`), so the elbow rises a little
   (~0.3-0.4 tiles) at full reach.
2. Comes apart: the hand picture is drawn with its own length back from the hand, so its back end
   misses the elbow whenever the screen distance elbow→hand isn't the sprite's length (north/south
   arms, where height and ground lie on the same screen axis). Draw the hand picture from the elbow
   to the hand, stretched to that length like the base piece.
Tests: `elbow` for R = 1.2 gives a rise between 0.25 and 0.45; for each of the 4 directions and a
hand at pickup, drop and half way, the base piece's end and the hand piece's start are the same
point (factor the segment endpoints into a function you can test).

## SM5: Smoke puffs too many and too small

Tester run `~/.cache/factorio-unleashed/harness/20261203-223249/machines` (game.png | ours.png; the
stone furnace's chimney, top row; crop `game | ours` at
/tmp/claude-1000/-home-jim-repos-Factorio-Unleashed/c876ba8d-b635-4e53-ae25-878133ed8d04/scratchpad/smoke.png).
The game: a few large, faint puffs about 2 tiles apart (~25 ticks at the furnace's
`starting_vertical_speed` 0.08), growing as they rise. Ours: a dense column of small puffs about a
quarter tile apart (~3 ticks), narrower. Stone furnace `energy_source.smoke`: frequency 5, position
(0,-0.8), deviation (0.1,0.1), starting_vertical_speed 0.08, starting_frame_deviation 60;
trivial-smoke `smoke`: duration 600, fade_away 600, spread 600, scale 0.2→1, colour grey alpha 0.4,
animation 152x120 frames.
**Files:** `client/crates/app/src/smoke.rs` (spawn rate in `step`), `client/crates/app/src/game.rs`
(how `Emitter.frequency` / `cycle_ticks` are filled), the smoke drawing in `app/src/graphics.rs`.
1. Rate: measure ours vs the game's (puff count and spacing in the crop), find why ours is ~8x too
   many (the "per animation cycle" rule from 41b9f04 and the `cycle_ticks` it gets), and change to
   the rule that matches the game. Puffs per second (`frequency / 60` a tick) is the likely one;
   check it against the picture, don't just assume it.
2. Size: compare drawn puff widths at the same height with the game's; find why ours are narrower
   (sprite scale, `start_scale`/`end_scale` use, `grown` over `spread`) and fix it.
Tests: the rate rule (stone furnace numbers give the measured spacing within 30%); a puff's drawn
size at age 0 and at `spread`. Report the measurements before and after.

## OR1: Ore drawn at its amount's stage

Tester crop (game | ours): /tmp/claude-1000/-home-jim-repos-Factorio-Unleashed/c876ba8d-b635-4e53-ae25-878133ed8d04/scratchpad/drill.png:
the game's ore under the drills is a dense carpet (scripted ore, amount 100000), ours scattered
small pieces. Cause: a resource's `stages.sheet` (e.g. iron-ore: size 128, `frame_count` 8 =
variants per stage, columns; `variation_count` 8 = stages, rows, row 0 the richest) is picked as
`Index(variation)` over all 64 cells, so the stage is random. The game picks the row from the
entity's amount against the prototype's `stage_counts` ([15000, 9500, 5500, 2900, 1300, 400, 150, 80]:
row = the first i with amount >= stage_counts[i], else the last row), and the column by variation.
The bridge already sends the amount as `extra.a` (world_chunk.lua `extra_of_type`, resource).
**Files:** `client/crates/world/src/lib.rs` (Entity), `client/crates/assets/src/graphics.rs`
(EntityGraphics, Selector, resolve), `client/crates/app/src/graphics.rs` and `app/src/game.rs`
(where the Selector / entity looks are filled; follow how `tree_colour` flows).
1. World: `Entity` gains `pub amount: Option<u32>` from `extra.a`; tests.
2. Assets: `EntityGraphics` gains `pub stage_counts: Vec<u32>` (resources' `stage_counts`). A pure
   `pub fn resource_stage(amount: u32, stage_counts: &[u32]) -> u32`. `Selector` gains
   `pub stage: Option<u32>`; when set, a sheet with `variation_count` > 1 is picked at
   `Index(stage * frame_count + variation % frame_count)` (stage clamped to `variation_count - 1`).
   Keep `stages_effect` (uranium's glow) on the same cell if it's resolved today.
3. App: fill `stage` from the entity's amount and the prototype's `stage_counts` (None when either is
   missing: today's behaviour). Make sure the layer cache key includes the stage.
Tests: `resource_stage` (100000 → 0, 15000 → 0, 14999 → 1, 80 → 7, 10 → 7, empty counts → 0); an
iron-ore-shaped sheet with stage 0, variation 3 picks cell (3, 0); stage 2, variation 9 → (1, 2); a
record with `{"a": 500}` gives amount 500.

## SM6 (investigation, needs the capture instance): live smoke disagrees with the unit tests

After SM5 (027b828) the unit tests say a stone furnace puffs every 12 ticks (0.88 tile apart at the
base) and puffs grow from scale 0.2 to 1.0 over 600 ticks. The live capture (harness
`20261203-224842/machines`, crop /tmp/claude-1000/s/f.png: game | ours new | ours old) shows ours
about 0.3 tile apart (~4 ticks) and tiny rings ~0.3 tile wide that don't grow, all the way up; the
game has puffs ~1 tile apart near the chimney, ~0.6 tile wide, growing to ~2 tiles, faint. Boilers:
the game has faint wide smoke, ours none; something below the boiler row draws a dense short grey
wedge. Find, with live measurements in the client (temporary debug logging of emitters per entity,
spawn ticks, puff ages and drawn sizes; removed before committing), why live differs from the tests:
e.g. duplicate emitters, `advance_to` ticks in the wrong unit or called more than once a tick,
the drawn size (sprite scale, frame rect vs the 152x120 frame, `scale` use), the boiler's smoke source
(its `energy_source.smoke` / position / which smoke). Fix, keep it plausible and simple. Tests for
each cause found. Report measurements before and after, with a capture after the fix.

# Wave 6: fixes from the third live check (2026-12-03 late)

The user's `look.py` run (~/.cache/factorio-unleashed/look/20261203-230141/results.md) passed `natural`
and failed the other two. Their words:
- machines: "smoke is still too fast, originates in the wrong location, to the left of proper. Radar
  flickerd when loading in"
- logistics: "inserter arms on north or south facing inserters don't meet the centre of the inserter,
  but are too high up. Real games inserter hands also pull and stretch slightly instead of moving in a
  circular motion entirely. A couple of pixels of belt are visible on the wrong side of an underground"

Same rules as before: own worktree `~/repos/fu-wt/w6-<x>` on branch `phase1-<x>` (from `phase1`), own
cargo target dir (`<worktree>/target-own`, deleted at the end), fmt, clippy with no warnings (read the
whole output), tests, commit on the branch. Capture runs share one Factorio instance: wrap every
capture.py / harness.py run in `flock ~/.cache/factorio-unleashed/capture.lock ...` and pass
`--client <worktree>/target-own/{debug,release}/unleashed`. Follow `.claude/agents/factorio-tester.md`
for setup (VRAM check, llvmpipe fallback, DP-2). Last harness pictures (before wave 6):
`~/.cache/factorio-unleashed/harness/20261203-224842/<case>/` (game.png, ours.png, compare.png).
Temporary debug logging is fine while measuring; remove it before committing. Aim for plausible,
not pixel perfect; simple rules over research. Never copy Factorio's code or shaders into the repo.

## SM7 (investigation, needs the capture instance): smoke too fast, starts left of the chimney

History: SM5/SM6 (commits 7a85877, 74ff63a) tuned the rise against single still frames; a still frame
can't show speed. Measure motion instead: take a short sequence of game frames and of ours at the
same view (e.g. capture.py `--game-only` several times a known number of ticks apart, or the harness'
machines case at two ticks; read capture.py for a way to set the tick, add a small option if needed,
in its own commit), track individual puffs over the stone furnace, steel furnace and boiler, and
report for game vs ours: rise speed (tiles/s) near the chimney and 2 tiles up, sideways drift speed,
the smoke animation's frame rate (frames/s), the puff spawn interval, and where the column starts
(x, y in tiles relative to the entity centre). The user says "too fast": find which of these differs
(it may be the animation playing too fast, not the movement). "To the left": compare the start x;
suspects are the direction index into `positions` (`game.rs` `emitters_for`, `crate::belts::dir4`),
the source's `position` vs `north_position`, the drawn sprite's `shift`, or wind drift applied from
age 0. **Files:** `client/crates/app/src/smoke.rs`, `client/crates/app/src/game.rs` (emitters_for),
`client/crates/assets/src/smoke.rs`, the smoke drawing in `client/crates/app/src/graphics.rs`.
Fix each cause found, with a unit test each. Report the measurements before and after, with a
capture (game | ours crop) after the fix.

## IN1 (investigation, needs the capture instance): inserter arms on north/south inserters, hand path

Two faults (logistics scene has inserters facing every way; `inserters` harness case at zoom 2 too):
1. North/south inserters: the arm doesn't meet the platform's centre and sits too high. Measure in
   game vs ours (zoom 2) where the base piece starts on screen relative to the entity centre for each
   of the 4 directions, and the elbow height. Code: `client/crates/app/src/graphics.rs` (`elbow`,
   `arm_points`, `ARM_BASE_HEIGHT`, `ARM_HAND_HEIGHT`, `ARM_PIECE_SHARE`, the arm in `place`).
2. Hand path: ours turns at `rotation_speed` and changes its distance at `extension_speed`
   independently (`client/crates/app/src/inserters.rs` `hand`), so a pickup→drop swing is almost a
   circle. The user sees the game's hand pull in and stretch out during the swing. Get ground truth:
   log the game's hand position every tick for a few swings of one inserter (`LuaEntity`
   `held_stack_position` for inserters, via the capture mod's control.lua or an RCON /c command;
   read the capture tools for how they talk to the game), then compare its path (distance from the
   base against angle, and against time) with ours. Change `hand` to a simple rule that matches
   (e.g. distance as a function of swing progress), keeping the tick timing of picks and drops.
Tests: pinned numbers from the measured path (distance at the swing's start, middle, end, within
10%); for each direction the arm's base point is where the measurement says. Report before/after
measurements and a zoom-2 capture crop.

## UG1 (needs the capture instance): belt pixels on the wrong side of an underground

A few pixels of belt show on the closed (hood) side of an underground belt. We draw a full straight
belt piece under every splitter/underground tile (`client/crates/app/src/graphics.rs` `place`, the
`under` loop; `BeltUnder` in `client/crates/assets/src/graphics.rs`). Look at the game's underground
at zoom 2 or 4 (logistics scene's underground pair; `capture.py --zoom 4`) next to ours, find which
side and how far ours pokes out, and fix it the simplest plausible way (e.g. for undergrounds only,
draw the belt piece only on the open half of the tile: the entrance's back half, the exit's front
half, by cutting the frame rect in half along the belt, or use the set's `starting_*`/`ending_*`
rows if the game's picture shows a half belt there). Splitters keep the full piece. Tests: an east
entrance and an east exit give the expected rect and centre; a splitter's piece is unchanged.
Report a before/after zoom-4 crop.

## RF1: radar (and belts) flicker while their frames load

Sprites load lazily: `push_layer` (`client/crates/app/src/graphics.rs`) requests a rect the first
time it's needed and draws nothing until it's back. A radar resolves a different layer per
orientation (`Selector.orientation`) and a belt per frame, so while frames load the entity's pictures
come and go, and when none is drawn `game.rs` draws a placeholder box (`entity_box`, after `place`
returns false). Fix: keep the last rect drawn for each entity layer and draw it while the new one
loads.
1. In `Graphics` add `last_drawn: HashMap<(i64, i64, u16), SpriteRect>` keyed by the entity's
   `(e.x, e.y, i)`, `i` the layer's index in `layers` (as in the main layers loop of `place`).
2. Give `push_frame` a new last parameter `last: Option<(i64, i64, u16)>` (it still returns bool). When the frame (or its layer.rect fallback) is pushed, store the
   rect pushed under `last` (if Some). When neither is ready and `last` is Some and a stored rect for
   it is Ready, push that one instead (same centre, size, tint, key) and return true. Other callers
   pass None.
3. In `place`'s main layers loop pass `Some((e.x, e.y, i as u16))`.
4. Keep the map bounded: when it holds more than 100_000 entries, clear it.
Tests (in graphics.rs tests, with a fake region map if the existing tests have one; otherwise factor
the choice into a pure function
`fn pick_rect<'a>(now: &'a SpriteRect, fallback: &'a SpriteRect, last: Option<&'a SpriteRect>, ready: impl Fn(&SpriteRect) -> bool) -> Option<&'a SpriteRect>`
and test that): now ready → now; now not ready, fallback ready → fallback; neither ready, last
ready → last; nothing ready → None.

# Wave 7 (after the user's 4th look.py, 2026-12-03: all pass; two notes)

Inserter legs over belts: fixed directly on `phase1b` (f9456c6, the platform on the floor layer).

## SM8 (investigation, needs the capture instance): the plume spreads less than the game's

The user: "smoke is now a similar rate, but the plume is less spread than it should be." The game's
boiler (and furnace) plume is wide and blotchy; ours is a steady, narrow column. Rate and start point
are right now (SM7): don't change the spawn interval or the source position.

Our puffs already use the trivial-smoke prototype's `start_scale`/`end_scale`/`spread`/`fade_*` and the
source's `deviation`, `vertical_speed(_deviation)`, `starting_frame_deviation`
(`client/crates/app/src/smoke.rs`, `client/crates/assets/src/smoke.rs`, the smoke drawing in
`client/crates/app/src/graphics.rs`, `emitters_for` in `client/crates/app/src/game.rs`). Find what the
game does that we don't. Measure with burst captures (`capture.py --burst/--every`, as SM7 did) of the
`machines` case (boiler, stone and steel furnace), game and ours: the plume's width at 1, 2 and 4 tiles
above the chimney, a single puff's drawn size against its age, its opacity against its age, and
sideways spread of puff centres. Then read the dump's smoke source and trivial-smoke fields we ignore
(e.g. `starting_vertical_speed`, `starting_vertical_speed_deviation`, `east/west` positions,
`movement_slow_down_factor`, `affected_by_wind`, `cyclic`, `render_layer`, `color`, `duration`,
`animation` scale, the source `height`/`height_deviation`, and `frequency`) and check the scale maths
(is `end_scale` reached at `spread` ticks or at the end of `duration`? is `scale` multiplied with the
animation's own `scale`?). Fix each cause found with the simplest plausible rule, a unit test each.
Report the measurements before and after, with a capture crop (game | ours) after the fix.

# Wave 8 (after the user's 5th look.py, 2026-12-04 00:01: machines pass, logistics fail)

## SP1 (investigation, needs the capture instance): items still jump after a splitter

The user (look.py `logistics`, after S1): "Items are still moving on the belt after the splitter,
sometimes slightly on the same belt, sometimes skipping to the other belt entirely." So the client's
prediction of a splitter's output (`hand_on_split` in `client/crates/app/src/belt_sim.rs`: hint `sx`,
filter, priority, else the per-(unit, side) `toggle`) disagrees with the game, and a later read (`bs`
resync, `apply_read`/`remove_elsewhere`) moves the item: a small jump along the belt, or onto the
other output. S1 (21cf966) only stopped a resync of the *input* from sending items back across.

Find which part disagrees, in the live game (the `logistics` scene, `tools/capture/cases.json`;
capture instance under the capture lock, as SM7/UG1 did). Log, for a few hundred splitter
crossings, per item uid: the tick and half the client chose and why (hint / filter / priority /
toggle), and the tick and output lane where the game's reads put it; and each `remove_elsewhere` or
read that moves an item more than a few positions, with the lane keys. Then check, among others:
- how the game alternates: one toggle per splitter, per input side (lane), or per input belt; whether
  the toggle flips only when an item actually crosses, and what happens when one output is blocked;
- whether `sx` hints arrive before or after the client already moved the item (too late to help);
  if late, whether the bridge could send them earlier or the client should hold the item at the
  exit until the hint's tick (as `sh` holds do);
- the tick an item crosses (client vs game, off by one?) and the position it gets on the output
  (`length` of the output lane vs the game's), which would give the small same-belt jumps;
- the bridge side (`~/repos/unleashed-bridge`, its splitter reads/hints) if the data sent is wrong.
Fix each cause with the simplest rule that matches the game, a unit test each in `belt_sim.rs`
(bridge changes in the bridge repo on its own branch, with its tests). Report the counts of jumps
(along the belt and across) before and after, from the same log.

## SM9: smoke thinner, and puffs differ in speed and life

The user (look.py `machines`, pass): "our smoke still appears too thick ... some puffs of smoke in the
game are slower than others ... there needs to be some variance in the speed, and potentially also
the life of a puff." File: `client/crates/app/src/smoke.rs` only.

1. Add three constants after `DRIFT_SPREAD`, each with a doc comment quoting the user's note:
   - `pub const SMOKE_OPACITY: f64 = 0.7;` (all puffs drawn this much as opaque)
   - `pub const SPEED_SPREAD: f64 = 0.25;` (a puff's speed factor is `1 ± SPEED_SPREAD`)
   - `pub const LIFE_SPREAD: f64 = 0.3;` (a puff lives `duration × (1 - LIFE_SPREAD × r)`)
2. In `step`, when a puff spawns: `let pace = 1.0 + SPEED_SPREAD * (2.0 * r(6) - 1.0);`. Multiply
   both `vz` and each component of `drift` by `pace`. Set
   `duration: ((look.duration as f64) * (1.0 - LIFE_SPREAD * r(7))).round().max(1.0) as u32`.
   (`r(6)`, `r(7)` are unused today; keys 0-5 are taken; `base = k * 8` leaves room.)
3. In `puffs`, multiply the opacity by `SMOKE_OPACITY`: `opacity: (fade_in * fade_away).clamp(0.0, 1.0) * SMOKE_OPACITY`.
   The fade-away uses the puff's own `duration`, so short-lived puffs still fade out.
4. Fix existing tests whose numbers change (opacity asserts become `x * SMOKE_OPACITY`; tests that
   check exact drift/vz/duration of one puff get the `pace`/life bounds: drift within
   `wind × (1 ± SPEED_SPREAD) ± speed × DRIFT_SPREAD × (1 + SPEED_SPREAD)` per axis, duration in
   `[duration × (1 - LIFE_SPREAD), duration]`). Don't weaken tests beyond that.
5. New tests: (a) `puffs_differ_in_pace`: 50 puffs from one emitter, their `vz` (read via heights
   after one tick) are not all equal and all within `vertical_speed × (1 ± SPEED_SPREAD)` plus the
   deviation term; (b) `puffs_differ_in_life`: 50 puffs, durations within
   `[look.duration × (1 - LIFE_SPREAD) rounded, look.duration]` and not all equal;
   (c) `opacity_is_scaled`: a puff past fade-in, before fade-away, has opacity `SMOKE_OPACITY`.
Acceptance: `cargo test -p unleashed` (or the app crate's name) passes, `cargo clippy --all-targets
-- -D warnings` clean, `cargo fmt --check` clean. Commit on your branch.

# Wave 9 (after the user's 6th look.py, 2026-12-04 01:15: machines pass, logistics fail)

## SP2 (investigation only, needs the capture instance): what's left after the splitter, and segments

The user: "the item placement on the belt after the split is better, but items still slightly
flicker, and some move 2 or 3 tiles past the splitter." And: "consider if the addon is sending enough
information or if these positions could be exposed better through that. Factorio internally only
tracks the gaps between items on belts."

No fix in this task: measure and report, so the design can be chosen. Two parts.

**A. The remaining visible jumps.** In the `logistics` scene, log per drawn frame (or per tick) each
item's *drawn* map position in the client (`BeltSim::items`) for items within 4 tiles past the
splitter, and the game's true position of the same uid each tick (capture mod Lua logging, as SP1
did). Classify every jump the user would see (drawn position differs from the game's by > 1/8 tile,
or moves backwards, or moves > 2 steps in one tick): which lane, what message caused it (`sl` read,
`sh` hold, `sx` hint, `ew`, `pc`/`bre` re-read, a hand-off rule), and by how much. Find the "2 or 3
tiles" case specifically: an item drawn running on 2-3 tiles where the game doesn't have it
(e.g. it should have waited, it's on a lane leading out, or it went to the wrong output and ran on
before a read pulled it back). Give counts per cause.

**B. The game's segments.** For the scene's belts (splitter, its outputs, the belts after, the
side-load, the underground, the turn), record in the game with Lua: for each lane,
`line_equals` against its neighbours (which belts share one internal transport line),
`total_segment_length`, `line_length`, and `get_detailed_contents` positions on several consecutive
ticks. From that, answer:
1. Where do segments start and end (splitter in/out, side-loads, undergrounds, curves, belt type
   changes)? Are positions within a segment continuous across belts (item positions on belt n+1 =
   positions on belt n + its length)?
2. Over ticks, does a segment behave as "items keep their gaps; only the front and one closing gap
   change per tick"? Check a moving run, a backing-up run (front stopped), and items entering at a
   splitter or side-load.
3. What a per-segment message could be: e.g. `[segment id, tick, front pos, n, (uid, item, gap)...]`
   and how often it would need sending (how often gaps change, where). Estimate its size and
   the Lua read cost (one `get_detailed_contents` per belt per read, as now) against today's `sl`.
Report: tables for A and B, logs' paths, and your recommendation (fix inside the current lane model,
or a segment/gap model in bridge + client), with the evidence for it.

## SP3: a late read doesn't undo what happened after its tick

SP2 found (logs ~/.cache/factorio-unleashed/sp2/): 98% of `sl` reads are applied 4-5 ticks after the
tick they were read on (`set_items` with `tick < now`, `apply_read(key, items, steps)` with
`steps = now - tick`). `apply_read` replaces the lane with the read moved on `steps` ticks, so:
(a) an item the client handed onto the lane (hand-on, splitter crossing) or an inserter put there
(`put_item`) *after* the read's tick is wiped (not in the read), and comes back 8-35 ticks later with
the next read: the user's flicker after the splitter; (b) an item the read lists that the client
moved off the lane after the read's tick (handed on to the next lane, crossed a splitter) is pulled
back by `remove_elsewhere`; (c) an item an inserter took (`take_item`) after the read's tick is put
back on the belt. The user's verdict: "items still slightly flicker".

File: `client/crates/app/src/belt_sim.rs` only. Rule: the client's own moves newer than a read win
over it; the read decides everything else.

1. New field on `BeltSim`, with a doc comment:
   `moved: HashMap<u64, (i64, u64)>` — item uid → (the lane key the client last put it on, or
   `TAKEN` for an item taken off the belts, and the tick it did so).
   `const TAKEN: i64 = -1;` with a doc comment.
2. Record moves (use `self.tick.unwrap_or(0)` as the tick):
   - in `hand_on` (both the `Join::Back` and `Join::Side` arms) and `hand_on_split`: after
     `insert_item`, `self.moved.insert(uid, (target_key, tick))`;
   - in `put_item` after its `insert_item`: `(key, tick)`;
   - in `take_item` when it removes an item: `(TAKEN, tick)`.
   Do NOT record in `apply_read`, `set_items`, `apply_wall` or anything driven by a read.
3. Prune in `advance_to`, next to the `crossed` pruning: drop entries with
   `at + MAX_CATCH_UP < tick`.
4. In `apply_read(key, items, steps)`, with `now = self.tick.unwrap_or(0)` and
   `read_tick = now.saturating_sub(steps)`, only when `steps > 0`:
   - before anything else (after the sort), drop from `items` every item whose
     `self.moved.get(&uid)` has `at > read_tick` (the client moved it, or it was taken, after the
     read: (b) and (c));
   - collect `kept`: the lane's current items (before they're replaced) whose `self.moved.get(&uid)`
     is `(key, at)` with this same `key` and `at > read_tick`, and that are not in `items` ((a)).
   - Do the existing replacement and the `steps` × `move_lane` as now, then add each `kept` item back
     at its current `pos` and `prev` (insert at `partition_point(|o| o.pos < kept.pos)` and record it in
     `where_uid`, e.g. via `insert_item`), so the lane stays sorted by `pos`. Don't unrecord the kept
     items' `where_uid` (or re-record them after).
   Update the doc comment of `apply_read` to say this.
   A read with `steps == 0` (on time, from `Pending::Items`) is unchanged.
5. Tests (each calls `check_index()`):
   - `late_read_keeps_an_item_handed_on_after_its_tick`: two joined lanes; an item hands on from
     lane A to lane B at tick 5; then `set_items(B, 3, &[])` (read at tick 3, applied at 5+) → the
     item is still on B, where it was.
   - `late_read_does_not_pull_back_an_item_handed_on_after_its_tick`: the same hand-on at tick 5;
     `set_items(A, 3, &[(uid, item, pos_at_3, 1)])` → the item stays on B only.
   - `late_read_does_not_put_back_a_taken_item`: `take_item` at tick 5; `set_items(lane, 3, [that
     item])` → not on any lane.
   - `late_read_keeps_a_put_item`: `put_item` at tick 5; `set_items(lane, 3, &[])` → still there.
   - `read_after_the_move_still_decides`: hand-on at tick 5, then `set_items(B, 6, &[])` → the item
     is gone from B (the read is newer than the move).
   - `moves_are_forgotten_after_the_catch_up`: an entry is dropped after `MAX_CATCH_UP` + 1 ticks.
   Existing tests must still pass unchanged; if one fails, report it rather than changing it.
Acceptance: `cargo test -p unleashed`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`
clean. Commit on your branch.

## CH1: belts move as chains, as the game's transport lines do (after SP3)

User's choice (2026-12-04): "fix flicker, then chains". SP2 measured (logs
~/.cache/factorio-unleashed/sp2/): in the game, positions are continuous along a chain of lanes
joined end to entry (chain coordinate c = the sum of the downstream lanes' lengths + pos); a moving
chain moves rigidly (no gap changes in 1799 ticks); a backing-up chain closes at most one gap a tick;
c drops by exactly `step` a tick across belt ends and undergrounds. Our client moves each lane on its
own (`move_lane`) and hands the front item on at a lane's end (`hand_on`, `Join::Back`), which
refuses while the next lane's back item is within `GAP` of its entry: a compressed queue's front
stalls at a lane end up to ~8 ticks where the game's closes up across the boundary. That, under dense
flow, is the "2 or 3 tiles" run-ons SP2 reproduced (r2). Also, every lane change sets `prev = pos`, so
an item drawn crossing a belt end stands still for one tick.

Storage stays per lane (reads, drift checks, `where_uid`, drawing are unchanged). Only the movement
becomes chain-aware. File: `client/crates/app/src/belt_sim.rs`.

1. **Chains.** New field `chains: Vec<Vec<i64>>` (doc comment: each chain's lane keys, head first: the
   head is the most downstream lane; each next one feeds the one before by a `Join::Back`), rebuilt at
   the end of `compute_joins`. A lane `b` follows lane `a` in a chain when `b.join == Some(Join::Back(a))`,
   `b.shape.step == a.shape.step`, neither is `off`, and `b` is the only lane with `Join::Back(a)`
   (if several, the smallest key follows and the others start their own chains). Every lane is in
   exactly one chain. A cycle (a belt loop: no head) is cut at its smallest key, which becomes a head
   (its `Join::Back` stays and is used by `hand_on` as today). Rebuild when `off` changes too
   (`set_off`: set `joins_dirty`).
2. **Moving.** In `step`, replace the per-lane `move_lane` loop with `move_chain` for each chain:
   - Set every item's `prev = pos` (as `move_lane` does), skipping off lanes (they're one-lane chains
     and don't move).
   - Walk the chain's lanes head first, each lane's items front first, keeping `offset` (the sum of
     the lengths of the lanes before it in the chain; 0 for the head) and `limit` in chain
     coordinates: the first item's limit is the head's `front_limit`; each next item's limit is the
     previous item's new c + `GAP`. New c = `max(c - step, limit)`, and only if smaller than c (as
     `move_lane`).
   - An item whose new c is below its lane's `offset` belongs to a downstream lane of the chain: the
     lane whose `[offset, offset + length]` holds it, the most upstream such lane if on a boundary
     (an item at exactly a lane's `offset` stays on it at pos 0). Move it there with
     `pos = c - that lane's offset`, `prev = min(pos + step, that lane's length)` (drawn moving into
     it, not standing). Keep `where_uid` right (`take`/`insert_item`), and the lanes sorted by pos.
     Lanes are short (≥ 0, an item can pass a zero-length lane).
   - Record the move in `moved` (SP3) as hand-ons do.
   - `hand_on` keeps handling `Join::Back` only for a lane that is a chain's head (its join is to
     another chain, a different step, an off lane, or the cut of a loop), plus `Join::Side` and the
     splitters, as now. For a `Join::Back` hand-on and a splitter crossing (`hand_on_split`) also set
     `prev = min(pos + target step, target length)` instead of `prev = pos`.
   - Keep `move_lane` for the one-lane case only if it helps; remove it if `move_chain` covers it.
3. **Tests** (each calls `check_index()`):
   - `a_moving_chain_keeps_its_gaps_across_belt_ends`: three joined lanes of 256, items 64 apart
     across the two boundaries, front free; after 40 ticks every chain gap is still 64 and each item's
     c dropped by 40 × step.
   - `a_queue_closes_up_across_a_belt_end`: head lane's front at a wall (`next < 0`, front item at
     the wall); an item on the second lane closes up to exactly `GAP` behind the head's last item, with
     no tick where it stands still while more than `GAP + step` from it.
   - `an_item_crossing_a_belt_end_is_drawn_moving`: on the tick it changes lane, `prev > pos` (by
     `step`, unless clamped).
   - `a_loop_is_cut_and_still_moves`: four lanes in a ring, items keep moving round.
   - `lanes_of_different_speeds_are_separate_chains` and `an_off_lane_ends_a_chain`.
   - Existing tests: hand-on positions should come out the same as SP1's rule
     (`length - step + leftover`) because chain coordinates give exactly that; any test whose
     expectations change, say why in the report (don't just update the number).
Acceptance: `cargo test -p unleashed`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`
clean. Report: the changed tests and why, and any case the chain rule doesn't settle.
