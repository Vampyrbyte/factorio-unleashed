//! The chest window: the chest of an open machine screen beside the character's main inventory, as the game shows it.
//! The entity's picture stands on a checkered floor in the right panel, with its status lamp and status text above.
//! The layout, the hit test and the floor's squares are pure; the drawing goes through `ui` with the interface's
//! styles, and is made again only when what it shows has changed. The panels, title line and slots are the character
//! window's (see `inventory`), and so are the frame, the close button and the slots' drawing.

use std::time::{Duration, Instant};

use unleashed_assets::gui::{GuiDb, Look};
use unleashed_assets::{Layer, Words};
use unleashed_protocol::{GuiState, Role};
use unleashed_render::{Renderer, UiQuad};

use crate::hand::{Hand, HandStack, Slot};
use crate::inventory::{
    self, CLOSE, COLUMNS, EDGE, GAP, INNER, PANEL_W, SLOT, SlotDraw, TITLE, TITLE_COLOUR, TITLE_MIDDLE,
};
use crate::inventory::{inside, shown};
use crate::ui::{ICON, Ui, WHITE};

// The window's measures at interface scale 1 (px), as the game has them.

/// A panel's content starts this far below the panel's top: the character's slots, and the preview.
const TOP: f64 = 36.0;
/// The line of a panel's title (the "Character" label, the status) has its middle this far below the panel's top.
const LINE: f64 = 18.0;
/// The chest's slots start this far below the right panel's top, under the preview.
const SLOTS_TOP: f64 = 196.0;
/// The space below the taller of a panel's two contents.
const BELOW: f64 = 12.0;
/// The preview's size.
const PREVIEW_W: f64 = 400.0;
const PREVIEW_H: f64 = 152.0;
/// The status lamp's size, its middle's x in the right panel, and the status text's x there.
const LAMP: f64 = 16.0;
const LAMP_X: f64 = 20.0;
const STATUS_X: f64 = 32.0;
/// The floor's squares (pixels), and its greys: dark goes from `DARK_TOP` at the preview's top to `DARK_BOTTOM` at
/// its bottom, and light is `LIGHT_MORE` lighter.
const SQUARE: f64 = 32.0;
/// A square is drawn in strips this high (at scale 1), each with the grey of its own middle, so the grey runs smoothly.
const STRIP: f64 = 8.0;
const DARK_TOP: f64 = 33.0;
const DARK_BOTTOM: f64 = 76.0;
const LIGHT_MORE: f64 = 12.0;

/// What the mouse is over in the chest window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A slot: the character's main inventory (`Main`) or the chest (`Chest`), by its number (1-based).
    Slot { role: Role, slot: u32 },
    /// The limit button, after the chest's last slot.
    Limit,
    /// The close button.
    Close,
    /// The frame, the panels or the preview.
    Window,
}

/// What a press on the limit button, or on a chest slot while aiming, is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarTarget {
    /// The limit button.
    Button,
    /// The chest's slot N (1-based).
    Slot(u32),
}

/// What a press does to the limit: nothing, the aim starts or stops, or a `set_bar` goes to the bridge with `n` (the
/// number of usable slots; the whole chest when the limit is taken away).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPress {
    Nothing,
    /// The aim starts: nothing is sent.
    Aim,
    /// The aim ends without a limit: a click elsewhere or on the button while aiming.
    Stop,
    /// The limit is set: `set_bar` with `n`, the slots before the clicked one.
    Set(u32),
    /// The limit is taken away: `set_bar` with `n` (the chest's slot count, which the caller passes as `slots`).
    Clear(u32),
}

/// What a left or right press on `target` does to the limit. `limit` is the limit set (None: no limit), `slots` the
/// chest's slot count, `aiming` whether the aim is on. A left press on the button takes a set limit away (without
/// aiming), else starts the aim, or stops it when aiming; a right press on it does nothing. While aiming, a press on a
/// slot sets the limit there, whichever button, and so ends the aim; else a slot press does nothing.
pub fn press_bar(limit: Option<u32>, slots: u32, aiming: bool, target: BarTarget, left: bool) -> BarPress {
    let set = limit.is_some_and(|bar| bar < slots);
    match target {
        // A right press on the button ends an aim, and does nothing else.
        BarTarget::Button if !left && aiming => BarPress::Stop,
        BarTarget::Button if !left => BarPress::Nothing,
        BarTarget::Button if set => BarPress::Clear(slots),
        BarTarget::Button if aiming => BarPress::Stop,
        BarTarget::Button => BarPress::Aim,
        BarTarget::Slot(slot) if aiming => BarPress::Set(slot.saturating_sub(1)),
        BarTarget::Slot(_) => BarPress::Nothing,
    }
}

