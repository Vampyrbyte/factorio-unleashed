# Turret targets and the pump's filter (phase 4, step 3e)

Branch `auto/turrets`, from `auto/settings`. Client and capture tools only: the bridge already sends and takes everything. Build on `settings.rs`, `picker.rs`, `machine.rs` and `settings-windows.md` (the inserter and splitter windows); every rule there still holds unless this brief says otherwise. Not here: storage tanks and pipes, a tank's equipment and logistics, artillery turrets, picker search, the info icons after two of the texts, the filters' boxes "Right-click to clear", the targets' small icons on the preview, and the message for a target that is already listed.

All places and clicks were measured in the game (hidden game, 1856x1016, interface scale 1). x and y are from the right panel's top left; T is a row's top (`TOP` is 196).

## Measured

**Windows.** Gun turret (`ammo-turret`), laser turret (`electric-turret`) and flamethrower turret (`fluid-turret`): the usual window with the character's items on the left. Pump (`pump`): its own panel alone, 448 wide, like a splitter's.

**Turret rows.** The gun turret has its ammo row at 196 (as now), then a divider, then the targets. The other two have the targets first, at T = 196.

| part | place |
|---|---|
| "Target priorities" (`gui-turret` / `priority-list`), font `default-semibold`, white | from x 12, middle at T+10 |
| the slots' frame, `slot_button_deep_frame`, as wide as ten slots whatever is in it | `[12, T+28, 400, 40]` |
| slot n, from 1, `slot_button` | `[12 + 40 (n-1), T+28, 40, 40]` |
| checkbox "Ignore unlisted targets" (`gui-turret` / `priority-ignore-unlisted`) | box `[12, T+80, 14, 14]`, text from x 34, middle at T+87 |

The row block is 97 high. There is one slot per listed target plus one empty slot after them, ten at most. A listed target shows its entity's icon.

**Pump row** (T = 196): "Select filter" (`gui` / `select-filter`), the plain label font, from x 12 with its middle at T+10; one slot `slot_button` at `[12, T+27, 40, 40]` with the fluid's icon. The block is 67 high.

**Clicks on a target slot** (plain unless said):

| click | does |
|---|---|
| left, press and release on the same slot, empty hand | opens the picker for it |
| left on a listed target, dragged and released on another listed target | the two change places |
| the same, released anywhere else | nothing |
| right, or Shift+right, on a listed target | removes it; the ones after it move up |
| any press with an item in the hand | nothing |
| middle, or any other modifier | nothing |

Checkbox: a plain left press on its box or text turns it over. Pump slot: left with an empty hand opens the picker, right or Shift+right clears, anything else nothing.

**Pickers.** Title "Set the filter", as the item picker.
- *Place:* its top left is at the slot's bottom left when the picker's whole height fits between there and the quickbar's top; else as now (its bottom left at the slot's top left). Then into the window as now. The tall item picker keeps its place by this rule.
- *Height:* the item rows shown are the most any of its tabs has, at most `VISIBLE_ROWS`; each row fewer takes 40 from the window and its panel. The target picker has 3 rows in the base game (window 448 by 268).
- *One group only* (the fluids): no tabs. The 72 of the tab row go from the window and the panel, and the grid moves up by 72. The fluid picker shows at least 5 rows (window 448 by 276). The recipe chooser and the crafting panel keep their tabs and heights.
- *Targets:* a target that is listed in another slot has its cell drawn with `red_slot_button`; a click on it does nothing and the picker stays open. The slot's own target is the chosen cell. A click on any other sets the slot and closes the picker. The picker opens on the tab of the slot's target, else on the first tab.

