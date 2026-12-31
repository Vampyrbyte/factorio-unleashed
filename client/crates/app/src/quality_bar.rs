//! The quality bar: the row under the item picker that chooses a quality for a filter. It has a drop-down with a
//! comparator (or "any quality"), one button per quality the game has, and in the picker a green button that confirms.
//! The state it makes is "any quality", or one quality with a comparator, and the rules of a click are pure and tested
//! here. Its places are the game's measures in interface pixels from the window's top left, and its looks are the gui's
//! button styles, so a mod's styles show as the game's do.

use unleashed_assets::gui::{ButtonStyle, GuiDb, Look};
use unleashed_protocol::QualityInfo;
use unleashed_render::{Renderer, UiQuad};

use crate::inventory;
use crate::ui::Ui;

/// The bar's height in interface pixels: a window with the bar is this much taller.
pub const HEIGHT: f64 = 36.0;
/// The comparators of the drop-down's list, after "any quality".
pub const COMPARATORS: [&str; 6] = [">", "<", "=", "≥", "≤", "≠"];
/// The rows of the drop-down's list: "any quality" first, then the comparators.
pub const ROWS: usize = COMPARATORS.len() + 1;
/// A row's height in interface pixels.
const ROW: f64 = 28.0;
/// Where the list's first row starts below the grid's bottom (the drop-down's bottom edge), in interface pixels.
const LIST_TOP: f64 = 20.0;
/// The comparator a quality has when none is given.
const EQUAL: &str = "=";
/// The normal quality: the one a comparator takes when the state was "any quality".
const NORMAL: &str = "normal";
/// The sides of the quality icons and the any-quality sprite in the bar, in interface pixels.
const ICON: f64 = 16.0;
const ANY: f64 = 19.0;
/// The check mark on the green button (interface pixels).
const CHECK: f64 = 20.0;

/// What the bar filters on: any quality, or one quality with a comparator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spec {
    /// Any quality (the wire's empty quality).
    Any,
    /// One quality, with the comparator ("=" for that quality itself).
    Is { quality: String, comparator: String },
}

impl Spec {
    /// The spec of a filter or request from its wire pair. None is normal with "="; an empty quality is any quality.
    pub fn from_wire(spec: Option<&(String, String)>) -> Self {
        match spec {
            None => Spec::Is { quality: NORMAL.into(), comparator: EQUAL.into() },
            Some((quality, _)) if quality.is_empty() => Spec::Any,
            Some((quality, comparator)) => Spec::Is { quality: quality.clone(), comparator: comparator.clone() },
        }
    }

    /// The wire pair of the spec: two empty strings for any quality.
    pub fn to_wire(&self) -> (String, String) {
        match self {
            Spec::Any => (String::new(), String::new()),
            Spec::Is { quality, comparator } => (quality.clone(), comparator.clone()),
        }
    }

    /// Whether the minimum of a request is free with this spec: only a quality with "=" leaves it. Any quality and the
    /// other comparators set it to 0.
    pub fn free_minimum(&self) -> bool {
        matches!(self, Spec::Is { comparator, .. } if comparator == EQUAL)
    }

    /// The comparator's sign, or None for any quality (the drop-down then shows the any-quality sprite).
    pub fn sign(&self) -> Option<&str> {
        match self {
            Spec::Any => None,
            Spec::Is { comparator, .. } => Some(comparator),
        }
    }
}

/// The level of quality `name` in `qualities`, or None when the list doesn't have it. Normal is 0 when the list leaves it
/// out (the game's lowest quality is always there, as the bridge's list has it).
pub fn level_of(name: &str, qualities: &[QualityInfo]) -> Option<u32> {
    qualities.iter().find(|q| q.name == name).map(|q| q.level).or((name == NORMAL).then_some(0))
}

/// Whether the comparator `sign` takes a quality of level `level` against a reference level. An unknown sign takes none.
fn compares(sign: &str, level: u32, reference: u32) -> bool {
    match sign {
        "=" => level == reference,
        ">" => level > reference,
        "<" => level < reference,
        "≥" => level >= reference,
        "≤" => level <= reference,
        "≠" => level != reference,
        _ => false,
    }
}

/// Whether `spec` takes a quality of `level` (its level in the list). Any quality takes all; a quality takes those its
/// comparator takes against its own level. A quality the list doesn't have takes none.
pub fn covers(spec: &Spec, level: u32, qualities: &[QualityInfo]) -> bool {
    match spec {
        Spec::Any => true,
        Spec::Is { quality, comparator } => {
            level_of(quality, qualities).is_some_and(|reference| compares(comparator, level, reference))
        }
    }
}

