//! Movers' animations: a character's, a unit's and a car's named poses (idle, running, shooting,
//! mining, attacking), read from the prototype data. The game picks the pose and the frame; this
//! module only says what each pose draws.
//!
//! Like the rest of the assets, nothing here is keyed on a prototype's name: the prototype's
//! `type` says which fields hold the poses.

use serde_json::{Value, json};

use crate::graphics::{self, Layer, Selector, num};

/// Pose ids for `Selector::pose` (0: the entity's main picture, as today).
pub mod pose {
    pub const MAIN: u8 = 0;
    pub const IDLE: u8 = 1;
    pub const RUNNING: u8 = 2;
    pub const IDLE_GUN: u8 = 3;
    pub const RUNNING_GUN: u8 = 4;
    pub const MINING: u8 = 5;
    pub const ATTACK: u8 = 6;
    /// A walk with a gun turned round to face west: the running-with-gun layers drawn mirrored, with their
    /// shadow (see `MoverAnims::resolve`).
    pub const RUNNING_GUN_MIRRORED: u8 = 7;
}

/// What kind of mover a prototype is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverKind {
    Character,
    Unit,
    Car,
}

/// A pose's first layer: the pose's `layers`' first one, or the pose itself when it has no layers.
fn first_layer(pose: &Value) -> &Value {
    pose.get("layers").and_then(|l| l.get(0)).unwrap_or(pose)
}

/// The mirrored walk with a gun: the running-with-gun layers that aren't shadows, with their shifts turned
/// round. The shadow is added by `MoverAnims::resolve`.
fn mirrored_run(run: &Value) -> Value {
    let list: Vec<&Value> = match run.get("layers").and_then(Value::as_array) {
        Some(layers) => layers.iter().collect(),
        None => vec![run],
    };
    let layers: Vec<Value> = list
        .into_iter()
        .filter(|l| l.get("draw_as_shadow").and_then(Value::as_bool) != Some(true))
        .map(|l| {
            let mut mirrored = l.clone();
            if let Some(x) = l.get("shift").and_then(|s| s.get(0)).and_then(Value::as_f64) {
                let y = l.get("shift").and_then(|s| s.get(1)).and_then(Value::as_f64).unwrap_or(0.0);
                mirrored["shift"] = json!([-x, y]);
            }
            mirrored
        })
        .collect();
    json!({ "layers": layers })
}

/// Where a walk with a gun is in `running_with_gun`: the sheet's row, whether it is drawn mirrored (left to
/// right) and whether it plays backwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GunRow {
    /// The sheet's row, 0 to 17: its 18 directions, north first and clockwise.
    pub row: u32,
    /// Drawn mirrored left to right (the west walks and aims are the east ones turned round).
    pub mirrored: bool,
    /// Played in reverse.
    pub backwards: bool,
}

const fn gun_row(row: u32, mirrored: bool, backwards: bool) -> GunRow {
    GunRow { row, mirrored, backwards }
}

