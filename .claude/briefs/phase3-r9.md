# Phase 3, round 9 briefs

Start branches: `phase3` (Factorio-Unleashed) and `main` (Unleashed-Bridge). UD1, UD2 and LP1 run in parallel:
UD1 touches only the bridge repo; UD2 touches only `client/`; LP1 touches only `tools/capture/`.

Evidence:
- look.py run 20261211-183745: play-build-fast-replace-underground-same and -fast-underground-entrance
  failed. The user (2026-12-11) said drag-building undergrounds should work like poles, placed at max distance.
- code-scout: with an underground-belt in hand, `build_with_hand` (`client/crates/app/src/main.rs` ~872)
  falls through to the generic per-footprint drag, so it builds one underground on every tile. No commit
  ever added an underground drag (not a regression). The bridge has nothing about drags.
- Prototype data: `max_distance` is 5 for underground-belt, 7 for fast and 9 for express.
- The game's rules, as the user stated them (2026-12-11):
  1. The exit goes on the farthest buildable tile within max_distance of the entrance. Ghost drags do
     the same, whatever the player's reach.
  2. If something blocks that tile, the exit goes on an earlier one. With no buildable tile in reach,
     the line goes on with an exit at the next free tile beyond reach, unpaired from the entrance.
  3. Dragging further keeps adding pairs, under the normal build rules (reach, inventory).
  4. Letting go of build stops the drag; nothing more is placed.
  Rule picked by the planner, where the game's behaviour is unstated: the next entrance goes on the
  first buildable tile after an exit, as soon as the cursor reaches it.
- The bridge builds an underground as an exit only when it finds an entrance behind it in reach
  (`underground_type`, `mod/scripts/building.lua:49`). Rule 2's unpaired exit has no entrance in reach,
  so the build command needs a flag that forces an exit (UD1, UD2).
- The user (2026-12-11), on look.py cases: give each case a title saying what it tests, build the
  playground in advance, and give directions relative to objects, not coordinates. `play_setup`
  (`tools/capture/unleashed-capture/control.lua:1441`) can only give items and fill the quickbar (LP1).

## UD1 (bridge): a build can force an underground exit

Goal: a `build` command with `ex: 1` builds an underground belt (real or ghost) as an exit (`output`),
whatever lies behind it.

Context: `/home/jim/repos/Unleashed-Bridge`. Read `mod/scripts/building.lua`:
- `underground_type` (line 49);
- `build_ghost` (line 453; `spec.type = underground_type(...)` at about line 492);
- `M.build` (line 519; `local exit = proto.type == "underground-belt" and underground_type(...) == "output"`
  at about line 584, and its call `build_ghost(c, proto, position, direction, cmd.m == 1, cmd.sf == 1, old)`
  at about line 572).
Also read `docs/PROTOCOL.md` line 180 (the `build` row).

Files: `mod/scripts/building.lua`, `docs/PROTOCOL.md`. Nothing else.

Interfaces:
- `local function build_ghost(c, proto, position, direction, mirror, super, old, force_exit)`: the new
  last parameter is a boolean.
- Command field `ex`: 1, or left out.

Steps:
1. In `build_ghost`, change the underground line to
   `spec.type = force_exit and "output" or underground_type(surface, proto, position, direction)`.
   Keep it inside the existing `if proto.type == "underground-belt" then`.
2. In `M.build`, pass `cmd.ex == 1` as `build_ghost`'s new last argument.
3. In `M.build`, change the exit line to
   `local exit = proto.type == "underground-belt" and (cmd.ex == 1 or underground_type(surface, proto, position, direction) == "output")`.
   The rest of `M.build` stays as it is: with `exit` true it already skips `as_player.build` and sets
   `spec.type = "output"`.
