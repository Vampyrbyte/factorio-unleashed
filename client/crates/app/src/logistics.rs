//! The vehicle's logistics panel: the third panel of a car's or spidertron's window, right of its own, holding the
//! vehicle's logistic sections (their requests, in slots of ten to a row) and its logistic trash. The geometry, the
//! presses, a drag's release and the colours are pure and tested with the game's measures; the drawing goes through
//! `inventory` and `ui` like the other panels. Measures are interface pixels from the panel's top left unless said.

use unleashed_assets::Words;
use unleashed_assets::gui::{CheckStyle, GuiDb, Look};
use unleashed_protocol::{Command, ItemId, Logistics, QualityInfo, Request, Section};
use unleashed_render::{Renderer, UiQuad};

use crate::hand::Slot;
use crate::inventory::{self, SLOT, TITLE_COLOUR, label};
use crate::quality_bar::{self, Spec};
use crate::request::request_spec;
use crate::tooltip;
use crate::ui::{Align, BLACK, ICON, SLOT_INSET, TextAt, Ui, WHITE, short_count};

/// The panel's width (the same as the other panels').
pub const WIDTH: f64 = inventory::PANEL_W;
/// The header band's height.
const HEAD: f64 = 36.0;
/// The list's top, and its left edge and width.
const LIST_TOP: f64 = 72.0;
const LIST_X: f64 = 12.0;
const LIST_W: f64 = 400.0;
/// A section's header, and the slots' columns.
const SECTION_HEAD: f64 = 40.0;
const COLUMNS: u32 = 10;
/// The shortest list.
const MIN_LIST: f64 = 200.0;
/// How far the list moves with one notch of the wheel.
const SCROLL_STEP: f64 = 40.0;
/// The checkboxes' box, and the rows of the two top checkboxes (their middles).
const BOX: f64 = 16.0;
const LOGISTICS_MIDDLE: f64 = 18.0;
const TRASH_MIDDLE: f64 = 54.0;
/// A section's checkbox is at x 24, its name at x 46, its bin is 28 by 28 at x 380.
const CHECK_X: f64 = 24.0;
const NAME_X: f64 = 46.0;
const BIN_X: f64 = 380.0;
const BIN: f64 = 28.0;
/// The pencil's size, and its gap after the name.
const PENCIL: f64 = 16.0;
/// What a slot's look is multiplied by while its section or the logistics are off (measured: 45 becomes 31).
const OFF_SLOT: [f32; 4] = [0.69, 0.69, 0.69, 1.0];
/// The pencil's picture in its button.
const PENCIL_PICTURE: f64 = 10.0;
const PENCIL_GAP: f64 = 3.0;
/// The "Add section" button: x 16, width 392, height 28, and its top `ADD_BELOW` below the sections' height.
const ADD_X: f64 = 16.0;
const ADD_W: f64 = 392.0;
const ADD_H: f64 = 28.0;
const ADD_BELOW: f64 = 79.0;
/// The trash label's middle, below the list (as `TRASH_LABEL` from the list's bottom).
const TRASH_LABEL: f64 = 18.0;
const TRASH_LABEL_GAP: f64 = 36.0;

/// What the mouse is over in the logistics panel. Sections and slots are 1-based; `Trash` is the logistic trash slot
/// (1-based), which the chest window turns into its joined place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The "Vehicle logistics" checkbox (the vehicle's logistics switch).
    Logistics,
    /// The "Trash unrequested" checkbox.
    TrashUnrequested,
    /// A section's checkbox.
    Active(u32),
    /// A section's red bin.
    Bin(u32),
    /// A request slot: its section and slot.
    Request { section: u32, slot: u32 },
    /// The "Add section" button.
    Add,
    /// A trash slot.
    Trash(u32),
}

/// The layout of one section's header and slots: where it is (its top, scrolled), its rows, and whether it can be
/// edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub index: u32,
    pub top: f64,
    pub rows: u32,
    pub manual: bool,
}

/// The panel as one state lays it out (in panel interface pixels): the list's height `list`, its scroll, the sections'
/// `content` height, the sections' bands and the trash slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub list: f64,
    pub scroll: f64,
    pub content: f64,
    pub bands: Vec<Band>,
    pub trash: u32,
}

/// The rows of a section's slots: the row of its last used slot, and at least one (slot 10 is in row 2, as slot 12).
pub fn rows(section: &Section) -> u32 {
    let last = section.requests.iter().map(|r| r.slot).max().unwrap_or(0);
    last / COLUMNS + 1
}

/// A section's height: its header and its rows.
pub fn section_height(section: &Section) -> f64 {
    SECTION_HEAD + SLOT * f64::from(rows(section))
}

/// The sections' height together.
pub fn content_height(sections: &[Section]) -> f64 {
    sections.iter().map(section_height).sum()
}

/// The trash rows for `slots` trash slots, ten to a row.
pub fn trash_rows(slots: u32) -> u32 {
    slots.div_ceil(COLUMNS)
}

/// The list's height `L`: its content plus one slot's height, or as tall as the other panels' bottom `other` less the
/// room of the trash below (`other - 188 + 80 - 40 * rows`), whichever is taller.
pub fn list_height(content: f64, other: f64, rows: u32) -> f64 {
    (content + SLOT).max(other - 188.0 + 80.0 - SLOT * f64::from(rows))
}

/// The list's height for a content of `content` when the window is `over` interface pixels too tall for the screen: its
/// own height (see [`list_height`]) less `over`, but not less than what the other panels leave it, as they don't get
/// shorter. When the content then has to scroll, the height is rounded down to whole rows (40 pixels), so that no row
/// is cut at the list's edge, and is at least 200 (only then does the window shrink).
pub fn fit_height(content: f64, other: f64, rows: u32, over: f64) -> f64 {
    let own = list_height(content, other, rows);
    if over <= 0.0 {
        return own;
    }
    let list = (own - over).max(list_height(-SLOT, other, rows));
    if content + SLOT <= list { list } else { ((list / SLOT).floor() * SLOT).max(MIN_LIST) }
}

/// The bottom of the panel's content (panel pixels) for a content of `content` with `trash` trash slots, the other
/// panels' bottom `other` and the window's `over` (see [`list_height`] and [`fit_height`]).
pub fn bottom_for(content: f64, other: f64, trash: u32, over: f64) -> f64 {
    let rows = trash_rows(trash);
    let list = fit_height(content, other, rows, over);
    LIST_TOP + list + TRASH_LABEL_GAP + SLOT * f64::from(rows)
}

/// The furthest the list scrolls: its content (with one slot's height more) less its height, at least 0.
pub fn scroll_max(content: f64, list: f64) -> f64 {
    (content + SLOT - list).max(0.0)
}

/// The scroll after `steps` notches of the wheel (positive: down), within 0 to the largest scroll.
pub fn scrolled(scroll: f64, content: f64, list: f64, steps: i32) -> f64 {
    (scroll + f64::from(steps) * SCROLL_STEP).clamp(0.0, scroll_max(content, list))
}

