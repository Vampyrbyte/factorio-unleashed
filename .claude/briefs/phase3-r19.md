# Phase 3 round 19: a filling hand goes back to the pickup; a stress scene whose inserters all work

Evidence (hand traces, ~/.cache/factorio-unleashed/hand-trace/20261214-201305 (play-bulk-inserter-1) and
-201348 (play-bulk-inserter-3)):
- After every pick of a filling stack, the game's hand goes back to the pickup position in 2-3 ticks and
  stays exactly there until the next pick or the set-off. Bulk inserter: ticks 352 pick at x -66.05, 353-354
  returning, 355 at the pickup (-66.5,-73.5), 356-358 out and back for the next item, 359-378 at the pickup,
  379 set-off. Fast inserter: same shape, back from 0.38 tiles in 2-3 ticks.
- The client leaves the hand where the pick (plus the kind-8 creep of CL1) put it: 0.5 tiles off the pickup
  for ~11 ticks per cycle (bulk), 0.3 tiles for ~21 ticks (fast). hand_trace err mean 0.579 (unit 264,
  case 1), 0.372 (unit 228, case 3).
- The creep the bridge measures between picks is the hand's chase out to each item, not a drift: the hand
  always comes back. So the kind-8 creep moves the hand the wrong way and is dropped.

