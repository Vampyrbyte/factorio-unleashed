# Phase 3, round 5 briefs (look/20261207-215522)

Evidence and decisions: the user's notes in look/20261207-215522/results.md and their answers of
2026-12-07 (Shift while building only decides ghosts; drags across obstacles make two entrances;
pole wires come out of the game through the bridge, no extra surface; offshore pump squares over the
whole screen; power poles drag at wire reach).

## UB1 (bridge): Underground exits from the player's cursor; a ghost turned in place

Measured: in every belt drag across an obstacle the far underground is a second entrance (user,
look/20261207-215522). Real builds go through `as_player.build` (`build_from_cursor`) when the
character has a player. That path never applies `underground_type`; only the `create_entity` path
does, and the world tests that check exits have no player, so they never saw it. Also, a ghost build
where a ghost of the same entity already stands returns at once (`build_ghost`: `ghost_at(...)`), so
a mid-drag turn of a ghost head belt is lost ("the corners do not get put").

Goal: a real underground that should be an exit is built as an exit with a player present; a ghost
build on a same-name ghost facing another way turns that ghost.

Context: `mod/scripts/building.lua` (`underground_type` ~48, `build_ghost` ~392, `M.build` ~428:
the `as_player.build` call ~474), `mod/scripts/as_player.lua` (`M.build`), `mod/scripts/planners.lua`
(`M.rotate`: how a turned entity or ghost is reported to the client),
`tests/world/05_gear_console_audit.py` (~600-660: the "as player" build tests with `F.make_player`),
`tests/world/02_walking_combat_mining.py` (~1130-1160: underground and ghost build tests),
`tests/fake_factorio.lua` (the fake game).

Files: `mod/scripts/building.lua`, `tests/world/05_gear_console_audit.py`,
`tests/world/02_walking_combat_mining.py`, and `tests/fake_factorio.lua` only if step 2's test needs
`rotatable` on a fake ghost.

Steps:
1. In `M.build`, before the `as_player.build` call: when `proto.type == "underground-belt"` and
   `underground_type(surface, proto, position, direction) == "output"`, skip the `as_player.build`
   path (fall through to the script path below, which sets `spec.type`). Comment: build_from_cursor
   made an entrance here (seen live, 2.1.25), so an exit goes the script way.
2. In `build_ghost`: replace the early return on a ghost. `local g = ghost_at(surface, proto,
   position)`. If `g` and `g.direction ~= direction` and `proto.type ~= "underground-belt"` and
   `pcall(function() return g.rotatable end)` gives true: set `g.direction = direction`, report it
   to the client the same way `planners.rotate` reports a rotated ghost (read it; likely
   `tracker.changed(g)`), and return. If `g` otherwise, return (as now). A `same_entity(...)` still
   returns at once.
