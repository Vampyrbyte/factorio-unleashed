# Machines: the window of a crafter, furnace, lab, drill and boiler (phase 4, step 3, second part)

Goal: a left click on a machine opens a window like the game's: its slots, progress, fuel and modules work by hand, and an assembler's recipe can be chosen and changed.
Machines here: prototype types `assembling-machine`, `furnace`, `lab`, `mining-drill`, `boiler`.
Not here (own briefs later): inserters, splitters, turrets, cars, reactors and heat, silos, circuit and logistic settings, the search in the chooser, the alt-mode icons over the picture, the "new recipe" marks, the technology screen behind a lab's research box, item figures in the boxes, orange marks on the character's matching slots, the empty filler lines below the last row.
Client only: the bridge sends all of this already (`docs/PROTOCOL.md`, "Machine screens"), every 30 ticks and on the tick after any command of the screen. Builds on `chests.md`, `crafting.md`, `tooltips.md`.

## Measured in the game (2026-12-26, 1856x1016, interface scale 1)

**The window** is the chest window's: same frame, title (the entity's name), close button, left panel, status lamp and text, preview (400 x 152 at (12, 36)). Only what stands below the preview differs. Panel height: the taller of the two contents plus 12.
Below, y is from the right panel's top, x from its left; the content runs from x 12 to 412.

**Rows, from y 196 down.** After a row come 8, and where a divider is named, a divider of 4 and 8 more.
Divider: x 12 to 412, 4 high, of which the second pixel is grey 21 and the third grey 88 (the rest nothing).

| machine | rows |
|---|---|
| `crafter` with a recipe | recipe row (40 high), divider, craft row (40), and when it has module slots: divider, module row (40) |
| `furnace` | name row, divider, craft row, then for each of fuel and modules it has: divider, that row |
| `lab` | research box (54), pack row (40), module row (40); no dividers |
| `mining-drill` | drill row (36 with the bonus bar, else 24), then: with fuel a divider and the fuel row; with modules the module row, no divider |
| `boiler` | fuel row |

So: assembler: recipe 196, divider 244, craft 256, divider 304, modules 316. Stone furnace: name 196 (32 high), divider 236, craft 248, divider 296, fuel 308. Furnace without a recipe: name row 28 high, craft 244. Lab: box 196, packs 258, modules 306. Drill with a bonus: bar 196, modules 240; without one: modules 228. Burner drill with a bonus: divider 240, fuel 252; without: 228, 240.

- **Recipe row:** the recipe's icon (32 x 32) at x 16, the recipe's name (`default-semibold`, white) from x 56, both in the row's middle; at x 372 the button "change recipe": 40 x 40, style `slot_sized_button`, picture `utility-sprites` `change_recipe` (32 x 32), hovered its `hovered` look. A `fixed` crafter has no button. A furnace's name row is the same without the button, of its recipe or else its `previous` one; with neither it shows "No recipe set" from x 16 and no icon.
- **Craft row:** one 40 x 40 cell for every ingredient from x 12, one for every product ending at x 412, and between them the bar, 8 from either side. A furnace without a recipe has one empty cell on each side.
  The bar is 24 high in the row's middle; with a productivity bonus (`pb` above 0) it is at 2 to 26 and the bonus bar (8 high) at 30 to 38 of the row.
