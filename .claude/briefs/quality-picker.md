# Choosing a quality in the item picker and in "Set request" (phase 4, step 3j)

Two parts, one after the other: QP0 in the bridge, QP1 in the client, both on `auto/quality-picker` (from `auto/quality`). Builds on `settings-windows.md` (the picker), `logistics-panel.md` ("Set request") and `quality-stacks.md`; every rule there holds unless this brief says otherwise.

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

The list has seven rows in this order: any quality (the utility sprite `any_quality`), `>`, `<`, `=`, `≥`, `≤`, `≠`. It lies over everything, also past the window's bottom. The current row has the look of a selected button, the one under the mouse the hovered look, the others are dark. The drop-down looks selected while its list is open. The chosen quality's button is selected; with "any quality" none is.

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
| an item is clicked on an **empty** slot while it is "any" and nothing was chosen yet | normal, `=` |
| an item is clicked otherwise | unchanged |

Nothing is sent by any of these. Escape with the list open closes only the list.

**Confirming in the picker with a bar.** A click on an item only chooses it (orange). The green button, the key that opens the character window (E), or a double click on an item sets the filter and closes. Return does nothing. Escape closes without a change.

- An inserter's filter may be a quality without an item: with no item but a quality the green button works and sets it. The slot then shows the mark alone, with the sign for a comparator other than `=`.
- With no item and "any quality" the green button is dark and does nothing.

- The key (E) with nothing to confirm closes the picker.

**The box** of a quality's button is one plain line, "Quality: Uncommon" (the words of `quality-selection-tooltip`, found by its key as the other words are), placed as a cell's box. The drop-down has none.

**The mark of "any quality".** A filter or request for any quality has the `any_quality` sprite where a quality's mark is. (`quality-stacks.md` says "shows the icon alone"; that was wrong.)

**"Set request".**

- Without an item the number row is disabled, whatever the quality is.
- With a comparator other than `=`, or any quality, the minimum is 0, its field and its handle are disabled, and only the maximum can be set. Changing back to `=` enables them; the minimum stays 0. A plain `=` request of 100 changed to `>` and back is 0, not 100.
- **Red items** are those another slot of the section asks for in a quality the bar's state also covers. They change at once with the bar. Slot 1 rare plates, slot 2 normal copper: "any" makes both red, rare only the iron, normal only the copper.
- The chosen item is orange even when it conflicts. Confirming a conflict gives the present message with the slot's number, and the dialog stays open.
- A request with no minimum shows 0 in its slot.

## QP0: the bridge

1. **Filters without an item** (`entity_ui.lua`). State: `f` has `""` for the slot and `fq` its `[quality, comparator]`. `set_inserter`'s and `set_splitter`'s `["", quality, comparator]` with a known quality and comparator sets `{quality, comparator}` without a name; with an unknown one, or with quality `""`, it clears the slot. A bare `""` clears as now.
   When the other slots are sent as they are, an item-less one comes as such a triple and must survive.
2. **Requests** (`space.lua`). `filter_out` gets an 8th field, the comparator, only when it isn't `=` and there is a quality. `set_request` takes `q` and `c`: without `q` as now; with `q` `""` any quality; with a known `q` and `c` (left out: `=`) that quality and comparator. An unknown `q` or `c` is refused with a message and nothing is changed. With any quality or a comparator other than `=` the minimum is written as 0. An edit of the same item keeps `import_from` and `minimum_delivery_count`, as now.
3. **Conflicts:** a slot conflicts when it has the same item and some quality that both filters take. Any quality takes all; the others compare by the quality's `level`, over the qualities that aren't hidden. Replace `conflict_of`'s equality by this, for `write_swap` too. A number from the game's own `set_slot` still counts as a refusal.
4. `docs/PROTOCOL.md`, `tools/protocol.py`, and tests in `tests/world/22_quality_stacks.py`, the fake extended as needed: an item-less filter read, set, kept while another slot changes, cleared; the splitter's; a request for rare, for `≥` uncommon (minimum 0), for any; an edit that changes only the quality; an unknown quality refused; conflicts: rare against `>` normal (yes), rare against normal (no), any against rare (yes), `<` rare against rare (no); a swap.