/// `GUN_ROWS[aim][walk]`, each in eight directions, north first and clockwise. The sheet has the aims north,
/// north-east, east, south-east and south; the others are those mirrored. Walks that go against the aim are
/// the ones played backwards.
#[rustfmt::skip]
const GUN_ROWS: [[GunRow; 8]; 8] = [
    // Aim north.
    [gun_row(0, false, false), gun_row(1, false, false), gun_row(2, false, false), gun_row(1, true, true),
     gun_row(0, false, true), gun_row(1, false, true), gun_row(2, false, true), gun_row(1, true, false)],
    // Aim north-east.
    [gun_row(4, false, false), gun_row(5, false, false), gun_row(6, false, false), gun_row(3, false, false),
     gun_row(4, false, true), gun_row(5, false, true), gun_row(6, false, true), gun_row(3, false, true)],
    // Aim east.
    [gun_row(7, false, false), gun_row(8, false, false), gun_row(9, false, false), gun_row(10, false, false),
     gun_row(7, false, true), gun_row(8, false, true), gun_row(9, false, true), gun_row(10, false, true)],
    // Aim south-east.
    [gun_row(14, false, true), gun_row(11, false, true), gun_row(12, false, false), gun_row(13, false, false),
     gun_row(14, false, false), gun_row(11, false, false), gun_row(12, false, true), gun_row(13, false, true)],
    // Aim south.
    [gun_row(17, false, true), gun_row(16, true, true), gun_row(15, false, false), gun_row(16, false, false),
     gun_row(17, false, false), gun_row(16, true, false), gun_row(15, false, true), gun_row(16, false, true)],
    // Aim south-west.
    [gun_row(14, true, true), gun_row(13, true, true), gun_row(12, true, true), gun_row(11, true, false),
     gun_row(14, true, false), gun_row(13, true, false), gun_row(12, true, false), gun_row(11, true, true)],
    // Aim west.
    [gun_row(7, true, false), gun_row(10, true, true), gun_row(9, true, true), gun_row(8, true, true),
     gun_row(7, true, true), gun_row(10, true, false), gun_row(9, true, false), gun_row(8, true, false)],
    // Aim north-west.
    [gun_row(4, true, false), gun_row(3, true, true), gun_row(6, true, true), gun_row(5, true, true),
     gun_row(4, true, true), gun_row(3, true, false), gun_row(6, true, false), gun_row(5, true, false)],
];

/// The picture of a walk with a gun: the `aim` and the walking direction, each in eight directions (0 north,
/// clockwise). The caller rounds them to eight.
pub fn running_gun_row(aim: u8, walk: u8) -> GunRow {
    GUN_ROWS[(aim % 8) as usize][(walk % 8) as usize]
}

/// A mover's poses: each one's prototype data, and how far it travels per animation frame.
#[derive(Clone, Debug)]
pub struct MoverAnims {
    pub kind: MoverKind,
    /// (pose id, the animation's prototype data), in a fixed order (idle, running, idle with a gun,
    /// running with a gun, mining; units add attack).
    poses: Vec<(u8, Value)>,
    /// Drawn on top of every pose at the same orientation (cars: `turret_animation`).
    overlay: Option<Value>,
    /// A character's shadow for the mirrored walk with a gun (`flipped_shadow_running_with_gun`), drawn as it is.
    flipped_shadow: Option<Value>,
    /// Tiles travelled per animation frame for poses that follow distance. A character's is its
    /// `distance_per_frame` over the running animation's `animation_speed` (1 when missing), so its
    /// legs keep the pace the game gives them. A unit's is the same over its run animation.
    pub distance_per_frame: f64,
    /// Ticks a character keeps its gun up after its last shot (`ticks_to_keep_gun`, 600 when missing).
    pub keep_gun: f64,
    /// Ticks a character keeps its aim after its last shot (`ticks_to_keep_aiming_direction`, 100 when
    /// missing).
    pub keep_aim: f64,
}

