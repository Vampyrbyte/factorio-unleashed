# Names, info boxes and search in the character window (phase 4, step 2, third part)

Goal: the character window speaks the player's language, shows an info box for the item or recipe under the mouse, and its recipes can be searched as in the game.
Not here: an item's own figures beyond the stack size (belt speed, power use, damage...), "Total raw", info boxes for entities in the world and for the quickbar's page buttons, the "Search (key)" and tab boxes' key hints,
rich text pictures, languages written right to left, the blur behind a box, a text cursor that moves inside the search text. Builds on `crafting.md` and `inventory.md`. Client only; the bridge doesn't change.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**Words.** `factorio --dump-prototype-locale` (2.6 s) writes `script-output/<kind>-locale.json`, `{"names": {NAME: TEXT}, "descriptions": {NAME: TEXT}}`, in the language of `[general] locale=` in the config it is given. We need `item`, `recipe`, `fluid`, `item-group`.
The interface's own words are in the install's `core/locale/<language>/core.cfg` (sections `[name]`, lines `key=text`, `;` or `#` comments): `[description]` `ingredients`, `products`, `crafting-time`, `recipe`, `stack-size`;
`[gui]` `character`, `crafting`, `nothing-found`; `[gui-logistic]` `trash-slots`. Fonts: `core/locale/<language>/info.json` gives a list of files for each font name; a character missing in the first is taken from the next that has it.

**Info box, place.** Its top is the hovered slot's bottom; its left is the slot's right edge for an inventory slot, 8 more for a recipe or a queue entry. A group tab has a small box with the group's name, 20 right of and 22 below the mouse.
No room below: it goes above, its bottom at the slot's top. Never past the window's right edge (moved left) or its top. It appears at once and is drawn over everything, also the quickbar. None while an item is in the hand (not measured: our choice, since the item hangs there), or over an empty slot. With the window shut, the queue's entries and the quickbar's filled slots have theirs.

**Info box, look.** Parts one under another, all as wide as the widest line needs (texts wrap at 356), 8 between a line's text and the box's edge:
- Title: 30 high with its line, frame `tooltip_title_frame_light`, text `default-bold`, black, middle 14 below the top.
- Body: frame `tooltip_panel_background` (nearly opaque dark, 0.88), lines 20 apart, the first line's middle 14 below the body's top, 8 below the last line's middle to the bottom.
- Label and value on one line: "Stack size:" in 255,230,192 `default-semibold`, the value white `default`.
- **An item:** title its name; its description if it has one (`default`, white, wrapped); "Stack size: 100".
- **A recipe:** title "Transport belt (Recipe)"; "Ingredients:" (`default-bold`, 255,230,192); one row for each ingredient: 36 high, the icon 32 x 32 at 8 from the left, text from 44: "1 ×" `default-bold`, then the name `default`;
  a thin line (118 grey, from 44 to the right edge less 8); the crafting time "0.5 s Crafting time" (number `default-bold`), from 44; a body line (1 dark, 1 light); "Products:" and its rows alike. Then, 5 lower, the product's item box when the recipe makes one kind of item.
- **Ingredient colours:** enough in the inventory: white, "8 ×". Not enough, but what is missing can be made by hand from what is there: orange 248,167,56, "1 ×". Else red 254,141,141 with what there is: "0/1 ×".
  This is counted in the list's order, what an earlier ingredient takes is gone for the later ones (measured: a belt with 2 plates and no gear shows the plate white and the gear red).

