# Phase 3 round 18: smooth stack-filling inserter hands, at scale

Evidence (round 17 hand traces, ~/.cache/factorio-unleashed/hand-trace/20261214-1518*, -1519*):
- (a) While a stack fills, the game's hand creeps along the belt at about 0.04 tiles per tick. The client
  holds it still and then steps 0.2-0.45 tiles on each pick event (kind 1). Pick events are exact and on time.
- (b) A set-off (kind 7) from a collect carries a stale hand position. For the bulk inserter it is a median
  1.24 tiles from the game's hand at the stamped tick (picks, drops and syncs are all 0.000 off). The next
  sync then pulls the hand 1.75 tiles. Fast set-offs are detected only 0.625 tiles past the pickup edge,
  stamped at the previous check, and arrive up to 3 ticks late, so the hand jumps when they land.

User decisions (2026-12-14):
- The bridge sends the hand's creep speed with the picks; it does not send per-tick positions. It must
  scale to tens of thousands of inserters.
- The client draws with no delay: a late event is caught up with a short glide, not a snap.
- A stress scene gates the merge on cost.

Order: PS1, BR1 and CL1 run in parallel; they touch separate files and repos. CL2 runs after CL1 is merged
(same file). The stress baseline is measured after PS1 merges and before BR1, CL1 or CL2 merge.

New event kind 8 (CREEP), the same 9-wide `ie` record:
`[8, unit, tick, vx, vy, gap, hx, hy, belt]`
- `tick`: the tick of the pick it follows (the same tick as that kind-1 event).
- `vx, vy`: the hand's velocity in 1/65536 tile per tick, rounded to the nearest integer.
- `gap`: the ticks between the two picks it was measured over.
- `hx, hy`: the hand at the pick, in 1/256 tile, as in the kind-1 event.
- `belt`: as in the kind-1 event.

Sent only to a client whose hello says `"cv": 1`, and always right after the kind-1 event it belongs to.

---

## PS1 (Factorio-Unleashed): an inserter stress scene, a save command, and a client override for measure-bridge.sh

Goal: the capture mod can build `inserter_stress`, a self-feeding grid of about 500 working plain inserters
chasing items on belts. It can save the game to a named save, and `tools/measure-bridge.sh` can run the
release client.

Context:
- `tools/capture/unleashed-capture/control.lua`: `logistics_scene` (535) and its helpers `put`, `tile`,
  `line`, `inserter` (560-592); `INSERTER_FACINGS` (527); `scene(msg)` dispatch (1203; add a branch like
  `logistics` at 1220); `ensure_research()` (334); the UDP `HANDLERS` table (1586).
- `tools/measure-bridge.sh`: `client=$repo/client/target/debug/unleashed` (line 25).

Files: `tools/capture/unleashed-capture/control.lua`, `tools/measure-bridge.sh`.

