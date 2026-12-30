# Reactors, heat exchangers, ammo turrets, cars and tanks: their windows (phase 4, step 3, third part)

Goal: a left click on a nuclear reactor, a heat exchanger, an ammo turret, a car or a tank opens a window like the game's, and its fuel, ammo and trunk are worked by hand.
By prototype type: `reactor`, `boiler` (one heated by heat instead of fuel), `ammo-turret`, `car`.
Not here (later briefs): inserters, splitters, electric and fluid turrets, target priorities, spidertrons, trains, a tank's equipment grid and logistics panel, storage tanks, pumps, the lines below the last row, circuit and search buttons.
Client and capture tools only: the bridge sends all of this already (`docs/PROTOCOL.md` of the bridge, "Machine screens").
Builds on `machine-windows.md` (rows, cells, bars, joined slot list). Two tasks, one after the other, on one branch, one commit each (V1, then V2).

## Measured in the game (1856x1016, interface scale 1)

y is from the right panel's top, x from its left. Rows start at 196; the content runs from x 12 to 412. A divider is 4 high with 8 either side, as in the other machines' windows.

| window | rows |
|---|---|
| reactor | fuel row (196 to 236: fuel cell left, burnt cell right, burning bar between, as a furnace's); then, 8 below and with no divider, the temperature bar (244 to 268) |
| heat exchanger | the temperature bar (196 to 220) alone, in a window with **one panel** (below) |
| ammo turret | the ammo cells from x 12 (196 to 236) |
| car, tank | fuel row (196 to 236), divider (top 244), gun row (256 to 288) with the ammo cells right under it (288 to 328), divider (top 336), the word "Trunk" (its middle at 358, left at x 12), the trunk's cells from (12, 376), ten to a row |

- **Temperature bar:** x 12 to 412, 24 high, style `heat_progressbar`. Its text is `Temperature: 129.73 °C` (always two decimals), white, in the `default` font, ending 8 short of the bar's right, its middle on the bar's.
  Its fill runs from the prototype's `default_temperature` (15 when it has none) to its `max_temperature`: at 129.73 of 1000 it was 46 to 47 of 400 wide, and at 15.00 there was none.
- **Gun row:** each gun's icon, 32 wide, over its ammo cell (4 in from the cell's left, its top at 256), with no slot behind it.
- **Empty ammo cell:** the utility sprite `empty_ammo_slot`, as faint as an empty module cell's picture. Empty burnt and trunk cells are plain.
- **The one-panel window:** 448 wide (12, the 424 panel, 12). The title starts at that panel's left edge, the close button ends at its right. No "Character" label and no character slots. Its panel is as tall as its own content plus 12 (232 for a heat exchanger, so the window is 284 high). Centred like the others.

## Sent by the bridge

- Roles in `slots`: `fuel` and `burnt` as before; `turret_ammo` (ammo turrets); `car_ammo` and `trunk` (cars). `move` and `xfer` take the same role names.
- `tc`: the temperature in hundredths of a degree. `tmax` is missing for heat exchangers, so the largest temperature comes from the prototype data.
- `guns`: the names of the vehicle's gun items, in the order of its ammo slots.
- `bn` as before (the fuel left).
- Cars are not in the chunks' entities: they come only in `mv`, as `World::movers`.

---

## V1: The windows' rows

**Files:** `client/crates/protocol/src/lib.rs`, `client/crates/protocol/src/messages.rs`, `client/crates/world/src/screen.rs`, `client/crates/assets/src/gui.rs`, `client/crates/app/src/{machine,chest,inventory,hand,main,input_script,graphics}.rs`.

