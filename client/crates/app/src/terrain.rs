//! Terrain: each chunk's tiles turned into sprite instances (the tile pictures from the data dump),
//! rebuilt only when the chunk's tiles change (PLAN.md, "Terrain on the GPU").
//!
//! Variant choice is our own, aiming for plausible rather than the game's exact layout (PLAN.md,
//! "Fidelity", tile variants): a row scan over the chunk places big pictures, unaligned, where a
//! position hash passes their size's probability and the block is one tile; then a variant by the
//! weights. Size 1 fills the rest.
//!
//! Transitions: a tile spreads onto each lower neighbour as its own picture through a mask piece
//! (side, corners, U, O, picked by which sides and corners it touches), with an overlay piece on top
//! for concrete-like tiles. Onto water and out-of-map, a tile's transition for those (`transitions`:
//! shorelines) is used the same way, its overlay hanging a tile further down.

use std::collections::HashMap;

use unleashed_assets::{
    GraphicsDb, MainPictures, PieceKind, SpriteRect, TileGraphics, TilePictures, Transition, pick_weighted,
};
use unleashed_render::{AtlasRegion, SPRITE_MASKED, SpriteInstance, WaterTile};
use unleashed_world::{CHUNK_SIZE, TileProto};

/// A tile picture's place in the atlas, as far as it's known.
pub enum TileRegion {
    Ready(AtlasRegion),
    /// Requested and not loaded yet: the chunk is built again later.
    Loading,
    Failed,
}

const N: usize = CHUNK_SIZE as usize;

/// A well-mixed hash of a world position and a salt, as a number in [0, 1).
fn unit_hash(x: i64, y: i64, salt: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ salt.wrapping_mul(0x1656_67B1_9E37_79F9);
    // splitmix64's finaliser
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// A tile as transitions see it: its graphics, and the tile it's drawn as for transitions (itself, or
/// the one it merges with).
#[derive(Clone, Copy)]
struct Cell<'a> {
    name: &'a str,
    root: &'a str,
    g: &'a TileGraphics,
}

impl<'a> Cell<'a> {
    fn new(id: u32, protos: &'a HashMap<u32, TileProto>, db: &'a GraphicsDb) -> Option<Self> {
        let name = protos.get(&id)?.name.as_str();
        let own = db.tiles.get(name)?;
        let (root, g) = match own.merges_with.as_deref().and_then(|m| db.tiles.get_key_value(m)) {
            Some((m, mg)) => (m.as_str(), mg),
            None => (name, own),
        };
        Some(Self { name, root, g })
    }

    /// Whether `self` spreads onto `lower`, and how: its transition for that tile in particular
    /// (shorelines), or else its ground transition when it's on a higher layer.
    fn spreads_onto(&self, lower: &Cell) -> Option<&'a Transition> {
        if self.root == lower.root {
            return None;
        }
        if let Some(s) = self.g.special.iter().find(|s| s.to_tiles.iter().any(|t| t == lower.name || t == lower.root)) {
            return s.transition.as_ref();
        }
        if self.g.layer <= lower.g.layer {
            return None;
        }
        self.g.transition.as_ref()
    }
}

/// The picture of tile `g` at world tile `(wx, wy)`, one tile's worth.
pub(crate) fn one_tile_picture(g: &TileGraphics, wx: i64, wy: i64) -> Option<SpriteRect> {
    match &g.pictures {
        TilePictures::Main(sizes) => {
            let pics: &MainPictures = sizes.iter().find(|p| p.size == 1).or(sizes.last())?;
            Some(pics.rect(pics.pick(unit_hash(wx, wy, 101))))
        }
        TilePictures::Material(m) => {
            let b = m.block as i64;
            let piece = (unit_hash(wx.div_euclid(b), wy.div_euclid(b), 200) * m.count as f32) as u32;
            Some(m.rect(piece, wx.rem_euclid(b) as u32, wy.rem_euclid(b) as u32))
        }
    }
}

