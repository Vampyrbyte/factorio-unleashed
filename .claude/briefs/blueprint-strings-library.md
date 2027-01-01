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

Branch `auto/strings` in both repos, from `auto/books`. ST0 the bridge, ST1 the client's messages and the system clipboard, ST2 the two windows and their wiring, one after the other. The import window is opened by the shortcut bar's button, which comes with 4d; until then the script step opens it, and the PR says so.

### ST0: the bridge

`mod/scripts/planners.lua`, `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py`, and `tests/fake_factorio.lua` if its `import_stack` lacks something. One commit.

1. **`bp_get {q, i, pt?}`** finds its stack with `stack_for` (a page of a book too). Its answer stays as it is.
2. **`bp_set` with `i` -1 and `keep` 1** is the import into the hand: first `put_away(c)`, whatever the library stack is (refused: `save_refused`, nothing imported). Then the string goes into the library stack, `lib_keep` is set and `lib_from` is nil. Answers `bp_ok {q, i = -1, item}`, then as `M.look` for -1. `import_stack` gives 0 or -1: imported (-1: the `msg` as now). 1, an error, or an empty stack afterwards: the library stack is cleared, `lib_keep` is nil, and the answer is `bp_ok {q, i = -1, item = "", no = 1}`, without a `msg` (the client shows the game's words). Every other use of `bp_set` stays as it is.
3. A part that is missing or malformed answers nothing, as now.

**Tests:** the string of a page; an import with and without something kept in the hand (it goes to the inventory first), one that is refused with a full inventory; a bad string (`no`, the library stack empty); in three parts.

### ST1: messages and the clipboard

`client/crates/protocol`, `client/crates/app/src/{game,clipboard}.rs`, `client/Cargo.toml`, `client/crates/app/Cargo.toml`. One commit.

1. **Commands:** `StringGet { q, slot, path }` (`bp_get`), `StringImport { q, id, text }` (`bp_set` with `i` -1, `keep` 1, and `id`, `part`, `parts`, `d`: parts of 8000 bytes, one message each; the text is ASCII, and a text with any other character is refused before sending).
2. **Message:** `ServerMsg::BlueprintString` from `bp` with all its fields, joined by part number in `game.rs` as `BookGather` joins `bkw`. `err` gives a missing one.
3. **`clipboard.rs`:** the system clipboard through the `smithay-clipboard` crate (the client is Wayland only; the crate takes the display handle of the winit window). `Clipboard::new(window) -> Option<Self>`, `read() -> Option<String>`, `write(String)`. Without a Wayland display it is None, and copying and pasting then do nothing but log a line. It is dropped before the window (the crate needs the display alive).

### ST2: the windows

New `client/crates/app/src/string_window.rs`; `main.rs`, `input_script.rs`, `{blueprint,planner,book}_window.rs` (the export buttons work and aren't shown as disabled any more), `text_field.rs`. Two commits: windows with wiring, cases.

1. **Both windows:** 660 by 455, in the middle of the screen, over whatever window is open, with the title, a close button, the text box (from x 12, y 44 to the frame's sides less 12, its bottom 56 above the frame's) and the buttons in the band below. Words: export's title by the item's kind (`[gui-blueprint-library]` `blueprint-string`, `blueprint-book-string`, `deconstruction-item-string`, `upgrade-item-string`), `copy` and `paste` of the same section, import's title `import-string`, its button `import`.
2. **The text box** shows the text broken at the box's width (a string has no spaces: it breaks after any character), only as many lines as fit, the last ones when the text is longer, with the wheel scrolling by lines. Only the lines shown are laid out: strings can have hundreds of thousands of characters, and a frame must not walk through all of them (the break positions are computed once for a text and a width, by characters of a fixed advance or kept in the window).
3. **Export:** the button in each of the three windows sends `StringGet` with the window's slot and path; the window opens with the answer, over the one that stays open. The whole text is selected. "Copy" and Ctrl+C write it to the clipboard. Escape and X close only this window. Typing does nothing.
4. **Import:** the box has the keyboard. Typing, Backspace, Enter (adds a line), Ctrl+V and "Paste" put text in. "Import" sends `StringImport` with all white space taken out, and the window closes. An empty text sends nothing. With the answer: `string-import-successful` with the item's name as the notice at the cursor, and the clip makes the hand (`begin_copy` beforehand, `hand_home` for what it held); with `no`: `failed-to-import-string` without its reason (the bridge doesn't know it: the `: __1__` is cut), and the hand is empty.
5. While one of the two is open, every key and click goes to it, E too.
6. **Script steps:** `{"string": PART}` with `copy`, `paste`, `import`, `close`, `text`; `{"string": "open-import"}` opens the import window; `{"clipboard": TEXT}` sets what "Paste" reads, and the log says what "Copy" wrote: `string: copied N bytes, HASH` and `string: opened blueprint, N bytes`. Under the script the system's clipboard isn't used.

**Cases** (`play-string-*`, `needs play test`): export a blueprint, a page of a book and a planner; copy, delete the blueprint, import it again and build it; a bad string; import with something in the hand.

**Not in this step:** the reason of a failed import, the progress of a long import, selecting part of the text.
