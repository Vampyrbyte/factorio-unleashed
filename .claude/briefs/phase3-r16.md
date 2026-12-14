# Phase 3, round 16 briefs: look.py notes (look/20261214-131510)

Evidence (2026-12-14, captures in the session scratchpad, factorio-tester under the capture lock):
- play-build-pipe-pair: the client draws a blue two-way fluid arrow on a held pipe-to-ground; the game draws none
  (user confirmed: no blue arrows on held pipe-to-ground, nor on pipes). In base 2.1.25 `hide_connection_info` is set
  on each pipe connection (pipe, pipe-to-ground, storage-tank, the pump's input), not on the fluid box; the client
  reads it only from the fluid box (`assets/src/fluid.rs:98`).
- play-build-pipe-pair: a held pipe-to-ground's shadow darkens an overlapping placed pipe-to-ground in the client, not
  in the game (F2).
- play-bulk-inserter-1: for a 180° belt (north) to chest (south) swing the game's hand goes out via the west side and
  returns the same way; the client's swings pass the east side (F3).

---

## F1 (client): per-connection hide_connection_info hides a held entity's fluid arrows

Goal: a build preview draws no fluid indication arrow for a pipe connection whose own `hide_connection_info` is true
(pipe, pipe-to-ground, storage tank, the pump's input), as the game does.

Repo: /home/jim/repos/Factorio-Unleashed, branch `f1-conn-hide-info` from `phase3` (9942205 or later) in your own
worktree (`git worktree add ../FU-f1 -b f1-conn-hide-info phase3`), build with `CARGO_TARGET_DIR=target-f1`. Never
`git checkout` in the main checkout.

Files: `client/crates/assets/src/fluid.rs`, `client/crates/app/src/graphics.rs`.

Context:
- `fluid.rs` `struct FluidConn` (~line 15) has `pub hide_info: bool`, set in `fn read_box(bx: &Value, out: &mut
  Vec<FluidConn>)` (~95) from the fluid box only:
  `let hide_info = bx.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);`
- `hide_info` is used in two places in `graphics.rs`:
  - ~677 in `fluid_layers`: `None => !c.hide_info,` (whether a preview draws the connection's cover). Leave this
    behaviour exactly as it is.
  - ~719 in `place_fluid_arrows`: `for c in boxes.conns.iter().filter(|c| !c.underground && !c.hide_info) {`
- Base 2.1.25 data: pipe-to-ground `fluid_box.pipe_connections` =
  `[{"direction":0,"position":[0,0],"hide_connection_info":true},
    {"connection_type":"underground","direction":8,"position":[0,0],"max_underground_distance":10,"hide_connection_info":true}]`;
  pump = `[{"direction":0,"position":[0,-0.5],"flow_direction":"output"},
           {"direction":8,"position":[0,0.5],"flow_direction":"input","hide_connection_info":true}]`.
- Every `FluidConn { .. }` literal in fluid.rs tests (~205, ~229) lists all fields.

Interfaces: add one field to `FluidConn`, after `hide_info`:
```rust
    /// No flow arrow for this connection in a build preview: its own `hide_connection_info` or its fluid box's.
    pub hide_arrow: bool,
```

Steps:
1. `read_box`: per connection, `let own = c.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);`
   and set `hide_arrow: hide_info || own`. `hide_info` stays the box-level value, unchanged; change its doc
   comment's last line to `/// a build preview draws no cover for it (arrows: see `hide_arrow`).`
2. Add `hide_arrow: false` to every `FluidConn` literal in the tests (and anywhere else the compiler asks).
3. `graphics.rs` `place_fluid_arrows`: change the filter to `!c.underground && !c.hide_arrow`. Change nothing else.

Out of scope: covers (`fluid_layers`), the `off_without_recipe` rule, arrow sprites, keys and placement.

Acceptance (in `fluid.rs` tests, `cargo test -p unleashed-assets` passes, and `cargo test --no-run` for the
workspace builds):
- New test `hide_arrow_is_read_per_connection`: dump
  `{"pump":{"p":{"fluid_box":{"pipe_connections":[
     {"flow_direction":"output","direction":0,"position":[0,-0.5]},
     {"flow_direction":"input","direction":8,"position":[0,0.5],"hide_connection_info":true}]}}}}`
  → `conns[0].hide_arrow == false`, `conns[1].hide_arrow == true`, and both `hide_info == false`.
- The existing `hide_connection_info_is_read_from_the_fluid_box` also asserts `db.by_name["p"].conns[0].hide_arrow`
  is true and `db.by_name["m"].conns[0].hide_arrow` is false.

---

Evidence for F3 (2026-12-14, diagnostic client log of `ie` events, play-bulk-inserter-1 scene, bulk inserter unit 118,
base (-66.5,-72.5), pickup belt north, drop chest south):
- Every mid-swing probe (kind 4, belt 1) said the game's hand was on the west side (25 of 25), on out and return swings.
- Picks happen with the hand chased east along the belt (x -66.05 and -66.44 against the base's -66.5: 0.35 and
  0.05 rad off the line). The out-swing then has no probe (the bridge probes the first 2 legs, then every 8th), so the
  client turns the short way, via the east; the return swing's probe says west. Out east, back west: the user's
  "360°" swing. The game keeps going via the west even from 0.35 rad east of the line.
- User decision (2026-12-14): option (a), the bridge reads the hand early in every leg and the client takes the way
  round from that read, instead of a client rule.

F3a (bridge) and F3b (client) run in parallel (different repos). F3b works with today's bridge too (its probes are
mid-swing).

## F3a (bridge): probe every leg 2 ticks after it starts

Goal: every leg of an inserter hand (a set-off, a collect that leaves, a leg restarted on the way) gets one mid-swing
probe (`ie` kind 4 with `belt` 1) 2 ticks after it starts, so the client knows which way round each swing turns.

Repo: /home/jim/repos/Unleashed-Bridge, branch `f3a-probe-every-leg` from `main` (46cf2b0) in your own worktree
(`git -C /home/jim/repos/Unleashed-Bridge worktree add ../Unleashed-Bridge-f3a -b f3a-probe-every-leg main`). Never
`git checkout` in the main checkout.

Files: `mod/scripts/inserters.lua`, `tests/world/14_inserter_set_off.py`, `docs/PROTOCOL.md`.

Context (`mod/scripts/inserters.lua`):
- 48-54: the comment and `local PROBES_FIRST = 2` / `local PROBE_EVERY = 8`.
- 295 (`found`): `st` is built with `probes = PROBES_FIRST, legs = 0, ...`.
- `schedule(st, tick)` (~222) already pulls the hand's next check earlier to `st.probe` when
  `st.probe > now and st.probe < tick`; the check (~753) clears `st.probe` and passes `probe` to
  `check_sync_or_slow`, which emits the probe (~597) unless a sync is due on the same check.
- `set_off(st, now, hx, hy, quiet)` (~541) ends with:
  ```
    st.legs = st.legs + 1
    st.probe = nil
    st.fx, st.fy, st.held = hx, hy, nil
    if st.probes > 0 and ticks >= 4 then
      st.probes = st.probes - 1
      st.probe = now + math.floor(ticks / 2)
    elseif st.legs % PROBE_EVERY == 0 and ticks >= 4 then
      st.probe = now + math.floor(ticks / 2)
    end
    schedule(st, st.pred)
  ```
  (`st.pred = now + ticks` is set above it.)
- `collect_leave(st, now, from)` (~616): the hand set off at tick `from` (<= now); sets `st.pred = from +
  leg_ticks(...)`, `st.legs = st.legs + 1`, then `schedule(st, math.max(now + 1, st.pred))`. No probe today.
- The sync-on-the-way path (~695-705): `st.pred = now + math.max(1, ticks)`, then
  ```
      if st.probes > 0 and ticks >= 4 then
        st.probes = st.probes - 1
        st.probe = now + math.floor(ticks / 2)
      end
      schedule(st, st.pred)
  ```
- The probe emit in `check_sync_or_slow` (~597-604) is followed by the refund:
  ```
      -- (A probe that found the hand still at an end (it waited there before setting off) says
      -- nothing of the side: another on the next leg.)
      local near_end = st.ppx and (...)
      if near_end then
        st.probes = st.probes + 1
      end
  ```
- Test helpers in `tests/world/14_inserter_set_off.py`: `sets(msgs, unit, kind)` (distinct 9-number `ie` records of a
  kind for a unit, sorted by tick; record fields: `[kind, unit, tick, a, b, c, hx, hy, belt]`), `run_plan(plan, ticks)`
  (returns the start tick), and the H/J/K block (lines ~146-190): H sets off (kind 7) at start+18, J at start+58, K at
  start+38, each through a collect that leaves.

Steps:
1. Replace lines 48-54's comment and two constants with:
   ```
   -- Every leg's hand position is read this many ticks after the leg starts (a mid-swing probe, `ie`
   -- kind 4 with belt 1): the client takes the way round the swing turns from it.
   local PROBE_AFTER = 2
   ```
2. Add, above `set_off`:
   ```
   -- The leg that started at tick `from` (noticed at `now`) is probed PROBE_AFTER ticks in, or on the
   -- next tick when it was noticed later; none when that is not before its end (`st.pred`).
   local function probe_leg(st, now, from)
     local at = math.max(now + 1, from + PROBE_AFTER)
     if at < st.pred then
       st.probe = at
     else
       st.probe = nil
     end
   end
   ```
3. `set_off`: delete `st.probe = nil` and the whole `if st.probes > 0 ... end` block; put `probe_leg(st, now, now)`
   in their place (after the `st.fx, ...` line, before `schedule`).
4. `collect_leave`: after the `st.legs = st.legs + 1` line, add `probe_leg(st, now, from)`.
5. The sync-on-the-way path: replace its `if st.probes > 0 ... end` block with `probe_leg(st, now, now)`.
6. `check_sync_or_slow`: delete the refund comment and the `near_end` lines (keep the emit and the
   `M.counts.probes` line).
7. `found`: remove `probes = PROBES_FIRST, ` from the `st` table. Then `mod/scripts/inserters.lua` must contain no
   `st.probes`, `PROBES_FIRST` or `PROBE_EVERY` (the `M.counts.probes` stat and its report lines stay).
8. `docs/PROTOCOL.md` line ~359 (the `ie` row), in the kind 4 text: replace
   `with `belt` 1 once or twice mid-swing for the sweep's side (a hand taking from a chest sweeps the other side each
   cycle, one taking from a belt the same side)` with
   `with `belt` 1 2 ticks into every leg (or on the next check, when the leg was noticed later) for the way round the
   swing turns`.
9. Test, E (it passed on `main` only because the old mid-leg probe woke E at rel 63, in time for its drops; with no
   mid-leg probe E is next checked at its predicted arrival, about rel 110 in the fake): in the first plan block move
   E's drops later. Plan keys `60, 64, 68, 72` (the four `hold(E, n, DROP_POS)` lines) become `110, 114, 118, 122`;
   `start = run_plan(plan, 80)` becomes `run_plan(plan, 130)`; the E check's `e_drops[-1][2] - start >= 72 and
   e_drops[0][2] - start >= 60` becomes `>= 122` and `>= 110`; in the block's comment, "from tick 60" becomes
   "from tick 110" and "ticks 60-72" becomes "ticks 110-122". (Checked by the brief-checker: E's set-offs then come out
   `[(16, 1), (122, 2)]` and every slice passes.)
10. Test: at the end of the H/J/K block (after the K checks) add:
   ```
   # Every leg is probed 2 ticks after it starts, or on the next tick when its set-off was found later: H, J and
   # K each have a probe (kind 4, belt 1) within 4 ticks after their set-off tick.
   for name, unit, off in (("H", u_h, 18), ("J", u_j, 58), ("K", u_k, 38)):
       probes = [r[2] - start for r in sets(msgs, unit, 4) if r[8] == 1]
       check(any(off + 1 <= t <= off + 4 for t in probes),
             f"probe: {name}'s leg from its set-off at {off} is probed 1-4 ticks in: {probes}")
   ```

Out of scope: the client; the emit format; syncs (belt 0 and 2); `st.legs` (keep counting it).

Acceptance: `tools/run-tests.sh` passes every suite (the new checks included). On `main` the new check fails
for H, J and K (sanity: run it once on `main` and note the output in the commit message).

---

## F3b (client): a probe sets the way round the swing turns

Goal: a mid-swing probe (kind 4, `belt` 1) fixes which way round the leg in force turns, the way the game's hand was
seen turning, for any swing (not only half turns); with no probe the client guesses as today.

Repo: /home/jim/repos/Factorio-Unleashed, branch `f3b-probe-turn` from `phase3` (b698654 or later) in your own
worktree (`git worktree add ../FU-f3b -b f3b-probe-turn phase3`), build with `CARGO_TARGET_DIR=target-f3b`. Never
`git checkout` in the main checkout.

Files: `client/crates/app/src/inserters.rs` only.

Context (`inserters.rs`):
- `struct Leg` (~69): `start, from, to: Target, side: f64, held, kind: u8, busy_until: u64`; derives
  `Clone, Copy, Debug, PartialEq`. Leg literals: ~147, ~166, ~176, ~203, ~255.
- The probe branch in `Hands::apply` (~205-217), verbatim:
  ```rust
              4 if e.belt == 1 && matches!(in_force.map(|l| l.to), Some(Target::Pickup | Target::Drop)) => {
                  let Some(spec) = spec else { return true };
                  let side = side_of(spec, from);
                  if side == 0.0 {
                      return true;
                  }
                  arm.side = side;
                  let mut leg = in_force.expect("matched above");
                  leg.side = side;
                  leg
              }
  ```
  (`from` there is the event's hand position.)
- `hand()` (~269), the turn:
  ```rust
          let short = wrap_angle(a1 - a0);
          let delta = if short.abs() > PI - HALF_TURN_SLACK {
              ...
              s * short.abs()
          } else {
              short
          };
  ```
  `a0` is `polar(leg.from, spec.base).0`, `a1` the target's (`spec.pickup` / `spec.drop` / `leg.from` for Stay).
- Helpers: `fn polar(p: [f64; 2], base: [f64; 2]) -> (f64, f64)` (angle, y down), `fn wrap_angle(a: f64) -> f64`
  (into (-π, π]), `fn side_of(spec: &ArmSpec, p: [f64; 2]) -> f64` (+1 / -1 / 0).
- Tests: `SPEC` (base [0,0], pickup [0,-1], drop [0,1.2], rotation 0.014, extension 0.035), `quarter()`,
  `event(kind, tick, a, b, c, hand, belt)`, `assert_near`, `quarter_in(&hands, tick)`.

Interfaces:
```rust
// in struct Leg, after `side`:
    /// Which way round the swing turns, as a probe saw the game's hand turn: +1 the angle grows
    /// (clockwise on screen), -1 it shrinks, 0 not seen (the leg turns as `side` says).
    turn: f64,

/// The turn from `a0` to its target given as `short` (wrapped, (-π, π]), going the way `turn` says
/// (+1 / -1); `short` itself when `turn` is 0 or already goes that way.
fn turned_delta(short: f64, turn: f64) -> f64
```

Steps:
1. Add the `turn` field; every existing `Leg { .. }` literal gets `turn: 0.0`.
2. `turned_delta`: `if turn == 0.0 || short * turn >= 0.0 { short } else { short + turn * TAU }`.
3. Add `const PROBE_MIN_TURN: f64 = 0.02;` next to `HALF_TURN_SLACK`, doc: `/// A probe whose hand has turned less
   than this from its leg's start (radians) says nothing of the way round.`
4. Replace the probe branch's body (keep its match guard) with:
   ```rust
                  let Some(spec) = spec else { return true };
                  let mut leg = in_force.expect("matched above");
                  let (a0, _) = polar(leg.from, spec.base);
                  let (ap, _) = polar(from, spec.base);
                  let seen = wrap_angle(ap - a0);
                  if seen.abs() < PROBE_MIN_TURN {
                      return true;
                  }
                  leg.turn = seen.signum();
                  // The side the swing passes: the middle of the turn taken that way.
                  let target = if leg.to == Target::Pickup { spec.pickup } else { spec.drop };
                  let (a1, _) = polar(target, spec.base);
                  let mid = a0 + turned_delta(wrap_angle(a1 - a0), leg.turn) / 2.0;
                  let side = side_of(spec, [spec.base[0] + mid.cos(), spec.base[1] + mid.sin()]);
                  if side != 0.0 {
                      arm.side = side;
                      leg.side = side;
                  }
                  leg
   ```
5. `hand()`: make the delta `if leg.turn != 0.0 { turned_delta(short, leg.turn) } else if short.abs() > PI -
   HALF_TURN_SLACK { ...unchanged... } else { short }`.
6. Leave everything else as it is (the guesses before a probe, `swing_ticks`, the lift `arc`, which already uses
   `delta.signum()`).

Out of scope: the bridge; graphics; the guess rules with no probe.

Acceptance (`cargo test -p unleashed inserters` from `client/` with `CARGO_TARGET_DIR=target-f3b` — use the app
crate's real package name from `client/crates/app/Cargo.toml` — and `cargo test --workspace --no-run` builds; every
existing inserter test still passes unchanged):
- New test `a_probe_turns_the_swing_the_long_way_round`: `hands.apply(5, &event(1, 100, 1, 7, 0, [0.45, -1.2], 107),
  Some(&SPEC))`; `hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos[0] > 0.0` (the short way, via the east). Then
  `hands.apply(5, &event(4, 102, 1, 7, 0, [0.234, -1.258], 1), Some(&SPEC))` (the hand 0.176 rad round towards the
  west); now `pos[0] < 0.0` at the same time, `hands.arms[&5].legs.len() == 1`, the leg's `turn == -1.0`, and
  `hands.arms[&5].side == 1.0` (west).
- New test `a_probe_that_has_not_turned_changes_nothing`: the same pick, then `event(4, 101, 1, 7, 0, [0.45, -1.2], 1)`
  (the hand still where it picked): the leg's `turn == 0.0` and the position at `100.0 + quarter()` equals the one
  before the probe (`assert_near`).
- `turned_delta` unit test: `(2.8, -1.0) → 2.8 - TAU`, `(-2.8, 1.0) → -2.8 + TAU`, `(2.8, 1.0) → 2.8`, `(1.0, 0.0) →
  1.0` (within 1e-9).
- The existing `a_probe_turns_the_swing_to_its_side_from_its_start` passes unchanged.

---

Evidence for F2 (2026-12-14): pipe and pipe-to-ground default to `RenderLayer::Floor`, so their sprites are in the
ground pass (pass 0), which the one shadow buffer darkens; a held preview's kept shadow (pass 1) therefore darkens a
placed pipe-to-ground. Whether the game lets any placed entity's shadow darken a pipe is not yet measured: no capture
option places a pipe beside a tall entity. F4 adds one; F2's brief follows its measurement.

## F4 (capture tool): `capture.py --place` builds entities round `--at`

Goal: `capture.py --place NAME,DX,DY[,DIR]` (repeatable) places those entities, tile-relative to `--at`, after any
`--setup-case` and `--scene`, so a capture can build a test layout without a look.py case.

Repo: /home/jim/repos/Factorio-Unleashed, branch `f4-capture-place` from `phase3` (b698654 or later) in your own
worktree (`git worktree add ../FU-f4 -b f4-capture-place phase3`). Never `git checkout` in the main checkout. Runs in
parallel with F3b (different files).

Files: `tools/capture/capture.py` only.

Context:
- `parse_args()` (capture.py:86-) builds the argparse options (`--setup-case`, `--scene`, `--scene-at`, `--hand`,
  `--cursor`, ...). After parsing (~122-132) it sets `args.setup_spec` from `--setup-case`.
- `main()` (~652), inside `with session(args) as save:` (~679-694): the `if args.setup_case:` block sends
  `request(args, dict(args.setup_spec, t="setup", x=x, y=y), ("setup_done", "shot_error"))` (exits with
  `sys.exit(f"the case's setup failed: {reply.get('error')}")` on `shot_error`, logs `missing`, then
  `time.sleep(0.5)`); then `if args.scene: paint_scene(...)`; then `if args.daytime is not None: set_daytime(args)`.
- The capture mod's `setup` handler (`tools/capture/unleashed-capture/control.lua` `play_setup`, 1492) takes any
  `place` list: entries `{name, dx, dy, dir}` placed at tile `(floor(x) + dx + 0.5, floor(y) + dy + 0.5)`, `dir` in
  the game's 16-way directions (0 north, 4 east, 8 south, 12 west); it answers `setup_done` with `missing`. No Lua
  change is needed.

Interfaces:
```python
def parse_place(spec: str) -> dict:
    """One --place value, NAME,DX,DY[,DIR], as a setup `place` entry {"name", "dx", "dy", "dir"} (ints; DIR
    defaults to 0, north, in 16-way directions). Raises argparse.ArgumentTypeError when it doesn't parse."""
```

Steps:
1. Add `parse_place` above `parse_args`: split on `,`; 3 or 4 parts, else raise; `name = parts[0].strip()`, non-empty;
   `dx, dy` and `dir` (default `0`) via `int(...)` (a `ValueError` becomes `argparse.ArgumentTypeError(f"--place
   wants NAME,DX,DY[,DIR], got {spec!r}")`); `dir` must be in `(0, 4, 8, 12)`, else the same error.
2. In `parse_args`, next to `--scene-at`: `ap.add_argument("--place", action="append", type=parse_place, default=[],
   metavar="NAME,DX,DY[,DIR]", help="place an entity DX,DY tiles from --at (DIR 0/4/8/12: N/E/S/W), after any
   --setup-case and --scene; repeatable")`.
3. In `main()`, right after the `if args.scene:` block and before `if args.daytime is not None:`:
   ```python
           if args.place:
               x, y = (float(v) for v in args.at.split(","))
               reply = request(args, {"t": "setup", "x": x, "y": y, "place": args.place}, ("setup_done", "shot_error"))
               if reply["t"] == "shot_error":
                   sys.exit(f"--place failed: {reply.get('error')}")
               missing = reply.get("missing") or []
               log(f"placed {len(args.place)} entities" + (f" (not placed: {', '.join(missing)})" if missing else ""))
               time.sleep(0.5)  # the bridge sends the new entities
   ```

Out of scope: look.py, auto.py, harness.py, the capture mod, cases.json.

Acceptance (from the repo root):
- `python3 -c "import sys; sys.path.insert(0, 'tools/capture'); import capture; print(capture.parse_place('wooden-chest,-1,0'), capture.parse_place('pipe-to-ground,2,-3,8'))"`
  prints `{'name': 'wooden-chest', 'dx': -1, 'dy': 0, 'dir': 0} {'name': 'pipe-to-ground', 'dx': 2, 'dy': -3, 'dir': 8}`.
- `parse_place('pipe')`, `parse_place('pipe,1,x')` and `parse_place('pipe,0,0,3')` each raise
  `argparse.ArgumentTypeError` (check with a one-line python try/except printing `ok`).
- `python3 tools/capture/capture.py --help` lists `--place NAME,DX,DY[,DIR]`.
- A live run is the tester's (it needs Factorio).

---

Evidence for F2 (2026-12-14, `capture.py --place` on open desert, zoom 2, noon; `/home/jim/.cache/factorio-unleashed/captures/shadowpipe2/`):
the game never darkens a placed pipe or pipe-to-ground lying in a placed entity's shadow (pipe beside a pole: game
78.0 vs its unshadowed reference 78.0, ours 67.1 vs 78.2; pipe-to-ground beside a chest: game 141.4 vs 142.6, ours
106.2 vs 143.1). A belt in shadow was not reached by any shadow in the sample (not measured). The client draws pipe and
pipe-to-ground (`RenderLayer::Floor` by type default) in the ground pass, which the one shadow buffer darkens; the held
preview's shadow on the placed pipe-to-ground (the look.py note) is the same effect.

## F2 (client): pipes and pipes-to-ground are drawn over shadows

Goal: the pictures (not the shadows) of `pipe` and `pipe-to-ground` prototypes are drawn after the shadow buffer is
applied, so no shadow darkens them, while they stay under every other object as today.

Repo: /home/jim/repos/Factorio-Unleashed, branch `f2-pipes-over-shadows` from `phase3` (9152167 or later) in your own
worktree (`git worktree add ../FU-f2 -b f2-pipes-over-shadows phase3`), build with `CARGO_TARGET_DIR=target-f2`.
Never `git checkout` in the main checkout. Runs alone (after F3b merges, or in parallel: F3b touches only
`inserters.rs`).

Files: `client/crates/assets/src/graphics.rs`, `client/crates/app/src/graphics.rs`.

Context:
- `assets/src/graphics.rs`: `pub struct EntityGraphics` (224) has `pub render_layer: RenderLayer` (241);
  `EntityGraphics::from_prototype(proto: &Value) -> Option<Self>` (~457) reads `kind = proto["type"]` and sets
  `render_layer` from `render_layer` or `RenderLayer::default_for(kind)`; the struct literal is `let g = Self { ...
  render_layer, ... }` (~497). `default_for` maps `"pipe" | "pipe-to-ground" | rails` and `"inserter"` to `Floor`.
- `app/src/graphics.rs` `place_inner`: `let ground = render_layer <= RenderLayer::TransportBeltEndings;` (807) and
  ```rust
          let pass = |shadow: bool| {
              if shadow {
                  SHADOW_PASS
              } else if ground {
                  0
              } else {
                  OBJECT_PASS
              }
          };
  ```
  (~840). Every body layer and the fluid pictures/covers (~1115) use `pass(...)` with key
  `(pass, layer.render_layer.unwrap_or(render_layer), e.y, e.x, i)`. Keys sort by (pass, layer, y, x, i), so a
  `Floor` sprite in `OBJECT_PASS` still draws under every `Object`-layer sprite.
- The renderer (render/src/lib.rs ~680-706) applies the shadow buffer after pass-0 sprites and before passes >= 2;
  objects (pass 4) are never darkened.
- Tests: `fluid_graphics()` (~2668) builds a `GraphicsDb::from_dump` from a json dump and readies every entity
  picture (`ready_fluid_pictures`); `fluid_placed(name, fluid, tint)` places one at tile (3, 3), facing north;
  `Fluid::None` exists.

Interfaces:
```rust
// assets/src/graphics.rs, in EntityGraphics after `render_layer`:
    /// Drawn after shadows even on a ground layer (pipes and pipes-to-ground: the game draws no shadow over
    /// them, captured 2026-12-14).
    pub over_shadows: bool,
```

Steps:
1. `from_prototype`: `let over_shadows = matches!(kind, "pipe" | "pipe-to-ground");` and add `over_shadows,` to the
   `Self { .. }` literal after `render_layer,`. (By type, so modded pipes follow.)
2. `place_inner`: right after `let ground = ...;` add `let over_shadows = g.over_shadows;` and change the pass
   closure's middle arm to `} else if ground && !over_shadows {`. Nothing else changes (shadows stay `SHADOW_PASS`,
   render layers stay `Floor`).
