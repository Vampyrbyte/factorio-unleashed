# Repairing, and health bars

Four briefs: RP1 (bridge, branch `auto/repair` in `/home/jim/repos/Unleashed-Bridge-rp`, from `auto/undo`), then RP2 (client: health bars), RP3 (client: repairing) and RP4 (capture tools and cases), all on `auto/repair` in the client worktree `rp`, from `auto/undo`. They need only the messages as they are today, so they can be built beside RP1; the captures and auto cases need RP1's bridge.

## What the game does

Measured 2026-12-24 in the hidden game (2.1), logging health and the pack's durability while a player repaired, and in screenshots at zooms 1 and 2 of 24 damaged buildings of 9 kinds:

- A repair pack mends 2 health a tick on a steel chest and 4 on a stone wall (its `repair_speed_modifier` is 2), and uses 1 durability a tick. That is what the bridge's `repair.lua` does already.
- A damaged building has a row of squares (pips) under it. At full health there is none.
- The row's top left corner is the bottom left corner of the selection box, turned with the entity. A pip is 7 px of 32 px a tile (0.21875 tiles) at every zoom; the row has `floor(selection width * 32 / 7)` pips: chest 4, furnace (1.6 wide) 7, assembling machine 13, refinery 22, splitter 8, the same splitter turned a quarter 4, pole 3, inserter 3, steam engine 13.
- `floor(health ratio * pips)` pips from the left are lit, the others are grey. 99 % of a chest is 3 of 4; 10 % is none.
- All lit pips have one colour, by the ratio: 67 % green, 66 % yellow, 34 % yellow, 33 % red. These are the thresholds of `utility-constants.default.item_health_bar_colors` (0, 1/3, 2/3).
- The pictures are `utility-sprites.default.health_bar_green_pip`, `health_bar_yellow_pip`, `health_bar_red_pip` and `bar_gray_pip`: 7 x 7 px each of one sheet, black border included, opaque.
- Cars and biters: the same row, from the selection box never turned, whichever way they face. A wagon's or locomotive's runs along it (19 pips, upright on the left of one that faces north). At night the rows darken with the scene.
- The character stands idle while it repairs: ten screenshots over a second show no swing of the tool. (`PROTOCOL.md` tells the client to swing it on `rp`; ours doesn't.)
- The row is over the buildings (an inserter's row is seen over the furnace in front of it) and under a pole's top (a splitter's row goes behind the pole).

**Not built:** the row the game shows for a moment after a building is whole again (`time_to_show_full_health_bar`), shields (`shield_bar_pip`), a ghost's bar, the character's own bar (step 4), rolling stock's bar (phase 5, with the trains), and the pole's top over a bar behind it: ours draws poles with the other objects, so the bar is over them.

## RP1: bridge, damage that isn't forgotten

**Problem:** `s.damaged` (`combat.lua`), from which `hp` is sent, gets an entity only when `on_entity_damaged` is raised near the focus while a client is there, and drops it when it leaves the focus's square. So a building damaged earlier, or left and come back to, has no bar.

**Files:** `mod/scripts/combat.lua`, `mod/scripts/world_chunk.lua`, `mod/scripts/session.lua`, `docs/PROTOCOL.md` (the `hp` row), `tests/world/02_walking_combat_mining.py`.

1. A second store, `s.hurt`: damaged buildings away from the focus, by chunk: `s.hurt[key][unit_number] = entity`, `key` a string of the chunk's x and y. Only entities on the client's surface that don't move (`registry`'s test for that, the one `tracker.lua`'s `watched` uses), with a unit number and a health ratio under 1.
2. `M.note_hurt(e)` in `combat.lua` puts such an entity there; anything else is ignored, and so is everything while no client is there (`s.client`). `world_chunk.lua`'s `M.record(entity)` calls it for each real entity it reads, through a function set on `world_chunk` at load (as `puppet.history` is), as `combat` may already require it, directly or not. The health is read once, with no table made for whole entities.
3. `M.on_damaged`: an entity that isn't near the focus goes through `note_hurt` instead of being dropped.
4. `send_health`: an entity of `s.damaged` that is valid, still damaged and no longer near the focus goes to `s.hurt` (through `note_hurt`); a mover is dropped as now. Before the list is made, the chunks the focus's square touches are looked up in `s.hurt`: entities there that are near the focus move to `s.damaged`; ones that are invalid or whole are dropped; an empty chunk's table is removed. Only those chunks are looked at, never the whole store.
5. `M.on_died` removes the entity from its chunk's table too, and the table when that empties it. `M.reset` keeps `s.hurt` (a chunk the client has cached is answered `same` and not read again); `session.change_surface` empties it, next to its `combat.reset()`. A save from before has no `s.hurt`: every use copes with nil.
6. Tests: a chest damaged before the client's `hello` (health set, no event) is in `hp` once its chunk is sent; a damaged chest left behind (focus moved off and back, no chunk sent again) is in `hp` again; one mended while away isn't; one that died while away isn't, and its chunk's table is gone; a biter that leaves isn't stored. Break 2 and 4 one at a time to see a test fail, and undo the breaks by editing. The chest-before-hello test needs a new `sid` and a `sub` for its chunk. Run `PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=/tmp/claude-1000/s/766660735125/scratchpad/pylibs PYTHON=/usr/bin/python3 tools/run-tests.sh`: all pass but for the 18 known failures in `test_mock_server.py`.

## RP2: client, health bars

**Files:** `client/crates/protocol/src/messages.rs`, `world/src/lib.rs`, `assets/src/lib.rs`, `app/src/graphics.rs`, `app/src/game.rs`, `app/src/main.rs` (the `mod` line only), and a new `app/src/health_bar.rs`.

1. `ServerMsg::Health { part: u32, parts: u32, list: Vec<(u64, u16)> }` from `hp` (`l`: `[unit, thousandths, ...]` flat, read with `records::<2>`; `part` and `parts` as `gi` reads them).
2. `World.health: HashMap<u64, f32>` (0 to 1): the damaged entities by unit number, from the latest complete round; the parts are gathered in `health_round: Vec<(u64, f32)>` as `mv_round` does (part 1 clears it, each part extends it, `part == parts` replaces `health`). An empty round empties it. `clear_world` empties both; `remove_entity` takes the unit out.
3. `assets`: `GraphicsDb.health_pips: Option<HealthPips>`, `pub struct HealthPips { pub green: Layer, pub yellow: Layer, pub red: Layer, pub grey: Layer }`, each by `cursor::utility_layer`; None unless all four are there. Two thresholds `GraphicsDb.health_thresholds: [f32; 2]` from `utility-constants.default.item_health_bar_colors`, its second and third `threshold`, default `[1/3, 2/3]`.
4. `health_bar.rs`, pure and tested:
   - `pub const PIP: f64 = 7.0 / 32.0;`
   - `pub enum Pip { Green, Yellow, Red, Grey }`
   - `pub fn pips(width: f64, ratio: f32, thresholds: [f32; 2]) -> Vec<Pip>`: `count = floor(width / PIP + 1e-6)`, `lit = floor(ratio * count + 1e-4)`, colour green from `thresholds[1]` up, yellow from `thresholds[0]` up, else red.
   - The pictures are drawn at `PIP` tiles whatever the layer's own scale.
   - Tests: the nine counts above, by the selection widths 1, 1.6, 3, 5, 1.8, 1, 0.8, 0.8, 3; lit pips for a chest at 0.99 (3), 0.75 (3), 0.67 (2), 0.5 (2), 0.34 (1), 0.33 (1), 0.1 (0) and a furnace at 0.95 (6), 0.8 (5), 0.6 (4), 0.45 (3), 0.2 (1), 0.05 (0); the colours at 0.67, 0.66, 0.34, 0.33.
5. `game.rs`: where the scene goes through the chunks' entities (beside `marks`), a real entity (no ghost, `unit != 0`) that isn't a mover and has an entry in `w.health` under 1 gives a bar: its box from `highlight::selection`, its ratio. Movers with an entry too: their drawn position, their prototype's selection box unturned. The bars are placed after the entities, by a function of `graphics.rs` like `place_deconstruction_mark`: `pub fn place_health_bar(&mut self, corner: (f64, f64), pips: &[Pip], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>)`,
   `corner` the box's left and bottom; pip `i`'s centre is `corner + ((i + 0.5) * PIP, 0.5 * PIP)`. Sort key `(OBJECT_PASS, RenderLayer::HigherObject, i64::MIN, i64::MIN, sub)`: over the objects. `sub` is the bar's index in this frame (`u16::try_from(i).unwrap_or(u16::MAX)`, as for `marks`). White, opaque, `[PIP as f32; 2]` in size. Nothing without `health_pips`.
6. With no damaged entity nothing is looked up for each entity beyond a check that `w.health` is empty.

**Visual check** (by the planner, with `capture.py --setup-case play-health-bars` once RP4 is there): it must beat the build before.

## RP3: client, repairing

**Files:** `client/crates/protocol/src/{lib,messages}.rs`, `world/src/lib.rs`, `app/src/{control,game,main}.rs`.

1. `iuse` rows of kind "h" (`[item, "h", speed, durability]`): the variant becomes `ServerMsg::ItemUses { part, parts, floors: Vec<FloorItem>, repair_tools: Vec<String> }` (renamed from `FloorItems`, its field `items` now `floors`). `World.repair_tools: HashSet<String>`, emptied at the welcome as `floor_items` is.
2. `Command::Repair { target: Option<Target>, item: String, slot: Option<u32> }` → `{"t":"repair","u","p","x","y","item","hs"?}` with a target (the same target fields as the paste's), `{"t":"repair"}` without. It goes in the list of plain commands in `fn command`, and its JSON in `fn command_json`.
3. `control.rs`: `#[derive(Default)] pub struct RepairHold { last: Option<(Target, Instant)> }` with `pub fn due(&mut self, now: Instant, target: Option<Target>) -> Option<Option<Target>>`: `Some(Some(t))` when `t` isn't the last target, or `REPAIR_EVERY` (150 ms) has passed since it was sent; `Some(None)` once, when there is no target any more but there was one; else None. `Controls.repair: RepairHold`. Tests for each of these.
4. `main.rs`: `repair_with_hand(game, &mut self.controls, now)`, called after `build_with_hand`. The target is the hovered entity (`game.building_target()`) when a build key is held (`c.build.is_some()`), the hand's item is in `repair_tools` and `game.world.health` has the entity's unit; else none. It sends what `due` gives, with `held_slot(&game.world.main_slots, item)`. In the `else` of `if game.playing && game.connected()` only `controls.repair` is reset to its default (the bridge stops by itself after 30 ticks). A held repair pack builds nothing: there is no preview, so `build_with_hand` does nothing with it; keep it so.
5. Nothing changes in how the character is drawn: `me`'s `rp` is not read (see the measurement above).

**Out of scope:** the repair sound, sparks, repairing vehicles (`pick` finds only static entities) and while driving, tiles of space platforms, quality packs (`q`).

## RP4: capture tools and cases

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

1.  a `place` entry of a case may have `"health": 0.4` (of its full health), set after it is placed; `state` gives `"health"` (ratio rounded to 2 places) for a damaged entity only; `auto.py` compares it where the expected entry gives it, a reply without it counting as 1, within 0.02; `describe` shows it; the self-test covers both. The `_doc` line of `cases.json` gets `recipe`, `floors`, `marked` and `health`.
2. Cases (each one line, inserted after the undo ones, the file's layout kept; status "needs play test"; `at` `-200,-280`, setup `clear` 12 and `research` true):
   - `play-health-bars`, title "Damaged buildings have a health bar as long as they are wide". No `auto`, `controls` empty. Placed, as (dx, dy, dir, health): wooden-chest (-8,-4,0,0.99) and (-6,-4,0,0.1), stone-furnace (-4,-4,0,0.6), assembling-machine-2 (0,-4,0,0.5), oil-refinery (5,-5,0,0.33), splitter (-7,1,0,0.5) and (-4,1,4,0.5), small-electric-pole (-1,1,0,0.7), inserter (1,1,0,0.5). Play: "Compare the bars under the buildings in both windows: the same number of squares, lit in the same colours."
   - `play-repair`, title "Holding the build key with a repair pack mends a chest". Setup: `items` `[["repair-pack", 5]]`, `quickbar` `["repair-pack"]`, a steel-chest at 0,-2 with health 0.2. Auto: mouse `[0, -2]`, tap `quick-bar-button-1`, wait 500, press `build`, wait 4000, release `build`, wait 500. Expect (`exact` false) the steel-chest at 0,-2 with health 1, and inventory `{"repair-pack": 0}`. Play: "In our window, press your quickbar-1 key and hold your build key on the damaged chest just north of you: its bar fills up, then goes."
   - `play-repair-stops`, title "Letting go of the build key stops repairing". The same setup and start; press `build`, wait 1000, release, wait 1500. 60 ticks mend 120 of its 350 health, from 0.2 to 0.54; without a stop it would reach about 0.68, without repeats only 0.37. Expect health 0.54 with `"health_within": 0.08`, which `auto.py` uses instead of 0.02 where it is given. Play: "In our window, press your quickbar-1 key and hold your build key on the damaged chest for a second, then let go: its bar stops filling."