/// A multiplier as its text: without trailing zeros ("2", "1.5").
pub fn multiplier_text(m: f64) -> String {
    let text = format!("{m:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A section's header text: its group's name (`empty` when it has none), with a multiplier other than 1 before it
/// ("2 × ").
pub fn header_text(section: &Section, name: &str, empty: &str) -> String {
    let name = if section.group.is_empty() { empty } else { name };
    if section.multiplier == 1.0 {
        name.to_string()
    } else {
        format!("{} × {name}", multiplier_text(section.multiplier))
    }
}

impl Geometry {
    /// The panel's geometry for `sections` with `trash` trash slots: `other` is the bottom of the taller of the other two
    /// panels' contents, `over` how many interface pixels the window is too tall (0 when it fits), `scroll` the list's
    /// scroll.
    pub fn new(sections: &[Section], trash: u32, other: f64, over: f64, scroll: f64) -> Self {
        let content = content_height(sections);
        let list = fit_height(content, other, trash_rows(trash), over);
        let scroll = scroll.clamp(0.0, scroll_max(content, list));
        let mut top = LIST_TOP - scroll;
        let mut bands = Vec::with_capacity(sections.len());
        for section in sections {
            bands.push(Band { index: section.index, top, rows: rows(section), manual: section.manual });
            top += section_height(section);
        }
        Self { list, scroll, content, bands, trash }
    }

    /// The list's box.
    pub fn list_box(&self) -> [f64; 4] {
        [LIST_X, LIST_TOP, LIST_W, self.list]
    }

    /// The rectangle of the logistics checkbox's row and of the trash checkbox's row.
    pub fn logistics_row(&self) -> [f64; 4] {
        [LIST_X, LOGISTICS_MIDDLE - BOX / 2.0, LIST_W, BOX]
    }

    /// The trash checkbox's row.
    pub fn trash_row(&self) -> [f64; 4] {
        [LIST_X, TRASH_MIDDLE - BOX / 2.0, LIST_W, BOX]
    }

    /// The "Add section" button: below the sections (`content` + 79, less the scroll, in the panel's coordinates).
    pub fn add_button(&self) -> [f64; 4] {
        [ADD_X, self.content + ADD_BELOW - self.scroll, ADD_W, ADD_H]
    }

    /// The "Trash slots" label's middle, and the trash cell `n` (1-based) rectangle.
    pub fn trash_label_middle(&self) -> f64 {
        LIST_TOP + self.list + TRASH_LABEL
    }

    /// The rectangle of trash slot `n` (1-based).
    pub fn trash_cell(&self, n: u32) -> [f64; 4] {
        let index = n.saturating_sub(1);
        let (row, col) = (f64::from(index / COLUMNS), f64::from(index % COLUMNS));
        [LIST_X + SLOT * col, LIST_TOP + self.list + TRASH_LABEL_GAP + SLOT * row, SLOT, SLOT]
    }

    /// The rectangle of slot `slot` (1-based) of a band.
    pub fn slot(band: &Band, slot: u32) -> [f64; 4] {
        let index = slot.saturating_sub(1);
        let (row, col) = (f64::from(index / COLUMNS), f64::from(index % COLUMNS));
        [LIST_X + SLOT * col, band.top + SECTION_HEAD + SLOT * row, SLOT, SLOT]
    }

    /// The section's checkbox rectangle.
    fn checkbox(band: &Band) -> [f64; 4] {
        [CHECK_X, band.top + SECTION_HEAD / 2.0 - BOX / 2.0, BOX, BOX]
    }

    fn bin(band: &Band) -> [f64; 4] {
        [BIN_X, band.top + 5.0, BIN, BIN]
    }

    fn pencil(band: &Band, x: f64) -> [f64; 4] {
        [x, band.top + SECTION_HEAD / 2.0 - PENCIL / 2.0, PENCIL, PENCIL]
    }

    /// What the point (panel interface pixels) is over: the checkboxes' rows, the trash slots, and in the list the
    /// add button, a section's checkbox, bin and its slots. The list shows only what it covers, so a slot
    /// scrolled out is neither hit nor drawn. None elsewhere.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        if inside(self.logistics_row(), point) {
            return Some(Hit::Logistics);
        }
        if inside(self.trash_row(), point) {
            return Some(Hit::TrashUnrequested);
        }
        if let Some(n) = (1..=self.trash).find(|n| inside(self.trash_cell(*n), point)) {
            return Some(Hit::Trash(n));
        }
        // The add button is below the sections, and is hit only where it is shown in the list.
        if self.shown(self.add_button()) && inside(self.add_button(), point) {
            return Some(Hit::Add);
        }
        if !inside(self.list_box(), point) {
            return None;
        }
        for band in &self.bands {
            if band.manual && self.shown(Self::bin(band)) && inside(Self::bin(band), point) {
                return Some(Hit::Bin(band.index));
            }
            if self.shown(Self::checkbox(band)) && inside(Self::checkbox(band), point) {
                return Some(Hit::Active(band.index));
            }
            for slot in 1..=band.rows * COLUMNS {
                let rect = Self::slot(band, slot);
                if self.shown(rect) && inside(rect, point) {
                    return Some(Hit::Request { section: band.index, slot });
                }
            }
        }
        None
    }

    /// Whether a part (in the panel's coordinates) lies wholly in the list, where it is drawn and hit. A part cut at
    /// the edge is neither: the one test for both.
    pub fn shown(&self, rect: [f64; 4]) -> bool {
        visible(rect, self.list_box())
    }

    /// The checkbox of section `index`, in the panel's coordinates, if it is shown.
    pub fn section_box(&self, index: u32) -> Option<[f64; 4]> {
        self.band(index).map(Self::checkbox)
    }

    /// The bin of section `index`, in the panel's coordinates: only a manual section has one.
    pub fn section_bin(&self, index: u32) -> Option<[f64; 4]> {
        self.band(index).filter(|b| b.manual).map(Self::bin)
    }

    /// The rectangle of slot `slot` of section `index`, in the panel's coordinates, if the section is shown.
    pub fn slot_rect(&self, index: u32, slot: u32) -> Option<[f64; 4]> {
        self.band(index).map(|band| Self::slot(band, slot))
    }

    /// The pencil of section `index` (its group's change), in the panel's coordinates: after the name, which is
    /// `name_width` interface pixels long. Only a manual section that is shown has one.
    pub fn group_pencil(&self, index: u32, name_width: f64) -> Option<[f64; 4]> {
        let band = self.band(index).filter(|b| b.manual)?;
        let head = [CHECK_X, band.top, WIDTH - CHECK_X * 2.0, SECTION_HEAD];
        let rect = Self::pencil(band, NAME_X + name_width + PENCIL_GAP);
        (self.shown(head) && self.shown(rect)).then_some(rect)
    }

    /// Whether a point (panel interface pixels) is over the list, where the wheel scrolls it.
    pub fn over_list(&self, point: (f64, f64)) -> bool {
        inside(self.list_box(), point)
    }

    /// The band of section `index`, if it is shown.
    pub fn band(&self, index: u32) -> Option<&Band> {
        self.bands.iter().find(|b| b.index == index)
    }

    /// The slot of section `index` a drag is over, clamped to the section's own rows and columns: the cell under
    /// `point`, with its column and row held inside the section. None when the section is not shown.
    pub fn drag_target(&self, index: u32, point: (f64, f64)) -> Option<u32> {
        let band = self.band(index)?;
        let col = ((point.0 - LIST_X) / SLOT).floor().clamp(0.0, f64::from(COLUMNS - 1)) as u32;
        let row = ((point.1 - band.top - SECTION_HEAD) / SLOT).floor().clamp(0.0, f64::from(band.rows - 1)) as u32;
        Some(row * COLUMNS + col + 1)
    }
}

