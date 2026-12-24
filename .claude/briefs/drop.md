# Dropping an item (Z)

One brief, client and cases, on branch `auto/drop` (from `auto/fast-transfer`). The bridge has the command (`drop`); no change there.

## What the game does

- The control is `drop-cursor` ("Drop one item of what you are holding on the ground, on a belt, or into a machine"), default Z. One item of the hand's stack goes to the spot under the cursor, within the character's `drop_item_distance` (10).
- The bridge puts it into the entity there if it takes it, else on a belt or on the ground, and answers "Out of reach" beyond the distance.
- **Asked of the user:** what a held Z does. Until answered, one press drops one item.

## DR1: the drop key

**Files:** `client/crates/protocol/src/lib.rs`, `client/crates/app/src/keybinds.rs`, `client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`, `tools/capture/cases.json`.

**Steps:**
1. `keybinds.rs`: `Control::DropCursor` ("drop-cursor", default "Z"), in `ALL` and `DEFAULTS` (31 each).
2. `protocol/src/lib.rs`: `Command::Drop { item: String, x: i64, y: i64, slot: Option<u32> }` (the spot in 1/256 tile, the main inventory slot the hand holds it from), sent as `{"t":"drop","item","x","y"}` with `"hs"` when there is a slot.
3. `game.rs`: `pub fn drop_command(&mut self, at: [f64; 2]) -> Option<Command>`: None with an empty hand, or when the main inventory holds none of its item (a hand that builds ghosts). Otherwise the command at `at` (rounded to 1/256 tile), with
   `held_slot`. When `hand_left` is about this item, it goes down by one; at 0 the hand empties as after a fast transfer (hand, `hand_left` and `hand_seen` cleared, the given-away flag set). The rule is a private pure function,
   `fn after_drop(hand_left: Option<&(String, u32)>, item: &str) -> Option<u32>` (what is left, None when the count isn't known).
4. `main.rs`: in `hand_keys` (so not in the map view, nor while spectating), a press of the control sends `drop_command` for the cursor's spot, worked out as `redraw` does for hovering (`camera.screen_to_world(self.cursor, viewport)`), only with the cursor
   inside the window. It doesn't disturb a held build key.
5. `cases.json`, both `"exact": false`, "needs play test", `at` `-200,-280`, `clear` 12, `research` true:
   - `play-drop-chest`: 5 explosives, on quickbar 1; a steel chest at (0,-3). Auto: mouse on the chest, wait 500, tap quickbar 1, wait 300, tap `drop-cursor`, wait 300, tap it again, wait 500. Expect the chest with explosives 2, inventory explosives -2,
     `hand` "explosives".
   - `play-drop-ground`: 1 explosives, on quickbar 1. Auto: mouse at (3,-3), wait 500, tap quickbar 1, wait 300, tap `drop-cursor`, wait 500. Expect inventory explosives -1 and `hand` "". The play step also looks at the item lying on the ground in both windows.
   Play steps follow the four `play-fast-*` cases: "In our window, ..." for what to press, and "in Factorio's own window, hold the mouse over the chest" for what it holds.

**Tests:** the command's JSON with and without a slot; the control's default; `after_drop` (known count, another item's count, unknown, the last one).

**Out of scope:** a held key, the drop's flying animation, sounds.

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean. I then run all automatic cases.
