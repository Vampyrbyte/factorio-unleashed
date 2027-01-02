//! The crafting queue at the bottom left of the screen: one slot for each queued entry, the entry being made first, and
//! the progress of that one as a pie over its slot. The layout, the hit test and the pie are pure and tested; the
//! drawing goes through `ui`. A click cancels what the entry names (`crafting::click`).

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::QueueEntry;
use unleashed_render::{Renderer, UiQuad};

use crate::ui::Ui;

/// A slot's size, and the margin on each side of a row, at interface scale 1 (px).
const SLOT: f64 = 40.0;
const MARGIN: f64 = 8.0;

/// Where the queue's slots are at one window size and scale: rectangles in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    window_h: f64,
    per_row: usize,
    entries: usize,
}

impl Layout {
    /// The queue of `entries` entries in a `window` (pixels) at window scale `scale`, beside a quickbar whose left edge is
    /// at `bar_left` (window pixels). A row has as many slots as fit before that edge, and the rows stand on the
    /// window's bottom: more entries add rows above the first.
    pub fn new(window: (u32, u32), scale: f64, bar_left: f64, entries: usize) -> Self {
        let per_row = if scale > 0.0 {
            ((bar_left - 2.0 * MARGIN * scale) / (SLOT * scale)).floor().max(1.0) as usize
        } else {
            1
        };
        Self { scale, window_h: f64::from(window.1), per_row, entries }
    }

    /// Slot `n` (from 0, in reading order) as a rectangle in window pixels.
    pub fn slot(&self, n: usize) -> [f64; 4] {
        let rows = self.entries.div_ceil(self.per_row);
        let (row, col) = (n / self.per_row, n % self.per_row);
        let x = MARGIN * self.scale + col as f64 * SLOT * self.scale;
        let y = self.window_h - SLOT * self.scale * (rows - row) as f64;
        [x, y, SLOT * self.scale, SLOT * self.scale]
    }

    /// The slot under the point (window pixels), from 0; None outside the slots.
    pub fn hit(&self, point: (f64, f64)) -> Option<usize> {
        (0..self.entries).find(|&n| {
            let [x, y, w, h] = self.slot(n);
            point.0 >= x && point.0 < x + w && point.1 >= y && point.1 < y + h
        })
    }
}

/// The pie of `progress` (thousandths of the full turn) over `rect` (x, y, width, height in window pixels), as
/// horizontal strips one pixel high. It starts at 3 o'clock and goes clockwise, so a quarter covers the lower right.
/// A pixel is covered when its centre's angle from the rectangle's centre is below the progress's share of a turn.
/// Covered pixels of one pixel row are joined into one strip.
pub fn pie(rect: [f64; 4], progress: u32) -> Vec<[f64; 4]> {
    let mut strips = Vec::new();
    if progress == 0 {
        return strips;
    }
    let limit = f64::from(progress.min(1000)) / 1000.0 * std::f64::consts::TAU;
    let [x, y, w, h] = rect;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (cols, rows) = (w.round() as usize, h.round() as usize);
    for j in 0..rows {
        let dy = y + j as f64 + 0.5 - cy;
        let mut start: Option<usize> = None;
        for i in 0..=cols {
            let covered = i < cols && covered(x + i as f64 + 0.5 - cx, dy, limit);
            match (covered, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    strips.push([x + s as f64, y + j as f64, (i - s) as f64, 1.0]);
                    start = None;
                }
                _ => {}
            }
        }
    }
    strips
}

/// Whether the offset (dx, dy) from the centre (y down) lies in the first `limit` radians from 3 o'clock, clockwise.
fn covered(dx: f64, dy: f64, limit: f64) -> bool {
    let mut angle = dy.atan2(dx);
    if angle < 0.0 {
        angle += std::f64::consts::TAU;
    }
    angle < limit
}

/// What the queue shows at one frame: its layout, its entries, the progress of the first, and the interface's
/// pictures that have arrived.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    entries: Vec<QueueEntry>,
    progress: u32,
    arrivals: u64,
}

