//! Lamps and the day/night look. What a lamp draws while lit (its picture and its light), and the
//! day/night colour table: Factorio's night table is read as a per-channel multiply, so its average
//! ratio of output to input per channel is the night tint, blended in by the table's weight at the
//! time of day.

use anyhow::{Context, Result};
use serde_json::Value;

use crate::Install;
use crate::graphics::{Layer, Selector, colour, num, resolve, single_layer, vec2};

/// A light: its picture drawn `size` tiles across, centred on the entity plus `shift`.
#[derive(Clone, Debug)]
pub struct LightDef {
    pub picture: Layer,
    pub size: f32,
    pub intensity: f32,
    pub color: [f32; 3],
    pub shift: [f32; 2],
}

/// What a lamp draws while lit, and the darkness at which it switches.
#[derive(Clone, Debug)]
pub struct LampGraphics {
    /// `picture_on`'s layers (drawn over the lamp, and as light at night).
    pub picture_on: Vec<Layer>,
    pub light: Option<LightDef>,
    pub darkness_on: f32,
    pub darkness_off: f32,
}

impl LightDef {
    /// From a `light` value (an object, or an array whose first object is used). The picture is
    /// its own `picture` (via `single_layer`) or else `default_picture`; None without either.
    pub fn from_value(v: &Value, default_picture: Option<&Layer>) -> Option<Self> {
        let v = match v {
            Value::Array(items) => items.first()?,
            _ => v,
        };
        let size = num(v, "size")? as f32;
        let picture = v.get("picture").and_then(single_layer).or_else(|| default_picture.cloned())?;
        let c = colour(v.get("color"));
        Some(Self {
            picture,
            size,
            intensity: num(v, "intensity").unwrap_or(1.0) as f32,
            color: [c[0], c[1], c[2]],
            shift: vec2(v.get("shift")),
        })
    }
}

impl LampGraphics {
    /// From a lamp prototype. None when it has neither a `picture_on` nor a `light` to draw.
    pub fn from_prototype(proto: &Value, default_light: Option<&Layer>) -> Option<Self> {
        let mut picture_on = Vec::new();
        if let Some(p) = proto.get("picture_on") {
            resolve(p, Selector::default(), &mut picture_on);
        }
        let light = proto.get("light").and_then(|l| LightDef::from_value(l, default_light));
        if picture_on.is_empty() && light.is_none() {
            return None;
        }
        Some(Self {
            picture_on,
            light,
            darkness_on: num(proto, "darkness_for_all_lamps_on").unwrap_or(0.5) as f32,
            darkness_off: num(proto, "darkness_for_all_lamps_off").unwrap_or(0.3) as f32,
        })
    }
}

/// The day/night colour table: how much of the night table shows at each time of day.
#[derive(Clone, Debug, PartialEq)]
pub struct DaytimeLut {
    /// (daytime, weight) in the data's order: weight 0 for "identity", 1 for any other file.
    pub stops: Vec<(f32, f32)>,
    /// The first file that isn't "identity" (the night table), if any.
    pub night_file: Option<String>,
}

impl DaytimeLut {
    /// From the dump (`utility-constants.default.daytime_color_lookup`). None when missing or empty.
    pub fn from_dump(dump: &Value) -> Option<Self> {
        let entries = dump.get("utility-constants")?.get("default")?.get("daytime_color_lookup")?.as_array()?;
        let mut stops = Vec::new();
        let mut night_file = None;
        for entry in entries {
            let (Some(t), Some(file)) = (entry.get(0).and_then(Value::as_f64), entry.get(1).and_then(Value::as_str))
            else {
                continue;
            };
            let is_night = file != "identity";
            if is_night && night_file.is_none() {
                night_file = Some(file.to_string());
            }
            stops.push((t as f32, if is_night { 1.0 } else { 0.0 }));
        }
        (!stops.is_empty()).then_some(Self { stops, night_file })
    }

