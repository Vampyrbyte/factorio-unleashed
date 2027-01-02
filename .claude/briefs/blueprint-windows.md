# The windows of blueprints and planners (phase 4, step 4b-2)

After step 4b-1 (`blueprints.md`): blueprints and planners can be held, placed and dragged. This step gives them their windows. Parts, each with its own commits:

- **4b-2a:** the blueprint's window ("Set up new blueprint", "Blueprint item"): name, icons, description, components, preview, create or save, copy, delete, new contents; snap to grid.
- **4b-2b:** the planners' windows (deconstruction filters, upgrade mappings), and the notes for 4b-2 in `blueprints.md`: see `planner-windows.md`.
- **Later:** export to string (4c), "Upgrade items and entities", "Parametrise".

## Measured

In the game without mods, hidden, 1856x1016, interface scale 1. Places are in screen pixels, for the layout's proportions.

**The blueprint's window** is 804 wide and 667 high, in the middle of the screen. Title "Set up new blueprint" for a new one (button "Create blueprint", header buttons upgrade, parametrise, export), "Blueprint item" for one in a slot (button "Save blueprint", header buttons new contents, copy, upgrade, parametrise, export, delete).

- **Left panel** (432 wide), from the top: the header with the name (`<Unnamed blueprint>` when it has none) and the pencil, then the header buttons at its right; "Icon" with the blueprint's own picture at 64 pixels and four slots; "Description" with a text field of 400 by 120; "Snap to grid"; "Components" with rows of ten slots, sorted by count and then not by name (12 kinds: 21, 8, 8, then seven each), at least one row. The left panel keeps its width.
- **Right panel** (338 wide): the header "Preview" with "Right-click to remove, Left-click to restore."; below it the picture on a dark ground, in the middle, at zoom 2 for three by three tiles. A large blueprint (30 by 30 tiles) makes the window as high as the screen and the panel 1020 wide, and is drawn at zoom 0.86, about two tiles of margin on each side. Zoom 2 is the most.
- **Name:** the pencil turns the name into a text field; Enter ends it.
- **Icons:** a left click on a slot opens "Select a signal" (items, fluids, virtual signals); a right click empties it. The big picture follows at once. With no icon at all, saving is refused with "Blueprint has to have at least one icon" at the cursor and the window stays.
- **Components:** each item with its count. A right click on one takes all of it out: the count is 0, the slot dark red, the things in the preview drawn as placed ghosts (blue, see-through). A left click brings them back.
- **Preview:** a right click on a thing takes that one out (it is drawn as a placed ghost, blue and see-through, and the count drops by one), a left click brings it back. The hovered one has the yellow selection box.
- **Snap to grid** off: its fields are empty and greyed. On: width and height are the blueprint's size, grid position 0, 0; "Absolute" adds its own X, Y. The preview shows the grid as a green dashed frame with a red flag in its middle.
- **Nothing changes before saving.** Save (the button, or E) writes everything at once, closes the window and the character's window is there again, as before the right click. The close button drops the changes, and no window is left open.
- **Escape** without changes closes it, and the character's window is open again. With changes it asks first: a small window "Confirmation", "There are unconfirmed changes.", with "Back" and a red "Discard changes". The close button doesn't ask.
- **Copy** puts a copy in the hand, with the changed name, and the character's window is open again. The changes to the blueprint itself aren't saved.
- **New contents:** an empty blueprint is in the hand (temporary) and no window is open. A drag then opens "Blueprint item" again with what was in the area and with the name and icons from before.
- **Delete** destroys it at once, without asking, and the character's window is open again.
- **Tooltips:** "Select new contents for the blueprint.", "Create copy of this", "Upgrade items and entities in the blueprint.", "Parametrise/reconfigure the blueprint.", "Export to string", "Destroy blueprint", "Here you can change what icons will represent this blueprint.", "Dimensions of building repetition pattern.", "Shift + Left-click in the preview to change the grid position.", "Right-click to remove all components of that type. Left-click to add all components of that type back.", "Confirm (E)" on the green button. All of them come from the game's locale at runtime; find the keys, never write the words down in the client.

- **Filters:** when the blueprint also has modules or floors, a section "Filters" stands under the components, with a tick box for each kind it has: "Modules", "Entities", "Tiles". Modules and floors count among the components (`cost_to_build` gives the same list). A blueprint of an area holds floors only when it was made with them.

**The planners' windows** are 884 wide and 459 high: the character's inventory at the left, the planner at the right. Its header has the name with a pencil and three buttons: copy, export, delete.

- **Deconstruction planner:** a tick box "Trees/rocks only"; tabs "Entities" and "Tiles"; a switch "Whitelist / Blacklist"; three rows of ten slots.
- **Upgrade planner:** four columns of "From" and "To" slots, four rows.
- A click on a "From" slot opens "Set the filter", on a "To" slot "Select upgrade": pickers with the tabs that have something, showing only what can be upgraded (chests, belts, inserters, small and medium poles, modules and so on). The slot is orange while its picker is open. A "To" slot can be filled first.

From step 4b-1: Shift+drag with the copy tool opens the new blueprint's window, and what E confirms there is temporary. A plain drag with Alt+B opens it too, and what is confirmed is kept. A drag with an empty blueprint from a slot fills that very item through the window. Escape throws a new one away.

## Order of work for 4b-2a

- **BW0:** the bridge reads and writes everything the window shows. Alone, before the rest.
- **BW1:** the client's data: virtual signals, the signal picker, the new messages.
- **BW2:** the window without its preview: opens, edits, saves, closes, asks.
- **BW3:** the preview: the blueprint's things drawn inside a window, taken out and brought back.
- **BW4:** snap to grid, in the window and when placing.

## BW0: the bridge

`mod/scripts/planners.lua`, `mod/scripts/ui_actions.lua`, `mod/scripts/session.lua` (the handlers), `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py` and, as far as the tests need it, `tests/fake_factorio.lua`. One commit.