/// Whether two specs for one item both take some quality: a conflict. The list is the qualities that aren't hidden,
/// with normal always among them. Without a list (no quality mod: every quality is hidden) they always overlap, so two
/// requests for one item conflict there.
pub fn overlap(a: &Spec, b: &Spec, qualities: &[QualityInfo]) -> bool {
    if qualities.is_empty() {
        return true;
    }
    let normal = (!qualities.iter().any(|q| q.name == NORMAL)).then_some(0);
    qualities
        .iter()
        .map(|q| q.level)
        .chain(normal)
        .any(|level| covers(a, level, qualities) && covers(b, level, qualities))
}

/// The state a bar opens with: a slot with no item and no quality is "any quality", else the slot's spec (an item with
/// no spec is normal with "=").
pub fn opened(item: Option<&str>, spec: Option<&(String, String)>) -> Spec {
    match (item, spec) {
        (None, None) => Spec::Any,
        _ => Spec::from_wire(spec),
    }
}

/// Whether the bar is shown: some quality other than the first (the lowest, normal) is unlocked. Until then the picker
/// has no bar.
pub fn shown(qualities: &[QualityInfo]) -> bool {
    qualities.iter().skip(1).any(|q| q.unlocked)
}

/// A bar's state: the spec, and whether its drop-down's list is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub spec: Spec,
    pub open: bool,
    /// Whether confirming needs an item chosen: a quality alone does not confirm (the planners' bars).
    pub needs_item: bool,
    /// A bar with no drop-down, as the upgrade's "To": its quality buttons start where the drop-down is, its
    /// comparator is always "=", and its list never opens.
    pub plain: bool,
}

impl Bar {
    /// A bar in `spec` with its list closed. Confirming needs an item or a quality, as the inserters' filters do.
    pub fn new(spec: Spec) -> Self {
        Self { spec, open: false, needs_item: false, plain: false }
    }

    /// A planner's bar in `spec`: its list closed, and confirming needs an item chosen. `plain` is the bar without the
    /// drop-down (see [`Bar::plain`]).
    pub fn planner(spec: Spec, plain: bool) -> Self {
        Self { needs_item: true, plain, ..Self::new(spec) }
    }

    /// "Any quality" in the list: the state is any quality.
    pub fn any(&mut self) {
        self.spec = Spec::Any;
    }

    /// A quality's button: while the state is any quality it is that quality with "="; otherwise that quality with the
    /// comparator it has (the chosen one too). A plain bar always has "=".
    pub fn quality(&mut self, name: &str) {
        let comparator = match &self.spec {
            Spec::Any => EQUAL.to_string(),
            Spec::Is { comparator, .. } if !self.plain => comparator.clone(),
            Spec::Is { .. } => EQUAL.to_string(),
        };
        self.spec = Spec::Is { quality: name.to_string(), comparator };
    }

    /// A comparator in the list: while the state is any quality it is normal with that comparator; otherwise the quality
    /// stays.
    pub fn comparator(&mut self, sign: &str) {
        let quality = match &self.spec {
            Spec::Any => NORMAL.to_string(),
            Spec::Is { quality, .. } => quality.clone(),
        };
        self.spec = Spec::Is { quality, comparator: sign.to_string() };
    }

    /// An item's click in the picker. Choosing the first item in an empty slot, with nothing chosen before, while the
    /// state is any quality makes it normal with "=". Otherwise the state stays.
    pub fn item(&mut self, nothing_chosen: bool, slot_empty: bool) {
        if nothing_chosen && slot_empty && self.spec == Spec::Any {
            self.spec = Spec::from_wire(None);
        }
    }

    /// A row of the list by its index (0 is "any quality", then the comparators in order). Nothing for a row that is not
    /// there.
    pub fn row(&mut self, row: usize) {
        match row {
            0 => self.any(),
            r => {
                if let Some(sign) = COMPARATORS.get(r - 1) {
                    self.comparator(sign);
                }
            }
        }
    }

    /// Whether confirming sets the filter: with an item chosen, or with a quality (any quality alone sets nothing). A bar
    /// that needs an item confirms only with one.
    pub fn confirms(&self, chosen: bool) -> bool {
        chosen || (!self.needs_item && self.spec != Spec::Any)
    }

    /// The row of the list that is the current state: "any quality", or the comparator's row. None when the comparator
    /// is not in the list.
    pub fn current_row(&self) -> Option<usize> {
        match &self.spec {
            Spec::Any => Some(0),
            Spec::Is { comparator, .. } => COMPARATORS.iter().position(|c| c == comparator).map(|i| i + 1),
        }
    }
}

