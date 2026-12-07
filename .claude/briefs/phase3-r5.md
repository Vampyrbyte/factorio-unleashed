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
3. Reply: `transport.send_text("pw", ',"i":' .. i .. ',"x":' .. x .. ',"y":' .. y .. ',"w":[' ..
   table.concat(units, ",") .. "]")` with `x`, `y` the snapped position in 1/256 tiles (integers).
4. Comment at the top: why (the client draws the wires a pole would make; the game's own choice,
   measured equal to a real build's), and that nothing stays: the ghost is made and destroyed in one
   tick, raises no events and adds no undo entry.
5. `session.lua`: `handlers.pole_wires = pole_probe.wires`.
6. Test: send `pole_wires` for a small-electric-pole next to a real pole (spawned the way other tests
   do). Check: a `pw` reply with the request's `i`, the snapped `x`/`y`, a `w` list; and no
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
