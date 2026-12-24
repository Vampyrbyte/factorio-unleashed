# Harness timing and software baseline briefs

Measured 2026-12-24 on the software renderer (vanilla 2.1.25), before any change:

- **Dusk.** `take_screenshot` is always given `daytime` 0, but the client draws the surface's own time of
  day. One still view (`natural`, 512x512): MAE 13.18 at daytime 0, 36.91 at tick 7750 of the day, 52.92 at
  tick 9000. Dusk starts at tick 6250, which a long session passes.
- **Ticks.** The harness takes the client's frame and the game's screenshot 22 to 73 ticks apart. With the
  game shot on every tick around one client frame, the best match is always the shot taken in the
  `on_tick` of the tick BEFORE the client's tick: belts MAE 5.41 at offset -1 (14.02 at -2 and at 0),
  splitters 11.24 (12.98, 13.08), logistics 8.00 (10.56, 10.51), movers 6.59 (6.62, 6.67). A shot from
  `on_tick` shows the world before that tick's update, and so does what the bridge sends as the tick before.
  **Rule: a game shot at tick S goes with the client's frame at tick S + 1.**

The fix: the surface is frozen at noon, and the two sides agree on a tick. The client says when its view has
settled, the tool picks a tick a little ahead, tells both, and each takes its picture there.

HT1 (Rust) and HT2 (Python, Lua) run in parallel: no shared files. HT3 follows HT2 on the same branch.

---

## HT1 (client): `--sync` draws the offscreen view at a tick given on stdin

Goal: `unleashed --offscreen OUT --sync` prints `ready N` once the view has settled, reads a tick T from
stdin, and draws the world exactly as the bridge had it at tick T.

