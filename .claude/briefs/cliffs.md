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

**Files:** `mod/scripts/u2d_variants.lua`, `docs/PROTOCOL.md`, `tests/fake_factorio.lua`, `tests/world/12_u2d_variants_wind.py`,
`tests/world/07_belt_sim_switches.py`, `tests/world/01_world_belts_inserters.py`.

**Steps:**
1. `M.add`: the type `cliff` gets `tv` as `simple-entity` does. Its doc comment says so.
2. PROTOCOL.md, the `"tv"`, `"tc"` paragraph: a cliff also has `tv` (not `tc`), 1-based, to be taken modulo the number of pictures its piece has. Its
   sentence that anything else has neither stays true.

**Tests:** in `tests/fake_factorio.lua` `make_entity`, the `graphics_variation` condition (`proto.type == "tree" or proto.type == "simple-entity"`) also takes
`"cliff"`. In `12_u2d_variants_wind.py`, a `"cliff"` spawned with `graphics_variation=7, cliff_orientation="north-to-south"` has extra
`{"co": "north-to-south", "tv": 7}`. In `07_belt_sim_switches.py` the cliff's expected extra becomes `{"co": "west-to-east", "tv": 1}`, and in
`01_world_belts_inserters.py` `{"co": "north-to-west", "tv": 1}`. `tools/run-tests.sh` passes, but for the 18 known failures of the mock server's suite.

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
2. `game.rs`: `EntityLooks` gets `cliff: Option<&'static str>` (`None` in `EntityLooks::NONE`, `e.cliff` where the real entity's `EntityLooks` is built). In the `draw`
   closure: `let (piece, wall) = match looks.cliff { Some(c) => (Some(c), WallExtras::default()), None => joint_looks(&p.kind, x, y, dir16, looks.joined,
   joints) };`. `variation` is already `looks.variation`, else the position's: leave it. The ghost path is unchanged.

**Out of scope:** collision (CL3); draw order (a tester compares it afterwards).

**Tests:**
- `world`: `co` `"none-to-south"` gives `Some("none_to_south")`; `"sideways"` and no `co` give None.
- `assets`: a cliff prototype with `orientations.west_to_east` (two pictures) and `orientations.none_to_south` (three), every picture its own file name: piece and
  variation pick the right `rect.file`; piece `west_to_east` with variation 7 takes its second; no piece takes `west_to_east`.

---

## CL3 (client): cliffs block walking and building

**Goal:** the character stops at and slides along cliffs, and a building held over one shows red.

**Files:** `client/crates/world/src/walk.rs`, `client/crates/assets/src/collision.rs`, `client/crates/assets/src/building.rs`, `client/crates/app/src/ground.rs`,
`client/crates/app/src/placement.rs`.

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
- `collision.rs`: `#[derive(Debug, Clone, Copy, PartialEq)] pub struct CliffBox { pub centre: [f64; 2], pub half: [f64; 2], pub turn: f64 }` (relative to the cliff's
  position), and `pub fn cliff_boxes(proto: &Value) -> HashMap<String, CliffBox>`: by orientation name, from
  `orientations.<name>.collision_bounding_box` = `[[x1, y1], [x2, y2], turn]`. Don't use `box_of` (it returns None for three elements).
  `centre = [(x1+x2)/2, (y1+y2)/2]`, `half = [(x2-x1)/2, (y2-y1)/2]`, `turn` the third element or 0. Orientations without a box, or with zero width or height, are left out.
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
   them too. Ghosts are never cliffs. This comes before the `ids.get` lookup in `gather`'s loop (cliffs aren't in `ids`); `gather`'s signature and `blocking_ids` don't
   change. The `TurnedBox`'s centre is the entity's position plus `CliffBox::centre`.
2. `placement.rs`, `entity_obstacles`: an entity with `e.cliff` whose prototype is in the build data's cliffs, when the masks collide (`masks_collide`) and its
   `TurnedBox` overlaps `ours`: one obstacle for each tile whose square both the `TurnedBox` and `ours` overlap (`tiles_in(ours)`), as that tile's `Rect`, marked.
   An entity with `e.cliff` whose prototype name is in `db.cliffs` takes this branch, placed after the `masks_collide` check and before the ordinary box, and then
   `continue`s (no replacing or same-spot rules). Every other entity is handled as now. The `TurnedBox`'s centre is the entity's position plus `CliffBox::centre`.
3. The two files' comments that say cliffs aren't checked are corrected.

**Out of scope:** cliff explosives; other turned boxes; the walking step itself (`step`).

**Tests:**
- `walk.rs`: `TurnedBox { centre: [0.75, 1.25], half: [0.7071, 1.7678], turn: 0.125 }` (an `east_to_south` cliff at the origin) against a box of half size 0.2 at these
  points: `[1.5, 0.5]` overlaps, `[0.0, 2.0]` overlaps, `[0.0, 0.0]` doesn't, `[2.0, 2.5]` doesn't. With `turn` 0, centre
  `[0, 0]`, half `[1, 1]`: `overlaps` is false for `Rect` `[1,0]-[2,1]` (touching), true for `[0.5,0.5]-[1.5,1.5]`, false for `[2,2]-[3,3]`.
- `collision.rs`: `cliff_boxes` reads the centre, half size and turn; a cliff that doesn't collide with the character isn't in `CollisionDb::cliffs`.
- `ground.rs`: `db.cliffs["cliff"]["east_to_south"]` = centre `[0.75, 1.25]`, half `[0.7071, 1.7678]`, turn 0.125; a cliff entity (`cliff: Some("east_to_south")`) at
  (10, 10): `Rect [10.55,11.05]-[10.95,11.45]` is blocked, `[9.0,9.5]-[9.4,9.9]` is free.
- `placement.rs`: the same box in `db.cliffs`, plus a `db.entities["cliff"]` with layers `["object"]`; the cliff at (4, 4): a chest at (4.5, 5.5) is Blocked with
  `blocked_tiles` `[[4, 5]]`; at (3.5, 4.0) it is Buildable.

---

## CL4 (client): the lower half

Measured 2026-12-24 in the same capture: each orientation also has `pictures_lower`, as many as its `pictures`. The game draws the same entry of both lists, both centred
on the cliff, the lower one under the upper one (correlation 0.95 to 1.0 at offset 0 wherever enough of the lower picture shows). The client doesn't draw it.

**Files:** `client/crates/assets/src/graphics.rs`.

**Steps:**
1. `cliff_pieces(proto, list: &str)`: the list to take (`"pictures"` or `"pictures_lower"`). The main source uses `"pictures"`.
2. For type `cliff`, `under_parts` is `[cliff_pieces(proto, "pictures_lower")]`, left empty when no orientation has that list. The under parts are resolved with the same
   `Selector` as the main picture; if they aren't, say so in the report instead of changing it for other types.

**Tests:** the cliff test's prototype gets `pictures_lower` in both orientations (own file names, no shadow layer): the layers for a piece and variation are the lower
picture, then the upper one, both of the same entry; a cliff without `pictures_lower` gives the upper one alone.

---

**Acceptance (every client commit):** `cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`. Afterwards a tester captures the `cliffs`
scene and a natural cliff line against the game, before and after.
