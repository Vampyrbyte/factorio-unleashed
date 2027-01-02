//! The blueprint book's window ("Blueprint book"): the book's pages, its header and picture, and what its clicks do. The
//! state, the rules and the places are pure and tested with the game's measures; the drawing is at the end. Places are
//! interface pixels from the window's top left, measured in the game at scale 1, unless said. The book's contents come
//! from the bridge (`bkw`), and an answer is shown when it comes; nothing here guesses what the game will do with a
//! click. It shares the planners' window's dialog measures, its main slots and its helpers, and the blueprint window's
//! helpers and its question ("Are you sure..."). The dialog's drawing is its own, as the planners' is a private painter.

use unleashed_assets::gui::{FontStyle, GuiDb, Look, signal_key};
use unleashed_assets::{Layer, Words};
use unleashed_protocol::{BlueprintIcon, BookPage, BookPart, BookTake, Command, ItemId, Role};
use unleashed_render::{Renderer, UiQuad};
use winit::event::MouseButton;
use winit::keyboard::ModifiersState;

use crate::blueprint_window::{
    CONFIRM_HEIGHT, CONFIRM_WIDTH, CONTROL_COLOUR, ITEM_ICON, Place, Run, big_icon_rects, centred, confirm_place_width,
    confirm_rects, description_lines, draw_question, fit_name, icon_in, inside, mini_button, name_font, text_in,
    to_screen, to_window, word_colour,
};
use crate::hand::{HandStack, Slot};
use crate::inventory::{self, SlotDraw, TITLE_COLOUR};
use crate::keybinds::{Binding, Control, Input, Keybinds, Mods};
use crate::planner_window::{
    self, EDIT_CLOSE, EDIT_CONFIRM, EDIT_DESCRIPTION_MIDDLE, EDIT_HEIGHT, EDIT_ICON_MIDDLE, EDIT_LABEL_X, EDIT_NAME,
    EDIT_NAME_MIDDLE, EDIT_PANEL, EDIT_PICTURE, EDIT_TEXT, EDIT_TITLE_MIDDLE, EDIT_WIDTH, Edit, Focus, ICONS,
    NAME_BYTES, TEXT_BYTES, edit_icon, edit_place, main_slot,
};
use crate::text_field::{Allowed, Count, TextField};
use crate::tooltip::Subject;
use crate::ui::{Align, BLACK, Ui, WHITE};

/// The window's width in the list and grid views, and in the slots view.
const WIDTH: f64 = 984.0;
const SLOTS_WIDTH: f64 = 884.0;
/// The panels: their top, the gap from their bottom to the window's, and the left panel's width. The right panel
/// begins at x 447 and ends 12 before the window's right edge, and its upper panel ends at y 160. A header band is 36
/// high. The hint's band is the header band's look, from y 171 to 208, over the right panel's width.
const PANEL_TOP: f64 = 39.0;
const PANEL_BOTTOM: f64 = 12.0;
const PANEL_END: f64 = 160.0;
const LEFT_X: f64 = 12.0;
const LEFT_WIDTH: f64 = 424.0;
const RIGHT_X: f64 = 447.0;
const RIGHT_MARGIN: f64 = 12.0;
const HEADER: f64 = 36.0;
const BAND_TOP: f64 = 171.0;
const BAND_HEIGHT: f64 = 37.0;
/// The character's word: x 24, middle y 58 (as the planners' window has it).
const CHARACTER_X: f64 = 24.0;
const CHARACTER_MIDDLE: f64 = 58.0;
/// The right panel's content starts at x 460. The header's title and its buttons have their middles at y 57.
const CONTENT_X: f64 = 460.0;
const HEADER_MIDDLE: f64 = 57.0;
/// The header buttons and the view buttons: 28 square, their middles this far from the right panel's right edge (12 in
/// from the window's: copy, upgrade, export, delete; list, grid, slots).
const BUTTON: f64 = 28.0;
const HEADER_BUTTONS: [(Hit, f64); 4] =
    [(Hit::Copy, 115.0), (Hit::Upgrade, 83.0), (Hit::Export, 50.0), (Hit::Delete, 18.0)];
const VIEW_MIDDLE: f64 = 189.0;
const VIEWS: [(View, f64); 3] = [(View::List, 83.0), (View::Grid, 50.0), (View::Slots, 18.0)];
/// The picture on a button.
const PICTURE: f64 = 20.0;
/// The book's picture beside the path: 64 square at (460, 83).
const PICTURE_BOX: [f64; 4] = [460.0, 83.0, 64.0, 64.0];
/// A book's icons are 0.64 of a blueprint's, about the middle of their box, with their middle at 29.5 (of 64 units).
const BOOK_ICON_SCALE: f64 = 0.64;
const BOOK_ICON_MIDDLE_Y: f64 = 29.5;
/// The lines beside the picture: their words from x 548, the first's middle at y 94, 26 further each, 20 further in each.
const LINE_X: f64 = 548.0;
const LINE_MIDDLE: f64 = 94.0;
const LINE_STEP: f64 = 26.0;
const LINE_INDENT: f64 = 20.0;
/// The delete question's text has 8 either side of it in the panel, which is 12 in from the box on each side.
const QUESTION_MARGIN: f64 = 40.0;
/// The pencil after the last line: 16 square, 4 after its text.
const PENCIL: f64 = 16.0;
const PENCIL_GAP: f64 = 4.0;
/// The pages of the list and the grid start at y 222, the slots at y 220.
const PAGES_TOP: f64 = 222.0;
const SLOTS_TOP: f64 = 220.0;
/// A place's picture in the list and the grid: 76 square. In the slots view it is 40 square.
const PAGE: f64 = 76.0;
const SLOT: f64 = 40.0;
/// The list: its places from x 461, 92 apart, the name at x 544 on middle y 230 (8 below the row's top).
const LIST_X: f64 = 461.0;
const LIST_PITCH: f64 = 92.0;
const LIST_NAME_X: f64 = 544.0;
const LIST_NAME_OFFSET: f64 = 8.0;
/// The grid: six a row, 84 apart across and 106 down, from (461, 222).
const GRID_COLUMNS: usize = 6;
const GRID_PITCH_X: f64 = 84.0;
const GRID_PITCH_Y: f64 = 106.0;
/// The slots: ten a row, from (460, 220).
const SLOTS_COLUMNS: usize = 10;
const SLOTS_X: f64 = 460.0;
/// The frame's height: 232 with two lines, 26 more for each line further, and the rows' pitch, at least the planners'
/// frame's height; at most the screen's height less `SCREEN_RESERVE`, both in interface pixels.
const BASE_HEIGHT: f64 = 232.0;
const SCREEN_RESERVE: f64 = 153.0;
/// The green frame round the active page: 4 wide.
const ACTIVE_WIDTH: f64 = 4.0;
const ACTIVE_GREEN: [f32; 4] = [0.45, 0.9, 0.3, 1.0];
/// The two lines under a row of the list: 1 high, at 83 under the row's top, in a dark grey and then a light one.
const LIST_LINE: f64 = 83.0;
const LIST_LINE_DARK: [f32; 4] = [21.0 / 255.0, 21.0 / 255.0, 21.0 / 255.0, 1.0];
const LIST_LINE_LIGHT: [f32; 4] = [88.0 / 255.0, 88.0 / 255.0, 88.0 / 255.0, 1.0];
/// The flat dark fill behind a shelf's tabs: from y 75 to the band's bottom (124).
const SHELF_FILL_TOP: f64 = 75.0;
const SHELF_FILL: [f32; 4] = [24.0 / 255.0, 24.0 / 255.0, 24.0 / 255.0, 1.0];
/// The hand's picture in a place, 32 square as the inventory's slots draw it.
const HAND_PICTURE: f64 = 32.0;
/// The height of a line's name as a press takes it (its text's height).
const NAME_HEIGHT: f64 = 20.0;
/// The `[gui-blueprint-book]` placeholders of the hint for the two cycle keys, and the control names they stand for.
const FORWARDS_PLACEHOLDER: &str = "__CONTROL__cycle-blueprint-forwards__";
const BACKWARDS_PLACEHOLDER: &str = "__CONTROL__cycle-blueprint-backwards__";
/// The width the blueprint window's big icons are scaled against (32 units, as its icons' scale reads them).
const ICON_UNITS: f64 = 32.0;
/// The library's shelves, by their main slots: "My blueprints" and "Game blueprints". A path leads down from a shelf as
/// from a book's slot (see `bk_open`).
pub const MY_SHELF: i32 = -2;
pub const GAME_SHELF: i32 = -3;
/// A shelf's window: the right band from y 39 to 124, with the view buttons' middle at y 56 and the places from y 137
/// (135 in the slots). Its tabs are 37 high from y 87: "My blueprints" 100 wide from x 460, "Game blueprints" 118 wide
/// from x 562.
const SHELF_BAND_BOTTOM: f64 = 124.0;
const SHELF_VIEW_MIDDLE: f64 = 56.0;
const SHELF_PAGES_TOP: f64 = 137.0;
const SHELF_SLOTS_TOP: f64 = 135.0;
const SHELF_TAB_TOP: f64 = 87.0;
const SHELF_TAB_HEIGHT: f64 = 37.0;
const SHELF_TABS: [(i32, f64, f64); 2] = [(MY_SHELF, 460.0, 100.0), (GAME_SHELF, 562.0, 118.0)];
/// A shelf's frame: 143 above its places (and a row's pitch each), and 99 above the character's slots (40 a row of
/// ten), whichever is the taller, and at most the room.
const SHELF_BASE: f64 = 143.0;
const SHELF_SLOTS_BASE: f64 = 99.0;

/// The views of the pages: a list with names, a grid of pictures with names under them, or the slots with no names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    List,
    Grid,
    Slots,
}

/// What a book window shows: a book in a main slot of the character, a book of the library (a path down from a shelf), or
/// a shelf of the library (its records, with no path). The geometry and the clicks follow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Book,
    Library,
    Shelf,
}

/// Whether a main slot number is one of the library's shelves (see [`MY_SHELF`] and [`GAME_SHELF`]).
pub fn is_shelf(slot: i32) -> bool {
    slot == MY_SHELF || slot == GAME_SHELF
}

/// The words of a shelf in `[gui-blueprint-library]`: its tab's and its tooltip's key. "My blueprints" for any slot
/// but the game's.
fn shelf_keys(slot: i32) -> (&'static str, &'static str) {
    if slot == GAME_SHELF {
        ("game-blueprints-title", "game-blueprints-title-tooltip")
    } else {
        ("private-shelf", "private-shelf-tooltip")
    }
}

/// What the hand holds, as the window's clicks see it: nothing, a blueprint, planner or book from a stack (`from` is its
/// main slot, or -1 for the library stack), or anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandItem {
    Empty,
    Planner(i32),
    Other,
}

/// Which part of the screen a window part is in: the window, its dialog, or the delete question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plane {
    Window,
    Edit,
    Question,
}

/// What the mouse is over in the book's window (or in its dialog or question while they are open): a header button, the
/// view buttons, the name or its pencil, a main slot of the character (1 and up), a place of the book (1 and up), the
/// window's right panel elsewhere, or in the dialog its close button, name, description, an icon slot (1 to 4), its green
/// button or the dialog elsewhere; in the question its two buttons or elsewhere in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Main(u32),
    Pencil,
    Name,
    Copy,
    Upgrade,
    Export,
    Delete,
    View(View),
    Place(u32),
    Panel,
    EditClose,
    EditName,
    EditText,
    EditIcon(u32),
    Confirm,
    EditPanel,
    Back,
    DeleteBook,
    Question,
    /// A shelf's tab (its shelf's slot number: `MY_SHELF` or `GAME_SHELF`).
    Shelf(i32),
}

/// What a click or key does beyond the window's own state, for the caller to act on. A page's path is the book's path
/// and the page's place at its end (see [`Open::path`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing for the caller to do.
    Nothing,
    /// Close the window.
    Close,
    /// A main slot of the character was clicked: the caller takes the click as the character's window does.
    Main(u32),
    /// A main slot was clicked with Shift or Ctrl and nothing of the book's in the hand: the caller moves the stack in it
    /// into the book (if it is a blueprint, planner or book).
    MoveIn(u32),
    /// Take the page at the path: to the hand (`BookTake::Hand`), to the inventory (`One`), or every page of its kind to
    /// the inventory (`All`).
    Take(Vec<u32>, BookTake),
    /// Open the page's own window: a blueprint's, a planner's, or a book's (its path and item).
    OpenPage(Vec<u32>, String),
    /// Put what is in the hand into the place, from the main slot `from` (-1 the library stack).
    Put { place: u32, from: i32 },
    /// The hand holds something no place takes: the notice is the caller's.
    Refused,
    /// The active page moves on by `step` (1 or -1): the cycle keys.
    Page(i32),
    /// The copy button: the book goes into the hand as a copy, and the window closes.
    Copy,
    /// The export button: the book's string window opens (see `string_window`).
    Export,
    /// The delete question's "Delete book": the book goes, and the window closes.
    Delete,
    /// "Confirm" of the dialog: the label to save, with its icons.
    Label { name: String, text: String, icons: Vec<BlueprintIcon> },
    /// Open the signal picker for the icon slot (1 to 4) of the dialog.
    Pick(u32),
    /// A view button was chosen: the caller keeps it for the next book.
    View(View),
    /// Escape in a book of the library: the window goes back to the book above it, or to the shelf (see
    /// [`Open::parent_ref`]).
    Back,
    /// A shelf's tab was chosen: the library shows that shelf (`MY_SHELF` or `GAME_SHELF`).
    Shelf(i32),
    /// The library copy in the hand is let go of, at the place it came from: as Q does (the caller puts it away).
    LetGo,
}

/// The book window's state. `info` is the last answer (`bkw`) for `slot`, and `path` the book's path (see the module's
/// paths; empty for the book in `slot` itself). `scroll` is the first row in view, `edit` the dialog, `asking` the delete
/// question, and `hand_from` the place a page in the hand came from (it shows the hand). `name_w` is the width of the last
/// line's name, measured by [`Open::measure`] (0 until then).
#[derive(Debug, Clone)]
pub struct Open {
    /// The book's main slot.
    pub slot: i32,
    /// The book's path: the places down to it from the main slot, the outermost book's first (empty for the book in
    /// the slot itself).
    pub path: Vec<u32>,
    /// The names of the books above this one in the path, the outermost first, as the windows were opened one from
    /// another (see [`BookRef`]). Empty names are shown as unnamed.
    pub names: Vec<String>,
    pub info: BookPart,
    /// The character's number of main slots.
    pub slots: u32,
    pub view: View,
    /// The first row in view (0 at the top).
    pub scroll: usize,
    /// The dialog, when it is open.
    pub edit: Option<Edit>,
    /// The delete question is up.
    pub asking: bool,
    /// The place the page in the hand was taken from, if there is one.
    pub hand_from: Option<u32>,
    /// The width of the last line's name (interface pixels), set by [`Open::measure`].
    pub name_w: f64,
    /// The width of the delete question: its text's width plus its margins, and at least the blueprint's 310. Set by
    /// [`Open::measure`] (310 until then).
    pub question_w: f64,
}

/// The item an open blueprint, planner or book window shows, by its main slot and the game's number for it, so that the
/// window follows it when the inventory is sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Followed {
    slot: i32,
    number: u64,
}

/// The slot the window's item is in now: `slot` is where the window has it, `numbers` the main inventory's (slot, number)
/// pairs. What was followed is kept in `followed`, set anew when the window shows another slot. The slot stays when the
/// item has no number or isn't in the inventory any more.
pub fn follow(followed: &mut Option<Followed>, slot: i32, numbers: &[(u32, u64)]) -> i32 {
    let at = |number: u64| numbers.iter().find(|(_, n)| *n == number).and_then(|(s, _)| i32::try_from(*s).ok());
    if let Some(was) = followed.filter(|f| f.slot == slot)
        && let Some(now) = at(was.number)
    {
        *followed = Some(Followed { slot: now, number: was.number });
        return now;
    }
    *followed = numbers
        .iter()
        .find(|(s, _)| i32::try_from(*s) == Ok(slot))
        .map(|(_, number)| Followed { slot, number: *number });
    slot
}

/// A book as the client asks for it again: its main slot, its path and the names of the books above it (see
/// [`Open::names`]). A page window goes back to its book with one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookRef {
    pub slot: i32,
    pub path: Vec<u32>,
    pub names: Vec<String>,
}

/// The names of the two cycle keys as the hint shows them, each as its binding's words (see [`binding_text`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CycleKeys {
    pub forwards: String,
    pub backwards: String,
    /// When both cycle controls are the mouse wheel with the same modifiers: the modifiers' words and " + " ("Shift + "),
    /// for the short hint (see [`hint_runs`]). None otherwise.
    pub wheel: Option<String>,
}

impl CycleKeys {
    /// The two cycle controls' first bindings from `keybinds`, in the game's words.
    pub fn of(keybinds: &Keybinds, words: &Words) -> Self {
        let word = |key: &str| words.ui("control-keys", key).to_string();
        let name =
            |control: Control| keybinds.bindings(control).first().map_or_else(String::new, |b| binding_text(b, word));
        let first = |control: Control| keybinds.bindings(control).first().copied();
        let wheel = match (first(Control::CycleBlueprintForwards), first(Control::CycleBlueprintBackwards)) {
            (Some(f), Some(b)) if is_wheel(f.input) && is_wheel(b.input) && f.mods == b.mods => {
                Some(modifier_prefix(f.mods, word))
            }
            _ => None,
        };
        Self {
            forwards: name(Control::CycleBlueprintForwards),
            backwards: name(Control::CycleBlueprintBackwards),
            wheel,
        }
    }
}

/// Whether an input is a turn of the mouse wheel.
fn is_wheel(input: Input) -> bool {
    matches!(input, Input::WheelUp | Input::WheelDown)
}

/// The words of the modifiers held, each followed by " + " ("Shift + "), or nothing when none is held.
pub fn modifier_prefix(mods: Mods, word: impl Fn(&str) -> String) -> String {
    let mut text = String::new();
    for (on, key) in [(mods.shift, "shift"), (mods.control, "control"), (mods.alt, "alt")] {
        if on {
            text.push_str(&word(key));
            text.push_str(" + ");
        }
    }
    text
}

