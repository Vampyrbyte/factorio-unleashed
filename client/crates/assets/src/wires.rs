//! Copper wires between poles: where they join each pole, which way a pole turns to face them, and
//! the curve they hang in, measured from the wire picture itself.
//!
//! Observed in the game's screenshots (`capture.py --scene wires`): a wire hangs straight *down* on
//! screen from the line between its ends, by about the picture's own sag whatever its length (less
//! when short), so a wire running north-south looks straight. Its shadow hangs *west* by the same
//! amount (the lower the wire, the nearer its shadow to the pole's), so a shadow running east-west
//! looks straight. A pole's picture turns so its cross-arm lies across its wires.

use std::f64::consts::PI;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::Install;
use crate::graphics::{Layer, PIXELS_PER_TILE, single_layer};

/// Where a copper wire joins a pole, and where its shadow does (tiles from the pole's position).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireEnd {
    pub wire: [f32; 2],
    pub shadow: [f32; 2],
}

/// A pole's copper wire ends, one per orientation of its picture (`connection_points`).
#[derive(Clone, Debug)]
pub struct PoleWires {
    pub ends: Vec<WireEnd>,
}

fn point(v: &Value) -> Option<[f32; 2]> {
    match v {
        Value::Array(a) if a.len() == 2 => Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]),
        Value::Object(o) => Some([o.get("x")?.as_f64()? as f32, o.get("y")?.as_f64()? as f32]),
        _ => None,
    }
}

