# Dragging out an area: copy, cut, paste, deconstruct (phase 4, step 4a)

Parts, one commit each, on `auto/area-tools` (from `auto/alt-mode`): AT0 in the bridge; in the client, one after the other, AT1a (keys, wire, rules), AT1b (wiring), AT2a (border, boxes, icon), AT1c and AT1d (fixes, floors), AT2b (the held copy), AT3 (cases). AT0 and AT1a may run side by side.

Not here: blueprints and planners as items, their windows and filters, books, the library, the upgrade planner, the shortcut bar (steps 4b to 4d); Shift+drag with the copy tool (it opens the blueprint window); the item counts under the cursor during a drag; floors in the held copy's picture; wires, supply areas and inserter marks of the held copy; the message for a copy that can't be flipped; the red marks and "is in the way" texts of single tiles in a held copy; areas in the map view; the two-tile grid of a copy with rails (its picture may stand a tile beside where the game puts it), and rails mirrored in that picture.

## Measured

In the game without mods, hidden, at zoom 2.

**The tools.** Ctrl+C (`copy`) puts the copy tool in the hand, Ctrl+X (`cut`) the cut tool, Alt+D (`give-deconstruction-planner`) a deconstruction planner. The hand's item goes back first. The D of Alt+D doesn't walk: a movement key whose press was a shortcut's moves nothing until pressed anew; with a modifier that makes no shortcut it walks (Ctrl+D, Shift+D, Alt+S do). Q empties the hand again.

| tool | drag with | does | border | boxes |
|---|---|---|---|---|
| copy | left | copies; the copy is then in the hand | `select.border_color` of `copy-paste-tool`, white | `copy`, green |
| cut | left | the same, and marks what was copied for deconstruction | the same of `cut-paste-tool` | `copy` |
| deconstruct | left | marks | `select.border_color` of `deconstruction-planner`, red | `not_allowed`, orange-red |
| deconstruct | Shift+left | takes marks off | its `alt_select.border_color`, orange | `not_allowed` |