- **Fuel row:** the fuel cells from x 12, the burnt-result cells (when it has any) ending at x 412, between them, 8 from either side, the bar (8 high, in the row's middle; without burnt cells it ends at x 412).
- **Module row:** the module cells from x 12. An empty one shows `utility-sprites` `empty_module_slot`; an empty fuel cell shows the `empty_slot_sprite` of the `burner-usage` prototype `fuel`.
- **Drill row:** the bar (24 high, x 12 to 372) and 4 below it, with `pb` above 0, the bonus bar (8 high). At x 380 the mined thing's icon (32 x 32) in the row's middle; for a fluid (`mr`) its rate, `mr` / 100 rounded to one decimal, a `.0` dropped, and `/s` (`9.9/s`), written as a slot's count is (`count_text` factored to take a text). Without a target there is no icon and the bars end at x 404.
- **Lab:** the box is a button (style `lab_research_info_button`, normal look only) 400 x 54: the technology's icon (32 x 32) with its middle at panel x 38, 27 down the box; the name (`default-bold`, white) from panel x 63 with its middle 23 down; a bar 8 high from panel x 63 to 361, 34 down; the percent (`default`, white) with its middle at panel x 379, 38 down. No research: the text `no-research-in-progress` where the name is (our choice).
  A cell for every pack of `li`, then for a pack in use the pie of `ld`: `craft_queue::pie` over the cell for the thousandths left, in `inventory_slot`'s `pie` colour.

**Bars.** Style `progressbar_style`: `bar_background` over the whole bar, then `bar` over the filled part from the left, tinted with `color`. `production_progressbar` (craft, drill), `bonus_progressbar`, `burning_progressbar` (fuel, `color` with missing parts 0); `progressbar` for the lab's.
The craft and drill bar have the percent (whole, rounded down, `0%`) in `default`, ending 8 before the bar's right end: white, or `filled_font_color` when the filled part reaches under the whole text.

**Cells.** Style `inventory_slot` as a chest's. What is in it is drawn as in a chest. A cell with nothing in it, that belongs to an ingredient, a product or a lab's pack, shows that thing's icon faint (`ui::FAINT`) without a count.
A fluid's cell shows the fluid's amount as a count, faint without one at 0.
- **Red** (`red_slot_button`): the status is `item_ingredient_shortage`, `fluid_ingredient_shortage` or `missing_science_packs`, and there is less in the cell than one craft needs (one iron plate of two is red too). For a lab: a pack the current research needs, with none there.
- **Yellow** (`yellow_slot_button`): a product's cell with something in it while the status is `full_output`.
- Hovered cells have their style's `hovered` look.

**The recipe chooser** (a `crafter` without a recipe, not `fixed`): instead of the window, one of 448 x 548 with one panel of 424 x 496 in the crafting panel's layout (tabs, 10 rows of 10), centred as the others. Its title is `select-recipe`, with a close button; every recipe has the crafting grid's normal look and no count.
- Left click on a recipe sets it, and the machine's window is there. Right click: nothing. Tabs and wheel as in the crafting panel.
- E, Escape and the close button close it; the machine stays without a recipe.

**Clicks on a machine's slots:** the tables of `inventory.md` and `chests.md` hold, `Chest` read as the machine, with these differences:

| click | result |
|---|---|
| anything held, on a product's or burnt-result cell | nothing, but on the hand's own cell it goes back as in `inventory.md` |
| a product or burnt result held, on a character's slot with another item | nothing (our choice: a swap would put that item into the product's cell) |
| anything held, on an ingredient's or pack's cell of another item | nothing |
| fuel held, on another fuel | they swap |
| modules held: left or right on an empty module cell | one goes in, the rest stays in the hand |
| modules held, on a cell with the same module; right on another module | nothing |
| more than one module held, left on another module | one goes in, the one that was there goes to the character, the rest stays in the hand |
| Shift / Ctrl on a character's slot | goes where the machine takes it (packs and fuel and ingredients and modules alike); what it doesn't take stays |
| Ctrl + left on an empty character's slot | everything the machine takes |
| Ctrl on a machine's cell | that item, or on an empty one everything, of that row's kind only (all modules, all packs) |
| any click on a fluid | nothing |
| middle on any cell | nothing |

**The button "change recipe":** left click (Shift the same): the recipe is gone at once, everything in the machine goes to the character, and the chooser is there. What the hand holds stays. Right click: nothing.

**Words** (`words.ui`): section `gui-assembling-machine`: `change-recipe`, `no-recipe-set`, `select-recipe`; `gui`: `module`; `entity-status`: `no-research-in-progress`.

**Boxes:** an item's cell as in a chest; faint or fluid cells the item's or fluid's name (a fluid: title only); an empty module cell the text `module`; the button the text `change-recipe`; a chooser's recipe its recipe box.

## MA1: data (`protocol`, `world`, `assets`)

