# Phase 3, round 15 briefs: look.py notes (look/20261212-174204)

Evidence (2026-12-12): every case passed. The user noted that in play-build-pump-run-out and play-build-run-out,
when the last item is built from the hand, the game clears the cursor at once but the client clears it about 1 s
late (nothing extra is placed).
- Client: the hand empties only when a bridge `slots` message shows the held item at 0 (`Game::hand_ran_out`,
  game.rs:948). The client never lowers the count itself, and has no prediction expiry.
- Bridge: `slots` goes out from `inventory.tick` only when `game.tick % 30 == 0` (inventory.lua:16, :496). Inventory
  commands (`changed()`), mining (`puppet.mined_listeners`) and Ctrl+click (`send_slots_now`) send it at once. A
  build (`building.lua` `M.build`, `puppet.take_held` at ~625 and ~711) does not.

One brief, bridge only.

---

## SB1 (bridge): a build sends the inventory slots at once

Goal: a `build` command that takes an item from the character sends `slots` the same tick, so the client's hand
empties as soon as the last item is built, not at the next 30-tick report.

Repo: /home/jim/repos/Unleashed-Bridge, branch `sb1-build-slots` from `main` (f4dc6ec) in your own worktree
(`git worktree add ../Unleashed-Bridge-sb1 -b sb1-build-slots main`). Never `git checkout` in the main checkout.

Files: `mod/scripts/building.lua`, `tests/world/02_walking_combat_mining.py`, `docs/PROTOCOL.md`.

Context:
- `mod/scripts/inventory.lua:252` already exists and is exported:
  ```
  function M.send_slots_now()
    local c = puppet.get()
    if c then
      send_slots(c, storage.f3d)
    end
  end
  ```
  `send_slots` sends only when the slots' signature changed, so an extra call costs nothing when nothing changed.
- `mod/scripts/inventory.lua` requires `scripts.transport`, `scripts.puppet`, `scripts.screens`; none of those
  (nor what they require) requires `scripts.building`, so `building.lua` requiring `scripts.inventory` makes no
  cycle. `require` works only at load time: add it to the require block at the top of `building.lua` (lines 5-12).
- `building.lua` `M.build(cmd)` takes the item in exactly two places:
  - ~625 (building over a ghost of it): `puppet.take_held(inventory, cmd.hs, item_name, 1, quality)` followed by
    `clear_between(c, revived, false)` and `return`.
  - ~711 (the normal build, last lines of the function): `puppet.take_held(inventory, cmd.hs, item_name, 1, quality)`
    followed by `clear_between(c, entity, upgrade)`.
- Test harness (`tests/harness.py`): `send(msg)`, `tick(n)`, `take()` (messages sent since the last call),
  `of_type(msgs, t)`, `check(cond, what)`, `g.game.tick`, `puppet` (the character). A `slots` message is
  `{"t": "slots", "l": {"main": [...80 entries...], ...}}`; each entry is `0` or `[name, count, ...]`.
- `tests/world/02_walking_combat_mining.py` ~1113, "building, rotating":
  ```
  puppet.insert(lua.table_from({"name": "transport-belt", "count": 5}))
  send({"t": "build", "item": "transport-belt", "x": 2 * 256 + 40, "y": 5 * 256 + 200, "d": 4})
  tick(2)
  msgs = take()
  adds = of_type(msgs, "add")
  check(adds and ...,
        "built belt is snapped to the tile centre and added")
  ```

Steps:
1. `building.lua`: add `local inventory_slots = require("scripts.inventory")` as the last line of the require block
   (the name `inventory` is already a local inside `M.build`, so do not use it).
2. Directly after each of the two `puppet.take_held(...)` calls named above, add
   `inventory_slots.send_slots_now()` with the comment
   `-- SB1: the client's hand follows the count at once (it empties when the last one is built).`
   (on the first of the two only). Change nothing else in `M.build`.
3. Test, in `02_walking_combat_mining.py`, in the "building, rotating" block:
   - Directly before the existing `send({"t": "build", "item": "transport-belt", ...})` line insert:
     ```
     while g.game.tick % 30 != 10:  # (SB1: well clear of inventory.tick's 30-tick report)
         tick()
     take()
     ```
   - Directly after the existing `check(adds and ..., "built belt is snapped to the tile centre and added")` insert:
     ```
     belt_slots = [sum(v[1] for v in m["l"]["main"] if v != 0 and v[0] == "transport-belt")
                   for m in of_type(msgs, "slots")]
     check(belt_slots and belt_slots[-1] == puppet.get_main_inventory().get_item_count("transport-belt"),
           f"SB1: a build sends the slots at once, with the belt taken: {belt_slots}")
     ```
4. `docs/PROTOCOL.md`: in the `build` command's row (line ~180, it ends `... (UB1) |`), add before the final ` |`: `The `slots` are sent at once after a build that takes an item (SB1).`

Out of scope: the client, ghost builds (they take no item), `planners.superforced`, `inventory.tick` and its interval.

Acceptance:
- `luac -p mod/scripts/building.lua` (or `luac5.2`/`luac5.4`, whichever exists) is clean.
- `tools/run-tests.sh` passes every suite. The new SB1 check fails if step 2 is reverted (check this once by
  commenting out the second `send_slots_now` call, running `.venv/bin/python tests/test_bridge.py` (it runs every
  `tests/world/NN_*.py` slice in order; there is no single-slice runner), then restoring it) and passes with it.
  Indent each new call like the `take_held` line above it (6 spaces at ~625, 2 at ~711).
- Commit on `sb1-build-slots` with a message starting `SB1:`.