/// What the mouse is over in the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The drop-down.
    Dropdown,
    /// A row of the open list, from 0.
    Row(usize),
    /// A quality's button, from 0.
    Quality(usize),
    /// The green button (only in the picker).
    Green,
    /// The bar's frame, where no button is.
    Frame,
}

/// The bar's places in a window: its top left and scale, the height `h0` of its grid (the window's height without the
/// bar, in interface pixels), whether it has the green button, and whether the open list goes upwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    origin: [f64; 2],
    scale: f64,
    h0: f64,
    with_green: bool,
    up: bool,
}

impl Layout {
    /// The bar under the window `window` (window pixels) drawn at `scale`, whose grid is `h0` interface pixels high, on
    /// a screen `screen` window pixels high. The open list goes upwards when its seven rows don't fit between the
    /// drop-down and the screen's bottom.
    pub fn new(window: [f64; 4], scale: f64, h0: f64, with_green: bool, screen: f64) -> Self {
        let below = window[1] + (h0 + LIST_TOP + ROW * ROWS as f64) * scale;
        Self { origin: [window[0], window[1]], scale, h0, with_green, up: below > screen }
    }

    /// A rectangle in interface pixels, with its `y` from the grid's bottom `H0`, in window pixels.
    fn at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        let s = self.scale;
        [self.origin[0] + x * s, self.origin[1] + (self.h0 + y) * s, w * s, h * s]
    }

    /// The bar's frame: x 12, 424 wide, its top 12 above `H0`.
    pub fn frame(&self) -> [f64; 4] {
        self.at(12.0, -12.0, 424.0, HEIGHT)
    }

    /// The drop-down: x 19, 56 by 28, its top 8 above `H0`.
    pub fn dropdown(&self) -> [f64; 4] {
        self.at(19.0, -8.0, 56.0, 28.0)
    }

    /// Quality button `k` (from 0): x 83 and 28 further on for each, 28 square, its top 8 above `H0`.
    pub fn quality(&self, k: usize) -> [f64; 4] {
        self.quality_at(k, false)
    }

    /// Quality button `k` of a bar, with `plain` its bar without the drop-down: then the buttons start at the drop-down's
    /// x (19), else at 83 (see [`Bar::plain`]).
    pub fn quality_at(&self, k: usize, plain: bool) -> [f64; 4] {
        let x = if plain { 19.0 } else { 83.0 };
        self.at(x + 28.0 * k as f64, -8.0, 28.0, 28.0)
    }

    /// The green button: x 403, 28 square, its top 8 above `H0`.
    pub fn green(&self) -> [f64; 4] {
        self.at(403.0, -8.0, 28.0, 28.0)
    }

    /// List row `r` (from 0): x 19, 56 by 28. Downwards its top is 20 below `H0` and 28 lower for each row; upwards its
    /// last row ends where the drop-down begins.
    pub fn row(&self, r: usize) -> [f64; 4] {
        let y = if self.up { -8.0 - ROW * (ROWS - r) as f64 } else { LIST_TOP + ROW * r as f64 };
        self.at(19.0, y, 56.0, 28.0)
    }

    /// What is over `point` (window pixels) with `qualities` buttons. The open list has the mouse first, wherever it is
    /// (over the grid too, when it opens upwards), then the drop-down, the quality buttons, the green button and the
    /// frame.
    pub fn hit(&self, point: (f64, f64), bar: &Bar, qualities: usize) -> Option<Hit> {
        if bar.open
            && let Some(r) = (0..ROWS).find(|&r| inventory::inside(self.row(r), point))
        {
            return Some(Hit::Row(r));
        }
        if !bar.plain && inventory::inside(self.dropdown(), point) {
            return Some(Hit::Dropdown);
        }
        if let Some(k) = (0..qualities).find(|&k| inventory::inside(self.quality_at(k, bar.plain), point)) {
            return Some(Hit::Quality(k));
        }
        if self.with_green && inventory::inside(self.green(), point) {
            return Some(Hit::Green);
        }
        inventory::inside(self.frame(), point).then_some(Hit::Frame)
    }
}

/// A button's state, for its look and its text colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Normal,
    Hovered,
    Selected,
    Disabled,
}

/// The look of `style` in `state`.
fn look_of(style: &ButtonStyle, state: State) -> &Look {
    match state {
        State::Normal => &style.normal,
        State::Hovered => &style.hovered,
        State::Selected => &style.selected,
        State::Disabled => &style.disabled,
    }
}

