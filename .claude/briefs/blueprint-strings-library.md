# Blueprint strings and the library (phase 4, steps 4c-2 and 4c-3)

After `blueprint-books.md`. The steps for the strings (4c-2) are below; those for the library (4c-3) come after them.

## Measured: strings

In the game, hidden, 1856x1016, interface scale 1, without mods.

- **Export** (the button in the windows; seen in the book's): a window over the open one, titled by the kind ("Blueprint book string"; `[gui-blueprint-library]` has one for each), about 660 wide and 455 high, with a grey text box that has the whole string selected, and "Copy" at the lower left. Escape closes only this window.
- **Import** opens from the shortcut bar ("Import string"), 663 wide and 455 high: a text box that has the keyboard, "Paste" at the lower left, "Import" at the lower right. Enter adds a line to the text, it doesn't import.
- **Import, good string:** the window closes, the item is in the hand, and "Deconstruction planner imported successfully." stands at the cursor (`string-import-successful`). Q puts it into the inventory. With a full inventory it stays in the hand: "Cannot put away the Deconstruction planner. Player inventory is full."
- What the hand held before goes back to its place first.
- **Import, bad string:** the window closes all the same, and "Failed to import string: Unknown version ('n').." or "... Decompression failed: input is invalid or incomplete.." stands at the cursor (`failed-to-import-string`).
- The bridge has `bp_get` and `bp_set` for strings in parts already; `import_stack` returns only a number, not the game's reason.

## Measured: the library

- **B** opens "Blueprint library", and closes it. 984 wide, 459 high and growing with the rows. Left the inventory, right a band with the three view buttons, then the tabs "My blueprints" and "Game blueprints", then the records and one empty place. Two arrow buttons in the title (back and forward).
- **Left click** on a record: it is in the hand as a library record (`cursor_record`, no item), and its place shows a hand. It can be built with at once. With it in the hand, a click on an inventory slot moves it there as an item, out of the library.
- **Shift + click** moves one record to the inventory, **Ctrl + click** one too (with one blueprint and one book there, each of its own kind), out of the library. From the inventory, Shift + click or a click with the item in the hand moves it into the library. Nothing is copied.
- **Right click** opens the record's window: "Blueprint in the blueprint library" for a blueprint, and for a book the library's window with the book in the right panel and "My blueprints" above its name. Escape goes back to the library.
- **For scripts** `game.blueprints` and `player.blueprints` give the records, both read only as lists; `cursor_record` can't be set either. So a mod can't add, move or remove a record. Records of "My blueprints" are `valid_for_write == false`, those of the game's shelf can be changed (label, contents). `export_record` works for both.
- So the library in our window is read only, as the plan says: a click takes a copy into the hand, and the record stays.

**Measured after a new start of the game:** the records of "My blueprints" are all there at once, without the library having been opened: `is_preview` false, with label, icons, entities and `export_record`. `player.blueprints` is there for player 1, which is the player the bridge plays in a single-player game (`puppet.owner()`). `contents` of a book and `get_active_index(player)` work too. Reading a field another kind of record has is an error, so every read needs a `pcall`.

**The window's measurements** (list view, 80 main slots, interface scale 1; from the window's corner): 984 wide, 419 high. The left panel as in a book's window. On the right no header, picture or hint: a dark band from 39 to 124 with the three view buttons (middle at 56, the same places from the right as in a book's window) and the tabs "My blueprints" (460 to 560) and "Game blueprints" (562 to 680), both 87 to 124 high; the first place at 137, where a book's window has it at 222. Pitch, pictures, names and the empty place at the end are those of a book's window. A book of the library: the book's window, with the title "Blueprint library" and "My blueprints" as the first line in place of "Inventory: Character".

## Step 4c-2: strings

Branch `auto/strings` in both repos, from `auto/books`. One after the other: ST0 the bridge, ST1 the client's messages and the system clipboard, ST2a the export window, ST2b the import window, ST2c the cases. The import window is opened by the shortcut bar's button, which comes with 4d; until then the script step opens it, and the PR says so.

### ST0: the bridge

`mod/scripts/planners.lua`, `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py`, and `tests/fake_factorio.lua` if its `import_stack` lacks something. One commit.

