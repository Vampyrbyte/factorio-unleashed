# Inserters and splitters: their windows, and the item picker (phase 4, step 3, fourth part)

Goal: a left click on an inserter or a splitter opens a window like the game's; its filters, priorities and hand size are set with the mouse.
By prototype type: `inserter`; `splitter` and `lane-splitter`.
Not here (later): spoil priority, circuit and search buttons, the picker's search, typing in the number box, target priorities, a priority arrow or filter icon in the preview, clicks on the inserter's hand slot.
Client and capture tools only. The bridge sends all of this already, and answers a setting with a `gui` on the next tick.
Builds on `machine-windows.md` and `reactor-turret-car-windows.md` (rows, cells, `Layout`'s `alone`). Two tasks, one after the other on one branch: S1 (windows and settings) in three commits (S1a: steps 1 and 2; S1b: steps 3 to 9; S1c: steps 10 and 11, each with its tests), then S2 (picker) in one.

## Measured in the game (1856x1016, interface scale 1)

x and y are from the right panel's top left, as in `machine.rs`. A divider is 4 high with 8 either side.

**Inserter** (two panels). `T` is a row's top.

| row | height | content |
|---|---|---|
| hand (T 196) | 40 | one cell at x 12: what the hand holds with its count, else the utility sprite `empty_inserter_hand_slot`, as faint as an empty module cell's |
| fuel (burner only) | 40 | as a furnace's fuel row |
| filters | 44 | checkbox `[12, T+3, 14, 14]`, "Use filters" from x 34, middle T+10. Under it, middle T+34: the word "Whitelist" from x 12, the switch `[12 + w + 4, T+26, 32, 16]`, "Blacklist" from 4 after the switch. The slots: 40 by 40 each at T+2, the last ending at x 412 |
| hand size | 28 | checkbox `[12, T+7, 14, 14]`, "Override hand size" from x 34, middle T+14; the slider's bar `[164, T+12, 160, 12]`; the number box `[332, T, 80, 28]` with its number centred |

A divider stands between each two rows. `w` is the left word's width in the switch's active (bold) font, rounded up, whichever word is bold now.

**Splitter** (one panel, `alone`).

| row | height | content |
|---|---|---|
| input (T 196) | 20 | checkbox `[12, T+3, 14, 14]`, "Input priority" from x 34, "Left", switch, "Right", all with their middle at T+10 |
| output (T 236) | 40 | the same with the middle at T+20 and "Output priority"; the filter slot `[372, T, 40, 40]`; the word "Filter" ending at x 364 |

"Left" starts at 34 + (the wider of the two checkbox texts, rounded up) + 16; the switch 4 after it (by `w` as above); "Right" 4 after the switch. The switch is 16 high, on the middle.

**Looks**
- Checkbox: style `checkbox`: `default_graphical_set`; hovered `hovered_graphical_set`; on `selected_graphical_set`, on and hovered `selected_hovered_graphical_set`, with `checkmark` over it when on. The text is white in the style's font.
- Switch: style `switch`: `default_background`, over it the knob 14 by 14, 1 below the switch's top, at x 2 (left), 9 (middle), 16 (right). Hovered: `hover_background` and the knob's hovered set. The chosen side's word is in `active_label`'s font and colour, the other in `inactive_label`'s; with the knob in the middle both are inactive. While "Use filters" is off, both words keep their fonts and are white at half opacity.
- Filter slots: `slot_button`'s looks over the frame style `slot_button_deep_frame`'s look (its rectangle is that of all the slots); normal, hovered, and `selected` while the picker is open for it. While filters are off: `slot_button`'s own `disabled` look (it comes from its parent `button`), no hover, and a set filter's icon at half opacity.
  The splitter's filter slot is the same without the frame, never off.
- Slider: style `notched_slider`. With the size `v` (1 to `max`) the knob's middle is `c = 170 + 148 * (v - 1) / (max - 1)` (170 when `max` is 1). A notch for each whole size, 2 by 8, its middle at that size's `c`, at T+4. The bar: `full_bar` from 164 to `c`, `empty_bar` from `c` to 324 (its caps 4 wide at either end, the middle between them; nothing when it is under 8 wide). The knob `[c - 6, T+7, 12, 17]` last. While the override is off: `v` is `max` and the `_disabled` bars and knob are used.
- Number box: field style `slider_value_textfield`: `default` look with black text; while off its disabled look, and the text in grey 0.5 at half opacity.

**Clicks.** Plain means without Shift, Ctrl or Alt. What isn't listed does nothing.

| click (plain left unless said) | sends |
|---|---|
| "Use filters", box or text | `use` the other way round; nothing else |
| the inserter's switch, filters on | the other mode |
| the word Whitelist or Blacklist, filters on | that mode |
| filter slot (filters on), an item in the hand | that item in this slot; the hand keeps its stack |
| filter slot (filters on), empty hand | opens the picker (S2) |
| right on a filter slot (filters on), plain or with Shift | clears it |
| "Override hand size", box or text | on: size `max`; off: 0 |
| press or drag on the slider, override on | the nearest whole size, at once, again when it changes while the button is held |
| "Input priority" / "Output priority", box or text | off: `left`; on: `none` |
| a splitter's switch, by the pointer's x in it: under 11, 11 to 21, over | `left`, `none`, `right`, also when the priority is none |
| the word Left or Right, priority not none | that side |
| splitter's filter slot | as the inserter's |

Two couplings of the splitter, always sent in one command: a filter set while the output priority is `none` also sends `o: "left"`; the output priority set to `none` also sends `f: ""`. (Clearing the filter leaves the priority.)

**The picker.** A window of the recipe chooser's size and parts (448 by 548, one tab row), titled "Set the filter".
- Its bottom left corner is at the clicked slot's top left, then it is moved into the window (never above or left of 0, past the right edge, or over the quickbar at the bottom; it shrinks when it doesn't fit).
- Tabs: the item groups that have items to show. The grid: items in the game's order, a new row for each subgroup, ten to a row.
- Opened on a set slot, that item's cell has the hovered look (`selected`).
- A plain left click on an item sets it and closes the picker. Escape closes only the picker. A click outside it closes only the picker and does nothing else.

