//! Tile graphics: each tile prototype's pictures (`variants.main` or `variants.material_background`)
//! and its draw layer, from the data dump. Transitions come later.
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

#[derive(Clone, Debug)]
pub struct TileGraphics {
    /// Factorio's tile layer: lower is drawn first.
    pub layer: i32,
    pub pictures: TilePictures,
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

impl TileGraphics {
    /// Reads a tile prototype; `None` when it has no picture this understands.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let variants = proto.get("variants")?;
        let layer = num(proto, "layer").unwrap_or(0.0) as i32;
        if let Some(mb) = variants.get("material_background") {
            let file = mb.get("picture")?.as_str()?;
            let scale = num(mb, "scale").unwrap_or(1.0) as f32;
            let tile_px = (PIXELS_PER_TILE / scale).round() as u32;
            return Some(Self {
                layer,
                pictures: TilePictures::Material(Material {
                    file: Arc::from(file),
                    count: num(mb, "count").unwrap_or(1.0).max(1.0) as u32,
                    // Assumed from the vanilla sheets (512 x 512 pixel pieces at 64 pixels per tile);
                    // the prototype doesn't say. Checked against the game's screenshots.
                    block: 8,
                    tile_px,
                }),
            });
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
        Some(Self { layer, pictures: TilePictures::Main(sizes) })
    }
}
