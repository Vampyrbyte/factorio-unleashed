//! The chest window: the chest of an open machine screen beside the character's main inventory, as the game shows it.
//! The entity's picture stands on a checkered floor in the right panel, with its status lamp and status text above.
//! The layout, the hit test and the floor's squares are pure; the drawing goes through `ui` with the interface's
//! styles, and is made again only when what it shows has changed. The panels, title line and slots are the character
//! window's (see `inventory`), and so are the frame, the close button and the slots' drawing.

use std::time::{Duration, Instant};

use unleashed_assets::Words;
use unleashed_assets::gui::{BarStyle, GuiDb, Look};
use unleashed_protocol::{GuiState, ItemId, Logistics, QualityInfo, Role};
use unleashed_render::{Renderer, UiQuad};
use unleashed_world::Parts;

use crate::craft_queue;
use crate::hand::{Hand, HandStack, Slot};
use crate::inventory::{
    self, CLOSE, COLUMNS, EDGE, GAP, INNER, PANEL_W, SLOT, SlotDraw, TITLE, TITLE_COLOUR, TITLE_MIDDLE,
};
use crate::inventory::{inside, shown};
use crate::logistics;
use crate::machine::{self, BarKind, Class, Machine, Tone};
use crate::settings::{self, Part};
use crate::ui::{BLACK, ICON, PictureLayer, Ui, WHITE, count_text};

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
/// The most of the preview an entity takes (its picture and its floor are drawn smaller when it would take more).
const PREVIEW_FILL: f64 = 0.8;
/// A tile's size in pixels at scale 1.
const TILE_PX: f64 = 32.0;
/// The equipment button's picture, in pixels (its button is a cell of 40).
const EQUIPMENT_PICTURE: f64 = 20.0;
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
    /// A machine's change-recipe button (its recipe line's).
    Recipe,
    /// A machine's fluid cell, by its index in the machine's cells. A fluid's cell is no slot: a press does nothing.
    Fluid(usize),
    /// A part of an inserter's or a splitter's settings (see `settings::Part`).
    Setting(Part),
    /// A vehicle's equipment button, after its guns and ammo: the equipment window opens (see `equipment.rs`).
    Equipment,
    /// A part of a vehicle's logistics panel (see `logistics.rs`). Its trash slots are `Slot`s of the chest instead.
    Logistics(logistics::Hit),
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

/// The filled part of a bar at `rect` (window pixels) for `fill` (0 to 1), from its left edge: None when it is less
/// than a pixel wide, so nothing is drawn for an empty bar. A narrow fill is drawn at its own width, so its look's
/// corners squash rather than run over the rest of the bar.
pub fn bar_fill(rect: [f64; 4], fill: f64) -> Option<[f64; 4]> {
    let width = rect[2] * fill.clamp(0.0, 1.0);
    (width >= 1.0).then_some([rect[0], rect[1], width, rect[3]])
}

/// Whether the chest's slot `slot` (1-based) is over the limit: numbered above `bar` (the limit, when one is sent), or
/// marked by the aim.
pub fn over_limit(slot: u32, bar: Option<u32>, aim: Aim) -> bool {
    bar.is_some_and(|bar| slot > bar) || aim.marks(slot)
}

/// A vehicle's logistics panel, the third panel: its content's height, its trash slots, the other panels' bottom
/// `other`, the window's `over` (how many pixels the list is shorter for the screen) and the panel's `bottom`, all in
/// interface pixels (see [`logistics::bottom_for`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Third {
    pub content: f64,
    pub trash: u32,
    pub other: f64,
    pub over: f64,
    pub bottom: f64,
}

/// Where things sit in the chest window, at one window size, scale and slot count. Rectangles are (x, y, width, height)
/// in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The logistics panel, when the window has one (a vehicle's); it is panel 2, right of the chest's.
    third: Option<Third>,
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
    /// Whether the window has the right panel only, without the character's (see [`Layout::sized`]).
    alone: bool,
    /// The right panel's width (`PANEL_W` for a chest or a machine; an equipment grid's is its own).
    right_w: f64,
}

/// The height of a chest's slots (and the limit button) below the preview, from the panel's top.
fn chest_below(chest: u32, limit: bool) -> f64 {
    let cells = chest + u32::from(limit);
    SLOTS_TOP + SLOT * f64::from(cells.div_ceil(COLUMNS))
}

impl Layout {
    /// The window for `character` main slots and `chest` slots, with the limit button when `limit`, in a `window` of
    /// pixels at window scale `scale`, above a bar that is `bar_height` pixels high at the bottom. It shrinks to fit the
    /// window's width and the space above the bar, and is centred in that space, as the character window is.
    pub fn new(window: (u32, u32), scale: f64, character: u32, chest: u32, limit: bool, bar_height: f64) -> Self {
        // The chest's slots (and the limit button) below the preview.
        Self::sized(window, scale, character, chest_below(chest, limit), chest, limit, bar_height, false)
    }

    /// The window with the right panel's content `below` the preview as tall as `below` (from the panel's top, as the
    /// machine's rows are), with `chest` slots and the limit button when `limit`. The rest is as [`Layout::new`]. When
    /// `alone`, the window has the right panel only, with no character's slots (none are hit).
    #[allow(clippy::too_many_arguments)]
    pub fn sized(
        window: (u32, u32),
        scale: f64,
        character: u32,
        below: f64,
        chest: u32,
        limit: bool,
        bar_height: f64,
        alone: bool,
    ) -> Self {
        Self::sized_right(window, scale, character, below, chest, limit, bar_height, alone, PANEL_W, None)
    }

    /// The equipment window: the character's panel and the right panel `right_w` wide (see `equipment::panel_width`),
    /// with no chest and no limit, as tall as the taller content `below` the right panel's top.
    pub fn equipment(
        window: (u32, u32),
        scale: f64,
        character: u32,
        below: f64,
        right_w: f64,
        bar_height: f64,
    ) -> Self {
        Self::sized_right(window, scale, character, below, 0, false, bar_height, false, right_w, None)
    }

    /// As [`Layout::sized`], with a logistics panel of `content` (see [`logistics::bottom_for`]) and `trash` trash slots
    /// as the third panel, right of the chest's.
    #[allow(clippy::too_many_arguments)]
    pub fn with_logistics(
        window: (u32, u32),
        scale: f64,
        character: u32,
        below: f64,
        chest: u32,
        limit: bool,
        bar_height: f64,
        alone: bool,
        content: f64,
        trash: u32,
    ) -> Self {
        Self::sized_right(
            window,
            scale,
            character,
            below,
            chest,
            limit,
            bar_height,
            alone,
            PANEL_W,
            Some((content, trash)),
        )
    }

