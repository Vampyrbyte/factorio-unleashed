# Factorio Unleashed

## Rendering fidelity rules
- Never write or commit code derived from Factorio's source or shaders. Load game assets and shaders at runtime from the user's install. Cache them by content hash, not by game version.
- The client must stay deterministic. Get behaviour such as splitter routing, timing and mining results from Bridge data, never from client-side guesses like 'wait 15 ticks'.
- When the game has a real data table (night colour LUT, animation_progress, etc.), apply that table. Do not approximate it with a tint or a constant.

## Subagents / Delegation

### Agent workflow (mandatory)
- Every coder wave goes brief → coder → reviewer → merge. Never skip the reviewer, even for small items.
- Before merging any visual fix, have a factorio-tester agent take the capture lock (`flock ~/.cache/factorio-unleashed/capture.lock`), capture the same scene from Factorio and from the fix's client build, and report the MAE and diff images (game.png, ours.png, diff.png) per fix against the pre-fix score. Only merge fixes that improve the score; list the rest as unresolved, with their scores, in the wave's report.
- Before writing briefs, state the hypothesis for each issue and measure it against the game (a capture, prototype data or a diagnostic dump). Show the user the evidence, then write briefs only for confirmed hypotheses.
- Before handing out briefs, re-read each one for contradictory tests, impossible formulas and unrealistic acceptance criteria.
- Each worktree uses its own build directory (e.g. CARGO_TARGET_DIR=target-<worktree>). Never share the main checkout's build dir.
- Subagents must write files with the Write tool, never `cat > file` heredocs.
- Before saying 'no agents running', check the actual agent status. Report any hung agents.
- Before any commit, run `git status` and make sure no build output (target/, build/) is staged.
- Any agent that starts Factorio or takes screen captures must hold the capture lock. Captures must target the game or client window only, never the full desktop.

## Testing / look.py

### look.py play tests
- When the user asks for the look.py command, give only the command line, with no long explanation.
- Every look.py case prompt must tell the user exactly which keys to press and what to check visually.
- Read keybinds and config from the config the running game actually loads, not the user's default Factorio install.
- After fixes merge, mark the related cases.json entries as 'needs play test' until the user confirms them in-game. Never call a visual fix done without that confirmation.
