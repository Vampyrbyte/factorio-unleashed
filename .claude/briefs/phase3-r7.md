# Phase 3, round 7 briefs

Start branch: `phase3`. PV4 and PV5 run in parallel (PV4: `graphics.rs` only; PV5: `building.rs` and `game.rs`).

Evidence (game window grabs, 2026-12-10, `~/.cache/factorio-unleashed/grab/lf7/`): with a belt or a splitter held
over a chest, the game draws the red striped collision mark on top of the whole preview (outline over the belt
and the splitter's body and belts, the striped fill translucent). Ours draws it under the preview, so it can't be
seen. Held out of reach, the game's belt preview is a pale yellow mostly added onto the ground (the ground about
1.25x brighter, blue least), from `build_preview_tints.entity.buildable_too_far = [0.6, 0.6, 0.3, 0.1]`. Ours is an
opaque teal ghost, not animated.

## PV4 (client): The collision marks on top of the build preview

Goal: the buildability collision mark (red striped square) sorts after every sprite of the build preview and
before the cursor boxes and inserter indications, so it is drawn on top of the preview, as in the game.

Context: `client/crates/app/src/graphics.rs`: `collision_mark_at` (about line 1540), `place_collision_mark`
(about line 1356), `tint_placed` (about line 1514; a preview's ground pieces get row `i64::MIN + 2`),
`place_gap` (about line 1285; row `i64::MIN + 2`), the cursor boxes and indications at row `i64::MAX`
(about lines 1250, 1255, 1279). Preview sprites are `(OBJECT_PASS, RenderLayer::AirObject, row, col, sub)` with
`row` the sprite's y in 1/256 tiles (or `i64::MIN + 2`).

Files: `client/crates/app/src/graphics.rs` only.

Steps:
1. In `collision_mark_at`, the key becomes `(OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, sub)`.
2. Doc comments:
   - `place_collision_mark`: "...with sort key `sub` as the last part, last on the object pass's air-object layer
     but for the cursor boxes: over the build preview, as the game draws it."
   - `tint_placed`'s inline comment "under the rest of the preview (and over its collision marks)" becomes
     "under the rest of the preview and its collision marks". Its doc comment needs no other change.
   - `place_gap`'s doc says "under the collision marks". That's true now, so leave it.
3. Tests (existing `tests` module):
   - `collision_mark_sits_on_its_tiles_centre_plus_the_shift`: the first key assertion becomes
     `(OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, 7)`.
   - Replace `collision_marks_sort_before_the_rest_of_the_air_object_layer` with
     `collision_marks_sort_over_the_preview_under_the_cursor_boxes`:
     ```rust
     let (_, mark) = collision_mark_at([0, 0], [0.0, 0.0], 0);
     // A preview's ground piece (a belt), its body far down the map, and the cursor box.
     let ground = (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 0, u16::MAX);
     let body = (OBJECT_PASS, RenderLayer::AirObject, 1_000_000 * 256, 1_000_000 * 256, u16::MAX);
     let cursor = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, 0);
     assert!(ground < mark && body < mark && mark < cursor);
     ```
   - `passes_sort_ground_shadows_placed_ghosts_objects_previews_then_lights`: its key
     `(OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, i64::MIN + 1, 0)` becomes
     `(OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, 0)`. The expected passes stay the same.

Out of scope: game.rs, the mark's picture or tint, the cursor boxes, the inserter indications.

Acceptance: `cd client && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`
all pass (use `CARGO_TARGET_DIR=target-<worktree>`). `grep -n "i64::MIN + 1" client/crates/app/src/graphics.rs`
prints nothing.

## PV5 (client): Out of reach, the preview takes the game's too-far tint and animates

Goal: a held entity's preview out of reach (`Verdict::TooFar`, not a ghost build) is drawn like a buildable one
(not in the ghost pass, animated) with the game's `build_preview_tints.entity.buildable_too_far`, read from the
data. The invented "lighter ghost" tint goes.

Context:
- `client/crates/assets/src/building.rs`: `PreviewTints` (about line 65), its `Default` (about line 78),
  `lighter` (about line 86), `tints` (about line 302), tests `tints_come_from_the_constants` and
  `the_default_tints_are_the_games` (about lines 554-571). The fixture already has
  `"buildable_too_far": [0.6, 0.6, 0.3, 0.1]`.
- `client/crates/app/src/game.rs`: `PreviewLook` and `preview_look` (about lines 2104-2127), `held_tint`
  (about line 1779), test `the_preview_look_follows_the_verdict_and_ghosts` (about line 2702).
- Why the colour is divided by the alpha: the game applies a tint to premultiplied colour, so
  `[0.6, 0.6, 0.3, 0.1]` adds 0.6x the sprite's colour (yellowed) and covers only a tenth. Our sprite shader
  (`fs_sprite` in `client/crates/render/src/sprite.wgsl`) takes a straight-alpha tint and multiplies the colour
  by the alpha itself. So the tint goes in as `[6, 6, 3, 0.1]`, NOT clamped to 1, and the shader then gives
  the game's `0.6, 0.6, 0.3` back in display values (its `display_tint` decodes the hue, so blue is 0.128 in
  linear light, which is 0.3 in display values; that is intended, the convention every tint follows). The tint attribute is `Float32x4`, so values over 1 pass. Smoke and particles do the
  same division but clamp it; this one must not clamp.