1. **`bp_get {q, i, pt?}`** finds its stack with `stack_for` (a page of a book too). Its answer stays as it is.
2. **`bp_set` with `i` -1 and `keep` 1** is the import into the hand, once all its parts are there:
   - First `put_away(c)`, whatever the library stack is. Refused (full inventory): `save_refused` with `put_away`'s message, nothing is imported and the library stack stays; then the answer `M.look` gives for -1, so that the client's hand shows what it still holds. That is `no` 1.
   - Then the string goes into the library stack. `import_stack` gives 0 or -1 and the stack isn't empty: `lib_keep` is set, `lib_from` is nil, and the answers are `bp_ok {q, i = -1, item}` and then `M.look`'s for -1 (-1 also sends the `msg` it does now).
   - Anything else (1, an error, an empty stack): the library stack is cleared, `lib_keep` and `lib_from` are nil, and the only answer is `bp_ok {q, i = -1, item = "", no = 2}`, with no `msg`: the client shows the game's words. **`no` 2 means a bad string and is used nowhere else.**
   - Every other use of `bp_set` stays as it is.
3. A part that is missing or malformed answers nothing, as now.

**Tests** (they add no ticks): the string of a page of a book; an import with nothing held, and with a kept blueprint (which goes to the inventory first); one refused by a full inventory (`no` 1, the library stack the same, the look after it); a bad string (`no` 2, the library stack empty); an import in three parts.

### ST1: messages and the clipboard

`client/crates/protocol`, `client/crates/app/src/{game,clipboard,main}.rs`, `client/Cargo.toml`, `client/Cargo.lock`, `client/crates/app/Cargo.toml`. One commit.

1. **Commands:** `StringGet { q: u32, slot: i32, path: Vec<u32> }` is `bp_get {q, i, pt}` (`pt` left out when empty; the path has the type the `bk_` commands' paths have, if that isn't `Vec<u32>`). `StringImport { q: u32, text: String }` is `bp_set {q, i: -1, keep: 1, id: q, part, parts, d}`, one message for each 8000 bytes; `part` counts as the bridge's `M.set` reads it. The text is ASCII; its sender checks that (ST2b).
2. **`BlueprintOk`** gets `item: String` (`""` when left out) and `bad_string: bool` (`no` is 2). `refused` stays true for every `no` that isn't 0.
3. **Message:** `ServerMsg::BlueprintString` from `bp`, a part: all the fields the bridge sends. `game.rs` joins the parts by number, as `BookGather` does for `bkw`, into `pub struct StringInfo { pub q: u32, pub slot: i32, pub text: Option<String> }` (None when the bridge answered `err`), kept in the `Game` field `string_info: Option<StringInfo>` until it is taken. Parts of a new `q` drop those of the old one.
4. **`clipboard.rs`:** `Clipboard` over the crate `smithay-clipboard` `0.7.2` (it uses the same `smithay-client-toolkit` 0.19 as winit; check that `Cargo.lock` gets no second one). `new(window: &winit::window::Window) -> Option<Self>` (None, and a log line, without a Wayland display), `read(&self) -> Option<String>` (None and a log line on an error), `write(&self, text: String)`. The crate's constructor is `unsafe` and takes the raw display pointer: one `unsafe` block with a `SAFETY:` comment. `App` in `main.rs` gets the field `clipboard: Option<Clipboard>`, declared before the window's field so that it is dropped first, and made where the window is made.

**Tests:** the JSON of `StringGet` with and without a path; `StringImport` of 16,001 bytes as 8000, 8000 and 1, with the same `id`; `bp_ok` with `no` 0, 1 and 2; `bp` parts in order, out of order, of a newer `q`, and with `err`.

### ST2a: the export window

New `client/crates/app/src/string_window.rs`; `main.rs`, `input_script.rs`, `{blueprint,planner,book}_window.rs`. One commit.

