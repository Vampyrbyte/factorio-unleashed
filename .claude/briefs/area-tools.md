# Dragging out an area: copy, cut, paste, deconstruct (phase 4, step 4a)

Four parts, one after the other, one commit each, on `auto/area-tools` (from `auto/alt-mode`): AT0 in the bridge, then in the client AT1 (tools, keys, wire), AT2 (drawing), AT3 (cases).

Not here: blueprints and planners as items, their windows and filters, books, the library, the upgrade planner, the shortcut bar (steps 4b to 4d); Shift+drag with the copy tool (it opens the blueprint window); the item counts under the cursor during a drag; floors in the held copy's picture; wires and supply areas of the held copy; the red marks and "is in the way" texts of single tiles in a held copy; areas in the map view.

## Measured

In the game without mods, hidden, at zoom 2.

**The tools.** Ctrl+C (`copy`) puts the copy tool in the hand, Ctrl+X (`cut`) the cut tool, Alt+D (`give-deconstruction-planner`) a deconstruction planner. The hand's item goes back first. Q empties the hand again.

| tool | drag with | does | border | boxes |
|---|---|---|---|---|
| copy | left | copies; the copy is then in the hand | `select.border_color` of `copy-paste-tool`, white | `copy`, green |
| cut | left | the same, and marks what was copied for deconstruction | the same of `cut-paste-tool` | `copy` |
| deconstruct | left | marks | `select.border_color` of `deconstruction-planner`, red | `not_allowed`, orange-red |
| deconstruct | Shift+left | takes marks off | its `alt_select.border_color`, orange | `not_allowed` |

