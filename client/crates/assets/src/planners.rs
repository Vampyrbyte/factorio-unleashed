//! The lists of the planners' windows, read from the dump: the entities and tiles a deconstruction planner's filters
//! can take, and what an upgrade planner can change to. Which entities go together when upgraded is worked out from
//! their prototypes (their group, collision box and mask), so that the lists agree with the game's for any mod.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use crate::collision::{box_of, layers, mask_value};
use crate::graphics::Layer;
use crate::gui::{ItemPlace, icon_layers, item_place, place_in, placing_items, signal_key, signal_parts, target_place};

/// The types that are never entities in the lists: resources, robots, and the tile and asteroid chunk types.
const NOT_ENTITIES: [&str; 5] = ["resource", "logistic-robot", "construction-robot", "tile", "asteroid-chunk"];

/// The types that are entities even without a `minable`.
const MINABLE_FREE: [&str; 2] = ["cliff", "entity-ghost"];

/// The types whose entities go together only with one of their own type, as well as with the same group, box and mask.
const TYPED_GROUPS: [&str; 5] = ["transport-belt", "underground-belt", "splitter", "loader", "loader-1x1"];

/// The lists of the planner windows. Entities and tiles are named by their bare names; the upgrade entries are named by
/// their [`signal_key`] (`entity/...` or `item/...`), as the picker's signals are.
#[derive(Debug, Clone, Default)]
pub struct PlannerDb {
    /// The entities an entity filter can take, in the order of the dump. Each one has an icon and is not hidden. An
    /// entity with a `deconstruction_alternative` is left out: the alternative stands for it.
    pub entities: Vec<ItemPlace>,
    /// The tiles a tile filter can take: minable, not hidden, and laid by an item or by their own `placeable_by`.
    pub tiles: Vec<ItemPlace>,
    /// The icons by [`signal_key`]: those of the entities and tiles (`entity/...`, `tile/...`), the lists' own and also
    /// the hidden ones, the entities with a `deconstruction_alternative` and the tiles no item lays, because a planner
    /// may hold them already; and those of the modules (`item/...`), which the upgrade lists show.
    pub icons: HashMap<String, Vec<Layer>>,
    /// What an upgrade planner can place, sorted by key: the entities a player can place (keyed `entity/...`) and
    /// the modules (keyed `item/...`).
    pub upgrades: Vec<ItemPlace>,
    /// The class of each entity of `upgrades`, by its key: entities with the same number go together.
    class: HashMap<String, u32>,
}

