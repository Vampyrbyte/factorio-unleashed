# Fast transfer (Ctrl+click)

Two briefs. FT1 is the bridge (branch `auto/fast-transfer` in `/home/jim/repos/Unleashed-Bridge-ft`, from `auto/tiles-laid`), FT2 the client and the capture tools (branch `auto/fast-transfer` in this repo, from
`auto/ground-items`). They can be built at the same time.

## What the game does

- Controls (the game's own names): `fast-entity-transfer` "Transfers the held stack into the selected entity, or takes anything the entity has and transfers it to your inventory if the cursor is empty";
  `fast-entity-split`: the same with half. Defaults Ctrl + left and Ctrl + right mouse button.
- Held and dragged, it goes on with each entity the cursor comes to.
- **Assumed, asked of the user:** a stack that has all gone in leaves the hand empty (it doesn't refill, as it does when building), and a drag that began with an item never takes anything out.

The bridge has the command (`fast`), except that the client can't say how much the hand's stack holds during a drag: what the last entity took is known only when the next `slots` arrives. So the bridge reads it off the held slot.

## FT1 (bridge): the held slot says how much

**Files:** `mod/scripts/ui_actions.lua` (`M.fast`), `docs/PROTOCOL.md`, `tests/world/04_ui_logistics_space.py`.

**Steps:**
1. In `M.fast`, for a command with `item`, with `hs` over 0 and **without** `n`: exactly the stack in that main inventory slot is moved, in its own quality (half of it, rounded up, with `half` 1). Without `q` the quality is
   `puppet.held_quality(main, hs, item)`, and the count is that of `puppet.held_stack(main, hs, item, quality)`. When the slot holds something else or nothing, nothing moves and the answer is the existing `You have no ITEM` message.
   Applies to belts and to other entities. A `q` that is given is used as today.
2. A command with `n`, or without `hs`, behaves exactly as today.
3. `docs/PROTOCOL.md`: the `fast` row says so, and the comment above `M.fast` too.

**Tests** (beside "Ctrl+click with the held stack's slot (hs)", with `set_slot` / `slot_now` where they are defined, putting back what they change):
- two stacks of an item, 3 in slot A and 5 in slot B: `hs` A without `n` moves exactly 3 and leaves B alone; sent again, with A now empty, it moves nothing and gives the message;
- `half` 1 with 5 in the slot moves 3 and leaves 2 in that slot;
- a rare stack without `q` goes in as rare;
- the same onto a belt, if the fake game's belts take items in the tests that exist; else say in the report that it isn't tested.

**Acceptance:** `tools/run-tests.sh` as before (18 known failures in `tools/mock_server/test_mock_server.py`), each new check fails on the old code where it tests new behaviour.

## FT2 (client and capture tools): Ctrl+click

**Files:** `client/crates/protocol/src/lib.rs`, `client/crates/app/src/keybinds.rs`, `control.rs`, `game.rs`, `main.rs`, `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

**Steps:**
1. `keybinds.rs`: `Control::FastTransfer` ("fast-entity-transfer", default `CONTROL + mouse-button-1`) and `Control::FastSplit` ("fast-entity-split", default `CONTROL + mouse-button-2`), in `ALL` (30) and `DEFAULTS` (30).
2. `protocol/src/lib.rs`: `Command::Fast { target: Target, half: bool, held: Option<(String, u32)> }` (the held item and its main inventory slot, 1-based), sent as `{"t":"fast","u","p","x","y","half":0|1}` and, with `held`, `"item"` and
   `"hs"`. No `n` and no `q`: the bridge reads both off the slot (FT1).
3. `control.rs`:
   ```rust
   /// A fast transfer held down: Ctrl + click, dragged from entity to entity.
   #[derive(Debug, Clone, PartialEq)]
   pub struct FastDrag {
       pub half: bool,
       /// The item the hand held at the press: it is put in. None: the hand was empty, and items are taken out.
       pub item: Option<String>,
       /// The entity last sent, so each is sent once as the cursor comes to it.
       last: Option<Target>,
   }
   impl FastDrag {
       pub fn start(half: bool, item: Option<String>) -> Self;
       /// Whether to transfer with `target` now: when it isn't the one last sent, which it then becomes. The cursor over nothing changes nothing.
       pub fn due(&mut self, target: Option<Target>) -> Option<Target>;
   }
   /// The fast transfer a press of `input` with `mods` starts: Some(half). None when it isn't one of its controls.
   pub fn fast_mode(kb: &Keybinds, input: Input, mods: Mods) -> Option<bool>;
   ```
   `Controls` gets `pub fast: Option<FastDrag>`; `release_all` clears it.
4. `main.rs`, `input`, not while spectating:
   - A press for which `fast_mode` is Some, outside the map view and with a game, sets `controls.fast` (the item from `game.hand.item`), calls `stop_building` and does **not** start mining (Ctrl + right mouse button is also the mine button).
     Everything else an input does stays as it is.
   - Letting go of the input of either control (`kb.held`, whatever the modifiers) clears `controls.fast`. So does opening the map view.
   - Mining that is already held goes on; a build press during a fast transfer isn't possible with the default keys and needs no rule.
5. `main.rs`, in the frame, after `game.preview` is worked out and before `build_with_hand`: `fast_with_hand(game, &mut self.controls)`:
   - With `controls.fast` holding an item: only while the hand still holds that item and `held_slot(&game.world.main_slots, item)` is Some. Otherwise nothing is sent for the rest of the drag: it never turns into taking.
   - `due(game.hovered target)` gives the entity; send `Command::Fast` (`held` = the item and that slot, or None when the drag takes), and with an item tell the game: `game.fast_from(item, slot)`.
   - Where the not-playing branch clears the build, it clears `controls.fast` too.
6. `game.rs`: `fast_slot: Option<(String, u32)>`, set by `fast_from`. A new `pub fn hand_given_away(&mut self) -> bool`, called next to `hand_ran_out` (and like it followed by `stop_building` when true): when `fast_slot` is set
   and the hand holds that item, but the slot no longer does (empty, or another item), the hand is cleared, `fast_slot` and `hand_seen` become None, and it returns true. When the hand holds anything else, `fast_slot` becomes None.
   `build_with_hand` building anything also sets `fast_slot` to None (do it in `Game::send`'s caller for `Command::Build`, or in `send` itself, whichever is smaller), since a build that uses a stack up refills the hand from
   the inventory. The comment says all this. The rule itself is a private pure function with unit tests, as `ran_out` is.
7. Capture mod (`control.lua`): a `place` entry for an entity takes `"insert": [[ITEM, COUNT], ...]`, put in with `e.insert`; what doesn't fit is added to `missing` as "insert ITEM". Not for ghosts. In `state`, each real entity gets
   `contents`: item name to count over all its inventories (`e.get_max_inventory_index()`, `e.get_inventory(i)`, `get_contents()`), left out when empty. Document both.
8. `auto.py`: an expected entity may have `contents`; when it does, it must equal the entity's (missing counts as `{}`). `describe` shows it. A test in the file's own self-test.
9. `cases.json`, all with status "needs play test", `clear` 12, `research` true, `at` `-200,-280`, a line each, `play` steps of one or two sentences that name the keys as the other cases do ("your fast entity transfer key"),
   and `controls` with the controls used:
   - `play-fast-put`: 50 coal in the inventory and on the quickbar (slot 1); three stone furnaces in a row 3 tiles north, 3 tiles apart. Auto: tap quickbar 1, mouse on the first, press `fast-entity-transfer`, wait 500, release. Expect the first
     furnace with 50 coal and the others with none, `inventory` coal -50 and `hand` "".
   - `play-fast-take`: two steel chests 3 tiles north, 4 tiles apart, one with 100 iron plates and one with 30 copper plates; hand empty. Auto: press on the first, wait 300, mouse to the second, wait 300, release. Expect both chests empty
     (`"contents": {}`), inventory +100 and +30.
   - `play-fast-split`: 50 iron plates on quickbar 1, a steel chest 3 tiles north, and a tree-free floor. Auto: tap quickbar 1, press `fast-entity-split` on the chest, wait 500, release. Expect 25 in the chest, the chest still standing, inventory -25,
     `hand` "iron-plate".
   - `play-fast-drag-runs-out`: 50 coal on quickbar 1 and a second stack of 50 in the inventory; a steel chest 3 tiles north-west and a wooden chest holding 10 stone 3 tiles north-east. Auto: press on the steel chest, wait 500, mouse to the
     wooden chest, wait 500, release. Expect 50 coal in the steel chest, 10 stone still in the wooden one, inventory coal -50, `hand` "".
   Use the way existing auto cases write an empty hand in `hand`; check `auto.py` for it.

**Tests:** the command's JSON with and without `held`; the two controls' defaults and a config that rebinds them; `fast_mode` for both controls and for a plain click; `FastDrag::due` (once per entity, nothing over nothing, again on coming back to
an entity after another one); a fast press doesn't start mining or building, if `main.rs`' input can be tested as it is, else through the functions in `control.rs`; the hand rule's cases (slot emptied, slot now another item, slot still holding some,
hand changed, no transfer made).

**Out of scope:** drawing the held item's icon at the cursor, flying text, sounds, and quality in the client's slots.

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean; `auto.py`'s self-test passes. The tester then runs all automatic cases with both branches.
