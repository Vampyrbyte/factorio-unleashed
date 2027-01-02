# The shortcut bar (phase 4, step 4d)

The buttons beside the quickbar. Branch `auto/shortcut-bar` in both repos, from `auto/library`. One after the other: SB0 (bridge), SB1 (data), SB2 (layout and drawing), SB3 (clicks, keys, tooltips, script), then the cases.

**Not here** (the button is drawn switched off, with its tooltip): the three wires, the remotes, tall entities. The client can't do these things yet. **Left out:** the list behind the small button at the right (choosing and ordering the buttons), and mods' own buttons (action `lua`): a mod can't raise `on_lua_shortcut` for another, so they have to wait for step 6.

## Measured in the game (2.1, interface scale 1, window 1856x1016, real clicks)

**Where things are:** the bar stands against the quickbar's right edge, as high as the quickbar, with as many rows. From its top left corner: the buttons' panel at (8, 8), 40 x columns wide and 40 x rows high; the button in column c and row r at (8 + 40 c, 8 + 40 r), 40x40. The bar is 8 + 40 x columns + 16 wide (19 buttons in 2 rows: 10 columns, 424 wide).

**Order:** down the columns: the first button top left, the second under it, the third at the top of the next column. Columns = buttons / rows, rounded up. Sorted by `order`, then by name.

**Which:** `toggle-tall-entity-visibility` is `hidden` without Space Age and isn't shown. The player's own choice and order is `shortcut-bar` in the game's `player-data.json`, a list of `{"name", "docked", "enabled"}`. Unticking a button in the game's list takes it off the bar and the rest close up.

**Looks:** styles `shortcut_bar_button`, `shortcut_bar_button_blue`, `_red`, `_green` by the prototype's `style` (`default` or none: the plain one). The picture is the `icon` (56 px), drawn 28x28 in the button's middle.

| state | look |
|---|---|
| can be used | `normal`, picture as it is |
| hovered, can be used | `hovered` with its glow |
| a switch that is on (Alt mode, roboport, exoskeleton), not hovered | `selected` |
| can't be used (hovered or not) | `disabled`; the picture's colours inverted (1 - value, same alpha) at a quarter of its opacity: 29 on 58 becomes 100 |

The button of the thing in the hand has no look of its own.

**When a button can be used:** undo and redo when there is something to undo or redo; the roboport and exoskeleton switches when the worn armour holds such a piece; paste always (without a copy a click does nothing). The others always. No research is needed for any of these.

**Left click:** does what its key does.

| button | result |
|---|---|
| Alt mode | switches it |
| undo, redo | as Ctrl+Z, Ctrl+Y |
| copy, cut, blueprint, both planners | the tool is in the hand; what was in the hand goes back to the inventory. A second click leaves it in the hand |
| paste | the last copy in the hand |
| import string | the import window |
| blueprint book | a new, empty book in the hand. Q clears it: it doesn't go to the inventory |
| roboport | `allow_dispatching_robots` changes |
| exoskeleton | the grid's `inhibit_movement_bonus` changes |

Right and middle click do nothing. Shift + left click is as a left click.

**Tooltip:** the name with the first key in brackets, "Copy (Control + C)"; without a key only the name ("Import string", "Blueprint book"). Under it the description of the item the button gives, when it has one ("Save designs for automated construction."). A button that can't be used has the same.

## SB0: the bridge makes a new book

`mod/scripts/planners.lua`, `mod/scripts/session.lua`, `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/03_research_circuits_map.py` (and `tests/fake_factorio.lua` if it lacks something). One commit.

1. **`bk_new {q, item}`**, `M.book_new(cmd)` beside `M.planner_copy`, `handlers.bk_new` beside `handlers.pl_copy`. Without a character: nothing, as `planner_copy`.
2. `item` (read as `tostring(cmd.item or "")`) must name an item prototype (`prototypes.item[item]`) whose `type` is `blueprint-book`; else `save_refused(q, -1, "That isn't a blueprint book")`.
3. `put_away(c)`; refused: `save_refused(q, -1)`, then `look_at(c, -1)` (as `shelf_take` does), and the library stack stays as it was.
4. `cursor_stack().set_stack({name = item})`, `lib_keep` and `lib_from` nil (so that letting go clears it, as a copy of a library record), `puppet.send_inventory_now()`, then `bp_ok {q, i = -1, item}` and `look_at(c, -1)`, as `planner_copy` ends for a book.
5. Docs: a row after `bk_put`. `tools/protocol.py` as for the other `bk_` commands.
6. Tests, at the end of slice 03's book tests, adding no ticks: a new book is in the library stack, empty, `bp_ok` with `i` -1 and the item's name; `bp_put` without `to` clears it and the inventory has no more books than before; `bp_put` with `to` an empty slot and `rec` 1 puts it there; a kept item in the library stack goes to the inventory first; `item` "iron-plate" and a missing `item` are refused and the library stack stays; a kept item with a full inventory: refused with both messages (`bp_ok` `no` 1, then the clip), and it stays. The fake's `item_protos["blueprint-book"]` needs `type = "blueprint-book"`.

