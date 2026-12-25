//! Shooting's effects, read from the prototype data: the explosions a gun's rounds start (`explosion`,
//! `ammo`), the projectiles in flight and where they end (`projectile`), and the shell casings a gun
//! throws (`gun`). Each reader says what its prototype does; nothing is keyed on a prototype's name, and
//! the explosions are found by the `explosion` type.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use crate::graphics::{self, Layer, Selector, num};

/// The picture that is nothing: a variation drawn with only this file is left out.
const EMPTY_PICTURE: &str = "__core__/graphics/empty.png";

/// An explosion's pictures and what it does, from an `explosion` prototype.
#[derive(Clone, Debug)]
pub struct ExplosionLook {
    /// The pictures of each variation (one is chosen when it plays). Empty when nothing is drawn.
    pub variations: Vec<Vec<Layer>>,
    /// Tiles above its place.
    pub height: f32,
    /// Turned with the projectile or shot that made it.
    pub rotate: bool,
    /// The picture's scale, and how much it varies.
    pub scale: f32,
    pub scale_deviation: f32,
    /// The smoke it leaves (a `trivial-smoke` prototype's name), when it leaves any.
    pub smoke: Option<Arc<str>>,
    /// How many puffs of that smoke it starts.
    pub smoke_count: u32,
}

impl ExplosionLook {
    /// Reads an `explosion` prototype. None for other types.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        if proto.get("type")?.as_str()? != "explosion" {
            return None;
        }
        // Each animation (one, or a list of them) is a variation. A variation that draws only the empty
        // picture is no variation.
        let variations = items(proto.get("animations"))
            .into_iter()
            .map(|animation| {
                let mut layers = Vec::new();
                graphics::resolve(animation, Selector::default(), &mut layers);
                layers
            })
            .filter(|layers| layers.iter().any(|l| &*l.rect.file != EMPTY_PICTURE))
            .collect();
        Some(Self {
            variations,
            height: f32_or(proto, "height", 1.0),
            rotate: proto.get("rotate").and_then(Value::as_bool) == Some(true),
            scale: f32_or(proto, "scale", 1.0),
            scale_deviation: f32_or(proto, "scale_deviation", 0.0),
            smoke: proto.get("smoke").and_then(Value::as_str).map(Arc::from),
            smoke_count: num(proto, "smoke_count").unwrap_or(0.0) as u32,
        })
    }

    /// How long a variation plays, in ticks: its first layer's frames over its `animation_speed`. 1 for a
    /// picture that doesn't animate, or a variation that isn't there.
    pub fn length(&self, variation: usize) -> f64 {
        match self.variations.get(variation).and_then(|v| v.first()).and_then(|l| l.anim.as_ref()) {
            Some(a) if a.speed > 0.0 => a.frames.len() as f64 / a.speed as f64,
            _ => 1.0,
        }
    }
}

/// A gun's shooting: where its rounds start and the shell casing it throws, from the `gun` prototype's
/// `attack_parameters`.
#[derive(Clone, Debug, PartialEq)]
pub struct GunLook {
    /// Where the round starts (tiles from the character), before `distance` along the aim.
    pub centre: [f32; 2],
    /// How far along the aim the round starts (tiles).
    pub distance: f32,
    /// The shell casing the gun throws, when it throws one.
    pub shell: Option<ShellSpawn>,
}

impl GunLook {
    /// Reads a `gun` prototype's attack parameters. None for other types, and for a gun without any.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        if proto.get("type")?.as_str()? != "gun" {
            return None;
        }
        let attack = proto.get("attack_parameters")?;
        Some(Self {
            centre: pair(attack.get("projectile_center")).unwrap_or([0.0, 0.0]),
            distance: f32_or(attack, "projectile_creation_distance", 0.0),
            shell: attack.get("shell_particle").and_then(ShellSpawn::from_prototype),
        })
    }
}

