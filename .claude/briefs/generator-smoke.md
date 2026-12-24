# Generator smoke brief

Measured 2026-12-24 (vanilla 2.1.25, software renderer, game screenshots one tick apart):

- The steam engine's own `smoke` source has `frequency` 0.3125. The client reads every source's frequency as
  puffs per 106 ticks (measured on furnaces and a boiler), so the engine puffs once in 340 ticks and shows no
  plume. In the game an unbroken column stands over it about 30 ticks after a cold start.
- The game's prototype docs say a source's `frequency` is "per entity animation cycle (or per tick for some
  entities)". The engine's animation repeats exactly every 32 ticks (one frame a tick), and 0.3125 is 10 / 32: ten
  puffs a cycle. So **a generator's own `smoke` list counts puffs per tick**; energy sources' lists stay as measured.
- Its smoke lasts 600 ticks, but the client starts every plume from nothing when a machine comes into view, so a
  machine that has long been running shows a short plume at first.
- The bridge sends a state (`st`) for each machine when it first sees it, 0 included. So a machine whose first
  known state is working was already running, and one seen at 0 first has just started.

---

## SP1 (client): generators puff per tick; a running machine's plume is there at once

Goal: steam engines and turbines show their plume, and a machine already working when it comes into view has a
full plume from the first frame.

