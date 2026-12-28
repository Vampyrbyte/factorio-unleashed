//! "Change logistic group": the dialog a section's pencil opens. It holds the group's name (typed, or written in by a
//! click on a group of the list), the section's multiplier, a green button that puts the section in the group, and the
//! list of the force's groups with their numbers of sections, each with a bin that deletes it. The state, the rules and
//! the geometry are pure and tested with the game's measures; the drawing uses the styles the gui has. Measures are
//! interface pixels from the dialog's top left unless said.

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::Command;
use unleashed_render::{Renderer, UiQuad};

use crate::inventory::{self, TITLE_COLOUR};
use crate::logistics::multiplier_text;
use crate::text_field::{Allowed, Count, TextField};
use crate::ui::{Align, TextAt, Ui, WHITE};

/// The dialog's size (interface pixels).
const WIDTH: f64 = 324.0;
const HEIGHT: f64 = 216.0;
/// The dark panel: `[12, 39, 300, 167]`.
const PANEL: [f64; 4] = [12.0, 39.0, 300.0, 167.0];
/// The name field: `[17, 44, 202, 27]`, at most 200 bytes.
const NAME: [f64; 4] = [17.0, 44.0, 202.0, 27.0];
const NAME_BYTES: usize = 200;
/// The "×" is centred at x 227.
const TIMES_X: f64 = 227.0;
/// The multiplier field: `[236, 44, 40, 27]`, at most six characters.
const MULTIPLIER: [f64; 4] = [236.0, 44.0, 40.0, 27.0];
const MULTIPLIER_CHARS: usize = 6;
/// The green button: `[280, 43, 28, 28]`.
const ENTER: [f64; 4] = [280.0, 43.0, 28.0, 28.0];
/// The list: `[14, 77]`, 296 wide and 129 high, with its rows 28 high. A row's name is at x 24 and its count ends at x 271;
/// a group's bin is `[284, row top, 27, 27]`.
const LIST: [f64; 4] = [14.0, 77.0, 296.0, 129.0];
const ROW: f64 = 28.0;
const NAME_X: f64 = 24.0;
const COUNT_RIGHT: f64 = 271.0;
const BIN_X: f64 = 284.0;
const BIN: f64 = 27.0;
/// The close button's size, and its top (its middle on the title line, as the picker's).
const CLOSE: f64 = 24.0;
const CLOSE_TOP: f64 = 8.0;
/// The title's middle.
const TITLE_MIDDLE: f64 = 20.0;
/// A wheel notch scrolls the list by one row.
const SCROLL_STEP: f64 = ROW;

/// The multiplier of a text: its number, with one point and digits; an empty text, or one that is no number, counts as 1.
pub fn multiplier_value(text: &str) -> f64 {
    text.parse::<f64>().ok().filter(|m| m.is_finite()).unwrap_or(1.0)
}

/// The furthest the list scrolls: its rows (`rows` of them) less its height, at least 0.
pub fn scroll_max(rows: usize) -> f64 {
    (rows as f64 * ROW - LIST[3]).max(0.0)
}

/// The list's scroll after `steps` notches (positive: down), within 0 and the largest scroll.
pub fn scrolled(scroll: f64, rows: usize, steps: i32) -> f64 {
    (scroll + f64::from(steps) * SCROLL_STEP).clamp(0.0, scroll_max(rows))
}

/// The dialog's window place: its top left at `at` (the pencil's bottom left, window pixels), moved in from the screen's
/// right and bottom edges, and never past the left or top edge.
pub fn place(at: (f64, f64), size: (u32, u32), scale: f64) -> (f64, f64) {
    let x = at.0.min(f64::from(size.0) - WIDTH * scale).max(0.0);
    let y = at.1.min(f64::from(size.1) - HEIGHT * scale).max(0.0);
    (x, y)
}

/// Which text field: the name or the multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Multiplier,
}

/// What the mouse is over in the dialog: its close button, a field, the green button, a list row (0 is the empty group,
/// then the force's groups in order), a group's bin, the list elsewhere, or its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Field(Field),
    Enter,
    Row(usize),
    Bin(usize),
    List,
    Frame,
}

