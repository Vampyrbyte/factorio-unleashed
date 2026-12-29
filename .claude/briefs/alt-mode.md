# Alt mode's icons (phase 4, step 3l)

Four parts, one after the other, one commit each: AM0 in the bridge, then in the client AM1 (data and wire), AM2 (drawing) and AM3 (cases), all on `auto/alt-mode` (from `auto/quality-world`). Alt mode itself, its key and the quality dots are there from step 3k (`quality-world.md`); every rule there holds.

Not here: the blue and yellow arrows at fluid connections, drills, combinators and undergrounds; fluid icons at a machine's connections and on pipes; the cyan marks of modules asked for; warning icons; wagons, locomotives and other vehicles; the comparator sign beside a filter's quality; icons over the building under the mouse while Alt mode is off; "Visualize" options of the game.

## Measured

In the game with Space Age, hidden, at zoom 2, 1, 0.5 and 0.3: the icons are there at every zoom, and darken at night as the buildings do. Lengths in tiles.

**Where** is in the prototypes: `icon_draw_specification` (`shift`, `scale`, `scale_for_many`, defaults (0, 0), 1, 1) for the building's own icons, `icons_positioning` for rows of icons of its inventories. Shifts don't turn with the building.

**What a building shows as its own icons:**

| building | shows |
|---|---|
| crafting machine, furnace | its recipe's icon with the recipe's quality, a furnace the last recipe while it waits; nothing without one, or when the prototype says `show_recipe_icon = false` (the rocket silo) |
| chest of any kind | the up to four items it holds most of, each quality apart, most first, at a tie the one in the earlier slot first. Never a requester's requests or a storage chest's filter |
| inserter | its filters while "Use filters" is on, up to four; in blacklist mode each with the red sign (`filter_blacklist`) over it. On, whitelist, without a filter: the red sign alone |
| loader | the same with its mode: `none` nothing, `whitelist` and `blacklist` as an inserter's |
| splitter, lane splitter | its filter over the preferred output side (nothing when no side is preferred); without a filter a yellow arrow (`indication_arrow`) there. A yellow arrow at the preferred input side |
| storage tank | its fluid |
| pump | its filter's fluid |
| ghost | what the building would (recipe, filters, arrows) |

