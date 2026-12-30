//! The character window: the main inventory, the trash slots and the crafting panel as the game shows them, the hand's
//! stack marked in its slot, and a close button. The layout and the hit test are pure; the drawing goes through `ui`
//! with the interface's styles, and is made again only when what it shows has changed. The clicks are the window's
//! input in `main.rs` (the slots' table is `click`, the crafting panel's is `crafting::click`).

use std::collections::{HashMap, HashSet};

use unleashed_assets::gui::{FontStyle, GuiDb, Look};
use unleashed_assets::{Layer, Words};
use unleashed_protocol::{Command, ItemId, Recipe, Role, TransferKind};
use unleashed_render::{Renderer, UiQuad};

use crate::crafting::{self, Page, Search};
use crate::hand::{Hand, HandStack, Slot, count};
use crate::machine::Accept;
use crate::quickbar::Button;
use crate::ui::{Align, BLACK, ICON, TextAt, Ui, WHITE};

// The window's measures at interface scale 1 (px), as the game has them.

/// The gap from the window's edge to a panel, and between two panels.
pub const EDGE: f64 = 12.0;
pub const GAP: f64 = 12.0;
/// A panel's width, and its height with up to 11 rows of main slots and 3 of trash (each row beyond adds a row).
pub const PANEL_W: f64 = 424.0;
const PANEL_H: f64 = 496.0;
/// The title line above the panels, and the middle of its text below the window's top.
pub const TITLE: f64 = 40.0;
pub const TITLE_MIDDLE: f64 = 20.0;
/// A slot's size, the slots per row, and the panel's inner margin.
pub const SLOT: f64 = 40.0;
pub const COLUMNS: u32 = 10;
pub const INNER: f64 = 12.0;
/// Where the main slots start in their panel, and the trash label's middle and the trash slots' top, in the panel.
const MAIN_TOP: f64 = 45.0;
const TRASH_LABEL: f64 = 347.0;
const TRASH_TOP: f64 = 365.0;
/// The rows the panels' height has room for: the main inventory's, and the trash's.
const MAIN_ROWS: u32 = 11;
const TRASH_ROWS: u32 = 3;
/// The close button's size (its middle is the title line's), and the close picture's size in it.
pub const CLOSE: f64 = 24.0;
pub const CLOSE_PICTURE: f64 = 16.0;
/// The empty trash slot's picture is drawn at this opacity (measured: faint over the slot).
const EMPTY_TRASH_ALPHA: f32 = 0.25;
/// A group tab's icon is 64 pixels square at interface scale 1.
const TAB_ICON: f64 = 64.0;
/// The search button, its field and the gap between them and the close button, at interface scale 1 (px). The
/// field's text is inset this far from its left and right edges.
const SEARCH: f64 = 24.0;
const FIELD_W: f64 = 104.0;
const FIELD_H: f64 = 24.0;
const SEARCH_GAP: f64 = 8.0;
const FIELD_INSET: f64 = 3.0;
/// A disabled group's icon is drawn at this opacity (the game's grey).
const DISABLED_ICON_ALPHA: f32 = 0.5;
/// The "Nothing found" band's colour (84, 36, 36).
const BAND: [f32; 4] = [84.0 / 255.0, 36.0 / 255.0, 36.0 / 255.0, 1.0];
/// The title's colour (255, 230, 192).
pub const TITLE_COLOUR: [f32; 4] = [1.0, 230.0 / 255.0, 192.0 / 255.0, 1.0];

/// What the mouse is over in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A slot of an inventory: its role and its number (1-based).
    Slot { role: Role, slot: u32 },
    /// The close button.
    Close,
    /// A group tab or a recipe cell of the crafting panel.
    Crafting(crafting::Hit),
    /// The search button, which opens or closes the search.
    Search,
    /// The search field, while the search is open: a press puts the keyboard in it.
    Field,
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
    /// The panels: the character's, the trash's when there are trash slots, and the crafting panel last.
    panels: u32,
    main: u32,
    trash: u32,
    /// A panel's height at scale 1 (px).
    panel_h: f64,
}

impl Layout {
    /// The window for `main_slots` and `trash_slots` in a `window` of pixels at window scale `scale`, above a bar that is
    /// `bar_height` pixels high at the bottom, with the crafting panel's `tabs` group tabs. It shrinks to fit the window's
    /// width and the space above the bar, and is centred in that space, its origin rounded down to whole pixels.
    pub fn new(
        window: (u32, u32),
        scale: f64,
        main_slots: u32,
        trash_slots: u32,
        bar_height: f64,
        tabs: usize,
    ) -> Self {
        // The character's panel, the trash's when there are trash slots, and the crafting panel.
        let panels = if trash_slots > 0 { 3 } else { 2 };
        let main_extra = main_slots.div_ceil(COLUMNS).saturating_sub(MAIN_ROWS);
        let trash_extra = if trash_slots > 0 { trash_slots.div_ceil(COLUMNS).saturating_sub(TRASH_ROWS) } else { 0 };
        let tab_rows = crafting::tab_rows(tabs) as f64;
        let panel_h = PANEL_H + SLOT * f64::from(main_extra.max(trash_extra)) + crafting::TAB_H * (tab_rows - 1.0);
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

    /// The panels in the window: the character's, the trash's when there are trash slots, and the crafting panel.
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

    /// The crafting panel's title: its left edge, on the title line's middle.
    pub fn crafting_title(&self) -> [f64; 2] {
        self.point(Self::panel_x(self.panels - 1), TITLE_MIDDLE)
    }

    /// The crafting panel's rectangle (the last panel).
    pub fn crafting(&self) -> [f64; 4] {
        self.panel(self.panels - 1)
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
            // The chest's and the machines' slots have no place in this window (chest.rs lays them out).
            Role::Chest
            | Role::VehicleTrash
            | Role::Input
            | Role::Output
            | Role::Fuel
            | Role::Burnt
            | Role::Modules
            | Role::TurretAmmo
            | Role::CarAmmo
            | Role::Trunk => (0, MAIN_TOP),
        };
        self.at(Self::panel_x(panel) + INNER + SLOT * col, TITLE + top + SLOT * row, SLOT, SLOT)
    }

    /// The search button: left of the close button, 8 apart, on the title line's middle.
    pub fn search_button(&self) -> [f64; 4] {
        let right = Self::panel_x(self.panels - 1) + PANEL_W;
        let x = right - CLOSE - SEARCH_GAP - SEARCH;
        self.at(x, TITLE_MIDDLE - SEARCH / 2.0, SEARCH, SEARCH)
    }

    /// The search field: left of the search button, 8 apart, on the same line.
    pub fn field(&self) -> [f64; 4] {
        let right = Self::panel_x(self.panels - 1) + PANEL_W;
        let left = right - CLOSE - SEARCH_GAP - SEARCH - SEARCH_GAP - FIELD_W;
        self.at(left, TITLE_MIDDLE - FIELD_H / 2.0, FIELD_W, FIELD_H)
    }

    /// What the point is over: the close button, the search button, the search field (while `searching`), a slot,
    /// the crafting panel's tabs and cells (`grid`), the window's frame (else nothing, outside the window).
    pub fn hit(&self, point: (f64, f64), grid: &crafting::Grid, searching: bool) -> Option<Hit> {
        if !inside(self.window(), point) {
            return None;
        }
        if inside(self.close(), point) {
            return Some(Hit::Close);
        }
        if inside(self.search_button(), point) {
            return Some(Hit::Search);
        }
        if searching && inside(self.field(), point) {
            return Some(Hit::Field);
        }
        for (role, n) in [(Role::Main, self.main), (Role::Trash, self.trash)] {
            if let Some(slot) = (1..=n).find(|slot| inside(self.slot(role, *slot), point)) {
                return Some(Hit::Slot { role, slot });
            }
        }
        Some(grid.hit(point).map_or(Hit::Window, Hit::Crafting))
    }
}

/// Whether the point is inside the rectangle (x, y, width, height).
pub fn inside(r: [f64; 4], p: (f64, f64)) -> bool {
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
    match (hand.stack, hand.item.as_ref()) {
        (Some(stack), _) => stack.n,
        (None, Some(item)) => count(main, item),
        (None, None) => 0,
    }
}

/// The grid of the crafting panel for `layout`, from the pages: the open page's rows, and the first row in view.
pub fn crafting_grid(layout: &Layout, pages: &[Page], panel: &crafting::Panel) -> crafting::Grid {
    let rows: Vec<usize> = panel.page(pages).map(|i| pages[i].rows.iter().map(Vec::len).collect()).unwrap_or_default();
    let scroll = panel.scroll(rows.len(), crafting::VISIBLE_ROWS);
    let disabled = pages.iter().map(|page| page.rows.is_empty()).collect();
    let shape = crafting::Shape::full(pages.len());
    crafting::Grid::new(layout.crafting(), layout.scale(), shape, pages.len(), &rows, scroll).disabled(disabled)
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
    pub filters: &'a [(u32, ItemId)],
    pub hand: &'a Hand,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
    /// The world's recipes (sorted), how many times their list has changed, and how many of each can be made now.
    pub recipes: &'a [Recipe],
    pub recipes_rev: u64,
    pub craftable: &'a HashMap<String, u32>,
    /// The words the labels are shown in (the panels' titles and the trash's label), and whether they are loaded (the
    /// search finds recipes by their names in them).
    pub words: &'a Words,
    pub words_loaded: bool,
}

/// What the window was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    hit: Option<Hit>,
    stack: Option<HandStack>,
    hand: Option<ItemId>,
    main: Vec<Slot>,
    trash: Vec<Slot>,
    filters: Vec<(u32, ItemId)>,
    crafting: crafting::Panel,
    craftable: HashMap<String, u32>,
    recipes_rev: u64,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The window's state: whether it is open, the crafting panel's and its pages, and what it was last drawn from.