/// Whether a point is inside a rectangle (x, y, width, height), the edges included on the left and top.
fn inside(rect: [f64; 4], point: (f64, f64)) -> bool {
    point.0 >= rect[0] && point.0 < rect[0] + rect[2] && point.1 >= rect[1] && point.1 < rect[1] + rect[3]
}

/// The request of section `section` in slot `slot`, if it has one.
pub fn request_in(sections: &[Section], section: u32, slot: u32) -> Option<&Request> {
    sections.iter().find(|s| s.index == section)?.requests.iter().find(|r| r.slot == slot)
}

/// The command a press does (`unit` is the vehicle's): the checkboxes, the add button and a section's bin and checkbox
/// with a plain left press; a right press on a used slot of an editable section clears it. A section that can't be
/// edited does nothing with its checkbox and slots. The pencil (the group's change) is LO2's.
pub fn press(unit: u64, hit: Hit, left: bool, logistics: &Logistics) -> Option<Command> {
    let manual = |index: u32| logistics.sections.iter().find(|s| s.index == index).is_some_and(|s| s.manual);
    match hit {
        Hit::Logistics if left => {
            Some(Command::SetLogistics { unit, trash_unrequested: None, on: Some(!logistics.on) })
        }
        Hit::TrashUnrequested if left => {
            Some(Command::SetLogistics { unit, trash_unrequested: Some(!logistics.trash_unrequested), on: None })
        }
        Hit::Add if left => {
            Some(Command::SetSection { unit, section: 0, remove: false, group: None, active: None, multiplier: None })
        }
        Hit::Active(index) if left && manual(index) => {
            let active = logistics.sections.iter().find(|s| s.index == index).map(|s| s.active)?;
            Some(Command::SetSection {
                unit,
                section: index,
                remove: false,
                group: None,
                active: Some(!active),
                multiplier: None,
            })
        }
        Hit::Bin(index) if left && manual(index) => Some(Command::SetSection {
            unit,
            section: index,
            remove: true,
            group: None,
            active: None,
            multiplier: None,
        }),
        Hit::Request { section, slot } if !left && manual(section) => {
            request_in(&logistics.sections, section, slot)?;
            Some(Command::SetRequest { unit, section, slot, item: None, min: 0, max: None, quality: None })
        }
        _ => None,
    }
}

/// Whether a press of `hit` starts a drag of a request: a left press on a slot of an editable (manual) section. A
/// slot of a section that can't be edited does nothing.
pub fn starts_drag(hit: Hit, left: bool, logistics: &Logistics) -> bool {
    matches!(hit, Hit::Request { section, .. } if left && logistics.sections.iter().any(|s| s.index == section && s.manual))
}

/// What a drag's release does: from a used slot to another slot of the same section, the two requests swap (a gap
/// moves too). None when the drag stayed in its slot, the section can't be edited, or the source is empty.
pub fn release(unit: u64, from: Hit, to: Option<u32>, logistics: &Logistics) -> Option<Command> {
    let Hit::Request { section, slot } = from else { return None };
    let target = to?;
    let editable = logistics.sections.iter().any(|s| s.index == section && s.manual);
    if !editable || target == slot || request_in(&logistics.sections, section, slot).is_none() {
        return None;
    }
    Some(Command::SwapRequests { unit, section, a: slot, b: target })
}

/// What hovering over a part of the panel shows: the subject of its box and the part's rectangle in the panel's
/// coordinates. None when the part has no box. A request shows its item's box; a checkbox or a bin shows a line of text.
pub fn tip(
    geometry: &Geometry,
    hit: Hit,
    state: &Logistics,
    trunk: &[Slot],
    qualities: &[QualityInfo],
    words: &Words,
) -> Option<(tooltip::Subject, [f64; 4])> {
    match hit {
        Hit::Logistics => Some((
            tooltip::Subject::Text(words.ui("gui-character", "personal-logistics-description").to_string()),
            geometry.logistics_row(),
        )),
        Hit::TrashUnrequested => Some((
            tooltip::Subject::Text(words.ui("", "trash-not-requested-items-tooltip").to_string()),
            geometry.trash_row(),
        )),
        Hit::Bin(index) => {
            let band = geometry.band(index)?;
            let text = words.ui("gui-logistic", "remove-logistic-section").to_string();
            Some((tooltip::Subject::Text(text), Geometry::bin(band)))
        }
        Hit::Request { section, slot } => {
            let band = geometry.band(section)?;
            let request = request_in(&state.sections, section, slot)?;
            let multiplier = state.sections.iter().find(|s| s.index == section)?.multiplier;
            let subject = tooltip::Subject::Request {
                item: ItemId::new(&request.item, &request.quality),
                held: in_trunk(trunk, &request.item, &request_spec(request), qualities),
                needed: (f64::from(request.min) * multiplier).ceil() as u32,
            };
            Some((subject, Geometry::slot(band, slot)))
        }
        _ => None,
    }
}

/// Whether a request's slot is shown red: the vehicle's trunk holds less than its minimum times the section's
/// multiplier (`in_trunk` is the trunk's count of the item).
pub fn short(in_trunk: u32, min: u32, multiplier: f64) -> bool {
    f64::from(in_trunk) < f64::from(min) * multiplier
}

/// The count of `item` in the trunk slots whose quality `spec` covers: a request counts every quality it covers (any
/// quality counts all of the item). A stack's quality the list doesn't have is not covered, unless the spec is any.
pub fn in_trunk(trunk: &[Slot], item: &str, spec: &Spec, qualities: &[QualityInfo]) -> u32 {
    trunk
        .iter()
        .flatten()
        .filter(|(stack, _)| stack.name() == item && covered(spec, stack, qualities))
        .map(|(_, n)| *n)
        .sum()
}

/// Whether `spec` covers the quality of `stack` (normal when it has none).
fn covered(spec: &Spec, stack: &ItemId, qualities: &[QualityInfo]) -> bool {
    match spec {
        Spec::Any => true,
        Spec::Is { .. } => quality_bar::level_of(stack.quality().unwrap_or("normal"), qualities)
            .is_some_and(|level| quality_bar::covers(spec, level, qualities)),
    }
}