impl PlannerDb {
    /// The lists from the dump. An entity or tile without a readable icon is left out of the lists.
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let placed = placing_items(dump);
        let placeable = placeable_names(dump);
        let laid = laid_tiles(dump);
        // Entities a player can place, by name, in name order so that the classes are numbered the same way each time.
        let mut placeable_entities: BTreeMap<&str, (&str, &Value)> = BTreeMap::new();
        for (type_name, name, proto) in all_prototypes(dump) {
            let candidate = entity_candidate(type_name, proto);
            let upgrade = proto.get("collision_box").is_some() && !hidden(proto) && placeable.contains(name);
            if !candidate && !upgrade {
                continue;
            }
            let Some(layers) = icon_layers(proto) else { continue };
            db.icons.insert(signal_key("entity", name), layers);
            if upgrade {
                placeable_entities.entry(name).or_insert((type_name, proto));
            }
            if candidate
                && !hidden(proto)
                && proto.get("deconstruction_alternative").is_none()
                && let Some(place) = target_place(name, proto, dump, placed.get(name).copied())
            {
                db.entities.push(place);
            }
        }
        let mut next = 0;
        let mut by_group: HashMap<String, u32> = HashMap::new();
        for (name, (type_name, proto)) in &placeable_entities {
            let Some(place) = target_place(name, proto, dump, placed.get(*name).copied()) else { continue };
            let key = signal_key("entity", name);
            let class = match class_key(dump, type_name, proto) {
                Some(group) => *by_group.entry(group).or_insert_with(|| fresh_class(&mut next)),
                None => fresh_class(&mut next),
            };
            db.class.insert(key.clone(), class);
            db.upgrades.push(ItemPlace { name: key, ..place });
        }
        for (name, proto) in dump.get("module").and_then(Value::as_object).into_iter().flatten() {
            let Some(layers) = icon_layers(proto) else { continue };
            db.icons.insert(signal_key("item", name), layers);
            if let Some(place) = item_place(name, proto, dump) {
                db.upgrades.push(ItemPlace { name: signal_key("item", name), ..place });
            }
        }
        db.upgrades.sort_by(|a, b| a.name.cmp(&b.name));
        for (name, proto) in dump.get("tile").and_then(Value::as_object).into_iter().flatten() {
            if !has_minable(proto) {
                continue;
            }
            // A tile has no icon of its own in the dump: the item that lays it shows its picture.
            let Some(layers) = icon_layers(proto).or_else(|| laying_item(dump, name, proto).and_then(icon_layers))
            else {
                continue;
            };
            db.icons.insert(signal_key("tile", name), layers);
            let laid_by_item = laid.contains(name.as_str()) || proto.get("placeable_by").is_some_and(|p| !p.is_null());
            if hidden(proto) || !laid_by_item {
                continue;
            }
            let subgroup = proto.get("subgroup").and_then(Value::as_str).unwrap_or("other");
            if let Some(place) = place_in(name, subgroup, proto, dump) {
                db.tiles.push(place);
            }
        }
        db
    }

    /// Whether an upgrade can go between `a` and `b`: two modules, or two entities of one class. An entity goes with
    /// itself. False for a key that isn't in `upgrades`.
    pub fn goes_with(&self, a: &str, b: &str) -> bool {
        if !self.lists(a) || !self.lists(b) {
            return false;
        }
        match (is_module(a), is_module(b)) {
            (true, true) => true,
            (false, false) => matches!((self.class.get(a), self.class.get(b)), (Some(x), Some(y)) if x == y),
            _ => false,
        }
    }

    /// The entries an upgrade side can offer, in the order of `upgrades`. With no `other` (the other side is empty):
    /// everything when `quality`, else the modules and the entities whose class has more than one member. With
    /// `other`: the entries that go with it. Without `quality`, an entity `other` is left out, as it is no upgrade of
    /// itself; a module is kept.
    pub fn upgrade_choices(&self, other: Option<&str>, quality: bool) -> Vec<ItemPlace> {
        match other {
            None if quality => self.upgrades.clone(),
            None => {
                let mut members: HashMap<u32, u32> = HashMap::new();
                for class in self.class.values() {
                    *members.entry(*class).or_default() += 1;
                }
                self.upgrades
                    .iter()
                    .filter(|p| match self.class.get(&p.name) {
                        Some(class) => members.get(class).is_some_and(|n| *n > 1),
                        None => true,
                    })
                    .cloned()
                    .collect()
            }
            Some(other) => self
                .upgrades
                .iter()
                .filter(|p| self.goes_with(other, &p.name) && (quality || p.name != other || is_module(other)))
                .cloned()
                .collect(),
        }
    }

    /// Whether `key` is an entry of `upgrades`.
    fn lists(&self, key: &str) -> bool {
        self.upgrades.iter().any(|p| p.name == key)
    }
}

/// Whether a key (see [`signal_key`]) is a module: an item.
fn is_module(key: &str) -> bool {
    signal_parts(key).is_some_and(|(kind, _)| kind == "item")
}

/// The next class number after `next`, which is then the one it hands out.
fn fresh_class(next: &mut u32) -> u32 {
    *next += 1;
    *next
}

/// Every prototype of the dump as `(type, name, prototype)`.
fn all_prototypes(dump: &Value) -> impl Iterator<Item = (&str, &str, &Value)> {
    dump.as_object().into_iter().flatten().flat_map(|(type_name, protos)| {
        protos.as_object().into_iter().flatten().map(move |(name, proto)| (type_name.as_str(), name.as_str(), proto))
    })
}

/// Whether a prototype is hidden: its `hidden` flag, or `hidden` among its `flags`.
fn hidden(proto: &Value) -> bool {
    proto.get("hidden").and_then(Value::as_bool) == Some(true)
        || proto.get("flags").and_then(Value::as_array).is_some_and(|f| f.iter().any(|x| x.as_str() == Some("hidden")))
}

