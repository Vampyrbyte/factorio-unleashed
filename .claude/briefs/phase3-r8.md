# Phase 3, round 8 briefs

Start branch: `phase3`. FR1 and PV6 run in parallel (FR1: `tools/capture/` only; PV6: client only).
FR2 (client fast-replace rule) is written after FR1's table is measured.

Evidence:
- The user (2026-12-10): a belt held over a placed splitter is fast-replaced (green) only facing the same way as
  the splitter; another way, red with the red box. Undergrounds: a belt over one must face the same or the
  reverse way, not across. Captures (2026-12-10, `~/.cache/factorio-unleashed/captures/q2a`, `q2b`): a north
  belt over an east splitter is red with the striped mark in both the game and ours. Ours turns a belt over a
  splitter red in every direction, because `placement::replaces` asks for the old box inside the new one. The
  direction rule isn't in the prototype data (a belt's box is square), so FR1 asks the game
  (`LuaSurface.can_fast_replace`, `LuaPlayer.can_build_from_cursor`) for the whole table.
- Out of reach (captures `q3_1`, `q3_2`): the game's too-far belt preview measures [120.4, 100.7, 31.5]. Blending
  `buildable_too_far` [0.6, 0.6, 0.3, 0.1] in display values (0.6·belt + 0.9·ground, display 0-255) over the game
  window's cloud-shadowed ground gives [121, 101, 33]. Ours measures [114, 95, 32], which matches the same
  blend done in linear values. PV6 blends the too-far preview in display values.

## FR1 (capture tools): the game's fast-replace table

Goal: `capture.py --fast-replace-table` writes `fast_replace.json` to the run's output folder. For every layout of
placed belts, undergrounds or splitters, and every held entity, facing and spot over them, it records whether the
game would fast-replace (`LuaSurface.can_fast_replace`) and whether the cursor build is allowed
(`LuaPlayer.can_build_from_cursor`).

