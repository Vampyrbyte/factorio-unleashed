//! Machines: what an entity's working state (`st`) changes in its pictures. Pictures shown instead
//! of the main one in some states (a lab's `on_animation`, an accumulator charging), working
//! visualisations drawn while it works (fire, glow, status lights), and how fast it animates.
//!
//! Everything comes from the prototype's fields, never its name. An entity's main picture animates
//! only while it works; that's the client's business (`Layer::rect_at`), not this module's.

use serde_json::Value;

use crate::graphics::{Layer, Selector, colour, num, resolve, vec2};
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
    /// `graphics_set.animation_progress`: animation ticks per tick at speed 1 (0.5 by default for
    /// crafting machines, 1 for the rest). The machine's speed is multiplied by it.
    pub animation_progress: f32,
    /// `animation_random_start_frame`: a start begins at a random frame, not the first.
    pub random_start: bool,
}

/// Directions in the order of [`Visualisation::layers`].
const DIRS: [&str; 4] = ["north", "east", "south", "west"];

/// A selector for direction `d` (0 north .. 3 west).
fn dir_selector(d: usize) -> Selector {
    Selector { dir16: (d * 4) as u8, ..Default::default() }
}

/// `v` resolved for each direction.
fn by_dir(v: &Value) -> [Vec<Layer>; 4] {
    std::array::from_fn(|d| {
        let mut out = Vec::new();
        resolve(v, dir_selector(d), &mut out);
        out
    })
}

/// Whether a boolean field is set to true.
fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

/// Moves each layer by `pos` tiles.
fn shift_layers(layers: &mut [Layer], pos: [f32; 2]) {
    for l in layers {
        l.shift[0] += pos[0];
        l.shift[1] += pos[1];
    }
}

/// One `working_visualisations` entry, or None when it's left out: one with a recipe tint, one
/// tinted by a resource's colour, or one always drawn that isn't a status light (the main picture
/// already draws those). None too when it draws nothing.
fn visualisation(w: &Value, default_light: Option<&Layer>) -> Option<Visualisation> {
    if w.get("apply_recipe_tint").is_some() {
        return None;
    }
    let tint = w.get("apply_tint").and_then(Value::as_str);
    if tint.is_some_and(|t| t != "status") {
        return None;
    }
    let status = tint == Some("status");
    let always = flag(w, "always_draw");
    if always && !status {
        return None;
    }
    let mut vis = Visualisation {
        always,
        status,
        fadeout: flag(w, "fadeout") || flag(w, "synced_fadeout"),
        constant_speed: flag(w, "constant_speed"),
        ..Default::default()
    };
    for (d, dir) in DIRS.iter().enumerate() {
        let pos = vec2(w.get(format!("{dir}_position").as_str()));
        let anim = w.get(format!("{dir}_animation").as_str()).or_else(|| w.get("animation"));
        if let Some(a) = anim {
            resolve(a, dir_selector(d), &mut vis.layers[d]);
        }
        shift_layers(&mut vis.layers[d], pos);
        vis.lights[d] = w.get("light").and_then(|l| LightDef::from_value(l, default_light)).map(|mut light| {
            light.shift[0] += pos[0];
            light.shift[1] += pos[1];
            light
        });
    }
    let empty = vis.layers.iter().all(Vec::is_empty) && vis.lights.iter().all(Option::is_none);
    (!empty).then_some(vis)
}

/// A boiler's fire and fire glow, from its `pictures` by direction (falling back to north). None
/// when no direction has either.
fn boiler_fire(proto: &Value) -> Option<Visualisation> {
    let pics = proto.get("pictures").filter(|p| p.get("north").is_some())?;
    let layers: [Vec<Layer>; 4] = std::array::from_fn(|d| {
        let dir_pics = pics.get(DIRS[d]).or_else(|| pics.get("north"));
        let mut out = Vec::new();
        for key in ["fire", "fire_glow"] {
            if let Some(p) = dir_pics.and_then(|p| p.get(key)) {
                resolve(p, dir_selector(d), &mut out);
            }
        }
        out
    });
    (!layers.iter().all(Vec::is_empty)).then(|| Visualisation { layers, ..Default::default() })
}

