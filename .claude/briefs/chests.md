# Chests: the first window of an entity (phase 4, step 3, first part)

Goal: a left click on a chest opens a window like the game's, with the character's slots left and the chest's right; every click does what it does in the game, and the slot limit (the red X) works.
Not here (own briefs later): machines, logistic requests with a chest's own trash slots, storage filters, circuit settings, the search and network buttons in the title line, sounds, a moving picture of the entity.
Client only: the bridge does all of this already (`open`, `close`, `gui`, `move`/`xfer` with `u`, `set_bar`; `docs/PROTOCOL.md`, "Machine screens"). Builds on `inventory.md`, `tooltips.md`.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**Places.** Two panels of 424 as in the character window (edges and gap 12, title line 40), centred the same way. Panel height: the taller of the two contents plus 12, no other minimum.
One title: the entity's name, style and place as "Character" in the character window. The close button as there.
- Left panel: "Character" (style `default`, white) with its middle 18 below the panel's top, 12 in; slots from (12, 36), ten to a row.
- Right panel: the status lamp (16 x 16) with its middle at (20, 18) and the status text (`default`, white) from x = 32 on the same line. The preview: 400 x 152 at (12, 36). The slots from (12, 196), ten to a row.
  After the last slot, as one more cell, the limit button, when the chest has a limit (`bar` sent).
  Iron chest: 32 slots and the X are four rows; the panel is 408 high because of the character's nine rows (36 + 360 + 12). Steel chest: 48 and the X, five rows, also 408.
- Preview: a floor of 32 x 32 squares, one square's middle at the preview's middle, alternating light and dark; dark goes from grey 33 at the top to 76 at the bottom, light is 12 more. The entity in the middle.
- Lamp: `utility-sprites` `status_working` (green) for "Normal", `status_not_working` (red) for a requester chest "Out of logistic network".
- Slots over the limit: style `red_inventory_slot` (orange-red), also hovered. The button: `inventory_limit_slot_button` with the picture `set_bar_slot`; its `selected` look while aiming or while a limit is set, hovered its `hovered` look.

**Clicks on slots, with a chest open.** The table of `inventory.md` holds for chest slots and main slots, with these differences:

| click | result |
|---|---|
| Shift + left / right on a main slot | that stack / its smaller half to the chest |
| Shift + left / right on a chest slot | that stack / its smaller half to the character |
| Ctrl + left / right on a filled slot | every stack of that item / the smaller half of each, to the other side |
| Ctrl + left / right on an empty slot | everything / the smaller half of every stack, to the other side (what fits; the limit holds) |
| middle on a chest slot | nothing |
| left with F on an empty slot over the limit | the stack goes there |

A chest isn't sorted: a stack stays where it was put. E closes the window (not opening the character's), and a stack taken from the chest stays in the hand. Escape closes it too.

**The limit button:**
- No limit set: a left click starts aiming (nothing sent). While aiming, the slots from the hovered one to the last are drawn as over the limit; a left or right click on a slot sets the limit there (that slot is the first one closed) and ends the aiming.
- A limit set: a left click takes it away, without aiming. A right click does nothing. The hand doesn't matter.
- Not measured, our choice: a click on the button while aiming, a click elsewhere and closing end the aiming; Shift and Ctrl clicks work as always and don't end it.

## CH1: data (`protocol`, `world`, `assets`)

1. `ServerMsg::Gui(Box<GuiState>)` from `gui`: `GuiState { unit: u64, proto: u32, kind: String, status: Option<String>, slots: Vec<(String, Vec<Slot>)>, bar: Option<u32>, closed: bool }`. `slots` is an object from role to a list in the form of the `slots` message (reuse its reading); an empty object may come as `{}` or `[]`.
   `{"t":"gui","u":5,"closed":true}` has only `unit` and `closed`. Other fields are ignored. An unknown role is kept by its name.
