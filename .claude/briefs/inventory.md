# The character window: inventory and trash (phase 4, step 2, first part)

Goal: E opens a window like the game's with the character's main inventory and trash slots, and every click on a slot does what it does in the game.
Not here (own briefs later): crafting and its queue, tooltips and names, logistic requests, guns/ammo/armour slots, sorting settings, dragging the window,
the filter picker. Builds on `quickbar.md` (`GuiDb`, `Ui`, `Layout`, `Held`, `mouse_button`).

## Measured in the game (2026-12-25, 1856x1016, interface scale 1, hybrid player, sorting on)

**Places.** The window is as wide as its panels and centred; vertically it is centred in the space above the quickbar (96 pixels there).
Panels are 424 wide, 12 apart, 12 from the window's edge; a title line of 40 above them (title text at x = panel, middle 20 below the window's top, style
`frame_title`: `heading-1`, 255,230,192); panels 496 high, 12 below them to the window's edge. With two panels the window is 884 x 548.
- Character panel (`inside_shallow_frame`): slots 40 x 40 from (12, 45) in the panel, ten to a row, as many rows as the inventory has.
- Middle panel (the game's Logistics, here with only the trash): its label "Trash slots" is bold at the panel's (12, 347) middle, slots from (12, 365), ten to a row.
  Shown only when the `trash` inventory has slots.
- Slots: `inventory_slot`; one with a filter `filter_inventory_slot` (blue); hovered, their `hovered` look. The slot the hand's stack came from: the `selected` look (orange)
  with the picture `utility-sprites.default.hand_black`, no item. Empty trash slots show `empty_trash_slot` in the middle. A filter on an empty slot: its item's icon faint, as the quickbar draws items you have none of.
  Icons and counts as in the quickbar.
- The hand's item with its count hangs at the mouse, over the window too.

**Clicks on a main slot** (F = stack in the hand):

| click | result |
|---|---|
| left, empty hand, filled slot | the whole stack in the hand |
| left, F, empty slot | the stack goes there (with sorting on the game re-sorts at once: it ends where it was) |
| left, F, same item | merges, what doesn't fit stays in the hand |
| left, F, other item | they swap: the hand has the slot's stack |
| right, empty hand, filled slot | half in the hand, the bigger half (30: 15; 7: 4) |
| right, F, empty slot or same item | one of the hand's goes there |
| right, F, other item | nothing |
| middle, filled slot without filter | the slot is filtered to its item (also with F: the slot's item, not the hand's) |
| middle, filtered slot | the filter is cleared |
| middle, empty slot, empty hand | the filter picker (not here: nothing) |
| Shift + left | that stack to the trash |
| Shift + right | the smaller half to the trash, at least 1 (1 of 1) |
| Ctrl + left | every stack of that item to the trash |
| Ctrl + right | the smaller half of each of its stacks (10,10,10,5: 17 moved) |
| Ctrl + left on an empty slot | nothing seen |
| Shift or Ctrl clicks with F | the same; the hand keeps its stack |

**On a trash slot:** left with F puts it there; left with an empty hand takes the stack; Shift + left sends the stack back to the main inventory. The rest of the table goes for it as well (not measured), without filters.

**Hand and window:** a click outside the window with F changes nothing. E closes the window and F stays in the hand; E again opens it. Q empties the hand (back into the inventory).
Nothing in the world is acted on by clicks on the window.

## How our hand works

The bridge has no hand: what the client holds stays in the inventory on the bridge's side, and `slots` shows it. So the window hides it. `Hand` gets
`stack: Option<HeldStack>`, `pub struct HeldStack { pub role: Role, pub slot: u32, pub n: u32 }` (slot from 1), `enum Role { Main, Trash }`; None is today's meaning: all the character has of the item.
- The window shows a slot's count less what the hand holds of it: with all of it held the slot is the hand's slot (orange, hand picture), with part of it the rest is shown.
- Taking: no command, only `stack`. Putting: `move` from `(role, slot)` to the clicked slot, with `n` when it isn't the whole stack. One: `n` = 1, and `stack.n` falls by 1; at 0 the hand empties.
- A click on the slot the hand's stack came from puts it back: no command, the hand empties; right adds one back (`n` - 1).
- Merge that doesn't fit: the client can't know the rest before the bridge answers: `stack.n` becomes the count left from the item's stack size (`StackDb` or the item's `stack_size` in the dump; the space is the stack size less the slot's count).
- Swap: `move` with no `n`; the hand then has the other item, `stack` = (the hand's old role and slot, the clicked stack's count). When the hand holds only part of a stack, no `move`: the old item just stays where it is and the hand takes the clicked stack.
- **Finding it again:** when new `slots` arrive the game may have re-sorted. If the slot still has that item with at least `n`, nothing changes. Else the first slot of the role with that item and at least `n`; else the first with that item, `n` cut to its count; else the hand empties.
  In the 1 s after a `move` or `xfer` was sent, a `slots` that doesn't have the item anywhere doesn't empty the hand yet.
- Any use in the world (build, drop, throw, fast transfer, lay, repair) works as now with the item, sends `hs` = the stack's slot when it is in the main inventory, and sets `stack` to None. A stack held from the trash can't be used in the world: those actions do nothing.
- The quickbar, number keys and the pipette set `stack` to None.
- The count beside the mouse is `stack.n`, else as now.

## IV1: data (`protocol`, `world`, `assets`)

1. `ServerMsg::Slots` gets `trash: Option<Vec<Slot>>` and `filters: Vec<(u32, String)>` (from `fl`, empty when absent) beside `main`. `World::trash_slots`, `World::main_filters`. A role missing from `l` keeps what the world had, as `main` does now; `fl` always replaces when `main` is there.
2. `Command::Move { from: Role, fi: u32, to: Role, ti: u32, n: u32 }` (`{"t":"move","from":"main","fi":4,"to":"trash","ti":1,"n":1}`, no `n` when 0), `Command::Transfer { from: Role, fi: u32, kind: TransferKind }`
   (`{"t":"xfer","from":"main","fi":1,"k":"stack"}`; `Stack`, `Half`, `All`, `AllHalf` -> `stack`, `half`, `all`, `allhalf`), `Command::InventoryFilter { slot: u32, item: String }` (`{"t":"inv_filter","i":5,"item":"..."}`). `Role` lives in `protocol`.
3. `GuiDb` gets `sprites: HashMap<String, Layer>` from `utility-sprites.default` (`filename`, `width`/`height` or `size`, `x`, `y`, `scale`, `tint`; those of another form are left out) and `stack_sizes: HashMap<String, u32>` (every item-like prototype with `stack_size`). Tested against the dump: `hand_black`, `empty_trash_slot`, `inventory_slot`, `filter_inventory_slot`, `inside_shallow_frame`, iron-plate 100.

## IV2: the window (`app/src/inventory.rs`, `quickbar.rs`, `main.rs`, `keybinds.rs`)

1. `Control::OpenCharacter`, `open-character-gui`, default E. It opens and closes the window. Escape closes an open window first; without one it does what it does now. The window closes on death. Not with `--spectate` or offscreen.
2. `inventory::Layout::new(window, scale, main_slots, trash_slots, bar_height)`: pure, tested: the rectangles above and `hit(point) -> Option<Hit>` with `Hit::Slot { role, slot }` and `Hit::Window`. When the window with its margin is wider or higher than the space above the bar, its scale is made smaller to fit, never larger than `scale`.
   More rows than fit the panel: the panel (and window) grows by 40 a row before that rule applies.
3. Drawing with `Ui`: the window's frame `frame`, the panels, titles, slots, icons, counts, filters, the hand's slot; then the quickbar as now; the hand's item last of all, over both. The bar and the window draw into one quad list with one `Key` each, so that `set_ui` gets both.
   Text: "Character" and "Trash slots" in English for now (the game's words come with the tooltips).
4. A close button (`close_button`, `utility-sprites` `close`, 24 x 24, its right edge at the last panel's right, middle on the title line) closes it.

## IV3: clicks (`app`)

1. A pure `inventory::click(button, modifiers, hand, slot contents, filter, stack size) -> Vec<Action>`, tested row by row of the table, and the hand rules above in `hand.rs`, tested with sorted and unsorted `slots`.
2. The window takes the mouse as the bar does (`Held`, `over_bar`): generalise that gate to "over the interface". Everything QB3b lists applies: held mining and floor drags pause, releases are swallowed, nothing is hovered beneath, drops do nothing. The bar works while the window is open: left on an empty bar slot with a stack held from the inventory sets the slot and the hand keeps it.
3. Movement and other keys work with the window open, as in the game.

## IV4: script, harness, cases

1. Script step `{"inventory": N}` (main slot N) and `{"trash": N}`: the mouse over that slot; an error in the log and no move when the window isn't open. `click` takes an optional `"with": "shift" | "ctrl"`.
2. `control.lua`: the state reply gains `trash` ({NAME: COUNT}), `slots` ({"N": [NAME, COUNT]} of the main inventory) and `filters` ({"N": NAME}); `expect` may have each. A setup with `items` also empties the trash and clears the filters.
3. Cases: open, take a stack and build with it; half; one by one onto an empty slot; swap keeps every item; Shift + left to the trash and back; Ctrl + left; filter set and cleared; a click on the window builds and mines nothing beneath; E closes and the stack stays in the hand. Total items never change in any of them.
   Whether the bridge's `xfer` goes to the trash with no screen open is not known: its code sends such stacks to the guns, ammo and armour when it has no player, and leaves it to the game when it has one. If the case fails there, that is the bridge's part to fix, in its own brief.

Checks for each: fmt, clippy, all tests; IV2 to IV4 also `build --release`, IV4 `auto.py --self-test`. No Factorio run by the coders. After IV2 a picture beside the game's.
