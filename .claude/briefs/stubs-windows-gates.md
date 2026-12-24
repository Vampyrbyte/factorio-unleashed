# Reactor stubs, tank windows, opening gates

Three leftovers of the joined shapes work. RO1 (bridge) and RO2 (client) are in different repositories and can be built in
parallel. RO2 is three commits: RO2a tank window, RO2b gates, RO2c reactor.

## Measured in the game (2026-12-24, scenes `joined-shapes` and `open-gates`)

- **Storage tank window**: `pictures.window_background` lies under the tank's picture, centred on the centre of the
  prototype's `window_bounding_box` (fits within 1.5 levels at 0.03, 0.94 tiles). Same for every direction in the data. The client draws no
  background, so the ground shows through. The fluid in the window is not part of this.
- **Reactor**: `lower_layer_picture` (the pipes round it) lies under the body. Heat connection number i of
  `heat_buffer.connections` has patch number i of the sheets, centred on the connection's own tile (`position`), from
  `connection_patches_connected` when it is joined, else `connection_patches_disconnected`. All 12 fit. The patches' shadows
  are part of the reactor's shadow, which the client draws already.
- **Gates**: an open gate shows the last frame of its animation (16 frames), a closed one the first; the walls' patches stay and
  the lamps beside an open gate are `wall_diode_green`, same frame per side as the red ones. The gate's
  `wall_patch` has the same 16 frames.
- Not measured, decided: a gate moves `opening_speed` of its animation a tick (0.0667: 15 ticks); its lamps are green only while
  it is fully open.
- The bridge sends gates' state already (`st`: 0 closed, 1 opening, 2 opened, 3 closing), and the client stores it in
  `World::states`.

---

## RO1: the bridge says which heat connections of a reactor are joined

**Repository:** the bridge, worktree `/home/jim/repos/Unleashed-Bridge-ro`, branch `auto/reactor-stubs`.

**Files:** `mod/scripts/world_chunk.lua`, `docs/PROTOCOL.md`, `tests/fake_factorio.lua`, `tests/world/03_research_circuits_map.py`.

1. `world_chunk.lua`, `heat_mask(entity)`: on a `reactor` and its ghost, a bitmask `hc`, omitted when 0 (`extra_of_type`
   adds it on its final path, after `with_joins`, when the type or `ghost_type` is `reactor`): bit i - 1 is set when
   connection i of the prototype's `heat_buffer_prototype.connections` (for a ghost, `ghost_prototype`'s) is joined. Joined: the
   tile beyond it (the reactor's position plus the connection's `position`, plus one tile along its `direction`) lies in one of
   `heat_neighbours`, tested on the neighbour's `bounding_box` rounded outwards as `heat_sides` does. Share that test with
   `heat_sides` in one helper. `position` is `{x, y}` or `{[1], [2]}`: read both. Reactors don't turn, so nothing is rotated.
   When the neighbour is itself a reactor (or a ghost of one), it must also have a connection leading back: one whose own tile
   is the tile beyond ours and whose direction is the opposite one (two reactors set off by a tile touch without joining there).
   At most 32 connections; more are ignored. Through `pcall`, like the others.
2. Reactors' records are re-sent already when a neighbour changes (`registry.is_joined`); check that with a test.
3. `PROTOCOL.md`: `hc` beside `jn`.
4. The fake: a reactor prototype with the 12 connections of a 5x5 reactor: x or y of -2, 0, 2 on each side, in the order north
   (-2, 0, 2), east (-2, 0, 2), south (2, 0, -2), west (2, 0, -2).

**Tests:** a lone reactor has no `hc`; a heat pipe beyond the middle north connection gives 2; removing it re-sends the reactor without
`hc`; a heat pipe one tile further east (no connection there) gives nothing; two reactors side by side, aligned: three bits each
(east on one: 8 + 16 + 32; west on the other: 512 + 1024 + 2048); set off by one tile: none; a ghost heat pipe counts.
Every suite of `tools/run-tests.sh` passes but the 18 known failures of `tools/mock_server/test_mock_server.py`
(`PYTHONPATH=/tmp/claude-1000/s/766660735125/scratchpad/pylibs PYTHON=python3 tools/run-tests.sh`).

---

## RO2: the client draws them

**Repository:** worktree `/home/jim/repos/Factorio-Unleashed/.claude/worktrees/ro`, branch `auto/reactor-stubs-gates`,
`CARGO_TARGET_DIR=/home/jim/repos/Factorio-Unleashed/.claude/worktrees/ro/client/target-ro`.

**Files:** `client/crates/assets/src/graphics.rs`, `client/crates/world/src/lib.rs`, `client/crates/app/src/{game,graphics,joints,machines}.rs`,
and the files with `Entity {` or `Placed {` literals the compiler names.

