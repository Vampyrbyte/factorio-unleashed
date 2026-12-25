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

**Hand and window:** a click outside the window changes nothing, with or without F: while the window is open the mouse does nothing in the world (no build, mine, throw, fast transfer, hover or preview); walking and the other keys work.
E closes the window and F stays in the hand; E again opens it. Q empties the hand (back into the inventory).

**The game's `stack_transfers` from a script** (nothing open in the game): to the player, ammo goes to a free ammo slot and belts go nowhere (an empty list); to the trash inventory it reports a move but nothing moves. After a script's own move (`transfer_stack`) the game re-sorts within a few ticks.

## IV0: the bridge's Shift and Ctrl clicks reach the trash (`Unleashed-Bridge`, `mod/scripts/inventory.lua`)

`M.xfer` without `u`:
1. From `main`: guns, ammo and armour go to their slots as now; what isn't taken there, and everything else, goes to the character's trash, when it has slots and room. From `trash`, `guns`, `ammo` and `armor`: into the main inventory as now.
2. With a player: when `stack_transfers` answers with an empty list (nothing moved), go on with the bridge's own path below it instead of stopping there. An answer that isn't empty ends it as now.
3. `all` and `allhalf` take the smaller half of each stack for `allhalf`, as `half_of` does. From an empty slot with no screen open: nothing (the game does nothing).
4. "Nowhere to put that" stays for what moved nowhere.
`PROTOCOL.md`'s `xfer` line says so. Tests in the existing style for: belts to the trash and back, half, all, allhalf (10,10,10,5: 17), ammo to a free ammo slot and to the trash when there is none, a full trash, no trash slots; with a player whose `stack_transfers` answers an empty list, and without a player.

## How our hand works

The bridge has no hand: what the client holds stays in the inventory on the bridge's side, and `slots` shows it. So the window hides it. `Hand` gets `stack: Option<HandStack>`:

```rust
pub struct HandStack { pub role: Role, pub slot: u32, pub n: u32 }   // slot from 1; Role is protocol's
```
None is today's meaning: all the character has of the item.

- **Set** by taking a stack in the window (`from_slot` becomes None then). **Reset** by `clear`, `take`, `quickbar` and `pipette`. While the window is open, None with an item in the hand is turned into the first main slot with the item and that slot's whole count
  (on opening, and after a quickbar, number key or Q take). An item the character has none of stays None: the window hides nothing, a left click on a filled slot takes that stack, every other click with it does nothing.
- **Shown:** a slot's count less what the hand holds of it. All of it held: the hand's slot (orange, hand picture). Part of it held: the rest.
- **Waiting for the answer:** a click that sends a command changes neither the hand nor the slots. It leaves `Pending { after: hand state, since: Instant }`; the next `slots` message applies `after` and then the finding rule. No `slots` within 1 s (the bridge sends none when nothing changed): it is dropped and the hand stays as it was.
  While it waits, clicks on slots are ignored. A click that sends nothing (taking, putting back) works at once. `now` is passed in, so that this can be tested.
- **What each click sends, and the hand after it** (F of `n` from `(role, slot)`):
  - take: nothing. Half: nothing, `n` = the bigger half.
  - F's own slot: left puts all back (hand empty), right puts one back (`n` - 1, at 0 empty); nothing sent.
  - left on an empty slot: `move` with `n` (0 when it is the whole stack); hand empty after.
  - right on an empty slot or the same item with room: `move` with 1; `n` - 1 after.
  - left on the same item with room `r` (`GuiDb::stack_sizes` less the slot's count): `move` with min(`n`, `r`); `n` less that after. No room (either button): nothing.
  - left on another item: F is its whole slot: `move` with 0, after it the hand has the clicked item, all of it, at F's old role and slot. F is only part of its slot: nothing sent, the hand takes the clicked stack.
  - onto a slot filtered to another item: nothing.
  - Shift and Ctrl clicks: `xfer`; the hand stays. On an empty slot and on F's own slot: nothing. Ctrl on F's item elsewhere: nothing.
  - middle: `inv_filter`, main slots only; the hand stays.
- **Finding rule** (on every `slots`): the slot still has the item with at least `n`: nothing changes. Else the first slot of the role with the item and at least `n`; else the first with it, `n` cut to its count; else the other role in the same way; else the hand empties.
- `hand_ran_out` (`game.rs`) is skipped while `stack` is set, and `hand_seen` is reset; the finding rule does its work.
- **In the world:** `Game::hand_hs() -> Option<u32>` gives the stack's slot when it is in the main inventory, else what `held_slot` gives now. All places that send `hs` use it: drag build, fast transfer, drop, `build_json_of` (`game.rs`), repair, throw, floor laying (`main.rs`). `stack` stays; the finding rule keeps it right.
  Closing the window with a stack held from the trash empties the hand.
- The count beside the mouse is `stack.n`, else as now.
- Quality isn't told apart yet (the client's slots leave it out): out of scope.

