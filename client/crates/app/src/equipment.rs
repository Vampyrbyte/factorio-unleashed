//! The vehicle's equipment window: the vehicle's grid of equipment (a car's, a tank's, a spidertron's) beside the
//! character's main inventory, as the game shows it. It replaces the vehicle's own window while it is open (see
//! `main.rs`). The layout, the hit test, where a piece goes, the info lines and the clicks are pure; the drawing goes
//! through `ui` with the interface's styles, as `chest.rs` draws.

use std::collections::HashMap;

use unleashed_assets::Words;
use unleashed_assets::graphics::Layer;
use unleashed_assets::gui::{EquipmentLook, EquipmentStyle, GuiDb, Look};
use unleashed_protocol::{Amount, Equipped, Grid, ItemId, Role};
use unleashed_render::{Renderer, UiQuad};

use crate::chest;
use crate::hand::{Hand, Slot};
use crate::inventory::{self, Modifiers, SlotDraw, TITLE_COLOUR, inside, shown};
use crate::quickbar::Button;
use crate::ui::{Ui, WHITE};

// The right panel's measures at interface scale 1 (px), as the game has them.

/// The grid's top, from the right panel's top, and a cell's size.
pub const GRID_TOP: f64 = 64.0;
pub const CELL: f64 = 40.0;
/// The left edge of the right panel's content.
const LEFT: f64 = 12.0;
/// The "Equipment grid" label's middle, and the logistics checkbox's.
const HEAD_MIDDLE: f64 = 18.0;
const CHECK_MIDDLE: f64 = 46.0;
/// A checkbox's box (14 square, its text from x 34), and the height of a word's row.
const BOX: f64 = 14.0;
const TEXT_X: f64 = 34.0;
const CHECK_W: f64 = 22.0;
const WORD_H: f64 = 20.0;
/// An info line's height, the first line's middle below the grid, and the value's space after a label.
const LINE: f64 = 20.0;
const LINE_MIDDLE: f64 = 18.0;
const VALUE_GAP: f64 = 8.0;
/// The panel's least width, and what it adds to the grid's width.
const MIN_PANEL: f64 = 240.0;
const PANEL_PAD: f64 = 24.0;
/// The space under the grid before the info lines.
const GRID_GAP: f64 = 8.0;

/// The panel's width for a grid `w` cells wide: the grid's width, at least 240, and 24 more.
pub fn panel_width(w: u32) -> f64 {
    (f64::from(w) * CELL).max(MIN_PANEL) + PANEL_PAD
}

/// The bottom of the right panel's content for a grid `h` cells high and `lines` info lines.
pub fn content_bottom(h: u32, lines: usize) -> f64 {
    GRID_TOP + CELL * f64::from(h) + GRID_GAP + LINE * lines as f64
}

/// What the mouse is over in the equipment window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The close button.
    Close,
    /// The logistics checkbox or its text.
    Logistics,
    /// A grid cell, by its column and row (from the top left).
    Cell(u32, u32),
    /// A character's main inventory slot (1-based).
    Slot(u32),
    /// The frame or a panel.
    Window,
}

/// The equipment window's geometry at one window size: the chest layout with the grid's right panel, and the places
/// the hit test needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub layout: chest::Layout,
    pub w: u32,
    pub h: u32,
    /// The character's main slots (the hit test needs how many there are).
    pub character: u32,
    /// Whether the checkbox is shown (the grid has its logistics switch), and the state it shows.
    pub logistics: Option<bool>,
    /// The checkbox's text width, in interface pixels at scale 1 (measured by `Widths`).
    pub logistics_w: f64,
}

impl Geometry {
    /// The window for a grid of `grid` (its size and switch) with `lines` info lines and `character` main slots, in a
    /// window of `window` pixels at scale `scale`, above a bar `bar_height` high.
    pub fn new(
        window: (u32, u32),
        scale: f64,
        character: u32,
        bar_height: f64,
        grid: &Grid,
        lines: usize,
        logistics_w: f64,
    ) -> Self {
        let below = content_bottom(grid.h, lines);
        let layout = chest::Layout::equipment(window, scale, character, below, panel_width(grid.w), bar_height);
        Self { layout, w: grid.w, h: grid.h, character, logistics: grid.logistics, logistics_w }
    }

    /// The rectangle of cell (`i`, `j`) in window pixels.
    pub fn cell(&self, i: u32, j: u32) -> [f64; 4] {
        self.layout.right_at(LEFT + CELL * f64::from(i), GRID_TOP + CELL * f64::from(j), CELL, CELL)
    }

    /// The rectangle of the character's main slot `slot` (1-based) in window pixels, None when there is no such slot.
    pub fn slot(&self, slot: u32) -> Option<[f64; 4]> {
        (1..=self.character).contains(&slot).then(|| self.layout.slot(Role::Main, slot))
    }

    /// The logistics checkbox's rectangle (its box and its text) in window pixels.
    pub fn logistics_rect(&self) -> [f64; 4] {
        self.layout.right_at(LEFT, CHECK_MIDDLE - WORD_H / 2.0, CHECK_W + self.logistics_w, WORD_H)
    }

    /// The point in cells from the grid's top left (x, then y), a cell being 1 across. Fractions are inside a cell.
    pub fn cells_under(&self, point: (f64, f64)) -> (f64, f64) {
        let [gx, gy, _, _] = self.layout.right_at(LEFT, GRID_TOP, 0.0, 0.0);
        let px = CELL * self.layout.scale();
        ((point.0 - gx) / px, (point.1 - gy) / px)
    }

    /// What the point is over: the close button, the checkbox, a grid cell, a main slot, else the frame.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        if !inside(self.layout.window(), point) {
            return None;
        }
        if inside(self.layout.close(), point) {
            return Some(Hit::Close);
        }
        if self.logistics.is_some() && inside(self.logistics_rect(), point) {
            return Some(Hit::Logistics);
        }
        let (cx, cy) = self.cells_under(point);
        if cx >= 0.0 && cy >= 0.0 && cx < f64::from(self.w) && cy < f64::from(self.h) {
            return Some(Hit::Cell(cx as u32, cy as u32));
        }
        if let Some(slot) = (1..=self.character).find(|slot| inside(self.layout.slot(Role::Main, *slot), point)) {
            return Some(Hit::Slot(slot));
        }
        Some(Hit::Window)
    }
}

/// The text widths the window's words need, in interface pixels at scale 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widths {
    pub logistics: f64,
}

impl Widths {
    /// Measures the logistics switch's words in the checkbox's font.
    pub fn measure(ui: &mut Ui, gui: &GuiDb, words: &Words) -> Self {
        let font = gui.checkbox.as_ref().and_then(|c| gui.fonts.get(&c.font));
        let text = words.ui("gui", "enable-logistics-while-moving");
        Self { logistics: font.map_or(0.0, |f| f64::from(ui.text_width(f, f.size, text)).ceil()) }
    }
}

