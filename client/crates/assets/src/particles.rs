//! Movement particles: what an `optimized-particle` prototype looks like and how it moves, and the
//! particles an entity makes as it moves (a car's wheels, a character's feet). Only the data is
//! read here; the client simulates and draws them.
//!
//! Everything comes from the prototype's fields, never its name.

use std::sync::Arc;

use serde_json::Value;

use crate::graphics::{Layer, LayerKind, RenderLayer, colour, num, resolve_variation, vec2};

/// An `optimized-particle`'s look and motion.
#[derive(Clone, Debug)]
pub struct ParticleLook {
    /// Each variation's layers (`pictures`), animated layers carrying their frames.
    pub variations: Vec<Vec<Layer>>,
    /// Each variation's shadow layers (`shadows`; empty when none). Marked `LayerKind::Shadow`.
    pub shadows: Vec<Vec<Layer>>,
    /// How long the particle lives, in ticks.
    pub life_time: u32,
    /// `fade_away_duration`, else min(life_time / 5, 60); at least 1.
    pub fade_away: u32,
    /// `movement_modifier` (1): scales the velocity in the air.
    pub movement_modifier: f32,
    /// `movement_modifier_when_on_ground` (0.8): the velocity's factor each tick on the ground.
    pub ground_modifier: f32,
    /// `vertical_acceleration` (-0.004).
    pub vertical_acceleration: f32,
    /// `render_layer` ("object") while in the air.
    pub render_layer: RenderLayer,
    /// `render_layer_when_on_ground` ("lower-object").
    pub ground_layer: RenderLayer,
    /// `draw_shadow_when_on_ground` (true).
    pub shadow_on_ground: bool,
}

/// The pictures (or shadows) of every variation. `value` is a `{sheet: ...}` object, a list of
/// pictures (one per variation), or a plain picture.
fn variations_of(value: &Value, shadow: bool) -> Vec<Vec<Layer>> {
    let mut out = Vec::new();
    let mut add = |picture: &Value, i: u32| {
        let mut layers = Vec::new();
        if resolve_variation(picture, i, &mut layers) {
            if shadow {
                for l in &mut layers {
                    l.kind = LayerKind::Shadow;
                }
            }
            out.push(layers);
        }
    };
    if let Some(items) = value.as_array() {
        for (i, item) in items.iter().enumerate() {
            add(item, if item.get("variation_count").is_some() { 0 } else { i as u32 });
        }
        return out;
    }
    let sheet = value.get("sheet").unwrap_or(value);
    let count = num(sheet, "variation_count").map_or(1, |n| n.max(1.0) as u32);
    for i in 0..count {
        add(sheet, i);
    }
    out
}

fn render_layer(proto: &Value, key: &str, default: RenderLayer) -> RenderLayer {
    proto.get(key).and_then(Value::as_str).and_then(RenderLayer::parse).unwrap_or(default)
}

impl ParticleLook {
    /// The look of an `optimized-particle` prototype. None without a `life_time` or pictures.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let life_time = num(proto, "life_time")? as u32;
        let variations = variations_of(proto.get("pictures")?, false);
        if variations.is_empty() {
            return None;
        }
        let shadows = proto.get("shadows").map(|s| variations_of(s, true)).unwrap_or_default();
        let fade_away = num(proto, "fade_away_duration").map_or((life_time / 5).min(60), |f| f as u32).max(1);
        Some(Self {
            variations,
            shadows,
            life_time,
            fade_away,
            movement_modifier: num(proto, "movement_modifier").unwrap_or(1.0) as f32,
            ground_modifier: num(proto, "movement_modifier_when_on_ground").unwrap_or(0.8) as f32,
            vertical_acceleration: num(proto, "vertical_acceleration").unwrap_or(-0.004) as f32,
            render_layer: render_layer(proto, "render_layer", RenderLayer::Object),
            ground_layer: render_layer(proto, "render_layer_when_on_ground", RenderLayer::LowerObject),
            shadow_on_ground: proto.get("draw_shadow_when_on_ground").and_then(Value::as_bool).unwrap_or(true),
        })
    }
}