1. `GuiState` gets, each absent or empty when not sent:
   `recipe: Option<String>`, `fixed: bool`, `craft: Option<Craft>` (`rd`), `previous: Option<String>` (`rp`), `progress: Option<u32>` (`pr`, else `mp`), `rate: Option<u32>` (`ps`: thousandths of a craft a second), `bonus: Option<(u32, u32)>` (`pb`, `bp` or 0), `burning: Option<u32>` (`bn`), `target: Option<String>` (`mt`), `yield_rate: Option<u32>` (`mr`), `fluids: Vec<(String, u32)>` (`fb`'s name and amount), `packs: Vec<(u32, u32)>` (`ld`), `recipes: Option<Vec<Recipe>>` (`rl` with `rg`), `lab: Option<Vec<String>>` (`li`).
   `Craft { ingredients: Vec<Part>, products: Vec<Part>, seconds: f64 }`, read with `rdet`'s part reader. A `Recipe` of `rl` has the name and `rg`'s group, group order and order; `rg`'s third field ("subgroup order, space, subgroup") goes whole into `subgroup` and `subgroup_order`; no parts, energy 0. `rl` and `rg` of unequal length: `recipes` None.
2. `recipes` and `lab` come only now and then: `World` keeps the last ones of the same unit in the new `screen` when a `gui` lacks them, and sorts `recipes` as `rdet`'s (the sorting factored out).
3. `Role` gets `Input`, `Output`, `Fuel`, `Burnt`, `Modules` (names `input`, `output`, `fuel`, `burnt`, `modules`). They are for the wire only: where the client matches on roles (`Slots::get`, `other_role`, `click`, tooltips, `script_window`) they give an empty list, None or 0. `Command::SetRecipe { unit: u64, recipe: Option<String> }`: `{"t":"set_recipe","u":..,"recipe":""}` for None; as reliable as `Move`.
4. `ServerMsg::Research { current: Option<String>, progress: u32 }` from `rs` (`cur`, `""` is None; `pr` thousandths). `World::research: Option<(String, u32)>`, cleared by `welcome`.
5. `GuiDb`: `bars: HashMap<String, BarStyle>` from every `progressbar_style`, parents followed as `buttons` are: `BarStyle { background: Look, bar: Look, colour: [f32; 4], filled_font_colour: [f32; 4] }`.
   A `progressbar_style` without a `parent` inherits `progressbar` (`merged` gets that arm). A bar's colours are read with a missing r, g or b as 0 (a value over 1: all are of 255); no `filled_font_color` is black. `technologies: HashMap<String, Technology>`: `Technology { icon: Vec<Layer>, packs: Vec<String> }` from the dump's `technology` (`icons`/`icon`, whole icon one tile at scale 1 as items'; `unit.ingredients`' names, empty without `unit`). `fluid_icons` from `fluid`, as items'. `resource_icons`: every `resource`'s icon, as items'. `empty_fuel: Option<Layer>`: `burner-usage` `fuel`'s `empty_slot_sprite`, read as a sprite.
6. `Words` gets `technologies` and `technology(name)`: the kind `technology` in `ensure_words`; a cached file without the key is made again once, as for `entity`.
Tests for each; the dump test (skipped without a dump) checks the four bar styles, `red_slot_button`, `yellow_slot_button`, `slot_sized_button`, `lab_research_info_button`, the sprites `change_recipe`, `empty_module_slot`, `empty_fuel`, and `automation-2`'s two packs.

## MA2: the window's layout and drawing (`app`)

1. New module `app/src/machine.rs`, pure but for drawing: `Kind::of(prototype type, &GuiState)`, and `Machine::new(&GuiState, …)`, which makes from a screen the list of rows and cells. A cell: its rectangle, its `slot: Option<(Role, u32)>` (None for a fluid), its `want: Option<Want>` (item or fluid, amount for one craft), and its fluid amount.
2. **One list of slots.** The hand and the clicks know one list, `Role::Chest`. A machine's list is its `input`, `output`, `fuel`, `burnt` and `modules` slots one after another. `Parts` (pure) turns a place in that list into the bridge's role and slot and back.
   `World` owns it: `screen_slots: Vec<Slot>`, built by one function from a `GuiState` whenever `screen` is set (a machine's joined list; a container's `chest`), and cleared with it. `slots_of(world)` and the drawing read it; `chest_frame` builds each event's list with the same function.
   **A screen has a window** when its prototype's type (`world.entity_protos`) is one of this brief's, even with no slot at all (an assembling-machine-1 without a recipe), or it is a container with a `chest` role. `chest_frame` and `shown_chest` ask this, and `Session::gui`'s `has_chest` becomes `has_window`.
   `Parts::wire(Command) -> Command` changes `Role::Chest` in a `Move`'s `from`/`to` and a `Transfer`'s `from` to the real role and slot just before sending, in both places that send such commands: `window_slot`, and `chest_stack_home` (with the parts of `world.screen` before it is cleared). Everything before that (`touches`, `chest_slot_of`, `Pending`) sees `Role::Chest`. A real chest's commands are unchanged.
3. Which slot is an ingredient's: the n-th item ingredient (fluids not counted) is input slot n, the n-th item product output slot n. A furnace's and a lab's: slot n is cell n, and a furnace's cells are those of `craft` (none: one each). A fluid ingredient's amount is the first `fluids` entry of that name, a fluid product's the last.
   Input slots beyond the ingredients (none seen) are not shown.
4. **The bar between two screens:** `progress + rate * seconds since that gui`, only while the status is `working` and `rate` is there, wrapping at 1000. `now` is passed in. It redraws the window only when the shown percent or the filled width in whole pixels changes.
5. `chest::Window` draws both: the shared upper part stays, the lower part is the chest's slots or `machine`'s rows. No copies of the frame, preview, slot or label code; what `inventory::slot_cell` lacks (a look given from outside, a faint icon, a fluid) is a parameter.
Empty module and fuel pictures: `fit(picture, ICON)` at alpha 0.25 (measured).
Tests: a crafter with `slots: []` has a window; every place named above for the machines of the table with their real data; red, yellow and faint by the rules; `Parts` both ways; the bar's wrap, stop and missing `rate`; a drill without a target.

## MA3: opening and clicks

1. `open_chest` takes the machine types too; all of `Session` (waiting, closing, silence, E, Escape) stays. A click in the hand with a buildable item opens nothing, as with chests. Log: `window: machine NAME open`, `window: machine closed`.
2. The table of clicks: `SlotsView::accepts: Option<&[Accept]>` (None for a chest), one per joined slot, made by `Machine`: `enum Accept { Any, Nothing, Only(String), Module }`. `Nothing` for `output` and `burnt`, `Only` for a crafter's `input` (that ingredient) and a lab's (that pack), `Module` for `modules` (room for one, whatever the stack size), `Any` for the rest: there the bridge decides. When the bridge refuses, nothing answers and the hand stays (the present 1 s rule).
3. More than one module held on another module: two commands. `Click` gets `then: Option<Command>`, sent right after `send`: `Transfer` `Stack` of the cell, then `Move` of one from the hand's slot. `touches` and `chest_slot_of` go by `then` when it is there. `Pending` gets `want_item: Option<String>`: with it, a `gui` answers only when the named cell holds that item, and a `slots` message only once such a `gui` has come or comes with it (the first command's `slots` must not count the module twice). The hand keeps the rest.
4. **A running machine's slots change by themselves**, so for a machine (chests stay as they are):
   - A hand's stack from a machine stays on its own slot while that slot holds the item, with `n` cut to what is there. When it holds none, the hand empties. It never moves to another slot or role.
   - A `Move` from the character into a machine waits for `slots` only (`chest_before` None): what was put may be used up before the next `gui`.