## IV1: data (`protocol`, `world`, `assets`)

1. `ServerMsg::Slots` gets `trash: Option<Vec<Slot>>` and `filters: Vec<(u32, String)>` (from `fl`, empty when absent) beside `main`. `World::trash_slots`, `World::main_filters`. A role missing from `l` keeps what the world had, as `main` does now; `fl` always replaces when `main` is there.
2. `Command::Move { from: Role, fi: u32, to: Role, ti: u32, n: u32 }` (`{"t":"move","from":"main","fi":4,"to":"trash","ti":1,"n":1}`, no `n` when 0), `Command::Transfer { from: Role, fi: u32, kind: TransferKind }`
   (`{"t":"xfer","from":"main","fi":1,"k":"stack"}`; `Stack`, `Half`, `All`, `AllHalf` -> `stack`, `half`, `all`, `allhalf`), `Command::InventoryFilter { slot: u32, item: String }` (`{"t":"inv_filter","i":5,"item":"..."}`). `Role { Main, Trash }` lives in `protocol`. The name `HeldStack` is taken there: the hand's new type is `HandStack`.
3. `GuiDb` gets `sprites: HashMap<String, Layer>` from `utility-sprites.default` (`filename`, `width`/`height` or `size`, `x`, `y`, `scale`, `tint`; those of another form are left out) and `stack_sizes: HashMap<String, u32>` (every item-like prototype with `stack_size`). Tested against the dump: `hand_black`, `empty_trash_slot` and `close` in `sprites`, `inventory_slot`, `filter_inventory_slot` and `close_button` in `buttons`, `inside_shallow_frame` in `frames`, iron-plate 100.

## IV2: the window (`app/src/inventory.rs`, `quickbar.rs`, `main.rs`, `keybinds.rs`)

1. `Control::OpenCharacter`, `open-character-gui`, default E. It opens and closes the window. Escape closes an open window; without one it does nothing, as now. The window closes on death. Not with `--spectate` or offscreen.
2. `inventory::Layout::new(window, scale, main_slots, trash_slots, bar_height)`: pure, tested: the rectangles above and `hit(point) -> Option<Hit>` with `Hit::Slot { role, slot }` and `Hit::Window`. Its scale is min(`scale`, W / window width, (H - bar height) / window height); its origin is rounded down to whole pixels.
   Without trash slots the window is 448 wide (one panel). The panels are 496 + 40 x max(0, main rows - 11, trash rows - 3) high, both the same.