1. **`bp_open {q, i}`** (`M.open`): `i` a main slot or -1. When `stack_at(c, i)` is nil or not `is_blueprint`: `puppet.message("That isn't a blueprint")` and `bpw {q, i, no = 1}`, so that the client stops waiting. Else first **`bpw`**, with `transport.send_reliable_priority` as the clip's parts are (a plain reliable message would come after them), then the contents by `send_clip(stack, i)`, whose parts then also carry the lists of point 2. `bpw`:
   - `q`, `i`; `name` the label, `text` the description, both left out when empty;
   - `ic`: `[[index, type, name, quality?], ...]` from `preview_icons`, `type` `"item"` when the signal has none, `quality` left out when normal. A new local `window_icons(stack)`; `icons_of` stays as it is;
   - `snap`: `[w, h]` from `blueprint_snap_to_grid`, left out when nil; with it `abs: 1` when `blueprint_absolute_snapping`, and `pos: [x, y]` from `blueprint_position_relative_to_grid` when it isn't nil;
   - `pl`: `[[proto id, item, count], ...]`, one for each entity prototype in the blueprint, from `prototypes.entity[name].items_to_place_this[1]` (`{name, count}`); one with none is left out. Proto ids as in `clip`;
   - `tpl`: `[[tile name, item, count], ...]` the same for its tiles;
   - `mods`: `[[entity number, item, count, quality?], ...]`, the item requests of each entity (`items` in `get_blueprint_entities()`: `id.name`, `id.quality`, and as count the sum of `count` or 1 over `items.in_inventory`; `items.grid_count` when there is no `in_inventory`).
   - Size: count `#item + 30` for each row of `pl`, `tpl` and `mods` (and the tile's name in `tpl`), plus `#name` and `#text`. Over 40,000 bytes, `mods` is left out altogether and `cut: 1` sent.
2. **`send_clip(bp, i, numbers)`:** with `numbers` true each part has `en`: the entity numbers of its `l` rows, in their order, and `tn`: the 1-based places in `get_blueprint_tiles()` of its `tl` rows. A row's counted size grows by 8. Without `numbers` nothing changes on the wire.
3. **`bp_save {q, i, to?, name?, text?, ic, snap?, abs?, pos?, re?, rt?}`** (`M.save`): writes the window's state.
   - `re` and `rt` are ranges of entity numbers and of tile places to take out: `[a, b, a, b, ...]`, both ends included.
   - `ic` has `bpw`'s form. An icon is known when `prototypes[T][name]` exists, with `T` by its type: `item`, `fluid`, `virtual` → `virtual_signal`, `entity`, `recipe`, `space-location` → `space_location`, `asteroid-chunk` → `asteroid_chunk`, `quality`; its quality is nil when left out.
   - Refusals, each with a message and `bp_ok {q, i, item = "", no = 1}` (`tools/protocol.py` then allows the empty `item` with `no`), before anything is changed: no blueprint at `i`; `ic` empty ("Blueprint has to have at least one icon"); nothing left after the removals ("Blueprint is empty").
   - It works on a copy in `history.scratch()`: `set_stack(stack)`; when `re` takes something out, `set_blueprint_entities(kept, false)` (the second parameter keeps the positions, so they stay in line with the floors) with the kept ones, renumbered 1, 2, 3 in order; their `wires` rows (`[number, connector, number, connector]`) follow the new numbers, and a row that names a removed entity is dropped; the same for `rt` with `set_blueprint_tiles`. Then `label` (nil when `name` is missing), `blueprint_description` (`""` when missing), `preview_icons` from `ic` (an unknown name is left out; when that leaves none, the refusal above), and the grid: without `snap`, `blueprint_snap_to_grid = nil` and nothing else; with it, the size, `blueprint_absolute_snapping = (abs == 1)`, and `blueprint_position_relative_to_grid = pos or {0, 0}` only when `abs` is 1.
   - Icons and grid are written after the entities, because setting those may reset them.
   - Without `to`: the copy goes back to the stack at `i`. With `to: -1` and `i` not -1 (the copy button): `put_away(c)` first (refused when it fails), then into the library stack, `lib_keep = true`, the stack at `i` untouched; the contents of the library stack just written are sent with `send_clip(stack_at(c, -1), -1)`. With `i: -1` and `to: -1`: no `put_away`, the library stack is written, `lib_keep = true`, and it is sent. With `i: -1` and no `to` (a new blueprint confirmed) `lib_keep` stays as it was and the contents are sent the same way.
   - Then the scratch is cleared, `puppet.send_inventory_now()`, and `bp_ok {q, i, item = "blueprint"}` with `i` the stack written to. The `bp_ok` comes after the clip.
   - Any Lua error on the way (a `pcall` round the writes on the copy) logs it and answers with the refusal "Can't save this blueprint"; the stack at `i` is only written once the copy is whole.
4. **`copy` with `to` a slot** ("new contents") also keeps `preview_icons` and the grid, beside label and description: they are read before `slot.set_stack` and written after, each in its own `pcall`; an empty label, description or icon list isn't written, so the game's defaults stay. An **empty** blueprint in the slot (`is_blueprint_setup()` false) counts as one: its defaults are used.
5. `import_into` in `planners.lua`: `put_away(c)` for `i == -1` only when `storage.f3d.lib_keep` is set (from the last review).

**Not in this step:** the planners' windows, books, strings.

**Tests** (slice 03, beside the ones for `bp_look`): `bp_open` on a blueprint with a name, a description, two icons, a grid, an entity with modules and a tile, and on an empty slot; `en` and `tn` match across two parts; `bp_look` has neither; `bp_save` with a new name and icon; with a removed entity in the middle of three wired ones (the wires renumbered, the row of the removed one gone); with everything removed (refused, unchanged); with no icon (refused, unchanged); `to: -1` leaves the slot alone and keeps the copy (`lib_keep`), and with a full inventory and another kept one it is refused; `copy` into a slot keeps the icons; `import_into` with a temporary library stack and a bad string leaves the stack there.

The stand-in for the game loses what these tests need: its `get_blueprint_entities` turns every table value into a position (which breaks `items` and `wires`), and its `set_stack` from another stack drops the label and the icons. Extend it.

**Acceptance:** `PYTHON=/usr/bin/python3 tools/run-tests.sh` (about 5 minutes; `lupa` must be on `PYTHONPATH`) passes but for the 18 known failures in `tools/mock_server/test_mock_server.py`. `bp_look`, `copy` and `clip` without the new fields are byte for byte as before.

Measured in the game with these calls: after `set_blueprint_entities(kept, false)` with a pole taken out, the other poles, their renumbered wires, the floors, the name, the description, the icons and the grid are as they should be, and `blueprint_snap_to_grid = nil` turns the grid off.

### BW0, second commit: after its review

1. **Trains:** `stock_connections` of a locomotive or wagon (a `BlueprintRollingStockConnection`: `stock`, `front`, `back`) also holds entity numbers. `renumbered()` maps all three to the new numbers; a neighbour taken out becomes nil. It is **one table, not a list**: measured in the game, `{stock = 3, front = 9}` on locomotive 3 and `{stock = 9, back = 3}` on wagon 9. `stock` is the entity's own number and always stays; without a neighbour left the table keeps only `stock`. Test: a belt, a locomotive and a wagon joined, the belt taken out: both still name each other by the new numbers; and the wagon taken out: the locomotive has no neighbour.
2. The mock server's `bp_open` also sends the `clip` after `bpw`, if it has the blueprint's entities at hand as `bp_look` would; else a comment says what is missing, `bp_save` too.

## BW1: the client's data

`client/crates/assets/src/{gui,install}.rs`, `client/crates/protocol/src/{lib,messages}.rs`, `client/crates/app/src/{picker,area,game,main}.rs` (the last three only as far as they must compile and pass the new parts on). One commit. Nothing on the screen changes.

1. **Signals in `GuiDb`:** `signals: Vec<ItemPlace>` and `signal_icons: HashMap<String, Vec<Layer>>`, both keyed `KIND/NAME` with `KIND` one of `item`, `fluid`, `virtual`, because an item and a fluid may share a name. A `pub fn signal_key(kind: &str, name: &str) -> String` makes the key, and `pub fn signal_parts(key: &str) -> Option<(&str, &str)>` splits it at the first `/`. `signals` holds every item of `items`, every fluid of `fluids`, and every `virtual-signal` prototype by the rules of `fluid_place` (hidden and parameters left out), whose missing subgroup is `virtual-signal`; their `name` is the key. `signal_icons` holds the icons of **all** items, fluids and virtual signals that have one, hidden ones too, since a blueprint may already use one. The game's picker also has tabs for enemies, environment and others; those come later.
2. **Words:** `virtual-signal` joins the kinds in `ensure_words`. A cached words file without that kind is made again: `cached_words_readable` also asks for it.
3. **Picker:** `Source::Signals` (index 3), with `signal_icons`, `signals`, and the shape of `Items`. Every array over the sources grows to four.
4. **Commands** (`protocol/src/lib.rs`), wire forms as in BW0:
   - `BlueprintOpen { q: u32, slot: i32 }` (`bp_open`);
   - `BlueprintSave { q: u32, slot: i32, copy: bool, state: BlueprintState }` (`bp_save`; `copy` is `to: -1`);
   - `BlueprintDelete { slot: i32 }` (`bp_del`);
   - `BlueprintInto { slot: i32, area: [f64; 4] }` (`copy` with `cut: 0`, `bp: 1`, `to: slot`).
   - `BlueprintState { name: String, text: String, icons: Vec<BlueprintIcon>, grid: Option<BlueprintGrid>, removed: Vec<u32>, removed_tiles: Vec<u32> }`; `BlueprintIcon { index: u32, kind: String, name: String, quality: String }` ("normal" isn't sent); `BlueprintGrid { size: [i32; 2], absolute: bool, position: Option<[i32; 2]> }`. The two removed lists are sorted and sent as ranges `[a, b, ...]` by a small `pub fn ranges(numbers: &[u32]) -> Vec<u32>` (no duplicates).
   - Each gets its line in `area::command_line`.
5. **Messages** (`messages.rs`):
   - `ServerMsg::BlueprintInfo(BlueprintInfo)` from `bpw`: `q`, `slot`, `missing: bool` (`no`), `name`, `text`, `icons`, `grid`, `entity_items: Vec<(u32, String, u32)>` (`pl`), `tile_items: Vec<(String, String, u32)>` (`tpl`), `modules: Vec<(u32, String, u32, String)>` (`mods`), `cut: bool`;
   - `ServerMsg::BlueprintOk(BlueprintOk)` from `bp_ok`: `q`, `slot`, `refused: bool` (`no`), `new: bool`;
   - `Clip` gets `numbers: Vec<u32>` (`en`) and `tile_numbers: Vec<u32>` (`tn`), empty when missing; `area::gather` joins the parts' lists as it joins the rows.
   - An empty Lua table arrives as `[]` or `{}`: both read as empty, as for the other lists.
   - `game.rs` logs the two new messages with `log::debug!` and drops them until BW2.

Tests: `signals` and `signal_icons` from a small dump with an item and a fluid of the same name, a hidden virtual signal and one without a subgroup; the key and its parts; the wire form of each command, with and without a grid, name and quality; `ranges` of `[]`, `[3]`, `[1, 2, 3, 7, 9, 10]`; each message read, `no` and the missing fields too; numbers joined over two parts.

**Acceptance:** `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`.

## BW2: the window without its preview

Two commits: **BW2a**, a new `client/crates/app/src/blueprint_window.rs` with the state, the places, the rules and their tests (pure, as `group.rs` is; only `mod blueprint_window;` in `main.rs`, with an `allow(dead_code)` that BW2b takes out); **BW2b**, drawing and wiring. BW2b gets its own points when BW2a is reviewed; what it must do is under "For BW2b".

### Places

Interface pixels from the window's top left, measured at scale 1. The window is 805 by 668 with one row of components and no filters, in the middle of the screen.

| part | place |
|---|---|
| title | x 12, middle y 19; close button as in the other windows |
| left panel | `[12, 39, 432, 573]`, right panel `[456, 39, 338, 573]` |
| panel headers | 36 high, at the panels' tops |
| name | x 24, middle y 57, as wide as its text (`name_w`, at most so that the pencil ends 4 before the first header button); the pencil `[24 + name_w + 4, 49, 16, 16]` |
| name field (editing) | `[16, 44, 200, 27]`, the pencil `[220, 49, 16, 16]` |
| header buttons | 28 by 28, tops at y 43, the last one's left at x 412, each 32 further left: for one in a slot new contents, copy, upgrade, parametrise, export, delete (from x 252); for a new one upgrade, parametrise, export (from x 348) |
| sections | x 16, 424 wide: Icon y 81 to 185, Description 193 to 353, Snap to grid 361 to 517, Components from 525, 83 high with one row |
| Icon | label x 28, middle y 98; the big picture `[28, 112, 64, 64]`; four slots of 40 from `[100, 123]` |
| Description | label middle y 210; the field `[28, 224, 400, 120]` |
| Components | label middle y 542; slots of 40, ten in a row, from `[28, 555]` |
| Filters | a section 8 under the components, `41 + 24 * kinds` high: label middle 17 under its top; a tick box 14 by 14 for each kind it has, in the order modules, entities, floors, at x 28, the k-th's (from 0) middle `41 + 24 * k` under its top |
| green button | `[793 - button_w, 624, button_w, 32]`, `button_w` measured from its word by the drawing |
| big picture's icons | one: `[37, 121, 46, 46]` (measured: 1.40 to 1.44 times the icon in its slot); two to four: 32 by 32 at `[28, 112]`, `[60, 112]`, `[28, 144]`, `[60, 144]`, in the order of their index |
| confirmation | a window of 310 by 132 in the middle of the screen; panel `[12, 39, 286, 37]`, "Back" `[12, 88, 112, 32]`, "Discard changes" `[140, 88, 158, 32]` |

Each further row of components makes the components' section, both panels and the window 40 higher, and moves the green button down; the filters' section adds its height and 8. `place(screen: (u32, u32), ui_scale: f64) -> ([f64; 4], f64)` gives the rectangle and the scale `min(ui_scale, screen_w / 805, screen_h / h)`, in the middle of the whole screen, x and y rounded down: at 1856 by 1016 and scale 1, 525, 174 with one row. All other places take what `place` gives. (The game's was at y 126, a little higher; it isn't worth a rule.)

### BW2a: state and rules

`pub struct Open` holds: `slot: i32` (-1 a new one, else the main slot), `keep: bool` (a new one that is kept), `info: BlueprintInfo` (its `q` is also the save's), `clip: Clip` (with its numbers), `start: BlueprintState` (as it was read) and `state: BlueprintState`; `name: TextField`, `text: TextField`; `focus: Option<Field>` (`Name`, `Text`; renaming is `focus == Some(Name)`); `asking: bool` (the confirmation is up); `waiting: bool` (a save is sent); `components: Vec<Component>` (made once by `new`, counts worked out when asked); `name_w`, `button_w` (interface pixels, set by the drawing).

- `Open::new(keep, info, clip, items: &[Recipe], qualities: &[QualityInfo])`: `items` is the sorted `picker::Items::list()` of `Source::Items`. `state` from `info` with its icons sorted by index, nothing removed. `is_new()` is `slot == -1`.
- **Components:** `Component { item, quality, total }`; every row of `clip.entities` gives its prototype's item and count from `entity_items` with the row's quality (`None` is `normal`), every floor its `tile_items` as `normal`, every row of `modules` its own; the same item and quality added up. Order: `total`, the highest first; then the place in `items` (not in it: last, by name); then the quality's level. `count(&self, k) -> u32` is the same sum without what is removed; a module row counts only while its entity isn't removed.
- `remove(&mut self, k)`: every entity whose prototype's item and own quality it is goes into `state.removed`, every floor of it into `removed_tiles`; `restore(k)` takes them out again. Both lists stay sorted and without doubles. A component that is only modules: a log line, nothing else.
- `remove_entity(number)`, `restore_entity(number)`, `remove_tile`, `restore_tile`, for BW3.
- **Filters:** `kinds(&self) -> Vec<Kind>` (`Modules`, `Entities`, `Tiles`), those it has; the section is there when it has modules or floors. A kind is on when nothing of it is removed (worked out, not stored); a click on one that is on removes all of the kind, on one that is off restores all. `Modules` is always on and a click does nothing yet.
- **Icons:** `set_icon(index: u32 (1 to 4), Option<BlueprintIcon>)` keeps `state.icons` sorted by index. `big_icons(&self) -> Vec<([f64; 4], &BlueprintIcon)>` by the table.
- `changed(&self) -> bool`: `state`, with the fields' text put in, differs from `start`.
- **`enum Outcome { Nothing, Close(Option<Command>), Send(Command), NewContents(Command), NoIcon, OpenPicker(u32) }`.** `Close` closes the window after sending what it holds; `NewContents` too, and the caller then takes the blueprint tool for that slot; `NoIcon` shows the refusal.
  - `confirm()` (the green button, and E): `Nothing` when a field has the keyboard and it came from E (`confirm(from_key: bool)`); `NoIcon` without an icon; else `Send(BlueprintSave { copy: false })` and `waiting`.
  - `ok(&mut self, &BlueprintOk) -> Outcome`: for its own `q` while `waiting`: `refused` ends the waiting, else `Close(None)`.
  - `close()` (the close button, "Discard changes"): `Close(Some(BlueprintDelete { slot: -1 }))` for a new one, else `Close(None)`. While `waiting` always `Close(None)`: the save is on its way.
  - `escape()`: with `asking` it goes back; else with a focus it leaves the field; else as `close()` when nothing changed; else `asking`.
  - `enter()`: ends the renaming; in the description nothing.
  - Copy: `Close(Some(BlueprintSave { copy: true }))`. New contents: `NewContents(BlueprintSave { copy: false })`. Both `NoIcon` without an icon, and the window stays. Delete: `Close(Some(BlueprintDelete { slot }))`. Export, upgrade, parametrise: `Nothing`.
  - An icon slot: left `OpenPicker(index)`, right empties it. The pencil or a left click on the name starts the renaming, the text selected.
  - While `waiting`, everything but the close button is `Nothing`, keys and typing too. While `asking`, everything but its two buttons and Escape is `Nothing`.
- A press anywhere but in the field that has the keyboard ends its focus first, then does its own work. A press outside the window does nothing else.
- **Text fields:** the name 200 bytes, the description 500, both `Allowed::Any`. The description is one line for now (`TextField` has no line breaks); one that has breaks is kept as it is unless it is typed in.
- `hit(point, screen, ui_scale) -> Option<Hit>`, `press(point, button, screen, ui_scale) -> Outcome`, `typed(text) -> bool`, `backspace() -> bool`.

Tests: `place` with one and two rows, with filters, and on a screen too small; the parts' places from the table; components with two qualities, a floor and modules, their order and counts; remove and restore, a removed entity's modules; an icon removed and set again leaves `changed()` false; the whole state in the save's command after a rename, an icon and a removed component; `NoIcon` for confirm, copy and new contents; every branch of `escape`; waiting and asking block the rest; closing a new one, before and during the waiting; a press elsewhere ends the renaming.

### BW2b: opening, input, closing (`area.rs`, `game.rs`, `main.rs`, `input_script.rs`)

One commit. The window works, though nothing of it is drawn yet (BW2c). `blueprint_window::Open` stays as BW2a has it.

**The hand (`AreaHand`), pure and tested there.** Two new fields: `window: bool` (the blueprint made by the last drag opens the window first) and `into: Option<i32>` (a drag fills that main slot). Both go in `put_away`.

1. `release`: the blueprint tool with `into == Some(slot)` gives `BlueprintInto { slot, area }` and leaves the hand as it is (an area with nothing changes nothing, and the next drag tries again). Without `into`, as now, and `window` is true for a plain drag, false with Shift. The copy tool with a Shift drag: the hand becomes `Held::Tool(Tool::Blueprint)`, slot -1, `keep` false, `window` true, and the command is `BlueprintNew { area, keep: false }`. `press` therefore also begins a Shift drag for `Tool::Copy`.
2. `press`: the blueprint tool begins a drag when its slot is 0 **or** `into` is set.
3. `answer`: a whole clip with `numbers` or `tile_numbers` is the window's: it goes to `window_clip: Option<Clip>` and changes nothing else. This comes first, before the slot is compared. An **empty** clip for a slot above 0 that the hand holds as the blueprint tool sets `into = Some(slot)`. A clip with contents for slot -1 while `window` is set isn't held: `window` becomes false, `ask: Option<i32>` becomes `Some(-1)`, and `print` stays None. An empty one for -1 clears `window` as well.
4. `forget()`: as `put_away`, without its command (the bridge has thrown the blueprint away itself).
5. `begin_into(slot)`: the hand holds `Tool::Blueprint` with slot 0 and `into = Some(slot)`; what it held before is put away and its command returned.
6. `begin_copy()`: the hand holds `Tool::Blueprint` with slot -1, `keep` true, `window` false, so that the copy's clip is taken as `Held::Blueprint` by `answer`; what it held before is put away and its command returned.

**`Game`:** `blueprint_info: Option<Box<BlueprintInfo>>` and `blueprint_oks: Vec<BlueprintOk>` in place of the two log lines (keep `log::debug!`). `Welcome` and `Dead` clear both, and the hand's `window_clip` and `ask`.

**`App`:** `blueprint: Option<blueprint_window::Open>`, `blueprint_ask: Option<BlueprintAsk { q: u32, slot: i32, keep: bool }>` (the last request sent), a request counter that starts at 1, `blueprint_back: bool`. All below in a new `blueprint_frame(&mut self)`, called beside `dialogs_frame`:

1. `game.area.ask.take()` sends `BlueprintOpen` for that slot (`keep` from the hand).
2. Each `blueprint_oks`: `new` with a slot above 0: when it is the hand's `into`, `into` is cleared (a tool with slot 0 is put away), and `BlueprintOpen` is sent for the slot. Without `new`, the open window's `ok` decides (see "Outcomes"). `refused` with no window open while the hand waits for a copy (`Tool::Blueprint`, slot -1, no `print`): `forget()`.
3. When `blueprint_info` has the `q` asked for: `missing` drops the request (and with slot -1 `forget()`); with neither `entity_items` nor `tile_items` the blueprint is empty and the request is dropped too, with a debug line (its clip has no numbers and would never count as the window's; what the game shows there isn't measured); else, once `window_clip` with the same slot is there too, both are taken and the window opens: `Open::new(..)`. A clip of another slot is dropped. A `q` that isn't the one asked for is dropped.
4. **At opening:** `blueprint_back = self.inventory.is_open()`; the character's window is closed (`close_window`), a chest's or vehicle's too (`close_chest`, and `blueprint_back` is then false), an open picker, request or group dialog goes. A log line: `blueprint window: slot N "NAME", ITEM xCOUNT, ITEM xCOUNT`, with ` (QUALITY)` after an item that isn't normal, in the components' order.
5. The window goes without a command when the player is dead or the session is new. A log line `blueprint window: closed` whenever it goes, by any way.

**Asking for a blueprint in a slot:** in `window_slot`, before `inventory::click`: a right click, no modifier, on a `Role::Main` slot with an item whose `planners` kind is the blueprint, with an empty hand (`game.hand.item` None and `game.area.held` None): `BlueprintOpen` for the slot, and nothing else happens. The kind comes from `BuildDb::planners`, as in `Game::planner_slot`; give it a small shared function. Main slots only: a blueprint in a chest's slot keeps today's right click.

**Input.** `dialog_open`, `dialog_typing` and the others get the blueprint window as a third dialog, asked first. In `dialog_take`, while it is open:
- With the signal picker open, `picker_input(input, mods)` has everything.
- Mouse: `open.press(..)`. Wheel: nothing.
- Escape: `open.escape()`. Enter: `open.enter()`. The open-character key: `open.confirm(true)`; `dialog_typed` leaves that key alone only while no field has the focus.
- `window_covers()` is true while the window is open, so that the world has neither the mouse nor held actions.

**Outcomes** (one function, `blueprint_outcome(outcome, back: bool)`; `back` is false only for a press on the window's own close button, true for all others):
- `Nothing`: stays. `Send(c)`: sent, stays (waiting). `NoIcon`: `self.notice` at the cursor with `[gui] blueprint-icons-empty-error`, stays.
- `Close(c)`: the command is sent, the window goes. For a new blueprint (slot -1) closed with `BlueprintDelete`: `area.forget()`. With `BlueprintSave { copy: true }`: `begin_copy()` first (its command sent before the save). Before `begin_copy` and `begin_into` an item in the hand goes home, as the tool keys do it (`game.hand.clear()`, `cancel_hand_wait()`): with a planner item from a slot in the hand `slot_rule` would take that one again in the next frame. Then, if `back && blueprint_back`, the character's window opens again.
- `ok` that closes: the same end with `back` true; when the hand holds the blueprint tool with that slot above 0, `BlueprintLook { slot }` is sent so that the blueprint comes into the hand.
- `Close(None)` from the close button, Escape or "Discard changes" while the hand holds the blueprint tool with the window's slot above 0: `BlueprintLook { slot }` too (the bridge has written the contents already). Never after a delete.
- `NewContents(c)`: sent, the window goes, `begin_into(slot)`; the character's window stays closed.
- `OpenPicker(index)`: `self.picker = Some(picker::Open::new(Source::Signals, 0, index, chosen key, items))` without a quality bar.

**The picker for signals:** it hangs on the blueprint window, not on a chest's. Where `picker_frame`, `picker_slot`, `picker_chosen`, `picker_taken` and `picker_click` ask the chest's settings, `Source::Signals` asks the open window: it stays while the window is open; its slot is the icon slot's rectangle; chosen is that icon's `signal_key`; none are taken; a choice calls `set_icon(index, Some(BlueprintIcon { index, kind, name, quality: "normal" }))` by `signal_parts` and closes the picker. Its title is `[gui] select-signal`. A quality other than normal can't be chosen yet: a `TODO` line.

**Script steps** (`input_script.rs`, spot steps as `group_field` is: they move the mouse, a `click` step then presses): `{"blueprint": "PART"}` with PART `name`, `pencil`, `text`, `icon N` (1 to 4), `component N` (1 first), `filter N`, `new-contents`, `copy`, `delete`, `confirm`, `close`, `back`, `discard`. A part that isn't there is a `script: error`. The existing `pick` step also works in the signal picker, with the key (`virtual/signal-A`).

`blueprint_window.rs`'s module-wide `allow(dead_code)` goes; what only BW2c or BW3 will call (`big_icons`, `remove_entity` and its like) gets its own `#[allow(dead_code)]` with that step's name.

**Tests:** `AreaHand`: each point above (a plain drag, a Shift drag, Shift with the copy tool, an empty slot filled, an empty area with `into`, a clip with numbers, `forget`, `begin_into`, `begin_copy`); `slot_rule` with `into` (slot 0 isn't put away); the script steps parsed. What `App` does is put into pure functions where that is easy (which window comes back; whether a right click asks).

**Acceptance:** `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`.

### BW2c: drawing (`blueprint_window.rs`, `main.rs`, `logistics.rs`)

One commit. `pub fn draw(...)` in `blueprint_window.rs` in the manner of `group::draw`, into its own `blueprint_quads: Vec<UiQuad>`, which stand **before** `picker_window.quads()` in the list of quads, so that the signal picker is above it. The confirmation goes into the same list, last. The list is made again each frame while the window is open; `changed` is set when it holds something or did in the frame before, as `dialog_was` does, or a closed window would stay on the screen. Every place is from "Places".

- **Frame:** `inventory::frame` with the two panels; the title `[gui-blueprint] existing-blueprint` or `new-blueprint`; `close_button`. The preview's panel below its header has a plain dark ground, 0.12 grey. Nothing else is in it until BW3.
- **Headers:** the name (when empty `unnamed-blueprint` between `<` and `>`) in `heading-2`'s font or, when there is none, the dialogs' own title font at 15; the pencil with `rename_icon` as the group dialog's or sections' pencil. While renaming the field (`gui.fields["search_popup_textfield"]`, as `group.rs` has it; the description's too). At the right panel `[gui] blueprint-preview`, and 12 after it `blueprint-preview-hint-generic` in `default`: `__CONTROL_LEFT_CLICK__` and `__CONTROL_RIGHT_CLICK__` become `[control-keys] mouse-button-1` and `mouse-button-2`, drawn in light blue (0.5, 0.81, 0.94), the rest in white. A pure function splits the text into runs `(text, is_control)`; an unknown `__...__` stays as it is.
- **Header buttons:** style and sprite: new contents `tool_button_blue`, `reassign`; copy `tool_button`, `copy`; upgrade `tool_button_green`, `upgrade_blueprint`; parametrise `tool_button_green`, `parametrise`; export `tool_button`, `export`; delete `tool_button_red`, `trash`. A picture of 20 pixels in the middle. Upgrade, parametrise and export do nothing yet: drawn with the `disabled` look when the style has one.
- **Sections:** boxes with the `deep_frame_in_shallow_frame` look; labels in the bold font and the title colour. "Snap to grid" has its label only until BW4 (`[gui-blueprint]`, look the key up).
- **Icon:** the blueprint item's own icon at 64, the `big_icons` over it; four slots with the `inventory_slot` look, the hovered one lit, the icons in them by `signal_icons`.
- **Description:** the text field's look; the text by `Ui::wrap` to the field's width less 16, as many lines as fit; while typing, the cursor after the last one.
- **Components:** the rows of ten slots, empty ones too; `item_in_slot` with `count` and the quality; one with `count` 0 has the `red_slot_button` look and shows "0": `item_in_slot` draws no figure for 0, so `ui::count_text` is called for it at the same place; the faint icon `item_in_slot` gives for 0 is right.
- **Filters:** the tick boxes with `[gui] blueprint-include-modules`, `-entities`, `-tiles`; the private `checkbox` of `logistics.rs` becomes `pub(crate)` and is used, no fourth copy.
- **Green button:** `confirm_button` (`confirm_button_without_tooltip` is as good), text `create-blueprint` or `commit-blueprint` in its style's font; its width is the text's plus 36, given to `button_w`; `disabled` while waiting. `name_w` is measured likewise, each frame, before the drawing.
- **Confirmation:** a frame; `[gui] confirmation`; the text (section-less) `generic-unconfirmed-changes` in its panel; `back_button` with `[gui] cancel`, `red_confirm_button` with the section-less `discard-changes`.
- **Tooltips:** `tooltip_target` asks the blueprint window before its checks of the hand's item and of `dialog_open()`: with the signal picker open it gives `picker_target(mouse)`, else the window's own: the header buttons `[gui]` `reassign-blueprint`, `copy-this`, `upgrade-blueprint-tooltip`, `parametrise-blueprint-tooltip`, `export-to-string`, `destroy-blueprint` as `Subject::Text`; a component as `Subject::Item`. The labels' info signs come later.
- While the window is open nothing hangs at the cursor: neither `shown` (the hand's item) nor `tool_shown` (the area tool).

- **Script step (`script_blueprint`), found in the first run in the game:** `back` and `discard` are places in the confirmation, so they go through `confirm_place`, not through `open.window`; as it is, the mouse lands beside the button.
- In that run `confirm` missed as well, because `button_w` is 0 until this step sets it. Give `name_w` and `button_w` in `blueprint_frame` at opening too, so that a click before the first drawn frame counts.

**Tests:** the runs of a hint with both placeholders, with none, with an unknown one; the lines of a description; everything else is seen in the pictures.

## BW3: the preview

Measured (see "Measured"): the blueprint's things in their own colours in the middle of the right panel, on the dark ground that fills the panel from edge to edge under the header; what is taken out is drawn as a placed ghost (blue, see-through, with the edge wobble: the placed ghosts' own look, not a tint of its own); the hovered thing has the yellow selection box; a right click takes a thing out, a left click brings it back; zoom 2 (64 interface pixels a tile) at most, and one tile of margin on each side of a larger one (30 by 30 filled the height with 32 tiles).

Not in this step: the window growing for a large blueprint (the panel keeps its 338 pixels; follow-up), the grid's frame (BW4), shadows, quality marks and Alt icons in the preview, wires, the fluid flow arrows, animation (every picture stands still at frame 0).

### BW3a: a world picture inside the interface (`render` crate)

- `pub struct Panel { pub after: usize, pub rect: [f32; 4], pub centre: DVec2, pub pixels_per_tile: f64 }` in `lib.rs`: `after` is how many of the interface's quads are drawn before it, `rect` is `[x, y, w, h]` in window pixels, `centre` the world place in the rectangle's middle.
- `Renderer::set_panel(&mut self, panel: Option<Panel>, sprites: Vec<SpriteInstance>)` keeps both until the next call. None drops the sprites.
- Drawing, in `encode`, where the interface is drawn now: with a panel, the quads `0..after` (clamped to the count), then the panel's sprites in one pass over the frame's non-sRGB view, with `SpritePass::draw`, then the rest of the quads. Without a panel, exactly as now (one draw).
- The camera for the panel has its own uniform buffer and bind group (the same layout). It keeps the whole window as its viewport; a pure function `panel_camera(panel: &Panel, size: (u32, u32)) -> DVec2` gives the shifted centre: `centre - (rect middle - window middle) / pixels_per_tile`. The uniform is filled from it the way `encode` fills the frame's (one shared helper, no copy; `ticks` is the frame's).
- The clip is `set_scissor_rect`, from a pure function `panel_scissor(rect: [f32; 4], size: (u32, u32)) -> Option<[u32; 4]>` (`[x, y, w, h]`): the left, top, right and bottom edges each rounded, then clamped to the window; None (nothing is drawn) when it is empty.
- `SpritePass` has one instance buffer, so `prepare` gets the frame's sprites followed by the panel's. The runs (`light_start` and the others) are worked out from the frame's sprites only, as now; the panel's range starts at their length. Without a panel nothing is copied.
- `UiPass::draw` gets the range of quads to draw; its uniform is written once a frame.

Tests: `panel_camera` (rectangle in the middle of the window: the same centre; 64 pixels right of it at 64 pixels a tile: one tile less in x), `panel_scissor` (inside, over the edge, wholly outside). A test with `#[ignore = "needs a GPU"]` like the crate's present ones (run it: `cargo test -p unleashed-render -- --ignored --test-threads=1`, or the crate's own name if it differs): a panel over a part of a small window with one sprite larger than the panel changes pixels inside the rectangle only, and a quad after the panel lies over the sprite.

### BW3b: the blueprint's things in it (`app` crate)

**Pure part, `blueprint_window.rs`:**

- `preview_rect(&self) -> [f64; 4]`: the dark ground's rectangle, in interface pixels, the same function `draw` uses for the ground. It fills the right panel from edge to edge under the header, inside the panel's thin border (`PANEL_BORDER`, one interface pixel: a guess, to check against the game). When a language's hint wraps below the header, the preview may cover it, accepted.
- `preview_scale(size: [u32; 2], rect: [f64; 4]) -> f64`: interface pixels a tile, `min(64, w / (size x + 2), h / (size y + 2))`. A size of 0 counts as 1.
- `Part` becomes `pub`. `pub struct PreviewThing { pub part: Part, pub number: u32, pub sel: [f64; 4] }`, and `Open::things: Vec<PreviewThing>`, empty until it is set at opening. `number` is the entity's number (`clip.numbers`) or the floor's place (`clip.tile_numbers`); `sel` is the box in tiles from the copy's middle. An entity or floor without an entry in the numbers is left out.
- `thing_at(&self, at: [f64; 2]) -> Option<usize>` (tiles from the middle): entities before floors; among several boxes with the place in them the one whose middle is nearest, and of equal ones the later in the list.
- `Hit::Preview(Option<usize>)`: a place on the ground, with the thing under it: `hit` works out the tiles as `(p - the middle of preview_rect) / preview_scale(clip.size, preview_rect)`, both in interface pixels. `press`: right takes it out, left brings it back (`remove_entity` and its three relatives; their `allow(dead_code)` go); None, or while a save is on its way: nothing. The components' counts follow by themselves, as they are worked out from `state`.

**Scene, `game.rs`:**

- A free `pub(crate) fn blueprint_things(world: &World, clip: &Clip) -> Vec<PreviewThing>`: for each entity whose prototype is known, `highlight::selection_at(proto.selection, e.dir, place)`; for each floor `[x/256 - 0.5, y/256 - 0.5, x/256 + 0.5, y/256 + 0.5]` (a floor's place is its tile's middle). Places in tiles from the middle.
- `blueprint_scene(&mut self, open: &blueprint_window::Open, hovered: Option<usize>) -> Vec<SpriteInstance>`:
  - `spot = area::snap([0.0, 0.0], clip.size)`: the middle of an odd copy lies in the middle of a tile, so that the floors come out on whole tiles. The panel's `centre` is this `spot`, and places from the middle are places in the scene less `spot`.
  - The joins are the copy's own: `join_copy` with a `Nearby` that holds nothing (add `Nearby::empty()`), and `add_copy_belts` into a `Belts::default()` of its own. The world's entities never count. What `copy_pieces` and this share becomes `fn copy_joins(world: &World, db: &GraphicsDb, near: &Nearby, entities: Vec<(usize, ClipEntity)>, spot: [f64; 2]) -> (Vec<(usize, ClipEntity)>, Vec<Entity>, Joints)`: it leaves out the entities `build_of` doesn't know, makes the world entities (`copy_entity`) and calls `join_copy`. The `usize` is the entity's place in the clip, so that its number is still known. The entities go through `area::turned(clip, 0, false, ...)` first, as the held copy's do.
  - Each entity through `place_held_entity`'s drawing, `animated: false`, no mark, on the things' own layers and not on the preview's (`RenderLayer::AirObject`): a new field `own_layers: bool` on `PreviewLook`, false for all present callers. With it set, in `place_held_entity`: `tinted` gets None for the layer; `place_under_cap` gets `!look.own_layers` for its last flag (`preview`); the loop that sets `key.1 = RenderLayer::AirObject` is skipped; and no fluid flow arrows are drawn (the covers stay): `Graphics::place` must be told so by a value beside `Fluid::Preview`'s `mirror`, not by a name. A further field `ghost: bool` (false for all present callers): a thing taken out is drawn as a placed ghost, with `tints.ghost` as its tint and `Placed { ghost: true, .. }`, and for splitters and undergrounds `place_under_cap(.., Some(tints.ghost), true, false, ..)`, as the world's ghosts are drawn; `preview_flags` keeps `SPRITE_GHOST_PLACED`. A thing that is not taken out has `[1.0; 4]`. A floor taken out keeps the preview tints' `ignorable`, as the world draws no ghost floors and has no floor-ghost tint.
  - Floors with `place_floor_tile` on the tile `floor(spot + (x, y) / 256)`, tinted the same way.
  - The hovered thing's box with `place_cursor_box_kind(BoxKind::Regular, ...)`.
  - Sorted by key as the frame's sprites are; then every sprite with `SPRITE_SHADOW` or `SPRITE_LIGHT` is left out, and `SPRITE_GHOST` and `SPRITE_DISPLAY` are taken off the rest. This filter is a small pure function with a test.
- It writes to a list of its own, not `self.sorted`.

**`main.rs`:** `open.things = blueprint_things(...)` right after `blueprint_window::Open::new` where the answer opens the window. `hovered` is the `i` of `Hit::Preview(Some(i))` under the cursor, None while the signal picker is open. The call to `blueprint_scene` stands beside `set_ui`, not inside the block that borrows the game's gui data and words. While the window is open, each frame sets the panel: `after` is the number of quads up to and with `blueprint_quads` in the order of the quads list (so the picker, tooltip and held item lie over it), the rectangle and the scale through `place`'s scale; with the confirmation dialog open, and with the window closed, the panel is None. The confirmation is part of `blueprint_quads`, so it would lie under the preview otherwise.
The cursor over the preview has no tooltip.
Script step `{"blueprint": "thing N"}`: the mouse goes to the middle of `things[N - 1]` (1 based) in the preview, as the other parts' steps do.

Tests: `preview_scale` with a ground of 336 by 536 (3 by 3: 64; 30 by 30: 336 / 32), `thing_at` (entity over floor, the nearer of two, none), `press` on the preview for an entity and a floor with the component's count before and after, nothing while waiting; `blueprint_things` with an odd and an even copy; `copy_joins` with `Nearby::empty()` where the world has a pipe next to the copy's: no join, and the clip indices stay right when an unknown entity is left out.

Files: `render/src/lib.rs`, `ui_pass.rs`, `sprite_pass.rs` (BW3a); `app/src/blueprint_window.rs`, `game.rs`, `graphics.rs` (the arrows), `placement.rs` (`Nearby::empty()`: size `[1, 1]`, one empty cell), `input_script.rs` (the `thing N` spot beside the other parts', its name and its error text), `main.rs` (BW3b). Two commits, one for each part.

Acceptance: `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`, and the GPU tests of the render crate above.

Checks after it (mine): new cases that take one inserter out in the preview and bring it back, and the picture beside the game's.

## BW2d: two looks the first pictures showed wrong

1. **Section boxes.** In the game a section has no ground of its own: it is `bordered_frame`, whose `graphical_set` is empty and whose `border` is a set of 8 by 8 pieces (`top_left_coner` (the game's spelling), `top_right_corner`, `bottom_left_corner`, `bottom_right_corner`) and lines (`horizontal_line` 1 by 8, `vertical_line` 8 by 1). The light panel shows through it.
   - Style loader (`assets/src/gui.rs`): a frame's `border`, when it is a table with these pieces, becomes the look's nine parts without a middle: the corners, the horizontal line above and below, the vertical line left and right. A frame with a `graphical_set` that draws something is read as now.
   - `section_box` uses `bordered_frame`. `deep_frame_in_shallow_frame` stays only behind slots: the four icon slots, and the rows of components (both strips are exactly as large as their slots).
   - Test: a made-up style with a border gives the eight parts and no middle.
2. **The green button's point.** `confirm_button`'s set has a `right` part 32 wide that is the arrow's point, `left_top`, `left`, `left_bottom` pieces, a `center`, and no right corners. Read and draw it so that the point stands at the right end, as wide as its part scaled to the button's height, and the middle stretches between. The other `arrow_forward` buttons get the same by their set's shape, never by name.
   - Test: a made-up set of this shape gives the point at the right end.

Files: `assets/src/gui.rs`, `app/src/ui.rs` (if the drawing needs it), `app/src/blueprint_window.rs`. Acceptance: fmt, clippy without warnings, `cargo test --workspace`.

## BW4: snap to grid

Four commits, in this order: **BW4a** the bridge; **BW4b** placing (client); **BW4c** the window (client) in two: first the form's state, its rules and the protocol's `shift` with their tests, then drawing, the preview's view, input and the script parts.

### Measured for it

In the game, with a chest at (0.5, 0.5) and one at (2.5, 1.5) in the blueprint's own coordinates, and grids of 4 by 3, 6 by 6, 2 by 3 and 1 by 1. The grid's frame in the blueprint's coordinates is always `[0, 0, w, h]`: its top left is the blueprint's **origin**. "Spot" is where the middle of the contents goes, as `area::snap` gives it.

- **Absolute:** the frame covers one cell of a world grid. Its top left is, on each axis, `floor((cursor - pos) / size) * size + pos`, with `pos` the `blueprint_position_relative_to_grid`. For a turned copy `size` is the turned one (swapped for east and west); `pos` is **never** turned or flipped. The contents stand in the frame turned and flipped with it. A drag places once for each cell the cursor comes into.
- **Relative:** the first one is placed as without a grid. While the button is held the next ones stand at `first + k * size` on each axis, where `k = floor((cursor - cell) / size)` and `cell = floor(first) - size div 2` (whole tiles, `div` rounding down, `size` turned).
- **The held copy** follows the same rule. With an absolute grid the frame is drawn round the cell too, with a relative one nothing is drawn. There is no flag in the world.
- `build_blueprint` snaps by itself when the blueprint has an absolute grid. We don't use that: a flipped copy is a stack of its own without a grid, so the client works out the spot and the bridge places exactly there.
- **The window:** ticking "Snap to grid" gives the contents' size, grid position 0, 0 and "Absolute", whose X, Y are the contents' top left in the blueprint's coordinates modulo the size (never negative). "Relative" empties and darkens the absolute X, Y. Unticked: all fields are empty and dark, the words at half strength, neither radio button chosen.
- **Grid position** X, Y is the frame's top left, seen from the contents' top left. Saving moves the contents so that the frame's top left is the origin: with grid position 1, 0 the things' coordinates go down by 1 in x. Changing it doesn't change the absolute X, Y.
- **Fields** take effect while typing. A width of 0 is taken, and saving is then refused with "0 is an invalid snap to grid value." at the cursor.
- **Shift + left click** in the preview puts the frame's middle tile on the clicked tile.
- **The preview** fits the contents and the frame together, their common rectangle in the middle.

### BW4a: the bridge

1. `send_clip` (`ui_actions.lua`), first part only, when it has a size: `o = [world.fixed(-cx), world.fixed(-cy)]`, the blueprint's origin seen from the middle of its contents; and for a blueprint with a grid (`bp.blueprint_snap_to_grid` not nil) `snap`, `abs`, `pos` as `grid_state` in `planners.lua` gives them. `planners.lua` requires `ui_actions`, so hand `grid_state` over as `ui_actions.build_mode` is.
2. `M.place` (`history.lua`): when `bp` has a grid, it is placed from a copy without one: `scratch()`, `set_stack(bp)`, `blueprint_snap_to_grid = nil`; the copy is what is built **and** what is exported for undo, and it is cleared at the end. A `bp` without a grid is used as it is (it may be the scratch stack itself). Read the grid in a `pcall` helper, as `field_of` does.
3. `M.save` (`planners.lua`): an optional `mv = [dx, dy]`, whole tiles. When it isn't 0, 0 every kept entity's and tile's `position` is moved by it, and both lists are written (`set_blueprint_entities(…, false)`, `set_blueprint_tiles`) even when nothing was taken out. A list is written when something was taken out of it (even if it is empty now, as today), or when `mv` isn't 0, 0 and it isn't empty.

Tests in `tests/test_bridge.py` beside the ones for `bp_look` and `bp_save`: the clip's `o`, with and without a grid; a placed blueprint with an absolute grid stands at the sent place and keeps its grid in the slot; `mv` moves entities and tiles and leaves wires alone; no `mv` moves nothing. Extend the fake game only where a call is missing.

### BW4b: placing

- **Protocol:** `Clip` gets `origin: [i64; 2]` (`o`, [0, 0] when missing) and `grid: Option<BlueprintGrid>` (the reading shared with `blueprint_info`). `gather` in `area.rs` keeps the first part's.
- **`area.rs`**, pure (an absolute grid's `position` of None is 0, 0):
  - `fn frame(clip: &Clip, turn: Turn) -> Option<[f64; 4]>`: the grid's rectangle from the middle of the contents, `[x1, y1, x2, y2]` in tiles: `origin / 256` and `+ size`, then flipped (x negated) when `mirror`, then turned as `turn_one` turns places. None without a grid, or with a size below 1.
  - `AreaHand::spot(&self, at: [f64; 2]) -> Option<[f64; 2]>`: without a grid `snap(at, footprint)`. Absolute: the cell's top left by the rule above, less the frame's top left. Relative: `snap` when nothing is being pasted, else the rule above from the first spot. `Pasting` gets `first: [f64; 2]`.
  - `press` and `moved` use it in place of `snap`.
- **`game.rs`:** the held copy is drawn at `self.area.spot(at)`; with an absolute grid the frame is drawn round it (below).
- **The frame's picture** (`graphics.rs`): `BoxKind::Snap`, the dump's `cursor_box.blueprint_snap_rectangle` (its loading beside the other kinds). `place_snap_frame(b, sub, out)` draws the four corners as `place_cursor_box_kind` does, and for each side one dash in the middle of every tile but the first and the last. A dash is a piece of the large corner's picture (the last of `corners`): the pixels `[16, 0, 36, 12]` of its 64 by 64, so 36/64 of a tile long and 12/64 wide, along the inside of the edge, with the rotations of `corner_places`: 0 at the top, π/2 right, π bottom, 3π/2 left. Never use the whole-tile picture here; a side of one tile has the small corners and no dashes. Sort key as the cursor boxes'.

Tests: absolute with `pos` 0, 0 and 1, 0, at the cursors and results below; turned east; flipped; relative steps to the right, to the left and down; a drag gives one command for each cell; no grid as before. The contents are 3 by 2, `origin` [-1.5, -1] (times 256), the grid 4 by 3, and the spot is the first chest's place plus (1, 0.5), unless it says otherwise. In the turned and flipped rows the chests' places are given.

| grid | cursor | first chest at |
|---|---|---|
| absolute 0, 0 | (-200.3, -305.3) | (-203.5, -305.5) |
| absolute 0, 0 | (-196.3, -302.3) | (-199.5, -302.5) |
| absolute 1, 0 | (-199.3, -305.3) | (-202.5, -305.5) |
| absolute 1, 0 | (-198.3, -304.3) | (-198.5, -305.5) |
| absolute 1, 0, turned east | (-200.3, -305.3) | (-200.5, -307.5), second (-201.5, -305.5) |
| absolute 1, 0, turned east | (-197.3, -303.3) | (-197.5, -303.5) |
| absolute 1, 0, flipped | (-198.3, -304.3) | (-195.5, -305.5), second (-197.5, -304.5) |
| relative 6 by 6, pressed at (-203.3, -305.3) | first (-204.5, -305.5); the next when the cursor is at (-200.3, -305.3), not at (-201.3, -305.3) | (-198.5, -305.5) |
| relative 6 by 6, pressed at (-196.3, -305.3) | first (-197.5, -305.5); the next at (-200.3, -305.3), not at (-199.3, -305.3) | (-203.5, -305.5) |
| relative 6 by 6, pressed at (-200.3, -308.3) | first (-201.5, -308.5); the next at (-200.3, -304.3), not at (-200.3, -305.3) | (-201.5, -302.5) |
| relative 2 by 3, pressed at (-203.3, -305.3) | the next at (-202.3, -305.3), then (-200.3, -305.3) | (-202.5, -305.5), (-200.5, -305.5) |

### BW4c: the window

Places, in the window's interface pixels (section `SNAP_SECTION`, as now):

| part | place |
|---|---|
| tick box | `[28, 371, 14, 14]`, its label (the section's title, bold) at x 50, middle y 378 |
| rows' middles | grid size 406, grid position 438, absolute 470, relative 498 |
| rows' words | x 28 for `grid-size` and `grid-position`; radio buttons 12 by 12 at x 29, their words `absolute-snapping`, `relative-snapping` at x 48 |
| fields | 39 by 27: x 300 and x 389, in the middle of their row |
| fields' labels | ending 6 before their field: `width` and `height` with ":" after them, "X:" and "Y:" for the other two rows |

All words are in `[gui-blueprint]`. The font is `default`, the fields' look `textbox`'s (`active` with the keyboard, `disabled` when off), the number at the right, 6 from the edge, with the typing cursor after it while it has the keyboard. The radio button's style is `radiobutton`, read into a `CheckStyle` as `checkbox` is (`gui.radio`), drawn by a function shared with `checkbox`. Words of an off row are at half strength.

- **State.** The window keeps its own `GridForm`: `on`, `absolute`, and six `TextField`s (`w`, `h`, `x`, `y`, `ax`, `ay`), `Allowed::Signed` (new: digits, and "-" only as the first character), at most 5 characters. `Field` gets one variant for each. A field's number is its text's, 0 for "" or "-". `current()` puts them into `BlueprintState`: `grid` with `size` `[w, h]` and, only when absolute, `position` `[ax, ay]` (never `x`, `y`), and the new `shift: [i32; 2]`, sent as `mv` when it isn't 0, 0. With the grid off `grid` is None and `shift` is 0, 0.
- `Open::new` evens the read grid out in both `start` and `state`, so that an untouched window isn't changed: `position` is None when relative, and 0, 0 when absolute without one
- **From the blueprint:** `corner`, the contents' top left in its coordinates, is `-origin / 256 - size / 2`, rounded. With a grid `w`, `h` come from its size, `ax`, `ay` from its position, and `x`, `y` are `-corner`. `shift = -(grid position) - corner`: 0, 0 right after opening, so an untouched window isn't `changed()`.
- **Ticking** sets the values under "Measured". Unticking clears the fields. `ax`, `ay` are then (corner + grid position) modulo the size: the frame's top left, which without rails is the corner's. Choosing "Relative" empties them; choosing "Absolute" again works them out once more in the same way. An axis with a size below 1 gets 0. A click on the radio button already chosen does nothing.
- **Rails** stand on every second tile. `Open` has `pub rails: bool`, false in `new`; `main.rs` sets it beside `open.things`, true when the clip has an entity whose prototype's `kind` `area::rail_flip` knows. Then everything goes in steps of 2: ticking takes a grid position of -1 on an axis whose corner is odd (else 0) and rounds the size, with that tile, up to an even number. (The game's own values here are unmeasured.)
- **Saving, copy and new contents** are refused with a notice, and the window stays, but only while the grid is on; in this order, the width or x before the height or y, with the offending number: a width or height below 1, `invalid-snap-to-grid-value` with the number for `__1__`; with rails an odd size, `snap-to-grid-value-has-to-be-multiple` with 2; with rails an odd `shift`, `grid-position-value-has-to-be-multiple` with 2. The three words stand at the top of the locale, before any section (`words.ui("", key)`). `Outcome::NoIcon` comes first, as now. The new outcome is `Outcome::Refused { key: &'static str, number: i32 }`.
- **Input:** a click on a field gives it the keyboard with its text chosen, as the name's; Tab isn't needed; Enter lets go; Escape lets go as from the other fields. The tick box and its words take clicks from x 28 to 150, a radio button and its words from x 29 to 150, each 18 high about its row's middle. The radio buttons take none while the grid is off, and have their normal look then. While the grid is off, or for `ax`, `ay` while it is relative, a field takes no click.
- **Shift + left click** in the preview with the grid on: the grid position becomes the clicked tile (whole tiles from the contents' top left, `floor(point + clip.size / 2)` with `point` in tiles from their middle) less `size div 2` on each axis. It doesn't bring a thing back. `press` gets the state of Shift.
- **The preview's view:** one function gives the scale and the middle (tiles from the contents' middle) of the common rectangle of contents and frame; `preview_scale` takes that rectangle's size. Every place that now takes `clip.size` and the panel's middle uses it: `hit`, `thing_rect`, `blueprint_panel`. In tiles from the contents' middle, the frame's top left is `-clip.size / 2 + grid position`, and it is `[w, h]` large; with a size below 1 it isn't drawn and doesn't count.
- **Drawn in the preview** over everything: the frame (BW4b's), and the utility sprite `spawn_flag`, one tile wide, its middle at the frame's middle plus (0.27, -0.25).
- **Script parts:** `grid`, `grid-width`, `grid-height`, `grid-x`, `grid-y`, `absolute`, `relative`, `absolute-x`, `absolute-y`.

Tests: an untouched window with a grid, and with one whose corner isn't 0, isn't changed; ticking a 3 by 3 with its corner at (-197, -309) gives 3, 3, 0, 0, absolute 1, 0; grid position 1, 0 gives a `shift` of (196, 309) there; typing, "-" and "" ; relative sends no position; the refusals; a Shift click on the tile (2, -1) of a 3 by 3 gives 1, -2; the rails' rule; the view with contents of 3 by 3, a grid of 5 by 3 at grid position 0, 0 and a ground of 336 by 536: scale 48, middle (1, 0); no grid and an untouched window: not changed; Escape then closes.

### Two small points from the last review (in BW4c's commit)

- `assets/src/gui.rs`, where a frame's `border` is used: also require that the set has no shadow and no glow, as its comment says.
- A test that a taken-out entity's sprites in `blueprint_scene` have the placed ghost's flag and the others' don't, if the existing tests' graphics data allows it; else say so.

Files: bridge `mod/scripts/ui_actions.lua`, `history.lua`, `planners.lua`, `tests/`; client `protocol/src/lib.rs`, `messages.rs`, `assets/src/gui.rs`, `cursor.rs`, `lib.rs`, `app/src/area.rs`, `game.rs`, `graphics.rs`, `blueprint_window.rs`, `logistics.rs` (`checkbox`), `text_field.rs`, `input_script.rs`, `main.rs`.
Acceptance: bridge `tests/test_bridge.py`; client `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`.
Checks after it (mine): cases for an absolute and a relative drag, a flipped one, and saving a grid from the window; pictures beside the game's.
