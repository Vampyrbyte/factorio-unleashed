# The quality of buildings in the world (phase 4, step 3k)

Six parts, one after the other, one commit each: QW0 in the bridge, then in the client QW1 (data, Q, placing), QW2 (poles), QW3a (the Alt key), QW3b (the marks) and QW3c (cases), all on `auto/quality-world` (from `auto/quality-picker`). Builds on `quality-stacks.md`, `quality-picker.md`, `held-shapes.md` and `wires.md`; every rule there holds unless this brief says otherwise.

Not here: the rest of Alt mode (recipe, module, filter and ammo icons), a box with a building's figures (the client has none yet), vehicles' and trains' quality (marks, Q), marks on held rails and floors, a replaced ghost's settings, undo of a ghost replaced by one of another quality, a belt drag over belts of another quality in the drag's own direction (as over another tier: only the press replaces).

## Measured

In the game with Space Age, hidden, zoom 1 and 2, buildings of every quality.

**Q** (pipette) takes the item in exactly the building's quality, also from a ghost. With none of that quality in the inventory nothing is taken, even when other qualities are there.

**Building over the same building in another quality.** It acts as another tier of the building would:

| there | held, another quality | result |
|---|---|---|
| a machine, inserter, chest | same place, any direction | replaced; recipe kept, the old one goes to the inventory |
| a belt | any direction | replaced, in the held direction |
| a splitter | same or opposite direction | replaced; across: refused |
| an underground entrance | same direction | replaced; else refused |
| an underground exit | opposite direction | replaced; else refused |
| a ghost | any quality | built (the ghost goes); in reach as always |