#[derive(Default)]
pub struct Window {
    open: bool,
    crafting: crafting::Panel,
    pages: crafting::PageCache,
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Window {
    /// Whether the window is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The crafting panel's state: the open group and the scroll.
    pub fn crafting(&self) -> &crafting::Panel {
        &self.crafting
    }

    /// The crafting panel's state, to open a group or scroll.
    pub fn crafting_mut(&mut self) -> &mut crafting::Panel {
        &mut self.crafting
    }

    /// The crafting panel's pages, as last made from the recipes (see [`Window::update`]).
    pub fn crafting_pages(&self) -> &[Page] {
        self.pages.pages()
    }

    /// Opens or closes the window. Closing the window ends the search.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        if !open {
            self.search_close();
        }
    }

    /// Whether the search is open (its field is shown).
    pub fn searching(&self) -> bool {
        self.crafting.search.is_some()
    }

    /// Whether the keyboard is in the search field: typing goes there.
    pub fn search_typing(&self) -> bool {
        self.crafting.search.as_ref().is_some_and(|search| search.typing)
    }

    /// The search text ("" without a search).
    pub fn search_text(&self) -> &str {
        self.crafting.search_text()
    }

    /// Opens the search with the keyboard in its field, or puts the keyboard back in the open field.
    pub fn search_open(&mut self) {
        match self.crafting.search.as_mut() {
            Some(search) => search.typing = true,
            None => {
                self.crafting.search = Some(Search { text: String::new(), typing: true });
                log::info!("search: open");
            }
        }
    }

    /// Puts the keyboard in the search field (`true`) or takes it out (`false`). Nothing without a search.
    pub fn search_set_typing(&mut self, typing: bool) {
        if let Some(search) = self.crafting.search.as_mut() {
            search.typing = typing;
        }
    }

    /// Changes the search text (see [`crafting::Panel::set_search_text`]).
    pub fn search_set_text(&mut self, text: String) {
        self.crafting.set_search_text(text);
    }

    /// Closes the search: its field goes, the text is cleared and every group is shown again. Nothing when it is
    /// not open.
    pub fn search_close(&mut self) {
        if self.crafting.search.take().is_some() {
            self.crafting.scroll = 0;
            log::info!("search: closed");
        }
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
        // The pages follow the recipes whether or not the window is drawn, so that a click sees the current ones.
        self.pages.update(view.recipes, view.recipes_rev, self.crafting.search_text(), view.words, view.words_loaded);
        let Some(gui) = gui.filter(|_| show && self.open) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let pages = self.pages.pages();
        let layout = Layout::new(
            view.window,
            view.scale,
            view.main.len() as u32,
            view.trash.len() as u32,
            view.bar_height,
            pages.len(),
        );
        let grid = crafting_grid(&layout, pages, &self.crafting);
        let searching = self.crafting.search.is_some();
        let key = Key {
            layout,
            hit: view.cursor.and_then(|p| layout.hit(p, &grid, searching)),
            stack: view.hand.shown_stack(view.main),
            hand: view.hand.item.clone(),
            main: view.main.to_vec(),
            trash: view.trash.to_vec(),
            filters: view.filters.to_vec(),
            crafting: self.crafting.clone(),
            craftable: view.craftable.clone(),
            recipes_rev: view.recipes_rev,
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, view, &key, pages, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The window's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// A slot of the window: its role and number (1-based), its item, and the filter set on it.
type Cell<'a> = (Role, u32, &'a Slot, Option<&'a ItemId>);

/// Every slot of the window in order: the main inventory's, then the trash's.
fn cells<'a>(view: &View<'a>) -> Vec<Cell<'a>> {
    let filters = view.filters;
    let main = view.main.iter().enumerate().map(|(i, slot)| {
        let n = i as u32 + 1;
        let filter = filters.iter().find(|(f, _)| *f == n).map(|(_, item)| item);
        (Role::Main, n, slot, filter)
    });
    let trash = view.trash.iter().enumerate().map(|(i, slot)| (Role::Trash, i as u32 + 1, slot, None));
    main.chain(trash).collect()
}

/// A copy of a sprite's layer drawn `px` pixels wide at interface scale 1.
pub fn fit(layer: &Layer, px: f64) -> Layer {
    let mut fitted = layer.clone();
    fitted.scale = (px / f64::from(layer.rect.w.max(1))) as f32;
    fitted
}

/// A picture in the middle of `rect` (window pixels), at interface scale `s` and opacity `alpha`.
pub fn centred(ui: &mut Ui, out: &mut Vec<UiQuad>, layer: &Layer, rect: [f64; 4], s: f64, alpha: f32) {
    let px = f64::from(layer.rect.w) * f64::from(layer.scale) * s;
    let at = [rect[0] + (rect[2] - px) / 2.0, rect[1] + (rect[3] - px) / 2.0];
    ui.icon(out, std::slice::from_ref(layer), at, s, alpha);
}

/// The window's frame over `window` and the insets of its `panels` (window pixels), at interface scale `s`.
pub fn frame(ui: &mut Ui, out: &mut Vec<UiQuad>, gui: &GuiDb, window: [f64; 4], panels: &[[f64; 4]], s: f64) {
    if let Some(frame) = gui.frames.get("frame") {
        ui.look(out, &frame.look, window, s);
    }
    if let Some(panel) = gui.frames.get("inside_shallow_frame") {
        for rect in panels {
            ui.look(out, &panel.look, *rect, s);
        }
    }
}

/// A line of `text` in `font`, left aligned on its middle at `at` (window pixels), in `colour`, at interface scale `s`.
#[allow(clippy::too_many_arguments)]
pub fn label(
    ui: &mut Ui,
    renderer: &mut Renderer,
    out: &mut Vec<UiQuad>,
    font: &FontStyle,
    at: [f64; 2],
    text: &str,
    colour: [f32; 4],
    s: f64,
) {
    let at = TextAt { x: at[0], y: at[1], align: Align::Left, middle: true };
    ui.text(renderer, out, font, font.size * s as f32, text, at, colour, 0.0);
}

/// The close button over `rect` (window pixels): its look, hovered when `hovered` (its glow is kept in `glow`, drawn
/// last), and its picture.
pub fn close_button<'a>(
    ui: &mut Ui,
    out: &mut Vec<UiQuad>,
    gui: &'a GuiDb,
    glow: &mut Option<(&'a Look, [f64; 4])>,
    rect: [f64; 4],
    hovered: bool,
    s: f64,
) {
    if let Some(style) = gui.buttons.get("close_button") {
        let look = if hovered { &style.hovered } else { &style.normal };
        ui.slot_look(out, glow, look, rect, s, hovered);
    }
    if let Some(picture) = gui.sprites.get("close") {
        centred(ui, out, &fit(picture, CLOSE_PICTURE), rect, s, 1.0);
    }
}

/// The look of a character's slot (its button style): the filter's style when it has a filter, the hovered look when
/// `hovered`, the selected look when the hand's stack is all of it (`selected`), else the normal look. None when the
/// interface has no such style.
pub fn character_look(gui: &GuiDb, filtered: bool, hovered: bool, selected: bool) -> Option<&Look> {
    let slot_style = gui.buttons.get("inventory_slot");
    let filter_style = gui.buttons.get("filter_inventory_slot");
    let base = if filtered { filter_style.or(slot_style) } else { slot_style };
    match (base, slot_style) {
        (Some(style), _) if hovered => Some(&style.hovered),
        (_, Some(style)) if selected => Some(&style.selected),
        (Some(style), _) => Some(&style.normal),
        (None, _) => None,
    }
}

/// One slot as a window draws it: its role and rectangle (window pixels), its look, whether the mouse is over it, its
/// item, its filter and the hand's part of it (see [`shown`]).
pub struct SlotDraw<'a> {
    pub role: Role,
    pub rect: [f64; 4],
    pub look: Option<&'a Look>,
    pub hovered: bool,
    pub item: &'a Slot,
    pub filter: Option<&'a ItemId>,
    pub held: Shown,
}

/// Draws a slot: its look (its glow kept in `glow` when hovered), then the hand's picture over it when the hand's stack
/// is all of it, else its item (faint when only its filter shows), or the empty trash picture.
pub fn slot_cell<'a>(
    ui: &mut Ui,
    renderer: &mut Renderer,
    out: &mut Vec<UiQuad>,
    gui: &'a GuiDb,
    glow: &mut Option<(&'a Look, [f64; 4])>,
    s: f64,
    cell: SlotDraw<'a>,
) {
    if let Some(look) = cell.look {
        ui.slot_look(out, glow, look, cell.rect, s, cell.hovered);
    }
    if cell.held.selected {
        if let Some(hand) = gui.sprites.get("hand_black") {
            centred(ui, out, &fit(hand, ICON), cell.rect, s, 1.0);
        }
        return;
    }
    match (cell.item, cell.filter) {
        (Some((name, _)), _) => {
            if let Some(layers) = gui.icons.get(name.name()) {
                ui.item_in_slot(renderer, out, gui, name.name(), layers, cell.rect, s, cell.held.count, name.quality());
            }
        }
        // A filter on an empty slot shows its item faint, as the quickbar does for items you have none of.
        (None, Some(name)) => {
            if let Some(layers) = gui.icons.get(name.name()) {
                ui.item_in_slot(renderer, out, gui, name.name(), layers, cell.rect, s, 0, name.quality());
            }
        }
        (None, None) if cell.role == Role::Trash => {
            if let Some(picture) = gui.sprites.get("empty_trash_slot") {
                centred(ui, out, &fit(picture, ICON), cell.rect, s, EMPTY_TRASH_ALPHA);
            }
        }
        (None, None) => {}
    }
}

