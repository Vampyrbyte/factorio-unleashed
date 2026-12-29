# Storage tank and pipe windows (phase 4, step 3f)

Two parts: TK0 in the bridge (branch `auto/tanks` from `auto/crafting`), then TK1 in the client and capture tools (branch `auto/tanks`). Build on `machine.rs`, `settings.rs`, `chest.rs` and `target-windows.md`; every rule there still holds unless this brief says otherwise. Not here: "Visualize pipeline" (the game's row between the pipeline and the fluid system is left out, and what is below moves up by 28), the info icons after two labels, the fluid's icon on the preview, the faint outlines of empty places.

All places and clicks were measured in the game (hidden game, 1856x1016, interface scale 1). x and y are from the right panel's top left; T is `TOP` (196).

## Measured

**Which entities:** types `storage-tank`, `pipe`, `pipe-to-ground`. The window is the panel alone, 448 wide, like a pump's.

| part | place |
|---|---|
| the fluid's icon (none when there is no fluid) | `[12, T, 32, 32]` |
| the fluid's name, or "No fluid" (`gui-fluidbox` / `no-fluid`), plain label font | from x 52, middle T+10 |
| the percent, `49%`, same font | right edge at 412, middle T+10 |
| bar, `progressbar`'s background, its filled part in the fluid's `base_color` | `[52, T+24, 360, 8]` |
| "Temperature:" (`gui-infinity-pipe` / `temperature` plus ":"), `default-semibold` | from x 12, middle T+54 |
| its value, plain | 8 after the label's end |
| "Storage tank contents:" (`gui-fluidbox` / `this-contents` with the entity's name for `__1__`, plus ":"), semibold | from x 12, middle T+90 |
| its value `12346 of 25000`, plain | 8 after the label |
| flush button 1 | `[384, T+76, 28, 28]` |
| divider | T+112 |
| "Pipeline contents:" (`pipeline-contents`) and its value | middle T+138 |
| flush button 2 | `[384, T+124, 28, 28]` |
| divider | T+160 |
| "Fluid system contents:" (`fluid-system-contents`) | middle T+186 |
| flush button 3 | `[384, T+172, 28, 28]` |
| the system's fluids, one `inventory_slot` each, ten a row | slot n from 1: `[12 + 40 ((n-1) mod 10), T+208 + 40 ((n-1) div 10), 40, 40]` |
| bottom of the content | T+248, plus 40 for each row after the first |

**Texts.** The game cuts its fixed-point amounts down a little, so a value that isn't a sum of powers of two reads just below itself: 12000 of 25000 is 47 %, 33.3 is "33.2" on a slot, 25000 of 25000 is 100 %, 50 of 100 is 50 %. With `cut(x) = floor(x * 65536) / 65536`:
- *Percent:* `floor(cut(amount / capacity) * 100)`; 0 with no capacity. The bar is filled by `amount / capacity`.
- *Contents:* `A of C`. The text is `description` / `of` (`__1__ of __2__`). A is `cut(amount)` rounded: two decimals below 10 ("0.49", "0.00"), one below 100 ("50.0", "87.7", "69.1"), none from 100 ("100", "123", "12346"). C is a whole number.
- *Slot amounts:* `cut(amount)` cut off: below 100 one decimal with ".0" dropped ("33.2", "0.5", "50", "77"), from 100 `ui::short_count` of the whole part.
- *Temperature:* in tenths of a degree with ".0" dropped: "15 °C", "165.4 °C"; "N/A" with no fluid (`gui` / `not-available`).

**An empty pipeline with a filter** (a pipe on a boiler's water side) shows the filter's fluid, its icon and name, 0 % and N/A.

**Buttons.** Style `tool_button_flush_fluid` (its parent chain gives the red looks), the `trash` utility sprite, 18 by 18 in the middle. Disabled look, and `trash_white` at 0.21 in place of the icon, when: button 1, the entity holds no fluid; 2, the pipeline holds none; 3, the system holds none.

**Clicks.** A left press and release on the same enabled button, or on the same system slot, whatever modifiers are held and whatever is in the hand. Right and middle do nothing. Pressing and letting go elsewhere does nothing.

| part | does |
|---|---|
| button 1 | empties the entity's own share; the rest of the pipeline spreads out again |
| button 2 | empties the pipeline |
| button 3 | empties the fluid system |
| system slot | empties that fluid from the fluid system |

**Boxes** (`gui-fluidbox`): button 1 `flush-this` (the fluid's name, the entity's name), 2 `flush-pipeline` (the fluid's name), 3 `flush-all-system`; a disabled button has none. A system slot has the box with the fluid's name, as a fluid's name has elsewhere.

**The fluid system** is the pipeline, every pump's or valve's own box that joins it, the pipelines on their other side, and so on, and also every machine's fluid box connected to one of them (a chemical plant's input held 40 water: the empty pipe beside it lists "Water 40", and button 3 empties the plant's box). It does not go through a machine from one box to another: a boiler's steam isn't in its water's system. Fluids are listed by amount, the most first (seen with two; ties by name).

## TK0: the bridge

`mod/scripts/fluid_system.lua` (new), required by `entity_ui.lua`.

1. `M.walk(e)`: the system of `e`'s fluid box 1 as a list of `{e = entity, i = box index}`, one entry for each pipeline and one for each box outside a pipeline; nil without fluid boxes or past the limit. Breadth first:
   - A box with `has_fluid_segment(i)` stands for its whole pipeline, known by `get_fluid_segment_id(i)`. What joins it: the entities whose prototype has a fluid box, of a type other than `pipe`, `pipe-to-ground`, `storage-tank` and `infinity-pipe` found in `get_fluid_segment_extent_bounding_box(i)` widened by 1 on each side, on `e.surface`; for each of their boxes without a segment, the box joins when one of its `get_fluid_box_neighbours` (each `{entity, index}`) has this segment's id. No pipe is walked one by one.
   - A box without a segment is known by its unit number and index. What joins it: each of its `get_fluid_box_neighbours`, a pipeline when it has a segment, else a box.
   - *Limit:* 300 entities looked at in all (found in areas, counted each time). Past it the walk stops and gives nil.
2. `M.contents(e)`: `[[fluid, amount in thousandths], ...]`, the amounts of equal fluids added up, the most first, ties by name; nil when the walk gives nil.
3. `M.clear(e, fluid)`: walks again and empties each pipeline (`clear_fluid_segment_fluid`) and box (`clear_fluid`) that holds `fluid`, or every one when `fluid` is nil.
4. `entity_ui.fill`: for the `PIPELINE` types a new field beside `pl` (which stays as it is):
   `tk = {f, a, c, t, pa, pc, s?}`. `f` the entity's fluid, else the pipeline's fluid, else the filter of the pipeline (`get_fluid_segment_filter(1)`), else ""; `a` and `c` the entity's own amount and capacity, `pa` and `pc` the pipeline's, amounts in thousandths (rounded), capacities whole; `t` the temperature in tenths of the fluid that gave `f` (absent when `f` is a filter's or ""); `s` = `contents`, absent when nil. An entity whose box has no segment uses its own amounts for the pipeline's.
   `s` is worked out at most once a second: kept on the screen (`sc.sys`, `sc.sys_at`) and used again while younger than 60 ticks; the cache is valid by `sys_at` alone, so a nil is kept too, and `entity_ui.flush` sets `storage.f3d.screen.sys_at = nil`. `fill` has no `sc` now: pass it as a last argument.
5. `entity_ui.flush`: `pipe = 2` empties the fluid system, only of fluid `f` when `f` is a string. 0 and 1 stay as they are.
6. `docs/PROTOCOL.md`: `tk`, and `flush` with `pipe: 2` and `f`.
7. Tests in `tests/world/03_research_circuits_map.py` beside the present tank test, extending `tests/fake_factorio.lua` (a `pump` prototype; for pumps and boilers a per-box `get_fluid`, `has_fluid_segment` (false), `get_fluid_box_neighbours` (a list of `{entity, index}` the test sets) and `clear_fluid(i)`; `get_fluid_segment_filter`, set by the test): a tank with 12345.678 water gives `tk` with `a` 12345678; an empty one with a filter gives the filter's name and no `t`; a tank, a pump holding another fluid and a second pipeline give both fluids in `s`, the most first; `pipe: 2` with `f` empties only that fluid and without `f` all; 301 pumps inside the segment's box (set by the test) give no `s`; a boiler's other box isn't in it.

## TK1: the client

1. **Protocol.** `pub struct TankState { pub fluid: String, pub amount: u64, pub capacity: u64, pub temperature: Option<i32>, pub pipeline: u64, pub pipeline_capacity: u64, pub system: Option<Vec<(String, u64)>> }` (amounts in thousandths), `GuiState.tank: Option<TankState>` from `tk` (`s` may be `{}`: use `list`). `pub enum Flush { This, Pipeline, System(Option<String>) }`, `Command::Flush { unit: u64, what: Flush }` as `{"t":"flush","u":unit,"pipe":0|1|2,"f":name?}`, reliable like `SetPump`. Tests: `tk` in full, with `s` as `{}`, without `s`; a message without `tk`; the four commands' JSON.
2. **Assets.** `GuiDb.fluid_colours: HashMap<String, [f32; 3]>` from each fluid's `base_color` (`{r,g,b}` or three numbers, 0 to 1 or 0 to 255 as the game's colours are read elsewhere); the `tool_button_flush_fluid` button; the `trash` utility sprite. A test with a small dump.
3. **`machine.rs`.** `Kind::Tank` for the three types, `alone`. `Settings::Tank { top: f64, now: TankState }`: no widths, so `settings_screen` stays as it is; `draw_settings` gets the entity's `name: &str` (`view.name`) for its label, and the painter measures with `self.ui.text_width` while drawing; the two dividers go in `m.dividers`, and the bottom is as above. Without `tk` the window has no rows.
4. **`settings.rs`.** `Part::Flush(u32)` (1 to 3) and `Part::SystemFluid(u32)` (from 1), in `parts()` at the places above. Without `system` the third label, its button, its divider and the slots are left out, and the bottom is T+152. Pure functions for the four texts, each tested with every example above. `press`: a left press on an enabled part gives `Action::FlushOnRelease(part)`; `main.rs` keeps the part until the release and sends `flush_command(settings, unit, part) -> Option<Command>` when the mouse is still on it, by the state shown then. For a slot, the fluid is the one pressed: if the slot has another fluid by the release, nothing is sent. `setting_click` returns early for Alt or several modifiers: these two parts are handled before that. Dropped when the window closes or changes its unit. `log_line`: `window: tank flush pipe=2 f=water`.
5. **Drawing.** As the table. The bar is `progressbar`'s, its filled part drawn with `look_tinted(&style.bar, fill, s, [r, g, b, 1.0])`, the fluid's colour in place of `style.colour`, its width from `chest::bar_fill`; a hovered enabled button has its hovered look and glow, a pressed one its clicked look where the other buttons have it.
6. **Boxes.** As above, through `tooltip.rs`. A parameter `__1__`/`__2__` is replaced by the plain name.
7. **Script and capture.** Steps `{"setting": ["flush", N]}` and `{"setting": ["system", N]}` put the mouse over the part. `control.lua` `machine_state` takes the three types (`{}` in `names`); `machine_settings` is `{fluid = name or "", amount = whole units, pipeline = whole units}` (rounded). `auto.py --self-test` covers it. A `place` entry of a case may have `"fluid": [NAME, AMOUNT]`: after all entries are placed, `set_fluid(1, …)` on that entity (its share of the pipeline).

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/crafting` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass. One commit for TK0; TK1 in one or two (data, then the window). No Factorio runs by the coder. Rules go by prototype type and fields, never by name.