## SB1: the shortcuts' data (`assets`)

One commit. Files: new `assets/src/shortcuts.rs`, `assets/src/gui.rs`, `assets/src/words.rs`, `assets/src/install.rs`, `assets/src/lib.rs`.

```rust
/// What a shortcut button does, by its prototype's `action` and the type of the item it gives.
#[derive(Debug, Clone, PartialEq)]
pub enum ShortcutAct {
    AltMode, Undo, Redo, Paste, ImportString, Roboport, Movement,
    Copy, Cut, Blueprint, Deconstruct, Upgrade,
    /// A new book of this item.
    Book(String),
    /// Something the client can't do yet.
    Other,
}

/// (`Layer` has no `PartialEq`, so neither has this: tests compare fields.)
#[derive(Debug, Clone)]
pub struct Shortcut {
    pub name: String,
    pub act: ShortcutAct,
    /// The item it gives, for the tooltip's text.
    pub item: Option<String>,
    /// The control of its key (`associated_control_input`).
    pub control: Option<String>,
    /// The button's style: `shortcut_bar_button`, or the one of its `style`.
    pub style: &'static str,
    pub icon: Vec<Layer>,
}

/// The shown shortcuts, sorted by `order` and then by name.
pub fn from_dump(dump: &Value) -> Vec<Shortcut>;

/// `list` in the player's own order, without the ones the player took off the bar. `player_data` is the text of the
/// game's `player-data.json`. A shortcut the file doesn't name comes after the named ones, in `list`'s order. Without
/// a readable `shortcut-bar` list, `list` as it is.
pub fn arranged(list: Vec<Shortcut>, player_data: &str) -> Vec<Shortcut>;
```

1. `from_dump` reads `dump["shortcut"]`. Left out: `hidden` true, `action` `lua`, and those without a readable icon. `order` missing is "".
2. `act`: `toggle-alt-mode`, `undo`, `redo`, `paste`, `import-string`, `toggle-personal-roboport`, `toggle-equipment-movement-bonus` by the `action`. `spawn-item` by the prototype type the dump has `item_to_spawn` in, never by its name: `copy-paste-tool` is Copy, or Cut when it has `cuts` true; `blueprint` Blueprint; `deconstruction-item` Deconstruct; `upgrade-item` Upgrade; `blueprint-book` Book. Everything else Other.
3. `style`: `blue`, `red`, `green` give `shortcut_bar_button_blue`, `_red`, `_green`; anything else `shortcut_bar_button`. They are in `GuiDb::buttons` already if all button styles are read; check it, with a test against a small style table.
4. The icon is read as the file's other icons are (`icon`/`icon_size`, or `icons`).
5. `GuiDb` gets `pub shortcuts: Vec<Shortcut>`, filled in `GuiDb::from_dump` with `shortcuts::from_dump`.
6. `arranged`: an entry is off the bar when its `enabled` or its `docked` is `false` (missing counts as true). Names it doesn't know are skipped; a name listed twice counts once. **Nothing of `player-data.json` is ever logged or kept**: it also holds the player's account token. Only `shortcut-bar` is read from it, and an error says only that the file couldn't be read.
7. Words: the `shortcut` kind joins `kinds` in `ensure_words`, and the check that makes an old cache again (`words_have_entities`) asks for it too. `Words` gets `pub shortcuts: HashMap<String, Word>` and `pub fn shortcut<'a>(&'a self, name: &'a str) -> &'a str`, as the others.

Tests: order and the tie by name; hidden and `lua` left out; every `act` from a small dump, with the planners and tools under made-up item names; `arranged` with an order of its own, one off the bar, an unknown one, a missing one, twice the same, text that isn't JSON, and JSON without the list; the cache check.

## SB2: the bar on the screen

One commit. Files: new `app/src/shortcut_bar.rs`, `app/src/quickbar.rs`, `app/src/main.rs`, `app/src/ui.rs`, `app/src/game.rs`, `app/src/undo_order.rs`, `app/src/equipment.rs`, `world/src/lib.rs`, `render/src/ui_pass.rs`, `render/src/ui.wgsl`, `render/src/lib.rs` (its test makes a `UiQuad`).

