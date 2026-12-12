# Phase 3, round 13 briefs: held-preview fixes from the review sheet

The user reviewed the sheet on 2026-12-12. These are the measured differences, each with its evidence.

- **Held inserter markers** (play-build-inserter-arm). The game draws the pickup line and the drop arrow nearer the
  inserter and smaller than the client. Measured from window grabs of a held `inserter` (pickup [0,-1], insert
  [0,1.2]) and a held `long-handed-inserter` (pickup [0,-2], insert [0,2.2]), facing north, at zoom 1:
  - Pickup line centre: −0.61 / −1.63 tiles from the inserter's centre. The client draws it at −1.0 / −2.0, so the
    game's is 0.39 / 0.38 tiles nearer.
  - Drop arrow centre: +0.72 / +1.73. The client draws it at +1.2 / +2.2, so the game's is 0.48 / 0.47 tiles nearer.
  - Width: the game's line is 24 px and its arrow 14 px. The client's are 30 px and 19 px, from the sprites at their
    data scale 0.5. So the game draws both at 0.75 of the sprite's size.
  - The data has no field for any of this (utility-sprites `indication_line`/`indication_arrow`: 64x64, scale 0.5,
    no shift; the drawings are centred in their PNGs). These are engine constants, measured. An earlier session
    matched the hovered inserter's markers against the game, so only the held preview changes.
- **Held previews have shadows** (play-build-pump-red, play-build-pole-hand). The game draws the shadow of a held
  offshore pump and of a held small pole. The client's `tint_placed` drops every shadow sprite from a preview.
- **The offshore pump's legs** (play-build-pump-red). The game draws `graphics_set.base_pictures` (the legs, one
  picture per direction, `base_render_layer` "ground-patch"). The client reads only `graphics_set.animation` and
  never draws the legs, for a placed pump or a held one.

HP1 and PL1 touch different crates and run in parallel.

## HP1 (client app): held inserter markers nearer and smaller; held previews keep their shadows

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs` only.

Context (client/crates/app/src):
- graphics.rs `pub fn place_indication(&mut self, pickup: [f64; 2], drop: [f64; 2], sub: u16, out: &mut Vec<(SortKey,
  SpriteInstance)>)` (~1275) draws `db.indication_line` at `pickup` and `db.indication_arrow` at `drop`, at
  `layer.size_tiles()` and rotated by `indication_angle(pickup, drop)`. It is called by `place_inserter_marks` (~1340,
  the held preview, from game.rs ~1921) and by game.rs ~1936-1953 (the hovered inserter's marks, `200 + 2 * arrows`).
- graphics.rs `pub fn tint_placed(out, start, tint, layer: Option<RenderLayer>)` (~1524) skips every sprite with
  `SPRITE_SHADOW | SPRITE_LIGHT | SPRITE_ADDITIVE`. `ghost_placed` (~1568) calls it first. `display_placed` (~1578)
  restyles an out-of-reach preview. `place` (~622) chooses: `_ if e.ghost => ghost_placed(...)`, `(Some(tint), layer)
  => tint_placed(out, start, tint, layer)`. There is a second `tint_placed` call at ~767.
- Tests: `inserter_marks_run_from_the_pickup_to_the_drop`, `tint_placed_drops_shadows_lights_and_glow_and_tints_the_rest`
  (~2121), `ghost_placed_drops_shadows_and_puts_the_rest_in_the_ghost_pass` (~2176).

Steps:
1. Markers:
   - Give `place_indication` two more parameters, `inset: [f64; 2]` and `size: f32`. It moves the line's centre
     `inset[0]` tiles from `pickup` towards `drop`, and the arrow's centre `inset[1]` tiles from `drop` towards
     `pickup` (along the unit vector between them; with `pickup == drop` it moves neither). It multiplies `size_tiles()` by
     `size`. Keep the layer's `shift` as now.
   - Add, beside `place_inserter_marks`, the constants
     `/// A held inserter's markers, measured from the game (the data has none): drawn this far nearer the inserter than
     its pickup and drop points, at this share of the sprite's size.`
     `const HELD_MARK_INSET_LINE: f64 = 0.39; const HELD_MARK_INSET_ARROW: f64 = 0.48; const HELD_MARK_SIZE: f32 = 0.75;`
   - `place_inserter_marks` passes `[HELD_MARK_INSET_LINE, HELD_MARK_INSET_ARROW]` and `HELD_MARK_SIZE`. The hovered
     call in game.rs passes `[0.0, 0.0]` and `1.0`, so it is unchanged.
