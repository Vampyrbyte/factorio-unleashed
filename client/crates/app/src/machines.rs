//! Machines' animation clocks: how far each working machine's animation has run, and how far its
//! working visualisations have faded in or out. A machine animates only while it works, from its
//! first frame when it starts (or a random one, for prototypes that ask), and is back at its first
//! frame once it stops.

use std::collections::HashMap;

/// Ticks a fading visualisation takes to fade in or out (about half a second).
pub const FADE_TICKS: f64 = 30.0;

/// How a machine looks this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MachineLook {
    /// Its state (`st`): 1 working, 0 not, other values for some types.
    pub state: i64,
    /// Ticks of animation at speed 1 since it started, times its speed: for `Layer::rect_at`.
    pub progress: f64,
    /// Ticks since it started, not scaled by its speed (for `constant_speed` visualisations).
    pub ticks: f64,
    /// How far fading visualisations show: 0 to 1, rising over [`FADE_TICKS`] after a start and
    /// falling after a stop.
    pub fade: f32,
}

impl MachineLook {
    /// Whether it counts as working: any state but 0.
    pub fn working(&self) -> bool {
        self.state != 0
    }
}

/// A stable start for a machine first seen already working (its real phase can't be known), in
/// ticks: under 3600, different per unit.
pub(crate) fn start_offset(unit: u64) -> f64 {
    ((unit.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) % 3600) as f64
}

/// One machine's clock.
#[derive(Clone, Copy, Debug)]
struct Clock {
    state: i64,
    /// When its state last changed between working and not (animation ticks).
    changed: f64,
    progress: f64,
    ticks: f64,
    /// When it was last looked at.
    last: f64,
}

/// Every machine's clock, by unit number.
#[derive(Default)]
pub struct MachineClocks {
    clocks: HashMap<u64, Clock>,
}

impl MachineClocks {
    /// Advances `unit`'s clock to `now` (animation ticks) and says how it looks. `state`: its
    /// state; `speed`: how fast it animates (its crafting speed); `random_start`: whether a start
    /// begins at a random frame.
    pub fn look(&mut self, unit: u64, state: i64, speed: f64, random_start: bool, now: f64) -> MachineLook {
        let works = state != 0;
        let clock = self.clocks.entry(unit).or_insert_with(|| {
            // A machine first seen already working has no known phase, so it starts part way
            // through. The fade is already complete, so `changed` is a fade's length in the past.
            let p = if works { start_offset(unit) } else { 0.0 };
            Clock { state, changed: now - FADE_TICKS, progress: p, ticks: p, last: now }
        });
        let dt = (now - clock.last).max(0.0);
        if works != (clock.state != 0) {
            clock.changed = now;
            let start = if works && random_start { start_offset(unit) } else { 0.0 };
            clock.progress = start;
            clock.ticks = start;
        } else if works {
            clock.progress += dt * speed;
            clock.ticks += dt;
        }
        clock.state = state;
        // Never backwards, so a clock eased back a little doesn't count the same ticks twice.
        clock.last = clock.last.max(now);

        let t = ((now - clock.changed) / FADE_TICKS).clamp(0.0, 1.0);
        let fade = if works { t } else { 1.0 - t };
        MachineLook { state, progress: clock.progress, ticks: clock.ticks, fade: fade as f32 }
    }

    /// Forgets the clocks not looked at since `before` (animation ticks).
    pub fn forget_older(&mut self, before: f64) {
        self.clocks.retain(|_, clock| clock.last >= before);
    }
}

/// Animation clocks that run only while something moves and hold their frame while it stands (a
/// splitter's structure), by unit.
#[derive(Default)]
pub struct RunClocks {
    /// Unit -> (progress, the animation tick it was last looked at).
    clocks: HashMap<u64, (f64, f64)>,
}

impl RunClocks {
    /// Advances `unit`'s clock to `now` (animation ticks) by `speed` a tick while it `runs`, and
    /// returns its progress (for `Layer::rect_at`).
    pub fn advance(&mut self, unit: u64, runs: bool, speed: f64, now: f64) -> f64 {
        let clock = self.clocks.entry(unit).or_insert((0.0, now));
        let dt = (now - clock.1).max(0.0);
        if runs {
            clock.0 += dt * speed;
        }
        clock.1 = clock.1.max(now);
        clock.0
    }

