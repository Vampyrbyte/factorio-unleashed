//! The minimap: the character's surroundings in a small frame at the window's top right, drawn from the same charts as
//! the map view and never darkened. Its layout, zoom and hit test are pure; the frame is drawn through `ui` with the
//! interface's styles, and is made again only when it has changed. Its picture and dot are quads of the chart pass
//! (see `map_view`), drawn between the interface's quads.

use unleashed_assets::gui::{GuiDb, Look};
use unleashed_render::{PIXELS_PER_TILE_AT_ZOOM_1, UiQuad, UiRegion};

use crate::ui::Ui;

/// The frame's side at interface scale 1 (px), and the picture's side inside it.
pub const FRAME: f64 = 240.0;
pub const PICTURE: f64 = 224.0;

/// The zoom at notch 0, where the minimap starts: 1/64, half a pixel a tile at interface scale 1.
const START: f64 = 1.0 / 64.0;

/// The notches the zoom can take: 1/1024 (notch -12) to 1/16 (notch 6), each a factor of 2^(1/3).
pub const MIN_NOTCH: i32 = -12;
pub const MAX_NOTCH: i32 = 6;

/// The zoom at `notch` notches from the start.
pub fn zoom(notch: i32) -> f64 {
    START * 2f64.powf(f64::from(notch) / 3.0)
}

/// What a wheel notch over the minimap does: with Shift, the notch after it (up zooms in), kept within the limits.
/// Without Shift None: the wheel zooms the world, as it does everywhere else.
pub fn wheel(notch: i32, up: bool, shift: bool) -> Option<i32> {
    shift.then(|| (notch + if up { 1 } else { -1 }).clamp(MIN_NOTCH, MAX_NOTCH))
}

/// Window pixels a tile is at `notch`, at interface scale `scale`.
pub fn pixels_per_tile(notch: i32, scale: f64) -> f64 {
    PIXELS_PER_TILE_AT_ZOOM_1 * zoom(notch) * scale
}

/// The width of the frame's border, which its style draws outside its rectangle.
const BORDER: f64 = 4.0;

/// Where the minimap's frame and picture are, in window pixels, at one window size and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    frame: [f64; 4],
    picture: [f64; 4],
}

impl Layout {
    /// The frame in the top right corner of a window of `window` pixels, at interface scale `scale`, its border just
    /// inside the window, with the picture in its middle.
    pub fn new(window: (u32, u32), scale: f64) -> Self {
        let side = FRAME * scale;
        let border = BORDER * scale;
        let x = f64::from(window.0) - side - border;
        let inset = (FRAME - PICTURE) / 2.0 * scale;
        let picture = PICTURE * scale;
        Self { scale, frame: [x, border, side, side], picture: [x + inset, border + inset, picture, picture] }
    }

    /// The frame's rectangle (x, y, width, height).
    pub fn frame(&self) -> [f64; 4] {
        self.frame
    }

    /// The picture's rectangle, in whole window pixels: the chart panel's rectangle.
    pub fn picture_px(&self) -> [u32; 4] {
        let [x, y, w, h] = self.picture;
        [x.round() as u32, y.round() as u32, w.round() as u32, h.round() as u32]
    }

    /// The same layout moved by `dx` and `dy` interface pixels (times the scale): to the left with a negative `dx`, down
    /// with a positive `dy`. The map's window moves the minimap into its hole this way.
    pub fn moved(self, dx: f64, dy: f64) -> Layout {
        let (x, y) = (dx * self.scale, dy * self.scale);
        let shift = |r: [f64; 4]| [r[0] + x, r[1] + y, r[2], r[3]];
        Layout { frame: shift(self.frame), picture: shift(self.picture), ..self }
    }

    /// Whether the point (window pixels) is on the frame, the whole of it.
    pub fn hit(&self, point: (f64, f64)) -> bool {
        let [x, y, w, h] = self.frame;
        point.0 >= x && point.0 < x + w && point.1 >= y && point.1 < y + h
    }
}

/// The minimap as it was last drawn: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    hovered: bool,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
    white: Option<UiRegion>,
}