/// The piece over cell (`i`, `j`), ghosts left out (they are drawn as nothing and their cells count free).
pub fn piece_at(grid: &Grid, i: u32, j: u32) -> Option<&Equipped> {
    grid.list.iter().find(|p| !p.ghost && covers(p, i, j))
}

/// Whether a piece covers cell (`i`, `j`).
fn covers(p: &Equipped, i: u32, j: u32) -> bool {
    i >= p.x && i < p.x + p.w && j >= p.y && j < p.y + p.h
}

/// Whether the rectangle of cells (`x`, `y`, `w`, `h`) lies in the grid and no piece (ghosts aside) is over any of it.
pub fn free(grid: &Grid, x: u32, y: u32, w: u32, h: u32) -> bool {
    if x + w > grid.w || y + h > grid.h {
        return false;
    }
    (y..y + h).all(|j| (x..x + w).all(|i| piece_at(grid, i, j).is_none()))
}

/// The top left cell a piece `size` (cells wide and high) goes to when the mouse is at `cells` (from the grid's top
/// left, in cells): its middle is under the mouse, rounded down, and kept in the grid. None when it is larger than the
/// grid. A 2 by 2 in a 6 by 8 grid: the mouse at (3.5, 5.5) gives (3, 5), at (5.25, 7.25) gives (4, 6).
pub fn place(cells: (f64, f64), size: (u32, u32), grid: (u32, u32)) -> Option<(u32, u32)> {
    if size.0 > grid.0 || size.1 > grid.1 {
        return None;
    }
    let axis = |c: f64, s: u32, g: u32| {
        let at = (c - f64::from(s) / 2.0 + 0.5).floor();
        at.clamp(0.0, f64::from(g - s)) as u32
    };
    Some((axis(cells.0, size.0, grid.0), axis(cells.1, size.1, grid.1)))
}

/// Whether the point in cells (from the grid's top left) is over the grid itself: 0 up to its width and height.
fn over_grid(grid: &Grid, cells: (f64, f64)) -> bool {
    cells.0 >= 0.0 && cells.1 >= 0.0 && cells.0 < f64::from(grid.w) && cells.1 < f64::from(grid.h)
}

/// The top left cell a drag puts its next piece at: the place under the mouse when the mouse is over the grid, its cells
/// are free and no piece put by this drag (`placed`, as x, y, w, h) covers any of them. None otherwise.
pub fn drag_place(
    grid: &Grid,
    cells: (f64, f64),
    size: (u32, u32),
    placed: &[(u32, u32, u32, u32)],
) -> Option<(u32, u32)> {
    if !over_grid(grid, cells) {
        return None;
    }
    let (x, y) = place(cells, size, (grid.w, grid.h))?;
    let overlaps =
        placed.iter().any(|&(px, py, pw, ph)| x < px + pw && px < x + size.0 && y < py + ph && py < y + size.1);
    (free(grid, x, y, size.0, size.1) && !overlaps).then_some((x, y))
}

/// Whether the vehicle's grid holds a movement bonus (an exoskeleton), by the prototypes' types: the info line shows.
pub fn has_movement(grid: &Grid, looks: &std::collections::HashMap<String, EquipmentLook>) -> bool {
    has_kind(grid, looks, "movement-bonus-equipment")
}

/// Whether a grid holds a piece of the prototype type `kind` (by its look in `looks`). A planned piece (a ghost)
/// doesn't count.
pub fn has_kind(grid: &Grid, looks: &std::collections::HashMap<String, EquipmentLook>, kind: &str) -> bool {
    grid.list.iter().any(|p| !p.ghost && looks.get(&p.name).is_some_and(|l| l.kind == kind))
}

/// Whether a piece of a grid is switched off: a roboport while the personal roboports are off, a movement bonus while
/// its exoskeletons are off (by its type; a missing switch is on).
pub fn disabled(kind: &str, grid: &Grid) -> bool {
    match kind {
        "roboport-equipment" => grid.roboport_on == Some(false),
        "movement-bonus-equipment" => !grid.movement_on,
        _ => false,
    }
}

/// An energy or power figure: three figures and a prefix (k, M or G) from 1000 up (`80.0 MJ`, `90.0 kW`, `180 kW`,
/// `1.60 MJ`), a whole number with no prefix below 1000 (`500 J`). A figure that rounds up to 1000 takes the next prefix.
pub fn si(value: f64, unit: &str) -> String {
    const PREFIX: [&str; 4] = ["", "k", "M", "G"];
    let mut p = 0usize;
    while p < 3 && value >= 1000f64.powi(p as i32 + 1) {
        p += 1;
    }
    let figure = |p: usize| {
        let scaled = value / 1000f64.powi(p as i32);
        if p == 0 || scaled >= 100.0 {
            format!("{scaled:.0}")
        } else if scaled >= 10.0 {
            format!("{scaled:.1}")
        } else {
            format!("{scaled:.2}")
        }
    };
    let mut text = figure(p);
    if p < 3 && text.parse::<f64>().is_ok_and(|v| v >= 1000.0) {
        p += 1;
        text = figure(p);
    }
    if p == 0 { format!("{text} {unit}") } else { format!("{text} {}{unit}", PREFIX[p]) }
}

/// One info line: its label (ending in a colon, except the roboport summary), its value after the label, and whether
/// the label is in the heading colour (the roboport's four are white).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: Option<String>,
    pub heading: bool,
}

