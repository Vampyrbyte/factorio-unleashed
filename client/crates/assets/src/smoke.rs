//! Smoke: what a `trivial-smoke` prototype looks like and how it moves, and where an entity's
//! smoke sources puff from. Only the data is read here; the client simulates and draws it.
//!
//! Everything comes from the prototype's fields, never its name.

use std::sync::Arc;

use serde_json::Value;

use crate::graphics::{Layer, Selector, colour, num, resolve, vec2};

/// Ticks per `frequency` puffs of an energy source's smoke. Measured in the game: a stone furnace (5) puffs
/// every 21 ticks, a steel furnace (10) every 10.6, a boiler (15) every 7.1, from game screenshots one tick
/// apart.
const CYCLE_TICKS: f64 = 106.0;

/// A `trivial-smoke` prototype's look and behaviour.
#[derive(Clone, Debug)]
pub struct SmokeLook {
    /// The animation's frames (one layer with `anim` frames, as resolved).
    pub layers: Vec<Layer>,
    /// How long a puff lasts, in ticks.
    pub duration: u32,
    /// Ticks taken to fade in.
    pub fade_in: u32,
    /// Ticks taken to fade away at the end.
    pub fade_away: u32,
    /// Ticks over which the start time of puffs is spread.
    pub spread: u32,
    /// The puff's scale when it starts, as a multiple of its picture.
    pub start_scale: f32,
    /// The puff's scale when it ends.
    pub end_scale: f32,
    /// The puff's tint, RGBA.
    pub colour: [f32; 4],
    /// Whether the animation loops while the puff lasts.
    pub cyclic: bool,
    /// For a smoke that isn't `cyclic`, the ticks its animation takes to play once (frames over
    /// `animation_speed`). If `cyclic` is false then the smoke will expire when the animation has played
    /// once, even if there would still be duration left. None when cyclic.
    pub length: Option<f64>,
    /// Whether wind moves the puff.
    pub affected_by_wind: bool,
}

/// One smoke source of an entity: a puff stream that starts at a position on the entity.
#[derive(Clone, Debug, PartialEq)]
pub struct SmokeSource {
    /// The `trivial-smoke` prototype the puffs use (shared, so emitters can clone it cheaply).
    pub name: Arc<str>,
    /// Puffs per tick while the entity works.
    pub rate: f32,
    /// Where puffs start, by direction (north, east, south, west), tiles from the entity.
    pub positions: [[f32; 2]; 4],
    /// How far from its start a puff may begin, in tiles.
    pub deviation: [f32; 2],
    /// Starting upward speed of a puff.
    pub vertical_speed: f32,
    /// How much the starting upward speed varies.
    pub vertical_speed_deviation: f32,
    /// How much a puff's upward speed shrinks each tick (`vertical_speed_slowdown`, 0.965 when missing).
    pub vertical_slowdown: f32,
    /// How much the starting animation frame varies.
    pub frame_deviation: f32,
    /// Starting height above the ground, in tiles.
    pub height: f32,
}

impl SmokeLook {
    /// The look of a `trivial-smoke` prototype. None without a `duration` or an animation.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let mut layers = Vec::new();
        if !resolve(proto.get("animation")?, Selector::default(), &mut layers) || layers.is_empty() {
            return None;
        }
        // A smoke's animation takes its frames over its `animation_speed`, once. A smoke that isn't cyclic expires
        // when it has played once, even if its duration would last longer.
        let cyclic = proto.get("cyclic").and_then(Value::as_bool).unwrap_or(false);
        let length = match layers.first().and_then(|l| l.anim.as_ref()) {
            Some(anim) if !cyclic && anim.speed > 0.0 => Some(anim.frames.len() as f64 / anim.speed as f64),
            _ => None,
        };
        Some(Self {
            layers,
            duration: num(proto, "duration")? as u32,
            length: if cyclic { None } else { length },
            fade_in: num(proto, "fade_in_duration").unwrap_or(0.0) as u32,
            fade_away: num(proto, "fade_away_duration").unwrap_or(0.0) as u32,
            spread: num(proto, "spread_duration").unwrap_or(0.0) as u32,
            start_scale: num(proto, "start_scale").unwrap_or(1.0) as f32,
            end_scale: num(proto, "end_scale").unwrap_or(1.0) as f32,
            // Without a `color`, the documented default (grey, a little see-through), not white.
            colour: proto.get("color").map_or([0.375; 4], |c| colour(Some(c))),
            cyclic,
            affected_by_wind: proto.get("affected_by_wind").and_then(Value::as_bool).unwrap_or(true),
        })
    }
}