/// The quads of the window: its frame, the panels with their titles, the close button, then each slot with its item,
/// its filter, the hand's picture, and the glow of the hovered slot last.
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    key: &Key,
    pages: &[Page],
    out: &mut Vec<UiQuad>,
) {
    let layout = &key.layout;
    let s = layout.scale();
    let panels: Vec<[f64; 4]> = (0..layout.panels()).map(|p| layout.panel(p)).collect();
    frame(ui, out, gui, layout.window(), &panels, s);
    if let Some(style) = gui.buttons.get("frame_action_button") {
        let look = if key.crafting.search.is_some() {
            &style.selected
        } else if key.hit == Some(Hit::Search) {
            &style.hovered
        } else {
            &style.normal
        };
        ui.look(out, look, layout.search_button(), s);
        if let Some(picture) = gui.sprites.get("search") {
            centred(ui, out, &fit(picture, CLOSE_PICTURE), layout.search_button(), s, 1.0);
        }
    }
    if let (Some(search), Some(field)) = (key.crafting.search.as_ref(), gui.fields.get("search_popup_textfield")) {
        let rect = layout.field();
        ui.look(out, if search.typing { &field.active } else { &field.default }, rect, s);
        if let Some(font) = gui.fonts.get(&field.font) {
            field_text(ui, renderer, font, out, rect, &search.text, search.typing, s);
        }
    }
    if let Some(font) = gui.fonts.get("heading-1") {
        let title = view.words.ui("gui", "character");
        label(ui, renderer, out, font, layout.title(), title, TITLE_COLOUR, s);
        let title = view.words.ui("gui", "crafting");
        label(ui, renderer, out, font, layout.crafting_title(), title, TITLE_COLOUR, s);
    }
    if !view.trash.is_empty()
        && let Some(font) = gui.fonts.get("default-bold")
    {
        let text = view.words.ui("gui-logistic", "trash-slots");
        label(ui, renderer, out, font, layout.trash_label(), text, WHITE, s);
    }
    let slot_style = gui.buttons.get("inventory_slot");
    for style in
        [gui.buttons.get("close_button"), slot_style, gui.buttons.get("filter_inventory_slot")].into_iter().flatten()
    {
        ui.prepare(&style.hovered);
    }
    if let Some(style) = slot_style {
        ui.prepare(&style.selected);
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    let mut glow = None;
    close_button(ui, out, gui, &mut glow, layout.close(), key.hit == Some(Hit::Close), s);
    for (role, slot, item, filter) in cells(view) {
        let hovered = key.hit == Some(Hit::Slot { role, slot });
        let held = shown(key.stack, role, slot, item.as_ref().map_or(0, |(_, n)| *n));
        let look = character_look(gui, filter.is_some(), hovered, held.selected);
        let rect = layout.slot(role, slot);
        slot_cell(ui, renderer, out, gui, &mut glow, s, SlotDraw { role, rect, look, hovered, item, filter, held });
    }
    let grid = crafting_grid(layout, pages, &key.crafting);
    let open = key.crafting.page(pages);
    let scroll = open.map_or(0, |i| key.crafting.scroll(pages[i].rows.len(), crafting::VISIBLE_ROWS));
    let hovered = match key.hit {
        Some(Hit::Crafting(hit)) => Some(hit),
        _ => None,
    };
    draw_crafting(
        ui,
        renderer,
        gui,
        &grid,
        pages,
        open,
        scroll,
        hovered,
        view.recipes,
        |name| Some(key.craftable.get(name).copied().unwrap_or(0)),
        &gui.recipe_icons,
        None,
        &[],
        s,
        out,
        &mut glow,
    );
    // The "nothing found" band of an empty search, over the grid, in the character window.
    if open.is_none() && !key.crafting.search_text().is_empty() {
        if let Some(white) = ui.white(renderer) {
            Ui::fill(out, grid.band(), white, BAND);
        }
        if let Some(font) = gui.fonts.get("default-bold") {
            let [x, y, w, h] = grid.band();
            let at = TextAt { x: x + w / 2.0, y: y + h / 2.0, align: Align::Centre, middle: true };
            let text = view.words.ui("gui", "nothing-found");
            ui.text(renderer, out, font, font.size * s as f32, text, at, WHITE, 0.0);
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// The search field's text, the end of it when it is too wide, and its caret (1 pixel) after it while the keyboard is in
/// it. `rect` is the field in window pixels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn field_text(
    ui: &mut Ui,
    renderer: &mut Renderer,
    font: &FontStyle,
    out: &mut Vec<UiQuad>,
    rect: [f64; 4],
    text: &str,
    typing: bool,
    s: f64,
) {
    field_text_in(ui, renderer, font, out, rect, text, typing, s, false, BLACK);
}

/// [`field_text`] with its text centred in the field when `centred` is set, and in `colour`. The caret follows the
/// text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn field_text_in(
    ui: &mut Ui,
    renderer: &mut Renderer,
    font: &FontStyle,
    out: &mut Vec<UiQuad>,
    rect: [f64; 4],
    text: &str,
    typing: bool,
    s: f64,
    centred: bool,
    colour: [f32; 4],
) {
    let em = font.size * s as f32;
    let avail = rect[2] - 2.0 * FIELD_INSET * s;
    let starts = text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len()));
    let shown = starts.map(|i| &text[i..]).find(|t| f64::from(ui.text_width(font, em, t)) <= avail).unwrap_or("");
    let width = f64::from(ui.text_width(font, em, shown));
    let x = if centred { rect[0] + (rect[2] - width) / 2.0 } else { rect[0] + FIELD_INSET * s };
    let middle = rect[1] + rect[3] / 2.0;
    if !shown.is_empty() {
        let at = TextAt { x, y: middle, align: Align::Left, middle: true };
        ui.text(renderer, out, font, em, shown, at, colour, 0.0);
    }
    if typing && let Some(white) = ui.white(renderer) {
        Ui::fill(out, [x + width, rect[1] + 4.0 * s, s, rect[3] - 8.0 * s], white, BLACK);
    }
}

/// How a crafting cell `cell` is drawn: whether it has the hovered look, and whether that look glows. The cell is lit when
/// it is hovered or it is `chosen` (a picker's slot holds its item). A hovered cell always glows, the chosen one only
/// while no other cell or tab is hovered (the caller keeps a glow that is already there, as the close button's).
pub fn cell_look(hovered: Option<crafting::Hit>, cell: crafting::Hit, chosen: bool) -> (bool, bool) {
    let is_hovered = hovered == Some(cell);
    (is_hovered || chosen, is_hovered || (chosen && hovered.is_none()))
}

/// The crafting grid's tabs and recipe cells, drawn the same in the character window, the recipe chooser and the item
/// picker: `grid` (its places), the `pages` with the open one `open` and its first row in view `scroll`, the hovered
/// place `hovered`, and each recipe's icon from `recipes` (`icons` by name). `count` gives a recipe's count (its icon is
/// faint at 0); None draws the icon alone, with the normal look. The chosen cell is drawn hovered. A cell named in
/// `taken` has the red look and never the hovered one or a glow. The "nothing found" band is the caller's.
#[allow(clippy::too_many_arguments)]
pub fn draw_crafting<'a>(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &'a GuiDb,
    grid: &crafting::Grid,
    pages: &[Page],
    open: Option<usize>,
    scroll: usize,
    hovered: Option<crafting::Hit>,
    recipes: &[Recipe],
    count: impl Fn(&str) -> Option<u32>,
    icons: &HashMap<String, Vec<Layer>>,
    chosen: Option<&str>,
    taken: &[String],
    s: f64,
    out: &mut Vec<UiQuad>,
    glow: &mut Option<(&'a Look, [f64; 4])>,
) {
    if let Some(frame) = gui.frames.get("deep_frame_in_shallow_frame") {
        ui.look(out, &frame.look, grid.recess(), s);
    }
    let tab_style = gui.buttons.get("filter_group_button_tab_slightly_larger");
    // The open tab takes the game's dark grey look, the selected base of its tab style (filter_group_tab).
    let open_look = gui.buttons.get("filter_group_tab").map(|style| &style.selected);
    let slot_style = gui.buttons.get("slot");
    let red = gui.buttons.get("red_slot_button");
    for style in [tab_style, slot_style].into_iter().flatten() {
        ui.prepare(&style.hovered);
    }
    if let Some(style) = red {
        ui.prepare(&style.normal);
    }
    if let Some(style) = tab_style {
        ui.prepare(&style.selected);
    }
    if let Some(look) = open_look {
        ui.prepare(look);
    }
    for (n, page) in pages.iter().enumerate().take(grid.tab_count()) {
        let rect = grid.tab(n);
        let hovered = hovered == Some(crafting::Hit::Tab(n));
        let disabled = grid.is_disabled(n);
        let look = tab_style.map(|style| {
            if disabled {
                &style.disabled
            } else if open == Some(n) {
                open_look.unwrap_or(&style.selected)
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            }
        });
        if let Some(look) = look {
            ui.slot_look(out, glow, look, rect, s, hovered && open != Some(n));
        }
        if let Some(layers) = gui.group_icons.get(&page.group) {
            let at = [rect[0] + (rect[2] - TAB_ICON * s) / 2.0, rect[1] + (rect[3] - TAB_ICON * s) / 2.0];
            let alpha = if disabled { DISABLED_ICON_ALPHA } else { 1.0 };
            ui.icon(out, layers, at, 2.0 * s, alpha);
        }
    }
    let Some(i) = open else { return };
    let page = &pages[i];
    let visible = page.rows.iter().enumerate().skip(scroll).take(grid.rows());
    for (row, cells) in visible {
        for (col, &index) in cells.iter().enumerate() {
            let Some(recipe) = recipes.get(index) else { continue };
            let rect = grid.cell(row, col);
            let cell = crafting::Hit::Recipe { row, col };
            if taken.contains(&recipe.name) {
                if let Some(style) = red {
                    ui.slot_look(out, glow, &style.normal, rect, s, false);
                }
            } else if let Some(style) = slot_style {
                let (lit, glowing) = cell_look(hovered, cell, chosen == Some(recipe.name.as_str()));
                let look = if lit { &style.hovered } else { &style.normal };
                let glows = glowing && (glow.is_none() || hovered == Some(cell));
                ui.slot_look(out, glow, look, rect, s, glows);
            }
            if let Some(layers) = icons.get(&recipe.name) {
                match count(&recipe.name) {
                    Some(can) => ui.item_in_slot(renderer, out, gui, &recipe.name, layers, rect, s, can, None),
                    None => ui.icon_in_slot(out, layers, rect, s),
                }
            }
        }
    }
}

/// A click's modifier key: Shift or Ctrl, or none. Both, or Alt, make no click at all (the caller decides).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifiers {
    None,
    Shift,
    Ctrl,
}

/// What the window's slots and filters hold, for a click: the main inventory, the trash, the main filters, and the
/// stack size of each item.
pub struct SlotsView<'a> {
    pub main: &'a [Slot],
    pub trash: &'a [Slot],
    pub filters: &'a [(u32, ItemId)],
    pub stack_sizes: &'a HashMap<String, u32>,
    /// The open chest's slots (empty when none is open), and its unit (None when none is open): every move and
    /// transfer of a chest window names the unit.
    pub chest: &'a [Slot],
    pub unit: Option<u64>,
    /// What each of the open machine's joined slots takes (one per slot, see [`Accept`]); None for a chest.
    pub accepts: Option<&'a [Accept]>,
    /// The names of the module items: the only held items a machine's module slot takes.
    pub modules: &'a HashSet<String>,
}

/// What the hand is after a click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandAfter {
    /// The hand stays as it is.
    Same,
    /// The hand empties.
    Empty,
    /// The hand holds `item`, from the slot `stack` names, all or part of it.
    Holds { item: ItemId, stack: HandStack },
}

/// What a click does: the command it sends (None: nothing is sent) and the hand after it.
#[derive(Debug)]
pub struct Click {
    pub send: Option<Command>,
    pub after: HandAfter,
    /// A second command, sent right after `send` (a machine's module swap: the slot's module goes out, then one
    /// comes in).
    pub then: Option<Command>,
}

/// What a click reads: the slot clicked, what it holds and filters to, the hand's item and stack, and how many items
/// the stack's own slot holds.
struct Facts<'a> {
    role: Role,
    slot: u32,
    here: Option<(&'a ItemId, u32)>,
    filter: Option<&'a ItemId>,
    held: Option<&'a ItemId>,
    stack: Option<HandStack>,
    /// Whether the stack is the slot clicked.
    own: bool,
    in_slot: u32,
    sizes: &'a HashMap<String, u32>,
    /// The unit of the open chest, named by every move and transfer (None: no chest is open).
    unit: Option<u64>,
    /// What the clicked slot takes (None for a character's slot or a chest's).
    accept: Option<&'a Accept>,
    /// Whether the hand's stack comes from a product or burnt-result slot of a machine.
    from_product: bool,
    /// The module items (see [`SlotsView::modules`]).
    modules: &'a HashSet<String>,
}

/// The items a slot holding `c` of `item` can take more of, by the item's stack size (0 when it is not known).
fn room(sizes: &HashMap<String, u32>, item: &str, c: u32) -> u32 {
    sizes.get(item).copied().unwrap_or(0).saturating_sub(c)
}

/// Whether the slot's filter names another item than `held`, so that `held` can't go there.
fn blocked(f: &Facts, held: &ItemId) -> bool {
    f.filter.is_some_and(|filter| filter != held)
}

