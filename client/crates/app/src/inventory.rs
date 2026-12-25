//! The character window: the main inventory and the trash slots as the game shows them, the hand's stack marked in its
//! slot, and a close button. The layout and the hit test are pure; the drawing goes through `ui` with the interface's
//! styles, and is made again only when what it shows has changed. Clicks on its slots are not acted on yet: the
//! window only takes the mouse over it.

use unleashed_assets::Layer;
use unleashed_assets::gui::GuiDb;
use unleashed_protocol::Role;
use unleashed_render::{Renderer, UiQuad};

use crate::hand::{Hand, HandStack, Slot, count};
use crate::ui::{Align, ICON, TextAt, Ui, WHITE};

// The window's measures at interface scale 1 (px), as the game has them.

/// The gap from the window's edge to a panel, and between two panels.
const EDGE: f64 = 12.0;
const GAP: f64 = 12.0;
/// A panel's width, and its height with up to 11 rows of main slots and 3 of trash (each row beyond adds a row).
const PANEL_W: f64 = 424.0;
const PANEL_H: f64 = 496.0;
/// The title line above the panels, and the middle of its text below the window's top.
const TITLE: f64 = 40.0;
const TITLE_MIDDLE: f64 = 20.0;
/// A slot's size, the slots per row, and the panel's inner margin.
const SLOT: f64 = 40.0;
const COLUMNS: u32 = 10;
const INNER: f64 = 12.0;
/// Where the main slots start in their panel, and the trash label's middle and the trash slots' top, in the panel.
const MAIN_TOP: f64 = 45.0;
const TRASH_LABEL: f64 = 347.0;
const TRASH_TOP: f64 = 365.0;
/// The rows the panels' height has room for: the main inventory's, and the trash's.
const MAIN_ROWS: u32 = 11;
const TRASH_ROWS: u32 = 3;
/// The close button's size (its middle is the title line's), and the close picture's size in it.
const CLOSE: f64 = 24.0;
const CLOSE_PICTURE: f64 = 16.0;
/// The empty trash slot's picture is drawn at this opacity (measured: faint over the slot).
const EMPTY_TRASH_ALPHA: f32 = 0.25;
/// The title's colour (255, 230, 192).
const TITLE_COLOUR: [f32; 4] = [1.0, 230.0 / 255.0, 192.0 / 255.0, 1.0];

/// What the mouse is over in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A slot of an inventory: its role and its number (1-based).
    Slot { role: Role, slot: u32 },
    /// The close button.
    Close,
    /// The window's frame or panels, between or around the slots.
    Window,
}

/// Where things sit in the window, at one window size, scale and slot count. Rectangles are (x, y, width, height) in
/// window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    x0: f64,
    y0: f64,
    /// The window's size at scale 1 (px).
    w: f64,
    h: f64,
    /// The panels: one, or two when the character has trash slots.
    panels: u32,
    main: u32,
    trash: u32,
    /// A panel's height at scale 1 (px).
    panel_h: f64,
}

impl Layout {
    /// The window for `main_slots` and `trash_slots` in a `window` of pixels at window scale `scale`, above a bar that is
    /// `bar_height` pixels high at the bottom. It shrinks to fit the window's width and the space above the bar, and is
    /// centred in that space, its origin rounded down to whole pixels.
    pub fn new(window: (u32, u32), scale: f64, main_slots: u32, trash_slots: u32, bar_height: f64) -> Self {
        let panels = if trash_slots > 0 { 2 } else { 1 };
        let main_extra = main_slots.div_ceil(COLUMNS).saturating_sub(MAIN_ROWS);
        let trash_extra = if trash_slots > 0 { trash_slots.div_ceil(COLUMNS).saturating_sub(TRASH_ROWS) } else { 0 };
        let panel_h = PANEL_H + SLOT * f64::from(main_extra.max(trash_extra));
        let w = 2.0 * EDGE + f64::from(panels) * PANEL_W + f64::from(panels - 1) * GAP;
        let h = TITLE + panel_h + EDGE;
        let (width, height) = (f64::from(window.0), f64::from(window.1));
        let room = (height - bar_height).max(0.0);
        let s = scale.min(width / w).min(room / h).max(0.0);
        Self {
            scale: s,
            x0: ((width - w * s) / 2.0).floor(),
            y0: ((room - h * s) / 2.0).floor(),
            w,
            h,
            panels,
            main: main_slots,
            trash: trash_slots,
            panel_h,
        }
    }