/// The text colour of `style` in `state`, white where the style gives none.
fn colour_of(style: &ButtonStyle, state: State) -> [f32; 4] {
    let colour = match state {
        State::Normal => style.font_colours.normal,
        State::Hovered => style.font_colours.hovered,
        State::Selected => style.font_colours.selected,
        State::Disabled => style.font_colours.disabled,
    };
    colour.unwrap_or([1.0; 4])
}

/// The content of a drop-down or a row: the comparator's sign in `font` (left, on the middle of `rect`), or for any
/// quality the any-quality sprite in the same place.
#[allow(clippy::too_many_arguments)]
fn sign_or_any(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    rect: [f64; 4],
    sign: Option<&str>,
    font: &str,
    colour: [f32; 4],
    s: f64,
) {
    match sign {
        Some(text) => {
            if let Some(font) = gui.fonts.get(font) {
                let at = [rect[0] + 8.0 * s, rect[1] + rect[3] / 2.0];
                inventory::label(ui, renderer, out, font, at, text, colour, s);
            }
        }
        None => {
            if let Some(layer) = gui.any_quality.first() {
                let box_ = [rect[0] + 8.0 * s, rect[1], ANY * s, rect[3]];
                inventory::centred(ui, out, &inventory::fit(layer, ANY), box_, s, 1.0);
            }
        }
    }
}

/// Draws the bar: its frame, the drop-down, the quality buttons and, in the picker, the green button. `chosen` is whether
/// the picker has an item (the green button is dark without one and without a quality). `hit` is what the mouse is over.
/// The open list is drawn by [`draw_list`], after everything else.
#[allow(clippy::too_many_arguments)]
pub fn draw_bar(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    layout: &Layout,
    bar: &Bar,
    qualities: &[QualityInfo],
    chosen: bool,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let s = layout.scale;
    if let Some(frame) = gui.frames.get("inside_shallow_frame") {
        ui.look(out, &frame.look, layout.frame(), s);
    }
    if let Some(style) = gui.buttons.get("dropdown_button").filter(|_| !bar.plain) {
        let state = if bar.open {
            State::Selected
        } else if hit == Some(Hit::Dropdown) {
            State::Hovered
        } else {
            State::Normal
        };
        let rect = layout.dropdown();
        ui.look(out, look_of(style, state), rect, s);
        let colour = colour_of(style, state);
        sign_or_any(ui, renderer, gui, out, rect, bar.spec.sign(), "default-dropdown", colour, s);
        if let Some(arrow) = gui.dropdown_arrow.as_ref() {
            // The arrow's middle is at x 44, 16 wide.
            let box_ = [rect[0] + (44.0 - ICON / 2.0) * s, rect[1], ICON * s, rect[3]];
            inventory::centred(ui, out, &inventory::fit(arrow, ICON), box_, s, 1.0);
        }
    }
    for (k, quality) in qualities.iter().enumerate() {
        let rect = layout.quality_at(k, bar.plain);
        let selected = matches!(&bar.spec, Spec::Is { quality: q, .. } if *q == quality.name);
        let state = if selected {
            State::Selected
        } else if hit == Some(Hit::Quality(k)) {
            State::Hovered
        } else {
            State::Normal
        };
        if let Some(style) = gui.buttons.get("tool_button") {
            ui.look(out, look_of(style, state), rect, s);
        }
        if let Some(icon) = gui.qualities.get(&quality.name) {
            for layer in &icon.icon {
                inventory::centred(ui, out, &inventory::fit(layer, ICON), rect, s, 1.0);
            }
        }
    }
    if layout.with_green
        && let Some(style) = gui.buttons.get("green_button")
    {
        let enabled = bar.confirms(chosen);
        let state = if !enabled {
            State::Disabled
        } else if hit == Some(Hit::Green) {
            State::Hovered
        } else {
            State::Normal
        };
        let rect = layout.green();
        ui.look(out, look_of(style, state), rect, s);
        if let Some(picture) = gui.sprites.get("check_mark") {
            inventory::centred(ui, out, &inventory::fit(picture, CHECK), rect, s, if enabled { 1.0 } else { 0.5 });
        }
    }
}

