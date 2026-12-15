# Phase 3 round 20: a plain inserter's filling hand creeps along the belt; a bulk hand still goes back

Evidence (hand traces 2026-12-15, ~/.cache/factorio-unleashed/hand-trace/20261215-120137 (play-bulk-inserter-2,
unit 277, plain inserter) and -120225 (play-bulk-inserter-1, unit 264, bulk inserter)):
- Plain inserter (rotation 0.014, extension 0.035): after its first pick at tick 535 the game's hand never goes
  back to the pickup. Its distance from the pickup position is 0.298 at the pick, 0.300 at 537, 0.307 at 540,
  0.42 at 543 (pick 2), 0.48 at 545, 0.55 at 548, 0.54 at 549 (pick 3 and set-off). It moves along the belt at
  0.032-0.037 tiles a tick the whole time (x stays about -53.79, y -71.52 -> -71.05).
- Bulk inserter: 1-2 ticks after each pick the hand is exactly at the pickup position (distance 0.000 at 506,
  510-529), and its distance falls between a pick and the next check (0.351 at pick 502 -> 0.240 at 504).
- The client (round 19, CL3) moves every pick's rest back to the pickup, so the plain hand jumps out again at
  each pick: one-frame steps of 0.213, 0.411 and 0.506 tiles per cycle (hand_trace swing_jumps 90, err mean
  0.286, p95 0.576).

User decision (2026-12-15): the bridge's creep again, but only when the game's hand really creeps; hands that
go back to the pickup keep round 19's behaviour.

The rule (bridge): a collect is checked every O.chase = 2 ticks. At the first check after a pick that isn't
itself a pick, the hand "creeps" when it is more than RET = 8/256 tile from the pickup position and its
distance from the pickup hasn't fallen by more than RET since the pick. That decision drives kind 8:
- at a pick that leaves the hand resting (cnt < cap), if the last decision of this inserter was a creep, a
  kind 8 with c = 1 and that creep's velocity comes with the pick (same tick): in a steady run of collects the
  client knows at once;
- at the check, if the decision differs from what was sent with the pick (a creep and no kind 8 was sent, or no
  creep and one was sent), a kind 8 with c = 2 says so from there: velocity (0, 0) for "goes back".

Order: BR2 (Unleashed-Bridge, branch from main) and CL4 (Factorio-Unleashed client, branch from phase3) run in
parallel: different repositories. Both merge before the tester measures (see Gate).

---

## BR2 (Unleashed-Bridge): kind 8 creep only for a hand that really creeps

Goal: for a client whose hello says `cv`, kind 8 says that a collecting hand creeps along its belt (c = 1 with
the pick, c = 2 as a correction at the check after the pick), using the rule above; the old pick-to-pick creep
is gone.

Context:
- `mod/scripts/inserters.lua`: the kind list and the CREEP comment (60-74), `MOVED` / `PAST_EDGE` (75-83),
  `O` with `chase = 2` (~107), `describe` (~262-266: `st.ppx, st.ppy` the pickup position, tiles; nil when the
  entity has none), `hand_fixed(e)` (~462, returns hx, hy in 1/256 and px, py in tiles), `collect_leave` (620),
  `check_idle_leg` (640; the collect branch with `so`, ~650-675, sets `st.collect_checked, st.cx, st.cy`),
  `check` (the `cnt > was` branch with the CREEP block at ~780-790, `st.kt, st.kx, st.ky`), the collect entry at
  ~842 (`if st.cap > 1 and cnt < st.cap and st.mode ~= "to_drop" then`).
- `tests/world/14_inserter_set_off.py` (helpers `hand_inserter`, `hold`, `sets`, `run_plan`, constants HOME,
  CREEP_1, CREEP_2; the creep test at ~215-236, "no creep without cv" at ~238-249). Run all bridge tests with
  `python3 tests/test_bridge.py` from the repo root.
- `docs/PROTOCOL.md`: the `hello` row (`cv`, line ~167) and the `ie` row (kind 8, line ~359).

Files: `mod/scripts/inserters.lua`, `tests/world/14_inserter_set_off.py`, `docs/PROTOCOL.md`.

