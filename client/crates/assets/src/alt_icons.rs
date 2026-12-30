//! Alt mode's icon settings per entity prototype, from the data dump: where a building's own icons are drawn
//! (`icon_draw_specification`), whether a recipe's icon has its dark background, and whether a beacon's modules
//! are drawn by the beacon itself (`graphics_set.module_icons_suppressed`). Each field a prototype leaves out has
//! the game's default.

use std::collections::HashMap;

use serde_json::Value;

/// Alt mode's icon settings of one entity prototype.
#[derive(Debug, Clone, PartialEq)]
pub struct AltIcons {
    /// Where the building's own icons are, in tiles from its centre (y south): `icon_draw_specification.shift`.
    pub shift: [f64; 2],
    /// The side of one icon, in tiles: `icon_draw_specification.scale`.
    pub scale: f64,
    /// The side of each of several icons, as a factor of `scale`: `icon_draw_specification.scale_for_many`.
    pub scale_for_many: f64,
    /// Whether the building shows its recipe's icon at all: `show_recipe_icon`.
    pub show_recipe_icon: bool,
    /// Whether a recipe's icon has its dark background: `draw_entity_info_icon_background`.
    pub draw_background: bool,
    /// Whether a beacon's own graphics leave its modules' icons out: `graphics_set.module_icons_suppressed`.
    pub module_icons_suppressed: bool,
}

impl AltIcons {
    /// The settings a prototype with none of the fields has.
    pub const DEFAULT: AltIcons = AltIcons {
        shift: [0.0, 0.0],
        scale: 1.0,
        scale_for_many: 1.0,
        show_recipe_icon: true,
        draw_background: true,
        module_icons_suppressed: false,
    };
}

impl Default for AltIcons {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Alt mode's icon settings of every entity prototype that has one of the fields, by prototype name.
#[derive(Debug, Default)]
pub struct AltIconsDb {
    by_name: HashMap<String, AltIcons>,
}

impl AltIconsDb {
    /// Reads every prototype of the dump that has one of the fields. Each prototype's settings are its own; a
    /// prototype with none of them is not in the table.
    pub fn from_dump(dump: &Value) -> Self {
        let mut by_name = HashMap::new();
        for protos in dump.as_object().into_iter().flat_map(|types| types.values()) {
            let Some(protos) = protos.as_object() else { continue };
            for (name, proto) in protos {
                if let Some(icons) = icons_of(proto) {
                    by_name.insert(name.clone(), icons);
                }
            }
        }
        Self { by_name }
    }

    /// The settings of the entity prototype `name`, the defaults when it has none.
    pub fn get(&self, name: &str) -> &AltIcons {
        self.by_name.get(name).unwrap_or(&AltIcons::DEFAULT)
    }
}

/// A prototype's icon settings, or None when it has none of the fields.
fn icons_of(proto: &Value) -> Option<AltIcons> {
    let spec = proto.get("icon_draw_specification");
    let suppressed = proto.get("graphics_set").and_then(|g| g.get("module_icons_suppressed"));
    let has_any = spec.is_some()
        || proto.get("show_recipe_icon").is_some()
        || proto.get("draw_entity_info_icon_background").is_some()
        || suppressed.is_some();
    if !has_any {
        return None;
    }
    let defaults = AltIcons::DEFAULT;
    Some(AltIcons {
        shift: spec.and_then(|s| s.get("shift")).and_then(pair).unwrap_or(defaults.shift),
        scale: spec.and_then(|s| s.get("scale")).and_then(Value::as_f64).unwrap_or(defaults.scale),
        scale_for_many: spec
            .and_then(|s| s.get("scale_for_many"))
            .and_then(Value::as_f64)
            .unwrap_or(defaults.scale_for_many),
        show_recipe_icon: proto.get("show_recipe_icon").and_then(Value::as_bool).unwrap_or(defaults.show_recipe_icon),
        draw_background: proto
            .get("draw_entity_info_icon_background")
            .and_then(Value::as_bool)
            .unwrap_or(defaults.draw_background),
        module_icons_suppressed: suppressed.and_then(Value::as_bool).unwrap_or(defaults.module_icons_suppressed),
    })
}

/// A position as the dump writes it: `[x, y]`, or `{x, y}`.
fn pair(v: &Value) -> Option<[f64; 2]> {
    match v {
        Value::Array(a) if a.len() == 2 => Some([a[0].as_f64()?, a[1].as_f64()?]),
        Value::Object(o) => Some([o.get("x")?.as_f64()?, o.get("y")?.as_f64()?]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn dump() -> Value {
        json!({
            "assembling-machine": {
                "crafter": {
                    "name": "crafter",
                    "icon_draw_specification": {"shift": [0, 0.5], "scale": 0.8, "scale_for_many": 0.6}
                },
                "bare": {"name": "bare", "collision_box": [[-1, -1], [1, 1]]}
            },
            "rocket-silo": {
                "silo": {"name": "silo", "show_recipe_icon": false}
            },
            "beacon": {
                "beacon": {
                    "name": "beacon",
                    "graphics_set": {"module_icons_suppressed": true},
                    "icon_draw_specification": {"shift": {"x": -0.5, "y": 0}}
                }
            },
            "container": {
                "box": {"name": "box", "draw_entity_info_icon_background": false}
            }
        })
    }

    #[test]
    fn a_prototype_reads_its_own_icon_placement_and_the_rest_are_defaults() {
        let db = AltIconsDb::from_dump(&dump());
        let crafter = db.get("crafter");
        assert_eq!(crafter.shift, [0.0, 0.5]);
        assert_eq!(crafter.scale, 0.8);
        assert_eq!(crafter.scale_for_many, 0.6);
        assert!(crafter.show_recipe_icon && crafter.draw_background && !crafter.module_icons_suppressed);
        assert_eq!(db.get("nothing-here"), &AltIcons::DEFAULT, "a name the dump lacks has the defaults");
        assert_eq!(db.get("bare"), &AltIcons::DEFAULT, "a prototype with none of the fields is not in the table");
    }

    #[test]
    fn a_rocket_silo_has_no_recipe_icon() {
        let db = AltIconsDb::from_dump(&dump());
        assert!(!db.get("silo").show_recipe_icon);
        assert_eq!(db.get("silo").scale, 1.0, "the rest is the default");
    }

    #[test]
    fn a_beacon_suppresses_its_module_icons_and_its_shift_may_be_a_pair_of_names() {
        let db = AltIconsDb::from_dump(&dump());
        let beacon = db.get("beacon");
        assert!(beacon.module_icons_suppressed);
        assert_eq!(beacon.shift, [-0.5, 0.0]);
    }

    #[test]
    fn a_container_without_a_background_has_none() {
        let db = AltIconsDb::from_dump(&dump());
        assert!(!db.get("box").draw_background);
        assert_eq!(db.get("box").shift, [0.0, 0.0]);
    }

    #[test]
    fn a_missing_dump_gives_no_settings() {
        let db = AltIconsDb::from_dump(&json!(null));
        assert_eq!(db.get("crafter"), &AltIcons::DEFAULT);
    }
}