- The right button does nothing with the copy tool.
- **What is inside:** everything whose selection box overlaps the area; the collision box doesn't matter (a chest from 0.05 tiles in, an assembling machine from 0.1). A press and release on one spot takes the entity under the cursor.
- **Nothing inside:** the copy tool stays in the hand, and Ctrl+V still brings the copy from before. The deconstruction planner stays in the hand always, for the next area.
- Copying and cutting take the own buildings, ghosts and rails, and leave trees, rocks, cars and wagons alone: a cut marks none of those. Deconstructing takes trees, rocks and wagons too, but not cars (a spidertron wasn't tried). Floors are copied only when the area has no building.
- A ghost inside a deconstructed area is gone at once.
- **During the drag** each entity inside has its box; the area has a thin border, one screen pixel at scale 1.

**The copy in the hand:**
- It stays in the hand after a paste. Q empties the hand; Ctrl+V (`paste`) brings the last copy back.
- **Where:** the middle of the copied footprints is at the cursor, on each axis by itself: with an odd number of tiles across at the middle of the cursor's tile, with an even number at the nearest tile corner.
- R turns it a quarter round its middle, each building with it. A building without a direction (chest, pole, lab: `supports_direction` false) stays facing north, its place turns.
- **H and V** flip it: places and directions are reflected, and what has `use_mirroring` (chemical plant, refinery, drills, inserters; not assembling machines and furnaces of the base game) is mirrored as well. A storage tank with `two_direction_only` swaps facing north and east instead.
- A blueprint stores steam engines and storage tanks with direction 0 or 4 only: given 8 or 12, `set_blueprint_entities` keeps 0 or 4. A script's `create_blueprint` copies floor ghosts as tiles, at their map places.
- **The bridge's paste** (`build_blueprint` from a script) lands exactly where `snap` (AT1a) puts the middle: checked for odd and even sizes on both axes in all four directions.
- **Floor ghosts** alone in the area are copied as floor, and a cut takes them away. With a building in the area neither happens.
- **Boxes on floor during a drag** (measured with three floor ghosts, three laid tiles and a chest): without the chest, copy and deconstruct draw one on each laid tile and each ghost, one tile large. With the chest, copy has one on the chest only; deconstruct has them on the chest and the ghosts, not on the laid floor, and on release takes just those.
- **Left click** pastes when nothing is in the way; one building in the way and nothing at all is pasted. **Shift+click** pastes what fits and marks trees and rocks in the way for deconstruction. **Ctrl+Shift+click** marks buildings in the way as well.
- **Held down,** the button pastes again at every new spot: a chest moved over five tiles made six ghosts.
- **Colours,** each building by itself: green (`build_preview_tints.entity.buildable`) where it can go, red (`not_buildable`) where it can't, blue (`ignorable`) where the same building or its ghost already stands the same way. Never the too-far colour: a ghost can be placed anywhere.
- Blue doesn't ask for the mirroring: a flipped chemical plant over the same one unflipped is blue. An underground's entrance over an exit facing the same way is red. A tank and a steam engine turned half round over themselves are blue (`two_direction_only`), a quarter round red.
- The copy's pipes join each other and the pipes round them, its walls join each other.
- A copy over its own original turned a quarter: inserter, belt, tank and steam engine are red (the held item of a steam engine is green there). A chemical plant without a recipe is blue: its direction means nothing yet (not built: the client doesn't know a copy's recipes).
- A copy's pipe joins the copy's underground pipe beside it.
- With a train stop in the copy, H does nothing but say "Blueprint with Train stop cannot be flipped."
- The game also draws the inserters' arrows and the brackets on what they reach for (see "Not here").

## AT0: the bridge

Everything is there but these. Clients that don't use the new fields get and do what they did. Checked in the game: a script's `create_blueprint` takes cars even with `include_trains` false; its mapping has ghosts as their `entity-ghost`; `order_deconstruction` on a ghost removes it; `LuaTile.order_deconstruction(force)` returns the `deconstructible-tile-proxy`; `set_blueprint_entities` keeps the wires and numbers the list anew; `is_blueprint_setup` is false once the list is empty; `deconstruct_area` leaves cars alone.

1. **`paste`** takes `bm` (0 normal, 1 forced, 2 super-forced; without it forced as now) and `m` (1: flipped), as `blueprint` does. `planners.lua` already hands functions to `ui_actions` (`ui_actions.blueprint_stack = stack_at`): hand over `build_mode` and `mirrored` in the same way after their definitions. `M.paste` clears the mirrored stack after `history.place`; when `mirrored` gives nil it sends its reason as the message and stops. `build_mode` without `bm` gives forced already.
2. **Vehicles.** Without `bp`: `create_blueprint` with `include_trains` false, its mapping kept; then every entity whose prototype type is in `history.VEHICLES` is dropped from the list, which is written back dense with `set_blueprint_entities`, and only then the test for an empty copy. Only when something was dropped is it written back. An area with a car and floor alone copies nothing: accepted. With `bp` nothing changes.
3. **`clip`:** an entry of `l` gets a fifth element, an object, left out when empty: `q` the quality when not normal, `u` `"o"` for an underground belt's output end (the blueprint entity's `type` is `output`), `mr` 1 when it has `mirror`, `nd` 1 when the prototype's `supports_direction` is false. Two new fields: `s` `[w, h]`, the whole footprint in tiles, rounded to whole numbers, left out when nothing was copied; `tl` `[[tile name, x, y], ...]`, left out without any, relative to the same middle in 1/256. A blueprint tile's `position` is its north-west corner, so its middle is half a tile further. With tiles alone the footprint is theirs, one tile each.
4. **`cut: 1`** marks what was copied and nothing else. `before` is the mapping's entities that are valid, not in `history.VEHICLES` and not marked already. Inside `tracker.deconstructing(surface, area, c.force, fn)` a ghost is destroyed (`destroy()`, without raising: `deconstructing` sends its `del`), anything else gets `order_deconstruction(c.force)`. Then `history.marks(c, before, false, false)`. With tiles alone each copied tile's `surface.get_tile(x, y).order_deconstruction(c.force)`; undo doesn't remember those (follow-up).
5. **The fake world** (`tests/fake_factorio.lua`): `create_blueprint` returns the mapping `{[entity_number] = entity}`, ghosts and cars included, never trees; with no entity in the area it keeps the player's floor tiles (`position` the corner); `get_blueprint_tiles` gives them, `is_blueprint_setup` is true with tiles alone; `F.stack_blueprint.build_blueprint` records `F.last_build_mode`; `LuaTile.order_deconstruction`. The present tests for cutting in `04_ui_logistics_space.py` keep passing.
6. **An empty copy** leaves the clipboard as it was: the copy is made in another stack and put into the clipboard only when it has something.
7. **A large copy** doesn't fit one datagram: `clip` goes in parts of at most 1,000 rows (`l` first, then `tl`), all reliable and in order, each with `p` (from 1) and `n` when there is more than one; `s` is in the first.
8. `docs/PROTOCOL.md`, `tools/protocol.py` (it wants exactly four elements in `l` now), and tests in a new `tests/world/25_area_tools.py`: each `bm` arrives as the right build mode, none as forced; a flipped paste; `s` for one building, two side by side, and one turned east whose sides differ; tiles alone; a rare building, an underground's exit, a mirrored machine, a chest's `nd`; a car of the player is neither in `l` nor marked by a cut; a tree in a cut area is unmarked; undoing a cut takes its marks off and leaves one that was there before; an empty copy, then `paste`, pastes the copy from before; 2,500 rows come in three parts.

