# Blueprint strings and the library (phase 4, steps 4c-2 and 4c-3)

After `blueprint-books.md`. So far only what was measured; the steps are written when books are done.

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
