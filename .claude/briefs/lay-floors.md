# Laying and removing floors

Two briefs, one after the other on branch `auto/lay-floors` (from `auto/copy-settings`): LF1 (client, in three commits), LF2 (capture tools and cases). The bridge has everything (`iuse`, `tile`, `tile_mine`); no change there.

## What the game does

Measured 2026-12-24 (game window captures at zoom 2, concrete, refined hazard concrete and landfill in the hand):

- The brush starts at 2 by 2 tiles, its edges on tile edges. With the cursor at -197.5,-282.5 it covers x -198 to -196 and y -283 to -281 (the even-size rule of the bridge's `M.brush`, tiles.lua: `floor(x + 0.5) - n/2`).
- Each tile is tinted by itself, with `utility-constants.default.build_preview_tints.tile`: `buildable` where the floor can go, `not_buildable` where it can't (concrete on water, landfill on grass), `buildable_too_far` out of reach, `ignorable` where that very tile already lies.
- It shows the floor's own texture, no edge pieces. Colours in display values: `ground * (1 - a) + texture * tint.rgb` (premultiplied), within 3.5 of 255 on all three floors.
- It lies over the ground and under buildings (a chest covers it). A chest doesn't stop concrete.

From the game's locale: `larger-terrain-building-area` (default `KP_PLUS`) and `smaller-terrain-building-area` (default `KP_MINUS`).

**Assumed, not measured:** the mine key with a floor in the hand removes the floors under the brush, unless the cursor is on something other than ore, which is then mined as usual; the brush's size outlasts the hand; reach counts per tile (the bridge does it so); the last size is 32 (the bridge's limit).

## LF1: client

Three commits, in this order, each building and passing the tests:
- **LF1a, data and pure logic:** steps 1 to 4, with `mod floor_brush;` in `main.rs`.
- **LF1b, preview and keys:** steps 5, 6, 7 and 9, with `game.floor` in `redraw`.
- **LF1c, input:** step 8.

**Files:** `client/crates/protocol/src/messages.rs`, `protocol/src/lib.rs`, `world/src/lib.rs`, `assets/src/building.rs`, `app/src/floor_brush.rs` (new), `app/src/terrain.rs`, `app/src/graphics.rs`, `app/src/game.rs`, `app/src/keybinds.rs`, `app/src/control.rs`, `app/src/main.rs`, `app/src/offscreen.rs`.

1. **Protocol.** `ServerMsg::FloorItems { part, parts, items: Vec<FloorItem> }` from `iuse`: only its rows of kind `"t"`, `[item, "t", tile, other tile or "", [tile ids]]`; rows of other kinds and malformed rows are skipped.
   ```rust
   /// An item that lays a floor (`iuse`, kind "t").
   #[derive(Debug, Clone, PartialEq)]
   pub struct FloorItem { pub item: String, pub tile: String, /** The other direction's tile (hazard concrete). */ pub other: Option<String>, /** The tile ids it may go on. */ pub on: Vec<u32> }
   ```
   Commands: `Command::LayFloor { item: String, x: i64, y: i64, n: u32, turned: bool, slot: Option<u32> }` sent as `{"t":"tile","item","x","y","n"}` plus `"r":1` when turned and `"hs"` when there is a slot; `Command::MineFloor { x: i64, y: i64, n: u32 }` as `{"t":"tile_mine","x","y","n"}`. `x`, `y` in 1/256 tile.
