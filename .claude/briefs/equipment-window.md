# The vehicle's equipment window (phase 4, step 3g)

Two parts: EQ0 in the bridge (branch `auto/equipment` from `auto/tanks`), then EQ1 in the client and capture tools (branch `auto/equipment`). Build on `chest.rs`, `machine.rs`, `settings.rs` and `tank-windows.md`; every rule there still holds unless this brief says otherwise.

Not here: the logistics panel (next step), the character's armour grid, energy and shield figures in the equipment's box, equipment ghosts (drawn as nothing, their cells count as free), shapes other than full rectangles, energy bars, the lines for generators and inventory bonus, scrolling a grid too tall for the screen.

All places and clicks were measured in the hidden game (1856x1016, interface scale 1). Interface pixels throughout.

## Measured

**The button.** A vehicle with an equipment grid has a 40 by 40 button in its gun part, right after the last ammo cell (the tank has three guns: the fourth cell of the ammo row). It is the `button` style (normal, hovered, clicked) with the `equipment_grid` utility sprite, 20 by 20, in the middle. A car has no grid and no button. A left press opens the equipment window in place of the vehicle's window; whatever is in the hand stays there.

**Closing.** E, Escape and the close button go back to the vehicle's window, not to the world. The hand keeps what it holds.

**The window.** Title: `gui` / `entity-equipment-grid` ("__1__ Equipment grid") with the vehicle's name. The character's panel is as in a chest's window. The right panel, in its own coordinates, for a grid of `w` by `h`:

| part | place |
|---|---|
| panel width | `max(240, 40 w) + 24` (the tank's 6 by 8 grid: 264) |
| "Equipment grid" (`gui` / `equipment-grid`), the "Character" label's font and colour | from x 12, middle 18 |
| checkbox and `gui` / `enable-logistics-while-moving`, as the settings windows draw theirs | box from x 12, text from x 34, middle 46 |
| the grid | `[12, 64, 40 w, 40 h]`, cell (i, j) `[12 + 40 i, 64 + 40 j, 40, 40]` |
| info lines, n of them | line k from 0: from x 12, middle `64 + 40 h + 18 + 20 k` |
| bottom of the content | `64 + 40 h + 8 + 20 n`, then `BELOW` |

The window is centred and shrinks as a chest's does; both panels are as tall as the taller content.

**Cells.** Each cell has the `equipment_slot` utility sprite. Over them, each piece of equipment has one background rectangle, its cells' rectangle less 1 on every side, in the constant `equipment_default_background_color` (or the prototype's `background_color`), then its sprite, centred, at the prototype's own scale. The colours are premultiplied, so the result is `colour + (1 - alpha) * below`: 60/255 at 0.3 over 37 gives the measured 86.

