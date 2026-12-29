//! Tile graphics: each tile prototype's pictures (`variants.main` or `variants.material_background`),
//! its draw layer, its transition onto lower tiles (`variants.transition`: a mask, and for
//! concrete-like tiles an overlay) and its transitions onto special tiles (`transitions`: shorelines,
//! out-of-map), from the data dump. Background layers, effect maps and transitions between
//! transitions aren't read yet.
//!
//! Driven by the prototype data alone, so modded tiles work the same way as vanilla ones.

use std::sync::Arc;

use serde_json::Value;

use crate::graphics::SpriteRect;

/// Pixels per tile in a tile picture at scale 1 (Factorio's 32; the high-resolution sheets are scale
/// 0.5, 64 pixels per tile).
const PIXELS_PER_TILE: f32 = 32.0;

/// One size of a tile's main pictures (`TileMainPictures`): `count` variants of `size` x `size` tiles.
#[derive(Clone, Debug)]
pub struct MainPictures {
    pub file: Arc<str>,
    /// Tiles per side.
    pub size: u32,
    pub count: u32,
    /// Variants per row of the picture.
    pub line_length: u32,
    /// The first row's top, in pixels.
    pub y: u32,
    /// Pixels per variant side: `size` tiles at this scale.
    pub cell: u32,
    /// For sizes above 1: the chance a big picture is used where it fits (size 1 is the fallback).
    pub probability: f32,
    /// Relative weights of the variants; equal when the prototype gives none.
    pub weights: Vec<f32>,
}

impl MainPictures {
    /// The rectangle of variant `i`.
    pub fn rect(&self, i: u32) -> SpriteRect {
        let i = i % self.count.max(1);
        let ll = self.line_length.max(1);
        SpriteRect {
            file: self.file.clone(),
            x: (i % ll) * self.cell,
            y: self.y + (i / ll) * self.cell,
            w: self.cell,
            h: self.cell,
        }
    }

    /// Picks a variant from `r` in [0, 1) by the weights.
    pub fn pick(&self, r: f32) -> u32 {
        let total: f32 = self.weights.iter().sum();
        if total <= 0.0 {
            return 0;
        }
        let mut target = r * total;
        for (i, w) in self.weights.iter().enumerate() {
            if target < *w {
                return i as u32;
            }
            target -= w;
        }
        self.weights.len() as u32 - 1
    }
}

/// A material background (`TileMaterialTextureParameters`): `count` square pieces side by side, each
/// covering `block` x `block` tiles of the world.
#[derive(Clone, Debug)]
pub struct Material {
    pub file: Arc<str>,
    pub count: u32,
    /// Tiles per side of one piece.
    pub block: u32,
    /// Pixels per tile.
    pub tile_px: u32,
}

impl Material {
    /// The rectangle for the tile at `(dx, dy)` inside piece `piece`.
    pub fn rect(&self, piece: u32, dx: u32, dy: u32) -> SpriteRect {
        let piece_px = self.block * self.tile_px;
        SpriteRect {
            file: self.file.clone(),
            x: (piece % self.count.max(1)) * piece_px + dx * self.tile_px,
            y: dy * self.tile_px,
            w: self.tile_px,
            h: self.tile_px,
        }
    }
}

#[derive(Clone, Debug)]
pub enum TilePictures {
    /// Sizes largest first.
    Main(Vec<MainPictures>),
    Material(Material),
}

/// The kinds of transition piece, by which sides of a tile a higher tile touches. Each is a sprite
/// sheet section with `count` variants side by side and, except `O`, one row per direction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceKind {
    /// Two adjacent sides; rows by corner NE, SE, SW, NW.
    InnerCorner = 0,
    /// The diagonal neighbour only; rows by corner NE, SE, SW, NW.
    OuterCorner = 1,
    /// One side; rows N, E, S, W.
    Side = 2,
    /// Two opposite sides; rows N-S, E-W. Optional: two sides otherwise.
    DoubleSide = 3,
    /// Three sides; rows by the middle one, N, E, S, W.
    U = 4,
    /// All four sides; one row.
    O = 5,
}

