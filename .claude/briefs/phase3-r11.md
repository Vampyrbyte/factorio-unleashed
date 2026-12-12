# Phase 3, round 11 briefs

## FA1 (client): no flow arrows on a held machine whose fluid boxes are off without a recipe

Goal: a build preview of a prototype with `fluid_boxes_off_when_no_fluid_recipe = true` (assembling machine 2
and 3) draws no flow arrows, as it already draws no pipe pictures or covers (MP1).

Evidence: capture 2026-12-12 (`capture.py --nested --window-grab --scene preview --hand assembling-machine-2`).
The game's window shows the held machine with no arrows. Ours draws a blue arrow above and below it. MP1 kept
the arrows on purpose ("The flow arrows stay as they are"). The capture shows that was wrong: the game turns
these boxes off, and their arrows go with them.

Context: `client/crates/app/src/graphics.rs`. `place_fluid_arrows` (~line 700) draws a preview's arrows.
`fluid_layers` (~line 647) already returns nothing for such a preview (`boxes.off_without_recipe`, ~657). The
test `a_preview_of_a_prototype_with_boxes_off_without_a_recipe_draws_no_pipes` (~2683) uses the `shut` test
prototype (in `fluid_graphics`, ~2588).

Files: `client/crates/app/src/graphics.rs` only.

Interfaces: no signature changes.

Steps:
1. In `place_fluid_arrows`, after `let Some(boxes) = db.fluid.by_name.get(e.name) else { return };`, add
   `if boxes.off_without_recipe { return; }`. Comment: the game shuts these boxes off until a recipe needs
   fluid, and the hand holds no recipe, so there are no connections to show (captured 2026-12-12). The function
   only runs for `Fluid::Preview`, so placed machines are unaffected.
2. Update the `fluid_layers` comment at ~655 to say "no pipes and no arrows (see `place_fluid_arrows`)".
3. Rename the test `a_preview_of_a_prototype_with_boxes_off_without_a_recipe_draws_no_pipes` to
   `a_preview_of_a_prototype_with_boxes_off_without_a_recipe_draws_no_pipes_and_no_arrows`. Replace its first
   half's two asserts (`all(rotation != 0.0)` and `len() == 1`) with `assert!(fluid_sprites(&out).is_empty(),
   "no picture, cover or arrow");`, and update the comment above them. Keep the second half (the placed one still
   draws its picture and cover, `len() == 2`) unchanged.

Out of scope: placed machines (drawn from the bridge's `fk`/`fo`); machines with a recipe; the bridge.

Acceptance:
- `CARGO_TARGET_DIR=target-fa1 cargo test -p unleashed` passes. `cargo clippy --workspace --all-targets` is clean.
- `a_preview_draws_each_connections_cover_and_one_arrow` still passes, unchanged. That test covers a prototype
  without the flag, which keeps its arrow.

## LP3 (capture tools): a play case's setup can place ghosts

Goal: a `place` entry in a play case's `setup` with `"ghost": true` builds a ghost of that entity instead of
the entity itself. look.py play cases and `capture.py --setup-case` can then pre-build scenes with ghosts.

Evidence: the old play-build cases about ghosts and previews over ghosts (`play-build-preview-over-ghost`,
`play-build-ghost-*`) ask the user to lay the ghosts by hand first, with tile coordinates. The case style is a
pre-built playground (memory: look.py case style). `place` can only build real entities.

Context: `tools/capture/unleashed-capture/control.lua`: `place_entities` (line 1457) calls
`surface.create_entity` for each entry. The doc comment of `play_setup` (lines 1475-1481) lists the entry's
fields. `tools/capture/cases.json` `_doc` (the last string of the list) describes `place` for case writers.
The `preview` scene (`preview_scene`, ~line 843) already makes ghosts: `name = "entity-ghost", inner_name =
"transport-belt"`.

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/cases.json` (`_doc` only).

Interfaces: a `place` entry gains an optional `ghost` (boolean, default false).

Steps:
1. In `place_entities`, when `p.ghost` is true, call `create_entity` with `name = "entity-ghost"` and
   `inner_name = tostring(p.name)`. Keep the same position, direction, force and `raise_built`, and pass `type =
   p.type` as now. Otherwise the call is unchanged. An entry that doesn't build still adds `"place " .. name` to
   `missing`. For a ghost, add `"place ghost " .. name`.
2. Update the doc comment above `play_setup`: the entry is
   `{"name":N,"dx":DX,"dy":DY,"dir":D,"type":T,"ghost":G}`, and G true builds a ghost of N.
3. In cases.json's `_doc`, change `place` ([{name, dx, dy, dir, type}]) to ([{name, dx, dy, dir, type,
   ghost}]) and add "; ghost true builds a ghost of the entity instead". Change nothing else in cases.json.

Out of scope: look.py, capture.py, the bridge, the client.

Acceptance:
- `luac -p tools/capture/unleashed-capture/control.lua` passes, if luac is installed. Otherwise say so.
- `python3 -c "import json; json.load(open('tools/capture/cases.json'))"` passes.
- `git diff --stat` lists only those two files. In cases.json only the `_doc` line changes.
- The planner checks it live: `capture.py --setup-case` on a case with a ghost entry, then reading the window
  grab. The coder doesn't need to run Factorio.