**Switched off.** A roboport (`roboport-equipment`) while `rb` is 0, and a `movement-bonus-equipment` while `mvon` is 0, are grey: the sprite in grey (its colours' mean) tinted by `equipment_disabled_tint`, the background's colour times `equipment_disabled_background_tint` (rgb only, giving the measured 56).

**Held equipment.** With an item in the hand whose `place_as_equipment_result` is an equipment, and the mouse over the grid, the grid shows where it goes:
- Its top left cell, on each axis: `clamp(floor(c - size / 2 + 0.5), 0, grid - size)`, where `c` is the mouse in cells from the grid's edge. Examples, a 2 by 2 in the 6 by 8 grid: mouse (3.5, 5.5) gives (3, 5); (3.25, 5.25) gives (2, 4); (5.25, 7.25) gives (4, 6); (0.5, 0.5) gives (0, 0). A 1 by 2 at (2.5, 7.5) gives (2, 6).
- Drawn over the grid: the background in `equipment_default_grabbed_background_color` (or the prototype's `grabbed_background_color`), then the `equipment_collision` sprite on each of its cells that other equipment covers, then its sprite. Nothing when the equipment is larger than the grid.
- The hand's own icon and count stay at the mouse, as ever.

**Clicks in the grid**

| click | does |
|---|---|
| left, equipment in the hand, all its cells free | puts one in; the hand has one less, and refills as after a build |
| left, equipment in the hand, a cell taken | nothing (no swap) |
| left held and dragged, equipment in the hand | puts one in at every new free place it comes over |
| left, any other item in the hand | nothing |
| left, empty hand, on equipment | takes it into the hand, one item |
| Shift+left on equipment | that piece into the inventory, whatever the hand holds |
| Ctrl+left on equipment | every piece of that name into the inventory |
| Ctrl+right on equipment | half of them, rounded up, the one clicked first, then row by row (3 gave 2, 1 gave 1) |
| Q, empty hand, on equipment | the hand takes the item from the inventory, as the pipette does (nothing when there is none) |
| right, Shift+right, middle | nothing |

**Clicks in the inventory** while this window is open. A plain click is as in any window. With Shift or Ctrl, on a slot whose item is equipment:

| click | puts in |
|---|---|
| Shift+left | the whole stack |
| Shift+right | half the stack, rounded down, at least 1 (5 gave 2, 1 gave 1) |
| Ctrl+left | all of that item |
| Ctrl+right | half of all, rounded down, at least 1 |

Each goes to the first place it fits, row by row from the top left; what has no room stays. On other items nothing happens.

**Info lines.** Label in `default-semibold`, value in the plain font 8 after its end. The words are in `description` and carry no colon: the client adds it. The first five labels and "Roboport" are in the colour of the game's heading text (255, 230, 192) and the roboport's four are white and start with "• ". A label ends in ":", except "Roboport".

| line | shown when | text |
|---|---|---|
| `grid-size` | always | `6×8` |
| `battery-capacity` | `mbat` > 0 | energy, "80.0 MJ" |
| `shield-capacity` | always | whole number, "0", "150" |
| `solar-panel-power` | `sol` > 0 | power, "90.0 kW", "180 kW" |
| `movement-speed-bonus` | `mvon` is 1 and `movement` > 0, or `mvon` is 0 and there is a `movement-bonus-equipment` | "+30%" while `mvon` is 1, else `movement-speed-bonus-disabled` (shown as "Disabled") |
| `personal-roboport-summary` | `rp` is there | no value |
| `personal-roboport-status` | `rp` | `personal-roboport-status-enabled` or `-disabled`, by `rb` |
| `personal-roboport-max-robots` | `rp` | `0 / 35`: robots out, limit |
| `personal-roboport-charging-spots` | `rp` | `6` |
| `personal-roboport-construction-area` | `rp` | `50×50` |

Energy and power have three figures ("30.0", "180", "1.60") and the prefix k, M or G; below 1000 a whole number and no prefix. The unit is `words.ui("", "si-unit-symbol-joule")` or `"si-unit-symbol-watt"` (they stand before any section).

## EQ0: the bridge

`mod/scripts/equipment.lua`:

1. `grid_message` gets, with a grid: `sol` (`max_solar_energy * 60`, rounded, W); `lm` (0/1, the owner's `enable_logistics_while_moving`, absent when the owner has no such field); `rp = {out, limit, spots, side}` when the owner has a `logistic_cell` and the grid holds a `roboport-equipment` that isn't a ghost: `limit` the cell's `logistic_network.robot_limit`, `out` the network's `all_construction_robots` less the cell's `stationed_construction_robot_count` (never below 0), `spots` the sum of `prototype.logistic_parameters.charging_station_count` over those roboports, `side` twice the cell's `construction_radius`, rounded. Without a `logistic_network` `rp` is still sent, with `out` and `limit` 0. All read with `get`. `signature` takes `sol`, `lm`, `rp`, `mbat`, `msh` and `mv` in.
2. `eq_put` gets `i` (the item's name) and `m`:
   - With `i`: when slot `fi` doesn't hold it, or is 0, the first main slot that does is used; none: nothing happens.
   - `m` absent or 1: one, as now. 2: the slot's whole stack; 3: half of it; 4: all of that item, of the slot's quality, in the main inventory; 5: half of those. Halves are rounded down, at least 1. For 2 to 5 `x` and `y` are ignored; items come from slot `fi` first, then from the first slots with the same item and quality; it stops at the first that has no room. The message "No room for that in the grid" comes only when none went in.
3. `eq_take` gets `m`: absent, as now. 1: the piece at `x`, `y`; 2: every piece with its name and quality; 3: half of them, rounded up, the piece at `x`, `y` first, then by y, then x. Ghosts are left out. With `m`, a piece is taken only while the main inventory can take its item (`can_insert`, by the prototype's `take_result`), and it stops at the first that can't, with the message "Inventory full" when none came out. `ti` works with `m` 1 only.
4. `eq_toggle` with `what = "logistics"` sets the owner's `enable_logistics_while_moving`.
5. `put` and `take` also call `require("scripts.inventory").send_slots_now()`, as a build does, so that the slots come at once. `screens.open` sets `eq_sent = {}` after the new screen is set, so that the vehicle's grid comes on the next tick.
6. `docs/PROTOCOL.md`: all of the above.
7. Tests in `tests/world/05_gear_console_audit.py`, with `tests/fake_factorio.lua` extended (`max_solar_energy`, `logistic_cell` with its network and `enable_logistics_while_moving` where the test sets them; on each equipment a `prototype` with `take_result` and, for the roboport, `logistic_parameters.charging_station_count`; a `solar-panel-equipment` of 1 by 1): each `m` of both commands, a stack larger than the room, `i` with a slot that changed, a full inventory with `m`, the toggle, the three new fields with and without a roboport, and `slots` and `eq` coming at once.

## EQ1: the client

1. **Protocol.** `ServerMsg` gets the `eq` message: `pub struct Grid { pub vehicle: bool, pub unit: u64, pub w: u32, pub h: u32, pub list: Vec<Equipped>, pub max_shield: u64, pub battery: u64, pub solar: u64, pub movement: i64, pub movement_on: bool, pub logistics: Option<bool>, pub roboport_on: Option<bool>, pub roboport: Option<Roboport> }` with `Equipped { name, x, y, w, h, ghost }` and `Roboport { out, limit, spots, side }`. `l` may be `{}`. The world keeps the vehicle's (`kind` "veh") as `World.vehicle_grid: Option<Grid>`, None for `w` 0; the character's is dropped. `GuiState.has_grid: bool` from `veh.grid`. `Command::EquipPut { unit, slot: u32 (0: no slot known), item, at: Option<(u32, u32)>, how: Amount }`, `EquipTake { unit, at, to: Option<u32>, how: Amount }`, `EquipToggle { unit, on }` (what "logistics"); `enum Amount { One, Stack, HalfStack, All, Half }`, whose `m` is 1 to 5 for a put and 1, 2 (`All`), 3 (`Half`) for a take. `kind` is always "veh". Reliable like `SetPump`. Tests of each.
2. **Assets.** `GuiDb.equipment: HashMap<String, EquipmentLook>` with the prototype's type, size, sprite layer (its `scale` kept), the two background colours, and `item`, what taking it out gives (`take_result`, else the first item by name in `equips` that places it), from every prototype type ending in `-equipment` that has a `shape`; `GuiDb.equips: HashMap<String, String>` from each item with `place_as_equipment_result` to the equipment's name; the disabled tints; the sprites `equipment_slot`, `equipment_collision`, `equipment_grid`. The default colours are read from `utility-constants`, nothing is written into the code. A test with a small dump, and one for a prototype with its own colours.
3. **`equipment.rs`** (new): pure layout, hit (`Close`, `Logistics`, `Cell(i, j)`, `Slot(n)`, `Window`), the place under the mouse, the info lines (no checkbox without `logistics`; `roboport_on` None counts as on), the texts, and `click(...) -> Action`, each tested with every example above; and the drawing, from the helpers `chest.rs` and `settings.rs` use (`inventory::frame`, `label`, `slot_cell`, `close_button`).
4. **`machine.rs`, `chest.rs`.** `Machine.grid_button: Option<[f64; 4]>` and `chest::Hit::Equipment`, drawn by `chest.rs` with its icon tinted `ui::BLACK` (the sprite is white with `invert_colors`). It is there when `gui.has_grid`: `[LEFT + CELL * ammo, top + ICON, CELL, CELL]`, `top` the gun part's. `gun_row` runs with `car_ammo` or a grid; without guns the part has the button alone.
5. **`main.rs`.** The app keeps the unit whose equipment window is open. It is shown while that unit's vehicle screen is open and `vehicle_grid` is for that unit; the vehicle's window is then neither drawn nor hit, as with the chooser. The bridge's screen stays open. It is forgotten when the screen closes or changes. E, Escape and the close button forget it and nothing else. On opening, `chest_stack_home(game, unit)` is called, so that a stack held from the trunk becomes one of the main inventory.
   - *Putting in from the hand:* `EquipPut` with the slot of `hand::slot_of`, the item, the place and `One`. The slot is 0 when `slot_of` gives None. The hand isn't changed by the client: the slots' answer takes one off, as after a build; `game.forget_hand_left()` follows, as builds do.
   - *Dragging:* while the left button is held after a press that put one in, a put is sent for each new place whose cells are free. Free means free in the grid as last sent and not covered by a put of this drag. At the press the drag notes how many the hand shows (`shown_stack(main)`); each put takes one off, and at 0 no more are sent. The drag ends with the button, the window, or an empty hand.
   - *Taking into the hand:* `EquipTake` with `One` and `to` the first empty main slot without another item's filter; the hand waits (`Pending`, `need_slots`) for a stack of 1 from that slot. With no such slot nothing is sent, nor while `hand_pending` is set.
   - *Q:* with an empty hand over equipment, before `clear_or_pipette`: when `hand::count(main, item) > 0`, `hand.take(Some(item), None)`, `cancel_hand_wait()` and `forget_hand_left()`; else nothing.
   - *Shift and Ctrl on the character's slots:* handled before `inventory::click`, so no `Transfer` goes out. Only a `Role::Main` slot whose item is in `GuiDb.equips` sends an `EquipPut`; every other does nothing.
   - Log lines: `window: equipment tank open`, `window: equipment closed`, `window: equipment put ITEM at X,Y`, `window: equipment put ITEM stack|half-stack|all|half`, `window: equipment take NAME one|all|half|hand`, `window: equipment logistics on|off`.
6. **Boxes.** Equipment in the grid has the box of its item. The button has `gui` / `open-equipment-grid`. Inventory slots have theirs.
7. **Script and capture.** Steps `{"equipment_button": true}` (the mouse over the button), `{"equipment": [X, Y]}` (over the middle of the cell), `{"equipment_logistics": true}`. A `place` entry may have `"grid": [[NAME, X, Y], ...]`, put in after the entity is placed. `control.lua` `machine_state` gives a vehicle with a grid `grid = [[NAME, X, Y], ...]` sorted by y, x, and `logistics` (whether it is on while moving); a case checks them as `expect.machine_grid` and `expect.machine_settings`. The grid is a fourth value of `machine_state`, sent as `machine_grid` at the top of the reply; `logistics` goes into `machine_settings`. An empty grid comes as `{}` and counts as `[]`, and `machine_grid` needs `machine` as the other two do. `auto.py --self-test` covers both.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/tanks` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass. One commit for EQ0; EQ1 in two (data, then the window). No Factorio runs by the coder. Rules go by prototype type and fields, never by name.
