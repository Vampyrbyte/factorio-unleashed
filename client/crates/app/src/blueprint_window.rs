//! The blueprint window ("Set up new blueprint", "Blueprint item"): what it shows and what its clicks do. The state, the
//! rules and the places are pure and tested with the game's measures; the drawing and the wiring come with the next
//! part. Places are interface pixels from the window's top left, measured in the game at scale 1, unless said. The
//! preview's things are drawn by the game's scene (`game.rs`); here they are only found and taken out or brought back.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use unleashed_assets::Words;
use unleashed_assets::gui::{ButtonFontColours, ButtonStyle, FontStyle, GuiDb, Look, signal_key};
use unleashed_protocol::{
    BlueprintGrid, BlueprintIcon, BlueprintInfo, BlueprintOk, BlueprintState, Clip, Command, ItemId, QualityInfo,
    Recipe,
};
use unleashed_render::{Renderer, UiQuad};
use winit::event::MouseButton;

use crate::input_script::BlueprintSpot;
use crate::inventory::{self, TITLE_COLOUR};
use crate::logistics::{check_look, checkbox};
use crate::text_field::{Allowed, Count, TextField};
use crate::tooltip::Subject;
use crate::ui::{Align, BLACK, SLOT_INSET, TextAt, Ui, WHITE, count_text};

/// The window's width, and its height with one row of components and no filters.
const WIDTH: f64 = 805.0;
const HEIGHT: f64 = 668.0;
/// Each further row of components makes the window, both panels and the green button's place 40 lower.
const ROW_GROWTH: f64 = 40.0;
/// The panels: their top, their height with one row, and their places across.
const PANEL_TOP: f64 = 39.0;
const PANEL_HEIGHT: f64 = 573.0;
const LEFT_PANEL_X: f64 = 12.0;
const LEFT_PANEL_WIDTH: f64 = 432.0;
const RIGHT_PANEL_X: f64 = 456.0;
const RIGHT_PANEL_WIDTH: f64 = 338.0;
/// A panel's header is 36 high, at the panel's top.
const HEADER_HEIGHT: f64 = 36.0;
/// The thin border round a panel (interface pixels), which the preview's ground is drawn inside. A guess of one
/// pixel, not measured in the game yet.
const PANEL_BORDER: f64 = 1.0;
/// The header buttons: 28 square, their tops at y 43, the last one's left at x 412, 32 further left than the next.
const BUTTON: f64 = 28.0;
const BUTTON_TOP: f64 = 43.0;
const BUTTON_RIGHT: f64 = 412.0;
const BUTTON_STEP: f64 = 32.0;
/// The name's text starts at x 24, its middle at y 57. Its pencil is 16 square, 4 after the text, at y 49.
const NAME_X: f64 = 24.0;
const NAME_TOP: f64 = 43.0;
const NAME_HEIGHT: f64 = 28.0;
const PENCIL: f64 = 16.0;
const PENCIL_TOP: f64 = 49.0;
const PENCIL_GAP: f64 = 4.0;
/// The name's room: the name's text plus its pencil end 4 before the first header button. The pencil ends at
/// `NAME_X + name_w + PENCIL_GAP + PENCIL`, so `name_w` may be at most the first button's left less
/// `NAME_X + PENCIL_GAP + PENCIL + 4`, which is 48.
const NAME_ROOM: f64 = NAME_X + PENCIL_GAP + PENCIL + 4.0;
/// The name field while it is typed in, and its pencil.
const NAME_FIELD: [f64; 4] = [16.0, 44.0, 200.0, 27.0];
const NAME_FIELD_PENCIL: [f64; 4] = [220.0, 49.0, 16.0, 16.0];
/// The icon slots: four of 40 in a row from x 100 at y 123.
const ICON_SLOT: f64 = 40.0;
const ICON_SLOTS_X: f64 = 100.0;
const ICON_SLOTS_TOP: f64 = 123.0;
/// The big picture's icons: one, or two to four in these places in the order of their index.
const ONE_BIG_ICON: [f64; 4] = [37.0, 121.0, 46.0, 46.0];
const BIG_ICONS: [[f64; 4]; 4] =
    [[28.0, 112.0, 32.0, 32.0], [60.0, 112.0, 32.0, 32.0], [28.0, 144.0, 32.0, 32.0], [60.0, 144.0, 32.0, 32.0]];
/// The description's field.
const DESCRIPTION: [f64; 4] = [28.0, 224.0, 400.0, 120.0];
/// The components: slots of 40, ten in a row, from `[28, 555]`, in a section from y 525 that is 83 high with one row.
const COMPONENTS_TOP: f64 = 525.0;
const COMPONENTS_HEIGHT: f64 = 83.0;
const COMPONENTS_SLOTS_X: f64 = 28.0;
const COMPONENTS_SLOTS_TOP: f64 = 555.0;
const SLOTS_PER_ROW: usize = 10;
/// The gap between a section and the next one, and the filters' head (its label and the first tick box's middle), and
/// the distance between the tick boxes' middles.
const SECTION_GAP: f64 = 8.0;
const FILTERS_HEAD: f64 = 41.0;
const FILTERS_STEP: f64 = 24.0;
const TICK: f64 = 14.0;
const TICK_LEFT: f64 = 28.0;
/// The green button: its right edge at x 793, its top at y 624 with one row, and 32 high.
const GREEN_RIGHT: f64 = 793.0;
const GREEN_TOP: f64 = 624.0;
const GREEN_HEIGHT: f64 = 32.0;
/// The close button's place, as in the other windows: 12 from the right edge, 8 from the top, 24 square.
const CLOSE_BOX: [f64; 4] = [WIDTH - 36.0, 8.0, 24.0, 24.0];
/// The confirmation: a window of 310 by 132 in the middle of the screen.
pub(crate) const CONFIRM_WIDTH: f64 = 310.0;
pub(crate) const CONFIRM_HEIGHT: f64 = 132.0;
const CONFIRM_PANEL: [f64; 4] = [12.0, 39.0, 286.0, 37.0];
pub(crate) const CONFIRM_BACK: [f64; 4] = [12.0, 88.0, 112.0, 32.0];
pub(crate) const CONFIRM_DISCARD: [f64; 4] = [140.0, 88.0, 158.0, 32.0];
/// The longest name and description, in bytes.
const NAME_BYTES: usize = 200;
const TEXT_BYTES: usize = 500;
/// The blueprint's icons: at most four.
const ICONS: u32 = 4;
/// The normal quality's name, which the bridge sends as "normal" or not at all.
const NORMAL: &str = "normal";

/// The window's place on the screen for a window `width` by `height` (interface pixels) at `scale`: its rectangle and
/// its scale. The scale is `ui_scale` unless the window would not fit the screen. The window is in the middle, its
/// top left rounded down.
pub(crate) fn centred(width: f64, height: f64, screen: (u32, u32), scale: f64) -> ([f64; 4], f64) {
    let (w, h) = (width * scale, height * scale);
    let x = ((f64::from(screen.0) - w) / 2.0).floor();
    let y = ((f64::from(screen.1) - h) / 2.0).floor();
    ([x, y, w, h], scale)
}

/// The extra height of the rows of components beyond one, and of the filters' section (none when `kinds` is 0). The
/// filters' section is 8 under the components and `41 + 24 * kinds` high.
fn extra(rows: usize, kinds: usize) -> f64 {
    let filters = if kinds == 0 { 0.0 } else { SECTION_GAP + FILTERS_HEAD + FILTERS_STEP * kinds as f64 };
    ROW_GROWTH * rows.saturating_sub(1) as f64 + filters
}

/// The window's place on the screen with `rows` rows of components and `kinds` filter kinds: its rectangle and its
/// scale. The scale is `ui_scale` unless the window would not fit.
pub fn place(screen: (u32, u32), ui_scale: f64, rows: usize, kinds: usize) -> ([f64; 4], f64) {
    let height = HEIGHT + extra(rows, kinds);
    let scale = ui_scale.min(f64::from(screen.0) / WIDTH).min(f64::from(screen.1) / height);
    centred(WIDTH, height, screen, scale)
}

/// The confirmation's place on the screen: its rectangle and its scale.
pub fn confirm_place(screen: (u32, u32), ui_scale: f64) -> ([f64; 4], f64) {
    confirm_place_width(CONFIRM_WIDTH, screen, ui_scale)
}

/// The place of a confirmation `width` wide (the book's delete question is wider than the blueprint's) on the screen.
pub(crate) fn confirm_place_width(width: f64, screen: (u32, u32), ui_scale: f64) -> ([f64; 4], f64) {
    let scale = ui_scale.min(f64::from(screen.0) / width).min(f64::from(screen.1) / CONFIRM_HEIGHT);
    centred(width, CONFIRM_HEIGHT, screen, scale)
}

/// The rectangles of a confirmation `width` wide: its panel (12 in from each side), its back button at the left edge and
/// its red button at the right edge. At 310 wide these are the blueprint's own (see `CONFIRM_BACK` and `CONFIRM_DISCARD`).
pub(crate) fn confirm_rects(width: f64) -> ([f64; 4], [f64; 4], [f64; 4]) {
    let [px, py, _, ph] = CONFIRM_PANEL;
    let [_, by, bw, bh] = CONFIRM_DISCARD;
    let panel = [px, py, width - 2.0 * px, ph];
    let discard = [width - px - bw, by, bw, bh];
    (panel, CONFIRM_BACK, discard)
}

/// An interface rectangle as the screen shows it, for a window placed by `place` (its rectangle and scale).
pub fn to_screen(place: ([f64; 4], f64), rect: [f64; 4]) -> [f64; 4] {
    let (origin, scale) = place;
    [origin[0] + rect[0] * scale, origin[1] + rect[1] * scale, rect[2] * scale, rect[3] * scale]
}

/// A screen point as the window's interface pixels, for a window placed at `place`.
pub(crate) fn to_window(place: ([f64; 4], f64), point: (f64, f64)) -> (f64, f64) {
    let (origin, scale) = place;
    ((point.0 - origin[0]) / scale, (point.1 - origin[1]) / scale)
}

/// Whether `point` is inside `rect` (its left and top edges included).
pub(crate) fn inside(rect: [f64; 4], point: (f64, f64)) -> bool {
    point.0 >= rect[0] && point.0 < rect[0] + rect[2] && point.1 >= rect[1] && point.1 < rect[1] + rect[3]
}

/// The places of the big picture's icons for `count` icons (0 to 4): one icon at its place, two to four in these places
/// in the order of their index. Interface pixels, in the window of the blueprint's picture (`ITEM_ICON`).
pub(crate) fn big_icon_rects(count: usize) -> Vec<[f64; 4]> {
    match count {
        0 => Vec::new(),
        1 => vec![ONE_BIG_ICON],
        n => BIG_ICONS[..n.min(BIG_ICONS.len())].to_vec(),
    }
}

/// The place of a component slot `i` (in the window's order, ten in a row).
fn component_slot(i: usize) -> [f64; 4] {
    let (row, column) = (i / SLOTS_PER_ROW, i % SLOTS_PER_ROW);
    [
        COMPONENTS_SLOTS_X + ICON_SLOT * column as f64,
        COMPONENTS_SLOTS_TOP + ICON_SLOT * row as f64,
        ICON_SLOT,
        ICON_SLOT,
    ]
}

/// The place of icon slot `index` (1 to 4).
pub fn icon_slot(index: u32) -> [f64; 4] {
    [ICON_SLOTS_X + ICON_SLOT * (index - 1) as f64, ICON_SLOTS_TOP, ICON_SLOT, ICON_SLOT]
}

/// The tick box's row, "Snap to grid": its box and words take clicks from x 28 to 150, 18 high about the row's middle.
fn grid_tick_rect() -> [f64; 4] {
    [28.0, SNAP_LABEL - 9.0, 122.0, 18.0]
}

/// A radio button's row, absolute or relative: its button and words take clicks from x 29 to 150, 18 high about the
/// row's middle.
fn grid_radio_rect(absolute: bool) -> [f64; 4] {
    let middle = if absolute { GRID_ABSOLUTE_MIDDLE } else { GRID_RELATIVE_MIDDLE };
    [29.0, middle - 9.0, 121.0, 18.0]
}

/// A radio button's box: 12 by 12 at x 29, its row's middle (see `grid_radio_rect`).
fn grid_radio_box(absolute: bool) -> [f64; 4] {
    let middle = if absolute { GRID_ABSOLUTE_MIDDLE } else { GRID_RELATIVE_MIDDLE };
    [29.0, middle - 6.0, 12.0, 12.0]
}

/// A grid number field's place: the middle of its row and its column (0 the left one, 1 the right). None for the
/// name and the description.
fn grid_field_place(field: Field) -> Option<(f64, usize)> {
    match field {
        Field::GridWidth => Some((GRID_SIZE_MIDDLE, 0)),
        Field::GridHeight => Some((GRID_SIZE_MIDDLE, 1)),
        Field::GridX => Some((GRID_POSITION_MIDDLE, 0)),
        Field::GridY => Some((GRID_POSITION_MIDDLE, 1)),
        Field::AbsX => Some((GRID_ABSOLUTE_MIDDLE, 0)),
        Field::AbsY => Some((GRID_ABSOLUTE_MIDDLE, 1)),
        Field::Name | Field::Text => None,
    }
}

/// A grid number field's rectangle (see `grid_field_place`), or None for the name and the description.
fn grid_field_rect(field: Field) -> Option<[f64; 4]> {
    let (middle, column) = grid_field_place(field)?;
    Some([GRID_COLUMNS[column], middle - GRID_FIELD[1] / 2.0, GRID_FIELD[0], GRID_FIELD[1]])
}

/// A grid number field's number: its text as a whole number, and 0 for a blank one or a lone minus sign.
fn number(field: &TextField) -> i32 {
    field.text.parse().unwrap_or(0)
}

/// Puts `value` into a number field, not selected.
fn put_number(field: &mut TextField, value: i32) {
    field.text = value.to_string();
    field.selected = false;
}

/// Blanks a field: no text, not selected.
fn clear_field(field: &mut TextField) {
    field.text.clear();
    field.selected = false;
}

/// The contents' top left in the blueprint's own coordinates, rounded. The blueprint's origin lies `origin / 256` tiles
/// from the contents' middle (fixed point), so the top left is `-origin / 256` less half the footprint.
fn corner_of(clip: &Clip) -> [i32; 2] {
    [0, 1].map(|a| (-(clip.origin[a] as f64) / 256.0 - f64::from(clip.size[a]) / 2.0).round() as i32)
}

/// The top of the filters' section with `rows` rows of components.
fn filters_top(rows: usize) -> f64 {
    COMPONENTS_TOP + COMPONENTS_HEIGHT + ROW_GROWTH * rows.saturating_sub(1) as f64 + SECTION_GAP
}

/// The blueprint window's buttons in its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    NewContents,
    Copy,
    Upgrade,
    Parametrise,
    Export,
    Delete,
}

/// Which text field has the keyboard: the name, the description, or one of the grid's six numbers (see `GridForm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Text,
    GridWidth,
    GridHeight,
    GridX,
    GridY,
    AbsX,
    AbsY,
}

/// The kinds of the filters section: the modules, the entities and the floors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Modules,
    Entities,
    Tiles,
}

/// What the mouse is over in the window: a button, the name or its pencil, an icon slot (1 to 4), the description,
/// a component, a filter's tick box, the green button, the preview (with the thing under the mouse, an index into
/// `Open::things`, if any), or the window elsewhere. In the confirmation, its two buttons or elsewhere in it. In the
/// snap to grid section: its tick box, a radio button (true for absolute), or one of the grid's number fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Header(Button),
    Name,
    Icon(u32),
    Description,
    Component(usize),
    Kind(Kind),
    GridTick,
    Radio(bool),
    Number(Field),
    Preview(Option<usize>),
    Confirm,
    Frame,
    Back,
    Discard,
    Confirmation,
}

/// What a click or key does beyond the window's own state, for the caller to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing for the caller to do.
    Nothing,
    /// Close the window, after sending the command when there is one (the close button, Escape, copy, delete).
    Close(Option<Command>),
    /// Send the command and wait for its answer (`bp_ok`).
    Send(Command),
    /// Send the command, close the window and take the blueprint tool for the slot ("new contents").
    NewContents(Command),
    /// The blueprint has no icon: a notice at the cursor, and the window stays.
    NoIcon,
    /// The snap to grid can't be saved as it is: the notice `key` (with `number` for its `__1__`) at the cursor, and the
    /// window stays (see `Open::refusal`).
    Refused { key: &'static str, number: i32 },
    /// Open the signal picker for the icon slot (1 to 4).
    OpenPicker(u32),
    /// The export button: the string window of the blueprint opens (see `string_window`).
    Export,
}

/// One component of the blueprint: an item of one quality, with its count over everything the blueprint holds (the
/// total), which orders the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    pub item: String,
    pub quality: String,
    pub total: u32,
}

/// Where a piece of the blueprint comes from: an entity, a floor tile, or the modules of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Entity,
    Tile,
    Module,
}

/// One thing the blueprint holds, as the components count it: its item and quality, its count, and its number (the
/// entity's, or the tile's place; for modules, the number of the entity they are in). None when the bridge sent none.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    part: Part,
    number: Option<u32>,
    item: String,
    quality: String,
    count: u32,
}

/// One thing of the blueprint drawn in the preview: an entity or a floor, with its number (the entity's, or the floor's
/// place) and its selection box `sel` (x1, y1, x2, y2 in tiles from the copy's middle).
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewThing {
    pub part: Part,
    pub number: u32,
    pub sel: [f64; 4],
}

