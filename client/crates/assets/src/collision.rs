//! Collision data from the prototype dump: the character's running speed and collision box, which
//! entity prototypes and tiles block it, and the tiles' walking speed modifiers.
//!
//! A prototype's collision layers are its own `collision_mask`, else its type's default from
//! `utility-constants`. The character's layers are those of the prototype named `character` (or the
//! type's default); everything else is found by type and layer, so mods work as vanilla does.
//! Gates are left out (they open for a character walking up to them). Cliffs are left out of `blocking`
//! too: their boxes depend on the cliff's orientation, so each orientation's box is read into `cliffs`
//! (see `cliff_boxes`). Moving things (units, vehicles) are in `blocking` too, but come to the client
//! as movers, not as the static entities collision is checked against.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::graphics::num;

/// A box relative to the entity's position, tiles: [[x1, y1], [x2, y2]].
pub type BoxTiles = [[f64; 2]; 2];

/// The box a character uses when the dump gives none.
const DEFAULT_BOX: BoxTiles = [[-0.2, -0.2], [0.2, 0.2]];

/// The walking speed a character uses when the dump gives none, in tiles per tick.
const DEFAULT_RUNNING_SPEED: f64 = 0.15;

/// A character prototype's motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterMotion {
    /// Running speed, in tiles per tick, before any multipliers.
    pub running_speed: f64,
    /// The character's collision box, relative to its position.
    pub collision_box: BoxTiles,
}

/// A cliff orientation's collision box, relative to the cliff's position: turned about its own centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CliffBox {
    /// The box's centre, in tiles from the cliff's position.
    pub centre: [f64; 2],
    /// Half its width and height, in tiles.
    pub half: [f64; 2],
    /// Clockwise, in turns.
    pub turn: f64,
}

/// What blocks a character and how fast it walks on tiles, read from the dump.
#[derive(Debug, Clone, Default)]
pub struct CollisionDb {
    /// Character prototypes, by name.
    pub characters: HashMap<String, CharacterMotion>,
    /// Entity prototypes that block a character, by name: their north-facing collision box.
    pub blocking: HashMap<String, BoxTiles>,
    /// Cliff prototypes that block a character, by name, then by orientation name (see `cliff_boxes`).
    pub cliffs: HashMap<String, HashMap<String, CliffBox>>,
    /// Tiles a character can't walk on, by name.
    pub blocking_tiles: HashSet<String>,
    /// Tiles' walking speed modifiers other than 1, by name.
    pub tile_speed: HashMap<String, f64>,
}

/// A cliff prototype's boxes by orientation name, from `orientations.<name>.collision_bounding_box`
/// (`[[x1, y1], [x2, y2], turn]`, the turn in turns, 0 when missing). Orientations without a box, or with
/// zero width or height, are left out.
pub fn cliff_boxes(proto: &Value) -> HashMap<String, CliffBox> {
    let point = |p: &Value| -> Option<[f64; 2]> {
        let p = p.as_array()?;
        Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])
    };
    let mut out = HashMap::new();
    let Some(orientations) = proto.get("orientations").and_then(Value::as_object) else { return out };
    for (name, orientation) in orientations {
        let Some(b) = orientation.get("collision_bounding_box").and_then(Value::as_array) else { continue };
        let (Some(a), Some(c)) = (b.first().and_then(point), b.get(1).and_then(point)) else { continue };
        let half = [((c[0] - a[0]) / 2.0).abs(), ((c[1] - a[1]) / 2.0).abs()];
        if half[0] == 0.0 || half[1] == 0.0 {
            continue;
        }
        let centre = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0];
        let turn = b.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        out.insert(name.clone(), CliffBox { centre, half, turn });
    }
    out
}

/// The names of the collision layers a mask turns on (`layers` entries that are `true`).
pub(crate) fn layers(mask: &Value) -> HashSet<String> {
    mask.get("layers")
        .and_then(Value::as_object)
        .map(|l| l.iter().filter(|(_, on)| on.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect())
        .unwrap_or_default()
}

/// A prototype's collision mask object: its own `collision_mask`, else its type's default from
/// `utility-constants`. None when it has neither.
pub(crate) fn mask_value<'a>(dump: &'a Value, type_name: &str, proto: &'a Value) -> Option<&'a Value> {
    if let Some(mask) = proto.get("collision_mask") {
        return Some(mask);
    }
    dump.get("utility-constants")?.get("default")?.get("default_collision_masks")?.get(type_name)
}

/// The collision layers of a prototype of `type_name`: its own mask, else its type's default.
fn entity_mask(dump: &Value, type_name: &str, proto: &Value) -> HashSet<String> {
    mask_value(dump, type_name, proto).map(layers).unwrap_or_default()
}

/// A `[[x1, y1], [x2, y2]]` box from the dump. None when the value isn't one.
pub(crate) fn box_of(v: &Value) -> Option<BoxTiles> {
    let point = |p: &Value| -> Option<[f64; 2]> {
        let p = p.as_array()?;
        Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])
    };
    let corners = v.as_array()?;
    if corners.len() != 2 {
        return None;
    }
    Some([point(&corners[0])?, point(&corners[1])?])
}