    /// The window scale the window is laid out at.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The panels in the window: one, or two with trash slots.
    pub fn panels(&self) -> u32 {
        self.panels
    }

    /// The window's own rectangle.
    pub fn window(&self) -> [f64; 4] {
        self.at(0.0, 0.0, self.w, self.h)
    }

    /// A point given in interface pixels from the window's top left, in window pixels.
    fn point(&self, x: f64, y: f64) -> [f64; 2] {
        [self.x0 + x * self.scale, self.y0 + y * self.scale]
    }

    /// A rectangle given in interface pixels from the window's top left, in window pixels.
    fn at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        let [px, py] = self.point(x, y);
        [px, py, w * self.scale, h * self.scale]
    }

    /// The left edge of panel `panel` (0 for the character's, 1 for the trash's).
    fn panel_x(panel: u32) -> f64 {
        EDGE + f64::from(panel) * (PANEL_W + GAP)
    }

    /// Panel `panel`'s rectangle.
    pub fn panel(&self, panel: u32) -> [f64; 4] {
        self.at(Self::panel_x(panel), TITLE, PANEL_W, self.panel_h)
    }

    /// The character panel's title: its left edge, on the title line's middle.
    pub fn title(&self) -> [f64; 2] {
        self.point(Self::panel_x(0), TITLE_MIDDLE)
    }

    /// The trash label: the trash panel's inner left, on the label's middle.
    pub fn trash_label(&self) -> [f64; 2] {
        self.point(Self::panel_x(1) + INNER, TITLE + TRASH_LABEL)
    }

    /// The close button: its right edge at the last panel's right, its middle on the title line's.
    pub fn close(&self) -> [f64; 4] {
        let right = Self::panel_x(self.panels - 1) + PANEL_W;
        self.at(right - CLOSE, TITLE_MIDDLE - CLOSE / 2.0, CLOSE, CLOSE)
    }

    /// The rectangle of slot `slot` (1-based) of `role`: ten to a row, from the panel's inner corner.
    pub fn slot(&self, role: Role, slot: u32) -> [f64; 4] {
        let index = slot.saturating_sub(1);
        let (row, col) = (f64::from(index / COLUMNS), f64::from(index % COLUMNS));
        let (panel, top) = match role {
            Role::Main => (0, MAIN_TOP),
            Role::Trash => (1, TRASH_TOP),
        };
        self.at(Self::panel_x(panel) + INNER + SLOT * col, TITLE + top + SLOT * row, SLOT, SLOT)
    }

    /// What the point is over: the close button, a slot, the window's frame (else nothing, outside the window).
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        if !inside(self.window(), point) {
            return None;
        }
        if inside(self.close(), point) {
            return Some(Hit::Close);
        }
        for (role, n) in [(Role::Main, self.main), (Role::Trash, self.trash)] {
            if let Some(slot) = (1..=n).find(|slot| inside(self.slot(role, *slot), point)) {
                return Some(Hit::Slot { role, slot });
            }
        }
        Some(Hit::Window)
    }
}

/// Whether the point is inside the rectangle (x, y, width, height).
fn inside(r: [f64; 4], p: (f64, f64)) -> bool {
    p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]
}

/// What a slot shows: the count left in it once the hand's stack is taken out of it, and whether the stack is all of
/// what it had, so that the slot is the selected one (orange, with the hand's picture and no item).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub count: u32,
    pub selected: bool,
}

/// What the slot `slot` of `role` shows, holding `count` items, with the hand's `stack` taken out of it.
pub fn shown(stack: Option<HandStack>, role: Role, slot: u32, count: u32) -> Shown {
    match stack {
        Some(s) if s.role == role && s.slot == slot && count > 0 => {
            if s.n >= count {
                Shown { count: 0, selected: true }
            } else {
                Shown { count: count - s.n, selected: false }
            }
        }
        _ => Shown { count, selected: false },
    }
}

/// The count the hand's item shows beside the mouse: the hand's stack's, else all the character has of the item.
pub fn hand_count(hand: &Hand, main: &[Slot]) -> u32 {
    match (hand.stack, hand.item.as_deref()) {
        (Some(stack), _) => stack.n,
        (None, Some(item)) => count(main, item),
        (None, None) => 0,
    }
}