2. **World.** `pub floor_items: HashMap<String, FloorItem>`, filled part by part and cleared where `tile_protos` is.
3. **Tints.** `PreviewTints` gets `floor_buildable`, `floor_not_buildable`, `floor_too_far`, `floor_same`, read from `build_preview_tints.tile` (`buildable`, `not_buildable`, `buildable_too_far`, `ignorable`) and put through `straight`, with the defaults `[0.5,1,0.5,0.5]`, `[1,0.5,0.5,0.5]`, `[1,1,0.5,0.5]`, `[0.4,0.5,1,0.5]` before `straight`.
4. **`floor_brush.rs`** (pure, unit tested):
   ```rust
   pub const MAX_BRUSH: u32 = 32;
   /// The brush's north-west tile for the cursor at `at` (tiles), as the bridge's `M.brush` has it. On each axis:
   /// odd n `floor(v) - (n - 1) / 2`, even n `floor(v + 0.5) - n / 2`.
   pub fn origin(at: [f64; 2], n: u32) -> [i64; 2];
   /// The point to send for a brush with its north-west tile at `origin`: its centre, in 1/256 tile. `origin` of it is `origin` again.
   pub fn centre(origin: [i64; 2], n: u32) -> [i64; 2];
   pub enum FloorVerdict { Buildable, Blocked, TooFar, Same }
   /// What `floor` (laying tile `tile`) can do on a tile with id `id` and name `name`, whose centre is `distance` from the character (None: no character), with `reach`.
   pub fn verdict(floor: &FloorItem, tile: &str, id: u32, name: &str, distance: Option<f64>, reach: f64) -> FloorVerdict;
   /// The brushes from `last` to `now` (north-west tiles), so that a fast drag leaves no gap: `now` last, `last` not among them, at most `max(1, n / 2)` tiles apart on either axis.
   pub fn path(last: [i64; 2], now: [i64; 2], n: u32) -> Vec<[i64; 2]>;
   ```
   `verdict`'s order: `Same` when `name == tile`; `Blocked` when `id` isn't in `floor.on`; `TooFar` when the distance is over `reach`; else `Buildable`. `FloorItem::on` leaves out only the item's first tile, so a turned hazard concrete over the unturned one is Buildable by name: treat `name == floor.tile` as allowed when `tile` isn't it.
   `path`: `step = max(1, n / 2)` (integers), `d = now - last`, `k = ceil(max(|dx|, |dy|) / step)`; for `i` in `1..=k` each axis is `last + (d * i).div_euclid(k)`; `k == 0` gives an empty list.
   `centre` is `origin * 256 + n * 128` on each axis (odd n: the middle tile's centre; even n: a tile corner).
5. **`game.rs`.**
   - `pub floor: Option<FloorPreview>` beside `preview`: `FloorPreview { item: String, tile: String, turned: bool, n: u32, origin: [i64; 2], tiles: Vec<([i64; 2], FloorVerdict)> }`. A tile the client doesn't know (chunk not loaded) is left out of `tiles`.
   - `floor_size: u32` (starts at 2) and `floor_turned: bool`. `pub fn resize_floor(&mut self, larger: bool)`: by one, kept in 1..=MAX_BRUSH; only with a floor item in the hand.
   - `pub fn floor_preview(&self, at: [f64; 2], me: Option<[f64; 2]>) -> Option<FloorPreview>`: None unless the hand's item is in `world.floor_items`. `tile` is `other` when turned and there is one. Reach is `world.build_reach()`.
   - `rotate_hand` with a floor item that has an `other` toggles `floor_turned` and returns true, before the existing code. With a floor item without one it returns true and changes nothing.
   - The preview is drawn in `scene` where the build preview is: for each tile of `floor`, `g.place_floor_tile(tile name, position, tint, out)`.
   - While `floor` is Some the hovered entity's marks and box are still drawn (only `preview` hides them).
6. **`terrain.rs` / `graphics.rs`.** `one_tile_picture` becomes `pub(crate)`. `Graphics::place_floor_tile(&mut self, name: &str, tile: [i64; 2], tint: [f32; 4], out: &mut Vec<(SortKey, SpriteInstance)>)`: the picture from `db.tiles[name]`, its atlas place from `tile_region`, one sprite of 1 by 1 tile at the tile, no flags, sort key `(0, RenderLayer::Decorative, i64::MAX, x, y's low bits)`, so that it lies over the ground's decoratives and under floors-layer entities, belts and buildings.
   Nothing when `one_tile_picture` gives None or the region isn't `Ready`.
7. **Keys.** `Control::LargerFloor` ("larger-terrain-building-area", `KP_PLUS`) and `Control::SmallerFloor` ("smaller-terrain-building-area", `KP_MINUS`), in `ALL` and `DEFAULTS` (35 each); handled in `hand_keys`.
8. **`control.rs` / `main.rs`.** `Controls` gets `pub floor_drag: Option<[i64; 2]>` (the brush last laid) and `pub floor_mine: Option<[i64; 2]>` (the brush last mined). `stop_building` clears the first; `release_all`, the map view key, the branch that isn't playing and `mine` being let go clear the second.
   - In `redraw`, `game.floor` is worked out beside `game.preview` (None in the map view), and the branch that isn't playing sets it to None.
   - Every `LayFloor`: `item`, `turned` and `n` from `game.floor`, `[x, y] = centre(brush, n)`, `slot: held_slot(&game.world.main_slots, &item)`.
   - `fn lay_with_hand(game: &mut Game, c: &mut Controls)`, called before `build_with_hand` and only when `game.floor` is Some. `build_pressed` is taken in any case. Nothing more unless `c.build == Some(BuildMode::Build)` (the ghost builds send nothing). Then:
     - a press sends one `LayFloor` for the brush, whatever the verdicts, and `floor_drag` becomes the brush;
     - held on with `floor_drag` Some, one `LayFloor` for each brush of `path(floor_drag, now, n)`, but only while at least one tile of the present brush is Buildable; `floor_drag` becomes `now` either way. After a change of size or item the drag goes on with the new one;
     - held on with `floor_drag` None (the floor came into the hand while the key was down): nothing is sent, and `floor_drag` becomes `now`.
   - `fn mine_with_hand(game: &mut Game, c: &mut Controls)`, called before `c.due`. It sets `pub floor_mining: bool` of `Controls` each frame: true with `c.mine` held, `game.floor` Some, and nothing hovered or only something whose `game.world.entity_protos.get(&target.proto)` is of kind "resource". While true, it sends `MineFloor` for the brush at once and then for each brush of `path` as
     it moves. While false, `floor_mine` is None.
   - `due` mines only with `self.mine && !self.floor_mining`, so a `Mine` that went out before is followed by a `MineStop`, and the bridge doesn't mine ore under the floor. (A `Mine` without a target won't do: the bridge then mines whatever is under the cursor.) `release_all` clears `floor_mining`.
