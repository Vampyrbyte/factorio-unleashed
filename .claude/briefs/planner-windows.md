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
- A left click on a slot opens "Set the filter", a right click empties it (nothing on an empty one). Without quality, a pick closes the picker and is set as normal quality with `=`. With quality the picker has the filter bar (any, comparators, qualities) and a check mark, as the inserters' filters have. The picker for entities has the tabs with everything that can be mined, trees and "other" included; the one for tiles is one group with the floors a player can lay.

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
- **PW2:** the windows.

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
