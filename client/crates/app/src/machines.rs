//! Machines' animation clocks: how far each working machine's animation has run, and how far its
//! working visualisations have faded in or out. A machine animates only while it works, from its
//! first frame when it starts (or a random one, for prototypes that ask), and is back at its first
//! frame once it stops.

#![allow(dead_code)] // Until the machines briefs (M3-M5) use it.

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
        let _ = (&mut self.clocks, unit, speed, random_start, now);
        MachineLook { state, progress: 0.0, ticks: 0.0, fade: if state != 0 { 1.0 } else { 0.0 } } // M3
    }

    /// Forgets the clocks not looked at since `before` (animation ticks).
    pub fn forget_older(&mut self, before: f64) {
        let _ = before; // M3
    }
}