3. Tests:
   - 05 (with the player made by `F.make_player`, so builds go through the cursor): give 2
     underground-belt, send two builds facing east (`d: 4`) on one row, 3 tiles apart, at free tiles
     within reach (find them as the test near ~650 does with `free_at`). Check the far one's
     `belt_to_ground_type == "output"` and the near one's `"input"`.
   - 02: build a transport-belt ghost facing east (`d: 4`, `ghost: 1`) on a free tile, then a ghost
     build at the same spot facing north (`d: 0`). Check exactly one `entity-ghost` there, with
     `direction == 0`. A third ghost build there facing north changes nothing (still one ghost,
     direction 0). If the fake ghost has no `rotatable`, add it to the fake (true unless the inner
     prototype's flags have "not-rotatable").

Out of scope: the client; pipe-to-ground (no entrance/exit type).

Acceptance: `tools/run-tests.sh` passes. Without step 1 the new 05 check fails (the fake's
`build_from_cursor` makes entrances, as the game did).

## BD12: Shift while building makes ghosts; a mid-drag turn turns the head in place

Measured: the user (2026-12-07): while the build key is held, Shift only decides whether ghosts are
placed; a drag with Shift held goes on as ghosts ("continuing belts were built rather than
ghosted"). Today the ghost choice is fixed at the build key's press (`main.rs` ~591), and the turn's
head belt is sent as a ghost build even onto a real belt, which the bridge ignores (the turn is lost).

Goal: while a build key is held, holding Shift makes every build a ghost and letting go makes real
builds again; a mid-drag turn turns the head belt in place: a real head belt is turned by a real
build over it (the bridge turns the same entity at no cost), a ghost head stays a ghost (UB1 turns
it).

Context: `client/crates/app/src/main.rs` (~586-603: `shift`, `work_out_preview`,
`turn_with_hand`, `build_with_hand`; the rotate loop ~507-521), `game.rs` (`turn_belt_drag` ~726,
`drag_build` ~645, `self.belts` = real belts by tile, `self.ghost_belts` = ghost belts),
`control.rs` (`BuildMode`, its tests).

Files: `control.rs`, `game.rs`, `main.rs`.

Interfaces:
```rust
// control.rs
/// Whether builds are ghosts this frame: with a build key held, when its mode is a ghost mode
/// (Ghost, SuperForced) or Shift is held now; with none held, when Shift is held now.
pub fn ghost_builds(build: Option<BuildMode>, shift_now: bool) -> bool;

// game.rs (free function, next to turn_belt_drag)
/// Whether a mid-drag turn's head build is a ghost: only for a ghost turn onto a head that is not a
/// real belt (a real head is turned by a real build over it, which costs nothing).
fn head_turn_ghost(turn_ghost: bool, head_real: bool) -> bool { turn_ghost && !head_real }
```

Steps:
1. `ghost_builds`: `match build { Some(m) => m != BuildMode::Normal || shift_now, None => shift_now }`.
   In `main.rs` replace the `let shift = match ...` block with `let shift =
   ghost_builds(self.controls.build, self.modifiers.shift_key());` and update its comment.
2. `turn_belt_drag`: after `drag.turn(dir)` succeeds, `let head = drag.head(); let head_real =
   self.belts.node((head[0], head[1])).is_some();` and the first command is `self.drag_build(&item,
   head, drag.dir(), head_turn_ghost(ghost, head_real), super_forced)`. The burst towards the cursor
   stays as it is (ghosts when `ghost`). Update the doc comment.
3. Tests: `ghost_builds`: (None,false)->false, (None,true)->true, (Some(Normal),false)->false,
   (Some(Normal),true)->true, (Some(Ghost),false)->true, (Some(SuperForced),false)->true.
   `head_turn_ghost`: (true,true)->false, (true,false)->true, (false,false)->false, (false,true)->false.

Out of scope: the bridge; `turn_towards`; belt_drag.rs.

Acceptance: `cargo test -p unleashed` passes (the app crate; check its package name in
`client/crates/app/Cargo.toml`), `cargo clippy --all-targets` clean.

## PV1: The preview over an identical entity is red; a red preview animates over its marks

Measured: the user: a belt preview over a belt of the same type facing the same way is red in the
game (it would change nothing), green when it would turn it; a red preview's belt keeps moving and is
drawn over the colliding thing. Code: `placement::entity_obstacles` skips any same-name entity at the
exact spot (`at_spot && same`), whatever its direction, so the preview is green; `preview_look` makes
a blocked preview still (`animated: false`); the collision marks are keyed after everything on the
AirObject layer (`collision_mark_at`: row `i64::MAX - 1`), so they cover the preview.

Goal: an identical entity (same name, same spot, same direction) blocks the preview, with its marks;
a blocked preview animates as a buildable one does; the marks draw under the preview.

Context: `client/crates/app/src/placement.rs` (`entity_obstacles` ~157-200, test helpers `db()`
~323, `entity()` ~358), `game.rs` (`preview_look` ~1733 and its test ~2200), `graphics.rs`
(`collision_mark_at` ~1299).

Files: `placement.rs`, `game.rs`, `graphics.rs`.

Steps:
1. `entity_obstacles`: the skip becomes `if at_spot && ((same && e.dir != dir) || (!same &&
   replaces(proto, dir, theirs, e.dir))) { continue; }`. Comment: the same entity facing the same
   way changes nothing, so the game shows it red; facing another way it would turn it.
2. `preview_look`: the Blocked arm gets `animated: true`. Update its test's `blocked` value.
3. `collision_mark_at`: row and column `i64::MIN + 1` instead of `i64::MAX - 1` (same pass, same
   AirObject layer), so the marks sort before the preview on that layer. Update the comment.
4. Tests (placement.rs, with its helpers): a transport belt at (5.5, 5.5) facing east (dir 4):
   `check` for a transport belt at (5.5, 5.5) dir 4 -> `Verdict::Blocked` and `blocked_tiles` ->
   `[[5, 5]]`; dir 0 -> `Verdict::Buildable`. In graphics.rs: `collision_mark_at([0, 0], [0.0, 0.0],
   0).1` has row `i64::MIN + 1` and column `i64::MIN + 1`.

Out of scope: the drag (`drag_spot` handles belts itself); the bridge.

Acceptance: `cargo test -p unleashed` passes, clippy clean.

## GL1: Placed ghosts under the objects; previews stay on top

Measured: the user: ghosts are not drawn over the player in the game. Code: every ghost and every
ghost preview is in `GHOST_PASS` (3), drawn into the ghost buffer and laid over the frame after all
objects (`render/src/lib.rs` ~632-690), so a ghost covers the character.

Goal: placed ghosts are laid over the frame after the ground and shadows and before the objects;
ghost previews (Shift / too far / no items) stay after the objects, as now.

Context: `client/crates/app/src/graphics.rs` (pass constants ~170-181, `place` ~567,
`place_under_cap` ~588-620, `ghost_placed` ~1306, tests ~1883-1910, sort-key literals for the
objects pass: grep `(2, RenderLayer` and `.0 = 2`), `game.rs` (~1354-1370 placed ghosts and their
caps, ~1607-1620 the preview's caps), `client/crates/render/src/lib.rs` (~630-690 the passes,
`shadow_run` ~780, `ghost_run` ~790, tests ~810), `render/src/sprite_pass.rs` (flags ~24-33).

Files: `graphics.rs`, `game.rs`, `render/src/lib.rs`, `render/src/sprite_pass.rs`.

Interfaces:
```rust
// sprite_pass.rs (exported like the other flags)
/// A placed ghost (with SPRITE_GHOST): laid over the frame before the objects, not after.
pub const SPRITE_GHOST_UNDER: u32 = 32;

// graphics.rs
const SHADOW_PASS: u8 = 1;
const PLACED_GHOST_PASS: u8 = 2;
const OBJECT_PASS: u8 = 3;
const GHOST_PASS: u8 = 4; // ghost previews
const LIGHT_PASS: u8 = 5;
pub fn ghost_placed(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize, tint: [f32; 4],
    layer: Option<RenderLayer>, preview: bool);
// place_under_cap: a new `preview: bool` parameter right after `ghost: bool`.

// render/src/lib.rs
/// The two ghost runs in a frame's sprites (ground, shadows, placed ghosts, objects, ghost
/// previews, lights): placed ghosts are the run with SPRITE_GHOST_UNDER, previews the run with
/// SPRITE_GHOST and without SPRITE_GHOST_UNDER. A missing run is `(0, 0)` for placed ghosts and
/// `(lights, lights)` for previews.
fn ghost_runs(sprites: &[SpriteInstance], lights: u32) -> ((u32, u32), (u32, u32));
```

Steps:
1. Renumber the passes as above. Replace every objects-pass literal `2` in sort keys in app/src with
   `OBJECT_PASS` (the ground pass stays 0). Keep `const { assert!(...) }` checks in step.
2. `ghost_placed`: `preview` true -> `key.0 = GHOST_PASS`, flags `|= SPRITE_GHOST`; false ->
   `key.0 = PLACED_GHOST_PASS`, flags `|= SPRITE_GHOST | SPRITE_GHOST_UNDER`. In `place`, call it
   with `preview = e.layer.is_some()` (a preview always has a layer; a placed ghost has none; say so
   in a comment). `place_under_cap` passes its `preview` on. game.rs: the placed ghosts' caps
   (~1366) pass `false`; the preview's caps (~1611) pass `true`.
3. Renderer: compute `lights`, then `(under, over) = ghost_runs(..)`. Draw the ground `0..ground`
   and the shadows as now, with `(ground, shadows) = shadow_run(&sprites[..first])` where `first`
   is `under.0` when `under` is not empty, else `over.0`. If `under` is not empty: fill the ghost
   buffer with `under` and apply it. Then the objects and boxes: from `max(shadows, under.1)` to
   `over.0`. If `over` is not empty: fill the ghost buffer (cleared again) with `over` and apply.
   Factor "clear the ghost buffer, draw a range into it, lay it over the frame" into one helper used
   twice. Keep debug asserts that each run is contiguous.
4. Tests: graphics.rs: the pass-order test checks 1 < PLACED_GHOST_PASS < OBJECT_PASS < GHOST_PASS <
   LIGHT_PASS and its sorted passes; `ghost_placed` with `preview: true` -> GHOST_PASS and flags
   SPRITE_GHOST; with `false` -> PLACED_GHOST_PASS and SPRITE_GHOST | SPRITE_GHOST_UNDER. lib.rs,
   replacing `ghost_run`'s test (U = SPRITE_GHOST | SPRITE_GHOST_UNDER, G = SPRITE_GHOST,
   S = SPRITE_SHADOW, L = SPRITE_LIGHT, 0 = object): `[]`, lights 0 -> ((0,0),(0,0));
   `[S, U, U, 0, G, L]`, lights 5 -> ((1,3),(4,5)); `[0, G]`, lights 2 -> ((0,0),(1,2));
   `[U, 0]`, lights 2 -> ((0,1),(2,2)).

Out of scope: ghost colours and the ghost shader (GS1).

Acceptance: `cargo test` (the client workspace) passes, `cargo clippy --all-targets` clean.
Capture (tester): the `ghosts` case's MAE is not worse than its baseline.

## AS1: Prototype data for round 5 (poles, fluid boxes, underground and placement pictures)

Goal: the assets crate reads everything the round 5 client briefs draw from the prototype dump:
wire reach and supply-area pictures of poles, every entity's fluid box connections with their
pictures, the underground gap pictures and tints, the placement-spot picture, the fluid arrows.
Parsing only; nothing draws yet.

Measured (data-raw-dump, base 2.1.25): `small-electric-pole.maximum_wire_distance` 7.5,
`radius_visualisation_picture` (12x12); `underground-belt.underground_sprite` (yellow triangle,
`__core__/graphics/arrows/underground-lines.png` x 64); utility-sprites `fluid_indication_arrow`,
`fluid_indication_arrow_both_ways`, `underground_pipe_connection`; utility-constants
`underground_belt_max_distance_tint` and `underground_pipe_max_distance_tint` [0, 1, 0, 1];
`offshore-pump.placeable_position_visualization`; fluid boxes: `assembling-machine-2.fluid_boxes`
(input `{flow_direction: input, direction: 0, position: [0, -1]}`, output `{direction: 8, position:
[0, 1]}`, each with `pipe_picture` and `pipe_covers` as north/east/south/west sprites);
`offshore-pump.fluid_box` (`{position: [0, 0], direction: 8, flow_direction: output}`, covers, no
pipe_picture); `pipe-to-ground.fluid_box.pipe_connections` (`{direction: 0, position: [0, 0]}` and
`{connection_type: underground, direction: 8, position: [0, 0], max_underground_distance: 10}`).

Context: `client/crates/assets/src/lib.rs` (`GraphicsDb`, `from_dump` ~105-125), `power.rs`
(`PowerDb`), `cursor.rs` (`utility_layer`), `graphics.rs` (`single_layer` ~730, `Layer`),
`building.rs` (`colour` ~323: accepts 0-1 and 0-255 colours, arrays and objects).

Files: `assets/src/lib.rs`, `assets/src/power.rs`, new `assets/src/fluid.rs`, `assets/src/building.rs`
(only to make `colour` `pub(crate)`).

Interfaces:
```rust
// power.rs, new PowerDb fields
/// Poles by name: how far their copper wires reach (`maximum_wire_distance`, > 0 only).
pub wire_reach: HashMap<String, f64>,
/// Poles by name: the supply area's picture (`radius_visualisation_picture`).
pub radius_picture: HashMap<String, Layer>,

// lib.rs, new GraphicsDb fields
pub fluid_arrow: Option<Layer>,          // utility fluid_indication_arrow
pub fluid_arrow_both: Option<Layer>,     // utility fluid_indication_arrow_both_ways
pub underground_pipe_line: Option<Layer>,// utility underground_pipe_connection
pub underground_belt_max_tint: [f32; 4], // utility-constants, default [0, 1, 0, 1]
pub underground_pipe_max_tint: [f32; 4], // utility-constants, default [0, 1, 0, 1]
/// Underground belts by name: the picture on each tile between an entrance and its exit.
pub underground_sprite: HashMap<String, Layer>,
/// Entities by name: the picture on each spot they could be placed (`placeable_position_visualization`).
pub placeable_spot: HashMap<String, Layer>,
pub fluid: fluid::FluidDb,

// fluid.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow { Input, Output, InputOutput }
#[derive(Clone, Debug)]
pub struct FluidConn {
    /// Its tile's offset from the entity's position, the entity facing north (tiles).
    pub pos: [f64; 2],
    /// Which way it leads out, the entity facing north (16-way: 0, 4, 8, 12).
    pub dir16: u8,
    pub flow: Flow,
    /// An underground connection (pipe-to-ground's far side): `max_underground` tiles at most.
    pub underground: bool,
    pub max_underground: u32,
    /// Its fluid box's `pipe_picture` and `pipe_covers` (north/east/south/west sprites), if any.
    pub picture: Option<Value>,
    pub covers: Option<Value>,
}
#[derive(Clone, Debug, Default)]
pub struct FluidBoxes {
    pub conns: Vec<FluidConn>,
    /// `fluid_boxes_off_when_no_fluid_recipe`.
    pub off_without_recipe: bool,
}
#[derive(Clone, Debug, Default)]
pub struct FluidDb { pub by_name: HashMap<String, FluidBoxes> }
impl FluidDb { pub fn from_dump(dump: &Value) -> Self; }
/// Connection `c` of an entity at `at` (tiles) facing `dir16` (0, 4, 8, 12), flipped first when
/// `mirror`: (its tile's centre, the neighbouring tile it leads to, its direction).
pub fn placed(c: &FluidConn, at: [f64; 2], dir16: u8, mirror: bool) -> ([f64; 2], [f64; 2], u8);
```

Steps:
1. `colour` in building.rs becomes `pub(crate)`.
2. power.rs: in the existing loop, `maximum_wire_distance` (> 0) -> `wire_reach`;
   `radius_visualisation_picture` through `crate::graphics::single_layer` -> `radius_picture`.
3. fluid.rs `from_dump`: for every prototype (all types), the boxes are `fluid_box` (object),
   `fluid_boxes` (array), `input_fluid_box`, `output_fluid_box` (objects), in that order. For each
   box, each entry of `pipe_connections`: skip `connection_type == "linked"`; `underground` when it
   is "underground" (then `max_underground` from `max_underground_distance`, default 0); `dir16` from
   `direction` (default 0); `pos` from `position`, or when absent `positions[0]`, else skip; `flow`
   from `flow_direction` ("input", "output", else InputOutput). `picture` and `covers` are the box's
   `pipe_picture` / `pipe_covers` cloned. Keep a prototype only when it has at least one connection.
   `off_without_recipe` from `fluid_boxes_off_when_no_fluid_recipe` (default false).
4. `placed`: `[x, y] = c.pos`, `d = c.dir16`; when `mirror`: `x = -x`, `d = (16 - d) % 16`. Then turn
   `dir16 / 4` quarter turns clockwise, each `[x, y] -> [-y, x]`, and `d = (d + dir16) % 16`. The
   tile is `at + [x, y]`; the neighbour is the tile plus the step for `d` (0: [0, -1], 4: [1, 0],
   8: [0, 1], 12: [-1, 0]).
5. lib.rs: the new fields filled in `from_dump` (utility sprites with `cursor::utility_layer`, tints
   from `utility-constants.default` with `building::colour`, `underground_sprite` from every
   `underground-belt` prototype's `underground_sprite`, `placeable_spot` from any prototype's
   `placeable_position_visualization`, both through `single_layer`).
6. Tests (json! dumps in the style of the existing ones):
   - `placed`: AM2's input `{pos [0, -1], dir16 0}` at [10.5, 10.5] facing east (4) -> ([11.5, 10.5],
     [12.5, 10.5], 4); facing south (8) -> ([10.5, 11.5], [10.5, 12.5], 8). A connection
     `{pos [1, 0], dir16 4}` mirrored, facing north -> ([9.5, 10.5], [8.5, 10.5], 12).
   - `from_dump` with the AM2-like `fluid_boxes` above: 2 conns, flows Input then Output, dir16 0 and
     8, `off_without_recipe` true when set. The pipe-to-ground-like box: 2 conns, the second
     `underground` with `max_underground` 10. A prototype without connections is absent.
   - power: `wire_reach["small-electric-pole"] == 7.5` from a minimal dump; a radius picture parsed.
   - lib: the tints read from a dump with `underground_belt_max_distance_tint: [0, 1, 0, 1]`, and the
     default when absent.