impl CollisionDb {
    /// Reads the characters, the blocking entity prototypes, the blocking tiles and the tiles'
    /// walking speed modifiers from the data dump.
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let character = dump.get("character").and_then(|c| c.get("character")).unwrap_or(&Value::Null);
        let character_layers = entity_mask(dump, "character", character);

        if let Some(chars) = dump.get("character").and_then(Value::as_object) {
            for (name, proto) in chars {
                let motion = CharacterMotion {
                    running_speed: num(proto, "running_speed").unwrap_or(DEFAULT_RUNNING_SPEED),
                    collision_box: proto.get("collision_box").and_then(box_of).unwrap_or(DEFAULT_BOX),
                };
                db.characters.insert(name.clone(), motion);
            }
        }

        let Some(types) = dump.as_object() else { return db };
        for (type_name, protos) in types {
            // Cliffs' boxes depend on their orientation (read below).
            if matches!(type_name.as_str(), "character" | "cliff" | "gate" | "tile") {
                continue;
            }
            let Some(protos) = protos.as_object() else { continue };
            for (name, proto) in protos {
                let Some(b) = proto.get("collision_box").and_then(box_of) else { continue };
                if b[1][0] - b[0][0] == 0.0 || b[1][1] - b[0][1] == 0.0 {
                    continue;
                }
                if !entity_mask(dump, type_name, proto).is_disjoint(&character_layers) {
                    db.blocking.insert(name.clone(), b);
                }
            }
        }

        if let Some(cliffs) = types.get("cliff").and_then(Value::as_object) {
            for (name, proto) in cliffs {
                if !entity_mask(dump, "cliff", proto).is_disjoint(&character_layers) {
                    db.cliffs.insert(name.clone(), cliff_boxes(proto));
                }
            }
        }

