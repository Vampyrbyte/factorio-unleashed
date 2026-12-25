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
| assembling machine 2 without a recipe | nothing | nothing | nothing | nothing | never |

- So the direction is reflected: V gives `(8 - dir) mod 16`, H gives `(16 - dir) mod 16`.
- Which ones mirror is in the data: `use_mirroring` (chemical plant, refinery, pumpjack, electric mining drill: true; assembling machines: absent). The prototype docs' defaults: true for inserters and mining drills; for crafting machines (assembling-machine, furnace, rocket-silo) true if they have `vector_to_place_result`, else false. No other type has the field.
- The storage tank has `two_direction_only`: true. (So have generators, which look the same turned half round, and the game keeps those at 0 or 4 itself.)
- What we do now is wrong: V always turns and H never does, whatever the facing; things without fluid boxes don't flip; assembling machines, pumps and boilers mirror.

The game flips a placed building with `LuaEntity.flip{horizontal = BOOLEAN, by_player = PLAYER}`, returning whether it did (docs: "Flips this entity"; check its call format in runtime-api.json).

## FP1: the bridge flips with the game's own call

1. `mod/scripts/ui_actions.lua`, `M.flip(cmd)`: the target must be of the character's force, as `puppet.rotate` checks. `e.flip` with `horizontal = cmd.v ~= 1` and `by_player = as_player.by(c)` (as `puppet.rotate` does it), in a pcall. False or an error: the message "This can't be flipped", as now. On success `tracker.rotated(e)` (an underground's other end) and `tracker.changed(e)` as far as each is needed for the `upd` with `d` and `mr` to go out once; look at what `puppet.rotate` and today's flip get from them. No writing of `mirroring` or `direction` any more. Ghosts: whatever `e.flip` does.
2. `docs/PROTOCOL.md`: the `flip` row: `v` 1 vertical, 0 horizontal, flipped as the game does (`LuaEntity.flip`): the direction reflected, mirrored where the prototype mirrors.
3. The fake's entities get `flip` with the table's rule; `04_ui_logistics_space.py` and `18_mirror.py` adapted; a test of V and H on an east-facing mirroring entity, on a belt (turns, no `mr`), and on something that can't flip (the message).

## FP2: the client's hand, and flipping what is under the cursor

1. `assets/src/building.rs`: `BuildProto::flippable` is replaced by `pub mirrors: bool` (from `use_mirroring` with the defaults above, by prototype type) and `pub chiral_half: bool`: a `storage-tank` with `two_direction_only`. Tests for the defaults and the field.
2. `app/src/hand.rs`, `Hand::flip(vertical, db)`: without an entity item nothing. `mirrors`: toggles `mirror`. `chiral_half`: `dir = 4` when `dir % 8 == 0`, else 0. Otherwise, when `rotation > 0`, the reflection above. Entities with `rotation` 0 keep their direction.
3. `game.rs`: the two uses of `flippable` use `mirrors`.
4. `protocol/src/lib.rs`: `Command::Flip { target: Target, vertical: bool }`, `{"t": "flip", "u", "p", "x", "y", "v": 0 or 1}`, sent as `Command::Rotate` is and listed where it is.
5. `main.rs`, `hand_keys`: as rotate does: with an item in the hand (whatever it is) the hand flips; with an empty hand, H and V over the hovered entity send `Command::Flip`. `flip_hand` returns whether the hand took the key, as `rotate_hand` does.
6. While belts are dragged, a flip of the hand is what `flip_hand` makes of it; nothing more.
7. Cases (tools/capture/cases.json, in the file's layout):
   - `play-build-machine-flip`: an assembling machine doesn't mirror when it has no recipe: its `expect` entity without `mirror` (the judge compares `mirror`, false when left out: check), title and play text to match: pressing the flip key does nothing to it, as in the game.
   - `play-flip-vertical`: with a chemical plant instead: V on a north-facing one gives `dir` 8 and `mirror` true. Title "Your flip-vertical key flips a held chemical plant top to bottom".
   - new `play-flip-turned`: a chemical plant turned once (east): V, build, H, build at another spot: first `dir` 4 mirrored, then `dir` 12 not mirrored.
   - new `play-flip-belt`: a held belt (north), V, build: `dir` 8.
   - new `play-flip-placed`: empty hand, a chemical plant placed facing north, the mouse on it, tap `flip-vertical`: `dir` 8, mirrored.
   Each with a short `play` text in the other cases' style. The assembling machine 2 in `play-flip-vertical`'s text goes.
8. Tests: the whole table as `Hand::flip` tests; the command's JSON; the key goes to the hand or the hovered entity.

Checks: fmt, clippy, all tests, `auto.py --self-test`, then `build --release`. No Factorio run.
