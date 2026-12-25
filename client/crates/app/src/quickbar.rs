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

/// The new pages of the quickbar's shown rows when X turns them: row `r` (from 1) takes the page of the row below,
/// and the last takes the top row's. Nothing with fewer than two rows.
pub fn turned_pages(pages: &[u32], rows: u32) -> Vec<(u32, u32)> {
    let rows = (rows as usize).min(pages.len());
    if rows < 2 {
        return Vec::new();
    }
    (0..rows).map(|row| (row as u32 + 1, pages[(row + 1) % rows])).collect()
}

/// The mouse inputs the bar took on a press. Their releases are the bar's too, wherever the cursor is by then.
#[derive(Debug)]
pub struct Held<T>(Vec<T>);

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: PartialEq> Held<T> {
    /// Remembers an input the bar took.
    pub fn press(&mut self, input: T) {
        self.0.push(input);
    }

    /// True when the bar took `input` on its press (and forgets it): the release is the bar's.
    pub fn release(&mut self, input: &T) -> bool {
        match self.0.iter().position(|held| held == input) {
            Some(i) => {
                self.0.swap_remove(i);
                true
            }
            None => false,
        }
    }

    /// Forgets all of them (the window lost focus, so their releases may never come).
    pub fn forget(&mut self) {
        self.0.clear();
    }
}

/// A mouse button as the bar sees it. The wheel and the other buttons are `Other`, which does nothing on a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Other,
}

/// A quickbar slot a click or key is over: its number (1 to 100), its item ("" when empty), and how many of
/// the item the character has in its main inventory.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    pub slot: u32,
    pub item: &'a str,
    pub count: u32,
}

/// What a click or key does to the hand and the quickbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The hand takes `item`: from quickbar slot `from` (1 to 100) when it came from one.
    Take { item: String, from: Option<u32> },
    /// The hand empties.
    EmptyHand,
    /// The quickbar slot `slot` (1 to 100) gets `item`.
    SetSlot { slot: u32, item: String },
    /// The quickbar slot `slot` (1 to 100) is emptied.
    ClearSlot { slot: u32 },
}

/// The actions of a mouse button on a quickbar slot, given the hand's item and the slot it came from (1 to 100,
/// None for a Q take or none), and the item that slot holds now (`from_now`, "" when empty: the game window may
/// have changed it). `modified`: Shift, Ctrl or Alt was held, which does nothing here. Rows of the brief's table
/// are marked in the tests.
pub fn click(
    button: Button,
    modified: bool,
    hand: Option<&str>,
    from: Option<u32>,
    from_now: &str,
    target: Target,
) -> Vec<Action> {
    if modified {
        return Vec::new();
    }
    let filled = !target.item.is_empty();
    let take = || Action::Take { item: target.item.to_string(), from: Some(target.slot) };
    match (button, hand) {
        // Empty hand: a filled slot gives its item, if the character has some of it.
        (Button::Left, None) if filled && target.count > 0 => vec![take()],
        (Button::Left, None) => Vec::new(),
        // A slot with the item in the hand empties the hand.
        (Button::Left, Some(held)) if filled && target.item == held => vec![Action::EmptyHand],
        // A filled slot of an item the character has none of empties the hand.
        (Button::Left, Some(_)) if filled && target.count == 0 => vec![Action::EmptyHand],
        // Another filled slot gives its item instead.
        (Button::Left, Some(_)) if filled => vec![take()],
        // An empty slot gets the item; from a quickbar slot, that one is emptied and so is the hand.
        (Button::Left, Some(held)) => place(held, from, from_now, target.slot),
        (Button::Right, Some(held)) if filled && target.item == held => vec![Action::EmptyHand],
        // A filled slot empties; the hand stays.
        (Button::Middle, _) if filled => vec![Action::ClearSlot { slot: target.slot }],
        _ => Vec::new(),
    }
}

/// Q over a filled slot (the pipette key over the bar): with an empty hand it takes the item (from no slot), with a
/// full hand it only empties the hand. Nothing over an empty slot, or for an item the character has none of.
pub fn q_over(hand: Option<&str>, target: Target) -> Vec<Action> {
    if target.item.is_empty() {
        return Vec::new();
    }
    match hand {
        Some(_) => vec![Action::EmptyHand],
        None if target.count > 0 => vec![Action::Take { item: target.item.to_string(), from: None }],
        None => Vec::new(),
    }
}

