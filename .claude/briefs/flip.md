# Flipping (H and V) as the game does it

- **FP1** (bridge): branch `auto/flip`, worktree `Unleashed-Bridge-rs` (from `auto/respawn`). One commit.
- **FP2** (client): branch `auto/last-tests`, worktree `rs`, `CARGO_TARGET_DIR=client/target-rs`. One commit.

## Measured in the game (2.1, 2026-12-25, real key presses, each building built from the cursor)

Directions are 16-way (0 north, 4 east, 8 south, 12 west).

| held | vertical flip (V) at 0/8 | V at 4/12 | horizontal flip (H) at 0/8 | H at 4/12 | mirrors |
|---|---|---|---|---|---|
| chemical plant, oil refinery, inserter | turns to the opposite | stays | stays | turns to the opposite | toggles at every flip |
| belt, splitter, pump, boiler, pipe-to-ground | turns to the opposite | stays | stays | turns to the opposite | never |
| storage tank | 0 becomes 4 and 4 becomes 0, for V and H alike | | | | never |
| assembling machine 2 without a recipe | what is built always faces 0; the hand itself still turns as a belt does (the next item held is turned) | | | | never |

- So the direction is reflected: V gives `(8 - dir) mod 16`, H gives `(16 - dir) mod 16`.
- Which ones mirror is in the data: `use_mirroring` (chemical plant, refinery, pumpjack, electric mining drill: true; assembling machines: absent). The prototype docs' defaults: true for inserters and mining drills; for crafting machines (assembling-machine, furnace, rocket-silo) true if they have `vector_to_place_result`, else false. No other type has the field.
- The storage tank has `two_direction_only`: true. (So have generators, which look the same turned half round, and the game keeps those at 0 or 4 itself.)
- What we do now is wrong: V always turns and H never does, whatever the facing; things without fluid boxes don't flip; assembling machines, pumps and boilers mirror.

- The pipette (Q) keeps it: a mirrored chemical plant or inserter facing east, pipetted, is built facing east and mirrored.
- `e.flip` on placed buildings gives the same table (measured for V and H at 0 and 4: chemical plant, inserter, pumpjack, electric mining drill, belt, storage tank, boiler, steam engine). An assembling machine 2 with a fluid recipe turns and never mirrors; without a recipe, and for a steel chest, it returns false and changes nothing. `on_player_flipped_entity` is raised once when it returns true.

The game flips a placed building with `LuaEntity.flip{horizontal = BOOLEAN, by_player = PLAYER}`, returning whether it did (docs: "Flips this entity"; check its call format in runtime-api.json).

## FP1: the bridge flips with the game's own call

1. `mod/scripts/ui_actions.lua`, `M.flip(cmd)`: (`target()` already checks the force.) `e.flip` with `horizontal = cmd.v ~= 1` and `by_player = as_player.by(c)` (as `puppet.rotate` does it), in a pcall. False or an error: the message "This can't be flipped", as now. On success `tracker.rotated(e)` only (it calls `changed` itself), so one `upd` goes out. No writing of `mirroring` or `direction` any more. Ghosts: whatever `e.flip` does.
2. `docs/PROTOCOL.md`: the `flip` row: `v` 1 vertical, 0 horizontal, flipped as the game does (`LuaEntity.flip`): the direction reflected, mirrored where the prototype mirrors.
3. The fake's entities get `flip`: an `assembling-machine-*` without a recipe and anything not rotatable return false; `inserter` reflects the direction and toggles `mirroring`; a `storage-tank` swaps 0 and 4; the rest only reflect. It raises `on_player_flipped_entity` when true. The mirroring tests in `04_ui_logistics_space.py` and `18_mirror.py` use an inserter; a test of V and H on an east-facing mirroring entity, on a belt (turns, no `mr`), and on an `assembling-machine-1` without a recipe (the message); exactly one `upd` a flip.

## FP2: the client's hand, and flipping what is under the cursor