impl SmokeSource {
    /// A smoke source from one entry of an entity's `smoke` list. None without a name or frequency.
    /// `per_tick` turns the entry's `frequency` into puffs per tick (see `entity_smoke`).
    pub fn from_value(v: &Value, per_tick: f64) -> Option<Self> {
        let name: Arc<str> = Arc::from(v.get("name")?.as_str()?);
        let rate = (num(v, "frequency")? * per_tick) as f32;
        let positions = match v.get("north_position") {
            // Each direction has its own key; a missing one is the north position turned clockwise.
            Some(_) => {
                let n = vec2(v.get("north_position"));
                let e = match v.get("east_position") {
                    Some(_) => vec2(v.get("east_position")),
                    None => [-n[1], n[0]],
                };
                let s = match v.get("south_position") {
                    Some(_) => vec2(v.get("south_position")),
                    None => [-n[0], -n[1]],
                };
                let w = match v.get("west_position") {
                    Some(_) => vec2(v.get("west_position")),
                    None => [n[1], -n[0]],
                };
                [n, e, s, w]
            }
            // Otherwise one position, the same in every direction.
            None => [vec2(v.get("position")); 4],
        };
        Some(Self {
            name,
            rate,
            positions,
            deviation: vec2(v.get("deviation")),
            vertical_speed: num(v, "starting_vertical_speed").unwrap_or(0.0) as f32,
            vertical_speed_deviation: num(v, "starting_vertical_speed_deviation").unwrap_or(0.0) as f32,
            vertical_slowdown: num(v, "vertical_speed_slowdown").unwrap_or(0.965) as f32,
            frame_deviation: num(v, "starting_frame_deviation").unwrap_or(0.0) as f32,
            height: num(v, "height").unwrap_or(0.0) as f32,
        })
    }
}