## QP1: the client

1. **Protocol.** `quals` is read: `World.qualities: Vec<QualityInfo>`, `QualityInfo { name: String, level: u32, unlocked: bool }`, in the bridge's order. `Request` gets `comparator: String` (`"="` when left out). `SetRequest` gets `quality: Option<(String, String)>`, sent as `q` and `c`; None sends neither. `Filter` with an empty item and a `spec` is sent as the triple; its comment says so.
2. **`quality_bar.rs`** (new), pure but for its drawing:
   - `Spec { Any, Is { quality: String, comparator: String } }`, `from_filter(Option<&(String, String)>)` (None: normal and `=`; an empty quality: any) and `to_wire() -> (String, String)`.
   - `Bar { spec: Spec, open: bool }` and one function for each row of the table above.
   - `shown(&[QualityInfo]) -> bool`: some quality other than the first is unlocked.
   - `covers(&Spec, level: u32, &[QualityInfo]) -> bool` and `overlap(&Spec, &Spec, &[QualityInfo]) -> bool`.
   - `HEIGHT = 36.0`, the rectangles above, a hit test (`Dropdown`, `Row(usize)`, `Quality(usize)`, `Green`, `Frame`), the drawing. The list is drawn last and has the mouse first, also outside the window.
3. **Styles.** The drop-down's button is the style `dropdown_button`, its arrow `dropdown`'s `icon`; the quality buttons and the list's rows use the looks of the same family, chosen by eye against the pictures. All are read at run time as the other styles are. `GuiDb.any_quality: Vec<Layer>` from the utility sprites.
4. **The picker** (`picker.rs`, `main.rs`). `Open` gets `chosen: Option<String>`, `bar: Option<Bar>` (Some only for `Source::Items` over an inserter's or splitter's slot and when `shown`) and the last click for `request::is_double`, which is used, not copied. `window`'s `extra` is `HEIGHT` with a bar. Without a bar nothing changes. With one, confirming goes through `settings::set_filter` with the full `spec`.
5. **"Set request"** (`request.rs`): the same `Bar`; `EXTRA`'s row is 36 lower with it; `conflict_slot` takes the bar's `Spec` and uses `overlap`; without a bar the pick is normal with `=`, as now. The minimum's rules above. A hand's item opens with its own quality and `=`.
6. **Marks:** `filter_icon` draws `any_quality` for an empty quality, and the mark alone when there is no item. A request's slot draws the sign too. The box over a filter for any quality stays a plain one; an item-less filter has none.
7. **Keys:** with a bar, E confirms in the picker when something can be confirmed, else closes it, as in "Set request".
8. **Script steps:** `{"quality": NAME}` puts the mouse on a quality's button, `{"comparator": SIGN}` on the row of an open list (`any` for the first), `{"comparator": "open"}` on the drop-down, `{"confirm": true}` on the green button of the open dialog. An unknown name is refused when the script is read; a part that isn't there is logged as an error.
9. **Cases** in `cases.json`, each with `"needs": "quality"` and `"status": "needs play test"`: a filter set to epic with the green button; the comparator `>`; any quality; a filter without an item; Escape leaves it; a request for rare plates beside a normal one; a request with `≥`, whose minimum is 0. Expectations use the names of `quality-stacks.md` QL3; `auto.py` and the capture mod learn an item-less filter as `(quality)` or `(> quality)`, and a request's name follows the same rule.

Tests: every row of the state table; `shown` with one, two and no qualities; `overlap` for each example of the bridge's; every rectangle at scale 1 and 1.5; the list has the mouse where it lies over the grid's window and outside it; a picker without a bar behaves as before; the minimum's rule both ways; the wire of `SetRequest` with None, any, and `≥`.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/quality` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no present case is changed. No Factorio runs by the coder. Rules go by prototype fields and the bridge's lists, never by a quality's name; "normal" is the game API's own default and may be named.
