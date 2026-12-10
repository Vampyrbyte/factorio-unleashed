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

## HC1 (tools + client): Captures with an item in the hand

Why: the user wants as much as possible checked automatically. Hand previews, pole supply areas,
underground partners and pipe covers in the hand can only be compared today by a person in look.py.
An ad-hoc measurement mod failed (it declared Factorio 2.0). This adds a supported way to capture
both sides with the same item in the hand.

Goal: `capture.py --hand ITEM [--cursor X,Y]` (and a case's optional `"hand"` / `"cursor"` in
cases.json, used by harness.py) captures the game with ITEM in the player's cursor and the
building preview shown, and the client's offscreen render with the same item in its hand and its
preview at the cursor tile.

Context: `tools/capture/unleashed-capture/control.lua` (`shot` ~54-82: `game.take_screenshot` with
`show_cursor_building_preview = false`), `tools/capture/capture.py` (`add_session_args`/`parse_args`
~61-100, `run_client` ~257, `take_screenshot` ~311, `main` ~365), `tools/capture/harness.py`
(`run_case` ~60), `client/crates/app/src/main.rs` (`USAGE` ~74, option parsing ~139-210, the
offscreen call ~865), `client/crates/app/src/offscreen.rs` (`Request` ~23, the loop ~69-120),
`client/crates/app/src/game.rs` (`hand: Hand` ~164, `preview` ~168, `player_pose` ~564,
`work_out_preview` ~621), `client/crates/app/src/main.rs` ~590-616 (how the window computes
`game.preview` each frame; copy that call).

Files: those four tool files and `main.rs`, `offscreen.rs`.

Steps:
1. control.lua `shot`: optional `msg.hand` (item name). When it is set and a valid item, put one of
   it in the first connected player's cursor (`player.cursor_stack.set_stack{name = hand, count = 1}`;
   if the mod already has a "the player" helper, use it) before `take_screenshot`, and pass
   `show_cursor_building_preview = msg.hand ~= nil`. Clear the cursor on the next tick (after the
   screenshot is taken: `game.set_wait_for_screenshots_to_finish` is already called; clear in an
   on_tick handler the tick after). An unknown item returns `shot_error` "no item NAME".
2. capture.py: `--hand ITEM` and `--cursor X,Y` (tiles, default: the view centre `--at`).
   `take_screenshot(..., hand=None)` sends `"hand"` when given. `run_client(..., hand=None,
   cursor=None)` passes `--hand ITEM --cursor X,Y` to the client when given. main passes them.
3. harness.py `run_case`: a case's optional `"hand"` and `"cursor"` go to both. Add a sentence to the
   `_doc` list in cases.json describing them.
4. Client `main.rs`: options `--hand ITEM` and `--cursor X,Y` (tiles; parse like `--at`), stored in
   `Opts` and passed in `offscreen::Request` (`hand: Option<String>`, `cursor: Option<DVec2>`).
   Add both to USAGE (offscreen only).
5. `offscreen.rs`: when `hand` is Some, set `game.hand.item = Some(item)`. Then each loop iteration,
   before `game.scene`, set `game.preview = game.work_out_preview(cursor, me, false)` with `cursor`
   (default `at`) and `me` = the player's position if `game.player_pose(tick)` gives one (as main.rs
   does). Nothing changes when `hand` is None.
6. Tests: a unit test for the `--hand`/`--cursor` option parsing if main.rs has parse tests (follow
   them); otherwise none for the client. `python3 -m py_compile` on the two Python files.