Steps:
1. Add `local function inserter_stress_scene(msg, surface)` after `logistics_scene`. Let
   `cx, cy = math.floor(msg.x), math.floor(msg.y)` and `W = 44`. The grid spans x from `cx - 22` to
   `cx + 22` and y from `cy - 16` to `cy + 16`.
   a. Clear entities except `character` and decoratives in `{{cx-28, cy-18}, {cx+24, cy+18}}`, and lay
      `sand-1` there, exactly as `logistics_scene` does.
   b. Give plain inserters a stack, so they collect (several picks per load, as in the user's cases):
      `for name, t in pairs(game.forces.player.technologies) do if name:find("^inserter%-capacity%-bonus") then t.researched = true end end`.
      Do not call `ensure_research()`: it grants no capacity bonus.
   c. Copy `put`, `tile`, `line` and `inserter` from `logistics_scene` into this function unchanged. They
      are local closures; do not refactor `logistics_scene`.
   d. Belt serpentine: one closed loop of `transport-belt`. Rows `k = 0..15` lie at `y = cy - 15 + 2k`
      (so `y0 = cy - 15` and `y15 = cy + 15`).
      Even `k` runs east from `x0 = cx - 22` to `x1 = cx + 21`; odd `k` runs west from `x1` to `x0`.
      - At the end of each row except the last, a south-facing belt at `(x1, y + 1)` for even `k`, or at
        `(x0, y + 1)` for odd `k`, joins it to the next row. Turn the row's last tile south too.
      - Close the loop: from the end of row 15 (odd, so it ends at `x0`) place belts west to `(x0 - 1, y15)`,
        then north along `x = x0 - 1` from `y15` to `y0`, then east at `(x0 - 1, y0)` into row 0.
      - Set the directions so items flow round the loop. A corner tile faces the way it leaves.
   e. Inserter rows sit at `y = cy - 14 + 2k` for `k = 0..14`, between belt rows `k` and `k + 1`. In each,
      for `x` from `x0 + 1` to `x1 - 1`:
      - if `(x - x0) % 6 == 3`, put a `medium-electric-pole` (poles at x0+3, x0+9, …, x0+39 cover every
        inserter column x0+1 … x0+42);
      - otherwise, `inserter("inserter", x, y, 0, -1)` for even `k` (picks from the north row) or
        `inserter("inserter", x, y, 0, 1)` for odd `k`.
   f. Power: `put("electric-energy-interface", x0 - 4.0, y0 + 2.0)`, then set `power_production = 1e9` and
      `electric_buffer_size = 1e9` on it, as the other scenes do (control.lua 302-305). Add a
      `medium-electric-pole` with `tile("medium-electric-pole", x0 - 2, y0 + 1)`; it wires to the pole at
      `(x0 + 3, y0 + 1)`, 5 tiles away.
   g. Items: after placing, loop over `surface.find_entities_filtered{area = {{cx-28, cy-18}, {cx+24, cy+18}},
      name = "transport-belt"}`, and for both lines `i = 1, 2` of each, call
      `belt.get_transport_line(i).insert_at_back({name = "iron-plate", count = 1})` twice.
   h. Return `{ t = "scene_done", id = msg.id, placed = placed, failed = failed }`.
2. In `scene(msg)`, add `if msg.name == "inserter_stress" then return inserter_stress_scene(msg, surface) end`
   next to `logistics`.
3. Add a UDP handler `save`: `{"t":"save","name":NAME}`. It calls `game.auto_save(NAME)`, which writes
   `saves/_autosave-NAME.zip` in the instance's write dir, and replies `{ t = "saved", id = msg.id, name = NAME }`.
   Reject a name that does not match `^[%w%-_]+$` with `{ t = "shot_error", id = msg.id, error = "bad name" }`.
   Register it in `HANDLERS`.
4. `measure-bridge.sh`: change line 25 to `client=${CLIENT:-$repo/client/target/debug/unleashed}`, and add
   `# CLIENT overrides the client binary (e.g. client/target/release/unleashed).` to the header comment.

Out of scope: other scenes, the bridge, the client, cases.json.

Acceptance:
- `luac5.4 -p tools/capture/unleashed-capture/control.lua` passes.
- `bash -n tools/measure-bridge.sh` passes.
- The scene, the save and the measurement are checked by the tester:
  - it paints `inserter_stress` with `capture.py --scene inserter_stress --at X,Y --game-only`, or the
    tester's equivalent;
  - `failed` is empty, the inserters (525) move and collect stacks, and the loop keeps flowing after 60 s;
  - it saves with `{"t":"save","name":"inserter-stress"}`;
  - it runs `CLIENT=client/target/release/unleashed tools/measure-bridge.sh <write-dir>/saves/_autosave-inserter-stress.zip 40`.

---

## BR1 (Unleashed-Bridge): the set-off from a collect is dated and placed where the hand really left, and picks carry the creep speed (kind 8)

Goal:
- A collect's set-off (kind 7) carries the hand's position at the last check that found it still, and a
  tick worked back from where the hand is now.
- A client with `cv` gets a kind-8 CREEP event after each pick that follows another pick in the same collect.

Context (repo `/home/jim/repos/Unleashed-Bridge`, branch `main`, file `mod/scripts/inserters.lua`):
- `emit` (464); `tell_set_off` (483); `collect_leave` (613).
- `check_idle_leg`'s collect branch (623-670): it reads `px, py` every check, computes `along`, and sets
  `st.collect_checked = now`.
- `check` (723): the `cnt > was` branch emits PICKED at ~762. The collect start at ~812-820 sets
  `st.mode = "collect"; st.collect_from = now; st.hx, st.hy = px, py` on every pick of a collect.
- `leg_ticks(st, hx, hy, ea, er)` (170): ticks from a hand position to the end at angle `ea`, radius `er`.
- `world.fixed(v)`.
- Kinds are at 65-69.
- Hello flags: session.lua 657 (`so = msg.so == 1`) and 686 (`s.client.so = msg.so == 1`).
- Tests: `tests/world/14_inserter_set_off.py` (helpers `hand_inserter`, `hold`, `sets`, `run_plan`), run by `tools/run-tests.sh`.
- Docs: `docs/PROTOCOL.md`, the `hello` row (167) and the `ie` row (359).

Files: `mod/scripts/inserters.lua`, `mod/scripts/session.lua`, `tests/world/14_inserter_set_off.py`, `docs/PROTOCOL.md`.

Steps:
1. Kinds: add `local CREEP = 8` after `SET_OFF`.
2. Hello: add `cv = msg.cv == 1` to the client table at session.lua:657, and `s.client.cv = msg.cv == 1`
   beside line 686.
3. Collect check position. In the collect branch, where `st.collect_checked = now` is set (the hand is
   still), also set `st.cx, st.cy = px, py`. In `check`, where `st.collect_checked = nil` is set (~785),
   also set `st.cx, st.cy = nil, nil`. In `collect_leave`, clear `st.cx, st.cy` together with `st.collect_checked`.
4. `collect_leave(st, now, from, left)` gets a fourth parameter: true only at the call where `left` was
   detected (line 649: `collect_leave(st, now, st.collect_checked or st.collect_from, true)`). The timeout call
   (line 663) is unchanged and passes nothing, so it behaves exactly as before (tick `from`, position
   `st.hx or st.x`). The function becomes:
   ```lua
   local function collect_leave(st, now, from, left)
     local still = left and st.cx
     local rx, ry = still and st.cx or st.hx or st.x, still and st.cy or st.hy or st.y
     local tick = from
     if still then
       -- (Where the hand is now, worked back at the prototype's speeds: it left its last still
       -- position that many ticks ago, but not before that check.)
       local p = st.e.held_stack_position
       local gone = leg_ticks(st, rx, ry, st.da, st.dr) - leg_ticks(st, p.x, p.y, st.da, st.dr)
       tick = math.max(from, math.min(now, now - math.max(0, gone)))
     end
     tell_set_off(st, now, tick, rx, ry)
     st.collect_checked, st.cx, st.cy = nil, nil, nil
     st.mode = "to_drop"
     st.pred = tick + leg_ticks(st, rx, ry, st.da, st.dr)
     st.legs = st.legs + 1
     probe_leg(st, now, tick)
     schedule(st, math.max(now + 1, st.pred))
   end
   ```
   Keep the existing comment above the function, and change "its last pick, or the last check that found
   it still there" to say the tick is worked back from where the hand is now.
5. Creep. In `check`'s `cnt > was` branch, right after `emit(st, PICKED, ...)`:
   ```lua
   local client = storage.f3d.client
   if client and client.cv and st.mode == "collect" and st.kt and now > st.kt then
     local gap = now - st.kt
     emit(st, CREEP, now, math.floor((px - st.kx) * 65536 / gap + 0.5),
       math.floor((py - st.ky) * 65536 / gap + 0.5), gap, hx, hy, st.pu)
   end
   st.kt, st.kx, st.ky = now, px, py
   ```
   Where a collect ends (`collect_leave`) and wherever `st.mode` is set to something other than `"collect"`,
   do not clear `kt`. A creep is sent only when `st.mode == "collect"` at the pick, so the first pick of a
   collect (mode not yet `"collect"`) sends none but records `kt`.
   - Check that `st.mode` is still the previous check's mode at that point (the collect start at ~812
     runs later in `check`). If it is not, use `was_mode = st.mode` read at the top of `check` instead.
     Say which in the commit message.