impl MoverAnims {
    /// Reads a mover's poses from its prototype (`character`, `unit` or `car`). None for other
    /// types, and when no pose is found.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let anims = Self::read(proto)?;
        Some(Self {
            keep_gun: num(proto, "ticks_to_keep_gun").unwrap_or(600.0),
            keep_aim: num(proto, "ticks_to_keep_aiming_direction").unwrap_or(100.0),
            ..anims
        })
    }

    /// The poses and distances of a mover of any kind (see `from_prototype`).
    fn read(proto: &Value) -> Option<Self> {
        match proto.get("type")?.as_str()? {
            "character" => {
                let set = proto.get("animations")?.get(0)?;
                let keys = [
                    (pose::IDLE, "idle"),
                    (pose::RUNNING, "running"),
                    (pose::IDLE_GUN, "idle_with_gun"),
                    (pose::RUNNING_GUN, "running_with_gun"),
                    (pose::MINING, "mining_with_tool"),
                ];
                let mut poses: Vec<(u8, Value)> =
                    keys.iter().filter_map(|(p, k)| Some((*p, set.get(*k)?.clone()))).collect();
                // The legs take one frame per `distance_per_frame / animation_speed` tiles: the running
                // animation's speed is the one that counts.
                let running = poses.iter().find(|(p, _)| *p == pose::RUNNING).map(|(_, v)| v);
                let speed = running.and_then(|v| num(first_layer(v), "animation_speed")).filter(|s| *s > 0.0);
                let distance_per_frame = num(proto, "distance_per_frame").unwrap_or(0.13) / speed.unwrap_or(1.0);
                if let Some(mirrored) =
                    poses.iter().find(|(p, _)| *p == pose::RUNNING_GUN).map(|(_, v)| mirrored_run(v))
                {
                    poses.push((pose::RUNNING_GUN_MIRRORED, mirrored));
                }
                let mut anims = Self::finish(MoverKind::Character, poses, None, distance_per_frame)?;
                anims.flipped_shadow = set.get("flipped_shadow_running_with_gun").cloned();
                Some(anims)
            }
            "unit" => {
                let run = proto.get("run_animation")?.clone();
                // Units keep the same rule as characters: `distance_per_frame` over the run's `animation_speed`
                // (1 when missing, as most unit runs have none).
                let speed = num(first_layer(&run), "animation_speed").filter(|s| *s > 0.0);
                let distance_per_frame = num(proto, "distance_per_frame").unwrap_or(0.125) / speed.unwrap_or(1.0);
                let mut poses = vec![(pose::RUNNING, run.clone()), (pose::IDLE, run)];
                if let Some(attack) = proto.get("attack_parameters").and_then(|a| a.get("animation")) {
                    poses.push((pose::ATTACK, attack.clone()));
                }
                Self::finish(MoverKind::Unit, poses, None, distance_per_frame)
            }
            "car" => {
                let animation = proto.get("animation")?;
                let poses = vec![(pose::RUNNING, animation.clone()), (pose::IDLE, animation.clone())];
                let overlay = proto.get("turret_animation").cloned();
                // A car's wheels turn one frame per `animation_speed` ticks, so one frame is 1/speed tiles
                // of the ground the wheels cover.
                let speed = animation
                    .get("layers")
                    .and_then(|l| l.get(0))
                    .and_then(|l| num(l, "animation_speed"))
                    .or_else(|| num(animation, "animation_speed"))
                    .filter(|s| *s > 0.0);
                let distance_per_frame = speed.map_or(1.0, |s| 1.0 / s);
                Self::finish(MoverKind::Car, poses, overlay, distance_per_frame)
            }
            _ => None,
        }
    }

    /// The mover, when it has any poses.
    fn finish(
        kind: MoverKind,
        poses: Vec<(u8, Value)>,
        overlay: Option<Value>,
        distance_per_frame: f64,
    ) -> Option<Self> {
        (!poses.is_empty()).then_some(Self {
            kind,
            poses,
            overlay,
            flipped_shadow: None,
            distance_per_frame,
            keep_gun: 600.0,
            keep_aim: 100.0,
        })
    }

    /// How many directions the running-with-gun pictures have (`direction_count` of their first layer),
    /// 1 without that pose.
    pub fn gun_directions(&self) -> u32 {
        let Some((_, v)) = self.poses.iter().find(|(p, _)| *p == pose::RUNNING_GUN) else { return 1 };
        (num(first_layer(v), "direction_count").unwrap_or(1.0) as u32).max(1)
    }

    /// Appends the layers of pose `sel.pose` to `out`, then the overlay (if any). A pose that's
    /// missing falls back as `pose_value` says. Returns false when the pose didn't resolve.
    pub fn resolve(&self, sel: Selector, out: &mut Vec<Layer>) -> bool {
        let Some(value) = self.pose_value(sel.pose) else { return false };
        let start = out.len();
        if !graphics::resolve(value, sel, out) {
            return false;
        }
        if sel.pose == pose::RUNNING_GUN_MIRRORED {
            out[start..].iter_mut().for_each(|l| l.mirrored = true);
            // The mirrored pose has no shadows of its own: its shadow is the flipped one, drawn as it is.
            if let Some(shadow) = &self.flipped_shadow {
                graphics::resolve(shadow, sel, out);
            }
        }
        if let Some(overlay) = &self.overlay {
            graphics::resolve(overlay, sel, out);
        }
        true
    }

    /// The running pose's frame count (`frame_count` of its first layer), 0 without a running pose.
    pub fn running_frames(&self) -> u32 {
        let Some((_, v)) = self.poses.iter().find(|(p, _)| *p == pose::RUNNING) else { return 0 };
        num(first_layer(v), "frame_count").unwrap_or(1.0) as u32
    }

    /// Whether the mover has pose `pose` itself (no fallback).
    pub fn has(&self, pose: u8) -> bool {
        self.poses.iter().any(|(p, _)| *p == pose)
    }

    /// The data for `pose`, else for the nearest plain pose: standing poses (idle with a gun,
    /// mining, attacking) fall back to idle, then running; moving ones to running, then idle. Pose 0
    /// (the main picture) is the caller's to draw (`EntityGraphics::resolve` doesn't come here for it).
    fn pose_value(&self, pose: u8) -> Option<&Value> {
        let order = match pose {
            pose::IDLE | pose::IDLE_GUN | pose::MINING | pose::ATTACK => [pose, pose::IDLE, pose::RUNNING],
            _ => [pose, pose::RUNNING, pose::IDLE],
        };
        order.iter().find_map(|p| self.poses.iter().find(|(q, _)| q == p).map(|(_, v)| v))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn leaf(name: &str) -> Value {
        json!({"filename": name, "width": 10, "height": 10, "direction_count": 8, "frame_count": 4})
    }

    /// The layers `v` resolves to for `sel`, as text (layers don't compare).
    fn layers_of(v: &Value, sel: Selector) -> Vec<String> {
        let mut out = Vec::new();
        graphics::resolve(v, sel, &mut out);
        out.iter().map(|l| format!("{l:?}")).collect()
    }

    fn mover_layers(m: &MoverAnims, sel: Selector) -> Vec<String> {
        let mut out = Vec::new();
        assert!(m.resolve(sel, &mut out));
        out.iter().map(|l| format!("{l:?}")).collect()
    }

    #[test]
    fn character_has_its_poses_and_walks_by_its_distance() {
        let (i, r, m) = (leaf("i.png"), leaf("r.png"), leaf("m.png"));
        let proto = json!({"type":"character","distance_per_frame":0.13,"animations":[{"idle":i,"running":r,"mining_with_tool":m}]});
        let anims = MoverAnims::from_prototype(&proto).expect("character");
        assert_eq!(anims.kind, MoverKind::Character);
        assert_eq!(anims.distance_per_frame, 0.13);
        assert!(anims.has(pose::RUNNING));
        assert!(!anims.has(pose::IDLE_GUN));

        let east = Selector { pose: pose::RUNNING, orientation: Some(16384), ..Default::default() };
        let plain = Selector { orientation: Some(16384), ..Default::default() };
        assert!(!layers_of(&r, plain).is_empty());
        assert_eq!(mover_layers(&anims, east), layers_of(&r, plain));
        // Idle with a gun isn't there: it falls back to idle; running with a gun to running.
        let gun = Selector { pose: pose::IDLE_GUN, orientation: Some(16384), ..Default::default() };
        assert_eq!(mover_layers(&anims, gun), layers_of(&i, plain));
        let gun_run = Selector { pose: pose::RUNNING_GUN, ..east };
        assert_eq!(mover_layers(&anims, gun_run), layers_of(&r, plain));
    }

    #[test]
    fn unit_attacks_and_idles_by_its_run_animation() {
        let (r, a) = (leaf("r.png"), leaf("a.png"));
        let proto =
            json!({"type":"unit","distance_per_frame":0.125,"run_animation":r,"attack_parameters":{"animation":a}});
        let anims = MoverAnims::from_prototype(&proto).expect("unit");
        assert_eq!(anims.kind, MoverKind::Unit);
        assert_eq!(anims.distance_per_frame, 0.125);
        let sel = |pose| Selector { pose, ..Default::default() };
        assert_eq!(mover_layers(&anims, sel(pose::ATTACK)), layers_of(&a, Selector::default()));
        assert_eq!(mover_layers(&anims, sel(pose::IDLE)), layers_of(&r, Selector::default()));
    }

    #[test]
    fn a_unit_run_with_an_animation_speed_takes_it_out_of_its_distance() {
        let run = json!({"layers": [{"filename":"r.png","width":10,"height":10,"direction_count":8,"frame_count":4,"animation_speed":0.5}]});
        let proto = json!({"type":"unit","distance_per_frame":0.125,"run_animation":run});
        let anims = MoverAnims::from_prototype(&proto).expect("unit");
        assert!((anims.distance_per_frame - 0.25).abs() < 1e-12);
    }

    #[test]
    fn car_turns_its_wheels_and_carries_its_turret() {
        let turret = leaf("t.png");
        let animation = json!({"layers": [{"filename":"b.png","width":10,"height":10,"direction_count":64,"frame_count":1,"animation_speed":8}]});
        let proto = json!({"type":"car","animation":animation,"turret_animation":turret});
        let anims = MoverAnims::from_prototype(&proto).expect("car");
        assert_eq!(anims.kind, MoverKind::Car);
        assert_eq!(anims.distance_per_frame, 0.125);

        let mut expected = layers_of(&animation, Selector::default());
        expected.extend(layers_of(&turret, Selector::default()));
        let sel = Selector { pose: pose::RUNNING, ..Default::default() };
        assert_eq!(mover_layers(&anims, sel), expected);
    }

    #[test]
    fn other_types_and_missing_poses_give_none() {
        let proto = json!({"type":"assembling-machine","animation":leaf("a.png")});
        assert!(MoverAnims::from_prototype(&proto).is_none());
        let empty = json!({"type":"character","animations":[{}]});
        assert!(MoverAnims::from_prototype(&empty).is_none());
    }

    #[test]
    fn resolve_fails_when_the_pose_data_has_no_picture() {
        let proto = json!({"type":"unit","run_animation":{}});
        let anims = MoverAnims::from_prototype(&proto).expect("unit");
        let mut out = Vec::new();
        assert!(!anims.resolve(Selector { pose: pose::ATTACK, ..Default::default() }, &mut out));
        assert!(out.is_empty());
    }

    #[test]
    fn entity_graphics_keep_the_main_picture_and_add_the_poses() {
        let (i, r) = (leaf("i.png"), leaf("r.png"));
        let proto = json!({"type":"character","animations":[{"idle":i,"running":r}]});
        let g = graphics::EntityGraphics::from_prototype(&proto).expect("character");
        assert!(g.mover.is_some());
        // The main picture is what it was before poses: the set's idle picture.
        let mut main = Vec::new();
        assert!(g.resolve(Selector::default(), &mut main));
        let before = layers_of(&proto["animations"], Selector::default());
        assert_eq!(main.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>(), before);
        let mut running = Vec::new();
        assert!(g.resolve(Selector { pose: pose::RUNNING, ..Default::default() }, &mut running));
        assert_eq!(running.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>(), layers_of(&r, Selector::default()));
    }
}