/// Whether a prototype has a `minable` (a table, not null).
fn has_minable(proto: &Value) -> bool {
    proto.get("minable").is_some_and(|m| !m.is_null())
}

/// Whether an entity of `type_name` is a candidate for the entity list, with its hidden and alternative filters left
/// out: it has a `minable` (or is a cliff or a ghost), and it is not a stack, a parameter or a type that is never an
/// entity here.
fn entity_candidate(type_name: &str, proto: &Value) -> bool {
    !NOT_ENTITIES.contains(&type_name)
        && proto.get("stack_size").is_none()
        && proto.get("parameter").and_then(Value::as_bool) != Some(true)
        && (has_minable(proto) || MINABLE_FREE.contains(&type_name))
}

/// The names of the prototypes that a player-visible item places: each `place_result` of an item that isn't hidden.
fn placeable_names(dump: &Value) -> HashSet<&str> {
    all_prototypes(dump)
        .filter(|(_, _, proto)| !hidden(proto))
        .filter_map(|(_, _, proto)| proto.get("place_result")?.as_str())
        .collect()
}

/// The item that lays a tile: the first by name whose `place_as_tile` gives the tile, else the item named by the tile's
/// own `placeable_by` (its `item`, or the first entry's when it is a list). None when neither is in the dump.
fn laying_item<'a>(dump: &'a Value, name: &str, proto: &Value) -> Option<&'a Value> {
    let by_result = all_prototypes(dump)
        .filter(|(_, _, item)| {
            item.get("place_as_tile").and_then(|t| t.get("result")).and_then(Value::as_str) == Some(name)
        })
        .min_by_key(|(_, item_name, _)| *item_name)
        .map(|(_, _, item)| item);
    by_result.or_else(|| {
        let placeable = proto.get("placeable_by")?;
        let placeable = placeable.as_array().and_then(|list| list.first()).unwrap_or(placeable);
        let item = placeable.get("item").and_then(Value::as_str).or_else(|| placeable.as_str())?;
        all_prototypes(dump).find(|(_, item_name, _)| *item_name == item).map(|(_, _, item)| item)
    })
}

/// The names of the tiles that an item lays: each `place_as_tile` result.
fn laid_tiles(dump: &Value) -> HashSet<&str> {
    all_prototypes(dump).filter_map(|(_, _, proto)| proto.get("place_as_tile")?.get("result")?.as_str()).collect()
}

