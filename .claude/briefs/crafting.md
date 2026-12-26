# Crafting: the recipe panel and the crafting queue (phase 4, step 2, second part)

Goal: the character window gets the game's crafting panel, and the crafting queue shows at the bottom left of the screen; clicks craft and cancel as in the game.
Not here (next part, with the game's words): recipe tooltips, names, the search field, recipes that aren't researched, a scroll bar, the faint lines in empty grid cells,
sounds, crafting from a machine's window. Builds on `inventory.md` and `quickbar.md`.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**Panel.** The last panel of the window, 424 wide like the others, 12 after the panel before it. Title "Crafting" as the first panel's title. Places from the panel's top left:
- Group tabs: one row from (0, 0), 72 high, together as wide as the panel (four are 106 each), touching. The open one has the `selected` look (dark), the others `normal` (light), `hovered` under the mouse;
  the group's icon 64 x 64 in the middle.
- Grid: a dark recess at (12, 84), 400 x 400: 10 x 10 cells of 40.
- Every subgroup starts a new row, and goes on in the next row after 10. Order: groups by order then name, subgroups by order then name, recipes by order then name (plain byte order).
- A recipe is a dark slot (`slot`) with the recipe's icon and how many can be made now as its count (short as everywhere: "1.9k"). None can be made: the icon is dimmed and there is no number (measured 0.47; the bar's `FAINT` 0.45 is fine).
  Hovered: the `hovered` look.
- The open tab is kept when the window is closed and opened again.

**Clicks on a recipe:** left makes 1, right 5, Shift + left all that can be made (247 iron chests at once). Middle, Shift + right, Ctrl + left and Ctrl + right do nothing. With an item in the hand the same, and the hand stays.
The ingredients are taken at once; what is missing in between is queued before it (a prerequisite). A second craft of the last entry's recipe adds to that entry. With none to be made nothing happens.

**Queue.** Shown whenever something is queued, with the window open or shut. Slots of 40, touching, the first at x = 8, the lowest row's bottom at the screen's bottom.
A row has as many as fit before the quickbar's left edge (16 here: 8 + 16 x 40 = 648, the bar starts at 670). More make rows below: the first row goes up.
The entry being made comes first. Look: `crafting_queue_slot` (light), a prerequisite `promised_crafting_queue_slot` (dark). Icon and count as in a slot; a count of 1 is shown too.
Over the first entry lies its progress: `pie_progress_color` of its style (0.98, 0.66, 0.22, 0.5), a square pie from 3 o'clock clockwise (a quarter done covers the lower right quarter, three quarters all but the upper right), over the icon and the count.
**Clicks on an entry:** left takes 1 off, right 5, Shift + left all (fewer when there are fewer). Middle, Ctrl and Shift + right do nothing. The ingredients come back, and so do the prerequisites' (the game does that itself). The same with the window shut.

## CR0: bridge (the `Unleashed-Bridge-rs` checkout, branch `auto/crafting`: `mod/scripts/puppet.lua`, `mod/scripts/crafting.lua`, `docs/PROTOCOL.md`)

