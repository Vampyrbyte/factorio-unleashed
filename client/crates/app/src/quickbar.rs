//! The quickbar: the bar at the bottom of the window with each row's page button and its ten slots, and the item in
//! the hand beside the mouse while the mouse is over the bar. The layout and the hit test are pure; the drawing
//! goes through `ui` with the interface's styles, and is made again only when what it shows has changed.

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::ItemId;
use unleashed_render::{Renderer, UiQuad};

use crate::hand::{Slot, count};
use crate::ui::{Align, BLACK, TextAt, Ui, count_text, short_count};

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
    /// The bar for a window of `window` pixels at window scale `scale`, with `rows` rows (clamped to 1 to 4). `side`
    /// is the shortcut bar's width at scale 1 beside it (0 for none): the bar is centred when it and the shortcut bar
    /// fit in the window together, and moved left just enough to let the shortcut bar in otherwise.
    pub fn new(window: (u32, u32), scale: f64, rows: u32, side: f64) -> Self {
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let w = WIDTH * scale;
        let h = (FRAME + ROW * f64::from(rows)) * scale;
        let window_w = f64::from(window.0);
        let centred = ((window_w - w) / 2.0).floor();
        let both = (WIDTH + side) * scale;
        let x0 = if side > 0.0 && both <= window_w { centred.min((window_w - both).floor()) } else { centred };
        Self { scale, rows, x0, y0: f64::from(window.1) - h, w, h }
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
    /// The slot's item and quality, None for an empty slot.
    pub item: Option<&'a ItemId>,
    pub count: u32,
}

/// What a click or key does to the hand and the quickbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The hand takes `item`: from quickbar slot `from` (1 to 100) when it came from one.
    Take { item: ItemId, from: Option<u32> },
    /// The hand empties.
    EmptyHand,
    /// The quickbar slot `slot` (1 to 100) gets `item`.
    SetSlot { slot: u32, item: ItemId },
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
    hand: Option<&ItemId>,
    from: Option<u32>,
    from_now: Option<&ItemId>,
    target: Target,
) -> Vec<Action> {
    if modified {
        return Vec::new();
    }
    let Some(item) = target.item else {
        // An empty slot gets the hand's item; from a quickbar slot, that one is emptied and so is the hand.
        return match (button, hand) {
            (Button::Left, Some(held)) => place(held, from, from_now, target.slot),
            _ => Vec::new(),
        };
    };
    let take = || Action::Take { item: item.clone(), from: Some(target.slot) };
    match (button, hand) {
        // Empty hand: a filled slot gives its item, if the character has some of it.
        (Button::Left, None) if target.count > 0 => vec![take()],
        (Button::Left, None) => Vec::new(),
        // A slot with the item in the hand empties the hand.
        (Button::Left, Some(held)) if item == held => vec![Action::EmptyHand],
        // A filled slot of an item the character has none of empties the hand.
        (Button::Left, Some(_)) if target.count == 0 => vec![Action::EmptyHand],
        // Another filled slot gives its item instead.
        (Button::Left, Some(_)) => vec![take()],
        (Button::Right, Some(held)) if item == held => vec![Action::EmptyHand],
        // A filled slot empties; the hand stays.
        (Button::Middle, _) => vec![Action::ClearSlot { slot: target.slot }],
        _ => Vec::new(),
    }
}

/// Q over a filled slot (the pipette key over the bar): with an empty hand it takes the item (from no slot), with a
/// full hand it only empties the hand. Nothing over an empty slot, or for an item the character has none of.
pub fn q_over(hand: Option<&ItemId>, target: Target) -> Vec<Action> {
    let Some(item) = target.item else { return Vec::new() };
    match hand {
        Some(_) => vec![Action::EmptyHand],
        None if target.count > 0 => vec![Action::Take { item: item.clone(), from: None }],
        None => Vec::new(),
    }
}