/// The snap to grid part of the window: whether the grid is on, whether its snapping is absolute, and the numbers as
/// they are typed. `w` and `h` are the grid's size, `x` and `y` its grid position (the frame's top left seen from the
/// contents' top left), and `ax` and `ay` its absolute position (the frame's top left in the blueprint's coordinates,
/// modulo the size). The absolute position is blank while the snapping is relative.
#[derive(Debug, Clone)]
pub struct GridForm {
    pub on: bool,
    pub absolute: bool,
    pub w: TextField,
    pub h: TextField,
    pub x: TextField,
    pub y: TextField,
    pub ax: TextField,
    pub ay: TextField,
}

impl GridForm {
    /// The form with every number blank and the grid off.
    fn blank() -> Self {
        let number = || TextField::with_text(String::new(), GRID_DIGITS, Count::Chars, Allowed::Signed);
        Self {
            on: false,
            absolute: false,
            w: number(),
            h: number(),
            x: number(),
            y: number(),
            ax: number(),
            ay: number(),
        }
    }
}

/// The blueprint window's state. `start` is what was read, `state` what it becomes; the name and the description are
/// in their fields while the window is open, and the grid and its shift come from `grid` (see `current`). Nothing is
/// written before a save.
#[derive(Debug, Clone)]
pub struct Open {
    /// The blueprint's main slot, or -1 for a new one.
    pub slot: i32,
    pub info: BlueprintInfo,
    pub clip: Clip,
    pub start: BlueprintState,
    pub state: BlueprintState,
    pub name: TextField,
    pub text: TextField,
    pub focus: Option<Field>,
    /// The confirmation ("There are unconfirmed changes.") is up.
    pub asking: bool,
    /// A save is on its way; the window waits for its answer.
    pub waiting: bool,
    /// The components, in their order.
    pub components: Vec<Component>,
    /// The width of the name's text and of the green button's word, in interface pixels, set by the drawing (0 until
    /// then).
    pub name_w: f64,
    pub button_w: f64,
    /// The things drawn in the preview, set when the window opens (empty until then).
    pub things: Vec<PreviewThing>,
    /// The snap to grid form (see `GridForm`).
    pub grid: GridForm,
    /// Whether the blueprint's things sit on rails (every second tile): ticking the grid then takes its odd steps and
    /// sizes (see `toggle_grid`). Set when the window opens; false until then.
    pub rails: bool,
    /// The page's path in a book (see `Command::BookOpen`): empty for the blueprint in `slot` itself.
    pub path: Vec<u32>,
    pieces: Vec<Piece>,
}

impl Open {
    /// The window for the blueprint `info` (its slot is `info.slot`), with the copy's `clip` and the game's `items` and
    /// `qualities`. Nothing is removed yet.
    pub fn new(info: BlueprintInfo, clip: Clip, items: &[Recipe], qualities: &[QualityInfo]) -> Self {
        let mut icons: Vec<BlueprintIcon> =
            info.icons.iter().filter(|i| (1..=ICONS).contains(&i.index)).cloned().collect();
        icons.sort_by_key(|i| i.index);
        // The grid and the shift are not in `state`: `current` works them out from the grid form.
        let state = BlueprintState {
            name: info.name.clone(),
            text: info.text.clone(),
            icons,
            grid: None,
            removed: Vec::new(),
            removed_tiles: Vec::new(),
            shift: [0, 0],
        };
        let pieces = pieces_of(&info, &clip);
        let components = components_of(&pieces, items, qualities);
        let corner = corner_of(&clip);
        let mut grid = GridForm::blank();
        if let Some(read) = &info.grid {
            grid.on = true;
            grid.absolute = read.absolute;
            put_number(&mut grid.w, read.size[0]);
            put_number(&mut grid.h, read.size[1]);
            put_number(&mut grid.x, -corner[0]);
            put_number(&mut grid.y, -corner[1]);
            if read.absolute {
                let position = read.position.unwrap_or([0, 0]);
                put_number(&mut grid.ax, position[0]);
                put_number(&mut grid.ay, position[1]);
            }
        }
        let mut open = Self {
            slot: info.slot,
            name: TextField::with_text(info.name.clone(), NAME_BYTES, Count::Bytes, Allowed::Any),
            text: TextField::with_text(info.text.clone(), TEXT_BYTES, Count::Bytes, Allowed::Any),
            start: state.clone(),
            state,
            focus: None,
            asking: false,
            waiting: false,
            components,
            name_w: 0.0,
            button_w: 0.0,
            things: Vec::new(),
            grid,
            rails: false,
            path: Vec::new(),
            pieces,
            info,
            clip,
        };
        // What was read, as the window's own state gives it: an untouched window is not changed.
        open.start = open.current();
        open
    }

    /// Whether the blueprint is a new one (no main slot).
    pub fn is_new(&self) -> bool {
        self.slot == -1
    }

    /// The filters' kinds the window shows: none unless the blueprint has modules or floors, then those it has.
    pub fn kinds(&self) -> Vec<Kind> {
        let modules = !self.info.modules.is_empty();
        let tiles = !self.clip.tiles.is_empty();
        if !modules && !tiles {
            return Vec::new();
        }
        let mut kinds = Vec::new();
        if modules {
            kinds.push(Kind::Modules);
        }
        if self.pieces.iter().any(|p| p.part == Part::Entity) {
            kinds.push(Kind::Entities);
        }
        if tiles {
            kinds.push(Kind::Tiles);
        }
        kinds
    }

    /// The number of the component `k` that is left: what it counts without what is taken out. A module counts only
    /// while its entity is in the blueprint.
    pub fn count(&self, k: usize) -> u32 {
        let Some(c) = self.components.get(k) else { return 0 };
        self.pieces
            .iter()
            .filter(|p| p.item == c.item && p.quality == c.quality && !self.gone(p))
            .map(|p| p.count)
            .sum()
    }

    /// Takes all of component `k` out: its entities and floors go into the lists. A component of modules only has
    /// nothing to take out.
    pub fn remove(&mut self, k: usize) {
        self.apply(k, true);
    }

    /// Brings component `k` back: its entities and floors come out of the lists.
    pub fn restore(&mut self, k: usize) {
        self.apply(k, false);
    }

    /// Whether a filter's kind is on: nothing of it is taken out. Modules are always on.
    pub fn kind_on(&self, kind: Kind) -> bool {
        let part = match kind {
            Kind::Modules => return true,
            Kind::Entities => Part::Entity,
            Kind::Tiles => Part::Tile,
        };
        !self.pieces.iter().any(|p| p.part == part && self.gone(p))
    }

    /// A click on a filter: an on kind is taken out whole, an off one brought back. Modules do nothing yet.
    pub fn toggle_kind(&mut self, kind: Kind) {
        if kind == Kind::Modules {
            return;
        }
        let removing = self.kind_on(kind);
        self.set_kind(kind, removing);
    }

    /// Takes the entity `number` out of the blueprint (for the preview).
    pub fn remove_entity(&mut self, number: u32) {
        set_listed(&mut self.state.removed, number, true);
    }

    /// Brings the entity `number` back.
    pub fn restore_entity(&mut self, number: u32) {
        set_listed(&mut self.state.removed, number, false);
    }

    /// Takes the floor at `place` (its place in the blueprint's tiles) out.
    pub fn remove_tile(&mut self, place: u32) {
        set_listed(&mut self.state.removed_tiles, place, true);
    }

    /// Brings the floor at `place` back.
    pub fn restore_tile(&mut self, place: u32) {
        set_listed(&mut self.state.removed_tiles, place, false);
    }

    /// Sets the icon at `index` (1 to 4), or empties it with None. The icons stay sorted by index.
    pub fn set_icon(&mut self, index: u32, icon: Option<BlueprintIcon>) {
        if !(1..=ICONS).contains(&index) {
            return;
        }
        self.state.icons.retain(|i| i.index != index);
        if let Some(mut icon) = icon {
            icon.index = index;
            self.state.icons.push(icon);
        }
        self.state.icons.sort_by_key(|i| i.index);
    }

    /// The big picture's icons with their places (interface pixels): one icon at its place, two to four in order.
    pub fn big_icons(&self) -> Vec<([f64; 4], &BlueprintIcon)> {
        big_icon_rects(self.state.icons.len()).into_iter().zip(&self.state.icons).collect()
    }

    /// The contents' top left in the blueprint's coordinates (see `corner_of`).
    fn corner(&self) -> [i32; 2] {
        corner_of(&self.clip)
    }

    /// The grid's size from its fields (0 for a blank one).
    fn grid_size(&self) -> [i32; 2] {
        [number(&self.grid.w), number(&self.grid.h)]
    }

    /// The grid position from its fields.
    fn grid_position(&self) -> [i32; 2] {
        [number(&self.grid.x), number(&self.grid.y)]
    }

    /// The absolute position from its fields.
    fn absolute_position(&self) -> [i32; 2] {
        [number(&self.grid.ax), number(&self.grid.ay)]
    }

    /// The grid as the state holds it: its size, and its absolute position when absolute. None with the grid off.
    fn grid_now(&self) -> Option<BlueprintGrid> {
        self.grid.on.then(|| BlueprintGrid {
            size: self.grid_size(),
            absolute: self.grid.absolute,
            position: self.grid.absolute.then(|| self.absolute_position()),
        })
    }

    /// The whole tiles the kept things move by on saving: the grid position's frame goes to the blueprint's origin, so
    /// the contents move by the position less the corner, negated. `[0, 0]` with the grid off.
    fn shift_now(&self) -> [i32; 2] {
        if !self.grid.on {
            return [0, 0];
        }
        let (corner, position) = (self.corner(), self.grid_position());
        [0, 1].map(|a| -position[a] - corner[a])
    }

    /// Sets the absolute position from the grid position and the size: the frame's top left, the corner plus the
    /// position, modulo the size (never negative). An axis with a size below 1 gets 0.
    fn absolute_from_form(&mut self) {
        let (corner, position, size) = (self.corner(), self.grid_position(), self.grid_size());
        let at = [0, 1].map(|a| if size[a] < 1 { 0 } else { (corner[a] + position[a]).rem_euclid(size[a]) });
        put_number(&mut self.grid.ax, at[0]);
        put_number(&mut self.grid.ay, at[1]);
    }

    /// Ticks or unticks "Snap to grid". Ticking gives the contents' size, the grid position 0, 0 and absolute snapping.
    /// With rails, an axis whose corner is odd takes the position -1 and the tile that goes with it, and every size is
    /// rounded up to an even number. Unticking clears the fields.
    pub fn toggle_grid(&mut self) {
        if self.grid.on {
            self.grid.on = false;
            self.grid.absolute = false;
            for field in [
                &mut self.grid.w,
                &mut self.grid.h,
                &mut self.grid.x,
                &mut self.grid.y,
                &mut self.grid.ax,
                &mut self.grid.ay,
            ] {
                clear_field(field);
            }
            return;
        }
        self.grid.on = true;
        self.grid.absolute = true;
        let corner = self.corner();
        let mut sizes = [0; 2];
        let mut positions = [0; 2];
        for a in 0..2 {
            let mut size = self.clip.size[a] as i32;
            let position = if self.rails && corner[a] % 2 != 0 { -1 } else { 0 };
            if self.rails {
                size -= position;
                size += size % 2;
            }
            sizes[a] = size;
            positions[a] = position;
        }
        put_number(&mut self.grid.w, sizes[0]);
        put_number(&mut self.grid.h, sizes[1]);
        put_number(&mut self.grid.x, positions[0]);
        put_number(&mut self.grid.y, positions[1]);
        self.absolute_from_form();
    }

    /// Chooses absolute (true) or relative snapping. Nothing when the grid is off or the choice is the one there is.
    /// Absolute works the absolute position out again; relative blanks it.
    pub fn set_absolute(&mut self, absolute: bool) {
        if !self.grid.on || self.grid.absolute == absolute {
            return;
        }
        self.grid.absolute = absolute;
        if absolute {
            self.absolute_from_form();
        } else {
            clear_field(&mut self.grid.ax);
            clear_field(&mut self.grid.ay);
        }
    }

    /// Whether the radio button "Absolute" (`absolute`) or "Relative" is the chosen one: neither with the grid off.
    pub fn radio_on(&self, absolute: bool) -> bool {
        self.grid.on && self.grid.absolute == absolute
    }

    /// A Shift + click in the preview with the grid on: the grid position becomes the tile clicked, counted from the
    /// contents' top left (`floor(at + size / 2)`), less half the grid's size, on each axis. `at` is in tiles from the
    /// contents' middle. Nothing else changes.
    pub fn grid_click(&mut self, at: [f64; 2]) {
        if !self.grid.on {
            return;
        }
        let size = self.grid_size();
        let position = [0, 1].map(|a| (at[a] + f64::from(self.clip.size[a]) / 2.0).floor() as i32 - size[a] / 2);
        put_number(&mut self.grid.x, position[0]);
        put_number(&mut self.grid.y, position[1]);
    }

    /// Why the save, copy or new contents can't be done with the grid as it is: the notice's key and its number, for
    /// the first thing wrong, width or x before height or y. A width or height below 1 is refused with its value; with
    /// rails a size or position that is odd is refused with 2. None with the grid off.
    pub fn refusal(&self) -> Option<(&'static str, i32)> {
        if !self.grid.on {
            return None;
        }
        let (size, shift) = (self.grid_size(), self.shift_now());
        for a in 0..2 {
            if size[a] < 1 {
                return Some((INVALID_GRID, size[a]));
            }
            if self.rails && size[a] % 2 != 0 {
                return Some((GRID_SIZE_MULTIPLE, 2));
            }
            if self.rails && shift[a] % 2 != 0 {
                return Some((GRID_POSITION_MULTIPLE, 2));
            }
        }
        None
    }

    /// Whether the window's state differs from what was read.
    pub fn changed(&self) -> bool {
        self.current() != self.start
    }

    /// Whether a text field has the keyboard, so that typed keys are its text (never while waiting or asking).
    pub fn typing(&self) -> bool {
        self.focus.is_some() && !self.waiting && !self.asking
    }

    /// Types `text` into the field that has the keyboard. True when a field took it (see `typing`).
    pub fn typed(&mut self, text: &str) -> bool {
        if !self.typing() {
            return false;
        }
        if let Some(field) = self.focus {
            self.field_mut(field).type_text(text);
        }
        true
    }

    /// Backspace in the field that has the keyboard. True when a field took it.
    pub fn backspace(&mut self) -> bool {
        if !self.typing() {
            return false;
        }
        if let Some(field) = self.focus {
            self.field_mut(field).backspace();
        }
        true
    }

    /// The green button, or E (`from_key`). Nothing while waiting or asking, and for E while a field types. Without an
    /// icon, or with a grid that can't be saved (see `refusal`), it is refused; otherwise the save is sent and the
    /// window waits for its answer.
    pub fn confirm(&mut self, from_key: bool) -> Outcome {
        if self.waiting || self.asking || (from_key && self.focus.is_some()) {
            return Outcome::Nothing;
        }
        if self.state.icons.is_empty() {
            return Outcome::NoIcon;
        }
        if let Some((key, number)) = self.refusal() {
            return Outcome::Refused { key, number };
        }
        self.waiting = true;
        Outcome::Send(self.command(false))
    }

    /// The answer to a save (`bp_ok`). For this window's own save: a refusal ends the waiting, else the window closes.
    pub fn ok(&mut self, answer: &BlueprintOk) -> Outcome {
        if !self.waiting || answer.q != self.info.q {
            return Outcome::Nothing;
        }
        if answer.refused {
            self.waiting = false;
            return Outcome::Nothing;
        }
        Outcome::Close(None)
    }

    /// The close button, and "Discard changes": the window closes and a new blueprint is thrown away. While waiting
    /// the save is on its way, so nothing is thrown away.
    pub fn close(&self) -> Outcome {
        if !self.waiting && self.is_new() {
            Outcome::Close(Some(Command::BlueprintDelete { slot: -1, path: Vec::new() }))
        } else {
            Outcome::Close(None)
        }
    }

    /// Escape: a confirmation goes back, a field that has the keyboard lets go, an unchanged window closes, and a
    /// changed one asks first.
    pub fn escape(&mut self) -> Outcome {
        if self.waiting {
            return Outcome::Nothing;
        }
        if self.asking {
            self.asking = false;
            return Outcome::Nothing;
        }
        if self.focus.take().is_some() {
            return Outcome::Nothing;
        }
        if !self.changed() {
            return self.close();
        }
        self.asking = true;
        Outcome::Nothing
    }

    /// Enter: ends the renaming and a grid's number. Nothing in the description.
    pub fn enter(&mut self) -> Outcome {
        if !self.waiting && !self.asking && self.focus.is_some_and(|f| f != Field::Text) {
            self.focus = None;
        }
        Outcome::Nothing
    }

    /// A header button. Copy and new contents need an icon and a grid that can be saved (see `refusal`); copy keeps the
    /// blueprint and closes, new contents sends the save and then takes the blueprint tool for the slot. Export asks for
    /// the string window. Upgrade and parametrise do nothing yet.
    pub fn button(&self, button: Button) -> Outcome {
        if self.waiting || self.asking {
            return Outcome::Nothing;
        }
        // A page of a book has no new contents yet (a follow-up): its button does nothing.
        if button == Button::NewContents && !self.path.is_empty() {
            return Outcome::Nothing;
        }
        if matches!(button, Button::Copy | Button::NewContents) {
            if self.state.icons.is_empty() {
                return Outcome::NoIcon;
            }
            if let Some((key, number)) = self.refusal() {
                return Outcome::Refused { key, number };
            }
        }
        match button {
            Button::Copy => Outcome::Close(Some(self.command(true))),
            Button::NewContents => Outcome::NewContents(self.command(false)),
            Button::Delete => {
                Outcome::Close(Some(Command::BlueprintDelete { slot: self.slot, path: self.path.clone() }))
            }
            Button::Export => Outcome::Export,
            Button::Upgrade | Button::Parametrise => Outcome::Nothing,
        }
    }