- The preview is green where it is replaced, red where it is refused. Over a building of the same quality and direction it is red, as now.
- **With Shift** over the building: it is marked for upgrade to the held quality, and turned to the held direction if it can turn (undergrounds aren't turned). Nothing is taken from the inventory. Shift over a building of the same quality does nothing new.
- **With Shift over a ghost** of the same building in another quality: the ghost becomes one of the held quality.

**The script API.** For the same building in another quality `can_fast_replace` (it has no quality parameter) and `can_place_entity` answer false when the direction is the same, though `create_entity` with `fast_replace = true` and the quality then replaces it. It gives nil, and leaves the old one, where the table says refused. `order_upgrade` to the same prototype in another quality answers true in every direction, also a second time.

**Poles.** The reach of the wires and the supply area grow with the pole's quality (medium pole: normal 9 and 3.5, uncommon 11 and 4.5, rare 13 and 5.5, legendary 19 and 8.5). The areas drawn with a pole in the hand are each pole's own; the held pole's is that of the held quality.

**Marks.**

- Only in Alt mode. Alt mode is switched when the Alt key is released, if nothing else was pressed or turned while it was held (Alt with the wheel changes the held quality and doesn't switch it).
- Every building and ghost whose quality draws a mark has it, whoever owns it, at every zoom. Its square has its bottom left corner on the bottom left corner of the selection box (the turned box of a turned building), and grows with the building: side `0.5 * s` tiles, where `s` is the prototype's `quality_indicator_scale`, or without one a third of the building's shorter side in tiles, at least 0.5 and at most 1. (3x3: 0.5 tiles; 2x2: 0.33; 1x1: 0.25; the small and medium poles, with 0.75: 0.375.)
- The picture is the quality's icon, filling the square. On a ghost it is as bright, a little whiter; on the held preview it has the preview's tint.

**The upgrade mark** is there with and without Alt: the utility sprite `upgrade_mark` with its own scale and shift, on the entity's position. In it the target's item icon, 0.5 tiles square, with its middle at the entity's position plus the sprite's shift. When the target's quality draws a mark, it is 0.3 tiles square, its bottom left corner 0.34 left of and 0.36 above the entity's position.

## QW0: the bridge

1. **Poles.** A new reliable message `pq`, sent once after `eprops` at the handshake: `l: [[proto id, quality, wire reach, supply area], ...]` for every electric pole in every quality that isn't hidden and isn't normal, from `get_max_wire_distance(quality)` and `get_supply_area_distance(quality)`, rounded as `eprops` rounds. Made once per load, as `eprops` is. Without such a quality the list is empty.
2. **The upgrade's quality.** An entity's `up` gets `uq` beside it: the target's quality (the second value of `get_upgrade_target`), when it isn't normal.
3. **A ghost build over the same building in another quality** (`build_ghost`: today it returns when `same_entity` finds one, and still does for the same quality). When the building is the character's force's and its quality isn't the one asked for:
   - a splitter that faces neither the asked direction nor its opposite is refused with the usual message;
   - when it is not yet marked for just that quality, `order_upgrade({target = {name, quality}, force})`; when that answers false, the usual refusal;
   - then, when its direction differs, `e.rotatable` is true and it isn't an underground belt: the direction is set and `tracker.rotated(e)` called. An already marked building still turns.
   `can_fast_replace` isn't asked.
4. **A ghost build over a ghost** of the same building in another quality (`ghost_at`): the early return is for the same quality only; otherwise it falls through to the normal creation, which destroys the ghosts under it after its checks have passed, so a refused build loses nothing.
5. **A real build** (`build_now`):
   - a ghost of the building is revived only when its quality is the one built; otherwise the build goes on, and the ghost goes as others under a build do;
   - when `same_entity` is there in another quality, the fast-replace branch is taken without asking `can_fast_replace`; when `create_entity` gives nil, the usual refusal, and nothing is taken or handed back.
6. **Undo:** the mark of point 3 is recorded as an upgrade planner's are: `history.unmarked(surface, area, true)` over the footprint before, `history.marks(c, before, true, false)` after (the `false` is needed). Only for a build that is recorded at all: `build_ghost` gets a last parameter `record`, `spot ~= nil`. The turn isn't recorded. A drag's marks are undone one by one: a known gap.
7. **The pole probe** (`pole_probe.lua`) takes an optional `q` and makes its probe in that quality when it is known, else as now.
8. **The fake** answers as the game does: `order_upgrade` keeps `target.quality`, `get_upgrade_target` gives two values, the poles' reaches grow with the quality, `can_fast_replace` ignores a quality and says false for the same name and direction, `create_entity` with `fast_replace` follows the table.
9. `docs/PROTOCOL.md`, `tools/protocol.py`, and a new `tests/world/23_quality_world.py`: `pq` for a rare pole, and empty without qualities; `uq` there for rare and absent for normal; Shift over the same building in another quality marks it and takes nothing, turns it when it can, twice does nothing more, over the same quality does nothing, over an enemy building nothing, across a splitter refused; a ghost replaced by one of another quality, and kept when the build is refused; a rare build over a normal building and over an uncommon ghost gives a rare one, takes one rare and hands back the normal one; undo and redo of the mark; the probe of a rare pole reaches further.

## QW1: data, Q and placing

1. `Entity.quality: Option<String>` from `extra.q` (None: normal), also on ghosts. `Entity.upgrade: Option<(u32, Option<String>)>` from `up` and `uq`.
2. **Q:** `Hand::pipette(entity, quality: Option<&str>, dir, mirror, db, slots)` looks for the building's items in that quality only; `target_entity` gives `Option<(String, u8, Option<String>)>`. A vehicle counts as normal. `Pipette::NoneHeld` carries an `ItemId`, and the log line writes it as other log lines write an item with a quality.
3. **Placing:** `check`, `blocked_tiles` and `Game::drag_spot` get a last parameter `quality: Option<&str>` (None: normal), the held item's. In `entity_obstacles` `alike` is the same name and the same quality. `masks_collide` keeps the name alone; everywhere else `alike` takes `same`'s place. `belt_replaces` gets `alike` instead of comparing the names, `replaces` applies to a building that isn't `alike`. So a building without a fast-replace group in another quality blocks, marked. An underground of another quality follows the rows for another name, which are the table's.
4. The build commands need no change: they carry the quality already.

## QW2: poles

1. `pq` is read as `ServerMsg::PoleQualities(Vec<PoleQuality>)`, `PoleQuality { proto: u32, quality: String, wire: f64, supply: f64 }`, into `World.pole_quality: HashMap<(u32, String), PoleReach>`, `PoleReach { wire: f64, supply: f64 }`, replaced each time it comes.
2. In `highlight.rs` or beside `World`: `pole_wire_reach(world, power: &PowerDb, name: &str, quality: Option<&str>) -> Option<f64>` and `pole_supply(..)` alike: `pole_quality` when it has the pair (the id by the name in `world.entity_protos`), else the build data's.
3. They are used for the areas drawn with a pole in the hand (each entity's own quality, the held one's by the hand), for `Game::pole_reach(entity, quality)`, and in `highlight::secondary` for the poles that power the hovered building.
4. `PoleDrag::start(at, reach, entity, quality: Option<&str>, ghost)` with a `quality()` getter: the drag starts afresh when the hand's quality changed, as when the entity changed.
5. `Command::PoleWires` gets `q`, sent only when it isn't normal.
6. A held pole over a pole of another quality shows its own area and wires, not the old one's: `spot_taken` counts a pole of the held quality only, and the one that would be replaced is left out of the areas and wires while the preview is there.

## QW3a: the Alt key

1. `Input::Alt` is either Alt key. `parse_binding` reads `ALT` alone as it, `LALT` and `RALT` as now. `describe` gives "ALT".
2. **`Control::ShowInfo`** ("show-info", default `ALT`), read from the running game's config like the others. It may be bound to another key.
3. `Game.alt_mode: bool`, off at the start. A small state of its own (`armed`), handled before anything else a key does (F10 and F11 count as other keys), before the dialogs, the quality wheel and the windows, and without looking at the modifiers' state: its key going down arms it, any other key, button or wheel notch disarms it, its key going up while armed switches Alt mode. Losing the focus disarms it, and synthetic key events don't count. While a text field has the keys, or spectating, nothing switches. It uses no event up: the others hear it as now. Log lines `alt mode on` and `alt mode off`.
4. The script step `{"tap": "show-info"}` sends `Input::Alt` down and up.

## QW3b: the marks

1. `BuildProto.quality_mark: f64`: the `s` above, from `quality_indicator_scale` or the tile size. `GraphicsDb.quality_marks: HashMap<String, Layer>`: the icon of every quality that draws a mark, read as `GuiDb` reads it. `GraphicsDb.upgrade_mark: Option<Layer>` through `cursor::utility_layer`, at the sprite's own scale and shift.
2. **The marks** in Alt mode, over the buildings, wires and ghosts, in the order of the entities. A ghost's is drawn as any other. A pure function gives the square from the selection box (`highlight::selection`) and `s`. The held preview's has the preview's tint and its turned selection box; none while there is no preview. Movers (vehicles, rolling stock) have none, also as the held preview. The preview's mark is drawn right after the preview's own sprites, in their pass, so that it lies over them.
3. **The upgrade mark**, with and without Alt, where the deconstruction mark is drawn, opaque. The target's icon is that of the first item that places it (`placed_by`); without one the arrow is drawn alone. For an entity at (0, 0): the icon covers x -0.25 to 0.25 and y -0.96875 to -0.46875, the quality's mark x -0.34 to -0.04 and y -0.66 to -0.36. An entity with both marks shows the deconstruction one alone.

## QW3c: the cases

1. **The capture mod:** a `place` entry may have `"quality": Q`. The state's entities have `"q"` when their quality isn't normal and `"up": "NAME"` or `"NAME (Q)"` when marked for upgrade. `auto.py` compares each of the two only when the expected entity names it (`"q": "normal"` expects none, `"up": ""` no mark), so present cases don't change. The self-test covers both ways.
2. **Cases** in `cases.json`, one line each, `"needs": "quality"`, `"status": "needs play test"`: Q on a rare machine takes the rare one; Q with only normal ones takes nothing; a rare machine over a normal one with a recipe; Shift with a rare machine over a normal one marks it; Shift over an uncommon ghost makes a rare one; a drag of rare medium poles spaced by their own reach; Alt shows the marks and hides them again (a picture and the log lines).

**Tests**, each in its part: the wire of every new field; Q in both cases; every row of the table of buildings, both ways round, and the same quality as before; the reach and area of a rare pole, of a normal one and without `pq`; the square for 1x1, 2x2, 3x3, 2x1 turned, and a prototype's own scale; the upgrade mark's three places, and without an item; Alt alone, with the wheel, with a click, with another key, with the focus lost, on a rebound key; `ALT`, `LALT` and `RALT` read.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/quality-picker` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no present case is changed. No Factorio runs by the coder. Each client part passes them by itself. Rules go by prototype fields and types and by the bridge's lists, never by a name; "normal" is the game API's own default and may be named.