- The right button does nothing with the copy tool.
- **What is inside:** everything whose selection box overlaps the area; the collision box doesn't matter (a chest from 0.05 tiles in, an assembling machine from 0.1). A press and release on one spot takes the entity under the cursor.
- **Nothing inside:** the copy tool stays in the hand. The deconstruction planner stays in the hand always, for the next area.
- Copying and cutting take the own buildings, ghosts and rails, and leave trees, rocks, cars and wagons alone: a cut marks none of those. Deconstructing takes trees, rocks and wagons too, but not cars (a spidertron wasn't tried). Floors are copied only when the area has no building.
- A ghost inside a deconstructed area is gone at once.
- **During the drag** each entity inside has its box; the area has a thin border, one screen pixel at scale 1.

**The copy in the hand:**
- It stays in the hand after a paste. Q empties the hand; Ctrl+V (`paste`) brings the last copy back.
- **Where:** the middle of the copied footprints is at the cursor, on each axis by itself: with an odd number of tiles across at the middle of the cursor's tile, with an even number at the nearest tile corner.
- R turns it a quarter round its middle, each building with it.
- **Left click** pastes when nothing is in the way; one building in the way and nothing at all is pasted. **Shift+click** pastes what fits and marks trees and rocks in the way for deconstruction. **Ctrl+Shift+click** marks buildings in the way as well.
- **Held down,** the button pastes again at every new spot: a chest moved over five tiles made six ghosts.
- **Colours,** each building by itself: green (`build_preview_tints.entity.buildable`) where it can go, red (`not_buildable`) where it can't, blue (`ignorable`) where the same building or its ghost already stands the same way. Never the too-far colour: a ghost can be placed anywhere.

## AT0: the bridge

Everything is there but these. Clients that don't use the new fields get and do what they did.

1. **`paste`** takes `bm` (0 normal, 1 forced, 2 super-forced, as `blueprint` does; without it forced as now) and `m` (1: flipped, as `blueprint` does). Use `build_mode` and `mirrored` of `planners.lua`; make them reachable from `ui_actions.lua` without a copy and without a circular `require`.
2. **`clip`** has two more fields: `s`, `[w, h]`, the whole footprint in tiles (left out when nothing was copied), and `tl`, `[[tile name, x, y], ...]`, the copied floor tiles, positions as in `l` (left out without any). When there are only tiles, the footprint is theirs, and the middle too. A tile's footprint is the one tile round its middle.
3. Without `bp` the copy has no rolling stock and no cars (`include_trains` false, and any vehicle taken out of the setup).
4. An entry of `l` gets a fifth element, its quality, when it isn't normal.
5. `copy` with `cut: 1` marks **what was copied** and nothing else: the entities `create_blueprint` returns (a table by blueprint entity index), or with only floors the area's floor tiles. Remember the marks for undo as `decon` does (`history.marks`).
6. `docs/PROTOCOL.md`, `tools/protocol.py`, and tests in a new `tests/world/25_area_tools.py`: each `bm` arrives as the right build mode; a flipped paste; `s` for one building, for two side by side and for one turned east; tiles only; a rare building's quality; a cut leaves the tree alone, and undoing it takes the marks off; a `paste` without `bm` is forced.

## AT1: tools, keys and wire in the client

1. **Controls** `Copy` ("copy", Ctrl+C), `Cut` ("cut", Ctrl+X), `Paste` ("paste", Ctrl+V) and `Deconstruct` ("give-deconstruction-planner", Alt+D) in `keybinds.rs`, with the defaults of the other controls' table.
2. **Commands** in the protocol crate: `Copy { area: [f64; 4], cut: bool }` (sent as `copy`), `Paste { at: [f64; 2], dir: u8, mirror: bool, mode: u8 }` (`paste`, always with `bm`), `Decon { area: [f64; 4], cancel: bool }` (`decon` with `i` 0). Tiles as elsewhere, sent in 1/256. The message `clip` is read into `Clip { entities: Vec<ClipEntity>, tiles: Vec<ClipTile>, size: [u32; 2] }`.
3. **A new module `area.rs`,** pure and tested, no drawing:
   - `enum Tool { Copy, Cut, Deconstruct }`, and `enum Held { Tool(Tool), Clip }`: what is in the hand instead of an item. `Game` has `area: Option<Held>`, `area_drag: Option<AreaDrag>` (its first corner in tiles and whether Shift was held at the press) and `clip: Option<Clip>` with its direction and mirroring.
   - `fn area(from: [f64; 2], to: [f64; 2]) -> [f64; 4]`: the corners in order. An area with no width or height is a point and still picks what is under it. For the bridge a point is widened by 1/256 of a tile to the right and down.
   - `fn inside(sel: [f64; 4], area: [f64; 4]) -> bool`: the boxes overlap, edges that only touch don't count.
   - `fn takes(tool: Tool, kind: &str, player_made: bool, ghost: bool, minable: bool) -> bool`: copy and cut take ghosts and player-made entities but cars, spider vehicles and rolling stock; deconstruct takes ghosts and anything minable but characters, cars, spider vehicles, resources and items on the ground. `player_made` is the flag `player-creation` of the prototype, `minable` whether it has `minable`; both come from the dump (`BuildProto` gets them). Cliffs: left out.
   - `fn snap(at: [f64; 2], size: [u32; 2]) -> [f64; 2]`: the rule above for each axis, `size` already turned.
   - `fn turned(clip: &Clip, dir: u8, mirror: bool) -> Vec<ClipEntity>`: positions and directions of the copy as held: mirrored east-west first, then turned by `dir` (0, 4, 8, 12).
4. **The hand.** Taking a tool or the copy empties the hand as the clear key does; taking an item puts the tool away. The clear and pipette keys put it away. Ctrl+V without a copy does nothing. After an answer `clip` with entities or tiles to a copy or cut, the copy is held, turned north; an empty one leaves the tool. While something of this is held: no hovered box, no mining, no opening, no building, no item preview; walking, shooting and the windows work as ever.
5. **Pressing** Build with a tool begins a drag at the cursor; letting go sends the command, once. A window under the cursor takes the press as it does for building. The other corner follows the cursor, also while walking: the first corner is a place in the world. Escape, Q or losing the window's focus drops the drag without a command. BuildGhost (Shift) with the deconstruction tool drags to take marks off; with the copy tools it does nothing.
6. **Pasting:** Build sends mode 0, BuildGhost 1, SuperForcedBuild 2, at `snap`. Held, it is sent again for each new snapped spot and for no spot twice in a row. R and Shift+R turn, H and V flip as they do for an item (V is H turned by half).
7. **Tests:** every function above at its edges (odd and even sizes at 0.4 and 0.6 of a tile, negative coordinates, a selection box that only touches); a copy of three buildings turned four times is itself again, and flipped twice too; a drag sends one command; a held paste over three tiles sends three; an item taken in mid-drag drops the drag; an empty `clip` keeps the tool; every new command's JSON.

## AT2: drawing

1. **The border:** the four edges of the area in the tool's colour from the dump (values over 1 are out of 255), one pixel wide at interface scale 1, drawn with the interface's plain fill over the world and under the windows.
2. **The boxes:** `BoxKind::Copy` from the dump's cursor box `copy`; `place_cursor_box_kind` round the selection box of each entity `takes` and `inside` agree on. Only entities in view are looked at, once a frame. The sort key's `sub` is `u16`: with more than 10,000 boxes the rest is left out.
3. **The tool's icon** by the cursor, where the hand's item is drawn: `copy-paste-tool`, `cut-paste-tool` or `deconstruction-planner` by its icon in the dump.
4. **The held copy:** the block in `game.rs` that draws the build preview becomes a function for one entity at a spot with a direction, a mirroring and a look, used by the item's preview and by each entity of the copy. An item's preview must not change by a pixel. The copy's belts are joined among themselves and with the world's belts and ghosts: all of the copy's belts are added to `ghost_belts` before any is drawn. The copy's pipes, walls and heat pipes join as a held one does. Quality marks as for a held item.
5. **The look** of each: `ignorable` (new in `PreviewTints`, read as its neighbours) when the same prototype, or a ghost of it, stands on the spot with the same direction; else `Verdict` from `placement::check` without a reach and without the character; Blocked is `not_buildable` without tile marks.
6. **Tests:** the tint read from a dump; the look for the four situations; a copy of two belts end to end draws without a cap between them; the border's four rectangles; no box for a tree with the copy tool, one with the deconstruction tool.

## AT3: cases

In `cases.json`, one line each, "needs play test", each with a `shot` during the drag or with the copy in the hand, and the state checked after:

- `play-area-copy-paste`: a machine, an inserter and a chest copied and pasted beside; the ghosts' positions.
- `play-area-paste-blocked`: a click with a chest in the way pastes nothing.
- `play-area-paste-shift`: the same with Shift pastes the others.
- `play-area-paste-turned`: R once; positions and directions.
- `play-area-paste-drag`: one chest pasted along five tiles.
- `play-area-paste-again`: Q, then Ctrl+V, then a click.
- `play-area-cut`: marks on the buildings, none on the tree and the car.
- `play-area-deconstruct` and `play-area-unmark`.
- `play-area-one-click`: a click without a drag copies the building under it.
- `play-area-floor`: only floor in the area; the floor's ghosts.
- `play-area-undo`: Ctrl+Z after a paste takes all ghosts away with one press.

What the capture mod can't say yet (marks for deconstruction, tile ghosts) gets a key in the state it returns.