impl WorkingGraphics {
    /// From an entity prototype: Some exactly when it has an `energy_source` (only machines
    /// animate by their state; a rail signal's state is its colour), even with nothing else here
    /// (a steam engine's main picture still animates while it works).
    pub fn from_prototype(proto: &Value, default_light: Option<&Layer>) -> Option<Self> {
        proto.get("energy_source")?;

        let mut replace = Vec::new();
        if let (Some(on), Some(_)) = (proto.get("on_animation"), proto.get("off_animation")) {
            replace.push((1, by_dir(on)));
        }
        let charge = proto.get("chargable_graphics");
        if let Some(a) = charge.and_then(|c| c.get("charge_animation")) {
            replace.push((1, by_dir(a)));
        }
        if let Some(a) = charge.and_then(|c| c.get("discharge_animation")) {
            replace.push((2, by_dir(a)));
        }

        let graphics_set = proto.get("graphics_set");
        let mut visualisations: Vec<Visualisation> = graphics_set
            .and_then(|g| g.get("working_visualisations"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|w| visualisation(w, default_light))
            .collect();
        visualisations.extend(boiler_fire(proto));
        // Beacons' animations that aren't always drawn: they run while the beacon works.
        let list = graphics_set.and_then(|g| g.get("animation_list")).and_then(Value::as_array);
        for a in list.into_iter().flatten().filter(|a| !flag(a, "always_draw")) {
            let Some(anim) = a.get("animation") else { continue };
            let layers = by_dir(anim);
            if !layers.iter().all(Vec::is_empty) {
                visualisations.push(Visualisation { layers, ..Default::default() });
            }
        }

        let colours = graphics_set.and_then(|g| g.get("status_colors"));
        let crafting =
            matches!(proto.get("type").and_then(Value::as_str), Some("assembling-machine" | "furnace" | "rocket-silo"));
        let animation_progress =
            graphics_set.and_then(|g| num(g, "animation_progress")).unwrap_or(if crafting { 0.5 } else { 1.0 }) as f32;
        Some(Self {
            replace,
            visualisations,
            status_working: colour(colours.and_then(|c| c.get("working"))),
            status_idle: colour(colours.and_then(|c| c.get("idle"))),
            base_speed: num(proto, "crafting_speed").unwrap_or(1.0) as f32,
            animation_progress,
            random_start: flag(proto, "animation_random_start_frame"),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::graphics::single_layer;

    fn leaf(w: u32) -> Value {
        json!({"filename": "x.png", "width": w, "height": w})
    }

    /// A machine prototype with an electric energy source and the given extra fields.
    fn machine(extra: Value) -> Value {
        let mut proto = json!({"type": "assembling-machine", "energy_source": {"type": "electric"}});
        proto.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        proto
    }

    fn working(proto: &Value) -> WorkingGraphics {
        WorkingGraphics::from_prototype(proto, None).unwrap()
    }

    fn default_light() -> Layer {
        single_layer(&leaf(300)).unwrap()
    }

    fn widths(layers: &[Layer]) -> Vec<u32> {
        layers.iter().map(|l| l.rect.w).collect()
    }

    #[test]
    fn no_energy_source_is_none() {
        assert!(WorkingGraphics::from_prototype(&json!({"type": "rail-signal"}), None).is_none());
    }

    #[test]
    fn only_energy_source_is_empty_some() {
        let w = working(&machine(json!({})));
        assert!(w.replace.is_empty());
        assert!(w.visualisations.is_empty());
        assert_eq!(w.base_speed, 1.0);
        assert_eq!(w.animation_progress, 0.5);
        assert!(!w.random_start);
        assert_eq!(w.status_working, [1.0; 4]);
        assert_eq!(w.status_idle, [1.0; 4]);
    }

    #[test]
    fn crafting_speed_and_random_start() {
        let w = working(&machine(json!({"crafting_speed": 0.75, "animation_random_start_frame": true})));
        assert_eq!(w.base_speed, 0.75);
        assert!(w.random_start);
    }

    #[test]
    fn animation_progress_from_graphics_set_or_by_type() {
        let set = working(&machine(json!({"graphics_set": {"animation_progress": 0.25}})));
        assert_eq!(set.animation_progress, 0.25);
        let drill = json!({"type": "mining-drill", "energy_source": {"type": "electric"}});
        assert_eq!(working(&drill).animation_progress, 1.0);
    }

    #[test]
    fn working_visualisations_are_filtered() {
        let proto = machine(json!({"graphics_set": {"working_visualisations": [
            {"fadeout": true, "animation": leaf(10), "north_position": [0, -1]},
            {"always_draw": true, "animation": leaf(11)},
            {"always_draw": true, "apply_tint": "status", "animation": leaf(12)},
            {"apply_tint": "resource-color", "animation": leaf(13)},
            {"apply_recipe_tint": "primary", "animation": leaf(14)},
            {"constant_speed": true, "north_animation": leaf(15), "animation": leaf(16)}
        ]}}));
        let w = working(&proto);
        assert_eq!(w.visualisations.len(), 3);

        let first = &w.visualisations[0];
        assert!(first.fadeout);
        assert!(!first.always);
        assert_eq!(first.layers[0][0].shift, [0.0, -1.0]);
        assert_eq!(first.layers[1][0].shift, [0.0, 0.0]);

        let second = &w.visualisations[1];
        assert!(second.always);
        assert!(second.status);
        assert_eq!(second.layers[0][0].rect.w, 12);

        let third = &w.visualisations[2];
        assert!(third.constant_speed);
        assert_eq!(third.layers[0][0].rect.w, 15);
        assert_eq!(third.layers[1][0].rect.w, 16);
    }

    #[test]
    fn light_is_placed_by_its_position() {
        let proto = machine(json!({"graphics_set": {"working_visualisations": [
            {"light": {"intensity": 0.5, "size": 8}, "north_position": [1, 0]}
        ]}}));
        let default = default_light();
        let w = WorkingGraphics::from_prototype(&proto, Some(&default)).unwrap();
        assert_eq!(w.visualisations.len(), 1);
        let vis = &w.visualisations[0];
        let light = vis.lights[0].as_ref().unwrap();
        assert_eq!(light.size, 8.0);
        assert_eq!(light.shift, [1.0, 0.0]);
        let south = vis.lights[2].as_ref().unwrap();
        assert_eq!(south.shift, [0.0, 0.0]);
    }

    #[test]
    fn status_colours_are_read() {
        let proto = machine(json!({"graphics_set": {"status_colors": {
            "working": [0, 1, 0, 1], "idle": [1, 1, 0, 1]
        }}}));
        let w = working(&proto);
        assert_eq!(w.status_working, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(w.status_idle, [1.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn lab_replaces_while_on() {
        let both = machine(json!({"off_animation": leaf(20), "on_animation": leaf(21)}));
        let w = working(&both);
        assert_eq!(w.replace.len(), 1);
        assert_eq!(w.replace[0].0, 1);
        assert_eq!(w.replace[0].1[2][0].rect.w, 21);

        let only_on = machine(json!({"on_animation": leaf(21)}));
        assert!(working(&only_on).replace.is_empty());
    }

    #[test]
    fn accumulator_replaces_while_charging_and_discharging() {
        let proto = machine(json!({"chargable_graphics": {
            "picture": leaf(30), "charge_animation": leaf(31), "discharge_animation": leaf(32)
        }}));
        let w = working(&proto);
        let states: Vec<i64> = w.replace.iter().map(|(s, _)| *s).collect();
        assert_eq!(states, vec![1, 2]);
        assert_eq!(w.replace[0].1[0][0].rect.w, 31);
        assert_eq!(w.replace[1].1[0][0].rect.w, 32);
    }

    #[test]
    fn boiler_fire_falls_back_to_north() {
        let proto = machine(json!({"pictures": {
            "north": {"structure": leaf(40), "fire": leaf(41), "fire_glow": leaf(42)},
            "east": {"structure": leaf(43), "fire": leaf(44)}
        }}));
        let w = working(&proto);
        assert_eq!(w.visualisations.len(), 1);
        let layers = &w.visualisations[0].layers;
        assert_eq!(widths(&layers[0]), vec![41, 42]);
        assert_eq!(widths(&layers[1]), vec![44]);
        assert_eq!(widths(&layers[2]), vec![41, 42]);
    }

    #[test]
    fn beacon_animation_list_without_always_draw() {
        let proto = machine(json!({"graphics_set": {"animation_list": [
            {"always_draw": true, "animation": leaf(50)},
            {"animation": leaf(51)}
        ]}}));
        let w = working(&proto);
        assert_eq!(w.visualisations.len(), 1);
        assert_eq!(w.visualisations[0].layers[0][0].rect.w, 51);
    }
}
