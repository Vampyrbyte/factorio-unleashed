# Cliffs: drawn as they run, and in the way

CL1 is in the bridge (branch `auto/cliff-pictures`), CL2 and CL3 in the client (branch `auto/cliffs`). CL1 and CL2 can be built at the same time; CL3 follows CL2.

## Measured in the game (2026-12-24, capture scene `cliffs`: all 20 pieces, eight of each)

- The client draws every cliff as the `west_to_east` piece. The bridge already sends which piece each one is: `co`, such as `"west-to-east"`.
- Each cliff is centred on its position plus its sprite's `shift` (offset 0 px for all 160).
- Its picture is entry `(graphics_variation - 1) % count` of the orientation's `pictures` (160 of 160). The end pieces have 2 pictures and
  still report 1 to 8. The bridge doesn't send it yet.
- The orientation's `collision_bounding_box` is `[[x1, y1], [x2, y2], turn]`, `turn` in turns (0 or 0.125), and is turned about **its own centre**, not the
  cliff's position. Probed with a character at 21780 spots round all 20 pieces: no disagreement.

---

## CL1 (bridge): cliffs send their picture

**Goal:** a cliff's record has `tv`, its 1-based `graphics_variation`, beside `co`.

**Files:** `mod/scripts/u2d_variants.lua`, `docs/PROTOCOL.md`, `tests/world/12_u2d_variants_wind.py`.

**Steps:**
1. `M.add`: the type `cliff` gets `tv` as `simple-entity` does. Its doc comment says so.
2. PROTOCOL.md: `tv` also on a cliff, 1-based, to be taken modulo the pictures its piece has.

**Tests:** a cliff spawned with `graphics_variation=7` and a `cliff_orientation` has both `co` and `tv` 7 in its record. If the fake game lacks a cliff
prototype or `cliff_orientation`, add it to `tests/fake_factorio.lua`.

**Out of scope:** everything else.

---

## CL2 (client): the piece and its picture

**Goal:** every cliff is drawn with its own piece and picture.

**Files:** `client/crates/world/src/lib.rs`, `client/crates/assets/src/graphics.rs`, `client/crates/app/src/game.rs`, and wherever an `Entity` literal needs the new
field (the compiler names them).

**Interfaces:**
- `world`: `pub const CLIFF_PIECES: [&str; 20]`: the pieces as the dump names them, `"west_to_east"` and so on (from_to_to, the 12 pairs of different
  sides and the 8 with `none`).
- `Entity` gets `pub cliff: Option<&'static str>`: the entry of `CLIFF_PIECES` that `extra.co` names (its hyphens as underscores); None without `co` or
  for a name that isn't one.

**Steps:**
1. `EntityGraphics::from_prototype`, type `cliff`: the main picture's source is an object made of the prototype's `orientations`: each orientation's name with its
   `pictures`, as gates get theirs from two animations. `Selector::piece` then takes the piece by name, and the list picks `variation % count`.
   Without a piece it is the `west_to_east` one, as now (add `"west_to_east"` to `ALTERNATIVES`).
2. `game.rs`: a cliff's `piece` is `e.cliff` where the pieces of pipes and walls come from (`joint_looks`): before calling it, `match e.cliff`. Its `variation` is
   `e.variation` (0-based), else the position's, as for rocks.

**Out of scope:** collision (CL3); draw order (a tester compares it afterwards).

**Tests:**
- `world`: `co` `"none-to-south"` gives `Some("none_to_south")`; `"sideways"` and no `co` give None.
- `assets`: a cliff prototype with two orientations, one of two pictures and one of three: piece and variation pick the right `rect.file`; variation 7 of the one with two
  takes the second; no piece takes `west_to_east`.

---

## CL3 (client): cliffs block walking and building

**Goal:** the character stops at and slides along cliffs, and a building held over one shows red.

**Files:** `client/crates/world/src/walk.rs`, `client/crates/assets/src/collision.rs`, `client/crates/app/src/ground.rs`, `client/crates/app/src/placement.rs`,
`client/crates/app/src/game.rs` (the callers).