## Sent by the bridge

- `gui.ins`: `{n, f: [item or "", ...], use: 0/1, m: "whitelist"/"blacklist", st (override, 0 none), max, h: [item, count] (absent when empty), sp}`. `use` and `m` only when `n > 0`. An empty `f` may be `{}`.
- `gui.spl`: `{i, o: "left"/"none"/"right", f: item or ""}`.
- A burner inserter also has the role `fuel` in `slots` and `bn`.
- `set_inserter {u, f?, m?, use?, st?}` (`f` is the whole list), `set_splitter {u, i?, o?, f?}`. Only the fields given are changed.

---

## S1: The windows and their settings

**Files:** `client/crates/protocol/src/{lib,messages}.rs`, `client/crates/assets/src/gui.rs`, new `client/crates/app/src/settings.rs`, `client/crates/app/src/{machine,chest,main,tooltip,input_script}.rs`, `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`.

**Interfaces**
```rust
// protocol messages.rs (re-exported as GuiState is)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side { Left, None, Right }            // Side::name(self) -> &'static str: "left" "none" "right"
#[derive(Debug, Clone, PartialEq)]
pub struct InserterSettings {
    pub hand: Option<(String, u32)>,
    pub filters: Vec<String>,                  // n long, "" for none
    pub use_filters: bool,
    pub blacklist: bool,
    pub size: u32,                             // st
    pub max: u32,                              // at least 1
}
#[derive(Debug, Clone, PartialEq)]
pub struct SplitterSettings { pub input: Side, pub output: Side, pub filter: String }
// GuiState: + pub inserter: Option<InserterSettings>, pub splitter: Option<SplitterSettings>

// protocol lib.rs, enum Command
SetInserter { unit: u64, filters: Option<Vec<String>>, blacklist: Option<bool>, use_filters: Option<bool>, size: Option<u32> },
SetSplitter { unit: u64, input: Option<Side>, output: Option<Side>, filter: Option<String> },

// assets gui.rs
pub struct CheckStyle { pub font: String, pub normal: Look, pub hovered: Look, pub selected: Look, pub selected_hovered: Look, pub mark: Look }
pub struct SwitchStyle {
    pub background: Look, pub hover_background: Look, pub knob: Look, pub knob_hovered: Look,
    pub active_font: String, pub active_colour: [f32; 4], pub inactive_font: String, pub inactive_colour: [f32; 4],
}
pub struct SliderStyle {
    pub full: Look, pub full_disabled: Look,
    /// The empty bar's left cap, middle and right cap (the middle has the bar's shadow).
    pub empty: [Look; 3], pub empty_disabled: [Look; 3], pub notch: Look,
    pub knob: Look, pub knob_hovered: Look, pub knob_disabled: Look,
}
// FieldStyle: + pub disabled: Look (`disabled_background`)
// GuiDb: + pub checkbox: Option<CheckStyle>, pub switch: Option<SwitchStyle>, pub slider: Option<SliderStyle>
//   from the styles `checkbox`, `switch`, `notched_slider` (merged with their parents); all derive what BarStyle derives

// app settings.rs (pure but for `Widths::measure`)
/// The widths of the words the places depend on, in interface pixels, rounded up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widths { pub use_filters: f64, pub hand_size: f64, pub whitelist: f64, pub blacklist: f64,
                    pub input: f64, pub output: f64, pub left: f64, pub right: f64, pub filter: f64 }
impl Widths { pub fn measure(ui: &mut Ui, gui: &GuiDb, words: &Words) -> Self }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which { Input, Output }
/// What the mouse is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    UseFilters, Mode, ModeWord { blacklist: bool }, HandSize, Slider,
    Priority(Which), Switch(Which, Side), SideWord(Which, Side),
    /// A filter slot, from 1 (a splitter's is 1).
    Filter(u32),
}
/// The settings' rows of a window: their tops, and what they show.
#[derive(Clone, Debug, PartialEq)]
pub enum Settings {
    Inserter { hand: f64, filters: Option<f64>, size: f64, now: InserterSettings, widths: Widths },
    Splitter { input: f64, output: f64, now: SplitterSettings, widths: Widths },
}
impl Settings {
    /// Every part with its rectangle, in the right panel's coordinates.
    pub fn parts(&self) -> Vec<(Part, [f64; 4])>;
    pub fn part(&self, part: Part) -> Option<[f64; 4]>;
    pub fn hit(&self, point: [f64; 2]) -> Option<Part>;
    /// The item of filter slot `n`, if it has one.
    pub fn filter(&self, n: u32) -> Option<&str>;
    /// The size the slider has at `x` (whether or not the pointer is on it), 1 to `max`; None for a splitter or with the override off.
    pub fn size_at(&self, x: f64) -> Option<u32>;
}
#[derive(Clone, Debug, PartialEq)]
pub enum Action { Nothing, Send(Command), Pick(u32), Slide }
pub fn press(settings: &Settings, unit: u64, part: Part, button: Button, with: Modifiers, held: Option<&str>) -> Action;
/// The command that puts `item` ("" clears) in filter slot `n` (S2 uses it too); None when nothing changes hands (filters off, no such slot).
pub fn set_filter(settings: &Settings, unit: u64, n: u32, item: &str) -> Option<Command>;

// app machine.rs
// Kind: + Inserter, Splitter;  Machine: + pub settings: Option<Settings>
pub fn new(gui, kind, elapsed, research, research_packs, heat, widths: &Widths) -> Self   // one new last parameter; #[allow(clippy::too_many_arguments)] if clippy asks

// app chest.rs
// Hit: + Setting(Part);  Geometry: + pub settings: Vec<(Part, [f64; 4])> (window pixels)
// Geometry: pub fn panel_point(&self, point: (f64, f64)) -> [f64; 2]   (window pixels to the right panel's coordinates)
```