/// The minimap's frame as quads of the interface.
#[derive(Default)]
pub struct Minimap {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Minimap {
    /// Draws the frame for `shown` (its layout, and whether the mouse is on it), or clears it when `shown` is None.
    /// Nothing is drawn without the interface's styles. True when the drawing changed.
    /// `white` is the interface's white pixel (`Ui::white`).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        gui: Option<&GuiDb>,
        shown: Option<(Layout, bool)>,
        white: Option<UiRegion>,
    ) -> bool {
        let (Some(gui), Some((layout, hovered))) = (gui, shown) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = Key { layout, hovered, arrivals: ui.arrivals, white };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, gui, &layout, hovered, white, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The frame's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The frame's look, black inside it, then the coloured inner shadow of the minimap's hovered slot over the black when
/// the mouse is on it. The picture is drawn over the middle, so that shows as an edge.
fn draw(ui: &mut Ui, gui: &GuiDb, layout: &Layout, hovered: bool, white: Option<UiRegion>, out: &mut Vec<UiQuad>) {
    let s = layout.scale;
    if let Some(frame) = gui.frames.get("minimap_frame") {
        ui.look(out, &frame.look, layout.frame(), s);
    }
    // The picture stands in black, and the hovered slot's shadow lies over the black.
    if let Some(white) = white {
        Ui::fill(out, layout.frame(), white, [0.0, 0.0, 0.0, 1.0]);
    }
    if hovered && let Some(style) = gui.buttons.get("minimap_slot") {
        let edge = Look { shadow: style.hovered.shadow.clone(), ..Look::default() };
        ui.look(out, &edge, layout.frame(), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_is_in_the_top_right_corner_and_the_picture_in_its_middle() {
        let at_one = Layout::new((1856, 1016), 1.0);
        assert_eq!(at_one.frame(), [1612.0, 4.0, 240.0, 240.0]);
        assert_eq!(at_one.picture_px(), [1620, 12, 224, 224], "8 pixels in on each side");
        let at_two = Layout::new((1856, 1016), 2.0);
        assert_eq!(at_two.frame(), [1368.0, 8.0, 480.0, 480.0], "twice the size at scale 2");
        assert_eq!(at_two.picture_px(), [1384, 24, 448, 448]);
    }

    #[test]
    fn moved_shifts_the_frame_and_the_picture_by_interface_pixels() {
        let moved = Layout::new((1856, 1016), 1.0).moved(-12.0, 40.0);
        assert_eq!(moved.frame(), [1600.0, 44.0, 240.0, 240.0], "12 left and 40 down");
        assert_eq!(moved.picture_px(), [1608, 52, 224, 224]);
        let two = Layout::new((1856, 1016), 2.0).moved(-12.0, 40.0);
        assert_eq!(two.frame(), [1344.0, 88.0, 480.0, 480.0], "the offsets are scaled too");
    }

    #[test]
    fn the_hit_is_the_whole_frame_and_nothing_beyond() {
        let layout = Layout::new((1856, 1016), 1.0);
        assert!(layout.hit((1612.0, 4.0)), "the top left corner");
        assert!(layout.hit((1851.0, 243.0)), "the bottom right pixel");
        assert!(!layout.hit((1611.0, 10.0)), "just left of it");
        assert!(!layout.hit((1700.0, 244.0)), "just below it");
        let two = Layout::new((1856, 1016), 2.0);
        assert!(two.hit((1400.0, 400.0)), "the frame at scale 2 is bigger");
        assert!(!two.hit((1400.0, 500.0)));
    }

    #[test]
    fn the_zoom_starts_at_a_sixty_fourth_and_steps_by_two_to_the_third() {
        assert_eq!(zoom(0), 1.0 / 64.0);
        assert!((zoom(3) - 1.0 / 32.0).abs() < 1e-12, "three notches up is a factor of two");
        assert!((zoom(-3) - 1.0 / 128.0).abs() < 1e-12);
        assert!((zoom(MIN_NOTCH) - 1.0 / 1024.0).abs() < 1e-12, "the smallest, 1/1024");
        assert!((zoom(MAX_NOTCH) - 1.0 / 16.0).abs() < 1e-12, "the largest, 1/16");
        // Half a pixel a tile at the start, at scale 1.
        assert_eq!(pixels_per_tile(0, 1.0), 0.5);
        assert_eq!(pixels_per_tile(0, 2.0), 1.0, "the same area at every scale: the pixels scale too");
    }

    /// Shift + wheel steps the notches within the limits, and going back is exact; a plain wheel is the world's.
    #[test]
    fn the_wheel_with_shift_steps_within_the_limits_and_back_exactly() {
        let mut notch = 0;
        for _ in 0..5 {
            notch = wheel(notch, true, true).expect("shift");
        }
        assert_eq!(notch, 5);
        for _ in 0..5 {
            notch = wheel(notch, false, true).expect("shift");
        }
        assert_eq!(notch, 0, "going back is exact, the notches are whole");
        assert_eq!(wheel(MIN_NOTCH, false, true), Some(MIN_NOTCH), "no smaller than 1/1024");
        assert_eq!(wheel(MAX_NOTCH, true, true), Some(MAX_NOTCH), "no larger than 1/16");
        assert_eq!(wheel(0, true, false), None, "without Shift the world zooms");
        assert_eq!(wheel(0, false, false), None);
    }
}
