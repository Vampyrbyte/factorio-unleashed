# Choosing a quality in the item picker and in "Set request" (phase 4, step 3j)

Five parts, one after the other, one commit each: QP0 in the bridge, then in the client QP1a (data and marks), QP1b (the bar and the picker), QP1c ("Set request") and QP1d (script steps and cases), both on `auto/quality-picker` (from `auto/quality`). Builds on `settings-windows.md` (the picker), `logistics-panel.md` ("Set request") and `quality-stacks.md`; every rule there holds unless this brief says otherwise.

Not here: the recipe chooser's quality, the turret's targets and the pump's fluid (their pickers don't change), the search button, a picker for inventory slot filters and quickbar slots, hiding unresearched items in the picker.

## Measured

In the game with Space Age, hidden, 1856x1016, interface scale 1. The scene: a fast inserter with five filters, a splitter, a tank with requests.

**When the bar is there.** Only when the force has unlocked a quality besides normal. Then it shows every quality that isn't hidden, the locked ones too, lowest level first. With only normal unlocked the picker is as it is now: no bar, a click on an item sets it and closes.

**Places**, from the window's top left, `H0` the window's height without the bar. The bar makes the window 36 higher, so "Set request" is `H0 + 36 + 64` high and everything in its number row moves down by 36.

| part | place |
|---|---|
| the bar's frame, drawn as the grid's panel is, right under it | `[12, H0 - 12, 424, 36]` |
| comparator drop-down | `[19, H0 - 8, 56, 28]` |
| quality button k (from 0) | `[83 + 28 k, H0 - 8, 28, 28]`, the quality's icon in it |
| green button (the picker only; "Set request" keeps the one in its number row) | `[403, H0 - 8, 28, 28]` |
| the open list, row r (from 0) | `[19, H0 + 20 + 28 r, 56, 28]` |

The list has seven rows in this order: any quality (the utility sprite `any_quality`), `>`, `<`, `=`, `≥`, `≤`, `≠`. It lies over everything, the quickbar too, also past the window's bottom. When seven rows don't fit between the drop-down and the screen's bottom, the list opens upwards instead: its last row ends where the drop-down begins (row r at `[19, H0 - 8 - 28 (7 - r), 56, 28]`), over the grid. The drop-down shows the current sign, or the `any_quality` sprite. The current row has the look of a selected button, the one under the mouse the hovered look, the others are dark. The drop-down looks selected while its list is open. The chosen quality's button is selected; with "any quality" none is.

**The bar's state** is "any quality", or a quality and a comparator.

| action | state after |
|---|---|
| opened on a filter or a request | that filter's |
| opened on an empty slot | any |
| a quality is clicked while it is "any" | that quality, `=` |
| a quality is clicked otherwise (also the chosen one) | that quality, the comparator stays |
| "any quality" in the list | any |
| a comparator in the list while it is "any" | normal, that comparator |
| a comparator in the list otherwise | the quality stays |
| an item is clicked while the slot is empty, nothing is chosen and the state is "any" | normal, `=` |
| an item is clicked otherwise | unchanged |

"Empty" means no item: a slot that holds only a quality counts as empty here (measured: `> rare` alone, then any, then an item gives normal, `=`). The bar's parts work the same with Alt, Shift or Ctrl held, unlike the grid.

Nothing is sent by any of these. Escape with the list open closes only the list.

**Confirming in the picker with a bar.** A click on an item only chooses it (orange). The green button, the key that opens the character window (E), or a double click on an item sets the filter and closes. Return does nothing. Escape closes without a change.

- An inserter's or a splitter's filter may be a quality without an item: with no item but a quality the green button works and sets it. The slot then shows the mark alone, with the sign for a comparator other than `=`.
- With no item and "any quality" the green button is dark and does nothing.

- The key (E) with nothing to confirm closes the picker.

**The box** of a quality's button is one plain line, "Quality: Uncommon" (the words of `quality-selection-tooltip`, found by its key as the other words are), placed as a cell's box. The drop-down has none.

**Looks.** All are styles of `gui.buttons`, at scale 1:

| what | style | in it |
|---|---|---|
| drop-down | `dropdown_button`; selected look while open | the sign in `default-dropdown` in the look's font colour, left aligned at x 8, on the middle; or `any_quality`, 19 square at x 8, on the middle; the arrow (`dropdown`'s `icon`, 16 square) with its middle at x 44 |
| quality button | `tool_button` | the quality's icon, 16 square, on the middle |
| list row | `list_box_item`: its default, hovered and selected looks (a look it lacks comes from its parent, as for other styles) | the sign in `default-listbox` or `any_quality`, placed as in the drop-down. The signs are black on the drop-down and on the selected and hovered rows, white on the others: a style's empty colour table is black |
| green button | `green_button`, as in "Set request" | `check_mark` |

**The mark of "any quality".** A filter or request for any quality has the `any_quality` sprite where a quality's mark is. (`quality-stacks.md` says "shows the icon alone"; that was wrong.)

**"Set request".**

