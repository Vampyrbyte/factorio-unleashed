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