2. Shadows:
   - Give `tint_placed` a parameter `keep_shadows: bool`. With it, a `SPRITE_SHADOW` sprite is kept unchanged: not
     tinted, same key and flags. Lights and additive sprites are still dropped.
   - `place`'s `(Some(tint), layer)` arm passes `keep_shadows` true only for a build preview: `layer.is_some()`, the
     same test the doc comment uses for "a preview's" ground pieces. Every other caller passes false: `ghost_placed`
     (ghosts keep no shadows), the call at ~767, and any other.
   - `tint_placed`'s callers: `place` (~628, as above), ~767 (false), `ghost_placed` (~1575, false), and the tests at
     ~2131, ~2147, ~2151, ~2250 (false, unless the test is the new keep-shadows one). There are none outside
     app/src/graphics.rs.
   - `display_placed` (the out-of-reach restyle, ~1557, now `pub fn display_placed(out: &mut [(SortKey,
     SpriteInstance)])`) becomes `pub fn display_placed(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize)`. It drops
     the `SPRITE_SHADOW` sprites from `start..` (a `kept` index and `truncate`, as `tint_placed` does), then restyles the
     rest as now. Its caller game.rs ~1892 becomes `display_placed(&mut self.sorted, preview_start)`. Update the test at
     ~2240 to the new call. A faint out-of-reach preview has no shadow.
3. Tests:
   - Update `inserter_marks_run_from_the_pickup_to_the_drop` to the new centres. For pickup (0,-1) and drop (0,1.2),
     dir16 8 at (10,20), the line centre is (10, 21 - 0.39) and the arrow centre (10, 18.8 + 0.48), each with
     size 0.75 × the sprite's.
   - New: with `place_indication(..., [0.0, 0.0], 1.0, ...)` the centres and sizes are the old ones.
   - New: `tint_placed` with `keep_shadows` keeps a shadow sprite untouched (tint, key, flags) and still drops a light.
   - Keep `tint_placed_drops_shadows...` with `keep_shadows` false.
   - New: an out-of-reach preview (through `display_placed`) has no shadow sprite.

Out of scope: hovered markers, ghosts' shadows, assets, the bridge.