Files: `client/crates/assets/src/building.rs`, `client/crates/app/src/game.rs`.

Steps:
1. `building.rs`: replace `lighter` (and its doc comment) with:
   ```rust
   /// A tint the game applies to premultiplied colour, as the sprite shader takes it (straight alpha): the
   /// colour divided by the alpha, not clamped, so the shader's colour-times-alpha gives the game's colour
   /// back (`[0.6, 0.6, 0.3, 0.1]` becomes `[6, 6, 3, 0.1]`: 0.6x the sprite's colour, covering a tenth).
   /// An alpha of 0 leaves it as it is.
   fn straight(c: [f32; 4]) -> [f32; 4] {
       if c[3] <= 0.0 {
           return c;
       }
       [c[0] / c[3], c[1] / c[3], c[2] / c[3], c[3]]
   }
   ```
2. `PreviewTints::too_far` doc: "Drawn where it can go but is out of reach: the game's `buildable_too_far`, in
   straight alpha (see `straight`)." `Default`: `too_far: straight([0.6, 0.6, 0.3, 0.1])` (the game's value).
3. `tints`: after the `not_buildable` read, add
   ```rust
   let mut too_far = [0.6, 0.6, 0.3, 0.1];
   read(preview.and_then(|p| p.get("buildable_too_far")), &mut too_far);
   t.too_far = straight(too_far);
   ```
   and delete `t.too_far = lighter(t.ghost);` from the ghost-tint block. The doc comment's sentence "The
   too-far tint is the lighter ghost (see `PreviewTints::default`)." (split over two source lines, about
   301-302) becomes "The too-far tint is the preview's
   `buildable_too_far`, in straight alpha (see `straight`)."
4. `building.rs` tests: in both `tints_come_from_the_constants` and `the_default_tints_are_the_games`, replace the
   `too_far` assertion (and its comment, in the first) with
   ```rust
   // The preview's too-far tint, its colour taken out of its alpha (unclamped).
   assert!(db.tints.too_far.iter().zip([6.0, 6.0, 3.0, 0.1]).all(|(x, y)| (x - y).abs() < 1e-4));
   ```
   (`t.too_far` in the second). Add a test `straight_takes_the_colour_out_of_the_alpha`:
   `straight([0.4, 1.0, 0.4, 1.0]) == [0.4, 1.0, 0.4, 1.0]`; `straight([0.0, 0.0, 0.0, 0.0]) == [0.0; 4]`;
   `straight([0.2, 0.1, 0.05, 0.5])` within 1e-6 of `[0.4, 0.2, 0.1, 0.5]`.
5. `game.rs` `preview_look`: the `TooFar` arm becomes
   `(Verdict::TooFar, false) => PreviewLook { tint: t.too_far, ghost: false, animated: true, marks: false },`.
   Its doc comment: "...out of reach is the game's too-far tint, animated, not a ghost; a ghost is...".
   `PreviewLook::ghost` doc becomes "Drawn in the ghost pass (a ghost build)."
6. `game.rs` `held_tint`: a held pole out of reach keeps the plain supply area (the too-far tint's colour, over
   1, would wash it out; the game's look there is unmeasured):
   ```rust
   let held_tint = match (&self.preview, tints) {
       // Out of reach the held pole's area is drawn as any pole's: the too-far tint's colour is over 1.
       (Some(p), Some(_)) if p.verdict == Verdict::TooFar && !p.ghost => None,
       (Some(p), Some(t)) => Some(preview_look(p.verdict, p.ghost, &t).tint),
       _ => None,
   };
   ```
7. `game.rs` test `the_preview_look_follows_the_verdict_and_ghosts`: `too_far` becomes
   `PreviewLook { tint: t.too_far, ghost: false, animated: true, marks: false }`.

Out of scope: the shader, graphics.rs, the ghost tint, `ghost_boxes` (already skips `TooFar`), placement.

Acceptance: `cd client && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`
all pass (use `CARGO_TARGET_DIR=target-<worktree>`). `grep -n "lighter" client/crates/assets/src/building.rs`
prints nothing.
