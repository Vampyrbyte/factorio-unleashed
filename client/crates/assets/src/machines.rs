//! Machines: what an entity's working state (`st`) changes in its pictures. Pictures shown instead
//! of the main one in some states (a lab's `on_animation`, an accumulator charging), working
//! visualisations drawn while it works (fire, glow, status lights), and how fast it animates.
//!
//! Everything comes from the prototype's fields, never its name. An entity's main picture animates
//! only while it works; that's the client's business (`Layer::rect_at`), not this module's.

use serde_json::Value;

use crate::graphics::Layer;
use crate::lighting::LightDef;

/// Something drawn over a machine while it works (or always, for `always` ones), by direction.
#[derive(Clone, Debug, Default)]
pub struct Visualisation {
    /// Its layers by direction (0 north .. 3 west), with its `<dir>_position` added to each shift.
    pub layers: [Vec<Layer>; 4],
    /// Its light by direction, if it has one, placed like its layers.
    pub lights: [Option<LightDef>; 4],
    /// Drawn whether the machine works or not (`always_draw`).
    pub always: bool,
    /// Tinted by the machine's status colour (`apply_tint: "status"`).
    pub status: bool,
    /// Fades in and out as the machine starts and stops (`fadeout` or `synced_fadeout`).
    pub fadeout: bool,
    /// Animates at its own speed, not the machine's (`constant_speed`).
    pub constant_speed: bool,
}

/// What a machine's state changes in its pictures.
#[derive(Clone, Debug)]
pub struct WorkingGraphics {
    /// Pictures drawn instead of the main one while the state has this value, by direction: a
    /// lab's `on_animation` (1); an accumulator's `charge_animation` (1) and `discharge_animation` (2).
    pub replace: Vec<(i64, [Vec<Layer>; 4])>,
    /// Drawn over the main picture while working (or always, see [`Visualisation::always`]).
    pub visualisations: Vec<Visualisation>,
    /// The status light's tint while working, and while not (`graphics_set.status_colors`).
    pub status_working: [f32; 4],
    pub status_idle: [f32; 4],
    /// The prototype's `crafting_speed` (1 without one): how fast it animates until the bridge sends
    /// the machine's own speed.
    pub base_speed: f32,
    /// `animation_random_start_frame`: a start begins at a random frame, not the first.
    pub random_start: bool,
}

impl WorkingGraphics {
    /// From an entity prototype: Some exactly when it has an `energy_source` (only machines
    /// animate by their state; a rail signal's state is its colour), even with nothing else here
    /// (a steam engine's main picture still animates while it works).
    pub fn from_prototype(_proto: &Value, _default_light: Option<&Layer>) -> Option<Self> {
        None // M2
    }
}
