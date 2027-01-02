//! The planners' windows: the deconstruction planner's and the upgrade planner's, as the character's inventory opens
//! them. What they show and what their clicks do. The state, the rules and the places are pure and tested with the
//! game's measures; the drawing is at the end. Places are interface pixels from the window's top left, measured in the
//! game at scale 1, unless said. The planner's settings come from the bridge (`plw`): an edit shows only when its
//! answer comes, so nothing here guesses what the game will do with it.

use unleashed_assets::gui::{FontStyle, GuiDb, ItemPlace, Look, signal_key, signal_parts};
use unleashed_assets::planners::PlannerDb;
use unleashed_assets::{Layer, Words};
use unleashed_protocol::{
    BlueprintIcon, DeconstructionPlan, ItemId, MapSide, MapThing, Mapping, PlannerBody, PlannerChange, PlannerFilter,
    PlannerInfo, Role, Side, TileMode,
};
use unleashed_render::{Renderer, UiQuad};
use winit::event::MouseButton;

use crate::blueprint_window::{
    Place, centred, description_lines, fit_name, icon_in, inside, mini_button, name_font, section_box, slot_strip,
    text_in, to_screen, to_window, word_colour,
};
use crate::hand::{HandStack, Slot};
use crate::inventory::{self, SlotDraw, TITLE_COLOUR};
use crate::logistics::checkbox;
use crate::picker::Source;
use crate::quality_bar::Spec;
use crate::settings::{draw_switch, switch_word};
use crate::text_field::{Allowed, Count, TextField};
use crate::tooltip::Subject;
use crate::ui::{Align, BLACK, SLOT_INSET, Ui, WHITE};

/// The window's width, and its height with the character's nine rows of slots. Each further row of the character's
/// slots makes the window 40 higher.
const WIDTH: f64 = 884.0;
const HEIGHT: f64 = 459.0;
const CHARACTER_ROWS: usize = 9;
const ROW_GROWTH: f64 = 40.0;
/// The panels: their top, the gap from their bottom to the window's, and their width. The left panel is at x 12, the
/// right one at x 448. A panel's header is 36 high.
const PANEL_TOP: f64 = 39.0;
const PANEL_BOTTOM: f64 = 12.0;
const PANEL_WIDTH: f64 = 424.0;
const LEFT_X: f64 = 12.0;
const RIGHT_X: f64 = 448.0;
const HEADER: f64 = 36.0;
/// The character's word: x 24, middle y 58. Its slots are 40 square from (24, 77), ten to a row.
const CHARACTER_X: f64 = 24.0;
const CHARACTER_WORD_MIDDLE: f64 = 58.0;
const CHARACTER_TOP: f64 = 77.0;
/// The slots of a list, of a mapping and of the character: 40 square, ten to a row.
const SLOT: f64 = 40.0;
const SLOTS_PER_ROW: usize = 10;
/// The right panel's content starts at x 460.
const CONTENT_X: f64 = 460.0;
/// The name: its middle at y 57, its text at most `NAME_ROOM` wide (up to the first button less its pencil and gaps).
const NAME_TOP: f64 = 43.0;
const NAME_HEIGHT: f64 = 28.0;
const NAME_MIDDLE: f64 = 57.0;
const NAME_ROOM: f64 = 292.0;
/// The pencil: 16 square, 4 after the name's text, its top at y 49.
const PENCIL: f64 = 16.0;
const PENCIL_TOP: f64 = 49.0;
const PENCIL_GAP: f64 = 4.0;
/// The header buttons: 28 square, their tops at y 43, at x 776 (copy), 808 (export) and 840 (delete).
const BUTTON: f64 = 28.0;
const BUTTON_TOP: f64 = 43.0;
const COPY_X: f64 = 776.0;
const EXPORT_X: f64 = 808.0;
const DELETE_X: f64 = 840.0;
/// The picture on a header button.
const PICTURE: f64 = 20.0;
/// The close button, as in the other windows: 12 from the right edge, 8 from the top, 24 square.
const CLOSE_BOX: [f64; 4] = [WIDTH - 36.0, 8.0, 24.0, 24.0];
/// "Trees/rocks only": its box 14 square at (460, 87), its text at x 482 on middle y 94. The press takes 18 high from
/// y 85, the box and the text.
const TREES_BOX: [f64; 4] = [CONTENT_X, 87.0, 14.0, 14.0];
const TREES_TEXT_X: f64 = 482.0;
const TREES_MIDDLE: f64 = 94.0;
const TREES_HIT_TOP: f64 = 85.0;
const TREES_HIT_HEIGHT: f64 = 18.0;
/// The dark strip behind the tabs, from y 127 to 176, with the tabs 36 high from y 140: "Entities" at x 460 (83
/// wide) and "Tiles" at x 545 (82 wide).
const STRIP: [f64; 4] = [RIGHT_X, 127.0, PANEL_WIDTH, 49.0];
const TAB_TOP: f64 = 140.0;
const TAB_HEIGHT: f64 = 36.0;
const TABS: [(Tab, f64, f64); 2] = [(Tab::Entities, 460.0, 83.0), (Tab::Tiles, 545.0, 82.0)];
/// The switch row: its middle at y 202, the whitelist word at x 460, then 4, the switch (32 by 16, its top at y 194),
/// 4, the blacklist word. A word is 20 high from y 192.
const SWITCH_MIDDLE: f64 = 202.0;
const SWITCH_TOP: f64 = 194.0;
const WORD_TOP: f64 = 192.0;
const WORD_HEIGHT: f64 = 20.0;
const SWITCH_W: f64 = 32.0;
const SWITCH_H: f64 = 16.0;
const SWITCH_GAP: f64 = 4.0;
/// The tiles' drop-down: 116 by 28 at (744, 188). Its open list has four rows of 28 from y 217.
const DROPDOWN: [f64; 4] = [744.0, 188.0, 116.0, 28.0];
const LIST_TOP: f64 = 217.0;
const LIST_ROW: f64 = 28.0;
/// The list's slots: from (460, 223), ten to a row, five rows in view; the darker filler below them reaches y 435.
const LIST_SLOTS_TOP: f64 = 223.0;
const LIST_VISIBLE: usize = 5;
const FILLER_BOTTOM: f64 = 435.0;
/// The upgrade planner's frame: from (460, 88), 400 wide, 21 plus 40 a row of at most eight rows. "From" and "To" have
/// their middle at y 98. Its slots start at y 109, eight rows in view. A pair's "From" is at `PAIR_STEP` a pair from
/// x 460, and its "To" 40 further.
const MAP_FRAME_TOP: f64 = 88.0;
const MAP_FRAME_WIDTH: f64 = 400.0;
const MAP_FRAME_HEAD: f64 = 21.0;
const MAP_LABEL_MIDDLE: f64 = 98.0;
const MAP_SLOTS_TOP: f64 = 109.0;
const MAP_VISIBLE: usize = 8;
const MAP_PER_ROW: usize = 4;
const PAIR_STEP: f64 = 320.0 / 3.0;
/// The dialog: 498 by 425, in the middle of the screen. Its panel is at (12, 38), 474 wide and 331 high.
pub(crate) const EDIT_WIDTH: f64 = 498.0;
pub(crate) const EDIT_HEIGHT: f64 = 425.0;
pub(crate) const EDIT_TITLE_MIDDLE: f64 = 17.0;
pub(crate) const EDIT_PANEL: [f64; 4] = [12.0, 38.0, 474.0, 331.0];
pub(crate) const EDIT_CLOSE: [f64; 4] = [EDIT_WIDTH - 36.0, 8.0, 24.0, 24.0];
/// The labels at x 23: "Name" on middle y 56, "Description" on 120, "Icon" on 276.
pub(crate) const EDIT_LABEL_X: f64 = 23.0;
pub(crate) const EDIT_NAME_MIDDLE: f64 = 56.0;
pub(crate) const EDIT_DESCRIPTION_MIDDLE: f64 = 120.0;
pub(crate) const EDIT_ICON_MIDDLE: f64 = 276.0;
/// The name field, the description field, the item's picture and the four icon slots (40 square, from (95, 305)).
pub(crate) const EDIT_NAME: [f64; 4] = [23.0, 75.0, 452.0, 26.0];
pub(crate) const EDIT_TEXT: [f64; 4] = [23.0, 139.0, 452.0, 118.0];
pub(crate) const EDIT_PICTURE: [f64; 4] = [23.0, 294.0, 64.0, 64.0];
pub(crate) const EDIT_ICONS_X: f64 = 95.0;
pub(crate) const EDIT_ICONS_TOP: f64 = 305.0;
/// The green "Confirm" at (375, 381), 112 by 32.
pub(crate) const EDIT_CONFIRM: [f64; 4] = [375.0, 381.0, 112.0, 32.0];
/// The longest name and description, in bytes, and the most icons a label has.
pub(crate) const NAME_BYTES: usize = 200;
pub(crate) const TEXT_BYTES: usize = 500;
pub(crate) const ICONS: u32 = 4;
/// The normal quality's name, and the comparator "=" a filter or a side without one takes.
const NORMAL: &str = "normal";
const EQUAL: &str = "=";
/// The drop-down's modes, in the game's order: the wire number of each is its position.
const TILE_MODES: [TileMode; 4] = [TileMode::Normal, TileMode::Always, TileMode::Never, TileMode::Only];
/// A slot that holds nothing: the main slots past the character's stacks are drawn as this.
static NO_SLOT: Slot = None;

/// The tab of a deconstruction planner's lists: its entity filters or its tile filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Entities,
    Tiles,
}

/// Which text field of the dialog has the keyboard. Never none: the name has it first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Name,
    Text,
}

/// The dialog ("Deconstruction tool edit" or "Upgrade tool edit"): the label's name, description and icons, as they
/// are edited. Made from the planner's own label when it opens.
#[derive(Debug, Clone)]
pub struct Edit {
    pub name: TextField,
    pub text: TextField,
    pub icons: Vec<BlueprintIcon>,
    pub focus: Focus,
}

impl Edit {
    /// The dialog for a planner's label: its name and description in their fields, its icons by index, and the keyboard
    /// in the name field.
    pub fn new(info: &PlannerInfo) -> Self {
        let mut icons = info.icons.clone();
        icons.sort_by_key(|i| i.index);
        Self {
            name: TextField::with_text(info.name.clone(), NAME_BYTES, Count::Bytes, Allowed::Any),
            text: TextField::with_text(info.text.clone(), TEXT_BYTES, Count::Bytes, Allowed::Any),
            icons,
            focus: Focus::Name,
        }
    }

    /// The field that has the keyboard.
    pub(crate) fn field(&mut self) -> &mut TextField {
        match self.focus {
            Focus::Name => &mut self.name,
            Focus::Text => &mut self.text,
        }
    }
}

/// What the mouse is over in the planner's window (or in its dialog while it is open): a header button, the name or its
/// pencil, a main slot of the character (1 and up), a tab, a switch (true for the blacklist: the switch's value after a
/// press), a tile drop-down's row (0 to 3), a filter's or a mapping's slot, the window's right panel elsewhere, or in the
/// dialog its close button, name, description, an icon slot (1 to 4), its green button or the dialog elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Main(u32),
    Pencil,
    Name,
    Copy,
    Export,
    Delete,
    Trees,
    Tab(Tab),
    Switch(bool),
    Dropdown,
    Row(usize),
    Entity(u32),
    Tile(u32),
    Map(u32, MapSide),
    Panel,
    EditClose,
    EditName,
    EditText,
    EditIcon(u32),
    Confirm,
    EditPanel,
}

/// Something a planner's slot can take, for its picker: an entity or a tile filter's place, a mapping's side, or an
/// icon of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Entity(u32),
    Tile(u32),
    Map(u32, MapSide),
    Icon(u32),
}

/// What a click or key does beyond the window's own state, for the caller to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing for the caller to do.
    Nothing,
    /// A main slot of the character was clicked: the caller takes the click as the character's window does.
    Main(u32),
    /// Send the change (`pl_set`); the answer shows it.
    Set(PlannerChange),
    /// Open the picker for the slot.
    Pick(Pick),
    /// The copy button: the planner's copy goes into the hand, and the window closes.
    Copy,
    /// The export button: the planner's string window opens (see `string_window`).
    Export,
    /// The delete button: the planner goes, and the window closes.
    Delete,
    /// Close the window.
    Close,
}

/// The planner window's state. `info` is the last answer (`plw`) for `slot`; `tab`, `list_open`, `scroll`, `edit` and
/// the measured widths are the window's own. `slots` is the character's number of main slots, which sets the height.
/// Nothing is shown as changed until the answer to an edit comes.
#[derive(Debug, Clone)]
pub struct Open {
    /// The planner's main slot.
    pub slot: i32,
    /// The planner's item name (the title, and the dialog's picture).
    pub item: String,
    pub info: PlannerInfo,
    /// The character's number of main slots.
    pub slots: u32,
    /// The tab of a deconstruction planner's lists.
    pub tab: Tab,
    /// Whether the tiles' drop-down list is open.
    pub list_open: bool,
    /// The first row in view of the lists or the mappings (0 at the top).
    pub scroll: usize,
    /// The dialog, when it is open.
    pub edit: Option<Edit>,
    /// The widths of the texts the places depend on, in interface pixels, set by `measure` (0 until then): the name, the
    /// "Trees/rocks only" text, and the two switch words.
    pub name_w: f64,
    pub trees_w: f64,
    pub whitelist_w: f64,
    pub blacklist_w: f64,
    /// The planner's path in a book (see `Command::BookOpen`): empty for the planner in `slot` itself.
    pub path: Vec<u32>,
}

