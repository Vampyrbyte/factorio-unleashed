//! The map view's panel: the held charts as quads of the window, and the character's dot. Where a chunk goes is worked
//! out from the map's centre and its pixels a tile; the window's middle shows the centre.

use glam::DVec2;
use unleashed_render::{ChartDot, ChartQuad};

use crate::chart::{Area, CHUNK, Charts};

/// The character's dot on the map: the game's colour (255, 168, 54), straight RGBA.
const PLAYER_COLOUR: [f32; 4] = [1.0, 168.0 / 255.0, 54.0 / 255.0, 1.0];

/// The character's dot's radius in tiles, when the dump gives none.
pub const PLAYER_RADIUS: f64 = 3.0;

/// How bright a chunk that isn't seen now is drawn: 0.6 of its display values.
const UNSEEN: f32 = 0.6;

/// The middle of a window rectangle `[x, y, w, h]`, in window pixels.
fn middle(rect: [u32; 4]) -> DVec2 {
    DVec2::new(f64::from(rect[0]) + f64::from(rect[2]) * 0.5, f64::from(rect[1]) + f64::from(rect[3]) * 0.5)
}

/// The window pixel showing world point `p` (tiles), with `centre` in the rectangle's middle.
fn window_of(p: DVec2, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4]) -> DVec2 {
    middle(rect) + (p - centre) * pixels_per_tile
}

/// The chunks a window rectangle shows, both ends in: the map's centre is its middle, at `pixels_per_tile`.
pub fn area(centre: DVec2, pixels_per_tile: f64, rect: [u32; 4]) -> Area {
    let mid = middle(rect);
    let corner = |x: u32, y: u32| centre + (DVec2::new(f64::from(x), f64::from(y)) - mid) / pixels_per_tile;
    let low = corner(rect[0], rect[1]);
    let high = corner(rect[0] + rect[2], rect[1] + rect[3]);
    let chunk = f64::from(CHUNK);
    [
        (low.x / chunk).floor() as i32,
        (low.y / chunk).floor() as i32,
        (high.x / chunk).ceil() as i32 - 1,
        (high.y / chunk).ceil() as i32 - 1,
    ]
}

/// The held chunks of the area the rectangle shows, as quads: each is its chunk's picture, at the window's whole pixels
/// (an edge is rounded once, so neighbours share it). `dark` false draws every chunk at full brightness; otherwise a
/// chunk that isn't seen now is drawn at 0.6.
pub fn quads(charts: &Charts, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4], dark: bool) -> Vec<ChartQuad> {
    let [x1, y1, x2, y2] = area(centre, pixels_per_tile, rect);
    let chunk = f64::from(CHUNK);
    let edge = |cx: i32, cy: i32| {
        let p = window_of(DVec2::new(f64::from(cx) * chunk, f64::from(cy) * chunk), centre, pixels_per_tile, rect);
        DVec2::new(p.x.round(), p.y.round())
    };
    charts
        .held()
        .filter(|((cx, cy), _)| (x1..=x2).contains(cx) && (y1..=y2).contains(cy))
        .filter_map(|((cx, cy), entry)| {
            let (top_left, bottom_right) = (edge(cx, cy), edge(cx + 1, cy + 1));
            let size = bottom_right - top_left;
            (size.x > 0.0 && size.y > 0.0).then(|| ChartQuad {
                at: top_left.as_vec2().into(),
                size: size.as_vec2().into(),
                slot: entry.slot,
                bright: if dark && !entry.visible { UNSEEN } else { 1.0 },
            })
        })
        .collect()
}

/// The character's dot: at `at` (tiles), with a radius of `radius` tiles.
pub fn player_dot(at: DVec2, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4], radius: f64) -> ChartDot {
    dot(at, centre, pixels_per_tile, rect, radius * pixels_per_tile)
}

/// The character's dot on the minimap: a radius of `radius` tiles, and at least `min` window pixels.
pub fn minimap_dot(at: DVec2, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4], radius: f64, min: f64) -> ChartDot {
    dot(at, centre, pixels_per_tile, rect, (radius * pixels_per_tile).max(min))
}