#[cfg(test)]
mod running_frames_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn running_frames_come_from_the_first_layer() {
        let proto = json!({"type": "character", "animations": [{
            "running": {"layers": [{"filename": "a.png", "width": 4, "height": 4, "frame_count": 22}]},
            "idle": {"layers": [{"filename": "a.png", "width": 4, "height": 4, "frame_count": 1}]}}]});
        assert_eq!(MoverAnims::from_prototype(&proto).unwrap().running_frames(), 22);
        let idle_only = json!({"type": "character", "animations": [{
            "idle": {"layers": [{"filename": "a.png", "width": 4, "height": 4}]}}]});
        assert_eq!(MoverAnims::from_prototype(&idle_only).unwrap().running_frames(), 0);
    }
}

#[cfg(test)]
mod leg_and_gun_tests {
    use serde_json::json;

    use super::*;

    /// A character whose running pictures run at `speed` (no `animation_speed` when None).
    fn running(speed: Option<f64>) -> Value {
        let mut layer = json!({"filename": "r.png", "width": 4, "height": 4, "frame_count": 22});
        if let Some(s) = speed {
            layer["animation_speed"] = json!(s);
        }
        json!({"layers": [layer]})
    }

    #[test]
    fn legs_take_the_running_animation_speed_into_account() {
        let proto = json!({"type": "character", "distance_per_frame": 0.13, "animations": [{
            "running": running(Some(0.6))}]});
        let anims = MoverAnims::from_prototype(&proto).unwrap();
        // 0.15 tiles a tick is 0.69 frames a tick, not the 1.15 the bare distance would give.
        assert!((0.15 / anims.distance_per_frame - 0.69).abs() < 0.01);
        let bare = json!({"type": "character", "distance_per_frame": 0.13, "animations": [{
            "running": running(None)}]});
        assert_eq!(MoverAnims::from_prototype(&bare).unwrap().distance_per_frame, 0.13);
    }

