---
name: lookfix
description: Process look.py results into reviewed, measured, merged fixes. Use when the user says to check or work through look.py results.
---

Follow CLAUDE.md throughout (rendering fidelity rules, agent workflow).

1. Read the newest `~/.cache/factorio-unleashed/look/<time>/results.md` (and the client log beside each
   case) and `tools/capture/cases.json`. List pass/fail per case with the user's notes.
2. For each failure, state a hypothesis for the root cause. Prefer Bridge data over client guesses.
   For questions that need several files read ("where is X handled, what exists already"), ask
   code-scout rather than reading the code yourself; a single grep you can just run.
3. Measure each hypothesis against the game: a capture (factorio-tester, under the capture lock),
   prototype data (prototype-lookup) or a diagnostic dump. If that turns into a long experiment,
   ask the user instead. Show the user the evidence and stop until they've seen it. Unconfirmed
   hypotheses get no brief.
4. Write one brief per confirmed fix (PLAN.md "Task briefs" format), getting exact signatures and
   helpers from code-scout. Self-check each for contradictions, impossible formulas or tests, and
   unrealistic acceptance criteria, then run brief-checker on the set (give it the start branch and
   which briefs run in parallel). Fix what it finds before any coder starts.
5. Launch unleashed-coder agents in separate worktrees, each with its own
   `CARGO_TARGET_DIR=target-<worktree>`.
6. Run an unleashed-reviewer on every branch. Send failures back to the coder; re-review after.
7. For each visual fix, a factorio-tester takes the capture lock, captures the case's scene from the
   game and from the fix's build, and reports MAE before/after plus game.png, ours.png, diff.png.
   Merge only fixes whose MAE improves; the rest are unresolved. Fixes a still capture can't score
   (play-only behaviour) merge on review alone and rely on step 8's play test.
8. After merging, run the tests, and add `"status": "needs play test"` to each related case in
   cases.json (remove it only when the user confirms the case in-game).
9. Check every agent's state (done/running/hung) and report hung ones.
10. Reply with only: a table of fix, branch, MAE before → after, merged/unresolved; then the look.py
    command line to re-run the affected cases (exact command, per look.py's usage).