**Search.** Ctrl + F (`focus-search`) or the button (`frame_action_button`, `utility-sprites` `search`, 24 x 24, 8 left of the close button) opens a field left of the button (104 wide, 24 high, 8 between them) with the keyboard in it, and the button looks `selected`.
- Everything typed goes into the field, E too: no control acts. Backspace takes the last character off, held it repeats.
- A recipe is found when its name (in the player's language) has the text in it, upper and lower case alike, spaces included ("belt fast" finds nothing). The found ones keep their order and their subgroups' rows; rows with none go.
- Groups with nothing found: their tabs are `disabled`, the icon in grey, and can't be opened. When the open one has nothing, the first with something is shown; when the text changes back, the chosen group is shown again.
- Nothing at all: a red band (84,36,36) in the grid's first row, all its width, with "Nothing found" (`default-bold`, white, centred).
- A click elsewhere in the window takes the keyboard out of the field (its look goes from `active_background` to `default_background`), the search stays. A click in the field gives it back.
- Escape closes the search (field empty, everything shown again); a second Escape the window. The button closes it as well. Closing the window ends the search.

## TT1a: words (`assets`: new `src/words.rs`, `install.rs`, `lib.rs`; `app/src/`: `graphics.rs`, `game.rs`, `inventory.rs`, `main.rs`)

1. `Install::language(&self, config: Option<&Path>) -> String`: `[general] locale=` of `config`, the path `main.rs` chose for the keybinds (the running game's). `main.rs` works it out once, for `graphics::Graphics::new(install, language)` and the `Ui`. The value missing, empty or `auto`: from `LC_ALL`, `LC_MESSAGES`, `LANG` (first set one; `de_DE.UTF-8` gives `de`, `pt_BR` `pt-BR`), the first of "language-COUNTRY" and "language" that has a folder in `core/locale`; else `en`. Pure part tested apart.
2. `ensure_words(install, mods, language) -> Result<PathBuf>`: beside `data-raw-dump.json` in the same cache folder, `words-<language>.json`; made by running `--dump-prototype-locale` as `ensure_dump` runs `--dump-data` (share the code: work folder, config with `locale=`, error text) and joining the four files. Off the render thread, after the data dump, in the same place in `graphics.rs`.
   The joined file is `{"item": {"names": {}, "descriptions": {}}, "recipe": .., "fluid": .., "item-group": ..}`. A failure is a warning: names are then the prototype names.
3. `Words { items, recipes, fluids, groups: HashMap<String, Word>, ui: HashMap<(String, String), String> }`, `Word { name: String, description: String }`; `Words::load(install, language, path)`; `core.cfg` of `en` first, the language's over it. Accessors `item(&str) -> &str` and so on fall back to the name asked for; `ui(section, key) -> &str` to the key.
   `plain(text) -> String` takes the rich text away: `color`, `/color`, `font`, `/font` tags are removed; `[item=x]`, `[fluid=x]`, `[recipe=x]` become the name; `[entity=x]`, `technology`, `virtual-signal`, `tile`, `item-group`, `img`, `gps`, `tip` become `x`; anything else in brackets stays.
   A line with `KEY-CODE-NOT-DEFINE-IN-HEADLESS-MODE` is left out (the dump can't fill in keys). `\n` is a new line. The names are filled first, then the descriptions are made plain.
   Kept in `GraphicsDb::words`, set by the loader thread before it sends the db; `Game::words() -> Option<&Words>` beside `gui_db`.
4. "Character", "Crafting" and "Trash slots" come from the words (`inventory::View` gets `words: &Words`).

## TT1b: fonts (`assets/src/gui.rs`, `assets/src/death.rs`, `app/src/ui.rs`)

1. `Ui` takes the fonts from the language's `info.json`, all files of a name, loaded when first needed; each character is drawn from the first that has it. Kerning only between two characters of one file. `font_file` becomes `font_files(install, language, from) -> Result<Vec<PathBuf>>` (`death.rs` takes the first of `en`'s).
   Most languages' `info.json` has no `font` part: without it, or without that font name, `en`'s list is taken (test with made-up JSON).
   A file has a character when its `glyph_id` isn't 0; when none has it, the first file is used. Each file's pixel size comes from its own metrics through `text_px` with the same em; the baseline is the first file's.
2. `Ui::text_width(font, em, text) -> f32` and `Ui::wrap(font, em, text, width) -> Vec<String>` (at spaces; a word too long is cut; text without spaces is cut anywhere), with the same pens as `text` (one helper).

## TT2: info boxes (new `app/src/tooltip.rs`; `inventory.rs`, `craft_queue.rs`, `main.rs`, `assets/src/gui.rs`)

1. Pure and tested: `Tip` (a list of parts: `Title(String)`, `Text(String)`, `Pair { label, value }`, `Heading(String)`, `Row { icon: IconOf, amount: String, name: String, colour: RowColour }`, `Time(String)`, `Line`, `Gap`), `item_tip(name, words, stack_sizes)`, `recipe_tip(recipe, recipes, words, counts)`, `group_tip` (one `Title`).
   `enum IconOf { Item(String), Fluid(String) }` (a fluid's row has no icon for now), `enum RowColour { White, Orange, Red }`. Heights: `Text` (each line), `Pair`, `Heading`, `Time` 20; `Row` 36; `Line` 8 with its two pixels in the middle; `Gap` 5. The box is as wide as its widest part + 16.
   The client puts the `:` after "Ingredients", "Products" and "Stack size". The product's item box follows only with exactly one product, an item.
2. `ingredient_state(recipe, recipes: &[Recipe], have: &HashMap<String, f64>) -> Vec<State>` with `Enough`, `Makeable`, `Missing { have }`: as measured. What is missing is made with the first hand recipe that has the item as a product (enough crafts of it), its ingredients taken the same way, at most 8 deep and never the same recipe twice in one chain;
   an attempt that fails gives back what it took. Fluids are always `Missing { 0 }`. `have` is the sum of the main inventory's slots.
   `Enough` takes the amount. `Makeable` takes what is there, makes `ceil(missing / yield)` crafts, and drops the surplus. `Missing` takes what is there too.
   Tests: the measured belt; a pump with 1000 plates and no pipe (pipe orange, steel and engine red); two ingredients a and b that each need 2 plates to make, with 3 plates and neither held: a `Makeable`, b `Missing { 0 }`; a loop of two recipes.
3. Amounts as the game writes them: whole numbers plain, else up to two decimals without trailing zeros; seconds "0.5 s", "2 s".
4. `place(anchor: [f64; 4], size: [f64; 2], shift: f64, window: (u32, u32)) -> [f64; 2]`: as measured; tested: below, above, moved left, higher than the window (top 0).
   `shift` is 0 for inventory, trash and quickbar slots, 8 x the bar's scale for recipes and queue entries; left = anchor's right + shift, top = anchor's bottom. The group box's anchor is the point `[mouse x + 20 s, mouse y + 22 s, 0, 0]` with shift 0. `window` is the whole screen.
5. `piece()` in `gui.rs` multiplies the tint's alpha by the layer's `opacity` (1 when it has none); tested. Without it the boxes are opaque.
6. Drawing at the bar's scale (not the shrunk window's), with its own key (what is hovered, the counts it shows, words loaded, arrivals), its quads after the hand's item's. The hovered thing comes from the window's, the queue's and the bar's hits (a quickbar slot with an item: the item's box).

### TT2, second round (from the first pictures beside the game's)

Places, texts, colours and order match. To fix:
1. A body ends 13 below the last text line's middle, not 8 (a row: 2 below its 36): the edge cuts the last line now.
2. A recipe's box and its product's box are equally wide: the wider of the two.
3. The crafting time has the game's clock before it (`utility-sprites` `clock`, 16 x 16, 1 before the number), and the "s" is bold with the number.
4. A tab's box is dark: frame `tooltip_frame`, the name `default`, white, one line; 26 high.

## TT3: search (`crafting.rs`, `inventory.rs`, `keybinds.rs`, `main.rs`)

1. `Control::FocusSearch`, `focus-search`, default Ctrl + F; only while the window is open.
2. `crafting::Panel` gets `search: Option<Search>`, `Search { text: String, typing: bool }`. `pages(recipes, found: impl Fn(&Recipe) -> bool)` makes a page for every group of the whole list, found or not; only found recipes go into `rows`, a subgroup with none makes no row.
   `Panel::page`: the chosen group's page if it has rows, else the first with rows, else None (then the red band is drawn); it never changes `group`. Each change of the text sets the scroll to 0. `Grid` gets `disabled: Vec<bool>` (pages without rows): `hit` gives None for such a tab.
   The page cache's key takes the text and whether the words are loaded. Lower case with `to_lowercase` on both sides.
3. Typing: new `fn typed(&mut self, code: KeyCode, text: Option<&str>) -> bool` in `main.rs`, true when the field took the press. `KeyboardInput` calls it for every press, repeats too, before the `!event.repeat` filter, and stops when it is true; the script's `type` and `key` steps call it as well.
   It acts only while `window_covers()` and `typing`. F11, F10 and Ctrl + Q keep working. Escape and Backspace go by `code`; Ctrl + F (`keybinds.pressed(FocusSearch, ..)`) is taken and does nothing; else the characters of `text` that aren't control characters are added. At most 100 characters.
   When typing starts, only `self.controls.release_all()` and `self.camera.keys = PanKeys::default()` (not the held buttons or modifiers). Releases still reach the controls. When the text is wider than the field its end is shown. A line 1 px wide after the text marks the place (no blinking).
   With the search open but not typing, Escape still closes the search first, and Ctrl + F gives the field the keyboard again. `Window::set_open(false)` ends the search (death closes the window that way).
4. `Hit::Search` (button) and `Hit::Field`, both before the panel's: `Layout::hit(point, grid, searching: bool)`. Only the left button on `Hit::Search` opens or closes; any button on `Hit::Field` starts typing; any other press ends typing, also one on the bar or the queue: in `window_input`, before the early return for `gate_hit()`.
5. Styles (`assets/src/gui.rs`): `GuiDb::fields: HashMap<String, FieldStyle>`, `FieldStyle { font: String, width: f32, default: Look, active: Look }`, from every `textbox_style` (`default_background`, `active_background`). `search_popup_textfield` has only a width and no `parent`: in `merged()` a `textbox_style` without one inherits `textbox`, as buttons and frames have their root.
   The field is `search_popup_textfield`, 24 high, its text black, 3 from the left. A greyed icon: `UiQuad` can't take colour out, so the tab's icon is drawn at 0.5 opacity instead.
6. Log: `search: open`, `search: "gear": 1 found`, (once for each change of the text, N over all recipes), `search: closed`.

## TT4: script and cases (`input_script.rs`, `main.rs`, `tooltip.rs`, `tools/capture/cases.json`, `tools/capture/capture.py`)

1. Script step `{"type": "gear"}`: the text as if typed, one character after another (error line when nothing is typing), one `typed` call each. `{"key": "escape"}` (`Step::Key(KeyCode)`; only `escape` is accepted). `{"tap": "focus-search"}` works as every control. A log line when the hovered thing changes (not when only its counts do; a quickbar slot is an item, a queue entry a recipe): `tip: item iron-plate`, `tip: recipe transport-belt`, `tip: group combat`, `tip: none` (names as in the data, not the words).
2. `capture.py`'s `write_config` adds `[general]` `locale=en` (once, if there is a `[general]` already): the cases type English names.
3. Cases, at `-200,-280`, "needs play test", in the `play-craft-*` style: `setup` `{"clear": 12, "research": true, "only_items": true, "items": .., "craft_speed": -0.99}`, `controls` `["open-character-gui", "focus-search"]`, with `title` and `play`. 100 iron plates, `play-tip-names` 1:
   - `play-search-and-craft`: open, `craft_tab` `logistics` and a click, focus-search, type `gear`, `{"recipe": "iron-gear-wheel"}`, left: queue gear wheel 1; log `search: "gear": 1 found`.
   - `play-search-types-e`: open, focus-search, type `e`, `{"inventory": 1}`, left: log `search: "e"` and `inventory: left on main 1, nothing sent, hand: iron-plate (100 of it)` (the window is still open).
   - `play-search-escape`: open, focus-search, type `zz` (`search: "zz": 0 found`), `{"key": "escape"}` (`search: closed`), `craft_tab` `logistics` and a click, `{"recipe": "iron-chest"}`, left: queue iron chest 1.
   - `play-tip-names`: open, `craft_tab` `logistics` and a click, `{"inventory": 1}` (`tip: item iron-plate`), `{"recipe": "transport-belt"}` (`tip: recipe transport-belt`).

## Rules

No text of the game in the repo: words come from the install at run time, tests use made-up ones. No names of items or recipes in the client outside tests. Everything a box says comes from the prototype data, the words, or what the bridge sent.
Checks for each part as in `crafting.md`; one commit a part (TT1a, TT1b, TT2, TT3, TT4). The planner runs the cases and takes the pictures.