    /// The window's place on the screen with the layout it has now.
    pub fn window(&self, screen: (u32, u32), ui_scale: f64) -> ([f64; 4], f64) {
        let (rows, kinds) = self.layout();
        place(screen, ui_scale, rows, kinds)
    }

    /// The header buttons, from the left: for a blueprint in a slot, six; for a new one, upgrade, parametrise and export.
    pub fn header_buttons(&self) -> Vec<Button> {
        if self.is_new() {
            vec![Button::Upgrade, Button::Parametrise, Button::Export]
        } else {
            vec![
                Button::NewContents,
                Button::Copy,
                Button::Upgrade,
                Button::Parametrise,
                Button::Export,
                Button::Delete,
            ]
        }
    }

    /// The header buttons' places (interface pixels), from the left.
    pub fn header_rects(&self) -> Vec<(Button, [f64; 4])> {
        let buttons = self.header_buttons();
        let n = buttons.len();
        buttons
            .into_iter()
            .enumerate()
            .map(|(j, b)| (b, [BUTTON_RIGHT - BUTTON_STEP * (n - 1 - j) as f64, BUTTON_TOP, BUTTON, BUTTON]))
            .collect()
    }

    /// The two panels' places: the left one (with its header at its top) and the right one.
    pub fn panels(&self) -> ([f64; 4], [f64; 4]) {
        let height = PANEL_HEIGHT + extra(self.comp_rows(), self.kinds().len());
        ([LEFT_PANEL_X, PANEL_TOP, LEFT_PANEL_WIDTH, height], [RIGHT_PANEL_X, PANEL_TOP, RIGHT_PANEL_WIDTH, height])
    }

    /// The panel headers' places: the left one and the right one (36 high, at the panels' tops).
    pub fn headers(&self) -> ([f64; 4], [f64; 4]) {
        (
            [LEFT_PANEL_X, PANEL_TOP, LEFT_PANEL_WIDTH, HEADER_HEIGHT],
            [RIGHT_PANEL_X, PANEL_TOP, RIGHT_PANEL_WIDTH, HEADER_HEIGHT],
        )
    }

    /// The name's text and its pencil (interface pixels). While the name is typed in, its field and its own pencil.
    pub fn name_areas(&self) -> ([f64; 4], [f64; 4]) {
        if self.focus == Some(Field::Name) {
            return (NAME_FIELD, NAME_FIELD_PENCIL);
        }
        let width = self.name_width();
        ([NAME_X, NAME_TOP, width, NAME_HEIGHT], [NAME_X + width + PENCIL_GAP, PENCIL_TOP, PENCIL, PENCIL])
    }

    /// The width of the name's text: `name_w`, at most so that the pencil ends 4 before the first header button.
    pub fn name_width(&self) -> f64 {
        let first = BUTTON_RIGHT - BUTTON_STEP * (self.header_buttons().len() - 1) as f64;
        self.name_w.min(first - NAME_ROOM)
    }

    /// The place (interface pixels) of a part a script step names, if the window has it now: the confirmation's buttons
    /// while it asks, else the window's parts.
    pub fn part(&self, spot: BlueprintSpot) -> Option<[f64; 4]> {
        if self.asking {
            return match spot {
                BlueprintSpot::Back => Some(CONFIRM_BACK),
                BlueprintSpot::Discard => Some(CONFIRM_DISCARD),
                _ => None,
            };
        }
        let header = |button: Button| self.header_rects().into_iter().find(|(b, _)| *b == button).map(|(_, r)| r);
        match spot {
            BlueprintSpot::Name => Some(self.name_areas().0),
            BlueprintSpot::Pencil => Some(self.name_areas().1),
            BlueprintSpot::Text => Some(DESCRIPTION),
            BlueprintSpot::Icon(n) => (1..=ICONS).contains(&n).then(|| icon_slot(n)),
            BlueprintSpot::Component(i) => (i < self.components.len()).then(|| component_slot(i)),
            BlueprintSpot::Filter(i) => self.kind_boxes().get(i).map(|(_, r)| *r),
            BlueprintSpot::NewContents => header(Button::NewContents),
            BlueprintSpot::Copy => header(Button::Copy),
            BlueprintSpot::Export => header(Button::Export),
            BlueprintSpot::Delete => header(Button::Delete),
            BlueprintSpot::Confirm => Some(self.confirm_button()),
            BlueprintSpot::Close => Some(CLOSE_BOX),
            BlueprintSpot::Thing(i) => self.thing_rect(i),
            BlueprintSpot::Grid => Some(grid_tick_rect()),
            BlueprintSpot::GridWidth => grid_field_rect(Field::GridWidth),
            BlueprintSpot::GridHeight => grid_field_rect(Field::GridHeight),
            BlueprintSpot::GridX => grid_field_rect(Field::GridX),
            BlueprintSpot::GridY => grid_field_rect(Field::GridY),
            BlueprintSpot::Absolute => Some(grid_radio_rect(true)),
            BlueprintSpot::Relative => Some(grid_radio_rect(false)),
            BlueprintSpot::AbsoluteX => grid_field_rect(Field::AbsX),
            BlueprintSpot::AbsoluteY => grid_field_rect(Field::AbsY),
            BlueprintSpot::Back | BlueprintSpot::Discard => None,
        }
    }

    /// The place (interface pixels) of the preview's thing `i`: its selection box at the preview's scale.
    fn thing_rect(&self, i: usize) -> Option<[f64; 4]> {
        let thing = self.things.get(i)?;
        let rect = self.preview_rect();
        let (view, scale) = self.view();
        let (middle_x, middle_y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        let b = thing.sel;
        let (x1, y1) = (middle_x + (b[0] - view[0]) * scale, middle_y + (b[1] - view[1]) * scale);
        Some([x1, y1, (b[2] - b[0]) * scale, (b[3] - b[1]) * scale])
    }

    /// The snap to grid frame as the preview draws it, in tiles from the contents' middle: its top left is the contents'
    /// top left moved by the grid position, and it is the grid's size large. None with the grid off, or with a size
    /// below 1 on an axis.
    pub fn frame_tiles(&self) -> Option<[f64; 4]> {
        if !self.grid.on {
            return None;
        }
        let size = self.grid_size();
        if size[0] < 1 || size[1] < 1 {
            return None;
        }
        let position = self.grid_position();
        let x1 = -f64::from(self.clip.size[0]) / 2.0 + f64::from(position[0]);
        let y1 = -f64::from(self.clip.size[1]) / 2.0 + f64::from(position[1]);
        Some([x1, y1, x1 + f64::from(size[0]), y1 + f64::from(size[1])])
    }

    /// The preview's view: the middle (tiles from the contents' middle) and the scale (interface pixels a tile) of the
    /// common rectangle of the contents and the snap to grid frame. Without the frame it is the contents alone.
    pub fn view(&self) -> ([f64; 2], f64) {
        let half = [0, 1].map(|a| f64::from(self.clip.size[a]) / 2.0);
        let mut rect = [-half[0], -half[1], half[0], half[1]];
        if let Some(frame) = self.frame_tiles() {
            rect = [rect[0].min(frame[0]), rect[1].min(frame[1]), rect[2].max(frame[2]), rect[3].max(frame[3])];
        }
        let middle = [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0];
        let size = [rect[2] - rect[0], rect[3] - rect[1]];
        (middle, preview_scale(size, self.preview_rect()))
    }

    /// The preview's ground (interface pixels): the dark rectangle filling the right panel from edge to edge under its
    /// header, inside the panel's thin border.
    pub fn preview_rect(&self) -> [f64; 4] {
        let (_, right) = self.panels();
        let (_, right_header) = self.headers();
        let top = right_header[1] + right_header[3];
        let bottom = right[1] + right[3] - PANEL_BORDER;
        [RIGHT_PANEL_X + PANEL_BORDER, top, RIGHT_PANEL_WIDTH - 2.0 * PANEL_BORDER, bottom - top]
    }

    /// The thing under `at` (tiles from the copy's middle): an entity before a floor. Among those whose box holds `at`,
    /// the one whose middle is nearest; of equal distances the later in the list.
    pub fn thing_at(&self, at: [f64; 2]) -> Option<usize> {
        // The best so far: (whether it is an entity, its distance from `at`, its index).
        let mut best: Option<(bool, f64, usize)> = None;
        for (i, thing) in self.things.iter().enumerate() {
            let b = thing.sel;
            if at[0] < b[0] || at[0] >= b[2] || at[1] < b[1] || at[1] >= b[3] {
                continue;
            }
            let entity = thing.part != Part::Tile;
            let distance = ((b[0] + b[2]) / 2.0 - at[0]).powi(2) + ((b[1] + b[3]) / 2.0 - at[1]).powi(2);
            let better = match best {
                None => true,
                Some((best_entity, best_distance, _)) => {
                    (entity && !best_entity) || (entity == best_entity && distance <= best_distance)
                }
            };
            if better {
                best = Some((entity, distance, i));
            }
        }
        best.map(|(_, _, i)| i)
    }

    /// Whether a thing of the blueprint is taken out: its number is in the list of its kind.
    pub fn taken(&self, part: Part, number: Option<u32>) -> bool {
        let Some(n) = number else { return false };
        let list = if part == Part::Tile { &self.state.removed_tiles } else { &self.state.removed };
        list.binary_search(&n).is_ok()
    }

    /// A click on the preview's thing `i`: a right click takes it out, a left click brings it back.
    fn preview_take(&mut self, i: usize, button: MouseButton) {
        let Some(thing) = self.things.get(i) else { return };
        let (part, n) = (thing.part, thing.number);
        match (button, part) {
            (MouseButton::Right, Part::Tile) => self.remove_tile(n),
            (MouseButton::Left, Part::Tile) => self.restore_tile(n),
            (MouseButton::Right, _) => self.remove_entity(n),
            (MouseButton::Left, _) => self.restore_entity(n),
            _ => {}
        }
    }

    /// The description's field (interface pixels).
    pub fn description_rect(&self) -> [f64; 4] {
        DESCRIPTION
    }

    /// The close button's place (interface pixels).
    pub fn close_box(&self) -> [f64; 4] {
        CLOSE_BOX
    }

    /// The green button's place (interface pixels), `button_w` wide.
    pub fn confirm_button(&self) -> [f64; 4] {
        let (rows, kinds) = self.layout();
        [GREEN_RIGHT - self.button_w, GREEN_TOP + extra(rows, kinds), self.button_w, GREEN_HEIGHT]
    }

    /// The filters' tick boxes (interface pixels), with their kinds in the order of `kinds`.
    pub fn kind_boxes(&self) -> Vec<(Kind, [f64; 4])> {
        let top = filters_top(self.comp_rows());
        self.kinds()
            .into_iter()
            .enumerate()
            .map(|(j, kind)| {
                let middle = top + FILTERS_HEAD + FILTERS_STEP * j as f64;
                (kind, [TICK_LEFT, middle - TICK / 2.0, TICK, TICK])
            })
            .collect()
    }

    /// What the mouse is over at `point` (screen pixels), for the window as it is placed on `screen` at `ui_scale`.
    /// With the confirmation up, only its buttons and its frame count.
    pub fn hit(&self, point: (f64, f64), screen: (u32, u32), ui_scale: f64) -> Option<Hit> {
        if self.asking {
            let place = confirm_place(screen, ui_scale);
            let p = to_window(place, point);
            if inside(CONFIRM_BACK, p) {
                return Some(Hit::Back);
            }
            if inside(CONFIRM_DISCARD, p) {
                return Some(Hit::Discard);
            }
            return inside([0.0, 0.0, CONFIRM_WIDTH, CONFIRM_HEIGHT], p).then_some(Hit::Confirmation);
        }
        let place = self.window(screen, ui_scale);
        let p = to_window(place, point);
        let (rows, kinds) = self.layout();
        if !inside([0.0, 0.0, WIDTH, HEIGHT + extra(rows, kinds)], p) {
            return None;
        }
        if inside(CLOSE_BOX, p) {
            return Some(Hit::Close);
        }
        if let Some((b, _)) = self.header_rects().into_iter().find(|(_, r)| inside(*r, p)) {
            return Some(Hit::Header(b));
        }
        let (text, pencil) = self.name_areas();
        if inside(text, p) || inside(pencil, p) {
            return Some(Hit::Name);
        }
        if let Some(k) = (1..=ICONS).find(|&k| inside(icon_slot(k), p)) {
            return Some(Hit::Icon(k));
        }
        if inside(DESCRIPTION, p) {
            return Some(Hit::Description);
        }
        if let Some(i) = (0..self.components.len()).find(|&i| inside(component_slot(i), p)) {
            return Some(Hit::Component(i));
        }
        if let Some((kind, _)) = self.kind_boxes().into_iter().find(|(_, r)| inside(*r, p)) {
            return Some(Hit::Kind(kind));
        }
        if inside(grid_tick_rect(), p) {
            return Some(Hit::GridTick);
        }
        let radio = [true, false].into_iter().find(|&a| self.grid.on && inside(grid_radio_rect(a), p));
        if let Some(absolute) = radio {
            return Some(Hit::Radio(absolute));
        }
        let numbers = [Field::GridWidth, Field::GridHeight, Field::GridX, Field::GridY, Field::AbsX, Field::AbsY];
        let on_field = |f: &Field| self.grid_field_open(*f) && grid_field_rect(*f).is_some_and(|r| inside(r, p));
        if let Some(field) = numbers.into_iter().find(on_field) {
            return Some(Hit::Number(field));
        }
        let preview = self.preview_rect();
        if inside(preview, p) {
            return Some(Hit::Preview(self.thing_at(self.preview_tiles(p))));
        }
        if inside(self.confirm_button(), p) {
            return Some(Hit::Confirm);
        }
        Some(Hit::Frame)
    }

    /// A press at `point` (screen pixels), with Shift held or not. A press anywhere but in the field that has the
    /// keyboard ends its focus first. While waiting only the close button works; while asking only the confirmation's
    /// buttons do. With the grid on, Shift with a left click in the preview moves the grid rather than bringing a thing back.
    pub fn press(
        &mut self,
        point: (f64, f64),
        button: MouseButton,
        screen: (u32, u32),
        ui_scale: f64,
        shift: bool,
    ) -> Outcome {
        let hit = self.hit(point, screen, ui_scale);
        let left = button == MouseButton::Left;
        let keeps = match (self.focus, hit) {
            (Some(Field::Name), Some(Hit::Name)) | (Some(Field::Text), Some(Hit::Description)) => true,
            (Some(focused), Some(Hit::Number(field))) => focused == field,
            _ => false,
        };
        if !keeps {
            self.focus = None;
        }
        if self.waiting {
            return if left && hit == Some(Hit::Close) { self.close() } else { Outcome::Nothing };
        }
        if self.asking {
            return match hit {
                Some(Hit::Back) if left => {
                    self.asking = false;
                    Outcome::Nothing
                }
                Some(Hit::Discard) if left => self.close(),
                _ => Outcome::Nothing,
            };
        }
        match hit {
            None | Some(Hit::Frame) | Some(Hit::Confirmation) | Some(Hit::Back) | Some(Hit::Discard) => {
                Outcome::Nothing
            }
            Some(Hit::Close) if left => self.close(),
            Some(Hit::Header(b)) if left => self.button(b),
            Some(Hit::Name) => {
                if left && self.focus != Some(Field::Name) {
                    self.focus = Some(Field::Name);
                    self.name.focus();
                }
                Outcome::Nothing
            }
            Some(Hit::Description) => {
                if left && self.focus != Some(Field::Text) {
                    self.focus = Some(Field::Text);
                    self.text.focus();
                }
                Outcome::Nothing
            }
            Some(Hit::Icon(k)) => match button {
                MouseButton::Left => Outcome::OpenPicker(k),
                MouseButton::Right => {
                    self.set_icon(k, None);
                    Outcome::Nothing
                }
                _ => Outcome::Nothing,
            },
            Some(Hit::Component(i)) => {
                match button {
                    MouseButton::Left => self.restore(i),
                    MouseButton::Right => self.remove(i),
                    _ => {}
                }
                Outcome::Nothing
            }
            Some(Hit::Kind(kind)) if left => {
                self.toggle_kind(kind);
                Outcome::Nothing
            }
            Some(Hit::GridTick) if left => {
                self.toggle_grid();
                Outcome::Nothing
            }
            Some(Hit::Radio(absolute)) if left => {
                self.set_absolute(absolute);
                Outcome::Nothing
            }
            Some(Hit::Number(field)) => {
                if left && self.focus != Some(field) {
                    self.focus = Some(field);
                    self.field_mut(field).focus();
                }
                Outcome::Nothing
            }
            Some(Hit::Preview(i)) => {
                if shift && left && self.grid.on {
                    let at = self.preview_tiles(to_window(self.window(screen, ui_scale), point));
                    self.grid_click(at);
                } else if let Some(i) = i {
                    self.preview_take(i, button);
                }
                Outcome::Nothing
            }
            Some(Hit::Confirm) if left => self.confirm(false),
            _ => Outcome::Nothing,
        }
    }

    /// A window point (interface pixels) as the preview's tiles from the contents' middle, at the preview's view.
    fn preview_tiles(&self, p: (f64, f64)) -> [f64; 2] {
        let preview = self.preview_rect();
        let (view, scale) = self.view();
        let (middle_x, middle_y) = (preview[0] + preview[2] / 2.0, preview[1] + preview[3] / 2.0);
        [(p.0 - middle_x) / scale + view[0], (p.1 - middle_y) / scale + view[1]]
    }

    /// Whether a grid number field takes clicks and keys: with the grid on, and the absolute ones only when absolute.
    fn grid_field_open(&self, field: Field) -> bool {
        self.grid.on && (self.grid.absolute || !matches!(field, Field::AbsX | Field::AbsY))
    }

    /// The number of component rows: ten to a row, at least one.
    fn comp_rows(&self) -> usize {
        self.components.len().div_ceil(SLOTS_PER_ROW).max(1)
    }

    /// The layout's counts: the component rows and the filter kinds shown.
    fn layout(&self) -> (usize, usize) {
        (self.comp_rows(), self.kinds().len())
    }

    /// The field that is `field`.
    fn field_ref(&self, field: Field) -> &TextField {
        match field {
            Field::Name => &self.name,
            Field::Text => &self.text,
            Field::GridWidth => &self.grid.w,
            Field::GridHeight => &self.grid.h,
            Field::GridX => &self.grid.x,
            Field::GridY => &self.grid.y,
            Field::AbsX => &self.grid.ax,
            Field::AbsY => &self.grid.ay,
        }
    }

    /// The field that is `field`, mutably.
    fn field_mut(&mut self, field: Field) -> &mut TextField {
        match field {
            Field::Name => &mut self.name,
            Field::Text => &mut self.text,
            Field::GridWidth => &mut self.grid.w,
            Field::GridHeight => &mut self.grid.h,
            Field::GridX => &mut self.grid.x,
            Field::GridY => &mut self.grid.y,
            Field::AbsX => &mut self.grid.ax,
            Field::AbsY => &mut self.grid.ay,
        }
    }

    /// The state as the window has it now: the fields' texts put in, and the grid and its shift from the grid form.
    fn current(&self) -> BlueprintState {
        BlueprintState {
            name: self.name.text.clone(),
            text: self.text.text.clone(),
            grid: self.grid_now(),
            shift: self.shift_now(),
            ..self.state.clone()
        }
    }

    /// The save command for the window's state: a copy (`copy`) or the save itself.
    fn command(&self, copy: bool) -> Command {
        Command::BlueprintSave { q: self.info.q, slot: self.slot, path: self.path.clone(), copy, state: self.current() }
    }

    /// Whether a piece is taken out: its number is in the list of its kind (a module, its entity's).
    fn gone(&self, piece: &Piece) -> bool {
        let Some(n) = piece.number else { return false };
        let list = if piece.part == Part::Tile { &self.state.removed_tiles } else { &self.state.removed };
        list.binary_search(&n).is_ok()
    }

    /// Takes component `k`'s entities and floors out (`removing`) or brings them back.
    fn apply(&mut self, k: usize, removing: bool) {
        let Some(c) = self.components.get(k) else { return };
        let placed: Vec<(Part, Option<u32>)> = self
            .pieces
            .iter()
            .filter(|p| p.part != Part::Module && p.item == c.item && p.quality == c.quality)
            .map(|p| (p.part, p.number))
            .collect();
        if placed.is_empty() {
            log::debug!("blueprint window: {} is only modules, so nothing is taken out", c.item);
            return;
        }
        for (part, number) in placed {
            let Some(n) = number else { continue };
            let list = if part == Part::Tile { &mut self.state.removed_tiles } else { &mut self.state.removed };
            set_listed(list, n, removing);
        }
    }

    /// Takes all of a filter kind's entities or floors out (`removing`) or brings them back. Modules have none to do.
    fn set_kind(&mut self, kind: Kind, removing: bool) {
        let part = match kind {
            Kind::Modules => return,
            Kind::Entities => Part::Entity,
            Kind::Tiles => Part::Tile,
        };
        for piece in self.pieces.iter().filter(|p| p.part == part) {
            let Some(n) = piece.number else { continue };
            let list = if part == Part::Tile { &mut self.state.removed_tiles } else { &mut self.state.removed };
            set_listed(list, n, removing);
        }
    }
}

/// The scale of the preview, in interface pixels a tile: 64 (zoom 2) at most, and at most what gives a tile of margin
/// round the blueprint's `size` (tiles) inside `rect`. A size of 0 counts as 1.
pub fn preview_scale(size: [f64; 2], rect: [f64; 4]) -> f64 {
    let tiles = |v: f64| v.max(1.0) + 2.0;
    64.0f64.min(rect[2] / tiles(size[0])).min(rect[3] / tiles(size[1]))
}

/// Adds `n` to the sorted list when `present`, takes it out when not. The list stays sorted and without doubles.
fn set_listed(list: &mut Vec<u32>, n: u32, present: bool) {
    match (list.binary_search(&n), present) {
        (Err(at), true) => list.insert(at, n),
        (Ok(at), false) => {
            list.remove(at);
        }
        _ => {}
    }
}

/// A quality's name as the window keeps it: "normal" for an empty name or the normal quality.
fn normal_or(quality: &str) -> String {
    if quality.is_empty() { NORMAL.to_string() } else { quality.to_string() }
}

/// The level of a quality, for the order of the components: normal first, an unknown quality last.
fn quality_level(qualities: &[QualityInfo], quality: &str) -> u32 {
    let found = qualities.iter().find(|q| q.name == quality).map(|q| q.level);
    found.unwrap_or(if quality == NORMAL { 0 } else { u32::MAX })
}

/// Everything the blueprint holds, as pieces: each entity with an item (by its copy's row), each floor with an item,
/// and each module request.
fn pieces_of(info: &BlueprintInfo, clip: &Clip) -> Vec<Piece> {
    let entities = clip.entities.iter().enumerate().filter_map(|(i, entity)| {
        let (_, item, count) = info.entity_items.iter().find(|(proto, _, _)| *proto == entity.proto)?;
        Some(Piece {
            part: Part::Entity,
            number: clip.numbers.get(i).copied(),
            item: item.clone(),
            quality: normal_or(entity.quality.as_deref().unwrap_or("")),
            count: *count,
        })
    });
    let tiles = clip.tiles.iter().enumerate().filter_map(|(i, tile)| {
        let (_, item, count) = info.tile_items.iter().find(|(name, _, _)| *name == tile.name)?;
        Some(Piece {
            part: Part::Tile,
            number: clip.tile_numbers.get(i).copied(),
            item: item.clone(),
            quality: NORMAL.to_string(),
            count: *count,
        })
    });
    let modules = info.modules.iter().map(|(number, item, count, quality)| Piece {
        part: Part::Module,
        number: Some(*number),
        item: item.clone(),
        quality: normal_or(quality),
        count: *count,
    });
    entities.chain(tiles).chain(modules).collect()
}

/// The components: the pieces added up by item and quality, ordered by their total (the highest first), then by the
/// item's place in `items` (an item not in it last, by name), then by the quality's level.
fn components_of(pieces: &[Piece], items: &[Recipe], qualities: &[QualityInfo]) -> Vec<Component> {
    let mut totals: BTreeMap<(String, String), u32> = BTreeMap::new();
    for piece in pieces {
        *totals.entry((piece.item.clone(), piece.quality.clone())).or_default() += piece.count;
    }
    let mut list: Vec<Component> =
        totals.into_iter().map(|((item, quality), total)| Component { item, quality, total }).collect();
    list.sort_by_cached_key(|c| {
        let place = items.iter().position(|recipe| recipe.name == c.item).unwrap_or(usize::MAX);
        (Reverse(c.total), place, c.item.clone(), quality_level(qualities, &c.quality), c.quality.clone())
    });
    list
}

/// A window's place as `place` gives it: the origin and size of its rectangle in window pixels, and its scale.
pub(crate) type Place = ([f64; 4], f64);

/// A control's name in a hint is drawn in light blue, as the game draws its keys.
pub(crate) const CONTROL_COLOUR: [f32; 4] = [0.5, 0.81, 0.94, 1.0];
/// The words of a row that is off: white at half strength.
const HALF_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.5];
/// The ground of the preview's panel: plain, until the preview is drawn in it.
const PREVIEW_GROUND: [f32; 4] = [0.12, 0.12, 0.12, 1.0];
/// The item icon's box in the icon section (64 pixels), in interface pixels.
pub(crate) const ITEM_ICON: [f64; 4] = [28.0, 112.0, 64.0, 64.0];
/// The sections' boxes (interface pixels), from the table of places, and the middles of their labels.
const SECTION_X: f64 = 16.0;
const SECTION_WIDTH: f64 = 424.0;
const ICON_SECTION: [f64; 4] = [16.0, 81.0, 424.0, 104.0];
const DESCRIPTION_SECTION: [f64; 4] = [16.0, 193.0, 424.0, 160.0];
const SNAP_SECTION: [f64; 4] = [16.0, 361.0, 424.0, 156.0];
const ICON_LABEL: f64 = 98.0;
const DESCRIPTION_LABEL: f64 = 210.0;
const COMPONENTS_LABEL: f64 = 542.0;
const SNAP_LABEL: f64 = 378.0;
/// The middles of the snap to grid rows: the grid's size, its position, and the absolute and relative radio buttons.
const GRID_SIZE_MIDDLE: f64 = 406.0;
const GRID_POSITION_MIDDLE: f64 = 438.0;
const GRID_ABSOLUTE_MIDDLE: f64 = 470.0;
const GRID_RELATIVE_MIDDLE: f64 = 498.0;
/// A grid number field: 39 by 27, in the left column at x 300 and the right one at x 389.
const GRID_FIELD: [f64; 2] = [39.0, 27.0];
const GRID_COLUMNS: [f64; 2] = [300.0, 389.0];
/// The most characters a grid number takes, its sign included.
const GRID_DIGITS: usize = 5;
/// The notices for a grid that can't be saved, by their keys in the locale's top level (see `Outcome::Refused`).
const INVALID_GRID: &str = "invalid-snap-to-grid-value";
const GRID_SIZE_MULTIPLE: &str = "snap-to-grid-value-has-to-be-multiple";
const GRID_POSITION_MULTIPLE: &str = "grid-position-value-has-to-be-multiple";
/// The middle of the "Filters" label, under the section's top.
const FILTERS_LABEL: f64 = 17.0;
/// The space the description's text and a green button's word keep from their boxes' sides.
const TEXT_PADDING: f64 = 16.0;
/// The space the green button's word takes beyond the word itself, in interface pixels.
const BUTTON_PADDING: f64 = 36.0;
/// The size of a header button's picture, in interface pixels.
const PICTURE: f64 = 20.0;
/// The distance between two lines of a hint, in interface pixels.
const HINT_STEP: f64 = 14.0;
/// The space between two lines of text, as a share of their size.
const LINE_SHARE: f32 = 1.2;

