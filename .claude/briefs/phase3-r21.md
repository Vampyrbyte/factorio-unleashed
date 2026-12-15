# Round 21 briefs: a held underground pairs only with the entrance just placed

Game fact (user, 2026-12-15): a held underground belt becomes an exit only for the entrance the player
has just placed. Entrances and exits that were already on the map are ignored: held behind one, it
stays an entrance, in the preview and when built. Not made configurable.

Today the client's preview pairs with any same-facing entrance in reach (`Game::underground_pair`),
and the bridge's `underground_type` makes a build an exit when such an entrance is behind it.
The fix: the client decides entrance or exit and always says so in the build command (`ex` 1 or 0);
the bridge obeys `ex` when it is given and keeps its own pick only when no `ex` comes (belt-drag
auto-undergrounds, which still send none).

BR3 and CL5 run in parallel (different repositories, no shared files).

---

## BR3 (Unleashed-Bridge, start from `main`): `ex = 0` builds an underground as an entrance

Goal: a build command with `"ex": 0` makes an underground belt (real or ghost) an entrance even when a
same-facing entrance is behind it; `"ex": 1` stays an exit; no `ex` keeps today's `underground_type` pick.

Context: `mod/scripts/building.lua` lines 46-67 (`underground_type` and its comment), `build_ghost`
(line 456, its last parameter `force_exit`, used at line ~495), `M.build` (line 525; the
`build_ghost` call at ~588 and the `local exit = ...` at ~600-601). Tests:
`tests/world/02_walking_combat_mining.py` lines 1139-1166 (the underground pair and ghost pair checks).

Files: `mod/scripts/building.lua`, `tests/world/02_walking_combat_mining.py`.

Interfaces:
- `local function build_ghost(c, proto, position, direction, mirror, super, old, ex)`: the last
  parameter renamed from `force_exit` to `ex` and now the command's raw `ex` value (1, 0 or nil).

Steps:
1. In `build_ghost`, replace
   `spec.type = force_exit and "output" or underground_type(surface, proto, position, direction)` with
   ```lua
   if ex == 1 then
     spec.type = "output"
   elseif ex == 0 then
     spec.type = "input"
   else
     spec.type = underground_type(surface, proto, position, direction)
   end
   ```
   (still inside the existing `if proto.type == "underground-belt" then`). Rename the parameter in the
   signature; nothing else in `build_ghost` reads it (check with grep `force_exit` in the file: zero
   hits after the change).
2. In `M.build`, the ghost call passes `cmd.ex` instead of `cmd.ex == 1`:
   `return build_ghost(c, proto, position, direction, cmd.m == 1, cmd.sf == 1, old, cmd.ex)`.
3. In `M.build`, the real path becomes
   ```lua
   local exit = proto.type == "underground-belt"
     and (cmd.ex == 1 or (cmd.ex ~= 0 and underground_type(surface, proto, position, direction) == "output"))
   ```
4. Rewrite the comment above `BEHIND` (lines 46-49) to say: an underground belt becomes the exit of
   the nearest same-kind underground behind it facing the same way (or its ghost) when that one is an
   entrance, otherwise an entrance; a build with `ex = 1` is always an exit and one with `ex = 0`
   always an entrance (the client decides: a held underground pairs only with the entrance the player
   has just placed); with no `ex` the pick above is used. Keep the create_entity note.
   Also add `ex?` (1 = exit, 0 = entrance, absent = picked as above) to the command fields listed in
   `M.build`'s header comment (~line 521).
5. Tests in `tests/world/02_walking_combat_mining.py`:
   a. Directly after the `for e in pair:` / `e.destroy()` / `take()` lines that end the J23 block
      (line ~1158-1160), add: insert 2 `underground-belt`, send a build at x `3 * 256 + 128`,
      y `7 * 256 + 128`, d 4 (no ex), and one at x `6 * 256 + 128`, same y, d 4 with `"ex": 0`;
      `tick(2)`; collect the `underground-belt` entities at y 7.5 sorted by x, as the existing check
      does; `check([...belt_to_ground_type...] == ["input", "input"], "ex 0: an underground built
      ahead of an entrance stays an entrance: ...")`; then destroy them and `take()`.
   b. Directly after the ghost pair check (`check(ghost_ends == ["i", "o"], ...)`) and its
      destroy loop and `take()`, add the same two ghost builds (`"ghost": 1`, the second with
      `"ex": 0`), `tick(2)`, collect `ghost_ends` the same way and
      `check(ghost_ends == ["i", "i"], "ex 0: an underground ghost ahead of an entrance ghost stays an entrance: ...")`;
      then destroy the `entity-ghost`s at y 7.5 and `take()`, as the block before does.