/// A shell casing a gun throws: the particle and how it starts (the fields of a
/// `CircularParticleCreationSpecification`, with its defaults).
#[derive(Clone, Debug, PartialEq)]
pub struct ShellSpawn {
    /// The particle's prototype name.
    pub name: Arc<str>,
    /// Where it starts, relative to the character (tiles).
    pub center: [f32; 2],
    /// How far from `center` along the aim it starts (tiles).
    pub creation_distance: f32,
    /// The way it is thrown (turns, 0 north, clockwise), and how much that varies.
    pub direction: f32,
    pub direction_deviation: f32,
    /// How fast it is thrown (tiles a tick), and how much that varies.
    pub speed: f32,
    pub speed_deviation: f32,
    /// How high it starts (tiles), and how much that varies.
    pub height: f32,
    pub height_deviation: f32,
    /// How fast it rises (tiles a tick), and how much that varies.
    pub vertical_speed: f32,
    pub vertical_speed_deviation: f32,
    /// The frame it starts at, and how fast it runs through them, with their variation.
    pub starting_frame_speed: f32,
    pub starting_frame_speed_deviation: f32,
}

impl ShellSpawn {
    /// Reads a shell particle's creation specification. None without a `name`.
    fn from_prototype(v: &Value) -> Option<Self> {
        Some(Self {
            name: Arc::from(v.get("name")?.as_str()?),
            center: pair(v.get("center")).unwrap_or([0.0, 0.0]),
            creation_distance: f32_or(v, "creation_distance", 0.0),
            direction: f32_or(v, "direction", 0.25),
            direction_deviation: f32_or(v, "direction_deviation", 0.0),
            speed: f32_or(v, "speed", 0.1),
            speed_deviation: f32_or(v, "speed_deviation", 0.0),
            height: f32_or(v, "height", 1.0),
            height_deviation: f32_or(v, "height_deviation", 0.0),
            vertical_speed: f32_or(v, "vertical_speed", 0.0),
            vertical_speed_deviation: f32_or(v, "vertical_speed_deviation", 0.0),
            starting_frame_speed: f32_or(v, "starting_frame_speed", 0.0),
            starting_frame_speed_deviation: f32_or(v, "starting_frame_speed_deviation", 0.0),
        })
    }
}

/// An explosion a round starts: a `create-explosion` or `create-entity` effect whose entity is an explosion.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectSpawn {
    /// The explosion's prototype name.
    pub explosion: Arc<str>,
    /// Where it starts, relative to the place the effect is at (tiles). `[0, 0]` when none is given.
    pub offsets: Vec<[f32; 2]>,
    /// How far the start varies, from the lowest offset to the highest, per axis (tiles).
    pub deviation: [[f32; 2]; 2],
    /// The effect's `only_when_visible`: the client plays it only when the game doesn't. A projectile's
    /// end effects without it are made by the game and reported to the client, not played by the client.
    pub only_when_visible: bool,
}

/// What a gun's ammo does: the explosions at the muzzle when it is fired, and where it hits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmmoLook {
    /// The source effects of any delivery: at the muzzle.
    pub source: Vec<EffectSpawn>,
    /// The target effects of instant deliveries: where it hits. A projectile brings its own (see
    /// [`ProjectileLook::end`]).
    pub target: Vec<EffectSpawn>,
}

impl AmmoLook {
    /// Reads an `ammo` prototype's `ammo_type`. None for other types.
    pub fn from_prototype(proto: &Value, explosions: &HashSet<&str>) -> Option<Self> {
        if proto.get("type")?.as_str()? != "ammo" {
            return None;
        }
        let mut look = Self::default();
        for ammo_type in items(proto.get("ammo_type")) {
            for delivery in deliveries(ammo_type.get("action")) {
                for effect in items(delivery.get("source_effects")) {
                    look.source.extend(spawn_of(effect, explosions));
                }
                if delivery.get("type").and_then(Value::as_str) == Some("instant") {
                    for effect in items(delivery.get("target_effects")) {
                        look.target.extend(spawn_of(effect, explosions));
                    }
                }
            }
        }
        Some(look)
    }
}

/// A projectile's pictures, shadow and trail, and what it leaves where it ends. From a `projectile`
/// prototype.
#[derive(Clone, Debug)]
pub struct ProjectileLook {
    /// The projectile's pictures.
    pub layers: Vec<Layer>,
    /// Its shadow on the ground.
    pub shadow: Vec<Layer>,
    /// Tiles above the ground.
    pub height: f32,
    /// Whether its pictures turn along its movement.
    pub rotatable: bool,
    /// The smoke it trails.
    pub smoke: Vec<TrailSmoke>,
    /// The explosions it makes where it ends (its `action` and `final_action`).
    pub end: Vec<EffectSpawn>,
}