**Steps**
1. **Protocol.** Decode `ins` and `spl` as above. `filters` is cut or filled with "" to `n`; `max` missing or 0 is 1; an unknown side is `None`. `command_json`: `set_inserter` and `set_splitter` with only the fields that are `Some` (booleans as `use` 0/1 and `m` `whitelist`/`blacklist`). Add both to the match near `Command::SetRecipe` that sends them.
2. **Styles.** With the existing `merged` and `look`. `checkmark` is a `{position, size}`, which `look` reads as a base. The slider's knob is `button`'s sets, the switch's too; a missing style gives `None`.
   The empty bars' `base` is `{left, center, right}`, each `{position, size}`, which `look` would read as its centre alone: read each of the three with `look` as a base of its own, and give the middle one the bar's `shadow`.
3. **`settings.rs`.** `Widths::measure` uses `ui.text_width(font, font.size, text)` with the checkbox's font for the checkbox texts, `active_font` for the four switch words, `default` for "Filter"; 0 without a style or font. Words: `gui-inserter` `use-filters`, `override-stack-size`, `whitelist`, `blacklist`; `gui-splitter` `input-priority`, `output-priority`, `left`, `right`; `gui-inserter` `filter`.
   Rectangles of `parts()`: a checkbox's is `[12, middle - 10, 22 + text width, 20]`; a word's is its width by 20 on its middle; the inserter's switch is one part (`Mode`), a splitter's is three (`Switch`, 11, 10 and 11 wide); the slider's is `[164, T+4, 160, 20]`.
   `size_at`: `round((x - 170) / 148 * (max - 1)) + 1`, kept within 1 to `max`.
   `press` is the table above, `Slide` for the slider (the caller sends), `Pick(n)` for an empty hand on a filter slot.