/// One `create-particle` effect (defaults as the API's: repeat_count 1, probability 1, frame_speed 1,
/// the rest 0, tint white).
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSpawn {
    /// The `optimized-particle` to make.
    pub particle: Arc<str>,
    pub repeat_count: u16,
    pub repeat_count_deviation: u16,
    pub probability: f32,
    pub initial_height: f32,
    pub initial_height_deviation: f32,
    pub initial_vertical_speed: f32,
    pub initial_vertical_speed_deviation: f32,
    pub speed_from_center: f32,
    pub speed_from_center_deviation: f32,
    pub frame_speed: f32,
    pub frame_speed_deviation: f32,
    /// How much of the mover's velocity the particle takes.
    pub movement_multiplier: f32,
    /// Places the particles may start, tiles from the mover.
    pub offsets: Vec<[f32; 2]>,
    /// `offset_deviation` as [[left, top], [right, bottom]] ([[0, 0], [0, 0]] when absent).
    pub offset_deviation: [[f32; 2]; 2],
    /// Whether the mover's orientation turns `offsets`.
    pub rotate_offsets: bool,
    pub tint: [f32; 4],
    /// `apply_tile_tint`: Some(0) "primary", Some(1) "secondary".
    pub tile_tint: Option<u8>,
}

fn small(v: &Value, key: &str, default: f64) -> f32 {
    num(v, key).unwrap_or(default) as f32
}

impl ParticleSpawn {
    /// An effect from a `create-particle` item. None for other types, or without a `particle_name`.
    pub fn from_value(v: &Value) -> Option<Self> {
        if v.get("type").and_then(Value::as_str).is_some_and(|t| t != "create-particle") {
            return None;
        }
        let particle: Arc<str> = Arc::from(v.get("particle_name")?.as_str()?);
        let deviation = match v.get("offset_deviation") {
            Some(b) if b.is_array() => [vec2(b.get(0)), vec2(b.get(1))],
            Some(b) => [vec2(b.get("left_top")), vec2(b.get("right_bottom"))],
            None => [[0.0; 2]; 2],
        };
        Some(Self {
            particle,
            repeat_count: small(v, "repeat_count", 1.0) as u16,
            repeat_count_deviation: small(v, "repeat_count_deviation", 0.0) as u16,
            probability: small(v, "probability", 1.0),
            initial_height: small(v, "initial_height", 0.0),
            initial_height_deviation: small(v, "initial_height_deviation", 0.0),
            initial_vertical_speed: small(v, "initial_vertical_speed", 0.0),
            initial_vertical_speed_deviation: small(v, "initial_vertical_speed_deviation", 0.0),
            speed_from_center: small(v, "speed_from_center", 0.0),
            speed_from_center_deviation: small(v, "speed_from_center_deviation", 0.0),
            frame_speed: small(v, "frame_speed", 1.0),
            frame_speed_deviation: small(v, "frame_speed_deviation", 0.0),
            movement_multiplier: small(v, "movement_multiplier", 0.0),
            offsets: v
                .get("offsets")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().map(|o| vec2(Some(o))).collect()),
            offset_deviation: deviation,
            rotate_offsets: v.get("rotate_offsets").and_then(Value::as_bool).unwrap_or(false),
            tint: colour(v.get("tint")),
            tile_tint: match v.get("apply_tile_tint").and_then(Value::as_str) {
                Some("primary") => Some(0),
                Some("secondary") => Some(1),
                _ => None,
            },
        })
    }
}

/// The tile names of a `tiles` field (a list; `{}` counts as empty).
fn tile_names(v: &Value) -> Vec<Arc<str>> {
    v.get("tiles")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).map(Arc::from).collect())
}

fn is_default(v: &Value) -> bool {
    v.get("use_as_default").and_then(Value::as_bool).unwrap_or(false)
}

/// One `FootstepTriggerEffectItem`: the effects for some tiles (`actions`, else the item itself).
#[derive(Clone, Debug, PartialEq)]
pub struct TileTrigger {
    /// The tiles it applies to.
    pub tiles: Vec<Arc<str>>,
    /// `use_as_default`: it applies to tiles no other item lists.
    pub default: bool,
    pub spawns: Vec<ParticleSpawn>,
}

impl TileTrigger {
    /// A trigger from one list item. Effects that don't parse are skipped.
    pub fn from_value(v: &Value) -> Self {
        let spawns = match v.get("actions").and_then(Value::as_array) {
            Some(actions) => actions.iter().filter_map(ParticleSpawn::from_value).collect(),
            None => ParticleSpawn::from_value(v).into_iter().collect(),
        };
        Self { tiles: tile_names(v), default: is_default(v), spawns }
    }
}

/// A footprint: the particle put down on these tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    pub tiles: Vec<Arc<str>>,
    pub default: bool,
    pub particle: Option<Arc<str>>,
}

