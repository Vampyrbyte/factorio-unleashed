//! Item graphics: how an item looks on a belt or in an inserter's hand (its picture variations, or
//! its icon), and a module's tier and tints for the machines' module slots. Read from the prototype
//! data: any prototype with a `stack_size` is an item, and nothing is keyed on a name.

use serde_json::Value;

use crate::graphics::{Layer, LayerKind, PIXELS_PER_TILE, SpriteRect, colour, num, resolve_variation};

/// How wide an icon is drawn on a belt or in a hand, in tiles.
pub const ICON_TILES: f32 = 0.5;
/// Item `pictures` are drawn at this fraction of their own scale on belts.
pub const PICTURE_SCALE: f32 = 0.5;

/// A module's look in a machine's or beacon's module slots.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleLook {
    pub tier: u32,
    pub art_style: String,
    /// `beacon_tint` primary, secondary, tertiary, quaternary; white where missing.
    pub tints: [[f32; 4]; 4],
}

/// An item's graphics: one list of layers per picture variation.
#[derive(Clone, Debug)]
pub struct ItemGraphics {
    /// One list of layers per picture variation (at least one).
    pub variations: Vec<Vec<Layer>>,
    /// Set for a module (a prototype with `tier`).
    pub module: Option<ModuleLook>,
}

impl ItemGraphics {
    /// The graphics of an item prototype. None when the prototype has no `stack_size` or nothing
    /// drawable.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        proto.get("stack_size")?;
        // Pictures first; when they resolve to nothing, the icons.
        let mut variations = proto.get("pictures").map(picture_variations).unwrap_or_default();
        if variations.is_empty() {
            variations = icon_variations(proto);
        }
        if variations.is_empty() {
            return None;
        }
        Some(Self { variations, module: module_look(proto) })
    }

    /// The layers of variation `n` (taken modulo the count).
    pub fn variation(&self, n: u32) -> &[Layer] {
        &self.variations[n as usize % self.variations.len()]
    }
}

/// The variations of an item's `pictures`: each element of an array is one variation, else one
/// variation per index of a `variation_count` (sheet or not), else just variation 0. Variations
/// that resolve to nothing are dropped, and every layer is drawn at `PICTURE_SCALE`.
fn picture_variations(pictures: &Value) -> Vec<Vec<Layer>> {
    let mut variations = Vec::new();
    let mut push = |picture: &Value, variation: u32| {
        let mut layers = Vec::new();
        if resolve_variation(picture, variation, &mut layers) {
            for l in &mut layers {
                l.scale *= PICTURE_SCALE;
                l.shift = l.shift.map(|s| s * PICTURE_SCALE);
            }
            variations.push(layers);
        }
    };
    if let Some(list) = pictures.as_array() {
        for picture in list {
            push(picture, 0);
        }
    } else {
        let count = num(pictures, "variation_count")
            .or_else(|| pictures.get("sheet").and_then(|s| num(s, "variation_count")))
            .map_or(1, |n| n.max(1.0) as u32);
        for k in 0..count {
            push(pictures, k);
        }
    }
    variations
}

/// The one variation of an item's `icons` (one layer per entry), else its `icon`. An entry
/// without its own `icon_size` takes the prototype's, then 64.
fn icon_variations(proto: &Value) -> Vec<Vec<Layer>> {
    let proto_size = num(proto, "icon_size");
    if let Some(icons) = proto.get("icons").and_then(Value::as_array) {
        let layers: Vec<Layer> = icons
            .iter()
            .filter_map(|entry| {
                let file = entry.get("icon")?.as_str()?;
                let size = num(entry, "icon_size").or(proto_size).unwrap_or(64.0) as u32;
                let mut layer = icon_layer(file, size);
                layer.tint = colour(entry.get("tint"));
                Some(layer)
            })
            .collect();
        if !layers.is_empty() {
            return vec![layers];
        }
    }
    match proto.get("icon").and_then(Value::as_str) {
        Some(file) => vec![vec![icon_layer(file, proto_size.unwrap_or(64.0) as u32)]],
        None => Vec::new(),
    }
}