4. **`machine.rs`.** `Kind::of`: `inserter`, `splitter`, `lane-splitter`. Inserter rows with the existing `Rows::end` and `Rows::next(_, true)`: hand, `fuel_row` when it has the role, filters when there is at least one filter slot, size. Splitter: input at `TOP`, output after a divider, `alone = true`. Without `ins`/`spl` in the message `settings` is `None` and there are no rows (a splitter is still `alone`).
   `accepts` needs no change.
5. **`main.rs`.** `App` keeps `setting_widths: settings::Widths`, measured in the frame before `machine_rows` while the open screen has `inserter` or `splitter`; `machine_rows` takes it (all its callers).
6. **`chest.rs`.** `Geometry::new` fills `settings`; `Geometry::hit` gives `Hit::Setting(part)` where the layout's hit is `Window` and a part's rectangle has the point. Draw the rows in `draw_machine` through a new `draw_settings` in `settings.rs`, which takes the layout, the hovered part and the slot the picker is open for (`None` in S1, a field `picking: Option<u32>` of `View` and `Key`). `right_at`, `right_point`, `ui.look`, `ui.slot_look`, `inventory::label`, `inventory::centred`, `ui.item_in_slot` as the other rows use them. The hovered glow is drawn last.
   A filter's icon: `ui.icon` with `gui.icons[name]` at the slot's top left plus `ui::SLOT_INSET` (times the scale), opacity 1, or 0.5 while the filters are off; no count.
   The hand cell: `inventory::character_look(gui, false, false, false)`, never hovered and no part; with an item `ui.item_in_slot` with its count, else `gui.sprites["empty_inserter_hand_slot"]` through `inventory::fit` and `centred` at `chest.rs`'s `EMPTY_ALPHA` (make it `pub(crate)`).