Interfaces: wire record unchanged in shape: `[8, unit, tick, vx, vy, c, hand x, hand y, belt]`. vx, vy the
velocity in 1/65536 tile per tick (rounded with `math.floor(v * 65536 + 0.5)`); c now 1 (with a pick, same tick)
or 2 (a correction at a check); hand x, hand y (1/256) the hand at `tick`; belt `st.pu`.

Steps:
1. Add a constant after `PAST_EDGE`, with its comment:
   ```lua
   -- (CREEP) A hand this close (tiles) to its pickup position has gone back to it: it doesn't creep.
   local RET = 8 / 256
   ```
   Rewrite the CREEP comment (70-74) to say: for a client whose hello says `cv`; a collecting hand that stays
   out after a pick and follows its items along the belt (a slow hand), found at the first check after a pick:
   more than RET from the pickup, and no nearer to it than at the pick by more than RET. c = 1: sent with a
   pick that leaves the hand resting (same tick), when the inserter's last finding was a creep, with that
   creep's velocity; c = 2: sent at the check when the finding differs from what came with the pick, with the
   velocity found (0, 0: the hand goes back to the pickup). Fields as in Interfaces.
2. Per-inserter state on `st` (no init needed, nil = none):
   - `st.kp`: the tick of a pick whose check is still to come (nil: none);
   - `st.kx, st.ky`: the hand (tiles) at that pick (keep the names; `st.kt` is deleted everywhere);
   - `st.ks`: true when a c = 1 kind 8 went with that pick;
   - `st.kvx, st.kvy`: the last finding's velocity (tiles per tick), nil when the last finding was "goes back"
     or there was none. Kept across collects (never reset but by a finding).
3. In `check`, replace the CREEP block and `st.kt, st.kx, st.ky = now, px, py` (~782-790) with:
   ```lua
   -- (The creep: a pick that leaves the hand resting is checked again on the next collect check.)
   local client = storage.f3d.client
   if client and client.cv and st.cap > 1 and cnt < st.cap and st.mode ~= "to_drop" then
     st.kp, st.kx, st.ky, st.ks = now, px, py, false
     if st.kvx then
       emit(st, CREEP, now, math.floor(st.kvx * 65536 + 0.5), math.floor(st.kvy * 65536 + 0.5), 1, hx, hy, st.pu)
       st.ks = true
     end
   else
     st.kp = nil
   end
   ```
4. Add a local function just before `check_idle_leg`:
   ```lua
   -- (CREEP) The first collect check after a pick: does the hand creep? Sends a c = 2 kind 8 when the
   -- finding differs from what went with the pick. Needs the pickup position.
   local function creep_check(st, now, hx, hy, px, py)
     local t0 = st.kp
     st.kp = nil
     if not st.ppx or now <= t0 then
       return
     end
     local d0 = math.sqrt((st.kx - st.ppx) ^ 2 + (st.ky - st.ppy) ^ 2)
     local d1 = math.sqrt((px - st.ppx) ^ 2 + (py - st.ppy) ^ 2)
     local creeps = d1 > RET and d1 >= d0 - RET
     if creeps then
       st.kvx, st.kvy = (px - st.kx) / (now - t0), (py - st.ky) / (now - t0)
     else
       st.kvx, st.kvy = nil, nil
     end
     if creeps ~= st.ks then
       local vx, vy = 0, 0
       if creeps then
         vx, vy = math.floor(st.kvx * 65536 + 0.5), math.floor(st.kvy * 65536 + 0.5)
       end
       emit(st, CREEP, now, vx, vy, 2, hx, hy, st.pu)
     end
   end
   ```