Out of scope: drawing; the app crate.

Acceptance: `cargo test -p unleashed-assets` (check the name in its Cargo.toml) passes, clippy clean.

## PW1 (bridge): The copper wires a pole would make, read from the game

Measured (2026-12-07, Factorio 2.1.25 headless, a test mod): an `entity-ghost` of a pole made by
`create_entity` gets exactly the copper wires a real pole built at the same spot gets, in all 8
layouts tried (two in reach, a chain, a pre-wired triangle, mixed pole types, a ring of 8 where only
3 are wired). `auto_connect_up_to_n_wires` is 5 for small and medium poles. The user: the preview's
wires must come from the game (no rule reimplemented, no extra surface).

Goal: a `pole_wires` command answers which poles a pole of the item would wire to at a spot, by
making a ghost there, reading its copper wires and destroying it in the same tick.

Context: `mod/scripts/session.lua` (`handlers` ~617-830), `mod/scripts/building.lua` (`snap` ~29,
`grid_size` ~39: copy their logic, do not require them across modules if they are local),
`mod/scripts/registry.lua` (`place_result`), `mod/scripts/puppet.lua` (`get`, `surface`),
`mod/scripts/transport.lua` (`send_text` ~301), `tests/world/` (a test file in the style of the others),
`tests/fake_factorio.lua`.