Out of scope: `underground_type` itself, `as_player.build`, rotate/J23 handling, any other file.

Acceptance:
- `tools/run-tests.sh` passes every suite (the two new checks included; the existing
  "an underground built ahead of an entrance is its exit" and "underground ghosts are entrance then
  exit" checks still pass, as they send no `ex`).
- `grep -n force_exit mod/scripts/building.lua` prints nothing.

---

## CL5 (Factorio-Unleashed, start from `phase3`): the held underground pairs only with the entrance just placed

Goal: the held underground belt's preview shows as an exit (with gap marks) only when its partner is
the underground entrance the client itself last built from the hand, and every underground build from
the hand (press and underground drag) tells the bridge entrance or exit with `ex` 0/1.

Context: `client/crates/protocol/src/lib.rs` (`Command::Build`, its doc at ~100-112, its JSON at
~458-483, tests ~570-660); `client/crates/app/src/game.rs` (`Game` fields ~169 and init ~247,
`underground_pair` ~685-706, `drag_build` ~804-820, `build_json_of` ~2133-2148, the render use of
`p.pair` ~1870-1874, the test at ~2861-2871 that destructures `Command::Build`, the test
`a_partner_across_a_chunk_border_at_negative_tiles_is_found` ~2693);
`client/crates/app/src/underground_hand.rs` (`belt_partner`, `STEP` from `crate::belts`, tests);
`client/crates/app/src/main.rs` underground block ~998-1031 (`UndergroundDrag::start`, `Piece`).

Files: `client/crates/protocol/src/lib.rs`, `client/crates/app/src/game.rs`,
`client/crates/app/src/underground_hand.rs`, `client/crates/app/src/main.rs`,
`client/crates/app/src/underground_drag.rs` (one doc line only).

Interfaces:
```rust
// protocol/src/lib.rs, in Command::Build, replacing `force_exit: bool`:
/// `exit`: for an underground belt, Some(true) builds it as an exit and Some(false) as an entrance,
/// whatever lies behind it (`ex` 1 / 0); None lets the bridge pick from what is behind it (no `ex`).
exit: Option<bool>,

// underground_hand.rs
/// The tile `k` tiles behind `tile` against `dir` (0 north .. 3 west).
pub fn behind(tile: [i64; 2], dir: u8, k: u32) -> [i64; 2];
/// `k` (a `belt_partner` distance) when the partner it points at is `last`, the entrance just built
/// from the hand: same entity name, on the tile `k` behind `tile`, facing `dir`. None otherwise.
pub fn just_placed_partner(k: Option<u32>, entity: &str, tile: [i64; 2], dir: u8,
                           last: Option<&(String, [i64; 2], u8)>) -> Option<u32>;

// game.rs, a new pub field of Game (init None):
/// The underground belt entrance last built from the hand: (entity name, tile, dir 0..3). A held
/// underground pairs only with it (the game ignores entrances already on the map). Cleared when an
/// exit is built.
pub last_entrance: Option<(String, [i64; 2], u8)>,

// underground_hand.rs (a free function on the field, not a Game method: in main.rs `p` borrows
// `game.preview`, so only a disjoint field borrow `&mut game.last_entrance` compiles there):
/// Notes an underground belt built from the hand: an entrance becomes `last`, an exit clears it.
pub fn note_built(last: &mut Option<(String, [i64; 2], u8)>, entity: &str, tile: [i64; 2], dir: u8, exit: bool);

// main.rs, a new private helper:
/// Sets a `Command::Build`'s `exit` to Some(`exit`); other commands are left alone.
fn set_exit(command: &mut Command, exit: bool);
```

Steps:
1. protocol: rename the field to `exit: Option<bool>` and replace its doc line (the `force_exit` line
   at ~109) with the doc above. JSON: `if let Some(e) = exit { m["ex"] = json!(u8::from(*e)); }` in
   place of the `if *force_exit` block; update the destructuring pattern. Update every test literal:
   `force_exit: false` → `exit: None`, `force_exit: true` → `exit: Some(true)` (expected JSON
   unchanged). Add one test: a `Command::Build` with `exit: Some(false)` gives `"ex": 0` in its JSON
   (follow the shape of the existing test that uses `force_exit: true`).
2. game.rs: `drag_build` and `build_json_of` set `exit: None`. The test at ~2861 destructures
   `exit` and asserts `exit.is_none()` instead of `!force_exit`.
3. underground_hand.rs: add `behind` (with `let (sx, sy) = STEP[dir as usize % 4];` it is
   `[tile[0] - k as i64 * sx, tile[1] - k as i64 * sy]`) and use it for `here` inside `belt_partner` (`behind(tile, dir, k as u32)`, as `k` is the loop's `i64`).
   Add `just_placed_partner`:
   ```rust
   let k = k?;
   let (name, at, d) = last?;
   (name == entity && *at == behind(tile, dir, k) && *d == dir % 4).then_some(k)
   ```
   Update the module doc (lines 1-3): the preview pairs an underground belt only with the entrance
   just built from the hand (`Game::last_entrance`), and the build tells the bridge which end it is
   (`ex`); pipes unchanged.
4. game.rs `underground_pair`: the `"underground-belt"` arm becomes
   ```rust
   "underground-belt" => underground_hand::just_placed_partner(
       underground_hand::belt_partner(tile, facing, max, |t| found.get(&t).copied()),
       entity, tile, facing, self.last_entrance.as_ref()),
   ```
   The pipe arm is unchanged. Update its doc comment (~685-688) to say belts pair only with
   `last_entrance` (it must still be on the map, real or ghost, as `belt_partner` finds it) and pipes
   with any partner as before. Update the render comment at ~1870-1871 ("An underground belt that
   would pair with the entrance just built shows as its exit").
5. game.rs: add the `last_entrance` field (init `None` where `hand_seen: None` is).
   underground_hand.rs: add `note_built`: `*last = (!exit).then(|| (entity.to_string(), tile, dir % 4));`.
6. main.rs underground block (~998-1031), with `tile` and `dir` (0..3) as already computed there:
   - the `if pressed` branch:
     ```rust
     let exit = p.pair.is_some();
     let mut command = game.build_command(p, super_forced);
     set_exit(&mut command, exit);
     game.send(command);
     if can {
         underground_hand::note_built(&mut game.last_entrance, &p.entity, tile, dir, exit);
     }
     c.under_drag = can.then_some(start);
     ```
   - the drag pieces: replace the `if let Command::Build { force_exit, .. } ... = piece == Piece::BrokenExit;`
     lines with `let exit = piece != Piece::Entrance; set_exit(&mut command, exit);`, send it, then
     `underground_hand::note_built(&mut game.last_entrance, &p.entity, t, dir, exit);`.
   - the `else if can` branch: the same as the `if pressed` branch without the `if can` guard (it is
     already true) and with `c.under_drag = Some(start);`.
   - add `set_exit` below the function: `if let Command::Build { exit: e, .. } = command { *e = Some(exit); }`.
7. underground_drag.rs line 12: the doc's ``built with `force_exit` `` becomes ``built with `exit` Some(true)``.
8. game.rs test `a_partner_across_a_chunk_border_at_negative_tiles_is_found`: keep its two asserts
   (it tests `belt_partner`, which is unchanged).

Out of scope: the belt drag's auto-underground steps (`Step::Underground`, `GhostUnderground`,
`MoveExit` keep `exit: None`); pipe-to-ground pairing; `UndergroundDrag` itself; cases.json; the bridge.

Acceptance (unit tests to add in `underground_hand.rs`):
- `behind([2, -1], 1, 3) == [-1, -1]`; `behind([0, 0], 0, 2) == [0, 2]`; `behind([0, 0], 3, 1) == [1, 0]`.
- With `last = ("ub".to_string(), [-1, -1], 1)`:
  - `just_placed_partner(Some(3), "ub", [2, -1], 1, Some(&last)) == Some(3)`;
  - `just_placed_partner(Some(3), "ub", [2, -1], 1, None) == None` (an entrance already on the map);
  - `just_placed_partner(Some(2), "ub", [2, -1], 1, Some(&last)) == None` (another entrance, nearer);
  - `just_placed_partner(Some(3), "fast-ub", [2, -1], 1, Some(&last)) == None` (another kind);
  - `just_placed_partner(None, "ub", [2, -1], 1, Some(&last)) == None`;
  - with `last` facing 3 instead: `just_placed_partner(Some(3), "ub", [2, -1], 1, Some(&("ub".to_string(), [-1, -1], 3))) == None`.
- `note_built`: from `None`, an entrance ("ub", [4, 0], dir 1, exit false) gives
  `Some(("ub".to_string(), [4, 0], 1))`; then an exit ("ub", [8, 0], 1, true) gives `None`; an
  entrance with dir 5 is stored with dir 1.
- protocol: the new `exit: Some(false)` → `"ex": 0` test; existing tests pass with the renamed field.
- `cd client && CARGO_TARGET_DIR=target-<worktree> cargo test` passes; `cargo clippy --all-targets`
  adds no warnings; `grep -rn force_exit client/crates` prints nothing.