/// A binding in the game's words, as the hint shows a control's keys: the modifiers, then the input, joined by `+`. The
/// wheel and the mouse buttons are `[control-keys]` words; `word` gives them.
pub fn binding_text(binding: &Binding, word: impl Fn(&str) -> String) -> String {
    let mut parts = Vec::new();
    for (on, key) in [(binding.mods.shift, "shift"), (binding.mods.control, "control"), (binding.mods.alt, "alt")] {
        if on {
            parts.push(word(key));
        }
    }
    parts.push(match binding.input {
        Input::WheelUp => word("mouse-wheel-up"),
        Input::WheelDown => word("mouse-wheel-down"),
        Input::Mouse(MouseButton::Left) => word("mouse-button-1"),
        Input::Mouse(MouseButton::Right) => word("mouse-button-2"),
        Input::Mouse(MouseButton::Middle) => word("mouse-button-3"),
        Input::Mouse(other) => format!("{other:?}"),
        Input::Alt => word("alt"),
        Input::Key(key) => {
            let name = format!("{key:?}");
            name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(&name).to_string()
        }
    });
    parts.join(" + ")
}

/// Whether a window of the book's answers is the one waited for: the request number `pending` (the last one the window
/// sent) is the answer's `q`. Answers of older requests are dropped.
pub fn answer_taken(pending: Option<u32>, q: u32) -> bool {
    pending == Some(q)
}

/// The item in main slot `slot` (from 1), if it holds one.
pub fn slot_item(main: &[Slot], slot: i32) -> Option<&ItemId> {
    let index = usize::try_from(slot.checked_sub(1)?).ok()?;
    main.get(index)?.as_ref().map(|(item, _)| item)
}

/// Whether the main slot `slot` holds a book, by `is_book` for its item. A window of a book closes when it doesn't.
pub fn slot_holds_book(main: &[Slot], slot: i32, is_book: impl Fn(&ItemId) -> bool) -> bool {
    slot_item(main, slot).is_some_and(is_book)
}

/// Whether the hand holds a page of the library stack that a book window's clicks can use: the library stack holds it
/// when the area hand holds something there (`held`, in slot `area_slot`). Its page goes back to its book when it is
/// built, taken or put away, so the window's "from" place is forgotten then (see `Open::hand_from`).
pub fn library_holds(held: bool, area_slot: i32) -> bool {
    held && area_slot == -1
}

/// What the hand is to a book window's clicks (see [`HandItem`]): a page of the library stack, a planner or book from a
/// main slot (`planner_slot`), anything else, or nothing. `library` is [`library_holds`], `hand_holds` whether the
/// character's hand or the area hand holds an item.
pub fn hand_item(library: bool, planner_slot: Option<i32>, hand_holds: bool) -> HandItem {
    match (library, planner_slot, hand_holds) {
        (true, _, _) => HandItem::Planner(-1),
        (false, Some(slot), _) => HandItem::Planner(slot),
        (false, None, true) => HandItem::Other,
        (false, None, false) => HandItem::Empty,
    }
}

/// Whether the answer for `asked` is for another book than the open window's (its slot or its path differs), so that the
/// window is built anew from it rather than answered.
pub fn replaces_window(open_slot: i32, open_path: &[u32], asked: &BookRef) -> bool {
    open_slot != asked.slot || open_path != asked.path.as_slice()
}

/// Whether main slot `n` is the open book's own slot.
pub fn is_own_slot(n: u32, open_slot: i32) -> bool {
    i32::try_from(n).is_ok_and(|n| n == open_slot)
}

/// Whether the book must be asked for again after a click on its own slot: the click's `slots` count `touch` (taken at the
/// click) is not the count `seen` now, so a later `slots` has come and shows what the click did.
pub fn slots_changed(touch: Option<u64>, seen: u64) -> bool {
    touch.is_some_and(|t| t != seen)
}

/// What Q does in the book window: a page of the library stack goes back into its book (`Library`), a new tool from
/// the area hand is put away (`Tool`), and anything else in the hand is cleared as Q clears it elsewhere (`Hand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QAction {
    Library,
    Tool,
    Hand,
}

/// The action of Q in the book window, for whether the area hand holds something (`held`) and in which slot `area_slot`
/// (-1 for the library stack, 0 for a new tool, above 0 for a tool from a main slot).
pub fn q_action(held: bool, area_slot: i32) -> QAction {
    match (held, area_slot) {
        (true, -1) => QAction::Library,
        (true, 0) => QAction::Tool,
        _ => QAction::Hand,
    }
}

/// The main slot a page went out of into a book, for a `BookPut` from that slot: None for the library stack (-1) and for
/// nothing.
pub fn from_slot(from: i32) -> Option<u32> {
    u32::try_from(from).ok().filter(|slot| *slot > 0)
}

/// The bridge command a window's outcome sends, for the request `q` of the book at `slot` and `path` (see [`Outcome`]).
/// None for the outcomes that send none, and for those the caller sends itself (the page's window, the picker, the
/// notice, the cycle of the hand, the copy's hand). A page's path is its book's path and its place.
pub fn command(outcome: &Outcome, q: u32, slot: i32, path: &[u32]) -> Option<Command> {
    let path = path.to_vec();
    Some(match outcome {
        Outcome::Take(page, how) => Command::BookTake { q, slot, path: page.clone(), how: *how },
        Outcome::Put { place, from } => Command::BookPut { q, slot, path, place: *place, from: *from },
        Outcome::Page(step) => Command::BookPage { q: Some(q), slot, path, step: *step },
        Outcome::Label { name, text, icons } => {
            Command::BookLabel { q, slot, path, name: name.clone(), text: text.clone(), icons: icons.clone() }
        }
        Outcome::Copy => Command::PlannerCopy { q, slot, path },
        Outcome::Delete => Command::BlueprintDelete { slot, path },
        _ => return None,
    })
}

/// The line the window writes for its book (`book: open|now slot S path P, N pages, active A`): `now` for an answer
/// that changes the open window. The path is the book's path (`[]` for the book in the slot itself).
pub fn log_line(info: &BookPart, path: &[u32], now: bool) -> String {
    let word = if now { "now" } else { "open" };
    format!("book: {word} slot {} path {path:?}, {} pages, active {}", info.slot, info.pages.len(), info.active)
}

/// The window's measured layout for a screen: its place, its height, its rows, the rows in view and the scroll.
#[derive(Clone, Copy, Debug)]
struct Frame {
    place: Place,
    view: View,
    kind: Kind,
    height: f64,
    rows: usize,
    shown: usize,
    scroll: usize,
}

impl Open {
    /// The window for the book `info` at `path` (empty for the book in its slot), whose books above are `names`, with the
    /// character's `slots` main slots and the `view` the book was last shown in. Nothing is asked and nothing is open.
    pub fn new(info: BookPart, path: Vec<u32>, names: Vec<String>, slots: u32, view: View) -> Self {
        Self {
            slot: info.slot,
            path,
            names,
            info,
            slots,
            view,
            scroll: 0,
            edit: None,
            asking: false,
            hand_from: None,
            name_w: 0.0,
            question_w: CONFIRM_WIDTH,
        }
    }

    /// The places the book shows: one more than its last used place (`size`), so that there is an empty one after it.
    pub fn places(&self) -> u32 {
        self.info.size + 1
    }

    /// The books above this one that have a line of their own: the books down to it in a book of the character, and those
    /// below the shelf in a library's book (the shelf has its own line, and `names` holds no entry for it).
    fn above(&self) -> usize {
        match self.kind() {
            Kind::Library => self.path.len().saturating_sub(1),
            _ => self.path.len(),
        }
    }

    /// The lines beside the picture: the character's (or the shelf's), the books above this one, and this one (with its
    /// pencil).
    fn lines(&self) -> usize {
        self.above() + 2
    }

    /// What the window shows (see [`Kind`]): a shelf is a library's slot with no path, a library book one with a path.
    pub fn kind(&self) -> Kind {
        if !self.in_library() {
            Kind::Book
        } else if self.root() {
            Kind::Shelf
        } else {
            Kind::Library
        }
    }

    /// Whether the window is of the library, a shelf or a book of it (its slot is a shelf's).
    pub fn in_library(&self) -> bool {
        is_shelf(self.slot)
    }

    /// Whether the window is a shelf itself: a shelf's slot with no path.
    pub fn root(&self) -> bool {
        self.in_library() && self.path.is_empty()
    }

    /// The book above this one, as a reference to ask for it: a library book's parent (the shelf itself for a book of
    /// the shelf). None for anything but a library book.
    pub fn parent_ref(&self) -> Option<BookRef> {
        if self.kind() != Kind::Library {
            return None;
        }
        let mut path = self.path.clone();
        path.pop();
        let mut names = self.names.clone();
        names.pop();
        Some(BookRef { slot: self.slot, path, names })
    }

    /// The path of the page at `place`: the book's path and the place at its end.
    pub fn page_path(&self, place: u32) -> Vec<u32> {
        let mut path = self.path.clone();
        path.push(place);
        path
    }

    /// The page at `place`, if the place holds one.
    pub fn page(&self, place: u32) -> Option<&BookPage> {
        self.info.pages.iter().find(|p| p.place == place)
    }

    /// The page's name as it is drawn: its label, or the item's name when it has none.
    fn page_name(&self, place: u32, words: &Words) -> Option<String> {
        let page = self.page(place)?;
        Some(if page.label.is_empty() { words.item(&page.item).to_string() } else { page.label.clone() })
    }

    /// The last line's name as it is drawn: the book's name, or the words for an unnamed book.
    fn last_name(&self, words: &Words) -> String {
        if self.info.name.is_empty() {
            words.ui("gui-blueprint-library", "blueprint-book").to_string()
        } else {
            self.info.name.clone()
        }
    }

    /// The book this window shows, as a reference to ask for it again (see [`BookRef`]).
    pub fn book_ref(&self) -> BookRef {
        BookRef { slot: self.slot, path: self.path.clone(), names: self.names.clone() }
    }

    /// The names of the books above a page of this book, which is this book's own name after the ones above. A shelf is
    /// no book of the names: a book of the shelf has none above it.
    pub fn child_names(&self) -> Vec<String> {
        let mut names = self.names.clone();
        if !self.root() {
            names.push(self.info.name.clone());
        }
        names
    }

    /// The lines beside the picture as they are drawn, each with whether it is the last (the bold one): `first` (the
    /// character's or the shelf's word), the names of the books above (`unnamed` for an empty name), and `last`.
    fn line_texts(&self, first: String, unnamed: &str, last: String) -> Vec<(String, bool)> {
        let mut lines = vec![(first, false)];
        lines.extend((0..self.above()).map(|i| {
            let name = self.names.get(i).map_or("", String::as_str);
            (if name.is_empty() { unnamed.to_string() } else { name.to_string() }, false)
        }));
        lines.push((last, true));
        lines
    }

    /// Measures the last line's name (in the bold font) into `name_w`, and the delete question's width into `question_w`
    /// (interface pixels). The window calls this before each drawing.
    pub fn measure(&mut self, ui: &mut Ui, gui: &GuiDb, words: &Words) {
        let name = self.last_name(words);
        self.name_w =
            gui.fonts.get("default-bold").map_or(0.0, |font| f64::from(ui.text_width(font, font.size, &name)));
        let question = words.ui("gui-blueprint-book", "confirm-blueprint-book-deletion");
        self.question_w = gui.fonts.get("default").map_or(CONFIRM_WIDTH, |font| {
            (f64::from(ui.text_width(font, font.size, question)) + QUESTION_MARGIN).max(CONFIRM_WIDTH)
        });
    }

    /// The delete question's place on the screen, for the window's place and scale (see [`Open::question_w`]).
    pub fn question_place(&self, screen: (u32, u32), ui_scale: f64) -> Place {
        confirm_place_width(self.question_w, screen, ui_scale)
    }

    /// The frame for a screen and an interface scale: its place, its height, and its rows and scroll.
    fn frame(&self, screen: (u32, u32), ui_scale: f64) -> Frame {
        let room = (f64::from(screen.1) / ui_scale - SCREEN_RESERVE).max(0.0);
        let kind = self.kind();
        let (height, shown) = if kind == Kind::Shelf {
            let height = shelf_height(self.view, self.slots, self.places(), room);
            (height, shelf_shown_rows(self.view, height))
        } else {
            let height = frame_height(self.view, self.slots, self.lines(), self.places(), room);
            (height, shown_rows(self.view, self.lines(), height))
        };
        let width = width_of(self.view);
        let scale = ui_scale.min(f64::from(screen.0) / width).min(f64::from(screen.1) / height);
        let rows = rows_of(self.view, self.places());
        let shown = shown.min(rows);
        Frame {
            place: centred(width, height, screen, scale),
            view: self.view,
            kind,
            height,
            rows,
            shown,
            scroll: self.scroll.min(rows - shown),
        }
    }

    /// The window's place on the screen: its rectangle and its scale.
    pub fn window(&self, screen: (u32, u32), ui_scale: f64) -> Place {
        self.frame(screen, ui_scale).place
    }

    /// Moves the scroll by `steps` rows (positive up, towards the top), within the rows that are not in view. Nothing
    /// while the dialog or the question is up.
    pub fn wheel(&mut self, steps: i32, screen: (u32, u32), ui_scale: f64) {
        if self.edit.is_some() || self.asking {
            return;
        }
        let frame = self.frame(screen, ui_scale);
        let next = frame.scroll as i64 - i64::from(steps);
        self.scroll = next.clamp(0, (frame.rows - frame.shown) as i64) as usize;
    }

    /// The answer to a `bkw` (`info`). An answer for another slot changes nothing and keeps the window open (true); a
    /// missing book closes it (false); else the window shows the answer (true).
    pub fn answer(&mut self, info: BookPart) -> bool {
        if info.slot != self.slot {
            return true;
        }
        if info.missing {
            return false;
        }
        self.info = info;
        true
    }

    /// The hit at a point of the screen: the dialog first when it is open, then the question, then the window. None
    /// outside all of them.
    pub fn hit(&self, point: (f64, f64), screen: (u32, u32), ui_scale: f64) -> Option<Hit> {
        if self.edit.is_some() {
            return edit_hit(to_window(edit_place(screen, ui_scale), point));
        }
        if self.asking {
            return question_hit(to_window(self.question_place(screen, ui_scale), point), self.question_w);
        }
        let frame = self.frame(screen, ui_scale);
        self.window_hit(&frame, to_window(frame.place, point))
    }

    /// The hit at a point of the window (interface pixels).
    fn window_hit(&self, frame: &Frame, p: (f64, f64)) -> Option<Hit> {
        let width = width_of(frame.view);
        if !inside([0.0, 0.0, width, frame.height], p) {
            return None;
        }
        if inside(close_box(width), p) {
            return Some(Hit::Close);
        }
        if let Some(n) = (1..=self.slots).find(|n| inside(main_slot(*n), p)) {
            return Some(Hit::Main(n));
        }
        // A library's window has no pencil and no name: its name opens nothing.
        if frame.kind == Kind::Book && inside(self.pencil_rect(), p) {
            return Some(Hit::Pencil);
        }
        if frame.kind == Kind::Book && inside(self.name_rect(), p) {
            return Some(Hit::Name);
        }
        // A shelf has no header.
        if frame.kind != Kind::Shelf {
            for (hit, from_right) in HEADER_BUTTONS {
                if inside(button_rect(width, from_right, HEADER_MIDDLE), p) {
                    return Some(hit);
                }
            }
        }
        for (view, _) in VIEWS {
            if view_rect(frame.kind, width, view).is_some_and(|r| inside(r, p)) {
                return Some(Hit::View(view));
            }
        }
        if frame.kind == Kind::Shelf {
            for (slot, _, _) in SHELF_TABS {
                if tab_rect(slot).is_some_and(|r| inside(r, p)) {
                    return Some(Hit::Shelf(slot));
                }
            }
        }
        if let Some(n) = self.place_at(frame, p) {
            return Some(Hit::Place(n));
        }
        inside(right_panel(frame), p).then_some(Hit::Panel)
    }

    /// The place (in view) whose cell holds the point `p` (window pixels).
    fn place_at(&self, frame: &Frame, p: (f64, f64)) -> Option<u32> {
        let per = per_row(frame.view) as u32;
        let first = frame.scroll as u32 * per + 1;
        let last = ((frame.scroll + frame.shown) as u32 * per).min(self.places());
        (first..=last).find(|n| self.cell_rect(frame, *n).is_some_and(|r| inside(r, p)))
    }

    /// The row (from the scroll) and the column of place `n` when it is in view.
    fn in_view(&self, frame: &Frame, n: u32) -> Option<(usize, usize)> {
        if n == 0 || n > self.places() {
            return None;
        }
        let i = (n - 1) as usize;
        let per = per_row(frame.view);
        let (row, column) = (i / per, i % per);
        (row >= frame.scroll && row < frame.scroll + frame.shown).then(|| (row - frame.scroll, column))
    }

    /// The picture square of place `n` (window pixels), when it is in view.
    fn square(&self, frame: &Frame, n: u32) -> Option<[f64; 4]> {
        let (row, column) = self.in_view(frame, n)?;
        let row = row as f64;
        let column = column as f64;
        let top = pages_top(frame.kind, frame.view);
        Some(match frame.view {
            View::List => [LIST_X, top + LIST_PITCH * row, PAGE, PAGE],
            View::Grid => [LIST_X + GRID_PITCH_X * column, top + GRID_PITCH_Y * row, PAGE, PAGE],
            View::Slots => [SLOTS_X + SLOT * column, top + SLOT * row, SLOT, SLOT],
        })
    }

    /// The hit cell of place `n` (window pixels), when it is in view: the row of the list, the cell of the grid, the
    /// square of the slots.
    fn cell_rect(&self, frame: &Frame, n: u32) -> Option<[f64; 4]> {
        let square = self.square(frame, n)?;
        Some(match frame.view {
            View::List => [square[0], square[1], width_of(frame.view) - RIGHT_MARGIN - LIST_X, LIST_PITCH],
            View::Grid => [square[0], square[1], GRID_PITCH_X, GRID_PITCH_Y],
            View::Slots => square,
        })
    }

    /// The last line's name, its place at the end of the lines (window pixels).
    fn name_rect(&self) -> [f64; 4] {
        let (x, middle) = self.last_line();
        [x, middle - NAME_HEIGHT / 2.0, self.name_w, NAME_HEIGHT]
    }

    /// The pencil after the last line's name.
    fn pencil_rect(&self) -> [f64; 4] {
        let (x, middle) = self.last_line();
        [x + self.name_w + PENCIL_GAP, middle - PENCIL / 2.0, PENCIL, PENCIL]
    }

    /// The x and the middle y of the last line (window pixels): it is the deepest line.
    fn last_line(&self) -> (f64, f64) {
        let depth = (self.lines() - 1) as f64;
        (LINE_X + LINE_INDENT * depth, LINE_MIDDLE + LINE_STEP * depth)
    }