/// The rest of the stack `s` the hand keeps after a move: `left` items of `item`, or nothing.
fn rest(s: HandStack, item: &ItemId, left: u32) -> HandAfter {
    if left == 0 {
        HandAfter::Empty
    } else {
        HandAfter::Holds { item: item.clone(), stack: HandStack { n: left, ..s } }
    }
}

/// The `move` of `n` of the stack `s` into the slot clicked (`n` 0: the whole stack).
fn move_to(s: HandStack, f: &Facts, n: u32) -> Command {
    Command::Move { from: s.role, fi: s.slot, to: f.role, ti: f.slot, n, unit: f.unit }
}

/// A click that sends nothing.
fn only(after: HandAfter) -> Option<Click> {
    Some(Click { send: None, after, then: None })
}

/// A click that sends `command`.
fn sends(command: Command, after: HandAfter) -> Option<Click> {
    Some(Click { send: Some(command), after, then: None })
}

/// Whether the slot clicked refuses the `held` item, as the machine's table has it: a product or burnt result takes
/// nothing, an ingredient or pack takes only what it is for, and a product's stack goes nowhere on a character's slot
/// that holds another item.
fn refused(f: &Facts, held: &ItemId) -> bool {
    let at_machine = match f.accept {
        Some(Accept::Nothing) => true,
        Some(Accept::Only(name)) => name != held.name(),
        // A module slot takes modules and nothing else, filled or empty.
        Some(Accept::Module) => !f.modules.contains(held.name()),
        _ => false,
    };
    at_machine || (f.from_product && f.role != Role::Chest && f.here.is_some_and(|(item, _)| item != held))
}

/// A left click, as the table has it.
fn left(f: &Facts) -> Option<Click> {
    let (Some(s), Some(held)) = (f.stack, f.held) else {
        // An empty hand (or an item the character has none of) takes the whole stack of a filled slot.
        let (item, n) = f.here?;
        return only(HandAfter::Holds { item: item.clone(), stack: HandStack::new(f.role, f.slot, n) });
    };
    if f.own {
        return only(HandAfter::Empty);
    }
    if refused(f, held) {
        return None;
    }
    // A module slot takes one module, whatever the stack size: an empty one gets one, and a full one (of the same
    // item) none.
    if f.accept == Some(&Accept::Module) {
        match f.here {
            None => return sends(move_to(s, f, 1), rest(s, held, s.n.saturating_sub(1))),
            Some((item, _)) if item == held => return None,
            Some(_) if s.n > 1 => {
                // Another module is in the slot: it goes to the character, then one of the hand's comes in (two commands).
                let out = Command::Transfer { from: f.role, fi: f.slot, kind: TransferKind::Stack, unit: f.unit };
                let one = move_to(s, f, 1);
                let after = rest(s, held, s.n - 1);
                return Some(Click { send: Some(out), after, then: Some(one) });
            }
            Some(_) => {}
        }
    }
    let whole = s.n >= f.in_slot;
    match f.here {
        None if blocked(f, held) => None,
        // An empty slot gets the stack; the whole stack goes as 0.
        None => sends(move_to(s, f, if whole { 0 } else { s.n }), HandAfter::Empty),
        // The same item merges as much as fits; what doesn't stays in the hand.
        Some((item, c)) if item == held => {
            let room = room(f.sizes, held.name(), c);
            if blocked(f, held) || room == 0 {
                return None;
            }
            let moved = s.n.min(room);
            sends(move_to(s, f, moved), rest(s, held, s.n - moved))
        }
        // Another item: a whole stack swaps with the slot's, and the hand holds the slot's stack.
        Some((item, c)) if whole => {
            if blocked(f, held) {
                return None;
            }
            let stack = HandStack::new(s.role, s.slot, c);
            sends(move_to(s, f, 0), HandAfter::Holds { item: item.clone(), stack })
        }
        // A part of a stack takes nothing away: the hand takes the slot's stack instead.
        Some((item, c)) => only(HandAfter::Holds { item: item.clone(), stack: HandStack::new(f.role, f.slot, c) }),
    }
}

/// A right click, as the table has it.
fn right(f: &Facts) -> Option<Click> {
    let (Some(s), Some(held)) = (f.stack, f.held) else {
        // An empty hand takes the bigger half of a filled slot (30 gives 15, 7 gives 4). A hand with an item the
        // character has none of does nothing.
        if f.held.is_some() {
            return None;
        }
        let (item, c) = f.here?;
        let n = c.div_ceil(2);
        return only(HandAfter::Holds { item: item.clone(), stack: HandStack::new(f.role, f.slot, n) });
    };
    if f.own {
        return only(rest(s, held, s.n.saturating_sub(1)));
    }
    if refused(f, held) || (f.accept == Some(&Accept::Module) && f.here.is_some()) {
        return None;
    }
    match f.here {
        None if blocked(f, held) => None,
        None => sends(move_to(s, f, 1), rest(s, held, s.n.saturating_sub(1))),
        Some((item, c)) if item == held && !blocked(f, held) && room(f.sizes, held.name(), c) > 0 => {
            sends(move_to(s, f, 1), rest(s, held, s.n.saturating_sub(1)))
        }
        _ => None,
    }
}

/// A middle click, as the table has it: main slots only. A filled slot is filtered to its item, a filtered one is
/// cleared; an empty one without a filter does nothing.
fn middle(f: &Facts) -> Option<Click> {
    if f.role != Role::Main {
        return None;
    }
    let (item, quality) = match (f.filter, f.here) {
        (Some(_), _) => (String::new(), None),
        (None, Some((item, _))) => (item.name().to_string(), item.quality().map(str::to_string)),
        (None, None) => return None,
    };
    sends(Command::InventoryFilter { slot: f.slot, item, quality }, HandAfter::Same)
}

/// A Shift or Ctrl click: the stack goes to the other inventory (`xfer`), and the hand stays. Nothing on an empty slot,
/// on the stack's own slot, or (Ctrl) on the hand's item elsewhere.
fn with_key(button: Button, with: Modifiers, f: &Facts) -> Option<Click> {
    let kind = match (with, button) {
        (Modifiers::Shift, Button::Left) => TransferKind::Stack,
        (Modifiers::Shift, Button::Right) => TransferKind::Half,
        (Modifiers::Ctrl, Button::Left) => TransferKind::All,
        (Modifiers::Ctrl, Button::Right) => TransferKind::AllHalf,
        _ => return None,
    };
    if f.own {
        return None;
    }
    match f.here {
        Some((item, _)) if with == Modifiers::Ctrl && f.held == Some(item) => return None,
        Some(_) => {}
        // Ctrl on an empty slot moves everything (or the smaller halves) to the other side, while a chest is open.
        None if with == Modifiers::Ctrl && f.unit.is_some() => {}
        None => return None,
    }
    sends(Command::Transfer { from: f.role, fi: f.slot, kind, unit: f.unit }, HandAfter::Same)
}

/// How many items the slot `slot` (1-based) of `slots` holds (0 when it is empty or there is no such slot).
fn count_in(slots: &[Slot], slot: u32) -> u32 {
    slot.checked_sub(1).and_then(|i| slots.get(i as usize)).and_then(Option::as_ref).map_or(0, |(_, n)| *n)
}

/// What a click on slot `at` of the window does, with the hand as it is (`Hand::shown_stack` is its stack): the
/// table of the brief, row by row. None: nothing happens (the click is still the window's).
pub fn click(button: Button, with: Modifiers, hand: &Hand, at: (Role, u32), view: &SlotsView) -> Option<Click> {
    let (role, slot) = at;
    let slots = |role: Role| match role {
        Role::Main => view.main,
        Role::Trash => view.trash,
        Role::Chest => view.chest,
        Role::Input
        | Role::VehicleTrash
        | Role::Output
        | Role::Fuel
        | Role::Burnt
        | Role::Modules
        | Role::TurretAmmo
        | Role::CarAmmo
        | Role::Trunk => &[],
    };
    let cell = slots(role).get((slot as usize).checked_sub(1)?)?;
    let stack = hand.shown_stack(view.main);
    let in_slot = stack.map_or(0, |s| count_in(slots(s.role), s.slot));
    let accept_of = |place: Role, n: u32| -> Option<&Accept> {
        if place != Role::Chest {
            return None;
        }
        view.accepts?.get((n as usize).checked_sub(1)?)
    };
    let from_product = stack.is_some_and(|s| accept_of(s.role, s.slot) == Some(&Accept::Nothing));
    let f = Facts {
        accept: accept_of(role, slot),
        modules: view.modules,
        from_product,
        role,
        slot,
        here: cell.as_ref().map(|(item, n)| (item, *n)),
        filter: match role {
            Role::Main => view.filters.iter().find(|(s, _)| *s == slot).map(|(_, item)| item),
            Role::Trash
            | Role::Chest
            | Role::VehicleTrash
            | Role::Input
            | Role::Output
            | Role::Fuel
            | Role::Burnt
            | Role::Modules
            | Role::TurretAmmo
            | Role::CarAmmo
            | Role::Trunk => None,
        },
        held: hand.item.as_ref(),
        stack,
        own: stack.is_some_and(|s| s.role == role && s.slot == slot),
        in_slot,
        sizes: view.stack_sizes,
        unit: view.unit,
    };
    match with {
        Modifiers::None => match button {
            Button::Left => left(&f),
            Button::Right => right(&f),
            Button::Middle => middle(&f),
            Button::Other => None,
        },
        key => with_key(button, key, &f),
    }
}

/// Which parts a click's command takes: (the character's slots, the open chest's). A move from or to the chest takes
/// both, and a chest window's transfer names its chest, so it takes both too. Other commands take the character's.
pub fn touches(command: &Command) -> (bool, bool) {
    match command {
        Command::Move { from, to, .. } => {
            (*from != Role::Chest || *to != Role::Chest, *from == Role::Chest || *to == Role::Chest)
        }
        Command::Transfer { unit, .. } => (true, unit.is_some()),
        _ => (true, false),
    }
}

/// Whether a click's wait needs the chest's list to change, as well as the slots: a transfer or a move with the chest
/// does, except a put from the character into a machine, which waits for the slots only (what was put may be used up
/// before the next `gui`). A module swap (`wanting`) waits for the list too, to show the item it puts in.
pub fn waits_on_chest(judged: &Command, machine: bool, wanting: bool) -> bool {
    let (_, with_chest) = touches(judged);
    // A put is a move into the machine from the character's side (not from the machine's own list).
    let put = machine && matches!(judged, Command::Move { from, to: Role::Chest, .. } if *from != Role::Chest);
    with_chest && (!put || wanting)
}

/// The chest slot (1-based) a move names, when it is one from or to the chest: only its change answers the move's wait.
/// None for other commands (a transfer may change any slot).
pub fn chest_slot_of(command: &Command) -> Option<u32> {
    match command {
        Command::Move { from: Role::Chest, fi, .. } => Some(*fi),
        Command::Move { to: Role::Chest, ti, .. } => Some(*ti),
        _ => None,
    }
}

