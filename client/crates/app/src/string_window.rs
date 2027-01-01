//! The string window: a blueprint's, book's or planner's export string in a text box, with its "Copy" button (and, in the
//! import window, its "Paste" and "Import", which come with ST2b). It lies over the window it was opened from. The state,
//! the line breaks, the scroll and the places are pure and tested; the drawing is at the end. Places are interface pixels
//! from the window's top left, measured in the game at scale 1. The text box takes the description field's frame and font
//! (`search_popup_textfield`), and the buttons the label dialog's "Confirm" size.

use std::collections::HashMap;

use unleashed_assets::Words;
use unleashed_assets::gui::{FontStyle, GuiDb, Look};
use unleashed_render::{Renderer, UiQuad};
use winit::event::MouseButton;

use crate::blueprint_window::{Place, centred, inside, text_in, to_screen, to_window, word_colour};
use crate::inventory::{self, TITLE_COLOUR};
use crate::planner_window::EDIT_TITLE_MIDDLE;
use crate::ui::{Align, BLACK, Ui};

/// The window's size.
pub const WIDTH: f64 = 664.0;
pub const HEIGHT: f64 = 456.0;
/// The text box: 12 from the window's sides, 40 from its top and 56 from its bottom.
const TEXT_BOX: [f64; 4] = [12.0, 40.0, 640.0, 360.0];
/// The text's inset in the box: 7 on each side, and 4 at the top.
const TEXT_INSET: f64 = 7.0;
const TEXT_TOP: f64 = 4.0;
/// The text's width in the box: the box less the inset on each side.
const TEXT_WIDTH: f64 = TEXT_BOX[2] - 2.0 * TEXT_INSET;
/// The distance between the text's lines.
const LINE_STEP: f64 = 20.0;
/// The close button: 24 square, 36 from the window's right edge and 8 from its top, as the label dialog has it.
const CLOSE: [f64; 4] = [WIDTH - 36.0, 8.0, 24.0, 24.0];
/// The buttons in the band below the box: 112 by 32 (the dialog's "Confirm"), 12 from the bottom and the left.
const COPY: [f64; 4] = [12.0, HEIGHT - 12.0 - 32.0, 112.0, 32.0];
/// The lines the wheel scrolls for each notch.
const WHEEL_LINES: i64 = 3;
/// The text box's look and font: the description field's, in the interface's text field styles.
const FIELD: &str = "search_popup_textfield";
/// The colour behind each line of a selected text, as the game's picture has it (the text itself stays black).
const SELECTION: [f32; 4] = [241.0 / 255.0, 190.0 / 255.0, 100.0 / 255.0, 1.0];

/// What the window shows: the export of a blueprint, a book or a planner (by its kind), or the import window's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    BlueprintExport,
    BookExport,
    DeconstructionExport,
    UpgradeExport,
    /// The import window (ST2b opens it).
    #[allow(dead_code)]
    Import,
}

impl Kind {
    /// The key of the window's title in `[gui-blueprint-library]`.
    pub fn title_key(self) -> &'static str {
        match self {
            Kind::BlueprintExport => "blueprint-string",
            Kind::BookExport => "blueprint-book-string",
            Kind::DeconstructionExport => "deconstruction-item-string",
            Kind::UpgradeExport => "upgrade-item-string",
            Kind::Import => "import-string",
        }
    }

    /// The word the log gives the window's kind: "export" for an export's window, "import" for the import's.
    pub fn log_name(self) -> &'static str {
        match self {
            Kind::Import => "import",
            _ => "export",
        }
    }

    /// Whether the whole text is drawn selected: an export's always is, as the game's export box has it selected.
    pub fn selected(self) -> bool {
        !matches!(self, Kind::Import)
    }
}

/// The part of the window the mouse is over: the close button, the Copy button, the text box, or the panel elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Copy,
    Text,
    Panel,
}

/// What a click or a key does beyond the window's own state, for the caller to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing for the caller to do.
    Nothing,
    /// Close this window (only this one).
    Close,
    /// Copy the text to the clipboard. The window stays.
    Copy,
}