/// An entity's movement particles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovementParticles {
    /// `track_particle_triggers` (cars, tanks).
    pub track: Vec<TileTrigger>,
    /// `synced_footstep_particle_triggers` (characters).
    pub footsteps: Vec<TileTrigger>,
    pub footprints: Vec<Footprint>,
    /// Walk-cycle frames (1-based) at which the left or right foot lands.
    pub left_frames: Vec<f32>,
    pub right_frames: Vec<f32>,
    pub left_offset: [f32; 2],
    pub right_offset: [f32; 2],
}

fn triggers(proto: &Value, key: &str) -> Vec<TileTrigger> {
    proto.get(key).and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().map(TileTrigger::from_value).collect())
}

fn frames(proto: &Value, key: &str) -> Vec<f32> {
    proto
        .get(key)
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).map(|f| f as f32).collect())
}

impl MovementParticles {
    /// An entity's movement particles. None when it has no track triggers, footsteps or footprints.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let footprints: Vec<Footprint> =
            proto.get("footprint_particles").and_then(Value::as_array).map_or_else(Vec::new, |a| {
                a.iter()
                    .map(|f| Footprint {
                        tiles: tile_names(f),
                        default: is_default(f),
                        particle: f.get("particle_name").and_then(Value::as_str).map(Arc::from),
                    })
                    .collect()
            });
        let m = Self {
            track: triggers(proto, "track_particle_triggers"),
            footsteps: triggers(proto, "synced_footstep_particle_triggers"),
            footprints,
            left_frames: frames(proto, "left_footprint_frames"),
            right_frames: frames(proto, "right_footprint_frames"),
            left_offset: vec2(proto.get("left_footprint_offset")),
            right_offset: vec2(proto.get("right_footprint_offset")),
        };
        (!m.track.is_empty() || !m.footsteps.is_empty() || !m.footprints.is_empty()).then_some(m)
    }
}

/// The trigger for a tile: the one listing it, else the default one. None: nothing on this tile.
pub fn trigger_for<'a>(list: &'a [TileTrigger], tile: &str) -> Option<&'a TileTrigger> {
    list.iter().find(|t| t.tiles.iter().any(|n| &**n == tile)).or_else(|| list.iter().find(|t| t.default))
}

