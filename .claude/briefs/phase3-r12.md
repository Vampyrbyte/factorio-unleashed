# Phase 3, round 12 briefs: automated play tests

Decided with the user (2026-12-12): the play cases that check what gets built become automatic. The client plays
a script of named controls and mouse tiles. The capture mod reports what is built. A runner checks it against the
case's expected list. The static held-preview cases are confirmed from a review sheet of the game window next to
the client. AT1–AT4 run in parallel, and no two touch the same file.

Measured: the client (Wayland only, winit without x11) opens its window inside a headless gamescope with
`--expose-wayland` (`gamescope --backend headless --expose-wayland -W 1280 -H 720 -w 1280 -h 720 -- unleashed
...`). It made a swapchain and drew, checked on 2026-12-12. So the runner can start the client hidden, connected
to the nested capture game's bridge.

## AT1 (client): `--input-script FILE` plays named controls and mouse tiles

Goal: `unleashed --input-script FILE` runs the normal windowed client and plays a script. The script presses and
releases controls by their config.ini names, using the bindings the client read (the running game's config), and
points the mouse at world positions. Each step is logged. A script step can end the client.

Context (client/crates/app/src):
- main.rs: `Options` (~91) and `parse_args` (~123; `--factorio-config` at ~183 is a flag with a path), `USAGE`
  (~60–80). `App` (~267), `App::new` (~298). `fn mods(&self) -> Mods` (~438) reads `self.modifiers`
  (`ModifiersState`, set only by `WindowEvent::ModifiersChanged`). `fn input(&mut self, input: Input, pressed:
  bool)` (~453) is where keys and mouse buttons go. `fn redraw` (~563): it starts by borrowing `self.window` and `self.renderer` (`let (Some(window), Some(renderer)) = ...`, ~564) for the whole function; `let viewport = ...` (~577); then
  `if let Some(game) = self.game.as_mut()` (~604), where `game.playing && game.connected()` gate the frame's
  work, and `let at = self.camera.screen_to_world(self.cursor, viewport);` (~612). `WindowEvent::RedrawRequested`
  (~766) exits when `self.exit_due(Instant::now())`.
- keybinds.rs: `Control` (~17), `Control::ALL` (~56), `fn name(self) -> &'static str` (~88), `Keybinds::bindings(&self,
  c: Control) -> &[Binding]` (~449), `Binding { mods: Mods, input: Input }`, `Mods { shift, control, alt }`.
- camera.rs: `screen_to_world(&self, p: DVec2, viewport: DVec2) -> DVec2` (~223) is `centre + (p - viewport * 0.5) /
  pixels_per_tile()`.
- game.rs: `pub world: World` (~84). `World::player: Option<(u64, [f64; 2])>` (crates/world/src/lib.rs ~183).

Files: `client/crates/app/src/input_script.rs` (new), `main.rs`, `keybinds.rs`, `camera.rs`.

Interfaces:
```rust
// keybinds.rs
impl Control { /// The control with config.ini name `name` (as `name()` gives it). None for an unknown name.
    pub fn from_name(name: &str) -> Option<Control>; }
// camera.rs
/// The window pixel showing world point `w`: the inverse of `screen_to_world`.
pub fn world_to_screen(&self, w: DVec2, viewport: DVec2) -> DVec2;
// input_script.rs
#[derive(Debug, Clone, PartialEq)]
pub enum Step { Wait(std::time::Duration), Press(Control), Release(Control), Tap(Control), Mouse([f64; 2]), Shift(bool), Exit }
pub struct Script { /* steps, next index, wait deadline, a pending tap release */ }
impl Script {
    /// Parses `{"steps": [...]}`. Each step is one of: {"wait_ms": N}, {"press": NAME}, {"release": NAME},
    /// {"tap": NAME}, {"mouse": [X, Y]} (world tiles, floats), {"shift": BOOL}, {"exit": true}. An unknown control
    /// name or step shape is an error that names the step's index.
    pub fn parse(text: &str) -> anyhow::Result<Script>;
    /// The steps to apply at `now`: each step from the next one up to (not including) a wait whose deadline
    /// hasn't come. A wait's deadline is set when the wait is reached. A `Tap(c)` is returned as `Press(c)`, and
    /// `Release(c)` is returned first on the following call. Empty once all are done.
    pub fn due(&mut self, now: std::time::Instant) -> Vec<Step>;
    pub fn done(&self) -> bool;
}
```

Steps:
1. keybinds.rs: add `Control::from_name`, searching `Control::ALL` by `name()`. Test: `from_name("reverse-rotate") ==
   Some(Control::ReverseRotate)`, `from_name("quick-bar-button-3") == Some(Control::QuickBar(3))`, `from_name("nope")
   == None`.
2. camera.rs: add `world_to_screen`: `(w - self.centre) * self.pixels_per_tile() + viewport * 0.5`. Test: a round
   trip through `screen_to_world` returns the point (within 1e-9) at zoom 1 and zoom 2.
3. input_script.rs: `Script` and `Step` as above (serde_json `Value` parsing, as other modules do). Tests:
   parsing every step shape; an unknown control name errors naming the index; `due` returns
   `[Press(Build), Mouse([1.5, 2.5])]` up to a 100 ms wait and nothing more until `now + 100 ms`; a `Tap` gives
   `Press` then `Release` on the next call; `done()` after the last step.
4. main.rs:
   - Add `--input-script PATH` (`input_script: Option<PathBuf>`), with a USAGE line: `--input-script PATH   Play a script of
     controls and mouse positions (JSON; for automated play tests)`. In `main`, after the `--offscreen` branch and before
     `App::new`, read the file and `Script::parse` it, adding context naming the file (`with_context`), and return
     the error with `?`, so a bad script ends the program before the window opens. Change `App::new(opts: Options)` to
     `App::new(opts: Options, script: Option<Script>)` and keep it as the field `script: Option<Script>`.
   - New `App` fields: `script_started: bool`, `script_mouse: Option<DVec2>`, `script_held: Vec<Control>` (controls
     the script holds), `script_shift: bool`, `script_exit: bool`.
   - Add `fn apply_script(&mut self, viewport: DVec2, now: Instant)`, called as the first thing in `redraw`, before the
     window and renderer are borrowed:
     `let viewport = self.renderer.as_ref().map(|r| { let (w, h) = r.size(); DVec2::new(w as f64, h as f64) });`
     `if let Some(v) = viewport { self.apply_script(v, Instant::now()); }`
     (only when `self.script` is Some). The script then acts on the frame about to be drawn.
     - It does nothing until the game is ready: `self.game` is Some, `playing`, `connected()`, and
       `world.player.is_some()`. The first time it's ready, log `script: start`, set `script_started`, and from then
       on call `due(now)`.
     - Apply each step and log it as `script: <step>` (e.g. `script: press build`, `script: mouse -60.5,-80.5`).
       `Press(c)`: take `self.keybinds.bindings(c).first()`; if there's none, log `script: no binding for <name>`
       and go on. Otherwise push `c` to `script_held`, set the modifiers (below), and call
       `self.input(binding.input, true)`. `Release(c)`: call `self.input(binding.input, false)`, remove `c` from
       `script_held`, set the modifiers. `Mouse(p)`: `script_mouse = Some(p)`. `Shift(b)`: `script_shift = b`, set
       the modifiers. `Exit`: `script_exit = true`.
     - The modifiers: `self.modifiers` becomes SHIFT if `script_shift` or any held control's first binding has
       `mods.shift`, and likewise CONTROL and ALT (`ModifiersState::SHIFT | ...`). That way a held build-ghost (SHIFT +
       mouse-button-1) keeps Shift down until it's released, and `{"shift": false}` alone doesn't drop it while a held
       control needs it. Set the modifiers before calling `input` on a press, and after it on a release.
     - Every frame while `script_mouse` is Some: `self.cursor = self.camera.world_to_screen(p, viewport)` and
       `self.cursor_inside = true`. The camera follows the character, so the pixel is worked out again each frame.
     - When `done()` first becomes true, log `script: done`.
   - In `WindowEvent::RedrawRequested`, exit as for `exit_due` when `self.script_exit` is set.
   - When a script is given, ignore `WindowEvent::ModifiersChanged`, `Focused(false)`'s modifier clear,
     `CursorMoved`, `CursorEntered` and `CursorLeft`, so a stray real pointer or focus change in the window can't disturb the script.

Out of scope: tools/capture; recording scripts; any change to how input is handled once it reaches `App::input`.

Acceptance:
- `CARGO_TARGET_DIR=target-at1 cargo test -p unleashed` passes. `cargo clippy --workspace --all-targets` is clean.
- `unleashed --input-script /nonexistent` exits non-zero with a message naming the file. A file with
  `{"steps":[{"press":"nope"}]}` exits non-zero, naming step 0 and "nope".
- `git diff --stat` lists only the four files.

## AT2 (capture mod): a `state` query: what the player's force built near a spot, and the inventory

Goal: a `state` request returns the player-force entities and ghosts in a square round a tile, with positions
relative to that tile, plus counts of the player's main inventory and what the cursor holds. The runner (AT3)
compares this with a case's expected list.

Context: `tools/capture/unleashed-capture/control.lua`. `play_setup` (~1488) shows how to get player 1, the
surface and the main inventory. `place_entities` (~1457) builds at `(cx + dx + 0.5, cy + dy + 0.5)`. `HANDLERS`
(~1522). Handlers return a table with `t` and `id = msg.id`, and the dispatcher replies (errors become
`shot_error`).

Files: `tools/capture/unleashed-capture/control.lua` only.

Interfaces: request `{"t":"state","x":X,"y":Y,"r":R}`. Reply `{"t":"state","id":N,"entities":[...],"inventory":{NAME:
COUNT,...},"cursor":NAME or ""}`. An empty cursor is `""` (a Lua nil would drop the key). An empty Lua table goes into
the JSON as `[]`, so `entities` and `inventory` may arrive as `[]` when empty; the reader allows for that. Each entity is `{"name":N,"type":T,"ghost":G,"dx":DX,"dy":DY,"dir":D}`, plus
`"io":"input"|"output"` for underground belts (real or ghost), and `"mirror":true` only when the entity is
mirrored.

Steps:
1. Add `local function state(msg)`. `cx, cy = math.floor(msg.x), math.floor(msg.y)` and `r = math.floor(msg.r or
   10)`. Find entities with `surface.find_entities_filtered { area = {{cx - r, cy - r}, {cx + r + 1, cy + r + 1}}, force
   = "player" }`. Skip `type == "character"`.
2. For each: `ghost = e.type == "entity-ghost"`. `name = ghost and e.ghost_name or e.name`. `type = ghost and e.ghost_type or
   e.type`. `dx = e.position.x - (cx + 0.5)`, `dy = e.position.y - (cy + 0.5)`, both rounded to the nearest 1/256 so
   floats compare cleanly. `dir = e.direction` (0–15). For underground belts (`type == "underground-belt"`):
   `io = e.belt_to_ground_type`, inside `pcall` (it works for ghosts of undergrounds too; if it raises, leave `io`
   out). `mirror = e.mirroring` inside `pcall`; include it only when true.
3. The inventory: `player.character.get_main_inventory()` (or `player.get_main_inventory()`), `get_contents()`. In 2.x
   this is a list of `{name, count, quality}`, so sum the counts per name. The cursor:
   `player.cursor_stack.valid_for_read and player.cursor_stack.name or ""`.
4. Sort `entities` by `(dy, dx, name)` so the reply is stable. Add `state = state` to `HANDLERS`. Document the
   request and reply in a comment above the function, in the style of `play_setup`'s.
5. `place_entities`: when the entry has `amount` (resources such as iron-ore need one), set `args.amount =
   tonumber(p.amount)` on the one argument table before the `if p.ghost` branch (there is a single `create_entity`
   call). Add `"amount":A` to the entry list in
   `play_setup`'s doc comment.

Out of scope: capture.py, look.py, cases.json.

Acceptance:
- `luac -p tools/capture/unleashed-capture/control.lua` passes.
- `git diff --stat` lists only control.lua.
- The planner checks it live: after `--setup-case` on a case with ghosts (including a ghost underground pair), a
  `state` request lists them with `ghost: true` and the right `dx`, `dy`, `dir`, and `io` for the undergrounds. If
  `belt_to_ground_type` raises on ghosts, `io` is left out for them (step 2), and the planner then writes ghost
  underground expectations without `io`.

## AT3 (capture tools): `auto.py` plays a case's script and checks what got built

Goal: `tools/capture/auto.py [CASE ...]` runs every case with an `auto` script (or the ones named) against the
nested capture game, and reports for each whether the game's state matches its `expect`. It runs with no window on
the desktop.

Context:
- `tools/capture/harness.py` is the model: `parse_args` builds on `capture.add_session_args`, and `main` runs
  `with capture.session(args):`, paints every scene in `spec["scenes"]` (`capture.paint_scene(args, name, at)`),
  then loops over cases.
- capture.py: `session(args)` (~394), `request(args, msg, answers)` (~430; answers is a tuple of reply types),
  `move_player(args)` (~227; uses `args.at` and `args.zoom`), `log(...)`, `CACHE`. The setup request
  `request(args, dict(case["setup"], t="setup", x=x, y=y), ("setup_done", "shot_error"))` is at ~679-688.
  `--nested` runs Factorio hidden in gamescope; the runner always sets it.
- look.py `open_client` (~52) shows the client's command: `[args.client, "--bridge", str(args.port), "--factorio",
  args.factorio, "--zoom", str(zoom)]`.
- The client's new options (AT1): `--input-script PATH` (a JSON `{"steps": [...]}`, with steps `{"wait_ms": N}`,
  `{"press": NAME}`, `{"release": NAME}`, `{"tap": NAME}`, `{"mouse": [X, Y]}` in world tiles, `{"shift": BOOL}`,
  `{"exit": true}`) and `--exit-after SECONDS`. The client logs `script: start`, one `script: ...` line per step,
  and `script: done`.
- The capture mod's new request (AT2): `{"t":"state","x":X,"y":Y,"r":R}`, answered by `{"t":"state","entities":[{name,
  type, ghost, dx, dy, dir, io?, mirror?}],"inventory":{name: count},"cursor":name|null}`. `dx`/`dy` are relative to
  the tile's centre. A 1x1 entity placed with `place`'s `dx, dy` reports those numbers; an entity of even width or
  height is snapped by the game, so it reports a half-tile offset, and expectations use the reported values.

Files: `tools/capture/auto.py` (new), and the `_doc` of `tools/capture/cases.json` (one new string appended).

Case fields (a play case may have them; look.py and harness.py ignore them):
- `auto`: a list of script steps, as the client takes them, except that `mouse` is `[DX, DY]` in tiles relative to
  the case's `at`. The runner turns it into the world tile's centre `[cx + DX + 0.5, cy + DY + 0.5]`, with
  `cx, cy = floor(at)`.
- `expect`: `{"entities": [{name, dx, dy, dir?, ghost?, io?, mirror?}], "exact": true|false (default true),
  "inventory": {NAME: DELTA}, "cursor": NAME or "" (optional), "log": [SUBSTRING, ...], "r": R (default: setup.clear,
  else 10), "new": true|false (default false)}`. With `new`, entities that are also in `before` (same name, dx, dy,
  dir, ghost) are left out of `after` before matching: for cases without `clear` (the pond), whose area may hold
  earlier cases' entities.
- `place` entries may now have `amount` (AT2), for resources such as iron-ore. Mention it in the doc string.
- `still`: used by AT4's sheet, not by this runner. Document it with the rest: `{"hand": ITEM, "cursor": [DX, DY]}` or a
  list of those, and `scene` (a scene name) when the case needs that scene painted.

Steps:
1. `parse_args`: `capture.add_session_args(ap, client_default=capture.REPO / "client" / "target" / "release" / "unleashed")`, positional `cases` (names, default every case with `auto`),
   `--cases FILE` (default TOOLS/cases.json), `--out DIR` (default `capture.CACHE / "auto" / <timestamp>`),
   `--client-timeout SECONDS` (default 120). Set `args.nested = True`. Unknown case names exit listing the cases that
   have `auto`.
2. `main`: `with capture.session(args):` paint every scene in `spec["scenes"]`, then for each case:
   a. `args.at = case["at"]`, `args.zoom = float(case.get("zoom", 1))`, `capture.move_player(args)`. Then the setup
      request, if the case has `setup`. Then `time.sleep(0.5)`.
   b. `before = request(args, {"t": "state", "x": x, "y": y, "r": r}, ("state", "shot_error"))`.
   c. Write the script: the case's `auto` steps with `mouse` turned into world tiles, preceded by `{"wait_ms": 1000}`
      and followed by `{"wait_ms": 1500}, {"exit": true}`. Write it to `<out>/<case>/script.json`.
   d. Run the client hidden: `["gamescope", "--backend", "headless", "--expose-wayland", "-W", "1280", "-H", "720",
      "-w", "1280", "-h", "720", "--", args.client, "--bridge", str(args.port), "--factorio", args.factorio,
      "--zoom", str(zoom), "--input-script", script, "--exit-after", str(args.client_timeout)]`. Send stdout and stderr
      to `<out>/<case>/client.log`, `start_new_session=True`, and wait up to `client_timeout + 30` s. On a timeout,
      kill the process group (`os.killpg`) and record the case as `error: client timed out`.
   e. `time.sleep(1.0)`, so the game acts on the last commands. Then `after = request(...state...)`. Save `before` and
      `after` as `<out>/<case>/state.json`.
   f. Judge (step 3) and print `PASS case` or `FAIL case: <reasons>`.
3. Judging, as a function `judge(case, before, after, log_text) -> list[str]` (reasons; empty means pass). Read the
   replies with `entities = r.get("entities") or []`, `inventory = r.get("inventory") or {}` and `cursor =
   r.get("cursor", "")`, since an empty table arrives as `[]`:
   - Entities: compare `expect["entities"]` with `after`'s entities (minus those in `before`, with `new`). An entry matches an actual entity when
     `name`, `dx`, `dy` (within 0.01) are equal, and `dir`, `ghost`, `io`, `mirror` too, but only where the entry gives
     them (`ghost` defaults to false). Match greedily, each actual entity at most once. Every unmatched expected
     entry is a reason (`missing: ...`). When `exact` (the default), every unmatched actual entity is a reason too
     (`extra: ...`).
   - Inventory: for each `NAME: DELTA`, `after.get(NAME, 0) - before.get(NAME, 0)` must equal DELTA.
   - Cursor: when `expect` has `cursor`, `after["cursor"]` must equal it.
   - Log: each substring must appear in the client log after its `script: start` line. No `script: start` at all is a
     reason (`script never started`).
4. Write `<out>/results.json` (`{case: {"pass": bool, "reasons": [...]}}`) and print a summary line `N passed, M
   failed`. Exit non-zero if any failed.
5. Add `judge` tests as plain asserts behind `if __name__ == "__main__" and sys.argv[1:] == ["--self-test"]` (the
   tools have no pytest): a pass; a missing entity; an extra entity with `exact`; none with `exact: false`; `new` leaving
   out an entity that was in `before`; an inventory given as `[]`; a wrong inventory delta; a log substring missing.
6. cases.json `_doc`: append one string describing `auto`, `expect` and `still` as above. Change nothing else in
   cases.json.

Out of scope: the client, control.lua, look.py, harness.py; writing `auto` for any case.

Acceptance:
- `python3 -m py_compile tools/capture/auto.py` and `python3 tools/capture/auto.py --self-test` pass.
- `python3 tools/capture/auto.py no-such-case` exits non-zero before Factorio starts, listing the cases with `auto`
  (none yet is fine).
- cases.json parses, and only its `_doc` changes.
- `git diff --stat` lists only auto.py and cases.json.

## AT4 (capture tools): `sheet.py` makes the review sheet for the static cases

Goal: `tools/capture/sheet.py [CASE ...]` captures every case with a `still` spec (or the ones named) from the game's
window and from the client. It writes one image per still, with the game on the left, the client on the right, and
the case's title and steps under them, plus an `index.html` listing them all. The user confirms the static cases by
looking at it.

Context:
- capture.py does one still today:
  `python3 capture.py --client CLIENT --nested --window-grab --setup-case CASE --scene SCENE --scene-at X,Y --size
  768x512 --hand ITEM --cursor X,Y --name N --out DIR`. That writes `window.png` (the game's 1920x1080 window, the
  player at its centre, the game's own preview at the cursor) and `ours.png` (the client at the case's `at` and zoom).
  The client's view is the centre of the window: crop `window.png` with
  `-crop {w}x{h}+{(1920-w)//2}+{(1080-h)//2}`.
- `--setup-case` takes `at` and `zoom` from the case. Pass `--scene` only when the case needs one: a case whose `at`
  lies inside a scene from `spec["scenes"]` (the water pond at 0,40 covers x -24..23, y 16..63, plus its shore within
  4 tiles). Simplest rule: the case may give `still.scene` (a scene name), and the runner passes `--scene NAME
  --scene-at <that scene's at>`.
- The `still` field: `{"hand": ITEM, "cursor": [DX, DY], "scene": NAME?}` or a list of those. The cursor is relative
  to the case's `at` (floor), so the world tile is `cx + DX, cy + DY`.
- Images: ImageMagick 7 (`magick`) is installed. PIL is used by harness.py.

Files: `tools/capture/sheet.py` (new) only.

Steps:
1. `parse_args`: positional `cases` (default every case with `still`), `--cases FILE` (default TOOLS/cases.json),
   `--client` (default `REPO/client/target/release/unleashed`), `--out DIR` (default `capture.CACHE / "sheet" /
   <timestamp>`), `--size WxH` (default 768x512). Unknown names exit listing the cases that have `still`.
2. For each case and each still (index i): run capture.py as a subprocess with the options above (`--name
   f"{case}-{i}"`, `--out <out>/<case>-<i>`). Use `sys.executable` and TOOLS/capture.py. Check the return code. On
   failure, record the case as failed with the tail of its output, and go on.
3. Compose with PIL: the window crop (the game) and `ours.png` side by side, labelled "game" and "client" in a strip
   above. Under them, the case's `title` in bold-ish text, then its `play` steps wrapped to the image width, in a white
   strip. Save `<out>/<case>-<i>.png`.
4. `index.html`: for each image, the case name, then the image at full width. A summary line at the top lists any
   failed captures. Print its path.
5. A capture takes about a minute (it starts Factorio each time). Print progress `[k/n] case`.

Out of scope: cases.json (AT3 documents `still`), capture.py, harness.py.

Acceptance:
- `python3 -m py_compile tools/capture/sheet.py` passes.
- `python3 tools/capture/sheet.py no-such-case` exits non-zero listing the cases with `still` (none yet is fine).
- `git diff --stat` lists only sheet.py.
- The planner runs it live on one case once `still` is added.