3. If the compiler finds another `EntityGraphics { .. }` literal, add `over_shadows: false`.

Out of scope: rails, inserter platforms, belts (not measured); the preview code (`tint_placed`); the renderer.
  Known side effect, accepted: pipes now draw after the supply-area overlay (pass 2) and placed ghosts (pass 3),
  so a pole's supply area no longer tints a pipe; the tester checks it.

Acceptance (`cargo test -p unleashed-assets` and `cargo test -p unleashed` with `CARGO_TARGET_DIR=target-f2`, all
pass; `cargo test --workspace --no-run` builds; clippy clean):
- assets test `pipes_are_drawn_over_shadows`: `from_prototype` of `{"type": "pipe-to-ground", "name": "p",
  "picture": {"filename": "p.png", "width": 32, "height": 32}}` has `over_shadows == true` and `render_layer ==
  RenderLayer::Floor`; the same JSON with `"type": "pipe"` (picture kept) → true; the `inserter_proto(true)` prototype → false.
- app test `a_placed_pipe_to_ground_is_drawn_after_shadows`: add to `fluid_graphics()`'s dump a top-level
  `"pipe-to-ground": {"ptg": {"type": "pipe-to-ground", "name": "ptg", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
  "picture": pic("ptg.png")}}`; `g.place(&fluid_placed("ptg", Fluid::None, None), &mut out)` returns true, `out` is
  not empty, and every entry whose key's pass is not `SHADOW_PASS` has `key.0 == OBJECT_PASS` and `key.1 ==
  RenderLayer::Floor`. Every existing test passes unchanged (if one counts entities in `fluid_graphics()`'s db, update
  only its count).