Context: `tools/capture/unleashed-capture/control.lua`. Read the protocol comment at the top, `preview_scene`
(about line 830: clearing an area and making grass), `play_setup` (about line 1221: player 1 and its inventory),
`HANDLERS` (about line 1253) and how a handler replies. Read `tools/capture/capture.py`: `parse_args`, `main`,
`request` (about line 411), `take_screenshot` (about line 447: files the mod writes land in
`INSTANCE / "write" / "script-output" / <path>`).

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`. Nothing else.

Interfaces:
- Request `{"t":"fast_replace", "id":N, "x":X, "y":Y, "path":"capture/fast-replace.json"}`. Reply
  `{"t":"fast_replace_done", "id":N, "path":PATH, "rows":COUNT}`, or `{"t":"shot_error", "id":N, "error":TEXT}`
  on failure (the existing pcall wrapper already makes that from an error).
- The file at `script-output/<path>`: a JSON array (`helpers.table_to_json`) of rows
  `{"layout":L, "placed_dir":PD, "held":H, "held_dir":HD, "dx":DX, "dy":DY, "fast_replace":B1, "cursor":B2}`.
  PD and HD are `defines.direction` values (0, 4, 8, 12). DX and DY are the held entity's centre minus
  (cx, cy) (see step 2). B1 and B2 are booleans, or the string `"error: <message>"` if the call raised.
  (Added after FR1, branch fr1b: the held list has the fast tier too, and each row has `"placed_actual":PA`,
  the direction the game gave the layout's first entity.)

Steps (control.lua):
1. Add `local function fast_replace_table(msg)` after `preview_scene`. Add it to the protocol comment at the
   top, with the request and reply formats above.
2. Set `cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)` and
   `surface = game.surfaces["nauvis"]`. Get `player = game.get_player(1)` and return
   `{ t = "shot_error", id = msg.id, error = "no player" }` without one. If `player.character` is set, call
   `player.teleport({ cx - 5.5, cy + 0.5 })`. The area cx-1..cx+3 is then in reach but clear of the character.
3. Once, at the start: destroy every non-character entity in `area = {{cx - 3, cy - 3}, {cx + 5, cy + 5}}`,
   destroy the decoratives there, and set those tiles (x from cx-3 to cx+4, y from cy-3 to cy+4) to `grass-1`
   with `surface.set_tiles(tiles, true, false, false, false)`, as `preview_scene` does. Then define a local
   closure `local function wipe()` inside `fast_replace_table` that only destroys every non-character entity in
   `area` (no tiles, no decoratives). Name it `wipe`, not `clear`: the file already has a top-level
   `local function clear(surface, area)` at about line 121.
4. Layouts. Each is a function of the placed direction `pd` that returns a list of
   `{name, position, direction, type}` (`type` only for undergrounds), with positions relative to (cx, cy):
   - `"belt"`: one `transport-belt` at (0.5, 0.5).
   - `"belt-pair"`: two `transport-belt`s, at (0.5, 0.5) and (1.5, 0.5) when pd is north or south, and at
     (0.5, 0.5) and (0.5, 1.5) when pd is east or west (side by side across the belt's direction, as a splitter
     covers them).
   - `"underground-input"`: one `underground-belt` at (0.5, 0.5), `type = "input"`.
   - `"underground-output"`: one `underground-belt` at (0.5, 0.5), `type = "output"`.
   - `"splitter"`: one `splitter` at (1.0, 0.5) when pd is north or south, at (0.5, 1.0) when east or west.
5. Held entities: `transport-belt`, `underground-belt`, `splitter`. Held spots: every centre (dx, dy) with dx and dy
   in {-1.0, -0.5, 0.0, ..., 3.0} (steps of 0.5) that fits the held entity's grid. A 1x1 entity needs both dx and
   dy to end in .5. A splitter facing north or south needs dx whole and dy ending in .5. A splitter facing east or
   west needs dx ending in .5 and dy whole. Keep a spot only if the held entity's collision box there overlaps
   the box of a placed entity. Take boxes from `prototypes.entity[name].collision_box` (fields `left_top.x`, `left_top.y`,
   `right_bottom.x`, `right_bottom.y`), turned for east/west by swapping x and y extents, and test overlap with strict `<` on both axes.
6. For each layout, each pd in {north, east, south, west}, each held entity, each held direction hd in the same
   four, and each kept spot:
   - `wipe()`.
   - Create the layout's entities with `force = "player"`. If any create fails, record nothing for this layout
     and pd, and add `"<layout> <pd>"` to a `failed` list.
   - Call `surface.can_fast_replace { name = held, position = {cx + dx, cy + dy}, direction = hd, force = "player" }`.
   - Put the item in the cursor with `player.cursor_stack.set_stack { name = held, count = 1 }` and call
     `player.can_build_from_cursor { position = {cx + dx, cy + dy}, direction = hd }`.
   - Wrap each call in `pcall`, and store `"error: " .. tostring(err)` when it fails.
   - Append the row.
   Clear the layout before each (layout, pd) so state doesn't carry over. Rows may come from re-creating the
   layout for each spot, which is fine: the counts are small.
7. Afterwards: `player.cursor_stack.clear()`, then `wipe()`. Write the JSON with
   `helpers.write_file(msg.path, helpers.table_to_json(rows), false)`. Return
   `{ t = "fast_replace_done", id = msg.id, path = msg.path, rows = #rows, failed = failed }`.
8. Register it in `HANDLERS` as `fast_replace = fast_replace_table`.

Steps (capture.py):
9. Add `ap.add_argument("--fast-replace-table", action="store_true", help="write the game's fast-replace table (belts, undergrounds, splitters held over each other, every facing) to fast_replace.json in the output folder, and take no screenshots")`.
10. In `main`, inside `with session(args) as save:` and before the `--scene` painting, if `args.fast_replace_table`:
    - `rel = "capture/fast-replace.json"`, `target = INSTANCE / "write" / "script-output" / rel`, unlinking it if
      it exists.
    - `reply = request(args, {"t": "fast_replace", "x": x, "y": y, "path": rel}, ("fast_replace_done", "shot_error"))`,
      with x, y from `args.at`.
    - On `shot_error`: `sys.exit(f"the fast-replace table failed: {reply.get('error')}")`.
    - Otherwise wait up to `args.timeout` for `target` to exist, polling every 0.25 s, and copy it to
      `out / "fast_replace.json"`.
    - `log(f"fast-replace table: {reply.get('rows')} rows in {out / 'fast_replace.json'}" + (f" (failed: {reply['failed']})" if reply.get("failed") else ""))`,
      then `return` (no client, no screenshot, no diff).

Out of scope: the client, the other scenes and handlers, look.py, harness.py.

Acceptance:
- `python3 -I -m py_compile tools/capture/capture.py` passes. `python3 tools/capture/capture.py --help | grep -c "^  --fast-replace-table"` prints 1.
- `luac -p tools/capture/unleashed-capture/control.lua` passes if `luac` is installed. Otherwise say so in the
  report.
- The coder does not run Factorio. The tester runs, under the capture lock:
  `python3 tools/capture/capture.py --nested --fast-replace-table --at 40,40 --name fr1`. It should print 432 rows
  (belt 64, belt-pair 120, underground-input 64, underground-output 64, splitter 120) with no failed layouts.
  The rows with layout `belt`, pd 0, held `transport-belt`, hd 4, dx 0.5, dy 0.5 are expected to show
  `fast_replace` true (a belt turned). If they don't, report it; it doesn't fail the run.

## PV6 (client): out of reach, the preview blends in display values

Goal: an out-of-reach preview (`Verdict::TooFar`, not a ghost build) gets its sprites flagged `SPRITE_DISPLAY`
and sorted into a new `DISPLAY_PASS`, after the objects and before the ghost previews. The renderer draws that run
with the existing `fs_display` pipeline (`SpritePass::draw_display`) through the frame's non-sRGB view, so the
premultiplied `buildable_too_far` tint blends in display values, as in the game:
`out = 0.6·S + (1 − 0.1·Sa)·dst`, all in display values.

Context:
- `client/crates/app/src/game.rs`: `PreviewLook` (about line 2108), `preview_look` (about line 2122), its test
  `the_preview_look_follows_the_verdict_and_ghosts` (about line 2704), and the build-preview block in `scene`
  (about lines 1817-1910, starting at `// The build preview: the hand's entity at its spot`).
- `client/crates/app/src/graphics.rs`: the pass constants (about lines 182-205), the pass→flag match in the
  sprite builder (about line 518: `SHADOW_PASS => SPRITE_SHADOW, AREA_PASS => SPRITE_AREA, LIGHT_PASS => SPRITE_LIGHT`),
  `tint_placed` (about line 1515), `ghost_placed` (about line 1550), and the test
  `passes_sort_ground_shadows_placed_ghosts_objects_previews_then_lights` (about line 2185).
- `client/crates/render/src/sprite_pass.rs`: the `SPRITE_*` flags (about lines 23-38), `draw_display`.
- `client/crates/render/src/lib.rs`: the re-export (line 26), `encode` (about lines 660-725: the "supply areas"
  pass on `raw` is the pattern to copy), `area_run`, `run_of`, `ghost_runs`, and the tests module (helper
  `sprite(flags)`, `area_run_is_the_supply_areas`).
- `client/crates/render/src/sprite.wgsl`: `fs_display` (about line 183) is used unchanged. With the straight
  tint [6, 6, 3, 0.1] it gives rgb `srgb_encode(texel)·6·0.1·texel.a` = 0.6·display colour, and alpha
  0.1·texel.a. That is the game's premultiplied [0.6, 0.6, 0.3, 0.1].

Files: `client/crates/render/src/sprite_pass.rs`, `client/crates/render/src/lib.rs`,
`client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`. Nothing else. The shader is unchanged.

Interfaces:
- `sprite_pass.rs`: `pub const SPRITE_DISPLAY: u32 = 128;`, with the doc "A build preview blended in display
  values through the frame's non-sRGB view (`fs_display`): the out-of-reach preview. Drawn after the objects and
  before the ghost previews." Re-export it from `lib.rs` next to `SPRITE_AREA`.
- `lib.rs`: `fn display_run(sprites: &[SpriteInstance]) -> Option<(u32, u32)>` returns
  `run_of(sprites, |s| s.flags & SPRITE_DISPLAY != 0)`.
- `graphics.rs`:
  - Add `const DISPLAY_PASS: u8 = 5;`. Renumber `GHOST_PASS` to 6 and `LIGHT_PASS` to 7, and fix their doc
    comments' order words.
  - Add `pub fn display_placed(out: &mut [(SortKey, SpriteInstance)])`. It sets `key.0 = DISPLAY_PASS` and
    `sprite.flags |= SPRITE_DISPLAY` on every entry. Doc: "Moves a build preview's sprites to the display pass:
    blended in display values after the objects (the out-of-reach preview, see `SPRITE_DISPLAY`)."
  - Import `SPRITE_DISPLAY` from `unleashed_render`.
- `game.rs`: `PreviewLook` gets `display: bool`, with the doc "Blended in display values (`display_placed`): out of
  reach." It is true only for `(Verdict::TooFar, false)`; every other arm sets `display: false`.

Steps:
1. Add the flag, the re-export, `DISPLAY_PASS`, the renumbering and `display_placed` as above. The pass→flag match
   needs no `DISPLAY_PASS` arm: the preview's sprites are made in `OBJECT_PASS` and moved by `display_placed`.
2. `game.rs` build-preview block: right after `let look = preview_look(...)`, add
   `let preview_start = self.sorted.len();`. Right after `g.place(&placed, &mut self.sorted);` (before the
   underground gap, the inserter marks, the collision marks and the not-allowed boxes), add:
   ```rust
   // Out of reach, the preview (its caps too) blends in display values, as the game's too-far tint does.
   if look.display {
       crate::graphics::display_placed(&mut self.sorted[preview_start..]);
   }
   ```
   Use the path the file already uses for graphics items. If `graphics` is imported as a module, call
   `graphics::display_placed`.
3. `lib.rs` `encode`:
   - After `let (under, over) = ghost_runs(sprites, lights);`, add
     `let display = display_run(&sprites[..over.0 as usize]);`.
   - The "sprites" pass draws `shadows.max(areas.map_or(0, |a| a.1)).max(under.1)..display.map_or(over.0, |d| d.0)`.
     Keep `draw_boxes` in it.
   - Then, before the ghost previews:
     ```rust
     // The out-of-reach preview over the objects: blended in display values, as the game's too-far tint is.
     if let Some((d0, d1)) = display {
         let mut pass = begin(&mut encoder, "display previews", &raw, false, 1);
         self.sprites.draw_display(&mut pass, &self.camera_bind_group, d0..d1);
     }
     ```
   - Add `debug_assert!(display.is_none_or(|d| d.1 == over.0), "the display previews come right before the ghost previews");`.
   - Update `draw`'s doc comment: the sprite order is "... then the rest, then the display previews
     ([`SPRITE_DISPLAY`]), then the ghost previews ...", plus one sentence: "The display previews are blended in
     display values, over the objects."
4. Tests:
   - `lib.rs`: `display_run_is_the_display_previews`. For the frame
     `[sprite(0), sprite(SPRITE_SHADOW), sprite(0), sprite(SPRITE_DISPLAY), sprite(SPRITE_DISPLAY), sprite(SPRITE_GHOST), sprite(SPRITE_LIGHT)]`,
     `display_run(&frame)` is `Some((3, 5))`. For `[sprite(0), sprite(SPRITE_GHOST)]` it is `None`.
   - `graphics.rs`: `display_placed_moves_to_the_display_pass_and_flags`. Two entries, keys
     `(OBJECT_PASS, RenderLayer::AirObject, 10, 20, 0)` and `(OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 0, 1)`,
     with flags `0` and `SPRITE_ADDITIVE` (already imported). After `display_placed`: keys `(DISPLAY_PASS, AirObject, 10, 20, 0)` and
     `(DISPLAY_PASS, AirObject, i64::MIN + 2, 0, 1)`, flags `SPRITE_DISPLAY` and `SPRITE_ADDITIVE | SPRITE_DISPLAY`.
   - `graphics.rs` `passes_sort_...`:
     - The second const assert becomes
       `PLACED_GHOST_PASS < OBJECT_PASS && OBJECT_PASS < DISPLAY_PASS && DISPLAY_PASS < GHOST_PASS && GHOST_PASS < LIGHT_PASS`.
     - Add the key `(DISPLAY_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, 0)` to `keys`.
     - Expected passes become `[0, SHADOW_PASS, AREA_PASS, PLACED_GHOST_PASS, OBJECT_PASS, DISPLAY_PASS, GHOST_PASS, LIGHT_PASS]`.
     - Rename the test to `passes_sort_ground_shadows_placed_ghosts_objects_display_ghost_previews_then_lights`.
   - `game.rs` `the_preview_look_follows_the_verdict_and_ghosts`: add `display: false` to `buildable`, `blocked`
     and `ghost`, and `display: true` to `too_far`. Its assertions are otherwise unchanged.

Out of scope: the shader, `PreviewTints` and its values, the held pole's supply area, ghost builds, the placement
check, the other passes. Accepted: out of reach, the underground gap, its pair box, the inserter marks and the
cursor box (all still in `OBJECT_PASS`) draw under the preview.

Acceptance: `cd client && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`
all pass (use `CARGO_TARGET_DIR=target-<worktree>`). `grep -n "SPRITE_DISPLAY" client/crates/render/src/lib.rs`
shows the re-export, `display_run` and the test. The tester then measures the too-far belt with the
`q3` method (see the round's evidence). For each channel, compute "added light" = the preview's mean minus 0.9 ×
the adjacent ground's mean, in the game window and in ours. Ours should move from about [42, 32, 17] (before) to
within 6 levels of the game's in each channel (animation phase adds 1-2 levels of noise).

## FR2 (client): the belt family's fast-replace rule, from the game's table

Evidence: the game's table (`~/.cache/factorio-unleashed/captures/fr1b/fast_replace.json`, 864 rows, FR1 plus the
fast tier; `fast_replace` and `cursor` agree in every row; `placed_actual` = `placed_dir` in every row, so an
underground exit keeps its direction). By the held entity's facing relative to the placed one (`rel`, 0 same,
8 reverse, 4/12 across), the held entity is built over the placed one when:

