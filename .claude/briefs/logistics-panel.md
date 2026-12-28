# The vehicle's logistics panel (phase 4, step 3h)

Three parts: LO0 in the bridge (branch `auto/logistics` from `auto/equipment`), then LO1 (the panel) and LO2 (its two dialogs) in the client and capture tools (branch `auto/logistics`), one after the other. Build on `chest.rs`, `machine.rs`, `picker.rs`, `equipment.rs` and `equipment-window.md`; every rule there still holds unless this brief says otherwise.

Not here: the character's own logistics, chests' requests, the network lamp at the right of the "Trash unrequested" line, "On the way" and "Logistic storage" in a request's box, the icon and search buttons of the dialogs, qualities in the picker (a new request is of normal quality), space requests.

All places and clicks were measured in the hidden game (1856x1016, interface scale 1). Interface pixels throughout.

## Measured

### The panel

A third panel, 424 wide, right of the vehicle's own, with the same gap as between the first two. In its own coordinates:

| part | place |
|---|---|
| header band, dark (`subheader_frame`) | `[0, 0, 424, 36]` |
| checkbox and `gui-logistic` / `vehicle-logistics-and-trash`, in the title colour and bold | box from x 12, text from x 34, middle 18 |
| checkbox and `` / `trash-not-requested-items` | same columns, middle 54 |
| the list, a deep frame | `[12, 72, 400, L]` |
| "Trash slots" (`gui-logistic` / `trash-slots`), bold | from x 12, middle `72 + L + 18` |
| the trash cells, ten to a row, 40 by 40 | from `(12, 72 + L + 36)` |
| bottom of the content | the last trash row's end, then `BELOW` |

`L = max(content + 40, H - 188 + 80 - 40 * trash_rows)`, where `content` is the sections' height and `H` the bottom of the taller of the other two contents (so with two trash rows, `H - 188`). When the window would then not fit the screen at the wanted scale, `L` is made smaller, to no less than 200, and the list scrolls by the wheel, 40 at a time; only then does the window shrink.

A section has a header 40 high and then `floor(last / 10) + 1` rows of ten slots, `last` being the number of its last used slot (0 for none): slot 10 used gives 2 rows, slot 12 gives 2. In the header, from its top `t`:

| part | place |
|---|---|
| checkbox (active) | box from x 24, middle `t + 20` |
| the name, title colour and bold: the group, or `gui-train` / `empty-train-group`; with a multiplier other than 1, "2 × " before it | from x 46, middle `t + 20` |
| the pencil button, 16 by 16 (`rename_icon`) | 3 after the text, middle `t + 20` |
| the red button with the bin, 28 by 28 | from x 380, `t + 5` |

Slot n of a section is `[12 + 40 c, t + 40 + 40 r, 40, 40]`. After the last section comes the "Add section" button, `[16, content + 79, 392, 28]` in the panel's coordinates. A section that isn't manual has no pencil, no bin, and its slots and checkbox do nothing.

### The request slots

The item's icon, with two numbers in the count's font: the maximum at the upper right (left out when there is none) and the minimum at the lower right, both by `count_text` (1500 is "1.5k"). The minimum is shown when it is 0 too.