/// One icon's layer: the full-size copy at the top-left of its file, drawn `ICON_TILES` wide.
fn icon_layer(file: &str, size: u32) -> Layer {
    let size = size.max(1);
    Layer {
        rect: SpriteRect { file: file.into(), x: 0, y: 0, w: size, h: size },
        scale: ICON_TILES * PIXELS_PER_TILE / size as f32,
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

/// A module's tier, art style and tints, when the prototype has a `tier`.
fn module_look(proto: &Value) -> Option<ModuleLook> {
    let tier = num(proto, "tier")? as u32;
    let art_style = proto.get("art_style").and_then(Value::as_str).unwrap_or("").to_string();
    let tint = proto.get("beacon_tint");
    let tints = ["primary", "secondary", "tertiary", "quaternary"].map(|key| colour(tint.and_then(|t| t.get(key))));
    Some(ModuleLook { tier, art_style, tints })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Whether two 2-vectors match to within a small error.
    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn single_icon_is_half_a_tile() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 100,
            "icon": "__base__/graphics/icons/iron-plate.png"
        }))
        .expect("an item");
        assert_eq!(g.variations.len(), 1);
        let layers = g.variation(0);
        assert_eq!(layers.len(), 1);
        let r = &layers[0].rect;
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 64, 64));
        assert!(near(layers[0].size_tiles(), [0.5, 0.5]));
        assert_eq!(layers[0].tint, [1.0; 4]);
        assert!(g.module.is_none());
    }

    #[test]
    fn icons_take_their_own_size_and_tint() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 50,
            "icons": [
                {"icon": "a.png", "icon_size": 32, "tint": [1, 0, 0, 1]},
                {"icon": "b.png"}
            ]
        }))
        .expect("an item");
        assert_eq!(g.variations.len(), 1);
        let layers = g.variation(0);
        assert_eq!(layers.len(), 2);
        assert!(near(layers[0].size_tiles(), [0.5, 0.5]));
        assert_eq!(layers[0].tint, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(layers[1].rect.w, 64);
        assert!(near(layers[1].size_tiles(), [0.5, 0.5]));
    }

    #[test]
    fn pictures_list_is_one_variation_each_at_half_scale() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 100,
            "pictures": [
                {"filename": "x.png", "size": 64, "scale": 0.5, "shift": [0.1, 0]},
                {"filename": "y.png", "size": 64, "scale": 0.5, "shift": [0.1, 0]}
            ]
        }))
        .expect("an item");
        assert_eq!(g.variations.len(), 2);
        for v in 0..2 {
            let layers = g.variation(v);
            assert_eq!(layers.len(), 1);
            assert!(near(layers[0].size_tiles(), [0.5, 0.5]));
            assert!(near(layers[0].shift, [0.05, 0.0]));
        }
        assert_eq!(&*g.variation(0)[0].rect.file, "x.png");
        assert_eq!(&*g.variation(1)[0].rect.file, "y.png");
    }

    #[test]
    fn sheet_variations_step_along_the_sheet_and_wrap() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 100,
            "pictures": {"sheet": {"filename": "s.png", "width": 32, "height": 32, "variation_count": 3}}
        }))
        .expect("an item");
        assert_eq!(g.variations.len(), 3);
        assert_eq!(g.variation(1)[0].rect.x, 32);
        assert_eq!(g.variation(4)[0].rect.x, 32);
    }

    #[test]
    fn module_has_tier_and_tints() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 50,
            "icon": "m.png",
            "tier": 2,
            "art_style": "vanilla",
            "beacon_tint": {"primary": [0.5, 0.5, 1, 1]}
        }))
        .expect("an item");
        assert_eq!(
            g.module,
            Some(ModuleLook {
                tier: 2,
                art_style: "vanilla".to_string(),
                tints: [[0.5, 0.5, 1.0, 1.0], [1.0; 4], [1.0; 4], [1.0; 4]],
            })
        );
    }

    #[test]
    fn icon_entries_without_a_size_take_the_prototype_s() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 50,
            "icon_size": 32,
            "icons": [{"icon": "a.png"}, {"icon": "b.png", "icon_size": 64}]
        }))
        .expect("an item");
        let layers = g.variation(0);
        assert_eq!((layers[0].rect.w, layers[0].rect.h), (32, 32));
        assert!(near(layers[0].size_tiles(), [0.5, 0.5]));
        assert_eq!(layers[1].rect.w, 64);
    }

    #[test]
    fn pictures_that_resolve_to_nothing_fall_back_to_icons() {
        let g = ItemGraphics::from_prototype(&json!({
            "stack_size": 50,
            "pictures": [{"size": 64}],
            "icon": "a.png"
        }))
        .expect("an item");
        assert_eq!(g.variations.len(), 1);
        assert_eq!(&*g.variation(0)[0].rect.file, "a.png");
        assert!(near(g.variation(0)[0].size_tiles(), [0.5, 0.5]));
    }

    #[test]
    fn no_stack_size_is_not_an_item() {
        assert!(ItemGraphics::from_prototype(&json!({"icon": "x.png"})).is_none());
    }

    #[test]
    fn nothing_drawable_is_none() {
        assert!(ItemGraphics::from_prototype(&json!({"stack_size": 10})).is_none());
    }
}