What it sends and takes is there already: `rdet`, `craftable`, `cq`; `craft` (`recipe`, `n`), `cancel_craft` (`i`, `n`).
1. `M.craft` in `puppet.lua` caps `n` at 100: cap it at 1000000 instead (`begin_crafting` makes as many as it can).
2. After a craft that queued something, and after a cancel, the queue and the counts are sent without waiting for their interval: `M.craft` sets `storage.f3d.craft_changed = true` (`puppet.lua` can't require `crafting.lua`, which requires it),
   `cancel_craft` too (it keeps its own `send_queue`); `crafting.tick` then calls `send_queue` and `send_craftable` in that tick and clears it. `send_craftable` keeps comparing its signature.
3. `PROTOCOL.md`: the `craft` line says `n` (at most 1000000; what can't be made is left out), and `cq`'s and `craftable`'s that they also come right after a craft or cancel.
Tests in the existing style: 250 queued by one command; `cq` in the tick after a craft that isn't on the interval; the same for a cancel; a craft of a recipe with nothing to make it from sends the message as now and sets no flag.
The tests go in `tests/world/02_walking_combat_mining.py`, with `tests/fake_factorio.lua` changed only if needed: its `begin_crafting` always answers `p.count`, so that last test replaces the character's
`begin_crafting` with one that returns 0, and puts it back. Run `tools/run-tests.sh`.

## CR1: data (`protocol`, `world`, `assets`)

1. `ServerMsg::RecipeDetails { part: u32, parts: u32, recipes: Vec<Recipe> }` (`rdet`), `ServerMsg::Craftable(Vec<(String, u32)>)` (`craftable`), `ServerMsg::CraftQueue { progress: u32, entries: Vec<QueueEntry> }` (`cq`: `pr`, thousandths).
   `Recipe { name, energy: f64, group, group_order, subgroup, subgroup_order, order: String, ingredients: Vec<Part>, products: Vec<Part> }`, `Part { fluid: bool, name: String, amount: f64 }` (the categories are not kept),
   `QueueEntry { index: u32, recipe: String, count: u32, prerequisite: bool }`. Malformed entries are left out, as `slots` does.
2. `Command::Craft { recipe: String, n: u32 }` (`{"t":"craft","recipe":"iron-chest","n":5}`) and `Command::CancelCraft { i: u32, n: u32 }` (`{"t":"cancel_craft","i":3,"n":1}`).
3. `World::recipes: Vec<Recipe>` in the order above (sorted once when the last part has come; part 1 starts a new list, the old one stays until all parts are there; a part that doesn't follow the last one drops the unfinished list),
   `World::craftable: HashMap<String, u32>` (replaced each time), `World::craft_queue: Vec<QueueEntry>`, `World::craft_progress: u32`. `World::recipes_rev: u64`, raised with every complete list.
   A new session (the `Welcome` arm) empties them all, with an unfinished list, and raises `recipes_rev`; `clear_world` leaves them (the bridge doesn't send them again on a surface change). They go in the manual `Default` too.
   Wire: `rdet` `l`: `[[name, energy, categories, group, group order, subgroup, subgroup order, order, ingredients, products], ...]`, ingredients and products `[[type, name, amount], ...]`, `fluid` when the type is `"fluid"`;
   `craftable` `l`: `[[recipe, count], ...]`; `cq`: `pr` and `l`: `[[index, recipe, count, prerequisite 0 or 1], ...]`. An empty list may arrive as `{}`.
4. `GuiDb`: `recipe_icons: HashMap<String, Vec<Layer>>`: the recipe's own icon(s); else its `main_product`'s (when set and not ""), else its only result's (more than one: the first's), looked up by the result's `type` (item: `icons`, fluid: the `fluid` prototype's icon).
   `group_icons: HashMap<String, Vec<Layer>>` from `item-group`. Those with no readable icon are left out and counted in one log line, as the items are.
   `ButtonStyle::pie: Option<[f32; 4]>` from `pie_progress_color` (inherited through `parent` as the rest; read with the existing `crate::building::colour`).
Unit tests for each of the above with small made-up data.

## CR2: the panel (new `app/src/crafting.rs`; `inventory.rs`, `main.rs`, `input_script.rs`)

1. `inventory::Layout::new(window, scale, main_slots, trash_slots, bar_height, tabs: usize)`: one more panel, always the last. The window is 884 wide without trash slots and 1320 with. `Layout::crafting() -> [f64; 4]` is its rectangle, `close()` sits at its right edge, `panels()` counts it.
   Tab rows `t = max(1, tabs.div_ceil(6))`: all panels are `72 x (t - 1)` higher, and the grid's top is `84 + 72 x (t - 1)`. The title "Crafting" is at `[crafting()[0], title()[1]]`.
   `Layout::hit(point, grid: &crafting::Grid) -> Option<Hit>`: close, slots, then `grid.hit(point)` as `Hit::Crafting(crafting::Hit)`, else `Hit::Window`.
   Update the layout tests: at 1856 x 1016 the window is `[486, 186, 884, 548]` without trash and `[268, 186, 1320, 548]` with (the second is the game's).
2. `crafting.rs`, pure and tested:
   - `Page { group: &str, rows: Vec<Vec<&Recipe>> }` for the groups in order, only those with a recipe: rows as measured. `pages(recipes: &[Recipe]) -> Vec<Page<'_>>`.
   - `Grid::new(panel: [f64; 4], scale: f64, tabs: usize, row_lens: &[usize], scroll: usize)` (`row_lens`: the recipes in each row of the open page): rectangles of tab `n` and of cell (row, column), and `hit(point) -> Option<Hit>` with `Hit::Tab(usize)`, `Hit::Recipe { row, col }` (row counted with the scroll; only where a recipe is) and None elsewhere in the panel; `over_recess(point) -> bool` for the wheel. `crafting::Hit` derives `Clone, Copy, Debug, PartialEq, Eq`.
     Up to 6 tabs in a row share the width equally; more go in a second row (6 a row, each a sixth wide).
   - `click(button: Button, with: Modifiers, can_make: u32) -> Option<u32>`: how many to make, used for recipes; the same table with the entry's count for the queue (`click` never cuts to the count: the bridge cuts a recipe's 5, and the queue's caller does `.min(count)`).
3. The panel's state, `crafting::Panel { group: Option<String>, scroll: usize }`, a field of `inventory::Window`: the open group by name (kept while shut; the first group when it is gone or none was chosen) and the scroll in rows (0 on a tab change; cut to what there is). With more than 10 rows the wheel over the grid moves it by one row a notch; over the rest of the window the wheel still does nothing.
4. Drawing, in `Window::update` after the slots, with the window's key holding what it depends on (group, scroll, `craftable`, `World::recipes_rev` instead of the list itself): tabs in the style `filter_group_button_tab_slightly_larger`,
   with the icon `ui.icon(out, layers, [x + (w - 64 s) / 2, y + (h - 64 s) / 2], 2.0 * s, 1.0)` (the icons are scaled to 32 pixels), the recess in the frame style `deep_frame_in_shallow_frame`, slots in the button style `slot` with `Ui::item_in_slot`. The hovered slot's glow comes last, as for the inventory's.
   Before the first `rdet` the panel is there with an empty grid and no tabs.
5. A press on a tab opens it (left button only). A press on a recipe sends `Craft` when `click` gives a number and `craftable` isn't 0; it changes neither the hand nor the slots, and doesn't wait for or end `hand_pending`.
   Log: `crafting: left on iron-chest, craft 1`, `crafting: right on iron-chest, craft 5`, `crafting: shift+left on iron-chest, craft 247`, `crafting: left on iron-chest, nothing to make it from`, `crafting: tab combat`.
6. Script steps: `{"recipe": NAME}` (the mouse over that recipe's cell; its tab must be open and its row in view) and `{"craft_tab": GROUP}` (over that group's tab). Otherwise an error line and no move, as `inventory` does.

## CR3: the queue (`app/src/craft_queue.rs`, `main.rs`, `input_script.rs`)

1. `craft_queue::Layout::new(window, scale, bar_left: f64, entries: usize)`: pure, tested: `per_row = max(1, floor((bar_left - 16 x scale) / (40 x scale)))` (the queue's style has a margin of 8 on both sides), `slot(n: usize)`, `hit(point) -> Option<usize>`, both from 0 in reading order.
   Scale: the bar's (it isn't shrunk with the window). `bar_left` is `quickbar::Layout::bar()[0]`. Tests: a bar left of 670 (the game's) and of 694 (ours, same window) both give 16 a row; 26 entries make the first row start 80 above the bottom.
2. `pie(rect: [f64; 4], progress: u32) -> Vec<[f64; 4]>`: the pie as horizontal strips, one window pixel high, at most two a pixel row. 0 gives none, 1000 the whole rectangle; tested at 250, 500, 750 (areas a quarter, half, three quarters within 3 %) and for the measured quarters.
   A pixel whose centre is at (dx, dy) from the rectangle's centre (y down) is covered when `atan2(dy, dx)`, taken in [0, 2 pi), is below `progress / 1000 x 2 pi`; each row's covered pixels are joined into strips.
   Drawn as quads of one white 1 x 1 picture (`add_ui_picture`, added once) with the style's `pie` as tint. The progress is what the last `cq` said; nothing is worked out between messages.
3. Shown when the quickbar is (`show` in `main.rs`) and the queue isn't empty; drawn after the window and the bar, before the hand's item.
4. It takes the mouse where its slots are, like the bar, through one gate for both: `enum GateHit { Bar(quickbar::Hit), Queue(usize) }`; `bar_point` and `bar_hit` become `gate_point` and `gate_hit -> Option<GateHit>` (queue slots first; none while the queue is empty or not shown).
   `interface_point`, `window_input`'s early return and `bar_input` use them; `bar_slot` and the other bar uses match `GateHit::Bar`. A button pressed on a queue slot stays the gate's until it is released (`bar_held`), also when the entry is gone by then.
   A button pressed elsewhere waits only while the mouse is on a slot that is there, as with the bar.
5. A press sends `CancelCraft` with the entry's `index` and the number of `click` (at most its count). Log: `queue: left on 3 (iron-chest), cancel 1` (3 is the entry's `index` from `cq`). The next `cq` changes what is shown.
6. Script step `{"queue": N}`: the mouse over entry N (from 1: `slot(N - 1)`); an error line when there is none.

## CR4: harness and cases (`tools/capture`)

1. `control.lua`: a setup with `items` first cancels everything in the character's crafting queue (before the items are taken and given), and sets `character_crafting_speed_modifier` to the setup's `craft_speed`, else 0. `state` gets `queue`: `[[NAME, COUNT, PREREQUISITE (true or false)], ...]`.
2. `auto.py`: `expect.queue` is compared whole and in order. Self-tests: equal, different count, empty (`[]`, also when Lua sends `{}`).
3. Cases in the `play-inventory-*` style (`"only_items": true`; the notes at the top of `cases.json` name the new keys), with `craft_speed` -0.99 so that nothing is finished while the script runs (a 0.5 s recipe takes 50 s), all marked "needs play test":
   - `play-craft-one-five-all`: 100 iron plates; left, right on `iron-chest`: queue `iron-chest` 6, 52 plates left; Shift + left: 12, 4 plates left.
   - `play-craft-prerequisite`: 10 iron plates, left on `transport-belt`: queue gear wheel 1 (prerequisite), belt 1; 7 plates left.
   - `play-craft-many`: 1000 iron plates, Shift + left on `iron-chest`: 125, no plates left (more than the old cap of 100).
   - `play-craft-cancel`: 100 iron plates, Shift + left: 12; left on entry 1: 11, right: 6; Shift + left: the queue empty, 100 plates again. The last one with the window shut.
   - `play-craft-tab`: 10 iron plates; open the window, `craft_tab` `intermediate-products`, left on `iron-gear-wheel`; shut and open; `{"recipe": "iron-gear-wheel"}`, left again: queue `[["iron-gear-wheel", 2, false]]`.
   - `play-craft-really-made`: `craft_speed` 0, 10 iron plates, left on `iron-chest`, wait 2 s: 1 iron chest more, 2 plates left, queue empty.
   - `play-craft-queue-blocks-world`: zoom 3 (the client is 1280 x 720); `place` an `iron-chest` at dx -7, dy 3 (under the queue's first slot, within reach); 100 iron plates; open the window, left on `iron-chest`, shut it;
     `mouse` [-3, 0], `press` mine, then `{"queue": 1}`, wait 4000 ms, `release` mine. The chest is still there, inventory `iron-chest` changes by 0, queue `[["iron-chest", 1, false]]`.
   - `play-craft-holding`: items `[["transport-belt", 10], ["iron-plate", 8]]`, quickbar `["transport-belt"]`; tap `quick-bar-button-1`, open the window, left on `iron-chest`: queue `iron-chest` 1; `"hand": "transport-belt"`.
   The coder can't run the game: the planner runs the cases.

## Rules

Everything is worked out from what the bridge says: no guessed queue, count or progress. No names of recipes, groups or items in the client's code outside tests. English "Crafting" for now, like the other titles.
Checks for each part: `cargo fmt --check`, `cargo clippy --workspace --all-targets` clean, `cargo test --workspace`, own `CARGO_TARGET_DIR`; `python3 -B tools/capture/auto.py --self-test`. CR0: the bridge's tests with both protocols.
Known and accepted: the bridge has no hand, so the counts include what the hand holds, and crafting can use it up (the hand's count then falls with the slot).