| held ↓ / placed → | transport-belt | underground-belt | splitter |
|---|---|---|---|
| transport-belt | other name: any rel; same name: rel ≠ 0 | rel 0 or 8 | rel 0 |
| underground-belt | rel 0 or 8 | other name: rel 0 over an entrance, rel 8 over an exit; same name: not measured | rel 0 |
| splitter | rel 0 (each belt it covers) | rel 0 | at the exact spot only; other name: rel 0 or 8; same name: rel 8 |

Where it isn't built over, the placed entity is an obstacle and is marked (the red striped box; game capture q2a:
a north belt over an east splitter), except the same name, same facing, at the exact spot: unmarked, as now.
Tiers behave alike, and mods add tiers, so the rule goes by the prototypes' types, never their names.

Goal: `placement.rs` judges a belt, underground or splitter held over a placed belt, underground or splitter of
the same fast-replace group by the table above, instead of by `replaces` (box inside box) and the same-name rule.

Context: `client/crates/app/src/placement.rs`: `entity_obstacles` (the loop over entities round our box),
`replaces`, `blocked_tiles` (skips unmarked obstacles), the tests module (`world()`, `db()`, `entity()`,
`place()`, `at()`, `edge_fixtures`). `BuildProto.kind` is the prototype type
(`unleashed_assets::building::BuildProto`). `Entity.belt_output` is true for an underground's exit.