/// Makes the hand what a click left it.
pub fn apply(hand: &mut Hand, after: &HandAfter) {
    match after {
        HandAfter::Same => {}
        HandAfter::Empty => hand.clear(),
        HandAfter::Holds { item, stack } => hand.hold(item.clone(), *stack),
    }
}

/// The log line of a window click that does something: its slot, its button and modifier, and what it sent and what
/// the hand is after it.
pub fn click_line(at: (Role, u32), button: Button, with: Modifiers, click: &Click) -> String {
    let (role, slot) = at;
    let key = match with {
        Modifiers::None => "",
        Modifiers::Shift => "shift ",
        Modifiers::Ctrl => "ctrl ",
    };
    let button = match button {
        Button::Left => "left",
        Button::Right => "right",
        Button::Middle => "middle",
        Button::Other => "other",
    };
    let sent = match &click.send {
        None => "nothing sent",
        Some(Command::Move { .. }) => "move sent",
        Some(Command::Transfer { .. }) => "transfer sent",
        Some(Command::InventoryFilter { .. }) => "filter sent",
        Some(_) => "command sent",
    };
    let hand = match &click.after {
        HandAfter::Same => "hand unchanged".to_string(),
        HandAfter::Empty => "hand empty".to_string(),
        HandAfter::Holds { item, stack } => format!("hand: {item} ({} of it)", stack.n),
    };
    format!("inventory: {key}{button} on {} {slot}, {sent}, {hand}", role.name())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_chosen_cell_is_lit_and_glows_only_while_no_other_cell_is_hovered() {
        let cell = crafting::Hit::Recipe { row: 1, col: 2 };
        let other = Some(crafting::Hit::Recipe { row: 0, col: 0 });
        assert_eq!(cell_look(None, cell, false), (false, false), "an ordinary cell");
        assert_eq!(cell_look(Some(cell), cell, false), (true, true), "a hovered cell");
        assert_eq!(cell_look(None, cell, true), (true, true), "the chosen cell, nothing hovered");
        assert_eq!(cell_look(other, cell, true), (true, false), "the chosen cell, another cell hovered");
        assert_eq!(cell_look(other, cell, false), (false, false), "another cell hovered is not lit");
        let tab = Some(crafting::Hit::Tab(2));
        assert_eq!(cell_look(tab, cell, true), (true, false), "the chosen cell, a tab hovered");
    }

    use unleashed_protocol::ItemId;

    use super::*;

    fn near(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn the_character_and_crafting_panels_make_884_wide_and_with_trash_1320_both_centred_above_the_bar() {
        // The character alone: 80 slots, 8 rows, no trash: 884 x 548 with the crafting panel last, the bar 96 high.
        let one = Layout::new((1856, 1016), 1.0, 80, 0, 96.0, 1);
        assert_eq!(one.window(), [486.0, 186.0, 884.0, 548.0]);
        assert_eq!(one.panel(0), [498.0, 226.0, 424.0, 496.0]);
        assert_eq!(one.crafting(), [934.0, 226.0, 424.0, 496.0], "the crafting panel, the last");
        assert_eq!(one.panels(), 2);
        // With the trash slots as well: 1320 wide, centred, the trash in the middle.
        let two = Layout::new((1856, 1016), 1.0, 80, 20, 96.0, 1);
        assert_eq!(two.window(), [268.0, 186.0, 1320.0, 548.0]);
        assert_eq!(two.panel(1), [268.0 + 448.0, 226.0, 424.0, 496.0]);
        assert_eq!(
            two.crafting(),
            [1152.0, 226.0, 424.0, 496.0],
            "the third panel: 884 pixels in from the window's left"
        );
        assert_eq!(two.panels(), 3);
    }

    #[test]
    fn the_crafting_panel_gets_a_row_of_tabs_per_six_groups_and_the_panels_grow_with_them() {
        // Up to six tabs: the same height. Seven: a second tab row, so every panel is 72 higher.
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 0, 96.0, 6).window()[3], 548.0);
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 0, 96.0, 7).window()[3], 620.0);
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 0, 96.0, 7).panel(0)[3], 568.0);
        // Nothing yet (before the first list): the first tab row's height.
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 0, 96.0, 0).window()[3], 548.0);
    }

    #[test]
    fn the_crafting_title_and_close_button_are_on_the_crafting_panel() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0, 1);
        assert_eq!(l.crafting_title(), [1152.0, 186.0 + 20.0]);
        assert_eq!(
            l.close()[0] + l.close()[2],
            l.crafting()[0] + l.crafting()[2],
            "the close button on its right edge"
        );
    }

    #[test]
    fn slots_are_ten_to_a_row_from_each_panel_s_corner() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0, 1);
        assert!(near(l.slot(Role::Main, 1), [292.0, 271.0, 40.0, 40.0]), "the first main slot");
        assert!(near(l.slot(Role::Main, 11), [292.0, 311.0, 40.0, 40.0]), "the first of the second row");
        assert!(near(l.slot(Role::Trash, 1), [268.0 + 448.0 + 12.0, 186.0 + 40.0 + 365.0, 40.0, 40.0]));
    }

    #[test]
    fn a_tall_inventory_makes_both_panels_taller_by_a_row_each_beyond_the_room() {
        // 120 main slots are 12 rows: one row more than fits; the window grows by 40.
        assert_eq!(Layout::new((1856, 1016), 1.0, 120, 0, 96.0, 1).window()[3], 588.0);
        // Trash of 40 is 4 rows: one more than the 3 that fit, so the window grows too.
        assert_eq!(Layout::new((1856, 1016), 1.0, 80, 40, 96.0, 1).window()[3], 588.0);
        // Within the room: no change.
        assert_eq!(Layout::new((1856, 1016), 1.0, 110, 30, 96.0, 1).window()[3], 548.0);
    }

    #[test]
    fn the_window_shrinks_to_fit_the_width_or_the_space_above_the_bar() {
        // 884 wide in 800: scaled to 800 / 884.
        let narrow = Layout::new((800, 600), 1.0, 80, 0, 96.0, 1);
        assert!((narrow.scale() - 800.0 / 884.0).abs() < 1e-9);
        assert!(narrow.window()[2] <= 800.0 + 1e-9);
        // With trash, 1320 wide: 800 / 1320.
        assert!((Layout::new((800, 600), 1.0, 80, 20, 96.0, 1).scale() - 800.0 / 1320.0).abs() < 1e-9);
        // 548 high in the 504 above a 96 pixel bar in 600: scaled to 504 / 548.
        let short = Layout::new((1856, 600), 1.0, 80, 0, 96.0, 1);
        assert!((short.scale() - 504.0 / 548.0).abs() < 1e-9);
        assert!(short.window()[1] >= 0.0 && short.window()[1] + short.window()[3] <= 504.0 + 1e-9);
        // A smaller scale is kept as it is.
        assert_eq!(Layout::new((1856, 1016), 0.5, 80, 0, 96.0, 1).scale(), 0.5);
    }

    #[test]
    fn the_hit_test_finds_slots_the_close_button_and_the_frame() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0, 2);
        let grid = crafting::Grid::new(l.crafting(), l.scale(), crafting::Shape::full(2), 2, &[10, 10], 0);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let hit = |p: (f64, f64)| l.hit(p, &grid, false);
        assert_eq!(hit(centre(l.slot(Role::Main, 1))), Some(Hit::Slot { role: Role::Main, slot: 1 }));
        assert_eq!(hit(centre(l.slot(Role::Main, 80))), Some(Hit::Slot { role: Role::Main, slot: 80 }));
        assert_eq!(hit(centre(l.slot(Role::Trash, 20))), Some(Hit::Slot { role: Role::Trash, slot: 20 }));
        assert_eq!(hit(centre(l.close())), Some(Hit::Close));
        assert_eq!(hit((l.window()[0] + 2.0, l.window()[1] + 2.0)), Some(Hit::Window), "the frame's corner");
        assert_eq!(hit((10.0, 10.0)), None, "outside the window");
        // The crafting panel's tabs and cells, and the panel's own space between them.
        assert_eq!(hit(centre(grid.tab(1))), Some(Hit::Crafting(crafting::Hit::Tab(1))));
        assert_eq!(hit(centre(grid.cell(0, 0))), Some(Hit::Crafting(crafting::Hit::Recipe { row: 0, col: 0 })));
        assert_eq!(hit(centre(grid.cell(0, 10 - 1))), Some(Hit::Crafting(crafting::Hit::Recipe { row: 0, col: 9 })));
        // A slot number past the inventory's is not a slot.
        let small = Layout::new((1856, 1016), 1.0, 5, 0, 96.0, 1);
        let none = crafting::Grid::new(small.crafting(), small.scale(), crafting::Shape::full(0), 0, &[], 0);
        assert_eq!(
            small.hit(centre(small.slot(Role::Main, 6)), &none, false),
            Some(Hit::Window),
            "the empty place of slot 6"
        );
    }

    #[test]
    fn the_search_button_is_left_of_the_close_button_and_the_field_left_of_that() {
        let l = Layout::new((1856, 1016), 1.0, 80, 20, 96.0, 2);
        let grid = crafting::Grid::new(l.crafting(), l.scale(), crafting::Shape::full(2), 2, &[10, 10], 0);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let (button, field) = (l.search_button(), l.field());
        assert_eq!(l.close()[0] - (button[0] + button[2]), SEARCH_GAP, "8 between the button and the close button");
        assert_eq!(button[0] - (field[0] + field[2]), SEARCH_GAP, "8 between the field and the button");
        assert_eq!((field[2], field[3]), (FIELD_W, FIELD_H), "104 by 24");
        assert_eq!(l.hit(centre(button), &grid, false), Some(Hit::Search));
        assert_eq!(l.hit(centre(field), &grid, false), Some(Hit::Window), "no field while the search is shut");
        assert_eq!(l.hit(centre(field), &grid, true), Some(Hit::Field));
    }

    #[test]
    fn a_slot_shows_what_is_left_once_the_hand_has_its_part() {
        let part = Some(HandStack::new(Role::Main, 3, 7));
        assert_eq!(shown(part, Role::Main, 3, 30), Shown { count: 23, selected: false }, "part held: the rest");
        assert_eq!(shown(part, Role::Main, 4, 30), Shown { count: 30, selected: false }, "another slot");
        assert_eq!(shown(part, Role::Trash, 3, 30), Shown { count: 30, selected: false }, "another inventory");
        let all = Some(HandStack::new(Role::Main, 3, 30));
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
        let main: Vec<Slot> =
            vec![Some((ItemId::normal("iron-plate"), 30)), None, Some((ItemId::normal("iron-plate"), 20))];
        let mut hand = Hand { item: Some(ItemId::normal("iron-plate")), ..Hand::default() };
        assert_eq!(hand_count(&hand, &main), 50, "all the character has");
        hand.stack = Some(HandStack::new(Role::Main, 1, 12));
        assert_eq!(hand_count(&hand, &main), 12, "the stack's count");
        assert_eq!(hand_count(&Hand::default(), &main), 0);
    }

    fn sizes() -> HashMap<String, u32> {
        [("iron-plate".to_string(), 100), ("stone".to_string(), 50)].into_iter().collect()
    }

    fn item(name: &str, n: u32) -> Slot {
        Some((ItemId::normal(name), n))
    }

    /// A hand holding `n` of the main slot `slot`'s `name`, the window's stack.
    fn hand_from(name: &str, slot: u32, n: u32) -> Hand {
        Hand { item: Some(ItemId::normal(name)), stack: Some(HandStack::new(Role::Main, slot, n)), ..Hand::default() }
    }

    /// The click's send as text (the command's Debug) and its hand after, or None for no click.
    fn run(
        button: Button,
        with: Modifiers,
        hand: &Hand,
        at: (Role, u32),
        main: &[Slot],
        trash: &[Slot],
    ) -> Option<(String, HandAfter)> {
        let filters = [(3, ItemId::normal("stone"))];
        let sizes = sizes();
        let view = SlotsView {
            main,
            trash,
            filters: &filters,
            stack_sizes: &sizes,
            chest: &[],
            unit: None,
            accepts: None,
            modules: &HashSet::new(),
        };
        click(button, with, hand, at, &view).map(|c| (c.send.map_or(String::new(), |s| format!("{s:?}")), c.after))
    }

    fn main_click(button: Button, hand: &Hand, slot: u32, main: &[Slot]) -> Option<(String, HandAfter)> {
        run(button, Modifiers::None, hand, (Role::Main, slot), main, &[])
    }

    fn holds(item: &str, slot: u32, n: u32) -> HandAfter {
        HandAfter::Holds { item: ItemId::normal(item), stack: HandStack::new(Role::Main, slot, n) }
    }

    /// A click in a chest window with the chest open as unit 7 and its limit `bar`: the send as text and the hand after.
    fn chest_run(
        button: Button,
        with: Modifiers,
        hand: &Hand,
        at: (Role, u32),
        main: &[Slot],
        chest: &[Slot],
    ) -> Option<(String, HandAfter)> {
        let sizes = sizes();
        let view = SlotsView {
            main,
            trash: &[],
            filters: &[],
            stack_sizes: &sizes,
            chest,
            unit: Some(7),
            accepts: None,
            modules: &HashSet::new(),
        };
        click(button, with, hand, at, &view).map(|c| (c.send.map_or(String::new(), |s| format!("{s:?}")), c.after))
    }

    #[test]
    fn a_chest_window_names_its_unit_in_every_move_and_transfer() {
        let main = [item("iron-plate", 30), None];
        let chest = [item("iron-plate", 50), None];
        let empty = Hand::default();
        // Shift + left on a main slot sends the stack to the chest, as a transfer that names the chest.
        let shift = chest_run(Button::Left, Modifiers::Shift, &empty, (Role::Main, 1), &main, &chest);
        assert_eq!(shift, Some(("Transfer { from: Main, fi: 1, kind: Stack, unit: Some(7) }".into(), HandAfter::Same)));
        // Ctrl + left on an empty chest slot takes everything out of the chest, and a right press the smaller halves.
        let ctrl = chest_run(Button::Left, Modifiers::Ctrl, &empty, (Role::Chest, 2), &main, &chest);
        assert_eq!(ctrl, Some(("Transfer { from: Chest, fi: 2, kind: All, unit: Some(7) }".into(), HandAfter::Same)));
        let ctrl_right = chest_run(Button::Right, Modifiers::Ctrl, &empty, (Role::Main, 2), &main, &chest);
        assert_eq!(
            ctrl_right,
            Some(("Transfer { from: Main, fi: 2, kind: AllHalf, unit: Some(7) }".into(), HandAfter::Same))
        );
        // Without a chest open, Ctrl on an empty slot does nothing, as before.
        assert_eq!(run(Button::Left, Modifiers::Ctrl, &empty, (Role::Main, 2), &main, &[]), None);
    }

    #[test]
    fn a_chest_stack_goes_home_to_an_empty_main_slot_with_its_unit() {
        let main = [None, item("iron-plate", 3)];
        let chest = [item("iron-plate", 50), None];
        let hand = Hand {
            item: Some(ItemId::normal("iron-plate")),
            stack: Some(HandStack::new(Role::Chest, 1, 50)),
            ..Hand::default()
        };
        // The whole stack from the chest to the empty main slot 1 is a move of 0; the hand is then empty.
        let (send, after) = chest_run(Button::Left, Modifiers::None, &hand, (Role::Main, 1), &main, &chest).unwrap();
        assert_eq!(send, "Move { from: Chest, fi: 1, to: Main, ti: 1, n: 0, unit: Some(7) }");
        assert_eq!(after, HandAfter::Empty);
        // A part of it (20 of the 50) moves as 20, which is all the hand holds: the hand is then empty.
        let part = Hand { stack: Some(HandStack::new(Role::Chest, 1, 20)), ..hand.clone() };
        let (send, after) = chest_run(Button::Left, Modifiers::None, &part, (Role::Main, 1), &main, &chest).unwrap();
        assert_eq!(send, "Move { from: Chest, fi: 1, to: Main, ti: 1, n: 20, unit: Some(7) }");
        assert_eq!(after, HandAfter::Empty);
    }

    #[test]
    fn over_the_chest_limit_a_click_puts_takes_merges_and_swaps_as_elsewhere() {
        // The limit only stops transfers and machines (the bridge's part): a plain click does all it does elsewhere.
        let main = [item("iron-plate", 30), None];
        let chest = [None, None, item("iron-plate", 9), item("copper-plate", 4)];
        let hand = hand_from("iron-plate", 1, 30);
        let put = chest_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 2), &main, &chest);
        assert_eq!(
            put.map(|(send, _)| send).as_deref(),
            Some("Move { from: Main, fi: 1, to: Chest, ti: 2, n: 0, unit: Some(7) }")
        );
        let merge = chest_run(Button::Right, Modifiers::None, &hand, (Role::Chest, 3), &main, &chest);
        assert_eq!(
            merge.map(|(send, _)| send).as_deref(),
            Some("Move { from: Main, fi: 1, to: Chest, ti: 3, n: 1, unit: Some(7) }")
        );
        let swap = chest_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 4), &main, &chest);
        assert_eq!(
            swap.map(|(send, _)| send).as_deref(),
            Some("Move { from: Main, fi: 1, to: Chest, ti: 4, n: 0, unit: Some(7) }")
        );
        let take = chest_run(Button::Left, Modifiers::None, &Hand::default(), (Role::Chest, 3), &main, &chest);
        assert_eq!(take, Some((String::new(), holds_chest("iron-plate", 3, 9))));
    }

    fn holds_chest(item: &str, slot: u32, n: u32) -> HandAfter {
        HandAfter::Holds { item: ItemId::normal(item), stack: HandStack::new(Role::Chest, slot, n) }
    }

    #[test]
    fn a_chest_stack_swapped_with_a_main_slot_lands_when_both_answers_have_come_in_either_order() {
        use crate::hand::{Answer, Pending, Slots, answered};
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let main_before = [item("iron-plate", 30), None];
        let chest_before = [item("copper-plate", 4), None];
        let main_after = [item("copper-plate", 4), None];
        let chest_after = [item("iron-plate", 30), None];
        let hand = Hand {
            item: Some(ItemId::normal("copper-plate")),
            stack: Some(HandStack::new(Role::Chest, 1, 4)),
            ..Hand::default()
        };
        let sizes = sizes();
        let view = SlotsView {
            main: &main_before,
            trash: &[],
            filters: &[],
            stack_sizes: &sizes,
            chest: &chest_before,
            unit: Some(7),
            accepts: None,
            modules: &HashSet::new(),
        };
        // The click swaps the whole chest stack with main slot 1: the hand is to hold the iron, from the chest's slot 1.
        let click = click(Button::Left, Modifiers::None, &hand, (Role::Main, 1), &view).unwrap();
        let command = click.send.clone().unwrap();
        let mut after = hand.clone();
        apply(&mut after, &click.after);
        assert_eq!(touches(&command), (true, true));
        let at = |ms| t0 + Duration::from_millis(ms);
        let landed = |hand: &Hand| {
            assert_eq!(hand.item.as_ref().map(ItemId::name), Some("iron-plate"));
            assert_eq!(hand.stack.map(|s| (s.role, s.slot, s.n)), Some((Role::Chest, 1, 30)));
        };
        // The slots first, then the chest's list.
        let mut hand_now = hand.clone();
        let mut pending = Some(Pending::new(after.clone(), t0, true, Some(chest_before.to_vec())));
        let slots = |chest| Slots { main: &main_after, trash: &[], chest, machine: false };
        answered(&mut hand_now, &mut pending, &slots(&chest_before), Answer::Slots, at(100));
        assert!(
            pending.is_some() && hand_now.item.as_ref().map(ItemId::name) == Some("copper-plate"),
            "the chest hasn't answered"
        );
        answered(&mut hand_now, &mut pending, &slots(&chest_after), Answer::Chest(&chest_after), at(200));
        assert!(pending.is_none());
        landed(&hand_now);
        // The chest's list first, then the slots.
        let mut hand_now = hand.clone();
        let mut pending = Some(Pending::new(after, t0, true, Some(chest_before.to_vec())));
        answered(&mut hand_now, &mut pending, &slots(&chest_after), Answer::Chest(&chest_after), at(100));
        assert!(
            pending.is_some() && hand_now.item.as_ref().map(ItemId::name) == Some("copper-plate"),
            "the slots haven't answered"
        );
        answered(&mut hand_now, &mut pending, &slots(&chest_after), Answer::Slots, at(200));
        assert!(pending.is_none());
        landed(&hand_now);
    }

    #[test]
    fn a_move_names_its_chest_slot_and_a_transfer_names_none() {
        let moved = |from, to| Command::Move { from, fi: 4, to, ti: 9, n: 0, unit: None };
        assert_eq!(chest_slot_of(&moved(Role::Chest, Role::Main)), Some(4));
        assert_eq!(chest_slot_of(&moved(Role::Main, Role::Chest)), Some(9));
        assert_eq!(chest_slot_of(&moved(Role::Main, Role::Main)), None);
        let transfer = Command::Transfer { from: Role::Chest, fi: 1, kind: TransferKind::All, unit: Some(7) };
        assert_eq!(chest_slot_of(&transfer), None);
    }

    #[test]
    fn a_move_or_transfer_takes_the_character_and_the_chest_when_the_chest_is_in_it() {
        let moved = |from, to| Command::Move { from, fi: 1, to, ti: 2, n: 0, unit: None };
        assert_eq!(touches(&moved(Role::Main, Role::Main)), (true, false));
        assert_eq!(touches(&moved(Role::Chest, Role::Main)), (true, true));
        assert_eq!(touches(&moved(Role::Main, Role::Chest)), (true, true));
        assert_eq!(
            touches(&Command::Transfer { from: Role::Main, fi: 1, kind: TransferKind::All, unit: Some(7) }),
            (true, true)
        );
        assert_eq!(
            touches(&Command::Transfer { from: Role::Main, fi: 1, kind: TransferKind::All, unit: None }),
            (true, false)
        );
    }

    #[test]
    fn left_with_an_empty_hand_takes_a_filled_slot_whole_and_nothing_else() {
        let main = [None, item("iron-plate", 30)];
        let empty = Hand::default();
        assert_eq!(main_click(Button::Left, &empty, 2, &main), Some((String::new(), holds("iron-plate", 2, 30))));
        assert_eq!(main_click(Button::Left, &empty, 1, &main), None, "an empty slot: nothing");
    }

    #[test]
    fn left_puts_a_whole_stack_in_an_empty_slot_as_move_0_and_a_part_with_its_count() {
        let main = [item("iron-plate", 30), None];
        let whole = hand_from("iron-plate", 1, 30);
        let (send, after) = main_click(Button::Left, &whole, 2, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 1, to: Main, ti: 2, n: 0, unit: None }");
        assert_eq!(after, HandAfter::Empty);
        let part = hand_from("iron-plate", 1, 10);
        let (send, after) = main_click(Button::Left, &part, 2, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 1, to: Main, ti: 2, n: 10, unit: None }");
        assert_eq!(after, HandAfter::Empty);
    }

    #[test]
    fn left_on_the_stack_s_own_slot_puts_all_back_and_sends_nothing() {
        let main = [item("iron-plate", 30)];
        assert_eq!(
            main_click(Button::Left, &hand_from("iron-plate", 1, 12), 1, &main),
            Some((String::new(), HandAfter::Empty))
        );
    }

    #[test]
    fn left_on_the_same_item_merges_what_fits_and_keeps_the_rest() {
        let main = [item("iron-plate", 60), item("iron-plate", 70)];
        // Room 30 in slot 2: 30 go, 30 stay in the hand from slot 1.
        let (send, after) = main_click(Button::Left, &hand_from("iron-plate", 1, 60), 2, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 1, to: Main, ti: 2, n: 30, unit: None }");
        assert_eq!(after, holds("iron-plate", 1, 30));
        // No room: nothing at all.
        let full = [item("iron-plate", 60), item("iron-plate", 100)];
        assert_eq!(main_click(Button::Left, &hand_from("iron-plate", 1, 60), 2, &full), None);
    }

    #[test]
    fn left_with_a_whole_stack_swaps_and_holds_the_slot_s_stack_from_the_old_place() {
        let main = [item("stone", 20), item("iron-plate", 40)];
        let (send, after) = main_click(Button::Left, &hand_from("stone", 1, 20), 2, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 1, to: Main, ti: 2, n: 0, unit: None }");
        assert_eq!(after, holds("iron-plate", 1, 40), "the slot's stack, all of it, at the stack's old place");
    }

    #[test]
    fn left_with_a_part_of_a_stack_sends_nothing_and_takes_the_slot_s_stack() {
        let main = [item("stone", 20), item("iron-plate", 40)];
        assert_eq!(
            main_click(Button::Left, &hand_from("stone", 1, 5), 2, &main),
            Some((String::new(), holds("iron-plate", 2, 40)))
        );
    }

    #[test]
    fn right_takes_the_bigger_half_of_a_filled_slot_only_with_an_empty_hand() {
        let main = [item("stone", 7), item("iron-plate", 30)];
        let empty = Hand::default();
        assert_eq!(
            main_click(Button::Right, &empty, 1, &main),
            Some((String::new(), holds("stone", 1, 4))),
            "7 gives 4"
        );
        assert_eq!(
            main_click(Button::Right, &empty, 2, &main),
            Some((String::new(), holds("iron-plate", 2, 15))),
            "30 gives 15"
        );
        // With an item the character has none of in the hand, a right click does nothing.
        let ghost = Hand { item: Some(ItemId::normal("copper-plate")), ..Hand::default() };
        assert_eq!(main_click(Button::Right, &ghost, 2, &main), None);
    }

    #[test]
    fn right_puts_one_into_an_empty_slot_or_a_room_for_the_same_item() {
        let main = [item("iron-plate", 30), None];
        let (send, after) = main_click(Button::Right, &hand_from("iron-plate", 1, 3), 2, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 1, to: Main, ti: 2, n: 1, unit: None }");
        assert_eq!(after, holds("iron-plate", 1, 2));
        let stone = [item("stone", 50), item("stone", 50)];
        assert_eq!(main_click(Button::Right, &hand_from("stone", 1, 1), 2, &stone), None, "no room (50 is the stack)");
        let room = [item("stone", 50), item("stone", 49)];
        assert!(main_click(Button::Right, &hand_from("stone", 1, 1), 2, &room).is_some(), "one more fits");
    }

    #[test]
    fn right_on_the_own_slot_puts_one_back_and_empties_at_zero() {
        let main = [item("iron-plate", 30)];
        assert_eq!(
            main_click(Button::Right, &hand_from("iron-plate", 1, 2), 1, &main),
            Some((String::new(), holds("iron-plate", 1, 1)))
        );
        assert_eq!(
            main_click(Button::Right, &hand_from("iron-plate", 1, 1), 1, &main),
            Some((String::new(), HandAfter::Empty))
        );
    }

    #[test]
    fn right_on_another_item_does_nothing() {
        let main = [item("stone", 7), item("iron-plate", 30)];
        assert_eq!(main_click(Button::Right, &hand_from("iron-plate", 2, 30), 1, &main), None);
    }

    #[test]
    fn middle_filters_a_filled_slot_to_its_item_and_clears_a_filter_on_any_slot() {
        let main = [item("stone", 7), None, None];
        // Slot 1 is filled and unfiltered: its item. Slot 3 has a filter (stone) and is empty: cleared.
        assert_eq!(
            main_click(Button::Middle, &hand_from("iron-plate", 2, 5), 1, &main),
            Some(("InventoryFilter { slot: 1, item: \"stone\", quality: None }".into(), HandAfter::Same)),
            "the slot's item, not the hand's"
        );
        assert_eq!(main_click(Button::Middle, &Hand::default(), 2, &main), None, "an empty slot: nothing");
        assert_eq!(
            main_click(Button::Middle, &Hand::default(), 3, &main),
            Some(("InventoryFilter { slot: 3, item: \"\", quality: None }".into(), HandAfter::Same))
        );
        let trash = [item("stone", 3)];
        assert_eq!(run(Button::Middle, Modifiers::None, &Hand::default(), (Role::Trash, 1), &[], &trash), None);
    }

    #[test]
    fn shift_and_ctrl_send_the_transfer_and_leave_the_hand_alone() {
        let main = [item("stone", 7), item("iron-plate", 30), None];
        let empty = Hand::default();
        let at = |button, with, slot| run(button, with, &empty, (Role::Main, slot), &main, &[]);
        assert_eq!(
            at(Button::Left, Modifiers::Shift, 1),
            Some(("Transfer { from: Main, fi: 1, kind: Stack, unit: None }".into(), HandAfter::Same))
        );
        assert_eq!(
            at(Button::Right, Modifiers::Shift, 1),
            Some(("Transfer { from: Main, fi: 1, kind: Half, unit: None }".into(), HandAfter::Same))
        );
        assert_eq!(
            at(Button::Left, Modifiers::Ctrl, 1),
            Some(("Transfer { from: Main, fi: 1, kind: All, unit: None }".into(), HandAfter::Same))
        );
        assert_eq!(
            at(Button::Right, Modifiers::Ctrl, 1),
            Some(("Transfer { from: Main, fi: 1, kind: AllHalf, unit: None }".into(), HandAfter::Same))
        );
        assert_eq!(at(Button::Left, Modifiers::Shift, 3), None, "an empty slot: nothing");
        assert_eq!(at(Button::Middle, Modifiers::Shift, 1), None, "middle with Shift: nothing");
    }

    #[test]
    fn shift_on_the_stack_s_own_slot_and_ctrl_on_the_hand_s_item_elsewhere_do_nothing() {
        let main = [item("iron-plate", 30), item("iron-plate", 9)];
        let hand = hand_from("iron-plate", 1, 30);
        assert_eq!(run(Button::Left, Modifiers::Shift, &hand, (Role::Main, 1), &main, &[]), None, "its own slot");
        assert_eq!(run(Button::Left, Modifiers::Ctrl, &hand, (Role::Main, 2), &main, &[]), None, "the item elsewhere");
        assert!(
            run(Button::Left, Modifiers::Shift, &hand, (Role::Main, 2), &main, &[]).is_some(),
            "Shift does send it"
        );
    }

    #[test]
    fn a_stack_goes_nowhere_on_a_slot_filtered_to_another_item() {
        // Slot 3 is filtered to stone: iron can't go there, and neither can a part of a stack; a whole swap can't.
        let main = [item("iron-plate", 30), None, item("stone", 4)];
        let hand = hand_from("iron-plate", 1, 30);
        assert_eq!(main_click(Button::Left, &hand, 3, &main), None);
        assert_eq!(main_click(Button::Right, &hand, 3, &main), None);
        let stone = [item("stone", 40), None, item("stone", 4)];
        assert_eq!(
            main_click(Button::Left, &hand_from("stone", 1, 40), 3, &stone).map(|c| c.1),
            Some(HandAfter::Empty),
            "stone may go"
        );
    }

    #[test]
    fn an_item_the_character_has_none_of_is_taken_only_by_a_left_click_on_a_filled_slot() {
        let main = [item("stone", 7), None];
        let ghost = Hand { item: Some(ItemId::normal("copper-plate")), ..Hand::default() };
        assert_eq!(main_click(Button::Left, &ghost, 1, &main), Some((String::new(), holds("stone", 1, 7))));
        assert_eq!(main_click(Button::Left, &ghost, 2, &main), None, "an empty slot: nothing");
        assert_eq!(
            main_click(Button::Middle, &ghost, 1, &main),
            Some(("InventoryFilter { slot: 1, item: \"stone\", quality: None }".into(), HandAfter::Same))
        );
    }

    #[test]
    fn a_trash_slot_takes_a_stack_as_a_main_slot_does_but_is_never_filtered() {
        let main = [item("iron-plate", 30)];
        let trash = [None, item("stone", 9)];
        let hand = hand_from("iron-plate", 1, 30);
        assert_eq!(
            run(Button::Left, Modifiers::None, &hand, (Role::Trash, 1), &main, &trash),
            Some(("Move { from: Main, fi: 1, to: Trash, ti: 1, n: 0, unit: None }".into(), HandAfter::Empty))
        );
        assert_eq!(run(Button::Middle, Modifiers::None, &hand, (Role::Trash, 1), &main, &trash), None);
    }

    #[test]
    fn apply_makes_the_hand_what_the_click_left_it() {
        let mut hand = Hand { item: Some(ItemId::normal("stone")), from_slot: Some(2), ..Hand::default() };
        apply(&mut hand, &holds("iron-plate", 4, 12));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("iron-plate"));
        assert_eq!(hand.from_slot, None);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 4, 12)));
        apply(&mut hand, &HandAfter::Empty);
        assert_eq!(hand, Hand::default());
        apply(&mut hand, &HandAfter::Same);
        assert_eq!(hand, Hand::default());
    }

    #[test]
    fn the_log_line_names_the_slot_the_button_and_what_followed() {
        let click = Click { send: None, after: holds("iron-plate", 2, 30), then: None };
        assert_eq!(
            click_line((Role::Main, 2), Button::Left, Modifiers::None, &click),
            "inventory: left on main 2, nothing sent, hand: iron-plate (30 of it)"
        );
        let shift = Click { send: None, after: HandAfter::Same, then: None };
        assert_eq!(
            click_line((Role::Trash, 1), Button::Left, Modifiers::Shift, &shift),
            "inventory: shift left on trash 1, nothing sent, hand unchanged"
        );
    }

    /// The module items the tests' machines take.
    fn module_names() -> HashSet<String> {
        ["speed-module", "productivity-module"].into_iter().map(String::from).collect()
    }

    /// A click on a machine's joined slot `at` (a `Chest` place), with the machine's `accepts` and its list.
    fn machine_run(
        button: Button,
        with: Modifiers,
        hand: &Hand,
        at: (Role, u32),
        main: &[Slot],
        chest: &[Slot],
        accepts: &[Accept],
    ) -> Option<Click> {
        let sizes = sizes();
        let view = SlotsView {
            main,
            trash: &[],
            filters: &[],
            stack_sizes: &sizes,
            chest,
            unit: Some(7),
            accepts: Some(accepts),
            modules: &module_names(),
        };
        click(button, with, hand, at, &view)
    }

    /// A hand holding `n` of `name` from machine place `slot` of the chest role.
    fn hand_from_machine(name: &str, slot: u32, n: u32) -> Hand {
        Hand { item: Some(ItemId::normal(name)), stack: Some(HandStack::new(Role::Chest, slot, n)), ..Hand::default() }
    }

    #[test]
    fn a_machine_takes_a_put_only_where_its_table_lets_it() {
        let main = [item("iron-plate", 30), item("gear", 5)];
        let chest = [None, item("iron-gear-wheel", 4), None];
        let accepts = [Accept::Only("iron-plate".into()), Accept::Nothing, Accept::Module];
        let empty = Hand::default();
        let plate = Hand {
            item: Some(ItemId::normal("iron-plate")),
            stack: Some(HandStack::new(Role::Main, 1, 30)),
            ..Hand::default()
        };
        // An ingredient takes its item: a whole stack from the character goes in as a move to the chest.
        let c = machine_run(Button::Left, Modifiers::None, &plate, (Role::Chest, 1), &main, &chest, &accepts).unwrap();
        assert_eq!(
            c.send,
            Some(Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 1, n: 0, unit: Some(7) })
        );
        // A product takes nothing: no click on an output slot with a stack in the hand.
        let gears = Hand {
            item: Some(ItemId::normal("gear")),
            stack: Some(HandStack::new(Role::Main, 2, 5)),
            ..Hand::default()
        };
        assert!(
            machine_run(Button::Left, Modifiers::None, &gears, (Role::Chest, 2), &main, &chest, &accepts).is_none()
        );
        // Another item is refused by an ingredient slot, and nothing is sent for it.
        let gears_in = machine_run(Button::Left, Modifiers::None, &gears, (Role::Chest, 1), &main, &chest, &accepts);
        assert!(gears_in.is_none(), "an ingredient takes its own item only");
        // An empty hand takes a product as usual.
        let taken =
            machine_run(Button::Left, Modifiers::None, &empty, (Role::Chest, 2), &main, &chest, &accepts).unwrap();
        assert_eq!(taken.after, holds_chest("iron-gear-wheel", 2, 4));
        assert_eq!(taken.send, None);
    }

    #[test]
    fn a_put_into_a_machine_waits_for_the_slots_only_unless_a_swap_wants_its_item() {
        let put = Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 2, n: 0, unit: Some(7) };
        assert!(!waits_on_chest(&put, true, false), "a put into a machine waits for the slots only");
        assert!(waits_on_chest(&put, false, false), "a put into a chest waits for its list too");
        assert!(waits_on_chest(&put, true, true), "a swap's put waits for the item in the list");
        let take = Command::Move { from: Role::Chest, fi: 2, to: Role::Main, ti: 1, n: 0, unit: Some(7) };
        assert!(waits_on_chest(&take, true, false), "a take from a machine waits for its list");
    }

    #[test]
    fn a_module_slot_takes_only_modules_filled_or_empty() {
        let main = [item("iron-plate", 5), None];
        let chest = [None, item("speed-module", 1)];
        let accepts = [Accept::Module, Accept::Module];
        let plate = Hand {
            item: Some(ItemId::normal("iron-plate")),
            stack: Some(HandStack::new(Role::Main, 1, 5)),
            ..Hand::default()
        };
        for button in [Button::Left, Button::Right] {
            assert!(machine_run(button, Modifiers::None, &plate, (Role::Chest, 1), &main, &chest, &accepts).is_none());
            assert!(machine_run(button, Modifiers::None, &plate, (Role::Chest, 2), &main, &chest, &accepts).is_none());
        }
        // A module of the set goes in as before.
        let module = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 1)),
            ..Hand::default()
        };
        assert!(
            machine_run(
                Button::Left,
                Modifiers::None,
                &module,
                (Role::Chest, 1),
                &[item("speed-module", 1)],
                &[None],
                &accepts
            )
            .is_some()
        );
    }

    #[test]
    fn a_module_moved_from_one_machine_slot_to_another_waits_for_the_machine_list() {
        let chest = [item("speed-module", 1), item("productivity-module", 1)];
        let accepts = [Accept::Module, Accept::Module];
        let held = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Chest, 1, 1)),
            ..Hand::default()
        };
        let click = machine_run(Button::Left, Modifiers::None, &held, (Role::Chest, 2), &[None], &chest, &accepts)
            .expect("a module goes over the other one");
        assert_eq!(
            click.send,
            Some(Command::Move { from: Role::Chest, fi: 1, to: Role::Chest, ti: 2, n: 0, unit: Some(7) })
        );
        assert!(waits_on_chest(click.send.as_ref().unwrap(), true, false), "it waits for the machine's list");
    }

    #[test]
    fn one_ore_goes_into_a_furnace_that_takes_it_at_once() {
        let main = [item("iron-ore", 50), None];
        let ore = Hand {
            item: Some(ItemId::normal("iron-ore")),
            stack: Some(HandStack::new(Role::Main, 1, 50)),
            ..Hand::default()
        };
        let chest = [None];
        let click = machine_run(Button::Left, Modifiers::None, &ore, (Role::Chest, 1), &main, &chest, &[Accept::Any])
            .expect("the furnace takes the ore");
        assert_eq!(
            click.send,
            Some(Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 1, n: 0, unit: Some(7) })
        );
        assert!(!waits_on_chest(click.send.as_ref().unwrap(), true, false), "it waits for the slots only");
    }

    #[test]
    fn a_module_goes_one_at_a_time_into_an_empty_slot_and_never_onto_a_full_one() {
        let main = [item("speed-module", 3), None];
        let chest = [None, item("productivity-module", 1)];
        let accepts = [Accept::Module, Accept::Module];
        let hand = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 3)),
            ..Hand::default()
        };
        let empty =
            machine_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 1), &main, &chest, &accepts).unwrap();
        assert_eq!(
            empty.send,
            Some(Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 1, n: 1, unit: Some(7) })
        );
        assert_eq!(empty.then, None, "one module, one command");
        let full_same = [item("speed-module", 1), None];
        let refused = machine_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 1), &main, &full_same, &accepts);
        assert!(refused.is_none(), "a full module slot of the same item takes no more");
    }

    #[test]
    fn a_module_on_another_module_is_two_commands_and_a_single_one_is_a_swap() {
        let main = [item("speed-module", 3), None];
        let chest = [item("productivity-module", 1), None];
        let accepts = [Accept::Module, Accept::Module];
        let hand = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 3)),
            ..Hand::default()
        };
        let swap =
            machine_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 1), &main, &chest, &accepts).unwrap();
        assert_eq!(
            swap.send,
            Some(Command::Transfer { from: Role::Chest, fi: 1, kind: TransferKind::Stack, unit: Some(7) }),
            "the module in the slot goes to the character first"
        );
        assert_eq!(
            swap.then,
            Some(Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 1, n: 1, unit: Some(7) }),
            "then one of the hand's"
        );
        assert_eq!(
            swap.after,
            HandAfter::Holds { item: ItemId::normal("speed-module"), stack: HandStack::new(Role::Main, 1, 2) }
        );
        // A single module in the hand over another one: the slot's module goes out, and the hand's comes in whole.
        let single = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 1)),
            ..Hand::default()
        };
        let whole = [item("speed-module", 1), None];
        let one =
            machine_run(Button::Left, Modifiers::None, &single, (Role::Chest, 1), &whole, &chest, &accepts).unwrap();
        assert_eq!(one.then, None, "one command for a single module");
        assert_eq!(
            one.send,
            Some(Command::Move { from: Role::Main, fi: 1, to: Role::Chest, ti: 1, n: 0, unit: Some(7) })
        );
        // A right click on a module slot that holds one does nothing.
        assert!(
            machine_run(Button::Right, Modifiers::None, &hand, (Role::Chest, 1), &main, &chest, &accepts).is_none()
        );
    }

    #[test]
    fn a_click_on_the_machine_stack_s_own_slot_empties_the_hand() {
        // A stack from a machine's slot is the window's own on that slot: a click there puts it down.
        let chest = [item("iron-plate", 10)];
        let accepts = [Accept::Any];
        let hand = hand_from_machine("iron-plate", 1, 10);
        let own = machine_run(Button::Left, Modifiers::None, &hand, (Role::Chest, 1), &[], &chest, &accepts).unwrap();
        assert_eq!(own.after, HandAfter::Empty);
        assert_eq!(own.send, None);
    }

    #[test]
    fn a_stack_of_another_quality_is_exchanged_and_never_merged() {
        let normal = ItemId::normal("iron-plate");
        let uncommon = ItemId::new("iron-plate", "uncommon");
        let main = [Some((normal, 20)), Some((uncommon.clone(), 20))];
        let hand = Hand { item: Some(uncommon), stack: Some(HandStack::new(Role::Main, 2, 20)), ..Hand::default() };
        let (send, after) = main_click(Button::Left, &hand, 1, &main).unwrap();
        assert_eq!(send, "Move { from: Main, fi: 2, to: Main, ti: 1, n: 0, unit: None }");
        assert_eq!(
            after,
            HandAfter::Holds { item: ItemId::normal("iron-plate"), stack: HandStack::new(Role::Main, 2, 20) }
        );
    }
}
