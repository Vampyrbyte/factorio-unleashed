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
  The measured character has 90 slots, nine rows. Iron chest: 32 slots and the X are four rows; the panel is 408 high because of the character's nine rows (36 + 360 + 12); with 80 slots both sides come to 368. Steel chest: 48 and the X, five rows, also 408.
- Preview: a floor of 32 x 32 squares, a light square's middle at the preview's middle, alternating light and dark; dark goes from grey 33 at the top to 76 at the bottom, light is 12 more. The entity in the middle.
- Lamp: `utility-sprites` `status_working` (green) for "Normal", `status_not_working` (red) for a requester chest "Out of logistic network".
- Slots over the limit: style `closed_inventory_slot` (orange-red), also hovered. The button: `inventory_limit_slot_button` with the picture `set_bar_slot`; its `selected` look while aiming or while a limit is set, hovered its `hovered` look.

**Clicks on slots, with a chest open.** The table of `inventory.md` holds for chest slots and main slots, with these differences:

| click | result |
|---|---|
| Shift + left / right on a main slot | that stack / its smaller half to the chest |
| Shift + left / right on a chest slot | that stack / its smaller half to the character |
| Ctrl + left / right on a filled slot | every stack of that item / the smaller half of each, to the other side |
| Ctrl + left / right on an empty slot | everything / the smaller half of every stack, to the other side (what fits; the limit holds) |
| middle on a chest slot | nothing |
| any plain left or right click on a slot over the limit | as on any other slot: put, put one, merge, swap, take (measured with the limit at 3) |
| Shift + left to a chest whose slots below the limit are full | nothing: only transfers and machines stop at the limit |

A chest isn't sorted: a stack stays where it was put. E closes the window (not opening the character's), and a stack taken from the chest stays in the hand. Escape closes it too.

**The limit button:**
- No limit set: a left click starts aiming (nothing sent). While aiming, the slots from the hovered one to the last are drawn as over the limit; a left or right click on a slot sets the limit there (that slot is the first one closed) and ends the aiming.
- A limit set: a left click takes it away, without aiming. A right click does nothing. The hand doesn't matter.
- Not measured, our choice: a click on the button while aiming, a click elsewhere and closing end the aiming; Shift and Ctrl clicks work as always and don't end it.

## CH1: data (`protocol`, `world`, `assets`)

1. `ServerMsg::Gui(Box<GuiState>)` from `gui`: `GuiState { unit: u64, proto: u32, kind: String, status: Option<String>, slots: Vec<(String, Vec<Option<(String, u32)>>)>, bar: Option<u32>, closed: bool }`. Wire keys `u`, `p`, `kind`, `status`, `slots`, `bar`, `closed`.
   `slots` is an object from role to a list in the form of the `slots` message (its reading function, factored to take the list); an empty object may come as `{}` or `[]`. `{"t":"gui","u":5,"closed":true}` has only `unit` and `closed` (`proto` 0, `kind` empty). Other fields are ignored; an unknown role is kept by its name.
2. `World::screen: Option<GuiState>`: the last one; `closed` for the same unit clears it, and so does `welcome`.
3. `Role::Chest` (`chest`). `Command::Open { target: Target }` (`{"t":"open","u":..,"p":..,"x":..,"y":..}`, written as `fast` writes its target), `Command::CloseScreen` (`close`), `Command::SetBar { unit: u64, n: u32 }` (`set_bar`).
   `Command::Move` and `Command::Transfer` get `unit: Option<u64>`, sent as `u` when there. All of these are as reliable as `Move` is now.
4. `bar` is how many slots machines may use; the bridge sends it for every chest that can have a limit, and it equals the number of slots when none is set. So: the limit button shows when `bar` is there; a limit is set when `bar` is less than the slots; slots numbered above `bar` are over the limit; a click on slot k sends `n` = k - 1; taking the limit away sends `n` = the slots.
5. `Words` gets `entities` and `entity(name)`: add `"entity"` to `ensure_words`' `kinds`. A cached words file is accepted only when it parses and has the key `"entity"` (else it is made again once, as an unreadable one is now).
6. `sprite_layer` (`assets/src/gui.rs`) accepts `size` as one number or as `[w, h]`, so that `status_working` and `status_not_working` are in `sprites`. Test.

## CH2a: the window's layout and drawing (`app`)

1. **One window, two kinds.** `inventory::Window` keeps `open: bool` for the character's; the new module `app/src/chest.rs` has the chest window: `Layout` (pure: panels, slots by role, limit button, close, `hit`), its own hit type, `Aim`, `Key` and drawing. What both draw (a panel, a slot with the hand's part, the close button, titles) is shared by functions, not copied. Only one of the two is open at a time.
2. The status text is looked up in `words.ui` with (`entity-status`, the bridge's status with `_` as `-`), not with `ui()`, which gives the key when it is missing; missing: no text. No status: `normal`. `normal` and `working` have the lamp `status_working`, every other status `status_not_working`.
3. The preview: the floor's squares are fills, each one grey (by its middle's height), cut to 400 x 152. The entity: `Graphics::entity_picture(name)` (`resolve_layers` with `Selector::default()`), reached through `Game`, drawn by a new `Ui::picture(out, layers, middle, s)`: a layer's size is `[rect.w, rect.h] * layer.scale * s`, centred on `middle + shift * 32 * s`; shadow layers are left out.
4. Tooltips for chest slots as for main slots; `tooltip::Subject` gets `Text(String)`, a dark box as a tab's, for the limit button: `ui("gui", "set-inventory-bar-title")`.
Tests: every measured place for 90 + 32 and 90 + 48 slots, 80 + 32 is 368 high, no `bar`, a small window that shrinks it, hits.