Context: `client/crates/app/src/offscreen.rs` (whole file), `client/crates/app/src/main.rs` (`USAGE`,
`Options`, `parse_args`, `main`), `client/crates/app/src/game.rs` (`Game`'s fields, `Game::connect`, `Game::update`).

Files: those three.

Interfaces:
- `game.rs`, two new fields of `Game`:
  - `pub stop_at: Option<u64>`: the last tick to apply messages of (offscreen `--sync`); None: no limit.
  - `stopped: bool` (private): a message of a later tick than `stop_at` has arrived.
  - Both start as `None` / `false` where `Game` is built.
- `game.rs`: `pub fn stopped(&self) -> bool` returns the field.
- `game.rs`, a free function beside `belt_time`:
  `fn past_stop(stop_at: Option<u64>, stopped: bool, tick: Option<u64>) -> bool`: whether a message is not to
  be applied. `stop_at` None → false. `tick` Some(t) → `t > stop_at`. `tick` None → `stopped`.
- `offscreen.rs`: `pub sync: bool` in `Request`, and
  `fn parse_tick(line: &str) -> Result<u64>` (trims, parses; error text `the tick on stdin isn't a number: {line:?}`).
- `main.rs`: `sync: bool` in `Options` (default false), set by `--sync`, passed in the `offscreen::Request`.

Steps:
1. In `Game::update`, first thing in the `NetEvent::Message(env)` arm: if
   `past_stop(self.stop_at, self.stopped, env.tick)`, set `self.stopped = true` and `continue`. Messages of
   ticks up to `stop_at` still apply when they arrive late. `NetEvent::Lost` is handled as before.
2. `USAGE`, after the `--timeout` line of the offscreen group, same indentation:
   `--sync                    Print "ready TICK" once the view has loaded, then draw the tick read from stdin`.
3. `offscreen::run`, with `req.sync`:
   - Before the loop: `let mut asked: Option<std::sync::mpsc::Receiver<std::io::Result<String>>> = None;`
     and `let mut target: Option<u64> = None;`.
   - Where the loop `break`s today (complete and settled for `SETTLE`): without `sync`, break as today. With
     `sync` and `asked` None: print `ready {game.world.tick}` to stdout with `println!`, flush stdout, and
     start a thread that reads one line from stdin and sends the `io::Result<String>` down a channel; keep
     the receiver in `asked`. Don't break. This happens once only.
   - After that `match`, still in the loop: if `target` is None and `asked`'s `try_recv` gives a line, parse
     it with `parse_tick`. If the tick T is lower than `game.world.tick`, bail with
     `the world is at tick {}, already past the tick {T} asked for`. Else set `target = Some(T)` and
     `game.stop_at = Some(T)`. A read error is returned as an error with context `reading the tick from stdin`.
     An empty line (stdin closed) fails in `parse_tick`.
   - If `target` is Some, `game.stopped()` and `progress.complete()`: break (no `SETTLE` wait).
   - The timeout check stays and covers the wait.
4. After the loop, `let ticks = target.unwrap_or(game.world.tick);` and use `ticks as f64` in place of
   `game.world.tick as f64` for the pose and the final `scene`, and `ticks` as the tick in the `wrote` log
   line (its format doesn't change: tools read it).
5. Extend the module's doc comment by a sentence on `--sync`.

Out of scope: the windowed client, `scene`, `SETTLE`, `Progress`.

Acceptance:
- Unit test in `game.rs`: `past_stop(None, false, Some(9))` false; `(Some(10), false, Some(10))` false;
  `(Some(10), false, Some(11))` true; `(Some(10), true, Some(9))` false; `(Some(10), false, None)` false;
  `(Some(10), true, None)` true.
- Unit test in `offscreen.rs`: `parse_tick("123\n")` is 123; `parse_tick("")` and `parse_tick("x")` are errors.
- fmt, clippy (no warnings) and `cargo test --workspace` pass; `unleashed --help` shows `--sync`.

---

## HT2 (capture tools): both pictures at the same tick, at noon

Goal: `capture.py` and `harness.py` freeze the surface's time of day and take the client's frame and the
game's screenshot of the same tick.

Context: `tools/capture/capture.py` (`run_client`, `request`, `set_daytime`, `take_screenshot`, `main`),
`tools/capture/harness.py` (`run_case`, `main`), `tools/capture/unleashed-capture/control.lua` (the header
comment, `reply`, `shot`, `burst_tick`, `HANDLERS`, the two `script.on_event` handlers at the end). HT1 gives
the client `--sync`: with it the client prints `ready N` on stdout, reads a tick from stdin and draws that
tick. Its log goes to stderr.

Files: those three.

Interfaces:
- The `shot` request gets an optional field `at`: the tick to take the screenshot in. The reply is
  `shot_queued` as now, sent when the shot is taken, or `shot_error`.
- `capture.py`:
  - `SHOT_LEAD = 60`: how many ticks after the client is ready both pictures are taken.
  - `def client_command(args, out_png, at, zoom, size, daytime=None, hand=None, cursor=None)`: the `cmd` list
    `run_client` builds today. `run_client` itself goes: nothing uses it afterwards (grep).
  - `def parse_ready(line)`: the int N of a `ready N` line, or None for anything else.
  - `def take_screenshot(args, name, at, zoom, size, water_tick=0, daytime=0, hand=None, at_tick=None)`:
    puts `at_tick` in the message as `at` when it isn't None.
  - `def capture_pair(args, out, name, at, zoom, size, water_tick=0, daytime=None, hand=None, cursor=None)`:
    writes `out/ours.png`, `out/game.png` and `out/client.log`; returns the game's tick.
  - `def set_daytime(args, daytime)`: as today with `daytime` in place of `args.daytime`.

Steps:
1. `control.lua`: next to `clear_cursor_at`, add file locals `pending_shot` (nil, or `{ msg, port }`) and
   `answered_shot` (nil, or `{ id, port, answer }`). After `shot`, add
   `local function shot_request(msg, event)`:
   - no `msg.at` → `return shot(msg)`;
   - `answered_shot` has this `id` and `port` (`event.source_port`) → return its `answer` (the reply was lost);
   - `pending_shot` has this `msg.id` and `port` → return nil (the caller resends until answered);
   - `tonumber(msg.at)` is nil or `<= game.tick` → return a `shot_error` with error
     `"tick " .. tostring(msg.at) .. " has passed (now " .. game.tick .. ")"`;
   - else set `pending_shot` and return nil.
   In `HANDLERS`, `shot = shot_request`. `burst_tick` keeps calling `shot`.
2. `control.lua`, `on_tick`, right after `burst_tick()`: if `pending_shot` and
   `game.tick >= tonumber(pending_shot.msg.at)`, clear it, call `shot` through `pcall` (an error becomes a
   `shot_error` with the message's id, as in the UDP handler), set `answered_shot`, and `reply` with the same
   second argument as the UDP handler uses.
3. `control.lua`, the UDP handler: when `ok2` is true and `answer` is nil, return without a reply.
   Document `at` in the header comment's `shot` entry.
4. `capture_pair`:
   - Start `client_command(...) + ["--sync"]` with `subprocess.Popen(..., stdin=PIPE, stdout=PIPE, stderr=<out/client.log
     opened for writing>, text=True)`. Log the command as `run_client` does.
   - A `threading.Timer(args.timeout + 30, proc.kill)` guards against a hang; cancel it in a `finally`, where the
     client is also killed if it is still running, and waited for.
   - Read stdout lines until `parse_ready` gives N. If stdout ends first, wait for the client and
     `sys.exit("the client failed:\n" + the log's last 3000 characters)`.
   - `shot_tick = N + SHOT_LEAD`. FIRST write `f"{shot_tick + 1}\n"` to the client's stdin and close it, THEN call
     `take_screenshot(..., daytime or 0, hand, at_tick=shot_tick)` (it blocks until the shot is taken). The
     order matters: the client must know its tick before the game gets there. A comment gives the rule from
     the top of this file (shot S goes with frame S + 1) and why.
   - Wait for the client; a non-zero return code exits as above. Log its `wrote` line as `run_client` does. Copy the
     screenshot to `out/game.png`. Return the tick.
5. `capture.py main()`: `set_daytime(args, args.daytime or 0)` runs always, where it runs today for `--daytime`.
   Without `--game-only`, the client run and the later `take_screenshot` become one `capture_pair` call at the
   later place (after the census and burst blocks). With `--game-only` the sleep and
   `take_screenshot` stay as they are. Update `--daytime`'s help: `(default: noon)`, and in the module docstring
   say that the surface is frozen at that time of day and that both pictures are of the same tick.
6. `harness.py`: `run_case` uses `capture_pair` in place of `run_client`, `take_screenshot` and the copy.
   `main` calls `capture.set_daytime(args, 0)` once after the scenes are painted, with a comment: the client
   draws the surface's time of day, the screenshot is at noon, and a long session would run into dusk.

Out of scope: cases.json, baseline.json, diff.py, auto.py, look.py, sheet.py, the burst and hands requests.

Acceptance:
- `python3 -m py_compile` on both files; `luac -p` on control.lua if luac is installed (else say so).
- From `tools/capture`: `python3 -c "import capture as c; print(c.parse_ready('ready 12\n'), c.parse_ready('x'))"`
  prints `12 None`.
- `grep -rn run_client tools/` has no hits.

---

## HT3 (harness, after HT2): a baseline of its own for software rendering

Goal: a client that renders in software is scored against `baseline-software.json`, not the GPU's `baseline.json`.

Context: `tools/capture/harness.py`. The client logs `offscreen GPU: NAME (BACKEND, driver ...)` in each case's
`client.log`; on Mesa's software Vulkan NAME starts with `llvmpipe`.

Files: `tools/capture/harness.py`.

Interfaces:
- `SOFTWARE_RENDERERS = ("llvmpipe", "swiftshader")`
- `def client_renderer(log)`: the text after `offscreen GPU: ` on its line in a client log, or None.
- `def is_software(renderer)`: whether the lower-cased name contains one of `SOFTWARE_RENDERERS`; None → False.
- `--baseline` defaults to None: help `(default: baseline.json, or baseline-software.json when the client renders in software)`.

Steps:
1. After the session, `renderer` is the first `client_renderer` that isn't None over the cases' `client.log`
   files that exist, in case order. The baseline path is `args.baseline`, else `TOOLS / "baseline-software.json"` if
   `is_software(renderer)`, else `TOOLS / "baseline.json"`. The baseline's reading and its two `setdefault`s move
   there from the top of `main`.
2. A new baseline file gets a `_doc` (setdefault, before the others, so it is written first): `Expected scores per
   case in cases.json (harness.py; --update-baseline rewrites the scores).`
3. Every use of `args.baseline` after the choice becomes the chosen path, the `baseline updated:` print included. After the
   choice, a None `renderer` becomes `"unknown"`. The printed summary gets a line
   `renderer: {renderer}; baseline: {path.name}`, `results.json` a `"renderer"` key, and the report's paragraph under
   the title the same two facts (escaped; `write_report` gets them as parameters).
4. The module docstring says there are two baselines and why: the renderers differ a little in filtering
   and rounding, so scores only compare on the same kind.

Out of scope: creating `baseline-software.json` (it is measured afterwards), tolerances, `judge`.

Acceptance:
- `python3 -m py_compile`.
- From `tools/capture`: `python3 -c "import harness as h; r=h.client_renderer('a\n[x] offscreen GPU: llvmpipe (LLVM 19) (Vulkan, driver y)\nb'); print(r, h.is_software(r), h.is_software('NVIDIA'), h.is_software(None))"`
  prints `llvmpipe (LLVM 19) (Vulkan, driver y) True False False`.