/// What a press does for the rest of the client.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing changes.
    Nothing,
    /// The dialog closes without a change (Escape, its close button, or a press outside).
    Close,
    /// The section goes into the group, with the multiplier (`set_section`); the dialog closes.
    Confirm(Command),
    /// The group is deleted (`del_group`); the dialog stays.
    Delete(Command),
}

/// The state of an open dialog: the vehicle (`unit`), the section it changes, its name and multiplier fields, the field
/// the keyboard is in, the list's scroll, and the window's place and scale.
pub struct Open {
    pub unit: u64,
    pub section: u32,
    pub name: TextField,
    pub multiplier: TextField,
    pub focus: Option<Field>,
    pub scroll: f64,
    /// The window's top left (window pixels) and its scale.
    pub at: (f64, f64),
    pub scale: f64,
}

impl Open {
    /// The dialog for section `section` of `unit`, in `group` (its name, "" for none) with `multiplier`, with the name
    /// selected and the keyboard in it. Its window's top left is `at` (window pixels) at `scale`, moved in on the screen.
    pub fn new(
        unit: u64,
        section: u32,
        group: &str,
        multiplier: f64,
        at: (f64, f64),
        size: (u32, u32),
        scale: f64,
    ) -> Self {
        let mut name = TextField::with_text(group.to_string(), NAME_BYTES, Count::Bytes, Allowed::Any);
        name.focus();
        Self {
            unit,
            section,
            name,
            multiplier: TextField::with_text(
                multiplier_text(multiplier),
                MULTIPLIER_CHARS,
                Count::Chars,
                Allowed::DigitsAndPoint,
            ),
            focus: Some(Field::Name),
            scroll: 0.0,
            at: place(at, size, scale),
            scale,
        }
    }

    /// The dialog's rectangle in window pixels: its window at `at`, 324 by 216 at its scale.
    pub fn rect(&self) -> [f64; 4] {
        [self.at.0, self.at.1, WIDTH * self.scale, HEIGHT * self.scale]
    }

    /// A rectangle given in interface pixels from the dialog's top left, in window pixels.
    fn area(&self, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
        [self.at.0 + x * self.scale, self.at.1 + y * self.scale, w * self.scale, h * self.scale]
    }

    /// The name field's rectangle, the multiplier's and the green button's.
    pub fn name_box(&self) -> [f64; 4] {
        self.area(NAME)
    }

    pub fn multiplier_box(&self) -> [f64; 4] {
        self.area(MULTIPLIER)
    }

    pub fn enter_box(&self) -> [f64; 4] {
        self.area(ENTER)
    }

    /// The close button's rectangle: at the top right of the window.
    pub fn close_box(&self) -> [f64; 4] {
        self.area([WIDTH - 12.0 - CLOSE, CLOSE_TOP, CLOSE, CLOSE])
    }

    /// The list's rectangle (in window pixels).
    pub fn list_box(&self) -> [f64; 4] {
        self.area(LIST)
    }

    /// Row `k`'s rectangle in interface pixels from the dialog's top left (scrolled), whether shown or not.
    fn row_rect(&self, k: usize) -> [f64; 4] {
        [LIST[0], LIST[1] + ROW * k as f64 - self.scroll, LIST[2], ROW]
    }

    /// Whether row `k`'s rectangle lies wholly in the list.
    fn shown(&self, k: usize) -> bool {
        let r = self.row_rect(k);
        r[1] >= LIST[1] && r[1] + ROW <= LIST[1] + LIST[3]
    }

    /// Row `k`'s rectangle in window pixels, when it is shown.
    pub fn row_box(&self, k: usize) -> Option<[f64; 4]> {
        self.shown(k).then(|| self.area(self.row_rect(k)))
    }

    /// Group `k`'s bin (`k` from 1, the first row being the empty group), in window pixels, when it is shown.
    pub fn bin_box(&self, k: usize) -> Option<[f64; 4]> {
        if k == 0 || !self.shown(k) {
            return None;
        }
        let top = LIST[1] + ROW * k as f64 - self.scroll + (ROW - BIN) / 2.0;
        Some(self.area([BIN_X, top, BIN, BIN]))
    }