impl ProjectileLook {
    /// Reads a `projectile` prototype. None for other types.
    pub fn from_prototype(proto: &Value, explosions: &HashSet<&str>) -> Option<Self> {
        if proto.get("type")?.as_str()? != "projectile" {
            return None;
        }
        let picture = |key: &str| {
            let mut out = Vec::new();
            if let Some(v) = proto.get(key) {
                graphics::resolve(v, Selector::default(), &mut out);
            }
            out
        };
        let mut end = Vec::new();
        for trigger in ["action", "final_action"] {
            projectile_effects(proto.get(trigger), explosions, &mut end);
        }
        Some(Self {
            layers: picture("animation"),
            shadow: picture("shadow"),
            height: f32_or(proto, "height", 1.0),
            rotatable: proto.get("rotatable").and_then(Value::as_bool).unwrap_or(true),
            smoke: items(proto.get("smoke")).into_iter().filter_map(TrailSmoke::from_prototype).collect(),
            end,
        })
    }
}

/// A smoke trail a projectile leaves: a puff of the smoke `name` every `frequency` ticks, at `position`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailSmoke {
    /// The `trivial-smoke` prototype's name.
    pub name: Arc<str>,
    /// Puffs a tick.
    pub frequency: f32,
    /// Where the puffs start, relative to the projectile (tiles), and how far they vary.
    pub position: [f32; 2],
    pub deviation: [f32; 2],
    /// The frame they start at, and how far it varies.
    pub starting_frame: f32,
    pub starting_frame_deviation: f32,
}

impl TrailSmoke {
    /// Reads one `smoke` entry of a projectile. None without a `name`.
    fn from_prototype(v: &Value) -> Option<Self> {
        Some(Self {
            name: Arc::from(v.get("name")?.as_str()?),
            frequency: f32_or(v, "frequency", 1.0),
            position: pair(v.get("position")).unwrap_or([0.0; 2]),
            deviation: pair(v.get("deviation")).unwrap_or([0.0; 2]),
            starting_frame: f32_or(v, "starting_frame", 0.0),
            starting_frame_deviation: f32_or(v, "starting_frame_deviation", 0.0),
        })
    }
}

/// The explosions a projectile makes where it ends: the target effects of its triggers' deliveries, and
/// those of the triggers a `nested-result` effect runs.
fn projectile_effects(action: Option<&Value>, explosions: &HashSet<&str>, out: &mut Vec<EffectSpawn>) {
    for delivery in deliveries(action) {
        for effect in items(delivery.get("target_effects")) {
            out.extend(spawn_of(effect, explosions));
            if effect.get("type").and_then(Value::as_str) == Some("nested-result") {
                projectile_effects(effect.get("action"), explosions, out);
            }
        }
    }
}

/// The explosion an effect starts: a `create-explosion` or `create-entity` whose `entity_name` is one of
/// `explosions`. None for other effects.
fn spawn_of(effect: &Value, explosions: &HashSet<&str>) -> Option<EffectSpawn> {
    let kind = effect.get("type")?.as_str()?;
    if kind != "create-explosion" && kind != "create-entity" {
        return None;
    }
    let name = effect.get("entity_name")?.as_str()?;
    if !explosions.contains(name) {
        return None;
    }
    let offsets = match effect.get("offsets") {
        Some(list) => list.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(|p| pair(Some(p))).collect()),
        None => vec![[0.0, 0.0]],
    };
    let dev = effect.get("offset_deviation");
    let deviation =
        [pair(dev.and_then(|d| d.get(0))).unwrap_or([0.0; 2]), pair(dev.and_then(|d| d.get(1))).unwrap_or([0.0; 2])];
    let only_when_visible = effect.get("only_when_visible").and_then(Value::as_bool).unwrap_or(false);
    Some(EffectSpawn { explosion: Arc::from(name), offsets, deviation, only_when_visible })
}

/// The deliveries of a trigger (or a list of them): each trigger's `action_delivery`, one or a list.
fn deliveries(action: Option<&Value>) -> Vec<&Value> {
    items(action).into_iter().flat_map(|trigger| items(trigger.get("action_delivery"))).collect()
}