6. `docs/PROTOCOL.md`:
   - `hello` row: add `cv` (1: the client wants kind-8 creep events).
   - `ie` row: add kind 8 with the record layout from this file's header.
   - Note that a collect's set-off carries the last still position and a worked-back tick.

Out of scope: the client, `ih`, the scheduler and budget, non-collect set-offs.

Acceptance (`tools/run-tests.sh` passes; new tests appended to `tests/world/14_inserter_set_off.py`):
- **creep:** send a hello with `"so": 1, "cv": 1` (and the file's other hello fields). `e = hand_inserter(29.5)`,
  then `tick(120); take()` as the other tests do. Plan: rel 10 holds 1 plate at HOME; rel 14 holds 2 at
  `CREEP_2` (30.25, 30.2). Run 30 ticks. (Measured by the checker on the fake: this gives
  `[8, unit, k2, 4096, 0, 4, …]`.)
  - `sets(msgs, unit, 8)` has exactly one record `r`.
  - Let `k1, k2` be the ticks of the two kind-1 records for the unit, and `gap = k2 - k1`.
  - `r[2] == k2`, `r[5] == gap`, `r[3] == floor(0.25 * 65536 / gap + 0.5)` and `r[4] == 0`.
  - Do not assume the gap is 4: a collect is checked every `O.chase` ticks.
- **no creep without `cv`:** send a hello with `"so": 1` and no `cv`, and run the same plan on a new
  `hand_inserter(28.5)`. There are no kind-8 records. If 28.5 gives no events at all (outside the focus),
  use 31.5 and say so in the commit.
- **set-off position:** with `so` on, a new hand. Plan:
  - rel 10: a pick, 1 plate at HOME;
  - the next tick the bridge checks it: the hand moves to `CREEP_1` (30.125, 30.2), still holding 1, with
    no new pick (within MOVED of HOME, so still);
  - at least one check later: it moves to `MOVED_TO` (30.5, 30.2), still holding 1.

  Base the tick numbers on the existing test in this file that gets a kind 7 from a collect's `left`
  (B, H or J). Keep each step before the collect's timeout.

  The kind-7 record's `hx, hy` equal `fixed(30.125), fixed(30.2)`, the last still check's position. Before
  this change it was the last pick's position, HOME.
- **set-off tick:** in that test, the kind-7 tick is greater than or equal to the tick of the last check
  that found the hand still, and at most the detection tick.
- Existing tests in the file still pass. On the fake, `gone` works out to 0, so a `left` set-off's tick
  becomes the detection tick. The checker found that B (expected rel 18), H (18) and J (58) then give
  20, 19 and 60.
  - Change those tick checks to "at or after the last check that found the hand still, and at most the
    detection tick", and list each one in the commit message.
  - C and S (the timeout path) must still pass unchanged.

---

## CL1 (Factorio-Unleashed client): kind-8 creep moves a resting hand along the belt

Goal: the client asks for creep (`"cv": 1`) and applies kind 8 to the resting leg of the pick it follows.
That leg's hand moves at the creep velocity for at most `gap` ticks, kept inside the pickup tile.

Context: `client/crates/app/src/inserters.rs`:
- `Event` (20) and `Leg` (71);
- `Hands::apply` (120): it returns false at once for kinds outside `1..=4 | 7` (the `matches!` at ~127),
  then dedups on the `seen` key `(tick, kind, a, c)`;
- `Hands::hand` (310): the `Target::Stay` branch uses `leg.from`;
- `insert_leg` (381);
- the tests from 660 on, with their helpers `event(kind, tick, a, b, c, hand, belt)` and `SPEC`.

`client/crates/protocol/src/lib.rs`: `hello_fields` (496-501) and its test (514-516).

Files: `inserters.rs`, `protocol/src/lib.rs`.

Steps:
1. `hello_fields`: add `m["cv"] = json!(1);`, and extend its test to expect `cv == 1`.
2. `Leg`: add `creep: [f64; 2]` (tiles per tick) and `creep_ticks: f64`. Every place that builds a `Leg`
   sets them to `[0.0, 0.0]` and `0.0`.
3. `apply`: add `8` to the `matches!` at ~127 (`1..=4 | 7 | 8`). Right after the dedup check, before the
   kind match, handle `e.kind == 8`:
   - find the leg in `arm.legs` with `start == e.tick`, `kind == 1` and `to == Target::Stay`;
   - if one exists, set `creep = [e.a as f64 / 65536.0, e.b as f64 / 65536.0]` and
     `creep_ticks = e.c.max(0) as f64`;
   - return `true` (new) whether or not a leg was found. Kind 8 never builds a leg.
   - Put the `8` in the doc comment of `Event::kind`.
4. `hand`: let `from = rest_point(leg, spec, elapsed)` for `Target::Stay` legs and `leg.from` otherwise,
   and use `from` in place of `leg.from` throughout `hand`:
   ```rust
   /// Where a resting hand is `elapsed` ticks into its leg: moved at its creep for at most
   /// `creep_ticks`, inside its pickup tile.
   fn rest_point(leg: &Leg, spec: &ArmSpec, elapsed: f64) -> [f64; 2] {
       if leg.creep_ticks == 0.0 { return leg.from; }
       let k = elapsed.min(leg.creep_ticks);
       let axis = |i: usize| {
           let p = leg.from[i] + leg.creep[i] * k;
           let lo = spec.pickup[i].floor();
           // (The creep stops at the tile's edge, and never takes a hand already past an edge further out.)
           p.clamp(lo.min(leg.from[i]), (lo + 1.0).max(leg.from[i]))
       };
       [axis(0), axis(1)]
   }
   ```
   The `Target::Stay` lift code uses `from` too.

Out of scope: the bridge, the blend (CL2), game.rs.

Acceptance (new tests in `inserters.rs`, using the existing helpers and `SPEC`):
- **`a_creep_moves_a_resting_hand_for_its_gap`:**
  - Start from the existing `with_set_offs()` helper (a set-off at tick 10), then a pick
    `event(1, 100, 2, 7, 0, P, 0)`, where `P` is a point inside SPEC's pickup tile at least 0.3 tiles from
    every edge of that tile, then `event(8, 100, 2621, 0, 4, P, 0)` (0.04 tiles per tick in x, gap 4).
  - With `v = 2621.0 / 65536.0`: `hand(…, 102.0).pos` is `P + [2.0 * v, 0]` (±1e-9).
  - `hand(…, 110.0).pos` is `P + [4.0 * v, 0]` (the gap caps it).
  - Choose `P` so that `P.x + 4.0 * v` stays inside the tile, and assert that as part of the test setup.
- **`a_creep_stays_inside_the_pickup_tile`:** the same with `e.a = 655360` (10 tiles per tick). The hand's x
  at 104 equals the tile's east edge `floor(SPEC.pickup[0]) + 1.0`.
- **`a_creep_never_pulls_a_hand_back_into_the_tile`:** a pick at a `P` 0.3 tiles past the tile's north edge,
  with creep `e.a = 0, e.b = 2621` (moving south, back in). At 100 the hand is at `P` exactly. At 104 it is
  `P + [0, 4v]` (it may move inwards).
- **`a_creep_without_its_pick_does_nothing`:** a kind 8 for a tick with no pick leg leaves the hand where
  it was (same `pos` as before the event), and `apply` returns true.
- `cargo test -p unleashed` and `cargo test -p unleashed-protocol` pass. If the protocol crate has
  another name, use the name in `client/crates/protocol/Cargo.toml`. Use
  `CARGO_TARGET_DIR=target-<worktree>`.

---

## CL2 (Factorio-Unleashed client): a late event glides the hand instead of snapping (after CL1)

Goal: when an applied event moves the hand from where the client was drawing it, the difference fades out
over `BLEND_TICKS = 4.0` ticks rather than showing as a jump.

Context:
- `inserters.rs` after CL1: `Arm` (~95), `apply`, `hand`.
- `game.rs`: the `ServerMsg::HandEvents` arm (~375-395), which calls
  `self.hands.apply(e.unit, &event, self.arm_specs.get(&e.unit))`; `self.clock: Option<(f64, Instant)>` (109),
  where the last animation tick is `self.clock.map(|(t, _)| t)`.

Files: `inserters.rs`, `game.rs`.

Interfaces:
```rust
const BLEND_TICKS: f64 = 4.0;
const BLEND_MAX: f64 = 3.0; // tiles: a bigger change is a real jump (placed, teleported) and snaps
// Arm gets: blend: Option<([f64; 2], f64)>,  // (offset to add, animation tick it was made at)
impl Hands {
    /// `apply`, then, when the hand drawn at animation tick `now` moved by more than 0.01 and at most
    /// BLEND_MAX tiles, keeps the difference as a blend that fades out over BLEND_TICKS.
    pub fn apply_at(&mut self, unit: u64, e: &Event, spec: Option<&ArmSpec>, now: Option<f64>) -> bool;
}
```

Steps:
1. `apply_at`:
   - If `spec` or `now` is None, return `self.apply(unit, e, spec)`.
   - Otherwise:
     - let `before = self.hand(unit, spec, now)` (with any running blend), then
       `new = self.apply(unit, e, spec)`, then set the arm's `blend = None` and let
       `after = self.hand(unit, spec, now)` (without a blend);
     - if `new` and both are `Some`, let `d = before.pos - after.pos`;
     - if `0.01 < |d| <= BLEND_MAX`, set the arm's `blend = Some((d, now))`;
     - otherwise set `blend` back to what it was before.
   - Return `new`.
   - `before` includes any blend still running and `after` doesn't, so a new blend takes over from the drawn
     position and blends chain without a jump.
2. In `hand`, after computing `pos`: if the arm has `blend = Some((d, t0))` and `t0 <= t < t0 + BLEND_TICKS`,
   add `d * (1.0 - (t - t0) / BLEND_TICKS)` to `pos`. Leave `lift` and `held` unchanged.
3. `game.rs`: in the `HandEvents` arm, replace the `apply` call with
   `self.hands.apply_at(e.unit, &event, self.arm_specs.get(&e.unit), self.clock.map(|(t, _)| t))`.

Out of scope: the bridge, the clock, the other callers of `apply` (tests keep using it).

Acceptance (new tests in `inserters.rs`):
- **`a_late_event_glides`:**
  - Start from `with_set_offs()` (a set-off at tick 10, so its swing is over well before 100), then a hand
    resting at `A` from a pick at 100.
  - The sync at the same tick replaces the pick's leg; that's expected.
  - `apply_at` a sync `event(4, 100, …)` placing it at `A + [0.3, 0]`, with `now = Some(103.0)`.
  - `hand(…, 103.0).pos == A` (±1e-6), and `hand(…, 105.0).pos == A + [0.15, 0]`.
  - `hand(…, 107.0).pos == A + [0.3, 0]`.
- **`a_far_jump_snaps`:** the same with an offset of 5 tiles: `hand(…, 103.0).pos == A + [5.0, 0]`.
- **`blends_chain_without_a_jump`:** after `a_late_event_glides`' first sync, `apply_at` a second sync at
  101 placing it at `A + [0.6, 0]`, with `now = Some(105.0)`. `hand(…, 105.0).pos` equals what it was just
  before (`A + [0.15, 0]`, ±1e-6).
- **`no_clock_no_blend`:** `apply_at(..., None)` behaves like `apply`.
- `cargo test -p unleashed` passes.

---

## Gate (tester, after each of BR1+CL1 and CL2 merges into a test build)

- **Stress:** run `CLIENT=client/target/release/unleashed tools/measure-bridge.sh <stress save> 40` before
  (phase3 + bridge main, with PS1) and after. Pass if all of these hold:
  - the `inserters` module ms per tick after ≤ before × 1.15 + 0.05 ms;
  - UPS ≥ 59.5;
  - the client's frame ms p99 after ≤ before × 1.10;
  - `ie` bytes per second (the `/f3d-status` byte counter over the run) after ≤ before × 1.5.
  Report the absolute numbers.
- **Smoothness:** `tools/capture/hand_trace.py` for cases play-bulk-inserter-1, -2 and -3. For the
  target unit, report: the client's frame-to-frame steps during rest (count > 0.1 tile; max), the set-off
  start lag, and the max jump at the swing start, before and after.
  - Note that the tool's automatic rest/swing split uses 0.02 tiles per tick, below the creep speed;
    classify by hand from the logs as in round 17.