Files: `client/crates/app/src/placement.rs` only.

Steps:
1. Add, after `replaces`:
   ```rust
   /// The belt family's fast-replace rule (types transport-belt, underground-belt and splitter), from the game's
   /// table (capture.py --fast-replace-table): whether `held` (named `held_name`, facing `dir`) is built over the
   /// placed `other` (named `other_name`, the entity `e`), `at_spot` when their centres are the same. None when
   /// either isn't of the family, their fast-replace groups differ (or are None), or both are the same
   /// underground (not measured: the old rule stands).
   fn belt_replaces(
       held_name: &str,
       held: &BuildProto,
       dir: u8,
       other_name: &str,
       other: &BuildProto,
       e: &Entity,
       at_spot: bool,
   ) -> Option<bool>
   ```
   Body: return None unless `held.fast_replace.is_some() && held.fast_replace == other.fast_replace`.
   `let rel = dir.wrapping_sub(e.dir) & 15; let same = rel == 0; let rev = rel == 8; let named = held_name == other_name;`
   then `match (held.kind.as_str(), other.kind.as_str())`:
   - `("transport-belt", "transport-belt")` => `Some(!named || !same)`
   - `("transport-belt", "underground-belt") | ("underground-belt", "transport-belt")` => `Some(same || rev)`
   - `("underground-belt", "underground-belt")` => `if named { None } else if e.belt_output { Some(rev) } else { Some(same) }`
   - `("splitter", "splitter")` => `Some(at_spot && if named { rev } else { same || rev })`
   - `("splitter", "transport-belt" | "underground-belt") | ("transport-belt" | "underground-belt", "splitter")` => `Some(same)`
   - `_` => `None`