    #[test]
    fn keep_times_come_from_the_character_or_their_defaults() {
        let proto = json!({"type": "character", "animations": [{"idle": {}}],
            "ticks_to_keep_gun": 300, "ticks_to_keep_aiming_direction": 50});
        let anims = MoverAnims::from_prototype(&proto).unwrap();
        assert_eq!((anims.keep_gun, anims.keep_aim), (300.0, 50.0));
        let plain = json!({"type": "character", "animations": [{"idle": {}}]});
        let anims = MoverAnims::from_prototype(&plain).unwrap();
        assert_eq!((anims.keep_gun, anims.keep_aim), (600.0, 100.0));
    }

    #[test]
    fn gun_directions_are_those_of_the_running_gun_pictures() {
        let gun = json!({"layers": [{"filename": "g.png", "width": 4, "height": 4, "direction_count": 18}]});
        let proto = json!({"type": "character", "animations": [{"running": running(None), "running_with_gun": gun}]});
        assert_eq!(MoverAnims::from_prototype(&proto).unwrap().gun_directions(), 18);
        let none = json!({"type": "character", "animations": [{"running": running(None)}]});
        assert_eq!(MoverAnims::from_prototype(&none).unwrap().gun_directions(), 1);
    }
}

#[cfg(test)]
mod gun_row_tests {
    use serde_json::json;

