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

**To find out first:** whether the records of "My blueprints" can still be read after the game was started anew (`is_preview`), and whether `player.blueprints` is there for the player the bridge plays.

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
