//! The quickbar: the bar at the bottom of the window with each row's page button and its ten slots, and the item in
//! the hand beside the mouse while the mouse is over the bar. The layout and the hit test are pure; the drawing
//! goes through `ui` with the interface's styles, and is made again only when what it shows has changed.

use unleashed_assets::gui::GuiDb;
use unleashed_render::Renderer;

use crate::hand::{Slot, count};
use crate::ui::{Align, BLACK, ICON, TextAt, Ui, WHITE};

/// The fewest and most rows the bar can have (`--quickbar-rows`).
pub const MIN_ROWS: u32 = 1;
pub const MAX_ROWS: u32 = 4;
/// The rows the bar has without `--quickbar-rows`.
pub const DEFAULT_ROWS: u32 = 2;

/// The bar's width at interface scale 1 (px).
const WIDTH: f64 = 468.0;
/// A row's height at interface scale 1 (px).
const ROW: f64 = 40.0;
/// The bar's frame above and below its rows, at interface scale 1 (px).
const FRAME: f64 = 16.0;
/// The top of the first row inside the bar (px).
const TOP: f64 = 8.0;
/// The page buttons' column (px inside the bar).
const PAGE_X: f64 = 8.0;
/// The slots' column (px inside the bar), and the width of its panel.
const SLOTS_X: f64 = 56.0;
const SLOTS_W: f64 = 404.0;
/// The gap after the fifth slot (px).
const GROUP_GAP: f64 = 4.0;
/// The slots in a row, and each page's slot count (the quickbar's ten pages of ten).
const SLOTS: u32 = 10;
/// How faint an item is drawn when the character has none of it.
const FAINT: f32 = 0.45;

/// Where things sit on the bar, at one window size, scale and row count. Rectangles are (x, y, width, height)
/// in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    rows: u32,
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
}

/// What the mouse is over on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A slot: its row (0 at the top) and its column (0 for the first of the ten).
    Slot { row: u32, col: u32 },
    /// A row's page button.
    Page { row: u32 },
    /// The bar's frame, between or around the buttons.
    Bar,
}

impl Layout {
    /// The bar for a window of `window` pixels at window scale `scale`, with `rows` rows (clamped to 1 to 4).
    pub fn new(window: (u32, u32), scale: f64, rows: u32) -> Self {
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let w = WIDTH * scale;
        let h = (FRAME + ROW * f64::from(rows)) * scale;
        Self { scale, rows, x0: ((f64::from(window.0) - w) / 2.0).floor(), y0: f64::from(window.1) - h, w, h }
    }

    /// The rows the bar has.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// The window scale the bar is laid out at.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The bar's own rectangle.
    pub fn bar(&self) -> [f64; 4] {
        [self.x0, self.y0, self.w, self.h]
    }

    /// A rectangle given in bar pixels at interface scale 1 (from the bar's top left), scaled into the window.
    pub fn at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        let s = self.scale;
        [self.x0 + x * s, self.y0 + y * s, w * s, h * s]
    }

    /// The top of a row, in bar pixels.
    fn row_top(row: u32) -> f64 {
        TOP + ROW * f64::from(row)
    }

    /// The page button of `row` (0 at the top).
    pub fn page(&self, row: u32) -> [f64; 4] {
        self.at(PAGE_X, Self::row_top(row), ROW, ROW)
    }

    /// The slot in `col` (0 for the first) of `row` (0 at the top). The gap after the fifth slot is in its x.
    pub fn slot(&self, row: u32, col: u32) -> [f64; 4] {
        let gap = if col >= SLOTS / 2 { GROUP_GAP } else { 0.0 };
        self.at(SLOTS_X + ROW * f64::from(col) + gap, Self::row_top(row), ROW, ROW)
    }

    /// The page buttons' panel: all the rows, in one piece.
    pub fn page_panel(&self) -> [f64; 4] {
        self.at(PAGE_X, TOP, ROW, ROW * f64::from(self.rows))
    }

    /// The slots' panel: all the rows, in one piece.
    pub fn slot_panel(&self) -> [f64; 4] {
        self.at(SLOTS_X, TOP, SLOTS_W, ROW * f64::from(self.rows))
    }

    /// What the point is over: a page button, a slot, the bar's frame, or nothing (outside the bar).
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        let inside = |r: [f64; 4]| point.0 >= r[0] && point.0 < r[0] + r[2] && point.1 >= r[1] && point.1 < r[1] + r[3];
        for row in 0..self.rows {
            if inside(self.page(row)) {
                return Some(Hit::Page { row });
            }
        }
        for row in 0..self.rows {
            for col in 0..SLOTS {
                if inside(self.slot(row, col)) {
                    return Some(Hit::Slot { row, col });
                }
            }
        }
        inside(self.bar()).then_some(Hit::Bar)
    }
}

/// The index in the quickbar's 100 slots of the slot in `col` (0 for the first) of `row`, given each row's page
/// (1 to 10). A row with no page given (or a page out of 1 to 10) is page 1.
pub fn slot_index(pages: &[u32], row: u32, col: u32) -> usize {
    let page = pages.get(row as usize).copied().unwrap_or(1).clamp(1, 10) as usize;
    (page - 1) * SLOTS as usize + col as usize
}