### AT0, second commit: after the review

1. **A cut of floor alone** also destroys the own force's `tile-ghost` entities at the copied tiles' places, inside `deconstructing`, so their `del`s go out. The fake's `create_blueprint` copies floor ghosts when the area has no building.
2. **`mirrored`** toggles `mirror` where the prototype's `use_mirroring` is true (read by type: crafting machines, mining drills, inserters), no longer by the two types. An inserter with its own pickup or drop place keeps what is done now: those are reflected and `mirror` stays. A storage tank with `two_direction_only` swaps 0 and 4 in place of the reflected direction. This holds for `blueprint` with `m` too.
3. **`clip`** goes by `send_reliable_priority`, all parts. A part also ends before 30,000 bytes of names are in it.
4. **The mock server's** `clip` has `s`.
5. **Tests:** the fake's `build_blueprint` puts the middle of the footprints where the game does (odd: the middle of the tile, even: the nearest corner, for the size as turned), and tests in the older files that had its half tile in them are corrected. For one building, two, a 2 by 3 and a mixed copy, in four directions, flipped and not: each ghost stands at the paste's place plus its `clip` offset, turned as AT1a's `turned` says. A cut of floor marks the floor, of floor ghosts removes them, and beside a building does neither. A flipped drill and chemical plant are mirrored, an assembling machine isn't; a flipped tank swaps. `clip`'s ids are checked by the names in the session's own `protos`, not by `nd`.

### AT0, third commit: after the second review

All parts of `clip` stay in the priority queue: a 200 by 200 floor holds the rest up for 7 ticks, accepted.

1. **`clip`'s byte bound** counts whole rows: for each entity row the length of its quality name plus 60, for each tile row the length of its name plus 30. A part stays under 30,000 by that count. Test: 1,000 buildings of a quality with a 30-letter name give parts whose encoded length is under 60,000; a floor with a 40-letter name ends its parts before 1,000 rows.
2. **A tank with `two_direction_only`** swaps by `direction % 8` (0 gives 4, 4 gives 0), so one stored at 8 or 12 flips too. The comment there says what the code does with a generator: its direction is reflected as any other's.
3. **A cut of floor** builds its table of places only when the ghost search found a `tile-ghost`.
4. **Tests that fail when the rule is taken out:** a flipped generator with `two_direction_only` (add one to the fake world) doesn't swap 0 and 4 as a tank does; an inserter without its own places gets `mirror`, one with them has the places reflected and keeps `mirror`; `clip` goes through `send_reliable_priority`; the four-directions grid compares directions as well, and its flipped cases use a copy that isn't the same mirrored. For each, take the rule out once on a scratch copy and see the test fail.

## AT1a: keys, wire and rules in the client