/// The log line for a command this panel sends (`window: ...`), or None when it logs nothing.
pub fn log_line(command: &Command, logistics: &Logistics) -> Option<String> {
    match command {
        Command::SetLogistics { on: Some(on), .. } => Some(format!("window: logistics {}", switch(*on))),
        Command::SetLogistics { trash_unrequested: Some(tu), .. } => {
            Some(format!("window: trash unrequested {}", switch(*tu)))
        }
        Command::SetSection { section: 0, .. } => {
            Some(format!("window: section {} added", logistics.sections.len() + 1))
        }
        Command::SetSection { section, remove: true, .. } => Some(format!("window: section {section} removed")),
        Command::SetSection { section, active: Some(on), .. } => {
            Some(format!("window: section {section} {}", switch(*on)))
        }
        Command::SetRequest { section, slot, item: None, .. } => {
            Some(format!("window: request {section}/{slot} cleared"))
        }
        Command::SetRequest { section, slot, item: Some(item), min, max, .. } => {
            let max = max.map_or("inf".to_string(), |m| m.to_string());
            Some(format!("window: request {section}/{slot} {item} {min}-{max}"))
        }
        Command::SwapRequests { section, a, b, .. } => Some(format!("window: request {section}/{a} swapped with {b}")),
        Command::SetSection { section, group: Some(name), multiplier, .. } => Some(match multiplier {
            Some(m) => format!("window: section {section} group {name} x{}", multiplier_text(*m)),
            None => format!("window: section {section} group {name}"),
        }),
        Command::DeleteGroup { group, .. } => Some(format!("window: group {group} deleted")),
        _ => None,
    }
}

/// "on" or "off".
fn switch(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// What the logistics panel shows at one frame.
pub struct View<'a> {
    pub logistics: &'a Logistics,
    /// The vehicle's trunk (its items' counts for the red slots) and its trash slots.
    pub trunk: &'a [Slot],
    pub trash: &'a [Slot],
    /// The game's qualities (a request's count covers the qualities it takes).
    pub qualities: &'a [QualityInfo],
    /// The mouse's hit in the panel, if any.
    pub hit: Option<Hit>,
    /// The section and slot whose "Set request" dialog is open, drawn in the selected look (as the picker's slot is).
    pub editing: Option<(u32, u32)>,
    /// The words of the panel's labels, and the header's name for an empty group.
    pub words: &'a Words,
}

/// The item sprite's layers and the count's text for a request slot: the maximum at the upper right (none when there is
/// no maximum) and the minimum at the lower right, as the game writes them.
pub fn request_numbers(request: &Request) -> (Option<String>, String) {
    (request.max.map(short_count), short_count(request.min))
}

/// Draws the logistics panel's quads: the header band, the two checkboxes with their labels, the list's deep frame and
/// its sections (headers, slots with their requests), the add button, the trash label and the trash cells. Everything
/// outside the list is not drawn in it.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    geometry: &Geometry,
    place: &dyn Fn([f64; 4]) -> [f64; 4],
    scale: f64,
    out: &mut Vec<UiQuad>,
) {
    let logistics = view.logistics;
    let list = geometry.list_box();
    // A point of the panel (its interface pixels) in window pixels, and a rectangle likewise.
    let point = |x: f64, y: f64| {
        let r = place([x, y, 0.0, 0.0]);
        [r[0], r[1]]
    };
    let bold = gui.fonts.get("default-bold").or_else(|| gui.fonts.get("default-semibold"));
    let plain = gui.fonts.get("default");
    if let Some(frame) = gui.frames.get("subheader_frame") {
        ui.look(out, &frame.look, place([0.0, 0.0, WIDTH, HEAD]), scale);
    }
    // The two checkboxes: the first one's label is in the title colour and bold, the second one's is plain. The second's
    // words stand before any section of the game's file.
    let switches = [
        (
            LOGISTICS_MIDDLE,
            logistics.on,
            ("gui-logistic", "vehicle-logistics-and-trash"),
            view.hit == Some(Hit::Logistics),
        ),
        (
            TRASH_MIDDLE,
            logistics.trash_unrequested,
            ("", "trash-not-requested-items"),
            view.hit == Some(Hit::TrashUnrequested),
        ),
    ];
    for (middle, on, (section, key), hovered) in switches {
        checkbox(ui, out, gui, place([12.0, middle - BOX / 2.0, BOX, BOX]), on, hovered, scale);
        let (font, colour) = if section.is_empty() { (plain, WHITE) } else { (bold, TITLE_COLOUR) };
        if let Some(font) = font {
            let text = view.words.ui(section, key);
            label(ui, renderer, out, font, point(34.0, middle), text, colour, scale);
        }
    }
    // The list: a deep frame, and the sections whose rectangles lie wholly in it.
    if let Some(frame) = gui.frames.get("deep_frame_in_shallow_frame") {
        ui.look(out, &frame.look, place(list), scale);
    }
    let empty = view.words.ui("gui-train", "empty-train-group");
    for band in &geometry.bands {
        let Some(section) = logistics.sections.iter().find(|s| s.index == band.index) else { continue };
        let on_side = section.active && logistics.on;
        let head = [CHECK_X, band.top, WIDTH - CHECK_X * 2.0, SECTION_HEAD];
        // A part cut at the list's edge is neither drawn nor hit (see `Geometry::shown`).
        let check = Geometry::checkbox(band);
        if geometry.shown(check) {
            let hovered = view.hit == Some(Hit::Active(band.index));
            checkbox(ui, out, gui, place(check), section.active, hovered, scale);
        }
        if visible(head, list) {
            let name = header_text(section, &section.group, empty);
            if let Some(font) = bold {
                label(
                    ui,
                    renderer,
                    out,
                    font,
                    point(NAME_X, band.top + SECTION_HEAD / 2.0),
                    &name,
                    TITLE_COLOUR,
                    scale,
                );
            }
            if band.manual {
                let name_w = bold.map_or(0.0, |f| f64::from(ui.text_width(f, f.size * scale as f32, &name)) / scale);
                let pencil = Geometry::pencil(band, NAME_X + name_w + PENCIL_GAP);
                // A small button with the look of any button (its style names none of its own). Cut at the list's edge,
                // it is not drawn (see `Geometry::shown`).
                if geometry.shown(pencil) {
                    if let Some(style) = gui.buttons.get("button") {
                        ui.look(out, &style.normal, place(pencil), scale);
                    }
                    if let Some(picture) = gui.sprites.get("rename_icon") {
                        inventory::centred(
                            ui,
                            out,
                            &inventory::fit(picture, PENCIL_PICTURE),
                            place(pencil),
                            scale,
                            1.0,
                        );
                    }
                }
                let bin = Geometry::bin(band);
                let style = gui.buttons.get("tool_button_red").filter(|_| geometry.shown(bin));
                if let Some(style) = style {
                    let look = if view.hit == Some(Hit::Bin(band.index)) { &style.hovered } else { &style.normal };
                    ui.look(out, look, place(bin), scale);
                }
                if let Some(picture) = gui.sprites.get("trash").filter(|_| geometry.shown(bin)) {
                    inventory::centred(ui, out, &inventory::fit(picture, BIN - 8.0), place(bin), scale, 1.0);
                }
            }
        }
        for slot in 1..=band.rows * COLUMNS {
            let cell = Geometry::slot(band, slot);
            if !visible(cell, list) {
                continue;
            }
            let request = section.requests.iter().find(|r| r.slot == slot);
            let hovered = view.hit == Some(Hit::Request { section: band.index, slot });
            // The slot whose dialog is open is lit, as a picker's chosen slot is.
            let lit = hovered || view.editing == Some((band.index, slot));
            // Red while the trunk is short; off (section or logistics) gives a darker slot and no red.
            let red = on_side
                && request.is_some_and(|r| {
                    short(in_trunk(view.trunk, &r.item, &request_spec(r), view.qualities), r.min, section.multiplier)
                });
            let style = if red { gui.buttons.get("red_slot_button") } else { gui.buttons.get("slot_button") };
            if let Some(style) = style {
                let look = if lit { &style.hovered } else { &style.normal };
                let colour = if on_side || lit { WHITE } else { OFF_SLOT };
                ui.look_tinted(out, look, place(cell), scale, colour);
            }
            if let Some(r) = request {
                draw_request(ui, renderer, gui, out, r, place(cell), on_side, scale);
            }
        }
    }
    // The "Add section" button, below the sections (in the panel's coordinates, not the list's).
    let add = geometry.add_button();
    let shown_add = geometry.shown(add);
    if let Some(style) = gui.buttons.get("button").filter(|_| shown_add) {
        let look = if view.hit == Some(Hit::Add) { &style.hovered } else { &style.normal };
        ui.look(out, look, place(add), scale);
    }
    if let Some(font) = plain.filter(|_| shown_add) {
        let text = view.words.ui("gui-logistic", "add-section");
        let width = f64::from(ui.text_width(font, font.size * scale as f32, text)) / scale;
        let at = point(add[0] + (add[2] - width) / 2.0, add[1] + add[3] / 2.0);
        label(ui, renderer, out, font, at, text, BLACK, scale);
    }
    // The trash: its label, then its cells, ten to a row below the list.
    if let Some(font) = bold {
        let text = view.words.ui("gui-logistic", "trash-slots");
        label(ui, renderer, out, font, point(LIST_X, geometry.trash_label_middle()), text, WHITE, scale);
    }
    for n in 1..=geometry.trash {
        let cell = geometry.trash_cell(n);
        if let Some(style) = gui.buttons.get("inventory_slot") {
            let hovered = view.hit == Some(Hit::Trash(n));
            ui.look(out, if hovered { &style.hovered } else { &style.normal }, place(cell), scale);
        }
        let rect = place(cell);
        match view.trash.get(n as usize - 1).and_then(Option::as_ref) {
            Some((name, count)) => {
                if let Some(layers) = gui.icons.get(name.name()) {
                    ui.item_in_slot(renderer, out, gui, name.name(), layers, rect, scale, *count, name.quality());
                }
            }
            None => {
                if let Some(picture) = gui.sprites.get("empty_trash_slot") {
                    inventory::centred(ui, out, &inventory::fit(picture, ICON), rect, scale, 0.5);
                }
            }
        }
    }
}