    /// The rectangle a hit's tooltip is over, in the window's interface pixels: a header button, a view button, a main
    /// slot, or a place's square. None for the other hits.
    pub fn hit_rect(&self, hit: Hit, screen: (u32, u32), ui_scale: f64) -> Option<[f64; 4]> {
        let frame = self.frame(screen, ui_scale);
        let width = width_of(frame.view);
        match hit {
            Hit::Copy | Hit::Upgrade | Hit::Export | Hit::Delete => header_rect(width, hit),
            Hit::View(view) => view_rect(frame.kind, width, view),
            Hit::Shelf(slot) => tab_rect(slot),
            Hit::Main(n) => Some(main_slot(n)),
            Hit::Place(n) => self.square(&frame, n),
            _ => None,
        }
    }

    /// The rectangle of a part for the script's mouse, with the plane it is in (its own pixels for the dialog and the
    /// question, the window's else). None for a part that is not in view.
    pub fn part_rect(&self, part: Hit, screen: (u32, u32), ui_scale: f64) -> Option<([f64; 4], Plane)> {
        let frame = self.frame(screen, ui_scale);
        let width = width_of(frame.view);
        Some(match part {
            Hit::EditClose => (EDIT_CLOSE, Plane::Edit),
            Hit::EditName => (EDIT_NAME, Plane::Edit),
            Hit::EditText => (EDIT_TEXT, Plane::Edit),
            Hit::EditIcon(n) => (edit_icon(n), Plane::Edit),
            Hit::Confirm => (EDIT_CONFIRM, Plane::Edit),
            Hit::Back => (confirm_rects(self.question_w).1, Plane::Question),
            Hit::DeleteBook => (confirm_rects(self.question_w).2, Plane::Question),
            Hit::Close => (close_box(width), Plane::Window),
            Hit::Pencil => (self.pencil_rect(), Plane::Window),
            Hit::Name => (self.name_rect(), Plane::Window),
            Hit::Place(n) => (self.cell_rect(&frame, n)?, Plane::Window),
            other => (self.hit_rect(other, screen, ui_scale)?, Plane::Window),
        })
    }

    /// What a hit's tooltip shows: a header button's or a view button's text, a main slot's item (as the character's window
    /// shows it), or a page's name (its label, else its item's name). `main` is the character's main slots. None for a place
    /// with nothing in it.
    pub fn tip_subject(&self, hit: Hit, words: &Words, main: &[Slot]) -> Option<Subject> {
        match hit {
            // The library's upgrade and delete are idle: they have no tooltip.
            Hit::Upgrade | Hit::Delete if self.in_library() => None,
            Hit::Copy => Some(Subject::Text(words.ui("gui", "copy-this").to_string())),
            Hit::Upgrade => Some(Subject::Text(words.ui("gui", "upgrade-blueprint-book-tooltip").to_string())),
            Hit::Export => Some(Subject::Text(words.ui("gui", "export-to-string").to_string())),
            Hit::Delete => Some(Subject::Text(words.ui("gui", "destroy-book").to_string())),
            Hit::Shelf(slot) => Some(Subject::Text(words.ui("gui-blueprint-library", shelf_keys(slot).1).to_string())),
            Hit::View(view) => Some(Subject::Text(words.ui("gui-blueprint-library", view_keys(view).0).to_string())),
            Hit::Main(n) => {
                main.get((n as usize).checked_sub(1)?)?.as_ref().map(|(item, _)| Subject::Item(item.clone()))
            }
            Hit::Place(n) => {
                let page = self.page(n)?;
                if page.label.is_empty() {
                    Some(Subject::Item(ItemId::normal(&page.item)))
                } else {
                    Some(Subject::Title(page.label.clone()))
                }
            }
            _ => None,
        }
    }

    /// What a press does, for the hit under the mouse (see [`Hit`]), by `button`, with the keys `mods` held and what the
    /// hand holds (`hand`). With the dialog open only its parts act; with the question open only its two buttons.
    pub fn press(&mut self, hit: Option<Hit>, button: MouseButton, mods: ModifiersState, hand: HandItem) -> Outcome {
        if self.edit.is_some() {
            return self.press_edit(hit, button);
        }
        if self.asking {
            return self.press_question(hit, button);
        }
        if self.in_library() {
            return self.press_library(hit, button, mods, hand);
        }
        let left = button == MouseButton::Left;
        match hit {
            Some(Hit::Close) if left => Outcome::Close,
            Some(Hit::Main(n)) => {
                let moving = left && (mods.shift_key() || mods.control_key()) && !matches!(hand, HandItem::Planner(_));
                if moving { Outcome::MoveIn(n) } else { Outcome::Main(n) }
            }
            Some(Hit::Pencil | Hit::Name) if left => {
                self.edit = Some(self.new_edit());
                Outcome::Nothing
            }
            Some(Hit::Copy) if left => Outcome::Copy,
            Some(Hit::Export) if left => Outcome::Export,
            Some(Hit::Delete) if left => {
                self.asking = true;
                Outcome::Nothing
            }
            Some(Hit::View(view)) if left => {
                self.view = view;
                self.scroll = 0;
                Outcome::View(view)
            }
            Some(Hit::Place(n)) => self.press_place(n, left, mods, hand),
            _ => Outcome::Nothing,
        }
    }

    /// A press in a window of the library (a shelf or a book of it). The close button, a main slot of the character,
    /// the view buttons, Export and a shelf's other tab work. A left press on a place with the hand empty takes a copy
    /// of the page into the hand (Shift or Ctrl: into the inventory), and a right press opens it; Copy takes a copy of
    /// the book itself. With a copy in the hand, a left press on its place lets it go (`LetGo`). Every other press
    /// gives nothing: nothing is put into the library, and no notice is shown.
    fn press_library(
        &mut self,
        hit: Option<Hit>,
        button: MouseButton,
        mods: ModifiersState,
        hand: HandItem,
    ) -> Outcome {
        let left = button == MouseButton::Left;
        match hit {
            Some(Hit::Close) if left => Outcome::Close,
            Some(Hit::Export) if left => Outcome::Export,
            Some(Hit::Main(n)) => Outcome::Main(n),
            Some(Hit::View(view)) if left => {
                self.view = view;
                self.scroll = 0;
                Outcome::View(view)
            }
            Some(Hit::Shelf(slot)) if left && slot != self.slot => Outcome::Shelf(slot),
            Some(Hit::Copy) if left && !self.root() => {
                self.hand_from = None;
                Outcome::Take(self.path.clone(), BookTake::Hand)
            }
            Some(Hit::Place(n)) => self.press_library_place(n, left, mods, hand),
            _ => Outcome::Nothing,
        }
    }

    /// A press on a place of the library: see [`Open::press_library`].
    fn press_library_place(&mut self, n: u32, left: bool, mods: ModifiersState, hand: HandItem) -> Outcome {
        if hand != HandItem::Empty {
            return if left && self.hand_from == Some(n) { Outcome::LetGo } else { Outcome::Nothing };
        }
        let Some(page) = self.page(n) else { return Outcome::Nothing };
        let (path, item) = (self.page_path(n), page.item.clone());
        if !left {
            return Outcome::OpenPage(path, item);
        }
        // A library takes no "every page of its kind": Ctrl takes the copy into the inventory, as Shift does.
        if mods.shift_key() || mods.control_key() {
            return Outcome::Take(path, BookTake::One);
        }
        self.hand_from = Some(n);
        Outcome::Take(path, BookTake::Hand)
    }

    /// A press on a place. With a planner, blueprint or book in the hand a left press puts it there (with any keys). With
    /// something else in the hand a left press is refused. With the hand empty, a left press takes the page to the hand,
    /// Ctrl takes every page of its kind and Shift takes the page to the inventory, and a right press opens the page's window.
    fn press_place(&mut self, n: u32, left: bool, mods: ModifiersState, hand: HandItem) -> Outcome {
        match hand {
            HandItem::Planner(from) => {
                if !left {
                    return Outcome::Nothing;
                }
                self.hand_from = None;
                Outcome::Put { place: n, from }
            }
            HandItem::Other => {
                if left {
                    Outcome::Refused
                } else {
                    Outcome::Nothing
                }
            }
            HandItem::Empty => {
                let Some(page) = self.page(n) else { return Outcome::Nothing };
                let item = page.item.clone();
                let path = self.page_path(n);
                if mods.control_key() {
                    Outcome::Take(path, BookTake::All)
                } else if mods.shift_key() {
                    Outcome::Take(path, BookTake::One)
                } else if left {
                    self.hand_from = Some(n);
                    Outcome::Take(path, BookTake::Hand)
                } else {
                    Outcome::OpenPage(path, item)
                }
            }
        }
    }

    /// A press while the question is up: "Back" closes it, "Delete book" asks the caller to delete the book. Any other
    /// press does nothing.
    fn press_question(&mut self, hit: Option<Hit>, button: MouseButton) -> Outcome {
        if button != MouseButton::Left {
            return Outcome::Nothing;
        }
        match hit {
            Some(Hit::Back) => {
                self.asking = false;
                Outcome::Nothing
            }
            Some(Hit::DeleteBook) => Outcome::Delete,
            _ => Outcome::Nothing,
        }
    }

    /// The dialog for the book's label: its name, description and icons, as the book has them.
    fn new_edit(&self) -> Edit {
        let mut icons = self.info.icons.clone();
        icons.sort_by_key(|i| i.index);
        Edit {
            name: TextField::with_text(self.info.name.clone(), NAME_BYTES, Count::Bytes, Allowed::Any),
            text: TextField::with_text(self.info.text.clone(), TEXT_BYTES, Count::Bytes, Allowed::Any),
            icons,
            focus: Focus::Name,
        }
    }

    /// A press in the dialog: a field takes the keyboard, an icon is picked (left) or emptied (right), the close button
    /// drops the dialog, and "Confirm" sends the label and closes the dialog.
    fn press_edit(&mut self, hit: Option<Hit>, button: MouseButton) -> Outcome {
        let left = button == MouseButton::Left;
        match hit {
            Some(Hit::EditName) if left => {
                self.focus(Focus::Name);
                Outcome::Nothing
            }
            Some(Hit::EditText) if left => {
                self.focus(Focus::Text);
                Outcome::Nothing
            }
            Some(Hit::EditIcon(n)) if left => Outcome::Pick(n),
            Some(Hit::EditIcon(n)) => {
                self.set_icon(n, None);
                Outcome::Nothing
            }
            Some(Hit::EditClose) if left => {
                self.edit = None;
                Outcome::Nothing
            }
            Some(Hit::Confirm) if left => self.confirm(),
            _ => Outcome::Nothing,
        }
    }

    /// Gives the keyboard to a dialog field. A field that gets it anew takes its text selected.
    fn focus(&mut self, focus: Focus) {
        let Some(edit) = self.edit.as_mut() else { return };
        if edit.focus != focus {
            edit.focus = focus;
            edit.field().focus();
        }
    }

    /// "Confirm": the label as the dialog holds it, sent with the dialog closed.
    fn confirm(&mut self) -> Outcome {
        let Some(edit) = self.edit.take() else { return Outcome::Nothing };
        Outcome::Label { name: edit.name.text, text: edit.text.text, icons: edit.icons }
    }

    /// Escape: the dialog is dropped, else the question goes back, else the window closes.
    pub fn escape(&mut self) -> Outcome {
        if self.edit.is_some() {
            self.edit = None;
            Outcome::Nothing
        } else if self.asking {
            self.asking = false;
            Outcome::Nothing
        } else if self.kind() == Kind::Library {
            Outcome::Back
        } else {
            Outcome::Close
        }
    }

    /// Enter: in the name it confirms the dialog; in the description it adds a line break (when the text has room),
    /// and a selected text is cleared first. Nothing without the dialog.
    pub fn enter(&mut self) -> Outcome {
        let Some(focus) = self.edit.as_ref().map(|e| e.focus) else { return Outcome::Nothing };
        match focus {
            Focus::Name => self.confirm(),
            Focus::Text => {
                if let Some(edit) = self.edit.as_mut() {
                    if edit.text.selected {
                        edit.text.text.clear();
                        edit.text.selected = false;
                    }
                    if edit.text.text.len() < TEXT_BYTES {
                        edit.text.text.push('\n');
                    }
                }
                Outcome::Nothing
            }
        }
    }

    /// The cycle keys: the active page moves on by `step`, unless the dialog or the question is up, or the window is of
    /// the library (it has no active page to change).
    pub fn cycle(&self, step: i32) -> Outcome {
        if self.edit.is_some() || self.asking || self.in_library() { Outcome::Nothing } else { Outcome::Page(step) }
    }

    /// Whether the dialog is open, so that the keys are its text (see [`Open::typed`]).
    pub fn typing(&self) -> bool {
        self.edit.is_some()
    }

    /// Types `text` into the dialog's field that has the keyboard. True when the dialog took it.
    pub fn typed(&mut self, text: &str) -> bool {
        let Some(edit) = self.edit.as_mut() else { return false };
        edit.field().type_text(text);
        true
    }

    /// Backspace in the dialog's field that has the keyboard. True when the dialog took it.
    pub fn backspace(&mut self) -> bool {
        let Some(edit) = self.edit.as_mut() else { return false };
        edit.field().backspace();
        true
    }

    /// Sets the dialog's icon `index` (1 to 4) to `icon`, or empties it. The icons stay in order. Nothing without the
    /// dialog or for another index.
    pub fn set_icon(&mut self, index: u32, icon: Option<BlueprintIcon>) {
        let Some(edit) = self.edit.as_mut() else { return };
        if !(1..=ICONS).contains(&index) {
            return;
        }
        edit.icons.retain(|i| i.index != index);
        if let Some(icon) = icon {
            edit.icons.push(BlueprintIcon { index, ..icon });
            edit.icons.sort_by_key(|i| i.index);
        }
    }
}

/// The window's width for a view.
fn width_of(view: View) -> f64 {
    match view {
        View::Slots => SLOTS_WIDTH,
        View::List | View::Grid => WIDTH,
    }
}

/// The places a row holds: one in the list, six in the grid, ten in the slots.
fn per_row(view: View) -> usize {
    match view {
        View::List => 1,
        View::Grid => GRID_COLUMNS,
        View::Slots => SLOTS_COLUMNS,
    }
}

/// The pitch of the rows: 92 for the list, 106 for the grid, 40 for the slots.
fn pitch(view: View) -> f64 {
    match view {
        View::List => LIST_PITCH,
        View::Grid => GRID_PITCH_Y,
        View::Slots => SLOT,
    }
}

/// The rows `places` places make in a view.
pub fn rows_of(view: View, places: u32) -> usize {
    (places as usize).div_ceil(per_row(view))
}

/// The height of the frame above its rows, for `lines` lines beside the picture: 232, and 26 for each line beyond two.
fn base_height(lines: usize) -> f64 {
    BASE_HEIGHT + LINE_STEP * lines.saturating_sub(2) as f64
}

/// The rows that fit under the base in a frame `height` high.
fn shown_rows(view: View, lines: usize, height: f64) -> usize {
    ((height - base_height(lines)) / pitch(view)).floor().max(0.0) as usize
}

/// The frame's height for a view, `lines` lines beside the picture and `places` places: the planners' frame height
/// (for the character's `slots`) or the base with the rows, whichever is the taller, and at most `room` (the screen's
/// height less 153, in interface pixels).
pub fn frame_height(view: View, slots: u32, lines: usize, places: u32, room: f64) -> f64 {
    let rows = rows_of(view, places) as f64;
    planner_window::frame_height(slots).max(base_height(lines) + rows * pitch(view)).min(room)
}

/// A shelf's frame height for a view, the character's `slots` and the shelf's `places`: 99 above the slots (40 a row of
/// ten, rounded up) or 143 above the places (a row's pitch each), whichever is the taller, and at most `room`.
pub fn shelf_height(view: View, slots: u32, places: u32, room: f64) -> f64 {
    let slot_rows = (slots as usize).div_ceil(SLOTS_COLUMNS) as f64;
    let rows = rows_of(view, places) as f64;
    (SHELF_SLOTS_BASE + SLOT * slot_rows).max(SHELF_BASE + pitch(view) * rows).min(room)
}

/// The rows of a shelf's places that fit under its base in a frame `height` high.
fn shelf_shown_rows(view: View, height: f64) -> usize {
    ((height - SHELF_BASE) / pitch(view)).floor().max(0.0) as usize
}

/// The top of the places: 222 in the list and the grid and 220 in the slots of a book, 137 and 135 in a shelf.
fn pages_top(kind: Kind, view: View) -> f64 {
    let shelf = kind == Kind::Shelf;
    match view {
        View::Slots if shelf => SHELF_SLOTS_TOP,
        View::Slots => SLOTS_TOP,
        _ if shelf => SHELF_PAGES_TOP,
        _ => PAGES_TOP,
    }
}

/// The middle of the view buttons: 189 in a book's window, 56 in a shelf's.
fn view_middle(kind: Kind) -> f64 {
    if kind == Kind::Shelf { SHELF_VIEW_MIDDLE } else { VIEW_MIDDLE }
}

/// A view button's rectangle in a window of `kind` and `width`.
fn view_rect(kind: Kind, width: f64, view: View) -> Option<[f64; 4]> {
    VIEWS.iter().find(|(v, _)| *v == view).map(|(_, from_right)| button_rect(width, *from_right, view_middle(kind)))
}

/// A shelf's tab rectangle, by its slot (None for another slot).
fn tab_rect(slot: i32) -> Option<[f64; 4]> {
    SHELF_TABS.iter().find(|(s, _, _)| *s == slot).map(|(_, x, w)| [*x, SHELF_TAB_TOP, *w, SHELF_TAB_HEIGHT])
}

/// The close button: 24 square, 36 from the window's right edge and 8 from its top, as the other windows have it.
fn close_box(width: f64) -> [f64; 4] {
    [width - 36.0, 8.0, 24.0, 24.0]
}

/// A header or view button's rectangle: 28 square, its middle `from_right` from the right panel's right edge (12 in from
/// the window's) and `middle` down.
fn button_rect(width: f64, from_right: f64, middle: f64) -> [f64; 4] {
    [width - RIGHT_MARGIN - from_right - BUTTON / 2.0, middle - BUTTON / 2.0, BUTTON, BUTTON]
}

/// A header button's rectangle, by its hit.
fn header_rect(width: f64, hit: Hit) -> Option<[f64; 4]> {
    HEADER_BUTTONS.iter().find(|(h, _)| *h == hit).map(|(_, from_right)| button_rect(width, *from_right, HEADER_MIDDLE))
}