1. **Controls** `Copy` ("copy", Ctrl+C), `Cut` ("cut", Ctrl+X), `Paste` ("paste", Ctrl+V) and `Deconstruct` ("give-deconstruction-planner", Alt+D) in `keybinds.rs`: `Control::ALL` and `DEFAULTS` grow by four, in the same order.
2. **Commands** in the protocol crate, positions in tiles, sent in 1/256 as elsewhere: `Copy { area: [f64; 4], cut: bool }` → `copy` `x1 y1 x2 y2 cut bp:0`; `Paste { at: [f64; 2], dir: u8, mirror: bool, mode: u8 }` → `paste` `x y d bm`, `m: 1` only when mirrored; `Decon { area: [f64; 4], cancel: bool }` → `decon` `i:0 x1 y1 x2 y2 cancel`. Both corners are rounded to 1/256; where that leaves no width or height, 1/256 is added to `x2` or `y2`. They go where the other one-time commands are listed (not sent again after a new session).
3. **`ServerMsg::Clip(Clip)`** in `messages.rs`: `Clip { entities: Vec<ClipEntity>, tiles: Vec<ClipTile>, size: [u32; 2] }`, `ClipEntity { proto: u32, x: i64, y: i64, dir: u8, quality: Option<String>, exit: bool, mirror: bool, no_dir: bool }`, `ClipTile { name: String, x: i64, y: i64 }`. Missing fields are empty, false or 0. An entry that can't be read is left out, the rest is kept. `part` and `parts` from `p` and `n` (1 and 1 without).
4. **`BuildProto`** gets `player_made` (the flag `player-creation`) and `minable` (it has `minable`); the literals in the tests get them too.
5. **A new module `area.rs`,** pure, no drawing, no network:
   - `enum Tool { Copy, Cut, Deconstruct }`; `enum Held { Tool(Tool), Clip }`.
   - `fn area(from: [f64; 2], to: [f64; 2]) -> [f64; 4]`: the corners in order.
   - `fn inside(sel: [f64; 4], area: [f64; 4]) -> bool`: `sel.x1 < area.x2 && sel.x2 > area.x1`, the same for y. So an area without a size, which is a click without a move, is inside a box that has the point strictly inside.
   - `fn takes(tool: Tool, kind: &str, player_made: bool, ghost: bool, minable: bool) -> bool`. Ghosts: always. Copy and cut: `player_made`, but not `car`, `spider-vehicle`, `locomotive`, `cargo-wagon`, `fluid-wagon`, `artillery-wagon`. Deconstruct: `minable`, but not `car`, `spider-vehicle`, `character`, `resource`, `item-entity`.
   - `fn snap(at: [f64; 2], size: [u32; 2]) -> [f64; 2]`: on each axis `floor + 0.5` for an odd size, `(v + 0.5).floor()` for an even one. `size` already turned (swapped for `dir` 4 and 12).
   - `fn turned(clip: &Clip, dir: u8, mirror: bool, mirrors: impl Fn(u32) -> bool) -> Vec<ClipEntity>`: first, if `mirror`: `x = -x`, `d = (16 - d) % 16`, and `mirror` toggled where `mirrors(proto)` (`BuildProto::mirrors`); a tank with `chiral_half` swaps `d` 0 and 4 instead of reflecting it. Then `dir / 4` times `(x, y) -> (-y, x)` and `d = (d + dir) % 16`. With `no_dir`, `d` stays 0.
   - `struct AreaHand { held: Option<Held>, drag: Option<AreaDrag>, clip: Option<Clip>, dir: u8, mirror: bool, pasting: Option<Pasting> }`, `AreaDrag { from: [f64; 2], cancel: bool }`, `Pasting { mode: u8, last: [f64; 2] }`, with:
     - `take(tool)`: held; the drag dropped. `take_clip()`: held when there is a copy, else nothing; `dir` and `mirror` stay as they were.
     - `answer(clip)`: with entities or tiles it is kept, `dir` 0 and no mirror; it is held only while a copy or cut tool is and no drag is going on. An empty one changes nothing. Parts are gathered first: part 1 begins anew, a part out of order drops what was gathered.
     - `press(at, mode: BuildMode) -> Option<Command>`: a tool begins a drag: every tool with a plain press, Shift only with the deconstruction tool (`cancel`), Ctrl+Shift with none. The copy pastes at `snap` with mode 0, 1 or 2 and keeps `pasting`.
     - `moved(at) -> Option<Command>`: while `pasting`, a paste when the snapped spot differs from `last`, in the mode of the press.
     - `release(at) -> Option<Command>`: the drag's command, once; ends `pasting`.
     - `cancel_drag()`; `put_away()`: nothing held, no drag, the copy kept for Ctrl+V.
     - `rotate(reverse)`: `dir + 4` or `dir + 12`, mod 16. `flip(vertical)`: `mirror = !mirror`, and `dir = (16 - dir) % 16`, vertical `(24 - dir) % 16`. Both only with the copy held; they say whether they did something.