/// The hand's `held` item put in the empty quickbar slot `slot`. A hand that took it from another slot `from`
/// empties that slot if the slot still holds `held` (`from_now`), and empties itself either way; one that didn't
/// keeps the item.
fn place(held: &ItemId, from: Option<u32>, from_now: Option<&ItemId>, slot: u32) -> Vec<Action> {
    let mut out = vec![Action::SetSlot { slot, item: held.clone() }];
    if let Some(from) = from {
        if from != slot && from_now == Some(held) {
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
    /// The shortcut bar's width at scale 1 beside it (0 for none; see [`Layout::new`]).
    pub side: f64,
    /// The quickbar's 100 slots (None for empty), and each row's page.
    pub items: &'a [Option<ItemId>],
    pub pages: &'a [u32],
    /// The character's main inventory, for the counts.
    pub main: &'a [Slot],
    /// The item in the hand, if any.
    pub hand: Option<&'a ItemId>,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
}

/// What the bar was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    window: (u32, u32),
    scale: f64,
    rows: u32,
    side: f64,
    hit: Option<Hit>,
    hand: Option<ItemId>,
    items: Vec<Option<ItemId>>,
    pages: Vec<u32>,
    counts: Vec<u32>,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The quickbar's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Bar {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Bar {
    /// Draws the bar for `view` when `show` (and the interface's styles are there), or clears it. Call once a
    /// frame, after the interface has been updated. True when the drawing changed; [`Bar::quads`] is then what
    /// it is now.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        gui: Option<&GuiDb>,
        show: bool,
        view: &View,
    ) -> bool {
        let Some(gui) = gui.filter(|_| show) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let layout = Layout::new(view.window, view.scale, view.rows, view.side);
        let hit = view.cursor.and_then(|p| layout.hit(p));
        let counts = view.items.iter().map(|item| item.as_ref().map_or(0, |item| count(view.main, item))).collect();
        let key = Key {
            window: view.window,
            scale: view.scale,
            rows: layout.rows(),
            side: view.side,
            hit,
            hand: view.hand.cloned(),
            items: view.items.to_vec(),
            pages: view.pages.to_vec(),
            counts,
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, &layout, view, &key, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The bar's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The quads of the bar: its frame, the panels, each row's page button and slots.
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    layout: &Layout,
    view: &View,
    key: &Key,
    out: &mut Vec<UiQuad>,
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
            ui.slot_look(out, &mut glow, look, rect, s, hovered);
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
            let item = view.items.get(index).and_then(Option::as_ref);
            let hovered = key.hit == Some(Hit::Slot { row, col });
            let in_hand = item.is_some() && view.hand == item;
            if let Some(style) = slot_style {
                let look = if hovered {
                    &style.hovered
                } else if in_hand {
                    &style.selected
                } else {
                    &style.normal
                };
                ui.slot_look(out, &mut glow, look, rect, s, hovered);
            }
            let Some(item) = item else { continue };
            let Some(layers) = gui.icons.get(item.name()) else { continue };
            let count = key.counts.get(index).copied().unwrap_or(0);
            ui.item_in_slot(renderer, out, gui, item.name(), layers, rect, s, count, item.quality());
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// The item in the hand, drawn beside the mouse with its count while the mouse is over the interface (the bar or
/// the character window). Its quads are drawn over both.
#[derive(Default)]
pub struct HandItem {
    drawn: Option<HandKey>,
    quads: Vec<UiQuad>,
}

/// What the hand's item was last drawn from.
#[derive(Clone, Debug, PartialEq)]
struct HandKey {
    item: ItemId,
    count: u32,
    at: [f64; 2],
    arrivals: u64,
}

impl HandItem {
    /// Draws `shown` (the item, the count to show and the point its top left hangs at, in window pixels) at window
    /// scale `scale`; nothing when `shown` is None. True when the drawing changed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        gui: Option<&GuiDb>,
        shown: Option<(&ItemId, u32, [f64; 2])>,
        scale: f64,
    ) -> bool {
        let (Some(gui), Some((item, count, at))) = (gui, shown) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = HandKey { item: item.clone(), count, at, arrivals: ui.arrivals };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        if let Some(layers) = gui.icons.get(item.name()) {
            ui.icon(&mut self.quads, layers, at, scale, 1.0);
            ui.quality_mark(&mut self.quads, gui, item.quality(), at, scale, 0.0, 1.0);
            if count > 0 && !gui.uncounted.contains(item.name()) {
                count_text(ui, renderer, gui, &mut self.quads, at, scale, &short_count(count));
            }
        }
        self.drawn = Some(key);
        true
    }

    /// The hand's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1856 by 1016 window at scale 1, the size the game's measurements were taken at.
    fn layout(rows: u32) -> Layout {
        Layout::new((1856, 1016), 1.0, rows, 0.0)
    }

    #[test]
    fn the_bar_is_468_wide_and_centred_at_the_bottom() {
        let l = layout(2);
        assert_eq!(l.bar(), [694.0, 1016.0 - 96.0, 468.0, 96.0]);
        // An odd window width rounds the bar's left edge down, not up.
        assert_eq!(Layout::new((1001, 500), 1.0, 2, 0.0).bar()[0], 266.0);
    }

    #[test]
    fn scale_scales_the_bar_and_its_rows() {
        let l = Layout::new((1856, 1016), 2.0, 2, 0.0);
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
    fn the_bar_moves_left_just_enough_for_the_shortcut_bar_beside_it() {
        // 19 shortcut buttons in 2 rows: a bar 424 wide. Both take 892 of a 1280 window: the bar moves from 406 to 388.
        assert_eq!(Layout::new((1280, 1016), 1.0, 2, 424.0).bar()[0], 388.0);
        // A wide window keeps the bar centred, as both fit without moving it.
        assert_eq!(Layout::new((1856, 1016), 1.0, 2, 424.0).bar()[0], 694.0);
        // Both don't fit in 800: the bar is centred as before, and the shortcut bar is left out.
        assert_eq!(Layout::new((800, 1016), 1.0, 2, 424.0).bar()[0], 166.0);
        // No shortcut bar: the bar is centred as before.
        assert_eq!(Layout::new((1280, 1016), 1.0, 2, 0.0).bar()[0], 406.0);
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
    fn filled(item: &ItemId, count: u32) -> Target<'_> {
        Target { slot: 5, item: Some(item), count }
    }

    const EMPTY: Target<'static> = Target { slot: 5, item: None, count: 0 };

    fn n(name: &str) -> ItemId {
        ItemId::normal(name)
    }

    #[test]
    fn left_with_an_empty_hand_takes_a_filled_slot_s_item_from_that_slot() {
        // Row: left, empty hand, filled slot.
        assert_eq!(
            click(Button::Left, false, None, None, None, filled(&n("furnace"), 29)),
            [Action::Take { item: n("furnace"), from: Some(5) }]
        );
    }

    #[test]
    fn left_with_an_empty_hand_does_nothing_for_an_empty_slot_or_an_item_none_is_held() {
        // Rows: left, empty hand, empty slot; left, filled slot whose item you have none of (empty hand).
        assert!(click(Button::Left, false, None, None, None, EMPTY).is_empty());
        assert!(click(Button::Left, false, None, None, None, filled(&n("furnace"), 0)).is_empty());
    }

    #[test]
    fn left_on_a_slot_with_the_item_in_the_hand_empties_the_hand() {
        // Row: left, any slot with the item in the hand. The count doesn't matter.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(2), Some(&n("belt")), filled(&n("belt"), 0)),
            [Action::EmptyHand]
        );
    }

    #[test]
    fn left_on_another_filled_slot_takes_its_item_instead() {
        // Row: left, another filled slot, item in the hand.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), None, None, filled(&n("furnace"), 3)),
            [Action::Take { item: n("furnace"), from: Some(5) }]
        );
    }

    #[test]
    fn left_on_a_filled_slot_of_an_item_you_have_none_of_empties_the_hand() {
        // Row: left, filled slot whose item you have none of (with an item in the hand).
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), None, None, filled(&n("furnace"), 0)),
            [Action::EmptyHand]
        );
    }

    #[test]
    fn left_on_an_empty_slot_gives_it_the_item_and_the_hand_keeps_it_unless_it_came_from_a_slot() {
        // Row: left, item in the hand, empty slot. Not from a slot (Q, or the inventory): the hand keeps it.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), None, None, EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }]
        );
        // From another quickbar slot (by a click or its number key): that slot is emptied and so is the hand.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(2), Some(&n("belt")), EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }, Action::ClearSlot { slot: 2 }, Action::EmptyHand]
        );
    }

    #[test]
    fn right_empties_the_hand_only_on_a_slot_with_the_item_in_it() {
        // Row: right, any slot with the item in the hand.
        assert_eq!(
            click(Button::Right, false, Some(&n("belt")), None, None, filled(&n("belt"), 4)),
            [Action::EmptyHand]
        );
        // Rows: right, empty hand, filled slot (not here: nothing); right on another item (not in the table).
        assert!(click(Button::Right, false, None, None, None, filled(&n("belt"), 4)).is_empty());
        assert!(click(Button::Right, false, Some(&n("belt")), None, None, filled(&n("furnace"), 4)).is_empty());
    }

    #[test]
    fn middle_empties_a_filled_slot_and_the_hand_stays() {
        // Row: middle, filled slot. Only the slot's action comes back, so the hand is left as it is.
        assert_eq!(
            click(Button::Middle, false, Some(&n("belt")), None, None, filled(&n("furnace"), 4)),
            [Action::ClearSlot { slot: 5 }]
        );
        assert!(click(Button::Middle, false, None, None, None, EMPTY).is_empty());
    }

    #[test]
    fn shift_or_ctrl_or_another_button_does_nothing() {
        // Rows: Shift or Ctrl + left on an empty slot; any other button or modifier: nothing.
        assert!(click(Button::Left, true, None, None, None, EMPTY).is_empty());
        assert!(click(Button::Left, true, Some(&n("belt")), None, None, filled(&n("furnace"), 4)).is_empty());
        assert!(click(Button::Other, false, Some(&n("belt")), None, None, filled(&n("belt"), 4)).is_empty());
    }

    #[test]
    fn q_over_a_filled_slot_takes_with_an_empty_hand_and_only_empties_a_full_one() {
        // Row: Q over a filled slot. The take has no source slot: the hand keeps it when it moves.
        assert_eq!(q_over(None, filled(&n("belt"), 4)), [Action::Take { item: n("belt"), from: None }]);
        assert_eq!(q_over(Some(&n("furnace")), filled(&n("belt"), 4)), [Action::EmptyHand]);
        assert!(q_over(None, filled(&n("belt"), 0)).is_empty(), "an item you have none of isn't taken");
        assert!(q_over(None, EMPTY).is_empty());
    }

    #[test]
    fn a_move_clears_the_source_only_while_it_still_holds_the_item_and_the_hand_empties_either_way() {
        // The source slot still holds the belt in the hand: it is cleared.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(2), Some(&n("belt")), EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }, Action::ClearSlot { slot: 2 }, Action::EmptyHand]
        );
        // The game window changed the source slot: it keeps what it holds, and the hand still empties.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(2), Some(&n("iron-chest")), EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }, Action::EmptyHand]
        );
        // Emptied there: nothing to clear either.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(2), None, EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }, Action::EmptyHand]
        );
    }

    #[test]
    fn a_hand_that_took_from_the_same_slot_it_places_in_empties_at_it() {
        // The same slot it came from: nothing to clear there, the hand still empties.
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), Some(5), Some(&n("belt")), EMPTY),
            [Action::SetSlot { slot: 5, item: n("belt") }, Action::EmptyHand]
        );
    }

    #[test]
    fn a_stack_of_another_quality_is_another_item_in_the_quickbar() {
        // The rare belt is not the normal belt in the hand: a left click on the slot takes it instead.
        let rare = ItemId::new("belt", "rare");
        assert_eq!(
            click(Button::Left, false, Some(&n("belt")), None, None, Target { slot: 5, item: Some(&rare), count: 2 }),
            [Action::Take { item: rare.clone(), from: Some(5) }]
        );
        assert_eq!(
            click(Button::Left, false, Some(&rare), None, None, Target { slot: 5, item: Some(&rare), count: 2 }),
            [Action::EmptyHand]
        );
    }
}
