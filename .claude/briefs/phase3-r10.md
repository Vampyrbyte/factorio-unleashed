# Phase 3, round 10 briefs

## UD3 (client): an underground drag's exit needs room for the next entrance

Goal: in an underground belt drag, an exit goes only on a tile whose next tile along the line is also free.
That tile takes the next entrance, so a pair moves back from an obstacle and the next pair clears it.

Evidence: look.py play-build-underground-drag-blocked failed on 2026-12-12. The user stated the game's rule:
"when dragging undergrounds there needs to be space for both the exit and the next entrance. If there is only a
gap of 1 that space should be ignored." With the entrance at 0, walls on 4 and 5, and max distance 5, the game
builds `E . X E W W` (exit 2, entrance 3). The client builds `E . . X W W E` (exit 3, entrance 6).

Context: `client/crates/app/src/underground_drag.rs`: `UndergroundDrag::step` and its tests. The caller,
`client/crates/app/src/main.rs` (around line 864), passes `can`; it stays unchanged.

Files: `client/crates/app/src/underground_drag.rs` only.

Interfaces: no signature changes. `step(&mut self, tile: [i64; 2], can: impl Fn([i64; 2]) -> bool) -> Vec<([i64; 2], Piece)>`
stays as it is.

Steps:
1. In `step`'s exit branch, change the paired-exit search. It now reads
   `(self.last + 1..=self.last + max).rev().find(|&k| can(at(k)))`. Make it
   `(self.last + 1..=self.last + max).rev().find(|&k| can(at(k)) && can(at(k + 1)))`. `k + 1` may be one tile
   past reach (k = last + max), and that is fine. Since `n > last + max` here, `k + 1 <= n`, so the
   entrance branch places the entrance at `k + 1` in the same call. Update the comment above the branch to say
   the exit needs the tile after it free, for the next entrance, so a free gap of one tile is skipped.
2. Leave the broken-exit search (`self.last + max + 1..=n`, `can(at(k))` only) and the entrance branch
   unchanged. When no tile in reach has a free tile after it, the drag falls through to the broken exit, as
   it does now when nothing in reach is free.
3. Update the module doc comment (lines 1-6): an exit goes on the farthest tile in reach that is free and
   has a free tile after it for the next entrance (the user's rule: room for both, a gap of 1 is ignored).
   Remove "(the planner's rule; the game's is unstated)" and keep the rest.
4. Tests in the `tests` module:
   - Rewrite `blocked_farthest_tile_moves_exit_back`: blocked `[[4,0],[5,0]]`, `run(&mut drag, blocked, &[6, 9])`.
     Expect `got[0] == vec![([2,0], Piece::Exit), ([3,0], Piece::Entrance)]` and
     `got[1] == vec![([8,0], Piece::Exit), ([9,0], Piece::Entrance)]`. (From entrance 3, the cursor at 9 is past
     reach (9 - 3 = 6 > 5). The farthest k in 4..=8 with k and k + 1 free is 8.)
   - Add `a_gap_of_one_is_skipped`: blocked `[[2,0],[4,0],[5,0]]`, `run(&mut drag, blocked, &[6, 7])`. No k in 1..=5
     has k and k + 1 both free (3 has 4 blocked, 1 has 2 blocked). Expect `got[0] == vec![([6,0], Piece::BrokenExit)]`
     and `got[1] == vec![([7,0], Piece::Entrance)]`.
   - Add `the_exit_stops_one_before_a_single_wall`: blocked `[[5,0]]`, `run(&mut drag, blocked, &[6])`. Expect
     `got[0] == vec![([3,0], Piece::Exit), ([4,0], Piece::Entrance)]`. (k = 5 is blocked; k = 4 is free but 5 is
     not; k = 3 has 4 free.)
   - Every other existing test stays as it is and must still pass. With no blocked tiles, every k + 1 is free,
     so they are unaffected.

Out of scope: main.rs, the broken-exit rule, pole_drag.rs, cases.json.

Acceptance:
- `cd client && CARGO_TARGET_DIR=target-<worktree> cargo test -p unleashed underground_drag` passes. That covers the
  rewritten test, the two new ones and all the existing ones.
- `cargo clippy -p unleashed` (with the same CARGO_TARGET_DIR) adds no warnings in underground_drag.rs.
- `git diff --stat` lists only underground_drag.rs.
