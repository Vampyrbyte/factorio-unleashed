//! Terrain: each chunk's tiles turned into sprite instances (the tile pictures from the data dump),
//! rebuilt only when the chunk's tiles change (PLAN.md, "Terrain on the GPU").
//!
//! Variant choice is our own for now (PLAN.md, "Fidelity", tile variants): a position hash picks
//! big pictures with their size's probability where a block of one tile fits, then a variant by the
//! weights. Whether the game's own choice can be reproduced is checked against its screenshots.
//! Transitions between tiles come next.

use std::collections::HashMap;

use unleashed_assets::{GraphicsDb, MainPictures, SpriteRect, TileGraphics, TilePictures};
use unleashed_render::{AtlasRegion, SpriteInstance};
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

/// Builds chunk `key`'s terrain from its tile ids (row by row). `region` gives a picture's place in
/// the atlas, asking for it when it's new. Instances are appended to `out` in drawing order (by tile
/// layer). Returns false while some picture is still loading.
pub fn build_chunk(
    key: (i32, i32),
    tiles: &[u32],
    protos: &HashMap<u32, TileProto>,
    db: &GraphicsDb,
    region: &mut dyn FnMut(&SpriteRect) -> TileRegion,
    out: &mut Vec<SpriteInstance>,
) -> bool {
    if tiles.len() != N * N {
        return true;
    }
    let ox = key.0 as i64 * N as i64;
    let oy = key.1 as i64 * N as i64;
    let graphics: Vec<Option<&TileGraphics>> =
        tiles.iter().map(|id| protos.get(id).and_then(|p| db.tiles.get(&p.name))).collect();

    let mut covered = [false; N * N];
    let mut placed: Vec<(i32, SpriteInstance)> = Vec::with_capacity(N * N);
    let mut complete = true;
    let mut emit =
        |layer: i32, rect: &SpriteRect, wx: i64, wy: i64, size: u32, placed: &mut Vec<(i32, SpriteInstance)>| {
            match region(rect) {
                TileRegion::Ready(r) => placed.push((
                    layer,
                    SpriteInstance {
                        tile: [wx as i32, wy as i32],
                        offset: [0.0, 0.0],
                        size: [size as f32, size as f32],
                        uv_min: r.uv_min,
                        uv_max: r.uv_max,
                        layer: r.layer,
                        flags: 0,
                        tint: [1.0; 4],
                    },
                )),
                TileRegion::Loading => complete = false,
                TileRegion::Failed => {}
            }
        };

    // Big pictures first, largest size first, on blocks aligned to their size.
    for size in [8u32, 4, 2] {
        let s = size as usize;
        for by in (0..N).step_by(s) {
            for bx in (0..N).step_by(s) {
                let first = by * N + bx;
                let Some(g) = graphics[first] else { continue };
                let TilePictures::Main(sizes) = &g.pictures else { continue };
                let Some(pics) = sizes.iter().find(|p| p.size == size) else { continue };
                let id = tiles[first];
                let fits = (0..s).all(|dy| {
                    (0..s).all(|dx| {
                        let i = (by + dy) * N + bx + dx;
                        tiles[i] == id && !covered[i]
                    })
                });
                let (wx, wy) = (ox + bx as i64, oy + by as i64);
                if !fits || unit_hash(wx, wy, size as u64) >= pics.probability {
                    continue;
                }
                for dy in 0..s {
                    for dx in 0..s {
                        covered[(by + dy) * N + bx + dx] = true;
                    }
                }
                let variant = pics.pick(unit_hash(wx, wy, 100 + size as u64));
                emit(g.layer, &pics.rect(variant), wx, wy, size, &mut placed);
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
            match &g.pictures {
                TilePictures::Main(sizes) => {
                    let Some(pics) = sizes.iter().find(|p| p.size == 1).or(sizes.last()) else { continue };
                    let pics: &MainPictures = pics;
                    let variant = pics.pick(unit_hash(wx, wy, 101));
                    emit(g.layer, &pics.rect(variant), wx, wy, pics.size, &mut placed);
                }
                TilePictures::Material(m) => {
                    let b = m.block as i64;
                    let piece = (unit_hash(wx.div_euclid(b), wy.div_euclid(b), 200) * m.count as f32) as u32;
                    let rect = m.rect(piece, wx.rem_euclid(b) as u32, wy.rem_euclid(b) as u32);
                    emit(g.layer, &rect, wx, wy, 1, &mut placed);
                }
            }
        }
    }

    placed.sort_by_key(|(layer, _)| *layer);
    out.extend(placed.into_iter().map(|(_, s)| s));
    complete
}
