# Ghost pipe covers brief

Measured 2026-12-24 (vanilla 2.1.25; `capture.py --scene pipe-joins`, which prints what the game says of each entity):

- The game draws a ghost's pipe pictures and covers as it draws a real entity's: on lone ghosts of a pipe-to-ground, pump, storage
  tank, boiler and chemical plant (no recipe) every open end has its cover. The client draws ghosts with `Fluid::None`, so those
  ends are cut off flat at the tile's edge.
- A ghost has `fluids_count` and `get_fluid_box_pipe_connections`, as a real entity has. A lone ghost's connections have no target; two
  ghosts, or a ghost and a real pipe, side by side are each other's targets, both ways.
- The bridge sends `fk` / `fo` (joined and open connections) for real entities only, and looks again at a changed entity's neighbours
  only when a real one changes.

GP1 (Unleashed-Bridge) and GP2 (client) are in different repositories and can run in parallel. An older bridge sends no `fk` / `fo` for ghosts;
the client then draws them as now.

---

## GP1 (Unleashed-Bridge): ghosts say which pipe connections are joined and open

Goal: an entity ghost of a fluid entity carries `fk` / `fo` as the real one does, and they follow what is built or removed beside it.

Files: `mod/scripts/world_chunk.lua`, `mod/scripts/tracker.lua`, `mod/scripts/building.lua`, `mod/control.lua`, `docs/PROTOCOL.md`, `tests/fake_factorio.lua`,
`tests/world/03_research_circuits_map.py` (after the `pc` checks, about line 2285).

Interfaces: `tracker.lua`: `local function fluid_type_of(entity)`: the type whose fluid boxes it has: `entity.ghost_type` for an `entity-ghost`,
else `entity.type`.

Steps:
1. `world_chunk.lua`, `extra_of_type`: after the existing fluid block of the non-pipe part, for `t == "entity-ghost"`: with
   `ft = entity.ghost_type`, when `registry.is_fluid(ft)` and `ft` is not `"pipe"` or `"infinity-pipe"`, add `fluid_ends(entity)` to `x` as that block does
   (one shared path, not a copy of the loop). Plain pipes' ghosts get nothing, as plain pipes have no `fk` / `fo`.
2. `tracker.lua`:
   - `fluid_neighbours_changed`: `registry.is_fluid(fluid_type_of(entity))` instead of `entity.type`. An invalid entity must still return first.
   - `refresh_pipes_near`: besides the entities of the fluid types, the entity ghosts in the same area whose `ghost_type` is a fluid type: one more
     `find_entities_filtered` with `type = "entity-ghost"`. `except` and `watched` apply to them too.
   - `M.deconstructing`: in its `before` loop, `fluid_neighbours_changed(g, true)` for each ghost (looked at next tick).
   - The comments there: ghosts connect as real entities do.
   `building.lua`, `destroy_ghosts`: `tracker.neighbours_change(g)` before `g.destroy()` (use the module as the file already requires it).
   `control.lua`: register `defines.events.on_pre_ghost_deconstructed` (a player's own planner; payload `ghost`) where the other removal events are, calling
   `tracker.neighbours_change(event.ghost)`; if a handler for that event exists already, add the call to it.
3. `PROTOCOL.md`: in the `fk` / `fo` paragraph: also on entity ghosts of such entities and of pipes-to-ground; a ghost and what stands beside it can
   be joined both ways; ghosts built or removed re-send the neighbours too; plain pipes' ghosts have neither.
4. `fake_factorio.lua`: a ghost of a pipe-to-ground (and of a plain pipe) gets `fluids_count` 1 and the connections a real one there would have.
   In the fake, a ghost counts as a target for a pipe or pipe-to-ground beside it, and the other way round, under the same facing rule. Reuse the
   existing functions; don't copy them:
   - `local kind = proto.type == "entity-ghost" and data.ghost_type or proto.type` chooses the `pipe` and `pipe-to-ground` connection functions and `box_count`
     (for ghosts only of those two kinds: other ghosts keep 0);
   - every neighbour test there compares the other entity's `ghost_type` (for a ghost) or `type`, and the underground search `ghost_name` or `name`;
   - `on_pre_ghost_deconstructed` is added to the fake's defines.

Out of scope: `pc` for ghosts; tile ghosts; anything a client draws.

Acceptance (in `03_research_circuits_map.py`, in the style of the `pc` checks, at a free spot):
- a lone pipe-to-ground ghost facing north is added with `fo` `[0, -256]` and no `fk`;
- a real pipe built on its open side: the ghost gets an `upd` with `fk` `[0, -256]` and no `fo`;
- the pipe removed: an `upd` with `fo` again;
- a second pipe-to-ground ghost facing it: both say `fk`; that ghost removed: the first says `fo`;
- of two facing ghosts, one removed by the client's deconstruct command: the other gets its `upd` with `fo`; the same through
  `on_pre_ghost_deconstructed`;
- a plain pipe's ghost has neither; a chest's ghost (or any without fluid boxes) has neither.
- If other suites count messages and these new `upd`s change them, report which; don't loosen a check without saying so.
- The suites of `tools/run-tests.sh` pass (run them with
  `PYTHONPATH=/tmp/claude-1000/s/766660735125/scratchpad/pylibs PYTHON=python3 tools/run-tests.sh`).

---

## GP2 (client): ghosts draw their pipe pictures and covers

Goal: a ghost's open pipe ends have their covers and its joined ones their pictures, tinted with the rest of the ghost.

Files: `client/crates/app/src/game.rs` (the `ghosts` list: its declaration ~1356, the push ~1490, the drawing loop ~1626),
`client/crates/app/src/graphics.rs` (the doc comment of `Fluid::None`, and a test), `client/crates/world/src/lib.rs` (the doc comments of
`fluid_joined` and `fluid_open`: also on ghosts).

Steps:
1. `ghosts` becomes `Vec<(u32, &Entity)>` (the prototype id it stands for, and the ghost's entity), and the drawing loop reads x, y, dir and
   `belt_output` from it. (`Entity` is `unleashed_world::Entity`; import it as the file does its other world types.)
2. In the loop, `placed` gets `fluid: Fluid::World { joined: &e.fluid_joined, open: &e.fluid_open, mirror: e.mirror }`. Without `fk` / `fo` both lists are empty, and
   nothing is drawn, as now.
3. `Fluid::None`'s comment ("pipes, ghosts and the like") no longer names ghosts.

Out of scope: plain pipes' shapes (their `pc` mask isn't read yet), ghost colours and shadows, previews in the hand.

Acceptance:
- A test in `graphics.rs` beside `a_placed_connection_draws_its_picture_and_cover_when_open_and_its_picture_when_joined`, with its helpers: a placed
  ghost (`ghost: true`, a tint, `layer: None`) with one open connection draws the picture and the cover, both in `PLACED_GHOST_PASS`, tinted; with it joined
  only the picture; with neither, nothing.
- fmt, clippy with no warnings, `cargo test --workspace`.
