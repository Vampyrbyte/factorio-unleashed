# The windows of blueprints and planners (phase 4, step 4b-2)

After step 4b-1 (`blueprints.md`): blueprints and planners can be held, placed and dragged. This step gives them their windows. Parts, each with its own commits:

- **4b-2a:** the blueprint's window ("Set up new blueprint", "Blueprint item"): name, icons, description, components, preview, create or save, copy, delete, new contents; snap to grid.
- **4b-2b:** the planners' windows (deconstruction filters, upgrade mappings), and the notes for 4b-2 in `blueprints.md`.
- **Later:** export to string (4c), "Upgrade items and entities", "Parametrise".

## Measured

In the game without mods, hidden, 1856x1016, interface scale 1. Places are in screen pixels, for the layout's proportions.

**The blueprint's window** is 804 wide and 667 high, in the middle of the screen. Title "Set up new blueprint" for a new one (button "Create blueprint", header buttons upgrade, parametrise, export), "Blueprint item" for one in a slot (button "Save blueprint", header buttons new contents, copy, upgrade, parametrise, export, delete).

- **Left panel** (432 wide), from the top: the header with the name (`<Unnamed blueprint>` when it has none) and the pencil, then the header buttons at its right; "Icon" with the blueprint's own picture at 64 pixels and four slots; "Description" with a text field of 400 by 120; "Snap to grid"; "Components" with rows of ten slots, sorted by count and then not by name (12 kinds: 21, 8, 8, then seven each), at least one row. The left panel keeps its width.
- **Right panel** (338 wide): the header "Preview" with "Right-click to remove, Left-click to restore."; below it the picture on a dark ground, in the middle, at zoom 2 for three by three tiles. A large blueprint (30 by 30 tiles) makes the window as high as the screen and the panel 1020 wide, and is drawn at zoom 0.86, about two tiles of margin on each side. Zoom 2 is the most.
- **Name:** the pencil turns the name into a text field; Enter ends it.
- **Icons:** a left click on a slot opens "Select a signal" (items, fluids, virtual signals); a right click empties it. The big picture follows at once. With no icon at all, saving is refused with "Blueprint has to have at least one icon" at the cursor and the window stays.
- **Components:** each item with its count. A right click on one takes all of it out: the count is 0, the slot dark red, the things in the preview blue. A left click brings them back.
- **Preview:** a right click on a thing takes that one out (it goes blue and the count drops by one), a left click brings it back. The hovered one has the yellow selection box.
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

1. **Trains:** `stock_connections` of a locomotive or wagon (a `BlueprintRollingStockConnection`: `stock`, `front`, `back`) also holds entity numbers. `renumbered()` maps all three to the new numbers; a neighbour taken out becomes nil. Test: a belt, a locomotive and a wagon joined, the belt taken out: both still name each other by the new numbers; and the wagon taken out: the locomotive has no neighbour.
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
