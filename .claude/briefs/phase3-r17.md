# Phase 3 round 17: measure inserter hand jerkiness

The look.py run on 2026-12-14 (look/20261214-144753) passed all five cases. The user noted that plain and
fast inserters with the stack bonus look "very jerky" while the game's are smooth: mostly (a) the hand
stepping while it fills its stack at the pickup, and (b) a stall at the pickup and then a jump as the
swing starts. The swing itself looks smooth.

Hypotheses (from code reading, not measured yet):
- H1 (a): every `ie` event re-anchors the hand to the game's reported position with no blend
  (`inserters.rs` `apply`, `let from = e.hand;`). The hand creeps along the belt while it fills, and the
  client only sees that creep at events (about every 2 ticks), so it steps.
- H2 (b): the set-off is back-dated to the last check that found the hand at rest, and arrives late.
  The hand rests until the event lands, then jumps partway into the swing.

Neither can be measured today: the capture mod logs the game's `held_stack_position` per tick
(`{"t":"hands"}`), but the client has no matching log. HT1 and HT2 add one and a comparison. They are
measurement tools, not fixes. HT1 and HT2 run in parallel (no shared files); both start from `phase3`.

## HT1: the client logs every drawn inserter hand per frame (`--hand-trace PATH`)

Goal: `unleashed --hand-trace PATH` writes a CSV with one row per drawn inserter hand per `scene()` call
and one row per new `ie` event applied.

Context: `client/crates/app/src/stats.rs` (`FrameLog`: the pattern to copy, `create` at line 126, `row` at
137); `client/crates/app/src/main.rs` (the hand-parsed options loop at about line 154, `--stats-csv` at
172-174, `Game::connect` at 429); `client/crates/app/src/game.rs` (`Game` at 81, `scene` at 1032, the
hand lookup at 1504, `ServerMsg::HandEvents` at about 375-392); `client/crates/app/src/inserters.rs`
(`Event` at 20, `HandLook` at about 47).

Files: create `client/crates/app/src/hand_trace.rs`; change `main.rs` (add `mod hand_trace;`, the option,
setting the field), `game.rs` (the field and two call sites).

Interfaces:
```rust
// hand_trace.rs
pub struct HandTrace { file: std::io::BufWriter<std::fs::File>, start: std::time::Instant }
impl HandTrace {
    /// Creates the file and writes the header line `row,wall_ms,t,world_tick,unit,a,b,c`.
    pub fn create(path: &std::path::Path) -> anyhow::Result<Self>;
    /// `f,{wall_ms:.3},{ticks:.4},{world_tick},{unit},{x:.4},{y:.4},{lift:.4}`
    pub fn frame(&mut self, ticks: f64, world_tick: u64, unit: u64, pos: [f64; 2], lift: f64);
    /// `e,{wall_ms:.3},{e.tick},{world_tick},{unit},{e.kind},{hx:.4},{hy:.4}` (hx, hy = e.hand)
    pub fn event(&mut self, world_tick: u64, unit: u64, e: &crate::inserters::Event);
    /// Flushes the buffer; errors ignored.
    pub fn flush(&mut self);
}
// game.rs, in `pub struct Game`:
pub hand_trace: Option<crate::hand_trace::HandTrace>,
```
`wall_ms` is `self.start.elapsed().as_secs_f64() * 1000.0`. Write errors are ignored (`let _ = writeln!`),
as in `FrameLog::row`.

Steps:
1. Write `hand_trace.rs` as above. Use the same imports and error context as `FrameLog::create`.
2. `main.rs`: add `hand_trace: Option<std::path::PathBuf>` to the options struct, next to `stats_csv`.
   Also add `hand_trace: None,` in the options initialiser (main.rs:130-136, beside `stats_csv: None,`).
   Parse `"--hand-trace"` exactly like `"--stats-csv"` (error text `--hand-trace needs a path`). Add it to
   the `USAGE` const (main.rs:71), in the same style as `--stats-csv`. After `Game::connect` (line
   429), when the option is set: `game.hand_trace = Some(hand_trace::HandTrace::create(path)?);`.
3. `game.rs`: initialise `hand_trace: None` wherever `Game` is constructed.
4. In `scene()`: as the first statement, `let mut trace = self.hand_trace.take();`. `scene()` has no early return; it ends with the
   tuple expression `(&self.sprites, &self.boxes, lighting)` (game.rs:1985). Immediately before that
   tuple, call `if let Some(t) = trace.as_mut() { t.flush(); }` and then `self.hand_trace = trace;`. The flush is needed because look-style runs end the client with SIGTERM. At the hand
   lookup (line 1504), after `let hand = hands.hand(e.unit, &spec, ticks);`, add
   `if let (Some(t), Some(h)) = (trace.as_mut(), hand) { t.frame(ticks, w.tick, e.unit, h.pos, h.lift); }`.
   `w` is `let w = &self.world;` (game.rs:1122).