/// One run of a hint: its text, and whether it is a control's name (drawn in light blue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub control: bool,
}

/// The `[control-keys]` name of a control's placeholder (`CONTROL_LEFT_CLICK` and the like), if it has one.
pub fn control_key(name: &str) -> Option<&'static str> {
    match name {
        "CONTROL_LEFT_CLICK" => Some("mouse-button-1"),
        "CONTROL_RIGHT_CLICK" => Some("mouse-button-2"),
        _ => None,
    }
}

/// Splits a hint into runs. A `__NAME__` placeholder that `name` gives a text for becomes a control's run; any other
/// text, including a placeholder `name` does not know, stays as plain text.
pub fn hint_runs(text: &str, name: impl Fn(&str) -> Option<String>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("__") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("__") else { break };
        match name(&after[..end]) {
            Some(known) => {
                push_run(&mut runs, &rest[..start], false);
                push_run(&mut runs, &known, true);
            }
            None => push_run(&mut runs, &rest[..start + 2 + end + 2], false),
        }
        rest = &after[end + 2..];
    }
    push_run(&mut runs, rest, false);
    runs
}

/// Adds `text` to the runs, joining it to the last run when both are of the same kind.
fn push_run(runs: &mut Vec<Run>, text: &str, control: bool) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.control == control => last.text.push_str(text),
        _ => runs.push(Run { text: text.to_string(), control }),
    }
}

/// A word of a hint on its line: its text, whether it is a control's name, and its left edge in interface pixels from
/// the hint's left.
#[derive(Debug, Clone, PartialEq)]
struct Word {
    text: String,
    control: bool,
    x: f64,
}

/// The hint's runs laid out in lines `width` wide, word by word (a word moves to the next line when it would pass the
/// width, unless it starts the line).
fn wrap_runs(ui: &mut Ui, font: &FontStyle, runs: &[Run], width: f64) -> Vec<Vec<Word>> {
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    let mut x = 0.0;
    for run in runs {
        for word in run.text.split_inclusive(' ') {
            let w = f64::from(ui.text_width(font, font.size, word));
            if x > 0.0 && x + w > width {
                lines.push(Vec::new());
                x = 0.0;
            }
            if let Some(line) = lines.last_mut() {
                line.push(Word { text: word.to_string(), control: run.control, x });
            }
            x += w;
        }
    }
    lines
}

/// The lines of a description that fit: the text wrapped by `wrap`, with a cursor after its last character while it is
/// typed. At most `max` lines: the first ones, or while typed the last ones, so that the cursor stays in view.
pub fn description_lines(text: &str, typing: bool, max: usize, wrap: impl FnOnce(&str) -> Vec<String>) -> Vec<String> {
    let mut shown = text.to_string();
    if typing {
        shown.push('|');
    }
    let mut lines = wrap(&shown);
    if typing {
        let skip = lines.len().saturating_sub(max);
        lines.drain(..skip);
    } else {
        lines.truncate(max);
    }
    lines
}

/// The part of a name that fits in `width`, cut on a character's boundary. While `typing` the end of the name stays,
/// so the cursor is in view; else its start. `measure` gives a text's width.
pub fn fit_name(text: &str, width: f64, typing: bool, mut measure: impl FnMut(&str) -> f64) -> String {
    if measure(text) <= width {
        return text.to_string();
    }
    let mut bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    bounds.push(text.len());
    if typing {
        // The longest end of the name is the one from its first start whose rest fits.
        let start = bounds.iter().copied().find(|&i| measure(&text[i..]) <= width).unwrap_or(text.len());
        text[start..].to_string()
    } else {
        let end = bounds.iter().rev().copied().find(|&i| measure(&text[..i]) <= width).unwrap_or(0);
        text[..end].to_string()
    }
}

/// The icon in icon slot `index` (1 to 4): the one whose own index says so, not the one at that place in the list.
pub fn icon_in(icons: &[BlueprintIcon], index: u32) -> Option<&BlueprintIcon> {
    icons.iter().find(|icon| icon.index == index)
}

/// A button word's colour in the state drawn: disabled, hovered, or normal. White where the style gives none.
pub(crate) fn word_colour(colours: &ButtonFontColours, disabled: bool, hovered: bool) -> [f32; 4] {
    let colour = if disabled {
        colours.disabled
    } else if hovered {
        colours.hovered
    } else {
        colours.normal
    };
    colour.unwrap_or(WHITE)
}

/// The small button behind the pencil: the game's mini button aligned to the text, else its plain mini button.
pub(crate) fn mini_button(gui: &GuiDb) -> Option<&ButtonStyle> {
    gui.buttons.get("mini_button_aligned_to_text_vertically_when_centered").or_else(|| gui.buttons.get("mini_button"))
}

/// A section's box: the game's bordered frame (no picture of its own, only its border), at `rect` (interface pixels).
pub(crate) fn section_box(ui: &mut Ui, out: &mut Vec<UiQuad>, gui: &GuiDb, place: Place, rect: [f64; 4]) {
    if let Some(frame) = gui.frames.get("bordered_frame") {
        look_at(ui, out, &frame.look, place, rect);
    }
}

/// The dark strip behind a row of slots, at `rect` (interface pixels), exactly as large as the slots.
pub(crate) fn slot_strip(ui: &mut Ui, out: &mut Vec<UiQuad>, gui: &GuiDb, place: Place, rect: [f64; 4]) {
    if let Some(frame) = gui.frames.get("deep_frame_in_shallow_frame") {
        look_at(ui, out, &frame.look, place, rect);
    }
}

/// The header button's style and picture (the game's own names) for `button`.
fn header_look(button: Button) -> (&'static str, &'static str) {
    match button {
        Button::NewContents => ("tool_button_blue", "reassign"),
        Button::Copy => ("tool_button", "copy"),
        Button::Upgrade => ("tool_button_green", "upgrade_blueprint"),
        Button::Parametrise => ("tool_button_green", "parametrise"),
        Button::Export => ("tool_button", "export_slot"),
        Button::Delete => ("tool_button_red", "trash"),
    }
}

/// The locale key of a header button's tooltip, in the `[gui]` section.
fn header_tip(button: Button) -> &'static str {
    match button {
        Button::NewContents => "reassign-blueprint",
        Button::Copy => "copy-this",
        Button::Upgrade => "upgrade-blueprint-tooltip",
        Button::Parametrise => "parametrise-blueprint-tooltip",
        Button::Export => "export-to-string",
        Button::Delete => "destroy-blueprint",
    }
}

/// The locale key of a filter's label, in the `[gui]` section.
fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Modules => "blueprint-include-modules",
        Kind::Entities => "blueprint-include-entities",
        Kind::Tiles => "blueprint-include-tiles",
    }
}

/// Whether a header button does nothing yet, so its picture is drawn in the disabled look.
fn header_idle(button: Button) -> bool {
    matches!(button, Button::Upgrade | Button::Parametrise)
}

/// The name's font and its size in interface pixels: `heading-2`, or else the dialogs' title font at 15.
pub(crate) fn name_font(gui: &GuiDb) -> Option<(&FontStyle, f32)> {
    if let Some(font) = gui.fonts.get("heading-2") {
        return Some((font, font.size));
    }
    gui.fonts.get("heading-1").map(|font| (font, 15.0))
}

/// Draws `text` in `font` of `size` interface pixels, at `at` (interface pixels), its middle on `at`'s height and
/// aligned by `align` on its x.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_in(
    ui: &mut Ui,
    renderer: &mut Renderer,
    out: &mut Vec<UiQuad>,
    font: &FontStyle,
    size: f32,
    place: Place,
    at: [f64; 2],
    align: Align,
    colour: [f32; 4],
    text: &str,
) {
    let p = to_screen(place, [at[0], at[1], 0.0, 0.0]);
    let em = size * place.1 as f32;
    ui.text(renderer, out, font, em, text, TextAt { x: p[0], y: p[1], align, middle: true }, colour, 0.0);
}