/// A key the window hears: Escape or the open-character key (close), Ctrl + C (copy), or any other key (nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Close,
    Copy,
    Other,
}

/// The string window's state: its kind, the text, the line starts (see [`line_starts`], kept so that a frame lays out only
/// the lines it shows), the scale they were broken at, and the first line in view.
#[derive(Debug, Clone)]
pub struct Open {
    pub kind: Kind,
    pub text: String,
    /// The byte index where each line starts. Line 0 starts at 0, and a line after a `\n` starts after it.
    starts: Vec<usize>,
    /// The window's scale the lines were broken at. A font's widths are those of a whole pixel size, so that they
    /// don't grow evenly with the scale, and another scale breaks the lines anew (see [`Open::rescale`]).
    scale: f64,
    /// The first line in view (0 at the top).
    pub scroll: usize,
}

impl Open {
    /// The window for `text`, drawn at `scale`, whose characters are measured by `measure` at that scale (interface
    /// pixels, once for each character that occurs). The window opens at the top of the text.
    pub fn new(kind: Kind, text: String, scale: f64, measure: impl FnMut(char) -> f64) -> Self {
        let widths = char_widths(&text, measure);
        let starts = line_starts(&text, TEXT_WIDTH, &widths);
        Self { kind, text, starts, scale, scroll: 0 }
    }

    /// Breaks the lines anew when the window is now drawn at another `scale`; `measure` as in [`Open::new`]. The
    /// scroll stays within the lines.
    pub fn rescale(&mut self, scale: f64, measure: impl FnMut(char) -> f64) {
        if scale == self.scale {
            return;
        }
        self.scale = scale;
        self.starts = line_starts(&self.text, TEXT_WIDTH, &char_widths(&self.text, measure));
        self.scroll = self.scroll.min(self.max_scroll());
    }

    /// The number of lines the text makes in the box.
    pub fn lines(&self) -> usize {
        self.starts.len()
    }

    /// The lines the box shows at once: as many as fit under the top inset.
    pub fn shown(&self) -> usize {
        ((TEXT_BOX[3] - TEXT_TOP) / LINE_STEP) as usize
    }

    /// The most the window scrolls: the lines past those in view.
    pub fn max_scroll(&self) -> usize {
        self.lines().saturating_sub(self.shown())
    }

    /// Line `i` of the text, without its line break (empty past the last line).
    pub fn line(&self, i: usize) -> &str {
        let Some(&start) = self.starts.get(i) else { return "" };
        let end = self.starts.get(i + 1).copied().unwrap_or(self.text.len());
        let line = &self.text[start..end];
        line.strip_suffix('\n').unwrap_or(line)
    }

    /// The window's place on the screen: its rectangle and its scale.
    pub fn window(&self, screen: (u32, u32), ui_scale: f64) -> Place {
        window_place(screen, ui_scale)
    }

    /// Moves the scroll by `steps` notches, positive up (towards the top), three lines each, not past either end.
    pub fn wheel(&mut self, steps: i32) {
        let next = self.scroll as i64 - i64::from(steps) * WHEEL_LINES;
        self.scroll = next.clamp(0, self.max_scroll() as i64) as usize;
    }

    /// The hit at a point of the screen, for the window as it is placed. None outside the window.
    pub fn hit(&self, point: (f64, f64), screen: (u32, u32), ui_scale: f64) -> Option<Hit> {
        hit_at(to_window(self.window(screen, ui_scale), point))
    }

    /// The rectangle of a part for the script's mouse (window pixels). None for the parts with none.
    pub fn part_rect(&self, hit: Hit) -> Option<[f64; 4]> {
        match hit {
            Hit::Close => Some(CLOSE),
            Hit::Copy => Some(COPY),
            Hit::Text => Some(TEXT_BOX),
            Hit::Panel => None,
        }
    }

