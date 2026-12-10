# Phase 3, round 6 briefs (look/20261210-160837)

Evidence and decisions: the user's notes in look/20261210-160837/results.md and their answers of
2026-12-10. AM2/AM3 show 0 pipe connections by default and only those a selected recipe needs. A belt
drag backwards lays belts along the line facing the original direction, for ghosts and real belts
alike. A real build over any ghost replaces it. The pole preview is like any other item's (green or
red), and the supply areas are blue and translucent; overlaps get more opaque (alpha measured
separately).

## MP1: A machine whose fluid boxes are off without a recipe shows no pipes in the hand

Measured: prototype data: assembling-machine-2 and -3 have an input box (north) and an output box
(south), and `fluid_boxes_off_when_no_fluid_recipe = true`. The user: in the game the hand's AM2/AM3
(no recipe, also after a pipette) draws no pipe pictures. Ours draws both. The client reads the
flag (`FluidBoxes::off_without_recipe`, `client/crates/assets/src/fluid.rs:54`) but nothing uses it.
Placed machines are drawn from the bridge's `fk`/`fo` (the game's own connections), so they are not
part of this fix.

Goal: a build preview (`Fluid::Preview`) of a prototype whose `off_without_recipe` is true draws no
pipe pictures and no pipe covers. The hand never holds a recipe, so this applies to every preview of
such a prototype. The flow arrows (`place_fluid_arrows`) stay as they are.

Context: `client/crates/app/src/graphics.rs` (`Fluid` ~201, `fluid_layers` ~626-668, its tests
~2543-2590), `client/crates/assets/src/fluid.rs` (`FluidBoxes` ~51).

Files: `client/crates/app/src/graphics.rs` only.

Steps:
1. In `fluid_layers`, after `boxes` is found: when `world` is None (a preview) and
   `boxes.off_without_recipe`, return `Vec::new()`. Comment: the game shuts these boxes off until a
   recipe needs fluid, and the hand holds no recipe, so it draws no pipes.
2. Test next to `a_preview_draws_each_connections_cover_and_one_arrow`. Build the db the same way,
   with a prototype that has the flag set (`"fluid_boxes_off_when_no_fluid_recipe": true`). Check
   that its preview draws no pipe picture or cover sprites, and that a placed one (`Fluid::World`
   with an `open` offset) still draws its picture and cover. Count sprites the way the existing tests
   do.

Out of scope: arrows; placed machines; the bridge.

Acceptance: `cargo test -p unleashed` passes, `cargo clippy --workspace --all-targets` is clean,
`cargo fmt --check` passes.

## PB1: The partner of a pairing underground gets the game's green pair box

Measured: the user: the underground (or pipe-to-ground) the one in the hand would pair with is boxed
green in the game, white in ours. Prototype data: `utility-sprites.cursor_box` has a `pair` kind. The
client boxes the partner with `BoxKind::Related`, which is loaded from `multiplayer_selection`
(white) (`client/crates/assets/src/lib.rs:140`). Related stays as it is for the hovered entity's
secondary boxes (`game.rs` ~1876), which the user confirmed.

Goal: a new `BoxKind::Pair`, loaded from the `pair` cursor box, boxes the partner.

Context: `client/crates/app/src/graphics.rs` (`BoxKind` ~165, `place_cursor_box_kind` ~1195-1215),
`client/crates/assets/src/lib.rs` (cursor box fields ~86-92, loading ~138-141, and the test dump
near ~264 if it lists cursor box kinds), `client/crates/app/src/game.rs` ~1855 (the partner box).

Files: `graphics.rs`, `assets/src/lib.rs`, `game.rs`.

Steps:
1. `assets/src/lib.rs`: add `pub cursor_pair: Option<cursor::CursorBox>` with a doc comment (the
   green box round the underground a held one would pair with), loaded with
   `cursor::CursorBox::from_dump_kind(dump, "pair")` next to `cursor_related`.
2. `graphics.rs`: add `Pair` to `BoxKind` (update its doc comment) and the match arm
   `BoxKind::Pair => db.cursor_pair.as_ref()`.
3. `game.rs` ~1855: the partner's box uses `BoxKind::Pair`. Fix the comment above it if it says
   white.
4. Test in assets (next to any existing cursor box loading test, or a new one on a small dump) that
   `cursor_pair` is Some when `utility-sprites.default.cursor_box.pair` is present. Copy the shape of
   the dump from how the existing tests build `multiplayer_selection`/`electricity`.

Acceptance: `cargo test --workspace` passes, clippy clean, fmt clean.