impl Open {
    /// The window for the planner in `slot` as `info` says, with the item `item` and the character's `slots` main slots.
    /// The tab is the entities, the list is closed and nothing is scrolled.
    pub fn new(info: PlannerInfo, item: String, slots: u32) -> Self {
        Self {
            slot: info.slot,
            path: Vec::new(),
            item,
            slots,
            info,
            tab: Tab::Entities,
            list_open: false,
            scroll: 0,
            edit: None,
            name_w: 0.0,
            trees_w: 0.0,
            whitelist_w: 0.0,
            blacklist_w: 0.0,
        }
    }

    /// The window's place on the screen with the character's slots (see [`place`]).
    pub fn window(&self, screen: (u32, u32), ui_scale: f64) -> Place {
        place(screen, ui_scale, self.slots)
    }

    /// Whether the planner is an upgrade planner (its body is the mappings).
    pub fn is_upgrade(&self) -> bool {
        matches!(self.info.body, PlannerBody::Upgrade(_))
    }

    /// The rectangle of what a picker for `pick` is over, in the window's interface pixels (for an icon, the dialog's).
    /// None when the place is not in view, or for an icon with no dialog open.
    pub fn pick_rect(&self, pick: Pick) -> Option<[f64; 4]> {
        match pick {
            Pick::Entity(n) | Pick::Tile(n) => self.slot_rect(n, None),
            Pick::Map(n, side) => self.slot_rect(n, Some(side)),
            Pick::Icon(n) => self.edit.is_some().then(|| edit_icon(n)),
        }
    }

    /// The deconstruction planner's settings, when it is one.
    pub fn plan(&self) -> Option<&DeconstructionPlan> {
        match &self.info.body {
            PlannerBody::Deconstruction(plan) => Some(plan),
            PlannerBody::Upgrade(_) => None,
        }
    }

    /// The upgrade planner's mappings (none for a deconstruction planner).
    pub fn mappings(&self) -> &[Mapping] {
        match &self.info.body {
            PlannerBody::Upgrade(maps) => maps,
            PlannerBody::Deconstruction(_) => &[],
        }
    }

    /// The name as it is drawn: the planner's label, or the item's name when it has none.
    pub fn name_text(&self, words: &Words) -> String {
        if self.info.name.is_empty() { words.item(&self.item).to_string() } else { self.info.name.clone() }
    }

    /// The name's width as the header shows it: its measured width, at most the room the name has.
    fn name_shown(&self) -> f64 {
        self.name_w.min(NAME_ROOM)
    }

    /// Measures the texts the places depend on (see the widths). The window calls this before each drawing.
    pub fn measure(&mut self, ui: &mut Ui, gui: &GuiDb, words: &Words) {
        let name = self.name_text(words);
        self.name_w = name_font(gui).map_or(0.0, |(font, size)| f64::from(ui.text_width(font, size, &name)));
        let trees = words.ui("gui-deconstruction", "trees-and-rocks-only");
        self.trees_w = gui
            .checkbox
            .as_ref()
            .and_then(|c| gui.fonts.get(&c.font))
            .map_or(0.0, |f| f64::from(ui.text_width(f, f.size, trees)));
        let bold = gui.switch.as_ref().and_then(|s| gui.fonts.get(&s.active_font));
        let mut word = |text: &str| bold.map_or(0.0, |f| f64::from(ui.text_width(f, f.size, text)));
        self.whitelist_w = word(words.ui("gui-deconstruction", "whitelist"));
        self.blacklist_w = word(words.ui("gui-deconstruction", "blacklist"));
    }

    /// The rows the current list or the mappings take, from the last used place (see [`deconstruction_rows`] and
    /// [`upgrade_rows`]). Rows past the window's view are scrolled to.
    pub fn rows(&self) -> usize {
        if self.is_upgrade() { upgrade_rows(self.last_mapping()) } else { deconstruction_rows(self.last_place()) }
    }

    /// The rows the window shows at once: five of the lists, eight of the mappings.
    fn visible(&self) -> usize {
        if self.is_upgrade() { MAP_VISIBLE } else { LIST_VISIBLE }
    }

    /// The most the window can scroll: the rows that are not in view.
    pub fn max_scroll(&self) -> usize {
        self.rows().saturating_sub(self.visible())
    }

    /// The last used place of the current list: the highest index of its filters (0 with none). The bridge sends
    /// only the filters that are set, so a last place that was emptied is not counted.
    fn last_place(&self) -> u32 {
        let Some(plan) = self.plan() else { return 0 };
        match self.tab {
            Tab::Entities => plan.entities.iter().map(|(i, _)| *i).max().unwrap_or(0),
            Tab::Tiles => plan.tiles.iter().map(|(i, _)| *i).max().unwrap_or(0),
        }
    }

    /// The last used mapping: the highest index of the upgrade planner's mappings (0 with none).
    fn last_mapping(&self) -> u32 {
        self.mappings().iter().map(|m| m.index).max().unwrap_or(0)
    }

    /// The number of places in a row of the current list: ten for a deconstruction planner, four for an upgrade one.
    fn per_row(&self) -> usize {
        if self.is_upgrade() { MAP_PER_ROW } else { SLOTS_PER_ROW }
    }

    /// The first place in view: the first one of the scrolled rows (1 at the top).
    pub fn first_place(&self) -> u32 {
        (self.scroll * self.per_row() + 1) as u32
    }

    /// The place's slot in the window (interface pixels), or None when it isn't in view. A deconstruction planner's
    /// places are given with `side` None; an upgrade planner's mappings with their side ("From" or "To").
    pub fn slot_rect(&self, place: u32, side: Option<MapSide>) -> Option<[f64; 4]> {
        if place == 0 {
            return None;
        }
        let i = (place - 1) as usize;
        let rows = self.rows();
        match (self.is_upgrade(), side) {
            (false, None) => {
                let (row, column) = (i / SLOTS_PER_ROW, i % SLOTS_PER_ROW);
                if row < self.scroll || row >= self.scroll + LIST_VISIBLE || row >= rows {
                    return None;
                }
                Some([CONTENT_X + SLOT * column as f64, LIST_SLOTS_TOP + SLOT * (row - self.scroll) as f64, SLOT, SLOT])
            }
            (true, Some(side)) => {
                let (row, pair) = (i / MAP_PER_ROW, i % MAP_PER_ROW);
                if row < self.scroll || row >= self.scroll + MAP_VISIBLE || row >= rows {
                    return None;
                }
                let x = pair_x(pair) + if side == MapSide::To { SLOT } else { 0.0 };
                Some([x, MAP_SLOTS_TOP + SLOT * (row - self.scroll) as f64, SLOT, SLOT])
            }
            _ => None,
        }
    }

    /// The rectangle a hit's tooltip is over, in the window's interface pixels: a header button, a main slot, a place, or
    /// a row of the open drop-down. None for the other hits.
    pub fn hit_rect(&self, hit: Hit) -> Option<[f64; 4]> {
        match hit {
            Hit::Copy => Some([COPY_X, BUTTON_TOP, BUTTON, BUTTON]),
            Hit::Export => Some([EXPORT_X, BUTTON_TOP, BUTTON, BUTTON]),
            Hit::Delete => Some([DELETE_X, BUTTON_TOP, BUTTON, BUTTON]),
            Hit::Main(n) => Some(main_slot(n)),
            Hit::Entity(n) | Hit::Tile(n) => self.slot_rect(n, None),
            Hit::Map(n, side) => self.slot_rect(n, Some(side)),
            Hit::Row(k) => Some(Self::list_rect(k)),
            _ => None,
        }
    }

    /// The rectangle of a part for the script's mouse, with whether it is in the dialog (then in the dialog's pixels, else
    /// the window's). The dialog's parts are its own; the others are the window's, as [`Open::hit_rect`] has them, and the
    /// tick box, the tabs, the switches' words and the drop-down are as they are drawn.
    pub fn part_rect(&self, part: Hit) -> Option<([f64; 4], bool)> {
        match part {
            Hit::EditClose => Some((EDIT_CLOSE, true)),
            Hit::EditName => Some((EDIT_NAME, true)),
            Hit::EditText => Some((EDIT_TEXT, true)),
            Hit::EditIcon(n) => Some((edit_icon(n), true)),
            Hit::Confirm => Some((EDIT_CONFIRM, true)),
            Hit::Close => Some((CLOSE_BOX, false)),
            Hit::Pencil => Some((self.pencil_rect(), false)),
            Hit::Name => Some((self.name_rect(), false)),
            Hit::Trees => Some((self.trees_rect(), false)),
            Hit::Tab(tab) => {
                TABS.iter().find(|(t, _, _)| *t == tab).map(|(_, x, w)| ([*x, TAB_TOP, *w, TAB_HEIGHT], false))
            }
            Hit::Switch(blacklist) => {
                Some((if blacklist { self.blacklist_rect() } else { self.whitelist_rect() }, false))
            }
            Hit::Dropdown => Some((DROPDOWN, false)),
            Hit::Row(k) => Some((Self::list_rect(k), false)),
            other => self.hit_rect(other).map(|rect| (rect, false)),
        }
    }

    /// What a hit's tooltip shows: a header button's text, the character's item in a main slot (as the character's window
    /// shows it), a filled place's name by its key (see [`key_subject`]), or a drop-down row's description. `main` is the
    /// character's main slots. None for a place with nothing in it.
    pub fn tip_subject(&self, hit: Hit, words: &Words, main: &[Slot]) -> Option<Subject> {
        match hit {
            Hit::Copy | Hit::Export | Hit::Delete => {
                header_tip(hit).map(|key| Subject::Text(words.ui("gui", key).to_string()))
            }
            Hit::Main(n) => {
                main.get((n as usize).checked_sub(1)?)?.as_ref().map(|(item, _)| Subject::Item(item.clone()))
            }
            Hit::Entity(n) => key_subject(&self.choice(Pick::Entity(n)).0?, words),
            Hit::Tile(n) => key_subject(&self.choice(Pick::Tile(n)).0?, words),
            Hit::Map(n, side) => key_subject(&self.choice(Pick::Map(n, side)).0?, words),
            Hit::Row(k) => {
                // A missing word comes back as its key, which is then no text.
                let key = format!("{}-description", mode_key(*TILE_MODES.get(k)?));
                let text = words.ui("deconstruction-tile-mode", &key);
                (text != key).then(|| Subject::Text(text.to_string()))
            }
            _ => None,
        }
    }

    /// Moves the scroll by `steps` rows (positive up, towards the top), within the rows that are not in view. Nothing
    /// while the dialog is open.
    pub fn wheel(&mut self, steps: i32) {
        if self.edit.is_some() {
            return;
        }
        let next = self.scroll as i64 - i64::from(steps);
        self.scroll = next.clamp(0, self.max_scroll() as i64) as usize;
    }

    /// The answer to a `plw` (`info`). An answer for another slot changes nothing and keeps the window open (true). For
    /// this slot, a missing planner closes it (false); else the tab, the list and the dialog stay, the scroll is kept
    /// within the rows, and the window shows the answer (true).
    pub fn answer(&mut self, info: PlannerInfo) -> bool {
        if info.slot != self.slot {
            return true;
        }
        if info.missing {
            return false;
        }
        self.info = info;
        self.scroll = self.scroll.min(self.max_scroll());
        true
    }

    /// The whitelist word's press place: the word, 20 high from y 192.
    fn whitelist_rect(&self) -> [f64; 4] {
        [CONTENT_X, WORD_TOP, self.whitelist_w, WORD_HEIGHT]
    }

    /// The switch's place (32 by 16), after the whitelist word and 4.
    fn switch_rect(&self) -> [f64; 4] {
        [CONTENT_X + self.whitelist_w + SWITCH_GAP, SWITCH_TOP, SWITCH_W, SWITCH_H]
    }

    /// The blacklist word's place, after the switch and 4.
    fn blacklist_rect(&self) -> [f64; 4] {
        [self.switch_rect()[0] + SWITCH_W + SWITCH_GAP, WORD_TOP, self.blacklist_w, WORD_HEIGHT]
    }

    /// The "Trees/rocks only" press place: the box and its text, 18 high.
    fn trees_rect(&self) -> [f64; 4] {
        [CONTENT_X, TREES_HIT_TOP, TREES_TEXT_X - CONTENT_X + self.trees_w, TREES_HIT_HEIGHT]
    }

    /// The name's press place (the text) and the pencil's.
    fn name_rect(&self) -> [f64; 4] {
        [CONTENT_X, NAME_TOP, self.name_shown(), NAME_HEIGHT]
    }

    fn pencil_rect(&self) -> [f64; 4] {
        [CONTENT_X + self.name_shown() + PENCIL_GAP, PENCIL_TOP, PENCIL, PENCIL]
    }

    /// The row `k` of the open drop-down list (in window pixels), when it is open.
    fn list_rect(k: usize) -> [f64; 4] {
        [DROPDOWN[0], LIST_TOP + LIST_ROW * k as f64, DROPDOWN[2], LIST_ROW]
    }

    /// The trees-and-rocks flag of the deconstruction planner (false for an upgrade planner).
    fn trees_only(&self) -> bool {
        self.plan().is_some_and(|p| p.trees_only)
    }

    /// Whether the current tab's switch and slots are greyed: trees and rocks only is on, or the tiles' mode is never.
    fn greyed(&self) -> bool {
        let Some(plan) = self.plan() else { return false };
        plan.trees_only || (self.tab == Tab::Tiles && plan.tile_mode == TileMode::Never)
    }

    /// Whether the current tab's switch is on the blacklist.
    fn blacklist(&self) -> bool {
        self.plan().is_some_and(|p| match self.tab {
            Tab::Entities => p.entity_blacklist,
            Tab::Tiles => p.tile_blacklist,
        })
    }