        if let Some(tiles) = types.get("tile").and_then(Value::as_object) {
            for (name, proto) in tiles {
                let mask = proto.get("collision_mask").map(layers).unwrap_or_default();
                if !mask.is_disjoint(&character_layers) {
                    db.blocking_tiles.insert(name.clone());
                }
                if let Some(m) = num(proto, "walking_speed_modifier")
                    && m != 1.0
                {
                    db.tile_speed.insert(name.clone(), m);
                }
            }
        }
        db
    }

    /// The collision box of a blocking entity turned to 16-way direction `dir`. Only the
    /// quarter it faces matters: north, east, south or west.
    pub fn turned(b: BoxTiles, dir: u8) -> BoxTiles {
        let quarters = ((dir as u32 + 2) % 16) / 4;
        let mut b = b;
        for _ in 0..quarters {
            let [[x1, y1], [x2, y2]] = b;
            b = [[-y2, x1], [-y1, x2]];
        }
        b
    }

    /// The tile's walking speed modifier (1 when not listed).
    pub fn tile_speed(&self, tile: &str) -> f64 {
        self.tile_speed.get(tile).copied().unwrap_or(1.0)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A small dump: a character, default masks for a few types, and some entities and tiles.
    fn fixture() -> Value {
        json!({
            "utility-constants": {"default": {"default_collision_masks": {
                "character": {"layers": {"player": true, "train": true, "is_object": true}},
                "container": {"layers": {"object": true, "player": true}},
                "transport-belt": {"layers": {"floor": true, "transport_belt": true}},
                "resource": {"layers": {"resource": true}}
            }}},
            "character": {"character": {
                "running_speed": 0.15,
                "collision_box": [[-0.2, -0.2], [0.2, 0.2]]
            }},
            "container": {"wooden-chest": {"collision_box": [[-0.35, -0.35], [0.35, 0.35]]}},
            "transport-belt": {"transport-belt": {"collision_box": [[-0.4, -0.4], [0.4, 0.4]]}},
            "resource": {"iron-ore": {"collision_box": [[-0.1, -0.1], [0.1, 0.1]]}},
            "simple-entity": {"rock": {
                "collision_mask": {"layers": {"player": true}},
                "collision_box": [[-1.5, -1.1], [1.5, 1.1]]
            }},
            "cliff": {"cliff": {"collision_box": [[-1.0, -1.0], [1.0, 1.0]]}},
            "tile": {
                "water": {"collision_mask": {"layers": {"player": true, "water_tile": true}}},
                "grass-1": {"collision_mask": {"layers": {"ground_tile": true}}},
                "concrete": {
                    "collision_mask": {"layers": {"ground_tile": true}},
                    "walking_speed_modifier": 1.4
                }
            }
        })
    }

    #[test]
    fn blocking_entities_are_the_ones_sharing_a_layer() {
        let db = CollisionDb::from_dump(&fixture());
        let mut names: Vec<&str> = db.blocking.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["rock", "wooden-chest"]);
        assert_eq!(db.blocking["rock"], [[-1.5, -1.1], [1.5, 1.1]]);
    }

    #[test]
    fn blocking_tiles_and_speeds() {
        let db = CollisionDb::from_dump(&fixture());
        assert_eq!(db.blocking_tiles, HashSet::from(["water".to_string()]));
        assert_eq!(db.tile_speed("concrete"), 1.4);
        assert_eq!(db.tile_speed("grass-1"), 1.0);
    }

    #[test]
    fn character_motion() {
        let db = CollisionDb::from_dump(&fixture());
        assert_eq!(
            db.characters["character"],
            CharacterMotion { running_speed: 0.15, collision_box: [[-0.2, -0.2], [0.2, 0.2]] }
        );
    }

    #[test]
    fn zero_sized_boxes_do_not_block() {
        let mut dump = fixture();
        dump["container"]["flat"] = json!({"collision_box": [[-0.5, 0.0], [0.5, 0.0]]});
        let db = CollisionDb::from_dump(&dump);
        assert!(!db.blocking.contains_key("flat"));
    }

    #[test]
    fn cliff_boxes_read_centre_half_size_and_turn() {
        let proto = json!({"orientations": {
            "east_to_south": {"collision_bounding_box": [[-0.2, -0.4], [1.7, 2.9], 0.125]},
            "west_to_east": {"collision_bounding_box": [[-2.0, -0.5], [2.0, 0.5]]},
            "flat": {"collision_bounding_box": [[-2.0, 0.0], [2.0, 0.0]]},
            "no_box": {"pictures": []},
        }});
        let boxes = cliff_boxes(&proto);
        assert_eq!(boxes.len(), 2, "a zero-height box and one without a box are left out");
        let east = boxes["east_to_south"];
        assert!((east.centre[0] - 0.75).abs() < 1e-9 && (east.centre[1] - 1.25).abs() < 1e-9);
        assert!((east.half[0] - 0.95).abs() < 1e-9 && (east.half[1] - 1.65).abs() < 1e-9);
        assert_eq!(east.turn, 0.125);
        assert_eq!(boxes["west_to_east"], CliffBox { centre: [0.0, 0.0], half: [2.0, 0.5], turn: 0.0 });
    }

    #[test]
    fn only_cliffs_that_collide_with_the_character_are_read() {
        let mut dump = fixture();
        dump["cliff"] = json!({
            "cliff": {"collision_mask": {"layers": {"player": true}}, "orientations": {
                "west_to_east": {"collision_bounding_box": [[-2.0, -0.5], [2.0, 0.5]]},
            }},
            "flat-cliff": {"collision_mask": {"layers": {"ground_tile": true}}, "orientations": {
                "west_to_east": {"collision_bounding_box": [[-2.0, -0.5], [2.0, 0.5]]},
            }},
        });
        let db = CollisionDb::from_dump(&dump);
        assert_eq!(db.cliffs.keys().collect::<Vec<_>>(), ["cliff"]);
        assert_eq!(db.cliffs["cliff"]["west_to_east"].half, [2.0, 0.5]);
        assert!(!db.blocking.contains_key("cliff"), "cliffs are not in the static blocking boxes");
    }

    #[test]
    fn turning_a_box() {
        let rock = [[-1.5, -1.1], [1.5, 1.1]];
        assert_eq!(CollisionDb::turned(rock, 4), [[-1.1, -1.5], [1.1, 1.5]]);
        assert_eq!(CollisionDb::turned(rock, 8), rock);
        assert_eq!(CollisionDb::turned([[-1.0, -2.0], [0.0, 1.0]], 4), [[-1.0, -1.0], [2.0, 0.0]]);
        assert_eq!(CollisionDb::turned(rock, 0), rock);
    }

    #[test]
    fn layers_keep_only_true_entries() {
        let mask = json!({"layers": {"player": true, "water_tile": false}});
        assert_eq!(layers(&mask), HashSet::from(["player".to_string()]));
        assert!(layers(&json!({})).is_empty());
    }

    #[test]
    fn turned_takes_the_nearest_quarter_for_all_16_directions() {
        let b = [[-1.0, -2.0], [0.0, 1.0]];
        let quarters = [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 0, 0];
        for (dir, q) in quarters.into_iter().enumerate() {
            let mut want = b;
            for _ in 0..q {
                want = [[-want[1][1], want[0][0]], [-want[0][1], want[1][0]]];
            }
            assert_eq!(CollisionDb::turned(b, dir as u8), want, "dir {dir}");
        }
    }
}