- Without an item the number row is disabled, whatever the quality is.
- With a comparator other than `=`, or any quality, the minimum is 0, its field and its handle are disabled, and only the maximum can be set. Changing back to `=` enables them; the minimum stays 0. A plain `=` request of 100 changed to `>` and back is 0, not 100.
- **Red items** are those another slot of the section asks for in a quality the bar's state also covers. They change at once with the bar. Slot 1 rare plates, slot 2 normal copper: "any" makes both red, rare only the iron, normal only the copper.
- The chosen item is orange even when it conflicts. Confirming a conflict gives the present message with the slot's number, and the dialog stays open.
- A request with no minimum shows 0 in its slot.

The game's own `set_slot` refuses by the same rule (it returned the other slot's number): beside rare, `>` normal, any and rare were refused, `<` rare and normal were taken; rare beside any was refused; `>` uncommon beside `<` rare was taken.

## QP0: the bridge

1. **Filters without an item** (`entity_ui.lua`). State: `f` has `""` for the slot, and `fq` always has its `[quality, comparator]`, also `["normal", "="]` (`filter_wire` returns 0 for both today). `set_inserter`'s and `set_splitter`'s `["", quality, comparator]` with a known quality and comparator sets `{quality, comparator}` without a name; with an unknown one, or with quality `""`, it clears the slot. A bare `""` clears, as now. An item-less filter sent back as its triple while another slot changes stays as it is.
2. **Requests** (`space.lua`). `filter_out` gets an 8th field, the comparator, only when there is one and it isn't `=`. `set_request` takes `q` and `c`. Without `q` everything is as now. With `q`:
   - `""` is any quality: `c` is ignored and the value has neither `quality` nor `comparator`;
   - a known quality with `c` (left out: `=`) gives those two; an unknown `q` or `c` is refused with a message and changes nothing;
   - with any quality or a comparator other than `=` the minimum is written as 0;
   - an edit of the same item keeps `import_from` and `minimum_delivery_count`.
3. **Conflicts:** `conflict_of(sec, slot, name, quality, comparator)`, where nil or `""` is any quality for both filters (`put_filter` turns nil into normal today). A slot conflicts when it has the same item and some quality that both filters take. Any quality takes all; the others compare by the quality's `level`, over the qualities that aren't hidden and always `normal` (without the quality mod every quality is hidden, `normal` too, and two filters for one item must still conflict). `write_swap` uses it too. A number from the game's own `set_slot` still counts as a refusal.
4. `docs/PROTOCOL.md`, `tools/protocol.py`, and tests in `tests/world/22_quality_stacks.py`, the fake extended as needed: an item-less filter read, set, kept while another slot changes, cleared, also with normal and `=`; the splitter's; a request for rare, for `≥` uncommon (minimum 0), for any; an edit that changes only the quality; an unknown quality refused; conflicts: rare against `>` normal (yes), rare against normal (no), any against rare (yes), `<` rare against rare (no); a swap of a rare and a normal slot of one item succeeds; with every quality hidden, normal against normal and any against normal conflict.

## QP1a: data and marks

1. **`quals`** is read: `World.qualities: Vec<QualityInfo>`, `QualityInfo { name: String, level: u32, unlocked: bool }`, in the bridge's order.
2. **Requests:** `request()` in `messages.rs` keeps `""` as `""` (today it becomes normal). `Request.comparator: String` is the row's 8th field, `"="` when absent. `SetRequest` gets `quality: Option<(String, String)>`, sent as `q` and `c`; None sends neither, and every present caller passes None in this part.
3. **Filters:** `filter_spec` keeps `("normal", "=")` when the slot's item is `""`. So: an empty item without a spec is an empty slot, an empty item with one is a quality alone, any other missing spec is normal and `=`. A `Filter` with an empty item and a `spec` is sent as the triple. `set_filter`'s list of the other slots carries such a filter along. A splitter's item-less filter sets the output priority to left when it is none, as one with an item does (`set_filter` looks at the item alone today). `Settings::filter_spec(n) -> Option<(String, String)>` gives slot `n`'s, also without an item.
4. **`GuiDb`:** `any_quality: Vec<Layer>` from the utility sprites, `dropdown_arrow: Option<Layer>` from the `icon` of the style `dropdown`. Caches without them are made again.
5. **Marks:** `filter_icon` draws `any_quality` for an empty quality as a square of 32/3 where a quality's mark is (the sprite has its own scale: draw it to that size, not at the quality icons' scale). With no item it is called with no layers, and the filter row no longer skips a slot that has a spec. An item-less filter for normal with `=` draws nothing: as in the game, the normal quality has no mark. `logistics.rs` draws a request through `filter_icon` with its quality and comparator, the count over it. The comparator's sign takes the icon's `alpha`, so a switched-off request or filter has a dimmed sign.
6. The box over a filter or request for any quality has the plain title, as now; an item-less filter has no box.

## QP1b: the bar and the picker