1. `assets/src/building.rs`: `BuildProto::flippable` is replaced by `pub mirrors: bool` (from `use_mirroring` with the defaults above, by prototype type) and `pub chiral_half: bool`: a `storage-tank` with `two_direction_only`. Tests for the defaults and the field.
2. `app/src/hand.rs`, `Hand::flip(vertical, db)`: without an entity item nothing. `mirrors`: toggles `mirror`. `chiral_half`: `dir = 4` when `dir % 8 == 0`, else 0. Otherwise, when `rotation > 0`, the reflection above. Entities with `rotation` 0 keep their direction. `Hand::flip(..) -> bool`: true when the hand holds any item, also when nothing changes. `Hand::pipette` also takes the entity's `mirror` and keeps it (`mirror && mirrors`), from `Entity::mirror` in `game.rs`.
3. `game.rs`: the two uses of `flippable` use `mirrors`.
4. `protocol/src/lib.rs`: `Command::Flip { target: Target, vertical: bool }`, `{"t": "flip", "u", "p", "x", "y", "v": 0 or 1}`, sent as `Command::Rotate` is and listed where it is.
5. `main.rs`, `hand_keys`: as rotate does: with an item in the hand (whatever it is) the hand flips; with an empty hand, H and V over the hovered entity send `Command::Flip`. `Game::flip_hand(..) -> bool` returns what `Hand::flip` does, false without build data. The choice is a pure `fn flip_command(hand_took: bool, hovered: Option<Target>, vertical: bool) -> Option<Command>`, used by `hand_keys` and tested.
6. While belts are dragged, a flip of the hand is what `flip_hand` makes of it; nothing more.
7. Cases (tools/capture/cases.json, in the file's layout):
   - `play-build-machine-flip`: `expect` `"dir": 0, "mirror": false` (the judge only compares a `mirror` that is given); title and play text to match: the flip key does nothing to an assembling machine without a recipe, as in the game.
   - `play-flip-vertical`: with a chemical plant instead of the assembling machine: `"dir": 8, "mirror": true`. Title "Your flip-vertical key flips a held chemical plant top to bottom". Its text about the assembling machine goes.
   - new `play-flip-turned` (at `-200,-280`, clear 12, research, 2 chemical plants, quickbar): tap `quick-bar-button-1`, wait 300, tap `rotate`, wait 200, tap `flip-vertical`, mouse `[-3,-4]`, wait 500, tap `build`, wait 500, tap `flip-horizontal`, mouse `[3,-4]`, wait 500, tap `build`, wait 500. Expect plants at (-3,-4) `dir` 4 `mirror` true and at (3,-4) `dir` 12 `mirror` false.
   - new `play-flip-belt`: quickbar 1 (transport belts), wait 300, tap `flip-vertical`, mouse `[0,-4]`, wait 500, tap `build`, wait 500. Expect (0,-4) `dir` 8 `mirror` false.
   - new `play-flip-placed`: `place` a chemical plant at (0,-4) `dir` 0; mouse `[0,-4]`, wait 500, tap `flip-vertical`, wait 500. Expect `dir` 8, `mirror` true.
   - new `play-pipette-flipped`: 2 chemical plants in the inventory, one placed at (-3,-4) `dir` 0; mouse on it, wait 500, tap `flip-horizontal`, wait 500, tap `pipette`, mouse `[3,-4]`, wait 500, tap `build`, wait 500. Expect both plants `dir` 0, `mirror` true.
   Each with a short `play` text in the other cases' style. The assembling machine 2 in `play-flip-vertical`'s text goes.
8. Tests: the whole table as `Hand::flip` tests; the command's JSON; `flip_command`; the pipette with and without a mirrored entity. `BuildProto` is also built by hand in `place_spots.rs` and `placement.rs`, and tests in `building.rs`, `hand.rs` and `game.rs` name `flippable`.

Checks: fmt, clippy, all tests, `auto.py --self-test`, then `build --release`. No Factorio run.