2. In `entity_obstacles`, right after `let at_spot = ...;`, insert:
   ```rust
   if let Some(built_over) = belt_replaces(name, proto, dir, &eproto.name, theirs, e, at_spot) {
       if !built_over {
           out.push((b, !(same && at_spot && e.dir == dir)));
       }
       continue;
   }
   ```
   The existing same-name and `replaces` lines stay below it, for everything else.
3. Update `obstacles`' doc comment: add "Belts, undergrounds and splitters follow the game's own table instead
   (`belt_replaces`)."
4. Tests (tests module). In `db()`, set `kind = "transport-belt"` on `belt` (before it is cloned into
   `fast-belt`, so both get it). Add a fixture fn:
   ```rust
   /// Adds the belt family's fixtures: "ug" and "fast-ug" (underground-belt), "splitter" and "fast-splitter"
   /// (2x1, box x ±0.9, y ±0.4), all in the belts' fast-replace group "belt". Ids in the world: 40 ug, 41 fast-ug,
   /// 42 splitter, 43 fast-splitter.
   fn belt_family(w: &mut World, db: &mut BuildDb)
   ```
   (undergrounds: `proto(0.4, &["object", "water_tile"])` with kind "underground-belt", fast_replace
   Some("belt"); splitters: the same layers, kind "splitter", size [2, 1], collision_box [[-0.9, -0.4], [0.9, 0.4]],
   fast_replace Some("belt"); world EntityProto entries as `edge_fixtures` makes them). A helper
   `fn dir_at(w: &World, db: &BuildDb, name: &str, pos: [f64; 2], dir: u8) -> Verdict` calls
   `check(w, db, name, &db.entities[name], pos, dir, None, None)` (no character, no reach).
   All positions are on grass (y 3.5 row). Each test builds a fresh world and db with `belt_family`.
   - `a_belt_goes_over_a_splitter_only_facing_its_way`: splitter (id 42) at (4.0, 3.5) dir 0. `belt` at
     (3.5, 3.5): dir 0 Buildable; dir 4 and dir 8 Blocked. `blocked_tiles(&w, &db, "belt", &db.entities["belt"], [3.5, 3.5], 4, None)`
     is `vec![[3, 3]]`.
   - `belts_and_undergrounds_replace_each_other_the_same_or_reverse_way`: an underground (id 40) at (3.5, 3.5)
     dir 0, `belt_output` false, then again with `belt_output` true: `belt` dir 0 and 8 Buildable, dir 4 and 12
     Blocked, both times. A `belt` (id 21) at (3.5, 3.5) dir 0: `ug` dir 0 and 8 Buildable, dir 4 Blocked.
   - `another_tier_of_underground_upgrades_an_entrance_its_way_and_an_exit_reversed`: `ug` (id 40) at
     (3.5, 3.5) dir 0. Entrance (`belt_output` false): `fast-ug` dir 0 Buildable, dir 8 Blocked. Exit
     (`belt_output` true): `fast-ug` dir 8 Buildable, dir 0 Blocked.
   - `a_splitter_goes_over_belts_and_undergrounds_facing_its_way`: belts (id 21) dir 0 at (3.5, 3.5) and
     (4.5, 3.5): `splitter` at (4.0, 3.5) dir 0 Buildable, dir 8 Blocked. With only the belt at (3.5, 3.5): dir 0
     Buildable. With the belt at (3.5, 3.5) dir 0 and one at (4.5, 3.5) dir 4: dir 0 Blocked. With an underground
     (id 40) dir 0 at (3.5, 3.5) alone: dir 0 Buildable, dir 8 Blocked.
   - `an_underground_goes_over_a_splitter_only_facing_its_way`: splitter (id 42) at (4.0, 3.5) dir 0: `ug` at
     (3.5, 3.5) dir 0 Buildable, dir 8 Blocked.
   - `a_splitter_over_a_splitter_needs_the_exact_spot`: splitter (id 42) at (4.0, 3.5) dir 0. `splitter` at
     (4.0, 3.5): dir 8 Buildable; dir 0 Blocked with `blocked_tiles` empty (unmarked). `splitter` at (5.0, 3.5)
     dir 0 Blocked. `fast-splitter` at (4.0, 3.5): dir 0 and dir 8 Buildable; at (5.0, 3.5) dir 0 Blocked.
   - `another_tier_of_belt_upgrades_a_belt_facing_its_way`: belt (id 21) at (3.5, 3.5) dir 0: `fast-belt` dir 0
     Buildable; `belt` dir 0 Blocked (unchanged rule).
   Existing tests must pass unchanged (the "wide" fixtures are kind "test", so they keep the old rule).

