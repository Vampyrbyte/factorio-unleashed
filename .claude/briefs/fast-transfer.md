# Fast transfer (Ctrl+click)

Three briefs. FT1 is the bridge (branch `auto/fast-transfer` in `/home/jim/repos/Unleashed-Bridge-ft`, from `auto/tiles-laid`), FT2 the client and FT3 the capture tools (both on branch `auto/fast-transfer` in this repo, from
`auto/ground-items`). FT1 can be built at the same time as FT2; FT3 comes after FT2.

## What the game does

- Controls (the game's own names): `fast-entity-transfer` "Transfers the held stack into the selected entity, or takes anything the entity has and transfers it to your inventory if the cursor is empty";
  `fast-entity-split`: the same with half. Defaults Ctrl + left and Ctrl + right mouse button.
- Held and dragged, it goes on with each entity the cursor comes to.
- **Assumed, asked of the user:** a stack that has all gone in leaves the hand empty (it doesn't refill, as it does when building), and a drag that began with an item never takes anything out.

The bridge has the command (`fast`), but nobody knows how much is left in the hand: the client's hand is only an item, and in the bridge it is part of the main inventory, which the game may sort at any time (its setting "Always
keep player's main inventory sorted"), so an emptied slot can hold another stack of the same item a moment later. So the bridge counts the hand's stack down during a drag and tells the client what is left.

## FT1 (bridge): a drag spends one stack

**Files:** `mod/scripts/ui_actions.lua` (`M.fast`), `tools/protocol.py`, `docs/PROTOCOL.md`, `tests/world/04_ui_logistics_space.py`.

**Steps:**
1. `fast` gets an optional `g`, a whole number over 0 that names a drag. It only matters with `item`.
   - With `g` **and** `n`, a drag starts: `storage.f3d.fast_hand = { g = g, item = item, q = quality, left = n }`. `quality` is `q` when given, else `puppet.held_quality(main, hs, item)`, else normal. An earlier drag's record is replaced.
   - With `g` and no `n`, the drag goes on: when the record's `g` and `item` are the command's, its `q` and `left` are used; otherwise nothing is done, without a message.
   - The amount to put in is `min(left, what the main inventory has of the item in that quality)`, with `half` 1 half of that, rounded up. With `left` 0 nothing is done, without a message.
   - After it, `left` goes down by what went in, on belts and other entities alike. If anything went in, `{"t":"fst","g":g,"left":left}` is sent with `transport.send_reliable_priority`, before the `slots`.
   - The items come off with `puppet.take_held` as now, with the command's `hs`.
   - A drag that starts out of reach or on nothing still leaves its record, so the next entity goes on with it: write the record before those checks.
2. A command without `g` behaves exactly as today.
3. `docs/PROTOCOL.md`: the `fast` row and a row for `fst` in the table of messages the bridge sends, with `R` in its second column. `tools/protocol.py`: `fst` in
   `RELIABLE`, with a check that `g` and `left` are whole numbers, as other messages have (the test harness checks every message against it). The comment above `M.fast` too.

**Tests** (beside "Ctrl+click with the held stack's slot (hs)", with `set_slot` / `slot_now` where they are defined, putting back what they change; two chests in reach):
- stacks of 3 and 5 of an item: `g` 1, `n` 3 into the first chest moves 3 and says `left` 0; `g` 1 without `n` on the second chest moves nothing, although 5 are still in the inventory;
- `n` 5, `half` 1 moves 3 and says `left` 2; going on with `half` 1 moves 1 and says `left` 1;
- a chest that takes only part of the stack: `left` is the rest, and the next chest gets exactly that;
- a start that is out of reach, then the same `g` on a chest in reach: that one gets the stack;
- a `g` that isn't the record's, without `n`, moves nothing; a new `g` with `n` starts afresh;
- a rare stack without `q` goes in as rare;
- the first case with a belt as the first entity (the fake game's belts take items: `tests/world/07_belt_sim_switches.py` does this through `fast`).

**Acceptance:** `tools/run-tests.sh` as before (18 known failures in `tools/mock_server/test_mock_server.py`).

## FT2 (client): Ctrl+click

**Files:** `client/crates/protocol/src/lib.rs` and `messages.rs`, `client/crates/app/src/keybinds.rs`, `control.rs`, `game.rs`, `main.rs`.

**Steps:**
1. `keybinds.rs`: `Control::FastTransfer` ("fast-entity-transfer", default `CONTROL + mouse-button-1`) and `Control::FastSplit` ("fast-entity-split", default `CONTROL + mouse-button-2`), in `ALL` (30) and `DEFAULTS` (30).
2. `protocol/src/lib.rs`:
   ```rust
   /// The hand's stack a fast transfer puts in.
   #[derive(Debug, Clone, PartialEq, Eq)]
   pub struct HeldStack {
       pub item: String,
       /// The main inventory slot (1-based) it is in.
       pub slot: u32,
       /// Names the drag: the bridge counts the stack down over its entities.
       pub drag: u32,
       /// How many the hand holds, on a drag's first entity only.
       pub count: Option<u32>,
   }
   ```
   and `Command::Fast { target: Target, half: bool, held: Option<HeldStack> }`, sent as `{"t":"fast","u","p","x","y","half":0|1}` and with `held` also `"item"`, `"hs"`, `"g"` and, with a count, `"n"`. In `messages.rs`:
   `ServerMsg::FastLeft { drag: u32, left: u32 }` from `{"t":"fst","g","left"}`. `World` ignores it, in its list of messages ignored there.
3. `control.rs`:
   ```rust
   /// A fast transfer held down: Ctrl + click, dragged from entity to entity.
   #[derive(Debug, Clone, PartialEq)]
   pub struct FastDrag {
       pub half: bool,
       /// The item the hand held at the press: it is put in. None: the hand was empty, and items are taken out.
       pub item: Option<String>,
       /// Whether an entity was sent yet: the first one names the stack's size.
       pub started: bool,
       /// The entity last sent, so each is sent once as the cursor comes to it.
       last: Option<Target>,
   }
   impl FastDrag {
       pub fn start(half: bool, item: Option<String>) -> Self;
       /// The entity to transfer with now: `target` when it isn't the one last sent, which it then becomes. The cursor over nothing changes nothing.
       pub fn due(&mut self, target: Option<Target>) -> Option<Target>;
   }
   /// The fast transfer a press of `input` with `mods` starts: Some(half). None when it isn't one of its controls.
   pub fn fast_mode(kb: &Keybinds, input: Input, mods: Mods) -> Option<bool>;
   /// Whether a press of `input` with `mods` starts mining: the mine control whatever the modifiers, but not a fast transfer (Ctrl + right mouse button is both).
   pub fn mines(kb: &Keybinds, input: Input, mods: Mods) -> bool;
   ```
   `Controls` gets `pub fast: Option<FastDrag>`; `release_all` clears it.
4. `main.rs`, `App::input`, not while spectating:
   - The mine block keeps its release as it is; a press sets `c.mine` to `mines(..) && !c.map`.
   - A press for which `fast_mode` is Some, outside the map view and with a game, sets `controls.fast` with the item from `game.hand.item` and calls `stop_building`.
   - Letting go of the input of either control (`kb.held`, whatever the modifiers) clears `controls.fast`. So does the map view key, beside its `stop_building`.
5. `game.rs`: the size of the hand's stack, known only after a fast transfer. `fast_drag: u32` (the last drag's number), `fast_item: Option<String>` (the item it puts in, set with it) and `hand_left: Option<(String, u32)>` (the item, and how many of it the hand still holds).
   - `pub fn fast_command(&mut self, drag: &FastDrag, target: Target) -> Option<Command>`: taking (`drag.item` None): `held` None. Putting: None unless the hand still holds that item and `held_slot(&self.world.main_slots, item)` is Some. For
     an entity that is the drag's first, `fast_drag` goes up by one and `count` is `hand_left`'s number when it is about this item, else the count in that slot. The caller sets `drag.started` when it sends.
   - The rules are two private functions:
     ```rust
     #[derive(Debug, PartialEq, Eq)]
     enum FastLeft { Ignore, Keep(u32), Empty }
     /// What the bridge's count of the stack left after a fast transfer does to the hand: nothing when it is about an earlier drag, or the hand holds another item by now.
     fn fast_left(hand: Option<&str>, sent: Option<&str>, drag: u32, current: u32, left: u32) -> FastLeft;
     /// How many a new drag starts with: what the hand is known to hold of `item`, else its slot's count.
     fn drag_count(hand_left: Option<&(String, u32)>, item: &str, slot_count: u32) -> u32;
     ```
   - `ServerMsg::FastLeft`, by `fast_left` (`current` is `fast_drag`, `sent` is `fast_item`): `left` over 0 sets `hand_left` to (the hand's item, `left`); 0 clears the hand and `hand_left`, sets `hand_seen` to None and `hand_given_away: bool` to true.
     Handle it where `game.rs` handles `PickedUp`.
   - `pub fn take_hand_given_away(&mut self) -> bool` returns the flag and resets it.
   - `pub fn forget_hand_left(&mut self)` sets `hand_left` to None.
6. `main.rs`, `redraw`:
   - Where `hand_ran_out()` stops building: also when `take_hand_given_away()` is true, and in both cases log `hand: empty`, as `hand_keys` logs it (call both; don't let `||` skip one).
   - After `turn_with_hand`, before `build_with_hand`: with `controls.build` Some, `game.forget_hand_left()` (building refills the hand from the inventory). In `hand_keys`, when the hand's item changed, too.
   - Then `fast_with_hand(game, &mut self.controls)`: with `controls.fast` Some, `due` for the hovered entity's target, and `fast_command`'s result is sent. A drag that began with an item never takes: `fast_command` gives None once the hand is
     empty.
   - The branch that isn't playing clears `controls.fast` too.

**Tests:** the command's JSON without `held`, with a count and without one; reading `fst`; the two controls' defaults and a config that rebinds them; `fast_mode` for both controls and a plain click; `mines` for a plain right click, with Shift
and with Ctrl; `FastDrag::due` (once per entity, nothing over nothing, again on coming back to an entity after another one). `fast_left`: none left empties, some left
keeps, and an earlier drag's number, an empty hand or another item in it is ignored. `drag_count`: the known number, and the slot's count when nothing or another item is known.

**Out of scope:** drawing the held item's icon at the cursor, flying text, sounds, and quality in the client's slots.

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean.

## FT3 (capture tools): what is in a chest, and the cases

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

**Steps:**
1. `control.lua`: a `place` entry for an entity takes `"insert": [[ITEM, COUNT], ...]`, put in with `e.insert`; what doesn't fit is added to `missing` as "insert ITEM". Not for ghosts. In `state`, each real entity gets `contents`: item name to
   count over all its inventories (`e.get_max_inventory_index()`, `e.get_inventory(i)`, `get_contents()`; an index whose inventory is nil is skipped), left out when empty. Document both.
2. `auto.py`: an expected entity may have `contents`; when it does, it must equal the entity's (missing counts as `{}`). `describe` shows it. Checked in the file's own `--self-test`.
3. `cases.json`, a line each, all with status "needs play test", `clear` 12, `research` true, `at` `-200,-280`, `play` steps of one or two sentences that name the keys as the other cases do ("your fast entity transfer key") and place things
   relative to the player, `controls` with those used, `expect` with `"exact": false`. Every auto script starts with a mouse step and a wait of 500 ms, and ends with a wait of 500 ms. Stacks that must be known use items nothing else gives
   (the player starts with iron plates): steel plates (stacks of 100) and explosives (stacks of 50).
   - `play-fast-put`: items explosives 50, on quickbar 1; steel chests at (-3,-3) and (0,-3). Auto: tap `quick-bar-button-1`, press `fast-entity-transfer` over the first, wait 500, release. Expect the first with explosives 50, the second with
     `"contents": {}`, inventory explosives -50, `hand` "".
   - `play-fast-take`: steel chests at (-3,-3) with 100 copper plates and at (3,-3) with 30 stone bricks; hand empty. Auto: press over the first, wait 500, mouse to the second, wait 500, release. Expect both `"contents": {}`, inventory
     copper-plate +100 and stone-brick +30.
   - `play-fast-split`: items steel plates 50, on quickbar 1; a steel chest at (0,-3). Auto: tap quickbar 1, press `fast-entity-split`, wait 1000, release, wait 500, press it again, wait 500, release. Expect the chest still there with steel-plate 38
     (25, then 13), inventory steel-plate -38, `hand` "steel-plate".
   - `play-fast-drag-runs-out`: items explosives 100 (two stacks), on quickbar 1; a steel chest at (-3,-3), and a wooden chest at (3,-3) with 10 stone bricks. Auto: tap quickbar 1, press `fast-entity-transfer` over the first, wait 500, mouse
     to the second, wait 500, release. Expect the first with explosives 50, the second with stone-brick 10 and nothing else, inventory explosives -50, `hand` "".
   The inventory is compared before and after the script, with what `setup` gives already in it. Items left over from an earlier case would join the stacks: `play_setup` first takes out of the player's main inventory every item that the
   setup's `items` name, so each count is the setup's own. Document it.

**Acceptance:** `python3 tools/capture/auto.py --self-test` and a JSON parse pass; I then run all automatic cases with both branches.
