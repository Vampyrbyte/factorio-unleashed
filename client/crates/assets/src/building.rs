//! Building data from the prototype dump: each entity's footprint, grid, rotation step, collision box
//! and mask, tile rules and whether it flips; each item's entity and the items that build each
//! entity; the tiles' collision layers; and the game's preview and ghost tints. Everything is read
//! by type and by field, so mods work as vanilla does.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::collision::{BoxTiles, CliffBox, box_of, cliff_boxes, layers, mask_value};
use crate::graphics::num;

/// Item types the hand doesn't build with: rail planners (the rail planner is out of scope for now).
const NOT_HAND_PLACED_ITEM_TYPES: [&str; 1] = ["rail-planner"];

/// Rolling stock, by prototype type. The hand does not build it (the bridge builds it its own way), and its health
/// bar runs along the car, unlike every other.
pub const ROLLING_STOCK: [&str; 5] =
    ["locomotive", "cargo-wagon", "fluid-wagon", "artillery-wagon", "infinity-cargo-wagon"];

/// A tile rule: the tiles under one area of a building's footprint must (or must not) be some kind.
#[derive(Debug, Clone, PartialEq)]
pub struct TileRule {
    /// North-facing, relative to the entity's position.
    pub area: BoxTiles,
    /// The tile must have one of these layers (none: no need).
    pub required: HashSet<String>,
    /// The tile must have none of these layers.
    pub colliding: HashSet<String>,
}

/// An entity prototype's building data.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildProto {
    /// Its type (`assembling-machine`...).
    pub kind: String,
    /// Tiles wide and high, facing north.
    pub size: [u32; 2],
    /// `build_grid_size` (2 for rails), else 1.
    pub grid: u32,
    /// How far one rotate turns it, in 16-way steps: 0 with `not-rotatable`, 1 with
    /// `building-direction-16-way`, 2 with `building-direction-8-way`, else 4.
    pub rotation: u8,
    /// The fast-replace group, when it has one.
    pub fast_replace: Option<String>,
    /// North-facing.
    pub collision_box: BoxTiles,
    /// The collision layers of its mask.
    pub layers: HashSet<String>,
    /// The mask's `colliding_with_tiles_only`.
    pub tiles_only: bool,
    /// The mask's `not_colliding_with_itself`.
    pub not_self: bool,
    /// The tile rules that decide where it can stand.
    pub tile_rules: Vec<TileRule>,
    /// Flipping mirrors it as well as turning it: `use_mirroring` of the prototype, or the game's default for
    /// its type when there is none (see `mirrors_by_default`).
    pub mirrors: bool,
    /// A storage tank with `two_direction_only`: flipping only moves it between facing north and facing east.
    pub chiral_half: bool,
    /// Any prototype with `two_direction_only`: it stands the same way half a turn round (its directions go by eighths).
    pub two_directions: bool,
    /// Transport belts: `related_underground_belt` (the underground a drag crosses obstacles with).
    pub related_underground: Option<String>,
    /// Underground belts: `max_distance` (the farthest exit from the entrance, in tiles); 0 otherwise.
    pub max_distance: u32,
    /// The scale `s` of its quality mark, whose side is `0.5 * s` tiles (see [`quality_mark_scale`]).
    pub quality_mark: f64,
    /// Made by the player (the flag `player-creation`): the copy tool takes it, and the others don't.
    pub player_made: bool,
    /// It has a `minable` result: the deconstruction tool can mark it.
    pub minable: bool,
}

/// The kind of a planner item the area tools use, by its prototype type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannerKind {
    /// A blueprint (`blueprint`).
    Blueprint,
    /// A deconstruction planner (`deconstruction-item`).
    Deconstruction,
    /// An upgrade planner (`upgrade-item`).
    Upgrade,
    /// A blueprint book (`blueprint-book`): its active page is what the hand uses.
    Book,
}

/// The game's preview and ghost tints, RGBA 0-1, straight alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewTints {
    /// Drawn where the building can go (the game's green).
    pub buildable: [f32; 4],
    /// Drawn where it is blocked.
    pub not_buildable: [f32; 4],
    /// Drawn where the same building or its ghost already stands the same way (`build_preview_tints.entity.ignorable`).
    pub ignorable: [f32; 4],
    /// Drawn where it can go but is out of reach: the game's `buildable_too_far`, in straight alpha (see `straight`).
    pub too_far: [f32; 4],
    /// Drawn for a ghost: the game's light ghost blue, with the game's ghost alpha (about 0.63: a placed ghost
    /// is see-through). A held ghost preview ignores the alpha.
    pub ghost: [f32; 4],
    /// Drawn for a floor tile where the floor can go (the game's `build_preview_tints.tile.buildable`).
    pub floor_buildable: [f32; 4],
    /// Drawn for a floor tile where the floor can't go (`not_buildable`).
    pub floor_not_buildable: [f32; 4],
    /// Drawn for a floor tile out of reach (`buildable_too_far`).
    pub floor_too_far: [f32; 4],
    /// Drawn for a floor tile that already has the floor (`ignorable`).
    pub floor_same: [f32; 4],
}

/// The game's ghost alpha, from `ghost_shimmer_settings`' tint, when the dump has none.
const GHOST_ALPHA: f32 = 0.629;