- **One icon** is `scale` tiles square, its middle at the building's position plus `shift`. **Two or more** are `0.5 * scale_for_many` square on a grid of that step, the grid's middle in the same place: two side by side; three or four in two rows, the third below the first.
- **Behind** each of these icons lies the dark blot `entity_info_dark_background`, at its own size (53 pixels at 32 to the tile) times the icon's side, with its middle where the icon's is. A recipe's has none with `draw_entity_info_icon_background = false`.
- **The red sign** is drawn at its own size (its sprite's scale) times the icon's side, over the icon. Alone it has the blot behind it too.
- **A splitter,** facing north: `w` is a quarter of its width across its direction (0.5 for a splitter, 0.25 for a lane splitter). The filter's icon has its middle `w` to the output's side and 0.1 forward of the splitter's position. The output's arrow has its middle `w` to the side and 0.25 forward, the input's `w` to the side and 0.25 back. These turn with the splitter; the arrows point its way, at the sprite's own scale. The icons stay upright. Its `scale` is the icon's side as for others.
- **Quality:** a quality that draws a mark has it over the icon's bottom left: 0.42 of the icon's side square, its left edge 0.44 of the side left of the icon's middle, its bottom edge 0.44 of it below. "Any quality" (an item filter without a quality) has the game's `any_quality` sprite in that square. A filter of a quality alone is the quality's icon, 0.875 of the icon's side, in the middle, with the blot.

**Rows of inventories:**

- **Modules:** crafting machines, furnaces, silos, drills and labs. Not beacons whose `graphics_set.module_icons_suppressed` is true (they show the modules themselves).
- **Science packs** in a lab. **Ammunition** in an ammo turret: never with a quality mark; modules have theirs.
- Each inventory has its entry in `icons_positioning` by `inventory_index`. A building without the field has the defaults for its modules, a turret for its ammunition: `shift` (0, 0.7), `scale` 0.5, `separation_multiplier` 1.1, `multi_row_initial_height_modifier` -0.1, `max_icons_per_row` the selection box's width / 0.75, `max_icon_rows` its width / 1.5, both rounded down, at least 1.
- **Every slot has its place, also an empty one:** a module in the third of four slots stands third. With `n` slots, `per` a row, rows = ceil(n / per): slot `i` (from 0) is in column `c = i % per`, row `r = i / per`; x = `shift.x + (c - (k - 1) / 2) * scale * separation_multiplier`, `k = min(n, per)`; y = `shift.y + r * scale`, and in the first row of several `multi_row_initial_height_modifier` is added. Rows past `max_icon_rows` aren't drawn. Each icon is `scale` square.
- Checked on: two to four modules in one row (assembling machines, foundry, chemical plant), eight in two rows of four (cryogenic plant), and a lab's twelve pack places with three filled.
- Behind each lies the same blot at the icon's size, in the same way.

## AM0: the bridge

`mod/scripts/alt_mode.lua` serves the older client already (`extra.ai`, `aiu`, `ac`, `am`). None of that may change for a client that doesn't ask. Ours asks with a new flag in its hello, `av` 1 (kept in `s.client` as `dc` is).

1. **`M.view(e)`** gives what a building or an entity ghost shows as its own icons from its settings, or nil:
   - `{ "r", recipe, quality? }`: a crafting machine's or furnace's (`shown_recipe`, its quality from the second value of `get_recipe`, or `previous_recipe`'s; left out for normal);
   - `{ "f", { filter, ... }, blacklist? }`: an inserter's while `use_filters` is true, a loader's while its `loader_filter_mode` isn't `none`; an empty list when none is set and it is a whitelist (it may arrive as `{}`: the client reads that as empty), nil for an empty blacklist; `blacklist` 1. A filter is an item's name, or `[name, quality, comparator]` when it isn't just normal: name `""` for a quality alone, quality `""` for any. As `filter_wire` in `entity_ui.lua` reads it: move what both need to one place, don't copy it;
   - `{ "s", filter or 0, input, output }`: a splitter's or lane splitter's, always four elements, priorities `"l"`, `"r"` or 0; nil when both priorities are 0;
   - `{ "p", fluid }`: a pump's filter.
   The types are a new `VIEW_TYPES`: `TYPES` without containers and drills, plus `pump`. `TYPES` itself stays as it is, since the older client's `eprops` hang on it. For an entity ghost its `ghost_type` counts, in every place that asks. Reads from ghosts are in `pcall`, as the others are.
2. **Records** of a client with `av` carry `extra.av = M.view(e)` in place of `ai`, `fa` and `fc`, also those of entity ghosts (by `ghost_type`).
3. **Changes** go to such a client as `avu` `{l: [[unit, view or 0], ...]}` wherever an older one gets `aiu`: `M.check`, the watch rounds. An entity ghost has a unit number and is checked and sent like a building. Pumps are checked and, with a wire, watched as well; ghosts aren't watched. The signature that decides whether something changed covers the whole view.
4. **Contents:** while `altc` is on, for a client with `av`:
   - `ac` rows have each item as a name or `[name, quality]`, qualities apart, in the order above. Slots are looked at only to settle a tie that matters;
   - in `am` rows the modules, a lab's packs and a turret's ammunition list every slot, 0 for an empty one, up to the inventory's size. A list that is all empty is 0 for the modules and left out for the others; both empty is `[unit]` as now. Beacons are sent as other machines (the API doesn't tell which suppress their icons; the client leaves them out). Wagons and locomotives aren't read;
   - a new message `af` `{g, l: [[unit, fluid] or [unit], ...]}`: the storage tanks in the same rounds, with the same budget and the same rule for units that left.
5. The fake world in `tests/` answers as the game does for what is new. `docs/PROTOCOL.md` and `tools/protocol.py` have the new fields.
6. **Tests** in a new `tests/world/24_alt_view.py`: every row of the table above; a filter with a quality, any quality, a quality alone; "Use filters" off; an empty whitelist; a ghost's recipe; a recipe changed in the open window and by a circuit network gives `avu`; a chest with two qualities of an item and with a tie; a module in the third slot; a tank filled and emptied; `altc` off sends nothing; and a client without `av` gets the very bytes it got before.

## AM1: data and wire in the client

1. The hello carries `av` 1. `Command::AltContents { on: bool, g: u32 }` sends `altc`: on each switch of Alt mode, with `g` counted up at each turning on, and again after each welcome while it is on.
2. **`protocol`:** `ServerMsg::AltViews` (`avu`), `AltChests` (`ac`), `AltSlots` (`am`), `AltFluids` (`af`), with types for a view (an enum with the four forms) and for an item with an optional quality. A row that can't be read is skipped, the others kept.
3. **`world`:** `Entity.view: Option<Box<AltView>>` from `extra.av`, replaced by `avu` (kept when the row's unit isn't known: skipped). `World.alt: AltContents` with chests, slots and fluids by unit; rows of another `g` are dropped; cleared on `Welcome`, when Alt mode goes off and when the world is dropped. An entity's rows go with the entity.
4. **The rows' places:** `eprops` isn't read yet. `ServerMsg::EntityProps(Vec<(u32, Vec<AltRow>)>)` takes from each entry only its overlay's `isq`: `AltRow { kind, shift: [f64; 2], scale: f64, per_row: u32, max_rows: u32, separation: f64, lift: f64 }`, kinds modules (`m`), packs (`l`) and ammunition (`a`); others are skipped. Kept as `World.alt_rows: HashMap<u32, Vec<AltRow>>` by prototype id, added to by each message (there may be several), cleared on `Welcome` alone. The defaults are worked out by the bridge.
5. **`assets`:** a table `AltIconsDb` by entity name, from the dump: `shift`, `scale`, `scale_for_many` of `icon_draw_specification`, `show_recipe_icon`, `draw_entity_info_icon_background`, and a beacon's `graphics_set.module_icons_suppressed`, with the defaults above. The bridge's `ids` isn't read. `GraphicsDb` gets the sprites `entity_info_dark_background`, `filter_blacklist` and `indication_arrow` through `cursor::utility_layer`; `any_quality` is in `GuiDb`.

## AM2: drawing

1. **Pure functions,** in a file of their own (`app/src/alt_icons.rs`), positions from the building's own, to 1e-3:
   - `own_places(n: usize, shift, scale, scale_for_many) -> Vec<([f64; 2], f64)>` (middle and side, at most four). n = 1, shift (0, -0.3), scale 1: ((0, -0.3), 1). n = 3, the same shift, `scale_for_many` 1: (-0.25, -0.55), (0.25, -0.55), (-0.25, -0.05), side 0.5. n = 2, shift 0: (-0.25, 0), (0.25, 0).
   - `row_places(n: usize, row: &AltRow) -> Vec<Option<[f64; 2]>>`, None past `max_rows`. The defaults with four a row: n = 2 gives x -0.275 and 0.275, y 0.7. n = 8, four a row, shift (0, 0.95): x -0.825, -0.275, 0.275, 0.825, y 0.85 and then 1.45. n = 12, six a row, separation 0.909, shift 0: first x -1.136, y -0.1 and then 0.5.
   - `splitter_places(dir, width, input, output)`: the filter's middle and the arrows' middles and turns. Facing north, width 2, both left: filter (-0.5, -0.1), output's arrow (-0.5, -0.25), input's (-0.5, 0.25). Facing east, input left, output right: input's (-0.25, -0.5), output's (0.25, 0.5).
   - `quality_square(centre, side)`: side 1 at 0: x -0.44 to -0.02, y 0.02 to 0.44.
2. **Drawing** in `graphics.rs`, for buildings and ghosts in view while `alt_mode` is on. A new `RenderLayer::EntityInfo` between `Projectile` and `AirObject`, so under the quality dots of the buildings and the deconstruction and upgrade marks, with the key `(OBJECT_PASS, EntityInfo, y, x, sub)`: a building further down lies over one behind it, and within a building `sub` orders all blots, then icons, then red signs and arrows, then quality marks. `parse` reads `entity-info-icon` and its `-above` form as it. Lit as buildings are.
3. **Cheap:** nothing is looked up or allocated for a building without a view or contents, nor with Alt mode off. Names are looked up once per frame at most for each building shown.
4. An item, recipe, fluid or quality the client has no picture of leaves its place empty.
5. A building marked for deconstruction or upgrade keeps its icons.

## AM2b: sizes measured again

Our pictures beside the game's, the game's with Alt mode on and off, and the icons fitted to their files (tank, gear, chests of one and four, modules). Where this differs from **Measured** and AM2, this holds.

1. **A building's own icons** (one, or several on the grid, a splitter's filter too) are drawn at 0.9 of the side given above: `OWN_ICON_SHARE`. Their middles and the grid's step stay, so `own_places` keeps its values and tests; the share is applied to what is drawn there. **Icons in rows** (modules, packs, ammunition) keep `scale`. A filter of a quality alone stays 0.875 of the full side, the red sign its size times the full side.
2. **The quality mark** goes by the side the icon is drawn at: 0.467 of it square, its left and bottom edges 0.489 of it from the middle. So an own icon's mark stays where it was (0.42 and 0.44 of the full side), and a module's grows. `quality_square(centre, side)` takes the drawn side: side 1 at 0 gives x -0.489 to -0.022, y 0.022 to 0.489.
3. **The blot** (measured again at five sizes: right; the game has a soft shadow close around each icon besides, which we leave out) goes by the drawn side too (its own size times it); behind a red sign alone or a quality alone by 0.9 of the full side.
4. **A splitter's arrows** are smaller than their sprite's own size: 0.635 of it on a splitter (icon scale 0.5), 0.497 on a lane splitter (0.35). Both are `scale` to the power 2/3; use that (`arrow_size(scale) -> f64`, tested on both to 0.01). The visible arrow has its middle on the measured place; the sprite's picture sits 3 of its 64 pixels below its middle, so move the sprite forward (the way the arrow points) by 3/64 of its drawn side.
5. **Smooth when enlarged:** the game filters these icons when they are drawn larger than their picture; ours come out in blocks (`sharp` in `sprite.wgsl`). A new flag `SPRITE_SMOOTH = 512`, on every piece of Alt mode's icons and on nothing else, samples at `uv` as it is, still kept `inside` its rectangle. Derivatives stay in uniform control flow.
6. **The "any quality" mark** fills its square: its layer goes through `crate::inventory::fit(layer, 32.0)` first, as the windows' `any_quality_mark` does. Now it comes out at half size in the square's top left.
7. **A filter of the normal quality alone** (`["", "normal", "="]`) is kept: `alt_filter` leaves `Some("normal")` when the name is empty. It is drawn as any quality alone. The picture of a quality alone comes from `db.gui.qualities` (every quality's icon), not `quality_marks`, which has only those that draw a mark. Today such a filter is lost, and a whitelist of it shows the red sign alone.
8. **The log line** counts only buildings whose position is inside the view.

Tests: the numbers above; a module's mark against an own icon's; the flag on every `place_alt` sprite and on no building's; a shader test like those there are for the other flags, if there are any, showing an enlarged two-texel picture blended between the texels with the flag and not without; the drawn square of an "any quality" mark; a normal quality alone from the wire to its piece and its picture; and `place_alt_piece` and the count for a building outside the view.

## AM3: the cases

1. **The capture mod:** a `place` entry may have what the scenes below need and doesn't have yet: `"modules": [[slot, name, quality?], ...]`, `"priority": [input, output]` (`"left"`, `"right"`, `"none"`), `"recipe_quality"`, `"filter_mode"`, `"use_filters": true`. `recipe`, `filters`, `insert`, `quality` and `fluid` are there.
2. **A log line** `alt: N buildings with icons`, one second after Alt mode went on and then whenever N has changed, at most once a second. N counts the buildings and ghosts in view with at least one icon, sign or arrow to draw, loaded picture or not.
3. **Cases** in `cases.json`, one line each, `"status": "needs play test"`, with pictures: recipes and modules; chests with one, two and five kinds; inserters with filters, a blacklist and "Use filters" on without a filter; splitters with a filter and with priorities; a tank, a pump and turrets; and, with `"needs": "quality"`, a rare recipe, rare modules and a chest with two qualities. Each expects its line's number and the entities as they were. In one, a chest is emptied by hand (Ctrl+click) with Alt mode on, and N falls by one.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/quality-world` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no present case is changed. No Factorio runs by the coder. Each client part passes them by itself. Rules go by prototype fields and types and by the bridge's data, never by a name; "normal" is the game API's own default and may be named.