1. **The window**, the same for both kinds: 664 by 456 in the middle of the screen, over whatever window is open. Title and close button as the label dialog of `book_window.rs` has them. The text box: 12 from the sides, 40 from the top and 56 from the bottom, with the frame and font of that dialog's description field (the import's in its active look, which is light, the export's in its default one); the text 7 in and 4 down, its lines 20 apart. Selected text is black on orange (241, 190, 100). Buttons in the band below, 12 from the side and the bottom, 112 by 32 and grey, "Import" too. The import's text has a cursor: a black line 2 wide and 20 high after the last character.
2. **The text** is broken after any character, where the next one would pass the box's width, and at each `\n`. The characters' widths are measured once for each character that occurs; the lines' starts are computed when the text changes and kept in the window. A frame lays out only the lines it shows: a string can have hundreds of thousands of characters. The window opens showing the first lines; the wheel scrolls three lines a notch, not past the ends. No scroll bar.
3. **Opening:** the export button of the three windows isn't shown as disabled any more, and returns a new outcome `Export` in place of `Nothing`. `main.rs` sends `StringGet` with that window's slot and path and a new `q`; the window opens with the answer of that `q`. An answer without a text, or of another `q`, opens nothing, and the log says so. The title is chosen by the window the button is in: `[gui-blueprint-library]` `blueprint-string`, `blueprint-book-string`, and for the planner window by its kind `deconstruction-item-string` or `upgrade-item-string`.
4. **Keys and clicks** all go to the window while it is open, E too. The whole text is drawn selected and stays so; typing does nothing. "Copy" (`copy` of `[gui]`) and Ctrl+C write it to the clipboard, and the window stays. Escape, E and the close button close only this window. If the window below closes, this one does too.
5. **Under the script** the system's clipboard isn't used: `App` keeps a `script_clipboard: String` that "Copy" writes and "Paste" reads. Script steps: `{"string": "copy"}`, `{"string": "close"}` move the mouse to the button (as `{"book": ...}` does), `{"clipboard": TEXT}` sets the script's clipboard. Log lines: `string: opened export, N bytes`, `string: copied N bytes, HASH` and `string: closed`; HASH is FNV-1a 64 of the bytes as 16 small hex digits.

**Tests:** line breaks (empty text, exactly one line, one character more, a `\n`, 300,000 characters), the lines shown at both ends of the scrolling, what each button and key returns. The tests that expect `Nothing` from the export buttons change to `Export` (in `blueprint_window.rs`, `planner_window.rs`, `book_window.rs`).

### ST2b: the import window

`string_window.rs`, `main.rs`, `input_script.rs`. One commit.

