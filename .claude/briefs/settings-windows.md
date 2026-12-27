# Inserters, splitters, turrets, vehicles, reactors: their windows (phase 4, step 3, third part)

**Draft: measurements only. Not ready for a coder** (places in pixels, interfaces, steps and tests are still to be written).

Builds on `machine-windows.md` (same frame, slots, bars, clicks). New here: checkboxes, two- and three-way switches, a slider and the item picker.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**Windows with the character's inventory on the left:** inserters, turrets, vehicles, a reactor. **Without it** (one panel, like the recipe chooser's): splitters, a heat exchanger (only its temperature), a storage tank, a pump.

| window | below the preview |
|---|---|
| inserter | the hand's slot (empty: a hand picture); a burner inserter's fuel row; "Use filters" with five filter slots at the right, under it the switch Whitelist / Blacklist; "Override hand size" with a slider and a number box |
| splitter | "Input priority" with the switch Left / Right; "Output priority" with the same and "Filter" with one slot |
| ammo turret | the ammo slots; "Target priorities" with a row of slots; "Ignore unlisted targets" |
| electric and fluid turret | the same without ammo |
| car, tank | fuel row; a gun's picture over each ammo slot; "Trunk" with its slots; a tank also has an equipment grid button and a logistics panel at the right |
| reactor | fuel row with the burnt slot; a red bar with "Temperature: 129.73 °C" |

**Inserter clicks**

| click | result |
|---|---|
| "Use filters" | on or off; filters and mode are kept |
| switch or filter slot while filters are off | nothing |
| switch | whitelist to blacklist and back; the chosen word is orange, both grey while off |
| left on a filter slot, empty hand | the picker opens; the slot stays orange |
| left on a filter slot, item held | that item is the filter, also over another one; the same item may stand in two slots; the hand keeps its stack |
| right on a filter slot, item held or not (Shift the same) | cleared |
| middle; Shift + left on an empty slot | nothing |
| "Override hand size" on | the largest size (3 for a fast inserter there); off: 0 |
| slider | whole steps, at once |
| number box | a click with a typed 1 and Enter changed nothing in our run: not understood, so leave it as a display |

**Splitter clicks**

| click | result |
|---|---|
| "Input priority" / "Output priority" on | left; off: none |
| the switch's left or right part | that side, also while the box is off (it turns on) |
| the knob in the middle | none (the box turns off) |
| the word Left or Right | that side while the box is on, nothing while it is off |
| filter slot | see the picker |
| a filter picked while the output priority is none | the filter, and the output priority goes to left |
| the output priority goes to none (box or knob) | the filter is gone too; on again: left, without a filter |

**The picker.** Title "Set the filter", search and close button, the crafting panel's tabs and grid with ten to a row, one row for each subgroup, items (not recipes) in the game's order. Its bottom left corner is at the clicked slot's top left.
- Opened on a set slot, that item's cell is orange. Hovering shows the item's box.
- Left on an item sets it and closes the picker.
- Escape closes only the picker. A click outside it closes only the picker and does nothing else.
- With no filter while filters are on, a whitelist inserter's status is "No filter".

## Sent by the bridge (`docs/PROTOCOL.md`)

`gui.ins` (slots, filters, `use`, `m`, `st`, `sp`, `h`), `gui.spl` (`i`, `o`, `f`), `tc` and `tmax`, the roles `turret_ammo`, `trunk`, `car_ammo`; commands `set_inserter`, `set_splitter`, `set_targets`.
`set_splitter` sets only the fields it is given: whether the game itself couples filter and output priority when they are set by script is to be checked, else the client sends both.
To check before the brief is written: the largest hand size, and whether the client has the item list with groups and order (the picker needs it; recipes' groups are not enough).

## Order

1. Reactor, heat exchanger, ammo turret, car and tank: `reactor-turret-car-windows.md`.
2. Checkbox, switch, slider and the picker, with splitters and inserters (this brief). The splitter's window has one panel (`Layout`'s `alone`).
3. Later: target priorities, a tank's logistics and equipment, storage tank, pump.