impl Default for PreviewTints {
    fn default() -> Self {
        let ghost = [147.0 / 255.0, 168.0 / 255.0, 1.0, GHOST_ALPHA];
        Self {
            buildable: [0.4, 1.0, 0.4, 1.0],
            not_buildable: [1.0, 0.4, 0.4, 1.0],
            ignorable: [0.4, 0.4, 1.0, 1.0],
            too_far: straight([0.6, 0.6, 0.3, 0.1]),
            ghost,
            floor_buildable: straight([0.5, 1.0, 0.5, 0.5]),
            floor_not_buildable: straight([1.0, 0.5, 0.5, 0.5]),
            floor_too_far: straight([1.0, 1.0, 0.5, 0.5]),
            floor_same: straight([0.4, 0.5, 1.0, 0.5]),
        }
    }
}

/// A tint the game applies to premultiplied colour, as the sprite shader takes it (straight alpha): the
/// colour divided by the alpha, not clamped, so the shader's colour-times-alpha gives the game's colour
/// back (`[0.6, 0.6, 0.3, 0.1]` becomes `[6, 6, 3, 0.1]`: 0.6x the sprite's colour, covering a tenth).
/// An alpha of 0 leaves it as it is.
fn straight(c: [f32; 4]) -> [f32; 4] {
    if c[3] <= 0.0 {
        return c;
    }
    [c[0] / c[3], c[1] / c[3], c[2] / c[3], c[3]]
}

/// Everything the hand and the preview need to know about what can be built.
#[derive(Debug, Clone, Default)]
pub struct BuildDb {
    /// Every entity prototype with a `collision_box`, by name.
    pub entities: HashMap<String, BuildProto>,
    /// Item -> the entity it builds (`place_result`), for items the hand can build with.
    pub places: HashMap<String, String>,
    /// Entity -> the items that build it: its `placeable_by` items first (in their order), then the
    /// other items whose `place_result` is it, by name; no repeats.
    pub placed_by: HashMap<String, Vec<String>>,
    /// Every cliff prototype's boxes by orientation, by name (see `cliff_boxes`).
    pub cliffs: HashMap<String, HashMap<String, CliffBox>>,
    /// Tiles' collision layers, by name (empty for a tile without a mask).
    pub tile_layers: HashMap<String, HashSet<String>>,
    /// The floors a player can mine, by tile name: a tile with a `minable` result. The value is false only for a
    /// tile that can't be part of a blueprint (`can_be_part_of_blueprint` false). Other tiles aren't in it.
    pub floors: HashMap<String, bool>,
    /// The planner items by name, from their prototype type (see [`PlannerKind`]). Other items aren't in it.
    pub planners: HashMap<String, PlannerKind>,
    /// Each entity's `next_upgrade` by its name: the entity an upgrade planner turns it into. An entity without one
    /// isn't in it.
    pub upgrades: HashMap<String, String>,
    /// The preview and ghost tints.
    pub tints: PreviewTints,
}

/// One coordinate snapped as the bridge snaps a build (building.lua `snap`): grid 2 ->
/// `floor(v / 2) * 2 + 1`; an odd size -> `floor(v) + 0.5`; an even size -> `floor(v + 0.5)`.
pub fn snap(v: f64, size: u32, grid: u32) -> f64 {
    if grid == 2 {
        return (v / 2.0).floor() * 2.0 + 1.0;
    }
    if size % 2 == 1 { v.floor() + 0.5 } else { (v + 0.5).floor() }
}

impl BuildProto {
    /// `size`, swapped when `dir` is exactly east (4) or west (12), as the bridge does.
    pub fn turned_size(&self, dir: u8) -> [u32; 2] {
        if dir == 4 || dir == 12 { [self.size[1], self.size[0]] } else { self.size }
    }

    /// Where the bridge puts it for a cursor at `p` (tiles) facing `dir`: each axis through `snap`
    /// with `turned_size` and `grid`.
    pub fn snapped(&self, p: [f64; 2], dir: u8) -> [f64; 2] {
        let size = self.turned_size(dir);
        [snap(p[0], size[0], self.grid), snap(p[1], size[1], self.grid)]
    }
}

impl BuildDb {
    /// Reads the entities, items, placements, tiles and tints from the data dump.
    pub fn from_dump(dump: &Value) -> Self {
        let Some(types) = dump.as_object() else { return Self::default() };
        let mut db = Self { tints: tints(dump), ..Self::default() };

        // The type of each entity prototype, by name (items with the same name have none).
        let mut kinds: HashMap<&str, &str> = HashMap::new();
        for (kind, protos) in types {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                if box_of_entity(kind, proto).is_some() {
                    kinds.insert(name.as_str(), kind.as_str());
                }
            }
        }