    /// What is over `point` (window pixels) with the list's `rows` rows (the empty group and the groups): a part of the
    /// dialog, or None outside it.
    pub fn hit(&self, point: (f64, f64), rows: usize) -> Option<Hit> {
        if !inside(self.rect(), point) {
            return None;
        }
        if inside(self.close_box(), point) {
            return Some(Hit::Close);
        }
        if inside(self.enter_box(), point) {
            return Some(Hit::Enter);
        }
        if inside(self.name_box(), point) {
            return Some(Hit::Field(Field::Name));
        }
        if inside(self.multiplier_box(), point) {
            return Some(Hit::Field(Field::Multiplier));
        }
        for k in 1..rows {
            if self.bin_box(k).is_some_and(|r| inside(r, point)) {
                return Some(Hit::Bin(k));
            }
        }
        for k in 0..rows {
            if self.row_box(k).is_some_and(|r| inside(r, point)) {
                return Some(Hit::Row(k));
            }
        }
        if inside(self.list_box(), point) {
            return Some(Hit::List);
        }
        Some(Hit::Frame)
    }

    /// The command that puts the section in the group named by the name field, with the multiplier. A name of "" takes the
    /// section out of its group.
    pub fn confirm_command(&self) -> Command {
        Command::SetSection {
            unit: self.unit,
            section: self.section,
            remove: false,
            group: Some(self.name.text.clone()),
            active: None,
            multiplier: Some(multiplier_value(&self.multiplier.text)),
        }
    }

    /// Return, the green button: the section goes into the group.
    pub fn confirm(&self) -> Outcome {
        Outcome::Confirm(self.confirm_command())
    }

    /// Puts the keyboard in `field`, its text selected (a click on it).
    pub fn click_field(&mut self, field: Field) {
        self.focus = Some(field);
        self.field_mut(field).focus();
    }

    fn field_mut(&mut self, field: Field) -> &mut TextField {
        match field {
            Field::Name => &mut self.name,
            Field::Multiplier => &mut self.multiplier,
        }
    }

    /// Typed text goes into the field the keyboard is in. True when there is one.
    pub fn typed(&mut self, text: &str) -> bool {
        let Some(field) = self.focus else { return false };
        self.field_mut(field).type_text(text);
        true
    }

    /// Backspace in the field the keyboard is in. True when there is one.
    pub fn backspace(&mut self) -> bool {
        let Some(field) = self.focus else { return false };
        self.field_mut(field).backspace();
        true
    }

    /// A press at `point` (window pixels) with the list's `groups` (the empty group's row first, the force's groups in
    /// order, with their numbers). Outside the dialog it closes it. A row writes its group's name into the name field,
    /// and the first row (the empty group) does nothing. A bin deletes its group.
    pub fn press(&mut self, point: (f64, f64), groups: &[(String, u32)]) -> Outcome {
        match self.hit(point, groups.len() + 1) {
            None | Some(Hit::Close) => Outcome::Close,
            Some(Hit::Enter) => self.confirm(),
            Some(Hit::Field(field)) => {
                self.click_field(field);
                Outcome::Nothing
            }
            Some(Hit::Row(0)) | Some(Hit::Frame) | Some(Hit::List) => Outcome::Nothing,
            Some(Hit::Row(k)) => {
                if let Some((name, _)) = groups.get(k - 1) {
                    self.name.text = name.clone();
                    self.name.selected = false;
                }
                Outcome::Nothing
            }
            Some(Hit::Bin(k)) => match groups.get(k - 1) {
                Some((name, _)) => Outcome::Delete(Command::DeleteGroup { unit: self.unit, group: name.clone() }),
                None => Outcome::Nothing,
            },
        }
    }

    /// A wheel notch over the list scrolls it, with `rows` rows. Nothing elsewhere.
    pub fn wheel(&mut self, point: (f64, f64), rows: usize, steps: i32) {
        if inside(self.list_box(), point) {
            self.scroll = scrolled(self.scroll, rows, steps);
        }
    }

