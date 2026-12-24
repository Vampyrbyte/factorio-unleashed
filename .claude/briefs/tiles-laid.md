# Tiles as they are laid

TL1 is in the bridge (worktree `/home/jim/repos/Unleashed-Bridge-tl`, branch `auto/tiles-laid`, from `auto/cliff-pictures`). TL2 is in the client and the capture tools (worktree `.claude/worktrees/tl`,
branch `auto/tiles-laid`, from `auto/cliffs`). They can be built at the same time.

## What happens now (read in the code, 2026-12-24)

- When tiles change (laid, mined, landfill, scripts), the bridge sends the reliable message `tiles`: `{"t":"tiles","l":[x, y, tile id, ...]}`, whole map tiles. The client has no case for it (`ServerMsg::Other`),
  so a floor laid while playing shows only after the chunk is sent again, and the build check goes on using the old tile.
- The message can arrive wrong in two ways, both in `world.lua`'s `tiles_changed`:
  1. It is sent with `send_reliable_priority(msg)` without a chunk, so it overtakes a snapshot of the same chunk that waits in the outbox with the old tiles; that snapshot then puts the old tiles back.
     Entity changes pass `cx, cy` and wait for the snapshot (`queue_priority` in `transport.lua`).
  2. A chunk being read (`s.snap`, over several ticks) isn't marked as touched, so tiles read before the change are sent after it. Entity changes call `M.touched_at`.

## TL1 (bridge): a tile change never loses to its chunk's snapshot

**Files:** `mod/scripts/world.lua` (`M.tiles_changed`), `docs/PROTOCOL.md` (the `tiles` row), `tests/world/03_research_circuits_map.py`.

**Steps:**
1. In `tiles_changed`, collect the subscribed positions into one flat list per chunk (`math.floor(x / CHUNK)`, `math.floor(y / CHUNK)`), keeping the order in which the chunks first appear (an array of keys beside the
   table: never iterate with `pairs` over the chunks). Send each list with `transport.send_reliable_priority({ t = "tiles", l = list }, cx, cy)`. A chunk holds 1024 tiles, 3072 numbers: keep the split at 1500 numbers.
2. For every changed position on the client's surface, call `M.touched_at(surface.index, { x = x, y = y })`. `touched_at` is defined further down in the file as a field of `M`, so the call works at run time.
3. The rest (`M.bump`, `decoratives_changed`, the early return without a client) stays as it is.
4. `docs/PROTOCOL.md`: the `tiles` row says that a message holds one chunk's tiles, and that it comes after a snapshot of that chunk that was already on its way.

**Tests** (in the tile section of `03_research_circuits_map.py`, in the style around it):
- Tiles changed on both sides of a chunk border in one call give one `tiles` message per chunk, each with only that chunk's tiles.
- A `tiles` message for a chunk whose snapshot waits in the outbox is received after that `chunk` message.
- A tile changed while its chunk is being read (`s.snap` on that chunk, after step 0) leaves the client with the new tile: applying the messages in the order received (chunk runs, then `tiles`) gives it.
- The existing `tile` and `tile_mine` checks still pass unchanged.

**Acceptance:** `tools/run-tests.sh` has no failures beyond the 18 known ones in `tools/mock_server/test_mock_server.py`.

## TL2 (client and capture tools): the floor changes as it is laid

**Files:** `client/crates/protocol/src/messages.rs`, `client/crates/world/src/lib.rs`, `tools/capture/unleashed-capture/control.lua`, `tools/capture/cases.json`.

**Steps:**
1. `messages.rs`: `ServerMsg::Tiles(Vec<(i32, i32, u32)>)`, "`tiles`: tiles that changed, as `(x, y, tile id)` in map tiles", decoded in the `match` beside `"dec"` with the existing `records::<3>(array(&v, "l"))` helper.
2. `world/src/lib.rs`: `ServerMsg::Tiles(l) => self.set_tiles(l)`.
   ```rust
   /// Tiles that changed in chunks we have; the others come with their chunk.
   fn set_tiles(&mut self, tiles: &[(i32, i32, u32)])
   ```
   For each: the chunk by `div_euclid(CHUNK_SIZE)`, the index `rem_euclid` row by row, as `tile_at`. Skip a chunk that is missing or has no tiles. When the id differs, store it, insert the chunk into `dirty_tiles` and
   remember that something changed; `tiles_rev += 1` once at the end if so. The app already redraws dirty chunks and their neighbours (`game.rs`, `take_dirty_tiles`): nothing to change there.
3. `control.lua`, `place_entities`: an entry with `tile` (a tile name) and `x0`, `x1`, `y0`, `y1` (tiles from the case's `at`, both ends included) lays that tile over the rectangle with
   `surface.set_tiles(tiles, true, false, true, true)`: the last argument raises the event, so the bridge hears of it. With `after` (ticks) it is laid that many ticks later, from a list `storage.floors`, handled as
   `storage.blasts` is: filled in `place_entities`, reset in `play_setup`, worked off each tick beside `throw_blasts`, and nil-safe. An unknown tile name goes into `missing`, like an unknown entity, whether or not it has `after`
   (look it up in `prototypes.tile`). Document it in the comment above `play_setup`.
4. `cases.json`: a case `play-tiles-laid`, status "needs play test", in the style of `play-cliff-blown-up`, and the new entry kind in the header's text on `place` (line 11).
   - `at` `-100,-300`, `setup`: `clear` 14, `research` true, `items` `[["wooden-chest", 10]]`, `quickbar` `["wooden-chest"]`, `place`:
     `{"tile": "water", "x0": -3, "x1": 3, "y0": -8, "y1": -4}`, `{"tile": "landfill", "x0": -3, "x1": 3, "y0": -8, "y1": -4, "after": 1500}`, `{"tile": "concrete", "x0": 5, "x1": 9, "y0": -4, "y1": 0, "after": 1500}`.
   - `auto`: `[{"tap": "quick-bar-button-1"}, {"mouse": [0, -6]}, {"wait_ms": 40000}, {"press": "build"}, {"wait_ms": 100}, {"release": "build"}, {"wait_ms": 1000}]`; `expect`: `{"exact": false, "entities": [{"name": "wooden-chest", "dx": 0, "dy": -6}]}`.
   - `controls` `["quick-bar-button-1", "build"]`; title "Floors and landfill show as soon as they are laid, and can be built on"; two `play` steps: what changes 25 seconds in (the pond north of you is filled in with landfill, and a
     square of concrete appears to the east of you, at the same moment in both windows, with clean edges), then taking wooden chests from quickbar 1 and building one in the middle of the filled pond.

**Tests:**
- `messages.rs`: `{"t":"tiles","l":[-1,3,7,32,0,9]}` gives `[(-1, 3, 7), (32, 0, 9)]`; an empty `l` gives an empty list.
- `world`: a tile in a chunk at negative coordinates is changed (`tile_at` reads the new id), its chunk is dirty and `tiles_rev` rises by one for two changes; the same id again changes nothing; a tile in a missing chunk and one in
  a chunk without tiles are ignored.
- The existing check of `cases.json`, if there is one, passes.

**Out of scope:** laying tiles from the client (`tile`, `tile_mine`: step 3 of the plan); tile ghosts.

**Acceptance:** `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check` clean, and the Python tests under `tools/capture` if any. Then the tester runs `auto.py play-tiles-laid` with the build from before (the chest must be
refused: the client still sees water) and with the fix (it is built), and the full harness is unchanged.