**RO2a, tank window.** By type "storage-tank", `EntityGraphics` gets `pub window: Option<(Value, [f32; 2])>`:
`pictures.window_background` and the centre of `window_bounding_box` (`[[x1, y1], [x2, y2]]`); None when either is missing.
`place_inner` pushes it before the main layers, as it does a pipe's window background (same pass, render layer, row and column, sub-key
0), at the entity's position plus that centre. Tanks' ghosts and previews too, tinted like the rest.

**RO2b, gates.**
1. `EntityGraphics`, type "gate": `pub opening_speed: Option<f32>`, and `pub gate_frames: u32` (`frame_count` of
   `horizontal_animation.layers[0]`, at least 1). Type "wall": `diode_green` (`wall_diode_green`) beside `diode`.
2. `machines.rs`: `GateClocks`, by unit number, like `RunClocks`: `open(&mut self, unit, state, speed, now) -> f64`, how far open
   the gate is (0 to 1). State 0 is 0 and state 2 is 1 at once; state 1 grows and state 3 shrinks by `speed` a tick from where
   it was, clamped; a gate first seen opening starts at 0, first seen closing at 1. Each call moves
   it by `(now - last).max(0) * speed` in the direction of the state passed now (as `RunClocks::advance` does with `runs`), then
   stores `now`; a first call returns the starting value without moving. `forget_older` as the others, called beside
   theirs.
3. `game.rs`: a real gate with a unit number gets a `MachineLook` whose `progress` is its frame, from
   `machines.rs`'s new `pub fn gate_frame(open: f64, frames: u32) -> f64` = `(open * frames as f64).floor().min(frames as f64 - 1.0)`
   (16 frames: 0 → 0, 0.5 → 8, 1 → 15), as splitters get theirs (`state: 0`, `fade: 0.0`). Without a state: closed. Without `opening_speed`: no `MachineLook`.
   The gate's `wall_patch` takes the same frame. Ghosts and previews stay closed.
4. `Joints` also maps gates' tiles to whether they're fully open (`states` = 2). `WallExtras` gets `open: u8`: of the sides in
   `gates`, those whose gate is open; `place_inner` draws `diode_green` there instead of `diode`.
   Ghosts of gates are never open. `add_entity(e, protos, states: &HashMap<u64, i64>)` (the call in game.rs passes `&w.states`)
   stores a real gate with `states.get(&e.unit) == Some(&2)` as open. New `pub fn open_gates(&self, x: i64, y: i64, gates: u8) -> u8`: the
   bits of `gates` whose neighbouring tile (N, E, S, W) is an open gate; `joint_looks` sets `open` from it (`joined >> 4`).
5. `extra_layers` ends in a catch-all arm for `wall_patch`: give it explicit arms for `"diode_green"` and, for tanks, `"window"`. The
   extras loop passes `e.machine.map_or(0.0, |m| m.progress)` instead of `0.0` as progress (the other extras aren't animated).

**RO2c, reactor.**
1. `world`: `Entity` gets `pub heat_joined: u32` from `extra.hc` (0 without).
2. `EntityGraphics`, type "reactor": `lower_layer_picture` goes through `type_under_parts`. New
   `pub heat_patches: Vec<HeatPatch>`, `HeatPatch { at: [f32; 2], joined: Vec<Layer>, open: Vec<Layer> }`, one per
   `heat_buffer.connections`: `at` its `position`, the layers from cell i of `connection_patches_connected` and
   `connection_patches_disconnected` (a sheet with `variation_count`; the disconnected one starts at `y`). Empty when a sheet is
   missing. The `heat_connection_patches_*` and `heat_lower_layer_picture` (the glow when hot) are not drawn yet.
3. `Placed` gets `pub heat_joined: Option<u32>`: `Some` for real reactors and ghosts (from the bridge), `None` elsewhere, and
   then no patches are drawn (a held preview, as now). `EntityGraphics` gets `pub lower_layers: usize`, the number of layers `lower_layer_picture`
   resolves to (0 for other types): `resolve` puts them first in the main layers' list. In `place_inner`'s main loop, push the patches
   just before layer `i == lower_layers` (the body), with sub-key `lower_layers.saturating_sub(1)`, each at the entity's position
   plus `at`. The stable sort then gives lower layer, patches, body.

**Tests:** the window's centre and order; `GateClocks` through opening, reversal half way, first seen in each state; the gate's frame
at 0, half and 1; a wall between an open and a closed gate gets one green and one red lamp; patch i at connection i, joined
and open cells, and the order lower layer, patches, body; `heat_joined` from `hc`; prototypes without these fields draw as before.
`cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace` before each commit;
`cargo build --release` at the end.

---

## Acceptance (tester)

`joined-shapes` before MAE 10.25, >32 14.1 %; `open-gates` before MAE 12.20, >32 18.1 %: both better, with stubs, windows, open gates
and green lamps as in the game. All 18 harness cases within tolerance. `play-join-gate` still passes in `auto.py`.