/// Draws one checkbox at `rect` (window pixels): its box, its mark when `on`, and the hover.
pub(crate) fn checkbox(
    ui: &mut Ui,
    out: &mut Vec<UiQuad>,
    gui: &GuiDb,
    rect: [f64; 4],
    on: bool,
    hovered: bool,
    scale: f64,
) {
    let Some(check) = gui.checkbox.as_ref() else { return };
    check_look(ui, out, check, rect, on, hovered, scale);
}

/// Draws one check style (a checkbox's, or a radio button's) at `rect` (window pixels): its box, its mark when `on`,
/// and the hover. [`checkbox`] is this with the checkbox's style.
pub(crate) fn check_look(
    ui: &mut Ui,
    out: &mut Vec<UiQuad>,
    check: &CheckStyle,
    rect: [f64; 4],
    on: bool,
    hovered: bool,
    scale: f64,
) {
    let look: &Look = match (on, hovered) {
        (true, true) => &check.selected_hovered,
        (true, false) => &check.selected,
        (false, true) => &check.hovered,
        (false, false) => &check.normal,
    };
    ui.look(out, look, rect, scale);
    if on {
        ui.look(out, &check.mark, rect, scale);
    }
}

/// Draws one request in its slot `rect` (window pixels): its icon, its minimum at the lower right and its maximum at the
/// upper right when it has one. Off (its section or the logistics switched off), the icon and the numbers are in half
/// their colour.
#[allow(clippy::too_many_arguments)]
fn draw_request(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    request: &Request,
    rect: [f64; 4],
    on: bool,
    scale: f64,
) {
    let Some(layers) = gui.icons.get(&request.item) else { return };
    let (max, min) = request_numbers(request);
    let icon_at = [rect[0] + SLOT_INSET * scale, rect[1] + SLOT_INSET * scale];
    let (alpha, colour) = if on { (1.0, WHITE) } else { (0.5, [0.5; 4]) };
    let spec = Some((request.quality.as_str(), request.comparator.as_str()));
    ui.filter_icon(renderer, out, gui, layers, icon_at, scale, alpha, spec);
    let Some(font) = gui.fonts.get("count-font") else { return };
    let outline = if font.border { scale as f32 } else { 0.0 };
    let size = font.size * scale as f32;
    let right = icon_at[0] + ICON * scale;
    let low = TextAt { x: right, y: icon_at[1] + (ICON - 2.0) * scale, align: Align::Right, middle: false };
    ui.text(renderer, out, font, size, &min, low, colour, outline);
    if let Some(max) = max {
        // One line (12) above the minimum, as the game has the two.
        let high = TextAt { x: right, y: low.y - 12.0 * scale, align: Align::Right, middle: false };
        ui.text(renderer, out, font, size, &max, high, colour, outline);
    }
}