    /// The night table's weight at `daytime`, taken modulo 1. Before the first stop and after the
    /// last, the nearest stop's weight; between two stops, linear.
    pub fn weight(&self, daytime: f32) -> f32 {
        let t = daytime.rem_euclid(1.0);
        // The last stop at or before `t`; its successor (if any) lies after `t`.
        let Some(i) = self.stops.iter().rposition(|s| s.0 <= t) else {
            return self.stops.first().map_or(0.0, |s| s.1);
        };
        let (a, b) = (self.stops[i], self.stops.get(i + 1));
        match b {
            None => a.1,
            Some(b) => a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0),
        }
    }
}

/// A colour table's average ratio of output to input, per channel (RGBA8 pixels, `w` x `h`).
///
/// The input of the pixel at (x, y) is red `(x % 16) * 17`, green `y * 17` and blue `(x / 16) * 17`,
/// so a table of 16 slices of 16 x 16 covers the colour cube. A channel with no input is 1.
pub fn night_tint(rgba: &[u8], w: u32, h: u32) -> [f32; 3] {
    let (w, h) = (w as usize, h as usize);
    // Per channel: (sum of output, sum of input).
    let mut sums = [(0.0f64, 0.0f64); 3];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let Some(px) = rgba.get(i..i + 3) else { continue };
            let input = [(x % 16) * 17, y * 17, (x / 16) * 17];
            for ((sum, out), inp) in sums.iter_mut().zip(px).zip(input) {
                sum.0 += *out as f64;
                sum.1 += inp as f64;
            }
        }
    }
    sums.map(|(out, inp)| if inp > 0.0 { (out / inp) as f32 } else { 1.0 })
}