(SB1 rework, merged: a third call inside `if built ~= nil then` after `as_player.build`, tested in 05.)

---

## SB2 (bridge): placing or mining tiles sends the inventory slots at once

Goal: a `tile` command that lays tiles, and a `tile_mine` command that mines any, send `slots` the same tick, so
the client's hand count (and its emptying on the last tile) follows at once, as SB1 did for `build`.
(`planners.superforced` only places ghosts and takes no item: nothing to do there.)

Repo: /home/jim/repos/Unleashed-Bridge, branch `sb2-tile-slots` from `main` (483d8cf) in your own worktree
(`git worktree add ../Unleashed-Bridge-sb2 -b sb2-tile-slots main`). Never `git checkout` in the main checkout.
The worktree has no `.venv`: run tests with `PYTHON=/home/jim/repos/Unleashed-Bridge/.venv/bin/python`.

Files: `mod/scripts/tiles.lua`, `tests/world/03_research_circuits_map.py`, `docs/PROTOCOL.md`.

Context:
- `inventory.send_slots_now()` (`mod/scripts/inventory.lua:252`) sends `slots` if they changed since the last
  send. `control.lua` requires `scripts.inventory` (line 23) before `scripts.tiles` (line 145), and only
  `control.lua` and `scripts/session.lua` require `scripts.tiles`, so `tiles.lua` requiring `scripts.inventory`
  makes no cycle. Add the require at load time, as the last line of `tiles.lua`'s require block (lines 7-12).
  `M.place` already has a local named `inventory` (~157): name the module `inventory_slots`.
- `tiles.lua` `M.place(cmd)` ~192:
  ```
  if #tiles > 0 then
    surface.set_tiles(tiles, true, false, true, true)
    puppet.take_held(inventory, cmd.hs, item_name, #tiles, quality)  -- the held stack first (L7)
    for name, count in pairs(refunds) do
      give(c, { name = name, count = count })
    end
  elseif ...
  ```
- `tiles.lua` `M.mine(cmd)` ends:
  ```
  if #changed > 0 then
    world.tiles_changed(surface, changed)
  end
  ```
- Test, `tests/world/03_research_circuits_map.py` ~417 "tiles, capsules, the rail planner": `inv` is the
  character's main inventory; the first `send({"t": "tile", "item": "concrete", "x": fixed(4.6), ...})` is
  followed by `tick(2)` and `msgs = take()`; later `send({"t": "tile_mine", "x": fixed(4.5), ...})` and
  `send({"t": "tile_mine", "x": fixed(8.5), ...})`, then `tick(2)` and `msgs = take()`. Helpers: `tick(n)`,
  `take()`, `of_type(msgs, t)`, `check(cond, what)`, `g.game.tick`. A `slots` message is
  `{"t": "slots", "l": {"main": [...]}}`, each entry `0` or `[name, count, ...]`.

Steps:
1. `tiles.lua`: `local inventory_slots = require("scripts.inventory")` as the last line of the require block.
2. `M.place`: after the `for name, count in pairs(refunds) do ... end` loop, still inside `if #tiles > 0 then`,
   add (4-space indent):
   ```
   -- SB2: the client's hand follows the count at once (it empties when the last tile is laid).
   inventory_slots.send_slots_now()
   ```
3. `M.mine`: inside `if #changed > 0 then`, after `world.tiles_changed(surface, changed)`, add
   `inventory_slots.send_slots_now()` (4-space indent).
4. Test, in the "tiles" block of 03:
   - Directly before the first `send({"t": "tile", "item": "concrete", "x": fixed(4.6), ...})` insert:
     ```
     while g.game.tick % 30 != 10:  # (SB2: well clear of inventory.tick's 30-tick report)
         tick()
     take()
     ```
   - After the check that follows that send (the one ending `..., the stone path under it comes back: {laid}")`)
     insert:
     ```
     concrete_slots = [sum(v[1] for v in m["l"]["main"] if v != 0 and v[0] == "concrete") for m in of_type(msgs, "slots")]
     check(concrete_slots and concrete_slots[-1] == inv.get_item_count("concrete"),
           f"SB2: laying tiles sends the slots at once: {concrete_slots}")
     ```
   - Directly before the first `send({"t": "tile_mine", "x": fixed(4.5), ...})` insert the same three-line
     `while ... tick() / take()` block (comment `SB2`).
   - After the check that follows the two `tile_mine` sends, insert:
     ```
     mined_slots = [sum(v[1] for v in m["l"]["main"] if v != 0 and v[0] == "concrete") for m in of_type(msgs, "slots")]
     check(mined_slots and mined_slots[-1] == inv.get_item_count("concrete"),
           f"SB2: mining tiles sends the slots at once: {mined_slots}")
     ```
5. `docs/PROTOCOL.md`: at the end of the `tile` command row's description and of the `tile_mine` row's (before the
   final ` |` of each), add ` The `slots` are sent at once after it (SB2).`

Out of scope: the client, `build`, ghosts, `planners.lua`, `inventory.tick`.

Acceptance:
- `luac5.4 -p mod/scripts/tiles.lua` is clean.
- `tools/run-tests.sh` passes every suite.
- Revert check, once each: with step 2's call commented out, `.venv/bin/python tests/test_bridge.py` fails the
  "SB2: laying tiles" check; with step 3's commented out, it fails "SB2: mining tiles"; restored, it passes.
  (`tests/test_bridge.py` runs every `tests/world/NN_*.py` slice in order; there is no single-slice runner.)
- Commit on `sb2-tile-slots`, message starting `SB2:` and ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; `git status` clean, no build output.
