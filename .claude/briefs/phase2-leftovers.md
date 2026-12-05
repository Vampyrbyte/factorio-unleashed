# Phase 2 leftovers: task briefs

Everything is on branch `leftovers` (from `main`). See PLAN.md, "Phase 2", "To do later".

**What was decided (with the user, 2026-12-05):** the start-up flicker has two causes, and the user
saw both.
- **Sprites:** pictures load the first time they're needed, so things blink until their frames come.
  Fix all three ways: hold the first picture of the world (black) until what's on screen has loaded
  (at most 5 s); when an animated layer is first needed, ask for all its frames at once; movers keep
  their last picture while a new one loads, as other entities already do.
- **Splitters:** the client doesn't know which output the game's alternation will use next. Until it
  has seen the game's answer for a splitter side, it **waits for the game**: it doesn't send items
  across, and each item shows on its output when the bridge's read puts it there.

**Order:** SU1 and SW1 in parallel (different files). Then tester, user look.py.

Running cargo in a worktree: `export CARGO_TARGET_DIR=<worktree>/target-own` (a shared target serves
stale builds across worktrees). Checks for both: `cargo test -p unleashed-app`, `cargo clippy
--workspace --all-targets -- -D warnings` clean, `cargo fmt --check` clean.

## SU1: No blinking sprites at start-up

Goal: the window shows black until the first view's sprites and terrain have loaded (at most 5 s
after the graphics and the bridge are ready); an animated layer's frames are all asked for together;
movers keep their last picture while a new one loads.