Out of scope: the same underground over the same underground (left to the old rule until the user checks it in
game), loaders, lane splitters, other kinds, the bridge, hand.rs, the preview drawing.

Acceptance: `cd client && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`
all pass (use `CARGO_TARGET_DIR=target-<worktree>`). Then the tester, under the capture lock, with the phase3
release build (before) and the FR2 release build (after), each `--nested --window-grab --hand transport-belt`
(the hand faces north):
- the `ghosts` scene, cursor on the real (bottom row) east underground entrance: the game is red with the striped
  box; ours before is green (expected to be red with the box after);
- the `ghosts` scene, cursor on a tile of the real east splitter: red with the box in both, before and after;
- the `preview` scene case D (`--hand splitter` over the north pair): green in both, before and after.
Report each crop's MAE against the game window before and after.

## FR3 (client): an underground over the same underground is red, unmarked

Evidence: the user (2026-12-11), in the game: an underground held over an underground of the same tier is red in
all 4 facings, with no red striped box. Another tier over it is green in the same orientation (FR2 already:
rel 0 over an entrance, rel 8 over an exit, which looks the same), else red WITH the box (FR2 already marks it).
The game's table agrees on buildable/not (same tier: cursor false in every facing). A window-grab capture of this
case (captures/ugug-in, ugug-out) showed green in the game and is not trusted; this fix is checked by play test.