**Interfaces**
```rust
// protocol lib.rs, enum Role, after Modules. Names: "turret_ammo", "car_ammo", "trunk".
TurretAmmo, CarAmmo, Trunk,

// protocol messages.rs, GuiState
/// The temperature in hundredths of a degree (`tc`).
pub temperature: Option<u32>,
/// A vehicle's gun items, in the order of its ammo slots (`guns`).
pub guns: Vec<String>,

// world screen.rs
pub const JOINED_ROLES: [Role; 9] = [Chest, Input, Output, Fuel, Burnt, Modules, TurretAmmo, CarAmmo, Trunk];

// assets gui.rs
/// What a heat bar runs from and to, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatRange { pub start: f64, pub max: f64 }
// GuiDb
/// Each `reactor`'s and heat-driven `boiler`'s temperature range, by entity name.
pub heat: HashMap<String, HeatRange>,

// app machine.rs
// Kind: + Reactor ("reactor"), Turret ("ammo-turret"), Vehicle ("car")
// Class: + Ammo, Trunk
// BarKind: + Heat
pub struct Gun { pub rect: [f64; 4], pub item: String }      // Clone, Debug, PartialEq
// Machine: + the fields
/// The temperature written in the heat bar, in hundredths of a degree.
pub temperature: Option<u32>,
/// A vehicle's guns, each over its ammo cell.
pub guns: Vec<Gun>,
/// The middle of the "Trunk" line, when there is a trunk.
pub trunk_label: Option<f64>,
/// Whether the window has this one panel only, without the character's.
pub alone: bool,
pub fn new(gui, kind, elapsed, research, research_packs, heat: Option<HeatRange>) -> Self   // one new last parameter
/// `Temperature: 129.73 °C` from the word, the unit and hundredths of a degree.
pub fn temperature_text(word: &str, unit: &str, hundredths: u32) -> String

// app chest.rs
// Layout: + field `alone: bool`; Layout::sized takes `alone: bool` as its last parameter; Layout::new passes false.
// It then has eight parameters: give it `#[allow(clippy::too_many_arguments)]`, as Geometry::new has.
```

**Steps**
1. **Roles.** Add the three to `Role` and `Role::name`. In `hand.rs` and `inventory.rs`, in `Geometry::slot`, and in `main.rs`'s two matches that list every role (near lines 730 and 1951), put them in the arms that list the machine roles (empty list, `None`, 0). In `input_script.rs`, `machine` also takes `turret_ammo`, `car_ammo` and `trunk`; add them to its error text.
2. **Decoding.** In `gui()`: `temperature: num("tc")`, and `guns` from the array's strings (missing or `{}`: empty).
3. **`GuiDb::heat`.** For each `reactor`: from its `heat_buffer`. For each `boiler` whose `energy_source.type` is `heat`: from its `energy_source`. `start` is `default_temperature`, 15 when missing; `max` is `max_temperature`; a prototype without `max_temperature`, or with `max <= start`, is left out.
4. **`Machine::new`.** With the existing `Rows::end` and `Rows::next`:
   - Reactor: the fuel row at `TOP` when the screen has the role `fuel`, then the heat bar after `rows.next(end, false)`. Without fuel the bar is at `TOP`.
   - Boiler: when the screen has no role `fuel` and `temperature` is some, the heat bar at `TOP` and `alone = true`; else as now.
   - Turret: one `Class::Ammo` cell for each `turret_ammo` slot, from `LEFT`.
   - Vehicle: the fuel row when it has the role `fuel`; the guns and ammo when it has `car_ammo` slots; the trunk when it has `trunk` slots. A divider stands between each two of these that are there, none before the first. The gun part is 72 high: the guns at `[LEFT + 40 i + 4, top, 32, 32]` (only as many as there are ammo slots), the ammo cells at `top + 32`. The trunk part: `trunk_label = Some(top + 10)`, its cells from `top + 28`, ten to a row, and the part ends at the last row's bottom.
   - The heat bar: `BarKind::Heat`, `[LEFT, top, 400, 24]`, `percent: None`, `fill = ((tc / 100 - start) / (max - start))` clamped to 0..1, 0 when `heat` or `temperature` is none. It is made only when `temperature` is some; `Machine::temperature` is then set too.
5. **`Machine::accepts`** needs no change: the new roles fall to `Accept::Any` (the bridge decides what fits).
6. **`machine_rows` in `main.rs`** passes `heat` from `game.gui_db()` by the prototype's name (`game.world.entity_protos.get(&screen.proto)?.name`).
7. **`Layout` with `alone`.** The width is `2 * EDGE + PANEL_W`; `panel_x(1)` is `EDGE`; the left content counts as 0 high; the stored character slot count is 0, so nothing is hit there. `panel_x` therefore becomes a method. `title()` is at `panel_x(1)` then. Geometry passes `machine.alone`; its `slot(Role::Main, _)` is `None` when alone.
8. **`draw` in `chest.rs`.** When alone: only panel 1 in `frame`'s panels, no "Character" label, no character slots.
9. **`draw_machine`.**
   - `bar_style`: `Heat` is `heat_progressbar`.
   - The heat bar's text: `temperature_text(words.ui("description", "temperature"), words.ui("", "si-unit-degree-celsius"), t)`, right-aligned as a production bar's percent is, always white.
   - `Class::Ammo` empty: `gui.sprites.get("empty_ammo_slot")` at `EMPTY_ALPHA`.
   - The guns: `gui.icons` by name, drawn with `ui.icon` at the rectangle's top left, opacity 1.
   - The trunk's label: `words.ui("gui-car", "trunk")`, font `default`, white, at (`LEFT`, `trunk_label`), as the other labels.
10. **The preview of a car.** `Graphics::entity_picture` resolves the default selector, which leaves out a car's turret. For an entity whose `mover` is of `MoverKind::Car`, resolve with `pose: pose::RUNNING` (the pose the world draws cars with; the rest of the selector stays default: north, first frame). Other entities as now.
11. `cell_subject` in `tooltip.rs` needs no change (an empty ammo or trunk cell has no box).

**Tests** (each a unit test beside the code)
- `Role` names, and the round trip of `Parts` over a car: `fuel` 1, `car_ammo` 1, `trunk` 80 gives places 1, 2, 3 to 82; `wire` turns a joined `Move` from place 3 into `Role::Trunk`, slot 1.
- `gui` with `"tc":12973,"guns":["a","b"]` decodes to `Some(12973)` and both names; without them `None` and empty.
- Heat ranges from a small dump: a reactor without `default_temperature` starts at 15; a burner boiler is not in the map; a heat boiler is.
- Reactor with `fuel` 1, `burnt` 1, `tc` 12973, range 15 to 1000: the burning bar `[60, 212, 304, 8]`, the heat bar `[12, 244, 400, 24]`, no dividers, bottom 268, fill within 0.0001 of 0.11648.
- Heat boiler (no roles, `tc` 1500): the bar `[12, 196, 400, 24]`, fill 0, `alone`, bottom 220. A fuel boiler is not alone and has no heat bar.
- Turret with one slot: one cell `[12, 196, 40, 40]`, `slot == Some((Role::TurretAmmo, 1))`, bottom 236.
- Car with `fuel` 1, `car_ammo` 1, `trunk` 80, one gun: dividers `[244, 336]`, gun `[16, 256, 32, 32]`, ammo cell `[12, 288, 40, 40]`, `trunk_label` 358, first trunk cell `[12, 376, 40, 40]`, trunk cell 80 at `[372, 656, 40, 40]`, bottom 696.
- A car without fuel and guns: no dividers, `trunk_label` 206, first trunk cell at y 224.
- `temperature_text("Temperature", "°C", 12973)` is `Temperature: 129.73 °C`, and 1500 gives `15.00`.
- Layout alone with content bottom 220 at (1856, 1016), scale 1, bar height 96: window `[704, 318, 448, 284]`; `panel(1)` `[716, 358, 424, 232]`; the title at x 716; the close button's right at 1140; `hit((748.0, 414.0), &[])` is `Some(Hit::Window)` (a character's slot would be there); `Geometry::slot(Role::Main, 1)` is `None`.
- `input_script` reads `{"machine": ["trunk", 3]}`.

---

## V2: Cars under the cursor, and the checks' state

**Files:** `client/crates/app/src/{pick,game,highlight,control}.rs`, `tools/capture/unleashed-capture/control.lua`.

**Why:** `pick::pick` looks only at the chunks' entities, so a car can't be hovered, opened, filled by Ctrl+click or mined.

**Steps**
1. **`pick`.** After the chunks, look at `world.movers` whose prototype's `kind` is `car`. `(ox, oy)` as for an entity. The point is in the box when it is in it after turning it back by the mover's orientation round `(ox, oy)` (`orientation` is thousandths of a turn clockwise from north; none is 0): with `a = orientation / 1000 * 2π` and `d = p - o`, the turned-back point is `[d.x cos a + d.y sin a, -d.x sin a + d.y cos a]`, tested against the prototype's `selection`.
   `sel` is the box turned to the nearest quarter: `turn_box(selection, dir)` with `dir = ((orientation + 125) / 250 % 4) * 4`, moved to `(ox, oy)`. Its key is `(false, area, unit)` and it is ranked with the others; its `Target` is the mover's unit, proto, x and y.
   Mention the cars in the function's comment.
2. **`is_building`** in `game.rs`: also true when `t.unit` is in `world.movers` and that mover's prototype is of kind `car`.
3. **`target_entity`** in `game.rs`: a car's mover gives its prototype's name and direction 0 (so Q over a car takes the car's item).
4. **`highlight.rs`** needs no code: a hovered car has no marks (`find_hovered` finds no entity). An inserter's pickup and drop boxes still pass over a car standing there (a follow-up).
5. **A moving car is one entity.** `Target` holds the position, so a driving car would count as a new entity at each message, and a held Ctrl+click or paste would act again and again. In `control.rs` add `fn same_entity(a: &Target, b: &Target) -> bool`: the same non-zero `unit`, else equal in full. Use it in `EachEntity::due` and `RepairHold::due` instead of `==`; both still return the newest target.
6. **`machine_state`** in `control.lua` (what the automatic checks read back): add the types `reactor`, `ammo-turret` and `car` to its search, and to its table by type: `reactor = {}`, `["ammo-turret"] = { turret_ammo = { "turret_ammo" } }`, `car = { car_ammo = { "car_ammo" }, trunk = { "car_trunk" } }`. The slots gain `turret_ammo`, `car_ammo` and `trunk`, each `places(names.<the same>)`. `fuel` and `burnt` are `{}` for an `ammo-turret` (its ammo has the same inventory number as fuel).

**Tests**
- `pick`: a car facing north (box -0.7, -1, 0.7, 1 at 10, 10) is picked at (10.6, 10.9) and not at (10.9, 10.6); with orientation 250 the other way round, and `sel` is `[9, 9.3, 11, 10.7]` within 0.001; a `character` mover is never picked; a chest under the same point that is smaller wins.
- `EachEntity`: a target with the same unit at another place isn't due again; one with unit 0 at another place is.
- `is_building` is true for a car's target and false for a unit in `movers` of another kind.
- `target_entity` for a car gives its name and 0.

---

**Acceptance (both):** in `client/`, `cargo fmt --check`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`. No other behaviour changes: a chest's, furnace's or assembler's window is as before. Commit V1 and V2 separately. No Factorio runs.
The writer of this brief adds the automatic cases and compares pictures afterwards.

## Added after the first review (V3, V4)

- A car is picked where the scene drew it (`Game::drawn_cars`, `pick::pick_with_cars`), its command carries the place from `mv`; a paste takes a moved source's present place; mining a car stops when the cursor leaves it.
- The preview is zoomed out for big entities: `min(1, 0.8 * 400 / (w * 32), 0.8 * 152 / (h * 32))` by the selection box. Measured on the reactor (0.76); the rule for other sizes is taken from that one.