## CH2b: opening and closing (`app`)

1. **Opening.** New control `OpenGui` (`open-gui`, default left mouse button). In `input()`, after `bar_input` and before `build_input`: a press opens `game.building_target()` when its prototype type is `container` or `logistic-container`, its `unit` isn't 0, no window is open, not in the map view, not dead, not spectating, and the hand is empty or its item does nothing on a left click.
   That last test is a `Game` method: `building.item_entity(item)` is None, `floor_items` has no such key, `repair_tools` doesn't contain it, and `held_capsule()` is None. A press that opens returns there and starts nothing else.
2. It sends `open` and sets `waiting: Option<(u64, Instant)>`. The window opens only on a `gui` message received after that, for that unit, with a `chest` role. 1 s without: `waiting` is dropped. A second press sends again. A `gui` when nothing is waiting and no chest window is open is ignored (one still on its way must not open a closed window), and one for another unit too.
3. **Closing:** E, Escape, the close button, death (the direct `set_open(false)` in `main.rs` as well), `closed` from the bridge, and no `gui` for 3 s. All but the bridge's send `close`. All set `World::screen` to None. E with the chest window open only closes it. The 3 s are tested with passed-in times.
4. `window_covers`, `window_input`, the wheel, the tooltip's hover and `script_window` ask the chest window first; it takes the wheel and does nothing with it. The search exists only in the character's window.
5. Log lines, with the prototype's name: `window: chest iron-chest open`, `window: chest closed`.

## CH3: clicks

1. `SlotsView` gets `chest: &[Slot]` and `unit: Option<u64>`; `click` handles `Role::Chest`: `unit` goes with every `Move` and `Transfer` while a chest is open. Ctrl on an empty slot sends `All`/`AllHalf` when a chest is open, and nothing otherwise as now. With a chest open the character's trash isn't shown.
2. **The hand's stack from a chest.** `struct Slots<'a> { main, trash, chest: &'a [Slot] }` with `get(role)`, taken by `settle`, `slots_arrived`, `remember_counts` and `fix_stack` (`chest` empty when none is open). For a chest stack:
   - no "use" rule (`used_since` is only for the character's): machines use a chest's items, not the hand. The finding rule looks in the chest, then in main; `n` is cut to what is there.
   - `slot_of` gives None when the item is the stack's and its role is `Chest` (not the first main slot).
3. **Waiting for the answer.** `Pending { after, since, need_slots: bool, chest_before: Option<Vec<Slot>> }`: `need_slots` when main or trash takes part in the click, `chest_before` when the chest does. A `slots` message answers the first (the bridge sends it only on a change). A `gui` answers the second only when its chest list differs from `chest_before`: one sent before the bridge saw the click is unchanged.
   `after` is applied when both are met; until then neither message runs `settle`. After 1 s it is dropped as now. Without a waiting click `settle` runs after each `gui` as after each `slots`. Tests: an unchanged `gui` leaves the hand waiting; `slots` before `gui` and the other way round; a swap between chest and main.
4. **Closing with a chest stack in the hand** (`pending.after`'s stack when a click is waiting): the target is the first empty main slot without a filter, or whose filter is that item. Send `move` (`n` as for a part or a whole stack), then `close`. Clear the hand at once and set a `Pending` (only `need_slots`) that holds the main slot's stack; this closing must not call `cancel_hand_wait` afterwards.
   Without a target slot, or when the bridge closed the window, the hand empties.
5. The limit button as measured: `chest::press_bar`, `chest::Aim`, pure and tested. After `set_bar` the drawing follows the next `gui`.

## CH4: script and cases

1. Script steps `{"chest": N}` (the mouse over chest slot N) and `{"limit": true}` (over the limit button), as `{"inventory": N}`: an error in the log when no chest window is open. `{"inventory": N}` works in both windows. Opening is `{"mouse": ..}` and `{"click": "left"}`.
2. State request and reply (`control.lua`, `auto.py`): as with `floors`, the request gets `chest: [dx, dy]`, sent when `expect` names `chest_slots` or `chest_bar`; the reply has `chest_slots` in the shape of `slots`, and `chest_bar` = `get_bar() - 1`. A case's `place` entry pre-fills its chest with `insert` (`[[NAME, COUNT], ...]`, there already).
3. Cases (chest pre-filled, character at the known ground): open and take a stack; half and one by one; Shift + left both ways; Ctrl + left on an empty chest slot takes all; Ctrl + left on an empty main slot gives all up to the limit; set the limit, then remove it; E with a stack in the hand keeps it and it can be built from; walking out of reach closes the window; a click with a belt in the hand opens nothing.
   Items in chest and character together never change (but for the one built).

Checks for each: fmt, clippy, all tests; CH2a to CH4 also `cargo build --release`, CH4 `auto.py --self-test`. No Factorio run by the coder. One commit for each part (CH1, CH2a, CH2b, CH3, CH4).