5. In the `ServerMsg::HandEvents` arm, after `let new = self.hands.apply(...)`:
   `if new { if let Some(t) = self.hand_trace.as_mut() { t.event(self.world.tick, e.unit, &event); } }`.
6. Do not change any behaviour when the option is absent.

Out of scope: `inserters.rs` logic, the bridge, any Python.

Acceptance:
- A unit test in `hand_trace.rs`, `writes_frame_and_event_rows`, creates a trace in
  `std::env::temp_dir().join(format!("hand-trace-test-{}.csv", std::process::id()))`. It calls
  `frame(100.25, 101, 7, [1.5, -2.0], 0.5)` and then `event(101, 7, &Event { kind: 7, tick: 99, a: 0, b: 0,
  c: 0, hand: [1.25, -2.5], belt: 0 })`, then `flush()`, and reads the file back. There are 3 lines. Line 1 is the header.
  Line 2 starts with `f,` and ends with `,100.2500,101,7,1.5000,-2.0000,0.5000`. Line 3 starts with `e,` and
  ends with `,99,101,7,7,1.2500,-2.5000`. The test removes the file.
- `cargo test -p unleashed` passes, and `cargo build --release` builds.
- `unleashed --hand-trace` with no path exits with `--hand-trace needs a path`.

## HT2: `tools/capture/hand_trace.py`: run a case, log both hands, compare

Goal: one command runs a look.py case's scene with the game and the client. It collects the game's
per-tick hand log and the client's `--hand-trace` log, and prints per-inserter numbers for H1 (steps
while resting) and H2 (swing start lag).

Context: `tools/capture/look.py` (`LOCK` at 35, `open_client` at 52, `close_client` at 58, `main` at 134:
the lock, `capture.session`, `goto` and `setup` requests per case); `tools/capture/capture.py`
(`add_session_args` 69, `session` 417, `request` 453, `log` 65, `INSTANCE`); the capture mod's
`{"t":"hands"}` request (`unleashed-capture/control.lua` 1352-1385): fields `x, y, r, ticks, path`,
reply `hands_started` (or `hands_busy`). It writes once, after `ticks` ticks, to
`INSTANCE/"write"/"script-output"/path`, with no header. Rows are `tick,unit,name,direction,px,py,hx,hy,status`.
The client CSV from HT1 has the header `row,wall_ms,t,world_tick,unit,a,b,c`. Its rows are
`f,wall_ms,ticks,world_tick,unit,x,y,lift` and `e,wall_ms,event_tick,world_tick,unit,kind,hx,hy`.

Files: create `tools/capture/hand_trace.py` only.

Interfaces (Python):
```python
def load_game(path) -> dict[int, dict[int, tuple[float, float]]]      # unit -> tick -> (hx, hy)
def load_client(path) -> dict[int, list[tuple[float, float, float]]]   # unit -> [(t, x, y)] from f rows, file order
def truth(game_unit: dict[int, tuple[float, float]], t: float) -> tuple[float, float] | None
    # linear interpolation between ticks floor(t) and floor(t)+1; None if either is missing
def analyse(game_unit, frames) -> dict
    # keys: frames, err_mean, err_p95, err_max, rest_jumps, swing_jumps, lags (list[float])
def self_test() -> None
def main() -> None
```

Steps:
1. CLI: `ap = argparse.ArgumentParser(...)` and `capture.add_session_args(ap, client_default=REPO / "client" /
   "target" / "release" / "unleashed")`. Add `--case` (default `play-bulk-inserter-2`), `--seconds` (int,
   default 20), `--radius` (float, default 4), `--cases-file` (default `tools/capture/cases.json`) and
   `--self-test` (store_true: run `self_test()` and exit 0). Call `ap.set_defaults(output="DP-1")`, as look.py:45 does.