/// What the window shows, read from the world and the hand at one frame.
pub struct View<'a> {
    /// The window's size in physical pixels, and its scale factor.
    pub window: (u32, u32),
    pub scale: f64,
    /// The bar's height in window pixels: the window fits above it.
    pub bar_height: f64,
    /// The main inventory's slots and the trash slots, and the main inventory's filters.
    pub main: &'a [Slot],
    pub trash: &'a [Slot],
    pub filters: &'a [(u32, String)],
    pub hand: &'a Hand,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
}

/// What the window was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    hit: Option<Hit>,
    stack: Option<HandStack>,
    hand: Option<String>,
    main: Vec<Slot>,
    trash: Vec<Slot>,
    filters: Vec<(u32, String)>,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The window's state: whether it is open, and what it was last drawn from.
#[derive(Default)]
pub struct Window {
    open: bool,
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Window {
    /// Whether the window is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the window.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Draws the window for `view` when it is open and `show`, or clears it. Call once a frame, after the interface
    /// has been updated. True when the drawing changed; [`Window::quads`] is then what it is now.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        gui: Option<&GuiDb>,
        show: bool,
        view: &View,
    ) -> bool {
        let Some(gui) = gui.filter(|_| show && self.open) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let layout =
            Layout::new(view.window, view.scale, view.main.len() as u32, view.trash.len() as u32, view.bar_height);
        let key = Key {
            layout,
            hit: view.cursor.and_then(|p| layout.hit(p)),
            stack: view.hand.shown_stack(view.main),
            hand: view.hand.item.clone(),
            main: view.main.to_vec(),
            trash: view.trash.to_vec(),
            filters: view.filters.to_vec(),
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, view, &key, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The window's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// A slot of the window: its role and number (1-based), its item, and the filter set on it.
type Cell<'a> = (Role, u32, &'a Slot, Option<&'a str>);

/// Every slot of the window in order: the main inventory's, then the trash's.
fn cells<'a>(view: &View<'a>) -> Vec<Cell<'a>> {
    let filters = view.filters;
    let main = view.main.iter().enumerate().map(|(i, slot)| {
        let n = i as u32 + 1;
        let filter = filters.iter().find(|(f, _)| *f == n).map(|(_, item)| item.as_str());
        (Role::Main, n, slot, filter)
    });
    let trash = view.trash.iter().enumerate().map(|(i, slot)| (Role::Trash, i as u32 + 1, slot, None));
    main.chain(trash).collect()
}

/// A copy of a sprite's layer drawn `px` pixels wide at interface scale 1.
fn fit(layer: &Layer, px: f64) -> Layer {
    let mut fitted = layer.clone();
    fitted.scale = (px / f64::from(layer.rect.w.max(1))) as f32;
    fitted
}

/// A picture in the middle of `rect` (window pixels), at interface scale `s` and opacity `alpha`.
fn centred(ui: &mut Ui, out: &mut Vec<UiQuad>, layer: &Layer, rect: [f64; 4], s: f64, alpha: f32) {
    let px = f64::from(layer.rect.w) * f64::from(layer.scale) * s;
    let at = [rect[0] + (rect[2] - px) / 2.0, rect[1] + (rect[3] - px) / 2.0];
    ui.icon(out, std::slice::from_ref(layer), at, s, alpha);
}

/// The quads of the window: its frame, the panels with their titles, the close button, then each slot with its item,
/// its filter, the hand's picture, and the glow of the hovered slot last.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, view: &View, key: &Key, out: &mut Vec<UiQuad>) {
    let layout = &key.layout;
    let s = layout.scale();
    if let Some(frame) = gui.frames.get("frame") {
        ui.look(out, &frame.look, layout.window(), s);
    }
    if let Some(panel) = gui.frames.get("inside_shallow_frame") {
        for p in 0..layout.panels() {
            ui.look(out, &panel.look, layout.panel(p), s);
        }
    }
    if let Some(font) = gui.fonts.get("heading-1") {
        let [x, y] = layout.title();
        let at = TextAt { x, y, align: Align::Left, middle: true };
        ui.text(renderer, out, font, font.size * s as f32, "Character", at, TITLE_COLOUR, 0.0);
    }
    if !view.trash.is_empty()
        && let Some(font) = gui.fonts.get("default-bold")
    {
        let [x, y] = layout.trash_label();
        let at = TextAt { x, y, align: Align::Left, middle: true };
        ui.text(renderer, out, font, font.size * s as f32, "Trash slots", at, WHITE, 0.0);
    }
    let close_style = gui.buttons.get("close_button");
    let slot_style = gui.buttons.get("inventory_slot");
    let filter_style = gui.buttons.get("filter_inventory_slot");
    for style in [close_style, slot_style, filter_style].into_iter().flatten() {
        ui.prepare(&style.hovered);
    }
    if let Some(style) = slot_style {
        ui.prepare(&style.selected);
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    let mut glow = None;
    let close_hovered = key.hit == Some(Hit::Close);
    if let Some(style) = close_style {
        let look = if close_hovered { &style.hovered } else { &style.normal };
        ui.slot_look(out, &mut glow, look, layout.close(), s, close_hovered);
    }
    if let Some(picture) = gui.sprites.get("close") {
        centred(ui, out, &fit(picture, CLOSE_PICTURE), layout.close(), s, 1.0);
    }
    for (role, slot, item, filter) in cells(view) {
        let rect = layout.slot(role, slot);
        let held = shown(key.stack, role, slot, item.as_ref().map_or(0, |(_, n)| *n));
        let hovered = key.hit == Some(Hit::Slot { role, slot });
        let base = if filter.is_some() { filter_style.or(slot_style) } else { slot_style };
        let look = match (base, slot_style) {
            (Some(style), _) if hovered => Some(&style.hovered),
            (_, Some(style)) if held.selected => Some(&style.selected),
            (Some(style), _) => Some(&style.normal),
            (None, _) => None,
        };
        if let Some(look) = look {
            ui.slot_look(out, &mut glow, look, rect, s, hovered);
        }
        if held.selected {
            if let Some(hand) = gui.sprites.get("hand_black") {
                centred(ui, out, &fit(hand, ICON), rect, s, 1.0);
            }
            continue;
        }
        match (item, filter) {
            (Some((name, _)), _) => {
                if let Some(layers) = gui.icons.get(name) {
                    ui.item_in_slot(renderer, out, gui, layers, rect, s, held.count);
                }
            }
            // A filter on an empty slot shows its item faint, as the quickbar does for items you have none of.
            (None, Some(name)) => {
                if let Some(layers) = gui.icons.get(name) {
                    ui.item_in_slot(renderer, out, gui, layers, rect, s, 0);
                }
            }
            (None, None) if role == Role::Trash => {
                if let Some(picture) = gui.sprites.get("empty_trash_slot") {
                    centred(ui, out, &fit(picture, ICON), rect, s, EMPTY_TRASH_ALPHA);
                }
            }
            (None, None) => {}
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn one_panel_is_448_wide_and_two_are_884_and_both_are_centred_above_the_bar() {
        // The character alone: 80 slots, 8 rows, no trash: 448 x 548, the bar 96 pixels high at the bottom.
        let one = Layout::new((1856, 1016), 1.0, 80, 0, 96.0);
        assert_eq!(one.window(), [704.0, 186.0, 448.0, 548.0]);
        assert_eq!(one.panel(0), [716.0, 226.0, 424.0, 496.0]);
        // With the trash slots as well: 884 wide, centred.
        let two = Layout::new((1856, 1016), 1.0, 80, 20, 96.0);
        assert_eq!(two.window(), [486.0, 186.0, 884.0, 548.0]);
        assert_eq!(two.panel(1), [486.0 + 448.0, 226.0, 424.0, 496.0]);
    }

    #[test]
    fn slots_are_ten_to_a_row_from_each_panel_s_corner() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0);
        assert!(near(l.slot(Role::Main, 1), [510.0, 271.0, 40.0, 40.0]), "the first main slot");
        assert!(near(l.slot(Role::Main, 11), [510.0, 311.0, 40.0, 40.0]), "the first of the second row");
        assert!(near(l.slot(Role::Trash, 1), [486.0 + 448.0 + 12.0, 186.0 + 40.0 + 365.0, 40.0, 40.0]));
    }

    #[test]
    fn a_tall_inventory_makes_both_panels_taller_by_a_row_each_beyond_the_room() {
        // 120 main slots are 12 rows: one row more than fits; the window grows by 40.
        assert_eq!(Layout::new((1856, 1016), 1.0, 120, 0, 96.0).window()[3], 588.0);
        // Trash of 40 is 4 rows: one more than the 3 that fit, so the window grows too.
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 40, 96.0).window()[3], 588.0);
        // Within the room: no change.
        assert_eq!(Layout::new((1856, 1016), 1.0, 110, 30, 96.0).window()[3], 548.0);
    }

    #[test]
    fn the_window_shrinks_to_fit_the_width_or_the_space_above_the_bar() {
        // 884 wide in 800: scaled to 800 / 884.
        let narrow = Layout::new((800, 600), 1.0, 80, 20, 96.0);
        assert!((narrow.scale() - 800.0 / 884.0).abs() < 1e-9);
        assert!(narrow.window()[2] <= 800.0 + 1e-9);
        // 548 high in the 504 above a 96 pixel bar in 600: scaled to 504 / 548.
        let short = Layout::new((1856, 600), 1.0, 80, 0, 96.0);
        assert!((short.scale() - 504.0 / 548.0).abs() < 1e-9);
        assert!(short.window()[1] >= 0.0 && short.window()[1] + short.window()[3] <= 504.0 + 1e-9);
        // A smaller scale is kept as it is.
        assert_eq!(Layout::new((1856, 1016), 0.5, 80, 0, 96.0).scale(), 0.5);
    }

    #[test]
    fn the_hit_test_finds_slots_the_close_button_and_the_frame() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(l.hit(centre(l.slot(Role::Main, 1))), Some(Hit::Slot { role: Role::Main, slot: 1 }));
        assert_eq!(l.hit(centre(l.slot(Role::Main, 80))), Some(Hit::Slot { role: Role::Main, slot: 80 }));
        assert_eq!(l.hit(centre(l.slot(Role::Trash, 20))), Some(Hit::Slot { role: Role::Trash, slot: 20 }));
        assert_eq!(l.hit(centre(l.close())), Some(Hit::Close));
        assert_eq!(l.hit((l.window()[0] + 2.0, l.window()[1] + 2.0)), Some(Hit::Window), "the frame's corner");
        assert_eq!(l.hit((10.0, 10.0)), None, "outside the window");
        // A slot number past the inventory's is not a slot.
        let small = Layout::new((1856, 1016), 1.0, 5, 0, 96.0);
        assert_eq!(small.hit(centre(small.slot(Role::Main, 6))), Some(Hit::Window), "the empty place of slot 6");
    }

    #[test]
    fn a_slot_shows_what_is_left_once_the_hand_has_its_part() {
        let part = Some(HandStack { role: Role::Main, slot: 3, n: 7 });
        assert_eq!(shown(part, Role::Main, 3, 30), Shown { count: 23, selected: false }, "part held: the rest");
        assert_eq!(shown(part, Role::Main, 4, 30), Shown { count: 30, selected: false }, "another slot");
        assert_eq!(shown(part, Role::Trash, 3, 30), Shown { count: 30, selected: false }, "another inventory");
        let all = Some(HandStack { role: Role::Main, slot: 3, n: 30 });
        assert_eq!(shown(all, Role::Main, 3, 30), Shown { count: 0, selected: true }, "all held: the selected slot");
        assert_eq!(
            shown(all, Role::Main, 3, 0),
            Shown { count: 0, selected: false },
            "an empty slot is never selected"
        );
        assert_eq!(shown(None, Role::Main, 3, 30), Shown { count: 30, selected: false });
    }

    #[test]
    fn the_hand_shows_its_stack_s_count_or_all_the_character_has() {
        let main: Vec<Slot> = vec![Some(("iron-plate".into(), 30)), None, Some(("iron-plate".into(), 20))];
        let mut hand = Hand { item: Some("iron-plate".into()), ..Hand::default() };
        assert_eq!(hand_count(&hand, &main), 50, "all the character has");
        hand.stack = Some(HandStack { role: Role::Main, slot: 1, n: 12 });
        assert_eq!(hand_count(&hand, &main), 12, "the stack's count");
        assert_eq!(hand_count(&Hand::default(), &main), 0);
    }
}