const PIECE_NAMES: [&str; 6] = ["inner_corner", "outer_corner", "side", "double_side", "u_transition", "o_transition"];

/// One kind of piece in a transition layer.
#[derive(Clone, Debug)]
pub struct Piece {
    pub file: Arc<str>,
    pub x: u32,
    pub y: u32,
    pub count: u32,
    /// Variants per line; a line holds every direction's row.
    pub line_length: u32,
    /// Pixels per tile.
    pub tile_px: u32,
    /// Tiles tall, from the tile being drawn downwards (overlays may overhang).
    pub tile_height: u32,
    rows: u32,
}

impl Piece {
    /// A directional piece at the sheet's top left: `count` variants of one tile.
    pub fn new(file: Arc<str>, count: u32, tile_px: u32) -> Self {
        Self { file, x: 0, y: 0, count, line_length: count, tile_px, tile_height: 1, rows: 4 }
    }

    pub fn rect(&self, dir: u32, variant: u32) -> SpriteRect {
        let v = variant % self.count;
        let h = self.tile_px * self.tile_height;
        SpriteRect {
            file: self.file.clone(),
            x: self.x + (v % self.line_length) * self.tile_px,
            y: self.y + (v / self.line_length) * self.rows * h + (dir % self.rows) * h,
            w: self.tile_px,
            h,
        }
    }
}

/// One layer of a transition (its mask, or its overlay): a piece per kind, where the tile has one.
#[derive(Clone, Debug, Default)]
pub struct PieceSet {
    pub pieces: [Option<Piece>; 6],
}

impl PieceSet {
    pub fn get(&self, kind: PieceKind) -> Option<&Piece> {
        self.pieces[kind as usize].as_ref()
    }
}

/// How a tile spreads onto lower neighbours: its own picture through `mask`, then `overlay` on top.
#[derive(Clone, Debug)]
pub struct Transition {
    pub mask: PieceSet,
    pub overlay: Option<PieceSet>,
    /// Shorelines: what the water effect reads there (`effect_map`), drawn like the overlay.
    pub effect_map: Option<PieceSet>,
    /// Relative variant weights per kind; empty for equal.
    pub weights: [Vec<f32>; 6],
}

#[derive(Clone, Debug)]
pub struct TileGraphics {
    /// The tile's place in the drawing order, its group's first layer plus its `layer`: lower is drawn first.
    pub layer: i32,
    pub pictures: TilePictures,
    pub transition: Option<Transition>,
    /// `transition_merges_with_tile`: no transitions between this and that tile, which it's drawn as
    /// for transitions.
    pub merges_with: Option<String>,
    /// Transitions onto particular tiles (`transitions`: water, out-of-map), used instead of
    /// `transition` onto those.
    pub special: Vec<SpecialTransition>,
    /// The tile effect drawn instead of the tile's pictures (`effect`: water), and its colours.
    pub effect: Option<String>,
    pub effect_color: [f32; 4],
    pub effect_color_secondary: [f32; 4],
}

/// A `tile-effect` prototype: which of the game's shaders draws it, and its parameters as that
/// shader's uniforms (see [`TileEffect::uniforms`]).
#[derive(Clone, Debug)]
pub struct TileEffect {
    /// The effect's kind (`shader`: water, lava, puddle...).
    pub shader: String,
    /// The kind's own table (e.g. `water`): its parameters.
    pub params: Value,
}

/// `snake_case` to `camelCase`.
fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut up = false;
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// A Factorio colour (array or table, 0-1 or 0-255) as RGBA 0-1.
pub fn colour(v: Option<&Value>) -> Option<[f32; 4]> {
    let parts: Vec<f64> = match v? {
        Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
        Value::Object(o) => ["r", "g", "b", "a"].iter().filter_map(|k| o.get(*k).and_then(Value::as_f64)).collect(),
        _ => return None,
    };
    let scale = if parts.iter().any(|p| *p > 1.0) { 255.0 } else { 1.0 };
    let get = |i: usize| parts.get(i).map_or(1.0, |p| p / scale) as f32;
    Some([get(0), get(1), get(2), get(3)])
}