    /// Keeps the list's scroll within its largest for `rows` rows. Called whenever the list's groups change, so that a
    /// deleted group can't leave the list scrolled past its end.
    pub fn fit(&mut self, rows: usize) {
        self.scroll = self.scroll.min(scroll_max(rows));
    }
}

/// Whether a point (window pixels) is inside a rectangle, its left and top edges included.
fn inside(rect: [f64; 4], point: (f64, f64)) -> bool {
    point.0 >= rect[0] && point.0 < rect[0] + rect[2] && point.1 >= rect[1] && point.1 < rect[1] + rect[3]
}

/// Draws the dialog: its window and title, the dark panel, the name and multiplier fields with the "×" between them, the
/// green button, the list's rows (the empty group, then the groups with their numbers of sections and their bins) and
/// the close button. `groups` is the list's groups, `empty` the empty group's name, and `hit` the mouse's part.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    open: &Open,
    groups: &[(String, u32)],
    empty: &str,
    title: &str,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let s = open.scale;
    let rect = open.rect();
    inventory::frame(ui, out, gui, rect, &[], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [rect[0] + 12.0 * s, rect[1] + TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, title, TITLE_COLOUR, s);
    }
    let mut glow = None;
    let close = open.close_box();
    inventory::close_button(ui, out, gui, &mut glow, close, hit == Some(Hit::Close), s);
    if let Some(frame) = gui.frames.get("inside_deep_frame") {
        ui.look(out, &frame.look, open.area(PANEL), s);
    }
    // The name and the multiplier, with the "×" between them (centred on the fields' middle).
    let fields = [
        (Field::Name, open.name_box(), gui.fields.get("search_popup_textfield"), open.name.text.as_str()),
        (
            Field::Multiplier,
            open.multiplier_box(),
            gui.fields.get("short_number_textfield"),
            open.multiplier.text.as_str(),
        ),
    ];
    for (field, rect, style, text) in fields {
        if let Some(style) = style {
            let look = if open.focus == Some(field) { &style.active } else { &style.default };
            ui.look(out, look, rect, s);
            if let Some(font) = gui.fonts.get(&style.font) {
                inventory::field_text(ui, renderer, font, out, rect, text, open.focus == Some(field), s);
            }
        }
    }
    if let Some(font) = gui.fonts.get("default") {
        let middle = open.area(NAME)[1] + open.area(NAME)[3] / 2.0;
        let at = TextAt { x: open.at.0 + TIMES_X * s, y: middle, align: Align::Centre, middle: true };
        ui.text(renderer, out, font, font.size * s as f32, "×", at, WHITE, 0.0);
    }
    if let Some(style) = gui.buttons.get("green_button") {
        let look = if hit == Some(Hit::Enter) { &style.hovered } else { &style.normal };
        ui.look(out, look, open.enter_box(), s);
        if let Some(picture) = gui.sprites.get("enter") {
            inventory::centred(ui, out, &inventory::fit(picture, ENTER[2] - 8.0), open.enter_box(), s, 1.0);
        }
    }
    // The list: the empty group first (its name is the game's empty-group text), then the groups.
    if let Some(frame) = gui.frames.get("deep_frame_in_shallow_frame") {
        ui.look(out, &frame.look, open.list_box(), s);
    }
    let rows = std::iter::once((empty.to_string(), None)).chain(groups.iter().map(|(n, c)| (n.clone(), Some(*c))));
    for (k, (name, count)) in rows.enumerate() {
        let Some(row) = open.row_box(k) else { continue };
        if hit == Some(Hit::Row(k))
            && let Some(style) = gui.buttons.get("button")
        {
            ui.look(out, &style.hovered, row, s);
        }
        if let Some(font) = gui.fonts.get("default") {
            let middle = row[1] + row[3] / 2.0;
            let at = TextAt { x: row[0] + (NAME_X - LIST[0]) * s, y: middle, align: Align::Left, middle: true };
            ui.text(renderer, out, font, font.size * s as f32, &name, at, WHITE, 0.0);
            if let Some(count) = count {
                let right = open.at.0 + COUNT_RIGHT * s;
                let at = TextAt { x: right, y: middle, align: Align::Right, middle: true };
                ui.text(renderer, out, font, font.size * s as f32, &count.to_string(), at, WHITE, 0.0);
            }
        }
        if count.is_some()
            && let Some(bin) = open.bin_box(k)
        {
            if let Some(style) = gui.buttons.get("tool_button_red") {
                let look = if hit == Some(Hit::Bin(k)) { &style.hovered } else { &style.normal };
                ui.look(out, look, bin, s);
            }
            if let Some(picture) = gui.sprites.get("trash") {
                inventory::centred(ui, out, &inventory::fit(picture, BIN - 8.0), bin, s, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dialog for section 4 of unit 7, in group "Ammo" with multiplier 1, its window at (100, 200) at scale 1 on a
    /// 1856 by 1016 screen.
    fn open() -> Open {
        Open::new(7, 4, "Ammo", 1.0, (100.0, 200.0), (1856, 1016), 1.0)
    }

    /// Three groups of the force, with 2, 0 and 5 sections.
    fn groups() -> Vec<(String, u32)> {
        vec![("Ammo".into(), 2), ("Belts".into(), 0), ("Fuel".into(), 5)]
    }

    #[test]
    fn the_dialog_is_324_by_216_and_its_parts_are_where_they_are_measured() {
        let o = open();
        assert_eq!(o.rect(), [100.0, 200.0, 324.0, 216.0]);
        assert_eq!(o.name_box(), [117.0, 244.0, 202.0, 27.0], "the name field at 17, 44");
        assert_eq!(o.multiplier_box(), [336.0, 244.0, 40.0, 27.0], "the multiplier at 236, 44");
        assert_eq!(o.enter_box(), [380.0, 243.0, 28.0, 28.0], "the green button at 280, 43");
        assert_eq!(o.row_box(0), Some([114.0, 277.0, 296.0, 28.0]), "row 0 at 14, 77");
        assert_eq!(o.row_box(1), Some([114.0, 305.0, 296.0, 28.0]), "row 1 at 77 + 28");
        assert_eq!(o.bin_box(1), Some([100.0 + 284.0, 305.0 + 0.5, 27.0, 27.0]), "a group's bin at 284");
        assert_eq!(o.bin_box(0), None, "the empty group has no bin");
    }

    #[test]
    fn a_list_that_shrinks_is_scrolled_back_within_its_rows() {
        let mut o = Open::new(1, 2, "", 1.0, (0.0, 0.0), (1856, 1016), 1.0);
        o.wheel((LIST[0] + 1.0, LIST[1] + 1.0), 10, 5);
        assert_eq!(o.scroll, 5.0 * SCROLL_STEP);
        o.fit(5);
        assert_eq!(o.scroll, scroll_max(5), "clamped to the five rows' largest scroll");
        o.fit(2);
        assert_eq!(o.scroll, 0.0, "with all rows shown there is no scroll");
    }

    #[test]
    fn the_list_shows_129_of_its_height_and_scrolls_by_a_row_to_its_end() {
        let o = open();
        assert_eq!(o.list_box(), [114.0, 277.0, 296.0, 129.0]);
        // Rows 0 to 3 are wholly in the 129 (row 3 ends at 112 of it); row 4 would end at 140, so it is not shown.
        assert!(o.row_box(3).is_some());
        assert!(o.row_box(4).is_none(), "row 4 ends below the list's bottom");
        assert_eq!(scroll_max(10), 10.0 * 28.0 - 129.0);
        assert_eq!(scrolled(0.0, 10, 1), 28.0, "a notch is a row");
        assert_eq!(scrolled(0.0, 10, -1), 0.0, "not above the top");
        assert_eq!(scrolled(scroll_max(10), 10, 3), scroll_max(10), "not past the end");
        assert_eq!(scroll_max(5), 11.0, "five rows: only 11 more than the list shows");
        assert_eq!(scroll_max(2), 0.0, "all shown: no scroll");
    }

    #[test]
    fn the_multiplier_is_a_number_and_an_empty_or_bad_text_counts_as_1() {
        assert_eq!(multiplier_value("2"), 2.0);
        assert_eq!(multiplier_value("1.5"), 1.5);
        assert_eq!(multiplier_value(""), 1.0, "empty counts as 1");
        assert_eq!(multiplier_value("."), 1.0, "a point alone is no number");
        assert_eq!(multiplier_value("1."), 1.0, "a trailing point is still the number 1");
        assert_eq!(multiplier_text(1.5), "1.5", "shown without trailing zeros");
    }

    #[test]
    fn the_dialog_opens_from_the_pencil_s_bottom_left_moved_in_from_the_screen_edges() {
        assert_eq!(place((100.0, 200.0), (1856, 1016), 1.0), (100.0, 200.0));
        assert_eq!(place((1800.0, 1000.0), (1856, 1016), 1.0), (1856.0 - 324.0, 1016.0 - 216.0), "moved in");
        assert_eq!(place((-5.0, -5.0), (1856, 1016), 1.0), (0.0, 0.0), "never past the top left");
    }

    #[test]
    fn the_name_is_selected_with_the_keyboard_in_it_and_is_at_most_200_bytes() {
        let mut o = open();
        assert_eq!(o.name.text, "Ammo");
        assert!(o.name.selected && o.focus == Some(Field::Name));
        o.typed("é");
        assert_eq!(o.name.text, "é", "the first key replaces the selected name");
        // 199 bytes and then an "é" (two bytes): 201 would be over the 200 bytes, so nothing is typed.
        o.name.text = "x".repeat(199);
        o.name.selected = false;
        o.typed("é");
        assert_eq!(o.name.text.len(), 199, "the limit is in bytes");
        o.name.text = "x".repeat(198);
        o.typed("é");
        assert_eq!(o.name.text.len(), 200, "198 and an é make 200");
    }

    #[test]
    fn a_click_on_a_row_writes_its_name_and_the_first_row_does_nothing() {
        let mut o = open();
        let g = groups();
        let first = o.row_box(0).unwrap();
        assert_eq!(o.press((first[0] + 5.0, first[1] + 5.0), &g), Outcome::Nothing);
        assert_eq!(o.name.text, "Ammo", "the empty group writes nothing");
        let fuel = o.row_box(3).unwrap();
        o.press((fuel[0] + 5.0, fuel[1] + 5.0), &g);
        assert_eq!(o.name.text, "Fuel", "row 3 is the third group");
    }

    #[test]
    fn the_green_button_and_return_put_the_section_in_the_group_with_the_multiplier() {
        let mut o = open();
        o.click_field(Field::Multiplier);
        o.typed("2");
        assert_eq!(
            o.confirm(),
            Outcome::Confirm(Command::SetSection {
                unit: 7,
                section: 4,
                remove: false,
                group: Some("Ammo".into()),
                active: None,
                multiplier: Some(2.0),
            })
        );
        let enter = o.enter_box();
        assert_eq!(o.press((enter[0] + 3.0, enter[1] + 3.0), &groups()), Outcome::Confirm(o.confirm_command()));
    }

    #[test]
    fn a_bin_deletes_its_group_and_the_first_row_has_none() {
        let mut o = open();
        let g = groups();
        let bin = o.bin_box(2).unwrap();
        assert_eq!(
            o.press((bin[0] + 2.0, bin[1] + 2.0), &g),
            Outcome::Delete(Command::DeleteGroup { unit: 7, group: "Belts".into() })
        );
        assert_eq!(o.hit((bin[0] + 2.0, bin[1] + 2.0), 4), Some(Hit::Bin(2)));
    }

    #[test]
    fn a_press_outside_or_on_the_close_button_leaves_without_a_change() {
        let mut o = open();
        assert_eq!(o.press((5.0, 5.0), &groups()), Outcome::Close, "outside");
        let close = o.close_box();
        assert_eq!(o.press((close[0] + 4.0, close[1] + 4.0), &groups()), Outcome::Close);
    }

    #[test]
    fn a_name_of_nothing_takes_the_section_out_of_its_group() {
        let mut o = open();
        o.name.text.clear();
        let Command::SetSection { group, .. } = o.confirm_command() else { panic!("not a set_section") };
        assert_eq!(group, Some(String::new()));
    }
}
