# Undo and redo

Three briefs, in this order: UR1 (bridge, branch `auto/undo` in `/home/jim/repos/Unleashed-Bridge-un`, from `auto/fast-transfer`), UR2 (client: keys, order, commands) and UR3 (client: deconstruction marks; capture tools and cases), both on `auto/undo` in the client worktree `un`, from `auto/held-drop`. UR2 and UR3 need only the messages as written here, so they can be built beside UR1.

## What the game does

Measured 2026-12-24 in the hidden game (2.1), building, mining and pressing Ctrl+Z / Ctrl+Y while logging `player.undo_redo_stack` and the entities:

- One press of the build key dragged over 5 tiles is one undo item with 5 actions. Separate clicks are separate items.
- Undo of a build marks what was built for deconstruction. Nothing vanishes, nothing goes back to the hand. Redo takes the marks off.
- Undo of a mined entity puts an entity ghost there. Redo removes the ghost. Two entities mined by `player.mine_entity` were two items.
- Building an iron chest over a wooden one is one item with two actions (removed, built). Undo marks the iron chest and puts a ghost of the wooden chest on the same spot; redo takes both away.
- The mark is `utility-sprites.default.deconstruction_mark` (64 px, drawn 1 tile wide), centred on the entity's position, the same size on every building (chest to refinery), over the buildings.

**Assumed, not measured:** each entity of a held mining drag is its own item; undoing a ghost the player placed removes the ghost, and redo puts it back.

## Design

The bridge records building and mining in its history, since only it knows what was really built or mined; the client keeps the order of the ids. The bridge's docs had the client record its own building and mining, and other clients may do that. So the bridge records only commands with the new field `a`, and everything else stays as it is.

## UR1: bridge