Context: `client/crates/app/src/graphics.rs` (`push_frame`, `pick_rect`, `last_drawn`,
`LAST_DRAWN_LIMIT`, `request`, `place`'s main layers loop near "(Not for movers: ..."),
`client/crates/app/src/movers.rs` (`MoverLook`, `mover_look`), `client/crates/app/src/game.rs`
(`scene`: `mover_poses`, the mover draw loop "for (proto, pose, look) in &mover_poses", the controlled
character's draw; `look_of`; `connected`, `graphics_ready`, `pending_sprites`, `terrain_pending`),
`client/crates/app/src/main.rs` (the frame: `game.scene(...)` then `renderer.draw(frame, ...)`),
`client/crates/render/src/lib.rs` (`draw`, `encode`, how `encode` makes the frame texture's view),
`client/crates/assets/src/graphics.rs` (`Layer`, `LayerAnim`).

Files: `client/crates/app/src/graphics.rs`, `client/crates/app/src/movers.rs`,
`client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`, `client/crates/render/src/lib.rs`.

Interfaces:
```rust
// render/src/lib.rs, Renderer:
/// Clears an acquired frame to black and presents it (nothing else drawn).
pub fn draw_blank(&mut self, frame: Frame);

// movers.rs, MoverLook gets a last field:
/// The mover's unit number (the player's character's for the player), so its pictures can be kept
/// while new ones load. 0: none.
pub unit: u64,

// graphics.rs: last_drawn keeps the size each picture was drawn at
last_drawn: HashMap<(i64, i64, u16), (SpriteRect, [f32; 2])>,

// game.rs
/// Start-up: the window stays black until the first view has loaded.
enum Reveal { Waiting { since: Option<std::time::Instant> }, Shown }
// Game gets `reveal: Reveal` (starts `Waiting { since: None }`) and:
/// Whether the world is drawn yet. Until it is, `main.rs` shows black (see `Reveal`).
pub fn revealed(&mut self, now: std::time::Instant) -> bool;

/// Whether the first view can be shown: everything on screen has loaded, or the wait is over.
/// `waited`: time since the graphics and the bridge were both ready (None: not both ready yet).
fn reveal_now(has_chunks: bool, pending_sprites: usize, terrain_pending: usize, waited: Option<std::time::Duration>) -> bool;
const REVEAL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
```

Steps:
1. **Whole animations.** In `push_frame`, before `self.request(rect)`: if `layer.anim` is Some and
   `layer.rect` is not in `self.regions` yet (never asked for), call `self.request(f)` for every `f` in
   `anim.frames`. (`frames[0]` is `layer.rect`, so this happens once per layer.)
2. **Last pictures keep their size.** Change `last_drawn` to store `(SpriteRect, [f32; 2])`: the rect
   and the `size` it was pushed with. In `push_frame`, when the picture chosen is the kept one (not
   `rect` and not `layer.rect`), push it with its stored size instead of `size`. Store `(chosen, size
   used)` as now (only when it changed). `pick_rect` keeps its signature: pass it `kept.map(|(r, _)| r)`.
3. **Movers keep theirs.** Add `unit: u64` to `MoverLook` (`mover_look` sets 0; fix any literal in
   tests). In `game.rs`, `mover_poses` takes the mover's unit (`*u`) into its look:
   `look.map(|l| MoverLook { unit: *u, ..l })`; the controlled character's look gets the player's unit
   (`w.player`'s `.0`) the same way. In `place`'s layers loop, the `last` key becomes:
   `match e.mover { Some(m) if m.unit != 0 => Some((m.unit as i64, i64::MIN, i as u16)), Some(_) => None,
   None => Some((e.x, e.y, i as u16)) }` (update the comment: keyed by unit, a mover's key stays put as
   it moves). `i64::MIN` is never an entity's y, so mover keys can't clash with placed entities.
4. **draw_blank.** In `render/src/lib.rs`, `draw_blank`: create a command encoder, begin one render pass
   on the frame texture's view (made the way `encode` makes it) with `LoadOp::Clear(wgpu::Color::BLACK)`
   and `StoreOp::Store`, end it, submit, present.
5. **Reveal.** `reveal_now` returns true when `waited` is Some and either `waited >= REVEAL_WAIT`, or
   `has_chunks && pending_sprites == 0 && terrain_pending == 0`; false when `waited` is None.
   `revealed(now)`: if `Shown`, true. Else, when `self.connected() && self.graphics_ready() &&
   self.world.tick > 0` (the bridge's welcome is in) and `since` is None, set `since = Some(now)`. Then
   call `reveal_now(!self.world.chunks.is_empty(), self.pending_sprites(), self.terrain_pending(),
   since.map(|s| now - s))`; if true, set `Shown`, log `log::info!("first view shown after {:.0} ms
   ({} sprites still loading)", ms, pending)` and return true. (Check `World`'s field for the tick;
   if `tick` is not 0-before-welcome, use the field `connected()` already relies on instead, and say so
   in the commit message.)
6. **main.rs.** Keep everything up to and including `game.scene(...)` as it is (the scene must still run
   so its sprites are asked for). Then, where `renderer.draw(frame, &view, sprites, boxes)` is called:
   when there is a game and `game.revealed(now)` is false, call `renderer.draw_blank(frame)` instead.
   Offline (no game) and `offscreen.rs` are unchanged.

Out of scope: the belt simulation; the loader; preloading a mover's other poses or orientations;
the offscreen wait (it already waits for the sprites).

Acceptance:
- Unit tests in `game.rs` for `reveal_now`: `(true, 0, 0, Some(0 ms))` → true; `(true, 3, 0, Some(1 s))`
  → false; `(true, 0, 2, Some(1 s))` → false; `(false, 0, 0, Some(1 s))` → false; `(true, 3, 2, Some(5
  s))` → true; `(true, 0, 0, None)` → false.
- Existing `pick_rect` tests pass unchanged.
- `cargo run --release -p unleashed-app -- --help` still runs (no live check: the tester runs it later).

## SW1: Splitters wait for the game until they know its alternation

Goal: a full splitter's side that alternates doesn't send items across until a read of one of its
outputs has shown which output the game used last; from then on it alternates as now.

Context: `client/crates/app/src/belt_sim.rs`: `BeltSim` (`toggle`, `learned`, `crossed`, `hinted`,
`where_uid`), `hand_on_split`, `learn_half`, `apply_read` (the block "An item read on a splitter's
output shows which output the game sent it to"), `split_output`, `unit_of`, `line_of`,
`is_lane_splitter`; the tests `splitter`, `feed`, `uids`, `splitter_alternates_between_its_outputs`,
`item_leaving_each_output_stays_on_it`.

Files: `client/crates/app/src/belt_sim.rs` only.

Interfaces:
```rust
// BeltSim gets:
/// Splitter sides (unit, side) whose alternation is known from the game: a read of one of their
/// outputs showed an item that had just crossed. Until then, an alternating side sends nothing
/// across (the reads put its items on the outputs).
known: HashSet<(u64, u8)>,

/// Tests: marks a side's alternation as known, its next item going to `half`.
#[cfg(test)]
fn know_toggle(&mut self, unit: u64, side: u8, half: u8);
```

Steps:
1. **Wait.** In `hand_on_split`, in the alternation case only (no hint, no filter, no output priority,
   and not a lane splitter): if `(unit, side)` is not in `known`, return without moving the item.
   Hinted items, filters, priorities and lane splitters work as now.
2. **Learn from a read.** In `apply_read`, for a read of a full splitter's output (`kind == 6 &&
   line_of(key) >= 5`), *before* the old items are unrecorded and `where_uid` is updated: side =
   `((line_of(key) - 5) % 2) as u8`, half = `((line_of(key) - 5) / 2) as u8`. An item of the read is
   *fresh* when `where_uid` has it on no lane, or on a lane that is not a kind-6 lane of the same unit.
   If `(unit, side)` is not in `known` and the read has fresh items: take the fresh item with the largest
   `pos` (nearest the entry: the newest crossing); the game's next item goes to the other output, so set
   `toggle[(unit, side)] = 1 - half` and insert `(unit, side)` into `known`. (Once known, `learn_half`
   goes on correcting the toggle as now.)
3. **Forget.** In `remove`, when the removed lane is a splitter's (kind 5 or 6), remove both sides of its
   unit from `known`.
4. `know_toggle` inserts into `known` and sets `toggle[(unit, side)] = half`.
5. Existing tests that rely on the alternation crossing straight away (at least
   `splitter_alternates_between_its_outputs`, `item_leaving_each_output_stays_on_it`, and the toggle
   learning tests such as `hint_for_an_item_the_toggle_sent_the_other_way_turns_the_toggle`,
   `hint_in_step_with_the_toggle_leaves_it`, `items_sent_before_the_toggle_was_turned_do_not_turn_it_back`,
   `read_of_an_output_turns_the_toggle_too`, `resync_of_the_input_does_not_send_a_crossed_item_across`):
   call `sim.know_toggle(10, 0, 0)` (and side 1 where the test feeds lane 83) right after `splitter(0)`.
   Don't change what they assert. Any other test that fails only because of the wait gets the same line;
   say which in the commit message.

Out of scope: hints (`sx`) marking a side known; lane splitters; `game.rs`.

Acceptance (new tests, splitter 10 as in `splitter(0)`, without `know_toggle`):
- `unknown_alternation_waits_at_the_exit`: feed item 1 on 81 → after a tick it's still on 81 at pos 0,
  85 and 87 empty.
- `read_of_a_fresh_item_makes_the_side_known`: feed item 1 on 81; then `set_items(87, now, &[(1, 5, 60,
  1)])` and advance a tick → item 1 is on 87 only; then feed item 2 on 81 (with room: advance 10 ticks
  first) → item 2 goes to 85 (the toggle is 1 - half 1 = half 0).
- `newest_fresh_item_sets_the_toggle`: read 85 with items 1 at pos 20 and 2 at pos 100, both fresh → the
  side's next item (fed on 81) goes to 87.
- `item_already_on_an_output_is_not_fresh`: `put_item(85, 50, 1, 5, 1)` (item 1 is on output 85
  without a read), then `set_items(87, now, &[(1, 5, 40, 1)])` → the side stays unknown: item 2 fed on
  81 waits at its exit.
- `removing_a_splitter_lane_forgets_its_sides`: `know_toggle(10, 0, 0)`, `remove(85)` → feeding 81 no
  longer crosses (re-add 85 with `set_shape(short_lane(85, 6, -1, 0))` first so only `known` differs).