impl TileEffect {
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let shader = proto.get("shader")?.as_str()?.to_string();
        let params = proto.get(&shader).cloned().unwrap_or(Value::Null);
        Some(Self { shader, params })
    }

    /// The parameters as uniforms, by the shader's naming: `snake_case` fields become `camelCase`;
    /// colours (`*color*`) become RGBA 0-1, their RGB times a `<name>_multiplier` field when there
    /// is one; a pair of numbers gives its first (the far-zoom value, next to a `near_zoom`); tables
    /// and texture lists are left out.
    pub fn uniforms(&self) -> Vec<(String, Vec<f64>)> {
        let Some(o) = self.params.as_object() else { return Vec::new() };
        let mut out = Vec::new();
        for (k, v) in o {
            let values = if k.contains("color") && !k.ends_with("_multiplier") {
                let Some(c) = colour(Some(v)) else { continue };
                let m = o.get(&format!("{k}_multiplier")).and_then(Value::as_f64).unwrap_or(1.0);
                vec![c[0] as f64 * m, c[1] as f64 * m, c[2] as f64 * m, c[3] as f64]
            } else {
                match v {
                    Value::Number(n) => vec![n.as_f64().unwrap_or(0.0)],
                    Value::Array(a) if a.iter().all(Value::is_number) => {
                        a.iter().take(if a.len() == 2 { 1 } else { a.len() }).filter_map(Value::as_f64).collect()
                    }
                    _ => continue,
                }
            };
            out.push((camel(k), values));
        }
        out
    }

    /// `tick_scale`: effect time per game tick.
    pub fn tick_scale(&self) -> f64 {
        self.params.get("tick_scale").and_then(Value::as_f64).unwrap_or(1.0)
    }

    /// The first noise texture's file.
    pub fn noise_texture(&self) -> Option<&str> {
        self.params.get("noise_textures")?.as_array()?.first()?.get("filename")?.as_str()
    }

    /// Whether the game's plain water shader draws it: a `water` effect of the `water` variation (the
    /// default when `shader_variation` is missing). Space Age's lava, wetland and oil effects have
    /// shaders of their own.
    pub fn is_plain_water(&self) -> bool {
        self.shader == "water" && self.params.get("shader_variation").is_none_or(|v| v.as_str() == Some("water"))
    }
}

#[derive(Clone, Debug)]
pub struct SpecialTransition {
    pub to_tiles: Vec<String>,
    /// `None` when this tile draws nothing onto them.
    pub transition: Option<Transition>,
}

/// Picks an index from `r` in [0, 1) by `weights` (equal over `count` when empty).
pub fn pick_weighted(weights: &[f32], count: u32, r: f32) -> u32 {
    let total: f32 = weights.iter().take(count as usize).sum();
    if total <= 0.0 {
        return ((r * count as f32) as u32).min(count.saturating_sub(1));
    }
    let mut target = r * total;
    for (i, w) in weights.iter().take(count as usize).enumerate() {
        if target < *w {
            return i as u32;
        }
        target -= w;
    }
    count - 1
}