/// The transition pieces for a tile touched on `sides` (bit i: N, E, S, W) and `corners` (bit i: NE,
/// SE, SW, NW), as (kind, row).
fn pieces(sides: u8, corners: u8, has_double: bool, out: &mut Vec<(PieceKind, u32)>) {
    let side = |i: u8| sides & (1 << (i % 4)) != 0;
    match sides.count_ones() {
        4 => out.push((PieceKind::O, 0)),
        3 => {
            let missing = (0..4).find(|&i| !side(i)).unwrap_or(0);
            out.push((PieceKind::U, ((missing + 2) % 4) as u32));
        }
        2 => match (0..4).find(|&i| side(i) && side(i + 1)) {
            Some(i) => out.push((PieceKind::InnerCorner, i as u32)),
            None if has_double => out.push((PieceKind::DoubleSide, if side(0) { 0 } else { 1 })),
            None => out.extend((0..4).filter(|&i| side(i)).map(|i| (PieceKind::Side, i as u32))),
        },
        1 => out.push((PieceKind::Side, sides.trailing_zeros())),
        _ => {}
    }
    // Corners touched only diagonally.
    for k in 0..4u8 {
        if corners & (1 << k) != 0 && !side(k) && !side(k + 1) {
            out.push((PieceKind::OuterCorner, k as u32));
        }
    }
}

/// Where water goes when the water effect draws it: its tiles, and the shoreline effect maps it
/// reads (sprites, drawn into the water mask).
pub struct WaterOut<'a> {
    pub tiles: &'a mut Vec<WaterTile>,
    pub effects: &'a mut Vec<SpriteInstance>,
    /// The water effects turned on, by name, in the renderer's order (empty without water).
    pub names: &'a [String],
}

