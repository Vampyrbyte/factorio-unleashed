//! Which prototypes use electricity, and how far each electric pole's power reaches, from the
//! prototype dump. Found by the data (a pole's `supply_area_distance`, an entity's
//! `energy_source.type`), so mods work as vanilla does.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::graphics::{Layer, single_layer};

/// The electric pole and electric entity facts the client needs for the secondary highlights.
#[derive(Debug, Clone, Default)]
pub struct PowerDb {
    /// Electric poles by prototype name: how far their power reaches from their centre (tiles,
    /// `supply_area_distance`, > 0 only).
    pub supply: HashMap<String, f64>,
    /// Prototype names whose `energy_source.type` is "electric".
    pub electric: HashSet<String>,
    /// Poles by name: how far their copper wires reach (`maximum_wire_distance`, > 0 only).
    pub wire_reach: HashMap<String, f64>,
    /// Poles by name: the supply area's picture (`radius_visualisation_picture`).
    pub radius_picture: HashMap<String, Layer>,
}

impl PowerDb {
    /// Reads every prototype in the dump. A dump that isn't an object gives the default.
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let Some(types) = dump.as_object() else { return db };
        for protos in types.values().filter_map(Value::as_object) {
            for (name, proto) in protos {
                if let Some(d) = proto.get("supply_area_distance").and_then(Value::as_f64)
                    && d > 0.0
                {
                    db.supply.insert(name.clone(), d);
                }
                if let Some(d) = proto.get("maximum_wire_distance").and_then(Value::as_f64)
                    && d > 0.0
                {
                    db.wire_reach.insert(name.clone(), d);
                }
                if let Some(l) = proto.get("radius_visualisation_picture").and_then(single_layer) {
                    db.radius_picture.insert(name.clone(), l);
                }
                if proto.get("energy_source").and_then(|e| e.get("type")).and_then(Value::as_str) == Some("electric") {
                    db.electric.insert(name.clone());
                }
            }
        }
        db
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_pole_reach_and_electric_entities() {
        let dump = json!({
            "electric-pole": {"small-electric-pole": {"supply_area_distance": 2.5}},
            "inserter": {
                "inserter": {"energy_source": {"type": "electric"}},
                "burner-inserter": {"energy_source": {"type": "burner"}},
            },
        });
        let db = PowerDb::from_dump(&dump);
        assert_eq!(db.supply.len(), 1);
        assert_eq!(db.supply.get("small-electric-pole"), Some(&2.5));
        assert_eq!(db.electric, HashSet::from(["inserter".to_string()]));
    }

    #[test]
    fn reads_wire_reach_and_the_radius_picture_of_poles() {
        let pic = json!({"filename": "__core__/graphics/radius.png", "width": 12, "height": 12, "scale": 0.5});
        let dump = json!({"electric-pole": {"small-electric-pole": {
            "maximum_wire_distance": 7.5,
            "radius_visualisation_picture": pic,
        }, "bare": {"maximum_wire_distance": 0}}});
        let db = PowerDb::from_dump(&dump);
        assert_eq!(db.wire_reach.get("small-electric-pole"), Some(&7.5));
        assert!(!db.wire_reach.contains_key("bare"));
        let radius = &db.radius_picture["small-electric-pole"];
        assert_eq!(radius.size_tiles(), [0.1875, 0.1875]);
        assert!(!db.radius_picture.contains_key("bare"));
    }

    #[test]
    fn ignores_zero_reach_and_a_non_object_dump() {
        let dump = json!({"electric-pole": {"x": {"supply_area_distance": 0}}});
        assert!(PowerDb::from_dump(&dump).supply.is_empty());
        assert!(PowerDb::from_dump(&json!([1, 2])).electric.is_empty());
    }
}