/// The key of an entity's class: the entities with the same key go together. None when it has no group, which makes
/// it a class of its own. The key is its group, its collision box, its mask (its layers and the three flags), and its
/// type for the types in [`TYPED_GROUPS`].
fn class_key(dump: &Value, type_name: &str, proto: &Value) -> Option<String> {
    let group = proto.get("fast_replaceable_group")?.as_str()?;
    let collision_box = box_of(proto.get("collision_box")?)?;
    let mask = mask_value(dump, type_name, proto);
    let mut mask_layers: Vec<String> = mask.map(layers).unwrap_or_default().into_iter().collect();
    mask_layers.sort();
    let flag = |key: &str| mask.and_then(|m| m.get(key)).and_then(Value::as_bool) == Some(true);
    let flags =
        [flag("not_colliding_with_itself"), flag("consider_tile_transitions"), flag("colliding_with_tiles_only")];
    let kind = if TYPED_GROUPS.contains(&type_name) { type_name } else { "" };
    Some(format!("{group}|{collision_box:?}|{mask_layers:?}|{flags:?}|{kind}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A small dump: machines, chests, belts and tiles that go together in some ways and not others, and the
    /// prototypes the lists must leave out.
    fn small_dump() -> Value {
        let icon = json!("icon.png");
        let big = json!([[-1.5, -1.5], [1.5, 1.5]]);
        let small = json!([[-1.0, -1.0], [1.0, 1.0]]);
        let chest = json!([[-0.5, -0.5], [0.5, 0.5]]);
        json!({
            "item-group": {"logistics": {"order": "b"}},
            "item-subgroup": {
                "belt": {"group": "logistics", "order": "a"},
                "other": {"group": "logistics", "order": "z"},
                "terrain": {"group": "logistics", "order": "c"}
            },
            "utility-constants": {"default": {"default_collision_masks": {
                "assembling-machine": {"layers": {"object": true, "player": true}},
                "container": {"layers": {"object": true}},
                "transport-belt": {"layers": {"object": true, "item": true}},
                "underground-belt": {"layers": {"object": true, "item": true}}
            }}},
            "item": {
                "am-item": {"stack_size": 50, "place_result": "am1", "subgroup": "other", "order": "a"},
                "am-hidden-item": {"stack_size": 50, "place_result": "am-hidden", "hidden": true},
                "mach-a-item": {"stack_size": 50, "place_result": "mach-a"},
                "mach-b-item": {"stack_size": 50, "place_result": "mach-b"},
                "own-item": {"stack_size": 50, "icon": icon, "place_result": "mach-own"},
                "default-item": {"stack_size": 50, "place_result": "mach-default"},
                "no-icon-item": {"stack_size": 50, "place_result": "no-icon"},
                "chest-a-item": {"stack_size": 50, "place_result": "chest-a"},
                "chest-b-item": {"stack_size": 50, "place_result": "chest-b"},
                "chest-c-item": {"stack_size": 50, "place_result": "chest-c"},
                "lonely-item": {"stack_size": 50, "place_result": "lonely"},
                "belt-a-item": {"stack_size": 50, "place_result": "belt-a"},
                "belt-b-item": {"stack_size": 50, "place_result": "belt-b"},
                "ug-item": {"stack_size": 50, "place_result": "ug"},
                "floor-item": {"stack_size": 100, "icon": icon, "place_as_tile": {"result": "floor"}},
                "hidden-tile-item": {"stack_size": 100, "place_as_tile": {"result": "hidden-tile"}}
            },
            "module": {
                "speed-1": {"stack_size": 50, "subgroup": "other", "order": "a", "icon": "s.png", "category": "speed"},
                "no-icon-module": {"stack_size": 50, "subgroup": "other", "order": "b", "category": "speed"}
            },
            "recipe": {"am1": {"ingredients": [], "results": []}},
            "assembling-machine": {
                "am1": {"minable": {}, "collision_box": big, "icon": icon, "fast_replaceable_group": "am"},
                "am-hidden": {"hidden": true, "minable": {}, "collision_box": small, "icon": icon, "fast_replaceable_group": "hid"},
                "mach-a": {"minable": {}, "collision_box": small, "icon": icon, "fast_replaceable_group": "mach"},
                "mach-b": {"minable": {}, "collision_box": big, "icon": icon, "fast_replaceable_group": "mach"},
                "mach-own": {"minable": {}, "collision_box": small, "icon": icon, "fast_replaceable_group": "solo",
                    "collision_mask": {"layers": {"object": true, "player": true}}},
                "mach-default": {"minable": {}, "collision_box": small, "icon": icon, "fast_replaceable_group": "solo"},
                "no-icon": {"minable": {}, "collision_box": small, "fast_replaceable_group": "none"}
            },
            "container": {
                "chest-a": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "chest"},
                "chest-b": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "chest"},
                "chest-c": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "chest",
                    "collision_mask": {"layers": {"player": true}}},
                "lonely": {"minable": {}, "collision_box": chest, "icon": icon}
            },
            "transport-belt": {
                "belt-a": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "belt"},
                "belt-b": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "belt"}
            },
            "underground-belt": {
                "ug": {"minable": {}, "collision_box": chest, "icon": icon, "fast_replaceable_group": "belt"}
            },
            "cliff": {"cliff": {"icon": icon}},
            "entity-ghost": {"entity-ghost": {"icon": icon}},
            "tree": {
                "tree-01": {"minable": {}, "icon": icon},
                "tree-02": {"minable": {}, "icon": icon, "deconstruction_alternative": "tree-01"}
            },
            "resource": {"iron-ore": {"minable": {}, "icon": icon}},
            "logistic-robot": {"logistic-robot": {"minable": {}, "icon": icon}},
            "tile": {
                "floor": {"minable": {}, "subgroup": "terrain", "order": "a"},
                "no-item-tile": {"minable": {}, "icon": icon},
                "hidden-tile": {"minable": {}, "icon": icon, "hidden": true},
                "own-placed": {"minable": {}, "placeable_by": {"item": "own-item", "count": 1}}
            }
        })
    }

    /// The bare names of a list, sorted.
    fn names(list: &[ItemPlace]) -> Vec<&str> {
        let mut names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        names
    }

    fn entity(name: &str) -> String {
        signal_key("entity", name)
    }

    #[test]
    fn the_entity_list_has_the_minable_ones_and_the_cliffs_and_ghosts_that_are_not_hidden_or_alternatives() {
        let db = PlannerDb::from_dump(&small_dump());
        assert_eq!(
            names(&db.entities),
            [
                "am1",
                "belt-a",
                "belt-b",
                "chest-a",
                "chest-b",
                "chest-c",
                "cliff",
                "entity-ghost",
                "lonely",
                "mach-a",
                "mach-b",
                "mach-default",
                "mach-own",
                "tree-01",
                "ug"
            ],
            "no hidden machine, no tree with an alternative, no resource, robot, or minable one without an icon"
        );
    }

    #[test]
    fn hidden_machines_and_alternatives_have_icons_but_are_not_listed() {
        let db = PlannerDb::from_dump(&small_dump());
        assert!(db.icons.contains_key(&entity("am-hidden")), "a hidden machine keeps its icon");
        assert!(db.icons.contains_key(&entity("tree-02")), "a tree with an alternative keeps its icon");
        assert!(!db.icons.contains_key(&entity("no-icon")), "a minable machine without an icon has none");
    }

    #[test]
    fn the_tile_list_has_the_laid_minable_tiles_that_are_not_hidden() {
        let db = PlannerDb::from_dump(&small_dump());
        assert_eq!(names(&db.tiles), ["floor", "own-placed"], "a tile with no item and a hidden tile are out");
        let floor = db.tiles.iter().find(|p| p.name == "floor").unwrap();
        assert_eq!((floor.subgroup.as_str(), floor.order.as_str()), ("terrain", "a"));
        assert!(db.icons.contains_key("tile/floor"), "a tile with no icon of its own takes its laying item's");
        assert!(db.icons.contains_key("tile/own-placed"), "its picture is that of the item it names");
        let own = db.tiles.iter().find(|p| p.name == "own-placed").unwrap();
        assert_eq!(own.subgroup, "other", "a tile with no subgroup is other");
        assert!(db.icons.contains_key("tile/no-item-tile"), "a tile in no list keeps its icon");
    }

    #[test]
    fn the_upgrades_are_the_placeable_entities_and_the_modules_that_have_icons() {
        let db = PlannerDb::from_dump(&small_dump());
        let keys: Vec<&str> = db.upgrades.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            keys,
            [
                "entity/am1",
                "entity/belt-a",
                "entity/belt-b",
                "entity/chest-a",
                "entity/chest-b",
                "entity/chest-c",
                "entity/lonely",
                "entity/mach-a",
                "entity/mach-b",
                "entity/mach-default",
                "entity/mach-own",
                "entity/ug",
                "item/speed-1",
            ],
            "no hidden machine, no machine without an icon, no module without an icon, no cliff or recipe"
        );
        assert!(db.icons.contains_key("item/speed-1"), "a module's icon is in the icons, keyed as its list entry");
        assert!(!db.icons.contains_key("item/no-icon-module"), "a module without an icon has none");
    }

    #[test]
    fn entities_go_together_by_group_box_mask_and_type() {
        let db = PlannerDb::from_dump(&small_dump());
        let e = entity;
        assert!(db.goes_with(&e("belt-a"), &e("belt-b")), "same group, box, mask and type");
        assert!(!db.goes_with(&e("belt-a"), &e("ug")), "an underground never goes with a belt");
        assert!(db.goes_with(&e("chest-a"), &e("chest-b")));
        assert!(!db.goes_with(&e("chest-a"), &e("chest-c")), "another mask");
        assert!(!db.goes_with(&e("chest-a"), &e("lonely")), "no group is a class of its own");
        assert!(db.goes_with(&e("lonely"), &e("lonely")), "an entity goes with itself");
        assert!(!db.goes_with(&e("mach-a"), &e("mach-b")), "another box");
        assert!(db.goes_with(&e("mach-own"), &e("mach-default")), "its own mask equal to the type's default");
    }

    #[test]
    fn modules_go_with_modules_and_unlisted_keys_with_nothing() {
        let db = PlannerDb::from_dump(&small_dump());
        assert!(db.goes_with("item/speed-1", "item/speed-1"));
        assert!(!db.goes_with("item/speed-1", &entity("belt-a")));
        assert!(!db.goes_with(&entity("cliff"), &entity("cliff")), "a cliff is not an upgrade");
        assert!(!db.goes_with("entity/nope", "entity/nope"));
    }

    #[test]
    fn the_choices_without_an_other_side_are_the_classes_and_the_modules_or_all_with_quality() {
        let db = PlannerDb::from_dump(&small_dump());
        let choices = db.upgrade_choices(None, false);
        let plain = names(&choices);
        assert_eq!(
            plain,
            [
                "entity/belt-a",
                "entity/belt-b",
                "entity/chest-a",
                "entity/chest-b",
                "entity/mach-default",
                "entity/mach-own",
                "item/speed-1",
            ],
            "the entities with a partner, and the modules"
        );
        assert_eq!(db.upgrade_choices(None, true).len(), db.upgrades.len(), "with quality, all of them");
    }

    #[test]
    fn the_choices_with_an_other_side_are_the_ones_that_go_with_it() {
        let db = PlannerDb::from_dump(&small_dump());
        let keys = |list: Vec<ItemPlace>| list.into_iter().map(|p| p.name).collect::<Vec<String>>();
        assert_eq!(keys(db.upgrade_choices(Some(&entity("chest-a")), false)), [entity("chest-b")], "not itself");
        assert_eq!(
            keys(db.upgrade_choices(Some(&entity("chest-a")), true)),
            [entity("chest-a"), entity("chest-b")],
            "itself with quality"
        );
        assert_eq!(keys(db.upgrade_choices(Some("item/speed-1"), false)), ["item/speed-1"], "a module is kept");
        assert!(db.upgrade_choices(Some(&entity("cliff")), true).is_empty(), "an unlisted other has no choices");
        assert!(db.upgrade_choices(Some(&entity("lonely")), false).is_empty(), "alone in its class");
    }

    /// The real dump's lists, as the game's pickers show them. Reads the dump named by the environment variable
    /// `UNLEASHED_DUMP`, and does nothing without it: run with `--ignored --nocapture`.
    #[test]
    #[ignore = "needs the real dump: set UNLEASHED_DUMP"]
    fn the_real_dump_gives_the_planners_their_lists() {
        let Ok(path) = std::env::var("UNLEASHED_DUMP") else { return };
        let dump: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let db = PlannerDb::from_dump(&dump);
        println!(
            "entities {}, tiles {}, upgrades {}, icons {}",
            db.entities.len(),
            db.tiles.len(),
            db.upgrades.len(),
            db.icons.len()
        );
        let e = entity;
        assert!(db.goes_with(&e("wooden-chest"), &e("iron-chest")));
        assert!(db.goes_with(&e("wooden-chest"), &e("steel-chest")));
        assert!(db.goes_with(&e("rail-signal"), &e("rail-chain-signal")));
        assert!(db.upgrade_choices(Some(&e("stone-wall")), false).is_empty());
        assert!(!db.upgrade_choices(Some(&e("transport-belt")), false).iter().any(|p| p.name == e("underground-belt")));
        assert!(names(&db.tiles).contains(&"concrete"), "a laid, minable tile is listed");
        let entities = names(&db.entities);
        for name in ["tree-01", "cliff", "depleted-mining-drill-proxy"] {
            assert!(entities.contains(&name), "{name} is an entity");
        }
        for name in ["tree-02", "iron-ore", "logistic-robot", "curved-rail-a"] {
            assert!(!entities.contains(&name), "{name} is not listed");
        }
    }
}