/// A dot at `at` (tiles), with its radius in window pixels.
fn dot(at: DVec2, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4], radius_px: f64) -> ChartDot {
    let p = window_of(at, centre, pixels_per_tile, rect);
    ChartDot { at: p.as_vec2().into(), radius: radius_px as f32, colour: PLAYER_COLOUR }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Write;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use unleashed_protocol::{Chart, ChartPart};

    use super::*;

    const RECT: [u32; 4] = [0, 0, 1856, 1016];

    /// A charted chunk's message: a black picture, seen or not.
    fn picture(cx: i32, cy: i32, visible: bool) -> Chart {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&[0; 2048]).unwrap();
        let packed = STANDARD.encode(enc.finish().unwrap());
        Chart { cx, cy, surface: 1, part: ChartPart::Picture { stamp: 1, visible, packed }, stops: vec![] }
    }

    /// Charts of a block of chunks, `x1..=x2` by `y1..=y2`, all seen.
    fn block(x1: i32, y1: i32, x2: i32, y2: i32) -> Charts {
        let mut charts = Charts::new();
        for cy in y1..=y2 {
            for cx in x1..=x2 {
                charts.take(&picture(cx, cy, true), true);
            }
        }
        charts
    }

    /// Each chunk's quad, by chunk, from the held charts' slots.
    fn by_chunk(charts: &Charts, quads: &[ChartQuad]) -> HashMap<(i32, i32), ChartQuad> {
        let slot_of: HashMap<u32, (i32, i32)> = charts.held().map(|(k, e)| (e.slot, k)).collect();
        quads.iter().map(|q| (slot_of[&q.slot], *q)).collect()
    }

    /// Neighbours share their edge exactly, at the zooms the map shows and the smallest one, and each quad is its
    /// chunk's size to within a pixel.
    #[test]
    fn quads_share_edges_at_every_zoom() {
        // Seven chunks across and three down: all in view at 0.25 (the window is 928 pixels either side of the centre
        // across, and 508 up and down, so the rows of chunks -1 to 1 are in it).
        let charts = block(-3, -1, 3, 1);
        let centre = DVec2::new(0.7, -0.3);
        for zoom in [0.25, 0.157, 1.0 / 256.0] {
            let ppt = 32.0 * zoom;
            let by = by_chunk(&charts, &quads(&charts, centre, ppt, RECT, true));
            assert_eq!(by.len(), 7 * 3, "zoom {zoom}: the block is in view");
            for (&(cx, cy), q) in &by {
                assert!((q.size[0] - ppt as f32 * 32.0).abs() <= 1.0 + 1e-3, "zoom {zoom}: width {}", q.size[0]);
                if let Some(right) = by.get(&(cx + 1, cy)) {
                    assert_eq!(q.at[0] + q.size[0], right.at[0], "zoom {zoom}: {cx},{cy} and its east neighbour");
                    assert_eq!(q.at[1], right.at[1]);
                }
                if let Some(below) = by.get(&(cx, cy + 1)) {
                    assert_eq!(q.at[1] + q.size[1], below.at[1], "zoom {zoom}: {cx},{cy} and its south neighbour");
                }
            }
        }
    }

    /// The area holds every chunk the window shows, and only those: its corners are the chunks under the window's
    /// corners.
    #[test]
    fn area_holds_the_chunks_the_window_shows() {
        let centre = DVec2::new(0.0, 0.0);
        for zoom in [0.25, 0.157, 1.0 / 256.0] {
            let ppt = 32.0 * zoom;
            let [x1, y1, x2, y2] = area(centre, ppt, RECT);
            // The window spans this many tiles either side of the centre.
            let half = DVec2::new(928.0, 508.0) / ppt;
            assert!(x1 as f64 * 32.0 <= -half.x && -half.x < (x1 + 1) as f64 * 32.0, "zoom {zoom}: west edge");
            assert!(x2 as f64 * 32.0 < half.x && half.x <= (x2 + 1) as f64 * 32.0, "zoom {zoom}: east edge");
            assert!(y1 as f64 * 32.0 <= -half.y && -half.y < (y1 + 1) as f64 * 32.0, "zoom {zoom}: north edge");
            assert!(y2 as f64 * 32.0 < half.y && half.y <= (y2 + 1) as f64 * 32.0, "zoom {zoom}: south edge");
        }
    }

    /// Unseen chunks are drawn at 0.6, and seen ones at 1; without `dark`, all at 1.
    #[test]
    fn unseen_chunks_are_darker() {
        let mut charts = Charts::new();
        charts.take(&picture(0, 0, true), true);
        charts.take(&picture(1, 0, false), true);
        let centre = DVec2::new(32.0, 16.0);
        let dark = quads(&charts, centre, 8.0, RECT, true);
        let mut brights: Vec<f32> = dark.iter().map(|q| q.bright).collect();
        brights.sort_by(f32::total_cmp);
        assert_eq!(brights, [0.6, 1.0]);
        assert!(quads(&charts, centre, 8.0, RECT, false).iter().all(|q| q.bright == 1.0));
    }

    /// A chunk off the window gives no quad.
    #[test]
    fn chunks_off_the_window_give_none() {
        let charts = block(10, 10, 10, 10);
        assert!(quads(&charts, DVec2::ZERO, 8.0, RECT, true).is_empty());
    }

    /// The character's dot is its radius in tiles, at the window pixel of its place.
    #[test]
    fn the_dot_is_the_radius_in_tiles() {
        let dot = player_dot(DVec2::new(1.0, 0.0), DVec2::ZERO, 8.0, [0, 0, 100, 100], PLAYER_RADIUS);
        assert_eq!(dot.radius, 24.0, "3 tiles at 8 pixels a tile");
        assert_eq!(dot.at, [58.0, 50.0]);
        assert_eq!(dot.colour, [1.0, 168.0 / 255.0, 54.0 / 255.0, 1.0]);
    }

    /// The minimap's dot is its radius in tiles, but at least the minimum in pixels: a small zoom keeps the minimum.
    #[test]
    fn the_minimap_dot_keeps_a_minimum_radius() {
        let big = minimap_dot(DVec2::ZERO, DVec2::ZERO, 32.0, [0, 0, 100, 100], PLAYER_RADIUS, 1.5);
        assert_eq!(big.radius, 96.0, "3 tiles at 32 pixels a tile");
        let small = minimap_dot(DVec2::ZERO, DVec2::ZERO, 0.25, [0, 0, 100, 100], PLAYER_RADIUS, 1.5);
        assert_eq!(small.radius, 1.5, "3 tiles is 0.75 pixels here: the minimum");
        assert_eq!(small.at, [50.0, 50.0]);
    }
}