7. **Input.** In `chest_input`: `Hit::Setting(part)` calls `press` with the held item (`game.hand.item`) and acts. `Slide`: `App` gets `sliding: Option<u32>` (the size sent last). The press sends the size at the pointer; while `sliding` is some, each frame sends the size at the pointer when it differs from the last sent. It ends when the left button is let go, the window loses the focus, or no window with a slider that is on is open. With modifiers other than the listed ones nothing is sent. `Pick(n)` does nothing yet in S1.
   Each command logs one line: `window: inserter set`, `window: splitter set`, with the changed fields.
8. **Tooltip.** Over a filter slot with an item (hand empty): that item's box, as a chest slot's. Nothing for the other parts.
9. **Preview.** `entity_picture` stays as it is.
10. **Script steps** (`input_script.rs`): `{"setting": NAME}` puts the mouse on the middle of a part: `use_filters`, `filter_mode`, `whitelist`, `blacklist`, `hand_size`, `input_priority`, `output_priority`, `input_left`, `input_middle`, `input_right`, `output_left`, `output_middle`, `output_right`; `{"setting": ["filter", N]}` a filter slot; `{"setting": ["size", N]}` the slider's place for size N (its knob's middle, at the bar's middle). An unknown name or a number below 1 is refused when the script is read; a part the window hasn't got logs an error like `script_machine`'s. `Step::Setting(SettingSpot)` with `enum SettingSpot { Part(Part), Size(u32) }`; its text is `setting use_filters`, `setting filter 2`, `setting size 3`. Mention it in the module's comment.
11. **Checks' state.** `machine_state` in `control.lua` also finds `inserter` and `splitter` (both with an empty table of names) and returns a third value, sent as `machine_settings`: for an inserter `{filters = {["1"] = NAME, ...} (set ones only), use = bool, mode = STRING, size = NUMBER}`, for a splitter `{input = STRING, output = STRING, filter = NAME or ""}`, else nil. `get_filter` and `splitter_filter` may give a string or a table whose `name` is a string or a prototype: take the name. `auto.py`: `expect.machine_settings` is a table; each field named in it must equal the reply's (an empty `{}` or `[]` count as equal); `state_request` asks for the machine when it is there; add a self-test beside `gear_in`'s, and describe the field where `machine_slots` is described.

**Tests** (unit tests beside the code)
- Decoding: an inserter with `n` 5, one filter, `use` 1, `m` blacklist, `st` 2, `max` 3, `h` `["iron-plate", 2]`; one with `f` `{}` gives five ""; no `h` gives `None`; a splitter; a chest has neither.
- Both commands' JSON, with one field and with all.
- Styles from a small dump with a parent; a dump without them gives `None`.
- Inserter without fuel, widths whitelist 57, use_filters 60: dividers `[244, 308]`, filters at 256, size at 320, bottom 348; parts: `UseFilters` `[12, 256, 82, 20]`, `Mode` `[73, 282, 32, 16]`, `Filter(1)` `[212, 258, 40, 40]`, `Filter(5)` `[372, 258, 40, 40]`, `Slider` `[164, 324, 160, 20]`.
- Burner inserter: dividers `[244, 304, 368]`, filters at 316, size at 380, bottom 408.
- Splitter with input 74, output 85, left 24: dividers `[224]`, `Switch(Input, Left)` `[163, 198, 11, 16]`, `Switch(Output, Right)` `[184, 248, 11, 16]`, `Filter(1)` `[372, 236, 40, 40]`, bottom 276, `alone`.
- `size_at` with `max` 3: 100 gives 1, 244 gives 2, 300 gives 3, 400 gives 3; `max` 1 gives 1; override off gives `None`.
- `press`: every row of the click table, both couplings, and that nothing is sent while filters are off, for a word while its priority is none, and with Ctrl.
- `Geometry::hit` over a checkbox gives `Hit::Setting(Part::UseFilters)`; `panel_point` undoes `right_at`.
- The script steps, good and bad.