User decisions (2026-12-14):
- The client applies the return to the pickup (the game's rule, the prototype's speeds); no per-tick data.
- The stress scene is fed by loaders so as many inserters as possible are working (most of PS1's were idle).

Order: CL3 and PS2 run in parallel (separate files). PS2 merges first; the tester then saves the new stress
scene and measures the baseline on phase3 (with CL1/CL2, the client still asking for `cv`), then measures
CL3 against it (see Gate).

---

## CL3 (Factorio-Unleashed client): a hand resting after a pick goes back to the pickup; the creep is dropped

Goal: with set-offs, a hand that rests after a pick (kind 1) moves from where it picked back to the
pickup position at the prototype's rotation and extension speeds and waits there; kind-8 creep events are
no longer asked for and are ignored.

Context:
- `client/crates/app/src/inserters.rs`: `Event` (24-36, kind list in the doc comment at 27), `Leg` (75-103,
  fields `creep`, `creep_ticks` at 93-96), `Hands::apply` (132; the kind-8 block at 153-160, the
  `matches!(e.kind, 1..=4 | 7 | 8)` filter just above it, the `1 | 2 if set_offs` Stay leg at 173),
  `Hands::hand` (391), `rest_point` (470), tests from 573 (`SPEC`, `event`, `assert_near`, `with_set_offs`
  at 964, the creep tests from 1121, `IN_TILE` and `resting_at_in_tile` at ~1118 and 1166).
- `client/crates/protocol/src/lib.rs`: `hello_fields` (493-502) and its test `hello_asks_for_the_new_streams`.

Files: `client/crates/app/src/inserters.rs`, `client/crates/protocol/src/lib.rs`.

Interfaces: no public signature changes. `Leg` loses `creep` and `creep_ticks`; `rest_point` is deleted.

Steps:
1. `Leg`: delete the fields `creep` and `creep_ticks` and their doc comments, and remove
   `creep: [0.0, 0.0], creep_ticks: 0.0,` from every `Leg { .. }` literal in the file (tests included).
2. `apply`: change the filter to `matches!(e.kind, 1..=4 | 7)`, so kind 8 is handled like placed (6) and
   unknown kinds (returns false, changes nothing). Delete the kind-8 block ("A creep belongs to ..."). In the
   `Event` doc comment, change "8 creep (the hand's ..." to say kind 8 (creep) is not asked for and is ignored.
3. `hand()`: delete `rest_point` and replace the `from`/`target` computation with:
   ```rust
   let from = leg.from;
   let target = match leg.to {
       Target::Pickup => spec.pickup,
       Target::Drop => spec.drop,
       // A hand resting after a pick goes back to the pickup, as the game's does (in 2-3 ticks), and
       // waits there for the next pick or the set-off.
       Target::Stay if leg.kind == 1 => spec.pickup,
       Target::Stay => from,
   };
   ```
   The turn and reach code below it stays as it is (it already moves `from` towards `target` at
   `rotation_speed` and `extension_speed` and stops there).
4. `hand()`, the `Target::Stay` lift: take the angle where the hand is now, `a`, instead of
   `polar(from, spec.base).0`:
   `Target::Stay => arc(spec.pickup, spec.drop, 1.0, a).max(arc(spec.pickup, spec.drop, -1.0, a)),`
   (for a hand that doesn't move, `a` is `from`'s angle, so nothing changes for it).
5. Tests in `inserters.rs`:
   - Delete `a_creep_moves_a_resting_hand_for_its_gap`, `a_creep_stays_inside_the_pickup_tile`,
     `a_creep_never_pulls_a_hand_back_into_the_tile` and `a_creep_without_its_pick_does_nothing`.
   - `resting_at_in_tile`: after the pick, apply a status at the same tick,
     `hands.apply(5, &event(3, 100, 2, 7, 0, IN_TILE, 0), Some(&SPEC));` (a status while resting rests
     where it says, and replaces the pick's leg at that tick), then
     `assert_near(hands.hand(5, &SPEC, 103.0).unwrap().pos, IN_TILE);`. Update its doc comment to say the
     hand rests at `IN_TILE` after a status (a pick's rest would go back to the pickup). The glide tests
     that use it stay unchanged.
   - Add the tests listed under Acceptance.
6. `protocol/src/lib.rs`: delete `m["cv"] = json!(1);` from `hello_fields`; in
   `hello_asks_for_the_new_streams` replace `assert_eq!(m["cv"], 1);` with `assert!(m.get("cv").is_none());`.
   Update the `hello_fields` doc comment if it names the creep.

Out of scope: the bridge (it keeps sending kind 8 to clients that ask; this one no longer asks), the glide
(`apply_at`, `BLEND_*`), set-off handling, cases.json.

Acceptance (`cargo test -p app inserters` and `cargo test -p protocol` pass; `cargo build --release` builds):
- `a_pick_rest_goes_back_to_the_pickup`: `with_set_offs()`, then
  `hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC))`.
  - `hand(5, &SPEC, 100.0)` is `[0.3, -1.0]` (assert_near).
  - At 101.0: `0.0 < pos[0] < 0.3`, and the distance to `SPEC.pickup` is less than at 100.0 (SPEC turns
    0.014 × 2π = 0.088 rad a tick; the turn needed is atan(0.3) = 0.291 rad, 3.3 ticks; the reach
    0.044 tiles, 1.3 ticks).
  - At 104.0 and at 150.0: `[0.0, -1.0]` (assert_near).
  - `held` at 150.0 is `Some((7, 2))`.
- `a_drop_rest_stays_where_it_dropped`: `with_set_offs()`, then
  `hands.apply(5, &event(2, 100, 1, 7, 0, [0.3, 1.2], 0), Some(&SPEC))`; `hand(5, &SPEC, 150.0).pos` is
  `[0.3, 1.2]`.
- `a_kind_8_event_is_ignored`: `with_set_offs()`, a pick `event(1, 100, 2, 7, 0, [0.3, -1.0], 0)`, then
  `hands.apply(5, &event(8, 100, 2621, 0, 4, [0.3, -1.0], 0), Some(&SPEC))` returns false, and
  `hand(5, &SPEC, 102.0).pos` equals what it was before the kind-8 event (assert_near).
- All existing tests pass (the glide tests through the changed `resting_at_in_tile`).
- `grep -n "creep" client/crates/app/src/inserters.rs` shows only the `Event` doc line about kind 8.

---

## PS2 (Factorio-Unleashed capture mod): the stress scene is fed by loaders, so its inserters all work

Goal: `inserter_stress` builds about 560 plain inserters, each taking stacks from a belt that loaders keep
full and dropping into a chest that deletes what it gets, so nearly every inserter is working at any time;
and a `census` command counts the inserters that are busy.

Context:
- `tools/capture/unleashed-capture/control.lua`: `inserter_stress_scene` (669-787) with its helpers `put`,
  `tile`, `line`, `inserter`; the scene list in the header comment (line 21); the `splitters` scene
  (789+) for `loader-1x1` with `type = "output"` facing east on an `infinity-chest` source
  (`set_infinity_container_filter(1, { name = "iron-plate", count = 100, mode = "exactly" })`) and the sink
  chest (`remove_unfiltered_items = true`), 819-830; `HANDLERS` for registering a command, and the `save`
  handler (PS1) as a model of a small handler.

Files: `tools/capture/unleashed-capture/control.lua`.

Interfaces (Lua):
- `inserter_stress_scene(msg, surface)` keeps its name, dispatch and reply
  `{ t = "scene_done", id = msg.id, placed = placed, failed = failed }`.
- New UDP command `{"t":"census","x":X,"y":Y,"r":R}` → `{ t = "census", id = msg.id, total = N, busy = B }`,
  over entities of type `inserter` in the square of half-size R around (X, Y).

Steps:
1. Keep the clearing, sand, research, `put`, `tile`, `line` and `inserter` code. Change the cleared and sanded
   area to x from `cx - 34` to `cx + 32` and y from `cy - 30` to `cy + 30` (use one `area` for the clearing,
   `destroy_decoratives` and the sand loops, replacing the hard-coded loop bounds). Delete the serpentine, the loop, the old inserter rows and the
   plate-insertion loop (step g of PS1).
2. Layout constants: `local SEG, NSEG, BANDS = 7, 8, 14`; `local x0 = cx - 28` (so the scene spans
   x0 .. x0 + SEG*NSEG, 57 columns), `local y0 = cy - 21`. Band `b = 0 .. BANDS-1` has its belt row at
   `yb = y0 + 3*b`, its inserter row at `yb + 1` and its chest row at `yb + 2` (42 rows in all, y0 .. y0+41).
3. For each band and each segment `s = 0 .. NSEG-1`, with `xs = x0 + SEG*s`:
   - belt row: `source(xs, yb)` (an infinity chest holding 100 iron plates, as `splitters` does),
     `tile("loader-1x1", xs + 1, yb, east, "output")`, and `transport-belt` facing east on
     `xs + 2 .. xs + 6` (`line`). The last belt runs into the next segment's chest, so it backs up full.
   - inserter row (`yb + 1`): `tile("medium-electric-pole", xs, yb + 1)`; nothing at `xs + 1`;
     `inserter("inserter", x, yb + 1, 0, -1)` for `x = xs + 2 .. xs + 6` (picks from the belt, drops south).
   - chest row (`yb + 2`): `sink(x, yb + 2)` for `x = xs + 2 .. xs + 6` (an infinity chest with
     `remove_unfiltered_items = true`).
   Write `source` and `sink` as local helpers in this function, copied from `splitters`.
4. After the segments of each band, one more pole at `tile("medium-electric-pole", x0 + SEG*NSEG, yb + 1)`
   so the last segment's inserters at offsets 4-6 are covered (poles are 7 apart; a medium pole supplies
   3 tiles either side and wires 9, and the inserter rows are 3 apart).
5. Power as before: the `electric-energy-interface` at `(x0 - 4.0, y0 + 2.0)` with
   `power_production = 1e9` and `electric_buffer_size = 1e9` (name its local `energy`, not `source`, which is
   the chest helper), and `tile("medium-electric-pole", x0 - 2, y0 + 1)`
   (2 tiles from the first band's pole at `(x0, y0 + 1)`); the interface's tiles reach x0 - 5, inside the
   cleared area).
6. `census`: a handler that clamps R to 1..200, finds `type = "inserter"` entities in the area on
   `game.surfaces[msg.surface or "nauvis"]`, and counts
   `total`, and `busy` = those whose `status == defines.entity_status.working` or whose
   `held_stack.valid_for_read` is true. Reply as in Interfaces; register it in `HANDLERS`.
7. Update the header comment: line 21 becomes "`inserter_stress` about 560 plain inserters taking from
   loader-fed belts into chests that delete what they get." and document `census` next to `save`.

Out of scope: the other scenes, the client, the bridge, `measure-bridge.sh`, cases.json.

Acceptance:
- `luac5.4 -p tools/capture/unleashed-capture/control.lua` passes.
- By the tester: painting `inserter_stress` (`capture.py --scene inserter_stress --at X,Y --game-only` or
  equivalent) replies with `failed` empty and `placed` = 8*14*(1 + 1 + 5 + 1 + 5 + 5) + 14 + 2 = 2032
  (source, loader, 5 belts, pole, 5 inserters, 5 sinks per segment; the end poles; the power source and its
  pole);
  after 30 s of play, five `census` calls 2 s apart (R = 30 around the scene centre, inside the cleared area; R = 28 is the least
  that covers the scene) each report
  `total` = 560 and `busy` ≥ 0.9 × 560.

---

## Gate (tester)

1. After PS2 merges: paint the new scene, save it with `{"t":"save","name":"inserter-stress"}`, and measure
   the baseline on phase3 (bridge main): `CLIENT=client/target/release/unleashed tools/measure-bridge.sh
   <write-dir>/saves/_autosave-inserter-stress.zip 40`. Report the `census` numbers too.
2. CL3, on its branch build: the same measurement. Pass if
   - the `inserters` module ms per tick ≤ baseline × 1.15 + 0.05 ms;
   - UPS ≥ 59.5;
   - the client's frame ms p99 ≤ baseline × 1.10;
   - `ie` bytes per second ≤ baseline × 1.5 (it should fall: no kind 8).
3. CL3 score: `tools/capture/hand_trace.py --case play-bulk-inserter-1` and `--case play-bulk-inserter-3`
   (release client, `--nested`; the script takes the capture lock itself, so no outer `flock`).
   Before (phase3): err mean 0.579 (unit 264) and 0.372 (unit 228). CL3 merges if the err mean of both
   falls, and report rest_jumps, swing_jumps and lags before and after.

---

## PS3 (Factorio-Unleashed capture tools): capture.py paints the stress scene, counts busy inserters and saves

Goal: `capture.py --game-only --scene inserter_stress --census 30 --save-as inserter-stress` paints the scene,
reports how many inserters are busy, and leaves a save for `measure-bridge.sh`, with no hand-made UDP calls.

Context: `tools/capture/capture.py`: `parse_args` (106; the `--scene` choices at 121), `request(args, msg,
answers)` (453), `paint_scene` (473), `main` (675; the `--game-only` settle sleep, then `take_screenshot`
and `shutil.copyfile(shot, out / "game.png")`), `INSTANCE`, `log`. The mod's replies: `scene_done` with
`placed` and `failed`; `census` → `{t="census", total, busy}` or `shot_error`; `save` → `{t="saved", name}`
or `shot_error`, writing `INSTANCE / "write" / "saves" / f"_autosave-{NAME}.zip"`.

Files: `tools/capture/capture.py`.

Steps:
1. Add `"inserter_stress"` to the `--scene` choices.
2. `paint_scene`: return the reply. Take `placed = reply.get("placed")` and add " (placed N)" to its log line
   only when `placed` is not None (several scenes reply without it).
3. New options in `parse_args`: `--census` (`type=int`, `metavar="R"`, default None), `--census-wait`
   (`type=float`, default None; `main` uses 30.0 when it is None), `--save-as` (`metavar="NAME"`, default None).
   After the existing `--every` checks and before `return args`, check in this order:
   ```python
   if (args.census is not None or args.census_wait is not None or args.save_as) and not args.game_only:
       ap.error("--census, --census-wait and --save-as need --game-only")
   if args.census_wait is not None and args.census is None:
       ap.error("--census-wait needs --census")
   if args.census is not None and not args.scene:
       ap.error("--census needs --scene")
   if args.census is not None and args.census < 1:
       ap.error("--census R must be at least 1")
   if (args.census is not None or args.save_as) and args.fast_replace_table:
       ap.error("--census and --save-as don't go with --fast-replace-table")
   if args.save_as and args.burst is not None:
       ap.error("--save-as doesn't go with --burst")
   if args.save_as and not re.fullmatch(r"[A-Za-z0-9_-]+", args.save_as):
       ap.error("--save-as: letters, digits, - and _ only")
   ```
   (import `re` if it isn't imported.)
4. `main`: before the `with session(args)` block, next to `missing = None`, add `census = None` and
   `scene_placed = None`. Set `scene_placed = paint_scene(...).get("placed")`.
   - Census: right after the `--game-only` settle sleep (before any burst), when `args.census` is not None:
     sleep `args.census_wait if args.census_wait is not None else 30.0`; then 5 times, 2 s apart, send
     `request(args, {"t": "census", "x": X, "y": Y, "r": args.census}, ("census", "shot_error"))` with X,Y
     from `args.scene_at or args.at`; a `shot_error` exits with `sys.exit(f"census failed: {reply.get('error')}")`;
     log each as `census: busy B of T`; collect `{"total": T, "busy": B}` in `census`, and write that list
     to `out / "census.json"` (indent=1).
   - Save: after `shutil.copyfile(shot, out / "game.png")`, when `args.save_as`: let
     `path = INSTANCE / "write" / "saves" / f"_autosave-{args.save_as}.zip"`; delete it if it exists; send
     `request(args, {"t": "save", "name": args.save_as}, ("saved", "shot_error"))` (`shot_error` exits with
     its error); then poll every 0.25 s until `path` exists and its size is the same on two polls 1 s apart,
     up to `args.timeout` (exit with "the save never appeared at PATH" otherwise); log `saved to PATH`.
   - Add `"census": census` and `"scene_placed": scene_placed` to the `capture.json` dict.
5. Update the module docstring's usage lines with the new options.

Out of scope: the mod, other tools, the client.

Acceptance:
- `python3 -m py_compile tools/capture/capture.py` passes; `python3 tools/capture/capture.py --help` lists
  `inserter_stress`, `--census`, `--census-wait`, `--save-as`.
- Each of these exits with code 2 in `parse_args` (no Factorio started), stderr containing the quoted text:
  `--census 30` → "need --game-only"; `--game-only --census 30` → "--census needs --scene";
  `--game-only --census-wait 5` → "--census-wait needs --census"; `--game-only --save-as 'a b'` →
  "letters, digits"; `--game-only --burst 2 --save-as x` → "doesn't go with --burst".
- By the tester: the full command in Goal, under the capture lock (capture.py does not take it itself).