/// The limit button's aiming: the slots from `from` (1-based) to the last are drawn as over the limit. None when not
/// aiming.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aim {
    pub from: Option<u32>,
    /// Whether the aim is on: the limit button then looks selected, whether or not a slot is hovered.
    pub on: bool,
}

impl Aim {
    /// Whether the aim marks the chest's slot `slot` (1-based) as over the limit.
    pub fn marks(self, slot: u32) -> bool {
        self.from.is_some_and(|from| slot >= from)
    }
}

/// Whether the chest's slot `slot` (1-based) is over the limit: numbered above `bar` (the limit, when one is sent), or
/// marked by the aim.
pub fn over_limit(slot: u32, bar: Option<u32>, aim: Aim) -> bool {
    bar.is_some_and(|bar| slot > bar) || aim.marks(slot)
}

/// Where things sit in the chest window, at one window size, scale and slot count. Rectangles are (x, y, width, height)
/// in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    x0: f64,
    y0: f64,
    /// The window's size at scale 1 (px), and a panel's height at scale 1.
    w: f64,
    h: f64,
    panel_h: f64,
    character: u32,
    chest: u32,
    limit: bool,
}

impl Layout {
    /// The window for `character` main slots and `chest` slots, with the limit button when `limit`, in a `window` of
    /// pixels at window scale `scale`, above a bar that is `bar_height` pixels high at the bottom. It shrinks to fit the
    /// window's width and the space above the bar, and is centred in that space, as the character window is.
    pub fn new(window: (u32, u32), scale: f64, character: u32, chest: u32, limit: bool, bar_height: f64) -> Self {
        // A panel is as tall as its taller content: the character's rows, or the preview and the chest's slots.
        let cells = chest + u32::from(limit);
        let left = TOP + SLOT * f64::from(character.div_ceil(COLUMNS));
        let right = SLOTS_TOP + SLOT * f64::from(cells.div_ceil(COLUMNS));
        let panel_h = left.max(right) + BELOW;
        let w = 2.0 * EDGE + 2.0 * PANEL_W + GAP;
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
            panel_h,
            character,
            chest,
            limit,
        }
    }

    /// The window scale the window is laid out at.
    pub fn scale(&self) -> f64 {
        self.scale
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

    /// The left edge of panel `panel` (0 for the character's, 1 for the chest's).
    fn panel_x(panel: u32) -> f64 {
        EDGE + f64::from(panel) * (PANEL_W + GAP)
    }

    /// Panel `panel`'s rectangle (0 the character's, 1 the chest's).
    pub fn panel(&self, panel: u32) -> [f64; 4] {
        self.at(Self::panel_x(panel), TITLE, PANEL_W, self.panel_h)
    }

    /// The title, the entity's name: the character panel's left edge, on the title line's middle.
    pub fn title(&self) -> [f64; 2] {
        self.point(Self::panel_x(0), TITLE_MIDDLE)
    }

    /// The "Character" label: the character panel's inner left, on the line under its top.
    pub fn character_label(&self) -> [f64; 2] {
        self.point(Self::panel_x(0) + INNER, TITLE + LINE)
    }

    /// The status lamp (16 by 16), its middle at (20, 18) of the chest panel.
    pub fn lamp(&self) -> [f64; 4] {
        self.at(Self::panel_x(1) + LAMP_X - LAMP / 2.0, TITLE + LINE - LAMP / 2.0, LAMP, LAMP)
    }

    /// The status text's left edge, on the line under the chest panel's top, 32 in.
    pub fn status_text(&self) -> [f64; 2] {
        self.point(Self::panel_x(1) + STATUS_X, TITLE + LINE)
    }

    /// The preview: 400 by 152 at (12, 36) of the chest panel.
    pub fn preview(&self) -> [f64; 4] {
        self.at(Self::panel_x(1) + INNER, TITLE + TOP, PREVIEW_W, PREVIEW_H)
    }

    /// The cell `index` (0-based) of a grid of ten to a row, from the top left (`x`, `top`) in interface pixels.
    fn cell(&self, x: f64, top: f64, index: u32) -> [f64; 4] {
        let (row, col) = (f64::from(index / COLUMNS), f64::from(index % COLUMNS));
        self.at(x + SLOT * col, top + SLOT * row, SLOT, SLOT)
    }

    /// The rectangle of slot `slot` (1-based) of `role`: the character's main inventory in the left panel from (12, 36),
    /// the chest's in the right panel from (12, 196), ten to a row.
    pub fn slot(&self, role: Role, slot: u32) -> [f64; 4] {
        let index = slot.saturating_sub(1);
        match role {
            Role::Chest => self.cell(Self::panel_x(1) + INNER, TITLE + SLOTS_TOP, index),
            _ => self.cell(Self::panel_x(0) + INNER, TITLE + TOP, index),
        }
    }

    /// The limit button: the cell after the chest's last slot, when the window has one.
    pub fn limit_button(&self) -> Option<[f64; 4]> {
        self.limit.then(|| self.cell(Self::panel_x(1) + INNER, TITLE + SLOTS_TOP, self.chest))
    }

    /// The close button: its right edge at the chest panel's right, its middle on the title line's.
    pub fn close(&self) -> [f64; 4] {
        let right = Self::panel_x(1) + PANEL_W;
        self.at(right - CLOSE, TITLE_MIDDLE - CLOSE / 2.0, CLOSE, CLOSE)
    }

    /// What the point is over: the close button, the limit button, a slot (the chest's, else the character's), else
    /// the window's frame. None outside the window.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        if !inside(self.window(), point) {
            return None;
        }
        if inside(self.close(), point) {
            return Some(Hit::Close);
        }
        if self.limit_button().is_some_and(|rect| inside(rect, point)) {
            return Some(Hit::Limit);
        }
        for (role, n) in [(Role::Chest, self.chest), (Role::Main, self.character)] {
            if let Some(slot) = (1..=n).find(|slot| inside(self.slot(role, *slot), point)) {
                return Some(Hit::Slot { role, slot });
            }
        }
        Some(Hit::Window)
    }
}