1. **`quality_bar.rs`** (new), pure but for its drawing:
   - `Spec { Any, Is { quality: String, comparator: String } }`, `from_wire(Option<&(String, String)>)` (None: normal and `=`; an empty quality: `Any`), `to_wire() -> (String, String)` (`Any`: two empty strings);
   - `Bar { spec: Spec, open: bool }`, one function for each kind of row in the table of states (the item's click takes whether something was chosen and whether the slot was empty);
   - `shown(&[QualityInfo]) -> bool`: some quality other than the first is unlocked;
   - `HEIGHT = 36.0`, the rectangles, a hit test (`Dropdown`, `Row(usize)`, `Quality(usize)`, `Green`, `Frame`; `Green` only when the bar has it), and the drawing by the table of looks. The open list is drawn after the quickbar and the crafting queue, under the held item and the boxes, and has the mouse first, also outside the window and over the grid. A press anywhere else while it is open closes only the list.
2. **The picker.** `picker::Open` gets `chosen: Option<String>`, `bar: Option<Bar>` and the last click for `request::is_double`, which is used, not copied. `bar` is Some only for `Source::Items` over an inserter's or splitter's slot, when `shown`; it starts from `Settings::filter_spec`, `Any` for an empty slot. `window`'s `extra` is `HEIGHT` with a bar. Without a bar nothing changes.
3. With a bar: a click on an item chooses it; the green button, E, or a double click confirms when there is an item or the state isn't `Any`, through `settings::set_filter` with the full `spec`, and closes. E with nothing to confirm closes the picker. Return does nothing. Escape closes the open list first, then the picker.
4. **The box** of a quality's button: `words.ui("", "quality-selection-tooltip")` with `__1__` replaced by the quality's name from `Words.qualities`.

## QP1c: "Set request"

1. `quality_bar.rs` gets `covers(&Spec, level: u32, &[QualityInfo]) -> bool` (`Is` compares with the level its quality has in the list) and `overlap(&Spec, &Spec, &[QualityInfo]) -> bool`, by the bridge's rule. `quals` leaves out hidden qualities, so without the quality mod the list is empty: `overlap` is then true (two requests for one item always conflict there).
2. `request::Open` gets `bar: Option<Bar>`, without the bar's green button. `Open::new` takes the hand as `Option<&ItemId>` and `shown: bool`; a hand's item opens with its own quality and `=`. `Geometry::new` takes whether there is a bar: the grid's height stays `H0`, everything in the number row is 36 lower, and the picker window's `extra` is `EXTRA + HEIGHT`.
3. `conflict_slot(requests, item, slot, &Spec, &[QualityInfo])` uses `overlap`; `Context` gets the qualities. Without a bar the pick is normal with `=`, as now.
4. **Red items** with a bar: the items of the other slots' requests that overlap the bar's state, without the chosen one, worked out again when the bar changes. A click on a red item gives the message and chooses nothing, as now. An item that was chosen first and conflicts after the bar changed stays orange; every way of confirming then gives `Outcome::Conflict`, so `confirm` and `enter` take the context.
5. The minimum's rules from "Measured": with `Any` or a comparator other than `=`, the field and the handle are disabled at 0, and a drag of the maximum's handle or typing in its field leaves the minimum alone.
6. A confirmed request sends `quality: Some(..)` with a bar, None without. E, Return, Escape and the double click otherwise stay as they are in this dialog; Escape closes the open list first (`dialog_take`).
7. The satisfaction in a request's box and slot counts every quality the request covers.
8. This dialog's quality buttons have no box, as its other parts have none yet.

## QP1d: script steps and cases

1. **Script steps:** `{"quality": NAME}` puts the mouse on a quality's button, `{"comparator": SIGN}` on the row of the open list (`any` for the first), `{"comparator": "open"}` on the drop-down, `{"confirm": true}` on the green button of the picker with a bar or of "Set request". An unknown sign is refused when the script is read. A quality that isn't shown, a closed list or a missing button is logged as an error when the step runs.
2. **Names:** `auto.py` and the capture mod write an item-less filter as `(quality)` or `(> quality)`, with `(normal)` for normal and `=`. A vehicle's requests are named by the filters' rule too (`filter_label`), in setups as in replies.
3. **Cases** in `cases.json`, each with `"needs": "quality"` and `"status": "needs play test"`: a filter set to epic with the green button; the comparator `>`; any quality; a filter without an item; Escape leaves it; a request for rare plates beside a normal one; a request with `≥`, whose minimum is 0.

**Tests**, each in its part: the wire of every new field both ways; item-less filters kept when another slot changes; every row of the state table; `shown` with none, one and two unlocked; every rectangle at scale 1 and 1.5; the list has the mouse over the grid and outside the window; a picker and a dialog without a bar behave as before; `overlap` for each example of the bridge's; the minimum's rule both ways; a conflict made by the bar after the choice; `overlap` with an empty list.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/quality` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no present case is changed. No Factorio runs by the coder. Each client part passes them by itself. Rules go by prototype fields and the bridge's lists, never by a quality's name; "normal" is the game API's own default and may be named.