/// Draws the open list of the drop-down: seven rows from "any quality", the current one selected, the mouse's hovered and
/// the others normal. Nothing while the list is closed. Drawn last, so that it lies over everything else.
pub fn draw_list(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    layout: &Layout,
    bar: &Bar,
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    if !bar.open {
        return;
    }
    let Some(style) = gui.buttons.get("list_box_item") else { return };
    let s = layout.scale;
    let current = bar.current_row();
    for row in 0..ROWS {
        let rect = layout.row(row);
        let state = if current == Some(row) {
            State::Selected
        } else if hit == Some(Hit::Row(row)) {
            State::Hovered
        } else {
            State::Normal
        };
        ui.look(out, look_of(style, state), rect, s);
        let sign = row.checked_sub(1).and_then(|i| COMPARATORS.get(i).copied());
        sign_or_any(ui, renderer, gui, out, rect, sign, "default-listbox", colour_of(style, state), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quality of the list.
    fn quality(name: &str, level: u32, unlocked: bool) -> QualityInfo {
        QualityInfo { name: name.into(), level, unlocked }
    }

    /// A pair for a wire spec.
    fn pair(quality: &str, comparator: &str) -> (String, String) {
        (quality.into(), comparator.into())
    }

    /// The state of a quality with a comparator.
    fn is(quality: &str, comparator: &str) -> Spec {
        Spec::Is { quality: quality.into(), comparator: comparator.into() }
    }

    /// Whether two rectangles are the same, to a rounding error.
    fn near(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn the_wire_of_a_spec_both_ways() {
        assert_eq!(Spec::from_wire(None), is("normal", "="), "no spec is normal with =");
        assert_eq!(Spec::from_wire(Some(&pair("", ""))), Spec::Any, "an empty quality is any quality");
        assert_eq!(Spec::from_wire(Some(&pair("rare", "≥"))), is("rare", "≥"));
        assert_eq!(Spec::Any.to_wire(), (String::new(), String::new()), "any quality is two empty strings");
        assert_eq!(is("rare", "≥").to_wire(), pair("rare", "≥"));
        assert_eq!(Spec::Any.sign(), None, "any quality has no sign");
        assert_eq!(is("rare", ">").sign(), Some(">"));
    }

    #[test]
    fn a_bar_opens_on_the_filter_or_on_any_quality_for_an_empty_slot() {
        assert_eq!(opened(None, None), Spec::Any, "an empty slot is any quality");
        assert_eq!(opened(Some("plate"), None), is("normal", "="), "an item with no spec is normal with =");
        assert_eq!(opened(None, Some(&pair("rare", ">"))), is("rare", ">"), "a quality alone is that filter");
        assert_eq!(opened(Some("plate"), Some(&pair("", ""))), Spec::Any, "an item of any quality is any");
    }

    #[test]
    fn every_row_of_the_state_table() {
        // A quality is clicked while it is any: that quality with "=".
        let mut bar = Bar::new(Spec::Any);
        bar.quality("epic");
        assert_eq!(bar.spec, is("epic", "="));
        // While it is not any, the comparator stays, the chosen quality too.
        bar.comparator(">");
        bar.quality("rare");
        assert_eq!(bar.spec, is("rare", ">"));
        bar.quality("rare");
        assert_eq!(bar.spec, is("rare", ">"), "the chosen quality keeps its comparator");
        // "Any quality" in the list.
        bar.any();
        assert_eq!(bar.spec, Spec::Any);
        // A comparator while it is any: normal with it.
        bar.comparator("≥");
        assert_eq!(bar.spec, is("normal", "≥"));
        // A comparator otherwise: the quality stays.
        bar.quality("rare");
        bar.comparator("<");
        assert_eq!(bar.spec, is("rare", "<"));
    }

    #[test]
    fn an_item_click_makes_normal_only_for_an_empty_slot_with_nothing_chosen_and_any() {
        let mut bar = Bar::new(Spec::Any);
        bar.item(true, true);
        assert_eq!(bar.spec, is("normal", "="), "nothing chosen, an empty slot, any: normal with =");
        let mut bar = Bar::new(Spec::Any);
        bar.item(false, true);
        assert_eq!(bar.spec, Spec::Any, "something chosen already: unchanged");
        let mut bar = Bar::new(Spec::Any);
        bar.item(true, false);
        assert_eq!(bar.spec, Spec::Any, "a filled slot: unchanged");
        let mut bar = Bar::new(is("rare", ">"));
        bar.item(true, true);
        assert_eq!(bar.spec, is("rare", ">"), "not any: unchanged");
    }

    #[test]
    fn the_rows_of_the_list_are_any_then_the_comparators() {
        let mut bar = Bar::new(is("rare", "="));
        bar.row(0);
        assert_eq!(bar.spec, Spec::Any, "row 0 is any quality");
        bar.row(3);
        assert_eq!(bar.spec, is("normal", "="), "row 3 is = (the third comparator), and any takes normal");
        bar.row(6);
        assert_eq!(bar.spec, is("normal", "≠"), "row 6 is ≠");
        bar.row(7);
        assert_eq!(bar.spec, is("normal", "≠"), "a row past the list changes nothing");
    }

    #[test]
    fn the_bar_is_shown_with_a_quality_other_than_the_first_unlocked() {
        assert!(!shown(&[]), "no qualities");
        assert!(!shown(&[quality("normal", 0, true)]), "normal alone");
        assert!(!shown(&[quality("normal", 0, true), quality("rare", 2, false)]), "one unlocked, the others locked");
        assert!(shown(&[quality("normal", 0, false), quality("rare", 2, true)]), "one other unlocked");
        assert!(shown(&[quality("normal", 0, true), quality("rare", 2, true)]), "two unlocked");
    }

    #[test]
    fn confirming_needs_an_item_or_a_quality() {
        assert!(!Bar::new(Spec::Any).confirms(false), "no item and any quality: dark");
        assert!(Bar::new(Spec::Any).confirms(true), "an item with any quality");
        assert!(Bar::new(is("epic", "=")).confirms(false), "a quality alone");
    }

    #[test]
    fn the_places_at_scale_one() {
        // A window at (100, 200) whose grid is 548 high: the bar's frame is 12 above the grid's bottom.
        let layout = Layout::new([100.0, 200.0, 448.0, 584.0], 1.0, 548.0, true, 1016.0);
        assert!(near(layout.frame(), [112.0, 736.0, 424.0, 36.0]));
        assert!(near(layout.dropdown(), [119.0, 740.0, 56.0, 28.0]));
        assert!(near(layout.quality(0), [183.0, 740.0, 28.0, 28.0]));
        assert!(near(layout.quality(2), [239.0, 740.0, 28.0, 28.0]));
        assert!(near(layout.green(), [503.0, 740.0, 28.0, 28.0]));
        assert!(near(layout.row(0), [119.0, 768.0, 56.0, 28.0]));
        assert!(near(layout.row(6), [119.0, 936.0, 56.0, 28.0]), "the seventh row, 168 lower");
    }

    #[test]
    fn the_places_at_scale_one_and_a_half() {
        let layout = Layout::new([100.0, 200.0, 672.0, 876.0], 1.5, 548.0, true, 1400.0);
        assert!(near(layout.frame(), [118.0, 1004.0, 636.0, 54.0]));
        assert!(near(layout.dropdown(), [128.5, 1010.0, 84.0, 42.0]));
        assert!(near(layout.quality(1), [100.0 + 111.0 * 1.5, 1010.0, 42.0, 42.0]));
        assert!(near(layout.green(), [100.0 + 403.0 * 1.5, 1010.0, 42.0, 42.0]));
        assert!(near(layout.row(1), [128.5, 200.0 + 568.0 * 1.5 + 42.0, 84.0, 42.0]));
    }

    #[test]
    fn a_plain_bar_has_its_qualities_where_the_drop_down_is_and_no_drop_down() {
        let layout = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 1016.0);
        let plain = Bar::planner(Spec::Is { quality: "rare".into(), comparator: "=".into() }, true);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(layout.quality_at(0, true), [19.0, 540.0, 28.0, 28.0], "the first quality where the drop-down was");
        assert_eq!(layout.quality_at(1, true)[0], 47.0, "28 further on for each");
        assert_eq!(layout.hit(centre(layout.quality_at(0, true)), &plain, 3), Some(Hit::Quality(0)));
        assert_eq!(layout.hit(centre(layout.quality_at(2, true)), &plain, 3), Some(Hit::Quality(2)));
        assert_eq!(layout.hit(centre(layout.dropdown()), &plain, 0), Some(Hit::Frame), "no drop-down on a plain bar");
        let open = Bar { open: true, ..plain.clone() };
        assert_eq!(layout.hit((200.0, 550.0), &open, 3), Some(Hit::Frame), "its list never has rows");
    }

    #[test]
    fn a_plain_bar_sets_the_equal_comparator_and_a_planner_bar_needs_an_item_to_confirm() {
        let mut plain = Bar::planner(Spec::Is { quality: "normal".into(), comparator: "≥".into() }, true);
        plain.quality("rare");
        assert_eq!(plain.spec, Spec::Is { quality: "rare".into(), comparator: "=".into() });
        assert!(!plain.confirms(false), "a quality alone does not confirm a planner's bar");
        assert!(plain.confirms(true), "an item chosen confirms");
        let filter = Bar::planner(Spec::Is { quality: "rare".into(), comparator: "≥".into() }, false);
        assert!(!filter.confirms(false), "needs an item even with a quality");
        let inserter = Bar::new(Spec::Is { quality: "rare".into(), comparator: "≥".into() });
        assert!(inserter.confirms(false), "an inserter's bar confirms with a quality alone");
        assert!(!Bar::new(Spec::Any).confirms(false), "any quality alone sets nothing");
    }

    #[test]
    fn the_green_button_is_only_there_when_the_bar_has_it() {
        let with = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 1016.0);
        let without = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, false, 1016.0);
        let bar = Bar::new(Spec::Any);
        let on_green = (415.0, 540.0);
        assert_eq!(with.hit(on_green, &bar, 0), Some(Hit::Green));
        assert_eq!(without.hit(on_green, &bar, 0), Some(Hit::Frame), "no green button: the frame");
    }

    #[test]
    fn the_hit_test_finds_each_part() {
        let layout = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 1016.0);
        let bar = Bar::new(Spec::Any);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(layout.hit(centre(layout.dropdown()), &bar, 3), Some(Hit::Dropdown));
        assert_eq!(layout.hit(centre(layout.quality(1)), &bar, 3), Some(Hit::Quality(1)));
        assert_eq!(layout.hit(centre(layout.quality(3)), &bar, 3), Some(Hit::Frame), "no button beyond the qualities");
        assert_eq!(layout.hit((20.0, 537.0), &bar, 3), Some(Hit::Frame), "the frame where no button is");
        assert_eq!(layout.hit((5.0, 5.0), &bar, 3), None, "outside");
    }

    #[test]
    fn a_list_that_opens_downwards_lies_below_the_bar_and_has_the_mouse_outside_the_window() {
        let layout = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 1016.0);
        let closed = Bar::new(Spec::Any);
        let open = Bar { open: true, ..Bar::new(Spec::Any) };
        // The first row starts 20 below the grid's bottom, so a point on the grid is not on a row.
        assert_eq!(layout.row(0), [19.0, 568.0, 56.0, 28.0], "below the drop-down, under the grid");
        assert_eq!(layout.hit((200.0, 300.0), &open, 3), None, "over the grid, the list has no row");
        // The first row is over the window's bottom edge: the list has the mouse there.
        let first = layout.row(0);
        assert_eq!(layout.hit((first[0] + 5.0, first[1] + 5.0), &open, 3), Some(Hit::Row(0)));
        // The last row lies below the window, and the list still has it.
        let last = layout.row(6);
        assert_eq!(layout.hit((last[0] + 5.0, last[1] + 5.0), &open, 3), Some(Hit::Row(6)), "outside the window");
        assert_eq!(layout.hit((last[0] + 5.0, last[1] + 5.0), &closed, 3), None, "a closed list has no rows");
    }

    #[test]
    fn a_list_that_opens_upwards_ends_at_the_drop_down_and_has_the_mouse_over_the_grid() {
        // A screen 700 high: seven rows do not fit below the drop-down, so the list is above it.
        let layout = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 700.0);
        let open = Bar { open: true, ..Bar::new(Spec::Any) };
        assert_eq!(layout.row(0), [19.0, 344.0, 56.0, 28.0], "the first row, 196 above the drop-down's top");
        assert_eq!(layout.row(6), [19.0, 512.0, 56.0, 28.0], "the last row ends where the drop-down begins (540)");
        // A point over the grid, on the first row: the list has it, not the grid.
        assert_eq!(layout.hit((24.0, 349.0), &open, 3), Some(Hit::Row(0)), "the list is over the grid");
        assert_eq!(layout.hit((24.0, 530.0), &open, 3), Some(Hit::Row(6)), "the last row over the grid");
        // The drop-down is still there, below the last row, and a closed list has no rows over the grid.
        assert_eq!(layout.hit((24.0, 545.0), &open, 3), Some(Hit::Dropdown));
        let closed = Bar::new(Spec::Any);
        assert_eq!(layout.hit((24.0, 349.0), &closed, 3), None, "a closed list is not there");
    }

    #[test]
    fn the_list_opens_upwards_only_when_seven_rows_do_not_fit_below_the_drop_down() {
        // The seven rows end 216 below the grid's bottom: 764 window pixels down from the window's top.
        let fits = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 764.0);
        assert_eq!(fits.row(0)[1], 568.0, "exactly fitting: downwards");
        let short = Layout::new([0.0, 0.0, 448.0, 584.0], 1.0, 548.0, true, 763.0);
        assert_eq!(short.row(0)[1], 344.0, "one pixel short: upwards");
    }

    #[test]
    fn the_rows_at_scale_one_and_a_half_in_both_directions() {
        // Downwards: the window at (100, 200), its grid 548 high, the screen 1400 high.
        let down = Layout::new([100.0, 200.0, 672.0, 876.0], 1.5, 548.0, true, 1400.0);
        assert!(near(down.row(0), [128.5, 1052.0, 84.0, 42.0]), "the first row below the drop-down");
        // Upwards: the screen 1300 high, so the list is above the drop-down (its top at 1010).
        let up = Layout::new([100.0, 200.0, 672.0, 876.0], 1.5, 548.0, true, 1300.0);
        assert!(near(up.row(0), [128.5, 716.0, 84.0, 42.0]), "the first row, 294 above the drop-down's top");
        assert!(near(up.row(6), [128.5, 968.0, 84.0, 42.0]), "the last row ends at the drop-down's top");
        assert!(near(up.dropdown(), [128.5, 1010.0, 84.0, 42.0]), "the drop-down stays where it is");
        let open = Bar { open: true, ..Bar::new(Spec::Any) };
        let centre = (128.5 + 42.0, 968.0 + 21.0);
        assert_eq!(up.hit(centre, &open, 3), Some(Hit::Row(6)), "the last row over the grid, at scale 1.5");
    }

    #[test]
    fn the_levels_of_the_list_and_normal_at_zero_when_the_list_leaves_it_out() {
        let list = [quality("normal", 0, true), quality("rare", 2, true)];
        assert_eq!(level_of("rare", &list), Some(2));
        assert_eq!(level_of("epic", &list), None, "a quality the list doesn't have");
        assert_eq!(level_of("normal", &[quality("rare", 2, true)]), Some(0), "normal is 0 without it in the list");
    }

    #[test]
    fn a_spec_covers_the_qualities_its_comparator_takes() {
        let list = [quality("normal", 0, true), quality("uncommon", 1, true), quality("rare", 2, true)];
        assert!(covers(&Spec::Any, 1, &list), "any quality takes all");
        assert!(covers(&is("rare", "="), 2, &list));
        assert!(!covers(&is("rare", "="), 1, &list));
        assert!(covers(&is("uncommon", "≥"), 2, &list), "a minimum takes the higher ones too");
        assert!(!covers(&is("uncommon", "≥"), 0, &list));
        assert!(covers(&is("rare", "≠"), 0, &list));
        assert!(!covers(&is("epic", "="), 2, &list), "a quality the list doesn't have takes none");
    }

    #[test]
    fn the_overlaps_of_the_bridge_s_examples() {
        let list = [quality("normal", 0, true), quality("uncommon", 1, true), quality("rare", 2, true)];
        let normal = is("normal", "=");
        let rare = is("rare", "=");
        assert!(overlap(&rare, &is("normal", ">"), &list), "rare beside > normal: refused");
        assert!(!overlap(&rare, &normal, &list), "rare beside normal: taken");
        assert!(overlap(&Spec::Any, &rare, &list), "any beside rare: refused");
        assert!(overlap(&normal, &normal, &list), "normal beside normal");
        assert!(!overlap(&is("rare", "<"), &rare, &list), "< rare beside rare: taken");
        assert!(!overlap(&is("uncommon", ">"), &is("rare", "<"), &list), "> uncommon beside < rare: taken");
        assert!(overlap(&is("rare", "<"), &normal, &list), "< rare takes normal too, beside normal: refused");
    }

    #[test]
    fn without_a_list_every_two_specs_overlap_and_without_normal_in_it_normal_is_still_a_quality() {
        assert!(overlap(&is("normal", "="), &is("normal", "="), &[]), "no list: two normal requests conflict");
        assert!(overlap(&is("rare", "="), &is("normal", "="), &[]), "no list: a conflict too");
        let only_rare = [quality("rare", 2, true)];
        assert!(overlap(&is("normal", "="), &is("normal", "="), &only_rare), "normal with it left out");
        assert!(!overlap(&is("rare", "="), &is("normal", "="), &only_rare), "rare and normal are apart");
    }

    #[test]
    fn only_a_quality_with_equal_takes_a_free_minimum() {
        assert!(is("rare", "=").free_minimum());
        assert!(!is("rare", ">").free_minimum(), "another comparator sets the minimum to 0");
        assert!(!Spec::Any.free_minimum(), "any quality sets it to 0");
    }

    #[test]
    fn the_current_row_is_any_or_the_comparator_s_row() {
        assert_eq!(Bar::new(Spec::Any).current_row(), Some(0));
        assert_eq!(Bar::new(is("rare", "=")).current_row(), Some(3));
        assert_eq!(Bar::new(is("rare", ">=")).current_row(), None, "not one of the list's signs");
    }
}