/// The info lines of a grid, in order: the size, the battery's capacity (with any), the shields, the solar panels'
/// output (with any), the movement bonus (see below), and the roboports' lines (with a roboport). `movement` says the grid
/// has a movement bonus piece.
/// `text` gives a `description` word by its key; `joule` and `watt` are the units' symbols.
pub fn info_lines(grid: &Grid, movement: bool, text: &dyn Fn(&str) -> String, joule: &str, watt: &str) -> Vec<Line> {
    let colon = |key: &str| format!("{}:", text(key));
    let mut lines =
        vec![Line { label: colon("grid-size"), value: Some(format!("{}×{}", grid.w, grid.h)), heading: true }];
    if grid.battery > 0 {
        lines.push(Line {
            label: colon("battery-capacity"),
            value: Some(si(grid.battery as f64, joule)),
            heading: true,
        });
    }
    lines.push(Line { label: colon("shield-capacity"), value: Some(grid.max_shield.to_string()), heading: true });
    if grid.solar > 0 {
        lines.push(Line { label: colon("solar-panel-power"), value: Some(si(grid.solar as f64, watt)), heading: true });
    }
    // With its exoskeletons on, the line shows only a bonus (no power gives none); switched off, it shows while the grid
    // has a movement bonus piece.
    let moving = if grid.movement_on { grid.movement > 0 } else { movement };
    if moving {
        let value = if grid.movement_on {
            format!("+{}%", (grid.movement as f64 / 10.0).round() as i64)
        } else {
            text("movement-speed-bonus-disabled")
        };
        lines.push(Line { label: colon("movement-speed-bonus"), value: Some(value), heading: true });
    }
    if let Some(rp) = grid.roboport {
        lines.push(Line { label: text("personal-roboport-summary"), value: None, heading: true });
        let status = if grid.roboport_on == Some(false) {
            "personal-roboport-status-disabled"
        } else {
            "personal-roboport-status-enabled"
        };
        let bullet = |key: &str| format!("• {}:", text(key));
        lines.push(Line { label: bullet("personal-roboport-status"), value: Some(text(status)), heading: false });
        lines.push(Line {
            label: bullet("personal-roboport-max-robots"),
            value: Some(format!("{} / {}", rp.out, rp.limit)),
            heading: false,
        });
        lines.push(Line {
            label: bullet("personal-roboport-charging-spots"),
            value: Some(rp.spots.to_string()),
            heading: false,
        });
        lines.push(Line {
            label: bullet("personal-roboport-construction-area"),
            value: Some(format!("{}×{}", rp.side, rp.side)),
            heading: false,
        });
    }
    lines
}

/// The look of the equipment an item places (`GuiDb.equips` maps the item to it), None for any other item.
pub fn equipment_of<'a>(gui: &'a GuiDb, item: &str) -> Option<&'a EquipmentLook> {
    gui.equips.get(item).and_then(|name| gui.equipment.get(name))
}

/// What the hand holds, for the grid's clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InHand<'a> {
    /// Nothing.
    Empty,
    /// An item that places no equipment.
    Other,
    /// An item that places equipment: its name, and the piece's size in cells.
    Equipment { item: &'a ItemId, w: u32, h: u32 },
}

/// What the hand holds (`item`) as an [`InHand`], by the game's data.
pub fn hand_of<'a>(gui: &GuiDb, item: Option<&'a ItemId>) -> InHand<'a> {
    match item {
        None => InHand::Empty,
        Some(item) => match equipment_of(gui, item.name()) {
            Some(look) => InHand::Equipment { item, w: look.w, h: look.h },
            None => InHand::Other,
        },
    }
}

/// What a click in the equipment window does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Close the window (back to the vehicle's).
    Close,
    /// Turn the logistics switch to this state.
    Logistics(bool),
    /// One piece of the hand's equipment goes in with its top left at this cell.
    Put {
        at: (u32, u32),
    },
    /// The piece over cell `at` goes out: one into the hand (`into_hand`), or into the inventory with `how`.
    Take {
        at: (u32, u32),
        how: Amount,
        into_hand: bool,
    },
}

/// Everything a click needs: what it was over, the button and modifiers, the hand, the grid and the mouse in cells
/// (`logistics` is the switch's state now).
pub struct Press<'a> {
    pub hit: Option<Hit>,
    pub button: Button,
    pub with: Modifiers,
    pub hand: InHand<'a>,
    pub grid: &'a Grid,
    pub cells: (f64, f64),
    /// The logistics switch's state now (the click turns it over).
    pub logistics: bool,
}

/// The item a drag puts in and its pieces so far: the drag's place for each put and how many the hand has left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drag {
    pub unit: u64,
    pub item: ItemId,
    pub size: (u32, u32),
    /// The cells (x, y, w, h) of this drag's puts.
    pub placed: Vec<(u32, u32, u32, u32)>,
    /// How many of the item the hand still shows: each put takes one off, and at 0 the drag ends.
    pub left: u32,
}

/// What a press does (see the table in the brief): the window's own buttons, a put of the hand's equipment, a take into
/// the hand or the inventory (Shift, Ctrl), and nothing for the right and middle buttons.
pub fn click(press: &Press) -> Action {
    match press.hit {
        Some(Hit::Close) if press.button == Button::Left => Action::Close,
        Some(Hit::Logistics) if press.button == Button::Left => Action::Logistics(!press.logistics),
        Some(Hit::Cell(i, j)) => {
            let grid = press.grid;
            let taken = piece_at(grid, i, j).is_some();
            match (press.button, press.with) {
                (Button::Left, Modifiers::Shift) if taken => {
                    Action::Take { at: (i, j), how: Amount::One, into_hand: false }
                }
                (Button::Left, Modifiers::Ctrl) if taken => {
                    Action::Take { at: (i, j), how: Amount::All, into_hand: false }
                }
                (Button::Right, Modifiers::Ctrl) if taken => {
                    Action::Take { at: (i, j), how: Amount::Half, into_hand: false }
                }
                (Button::Left, Modifiers::None) => match press.hand {
                    InHand::Equipment { w, h, .. } => match drag_place(grid, press.cells, (w, h), &[]) {
                        Some(at) => Action::Put { at },
                        None => Action::Nothing,
                    },
                    InHand::Empty if taken => Action::Take { at: (i, j), how: Amount::One, into_hand: true },
                    _ => Action::Nothing,
                },
                _ => Action::Nothing,
            }
        }
        _ => Action::Nothing,
    }
}

/// Where the hand's equipment would go under the mouse (for the grid's preview), and whether it fits there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placing {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub free: bool,
}

/// The preview of the hand's equipment over the grid at `cells`: None unless the hand holds equipment, the mouse is over
/// the grid and the piece is no larger than the grid.
pub fn placing(grid: &Grid, hand: InHand, cells: (f64, f64)) -> Option<Placing> {
    let InHand::Equipment { w, h, .. } = hand else { return None };
    if !over_grid(grid, cells) {
        return None;
    }
    let (x, y) = place(cells, (w, h), (grid.w, grid.h))?;
    Some(Placing { x, y, w, h, free: free(grid, x, y, w, h) })
}

/// The equipment window's values for one frame: the grid, its lines, the held piece's preview and the mouse.
/// Drawing goes again only when one of these changes.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: chest::Layout,
    hit: Option<Hit>,
    stack: Option<crate::hand::HandStack>,
    main: Vec<Slot>,
    filters: Vec<(u32, ItemId)>,
    grid: Grid,
    title: String,
    lines: Vec<Line>,
    placing: Option<Placing>,
    logistics_w: f64,
    arrivals: u64,
}

/// The equipment window's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Window {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