Files: new `mod/scripts/pole_probe.lua`, `mod/scripts/session.lua` (one handler line and its
`require`), a new `tests/world/NN_pole_probe.py` (next free number), and `tests/fake_factorio.lua`
only if the fake lacks what the test needs.

Steps:
1. `pole_probe.lua`, `M.wires(cmd)`; cmd `{item, x, y (1/256 tiles, the cursor), i (request id)}`.
   `c = puppet.get()`; none -> return. `proto = registry.place_result(prototypes.item[item])`; nil or
   `proto.type ~= "electric-pole"` -> return (no reply). Position snapped as `M.build` snaps it
   (`snap(fx / 256, w, grid)` with the prototype's tile width/height and build grid).
2. `local g = surface.create_entity({ name = "entity-ghost", inner_name = proto.name, position =
   position, force = c.force })` (no `raise_built`, no `player`: no events, no undo entry). Read
   `g.get_wire_connector(defines.wire_connector_id.pole_copper, false)`; for each of its
   `connections`, `o = conn.target.owner`: skip `o.type == "entity-ghost"`, else collect
   `o.unit_number`. Then `g.destroy()`. Wrap the reads in pcall so the ghost is always destroyed.
   No ghost (blocked spot) -> an empty list.
3. Reply: `transport.send_text("pwr", ',"i":' .. i .. ',"x":' .. x .. ',"y":' .. y .. ',"w":[' ..
   table.concat(units, ",") .. "]")` with `x`, `y` the snapped position in 1/256 tiles (integers).
4. Comment at the top: why (the client draws the wires a pole would make; the game's own choice,
   measured equal to a real build's), and that nothing stays: the ghost is made and destroyed in one
   tick, raises no events and adds no undo entry.
5. `session.lua`: `handlers.pole_wires = pole_probe.wires`.
6. Test: send `pole_wires` for a small-electric-pole next to a real pole (spawned the way other tests
   do). Check: a `pwr` reply with the request's `i`, the snapped `x`/`y`, a `w` list; and no
   `entity-ghost` left on the surface afterwards. If the fake's ghosts have no copper connector, give
   the fake one that connects to real poles within `maximum_wire_distance` (test-only), and check
   `w` holds that pole's unit number. A non-pole item gets no reply.

Out of scope: the client.

Acceptance: `tools/run-tests.sh` passes.

## FL1 (bridge): Which fluid connections of a machine are joined

Goal: every non-pipe entity with fluid boxes sends which of its active pipe connections are joined
to something and which are open, so the client draws pipe pictures and covers from the game's state.

Context: `mod/scripts/world_chunk.lua` (`pipe_mask` ~20: how connections are read in 2.1;
`extra_of_type` ~125), `mod/scripts/registry.lua` (`is_pipe`, `is_fluid`, `pipe_types` ~403,
`fluid_set`), `mod/scripts/tracker.lua` (`refresh_pipes_near` ~68, `fluid_neighbours_changed` ~86),
`tests/fake_factorio.lua` (`get_fluid_box_pipe_connections` set by the harness, ~132),
the existing pipe-mask tests (grep `pc` in tests/world).

Files: `world_chunk.lua`, `registry.lua` (a `fluid_types()` list like `pipe_types()`, if missing),
`tracker.lua`, a test file in tests/world.

Steps:
1. `fluid_ends(entity)`: for `i = 1, entity.fluids_count`, each `c` of
   `entity.get_fluid_box_pipe_connections(i)` with `c.connection_type == "normal"`: the offset
   `fixed(c.target_position.x - p.x), fixed(c.target_position.y - p.y)` (1/256 tiles, integers, as
   the module's fixed helper rounds). Joined (`c.target` not nil) -> list `fk`; open -> list `fo`.
   Both flat `[x1, y1, x2, y2, ...]`. Return `{ fk = ..., fo = ... }` (each omitted when empty; nil
   when both are empty).
2. `extra_of_type`: after the pipe branch, `if registry.is_fluid(t) then` merge `fluid_ends`
   (pcall) into the extra the type would otherwise get (an entity can have another extra too: build
   the type's extra first, then add `fk`/`fo` to it, or return them alone when it has none).
3. tracker: where pipes near a changed fluid entity are refreshed, also refresh non-pipe fluid
   entities near it (the same box), so a machine's `fk`/`fo` follows a pipe built or removed beside it.
4. Test: a fake assembling machine with two connections, one with a target and one without (set the
   way the pipe tests set connections): its record's extra has `fk` = the joined one's offset and
   `fo` = the open one's. Building a fake pipe beside an entity re-sends it (an `upd`).

Out of scope: recipes changing which boxes are active (a later round); the client.

Acceptance: `tools/run-tests.sh` passes.

## PD1: Power poles dragged at wire reach (after AS1)

Measured: the user (2026-12-07): dragging a pole with the build key held places each pole at the
farthest spot within wire reach of the previous one, not on every tile; if that spot can't be built,
the one before it (still within reach) is used; the same for ghosts. Today non-belt drags build
on every free spot (`control::build_due`).

Goal: a held build key with a pole in the hand builds the first pole at the press (or the first
buildable spot) and then a pole each time the cursor moves out of wire reach of the last one, at the
last buildable spot the cursor passed within reach.

Context: `client/crates/app/src/main.rs` (`build_with_hand` ~790-830), `control.rs` (`Controls`,
`stop_building` ~106, `build_due`), `game.rs` (`build_command`, `belt_drag_start`), `belt_drag.rs`
(`start_due`), assets `power.rs` (`PowerDb.wire_reach`, from AS1), `placement.rs` (`Preview`).

Files: new `client/crates/app/src/pole_drag.rs`, `main.rs`, `control.rs`, `game.rs`.

Interfaces:
```rust
// pole_drag.rs
/// A drag of power poles: where the last one went, how far a wire reaches, and the farthest
/// buildable spot the cursor has passed within reach of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PoleDrag { last: [f64; 2], reach: f64, candidate: Option<[f64; 2]> }
impl PoleDrag {
    pub fn start(at: [f64; 2], reach: f64) -> Self;
    /// The preview is now at `pos` (snapped, tiles); `can_build`: it could be built there. Some(spot)
    /// when a pole is due: the cursor left wire reach of the last pole and a buildable spot within
    /// reach was passed (that spot; it becomes the last pole).
    pub fn step(&mut self, pos: [f64; 2], can_build: bool) -> Option<[f64; 2]>;
}
// game.rs
/// How far the copper wires of pole entity `entity` reach (AS1's `PowerDb.wire_reach`); None for
/// anything else or without graphics data.
pub fn pole_reach(&self, entity: &str) -> Option<f64>;
// control.rs: Controls gets `pub pole_drag: Option<PoleDrag>`, set to None in `stop_building`.
```

Steps:
1. `step`: `d = dist(last, pos)`. If `d <= reach + 1e-9`: if `can_build && pos != last` then
   `candidate = Some(pos)`; return None. Else (out of reach): `let spot = candidate.take()?;`
   `last = spot;` then if `dist(last, pos) <= reach + 1e-9 && can_build && pos != last` set
   `candidate = Some(pos)`; return `Some(spot)`.
2. `build_with_hand`: after `fp` is worked out and before the belt logic, `if let Some(reach) =
   game.pole_reach(&p.entity)`: clone the preview `p`; `can = start_due(p.verdict, p.ghost)`.
   - `pressed`: send `build_command(&p)` and set `c.pole_drag = can.then(|| PoleDrag::start(p.pos, reach))`.
   - else if `c.pole_drag` is Some: if `step(p.pos, can)` gives `spot`, send `build_command` of the
     preview moved to `spot` (`Preview { pos: spot, ..p.clone() }`).
   - else if `can`: send `build_command(&p)` and start the drag there.
   Then return (no belt drag, no `build_due` for poles). With no pole in the hand set
   `c.pole_drag = None`.
3. Tests (pole_drag.rs), reach 7.5, start [0.5, 0.5]: steps x = 1.5 .. 7.5 (y 0.5), all buildable,
   give None; step 8.5 gives Some([7.5, 0.5]); then 9.5 .. 14.5 give None and 15.5 gives
   Some([14.5, 0.5]). With 6.5 and 7.5 not buildable: 8.5 gives Some([5.5, 0.5]). With nothing
   buildable in reach: 8.5 gives None, and a later buildable 9.0 still gives None (out of reach of
   the last pole, no candidate). A diagonal: start [0.5, 0.5], steps [5.5, 5.5] (d 7.07, buildable)
   then [6.5, 6.5] (d 8.49) gives Some([5.5, 5.5]).

Out of scope: wires and the supply area (PV2); belts.

Acceptance: `cargo test -p unleashed` passes, clippy clean. Live (planner): drag small poles in a
line: one every 7 tiles; with a chest on the 7th tile, the pole goes on the 6th.

## PS3: Where an offshore pump could go, over the whole screen (after AS1)

Measured: the user: with an offshore pump in the hand the game marks every spot a pump could go
with a green square (its `placeable_position_visualization`), judged by the tiles only (existing
pumps and other entities are ignored), over the whole screen; belts, undergrounds, splitters and
other buildings are drawn over the squares.

Goal: while the hand holds an entity with a `placeable_position_visualization` (AS1's
`GraphicsDb.placeable_spot`), that picture is drawn at every spot in view where the entity's tile
rules pass in any of the four directions.

Context: `client/crates/app/src/placement.rs` (`placed_box` ~118, `tile_failures` ~231: make both
`pub(crate)`), `game.rs` (`work_out_preview`, the scene code where the preview is placed ~1575, the
view bounds `lo`/`hi` used for poles ~950), `graphics.rs` (`push_layer`, `place_indication` as the
pattern for drawing a `Layer` at a point), building.rs `BuildProto::snapped`.

Files: new `client/crates/app/src/place_spots.rs`, `placement.rs`, `game.rs`, `graphics.rs`.

Interfaces:
```rust
// place_spots.rs
/// The spots (snapped positions, tiles) in the tiles lo..=hi where `proto` passes its tile rules
/// facing some direction (0, 4, 8, 12), each once, sorted.
pub fn spots(world: &World, db: &BuildDb, proto: &BuildProto, lo: [i64; 2], hi: [i64; 2]) -> Vec<[f64; 2]>;
// graphics.rs
/// Draws `layer` (a placement-spot picture) at each spot, under the belts and buildings: sort key
/// (0, RenderLayer::Floor, i64::MIN, i64::MIN, i as u16) (the ground pass, below transport belts).
pub fn place_spots(&mut self, entity: &str, spots: &[[f64; 2]], out: &mut Vec<(SortKey, SpriteInstance)>);
```

Steps:
1. `spots`: for each tile (x, y) in range and each dir in [0, 4, 8, 12]: `pos =
   proto.snapped([x + 0.5, y + 0.5], dir)`; keep it when `tile_failures(world, db, proto, pos, dir,
   &placed_box(proto.collision_box, dir, pos)).is_empty()` and its tiles are all loaded (a missing
   chunk counts as failing: check what `tile_failures` does with unknown tiles and say so in a
   comment). Dedupe by `((pos[0] * 256).round(), (pos[1] * 256).round())`.
2. Game: a cache `spot_cache: Option<(String, [i64; 4], Vec<[f64; 2]>)>` keyed by the entity name
   and the view's tile bounds; recomputed only when the key changes. Only when the hand's entity has
   a `placeable_spot` picture.
3. Scene: draw them with `place_spots` (the picture's own shift and size, no rotation, no tint).
4. Tests (place_spots.rs, with placement.rs's test helpers or a small world): a 1x2 entity whose
   rules need ground under its centre and water in the 2x1 area in front, on a map with a straight
   shore (water for y < 0, ground for y >= 0, x 0..5): the spots are exactly the ground tiles of
   row y = 0 (x 0..5) at their snapped positions; rows further inland give none. An entity already
   standing on a spot does not remove it.

Out of scope: the pump's own preview check (unchanged).

Acceptance: `cargo test -p unleashed` passes, clippy clean. Live (planner): pump in the hand at the
shore: green squares along the whole visible shore, under belts.

## UH1: Undergrounds in the hand pair up: the exit shows, the gap is marked (after AS1)

Measured: the user: holding an underground belt beyond an entrance, the preview is the exit, the
tiles between are marked, and pipe-to-ground works the same with its own picture. The data (user's
choice, follow it): each tile between gets the underground's `underground_sprite` (belts) or
the utility `underground_pipe_connection` (pipes), tinted with `underground_belt_max_distance_tint` /
`underground_pipe_max_distance_tint` (green) when the pair is exactly at max distance; nothing
beyond max distance (then the preview is an entrance). The entrance gets the white cursor box.
The bridge's rule for which end a new underground belt is (`underground_type`): the nearest
underground belt of the same name behind it, facing the same way, within max distance; an entrance
-> this is its exit. Pipe-to-ground: the user said building one switches the hand to the opposite;
for pipes that is the hand turned round (dir + 8), so the next one faces back at it.

Goal: the preview of an underground belt shows the exit and the gap markers when it would pair; a
pipe-to-ground preview shows the gap markers when a pipe-to-ground facing it is within reach behind
it, and building a pipe-to-ground from the hand turns the hand round.

Context: `client/crates/app/src/game.rs` (`work_out_preview` ~588, the preview's drawing ~1575-1640:
`tinted(..., false /* belt output */, ...)`, `place_cursor_box_kind`), `placement.rs` (`Preview`),
world entities (`Entity.belt_output`, `ghost`, `dir`, `proto`; `World.entity_protos`), assets
`BuildProto.max_distance` (underground belts), AS1's `FluidDb` (pipe-to-ground's underground
connection `max_underground`), `GraphicsDb.underground_sprite`, `underground_pipe_line`,
`underground_belt_max_tint`, `underground_pipe_max_tint`, `main.rs` `build_with_hand`, `hand.rs`
(`set_dir`).

Files: new `client/crates/app/src/underground_hand.rs`, `game.rs`, `placement.rs`, `graphics.rs`, `main.rs`.

Interfaces:
```rust
// underground_hand.rs
/// Belts: looking back from `tile` against `dir` (0 north .. 3 west) up to `max` tiles, the nearest
/// underground of the hand's name facing `dir` (`at` gives (is exit, dir 0..3) of one on a tile).
/// Some(distance) when it is an entrance (the preview is its exit); None otherwise.
pub fn belt_partner(tile: [i64; 2], dir: u8, max: u32, at: impl Fn([i64; 2]) -> Option<(bool, u8)>) -> Option<u32>;
/// Pipes: looking from `tile` towards dir + 2 (its underground side) up to `max` tiles, the nearest
/// pipe-to-ground of the hand's name; Some(distance) when it faces dir + 2 (its underground side
/// points back here). `at` gives its dir (0..3).
pub fn pipe_partner(tile: [i64; 2], dir: u8, max: u32, at: impl Fn([i64; 2]) -> Option<u8>) -> Option<u32>;
// placement.rs Preview: new field
/// An underground's partner: how far behind it the one it would pair with is (see underground_hand).
pub pair: Option<u32>,
// graphics.rs
/// Draws `layer` on each tile from `from` (exclusive) `n - 1` tiles on in `dir` (0..3), turned to
/// `dir`, tinted `tint`: sort key (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, i64::MIN + 2, i).
pub fn place_gap(&mut self, layer: &Layer, from: [i64; 2], dir: u8, n: u32, tint: [f32; 4], out: &mut Vec<(SortKey, SpriteInstance)>);
```

Steps:
1. `belt_partner`: for k in 1..=max, tile - k * step(dir): `at` Some((exit, d)) with `d == dir`:
   return `(!exit).then_some(k)`; other directions are skipped (the bridge's rule). None at the end.
   `pipe_partner`: for k in 1..=max, tile + k * step((dir + 2) % 4): `at` Some(d): return
   `(d == (dir + 2) % 4).then_some(k)` (the nearest one decides). None at the end.
2. `work_out_preview`: for an `underground-belt` or `pipe-to-ground` entity, gather the
   undergrounds of that name on the line (real entities with that proto, and ghosts whose `ghost`
   is that proto id; belts' exit flag from `belt_output`) into a map by tile, and set `pair`. Max:
   `BuildProto.max_distance` for belts, the pipe's underground connection `max_underground` for
   pipes. Other entities: `pair: None`.
3. Drawing: an underground belt preview with `pair` is drawn as the exit (`belt_output` true). With
   `pair = Some(k)`: `place_gap` from the preview's tile, `n = k`, direction back towards the partner
   (belts: `(dir + 2) % 4`; pipes: `(dir + 2) % 4`), the belt's `underground_sprite` or
   `underground_pipe_line`, tint the max tint when `k == max`, else white; the partner tile gets
   `place_cursor_box_kind(BoxKind::Related, its one-tile box, 30, ..)`. Rotation of the picture:
   `dir as f32 * FRAC_PI_2` for the direction the pair runs (preview -> partner reversed: the
   picture points the way the belt goes, entrance -> exit, i.e. `dir`).
4. `build_with_hand` (main.rs): after sending a build (a press, not a drag) whose entity is a
   `pipe-to-ground`, turn the hand: `game.hand.set_dir((game.hand.dir + 8) % 16)` (make the function
   take `&mut Game` if needed).
5. Tests (underground_hand.rs): belts east (dir 1) from [10, 0], max 5: an entrance facing east at
   [7, 0] -> Some(3); an exit there -> None; an entrance facing north at [8, 0] and an entrance east
   at [6, 0] -> Some(4); an entrance east at [4, 0] (6 away) -> None. Pipes north (dir 0) from [0, 0],
   max 10: one facing south (2) at [0, 4] -> Some(4); one facing north at [0, 3] and one south at
   [0, 6] -> None (the nearest decides).

Out of scope: the drag (UM1); the bridge.

Acceptance: `cargo test -p unleashed` passes, clippy clean. Live (planner): place an entrance, move
the hand beyond it: exit shown, yellow triangles between, green at 5 tiles, plain entrance at 6.

## UM1: A drag moves the exit on past a one-tile gap (bridge + client, after UB1)

Measured: the user: when a drag's underground exit lands in a one-tile gap and the drag goes on,
the game removes that exit and puts it after the next obstacle, if still within reach of the
entrance. Today the drag leaves a gap (an exit can't be an entrance, BD8).

Goal: when the drag head is an exit this drag made and the next tile is blocked, the exit moves to
the first free tile past the obstacle within the entrance's reach (once the cursor is past it); the
bridge removes the old exit and builds the new one in one command.

Bridge (worktree from bridge main after UB1 merges), `mod/scripts/building.lua`: the build command
takes `rx, ry` (1/256 tiles, the old exit's position). In `M.build` and `build_ghost`, before
building: find an `underground-belt` of `proto.name` (real, or its ghost) at exactly that position;
a real one is mined by the character (`as_player.mine(c, e, true)`, else `c.mine_entity(e, true)`:
the item goes back to the inventory); a ghost is destroyed. Then build as usual (the entrance behind
now makes it an exit). Test (02 or 05): entrance at x 3, exit at x 5, then a build at x 7 with
`rx`/`ry` = x 5: one exit at x 7, nothing at x 5, the inventory has the x 5 one back.

Client: `protocol/src/lib.rs` `Command::Build` gets `replace_exit: Option<(i64, i64)>` (JSON
`rx`, `ry` when Some); every construction of `Command::Build` passes None except the move below.
`belt_drag.rs`: `Step::MoveExit { from: [i64; 2], tile: [i64; 2], dir: u8 }`; BeltDrag keeps
`entrance: Option<[i64; 2]>` (set when it lays a pair, cleared when it lays a belt). In `advance`'s
Blocked branch, before the existing logic: if `exit_head` and `entrance` is Some: `ent_j` = minus the
entrance's distance behind `head0` along the line, `r = under.max_distance`; find `e` in
`j + 1 ..= ent_j + r` with `spot(tile(e)) == Free`: `e > k` -> break (wait for the cursor); Some ->
push `MoveExit { from: tile(last), tile: tile(e), dir }`, `last = e`, `j = e + 1`, keep `exit_head`,
budget unchanged (the old exit comes back); None -> the existing logic. `drag_belts` turns
`MoveExit` into a Build of the underground item at `tile` with `replace_exit` = `from`'s centre in
1/256 tiles. Tests (belt_drag.rs), a drag started at [0, 0] facing east, `Under { max_distance: 5,
have: 10 }`, tiles 2 and 4 blocked: cursor [3, 0] gives `[Belt [1,0], Underground [1,0],
Underground [3,0]]` (as today); then cursor [6, 0] gives `[MoveExit { from: [3,0], tile: [5,0] },
Belt [6,0]]`. With 2, 4 and 5 blocked: cursor [6, 0] gives `[MoveExit { from: [3,0], tile: [6,0] }]`
(6 = entrance 1 + 5). With 2, 4, 5 and 6 blocked: cursor [8, 0] gives no MoveExit (nothing free
within reach) and the existing gap behaviour (belts from the next free tile). The same through
`advance_ghosts`.

Acceptance: bridge `tools/run-tests.sh`; client `cargo test --workspace`, clippy clean.

## PV2: Power poles in the hand: supply areas and the wires they would make (after AS1, PW1)

Measured: the user: with a pole in the hand the game shows a light blue box for the area each pole
powers, and the wires the new pole would make; which poles it wires to must be the game's. PW1
answers that (`pole_wires` -> `pwr {i, x, y, w: [unit numbers]}`).

Goal: while the hand holds a pole, the client asks the bridge which poles the preview would wire
to and draws those wires from the preview; it draws the supply area of the preview and of every pole
in view with the pole's `radius_visualisation_picture`.

Context: `client/crates/protocol/src/lib.rs` (`Command`, `command_json` ~440), `messages.rs`
(`ServerMsg`, `"msg" => ServerMsg::Notice` ~654 as the pattern), `app/src/game.rs` (poles and wires
~945-975: `wires::PoleAt`, `spans`, `place_wires`; the preview ~1575), `wires.rs`, assets
`PowerDb.supply`, `PowerDb.radius_picture` (AS1), `graphics.rs` (`push_layer`).

Files: `protocol/src/lib.rs`, `protocol/src/messages.rs`, `app/src/game.rs`, `app/src/graphics.rs`.

Interfaces:
```rust
// protocol
Command::PoleWires { item: String, x: i64, y: i64, id: u32 } // {"t":"pole_wires","item","x","y","i"}
ServerMsg::PoleWires { id: u32, x: i64, y: i64, units: Vec<u64> } // from "pwr"
// game.rs
/// The last answer for the preview's spot: its position (1/256 tiles) and the poles it would wire to.
pole_probe: Option<([i64; 2], Vec<u64>)>,
/// The last spot asked about and when (frames), so it asks once per spot and again every 60 frames.
pole_asked: Option<([i64; 2], u64)>,
// graphics.rs
/// The supply area of a pole: its picture stretched over the square of side 2 * `supply` centred
/// on `at`, sort key (OBJECT_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, sub).
pub fn place_supply_area(&mut self, entity: &str, at: [f64; 2], supply: f64, sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>);
```

Steps:
1. Protocol: the command and the message, with JSON round-trip tests in the existing style.
2. Asking: each frame with a pole preview, `fixed = (pos * 256).round()`; when it differs from
   `pole_asked`'s spot, or 60 frames passed, send `PoleWires` and record it. On `ServerMsg::PoleWires`
   set `pole_probe = Some(([x, y], units))`. Clear both when the hand holds no pole.
3. Wires: in the poles gathering (~950), when the preview is a pole and `pole_probe`'s spot equals
   the preview's fixed position, add `PoleAt { unit: u64::MAX, pos: preview pos, ends: the preview
   entity's PoleWires, copper: &units }` (u64::MAX: the preview, never a real unit number).
4. Supply areas: with a pole in the hand, for the preview (its entity's `supply`) and for every real
   pole in the gathered list (its own), `place_supply_area`, `sub` counting up.
5. Tests: protocol round trips; a game-level or wires-level test that a `PoleAt` with unit u64::MAX
   listing two real units gives two spans; `place_supply_area` pushes one sprite of size
   [2 * supply, 2 * supply] (use the graphics test helpers).

Out of scope: the pole drag (PD1); circuit wires.

Acceptance: `cargo test --workspace` passes, clippy clean. Live (planner): a small pole in the hand
next to poles: blue squares round each, and wires to the same poles the game wires to when built.

## FL2: Fluid connections drawn: pipe pictures, covers and the preview's arrows (after AS1, FL1)

Measured: the user: an assembling machine 2 preview shows its pipe connections, and they turn
with the machine (only the connections move when it is rotated or flipped); an offshore pump shows
its closed pipe end (cover) where nothing is joined, and the preview a blue direction arrow. The data
(AS1): each connection's box has `pipe_picture` and/or `pipe_covers` (4 directions); the arrows are
the utility `fluid_indication_arrow` (one way) and `fluid_indication_arrow_both_ways`. FL1 sends, for
a placed machine, which connections are joined (`fk`) and open (`fo`) as offsets of the neighbouring
tile from the entity (1/256 tiles); an inactive box (no fluid recipe) sends neither.

Goal: previews draw every normal connection's pipe picture and cover, plus a fluid arrow at each;
placed entities draw the pipe picture of every active connection and the cover of each open one.

Context: assets `fluid.rs` (`FluidDb`, `placed`) and `graphics.rs` (the 4-way `resolve` ~626 that
picks north/east/south/west by a Selector's dir16), `world/src/lib.rs` (`Entity` from its record's
extra ~80-105), `app/src/graphics.rs` (`Placed`, `place`/`place_inner`, `push_layer`), `game.rs`
(world entities placed ~1100-1200; the preview ~1575: `tinted(...)`).

Files: `world/src/lib.rs`, `app/src/graphics.rs`, `app/src/game.rs`.

Interfaces:
```rust
// world Entity: new fields from extra `fk` / `fo` (flat [x1, y1, x2, y2, ...] -> pairs), empty when absent
pub fluid_joined: Vec<[i64; 2]>,
pub fluid_open: Vec<[i64; 2]>,
// app graphics.rs
#[derive(Clone, Copy, Default)]
pub enum Fluid<'a> { #[default] None, Preview, World { joined: &'a [[i64; 2]], open: &'a [[i64; 2]] } }
// Placed gets `pub fluid: Fluid<'a>` (None everywhere it is built today, except below).
```

Steps:
1. world: parse `fk`/`fo` with a test.
2. In `place` (after the entity's own sprites), for `e.fluid != None` and the entity's
   `FluidBoxes`: for each connection that is not underground, `(tile, next, d) =
   fluid::placed(c, [ex, ey], e.dir16, mirror)` (mirror: the Placed's flip if it has one, else false).
   The offset `[((next - pos) * 256).round()]`. Draw:
   - Preview: the picture (if any) and the cover (if any), each resolved with dir16 `d` and drawn at
     `next` (the neighbouring tile's centre), and an arrow at the midpoint of `tile` and `next`:
     `fluid_arrow` for Input/Output, `fluid_arrow_both` for InputOutput, turned `d * PI / 8` for
     Output and InputOutput, `(d + 8) * PI / 8` for Input. Pictures and covers take the preview's
     tint and layer handling (as the entity's own sprites do); the arrow is untinted, AirObject.
   - World: offset in `joined` -> the picture; in `open` -> the picture and the cover; in neither ->
     nothing.
   Shadow layers of the pictures go to the shadow pass as any picture's do.
3. game.rs: the preview's Placed gets `Fluid::Preview`; world entities get `Fluid::World` from their
   fields; ghosts get `Fluid::None`.
4. Tests: world parse; graphics: a preview of an entity with one Output connection draws its cover
   and one arrow sprite; a World entity with the connection's offset in `open` draws picture and
   cover, in `joined` only the picture, in neither nothing (count sprites with the test helpers).

Out of scope: pipes themselves; underground connections; recipes.

Acceptance: `cargo test --workspace` passes, clippy clean. Capture (tester): an offshore pump and
an assembling machine 2 with a fluid recipe (a new or existing scene): MAE not worse; the cover and
the pipe stubs line up with the game's.

## GS1: Ghosts keep their own colour (tuned on the `ghosts` capture)

Measured: the user: a ghost belt should still clearly show the belt's colour. The game draws ghosts
with its ghost-shimmer shader, which needs an engine-computed table, so we keep our ghost pass
(user's choice: tune to captures). Today `fs_ghost` (render/src/sprite.wgsl ~158-171) turns each
texel into its luminance, so all colour is lost before the ghost tint.

Goal: `fs_ghost` mixes some of the texel's own colour back in: `shade_rgb = mix(vec3(l), texel.rgb,
GHOST_KEEP)`, `shade = mix(vec3(GHOST_LIFT), vec3(1.0), shade_rgb)`, the rest unchanged; with
GHOST_KEEP chosen by the `ghosts` capture.

Files: `render/src/sprite.wgsl`, and where the sprite shader source is loaded (so an environment
variable `UNLEASHED_GHOST_KEEP`, read once at start, replaces the constant's value in the source
before it is compiled; documented next to the constant as a tuning knob).

Steps: 1. the change above, default `GHOST_KEEP = 0.0` (no change). 2. the override. 3. the WGSL
validation test still passes; a test that the override replaces the constant in the source text.
Then the tester sweeps 0, 0.25, 0.5, 0.75, 1.0 on `ghosts`; the planner sets the default to the best
(lowest MAE, with the belt visibly yellow) in a follow-up commit.

Acceptance: `cargo test --workspace` passes, clippy clean; then the sweep's MAE table.