impl PoleWires {
    /// From any prototype with copper wire `connection_points` (electric poles), unless it doesn't
    /// draw its copper wires.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        if proto.get("draw_copper_wires").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let ends = proto
            .get("connection_points")?
            .as_array()?
            .iter()
            .map(|p| {
                Some(WireEnd {
                    wire: point(p.get("wire")?.get("copper")?)?,
                    shadow: point(p.get("shadow")?.get("copper")?)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (!ends.is_empty()).then_some(Self { ends })
    }

    /// Which orientation the pole's picture takes for wires leaving it towards `directions`
    /// (on screen, y down): the one whose cross-arm lies most nearly across their mean line.
    ///
    /// The orientations turn the cross-arm evenly through half a turn, the first lying east-west
    /// (for wires running north-south); vanilla's four were matched against the game's screenshots
    /// for level, upright and diagonal wires. Lines are averaged by their doubled angles, so wires
    /// either side of a pole count alike. Without wires, or when they cancel out, the first.
    pub fn facing(&self, directions: impl IntoIterator<Item = [f64; 2]>) -> usize {
        let n = self.ends.len();
        let (mut c, mut s) = (0.0, 0.0);
        for [dx, dy] in directions {
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let angle = 2.0 * dy.atan2(dx);
            c += angle.cos();
            s += angle.sin();
        }
        if n < 2 || c.hypot(s) < 1e-6 {
            return 0;
        }
        // The mean line, in (-90°, 90°]; the first orientation suits a line at 90°.
        let line = s.atan2(c) / 2.0;
        let step = PI / n as f64;
        ((line - PI / 2.0) / step).round().rem_euclid(n as f64) as usize % n
    }
}

/// One wire picture (the copper wire or its shadow), measured from its pixels.
#[derive(Clone, Debug)]
pub struct WireLook {
    /// A strip across the wire where it runs level (its lowest point): stretched along each straight
    /// piece of a hanging wire.
    pub strip: Layer,
    /// How far the picture's wire hangs below the line between its ends, in tiles, at evenly spaced
    /// points from one end to the other.
    pub sag: Vec<f32>,
}

/// Points the sag is kept at.
const SAG_POINTS: usize = 33;

impl WireLook {
    /// Measures `picture` from its pixels (straight-alpha RGBA, `w` x `h`): the wire's middle in
    /// each column (alpha-weighted), against the line between its first and last columns.
    pub fn measure(picture: &Layer, rgba: &[u8], w: u32, h: u32) -> Option<Self> {
        let (w, h) = (w as usize, h as usize);
        if rgba.len() != w * h * 4 {
            return None;
        }
        let alpha = |x: usize, y: usize| rgba[(y * w + x) * 4 + 3] as f64;
        let middles: Vec<(f64, f64)> = (0..w)
            .filter_map(|x| {
                let (sum, weighted) =
                    (0..h).fold((0.0, 0.0), |(s, m), y| (s + alpha(x, y), m + alpha(x, y) * (y as f64 + 0.5)));
                (sum > 0.0).then(|| (x as f64 + 0.5, weighted / sum))
            })
            .collect();
        let (&(x0, y0), &(x1, y1)) = (middles.first()?, middles.last()?);
        if x1 - x0 < 2.0 {
            return None;
        }
        let tiles = picture.scale as f64 / PIXELS_PER_TILE as f64;
        let below = |x: f64, y: f64| (y - (y0 + (y1 - y0) * (x - x0) / (x1 - x0))) * tiles;
        // Resampled evenly between the ends, from the nearest measured columns.
        let sag = (0..SAG_POINTS)
            .map(|i| {
                let x = x0 + (x1 - x0) * i as f64 / (SAG_POINTS - 1) as f64;
                let j = middles.partition_point(|m| m.0 < x).min(middles.len() - 1);
                let (xb, yb) = middles[j];
                let (xa, ya) = middles[j.saturating_sub(1)];
                let y = if xb > xa { ya + (yb - ya) * (x - xa) / (xb - xa) } else { yb };
                below(x, y) as f32
            })
            .collect();
        // The strip: a sixteenth of the width either side of the lowest column, every row the wire
        // touches there, plus a row either side for its soft edge.
        let low = middles.iter().max_by(|a, b| below(a.0, a.1).total_cmp(&below(b.0, b.1)))?.0 as usize;
        let half = (w / 16).max(1);
        let (c0, c1) = (low.saturating_sub(half), (low + half).min(w));
        let rows: Vec<usize> = (0..h).filter(|&y| (c0..c1).any(|x| alpha(x, y) > 0.0)).collect();
        let (r0, r1) = (rows.first()?.saturating_sub(1), (rows.last()? + 2).min(h));
        let mut strip = picture.clone();
        strip.rect.x += c0 as u32;
        strip.rect.y += r0 as u32;
        strip.rect.w = (c1 - c0) as u32;
        strip.rect.h = (r1 - r0) as u32;
        Some(Self { strip, sag })
    }

    /// The sag at `t` (0 at one end, 1 at the other), in tiles.
    pub fn sag_at(&self, t: f64) -> f64 {
        let f = t.clamp(0.0, 1.0) * (self.sag.len() - 1) as f64;
        let i = (f as usize).min(self.sag.len() - 2);
        let k = f - i as f64;
        self.sag[i] as f64 * (1.0 - k) + self.sag[i + 1] as f64 * k
    }

    /// The strip's thickness across the wire, in tiles.
    pub fn thickness(&self) -> f32 {
        self.strip.size_tiles()[1]
    }
}

/// The copper wire and its shadow (utility sprites `copper_wire`, `wire_shadow`).
#[derive(Clone, Debug)]
pub struct WirePictures {
    pub copper: Layer,
    pub shadow: Layer,
}

impl WirePictures {
    pub fn from_dump(dump: &Value) -> Option<Self> {
        let sprites = dump.get("utility-sprites")?.get("default")?;
        Some(Self {
            copper: single_layer(sprites.get("copper_wire")?)?,
            shadow: single_layer(sprites.get("wire_shadow")?)?,
        })
    }

    /// Reads both pictures from the install and measures them.
    pub fn measure(&self, install: &Install) -> Result<WireStyle> {
        let look = |l: &Layer| -> Result<WireLook> {
            let path = install.resolve(&l.rect.file)?;
            let img = image::open(&path).with_context(|| format!("decoding {}", path.display()))?.to_rgba8();
            let r = &l.rect;
            ensure!(r.x + r.w <= img.width() && r.y + r.h <= img.height(), "{}: rectangle outside the image", r.file);
            let px = image::imageops::crop_imm(&img, r.x, r.y, r.w, r.h).to_image();
            WireLook::measure(l, px.as_raw(), r.w, r.h).with_context(|| format!("{}: no wire found", r.file))
        };
        Ok(WireStyle { copper: look(&self.copper)?, shadow: look(&self.shadow)? })
    }
}

/// The measured wire pictures.
#[derive(Clone, Debug)]
pub struct WireStyle {
    pub copper: WireLook,
    pub shadow: WireLook,
}

/// Wires shorter than this hang less, in proportion (tiles; tuned against the game's screenshots:
/// a two-tile wire hangs about half as far as a long one).
const FULL_SAG_LENGTH: f64 = 3.0;

/// How much of the picture's sag a wire this long (tiles, end to end) hangs by.
pub fn sag_scale(length: f64) -> f64 {
    (length / FULL_SAG_LENGTH).clamp(0.0, 1.0)
}

/// One straight piece of a hanging wire: its middle and length (tiles), and its angle (radians,
/// clockwise from east on screen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WirePiece {
    pub centre: [f64; 2],
    pub length: f64,
    pub angle: f64,
}

/// The straight pieces of a wire from `a` to `b` (tiles) hanging along `down` (a unit vector: down
/// on screen for a wire, west for its shadow) by `look`'s sag times `scale` ([`sag_scale`]). More
/// pieces for longer wires, up to 16.
pub fn hang(a: [f64; 2], b: [f64; 2], down: [f64; 2], look: &WireLook, scale: f64, out: &mut Vec<WirePiece>) {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let n = ((length * 4.0).ceil() as usize).clamp(4, 16);
    let at = |i: usize| {
        let t = i as f64 / n as f64;
        let s = look.sag_at(t) * scale;
        [a[0] + (b[0] - a[0]) * t + down[0] * s, a[1] + (b[1] - a[1]) * t + down[1] * s]
    };
    let mut p = at(0);
    for i in 1..=n {
        let q = at(i);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        out.push(WirePiece {
            centre: [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
            length: dx.hypot(dy),
            angle: dy.atan2(dx),
        });
        p = q;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::graphics::{LayerKind, SpriteRect};

    fn layer(w: u32, h: u32, scale: f32) -> Layer {
        Layer {
            rect: SpriteRect { file: Arc::from("__core__/graphics/wire.png"), x: 10, y: 20, w, h },
            scale,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        }
    }

    /// A picture with a one-pixel line hanging in a V from row 2 at the ends to row 2 + depth.
    fn v_picture(w: u32, h: u32, depth: u32) -> Vec<u8> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        for x in 0..w {
            let from_end = x.min(w - 1 - x) as f64 / ((w - 1) as f64 / 2.0);
            let y = 2 + (from_end * depth as f64).round() as u32;
            px[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[200, 120, 0, 255]);
        }
        px
    }

    #[test]
    fn measures_sag_and_strip() {
        // 65 columns, sagging 32 pixels at scale 0.5: half a tile.
        let pic = layer(65, 40, 0.5);
        let look = WireLook::measure(&pic, &v_picture(65, 40, 32), 65, 40).unwrap();
        assert!(look.sag_at(0.0).abs() < 1e-6 && look.sag_at(1.0).abs() < 1e-6);
        assert!((look.sag_at(0.5) - 0.5).abs() < 0.01, "{}", look.sag_at(0.5));
        assert!((look.sag_at(0.25) - 0.25).abs() < 0.02, "{}", look.sag_at(0.25));
        // The strip sits round the lowest point (row 34), inside the picture's own rectangle.
        let r = &look.strip.rect;
        assert!(r.x >= 10 && r.x + r.w <= 75 && r.x <= 10 + 32 && r.x + r.w > 10 + 32);
        assert!(r.y >= 20 + 28 && r.y <= 20 + 34 && r.y + r.h > 20 + 34 && r.y + r.h <= 60);
    }

    #[test]
    fn rejects_empty_pictures() {
        let pic = layer(8, 8, 1.0);
        assert!(WireLook::measure(&pic, &[0; 8 * 8 * 4], 8, 8).is_none());
        assert!(WireLook::measure(&pic, &[0; 3], 8, 8).is_none());
    }

    fn flat_look(sag: f32) -> WireLook {
        // A parabola, `sag` tiles deep in the middle.
        let sag = (0..SAG_POINTS)
            .map(|i| {
                let t = i as f32 / (SAG_POINTS - 1) as f32;
                4.0 * t * (1.0 - t) * sag
            })
            .collect();
        WireLook { strip: layer(8, 4, 0.5), sag }
    }

    #[test]
    fn hangs_down_from_end_to_end() {
        let look = flat_look(0.7);
        let mut pieces = Vec::new();
        hang([0.0, 0.0], [8.0, 0.0], [0.0, 1.0], &look, sag_scale(8.0), &mut pieces);
        assert_eq!(pieces.len(), 16);
        // Joined end to end, from a to b.
        let start = |p: &WirePiece| {
            [p.centre[0] - p.angle.cos() * p.length / 2.0, p.centre[1] - p.angle.sin() * p.length / 2.0]
        };
        let end = |p: &WirePiece| {
            [p.centre[0] + p.angle.cos() * p.length / 2.0, p.centre[1] + p.angle.sin() * p.length / 2.0]
        };
        let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        assert!(close(start(&pieces[0]), [0.0, 0.0]));
        assert!(close(end(&pieces[15]), [8.0, 0.0]));
        for w in pieces.windows(2) {
            assert!(close(end(&w[0]), start(&w[1])));
        }
        // Lowest in the middle, by the full sag; going down, then up.
        assert!((end(&pieces[7])[1] - 0.7).abs() < 1e-3);
        assert!(pieces[0].angle > 0.0 && pieces[15].angle < 0.0);
    }

    #[test]
    fn upright_wires_hang_along_themselves() {
        // Hanging down along a wire that runs down: every piece points straight down.
        let look = flat_look(0.7);
        let mut pieces = Vec::new();
        hang([0.0, 0.0], [0.0, 10.0], [0.0, 1.0], &look, 1.0, &mut pieces);
        assert!(pieces.iter().all(|p| (p.angle - PI / 2.0).abs() < 1e-9 && p.centre[0] == 0.0));
        // Its shadow, hanging west, bows west.
        pieces.clear();
        hang([3.0, 0.0], [3.0, 10.0], [-1.0, 0.0], &look, 1.0, &mut pieces);
        assert!(pieces.iter().all(|p| p.centre[0] < 3.0));
    }

    #[test]
    fn short_wires_hang_less() {
        assert_eq!(sag_scale(30.0), 1.0);
        assert_eq!(sag_scale(3.0), 1.0);
        assert!((sag_scale(1.5) - 0.5).abs() < 1e-9);
        let mut pieces = Vec::new();
        hang([0.0, 0.0], [0.5, 0.0], [0.0, 1.0], &flat_look(0.7), sag_scale(0.5), &mut pieces);
        assert_eq!(pieces.len(), 4);
    }

    fn pole(n: usize) -> PoleWires {
        PoleWires { ends: vec![WireEnd { wire: [0.0, -2.5], shadow: [3.0, 0.0] }; n] }
    }

    #[test]
    fn poles_face_across_their_wires() {
        let p = pole(4);
        assert_eq!(p.facing([]), 0);
        // North-south wires: the first orientation; east-west: the third.
        assert_eq!(p.facing([[0.0, 5.0]]), 0);
        assert_eq!(p.facing([[0.0, -5.0], [0.0, 7.0]]), 0);
        assert_eq!(p.facing([[5.0, 0.0]]), 2);
        assert_eq!(p.facing([[-5.0, 0.0], [7.0, 0.0]]), 2);
        // Down-right on screen (north-west to south-east): the fourth; up-right: the second.
        assert_eq!(p.facing([[4.0, 4.0]]), 3);
        assert_eq!(p.facing([[-4.0, -4.0]]), 3);
        assert_eq!(p.facing([[4.0, -4.0]]), 1);
        // Steep wires count as upright.
        assert_eq!(p.facing([[2.0, 6.0]]), 0);
        // One picture: nothing to choose.
        assert_eq!(pole(1).facing([[5.0, 0.0]]), 0);
    }

    #[test]
    fn reads_connection_points() {
        let proto = serde_json::json!({
            "type": "electric-pole",
            "connection_points": [
                {"shadow": {"copper": [3.0, 0.1], "red": [3.4, 0.1]}, "wire": {"copper": [0, -2.5], "red": [0.4, -2.5]}},
                {"shadow": {"copper": {"x": 3.1, "y": 0.2}}, "wire": {"copper": {"x": 0.1, "y": -2.4}}},
            ]
        });
        let p = PoleWires::from_prototype(&proto).unwrap();
        assert_eq!(p.ends.len(), 2);
        assert_eq!(p.ends[0], WireEnd { wire: [0.0, -2.5], shadow: [3.0, 0.1] });
        assert_eq!(p.ends[1].wire, [0.1, -2.4]);
        let mut hidden = proto.clone();
        hidden["draw_copper_wires"] = false.into();
        assert!(PoleWires::from_prototype(&hidden).is_none());
        assert!(PoleWires::from_prototype(&serde_json::json!({"type": "lamp"})).is_none());
    }
}