/// Reads one layer (`mask`, `overlay`) of a `TileTransitions`. Values come from, in order: the
/// kind's own table, the layer's `<kind>_*`, the layer's own, the layout's `<kind>_*`, the layout's.
fn piece_set(tr: &Value, name: &str) -> Option<PieceSet> {
    if tr.get(format!("{name}_enabled")).and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let layout = tr.get("layout");
    let layer = tr.get(format!("{name}_layout")).or_else(|| layout?.get(name))?;
    let default_sheet = tr
        .get(format!("{name}_spritesheet"))
        .or_else(|| layer.get("spritesheet"))
        .or_else(|| layout?.get("spritesheet"))
        .or_else(|| tr.get("spritesheet"))
        .and_then(Value::as_str);
    let mut set = PieceSet::default();
    for (k, kind) in PIECE_NAMES.iter().enumerate() {
        let own = layer.get(*kind);
        let field = |f: &str| -> Option<&Value> {
            own.and_then(|o| o.get(f))
                .or_else(|| layer.get(format!("{kind}_{f}")))
                .or_else(|| layer.get(f))
                .or_else(|| layout.and_then(|l| l.get(format!("{kind}_{f}"))))
                .or_else(|| layout.and_then(|l| l.get(f)))
        };
        let count = field("count").and_then(Value::as_f64).unwrap_or(0.0) as u32;
        let file = own.and_then(|o| o.get("spritesheet")).and_then(Value::as_str).or(default_sheet);
        let (Some(file), true) = (file, count > 0) else { continue };
        let scale = field("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let int = |f: &str| field(f).and_then(Value::as_f64).unwrap_or(0.0).max(0.0) as u32;
        let offset = |f: &str| num(layer, f).unwrap_or(0.0).max(0.0) as u32;
        let o = PieceKind::O as usize == k;
        let line_length = match int("line_length") {
            0 => count,
            l => l,
        };
        set.pieces[k] = Some(Piece {
            file: Arc::from(file),
            x: int("x") + offset("x_offset"),
            y: int("y") + offset("y_offset"),
            count,
            line_length,
            tile_px: (PIXELS_PER_TILE / scale).round() as u32,
            // Forced to 1 for masks and o_transition.
            tile_height: if name == "mask" || o { 1 } else { int("tile_height").max(1) },
            rows: if o {
                1
            } else if PieceKind::DoubleSide as usize == k {
                2
            } else {
                4
            },
        });
    }
    set.pieces.iter().any(Option::is_some).then_some(set)
}

fn transition(tr: &Value) -> Option<Transition> {
    let mask = piece_set(tr, "mask")?;
    let weights = PIECE_NAMES.map(|kind| {
        tr.get(format!("{kind}_weights"))
            .and_then(Value::as_array)
            .map(|w| w.iter().filter_map(Value::as_f64).map(|x| x as f32).collect())
            .unwrap_or_default()
    });
    Some(Transition { mask, overlay: piece_set(tr, "overlay"), effect_map: piece_set(tr, "effect_map"), weights })
}

/// The groups of tile layers, lowest first, with how many layers each has (the prototype documentation's
/// `TileRenderLayer`): floors that are built lie above every natural ground, whatever their `layer`.
const LAYER_GROUPS: [(&str, i32); 6] =
    [("zero", 64), ("water", 16), ("water-overlay", 64), (DEFAULT_GROUP, 256), ("ground-artificial", 128), ("top", 1)];
/// The group of a tile without a `layer_group`.
const DEFAULT_GROUP: &str = "ground-natural";

/// Layer `layer` of a group, counted over all groups; past the last one it starts again at the lowest, as documented.
/// An unknown group counts as the default.
fn draw_layer(group: &str, layer: i32) -> i32 {
    let at = |name: &str| LAYER_GROUPS.iter().position(|(n, _)| *n == name);
    let index = at(group).or_else(|| at(DEFAULT_GROUP)).unwrap_or(0);
    let size = |groups: &[(&str, i32)]| groups.iter().map(|(_, size)| size).sum::<i32>();
    (size(&LAYER_GROUPS[..index]) + layer).rem_euclid(size(&LAYER_GROUPS))
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

impl TileGraphics {
    /// Reads a tile prototype; `None` when it has no picture this understands.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let variants = proto.get("variants")?;
        let group = proto.get("layer_group").and_then(Value::as_str).unwrap_or(DEFAULT_GROUP);
        let layer = draw_layer(group, num(proto, "layer").unwrap_or(0.0) as i32);
        let pictures = Self::pictures(variants)?;
        let empty = variants.get("empty_transitions").and_then(Value::as_bool) == Some(true);
        let special = proto
            .get("transitions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|t| SpecialTransition {
                to_tiles: t
                    .get("to_tiles")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect(),
                transition: transition(t),
            })
            .collect();
        Some(Self {
            layer,
            pictures,
            transition: if empty { None } else { variants.get("transition").and_then(transition) },
            merges_with: proto.get("transition_merges_with_tile").and_then(Value::as_str).map(String::from),
            special,
            effect: proto.get("effect").and_then(Value::as_str).map(String::from),
            effect_color: colour(proto.get("effect_color")).unwrap_or([1.0; 4]),
            effect_color_secondary: colour(proto.get("effect_color_secondary")).unwrap_or([1.0; 4]),
        })
    }

    fn pictures(variants: &Value) -> Option<TilePictures> {
        if let Some(mb) = variants.get("material_background") {
            let file = mb.get("picture")?.as_str()?;
            let scale = num(mb, "scale").unwrap_or(1.0) as f32;
            let tile_px = (PIXELS_PER_TILE / scale).round() as u32;
            return Some(TilePictures::Material(Material {
                file: Arc::from(file),
                count: num(mb, "count").unwrap_or(1.0).max(1.0) as u32,
                // Assumed from the vanilla sheets (512 x 512 pixel pieces at 64 pixels per tile);
                // the prototype doesn't say. Checked against the game's screenshots.
                block: 8,
                tile_px,
            }));
        }
        let mut sizes = Vec::new();
        for m in variants.get("main")?.as_array()? {
            let Some(file) = m.get("picture").and_then(Value::as_str) else { continue };
            let size = num(m, "size").unwrap_or(1.0).max(1.0) as u32;
            let count = num(m, "count").unwrap_or(1.0).max(1.0) as u32;
            let scale = num(m, "scale").unwrap_or(1.0) as f32;
            let cell = (size as f32 * PIXELS_PER_TILE / scale).round() as u32;
            let mut weights: Vec<f32> = m
                .get("weights")
                .and_then(Value::as_array)
                .map(|w| w.iter().filter_map(Value::as_f64).map(|x| x as f32).collect())
                .unwrap_or_default();
            weights.resize(count as usize, if weights.is_empty() { 1.0 } else { 0.0 });
            sizes.push(MainPictures {
                file: Arc::from(file),
                size,
                count,
                line_length: num(m, "line_length").map_or(count, |l| l.max(1.0) as u32),
                y: num(m, "y").unwrap_or(0.0).max(0.0) as u32,
                cell,
                probability: if size == 1 { 1.0 } else { num(m, "probability").unwrap_or(1.0) as f32 },
                weights,
            });
        }
        if sizes.is_empty() {
            return None;
        }
        sizes.sort_by_key(|s| std::cmp::Reverse(s.size));
        Some(TilePictures::Main(sizes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_built_floor_lies_above_natural_ground_with_a_higher_layer() {
        let tile = |layer: i32, group: Option<&str>| {
            let mut proto =
                json!({"layer": layer, "variants": {"main": [{"picture": "a.png", "size": 1, "count": 1}]}});
            if let Some(g) = group {
                proto["layer_group"] = json!(g);
            }
            TileGraphics::from_prototype(&proto).expect("a tile").layer
        };
        let (concrete, grass, water) = (tile(13, Some("ground-artificial")), tile(26, None), tile(3, Some("water")));
        assert!(water < grass && grass < concrete, "{water} {grass} {concrete}");
        assert_eq!(grass, tile(26, Some("ground-natural")), "natural is the default");
        assert_eq!((water, grass, concrete), (67, 170, 413));
        assert_eq!(tile(5, Some("no such group")), tile(5, None), "an unknown group is the default");
        assert_eq!((tile(0, Some("top")), tile(1, Some("top"))), (528, 0), "past the top it starts again");
    }

    #[test]
    fn plain_water_is_the_water_variation_of_the_water_shader() {
        // A prototype whose shader table holds `params`.
        let effect = |shader: &str, params: Value| {
            let mut proto = json!({"shader": shader});
            proto[shader] = params;
            TileEffect::from_prototype(&proto).expect("an effect")
        };
        assert!(effect("water", json!({"tick_scale": 1.0})).is_plain_water(), "no variation is the water one");
        assert!(effect("water", json!({"shader_variation": "water"})).is_plain_water());
        assert!(!effect("water", json!({"shader_variation": "lava"})).is_plain_water());
        assert!(!effect("puddle", json!({})).is_plain_water());
    }
}