/// How long a press that asked for a chest waits for the screen's `gui` before it is given up.
pub const OPEN_WAIT: Duration = Duration::from_secs(1);
/// How long an open chest window may go without a `gui` of its screen before it closes.
pub const SILENT_CLOSE: Duration = Duration::from_secs(3);

/// What a `gui` message did to the chest window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The window opened, for the press that asked for it.
    Opened,
    /// The open window's screen came again: it stays open.
    Kept,
    /// The open window's screen closed (the bridge closed it, or it has no chest now).
    Closed,
    /// Nothing for the window: no press waits for it and no window is open for it.
    Ignored,
}

/// The chest window's open state: the press waiting for its screen, and the unit whose chest window is open, with the
/// time of its last `gui`. Times are passed in, so that the waits can be tested.
#[derive(Debug, Default)]
pub struct Session {
    /// The entity a press asked to open, and when the press was sent.
    waiting: Option<(u64, Instant)>,
    /// The unit whose chest window is open, and when its screen's last `gui` came.
    open: Option<(u64, Instant)>,
}

impl Session {
    /// A press asked to open the entity `unit`'s chest at `now`: its `gui` must come within [`OPEN_WAIT`].
    pub fn press(&mut self, unit: u64, now: Instant) {
        self.waiting = Some((unit, now));
    }

    /// Whether a press is waiting for its screen.
    pub fn waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// The unit whose chest window is open, if one is.
    pub fn open_unit(&self) -> Option<u64> {
        self.open.map(|(unit, _)| unit)
    }

    /// Applies a `gui` for `unit` that arrived at `now`: `has_chest` when its screen has a chest, `closed` when the
    /// bridge closed it. A window opens only on the screen a press waited for, within [`OPEN_WAIT`]; the open window
    /// takes its own screen's messages, and nothing else's.
    pub fn gui(&mut self, unit: u64, has_chest: bool, closed: bool, now: Instant) -> Event {
        if let Some((open, _)) = self.open
            && open == unit
        {
            if closed || !has_chest {
                self.open = None;
                return Event::Closed;
            }
            self.open = Some((unit, now));
            return Event::Kept;
        }
        match self.waiting {
            Some((waited, since))
                if waited == unit && !closed && has_chest && now.duration_since(since) <= OPEN_WAIT =>
            {
                self.waiting = None;
                self.open = Some((unit, now));
                Event::Opened
            }
            _ => Event::Ignored,
        }
    }

    /// Drops a press that has waited longer than [`OPEN_WAIT`] at `now`. True when it dropped one, so that its
    /// window's `close` can be sent.
    pub fn expire_press(&mut self, now: Instant) -> bool {
        let expired = self.waiting.is_some_and(|(_, since)| now.duration_since(since) > OPEN_WAIT);
        if expired {
            self.waiting = None;
        }
        expired
    }

    /// Whether the open window's screen has sent no `gui` for longer than [`SILENT_CLOSE`] at `now`.
    pub fn silent(&self, now: Instant) -> bool {
        self.open.is_some_and(|(_, last)| now.duration_since(last) > SILENT_CLOSE)
    }

    /// Forgets the open window (its screen is gone), keeping a press that waits.
    pub fn forget_open(&mut self) {
        self.open = None;
    }

    /// Closes the window and drops a waiting press.
    pub fn close(&mut self) {
        self.open = None;
        self.waiting = None;
    }
}

/// The chest's slots of an open screen: its `chest` role, None when the screen has none.
pub fn chest_slots(screen: &GuiState) -> Option<&[Slot]> {
    screen.slots.iter().find(|(role, _)| role == "chest").map(|(_, list)| list.as_slice())
}