## S2: The item picker

**Files:** `client/crates/assets/src/gui.rs`, new `client/crates/app/src/picker.rs`, `client/crates/app/src/{chooser,inventory,chest,main,input_script}.rs`.

**Interfaces**
```rust
// assets gui.rs
/// An item's place in the item lists.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemPlace { pub name: String, pub group: String, pub group_order: String, pub subgroup: String, pub subgroup_order: String, pub order: String }
// GuiDb: + pub items: Vec<ItemPlace>   (the items a player can choose, in no set order)

// app picker.rs
/// The items as pages, made once from the interface's data.
#[derive(Default)] pub struct Items { .. }
impl Items { pub fn update(&mut self, gui: Option<&GuiDb>); pub fn list(&self) -> &[Recipe]; pub fn pages(&self) -> &[Page]; }
/// An open picker: the screen's unit, the slot it was opened for (from 1), and its panel (open tab, scroll).
pub struct Open { pub unit: u64, pub slot: u32, pub panel: Panel }
impl Open { pub fn new(unit: u64, slot: u32, item: Option<&str>, items: &Items) -> Self; }
/// The picker's window, over `slot` (window pixels), inside a window of `size` pixels.
pub fn window(slot: [f64; 4], size: (u32, u32), scale: f64, tab_rows: usize) -> [f64; 4];
pub struct View<'a> {
    pub size: (u32, u32), pub scale: f64,
    /// The slot it was opened for, in window pixels.
    pub slot: [f64; 4],
    pub items: &'a Items, pub panel: &'a Panel,
    /// The slot's item, if it has one.
    pub chosen: Option<&'a str>,
    pub cursor: Option<(f64, f64)>, pub title: &'a str,
}
#[derive(Default)] pub struct Window { .. }     // update(ui, renderer, gui, view: Option<&View>) -> bool, quads(), as chooser::Window
```