        for (kind, protos) in types {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                if let Some(b) = build_proto(dump, kind, proto) {
                    db.entities.insert(name.clone(), b);
                    if let Some(next) = proto.get("next_upgrade").and_then(Value::as_str).filter(|n| !n.is_empty()) {
                        db.upgrades.insert(name.clone(), next.to_string());
                    }
                }
            }
        }

        for (kind, protos) in types {
            let planner = match kind.as_str() {
                "blueprint" => PlannerKind::Blueprint,
                "deconstruction-item" => PlannerKind::Deconstruction,
                "upgrade-item" => PlannerKind::Upgrade,
                "blueprint-book" => PlannerKind::Book,
                _ => continue,
            };
            for name in protos.as_object().into_iter().flat_map(|p| p.keys()) {
                db.planners.insert(name.clone(), planner);
            }
        }

        // Items in sorted order, so that a name given twice always resolves the same way.
        for (kind, protos) in sorted(types.iter()) {
            if NOT_HAND_PLACED_ITEM_TYPES.contains(&kind.as_str()) {
                continue;
            }
            for (name, proto) in sorted(protos.as_object().into_iter().flatten()) {
                if proto.get("stack_size").is_none() {
                    continue;
                }
                let Some(place) = proto.get("place_result").and_then(Value::as_str).filter(|p| !p.is_empty()) else {
                    continue;
                };
                if kinds.get(place).is_some_and(|t| ROLLING_STOCK.contains(t)) {
                    continue;
                }
                db.places.insert(name.clone(), place.to_string());
            }
        }

        // Each entity's items: its own `placeable_by` first, then the items that name it.
        let mut by_entity: HashMap<String, Vec<String>> = HashMap::new();
        for (item, entity) in sorted(db.places.iter()) {
            by_entity.entry(entity.clone()).or_default().push(item.clone());
        }
        db.placed_by = by_entity.clone();
        for protos in types.values() {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                let mut list: Vec<String> = Vec::new();
                for item in placeable_items(proto) {
                    if db.places.contains_key(&item) && !list.contains(&item) {
                        list.push(item);
                    }
                }
                for item in by_entity.get(name).into_iter().flatten() {
                    if !list.contains(item) {
                        list.push(item.clone());
                    }
                }
                if !list.is_empty() {
                    db.placed_by.insert(name.clone(), list);
                }
            }
        }

        for (name, proto) in types.get("tile").and_then(Value::as_object).into_iter().flatten() {
            let mask = proto.get("collision_mask").map(layers).unwrap_or_default();
            db.tile_layers.insert(name.clone(), mask);
            if proto.get("minable").is_some_and(|m| !m.is_null()) {
                let in_blueprint = proto.get("can_be_part_of_blueprint").and_then(Value::as_bool) != Some(false);
                db.floors.insert(name.clone(), in_blueprint);
            }
        }
        for (name, proto) in types.get("cliff").and_then(Value::as_object).into_iter().flatten() {
            db.cliffs.insert(name.clone(), cliff_boxes(proto));
        }
        db
    }

    /// The entity `item` builds and its data; None for items that build nothing, or whose entity
    /// isn't in `entities`.
    pub fn item_entity(&self, item: &str) -> Option<(&str, &BuildProto)> {
        let entity = self.places.get(item)?;
        let (name, proto) = self.entities.get_key_value(entity)?;
        Some((name.as_str(), proto))
    }
}

/// A prototype's collision box, when it has one the collision code reads. A cliff's box has a third element
/// (its turn), which only its orientations use, so it is read from its two corners.
fn box_of_entity(kind: &str, proto: &Value) -> Option<BoxTiles> {
    let b = proto.get("collision_box")?;
    if kind == "cliff"
        && let Some(corners) = b.as_array().filter(|c| c.len() == 3)
    {
        return box_of(&Value::Array(corners[..2].to_vec()));
    }
    box_of(b)
}

/// A prototype's entry as a building (None when it has no collision box).
fn build_proto(dump: &Value, kind: &str, proto: &Value) -> Option<BuildProto> {
    let collision_box = box_of_entity(kind, proto)?;
    let flags: Vec<&str> = proto
        .get("flags")
        .and_then(Value::as_array)
        .map(|f| f.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let has = |flag: &str| flags.contains(&flag);

    let rotation = if has("not-rotatable") {
        0
    } else if has("building-direction-16-way") {
        1
    } else if has("building-direction-8-way") {
        2
    } else {
        4
    };
    let size = [
        axis_size(num(proto, "tile_width"), collision_box[0][0], collision_box[1][0]),
        axis_size(num(proto, "tile_height"), collision_box[0][1], collision_box[1][1]),
    ];
    let mask = mask_value(dump, kind, proto);
    let flag_of = |key: &str| mask.and_then(|m| m.get(key)).and_then(Value::as_bool).unwrap_or(false);
    let two_direction_only = proto.get("two_direction_only").and_then(Value::as_bool) == Some(true);
    let tile_rules = proto
        .get("tile_buildability_rules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|rule| {
            let area = rule.get("area").and_then(box_of)?;
            let tiles = |key: &str| rule.get(key).map(layers).unwrap_or_default();
            Some(TileRule { area, required: tiles("required_tiles"), colliding: tiles("colliding_tiles") })
        })
        .collect();

    Some(BuildProto {
        kind: kind.to_string(),
        size,
        grid: num(proto, "build_grid_size").map_or(1, |g| (g as u32).max(1)),
        rotation,
        fast_replace: proto
            .get("fast_replaceable_group")
            .and_then(Value::as_str)
            .filter(|g| !g.is_empty())
            .map(String::from),
        collision_box,
        layers: mask.map(layers).unwrap_or_default(),
        tiles_only: flag_of("colliding_with_tiles_only"),
        not_self: flag_of("not_colliding_with_itself"),
        tile_rules,
        mirrors: proto.get("use_mirroring").and_then(Value::as_bool).unwrap_or_else(|| mirrors_by_default(kind, proto)),
        chiral_half: kind == "storage-tank" && two_direction_only,
        two_directions: two_direction_only,
        related_underground: proto
            .get("related_underground_belt")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
            .map(String::from),
        max_distance: num(proto, "max_distance").map_or(0, |d| d.max(0.0) as u32),
        quality_mark: quality_mark_scale(proto, size),
        player_made: has("player-creation"),
        minable: proto.get("minable").is_some_and(|m| !m.is_null()),
    })
}