/// The status text of the bridge's `status` (its `_` read as `-`), from the interface's `entity-status` section. None
/// when the interface has none.
pub fn status_text<'a>(words: &'a Words, status: &str) -> Option<&'a str> {
    words.ui.get(&("entity-status".to_string(), status.replace('_', "-"))).map(String::as_str)
}

/// The lamp's picture for a status: green for a working entity (`normal`, `working`), red for any other.
pub fn lamp_picture(status: &str) -> &'static str {
    match status {
        "normal" | "working" => "status_working",
        _ => "status_not_working",
    }
}

/// A square of the preview's floor: its rectangle, cut to the preview (window pixels), and its grey (0 to 255).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square {
    pub rect: [f64; 4],
    pub grey: f64,
}

/// The floor under the preview `rect` (window pixels) at layout scale `s`: squares of 32 pixels (times `s`), one's
/// middle at the preview's middle, the middle one light and the others alternating. Each square is drawn in strips
/// of 8 pixels (times `s`), and a strip's grey is that of its own middle: dark goes from grey 33 at the preview's top
/// to 76 at its bottom; light is 12 more. Each strip is cut to the preview.
pub fn floor(rect: [f64; 4], s: f64) -> Vec<Square> {
    let square = SQUARE * s;
    let strip = STRIP * s;
    let (mx, my) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    // Enough squares each way to reach the preview's edges, whatever its size.
    let reach_x = (rect[2] / (2.0 * square)).ceil() as i32 + 1;
    let reach_y = (rect[3] / (2.0 * square)).ceil() as i32 + 1;
    let mut squares = Vec::new();
    for i in -reach_x..=reach_x {
        for j in -reach_y..=reach_y {
            let (cx, cy) = (mx + f64::from(i) * square, my + f64::from(j) * square);
            let top = cy - square / 2.0;
            let light = (i + j).rem_euclid(2) == 0;
            for k in 0..(square / strip).round() as i32 {
                let y = top + f64::from(k) * strip;
                let Some(part) = clip([cx - square / 2.0, y, square, strip], rect) else { continue };
                let t = ((y + strip / 2.0 - rect[1]) / rect[3]).clamp(0.0, 1.0);
                let dark = DARK_TOP + (DARK_BOTTOM - DARK_TOP) * t;
                let grey = if light { dark + LIGHT_MORE } else { dark };
                squares.push(Square { rect: part, grey });
            }
        }
    }
    squares
}

/// The part of rectangle `a` inside `b` (both x, y, width, height), None when they don't overlap.
fn clip(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// A grey of `value` (0 to 255), opaque.
fn grey(value: f64) -> [f32; 4] {
    let c = (value / 255.0) as f32;
    [c, c, c, 1.0]
}

/// The look of a chest slot: the red style when it is over the limit (its hovered look when hovered), else the
/// character's slot look.
fn chest_look(gui: &GuiDb, over: bool, hovered: bool, selected: bool) -> Option<&Look> {
    if over && let Some(style) = gui.buttons.get("closed_inventory_slot") {
        return Some(if hovered { &style.hovered } else { &style.normal });
    }
    inventory::character_look(gui, false, hovered, selected)
}

/// What the chest window was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    hit: Option<Hit>,
    stack: Option<HandStack>,
    main: Vec<Slot>,
    filters: Vec<(u32, String)>,
    chest: Vec<Slot>,
    status: String,
    bar: Option<u32>,
    aim: Aim,
    name: String,
    title: String,
    picture: bool,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The chest window's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Window {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

/// What the chest window shows at one frame.
pub struct View<'a> {
    /// The window's size in physical pixels, its scale factor, and the bar's height in window pixels.
    pub window: (u32, u32),
    pub scale: f64,
    pub bar_height: f64,
    /// The character's main inventory and its filters.
    pub main: &'a [Slot],
    pub filters: &'a [(u32, String)],
    pub hand: &'a Hand,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
    /// The open screen's chest slots, its status (None: normal) and its limit (`bar`; None: no limit button).
    pub chest: &'a [Slot],
    pub status: Option<&'a str>,
    pub bar: Option<u32>,
    /// The entity's prototype name (empty when unknown), and its picture's layers once they are read.
    pub name: &'a str,
    pub picture: Option<&'a [Layer]>,
    /// The words the title and the status are shown in.
    pub words: &'a Words,
    pub aim: Aim,
}