/// The footprint particle for a tile: the item listing it, else the default one. None when that
/// item has no particle (or there is none).
pub fn footprint_for<'a>(list: &'a [Footprint], tile: &str) -> Option<&'a Arc<str>> {
    list.iter()
        .find(|f| f.tiles.iter().any(|n| &**n == tile))
        .or_else(|| list.iter().find(|f| f.default))
        .and_then(|f| f.particle.as_ref())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn tiny() -> Value {
        json!({
            "type": "optimized-particle", "name": "sand-1-stone-vehicle-particle-tiny", "life_time": 30,
            "render_layer": "lower-object-above-shadow", "render_layer_when_on_ground": "corpse",
            "pictures": {"sheet": {
                "filename": "__base__/graphics/particle/stone-particle/stone-particle-tiny.png",
                "width": 6, "height": 6, "frame_count": 12, "animation_speed": 0.5, "variation_count": 10,
                "tint": [1, 0.799, 0.538, 1], "shift": [0.0703125, 0.0078125], "scale": 0.5}},
            "shadows": {"sheet": {
                "filename": "__base__/graphics/particle/stone-particle/stone-particle-tiny.png",
                "width": 6, "height": 6, "frame_count": 12, "animation_speed": 0.5, "variation_count": 10,
                "tint": {"r": 0, "g": 0, "b": 0}, "shift": [0.1015625, 0.0078125], "scale": 0.5}}
        })
    }

    #[test]
    fn a_stone_particle_has_variations_with_frames_and_shadows() {
        let p = ParticleLook::from_prototype(&tiny()).unwrap();
        assert_eq!(p.variations.len(), 10);
        for v in &p.variations {
            assert_eq!(v.len(), 1);
            assert_eq!(v[0].anim.as_ref().unwrap().frames.len(), 12);
        }
        assert_eq!(p.shadows.len(), 10);
        assert!(p.shadows.iter().all(|s| s[0].kind == LayerKind::Shadow));
        assert_eq!((p.life_time, p.fade_away), (30, 6));
        assert_eq!(p.render_layer, RenderLayer::LowerObject);
        assert_eq!(p.ground_layer, RenderLayer::Decorative);
        assert_eq!((p.movement_modifier, p.ground_modifier, p.vertical_acceleration), (1.0, 0.8, -0.004));
        assert!(p.shadow_on_ground);
    }

    #[test]
    fn a_footprint_particle_has_a_long_fade_and_decals() {
        let p = ParticleLook::from_prototype(&json!({
            "render_layer": "decals", "render_layer_when_on_ground": "decals", "life_time": 600,
            "fade_away_duration": 125,
            "pictures": {"sheet": {"filename": "__base__/f.png", "line_length": 2, "frame_count": 2,
                "width": 30, "height": 22, "scale": 0.5, "variation_count": 8}}
        }))
        .unwrap();
        assert_eq!(p.variations.len(), 8);
        assert_eq!(p.fade_away, 125);
        assert_eq!((p.render_layer, p.ground_layer), (RenderLayer::Decals, RenderLayer::Decals));
        assert!(p.shadows.is_empty());
    }

    #[test]
    fn a_list_of_pictures_is_one_variation_each() {
        let p = ParticleLook::from_prototype(&json!({
            "life_time": 10,
            "pictures": [{"filename": "__base__/a.png", "width": 4, "height": 4},
                         {"filename": "__base__/b.png", "width": 4, "height": 4}]
        }))
        .unwrap();
        assert_eq!(p.variations.len(), 2);
        assert_ne!(p.variations[0][0].rect.file, p.variations[1][0].rect.file);
        assert_eq!(p.fade_away, 2);
        assert_eq!(p.render_layer, RenderLayer::Object);
    }

    #[test]
    fn a_particle_needs_life_and_pictures() {
        assert!(ParticleLook::from_prototype(&json!({"life_time": 3})).is_none());
        let mut t = tiny();
        t.as_object_mut().unwrap().remove("life_time");
        assert!(ParticleLook::from_prototype(&t).is_none());
    }

    fn effect(name: &str) -> Value {
        json!({"type": "create-particle", "particle_name": name, "repeat_count": 7})
    }

    #[test]
    fn triggers_are_found_by_tile_then_default() {
        let list = [
            TileTrigger::from_value(&json!({"tiles": ["sand-1"], "actions": [effect("a"), effect("b")]})),
            TileTrigger::from_value(&json!({"tiles": {}, "use_as_default": true, "actions": [effect("c")]})),
        ];
        assert_eq!(trigger_for(&list, "sand-1").unwrap().spawns.len(), 2);
        let d = trigger_for(&list, "grass-1").unwrap();
        assert!(d.default && d.tiles.is_empty());
        assert_eq!(&*d.spawns[0].particle, "c");
        assert!(trigger_for(&list[..1], "grass-1").is_none());
    }

    #[test]
    fn an_item_with_its_fields_directly_is_one_spawn() {
        let t = TileTrigger::from_value(&json!({
            "tiles": ["water-shallow"], "type": "create-particle", "particle_name": "w",
            "apply_tile_tint": "primary", "offset_deviation": [[-0.2, -0.2], [0.2, 0.2]]
        }));
        assert_eq!(t.spawns.len(), 1);
        assert_eq!(t.spawns[0].offset_deviation, [[-0.2, -0.2], [0.2, 0.2]]);
        assert_eq!(t.spawns[0].tile_tint, Some(0));
    }

    #[test]
    fn spawn_defaults() {
        let s = ParticleSpawn::from_value(&json!({"particle_name": "x"})).unwrap();
        assert_eq!((s.repeat_count, s.probability, s.frame_speed), (1, 1.0, 1.0));
        assert_eq!(s.tint, [1.0; 4]);
        assert!(s.offsets.is_empty() && !s.rotate_offsets && s.tile_tint.is_none());
        assert_eq!(s.offset_deviation, [[0.0; 2]; 2]);
        assert!(ParticleSpawn::from_value(&json!({"type": "create-trivial-smoke", "particle_name": "x"})).is_none());
        assert!(ParticleSpawn::from_value(&json!({"type": "create-particle"})).is_none());
    }

    #[test]
    fn a_character_has_footsteps_and_footprints() {
        let m = MovementParticles::from_prototype(&json!({
            "synced_footstep_particle_triggers": [{"tiles": ["a"], "actions": [effect("p")]}],
            "footprint_particles": [
                {"tiles": ["sand-1"], "particle_name": "foot"},
                {"tiles": {}, "use_as_default": true}],
            "left_footprint_frames": [5, 16], "right_footprint_frames": [10, 21],
            "left_footprint_offset": [-0.1, 0], "right_footprint_offset": [0.1, 0]
        }))
        .unwrap();
        assert_eq!(m.left_frames, vec![5.0, 16.0]);
        assert_eq!(m.right_offset, [0.1, 0.0]);
        assert_eq!(footprint_for(&m.footprints, "sand-1").map(|p| &**p), Some("foot"));
        assert!(footprint_for(&m.footprints, "grass-1").is_none());
        assert!(MovementParticles::from_prototype(&json!({"name": "x"})).is_none());
    }
}