2. Run: create the output folder `capture.CACHE / "hand-trace" / time.strftime("%Y%m%d-%H%M%S")`. Take
   the capture lock as look.py does (`look.LOCK`, `fcntl.flock`; import `look`). Inside
   `with capture.session(args), SideBySide(args.output, capture.log) as windows:` (`from kwin_place import
   SideBySide`, as look.py does)
   - Load `spec = json.loads(args.cases_file.read_text())`. For each `s` in `spec.get("scenes", [])` call
     `capture.paint_scene(args, s["name"], s["at"])`, exactly as look.py's `main` does. The case's
     inserters come from those scenes.
   - Find the case by `name` in `spec["cases"]`. Parse `x, y` from `case["at"]`.
   - Send `capture.request(args, {"t": "goto", "x": x, "y": y, "zoom": 1}, ("goto_done", "shot_error"))`.
     If the case has `setup`, also send `capture.request(args, dict(case["setup"], t="setup", x=x, y=y),
     ("setup_done", "shot_error"))`.
   - Start the client with `subprocess.Popen([args.client, "--bridge", str(args.port), "--factorio",
     args.factorio, "--zoom", "2", "--hand-trace", str(out / "client.csv")], stdout=open(out /
     "client.log", "w"), stderr=subprocess.STDOUT)`. Zoom 2 keeps the case's inserters in view.
     Then call `windows.update(args.factorio_pid, proc.pid)` once after 2 s, as look.py does, so the
     client window is placed visibly and keeps rendering.
   - Sleep 5 s (connect and warm up). Then send `capture.request(args, {"t": "hands", "x": x, "y": y, "r":
     args.radius, "ticks": args.seconds * 60, "path": "capture/hands.csv"}, ("hands_started",
     "hands_busy"))`. Exit with a message on `hands_busy`. Delete any old
     `capture.INSTANCE / "write" / "script-output" / "capture" / "hands.csv"` before the request.
   - Wait up to `args.seconds + 15` s for that file to appear and stop growing (two equal sizes 1 s apart).
     Copy it to `out / "game.csv"`. Close the client with `look.close_client(proc)`.
3. Analysis (pure functions):
   - `truth`: `t0 = floor(t)`, `f = t - t0`, interpolate between `game_unit[t0]` and `game_unit[t0+1]`.
   - `analyse`: use only frames where `truth` is not None. `err` is the distance between the client
     `(x, y)` and `truth(t)`. Report its mean, p95 (sorted list, index `int(0.95 * (n - 1))`) and max.
   - Steps: for consecutive used frames i-1, i with `dt = t_i - t_{i-1} > 0`, let `d = |p_i - p_{i-1}|` and
     `g = |truth(t_i) - truth(t_{i-1})|`. A jump is `d > g + 0.05` (tiles). It is a rest jump if the game's
     speed at the frame, `|truth(t_i) - truth(t_i - 1)| < 0.02` (skip the frame if that truth is None),
     and a swing jump otherwise.
   - Lags: a game swing start is a tick T where the game speed `|g[T+1] - g[T]| >= 0.02` and all of the
     5 ticks before it had speed `< 0.02`. A client swing start is the first frame time `t` whose client
     speed `d / dt >= 0.02` (tiles per tick) after at least 5 ticks of client time at `< 0.02`. Match each
     game start with the first client start in `[T - 5, T + 15]`, at most once each. The lag is
     `t_client - T`. Unmatched game starts are not listed.
4. `main` after the run: for each unit in both logs, print one line:
   `unit name frames err_mean err_p95 err_max rest_jumps swing_jumps lags=[..] median_lag`. Use 3 decimals,
   and take `name` from the game CSV. Write the same lines to `out / "report.txt"` and print the output
   folder path.
5. `self_test()` uses synthetic data:
   - (i) Game, ticks 0-40: the hand is at (0, 0) for ticks up to 20, at (0.1 * (T - 20), 0) for ticks
     20-30, and at (1.0, 0) after that. Client: frames every 0.25 tick from t = 0 to 35, on the
     interpolated truth. Expect `rest_jumps == 0`, `swing_jumps == 0`, `err_max < 1e-9`, and exactly one
     lag, in `[0.0, 0.25]`. The game's start is tick 20 and the client's is frame 20.25.
   - (ii) The same game; the client rests at (0, 0) until t = 23, then jumps to `truth(23)` and follows
     it. Expect `swing_jumps >= 1` and one lag in `[2.75, 3.25]`.
   - (iii) The same game; the client equals the truth, plus 0.1 x added on frames with t in [10, 12).
     Expect `rest_jumps == 2`, for the step at 10 and the step back at 12.
   Use `assert` with messages, and print `self-test ok`.

Out of scope: look.py, capture.py, the capture mod, the client.
Note for the tester: an empty `client.csv` means the client window was not drawing (occluded); report it.

Acceptance: `python3 tools/capture/hand_trace.py --self-test` prints `self-test ok` and exits 0, and
`python3 -m py_compile tools/capture/hand_trace.py` passes. The real run needs Factorio and goes to the
tester.