    use super::*;
    use crate::graphics::LayerKind;

    /// (row, mirrored, backwards) of a walk with a gun.
    fn row(aim: u8, walk: u8) -> (u32, bool, bool) {
        let r = running_gun_row(aim, walk);
        (r.row, r.mirrored, r.backwards)
    }

    #[test]
    fn six_entries_by_hand() {
        assert_eq!(row(0, 0), (0, false, false), "north, walking north");
        assert_eq!(row(1, 6), (6, false, true), "north-east, walking west: backwards");
        assert_eq!(row(2, 3), (10, false, false), "east, walking south-east");
        assert_eq!(row(3, 0), (14, false, true), "south-east, walking north: backwards");
        assert_eq!(row(4, 1), (16, true, true), "south, walking north-east: mirrored and backwards");
        assert_eq!(row(6, 2), (9, true, true), "west, walking east: mirrored and backwards");
    }

    #[test]
    fn every_entry_is_one_of_the_eighteen_rows() {
        for aim in 0..8 {
            for walk in 0..8 {
                assert!(running_gun_row(aim, walk).row < 18, "aim {aim} walk {walk}");
            }
        }
    }

    #[test]
    fn the_west_is_the_east_turned_round() {
        // Mirroring the aim and the walk gives the same row and direction, the other way round, except
        // for the north and the south (which mirror onto themselves).
        let mirror = |d: u8| (8 - d) % 8;
        for aim in (0..8).filter(|a| *a != 0 && *a != 4) {
            for walk in 0..8 {
                let a = running_gun_row(aim, walk);
                let b = running_gun_row(mirror(aim), mirror(walk));
                assert_eq!((a.row, a.backwards), (b.row, b.backwards), "aim {aim} walk {walk}");
                assert_ne!(a.mirrored, b.mirrored, "aim {aim} walk {walk}");
            }
        }
    }