Context: `client/crates/assets/src/smoke.rs` and `client/crates/app/src/smoke.rs` (whole files),
`client/crates/app/src/game.rs` (`smoke_sources` in `scene` and its two comments, the "A working machine's smoke
sources puff" block, `emitters_for` and its two tests with the helper `source`).

Files: those three.

Interfaces:
- `assets/src/smoke.rs`:
  - `const CYCLE_TICKS: f64 = 106.0;` with the measurements now documented at `SMOKE_CYCLE_TICKS` in the app.
  - `SmokeSource.frequency` is replaced by `pub rate: f32`: puffs per tick while the entity works.
  - `pub fn from_value(v: &Value, per_tick: f64) -> Option<Self>`: `rate = (frequency * per_tick) as f32`.
- `app/src/smoke.rs`:
  - `SMOKE_CYCLE_TICKS` goes. `MAX_PUFFS` becomes 16384 (one steam engine keeps up to about 190 puffs in the air).
  - `Emitter.frequency` is replaced by `pub rate: f64` (puffs per tick), and `Emitter` gets `pub on: bool`: whether it
    puffs now. An emitter that is off is known but idle, so its first puffs come only when it starts.
  - `Puff` gets `source: u64`: its emitter's id.
  - `fn prefill(&mut self, tick: u64, e: &Emitter, looks: &HashMap<String, SmokeLook>)` (private method of `Smoke`).
- `game.rs`: `fn emitters_for(unit: u64, pos: [f64; 2], dir4: usize, sources: &[SmokeSource], on: bool, out: &mut Vec<Emitter>)`.

Steps:
1. `entity_smoke`: the entries of `energy_source.smoke` are read with `per_tick` `1.0 / CYCLE_TICKS`, those of the
   prototype's own `smoke` list with `1.0`. Same order as now, invalid entries still skipped. Say why in its doc
   comment (generators: per tick; from the game's docs and the measurement above).
2. `Smoke::step`: `due += e.rate`. An emitter with `on` false: make sure it has an `owed` entry (the same
   `random(e.id, 0, 1)` start) and go to the next one: no puffs, `due` unchanged. The check that its look exists stays first.
   New puffs get `source: e.id`.
3. `Smoke::prefill(tick, e, looks)`: the puffs `e` would have in the air had it been working all along.
   - Return at once if `e.smoke` has no look.
   - Remove the puffs whose `source` is `e.id` (left from an earlier time in view).
   - Make a fresh `Smoke` with this one's `wind` and everything else default, and call its `step(n, std::slice::from_ref(e),
     looks)` for `n` from `tick.saturating_sub(look.duration as u64) + 1` to `tick` inclusive.
   - Copy its `owed` value for `e.id` into `self.owed`, if there is one, and move its puffs into `self.puffs`, no more than
     `MAX_PUFFS` in all.
4. `Smoke::advance_to`:
   - With no tick yet, or after the `clear()` for a tick far behind: call `prefill(tick, ..)` for every emitter that is `on`,
     insert an `owed` entry for the ones that are off (as in step 2), set the tick, return.
   - A tick not past the last one still does nothing.
   - Otherwise, once `from` is known and before the loop: `prefill(from, ..)` for every emitter that is `on` and has no
     `owed` entry (it came into view already working).
   - Extend its doc comment to say so.
5. `game.rs`: every entity with smoke sources, `e.unit != 0` and a known state (`w.states.get`) gives emitters, with
   `on` = state != 0. No known state: none, as now. Update the comments there and above `smoke_sources` (which today
   describes `SMOKE_CYCLE_TICKS`, twice over: make it one comment).

Out of scope: `GROW_FRACTION`, `SMOKE_OPACITY`, `DRIFT_SPREAD`, the drawing of puffs, a generator's load (the
bridge doesn't send it: engines puff at the full rate), burner generators' `burner.smoke`.

Acceptance:
- `assets` tests: the existing ones pass `1.0` where they call `from_value`; `entity_smoke_reads_energy_source_then_generator`
  also checks the rates: `a` (frequency 1) is `1.0 / 106.0` within 1e-6, `b` (frequency 2) is 2.0.
- `app/src/smoke.rs` tests: the helper `emitter(id, rate)` takes puffs per tick and has `on: true`; calls that passed
  `SMOKE_CYCLE_TICKS` pass 1.0, others their old value / 106.0 (a multiple of `SMOKE_CYCLE_TICKS`: the multiple). Don't loosen
  any number. A first `advance_to(0, ..)` prefills nothing, so most tests hold as they are. The exceptions:
  - `a_big_step_back_starts_afresh`: the call at 500 passes the emitter with `on: false`; keep `len() == 0`, delete the
    `owed.is_empty()` assert; then 501 with it on gives `len() == 1` as now.
  - `clear_forgets_everything_and_the_tick`: the `advance_to(5, ..)` after the clear passes the emitter with `on: false`.
  - `a_capped_emitter_does_not_burst_when_there_is_room`: the big emitter is `emitter(2, 1.0e6)`, so it still fills the
    larger cap; the small one `600.0 / 106.0`.
  - The two `Emitter { .. }` literals in `rate_tests` take `rate: 5.0 / 106.0` (the stone furnace) and `rate: 1.0` (the growth test),
    with `on: true`; the `Puff { .. }` literal in `rising()` takes `source: 1`.
- New tests in `app/src/smoke.rs` (rate 1.0, the helper's smoke with `duration` 100):
  - an emitter `on` at the first `advance_to(1000, ..)` has between 70 and 100 puffs at once (they live 70 to 100 ticks);
  - one seen off at tick 1000 and on at 1001 has at most 2 puffs at 1001;
  - an emitter that joins later is prefilled too: `advance_to(1000, [e1])`, then `advance_to(1001, [e1, e2])`: the puffs whose
    `source` is `e2.id` number 70 to 100;
  - one that leaves the list and comes back on 10 ticks later still has at most 100 puffs;
  - the same calls twice give the same puffs (compare `drawn`).
- `emitters_for` tests: updated for `on` and `rate`; one checks that `on: false` is passed on.
- fmt, clippy with no warnings, `cargo test --workspace`.

---

## SP2 (client): puffs worked out from their birth, not stepped (fixes to SP1's review)

Found in SP1's review, all from its design: 200 engines coming into view cost 71 ms in one frame (each prefill steps
600 ticks), the cap left every engine past about the 103rd without smoke, and a plume depended on the tick its
emitter came into view.

Goal: a puff's whole flight follows from its birth, and the puffs born on a tick follow from the emitter's id and
the tick alone. A plume is then the same whenever it comes into view, and filling one costs little.

Context and files: `client/crates/app/src/smoke.rs` (whole file); `client/crates/app/src/game.rs` lines 130-136, comments only.
Unchanged: the public signatures of `advance_to`, `puffs`, `set_wind`, `clear`, `len`; `Emitter`; `DrawnPuff`; `random`; `assets`.

Interfaces (`smoke.rs`):
- `struct Puff { smoke: Arc<str>, source: u64, born: u64, share: f64, at: [f64; 2], height: f64, vz: f64, vel: [f64; 2],
  slowdown: f64, duration: u32, frame0: f64 }`: `at`, `height` and `vz` are those at its birth. No `prev`, `prev_height`, `age`.
  - `fn age(&self, tick: u64) -> u64`: `tick.saturating_sub(self.born)`.
  - `fn place(&self, a: f64) -> ([f64; 2], f64)`: its ground position and height `a` ticks after its birth: `at + vel * a`,
    `height + vz * risen(slowdown, a)`.
- `fn risen(slowdown: f64, a: f64) -> f64`: the sum of `slowdown^i` for i in 0..a: with `s = slowdown.max(0.0)`, `a` when
  `(1.0 - s).abs() < 1e-9`, else `(1.0 - s.powf(a)) / (1.0 - s)`.
- `fn births(e: &Emitter, n: u64) -> u64`: how many puffs `e` puffs out on tick `n`: 0 for `n` 0, else with
  `whole = |t: u64| (random(e.id, 0, 1) + e.rate * t as f64).floor()`, `(whole(n) - whole(n - 1)).clamp(0.0, MAX_PUFFS as f64) as u64`.
- `fn spawn(&mut self, n: u64, e: &Emitter, look: &SmokeLook, keep: f64, now: u64)` (method of `Smoke`): e's puffs of tick `n`
  still in the air at `now`.
- `fn share_kept(emitters: &[Emitter], looks: &HashMap<String, SmokeLook>) -> f64`.
- `Smoke` fields: `wind`, `puffs`, `tick` and `ids` as now; `owed` becomes `seen: HashSet<u64>` (the emitters given last time that have a
  look). `Smoke::step`, `begin`, `wait` go.

Steps:
1. `spawn`: for `k` in `0..births(e, n)`: the random numbers and formulas of today's `step`, with `base = k * 16` (they used
   `k * 8`, all eight taken), and `share = r(8)`. Skip the puff when `share >= keep` or `now - n >= duration` (work out those two first).
   Stop when `self.puffs.len() >= MAX_PUFFS`.
2. `share_kept`: `total` = the sum over emitters that are `on` and have a look of
   `rate.min(MAX_PUFFS as f64) * look.duration as f64 * (1.0 - LIFE_SPREAD / 2.0)`: about how many puffs they keep in the air.
   Returns `(0.95 * MAX_PUFFS as f64 / total).min(1.0)`, and 1.0 when `total` is 0. So past the cap every plume thins alike.
3. `advance_to(tick, ..)`:
   - Further than `MAX_CATCH_UP` from the last tick, back or forward: `clear()` first.
   - A tick not past the last one (after that) does nothing.
   - `keep = share_kept(..)`. Remove the puffs with `share >= keep` and those with `age(tick) >= duration`.
   - If `keep < 1.0`, also remove the puffs whose source isn't among the emitters given (out of view, or gone): the ones in view
     need the room.
   - For each emitter that is `on` and has a look: if its id is in `seen` (then the last tick is known), `spawn` for `n` from the last
     tick + 1 to `tick`. If not, it came into view already working: remove the puffs whose `source` is its id, then `spawn` for `n` from
     `tick.saturating_sub(look.duration as u64) + 1` to `tick`. Do that removal with one `retain` for all the new ones, not one each.
   - `seen` becomes the ids of the emitters that have a look, on or off. Set the tick.
4. `puffs(frac, ..)`: nothing without a tick. `a = (age as f64 - 1.0 + frac).clamp(0.0, duration)` as now; the position from `place(a)`
   (y less the height). The rest is unchanged.
5. Comments: rewrite the docs of the module, `MAX_PUFFS` (thinned alike beyond it), `MAX_CATCH_UP` (a jump further than this starts
   afresh), `Smoke` and `advance_to` to say what now happens, short. In `advance_to`'s doc also: "`on` is the last state the bridge
   sent, so a machine that stopped while out of the bridge's area can show a plume for a moment." The module's and `game.rs` 132-135's
   "working machines" become machines, idle ones being `on: false`.

Out of scope: clearing the smoke on a change of surface; the smoke constants.

Acceptance (`smoke.rs` tests):
- Tests that read `p.age` use `p.age(tick)`, those that read `p.pos` / `p.height` use `p.place(p.age(tick) as f64)`.
- `the_puff_cap_holds_with_a_huge_frequency`: one first call, `advance_to(1000, ..)`; `len() <= MAX_PUFFS` and `> MAX_PUFFS / 2`.
- `a_capped_emitter_does_not_burst_when_there_is_room` goes: nothing is owed any more, so nothing can burst.
- The two tests that call `step` and their helper: `rising(vz, slowdown, born)` makes a `Puff` with `at: [0.0; 2]`, `height: 0.0`,
  `share: 0.0` and that `born`. The spacing test pushes the old puff (`born` 0), then the young one (`born` 12), both with `vel: [0.0, -0.02]`,
  and sets `smoke.tick = Some(24)`; the rise test has `born` 0 and `smoke.tick = Some(300)`. Their bounds stay.
- `a_removed_emitter_loses_its_owed_puffs` becomes `a_removed_emitter_is_forgotten` on `seen`; `clear_forgets_..` checks `seen`.
- `an_emitter_that_comes_back_has_at_most_a_full_plume` becomes `.._has_a_full_plume`: 70 to 100.
- Every other existing test keeps its assertions and numbers.
- New:
  - `risen(1.0, 5.0)` is 5, `risen(0.5, 3.0)` is 1.75 and `risen(0.0, 3.0)` is 1 (within 1e-9).
  - A plume doesn't depend on when it came into view: one `Smoke` first given the emitter (rate 0.3125, deviations set) at tick 1000, another
    at 1007, both then called on every tick to 1300: at 1300 their `drawn(.., 0.5)`, sorted by position, are equal.
  - A one-tick dropout (the emitter missing from the list at one `advance_to`) leaves the same puffs as no dropout,
    compared after the next `advance_to`, with the emitter back.
  - 400 emitters of rate 1.0 (over the cap: 85 puffs each on average) at a first `advance_to(1000, ..)`: at most `MAX_PUFFS` puffs, and every emitter
    has at least 15. The same after `advance_to` on every tick to 1200.
  - Emitters leaving make room: 400 such emitters at tick 1000, 400 with other ids at 1001: each of the new ones has at least 15.
- Timing, reported and not asserted: in an optimised build, a first `advance_to` with 1000 emitters of rate 0.3125 and `duration` 600.
- fmt, clippy with no warnings, `cargo test --workspace`.

---

## SP3 (client): thin what is drawn, not what is kept (fixes to SP2's review)

Found in SP2's review: panning from 90 engines to 90 others left 76 of them without smoke (the old view's puffs held the cap,
which only looks at the emitters given now); and near the cap, puffs dropped for a moment's crowding didn't come back when it ended.

Goal: many more puffs are kept than drawn, and the crowd is thinned when drawing, so nothing is lost by it.

Files: `client/crates/app/src/smoke.rs`; `client/crates/app/src/graphics.rs`, one comment in `place_particles`.

Steps:
1. `MAX_PUFFS` (16384) becomes the most puffs drawn at once: `puffs` thins every plume alike beyond it. New `const MAX_KEPT: usize = 131_072;`:
   the most kept in the air (about 800 steam engines' plumes); beyond it the plumes are thinned as they are made. `births`, `spawn`
   and `share_kept` use `MAX_KEPT` where they use `MAX_PUFFS` now.
2. `Smoke` gets `keep: f64`, the `share_kept` of the last `advance_to` (0 until then).
3. `puffs`: with `n = self.puffs.len()`, `shown` = `self.keep` when `n <= MAX_PUFFS`, else `self.keep * 0.95 * MAX_PUFFS as f64 / n as f64`. Skip the
   puffs with `share >= shown`; stop after `MAX_PUFFS` appended by this call.
4. `advance_to`: the puffs of emitters not given are removed when `keep < 1.0`, or when their number plus the expected total of the
   given ones is over `0.95 * MAX_KEPT`. The expected total is what `share_kept` sums: move that sum into
   `fn expected(emitters, looks) -> f64`, which `share_kept` then takes as its only argument (`share_kept(total: f64) -> f64`). Count the absent puffs
   once, after the removals by share and age.
5. `advance_to`'s doc: add that an emitter that drops out of the list and comes back counts as having worked all along, so
   one that had just started then gets a full plume (accepted: rare).
6. `place_particles`' comment: "as for smoke" goes; say the colour is limited to 1 there.

Out of scope: everything else.

Acceptance (`smoke.rs` tests):
- `the_puff_cap_holds_with_a_huge_frequency`: `len()` at most `MAX_KEPT` and over half of it; `drawn(&smoke, 1.0).len()` at most `MAX_PUFFS` and
  over half of it.
- The tests with 400 emitters of rate 1.0 take 2000 (two sets of ids: 1..=2000 and 2001..=4000) and `MAX_KEPT`; the floor of 15 a plume stays.
- `a_gap_simulates_only_the_last_catch_up_ticks` becomes `a_big_jump_starts_afresh_with_a_full_plume`, without the age assertion.
- New:
  - 90 emitters of rate 0.3125 and `duration` 600 at tick 1000, 90 others at 1001: every new one has at least 100 puffs kept. (Its own look in the
    map, or a copy of `looks()` with the duration changed.)
  - 1600 emitters of rate 1.0 at 1000 (over `MAX_KEPT`): the draw is at most `MAX_PUFFS`, and at least 95 % of the emitters have a puff in it: count
    through a helper that applies the same `share` test, or give each emitter its own x and count the distinct x's drawn (no wind, no deviation).
  - Crowding passes: 150 emitters of rate 0.3125, `duration` 600, at 1000 to 1010, with 150 more at 1005 only: `drawn` at 1010 equals that of a run
    without the 150 more, after leaving out the visitors' puffs (tell them apart by x: the visitors' `at` is 1000 tiles east; no wind). Both
    draws are over the cap here, so compare the kept puffs (`source`, `born`) of the first 150 instead of what is drawn.
- fmt, clippy with no warnings, `cargo test --workspace`.

---

## SP4 (client): off-screen smoke doesn't thin the plumes on screen (fixes to SP3's review)

Measured in SP3's review: puffs of engines out of view counted against the draw (90 to 90 engines: 75 of about 159 puffs drawn each);
5 % of all puffs blinked as the count crossed `MAX_PUFFS`; and after a much bigger crowd, plumes at the end of the list went undrawn.

File: `client/crates/app/src/smoke.rs`.

Steps:
1. `advance_to`: absent emitters' puffs go when `keep < 1.0` or when their number plus the expected total is over `0.95 * MAX_PUFFS`
   (not `MAX_KEPT`). An engine coming back is filled in with the same puffs, so nothing is lost; say so in the comment.
2. `Puff` gets `show: f64`, `r(9)` in `spawn`: the draw number, its own, so it is spread evenly whatever `keep` was at its birth.
3. `puffs`: skip a puff when `p.show >= (0.95 * MAX_PUFFS as f64 / n as f64).min(1.0)`, with `n` the kept count. The stop at `MAX_PUFFS` stays.
4. The `Smoke::keep` field goes, and the `smoke.keep = 1.0` lines in the tests; the hand-made puffs take `show: 0.0`.

Acceptance:
- Existing tests keep their numbers.
- New, on what is drawn (count per emitter by its own x; no wind, no deviation; rate 0.3125, `duration` 600):
  - 90 emitters at 1000, 90 others at 1001: at least 140 drawn for each new one;
  - 80 emitters at 1000 to 1010 with 40 more at 1005 only: at 1010 at least 140 drawn for each of the 80;
  - 103 emitters on every tick from 1000 to 1200: from one tick to the next at most 60 puffs older than one tick appear or go by the draw rule
    (compare the sets of (source, born) that pass it, among the puffs kept on both ticks);
  - 2000 emitters at 1000, then the first 400 of them at 1001: at least 10 drawn for each.
- fmt, clippy with no warnings, `cargo test --workspace`.