/// A building's quality mark scale `s`: its `quality_indicator_scale` when it has one, else a third of the shorter
/// side of its footprint in tiles, kept from 0.5 to 1.
fn quality_mark_scale(proto: &Value, size: [u32; 2]) -> f64 {
    num(proto, "quality_indicator_scale").unwrap_or_else(|| (f64::from(size[0].min(size[1])) / 3.0).clamp(0.5, 1.0))
}

/// Whether a prototype without `use_mirroring` mirrors (the prototype docs' defaults): inserters and mining
/// drills do; crafting machines do when they have a `vector_to_place_result`; nothing else does.
fn mirrors_by_default(kind: &str, proto: &Value) -> bool {
    match kind {
        "inserter" | "mining-drill" => true,
        "assembling-machine" | "furnace" | "rocket-silo" => proto.get("vector_to_place_result").is_some(),
        _ => false,
    }
}

/// A footprint's size along one axis, in tiles: `tile_width` when given, else the box's extent
/// rounded up (a box a whisker over a whole tile still takes one tile).
fn axis_size(tile: Option<f64>, lo: f64, hi: f64) -> u32 {
    let tiles = tile.unwrap_or_else(|| (hi - lo - 1e-6).ceil());
    tiles.max(1.0) as u32
}

/// The items an entity's `placeable_by` lists: one object, or a list of them, by `item` name.
fn placeable_items(proto: &Value) -> Vec<String> {
    let item = |v: &Value| v.get("item").and_then(Value::as_str).map(String::from);
    match proto.get("placeable_by") {
        Some(Value::Array(list)) => list.iter().filter_map(item).collect(),
        Some(v) => item(v).into_iter().collect(),
        None => Vec::new(),
    }
}

/// The preview and ghost tints from `utility-constants.default`: the entity preview's buildable and
/// not-buildable, the too-far tint, and the shader ghost's tint, with the alpha of `ghost_shimmer_settings`'
/// tint (its fourth number, read as it is). The too-far tint is the preview's `buildable_too_far`, in straight
/// alpha (see `straight`). A missing or unreadable one keeps its default.
fn tints(dump: &Value) -> PreviewTints {
    let mut t = PreviewTints::default();
    let Some(d) = dump.get("utility-constants").and_then(|u| u.get("default")) else { return t };
    let preview = d.get("build_preview_tints").and_then(|p| p.get("entity"));
    let read = |v: Option<&Value>, out: &mut [f32; 4]| {
        if let Some(c) = v.and_then(colour) {
            *out = c;
        }
    };
    read(preview.and_then(|p| p.get("buildable")), &mut t.buildable);
    read(preview.and_then(|p| p.get("not_buildable")), &mut t.not_buildable);
    read(preview.and_then(|p| p.get("ignorable")), &mut t.ignorable);
    let mut too_far = [0.6, 0.6, 0.3, 0.1];
    read(preview.and_then(|p| p.get("buildable_too_far")), &mut too_far);
    t.too_far = straight(too_far);
    // The floor tints: the defaults are the game's values as the dump gives them, before `straight`.
    let tile = d.get("build_preview_tints").and_then(|p| p.get("tile"));
    let floor = |key: &str, default: [f32; 4]| {
        let mut c = default;
        read(tile.and_then(|p| p.get(key)), &mut c);
        straight(c)
    };
    t.floor_buildable = floor("buildable", [0.5, 1.0, 0.5, 0.5]);
    t.floor_not_buildable = floor("not_buildable", [1.0, 0.5, 0.5, 0.5]);
    t.floor_too_far = floor("buildable_too_far", [1.0, 1.0, 0.5, 0.5]);
    t.floor_same = floor("ignorable", [0.4, 0.5, 1.0, 0.5]);
    if let Some(c) = d.get("ghost_shader_tint").and_then(|g| g.get("ghost_tint")).and_then(colour) {
        t.ghost = [c[0], c[1], c[2], t.ghost[3]];
    }
    // The ghost's alpha: the shimmer tint's fourth number, read as it is (not through `colour`).
    let alpha = d
        .get("ghost_shimmer_settings")
        .and_then(|g| g.get("tint"))
        .and_then(Value::as_array)
        .and_then(|a| a.get(3))
        .and_then(Value::as_f64);
    if let Some(a) = alpha {
        t.ghost[3] = a as f32;
    }
    t
}

/// A colour from the dump: `[r, g, b]`, `[r, g, b, a]` or `{r, g, b, a?}`. Alpha defaults to 1. When
/// any component is over 1 the values are 0-255, and all four are divided by 255.
pub(crate) fn colour(v: &Value) -> Option<[f32; 4]> {
    let (rgb, alpha): (Vec<f64>, Option<f64>) = match v {
        Value::Array(a) if a.len() == 3 || a.len() == 4 => {
            let n = a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()?;
            (n[..3].to_vec(), n.get(3).copied())
        }
        Value::Object(o) => {
            let rgb =
                ["r", "g", "b"].iter().map(|k| o.get(*k).and_then(Value::as_f64)).collect::<Option<Vec<f64>>>()?;
            (rgb, o.get("a").and_then(Value::as_f64))
        }
        _ => return None,
    };
    let big = rgb.iter().any(|c| *c > 1.0) || alpha.is_some_and(|a| a > 1.0);
    let scale = if big { 255.0 } else { 1.0 };
    let alpha = alpha.unwrap_or(scale);
    Some([rgb[0], rgb[1], rgb[2], alpha].map(|c| (c / scale) as f32))
}