**Steps**
1. **`GuiDb::items`.** Every prototype with a `stack_size` (the loop that fills `icons`), except those with `hidden` true, `parameter` true, or `only-in-cursor` among their `flags`. The subgroup is `subgroup` (`other` when missing), its group and orders from `item-subgroup` and `item-group` (missing orders are ""); an item whose subgroup or group doesn't exist is left out.
2. **`Items`.** Turns the places into `Recipe`s without parts (energy 0), sorts them with `sort_recipes`, and makes the pages with `crafting::pages`. Made again only when the number of items changes.
3. **`chooser.rs`.** Reuse `panel`, `close`, `grid`, `hit` (already public; they take the window's rectangle). Its private `rows` may become public. Nothing in the chooser's behaviour changes.
4. **`draw_crafting`** gets two more parameters: the icons to use (`&HashMap<String, Vec<Layer>>`; the present callers pass `&gui.recipe_icons`, the picker `&gui.icons`) and `chosen: Option<&str>` (that cell is drawn with the hovered look; the present callers pass `None`).
5. **`window`.** `x = slot.x`, `y = slot.y - h`; then `x` at most `size.0 - w`, both at least 0. The size is the chooser's with its tab rows.
6. **`Open::new`.** With an item: its group's tab, scrolled just far enough that its row is in view; without: the first tab, at the top.
7. **`main.rs`.** `App.picker: Option<picker::Open>`. `Action::Pick(n)` opens it. It is dropped when the open unit is another one or none, or its slot can't be set any more (`set_filter` gives `None`), or the window closes. `chest::View::picking` is its slot. The title is `words.ui("gui", "set-filter")`. `items.update(game.gui_db())` runs each frame before it can be opened.
   While it is open `chest::View::cursor` is `None`, so nothing under or beside it lights up.
   Input while it is open, before everything else of the chest window, for a press: Escape or the open-character control closes the picker only. The wheel over it scrolls, elsewhere it does nothing; both are taken. A mouse press outside it closes it and is taken, also over the quickbar. Inside: its close button (plain left) closes it; a tab (plain left) opens; an item (plain left) sends `set_filter` and closes it. Releases go through `chest_held` as the chooser's do.
   Its quads come right after the chooser's.
8. **Tooltip.** While it is open only its cells (`Subject::Item`) and tabs (`Subject::Group`) have boxes, placed as the chooser's.
9. **Script step** `{"pick": ITEM}`: the mouse on that item's cell in the open picker; its tab is opened and its row scrolled into view first (as `script_chooser_recipe` does for recipes). Without a picker, or without such an item, an error is logged.

**Tests**
- `items` from a small dump: hidden, parameter and only-in-cursor items are out; one without `subgroup` in a dump with the subgroup `other` is in `other`.
- In the test that reads the real dump (`the_real_dump`, ignored by default): `items` holds `iron-chest` in group `logistics`, and neither `red-wire` nor `parameter-0`.
- `Items`: two subgroups give two rows, in the subgroups' order; eleven items of one subgroup give rows of ten and one.
- `window`: slot `[1088, 566, 40, 40]` in (1856, 1016) at scale 1 gives `[1088, 18, 448, 548]`; slot `[1146, 528, 40, 40]` gives y 0; slot x 1700 gives x 1408.
- `Open::new` with an item on the third tab opens that tab; with one on row 14 of 20 (counted from 0) the scroll is 5, so that its row is the last of the ten in view.
- `draw_crafting`'s callers still pass their tests.

---

**Acceptance (both):** in `client/`, `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`; `python3 -B tools/capture/auto.py --self-test`. No other window's behaviour changes. Commit S1 and S2 separately. No Factorio runs.
The writer of this brief adds the automatic cases and compares pictures afterwards.

---

## S3: After the first pictures and the first review

One commit for the previews (3 and 4), one for the rest.

1. **Off filter slots** take `slot_button`'s `disabled` look, not the yellow button's (they came out orange).
2. **The filter slots' frame** is drawn over exactly the slots' rectangle (`[412 - 40 n, T+2, 40 n, 40]`); it was some 4 px too high and too low.
3. **An inserter's preview has its arm**, as the world draws a north-facing inserter whose empty hand rests at its pickup place: lower arm, upper arm, open hand and their shadows, in the world's order with the platform. Take the places from what the world's arms use (`arm_points` and its pieces in `graphics.rs`), not from new numbers. A north-facing arm stands straight, so its layers need no turning.
4. **A splitter's preview has its belts**, as the world draws a lone splitter facing north (both halves' belts with their start and end caps, first frame, under the splitter's picture). A lane splitter may stay as it is if its belts need more.
   Both previews are made in `Graphics::entity_picture`, by the prototype's type and fields. Not here: the filter's icon and the priority arrow on the previews.
5. **Modifiers in the picker**: with Alt, or Shift and Ctrl together (`window_modifiers()` is `None`), a press inside it is taken and does nothing. The same in `chooser_input`.
6. **The slider's last place**: letting go of the button first sends the size at the pointer when it differs from the last sent.
7. **The chosen cell** in the picker keeps the hovered look but gives no glow while another cell is hovered.
8. **The picker fits its window**: its scale is the least of the window's scale, `width / 448` and `(height - bar height) / its height`; its bottom never goes below the quickbar's top. `picker::window` takes the bar's height and returns the rectangle and the scale; drawing, hits and tooltips use that scale. Tests: (800, 600) with a bar of 96 at scale 1 gives scale 504/548 and y 0; the tests at (1856, 1016) stay.
9. **`machine_state`** in `control.lua` also takes `lane-splitter`, as a splitter.
10. **Tidying**: remove `Settings::hit` and `part` if only tests use them (test through `parts()`); one helper for the slider's command; one function from `MouseButton` to `quickbar::Button`, used by all the places that match it; the two comments that still say the picker is S2's.
