//! The cursor box: the four corner brackets Factorio draws round the entity under the cursor (or
//! round the tile for building). Its pictures come from the dump's `utility-sprites`; the corners
//! are one picture each, turned to the four corners of the box.

use std::f64::consts::FRAC_PI_2;

use serde_json::Value;

use crate::graphics::{Layer, single_layer};

/// Factorio's cursor box: a whole-tile picture, and the corner brackets for boxes of other sizes.
#[derive(Debug, Clone)]
pub struct CursorBox {
    /// The picture for a box of exactly one tile (`is_whole_box`), centred on it.
    pub whole: Option<Layer>,
    /// The top-left corner brackets, by the largest box side they are for, smallest first.
    pub corners: Vec<(f32, Layer)>,
}

impl CursorBox {
    /// The box of `kind` ("regular", "electricity"...) from the dump's
    /// `utility-sprites.default.cursor_box`. None when absent or with no corners.
    pub fn from_dump_kind(dump: &Value, kind: &str) -> Option<Self> {
        let entries = dump.get("utility-sprites")?.get("default")?.get("cursor_box")?.get(kind)?.as_array()?;
        let mut whole = None;
        let mut corners = Vec::new();
        for entry in entries {
            let Some(layer) = entry.get("sprite").and_then(single_layer) else { continue };
            if entry.get("is_whole_box").and_then(Value::as_bool) == Some(true) {
                whole = Some(layer);
            } else if let Some(max) = entry.get("max_side_length").and_then(Value::as_f64) {
                corners.push((max as f32, layer));
            }
        }
        if corners.is_empty() {
            return None;
        }
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Self { whole, corners })
    }

    /// The regular cursor box: `from_dump_kind(dump, "regular")`.
    pub fn from_dump(dump: &Value) -> Option<Self> {
        Self::from_dump_kind(dump, "regular")
    }

    /// The corner for a box whose shorter side is `side` tiles: the first with `max >= side`, else
    /// the last.
    pub fn corner_for(&self, side: f64) -> &Layer {
        let side = side as f32;
        // `from_dump` only makes a cursor box with corners.
        let (_, layer) = self
            .corners
            .iter()
            .find(|(max, _)| *max >= side)
            .or(self.corners.last())
            .expect("a cursor box has corners");
        layer
    }
}

/// `utility-sprites.default.<name>` (a single sprite, such as `indication_arrow`) as a layer. None
/// when absent.
pub fn utility_layer(dump: &Value, name: &str) -> Option<Layer> {
    single_layer(dump.get("utility-sprites")?.get("default")?.get(name)?)
}

/// Where the corner sprite goes for each corner of the box `[x1, y1, x2, y2]` (tiles): (centre,
/// rotation in radians clockwise), top-left, top-right, bottom-right, bottom-left. The top-left
/// one is the corner point plus `shift`; each next one turns `shift` a quarter clockwise
/// (`[sx, sy] -> [-sy, sx]`) about its own corner point, with rotation `k * PI / 2`.
pub fn corner_places(b: [f64; 4], shift: [f32; 2]) -> [((f64, f64), f32); 4] {
    let [x1, y1, x2, y2] = b;
    let points = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)];
    let mut s = [shift[0] as f64, shift[1] as f64];
    let mut out = [((0.0, 0.0), 0.0); 4];
    for (k, &(px, py)) in points.iter().enumerate() {
        out[k] = ((px + s[0], py + s[1]), k as f32 * FRAC_PI_2 as f32);
        s = [-s[1], s[0]];
    }
    out
}

/// The border colours of the area tools, from their prototypes' selection tools (see [`AreaBorders::from_dump`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaBorders {
    /// The copy tool's border (`copy-paste-tool`'s `select`).
    pub copy: [f32; 4],
    /// The cut tool's border (`cut-paste-tool`'s `select`).
    pub cut: [f32; 4],
    /// The deconstruction planner's border (its `select`).
    pub deconstruct: [f32; 4],
    /// The border with Shift, which unmarks (the planner's `alt_select`).
    pub unmark: [f32; 4],
    /// The blueprint's border (the blueprint's `select`).
    pub blueprint: [f32; 4],
    /// The blueprint's border with Shift (its `alt_select`).
    pub blueprint_shift: [f32; 4],
    /// The upgrade planner's border (its `select`).
    pub upgrade: [f32; 4],
    /// The upgrade planner's border with Shift, which takes the marks off (its `alt_select`).
    pub upgrade_cancel: [f32; 4],
    /// The upgrade planner's border for a downgrade (its `reverse_select`).
    pub downgrade: [f32; 4],
}

