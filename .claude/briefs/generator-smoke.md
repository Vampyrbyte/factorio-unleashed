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