/// An entity prototype's smoke sources: its energy source's `smoke` list, then its own `smoke`
/// list (a generator's). Empty when it has none. Invalid entries are skipped.
///
/// The two lists count puffs differently. An energy source's `frequency` is puffs per `CYCLE_TICKS`
/// (measured on furnaces and boilers). A generator's own `frequency` is puffs per tick: the game's
/// docs say so for some entities, and a steam engine's animation repeats every 32 ticks, so its
/// 0.3125 is ten puffs a cycle, which is what the game shows.
pub fn entity_smoke(proto: &Value) -> Vec<SmokeSource> {
    let energy = proto.get("energy_source").and_then(|e| e.get("smoke")).and_then(Value::as_array);
    let generator = proto.get("smoke").and_then(Value::as_array);
    let from_energy = energy.into_iter().flatten().filter_map(|v| SmokeSource::from_value(v, 1.0 / CYCLE_TICKS));
    let from_generator = generator.into_iter().flatten().filter_map(|v| SmokeSource::from_value(v, 1.0));
    from_energy.chain(from_generator).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn boiler_positions_are_read_per_direction() {
        let src = SmokeSource::from_value(
            &json!({
                "name": "smoke",
                "frequency": 15,
                "north_position": [-1.1875, -1.484375],
                "south_position": [1.203125, -1],
                "east_position": [0.625, -2.1875],
                "west_position": [-0.59375, -0.265625]
            }),
            1.0,
        )
        .unwrap();
        assert_eq!(src.positions, [[-1.1875, -1.484375], [0.625, -2.1875], [1.203125, -1.0], [-0.59375, -0.265625]]);
    }

    #[test]
    fn a_missing_direction_is_the_north_position_turned() {
        let src =
            SmokeSource::from_value(&json!({"name": "smoke", "frequency": 5, "north_position": [1, 2]}), 1.0).unwrap();
        assert_eq!(src.positions, [[1.0, 2.0], [-2.0, 1.0], [-1.0, -2.0], [2.0, -1.0]]);
    }

    #[test]
    fn a_plain_position_is_the_same_in_every_direction() {
        let src =
            SmokeSource::from_value(&json!({"name": "smoke", "frequency": 3, "deviation": [0.1, 0.1]}), 1.0).unwrap();
        assert_eq!(src.positions, [[0.0, 0.0]; 4]);
        assert_eq!(src.deviation, [0.1, 0.1]);
        assert_eq!(src.vertical_speed, 0.0);
        assert_eq!(src.height, 0.0);
    }

    #[test]
    fn a_source_needs_a_name_and_frequency() {
        assert!(SmokeSource::from_value(&json!({"frequency": 1}), 1.0).is_none());
        assert!(SmokeSource::from_value(&json!({"name": "smoke"}), 1.0).is_none());
    }

    #[test]
    fn a_source_slows_its_rise_by_0_965_unless_it_says_otherwise() {
        let plain = SmokeSource::from_value(&json!({"name": "smoke", "frequency": 5}), 1.0).unwrap();
        assert_eq!(plain.vertical_slowdown, 0.965);
        let own =
            SmokeSource::from_value(&json!({"name": "smoke", "frequency": 5, "vertical_speed_slowdown": 0.9}), 1.0)
                .unwrap();
        assert_eq!(own.vertical_slowdown, 0.9);
    }

    #[test]
    fn entity_smoke_reads_energy_source_then_generator() {
        let proto = json!({
            "energy_source": {"smoke": [{"name": "a", "frequency": 1}]},
            "smoke": [{"name": "b", "frequency": 2}, {"frequency": 4}]
        });
        let srcs = entity_smoke(&proto);
        let names: Vec<String> = srcs.iter().map(|s| s.name.to_string()).collect();
        assert_eq!(names, ["a", "b"]);
        assert!((srcs[0].rate as f64 - 1.0 / 106.0).abs() < 1e-6, "energy rate {}", srcs[0].rate);
        assert!((srcs[1].rate as f64 - 2.0).abs() < 1e-6, "generator rate {}", srcs[1].rate);
    }

    #[test]
    fn an_entity_without_smoke_has_none() {
        assert!(entity_smoke(&json!({"energy_source": {"type": "electric"}})).is_empty());
    }

    fn one_file_animation() -> Value {
        json!({"filename": "a.png", "width": 32, "height": 32, "frame_count": 60, "line_length": 5})
    }

    #[test]
    fn a_smoke_without_a_colour_is_the_documented_grey_and_a_one_play_smoke_has_a_length() {
        let animation = json!({"filename": "a.png", "width": 32, "height": 32, "frame_count": 16,
            "animation_speed": 0.5});
        let plain = json!({"type": "trivial-smoke", "name": "s", "duration": 60, "animation": animation});
        let look = SmokeLook::from_prototype(&plain).unwrap();
        assert_eq!(look.colour, [0.375; 4]);
        // 16 frames at half a frame a tick: 32 ticks, though the duration is 60.
        assert_eq!(look.length, Some(32.0));
        let cyclic = json!({"type": "trivial-smoke", "name": "s", "duration": 60, "cyclic": true,
            "animation": animation});
        let looped = SmokeLook::from_prototype(&cyclic).unwrap();
        assert_eq!(looped.length, None);
    }

    #[test]
    fn smoke_look_reads_its_parameters() {
        let look = SmokeLook::from_prototype(&json!({
            "type": "trivial-smoke",
            "name": "smoke",
            "duration": 600,
            "start_scale": 0.2,
            "color": {"r": 0.4, "g": 0.4, "b": 0.4, "a": 0.4},
            "animation": one_file_animation()
        }))
        .unwrap();
        assert_eq!(look.duration, 600);
        assert_eq!(look.start_scale, 0.2);
        assert_eq!(look.colour, [0.4; 4]);
        assert_eq!(look.end_scale, 1.0);
        assert_eq!(look.layers.len(), 1);
        assert!(look.layers[0].anim.is_some());
        assert_eq!(look.fade_in, 0);
        assert!(look.affected_by_wind);
        assert!(!look.cyclic);
    }

    #[test]
    fn smoke_look_needs_a_duration_and_an_animation() {
        let anim = one_file_animation();
        assert!(SmokeLook::from_prototype(&json!({"animation": anim})).is_none());
        assert!(SmokeLook::from_prototype(&json!({"duration": 10})).is_none());
    }
}