impl Default for AreaBorders {
    /// White for each, as the game draws a tool whose border the dump doesn't give.
    fn default() -> Self {
        Self {
            copy: [1.0; 4],
            cut: [1.0; 4],
            deconstruct: [1.0; 4],
            unmark: [1.0; 4],
            blueprint: [1.0; 4],
            blueprint_shift: [1.0; 4],
            upgrade: [1.0; 4],
            upgrade_cancel: [1.0; 4],
            downgrade: [1.0; 4],
        }
    }
}

impl AreaBorders {
    /// The colours from the dump: `border_color` of each tool's `select` (or `alt_select` for the unmarking one, and
    /// `reverse_select` for the downgrade), read from its prototype's type and name. A colour that is missing stays
    /// white.
    pub fn from_dump(dump: &Value) -> Self {
        let border = |kind: &str, name: &str, field: &str| {
            dump.get(kind)
                .and_then(|k| k.get(name))
                .and_then(|p| p.get(field))
                .and_then(|f| f.get("border_color"))
                .and_then(crate::building::colour)
        };
        let white = Self::default();
        Self {
            copy: border("copy-paste-tool", "copy-paste-tool", "select").unwrap_or(white.copy),
            cut: border("copy-paste-tool", "cut-paste-tool", "select").unwrap_or(white.cut),
            deconstruct: border("deconstruction-item", "deconstruction-planner", "select").unwrap_or(white.deconstruct),
            unmark: border("deconstruction-item", "deconstruction-planner", "alt_select").unwrap_or(white.unmark),
            blueprint: border("blueprint", "blueprint", "select").unwrap_or(white.blueprint),
            blueprint_shift: border("blueprint", "blueprint", "alt_select").unwrap_or(white.blueprint_shift),
            upgrade: border("upgrade-item", "upgrade-planner", "select").unwrap_or(white.upgrade),
            upgrade_cancel: border("upgrade-item", "upgrade-planner", "alt_select").unwrap_or(white.upgrade_cancel),
            downgrade: border("upgrade-item", "upgrade-planner", "reverse_select").unwrap_or(white.downgrade),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use serde_json::json;

    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// The dump's six `regular` entries (the whole box and five corners), as the dump writes them.
    fn dump() -> Value {
        let sprite = |x: u32, shift: [f64; 2]| {
            json!({"filename": "__core__/graphics/cursor-boxes.png", "width": 64, "height": 64,
                   "scale": 0.5, "x": x, "y": 0, "shift": shift})
        };
        json!({"utility-sprites": {"default": {"cursor_box": {"regular": [
            {"sprite": {"filename": "__core__/graphics/cursor-boxes-32x32.png", "width": 64, "height": 64,
                        "scale": 0.5, "x": 0, "y": 0, "shift": [0, 0]},
             "is_whole_box": true, "side_length": 1, "side_height": 1},
            {"sprite": sprite(256, [0.46875, 0.46875]), "max_side_length": 0.4},
            {"sprite": sprite(192, [0.5, 0.5]), "max_side_length": 0.7},
            {"sprite": sprite(128, [0.5, 0.5]), "max_side_length": 1.05},
            {"sprite": sprite(64, [0.5, 0.5]), "max_side_length": 3.5},
            {"sprite": sprite(0, [0.5, 0.5]), "max_side_length": 4},
        ]}}}})
    }

    #[test]
    fn corner_places_turns_the_shift_about_each_corner() {
        let places = corner_places([0.0, 0.0, 2.0, 1.0], [0.5, 0.5]);
        let expected = [((0.5, 0.5), 0.0), ((1.5, 0.5), PI / 2.0), ((1.5, 0.5), PI), ((0.5, 0.5), 3.0 * PI / 2.0)];
        for (got, want) in places.iter().zip(expected) {
            assert!(close(got.0.0, want.0.0) && close(got.0.1, want.0.1), "centre {:?} != {:?}", got.0, want.0);
            assert!((got.1 - want.1).abs() < 1e-6, "rotation {} != {}", got.1, want.1);
        }
    }

    #[test]
    fn from_dump_reads_the_whole_box_and_sorted_corners() {
        let cursor = CursorBox::from_dump(&dump()).expect("a cursor box");
        assert!(cursor.whole.is_some());
        assert_eq!(cursor.corners.len(), 5);
        assert_eq!(cursor.corner_for(0.3).rect.x, 256);
        assert_eq!(cursor.corner_for(0.7).rect.x, 192);
        assert_eq!(cursor.corner_for(2.0).rect.x, 64);
        assert_eq!(cursor.corner_for(9.0).rect.x, 0);
    }

    #[test]
    fn from_dump_without_a_cursor_box_is_none() {
        assert!(CursorBox::from_dump(&json!({})).is_none());
    }

    #[test]
    fn utility_layer_reads_a_named_sprite() {
        let dump = json!({"utility-sprites": {"default": {"indication_arrow": {
            "filename": "__core__/graphics/arrows/indication-arrow.png", "width": 64, "height": 64,
            "scale": 0.5}}}});
        let arrow = utility_layer(&dump, "indication_arrow").expect("an arrow");
        assert_eq!(arrow.size_tiles(), [1.0, 1.0]);
        assert!(utility_layer(&dump, "indication_line").is_none());
    }

    #[test]
    fn from_dump_kind_reads_each_kind_on_its_own() {
        let mut dump = dump();
        let regular = dump["utility-sprites"]["default"]["cursor_box"]["regular"].clone();
        let mut electricity = regular;
        for entry in electricity.as_array_mut().expect("a list") {
            let x = entry["sprite"]["x"].as_u64().expect("an x");
            entry["sprite"]["x"] = json!(x + 1000);
        }
        dump["utility-sprites"]["default"]["cursor_box"]["electricity"] = electricity;
        let regular = CursorBox::from_dump_kind(&dump, "regular").expect("a regular box");
        let power = CursorBox::from_dump_kind(&dump, "electricity").expect("an electricity box");
        assert_eq!(regular.corner_for(0.3).rect.x, 256);
        assert_eq!(power.corner_for(0.3).rect.x, 1256);
        assert!(CursorBox::from_dump_kind(&dump, "copy").is_none());
    }

    #[test]
    fn from_dump_kind_reads_the_pair_box() {
        let mut dump = dump();
        let regular = dump["utility-sprites"]["default"]["cursor_box"]["regular"].clone();
        assert!(CursorBox::from_dump_kind(&dump, "pair").is_none());
        dump["utility-sprites"]["default"]["cursor_box"]["pair"] = regular;
        assert!(CursorBox::from_dump_kind(&dump, "pair").is_some());
    }

    #[test]
    fn area_borders_read_each_tool_and_scale_255_colours() {
        let dump = json!({
            "copy-paste-tool": {
                "copy-paste-tool": {"select": {"border_color": [1, 1, 1]}},
                "cut-paste-tool": {"select": {"border_color": [0, 0.5, 1]}}
            },
            "deconstruction-item": {
                "deconstruction-planner": {
                    "select": {"border_color": [255, 24, 24]},
                    "alt_select": {"border_color": [255, 128, 0]}
                }
            }
        });
        let b = AreaBorders::from_dump(&dump);
        assert_eq!(b.copy, [1.0; 4]);
        assert_eq!(b.cut, [0.0, 0.5, 1.0, 1.0], "a colour of 0 to 1 is kept as it is");
        assert_eq!(b.deconstruct, [1.0, 24.0 / 255.0, 24.0 / 255.0, 1.0]);
        assert_eq!(b.unmark, [1.0, 128.0 / 255.0, 0.0, 1.0]);
    }

    #[test]
    fn planner_borders_read_select_alt_select_and_reverse_select() {
        let dump = json!({
            "blueprint": {"blueprint": {
                "select": {"border_color": [0, 1, 0]},
                "alt_select": {"border_color": [1, 1, 0]}
            }},
            "upgrade-item": {"upgrade-planner": {
                "select": {"border_color": [0, 1, 0.5]},
                "alt_select": {"border_color": [255, 0, 0]},
                "reverse_select": {"border_color": [1, 0.5, 0]}
            }}
        });
        let b = AreaBorders::from_dump(&dump);
        assert_eq!(b.blueprint, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(b.blueprint_shift, [1.0, 1.0, 0.0, 1.0]);
        assert_eq!(b.upgrade, [0.0, 1.0, 0.5, 1.0]);
        assert_eq!(b.upgrade_cancel, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(b.downgrade, [1.0, 0.5, 0.0, 1.0]);
        assert_eq!(b.copy, [1.0; 4], "the others are as they were");
    }

    #[test]
    fn area_borders_are_white_without_their_data() {
        let b = AreaBorders::from_dump(&json!({"copy-paste-tool": {"copy-paste-tool": {"select": {}}}}));
        assert_eq!(b, AreaBorders::default());
        assert_eq!(AreaBorders::from_dump(&json!({})), AreaBorders::default());
    }
}