- Red (the picker's red cell) while the vehicle's trunk holds less than the minimum times the section's multiplier; else a plain slot.
- Dark, with the icon and numbers darkened, while the section is off or vehicle logistics is off.

| click | does |
|---|---|
| left, any slot | opens "Set request" for it |
| left, empty slot, an item in the hand | the same with that item chosen; when the section already has it, only the message (below) |
| left held and dragged to another slot of the same section, from a used slot | the two swap at the release; the column and row are clamped to the section's own rows |
| right, used slot | clears it |

The message is `gui-logistic-section` / `conflict-error` with the other slot's number, as flying text at the mouse.

The other parts take a plain left click: both checkboxes, a section's checkbox, the bin (removes the section at once), "Add section" (adds an empty, active one at the end) and the pencil (opens "Change logistic group").

### The trash slots

An empty one shows `empty_trash_slot`. They are an inventory like the trunk:

| click | does |
|---|---|
| left, empty hand | the stack into the hand |
| left, a stack in the hand | puts it there |
| right, empty hand | half the stack into the hand |
| Shift+left | the stack into the character's inventory |
| Ctrl+left | all of that item into the character's inventory |

### "Set request"

The picker with a taller bottom. Its title is `gui-logistic` / `set-request`. It stands where the picker stands, for the slot. With `H0` the picker's present height, the window is `H0 + 64` high; a second frame `[12, H0, 424, 52]` holds, with middle `H0 + 26`:

| part | place |
|---|---|
| minimum field | `[24, H0 + 12, 80, 28]` |
| slider | x 112 to 300 |
| maximum field, "inf." for none | `[308, H0 + 12, 80, 28]` |
| green button with a check mark (`check_mark`) | `[396, H0 + 12, 28, 28]` |

Without a chosen item all four are disabled and show 1 and "inf.". The slot being edited is orange, as in the picker.

**The slider** has two handles, each 20 wide, and positions 0 to 11, `step = 148 / 11` apart: the minimum's handle has its left edge at `112 + step * p`, the maximum's at `132 + step * p`. Between them the bar is orange. Position p is p stacks of the item, up to 10; for the maximum, 11 is "none". A number is drawn at `min(10, floor(number / stack))`. There are 12 marks above it, the first at x 122, 15.3 apart. A drag moves the handle to `clamp(floor((mouse - grab - left edge at 0) / step), 0, 11)`, `grab` being where in the handle it was pressed. Examples for stacks of 100, starting at 50 and 100: the maximum's handle dragged right by 78 gives 600; then the minimum's by 58 gives 400; then the minimum's by 105 gives 1000 with no maximum. A handle pushes the other one before it.

**The fields.** A click puts the keyboard in it, digits only, at most 9. Typing in the minimum raises a smaller maximum with it at once. Typing in the maximum leaves the minimum; it is lowered to the maximum when the request is confirmed. An empty field counts as 0.

**Choosing.** A click on an item chooses it and sets the minimum to one stack, the maximum to none. A second click on the chosen item within 0.4 s confirms. An item another slot of the section has is red, and a click on it only gives the message.

**Confirming:** the green button, E (also from a field), Return in a field, or the double click. The dialog closes. **Leaving without a change:** Escape, the close button, or a press outside; that press does nothing else. Return outside a field does nothing.

### "Change logistic group"

Opens with its top left at the pencil's bottom left, moved in from the screen's edges, 324 by 216, title `gui-rename` / `rename-group`:

| part | place |
|---|---|
| dark panel | `[12, 39, 300, 167]` |
| name field, with the keyboard in it and its text selected | `[17, 44, 202, 27]` |
| "×" | middle x 227 |
| multiplier field | `[236, 44, 40, 27]` |
| green button (`enter`) | `[280, 43, 28, 28]` |
| list row k: first `empty-train-group`, then the force's groups | `[14, 77 + 28 k, 296, 28]`, name from x 24 |
| a group's number of sections | right end at x 271 |
| a group's red bin | `[284, 77 + 28 k, 27, 27]` |

The list shows 129 of its height and scrolls by the wheel. A click on a row writes its name into the field (nothing for the first row) and does no more. The green button or Return confirms: the section goes into that group (a new name makes one; its requests become the group's when the group exists), with the multiplier. Escape, the close button or a press outside leaves without a change. A bin deletes the group and the dialog stays.

## LO0: the bridge

1. `machine_info.lua`: `lc` also for `car` (`car_requester`) and `spider-vehicle` (`spidertron_requester`), when `e.get_logistic_point` gives the point, the entity's trash inventory has slots, and the force's `vehicle_logistics` isn't false: `{tu, on, sec, gr}`. `on` is the point's `enabled` (0/1); `sec` from `space.sections_list(point)`; `gr` is `[[group, number of sections], ...]` in the order of `get_logistic_groups()`, made when the screen opens and after a command that may change it (items 3 to 5), not at every refresh. The key names go in the table by entity type.
2. `space.lua` `filter_out` gets the slot's number as a 7th field, the key of `sec.filters`. Writers ignore it.
3. New command `set_request {u, i, s, item?, min?, max?}`: slot `s` of section `i`. Without `item` it is cleared (`clear_slot`). With it, `set_slot`: `min` at least 0, `max` absent for none and never below `min`; when the slot already holds that item, its quality, comparator, `import_from` and `minimum_delivery_count` stay; else normal quality and "=". A refusal by the game (a conflict) becomes a message, not an error.
4. New command `swap_requests {u, i, a, b}`: exchanges two slots of a section, each filter whole as `get_slot` gives it. Both are cleared before either is set, so they don't conflict. If a set fails, both are put back.
5. `set_section` also takes the kind `vehicle`; for a vehicle the sections are the point's. New command `del_group {u, g}`: `force.delete_logistic_group(g)`.
6. `set_chest_logistics` also takes a vehicle, and `on` (0/1) for it: the point's `enabled`.
7. The vehicle's trash as role `trash` in the screen's inventories (`car_trash`, `spider_trash`), so `move` and `xfer` work with it. Check that `xfer` from `trash` goes to the character, and that nothing from the character goes into it with Shift or Ctrl.
8. Every one of these commands sends the open screen again at once, as `set_inserter` does.
9. `docs/PROTOCOL.md` and tests in `tests/world/05_gear_console_audit.py` with `tests/fake_factorio.lua` extended: gaps between slots kept, a cleared slot, an edit that keeps a quality, a swap with an empty slot and with a used one, a conflict, a group made, joined and deleted with its number, no `lc` for a vehicle without a point or without trash slots, the trash inventory both ways.

## LO1: the panel

1. **Protocol.** `GuiState.logistics: Option<Logistics>`, only from an `lc` with `on` (chests' stay unread): `Logistics { on, trash_unrequested, sections: Vec<Section>, groups: Vec<(String, u32)> }`, `Section { index, group, active, multiplier: f64, manual, requests: Vec<Request> }`, `Request { slot, item, quality, min, max: Option<u32> }`. Empty lists may come as `{}`. Commands `SetRequest`, `SwapRequests`, `SetSection` (add, remove, active, group with multiplier: only the fields given are sent), `SetLogistics { on | trash }`, `DeleteGroup`. Reliable like `SetPump`. Tests of each.
2. **`logistics.rs`** (new): pure geometry (sections, `L`, scroll, hits), what a press, a drag's release and a right click do, the slots' colours, all tested with the numbers above; and the drawing with the helpers `chest.rs`, `settings.rs` and `equipment.rs` use.
3. **`chest.rs`.** `Layout` gets an optional third panel; without one nothing changes, by a test. `Hit::Logistics(logistics::Hit)`, and the trash cells are `Hit::Slot` with `Role::Trash`. Everywhere `Role::Trash` now means the character's trash, the open screen's role goes with its unit, as `Trunk` does: check every match on `Role::Trash`.
4. **`main.rs`.** The client changes nothing itself: the bridge's answer does. The list's scroll is forgotten when the screen closes. In LO1 a left click on a slot and the pencil only log.
5. Log lines: `window: logistics on|off`, `window: trash unrequested on|off`, `window: section N on|off|added|removed`, `window: request N/S cleared`, `window: request N/A swapped with B`.
6. **Boxes.** A request: the item's name with `description` / `logistic-request` in brackets, "Satisfaction: 60/50" (`logistic-request-tooltip-satisfaction`), then the item's own box. The bin: `gui-logistic` / `remove-logistic-section`. An empty trash slot: `gui` / `logistic-trash-slots`. "Vehicle logistics": `gui-character` / `personal-logistics-description`; "Trash unrequested": `` / `trash-not-requested-items-tooltip`.
7. **Script and capture.** Steps `{"logistics": "on"|"trash"|"add"}`, `{"section": [N, "active"|"group"|"remove"]}`, `{"request": [N, SLOT]}`, `{"trash": SLOT}` (all only move the mouse). A `place` entry may have `"requests": [{"group"?, "active"?, "multiplier"?, "slots": [[SLOT, ITEM, MIN, MAX or null], ...]}, ...]` (the force's `vehicle_logistics` is set to true, the vehicle's present sections are removed first) and `"trash": [[NAME, COUNT], ...]`. `machine_state` gives such a vehicle `requests` in the same form with `on` and `trash_unrequested`; cases check it as `expect.machine_requests`. `machine_slots` gets the trash. `auto.py --self-test` covers all.

## LO2: the dialogs

1. **`request.rs`** (new): the state of "Set request" (item, two numbers, field with the keyboard, handle being dragged) and every rule above as pure functions, tested with every example; its geometry and drawing. The grid, tabs and wheel are `picker.rs`'s, with a new `Source::Requests` whose items are the `Items` list's; share, don't copy. Its place rule is `picker::window`'s with the taller height.
2. **`group.rs`** (new): the state, geometry, rules and drawing of "Change logistic group". The text editing is shared with the crafting search: move what both need into one helper, with the selection of all text that the first key replaces.
3. While either is open it has the mouse, the wheel and the keyboard, as the picker has. It closes when the screen closes, or when its section is gone.
4. Log lines: `window: request N/S ITEM MIN-MAX|MIN-inf`, `window: request conflict with slot S`, `window: section N group NAME xM`, `window: group NAME deleted`.
5. Script: `{"request_field": "min"|"max"|"confirm"}`, `{"request_slider": ["min"|"max", POSITION]}` (over the handle when POSITION is null, else where a press-and-drag puts it at that position), `{"group_field": "name"|"multiplier"|"confirm"}`, `{"group": [NAME, "row"|"delete"]}`; the present `{"pick": NAME}`, `{"type": TEXT}` and `{"key": …}` work in both, with `return` added.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/equipment` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no case in `cases.json` is changed. One commit each for LO0, LO1 and LO2. No Factorio runs by the coder. Rules go by prototype type and fields, never by name.