/// The entries of a map, sorted by key.
fn sorted<'a, V>(map: impl Iterator<Item = (&'a String, V)>) -> Vec<(&'a String, V)> {
    let mut v: Vec<(&String, V)> = map.collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Whether two RGBA colours match to within a small error.
    fn near4(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// A small dump: the default masks and tints, an assembler, an offshore pump, a belt, items and
    /// tiles.
    fn fixture() -> Value {
        json!({
            "utility-constants": {"default": {
                "default_collision_masks": {
                    "assembling-machine": {"layers": {"object": true, "item": true}}
                },
                "building_no_tint": [1, 1, 1, 1],
                "build_preview_tints": {"entity": {
                    "buildable": [0.4, 1, 0.4, 1],
                    "not_buildable": [1, 0.4, 0.4, 1],
                    "buildable_too_far": [0.6, 0.6, 0.3, 0.1],
                    "ignorable": [0.1, 0.5, 0.9, 1]
                }, "tile": {
                    "buildable": [0.2, 0.8, 0.2, 0.5],
                    "ignorable": [0.1, 0.2, 0.9, 0.5]
                }},
                "ghost_shader_tint": {"ghost_tint": [147, 168, 255, 77]}
            }},
            "assembling-machine": {"assembling-machine-1": {
                "collision_box": [[-1.2, -1.2], [1.2, 1.2]],
                "fast_replaceable_group": "assembling-machine",
                "flags": ["placeable-player", "player-creation"]
            }},
            "offshore-pump": {"offshore-pump": {
                "collision_box": [[-1.2, -1.2], [1.2, 1.2]],
                "tile_width": 1,
                "tile_height": 1,
                "flags": ["placeable-neutral", "filter-directions"],
                "collision_mask": {"layers": {"object": true, "train": true}},
                "tile_buildability_rules": [
                    {
                        "area": [[-0.4, -0.4], [0.4, 0.4]],
                        "required_tiles": {"layers": {"ground_tile": true}},
                        "colliding_tiles": {"layers": {"water_tile": true}},
                        "remove_on_collision": true
                    },
                    {
                        "area": [[-1, -2], [1, -1]],
                        "required_tiles": {"layers": {"water_tile": true}},
                        "colliding_tiles": {"layers": {}}
                    }
                ]
            }},
            "transport-belt": {"transport-belt": {
                "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
                "related_underground_belt": "underground-belt"
            }},
            "underground-belt": {"underground-belt": {
                "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
                "max_distance": 5
            }},
            "locomotive": {"locomotive": {"collision_box": [[-1.0, -2.0], [1.0, 2.0]]}},
            "item": {
                "transport-belt": {"stack_size": 100, "place_result": "transport-belt"},
                "fast-belt-item": {"stack_size": 100, "place_result": "transport-belt"},
                "iron-plate": {"stack_size": 100}
            },
            "item-with-entity-data": {
                "locomotive": {"stack_size": 1, "place_result": "locomotive"}
            },
            "rail-planner": {"rail": {"stack_size": 100, "place_result": "straight-rail"}},
            "tile": {
                "water": {"collision_mask": {"layers": {
                    "water_tile": true, "resource": true, "item": true,
                    "player": true, "doodad": true, "floor": true
                }}},
                "grass-1": {"collision_mask": {"layers": {"ground_tile": true}}}
            }
        })
    }

    /// The fixture's entity `name` (of any type), as a building.
    fn entity(db: &BuildDb, name: &str) -> BuildProto {
        db.entities[name].clone()
    }

    #[test]
    fn a_belt_names_its_underground_and_the_underground_its_reach() {
        let db = BuildDb::from_dump(&fixture());
        let belt = entity(&db, "transport-belt");
        assert_eq!(belt.related_underground.as_deref(), Some("underground-belt"));
        assert_eq!(belt.max_distance, 0);
        let under = entity(&db, "underground-belt");
        assert_eq!(under.related_underground, None);
        assert_eq!(under.max_distance, 5);
    }

    #[test]
    fn a_quality_mark_takes_the_prototypes_scale_else_a_third_of_the_shorter_side() {
        let bare = json!({});
        assert_eq!(quality_mark_scale(&bare, [3, 3]), 1.0, "a third of 3 is 1");
        assert!((quality_mark_scale(&bare, [2, 2]) - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(quality_mark_scale(&bare, [1, 1]), 0.5, "a third of 1 is kept at least 0.5");
        assert_eq!(quality_mark_scale(&bare, [4, 4]), 1.0, "and at most 1");
        assert_eq!(quality_mark_scale(&bare, [2, 1]), 0.5, "the shorter side counts");
        let scaled = json!({"quality_indicator_scale": 0.75});
        assert_eq!(quality_mark_scale(&scaled, [1, 1]), 0.75, "the prototype's scale is used as it is");
    }

    #[test]
    fn player_made_and_minable_come_from_the_flag_and_the_result() {
        let mut dump = fixture();
        dump["assembling-machine"]["tree"] = json!({
            "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
            "flags": ["placeable-neutral"],
            "minable": {"mining_time": 0.5}
        });
        dump["assembling-machine"]["no-result"] = json!({
            "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
            "flags": ["player-creation"],
            "minable": null
        });
        let db = BuildDb::from_dump(&dump);
        let a = entity(&db, "assembling-machine-1");
        assert!(a.player_made && !a.minable, "the flag makes it player-made, and no minable means no mining");
        let tree = entity(&db, "tree");
        assert!(!tree.player_made && tree.minable);
        let none = entity(&db, "no-result");
        assert!(none.player_made && !none.minable, "a null minable is none");
    }

    #[test]
    fn snapping_follows_the_bridge() {
        assert_eq!(snap(3.2, 1, 1), 3.5);
        assert_eq!(snap(-0.2, 1, 1), -0.5);
        assert_eq!(snap(3.6, 2, 1), 4.0);
        assert_eq!(snap(3.4, 2, 1), 3.0);
        assert_eq!(snap(3.2, 3, 1), 3.5);
        assert_eq!(snap(2.5, 1, 2), 3.0);
        assert_eq!(snap(-0.5, 2, 2), -1.0);
    }

    #[test]
    fn assembler_footprint_and_mask() {
        let db = BuildDb::from_dump(&fixture());
        let a = entity(&db, "assembling-machine-1");
        assert_eq!(a.kind, "assembling-machine");
        assert_eq!(a.size, [3, 3]);
        assert_eq!(a.grid, 1);
        assert_eq!(a.rotation, 4);
        assert_eq!(a.fast_replace.as_deref(), Some("assembling-machine"));
        assert_eq!(a.layers, HashSet::from(["object".to_string(), "item".to_string()]));
        assert!(!a.mirrors && !a.chiral_half);
        assert!(!a.tiles_only && !a.not_self);
        assert_eq!(a.snapped([10.2, -3.9], 0), [10.5, -3.5]);
    }

    #[test]
    fn turned_size_and_snap_of_a_wide_box() {
        let mut dump = fixture();
        dump["assembling-machine"]["wide"] = json!({"collision_box": [[-1.4, -0.9], [1.4, 0.9]]});
        let db = BuildDb::from_dump(&dump);
        let w = entity(&db, "wide");
        assert_eq!(w.size, [3, 2]);
        assert_eq!(w.turned_size(4), [2, 3]);
        assert_eq!(w.turned_size(8), [3, 2]);
        assert_eq!(w.snapped([0.3, 0.3], 0), [0.5, 0.0]);
        assert_eq!(w.snapped([0.3, 0.3], 4), [0.0, 0.5]);
    }

    #[test]
    fn offshore_pump_takes_its_tile_size_and_rules() {
        let db = BuildDb::from_dump(&fixture());
        let p = entity(&db, "offshore-pump");
        assert_eq!(p.size, [1, 1]);
        assert_eq!(p.tile_rules.len(), 2);
        assert_eq!(p.tile_rules[0].area, [[-0.4, -0.4], [0.4, 0.4]]);
        assert_eq!(p.tile_rules[0].required, HashSet::from(["ground_tile".to_string()]));
        assert_eq!(p.tile_rules[0].colliding, HashSet::from(["water_tile".to_string()]));
        assert!(p.tile_rules[1].colliding.is_empty());
    }

    #[test]
    fn rotation_steps_from_flags() {
        let mut dump = fixture();
        dump["assembling-machine"]["fixed"] = json!({
            "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
            "flags": ["not-rotatable", "building-direction-8-way"]
        });
        dump["assembling-machine"]["eight"] = json!({
            "collision_box": [[-0.4, -0.4], [0.4, 0.4]],
            "flags": ["building-direction-8-way"]
        });
        let db = BuildDb::from_dump(&dump);
        assert_eq!(entity(&db, "fixed").rotation, 0);
        assert_eq!(entity(&db, "eight").rotation, 2);
    }

    #[test]
    fn mirroring_comes_from_use_mirroring_or_the_type_default() {
        let mut dump = fixture();
        let box_ = json!([[-0.4, -0.4], [0.4, 0.4]]);
        dump["assembling-machine"]["chem"] = json!({"collision_box": box_, "use_mirroring": true});
        dump["assembling-machine"]["no-mirror"] = json!({"collision_box": box_, "use_mirroring": false});
        dump["assembling-machine"]["vec"] = json!({"collision_box": box_, "vector_to_place_result": [0, -1]});
        dump["inserter"] = json!({"burner-ish": {"collision_box": box_}});
        dump["mining-drill"] = json!({"drill": {"collision_box": box_}});
        dump["pump"] = json!({"pump": {"collision_box": box_}});
        let db = BuildDb::from_dump(&dump);
        assert!(entity(&db, "chem").mirrors, "use_mirroring true");
        assert!(!entity(&db, "no-mirror").mirrors, "use_mirroring false wins");
        assert!(entity(&db, "vec").mirrors, "a crafting machine with a vector to place its result");
        assert!(!entity(&db, "assembling-machine-1").mirrors, "a machine with neither");
        assert!(entity(&db, "burner-ish").mirrors, "inserters mirror by default");
        assert!(entity(&db, "drill").mirrors, "mining drills mirror by default");
        assert!(!entity(&db, "pump").mirrors, "other types don't");
    }

    #[test]
    fn a_storage_tank_with_two_directions_is_chiral_half() {
        let mut dump = fixture();
        let box_ = json!([[-0.4, -0.4], [0.4, 0.4]]);
        dump["storage-tank"] = json!({
            "tank": {"collision_box": box_, "two_direction_only": true},
            "tank-any": {"collision_box": box_}
        });
        dump["assembling-machine"]["fake-tank"] = json!({"collision_box": box_, "two_direction_only": true});
        let db = BuildDb::from_dump(&dump);
        assert!(entity(&db, "tank").chiral_half);
        assert!(!entity(&db, "tank-any").chiral_half, "without two_direction_only");
        assert!(!entity(&db, "fake-tank").chiral_half, "only a storage tank");
        assert!(entity(&db, "fake-tank").two_directions, "any type with two_direction_only");
        assert!(!entity(&db, "tank-any").two_directions);
        assert!(!entity(&db, "tank").mirrors, "a tank doesn't mirror");
    }

    #[test]
    fn items_build_what_their_place_result_names() {
        let db = BuildDb::from_dump(&fixture());
        assert_eq!(db.places.len(), 2);
        assert_eq!(db.places["transport-belt"], "transport-belt");
        assert_eq!(db.places["fast-belt-item"], "transport-belt");
        assert_eq!(db.placed_by["transport-belt"], ["fast-belt-item", "transport-belt"]);
        assert!(db.item_entity("iron-plate").is_none());
        let (name, proto) = db.item_entity("transport-belt").expect("a belt");
        assert_eq!(name, "transport-belt");
        assert_eq!(proto.size, [1, 1]);
    }

    #[test]
    fn placeable_by_comes_first() {
        let mut dump = fixture();
        dump["transport-belt"]["transport-belt"]["placeable_by"] = json!({"item": "transport-belt", "count": 1});
        let db = BuildDb::from_dump(&dump);
        assert_eq!(db.placed_by["transport-belt"], ["transport-belt", "fast-belt-item"]);
    }

    #[test]
    fn rail_planners_and_rolling_stock_are_not_hand_built() {
        let db = BuildDb::from_dump(&fixture());
        assert!(!db.places.contains_key("rail"));
        assert!(!db.places.contains_key("locomotive"));
        assert!(db.item_entity("locomotive").is_none());
    }

    #[test]
    fn tints_come_from_the_constants() {
        let db = BuildDb::from_dump(&fixture());
        // The buildable tint is the preview's, not the plain building's (building_no_tint is white).
        assert!(near4(db.tints.buildable, [0.4, 1.0, 0.4, 1.0]));
        assert!(near4(db.tints.not_buildable, [1.0, 0.4, 0.4, 1.0]));
        assert!(near4(db.tints.ignorable, [0.1, 0.5, 0.9, 1.0]), "the entity's ignorable, not straight");
        // The ghost is the shader ghost's colour, with the shimmer tint's alpha (0.629 in the game's dump).
        assert!(near4(db.tints.ghost, [147.0 / 255.0, 168.0 / 255.0, 1.0, 0.629]));
        // The preview's too-far tint, its colour taken out of its alpha (unclamped).
        assert!(db.tints.too_far.iter().zip([6.0, 6.0, 3.0, 0.1]).all(|(x, y)| (x - y).abs() < 1e-4));
        // The floor tints from the tile constants (straight), and the defaults for the two they lack.
        assert!(near4(db.tints.floor_buildable, [0.4, 1.6, 0.4, 0.5]));
        assert!(near4(db.tints.floor_same, [0.2, 0.4, 1.8, 0.5]));
        assert!(near4(db.tints.floor_not_buildable, [2.0, 1.0, 1.0, 0.5]));
        assert!(near4(db.tints.floor_too_far, [2.0, 2.0, 1.0, 0.5]));
    }

    #[test]
    fn the_default_tints_are_the_games() {
        let t = PreviewTints::default();
        assert!(near4(t.buildable, [0.4, 1.0, 0.4, 1.0]));
        assert!(near4(t.ignorable, [0.4, 0.4, 1.0, 1.0]));
        assert!(near4(t.ghost, [147.0 / 255.0, 168.0 / 255.0, 1.0, 0.629]));
        assert!(t.too_far.iter().zip([6.0, 6.0, 3.0, 0.1]).all(|(x, y)| (x - y).abs() < 1e-4));
        // The floor defaults are the game's raw values, put through straight.
        assert!(near4(t.floor_buildable, [1.0, 2.0, 1.0, 0.5]));
        assert!(near4(t.floor_not_buildable, [2.0, 1.0, 1.0, 0.5]));
        assert!(near4(t.floor_too_far, [2.0, 2.0, 1.0, 0.5]));
        assert!(near4(t.floor_same, [0.8, 1.0, 2.0, 0.5]));
    }

    #[test]
    fn straight_takes_the_colour_out_of_the_alpha() {
        assert!(near4(straight([0.4, 1.0, 0.4, 1.0]), [0.4, 1.0, 0.4, 1.0]));
        assert!(near4(straight([0.0, 0.0, 0.0, 0.0]), [0.0; 4]));
        let s = straight([0.2, 0.1, 0.05, 0.5]);
        assert!(s.iter().zip([0.4, 0.2, 0.1, 0.5]).all(|(x, y)| (x - y).abs() < 1e-6));
    }

    #[test]
    fn the_ghost_alpha_is_the_shimmer_tints_fourth_number() {
        let dump = json!({"utility-constants": {"default": {
            "ghost_shimmer_settings": {"tint": [0.2, 0.4, 0.5, 0.3]},
        }}});
        let db = BuildDb::from_dump(&dump);
        assert!(near4(db.tints.ghost, [147.0 / 255.0, 168.0 / 255.0, 1.0, 0.3]));
        // Without the shimmer settings the alpha is the game's 0.629.
        let bare = BuildDb::from_dump(&json!({"utility-constants": {"default": {}}}));
        assert!(near4(bare.tints.ghost, [147.0 / 255.0, 168.0 / 255.0, 1.0, 0.629]));
    }

    #[test]
    fn tints_without_constants_are_the_defaults() {
        let db = BuildDb::from_dump(&json!({}));
        assert_eq!(db.tints, PreviewTints::default());
        assert!(db.entities.is_empty());
    }

    #[test]
    fn tile_layers_are_their_masks() {
        let db = BuildDb::from_dump(&fixture());
        assert_eq!(db.tile_layers["water"].len(), 6);
        assert!(db.tile_layers["water"].contains("water_tile"));
        assert_eq!(db.tile_layers["grass-1"], HashSet::from(["ground_tile".to_string()]));
    }

    #[test]
    fn every_cliff_prototype_has_its_orientation_boxes() {
        let dump = json!({"cliff": {"cliff": {
            "collision_box": [[-0.99, -0.49], [0.99, 0.49], 0],
            "orientations": {
                "east_to_south": {"collision_bounding_box": [[-0.2, -0.4], [1.7, 2.9], 0.125]},
            },
        }}});
        let db = BuildDb::from_dump(&dump);
        assert_eq!(db.cliffs["cliff"]["east_to_south"].turn, 0.125);
        assert_eq!(db.entities["cliff"].collision_box, [[-0.99, -0.49], [0.99, 0.49]]);
    }

    #[test]
    fn a_three_element_box_is_read_only_for_cliffs() {
        let dump = json!({
            "cliff": {"cliff": {"collision_box": [[-0.99, -0.49], [0.99, 0.49], 0]}},
            "container": {"odd": {"collision_box": [[-0.5, -0.5], [0.5, 0.5], 0]}},
        });
        let db = BuildDb::from_dump(&dump);
        assert!(db.entities.contains_key("cliff"));
        assert!(!db.entities.contains_key("odd"), "other types keep the strict two-corner box");
    }

    #[test]
    fn colours_in_both_scales_and_shapes() {
        assert!(near4(colour(&json!([0.5, 0.25, 1.0])).expect("a colour"), [0.5, 0.25, 1.0, 1.0]));
        let bright = colour(&json!({"r": 255, "g": 0, "b": 51, "a": 255})).expect("a colour");
        assert!(near4(bright, [1.0, 0.0, 0.2, 1.0]));
        let ghost = colour(&json!([15, 133, 255])).expect("a colour");
        assert!(near4(ghost, [15.0 / 255.0, 133.0 / 255.0, 1.0, 1.0]));
        assert_eq!(colour(&json!("red")), None);
        assert_eq!(colour(&json!([1.0, 0.5])), None);
    }

    #[test]
    fn floors_are_the_minable_tiles_and_false_when_they_cant_be_in_a_blueprint() {
        let dump = json!({"tile": {
            "stone-path": {"minable": {"mining_time": 0.1}},
            "concrete": {"minable": {"mining_time": 0.1}, "can_be_part_of_blueprint": false},
            "grass-1": {"minable": null},
            "water": {}
        }});
        let db = BuildDb::from_dump(&dump);
        assert_eq!(db.floors.get("stone-path"), Some(&true));
        assert_eq!(db.floors.get("concrete"), Some(&false), "a floor that can't be in a blueprint");
        assert_eq!(db.floors.len(), 2, "a null minable and no minable at all are not floors");
    }

    #[test]
    fn planners_are_read_by_their_prototype_type() {
        let dump = json!({
            "blueprint": {"blueprint": {"stack_size": 1}},
            "deconstruction-item": {"deconstruction-planner": {"stack_size": 1}},
            "upgrade-item": {"upgrade-planner": {"stack_size": 1}},
            "blueprint-book": {"blueprint-book": {"stack_size": 1}},
            "item": {"iron-plate": {"stack_size": 100}},
        });
        let db = BuildDb::from_dump(&dump);
        assert_eq!(db.planners.get("blueprint"), Some(&PlannerKind::Blueprint));
        assert_eq!(db.planners.get("deconstruction-planner"), Some(&PlannerKind::Deconstruction));
        assert_eq!(db.planners.get("upgrade-planner"), Some(&PlannerKind::Upgrade));
        assert_eq!(db.planners.get("blueprint-book"), Some(&PlannerKind::Book));
        assert_eq!(db.planners.len(), 4, "an ordinary item is not a planner");
    }

    #[test]
    fn upgrades_are_each_entitys_next_upgrade_when_it_has_one() {
        let box_ = json!([[-0.4, -0.4], [0.4, 0.4]]);
        let dump = json!({
            "transport-belt": {
                "belt": {"collision_box": box_, "next_upgrade": "fast-belt"},
                "fast-belt": {"collision_box": box_, "next_upgrade": ""},
            },
            "container": {"iron-chest": {"collision_box": box_}},
        });
        let db = BuildDb::from_dump(&dump);
        assert_eq!(db.upgrades.get("belt").map(String::as_str), Some("fast-belt"));
        assert!(!db.upgrades.contains_key("fast-belt"), "an empty next_upgrade is none");
        assert!(!db.upgrades.contains_key("iron-chest"), "no next_upgrade is left out");
    }
}