/// The queue's state: whether it is shown, and what it was last drawn from.
#[derive(Default)]
pub struct Queue {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Queue {
    /// Draws the queue for `entries` when `show`, or clears it. Call once a frame. True when the drawing changed;
    /// [`Queue::quads`] is then what it is now.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        gui: Option<&GuiDb>,
        show: bool,
        layout: Layout,
        entries: &[QueueEntry],
        progress: u32,
    ) -> bool {
        let Some(gui) = gui.filter(|_| show && !entries.is_empty()) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = Key { layout, entries: entries.to_vec(), progress, arrivals: ui.arrivals };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, &key, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The queue's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The queue's quads: each entry's slot (dark for a prerequisite, light otherwise) with its icon and count, then the
/// progress pie over the first entry's slot, in the light style's pie colour.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, key: &Key, out: &mut Vec<UiQuad>) {
    let s = key.layout.scale;
    let light = gui.buttons.get("crafting_queue_slot");
    let dark = gui.buttons.get("promised_crafting_queue_slot");
    for style in [light, dark].into_iter().flatten() {
        ui.prepare(&style.normal);
    }
    for (n, entry) in key.entries.iter().enumerate() {
        let rect = key.layout.slot(n);
        if let Some(style) = if entry.prerequisite { dark } else { light } {
            ui.look(out, &style.normal, rect, s);
        }
        if let Some(layers) = gui.recipe_icons.get(&entry.recipe) {
            ui.item_in_slot(renderer, out, gui, &entry.recipe, layers, rect, s, entry.count, None);
        }
    }
    let colour = light.and_then(|style| style.pie);
    if let (Some(colour), Some(white)) = (colour, ui.white(renderer)) {
        for strip in pie(key.layout.slot(0), key.progress) {
            Ui::fill(out, strip, white, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The total area of the strips.
    fn area(strips: &[[f64; 4]]) -> f64 {
        strips.iter().map(|s| s[2] * s[3]).sum()
    }

    #[test]
    fn a_row_has_as_many_slots_as_fit_before_the_bar() {
        // The game's bar starts at 670 and ours at 694 (same window): 16 slots a row in both.
        assert_eq!(Layout::new((1856, 1016), 1.0, 670.0, 26).per_row, 16);
        assert_eq!(Layout::new((1856, 1016), 1.0, 694.0, 26).per_row, 16);
        assert_eq!(Layout::new((1856, 1016), 1.0, 40.0, 3).per_row, 1, "at least one");
    }

    #[test]
    fn the_rows_stand_on_the_bottom_and_the_first_row_goes_up_with_more() {
        let one = Layout::new((1856, 1016), 1.0, 670.0, 3);
        assert_eq!(one.slot(0), [8.0, 1016.0 - 40.0, 40.0, 40.0], "one row: its bottom at the window's bottom");
        assert_eq!(one.slot(2), [88.0, 976.0, 40.0, 40.0], "reading order, touching");
        let two = Layout::new((1856, 1016), 1.0, 670.0, 26);
        assert_eq!(
            two.slot(0),
            [8.0, 1016.0 - 80.0, 40.0, 40.0],
            "26 entries: the first row starts 80 above the bottom"
        );
        assert_eq!(two.slot(16), [8.0, 976.0, 40.0, 40.0], "the second row is the lowest");
        assert_eq!(two.slot(25), [8.0 + 9.0 * 40.0, 976.0, 40.0, 40.0]);
    }

    #[test]
    fn a_click_is_a_slot_and_the_margin_is_not() {
        let l = Layout::new((1856, 1016), 1.0, 670.0, 26);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(l.hit(centre(l.slot(0))), Some(0));
        assert_eq!(l.hit(centre(l.slot(17))), Some(17));
        assert_eq!(l.hit((2.0, 1000.0)), None, "the margin is nothing");
        assert_eq!(l.hit((10.0, 10.0)), None);
        assert_eq!(Layout::new((1856, 1016), 1.0, 670.0, 0).hit((20.0, 1000.0)), None, "no entries, no slot");
    }

    #[test]
    fn the_pie_is_nothing_at_zero_and_the_whole_square_at_a_thousand() {
        let square = [0.0, 0.0, 40.0, 40.0];
        assert!(pie(square, 0).is_empty());
        assert_eq!(area(&pie(square, 1000)), 1600.0);
    }

    #[test]
    fn the_pie_covers_a_quarter_half_and_three_quarters_of_the_square() {
        let square = [0.0, 0.0, 40.0, 40.0];
        for (progress, share) in [(250, 0.25), (500, 0.5), (750, 0.75)] {
            let covered = area(&pie(square, progress));
            assert!((covered - 1600.0 * share).abs() <= 1600.0 * share * 0.03, "{progress}: {covered}");
        }
    }

    #[test]
    fn a_quarter_covers_the_lower_right_as_the_game_does() {
        let strips = pie([0.0, 0.0, 40.0, 40.0], 250);
        // Right of the middle and below it: no strip starts left of the middle or above it.
        assert!(strips.iter().all(|s| s[0] >= 20.0 && s[1] >= 20.0), "{strips:?}");
        // The bottom row covers from the middle to the right edge.
        let bottom: Vec<_> = strips.iter().filter(|s| s[1] == 39.0).collect();
        assert_eq!(bottom.len(), 1);
        assert_eq!((bottom[0][0], bottom[0][0] + bottom[0][2]), (20.0, 40.0));
    }

    #[test]
    fn strips_are_one_pixel_high_and_a_half_is_the_lower_half() {
        let strips = pie([0.0, 0.0, 40.0, 40.0], 500);
        assert!(strips.iter().all(|s| s[3] == 1.0));
        // Clockwise from 3 o'clock, the first half is the lower half: 20 full rows.
        assert_eq!(strips.len(), 20);
        assert!(strips.iter().all(|s| s[0] == 0.0 && s[2] == 40.0 && s[1] >= 20.0), "{strips:?}");
    }
}