    #[test]
    fn an_orientation_resolves_back_to_its_row() {
        // An eighteen-direction picture: each direction one 4-pixel cell along a line.
        let v = json!({"filename": "g.png", "width": 4, "height": 4, "direction_count": 18});
        for row in 0..18u32 {
            // The look's orientation for the row: row / 18 turns, in 1/65536 turns as `mover_look` makes it.
            let code = (((row as f64 / 18.0 * 256.0).round() as u32 % 256) << 8) as u16;
            let mut out = Vec::new();
            graphics::resolve(&v, Selector { orientation: Some(code), ..Default::default() }, &mut out);
            assert_eq!(out[0].rect.x, row * 4, "row {row}");
        }
    }

    #[test]
    fn the_mirrored_pose_turns_the_layers_and_keeps_the_flipped_shadow() {
        let run = json!({"layers": [
            {"filename": "body.png", "width": 4, "height": 4, "direction_count": 18, "shift": [0.5, -0.25]},
            {"filename": "body-shadow.png", "width": 4, "height": 4, "direction_count": 18,
             "draw_as_shadow": true, "shift": [0.9, 0]}]});
        let flipped = json!({"layers": [
            {"filename": "flip.png", "width": 4, "height": 4, "direction_count": 18,
             "draw_as_shadow": true, "shift": [0.8, 0]}]});
        let proto = json!({"type": "character", "animations": [{
            "running_with_gun": run, "flipped_shadow_running_with_gun": flipped}]});
        let anims = MoverAnims::from_prototype(&proto).expect("character");
        assert!(anims.has(pose::RUNNING_GUN_MIRRORED));
        let sel = Selector { pose: pose::RUNNING_GUN_MIRRORED, orientation: Some(0), ..Default::default() };
        let mut out = Vec::new();
        assert!(anims.resolve(sel, &mut out));
        assert_eq!(out.len(), 2, "the body, then the flipped shadow");
        assert_eq!(&*out[0].rect.file, "body.png");
        assert!(out[0].mirrored);
        assert_eq!(out[0].shift, [-0.5, -0.25]);
        assert_eq!(&*out[1].rect.file, "flip.png");
        assert_eq!(out[1].kind, LayerKind::Shadow);
        assert!(!out[1].mirrored);
        assert_eq!(out[1].shift, [0.8, 0.0]);
    }

    #[test]
    fn the_running_gun_pose_is_never_mirrored() {
        let run = json!({"layers": [{"filename": "body.png", "width": 4, "height": 4, "direction_count": 18}]});
        let proto = json!({"type": "character", "animations": [{"running_with_gun": run}]});
        let anims = MoverAnims::from_prototype(&proto).expect("character");
        let mut out = Vec::new();
        assert!(
            anims.resolve(Selector { pose: pose::RUNNING_GUN, orientation: Some(0), ..Default::default() }, &mut out)
        );
        assert!(out.iter().all(|l| !l.mirrored));
    }
}