5. In `check_idle_leg`'s collect branch, inside `if so then`, right after `if not px then hx, hy, px, py =
   hand_fixed(e) end` and before the `left` test, add:
   ```lua
   if st.kp and now > st.kp then
     creep_check(st, now, hx, hy, px, py)
   end
   ```
   (A check on the pick's own tick, `now == st.kp`, waits for the next one.) In `collect_leave`, add
   `st.kp = nil` as its first statement (a set-off ends the wait; the finding `st.kvx` is kept).
6. `docs/PROTOCOL.md`: in the `ie` row, replace the kind 8 text ("8 creep (only for a client whose hello says
   `cv`; ... in the same collect)") with the rule of step 1 and the fields of Interfaces. In the `hello` row,
   `cv` becomes: "`cv` 1 (with `ie`) for the creep events, `ie` kind 8 (optional; a collecting hand that stays
   out after a pick and follows its items along the belt moves at the creep's speed; one that goes back to the
   pickup gets none)".
7. Tests, `tests/world/14_inserter_set_off.py`: replace the creep test (~215-236) with the three below; keep
   "no creep without cv" as it is. Each uses a new hand with `pickup=HOME` (so `st.ppx` is known; its drop is 3
   tiles west, so moves east are never "left"), after the `cv` hello. Use constants
   `C1 = (30.125, 30.2)`, `C2 = (30.1875, 30.2)`, `C3 = (30.25, 30.2)`, `C4 = (30.3125, 30.2)`.
   Picks land on even plan ticks and moves on odd ones, so each check (every 2 ticks from a pick) reads the
   moved hand.
   a. Creep, then c = 1 with the next pick: plan `{10: hold(K, 1, C1), 11: hold(K, 1, C2), 16: hold(K, 2, C3),
      17: hold(K, 2, C4)}`, 30 ticks. Expect kind 8 records for the unit, in order:
      - one with c = 2 at tick start+12, vx = int(0.0625 / 2 * 65536 + 0.5) = 2048, vy = 0;
      - one with c = 1 at tick start+16 (the pick 2's tick), vx = 2048, vy = 0;
      and no more (the check at start+18 finds a creep again, already sent: nothing).
   b. Goes back: a new hand, plan `{10: hold(K, 1, C1), 11: hold(K, 1, HOME), 16: hold(K, 2, C1),
      17: hold(K, 2, HOME)}`, 30 ticks: no kind 8 at all.
   c. A creep, then back: a new hand, plan `{10: hold(K, 1, C1), 11: hold(K, 1, C2), 16: hold(K, 2, C3),
      17: hold(K, 2, HOME)}`, 30 ticks: kind 8 records c = 2 at start+12 (vx 2048), c = 1 at start+16 (vx
      2048), then c = 2 at start+18 with vx = 0, vy = 0 and hand x = fixed(30.0).
   The hands: `hand_inserter(29.5, pickup=HOME)` for (a) (it replaces K8), `hand_inserter(24.5, pickup=HOME)`
   for (b), `hand_inserter(23.5, pickup=HOME)` for (c); the "no creep" test keeps K9 at 28.5. Each new hand is
   followed by `tick(120); take()` as K8 is now, and (a) is preceded by the `cv` hello as K8 is now. (b) and (c) come
   after (a) and before the "no creep without cv" hello (they need `cv`).
   Compare ticks as offsets from `start`, as the other slices do. If the first pick is seen on a different
   tick than planned (check with `sets(msgs, u, 1)`), the test fails with the list printed; don't loosen it.

Out of scope: the set-off logic (`left`, `collect_leave` beyond step 5), the client, any other kind.

Acceptance: `python3 tests/test_bridge.py` passes with the three new checks and every old one. `grep -n
"st.kt" mod/scripts/inserters.lua` prints nothing.

---

## CL4 (Factorio-Unleashed client): a creep moves a resting hand along the belt

Goal: the client asks for `cv` again; a kind 8 makes the pick's rest creep along the belt from where the hand
is at its tick (clamped to the pickup tile), instead of going back to the pickup; a rest with no creep goes back
as in round 19.

Context:
- `client/crates/app/src/inserters.rs`: `Event` (24-36, doc at 27), `Target` (66), `Leg` (75-96), `Arm`
  (~99-112), `Hands::apply` (~127-310: the kind filter at ~134, `held_now`, `in_force`, `carried_side`, the
  `1 | 2 if set_offs` Stay leg), `apply_at` (glides, keep as is), `Hands::hand` (~349; `from` / `target` at
  356-363), `insert_leg` (~428), tests from ~510 (`SPEC`, `event`, `assert_near`, `with_set_offs` at 904,
  `IN_TILE`, `a_pick_rest_goes_back_to_the_pickup` at 1061, `a_kind_8_event_is_ignored` at 1085).
- The round 18 creep this restores in a new form: `git show 35acb56 -- client/crates/app/src/inserters.rs
  client/crates/protocol/src/lib.rs` (the removed `rest_point`, the kind 8 block and the creep tests).
- `client/crates/protocol/src/lib.rs`: `hello_fields` (~493-502) and its test (~517, `assert!(m.get("cv")
  .is_none())`).

Files: `client/crates/app/src/inserters.rs`, `client/crates/protocol/src/lib.rs`.

Interfaces: no public signature change. `Leg` gains:
```rust
    /// A pick's rest that creeps along the belt: the hand's velocity (tiles per tick) from `from` at
    /// `start` (the bridge's kind 8). [0, 0]: no creep, the rest goes back to the pickup.
    creep: [f64; 2],