/// A section's label: the bold font in the title colour, at `at` (interface pixels).
pub(crate) fn section_label(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    place: Place,
    at: [f64; 2],
    text: &str,
) {
    if let Some(font) = gui.fonts.get("default-bold") {
        text_in(ui, renderer, out, font, font.size, place, at, Align::Left, TITLE_COLOUR, text);
    }
}

/// The look of a rectangle (interface pixels) in a style's look, at the window's place.
pub(crate) fn look_at(ui: &mut Ui, out: &mut Vec<UiQuad>, look: &Look, place: Place, rect: [f64; 4]) {
    ui.look(out, look, to_screen(place, rect), place.1);
}

impl Open {
    /// The name as it is drawn: the name, or `<Unnamed blueprint>` (the game's words) when it is empty.
    fn name_text(&self, words: &Words) -> String {
        if self.name.text.is_empty() {
            format!("<{}>", words.ui("gui-blueprint", "unnamed-blueprint"))
        } else {
            self.name.text.clone()
        }
    }

    /// Measures the name's text and the green button's word, into `name_w` and `button_w` (interface pixels). The
    /// window calls this when it opens and before each drawing, so that a click before the first drawn frame counts.
    pub fn measure(&mut self, ui: &mut Ui, gui: &GuiDb, words: &Words) {
        let name = self.name_text(words);
        self.name_w = name_font(gui).map_or(0.0, |(font, size)| f64::from(ui.text_width(font, size, &name)));
        let key = if self.is_new() { "create-blueprint" } else { "commit-blueprint" };
        let word = words.ui("gui-blueprint", key).to_string();
        let text = gui
            .buttons
            .get("confirm_button")
            .and_then(|style| gui.fonts.get(&style.font))
            .map_or(0.0, |font| f64::from(ui.text_width(font, font.size, &word)));
        self.button_w = text + BUTTON_PADDING;
    }

    /// The place (interface pixels) of a hit's part, for a tooltip's anchor: a header button or a component.
    pub fn hit_rect(&self, hit: Hit) -> Option<[f64; 4]> {
        match hit {
            Hit::Header(button) => self.header_rects().into_iter().find(|(b, _)| *b == button).map(|(_, r)| r),
            Hit::Component(i) => (i < self.components.len()).then(|| component_slot(i)),
            _ => None,
        }
    }

    /// What a hit's tooltip shows: a header button's text, or a component's item.
    pub fn tip_subject(&self, hit: Hit, words: &Words) -> Option<Subject> {
        match hit {
            Hit::Header(button) => Some(Subject::Text(words.ui("gui", header_tip(button)).to_string())),
            Hit::Component(i) => {
                self.components.get(i).map(|c| Subject::Item(ItemId::new(c.item.as_str(), c.quality.as_str())))
            }
            _ => None,
        }
    }
}

/// Draws the blueprint window, and its confirmation when it asks, into `out`. `place` and `confirm` are the windows'
/// places (see `place` and `confirm_place`), and `hit` is what the mouse is over.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    words: &Words,
    open: &Open,
    place: Place,
    confirm: Place,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let s = place.1;
    let screen = |rect: [f64; 4]| to_screen(place, rect);
    let window = screen([0.0, 0.0, WIDTH, HEIGHT]);
    let (left, right) = open.panels();
    let (left_header, right_header) = open.headers();
    inventory::frame(ui, out, gui, window, &[screen(left), screen(right)], s);
    let title_key = if open.is_new() { "new-blueprint" } else { "existing-blueprint" };
    let title = words.ui("gui-blueprint", title_key).to_string();
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [window[0] + 12.0 * s, window[1] + inventory::TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, &title, TITLE_COLOUR, s);
    }
    let mut glow = None;
    inventory::close_button(ui, out, gui, &mut glow, screen(open.close_box()), hit == Some(Hit::Close), s);

    // The panels' headers: a darker strip behind the name and its buttons, and behind "Preview".
    if let Some(frame) = gui.frames.get("subheader_frame") {
        look_at(ui, out, &frame.look, place, left_header);
        look_at(ui, out, &frame.look, place, right_header);
    }

    // The name: its field while it is typed in (the end of it shows), else its start, cut to its room.
    let (name_box, pencil_box) = open.name_areas();
    if open.focus == Some(Field::Name) {
        if let Some(style) = gui.fields.get("search_popup_textfield") {
            look_at(ui, out, &style.active, place, name_box);
            if let Some(font) = gui.fonts.get(&style.font) {
                let room = name_box[2] - TEXT_PADDING / 2.0;
                let shown = fit_name(&open.name.text, room, true, |t| f64::from(ui.text_width(font, font.size, t)));
                inventory::field_text(ui, renderer, font, out, screen(name_box), &shown, true, s);
            }
        }
    } else if let Some((font, size)) = name_font(gui) {
        let room = open.name_width();
        let shown = fit_name(&open.name_text(words), room, false, |t| f64::from(ui.text_width(font, size, t)));
        let at = [name_box[0], name_box[1] + name_box[3] / 2.0];
        text_in(ui, renderer, out, font, size, place, at, Align::Left, TITLE_COLOUR, &shown);
    }
    // The pencil stands on the game's mini button.
    if let Some(style) = mini_button(gui) {
        look_at(ui, out, &style.normal, place, pencil_box);
    }
    if let Some(picture) = gui.sprites.get("rename_icon") {
        inventory::centred(ui, out, &inventory::fit(picture, PENCIL - 4.0), screen(pencil_box), s, 1.0);
    }
    for (button, rect) in open.header_rects() {
        let (style_name, picture) = header_look(button);
        let Some(style) = gui.buttons.get(style_name) else { continue };
        let look = if header_idle(button) {
            &style.disabled
        } else if hit == Some(Hit::Header(button)) {
            &style.hovered
        } else {
            &style.normal
        };
        look_at(ui, out, look, place, rect);
        if let Some(layer) = gui.sprites.get(picture) {
            inventory::centred(ui, out, &inventory::fit(layer, PICTURE), screen(rect), s, 1.0);
        }
    }

    // The preview's header. The hint goes on its line after "Preview" when it fits there, else wrapped below it.
    let header_middle = right_header[1] + right_header[3] / 2.0;
    let mut hint_start = right_header[0] + 12.0;
    if let Some((font, size)) = name_font(gui) {
        let preview = words.ui("gui", "blueprint-preview").to_string();
        let at = [right_header[0] + 12.0, header_middle];
        text_in(ui, renderer, out, font, size, place, at, Align::Left, TITLE_COLOUR, &preview);
        hint_start += f64::from(ui.text_width(font, size, &preview)) + 12.0;
    }
    let hint = words.ui("gui", "blueprint-preview-hint-generic").to_string();
    let runs = hint_runs(&hint, |key| control_key(key).map(|k| words.ui("control-keys", k).to_string()));
    let hint_font = gui.fonts.get("default");
    let mut hint_lines: Vec<Vec<Word>> = Vec::new();
    let mut on_header = false;
    if let Some(font) = hint_font {
        let room = right_header[0] + right_header[2] - 12.0 - hint_start;
        let line = wrap_runs(ui, font, &runs, room);
        on_header = line.len() <= 1;
        hint_lines = if on_header { line } else { wrap_runs(ui, font, &runs, RIGHT_PANEL_WIDTH - 24.0) };
    }

    // The ground starts directly under the header, so the hint's lines wrapped below go over it.
    if let Some(white) = ui.white(renderer) {
        Ui::fill(out, screen(open.preview_rect()), white, PREVIEW_GROUND);
    }
    if let Some(font) = hint_font {
        for (i, line) in hint_lines.iter().enumerate() {
            for word in line {
                let colour = if word.control { CONTROL_COLOUR } else { WHITE };
                let at = if on_header {
                    [hint_start + word.x, header_middle]
                } else {
                    let y = PANEL_TOP + HEADER_HEIGHT + 12.0 + HINT_STEP * i as f64 + HINT_STEP / 2.0;
                    [RIGHT_PANEL_X + 12.0 + word.x, y]
                };
                text_in(ui, renderer, out, font, font.size, place, at, Align::Left, colour, &word.text);
            }
        }
    }

    // The icon: the item's own icon at 64, the blueprint's icons over it, and the four slots with their icons.
    // The window's data has no name for the item (`BlueprintInfo` carries none), so the blueprint's icon is drawn.
    section_box(ui, out, gui, place, ICON_SECTION);
    let icon_title = words.ui("gui-blueprint", "icon").to_string();
    section_label(ui, renderer, gui, out, place, [28.0, ICON_LABEL], &icon_title);
    if let Some(layer) = gui.icons.get("blueprint").and_then(|l| l.first()) {
        inventory::centred(ui, out, &inventory::fit(layer, ITEM_ICON[2]), screen(ITEM_ICON), s, 1.0);
    }
    for (rect, icon) in open.big_icons() {
        if let Some(layers) = gui.signal_icons.get(&signal_key(&icon.kind, &icon.name)) {
            let scale = s * rect[2] / BIG_ICONS[0][2];
            ui.icon(out, layers, [screen(rect)[0], screen(rect)[1]], scale, 1.0);
        }
    }
    slot_strip(ui, out, gui, place, [ICON_SLOTS_X, ICON_SLOTS_TOP, ICON_SLOT * f64::from(ICONS), ICON_SLOT]);
    for n in 1..=ICONS {
        let slot = icon_slot(n);
        if let Some(style) = gui.buttons.get("inventory_slot") {
            let look = if hit == Some(Hit::Icon(n)) { &style.hovered } else { &style.normal };
            look_at(ui, out, look, place, slot);
        }
        let layers = icon_in(&open.state.icons, n).and_then(|i| gui.signal_icons.get(&signal_key(&i.kind, &i.name)));
        if let Some(layers) = layers {
            ui.icon_in_slot(out, layers, screen(slot), s);
        }
    }

    // The description: a section, then the text field's look, the text wrapped in it (in black, as the name field's),
    // and the cursor while it is typed in.
    section_box(ui, out, gui, place, DESCRIPTION_SECTION);
    let description_title = words.ui("gui-blueprint", "description").to_string();
    section_label(ui, renderer, gui, out, place, [28.0, DESCRIPTION_LABEL], &description_title);
    if let Some(style) = gui.fields.get("search_popup_textfield") {
        let focused = open.focus == Some(Field::Text);
        look_at(ui, out, if focused { &style.active } else { &style.default }, place, open.description_rect());
        if let Some(font) = gui.fonts.get(&style.font) {
            let width = (DESCRIPTION[2] - TEXT_PADDING) as f32;
            let step = f64::from(font.size * LINE_SHARE);
            let max = ((DESCRIPTION[3] - 8.0) / step).floor().max(0.0) as usize;
            let lines = description_lines(&open.text.text, focused, max, |t| ui.wrap(font, font.size, t, width));
            for (i, line) in lines.iter().enumerate() {
                let at = [DESCRIPTION[0] + 8.0, DESCRIPTION[1] + 8.0 + step * i as f64];
                text_in(ui, renderer, out, font, font.size, place, at, Align::Left, BLACK, line);
            }
        }
    }

    // The components: the rows of ten slots, empty ones too. What is left of a component is its count; a count of 0
    // has the red look and shows "0".
    let rows = open.comp_rows().max(1);
    section_box(
        ui,
        out,
        gui,
        place,
        [SECTION_X, COMPONENTS_TOP, SECTION_WIDTH, COMPONENTS_HEIGHT + ROW_GROWTH * (rows - 1) as f64],
    );
    let components_title = words.ui("gui-blueprint", "components").to_string();
    section_label(ui, renderer, gui, out, place, [28.0, COMPONENTS_LABEL], &components_title);
    let strip = [COMPONENTS_SLOTS_X, COMPONENTS_SLOTS_TOP, ICON_SLOT * SLOTS_PER_ROW as f64, ICON_SLOT * rows as f64];
    slot_strip(ui, out, gui, place, strip);
    for i in 0..rows * SLOTS_PER_ROW {
        let slot = component_slot(i);
        let component = open.components.get(i);
        let left = open.count(i);
        let empty = component.is_some() && left == 0;
        let look_name = if empty { "red_slot_button" } else { "inventory_slot" };
        if let Some(style) = gui.buttons.get(look_name) {
            let look = if hit == Some(Hit::Component(i)) { &style.hovered } else { &style.normal };
            look_at(ui, out, look, place, slot);
        }
        if let Some(c) = component {
            let layers = gui.icons.get(&c.item).map_or(&[][..], Vec::as_slice);
            ui.item_in_slot(renderer, out, gui, &c.item, layers, screen(slot), s, left, Some(c.quality.as_str()));
            if empty {
                let p = screen(slot);
                count_text(ui, renderer, gui, out, [p[0] + SLOT_INSET * s, p[1] + SLOT_INSET * s], s, "0");
            }
        }
    }

    // The filters: a section only when the blueprint has modules or floors, with a tick box and a label for each kind.
    let kinds = open.kinds();
    let filters = filters_top(rows);
    if !kinds.is_empty() {
        let height = FILTERS_HEAD + FILTERS_STEP * kinds.len() as f64;
        section_box(ui, out, gui, place, [SECTION_X, filters, SECTION_WIDTH, height]);
        let filters_title = words.ui("gui-blueprint", "filters").to_string();
        section_label(ui, renderer, gui, out, place, [28.0, filters + FILTERS_LABEL], &filters_title);
        for (kind, rect) in open.kind_boxes() {
            checkbox(ui, out, gui, screen(rect), open.kind_on(kind), hit == Some(Hit::Kind(kind)), s);
            if let Some(font) = gui.fonts.get("default") {
                let label = words.ui("gui", kind_key(kind)).to_string();
                let at = [rect[0] + rect[2] + 6.0, rect[1] + rect[3] / 2.0];
                text_in(ui, renderer, out, font, font.size, place, at, Align::Left, WHITE, &label);
            }
        }
    }

    draw_grid(ui, renderer, gui, words, open, place, hit, out);

    // The green button: the create or the save, in the disabled look while a save is on its way.
    if let Some(style) = gui.buttons.get("confirm_button") {
        let look = if open.waiting {
            &style.disabled
        } else if hit == Some(Hit::Confirm) {
            &style.hovered
        } else {
            &style.normal
        };
        let r = open.confirm_button();
        look_at(ui, out, look, place, r);
        if let Some(font) = gui.fonts.get(&style.font) {
            let key = if open.is_new() { "create-blueprint" } else { "commit-blueprint" };
            let word = words.ui("gui-blueprint", key).to_string();
            let at = [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
            let colour = word_colour(&style.font_colours, open.waiting, hit == Some(Hit::Confirm));
            text_in(ui, renderer, out, font, font.size, place, at, Align::Centre, colour, &word);
        }
    }

    if open.asking {
        let question = words.ui("", "generic-unconfirmed-changes");
        let discard = words.ui("", "discard-changes");
        let (back, discard_hit) = (hit == Some(Hit::Back), hit == Some(Hit::Discard));
        draw_question(ui, renderer, gui, words, confirm, CONFIRM_WIDTH, question, discard, back, discard_hit, out);
    }
}

/// The snap to grid section: its tick box and title, the rows of the size and the position with their fields, and the
/// absolute and relative radio buttons, the absolute row with its two fields. The rows of a grid that is off are at half
/// strength.
#[allow(clippy::too_many_arguments)]
fn draw_grid(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    words: &Words,
    open: &Open,
    place: Place,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let s = place.1;
    section_box(ui, out, gui, place, SNAP_SECTION);
    let title = words.ui("gui-blueprint", "snap-to-grid").to_string();
    section_label(ui, renderer, gui, out, place, [50.0, SNAP_LABEL], &title);
    checkbox(
        ui,
        out,
        gui,
        to_screen(place, [28.0, SNAP_LABEL - 7.0, 14.0, 14.0]),
        open.grid.on,
        hit == Some(Hit::GridTick),
        s,
    );

    let colour = if open.grid.on { WHITE } else { HALF_WHITE };
    let size_word = words.ui("gui-blueprint", "grid-size").to_string();
    let position_word = words.ui("gui-blueprint", "grid-position").to_string();
    let absolute_word = words.ui("gui-blueprint", "absolute-snapping").to_string();
    let relative_word = words.ui("gui-blueprint", "relative-snapping").to_string();
    let width_label = format!("{}:", words.ui("gui-blueprint", "width"));
    let height_label = format!("{}:", words.ui("gui-blueprint", "height"));
    if let Some(font) = gui.fonts.get("default") {
        let mut say = |at: [f64; 2], align: Align, text: &str| {
            text_in(ui, renderer, out, font, font.size, place, at, align, colour, text);
        };
        say([28.0, GRID_SIZE_MIDDLE], Align::Left, &size_word);
        say([28.0, GRID_POSITION_MIDDLE], Align::Left, &position_word);
        say([48.0, GRID_ABSOLUTE_MIDDLE], Align::Left, &absolute_word);
        say([48.0, GRID_RELATIVE_MIDDLE], Align::Left, &relative_word);
        // A field's label ends 6 before its field.
        let label_at = |field: Field| grid_field_rect(field).map(|r| [r[0] - 6.0, r[1] + r[3] / 2.0]);
        for (field, text) in [
            (Field::GridWidth, width_label.as_str()),
            (Field::GridHeight, height_label.as_str()),
            (Field::GridX, "X:"),
            (Field::GridY, "Y:"),
            (Field::AbsX, "X:"),
            (Field::AbsY, "Y:"),
        ] {
            if let Some(at) = label_at(field) {
                say(at, Align::Right, text);
            }
        }
    }
    for field in [Field::GridWidth, Field::GridHeight, Field::GridX, Field::GridY, Field::AbsX, Field::AbsY] {
        if let Some(rect) = grid_field_rect(field) {
            draw_grid_field(ui, renderer, gui, out, place, open, field, rect);
        }
    }

    if let Some(check) = gui.radio.as_ref() {
        for absolute in [true, false] {
            let hovered = hit == Some(Hit::Radio(absolute));
            let on = open.radio_on(absolute);
            check_look(ui, out, check, to_screen(place, grid_radio_box(absolute)), on, hovered, s);
        }
    }
}