/// What the bar shows, read from the world and the window at one frame.
pub struct View<'a> {
    /// The window's size in physical pixels, and its scale factor.
    pub window: (u32, u32),
    pub scale: f64,
    /// The bar's rows (`--quickbar-rows`).
    pub rows: u32,
    /// The quickbar's 100 slots ("" for empty), and each row's page.
    pub items: &'a [String],
    pub pages: &'a [u32],
    /// The character's main inventory, for the counts.
    pub main: &'a [Slot],
    /// The item in the hand, if any.
    pub hand: Option<&'a str>,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
}

/// What the bar was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    window: (u32, u32),
    scale: f64,
    rows: u32,
    hit: Option<Hit>,
    hand: Option<String>,
    items: Vec<String>,
    pages: Vec<u32>,
    counts: Vec<u32>,
    /// The mouse, only while the item in the hand is drawn beside it.
    cursor: Option<(f64, f64)>,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The quickbar's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Bar {
    drawn: Option<Key>,
}

impl Bar {
    /// Draws the bar for `view` when `show` (and the interface's styles are there), or clears it. Call once a
    /// frame, after the interface has been updated.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, show: bool, view: &View) {
        let Some(gui) = gui.filter(|_| show) else {
            if self.drawn.take().is_some() {
                renderer.set_ui(&[]);
            }
            return;
        };
        let layout = Layout::new(view.window, view.scale, view.rows);
        let hit = view.cursor.and_then(|p| layout.hit(p));
        let counts = view.items.iter().map(|name| if name.is_empty() { 0 } else { count(view.main, name) }).collect();
        let key = Key {
            window: view.window,
            scale: view.scale,
            rows: layout.rows(),
            hit,
            hand: view.hand.map(str::to_string),
            items: view.items.to_vec(),
            pages: view.pages.to_vec(),
            counts,
            cursor: if hit.is_some() && view.hand.is_some() { view.cursor } else { None },
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return;
        }
        let mut quads = Vec::new();
        draw(ui, renderer, gui, &layout, view, &key, &mut quads);
        renderer.set_ui(&quads);
        self.drawn = Some(key);
    }
}