**The inverted picture:** `UiQuad` gets `pub invert: bool`; the instance a `f32` for it, and `fs_main` turns the sample's rgb into `1 - rgb` before the tint when it is over 0.5 (straight alpha, alpha unchanged). Every place that makes a `UiQuad` passes `false`. New in `ui.rs`:

```rust
/// A shortcut's picture: its layers over the `size` pixel square in the middle of `at`. `off`: inverted, at a quarter
/// of its opacity.
pub fn shortcut_icon(&mut self, out: &mut Vec<UiQuad>, layers: &[Layer], at: [f64; 4], size: f64, off: bool);
```

`size` is in window pixels (28 x scale).

**Where the bars stand.** Ours keeps the quickbar centred while the shortcut bar fits beside it; when it doesn't, the quickbar moves left just enough, and when both together are wider than the window the shortcut bar isn't shown and the quickbar is centred as before.

- `quickbar::Layout::new(window, scale, rows, side: f64)`: `side` is the shortcut bar's width at scale 1 (0 for none). `both = (468 + side) x scale`. If `side > 0` and `both <= window width`: `x0 = min(floor((w - 468 scale) / 2), floor(w - both))`. Else `x0` as now.
- `shortcut_bar::width(count, rows) -> f64`: 0 for no buttons, else `8 + 40 x ceil(count / rows) + 16`.
- `shortcut_bar::Layout::new(bar: [f64; 4], window: (u32, u32), scale, rows, count) -> Option<Layout>`: `bar` is the quickbar's rectangle; `None` with no buttons or when it would end beyond the window's width (half a pixel of slack). Methods `bar()`, `panel()`, `button(n)` and `hit(point) -> Option<Hit>`, `Hit::{Button(usize), Bar}`.
- In `main.rs` the many `quickbar::Layout::new(renderer.size(), window.scale_factor(), self.opts.quickbar_rows)` become one helper that also knows the number of shortcuts, so that every window and the crafting queue follow. A free function taking what it needs, where a method would borrow all of `self`.
- `quickbar::Bar::update` makes its own `Layout`: `quickbar::View` and its `Key` get `side` too, so that the drawn bar is where the clicks are and is drawn again when the shortcuts arrive.

**The list shown** is `App::shortcuts: Vec<Shortcut>`, made once when the interface's data is there: `gui_db().shortcuts`, arranged with the `player-data.json` beside the running game's log (`RunningGame::log`'s folder) when there is one that can be read. The running game is a local of `App`'s start, so `App` keeps that folder. Log one line: how many buttons, and whether they are in the player's own order.

**Drawing**, `shortcut_bar::Bar` as `quickbar::Bar` is made (a `Key` of what it was drawn from, `update`, `quads`): the frame with the style `quick_bar_slot_window_frame`, `quick_bar_inner_panel` under the buttons, then each button's look and picture by the table above; a hovered button's glow last (`Ui::slot_look`, `Ui::glow`). Places without a button stay the panel. `prepare` the hovered, selected and disabled looks. Shown exactly when the quickbar is. Its quads come right after the quickbar's, under every window. They are also counted in `under`, where `self.bar.quads().len()` is added up for the blueprint window's preview.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Off, Ready, On }

/// What the bar needs to know of the game to say what each button can do.
pub struct Now { pub alt_mode: bool, pub undo: bool, pub redo: bool, pub roboport: Option<bool>, pub movement: Option<bool> }