/// One grid number field at `rect` (interface pixels): its look (disabled when it takes no clicks, active while it has
/// the keyboard), its number at the right, 6 from the edge, and the typing cursor after it while it has the keyboard.
#[allow(clippy::too_many_arguments)]
fn draw_grid_field(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    place: Place,
    open: &Open,
    field: Field,
    rect: [f64; 4],
) {
    let Some(style) = gui.fields.get("textbox") else { return };
    let focused = open.focus == Some(field);
    let look = if !open.grid_field_open(field) {
        &style.disabled
    } else if focused {
        &style.active
    } else {
        &style.default
    };
    look_at(ui, out, look, place, rect);
    let Some(font) = gui.fonts.get(&style.font) else { return };
    let text = open.field_ref(field).text.clone();
    let right = rect[0] + rect[2] - 6.0;
    text_in(ui, renderer, out, font, font.size, place, [right, rect[1] + rect[3] / 2.0], Align::Right, BLACK, &text);
    if focused && let Some(white) = ui.white(renderer) {
        let r = to_screen(place, rect);
        let s = place.1;
        let x = r[0] + r[2] - 6.0 * s;
        Ui::fill(out, [x, r[1] + 4.0 * s, s, r[3] - 8.0 * s], white, BLACK);
    }
}

/// The confirmation: its frame, its `question`, and its two buttons: back to the window (`back` hovered), or `discard`
/// (`discard_hovered`). The book's delete question is drawn by it too.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_question(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    words: &Words,
    confirm: Place,
    width: f64,
    question: &str,
    discard: &str,
    back_hovered: bool,
    discard_hovered: bool,
    out: &mut Vec<UiQuad>,
) {
    let s = confirm.1;
    let (panel, back, red) = confirm_rects(width);
    let window = to_screen(confirm, [0.0, 0.0, width, CONFIRM_HEIGHT]);
    inventory::frame(ui, out, gui, window, &[to_screen(confirm, panel)], s);
    let title = words.ui("gui", "confirmation").to_string();
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [window[0] + 12.0 * s, window[1] + inventory::TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, &title, TITLE_COLOUR, s);
    }
    if let Some(font) = gui.fonts.get("default") {
        let at = [panel[0] + 8.0, panel[1] + panel[3] / 2.0];
        text_in(ui, renderer, out, font, font.size, confirm, at, Align::Left, WHITE, question);
    }
    let buttons = [
        ("back_button", back, back_hovered, words.ui("gui", "cancel")),
        ("red_confirm_button", red, discard_hovered, discard),
    ];
    for (style_name, rect, hovered, word) in buttons {
        let Some(style) = gui.buttons.get(style_name) else { continue };
        let look = if hovered { &style.hovered } else { &style.normal };
        look_at(ui, out, look, confirm, rect);
        if let Some(font) = gui.fonts.get(&style.font) {
            let at = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
            let colour = word_colour(&style.font_colours, false, hovered);
            text_in(ui, renderer, out, font, font.size, confirm, at, Align::Centre, colour, word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stub for the control names: the two mouse buttons, as the game's `[control-keys]` gives them.
    fn names(key: &str) -> Option<String> {
        control_key(key).map(|k| format!("[{k}]"))
    }

    fn run(text: &str, control: bool) -> Run {
        Run { text: text.to_string(), control }
    }

    #[test]
    fn a_hint_with_both_placeholders_splits_into_plain_and_control_runs() {
        let hint = "__CONTROL_RIGHT_CLICK__ alpha, __CONTROL_LEFT_CLICK__ beta.";
        assert_eq!(
            hint_runs(hint, names),
            vec![
                run("[mouse-button-2]", true),
                run(" alpha, ", false),
                run("[mouse-button-1]", true),
                run(" beta.", false),
            ]
        );
    }

    #[test]
    fn a_hint_with_no_placeholder_is_one_plain_run() {
        assert_eq!(hint_runs("gamma delta.", names), vec![run("gamma delta.", false)]);
        assert_eq!(hint_runs("", names), Vec::<Run>::new());
    }

    #[test]
    fn an_unknown_placeholder_stays_as_it_is() {
        assert_eq!(
            hint_runs("zeta __CONTROL_MIDDLE_CLICK__ eta __CONTROL_LEFT_CLICK__.", names),
            vec![run("zeta __CONTROL_MIDDLE_CLICK__ eta ", false), run("[mouse-button-1]", true), run(".", false),]
        );
    }

    #[test]
    fn a_description_is_cut_to_the_lines_that_fit_with_a_cursor_while_typed() {
        // A stub wrap: four characters to a line.
        let wrap = |t: &str| -> Vec<String> {
            t.chars().collect::<Vec<char>>().chunks(4).map(|c| c.iter().collect()).collect()
        };
        assert_eq!(description_lines("abcdefghij", false, 2, wrap), vec!["abcd", "efgh"]);
        assert_eq!(description_lines("abcdefghij", false, 5, wrap), vec!["abcd", "efgh", "ij"]);
        assert_eq!(description_lines("abcdefghij", true, 5, wrap), vec!["abcd", "efgh", "ij|"]);
        assert_eq!(description_lines("", false, 3, wrap), Vec::<String>::new());
    }

    #[test]
    fn while_typed_a_description_shows_its_last_lines() {
        let wrap = |t: &str| -> Vec<String> {
            t.chars().collect::<Vec<char>>().chunks(4).map(|c| c.iter().collect()).collect()
        };
        assert_eq!(description_lines("abcdefghij", true, 2, wrap), vec!["efgh", "ij|"]);
        assert_eq!(description_lines("abcdefghij", false, 2, wrap), vec!["abcd", "efgh"]);
    }

    #[test]
    fn a_name_too_wide_is_cut_on_a_character_boundary_from_the_start_or_the_end() {
        // Each character is 10 wide; "é" and "ö" are two bytes each.
        let measure = |t: &str| t.chars().count() as f64 * 10.0;
        assert_eq!(fit_name("héllo wörld", 50.0, false, measure), "héllo");
        assert_eq!(fit_name("héllo wörld", 50.0, true, measure), "wörld");
        assert_eq!(fit_name("héllo", 50.0, false, measure), "héllo", "a name that fits is kept whole");
        assert_eq!(fit_name("ööö", 15.0, false, measure), "ö", "a cut never splits a character");
    }

    #[test]
    fn an_icon_is_found_by_its_index_not_its_place_in_the_list() {
        let icon = BlueprintIcon { index: 2, kind: "item".into(), name: "gear".into(), quality: "normal".into() };
        let icons = [icon];
        assert_eq!(icon_in(&icons, 1), None, "slot 1 is empty");
        assert_eq!(icon_in(&icons, 2).map(|i| i.name.as_str()), Some("gear"));
    }
    use unleashed_protocol::{BlueprintGrid, ClipEntity, ClipTile};

    /// The screen the window is tested on: the game's 1856 by 1016 at scale 1.
    const SCREEN: (u32, u32) = (1856, 1016);

    fn recipe(name: &str) -> Recipe {
        Recipe {
            name: name.into(),
            energy: 0.0,
            group: String::new(),
            group_order: String::new(),
            subgroup: String::new(),
            subgroup_order: String::new(),
            order: String::new(),
            ingredients: Vec::new(),
            products: Vec::new(),
        }
    }

    fn items() -> Vec<Recipe> {
        vec![recipe("belt"), recipe("assembler"), recipe("floor-tile")]
    }

    fn qualities() -> Vec<QualityInfo> {
        vec![
            QualityInfo { name: "normal".into(), level: 1, unlocked: true },
            QualityInfo { name: "uncommon".into(), level: 2, unlocked: true },
        ]
    }

    fn icon(index: u32, kind: &str, name: &str) -> BlueprintIcon {
        BlueprintIcon { index, kind: kind.into(), name: name.into(), quality: "normal".into() }
    }

    /// A blueprint in slot 3 (save 7): a belt, a belt of uncommon quality, an assembler with two modules and a floor.
    /// Entities are numbered 1, 2 and 3, the floor 1.
    fn sample() -> (BlueprintInfo, Clip) {
        let info = BlueprintInfo {
            q: 7,
            slot: 3,
            name: "Old".into(),
            entity_items: vec![(1, "belt".into(), 1), (2, "assembler".into(), 1)],
            tile_items: vec![("stone-path".into(), "floor-tile".into(), 1)],
            modules: vec![(3, "module".into(), 2, "normal".into())],
            ..Default::default()
        };
        let clip = Clip {
            entities: vec![
                ClipEntity { proto: 1, ..Default::default() },
                ClipEntity { proto: 1, quality: Some("uncommon".into()), ..Default::default() },
                ClipEntity { proto: 2, ..Default::default() },
            ],
            tiles: vec![ClipTile { name: "stone-path".into(), ..Default::default() }],
            numbers: vec![1, 2, 3],
            tile_numbers: vec![1],
            ..Default::default()
        };
        (info, clip)
    }

    /// The sample with one icon, in slot 3, open as a blueprint in a slot.
    fn open() -> Open {
        let (mut info, clip) = sample();
        info.icons = vec![icon(1, "item", "iron-plate")];
        Open::new(info, clip, &items(), &qualities())
    }

    /// The sample with no icon, as a new blueprint.
    fn open_new_without_icon() -> Open {
        let (mut info, clip) = sample();
        info.slot = -1;
        Open::new(info, clip, &items(), &qualities())
    }

    /// The centre of an interface rectangle on the screen, for a window open as `open` is.
    fn at(open: &Open, rect: [f64; 4]) -> (f64, f64) {
        let shown = to_screen(open.window(SCREEN, 1.0), rect);
        (shown[0] + shown[2] / 2.0, shown[1] + shown[3] / 2.0)
    }

    /// The centre of an interface rectangle of the confirmation on the screen.
    fn at_confirm(rect: [f64; 4]) -> (f64, f64) {
        let shown = to_screen(confirm_place(SCREEN, 1.0), rect);
        (shown[0] + shown[2] / 2.0, shown[1] + shown[3] / 2.0)
    }

    /// A press at the centre of a window rectangle (interface pixels).
    fn click(open: &mut Open, rect: [f64; 4], button: MouseButton) -> Outcome {
        let point = at(open, rect);
        open.press(point, button, SCREEN, 1.0, false)
    }

    fn left(open: &mut Open, rect: [f64; 4]) -> Outcome {
        click(open, rect, MouseButton::Left)
    }

    fn right(open: &mut Open, rect: [f64; 4]) -> Outcome {
        click(open, rect, MouseButton::Right)
    }

    /// A press at a screen point.
    fn tap(open: &mut Open, point: (f64, f64), button: MouseButton) -> Outcome {
        open.press(point, button, SCREEN, 1.0, false)
    }

    /// The sample with no filters: no modules and no floors.
    fn plain() -> Open {
        let (mut info, mut clip) = sample();
        info.icons = vec![icon(1, "item", "iron-plate")];
        info.modules.clear();
        clip.tiles.clear();
        Open::new(info, clip, &items(), &qualities())
    }

    fn save(q: u32, slot: i32, copy: bool, state: BlueprintState) -> Command {
        Command::BlueprintSave { q, slot, path: Vec::new(), copy, state }
    }

    #[test]
    fn the_window_is_centred_with_one_row() {
        let (rect, scale) = place(SCREEN, 1.0, 1, 0);
        assert_eq!(rect, [525.0, 174.0, 805.0, 668.0]);
        assert_eq!(scale, 1.0);
    }

    #[test]
    fn two_rows_and_filters_make_the_window_taller() {
        assert_eq!(place(SCREEN, 1.0, 2, 0).0, [525.0, 154.0, 805.0, 708.0], "a row is 40 more");
        // The filters add 8 and 41 + 24 per kind: three kinds make 121 more.
        assert_eq!(place(SCREEN, 1.0, 1, 3).0, [525.0, 113.0, 805.0, 789.0]);
    }

    #[test]
    fn a_small_screen_scales_the_window_to_fit() {
        let (rect, scale) = place((400, 300), 1.0, 1, 0);
        assert!((scale - 300.0 / 668.0).abs() < 1e-9, "the height decides: {scale}");
        assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= 400.0, "{rect:?}");
        assert!(rect[1] >= 0.0 && rect[1] + rect[3] <= 300.0 + 1e-6, "{rect:?}");
    }

    #[test]
    fn the_confirmation_is_centred() {
        assert_eq!(confirm_place(SCREEN, 1.0), ([773.0, 442.0, 310.0, 132.0], 1.0));
    }

    #[test]
    fn header_buttons_sit_from_x_252_in_a_slot_and_from_348_for_a_new_one() {
        let lefts = |open: &Open| open.header_rects().iter().map(|(_, r)| r[0]).collect::<Vec<_>>();
        assert_eq!(lefts(&open()), vec![252.0, 284.0, 316.0, 348.0, 380.0, 412.0]);
        assert_eq!(lefts(&open_new_without_icon()), vec![348.0, 380.0, 412.0]);
        assert_eq!(open().header_rects()[1], (Button::Copy, [284.0, 43.0, 28.0, 28.0]));
    }

    #[test]
    fn the_name_and_its_pencil_follow_the_text_and_stop_before_the_buttons() {
        let mut open = open();
        open.name_w = 50.0;
        assert_eq!(open.name_areas(), ([24.0, 43.0, 50.0, 28.0], [78.0, 49.0, 16.0, 16.0]));
        open.name_w = 1000.0;
        let (text, pencil) = open.name_areas();
        assert_eq!(text[2], 204.0, "the pencil ends 4 before the first button at 252");
        assert_eq!(pencil[0] + pencil[2], 248.0);
        open.focus = Some(Field::Name);
        assert_eq!(open.name_areas(), (NAME_FIELD, NAME_FIELD_PENCIL));
    }

    #[test]
    fn the_sections_and_slots_have_the_table_places() {
        let open = plain();
        assert_eq!(icon_slot(1), [100.0, 123.0, 40.0, 40.0]);
        assert_eq!(icon_slot(4), [220.0, 123.0, 40.0, 40.0]);
        assert_eq!(open.description_rect(), [28.0, 224.0, 400.0, 120.0]);
        assert_eq!(component_slot(0), [28.0, 555.0, 40.0, 40.0]);
        assert_eq!(component_slot(10), [28.0, 595.0, 40.0, 40.0], "the eleventh is in the second row");
        assert_eq!(open.close_box(), [769.0, 8.0, 24.0, 24.0]);
        assert_eq!(open.panels().0, [12.0, 39.0, 432.0, 573.0]);
        assert_eq!(open.panels().1, [456.0, 39.0, 338.0, 573.0]);
        assert_eq!(open.headers().1, [456.0, 39.0, 338.0, 36.0]);
    }

    #[test]
    fn the_green_button_and_the_filters_have_their_places() {
        let mut open = open();
        open.button_w = 100.0;
        // The filters add 121 under the green button at 624: 8, then 41 and 24 for each of the three kinds.
        assert_eq!(open.confirm_button(), [693.0, 745.0, 100.0, 32.0]);
        // The sample has modules, entities and floors: the filters start 8 under the components at 616.
        let boxes = open.kind_boxes();
        assert_eq!(boxes.len(), 3);
        assert_eq!(boxes[0], (Kind::Modules, [28.0, 650.0, 14.0, 14.0]));
        assert_eq!(boxes[2], (Kind::Tiles, [28.0, 698.0, 14.0, 14.0]));
        assert_eq!(open.hit((0.0, 0.0), SCREEN, 1.0), None, "outside the window");
    }

    #[test]
    fn the_confirmation_buttons_have_their_places() {
        let mut open = open();
        open.asking = true;
        assert_eq!(open.hit(at_confirm(CONFIRM_BACK), SCREEN, 1.0), Some(Hit::Back));
        assert_eq!(open.hit(at_confirm(CONFIRM_DISCARD), SCREEN, 1.0), Some(Hit::Discard));
        assert_eq!(open.hit(at_confirm(CONFIRM_PANEL), SCREEN, 1.0), Some(Hit::Confirmation));
    }

    #[test]
    fn the_big_picture_shows_one_icon_or_up_to_four_in_order() {
        let mut open = open();
        assert_eq!(open.big_icons()[0].0, [37.0, 121.0, 46.0, 46.0]);
        open.set_icon(3, Some(icon(3, "item", "gear")));
        open.set_icon(1, Some(icon(1, "item", "pipe")));
        let places: Vec<[f64; 4]> = open.big_icons().iter().map(|(r, _)| *r).collect();
        assert_eq!(places, vec![[28.0, 112.0, 32.0, 32.0], [60.0, 112.0, 32.0, 32.0]], "in the order of the index");
        assert_eq!(open.big_icons()[1].1.name, "gear");
    }

    #[test]
    fn components_are_ordered_by_total_then_item_then_quality() {
        let open = open();
        let names: Vec<(&str, &str, u32)> =
            open.components.iter().map(|c| (c.item.as_str(), c.quality.as_str(), c.total)).collect();
        assert_eq!(
            names,
            vec![
                ("module", "normal", 2),
                ("belt", "normal", 1),
                ("belt", "uncommon", 1),
                ("assembler", "normal", 1),
                ("floor-tile", "normal", 1),
            ]
        );
        let counts: Vec<u32> = (0..open.components.len()).map(|k| open.count(k)).collect();
        assert_eq!(counts, vec![2, 1, 1, 1, 1]);
    }

    #[test]
    fn an_item_not_in_the_list_goes_last_by_name() {
        let (info, clip) = sample();
        let open = Open::new(info, clip, &[recipe("assembler")], &qualities());
        let names: Vec<&str> = open.components.iter().map(|c| c.item.as_str()).collect();
        assert_eq!(names, vec!["module", "assembler", "belt", "belt", "floor-tile"]);
    }

    #[test]
    fn removing_a_component_takes_its_entities_and_floors_out() {
        let mut open = open();
        open.remove(1); // the normal belt, entity 1
        assert_eq!(open.state.removed, vec![1]);
        assert_eq!(open.count(1), 0);
        assert_eq!(open.count(2), 1, "the other quality stays");
        open.restore(1);
        assert_eq!(open.state.removed, Vec::<u32>::new());
        assert_eq!(open.count(1), 1);
    }

    #[test]
    fn a_removed_entity_takes_its_modules_with_it() {
        let mut open = open();
        let assembler = open.components.iter().position(|c| c.item == "assembler").unwrap();
        let module = open.components.iter().position(|c| c.item == "module").unwrap();
        open.remove(assembler);
        assert_eq!(open.count(module), 0, "the modules are in the assembler");
        open.restore(assembler);
        assert_eq!(open.count(module), 2);
    }

    #[test]
    fn a_floor_is_taken_out_by_its_place() {
        let mut open = open();
        let floor = open.components.iter().position(|c| c.item == "floor-tile").unwrap();
        open.remove(floor);
        assert_eq!(open.state.removed_tiles, vec![1]);
        assert_eq!(open.count(floor), 0);
        open.restore(floor);
        assert_eq!(open.state.removed_tiles, Vec::<u32>::new());
    }

    #[test]
    fn a_module_only_component_takes_nothing_out() {
        let mut open = open();
        open.remove(0);
        assert_eq!(open.state.removed, Vec::<u32>::new());
        assert_eq!(open.count(0), 2);
    }

    #[test]
    fn the_lists_stay_sorted_and_without_doubles() {
        let mut open = open();
        open.remove_entity(3);
        open.remove_entity(1);
        open.remove_entity(3);
        assert_eq!(open.state.removed, vec![1, 3]);
        open.restore_entity(2);
        assert_eq!(open.state.removed, vec![1, 3]);
        open.remove_tile(5);
        open.restore_tile(5);
        assert_eq!(open.state.removed_tiles, Vec::<u32>::new());
    }

    #[test]
    fn the_filters_show_only_what_the_blueprint_has() {
        assert_eq!(open().kinds(), vec![Kind::Modules, Kind::Entities, Kind::Tiles]);
        let (mut info, mut clip) = sample();
        info.modules.clear();
        clip.tiles.clear();
        let plain = Open::new(info, clip, &items(), &qualities());
        assert!(plain.kinds().is_empty(), "no modules and no floors: no section");
    }

    #[test]
    fn a_filter_takes_its_whole_kind_out_and_brings_it_back() {
        let mut open = open();
        assert!(open.kind_on(Kind::Entities));
        open.toggle_kind(Kind::Entities);
        assert_eq!(open.state.removed, vec![1, 2, 3]);
        assert!(!open.kind_on(Kind::Entities));
        open.toggle_kind(Kind::Entities);
        assert_eq!(open.state.removed, Vec::<u32>::new());
        open.toggle_kind(Kind::Tiles);
        assert_eq!(open.state.removed_tiles, vec![1]);
        open.toggle_kind(Kind::Modules);
        assert!(open.kind_on(Kind::Modules), "modules stay on");
        assert_eq!(open.state.removed, Vec::<u32>::new());
    }

    #[test]
    fn an_icon_set_again_leaves_nothing_changed() {
        let mut open = open();
        assert!(!open.changed());
        open.set_icon(1, None);
        assert!(open.changed());
        open.set_icon(1, Some(icon(1, "item", "iron-plate")));
        assert!(!open.changed());
    }

    #[test]
    fn icons_stay_sorted_and_only_four_fit() {
        let mut open = open();
        open.set_icon(3, Some(icon(3, "item", "gear")));
        open.set_icon(2, Some(icon(2, "fluid", "water")));
        open.set_icon(5, Some(icon(5, "item", "no")));
        let indices: Vec<u32> = open.state.icons.iter().map(|i| i.index).collect();
        assert_eq!(indices, vec![1, 2, 3]);
    }

    #[test]
    fn a_save_writes_the_name_icons_and_removed_component() {
        let mut open = open();
        open.focus = Some(Field::Name);
        open.name.focus();
        assert!(open.typed("New"));
        assert_eq!(open.enter(), Outcome::Nothing);
        open.set_icon(2, Some(icon(2, "fluid", "water")));
        open.remove(1);
        let expected = BlueprintState {
            name: "New".into(),
            text: String::new(),
            icons: vec![icon(1, "item", "iron-plate"), icon(2, "fluid", "water")],
            grid: None,
            removed: vec![1],
            removed_tiles: Vec::new(),
            shift: [0, 0],
        };
        assert_eq!(open.confirm(false), Outcome::Send(save(7, 3, false, expected)));
        assert!(open.waiting);
    }

    #[test]
    fn a_grid_is_kept_as_it_was_read() {
        let (mut info, clip) = sample();
        info.icons = vec![icon(1, "item", "iron-plate")];
        info.grid = Some(BlueprintGrid { size: [2, 3], absolute: true, position: Some([1, 0]) });
        let open = Open::new(info, clip, &items(), &qualities());
        assert_eq!(open.current().grid, Some(BlueprintGrid { size: [2, 3], absolute: true, position: Some([1, 0]) }));
    }

    #[test]
    fn copy_sends_the_changed_name_and_closes() {
        let mut open = open();
        open.name.text = "Copy of it".into();
        let state = BlueprintState {
            name: "Copy of it".into(),
            icons: vec![icon(1, "item", "iron-plate")],
            ..Default::default()
        };
        assert_eq!(open.button(Button::Copy), Outcome::Close(Some(save(7, 3, true, state))));
    }

    #[test]
    fn new_contents_saves_and_hands_over_the_slot() {
        let open = open();
        let Outcome::NewContents(Command::BlueprintSave { slot: 3, copy: false, .. }) =
            open.button(Button::NewContents)
        else {
            panic!("new contents saves the slot");
        };
    }

    #[test]
    fn a_page_of_a_book_has_no_new_contents_yet() {
        let mut open = open();
        open.path = vec![2, 1];
        assert_eq!(open.button(Button::NewContents), Outcome::Nothing);
    }

    #[test]
    fn delete_closes_at_once_and_keeps_the_slot() {
        assert_eq!(
            open().button(Button::Delete),
            Outcome::Close(Some(Command::BlueprintDelete { slot: 3, path: Vec::new() }))
        );
        assert_eq!(open().button(Button::Export), Outcome::Export, "export asks for the string window");
        assert_eq!(open().button(Button::Upgrade), Outcome::Nothing);
    }

    #[test]
    fn copy_new_contents_and_confirm_refuse_without_an_icon() {
        let mut open = open_new_without_icon();
        assert_eq!(open.confirm(false), Outcome::NoIcon);
        assert!(!open.waiting, "the window stays, not waiting");
        let mut slotted = open_slot_without_icon();
        assert_eq!(slotted.button(Button::Copy), Outcome::NoIcon);
        assert_eq!(slotted.button(Button::NewContents), Outcome::NoIcon);
        assert_eq!(slotted.confirm(false), Outcome::NoIcon);
        slotted.set_icon(1, Some(icon(1, "item", "gear")));
        assert!(matches!(slotted.button(Button::Copy), Outcome::Close(Some(_))));
    }

    fn open_slot_without_icon() -> Open {
        let (info, clip) = sample();
        Open::new(info, clip, &items(), &qualities())
    }

    #[test]
    fn confirm_from_e_does_nothing_while_a_field_types() {
        let mut open = open();
        open.focus = Some(Field::Text);
        open.text.focus();
        assert_eq!(open.confirm(true), Outcome::Nothing);
        assert!(!open.waiting);
        assert!(matches!(open.confirm(false), Outcome::Send(_)), "the green button still sends");
    }

    #[test]
    fn escape_closes_an_unchanged_window_and_throws_away_a_new_one() {
        let mut open = open();
        assert_eq!(open.escape(), Outcome::Close(None));
        let mut new = open_new_without_icon();
        assert_eq!(new.escape(), Outcome::Close(Some(Command::BlueprintDelete { slot: -1, path: Vec::new() })));
    }

    #[test]
    fn escape_asks_when_changed_and_then_goes_back() {
        let mut open = open();
        open.remove(1);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert!(open.asking);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert!(!open.asking, "a second Escape goes back");
        assert!(open.changed(), "the changes are still there");
    }

    #[test]
    fn escape_leaves_a_field_first() {
        let mut open = open();
        open.name.text = "Renamed".into();
        open.focus = Some(Field::Name);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert_eq!(open.focus, None);
        assert!(!open.asking, "the field goes first, not the question");
        assert!(open.changed());
    }

    #[test]
    fn waiting_blocks_everything_but_the_close_button() {
        let mut open = open();
        assert!(matches!(open.confirm(false), Outcome::Send(_)));
        assert_eq!(open.button(Button::Copy), Outcome::Nothing);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert_eq!(open.enter(), Outcome::Nothing);
        assert!(!open.typed("x"));
        assert!(!open.backspace());
        assert_eq!(open.confirm(false), Outcome::Nothing);
        assert_eq!(left(&mut open, CLOSE_BOX), Outcome::Close(None));
        assert_eq!(left(&mut open, DESCRIPTION), Outcome::Nothing);
        assert_eq!(open.focus, None);
    }

    #[test]
    fn asking_blocks_everything_but_its_buttons() {
        let mut open = open();
        open.remove(1);
        open.escape();
        assert!(open.asking);
        assert_eq!(tap(&mut open, at_confirm(CONFIRM_PANEL), MouseButton::Left), Outcome::Nothing);
        assert_eq!(left(&mut open, icon_slot(1)), Outcome::Nothing, "the window below is not hit");
        assert_eq!(open.button(Button::Copy), Outcome::Nothing);
        assert!(!open.typed("x"));
        assert_eq!(open.confirm(false), Outcome::Nothing);
        assert_eq!(tap(&mut open, at_confirm(CONFIRM_BACK), MouseButton::Left), Outcome::Nothing);
        assert!(!open.asking);
        open.escape();
        assert_eq!(tap(&mut open, at_confirm(CONFIRM_DISCARD), MouseButton::Left), Outcome::Close(None));
    }

    #[test]
    fn closing_a_new_one_throws_it_away_before_and_not_during_the_waiting() {
        let mut open = open_new_without_icon();
        open.set_icon(1, Some(icon(1, "item", "gear")));
        assert_eq!(open.close(), Outcome::Close(Some(Command::BlueprintDelete { slot: -1, path: Vec::new() })));
        assert!(matches!(open.confirm(false), Outcome::Send(_)));
        assert_eq!(open.close(), Outcome::Close(None), "the save is on its way");
    }

    #[test]
    fn a_save_answer_ends_the_waiting_or_closes() {
        let mut open = open();
        let answer = |q: u32, refused: bool| BlueprintOk { q, slot: 3, refused, ..Default::default() };
        assert_eq!(open.ok(&answer(7, false)), Outcome::Nothing, "not waiting yet");
        open.confirm(false);
        assert_eq!(open.ok(&answer(8, false)), Outcome::Nothing, "another window's answer");
        assert!(open.waiting);
        assert_eq!(open.ok(&answer(7, true)), Outcome::Nothing, "refused: the window stays");
        assert!(!open.waiting);
        open.confirm(false);
        assert_eq!(open.ok(&answer(7, false)), Outcome::Close(None));
    }

    #[test]
    fn a_press_elsewhere_ends_the_renaming() {
        let mut open = open();
        open.name_w = 50.0;
        let (text, _) = open.name_areas();
        left(&mut open, text);
        assert_eq!(open.focus, Some(Field::Name));
        assert!(open.name.selected, "the text is selected");
        left(&mut open, [400.0, 600.0, 1.0, 1.0]);
        assert_eq!(open.focus, None, "a press in the window ends it");
        left(&mut open, text);
        tap(&mut open, (5.0, 5.0), MouseButton::Left);
        assert_eq!(open.focus, None, "and so does a press outside it");
    }

    #[test]
    fn renaming_types_over_the_selection_and_enter_ends_it() {
        let mut open = open();
        let (_, pencil) = open.name_areas();
        left(&mut open, pencil);
        assert!(open.typed("Belts"));
        assert_eq!(open.name.text, "Belts");
        assert_eq!(open.enter(), Outcome::Nothing);
        assert_eq!(open.focus, None);
        assert!(open.changed());
    }

    #[test]
    fn typing_needs_a_field_and_the_description_takes_no_enter() {
        let mut open = open();
        assert!(!open.typed("x"), "no field has the keyboard");
        left(&mut open, DESCRIPTION);
        assert_eq!(open.focus, Some(Field::Text));
        open.typed("abc");
        open.backspace();
        assert_eq!(open.text.text, "ab");
        assert_eq!(open.enter(), Outcome::Nothing);
        assert_eq!(open.focus, Some(Field::Text), "enter does not end the description");
    }

    #[test]
    fn the_icon_slots_open_the_picker_or_empty_them() {
        let mut open = open();
        assert_eq!(left(&mut open, icon_slot(1)), Outcome::OpenPicker(1));
        assert_eq!(right(&mut open, icon_slot(1)), Outcome::Nothing);
        assert!(open.state.icons.is_empty());
    }

    #[test]
    fn a_right_click_takes_a_component_out_and_a_left_click_brings_it_back() {
        let mut open = open();
        right(&mut open, component_slot(1));
        assert_eq!(open.state.removed, vec![1]);
        left(&mut open, component_slot(1));
        assert_eq!(open.state.removed, Vec::<u32>::new());
    }

    #[test]
    fn a_click_on_a_filter_toggles_its_kind() {
        let mut open = open();
        let entities = open.kind_boxes()[1].1;
        left(&mut open, entities);
        assert_eq!(open.state.removed, vec![1, 2, 3]);
    }

    #[test]
    fn the_green_button_sends_the_save_and_ends_the_renaming() {
        let mut open = open();
        open.button_w = 100.0;
        open.name_w = 50.0;
        // The name is being typed in.
        let (_, pencil) = open.name_areas();
        left(&mut open, pencil);
        assert_eq!(open.focus, Some(Field::Name));
        let expected = save(7, 3, false, open.current());
        let rect = open.confirm_button();
        assert_eq!(left(&mut open, rect), Outcome::Send(expected), "the click still sends the save");
        assert_eq!(open.focus, None, "and the press ends the focus");
    }

    #[test]
    fn a_script_step_finds_its_part_only_where_the_window_has_it() {
        let mut open = open();
        assert_eq!(open.part(BlueprintSpot::Icon(2)), Some(icon_slot(2)));
        assert_eq!(open.part(BlueprintSpot::Component(4)), Some(component_slot(4)));
        assert_eq!(open.part(BlueprintSpot::Component(9)), None, "only five components");
        assert_eq!(open.part(BlueprintSpot::Filter(0)).map(|r| r[1]), Some(650.0));
        assert_eq!(open.part(BlueprintSpot::Copy), Some(header_rects_of(&open, Button::Copy)));
        assert_eq!(open.part(BlueprintSpot::Back), None, "the confirmation has no part now");
        open.asking = true;
        assert_eq!(open.part(BlueprintSpot::Back), Some(CONFIRM_BACK));
        assert_eq!(open.part(BlueprintSpot::Copy), None);
    }

    fn header_rects_of(open: &Open, button: Button) -> [f64; 4] {
        open.header_rects().into_iter().find(|(b, _)| *b == button).map(|(_, r)| r).unwrap()
    }

    #[test]
    fn hits_follow_the_places() {
        let open = open();
        assert_eq!(open.hit(at(&open, [0.0, 0.0, 1.0, 1.0]), SCREEN, 1.0), Some(Hit::Frame));
        assert_eq!(open.hit(at(&open, CLOSE_BOX), SCREEN, 1.0), Some(Hit::Close));
        assert_eq!(open.hit(at(&open, icon_slot(2)), SCREEN, 1.0), Some(Hit::Icon(2)));
        assert_eq!(open.hit(at(&open, component_slot(2)), SCREEN, 1.0), Some(Hit::Component(2)));
    }

    #[test]
    fn an_empty_blueprint_has_one_component_row_and_no_components() {
        let (mut info, mut clip) = sample();
        info.entity_items.clear();
        info.tile_items.clear();
        info.modules.clear();
        clip.entities.clear();
        clip.tiles.clear();
        let open = Open::new(info, clip, &items(), &qualities());
        assert!(open.components.is_empty());
        assert_eq!(open.comp_rows(), 1);
    }

    #[test]
    fn eleven_components_make_a_second_row() {
        let (info, clip) = sample();
        let mut open = Open::new(info, clip, &items(), &qualities());
        for i in 0..6 {
            open.components.push(Component { item: format!("extra-{i}"), quality: "normal".into(), total: 1 });
        }
        assert_eq!(open.comp_rows(), 2);
        open.button_w = 100.0;
        assert_eq!(open.confirm_button()[1], 785.0, "a row more is 40, and the filters 121");
        assert_eq!(open.hit(at(&open, component_slot(10)), SCREEN, 1.0), Some(Hit::Component(10)));
    }

    /// The sample with its floors and no modules, and its preview's things: the belt (number 1) and an assembler (number
    /// 3) as entities, each one tile, and the floor (place 1) as a floor at tiles 1.5 to 2.5 across.
    fn with_things() -> Open {
        let (mut info, clip) = sample();
        info.icons = vec![icon(1, "item", "iron-plate")];
        info.modules.clear();
        let mut open = Open::new(info, clip, &items(), &qualities());
        open.things = vec![
            PreviewThing { part: Part::Entity, number: 1, sel: [-0.5, -0.5, 0.5, 0.5] },
            PreviewThing { part: Part::Entity, number: 3, sel: [0.5, -0.5, 1.5, 0.5] },
            PreviewThing { part: Part::Tile, number: 1, sel: [1.5, -0.5, 2.5, 0.5] },
        ];
        open
    }

    /// The index of the component of `item` and `quality`.
    fn component_of(open: &Open, item: &str, quality: &str) -> usize {
        open.components.iter().position(|c| c.item == item && c.quality == quality).expect("the component")
    }

    /// The screen point `tiles` from the middle of the preview, for a window open as `open` is.
    fn on_preview(open: &Open, tiles: [f64; 2]) -> (f64, f64) {
        let rect = open.preview_rect();
        let (view, scale) = open.view();
        let x = rect[0] + rect[2] / 2.0 + (tiles[0] - view[0]) * scale;
        let y = rect[1] + rect[3] / 2.0 + (tiles[1] - view[1]) * scale;
        let shown = to_screen(open.window(SCREEN, 1.0), [x, y, 0.0, 0.0]);
        (shown[0], shown[1])
    }

    #[test]
    fn the_preview_scale_is_zoom_two_at_most_and_leaves_a_tile_of_margin_for_a_big_one() {
        let rect = [457.0, 75.0, 336.0, 536.0];
        assert_eq!(preview_scale([3.0, 3.0], rect), 64.0);
        assert!((preview_scale([30.0, 30.0], rect) - 336.0 / 32.0).abs() < 1e-9);
        assert_eq!(preview_scale([0.0, 0.0], rect), 64.0, "a size of 0 counts as 1");
    }

    #[test]
    fn the_view_is_the_contents_and_the_grid_frame_together() {
        let mut open = with_copy([0, 0], None);
        tick_grid(&mut open);
        open.grid.w.text = "5".into();
        open.grid.h.text = "3".into();
        open.grid.x.text = "0".into();
        open.grid.y.text = "0".into();
        // The brief's ground is 336 wide; its height depends on the window's layout (657 here), and the width limits.
        let rect = open.preview_rect();
        assert_eq!(rect[2], 336.0, "the ground's width");
        assert_eq!(open.frame_tiles(), Some([-1.5, -1.5, 3.5, 1.5]));
        assert_eq!(open.view(), ([1.0, 0.0], 48.0), "5 by 3 tiles of view, at 48 a tile, middle 1 along");
    }

    #[test]
    fn a_frame_below_one_tile_is_not_drawn_and_does_not_count_in_the_view() {
        let mut open = with_copy([0, 0], None);
        tick_grid(&mut open);
        open.grid.w.text = "0".into();
        assert_eq!(open.frame_tiles(), None);
        assert_eq!(open.view(), ([0.0, 0.0], 64.0), "the contents alone: 3 by 3 at zoom two");
        open.grid.w.text = "5".into();
        open.grid.x.text = "1".into();
        assert_eq!(open.frame_tiles(), Some([-0.5, -1.5, 4.5, 1.5]), "the position moves its top left");
        assert_eq!(open.view(), ([1.5, 0.0], 42.0), "6 by 3 tiles of view, at 42 a tile");
    }

    #[test]
    fn the_snap_to_grid_parts_are_where_their_controls_are() {
        let open = with_copy([0, 0], None);
        assert_eq!(open.part(BlueprintSpot::Grid), Some(grid_tick_rect()));
        assert_eq!(open.part(BlueprintSpot::Absolute), Some(grid_radio_rect(true)));
        assert_eq!(open.part(BlueprintSpot::Relative), Some(grid_radio_rect(false)));
        assert_eq!(open.part(BlueprintSpot::GridX), grid_field_rect(Field::GridX));
        assert_eq!(open.part(BlueprintSpot::AbsoluteY), grid_field_rect(Field::AbsY));
    }

    #[test]
    fn the_preview_ground_is_the_right_panel_under_its_header() {
        assert_eq!(plain().preview_rect(), [457.0, 75.0, 336.0, 536.0]);
    }

    #[test]
    fn a_thing_at_a_place_is_an_entity_before_a_floor_and_the_nearer_of_two_entities() {
        let mut open = plain();
        open.things = vec![
            PreviewThing { part: Part::Tile, number: 1, sel: [-1.0, -1.0, 1.0, 1.0] },
            PreviewThing { part: Part::Entity, number: 1, sel: [-0.5, -0.5, 0.5, 0.5] },
            PreviewThing { part: Part::Entity, number: 2, sel: [0.0, -0.5, 1.0, 0.5] },
        ];
        assert_eq!(open.thing_at([0.1, 0.0]), Some(1), "only the first entity's middle is near");
        assert_eq!(open.thing_at([0.4, 0.0]), Some(2), "the second entity's middle is nearer");
        assert_eq!(open.thing_at([0.9, 0.9]), Some(0), "the floor, where no entity is");
        assert_eq!(open.thing_at([5.0, 5.0]), None);
    }

    #[test]
    fn of_equal_entities_under_a_place_the_later_one_is_under_it() {
        let mut open = plain();
        let sel = [-0.5, -0.5, 0.5, 0.5];
        open.things = vec![
            PreviewThing { part: Part::Entity, number: 1, sel },
            PreviewThing { part: Part::Entity, number: 2, sel },
        ];
        assert_eq!(open.thing_at([0.0, 0.0]), Some(1));
    }

    #[test]
    fn a_things_script_place_is_its_box_at_the_preview_scale() {
        let open = with_things();
        let rect = open.preview_rect();
        let r = open.part(BlueprintSpot::Thing(0)).expect("the belt's place");
        assert_eq!(
            [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0],
            [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0],
            "the middle of the preview"
        );
        assert_eq!(r[2], 64.0, "one tile at zoom two");
        assert!(open.part(BlueprintSpot::Thing(3)).is_none(), "no fourth thing");
    }

    #[test]
    fn a_right_click_takes_an_entity_out_of_the_preview_and_a_left_click_brings_it_back() {
        let mut open = with_things();
        let belt = component_of(&open, "belt", "normal");
        let before = open.count(belt);
        let at = on_preview(&open, [0.0, 0.0]);
        assert_eq!(open.hit(at, SCREEN, 1.0), Some(Hit::Preview(Some(0))));
        assert_eq!(tap(&mut open, at, MouseButton::Right), Outcome::Nothing);
        assert_eq!(open.state.removed, vec![1]);
        assert_eq!(open.count(belt), before - 1, "the component's count drops by one");
        tap(&mut open, at, MouseButton::Left);
        assert!(open.state.removed.is_empty());
        assert_eq!(open.count(belt), before);
        tap(&mut open, at, MouseButton::Right);
        open.press(at, MouseButton::Left, SCREEN, 1.0, true);
        assert!(open.state.removed.is_empty(), "with the grid off, Shift brings it back too");
    }

    #[test]
    fn a_right_click_takes_a_floor_out_of_the_preview() {
        let mut open = with_things();
        let floor = component_of(&open, "floor-tile", "normal");
        let before = open.count(floor);
        let at = on_preview(&open, [2.0, 0.0]);
        assert_eq!(open.hit(at, SCREEN, 1.0), Some(Hit::Preview(Some(2))));
        tap(&mut open, at, MouseButton::Right);
        assert_eq!(open.state.removed_tiles, vec![1]);
        assert_eq!(open.count(floor), before - 1);
    }

    #[test]
    fn while_a_save_is_on_its_way_the_preview_takes_nothing() {
        let mut open = with_things();
        open.waiting = true;
        let at = on_preview(&open, [0.0, 0.0]);
        tap(&mut open, at, MouseButton::Right);
        assert!(open.state.removed.is_empty());
    }

    /// The sample as a blueprint in slot 3 with one icon: its copy is 3 by 3 tiles with the origin at `origin` (fixed
    /// point) from its middle, and the grid `grid`. The origin `[50048, 78720]` puts the copy's top left at (-197, -309)
    /// in the blueprint's coordinates, and `[-384, -384]` at 0, 0.
    fn with_copy(origin: [i64; 2], grid: Option<BlueprintGrid>) -> Open {
        let (mut info, mut clip) = sample();
        info.icons = vec![icon(1, "item", "iron-plate")];
        info.grid = grid;
        clip.size = [3, 3];
        clip.origin = origin;
        Open::new(info, clip, &items(), &qualities())
    }

    /// The six grid numbers' texts: width, height, X, Y, the absolute X and the absolute Y.
    fn grid_texts(open: &Open) -> [&str; 6] {
        [
            &open.grid.w.text,
            &open.grid.h.text,
            &open.grid.x.text,
            &open.grid.y.text,
            &open.grid.ax.text,
            &open.grid.ay.text,
        ]
    }

    /// Ticks "Snap to grid" with a click on its box.
    fn tick_grid(open: &mut Open) {
        tap(open, at(open, grid_tick_rect()), MouseButton::Left);
    }

    #[test]
    fn an_untouched_grid_is_not_changed_whatever_its_corner() {
        let absolute = BlueprintGrid { size: [3, 3], absolute: true, position: Some([1, 0]) };
        assert!(!with_copy([50048, 78720], Some(absolute.clone())).changed());
        assert!(!with_copy([-384, -384], Some(absolute)).changed());
        let relative = BlueprintGrid { size: [2, 2], absolute: false, position: None };
        assert!(!with_copy([-384, -384], Some(relative)).changed());
        let blank = BlueprintGrid { size: [3, 3], absolute: true, position: None };
        assert!(!with_copy([-384, -384], Some(blank)).changed(), "an absolute grid without a position reads as 0, 0");
        assert!(!with_copy([-384, -384], None).changed());
    }

    #[test]
    fn ticking_gives_the_contents_size_and_their_corner_modulo_it() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        assert_eq!(grid_texts(&open), ["3", "3", "0", "0", "1", "0"]);
        assert_eq!(open.current().grid, Some(BlueprintGrid { size: [3, 3], absolute: true, position: Some([1, 0]) }));
        assert_eq!(open.current().shift, [197, 309], "the contents move so that the frame's corner is the origin");
        open.set_absolute(false);
        assert_eq!(&grid_texts(&open)[4..], &["", ""], "relative blanks the absolute position");
        assert_eq!(open.current().grid.and_then(|g| g.position), None, "and sends no position");
        open.set_absolute(true);
        assert_eq!(&grid_texts(&open)[4..], &["1", "0"], "absolute works it out again");
        tick_grid(&mut open);
        assert!(!open.grid.on && grid_texts(&open).iter().all(|t| t.is_empty()), "unticking clears the fields");
        assert!(!open.changed());
    }

    #[test]
    fn a_grid_position_of_one_nought_moves_the_contents_by_196_309() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        open.grid.x.text = "1".into();
        assert_eq!(open.current().shift, [196, 309]);
        assert_eq!(open.current().grid.map(|g| g.position), Some(Some([1, 0])), "the absolute position stays");
    }

    #[test]
    fn a_grid_number_takes_a_sign_and_five_characters() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        open.focus = Some(Field::GridX);
        open.grid.x.focus();
        open.typed("-");
        assert_eq!(number(&open.grid.x), 0, "a lone minus sign is 0");
        open.typed("12");
        assert_eq!(open.grid.x.text, "-12");
        open.typed("3-");
        assert_eq!(open.grid.x.text, "-123", "a minus sign only comes first");
        open.typed("4567");
        assert_eq!(open.grid.x.text, "-1234", "five characters at most");
        for _ in 0..5 {
            open.backspace();
        }
        assert_eq!(number(&open.grid.x), 0, "a blank is 0");
    }

    #[test]
    fn a_shift_click_in_the_preview_moves_the_grid_position_and_takes_nothing() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        let before = open.state.removed.clone();
        // The tile (2, -1) counted from the contents' top left is what the point (0.7, -1.9) is in: the grid position
        // is that less half the grid's size, (1, -2).
        open.grid_click([0.7, -1.9]);
        assert_eq!((open.grid.x.text.as_str(), open.grid.y.text.as_str()), ("1", "-2"));
        assert_eq!(open.grid.ax.text, "1", "the absolute position doesn't change");
        open.grid.x.text = "0".into();
        open.grid.y.text = "0".into();
        let point = on_preview(&open, [0.7, -1.9]);
        open.press(point, MouseButton::Left, SCREEN, 1.0, true);
        assert_eq!(open.current().shift, [196, 311]);
        assert_eq!(open.state.removed, before, "Shift takes nothing out");
        assert!(open.radio_on(true) && !open.radio_on(false), "ticked, it is absolute");
        open.grid.on = false;
        assert!(!open.radio_on(true) && !open.radio_on(false), "with the grid off neither is chosen");
    }

    #[test]
    fn the_grid_clicks_follow_the_grid_being_on_and_absolute() {
        let mut open = with_copy([50048, 78720], None);
        let width = grid_field_rect(Field::GridWidth).unwrap();
        assert!(!matches!(open.hit(at(&open, width), SCREEN, 1.0), Some(Hit::Number(_))), "off: no number field");
        assert!(!matches!(open.hit(at(&open, grid_radio_rect(true)), SCREEN, 1.0), Some(Hit::Radio(_))));
        assert_eq!(open.hit(at(&open, grid_tick_rect()), SCREEN, 1.0), Some(Hit::GridTick));
        tick_grid(&mut open);
        assert_eq!(open.hit(at(&open, width), SCREEN, 1.0), Some(Hit::Number(Field::GridWidth)));
        assert_eq!(open.hit(at(&open, grid_radio_rect(false)), SCREEN, 1.0), Some(Hit::Radio(false)));
        let relative = at(&open, grid_radio_rect(false));
        tap(&mut open, relative, MouseButton::Left);
        let absolute_x = grid_field_rect(Field::AbsX).unwrap();
        assert!(
            !matches!(open.hit(at(&open, absolute_x), SCREEN, 1.0), Some(Hit::Number(_))),
            "relative: no absolute field"
        );
        let width_at = at(&open, width);
        tap(&mut open, width_at, MouseButton::Left);
        assert_eq!(open.focus, Some(Field::GridWidth), "a click on a number gives it the keyboard");
    }

    #[test]
    fn a_grid_that_cannot_be_saved_is_refused_by_its_first_fault() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        assert_eq!(open.refusal(), None);
        open.grid.w.text = "0".into();
        assert_eq!(open.refusal(), Some((INVALID_GRID, 0)));
        open.grid.w.text = "-2".into();
        open.grid.h.text = "0".into();
        assert_eq!(open.refusal(), Some((INVALID_GRID, -2)), "the width before the height");
        assert_eq!(open.confirm(false), Outcome::Refused { key: INVALID_GRID, number: -2 });
        assert!(!open.waiting, "a refusal sends nothing and waits for nothing");
        assert_eq!(open.button(Button::Copy), Outcome::Refused { key: INVALID_GRID, number: -2 });
        assert_eq!(open.button(Button::NewContents), Outcome::Refused { key: INVALID_GRID, number: -2 });
        assert_eq!(open.button(Button::Export), Outcome::Export, "export is not refused");
        open.grid.w.text = "3".into();
        open.grid.h.text = "3".into();
        open.toggle_grid();
        assert_eq!(open.refusal(), None, "with the grid off nothing is refused");
    }

    #[test]
    fn with_no_icon_the_no_icon_notice_comes_before_a_refusal() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        open.grid.w.text = "0".into();
        open.state.icons.clear();
        assert_eq!(open.confirm(false), Outcome::NoIcon);
        assert_eq!(open.button(Button::Copy), Outcome::NoIcon);
        assert_eq!(open.button(Button::NewContents), Outcome::NoIcon);
    }

    #[test]
    fn with_rails_a_tick_takes_the_odd_position_and_even_sizes() {
        let mut open = with_copy([50048, 78720], None);
        open.rails = true;
        tick_grid(&mut open);
        assert_eq!(&grid_texts(&open)[..4], &["4", "4", "-1", "-1"], "odd corners: position -1, the tile added");
        assert_eq!(open.refusal(), None, "an even size and an even shift are saved");
        assert_eq!(open.current().shift, [198, 310]);
        open.grid.w.text = "3".into();
        assert_eq!(open.refusal(), Some((GRID_SIZE_MULTIPLE, 2)));
        open.grid.w.text = "4".into();
        open.grid.x.text = "0".into();
        assert_eq!(open.refusal(), Some((GRID_POSITION_MULTIPLE, 2)), "an odd shift");
        let mut even = with_copy([-384, -384], None);
        even.rails = true;
        tick_grid(&mut even);
        assert_eq!(&grid_texts(&even)[..4], &["4", "4", "0", "0"], "an even corner keeps 0 and rounds the size up");
    }

    #[test]
    fn enter_and_escape_let_go_of_a_grid_number_and_an_untouched_grid_closes() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        open.focus = Some(Field::GridX);
        open.enter();
        assert_eq!(open.focus, None);
        open.focus = Some(Field::Text);
        open.enter();
        assert_eq!(open.focus, Some(Field::Text), "Enter keeps the keyboard in the description");
        open.focus = Some(Field::AbsY);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert_eq!(open.focus, None);
        let mut untouched =
            with_copy([50048, 78720], Some(BlueprintGrid { size: [3, 3], absolute: true, position: None }));
        assert_eq!(untouched.start, untouched.current());
        assert_eq!(untouched.escape(), Outcome::Close(None), "an untouched window closes at once");
    }

    #[test]
    fn choosing_the_absolute_radio_again_keeps_the_absolute_position() {
        let mut open = with_copy([50048, 78720], None);
        tick_grid(&mut open);
        open.grid.ax.text = "7".into();
        open.set_absolute(true);
        assert_eq!(open.grid.ax.text, "7", "a click on the chosen radio button does nothing");
    }
}