Acceptance:
- `CARGO_TARGET_DIR=target-hp1 cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean (from
  `client/`). `cargo fmt --check` is clean.
- `git diff --stat` lists only graphics.rs and game.rs.
- The planner captures play-build-inserter-arm and play-build-pole-hand with `sheet.py` and measures them against
  the game.

## PL1 (client assets): the offshore pump draws its legs

Files: `client/crates/assets/src/graphics.rs` only.

Context (client/crates/assets/src/graphics.rs):
- `type_parts(kind)` (~430) lists further keys "drawn on top of the main picture". `from_prototype` (~485) resolves them
  with `get_path` (dotted paths work) into `parts: Vec<Value>`.
- `EntityGraphics::resolve(&self, sel: Selector, out: &mut Vec<Layer>) -> bool` (~514) appends `resolve(&self.source,
  sel, out)`, then each part, then the visualisations. Within one entity, the layers draw in that order, so a part
  draws over the main picture.
- The offshore pump (data dump, offshore-pump.offshore-pump): `graphics_set.animation` is the main picture (per
  direction, `layers` with a `draw_as_shadow` layer). `graphics_set.base_pictures` is `{north, east, south, west}`, one
  sprite each (e.g. north: offshore-pump_North-legs.png 114x106, scale 0.5, shift [-0.03125, -0.15625]), with no shadow
  layer. `graphics_set.base_render_layer` is "ground-patch". The legs go under the pump's body.
- Tests for `from_prototype` and parts are around ~1141-1410 (e.g. the splitter's `structure_patch` test at ~1327).

Steps:
1. Add `fn type_under_parts(kind: &str) -> &'static [&'static str]`: further keys drawn under the main picture. It
   returns `&["graphics_set.base_pictures"]` for "offshore-pump" and `&[]` otherwise. Doc comment: "Further keys drawn
   under the main picture, for types whose picture stands on a base: the offshore pump's legs."
2. Store them like `parts`, as a new field `under_parts: Vec<Value>` (doc: "Parts drawn under the main picture (see
   `type_under_parts`)"), filled the same way in `from_prototype`.
3. In `resolve`, resolve `under_parts` first, before `self.source`. The return value stays "the main picture
   resolved" (`any` from the source).
4. Tests:
   - An offshore-pump prototype with a `graphics_set` of `animation` (a 4-direction layers set, one layer a shadow) and
     `base_pictures` (4 directions, distinct sizes). `resolve` for dir16 0 gives the north legs layer first, then the
     north animation layers. For dir16 4 it gives the east legs first.
   - A prototype of another type with `base_pictures` draws no legs.

Out of scope: `base_render_layer` (the legs share the pump's layer and draw first, which puts them under it),
`fluid_animation`, `glass_pictures`, `underwater_pictures`, and the app crate.

Acceptance:
- `CARGO_TARGET_DIR=target-pl1 cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` and `cargo fmt
  --check` are clean (from `client/`).
- `git diff --stat` lists only assets/src/graphics.rs.
- The planner captures play-build-pump-red (held) and a placed pump against the game.

## BG1 (Unleashed-Bridge): a ghost built over a different ghost replaces it

Measured on 2026-12-12 with the automated play tests (tools/capture/auto.py, cases play-build-ghost-crossing and
play-build-ghost-replace) against a scratch copy of the bridge:
- A ghost underground built on a tile holding a ghost transport belt is refused with "Can't place that there".
- In `build_ghost`, `can_place(... build_check_type.manual)` answers true there. It is `surface.create_entity` of the
  new `entity-ghost` that fails (returns nil), because the old ghost is in the way. GR1 destroys the ghosts under a
  build only after `create_entity` succeeds.
- Destroying them first, when `placeable` is true, makes both cases pass. Switching the check to `manual_ghost`
  doesn't help.

Repo: /home/jim/repos/Unleashed-Bridge (branch main). Work in a worktree:
`git -C /home/jim/repos/Unleashed-Bridge worktree add /home/jim/repos/Unleashed-Bridge-bg1 -b bg1-ghost-over-ghost main`.

Files: `mod/scripts/building.lua`, `tests/fake_factorio.lua`, `tests/test_bridge.py` only.

Context:
- building.lua `local function build_ghost(c, proto, position, direction, mirror, super, old, force_exit)` (~453).
  Near its end:
  `local under = placeable and ghosts_under(surface, proto, position, direction, nil) or {}`
  `if not placeable or not surface.create_entity(spec) then puppet.message(refusal(...)) else destroy_ghosts(under) end`.
  `ghosts_under` (~212) and `destroy_ghosts` (~230, which sends the removals) are GR1's. The comment at ~209 says the
  ghosts are replaced "only once the build has succeeded, so a refused build loses none".
- tests/fake_factorio.lua `surface.create_entity = function(p)` (~4178). It refuses a non-ghost over a replaceable
  entity (`elseif p.name ~= "entity-ghost" and replaceable(p) then return nil`), but lets a ghost be created over
  another ghost, which the game does not.
- Tests: tests/test_bridge.py has the GR1 tests (search for "ghost"). Run the suites with `tools/run-tests.sh` (a
  `.venv` with requirements-dev.txt; create it in the worktree if missing, as README "Development" says).

Steps:
1. fake_factorio.lua `create_entity`: when `p.name == "entity-ghost"` and an existing `entity-ghost` overlaps the new
   ghost's footprint (its inner prototype's tile size, turned for east/west; the same `bounds` test the file uses
   elsewhere), return nil. Comment: "2.1.25 won't create a ghost over another ghost (measured 2026-12-12): the old one
   must go first."
2. building.lua `build_ghost`: when `placeable`, destroy the ghosts under the build before `create_entity`. `placeable`
   already means the game's check passed with the ghosts there, so the create then succeeds. Update the GR1 comment
   (~209) to say: a ghost build clears the ghosts under it just before it is created, since the game won't create a
   ghost over a ghost, and only once the game's check has passed. A real build still replaces them only after it
   has succeeded.
3. Tests in test_bridge.py:
   - A ghost underground built over a ghost transport belt leaves one ghost, the underground, and sends the belt
     ghost's removal. This fails before step 2 with step 1 in place.
   - A ghost that the check refuses (e.g. over a real chest) leaves the ghosts under it.
   - The existing GR1 tests still pass.

Out of scope: the real-build path, `super` (super-forced) ghosts, the client.

Acceptance:
- `tools/run-tests.sh` passes.
- `git diff --stat main` lists only the three files.
- Commit on branch bg1-ghost-over-ghost in the worktree. The planner re-runs the two auto cases with `--bridge-mod`
  pointing at the worktree's `mod`.