/// The right panel's upper rectangle, below its header band and ending at y 160 (the hint's band is below it). A shelf's
/// right side is its band only, ending at y 124.
fn right_panel(frame: &Frame) -> [f64; 4] {
    let width = width_of(frame.view);
    let bottom = if frame.kind == Kind::Shelf { SHELF_BAND_BOTTOM } else { PANEL_END };
    [RIGHT_X, PANEL_TOP, width - RIGHT_X - RIGHT_MARGIN, bottom - PANEL_TOP]
}

/// The framed panels of the window's right side (window pixels), for a window of `kind`, `width` and `height`: a book's
/// upper panel (see [`right_panel`]) and its lower one, from the hint's band down to the bottom less 12; a shelf's one
/// panel, from the top of the band down to the same bottom.
fn right_frames(kind: Kind, width: f64, height: f64) -> Vec<[f64; 4]> {
    let panel_width = width - RIGHT_X - RIGHT_MARGIN;
    let bottom = height - PANEL_BOTTOM;
    if kind == Kind::Shelf {
        vec![[RIGHT_X, PANEL_TOP, panel_width, bottom - PANEL_TOP]]
    } else {
        let upper = [RIGHT_X, PANEL_TOP, panel_width, PANEL_END - PANEL_TOP];
        vec![upper, [RIGHT_X, BAND_TOP, panel_width, bottom - BAND_TOP]]
    }
}

/// The box a page's picture and its icons are in, in its square (window pixels): 64 in the middle of the list's and the
/// grid's square of 76, 32 in the middle of the slots' 40.
fn page_box(square: [f64; 4], view: View) -> [f64; 4] {
    let side = if view == View::Slots { 32.0 } else { 64.0 };
    let inset = (square[2] - side) / 2.0;
    [square[0] + inset, square[1] + inset, side, side]
}

/// A book's icon in its picture: the icon's rectangle `rect` in the `picture` box (window pixels) scaled by
/// [`BOOK_ICON_SCALE`] about the box's middle, with its middle at [`BOOK_ICON_MIDDLE_Y`]. The box is 64 units whatever its
/// size (see [`ITEM_ICON`]).
fn book_icon(rect: [f64; 4], picture: [f64; 4]) -> [f64; 4] {
    let unit = picture[2] / ITEM_ICON[2];
    let x = (rect[0] - picture[0]) / unit;
    let y = (rect[1] - picture[1]) / unit;
    let x = 32.0 + (x - 32.0) * BOOK_ICON_SCALE;
    let y = BOOK_ICON_MIDDLE_Y + (y - 32.0) * BOOK_ICON_SCALE;
    let (w, h) = (rect[2] / unit * BOOK_ICON_SCALE, rect[3] / unit * BOOK_ICON_SCALE);
    [picture[0] + x * unit, picture[1] + y * unit, w * unit, h * unit]
}

/// The two lines under a row of the list (window pixels): from 461 to the panel's right edge less 12, at [`LIST_LINE`]
/// under the row's top, the dark one and the light one under it. A window of `width` has them.
fn list_lines(square: [f64; 4], width: f64) -> [([f64; 4], [f32; 4]); 2] {
    let x = LIST_X;
    let w = width - RIGHT_MARGIN - RIGHT_MARGIN - LIST_X;
    let y = square[1] + LIST_LINE;
    [([x, y, w, 1.0], LIST_LINE_DARK), ([x, y + 1.0, w, 1.0], LIST_LINE_LIGHT)]
}

/// The hint's band, the header band's look, over the right panel's width.
fn hint_band(frame: &Frame) -> [f64; 4] {
    let width = width_of(frame.view);
    [RIGHT_X, BAND_TOP, width - RIGHT_X - RIGHT_MARGIN, BAND_HEIGHT]
}

/// The left panel's rectangle, the character's, below its header band.
fn left_panel(frame: &Frame) -> [f64; 4] {
    [LEFT_X, PANEL_TOP, LEFT_WIDTH, frame.height - PANEL_TOP - PANEL_BOTTOM]
}

/// The hit in the dialog (dialog pixels): its close button, name, description, icon slots and green button, else the
/// dialog's panel within the dialog; None outside the dialog.
fn edit_hit(p: (f64, f64)) -> Option<Hit> {
    if inside(EDIT_CLOSE, p) {
        return Some(Hit::EditClose);
    }
    if inside(EDIT_NAME, p) {
        return Some(Hit::EditName);
    }
    if inside(EDIT_TEXT, p) {
        return Some(Hit::EditText);
    }
    if let Some(n) = (1..=ICONS).find(|n| inside(edit_icon(*n), p)) {
        return Some(Hit::EditIcon(n));
    }
    if inside(EDIT_CONFIRM, p) {
        return Some(Hit::Confirm);
    }
    inside([0.0, 0.0, EDIT_WIDTH, EDIT_HEIGHT], p).then_some(Hit::EditPanel)
}

/// The hit in the delete question (its pixels, the question being `width` wide): "Back", "Delete book", or the question
/// elsewhere; None outside it.
fn question_hit(p: (f64, f64), width: f64) -> Option<Hit> {
    let (_, back, discard) = confirm_rects(width);
    if inside(back, p) {
        Some(Hit::Back)
    } else if inside(discard, p) {
        Some(Hit::DeleteBook)
    } else {
        inside([0.0, 0.0, width, CONFIRM_HEIGHT], p).then_some(Hit::Question)
    }
}

/// The hint's runs (see [`Run`]). With both cycle controls the mouse wheel with the same modifiers, the short line
/// `specific` ("Use __1__Mouse wheel to change active blueprint.", with the modifiers' words in `__1__`); else the long
/// `long` line, with the two cycle keys' words in their places (see [`CycleKeys`]). The control names are control runs.
pub fn hint_runs(keys: &CycleKeys, long: &str, specific: &str) -> Vec<Run> {
    match &keys.wheel {
        Some(modifiers) => style_runs(&specific.replace("__1__", modifiers)),
        None => placeholder_runs(
            long,
            &[(FORWARDS_PLACEHOLDER, keys.forwards.as_str()), (BACKWARDS_PLACEHOLDER, keys.backwards.as_str())],
        ),
    }
}

/// Adds a run to `runs`, unless the text is empty.
fn push_run(runs: &mut Vec<Run>, text: &str, control: bool) {
    if !text.is_empty() {
        runs.push(Run { text: text.to_string(), control });
    }
}

/// The runs of a text where each placeholder in `subs` is a control run with its value, the rest plain.
fn placeholder_runs(text: &str, subs: &[(&str, &str)]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut rest = text;
    while let Some((at, len, value)) = subs
        .iter()
        .filter_map(|(key, value)| rest.find(key).map(|at| (at, key.len(), *value)))
        .min_by_key(|(at, _, _)| *at)
    {
        push_run(&mut runs, &rest[..at], false);
        push_run(&mut runs, value, true);
        rest = &rest[at + len..];
    }
    push_run(&mut runs, rest, false);
    runs
}

/// The runs of a text where the part between `__CONTROL_STYLE_BEGIN__` and `__CONTROL_STYLE_END__` is a control run.
fn style_runs(text: &str) -> Vec<Run> {
    const BEGIN: &str = "__CONTROL_STYLE_BEGIN__";
    const END: &str = "__CONTROL_STYLE_END__";
    let mut runs = Vec::new();
    let mut rest = text;
    while let Some(begin) = rest.find(BEGIN) {
        push_run(&mut runs, &rest[..begin], false);
        let after = &rest[begin + BEGIN.len()..];
        let end = after.find(END).unwrap_or(after.len());
        push_run(&mut runs, &after[..end], true);
        rest = after.get(end + END.len()..).unwrap_or("");
    }
    push_run(&mut runs, rest, false);
    runs
}

/// The runs cut to fit `width`, with `…` at their end when they are cut (as [`cut_with_dots`] cuts a text). `measure`
/// gives a text's width.
pub fn cut_runs(runs: &[Run], width: f64, mut measure: impl FnMut(&str) -> f64) -> Vec<Run> {
    let whole: String = runs.iter().map(|r| r.text.as_str()).collect();
    if measure(&whole) <= width {
        return runs.to_vec();
    }
    let mut bounds: Vec<usize> = whole.char_indices().map(|(i, _)| i).collect();
    bounds.push(whole.len());
    let end = bounds.iter().rev().copied().find(|&i| measure(&format!("{}…", &whole[..i])) <= width).unwrap_or(0);
    let mut out = Vec::new();
    let mut from = 0;
    for run in runs {
        if from >= end {
            break;
        }
        let keep = (end - from).min(run.text.len());
        push_run(&mut out, &run.text[..keep], run.control);
        from += run.text.len();
    }
    push_run(&mut out, "…", false);
    out
}

/// The part of a text that fits in `width`, with `…` at its end when it is cut. `measure` gives a text's width.
pub fn cut_with_dots(text: &str, width: f64, mut measure: impl FnMut(&str) -> f64) -> String {
    if measure(text) <= width {
        return text.to_string();
    }
    let mut bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    bounds.push(text.len());
    let end = bounds.iter().rev().copied().find(|&i| measure(&format!("{}…", &text[..i])) <= width).unwrap_or(0);
    format!("{}…", &text[..end])
}

/// The icons of a picture, in the box `rect` (interface pixels): the big picture's places (see `big_icon_rects`), scaled
/// from the blueprint's 64 units to the box, in the order of the icons' indexes.
fn big_icons_in(rect: [f64; 4], icons: &[BlueprintIcon]) -> Vec<([f64; 4], &BlueprintIcon)> {
    let mut sorted: Vec<&BlueprintIcon> = icons.iter().collect();
    sorted.sort_by_key(|i| i.index);
    let k = rect[2] / ITEM_ICON[2];
    big_icon_rects(sorted.len())
        .into_iter()
        .zip(sorted)
        .map(|(r, icon)| {
            let at = [rect[0] + (r[0] - ITEM_ICON[0]) * k, rect[1] + (r[1] - ITEM_ICON[1]) * k, r[2] * k, r[3] * k];
            (at, icon)
        })
        .collect()
}

/// The icons drawn on the book's picture: its own, else the active page's (the picture is always the book item's own).
fn picture_icons(info: &BookPart) -> &[BlueprintIcon] {
    if !info.icons.is_empty() {
        return &info.icons;
    }
    info.pages.iter().find(|p| p.place == info.active).map_or(&[], |page| page.icons.as_slice())
}

/// The header button's style, its picture and whether it is idle (drawn disabled).
fn header_look(hit: Hit) -> (&'static str, &'static str, bool) {
    match hit {
        Hit::Copy => ("tool_button", "copy", false),
        Hit::Upgrade => ("tool_button_green", "upgrade_blueprint", true),
        Hit::Export => ("tool_button", "export_slot", false),
        _ => ("tool_button_red", "trash", false),
    }
}

/// The key of a view's word in `[gui-blueprint-library]`, and its picture in the game's sprites.
fn view_keys(view: View) -> (&'static str, &'static str) {
    match view {
        View::List => ("list-view", "list_view"),
        View::Grid => ("grid-view", "grid_view"),
        View::Slots => ("slots-view", "slots_view"),
    }
}

/// The drawing's state: the window's place, its mouse, and the hovered look's glow kept for the end of the drawing.
struct Paint<'a, 'b> {
    ui: &'b mut Ui,
    renderer: &'b mut Renderer,
    gui: &'a GuiDb,
    words: &'b Words,
    place: Place,
    out: &'b mut Vec<UiQuad>,
    glow: Option<(&'a Look, [f64; 4])>,
    hit: Option<Hit>,
    /// Whether an item (by name) is a book, from its prototype's type: a page that is one has smaller icons.
    books: &'b dyn Fn(&str) -> bool,
}

impl<'a> Paint<'a, '_> {
    /// A rectangle (interface pixels) on the screen.
    fn screen(&self, rect: [f64; 4]) -> [f64; 4] {
        to_screen(self.place, rect)
    }

    /// A look over `rect` with no glow.
    fn plain(&mut self, look: &Look, rect: [f64; 4]) {
        let at = self.screen(rect);
        self.ui.look(self.out, look, at, self.place.1);
    }

    /// A look over `rect`; a hovered one's glow is kept for the end.
    fn look(&mut self, look: &'a Look, rect: [f64; 4], hovered: bool) {
        let at = self.screen(rect);
        self.ui.slot_look(self.out, &mut self.glow, look, at, self.place.1, hovered);
    }

    /// A text in `font`, at `at` (interface pixels) aligned by `align` on its middle.
    fn text(&mut self, font: &FontStyle, at: [f64; 2], align: Align, colour: [f32; 4], text: &str) {
        text_in(self.ui, self.renderer, self.out, font, font.size, self.place, at, align, colour, text);
    }

    /// A heading in the name's font and the title colour, at `at` (interface pixels).
    fn heading(&mut self, at: [f64; 2], text: &str) {
        let gui = self.gui;
        if let Some((font, size)) = name_font(gui) {
            text_in(self.ui, self.renderer, self.out, font, size, self.place, at, Align::Left, TITLE_COLOUR, text);
        }
    }

    /// The window: its frame, title, close button, the character's slots, the header, the picture and its lines, the hint
    /// and the view buttons, and the pages.
    fn window(
        &mut self,
        open: &Open,
        frame: &Frame,
        book: &'a [Layer],
        main: &'a [Slot],
        stack: Option<HandStack>,
        keys: &CycleKeys,
    ) {
        let gui = self.gui;
        let s = self.place.1;
        let kind = frame.kind;
        let width = width_of(frame.view);
        let window = self.screen([0.0, 0.0, width, frame.height]);
        let mut panels = vec![self.screen(left_panel(frame))];
        panels.extend(right_frames(kind, width, frame.height).into_iter().map(|rect| self.screen(rect)));
        inventory::frame(self.ui, self.out, gui, window, &panels, s);
        let title_key = if kind == Kind::Book { "blueprint-book" } else { "title" };
        let title = self.words.ui("gui-blueprint-library", title_key).to_string();
        if let Some(font) = gui.fonts.get("heading-1") {
            let at = [window[0] + 12.0 * s, window[1] + inventory::TITLE_MIDDLE * s];
            inventory::label(self.ui, self.renderer, self.out, font, at, &title, TITLE_COLOUR, s);
        }
        let close = self.screen(close_box(width));
        inventory::close_button(self.ui, self.out, gui, &mut self.glow, close, self.hit == Some(Hit::Close), s);
        if let Some(frame_style) = gui.frames.get("subheader_frame") {
            self.plain(&frame_style.look, [LEFT_X, PANEL_TOP, LEFT_WIDTH, HEADER]);
            self.plain(&frame_style.look, [RIGHT_X, PANEL_TOP, width - RIGHT_X - RIGHT_MARGIN, HEADER]);
        }
        // The character's word is in the default font, as the shelf's slots are named.
        let character = self.words.ui("gui", "character").to_string();
        if let Some(font) = gui.fonts.get("default") {
            self.text(font, [CHARACTER_X, CHARACTER_MIDDLE], Align::Left, WHITE, &character);
        }
        self.main_slots(open, main, stack);
        if kind == Kind::Shelf {
            self.shelf_fill(width);
            self.tabs(open);
        } else {
            // A book's header says "Blueprint book" whatever the book is called.
            let header_title = self.words.ui("gui-blueprint-library", "blueprint-book").to_string();
            self.header(kind, width, &header_title);
            self.picture(open, book);
        }
        if kind != Kind::Shelf
            && let Some(frame_style) = gui.frames.get("subheader_frame")
        {
            self.plain(&frame_style.look, hint_band(frame));
        }
        if kind == Kind::Book {
            self.hint(width, keys);
        }
        self.views(open, frame);
        self.places(open, frame);
    }

    /// A shelf's flat dark fill behind its tabs, from y 75 to the band's bottom, in the right panel's width.
    fn shelf_fill(&mut self, width: f64) {
        let Some(white) = self.ui.white(self.renderer) else { return };
        let rect = [RIGHT_X, SHELF_FILL_TOP, width - RIGHT_X - RIGHT_MARGIN, SHELF_BAND_BOTTOM - SHELF_FILL_TOP];
        Ui::fill(self.out, self.screen(rect), white, SHELF_FILL);
    }