**Which entities are targets.** Visible (not `hidden`, not `parameter`) entities that are military targets, and train cars. Compared with every tab of the game's picker. The game's flag for each entity was read from the running game:
- The prototype's own `is_military_target` when it has one.
- Without it, true for the types `ammo-turret`, `electric-turret`, `fluid-turret`, `artillery-turret`, `turret`, `unit`, `unit-spawner`, `character`, `car`, `spider-vehicle`, `combat-robot`, `construction-robot`, `logistic-robot`, `land-mine`, `simple-entity-with-force`; false for the rest. (`logistic-robot` is taken to be like `construction-robot`: the base game's only one sets the flag itself.)
- Always listed: `locomotive`, `cargo-wagon`, `fluid-wagon`, `artillery-wagon`.

*Place in the picker:* the entity's own `subgroup` and `order`. An entity with no `subgroup` takes that of the item whose `place_result` it is (the first by name); one with no `order` takes `"z-"` and that item's order. With neither: subgroup `other`, order "".

**Fluids** in the picker: not `hidden`, not `parameter`; subgroup `fluid` when missing.

## From the bridge

- `gui.tgt`: `{l: [entity names], ign: 0/1}`, for turrets. `l` may be `{}` when empty (use `list`).
- `gui.pf`: the pump's fluid name, or "".
- Commands: `{"t":"set_targets","u":unit,"l":[names]?,"ign":0/1?}` (the whole new list) and `{"t":"set_pump","u":unit,"f":name or ""}`. The open window is sent again on the next tick.

## TT1: turrets

1. **Protocol.** `pub struct TurretTargets { pub list: Vec<String>, pub ignore: bool }`, `GuiState.targets: Option<TurretTargets>`; `Command::SetTargets { unit: u64, list: Option<Vec<String>>, ignore: Option<bool> }`. Parse and write as above, reliable like `SetSplitter`. Tests: a parsed `tgt` with names, with `{}`, a message without it; the command's JSON with each field alone.
2. **Assets.** `GuiDb.targets: Vec<ItemPlace>` and `GuiDb.target_icons: HashMap<String, Vec<Layer>>` (by entity name, read as the item icons are; a target with no readable icon is left out of both). A test with a small dump for: the flag set to false, a type's default, a train car, a hidden one, the item's subgroup and `z-` order. Extend the real-dump test: groups in order `logistics`, `combat`, `enemies`, `environment`; `logistic-robot`, `radar` and `stone-wall` are out; `construction-robot`, `cargo-wagon`, `character` are in.
3. **`machine.rs`.** `Kind::of`: `electric-turret` and `fluid-turret` are `Kind::Turret` too. The turret's rows add `Settings::Turret { top: f64, now: TurretTargets, widths: Widths }` when `gui.targets` is there. With no ammo role the targets start at `TOP` with no divider.
4. **`settings.rs`.** `Part::Target(u32)` (from 1) and `Part::IgnoreUnlisted`; `parts()`; the looks; `Widths` gets `ignore_unlisted`, in the checkbox's font, and `settings_screen` in `main.rs` measures for `Kind::Turret` too; `press` gives `Action::PickOnRelease(n)` for a left press on a target slot. Pure functions: `set_target(now, unit, n, name) -> Option<Command>` (replaces or appends; None when the name is in another slot or n is past the first empty slot), `remove_target(now, unit, n)`, `swap_targets(now, unit, a, b)`; `log_line` gives `window: turret set l=[a,b] ign=1` with the fields it changes.
   `main.rs`: a pressed target slot is kept (`target_press: Option<u32>`) until the left button's release, which opens the picker (same slot), swaps (two listed ones) or does nothing. It is dropped when the window closes or changes its unit.
5. **`picker.rs`.** `pub enum Source { Items, Targets, Fluids }`; `Open` has the source, `App` keeps one `Items` per source, and `Items::update` takes the source. `View` gets the source's icons and `taken: &[String]` (the targets in other slots). `chooser::grid`, `panel` and `picker::window` take a `Shape { tab_rows: usize, rows: usize }` where `tab_rows` may be 0; the recipe chooser passes its own numbers and looks as before. Clicking a taken target does nothing.
   - *Shape.* `crafting::Grid` takes it: the grid's top is `84 + 72 (tab_rows - 1)`, its recess `40 * rows` high (hits, the wheel and `scroll_to` use `rows` too, not `VISIBLE_ROWS`), and with 0 tab rows no tab is drawn or hit, in `inventory::draw_crafting` as well. The character's panel and the recipe chooser pass their present values and don't change.
   - *Signatures.* `Items::update(&mut self, source: Source, gui: Option<&GuiDb>)`, `Open::new(source: Source, unit: u64, slot: u32, item: Option<&str>, items: &Items)`, `window(slot, size, scale, bar_height, shape: Shape) -> ([f64; 4], f64)`.
   - *Taken cells.* `inventory::draw_crafting` gets `taken: &[String]` (empty for its other callers): such a cell has `red_slot_button`'s normal look, never the hovered one or a glow. `picker::click` gets `taken` too and gives `Nothing` for them.
   - *`main.rs`.* `picker_frame`, `picker_slot`, `picker_chosen` and `picker_click` go by the open picker's source: targets use `Part::Target(n)` and `set_target`, and the picker is kept while n is at most `min(targets + 1, 10)`; the others use `Part::Filter(n)` and `set_filter`, as now.
   Tests: the window for slot `[946, 554, 40, 40]` in (1856, 1016) at scale 1 with a bar of 96, one tab row and 3 rows is `[946, 594, 448, 268]`; the item picker's existing tests keep their expected values, with their calls brought up to date. A grid with 1 tab row and 3 rows has no cell below its third row, and a taken cell's click gives `Nothing`.
6. **Hover boxes.** The target's name on its slot and in the picker's cells; the group's name on a tab. Entity names come from the same words the entity boxes use.
7. **Script and capture.** Step `{"setting": ["target", N]}` puts the mouse over slot N, and `{"setting": "ignore-unlisted"}` over the checkbox; `{"pick": NAME}` works with every source. `control.lua` `machine_state` takes the three turret types (also in its `names` table, where `electric-turret` and `fluid-turret` have no inventories: `{}`, and must not raise an error); `machine_settings` for them is `{targets = [names], ignore = bool}`. `auto.py`: these fields are judged like the others; extend `--self-test`.

## TT2: the pump

1. **Protocol.** `GuiState.pump_filter: Option<String>` from `pf`; `Command::SetPump { unit: u64, fluid: String }`. Tests as above.
2. **Assets.** `GuiDb.fluids: Vec<ItemPlace>`, with a test for a hidden and a parameter fluid. Icons: `fluid_icons`.
3. **`machine.rs`, `settings.rs`.** `Kind::Pump` for `pump`, `alone`; `Settings::Pump { top, filter: String, widths }`; its slot is `Part::Filter(1)`. `slot_count` is 1, `filters_on` true, `Settings::filter` the fluid, and `set_filter` gives `Command::SetPump` with the name ("" clears). A left press with an item in the hand gives `Nothing` (`filter_press` must not send the item). `log_line`: `window: pump set f=water`.
4. **Picker** with `Source::Fluids`. Test: with 0 tab rows and 5 rows the window is 448 by 276 and the first cell is 72 higher than with one tab row.
5. **Hover boxes:** the fluid's name on the slot and in the picker.
6. **Capture.** `machine_state` takes `pump` (`{}` in `names`); `machine_settings` is `{filter = name or ""}`.

## Acceptance

`cargo fmt --check`, clippy without warnings and all tests pass after each of TT1 and TT2 (one commit each, or two for TT1: data first, then the window). `auto.py --self-test` passes. No Factorio runs by the coder. Rules go by prototype type and fields, never by name.