**Interfaces:**
- `walk.rs`, beside `Rect`:
  ```rust
  /// A box turned about its own centre, in tiles.
  #[derive(Debug, Clone, Copy, PartialEq)]
  pub struct TurnedBox { pub centre: [f64; 2], pub half: [f64; 2], /** Clockwise, in turns. */ pub turn: f64 }
  impl TurnedBox {
      /// Whether it overlaps `r` with some area (touching doesn't count).
      pub fn overlaps(&self, r: &Rect) -> bool
      /// The smallest upright box round it.
      pub fn bounds(&self) -> Rect
  }
  ```
- `collision.rs`: `pub struct CliffBox { pub centre: [f64; 2], pub half: [f64; 2], pub turn: f64 }` (relative to the cliff's position), and
  `pub fn cliff_boxes(proto: &Value) -> HashMap<String, CliffBox>`: by orientation name, from `collision_bounding_box` (`turn` absent: 0); orientations without one,
  or with an empty one, are left out.
- `CollisionDb` gets `pub cliffs: HashMap<String, HashMap<String, CliffBox>>`: by prototype name, only prototypes whose mask meets the character's.
- `BuildDb` gets the same field, for every cliff prototype.

**The overlap test** (separating axes), with `c = cos(turn * TAU)`, `s = sin(turn * TAU)`, `d` = `r`'s centre minus `centre`, `h` = `r`'s half size, `b` = `half`. They
overlap when all four hold:
- `|d.x| < h.x + b.x*|c| + b.y*|s|`
- `|d.y| < h.y + b.x*|s| + b.y*|c|`
- `|d.x*c + d.y*s| < b.x + h.x*|c| + h.y*|s|`
- `|-d.x*s + d.y*c| < b.y + h.x*|s| + h.y*|c|`

`bounds` is `centre` plus and minus `[b.x*|c| + b.y*|s|, b.x*|s| + b.y*|c|]`.

**Steps:**
1. `ground.rs`: `NearGround` also gathers the `TurnedBox`es of the cliffs (`e.cliff`, their prototype in `db.cliffs`) whose `bounds` overlap the square, and `blocked` asks
   them too. Ghosts are never cliffs.
2. `placement.rs`, `entity_obstacles`: an entity with `e.cliff` whose prototype is in the build data's cliffs, when the masks collide (`masks_collide`) and its
   `TurnedBox` overlaps `ours`: one obstacle for each tile whose square both the `TurnedBox` and `ours` overlap (`tiles_in(ours)`), as that tile's `Rect`, marked.
   The other rules (replacing, same spot) don't apply to it.
   Cliffs keep any entry they have in `db.entities`, but the ordinary box test skips them.
3. The two files' comments that say cliffs aren't checked are corrected.

**Out of scope:** cliff explosives; other turned boxes; the walking step itself (`step`).

**Tests:**
- `walk.rs`: `TurnedBox { centre: [0.75, 1.25], half: [0.7071, 1.7678], turn: 0.125 }` (an `east_to_south` cliff at the origin) against a box of half size 0.2 at these
  points: `[1.5, 0.5]` overlaps, `[0.0, 2.0]` overlaps, `[0.0, 0.0]` doesn't, `[2.0, 2.5]` doesn't. With `turn` 0 it agrees with `Rect::overlaps` on a few boxes, touching included.
- `collision.rs`: `cliff_boxes` reads the centre, half size and turn; a cliff that doesn't collide with the character isn't in `CollisionDb::cliffs`.
- `ground.rs`: a character beside a turned cliff is free at a corner of its `bounds` and blocked at its middle.
- `placement.rs`: a chest on a cliff's middle is blocked with its tile marked; one on a corner of its `bounds` that the turned box doesn't reach can be built.

---

**Acceptance (every client commit):** `cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`. Afterwards a tester captures the `cliffs`
scene and a natural cliff line against the game, before and after.