    /// The entity filter at `n`, if it is set.
    fn entity_filter(&self, n: u32) -> Option<&PlannerFilter> {
        self.plan()?.entities.iter().find(|(i, _)| *i == n).map(|(_, f)| f)
    }

    /// The tile filter at `n`, if it is set.
    fn tile_filter(&self, n: u32) -> Option<&str> {
        self.plan()?.tiles.iter().find(|(i, _)| *i == n).map(|(_, name)| name.as_str())
    }

    /// One side of the mapping at `n`, if it is set.
    fn mapping_thing(&self, n: u32, side: MapSide) -> Option<&MapThing> {
        let mapping = self.mappings().iter().find(|m| m.index == n)?;
        match side {
            MapSide::From => mapping.from.as_ref(),
            MapSide::To => mapping.to.as_ref(),
        }
    }

    /// The hit at a point of the screen, for the window placed by `screen` and `ui_scale`: the open list first, then
    /// the dialog (nothing behind it is hit), then the window. None outside all of them.
    pub fn hit(&self, point: (f64, f64), screen: (u32, u32), ui_scale: f64) -> Option<Hit> {
        let p = to_window(self.window(screen, ui_scale), point);
        if self.list_open
            && self.tab == Tab::Tiles
            && let Some(k) = (0..TILE_MODES.len()).find(|k| inside(Self::list_rect(*k), p))
        {
            return Some(Hit::Row(k));
        }
        if self.edit.is_some() {
            return edit_hit(to_window(edit_place(screen, ui_scale), point));
        }
        self.window_hit(p)
    }

    /// The hit at a point of the window (interface pixels), with the dialog closed.
    fn window_hit(&self, p: (f64, f64)) -> Option<Hit> {
        let (_, right) = panels(self.slots);
        let frame = [0.0, 0.0, WIDTH, frame_height(self.slots)];
        if !inside(frame, p) {
            return None;
        }
        if inside(CLOSE_BOX, p) {
            return Some(Hit::Close);
        }
        if let Some(n) = (1..=self.slots).find(|n| inside(main_slot(*n), p)) {
            return Some(Hit::Main(n));
        }
        if inside(self.name_rect(), p) {
            return Some(Hit::Name);
        }
        if inside(self.pencil_rect(), p) {
            return Some(Hit::Pencil);
        }
        for (rect, hit) in [
            ([COPY_X, BUTTON_TOP, BUTTON, BUTTON], Hit::Copy),
            ([EXPORT_X, BUTTON_TOP, BUTTON, BUTTON], Hit::Export),
            ([DELETE_X, BUTTON_TOP, BUTTON, BUTTON], Hit::Delete),
        ] {
            if inside(rect, p) {
                return Some(hit);
            }
        }
        if !inside(right, p) {
            return None;
        }
        let hit = if self.is_upgrade() { self.mapping_hit(p) } else { self.list_hit(p) };
        hit.or(Some(Hit::Panel))
    }

    /// The hit in a deconstruction planner's right panel: the tick, the tabs, the switch row, the drop-down and the
    /// list's slots in view. None elsewhere.
    fn list_hit(&self, p: (f64, f64)) -> Option<Hit> {
        self.plan()?;
        if inside(self.trees_rect(), p) {
            return Some(Hit::Trees);
        }
        for (tab, x, w) in TABS {
            if inside([x, TAB_TOP, w, TAB_HEIGHT], p) {
                return Some(Hit::Tab(tab));
            }
        }
        if self.tab == Tab::Tiles && inside(DROPDOWN, p) {
            return Some(Hit::Dropdown);
        }
        if inside(self.whitelist_rect(), p) {
            return Some(Hit::Switch(false));
        }
        if inside(self.switch_rect(), p) {
            return Some(Hit::Switch(!self.blacklist()));
        }
        if inside(self.blacklist_rect(), p) {
            return Some(Hit::Switch(true));
        }
        for place in self.visible_places() {
            if self.slot_rect(place, None).is_some_and(|r| inside(r, p)) {
                return Some(match self.tab {
                    Tab::Entities => Hit::Entity(place),
                    Tab::Tiles => Hit::Tile(place),
                });
            }
        }
        None
    }

    /// The places of a deconstruction planner's list in view, in order.
    fn visible_places(&self) -> Vec<u32> {
        let first = self.first_place();
        (first..first + (LIST_VISIBLE * SLOTS_PER_ROW) as u32).collect()
    }

    /// The hit in an upgrade planner's frame: the "From" or "To" slot of a mapping in view. None elsewhere.
    fn mapping_hit(&self, p: (f64, f64)) -> Option<Hit> {
        let first = self.first_place();
        let last = first + (MAP_VISIBLE * MAP_PER_ROW) as u32;
        (first..last).find_map(|n| {
            [MapSide::From, MapSide::To]
                .into_iter()
                .find(|side| self.slot_rect(n, Some(*side)).is_some_and(|r| inside(r, p)))
                .map(|side| Hit::Map(n, side))
        })
    }

    /// What a press does, for the hit under the mouse (see [`Hit`]), by `button`. An open list closes on any press
    /// outside it, and that press does nothing else. With the dialog open, only its parts act.
    pub fn press(&mut self, hit: Option<Hit>, button: MouseButton) -> Outcome {
        if self.list_open && !matches!(hit, Some(Hit::Row(_))) {
            self.list_open = false;
            return Outcome::Nothing;
        }
        if self.edit.is_some() {
            return self.press_edit(hit, button);
        }
        let left = button == MouseButton::Left;
        match hit {
            Some(Hit::Main(n)) => Outcome::Main(n),
            Some(Hit::Close) if left => Outcome::Close,
            Some(Hit::Pencil | Hit::Name) if left => {
                self.edit = Some(Edit::new(&self.info));
                Outcome::Nothing
            }
            Some(Hit::Copy) if left => Outcome::Copy,
            Some(Hit::Export) if left => Outcome::Export,
            Some(Hit::Delete) if left => Outcome::Delete,
            Some(Hit::Trees) if left => match self.plan() {
                Some(plan) => Outcome::Set(PlannerChange::TreesOnly(!plan.trees_only)),
                None => Outcome::Nothing,
            },
            Some(Hit::Tab(tab)) if left => {
                self.tab = tab;
                self.scroll = 0;
                self.list_open = false;
                Outcome::Nothing
            }
            Some(Hit::Switch(blacklist)) if left => self.press_switch(blacklist),
            Some(Hit::Dropdown) if left => {
                if self.tab == Tab::Tiles && !self.trees_only() {
                    self.list_open = true;
                }
                Outcome::Nothing
            }
            Some(Hit::Row(k)) => {
                self.list_open = false;
                if left { self.press_mode(k) } else { Outcome::Nothing }
            }
            Some(Hit::Entity(n)) => self.press_entity(n, left),
            Some(Hit::Tile(n)) => self.press_tile(n, left),
            Some(Hit::Map(n, side)) => self.press_map(n, side, left),
            _ => Outcome::Nothing,
        }
    }

    /// A press on the current tab's switch: a change to the other value, unless the switch is greyed or already there.
    fn press_switch(&self, blacklist: bool) -> Outcome {
        let Some(plan) = self.plan() else { return Outcome::Nothing };
        if self.greyed() {
            return Outcome::Nothing;
        }
        match self.tab {
            Tab::Entities if plan.entity_blacklist != blacklist => {
                Outcome::Set(PlannerChange::EntityBlacklist(blacklist))
            }
            Tab::Tiles if plan.tile_blacklist != blacklist => Outcome::Set(PlannerChange::TileBlacklist(blacklist)),
            _ => Outcome::Nothing,
        }
    }

    /// A row of the tiles' drop-down: the mode, unless it is the one already set.
    fn press_mode(&self, k: usize) -> Outcome {
        let Some(plan) = self.plan() else { return Outcome::Nothing };
        if plan.trees_only || TILE_MODES[k] == plan.tile_mode {
            return Outcome::Nothing;
        }
        Outcome::Set(PlannerChange::TileMode(TILE_MODES[k]))
    }

    /// A press on an entity filter's place: a left press picks it, a right press empties it (if it is set). Nothing
    /// while trees and rocks only is on.
    fn press_entity(&self, n: u32, left: bool) -> Outcome {
        if self.plan().is_none() || self.trees_only() {
            return Outcome::Nothing;
        }
        if left {
            Outcome::Pick(Pick::Entity(n))
        } else if self.entity_filter(n).is_some() {
            Outcome::Set(PlannerChange::EntityFilter { index: n, filter: None })
        } else {
            Outcome::Nothing
        }
    }

    /// A press on a tile filter's place: as an entity's, and nothing while the tiles are greyed.
    fn press_tile(&self, n: u32, left: bool) -> Outcome {
        if self.plan().is_none() || self.greyed() {
            return Outcome::Nothing;
        }
        if left {
            Outcome::Pick(Pick::Tile(n))
        } else if self.tile_filter(n).is_some() {
            Outcome::Set(PlannerChange::TileFilter { index: n, name: None })
        } else {
            Outcome::Nothing
        }
    }