```
New private function:
```rust
/// Where a creeping rest has the hand `elapsed` ticks after its start: from `leg.from` at `leg.creep`,
/// each axis held inside the pickup tile, widened to take in `from` (a hand already past an edge isn't
/// pulled back).
fn rest_point(leg: &Leg, spec: &ArmSpec, elapsed: f64) -> [f64; 2]
```

Steps:
1. `protocol/src/lib.rs`: in `hello_fields`, add `m["cv"] = json!(1);` after `m["so"] = json!(1);`, and in its
   test replace `assert!(m.get("cv").is_none());` with `assert_eq!(m["cv"], 1);`.
2. `Leg`: add the `creep` field above; set `creep: [0.0, 0.0]` in every `Leg { .. }` literal (tests too).
3. `Event` doc: "8 creep (a collecting hand that stays out after a pick creeps along its belt: `a`, `b` the
   velocity in 1/65536 tile per tick, `c` 1 with its pick, 2 a correction from `hand` at `tick`)".
4. `apply`: change the filter to `!matches!(e.kind, 1..=4 | 7 | 8) || (e.kind == 7 && !matches!(e.c, 1 | 2))
   || (e.kind == 8 && !matches!(e.c, 1 | 2))` and update its comment ("Placed (6), a kind 8 with no c and
   unknown kinds don't move a hand."). After the `seen` dedupe and after `in_force`/`carried_side` are
   computed, before `let leg = match e.kind`, add:
   ```rust
   if e.kind == 8 {
       let creep = [e.a as f64 / 65536.0, e.b as f64 / 65536.0];
       if e.c == 1 {
           // With its pick (same tick): the pick's rest creeps.
           if let Some(leg) = arm.legs.iter_mut().find(|l| l.start == e.tick && l.kind == 1 && l.to == Target::Stay) {
               leg.creep = creep;
               return true;
           }
           return false;
       }
       // A correction: a pick's rest from where the hand is at the tick, creeping or (0, 0) going back.
       // Only while the hand rests after a pick; a swing or other rest in force ignores it.
       let Some(rest) = in_force.filter(|l| l.kind == 1 && l.to == Target::Stay) else { return false };
       let leg = Leg { start: e.tick, from: e.hand, creep, busy_until: e.tick, ..rest };
       insert_leg(&mut arm.legs, leg);
       return true;
   }
   ```
   (`..rest` keeps `to: Stay`, `kind: 1`, `side`, `turn`, `held`.)
5. `hand()`: replace the `from` / `target` lines with:
   ```rust
   let creeps = leg.to == Target::Stay && leg.kind == 1 && leg.creep != [0.0, 0.0];
   let from = if creeps { rest_point(leg, spec, elapsed) } else { leg.from };
   let target = match leg.to {
       Target::Pickup => spec.pickup,
       Target::Drop => spec.drop,
       // A creeping rest is where the creep has taken it.
       Target::Stay if creeps => from,
       // A hand resting after a pick goes back to the pickup, as the game's does (in 2-3 ticks), and
       // waits there for the next pick or the set-off.
       Target::Stay if leg.kind == 1 => spec.pickup,
       Target::Stay => from,
   };
   ```
   Leave the rest of `hand()` (turn, reach, lift, blend) unchanged.
6. Add `rest_point` (after `hand`'s impl block, next to `polar`):
   ```rust
   fn rest_point(leg: &Leg, spec: &ArmSpec, elapsed: f64) -> [f64; 2] {
       let axis = |i: usize| {
           let p = leg.from[i] + leg.creep[i] * elapsed;
           let lo = spec.pickup[i].floor();
           p.clamp(lo.min(leg.from[i]), (lo + 1.0).max(leg.from[i]))
       };
       [axis(0), axis(1)]
   }
   ```
7. Tests (in `mod tests`). Replace `a_kind_8_event_is_ignored` and add the others; keep every other test.
   SPEC's pickup is [0.0, -1.0], so its pickup tile is x in [0, 1], y in [-1, 0].
   a. `a_creep_with_its_pick_moves_the_rest_along_the_belt`: `with_set_offs()`; apply pick
      `event(1, 100, 2, 7, 0, [0.3, -1.0], 0)`, then `event(8, 100, 2048, 0, 1, [0.3, -1.0], 0)` (returns true).
      At 100.0 the hand is [0.3, -1.0]; at 108.0 it is [0.3 + 8.0 * 2048.0 / 65536.0, -1.0] = [0.55, -1.0].
   b. `a_creep_stops_at_the_pickup_tile_edge`: as (a) with velocity 8192 (0.125 a tick): at 110.0 the hand is
      [1.0, -1.0] (clamped at x = 1), and at 200.0 still [1.0, -1.0].
   c. `a_creep_never_pulls_a_hand_back_into_the_tile`: `with_set_offs()`; pick `event(1, 100, 2, 7, 0, [1.2,
      -1.0], 0)`, then `event(8, 100, 2048, 0, 1, [1.2, -1.0], 0)`: at 104.0 the
      hand is [1.2, -1.0] (already past the edge, the bound widens to 1.2).
   d. `a_creep_without_its_pick_is_ignored`: `with_set_offs()`, no pick; `apply(5, &event(8, 100, 2048, 0, 1,
      [0.3, -1.0], 0), ..)` returns false.
   e. `a_correction_starts_a_creep_from_where_the_hand_is`: pick at 100 at [0.3, -1.0] (no kind 8); apply
      `event(8, 102, 2048, 0, 2, [0.31, -1.0], 0)` (true). At 102.0 the hand is [0.31, -1.0]; at 110.0 it is
      [0.31 + 0.25, -1.0] = [0.56, -1.0]; `held` at 110.0 is Some((7, 2)).
   f. `a_correction_with_no_velocity_goes_back_to_the_pickup`: pick at 100 at [0.3, -1.0] with a c = 1 kind 8
      (2048); apply `event(8, 102, 0, 0, 2, [0.35, -1.0], 0)` (true): at 102.0 the hand is [0.35, -1.0], at
      150.0 it is [0.0, -1.0] (the pickup).
   g. `a_correction_during_a_swing_is_ignored`: pick at 100 at [0.3, -1.0], set-off
      `event(7, 104, 2, 7, 1, [0.3, -1.0], 0)`; `apply(5, &event(8, 106, 2048, 0, 2, [0.5, -0.5], 0), ..)`
      returns false and the hand at 106.0 is the same as before the call.
   h. `a_kind_8_with_no_c_is_ignored`: pick at 100; `event(8, 100, 2048, 0, 4, [0.3, -1.0], 0)` returns false.
   `a_pick_rest_goes_back_to_the_pickup` must pass unchanged.

Out of scope: `apply_at` and the glide, swings, set-offs, the renderer, hand_trace.py.

Acceptance: `cd client && CARGO_TARGET_DIR=target-<worktree> cargo test -p unleashed inserters` and `cargo test -p
unleashed-protocol` pass;
`cargo clippy --workspace` adds no warnings in the changed files.

---

## Gate (tester, after both merge)

1. `tools/capture/hand_trace.py --case play-bulk-inserter-2 --seconds 30 --client client/target/release/unleashed
   --nested` (it takes the capture lock itself): unit 277 (or the plain inserter at (-53.5,-70.5)) must improve
   on 20261215-120137: swing_jumps 90 -> lower, err mean 0.286 -> lower; no one-frame step above 0.15 tile in the
   fill phase.
2. Same for `--case play-bulk-inserter-1`: unit 264 must not regress against 20261215-120225 (err mean 0.324,
   p95 1.175, swing_jumps 103) by more than 10%, and the bridge must send it no kind 8 in steady state (client
   log or ie dump).
3. Stress gate: `capture.py --game-only --scene inserter_stress --census 30` with the saved `inserter-stress`
   game, before (bridge main at 1345ba5) and after: bridge inserters ms/tick and UPS within 10%.
