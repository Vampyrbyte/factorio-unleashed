# Holding the drop key

One brief, HD1, client and one auto case, on branch `auto/held-drop` (from `auto/lay-floors`). No bridge change.

## What the game does

The user says holding Z drops several items. Measured 2026-12-24 in the hidden game (Z held for 4 seconds with 50 coal in the hand, every `on_player_dropped_item` logged): one item when the key goes down, then one every 10 ticks, with no longer first wait. A short tap drops one.

## HD1

**Files:** `client/crates/app/src/control.rs`, `client/crates/app/src/main.rs`, `tools/capture/cases.json`.

1. `control.rs`: `Controls` gets `pub drop: Option<Instant>`, when the held drop key last dropped, and
   ```rust
   /// The time between two drops while the drop key is held: 10 ticks (measured in the game).
   pub const DROP_EVERY: Duration = Duration::from_micros(166_667);
   /// Whether a held drop is due at `now`; then the next one is counted from when this one was due, so that late frames don't slow it down.
   pub fn drop_due(&mut self, now: Instant) -> bool;
   ```
   `drop_due`: false with `drop` None or less than `DROP_EVERY` since it. Else true, and `drop` moves on by `DROP_EVERY`, or to `now` when it is more than two of them behind (a stall drops one item, not a burst). `release_all` clears `drop`.
2. `main.rs`: a press of the drop key drops at once, as today, and sets `controls.drop = Some(now)`, also when nothing was sent. Letting go of its input (`kb.held`, whatever the modifiers) clears it, as do the map view key and the branch of `redraw` that isn't playing.
   In `redraw`, beside `fast_with_hand`: when `drop_due(now)` and the cursor is inside the window, the `drop_command` for the spot under the cursor in this frame is sent, so that the items follow the mouse. The code that makes the spot and sends the command is one function, used by the press and the hold.
   When the hand empties, `drop_command` gives None and nothing is sent.
3. `cases.json`, inserted before `play-tank-window`: `play-drop-held`, "needs play test", `at`, `clear`, `research` and the steel chest as in `play-drop-chest`, with 20 explosives on quickbar 1. Auto: mouse [0, -3], wait 500, tap `quick-bar-button-1`, wait 300, press `drop-cursor`, wait 1085, release `drop-cursor`, wait 500. The drops are due at 0, 167, 333, 500, 667, 833 and 1000 ms, the next at 1167, so 7:
   expect the steel chest at [0, -3] with contents explosives 7, inventory explosives -7, hand `explosives`, `"exact": false`. Controls: `quick-bar-button-1`, `drop-cursor`.
   Title: "Holding your drop item key keeps dropping items, six a second". Steps: "In our window, press your quickbar-1 key, hold the mouse over the chest north of you, and hold your drop item key for about a second." and "In Factorio's own window, hold the mouse over the chest: it holds about 7 explosives."

**Tests:** `drop_due`: not before 10 ticks, once at 10, six in the second after the press at 60 frames a second, one after a long stall, none after `release_all`.

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean; `auto.py --self-test` and a JSON parse pass; release build made. I run the cases in the game.