    /// What a press does: a left press on the close button closes, and on Copy copies. Nothing else does anything.
    pub fn press(&self, hit: Option<Hit>, button: MouseButton) -> Outcome {
        match (button, hit) {
            (MouseButton::Left, Some(Hit::Close)) => Outcome::Close,
            (MouseButton::Left, Some(Hit::Copy)) => Outcome::Copy,
            _ => Outcome::Nothing,
        }
    }

    /// What a key does: the close keys close, Ctrl + C copies, and the rest do nothing (the text can't be typed into).
    pub fn key(&self, key: Key) -> Outcome {
        match key {
            Key::Close => Outcome::Close,
            Key::Copy => Outcome::Copy,
            Key::Other => Outcome::Nothing,
        }
    }
}

/// The place of a string window on the screen: its rectangle and its scale, smaller where the screen is too small for it.
pub fn window_place(screen: (u32, u32), ui_scale: f64) -> Place {
    let scale = ui_scale.min(f64::from(screen.0) / WIDTH).min(f64::from(screen.1) / HEIGHT);
    centred(WIDTH, HEIGHT, screen, scale)
}

/// The hit at a point of the window (window pixels): the close button, the Copy button, the text box, the panel, or None
/// outside the window.
pub fn hit_at(p: (f64, f64)) -> Option<Hit> {
    if !inside([0.0, 0.0, WIDTH, HEIGHT], p) {
        None
    } else if inside(CLOSE, p) {
        Some(Hit::Close)
    } else if inside(COPY, p) {
        Some(Hit::Copy)
    } else if inside(TEXT_BOX, p) {
        Some(Hit::Text)
    } else {
        Some(Hit::Panel)
    }
}

/// The text box's font: the description field's, which the label dialog's description is drawn in.
pub fn text_font(gui: &GuiDb) -> Option<&FontStyle> {
    let style = gui.fields.get(FIELD)?;
    gui.fonts.get(&style.font)
}

/// The width of character `c` in `font` (interface pixels), as the text is drawn at `scale`. Used as the `measure` of
/// [`Open::new`].
pub fn char_width(ui: &mut Ui, font: &FontStyle, scale: f64, c: char) -> f64 {
    let mut buf = [0u8; 4];
    text_width(ui, font, scale, c.encode_utf8(&mut buf))
}

/// The width of `text` in `font` (interface pixels), as it is drawn at `scale`.
fn text_width(ui: &mut Ui, font: &FontStyle, scale: f64, text: &str) -> f64 {
    f64::from(ui.text_width(font, (f64::from(font.size) * scale) as f32, text)) / scale
}

/// The width of each character of `text` that occurs, measured once each. A line break has no width and is not measured.
pub fn char_widths(text: &str, mut measure: impl FnMut(char) -> f64) -> HashMap<char, f64> {
    let mut widths = HashMap::new();
    for c in text.chars().filter(|c| *c != '\n') {
        widths.entry(c).or_insert_with(|| measure(c));
    }
    widths
}

/// The byte index where each line of `text` starts, for lines no wider than `width` (`widths` gives each character's
/// width). A line breaks before a character that would pass the width, after any character, and at each `\n`. A line
/// holds at least one character, so a character wider than the width has a line to itself. An empty text has one line,
/// and a text ending in `\n` has an empty line after it.
pub fn line_starts(text: &str, width: f64, widths: &HashMap<char, f64>) -> Vec<usize> {
    let mut starts = vec![0];
    let mut used = 0.0;
    let mut on_line = 0usize;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            starts.push(i + c.len_utf8());
            used = 0.0;
            on_line = 0;
            continue;
        }
        let w = widths.get(&c).copied().unwrap_or(0.0);
        if on_line > 0 && used + w > width {
            starts.push(i);
            used = 0.0;
            on_line = 0;
        }
        used += w;
        on_line += 1;
    }
    starts
}

/// FNV-1a (64 bits) of `bytes`: the digest the log gives a string's hash with.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

/// The digest of a text as the log writes it: FNV-1a of its bytes, as 16 hex digits.
pub fn digest(text: &str) -> String {
    format!("{:016x}", fnv1a(text.as_bytes()))
}

