# The planners' windows (phase 4, step 4b-2b)

After the blueprint's window (`blueprint-windows.md`, which has the first look at these windows). A right click on a deconstruction or upgrade planner in the inventory opens its window. Branch `auto/planner-windows` in both repos, from `auto/blueprint-windows`.

## Measured

In the game, hidden, 1856x1016, interface scale 1, without mods and with Space Age. Places are screen pixels, for the layout's proportions.

**The frame** is 884 wide and 459 high, in the middle of the screen. Title: the item's name. Left the character's inventory (ten to a row), right the planner's panel: a header with the name and a pencil, and the buttons copy, export, delete. The inventory at the left works as in the character's window: a click takes the stack into the hand and the window stays.

**Edits take effect at once.** There is no confirm button and no question. E, Escape and the close button all close the window, and the character's window is there again. With a picker or dialog open, Escape closes only that.

- **Copy:** a copy is in the hand, the character's window is open. **Delete:** gone at once, the character's window is open.
- **Pencil:** a dialog "Deconstruction tool edit" / "Upgrade tool edit" with name, description, four icons and a green "Confirm". Enter in the name field confirms. Escape drops it. No icon is fine: the tool then shows its filters.

**Deconstruction planner:**

- Tick box "Trees/rocks only". Ticked, both tabs' switch and slots are greyed and take no clicks; what they hold stays.
- Tabs "Entities" and "Tiles", each with its own "Whitelist / Blacklist" switch and slots, ten to a row. Rows: `max(3, ceil(n / 10) + 1)`, with `n` the last used place (20 filters: 3 rows, 21: 4).
- "Tiles" also has a drop-down: Normal, Always, Never, Only (0 to 3). On "Never" the tab's switch and slots are greyed.
- Setting an entity filter while the tile mode is Normal makes it Never; Always stays. The game does this itself, for script calls too. Clearing the filter doesn't turn it back.
- A left click on a slot opens "Set the filter", a right click empties it (nothing on an empty one). Without quality, a pick closes the picker and is set as normal quality with `=`. With quality the picker has the filter bar (any, comparators, qualities) and a check mark, as the inserters' filters have. The picker for entities has the tabs with everything that can be marked, trees and "other" included; the one for tiles is one group with the floors a player can lay.
- **What the entity picker lists** (checked against the dump, without Space Age, all tabs but combat and production cell by cell): prototypes with `minable`, and the types `cliff` and `entity-ghost` without it. Left out: `resource`, `logistic-robot` and `construction-robot`, hidden ones, parameters, and every prototype with a `deconstruction_alternative`, which its alternative stands for (one tree for all trees, the straight rail for the curved ones, one rock for two). With Space Age only the first tab was seen; asteroid chunks aren't entities to the game, so they are out.

**Upgrade planner:**

