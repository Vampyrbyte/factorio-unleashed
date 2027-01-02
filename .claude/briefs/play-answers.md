# Two corrections: ghost builds preview green, and the hand refills after a fast transfer

Two briefs, one coder, in this order, on branch `auto/play-answers` (from `auto/last-tests`). Client and `cases.json` only: the bridge doesn't change.

## What the game does

Measured in the game (2.1.25), near the character and 20 tiles away, with a chest, an assembling machine, a transport belt and concrete, with the item in the hand and Shift held, and with a ghost in the hand:

| | in reach | out of reach |
|---|---|---|
| normal build | green, a belt moves | the too-far look |
| Shift held, or a ghost in the hand | the same green, a belt moves | the same green, a belt moves |

So a ghost build's preview is exactly a normal in-reach preview: no ghost blue, no smear. A floor's preview follows the same rule: its too-far tint goes away. (Ghosts that are already placed keep their look.)

From the user, who plays the game:
- When a whole held stack has gone into an entity by fast transfer (Ctrl+click), the hand refills from the inventory. It is empty only when the inventory has none left.
- When the drag goes on to more entities after the stack ran out, nothing happens: the refilled stack isn't used until the next press.

## PA1: a ghost build's preview is the buildable look

**Files:** `client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`, `client/crates/app/src/offscreen.rs`, `tools/capture/cases.json`.

**Steps:**
1. `preview_look(v, ghost_build, t)`: `(Verdict::Blocked, _)` and `(Verdict::TooFar, false)` stay. `(Verdict::Buildable, _)` and `(Verdict::TooFar, true)` both give the buildable look
   (`tint: t.buildable, ghost: false, animated: true, marks: false, display: false`). Correct its doc comment.
2. `PreviewLook.ghost` is then always false: remove the field and use `false` where it was read (the preview's `Placed`, by leaving `ghost` to what `tinted` gives if that is false, and the `place_under_cap` call). `PreviewTints::ghost` stays: placed ghosts use it.
3. `FloorPreview` gets `ghost: bool` ("The builds are ghosts: nothing is out of reach."). `Game::floor_preview(&self, at, me, ghost: bool)`: the field is `ghost || count(&self.world.main_slots, item) == 0`, as `work_out_preview` has it for entities.
   The `tiles` verdicts don't change (`lay_with_hand` reads them).
   Callers: the frame's call in `main.rs` passes the same `shift` that `work_out_preview` gets; the call in `lay_with_hand` and the two calls in `offscreen.rs` pass `false`, like the `preview_as` calls beside those two.
4. Where the floor preview is drawn, `FloorVerdict::TooFar` takes `t.floor_buildable` when `f.ghost`, else `t.floor_too_far`. Do it in a small pure function `floor_tint(v: FloorVerdict, ghost: bool, t: &PreviewTints) -> [f32; 4]` that covers all four verdicts.
5. `cases.json`: read the `play` steps of the cases that say a ghost preview (what is at the mouse before the click) is blue, and correct those words to green. Steps about ghosts that were placed stay. If none says so, change nothing.

**Tests:** `the_preview_look_follows_the_verdict_and_ghosts`: a ghost build is the buildable look, both `Buildable` and `TooFar`; a blocked one stays blocked. A test of `floor_tint`: too far as a ghost is the buildable tint; too far otherwise is the too-far tint; blocked and same don't change with `ghost`.

## PA2: the hand refills after a fast transfer

**Files:** `client/crates/app/src/game.rs`, `client/crates/app/src/main.rs`, `client/crates/app/src/control.rs` (comments only, if they say the hand empties), `tools/capture/cases.json`.

The client's hand is only an item: `held_slot` gives the first main slot that has it. So a refill needs nothing but not clearing the hand. `hand_ran_out` already empties the hand when the item's inventory count goes from some to none, which it sees when the bridge's next `slots` arrive, right after `fst`.

**Steps:**
1. `Game::apply_fast_left`, for `FastLeft::Empty`: `hand_left = None` and `fast_spent = true`. The hand and `hand_seen` stay as they are.
2. New field `fast_spent: bool` ("The current fast drag's stack has all gone in: the drag does nothing more."), false at first and set false on `ServerMsg::Welcome`, where `fast_item` is cleared.
3. `Game::fast_command`: with an item in the drag, not the drag's first entity, and `fast_spent`, it returns None. A drag's first entity sets `fast_spent = false`, where it raises `fast_drag`.
4. Remove `hand_given_away` and `take_hand_given_away`, and their use in `main.rs`: only `hand_ran_out()` stops building and logs `hand: empty`. Correct the comments that say a fast transfer empties the hand.
5. `cases.json`:
   - `play-fast-put`: unchanged (it holds the only stack, so the hand is empty after it).
   - `play-fast-drag-runs-out`: `"hand": "explosives"`; title "A drag that began with a stack puts in only that stack, and the hand takes up the next one"; the last play step also says that the hand still holds explosives.
   - new `play-fast-refill`, after it, on one line like its neighbours, `"status": "needs play test"`, title "After a whole stack goes into a chest, the hand takes up the next stack, and it goes into the next chest": the setup of `play-fast-put` with `"items": [["explosives", 100]]`. Auto: as `play-fast-put`, then mouse `[0, -3]`, wait 500, press, wait 500, release, wait 500.
     Expect both chests with 50 explosives, `"inventory": {"explosives": -100}`, `"hand": ""`. Two play steps in the style of `play-fast-put`.

**Tests:** put the rule of step 3 in a pure function `fast_goes_on(first: bool, puts_in: bool, spent: bool) -> bool` in `game.rs`, use it in `fast_command`, and test: a first entity always goes on; a later one doesn't once the stack is spent; a drag that takes items out isn't stopped by it.

## Acceptance

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass for the workspace; `python3 -B tools/capture/auto.py --self-test` passes.
- The planner runs the cases and takes the pictures.
- Two commits, one for each brief.