/// Whether a rectangle lies wholly in the list's box: the rest of it is neither drawn nor hit.
fn visible(rect: [f64; 4], list: [f64; 4]) -> bool {
    rect[0] >= list[0]
        && rect[1] >= list[1]
        && rect[0] + rect[2] <= list[0] + list[2]
        && rect[1] + rect[3] <= list[1] + list[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spec of one quality with "=".
    fn equal(quality: &str) -> Spec {
        Spec::Is { quality: quality.into(), comparator: "=".into() }
    }

    /// The game's qualities of the tests: normal, uncommon and rare, all unlocked.
    fn game_qualities() -> Vec<QualityInfo> {
        [("normal", 0), ("uncommon", 1), ("rare", 2)]
            .into_iter()
            .map(|(name, level)| QualityInfo { name: name.into(), level, unlocked: true })
            .collect()
    }

    #[test]
    fn a_request_counts_every_quality_its_comparator_covers() {
        let trunk: Vec<Slot> = vec![
            Some((ItemId::normal("wood"), 4)),
            Some((ItemId::new("wood", "uncommon"), 3)),
            Some((ItemId::new("wood", "rare"), 6)),
        ];
        let at_least_uncommon = Spec::Is { quality: "uncommon".into(), comparator: "≥".into() };
        assert_eq!(in_trunk(&trunk, "wood", &at_least_uncommon, &game_qualities()), 9, "uncommon and rare");
        let above_normal = Spec::Is { quality: "normal".into(), comparator: ">".into() };
        assert_eq!(in_trunk(&trunk, "wood", &above_normal, &game_qualities()), 9);
        assert_eq!(in_trunk(&trunk, "wood", &equal("rare"), &[]), 0, "a quality the list doesn't have counts none");
        assert_eq!(in_trunk(&trunk, "wood", &Spec::Any, &[]), 13, "any quality counts all, even without a list");
    }

    /// A request in slot `slot` of an item, between `min` and `max`.
    fn request(slot: u32, item: &str, min: u32, max: Option<u32>) -> Request {
        Request { slot, item: item.into(), quality: "normal".into(), comparator: "=".into(), min, max }
    }

    /// A section with the given index and requests, active, manual and in no group.
    fn section(index: u32, requests: Vec<Request>) -> Section {
        Section { index, group: String::new(), active: true, multiplier: 1.0, manual: true, requests }
    }

    /// The vehicle's logistics with `sections`, switched on, trash unrequested off.
    fn state(sections: Vec<Section>) -> Logistics {
        Logistics { on: true, trash_unrequested: false, sections, groups: None }
    }

    #[test]
    fn a_section_has_one_row_and_one_more_for_every_ten_slots() {
        assert_eq!(rows(&section(1, vec![])), 1, "no requests: one row");
        assert_eq!(rows(&section(1, vec![request(10, "a", 1, None)])), 2, "slot 10 gives two rows");
        assert_eq!(rows(&section(1, vec![request(12, "a", 1, None)])), 2, "slot 12 gives two rows");
        assert_eq!(section_height(&section(1, vec![request(12, "a", 1, None)])), 40.0 + 80.0);
        assert_eq!(content_height(&[section(1, vec![]), section(2, vec![request(3, "a", 1, None)])]), 80.0 + 80.0);
    }

    #[test]
    fn the_list_is_as_tall_as_the_content_or_the_other_panels_less_the_trash() {
        // Content 80 (+40 = 120) against the other panels' 500 less two trash rows: 500 - 188 = 312.
        assert_eq!(list_height(80.0, 500.0, 2), 312.0);
        // A long content makes the list as long as it is plus one slot.
        assert_eq!(list_height(400.0, 500.0, 2), 440.0);
        // The shortest content, with a short other panel: content plus 40.
        assert_eq!(list_height(40.0, 100.0, 2), 80.0);
    }

    #[test]
    fn a_window_too_tall_shrinks_the_list_to_200_first() {
        assert_eq!(fit_height(80.0, 500.0, 2, 0.0), 312.0, "fits: as tall as the other panels leave it");
        assert_eq!(fit_height(80.0, 500.0, 2, 50.0), 312.0, "too tall, but the other panels are as tall");
        assert_eq!(fit_height(360.0, 300.0, 2, 80.0), 320.0, "400 less 80");
        assert_eq!(fit_height(360.0, 300.0, 2, 90.0), 280.0, "310, rounded down to whole rows");
        assert_eq!(fit_height(360.0, 300.0, 2, 500.0), 200.0, "never shorter than 200");
        assert_eq!(fit_height(720.0, 696.0, 2, 500.0), 480.0, "508 beside a tank's trunk, in whole rows");
    }

    #[test]
    fn the_list_scrolls_by_40_to_the_content_plus_one_slot_less_the_list() {
        let content = 400.0;
        assert_eq!(scroll_max(content, 200.0), 240.0);
        assert_eq!(scroll_max(content, 500.0), 0.0, "all shown: no scroll");
        assert_eq!(scrolled(0.0, content, 200.0, 2), 80.0);
        assert_eq!(scrolled(0.0, content, 200.0, -1), 0.0, "not above the top");
        assert_eq!(scrolled(200.0, content, 200.0, 1), 240.0, "not past the end");
    }

    #[test]
    fn a_multiplier_is_written_without_trailing_zeros_and_the_header_has_it_before_the_name() {
        assert_eq!(multiplier_text(2.0), "2");
        assert_eq!(multiplier_text(1.5), "1.5");
        let mut s = section(1, vec![]);
        s.group = "Ammo".into();
        assert_eq!(header_text(&s, "Ammo", "empty"), "Ammo");
        s.multiplier = 2.0;
        assert_eq!(header_text(&s, "Ammo", "empty"), "2 × Ammo");
        s.group = String::new();
        assert_eq!(header_text(&s, "Ammo", "empty"), "2 × empty");
    }

    #[test]
    fn slots_are_forty_by_forty_from_the_section_s_top_in_ten_columns() {
        let band = Band { index: 1, top: 100.0, rows: 2, manual: true };
        assert_eq!(Geometry::slot(&band, 1), [12.0, 140.0, 40.0, 40.0]);
        assert_eq!(Geometry::slot(&band, 11), [12.0, 180.0, 40.0, 40.0], "slot 11 starts the second row");
        assert_eq!(Geometry::slot(&band, 10), [372.0, 140.0, 40.0, 40.0]);
    }

    #[test]
    fn the_trash_cells_sit_below_the_list_ten_to_a_row() {
        let g = Geometry::new(&[], 12, 500.0, 0.0, 0.0);
        assert_eq!(g.list, 312.0);
        assert_eq!(g.trash_cell(1), [12.0, 72.0 + 312.0 + 36.0, 40.0, 40.0]);
        assert_eq!(g.trash_cell(11), [12.0, 72.0 + 312.0 + 36.0 + 40.0, 40.0, 40.0]);
        // Two trash rows end the content at H: the bottom is the other panels' bottom.
        assert_eq!(bottom_for(0.0, 500.0, 12, 0.0), 500.0);
        assert_eq!(g.trash_label_middle(), 72.0 + 312.0 + 18.0);
    }

    #[test]
    fn the_add_button_sits_at_content_plus_79() {
        let g = Geometry::new(&[section(1, vec![])], 10, 500.0, 0.0, 0.0);
        assert_eq!(g.add_button(), [16.0, 80.0 + 79.0, 392.0, 28.0]);
    }

    #[test]
    fn a_click_finds_the_checkboxes_the_bins_and_the_slots() {
        // Section 1 (one row, top 72) and section 2 (top 152); the list is 352 tall (other panels 500, one trash row).
        let s = vec![section(1, vec![request(2, "iron-plate", 50, None)]), section(2, vec![])];
        let g = Geometry::new(&s, 10, 500.0, 0.0, 0.0);
        assert_eq!(g.list, 352.0);
        assert_eq!(g.hit((100.0, 18.0)), Some(Hit::Logistics));
        assert_eq!(g.hit((100.0, 54.0)), Some(Hit::TrashUnrequested));
        // The checkbox is 16 square at x 24, its top at top + 12.
        assert_eq!(g.hit((30.0, 92.0)), Some(Hit::Active(1)), "the first section's checkbox");
        assert_eq!(g.hit((390.0, 90.0)), Some(Hit::Bin(1)), "the red bin at x 380, top + 5");
        // Slot 2 of section 1 is at column 1 of row 0: x 52 to 92, top 112 (the header is 40 high).
        assert_eq!(g.hit((60.0, 120.0)), Some(Hit::Request { section: 1, slot: 2 }));
        // Section 2's header top is 152: its checkbox, and its first slot below its header.
        assert_eq!(g.hit((30.0, 172.0)), Some(Hit::Active(2)));
        assert_eq!(g.hit((20.0, 200.0)), Some(Hit::Request { section: 2, slot: 1 }));
        assert_eq!(g.hit((60.0, 600.0)), None, "below the trash is nothing");
    }

    #[test]
    fn a_slot_scrolled_out_of_the_list_is_not_hit() {
        // Five rows of section 1 (slot 40) and four of section 2 (slot 30): 440 of content; the window is 350 too tall,
        // so the list is 200 and scrolls 280 at most. Scrolled 200, section 1's top is -128.
        let s = vec![section(1, vec![request(40, "a", 1, None)]), section(2, vec![request(30, "b", 1, None)])];
        let g = Geometry::new(&s, 10, 100.0, 350.0, 200.0);
        assert_eq!((g.list, g.scroll), (200.0, 200.0));
        assert_eq!(g.bands[0].top, -128.0);
        // Above the list's top (72), below the trash checkbox's row (to 62): nothing is hit, even over a slot.
        assert_eq!(g.hit((20.0, 66.0)), None);
        // Row 4 of section 1 (y 72 to 112) is shown: slot 41 is its first.
        assert_eq!(g.hit((20.0, 75.0)), Some(Hit::Request { section: 1, slot: 41 }));
    }

    /// Every part that is hit is drawn, and at the greatest scroll the add button and the last section's last row are
    /// shown: for several contents, windows that are too tall and scrolls.
    #[test]
    fn every_part_that_is_hit_is_drawn_and_the_last_row_and_the_button_are_reachable() {
        let long = |n: u32| section(1, (1..=n).map(|s| request(s, "a", 1, None)).collect());
        let contents = [
            vec![section(1, vec![]), section(2, vec![request(3, "a", 1, None)])],
            vec![long(30), section(2, vec![request(12, "b", 1, None)])],
            vec![long(25), long(14), section(3, vec![])],
        ];
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        for sections in &contents {
            for over in [0.0, 30.0, 70.0, 350.0] {
                for steps in 0..=12 {
                    let g = Geometry::new(sections, 10, 300.0, over, f64::from(steps) * SCROLL_STEP);
                    for band in &g.bands {
                        let check = Geometry::checkbox(band);
                        assert_eq!(g.hit(centre(check)) == Some(Hit::Active(band.index)), g.shown(check));
                        for slot in 1..=band.rows * COLUMNS {
                            let rect = Geometry::slot(band, slot);
                            let hit = g.hit(centre(rect)) == Some(Hit::Request { section: band.index, slot });
                            assert_eq!(hit, g.shown(rect), "slot {slot} of section {}", band.index);
                        }
                    }
                    let add = g.add_button();
                    assert_eq!(g.hit(centre(add)) == Some(Hit::Add), g.shown(add));
                }
                // At the greatest scroll the button and the last row of the last section are reachable.
                let end = Geometry::new(sections, 10, 300.0, over, 1e9);
                let band = end.bands.last().unwrap();
                let last = Geometry::slot(band, (band.rows - 1) * COLUMNS + 1);
                assert!(end.shown(end.add_button()), "the button, at the greatest scroll");
                assert!(end.shown(last), "the last row, at the greatest scroll");
                assert_eq!(
                    end.hit(centre(last)),
                    Some(Hit::Request { section: band.index, slot: (band.rows - 1) * COLUMNS + 1 })
                );
            }
        }
    }

    #[test]
    fn a_drag_is_clamped_to_its_section_s_rows_and_columns() {
        let s = vec![section(1, vec![request(1, "a", 1, None)]), section(2, vec![])];
        let g = Geometry::new(&s, 10, 500.0, 0.0, 0.0);
        // Section 1 has one row of ten: a point far right and below stays in column 10, row 1.
        assert_eq!(g.drag_target(1, (900.0, 900.0)), Some(10));
        assert_eq!(g.drag_target(1, (-50.0, -50.0)), Some(1));
        // The second section's row is the one under the point.
        let second = g.band(2).unwrap().top;
        assert_eq!(g.drag_target(2, (60.0, second + 40.0 + 5.0)), Some(2));
        assert_eq!(g.drag_target(9, (0.0, 0.0)), None, "no such section");
    }

    #[test]
    fn a_plain_left_press_on_a_checkbox_or_button_sends_its_command() {
        let s = state(vec![section(1, vec![]), Section { manual: false, ..section(2, vec![]) }]);
        assert_eq!(
            press(7, Hit::Logistics, true, &s),
            Some(Command::SetLogistics { unit: 7, trash_unrequested: None, on: Some(false) })
        );
        assert_eq!(
            press(7, Hit::TrashUnrequested, true, &s),
            Some(Command::SetLogistics { unit: 7, trash_unrequested: Some(true), on: None })
        );
        assert_eq!(
            press(7, Hit::Add, true, &s),
            Some(Command::SetSection {
                unit: 7,
                section: 0,
                remove: false,
                group: None,
                active: None,
                multiplier: None
            })
        );
        assert_eq!(
            press(7, Hit::Active(1), true, &s),
            Some(Command::SetSection {
                unit: 7,
                section: 1,
                remove: false,
                group: None,
                active: Some(false),
                multiplier: None
            })
        );
        assert_eq!(
            press(7, Hit::Bin(1), true, &s),
            Some(Command::SetSection {
                unit: 7,
                section: 1,
                remove: true,
                group: None,
                active: None,
                multiplier: None
            })
        );
        // Not in a right press, and not for a section that can't be edited.
        assert_eq!(press(7, Hit::Logistics, false, &s), None);
        assert_eq!(press(7, Hit::Active(2), true, &s), None, "a non-manual section's checkbox does nothing");
        assert_eq!(press(7, Hit::Bin(2), true, &s), None, "and it has no bin");
    }

    #[test]
    fn a_slot_of_a_section_that_is_not_manual_neither_drags_nor_clears() {
        let locked = Section { manual: false, ..section(2, vec![request(1, "wood", 5, None)]) };
        let s = state(vec![section(1, vec![request(1, "wood", 5, None)]), locked]);
        assert!(starts_drag(Hit::Request { section: 1, slot: 1 }, true, &s), "an editable slot starts a drag");
        assert!(!starts_drag(Hit::Request { section: 2, slot: 1 }, true, &s), "a locked slot does not");
        assert!(!starts_drag(Hit::Request { section: 1, slot: 1 }, false, &s), "a right press does not start a drag");
        assert_eq!(
            press(7, Hit::Request { section: 2, slot: 1 }, false, &s),
            None,
            "a right press does not clear a locked slot"
        );
        assert!(press(7, Hit::Request { section: 1, slot: 1 }, false, &s).is_some(), "but it clears an editable one");
    }

    #[test]
    fn a_right_press_on_a_used_slot_clears_it_and_a_left_press_does_nothing() {
        let s = state(vec![section(1, vec![request(3, "wood", 5, Some(20))])]);
        assert_eq!(
            press(7, Hit::Request { section: 1, slot: 3 }, false, &s),
            Some(Command::SetRequest { unit: 7, section: 1, slot: 3, item: None, min: 0, max: None, quality: None })
        );
        assert_eq!(press(7, Hit::Request { section: 1, slot: 3 }, true, &s), None, "a left press waits for LO2");
        assert_eq!(press(7, Hit::Request { section: 1, slot: 4 }, false, &s), None, "an empty slot clears nothing");
    }

    #[test]
    fn a_drag_between_two_slots_of_a_section_swaps_them_and_nothing_else() {
        let s = state(vec![section(1, vec![request(1, "a", 1, None)]), section(2, vec![request(1, "b", 1, None)])]);
        let from = Hit::Request { section: 1, slot: 1 };
        assert_eq!(
            release(7, from, Some(4), &s),
            Some(Command::SwapRequests { unit: 7, section: 1, a: 1, b: 4 }),
            "to an empty slot too"
        );
        assert_eq!(release(7, from, Some(1), &s), None, "back in its own slot");
        assert_eq!(release(7, from, None, &s), None, "released outside the section");
        assert_eq!(release(7, Hit::Request { section: 2, slot: 2 }, Some(1), &s), None, "an empty source");
        assert_eq!(release(7, Hit::Add, Some(1), &s), None);
    }

    #[test]
    fn a_slot_is_red_below_its_minimum_times_the_multiplier() {
        assert!(!short(50, 50, 1.0), "at the minimum: plain");
        assert!(short(49, 50, 1.0), "below it: red");
        assert!(!short(200, 100, 2.0), "the multiplier raises the minimum to 200: 200 is plain");
        assert!(short(199, 100, 2.0), "and 199 is red");
    }

    #[test]
    fn the_trunk_counts_only_its_item() {
        let trunk: Vec<Slot> = vec![
            Some((ItemId::normal("wood"), 4)),
            None,
            Some((ItemId::normal("iron-plate"), 3)),
            Some((ItemId::normal("wood"), 6)),
        ];
        assert_eq!(in_trunk(&trunk, "wood", &equal("normal"), &game_qualities()), 10);
        assert_eq!(in_trunk(&trunk, "wood", &quality_bar::Spec::Any, &game_qualities()), 10);
        assert_eq!(in_trunk(&trunk, "stone", &equal("normal"), &game_qualities()), 0);
    }

    #[test]
    fn the_numbers_of_a_request_are_its_maximum_and_minimum_as_counts_are_written() {
        assert_eq!(request_numbers(&request(1, "a", 1500, Some(3000))), (Some("3.0k".to_string()), "1.5k".to_string()));
        assert_eq!(request_numbers(&request(1, "a", 0, None)), (None, "0".to_string()), "a minimum of 0 is shown");
    }

    #[test]
    fn the_log_lines_name_the_section_slot_and_switch() {
        let s = state(vec![section(1, vec![]), section(2, vec![])]);
        let line = |c: Command| log_line(&c, &s);
        assert_eq!(
            line(Command::SetLogistics { unit: 1, trash_unrequested: None, on: Some(false) }).as_deref(),
            Some("window: logistics off")
        );
        assert_eq!(
            line(Command::SetLogistics { unit: 1, trash_unrequested: Some(true), on: None }).as_deref(),
            Some("window: trash unrequested on")
        );
        assert_eq!(
            line(Command::SetSection {
                unit: 1,
                section: 0,
                remove: false,
                group: None,
                active: None,
                multiplier: None
            })
            .as_deref(),
            Some("window: section 3 added")
        );
        assert_eq!(
            line(Command::SetSection {
                unit: 1,
                section: 2,
                remove: true,
                group: None,
                active: None,
                multiplier: None
            })
            .as_deref(),
            Some("window: section 2 removed")
        );
        assert_eq!(
            line(Command::SetSection {
                unit: 1,
                section: 1,
                remove: false,
                group: None,
                active: Some(true),
                multiplier: None
            })
            .as_deref(),
            Some("window: section 1 on")
        );
        assert_eq!(
            line(Command::SetRequest { unit: 1, section: 1, slot: 4, item: None, min: 0, max: None, quality: None })
                .as_deref(),
            Some("window: request 1/4 cleared")
        );
        assert_eq!(
            line(Command::SwapRequests { unit: 1, section: 1, a: 2, b: 5 }).as_deref(),
            Some("window: request 1/2 swapped with 5")
        );
        assert_eq!(
            line(Command::DeleteGroup { unit: 1, group: "x".into() }).as_deref(),
            Some("window: group x deleted")
        );
    }

    #[test]
    fn the_log_lines_of_a_request_a_group_and_a_deleted_group_are_as_the_brief_writes_them() {
        let s = state(vec![section(1, vec![])]);
        let line = |c: Command| log_line(&c, &s);
        let set = |min: u32, max: Option<u32>| Command::SetRequest {
            unit: 1,
            section: 2,
            slot: 3,
            item: Some("iron-plate".into()),
            min,
            max,
            quality: None,
        };
        assert_eq!(line(set(50, Some(200))).as_deref(), Some("window: request 2/3 iron-plate 50-200"));
        assert_eq!(
            line(set(1500, None)).as_deref(),
            Some("window: request 2/3 iron-plate 1500-inf"),
            "no maximum: inf"
        );
        let group = |multiplier: Option<f64>| Command::SetSection {
            unit: 1,
            section: 4,
            remove: false,
            group: Some("Ammo".into()),
            active: None,
            multiplier,
        };
        assert_eq!(line(group(Some(1.5))).as_deref(), Some("window: section 4 group Ammo x1.5"));
        assert_eq!(line(group(Some(2.0))).as_deref(), Some("window: section 4 group Ammo x2"));
        assert_eq!(line(group(None)).as_deref(), Some("window: section 4 group Ammo"));
    }

    #[test]
    fn a_pencil_is_after_the_name_and_only_for_a_manual_section_shown_in_the_list() {
        let mut manual = section(1, vec![]);
        manual.group = "Ammo".into();
        let g = Geometry::new(&[manual.clone(), Section { manual: false, ..section(2, vec![]) }], 10, 500.0, 0.0, 0.0);
        // The first section's top is 72; its pencil is 3 after the name (x 46 plus the name's width), middle at 92.
        assert_eq!(g.group_pencil(1, 60.0), Some([46.0 + 60.0 + 3.0, 72.0 + 20.0 - 8.0, 16.0, 16.0]));
        assert_eq!(g.group_pencil(2, 60.0), None, "a section that isn't manual has no pencil");
        assert_eq!(g.group_pencil(9, 60.0), None, "no such section");
        // A section below a tall one (31 rows, 1280 high) is out of the 200 high list, and has no pencil there.
        let tall = section(1, vec![request(300, "a", 1, None)]);
        let mut below = section(2, vec![]);
        below.group = "Ammo".into();
        let g = Geometry::new(&[tall, below], 10, 100.0, 350.0, 0.0);
        assert!(72.0 + g.list < g.bands[1].top, "the list ends above the second header");
        assert_eq!(g.group_pencil(2, 60.0), None, "its header is not in the list");
    }

    #[test]
    fn a_request_counts_its_own_quality_or_any_quality() {
        let trunk: Vec<Slot> = vec![Some((ItemId::normal("wood"), 4)), Some((ItemId::new("wood", "rare"), 6))];
        assert_eq!(in_trunk(&trunk, "wood", &equal("normal"), &game_qualities()), 4, "normal wood only");
        assert_eq!(in_trunk(&trunk, "wood", &equal("rare"), &game_qualities()), 6, "rare wood only");
        assert_eq!(in_trunk(&trunk, "wood", &equal("uncommon"), &game_qualities()), 0);
        assert_eq!(in_trunk(&trunk, "wood", &quality_bar::Spec::Any, &game_qualities()), 10, "any quality counts all");
    }
}