**Files:** `mod/scripts/history.lua`, `building.lua`, `puppet.lua`, `session.lua`, `docs/PROTOCOL.md`, `tools/protocol.py` (its check of `hist` gets the new `what`s `build` and `mining`; the commands' fields where it knows them), `tools/mock_server/mock_server.py`, `tests/fake_factorio.lua`, `tests/world/03_research_circuits_map.py`.

1. **Field `a`** on `build` and `mine`: a whole number from 1, the client's number for the key press the command belongs to.
2. **Entry** `{ what = "build" | "mining", force, a, list = { action, ... } }`. An action is `{ kind = "built" | "removed", name, quality, position, direction, surface (index), ghost (true for a ghost), utype (`belt_to_ground_type` of an underground belt or its ghost), mirror (when mirrored), data (removed only: history.snapshot(e), "" when there is none) }`. Actions stand in the order they happened. Actions hold names and positions, not entities, as robots may replace the entity in the meantime.
3. **Grouping.** `history.build_actions(c, a, actions)`: nothing for an empty list. When the newest entry (id `next - 1`) is a `build` with the same `a`, the actions are added to it and nothing is sent; else `M.record` makes a new entry and sends its `hist`. At most 2000 actions an entry: past that a new entry starts. A `hello` from a new client (the branch of `handlers.hello` that sets `s.client`) sets `a` of the newest entry to nil,
   so that a restarted client's numbers don't join it. Mining makes one entry for each entity, whatever `a` is.
4. **What a build did.** `building.M.build` becomes a wrapper round the present function (now local, `build_now(cmd, spot)`):
   - without `cmd.a` it just calls it;
   - with it, `spot` is a table that `build_now` fills in right after `position`, `w`, `h` and `direction` are final (after the rolling stock's `on_rail`) and before the `cmd.ghost == 1 and cmd.tb == 1` block: `spot.proto`, `spot.position`, and `spot.before`: for each entity of the character's force that overlaps the w by h box round `position` (shrunk by 0.05 on each side; only those some item places, `items_to_place_this`, so no item-request proxies; no characters, item entities, `entity-ghost`s or `tile-ghost`s): `{ e, action }`,
     `action` being its ready-made "removed" action with its snapshot; and `spot.had`: whether an entity named `proto.name`, or a ghost of it, of the force already stood at `position`, each separately (`had.real`, `had.ghost`);
   - while `build_now` runs, `puppet.M.mine_for_build` adds a "removed" action for each entity it really took, and `remove_old_exit` one in its ghost branch only (its other branch goes through `mine_for_build`) The action is read before and kept when the entity is gone. They reach the list through `history.taking` (a module-local table that is nil outside a recorded build; `history.took(e)` before, `history.took_done()` after, or a like pair; `puppet` may not require `history`, which requires it, so it gets the functions set on it from `history.lua`);
   - afterwards the actions are: those of `taking`, then each of `spot.before` whose entity isn't valid any more and isn't among them already (by name and position), then one "built" when now a real entity (`had.real` false, or one of the "removed" stood exactly there with that name) or a ghost (`had.ghost` false) of `proto.name` stands at `position`. A real build that filled a ghost is "built". Turning the same entity makes no action.
   - Vehicles and rolling stock (`car`, `tank`-like types, `ROLLING_STOCK`, `spider-vehicle`) are not recorded.
   - An error in the recording must not lose the build: `pcall` it and log, as `say_mined` is handled.
5. **What was mined.** In `finish_mining` (hand mining only, not `mine_for_build`), with the `a` of the present mining: before the mining, the "removed" action of an entity (or ghost: `ghost = true`) that some item places (`e.prototype.items_to_place_this`, for a ghost the prototype it stands for), of the character's force, not a vehicle; after it succeeded, an entry of one action. Trees, rocks, ore, items on the ground and tile ghosts are not recorded. `s.mine_a = cmd.a` at the top of every
   `mine` command, nil included (a ghost or an item is finished inside the command, without `start_mining`), and nil at `mine_stop`.
6. **Reversing** (`reverse(entry, back)`, a branch for both `what`s before the marks branch). For undo the actions go last to first and each is turned round; for redo first to last as they stand:
   - *take away* (undo of built, redo of removed): a ghost of the action's name and quality at the spot is destroyed (`raise_destroy`); else a real entity of that name and quality there gets `order_deconstruction(force)`;
   - *put back* (undo of removed, redo of built): a real entity of the name and quality at the spot that is marked gets `cancel_deconstruction(force)`; a real one that isn't marked, or a ghost of it, needs nothing; else a ghost is put there. With `data` not "", first the one-entity blueprint: `build_blueprint { position = action.position, direction = north, build_mode = forced, raise_built = true }`.
     When there is then no ghost of that name at the spot, or `data` is "", `surface.create_entity { name = "entity-ghost", inner_name, position, direction, quality, force, type = utype, mirror, raise_built = true }`.
   Name and quality both count, so that a chest replaced by one of a better quality is undone too.
   Measured in the game (2.1.25) with a marked iron chest, assembling machine 2, steel furnace, fast belt and fast splitter: both ways put the ghost of the older building exactly on the position (even sizes too), keep its direction, and leave the mark as it is; the blueprint keeps the recipe, `create_entity` doesn't. So nothing has to be restored afterwards.
7. **Docs:** `a` in the `build` and `mine` rows; `hist`'s new `what`s; the undo section says that commands with `a` are recorded by the bridge, and that a client which doesn't send it records its own, as before.

**The fake** (`tests/fake_factorio.lua`) needs, for these tests: `build_blueprint` taking `position` as `{x=, y=}` as well as `[1]`, `[2]`; recipe, direction, quality and underground type kept through `create_blueprint`, export, import and build; `get_recipe` on the ghost of an assembling machine. The `"0FAKE|blueprint|..."` strings the tests have now must go on importing.

**Tests** (in the style of the history tests there): a chest replaced by the same chest of another quality, undone; a single build with `a`: one `hist`, undo marks it, redo unmarks it; three builds with one `a`: one `hist`, undo marks all three; another `a`: a second `hist`; no `a`: no `hist`; a refused build (out of reach, blocked): none; turning a belt: none; a fast replace: two actions, undo marks the new one and leaves a ghost of the old; a placed ghost: undo removes it, redo puts it back;
mining with `a`: undo puts a ghost with the settings (a recipe), redo removes it; ore, a tree, a car: no `hist`; a restarted client with the same `a`: a new entry; a mined underground pair's middle belts (`clear_between`) come back as ghosts in the same undo. The whole suite passes but for the 18 known failures in `test_mock_server.py`.

**Out of scope:** floors, rails, wires, modules, and grouping several pasted settings into one undo.

## UR2: client, keys and order

**Files:** `client/crates/protocol/src/lib.rs`, `protocol/src/messages.rs`, `world/src/lib.rs` (the list of ignored messages), `app/src/undo_order.rs` (new), `keybinds.rs`, `control.rs`, `game.rs`, `main.rs`.

1. `Control::Undo` ("undo", `CONTROL + Z`) and `Control::Redo` ("redo", `CONTROL + Y`), in `ALL` and `DEFAULTS` (37 each). Both keys were seen to work in the game.
2. `Command::Undo { id: u32 }` → `{"t":"undo","h":id}`, `Command::Redo { id: u32 }` → `{"t":"redo","h":id}`. `Command::Build` and `Command::Mine` get `press: u32`, sent as `"a"` when it isn't 0.
3. `ServerMsg::History { id: u32 }` from `hist` (`h`).
4. `undo_order.rs`, pure:
   ```rust
   /// The order of the actions the bridge remembers, newest last: what undo and redo act on.
   #[derive(Debug, Default)]
   pub struct UndoOrder { done: Vec<u32>, undone: Vec<u32> }
   impl UndoOrder {
       /// A new action: it can be undone, and what was undone before can't be redone any more. Keeps the newest 100, as the bridge does.
       pub fn remember(&mut self, id: u32);
       /// The action to undo now, which can then be redone.
       pub fn undo(&mut self) -> Option<u32>;
       /// The action to redo now, which can then be undone.
       pub fn redo(&mut self) -> Option<u32>;
       pub fn clear(&mut self);
   }
   ```
5. `game.rs`: `undo_order`, fed by `History`, cleared on `Welcome` (not on a surface change). `pub fn undo(&mut self)` and `redo` send the command, and log `undo: nothing to undo` / `redo: nothing to redo` at info when there is none.
6. Press numbers live in `Controls`: `press: u32` (the last one given, from 0), `build_press: u32`, `mine_press: u32`. `build_input` gives `build_press` the next number when it starts a mode, and `input` gives `mine_press` one when `c.mine` turns from false to true. `due` puts `mine_press` in every `Mine`. The code that makes a `Build` sets `press: 0`, and
   `fn set_press(command: &mut Command, press: u32)` (like `set_exit`) stamps `build_press` on every `Build` that `build_with_hand` and `turn_with_hand` send, those of belt, pole and underground drags too.
7. `hand_keys`: a press of undo or redo calls them, once a press, not while spectating or in the map view.

**Tests:** both commands' JSON, `a` present and absent; the `hist` row; `UndoOrder` (undo and redo in turn, a new action after an undo, 101 actions, empty); the default keys, and that Ctrl+Z is not a drop press; a drag's builds sharing a number and the next press having another (`Controls` alone).

## UR3: deconstruction marks, capture tools, cases

**Files:** `client/crates/world/src/lib.rs`, `client/crates/assets/src/lib.rs` (the other `utility-sprites` marks are read there, through `cursor::utility_layer`), `app/src/graphics.rs`, `app/src/game.rs`, the tests in `app/src/place_spots.rs`, `highlight.rs` and `ground.rs` that build an `Entity` field by field, `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

1. `Entity` gets `marked: bool`, from `extra.d == 1` (`world_chunk.lua` sends it, and again when it changes). An entity sent again without `d` is not marked any more.
2. For each marked entity in view, ghosts too, `deconstruction_mark` is drawn untinted, centred on the entity's position plus the picture's shift. The dump gives it no scale, which `single_layer` reads as 1.0 (2 tiles wide): without a scale in the dump it is 0.5 (1 tile wide, as measured). Sort key `(OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, x, sub)`: over buildings and wires, under the build
   preview, the ghosts' pass and the lights.
3. `control.lua`: `state` gives an entity's `marked: true` when `to_be_deconstructed()`; a `place` entry takes `"marked": true` and orders its deconstruction. Document both.
4. `auto.py`: `marked` is compared where the expected entry has it (false when the game's reply has none). `describe` shows it; `--self-test` checks it.
5. `cases.json`, before `play-tank-window`, `"exact": false`, "needs play test", `at` `-200,-280`, `clear` 12, `research` true:
   - `play-undo-build`: 10 wooden chests on quickbar 1. Auto: mouse [-3, -4], tap quickbar 1, wait 500, press `build`, wait 300, mouse [-2, -4], wait 200, mouse [-1, -4], wait 300, release `build`, wait 500, tap `undo`, wait 1000. Expect the wooden chests at [-3, -4], [-2, -4], [-1, -4], each `marked: true`, inventory -3.
     Title: "Undo marks everything one drag built with a red cross". Steps: "In our window, press your quickbar-1 key, then hold your build key and drag over three tiles north of you." and "Press your undo key once: all three chests get a red cross. Press your redo key: the crosses go."
   - `play-undo-redo`: as above, then tap `redo`, wait 1000. Expect all three with `marked: false`. Title: "Redo takes the red crosses off again". Steps in the same manner.
   - `play-undo-mine`: an `assembling-machine-2` with recipe `iron-gear-wheel` placed at [0, -4]. Auto: mouse [0, -4], wait 500, press `mine`, wait 2500, release `mine`, wait 500, tap `undo`, wait 1000. Expect a ghost of it at [0, -4] with `ghost: true`. Title: "Undo puts a ghost where you mined a machine". Steps: "In our window, hold your mine key over the assembling machine north of you until it is gone." and "Press your undo key: a ghost of the machine stands there."
   - `play-undo-replace`: a wooden chest placed at [0, -4], 5 iron chests on quickbar 1. Auto: mouse [0, -4], tap quickbar 1, wait 500, tap `build`, wait 500, tap `undo`, wait 1000. Expect the iron chest at [0, -4] `marked: true` and a wooden chest `ghost: true` there. Title: "Undo of an upgrade marks the new chest and puts back a ghost of the old one". Steps in the same manner.
   Each case's `controls` lists every key its steps name.
   - `play-marks`, without `auto`: `"title": "Buildings marked for deconstruction have a red cross, always the same size"`, the same `at`, `clear` and `research`, `"controls": []`, `place` entries with `"marked": true`: a wooden chest [-7, -5], a stone furnace [-4, -5], an assembling machine 2 [0, -5], an oil refinery [7, -5], a transport belt [-7, 2], a splitter [-4, 2], a small electric pole [0, 3], a steam engine [7, 4],
     `"play": ["Compare the red crosses in both windows: the same place and size on every building."]`. I use its setup to compare with the game.

**Acceptance for all:** tests, clippy and fmt clean, `auto.py --self-test`, a JSON parse, no other case's line changed, release build made. I run the cases and compare the marks with the game.