/// What the equipment window shows at one frame.
pub struct View<'a> {
    /// The window's size in physical pixels, its scale factor, and the bar's height in window pixels.
    pub window: (u32, u32),
    pub scale: f64,
    pub bar_height: f64,
    /// The character's main inventory and its filters, and the hand.
    pub main: &'a [Slot],
    pub filters: &'a [(u32, ItemId)],
    pub hand: &'a Hand,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
    /// The vehicle's grid, the window's title (the vehicle's name in it), and its info lines.
    pub grid: &'a Grid,
    pub title: &'a str,
    pub lines: &'a [Line],
    /// The checkbox's text width (see [`Widths`]).
    pub logistics_w: f64,
    /// The equipment's colours and the disabled tints (the looks are in the `GuiDb`).
    pub style: &'a EquipmentStyle,
    pub words: &'a Words,
}

impl Window {
    /// Draws the window for `view` (None: no equipment window to show), or clears it. Call once a frame. True when the
    /// drawing changed; [`Window::quads`] is then what it is now.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let geometry = Geometry::new(
            view.window,
            view.scale,
            view.main.len() as u32,
            view.bar_height,
            view.grid,
            view.lines.len(),
            view.logistics_w,
        );
        let placing = view.cursor.and_then(|p| {
            let cells = geometry.cells_under(p);
            placing(view.grid, hand_of(gui, view.hand.item.as_ref()), cells)
        });
        let key = Key {
            layout: geometry.layout,
            hit: view.cursor.and_then(|p| geometry.hit(p)),
            stack: view.hand.shown_stack(view.main),
            main: view.main.to_vec(),
            filters: view.filters.to_vec(),
            grid: view.grid.clone(),
            title: view.title.to_string(),
            lines: view.lines.to_vec(),
            placing,
            logistics_w: view.logistics_w,
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, view, &geometry, &key, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The window's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// A grid cell's rectangle inset by one pixel, where a piece's background is drawn.
fn inset(rect: [f64; 4]) -> [f64; 4] {
    [rect[0] + 1.0, rect[1] + 1.0, rect[2] - 2.0, rect[3] - 2.0]
}

/// The quads of the equipment window: the frame and panels, the titles and labels, the close button, the character's
/// slots, the grid's cells with their pieces, the held preview, the info lines and the logistics checkbox, with the glow
/// of the hovered button last.
#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    geometry: &Geometry,
    key: &Key,
    out: &mut Vec<UiQuad>,
) {
    let layout = &geometry.layout;
    let s = layout.scale();
    inventory::frame(ui, out, gui, layout.window(), &[layout.panel(0), layout.panel(1)], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        inventory::label(ui, renderer, out, font, layout.title(), &key.title, TITLE_COLOUR, s);
    }
    if let Some(font) = gui.fonts.get("default") {
        inventory::label(
            ui,
            renderer,
            out,
            font,
            layout.character_label(),
            view.words.ui("gui", "character"),
            WHITE,
            s,
        );
        let at = layout.right_point(LEFT, HEAD_MIDDLE);
        inventory::label(ui, renderer, out, font, at, view.words.ui("gui", "equipment-grid"), WHITE, s);
    }
    let slot_style = gui.buttons.get("inventory_slot");
    let red_style = gui.buttons.get("closed_inventory_slot");
    let hovered_styles = [gui.buttons.get("close_button"), slot_style, gui.buttons.get("filter_inventory_slot")];
    for style in hovered_styles.into_iter().chain([red_style]).flatten() {
        ui.prepare(&style.hovered);
    }
    if let Some(style) = slot_style {
        ui.prepare(&style.selected);
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    let mut glow = None;
    inventory::close_button(ui, out, gui, &mut glow, layout.close(), key.hit == Some(Hit::Close), s);
    for (i, item) in view.main.iter().enumerate() {
        let slot = i as u32 + 1;
        let filter = view.filters.iter().find(|(f, _)| *f == slot).map(|(_, item)| item);
        let hovered = key.hit == Some(Hit::Slot(slot));
        let held = shown(key.stack, Role::Main, slot, count_of(item));
        let look = inventory::character_look(gui, filter.is_some(), hovered, held.selected);
        let rect = layout.slot(Role::Main, slot);
        let cell = SlotDraw { role: Role::Main, rect, look, hovered, item, filter, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, cell);
    }
    draw_grid(ui, renderer, gui, view, geometry, key, out);
    draw_logistics(ui, renderer, gui, view, geometry, key, out);
    if let (Some(semibold), Some(plain)) = (gui.fonts.get("default-semibold"), gui.fonts.get("default")) {
        for (k, line) in key.lines.iter().enumerate() {
            let middle = GRID_TOP + CELL * f64::from(geometry.h) + LINE_MIDDLE + LINE * k as f64;
            let colour = if line.heading { TITLE_COLOUR } else { WHITE };
            inventory::label(ui, renderer, out, semibold, layout.right_point(LEFT, middle), &line.label, colour, s);
            if let Some(value) = &line.value {
                let width = f64::from(ui.text_width(semibold, semibold.size, &line.label));
                let at = layout.right_point(LEFT + width + VALUE_GAP, middle);
                inventory::label(ui, renderer, out, plain, at, value, WHITE, s);
            }
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// How many of the item a character's slot holds (0 when empty).
fn count_of(item: &Slot) -> u32 {
    item.as_ref().map_or(0, |(_, n)| *n)
}

/// A rectangle in window pixels: x, y, width, height.
type Rect = [f64; 4];

/// One thing the grid draws, in order (see [`grid_steps`]).
#[derive(Debug)]
enum Step<'a> {
    /// The empty cell's picture, over the cell.
    Cell(Rect),
    /// A colour over a rectangle, in straight alpha: a piece's background, or the held piece's grabbed one.
    Fill(Rect, [f32; 4]),
    /// A piece's picture over its rectangle, grey when switched off.
    Picture { rect: Rect, look: &'a EquipmentLook, off: bool },
    /// The collision picture over a cell the held piece would cover.
    Collision(Rect),
}

/// A premultiplied colour (the game's, `colour + (1 - alpha) * below`) as the interface's quads take it: in straight
/// alpha, which gives the same result. A colour with no alpha is left as it is.
fn straight(colour: [f32; 4]) -> [f32; 4] {
    let a = colour[3];
    if a <= 0.0 {
        return colour;
    }
    [(colour[0] / a).min(1.0), (colour[1] / a).min(1.0), (colour[2] / a).min(1.0), a]
}

/// The grid's steps in drawing order: each cell's picture, then each piece's background and picture (switched-off ones
/// grey), then the held piece's preview (`held`: its placing and its look), which is its grabbed background, the
/// collision pictures over the cells other equipment covers, and its picture.
fn grid_steps<'a>(
    grid: &Grid,
    layout: &chest::Layout,
    looks: &'a HashMap<String, EquipmentLook>,
    style: &EquipmentStyle,
    held: Option<(Placing, &'a EquipmentLook)>,
) -> Vec<Step<'a>> {
    let rect =
        |x: f64, y: f64, w: f64, h: f64| layout.right_at(LEFT + CELL * x, GRID_TOP + CELL * y, CELL * w, CELL * h);
    let mut steps = Vec::new();
    for j in 0..grid.h {
        for i in 0..grid.w {
            steps.push(Step::Cell(rect(f64::from(i), f64::from(j), 1.0, 1.0)));
        }
    }
    for piece in grid.list.iter().filter(|p| !p.ghost) {
        let Some(look) = looks.get(&piece.name) else { continue };
        let at = rect(f64::from(piece.x), f64::from(piece.y), f64::from(piece.w), f64::from(piece.h));
        let off = disabled(&look.kind, grid);
        if let Some(background) = look.background.or(style.background) {
            let tint = match (off, style.disabled_background_tint) {
                (true, Some(t)) => [background[0] * t[0], background[1] * t[1], background[2] * t[2], background[3]],
                _ => background,
            };
            steps.push(Step::Fill(inset(at), straight(tint)));
        }
        steps.push(Step::Picture { rect: at, look, off });
    }
    if let Some((p, look)) = held {
        let at = rect(f64::from(p.x), f64::from(p.y), f64::from(p.w), f64::from(p.h));
        if let Some(grabbed) = look.grabbed.or(style.grabbed) {
            steps.push(Step::Fill(inset(at), straight(grabbed)));
        }
        for j in p.y..p.y + p.h {
            for i in p.x..p.x + p.w {
                if piece_at(grid, i, j).is_some() {
                    steps.push(Step::Collision(rect(f64::from(i), f64::from(j), 1.0, 1.0)));
                }
            }
        }
        steps.push(Step::Picture { rect: at, look, off: false });
    }
    steps
}

/// Where a picture of `layer` lies centred in `rect` at interface scale `s`: its own width and height, as its sprite's
/// and its scale give them (a tall sprite is tall, not square).
fn picture_at(layer: &Layer, rect: Rect, s: f64) -> Rect {
    let w = f64::from(layer.rect.w) * f64::from(layer.scale) * s;
    let h = f64::from(layer.rect.h) * f64::from(layer.scale) * s;
    [rect[0] + (rect[2] - w) / 2.0, rect[1] + (rect[3] - h) / 2.0, w, h]
}

/// A picture of `layer` centred in `rect` at interface scale `s`, see [`picture_at`].
fn picture(ui: &mut Ui, out: &mut Vec<UiQuad>, layer: &Layer, rect: Rect, s: f64) {
    let [x, y, _, _] = picture_at(layer, rect, s);
    ui.icon(out, std::slice::from_ref(layer), [x, y], s, 1.0);
}

/// The grid: the steps of [`grid_steps`], each drawn as its picture or fill.
fn draw_grid(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    geometry: &Geometry,
    key: &Key,
    out: &mut Vec<UiQuad>,
) {
    let layout = &geometry.layout;
    let s = layout.scale();
    let held = key.placing.and_then(|p| equipment_of(gui, view.hand.item.as_ref()?.name()).map(|look| (p, look)));
    // The grid stands in a deep frame, whose dark ground shows between the cells.
    if let Some(frame) = gui.frames.get("deep_frame_in_shallow_frame") {
        let ground = layout.right_at(LEFT, GRID_TOP, CELL * f64::from(geometry.w), CELL * f64::from(geometry.h));
        ui.look(out, &frame.look, ground, s);
    }
    let white = ui.white(renderer);
    let slot = gui.sprites.get("equipment_slot").map(|p| inventory::fit(p, CELL));
    let collision = gui.sprites.get("equipment_collision").map(|p| inventory::fit(p, CELL));
    for step in grid_steps(view.grid, layout, &gui.equipment, view.style, held) {
        match step {
            Step::Cell(rect) => {
                if let Some(picture_layer) = &slot {
                    picture(ui, out, picture_layer, rect, s);
                }
            }
            Step::Fill(rect, colour) => {
                if let Some(white) = white {
                    Ui::fill(out, rect, white, colour);
                }
            }
            Step::Collision(rect) => {
                if let Some(picture_layer) = &collision {
                    picture(ui, out, picture_layer, rect, s);
                }
            }
            Step::Picture { rect, look, off } => {
                if let Some(sprite) = &look.sprite {
                    let mut sprite = sprite.clone();
                    if let (true, Some(t)) = (off, view.style.disabled_tint) {
                        for (c, m) in sprite.tint.iter_mut().zip(t) {
                            *c *= m;
                        }
                    }
                    picture(ui, out, &sprite, rect, s);
                }
            }
        }
    }
}

/// The logistics checkbox, when the grid has the switch: its box (marked when on), and its text.
fn draw_logistics(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    geometry: &Geometry,
    key: &Key,
    out: &mut Vec<UiQuad>,
) {
    let (Some(on), Some(check)) = (geometry.logistics, gui.checkbox.as_ref()) else { return };
    let hovered = key.hit == Some(Hit::Logistics);
    let s = geometry.layout.scale();
    let at = geometry.layout.right_at(LEFT, CHECK_MIDDLE - BOX / 2.0, BOX, BOX);
    let look: &Look = match (on, hovered) {
        (true, true) => &check.selected_hovered,
        (true, false) => &check.selected,
        (false, true) => &check.hovered,
        (false, false) => &check.normal,
    };
    ui.look(out, look, at, s);
    if on {
        ui.look(out, &check.mark, at, s);
    }
    if let Some(font) = gui.fonts.get(&check.font) {
        let text = view.words.ui("gui", "enable-logistics-while-moving");
        let at = geometry.layout.right_point(TEXT_X, CHECK_MIDDLE);
        inventory::label(ui, renderer, out, font, at, text, WHITE, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unleashed_protocol::Roboport;

    /// A grid `w` by `h` with the pieces `list`; the other fields are the defaults.
    fn grid(w: u32, h: u32, list: Vec<Equipped>) -> Grid {
        Grid { vehicle: true, unit: 7, w, h, list, movement_on: true, ..Grid::default() }
    }

    /// A piece of `name` at (`x`, `y`), `w` by `h` cells.
    fn piece(name: &str, x: u32, y: u32, w: u32, h: u32) -> Equipped {
        Equipped { name: name.into(), x, y, w, h, quality: "normal".into(), ghost: false }
    }

    /// The text of a key, as the tests' words give it: the key itself.
    fn key(k: &str) -> String {
        k.to_string()
    }

    fn look(kind: &str, w: u32, h: u32, item: Option<&str>) -> EquipmentLook {
        EquipmentLook {
            kind: kind.into(),
            w,
            h,
            sprite: None,
            background: None,
            grabbed: None,
            item: item.map(str::to_string),
        }
    }

    #[test]
    fn the_panel_is_at_least_240_wide_and_grows_with_the_grid() {
        assert_eq!(panel_width(6), 264.0, "the tank's grid");
        assert_eq!(panel_width(1), 264.0, "a small grid keeps the least width");
        assert_eq!(panel_width(8), 344.0, "8 cells of 40 and 24 more");
    }

    #[test]
    fn energy_has_three_figures_and_a_prefix_from_1000() {
        assert_eq!(si(80e6, "J"), "80.0 MJ");
        assert_eq!(si(90e3, "W"), "90.0 kW");
        assert_eq!(si(180e3, "W"), "180 kW");
        assert_eq!(si(1.6e6, "J"), "1.60 MJ");
        assert_eq!(si(500.0, "J"), "500 J", "below 1000 a whole number with no prefix");
        assert_eq!(si(999.6, "J"), "1.00 kJ", "a figure that rounds up to 1000 takes the next prefix");
    }

    #[test]
    fn a_piece_goes_where_its_middle_is_under_the_mouse_and_stays_in_the_grid() {
        assert_eq!(place((3.5, 5.5), (2, 2), (6, 8)), Some((3, 5)));
        assert_eq!(place((5.25, 7.25), (2, 2), (6, 8)), Some((4, 6)));
        assert_eq!(place((7.9, 0.1), (2, 2), (6, 8)), Some((4, 0)), "kept inside on the right");
        assert_eq!(place((0.0, 0.0), (2, 2), (6, 8)), Some((0, 0)), "kept inside on the top left");
        assert_eq!(place((0.0, 0.0), (7, 1), (6, 8)), None, "larger than the grid");
    }

    #[test]
    fn a_place_is_free_when_its_cells_are_in_the_grid_and_no_piece_is_over_them() {
        let g = grid(6, 8, vec![piece("solar", 0, 0, 2, 2)]);
        assert!(!free(&g, 0, 0, 1, 1), "a piece covers it");
        assert!(free(&g, 2, 0, 1, 1));
        assert!(!free(&g, 5, 7, 2, 1), "outside the grid");
        let ghost = Equipped { ghost: true, ..piece("solar", 2, 0, 1, 1) };
        assert!(free(&grid(6, 8, vec![ghost]), 2, 0, 1, 1), "a ghost does not cover a cell");
    }

    #[test]
    fn a_drag_does_not_put_twice_in_one_place() {
        let g = grid(6, 8, vec![piece("solar", 0, 0, 2, 2)]);
        assert_eq!(drag_place(&g, (2.5, 0.5), (1, 1), &[]), Some((2, 0)));
        assert_eq!(drag_place(&g, (2.5, 0.5), (1, 1), &[(2, 0, 1, 1)]), None, "this drag put one there");
        assert_eq!(drag_place(&g, (0.5, 0.5), (1, 1), &[]), None, "a piece is there");
    }

    #[test]
    fn the_hand_preview_is_over_the_grid_and_says_whether_it_fits() {
        let g = grid(6, 8, vec![piece("solar", 0, 0, 2, 2)]);
        let hand = InHand::Equipment { item: &ItemId::normal("solar-panel"), w: 2, h: 2 };
        assert_eq!(placing(&g, hand, (3.5, 5.5)), Some(Placing { x: 3, y: 5, w: 2, h: 2, free: true }));
        assert_eq!(placing(&g, hand, (0.5, 0.5)).map(|p| p.free), Some(false));
        assert_eq!(placing(&g, InHand::Other, (3.5, 5.5)), None, "an item that places no equipment");
    }

    #[test]
    fn the_info_lines_show_what_the_grid_has() {
        let mut g = grid(6, 8, vec![]);
        g.battery = 80_000_000;
        g.solar = 180_000;
        g.movement = 300;
        g.roboport = Some(Roboport { out: 0, limit: 35, spots: 6, side: 50 });
        let lines = info_lines(&g, true, &key, "J", "W");
        let labels: Vec<&str> = lines.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "grid-size:",
                "battery-capacity:",
                "shield-capacity:",
                "solar-panel-power:",
                "movement-speed-bonus:",
                "personal-roboport-summary",
                "• personal-roboport-status:",
                "• personal-roboport-max-robots:",
                "• personal-roboport-charging-spots:",
                "• personal-roboport-construction-area:",
            ]
        );
        assert_eq!(lines[0].value.as_deref(), Some("6×8"));
        assert_eq!(lines[1].value.as_deref(), Some("80.0 MJ"));
        assert_eq!(lines[3].value.as_deref(), Some("180 kW"));
        assert_eq!(lines[5].value, None, "the roboport summary has no value");
        assert_eq!(lines[6].value.as_deref(), Some("personal-roboport-status-enabled"), "None counts as on");
        assert_eq!(lines[7].value.as_deref(), Some("0 / 35"));
        assert_eq!(lines[8].value.as_deref(), Some("6"));
        assert_eq!(lines[9].value.as_deref(), Some("50×50"));
        let headings: Vec<bool> = lines.iter().map(|l| l.heading).collect();
        assert_eq!(headings, [true, true, true, true, true, true, false, false, false, false]);
    }

    #[test]
    fn a_grid_without_batteries_solar_or_roboports_has_only_its_size_and_shields() {
        let lines = info_lines(&grid(6, 8, vec![]), false, &key, "J", "W");
        let labels: Vec<&str> = lines.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["grid-size:", "shield-capacity:"]);
    }

    #[test]
    fn the_movement_line_shows_the_bonus_or_that_it_is_off() {
        let mut g = grid(6, 8, vec![]);
        g.movement = 300;
        let on = info_lines(&g, true, &key, "J", "W");
        assert_eq!(on[2].value.as_deref(), Some("+30%"));
        g.movement_on = false;
        let off = info_lines(&g, true, &key, "J", "W");
        assert_eq!(off[2].value.as_deref(), Some("movement-speed-bonus-disabled"));
    }

    #[test]
    fn the_movement_line_is_left_out_while_the_exoskeletons_have_no_power() {
        let labels = |g: &Grid, movement: bool| {
            info_lines(g, movement, &key, "J", "W").iter().map(|l| l.label.clone()).collect::<Vec<String>>()
        };
        let mut g = grid(6, 8, vec![]);
        g.movement = 0;
        assert!(!labels(&g, true).contains(&"movement-speed-bonus:".to_string()), "on, no power: no line");
        g.movement_on = false;
        let off = info_lines(&g, true, &key, "J", "W");
        let line = off.iter().find(|l| l.label == "movement-speed-bonus:").expect("off, with a piece: a line");
        assert_eq!(line.value.as_deref(), Some("movement-speed-bonus-disabled"));
        assert!(!labels(&g, false).contains(&"movement-speed-bonus:".to_string()), "no piece: no line");
    }

    #[test]
    fn a_grid_has_a_piece_of_a_kind_only_when_it_is_placed_not_planned() {
        let looks = HashMap::from([("roboport".to_string(), look("roboport-equipment", 2, 2, None))]);
        let mut ghost = piece("roboport", 0, 0, 2, 2);
        ghost.ghost = true;
        assert!(has_kind(&grid(6, 8, vec![piece("roboport", 0, 0, 2, 2)]), &looks, "roboport-equipment"));
        assert!(!has_kind(&grid(6, 8, vec![ghost]), &looks, "roboport-equipment"), "a ghost is not there yet");
        assert!(!has_kind(&grid(6, 8, vec![piece("roboport", 0, 0, 2, 2)]), &looks, "movement-bonus-equipment"));
    }

    #[test]
    fn switched_off_roboports_and_exoskeletons_are_disabled_by_type() {
        let mut g = grid(6, 8, vec![]);
        g.roboport_on = Some(false);
        g.movement_on = false;
        assert!(disabled("roboport-equipment", &g));
        assert!(disabled("movement-bonus-equipment", &g));
        assert!(!disabled("battery-equipment", &g));
        g.roboport_on = None;
        assert!(!disabled("roboport-equipment", &g), "a missing switch is on");
    }

    #[test]
    fn the_hit_test_finds_the_close_button_the_switch_the_cells_and_the_slots() {
        let mut g = grid(6, 8, vec![piece("solar", 1, 1, 2, 2)]);
        g.logistics = Some(true);
        let geometry = Geometry::new((1000, 800), 1.0, 4, 0.0, &g, 2, 80.0);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(geometry.hit(centre(geometry.layout.close())), Some(Hit::Close));
        assert_eq!(geometry.hit(centre(geometry.logistics_rect())), Some(Hit::Logistics));
        assert_eq!(geometry.hit(centre(geometry.cell(0, 0))), Some(Hit::Cell(0, 0)));
        assert_eq!(geometry.hit(centre(geometry.cell(5, 7))), Some(Hit::Cell(5, 7)));
        assert_eq!(geometry.hit(centre(geometry.layout.slot(Role::Main, 1))), Some(Hit::Slot(1)));
        assert_eq!(geometry.hit((-5.0, -5.0)), None, "outside the window");
    }

    #[test]
    fn the_character_slots_are_the_chests_places_and_only_those_exist() {
        let g = grid(6, 8, vec![]);
        let geometry = Geometry::new((1000, 800), 1.0, 4, 0.0, &g, 1, 80.0);
        assert_eq!(geometry.slot(1), Some(geometry.layout.slot(Role::Main, 1)));
        assert_eq!(geometry.slot(4), Some(geometry.layout.slot(Role::Main, 4)));
        assert_eq!(geometry.slot(0), None, "slots start at 1");
        assert_eq!(geometry.slot(5), None, "only the character's four");
    }

    #[test]
    fn a_grid_without_a_switch_has_no_checkbox_hit() {
        let g = grid(6, 8, vec![]);
        let geometry = Geometry::new((1000, 800), 1.0, 0, 0.0, &g, 1, 80.0);
        let [x, y, w, h] = geometry.logistics_rect();
        assert_ne!(geometry.hit((x + w / 2.0, y + h / 2.0)), Some(Hit::Logistics));
    }

    #[test]
    fn a_click_with_nothing_in_the_hand_takes_a_piece_into_it_and_shift_and_ctrl_into_the_inventory() {
        let g = grid(6, 8, vec![piece("solar", 0, 0, 2, 2)]);
        let press =
            |hit, button, with, hand| Press { hit, button, with, hand, grid: &g, cells: (0.5, 0.5), logistics: false };
        let on = Some(Hit::Cell(1, 1));
        let take = |how, into_hand| Action::Take { at: (1, 1), how, into_hand };
        let left = Button::Left;
        assert_eq!(click(&press(on, left, Modifiers::None, InHand::Empty)), take(Amount::One, true));
        assert_eq!(click(&press(on, left, Modifiers::Shift, InHand::Empty)), take(Amount::One, false));
        assert_eq!(click(&press(on, left, Modifiers::Ctrl, InHand::Empty)), take(Amount::All, false));
        assert_eq!(click(&press(on, Button::Right, Modifiers::Ctrl, InHand::Empty)), take(Amount::Half, false));
        assert_eq!(click(&press(on, Button::Right, Modifiers::Shift, InHand::Empty)), Action::Nothing);
        assert_eq!(click(&press(on, Button::Right, Modifiers::None, InHand::Empty)), Action::Nothing);
        assert_eq!(click(&press(on, Button::Middle, Modifiers::None, InHand::Empty)), Action::Nothing);
    }

    #[test]
    fn a_click_with_equipment_in_the_hand_puts_it_where_it_fits_and_does_nothing_else() {
        let g = grid(6, 8, vec![piece("solar", 0, 0, 2, 2)]);
        let hand = InHand::Equipment { item: &ItemId::normal("solar-panel"), w: 1, h: 1 };
        let press = |hit, cells, hand| Press {
            hit,
            button: Button::Left,
            with: Modifiers::None,
            hand,
            grid: &g,
            cells,
            logistics: false,
        };
        assert_eq!(click(&press(Some(Hit::Cell(3, 3)), (3.5, 3.5), hand)), Action::Put { at: (3, 3) });
        assert_eq!(click(&press(Some(Hit::Cell(0, 0)), (0.5, 0.5), hand)), Action::Nothing, "a cell taken: no swap");
        assert_eq!(click(&press(Some(Hit::Cell(3, 3)), (3.5, 3.5), InHand::Other)), Action::Nothing);
    }

    #[test]
    fn the_switch_and_the_close_button_are_clicked_with_the_left_button() {
        let g = grid(6, 8, vec![]);
        let press = |hit, logistics| Press {
            hit,
            button: Button::Left,
            with: Modifiers::None,
            hand: InHand::Empty,
            grid: &g,
            cells: (0.0, 0.0),
            logistics,
        };
        assert_eq!(click(&press(Some(Hit::Logistics), true)), Action::Logistics(false));
        assert_eq!(click(&press(Some(Hit::Logistics), false)), Action::Logistics(true));
        assert_eq!(click(&press(Some(Hit::Close), false)), Action::Close);
        assert_eq!(click(&press(Some(Hit::Window), false)), Action::Nothing);
    }

    #[test]
    fn nothing_is_previewed_or_put_with_the_mouse_outside_the_grid() {
        let g = grid(6, 8, vec![]);
        let hand = InHand::Equipment { item: &ItemId::normal("solar-panel"), w: 1, h: 1 };
        for cells in [(-0.5, 2.0), (2.0, -0.5), (6.0, 2.0), (2.0, 8.0), (7.9, 0.1)] {
            assert_eq!(placing(&g, hand, cells), None, "no preview at {cells:?}");
            assert_eq!(drag_place(&g, cells, (1, 1), &[]), None, "no put at {cells:?}");
        }
        assert_eq!(placing(&g, hand, (5.5, 7.5)).map(|p| (p.x, p.y)), Some((5, 7)), "the last cell is over the grid");
        assert_eq!(drag_place(&g, (5.5, 7.5), (1, 1), &[]), Some((5, 7)));
    }

    /// A sprite of `w` by `h` pixels at `scale`, as the dump's sprites read.
    fn sprite(w: u32, h: u32, scale: f32) -> Layer {
        use unleashed_assets::graphics::{LayerKind, SpriteRect};
        Layer {
            rect: SpriteRect { file: "picture.png".into(), x: 0, y: 0, w, h },
            scale,
            shift: [0.0; 2],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            anim: None,
            render_layer: None,
            mirrored: false,
        }
    }

    /// Whether two colours are the same to within rounding.
    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn a_tall_sprite_keeps_its_height_and_is_centred_in_its_cells() {
        // A battery: 64 by 128 pixels at scale 0.5 over one by two cells (40 by 80): 32 by 64, centred.
        assert_eq!(picture_at(&sprite(64, 128, 0.5), [0.0, 0.0, 40.0, 80.0], 1.0), [4.0, 8.0, 32.0, 64.0]);
        // A 64 by 128 picture at scale 1 over two by four cells (80 by 160), at interface scale 1.
        assert_eq!(picture_at(&sprite(64, 128, 1.0), [10.0, 20.0, 80.0, 160.0], 1.0), [18.0, 36.0, 64.0, 128.0]);
    }

    #[test]
    fn a_premultiplied_background_is_drawn_as_the_game_draws_it() {
        // The game's background (rgb 0.235, alpha 0.3) over the slot's 37: 60 + 0.7 * 37 = 86 of 255.
        let game = [0.235_294_12_f32, 0.235_294_12, 0.235_294_12, 0.3];
        let below = 37.0 / 255.0;
        let s = straight(game);
        let drawn = s[0] * s[3] + (1.0 - s[3]) * below;
        assert!((drawn * 255.0 - 86.0).abs() < 0.1, "drawn {}", drawn * 255.0);
        assert_eq!(straight([0.0; 4]), [0.0; 4], "no alpha: as it is");
    }

    #[test]
    fn the_grid_draws_its_cells_then_each_piece_background_then_its_picture() {
        let mut battery = look("battery-equipment", 1, 2, None);
        battery.sprite = Some(sprite(64, 128, 0.5));
        let looks: HashMap<String, EquipmentLook> = [("battery".to_string(), battery)].into();
        let style =
            EquipmentStyle { background: Some([0.235_294_12, 0.235_294_12, 0.235_294_12, 0.3]), ..Default::default() };
        let g = grid(3, 2, vec![piece("battery", 0, 0, 1, 2)]);
        let geometry = Geometry::new((1000, 800), 1.0, 4, 0.0, &g, 2, 80.0);
        let steps = grid_steps(&g, &geometry.layout, &looks, &style, None);
        let kinds: Vec<&str> = steps
            .iter()
            .map(|s| match s {
                Step::Cell(_) => "cell",
                Step::Fill(..) => "fill",
                Step::Picture { .. } => "picture",
                Step::Collision(_) => "collision",
            })
            .collect();
        let mut expected = vec!["cell"; 6];
        expected.extend(["fill", "picture"]);
        assert_eq!(kinds, expected, "six cells, then the battery's background and picture");
        assert!(matches!(steps[0], Step::Cell(r) if r == geometry.cell(0, 0)));
        let Step::Fill(rect, colour) = &steps[6] else { panic!("the background") };
        assert_eq!(*rect, inset(geometry.layout.right_at(LEFT, GRID_TOP, CELL, 2.0 * CELL)), "its cells, a pixel in");
        assert!(near(*colour, straight([0.235_294_12, 0.235_294_12, 0.235_294_12, 0.3])), "premultiplied, straight");
    }

    #[test]
    fn the_held_piece_is_drawn_over_the_grid_after_the_pieces() {
        let mut solar = look("solar-panel-equipment", 2, 2, None);
        solar.grabbed = Some([0.3, 0.3, 0.3, 0.3]);
        solar.sprite = Some(sprite(64, 64, 0.5));
        // A battery covers two cells of the two by two place the solar panel is held over.
        let g = grid(3, 2, vec![piece("battery", 0, 0, 1, 2)]);
        let geometry = Geometry::new((1000, 800), 1.0, 4, 0.0, &g, 2, 80.0);
        let placing = Placing { x: 0, y: 0, w: 2, h: 2, free: false };
        let looks = HashMap::new();
        let steps = grid_steps(&g, &geometry.layout, &looks, &EquipmentStyle::default(), Some((placing, &solar)));
        let tail: Vec<&str> = steps[6..]
            .iter()
            .map(|s| match s {
                Step::Fill(..) => "fill",
                Step::Collision(_) => "collision",
                Step::Picture { .. } => "picture",
                Step::Cell(_) => "cell",
            })
            .collect();
        assert_eq!(
            tail,
            ["fill", "collision", "collision", "picture"],
            "its grabbed background, the red cells, its picture"
        );
        let Step::Fill(_, colour) = &steps[6] else { panic!("the grabbed background") };
        assert!(near(*colour, [1.0, 1.0, 1.0, 0.3]), "0.3 premultiplied is white at 0.3 straight");
    }

    #[test]
    fn a_hand_holding_an_equipment_item_previews_its_equipment() {
        let mut gui = GuiDb::default();
        gui.equips.insert("solar-panel".into(), "solar-panel-equipment".into());
        gui.equipment.insert("solar-panel-equipment".into(), look("solar-panel-equipment", 2, 2, Some("solar-panel")));
        assert_eq!(hand_of(&gui, None), InHand::Empty);
        assert_eq!(hand_of(&gui, Some(&ItemId::normal("iron-plate"))), InHand::Other);
        assert_eq!(
            hand_of(&gui, Some(&ItemId::normal("solar-panel"))),
            InHand::Equipment { item: &ItemId::normal("solar-panel"), w: 2, h: 2 }
        );
    }

    #[test]
    fn a_vehicle_with_a_movement_bonus_piece_has_its_movement_line() {
        let mut gui = GuiDb::default();
        gui.equipment.insert("exo".into(), look("movement-bonus-equipment", 1, 1, None));
        gui.equipment.insert("cell".into(), look("battery-equipment", 1, 1, None));
        assert!(has_movement(&grid(6, 8, vec![piece("exo", 0, 0, 1, 1)]), &gui.equipment));
        assert!(!has_movement(&grid(6, 8, vec![piece("cell", 0, 0, 1, 1)]), &gui.equipment));
    }
}