/// The quads of the bar: its frame, the panels, each row's page button and slots, then the item in the hand.
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    layout: &Layout,
    view: &View,
    key: &Key,
    out: &mut Vec<unleashed_render::UiQuad>,
) {
    let s = layout.scale();
    if let Some(frame) = gui.frames.get("quick_bar_slot_window_frame") {
        ui.look(out, &frame.look, layout.bar(), s);
    }
    if let Some(panel) = gui.frames.get("quick_bar_inner_panel") {
        ui.look(out, &panel.look, layout.page_panel(), s);
        ui.look(out, &panel.look, layout.slot_panel(), s);
    }
    let page_style = gui.buttons.get("quick_bar_page_button");
    let slot_style = gui.buttons.get("slot_button");
    for style in [page_style, slot_style].into_iter().flatten() {
        ui.prepare(&style.hovered);
        ui.prepare(&style.selected);
    }
    // The hovered button's look and rectangle: its glow falls on its neighbours, so it is drawn after them.
    let mut glow = None;
    for row in 0..layout.rows() {
        if let Some(style) = page_style {
            let hovered = key.hit == Some(Hit::Page { row });
            let look = if hovered { &style.hovered } else { &style.normal };
            let rect = layout.page(row);
            ui.look(out, look, rect, s);
            if hovered {
                glow = Some((look, rect));
            }
            if let Some(font) = gui.fonts.get(&style.font) {
                let page = view.pages.get(row as usize).copied().unwrap_or(1);
                let at = TextAt {
                    x: rect[0] + rect[2] / 2.0,
                    y: rect[1] + rect[3] / 2.0,
                    align: Align::Centre,
                    middle: true,
                };
                ui.text(renderer, out, font, font.size * s as f32, &page.to_string(), at, BLACK, 0.0);
            }
        }
        for col in 0..SLOTS {
            let rect = layout.slot(row, col);
            let index = slot_index(view.pages, row, col);
            let name = view.items.get(index).map_or("", String::as_str);
            let hovered = key.hit == Some(Hit::Slot { row, col });
            let in_hand = !name.is_empty() && view.hand == Some(name);
            if let Some(style) = slot_style {
                let look = if hovered {
                    &style.hovered
                } else if in_hand {
                    &style.selected
                } else {
                    &style.normal
                };
                ui.look(out, look, rect, s);
                if hovered {
                    glow = Some((look, rect));
                }
            }
            if name.is_empty() {
                continue;
            }
            let Some(layers) = gui.icons.get(name) else { continue };
            let count = key.counts.get(index).copied().unwrap_or(0);
            let icon_at = [rect[0] + 4.0 * s, rect[1] + 4.0 * s];
            let alpha = if count == 0 { FAINT } else { 1.0 };
            ui.icon(out, layers, icon_at, s, alpha);
            if count > 0 {
                count_text(ui, renderer, gui, out, icon_at, s, count);
            }
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
    if let (Some(_), Some(hand), Some(at)) = (key.hit, view.hand, key.cursor)
        && let Some(layers) = gui.icons.get(hand)
    {
        ui.icon(out, layers, [at.0, at.1], s, 1.0);
        let held = count(view.main, hand);
        if held > 0 {
            count_text(ui, renderer, gui, out, [at.0, at.1], s, held);
        }
    }
}

/// An item's count at the bottom right of its icon at `icon_at` (the 32 pixel box at interface scale `s`): its
/// right edge at the icon's, its baseline 2 pixels above the icon's bottom (measured).
fn count_text(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<unleashed_render::UiQuad>,
    icon_at: [f64; 2],
    s: f64,
    count: u32,
) {
    let Some(font) = gui.fonts.get("count-font") else { return };
    let at = TextAt { x: icon_at[0] + ICON * s, y: icon_at[1] + (ICON - 2.0) * s, align: Align::Right, middle: false };
    let outline = if font.border { s as f32 } else { 0.0 };
    ui.text(renderer, out, font, font.size * s as f32, &count.to_string(), at, WHITE, outline);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1856 by 1016 window at scale 1, the size the game's measurements were taken at.
    fn layout(rows: u32) -> Layout {
        Layout::new((1856, 1016), 1.0, rows)
    }

    #[test]
    fn the_bar_is_468_wide_and_centred_at_the_bottom() {
        let l = layout(2);
        assert_eq!(l.bar(), [694.0, 1016.0 - 96.0, 468.0, 96.0]);
        // An odd window width rounds the bar's left edge down, not up.
        assert_eq!(Layout::new((1001, 500), 1.0, 2).bar()[0], 266.0);
    }

    #[test]
    fn scale_scales_the_bar_and_its_rows() {
        let l = Layout::new((1856, 1016), 2.0, 2);
        assert_eq!(l.bar(), [(1856.0 - 936.0) / 2.0, 1016.0 - 192.0, 936.0, 192.0].map(f64::floor));
        assert_eq!(l.page(0), [l.bar()[0] + 16.0, l.bar()[1] + 16.0, 80.0, 80.0]);
    }

    #[test]
    fn rows_are_clamped_to_one_to_four() {
        assert_eq!(layout(0).rows(), 1);
        assert_eq!(layout(9).rows(), 4);
        assert_eq!(layout(4).bar()[3], 16.0 + 160.0);
    }

    #[test]
    fn the_page_and_slots_are_where_the_game_puts_them() {
        let l = layout(2);
        let bar = l.bar();
        assert_eq!(l.page(0), [bar[0] + 8.0, bar[1] + 8.0, 40.0, 40.0]);
        assert_eq!(l.page(1), [bar[0] + 8.0, bar[1] + 48.0, 40.0, 40.0]);
        assert_eq!(l.slot(0, 0), [bar[0] + 56.0, bar[1] + 8.0, 40.0, 40.0]);
        // The fifth slot ends at 56 + 200 and the sixth starts 4 further on.
        assert_eq!(l.slot(0, 4)[0], bar[0] + 56.0 + 160.0);
        assert_eq!(l.slot(0, 5)[0], bar[0] + 56.0 + 200.0 + 4.0);
        assert_eq!(l.slot(1, 9)[0] + 40.0, bar[0] + 460.0);
    }

    #[test]
    fn the_hit_test_finds_pages_slots_and_the_frame() {
        let l = layout(2);
        let bar = l.bar();
        assert_eq!(l.hit((bar[0] + 10.0, bar[1] + 50.0)), Some(Hit::Page { row: 1 }));
        assert_eq!(l.hit((bar[0] + 56.0 + 40.0 + 5.0, bar[1] + 9.0)), Some(Hit::Slot { row: 0, col: 1 }));
        assert_eq!(l.hit((bar[0] + 56.0 + 40.0 * 5.0 + 1.0, bar[1] + 9.0)), Some(Hit::Bar), "in the gap");
        assert_eq!(l.hit((bar[0] + 1.0, bar[1] + 1.0)), Some(Hit::Bar));
        assert_eq!(l.hit((bar[0] - 1.0, bar[1] + 1.0)), None);
        assert_eq!(l.hit((bar[0] + 10.0, bar[1] + 40.0 + 2.0)), Some(Hit::Page { row: 0 }), "the lower part of row 0");
    }

    #[test]
    fn slot_index_follows_each_rows_page() {
        assert_eq!(slot_index(&[1, 2], 0, 0), 0);
        assert_eq!(slot_index(&[1, 2], 0, 9), 9);
        assert_eq!(slot_index(&[1, 2], 1, 0), 10, "a row on page 2 starts at slot 11");
        assert_eq!(slot_index(&[3], 4, 2), 2, "a row with no page is page 1");
        assert_eq!(slot_index(&[12], 0, 0), 90, "a page out of range is clamped to 10");
    }
}