2. `World::screen: Option<GuiState>`: the last one; `closed` for the same unit clears it. `World::screen_at` isn't needed: the app keeps the time (CH2.4).
3. `Role::Chest` (`chest`). `Command::Open { target: Target }` (`{"t":"open","u":..,"p":..,"x":..,"y":..}`, written as `fast` writes its target), `Command::CloseScreen` (`close`), `Command::SetBar { unit: u64, n: u32 }` (`set_bar`, `n` slots stay open; the inventory's size: no limit).
   `Command::Move` and `Command::Transfer` get `unit: Option<u64>`, sent as `u` when there. All of these are as reliable as `Move` is now.
4. `Words::entity(name)`: names of entities from the same dump (`entity-locale.json`), kept in the words file. A cached words file without entities is made again once (as an unreadable one is now). The status text is `ui("entity-status", key)`, `key` being the bridge's status with `_` as `-`; when the words have no such key the line shows no text and the lamp only.
   The bridge's name for a chest out of a network differs from the words' key (`out-of-logistic-network`): map `not_connected_to_logistic_network`, should it come, to it.

## CH2: the window (`app`)

1. **One window, two kinds.** `inventory::Window` keeps `open: bool` for the character's; new module `app/src/chest.rs` has the chest window: `Layout` (pure: panels, slots by role, limit button, close, `hit`), `Aim`, its own `Key` and drawing. What both draw (a panel, a slot with the hand's part, the close button, titles) is shared by functions, not copied. Only one of the two is open at a time.
   Everything that asks "does the window have the mouse" (`window_covers` and what uses it) covers both. The search and crafting exist only in the character's.
2. **Opening.** New control `OpenGui` (`open-gui`, default left mouse button). A press opens the hovered entity when: its prototype type is `container` or `logistic-container`, it has a unit number, no window is open, the mouse isn't on the interface, not in the map view, not dead, not spectating, and the hand is empty or holds an item that neither builds, lays a floor, repairs nor is a capsule.
   It sends `open` and does nothing else; the window opens with the first `gui` that has `slots.chest`. A second press while waiting sends again. A press that opens doesn't start anything else (building, mining, the free camera's drag stays as it is).
3. **Closing:** E, Escape, the close button, death, `closed` from the bridge, and no `gui` for 3 s. All but the bridge's send `close`. E with the chest window open only closes it.
4. The app gives `Window` the time of the last `gui` for the 3 s; tested with passed-in times.
5. Tooltips for chest slots as for main slots, and for the limit button the text `ui("gui", "set-inventory-bar-title")` if the words have it (find its section in the install's `core.cfg`; a dark box as a tab's).

## CH3: clicks

1. `SlotsView` gets `chest: &[Slot]` and `unit: Option<u64>`; `click` handles `Role::Chest`: `unit` goes with every `Move` and `Transfer` while a chest is open. Ctrl on an empty slot sends `All`/`AllHalf` when a chest is open, and nothing otherwise as now. With a chest open the character's trash isn't shown.
2. **The hand's stack from a chest.** `HandStack::role` can be `Chest`. `settle` and `slots_arrived` take `Slots { main, trash, chest }` with `get(role)`. For a chest stack:
   - no "use" rule (`used_since` is only for the character's): machines use a chest's items, not the hand. The finding rule applies within the chest, then main; `n` is cut to what is there.
   - `slot_of` gives none for it, so nothing builds from it (the window is open anyway).
3. **Waiting for the answer.** `Pending` remembers which messages it needs: `slots` when main or trash takes part in the click, `gui` when the chest does. It is applied when all it needs have come since it was made; until then `settle` isn't run. After 1 s it is dropped as now. (`gui` also comes every half second: one that was sent before the bridge saw the click gives a stale count for a moment. That is all right, because the finding rule repairs it with the next one; a test shows it.)
4. **Closing with a chest stack in the hand:** before `close`, `move` it into the first empty main slot (`n` as for a part or a whole stack); the hand then holds that slot's stack once `slots` has come (`Pending` with only `slots`, kept through the closing). Without an empty main slot the hand empties. When the bridge closed the window, the hand empties.
5. The limit button as measured: `chest::press_bar`, `chest::Aim`, pure and tested. After `set_bar` the drawing follows the next `gui`.

## CH4: script and cases

1. Script steps `{"chest": N}` (the mouse over chest slot N) and `{"limit": true}` (over the limit button), as `{"inventory": N}`: an error in the log when no chest window is open. `{"inventory": N}` works in both windows. Opening is `{"mouse": ..}` and `{"click": "left"}`.
   Log lines: `window: chest NAME open`, `window: chest closed`.
2. `control.lua`: the state reply has the setup chest's content by slot (`chest_slots`, as `slots`) and `chest_bar`; `expect` may name both, judged in `auto.py`. Look first at what the reply has for chests already, and use it.
3. Cases (chest pre-filled, character at the known ground): open and take a stack; half and one by one; Shift + left both ways; Ctrl + left on an empty chest slot takes all; Ctrl + left on an empty main slot gives all up to the limit; set the limit, then remove it; E with a stack in the hand keeps it and it can be built from; walking out of reach closes the window; a click with a belt in the hand builds or does nothing but opens nothing.
   Items in chest and character together never change (but for the one built).

Checks for each: fmt, clippy, all tests; CH2 to CH4 also `cargo build --release`, CH4 `auto.py --self-test`. No Factorio run by the coder. One commit for each of CH1 to CH4.
