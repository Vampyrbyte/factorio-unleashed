# Blueprint books (phase 4, step 4c-1)

After the planners' windows (`planner-windows.md`). Books in the inventory can be opened, filled, emptied, named and held. Strings (4c-2) and the library (4c-3) come after this. Branch `auto/books` in both repos, from `auto/planner-windows`.

## Measured

In the game, hidden, 1856x1016, interface scale 1, without mods.

**The window** ("Blueprint book") opens with a right click on the book, from the inventory or from a page of another book. Left the character's inventory, as in the planners' windows; right the book: a header band with the title "Blueprint book" and the buttons copy, upgrade, export, delete; the book's picture with where it is ("Inventory: Character", then each book down to this one, the last with a pencil); a band with "Use Shift + Mouse wheel to change active blueprint." and three view buttons (list, grid, slots); then the pages and one empty place after the last. The view is kept for the next book. The active page has a green frame.

**Clicks on a page, empty hand:**

| click | what happens |
|---|---|
| left | the page is in the hand, its place stays empty (a hand is shown there) |
| right | its own window opens (a blueprint's, a planner's, or the book's) |
| Shift + left or right | the page goes to the inventory |
| Ctrl + left or right | every page with the same item goes to the inventory |

- With a blueprint, planner or book in the hand, a left click on a place puts it there. What was there comes into the hand. An item that isn't one of these is refused: "Only Blueprints can be inserted here, not Iron plate."
- **Q puts a page in the hand back into its place in the book**, also after the window has closed and it has been built with. A click on an empty inventory slot puts it there instead.
- In the inventory at the left, Shift + left and Ctrl + left move a blueprint, planner or book into the book's first empty place. Other items stay.
- The active page moves on by itself when it is taken out: to the next page, after the last to the first.
- Shift + wheel down makes the next page active, up the one before, over empty places and round the ends. It works with the book in the hand and in the open window, not over a book's slot in the inventory.
- The pencil opens "Blueprint book edit": name, description, four icons, "Confirm". Enter confirms. Without icons the book shows the active page's picture.
- Copy: the character's window is open, a copy is in the hand. Delete asks "Are you sure you want to delete the blueprint book?" with "Back" and "Delete book"; after it the character's window is open.
- Escape and E close the book's window and the character's is there again, also from a book inside a book. A blueprint's window opened from a book goes back to the book's, with Escape and with "Save blueprint".
- Left click on a book in the inventory only takes it, and a click with a blueprint in the hand on a book there swaps the two: nothing goes in.

**A book in the hand** is its active page: a blueprint is built, a deconstruction or upgrade planner marks areas with its filters. Beside the cursor is the book with the page's picture. An empty book does nothing.

**Script calls** (tried on 2.1.25):

- `b = stack.get_inventory(defines.inventory.item_main)` has as many slots as the last used page: three pages, `#b == 3`; a slot past the end raises an error. `b.insert(stack)` fills the first empty place, or adds one at the end. Emptying the last page shortens it.
- `b[n].swap_stack(other)` works with pages and returns false for other items and changes nothing. `b.can_insert` says true for an iron plate, so it can't be asked.
- Taking the active page out moves `active_index` on. Setting `active_index` to an empty place, or past the end, does nothing and raises nothing.
- A book without own icons has `preview_icons == {}`. A blueprint without own ones gives its default ones.
- Setting `label = ""` removes it. `insert` returns 0 for a book that would be nested too deep (six deep go).
- A page is an item stack like any other: label, description, icons, filters and `export_stack` work on it.

## Order of work

BK0 the bridge. BK1 the client's messages, and holding a book. BK2a the window's own code. BK2b the wiring, script steps and cases. One after the other.

## Paths

A page is named by the main slot `i` of the outermost book and `pt`, the list of places down to it: `pt: [4, 1]` is page 1 of the book at page 4. Without `pt`, or with an empty one, the stack at `i` itself is meant.

## BK0: the bridge

`mod/scripts/planners.lua`, `mod/scripts/session.lua`, `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py`, `tests/fake_factorio.lua` as far as needed. One commit.

1. **`stack_for(c, cmd)`**, a new local: `stack_at(c, cmd.i)`, then for each place in `cmd.pt` the page of that book. Nil when `pt` isn't a list, a place isn't a whole number from 1 to the inventory's size, something on the way isn't a book, or the page is empty. At most 8 places. `M.open`, `M.save`, `M.delete`, `M.planner_open`, `M.planner_set`, `M.planner_copy` use it in place of `stack_at`. Their answers stay as they are (`i` is the main slot). `M.planner_copy` copies also with `i` -1 refused as now.
2. **`M.planner_copy` also takes a book**: the check becomes `planner_kind(stack) or stack.is_blueprint_book` (after a nil check).
3. **The active page:** a new local `held_of(stack)`: a book's active page, followed down through books in books at most 8 deep, nil when there is none or it is empty; any other stack itself. `blueprint_of` becomes this function (its callers check for nil already; check them). `M.look`, `M.decon` and `M.upgrade` use it on their stack for `i` other than 0.
   - `M.look`'s answer for a book says what the hand now is: `clip` gets `b`: `"blueprint"`, `"deconstruction"`, `"upgrade"` or `"none"` (empty book or an empty blueprint), only when the stack at `i` is a book. For `"blueprint"` the clip has the contents, sent through `ui_actions.send_clip` with one more optional argument for `b`, put in every part. For the others an empty `clip` with `i` and `b`.
4. **`bk_open {q, i, pt?}`** answers **`bkw`** by a new local `send_book(q, i, stack)`:
   - `q`, `i`, `name`, `text`, `ic` as the planner window has them (`blueprint_description` for the text); `a` the active place; `size` the inventory's size; `l` the pages, `[[n, item, label, text, icons, set], ...]`, empty places left out: `label` and `text` strings, `""` when none, the text cut to 200 bytes on a whole character; `icons` from `window_icons(page)`, for a book without own icons those of its `held_of`; `set` 0 for a blueprint with nothing in it, else 1.
   - Sent in parts: `p` and `n` as `clip` has them, a new part when the rows pass 20000 bytes (count strings and 30 a row and icon). Name, text, icons, `a` and `size` are in part 1. `transport.send_reliable_priority`.
   - Not a book: `puppet.message("That isn't a blueprint book")` and `bkw {q, i, no = 1}`.
5. **`bk_label {q, i, pt?, name?, text?, ic}`**: as `pl_set` with `set = "label"` writes them, all or nothing; answers `bkw`.
6. **`bk_page {q?, i, pt?, d}`**: `d` 1 or -1: the next place that holds something, round the ends. Nothing when there is none other. With `q`, answers `bkw`; without, as `M.look` answers for `i`. `bp_page` stays.
7. **`bk_take {q, i, pt, k}`**: the page at the end of `pt`.
   - `k` 0: into the library stack, kept (`lib_keep`), with `lib_from = {i, pt}` in `storage.f3d`. First `put_away(c)`; when it fails, refused (`save_refused`). Moved with `swap_stack`, so the active page moves on by itself. Answers `bp_ok {q, i = -1, item}`, then as `M.look` for -1.
   - `k` 1: into the main inventory (`c.get_main_inventory().insert`, then `clear` when it returned 1). Full: `puppet.message("Inventory full")`. `k` 2: every page of that book with the same item, until it is full. Both answer `bkw` for the book (`pt` without its last place).
   - All send the inventory (`puppet.send_inventory_now()`).
8. **`bk_put {q, i, pt?, n, s}`**: the stack `s` (a main slot, or -1) into place `n` of the book at `i`, `pt`.
   - Refused with a message and `bkw`: `s` empty; `s` not a blueprint, planner or book ("Only Blueprints can be inserted here"); `s` equal to `i`; `n` above `size + 1`.
   - `n` up to `size`: `swap_stack`. When it returns false, refused ("Can't put that in this book").
   - `n` is `size + 1`: `insert`, but that fills an earlier empty place first. So fill the empty places with empty blueprints (`insert` of one, as many as there are), insert the stack, and clear those again. `insert` returned 0: refused with the same message. Else clear `s`.
   - `n` 0: the first empty place, or a new one: `insert`.
   - With `s` -1 and the stack then empty, `lib_keep` and `lib_from` go. With a page that came back into the library stack, `lib_keep` stays and `lib_from` goes.
   - Answers `bkw` for the book, and with `s` -1 first as `M.look` does for -1.
9. **Going back:** `put_away` with `lib_from`: when `stack_for` finds a book at `lib_from`'s path without its last place, and that place is empty there (or is `size + 1`, as in 8), the stack goes there. Otherwise as now. `lib_from` goes wherever `lib_keep` is set to nil or set anew by something else (every assignment: `grep lib_keep mod/scripts`).
10. **`bp_put {to?}`**: with `to`, a main slot that is empty: the kept library stack goes there and `lib_from` with it. Otherwise as now.
11. **`slots`:** `planner_icons` gives a book without own icons the icons of its `held_of`, and a third entry, that page's item name: `[slot, pairs, item]`. The signature has the item too.

**Tests** (each step within the slice's rules: no added ticks, no shared names): opening a book of three pages with a gap; a path to a page in a book in a book, a bad path; label and icons; `bk_page` both ways over a gap and round the ends; take to hand, back with `bp_put`, into the same place; take with `k` 1 and 2; put into a used place, past the end with a gap before it, place 0, an iron plate, the book into itself; `decon` and `upgrade` with a book whose active page is that planner (a filter of the page counts); `bp_open` and `bp_save` of a page change the page only; `bk_open` in two parts.

## BK1: messages, and holding a book

`client/crates/protocol`, `client/crates/assets/src/building.rs`, `client/crates/app/src/{area,game,keybinds,main}.rs`. One commit.

1. **Commands:** `BookOpen { q, slot, path }`, `BookLabel { q, slot, path, name, text, icons }`, `BookPage { q: Option<u32>, slot, path, step: i32 }`, `BookTake { q, slot, path, how: BookTake }` (`Hand`, `One`, `All`, as `k` 0, 1, 2), `BookPut { q, slot, path, place, from: i32 }`. `BlueprintOpen`, `BlueprintSave`, `BlueprintDelete`, `PlannerOpen`, `PlannerSet`, `PlannerCopy` get `path: Vec<u32>`, and `BlueprintPut` becomes `BlueprintPut { to: Option<u32> }`. An empty path isn't sent.
2. **Messages:** `ServerMsg::Book(Box<BookPart>)` with every field of `bkw`; `Clip` gets `book: Option<BookPage>` (`Blueprint`, `Deconstruction`, `Upgrade`, `Empty`) from `b`. The parts are joined in `game.rs` by part number, as `AreaHand::gather` does it for copies: part 1 begins anew, one out of order drops what was gathered.
3. **`PlannerKind::Book`** from the prototype type `blueprint-book`. Every `match` on `PlannerKind` names it.
4. **The hand:** a new `Tool::Book`, which drags nothing and places nothing. `planner_tool(Book)` is `Tool::Book`, and `take_slot` asks for the look for it as for `Blueprint`. `AreaHand` gets `book: Option<BookPage>`, set by `answer` from a clip with `book` for the hand's slot, and cleared by `put_away`.
   - The answer makes the hand: `Blueprint` with contents `Held::Blueprint` as for a blueprint; `Deconstruction` and `Upgrade` `Held::Tool` of that tool, with the slot kept (the commands send `i`, and the bridge finds the page); `Empty` `Held::Tool(Tool::Book)`.
   - `slot_tool` must say `Tool::Book` for the slot while `book` is set, whatever the page is, so that `slot_rule` doesn't take it again each frame. An empty blueprint page is `Empty`, so `into` is never set by a book.
   - A new page's blueprint starts with no turn (the answer already does this).
5. **Keys:** `Control::CycleBlueprintForwards` and `CycleBlueprintBackwards`, `cycle-blueprint-forwards` and `cycle-blueprint-backwards`, by default Shift + wheel down and Shift + wheel up. With a book in the hand (`area.book` set) they send `BookPage` with the hand's slot (-1 too) and no `q`, and take the input, so that the view doesn't zoom. Without one they do nothing and the input goes on.
6. **Picture at the cursor:** the book's item, as the other planners in the hand have theirs, whichever page is active. Over a page that is a blueprint, its copy as now. The page's picture on the book is a follow-up.

**Tests:** the JSON of each command with and without a path; `bkw` whole, missing, in two parts, out of order; `clip` with each `b`; the hand for each page kind; `slot_rule` is `Nothing` for a held book with each page kind; cycling sends once and only with a book.

## BK2a: the window's own code

New `client/crates/app/src/book_window.rs`, beside `planner_window.rs`, whose inventory panel, dialog and helpers it uses (make them `pub(crate)`, don't copy them). `Hit`, `Outcome` and `Open` as that file has them. No wiring: until BK2b `#[allow(dead_code)]` on the module. One commit.

1. **Places**, in interface pixels from the frame's top left. Frame 984 wide in the list and grid views, 884 in the slots view, in the middle of the screen; the title and close button and the inventory panel as in the planners' window. The right panel begins at x 447 and ends 12 before the frame's right edge (`r` below is its right edge).
   - Header band with the title on middle y 57, buttons 28 square with their middles at `r - 18`, `r - 50` (export, disabled), `r - 83` (upgrade, disabled), `r - 115` (copy).
   - The book's picture, 64 square, from (459, 78). Lines from x 510 with their middles at y 94 and then 26 further each: "Inventory: Character" (the words as the game has them; find the keys in the locale files), one a book of the path, each 16 further in, the last in the heading colour with the pencil after it. Each further line makes the panel 26 taller; the numbers below are for two lines.
   - Hint band: text on middle y 189, view buttons 28 square with middles at `r - 83`, `r - 50`, `r - 18`, the chosen one in the selected look.
   - Pages from y 222. List: places 76 square from x 461, 92 apart, name at x 544 on middle y 230 in bold, description lines under it in the normal font, two at most, a thin line between rows. Grid: six a row, 84 apart across and 106 down, the name centred under, cut with `…`. Slots: ten a row, 40 apart, no names.
   - Shown are `size + 1` places. Frame height: `max(the planners' frame height, 232 + the rows' height)`, at most the screen's height less 153 (both in interface pixels); what doesn't fit scrolls by whole rows with the wheel.
2. **A place's picture:** the item's picture filling it, and its icons in it as `Open::big_icons` of the blueprint's window lays them out for its size. The active page has a green frame, 4 wide. The place a page in the hand came from shows the hand, as an emptied inventory slot does. An empty place is an empty slot.
3. **State:** `Open { slot, path, info, slots, view, scroll, edit, asking, hand_from }`. `view` is given by the caller, who keeps it. `asking` is the delete question with the words `confirm-blueprint-book-deletion`, `delete-blueprint-book` of `[gui-blueprint-book]` and the `back` button's word the blueprint window uses, drawn by that window's confirmation code.
4. **`press(hit, button, mods, hand)`** with `hand: HandItem` (`Empty`, `Planner(from: i32)`, `Other`): gives the outcome by the table above: `Take(path, how)`, `OpenPage(path, item)`, `Put { place, from }`, `Refused`, `Main(n)`, `MoveIn(n)` (Shift or Ctrl with the left button on a main slot; the caller checks the item), `Page(step)`, `Copy`, `Delete`, `Label`, `Pick(Icon)`, `View(view)`, `Close`, `Nothing`. Right click on an empty place: nothing. With something in the hand a right click is nothing.
5. **`draw`**, `tip_subject` (a page: its name, else the item's; the buttons their words), `part_rect` for the script steps, `answer(info) -> bool`.

**Tests:** the heights for 0, 3, 5 and 30 pages and for a path of two; hits in the three views and when scrolled; every row of the table; each `HandItem`; the delete question; Escape closes the dialog, then the question, then the window.

## BK2b: the wiring

`main.rs`, `input_script.rs`, `inventory.rs` where a click on a slot is decided, `tools/capture/cases.json`, `tools/capture/auto.py` only if a step needs it. Two commits: the wiring, the cases.

1. **Opening:** `blueprint_slot_click` asks for the book's window for `PlannerKind::Book`. The window opens with the answer for its request's number, as the planners' does. Only one of the three windows is open at a time.
2. **From a page:** `OpenPage` opens the blueprint's or planner's window with the path, and remembers the book (`book_back: Option<(i32, Vec<u32>)>`, its slot and path). When that window closes, by any way but its copy button, the book is asked for again; the character's window follows when the book's closes. A blueprint page's "Select new contents" is disabled (a follow-up).
3. **Closing by itself:** when the main slot no longer holds a book (see `planner_window::slot_holds`).
4. **Outcomes:** `Take(Hand)`: `hand_home`, then the library stack as `begin_copy` holds it, for every item kind; the answer's clip or `bp_ok` item makes the tool. `Put` with a main slot empties the hand when the answer shows that slot empty. `Refused`: the notice `cant-insert-into-restricted-slot`, with the blueprint item's name in the plural as the game says it, and the hand's item. `MoveIn`: only for a `PlannerKind` item, as `BookPut` with place 0; others nothing. `Page`: `BookPage` with a `q`.
5. **Keys in the window:** the two cycle keys give `Page`, over the whole window; the plain wheel scrolls. Q as everywhere. E and Escape close.
6. **A page in the hand and the inventory:** with a kept library stack in the hand, a left click on an empty main slot sends `BlueprintPut { to }` and empties the hand, in the character's window and in these three. On a slot that holds something, as now.
7. **Script steps:** `{"book": PART}` with `close`, `pencil`, `copy`, `delete`, `back`, `confirm`, `list`, `grid`, `slots`, `name`, `text`, `icon N`, `page N`, `main N`, as `{"planner": PART}`.
8. **Log lines** for the cases: `book: open slot S path P, N pages, active A`, the same with `now` for each answer, `book: closed`.

**Cases** (`play-book-*`, `needs play test`, texts in the style of `play-planner-*`): open and close; take a page, build it, Q puts it back; swap with a blueprint from the inventory; Shift + click both ways; cycling in the hand over a blueprint and a deconstruction page, which then marks with its filter; rename with an icon; delete with Back first; a book in a book with a page opened and saved; an iron plate refused. The setup of a book in `tools/capture/unleashed-capture/control.lua` by a `pages` list on an inventory item, each `{item, label?, area? | entities?, filters?, pages?}`, following how the blueprint and planner cases set theirs.

## Not in this step

Export and strings, the upgrade button (4d), the library, the tooltip with the pages' pictures, the search button, "Select new contents" for a page, the page's picture on the book at the cursor, books in chests' slots.