    /// A press on a mapping's side: a left press picks it, a right press empties it (if it is set).
    fn press_map(&self, n: u32, side: MapSide, left: bool) -> Outcome {
        if left {
            Outcome::Pick(Pick::Map(n, side))
        } else if self.mapping_thing(n, side).is_some() {
            Outcome::Set(PlannerChange::Mapping { index: n, side, thing: None })
        } else {
            Outcome::Nothing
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
            Some(Hit::EditIcon(n)) if left => Outcome::Pick(Pick::Icon(n)),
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
        Outcome::Set(PlannerChange::Label { name: edit.name.text, text: edit.text.text, icons: edit.icons })
    }

    /// Escape: the open list closes, else the dialog is dropped, else the window closes.
    pub fn escape(&mut self) -> Outcome {
        if self.list_open {
            self.list_open = false;
            Outcome::Nothing
        } else if self.edit.is_some() {
            self.edit = None;
            Outcome::Nothing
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

    /// Sets the dialog's icon `index` (1 to 4) to `icon`, or empties it. Its index is `index`; the icons stay in order.
    /// Nothing without the dialog or for another index.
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

    /// The key and the quality the place holds, for the picker of `pick`. An entity filter with no quality, and a
    /// "From" side, are any quality; a "To" side with none is normal. An empty place has no key.
    pub fn choice(&self, pick: Pick) -> (Option<String>, Option<Spec>) {
        match pick {
            Pick::Entity(n) => match self.entity_filter(n) {
                Some(filter) => (Some(signal_key("entity", &filter.name)), Some(filter_spec(filter.spec.as_ref()))),
                None => (None, Some(Spec::Any)),
            },
            Pick::Tile(n) => (self.tile_filter(n).map(|name| signal_key("tile", name)), None),
            Pick::Map(n, side) => match self.mapping_thing(n, side) {
                Some(thing) => (Some(signal_key(&thing.kind, &thing.name)), Some(thing_spec(thing, side))),
                None => (
                    None,
                    Some(match side {
                        MapSide::From => Spec::Any,
                        MapSide::To => normal_spec(),
                    }),
                ),
            },
            Pick::Icon(n) => {
                let icon = self.edit.as_ref().and_then(|e| icon_in(&e.icons, n));
                (icon.map(|i| signal_key(&i.kind, &i.name)), None)
            }
        }
    }

    /// What a pick sets: the entity or tile `key` (`entity/NAME`, `tile/NAME`) or the mapping's `key` (`entity/NAME` or
    /// `item/NAME`) with the quality `spec` the bar chose. With no `spec` (no quality bar) an entity filter or a "From"
    /// is normal with "="; `Spec::Any` is no quality; a "To" has its quality without a comparator, and none when it is
    /// normal. None for a key of the wrong kind, and for an icon.
    pub fn chosen(&self, pick: Pick, key: &str, spec: Option<&Spec>) -> Option<PlannerChange> {
        let (kind, name) = signal_parts(key)?;
        match pick {
            Pick::Entity(n) if kind == "entity" => Some(PlannerChange::EntityFilter {
                index: n,
                filter: Some(PlannerFilter { name: name.into(), spec: entity_spec(spec) }),
            }),
            Pick::Tile(n) if kind == "tile" => Some(PlannerChange::TileFilter { index: n, name: Some(name.into()) }),
            Pick::Map(n, side) if kind == "entity" || kind == "item" => {
                let thing = match side {
                    MapSide::From => {
                        let (quality, comparator) = match spec {
                            None => (Some(NORMAL.to_string()), Some(EQUAL.to_string())),
                            Some(Spec::Any) => (None, None),
                            Some(Spec::Is { quality, comparator }) => (Some(quality.clone()), Some(comparator.clone())),
                        };
                        MapThing { kind: kind.into(), name: name.into(), quality, comparator }
                    }
                    MapSide::To => {
                        let quality = match spec {
                            Some(Spec::Is { quality, .. }) if quality != NORMAL => Some(quality.clone()),
                            _ => None,
                        };
                        MapThing { kind: kind.into(), name: name.into(), quality, comparator: None }
                    }
                };
                Some(PlannerChange::Mapping { index: n, side, thing: Some(thing) })
            }
            _ => None,
        }
    }
}

/// Whether the character's main slot `slot` (the planner's, 1 and up) still holds an item named `item`. The window
/// closes when it doesn't: its planner has gone from the slot.
pub fn slot_holds(main: &[Slot], slot: i32, item: &str) -> bool {
    slot.checked_sub(1)
        .and_then(|i| main.get(i as usize))
        .and_then(Option::as_ref)
        .is_some_and(|(held, _)| held.name() == item)
}

/// The line the window writes for each answer it takes (`planner window: slot N d|u ...`), which the cases check: the
/// planner's settings and its icons, its name. Every field is there, an empty one with nothing after its `=`, and the
/// lists are in the order of their places, joined by commas. A filter is `N:name`, with `/quality/comparator` when it has
/// a quality; a tile is `N:name`; a mapping is `N:from>to`, where a side is its name (with `/quality/comparator` for a
/// "From" with a quality, `/quality` for a "To") and `-` when it is empty.
pub fn log_line(info: &PlannerInfo) -> String {
    let body = match &info.body {
        PlannerBody::Deconstruction(plan) => {
            let mut entities = plan.entities.clone();
            entities.sort_by_key(|(n, _)| *n);
            let mut tiles = plan.tiles.clone();
            tiles.sort_by_key(|(n, _)| *n);
            format!(
                "d trees={} em={} tm={} ts={} ef={} tf={}",
                u8::from(plan.trees_only),
                u8::from(plan.entity_blacklist),
                u8::from(plan.tile_blacklist),
                TILE_MODES.iter().position(|m| *m == plan.tile_mode).unwrap_or(0),
                joined(entities.iter().map(|(n, filter)| format!("{n}:{}", filter_text(filter)))),
                joined(tiles.iter().map(|(n, name)| format!("{n}:{name}"))),
            )
        }
        PlannerBody::Upgrade(maps) => {
            let mut maps = maps.clone();
            maps.sort_by_key(|m| m.index);
            let shown =
                maps.iter().map(|m| format!("{}:{}>{}", m.index, side_text(m.from.as_ref()), side_text(m.to.as_ref())));
            format!("u maps={}", joined(shown))
        }
    };
    let mut icons = info.icons.clone();
    icons.sort_by_key(|i| i.index);
    let icons = joined(icons.iter().map(|i| format!("{}:{}", i.index, signal_key(&i.kind, &i.name))));
    format!("planner window: slot {} {body} ic={icons} name={:?}", info.slot, info.name)
}

/// The list's entries joined by commas, as the log line shows them.
fn joined(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

/// An entity filter as the log line shows it: its name, with its quality and comparator when it has a quality.
fn filter_text(filter: &PlannerFilter) -> String {
    match &filter.spec {
        None => filter.name.clone(),
        Some((quality, comparator)) => format!("{}/{quality}/{comparator}", filter.name),
    }
}

/// A mapping's side as the log line shows it: `-` when empty, else its name with its quality (and comparator).
fn side_text(thing: Option<&MapThing>) -> String {
    match thing {
        None => "-".into(),
        Some(thing) => match (&thing.quality, &thing.comparator) {
            (Some(quality), Some(comparator)) => format!("{}/{quality}/{comparator}", thing.name),
            (Some(quality), None) => format!("{}/{quality}", thing.name),
            (None, _) => thing.name.clone(),
        },
    }
}

/// The window's height for the character's `slots` main slots: 459 with nine rows, 40 more for each further row.
pub fn frame_height(slots: u32) -> f64 {
    let rows = (slots as usize).div_ceil(SLOTS_PER_ROW).max(CHARACTER_ROWS);
    HEIGHT + ROW_GROWTH * (rows - CHARACTER_ROWS) as f64
}

/// The window's place on the screen for the character's `slots` main slots: its rectangle and its scale. The scale is
/// `ui_scale` unless the window would not fit the screen; the window is in the middle.
pub fn place(screen: (u32, u32), ui_scale: f64, slots: u32) -> Place {
    let height = frame_height(slots);
    let scale = ui_scale.min(f64::from(screen.0) / WIDTH).min(f64::from(screen.1) / height);
    centred(WIDTH, height, screen, scale)
}

/// The dialog's place on the screen: its rectangle and its scale, in the middle.
pub fn edit_place(screen: (u32, u32), ui_scale: f64) -> Place {
    let scale = ui_scale.min(f64::from(screen.0) / EDIT_WIDTH).min(f64::from(screen.1) / EDIT_HEIGHT);
    centred(EDIT_WIDTH, EDIT_HEIGHT, screen, scale)
}

/// The left and the right panel's rectangles (interface pixels) for the character's `slots`.
pub fn panels(slots: u32) -> ([f64; 4], [f64; 4]) {
    let height = frame_height(slots) - PANEL_TOP - PANEL_BOTTOM;
    ([LEFT_X, PANEL_TOP, PANEL_WIDTH, height], [RIGHT_X, PANEL_TOP, PANEL_WIDTH, height])
}

/// The character's main slot `n` (1 and up), ten to a row from (24, 77).
pub fn main_slot(n: u32) -> [f64; 4] {
    let i = n.saturating_sub(1) as usize;
    [CHARACTER_X + SLOT * (i % SLOTS_PER_ROW) as f64, CHARACTER_TOP + SLOT * (i / SLOTS_PER_ROW) as f64, SLOT, SLOT]
}

/// The rows a deconstruction planner's list shows, from its last used place `last`: `max(3, ceil(n / 10) + 1)`.
pub fn deconstruction_rows(last: u32) -> usize {
    (last.div_ceil(SLOTS_PER_ROW as u32) as usize + 1).max(3)
}

/// The rows an upgrade planner shows, from its last used mapping `last`: `max(4, ceil(n / 4) + 1)`.
pub fn upgrade_rows(last: u32) -> usize {
    (last.div_ceil(MAP_PER_ROW as u32) as usize + 1).max(4)
}

/// The x of a mapping pair's "From" slot (0 to 3 across the frame).
fn pair_x(pair: usize) -> f64 {
    CONTENT_X + PAIR_STEP * pair as f64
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

/// The place of the dialog's icon slot `n` (1 to 4), in dialog pixels.
pub(crate) fn edit_icon(n: u32) -> [f64; 4] {
    [EDIT_ICONS_X + SLOT * (n - 1) as f64, EDIT_ICONS_TOP, SLOT, SLOT]
}

/// The quality spec of an entity filter: no quality is any quality.
fn filter_spec(spec: Option<&(String, String)>) -> Spec {
    match spec {
        None => Spec::Any,
        Some((quality, comparator)) => Spec::Is { quality: quality.clone(), comparator: comparator.clone() },
    }
}

/// The quality spec a mapping's side shows: a "From" with no quality is any quality, a "To" with none is normal.
fn thing_spec(thing: &MapThing, side: MapSide) -> Spec {
    match side {
        MapSide::From => match &thing.quality {
            None => Spec::Any,
            Some(quality) => Spec::Is {
                quality: quality.clone(),
                comparator: thing.comparator.clone().unwrap_or_else(|| EQUAL.into()),
            },
        },
        MapSide::To => {
            Spec::Is { quality: thing.quality.clone().unwrap_or_else(|| NORMAL.into()), comparator: EQUAL.into() }
        }
    }
}

/// The normal quality with "=", the spec of a "To" with no quality.
fn normal_spec() -> Spec {
    Spec::Is { quality: NORMAL.into(), comparator: EQUAL.into() }
}

/// The wire quality of an entity filter's spec: None is no quality (`None`), any quality is `Spec::Any`.
fn entity_spec(spec: Option<&Spec>) -> Option<(String, String)> {
    match spec {
        None => Some((NORMAL.into(), EQUAL.into())),
        Some(Spec::Any) => None,
        Some(Spec::Is { quality, comparator }) => Some((quality.clone(), comparator.clone())),
    }
}

/// The group every tile is in: the tiles have no tab row, so their picker is one group.
const TILES_GROUP: &str = "tiles";

/// The picker source a pick's list is: an entity filter's, a tile filter's, or a side of an upgrade. An icon's is the
/// signal picker, which the dialog's icons share with the blueprint window.
pub fn source_of(pick: Pick) -> Source {
    match pick {
        Pick::Entity(_) => Source::PlannerEntities,
        Pick::Tile(_) => Source::PlannerTiles,
        Pick::Map(_, MapSide::From) => Source::UpgradeFrom,
        Pick::Map(_, MapSide::To) => Source::UpgradeTo,
        Pick::Icon(_) => Source::Signals,
    }
}

/// The pick a picker of `source` is for, at its slot `slot` (the place, or the icon's number). None for the sources of
/// the interface (items, targets, fluids).
pub fn pick_of(source: Source, slot: u32) -> Option<Pick> {
    match source {
        Source::PlannerEntities => Some(Pick::Entity(slot)),
        Source::PlannerTiles => Some(Pick::Tile(slot)),
        Source::UpgradeFrom => Some(Pick::Map(slot, MapSide::From)),
        Source::UpgradeTo => Some(Pick::Map(slot, MapSide::To)),
        Source::Signals => Some(Pick::Icon(slot)),
        Source::Items | Source::Targets | Source::Fluids => None,
    }
}

/// The places a picker for `pick` lists, keyed as it chooses (see [`Open::chosen`]): the entities as `entity/NAME`, the
/// tiles as `tile/NAME` all in one group, and a side's upgrade choices for `other` (the key of the other side, when it
/// has one; see [`PlannerDb::upgrade_choices`] and `quality`). Nothing for an icon.
pub fn places(pick: Pick, db: &PlannerDb, other: Option<&str>, quality: bool) -> Vec<ItemPlace> {
    match pick {
        Pick::Entity(_) => db
            .entities
            .iter()
            .map(|place| ItemPlace { name: signal_key("entity", &place.name), ..place.clone() })
            .collect(),
        Pick::Tile(_) => db
            .tiles
            .iter()
            .map(|place| ItemPlace {
                name: signal_key("tile", &place.name),
                group: TILES_GROUP.into(),
                group_order: TILES_GROUP.into(),
                ..place.clone()
            })
            .collect(),
        Pick::Map(..) => db.upgrade_choices(other, quality),
        Pick::Icon(_) => Vec::new(),
    }
}

/// The icon of a list's or a mapping's entry, by its key: the planner's own icons first (entities and tiles), then the
/// item icons. Nothing when there is none.
fn list_icon<'a>(gui: &'a GuiDb, key: &str) -> &'a [Layer] {
    gui.planners.icons.get(key).or_else(|| gui.signal_icons.get(key)).map_or(&[][..], Vec::as_slice)
}

/// The key of a tile mode's word in `[deconstruction-tile-mode]` (its description has `-description` after it).
fn mode_key(mode: TileMode) -> &'static str {
    match mode {
        TileMode::Normal => "normal",
        TileMode::Always => "always",
        TileMode::Never => "never",
        TileMode::Only => "only",
    }
}

/// The word of a tile mode, from the game's `[deconstruction-tile-mode]`.
fn mode_word(words: &Words, mode: TileMode) -> &str {
    words.ui("deconstruction-tile-mode", mode_key(mode))
}

/// The `[gui]` key of a header button's tooltip: the blueprint window's own tooltips for the same buttons.
fn header_tip(hit: Hit) -> Option<&'static str> {
    match hit {
        Hit::Copy => Some("copy-this"),
        Hit::Export => Some("export-to-string"),
        Hit::Delete => Some("destroy-blueprint"),
        _ => None,
    }
}

/// What a place holding the key `key` (`item/NAME`, `entity/NAME` or `tile/NAME`) shows in a tooltip: an item's box, or the
/// name of an entity or a tile in the language. None for another kind.
pub fn key_subject(key: &str, words: &Words) -> Option<Subject> {
    let (kind, name) = signal_parts(key)?;
    match kind {
        "item" => Some(Subject::Item(ItemId::normal(name))),
        "entity" => Some(Subject::Title(words.entity(name).to_string())),
        "tile" => Some(Subject::Title(words.tile(name).to_string())),
        _ => None,
    }
}

/// Draws the planner's window, and its dialog when it is open, into `out`. `place` and `edit` are the windows' places
/// (see [`place`] and [`edit_place`]), `main` the character's main inventory and `stack` the stack the hand has taken
/// out of it. `hit` is what the mouse is over, and `picking` the slot a picker is open for (drawn orange).
#[allow(clippy::too_many_arguments)]
pub fn draw<'a>(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &'a GuiDb,
    words: &Words,
    open: &Open,
    main: &'a [Slot],
    stack: Option<HandStack>,
    place: Place,
    edit: Place,
    hit: Option<Hit>,
    picking: Option<Pick>,
    out: &mut Vec<UiQuad>,
) {
    let window_glow = {
        let mut paint = Paint {
            ui: &mut *ui,
            renderer: &mut *renderer,
            gui,
            words,
            place,
            out: &mut *out,
            glow: None,
            hit,
            picking,
        };
        paint.window(open, main, stack);
        paint.glow
    };
    if let Some(label) = &open.edit {
        let mut paint = Paint {
            ui: &mut *ui,
            renderer: &mut *renderer,
            gui,
            words,
            place: edit,
            out: &mut *out,
            glow: None,
            hit,
            picking,
        };
        paint.dialog(open, label);
        let glow = paint.glow;
        if let Some((look, at)) = glow {
            ui.glow(out, look, at, edit.1);
        }
    }
    if let Some((look, at)) = window_glow {
        ui.glow(out, look, at, place.1);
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
    picking: Option<Pick>,
}

impl<'a> Paint<'a, '_> {
    /// A rectangle (interface pixels) on the screen.
    fn screen(&self, rect: [f64; 4]) -> [f64; 4] {
        to_screen(self.place, rect)
    }

    /// A point (interface pixels) on the screen.
    fn point(&self, x: f64, y: f64) -> [f64; 2] {
        let p = to_screen(self.place, [x, y, 0.0, 0.0]);
        [p[0], p[1]]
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

    /// A text in `font` (its size), at `at` (interface pixels) aligned by `align` on its middle.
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

    /// The window: its frame, title, close button, headers, the character's slots, and the right panel's contents.
    fn window(&mut self, open: &Open, main: &'a [Slot], stack: Option<HandStack>) {
        let gui = self.gui;
        let s = self.place.1;
        let (left, right) = panels(open.slots);
        let window = self.screen([0.0, 0.0, WIDTH, frame_height(open.slots)]);
        inventory::frame(self.ui, self.out, gui, window, &[self.screen(left), self.screen(right)], s);
        if let Some(font) = gui.fonts.get("heading-1") {
            let at = [window[0] + 12.0 * s, window[1] + inventory::TITLE_MIDDLE * s];
            inventory::label(self.ui, self.renderer, self.out, font, at, self.words.item(&open.item), TITLE_COLOUR, s);
        }
        let close = self.screen(CLOSE_BOX);
        inventory::close_button(self.ui, self.out, gui, &mut self.glow, close, self.hit == Some(Hit::Close), s);
        if let Some(frame) = gui.frames.get("subheader_frame") {
            self.plain(&frame.look, [LEFT_X, PANEL_TOP, PANEL_WIDTH, HEADER]);
            self.plain(&frame.look, [RIGHT_X, PANEL_TOP, PANEL_WIDTH, HEADER]);
        }
        let character = self.words.ui("gui", "character").to_string();
        self.heading([CHARACTER_X, CHARACTER_WORD_MIDDLE], &character);
        self.main_slots(open, main, stack);
        self.header(open);
        if open.is_upgrade() {
            self.upgrade(open);
        } else {
            self.deconstruction(open);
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

    /// The right panel's header: the name with its pencil, and the three header buttons.
    fn header(&mut self, open: &Open) {
        let gui = self.gui;
        let words = self.words;
        if let Some((font, size)) = name_font(gui) {
            let room = NAME_ROOM;
            let name = open.name_text(words);
            let ui = &mut *self.ui;
            let shown = fit_name(&name, room, false, |t| f64::from(ui.text_width(font, size, t)));
            let at = [CONTENT_X, NAME_MIDDLE];
            text_in(self.ui, self.renderer, self.out, font, size, self.place, at, Align::Left, TITLE_COLOUR, &shown);
        }
        let pencil = open.pencil_rect();
        if let Some(style) = mini_button(gui) {
            self.plain(&style.normal, pencil);
        }
        if let Some(picture) = gui.sprites.get("rename_icon") {
            let rect = self.screen(pencil);
            inventory::centred(self.ui, self.out, &inventory::fit(picture, PENCIL - 4.0), rect, self.place.1, 1.0);
        }
        let buttons = [
            (COPY_X, "tool_button", "copy", Hit::Copy, false),
            (EXPORT_X, "tool_button", "export_slot", Hit::Export, false),
            (DELETE_X, "tool_button_red", "trash", Hit::Delete, false),
        ];
        for (x, style_name, picture, hit, idle) in buttons {
            let Some(style) = gui.buttons.get(style_name) else { continue };
            let rect = [x, BUTTON_TOP, BUTTON, BUTTON];
            let look = if idle {
                &style.disabled
            } else if self.hit == Some(hit) {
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

    /// A deconstruction planner's right panel: the tick, the tabs, the switch row, the tiles' drop-down and the list.
    fn deconstruction(&mut self, open: &Open) {
        let gui = self.gui;
        let words = self.words;
        let s = self.place.1;
        let Some(plan) = open.plan() else { return };
        let greyed = open.greyed();
        let blacklist = open.blacklist();
        let tab = open.tab;
        // The tick box and its text.
        let trees = plan.trees_only;
        let tick = self.screen(TREES_BOX);
        checkbox(self.ui, self.out, gui, tick, trees, self.hit == Some(Hit::Trees), s);
        if let Some(font) = gui.checkbox.as_ref().and_then(|c| gui.fonts.get(&c.font)) {
            let text = words.ui("gui-deconstruction", "trees-and-rocks-only");
            self.text(font, [TREES_TEXT_X, TREES_MIDDLE], Align::Left, WHITE, text);
        }
        // The tabs, on a dark strip: the current one selected.
        slot_strip(self.ui, self.out, gui, self.place, STRIP);
        for (kind, x, w) in TABS {
            let rect = [x, TAB_TOP, w, TAB_HEIGHT];
            let hovered = self.hit == Some(Hit::Tab(kind));
            if let Some(style) = gui.buttons.get("tab") {
                let look = if kind == tab {
                    &style.selected
                } else if hovered {
                    &style.hovered
                } else {
                    &style.normal
                };
                self.plain(look, rect);
                if let Some(font) = gui.fonts.get(&style.font) {
                    let key = if kind == Tab::Entities { "entities" } else { "tiles" };
                    let colour = if kind == tab {
                        style.font_colours.selected.unwrap_or(WHITE)
                    } else {
                        word_colour(&style.font_colours, false, hovered)
                    };
                    let at = [x + w / 2.0, TAB_TOP + TAB_HEIGHT / 2.0];
                    self.text(font, at, Align::Centre, colour, words.ui("gui-deconstruction", key));
                }
            }
        }
        // The switch row: the whitelist word, the switch and the blacklist word; greyed when the tab is.
        if let Some(style) = gui.switch.as_ref() {
            let hovered = !greyed && self.hit == Some(Hit::Switch(!blacklist));
            let side = if blacklist { Side::Right } else { Side::Left };
            let switch = self.screen(open.switch_rect());
            draw_switch(self.ui, self.out, &mut self.glow, style, switch, s, side, hovered);
            let whitelist = words.ui("gui-deconstruction", "whitelist");
            let at = self.point(CONTENT_X, SWITCH_MIDDLE);
            switch_word(self.ui, self.renderer, self.out, gui, style, at, s, whitelist, !blacklist, greyed);
            let blacklist_word = words.ui("gui-deconstruction", "blacklist");
            let at = self.point(open.blacklist_rect()[0], SWITCH_MIDDLE);
            switch_word(self.ui, self.renderer, self.out, gui, style, at, s, blacklist_word, blacklist, greyed);
        }
        if tab == Tab::Tiles {
            self.dropdown(open);
        }
        // The list's filler and its slots in view.
        let filler = [CONTENT_X, LIST_SLOTS_TOP, 400.0, FILLER_BOTTOM - LIST_SLOTS_TOP];
        slot_strip(self.ui, self.out, gui, self.place, filler);
        let rows = open.rows();
        let last = (open.scroll + LIST_VISIBLE).min(rows);
        for row in open.scroll..last {
            for column in 0..SLOTS_PER_ROW {
                let n = (row * SLOTS_PER_ROW + column + 1) as u32;
                let Some(rect) = open.slot_rect(n, None) else { continue };
                self.list_slot(open, n, rect, greyed);
            }
        }
        // The open list is drawn last, over the slots.
        if open.list_open && tab == Tab::Tiles {
            self.list_rows(open);
        }
    }

    /// The tiles' drop-down: its box with the mode's word and its arrow.
    fn dropdown(&mut self, open: &Open) {
        let gui = self.gui;
        let Some(style) = gui.buttons.get("dropdown_button") else { return };
        let hovered = self.hit == Some(Hit::Dropdown);
        let look = if open.list_open {
            &style.selected
        } else if hovered {
            &style.hovered
        } else {
            &style.normal
        };
        self.plain(look, DROPDOWN);
        let mode = open.plan().map_or(TileMode::Normal, |p| p.tile_mode);
        let font = gui.fonts.get("default-dropdown").or_else(|| gui.fonts.get("default"));
        if let Some(font) = font {
            let colour = word_colour(&style.font_colours, false, hovered);
            let text = mode_word(self.words, mode);
            self.text(font, [DROPDOWN[0] + 8.0, SWITCH_MIDDLE], Align::Left, colour, text);
        }
        if let Some(arrow) = gui.dropdown_arrow.as_ref() {
            let at = self.screen([DROPDOWN[0] + DROPDOWN[2] - 24.0, DROPDOWN[1], 16.0, DROPDOWN[3]]);
            inventory::centred(self.ui, self.out, &inventory::fit(arrow, 16.0), at, self.place.1, 1.0);
        }
    }

    /// The open list's four rows, each with its mode's word: the current mode selected, the hovered row hovered.
    fn list_rows(&mut self, open: &Open) {
        let gui = self.gui;
        let Some(style) = gui.buttons.get("list_box_item") else { return };
        let mode = open.plan().map_or(TileMode::Normal, |p| p.tile_mode);
        let font = gui.fonts.get("default-dropdown").or_else(|| gui.fonts.get("default"));
        for (k, wanted) in TILE_MODES.into_iter().enumerate() {
            let rect = Open::list_rect(k);
            let hovered = self.hit == Some(Hit::Row(k));
            let look = if wanted == mode {
                &style.selected
            } else if hovered {
                &style.hovered
            } else {
                &style.normal
            };
            self.plain(look, rect);
            if let Some(font) = font {
                let colour = word_colour(&style.font_colours, false, hovered);
                let at = [rect[0] + 8.0, rect[1] + rect[3] / 2.0];
                let text = mode_word(self.words, wanted);
                self.text(font, at, Align::Left, colour, text);
            }
        }
    }

    /// One filter's slot of the list: its look (greyed when the tab is), and its item with its quality and comparator.
    fn list_slot(&mut self, open: &Open, n: u32, rect: [f64; 4], greyed: bool) {
        let gui = self.gui;
        let Some(style) = gui.buttons.get("slot_button") else { return };
        let hovered = !greyed
            && self.hit
                == Some(match open.tab {
                    Tab::Entities => Hit::Entity(n),
                    Tab::Tiles => Hit::Tile(n),
                });
        let picking = self.picking
            == Some(match open.tab {
                Tab::Entities => Pick::Entity(n),
                Tab::Tiles => Pick::Tile(n),
            });
        let look = if greyed {
            &style.disabled
        } else if picking {
            &style.selected
        } else if hovered {
            &style.hovered
        } else {
            &style.normal
        };
        self.look(look, rect, hovered);
        let alpha = if greyed { 0.5 } else { 1.0 };
        let s = self.place.1;
        let at = self.screen(rect);
        let icon_at = [at[0] + SLOT_INSET * s, at[1] + SLOT_INSET * s];
        match open.tab {
            Tab::Entities => {
                let Some(filter) = open.entity_filter(n) else { return };
                // An entity filter with no quality is any quality.
                let spec = match &filter.spec {
                    None => ("", ""),
                    Some((quality, comparator)) => (quality.as_str(), comparator.as_str()),
                };
                let layers = list_icon(gui, &signal_key("entity", &filter.name));
                self.ui.filter_icon(self.renderer, self.out, gui, layers, icon_at, s, alpha, Some(spec));
            }
            Tab::Tiles => {
                let Some(name) = open.tile_filter(n) else { return };
                let layers = list_icon(gui, &signal_key("tile", name));
                self.ui.filter_icon(self.renderer, self.out, gui, layers, icon_at, s, alpha, None);
            }
        }
    }

    /// An upgrade planner's frame with its pairs' labels, and the mappings in view: each side's item with its mark.
    fn upgrade(&mut self, open: &Open) {
        let gui = self.gui;
        let words = self.words;
        let rows = open.rows();
        let shown = rows.min(MAP_VISIBLE);
        let frame = [CONTENT_X, MAP_FRAME_TOP, MAP_FRAME_WIDTH, MAP_FRAME_HEAD + SLOT * shown as f64];
        section_box(self.ui, self.out, gui, self.place, frame);
        if let Some(font) = gui.fonts.get("default-bold") {
            for pair in 0..MAP_PER_ROW {
                let x = pair_x(pair);
                let from = words.ui("gui-upgrade", "from");
                let to = words.ui("gui-upgrade", "to");
                self.text(font, [x, MAP_LABEL_MIDDLE], Align::Left, TITLE_COLOUR, from);
                self.text(font, [x + SLOT, MAP_LABEL_MIDDLE], Align::Left, TITLE_COLOUR, to);
            }
        }
        let last = (open.scroll + MAP_VISIBLE).min(rows);
        for row in open.scroll..last {
            for pair in 0..MAP_PER_ROW {
                let n = (row * MAP_PER_ROW + pair + 1) as u32;
                for side in [MapSide::From, MapSide::To] {
                    if let Some(rect) = open.slot_rect(n, Some(side)) {
                        self.mapping_slot(open, n, side, rect);
                    }
                }
            }
        }
    }

    /// One side of a mapping: its slot, its item and, for "From", its quality and comparator; for "To" only its quality.
    fn mapping_slot(&mut self, open: &Open, n: u32, side: MapSide, rect: [f64; 4]) {
        let gui = self.gui;
        let Some(style) = gui.buttons.get("slot_button") else { return };
        let hovered = self.hit == Some(Hit::Map(n, side));
        let look = if self.picking == Some(Pick::Map(n, side)) {
            &style.selected
        } else if hovered {
            &style.hovered
        } else {
            &style.normal
        };
        self.look(look, rect, hovered);
        let s = self.place.1;
        let at = self.screen(rect);
        let icon_at = [at[0] + SLOT_INSET * s, at[1] + SLOT_INSET * s];
        let Some(thing) = open.mapping_thing(n, side) else { return };
        let layers = list_icon(gui, &signal_key(&thing.kind, &thing.name));
        match side {
            MapSide::From => {
                let spec = match (&thing.quality, &thing.comparator) {
                    (None, _) => ("", ""),
                    (Some(quality), comparator) => (quality.as_str(), comparator.as_deref().unwrap_or(EQUAL)),
                };
                self.ui.filter_icon(self.renderer, self.out, gui, layers, icon_at, s, 1.0, Some(spec));
            }
            MapSide::To => {
                self.ui.icon(self.out, layers, icon_at, s, 1.0);
                self.ui.quality_mark(self.out, gui, thing.quality.as_deref(), icon_at, s, 0.0, 1.0);
            }
        }
    }

    /// The dialog: its frame, title, close button, the name and description fields, the item's picture, the four icon
    /// slots and the green "Confirm".
    fn dialog(&mut self, open: &Open, edit: &Edit) {
        let gui = self.gui;
        let words = self.words;
        let s = self.place.1;
        let window = self.screen([0.0, 0.0, EDIT_WIDTH, EDIT_HEIGHT]);
        inventory::frame(self.ui, self.out, gui, window, &[self.screen(EDIT_PANEL)], s);
        let title = if open.is_upgrade() {
            words.ui("gui-blueprint-library", "upgrade-tool-edit")
        } else {
            words.ui("gui-blueprint-library", "deconstruction-tool-edit")
        };
        if let Some(font) = gui.fonts.get("heading-1") {
            let at = [window[0] + 12.0 * s, window[1] + EDIT_TITLE_MIDDLE * s];
            inventory::label(self.ui, self.renderer, self.out, font, at, title, TITLE_COLOUR, s);
        }
        let close = self.screen(EDIT_CLOSE);
        inventory::close_button(self.ui, self.out, gui, &mut self.glow, close, self.hit == Some(Hit::EditClose), s);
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
        if let Some(layer) = gui.icons.get(&open.item).and_then(|l| l.first()) {
            let at = self.screen(EDIT_PICTURE);
            inventory::centred(self.ui, self.out, &inventory::fit(layer, EDIT_PICTURE[2]), at, s, 1.0);
        }
        self.edit_icons(edit);
        if let Some(style) = gui.buttons.get("confirm_button") {
            let hovered = self.hit == Some(Hit::Confirm);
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
    fn edit_icons(&mut self, edit: &Edit) {
        let gui = self.gui;
        let s = self.place.1;
        for n in 1..=ICONS {
            let rect = edit_icon(n);
            let hovered = self.hit == Some(Hit::EditIcon(n));
            if let Some(style) = gui.buttons.get("inventory_slot") {
                let look = if self.picking == Some(Pick::Icon(n)) {
                    &style.selected
                } else if hovered {
                    &style.hovered
                } else {
                    &style.normal
                };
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

#[cfg(test)]
mod tests {
    use unleashed_protocol::{BlueprintIcon, DeconstructionPlan, ItemId, MapThing, Mapping, PlannerBody, PlannerInfo};

    use super::*;

    /// The test screen: 1856 by 1016 at scale 1, as the game's measures are.
    const SCREEN: (u32, u32) = (1856, 1016);

    fn icon(index: u32, kind: &str, name: &str) -> BlueprintIcon {
        BlueprintIcon { index, kind: kind.into(), name: name.into(), quality: "normal".into() }
    }

    fn filter(name: &str, spec: Option<(&str, &str)>) -> PlannerFilter {
        PlannerFilter { name: name.into(), spec: spec.map(|(q, c)| (q.into(), c.into())) }
    }

    fn thing(kind: &str, name: &str, quality: Option<&str>, comparator: Option<&str>) -> MapThing {
        MapThing {
            kind: kind.into(),
            name: name.into(),
            quality: quality.map(Into::into),
            comparator: comparator.map(Into::into),
        }
    }

    fn plan(entities: Vec<(u32, PlannerFilter)>, tiles: Vec<(u32, &str)>) -> DeconstructionPlan {
        DeconstructionPlan {
            trees_only: false,
            entity_blacklist: false,
            tile_blacklist: false,
            tile_mode: TileMode::Normal,
            entities,
            tiles: tiles.into_iter().map(|(i, name)| (i, name.to_string())).collect(),
        }
    }

    fn info(body: PlannerBody) -> PlannerInfo {
        PlannerInfo { q: 1, slot: 3, missing: false, name: String::new(), text: String::new(), icons: Vec::new(), body }
    }

    /// A deconstruction planner's window (slot 3, 90 character slots), with the widths the places need.
    fn deco(plan: DeconstructionPlan) -> Open {
        let mut open = Open::new(info(PlannerBody::Deconstruction(plan)), "deconstruction-planner".into(), 90);
        open.name_w = 100.0;
        open.trees_w = 120.0;
        open.whitelist_w = 70.0;
        open.blacklist_w = 70.0;
        open
    }

    /// An upgrade planner's window with `maps`.
    fn upgrade(maps: Vec<Mapping>) -> Open {
        let mut open = Open::new(info(PlannerBody::Upgrade(maps)), "upgrade-planner".into(), 90);
        open.name_w = 100.0;
        open
    }

    /// The middle of `rect` (interface pixels).
    fn centre(rect: [f64; 4]) -> [f64; 2] {
        [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
    }

    /// The screen point of an interface point of the window at scale 1 on the test screen.
    fn screen_of(open: &Open, p: [f64; 2]) -> (f64, f64) {
        let q = to_screen(open.window(SCREEN, 1.0), [p[0], p[1], 0.0, 0.0]);
        (q[0], q[1])
    }

    fn hit_at(open: &Open, p: [f64; 2]) -> Option<Hit> {
        open.hit(screen_of(open, p), SCREEN, 1.0)
    }

    /// The hit at a point of the dialog (dialog pixels) at scale 1.
    fn dialog_hit(open: &Open, p: [f64; 2]) -> Option<Hit> {
        let q = to_screen(edit_place(SCREEN, 1.0), [p[0], p[1], 0.0, 0.0]);
        open.hit((q[0], q[1]), SCREEN, 1.0)
    }

    #[test]
    fn the_window_is_centred_and_grows_beyond_nine_rows_of_character_slots() {
        assert_eq!(place(SCREEN, 1.0, 90), ([486.0, 278.0, 884.0, 459.0], 1.0));
        assert_eq!(place(SCREEN, 1.0, 1), place(SCREEN, 1.0, 90), "nine rows at least");
        assert_eq!(place(SCREEN, 1.0, 91).0, [486.0, 258.0, 884.0, 499.0], "a tenth row adds 40");
        assert_eq!(frame_height(100), 499.0);
    }

    #[test]
    fn the_window_shrinks_to_fit_a_small_screen() {
        let (rect, scale) = place((800, 600), 1.0, 90);
        assert!((scale - 800.0 / 884.0).abs() < 1e-9);
        assert!((rect[2] - 800.0).abs() < 1e-6, "the window is as wide as the screen");
    }

    #[test]
    fn the_dialog_is_centred() {
        assert_eq!(edit_place(SCREEN, 1.0), ([679.0, 295.0, 498.0, 425.0], 1.0));
    }

    #[test]
    fn main_slots_are_ten_to_a_row_from_the_character_top_left() {
        assert_eq!(main_slot(1), [24.0, 77.0, 40.0, 40.0]);
        assert_eq!(main_slot(10), [384.0, 77.0, 40.0, 40.0]);
        assert_eq!(main_slot(11), [24.0, 117.0, 40.0, 40.0]);
    }

    #[test]
    fn the_rows_follow_the_last_used_place() {
        assert_eq!([0, 1, 10, 11, 20, 21].map(deconstruction_rows), [3, 3, 3, 3, 3, 4]);
        assert_eq!([0, 4, 5, 12, 13, 16, 17].map(upgrade_rows), [4, 4, 4, 4, 5, 5, 6]);
        // A gap: the last place counts, not the number of filters.
        let open = deco(plan(vec![(1, filter("wall", None)), (12, filter("wall", None))], vec![]));
        assert_eq!(open.rows(), 3);
        let open = deco(plan(vec![(21, filter("wall", None))], vec![]));
        assert_eq!(open.rows(), 4);
    }

    #[test]
    fn the_list_slots_are_in_view_by_the_scroll_and_the_rows() {
        let open = deco(plan(vec![], vec![]));
        assert_eq!(open.slot_rect(1, None), Some([460.0, 223.0, 40.0, 40.0]));
        assert_eq!(open.slot_rect(11, None), Some([460.0, 263.0, 40.0, 40.0]));
        assert_eq!(open.slot_rect(31, None), None, "a fourth row is past the three rows");
        assert_eq!(open.slot_rect(1, Some(MapSide::From)), None, "a list has no sides");

        // A filter at 51 makes seven rows, of which two are scrolled past at most.
        let mut open = deco(plan(vec![(51, filter("wall", None))], vec![]));
        assert_eq!(open.rows(), 7);
        assert_eq!(open.slot_rect(41, None), Some([460.0, 223.0 + 4.0 * 40.0, 40.0, 40.0]), "row 4 is in view");
        assert_eq!(open.slot_rect(51, None), None, "row 5 is past the five rows in view");
        open.wheel(-5);
        assert_eq!(open.scroll, 2, "the wheel stops at the last rows");
        assert_eq!(open.slot_rect(1, None), None, "the first row is scrolled past");
        assert_eq!(open.slot_rect(21, None), Some([460.0, 223.0, 40.0, 40.0]));
        assert_eq!(open.first_place(), 21);
        open.wheel(1);
        assert_eq!(open.scroll, 1);
        open.wheel(9);
        assert_eq!(open.scroll, 0, "and back to the top");
    }

    #[test]
    fn the_mapping_pairs_sit_at_their_places_by_the_scroll() {
        let open = upgrade(vec![]);
        assert_eq!(open.rows(), 4);
        assert_eq!(open.slot_rect(1, Some(MapSide::From)), Some([460.0, 109.0, 40.0, 40.0]));
        assert_eq!(open.slot_rect(1, Some(MapSide::To)), Some([500.0, 109.0, 40.0, 40.0]));
        let pair = open.slot_rect(2, Some(MapSide::From)).unwrap();
        assert!((pair[0] - 566.6667).abs() < 1e-3, "the second pair is a third of 320 further");
        assert_eq!(open.slot_rect(4, Some(MapSide::From)).map(|r| r[0]), Some(780.0));
        assert_eq!(open.slot_rect(5, Some(MapSide::From)), Some([460.0, 149.0, 40.0, 40.0]));
        assert_eq!(open.slot_rect(1, None), None);
    }

    #[test]
    fn the_header_and_the_character_are_hit() {
        let open = deco(plan(vec![], vec![]));
        assert_eq!(hit_at(&open, centre(main_slot(1))), Some(Hit::Main(1)));
        assert_eq!(hit_at(&open, centre(CLOSE_BOX)), Some(Hit::Close));
        assert_eq!(hit_at(&open, [470.0, 57.0]), Some(Hit::Name));
        assert_eq!(hit_at(&open, centre([564.0, 49.0, 16.0, 16.0])), Some(Hit::Pencil));
        assert_eq!(hit_at(&open, centre([776.0, 43.0, 28.0, 28.0])), Some(Hit::Copy));
        assert_eq!(hit_at(&open, centre([808.0, 43.0, 28.0, 28.0])), Some(Hit::Export));
        assert_eq!(hit_at(&open, centre([840.0, 43.0, 28.0, 28.0])), Some(Hit::Delete));
        assert_eq!(hit_at(&open, [700.0, 420.0]), Some(Hit::Panel));
        assert_eq!(open.hit((0.0, 0.0), SCREEN, 1.0), None, "outside the window");
    }

    #[test]
    fn the_deconstruction_panel_is_hit_by_its_parts() {
        let mut open = deco(plan(vec![], vec![]));
        assert_eq!(hit_at(&open, [480.0, 94.0]), Some(Hit::Trees));
        assert_eq!(hit_at(&open, [500.0, 150.0]), Some(Hit::Tab(Tab::Entities)));
        assert_eq!(hit_at(&open, [550.0, 150.0]), Some(Hit::Tab(Tab::Tiles)));
        assert_eq!(hit_at(&open, [480.0, 202.0]), Some(Hit::Switch(false)), "the whitelist word");
        assert_eq!(hit_at(&open, [550.0, 202.0]), Some(Hit::Switch(true)), "the switch turns to the blacklist");
        assert_eq!(hit_at(&open, [580.0, 202.0]), Some(Hit::Switch(true)), "the blacklist word");
        assert_eq!(hit_at(&open, [480.0, 243.0]), Some(Hit::Entity(1)));
        assert_eq!(hit_at(&open, [840.0, 243.0]), Some(Hit::Entity(10)));
        assert_eq!(hit_at(&open, [480.0, 283.0]), Some(Hit::Entity(11)));
        assert_eq!(hit_at(&open, [760.0, 200.0]), Some(Hit::Panel), "no drop-down on the entities");
        open.tab = Tab::Tiles;
        assert_eq!(hit_at(&open, [760.0, 200.0]), Some(Hit::Dropdown));
        assert_eq!(hit_at(&open, [480.0, 243.0]), Some(Hit::Tile(1)));
    }

    #[test]
    fn the_open_drop_down_list_is_asked_first() {
        let mut open = deco(plan(vec![], vec![]));
        open.tab = Tab::Tiles;
        open.list_open = true;
        assert_eq!(hit_at(&open, centre(Open::list_rect(2))), Some(Hit::Row(2)));
        assert_eq!(hit_at(&open, [780.0, 240.0]), Some(Hit::Row(0)), "over the slots, the list wins");
        assert_eq!(hit_at(&open, [480.0, 243.0]), Some(Hit::Tile(1)), "beside it, the slots");
    }

    #[test]
    fn the_upgrade_slots_are_hit_by_side() {
        let open = upgrade(vec![]);
        assert_eq!(hit_at(&open, centre([460.0, 109.0, 40.0, 40.0])), Some(Hit::Map(1, MapSide::From)));
        assert_eq!(hit_at(&open, centre([500.0, 109.0, 40.0, 40.0])), Some(Hit::Map(1, MapSide::To)));
        assert_eq!(hit_at(&open, centre([780.0, 109.0, 40.0, 40.0])), Some(Hit::Map(4, MapSide::From)));
        assert_eq!(hit_at(&open, [700.0, 420.0]), Some(Hit::Panel));
    }

    #[test]
    fn the_dialog_takes_its_own_hits_and_nothing_behind_it() {
        let mut open = deco(plan(vec![], vec![]));
        assert_eq!(open.press(Some(Hit::Pencil), MouseButton::Left), Outcome::Nothing);
        assert_eq!(dialog_hit(&open, [33.0, 85.0]), Some(Hit::EditName));
        assert_eq!(dialog_hit(&open, [33.0, 150.0]), Some(Hit::EditText));
        assert_eq!(dialog_hit(&open, [135.0, 325.0]), Some(Hit::EditIcon(2)));
        assert_eq!(dialog_hit(&open, [430.0, 390.0]), Some(Hit::Confirm));
        assert_eq!(dialog_hit(&open, [474.0, 20.0]), Some(Hit::EditClose));
        assert_eq!(dialog_hit(&open, [20.0, 20.0]), Some(Hit::EditPanel));
        assert_eq!(open.hit(screen_of(&open, centre(main_slot(1))), SCREEN, 1.0), None, "nothing behind the dialog");
    }

    #[test]
    fn a_left_press_picks_an_entity_and_a_right_one_empties_it() {
        let mut open = deco(plan(vec![(1, filter("wooden-chest", None))], vec![]));
        assert_eq!(open.press(Some(Hit::Entity(1)), MouseButton::Left), Outcome::Pick(Pick::Entity(1)));
        assert_eq!(
            open.press(Some(Hit::Entity(1)), MouseButton::Right),
            Outcome::Set(PlannerChange::EntityFilter { index: 1, filter: None })
        );
        assert_eq!(open.press(Some(Hit::Entity(2)), MouseButton::Right), Outcome::Nothing, "an empty place");
    }

    #[test]
    fn the_trees_tick_greys_both_tabs_and_keeps_the_drop_down_shut() {
        let mut trees = plan(vec![(1, filter("tree-01", None))], vec![(1, "concrete")]);
        trees.trees_only = true;
        let mut open = deco(trees);
        assert_eq!(open.press(Some(Hit::Trees), MouseButton::Left), Outcome::Set(PlannerChange::TreesOnly(false)));
        assert_eq!(open.press(Some(Hit::Entity(1)), MouseButton::Left), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Entity(1)), MouseButton::Right), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Switch(true)), MouseButton::Left), Outcome::Nothing);
        open.tab = Tab::Tiles;
        assert_eq!(open.press(Some(Hit::Tile(1)), MouseButton::Left), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Switch(true)), MouseButton::Left), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Dropdown), MouseButton::Left), Outcome::Nothing);
        assert!(!open.list_open);
    }

    #[test]
    fn a_switch_sets_only_a_change_of_its_tab() {
        let mut open = deco(plan(vec![], vec![]));
        assert_eq!(
            open.press(Some(Hit::Switch(true)), MouseButton::Left),
            Outcome::Set(PlannerChange::EntityBlacklist(true))
        );
        assert_eq!(open.press(Some(Hit::Switch(false)), MouseButton::Left), Outcome::Nothing, "a whitelist already");
        assert_eq!(
            open.press(Some(Hit::Switch(true)), MouseButton::Right),
            Outcome::Nothing,
            "a right press does nothing"
        );
        open.tab = Tab::Tiles;
        assert_eq!(
            open.press(Some(Hit::Switch(true)), MouseButton::Left),
            Outcome::Set(PlannerChange::TileBlacklist(true))
        );
    }

    #[test]
    fn a_tile_mode_of_never_greys_the_tiles_but_not_the_drop_down() {
        let mut never = plan(vec![], vec![(1, "concrete")]);
        never.tile_mode = TileMode::Never;
        let mut open = deco(never);
        open.tab = Tab::Tiles;
        assert_eq!(open.press(Some(Hit::Tile(1)), MouseButton::Left), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Switch(true)), MouseButton::Left), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Dropdown), MouseButton::Left), Outcome::Nothing);
        assert!(open.list_open, "the drop-down opens");
        assert_eq!(
            open.press(Some(Hit::Row(3)), MouseButton::Left),
            Outcome::Set(PlannerChange::TileMode(TileMode::Only))
        );
        assert!(!open.list_open, "a row closes the list");
    }

    #[test]
    fn a_row_sets_the_mode_unless_it_is_the_one_already_set() {
        let mut open = deco(plan(vec![], vec![]));
        open.tab = Tab::Tiles;
        open.press(Some(Hit::Dropdown), MouseButton::Left);
        assert_eq!(open.press(Some(Hit::Row(0)), MouseButton::Left), Outcome::Nothing);
        open.press(Some(Hit::Dropdown), MouseButton::Left);
        assert_eq!(
            open.press(Some(Hit::Row(1)), MouseButton::Left),
            Outcome::Set(PlannerChange::TileMode(TileMode::Always))
        );
    }

    #[test]
    fn a_press_outside_an_open_list_closes_it_and_does_nothing_else() {
        let mut open = deco(plan(vec![], vec![]));
        open.tab = Tab::Tiles;
        open.list_open = true;
        assert_eq!(open.press(Some(Hit::Trees), MouseButton::Left), Outcome::Nothing);
        assert!(!open.list_open);
        assert_eq!(open.press(None, MouseButton::Left), Outcome::Nothing);
    }

    #[test]
    fn a_tab_opens_at_the_top_with_the_list_closed() {
        let mut open = deco(plan(vec![(51, filter("wall", None))], vec![]));
        open.scroll = 2;
        open.list_open = true;
        // A press outside the open list only closes it.
        assert_eq!(open.press(Some(Hit::Tab(Tab::Tiles)), MouseButton::Left), Outcome::Nothing);
        assert_eq!((open.tab, open.scroll, open.list_open), (Tab::Entities, 2, false));
        assert_eq!(open.press(Some(Hit::Tab(Tab::Tiles)), MouseButton::Left), Outcome::Nothing);
        assert_eq!((open.tab, open.scroll, open.list_open), (Tab::Tiles, 0, false));
    }

    #[test]
    fn the_buttons_and_the_character_give_their_outcomes() {
        let mut open = deco(plan(vec![], vec![]));
        assert_eq!(open.press(Some(Hit::Main(3)), MouseButton::Right), Outcome::Main(3));
        assert_eq!(open.press(Some(Hit::Copy), MouseButton::Left), Outcome::Copy);
        assert_eq!(open.press(Some(Hit::Delete), MouseButton::Left), Outcome::Delete);
        assert_eq!(open.press(Some(Hit::Export), MouseButton::Left), Outcome::Export);
        assert_eq!(open.press(Some(Hit::Export), MouseButton::Right), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Close), MouseButton::Left), Outcome::Close);
        assert_eq!(open.press(Some(Hit::Close), MouseButton::Right), Outcome::Nothing);
        assert_eq!(open.press(Some(Hit::Pencil), MouseButton::Left), Outcome::Nothing);
        assert!(open.edit.is_some(), "the pencil opens the dialog");
    }

    #[test]
    fn a_mapping_side_picks_on_a_left_press_and_empties_on_a_right_one() {
        let belt = thing("entity", "transport-belt", None, None);
        let mut open = upgrade(vec![Mapping { index: 1, from: Some(belt), to: None }]);
        assert_eq!(
            open.press(Some(Hit::Map(1, MapSide::From)), MouseButton::Left),
            Outcome::Pick(Pick::Map(1, MapSide::From))
        );
        assert_eq!(
            open.press(Some(Hit::Map(1, MapSide::From)), MouseButton::Right),
            Outcome::Set(PlannerChange::Mapping { index: 1, side: MapSide::From, thing: None })
        );
        assert_eq!(open.press(Some(Hit::Map(1, MapSide::To)), MouseButton::Right), Outcome::Nothing, "an empty side");
    }

    #[test]
    fn the_dialog_keys_type_and_confirm_the_label() {
        let mut info = info(PlannerBody::Deconstruction(plan(vec![], vec![])));
        info.name = "Clear it".into();
        info.text = "Hi".into();
        info.icons = vec![icon(2, "item", "iron-plate"), icon(1, "item", "wood")];
        let mut open = Open::new(info, "deconstruction-planner".into(), 90);
        open.press(Some(Hit::Pencil), MouseButton::Left);
        assert_eq!(open.edit.as_ref().map(|e| e.focus), Some(Focus::Name), "the keyboard starts in the name");
        assert_eq!(open.edit.as_ref().unwrap().icons[0].name, "wood", "the icons are in order");
        assert!(open.typing());
        assert!(open.typed("!"));
        assert_eq!(open.edit.as_ref().unwrap().name.text, "Clear it!");
        assert!(open.backspace());
        assert_eq!(open.edit.as_ref().unwrap().name.text, "Clear it");
        assert_eq!(open.escape(), Outcome::Nothing, "escape drops the dialog");
        assert!(open.edit.is_none());
        assert_eq!(open.escape(), Outcome::Close, "then the window closes");

        open.press(Some(Hit::Pencil), MouseButton::Left);
        assert_eq!(
            open.enter(),
            Outcome::Set(PlannerChange::Label {
                name: "Clear it".into(),
                text: "Hi".into(),
                icons: vec![icon(1, "item", "wood"), icon(2, "item", "iron-plate")],
            }),
            "enter in the name confirms"
        );
        assert!(open.edit.is_none());
        assert_eq!(open.enter(), Outcome::Nothing, "nothing without the dialog");
    }

    #[test]
    fn enter_in_the_description_adds_a_line_when_the_text_has_room() {
        let mut open = deco(plan(vec![], vec![]));
        open.press(Some(Hit::Pencil), MouseButton::Left);
        open.press(Some(Hit::EditText), MouseButton::Left);
        assert_eq!(open.edit.as_ref().unwrap().focus, Focus::Text);
        open.typed("ab");
        assert_eq!(open.enter(), Outcome::Nothing);
        assert_eq!(open.edit.as_ref().unwrap().text.text, "ab\n", "the selected text was cleared first");
        open.enter();
        assert_eq!(open.edit.as_ref().unwrap().text.text, "ab\n\n");
        open.edit.as_mut().unwrap().text.text = "x".repeat(TEXT_BYTES);
        open.enter();
        assert_eq!(open.edit.as_ref().unwrap().text.text.len(), TEXT_BYTES, "a full text takes no line");
    }

    #[test]
    fn the_dialog_icons_pick_on_a_left_press_and_empty_on_a_right_one() {
        let mut open = deco(plan(vec![], vec![]));
        open.press(Some(Hit::Pencil), MouseButton::Left);
        open.set_icon(2, Some(icon(9, "item", "wood")));
        open.set_icon(1, Some(icon(9, "item", "iron-plate")));
        let indices = |open: &Open| open.edit.as_ref().unwrap().icons.iter().map(|i| i.index).collect::<Vec<_>>();
        assert_eq!(indices(&open), [1, 2]);
        open.set_icon(7, Some(icon(7, "item", "stone")));
        assert_eq!(indices(&open), [1, 2], "an index past the four is ignored");
        assert_eq!(open.press(Some(Hit::EditIcon(2)), MouseButton::Left), Outcome::Pick(Pick::Icon(2)));
        assert_eq!(open.press(Some(Hit::EditIcon(1)), MouseButton::Right), Outcome::Nothing);
        assert_eq!(indices(&open), [2]);
        assert_eq!(open.press(Some(Hit::EditClose), MouseButton::Left), Outcome::Nothing);
        assert!(open.edit.is_none());
    }

    #[test]
    fn the_choice_of_a_place_gives_its_key_and_quality() {
        let open = deco(plan(
            vec![(1, filter("inserter", Some(("rare", "≥")))), (2, filter("pipe", None))],
            vec![(1, "concrete")],
        ));
        let at_least = |q: &str, c: &str| Some(Spec::Is { quality: q.into(), comparator: c.into() });
        assert_eq!(open.choice(Pick::Entity(1)), (Some("entity/inserter".into()), at_least("rare", "≥")));
        assert_eq!(open.choice(Pick::Entity(2)), (Some("entity/pipe".into()), Some(Spec::Any)));
        assert_eq!(open.choice(Pick::Entity(3)), (None, Some(Spec::Any)));
        assert_eq!(open.choice(Pick::Tile(1)), (Some("tile/concrete".into()), None));
        let up = upgrade(vec![
            Mapping {
                index: 1,
                from: Some(thing("entity", "transport-belt", Some("uncommon"), Some("≥"))),
                to: Some(thing("entity", "fast-transport-belt", Some("rare"), None)),
            },
            Mapping { index: 2, from: None, to: Some(thing("item", "speed-module", None, None)) },
        ]);
        assert_eq!(
            up.choice(Pick::Map(1, MapSide::From)),
            (Some("entity/transport-belt".into()), at_least("uncommon", "≥"))
        );
        assert_eq!(
            up.choice(Pick::Map(1, MapSide::To)),
            (Some("entity/fast-transport-belt".into()), at_least("rare", "="))
        );
        assert_eq!(up.choice(Pick::Map(2, MapSide::To)), (Some("item/speed-module".into()), at_least("normal", "=")));
        assert_eq!(up.choice(Pick::Map(2, MapSide::From)), (None, Some(Spec::Any)));
        assert_eq!(up.choice(Pick::Map(3, MapSide::To)), (None, at_least("normal", "=")));
    }

    #[test]
    fn what_a_pick_sets_depends_on_its_kind_and_its_bar() {
        let open = deco(plan(vec![], vec![]));
        let at_least = |q: &str, c: &str| Spec::Is { quality: q.into(), comparator: c.into() };
        let entity = |spec| PlannerChange::EntityFilter {
            index: 1,
            filter: Some(PlannerFilter { name: "inserter".into(), spec }),
        };
        let key = "entity/inserter";
        assert_eq!(open.chosen(Pick::Entity(1), key, None), Some(entity(Some(("normal".into(), "=".into())))));
        assert_eq!(open.chosen(Pick::Entity(1), key, Some(&Spec::Any)), Some(entity(None)));
        assert_eq!(
            open.chosen(Pick::Entity(1), key, Some(&at_least("rare", "≥"))),
            Some(entity(Some(("rare".into(), "≥".into()))))
        );
        assert_eq!(open.chosen(Pick::Entity(1), "tile/inserter", None), None, "a key of the wrong kind");
        assert_eq!(
            open.chosen(Pick::Tile(2), "tile/concrete", None),
            Some(PlannerChange::TileFilter { index: 2, name: Some("concrete".into()) })
        );
        assert_eq!(open.chosen(Pick::Icon(1), "item/wood", None), None);

        let belt = "entity/transport-belt";
        let from = |quality: Option<&str>, comparator: Option<&str>| PlannerChange::Mapping {
            index: 1,
            side: MapSide::From,
            thing: Some(thing("entity", "transport-belt", quality, comparator)),
        };
        assert_eq!(
            open.chosen(Pick::Map(1, MapSide::From), belt, Some(&at_least("uncommon", "≥"))),
            Some(from(Some("uncommon"), Some("≥")))
        );
        assert_eq!(open.chosen(Pick::Map(1, MapSide::From), belt, None), Some(from(Some("normal"), Some("="))));
        assert_eq!(open.chosen(Pick::Map(1, MapSide::From), belt, Some(&Spec::Any)), Some(from(None, None)));
        let to = |quality: Option<&str>| PlannerChange::Mapping {
            index: 1,
            side: MapSide::To,
            thing: Some(thing("entity", "fast-transport-belt", quality, None)),
        };
        let fast = "entity/fast-transport-belt";
        assert_eq!(open.chosen(Pick::Map(1, MapSide::To), fast, Some(&at_least("rare", "="))), Some(to(Some("rare"))));
        assert_eq!(open.chosen(Pick::Map(1, MapSide::To), fast, Some(&at_least("normal", "="))), Some(to(None)));
        assert_eq!(open.chosen(Pick::Map(1, MapSide::To), fast, None), Some(to(None)));
        assert_eq!(open.chosen(Pick::Map(1, MapSide::To), "tile/concrete", None), None);
    }

    #[test]
    fn an_answer_for_another_slot_changes_nothing() {
        let mut open = deco(plan(vec![], vec![]));
        let before = open.info.clone();
        let mut other = info(PlannerBody::Deconstruction(plan(vec![(1, filter("wall", None))], vec![])));
        other.slot = 4;
        assert!(open.answer(other));
        assert_eq!(open.info, before);
    }

    #[test]
    fn an_answer_for_the_slot_keeps_the_tab_the_list_and_the_dialog() {
        let mut open = deco(plan(vec![(51, filter("wall", None))], vec![]));
        open.tab = Tab::Tiles;
        open.press(Some(Hit::Pencil), MouseButton::Left);
        open.list_open = true;
        open.scroll = 2;
        let now = plan(vec![(1, filter("wall", None))], vec![]);
        assert!(open.answer(info(PlannerBody::Deconstruction(now.clone()))));
        assert_eq!(open.tab, Tab::Tiles);
        assert!(open.list_open);
        assert!(open.edit.is_some());
        assert_eq!(open.scroll, 0, "the scroll follows the rows that are left");
        assert_eq!(open.info.body, PlannerBody::Deconstruction(now));
    }

    #[test]
    fn a_missing_planner_closes_the_window() {
        let mut open = deco(plan(vec![], vec![]));
        let mut gone = info(PlannerBody::Upgrade(Vec::new()));
        gone.missing = true;
        assert!(!open.answer(gone));
    }

    #[test]
    fn the_window_stays_while_its_slot_holds_its_item() {
        let planner = Some((ItemId::new("deconstruction-planner", "normal"), 1));
        let main: Vec<Slot> = vec![None, planner.clone(), None];
        assert!(slot_holds(&main, 2, "deconstruction-planner"));
        assert!(!slot_holds(&main, 1, "deconstruction-planner"), "an empty slot");
        assert!(!slot_holds(&main, 2, "upgrade-planner"), "another item");
        assert!(!slot_holds(&main, 4, "deconstruction-planner"), "past the stacks");
        assert!(!slot_holds(&main, 0, "deconstruction-planner"), "no slot");
    }

    #[test]
    fn the_log_line_of_a_deconstruction_planner_has_every_field_in_order() {
        let mut settings = plan(
            vec![
                (4, filter("pipe", Some(("normal", "=")))),
                (1, filter("wooden-chest", None)),
                (2, filter("inserter", Some(("rare", "≥")))),
            ],
            vec![(1, "concrete")],
        );
        settings.entity_blacklist = true;
        settings.tile_mode = TileMode::Never;
        let mut planner = info(PlannerBody::Deconstruction(settings));
        planner.name = "Clear it".into();
        planner.icons = vec![icon(1, "item", "iron-plate")];
        assert_eq!(
            log_line(&planner),
            r#"planner window: slot 3 d trees=0 em=1 tm=0 ts=2 ef=1:wooden-chest,2:inserter/rare/≥,4:pipe/normal/= tf=1:concrete ic=1:item/iron-plate name="Clear it""#
        );
        let empty = info(PlannerBody::Deconstruction(plan(vec![], vec![])));
        assert_eq!(log_line(&empty), r#"planner window: slot 3 d trees=0 em=0 tm=0 ts=0 ef= tf= ic= name="""#);
    }

    #[test]
    fn the_log_line_of_an_upgrade_planner_shows_its_sides_and_an_empty_one_as_a_dash() {
        let maps = vec![
            Mapping { index: 6, from: Some(thing("item", "speed-module", None, None)), to: None },
            Mapping { index: 5, from: None, to: Some(thing("entity", "wooden-chest", None, None)) },
            Mapping {
                index: 1,
                from: Some(thing("entity", "transport-belt", Some("uncommon"), Some("≥"))),
                to: Some(thing("entity", "fast-transport-belt", Some("rare"), None)),
            },
        ];
        let upgrade = info(PlannerBody::Upgrade(maps));
        assert_eq!(
            log_line(&upgrade),
            r#"planner window: slot 3 u maps=1:transport-belt/uncommon/≥>fast-transport-belt/rare,5:->wooden-chest,6:speed-module>- ic= name="""#
        );
    }

    #[test]
    fn a_part_is_over_its_rectangle_and_the_dialog_s_parts_are_in_the_dialog() {
        let mut open = deco(plan(vec![], vec![]));
        assert_eq!(open.part_rect(Hit::Copy), Some(([776.0, 43.0, 28.0, 28.0], false)));
        assert_eq!(open.part_rect(Hit::Tab(Tab::Tiles)), Some(([545.0, 140.0, 82.0, 36.0], false)));
        assert_eq!(open.part_rect(Hit::Switch(true)), Some((open.blacklist_rect(), false)));
        open.press(Some(Hit::Pencil), MouseButton::Left);
        assert_eq!(open.part_rect(Hit::EditName), Some((EDIT_NAME, true)));
        assert_eq!(open.part_rect(Hit::Confirm), Some((EDIT_CONFIRM, true)));
        assert_eq!(open.part_rect(Hit::EditIcon(2)), Some(([135.0, 305.0, 40.0, 40.0], true)));
    }

    #[test]
    fn a_pick_and_the_source_of_its_picker_go_together() {
        let cases = [
            (Pick::Entity(4), Source::PlannerEntities),
            (Pick::Tile(4), Source::PlannerTiles),
            (Pick::Map(4, MapSide::From), Source::UpgradeFrom),
            (Pick::Map(4, MapSide::To), Source::UpgradeTo),
            (Pick::Icon(4), Source::Signals),
        ];
        for (pick, source) in cases {
            assert_eq!(source_of(pick), source, "{pick:?}");
            assert_eq!(pick_of(source, 4), Some(pick), "{source:?}");
        }
        assert_eq!(pick_of(Source::Items, 1), None, "the interface's own lists have no pick");
        assert_eq!(pick_of(Source::Fluids, 1), None);
    }

    #[test]
    fn the_places_of_a_pick_are_keyed_as_it_chooses_and_the_tiles_are_one_group() {
        let place = |name: &str, group: &str| ItemPlace {
            name: name.into(),
            group: group.into(),
            group_order: group.into(),
            subgroup: "s".into(),
            subgroup_order: "s".into(),
            order: "a".into(),
        };
        let mut db = PlannerDb::default();
        db.entities = vec![place("wooden-chest", "storage")];
        db.tiles = vec![place("concrete", "terrain")];
        db.upgrades = vec![place("entity/fast-belt", "logistics"), place("item/speed-module", "intermediate")];
        let names = |places: Vec<ItemPlace>| places.into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names(places(Pick::Entity(1), &db, None, false)), ["entity/wooden-chest"]);
        let tiles = places(Pick::Tile(1), &db, None, false);
        assert_eq!(names(tiles.clone()), ["tile/concrete"]);
        assert_eq!((tiles[0].group.as_str(), tiles[0].group_order.as_str()), ("tiles", "tiles"));
        assert_eq!(
            names(places(Pick::Map(1, MapSide::From), &db, None, true)),
            ["entity/fast-belt", "item/speed-module"]
        );
        assert!(places(Pick::Icon(1), &db, None, true).is_empty(), "an icon has no list here");
    }

    #[test]
    fn the_tooltips_say_the_header_the_slot_the_place_and_the_mode_as_the_game_does() {
        let mut words = Words::default();
        words.ui.insert(("gui".into(), "copy-this".into()), "Copy this".into());
        words.ui.insert(("deconstruction-tile-mode".into(), "always-description".into()), "Always".into());
        let open = deco(plan(vec![(1, filter("wooden-chest", None))], vec![]));
        assert_eq!(open.tip_subject(Hit::Copy, &words, &[]), Some(Subject::Text("Copy this".into())));
        let main = vec![Some((ItemId::normal("iron-plate"), 5))];
        assert_eq!(open.tip_subject(Hit::Main(1), &words, &main), Some(Subject::Item(ItemId::normal("iron-plate"))));
        assert_eq!(open.tip_subject(Hit::Main(2), &words, &main), None, "an empty slot");
        assert_eq!(open.tip_subject(Hit::Entity(1), &words, &[]), Some(Subject::Title("wooden-chest".into())));
        assert_eq!(open.tip_subject(Hit::Entity(2), &words, &[]), None, "an empty place");
        assert_eq!(open.hit_rect(Hit::Copy), Some([776.0, 43.0, 28.0, 28.0]));
        assert_eq!(open.hit_rect(Hit::Main(1)), Some([24.0, 77.0, 40.0, 40.0]));
        assert_eq!(open.hit_rect(Hit::Entity(1)), Some([460.0, 223.0, 40.0, 40.0]));

        let mut tiles = deco(plan(vec![], vec![(1, "concrete")]));
        tiles.tab = Tab::Tiles;
        tiles.list_open = true;
        assert_eq!(tiles.tip_subject(Hit::Row(1), &words, &[]), Some(Subject::Text("Always".into())));
        assert_eq!(tiles.tip_subject(Hit::Row(0), &words, &[]), None, "a row with no description");
        assert_eq!(tiles.tip_subject(Hit::Tile(1), &words, &[]), Some(Subject::Title("concrete".into())));
    }

    #[test]
    fn a_key_is_shown_as_its_item_or_its_name_in_the_language() {
        let words = Words::default();
        assert_eq!(key_subject("item/iron-plate", &words), Some(Subject::Item(ItemId::normal("iron-plate"))));
        assert_eq!(key_subject("entity/pipe", &words), Some(Subject::Title("pipe".into())));
        assert_eq!(key_subject("tile/concrete", &words), Some(Subject::Title("concrete".into())));
        assert_eq!(key_subject("fluid/water", &words), None, "another kind");
        assert_eq!(key_subject("pipe", &words), None, "no kind");
    }

    #[test]
    fn a_pick_is_over_its_place_and_an_icon_over_the_dialog_only() {
        let mut open = upgrade(vec![Mapping { index: 1, from: None, to: None }]);
        assert_eq!(open.pick_rect(Pick::Map(1, MapSide::To)), Some([500.0, 109.0, 40.0, 40.0]));
        assert_eq!(open.pick_rect(Pick::Entity(1)), None, "an upgrade has no entity filters");
        assert_eq!(open.pick_rect(Pick::Icon(2)), None, "no dialog, no icon");
        open.press(Some(Hit::Pencil), MouseButton::Left);
        assert_eq!(open.pick_rect(Pick::Icon(2)), Some([135.0, 305.0, 40.0, 40.0]), "the dialog's second icon");
    }

    #[test]
    fn the_keys_of_the_window_follow_the_list_then_the_dialog() {
        let mut open = deco(plan(vec![], vec![]));
        open.tab = Tab::Tiles;
        open.list_open = true;
        assert_eq!(open.escape(), Outcome::Nothing, "the list first");
        assert!(!open.list_open);
        assert_eq!(open.escape(), Outcome::Close);
        assert_eq!(open.enter(), Outcome::Nothing);
        assert!(!open.typing());
        assert!(!open.typed("a"));
        assert!(!open.backspace());
    }
}
