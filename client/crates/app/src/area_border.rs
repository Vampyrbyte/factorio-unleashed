//! The border of an area tool's drag: four thin edges round the drag's rectangle, drawn over the world and under the
//! windows. The edges' places are worked out by `area::border`; this draws them through `ui`, and is made again only
//! when the rectangle, the colour or the scale has changed.

use unleashed_render::{Renderer, UiQuad, UiRegion};

use crate::ui::Ui;

/// The border's width in window pixels at window scale 1.
const WIDTH: f64 = 2.0;

/// The drag's border as it was last drawn: its rectangle (window pixels), its colour and the window scale.
#[derive(Clone, Debug, PartialEq)]
struct BorderKey {
    rect: [f64; 4],
    tint: [f32; 4],
    scale: f64,
}

/// The quads of the four edges of a border `width` pixels wide round `rect` (window pixels), in `tint`.
fn edge_quads(rect: [f64; 4], tint: [f32; 4], width: f64, white: UiRegion) -> Vec<UiQuad> {
    let mut quads = Vec::new();
    for edge in crate::area::border(rect, width) {
        Ui::fill(&mut quads, edge, white, tint);
    }
    quads
}

/// The border of the drag in progress, drawn with the quads of the interface.
#[derive(Default)]
pub struct AreaBorder {
    drawn: Option<BorderKey>,
    quads: Vec<UiQuad>,
}

impl AreaBorder {
    /// Draws the border round `shown` (the drag's rectangle in window pixels, and its colour) at window scale `scale`;
    /// nothing when `shown` is None. True when the drawing changed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        shown: Option<([f64; 4], [f32; 4])>,
        scale: f64,
    ) -> bool {
        let Some((rect, tint)) = shown else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = BorderKey { rect, tint, scale };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        if let Some(white) = ui.white(renderer) {
            self.quads = edge_quads(rect, tint, WIDTH * scale, white);
        }
        self.drawn = Some(key);
        true
    }

    /// The border's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_quads_are_no_thicker_than_the_width() {
        let white = UiRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let quads = edge_quads([100.0, 200.0, 400.0, 500.0], [1.0; 4], 1.0, white);
        let sizes: Vec<[f32; 2]> = quads.iter().map(|q| q.size).collect();
        assert_eq!(sizes, vec![[300.0, 1.0], [300.0, 1.0], [1.0, 300.0], [1.0, 300.0]]);
        let at: Vec<[f32; 2]> = quads.iter().map(|q| q.at).collect();
        assert_eq!(at, vec![[100.0, 200.0], [100.0, 499.0], [100.0, 200.0], [399.0, 200.0]], "at the corners");
        let thick = edge_quads([0.0, 0.0, 50.0, 50.0], [1.0; 4], 2.0, white);
        assert!(thick.iter().all(|q| q.size[0] <= 50.0 && q.size[1] <= 50.0 && q.size.contains(&2.0)));
    }

    #[test]
    fn the_border_is_two_pixels_wide_at_scale_one() {
        // The game's border is two screen pixels wide at interface scale 1, so the drawn edges use that width.
        let white = UiRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let quads = edge_quads([100.0, 200.0, 400.0, 500.0], [1.0; 4], WIDTH, white);
        assert!(quads.iter().all(|q| q.size[0] == 2.0 || q.size[1] == 2.0));
        assert_eq!(quads.iter().map(|q| q.size[1]).filter(|h| *h == 2.0).count(), 2, "the top and bottom edges");
    }
}