/// The entries of a value that is one table or a list of them. Nothing for a missing value.
fn items(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(other) => vec![other],
        None => Vec::new(),
    }
}

/// A two-number vector (`[x, y]`), None when it isn't one.
fn pair(v: Option<&Value>) -> Option<[f32; 2]> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
}

/// A number field as `f32`, `default` when it is missing.
fn f32_or(v: &Value, key: &str, default: f32) -> f32 {
    num(v, key).map_or(default, |n| n as f32)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn names(list: &[EffectSpawn]) -> Vec<&str> {
        list.iter().map(|s| &*s.explosion).collect()
    }

    /// The explosions a bullet's ammo may name.
    fn set() -> HashSet<&'static str> {
        ["explosion-gunshot", "explosion-hit", "explosion", "small-explosion-hit"].into_iter().collect()
    }

    /// A magazine like the game's: one instant bullet with a source and a target effect.
    fn magazine() -> Value {
        json!({"type": "ammo", "name": "magazine", "ammo_type": {"action": [{"type": "direct",
            "action_delivery": [{"type": "instant",
                "source_effects": [{"type": "create-explosion", "entity_name": "explosion-gunshot"}],
                "target_effects": [
                    {"type": "create-entity", "entity_name": "explosion-hit", "offsets": [[0, 1]],
                     "offset_deviation": [[-0.5, -0.5], [0.5, 0.5]]},
                    {"type": "damage", "damage": {"amount": 5}}]}]}]}})
    }

    #[test]
    fn a_bullet_has_a_source_and_a_target_spawn() {
        let look = AmmoLook::from_prototype(&magazine(), &set()).expect("ammo");
        assert_eq!(names(&look.source), ["explosion-gunshot"]);
        assert_eq!(look.source[0].offsets, [[0.0, 0.0]], "no offsets: one at the place");
        assert_eq!(names(&look.target), ["explosion-hit"]);
        assert_eq!(look.target[0].offsets, [[0.0, 1.0]]);
        assert_eq!(look.target[0].deviation, [[-0.5, -0.5], [0.5, 0.5]]);
    }

    #[test]
    fn a_rocket_brings_its_own_projectile_and_no_target() {
        let rocket = json!({"type": "ammo", "ammo_type": {"action": {"type": "direct", "action_delivery": {
            "type": "projectile", "projectile": "rocket",
            "source_effects": {"type": "create-entity", "entity_name": "explosion-hit"}}}}});
        let look = AmmoLook::from_prototype(&rocket, &set()).expect("ammo");
        assert_eq!(names(&look.source), ["explosion-hit"]);
        assert!(look.target.is_empty());
    }

    #[test]
    fn tables_and_lists_read_alike() {
        // The same magazine with its ammo type, its triggers and its deliveries as lists, of one entry each.
        let listed = json!({"type": "ammo", "ammo_type": [{"action": [{"type": "direct",
            "action_delivery": [{"type": "instant",
                "source_effects": [{"type": "create-explosion", "entity_name": "explosion-gunshot"}],
                "target_effects": [{"type": "create-entity", "entity_name": "explosion-hit"}]}]}]}]});
        let single = magazine();
        let a = AmmoLook::from_prototype(&listed, &set()).expect("ammo");
        let b = AmmoLook::from_prototype(&single, &set()).expect("ammo");
        assert_eq!(names(&a.source), names(&b.source));
        assert_eq!(names(&a.target), ["explosion-hit"]);
        // Two deliveries in one list: both are read.
        let two = json!({"type": "ammo", "ammo_type": {"action": {"type": "direct", "action_delivery": [
            {"type": "instant", "target_effects": {"type": "create-entity", "entity_name": "explosion-hit"}},
            {"type": "instant", "target_effects": [{"type": "create-explosion", "entity_name": "explosion"}]}]}}});
        let look = AmmoLook::from_prototype(&two, &set()).expect("ammo");
        assert_eq!(names(&look.target), ["explosion-hit", "explosion"]);
    }

    #[test]
    fn only_instant_deliveries_give_targets_and_nested_results_are_not_followed() {
        let not_instant = json!({"type": "ammo", "ammo_type": {"action": {"type": "direct", "action_delivery": {
            "type": "projectile", "projectile": "rocket",
            "target_effects": {"type": "create-entity", "entity_name": "explosion-hit"}}}}});
        assert!(AmmoLook::from_prototype(&not_instant, &set()).expect("ammo").target.is_empty());
        let nested = json!({"type": "ammo", "ammo_type": {"action": {"type": "direct", "action_delivery": {
            "type": "instant", "target_effects": [{"type": "nested-result", "action": {"type": "direct",
            "action_delivery": {"type": "instant", "target_effects": [
                {"type": "create-explosion", "entity_name": "explosion"}]}}}]}}}});
        assert!(AmmoLook::from_prototype(&nested, &set()).expect("ammo").target.is_empty());
    }

    #[test]
    fn names_that_are_not_explosions_are_left_out() {
        let scorch = json!({"type": "ammo", "ammo_type": {"action": {"type": "direct", "action_delivery": {
            "type": "instant", "target_effects": [
                {"type": "create-entity", "entity_name": "small-scorchmark-tintable"},
                {"type": "create-entity", "entity_name": "explosion-hit", "offsets": []}]}}}});
        let look = AmmoLook::from_prototype(&scorch, &set()).expect("ammo");
        assert_eq!(names(&look.target), ["explosion-hit"]);
        assert!(look.target[0].offsets.is_empty(), "offsets given as an empty list stay empty");
    }

    #[test]
    fn a_rocket_ends_in_its_explosion_and_a_nested_result_is_followed() {
        let rocket = json!({"type": "projectile", "name": "rocket",
            "action": {"type": "direct", "action_delivery": {"type": "instant", "target_effects": [
                {"type": "create-entity", "entity_name": "explosion", "only_when_visible": true},
                {"type": "nested-result", "action": {"type": "direct", "action_delivery": {"type": "instant",
                    "target_effects": [{"type": "create-explosion", "entity_name": "small-explosion-hit"}]}}}]}},
            "final_action": {"type": "direct", "action_delivery": {"type": "instant", "target_effects": [
                {"type": "create-entity", "entity_name": "explosion-hit"}]}}});
        let look = ProjectileLook::from_prototype(&rocket, &set()).expect("projectile");
        assert_eq!(names(&look.end), ["explosion", "small-explosion-hit", "explosion-hit"]);
        // Only the rocket's own `explosion` says it is only for when the player sees it.
        let visible: Vec<bool> = look.end.iter().map(|s| s.only_when_visible).collect();
        assert_eq!(visible, [true, false, false]);
    }

    #[test]
    fn a_projectile_reads_its_pictures_height_and_trail() {
        let rocket = json!({"type": "projectile", "name": "rocket",
            "animation": {"layers": [{"filename": "r.png", "width": 4, "height": 4}]},
            "shadow": {"draw_as_shadow": true, "filename": "r.png", "width": 4, "height": 4},
            "smoke": [{"name": "smoke-fast", "frequency": 1, "position": [0, 1], "deviation": [0.15, 0.15],
                "starting_frame": 3, "starting_frame_deviation": 5}, {"frequency": 2}]});
        let look = ProjectileLook::from_prototype(&rocket, &set()).expect("projectile");
        assert_eq!(look.layers.len(), 1);
        assert_eq!(look.shadow.len(), 1);
        assert_eq!(look.shadow[0].kind, graphics::LayerKind::Shadow);
        assert_eq!((look.height, look.rotatable), (1.0, true), "defaults");
        assert_eq!(look.smoke.len(), 1, "a trail entry without a name is left out");
        let smoke = &look.smoke[0];
        assert_eq!((&*smoke.name, smoke.frequency, smoke.position), ("smoke-fast", 1.0, [0.0, 1.0]));
        assert_eq!((smoke.deviation, smoke.starting_frame, smoke.starting_frame_deviation), ([0.15, 0.15], 3.0, 5.0));
        assert!(look.end.is_empty());
    }

    #[test]
    fn a_gun_reads_its_muzzle_and_its_shell() {
        let smg = json!({"type": "gun", "name": "submachine-gun", "attack_parameters": {"type": "projectile",
            "projectile_creation_distance": 1.125,
            "shell_particle": {"name": "shell-particle", "direction_deviation": 0.1, "speed": 0.1,
                "speed_deviation": 0.03, "center": [0, 0.1], "creation_distance": -0.5,
                "starting_frame_speed": 0.4, "starting_frame_speed_deviation": 0.1}}});
        let look = GunLook::from_prototype(&smg).expect("gun");
        assert_eq!((look.distance, look.centre), (1.125, [0.0, 0.0]));
        let shell = look.shell.expect("a shell");
        assert_eq!(&*shell.name, "shell-particle");
        assert_eq!((shell.center, shell.creation_distance), ([0.0, 0.1], -0.5));
        assert_eq!((shell.direction, shell.direction_deviation), (0.25, 0.1), "direction defaults to east");
        assert_eq!((shell.speed, shell.speed_deviation), (0.1, 0.03));
        assert_eq!((shell.height, shell.height_deviation, shell.vertical_speed), (1.0, 0.0, 0.0));
        assert_eq!((shell.starting_frame_speed, shell.starting_frame_speed_deviation), (0.4, 0.1));
    }

    #[test]
    fn a_gun_without_a_shell_or_a_name_for_it() {
        let launcher = json!({"type": "gun", "attack_parameters": {"type": "projectile",
            "projectile_creation_distance": 0.6, "projectile_center": [-0.17, 0]}});
        let look = GunLook::from_prototype(&launcher).expect("gun");
        assert_eq!(look.centre, [-0.17, 0.0]);
        assert!(look.shell.is_none());
        let nameless = json!({"type": "gun", "attack_parameters": {"shell_particle": {"speed": 0.2}}});
        assert!(GunLook::from_prototype(&nameless).expect("gun").shell.is_none());
        assert!(GunLook::from_prototype(&json!({"type": "gun"})).is_none(), "no attack parameters");
    }

    #[test]
    fn an_explosion_has_its_variations_and_its_length() {
        let anim = |file: &str, frames: u32, speed: f64| json!({"filename": file, "width": 4, "height": 4, "frame_count": frames, "animation_speed": speed});
        // One animation, as an object: one variation of 13 frames at 1.5 a tick, in 8 2/3 ticks.
        let one = json!({"type": "explosion", "name": "explosion-hit", "animations": anim("hit.png", 13, 1.5),
            "smoke": "smoke-fast", "smoke_count": 1});
        let look = ExplosionLook::from_prototype(&one).expect("explosion");
        assert_eq!(look.variations.len(), 1);
        assert!((look.length(0) - 13.0 / 1.5).abs() < 1e-9);
        assert_eq!((look.height, look.rotate, look.scale, look.scale_deviation), (1.0, false, 1.0, 0.0));
        assert_eq!((look.smoke.as_deref(), look.smoke_count), (Some("smoke-fast"), 1));
        // A list, one of whose pictures is the empty one: only the other is a variation.
        let listed = json!({"type": "explosion", "animations": [anim("__core__/graphics/empty.png", 1, 1.0),
            anim("a.png", 2, 1.0), anim("b.png", 3, 1.0)]});
        let look = ExplosionLook::from_prototype(&listed).expect("explosion");
        assert_eq!(look.variations.len(), 2);
        assert!((look.length(1) - 3.0).abs() < 1e-9);
        // Without an animation (or with one of no frames to speak of) it plays for a tick.
        let still = json!({"type": "explosion", "animations": anim("a.png", 1, 1.0)});
        assert_eq!(ExplosionLook::from_prototype(&still).expect("explosion").length(0), 1.0);
        assert_eq!(look.length(9), 1.0, "an unknown variation");
        // Only empty pictures: no variations, and it still reads.
        let empty = json!({"type": "explosion", "animations": anim("__core__/graphics/empty.png", 1, 1.0)});
        assert!(ExplosionLook::from_prototype(&empty).expect("explosion").variations.is_empty());
    }

    #[test]
    fn other_types_give_none() {
        let set = set();
        assert!(ExplosionLook::from_prototype(&json!({"type": "projectile"})).is_none());
        assert!(GunLook::from_prototype(&json!({"type": "ammo"})).is_none());
        assert!(AmmoLook::from_prototype(&json!({"type": "gun"}), &set).is_none());
        assert!(ProjectileLook::from_prototype(&json!({"type": "explosion"}), &set).is_none());
    }
}