pub fn state(act: &ShortcutAct, now: &Now) -> State;
```

`roboport` and `movement`: None without such a piece, else whether it is switched on. `undo`/`redo` from `UndoOrder` (new `can_undo`, `can_redo`, and methods of those names on `Game`, whose `undo_order` is private). The worn armour's grid: `World` gets `pub character_grid: Option<Grid>`, kept from `eq` with kind `char` as `vehicle_grid` is from `veh`, with `w` 0 giving None, and forgotten wherever `vehicle_grid` is. A piece counts by its type (`roboport-equipment`, `movement-bonus-equipment`) in `GuiDb::equipment`, ghosts don't (`equipment::has_movement` has the rule; give it a sibling or a kind). `roboport_on` None with a roboport there counts as on, as `equipment::disabled` says.

Tests: the layout (19 in 2 rows: 10 columns, 424 wide; button 1 under button 0; 1, 3 and 4 rows; hits on buttons, the frame and outside); the quickbar centred in a wide window, moved left just enough in a 1280 wide one (x0 388 with 19 buttons), unchanged without room for both (800) and with `side` 0; `state` for every act; the quickbar's existing tests with `side` 0.

## SB3: clicks, keys, tooltips, script

One commit. Files: `app/src/main.rs`, `app/src/shortcut_bar.rs`, `app/src/area.rs`, `app/src/keybinds.rs`, `app/src/tooltip.rs`, `app/src/input_script.rs`, `protocol/src/lib.rs`.

1. **Clicks:** `GateHit` gets `Shortcut(shortcut_bar::Hit)`, found after the quickbar's. `bar_input` takes the press and its release as the quickbar's, so that nothing behind the bar is clicked. Only the left button, with no modifier or Shift, on a button whose `State` isn't `Off` does something. Each press logs `shortcut: NAME`, or `shortcut: NAME is off`.
2. **One place for each action**, used by the key and by the button. Split out of `hand_keys` and `alt_step`, with no change to what the keys do: taking a tool, taking the copy, undo and redo (with `split_build_press`), switching Alt mode. What `hand_keys` does after its keys (`forget_hand_left`, the hand's log line) holds for the button too. The button leaves `alt_key` alone.
3. **Import string:** `script_open_import` becomes `open_import`, used by the script and the button.
4. **The book:** `Command::BookNew { q: u32, item: String }`, `{"t": "bk_new", "q", "item"}`. The button does as `App::library_take` with `BookTake::Hand`: `hand_home`, `begin_record`, send its command, then `BookNew`. `put_into` and Q then work as for a record's copy. A refusal (`bp_ok` `no` 1 with `i` -1): what the hand held stays. `App` keeps the `q` of its `BookNew`; in `blueprint_answer`, before the blueprint window's branch and before `forget_empty_library`, an answer with that `q` is taken from `App`, and when refused it calls `area.library_kept()` and returns (the clip may have come first). `command_line` gets a line for it.
5. **The switches:** `Command::EquipSwitch { movement: bool, on: bool }`, `{"t": "eq_toggle", "kind": "char", "what": "roboport" or "movement", "on": 0/1}`. Sent with the opposite of what `character_grid` says now. The look changes when the bridge's `eq` comes.
6. **Keys:** controls `TogglePersonalRoboport` (`toggle-personal-roboport`, default "ALT + F") and `ToggleMovementBonus` (`toggle-equipment-movement-bonus`, default "ALT + E"), doing the same, and nothing without the piece. They join `is_shortcut` and `PASS` in `area.rs`, so that E doesn't open the inventory and the keys don't walk. Alt+F is also F, `pick-items`, which is read with `held` and so without its modifiers: a press that is `TogglePersonalRoboport`'s doesn't set `c.pick`. With a test.
7. **Tooltips:** `Subject::Shortcut { name: String, key: Option<String>, item: Option<String> }` with `shortcut_tip` in `tooltip.rs`: the title `NAME (KEY)` or `NAME` from `Words::shortcut`, then the item's description if it has one. The anchor is the button. `key` is the first binding the user's keybinds have for the control. The client only knows its own controls, so for another `control` there is no key in the title. Keys are written by a new `keybinds::describe_for(&Binding, &Words) -> String`: "Control + C", "Shift", "Alt" before the key, in the order control, shift, alt, joined with " + "; their names and a lone Alt's are `control`, `shift`, `alt` and `left-alt` of `words.ui("control-keys", ..)`, mouse buttons `mouse-button-1` to `-3` there; any other input as `describe` writes it without modifiers.
8. **Script:** `{"shortcut": NAME}` puts the mouse over that button, as `{"quickbar": N}` does, and logs an error when it isn't on the bar or the bar isn't shown.

Tests: commands' JSON; the two controls' names and defaults, and that Alt+E isn't `OpenCharacter`; the tip with and without key and description; `describe_for`; the script step; `state` Off gives no action (a pure `shortcut_bar::click(button, mods, state) -> bool`).

## Cases (`tools/capture/cases.json`, by hand after SB3)

`play-shortcut-…`: copy an area and paste it, both by the buttons; deconstruct an area; undo and redo of a built chest; import a string from the clipboard; a new book into an inventory slot; the switches with an armour, if a case can wear one; a switched-off button (a wire) does nothing and the world behind it isn't clicked. Then pictures beside the game's: nothing worn, everything on, hovered.

## Done when

`cargo test --workspace`, fmt and clippy pass, the bridge's tests pass but for the 18 known failures, and all automatic cases and pictures are as before.
