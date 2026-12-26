# Names, info boxes and search in the character window (phase 4, step 2, third part)

Goal: the character window speaks the player's language, shows an info box for the item or recipe under the mouse, and its recipes can be searched as in the game.
Not here: an item's own figures beyond the stack size (belt speed, power use, damage...), "Total raw", info boxes for entities in the world and for the quickbar's page buttons, the "Search (key)" and tab boxes' key hints,
rich text pictures, languages written right to left, the blur behind a box, a text cursor that moves inside the search text. Builds on `crafting.md` and `inventory.md`. Client only; the bridge doesn't change.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**Words.** `factorio --dump-prototype-locale` (2.6 s) writes `script-output/<kind>-locale.json`, `{"names": {NAME: TEXT}, "descriptions": {NAME: TEXT}}`, in the language of `[general] locale=` in the config it is given. We need `item`, `recipe`, `fluid`, `item-group`.
The interface's own words are in the install's `core/locale/<language>/core.cfg` (sections `[name]`, lines `key=text`, `;` or `#` comments): `[description]` `ingredients`, `products`, `crafting-time`, `recipe`, `stack-size`;
`[gui]` `character`, `crafting`, `nothing-found`; `[gui-logistic]` `trash-slots`. Fonts: `core/locale/<language>/info.json` gives a list of files for each font name; a character missing in the first is taken from the next that has it.

**Info box, place.** Its top is the hovered slot's bottom; its left is the slot's right edge for an inventory slot, 8 more for a recipe or a queue entry. A group tab has a small box with the group's name, 20 right of and 22 below the mouse.
No room below: it goes above, its bottom at the slot's top. Never past the window's right edge (moved left) or its top. It appears at once and is drawn over everything, also the quickbar. None while an item is in the hand (not measured: our choice, since the item hangs there), over an empty slot, or with the window shut (but the queue's entries have theirs then too).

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

## TT1: words (`assets`: new `src/words.rs`, `install.rs`, `gui.rs`; `app/src/graphics.rs`, `ui.rs`)

1. `Install::language(&self) -> String`: `[general] locale=` of `config_ini()`; missing, empty or `auto`: from `LC_ALL`, `LC_MESSAGES`, `LANG` (first set one; `de_DE.UTF-8` gives `de`, `pt_BR` `pt-BR`), the first of "language-COUNTRY" and "language" that has a folder in `core/locale`; else `en`. Pure part tested apart.
2. `ensure_words(install, mods, language) -> Result<PathBuf>`: beside `data-raw-dump.json` in the same cache folder, `words-<language>.json`; made by running `--dump-prototype-locale` as `ensure_dump` runs `--dump-data` (share the code: work folder, config with `locale=`, error text) and joining the four files. Off the render thread, after the data dump, in the same place in `graphics.rs`.
   A failure is a warning: names are then the prototype names.
3. `Words { items, recipes, fluids, groups: HashMap<String, Word>, ui: HashMap<(String, String), String> }`, `Word { name: String, description: String }`; `Words::load(install, language, path)`; `core.cfg` of `en` first, the language's over it. Accessors `item(&str) -> &str` and so on fall back to the name asked for; `ui(section, key) -> &str` to the key.
   `plain(text) -> String` takes the rich text away: `[color=..]`, `[/color]`, `[font=..]`, `[/font]` and `[.. ]` left alone when it isn't one of the game's tags; `[item=x]`, `[fluid=x]`, `[recipe=x]` become the name; other `[kind=x]` tags `x`. `\n` is a new line. Descriptions are kept plain.
   Lives beside `GuiDb` (`Game::gui_db` gets a sister `Game::words`), empty until loaded.
4. `Ui` takes the fonts from the language's `info.json`, all files of a name, loaded when first needed; each character is drawn from the first that has it. Kerning only between two characters of one file. `font_file` becomes `font_files(install, language, from) -> Result<Vec<PathBuf>>`.
   `Ui::text_width(font, em, text) -> f32` and `Ui::wrap(font, em, text, width) -> Vec<String>` (at spaces; a word too long is cut; text without spaces is cut anywhere), with the same pens as `text` (one helper).
5. "Character", "Crafting" and "Trash slots" come from the words.

## TT2: info boxes (new `app/src/tooltip.rs`; `inventory.rs`, `craft_queue.rs`, `main.rs`)

1. Pure and tested: `Tip` (a list of parts: `Title(String)`, `Text(String)`, `Pair { label, value }`, `Heading(String)`, `Row { icon: IconOf, amount: String, name: String, colour: RowColour }`, `Time(String)`, `Line`, `Gap`), `item_tip(name, words, stack_sizes)`, `recipe_tip(recipe, recipes, words, counts)`, `group_tip`.
2. `ingredient_state(recipe, recipes: &[Recipe], have: &HashMap<String, f64>) -> Vec<State>` with `Enough`, `Makeable`, `Missing { have }`: as measured. What is missing is made with the first hand recipe that has the item as a product (enough crafts of it), its ingredients taken the same way, at most 8 deep and never the same recipe twice in one chain;
   an attempt that fails gives back what it took. Fluids are always `Missing { 0 }`. `have` is the sum of the main inventory's slots.
   Tests: the measured belt; a pump with 1000 plates and no pipe (pipe orange, steel and engine red); two ingredients that need the same plates; a loop of two recipes.
3. Amounts as the game writes them: whole numbers plain, else up to two decimals without trailing zeros; seconds "0.5 s", "2 s".
4. `place(anchor: [f64; 4], size: [f64; 2], shift: f64, window: (u32, u32)) -> [f64; 2]`: as measured; tested: below, above, moved left, higher than the window (top 0).
5. Drawing at the bar's scale (not the shrunk window's), with its own key (what is hovered, the counts it shows, words loaded, arrivals), its quads after the hand's item's. The hovered thing comes from the window's, the queue's and the bar's hits (a quickbar slot with an item: the item's box).