/// Draws the string window at `place` into `out`: its frame, title, close button, the text box with the lines in view
/// (the whole text selected when the kind is, in the selection's colour behind each line), and the Copy button.
#[allow(clippy::too_many_arguments)]
pub fn draw(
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
    let window = to_screen(place, [0.0, 0.0, WIDTH, HEIGHT]);
    inventory::frame(ui, out, gui, window, &[], s);
    let title = words.ui("gui-blueprint-library", open.kind.title_key());
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [window[0] + 12.0 * s, window[1] + EDIT_TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, title, TITLE_COLOUR, s);
    }
    let mut glow: Option<(&Look, [f64; 4])> = None;
    let close = to_screen(place, CLOSE);
    inventory::close_button(ui, out, gui, &mut glow, close, hit == Some(Hit::Close), s);
    if let Some(style) = gui.fields.get(FIELD) {
        ui.look(out, &style.default, to_screen(place, TEXT_BOX), s);
    }
    draw_text(ui, renderer, gui, open, place, out);
    if let Some(style) = gui.buttons.get("back_button") {
        let hovered = hit == Some(Hit::Copy);
        let look = if hovered { &style.hovered } else { &style.normal };
        ui.look(out, look, to_screen(place, COPY), s);
        if let Some(font) = gui.fonts.get(&style.font) {
            let at = [COPY[0] + COPY[2] / 2.0, COPY[1] + COPY[3] / 2.0];
            let colour = word_colour(&style.font_colours, false, hovered);
            let copy = words.ui("gui", "copy");
            text_in(ui, renderer, out, font, font.size, place, at, Align::Centre, colour, copy);
        }
    }
    if let Some((look, at)) = glow {
        ui.glow(out, look, at, s);
    }
}