    /// As [`Layout::sized`], with the right panel `right_w` wide, and the logistics panel when `third` gives its content
    /// and trash slots. The panels are as tall as the taller of them; the logistics panel's list shrinks by the window's
    /// `over`, when the window would be too tall for the room at the wanted scale.
    #[allow(clippy::too_many_arguments)]
    fn sized_right(
        window: (u32, u32),
        scale: f64,
        character: u32,
        below: f64,
        chest: u32,
        limit: bool,
        bar_height: f64,
        alone: bool,
        right_w: f64,
        third: Option<(f64, u32)>,
    ) -> Self {
        // A panel is as tall as its taller content: the character's rows, or the right panel's. Alone, the character's
        // rows are none.
        let character = if alone { 0 } else { character };
        let left = TOP + SLOT * f64::from(character.div_ceil(COLUMNS));
        let other = left.max(below);
        let w = if alone { 2.0 * EDGE + right_w } else { 2.0 * EDGE + PANEL_W + GAP + right_w };
        let w = if third.is_some() { w + PANEL_W + GAP } else { w };
        let (width, height) = (f64::from(window.0), f64::from(window.1));
        let room = (height - bar_height).max(0.0);
        let bottom_of = |over: f64| third.map(|(content, trash)| logistics::bottom_for(content, other, trash, over));
        let grown = |bottom: Option<f64>| other.max(bottom.unwrap_or(0.0)) + BELOW;
        let h_at = |over: f64| TITLE + grown(bottom_of(over)) + EDGE;
        // The scale the window has by its width alone: only what is too tall at that scale is taken off the list.
        let wide = scale.min(width / w);
        let over = if wide > 0.0 { (h_at(0.0) - room / wide).max(0.0) } else { 0.0 };
        let third = third.map(|(content, trash)| Third {
            content,
            trash,
            other,
            over,
            bottom: logistics::bottom_for(content, other, trash, over),
        });
        let panel_h = grown(third.map(|t| t.bottom));
        let h = TITLE + panel_h + EDGE;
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
            alone,
            right_w,
            third,
        }
    }

    /// Whether the window has the right panel only, without the character's.
    pub fn alone(&self) -> bool {
        self.alone
    }

    /// The logistics panel, when the window has one.
    pub fn third(&self) -> Option<Third> {
        self.third
    }

    /// The width of panel `panel` (0 the character's, 1 the right panel's, 2 the logistics panel's).
    fn panel_w(&self, panel: u32) -> f64 {
        if panel == 2 || (panel == 0 && !self.alone) { PANEL_W } else { self.right_w }
    }

    /// A rectangle given in the logistics panel's coordinates (interface pixels from its top left), in window pixels.
    pub fn third_at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        self.at(self.panel_x(2) + x, TITLE + y, w, h)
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

    /// The left edge of panel `panel` (0 for the character's, 1 for the chest's). Alone, the chest's panel is the only
    /// one, at the left edge.
    fn panel_x(&self, panel: u32) -> f64 {
        let index = if self.alone { panel.saturating_sub(1) } else { panel };
        EDGE + f64::from(index) * (PANEL_W + GAP)
    }

    /// Panel `panel`'s rectangle (0 the character's, 1 the chest's).
    pub fn panel(&self, panel: u32) -> [f64; 4] {
        self.at(self.panel_x(panel), TITLE, self.panel_w(panel), self.panel_h)
    }

    /// The title, the entity's name: the character panel's left edge (the window's edge when alone), on the title line's
    /// middle.
    pub fn title(&self) -> [f64; 2] {
        self.point(self.panel_x(0), TITLE_MIDDLE)
    }

    /// The "Character" label: the character panel's inner left, on the line under its top.
    pub fn character_label(&self) -> [f64; 2] {
        self.point(self.panel_x(0) + INNER, TITLE + LINE)
    }

    /// The status lamp (16 by 16), its middle at (20, 18) of the chest panel.
    pub fn lamp(&self) -> [f64; 4] {
        self.at(self.panel_x(1) + LAMP_X - LAMP / 2.0, TITLE + LINE - LAMP / 2.0, LAMP, LAMP)
    }

    /// The status text's left edge, on the line under the chest panel's top, 32 in.
    pub fn status_text(&self) -> [f64; 2] {
        self.point(self.panel_x(1) + STATUS_X, TITLE + LINE)
    }

    /// The preview: 400 by 152 at (12, 36) of the chest panel.
    pub fn preview(&self) -> [f64; 4] {
        self.at(self.panel_x(1) + INNER, TITLE + TOP, PREVIEW_W, PREVIEW_H)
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
            Role::Chest => self.cell(self.panel_x(1) + INNER, TITLE + SLOTS_TOP, index),
            _ => self.cell(self.panel_x(0) + INNER, TITLE + TOP, index),
        }
    }

    /// A rectangle given in the right panel's coordinates (interface pixels from its top left, as the machine's rows
    /// are), in window pixels.
    pub fn right_at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        self.at(self.panel_x(1) + x, TITLE + y, w, h)
    }

    /// A point given in the right panel's coordinates, in window pixels.
    pub fn right_point(&self, x: f64, y: f64) -> [f64; 2] {
        self.point(self.panel_x(1) + x, TITLE + y)
    }

    /// The limit button: the cell after the chest's last slot, when the window has one.
    pub fn limit_button(&self) -> Option<[f64; 4]> {
        self.limit.then(|| self.cell(self.panel_x(1) + INNER, TITLE + SLOTS_TOP, self.chest))
    }

    /// The close button: its right edge at the chest panel's right, its middle on the title line's.
    pub fn close(&self) -> [f64; 4] {
        let right = self.panel_x(1) + self.panel_w(1);
        self.at(right - CLOSE, TITLE_MIDDLE - CLOSE / 2.0, CLOSE, CLOSE)
    }

    /// What the point is over: the close button, the limit button, a slot (the chest's, else the character's), else
    /// the window's frame. `chest` gives each chest slot's rectangle (None: no slot there), in order from the first.
    /// None outside the window.
    pub fn hit(&self, point: (f64, f64), chest: &[Option<[f64; 4]>]) -> Option<Hit> {
        if !inside(self.window(), point) {
            return None;
        }
        if inside(self.close(), point) {
            return Some(Hit::Close);
        }
        if self.limit_button().is_some_and(|rect| inside(rect, point)) {
            return Some(Hit::Limit);
        }
        if let Some(slot) = chest.iter().position(|rect| rect.is_some_and(|r| inside(r, point))) {
            return Some(Hit::Slot { role: Role::Chest, slot: slot as u32 + 1 });
        }
        if let Some(slot) = (1..=self.character).find(|slot| inside(self.slot(Role::Main, *slot), point)) {
            return Some(Hit::Slot { role: Role::Main, slot });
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
    /// Whether the open window's entity is a machine (set by the frame from each `gui` that opens or keeps the window),
    /// so that its closing is logged as a machine's, after the world has dropped the screen.
    pub machine: bool,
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

    /// When the open window's screen last sent a `gui` (None when no window is open).
    pub fn since(&self) -> Option<Instant> {
        self.open.map(|(_, at)| at)
    }

    /// Applies a `gui` for `unit` that arrived at `now`: `has_window` when its screen has a window (see
    /// [`has_window`]), `closed` when the bridge closed it. A window opens only on the screen a press waited for, within
    /// [`OPEN_WAIT`]; the open window takes its own screen's messages, and nothing else's.
    pub fn gui(&mut self, unit: u64, has_window: bool, closed: bool, now: Instant) -> Event {
        if let Some((open, _)) = self.open
            && open == unit
        {
            if closed || !has_window {
                self.open = None;
                return Event::Closed;
            }
            self.open = Some((unit, now));
            return Event::Kept;
        }
        match self.waiting {
            Some((waited, since))
                if waited == unit && !closed && has_window && now.duration_since(since) <= OPEN_WAIT =>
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

/// Whether an open screen has a window: a container with a chest, or an entity of a type with a machine window (`kind`
/// is its prototype's type, None when unknown).
pub fn has_window(screen: &GuiState, kind: Option<&str>) -> bool {
    chest_slots(screen).is_some() || kind.and_then(machine::Kind::of).is_some()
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

/// The zoom of the preview for an entity whose selection box is `size` tiles wide and high: 1 for one that fits (at most
/// 80% of the preview's width and height), else the zoom that makes it 80% of the preview's height or width, whichever
/// is the tighter. A 5 by 5 entity is drawn at 0.76.
pub fn preview_zoom(size: [f64; 2]) -> f64 {
    let [w, h] = size;
    (PREVIEW_FILL * PREVIEW_W / (w * TILE_PX)).min(PREVIEW_FILL * PREVIEW_H / (h * TILE_PX)).min(1.0)
}

/// An entity's selection box as its size in tiles (`[width, height]`): a box with no area counts as one tile.
pub fn selection_size(selection: [f32; 4]) -> [f64; 2] {
    let w = f64::from(selection[2] - selection[0]);
    let h = f64::from(selection[3] - selection[1]);
    [if w > 0.0 { w } else { 1.0 }, if h > 0.0 { h } else { 1.0 }]
}

/// What the chest window was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    /// The vehicle's logistics, its panel's geometry and the joined index of each trash slot, when the window has a panel.
    logistics: Option<(Logistics, logistics::Geometry, Vec<u32>)>,
    /// The preview's zoom (see [`preview_zoom`]): the picture and the floor are drawn at it.
    zoom: f64,
    hit: Option<Hit>,
    stack: Option<HandStack>,
    main: Vec<Slot>,
    filters: Vec<(u32, ItemId)>,
    chest: Vec<Slot>,
    status: String,
    bar: Option<u32>,
    aim: Aim,
    name: String,
    title: String,
    picture: bool,
    /// The filter slot whose item picker is open (see `View::picking`).
    picking: Option<u32>,
    /// The request slot whose "Set request" is open (see `View::logistics_editing`).
    logistics_editing: Option<(u32, u32)>,
    /// The settings part a left press is held on (see `View::pressed`).
    pressed: Option<Part>,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
    /// The machine's rows, with its bars' fill rounded to whole pixels (so that a bar drawn moves the drawing only
    /// when its width changes).
    machine: Option<Machine>,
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
    pub filters: &'a [(u32, ItemId)],
    pub hand: &'a Hand,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
    /// The open screen's chest slots, its status (None: normal) and its limit (`bar`; None: no limit button).
    pub chest: &'a [Slot],
    pub status: Option<&'a str>,
    pub bar: Option<u32>,
    /// The entity's prototype name (empty when unknown), its selection box's size in tiles (see [`selection_size`]), and
    /// its picture's layers once they are read.
    pub name: &'a str,
    pub size: [f64; 2],
    pub picture: Option<&'a [PictureLayer]>,
    /// The words the title and the status are shown in.
    pub words: &'a Words,
    /// The game's qualities, for the logistics panel's counts.
    pub qualities: &'a [QualityInfo],
    pub aim: Aim,
    /// The machine's rows, for a machine's screen (its `chest` slots are then its joined list, see `parts`); None for a
    /// chest.
    pub machine: Option<&'a Machine>,
    /// The screen's joined slot list's places (`chest` is that list).
    pub parts: &'a Parts,
    /// The filter slot whose item picker is open, if any (the picker's own window is drawn by its module).
    pub picking: Option<u32>,
    /// The settings part a left press is held on (a tank's flush button or system row, drawn clicked while the mouse is
    /// on it), if any.
    pub pressed: Option<Part>,
    /// The vehicle's logistics (its panel is drawn when given) and the scroll of its list.
    pub logistics: Option<&'a Logistics>,
    pub logistics_scroll: f64,
    /// The section and slot whose "Set request" dialog is open, if any (see `logistics::View::editing`).
    pub logistics_editing: Option<(u32, u32)>,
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
        let geometry = Geometry::with_logistics(
            view.window,
            view.scale,
            view.main.len() as u32,
            view.bar_height,
            view.machine,
            view.parts,
            view.chest.len() as u32,
            view.bar.is_some(),
            view.logistics.map(|l| (l, view.logistics_scroll)),
        );
        let layout = geometry.layout;
        let logistics = view
            .logistics
            .zip(geometry.logistics.clone())
            .map(|(state, panel)| (state.clone(), panel, geometry.trash_joined.clone()));
        let key = Key {
            layout,
            logistics,
            zoom: preview_zoom(view.size),
            hit: view.cursor.and_then(|p| geometry.hit(p)),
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
            picking: view.picking,
            logistics_editing: view.logistics_editing,
            pressed: view.pressed,
            arrivals: ui.arrivals,
            machine: view.machine.map(|m| quantised(m, layout.scale())),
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

/// A machine's fluid cell as the window hits it: its index in the machine's cells, its name and its rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct FluidCell {
    pub cell: usize,
    pub name: String,
    pub rect: [f64; 4],
}

/// A chest window's layout, and where its chest slots are in window pixels: a chest's grid, or a machine's cells in
/// the order of its joined list (None where a place has no cell).
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub layout: Layout,
    pub rects: Vec<Option<[f64; 4]>>,
    /// The change-recipe button's rectangle, when the machine's recipe line has one.
    pub recipe: Option<[f64; 4]>,
    /// A machine's fluid cells (none for a chest).
    pub fluids: Vec<FluidCell>,
    /// An inserter's or a splitter's settings parts, with their rectangles (window pixels).
    pub settings: Vec<(Part, [f64; 4])>,
    /// A vehicle's equipment button's rectangle (window pixels), when it has one.
    pub equipment: Option<[f64; 4]>,
    /// A vehicle's logistics panel, when the window has one (its rectangles are in its own coordinates).
    pub logistics: Option<logistics::Geometry>,
    /// The joined index (1-based) of each trash slot of the logistics panel, from the first.
    pub trash_joined: Vec<u32>,
}

impl Geometry {
    /// The geometry of the window with `character` main slots and `chest` slots of a screen, in a window of `window`
    /// pixels at scale `scale` above a bar `bar_height` high. A machine's rows (`machine`) set the right panel's height
    /// and its cells are the chest's slots; without one the chest's grid is, with the limit button when `limit`.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: (u32, u32),
        scale: f64,
        character: u32,
        bar_height: f64,
        machine: Option<&Machine>,
        parts: &Parts,
        chest: u32,
        limit: bool,
    ) -> Self {
        Self::with_logistics(window, scale, character, bar_height, machine, parts, chest, limit, None)
    }

    /// As [`Geometry::new`], with the logistics panel when `logistics` gives a vehicle's logistics and the scroll of its
    /// list. Its trash slots are the screen's places of role `VehicleTrash`, which are the chest's slots after the
    /// trunk's; the trunk's and the rest keep their places.
    #[allow(clippy::too_many_arguments)]
    pub fn with_logistics(
        window: (u32, u32),
        scale: f64,
        character: u32,
        bar_height: f64,
        machine: Option<&Machine>,
        parts: &Parts,
        chest: u32,
        limit: bool,
        logistics: Option<(&Logistics, f64)>,
    ) -> Self {
        let trash = (1..=chest).filter(|i| matches!(parts.place(*i), Some((Role::VehicleTrash, _)))).count() as u32;
        let content = logistics.map(|(l, _)| logistics::content_height(&l.sections));
        let layout = match (machine, content) {
            (Some(m), None) => Layout::sized(window, scale, character, m.bottom, 0, false, bar_height, m.alone),
            (Some(m), Some(c)) => {
                Layout::with_logistics(window, scale, character, m.bottom, 0, false, bar_height, m.alone, c, trash)
            }
            (None, None) => Layout::new(window, scale, character, chest, limit, bar_height),
            (None, Some(c)) => {
                let below = chest_below(chest, limit);
                Layout::with_logistics(window, scale, character, below, chest, limit, bar_height, false, c, trash)
            }
        };
        let panel = logistics
            .zip(layout.third())
            .map(|((l, scroll), t)| logistics::Geometry::new(&l.sections, trash, t.other, t.over, scroll));
        let trash_joined = (1..=trash)
            .map(|n| (1..=chest).find(|i| parts.place(*i) == Some((Role::VehicleTrash, n))).unwrap_or(0))
            .collect();
        let rects = (1..=chest)
            .map(|index| {
                if let (Some(panel), Some((Role::VehicleTrash, n))) = (&panel, parts.place(index)) {
                    let [x, y, w, h] = panel.trash_cell(n);
                    return Some(layout.third_at(x, y, w, h));
                }
                match machine {
                    None => Some(layout.slot(Role::Chest, index)),
                    Some(m) => {
                        let (role, slot) = parts.place(index)?;
                        let cell = m.cells.iter().find(|c| c.slot == Some((role, slot)))?;
                        let [x, y, w, h] = cell.rect;
                        Some(layout.right_at(x, y, w, h))
                    }
                }
            })
            .collect();
        let recipe = machine
            .and_then(|m| m.recipe.as_ref())
            .filter(|line| line.button)
            .map(|line| layout.right_at(machine::BUTTON_X, line.top, machine::CELL, machine::CELL));
        let fluids = machine.map_or_else(Vec::new, |m| {
            m.cells
                .iter()
                .enumerate()
                .filter_map(|(cell, c)| {
                    let (name, _) = c.fluid.as_ref()?;
                    let [x, y, w, h] = c.rect;
                    Some(FluidCell { cell, name: name.clone(), rect: layout.right_at(x, y, w, h) })
                })
                .collect()
        });
        let settings = machine.and_then(|m| m.settings.as_ref()).map_or_else(Vec::new, |s| {
            s.parts().into_iter().map(|(part, [x, y, w, h])| (part, layout.right_at(x, y, w, h))).collect()
        });
        let equipment = machine.and_then(|m| m.grid_button).map(|[x, y, w, h]| layout.right_at(x, y, w, h));
        Self { layout, rects, recipe, fluids, settings, equipment, logistics: panel, trash_joined }
    }

    /// The window pixels' point in the right panel's coordinates (interface pixels from its top left): the inverse of
    /// [`Layout::right_at`]. Zero when the window has no scale.
    pub fn panel_point(&self, point: (f64, f64)) -> [f64; 2] {
        let l = &self.layout;
        if l.scale <= 0.0 {
            return [0.0, 0.0];
        }
        [(point.0 - l.x0) / l.scale - l.panel_x(1), (point.1 - l.y0) / l.scale - TITLE]
    }

    /// The rectangle of a vehicle's logistics trash slot `n` (1-based), in window pixels, when the window has its panel.
    pub fn trash_rect(&self, n: u32) -> Option<[f64; 4]> {
        let joined = *self.trash_joined.get((n as usize).checked_sub(1)?)?;
        self.rects.get((joined as usize).checked_sub(1)?).copied().flatten()
    }

    /// The window pixels' point in the logistics panel's coordinates (interface pixels from its top left). Zero when the
    /// window has no scale.
    pub fn third_point(&self, point: (f64, f64)) -> [f64; 2] {
        let l = &self.layout;
        if l.scale <= 0.0 {
            return [0.0, 0.0];
        }
        [(point.0 - l.x0) / l.scale - l.panel_x(2), (point.1 - l.y0) / l.scale - TITLE]
    }

    /// A settings part's rectangle in window pixels, when the window has it.
    pub fn setting(&self, part: Part) -> Option<[f64; 4]> {
        self.settings.iter().find(|(p, _)| *p == part).map(|(_, rect)| *rect)
    }

    /// What the point is over (see [`Layout::hit`]), the recipe button first, then a fluid's cell (the window's own
    /// hit where there is none).
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        if let Some(panel) = &self.logistics {
            let [x, y] = self.third_point(point);
            if let Some(hit) = panel.hit((x, y)) {
                return Some(match hit {
                    logistics::Hit::Trash(n) => {
                        Hit::Slot { role: Role::Chest, slot: self.trash_joined[n as usize - 1] }
                    }
                    other => Hit::Logistics(other),
                });
            }
        }
        if self.recipe.is_some_and(|rect| inside(rect, point)) {
            return Some(Hit::Recipe);
        }
        if self.equipment.is_some_and(|rect| inside(rect, point)) {
            return Some(Hit::Equipment);
        }
        match self.layout.hit(point, &self.rects) {
            Some(Hit::Window) => {
                if let Some((part, _)) = self.settings.iter().find(|(_, rect)| inside(*rect, point)) {
                    return Some(Hit::Setting(*part));
                }
                Some(self.fluids.iter().find(|f| inside(f.rect, point)).map_or(Hit::Window, |f| Hit::Fluid(f.cell)))
            }
            hit => hit,
        }
    }

    /// The limit button's rectangle, when the window has one (a machine's never has).
    pub fn limit_button(&self) -> Option<[f64; 4]> {
        self.layout.limit_button()
    }

    /// The rectangle of slot `slot` (1-based) of `role`: a chest slot's from [`Geometry::rects`], else the character's.
    pub fn slot(&self, role: Role, slot: u32) -> Option<[f64; 4]> {
        match role {
            Role::Chest => self.rects.get((slot as usize).checked_sub(1)?).copied().flatten(),
            Role::Main => (!self.layout.alone()).then(|| self.layout.slot(Role::Main, slot)),
            // The machine's own places are the window's chest cells (see `Parts`); a role the window has no place for
            // is None, not the character's slot.
            Role::Trash
            | Role::VehicleTrash
            | Role::Input
            | Role::Output
            | Role::Fuel
            | Role::Burnt
            | Role::Modules
            | Role::TurretAmmo
            | Role::CarAmmo
            | Role::Trunk => None,
        }
    }
}

/// The machine with its bars' fill rounded to whole pixels at layout scale `s`.
fn quantised(machine: &Machine, s: f64) -> Machine {
    let mut m = machine.clone();
    for bar in &mut m.bars {
        let width = bar.rect[2] * s;
        if width > 0.0 {
            bar.fill = (bar.fill * width).round() / width;
        }
    }
    m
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
    // Alone, the chest's panel is the window's only one.
    let mut panels: Vec<[f64; 4]> =
        if layout.alone() { vec![layout.panel(1)] } else { vec![layout.panel(0), layout.panel(1)] };
    if layout.third().is_some() {
        panels.push(layout.panel(2));
    }
    inventory::frame(ui, out, gui, layout.window(), &panels, s);
    if let Some((state, panel, joined)) = &key.logistics {
        // The trunk's items (for the red slots) and the trash slots' items, from the joined list.
        let item = |i: usize| view.chest.get(i.checked_sub(1)?).cloned().flatten();
        let trunk: Vec<Slot> = (1..=view.chest.len())
            .filter(|i| matches!(view.parts.place(*i as u32), Some((Role::Trunk, _))))
            .map(item)
            .collect();
        let trash: Vec<Slot> = joined.iter().map(|i| item(*i as usize)).collect();
        let hit = match key.hit {
            Some(Hit::Logistics(h)) => Some(h),
            Some(Hit::Slot { role: Role::Chest, slot }) => {
                joined.iter().position(|j| *j == slot).map(|n| logistics::Hit::Trash(n as u32 + 1))
            }
            _ => None,
        };
        let state = logistics::View {
            logistics: state,
            trunk: &trunk,
            trash: &trash,
            qualities: view.qualities,
            hit,
            editing: view.logistics_editing,
            words: view.words,
        };
        logistics::draw(ui, renderer, gui, &state, panel, &|r| layout.third_at(r[0], r[1], r[2], r[3]), s, out);
    }
    if let Some(font) = gui.fonts.get("heading-1") {
        inventory::label(ui, renderer, out, font, layout.title(), &key.title, TITLE_COLOUR, s);
    }
    if let Some(font) = gui.fonts.get("default") {
        if !layout.alone() {
            let text = view.words.ui("gui", "character");
            inventory::label(ui, renderer, out, font, layout.character_label(), text, WHITE, s);
        }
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
    for (i, item) in view.main.iter().enumerate().filter(|_| !layout.alone()) {
        let slot = i as u32 + 1;
        let filter = view.filters.iter().find(|(f, _)| *f == slot).map(|(_, item)| item);
        let hovered = key.hit == Some(Hit::Slot { role: Role::Main, slot });
        let held = shown(key.stack, Role::Main, slot, count_of(item));
        let look = inventory::character_look(gui, filter.is_some(), hovered, held.selected);
        let rect = layout.slot(Role::Main, slot);
        let cell = SlotDraw { role: Role::Main, rect, look, hovered, item, filter, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, cell);
    }
    if let Some(machine) = view.machine {
        draw_machine(ui, renderer, gui, view, key, machine, layout, out);
    }
    for (i, item) in view.chest.iter().enumerate().filter(|_| view.machine.is_none()) {
        let slot = i as u32 + 1;
        let hovered = key.hit == Some(Hit::Slot { role: Role::Chest, slot });
        let held = shown(key.stack, Role::Chest, slot, count_of(item));
        let look = chest_look(gui, over_limit(slot, key.bar, key.aim), hovered, held.selected);
        let rect = layout.slot(Role::Chest, slot);
        let cell = SlotDraw { role: Role::Chest, rect, look, hovered, item, filter: None, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, cell);
    }
    if let Some(rect) = layout.limit_button().filter(|_| view.machine.is_none()) {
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
    // The floor's squares and the picture are drawn at the preview's zoom (an entity too big for it is drawn smaller).
    let zoomed = s * key.zoom;
    if let Some(white) = ui.white(renderer) {
        for square in floor(preview, zoomed) {
            Ui::fill(out, square.rect, white, grey(square.grey));
        }
    }
    if let Some(layers) = view.picture {
        ui.picture(out, layers, [preview[0] + preview[2] / 2.0, preview[1] + preview[3] / 2.0], zoomed);
    }
    if let Some(picture) = gui.sprites.get(lamp_picture(&key.status)) {
        inventory::centred(ui, out, &inventory::fit(picture, LAMP), layout.lamp(), s, 1.0);
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// The bar style of a bar kind (`progressbar_style` by its prototype's name).
fn bar_style(gui: &GuiDb, kind: BarKind) -> Option<&BarStyle> {
    let name = match kind {
        BarKind::Production => "production_progressbar",
        BarKind::Bonus => "bonus_progressbar",
        BarKind::Burning => "burning_progressbar",
        BarKind::Research => "progressbar",
        BarKind::Heat => "heat_progressbar",
    };
    gui.bars.get(name)
}

/// The look of a machine's cell: red or yellow for a tone, else the character's slot look.
fn machine_look(gui: &GuiDb, tone: Tone, hovered: bool, selected: bool) -> Option<&Look> {
    let name = match tone {
        Tone::Normal => return inventory::character_look(gui, false, hovered, selected),
        Tone::Red => "red_slot_button",
        Tone::Yellow => "yellow_slot_button",
    };
    let style = gui.buttons.get(name)?;
    Some(if hovered { &style.hovered } else { &style.normal })
}

/// The machine's rows under the preview: the dividers, the recipe line and its button, the lab's box, the drill's mined
/// thing, the bars (with their percents), and each cell with what it holds, its tone, its pie and the faint picture of
/// what it is for. The hovered cell's glow comes last.
#[allow(clippy::too_many_arguments)]
fn draw_machine(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    key: &Key,
    machine: &Machine,
    layout: &Layout,
    out: &mut Vec<UiQuad>,
) {
    let s = layout.scale();
    let white = ui.white(renderer);
    // What each cell holds, kept for the whole drawing (the glow of a slot borrows its item).
    let items: Vec<Slot> = machine
        .cells
        .iter()
        .map(|cell| {
            let index = cell.slot.and_then(|(role, slot)| view.parts.index(role, slot));
            index.and_then(|i| view.chest.get(i as usize - 1)).cloned().flatten()
        })
        .collect();
    let mut glow = None;
    let (left, right) = (machine::LEFT, machine::RIGHT);
    if let Some(white) = white {
        for top in &machine.dividers {
            Ui::fill(out, layout.right_at(left, top + 1.0, right - left, 1.0), white, grey(21.0));
            Ui::fill(out, layout.right_at(left, top + 2.0, right - left, 1.0), white, grey(88.0));
        }
    }
    if let Some(settings) = &machine.settings {
        let hovered = match key.hit {
            Some(Hit::Setting(part)) => Some(part),
            _ => None,
        };
        let shown = settings::SettingsView { hovered, pressed: key.pressed, picking: key.picking, name: view.name };
        settings::draw_settings(ui, renderer, gui, view.words, settings, layout, shown, out, &mut glow);
    }
    let font_default = gui.fonts.get("default");
    if let Some(line) = &machine.recipe {
        let middle = line.top + line.height / 2.0;
        match &line.name {
            Some(name) => {
                if let Some(layers) = gui.recipe_icons.get(name) {
                    let at = layout.right_point(machine::ICON_X, line.top + (line.height - machine::ICON) / 2.0);
                    ui.icon(out, layers, at, s, 1.0);
                }
                if let Some(font) = gui.fonts.get("default-semibold") {
                    let at = layout.right_point(machine::NAME_X, middle);
                    inventory::label(ui, renderer, out, font, at, view.words.recipe(name), WHITE, s);
                }
            }
            None => {
                if let Some(font) = font_default {
                    let text = view.words.ui("gui-assembling-machine", "no-recipe-set");
                    inventory::label(
                        ui,
                        renderer,
                        out,
                        font,
                        layout.right_point(machine::ICON_X, middle),
                        text,
                        WHITE,
                        s,
                    );
                }
            }
        }
        if line.button {
            let rect = layout.right_at(machine::BUTTON_X, line.top, machine::CELL, machine::CELL);
            let hovered = key.hit == Some(Hit::Recipe);
            if let Some(style) = gui.buttons.get("slot_sized_button") {
                let look = if hovered { &style.hovered } else { &style.normal };
                ui.slot_look(out, &mut glow, look, rect, s, hovered);
            }
            if let Some(picture) = gui.sprites.get("change_recipe") {
                inventory::centred(ui, out, &inventory::fit(picture, machine::ICON), rect, s, 1.0);
            }
        }
    }
    // A vehicle's equipment button: its grid picture, black, on the button's normal or hovered look.
    if let Some(r) = machine.grid_button {
        let rect = layout.right_at(r[0], r[1], r[2], r[3]);
        let hovered = key.hit == Some(Hit::Equipment);
        if let Some(style) = gui.buttons.get("button") {
            let look = if hovered { &style.hovered } else { &style.normal };
            ui.slot_look(out, &mut glow, look, rect, s, hovered);
        }
        if let Some(picture) = gui.sprites.get("equipment_grid") {
            let mut picture = inventory::fit(picture, EQUIPMENT_PICTURE);
            picture.tint = BLACK;
            inventory::centred(ui, out, &picture, rect, s, 1.0);
        }
    }
    if let Some(research) = &machine.research {
        let top = research.top;
        if let Some(style) = gui.buttons.get("lab_research_info_button") {
            ui.look(out, &style.normal, layout.right_at(left, top, machine::BOX_W, machine::BOX_H), s);
        }
        let name = research.name.as_deref();
        if let Some(tech) = name.and_then(|n| gui.technologies.get(n)) {
            let (x, y) = machine::BOX_ICON;
            let at = layout.right_point(x - machine::ICON / 2.0, top + y - machine::ICON / 2.0);
            ui.icon(out, &tech.icon, at, s, 1.0);
        }
        let title = match name {
            Some(name) => view.words.technology(name),
            None => view.words.ui("entity-status", "no-research-in-progress"),
        };
        if let Some(font) = gui.fonts.get("default-bold") {
            let (x, y) = machine::BOX_NAME;
            inventory::label(ui, renderer, out, font, layout.right_point(x, top + y), title, WHITE, s);
        }
        if let Some(font) = font_default {
            let text = format!("{}%", research.percent);
            let (x, y) = machine::BOX_PERCENT;
            let width = ui.text_width(font, font.size * s as f32, &text) as f64;
            let at = layout.right_point(x, top + y);
            inventory::label(ui, renderer, out, font, [at[0] - width / 2.0, at[1]], &text, WHITE, s);
        }
    }
    if let Some(mined) = &machine.mined {
        let row = if machine.bars.iter().any(|b| b.kind == BarKind::Bonus) { 36.0 } else { 24.0 };
        match mined {
            machine::Mined::Resource(name) => {
                if let Some(layers) = gui.resource_icons.get(name) {
                    let at = layout.right_point(machine::MINED_X, machine::TOP + (row - machine::ICON) / 2.0);
                    ui.icon(out, layers, at, s, 1.0);
                }
            }
            // The fluid's rate is written as a slot's count is: in the count font, at the icon's corner.
            machine::Mined::Fluid(text) => {
                let at = layout.right_point(machine::MINED_X, machine::TOP + (row - machine::ICON) / 2.0);
                count_text(ui, renderer, gui, out, at, s, text);
            }
        }
    }
    for bar in &machine.bars {
        let rect = layout.right_at(bar.rect[0], bar.rect[1], bar.rect[2], bar.rect[3]);
        let style = bar_style(gui, bar.kind);
        if let Some(style) = style {
            ui.look(out, &style.background, rect, s);
            if let Some(fill) = bar_fill(rect, bar.fill) {
                ui.look_tinted(out, &style.bar, fill, s, style.colour);
            }
        }
        if let (Some(percent), Some(font), Some(style)) = (bar.percent, font_default, style)
            && bar.kind == BarKind::Production
        {
            let text = format!("{percent}%");
            let width = ui.text_width(font, font.size * s as f32, &text) as f64;
            let right = rect[0] + rect[2] - 8.0 * s;
            let filled = rect[2] * bar.fill.clamp(0.0, 1.0);
            let colour = if rect[0] + filled >= right { style.filled_font_colour } else { WHITE };
            let at = [right - width, rect[1] + rect[3] / 2.0];
            inventory::label(ui, renderer, out, font, at, &text, colour, s);
        }
        // A heat bar's temperature is written as a production bar's percent is, in white.
        if let (BarKind::Heat, Some(tc), Some(font)) = (bar.kind, machine.temperature, font_default) {
            let text = machine::temperature_text(
                view.words.ui("description", "temperature"),
                view.words.ui("", "si-unit-degree-celsius"),
                tc,
            );
            let width = ui.text_width(font, font.size * s as f32, &text) as f64;
            let right = rect[0] + rect[2] - 8.0 * s;
            let at = [right - width, rect[1] + rect[3] / 2.0];
            inventory::label(ui, renderer, out, font, at, &text, WHITE, s);
        }
    }
    for gun in &machine.guns {
        if let Some(layers) = gui.icons.get(&gun.item) {
            ui.icon(out, layers, layout.right_point(gun.rect[0], gun.rect[1]), s, 1.0);
        }
    }
    if let (Some(y), Some(font)) = (machine.trunk_label, font_default) {
        let text = view.words.ui("gui-car", "trunk");
        inventory::label(ui, renderer, out, font, layout.right_point(left, y), text, WHITE, s);
    }
    for (position, (cell, item)) in machine.cells.iter().zip(&items).enumerate() {
        let rect = layout.right_at(cell.rect[0], cell.rect[1], cell.rect[2], cell.rect[3]);
        let index = cell.slot.and_then(|(role, slot)| view.parts.index(role, slot));
        let have = match (&cell.fluid, item) {
            (Some((_, amount)), _) => *amount,
            (None, Some((_, n))) => *n,
            (None, None) => 0,
        };
        // A fluid's cell has no slot: it is hovered as its own hit.
        let hovered = match index {
            Some(i) => key.hit == Some(Hit::Slot { role: Role::Chest, slot: i }),
            None => cell.fluid.is_some() && key.hit == Some(Hit::Fluid(position)),
        };
        let tone = machine::tone(cell, have, Some(key.status.as_str()));
        let held = shown(key.stack, Role::Chest, index.unwrap_or(0), count_of(item));
        let look = machine_look(gui, tone, hovered, held.selected);
        let draw_cell = SlotDraw { role: Role::Chest, rect, look, hovered, item, filter: None, held };
        inventory::slot_cell(ui, renderer, out, gui, &mut glow, s, draw_cell);
        if let Some((name, amount)) = &cell.fluid
            && let Some(layers) = gui.fluid_icons.get(name)
        {
            ui.item_in_slot(renderer, out, gui, name, layers, rect, s, *amount, None);
        }
        if let (None, None, Some(want)) = (&cell.fluid, item, &cell.want) {
            let icons = if want.fluid { gui.fluid_icons.get(&want.name) } else { gui.icons.get(&want.name) };
            if let Some(layers) = icons {
                ui.item_in_slot(renderer, out, gui, &want.name, layers, rect, s, 0, None);
            }
        }
        if item.is_none() && cell.fluid.is_none() && cell.want.is_none() {
            let picture = match cell.class {
                Class::Module => gui.sprites.get("empty_module_slot"),
                Class::Fuel => gui.empty_fuel.as_ref(),
                Class::Ammo => gui.sprites.get("empty_ammo_slot"),
                _ => None,
            };
            if let Some(picture) = picture {
                inventory::centred(ui, out, &inventory::fit(picture, ICON), rect, s, EMPTY_ALPHA);
            }
        }
        if let (Some(left), Some(white)) = (cell.pie, white)
            && let Some(tint) = gui.buttons.get("inventory_slot").and_then(|style| style.pie)
        {
            for strip in craft_queue::pie(rect, left) {
                Ui::fill(out, strip, white, tint);
            }
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// The picture of an empty module or fuel slot is drawn at this opacity (measured).
pub(crate) const EMPTY_ALPHA: f32 = 0.25;

#[cfg(test)]
mod tests {
    use unleashed_protocol::ItemId;

    use super::*;

    #[test]
    fn an_equipment_window_has_the_character_panel_and_a_right_panel_of_its_own_width() {
        let l = Layout::equipment((1856, 1016), 1.0, 80, 300.0, 264.0, 0.0);
        assert_eq!(l.panel(0)[2], PANEL_W, "the character's panel is the usual width");
        assert_eq!(l.panel(1)[2], 264.0, "the right panel takes the grid's width");
        assert_eq!(l.window()[2], 2.0 * EDGE + PANEL_W + GAP + 264.0);
        let alone = Layout::sized_right((1856, 1016), 1.0, 0, 300.0, 0, false, 0.0, true, 264.0, None);
        assert_eq!(alone.window()[2], 2.0 * EDGE + 264.0, "alone, the right panel is the window's width");
    }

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
    /// The chest's grid of `n` slots in window pixels, as a chest window gives it.
    fn grid(l: &Layout, n: u32) -> Vec<Option<[f64; 4]>> {
        (1..=n).map(|slot| Some(l.slot(Role::Chest, slot))).collect()
    }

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
        assert_eq!(l.hit(centre(l.slot(Role::Main, 7)), &[]), Some(Hit::Slot { role: Role::Main, slot: 7 }));
        let rects = grid(&l, 48);
        assert_eq!(l.hit(centre(l.slot(Role::Chest, 48)), &rects), Some(Hit::Slot { role: Role::Chest, slot: 48 }));
        assert_eq!(l.hit(centre(l.limit_button().unwrap()), &[]), Some(Hit::Limit));
        assert_eq!(l.hit(centre(l.close()), &[]), Some(Hit::Close));
        assert_eq!(l.hit(centre(l.preview()), &[]), Some(Hit::Window), "the preview is the window's");
        assert_eq!(l.hit((0.0, 0.0), &[]), None, "outside the window");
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
    fn a_big_entity_is_zoomed_out_to_four_fifths_of_the_preview_and_a_small_one_is_not() {
        assert!((preview_zoom([5.0, 5.0]) - 0.76).abs() < 0.001, "5 by 5 is 0.8 of the 152 height");
        assert_eq!(preview_zoom([3.0, 3.0]), 1.0, "3 by 3 and below are not zoomed");
        assert!((preview_zoom([9.0, 9.0]) - 0.4222).abs() < 0.001);
        assert_eq!(preview_zoom([1.0, 1.0]), 1.0);
        assert_eq!(selection_size([-0.7, -1.0, 0.7, 1.0]).map(|v| (v * 10.0).round()), [14.0, 20.0]);
        assert_eq!(selection_size([0.0; 4]), [1.0, 1.0], "an empty box is one tile");
    }

    #[test]
    fn a_zoomed_floor_still_covers_the_preview() {
        let preview = [460.0, 76.0, 400.0, 152.0];
        let zoom = preview_zoom([5.0, 5.0]);
        let area: f64 = floor(preview, zoom).iter().map(|s| s.rect[2] * s.rect[3]).sum();
        assert!((area - 400.0 * 152.0).abs() < 1e-6, "the smaller squares still tile the preview");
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
            slots: vec![("trash".into(), vec![]), ("chest".into(), vec![Some((ItemId::normal("stone"), 3)), None])],
            bar: None,
            ..Default::default()
        };
        assert_eq!(chest_slots(&screen), Some(&[Some((ItemId::normal("stone"), 3)), None][..]));
        let none = GuiState { slots: vec![("trash".into(), vec![])], ..screen };
        assert_eq!(chest_slots(&none), None);
    }

    #[test]
    fn a_machine_with_no_slot_at_all_still_has_its_window() {
        let crafter = GuiState { kind: "crafter".into(), ..Default::default() };
        assert!(has_window(&crafter, Some("assembling-machine")), "a crafter with no slots has a window");
        assert!(!has_window(&crafter, Some("container")), "a type with no window");
        assert!(!has_window(&crafter, None), "an unknown type");
        let chest = GuiState { slots: vec![("chest".into(), vec![])], ..Default::default() };
        assert!(has_window(&chest, None), "a container with a chest role");
    }

    #[test]
    fn a_machine_s_cells_are_its_chest_rectangles_and_its_height_the_right_panel() {
        let machine = Machine::new(
            &GuiState {
                craft: Some(unleashed_protocol::Craft {
                    ingredients: vec![unleashed_protocol::Part {
                        fluid: false,
                        name: "iron-plate".into(),
                        amount: 1.0,
                    }],
                    products: Vec::new(),
                    seconds: 1.0,
                }),
                slots: vec![("input".into(), vec![None])],
                ..Default::default()
            },
            machine::Kind::Crafter,
            0.0,
            None,
            &[],
            None,
            &crate::settings::Widths::default(),
        );
        let parts = Parts::of(&GuiState { slots: vec![("input".into(), vec![None])], ..Default::default() });
        let geometry = Geometry::new((1856, 1016), 1.0, 90, 96.0, Some(&machine), &parts, 1, false);
        assert_eq!(geometry.rects.len(), 1);
        assert_eq!(geometry.slot(Role::Input, 1), None, "a machine's place is not a window role");
        assert!(geometry.slot(Role::Main, 1).is_some(), "the character's slots are still there");
        let input = geometry.rects[0].expect("the input slot has a cell");
        let panel = geometry.layout.panel(1);
        assert_eq!(input[0], panel[0] + 12.0 * geometry.layout.scale(), "the cell starts at x 12 of the right panel");
        assert_eq!(geometry.hit((input[0] + 2.0, input[1] + 2.0)), Some(Hit::Slot { role: Role::Chest, slot: 1 }));
        assert_eq!(geometry.slot(Role::Chest, 1), Some(input));
        assert_eq!(geometry.slot(Role::Chest, 2), None, "no such place");
        // A crafter's recipe line has its button, which is the window's own hit.
        let button = geometry.recipe.expect("the recipe line has its button");
        assert_eq!(geometry.hit(centre(button)), Some(Hit::Recipe));
        assert_eq!(button[0], panel[0] + 372.0 * geometry.layout.scale(), "the button at x 372 of the right panel");
        let plain = Geometry::new((1856, 1016), 1.0, 90, 96.0, None, &Parts::default(), 0, false);
        assert!(plain.rects.is_empty());
    }

    #[test]
    fn a_fluid_cell_is_its_own_hit_and_not_the_window() {
        let fluid = unleashed_protocol::Part { fluid: true, name: "water".into(), amount: 1.0 };
        let crafter = GuiState {
            craft: Some(unleashed_protocol::Craft { ingredients: vec![fluid], products: Vec::new(), seconds: 1.0 }),
            ..Default::default()
        };
        let machine =
            Machine::new(&crafter, machine::Kind::Crafter, 0.0, None, &[], None, &crate::settings::Widths::default());
        let geometry = Geometry::new((1856, 1016), 1.0, 90, 96.0, Some(&machine), &Parts::default(), 0, false);
        assert_eq!(geometry.fluids.len(), 1);
        assert_eq!(geometry.fluids[0].name, "water");
        assert_eq!(geometry.fluids[0].cell, 0, "the machine's first cell");
        let rect = geometry.fluids[0].rect;
        assert_eq!(geometry.hit(centre(rect)), Some(Hit::Fluid(0)), "the fluid's cell is its own hit");
        let frame = geometry.layout.window();
        assert_eq!(geometry.hit((frame[0] + 2.0, frame[1] + 2.0)), Some(Hit::Window), "the frame is the window's");
    }

    #[test]
    fn a_bar_is_redrawn_only_when_its_width_in_pixels_changes() {
        let mut machine = Machine::new(
            &GuiState { progress: Some(500), ..Default::default() },
            machine::Kind::Drill,
            0.0,
            None,
            &[],
            None,
            &crate::settings::Widths::default(),
        );
        let before = quantised(&machine, 1.0);
        machine.bars[0].fill = 0.5004;
        assert_eq!(quantised(&machine, 1.0), before, "a sub-pixel move keeps the drawing");
        machine.bars[0].fill = 0.6;
        assert_ne!(quantised(&machine, 1.0), before, "a whole pixel moves it");
    }

    #[test]
    fn a_bar_s_fill_is_its_left_part_and_nothing_under_a_pixel() {
        let bar = [10.0, 20.0, 200.0, 24.0];
        assert_eq!(bar_fill(bar, 0.0), None, "an empty bar has no fill");
        assert_eq!(bar_fill(bar, 0.004), None, "less than a pixel is nothing");
        assert_eq!(bar_fill(bar, 0.5), Some([10.0, 20.0, 100.0, 24.0]), "half the width, from the left");
        assert_eq!(bar_fill(bar, 2.0), Some(bar), "a full bar is the whole bar");
    }

    #[test]
    fn a_vehicle_s_logistics_panel_is_a_third_panel_right_of_the_chest_s_and_widens_the_window() {
        let plain = Layout::sized((1856, 1016), 1.0, 0, 220.0, 0, false, 0.0, false);
        assert!(plain.third().is_none(), "without a logistics panel, nothing changes");
        // Content 40 with no trash, the other panels' bottom 220: the list is 220 - 188 + 80 = 112, the panel 220.
        let l = Layout::with_logistics((1856, 1016), 1.0, 0, 220.0, 0, false, 0.0, false, 40.0, 0);
        assert_eq!(l.third().map(|t| t.bottom), Some(220.0), "the list is as tall as the other panels allow");
        assert_eq!(l.panel(2)[0], l.panel(1)[0] + PANEL_W + GAP, "the third panel is right of the chest's");
        assert_eq!(l.panel(2)[2], PANEL_W);
        assert_eq!(l.window()[2], plain.window()[2] + PANEL_W + GAP, "the window is one panel wider");
        // The list's top is the panel's top plus 72, at the window's scale.
        let [_, y, _, _] = l.third_at(12.0, 72.0, 0.0, 0.0);
        assert_eq!(y, l.panel(2)[1] + 72.0);
    }

    #[test]
    fn a_window_alone_has_the_chest_panel_only_and_no_character_slots() {
        let l = Layout::sized((1856, 1016), 1.0, 80, 220.0, 0, false, 96.0, true);
        assert_eq!(l.window(), [704.0, 318.0, 448.0, 284.0], "448 wide, and 284 high with its panel of 232");
        assert_eq!(l.panel(1), [716.0, 358.0, 424.0, 232.0]);
        assert_eq!(l.title()[0], 716.0, "the title at the panel's left edge");
        assert_eq!(l.close()[0] + l.close()[2], 1140.0, "the close button ends at the panel's right");
        assert_eq!(l.hit((748.0, 414.0), &[]), Some(Hit::Window), "a character's slot would be here");
        let heat = unleashed_assets::gui::HeatRange { start: 15.0, max: 500.0 };
        let boiler = Machine::new(
            &GuiState { temperature: Some(1500), ..Default::default() },
            machine::Kind::Boiler,
            0.0,
            None,
            &[],
            Some(heat),
            &crate::settings::Widths::default(),
        );
        assert!(boiler.alone);
        let geometry = Geometry::new((1856, 1016), 1.0, 80, 96.0, Some(&boiler), &Parts::default(), 0, false);
        assert_eq!(geometry.slot(Role::Main, 1), None, "no character slots alone");
        assert_eq!(geometry.layout.window(), [704.0, 318.0, 448.0, 284.0]);
    }

    #[test]
    fn an_inserter_s_box_is_hit_as_its_setting_and_the_panel_point_undoes_the_right_panel_position() {
        use crate::settings::{Part, Widths};
        use unleashed_protocol::InserterSettings;
        let now = InserterSettings {
            hand: None,
            filters: vec![String::new(); 5],
            filter_quality: vec![None; 5],
            use_filters: false,
            blacklist: false,
            size: 0,
            max: 3,
        };
        let gui = GuiState { inserter: Some(now), ..Default::default() };
        let widths = Widths { use_filters: 60.0, whitelist: 57.0, hand_size: 80.0, ..Default::default() };
        let m = Machine::new(&gui, machine::Kind::Inserter, 0.0, None, &[], None, &widths);
        let geometry = Geometry::new((1856, 1016), 1.0, 0, 0.0, Some(&m), &Parts::default(), 0, false);
        let [x, y, w, h] = geometry.setting(Part::UseFilters).expect("the use filters box");
        assert_eq!(geometry.hit((x + 3.0, y + h / 2.0)), Some(Hit::Setting(Part::UseFilters)));
        assert_eq!(geometry.hit((x + w - 1.0, y + h - 1.0)), Some(Hit::Setting(Part::UseFilters)), "its text too");
        let [px, py] = geometry.layout.right_point(30.0, 50.0);
        let back = geometry.panel_point((px, py));
        assert!((back[0] - 30.0).abs() < 1e-9 && (back[1] - 50.0).abs() < 1e-9, "{back:?}");
    }
}