/// Builds chunk `key`'s terrain from its tile ids (row by row). `tile_at` gives tiles outside the
/// chunk (by world position) for transitions across its edges. `region` gives a picture's place in
/// the atlas, asking for it when it's new. Instances are appended to `out` in drawing order (by tile
/// layer, transitions after the tiles of their layer). With `water`, tiles drawn by the water
/// effect go there instead of being drawn as pictures, with the shorelines' effect maps. Returns
/// false while some picture is still loading.
#[allow(clippy::too_many_arguments)]
pub fn build_chunk(
    key: (i32, i32),
    tiles: &[u32],
    tile_at: &dyn Fn(i64, i64) -> Option<u32>,
    protos: &HashMap<u32, TileProto>,
    db: &GraphicsDb,
    region: &mut dyn FnMut(&SpriteRect) -> TileRegion,
    out: &mut Vec<SpriteInstance>,
    water: Option<WaterOut>,
) -> bool {
    if tiles.len() != N * N {
        return true;
    }
    let names: &[String] = water.as_ref().map_or(&[], |w| w.names);
    // The place of a tile's water effect among `names`, when it is one of them.
    let place = |g: &TileGraphics| -> Option<u16> {
        let e = g.effect.as_ref()?;
        names.iter().position(|n| n == e).map(|p| p as u16)
    };
    let ox = key.0 as i64 * N as i64;
    let oy = key.1 as i64 * N as i64;
    let graphics: Vec<Option<&TileGraphics>> =
        tiles.iter().map(|id| protos.get(id).and_then(|p| db.tiles.get(&p.name))).collect();

    let mut covered = [false; N * N];
    let mut effects = None;
    if let Some(WaterOut { tiles: w, effects: e, .. }) = water {
        effects = Some(e);
        for (i, g) in graphics.iter().enumerate() {
            if let Some((g, effect)) = g.and_then(|g| place(g).map(|p| (g, p))) {
                // Its own picture stays, under the effect (it shows where the water is see-through).
                w.push(WaterTile {
                    x: (ox + (i % N) as i64) as i32,
                    y: (oy + (i / N) as i64) as i32,
                    color: g.effect_color,
                    effect,
                });
            }
        }
    }
    // Sort key: 4 x tile layer, + 1 for transition masks and + 2 for their overlays.
    let mut placed: Vec<(i32, SpriteInstance)> = Vec::with_capacity(N * N);
    let mut complete = true;
    let mut ready = |rect: &SpriteRect, complete: &mut bool| match region(rect) {
        TileRegion::Ready(r) => Some(r),
        TileRegion::Loading => {
            *complete = false;
            None
        }
        TileRegion::Failed => None,
    };
    let instance = |r: AtlasRegion, wx: i64, wy: i64, w: u32, h: u32| SpriteInstance {
        tile: [wx as i32, wy as i32],
        size: [w as f32, h as f32],
        uv_min: r.uv_min,
        uv_max: r.uv_max,
        layer: r.layer,
        tint: [1.0; 4],
        ..Default::default()
    };

    // Big pictures by a row scan: at each tile not yet covered, the sizes are tried smallest first,
    // and the first whose roll passes and whose block (from here, right and down) is free and of the
    // same tile is placed. Blocks aren't aligned to their size; they stay inside the chunk.
    for ty in 0..N {
        for tx in 0..N {
            let i = ty * N + tx;
            if covered[i] {
                continue;
            }
            let Some(g) = graphics[i] else { continue };
            let TilePictures::Main(sizes) = &g.pictures else { continue };
            let id = tiles[i];
            let (wx, wy) = (ox + tx as i64, oy + ty as i64);
            let mut big: Vec<&MainPictures> = sizes.iter().filter(|p| p.size > 1).collect();
            big.sort_by_key(|p| p.size);
            for pics in big {
                let s = pics.size as usize;
                if tx + s > N || ty + s > N || unit_hash(wx, wy, pics.size as u64) >= pics.probability {
                    continue;
                }
                let fits = (0..s).all(|dy| {
                    (0..s).all(|dx| {
                        let j = (ty + dy) * N + tx + dx;
                        tiles[j] == id && !covered[j]
                    })
                });
                if !fits {
                    continue;
                }
                for dy in 0..s {
                    for dx in 0..s {
                        covered[(ty + dy) * N + tx + dx] = true;
                    }
                }
                let variant = pics.pick(unit_hash(wx, wy, 100 + pics.size as u64));
                if let Some(r) = ready(&pics.rect(variant), &mut complete) {
                    placed.push((g.layer * 4, instance(r, wx, wy, pics.size, pics.size)));
                }
                break;
            }
        }
    }

    // Everything else, one tile at a time.
    for ty in 0..N {
        for tx in 0..N {
            let i = ty * N + tx;
            if covered[i] {
                continue;
            }
            let Some(g) = graphics[i] else { continue };
            let (wx, wy) = (ox + tx as i64, oy + ty as i64);
            if let Some(r) = one_tile_picture(g, wx, wy).and_then(|rect| ready(&rect, &mut complete)) {
                placed.push((g.layer * 4, instance(r, wx, wy, 1, 1)));
            }
        }
    }

    // Transitions. The chunk and a one-tile border around it, as cells.
    const P: usize = N + 2;
    let cells: Vec<Option<Cell>> = (0..P * P)
        .map(|i| {
            let (px, py) = ((i % P) as i64 - 1, (i / P) as i64 - 1);
            let id = if (0..N as i64).contains(&px) && (0..N as i64).contains(&py) {
                Some(tiles[py as usize * N + px as usize])
            } else {
                tile_at(ox + px, oy + py)
            };
            id.and_then(|id| Cell::new(id, protos, db))
        })
        .collect();
    // Neighbour offsets: the sides N, E, S, W, then the corners NE, SE, SW, NW.
    const AROUND: [(i64, i64); 8] = [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)];
    let mut higher: Vec<(Cell, u8, u8)> = Vec::new();
    let mut kinds: Vec<(PieceKind, u32)> = Vec::new();
    for ty in 0..N {
        for tx in 0..N {
            let Some(here) = cells[(ty + 1) * P + tx + 1] else { continue };
            // Each higher tile around, with the sides and corners it touches.
            higher.clear();
            for (n, (dx, dy)) in AROUND.iter().enumerate() {
                let Some(c) = cells[(ty as i64 + 1 + dy) as usize * P + (tx as i64 + 1 + dx) as usize] else {
                    continue;
                };
                if c.spreads_onto(&here).is_none() {
                    continue;
                }
                let slot = match higher.iter().position(|(h, _, _)| h.root == c.root) {
                    Some(s) => s,
                    None => {
                        higher.push((c, 0, 0));
                        higher.len() - 1
                    }
                };
                if n < 4 {
                    higher[slot].1 |= 1 << n;
                } else {
                    higher[slot].2 |= 1 << (n - 4);
                }
            }
            let (wx, wy) = (ox + tx as i64, oy + ty as i64);
            let here_water = place(here.g).is_some();
            for (n, &(c, sides, corners)) in higher.iter().enumerate() {
                let Some(tr) = c.spreads_onto(&here) else { continue };
                let Some(texture) = one_tile_picture(c.g, wx, wy).and_then(|rect| ready(&rect, &mut complete)) else {
                    continue;
                };
                // Under water drawn by the water effect, the land's own picture fills the cell: it
                // shows wherever the water turns see-through (the shore's effect map), as the
                // game's shallows do. Elsewhere the water is opaque.
                if here_water && effects.is_some() {
                    placed.push((here.g.layer * 4 + 1, instance(texture, wx, wy, 1, 1)));
                }
                kinds.clear();
                pieces(sides, corners, tr.mask.get(PieceKind::DoubleSide).is_some(), &mut kinds);
                for (k, &(kind, row)) in kinds.iter().enumerate() {
                    let Some(mask) = tr.mask.get(kind) else { continue };
                    let salt = 300 + 16 * n as u64 + k as u64;
                    let variant = pick_weighted(&tr.weights[kind as usize], mask.count, unit_hash(wx, wy, salt));
                    let Some(m) = ready(&mask.rect(row, variant), &mut complete) else { continue };
                    let mut s = instance(texture, wx, wy, 1, 1);
                    s.flags = SPRITE_MASKED;
                    s.mask_uv_min = m.uv_min;
                    s.mask_uv_max = m.uv_max;
                    s.mask_layer = m.layer;
                    placed.push((c.g.layer * 4 + 1, s));
                    // Onto water drawn by the water effect, the land's mask also goes into the water
                    // mask, as green (see-through: the land beneath shows where it covers).
                    if here_water && let Some(e) = effects.as_deref_mut() {
                        let mut g = instance(m, wx, wy, 1, 1);
                        g.tint = [0.0, 1.0, 0.0, 1.0];
                        e.push(g);
                    }
                    if let Some(map) = tr.effect_map.as_ref().and_then(|o| o.get(kind))
                        && let Some(e) = effects.as_deref_mut()
                        && let Some(r) = ready(&map.rect(row, variant), &mut complete)
                    {
                        e.push(instance(r, wx, wy, 1, map.tile_height));
                    }
                    let Some(overlay) = tr.overlay.as_ref().and_then(|o| o.get(kind)) else { continue };
                    if let Some(r) = ready(&overlay.rect(row, variant), &mut complete) {
                        placed.push((c.g.layer * 4 + 2, instance(r, wx, wy, 1, overlay.tile_height)));
                    }
                }
            }
        }
    }

    // Stable: overlapping big pictures keep their scan order.
    placed.sort_by_key(|(layer, _)| *layer);
    out.extend(placed.into_iter().map(|(_, s)| s));
    complete
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use unleashed_assets::{Piece, PieceSet, TileGraphics};

    use super::*;

    fn main_tile(file: &str) -> TileGraphics {
        let sizes = [(4, 0.3), (2, 0.4), (1, 1.0)]
            .into_iter()
            .map(|(size, probability)| MainPictures {
                file: Arc::from(file),
                size,
                count: 4,
                line_length: 4,
                y: 0,
                cell: 64 * size,
                probability,
                weights: vec![1.0; 4],
            })
            .collect();
        TileGraphics {
            layer: 0,
            pictures: TilePictures::Main(sizes),
            transition: None,
            merges_with: None,
            special: Vec::new(),
            effect: None,
            effect_color: [1.0; 4],
            effect_color_secondary: [1.0; 4],
        }
    }

    /// Every tile is covered by exactly one picture of its own tile, big pictures stay inside the
    /// chunk, and some of them aren't aligned to their size.
    #[test]
    fn row_scan_covers_each_tile_once() {
        let mut db = GraphicsDb::default();
        db.tiles.insert("a".into(), main_tile("a"));
        db.tiles.insert("b".into(), main_tile("b"));
        let protos: HashMap<u32, TileProto> = [(1, "a"), (2, "b")]
            .into_iter()
            .map(|(id, name)| (id, TileProto { name: name.into(), map_colour: [0; 3] }))
            .collect();
        let key = (-3, 5);
        // Patches of `b` in `a`, in irregular shapes.
        let tiles: Vec<u32> = (0..N * N)
            .map(|i| if unit_hash((i % N / 3) as i64, (i / N / 5) as i64, 7) < 0.35 { 2 } else { 1 })
            .collect();
        let mut region = |r: &SpriteRect| {
            let layer = if &*r.file == "a" { 1 } else { 2 };
            TileRegion::Ready(AtlasRegion { layer, uv_min: [0.0; 2], uv_max: [1.0; 2] })
        };
        let mut out = Vec::new();
        assert!(build_chunk(key, &tiles, &|_, _| None, &protos, &db, &mut region, &mut out, None));

        let (ox, oy) = (key.0 * N as i32, key.1 * N as i32);
        let mut count = vec![0; N * N];
        let mut unaligned = 0;
        for s in &out {
            let size = s.size[0] as i32;
            let (tx, ty) = (s.tile[0] - ox, s.tile[1] - oy);
            assert!(tx >= 0 && ty >= 0 && tx + size <= N as i32 && ty + size <= N as i32);
            if size > 1 && (tx % size != 0 || ty % size != 0) {
                unaligned += 1;
            }
            for dy in 0..size {
                for dx in 0..size {
                    let i = (ty + dy) as usize * N + (tx + dx) as usize;
                    count[i] += 1;
                    assert_eq!(tiles[i], s.layer, "picture of the wrong tile at {i}");
                }
            }
        }
        assert!(count.iter().all(|&c| c == 1), "some tile not covered exactly once");
        assert!(unaligned > 0);
    }

    #[test]
    fn pieces_by_sides_and_corners() {
        let get = |sides: u8, corners: u8, double: bool| {
            let mut v = Vec::new();
            pieces(sides, corners, double, &mut v);
            v
        };
        use PieceKind::*;
        assert_eq!(get(0b0001, 0, false), [(Side, 0)]);
        assert_eq!(get(0b1000, 0, false), [(Side, 3)]);
        assert_eq!(get(0b0011, 0, false), [(InnerCorner, 0)]);
        assert_eq!(get(0b1001, 0, false), [(InnerCorner, 3)]);
        assert_eq!(get(0b0101, 0, false), [(Side, 0), (Side, 2)]);
        assert_eq!(get(0b0101, 0, true), [(DoubleSide, 0)]);
        assert_eq!(get(0b1010, 0, true), [(DoubleSide, 1)]);
        // Open to the south: the U's middle side is north.
        assert_eq!(get(0b1011, 0, false), [(U, 0)]);
        assert_eq!(get(0b1111, 0b1111, false), [(O, 0)]);
        // Corners next to a touched side are part of that side's piece.
        assert_eq!(get(0b0001, 0b1111, false), [(Side, 0), (OuterCorner, 1), (OuterCorner, 2)]);
        assert_eq!(get(0, 0b0100, false), [(OuterCorner, 2)]);
    }

    /// A single higher tile spreads onto its eight neighbours, across the chunk's edge too.
    #[test]
    fn transitions_around_a_tile() {
        let piece = |kind: &str| Piece::new(Arc::from(kind), 1, 64);
        let mut high = main_tile("high");
        high.layer = 10;
        high.transition = Some(Transition {
            mask: PieceSet {
                pieces: [
                    Some(piece("inner")),
                    Some(piece("outer")),
                    Some(piece("side")),
                    None,
                    Some(piece("u")),
                    Some(piece("o")),
                ],
            },
            overlay: None,
            effect_map: None,
            weights: Default::default(),
        });
        let mut db = GraphicsDb::default();
        db.tiles.insert("low".into(), main_tile("low"));
        db.tiles.insert("high".into(), high);
        let protos: HashMap<u32, TileProto> = [(1, "low"), (2, "high")]
            .into_iter()
            .map(|(id, name)| (id, TileProto { name: name.into(), map_colour: [0; 3] }))
            .collect();
        // `high` at the chunk's north-west corner tile; everything else, inside and out, `low`.
        let mut tiles = vec![1; N * N];
        tiles[0] = 2;
        let mut masks: HashMap<[i32; 2], (u32, f32)> = HashMap::new();
        let mut region = |r: &SpriteRect| {
            let layer =
                ["low", "high", "inner", "outer", "side", "u", "o"].iter().position(|f| **f == *r.file).unwrap();
            TileRegion::Ready(AtlasRegion { layer: layer as u32, uv_min: [0.0, r.y as f32], uv_max: [1.0; 2] })
        };
        let mut out = Vec::new();
        assert!(build_chunk((0, 0), &tiles, &|_, _| Some(1), &protos, &db, &mut region, &mut out, None));
        for s in out.iter().filter(|s| s.flags & SPRITE_MASKED != 0) {
            assert_eq!(s.layer, 1, "the higher tile's picture");
            masks.insert(s.tile, (s.mask_layer, s.mask_uv_min[1] / 64.0));
        }
        // Inside the chunk: south (side N), east (side W), south-east (outer corner NW).
        assert_eq!(masks.get(&[0, 1]), Some(&(4, 0.0)));
        assert_eq!(masks.get(&[1, 0]), Some(&(4, 3.0)));
        assert_eq!(masks.get(&[1, 1]), Some(&(3, 3.0)));
        // Only those: the neighbours outside the chunk belong to other chunks.
        assert_eq!(masks.len(), 3);

        // The chunk to the west sees it across its east edge.
        let west = vec![1; N * N];
        let at = |wx: i64, wy: i64| Some(if (wx, wy) == (0, 0) { 2 } else { 1 });
        out.clear();
        masks.clear();
        assert!(build_chunk((-1, 0), &west, &at, &protos, &db, &mut region, &mut out, None));
        for s in out.iter().filter(|s| s.flags & SPRITE_MASKED != 0) {
            masks.insert(s.tile, (s.mask_layer, s.mask_uv_min[1] / 64.0));
        }
        // West of it: side E. South-west: outer corner NE.
        assert_eq!(masks.get(&[-1, 0]), Some(&(4, 1.0)));
        assert_eq!(masks.get(&[-1, 1]), Some(&(3, 0.0)));
        assert_eq!(masks.len(), 2);
    }

    /// Two plain water effects and a lava one: each water tile takes its own effect's place, and the
    /// lava tile is no water tile but drawn as its picture.
    #[test]
    fn each_water_tile_takes_its_effects_place() {
        let with_effect = |file: &str, effect: Option<&str>| {
            let mut t = main_tile(file);
            t.effect = effect.map(String::from);
            t
        };
        let mut db = GraphicsDb::default();
        db.tiles.insert("grass".into(), main_tile("grass"));
        db.tiles.insert("a".into(), with_effect("a", Some("water-a")));
        db.tiles.insert("b".into(), with_effect("b", Some("water-b")));
        db.tiles.insert("lava".into(), with_effect("lava", Some("lava")));
        let protos: HashMap<u32, TileProto> = [(1, "grass"), (2, "a"), (3, "b"), (4, "lava")]
            .into_iter()
            .map(|(id, name)| (id, TileProto { name: name.into(), map_colour: [0; 3] }))
            .collect();
        let mut tiles = vec![1; N * N];
        tiles[0] = 3;
        tiles[1] = 2;
        tiles[2] = 4;
        let names = ["water-a".to_string(), "water-b".to_string()];
        let mut region = |r: &SpriteRect| {
            let layer = ["grass", "a", "b", "lava"].iter().position(|f| **f == *r.file).unwrap();
            TileRegion::Ready(AtlasRegion { layer: layer as u32, uv_min: [0.0; 2], uv_max: [1.0; 2] })
        };
        let (mut water, mut effects, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let wo = WaterOut { tiles: &mut water, effects: &mut effects, names: &names };
        assert!(build_chunk((0, 0), &tiles, &|_, _| None, &protos, &db, &mut region, &mut out, Some(wo)));

        let place = |x: i32, y: i32| water.iter().find(|t| (t.x, t.y) == (x, y)).map(|t| t.effect);
        assert_eq!(water.len(), 2, "the lava tile isn't water");
        assert_eq!(place(0, 0), Some(1), "water-b is the second effect");
        assert_eq!(place(1, 0), Some(0), "water-a is the first");
        assert_eq!(place(2, 0), None);
        assert!(out.iter().any(|s| s.tile == [2, 0] && s.layer == 3), "the lava tile's picture");
    }
}