6. **Tests:** each function at its edges (sizes odd and even at 0.4 and 0.6 of a tile, negative places, a box that only touches, a point); a copy of three turned four times and flipped twice is itself; a flip east-west of a turned copy equals mirroring the turned places; a drag gives one command and a second release none; a held paste over three tiles gives three; a tool taken in mid-drag drops the drag; an empty answer keeps the tool; a late answer after `put_away` is kept, not held; the JSON of each command; `clip` read with and without the new fields.

## AT1b: wiring

1. `Game.area: AreaHand`; `ServerMsg::Clip` goes to `answer`.
2. **Keys** (in the place of the clear and pipette keys, so not while spectating, dead, in the map view or typing in a field): Copy, Cut and Deconstruct take their tool, Paste the copy. Taking one also does `hand.clear()` and cancels a waiting click (`cancel_hand_wait`). The clear and pipette keys with something of this held only put it away. Rotate and flip go to it first. Escape in a drag drops the drag; without a drag it does what it did.
3. **The item wins:** after the keys and once a frame, an item in the hand means `put_away()`. Dying, spectating and the map view put it away too. Losing the window's focus drops the drag and `pasting`.
4. **Presses:** while something is held, `App::input`, after the windows and the quickbar and before `open_chest`, gives Build, BuildGhost and SuperForcedBuild to `press` and their release to `release`, and returns; mining, opening, fast transfer, copying and pasting settings and building aren't reached. A release counts whatever the modifiers are by then, also over a window. Mind that Shift + left is also `PasteSettings`.
5. **Each frame** `moved` with the cursor's place in the world, also while walking. `game.hovered` and the item preview are None while something is held.
6. **Walking:** a movement key whose press was Copy, Cut, Paste or Deconstruct doesn't walk until it is pressed anew.
7. **A new session** forgets the copy (its prototype ids are the old session's).
8. **The log** has a line for each command, as the other actions do.
9. **Tests** where the code can be called without a window; the rest is covered by AT3's cases.

## AT2a: border, boxes, icon

1. **From the dump,** beside the other cursor data in the assets crate: the border colours `copy-paste-tool` / `copy-paste-tool` and `cut-paste-tool` (`select.border_color`), `deconstruction-item` / `deconstruction-planner` (`select` and `alt_select`); a colour with any number over 1 is out of 255. The cursor box `copy` as `cursor_copy`, beside `cursor_not_allowed`. Missing data: white, and no boxes.
2. **The border:** `area::border(rect: [f64; 4], width: f64) -> [[f64; 4]; 4]`, in screen pixels, `width` one times the interface's scale; drawn with `Ui::fill` over the world and under the windows, only during a drag.
3. **The boxes:** during a drag, `BoxKind::Copy` for copy and cut, `BoxKind::NotAllowed` for deconstruct, round the selection box of each thing `takes` and `inside` agree on: the entities and ghosts of the chunks in view, and for the deconstruction tool the rolling stock drawn last frame when the client has their places, as picking has the cars'. `area::boxes(...) -> Vec<[f64; 4]>` finds them and has the tests. `sub` is `4 * i`; beyond 10,000 boxes the rest is left out.
4. **The icon** of the tool's item by the cursor, where the hand's item is drawn; none with the copy held.
5. **Tests:** colours in both ways of writing; the border's four edges; a tree has no box with the copy tool and one with the deconstruction tool; a ghost has one with each; a building outside none.

## AT1c: fixes after the review of AT1b and AT2a

One commit, before AT1d. Files: `area.rs`, `game.rs`, `main.rs`, and the file `Shortcuts` is in (app crate).

1. **`stops_at_tool`** is `WORLD_CONTROLS.any(pressed) && !PASS.any(pressed)` for keys and the wheel, and `!PASS.any(pressed)` for a mouse button. `PASS`: `Copy`, `Cut`, `Paste`, `Deconstruct`, `ClearCursor`, `Pipette`, `Rotate`, `ReverseRotate`, `FlipHorizontal`, `FlipVertical`, `QuickBar(1..=10)`, `MoveUp`, `MoveDown`, `MoveLeft`, `MoveRight`, `ShootEnemy`, `ShootSelected`, `NextWeapon`, `ZoomIn`, `ZoomOut`. `PickItems` leaves `WORLD_CONTROLS`: F picks up with a tool in the hand, and the test at "picking up" now expects false. Tests with `[controls]\nrotate=mouse-button-4` and, separately, `clear-cursor=mouse-button-4`: `Input::Mouse(MouseButton::Back)` is not stopped. A middle press and Alt + right are stopped.
2. **`Shortcuts::pressed`** with a press that is no shortcut frees the key, also without a release before it. `Shortcuts::clear()` frees all, called in `WindowEvent::Focused(false)`. Test without `let_go`.
3. **The border** is worked out with the camera the scene is drawn with. `let mut ui_changed = false;` before the `if let Some(ui)` block, which ends with `ui_changed = changed;` in place of the `area_border.update` call and the `if changed { ... set_ui }`. After the `follow_now` block and before `game.scene`: set `game.area.corner` (its line at the top goes), work out `border`, then in `if let Some(ui) = self.ui.as_mut()` do `ui_changed |= self.area_border.update(...)` and, if `ui_changed`, the same joining of quads and `set_ui`.
4. **An item in the hand** puts the tool away right after the keys as well, not only once a frame. A `Surface` message drops the drag and the held paste; the copy stays.
5. **`drag_boxes`:** `fn drag_things<'w>(world: &'w World, building: &BuildDb, cars: &[DrawnCar], area: [f64; 4]) -> Vec<Thing<'w>>`: the entities and ghosts of every chunk from one before to one after the chunks the area touches (no longer the view's; walk the loaded chunks instead when there are fewer), then the drawn vehicles. Tested with a building, an entity ghost, a tree and a wagon in the area: copy gives 2 boxes (building, ghost), deconstruct 4.

## AT1d: boxes round floors

One commit, after AT1c. Files: `assets/src/building.rs`, `area.rs`, `game.rs`. One tile each, in the tool's own picture; a tile is inside by `inside` with its own square.

1. **From the dump:** `BuildDb.floors: HashMap<String, bool>`, filled in the `tile` loop of `BuildDb::from_dump`: each tile whose prototype has `minable`; the value is false only with `can_be_part_of_blueprint: false`.
2. **A tile ghost** is an entity whose prototype kind is `tile-ghost` (`e.ghost` is None for it). `drag_things` never makes a `Thing` of it, so it has no entity box and doesn't count as an entity in the area. It goes into the floor list with `ghost: true`, its tile `(e.x.div_euclid(256), e.y.div_euclid(256))`.
3. **In `area.rs`:** `pub struct Floor { pub tile: [i64; 2], pub ghost: bool, pub minable: bool, pub in_blueprint: bool }` (a ghost has the last two true) and `pub fn floor_boxes(tool: Tool, area: [f64; 4], floors: &[Floor], entity_taken: bool) -> Vec<[f64; 4]>`:
   - copy and cut: floors and ghosts that are `in_blueprint` and `minable`, none at all when `entity_taken`;
   - deconstruct: ghosts always; `minable` floors only when not `entity_taken`.
4. **`drag_boxes`:** `entity_taken` is `!boxes(tool, area, &things).is_empty()`. Floors come from the tiles both in the area and in view, their names from `world.tile_protos`, laid tiles from the chunks' tiles and ghosts from the chunks' entities. The floor boxes follow the entity boxes; `MAX_BOXES` holds for all together.
5. **Tests:** floor alone, ghosts alone, both, both with an entity taken, each for copy and deconstruct; a floor that can't be mined has none; with a tree in the area the deconstruction tool leaves the laid floor out and the copy tool doesn't; the dump's `floors`.

## AT2b: the held copy

0. **First, in `area.rs`:** `pub struct Flips { pub mirrors: bool, pub chiral_half: bool }` (`Default`, `Clone`, `Copy`); `turned(clip, dir, mirror, flips: impl Fn(u32) -> Flips)`, the present calls updated and both `#[allow(dead_code)]` gone. In the flip, with `chiral_half`, `d = 4 - d % 8`; else `(16 - d) % 16`. Test: a chiral tank facing 0, flipped, faces 4; facing 4, faces 0; `turned(c, 8, true, ..)` of one facing 0 faces 12.

1. **The block in `game.rs` that draws the build preview** becomes a function for one entity, used by the item's preview and by each entity of the copy: joint looks, fluid mirror, belt frame, caps, `display_placed`, quality mark. `#[allow(clippy::too_many_arguments)] fn place_held_entity(g: &mut Graphics, world: &World, joints: &Joints, ghost_belts: &mut Belts, out: &mut Vec<(SortKey, SpriteInstance)>, ticks: f64, entity: &str, pos: [f64; 2], dir: u8, exit: bool, mirror: bool, look: PreviewLook, mark: Option<([f64; 4], &str, [f32; 4])>)`; `mark` is selection box, quality, tint. It reads the kind and `mirrors` from `g.db` and ANDs `mirror` with `mirrors`. The item's caller passes `self.hand.mirror` and keeps working out `kind` and `exit` for the gap and marks after the call. The underground gap and its boxes, inserter marks, collision marks, ghost boxes and supply areas stay with the caller, for an item only. **An item's preview must not change by a pixel:** the client's `--hand` pictures of a belt, a pipe and a chemical plant are the same before and after (checked by the planner, not the coder).
2. **The copy.** `Game` gets `pub copy_at: Option<[f64; 2]>`; `main.rs` sets it beside `game.preview`: the cursor's place when the copy is held, the cursor is in the window, not over the interface and not in the map view, else None; None too in the `else` branch that clears the preview. `AreaHand::footprint` becomes `pub`. The spot is `snap(copy_at, footprint)`; an entity of `turned` is at `(spot * 256).round() + (e.x, e.y)`; one whose prototype the world or the `BuildDb` doesn't know is left out. First all go into `ghost_belts` by `fn add_copy_belts(belts: &mut Belts, world: &World, entities: &[ClipEntity], spot: [f64; 2])` (each by its kind, with `dir4(e.dir)`), then each is drawn, so they join each other and the world's. Quality marks follow the item preview's rule for Alt mode.
3. **The look** of each. `ignorable` is new in `PreviewTints`, read from `build_preview_tints.entity.ignorable` as its neighbours are, default `[0.4, 0.4, 1, 1]`. `fn stands(world: &World, proto: u32, x: i64, y: i64, dir: u8) -> bool`: an entity at exactly (x, y) facing `dir`, with `e.ghost.is_none() && e.proto == proto` or `e.ghost == Some(proto)`. `fn copy_look(stands: bool, verdict: Verdict, t: &PreviewTints) -> PreviewLook`: tint `ignorable` when it stands, else `buildable` for `Buildable` and `not_buildable` otherwise; `animated: true, marks: false, display: false`. The verdict is `placement::check(world, building, name, proto, pos, dir, None, None, quality)`.
4. **Tests:** the tint from a dump; `stands` and `copy_look` when the same building stands there, its ghost, nothing, and something else; two belts of a copy end to end, added by `add_copy_belts`, have no cap between them.

## AT2c: fixes after the pictures and the review of AT2b

Two commits: items 1 to 4, then 5 and 6.

1. **The border covers the screen.** `area::border` gives corners, `Ui::fill` takes `[x, y, width, height]`. `border` gives that form: top, bottom, left, right. Test: for a rectangle at 100, 200 to 400, 500 and width 1, the four pieces are 300 by 1, 300 by 1, 1 by 300 and 1 by 300, at the right corners; and `AreaBorder`'s quads are no thicker than the width (through `ui::quad`, without a renderer).
2. **`stands`** also asks: an underground belt's end (`e.belt_output == exit`); and for a prototype with `two_direction_only`, of any type, the directions are compared modulo 8. `BuildProto.two_directions: bool` is read from the dump beside `chiral_half`. Mirroring and quality are not asked. Tests for each.
3. **A flip is refused** when the copy holds one of the types the bridge refuses: `rail-signal`, `rail-chain-signal`, `train-stop`, `locomotive`, `cargo-wagon`, `fluid-wagon`, `artillery-wagon` (by prototype type; a list in `area.rs`). `AreaHand::flip` gets the closure that says so, changes nothing then, and still returns true, so that nothing behind it flips; one log line. Test.
4. **Pipes and walls of a copy.** A pipe or heat pipe of the copy is joined to the world's as `held_joined` does now and to the copy's own: the ends of the copy's entities count by the same rules as a world entity's, but those of crafting machines (`assembling-machine`, `furnace`, `rocket-silo`) don't, as their use isn't known. A copy's walls and gates join each other, not the world's. The item's preview stays as it is. Tests: four pipes in a row (two ends, two middles), three walls in a row, one wall alone, a pipe beside a pipe of the world.
5. **Cost.** Now each entity of the copy goes through every entity of nine chunks: 500 in the hand over a sparse base take 58 ms a frame. Instead, once a frame, an index of the entities (with ghosts) near the copy: `placement::Nearby`, built from the chunks the copy's whole box touches and one more on each side, by cells of 4 tiles, each entity in every cell its placed collision box touches (a cliff: the bounds of its turned box; without build data: left out). `entity_obstacles` takes its entities from an iterator; `placement::check` keeps what it does and says, and `placement::check_near(&Nearby, ...)` does the same from the index. An entity met twice does no harm, as only "blocked or not" is asked. `stands` asks the index too. The ends that pipes join to are collected once for the copy, not once for each pipe. Entities of the copy whose drawn place is well out of view (more than 16 tiles) are neither checked nor drawn, but still count for joins.
   Test: over a mixed world (buildings, ghosts, a cliff, a building across a chunk's edge, one across a cell's edge) `check_near` and `check` agree at every spot of a grid for a small and a large building.
6. **Timing,** measured in release by an ignored test and reported: 500 and 3,000 in the hand over 0, 100 and 1,000 entities a chunk. Aim: 3,000 over 1,000 a chunk in under 15 ms, 500 over 100 in under 2 ms. When that isn't reached, say where the time goes rather than add a cache.

### AT2c, third commit: after its review

1. **Joins:** for the copy's own entities every fluid connection that isn't underground counts, but those of crafting machines; whether it is in use (`fluid_open`, `fluid_joined`) is asked of the world's entities only. The item's preview stays as it is. Test: a pipe beside a pipe-to-ground, beside a tank's connection, and beside an assembling machine's place for one (no join).
2. **The same building at the same spot facing another way** is red in a copy (`not_buildable`), directions compared as `stands` does. The item's preview keeps its green. Test: an inserter and a steam engine turned a quarter, a tank turned half round (blue).
3. **Rails** of a flipped copy take the bridge's directions (`RAIL_MIRROR` in `planners.lua`, by type): `straight-rail` (16 - d) % 8, `half-diagonal-rail` (18 - d) % 8, `curved-rail-a` and `curved-rail-b` (18 - d) % 16, the elevated ones as theirs. `Flips` says which. Test for each.
4. The log line of a refused flip names signals too.

## AT3: cases

Written after AT2b, when the client can be run: the lines with their places and expected values are added here then. To cover: copy and paste of a machine, an inserter and a chest; one building in the way, with a click and with Shift; a turned copy; a paste dragged along five tiles; Q, Ctrl+V and a click; a cut; deconstructing and taking the marks off; a click without a drag, then a paste; floor alone; Ctrl+Z after a paste. In the capture mod's `state()`, `ghost` becomes true for `tile-ghost` as well (`ghost_name`); `marked` is there already.