    /// A shelf's two tabs on its band: the shelf shown selected, the other hovered or plain.
    fn tabs(&mut self, open: &Open) {
        let gui = self.gui;
        let words = self.words;
        let Some(style) = gui.buttons.get("tab") else { return };
        for (slot, _, _) in SHELF_TABS {
            let Some(rect) = tab_rect(slot) else { continue };
            let current = open.slot == slot;
            let hovered = self.hit == Some(Hit::Shelf(slot));
            let look = if current {
                &style.selected
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            self.plain(look, rect);
            if let Some(font) = gui.fonts.get(&style.font) {
                let colour = if current {
                    style.font_colours.selected.unwrap_or(WHITE)
                } else {
                    word_colour(&style.font_colours, false, hovered)
                };
                let at = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
                self.text(font, at, Align::Centre, colour, words.ui("gui-blueprint-library", shelf_keys(slot).0));
            }
        }
    }

    /// The character's main slots: the stacks as the character's window shows them, the held stack's slot as it does.
    fn main_slots(&mut self, open: &Open, main: &'a [Slot], stack: Option<HandStack>) {
        let gui = self.gui;
        let s = self.place.1;
        for n in 1..=open.slots {
            let item = main.get(n as usize - 1).unwrap_or(&NO_SLOT);
            let count = item.as_ref().map_or(0, |(_, c)| *c);
            let hovered = self.hit == Some(Hit::Main(n));
            let held = inventory::shown(stack, Role::Main, n, count);
            let look = inventory::character_look(gui, false, hovered, held.selected);
            let rect = self.screen(main_slot(n));
            let cell = SlotDraw { role: Role::Main, rect, look, hovered, item, filter: None, held };
            inventory::slot_cell(self.ui, self.renderer, self.out, gui, &mut self.glow, s, cell);
        }
    }

    /// The header band: its title and the four buttons (upgrade drawn idle, and delete too in the library).
    fn header(&mut self, kind: Kind, width: f64, title: &str) {
        let gui = self.gui;
        let title_at = [CONTENT_X, HEADER_MIDDLE];
        if let Some((font, size)) = name_font(gui) {
            // The title has the room up to the first button (copy), less a gap.
            let room = width - HEADER_BUTTONS[0].1 - BUTTON / 2.0 - CONTENT_X - 8.0;
            let ui = &mut *self.ui;
            let shown = fit_name(title, room.max(0.0), false, |t| f64::from(ui.text_width(font, size, t)));
            self.heading(title_at, &shown);
        }
        for (hit, _) in HEADER_BUTTONS {
            let (style_name, picture, idle) = header_look(hit);
            let idle = idle || (kind != Kind::Book && hit == Hit::Delete);
            let Some(style) = gui.buttons.get(style_name) else { continue };
            let rect = header_rect(width, hit).unwrap_or([0.0; 4]);
            let hovered = self.hit == Some(hit);
            let look = if idle {
                &style.disabled
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            self.plain(look, rect);
            if let Some(layer) = gui.sprites.get(picture) {
                let at = self.screen(rect);
                inventory::centred(self.ui, self.out, &inventory::fit(layer, PICTURE), at, self.place.1, 1.0);
            }
        }
    }

    /// The book's picture, and the lines beside it: "Inventory: Character", the books down to this one, and this one with
    /// its pencil. The lines before the last are named as the game names an unnamed book.
    fn picture(&mut self, open: &Open, book: &'a [Layer]) {
        let gui = self.gui;
        let s = self.place.1;
        // The book item's own picture, whichever page is active; its icons are its own, else the active page's.
        if let Some(layer) = book.first() {
            let at = self.screen(PICTURE_BOX);
            inventory::centred(self.ui, self.out, &inventory::fit(layer, PICTURE_BOX[2]), at, s, 1.0);
        }
        // The picture is the book's own, so its icons are a book's (see `book_icon`).
        for (rect, icon) in big_icons_in(PICTURE_BOX, picture_icons(&open.info)) {
            if let Some(layers) = gui.signal_icons.get(&signal_key(&icon.kind, &icon.name)) {
                let rect = book_icon(rect, PICTURE_BOX);
                let at = self.screen(rect);
                self.ui.icon(self.out, layers, [at[0], at[1]], s * rect[2] / ICON_UNITS, 1.0);
            }
        }
        // A library's book has its shelf's word where a book of the character has "Inventory: Character".
        let first = if open.kind() == Kind::Book {
            format!("{}: {}", self.words.ui("gui", "inventory"), self.words.ui("gui", "character"))
        } else {
            self.words.ui("gui-blueprint-library", shelf_keys(open.slot).0).to_string()
        };
        let unnamed = self.words.ui("gui-blueprint-library", "blueprint-book").to_string();
        let lines = open.line_texts(first, &unnamed, open.last_name(self.words));
        // The last line, this book's, is in the bold font; the others in the plain one.
        for (depth, (text, is_last)) in lines.iter().enumerate() {
            let font = if *is_last { gui.fonts.get("default-bold") } else { gui.fonts.get("default") };
            let Some(font) = font else { continue };
            let at = [LINE_X + LINE_INDENT * depth as f64, LINE_MIDDLE + LINE_STEP * depth as f64];
            let colour = if *is_last { TITLE_COLOUR } else { WHITE };
            self.text(font, at, Align::Left, colour, text);
        }
        // A library's book has no pencil: its name opens nothing.
        if open.kind() != Kind::Book {
            return;
        }
        if let Some(style) = mini_button(gui) {
            self.plain(&style.normal, open.pencil_rect());
        }
        if let Some(picture) = gui.sprites.get("rename_icon") {
            let rect = self.screen(open.pencil_rect());
            inventory::centred(self.ui, self.out, &inventory::fit(picture, PENCIL - 4.0), rect, s, 1.0);
        }
    }

    /// The hint's line of a book's window: the two cycle keys, before the view buttons.
    fn hint(&mut self, width: f64, keys: &CycleKeys) {
        let gui = self.gui;
        if let Some(font) = gui.fonts.get("default") {
            let long = self.words.ui("gui-blueprint-book", "scroll-to-change-active");
            let specific = self.words.ui("gui-blueprint-book", "scroll-to-change-active-specific");
            // The line ends before the view buttons, with 8 to spare.
            let room = button_rect(width, VIEWS[0].1, VIEW_MIDDLE)[0] - CONTENT_X - 8.0;
            let runs = hint_runs(keys, long, specific);
            let ui = &mut *self.ui;
            let runs = cut_runs(&runs, room, |t| f64::from(ui.text_width(font, font.size, t)));
            let mut x = CONTENT_X;
            for run in &runs {
                let colour = if run.control { CONTROL_COLOUR } else { WHITE };
                self.text(font, [x, VIEW_MIDDLE], Align::Left, colour, &run.text);
                x += f64::from(self.ui.text_width(font, font.size, &run.text));
            }
        }
    }

    /// The three view buttons, the chosen one selected, in the window's kind's place.
    fn views(&mut self, open: &Open, frame: &Frame) {
        let gui = self.gui;
        let width = width_of(frame.view);
        for (view, _) in VIEWS {
            let Some(rect) = view_rect(frame.kind, width, view) else { continue };
            let hovered = self.hit == Some(Hit::View(view));
            let Some(style) = gui.buttons.get("tool_button") else { continue };
            let look = if open.view == view {
                &style.selected
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            self.look(look, rect, hovered);
            let (_, picture) = view_keys(view);
            if let Some(layer) = gui.sprites.get(picture) {
                let at = self.screen(rect);
                inventory::centred(self.ui, self.out, &inventory::fit(layer, PICTURE), at, self.place.1, 1.0);
            }
        }
    }

    /// The places in view: each place's picture with its icons, the active page's green frame, the hand's place, and
    /// in the list and the grid each page's name and description (or the name under it).
    fn places(&mut self, open: &Open, frame: &Frame) {
        let gui = self.gui;
        let per = per_row(frame.view) as u32;
        let first = frame.scroll as u32 * per + 1;
        let last = ((frame.scroll + frame.shown) as u32 * per).min(open.places());
        let Some(style) = gui.buttons.get("inventory_slot") else { return };
        for n in first..=last {
            let Some(square) = open.square(frame, n) else { continue };
            let hovered = self.hit == Some(Hit::Place(n));
            let look = if open.hand_from == Some(n) {
                &style.selected
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            self.look(look, square, hovered);
            if open.hand_from == Some(n) {
                if let Some(hand) = gui.sprites.get("hand_black") {
                    let at = self.screen(square);
                    inventory::centred(self.ui, self.out, &inventory::fit(hand, HAND_PICTURE), at, self.place.1, 1.0);
                }
            } else if let Some(page) = open.page(n) {
                self.page_picture(page, square, frame.view);
                if open.info.active == n {
                    self.active_frame(square);
                }
            }
            self.page_text(open, frame, n, square);
        }
    }

    /// A page's picture in its box (see [`page_box`]): its item's picture filling it, and its icons over it, smaller
    /// when the page is a book.
    fn page_picture(&mut self, page: &unleashed_protocol::BookPage, square: [f64; 4], view: View) {
        let gui = self.gui;
        let s = self.place.1;
        let picture = page_box(square, view);
        if let Some(layer) = gui.icons.get(&page.item).and_then(|l| l.first()) {
            let at = self.screen(picture);
            inventory::centred(self.ui, self.out, &inventory::fit(layer, picture[2]), at, s, 1.0);
        }
        let book = (self.books)(&page.item);
        for (rect, icon) in big_icons_in(picture, &page.icons) {
            if let Some(layers) = gui.signal_icons.get(&signal_key(&icon.kind, &icon.name)) {
                let rect = if book { book_icon(rect, picture) } else { rect };
                let at = self.screen(rect);
                self.ui.icon(self.out, layers, [at[0], at[1]], s * rect[2] / ICON_UNITS, 1.0);
            }
        }
    }

    /// The green frame round a square, 4 wide.
    fn active_frame(&mut self, square: [f64; 4]) {
        let Some(white) = self.ui.white(self.renderer) else { return };
        let [x, y, w, h] = square;
        let t = ACTIVE_WIDTH;
        for edge in [[x, y, w, t], [x, y + h - t, w, t], [x, y, t, h], [x + w - t, y, t, h]] {
            Ui::fill(self.out, to_screen(self.place, edge), white, ACTIVE_GREEN);
        }
    }

    /// A page's name and description in the list, its name under it in the grid, and a separator under each row of the
    /// list.
    fn page_text(&mut self, open: &Open, frame: &Frame, n: u32, square: [f64; 4]) {
        let gui = self.gui;
        match frame.view {
            View::Slots => {}
            View::List => {
                let top = square[1] + LIST_NAME_OFFSET;
                let room = width_of(frame.view) - RIGHT_MARGIN - LIST_NAME_X;
                if let (Some(name), Some(font)) = (open.page_name(n, self.words), gui.fonts.get("default-bold")) {
                    let ui = &mut *self.ui;
                    let shown = fit_name(&name, room, false, |t| f64::from(ui.text_width(font, font.size, t)));
                    self.text(font, [LIST_NAME_X, top], Align::Left, WHITE, &shown);
                    if let Some(plain) = gui.fonts.get("default") {
                        let text = open.page(n).map(|p| p.text.clone()).unwrap_or_default();
                        let step = f64::from(plain.size) * 1.2;
                        let ui = &mut *self.ui;
                        let lines = description_lines(&text, false, 2, |t| ui.wrap(plain, plain.size, t, room as f32));
                        for (i, line) in lines.iter().enumerate() {
                            self.text(plain, [LIST_NAME_X, top + step * (i + 1) as f64], Align::Left, WHITE, line);
                        }
                    }
                }
                // The last place has no line under it.
                if n < open.places() {
                    self.separator(square, frame);
                }
            }
            View::Grid => {
                let Some(name) = open.page_name(n, self.words) else { return };
                let Some(font) = gui.fonts.get("default") else { return };
                let ui = &mut *self.ui;
                let shown = cut_with_dots(&name, GRID_PITCH_X - 4.0, |t| f64::from(ui.text_width(font, font.size, t)));
                let at = [square[0] + square[2] / 2.0, square[1] + square[3] + 12.0];
                self.text(font, at, Align::Centre, WHITE, &shown);
            }
        }
    }

    /// The two lines under a row of the list (see [`list_lines`]).
    fn separator(&mut self, square: [f64; 4], frame: &Frame) {
        let Some(white) = self.ui.white(self.renderer) else { return };
        for (rect, colour) in list_lines(square, width_of(frame.view)) {
            Ui::fill(self.out, to_screen(self.place, rect), white, colour);
        }
    }

    /// The book's dialog: its frame, title, close button, the name and description fields, the book's picture, the four
    /// icon slots and the green "Confirm".
    fn dialog(&mut self, edit: &Edit, picture: Option<&'a Layer>, hit: Option<Hit>) {
        let gui = self.gui;
        let words = self.words;
        let s = self.place.1;
        let window = self.screen([0.0, 0.0, EDIT_WIDTH, EDIT_HEIGHT]);
        inventory::frame(self.ui, self.out, gui, window, &[self.screen(EDIT_PANEL)], s);
        let title = words.ui("gui-blueprint-library", "blueprint-book-edit");
        if let Some(font) = gui.fonts.get("heading-1") {
            let at = [window[0] + 12.0 * s, window[1] + EDIT_TITLE_MIDDLE * s];
            inventory::label(self.ui, self.renderer, self.out, font, at, title, TITLE_COLOUR, s);
        }
        let close = self.screen(EDIT_CLOSE);
        inventory::close_button(self.ui, self.out, gui, &mut self.glow, close, hit == Some(Hit::EditClose), s);
        let labels = [
            ("gui-tag-edit", "name", EDIT_NAME_MIDDLE),
            ("gui-edit-label", "description", EDIT_DESCRIPTION_MIDDLE),
            ("gui-tag-edit", "icon", EDIT_ICON_MIDDLE),
        ];
        if let Some(font) = gui.fonts.get("default-bold") {
            for (section, key, middle) in labels {
                let text = words.ui(section, key);
                self.text(font, [EDIT_LABEL_X, middle], Align::Left, TITLE_COLOUR, text);
            }
        }
        self.edit_name(edit);
        self.edit_text(edit);
        if let Some(layer) = picture {
            let at = self.screen(EDIT_PICTURE);
            inventory::centred(self.ui, self.out, &inventory::fit(layer, EDIT_PICTURE[2]), at, s, 1.0);
        }
        self.edit_icons(edit, hit);
        if let Some(style) = gui.buttons.get("confirm_button") {
            let hovered = hit == Some(Hit::Confirm);
            let look = if hovered { &style.hovered } else { &style.normal };
            self.plain(look, EDIT_CONFIRM);
            if let Some(font) = gui.fonts.get(&style.font) {
                let at = [EDIT_CONFIRM[0] + EDIT_CONFIRM[2] / 2.0, EDIT_CONFIRM[1] + EDIT_CONFIRM[3] / 2.0];
                let colour = word_colour(&style.font_colours, false, hovered);
                self.text(font, at, Align::Centre, colour, words.ui("gui", "confirm"));
            }
        }
    }

    /// The name field: its look (active while it has the keyboard) and its text, the end of it while typed in.
    fn edit_name(&mut self, edit: &Edit) {
        let gui = self.gui;
        let Some(style) = gui.fields.get("search_popup_textfield") else { return };
        let focused = edit.focus == Focus::Name;
        self.plain(if focused { &style.active } else { &style.default }, EDIT_NAME);
        if let Some(font) = gui.fonts.get(&style.font) {
            let room = EDIT_NAME[2] - 8.0;
            let ui = &mut *self.ui;
            let shown = fit_name(&edit.name.text, room, focused, |t| f64::from(ui.text_width(font, font.size, t)));
            let at = self.screen(EDIT_NAME);
            inventory::field_text(self.ui, self.renderer, font, self.out, at, &shown, focused, self.place.1);
        }
    }

    /// The description field: its look and its text wrapped in it, in black, with a cursor while typed in.
    fn edit_text(&mut self, edit: &Edit) {
        let gui = self.gui;
        let Some(style) = gui.fields.get("search_popup_textfield") else { return };
        let focused = edit.focus == Focus::Text;
        self.plain(if focused { &style.active } else { &style.default }, EDIT_TEXT);
        let Some(font) = gui.fonts.get(&style.font) else { return };
        let width = (EDIT_TEXT[2] - 16.0) as f32;
        let step = f64::from(font.size * 1.2);
        let max = ((EDIT_TEXT[3] - 8.0) / step).floor().max(0.0) as usize;
        let ui = &mut *self.ui;
        let lines = description_lines(&edit.text.text, focused, max, |t| ui.wrap(font, font.size, t, width));
        for (i, line) in lines.iter().enumerate() {
            let at = [EDIT_TEXT[0] + 8.0, EDIT_TEXT[1] + 8.0 + step * i as f64];
            self.text(font, at, Align::Left, BLACK, line);
        }
    }

    /// The dialog's four icon slots, each with its icon (its index's, as the label holds it).
    fn edit_icons(&mut self, edit: &Edit, hit: Option<Hit>) {
        let gui = self.gui;
        let s = self.place.1;
        for n in 1..=ICONS {
            let rect = edit_icon(n);
            let hovered = hit == Some(Hit::EditIcon(n));
            if let Some(style) = gui.buttons.get("inventory_slot") {
                let look = if hovered { &style.hovered } else { &style.normal };
                self.look(look, rect, hovered);
            }
            let layers = icon_in(&edit.icons, n).and_then(|i| gui.signal_icons.get(&signal_key(&i.kind, &i.name)));
            if let Some(layers) = layers {
                let at = self.screen(rect);
                self.ui.icon_in_slot(self.out, layers, at, s);
            }
        }
    }
}

/// The character's slot that holds nothing: the main slots past the character's stacks are drawn as this.
static NO_SLOT: Slot = None;

/// Draws the book's window, and its dialog when it is open, and its question when it asks, into `out`. `book` is the book's
/// item's picture (its layers), `main` the character's main inventory and `stack` the stack the hand has taken out of it.
/// `keys` are the cycle keys the hint names, and `books` tells whether an item is a book (by its prototype's type). `screen`
/// and `ui_scale` are the ones the window is placed by (see [`Open::window`]), and `hit` is what the mouse is over.
#[allow(clippy::too_many_arguments)]
pub fn draw<'a>(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &'a GuiDb,
    words: &Words,
    open: &Open,
    book: &'a [Layer],
    main: &'a [Slot],
    stack: Option<HandStack>,
    keys: &CycleKeys,
    books: &dyn Fn(&str) -> bool,
    screen: (u32, u32),
    ui_scale: f64,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let frame = open.frame(screen, ui_scale);
    let window_glow = {
        let mut paint = Paint {
            ui: &mut *ui,
            renderer: &mut *renderer,
            gui,
            words,
            place: frame.place,
            out: &mut *out,
            glow: None,
            hit,
            books,
        };
        paint.window(open, &frame, book, main, stack, keys);
        paint.glow
    };
    if let Some(edit) = &open.edit {
        let place = edit_place(screen, ui_scale);
        let picture = book.first();
        let mut paint =
            Paint { ui: &mut *ui, renderer: &mut *renderer, gui, words, place, out: &mut *out, glow: None, hit, books };
        paint.dialog(edit, picture, hit);
        let glow = paint.glow;
        if let Some((look, at)) = glow {
            ui.glow(out, look, at, place.1);
        }
    }
    if open.asking {
        let place = open.question_place(screen, ui_scale);
        let question = words.ui("gui-blueprint-book", "confirm-blueprint-book-deletion");
        let discard = words.ui("gui-blueprint-book", "delete-blueprint-book");
        draw_question(
            ui,
            renderer,
            gui,
            words,
            place,
            open.question_w,
            question,
            discard,
            hit == Some(Hit::Back),
            hit == Some(Hit::DeleteBook),
            out,
        );
    }
    if let Some((look, at)) = window_glow {
        ui.glow(out, look, at, frame.place.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::Mods;

    /// The test screen: 1856 by 1016 at scale 1, as the game's measures are.
    const SCREEN: (u32, u32) = (1856, 1016);

    fn icon(index: u32, name: &str) -> BlueprintIcon {
        BlueprintIcon { index, kind: "item".into(), name: name.into(), quality: "normal".into() }
    }

    fn page(place: u32, item: &str, label: &str) -> BookPage {
        BookPage { place, item: item.into(), label: label.into(), text: String::new(), icons: Vec::new(), set: true }
    }

    /// A book (slot 2) with `pages` at their places, its last used place `size` and its `active` place.
    fn book(pages: Vec<BookPage>, size: u32, active: u32) -> BookPart {
        BookPart { q: 1, slot: 2, name: "Book".into(), active, size, pages, part: 1, parts: 1, ..BookPart::default() }
    }

    /// A book window of the given pages (three, places 1 to 3, with a gap at 2 when `gap`) in the list.
    fn open(view: View) -> Open {
        let pages = vec![page(1, "transport-belt", "Belts"), page(3, "iron-chest", "")];
        Open::new(book(pages, 3, 1), Vec::new(), Vec::new(), 90, view)
    }

    fn none() -> ModifiersState {
        ModifiersState::empty()
    }

    fn shift() -> ModifiersState {
        ModifiersState::SHIFT
    }

    fn ctrl() -> ModifiersState {
        ModifiersState::CONTROL
    }

    /// The centre of a window rectangle (interface pixels).
    fn centre(rect: [f64; 4]) -> [f64; 2] {
        [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
    }

    /// The hit at a window point (interface pixels) at scale 1 on the test screen.
    fn hit_at(open: &Open, p: [f64; 2]) -> Option<Hit> {
        let place = open.window(SCREEN, 1.0);
        let q = to_screen(place, [p[0], p[1], 0.0, 0.0]);
        open.hit((q[0], q[1]), SCREEN, 1.0)
    }

    /// The hit at a point of the dialog (dialog pixels) at scale 1, with the dialog open.
    fn dialog_hit(p: [f64; 2]) -> Option<Hit> {
        let q = to_screen(edit_place(SCREEN, 1.0), [p[0], p[1], 0.0, 0.0]);
        let mut open = open(View::List);
        open.edit = Some(open.new_edit());
        open.hit((q[0], q[1]), SCREEN, 1.0)
    }

    /// The hit at a point of the question (its pixels) at scale 1.
    fn question_at(open: &Open, p: [f64; 2]) -> Option<Hit> {
        let q = to_screen(open.question_place(SCREEN, 1.0), [p[0], p[1], 0.0, 0.0]);
        open.hit((q[0], q[1]), SCREEN, 1.0)
    }

    /// A book of `n` pages (places 1 to `n`, all with an item) in `view`, with the character's 90 main slots.
    fn many(view: View, n: u32) -> Open {
        let pages = (1..=n).map(|p| page(p, "iron-plate", "")).collect();
        Open::new(book(pages, n, 1), Vec::new(), Vec::new(), 90, view)
    }

    /// An open question.
    fn asking(mut open: Open) -> Open {
        open.asking = true;
        open
    }

    #[test]
    fn a_window_follows_its_item_when_the_inventory_is_sorted() {
        let mut followed = None;
        assert_eq!(follow(&mut followed, 2, &[(1, 50), (2, 77)]), 2);
        assert_eq!(follow(&mut followed, 2, &[(1, 50), (2, 60), (3, 77)]), 3, "another one was sorted before it");
        assert_eq!(follow(&mut followed, 3, &[(1, 77)]), 1);
        // The item is gone: the slot stays, and what is there now is followed.
        assert_eq!(follow(&mut followed, 1, &[(1, 90)]), 1);
        assert_eq!(follow(&mut followed, 1, &[(4, 90)]), 4);
        // A window of another slot, and one without numbers.
        assert_eq!(follow(&mut followed, 2, &[(2, 60), (4, 90)]), 2);
        assert_eq!(follow(&mut followed, 2, &[]), 2);
        assert_eq!(followed, None);
    }

    #[test]
    fn the_heights_follow_the_places_the_lines_and_the_screen() {
        let room = 1016.0 - SCREEN_RESERVE;
        // No pages: one place, the planners' height.
        assert_eq!(frame_height(View::List, 90, 2, 1, room), 459.0);
        // Three pages in the list: four rows, 600.
        assert_eq!(frame_height(View::List, 90, 2, 4, room), 600.0);
        // Five pages: six rows.
        assert_eq!(frame_height(View::List, 90, 2, 6, room), 784.0);
        // Thirty pages: thirty-one rows, more than the screen takes, so the room.
        assert_eq!(frame_height(View::List, 90, 2, 31, room), room);
        // A path of two: two more lines, 52 more.
        assert_eq!(frame_height(View::List, 90, 4, 4, room), 652.0);
        // The grid: six a row, so seven places are two rows (under the planners' height), 31 are six rows, 868, more
        // than the room.
        assert_eq!(frame_height(View::Grid, 90, 2, 7, room), 459.0);
        assert_eq!(frame_height(View::Grid, 90, 2, 31, room), room);
        // The slots: ten a row, 31 places are four rows, under the planners' height.
        assert_eq!(frame_height(View::Slots, 90, 2, 31, room), 459.0);
    }

    #[test]
    fn the_window_is_in_the_middle_and_as_wide_as_its_view() {
        assert_eq!(open(View::List).window(SCREEN, 1.0), ([436.0, 208.0, 984.0, 600.0], 1.0));
        let slots = open(View::Slots).window(SCREEN, 1.0);
        assert_eq!((slots.0[0], slots.0[2]), (486.0, 884.0));
    }

    #[test]
    fn the_window_scrolls_when_the_rows_do_not_fit() {
        let pages: Vec<BookPage> = (1..=30).map(|n| page(n, "iron-plate", "")).collect();
        let mut open = Open::new(book(pages, 30, 1), Vec::new(), Vec::new(), 90, View::List);
        // 31 rows, and 6 fit in the room of 863: the last 25 are scrolled past.
        open.wheel(-50, SCREEN, 1.0);
        assert_eq!(open.scroll, 25);
        assert_eq!(open.window(SCREEN, 1.0).0[3], 863.0);
        assert_eq!(hit_at(&open, [470.0, 222.0 + 10.0]), Some(Hit::Place(26)), "the first row in view is place 26");
        assert_eq!(hit_at(&open, [470.0, 222.0 + 10.0 + 92.0 * 5.0]), Some(Hit::Place(31)));
        open.wheel(1, SCREEN, 1.0);
        assert_eq!(open.scroll, 24);
        open.wheel(99, SCREEN, 1.0);
        assert_eq!(open.scroll, 0, "and back to the top");
    }

    #[test]
    fn the_hits_in_the_list_view() {
        let open = open(View::List);
        assert_eq!(hit_at(&open, [470.0, 240.0]), Some(Hit::Place(1)));
        assert_eq!(hit_at(&open, [470.0, 240.0 + 92.0]), Some(Hit::Place(2)));
        assert_eq!(hit_at(&open, [470.0, 240.0 + 92.0 * 3.0]), Some(Hit::Place(4)), "the empty place after the last");
        assert_eq!(hit_at(&open, [470.0, 60.0]), Some(Hit::Panel), "above the places, the panel");
        assert_eq!(hit_at(&open, [470.0, 240.0 + 92.0 * 4.0]), None, "below the panel, nothing");
        assert_eq!(hit_at(&open, [900.0, 240.0]), Some(Hit::Place(1)), "the whole row is the place's");
    }

    #[test]
    fn the_hits_in_the_grid_and_the_slots_views() {
        // Thirty pages: five grid rows, all in view.
        let grid = many(View::Grid, 30);
        assert_eq!(hit_at(&grid, [461.0 + 84.0 * 5.0 + 10.0, 240.0]), Some(Hit::Place(6)));
        assert_eq!(hit_at(&grid, [461.0 + 2.0 * 84.0 + 10.0, 240.0 + 106.0]), Some(Hit::Place(9)));
        assert_eq!(hit_at(&grid, [461.0 + 10.0, 240.0 + 106.0 * 4.0]), Some(Hit::Place(25)), "the fifth row");
        assert_eq!(hit_at(&grid, [461.0 + 84.0 * 5.0 + 10.0, 240.0 + 106.0 * 4.0]), Some(Hit::Place(30)));
        // Four places: one grid row, and the fifth row is not there.
        assert_eq!(hit_at(&open(View::Grid), [461.0 + 10.0, 240.0 + 106.0]), None, "no second row, below the panel");
        let slots = open(View::Slots);
        assert_eq!(hit_at(&slots, [460.0 + 5.0, 220.0 + 5.0]), Some(Hit::Place(1)));
        assert_eq!(hit_at(&slots, [460.0 + 40.0 * 2.0 + 5.0, 220.0 + 5.0]), Some(Hit::Place(3)));
        assert_eq!(hit_at(&slots, [460.0 + 40.0 * 3.0 + 5.0, 220.0 + 5.0]), Some(Hit::Place(4)), "the empty place");
        assert_eq!(hit_at(&slots, [460.0 + 40.0 * 4.0 + 5.0, 220.0 + 5.0]), None, "no fifth place, beside the panel");
    }

    #[test]
    fn the_header_the_views_the_character_and_the_close_button_are_hit() {
        let open = open(View::List);
        assert_eq!(hit_at(&open, centre(close_box(WIDTH))), Some(Hit::Close));
        assert_eq!(hit_at(&open, centre(main_slot(1))), Some(Hit::Main(1)));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 115.0, 57.0))), Some(Hit::Copy));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 83.0, 57.0))), Some(Hit::Upgrade));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 50.0, 57.0))), Some(Hit::Export));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 18.0, 57.0))), Some(Hit::Delete));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 83.0, 189.0))), Some(Hit::View(View::List)));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 50.0, 189.0))), Some(Hit::View(View::Grid)));
        assert_eq!(hit_at(&open, centre(button_rect(WIDTH, 18.0, 189.0))), Some(Hit::View(View::Slots)));
        assert_eq!(hit_at(&open, [700.0, 60.0]), Some(Hit::Panel));
        assert_eq!(open.hit((0.0, 0.0), SCREEN, 1.0), None, "outside the window");
    }

    #[test]
    fn the_last_line_and_its_pencil_are_hit() {
        let mut open = open(View::List);
        open.name_w = 100.0;
        // Two lines: the book's name is the second, at x 568 on middle y 120.
        assert_eq!(hit_at(&open, [580.0, 120.0]), Some(Hit::Name));
        assert_eq!(hit_at(&open, [568.0 + 100.0 + 4.0 + 8.0, 120.0]), Some(Hit::Pencil));
        // A path of one: the last line is one further in and one line lower.
        open.path = vec![4];
        open.info.size = 0;
        assert_eq!(hit_at(&open, [598.0, 146.0]), Some(Hit::Name));
    }

    #[test]
    fn the_view_changes_and_the_scroll_goes_back_to_the_top() {
        let mut open = open(View::List);
        open.scroll = 0;
        assert_eq!(
            open.press(Some(Hit::View(View::Grid)), MouseButton::Left, none(), HandItem::Empty),
            Outcome::View(View::Grid)
        );
        assert_eq!(open.view, View::Grid);
        assert_eq!(
            open.press(Some(Hit::View(View::Slots)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::Nothing
        );
    }

    #[test]
    fn the_dialog_and_the_question_are_hit_by_their_parts() {
        assert_eq!(dialog_hit([100.0, 85.0]), Some(Hit::EditName));
        assert_eq!(dialog_hit([100.0, 150.0]), Some(Hit::EditText));
        assert_eq!(dialog_hit([110.0, 320.0]), Some(Hit::EditIcon(1)));
        assert_eq!(dialog_hit([400.0, 390.0]), Some(Hit::Confirm));
        assert_eq!(dialog_hit([474.0, 20.0]), Some(Hit::EditClose));
        assert_eq!(dialog_hit([200.0, 280.0]), Some(Hit::EditPanel));
        let open = asking(open(View::List));
        assert_eq!(question_at(&open, [30.0, 100.0]), Some(Hit::Back));
        assert_eq!(question_at(&open, [200.0, 100.0]), Some(Hit::DeleteBook));
        assert_eq!(question_at(&open, [150.0, 20.0]), Some(Hit::Question));
        assert_eq!(question_at(&open, [400.0, 20.0]), None, "outside the question, nothing");
    }

    #[test]
    fn a_left_click_on_a_page_with_nothing_in_the_hand_takes_it_to_the_hand() {
        let mut open = open(View::List);
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Empty),
            Outcome::Take(vec![1], BookTake::Hand)
        );
        assert_eq!(open.hand_from, Some(1), "the hand shows over the place it came from");
    }

    #[test]
    fn a_right_click_on_a_page_opens_it_and_an_empty_place_does_nothing() {
        let mut open = open(View::List);
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::OpenPage(vec![1], "transport-belt".into())
        );
        assert_eq!(open.press(Some(Hit::Place(2)), MouseButton::Right, none(), HandItem::Empty), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Place(2)), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
    }

    #[test]
    fn shift_takes_one_page_and_ctrl_takes_every_page_of_its_kind_with_either_button() {
        let mut open = open(View::List);
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Left, shift(), HandItem::Empty),
            Outcome::Take(vec![1], BookTake::One)
        );
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Right, shift(), HandItem::Empty),
            Outcome::Take(vec![1], BookTake::One)
        );
        assert_eq!(
            open.press(Some(Hit::Place(3)), MouseButton::Left, ctrl(), HandItem::Empty),
            Outcome::Take(vec![3], BookTake::All)
        );
        assert_eq!(
            open.press(Some(Hit::Place(3)), MouseButton::Right, ctrl(), HandItem::Empty),
            Outcome::Take(vec![3], BookTake::All)
        );
        assert_eq!(open.hand_from, None, "a take to the inventory does not use the hand's place");
    }

    #[test]
    fn a_path_is_the_book_s_path_and_the_place() {
        let mut open = open(View::List);
        open.path = vec![4];
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::OpenPage(vec![4, 1], "transport-belt".into())
        );
    }

    #[test]
    fn a_planner_in_the_hand_is_put_into_any_place_with_any_keys_and_a_right_click_does_nothing() {
        let mut open = open(View::List);
        assert_eq!(
            open.press(Some(Hit::Place(2)), MouseButton::Left, none(), HandItem::Planner(-1)),
            Outcome::Put { place: 2, from: -1 }
        );
        assert_eq!(
            open.press(Some(Hit::Place(1)), MouseButton::Left, shift(), HandItem::Planner(5)),
            Outcome::Put { place: 1, from: 5 }
        );
        assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Right, none(), HandItem::Planner(5)), Outcome::Nothing);
    }

    #[test]
    fn a_thing_that_is_no_planner_in_the_hand_is_refused_on_a_place() {
        let mut open = open(View::List);
        assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Other), Outcome::Refused);
        assert_eq!(open.press(Some(Hit::Place(2)), MouseButton::Left, none(), HandItem::Other), Outcome::Refused);
        assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Right, none(), HandItem::Other), Outcome::Nothing);
    }

    #[test]
    fn a_main_slot_is_the_character_s_unless_a_shift_or_ctrl_left_click_moves_a_stack_in() {
        let mut open = open(View::List);
        assert_eq!(open.press(Some(Hit::Main(4)), MouseButton::Left, none(), HandItem::Empty), Outcome::Main(4));
        assert_eq!(open.press(Some(Hit::Main(4)), MouseButton::Left, shift(), HandItem::Empty), Outcome::MoveIn(4));
        assert_eq!(open.press(Some(Hit::Main(4)), MouseButton::Left, ctrl(), HandItem::Other), Outcome::MoveIn(4));
        assert_eq!(open.press(Some(Hit::Main(4)), MouseButton::Right, shift(), HandItem::Empty), Outcome::Main(4));
        assert_eq!(open.press(Some(Hit::Main(2)), MouseButton::Left, shift(), HandItem::Planner(-1)), Outcome::Main(2));
    }

    #[test]
    fn each_hand_item_gives_its_outcome_on_a_page() {
        let mut open = open(View::List);
        let cases = [
            (HandItem::Empty, Outcome::Take(vec![1], BookTake::Hand)),
            (HandItem::Planner(-1), Outcome::Put { place: 1, from: -1 }),
            (HandItem::Other, Outcome::Refused),
        ];
        for (hand, outcome) in cases {
            assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, none(), hand), outcome, "{hand:?}");
        }
    }

    #[test]
    fn the_copy_export_and_close_buttons_act_and_the_upgrade_does_nothing() {
        let mut open = open(View::List);
        assert_eq!(open.press(Some(Hit::Copy), MouseButton::Left, none(), HandItem::Empty), Outcome::Copy);
        assert_eq!(open.press(Some(Hit::Close), MouseButton::Left, none(), HandItem::Empty), Outcome::Close);
        assert_eq!(open.press(Some(Hit::Upgrade), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Export), MouseButton::Left, none(), HandItem::Empty), Outcome::Export);
        assert_eq!(open.press(Some(Hit::Export), MouseButton::Right, none(), HandItem::Empty), Outcome::Nothing);
    }

    #[test]
    fn the_delete_question_asks_back_and_deletes_and_closes_after_its_button() {
        let mut open = open(View::List);
        assert_eq!(open.press(Some(Hit::Delete), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert!(open.asking);
        // While it asks, a page is not clicked.
        assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Copy), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::DeleteBook), MouseButton::Left, none(), HandItem::Empty), Outcome::Delete);
        assert_eq!(open.press(Some(Hit::Back), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert!(!open.asking, "Back goes back to the window");
        assert_eq!(open.press(Some(Hit::Delete), MouseButton::Right, none(), HandItem::Empty), Outcome::Nothing);
        assert!(!open.asking, "only the left button asks");
    }

    #[test]
    fn escape_drops_the_dialog_then_the_question_then_closes_the_window() {
        let mut open = open(View::List);
        open.asking = true;
        open.edit = Some(open.new_edit());
        assert_eq!(open.escape(), Outcome::Nothing);
        assert!(open.edit.is_none(), "the dialog first");
        assert!(open.asking);
        assert_eq!(open.escape(), Outcome::Nothing);
        assert!(!open.asking, "then the question");
        assert_eq!(open.escape(), Outcome::Close, "then the window");
    }

    #[test]
    fn the_dialog_confirms_the_label_with_its_icons_in_order() {
        let mut open = open(View::List);
        open.info.name = String::new();
        assert_eq!(open.press(Some(Hit::Pencil), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
        assert!(open.typing());
        assert!(open.typed("Loaf"));
        // Icon 3 and icon 1 (its index is the slot's, whatever the icon said); index 5 is no slot.
        open.set_icon(3, Some(icon(3, "iron-plate")));
        open.set_icon(1, Some(icon(9, "transport-belt")));
        open.set_icon(5, Some(icon(5, "gear")));
        assert_eq!(
            open.press(Some(Hit::Confirm), MouseButton::Left, none(), HandItem::Empty),
            Outcome::Label {
                name: "Loaf".into(),
                text: String::new(),
                icons: vec![icon(1, "transport-belt"), icon(3, "iron-plate")],
            }
        );
        assert!(open.edit.is_none(), "confirming closes the dialog");
    }

    #[test]
    fn enter_in_the_name_confirms_and_the_icon_of_a_slot_is_picked_or_emptied() {
        let mut open = open(View::List);
        open.info.name = String::new();
        open.press(Some(Hit::Name), MouseButton::Left, none(), HandItem::Empty);
        open.typed("Loaf");
        open.set_icon(2, Some(icon(2, "iron-plate")));
        assert_eq!(open.press(Some(Hit::EditIcon(2)), MouseButton::Left, none(), HandItem::Empty), Outcome::Pick(2));
        assert_eq!(open.press(Some(Hit::EditIcon(2)), MouseButton::Right, none(), HandItem::Empty), Outcome::Nothing);
        assert!(open.edit.as_ref().is_some_and(|e| e.icons.is_empty()), "a right click empties the slot");
        assert_eq!(open.enter(), Outcome::Label { name: "Loaf".into(), text: String::new(), icons: Vec::new() });
        assert!(open.edit.is_none());
    }

    #[test]
    fn the_cycle_keys_give_a_page_step_unless_a_dialog_or_the_question_is_up() {
        let mut open = open(View::List);
        assert_eq!(open.cycle(1), Outcome::Page(1));
        assert_eq!(open.cycle(-1), Outcome::Page(-1));
        open.asking = true;
        assert_eq!(open.cycle(1), Outcome::Nothing);
    }

    #[test]
    fn an_answer_for_another_slot_is_kept_and_a_missing_book_closes_the_window() {
        let mut open = open(View::List);
        let mut other = book(Vec::new(), 0, 0);
        other.slot = 7;
        assert!(open.answer(other));
        assert_eq!(open.info.slot, 2, "another slot's answer changes nothing");
        let mut gone = book(Vec::new(), 0, 0);
        gone.missing = true;
        assert!(!open.answer(gone));
        let fresh = book(vec![page(2, "gear", "")], 2, 2);
        assert!(open.answer(fresh));
        assert_eq!(open.info.size, 2);
    }

    #[test]
    fn a_cut_text_ends_in_dots_on_a_character_boundary() {
        let measure = |t: &str| t.chars().count() as f64 * 10.0;
        assert_eq!(cut_with_dots("abc", 50.0, measure), "abc");
        assert_eq!(cut_with_dots("abcdefgh", 50.0, measure), "abcd…");
        assert_eq!(cut_with_dots("abcdefgh", 10.0, measure), "…");
    }

    /// The text of some runs, joined.
    fn text_of(runs: &[Run]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// A run of the given kind.
    fn run(text: &str, control: bool) -> Run {
        Run { text: text.into(), control }
    }

    const LONG_HINT: &str = "Use __CONTROL__cycle-blueprint-forwards__ and __CONTROL__cycle-blueprint-backwards__ to change active blueprint.";
    const SPECIFIC_HINT: &str =
        "Use __CONTROL_STYLE_BEGIN____1__Mouse wheel__CONTROL_STYLE_END__ to change active blueprint.";

    #[test]
    fn the_hint_names_the_two_cycle_keys_as_their_bindings_say() {
        let keys = CycleKeys {
            forwards: "Shift + Mouse wheel down".into(),
            backwards: "Shift + Mouse wheel up".into(),
            wheel: None,
        };
        let runs = hint_runs(&keys, LONG_HINT, SPECIFIC_HINT);
        assert_eq!(
            text_of(&runs),
            "Use Shift + Mouse wheel down and Shift + Mouse wheel up to change active blueprint."
        );
        // The two names are control runs, the rest is not.
        assert_eq!(
            runs,
            vec![
                run("Use ", false),
                run("Shift + Mouse wheel down", true),
                run(" and ", false),
                run("Shift + Mouse wheel up", true),
                run(" to change active blueprint.", false),
            ]
        );
        // A rebound key shows its own words.
        let ctrl = CycleKeys {
            forwards: "Control + Mouse wheel down".into(),
            backwards: "Alt + Mouse wheel up".into(),
            wheel: None,
        };
        assert!(
            text_of(&hint_runs(&ctrl, LONG_HINT, SPECIFIC_HINT))
                .starts_with("Use Control + Mouse wheel down and Alt + Mouse wheel up")
        );
    }

    #[test]
    fn both_wheel_keys_with_the_same_modifiers_give_the_short_hint() {
        let keys = CycleKeys {
            forwards: "Shift + Mouse wheel down".into(),
            backwards: "Shift + Mouse wheel up".into(),
            wheel: Some("Shift + ".into()),
        };
        assert_eq!(
            hint_runs(&keys, LONG_HINT, SPECIFIC_HINT),
            vec![run("Use ", false), run("Shift + Mouse wheel", true), run(" to change active blueprint.", false)]
        );
        // With no modifiers the control is the wheel alone.
        let plain = CycleKeys { wheel: Some(String::new()), ..keys };
        assert_eq!(
            text_of(&hint_runs(&plain, LONG_HINT, SPECIFIC_HINT)),
            "Use Mouse wheel to change active blueprint."
        );
    }

    #[test]
    fn the_modifiers_of_a_key_are_named_in_the_game_s_order() {
        let word = |key: &str| match key {
            "shift" => "Shift".to_string(),
            "control" => "Control".to_string(),
            _ => "Alt".to_string(),
        };
        let all = Mods { shift: true, control: true, alt: true };
        assert_eq!(modifier_prefix(all, word), "Shift + Control + Alt + ");
        assert_eq!(modifier_prefix(Mods { control: true, ..Mods::default() }, word), "Control + ");
        assert_eq!(modifier_prefix(Mods::default(), word), "");
    }

    #[test]
    fn a_hint_cut_before_the_view_buttons_ends_in_dots_and_keeps_its_controls() {
        let measure = |t: &str| t.chars().count() as f64 * 10.0;
        let runs = vec![run("Use ", false), run("Shift + Mouse wheel", true), run(" to change.", false)];
        assert_eq!(cut_runs(&runs, 1000.0, measure), runs, "a line that fits is whole");
        assert_eq!(
            cut_runs(&runs, 200.0, measure),
            vec![run("Use ", false), run("Shift + Mouse w", true), run("…", false)],
            "19 characters and the dots make 200: the control's run is cut where the line is"
        );
        assert_eq!(cut_runs(&runs, 5.0, measure), vec![run("…", false)]);
    }

    #[test]
    fn the_book_picture_has_the_book_s_own_icons_else_the_active_page_s() {
        let mut info = book(vec![page(1, "iron-plate", "")], 1, 1);
        assert!(picture_icons(&info).is_empty(), "no icons of the book or its page");
        info.pages[0].icons = vec![icon(1, "iron-gear-wheel")];
        assert_eq!(picture_icons(&info), &[icon(1, "iron-gear-wheel")], "the active page's");
        info.icons = vec![icon(2, "copper-cable")];
        assert_eq!(picture_icons(&info), &[icon(2, "copper-cable")], "the book's own come first");
        info.active = 9;
        info.icons.clear();
        assert!(picture_icons(&info).is_empty(), "no active page with that place");
    }

    #[test]
    fn the_header_and_view_buttons_are_12_in_from_the_right_panel_s_edge() {
        // The delete button's middle is at 954 in the 984 wide window, as measured.
        let delete = button_rect(WIDTH, 18.0, HEADER_MIDDLE);
        assert_eq!(delete[0] + delete[2] / 2.0, 954.0);
        assert_eq!(delete[1] + delete[3] / 2.0, 57.0);
        let list = button_rect(WIDTH, 83.0, VIEW_MIDDLE);
        assert_eq!(list[0] + list[2] / 2.0, 889.0, "the list button's middle is 95 from the window's right edge");
        assert_eq!(list[1] + list[3] / 2.0, 189.0);
    }

    #[test]
    fn the_upper_panel_ends_at_160_and_the_hint_band_is_from_171_to_208() {
        let open = open(View::List);
        let frame = open.frame(SCREEN, 1.0);
        let upper = right_panel(&frame);
        assert_eq!((upper[1], upper[1] + upper[3]), (PANEL_TOP, 160.0));
        let band = hint_band(&frame);
        assert_eq!((band[0], band[1], band[1] + band[3]), (RIGHT_X, 171.0, 208.0));
        assert_eq!(band[2], upper[2], "over the right panel's width");
        assert!(band[1] < VIEW_MIDDLE && VIEW_MIDDLE < band[1] + band[3], "the view buttons are in the band");
    }

    #[test]
    fn the_last_line_is_the_first_line_s_place_twenty_further_in() {
        let open = open(View::List);
        assert_eq!(open.last_line(), (568.0, 120.0), "two lines: the second at 548 + 20 and y 94 + 26");
        let deeper = Open::new(book(Vec::new(), 0, 0), vec![3], vec![String::new()], 90, View::List);
        assert_eq!(deeper.last_line(), (588.0, 146.0));
    }

    #[test]
    fn the_delete_question_is_hit_by_its_buttons_at_its_width() {
        let open = open(View::List);
        // At 310 wide the back button is at the left edge and the red one at the right edge (140 to 298).
        let middle = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(question_hit(middle(confirm_rects(310.0).1), 310.0), Some(Hit::Back));
        assert_eq!(question_hit(middle(confirm_rects(310.0).2), 310.0), Some(Hit::DeleteBook));
        // A wider question (its text wider than 310) has its red button at its right edge.
        let wide = 420.0;
        let red = confirm_rects(wide).2;
        assert_eq!(red[0] + red[2], wide - 12.0, "the red button ends 12 from the box's right edge");
        assert_eq!(question_hit(middle(red), wide), Some(Hit::DeleteBook));
        assert_eq!(question_hit((390.0, 100.0), 310.0), None, "past the 310 box is no question");
        assert_eq!(question_hit((390.0, 100.0), wide), Some(Hit::DeleteBook), "in the wide box's red button");
        assert_eq!(question_hit((200.0, 60.0), wide), Some(Hit::Question), "the question's own panel");
        assert_eq!(open.question_w, CONFIRM_WIDTH);
    }

    #[test]
    fn a_click_on_the_open_book_s_own_slot_and_the_requests_after_it_and_a_put() {
        assert!(is_own_slot(2, 2));
        assert!(!is_own_slot(3, 2));
        assert!(!is_own_slot(0, -1), "no slot is -1");
        // A click on the own slot is followed by a request after the next `slots`, not at once.
        assert!(!slots_changed(None, 5), "no click");
        assert!(!slots_changed(Some(5), 5), "the slots have not come yet");
        assert!(slots_changed(Some(5), 6), "a later slots came");
        assert_eq!(from_slot(-1), None, "the library stack");
        assert_eq!(from_slot(0), None);
        assert_eq!(from_slot(4), Some(4));
    }

    #[test]
    fn an_answer_for_another_book_builds_the_window_anew_and_the_same_book_is_answered() {
        let asked = |slot: i32, path: Vec<u32>| BookRef { slot, path, names: Vec::new() };
        assert!(!replaces_window(2, &[], &asked(2, Vec::new())), "the same book is answered");
        assert!(!replaces_window(2, &[3], &asked(2, vec![3])), "the same page's book");
        assert!(replaces_window(2, &[], &asked(5, Vec::new())), "another slot");
        assert!(replaces_window(2, &[3], &asked(2, Vec::new())), "the book of the window, not its page");
        assert!(replaces_window(2, &[3], &asked(2, vec![4])), "another page's book");
    }

    #[test]
    fn q_puts_the_library_stack_back_and_otherwise_clears_the_hand_or_the_tool() {
        assert_eq!(q_action(true, -1), QAction::Library, "a page of the library stack");
        assert_eq!(q_action(true, 0), QAction::Tool, "a new tool");
        assert_eq!(q_action(true, 2), QAction::Hand, "a stack from a main slot is cleared as Q does elsewhere");
        assert_eq!(q_action(false, -1), QAction::Hand, "nothing held");
    }

    #[test]
    fn the_cycle_keys_are_the_controls_first_bindings_in_the_game_s_words() {
        // The defaults are Shift with the wheel. Words that the locale lacks are shown as their names.
        let keys = CycleKeys::of(&Keybinds::parse(""), &Words::default());
        assert_eq!(keys.forwards, "shift + mouse-wheel-down");
        assert_eq!(keys.backwards, "shift + mouse-wheel-up");
    }

    #[test]
    fn a_binding_is_its_modifiers_then_its_input_in_the_words() {
        let word = |key: &str| key.to_string();
        let shift_wheel = Binding { mods: Mods { shift: true, ..Mods::default() }, input: Input::WheelDown };
        assert_eq!(binding_text(&shift_wheel, word), "shift + mouse-wheel-down");
        let ctrl_alt_click = Binding {
            mods: Mods { control: true, alt: true, ..Mods::default() },
            input: Input::Mouse(MouseButton::Left),
        };
        assert_eq!(binding_text(&ctrl_alt_click, word), "control + alt + mouse-button-1");
        let plain = Binding { mods: Mods::default(), input: Input::WheelUp };
        assert_eq!(binding_text(&plain, word), "mouse-wheel-up");
    }

    #[test]
    fn an_answer_is_taken_only_for_the_last_request() {
        assert!(answer_taken(Some(7), 7));
        assert!(!answer_taken(Some(8), 7), "an older request's answer is dropped");
        assert!(!answer_taken(None, 7), "nothing asked, nothing taken");
    }

    #[test]
    fn a_window_of_a_book_closes_when_its_slot_holds_no_book() {
        let book = |item: &ItemId| item.name() == "blueprint-book";
        let main: Vec<Slot> =
            vec![Some((ItemId::normal("blueprint-book"), 1)), None, Some((ItemId::normal("iron-plate"), 5))];
        assert!(slot_holds_book(&main, 1, book));
        assert!(!slot_holds_book(&main, 2, book), "an empty slot holds no book");
        assert!(!slot_holds_book(&main, 3, book), "a plate is no book");
        assert!(!slot_holds_book(&main, 4, book), "past the slots");
        assert!(!slot_holds_book(&main, 0, book), "there is no slot 0");
    }

    #[test]
    fn the_hand_of_a_book_window_is_the_library_stack_a_planner_from_a_slot_or_nothing() {
        assert_eq!(hand_item(true, Some(4), true), HandItem::Planner(-1), "the library stack first");
        assert_eq!(hand_item(false, Some(4), true), HandItem::Planner(4));
        assert_eq!(hand_item(false, None, true), HandItem::Other);
        assert_eq!(hand_item(false, None, false), HandItem::Empty);
        assert!(library_holds(true, -1));
        assert!(!library_holds(true, 3), "a tool from a slot is not the library's");
        assert!(!library_holds(false, -1));
    }

    #[test]
    fn each_outcome_sends_its_book_command_with_the_request_and_the_book() {
        let book = [2, 1];
        let take = Outcome::Take(vec![2, 1, 3], BookTake::One);
        assert_eq!(
            command(&take, 9, 4, &book),
            Some(Command::BookTake { q: 9, slot: 4, path: vec![2, 1, 3], how: BookTake::One })
        );
        let put = Outcome::Put { place: 0, from: 5 };
        assert_eq!(
            command(&put, 9, 4, &book),
            Some(Command::BookPut { q: 9, slot: 4, path: vec![2, 1], place: 0, from: 5 })
        );
        assert_eq!(
            command(&Outcome::Page(-1), 9, 4, &[]),
            Some(Command::BookPage { q: Some(9), slot: 4, path: vec![], step: -1 })
        );
        let label = Outcome::Label { name: "Loaf".into(), text: String::new(), icons: Vec::new() };
        assert_eq!(
            command(&label, 9, 4, &book),
            Some(Command::BookLabel {
                q: 9,
                slot: 4,
                path: vec![2, 1],
                name: "Loaf".into(),
                text: String::new(),
                icons: Vec::new()
            })
        );
        assert_eq!(
            command(&Outcome::Copy, 9, 4, &book),
            Some(Command::PlannerCopy { q: 9, slot: 4, path: vec![2, 1] })
        );
        assert_eq!(
            command(&Outcome::Delete, 9, 4, &book),
            Some(Command::BlueprintDelete { slot: 4, path: vec![2, 1] })
        );
    }

    #[test]
    fn the_outcomes_the_caller_sends_itself_send_no_book_command() {
        for outcome in [
            Outcome::Nothing,
            Outcome::Close,
            Outcome::Main(2),
            Outcome::MoveIn(2),
            Outcome::OpenPage(vec![1], "iron-chest".into()),
            Outcome::Refused,
            Outcome::Pick(1),
            Outcome::View(View::Grid),
        ] {
            assert_eq!(command(&outcome, 9, 4, &[]), None, "{outcome:?}");
        }
    }

    #[test]
    fn a_book_window_line_names_the_book_its_path_and_its_pages() {
        let info = book(vec![page(1, "iron-plate", ""), page(3, "gear", "")], 3, 1);
        assert_eq!(log_line(&info, &[], false), "book: open slot 2 path [], 2 pages, active 1");
        assert_eq!(log_line(&info, &[4, 1], true), "book: now slot 2 path [4, 1], 2 pages, active 1");
    }

    #[test]
    fn the_lines_of_the_books_above_show_their_names_or_unnamed() {
        let mut open = open(View::List);
        open.path = vec![4];
        open.names = vec!["Outer".into()];
        assert_eq!(open.child_names(), vec!["Outer".to_string(), "Book".to_string()]);
        assert_eq!(open.book_ref(), BookRef { slot: 2, path: vec![4], names: vec!["Outer".into()] });
    }

    #[test]
    fn the_big_icons_of_a_picture_are_placed_in_its_box_and_scaled_from_the_blueprint_s() {
        let box_ = [459.0, 78.0, 64.0, 64.0];
        assert!(big_icons_in(box_, &[]).is_empty());
        let gear = [icon(1, "gear")];
        let one = big_icons_in(box_, &gear);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0, [459.0 + 9.0, 78.0 + 9.0, 46.0, 46.0]);
        // Two icons: the two places in the order of their indexes, as the blueprint's picture has them.
        let pair = [icon(2, "gear"), icon(1, "iron-plate")];
        let two = big_icons_in(box_, &pair);
        assert_eq!(two[0].1.name, "iron-plate");
        assert_eq!(two[0].0, [459.0, 78.0, 32.0, 32.0]);
        assert_eq!(two[1].0, [459.0 + 32.0, 78.0, 32.0, 32.0]);
        // A page's 76 square scales the same places.
        let page = big_icons_in([0.0, 0.0, 76.0, 76.0], &gear);
        assert!((page[0].0[2] - 46.0 * 76.0 / 64.0).abs() < 1e-9);
    }

    #[test]
    fn the_parts_of_the_script_are_where_they_are_drawn() {
        let open = open(View::List);
        assert_eq!(open.part_rect(Hit::Close, SCREEN, 1.0), Some((close_box(WIDTH), Plane::Window)));
        assert_eq!(open.part_rect(Hit::Back, SCREEN, 1.0), Some((confirm_rects(CONFIRM_WIDTH).1, Plane::Question)));
        assert_eq!(open.part_rect(Hit::EditName, SCREEN, 1.0), Some((EDIT_NAME, Plane::Edit)));
        let (rect, plane) = open.part_rect(Hit::Place(1), SCREEN, 1.0).expect("the page is in view");
        assert_eq!((rect, plane), (open.cell_rect(&open.frame(SCREEN, 1.0), 1).unwrap(), Plane::Window));
        assert_eq!(open.part_rect(Hit::Place(31), SCREEN, 1.0), None, "a place not in view has no part");
        assert_eq!(open.hit_rect(Hit::Copy, SCREEN, 1.0), Some(button_rect(WIDTH, 115.0, 57.0)));
        assert_eq!(open.hit_rect(Hit::Place(2), SCREEN, 1.0).map(|r| r[1]), Some(314.0));
    }

    #[test]
    fn a_tip_is_a_page_s_name_else_its_item_and_a_button_s_words() {
        let words = Words::default();
        let open = open(View::List);
        assert!(matches!(open.tip_subject(Hit::Place(1), &words, &[]), Some(Subject::Title(t)) if t == "Belts"));
        assert!(matches!(open.tip_subject(Hit::Place(3), &words, &[]), Some(Subject::Item(_))));
        assert_eq!(open.tip_subject(Hit::Place(2), &words, &[]), None, "an empty place has no tip");
        assert!(matches!(open.tip_subject(Hit::Copy, &words, &[]), Some(Subject::Text(_))));
        assert!(matches!(open.tip_subject(Hit::View(View::Grid), &words, &[]), Some(Subject::Text(_))));
        assert_eq!(open.tip_subject(Hit::Main(1), &words, &[None]), None);
    }

    #[test]
    fn a_page_in_the_hand_is_shown_at_its_place_until_a_put() {
        let mut open = open(View::List);
        open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Empty);
        assert_eq!(open.hand_from, Some(1));
        open.press(Some(Hit::Place(2)), MouseButton::Left, none(), HandItem::Planner(-1));
        assert_eq!(open.hand_from, None, "a put clears the hand's place");
    }

    #[test]
    fn the_rows_and_the_shown_rows_follow_the_view() {
        assert_eq!(rows_of(View::Grid, 7), 2);
        assert_eq!(rows_of(View::Slots, 11), 2);
        assert_eq!(rows_of(View::List, 4), 4);
        assert_eq!(shown_rows(View::Grid, 2, 459.0), 2, "the planners' 459 has room for two grid rows");
    }

    /// A shelf of the library (`slot`, no path) with `n` records, in `view`, and the character's `slots`.
    fn shelf(slot: i32, n: u32, view: View, slots: u32) -> Open {
        let pages = (1..=n).map(|p| page(p, "blueprint", "")).collect();
        let mut info = book(pages, n, 0);
        info.slot = slot;
        info.name = String::new();
        Open::new(info, Vec::new(), Vec::new(), slots, view)
    }

    /// A book of the library: a book of shelf `MY_SHELF` at `path`, with `n` pages, in the list view.
    fn library_book(path: Vec<u32>, names: Vec<String>) -> Open {
        let pages = (1..=3).map(|p| page(p, "iron-plate", "")).collect();
        let mut info = book(pages, 3, 1);
        info.slot = MY_SHELF;
        Open::new(info, path, names, 90, View::List)
    }

    #[test]
    fn the_library_shelves_and_a_book_of_the_library_are_told_apart() {
        assert!(is_shelf(MY_SHELF) && is_shelf(GAME_SHELF) && !is_shelf(2) && !is_shelf(0));
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).kind(), Kind::Shelf);
        assert_eq!(library_book(vec![1], vec![String::new()]).kind(), Kind::Library);
        assert_eq!(open(View::List).kind(), Kind::Book);
        assert!(shelf(GAME_SHELF, 0, View::List, 80).root());
        assert!(!library_book(vec![1], vec![String::new()]).root());
        assert!(is_own_slot(2, 2) && !is_own_slot(1, MY_SHELF), "no main slot is a shelf's own");
    }

    #[test]
    fn the_shelf_heights_follow_the_slots_and_the_records() {
        // Eighty slots (eight rows of ten) with two records: 419; three records: 511; ninety slots: 459.
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).window(SCREEN, 1.0).0[3], 419.0);
        assert_eq!(shelf(MY_SHELF, 3, View::List, 80).window(SCREEN, 1.0).0[3], 511.0);
        assert_eq!(shelf(MY_SHELF, 2, View::List, 90).window(SCREEN, 1.0).0[3], 459.0);
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).window(SCREEN, 1.0).0[2], 984.0);
        assert_eq!(shelf(MY_SHELF, 2, View::Slots, 80).window(SCREEN, 1.0).0[2], 884.0);
    }

    #[test]
    fn a_shelf_has_its_tabs_the_views_and_its_places_and_no_header() {
        let list = shelf(MY_SHELF, 2, View::List, 80);
        assert_eq!(hit_at(&list, [500.0, 100.0]), Some(Hit::Shelf(MY_SHELF)), "My blueprints");
        assert_eq!(hit_at(&list, [600.0, 100.0]), Some(Hit::Shelf(GAME_SHELF)), "Game blueprints");
        assert_eq!(hit_at(&list, [700.0, 100.0]), Some(Hit::Panel), "the band beside the tabs");
        assert_eq!(hit_at(&list, centre(button_rect(WIDTH, 83.0, 56.0))), Some(Hit::View(View::List)));
        assert_eq!(hit_at(&list, centre(button_rect(WIDTH, 50.0, 56.0))), Some(Hit::View(View::Grid)));
        assert_eq!(hit_at(&list, centre(button_rect(WIDTH, 18.0, 56.0))), Some(Hit::View(View::Slots)));
        assert_eq!(hit_at(&list, centre(button_rect(WIDTH, 115.0, 57.0))), Some(Hit::Panel), "no copy button");
        assert_eq!(hit_at(&list, centre(close_box(WIDTH))), Some(Hit::Close));
        assert_eq!(hit_at(&list, [470.0, 147.0]), Some(Hit::Place(1)));
        assert_eq!(hit_at(&list, [470.0, 147.0 + 92.0]), Some(Hit::Place(2)));
        assert_eq!(
            hit_at(&list, [470.0, 147.0 + 92.0 * 2.0]),
            Some(Hit::Place(3)),
            "the empty place after the records"
        );
        assert_eq!(hit_at(&list, [470.0, 130.0]), None, "between the band and the places, nothing");
        let grid = shelf(MY_SHELF, 2, View::Grid, 80);
        assert_eq!(hit_at(&grid, [461.0 + 84.0 + 10.0, 147.0]), Some(Hit::Place(2)));
        let slots = shelf(MY_SHELF, 2, View::Slots, 80);
        assert_eq!(hit_at(&slots, [460.0 + 40.0 + 5.0, 135.0 + 5.0]), Some(Hit::Place(2)));
        assert_eq!(hit_at(&slots, [460.0 + 5.0, 125.0]), None, "the slots begin at 135");
    }

    #[test]
    fn a_book_of_the_library_has_no_pencil_and_its_name_opens_nothing() {
        let mut book = library_book(vec![1], vec![String::new()]);
        // Measured as a book's name is, so that its rectangle is there to be hit.
        book.name_w = 100.0;
        assert_eq!(hit_at(&book, centre(button_rect(WIDTH, 115.0, 57.0))), Some(Hit::Copy));
        assert_eq!(hit_at(&book, centre(button_rect(WIDTH, 50.0, 57.0))), Some(Hit::Export));
        assert_eq!(hit_at(&book, centre(button_rect(WIDTH, 83.0, 189.0))), Some(Hit::View(View::List)));
        assert_eq!(hit_at(&book, centre(book.name_rect())), Some(Hit::Panel), "the name is a line's text");
        assert_eq!(hit_at(&book, centre(book.pencil_rect())), Some(Hit::Panel), "and its pencil is none");
        assert_eq!(hit_at(&book, [470.0, 240.0]), Some(Hit::Place(1)));
    }

    #[test]
    fn a_library_window_puts_nothing_into_the_library_and_takes_only_with_an_empty_hand() {
        let mut book = library_book(vec![1], vec![String::new()]);
        let mut shelf = shelf(MY_SHELF, 2, View::List, 80);
        for open in [&mut book, &mut shelf] {
            // With something else in the hand a press on a place gives nothing, and no copy is let go of.
            for hand in [HandItem::Planner(3), HandItem::Other, HandItem::Planner(-1)] {
                assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, none(), hand), Outcome::Nothing);
                assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, shift(), hand), Outcome::Nothing);
                assert_eq!(open.press(Some(Hit::Place(1)), MouseButton::Left, ctrl(), hand), Outcome::Nothing);
            }
            // With the hand empty a left press takes a copy (Shift and Ctrl into the inventory), and never a put.
            let path = open.page_path(1);
            let take = |how| Outcome::Take(path.clone(), how);
            assert_eq!(
                open.press(Some(Hit::Place(1)), MouseButton::Left, shift(), HandItem::Empty),
                take(BookTake::One)
            );
            assert_eq!(
                open.press(Some(Hit::Place(1)), MouseButton::Left, ctrl(), HandItem::Empty),
                take(BookTake::One)
            );
            assert_eq!(
                open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Empty),
                take(BookTake::Hand)
            );
            assert_eq!(open.hand_from, Some(1), "the copy's place shows the hand");
            assert_eq!(
                open.press(Some(Hit::Place(1)), MouseButton::Left, none(), HandItem::Planner(-1)),
                Outcome::LetGo
            );
            assert_eq!(
                open.press(Some(Hit::Place(2)), MouseButton::Left, none(), HandItem::Planner(-1)),
                Outcome::Nothing
            );
            // Copy takes a copy of the book itself, but a shelf has no book to copy.
            let copy = if open.root() { Outcome::Nothing } else { Outcome::Take(open.path.clone(), BookTake::Hand) };
            assert_eq!(open.press(Some(Hit::Copy), MouseButton::Left, none(), HandItem::Empty), copy);
            assert_eq!(
                open.press(Some(Hit::Copy), MouseButton::Left, none(), HandItem::Other),
                copy,
                "a full hand too"
            );
            assert_eq!(open.press(Some(Hit::Delete), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
            assert!(!open.asking, "the delete question is not asked");
            assert_eq!(open.press(Some(Hit::Upgrade), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
            assert_eq!(open.press(Some(Hit::Pencil), MouseButton::Left, none(), HandItem::Empty), Outcome::Nothing);
            assert!(open.edit.is_none(), "the dialog is not opened");
        }
    }

    #[test]
    fn a_library_window_opens_a_page_with_a_right_click_and_exports_it() {
        let mut book = library_book(vec![1], vec![String::new()]);
        assert_eq!(
            book.press(Some(Hit::Place(2)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::OpenPage(vec![1, 2], "iron-plate".into())
        );
        assert_eq!(book.press(Some(Hit::Place(4)), MouseButton::Right, none(), HandItem::Empty), Outcome::Nothing);
        assert_eq!(book.press(Some(Hit::Export), MouseButton::Left, none(), HandItem::Empty), Outcome::Export);
        assert_eq!(book.press(Some(Hit::Close), MouseButton::Left, none(), HandItem::Empty), Outcome::Close);
        let mut shelf = shelf(MY_SHELF, 2, View::List, 80);
        assert_eq!(
            shelf.press(Some(Hit::Place(1)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::OpenPage(vec![1], "blueprint".into()),
            "the caller decides by the page's kind"
        );
    }

    #[test]
    fn a_shelf_tab_chooses_the_other_shelf_and_the_views_change_in_the_library() {
        let mut shelf = shelf(MY_SHELF, 2, View::List, 80);
        assert_eq!(
            shelf.press(Some(Hit::Shelf(GAME_SHELF)), MouseButton::Left, none(), HandItem::Empty),
            Outcome::Shelf(GAME_SHELF)
        );
        assert_eq!(
            shelf.press(Some(Hit::Shelf(MY_SHELF)), MouseButton::Left, none(), HandItem::Empty),
            Outcome::Nothing
        );
        assert_eq!(
            shelf.press(Some(Hit::Shelf(GAME_SHELF)), MouseButton::Right, none(), HandItem::Empty),
            Outcome::Nothing
        );
        assert_eq!(
            shelf.press(Some(Hit::View(View::Grid)), MouseButton::Left, none(), HandItem::Empty),
            Outcome::View(View::Grid)
        );
        assert_eq!(shelf.view, View::Grid);
        // A book's window has no tabs: a tab is hit only in a shelf.
        assert_eq!(hit_at(&open(View::List), [500.0, 100.0]), Some(Hit::Panel));
    }

    #[test]
    fn escape_goes_back_in_a_library_book_and_closes_a_shelf_or_a_book() {
        let mut deep = library_book(vec![1, 2], vec!["A".into(), "B".into()]);
        assert_eq!(deep.escape(), Outcome::Back);
        assert_eq!(library_book(vec![1], vec![String::new()]).escape(), Outcome::Back);
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).escape(), Outcome::Close);
        assert_eq!(open(View::List).escape(), Outcome::Close);
        deep.asking = true;
        assert_eq!(deep.escape(), Outcome::Nothing, "the question goes back first");
    }

    #[test]
    fn a_library_book_goes_back_to_the_book_above_and_the_shelf_goes_back_to_none() {
        let deep = library_book(vec![1, 2], vec!["A".into(), "B".into()]);
        assert_eq!(
            deep.parent_ref(),
            Some(BookRef { slot: MY_SHELF, path: vec![1], names: vec!["A".into()] }),
            "the book above, with its own name above it"
        );
        let first = library_book(vec![1], vec![String::new()]);
        assert_eq!(first.parent_ref(), Some(BookRef { slot: MY_SHELF, path: Vec::new(), names: Vec::new() }));
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).parent_ref(), None);
        assert_eq!(open(View::List).parent_ref(), None);
    }

    #[test]
    fn a_library_book_has_no_cycle_and_a_shelf_has_no_page_to_cycle() {
        assert_eq!(library_book(vec![1], vec![String::new()]).cycle(1), Outcome::Nothing);
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).cycle(-1), Outcome::Nothing);
        assert_eq!(open(View::List).cycle(1), Outcome::Page(1));
    }

    #[test]
    fn a_library_window_gives_no_command_of_its_own_and_has_its_tabs_in_the_shelf_only() {
        assert_eq!(command(&Outcome::Shelf(GAME_SHELF), 5, MY_SHELF, &[]), None);
        assert_eq!(command(&Outcome::Back, 5, MY_SHELF, &[1]), None);
        assert_eq!(command(&Outcome::LetGo, 5, MY_SHELF, &[1]), None, "the caller puts the copy away as Q does");
    }

    /// Whether two rectangles are the same, to a millionth of a pixel.
    fn same_rect(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn the_book_picture_and_the_page_boxes_are_measured() {
        assert_eq!(PICTURE_BOX, [460.0, 83.0, 64.0, 64.0]);
        assert_eq!(page_box([461.0, 222.0, 76.0, 76.0], View::List), [467.0, 228.0, 64.0, 64.0]);
        assert_eq!(page_box([461.0, 222.0, 76.0, 76.0], View::Grid), [467.0, 228.0, 64.0, 64.0]);
        assert_eq!(page_box([460.0, 220.0, 40.0, 40.0], View::Slots), [464.0, 224.0, 32.0, 32.0]);
        // A book's icon over the whole box: 0.64 of it, its middle at 32 across and 29.5 down, in the box's units.
        let whole = book_icon([460.0, 83.0, 64.0, 64.0], PICTURE_BOX);
        assert!(same_rect(whole, [460.0 + 11.52, 83.0 + 9.02, 40.96, 40.96]), "{whole:?}");
        // The same icon in a box of 32 is half as large and as far from the box's corner.
        let half = book_icon([464.0, 224.0, 32.0, 32.0], [464.0, 224.0, 32.0, 32.0]);
        assert!(same_rect(half, [464.0 + 5.76, 224.0 + 4.51, 20.48, 20.48]), "{half:?}");
    }

    #[test]
    fn the_list_lines_and_the_panels_are_measured() {
        let lines = list_lines([461.0, 222.0, 76.0, 76.0], WIDTH);
        assert_eq!(lines[0], ([461.0, 305.0, 499.0, 1.0], LIST_LINE_DARK));
        assert_eq!(lines[1], ([461.0, 306.0, 499.0, 1.0], LIST_LINE_LIGHT));
        // A book's two panels: the upper one to 160, the lower one from the hint's band to 12 above the bottom.
        assert_eq!(
            right_frames(Kind::Book, WIDTH, 400.0),
            vec![[447.0, 39.0, 525.0, 121.0], [447.0, 171.0, 525.0, 217.0]]
        );
        assert_eq!(right_frames(Kind::Library, WIDTH, 400.0).len(), 2);
        // A shelf's one panel, from 39 to 12 above the bottom.
        assert_eq!(right_frames(Kind::Shelf, WIDTH, 300.0), vec![[447.0, 39.0, 525.0, 249.0]]);
    }

    #[test]
    fn the_lines_of_a_library_book_are_its_shelf_and_the_books_down_to_it() {
        let texts = |open: &Open| open.line_texts("My blueprints".into(), "Blueprint book", "Inner".into());
        // A book in the shelf has two lines, and a book in that book three.
        let one = library_book(vec![1], Vec::new());
        assert_eq!(texts(&one), vec![("My blueprints".into(), false), ("Inner".into(), true)]);
        assert_eq!(one.lines(), 2);
        assert_eq!(one.last_line(), (568.0, 120.0));
        let two = library_book(vec![1, 2], vec!["Outer".into()]);
        assert_eq!(texts(&two), vec![("My blueprints".into(), false), ("Outer".into(), false), ("Inner".into(), true)]);
        assert_eq!(two.lines(), 3);
        assert_eq!(two.last_line(), (588.0, 146.0));
        // An unnamed book above is "Blueprint book" on its line.
        let unnamed = library_book(vec![1, 2], vec![String::new()]);
        assert_eq!(unnamed.line_texts("x".into(), "Blueprint book", "y".into())[1].0, "Blueprint book");
        // The way back: a book in the shelf goes to the shelf, a book in that book to the book above.
        assert_eq!(two.parent_ref(), Some(BookRef { slot: MY_SHELF, path: vec![1], names: Vec::new() }));
        assert_eq!(one.parent_ref(), Some(BookRef { slot: MY_SHELF, path: Vec::new(), names: Vec::new() }));
        // The shelf has no book above it, so the books in it name only themselves.
        assert_eq!(shelf(MY_SHELF, 2, View::List, 80).child_names(), Vec::<String>::new());
        assert_eq!(one.child_names(), vec!["Book".to_string()]);
    }
}