3. Drawing with `Ui`: the window's frame `frame`, the panels, titles, slots, icons, counts, filters, the hand's slot; then the quickbar as now; the hand's item last of all, over both. `Bar::update` and `Window::update` each keep their own quads and `Key` and say whether they changed; the hand's item becomes a third part of the same kind
   (moved out of the bar's `draw`; its key has the item, `n` and the mouse). `main.rs` joins the three lists in that order (window, bar, hand) and calls `set_ui` once when any of them changed.
   `HandStack` and `Hand::stack` are added here already (always None until IV3), and the drawing takes them into account. Until IV3 the window takes the mouse and does nothing with it.
   The label "Trash slots" is `default-bold`, white. Text: "Character" and "Trash slots" in English for now (the game's words come with the tooltips).
4. A close button (`close_button`, `utility-sprites` `close`, 24 x 24, its right edge at the last panel's right, middle on the title line) closes it.

### IV2, second round (from the first pictures beside the game's, 54642aa)

Places, slots, icons, counts, hover and titles match. To fix:
1. The panels are too dark (the frame's 45 grey instead of the game's lighter panel): `inside_shallow_frame`'s base is an `outer` piece with its own `center`. An outer piece with a `center` draws that centre over
   its (moved) rectangle; without one the middle stays empty, as now for the shadows and glows.
2. The empty trash slots' icon is too bright: draw it at 0.25 opacity (measured: 90 grey over the slot's 44, from a picture of 225).

## IV3: clicks (`app`)

1. Pure and tested row by row of the table and of "What each click sends":
   `inventory::click(button: Button, with: Modifiers, hand: &Hand, at: (Role, u32), view: &SlotsView) -> Option<Click>`, with `SlotsView { main: &[Slot], trash: &[Slot], filters: &[(u32, String)], stack_sizes: &HashMap<String, u32> }`,
   `struct Click { send: Option<Command>, after: HandAfter }`, `enum HandAfter { Same, Empty, Holds { item: String, stack: HandStack } }`, `enum Modifiers { None, Shift, Ctrl }` (both held: nothing). None is "nothing happens". `Button` is the quickbar's.
   The finding rule and `Pending` are in `hand.rs`, tested with sorted and unsorted `slots`, a refused command, and a `slots` that comes late.
2. The window takes the mouse as the bar does (`Held`, `over_bar`): while it is open, everywhere on the screen: generalise that gate to "the interface has the mouse". Everything QB3b lists applies: held mining and floor drags pause, releases are swallowed, nothing is hovered beneath, drops do nothing. The bar works while the window is open: left on an empty bar slot with a stack held from the inventory sets the slot and the hand keeps it.
3. Movement and other keys work with the window open, as in the game.

### IV3, review round (decided after the review of IV0 to IV3)

1. **Fast transfer with a window stack.** `fast_command` (`game.rs`) counts a drag from the hand's stack as `min(stack.n, what its slot has)`
   (`hand::window_drag_count`), not `hand_left`. A take in the window forgets `hand_left`, also for the same item. The `fst` answer
   lowers `stack.n` by what went in: the count the drag was sent with, less `left` (`hand::after_fast_drag`). Its remembered counts go down too,
   unless `slots` came since the drag began (their falls already took the count off).
2. **The hand's count falls with use.** `HandStack` remembers `held` (its slot's count) and `total` (the item's total in its role) as last seen.
   On every `slots`, when the stack's own slot still holds the item, or is empty now, and both `held` and `total` fell, `n` falls by the smaller
   of the two falls (`hand::used_since`). At 0 the hand refills with the first main slot with the item, its whole count; with none, the hand
   empties. Otherwise the finding rule as before (a re-sort leaves the total alone, so it is no use). The counts seen are taken again after every
   settle, after a take, and after a waiting click's `after` is applied (the client's own move or transfer is not a use). A whole stack of 50 with
   one built is 49 in the same slot.
   Reading taken: "the own slot still has the item" includes "is empty now", because a stack's last item used must still refill (step 2 says so).
3. **Focus loss** forgets the window's held buttons (`inventory_held.forget()`), beside `bar_held.forget()`.
4. **The waiting click** (`hand_pending`) is dropped by every other change of the hand: closing the window, a bar click, a number key, Q, the pipette,
   death, and an `fst` answer (`cancel_hand_wait`). A change counts when the item, the stack or the quickbar slot changes; a turn or a flip does not.
   When the click's `after` is applied, only its item, stack and quickbar slot are set: the direction and the flip stay the hand's own.
5. **An emptied hand** (the finding rule or the use rule empties it) does what `hand_ran_out` does: building stops and "hand: empty" is logged
   (through `take_hand_given_away`).

Tests: five of nine held, used one by one, refills at zero; three stacks of 50 (49 in the same slot, then the next stack); a use and a re-sort
in the same slots (the finding rule); 25 of 50 into a chest (`window_drag_count`, `after_fast_drag`, with and without slots seen); the last item
used; a turned hand keeps its direction through a waiting click; a client move is no use.
Not done: the two optional cases (half a stack, window shut, Ctrl+click on a chest; building with a half stack). They need the world's fast transfer
drag, which the harness can't check yet; left for a later step.

## IV4: script, harness, cases

1. Script step `{"inventory": N}` (main slot N) and `{"trash": N}`: the mouse over that slot; an error in the log and no move when the window isn't open. `click` takes an optional `"with": "shift" | "ctrl"` in the same step (the only step with two keys), held from the press to the release.
2. `control.lua`: the state reply gains `trash` ({NAME: COUNT}), `slots` ({"N": [NAME, COUNT]} of the main inventory) and `filters` ({"N": NAME}); `expect` may have each, judged in `auto.py`: `trash` is the whole content by name, absolute; `slots` and `filters` are absolute for the slot numbers named, null for an empty slot or no filter, others unchecked. A setup with `items` also empties the trash and clears the filters.
3. Cases: open, take a stack and build with it; half; one by one onto an empty slot; swap keeps every item; Shift + left to the trash and back; Ctrl + left; filter set and cleared; a click on the window builds and mines nothing beneath; E closes and the stack stays in the hand. Total items never change, but for the one that builds (-1).

Checks for each: fmt, clippy, all tests; IV2 to IV4 also `build --release`, IV4 `auto.py --self-test`. No Factorio run by the coders. After IV2 a picture beside the game's.
