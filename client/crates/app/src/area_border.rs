//! The border of an area tool's drag: four thin edges round the drag's rectangle, drawn over the world and under the
//! windows. The edges' places are worked out by `area::border`; this draws them through `ui`, and is made again only
//! when the rectangle, the colour or the scale has changed.

use unleashed_render::{Renderer, UiQuad};

use crate::ui::Ui;

/// The border's width in window pixels at window scale 1.
const WIDTH: f64 = 1.0;

/// The drag's border as it was last drawn: its rectangle (window pixels), its colour and the window scale.
#[derive(Clone, Debug, PartialEq)]
struct BorderKey {
    rect: [f64; 4],
    tint: [f32; 4],
    scale: f64,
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
            for edge in crate::area::border(rect, WIDTH * scale) {
                Ui::fill(&mut self.quads, edge, white, tint);
            }
        }
        self.drawn = Some(key);
        true
    }

    /// The border's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}