1. The same window with the title `import-string`, "Paste" (`paste` of `[gui]`) at the lower left and "Import" (`import` of `[gui-blueprint-library]`) at the lower right. Its text is a plain `String` in the window, not a `TextField`: at most 4,000,000 bytes, a paste that goes past that is cut at a whole character.
2. **The box has the keyboard:** typing adds at the end, Backspace takes the last character, Enter adds `\n`, Ctrl+V and "Paste" add the clipboard's text at the end without `\r`. After each of these the last lines are shown. E types an e; Escape and the close button close the window without importing.
3. **"Import"** takes all white space out. Empty: nothing happens and the window stays. The window closes in every other case. A text that isn't ASCII sends nothing and shows the notice for a bad string. Else `begin_copy` with `hand_home`, as the copy button of a blueprint window does, and `StringImport` with a new `q`, which `main.rs` keeps as `import_ask: Option<u32>`.
4. **The answer:** `blueprint_answer` looks first whether `ok.q` is `import_ask`, before it gives the answer to an open window, and then it is handled here only:
   - done: the notice `string-import-successful` with the localised name of `ok.item`; the `clip` that follows makes the hand, as for a copy.
   - `bad_string`: the notice `failed-to-import-string` with its `: __1__` cut (the bridge doesn't know the reason), and the hand is empty (`area.forget()`).
   - refused otherwise: no notice (the bridge's `msg` shows one); the `clip` that follows makes the hand.
5. **Script steps:** `{"string": "open-import"}` opens the window, `{"string": "paste"}`, `{"string": "import"}` and `{"string": "text"}` move the mouse. Log lines: `string: opened import`, `string: importing N bytes, HASH`, `string: imported ITEM`, `string: bad string`.

**Tests:** typing, Enter, Backspace and a paste; the limit; white space taken out; empty and non-ASCII texts; the three answers, and that an answer of another `q` still reaches the open blueprint window.

### ST2c: the cases

`tools/capture/cases.json`, and `tools/capture/auto.py` for the script steps if it checks their names. `play-string-*`, `needs play test`: export and copy a blueprint, a page of a book and a planner; copy a blueprint, delete it, import it again and build it; a bad string; an import with something in the hand. Not while a run uses the files.

**Not in this step:** the reason of a failed import, the progress of a long import, selecting part of the text.

## Step 4c-3: the library, to look at and take copies from

Branch `auto/library` in both repos, from `auto/strings`. One after the other: LB0 the bridge, LB1 the client's window, LB2 the client's hand and cases.

**The idea:** a shelf of the library is a book that can't be changed. It has a slot number of its own: **-2 is "My blueprints", -3 is "Game blueprints"**, and a path leads down from it as from a book's slot. So `bk_open`, `bk_take` and `bp_get` and their answers stay as they are, and the client's book window shows it. There are no new messages. `bp_lib`, `bpl` and `bp_rec` stay for older clients, unchanged but for the fix in LB0.

### LB0: the bridge

`mod/scripts/planners.lua`, `docs/PROTOCOL.md`, `tools/protocol.py` (its checks of these commands and answers), `tests/world/03_research_circuits_map.py`, `tests/fake_factorio.lua` if its records lack something. One commit.

1. **`libraries()`** takes its player from `puppet.owner()` in place of `storage.f3d.owner_index`, which is nil in a single-player game.
2. **Records:** `record_for(i, pt)` gives the record at the path `pt` from shelf `i` (-2 `owner.blueprints`, -3 `game.blueprints`); nil for an empty path, an unknown place, more than `PATH_MAX` places, a place that isn't a whole number, or when something on the way isn't a book (`type` is `"blueprint-book"`). `contents` is sparse: index it, never use `#`.
3. **`bk_open`** with `i` -2 or -3: `bkw` with that `i`. With an empty path it is the shelf: the rows are its records in order, `size` their number, `a` 0, no `name`, `text` or `ic`. An empty shelf, or no owner, is `size` 0 and no rows, not `no`. With a path it is that book: `name`, `text` and `ic` as for an item, `a` from `get_active_index(puppet.owner())` (1 when that fails), `size` from `contents_size`. Not a book: `bkw` with `no` 1, without a message.
   - A row is as in `send_book`: place, `name` of the record (the item's), label, description, icons, set (0 for a blueprint whose `is_blueprint_setup()` is false). A book without icons shows those of its active page, and of that one's active page when it is a book, at most `PATH_MAX` deep. This is a function of its own for records (`type`, `contents`, `get_active_index`): `page_icons` and `inventory.held_of` read stacks only.
   - `send_book` is split so that one function makes the parts from the rows and the head, for stacks and records both.
4. **`bp_get`** with such an `i` and `pt`: the record's `export_record()` as the string, `item` the record's `name`. Nothing there, a shelf itself, an error or an empty string: the answer with `err`, as now.
5. **`bk_take`** with such an `i`: the record stays where it is, a copy is made by `export_record` and `import_stack`. This branch comes before the check of the parent: a record on the shelf itself has an empty parent path. A path with no record (an empty place) counts as a string that can't be had.
   - `k` 0: first `put_away(c)`; refused: `save_refused(q, i)`, then `look_at(c, -1)`, and nothing changes. Then the string goes into the library stack. It isn't kept: `lib_keep` and `lib_from` are nil, so that letting go of it clears it. Answers `bp_ok` {q, i = -1, item}, then `look_at(c, -1)`. No `bkw`: the shelf hasn't changed.
   - `k` 1: a copy into the first empty main slot; none: the message "Inventory full". Then `puppet.send_inventory_now()`. No other answer.
   - `k` 2: is refused as an unknown `k` is now.
   - The string can't be had or doesn't import (1 or an error; -1 is an import with errors and is taken, with the message it has now): the message "That blueprint can't be read", the stack is cleared, and for `k` 0 `save_refused(q, -1)`, then `look_at(c, -1)`.
6. **`bp_put`** gets an optional `rec` 1: the library stack is a record's copy. With `to` it then goes into that slot as a kept one does (an empty slot takes it; another blueprint, planner or book is swapped with it). After a swap `lib_keep` is true and `lib_from` nil, because what came out is the player's own. Without `to`, `rec` changes nothing.
7. Every other command with `i` -2 or -3 is refused as it is now for a slot that doesn't exist: nothing may write a record.

**Tests** (they add no ticks, and reuse no shared name): the shelf of each kind, and an empty one; a book in it, a book in that book; a sparse book; icons of a book without its own; `bp_get` of a record and of a page, and of a shelf (`err`); `k` 0 with an empty hand, with a kept blueprint in the hand (it goes to the inventory), and with a full inventory (refused, the library stack the same); `bp_put` afterwards clears it, with `to` and `rec` it is in the slot, and with a swap the other one is kept; `k` 1; a record that can't be exported; `bk_put`, `bk_label`, `bp_del` and `bp_save` with `i` -2 change nothing.

### LB1: the client's window

`client/crates/app/src/{book_window,main,keybinds,input_script}.rs`. One commit.

1. **`book_window.rs`:** `pub const MY_SHELF: i32 = -2; pub const GAME_SHELF: i32 = -3;` and `pub fn is_shelf(slot: i32) -> bool` for the two. `Open::in_library(&self)` is `is_shelf(self.slot)`; `Open::root(&self)` is that with an empty path.
2. **The shelf** (`root`): no header, picture, lines, pencil, name or hint are drawn or hit. The band goes from 39 to 124, the view buttons' middle is at 56, the places begin at 137 (the slots view at 135), and the window's height is `max(99 + 40 * slot_rows, 143 + rows * pitch).min(room)`: `slot_rows` the main slots' rows of ten (rounded up), `rows` the rows of places with the empty one, `pitch` the view's, `room` as in `Open::frame`. It is a function of its own beside `frame_height`. Two tabs as in "The window's measurements", drawn with `gui.buttons["tab"]` as `planner_window.rs` draws its tabs, with the words `private-shelf` and `game-blueprints-title` of `[gui-blueprint-library]`; their tooltips are `private-shelf-tooltip` and `game-blueprints-title-tooltip`. New `Hit::Shelf(i32)`; a left click on the tab that isn't shown gives the new `Outcome::Shelf(i32)`, and `main.rs` asks for that shelf.
3. **A book of the library:** the first line is the shelf's word in place of "Inventory: Character". The pencil isn't drawn or hit; the name opens nothing. Its picture is that of `game.planner_item(PlannerKind::Book)`, since no main slot has it. Upgrade and Delete are drawn with the disabled look and do nothing; neither has a tooltip then. Copy and Export work (LB2). No hint about the active blueprint, and the cycle keys do nothing to the window.
4. **Both** have the title `title` of `[gui-blueprint-library]`.
5. **Opening:** new `Control::BlueprintLibrary`, the game's control `toggle-blueprint-library`, default B (see the other controls in `keybinds.rs`). It opens the shelf last shown (`App::shelf: i32`, at first `MY_SHELF`), from the world and from the character's, a chest's, a blueprint's, a planner's or a book's window, which it replaces as a book opened from the inventory does. With the library open it closes it, and so do E, Escape in the shelf, and the close button. Not while a text field has the keyboard, and not when the character is dead. Opening it sets `book_back` to None, so that nothing leads back to a book of the inventory.
6. **A right click** on a book of the library opens it, as a page of a book does (`BookRef` with the shelf as slot). Escape there goes back one step: a new `Outcome::Back`, which asks for the `BookRef` with the last place and the last name taken off (the shelf itself in the end). E, B and the close button close the library from anywhere in it. A right click on a blueprint or planner does nothing in this step.
7. **What follows a book's slot** must leave a shelf alone: `slot_is_book` checks in `book_frame` and elsewhere (a shelf never goes missing), `window_follow`, the refresh after a `BlueprintPut` or changed slots, and `is_own_slot`.
8. **Log line:** the window's `book: open|now slot S path P, N pages, active A` stays, with slot -2 or -3.
9. **Script:** `BookSpot` in `input_script.rs` gets `my-shelf` and `game-shelf`, which are `Hit::Shelf(-2)` and `Hit::Shelf(-3)`.

**Tests:** hits of the tabs, view buttons and places in all three views of a shelf; the heights in the list view with plenty of room (80 slots: 419 with 2 records, 511 with 3; 90 slots: 459 with 2); that no press in a library window gives `Put`, `Delete`, `Label` or `Page`; the key opens and closes; `slot_is_book`'s users with a shelf.

### LB1b: the look, measured against the game's pictures

`client/crates/app/src/{book_window,blueprint_window,planner_window}.rs`. One commit. 1 to 7 are for every book's window too, not only the library's. All numbers are interface pixels from the window's corner.

1. **Panels:** the right side of a book's window has two framed panels (`inside_shallow_frame`): the one that is there (39 to 160), and one from 171 to the window's height less 12 with the hint band on top of it and the places in it. A shelf has one, from 39 to the height less 12; on it the `subheader_frame` from 39 to 75 (with the view buttons) and under that, 75 to 124, a flat dark fill (24, 24, 24) behind the tabs, in place of the `slot_strip`.
2. **Places** have the look `inventory_slot` in place of `slot_button` (normal, hovered, selected), in all three views.
3. **Pictures of pages** (list and grid): the item's picture and its icons are in a box of 64 in the middle of the square of 76, not in the whole square. In the slots view the box is 32 in the middle of the 40.
4. **Icons on a book's picture** are smaller than on a blueprint's: each icon's rectangle in the 64 box, `[x, y, w, h]`, becomes `[32 + (x - 32) * 0.64, 29.5 + (y - 32) * 0.64, w * 0.64, h * 0.64]`. It holds for a book as a page and for the picture beside the path; whether an item is a book comes from its prototype's type (as `Game::planner_kind` has it), not from its name.
5. **The picture beside the path** is in the box [460, 83, 64, 64].
6. **The list's lines** go from 461 to the panel's right edge less 12, at 83 under the row's top: 1 high in (21, 21, 21) and 1 under it in (88, 88, 88). There is none under the last place.
7. **Words:** a book without a name is "Blueprint book" (`blueprint-book` of `[gui-blueprint-library]`), on its line, on the lines of the books under it and in the header; nothing uses `unnamed-blueprint-book` any more. The header's title is always `blueprint-book`, in the library too; only the window's title is "Blueprint library" there. "Character" over the slots is in the font `default`, white.
8. **The lines beside the picture in the library:** one too many now. The shelf takes the place of "Inventory: Character", so a book of the shelf has two lines (the shelf, the book), a book in it three. `names` holds no entry for the shelf; `lines()`, the window's height and `parent_ref` follow that.
9. **The export button** has the picture `export_slot` in all three windows.

**Tests:** the rectangles of 1, 3, 4 and 5; the lines of a library book at paths of 1 and 2 places, and the way back from them.

### LB2: the hand, and the cases

`client/crates/app/src/{area,book_window,main}.rs`, `client/crates/protocol/src/lib.rs`, `tools/capture/cases.json`, `tools/capture/auto.py` if it checks step names. One commit for the client, one for the cases.

1. **Left click** on a place with an empty hand: a copy comes into the hand. `Outcome::Take(path, BookTake::Hand)` as for a book; `AreaHand` gets `record: bool` (false by default, and cleared with `keep`) and `begin_record(&mut self) -> Option<Command>`, which is `begin_copy` with `keep` false and `record` true. The place shows the hand (`hand_from`) until the hand lets go, as long as this window stays: another tab, book or opening forgets it, and so do a swap (5) and Copy (6).
   - The command goes out with a new `q` and leaves `book_ask` alone: a shelf's take has no `bkw`, and an answer still on its way for a tab or a book must not be dropped.
   - A refused `bp_ok` whose slot is a shelf means that the kept blueprint of before is still in the library stack: `keep` true, `record` false, and `forget_empty_library` isn't called; the `clip` that comes too makes the hand. The two can arrive in either order.
2. **Shift + left click, and Ctrl + left click:** `BookTake::One`, a copy into the inventory. `BookTake::All` is never sent for a shelf.
3. **With something in the hand:** a left click on the place `hand_from` is a new `Outcome::LetGo`, which does what Q does (`book_put_away`). Every other click on a place is `Nothing` and shows no notice: a mod can't put anything into the library. Shift or Ctrl + click on a main slot is an ordinary `Main` click.
4. **Q** lets go of the copy and it is gone; it doesn't go to the inventory.
5. **A click on a main slot** with the copy in the hand puts it there: `library_to_slot` accepts `record` as it accepts `keep`, and sends `BlueprintPut { to, record: true }` (`rec` 1, left out when false). After a swap the hand's item is kept: `keep` true, `record` false.
6. **Copy** of a library book: `BookTake::Hand` of its path, as in 1, and the window stays open. **Export**: `StringGet` with the shelf as slot and the path.
7. With the copy in the hand, closing the window with B or E leaves it there, and it builds as a blueprint from the inventory does.
8. **Cases** `play-library-*`, `needs play test`. A script can't put anything into the library, so these only use what any machine has: B opens and closes it; the tabs; B from the character's window. They expect log lines without the number of pages.

**Tests:** a refused take in both orders of its two answers; a take while a tab's answer is on its way; the JSON of `BlueprintPut` with and without `rec`; each click of 1 to 3 with an empty hand, a library copy, a kept blueprint and an iron plate; Q; the swap.

**Not in this step:** the windows of blueprints and planners in the library; search; the arrow buttons in the title; changing anything in the library (mods can't).
