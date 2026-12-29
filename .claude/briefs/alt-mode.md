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
| loader | its filters, up to four |
| splitter | its filter over the output side it goes to; else a yellow arrow (`indication_arrow`) at the preferred output side. A yellow arrow at the preferred input side |
| storage tank | its fluid |
| pump | its filter's fluid |
| ghost | what the building would (recipe, filters, arrows) |

- **One icon** is `scale` tiles square, its middle at the building's position plus `shift`. **Two or more** are `0.5 * scale_for_many` square on a grid of that step, the grid's middle in the same place: two side by side; three or four in two rows, the third below the first.
- **Behind** each of these icons lies the dark blot `entity_info_dark_background`, at its own size (53 pixels at 32 to the tile) times the icon's side, with its middle where the icon's is. A recipe's has none with `draw_entity_info_icon_background = false`.
- **The red sign** is drawn at its own size (its sprite's scale) times the icon's side, over the icon. Alone it has the blot behind it too.
- **A splitter,** facing north: the filter's icon has its middle 0.5 to the output's side and 0.1 forward of the splitter's position. The output's arrow has its middle 0.5 to the side and 0.25 forward, the input's 0.5 to the side and 0.25 back. These turn with the splitter; the arrows point its way, at the sprite's own scale. The icons stay upright. Its `scale` is the icon's side as for others.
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
   - `{ "f", { filter, ... }, blacklist? }`: an inserter's while `use_filters` is true (an empty list when none is set and it is a whitelist; nil for an empty blacklist), a loader's (nil without one); `blacklist` 1. A filter is an item's name, or `[name, quality, comparator]` when it isn't just normal: name `""` for a quality alone, quality `""` for any. As `filter_wire` in `entity_ui.lua` reads it: move what both need to one place, don't copy it;
   - `{ "s", filter or 0, input?, output? }`: a splitter's, priorities `"l"` or `"r"`, 0 when none but the other is set; nil when nothing is set;
   - `{ "p", fluid }`: a pump's filter.
2. **Records** of a client with `av` carry `extra.av = M.view(e)` in place of `ai`, `fa` and `fc`, also those of entity ghosts (by `ghost_type`).
3. **Changes** go to such a client as `avu` `{l: [[unit, view or 0], ...]}` wherever an older one gets `aiu`: `M.check`, the watch rounds. Pumps are checked and, with a wire, watched as well. The signature that decides whether something changed covers the whole view.
4. **Contents:** while `altc` is on, for a client with `av`:
   - `ac` rows have each item as a name or `[name, quality]`, qualities apart, in the order above. Slots are looked at only to settle a tie that matters;
   - `am` rows list every slot, 0 for an empty one, up to the inventory's size; a row whose slots are all empty is `[unit]` as now. Beacons whose module icons are suppressed aren't read, when the API tells (else they are sent and the client leaves them out). Wagons and locomotives aren't read;
   - a new message `af` `{g, l: [[unit, fluid] or [unit], ...]}`: the storage tanks in the same rounds, with the same budget and the same rule for units that left.
5. The fake world in `tests/` answers as the game does for what is new. `docs/PROTOCOL.md` and `tools/protocol.py` have the new fields.
6. **Tests** in a new `tests/world/24_alt_view.py`: every row of the table above; a filter with a quality, any quality, a quality alone; "Use filters" off; an empty whitelist; a ghost's recipe; a recipe changed in the open window and by a circuit network gives `avu`; a chest with two qualities of an item and with a tie; a module in the third slot; a tank filled and emptied; `altc` off sends nothing; and a client without `av` gets the very bytes it got before.

## AM1: data and wire in the client

1. The hello carries `av` 1. `Command::AltContents { on: bool, g: u32 }` sends `altc`: on each switch of Alt mode, with `g` counted up at each turning on, and again after each welcome while it is on.
2. **`protocol`:** `ServerMsg::AltViews` (`avu`), `AltChests` (`ac`), `AltSlots` (`am`), `AltFluids` (`af`), with types for a view (an enum with the four forms) and for an item with an optional quality. A row that can't be read is skipped, the others kept.
3. **`world`:** `Entity.view: Option<Box<AltView>>` from `extra.av`, replaced by `avu` (kept when the row's unit isn't known: skipped). `World.alt: AltContents` with chests, slots and fluids by unit; rows of another `g` are dropped; cleared on `Welcome`, when Alt mode goes off and when the world is dropped. An entity's rows go with the entity.
4. **`assets`:** `BuildProto` or a small table of its own beside it (`AltIconsDb`, by entity name): the draw specification, the rows (modules, packs, ammunition) with the defaults worked out, `show_recipe_icon`, `draw_entity_info_icon_background`, `module_icons_suppressed`. The inventory indexes come from the bridge's `defines` only: the bridge sends which entry is which already in `eprops` (`isq`). Read `isq` from there for the rows, rather than the dump, and `ids` for the shift and scale; `scale_for_many` and the flags come from the dump. `GraphicsDb` gets the sprites `entity_info_dark_background`, `filter_blacklist`, `indication_arrow` through `cursor::utility_layer`; `any_quality` is in `GuiDb`.

## AM2: drawing

1. **A pure function** gives the places: from a view or contents, the specification and the entity's position and direction, a list of `(what, centre, side)`; another the rows' places from `n` and a row's numbers. Both are tested against the numbers above.
2. **Drawing** in `graphics.rs`, for buildings and ghosts in view while `alt_mode` is on, right after the quality dots of the buildings, lit as they are. Order for one building: blots, icons, red signs, quality marks, so that a blot never covers an icon beside it. The icons of a building lie over those of the buildings behind it.
3. **Cheap:** nothing is looked up or allocated for a building without a view or contents, nor with Alt mode off. Names are looked up once per frame at most for each building shown.
4. An item, recipe, fluid or quality the client has no picture of leaves its place empty.
5. A building marked for deconstruction or upgrade keeps its icons; the marks lie over them.

## AM3: the cases

1. **The capture mod:** a `place` entry may have what the scenes below need and doesn't have yet (modules with their slot, a splitter's priorities, a fluid, a recipe's quality, filters' mode).
2. **A log line** `alt: N buildings with icons` once, a second after Alt mode went on, for the cases to check.
3. **Cases** in `cases.json`, one line each, `"status": "needs play test"`, with pictures: recipes and modules; chests with one, two and five kinds; inserters with filters, a blacklist and "Use filters" on without a filter; splitters with a filter and with priorities; a tank, a pump and turrets; and, with `"needs": "quality"`, a rare recipe, rare modules and a chest with two qualities. Each expects its line's number and the entities as they were. In one, a chest is emptied by hand with Alt mode on, and its icon goes.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/quality-world` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no present case is changed. No Factorio runs by the coder. Each client part passes them by itself. Rules go by prototype fields and types and by the bridge's data, never by a name; "normal" is the game API's own default and may be named.