## TT3: search (`crafting.rs`, `inventory.rs`, `keybinds.rs`, `main.rs`)

1. `Control::FocusSearch`, `focus-search`, default Ctrl + F; only while the window is open.
2. `crafting::Panel` gets `search: Option<Search>`, `Search { text: String, typing: bool }`, and the pages come from `pages(recipes, found: impl Fn(&Recipe) -> bool)`; the page cache's key takes the text and whether the words are loaded. Lower case with `to_lowercase` on both sides.
3. Typing: while `typing`, every key press goes to the field: `KeyEvent.text` without control characters is added (repeats too), Backspace takes one off, Escape and Ctrl + F as measured (Ctrl + F while typing does nothing). Releases still reach the controls; when typing starts, all controls are let go, as on focus loss. At most 100 characters; when the text is wider than the field its end is shown. A `|` 1 px wide after the text marks the place (no blinking).
4. Hits: `Hit::Search` (button), `Hit::Field`, both before the panel's. A press anywhere but the field ends typing; a press on the bar or the queue too. A disabled tab isn't a hit.
5. Styles: `GuiDb::fields: HashMap<String, FieldStyle>` (`textbox_style`: `font`, `width`, `default` and `active` looks from `default_background` and `active_background`, inherited), field `search_popup_textfield`. A greyed icon: `UiQuad` can't take colour out, so the tab's icon is drawn at 0.5 opacity instead.
6. Log: `search: open`, `search: "gear": 1 found`, (on each change), `search: closed`.

## TT4: script and cases (`input_script.rs`, `tools/capture/cases.json`)

1. Script step `{"type": "gear"}`: the text as if typed, one character after another (error line when nothing is typing). `{"tap": "focus-search"}` works as every control. A log line for each new info box: `tip: item iron-plate`, `tip: recipe transport-belt`, `tip: group combat`, `tip: none` (names as in the data, not the words).
2. Cases, at `-200,-280`, "needs play test", in the `play-craft-*` style:
   - `play-search-and-craft`: 100 iron plates; open, focus-search, type `gear`, `{"recipe": "iron-gear-wheel"}`, left: queue gear wheel 1; log `search: "gear": 1 found`. The recipe is in another tab than the one first open.
   - `play-search-types-e`: open, focus-search, type `e`: the window is still open (then `{"inventory": 1}`, left: the hand has the item).
   - `play-search-escape`: open, focus-search, type `zz` (`"zz": 0 found`), Escape (`search: closed`), `{"recipe": "iron-chest"}`, left: queue iron chest 1.
   - `play-tip-names`: 1 iron plate; open, mouse on inventory slot 1 (`tip: item iron-plate`), on the recipe `transport-belt` (`tip: recipe transport-belt`).
   Escape needs a script step that exists or a new `{"key": "escape"}`. The cases type English names: the capture game's config has no other language; if it had, they would fail, so say so in `_doc`.

## Rules

No text of the game in the repo: words come from the install at run time, tests use made-up ones. No names of items or recipes in the client outside tests. Everything a box says comes from the prototype data, the words, or what the bridge sent.
Checks for each part as in `crafting.md`; one commit a part. The planner runs the cases and takes the pictures.