/// The hand's `held` item put in the empty quickbar slot `slot`. A hand that took it from another slot `from`
/// empties that slot if the slot still holds `held` (`from_now`), and empties itself either way; one that didn't
/// keeps the item.
fn place(held: &str, from: Option<u32>, from_now: &str, slot: u32) -> Vec<Action> {
    let mut out = vec![Action::SetSlot { slot, item: held.to_string() }];
    if let Some(from) = from {
        if from != slot && from_now == held {
            out.push(Action::ClearSlot { slot: from });
        }
        out.push(Action::EmptyHand);
    }
    out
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

/// A count as the game shows it on a slot, cut off and never rounded (measured): the number below 1000; from 1000
/// to 9999 one decimal and `k` (1049 is "1.0k", 1999 "1.9k"); from 10000 whole thousands (12345 is "12k"). A
/// million and more isn't measured: whole thousands too.
pub fn short_count(n: u32) -> String {
    if n < 1000 {
        n.to_string()
    } else if n < 10_000 {
        format!("{}.{}k", n / 1000, (n % 1000) / 100)
    } else {
        format!("{}k", n / 1000)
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
    ui.text(renderer, out, font, font.size * s as f32, &short_count(count), at, WHITE, outline);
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
    fn a_cursor_that_left_the_window_through_the_bar_is_still_on_it() {
        // The bar sits on the window's bottom edge: a cursor that left the window downwards keeps its last point,
        // inside the bar's last pixel row. Above the bar, or beside it, a point is not on the bar.
        let l = layout(2);
        let bar = l.bar();
        let bottom = bar[1] + bar[3] - 1.0;
        assert!(l.hit((bar[0] + 100.0, bottom)).is_some(), "the last pixel row of the bar");
        assert_eq!(l.hit((bar[0] + 100.0, bar[1] - 1.0)), None, "just above the bar");
        assert_eq!(l.hit((bar[0] - 1.0, bottom)), None, "left of the bar");
    }

    #[test]
    fn slot_index_follows_each_rows_page() {
        assert_eq!(slot_index(&[1, 2], 0, 0), 0);
        assert_eq!(slot_index(&[1, 2], 0, 9), 9);
        assert_eq!(slot_index(&[1, 2], 1, 0), 10, "a row on page 2 starts at slot 11");
        assert_eq!(slot_index(&[3], 4, 2), 2, "a row with no page is page 1");
        assert_eq!(slot_index(&[12], 0, 0), 90, "a page out of range is clamped to 10");
    }

    #[test]
    fn counts_are_cut_off_as_the_game_shows_them() {
        assert_eq!(short_count(0), "0");
        assert_eq!(short_count(999), "999");
        assert_eq!(short_count(1000), "1.0k");
        assert_eq!(short_count(1049), "1.0k");
        assert_eq!(short_count(1099), "1.0k");
        assert_eq!(short_count(1999), "1.9k");
        assert_eq!(short_count(9999), "9.9k");
        assert_eq!(short_count(10000), "10k");
        assert_eq!(short_count(12345), "12k");
        assert_eq!(short_count(100501), "100k");
    }

    #[test]
    fn a_press_the_bar_took_has_its_release_swallowed_and_nothing_else() {
        let mut held = Held::default();
        held.press(1);
        assert!(!held.release(&2), "a release of a button the bar didn't take passes on");
        assert!(held.release(&1), "the release of the button the bar took is the bar's");
        assert!(!held.release(&1), "and it is forgotten once let go");
    }

    #[test]
    fn losing_focus_forgets_the_buttons_the_bar_took() {
        let mut held = Held::default();
        held.press(1);
        held.press(3);
        held.forget();
        assert!(!held.release(&1));
        assert!(!held.release(&3));
    }

    #[test]
    fn x_turns_the_shown_rows_pages_each_to_the_row_below_and_the_last_to_the_top() {
        assert_eq!(turned_pages(&[1, 2], 2), [(1, 2), (2, 1)], "pages 1, 2 become 2, 1");
        assert_eq!(turned_pages(&[1, 2, 3, 4], 3), [(1, 2), (2, 3), (3, 1)], "only the shown rows turn");
        assert_eq!(turned_pages(&[5, 6, 7], 9), [(1, 6), (2, 7), (3, 5)], "rows beyond the bridge's list are not");
    }

    #[test]
    fn x_with_one_row_turns_nothing() {
        assert!(turned_pages(&[1, 2], 1).is_empty());
        assert!(turned_pages(&[1], 2).is_empty(), "a bridge that gives one page gives no turn");
    }

    /// A filled slot number 5 of `item`, with `count` of it in the inventory.
    fn filled(item: &str, count: u32) -> Target<'_> {
        Target { slot: 5, item, count }
    }

    const EMPTY: Target<'static> = Target { slot: 5, item: "", count: 0 };

    #[test]
    fn left_with_an_empty_hand_takes_a_filled_slot_s_item_from_that_slot() {
        // Row: left, empty hand, filled slot.
        assert_eq!(
            click(Button::Left, false, None, None, "", filled("furnace", 29)),
            [Action::Take { item: "furnace".into(), from: Some(5) }]
        );
    }

    #[test]
    fn left_with_an_empty_hand_does_nothing_for_an_empty_slot_or_an_item_none_is_held() {
        // Rows: left, empty hand, empty slot; left, filled slot whose item you have none of (empty hand).
        assert!(click(Button::Left, false, None, None, "", EMPTY).is_empty());
        assert!(click(Button::Left, false, None, None, "", filled("furnace", 0)).is_empty());
    }

    #[test]
    fn left_on_a_slot_with_the_item_in_the_hand_empties_the_hand() {
        // Row: left, any slot with the item in the hand. The count doesn't matter.
        assert_eq!(click(Button::Left, false, Some("belt"), Some(2), "belt", filled("belt", 0)), [Action::EmptyHand]);
    }

    #[test]
    fn left_on_another_filled_slot_takes_its_item_instead() {
        // Row: left, another filled slot, item in the hand.
        assert_eq!(
            click(Button::Left, false, Some("belt"), None, "", filled("furnace", 3)),
            [Action::Take { item: "furnace".into(), from: Some(5) }]
        );
    }

    #[test]
    fn left_on_a_filled_slot_of_an_item_you_have_none_of_empties_the_hand() {
        // Row: left, filled slot whose item you have none of (with an item in the hand).
        assert_eq!(click(Button::Left, false, Some("belt"), None, "", filled("furnace", 0)), [Action::EmptyHand]);
    }

    #[test]
    fn left_on_an_empty_slot_gives_it_the_item_and_the_hand_keeps_it_unless_it_came_from_a_slot() {
        // Row: left, item in the hand, empty slot. Not from a slot (Q, or the inventory): the hand keeps it.
        assert_eq!(
            click(Button::Left, false, Some("belt"), None, "", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }]
        );
        // From another quickbar slot (by a click or its number key): that slot is emptied and so is the hand.
        assert_eq!(
            click(Button::Left, false, Some("belt"), Some(2), "belt", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }, Action::ClearSlot { slot: 2 }, Action::EmptyHand]
        );
    }

    #[test]
    fn right_empties_the_hand_only_on_a_slot_with_the_item_in_it() {
        // Row: right, any slot with the item in the hand.
        assert_eq!(click(Button::Right, false, Some("belt"), None, "", filled("belt", 4)), [Action::EmptyHand]);
        // Rows: right, empty hand, filled slot (not here: nothing); right on another item (not in the table).
        assert!(click(Button::Right, false, None, None, "", filled("belt", 4)).is_empty());
        assert!(click(Button::Right, false, Some("belt"), None, "", filled("furnace", 4)).is_empty());
    }

    #[test]
    fn middle_empties_a_filled_slot_and_the_hand_stays() {
        // Row: middle, filled slot. Only the slot's action comes back, so the hand is left as it is.
        assert_eq!(
            click(Button::Middle, false, Some("belt"), None, "", filled("furnace", 4)),
            [Action::ClearSlot { slot: 5 }]
        );
        assert!(click(Button::Middle, false, None, None, "", EMPTY).is_empty());
    }

    #[test]
    fn shift_or_ctrl_or_another_button_does_nothing() {
        // Rows: Shift or Ctrl + left on an empty slot; any other button or modifier: nothing.
        assert!(click(Button::Left, true, None, None, "", EMPTY).is_empty());
        assert!(click(Button::Left, true, Some("belt"), None, "", filled("furnace", 4)).is_empty());
        assert!(click(Button::Other, false, Some("belt"), None, "", filled("belt", 4)).is_empty());
    }

    #[test]
    fn q_over_a_filled_slot_takes_with_an_empty_hand_and_only_empties_a_full_one() {
        // Row: Q over a filled slot. The take has no source slot: the hand keeps it when it moves.
        assert_eq!(q_over(None, filled("belt", 4)), [Action::Take { item: "belt".into(), from: None }]);
        assert_eq!(q_over(Some("furnace"), filled("belt", 4)), [Action::EmptyHand]);
        assert!(q_over(None, filled("belt", 0)).is_empty(), "an item you have none of isn't taken");
        assert!(q_over(None, EMPTY).is_empty());
    }

    #[test]
    fn a_move_clears_the_source_only_while_it_still_holds_the_item_and_the_hand_empties_either_way() {
        // The source slot still holds the belt in the hand: it is cleared.
        assert_eq!(
            click(Button::Left, false, Some("belt"), Some(2), "belt", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }, Action::ClearSlot { slot: 2 }, Action::EmptyHand]
        );
        // The game window changed the source slot: it keeps what it holds, and the hand still empties.
        assert_eq!(
            click(Button::Left, false, Some("belt"), Some(2), "iron-chest", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }, Action::EmptyHand]
        );
        // Emptied there: nothing to clear either.
        assert_eq!(
            click(Button::Left, false, Some("belt"), Some(2), "", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }, Action::EmptyHand]
        );
    }

    #[test]
    fn a_hand_that_took_from_the_same_slot_it_places_in_empties_at_it() {
        // The same slot it came from: nothing to clear there, the hand still empties.
        assert_eq!(
            click(Button::Left, false, Some("belt"), Some(5), "belt", EMPTY),
            [Action::SetSlot { slot: 5, item: "belt".into() }, Action::EmptyHand]
        );
    }
}