4. Above `underground_type`, add a one-line comment: a build with `ex = 1` skips it and is always an exit
   (the client's underground drag, for an exit with no entrance in reach).
5. In `docs/PROTOCOL.md`, in the `build` row's field list after `rx`, `ry`, add
   `` `ex` (1: an underground belt is built as an exit, `output`, even with no entrance behind it; the
   client's underground drag sends it for an exit placed beyond the entrance's reach) ``. Add a sentence
   saying the same in the description column.

Out of scope: pipe-to-ground, `underground_type` itself, the client.

Acceptance:
- `tools/run-tests.sh` passes, as before.
- `luac -p mod/scripts/building.lua` (or `luac5.2 -p`, whichever exists) prints nothing.
- `git diff --stat` shows only the two files.
- A live check goes to the tester after merging.

## UD2 (client): dragging an underground belt places pairs at max distance

Goal: holding build and dragging with an underground belt in hand places an entrance, then an exit on
the farthest buildable tile in reach, then the next entrance, and so on (rules 1 to 4 above). It no longer
puts one underground on every tile.

Context: `client/crates/app/src/`:
- `pole_drag.rs`, the model to follow (a pure state machine; the caller sends the builds);
- `main.rs` `build_with_hand` (about line 806), with its pole branch (about lines 818-840);
- `control.rs` `Controls` (line 73);
- `belt_drag.rs` `start_due` (line 52);
- `belts.rs` `STEP` (line 12, `pub(crate) const STEP: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)]`,
  index 0 north, 1 east, 2 south, 3 west) and `dir4` (line 113);
- `game.rs`: `preview_as` (line 634), `build_command` (line 734), `drag_build` (line 776),
  `underground_reach` (line 2006), `build_json_of` (line 2081) and the tests at about lines 2802-2835;
- `client/crates/protocol/src/lib.rs`: `Command::Build` (line 109), its JSON (line 453) and its tests
  (lines 550-600).

Files:
- `client/crates/app/src/underground_drag.rs` (new);
- `client/crates/app/src/main.rs`;
- `client/crates/app/src/control.rs`;
- `client/crates/app/src/game.rs`;
- `client/crates/protocol/src/lib.rs`.

Interfaces:
```rust
// protocol/src/lib.rs, Command::Build: a new last field, documented
// "`force_exit`: an underground belt is built as an exit even with no entrance behind it (`ex`)."
force_exit: bool,

// underground_drag.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece { Entrance, Exit, BrokenExit }

#[derive(Debug, Clone, PartialEq)]
pub struct UndergroundDrag {
    origin: [i64; 2],
    dir: u8,          // 0 north .. 3 west
    max: u32,         // max_distance
    entity: String,
    last: i64,        // the offset along the line of the last piece placed (0 = origin)
    last_is_exit: bool,
}
impl UndergroundDrag {
    pub fn start(origin: [i64; 2], dir: u8, max: u32, entity: &str, start_is_exit: bool) -> Self;
    pub fn entity(&self) -> &str;
    pub fn dir(&self) -> u8;
    pub fn step(&mut self, tile: [i64; 2], can: impl Fn([i64; 2]) -> bool) -> Vec<([i64; 2], Piece)>;
}

// game.rs, next to pole_reach
/// The max distance of underground-belt entity `entity` (by type); None for anything else.
pub fn underground_belt_reach(&self, entity: &str) -> Option<u32>;

// control.rs, Controls, after pole_drag
/// An underground belt drag in progress (the build key held with underground belts in the hand).
pub under_drag: Option<UndergroundDrag>,
```

Steps:
1. Protocol: add `force_exit: bool` as the last field of `Command::Build`. In the JSON (line 453), add `force_exit` to the
   destructure and write `m["ex"] = json!(1)` only when it is true. Add `force_exit: false` to every existing `Command::Build`
   construction: the three protocol tests, `game.rs` `drag_build` and `build_json_of`. Add `force_exit` to
   the full destructuring in `game.rs`'s test `a_build_command_takes_the_spot_facing_and_slot_of_the_preview`
   and assert it is `false`. Find any other construction with `cargo build` and add `false` there too.
2. `underground_drag.rs`: `use crate::belts::STEP;` (do not copy the table). Start the file with a `//!` doc giving rules 1 to 4 and the planner's rule from
   Evidence, in two or three lines. `start` sets `last = 0` and `last_is_exit = start_is_exit`.
   `step(tile, can)`:
   a. `let (sx, sy) = STEP[self.dir as usize]; let (dx, dy) = (tile[0] - origin[0], tile[1] - origin[1]);`
      `let n = dx * sx + dy * sy;`. If `[origin[0] + n * sx, origin[1] + n * sy] != tile` (off the line) or
      `n <= self.last`, return an empty Vec.
   b. `at(k) = [origin[0] + k * sx, origin[1] + k * sy]`. Loop, pushing to `out`:
      - If `last_is_exit`: the smallest `k` in `last + 1 ..= n` with `can(at(k))` gives `(at(k), Entrance)`;
        set `last = k` and `last_is_exit = false`, and loop again. If there is no such `k`, stop.
      - Else (`last` is an entrance): if `n - last <= max as i64`, stop. Else the largest `k` in
        `last + 1 ..= last + max` with `can(at(k))` gives `(at(k), Exit)`. With none, the smallest `k` in
        `last + max + 1 ..= n` with `can(at(k))` gives `(at(k), BrokenExit)`. With either, set `last = k`
        and `last_is_exit = true`, and loop again. With neither, stop.
   c. Return `out`. The loop always ends, because each pass raises `last` or stops.
3. `game.rs`: `underground_belt_reach`'s body is
   ```rust
   let e = building_of(self.graphics.as_ref())?.entities.get(entity)?;
   (e.kind == "underground-belt").then_some(e.max_distance)
   ```
4. `control.rs`: add the `under_drag` field (`Controls` derives Default) and `use crate::underground_drag::UndergroundDrag;`.
5. `main.rs`: add `mod underground_drag;` and `use underground_drag::{Piece, UndergroundDrag};`. In
   `build_with_hand`:
   - In the early return without mode or preview, also set `c.under_drag = None`.
   - At the start of the pole branch, also set `c.under_drag = None`.
   - Right after the pole branch (before `c.pole_drag = None;`), add the underground branch:
     ```rust
     if let Some(max) = game.underground_belt_reach(&p.entity) {
         c.pole_drag = None;
         c.belt_drag = None;
         let tile = [p.pos[0].floor() as i64, p.pos[1].floor() as i64];
         let dir = dir4(p.dir);
         // A drag of another entity, or after the hand turned, starts afresh.
         if c.under_drag.as_ref().is_some_and(|d| d.entity() != p.entity || d.dir() != dir) {
             c.under_drag = None;
         }
         let can = start_due(p.verdict, p.ghost);
         let start = UndergroundDrag::start(tile, dir, max, &p.entity, p.pair.is_some());
         if pressed {
             game.send(game.build_command(p, super_forced));
             c.under_drag = can.then_some(start);
         } else if let Some(drag) = c.under_drag.as_mut() {
             let ghost = p.ghost;
             let pieces = drag.step(tile, |t| {
                 game.preview_as([t[0] as f64 + 0.5, t[1] as f64 + 0.5], me, ghost)
                     .is_some_and(|q| start_due(q.verdict, q.ghost))
             });
             for (t, piece) in pieces {
                 let at = Preview { pos: [t[0] as f64 + 0.5, t[1] as f64 + 0.5], ..p.clone() };
                 let mut command = game.build_command(&at, super_forced);
                 if let Command::Build { force_exit, .. } = &mut command {
                     *force_exit = piece == Piece::BrokenExit;
                 }
                 game.send(command);
             }
         } else if can {
             game.send(game.build_command(p, super_forced));
             c.under_drag = Some(start);
         }
         return;
     }
     c.under_drag = None;
     ```
     `start_due` and `Command` are already imported; add `use belts::dir4;`. If the borrow checker
     objects to `game.send` while `p` borrows `game.preview`, clone the preview first
     (`let p = p.clone();`), as small a change as that. Update `build_with_hand`'s doc comment to say
     underground belts are placed in pairs at their max distance (see `underground_drag.rs`).
6. Tests in `underground_drag.rs`. Use origin `[0, 0]`, max 5, entity `"ub"`, east (dir 1) and
   `start_is_exit = false` unless a test says otherwise. `can` is
   `|t| !blocked.contains(&t)` over a list of blocked tiles:
   - `exit_at_max_then_next_entrance`: nothing blocked. Steps at x = 1..=5 each give `[]`. x = 6 gives
     `[([5,0], Exit), ([6,0], Entrance)]`. x = 7..=11 give `[]`. x = 12 gives
     `[([11,0], Exit), ([12,0], Entrance)]`.
   - `blocked_farthest_tile_moves_exit_back`: blocked `[4,0]`, `[5,0]`. x = 6 gives
     `[([3,0], Exit), ([6,0], Entrance)]`.
   - `nothing_in_reach_gives_broken_exit`: blocked `[1,0]` to `[6,0]`. x = 6 gives `[]`. x = 7 gives
     `[([7,0], BrokenExit)]`. x = 8 gives `[([8,0], Entrance)]`.
   - `a_jump_places_every_piece_passed`: nothing blocked. One step at x = 13 gives
     `[([5,0], Exit), ([6,0], Entrance), ([11,0], Exit), ([12,0], Entrance)]`.
   - `off_the_line_or_backwards_places_nothing`: `[3,1]` gives `[]`. `[-2,0]` gives `[]`. Then x = 6 gives
     `[([5,0], Exit), ([6,0], Entrance)]`. After that, x = 4 gives `[]`.
   - `a_start_on_an_exit_places_an_entrance_next`: `start_is_exit = true`. x = 1 gives `[([1,0], Entrance)]`.
   - `north_runs_up_the_map`: dir 0. Tile `[0,-6]` gives `[([0,-5], Exit), ([0,-6], Entrance)]`.
   - `accessors`: `entity()` is `"ub"` and `dir()` is 1.
   Protocol test `build_says_when_an_exit_is_forced`: a `Command::Build` with `force_exit: true` has
   `m["ex"] == 1`. The existing `build_says_what_where_and_which_slot` (exact JSON) shows no `ex` when it
   is false.

Out of scope: pipe-to-ground drags, belt drags (`belt_drag.rs`), pole drags, the bridge (UD1), the preview
drawing.

Acceptance:
- Run with `CARGO_TARGET_DIR=target-<worktree>`. `cargo test -p unleashed-protocol` and `cargo test` in
  `client/` pass, including the new tests.
- `cargo clippy --all-targets -- -D warnings` in `client/` is clean.
- `git diff --stat` lists only the five files.
- A play test goes to the user after merging.

## LP1 (capture tools): look.py case titles and pre-built playgrounds

Goal: a look.py case can have a `title`, which look.py prints and writes to results.md. Its `setup` can
clear a square round the case's spot and build entities relative to it, so the user starts on a
ready-made playground.

Context: `tools/capture/look.py` (`show_play` line 89, `write_results` line 126, `main` line 134; the
setup request at about line 158). `tools/capture/unleashed-capture/control.lua`: `play_setup` (line 1441),
`preview_scene` (line 843, which shows how to clear an area to grass and `create_entity`) and `goto_view`
(line 1274: the player is teleported to the case's `at` before setup). The setup message is the case's
`setup` object with `t = "setup"`, so new keys reach `play_setup` as they are. The case's `at` isn't in
`setup`, so look.py adds it (step 1).

Files: `tools/capture/look.py`, `tools/capture/unleashed-capture/control.lua`. Nothing else (look-case-writer
rewrites cases.json afterwards).

Interfaces:
- Case JSON: an optional top-level `"title": "Short sentence of what is tested"`.
- `setup` keys, both optional:
  - `"clear": R` (int): the square from (cx - R, cy - R) to (cx + R, cy + R) becomes `grass-1`, with no
    decoratives. Every entity in it except characters is destroyed. cx, cy are `math.floor` of the case's
    `at`.
  - `"place": [{"name": N, "dx": DX, "dy": DY, "dir": D, "type": T}]`: each is built at
    (cx + DX + 0.5, cy + DY + 0.5). `D` is a `defines.direction` number (0 north, 4 east, 8 south, 12 west;
    default 0). `T` is `"input"` or `"output"`, for undergrounds only (default left out).
  - The setup message also carries `"x"`, `"y"`, the case's `at` (look.py adds them).

Steps:
1. look.py, at the setup request: send `dict(case["setup"], t="setup", x=x, y=y)`. `x` and `y` are the
   floats already parsed from `case["at"]`.
2. look.py: after the `[i/n] name at ...` line, print `  TEST: <title>` when the case has a `title`.
   `write_results`: add a `title` column after `case` (an empty string when there is none). The header
   becomes `| case | title | at | zoom | verdict | note |`, with a matching separator row. Each result dict
   gets `title`: find where the dicts are built in `main` and add `"title": case.get("title", "")`.
3. control.lua `play_setup`: before the items are given, when `msg.clear` is a number:
   `local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)`. Clear the square
   as step "Interfaces" says, following `preview_scene` (destroy the entities, `destroy_decoratives`, then
   `set_tiles` with `grass-1`). Use `player.surface`.
4. Then, for each entry of `msg.place`, call `surface.create_entity{name = N, position = {cx + DX + 0.5,
   cy + DY + 0.5}, direction = D or 0, force = "player", raise_built = true, type = T}`, inside `pcall`. A
   failure, or a nil result, adds `"place " .. N` to `missing`. Set `type` only when T is given.
   `raise_built = true` makes the bridge see the entity.
5. Update the protocol comment at the top of control.lua (the `setup` line) with `clear`, `place`, `x` and `y`.

Out of scope: cases.json, capture.py, the bridge.

Acceptance:
- `python3 -m py_compile tools/capture/look.py` passes.
- `luac -p` (or `luac5.2 -p`) on control.lua prints nothing.
- `python3 tools/capture/look.py --help` still runs.
- `git diff --stat` lists only the two files.
- A live check goes to the tester (a setup with `clear: 6` and a chest at dx 2 shows the chest two tiles
  east of the player, on grass).

## LP2 (capture tools): capture.py builds a look.py case's playground

Goal: `capture.py --setup-case NAME` builds the playground of case NAME from cases.json, as look.py does, before
its usual captures. A tester can then capture that scene from the game and from the client without look.py.

Evidence: the tester could not check LP1's playgrounds, because only look.py (which is interactive) sends `setup`.

Context: `tools/capture/capture.py`: `parse_args` (line 86), `main` (line 638), `move_player` (line 213),
`request` (line 416). `tools/capture/look.py` `main` (line 134; the setup request at about line 158, which
sends `dict(case["setup"], t="setup", x=x, y=y)` and reads `reply["missing"]`).

Files: `tools/capture/capture.py` only.

Interfaces: `ap.add_argument("--setup-case", metavar="NAME", help=...)`. The help says: build look.py case
NAME's playground (its `setup`, from tools/capture/cases.json) at its `at` first; sets --at and --zoom from
the case.

Steps:
1. In `parse_args`, after `ap.parse_args()`: when `args.setup_case` is set, load `TOOLS / "cases.json"`
   (`spec["cases"]`) and find the case with that `name`; `sys.exit` with the known names if there is none.
   Set `args.at = case["at"]` and `args.zoom = float(case.get("zoom", 1))`, and keep the case as
   `args.setup_spec = case.get("setup")` (None when the case has no setup). The case's `at` and `zoom` override
   any --at or --zoom given; that is intended.
2. In `main`, inside `with session(args)`, as the first thing after `--fast-replace-table`'s block and before
   `if args.scene:`: when `args.setup_case` is set, call `move_player(args)`. Then, only when `args.setup_spec` is truthy (as
   look.py skips the request for a case without setup),
   `reply = request(args, dict(args.setup_spec, t="setup", x=x, y=y), ("setup_done", "shot_error"))`, with x
   and y parsed from `args.at`. Exit with the error on `shot_error`. Store `missing = reply.get("missing") or []`
   and log `f"set up case {args.setup_case}" + (f" (not given: {', '.join(missing)})" if missing else "")`.
   Then `time.sleep(0.5)`, so the bridge sends the new entities.
3. Add `"setup_case": args.setup_case, "setup_missing": missing` to `capture.json`. `missing` is None when no
   setup request was sent (no case, or a case without setup), so initialise it to None at the top of `main`.

Out of scope: look.py, harness.py, control.lua, cases.json.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py` passes.
- `python3 tools/capture/capture.py --help` lists `--setup-case`.
- `python3 tools/capture/capture.py --setup-case no-such-case` exits non-zero with a message naming the known
  cases, before Factorio starts. This holds because step 1 runs in parse_args.
- `git diff --stat` lists only capture.py.