Goal: in `client/crates/app/src/placement.rs`, the same underground over the same underground is never built
over, and its obstacle is not marked.

Files: `client/crates/app/src/placement.rs` only.

Steps:
1. In `belt_replaces`, the `("underground-belt", "underground-belt")` arm becomes
   `if named { Some(false) } else if e.belt_output { Some(rev) } else { Some(same) }`.
   In its doc comment, replace "or both are the same underground (not measured: the old rule stands)" with
   "The same underground over the same underground is never built over (the user, in the game)." and fix the
   sentence's list so it reads "None when either isn't of the family, or their fast-replace groups differ (or are
   None)."
2. In `entity_obstacles`, the push in the `belt_replaces` hook becomes
   ```rust
   // Unmarked: the same entity facing the same way at our spot, or the same underground in any facing.
   let unmarked = same && at_spot && (e.dir == dir || proto.kind == "underground-belt");
   out.push((b, !unmarked));
   ```
3. Tests (tests module, using `belt_family`, `dir_at`, `entity`, `place` as FR2's tests do):
   - `the_same_underground_over_an_underground_is_red_without_a_mark`: for `belt_output` false and then true
     (a fresh world and db each time), `ug` (id 40) at (3.5, 3.5) dir 0. `ug` at (3.5, 3.5) is Blocked for
     dirs 0, 4, 8 and 12, and `blocked_tiles(&w, &db, "ug", &db.entities["ug"], [3.5, 3.5], d, None)` is empty
     for each of them.
   - `another_tier_of_underground_the_wrong_way_is_marked`: `ug` (id 40) at (3.5, 3.5) dir 0, entrance:
     `fast-ug` dir 4 is Blocked and `blocked_tiles(&w, &db, "fast-ug", &db.entities["fast-ug"], [3.5, 3.5], 4, None)`
     is `vec![[3, 3]]`.
   No existing test should change; if one fails, stop and report it instead of editing it.

Out of scope: anything else in placement, the preview drawing, the bridge.

Acceptance: `cd client && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`
all pass (use `CARGO_TARGET_DIR=target-<worktree>`). Play test (look.py), not a capture.