/// Reads a colour table image from the install (`install.resolve(file)`, then `image::open`).
pub fn load_lut(install: &Install, file: &str) -> Result<image::RgbaImage> {
    let path = install.resolve(file)?;
    Ok(image::open(&path).with_context(|| format!("decoding {}", path.display()))?.to_rgba8())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn small_lamp() -> Value {
        json!({
            "type": "lamp",
            "name": "small-lamp",
            "collision_box": [[-0.15, -0.15], [0.15, 0.15]],
            "picture_off": {"filename": "__base__/graphics/entity/small-lamp/lamp-dark.png", "width": 90, "height": 78, "shift": [0, -0.21875], "scale": 0.5},
            "picture_on": {"filename": "__base__/graphics/entity/small-lamp/lamp-light.png", "width": 90, "height": 78, "shift": [0, -0.21875], "scale": 0.5},
            "darkness_for_all_lamps_on": 0.5,
            "darkness_for_all_lamps_off": 0.3,
            "light": {"intensity": 0.9, "size": 40, "color": [1, 1, 1]}
        })
    }

    fn light_medium() -> Value {
        json!({"filename": "__core__/graphics/light-medium.png", "width": 300, "height": 300, "flags": ["light"], "priority": "extra-high"})
    }

    fn default_light() -> Layer {
        single_layer(&light_medium()).unwrap()
    }

    fn daytime_lookup() -> Value {
        json!([
            [0, "identity"],
            [0.15, "identity"],
            [0.2, "identity"],
            [0.45, "__core__/graphics/color_luts/lut-night.png"],
            [0.55, "__core__/graphics/color_luts/lut-night.png"],
            [0.8, "identity"],
            [0.85, "identity"]
        ])
    }

    /// A 256 x 16 colour table: the identity, or each byte halved.
    fn table(halve: bool) -> Vec<u8> {
        let mut px = Vec::with_capacity(256 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..256u32 {
                for c in [(x % 16) * 17, y * 17, (x / 16) * 17] {
                    px.push(if halve { (c / 2) as u8 } else { c as u8 });
                }
                px.push(255);
            }
        }
        px
    }

    #[test]
    fn small_lamp_light_and_picture() {
        let lamp = LampGraphics::from_prototype(&small_lamp(), Some(&default_light())).unwrap();
        assert_eq!(lamp.picture_on.len(), 1);
        assert_eq!(lamp.picture_on[0].rect.w, 90);
        let light = lamp.light.as_ref().unwrap();
        assert_eq!(light.size, 40.0);
        assert_eq!(light.intensity, 0.9);
        assert_eq!(light.color, [1.0, 1.0, 1.0]);
        assert_eq!(light.picture.rect.w, 300);
        assert_eq!(lamp.darkness_on, 0.5);
        assert_eq!(lamp.darkness_off, 0.3);
    }

    #[test]
    fn light_array_uses_first_object() {
        let v = json!([{"size": 10}, {"size": 20}]);
        let light = LightDef::from_value(&v, Some(&default_light())).unwrap();
        assert_eq!(light.size, 10.0);
        assert!(LightDef::from_value(&json!([]), Some(&default_light())).is_none());
    }

    #[test]
    fn light_with_own_picture() {
        let v = json!({"size": 4, "picture": {"filename": "__base__/x.png", "width": 64, "height": 64}});
        let light = LightDef::from_value(&v, Some(&default_light())).unwrap();
        assert_eq!(light.picture.rect.w, 64);
        assert_eq!(light.color, [1.0, 1.0, 1.0]);
        assert_eq!(light.intensity, 1.0);
    }

    #[test]
    fn light_without_any_picture_is_none() {
        let v = json!({"size": 4});
        assert!(LightDef::from_value(&v, None).is_none());
    }

    #[test]
    fn lamp_without_darkness_fields_uses_defaults() {
        let mut proto = small_lamp();
        proto.as_object_mut().unwrap().retain(|k, _| !k.starts_with("darkness"));
        let lamp = LampGraphics::from_prototype(&proto, Some(&default_light())).unwrap();
        assert_eq!(lamp.darkness_on, 0.5);
        assert_eq!(lamp.darkness_off, 0.3);
    }

    #[test]
    fn lamp_with_neither_picture_nor_light_is_none() {
        let proto = json!({"type": "lamp", "picture_off": {"filename": "__base__/x.png", "width": 8, "height": 8}});
        assert!(LampGraphics::from_prototype(&proto, Some(&default_light())).is_none());
    }

    #[test]
    fn daytime_lut_stops_and_weights() {
        let dump = json!({"utility-constants": {"default": {"daytime_color_lookup": daytime_lookup()}}});
        let lut = DaytimeLut::from_dump(&dump).unwrap();
        assert_eq!(lut.stops.len(), 7);
        assert_eq!(lut.night_file.as_deref(), Some("__core__/graphics/color_luts/lut-night.png"));
        assert_eq!(lut.weight(0.5), 1.0);
        assert!((lut.weight(0.325) - 0.5).abs() < 1e-5);
        assert_eq!(lut.weight(0.1), 0.0);
        assert_eq!(lut.weight(0.9), 0.0);
        assert_eq!(lut.weight(1.5), 1.0);
        assert!((lut.weight(0.675) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn daytime_lut_skips_malformed_entries() {
        let dump = json!({"utility-constants": {"default": {"daytime_color_lookup": [
            [0.0, "identity"], "oops", [0.5], [0.6, 7], [0.5, "night.png"]
        ]}}});
        let lut = DaytimeLut::from_dump(&dump).unwrap();
        assert_eq!(lut.stops, vec![(0.0, 0.0), (0.5, 1.0)]);
        assert_eq!(lut.night_file.as_deref(), Some("night.png"));
        assert!(DaytimeLut::from_dump(&json!({})).is_none());
        let empty = json!({"utility-constants": {"default": {"daytime_color_lookup": []}}});
        assert!(DaytimeLut::from_dump(&empty).is_none());
    }

    #[test]
    fn night_tint_of_identity_is_one() {
        let tint = night_tint(&table(false), 256, 16);
        for c in tint {
            assert!((c - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn night_tint_of_halved_table_is_half() {
        let tint = night_tint(&table(true), 256, 16);
        for c in tint {
            assert!((c - 0.498).abs() < 0.01, "{c}");
        }
    }

    #[test]
    fn graphics_db_reads_lamps_and_lut() {
        let dump = json!({
            "lamp": {"small-lamp": small_lamp()},
            "utility-sprites": {"default": {"light_medium": light_medium()}},
            "utility-constants": {"default": {"daytime_color_lookup": daytime_lookup()}}
        });
        let db = crate::GraphicsDb::from_dump(&dump);
        let g = db.entities.get("small-lamp").unwrap();
        let lamp = g.lamp.as_ref().unwrap();
        assert_eq!(lamp.light.as_ref().unwrap().picture.rect.w, 300);
        assert!(db.daytime_lut.is_some());
        assert!(db.night_tint.is_none());
    }
}