Out of scope: running Factorio (the coder doesn't); whether the game's screenshot draws the preview
at a cursor position: a factorio-tester checks that after the merge.

Acceptance: `cargo test --workspace`, clippy and fmt clean; `python3 -m py_compile
tools/capture/capture.py tools/capture/harness.py`; `luac -p` (or `luajit -bl`) on control.lua if
either is installed.

## PC1 (bridge + tools): Pipe-to-ground covers, from the game's open ends; a capture scene for them

Measured (factorio-tester, captures/ptg-ghosts, 2026-12-10): four lone pipe-to-grounds (N, E, S, W),
real and ghost. The game draws each one's pipe cover on its open, above-ground side, overhanging its
tile (the south one's concentric-ring end cap reaches ~0.3 tile below). Ours draws no cover at all,
so the picture ends flat at the tile edge on east, south and west; north looks right only because
its picture covers that side. Cause: the bridge counts pipe-to-ground as a pipe
(`registry.lua` `PIPE_TYPES`), so `extra_of_type` (`world_chunk.lua` ~196) sends only `pc` (the pipe
mask) and returns before `fluid_ends`, so no `fk`/`fo`. The client draws covers for any record's
open ends (`Fluid::World`, `graphics.rs` `fluid_layers`) and needs no change. Plain pipes draw their
ends with their own pictures in the game, not covers, so they stay as they are.

Goal: pipe-to-ground records carry `fk`/`fo` (the game's joined and open normal connections) besides
`pc`; a new capture scene `pipe-ends` and harness case show four lone pipe-to-grounds, real and
ghost.

Part A, bridge (worktree `~/repos/ub-wt/pc1`, branch `pc1-ptg-ends`, from bridge main):
Context: `mod/scripts/world_chunk.lua` (`fluid_ends` ~42, `extra_of_type` ~196),
`mod/scripts/registry.lua` (`PIPE_TYPES` ~67), `tests/world/` (find the FL1 `fk`/`fo` test with
`grep -rn '"fo"' tests/world`), `tools/protocol.py` (the `fk`/`fo` check), `docs/PROTOCOL.md` (the
`fk`/`fo` text).
Steps:
1. `extra_of_type`: in the `is_pipe` branch, when `t == "pipe-to-ground"`, also add `fluid_ends`
   (same pcall and merge as the fluid branch below) to the `{ pc = mask }` table.
2. Test next to the FL1 `fk`/`fo` test: a lone pipe-to-ground facing north has `fo` = its north
   neighbour's offset (`[0, -256]`) and `pc`; with a pipe on its north neighbour it has `fk` there
   and no `fo`. A plain pipe still has no `fk`/`fo`. Use the fake's existing fluid connection
   support. If the fake can't give a pipe-to-ground connections, extend it the smallest way the FL1
   test did for machines.
3. `docs/PROTOCOL.md`: say pipe-to-ground records carry `fk`/`fo` too.
Acceptance: `tools/run-tests.sh` all pass.

Part B, tools (worktree `~/repos/fu-wt/p3-pc1`, branch `phase3-pc1`, from client phase3):
Context: `tools/capture/unleashed-capture/control.lua` (`ghosts_scene` ~716-765 as the model, the
scene dispatcher `scene` ~878, where `msg.name == "ghosts"` is matched), `tools/capture/capture.py`
(`--scene` choices ~89), `tools/capture/cases.json` (`scenes`, `cases`).
Steps:
1. control.lua: `pipe_ends_scene(msg, surface)`, modelled on `ghosts_scene`: area
   `{ {cx - 2, cy - 6}, {cx + 16, cy + 6} }` cleared (not characters), decoratives destroyed, tiles
   `grass-1`; four `pipe-to-ground` facing north, east, south, west at x `cx + 0.5 + 4 * i`
   (i = 0..3), as entity-ghosts on row `cy - 2` (y `cy - 2 + 0.5`) and real on row `cy + 2`. Return
   `scene_done` with placed/failed as `ghosts_scene` does. Dispatch `msg.name == "pipe-ends"`.
2. capture.py: add `"pipe-ends"` to the `--scene` choices.
3. cases.json: scene `{"name": "pipe-ends", "at": "-60,-170"}` (after ghosts); case
   `{"name": "pipe-ends", "at": "-53.5,-169.5", "zoom": 2, "size": "1024x640", "look": "top row:
   pipe-to-ground ghosts facing north, east, south, west; bottom row: the same, real. Each has its pipe
   cover (the end cap) on its open side, overhanging its tile; east, south and west are not cut flat at
   the tile edge"}`.
Acceptance: `python3 -m py_compile tools/capture/capture.py`; `python3 -c "import json;
json.load(open('tools/capture/cases.json'))"`; `luac -p` on control.lua if installed.

## BD13: Ghost drags treat ghost belts as built ones; belts drag backwards too

Measured (the user, 2026-12-10): (1) placing ghost belts should treat existing ghost belts and ghost
undergrounds the way built ones are treated (crossing ones are obstacles an underground pair goes
over, same-way ones are kept, opposite ones are replaced). Code: `Game::drag_spot` (game.rs ~794)
classifies a tile from `self.belts` (built belts only); a ghost there is no obstacle to
`placement::check`, so a ghost drag lays belts over crossing ghost belts. (2) A drag backwards (the
cursor behind the start, against the belts' direction) lays belts along the line facing the
original direction, for ghosts and real belts, and crosses an obstacle with an underground pair as a
forward drag does. Code: `BeltDrag::advance` returns nothing for `k <= 0` (belt_drag.rs ~127).

Context: `client/crates/app/src/belt_drag.rs` (whole file: `BeltDrag`, `advance` ~117-215,
`advance_ghosts`, `turn`, `turn_towards`, tests and helpers `line`, `belt`, `under`, `BIG` ~250+),
`client/crates/app/src/game.rs` (`drag_spot` ~794, `drag_belts` ~819-870, the per-frame
`belts`/`ghost_belts` rebuild ~1085-1100 for how chunk entities and ghosts (`e.ghost`) are read,
`undergrounds_in` ~1968 as a model of a per-tile ghost lookup).

Files: `belt_drag.rs`, `game.rs`.

Part 1, ghost belts in a ghost drag (game.rs):
1. Add `fn ghost_belt_at(&self, tile: [i64; 2]) -> Option<u8>`: the direction (0..3, `dir4`) of a
   ghost whose prototype kind is "transport-belt" or "underground-belt" standing on `tile` (its
   position floored to the tile), from the chunk holding that tile; None if there is none. Model it
   on `undergrounds_in` (chunk lookup, `w.entity_protos.get(&ghost_id)`, `FIXED_ONE`). Don't use
   `self.ghost_belts`: it also holds the hand's preview.
2. `drag_spot`: after the built-belt check, when `ghost` is true and `ghost_belt_at(tile)` is
   Some(d), return the same match as for a built belt (`(d + 4 - dir) % 4`: 0 Same, 2 Free, else
   Blocked). A real drag (ghost false) is unchanged: a real build replaces a ghost.
3. Test in game.rs's tests if they can build a world with a ghost entity in a chunk (see existing
   tests that put entities in `w.chunks`); otherwise test `ghost_belt_at`'s tile rounding as a free
   function taking the chunks map, like `undergrounds_in`.

Part 2, backwards (belt_drag.rs):
1. `BeltDrag` gets `tail: [i64; 2]` (set to the start tile in `start`) and `tail_entrance: bool`
   (false).
2. `advance`: when `k <= 0`, return `self.advance_back(cursor, spot, under)` instead of nothing.
3. `advance_back`: the mirror of `advance` along the opposite step, from `tail`. Let
   `back = STEP[(dir + 2) % 4]`, `kb = (cursor - tail) . back`; nothing if `kb <= 0`;
   `tile(j) = tail + j * back`. Walk j = 1..=kb as `advance` does, with:
   - Same: `tail_entrance = false`, `last = j`.
   - Free: the same `belts_left` check; push `Belt { tile(j), dir }` (the drag's own `dir`, not
     `back`); `tail_entrance = false`; `last = j`.
   - TooFar: break.
   - Blocked: `left = budget`, `reach = under` when `left >= 2 && !tail_entrance`; the far end `e` =
     first Free in `j + 1 ..= last + r`. `Some(e) if e > kb`: break. `Some(e)`: push
     `Underground { tile(e), dir }` FIRST (it is upstream: the bridge makes it the entrance), then
     `Underground { tile(last), dir }` (it replaces the last belt; the entrance upstream makes it
     the exit); budget -2; `tail_entrance = true`; `last = e`; `j = e + 1`. None: the same gap
     logic as `advance`.
   - No MoveExit going backwards (out of scope).
   At the end `self.tail = tile(last)`. `turn`/`turn_towards` stay about the head only.
4. `advance_ghosts` needs no change (it calls `advance`).
5. Tests (belt_drag.rs, with the existing helpers; `line` is east along y = 0, so backwards is
   negative x): from `start([0, 0], 1)`: cursor [-3, 0] with nothing blocked -> `[belt(-1),
   belt(-2), belt(-3)]` (all facing east, dir 1); blocked at -2: cursor [-4, 0] ->
   `[belt(-1), under(-3), under(-1), belt(-4)]` (far entrance first, then the exit on -1); a forward
   then backward drag: cursor [2, 0] gives belts 1, 2, then cursor [-1, 0] gives `[belt(-1)]`, then
   cursor [3, 0] gives `[belt(3)]` (the head and tail are kept apart). Check the `line` helper
   accepts negative x; if it doesn't, extend it.

Acceptance: `cargo test --workspace`, clippy clean, fmt clean.

## GR1 (bridge): A build over a different ghost replaces it

Measured: the user: a real anything over a ghost anything replaces the ghost, and a ghost belt placed
over a different ghost belt overrides it. Code: `building.lua` `build_ghost` (~418) handles only a
ghost of the same entity (`ghost_at`: turn it); for a different one it creates the new ghost with
the old one still there (ghosts don't block `can_place`). The real path through `as_player.build`
(`build_from_cursor`) is the game's own and replaces ghosts itself, but the script path
(`surface.create_entity`, ~619 and ~642: underground exits, rolling stock, the same entity first)
doesn't.

Goal: before a ghost build creates its ghost, and before a script-path real build creates its
entity, every entity-ghost (any inner entity) under the new entity's footprint is destroyed, its
removal sent to the client as other removals are (`tracker.removal_message` + 
`transport.send_reliable_priority`, as `remove_old_exit` does). A same-name ghost at the exact spot
keeps today's behaviour (turned, or revived by a real build).

Context: `mod/scripts/building.lua` (`ghost_at` ~140, `remove_old_exit` ~185 as the removal model,
`build_ghost` ~418-475, `M.build` and its script path ~560-650), tests
`tests/world/02_walking_combat_mining.py` (the UM1 block near the underground tests: `ghost_row`,
`clear_row` helpers), `tests/fake_factorio.lua`.

Files: `building.lua`, `tests/world/02_walking_combat_mining.py`, the fake only if it needs to find
ghosts by area.

Steps:
1. `local function clear_ghosts_under(c, surface, proto, position, direction, keep)`: the footprint
   (tile_width x tile_height, swapped for east/west, shrunk by 0.1 like the super-forced
   `deconstruct_area` in `build_ghost`), `find_entities_filtered{area, type = "entity-ghost"}`;
   each one that isn't `keep` is destroyed with its removal sent.
2. `build_ghost`: right before `surface.create_entity(spec)` (both calls), call it with
   `keep = nil` (the same-name ghost case has returned earlier).
3. `M.build` script path: before each `surface.create_entity(spec)` that builds the real entity,
   call it, but keep a same-name ghost at the exact spot (`ghost_at`), which the existing revive
   path handles.
4. Tests (02, beside the UM1 block, in a clean row): a ghost transport belt facing east at a tile,
   then a ghost build of an underground-belt there: one ghost left, of the underground. A ghost
   belt east, then a real underground exit built there by the script path (an entrance two tiles
   behind first): the belt ghost is gone (its `del` sent) and the exit stands.

Acceptance: `tools/run-tests.sh` all pass.

## WG1 (tools): Grab the game's own window (`capture.py --window-grab`)

Why: the game's `take_screenshot` draws no cursor overlays (pole supply areas, held-item preview), so
those can only be measured from the real game window. The user OK'd grabbing the game window
(2026-12-10). A probe proved it works without changing focus: Factorio runs on XWayland (DISPLAY
`:1`), `xwininfo -root -tree` lists it as `0x7a00037 "Factorio 2.1.25" ... 1920x1080+3136+308`,
and `import -window 0x7a00037 out.png` (ImageMagick) gives the live 1920x1080 picture, unscaled.
The window shows the GUI (minimap, quickbar, shortcut bar, research box) and the player's character
at the view centre.

Goal: `capture.py --window-grab` also saves `window.png`: a grab of the capture instance's own
Factorio window, showing the player's view centred on `--at` at `--zoom`, with the GUI hidden and,
with `--hand ITEM`, ITEM held in the cursor. It's recorded in capture.json.

Context: `tools/capture/capture.py` (`parse_args` ~74-111, `session` ~246 sets
`args.factorio_pid`, `request` ~281, `take_screenshot` ~317, `main` ~374);
`tools/capture/unleashed-capture/control.lua` (`clear_cursor_at` ~56, `shot` ~57,
`goto_view` ~1003, `HANDLERS` ~1131; a handler's Lua error is already turned into `shot_error` by
the dispatcher).

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`.

Steps:
1. control.lua: after `goto_view`, add two handlers and register them in `HANDLERS` as
   `hold = hold` and `gui = view_gui`.
   - `hold(msg)`: `{"t":"hold","hand":ITEM}` puts one ITEM in player 1's cursor and keeps it there;
     without `hand` it clears the cursor.
     ```lua
     -- {"t":"hold","hand":ITEM}: one ITEM in player 1's cursor, kept there (no "hand": cursor cleared).
     local function hold(msg)
       local player = game.get_player(1)
       if not (player and player.connected) then
         return { t = "shot_error", id = msg.id, error = "no player" }
       end
       clear_cursor_at = nil -- a screenshot's pending clear must not empty what is held now
       if msg.hand == nil then
         player.cursor_stack.clear()
         return { t = "hold_done", id = msg.id }
       end
       if not prototypes.item[msg.hand] then
         return { t = "shot_error", id = msg.id, error = "no item " .. tostring(msg.hand) }
       end
       player.cursor_stack.set_stack { name = msg.hand, count = 1 }
       return { t = "hold_done", id = msg.id }
     end
     ```
   - `view_gui(msg)`: `{"t":"gui","show":BOOL}` shows or hides player 1's GUI. Fields that can't be
     set are skipped and listed in the reply, not an error:
     ```lua
     -- What {"t":"gui","show":false} hides for a window grab (update_entity_selection: no hover boxes).
     local GUI_FIELDS = { "show_controller_gui", "show_minimap", "show_research_info", "show_alert_gui",
       "show_side_menu", "show_quickbar", "show_shortcut_bar", "show_tool_bar", "show_hotkey_suggestions",
       "show_crafting_queue", "show_surface_list", "update_entity_selection" }
     local function view_gui(msg)
       local player = game.get_player(1)
       if not player then
         return { t = "shot_error", id = msg.id, error = "no player" }
       end
       local show = msg.show == true
       local settings = player.game_view_settings
       local missing = {}
       for _, field in ipairs(GUI_FIELDS) do
         if not pcall(function() settings[field] = show end) then
           missing[#missing + 1] = field
         end
       end
       pcall(function() player.game_view_settings = settings end) -- applies it if it was a copy
       return { t = "gui_done", id = msg.id, missing = missing }
     end
     ```
2. capture.py, module level, beside the other regexes:
   ```python
   X11_WINDOW = re.compile(r'^\s*(0x[0-9a-fA-F]+) "([^"]*)"')
   NET_WM_PID = re.compile(r"_NET_WM_PID\(CARDINAL\) = (\d+)")
   ```
   and these functions after `take_burst`:
   - `def factorio_windows(tree: str) -> list[tuple[str, str]]:` returns `(id, title)` for each line of
     `xwininfo -root -tree` output that matches `X11_WINDOW` with a title starting with `"Factorio"`,
     in order.
   - `def window_pid(xprop: str) -> int | None:` the number from `NET_WM_PID` in `xprop` output, or
     None.
   - `def png_size(data: bytes) -> tuple[int, int]:` width and height from the IHDR chunk:
     `int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")`.
   - `def find_window(pid: int) -> str:` runs `["xwininfo", "-root", "-tree"]` (capture_output,
     text, timeout 10). For each `factorio_windows` entry, it runs `["xprop", "-id", wid, "_NET_WM_PID"]`
     the same way and returns `wid` when `window_pid(...) == pid`. When none matches:
     `sys.exit(f"no Factorio window of pid {pid} (Factorio windows: {found})")`, where `found` is
     the `factorio_windows` list.
   - `def grab_window(args, out: Path) -> dict:`
     1. `missing = [t for t in ("xwininfo", "xprop", "import") if not shutil.which(t)]`. If any are
        missing: `sys.exit("--window-grab needs xwininfo, xprop and ImageMagick's import; missing: " + ", ".join(missing))`.
     2. `x, y` from `args.at` (as `take_screenshot` does). `request(args, {"t": "goto", "x": x, "y": y,
        "zoom": args.zoom}, ("goto_done", "shot_error"))`. On `shot_error`: `sys.exit` with its error.
     3. `reply = request(args, {"t": "gui", "show": False}, ("gui_done", "shot_error"))`. On
        `shot_error`: `sys.exit`. If `reply.get("missing")` is not empty,
        `log("couldn't hide: " + ", ".join(reply["missing"]))`.
     4. If `args.hand`: `request(args, {"t": "hold", "hand": args.hand}, ("hold_done", "shot_error"))`.
        On `shot_error`: `sys.exit`.
     5. `time.sleep(1.5)` (the game redraws).
     6. `wid = find_window(args.factorio_pid)`. `target = out / "window.png"`. Unlink it if it exists.
        `r = subprocess.run(["import", "-window", wid, str(target)], capture_output=True, text=True,
        timeout=30)`. If `r.returncode != 0` or `target` doesn't exist:
        `sys.exit("import failed: " + r.stderr[-2000:])`.
     7. Restore: `request(args, {"t": "gui", "show": True}, ("gui_done", "shot_error"))`. If
        `args.hand`: `request(args, {"t": "hold"}, ("hold_done", "shot_error"))`. Replies are not checked.
     8. `size = png_size(target.read_bytes())`. `log(f"window grab {wid} {size[0]}x{size[1]} in {target}")`.
        Return `{"path": "window.png", "window": wid, "size": list(size)}`.
3. capture.py `parse_args`: add `--window-grab` (`action="store_true"`, help: "also grab the game's
   own window into window.png: the player's view at --at/--zoom with the GUI hidden and --hand held,
   so cursor overlays such as pole supply areas show (the player's character stands at the centre).
   Needs xwininfo, xprop and ImageMagick's import (X11/XWayland)"). After parsing:
   `if args.window_grab and args.burst is not None: ap.error("--window-grab doesn't go with --burst")`.
4. capture.py `main`: right after `shutil.copyfile(shot, out / "game.png")` (still inside
   `with session(...)`), `grab = grab_window(args, out) if args.window_grab else None`. Define
   `grab = None` before the `with` so it always exists. Add `"window_grab": grab` to the
   capture.json dict.
5. capture.py's module docstring: one sentence on `--window-grab` after the `--daytime` sentence.

Out of scope: harness.py and cases.json; moving the mouse pointer (where the game draws the held
item's preview depends on the pointer, which this doesn't touch); running Factorio (a factorio-tester
checks it live after the merge); hiding the character.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py`; `luac -p tools/capture/unleashed-capture/control.lua`.
- `cd tools/capture && python3 -I -c` with `import sys; sys.path.insert(0, "."); import capture as c`
  and these asserts, all passing:
  - `c.factorio_windows('     0x7a00037 "Factorio 2.1.25": ("Factorio 2.1.25" "factorio")  1920x1080+3136+308  +3136+308\n     0x1200004 "Konsole": ("konsole" "konsole")  800x600+0+0  +0+0\n     0x7a00001 (has no name): ()  1x1+0+0  +0+0\n') == [("0x7a00037", "Factorio 2.1.25")]`
  - `c.window_pid("_NET_WM_PID(CARDINAL) = 16767\n") == 16767`
  - `c.window_pid("_NET_WM_PID:  not found.\n") is None`
  - `c.png_size(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" + (1920).to_bytes(4, "big") + (1080).to_bytes(4, "big")) == (1920, 1080)`
- `tools/capture/capture.py --help` lists `--window-grab`; `tools/capture/capture.py --game-only --burst 2 --window-grab`
  exits with "--window-grab doesn't go with --burst" (before starting Factorio).

## WG2 (tools): A hidden capture Factorio, with the pointer moved for window grabs (`--nested`)

Why: WG1's grab showed that the game draws no supply areas and no held-item preview unless the pointer
is over its window (captures/pole-b, pole-c), and on Wayland a script can't move the real pointer. The
user chose a hidden nested session (2026-12-10). A probe proved it works:
`gamescope --backend headless -W 1920 -H 1080 -w 1920 -h 1080 -- <factorio command>` with
`SDL_VIDEO_DRIVER=x11` made a new X display (a new socket `/tmp/.X11-unix/X3`, so `:3`). There
`DISPLAY=:3 xwininfo -root -tree` listed `0x400037 "Factorio 2.1.25" ... 1920x1080+0+0`,
`DISPLAY=:3 import -window 0x400037 a.png` grabbed it, and `DISPLAY=:3 xte 'mousemove 1277 1052'`
moved the game's pointer (it highlighted a shortcut button). Nothing appeared on the user's desktop.
`kill -INT` of Factorio's pid made both Factorio and gamescope exit.

Goal: a session option `--nested` runs the capture Factorio hidden in a headless gamescope instead of
on `--output`. With `--nested`, `--window-grab` grabs on that display and first moves the pointer to the
`--cursor` tile (default `--at`).

Context: `tools/capture/capture.py`: the docstring's last two sentences ~29-30, `add_session_args` ~65,
`Factorio` ~175-227 (`start`, `stop`), `launch` ~229, `session` ~256 (`args.factorio_pid`),
`find_window` ~405, `grab_window` ~416. `tools/capture/look.py` `parse_args` ~36-44. harness.py takes
the option through `add_session_args` and needs no change.

Files: `tools/capture/capture.py`, `tools/capture/look.py`.

Steps:
1. capture.py, module level after `NET_WM_PID`:
   ```python
   NESTED_SIZE = (1920, 1080)  # the hidden game's window, in pixels
   X11_SOCKETS = Path("/tmp/.X11-unix")
   ```
   and these functions before `class Factorio`:
   - `def x_displays() -> set[str]:` the names in `X11_SOCKETS` that match `X\d+` exactly (e.g.
     `{"X0", "X1"}`); an empty set if the folder doesn't exist.
   - `def new_display(before: set[str], after: set[str]) -> str | None:` among the names in `after`
     but not in `before`, the one with the lowest number, as `":N"`; None if there is none.
   - `def x_env(display: str | None) -> dict | None:` `dict(os.environ, DISPLAY=display)` when
     `display` is given, else None (subprocess then uses the normal environment).
   - `def pointer_pixel(at: str, cursor: str, zoom: float) -> tuple[int, int]:` the window pixel of
     tile `cursor` when the view is centred on `at` (both `"X,Y"`):
     `(round(NESTED_SIZE[0] / 2 + (cx - ax) * 32 * zoom), round(NESTED_SIZE[1] / 2 + (cy - ay) * 32 * zoom))`.
2. `add_session_args`: `--nested` (`action="store_true"`, help: "run Factorio hidden in a headless
   gamescope (1920x1080, nothing on the desktop) instead of on --output; --window-grab then also moves
   the game's pointer to --cursor. Needs gamescope, xwininfo and xprop").
3. `Factorio.__init__`: also `self.display = None` and `self.factorio_pid = None`.
   `Factorio.start(display_index)`: build the Factorio command as now into `cmd`. If `self.args.nested`:
   `before = x_displays()`, and `cmd = ["gamescope", "--backend", "headless", "-W", "1920", "-H", "1080",
   "-w", "1920", "-h", "1080", "--", *cmd]` (strings from `NESTED_SIZE`). Popen it as now (same env, same
   log file), plus `start_new_session=True` when nested, so gamescope, its Xwayland and Factorio share
   one process group whose id is `self.proc.pid`. Then, if nested, poll every 0.2 s up to
   `self.args.timeout` s for `new_display(before, x_displays())`. Store it in `self.display`. In each
   pass, if `self.proc.poll() is not None`: `sys.exit("gamescope exited:\n" + self.text()[-3000:])`. If
   no display appears in time: `self.stop()` and `sys.exit("gamescope made no X display")`.
4. `Factorio.stop()`: if `self.args.nested` and `self.proc` is still running: `os.killpg(self.proc.pid,
   signal.SIGINT)`, then `self.proc.wait(15)`. On `subprocess.TimeoutExpired`: `os.killpg(self.proc.pid,
   signal.SIGKILL)`, then `self.proc.wait()`. Ignore `ProcessLookupError` from either `killpg`. The
   whole group gets the signal, including Factorio and Xwayland. Otherwise do what it does now.
5. `find_window(pid: int | None, display: str | None = None) -> str`: run `xwininfo` and `xprop` with
   `env=x_env(display)`. When `pid` is None, return the first Factorio window. Keep the `sys.exit`
   message as is. Add `def xprop_pid(wid: str, display: str | None = None) -> int | None:` (the `xprop
   -id WID _NET_WM_PID` run and `window_pid` of its output) and use it inside `find_window`.
6. `launch(args, save)`: at the top, if `args.nested`:
   - `missing = [t for t in ("gamescope", "xwininfo", "xprop") if not shutil.which(t)]`. If any:
     `sys.exit("--nested needs gamescope, xwininfo and xprop; missing: " + ", ".join(missing))`.
   - `game = Factorio(args, save)`. Then, in `try:` ... `except BaseException: game.stop(); raise`
     (so a failure, `SystemExit` included, never leaves the hidden game running):
     - `game.start(1)`;
     - `game.wait_for(r"Lua UDP socket listening on port", "the Lua UDP port")`;
     - `game.factorio_pid = xprop_pid(find_window(None, game.display), game.display)`;
     - if `game.factorio_pid is None`: `sys.exit("couldn't read the hidden Factorio window's pid")`.
   - After the try: `log(f"Factorio is up hidden in gamescope on {game.display} (pid {game.factorio_pid}), Lua UDP port {args.port}")`,
     then `return game`.
   The rest of `launch` (display index, restarts) stays for the normal case.
7. `session`: `args.factorio_pid = game.factorio_pid or game.proc.pid` and `args.x_display = game.display`.
8. `grab_window`:
   - The tool list is `("xwininfo", "xprop", "import")`, plus `"xte"` when `args.nested`. The message
     is "--window-grab needs " + those names joined with ", " + "; missing: " + the missing ones.
   - Just before `time.sleep(1.5)`: if `args.nested`, `px, py = pointer_pixel(args.at, args.cursor or
     args.at, args.zoom)`. Run `["xte", f"mousemove {px + 1} {py}"]` and then `["xte", f"mousemove {px} {py}"]`
     (`env=x_env(args.x_display)`, capture_output, timeout 10; the first move makes sure the pointer
     moves). Set `pointer = [px, py]`. Otherwise set `pointer = None` and
     `log("no --nested: the pointer isn't moved, so the game may draw no cursor overlays")`.
   - `find_window(args.factorio_pid, args.x_display)`. Run `import` with `env=x_env(args.x_display)`.
   - The returned dict gets `"pointer": pointer`.
9. look.py `parse_args`: after `ap.parse_args()`, if `args.nested`:
   `ap.error("look.py shows the game on screen; --nested doesn't apply")`. Otherwise return the args as now.
10. capture.py docstring: after the "Factorio is started on X11 ..." sentence add: "With --nested it
    runs hidden in a headless gamescope instead (its own X display), and --window-grab points the
    game's pointer at --cursor."

Out of scope: running Factorio (a factorio-tester checks it live after the merge); harness.py and
cases.json; hiding the character; making --nested the default.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py tools/capture/look.py`.
- `cd tools/capture && python3 -I -c` with `import sys; sys.path.insert(0, "."); import capture as c` and:
  - `c.new_display({"X0", "X1", "X2"}, {"X0", "X1", "X2", "X3"}) == ":3"`
  - `c.new_display({"X0"}, {"X0"}) is None`
  - `c.new_display({"X0"}, {"X0", "X10", "X4"}) == ":4"`
  - `c.pointer_pixel("0,0", "0,0", 1) == (960, 540)`
  - `c.pointer_pixel("10,-5", "12.5,-4", 0.5) == (1000, 556)`
  - `c.x_env(None) is None and c.x_env(":3")["DISPLAY"] == ":3"`
- `tools/capture/capture.py --help` and `tools/capture/harness.py --help` list `--nested`.
- `tools/capture/look.py --nested` exits with "look.py shows the game on screen; --nested doesn't apply"
  (before starting Factorio).

## WG3 (tools): `--nested` reads gamescope's X display from its log

Why: in the first live `--nested` runs, an X socket and lock left by a killed Xwayland
(`/tmp/.X11-unix/X3`, `/tmp/.X3-lock`) made the next run fail with "gamescope made no X display".
gamescope then reuses `:3`, so the before/after socket comparison sees nothing new. gamescope's log
(which goes to `factorio.out`, rewritten on every start) states the display on a line like
`[gamescope] [Info]  wlserver: [xwayland/server.c:108] Starting Xwayland on :3` (with ANSI colour
codes earlier on the line).

Goal: `Factorio.start` takes the nested X display from that log line, and the socket comparison is
gone.

Files: `tools/capture/capture.py`.

Steps:
1. Delete `X11_SOCKETS`, `x_displays` and `new_display`. Add, beside `NESTED_SIZE`:
   `XWAYLAND_DISPLAY = re.compile(r"Starting Xwayland on (:\d+)")`, and before `class Factorio`:
   `def xwayland_display(log: str) -> str | None:` the group of the first `XWAYLAND_DISPLAY` match in
   `log`, or None.
2. `Factorio.start`: drop `before = x_displays()`. In the nested wait loop, replace
   `self.display = new_display(before, x_displays())` with `self.display = xwayland_display(self.text())`.
   Everything else in the loop (the `poll()` check, the timeout, `self.stop()` and the
   "gamescope made no X display" exit) stays.

Out of scope: everything else, including running gamescope.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py`; `grep -c "x_displays\|new_display\|X11_SOCKETS" tools/capture/capture.py` prints 0.
- `cd tools/capture && python3 -I -c` with `import sys; sys.path.insert(0, "."); import capture as c` and:
  - `c.xwayland_display("x\n[gamescope] [\x1b[0;34mInfo\x1b[0m]  \x1b[0;37mwlserver:\x1b[0m [xwayland/server.c:108] Starting Xwayland on :3\ny\n") == ":3"`
  - `c.xwayland_display("Starting Xwayland on :12\n") == ":12"`
  - `c.xwayland_display("no display here\n") is None`
  - `c.pointer_pixel("0,0", "0,0", 1) == (960, 540)` (unchanged)

## SA1: Supply areas translucent, blended in display values, under the entities

Evidence (game window grabs with a pole in the hand, captures/na, nb, nc, 2026-12-10). The game draws
each pole's supply area as its `radius_visualisation_picture` (an opaque 12x12 PNG, every pixel
(55, 85, 217)) at 27.5% opacity, blended in display values. A single area on ground (189,138,74) gives
(153,123,113); per channel the opacity is 0.269/0.283/0.273. Two overlapping areas give 0.463-0.49,
and two layers of 0.275 predict 0.474, so areas stack as ordinary over-blends. A display-value blend at
0.275 fits with a mean error of 1.6 levels; a linear-light blend at any single opacity is off by at least
13. There's no edge line. The areas are drawn under the entities: pole bodies inside an area are
untinted, while ground and shadows are tinted. No data value gives the opacity (prototype-lookup: no
tint, blend mode or flag on the picture, nothing in utility-constants), so it's a measured constant.
Ours: opaque flat (55,85,217) in the object pass, over the poles.

Goal: supply areas are drawn as their picture at `SUPPLY_AREA_ALPHA` (0.275), blended in display
values through the frame's non-sRGB view, after the ground sprites and the shadows and before the
placed ghosts and the objects.

Context: `client/crates/app/src/graphics.rs`: the pass constants ~180-198, `push_layer` ~485 (the
`flags` match on `key.0` ~504), `place_supply_area` ~1179, and its test
`a_supply_area_is_a_square_of_twice_the_supply_distance` ~2287. `client/crates/render/src/sprite_pass.rs`:
the flags ~24-35, the `SpritePass` fields ~103-106, `make_pipeline` calls ~237-259, the `draw_*` functions
~489-506. `client/crates/render/src/sprite.wgsl`: `masked_texel` ~99, `fs_sprite` ~137, `srgb_encode` ~181.
`client/crates/render/src/lib.rs`: the `pub use sprite_pass::{...}` list ~25, `Renderer::draw`'s doc
~443-450, `encode` ~661-711 (`raw`, `ghost_runs`, `shadow_run`, the "shadows" and "sprites" passes),
`run_of` ~823, and the tests module ~834.

Files: `client/crates/app/src/graphics.rs`, `client/crates/render/src/sprite_pass.rs`,
`client/crates/render/src/sprite.wgsl`, `client/crates/render/src/lib.rs`.

Steps:
1. sprite_pass.rs: a new flag after `SPRITE_GHOST_UNDER`:
   ```rust
   /// An overlay blended in display values, through the frame's non-sRGB view (pole supply areas):
   /// drawn after the shadows and before the placed ghosts.
   pub const SPRITE_AREA: u32 = 64;
   ```
   Export it from lib.rs's `pub use sprite_pass::{...}` list.
2. sprite.wgsl: a fragment entry after `fs_ghost`:
   ```wgsl
   // Overlays in display values (supply areas), drawn through the frame's non-sRGB view: the texel's
   // colour encoded back from the linear value the sampler gave, times the tint as written, premultiplied.
   @fragment
   fn fs_display(in: Out) -> @location(0) vec4<f32> {
       let texel = masked_texel(in);
       let a = texel.a * in.tint.a;
       return vec4<f32>(srgb_encode(texel.rgb) * in.tint.rgb * a, a);
   }
   ```
3. sprite_pass.rs `SpritePass`: a field `display_pipeline: wgpu::RenderPipeline`, built in `new` after
   `ghost_pipeline` as `make_pipeline("display overlays", "fs_display", format.remove_srgb_suffix(),
   wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)`, and added to the `Self { ... }` initialiser at the
   end of `new`. Add, after `draw_ghosts`:
   ```rust
   /// Draws the prepared display-value overlays in `range` (supply areas) through the frame's non-sRGB view.
   pub(crate) fn draw_display(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
       self.draw_with(&self.display_pipeline, pass, camera, range);
   }
   ```
4. lib.rs: a helper beside `shadow_run`:
   ```rust
   /// Where the supply areas ([`SPRITE_AREA`]) start and end in a frame's sprites (ground, shadows, areas,
   /// placed ghosts, ...), or None when there are none.
   fn area_run(sprites: &[SpriteInstance]) -> Option<(u32, u32)> {
       run_of(sprites, |s| s.flags & SPRITE_AREA != 0)
   }
   ```
   In `encode`, after `let first = ...`:
   - `let areas = area_run(&sprites[..first as usize]);`
   - the shadow run is taken before the areas: `let (ground, shadows) = shadow_run(&sprites[..areas.map_or(first, |a| a.0) as usize]);`
   - right after the `if shadows > ground { ... }` block, before the placed ghosts:
     ```rust
     // The supply areas over the ground and shadows, under everything else: blended in display values.
     if let Some((a0, a1)) = areas {
         let mut pass = begin(&mut encoder, "supply areas", &raw, false, 1);
         self.sprites.draw_display(&mut pass, &self.camera_bind_group, a0..a1);
     }
     ```
   - the "sprites" pass range becomes `shadows.max(areas.map_or(0, |a| a.1)).max(under.1)..over.0`.
   - `Renderer::draw`'s doc: the order is "the ground sprites, then the shadows, then the supply areas
     ([`SPRITE_AREA`]), then the placed ghosts, ...", and the areas are blended in display values.
   - Also update the comment above `let lights = ...` to name the supply areas.
5. graphics.rs pass constants: insert
   ```rust
   /// The sort key's pass for pole supply areas: after the shadows and before the placed ghosts, blended
   /// in display values (see `SPRITE_AREA`).
   const AREA_PASS: u8 = 2;
   ```
   and renumber `PLACED_GHOST_PASS` to 3, `OBJECT_PASS` to 4, `GHOST_PASS` to 5 and `LIGHT_PASS` to 6
   (fix the numbers in their doc comments: the shadow pass's comment says ground is 0). `push_layer`'s
   `flags` match gets `AREA_PASS => SPRITE_AREA,` (import `SPRITE_AREA` from `unleashed_render` where the
   other flags come from).
6. graphics.rs: a constant beside `place_supply_area`:
   ```rust
   /// How opaque a supply area is: measured in the game's window (2026-12-10, a display-value blend of the
   /// radius picture over the ground fits all three channels at 0.27-0.28). The data has no value for it.
   const SUPPLY_AREA_ALPHA: f32 = 0.275;
   ```
   `place_supply_area`: key `(AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, sub)`, and tint
   `[layer.tint[0], layer.tint[1], layer.tint[2], layer.tint[3] * SUPPLY_AREA_ALPHA]`. Update its doc
   comment (sort key, alpha, display values).
7. Tests:
   - graphics.rs `a_supply_area_is_a_square_of_twice_the_supply_distance`: the key is
     `(AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, 3)`, `sprite.flags & SPRITE_AREA != 0`, and
     `sprite.tint == [1.0, 1.0, 1.0, 0.275]`.
   - graphics.rs `passes_sort_ground_shadows_placed_ghosts_objects_previews_then_lights` (~2129): add
     `AREA_PASS` between `SHADOW_PASS` and `PLACED_GHOST_PASS` in its constant checks, key list and
     expected passes.
   - lib.rs tests: `area_run` over sprites with flags `[0, SPRITE_SHADOW, SPRITE_AREA, SPRITE_AREA, 0]`
     is `Some((2, 4))`; over `[0, SPRITE_SHADOW, 0]` it is None. Use the module's existing `sprite(flags)`
     helper.

Out of scope: the held pole's own area (the game draws it teal; it stays as now apart from the new
alpha); night lighting of the areas; the held preview; captures and cases.

Acceptance: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and
`cargo fmt --check`, all clean (with `CARGO_TARGET_DIR` set to the worktree's own target dir).

## WG4 (tools): Window grabs place the pointer from the player's real position

Evidence: in grab r2n (`--at -1.5,-26.5`, entities scene) the game window's world centre was 14.5 px
(0.45 tile) above where `pointer_pixel` assumes, while in na (`--at 0,-12`, open ground) it was within
1 px. In both runs the character is drawn at the same pixel (about 960,521), so the window centres on
the character, and the character evidently didn't end up exactly at `--at`. So the pointer hit the tile
below the intended one (a held belt showed green on a south belt instead of the north belt it was
meant for). The fix: the capture mod reports where the player actually stands after the teleport,
and the grab places the pointer from that.

Goal: `goto_done` carries the player's position after the teleport, and `grab_window` computes the
pointer from it (logging when it differs from `--at`).

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`.

Steps:
1. control.lua `goto_view` (~1003): return
   `{ t = "goto_done", id = msg.id, x = player.position.x, y = player.position.y }`. In the protocol
   comment (~29-31), the reply becomes `{"t":"goto_done", "id":N, "x":X, "y":Y}` (where the player
   stands after the teleport).
2. capture.py, before `grab_window`:
   ```python
   def view_centre(reply: dict, at: str) -> str:
       """Where the game window is centred: the player's position from a goto reply ("X,Y"), else `at`."""
       if "x" in reply and "y" in reply:
           return f"{reply['x']},{reply['y']}"
       return at
   ```
3. `grab_window`: after the goto reply's error check, `centre = view_centre(reply, args.at)`. If either
   coordinate of `centre` differs from `args.at`'s by more than 0.01 tile:
   `log(f"the player stands at {centre}, not {args.at}: the window is centred there")`.
   The pointer becomes `pointer_pixel(centre, args.cursor or args.at, args.zoom)`. The returned dict gets
   `"view_centre": [float(v) for v in centre.split(",")]`.

Out of scope: look.py (it ignores the new reply fields); moving the player anywhere else.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py`; `luac -p tools/capture/unleashed-capture/control.lua`.
- `cd tools/capture && python3 -I -c` with `import sys; sys.path.insert(0, "."); import capture as c` and:
  - `c.view_centre({"t": "goto_done", "x": -1.5, "y": -26.05}, "-1.5,-26.5") == "-1.5,-26.05"`
  - `c.view_centre({"t": "goto_done"}, "1,2") == "1,2"`
  - `c.pointer_pixel(c.view_centre({"x": -1.5, "y": -26.05}, "-1.5,-26.5"), "-1.5,-31.5", 1) == (960, 366)`

## WG5 (tools): Window grabs find the cursor tile on screen before moving the pointer

Evidence: after WG4 the player did stand exactly at `--at` (no "stands at" line), yet in grab r3a the
game's cursor still landed about a tile south of `--cursor`. In na (`--at 0,-12`) the computed pixel was
right; in r2n/r3 (`--at -1.5,-26.5`) the world sat about 14.5 px off. The cause is unknown, so instead of
computing the pixel, the grab finds it: the capture mod draws a magenta square on the cursor tile, a
first grab finds it, and the pointer goes to its centre.

Goal: with `--nested --window-grab`, the pointer is moved to the centre of a magenta mark drawn on the
`--cursor` tile, found in a calibration grab (`calibrate.png`). The computed pixel is the fallback.

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`.

Steps:
1. control.lua, after `view_gui`, and registered in `HANDLERS` as `mark = mark`. Add a protocol line in
   the header comment: `{"t":"mark","x":X,"y":Y}` draws a magenta square over the tile centred on X,Y, on
   top of everything; `{"t":"mark"}` removes it; the reply is `{"t":"mark_done"}`.
   ```lua
   -- The magenta square a window grab looks for (see "mark" above).
   local mark_object = nil
   local function mark(msg)
     if mark_object and mark_object.valid then
       mark_object.destroy()
     end
     mark_object = nil
     if msg.x == nil then
       return { t = "mark_done", id = msg.id }
     end
     local player = game.get_player(1)
     if not player then
       return { t = "shot_error", id = msg.id, error = "no player" }
     end
     local x, y = tonumber(msg.x) or 0, tonumber(msg.y) or 0
     mark_object = rendering.draw_rectangle {
       color = { 1, 0, 1, 1 },
       filled = true,
       left_top = { x - 0.5, y - 0.5 },
       right_bottom = { x + 0.5, y + 0.5 },
       surface = player.surface,
       render_layer = "cursor",
     }
     return { t = "mark_done", id = msg.id }
   end
   ```
2. capture.py, after `png_size`:
   ```python
   def find_mark(path: Path) -> tuple[int, int] | None:
       """The centre pixel of the magenta mark in a grab (r >= 230, g <= 40, b >= 230), or None when fewer
       than 50 pixels match."""
       import numpy as np  # only window grabs need these
       from PIL import Image

       rgb = np.asarray(Image.open(path).convert("RGB")).astype(int)
       ys, xs = np.nonzero((rgb[..., 0] >= 230) & (rgb[..., 1] <= 40) & (rgb[..., 2] >= 230))
       if len(xs) < 50:
           return None
       return round(float(xs.mean())), round(float(ys.mean()))
   ```
   and a helper used for both grabs:
   ```python
   def grab_into(wid: str, display: str | None, target: Path):
       """`import -window` of window `wid` into `target` (exits on failure)."""
       if target.exists():
           target.unlink()
       r = subprocess.run(["import", "-window", wid, str(target)], capture_output=True, text=True, timeout=30,
                          env=x_env(display))
       if r.returncode != 0 or not target.exists():
           sys.exit("import failed: " + r.stderr[-2000:])
   ```
3. `grab_window`: move `wid = find_window(args.factorio_pid, args.x_display)` to just after the GUI is
   hidden (before `if args.hand:`), and replace the final grab's own unlink/import/exit code with
   `grab_into(wid, args.x_display, target)`. In the `if args.nested:` branch, before the `xte` moves:
   - `cursor = args.cursor or args.at`; `mx, my = (float(v) for v in cursor.split(","))`.
   - `reply = request(args, {"t": "mark", "x": mx, "y": my}, ("mark_done", "shot_error"))`; on
     `shot_error`: `sys.exit(f"marking the cursor tile failed: {reply.get('error')}")`.
   - `time.sleep(1.0)`; `grab_into(wid, args.x_display, out / "calibrate.png")`.
   - `request(args, {"t": "mark"}, ("mark_done", "shot_error"))` (reply not checked).
   - `computed = pointer_pixel(centre, cursor, args.zoom)`; `found = find_mark(out / "calibrate.png")`.
     If `found` is None: `log("no mark found in calibrate.png; the pointer goes to the computed pixel")`
     and `px, py = computed`. Otherwise `px, py = found` and
     `log(f"pointer at the mark {px},{py} (computed {computed[0]},{computed[1]})")`.
   - The `xte` moves and `pointer = [px, py]` follow as now. The `hold` request stays before this branch,
     so the hand is already held during the calibration grab (the mark is drawn over everything).
   - The returned dict also gets `"pointer_computed": list(computed)` when nested, else None.

Out of scope: why the view is offset; look.py; harness.py.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py`; `luac -p tools/capture/unleashed-capture/control.lua`.
- `cd tools/capture && python3 -I -c` with this (all asserts pass):
  ```python
  import sys, tempfile, pathlib; sys.path.insert(0, "."); import capture as c
  from PIL import Image
  d = pathlib.Path(tempfile.mkdtemp())
  im = Image.new("RGB", (100, 80), (120, 90, 60)); im.save(d / "plain.png")
  assert c.find_mark(d / "plain.png") is None
  for x in range(40, 51):
      for y in range(20, 31):
          im.putpixel((x, y), (255, 0, 255))
  im.save(d / "mark.png")
  assert c.find_mark(d / "mark.png") == (45, 25)
  ```

## PS4 (tools): A `preview` capture scene for held-item previews over belts

Why: measuring the game's held-item preview needs belts laid for specific cases, and no scene has
them: two north belts side by side (a splitter held over both), lone north belts (the same belt held
in the same orientation, an underground held over a belt), an east belt (an inserter held over a belt),
and ghost belts for the same cases. Held items face north.

Goal: `capture.py --scene preview` paints this scene, on grass, centred on X,Y = (cx, cy) (whole tiles):

| What | Position(s) | Direction |
|---|---|---|
| real transport-belt, lone | (cx+0.5, cy+0.5) | north |
| two real transport-belts side by side | (cx+4.5, cy+0.5), (cx+5.5, cy+0.5) | north |
| real transport-belt, lone | (cx+8.5, cy+0.5) | north |
| real transport-belt, lone | (cx+11.5, cy+0.5) | east |
| ghost transport-belt, lone | (cx+0.5, cy+3.5) | north |
| two ghost transport-belts side by side | (cx+4.5, cy+3.5), (cx+5.5, cy+3.5) | north |

Files: `tools/capture/unleashed-capture/control.lua`, `tools/capture/capture.py`.

Steps:
1. control.lua: a `preview_scene(msg, surface)` after `pipe_ends_scene`, written like it:
   - `cx, cy` as there; `area = { { cx - 2, cy - 4 }, { cx + 14, cy + 6 } }`. Destroy the non-character
     entities in it, destroy the decoratives, and set every tile in x `cx - 2 .. cx + 14`, y `cy - 4 .. cy + 6`
     to `grass-1` (same `set_tiles` call).
   - Create the entities in the table above with `force = "player"`: real ones as
     `{ name = "transport-belt", position = {x, y}, direction = D, force = "player" }`, ghosts as
     `{ name = "entity-ghost", inner_name = "transport-belt", position = {x, y}, direction = D, force = "player" }`.
     Count `placed`, and add "transport-belt" to `failed` for each nil result.
   - Return `{ t = "scene_done", id = msg.id, placed = placed, failed = failed }`.
   - A comment above it: what each spot is for (the four cases above, and the ghost row).
   - In `scene`'s dispatcher, beside `pipe-ends`: `if msg.name == "preview" then return preview_scene(msg, surface) end`.
   - The header comment's scene list gets: `-- "preview" belts for held-item previews: a lone north belt, two north belts side by side, another lone north belt, an east belt, and north ghost belts (lone and a pair).`
2. capture.py: add `"preview"` to the `--scene` choices list (after `"pipe-ends"`).

Out of scope: cases.json and harness (no baseline for this scene); running Factorio.

Acceptance: `luac -p tools/capture/unleashed-capture/control.lua`; `python3 -m py_compile tools/capture/capture.py`;
`tools/capture/capture.py --help` lists `preview` among the scenes.

## Held-item preview fixes (PV1, PV2 in parallel; PV3 after both merge)

Measured in the game window (captures `p-*`, crops `~/.cache/factorio-unleashed/grab/r4/`, `preview` scene):
- A held splitter over two north belts is green (it replaces them); ours is red.
- A held belt over the same belt facing the same way is red, with NO collision mark; ours draws the mark.
- A held belt over a ghost belt, or a splitter over two ghost belts, is drawn opaque over the ghosts (they are
  hidden), with the `not_allowed` cursor box (orange-red corners) round each ghost. Ours draws the preview's belt
  parts under the placed ghosts (they keep the ground pass 0), and no box.
- The held pole's own supply area is the radius picture times the preview tint (buildable green) at about 0.8
  alpha (fit from two grounds: (55,94,84) on (181,138,74); (48,90,91) over a placed pole's area).

## PV1 (client): Fast-replace by footprint; an identical entity blocks unmarked; the ghosts under a build

Goal: in `client/crates/app/src/placement.rs` only:
1. An entity of the same fast-replace group whose collision box lies inside ours is replaced (a splitter over
   two belts), not only one with the same footprint at the same spot.
2. The same entity facing the same way at the spot still blocks (`check` gives `Blocked`), but adds no tiles
   to `blocked_tiles` (the game shows red with no mark).
3. A new `pub fn ghosts_under` lists the ghosts a build would remove.

Steps:
1. Replace `replaces` with:
   ```rust
   /// Whether `proto` (its box `ours`) fast-replaces `other` (its box `theirs`): the same fast-replace group,
   /// and `theirs` lies inside `ours` (1/256 tile slack), as a splitter covers the belts it replaces.
   fn replaces(proto: &BuildProto, ours: &Rect, other: &BuildProto, theirs: &Rect) -> bool {
       const SLACK: f64 = 1.0 / 256.0;
       proto.fast_replace.is_some()
           && proto.fast_replace == other.fast_replace
           && theirs.min[0] >= ours.min[0] - SLACK
           && theirs.min[1] >= ours.min[1] - SLACK
           && theirs.max[0] <= ours.max[0] + SLACK
           && theirs.max[1] <= ours.max[1] + SLACK
   }
   ```
2. `entity_obstacles` and `obstacles` return `Vec<(Rect, bool)>`: the box, and whether it is marked. In
   `entity_obstacles`, after the `!b.overlaps(ours)` skip, replace the `at_spot` block with:
   ```rust
   let at_spot = e.x == exact[0] && e.y == exact[1];
   // The same entity facing another way at the spot would turn it, so it is replaced; anything of our
   // fast-replace group inside our box is replaced. The same entity facing the same way changes nothing:
   // it blocks, unmarked, as the game shows it red with no collision mark.
   if same && at_spot && e.dir != dir {
       continue;
   }
   if !same && replaces(proto, ours, theirs, &b) {
       continue;
   }
   out.push((b, !(same && at_spot && e.dir == dir)));
   ```
   The `pos`/`dir` parameters stay. In `obstacles`, the character's box is pushed as `(b, true)`. Update the doc
   comments of `entity_obstacles`/`obstacles` (the "exactly at our spot ... fast-replaced" sentence) to say this.
3. `check`: `obstacles(...).is_empty()` is unchanged in meaning (it still counts unmarked ones).
   `blocked_tiles`: `for (b, marked) in obstacles(...) { if !marked { continue; } tiles.extend(...) }`. Its doc
   comment adds: "An identical entity at the spot blocks but marks no tile."
4. Add after `blocked_tiles`:
   ```rust
   /// The ghosts a build of `proto` (named `name`) at `pos` facing `dir` would remove: those whose box (their
   /// inner entity's, turned and placed) overlaps ours and whose masks collide with ours (`masks_collide`),
   /// from the chunks round our box. Ghosts the data doesn't know are skipped.
   pub fn ghosts_under<'w>(
       world: &'w World,
       db: &BuildDb,
       name: &str,
       proto: &BuildProto,
       pos: [f64; 2],
       dir: u8,
   ) -> Vec<&'w Entity>
   ```
   Body: the chunk loop of `entity_obstacles` (same `lo`/`hi`), taking only entities with
   `let Some(inner) = e.ghost`; `eproto = world.entity_protos.get(&inner)`; `theirs = db.entities.get(&eproto.name)`;
   `same = eproto.name == name`; skip unless `masks_collide(proto, theirs, same)`; push `e` when
   `placed_box(theirs.collision_box, e.dir, [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE]).overlaps(&ours)`
   with `ours = placed_box(proto.collision_box, dir, pos)`. `Entity` is the type of `chunk.entities`' items
   (import it if it isn't already).
5. Tests (in the existing `tests` module):
   - In `an_identical_belt_at_the_spot_blocks_it_but_one_facing_another_way_does_not`: change the comment to
     "...the spot is blocked, but not marked (the game shows it red with no mark)" and the assertion to
     `assert!(blocked_tiles(&w, &db, "belt", belt, [5.5, 5.5], 4, None).is_empty());`.
   - New `a_wide_entity_replaces_the_belts_of_its_group_inside_it`: `edge_fixtures`; set
     `db.entities.get_mut("wide").unwrap().fast_replace = Some("belt".into())`; place belts (id 21) at
     (14.5, 15.5) and (15.5, 15.5) facing 0; `at(&w, &db, "wide", [15.0, 15.5])` is `Buildable`. Then
     a fresh world/db the same way with a belt at (14.5, 15.5) and a chest (id 20) at (15.5, 15.5): `Blocked`.
     Then a fresh pair (with the same `fast_replace = Some("belt")` on "wide") with a "wide" (id 32) placed at (15.0, 15.5) facing 0: `at(&w, &db, "belt", [14.5, 15.5])`
     is `Blocked` (the wide is not inside the belt).
   - New `ghosts_under_lists_the_ghosts_our_box_overlaps`: a ghost chest (entity id 27, `ghost = Some(20)`) at
     (5.5, 5.5) and another at (8.5, 5.5); a real chest (id 20) at (6.5, 5.5).
     `ghosts_under(&w, &db, "chest", &db.entities["chest"], [5.5, 5.5], 0)` has length 1 with `x == 5 * 256 + 128`;
     at [7.5, 5.5] it is empty.

Out of scope: game.rs, graphics.rs, drawing.

Acceptance (in `client/`): `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo test -p unleashed placement`
(all pass, including the existing `fast_replace_needs_the_same_turned_footprint` and `belts_replace_belts_at_the_same_spot`).

## PV2 (client): Previews' ground pieces over the placed ghosts; the not_allowed box; a held pole's area tint

Goal: in `client/crates/app/src/graphics.rs` and `client/crates/assets/src/lib.rs` (plus one call in game.rs):
1. A build preview's ground-pass sprites (its belt pieces, a splitter's or underground's belt, caps) move to the
   object pass, so they draw over the placed ghosts and the real belts, under the rest of the preview.
2. A `BoxKind::NotAllowed` cursor box (`cursor_box.not_allowed`, orange-red).
3. `place_supply_area` takes the held preview's tint for the held pole's own area.

Steps:
1. `tint_placed`: in the loop, inside the existing `if let Some(layer) = layer { ... }`, after `key.1 = layer;` add:
   ```rust
   // A preview's ground pieces (belts) go to the object pass, first on its layer: over the placed
   // ghosts and the real belts, under the rest of the preview (and over its collision marks).
   if key.0 == 0 {
       key.0 = OBJECT_PASS;
       key.2 = i64::MIN + 2;
   }
   ```
   Extend `tint_placed`'s doc comment with that sentence. (`ghost_placed` then overrides the pass for ghost
   previews and placed ghosts, as now.)
2. `place_under_cap`: change `tint_placed(out, first, tint, None);` to
   `tint_placed(out, first, tint, preview.then_some(RenderLayer::AirObject));`.
3. `BoxKind`: add `NotAllowed` (doc: "the orange-red one round the ghosts a build would remove"); update the enum's
   doc comment. In `place_cursor_box_kind`'s match: `BoxKind::NotAllowed => db.cursor_not_allowed.as_ref(),`.
   assets/src/lib.rs: field `pub cursor_not_allowed: Option<cursor::CursorBox>,` after `cursor_pair`, doc
   "The orange-red cursor box, round the ghosts a held build would remove."; in `from_dump` after the
   `cursor_pair` line: `db.cursor_not_allowed = cursor::CursorBox::from_dump_kind(dump, "not_allowed");`.
4. Supply areas: add `/// A held pole's own supply area's alpha: measured in the game window (fit from two grounds).`
   `const HELD_AREA_ALPHA: f32 = 0.8;` after `SUPPLY_AREA_ALPHA`. `place_supply_area` gets a parameter
   `held: Option<[f32; 4]>` after `supply`. Tint:
   ```rust
   let tint = match held {
       // The held pole's own area: in the preview's tint, stronger.
       Some(t) => [layer.tint[0] * t[0], layer.tint[1] * t[1], layer.tint[2] * t[2], layer.tint[3] * HELD_AREA_ALPHA],
       None => [layer.tint[0], layer.tint[1], layer.tint[2], layer.tint[3] * SUPPLY_AREA_ALPHA],
   };
   ```
   Update its doc comment. game.rs:1783's call passes `None` after `*supply` (PV3 changes it).
5. Tests in graphics.rs:
   - `tint_placed_drops_shadows_lights_and_glow_and_tints_the_rest`: the keys asserted for the kept sprites
     after `tint_placed(..., Some(RenderLayer::AirObject))` become `(OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, <x>, 0)`
     (they were pass 0); the sprite before `start` keeps its key. Say why in a comment.
   - Add to the same test or a new one: a sprite with key `(OBJECT_PASS, RenderLayer::Object, 7, 3, 1)` through
     `tint_placed(..., Some(RenderLayer::AirObject))` gets `(OBJECT_PASS, RenderLayer::AirObject, 7, 3, 1)`, and a
     pass-0 sprite through `tint_placed(..., None)` keeps pass 0 and its y.
   - The supply area test: existing call gets `None`; add `let mut held = Vec::new();` and `g.place_supply_area("pole", [4.5, 4.5], 2.5, Some([0.4, 1.0, 0.4, 1.0]), 4, &mut held)`
     → one sprite with tint `[0.4, 1.0, 0.4, 0.8]`.

Out of scope: placement.rs, the rest of game.rs, the renderer, the shaders.

Acceptance (in `client/`): `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo test` (all pass).

## PV3 (client): Boxes round the ghosts under a build; the held pole's area in the preview's tint

Starts from phase3 with PV1 and PV2 merged.

Goal: in `client/crates/app/src/game.rs` (and `highlight.rs`'s `selection` made `pub(crate)`):
1. While a real-build preview (not a ghost or out-of-reach look) is shown, each ghost it would remove
   (`placement::ghosts_under`) gets a `BoxKind::NotAllowed` cursor box round its selection box.
2. The held pole's own supply area is drawn with `held = Some(look.tint)`.

Steps:
1. highlight.rs: `fn selection` → `pub(crate) fn selection` (no other change).
2. game.rs, supply areas: the `areas` vec (~line 1118) becomes `Vec<(&str, [f64; 2], f64, bool)>`, the bool
   true only for the preview's own area (the push inside `if let Some(p) = hand ...`); the other push gets
   `false`. In `scene` before the graphics loop draws them (~1781), work out
   `let held_tint = match (&self.preview, tints) { (Some(p), Some(t)) => Some(preview_look(p.verdict, p.ghost, &t).tint), _ => None };`
   (`PreviewTints` is `Copy`) and pass `if *held { held_tint } else { None }` to `place_supply_area`. Update the
   comment there.
3. game.rs, boxes: before `if let Some(g) = self.graphics.as_mut()` (~1777), where `self.world` and the build
   database can be borrowed, work out the boxes:
   ```rust
   // The ghosts a real build at the preview's spot would remove: each gets the not-allowed box, as the game shows.
   let ghost_boxes: Vec<[f64; 4]> = match (&self.preview, building_of(self.graphics.as_ref())) {
       (Some(p), Some(db)) if !p.ghost && p.verdict != Verdict::TooFar => db
           .entities
           .get(&p.entity)
           .map(|proto| {
               placement::ghosts_under(&self.world, db, &p.entity, proto, p.pos, p.dir)
                   .into_iter()
                   .filter_map(|e| {
                       let inner = self.world.entity_protos.get(&e.ghost?)?;
                       Some(highlight::selection(e, inner))
                   })
                   .collect()
           })
           .unwrap_or_default(),
       _ => Vec::new(),
   };
   ```
   Adjust the paths and imports (`placement`, `Verdict`, `building_of`) to what game.rs already uses; if
   `building_of` returns something other than `&BuildDb`, take the `BuildDb` from it as line 1285 does.
4. Inside the preview block, after the inserter marks: 
   `for (i, b) in ghost_boxes.iter().enumerate() { g.place_cursor_box_kind(BoxKind::NotAllowed, *b, 40 + 4 * i as u16, &mut self.sorted); }`
   with the comment "Round each ghost the build would remove, the game's not-allowed box."
5. Tests: none (game.rs has no helper building a `Game` with a preview; the capture checks it).

Out of scope: placement.rs, graphics.rs logic.

Acceptance (in `client/`): `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo test` (all pass).

## WG6 (tools): Move the game's player to --at before our client runs

Why: our offscreen client draws the character, and measures build reach, from the bridge's `me` position.
capture.py only teleports the game's player (the mod's `goto`) inside `grab_window`, after `run_client`, so
ours always sees the save's spawn (about 0,0). With a hand held more than 10 tiles from it, our preview shows
"too far", unlike the game. (Seen in `pv-pole-*`: the held pole pale, its area light blue.)

Goal: with `--window-grab` or `--hand`, the game's player stands at `--at` before our client starts.

File: `tools/capture/capture.py` only.

Steps:
1. A function after `view_centre`:
   ```python
   def move_player(args) -> dict:
       """Teleports the game's player to --at (the mod's goto), so our client's character and build reach are
       where the game's are; exits on an error. The reply (goto_done, with the player's x, y)."""
       x, y = (float(v) for v in args.at.split(","))
       reply = request(args, {"t": "goto", "x": x, "y": y, "zoom": args.zoom}, ("goto_done", "shot_error"))
       if reply["t"] == "shot_error":
           sys.exit(f"the view failed: {reply.get('error')}")
       return reply
   ```
2. `grab_window`: replace its `x, y = ...` line, the `reply = request(... goto ...)` line and the
   `shot_error` check with `reply = move_player(args)` (the rest unchanged).
3. `main`: just before `if not args.game_only:` (the `run_client` call), add:
   ```python
   # Our client's character (and so its build reach) is where the bridge says the player is.
   if args.window_grab or args.hand:
       move_player(args)
       time.sleep(0.5)  # the bridge sends the player's position every 2 ticks
       log(f"the game's player moved to {args.at}")
   ```

Out of scope: control.lua, the client, harness.py.

Acceptance: `python3 -m py_compile tools/capture/capture.py`; `grep -n "move_player" tools/capture/capture.py`
shows the definition and two calls; `"t": "goto"` appears once in capture.py.

## WG7 (tools): Stop the nested Factorio on its own first, so it doesn't crash on the way out

Why: every `--nested` run leaves a Factorio core dump (19 on 2026-12-10, `coredumpctl list`), and the user gets
a crash notification for each. `Factorio.stop` sends SIGINT to the whole process group. Xwayland dies under
Factorio (stack: `X11_PollEvent` → `_XIOError` → `exit`), and Factorio gets a second termination signal (stack:
`MainLoop::handleSecondTerminationSignal` → `log` → SIGSEGV in `fwrite`). One SIGINT to Factorio alone, while
its X display is still up, lets it exit cleanly; then gamescope can go.

File: `tools/capture/capture.py` only (and one line of `.claude/agents/factorio-tester.md`).

Steps:
1. A helper above `class Factorio`:
   ```python
   def gone(pid: int, wait: float) -> bool:
       """Whether process pid has exited (or is a zombie) within wait seconds."""
       deadline = time.time() + wait
       while True:
           try:
               os.kill(pid, 0)
               state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
           except (ProcessLookupError, FileNotFoundError):
               return True
           if state == "Z":
               return True
           if time.time() >= deadline:
               return False
           time.sleep(0.2)
   ```
2. `Factorio.stop`, the `--nested` branch: before the existing `if self.proc.poll() is None:` block, add:
   ```python
   # Factorio first, alone, while its X display is still up: a signal to the whole group takes Xwayland
   # away under it and signals it twice, and it crashes on the way out (a core dump each time).
   if self.factorio_pid and self.proc.poll() is None:
       with contextlib.suppress(ProcessLookupError):
           os.kill(self.factorio_pid, signal.SIGINT)
       if not gone(self.factorio_pid, 15):
           with contextlib.suppress(ProcessLookupError):
               os.kill(self.factorio_pid, signal.SIGKILL)
   ```
   In the existing block that follows, change `os.killpg(self.proc.pid, signal.SIGINT)` to
   `os.killpg(self.proc.pid, signal.SIGTERM)` (gamescope and Xwayland, with Factorio gone). The rest is
   unchanged.
3. The log line `Factorio is up hidden in gamescope ...`: change `stop it with kill -INT -- -{game.proc.pid}` to
   `stop it with kill -INT {game.factorio_pid}, then kill -TERM -- -{game.proc.pid}`.
4. `.claude/agents/factorio-tester.md` line 63: change "stop it with `kill -INT -- -<group>`" to
   "stop it with `kill -INT <factorio pid>` first, then `kill -TERM -- -<group>` (signalling the whole group
   at once crashes Factorio)".

Out of scope: the non-nested branch, look.py, control.lua.

Acceptance: `python3 -m py_compile tools/capture/capture.py`; `python3 -I -c` importing capture (with
`sys.path.insert(0, "tools/capture")`) and asserting `capture.gone(os.getpid(), 0) is False` and, for a
`subprocess.Popen(["true"])` after `.wait()`, `capture.gone(p.pid, 0) is True`.