    /// Forgets the clocks not looked at since `before` (animation ticks).
    pub fn forget_older(&mut self, before: f64) {
        self.clocks.retain(|_, clock| clock.1 >= before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_clock_holds_its_frame_while_stopped() {
        let mut clocks = RunClocks::default();
        assert!(close(clocks.advance(3, true, 0.5, 100.0), 0.0));
        assert!(close(clocks.advance(3, true, 0.5, 110.0), 5.0));
        assert!(close(clocks.advance(3, false, 0.5, 150.0), 5.0));
        assert!(close(clocks.advance(3, true, 0.5, 154.0), 7.0));
    }

    const EPS: f64 = 1e-9;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < EPS
    }

    #[test]
    fn start_offset_is_small_and_varies() {
        assert!(start_offset(7) < 3600.0);
        assert_ne!(start_offset(1), start_offset(2));
        assert!(close(start_offset(7), start_offset(7)));
    }

    #[test]
    fn new_working_unit_starts_part_way_and_fully_faded() {
        let mut c = MachineClocks::default();
        let look = c.look(7, 1, 1.0, false, 100.0);
        assert!(close(look.progress, start_offset(7)));
        assert!(look.progress < 3600.0);
        assert!(close(look.fade as f64, 1.0));
    }

    #[test]
    fn new_idle_unit_is_at_rest() {
        let mut c = MachineClocks::default();
        let look = c.look(1, 0, 1.0, false, 100.0);
        assert!(close(look.progress, 0.0));
        assert!(close(look.fade as f64, 0.0));
    }

    #[test]
    fn start_fades_in_and_animates() {
        let mut c = MachineClocks::default();
        c.look(1, 0, 1.0, false, 0.0);
        let at10 = c.look(1, 1, 1.0, false, 10.0);
        assert!(close(at10.progress, 0.0));
        assert!(close(at10.fade as f64, 0.0));
        let at25 = c.look(1, 1, 1.0, false, 25.0);
        assert!(close(at25.progress, 15.0));
        assert!(close(at25.ticks, 15.0));
        assert!(close(at25.fade as f64, 0.5));
        let at40 = c.look(1, 1, 1.0, false, 40.0);
        assert!(close(at40.fade as f64, 1.0));
        assert!(close(at40.progress, 30.0));
    }

    #[test]
    fn speed_scales_progress_but_not_ticks() {
        let mut c = MachineClocks::default();
        c.look(1, 0, 1.0, false, 0.0);
        c.look(1, 1, 1.0, false, 10.0);
        let look = c.look(1, 1, 2.0, false, 20.0);
        assert!(close(look.progress, 20.0));
        assert!(close(look.ticks, 10.0));
    }

    #[test]
    fn stop_goes_back_to_first_frame_and_fades_out() {
        let mut c = MachineClocks::default();
        c.look(1, 0, 1.0, false, 0.0);
        c.look(1, 1, 1.0, false, 10.0);
        c.look(1, 1, 1.0, false, 40.0);
        let at50 = c.look(1, 0, 1.0, false, 50.0);
        assert!(close(at50.progress, 0.0));
        assert!(close(at50.fade as f64, 1.0));
        let at65 = c.look(1, 0, 1.0, false, 65.0);
        assert!(close(at65.fade as f64, 0.5));
        let at80 = c.look(1, 0, 1.0, false, 80.0);
        assert!(close(at80.fade as f64, 0.0));
    }

    #[test]
    fn random_start_uses_a_stable_offset() {
        let mut c = MachineClocks::default();
        c.look(1, 0, 1.0, true, 0.0);
        let look = c.look(1, 1, 1.0, true, 10.0);
        assert!(close(look.progress, start_offset(1)));
    }

    #[test]
    fn time_going_backwards_leaves_progress_unchanged() {
        let mut c = MachineClocks::default();
        c.look(1, 0, 1.0, false, 0.0);
        c.look(1, 1, 1.0, false, 10.0);
        let at40 = c.look(1, 1, 1.0, false, 40.0);
        let at39 = c.look(1, 1, 1.0, false, 39.0);
        assert!(close(at39.progress, at40.progress));
    }

    #[test]
    fn forget_older_drops_stale_clocks() {
        let mut c = MachineClocks::default();
        c.look(1, 1, 1.0, false, 0.0);
        c.look(2, 1, 1.0, false, 100.0);
        c.forget_older(50.0);
        let look = c.look(1, 1, 1.0, false, 100.0);
        assert!(close(look.progress, start_offset(1)));
        assert!(close(look.fade as f64, 1.0));
    }
}