9. **`offscreen.rs`.** Where `preview_as` is set for `--hand`, `game.floor = game.floor_preview(cursor, me)` too, so that `capture.py --hand concrete` shows it.

**Tests:** the `iuse` rows (two kinds, one malformed); both commands' JSON; `origin` for n 1, 2, 3 with positive and negative cursors, including the measured one ([-197.5, -282.5], 2 gives [-198, -283]); `origin(centre(o, n) / 256, n) == o` for n 1 to 5; every `verdict`, in its order, and the turned hazard case; `path` (one step, a long diagonal, no move gives nothing);
the tints read and their defaults; the two default keys; `stop_building` and `release_all` clearing the drags; `due` sending `MineStop`, and no `Mine`, once `floor_mining` is set.

**Out of scope:** tile ghosts (Shift + click), pipette of a floor (Q over it), sounds, and entities that block a floor (the bridge checks them).

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean, release build made. I then measure the preview against the game (the captures above) and run the automatic cases.

## LF2: capture tools and cases

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

1. `control.lua`, `state`: the reply also has `floors`: for the message's `floors` list of `[dx, dy]`, the names of the tiles there, in the same order (`surface.get_tile(cx + dx, cy + dy).name`). Without the list, no field. Document it.
2. `auto.py`: `expect` takes `"floors": [[dx, dy, name], ...]`. The positions go in the `state` request, and each name is compared; `describe` and the failure text name the spot, what was expected and what was there. Checked in `--self-test`.
3. `cases.json`, inserted before `play-tank-window`, `"exact": false`, "needs play test", `at` `-200,-280`, `clear` 12, `research` true:
   - `play-floor-lay`: 50 concrete on quickbar 1. Auto: mouse at [-4, -4], tap quickbar 1, wait 500, press `build`, wait 300, mouse at [4, -4], wait 500, release `build`, wait 1000. The strip covers dx -4 to 5, dy -4 and -3 (20 tiles). Expect `concrete` at [-4, -4], [0, -3], [5, -3], `grass-1` at [0, -7], [7, -4], inventory concrete -20.
     Title: "Holding your build key and dragging with concrete in your hand lays an unbroken strip two tiles wide". Steps: "In our window, press your quickbar-1 key. A green 2 by 2 square of concrete follows the mouse." and "Hold your build key and drag quickly from left to right, north of you: the strip has no gaps."
   - `play-floor-remove`: setup `{"tile": "concrete", "x0": -4, "x1": 5, "y0": -4, "y1": -3}`, 10 concrete on quickbar 1. Auto: tap quickbar 1, mouse at [-4, -4], wait 500, press `mine`, wait 300, mouse at [4, -4], wait 500, release `mine`, wait 1000. Expect `grass-1` at [-4, -4], [0, -3], [5, -3], inventory concrete +20.
     Title: "Holding your mine key and dragging with concrete in your hand takes the floor up again". Steps: "In our window, press your quickbar-1 key." and "Hold your mine key and drag along the concrete strip north of you, from its left end to its right: it comes up, and grass is left."
   - `play-floor-size`: 50 concrete on quickbar 1. Auto: tap quickbar 1, tap `larger-terrain-building-area`, mouse at [0, -5], wait 500, tap `build`, wait 1000. Expect `concrete` at [-1, -6], [1, -6], [-1, -4], [1, -4], `grass-1` at [-2, -5], [2, -5], [0, -7], [0, -3], inventory concrete -9.
     Title: "Your larger tile building area key makes the square of floor 3 by 3". Steps: "In our window, press your quickbar-1 key, then your larger tile building area key: the green square grows from 2 by 2 to 3 by 3." and "Press your build key north of you: 3 by 3 tiles of concrete are laid."
   Each case's `controls` lists every key its steps name.

**Acceptance:** `auto.py --self-test`, a JSON parse, no other case's line changed. I run the cases in the game.