/// The lines in view, from the scroll, in the text box: each line's selection (when the kind is selected) and the line.
/// Only those lines are laid out, so that a long text costs what the box shows.
fn draw_text(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, open: &Open, place: Place, out: &mut Vec<UiQuad>) {
    let Some(font) = text_font(gui) else { return };
    let selected = open.kind.selected();
    let white = ui.white(renderer);
    let x = TEXT_BOX[0] + TEXT_INSET;
    let last = (open.scroll + open.shown()).min(open.lines());
    for i in open.scroll..last {
        let line = open.line(i);
        let top = TEXT_BOX[1] + TEXT_TOP + LINE_STEP * (i - open.scroll) as f64;
        if selected
            && !line.is_empty()
            && let Some(white) = white
        {
            let width = text_width(ui, font, place.1, line);
            Ui::fill(out, to_screen(place, [x, top, width, LINE_STEP]), white, SELECTION);
        }
        text_in(ui, renderer, out, font, font.size, place, [x, top + LINE_STEP / 2.0], Align::Left, BLACK, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test screen: 1856 by 1016 at scale 1, as the game's measures are.
    const SCREEN: (u32, u32) = (1856, 1016);

    /// The widths of a test text: every character 1 pixel wide.
    fn unit(_: char) -> f64 {
        1.0
    }

    /// An open window for `text` with every character 1 wide and the lines 20 apart (17 in view).
    fn open(text: &str) -> Open {
        Open::new(Kind::BlueprintExport, text.to_string(), 1.0, unit)
    }

    /// `n` lines of "ab" each, with a line break after each.
    fn lines_of(n: usize) -> String {
        "ab\n".repeat(n)
    }

    #[test]
    fn each_character_is_measured_once_and_a_line_break_is_not_measured() {
        let mut calls = Vec::new();
        let widths = char_widths("aab\nba", |c| {
            calls.push(c);
            2.0
        });
        assert_eq!(calls.len(), 2, "a and b, once each: {calls:?}");
        assert_eq!(widths.get(&'a'), Some(&2.0));
        assert_eq!(widths.get(&'\n'), None);
    }

    #[test]
    fn an_empty_text_is_one_line() {
        assert_eq!(line_starts("", 5.0, &HashMap::new()), vec![0]);
        assert_eq!(open("").lines(), 1);
        assert_eq!(open("").line(0), "");
    }

    #[test]
    fn a_text_that_exactly_fills_a_line_is_one_line() {
        let widths = char_widths("abcde", unit);
        assert_eq!(line_starts("abcde", 5.0, &widths), vec![0]);
    }

    #[test]
    fn one_character_more_breaks_the_line_after_the_last_one_that_fits() {
        let widths = char_widths("abcdef", unit);
        assert_eq!(line_starts("abcdef", 5.0, &widths), vec![0, 5]);
        let widths = char_widths("abcdefghij", unit);
        assert_eq!(line_starts("abcdefghij", 5.0, &widths), vec![0, 5], "two full lines");
    }

    #[test]
    fn a_line_break_starts_a_line_and_is_not_shown() {
        let o = open("ab\ncd");
        assert_eq!(o.lines(), 2);
        assert_eq!(o.line(0), "ab");
        assert_eq!(o.line(1), "cd");
        let trailing = open("ab\n");
        assert_eq!(trailing.lines(), 2, "a text ending in a line break has an empty line after it");
        assert_eq!(trailing.line(1), "");
    }

    #[test]
    fn another_scale_breaks_the_lines_anew_and_keeps_the_scroll_within_them() {
        let mut o = open(&"x".repeat(626 * 40));
        assert_eq!(o.lines(), 40);
        o.scroll = o.max_scroll();
        o.rescale(1.0, |_| panic!("the same scale measures nothing"));
        assert_eq!(o.lines(), 40);
        o.rescale(1.25, |_| 2.0);
        assert_eq!(o.lines(), 80, "characters twice as wide");
        o.scroll = o.max_scroll();
        o.rescale(2.0, |_| 0.5);
        assert_eq!((o.lines(), o.scroll), (20, 3), "17 of 20 lines in view");
    }

    #[test]
    fn a_character_wider_than_the_line_has_a_line_to_itself() {
        let widths = char_widths("aWb", |c| if c == 'W' { 9.0 } else { 1.0 });
        assert_eq!(line_starts("aWb", 5.0, &widths), vec![0, 1, 2]);
    }

    #[test]
    fn the_breaks_of_the_field_width_are_where_the_box_puts_them() {
        // The text is 626 wide: 626 characters of 1 pixel make one line, the next one makes two.
        let text = "x".repeat(627);
        let o = Open::new(Kind::BlueprintExport, text.clone(), 1.0, unit);
        assert_eq!(o.lines(), 2);
        assert_eq!(o.line(0).len(), 626);
        assert_eq!(o.line(1).len(), 1);
    }

    #[test]
    fn a_long_text_is_broken_in_time_and_each_line_fits() {
        // Every character 3 wide: a line of the 626 pixels holds 208 of them (624 pixels). 300,000 characters make 1443
        // lines, the last one holding the 64 left over.
        let text = "ab".repeat(150_000);
        let o = Open::new(Kind::BlueprintExport, text, 1.0, |_| 3.0);
        assert_eq!(o.lines(), 1443);
        assert_eq!(o.line(0).len(), 208);
        assert_eq!(o.line(1442).len(), 64);
        assert_eq!(o.line(1443), "", "past the last line there is nothing");
    }

    #[test]
    fn the_window_shows_the_first_lines_and_scrolls_three_a_notch_within_the_ends() {
        // 40 lines with a trailing one: 41 lines, 17 in view, so the window scrolls 24 lines at most.
        let mut o = open(&lines_of(40));
        assert_eq!(o.lines(), 41);
        assert_eq!(o.shown(), 17);
        assert_eq!(o.max_scroll(), 24);
        assert_eq!(o.scroll, 0);
        o.wheel(-1);
        assert_eq!(o.scroll, 3, "a notch down scrolls three lines");
        o.wheel(1);
        assert_eq!(o.scroll, 0);
        o.wheel(1);
        assert_eq!(o.scroll, 0, "not above the top");
        o.wheel(-100);
        assert_eq!(o.scroll, 24, "not past the last line in view");
        assert_eq!(
            o.line(o.scroll + o.shown() - 2),
            "ab",
            "the line before the last one in view is the last text line"
        );
        assert_eq!(o.line(o.scroll + o.shown() - 1), "", "the last line in view is the empty one after the text");
    }

    #[test]
    fn a_short_text_does_not_scroll() {
        let mut o = open("ab\ncd");
        o.wheel(-5);
        assert_eq!(o.scroll, 0);
        assert_eq!(o.max_scroll(), 0);
    }

    #[test]
    fn the_hits_are_the_close_button_the_copy_button_the_text_box_and_the_panel() {
        assert_eq!(hit_at((CLOSE[0] + 1.0, CLOSE[1] + 1.0)), Some(Hit::Close));
        assert_eq!(hit_at((COPY[0] + 1.0, COPY[1] + 1.0)), Some(Hit::Copy));
        assert_eq!(hit_at((100.0, 100.0)), Some(Hit::Text));
        assert_eq!(hit_at((100.0, 30.0)), Some(Hit::Panel), "the title above the box");
        assert_eq!(hit_at((-1.0, 0.0)), None);
        assert_eq!(hit_at((WIDTH, 0.0)), None);
        // The window's own place on the test screen: its middle, and a point outside it.
        let o = open("ab");
        let place = o.window(SCREEN, 1.0);
        let screen_point = to_screen(place, [COPY[0] + 2.0, COPY[1] + 2.0, 0.0, 0.0]);
        assert_eq!(o.hit((screen_point[0], screen_point[1]), SCREEN, 1.0), Some(Hit::Copy));
        assert_eq!(o.hit((0.0, 0.0), SCREEN, 1.0), None);
    }

    #[test]
    fn the_buttons_and_the_keys_give_their_outcomes() {
        let o = open("ab");
        assert_eq!(o.press(Some(Hit::Close), MouseButton::Left), Outcome::Close);
        assert_eq!(o.press(Some(Hit::Copy), MouseButton::Left), Outcome::Copy);
        assert_eq!(o.press(Some(Hit::Copy), MouseButton::Right), Outcome::Nothing);
        assert_eq!(o.press(Some(Hit::Text), MouseButton::Left), Outcome::Nothing, "the text is not typed into");
        assert_eq!(o.press(Some(Hit::Panel), MouseButton::Left), Outcome::Nothing);
        assert_eq!(o.press(None, MouseButton::Left), Outcome::Nothing);
        assert_eq!(o.key(Key::Close), Outcome::Close);
        assert_eq!(o.key(Key::Copy), Outcome::Copy);
        assert_eq!(o.key(Key::Other), Outcome::Nothing, "typing does nothing");
    }

    #[test]
    fn the_parts_the_script_names_are_the_buttons_and_the_box() {
        let o = open("ab");
        assert_eq!(o.part_rect(Hit::Close), Some(CLOSE));
        assert_eq!(o.part_rect(Hit::Copy), Some(COPY));
        assert_eq!(o.part_rect(Hit::Text), Some(TEXT_BOX));
        assert_eq!(o.part_rect(Hit::Panel), None);
    }

    #[test]
    fn the_kinds_have_their_title_key_their_log_word_and_their_selection() {
        assert_eq!(Kind::BlueprintExport.title_key(), "blueprint-string");
        assert_eq!(Kind::BookExport.title_key(), "blueprint-book-string");
        assert_eq!(Kind::DeconstructionExport.title_key(), "deconstruction-item-string");
        assert_eq!(Kind::UpgradeExport.title_key(), "upgrade-item-string");
        assert_eq!(Kind::Import.title_key(), "import-string");
        assert_eq!(Kind::UpgradeExport.log_name(), "export");
        assert_eq!(Kind::Import.log_name(), "import");
        assert!(Kind::BookExport.selected());
        assert!(!Kind::Import.selected());
    }

    #[test]
    fn the_digest_is_fnv_1a_of_the_bytes_in_sixteen_hex_digits() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(digest("a"), "af63dc4c8601ec8c");
        assert_eq!(digest("0eNp").len(), 16);
    }
}