5. The button: `Hit::Recipe`; when the hand has a stack of the machine's it goes home first as at a closing (`chest_stack_home`), then `SetRecipe { recipe: None }`. No drawing in advance: the chooser comes with the next `gui`.
Tests: every row of the table, a refused put, taking a product while more is made (the hand keeps its count), a stack in the hand whose machine used part of it, then all of it, with the same item in the character's slots; a module put into an idle machine; one ore put into a furnace that takes it at once; closing with a fuel stack in the hand sends `from: fuel`; MA3.3's messages in every order.

## MA4: the chooser

1. Shown when the open screen is a `crafter`, `recipe` is None, not `fixed`, and `recipes` is there (until then nothing is shown and the mouse is still taken). It uses `crafting::pages`, `Panel`, `Grid` and the crafting panel's drawing with the counts and "missing" looks off; its `Panel` starts anew for each opening.
2. Its recipe box: the recipe of `world.recipes` by that name when there, else a box with only the title.
3. It is part of the same session: a chooser counts as an open window everywhere (`window_covers`, the wheel, tooltips, E, Escape).
Tests: an assembling-machine-1 with `slots: []` opens the chooser and stays open across the button; its places (704, 186, 448, 548 at 1856 x 1016 with a bar of 96), a click sets the recipe, right click nothing, tabs, `fixed`.

## MA5: script and cases

1. Script steps `{"machine": [ROLE, N]}` (the mouse over slot N of that role), `{"recipe": NAME}` (in the chooser, opening its tab; in the character's window as now), `{"change_recipe": true}`; an error in the log when it isn't there.
2. State: `expect.machine: [dx, dy]` says where the machine is, sent as `machine` when `expect` has `machine_slots` or `machine_recipe`. The reply has `machine_slots`: `{role: {"N": [NAME, COUNT]}}` for `input`, `output`, `fuel`, `burnt`, `modules` (the roles the machine has), and `machine_recipe` (`""` for none). A `place` entry's `insert` and `recipe` are there already.
3. Cases, none with power (no machine runs, so the counts stand) but for the furnace: choose a recipe and put ingredients in by hand; Shift + left into it; a wrong item on an ingredient does nothing; change the recipe and get everything back; modules one by one and out with Ctrl; Ctrl + left on an empty slot of the character feeds a furnace, which then makes plates (at least one, in the output); take a product stack; lab packs; fuel into a boiler, then swapped with wood; Escape in the chooser leaves no recipe; a stack taken from the machine is in the inventory after E.

Checks for each: fmt, clippy, all tests; from MA2 on also `cargo build --release`; MA5 `auto.py --self-test`. No Factorio run by the coder. One commit for each part.