impl Window {
    /// Draws the window for `view` (None: no chest window to show), or clears it. Call once a frame, after the interface
    /// has been updated. True when the drawing changed; [`Window::quads`] is then what it is now.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let layout = Layout::new(
            view.window,
            view.scale,
            view.main.len() as u32,
            view.chest.len() as u32,
            view.bar.is_some(),
            view.bar_height,
        );
        let key = Key {
            layout,
            hit: view.cursor.and_then(|p| layout.hit(p)),
            stack: view.hand.shown_stack(view.main),
            main: view.main.to_vec(),
            filters: view.filters.to_vec(),
            chest: view.chest.to_vec(),
            status: view.status.unwrap_or("normal").to_string(),
            bar: view.bar,
            aim: view.aim,
            name: view.name.to_string(),
            title: view.words.entity(view.name).to_string(),
            picture: view.picture.is_some(),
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

/// The count a slot's item shows: its stack's count, 0 when empty.
fn count_of(item: &Slot) -> u32 {
    item.as_ref().map_or(0, |(_, n)| *n)
}

/// The quads of the chest window: the frame and panels, the title and labels, the close button, the character's slots,
/// the chest's, the limit button, the preview with the entity over its floor, and the lamp and status, with the glow of
/// the hovered button last.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, view: &View, key: &Key, out: &mut Vec<UiQuad>) {
    let layout = &key.layout;
    let s = layout.scale();
    let panels = [layout.panel(0), layout.panel(1)];
    inventory::frame(ui, out, gui, layout.window(), &panels, s);
    if let Some(font) = gui.fonts.get("heading-1") {
        inventory::label(ui, renderer, out, font, layout.title(), &key.title, TITLE_COLOUR, s);
    }
    if let Some(font) = gui.fonts.get("default") {
        let text = view.words.ui("gui", "character");
        inventory::label(ui, renderer, out, font, layout.character_label(), text, WHITE, s);
        if let Some(text) = status_text(view.words, &key.status) {
            inventory::label(ui, renderer, out, font, layout.status_text(), text, WHITE, s);
        }
    }
    let slot_style = gui.buttons.get("inventory_slot");
    let limit_style = gui.buttons.get("inventory_limit_slot_button");
    let red_style = gui.buttons.get("closed_inventory_slot");
    let hovered_styles = [gui.buttons.get("close_button"), slot_style, gui.buttons.get("filter_inventory_slot")];
    for style in hovered_styles.into_iter().chain([red_style, limit_style]).flatten() {
        ui.prepare(&style.hovered);
    }
    for style in [slot_style, limit_style].into_iter().flatten() {
        ui.prepare(&style.selected);
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    let mut glow = None;
    inventory::close_button(ui, out, gui, &mut glow, layout.close(), key.hit == Some(Hit::Close), s);
    for (i, item) in view.main.iter().enumerate() {
        let slot = i as u32 + 1;
        let filter = view.filters.iter().find(|(f, _)| *f == slot).map(|(_, item)| item.as_str());
        let hovered = key.hit == Some(Hit::Slot { role: Role::Main, slot });
        let held = shown(key.stack, Role::Main, slot, count_of(item));
        let look = inventory::character_look(gui, filter.is_some(), hovered, held.selected);
        let rect = layout.slot(Role::Main, slot);
        let cell = SlotDraw { role: Role::Main, rect, look, hovered, item, filter, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, cell);
    }
    for (i, item) in view.chest.iter().enumerate() {
        let slot = i as u32 + 1;
        let hovered = key.hit == Some(Hit::Slot { role: Role::Chest, slot });
        let held = shown(key.stack, Role::Chest, slot, count_of(item));
        let look = chest_look(gui, over_limit(slot, key.bar, key.aim), hovered, held.selected);
        let rect = layout.slot(Role::Chest, slot);
        let cell = SlotDraw { role: Role::Chest, rect, look, hovered, item, filter: None, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, cell);
    }
    if let Some(rect) = layout.limit_button() {
        // Selected while aiming or while a limit is set (the selected look wins over the hovered one).
        let set = key.bar.is_some_and(|bar| (bar as usize) < key.chest.len());
        let selected = set || key.aim.on;
        let hovered = key.hit == Some(Hit::Limit);
        if let Some(style) = limit_style {
            let look = if selected {
                &style.selected
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            ui.slot_look(out, &mut glow, look, rect, s, hovered);
        }
        if let Some(picture) = gui.sprites.get("set_bar_slot") {
            inventory::centred(ui, out, &inventory::fit(picture, ICON), rect, s, 1.0);
        }
    }
    let preview = layout.preview();
    if let Some(white) = ui.white(renderer) {
        for square in floor(preview, s) {
            Ui::fill(out, square.rect, white, grey(square.grey));
        }
    }
    if let Some(layers) = view.picture {
        ui.picture(out, layers, [preview[0] + preview[2] / 2.0, preview[1] + preview[3] / 2.0], s);
    }
    if let Some(picture) = gui.sprites.get(lamp_picture(&key.status)) {
        inventory::centred(ui, out, &inventory::fit(picture, LAMP), layout.lamp(), s, 1.0);
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Window pixels of a window of `layout`, from its top left, for a rectangle (x, y, width, height).
    fn rel(layout: &Layout, r: [f64; 4]) -> [f64; 4] {
        let w = layout.window();
        [r[0] - w[0], r[1] - w[1], r[2], r[3]]
    }

    /// The middle of a rectangle.
    fn centre(r: [f64; 4]) -> (f64, f64) {
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    }

    /// The window of 90 character slots (the measured character's) and 32 chest slots without a limit, at scale 1 and
    /// room to spare.
    fn iron() -> Layout {
        Layout::new((1856, 1016), 1.0, 90, 32, false, 0.0)
    }

    #[test]
    fn the_panels_are_408_high_with_the_measured_character() {
        let l = iron();
        assert_eq!(l.window()[2..], [884.0, 460.0], "two panels, the edges and the gap; the title line and the edge");
        assert_eq!(rel(&l, l.panel(0)), [12.0, 40.0, 424.0, 408.0], "nine rows of character slots: 36 + 360 + 12");
        assert_eq!(rel(&l, l.panel(1)), [448.0, 40.0, 424.0, 408.0]);
        // Steel: 48 slots and the limit button are five rows, and the panel is the same height.
        let steel = Layout::new((1856, 1016), 1.0, 90, 48, true, 0.0);
        assert_eq!(steel.panel(1)[3], 408.0);
        assert_eq!(rel(&steel, steel.limit_button().unwrap()), [780.0, 396.0, 40.0, 40.0]);
        // 90 character slots and 48 chest slots without the limit: both sides are 396 high, so the panel is 408.
        let big = Layout::new((1856, 1016), 1.0, 90, 48, false, 0.0);
        assert_eq!(big.panel(0)[3], 408.0);
    }

    #[test]
    fn with_80_character_slots_the_panel_is_368_high() {
        let l = Layout::new((1856, 1016), 1.0, 80, 32, false, 0.0);
        assert_eq!(l.panel(0)[3], 368.0, "eight rows of character slots: 36 + 320 + 12, the chest's side the same");
        assert_eq!(l.window()[3], 40.0 + 368.0 + 12.0);
    }

    #[test]
    fn the_titles_labels_and_lamp_are_where_the_game_has_them() {
        let l = iron();
        let rel_point = |p: [f64; 2]| [p[0] - l.window()[0], p[1] - l.window()[1]];
        assert_eq!(rel_point(l.title()), [12.0, 20.0], "the entity's name on the title line, the left panel's edge");
        assert_eq!(rel_point(l.character_label()), [24.0, 58.0], "Character, 12 in, its middle 18 below the top");
        assert_eq!(rel_point(l.status_text()), [480.0, 58.0], "the status from 32 in the chest panel");
        assert_eq!(rel(&l, l.lamp()), [460.0, 50.0, 16.0, 16.0], "the lamp's middle at (20, 18) of the chest panel");
        assert_eq!(rel(&l, l.close()), [848.0, 8.0, 24.0, 24.0], "the close button on the title line, at the right");
    }

    #[test]
    fn the_preview_and_the_slots_are_where_the_game_has_them() {
        let l = iron();
        assert_eq!(rel(&l, l.preview()), [460.0, 76.0, 400.0, 152.0]);
        assert_eq!(rel(&l, l.slot(Role::Main, 1)), [24.0, 76.0, 40.0, 40.0]);
        assert_eq!(rel(&l, l.slot(Role::Main, 80)), [384.0, 356.0, 40.0, 40.0], "eighth row, last column");
        assert_eq!(rel(&l, l.slot(Role::Chest, 1)), [460.0, 236.0, 40.0, 40.0], "the chest from (12, 196)");
        assert_eq!(rel(&l, l.slot(Role::Chest, 32)), [500.0, 356.0, 40.0, 40.0]);
        assert!(l.limit_button().is_none(), "no limit button without a `bar`");
    }

    #[test]
    fn a_small_window_shrinks_the_whole_window() {
        let small = Layout::new((400, 300), 1.0, 80, 32, false, 0.0);
        assert!(small.scale() < 1.0, "it fits the width");
        assert!(small.window()[2] <= 400.0 + 1e-9, "the window is not wider than the window");
        assert!(small.window()[3] <= 300.0 + 1e-9, "nor taller than the room");
        let short = Layout::new((1856, 200), 1.0, 80, 32, false, 100.0);
        assert!(short.window()[1] + short.window()[3] <= 100.0 + 1e-9, "it stays above the bar");
    }

    #[test]
    fn the_hit_test_finds_the_slots_the_buttons_and_the_frame() {
        let l = Layout::new((1856, 1016), 1.0, 80, 48, true, 0.0);
        assert_eq!(l.hit(centre(l.slot(Role::Main, 7))), Some(Hit::Slot { role: Role::Main, slot: 7 }));
        assert_eq!(l.hit(centre(l.slot(Role::Chest, 48))), Some(Hit::Slot { role: Role::Chest, slot: 48 }));
        assert_eq!(l.hit(centre(l.limit_button().unwrap())), Some(Hit::Limit));
        assert_eq!(l.hit(centre(l.close())), Some(Hit::Close));
        assert_eq!(l.hit(centre(l.preview())), Some(Hit::Window), "the preview is the window's");
        assert_eq!(l.hit((0.0, 0.0)), None, "outside the window");
    }

    #[test]
    fn the_limit_button_aims_sets_and_takes_away() {
        // No limit: a left press starts the aim, and a second one stops it; a right press does nothing.
        assert_eq!(press_bar(None, 32, false, BarTarget::Button, true), BarPress::Aim);
        assert_eq!(press_bar(None, 32, true, BarTarget::Button, true), BarPress::Stop);
        assert_eq!(press_bar(None, 32, false, BarTarget::Button, false), BarPress::Nothing);
        assert_eq!(press_bar(None, 32, true, BarTarget::Button, false), BarPress::Stop, "a right press ends the aim");
        // While aiming, a slot press sets the limit before it, either button; without the aim it does nothing.
        assert_eq!(press_bar(None, 32, true, BarTarget::Slot(21), true), BarPress::Set(20));
        assert_eq!(press_bar(None, 32, true, BarTarget::Slot(21), false), BarPress::Set(20));
        assert_eq!(press_bar(None, 32, false, BarTarget::Slot(21), true), BarPress::Nothing);
        // A limit set: a left press takes it away with the whole chest, a right press does nothing.
        assert_eq!(press_bar(Some(20), 32, false, BarTarget::Button, true), BarPress::Clear(32));
        assert_eq!(press_bar(Some(20), 32, false, BarTarget::Button, false), BarPress::Nothing);
        // A limit as large as the chest is no limit: the button starts the aim.
        assert_eq!(press_bar(Some(32), 32, false, BarTarget::Button, true), BarPress::Aim);
    }

    #[test]
    fn over_the_limit_are_the_slots_above_the_bar_and_from_the_aim() {
        assert!(over_limit(21, Some(20), Aim::default()));
        assert!(!over_limit(20, Some(20), Aim::default()), "the bar's last slot is usable");
        assert!(!over_limit(21, None, Aim::default()), "no limit: nothing is over");
        let aim = Aim { from: Some(25), on: false };
        assert!(over_limit(25, None, aim), "the aimed slot and those after it");
        assert!(over_limit(40, None, aim));
        assert!(!over_limit(24, None, aim));
    }

    #[test]
    fn the_floor_covers_the_preview_with_squares_of_two_greys() {
        let preview = [460.0, 76.0, 400.0, 152.0];
        let squares = floor(preview, 1.0);
        let area: f64 = squares.iter().map(|s| s.rect[2] * s.rect[3]).sum();
        assert!((area - 400.0 * 152.0).abs() < 1e-6, "the squares tile the preview exactly, cut to it");
        assert!(squares.iter().all(|s| s.rect[0] >= 460.0 && s.rect[0] + s.rect[2] <= 860.0));
        // The middle square is light at the preview's middle: its strip at y 144 to 152 has the grey of its middle,
        // 148, which is 72 of the 152 down the preview (dark 33 to 76), and 12 more; the one to its right is dark.
        let dark_at = |y: f64| 33.0 + 43.0 * (y - 76.0) / 152.0;
        let at = |x: f64, y: f64| squares.iter().find(|s| inside(s.rect, (x, y))).unwrap().grey;
        assert!((at(660.0, 150.0) - (dark_at(148.0) + 12.0)).abs() < 1e-9, "the middle square is light");
        assert!((at(692.0, 150.0) - dark_at(148.0)).abs() < 1e-9, "its neighbour is dark");
        assert!(at(470.0, 80.0) < at(470.0, 220.0), "dark is darker at the top than at the bottom");
    }

    #[test]
    fn the_grey_changes_within_a_square_and_the_floor_shrinks_with_the_layout() {
        let preview = [460.0, 76.0, 400.0, 152.0];
        let squares = floor(preview, 1.0);
        // The middle square's four strips are 8 high and each has its own grey, going darker downwards.
        let strips: Vec<&Square> =
            squares.iter().filter(|s| s.rect[0] == 644.0 && s.rect[1] >= 136.0 && s.rect[1] < 168.0).collect();
        assert_eq!(strips.len(), 4);
        assert!(strips.iter().all(|s| s.rect[3] == 8.0));
        assert!(strips.windows(2).all(|w| w[0].grey < w[1].grey), "the grey runs smoothly down the square");
        // At scale 0.5 the squares and strips are half as big, and they still cover the preview.
        let small = floor(preview, 0.5);
        let area: f64 = small.iter().map(|s| s.rect[2] * s.rect[3]).sum();
        assert!((area - 400.0 * 152.0).abs() < 1e-6, "the small squares tile the preview too");
        assert!(small.iter().all(|s| s.rect[2] <= 16.0 && s.rect[3] <= 4.0));
    }

    #[test]
    fn a_square_outside_the_preview_is_left_out() {
        assert_eq!(clip([0.0, 0.0, 32.0, 32.0], [100.0, 100.0, 10.0, 10.0]), None);
        assert_eq!(clip([95.0, 95.0, 10.0, 10.0], [100.0, 100.0, 10.0, 10.0]), Some([100.0, 100.0, 5.0, 5.0]));
    }

    #[test]
    fn the_status_text_is_read_from_the_interface_and_missing_is_none() {
        let mut words = Words::default();
        words.ui.insert(("entity-status".into(), "out-of-logistic-network".into()), "Out of logistic network".into());
        assert_eq!(status_text(&words, "out_of_logistic_network"), Some("Out of logistic network"));
        assert_eq!(status_text(&words, "working"), None, "no text when the interface has none");
    }

    #[test]
    fn the_lamp_is_green_for_a_working_chest_and_red_for_any_other_status() {
        assert_eq!(lamp_picture("normal"), "status_working");
        assert_eq!(lamp_picture("working"), "status_working");
        assert_eq!(lamp_picture("out_of_logistic_network"), "status_not_working");
    }

    #[test]
    fn a_window_opens_only_on_the_screen_a_press_waited_for_within_a_second() {
        let t0 = Instant::now();
        let mut s = Session::default();
        assert_eq!(s.gui(5, true, false, t0), Event::Ignored, "nothing waits: a gui is ignored");
        s.press(5, t0);
        assert_eq!(s.gui(9, true, false, t0), Event::Ignored, "another unit's screen");
        assert_eq!(s.gui(5, false, false, t0), Event::Ignored, "no chest in it");
        assert_eq!(s.gui(5, true, true, t0), Event::Ignored, "a closing");
        assert!(s.waiting());
        assert_eq!(s.gui(5, true, false, t0 + Duration::from_millis(900)), Event::Opened);
        assert_eq!(s.open_unit(), Some(5));
        assert!(!s.waiting());
        let mut late = Session::default();
        late.press(5, t0);
        assert_eq!(
            late.gui(5, true, false, t0 + Duration::from_millis(1500)),
            Event::Ignored,
            "after a second: too late"
        );
    }

    #[test]
    fn an_open_window_takes_its_own_screen_and_closes_on_its_closing_or_no_chest() {
        let t0 = Instant::now();
        let mut s = Session::default();
        s.press(5, t0);
        s.gui(5, true, false, t0);
        assert_eq!(s.gui(7, true, false, t0), Event::Ignored, "another unit's gui doesn't open or keep it");
        assert_eq!(s.gui(5, true, false, t0 + Duration::from_secs(1)), Event::Kept);
        assert_eq!(s.gui(9, true, true, t0), Event::Ignored, "another unit's closing");
        assert_eq!(s.gui(5, true, true, t0), Event::Closed, "its own closing");
        assert_eq!(s.open_unit(), None);
        s.press(5, t0);
        s.gui(5, true, false, t0);
        assert_eq!(s.gui(5, false, false, t0), Event::Closed, "its screen has no chest any more");
    }

    #[test]
    fn a_silent_window_closes_after_three_seconds_and_a_stale_press_is_dropped() {
        let t0 = Instant::now();
        let mut s = Session::default();
        s.press(5, t0);
        s.gui(5, true, false, t0);
        assert!(!s.silent(t0 + Duration::from_secs(3)), "three seconds is not more than three");
        assert!(s.silent(t0 + Duration::from_millis(3100)));
        s.gui(5, true, false, t0 + Duration::from_secs(2));
        assert!(!s.silent(t0 + Duration::from_secs(4)), "a gui restarts the wait");
        let mut p = Session::default();
        p.press(5, t0);
        p.expire_press(t0 + Duration::from_millis(999));
        assert!(p.waiting());
        p.expire_press(t0 + Duration::from_millis(1001));
        assert!(!p.waiting(), "a press waiting over a second is dropped");
        p.press(6, t0);
        p.forget_open();
        assert!(p.waiting(), "forgetting the window keeps a press");
        p.close();
        assert!(!p.waiting() && p.open_unit().is_none());
    }

    #[test]
    fn the_chest_slots_are_the_chest_role_of_the_screen() {
        let screen = GuiState {
            unit: 5,
            proto: 3,
            kind: "container".into(),
            status: None,
            slots: vec![("trash".into(), vec![]), ("chest".into(), vec![Some(("stone".into(), 3)), None])],
            bar: None,
            ..Default::default()
        };
        assert_eq!(chest_slots(&screen), Some(&[Some(("stone".to_string(), 3)), None][..]));
        let none = GuiState { slots: vec![("trash".into(), vec![])], ..screen };
        assert_eq!(chest_slots(&none), None);
    }
}