- Four pairs of "From" and "To" to a row, numbered along the rows. Rows: `max(4, ceil(n / 4) + 1)` (12 mappings: 4 rows, 13: 5, 17: 6).
- A left click opens "Set the filter" or "Select upgrade", a right click empties the slot. Either side can be filled first. "From" has the filter bar with comparators, "To" only the qualities.
- **What the pickers offer.** With the other side empty: without quality, every entity that has at least one other to be upgraded to, and the modules; with quality, every entity a player can place, and the modules. With the other side filled: the entities that go with it, without that one itself when there is no quality, with it when there is. With a module on the other side: all modules, also with an "empty module slot" one.
- **Which entities go together:** the same `fast_replaceable_group`, the same `collision_box` and the same collision mask (its own, else its type's default), both placeable by an item that isn't hidden. Belts, undergrounds, splitters and loaders also need the same type (belts and undergrounds share the other three). This gives every list seen: a wooden chest goes with all chests, a rail signal with the chain signal, a wall with nothing ("Nothing found"), a belt with belts only.
- `set_mapper` takes any pair, a belt to a chest too, so the bridge can't check a pair by trying it.
- With quality, a "To" module has "Count limit", a "From" module "Entity filter", and a "To" machine "Module slots" under the picker.

**Right drag with a planner's own mappings** (fast and normal belts in three qualities on the ground):

| from | to | right drag marks |
|---|---|---|
| belt, uncommon, `≥` | fast belt, rare | fast rare to belt uncommon, nothing else |
| belt, uncommon, `=` | fast belt, rare | the same |
| belt, any quality | fast belt, normal | fast normal to belt normal, nothing else |

So turned round, the "To" side counts with exactly its quality (`=`), normal when it has none, and the target has the "From" side's quality without its comparator, normal when it has none.

**Later, not in this step:** export (4c); setting the module limit, module slots and entity filter (a mapping that has them keeps them, unless its item changes); the picture a planner without icons shows from its filters.

## Order of work

- **PW0:** the bridge reads and writes planners, and the right drag's qualities. Alone, before the rest.
- **PW1:** the client's data: messages, and which entities go together.
- **PW2a:** the windows' own code: state, places, what a press does, drawing. **PW2b:** the wiring, the pickers and the script steps. In this order, one after the other, by one coder.

## PW0: the bridge

`mod/scripts/planners.lua`, `mod/scripts/session.lua` (the handlers, beside `bp_open`), `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py`, `tests/fake_factorio.lua`. One commit.

1. **`pl_open {q, i}`** (`M.planner_open`): `i` a main slot or -1, the stack from `stack_at(c, i)`. Not a deconstruction or upgrade planner (`is_deconstruction_item`, `is_upgrade_item`): `puppet.message("That isn't a planner")` and `plw {q, i, no = 1}`. Else **`plw`** by a new local `send_planner(q, i, stack)`, sent with `transport.send_reliable_priority`:
   - `q`, `i`, `kind`: `"d"` or `"u"`; `name` the label and `text` the description (`planner_description`; planners have no `blueprint_description`), read with `field_of`, both left out when empty; `ic` from `window_icons(stack)`.
   - `"d"`: `trees` 1 when `trees_and_rocks_only`; `em` and `tm` 1 when `entity_filter_mode` / `tile_filter_mode` is the blacklist (`defines.deconstruction_item.entity_filter_mode.blacklist`, `...tile_filter_mode.blacklist`), left out for the whitelist; `ts` the tile mode, always sent, as `0` normal, `1` always, `2` never, `3` only, through a table from `defines.deconstruction_item.tile_selection_mode`; `ef`: `[[index, name, quality?, comparator?], ...]`, `tf`: `[[index, name], ...]`.
   - The filters are read one by one, `get_entity_filter(k)` for `k` from 1 to `entity_filter_count` and `get_tile_filter(k)` to `tile_filter_count`; a nil one is left out. The count is the last used place (measured: 28 filters with the first emptied still count 28), so gaps are read too. In `ef`, no quality means any quality; with one, normal included, both quality and comparator are sent.
   - `"u"`: `maps`: `[[index, from, to], ...]` for `k` from 1 to `mapper_count`; `from` is `[type, name, quality?, comparator?]`, `to` is `[type, name, quality?]`, and `0` stands for an empty side (`get_mapper` gives `{type = "item"}` or nil). A mapping with both sides empty is left out. In `from` no quality means any; in `to` it means normal.
   - A list that is empty is left out, so that it can't become a JSON object.
2. **`pl_set {q, i, set, ...}`** (`M.planner_set`): one change, then always the answer `plw` with the planner as it now is (also after a refusal, so the client shows what is true). `set` is:
   - `"label"`: `name?`, `text?`, `ic`. `label` and `planner_description` are written (`""` when missing), the icons with `apply_icons(stack, known_icons(cmd.ic))`; none is allowed here.
   - `"trees"`, `"em"`, `"tm"`: `v` 1 or 0. `"ts"`: `v` 0 to 3; another value changes nothing.
   - `"ef"`: `n`, and `name`, `quality?`, `cmp?`; without `name` the filter is emptied. The name must be in `prototypes.entity`. Without `quality` it is `{name = name}`; with one, `{name, quality, comparator = cmp or "="}`.
   - `"tf"`: `n`, and `name` (in `prototypes.tile`) or none to empty it.
   - `"map"`: `n`, `side` `"from"` or `"to"`, and `type` (`"item"` or `"entity"`), `name`, `quality?`, `cmp?`; without `name` the side is emptied. The name must be in `prototypes.item` or `prototypes.entity`. `from`: with a quality also the comparator (`cmp or "="`). `to`: no comparator. When the side already holds the same type and name, its other settings are kept: `module_filter` for `from`, `module_limit` and `module_slots` for `to`.
   - The setters are `set_entity_filter(index, filter)`, `set_tile_filter(index, filter)` and `set_mapper(index, side, mapper)`, with nil to empty. The old side is read with `get_mapper(n, side)` only when `n <= stack.mapper_count` (past it the game raises an error); otherwise there is none.
   - `n` is a whole number from 1 to 1000; a name the game doesn't know, or an `n` outside, changes nothing. "Refused" below means exactly these cases and a value of `set` that isn't listed.
   - A setting of the other kind of planner (`"map"` on a deconstruction planner) changes nothing.
   - The write is in a `pcall`; an error is logged as in `M.save` and answered with the message "Can't change this planner".
   - Not a planner at `i`: as in `pl_open`.
   - After a change `puppet.send_inventory_now()`, before `plw`.
3. **`pl_copy {q, i}`** (`M.planner_copy`): the copy button, for a main slot (`i` of 1 or more). First, with `i` below 1 or no planner at `i`: `save_refused(q, i, "That isn't a planner")` and nothing else done, so that the library stack stays. Then `put_away(c)`; when it fails, `save_refused(q, i)`. Then `cursor_stack().set_stack(stack)`, `storage.f3d.lib_keep = true`, `puppet.send_inventory_now()` and `bp_ok {q, i = -1, item = <the item's name>}`. No clip. The delete button uses `bp_del`, which takes planners already.
4. **`reversed(stack)`** by the table above: `from = {type = to.type, name = to.name, quality = to.quality or "normal", comparator = "="}` and `to = {type = from.type, name = from.name, quality = from.quality or "normal"}`. The quality read back is a string; keep it so. Nothing else of a mapping is carried over.
5. `docs/PROTOCOL.md`: `pl_open`, `pl_set` and `pl_copy` in the client's table, `plw` in the mod's with `R`. `tools/protocol.py`: the three commands in `CLIENT`, `plw` in `RELIABLE`, and a check of its form beside `bpw`'s.
6. **Where:** `send_planner` and the three `M.planner_*` stand after `save_refused`, since they use locals defined up to there.

**The fake** (`tests/fake_factorio.lua`): `get_mapper`/`set_mapper` with nil to empty a side (trailing empty mappings go, so that `mapper_count` drops, as in the game), any comparator; the deconstruction planner's fields and methods named above, with the game's own change of the tile mode from normal to never when an entity filter is set; `label`, `planner_description` and `preview_icons`, read and written, for both planners; reading `blueprint_description` of a planner is an error, as in the game. `defines.deconstruction_item` with `entity_filter_mode` and `tile_filter_mode` (`whitelist`, `blacklist`) and `tile_selection_mode` (`normal`, `always`, `never`, `only`), whose numbers are 0, 1 and 0 to 3. `set_stack` from another stack also copies every planner field (mappings, both filter lists, both filter modes, the tile mode, trees only, the description). The comparators of the `from` sides an upgrade ran with are kept in `F.last_upgrade_comparators`, in the mappings' order. Otherwise what is there stays as it is.

**Tests** (slice 03, beside `bp_open`'s):

- `pl_open` on a deconstruction planner with filters at 1 and 12 (a gap), one with any quality and one uncommon with `≥`, a tile filter, a blacklist, a name and an icon; on an upgrade planner with a whole mapping, one with only a "To" at 5, and one of modules; on an iron plate's slot and an empty one (`no`, the message).
- `pl_set`: each `set` once, with the planner and the `plw` both right; an entity filter turns the tile mode from 0 to 2 and leaves 1; emptying a filter; an unknown name and `n` 0 change nothing and still answer; `"map"` on a deconstruction planner changes nothing; the same "To" module with another quality keeps `module_limit`, another module drops it; `"label"` without icons is taken.
- `pl_copy`: the slot stays, the library stack has the same filters, `lib_keep`; with a full inventory and a kept one it is refused.
- `upgrade` with `down` and a planner's own mapping: from uncommon `≥` to rare, `F.last_upgrade_text` is `fast-transport-belt/rare=transport-belt/uncommon` and the comparator `=`. Without qualities, over a normal and an uncommon fast belt, only the normal one is marked, and the comparator is `=` too.
- In `fill_from_prototypes`'s test for qualities: a rare `fast-transport-belt` at 62.5, 80.5, placed before the normal and the uncommon one; the expected text of `area_q` then ends with `;fast-transport-belt/rare=transport-belt/rare`. A wrong order of the mappings is caught by it.

**Acceptance:** `PYTHON=/usr/bin/python3 tools/run-tests.sh` (about 5 minutes; `lupa` must be on `PYTHONPATH`) passes but for the 18 known failures in `tools/mock_server/test_mock_server.py`. `bpw`, `bp_ok`, `clip` and the other messages are byte for byte as before.

## PW1: the client's data

`client/crates/protocol/src/{lib,messages}.rs`, `client/crates/assets/src/planners.rs` (new), `gui.rs`, `lib.rs` of assets, and `client/crates/app/src/{area,game}.rs` for the parts named below. Nothing shows on the screen yet. One commit. Needs nothing of PW0 to build or to pass its tests.

1. **Commands** (`protocol/src/lib.rs`, beside `BlueprintDelete`):
   - `PlannerOpen { q: u32, slot: i32 }` is `{"t":"pl_open","q":Q,"i":SLOT}`.
   - `PlannerCopy { q: u32, slot: i32 }` is `{"t":"pl_copy","q":Q,"i":SLOT}`.
   - `PlannerSet { q: u32, slot: i32, change: PlannerChange }` is `{"t":"pl_set","q":Q,"i":SLOT,"set":...}` with the change's fields added:

   | `PlannerChange` | fields on the wire |
   |---|---|
   | `Label { name: String, text: String, icons: Vec<BlueprintIcon> }` | `set` "label", `name`, `text` (each left out when empty), `ic` as `bp_save` writes it (always there, may be `[]`) |
   | `TreesOnly(bool)`, `EntityBlacklist(bool)`, `TileBlacklist(bool)` | `set` "trees", "em", "tm"; `v` 1 or 0 |
   | `TileMode(TileMode)` | `set` "ts"; `v` 0 to 3 |
   | `EntityFilter { index: u32, filter: Option<PlannerFilter> }` | `set` "ef", `n`; with a filter `name`, and `quality` and `cmp` when it has a `spec` |
   | `TileFilter { index: u32, name: Option<String> }` | `set` "tf", `n`; `name` when there is one |
   | `Mapping { index: u32, side: MapSide, thing: Option<MapThing> }` | `set` "map", `n`, `side` "from" or "to"; with a thing `type`, `name`, `quality` and `cmp` when it has them |

   - Types, all `Debug, Clone, PartialEq, Eq`: `PlannerFilter { name: String, spec: Option<(String, String)> }` (quality and comparator; None is any quality); `MapThing { kind: String, name: String, quality: Option<String>, comparator: Option<String> }` (`kind` is "item" or "entity"); `MapSide { From, To }` and `TileMode { Normal, Always, Never, Only }` (0 to 3 in this order), both also `Copy`. `bp_save`'s writing of the icons becomes a function both use.
2. **The answer** (`protocol/src/messages.rs`): `ServerMsg::PlannerInfo(Box<PlannerInfo>)` for `plw`:
   `PlannerInfo { q: u32, slot: i32, missing: bool, name: String, text: String, icons: Vec<BlueprintIcon>, body: PlannerBody }`, `PlannerBody::Deconstruction(DeconstructionPlan)` for `kind` "d", `PlannerBody::Upgrade(Vec<Mapping>)` for "u". With `no` there is no `kind`: `missing` and an empty `Upgrade`. Another `kind` without `no` is read as `missing` too.
   `DeconstructionPlan { trees_only: bool, entity_blacklist: bool, tile_blacklist: bool, tile_mode: TileMode, entities: Vec<(u32, PlannerFilter)>, tiles: Vec<(u32, String)> }`. `Mapping { index: u32, from: Option<MapThing>, to: Option<MapThing> }`.
   `ef` rows are `[index, name, quality?, comparator?]` (a quality without a comparator is "="), `tf` `[index, name]`, `maps` `[index, from, to]` with a side `[type, name, quality?, comparator?]` or `0`. A missing list, or `{}`, is empty; a row that can't be read is left out; a `ts` that isn't 0 to 3 is `Normal`. `to`'s comparator is always None.
3. **What the pickers list** (`assets/src/planners.rs`), as `GuiDb::planners: PlannerDb`, made by `PlannerDb::from_dump(dump)` in `GuiDb::from_dump`:
   - `entities: Vec<ItemPlace>`: the entity picker's, by the rule under "Measured". Prototypes with a `stack_size` and the types `tile` and `asteroid-chunk` aren't entities here. Its place is `target_place`'s (own subgroup and order, else the placing item's), its name the bare name.
   - `tiles: Vec<ItemPlace>`: tiles with `minable`, not hidden, that an item lays: an item's `place_as_tile.result`, or their own `placeable_by`. Their place by `place_in`, with the subgroup `other` when they have none.
   - `icons: HashMap<String, Vec<Layer>>`: the icon, when it can be read, of every entity in `upgrades`, of every one that `entities`' rule takes with its hidden and alternative filters lifted (its others stay; a planner may hold them), and of every tile with `minable`, hidden or not, keyed `signal_key("entity", name)` and `signal_key("tile", name)`. An entity or tile without one is left out of the lists. Modules have no entry here (PW2 takes theirs from `GuiDb::signal_icons`); a module without `icon_layers` is left out of `upgrades`.
   - `upgrades: Vec<ItemPlace>`: what a player can place, keyed `signal_key("entity", name)`: an entity prototype with a `collision_box` (recipes and technologies share entities' names), not hidden, and at least one item that isn't hidden has it as its `place_result`; and the modules (`module` prototypes that `item_place` takes), keyed `signal_key("item", name)`. An entity's place here is `target_place`'s with `placing_items`' item, its `name` replaced by the key; a module's is `item_place`'s, its `name` replaced by its key. A private `class: HashMap<String, u32>` gives each entity of the list its class: the same number for the ones that go together by the rule under "Measured". The rule's key is: the `fast_replaceable_group`; the four numbers of `collision_box`; the mask's layers, sorted, and its `not_colliding_with_itself`, `consider_tile_transitions` and `colliding_with_tiles_only` (`mask_value`); and for `transport-belt`, `underground-belt`, `splitter`, `loader` and `loader-1x1` the type, else nothing. An entity without a group is in a class of its own.
   - `pub fn goes_with(&self, a: &str, b: &str) -> bool` by keys: two modules, or two entities of one class (also `a == b`); false for a key that isn't in `upgrades`.
   - `pub fn upgrade_choices(&self, other: Option<&str>, quality: bool) -> Vec<ItemPlace>`: with no `other`: all of `upgrades` when `quality`, else the modules and the entities whose class has more than one. With `other`: the ones it goes with; without `quality` an entity `other` itself is left out (a module isn't).
   - `target_place`, `placing_items`, `item_place`, `place_in` and `icon_layers` become `pub(crate)` where they are. The placing item for a place is `placing_items`'.
4. **App:** `game.rs` keeps the last `plw` in `planner_info: Option<Box<PlannerInfo>>`, set where `blueprint_info` is, cleared where it is cleared at a new session, with one debug line (`plw: slot S request Q missing M`, as `bpw`'s). `area.rs` `command_line` names the three commands: `planner window: open slot S`, `planner window: copy slot S`, `planner window: slot S set WHAT` with `WHAT` the `set` word.

**Tests:**

- Commands: each command and each kind of change, the exact JSON, a label without name and icons, a filter of any quality and one with `≥`, an emptied filter, tile and side.
- `plw`: one of each kind with every field, `{}` for the lists, a bad row, `no`, an unknown `kind`, a mapping with only a `to`.
- `PlannerDb` with a small dump: a minable machine, a hidden one, an ore, a robot, a cliff, an `entity-ghost` without `minable`, two trees of which one has the other as alternative; a floor, a tile without an item, a hidden tile; a recipe with a placeable entity's name, which adds nothing. A hidden machine and the tree with an alternative have an `icons` entry; a minable prototype without an icon is in no list; a tile laid only by its own `placeable_by` is in `tiles`. Classes: two belts, an underground of the same group (apart), two chests with the same box and one with another mask (apart), two machines of one group with different boxes (apart), one with its own mask that equals its type's default (together), an entity without a group.
- `upgrade_choices`: the four cases (with and without `other`, with and without `quality`), a module as `other`, and an `other` that isn't listed (empty).
- With the real dump, in `planners.rs`, as the test in `gui.rs` that reads one does and `#[ignore]`d as it is: the wooden chest goes with the iron and the steel one, the rail signal with the chain signal, the stone wall has no choices without quality, `transport-belt` has no underground among its choices; `entities` has `tree-01`, `cliff` and `depleted-mining-drill-proxy`, and not `tree-02`, `iron-ore`, `logistic-robot` or `curved-rail-a`.

**Acceptance:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass. With `UNLEASHED_DUMP` set to a real `data-raw-dump.json`, `cargo test -p unleashed-assets planners -- --ignored` passes too, once with a dump without Space Age and once with one that has it. Items only PW2 will use may carry `#[expect(dead_code, reason = "PW2 ...")]` in the app crate.

## PW2: common to both parts

Places are interface pixels from the window's top left, measured at scale 1. What an edit changes is shown when its `plw` comes, not before: the client doesn't guess it (the tile mode that turns to Never is the game's doing).

**The window:** 884 wide; its height is 459, more only when the character has more than 90 slots (77 + 40 a row + 22). Centred, shrunk to fit as the blueprint's window is (`centred`). Title: the item's name, close button as in the other windows (the search button is left out).

- **Left panel** x 12, y 39, 424 wide, to 12 above the window's bottom: "Character" (middle y 58, x 24), slots 40 square from (24, 77), ten to a row.
- **Right panel** x 448, same top and width. Header 36 high: the name (or the item's name) at x 460, middle y 57, the pencil 16 square, 4 after it; buttons 28 square, top 43, at x 776 copy, 808 export (drawn idle, as in the blueprint's window), 840 delete.
- **Deconstruction:** tick box 14 square at (460, 87), its text at x 482, middle y 94; the box and the text take the press, 18 high. Dark strip y 127 to 176 with the tabs, top 140, 36 high: "Entities" x 460 to 543, "Tiles" x 545 to 627. Middle y 202: "Whitelist" at x 460, then 4, the switch 32 x 16, 4, "Blacklist"; the word that counts is in the highlighted colour, as in the inserters' switch. On "Tiles" the drop-down x 744, y 188, 116 x 28; its open list has four rows of 28 from y 217, over everything else. Slots 40 square from (460, 223), ten to a row, five rows in view, with the darker filler below them to y 435.
- **Upgrade:** a frame from (460, 88), 400 wide and `21 + 40 * min(rows, 8)` high. "From" and "To" above each pair, middle y 98. Slots from y 109, 40 a row, eight rows in view. The pairs' "From" at x `460 + k * 320 / 3` (460, 566.7, 673.3, 780), "To" 40 further.
- More rows than are in view: the wheel over the right panel scrolls by a row. No scroll bar is drawn (follow-up).
- **The dialog** (pencil): 498 x 425, centred on the screen. Title middle y 17, close button. Panel x 12, y 38, 474 wide, to y 369. Labels at x 23: "Name" middle y 56, "Description" 120, "Icon" 276. Name field (23, 75) 452 x 26; description (23, 139) 452 x 118; the item's picture 64 square at (23, 294); four icon slots 40 square from (95, 305); the green "Confirm" (375, 381) 112 x 32 with its arrow point. The keyboard starts in the name field.

**Words:** `[gui-deconstruction]` `trees-and-rocks-only`, `entities`, `tiles`, `whitelist`, `blacklist`; `[deconstruction-tile-mode]` `normal`, `always`, `never`, `only`; `[gui-upgrade]` `from`, `to`; `[gui]` `set-filter`, `select-upgrade`, `nothing-found`, `confirm`; `[gui-blueprint-library]` `deconstruction-tool-edit` and `upgrade-tool-edit`; `[gui-tag-edit]` `name` and `icon`; `[gui-edit-label]` `description`. The tooltips of the header buttons are the blueprint window's (`header_tip`). There is no English text in the code.

## PW2a: the window's own code

`client/crates/app/src/planner_window.rs` (new), `blueprint_window.rs` (helpers to `pub(crate)`: `centred`, `inside`, `to_window`, `section_box`, `slot_strip`, `text_in`, `look_at`, `clear_field`, `fit_name`'s neighbours as needed; nothing else changes there), `settings.rs` (its switch and words drawing, now private methods, as `pub(crate)` functions both use, looking as before), `main.rs` (only `mod`). One commit. Unused items may carry `#[expect(dead_code, reason = "PW2b wires it")]` on the module.

- **`Open`**: `slot: i32`, `item: String`, `info: PlannerInfo`, `tab: Tab` (`Entities` first), `list_open: bool`, `scroll: usize`, `edit: Option<Edit>`, and the measured text widths. `Open::new(info, item)`; `answer(&mut self, info: PlannerInfo) -> bool` takes a `plw` of the same slot and keeps tab, list and dialog, clamps the scroll; false when it is `missing`, and then the window closes.
- **`Edit`**: `name` and `text` (`TextField`, 200 and 500 bytes as the blueprint's), `icons: Vec<BlueprintIcon>`, `focus: Focus` (`Name` or `Text`, never none, `Name` first). Made from `info`.
- **Places** (pure): `place(screen, ui_scale, rows)`, `edit_place(screen, ui_scale)`, `main_slot(n)`, `rows()` by "Measured" (`max(3, ceil(n/10)+1)`, `max(4, ceil(n/4)+1)`, `n` the last used place), `first_place()` by the scroll, `slot_rect(place, side)`, None when it isn't in view.
- **`Hit`**: `Close`, `Main(u32)`, `Pencil`, `Name`, `Copy`, `Export`, `Delete`, `Trees`, `Tab(Tab)`, `Switch(bool)` (each word, and the switch, which turns it round), `Dropdown`, `Row(usize)`, `Entity(u32)`, `Tile(u32)`, `Map(u32, MapSide)`, `Panel`, and the dialog's `EditClose`, `EditName`, `EditText`, `EditIcon(u32)`, `Confirm`, `EditPanel`. The open list is asked first, then the dialog; with the dialog open nothing behind it is hit.
- **`Outcome`**: `Nothing`, `Main(u32)` (the caller's click table), `Set(PlannerChange)`, `Pick(Pick)`, `Copy`, `Delete`, `Close`. `Pick` is `Entity(u32)`, `Tile(u32)`, `Map(u32, MapSide)` or `Icon(u32)`.
- **`press(hit, button, shift) -> Outcome`**, left button unless said:
  - `Trees`, `Switch`, a list's `Row`: `Set` of the new value; nothing when it is the value already (the list closes).
  - `Entity`, `Tile`, `Map`: left `Pick`; right `Set` that empties it, nothing on an empty one.
  - With "Trees/rocks only" on, both tabs' switch and slots do nothing. On "Tiles" with mode Never, its switch and slots do nothing. The drop-down always works, but not with "Trees/rocks only" on.
  - `Tab`: the tab, with the scroll at 0 and the list closed.
  - A press outside an open list closes it and does nothing else. `Export` does nothing.
  - `Pencil` and `Name` open the dialog. In the dialog: a field takes the keyboard, `EditIcon` left `Pick(Icon)`, right empties it, `EditClose` drops it, `Confirm` gives `Set(Label)` and closes it.
- **Keys:** `escape()`: the list, else the dialog, else `Close`. `enter()`: with the dialog, as `Confirm` when the name has the keyboard, in the description it adds `\n` to the field's text itself when that has fewer than 500 bytes (a selected text is cleared first), because `type_text` drops control characters. The description is drawn with `description_lines` and `Ui::wrap`, as the blueprint's. `typing()`, `typed()`, `backspace()`. `wheel(steps)`. `set_icon(index, Option<BlueprintIcon>)` for the picker.
- **`choice(pick) -> (Option<String>, Option<Spec>)`**: the key (`entity/NAME`, `item/NAME`, `tile/NAME`) and the quality the place holds, for the picker. No quality in an entity filter or a "From" is `Spec::Any`; none in a "To" is normal.
- **`chosen(pick, key, spec: Option<&Spec>) -> Option<PlannerChange>`**: what a pick sets. An entity filter and a "From": with no `spec` (no quality bar) normal with `=`; `Spec::Any` no quality; else quality and comparator. A "To": the quality without comparator, left out when normal. None for a key of the wrong kind.
- **`draw`**: the frame, both panels and the dialog, with the styles the other windows use (`inventory::frame`, `slot_cell`, the inserters' tick box, switch and filter marks, the crafting tabs' look for the tabs). An entity's or tile's picture is `GuiDb::planners.icons`, a module's `GuiDb::signal_icons`, both with the filter's quality mark as the inserters' filters have (`FilterMark`); a "To" shows its quality only. Greyed parts: slots with the disabled look; the switch with its normal look and both words in white at 0.5, as the inserters' with the filters off. The main slots show the hand's slot as the character's window does. The slot a picker is open for is orange.

**Tests:** places at scale 1 against the numbers above, and in a small window; rows for 0, 20, 21 (deconstruction) and 12, 13, 17 (upgrade) used places, and with a gap; scrolling and its clamp after an answer with fewer rows; a hit in each part; each rule of `press`, the greyed ones too; the dialog's keys; `choice` and `chosen` for each kind, with and without a bar; `answer`: same slot and `missing`, false; another slot, nothing changes and true.

## PW2b: the wiring

`main.rs`, `picker.rs`, `quality_bar.rs`, `planners.rs` (assets), `input_script.rs`, `area.rs`, `settings.rs` (the new `Source`s in its matches do what `Signals` does), `words.rs` and `install.rs` (assets), `tools/capture/cases.json`, `tools/capture/auto.py` when a step's name is checked there. One commit.

1. **Opening:** `blueprint_slot_click` also takes the deconstruction and upgrade planners: `PlannerOpen` with the next `blueprint_next` number. The `plw` with that number opens the window as `blueprint_show` does (the character's window and a chest's close, and the character's comes back at the end). With `missing`: nothing opens, the bridge's message says why. Only one of the blueprint's and the planner's window is open: opening one closes the other. Replacing one window with the other keeps whether the character's window comes back (`blueprint_back`). Every close by the player brings it back, the close button too, and so does a close because the slot's item left; death and a new session don't. The answers to `PlannerSet` carry their own numbers; the window takes any `plw` of its slot.
2. **While it is open** it counts as a dialog (`dialog_open`, `dialog_typing`), with `planner_take` beside `blueprint_take`. `Main(n)` goes to `window_slot(button, (Role::Main, n))`, so that a stack goes into the hand, is put back, and a right click on another blueprint or planner opens that one. The hand's item hangs at the cursor. The open-character key closes the window, or the dialog's own typing takes it. It closes by itself when its slot no longer holds that item, when the character dies and at a new session; it closes with everything else that ends `blueprint`. The places that ask for the blueprint's window and need the planner's too: `window_covers` (else the hand's item doesn't show), `tooltip_target`, `dialog_typed` with its backspace, and the `blueprint_gone` branch of `blueprint_frame`. Unlike with the blueprint's window, the hand's item is drawn.
3. **Outcomes:** `Set` sends `PlannerSet`. `Copy`: `hand_home`, a new `AreaHand::begin_planner_copy(tool)` (as `begin_copy`, with the planner's tool), then `PlannerCopy`, then the window closes and the character's is there; a refused `bp_ok` gives the hand up as it does for a blueprint: the condition in `blueprint_answer` takes the deconstruction and upgrade tools at slot -1 as well. `Delete`: `BlueprintDelete`, closed the same way.
4. **Pickers:** `Source` gets `PlannerEntities`, `PlannerTiles`, `UpgradeFrom` and `UpgradeTo`. Their lists are from `GuiDb::planners`, with all names as keys (`signal_key`), and their pictures one map: `PlannerDb::icons`, which now also holds the modules' (`item/NAME`). The two upgrade lists are made at the opening by `upgrade_choices(the other side's key, quality_bar::shown(...))`, so `Items` gets `set(places)` beside `update`. The tiles have no tab row and at least five rows, as the fluids; an empty list has no tab row and five rows. Title `select-upgrade` for `UpgradeTo`, else `set-filter`, as now. An empty list shows `nothing-found` in the middle of the grid's area (`picker::View` gets the text). `Items::set` marks the list as set, so that `picker_frame`'s `update` leaves it alone.
   The picker hangs on its slot in the planner's window, and goes when that is no longer in view or the window closes. `picker_frame`, `picker_slot`, `picker_chosen`, `picker_taken` (none), `picker_click`, `picker_choose` and `picker_confirm` get a branch for the planner, as they have for `Signals`; a pick sends `chosen(...)`.
   With `quality_bar::shown`: entities and `UpgradeFrom` have the bar as the inserters' filters do, but it confirms only with an item chosen: `Bar::needs_item`, set for all three of the planner's bars, which `confirms` obeys. `UpgradeTo` has a bar without the drop-down (`Bar::plain: bool`; the quality buttons move to the drop-down's place, `=` always; nothing opens; the green button stays). Tiles have none.
   The dialog's icons use the `Signals` picker, which then hangs on the dialog.
5. **Tooltips:** a filled slot and a cell of the picker by their key: `item/X` is `Subject::Item`, `entity/X` `Title` with `Words::entity`, `tile/X` `Title` with a new `Words::tile`; a main slot gives what it gives in the character's window. For the tiles' names `ensure_words` dumps `tile-locale.json` too (one more of its `kinds`), and `cached_words_readable` refuses a cached file without them, so that it is made again; the header's buttons and the drop-down's rows (`*-description`) their text.
6. **Script steps** (`input_script.rs`): `{"planner": PART}` puts the mouse over a part, as `{"blueprint": PART}`: `close`, `pencil`, `copy`, `delete`, `trees`, `entities`, `tiles`, `whitelist`, `blacklist`, `mode`, `confirm`, `name`, `text`, or `["mode", 0..3]`, `["filter", n]`, `["from", n]`, `["to", n]`, `["icon", n]`, `["main", n]`. The existing `pick`, `quality`, `comparator`, `type` and `key` steps work in the planner's pickers and dialog; `pick` takes the bare name or the key.
   `name` and `text` are the dialog's fields when it is open, else the header's name.
   Each `plw` taken by the open window writes one info line, the state the cases check. Every field is always there, an empty one with nothing after its `=`; the lists are in the order of their places, joined with commas:
   - `planner window: slot 3 d trees=0 em=1 tm=0 ts=2 ef=1:wooden-chest,2:inserter/rare/≥,4:pipe/normal/= tf=1:concrete ic=1:item/iron-plate name="Clear it"`
   - `planner window: slot 3 u maps=1:transport-belt/uncommon/≥>fast-transport-belt/rare,5:->wooden-chest,6:speed-module>- ic= name=""`
   No quality is the bare name; with one, `/QUALITY/CMP` in a filter and a "From", `/QUALITY` in a "To"; an empty side is `-`.
7. **Cases** (`cases.json`, "needs play test", in the style of the `play-bpwindow-*` ones, all with `auto` and `log` or `inventory` expectations): a filter set, dragged with (only the chest is marked) and cleared; the blacklist; trees only; a tile filter and mode Only over concrete (a marked floor is a `deconstructible-tile-proxy` in the state, so `"exact": false` with those listed); a mapping set from both sides and dragged; the "To" list without belts for a chest's "From" (`pick` of a belt logs `script: error: there is no item ... to pick`, which `log` expects); rename with an icon; copy; delete; a stack picked up and put back with the window open; with `"needs": "quality"`: a filter with `≥` and a "To" of another quality, and a right drag with that planner.

**Tests of PW2b:** the parsing of each `planner` step; the plain bar's places and hits, and `confirms` with and without `needs_item`; the modules' keys in `PlannerDb::icons`; `Items::set` not overwritten by `update`; the log line of both kinds, with each form above; a tile's name, and a cached words file without tiles refused; `begin_planner_copy`.

**Acceptance for both:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; `tools/capture/auto.py --self-test`. The game runs aren't the coder's.
