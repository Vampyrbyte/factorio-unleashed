//! The settings of an open inserter or splitter, as its window shows them below the preview: an inserter's hand, its
//! filters with their mode, and its hand size; a splitter's input and output priorities and its filter. The rows'
//! rectangles, what the mouse is over and what a click sends are pure ([`Settings::parts`], [`press`], [`set_filter`]);
//! [`draw_settings`] draws the rows through `ui`. Positions are the game's, at interface scale 1, from the right panel's
//! top left (a row's `top` is its top, as `machine.rs` lays them out).

use unleashed_assets::Words;
use unleashed_assets::gui::{CheckStyle, FontStyle, GuiDb, Look, SwitchStyle};
use unleashed_protocol::{Command, InserterSettings, Side, SplitterSettings, TurretTargets};
use unleashed_render::{Renderer, UiQuad};

use crate::chest::{EMPTY_ALPHA, Layout};
use crate::inventory::{self, Modifiers};
use crate::picker::Source;
use crate::quickbar::Button;
use crate::ui::{BLACK, ICON, SLOT_INSET, Ui, WHITE};

/// A checkbox's box, its text's x, and the space from the box's right edge to the text's (the box's width is 22 with
/// the text's space, so the checkbox is 22 plus the text's width).
const BOX: f64 = 14.0;
const TEXT_X: f64 = 34.0;
const CHECK_W: f64 = 22.0;
/// The left edge of the rows' content.
const LEFT: f64 = 12.0;
/// A word's height, and a switch's: 16 high, 32 wide, with its knob (14 square) 1 below its top, at x 2, 9 and 16.
const WORD_H: f64 = 20.0;
const SWITCH_H: f64 = 16.0;
const SWITCH_W: f64 = 32.0;
const KNOB: f64 = 14.0;
const KNOB_X: [f64; 3] = [2.0, 9.0, 16.0];
/// The gap between a word and a switch, and the gap from the splitter's words' column to its switch's.
const GAP: f64 = 4.0;
/// The gap between the wider priority text and the side words.
const SIDE_GAP: f64 = 16.0;
/// A splitter's switch parts: the left and right thirds are 11 wide, the middle 10.
const THIRD: [(Side, f64, f64); 3] = [(Side::Left, 0.0, 11.0), (Side::None, 11.0, 10.0), (Side::Right, 21.0, 11.0)];
/// The filter slots: 40 square, the last ending at this x.
const SLOT: f64 = 40.0;
const SLOTS_END: f64 = 412.0;
/// The slider: its bar from `BAR_X` (164) over `BAR_W` (160), its knob's centre from `BAR_LEFT` (170) over `BAR_SPAN`.
const BAR_X: f64 = 164.0;
const BAR_W: f64 = 160.0;
const BAR_LEFT: f64 = 170.0;
const BAR_SPAN: f64 = 148.0;
/// The bar's height and its caps' width, the notch's size and the knob's size.
const BAR_H: f64 = 12.0;
const CAP: f64 = 4.0;
const NOTCH: (f64, f64) = (2.0, 8.0);
const KNOB_SIZE: (f64, f64) = (12.0, 17.0);
/// The number box's place from the row's top and its size.
const NUMBER_X: f64 = 332.0;
const NUMBER: (f64, f64) = (80.0, 28.0);
/// The "Filter" word's right edge.
const FILTER_END: f64 = 364.0;
/// A turret's target slots: at most this many (the empty one after the list included), at the slots' top (from the
/// row's top) and the checkbox's middle from it.
const MAX_TARGETS: usize = 10;
const TARGET_SLOTS_TOP: f64 = 28.0;
const TARGET_BOX_MIDDLE: f64 = 87.0;
/// The slots' frame's width: ten slots, whatever is in them.
const TARGET_FRAME_W: f64 = 400.0;
/// A turret's targets' block: its height (the row block is 97 high).
pub const TARGETS_H: f64 = 97.0;
/// A pump's rows: the filter row's height (the "Select filter" word, then the slot 27 below the top).
pub const PUMP_H: f64 = 67.0;

/// The widths of the words the places depend on, in interface pixels, rounded up. Each is 0 when its font or style is
/// missing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widths {
    pub use_filters: f64,
    pub hand_size: f64,
    pub whitelist: f64,
    pub blacklist: f64,
    pub input: f64,
    pub output: f64,
    pub left: f64,
    pub right: f64,
    pub filter: f64,
    pub ignore_unlisted: f64,
}

impl Widths {
    /// The widths of the words the rows depend on: the checkboxes' texts in the checkbox's font, the switches' words in
    /// the switch's active font, and "Filter" in the default font.
    pub fn measure(ui: &mut Ui, gui: &GuiDb, words: &Words) -> Self {
        let check = gui.checkbox.as_ref().and_then(|c| gui.fonts.get(&c.font));
        let bold = gui.switch.as_ref().and_then(|s| gui.fonts.get(&s.active_font));
        let plain = gui.fonts.get("default");
        let mut width = |font: Option<&FontStyle>, section: &str, key: &str| {
            let text = words.ui(section, key);
            font.map_or(0.0, |f| f64::from(ui.text_width(f, f.size, text)).ceil())
        };
        Self {
            use_filters: width(check, "gui-inserter", "use-filters"),
            hand_size: width(check, "gui-inserter", "override-stack-size"),
            whitelist: width(bold, "gui-inserter", "whitelist"),
            blacklist: width(bold, "gui-inserter", "blacklist"),
            input: width(check, "gui-splitter", "input-priority"),
            output: width(check, "gui-splitter", "output-priority"),
            left: width(bold, "gui-splitter", "left"),
            right: width(bold, "gui-splitter", "right"),
            filter: width(plain, "gui-inserter", "filter"),
            ignore_unlisted: width(check, "gui-turret", "priority-ignore-unlisted"),
        }
    }
}

/// A splitter's priority: its input or its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Input,
    Output,
}

/// A part of a settings window the mouse can be over or click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// An inserter's "Use filters" box or text.
    UseFilters,
    /// An inserter's whitelist or blacklist switch.
    Mode,
    /// An inserter's "Whitelist" (`blacklist` false) or "Blacklist" word.
    ModeWord { blacklist: bool },
    /// An inserter's "Override hand size" box or text.
    HandSize,
    /// An inserter's hand size slider.
    Slider,
    /// A splitter's "Input priority" or "Output priority" box or text.
    Priority(Which),
    /// One of a splitter's switch's thirds (`Left`, `None` in the middle, `Right`).
    Switch(Which, Side),
    /// A splitter's "Left" or "Right" word.
    SideWord(Which, Side),
    /// A filter slot, from 1 (a splitter's is 1).
    Filter(u32),
    /// A turret's target slot, from 1: the listed targets, then the empty slot after them.
    Target(u32),
    /// A turret's "Ignore unlisted targets" box or text.
    IgnoreUnlisted,
}

/// The settings' rows of a window: their tops, and what they show.
#[derive(Clone, Debug, PartialEq)]
pub enum Settings {
    /// An inserter: its hand row's top, its filters' row's top (None without filter slots), its hand size row's top,
    /// what it holds and the widths of its words.
    Inserter { hand: f64, filters: Option<f64>, size: f64, now: InserterSettings, widths: Widths },
    /// A splitter: its input row's top, its output row's top, what it holds and the widths of its words.
    Splitter { input: f64, output: f64, now: SplitterSettings, widths: Widths },
    /// A turret: its targets' row's top (the slots and the checkbox are in it), what it targets and the widths.
    Turret { top: f64, now: TurretTargets, widths: Widths },
    /// A pump: its filter's row's top, the fluid it filters ("" for none) and the widths.
    Pump { top: f64, filter: String, widths: Widths },
}

/// The hand size the slider has at `x` (right panel pixels) for the largest size `max`, from 1 to `max`.
fn size_at_x(x: f64, max: u32) -> u32 {
    let top = f64::from(max.max(1) - 1);
    let n = ((x - BAR_LEFT) / BAR_SPAN * top).round() + 1.0;
    n.clamp(1.0, f64::from(max.max(1))) as u32
}

/// The knob's middle for size `v` of `max`: 170 when there is one size only, else along the bar's span.
fn knob_x(v: u32, max: u32) -> f64 {
    if max <= 1 {
        return BAR_LEFT;
    }
    BAR_LEFT + BAR_SPAN * f64::from(v.max(1) - 1) / f64::from(max - 1)
}

/// The place of hand size `n` on an inserter's slider, in the right panel's coordinates: the knob's middle, at the bar's
/// middle. None for a splitter, or a size the slider has no place for (below 1, or over its largest).
pub fn slider_point(settings: &Settings, n: u32) -> Option<[f64; 2]> {
    match settings {
        // The bar is 12 below the row's top, 12 high.
        Settings::Inserter { size, now, .. } if (1..=now.max).contains(&n) => {
            Some([knob_x(n, now.max), size + 12.0 + BAR_H / 2.0])
        }
        _ => None,
    }
}

/// A splitter's side for a priority.
fn side_of(now: &SplitterSettings, which: Which) -> Side {
    match which {
        Which::Input => now.input,
        Which::Output => now.output,
    }
}

/// A rectangle of a checkbox's row at `middle`: its box and its text (`text_w` wide).
fn checkbox_rect(middle: f64, text_w: f64) -> [f64; 4] {
    [LEFT, middle - 10.0, CHECK_W + text_w, WORD_H]
}

/// A word's rectangle at `x` on `middle`, `w` wide.
fn word_rect(x: f64, middle: f64, w: f64) -> [f64; 4] {
    [x, middle - 10.0, w, WORD_H]
}

impl Settings {
    /// Every part with its rectangle (right panel coordinates, interface pixels), in the order they are laid out.
    pub fn parts(&self) -> Vec<(Part, [f64; 4])> {
        match self {
            Settings::Inserter { filters, size, now, widths, .. } => inserter_parts(*filters, *size, now, widths),
            Settings::Splitter { input, output, widths, .. } => splitter_parts(*input, *output, widths),
            Settings::Turret { top, now, widths } => turret_parts(*top, now, widths),
            Settings::Pump { top, .. } => pump_parts(*top),
        }
    }

    /// The item (or entity or fluid name) the picker of `source` shows as chosen in slot `n`, if the slot has one.
    pub fn chosen(&self, source: Source, n: u32) -> Option<&str> {
        match source {
            Source::Targets => self.target(n),
            Source::Items | Source::Fluids => self.filter(n),
        }
    }

    /// The target of slot `n` (from 1) of a turret, if it has one.
    pub fn target(&self, n: u32) -> Option<&str> {
        match self {
            Settings::Turret { now, .. } => now.list.get((n as usize).checked_sub(1)?).map(String::as_str),
            _ => None,
        }
    }

    /// The names the picker of `source` can not take for slot `n`: a turret's targets in its other slots.
    pub fn taken(&self, source: Source, n: u32) -> Vec<String> {
        match (self, source) {
            (Settings::Turret { now, .. }, Source::Targets) => now
                .list
                .iter()
                .enumerate()
                .filter(|(i, _)| *i + 1 != n as usize)
                .map(|(_, name)| name.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the picker of `source` can still set slot `n`: a turret's target slots up to the first empty one (at
    /// most ten), or a filter slot while the filters are on.
    pub fn can_pick(&self, source: Source, n: u32) -> bool {
        match (self, source) {
            (Settings::Turret { now, .. }, Source::Targets) => {
                n >= 1 && (n as usize) <= (now.list.len() + 1).min(MAX_TARGETS)
            }
            (Settings::Turret { .. }, _) | (_, Source::Targets) => false,
            _ => filter_allowed(self, n),
        }
    }

    /// The source of the picker a filter slot opens: a pump's fluids, a turret's targets (never opened from its
    /// filter slot), else the items.
    pub fn filter_source(&self) -> Source {
        match self {
            Settings::Pump { .. } => Source::Fluids,
            Settings::Turret { .. } => Source::Targets,
            _ => Source::Items,
        }
    }

    /// The item of filter slot `n` (from 1), if it has one.
    pub fn filter(&self, n: u32) -> Option<&str> {
        let item = match self {
            Settings::Inserter { now, .. } => now.filters.get((n as usize).checked_sub(1)?)?.as_str(),
            Settings::Splitter { now, .. } => (n == 1).then_some(now.filter.as_str())?,
            Settings::Turret { .. } => return None,
            Settings::Pump { filter, .. } => (n == 1).then_some(filter.as_str())?,
        };
        (!item.is_empty()).then_some(item)
    }

    /// The size the slider has at `x` (right panel pixels), whether or not the pointer is on it, from 1 to the largest
    /// size. None for a splitter, and for an inserter whose override is off.
    pub fn size_at(&self, x: f64) -> Option<u32> {
        match self {
            Settings::Inserter { now, .. } if now.size > 0 => Some(size_at_x(x, now.max)),
            _ => None,
        }
    }
}

/// An inserter's parts: its filter slots and mode (when it has a filter row), its hand size and its slider.
fn inserter_parts(filters: Option<f64>, size: f64, now: &InserterSettings, w: &Widths) -> Vec<(Part, [f64; 4])> {
    let mut out = Vec::new();
    if let Some(top) = filters {
        let middle = top + 10.0;
        out.push((Part::UseFilters, checkbox_rect(middle, w.use_filters)));
        let switch_x = LEFT + w.whitelist + GAP;
        let switch_middle = top + 34.0;
        out.push((Part::Mode, [switch_x, switch_middle - 8.0, SWITCH_W, SWITCH_H]));
        out.push((Part::ModeWord { blacklist: false }, word_rect(LEFT, switch_middle, w.whitelist)));
        out.push((
            Part::ModeWord { blacklist: true },
            word_rect(switch_x + SWITCH_W + GAP, switch_middle, w.blacklist),
        ));
        let count = now.filters.len() as f64;
        for i in 0..now.filters.len() {
            let x = SLOTS_END - SLOT * (count - i as f64);
            out.push((Part::Filter(i as u32 + 1), [x, top + 2.0, SLOT, SLOT]));
        }
    }
    out.push((Part::HandSize, checkbox_rect(size + 14.0, w.hand_size)));
    out.push((Part::Slider, [BAR_X, size + 4.0, BAR_W, WORD_H]));
    out
}

/// A pump's parts: its one filter slot, under the "Select filter" word.
fn pump_parts(top: f64) -> Vec<(Part, [f64; 4])> {
    vec![(Part::Filter(1), [LEFT, top + 27.0, SLOT, SLOT])]
}

/// A turret's parts: its target slots (the listed ones and the empty one after them, ten at most) and its checkbox.
fn turret_parts(top: f64, now: &TurretTargets, w: &Widths) -> Vec<(Part, [f64; 4])> {
    let mut out = Vec::new();
    for n in 1..=(now.list.len() + 1).min(MAX_TARGETS) {
        let x = LEFT + SLOT * (n - 1) as f64;
        out.push((Part::Target(n as u32), [x, top + TARGET_SLOTS_TOP, SLOT, SLOT]));
    }
    out.push((Part::IgnoreUnlisted, checkbox_rect(top + TARGET_BOX_MIDDLE, w.ignore_unlisted)));
    out
}

/// A splitter's parts: each priority's box, switch and side words, and its filter slot.
fn splitter_parts(input: f64, output: f64, w: &Widths) -> Vec<(Part, [f64; 4])> {
    let mut out = Vec::new();
    let side_x = TEXT_X + w.input.max(w.output) + SIDE_GAP;
    let switch_x = side_x + w.left + GAP;
    for (which, top, text_w, offset) in [(Which::Input, input, w.input, 10.0), (Which::Output, output, w.output, 20.0)]
    {
        let middle = top + offset;
        out.push((Part::Priority(which), checkbox_rect(middle, text_w)));
        for (side, dx, width) in THIRD {
            out.push((Part::Switch(which, side), [switch_x + dx, middle - 8.0, width, SWITCH_H]));
        }
        out.push((Part::SideWord(which, Side::Left), word_rect(side_x, middle, w.left)));
        out.push((Part::SideWord(which, Side::Right), word_rect(switch_x + SWITCH_W + GAP, middle, w.right)));
    }
    out.push((Part::Filter(1), [SLOTS_END - SLOT, output, SLOT, SLOT]));
    out
}

/// What a press on a part does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Nothing,
    /// Send this command to the bridge.
    Send(Command),
    /// Open the item picker for filter slot `n` (see `picker`).
    Pick(u32),
    /// Start sliding the hand size: the caller sends the size at the pointer, and again as it changes.
    Slide,
    /// A plain left press on a turret's target slot with an empty hand: the picker opens for it when the button is let go
    /// on the same slot (the caller decides, see `App`).
    PickOnRelease(u32),
}

/// Whether the filters of the window are in use: an inserter's "Use filters" is on, a splitter's filter always is.
fn filters_on(settings: &Settings) -> bool {
    match settings {
        Settings::Inserter { now, .. } => now.use_filters,
        Settings::Splitter { .. } | Settings::Pump { .. } => true,
        Settings::Turret { .. } => false,
    }
}

/// How many filter slots the window has: an inserter's filters, a splitter's one.
fn slot_count(settings: &Settings) -> u32 {
    match settings {
        Settings::Inserter { now, .. } => now.filters.len() as u32,
        Settings::Splitter { .. } | Settings::Pump { .. } => 1,
        Settings::Turret { .. } => 0,
    }
}

/// Whether slot `n` of the window is a filter slot that takes an item now.
fn filter_allowed(settings: &Settings, n: u32) -> bool {
    n != 0 && n <= slot_count(settings) && filters_on(settings)
}

/// The command that sets a priority to `side`. Setting an output priority to none also clears its filter, in the same
/// command.
fn set_side(unit: u64, which: Which, side: Side) -> Command {
    match which {
        Which::Input => Command::SetSplitter { unit, input: Some(side), output: None, filter: None },
        Which::Output if side == Side::None => {
            Command::SetSplitter { unit, input: None, output: Some(side), filter: Some(String::new()) }
        }
        Which::Output => Command::SetSplitter { unit, input: None, output: Some(side), filter: None },
    }
}

/// The command that sets slot `n` of the picker of `source` to `name` (a filter's "" clears it): a turret's target, else a
/// filter. None when the slot can not take it.
pub fn set_chosen(settings: &Settings, source: Source, unit: u64, n: u32, name: &str) -> Option<Command> {
    match (settings, source) {
        (Settings::Turret { now, .. }, Source::Targets) => set_target(now, unit, n, name),
        (_, Source::Targets) => None,
        _ => set_filter(settings, unit, n, name),
    }
}

/// The command that puts `item` ("" clears) in filter slot `n` (from 1) of the open inserter or splitter `unit`. None
/// when nothing changes hands: the filters are off, or there is no such slot. A filter set while the output priority is
/// none also sets that priority to left, in the same command.
pub fn set_filter(settings: &Settings, unit: u64, n: u32, item: &str) -> Option<Command> {
    if !filter_allowed(settings, n) {
        return None;
    }
    match settings {
        Settings::Inserter { now, .. } => {
            let mut list = now.filters.clone();
            list[n as usize - 1] = item.to_string();
            Some(Command::SetInserter { unit, filters: Some(list), blacklist: None, use_filters: None, size: None })
        }
        Settings::Splitter { now, .. } => {
            let output = (!item.is_empty() && now.output == Side::None).then_some(Side::Left);
            Some(Command::SetSplitter { unit, input: None, output, filter: Some(item.to_string()) })
        }
        Settings::Pump { .. } => Some(Command::SetPump { unit, fluid: item.to_string() }),
        Settings::Turret { .. } => None,
    }
}

/// The command that puts `name` in target slot `n` (from 1) of the turret `unit`, whose targets are `now`: it replaces
/// the target there, or appends one to the list when the slot is the first empty one. None when the name is listed in
/// another slot, or the slot is past the first empty one.
pub fn set_target(now: &TurretTargets, unit: u64, n: u32, name: &str) -> Option<Command> {
    let index = (n as usize).checked_sub(1)?;
    if index > now.list.len() || index >= MAX_TARGETS {
        return None;
    }
    if now.list.iter().enumerate().any(|(i, target)| target == name && i != index) {
        return None;
    }
    let mut list = now.list.clone();
    if index == list.len() {
        list.push(name.to_string());
    } else {
        list[index] = name.to_string();
    }
    Some(Command::SetTargets { unit, list: Some(list), ignore: None })
}

/// The command that removes target slot `n` (from 1) of the turret `unit`: the targets after it move up. None when the
/// slot has no target.
pub fn remove_target(now: &TurretTargets, unit: u64, n: u32) -> Option<Command> {
    let index = (n as usize).checked_sub(1)?;
    if index >= now.list.len() {
        return None;
    }
    let mut list = now.list.clone();
    list.remove(index);
    Some(Command::SetTargets { unit, list: Some(list), ignore: None })
}

/// The command that swaps the targets of the slots `a` and `b` (from 1) of the turret `unit`. None unless both slots
/// have a target and they are not the same slot.
pub fn swap_targets(now: &TurretTargets, unit: u64, a: u32, b: u32) -> Option<Command> {
    let (a, b) = ((a as usize).checked_sub(1)?, (b as usize).checked_sub(1)?);
    if a == b || a >= now.list.len() || b >= now.list.len() {
        return None;
    }
    let mut list = now.list.clone();
    list.swap(a, b);
    Some(Command::SetTargets { unit, list: Some(list), ignore: None })
}

/// The command that sets the hand size of the inserter `unit` to `size` (a place on its slider).
pub fn size_command(unit: u64, size: u32) -> Command {
    Command::SetInserter { unit, filters: None, blacklist: None, use_filters: None, size: Some(size) }
}

/// One step of a slide. `sliding` is the size the slide last sent (None when it is not sliding), and `at` the open
/// slider's unit and the size at the pointer (None when no slider is on). Returns the sliding state after the step, and
/// the command to send: the size at the pointer, when it differs from the last one sent.
pub fn slide_step(sliding: Option<u32>, at: Option<(u64, u32)>) -> (Option<u32>, Option<Command>) {
    match (sliding, at) {
        (Some(last), Some((unit, size))) if size != last => (Some(size), Some(size_command(unit, size))),
        (Some(last), Some(_)) => (Some(last), None),
        _ => (None, None),
    }
}

/// The rectangle a frame's outer border goes round, so that the border lies over `rect`: `rect` shrunk by the border's
/// width `edge` on each side. A frame style's outer border is drawn outside the rectangle it is given.
pub fn inside_border(rect: [f64; 4], edge: f64) -> [f64; 4] {
    [rect[0] + edge, rect[1] + edge, rect[2] - 2.0 * edge, rect[3] - 2.0 * edge]
}

/// What a press on `part` does, for the open inserter or splitter `unit`: `button` and the modifiers `with` (see
/// `inventory::Modifiers`) and the item in the hand (`held`). A plain left press is the click; a right press on a filter
/// slot (plain or with Shift) clears it. Nothing else is sent (the table in the brief): a filter's slot is for the
/// filters being on, a word for its priority being on, and no press counts with Ctrl, Alt or Shift (other than a
/// filter's clear).
pub fn press(
    settings: &Settings,
    unit: u64,
    part: Part,
    button: Button,
    with: Modifiers,
    held: Option<&str>,
) -> Action {
    let plain = button == Button::Left && with == Modifiers::None;
    match (settings, part) {
        (_, Part::Filter(n)) => filter_press(settings, unit, n, button, with, held),
        (Settings::Inserter { now, .. }, Part::UseFilters) if plain => {
            let use_filters = Some(!now.use_filters);
            Action::Send(Command::SetInserter { unit, filters: None, blacklist: None, use_filters, size: None })
        }
        (Settings::Inserter { now, .. }, Part::Mode) if plain && now.use_filters => {
            let blacklist = Some(!now.blacklist);
            Action::Send(Command::SetInserter { unit, filters: None, blacklist, use_filters: None, size: None })
        }
        (Settings::Inserter { now, .. }, Part::ModeWord { blacklist }) if plain && now.use_filters => {
            let blacklist = Some(blacklist);
            Action::Send(Command::SetInserter { unit, filters: None, blacklist, use_filters: None, size: None })
        }
        (Settings::Inserter { now, .. }, Part::HandSize) if plain => {
            // On: the largest size; off: 0.
            let size = Some(if now.size > 0 { 0 } else { now.max });
            Action::Send(Command::SetInserter { unit, filters: None, blacklist: None, use_filters: None, size })
        }
        (Settings::Inserter { now, .. }, Part::Slider) if plain && now.size > 0 => Action::Slide,
        (Settings::Splitter { now, .. }, Part::Priority(which)) if plain => {
            // Off (none) turns it on as left; on turns it off as none.
            let side = if side_of(now, which) == Side::None { Side::Left } else { Side::None };
            Action::Send(set_side(unit, which, side))
        }
        (Settings::Splitter { .. }, Part::Switch(which, side)) if plain => Action::Send(set_side(unit, which, side)),
        (Settings::Splitter { now, .. }, Part::SideWord(which, side)) if plain && side_of(now, which) != Side::None => {
            Action::Send(set_side(unit, which, side))
        }
        (Settings::Turret { now, .. }, Part::Target(n)) => target_press(now, unit, n, button, with, held),
        (Settings::Turret { now, .. }, Part::IgnoreUnlisted) if plain => {
            let ignore = Some(!now.ignore);
            Action::Send(Command::SetTargets { unit, list: None, ignore })
        }
        _ => Action::Nothing,
    }
}

/// A press on target slot `n` of a turret: with an item in the hand nothing; a plain left press opens the picker (on
/// the release, see [`Action::PickOnRelease`]); a right press, plain or with Shift, removes the target there.
fn target_press(now: &TurretTargets, unit: u64, n: u32, button: Button, with: Modifiers, held: Option<&str>) -> Action {
    if held.is_some_and(|item| !item.is_empty()) {
        return Action::Nothing;
    }
    match (button, with) {
        (Button::Left, Modifiers::None) => Action::PickOnRelease(n),
        (Button::Right, Modifiers::None | Modifiers::Shift) => {
            remove_target(now, unit, n).map_or(Action::Nothing, Action::Send)
        }
        _ => Action::Nothing,
    }
}

/// A press on filter slot `n`: a right press (plain or with Shift) clears it; a plain left press with an item in the
/// hand sets the item, and with an empty hand opens the picker. Nothing while the filters are off, or for any other
/// press.
fn filter_press(settings: &Settings, unit: u64, n: u32, button: Button, with: Modifiers, held: Option<&str>) -> Action {
    if !filter_allowed(settings, n) {
        return Action::Nothing;
    }
    if button == Button::Right && matches!(with, Modifiers::None | Modifiers::Shift) {
        return set_filter(settings, unit, n, "").map_or(Action::Nothing, Action::Send);
    }
    if button != Button::Left || with != Modifiers::None {
        return Action::Nothing;
    }
    // A pump's filter takes no item from the hand: its slot only opens the picker.
    if matches!(settings, Settings::Pump { .. }) {
        return Action::Pick(n);
    }
    match held.filter(|item| !item.is_empty()) {
        Some(item) => set_filter(settings, unit, n, item).map_or(Action::Nothing, Action::Send),
        None => Action::Pick(n),
    }
}

/// The log line of a settings command: `window: inserter set`, `window: splitter set` or `window: turret set`, with the
/// fields it changes.
/// None for any other command.
pub fn log_line(command: &Command) -> Option<String> {
    match command {
        Command::SetInserter { filters, blacklist, use_filters, size, .. } => {
            let mut fields = Vec::new();
            if let Some(list) = filters {
                fields.push(format!("f=[{}]", list.join(",")));
            }
            if let Some(blacklist) = blacklist {
                fields.push(format!("m={}", if *blacklist { "blacklist" } else { "whitelist" }));
            }
            if let Some(use_filters) = use_filters {
                fields.push(format!("use={}", u8::from(*use_filters)));
            }
            if let Some(size) = size {
                fields.push(format!("st={size}"));
            }
            Some(format!("window: inserter set {}", fields.join(" ")).trim_end().to_string())
        }
        Command::SetSplitter { input, output, filter, .. } => {
            let mut fields = Vec::new();
            if let Some(input) = input {
                fields.push(format!("i={}", input.name()));
            }
            if let Some(output) = output {
                fields.push(format!("o={}", output.name()));
            }
            if let Some(filter) = filter {
                fields.push(format!("f={filter}"));
            }
            Some(format!("window: splitter set {}", fields.join(" ")).trim_end().to_string())
        }
        Command::SetPump { fluid, .. } => Some(format!("window: pump set f={fluid}")),
        Command::SetTargets { list, ignore, .. } => {
            let mut fields = Vec::new();
            if let Some(list) = list {
                fields.push(format!("l=[{}]", list.join(",")));
            }
            if let Some(ignore) = ignore {
                fields.push(format!("ign={}", u8::from(*ignore)));
            }
            Some(format!("window: turret set {}", fields.join(" ")).trim_end().to_string())
        }
        _ => None,
    }
}

/// Asks for the pictures of the looks the settings draw, so that they show at once.
fn prepare(ui: &mut Ui, gui: &GuiDb) {
    let mut looks: Vec<&Look> = Vec::new();
    if let Some(c) = &gui.checkbox {
        looks.extend([&c.normal, &c.hovered, &c.selected, &c.selected_hovered, &c.mark]);
    }
    if let Some(s) = &gui.switch {
        looks.extend([&s.background, &s.hover_background, &s.knob, &s.knob_hovered]);
    }
    if let Some(sl) = &gui.slider {
        looks.extend([&sl.full, &sl.full_disabled, &sl.notch, &sl.knob, &sl.knob_hovered, &sl.knob_disabled]);
        looks.extend(sl.empty.iter().chain(&sl.empty_disabled));
    }
    if let Some(b) = gui.buttons.get("red_slot_button") {
        looks.push(&b.normal);
    }
    if let Some(b) = gui.buttons.get("slot_button") {
        looks.extend([&b.normal, &b.hovered, &b.selected]);
    }
    if let Some(b) = gui.buttons.get("yellow_slot_button") {
        looks.push(&b.disabled);
    }
    if let Some(f) = gui.frames.get("slot_button_deep_frame") {
        looks.push(&f.look);
    }
    if let Some(f) = gui.fields.get("slider_value_textfield") {
        looks.extend([&f.default, &f.disabled]);
    }
    for look in looks {
        ui.prepare(look);
    }
}

/// Draws a settings window's rows (see [`Settings`]) below its dividers: the hand, the filters and their mode, or the
/// priorities and the filter, and the hand size's slider and number. `hovered` is the part the mouse is over, `picking`
/// the filter slot whose picker is open. The hovered part's glow is kept in `glow`, to be drawn last by the caller.
#[allow(clippy::too_many_arguments)]
pub fn draw_settings<'a>(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &'a GuiDb,
    words: &Words,
    settings: &Settings,
    layout: &Layout,
    hovered: Option<Part>,
    picking: Option<u32>,
    out: &mut Vec<UiQuad>,
    glow: &mut Option<(&'a Look, [f64; 4])>,
) {
    prepare(ui, gui);
    let s = layout.scale();
    let mut p = Painter { ui, renderer, gui, layout, out, glow, s, hovered, picking };
    match settings {
        Settings::Inserter { hand, filters, size, now, widths } => {
            p.inserter(words, *hand, *filters, *size, now, widths);
        }
        Settings::Splitter { input, output, now, widths } => {
            p.splitter(words, *input, *output, now, widths);
        }
        Settings::Turret { top, now, .. } => p.turret(words, *top, now),
        Settings::Pump { top, filter, .. } => p.pump(words, *top, filter),
    }
}

/// What the window's drawing needs: the parts' interface, the layout and the glow kept for the end.
struct Painter<'a, 'b> {
    ui: &'b mut Ui,
    renderer: &'b mut Renderer,
    gui: &'a GuiDb,
    layout: &'b Layout,
    out: &'b mut Vec<UiQuad>,
    glow: &'b mut Option<(&'a Look, [f64; 4])>,
    s: f64,
    hovered: Option<Part>,
    picking: Option<u32>,
}

impl<'a> Painter<'a, '_> {
    /// A right panel rectangle in window pixels.
    fn rect(&self, r: [f64; 4]) -> [f64; 4] {
        self.layout.right_at(r[0], r[1], r[2], r[3])
    }

    /// A look over `at` (window pixels); a hovered look's glow is kept for the end.
    fn look(&mut self, look: &'a Look, at: [f64; 4], hovered: bool) {
        self.ui.slot_look(self.out, self.glow, look, at, self.s, hovered);
    }

    /// `text` in `font` from `x` on `middle` (right panel coordinates), in `colour`. Nothing without the font.
    fn text(&mut self, font: Option<&FontStyle>, x: f64, middle: f64, text: &str, colour: [f32; 4]) {
        if let Some(font) = font {
            let at = self.layout.right_point(x, middle);
            inventory::label(self.ui, self.renderer, self.out, font, at, text, colour, self.s);
        }
    }

    /// A checkbox part at `middle` with its text: its box, its mark when `on`, and its text from x 34.
    fn checkbox(&mut self, style: &'a CheckStyle, part: Part, middle: f64, text: &str, on: bool) {
        let hovered = self.hovered == Some(part);
        let at = self.rect([LEFT, middle - 7.0, BOX, BOX]);
        let look = match (on, hovered) {
            (true, true) => &style.selected_hovered,
            (true, false) => &style.selected,
            (false, true) => &style.hovered,
            (false, false) => &style.normal,
        };
        self.look(look, at, hovered);
        if on {
            self.ui.look(self.out, &style.mark, at, self.s);
        }
        let font = self.gui.fonts.get(&style.font);
        self.text(font, TEXT_X, middle, text, WHITE);
    }

    /// A switch on `middle` from x `x`, its knob at `side` (the middle when none), hovered when `hovered`.
    fn switch(&mut self, style: &'a SwitchStyle, x: f64, middle: f64, side: Side, hovered: bool) {
        let at = self.rect([x, middle - 8.0, SWITCH_W, SWITCH_H]);
        let background = if hovered { &style.hover_background } else { &style.background };
        self.ui.look(self.out, background, at, self.s);
        let knob_x = match side {
            Side::Left => KNOB_X[0],
            Side::None => KNOB_X[1],
            Side::Right => KNOB_X[2],
        };
        let knob = self.rect([x + knob_x, middle - 7.0, KNOB, KNOB]);
        let look = if hovered { &style.knob_hovered } else { &style.knob };
        self.look(look, knob, hovered);
    }

    /// A switch's word at `x` on `middle`: in the active font and colour when `active`, else the inactive ones; white at
    /// half opacity when `dim`.
    fn switch_word(&mut self, style: &'a SwitchStyle, x: f64, middle: f64, text: &str, active: bool, dim: bool) {
        let (font, colour) = if active {
            (self.gui.fonts.get(&style.active_font), style.active_colour)
        } else {
            (self.gui.fonts.get(&style.inactive_font), style.inactive_colour)
        };
        let colour = if dim { [1.0, 1.0, 1.0, 0.5] } else { colour };
        self.text(font, x, middle, text, colour);
    }

    /// The hand cell at `top`: its item with its count, else the empty picture, faint. The cell is never hovered.
    fn hand(&mut self, top: f64, hand: &Option<(String, u32)>) {
        let gui = self.gui;
        let at = self.rect([LEFT, top, 40.0, 40.0]);
        if let Some(look) = inventory::character_look(gui, false, false, false) {
            self.ui.look(self.out, look, at, self.s);
        }
        match hand {
            Some((item, count)) => {
                if let Some(layers) = gui.icons.get(item) {
                    self.ui.item_in_slot(self.renderer, self.out, gui, layers, at, self.s, *count);
                }
            }
            None => {
                if let Some(picture) = gui.sprites.get("empty_inserter_hand_slot") {
                    let fitted = inventory::fit(picture, ICON);
                    inventory::centred(self.ui, self.out, &fitted, at, self.s, EMPTY_ALPHA);
                }
            }
        }
    }

    /// The filter slots at `top`, from the right edge: each with its item's picture (faint and at half opacity when the
    /// filters are off), its look (the picker's selected one, else hovered or normal; the disabled look when off), and
    /// the frame over all of them when `frame`.
    fn filter_slots(&mut self, top: f64, filters: &[String], enabled: bool, frame: bool) {
        let gui = self.gui;
        let count = filters.len() as f64;
        if frame
            && !filters.is_empty()
            && let Some(style) = gui.frames.get("slot_button_deep_frame")
        {
            // The frame's outer border lies outside the rectangle it is drawn in, so the rectangle is shrunk by it.
            let edge = style.look.base.as_ref().map_or(0.0, |b| f64::from(b.corner) * f64::from(b.scale) * self.s);
            let rect = self.rect([SLOTS_END - SLOT * count, top + 2.0, SLOT * count, SLOT]);
            self.ui.look(self.out, &style.look, inside_border(rect, edge), self.s);
        }
        for (i, item) in filters.iter().enumerate() {
            let n = i as u32 + 1;
            let part = Part::Filter(n);
            let at = self.rect([SLOTS_END - SLOT * (count - i as f64), top + 2.0, SLOT, SLOT]);
            let hovered = enabled && self.hovered == Some(part);
            let look = if !enabled {
                gui.buttons.get("slot_button").map(|b| &b.disabled)
            } else {
                gui.buttons.get("slot_button").map(|b| {
                    if self.picking == Some(n) {
                        &b.selected
                    } else if hovered {
                        &b.hovered
                    } else {
                        &b.normal
                    }
                })
            };
            if let Some(look) = look {
                self.look(look, at, hovered);
            }
            if let Some(layers) = gui.icons.get(item).filter(|_| !item.is_empty()) {
                let alpha = if enabled { 1.0 } else { 0.5 };
                let icon_at = [at[0] + SLOT_INSET * self.s, at[1] + SLOT_INSET * self.s];
                self.ui.icon(self.out, layers, icon_at, self.s, alpha);
            }
        }
    }

    /// An inserter's rows: the hand, the filters and their mode, and the hand size with its slider and number.
    fn inserter(
        &mut self,
        words: &Words,
        hand: f64,
        filters: Option<f64>,
        size: f64,
        now: &InserterSettings,
        w: &Widths,
    ) {
        let gui = self.gui;
        self.hand(hand, &now.hand);
        if let (Some(top), Some(check), Some(switch)) = (filters, gui.checkbox.as_ref(), gui.switch.as_ref()) {
            self.checkbox(
                check,
                Part::UseFilters,
                top + 10.0,
                words.ui("gui-inserter", "use-filters"),
                now.use_filters,
            );
            let switch_x = LEFT + w.whitelist + GAP;
            let middle = top + 34.0;
            let dim = !now.use_filters;
            let side = if now.blacklist { Side::Right } else { Side::Left };
            self.switch(switch, switch_x, middle, side, self.hovered == Some(Part::Mode));
            let whitelist = words.ui("gui-inserter", "whitelist");
            let blacklist = words.ui("gui-inserter", "blacklist");
            self.switch_word(switch, LEFT, middle, whitelist, !now.blacklist, dim);
            self.switch_word(switch, switch_x + SWITCH_W + GAP, middle, blacklist, now.blacklist, dim);
            self.filter_slots(top, &now.filters, now.use_filters, true);
        }
        if let Some(check) = gui.checkbox.as_ref() {
            let on = now.size > 0;
            self.checkbox(check, Part::HandSize, size + 14.0, words.ui("gui-inserter", "override-stack-size"), on);
        }
        let v = if now.size > 0 { now.size } else { now.max };
        self.slider(size, v, now.max, now.size > 0);
    }

    /// The hand size slider at `top` for the size `v` of `max`, on when the override is: the notches, the bars (the
    /// full one and the empty one's caps and middle), the knob, and the number in its box.
    fn slider(&mut self, top: f64, v: u32, max: u32, on: bool) {
        let gui = self.gui;
        let Some(style) = gui.slider.as_ref() else { return };
        let hovered = self.hovered == Some(Part::Slider);
        for n in 1..=max {
            let x = knob_x(n, max);
            let at = self.rect([x - NOTCH.0 / 2.0, top + 4.0, NOTCH.0, NOTCH.1]);
            self.ui.look(self.out, &style.notch, at, self.s);
        }
        let c = knob_x(v, max);
        let bar_y = top + 12.0;
        let full = if on { &style.full } else { &style.full_disabled };
        let full_w = c - BAR_X;
        if full_w > 0.0 {
            self.ui.look(self.out, full, self.rect([BAR_X, bar_y, full_w, BAR_H]), self.s);
        }
        let empty = if on { &style.empty } else { &style.empty_disabled };
        let end = BAR_X + BAR_W;
        if end - c >= 2.0 * CAP {
            let caps = [
                (&empty[0], [c, bar_y, CAP, BAR_H]),
                (&empty[1], [c + CAP, bar_y, end - c - 2.0 * CAP, BAR_H]),
                (&empty[2], [end - CAP, bar_y, CAP, BAR_H]),
            ];
            for (look, at) in caps {
                let at = self.rect(at);
                self.ui.look(self.out, look, at, self.s);
            }
        }
        let knob = if !on {
            &style.knob_disabled
        } else if hovered {
            &style.knob_hovered
        } else {
            &style.knob
        };
        let at = self.rect([c - KNOB_SIZE.0 / 2.0, top + 7.0, KNOB_SIZE.0, KNOB_SIZE.1]);
        self.look(knob, at, hovered && on);
        self.number(top, v, on);
    }

    /// The number box at `top`: its look (disabled when the override is off), and the size centred in it, in black, or
    /// grey at half opacity when off.
    fn number(&mut self, top: f64, v: u32, on: bool) {
        let gui = self.gui;
        let Some(field) = gui.fields.get("slider_value_textfield") else { return };
        let at = self.rect([NUMBER_X, top, NUMBER.0, NUMBER.1]);
        let look = if on { &field.default } else { &field.disabled };
        self.ui.look(self.out, look, at, self.s);
        let Some(font) = gui.fonts.get(&field.font) else { return };
        let text = v.to_string();
        let colour = if on { BLACK } else { [0.5, 0.5, 0.5, 0.5] };
        let width = f64::from(self.ui.text_width(font, font.size * self.s as f32, &text));
        let centre = self.layout.right_point(NUMBER_X + NUMBER.0 / 2.0, top + NUMBER.1 / 2.0);
        inventory::label(
            self.ui,
            self.renderer,
            self.out,
            font,
            [centre[0] - width / 2.0, centre[1]],
            &text,
            colour,
            self.s,
        );
    }

    /// A splitter's rows: each priority's box, switch and side words, and the filter slot with its "Filter" word.
    fn splitter(&mut self, words: &Words, input: f64, output: f64, now: &SplitterSettings, w: &Widths) {
        let gui = self.gui;
        let Some(check) = gui.checkbox.as_ref() else { return };
        let Some(switch) = gui.switch.as_ref() else { return };
        let side_x = TEXT_X + w.input.max(w.output) + SIDE_GAP;
        let switch_x = side_x + w.left + GAP;
        let rows = [(Which::Input, input, 10.0, "input-priority"), (Which::Output, output, 20.0, "output-priority")];
        for (which, top, offset, key) in rows {
            let middle = top + offset;
            let side = side_of(now, which);
            self.checkbox(check, Part::Priority(which), middle, words.ui("gui-splitter", key), side != Side::None);
            let hovered = matches!(self.hovered, Some(Part::Switch(w2, _)) if w2 == which);
            self.switch(switch, switch_x, middle, side, hovered);
            let left = words.ui("gui-splitter", "left");
            let right = words.ui("gui-splitter", "right");
            self.switch_word(switch, side_x, middle, left, side == Side::Left, false);
            self.switch_word(switch, switch_x + SWITCH_W + GAP, middle, right, side == Side::Right, false);
        }
        self.filter_slots(output, std::slice::from_ref(&now.filter), true, false);
        let font = gui.fonts.get("default");
        self.text(font, FILTER_END - w.filter, output + 20.0, words.ui("gui-inserter", "filter"), WHITE);
    }

    /// A pump's row at `top`: "Select filter" and its slot, with the fluid's icon when it has one.
    fn pump(&mut self, words: &Words, top: f64, filter: &str) {
        let gui = self.gui;
        let font = gui.fonts.get("default");
        self.text(font, LEFT, top + 10.0, words.ui("gui", "select-filter"), WHITE);
        let at = self.rect([LEFT, top + 27.0, SLOT, SLOT]);
        let hovered = self.hovered == Some(Part::Filter(1));
        let look = gui.buttons.get("slot_button").map(|b| {
            if self.picking == Some(1) {
                &b.selected
            } else if hovered {
                &b.hovered
            } else {
                &b.normal
            }
        });
        if let Some(look) = look {
            self.look(look, at, hovered);
        }
        if let Some(layers) = gui.fluid_icons.get(filter).filter(|_| !filter.is_empty()) {
            let icon_at = [at[0] + SLOT_INSET * self.s, at[1] + SLOT_INSET * self.s];
            self.ui.icon(self.out, layers, icon_at, self.s, 1.0);
        }
    }

    /// A turret's rows at `top`: "Target priorities", the frame over ten slots, the targets' slots with their entities'
    /// icons (the listed ones and the empty one after them), and the "Ignore unlisted targets" checkbox.
    fn turret(&mut self, words: &Words, top: f64, now: &TurretTargets) {
        let gui = self.gui;
        let font = gui.fonts.get("default-semibold");
        self.text(font, LEFT, top + 10.0, words.ui("gui-turret", "priority-list"), WHITE);
        if let Some(style) = gui.frames.get("slot_button_deep_frame") {
            // The frame's outer border lies outside the rectangle it is drawn in, so the rectangle is shrunk by it.
            let edge = style.look.base.as_ref().map_or(0.0, |b| f64::from(b.corner) * f64::from(b.scale) * self.s);
            let rect = self.rect([LEFT, top + TARGET_SLOTS_TOP, TARGET_FRAME_W, SLOT]);
            self.ui.look(self.out, &style.look, inside_border(rect, edge), self.s);
        }
        let slot_looks = gui.buttons.get("slot_button");
        for n in 1..=(now.list.len() + 1).min(MAX_TARGETS) {
            let n = n as u32;
            let at = self.rect([LEFT + SLOT * (n - 1) as f64, top + TARGET_SLOTS_TOP, SLOT, SLOT]);
            let hovered = self.hovered == Some(Part::Target(n));
            let look = slot_looks.map(|b| {
                if self.picking == Some(n) {
                    &b.selected
                } else if hovered {
                    &b.hovered
                } else {
                    &b.normal
                }
            });
            if let Some(look) = look {
                self.look(look, at, hovered);
            }
            let target = now.list.get(n as usize - 1).filter(|name| !name.is_empty());
            if let Some(layers) = target.and_then(|name| gui.target_icons.get(name)) {
                let icon_at = [at[0] + SLOT_INSET * self.s, at[1] + SLOT_INSET * self.s];
                self.ui.icon(self.out, layers, icon_at, self.s, 1.0);
            }
        }
        if let Some(check) = gui.checkbox.as_ref() {
            let text = words.ui("gui-turret", "priority-ignore-unlisted");
            self.checkbox(check, Part::IgnoreUnlisted, top + TARGET_BOX_MIDDLE, text, now.ignore);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inserter(filters: usize, use_filters: bool, blacklist: bool, size: u32, max: u32) -> InserterSettings {
        InserterSettings { hand: None, filters: vec![String::new(); filters], use_filters, blacklist, size, max }
    }

    fn splitter(input: Side, output: Side, filter: &str) -> SplitterSettings {
        SplitterSettings { input, output, filter: filter.into() }
    }

    fn widths() -> Widths {
        Widths { use_filters: 60.0, whitelist: 57.0, blacklist: 57.0, hand_size: 80.0, ..Default::default() }
    }

    fn inserter_rows(now: InserterSettings, w: Widths) -> Settings {
        Settings::Inserter { hand: 196.0, filters: Some(256.0), size: 320.0, now, widths: w }
    }

    /// The rectangle of `part` in the window's parts, if it has it.
    fn part_rect(settings: &Settings, part: Part) -> Option<[f64; 4]> {
        settings.parts().into_iter().find(|(p, _)| *p == part).map(|(_, r)| r)
    }

    /// The part whose rectangle has `point`, if any.
    fn hit_at(settings: &Settings, point: [f64; 2]) -> Option<Part> {
        settings.parts().into_iter().find(|(_, r)| crate::inventory::inside(*r, (point[0], point[1]))).map(|(p, _)| p)
    }

    fn rect_of(settings: &Settings, part: Part) -> [f64; 4] {
        part_rect(settings, part).unwrap_or_else(|| panic!("no part {part:?}"))
    }

    #[test]
    fn the_inserter_s_filter_row_has_its_parts_where_the_game_has_them() {
        let s = inserter_rows(inserter(5, true, false, 0, 3), widths());
        assert_eq!(rect_of(&s, Part::UseFilters), [12.0, 256.0, 82.0, 20.0]);
        assert_eq!(rect_of(&s, Part::Mode), [73.0, 282.0, 32.0, 16.0]);
        assert_eq!(rect_of(&s, Part::ModeWord { blacklist: false }), [12.0, 280.0, 57.0, 20.0]);
        assert_eq!(rect_of(&s, Part::ModeWord { blacklist: true }), [109.0, 280.0, 57.0, 20.0]);
        assert_eq!(rect_of(&s, Part::Filter(1)), [212.0, 258.0, 40.0, 40.0]);
        assert_eq!(rect_of(&s, Part::Filter(5)), [372.0, 258.0, 40.0, 40.0]);
        assert_eq!(rect_of(&s, Part::Slider), [164.0, 324.0, 160.0, 20.0]);
        assert_eq!(rect_of(&s, Part::HandSize), [12.0, 324.0, 102.0, 20.0]);
    }

    #[test]
    fn a_splitter_has_its_priorities_switches_words_and_filter_where_the_game_has_them() {
        let w = Widths { input: 74.0, output: 85.0, left: 24.0, right: 30.0, filter: 30.0, ..Default::default() };
        let s =
            Settings::Splitter { input: 196.0, output: 236.0, now: splitter(Side::Left, Side::None, ""), widths: w };
        assert_eq!(rect_of(&s, Part::Switch(Which::Input, Side::Left)), [163.0, 198.0, 11.0, 16.0]);
        assert_eq!(rect_of(&s, Part::Switch(Which::Input, Side::None)), [174.0, 198.0, 10.0, 16.0]);
        assert_eq!(rect_of(&s, Part::Switch(Which::Output, Side::Right)), [184.0, 248.0, 11.0, 16.0]);
        assert_eq!(rect_of(&s, Part::Filter(1)), [372.0, 236.0, 40.0, 40.0]);
        assert_eq!(rect_of(&s, Part::Priority(Which::Input)), [12.0, 196.0, 96.0, 20.0]);
        assert_eq!(rect_of(&s, Part::Priority(Which::Output)), [12.0, 246.0, 107.0, 20.0]);
        assert_eq!(rect_of(&s, Part::SideWord(Which::Input, Side::Left)), [135.0, 196.0, 24.0, 20.0]);
        assert_eq!(rect_of(&s, Part::SideWord(Which::Output, Side::Right)), [199.0, 246.0, 30.0, 20.0]);
    }

    #[test]
    fn the_filter_and_mode_parts_are_absent_without_a_filter_row() {
        let s = Settings::Inserter {
            hand: 196.0,
            filters: None,
            size: 256.0,
            now: inserter(0, false, false, 0, 1),
            widths: widths(),
        };
        assert_eq!(part_rect(&s, Part::Mode), None);
        assert_eq!(part_rect(&s, Part::Filter(1)), None);
        assert!(part_rect(&s, Part::HandSize).is_some());
    }

    #[test]
    fn the_size_is_read_from_the_slider_s_x_and_kept_within_its_range() {
        let on = inserter_rows(inserter(0, false, false, 2, 3), widths());
        assert_eq!(on.size_at(100.0), Some(1));
        assert_eq!(on.size_at(244.0), Some(2));
        assert_eq!(on.size_at(300.0), Some(3));
        assert_eq!(on.size_at(400.0), Some(3));
        let one = inserter_rows(inserter(0, false, false, 1, 1), widths());
        assert_eq!(one.size_at(300.0), Some(1), "one size: always 1");
        let off = inserter_rows(inserter(0, false, false, 0, 3), widths());
        assert_eq!(off.size_at(300.0), None, "override off: none");
        let spl = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::None, ""),
            widths: widths(),
        };
        assert_eq!(spl.size_at(300.0), None, "a splitter has no slider");
    }

    #[test]
    fn a_slide_sends_the_size_at_the_pointer_when_it_changes_and_ends_with_no_slider() {
        // Not sliding: nothing.
        assert_eq!(slide_step(None, Some((4, 2))), (None, None));
        // Sliding, the size changed: sent, and kept as the last one.
        assert_eq!(slide_step(Some(2), Some((4, 3))), (Some(3), Some(size_command(4, 3))));
        // The same size: nothing sent, still sliding.
        assert_eq!(slide_step(Some(3), Some((4, 3))), (Some(3), None));
        // No slider on (the window shut, or its override off): the slide ends.
        assert_eq!(slide_step(Some(3), None), (None, None));
        assert_eq!(
            size_command(4, 3),
            Command::SetInserter { unit: 4, filters: None, blacklist: None, use_filters: None, size: Some(3) }
        );
    }

    #[test]
    fn a_frame_s_border_lies_over_the_rectangle_it_is_given() {
        // The outer border of 4 is drawn outside: the rectangle given is the border's outer edge.
        assert_eq!(inside_border([292.0, 258.0, 120.0, 40.0], 4.0), [296.0, 262.0, 112.0, 32.0]);
        assert_eq!(inside_border([292.0, 258.0, 120.0, 40.0], 0.0), [292.0, 258.0, 120.0, 40.0]);
    }

    #[test]
    fn the_part_at_a_point_is_found_and_the_filter_of_a_slot_is_its_item() {
        let mut now = inserter(2, true, false, 0, 1);
        now.filters[1] = "iron-plate".into();
        let s = inserter_rows(now, widths());
        assert_eq!(hit_at(&s, [20.0, 260.0]), Some(Part::UseFilters));
        assert_eq!(hit_at(&s, [400.0, 330.0]), None, "nothing there");
        assert_eq!(s.filter(1), None);
        assert_eq!(s.filter(2), Some("iron-plate"));
        assert_eq!(s.filter(3), None, "no such slot");
        assert_eq!(s.filter(0), None);
    }

    #[test]
    fn a_use_filters_click_sends_the_other_way_round_and_nothing_else() {
        let s = inserter_rows(inserter(5, false, false, 0, 1), widths());
        let sent = press(&s, 7, Part::UseFilters, Button::Left, Modifiers::None, None);
        assert_eq!(
            sent,
            Action::Send(Command::SetInserter {
                unit: 7,
                filters: None,
                blacklist: None,
                use_filters: Some(true),
                size: None
            })
        );
        assert_eq!(
            press(&s, 7, Part::UseFilters, Button::Left, Modifiers::Ctrl, None),
            Action::Nothing,
            "Ctrl: nothing"
        );
    }

    #[test]
    fn the_mode_switch_and_words_send_the_mode_only_while_the_filters_are_on() {
        let on = inserter_rows(inserter(5, true, false, 0, 1), widths());
        let flip =
            Command::SetInserter { unit: 7, filters: None, blacklist: Some(true), use_filters: None, size: None };
        assert_eq!(press(&on, 7, Part::Mode, Button::Left, Modifiers::None, None), Action::Send(flip.clone()));
        let blacklist = Part::ModeWord { blacklist: true };
        assert_eq!(press(&on, 7, blacklist, Button::Left, Modifiers::None, None), Action::Send(flip));
        let whitelist = Part::ModeWord { blacklist: false };
        let to_white =
            Command::SetInserter { unit: 7, filters: None, blacklist: Some(false), use_filters: None, size: None };
        assert_eq!(press(&on, 7, whitelist, Button::Left, Modifiers::None, None), Action::Send(to_white));
        let off = inserter_rows(inserter(5, false, true, 0, 1), widths());
        assert_eq!(press(&off, 7, Part::Mode, Button::Left, Modifiers::None, None), Action::Nothing, "filters off");
        assert_eq!(press(&off, 7, whitelist, Button::Left, Modifiers::None, None), Action::Nothing, "filters off");
    }

    #[test]
    fn the_hand_size_box_turns_the_override_on_at_the_maximum_and_off_at_zero() {
        let off = inserter_rows(inserter(0, false, false, 0, 3), widths());
        let on_cmd = Command::SetInserter { unit: 4, filters: None, blacklist: None, use_filters: None, size: Some(3) };
        assert_eq!(press(&off, 4, Part::HandSize, Button::Left, Modifiers::None, None), Action::Send(on_cmd));
        let on = inserter_rows(inserter(0, false, false, 2, 3), widths());
        let off_cmd =
            Command::SetInserter { unit: 4, filters: None, blacklist: None, use_filters: None, size: Some(0) };
        assert_eq!(press(&on, 4, Part::HandSize, Button::Left, Modifiers::None, None), Action::Send(off_cmd));
    }

    #[test]
    fn the_slider_slides_only_while_the_override_is_on() {
        let on = inserter_rows(inserter(0, false, false, 2, 3), widths());
        assert_eq!(press(&on, 4, Part::Slider, Button::Left, Modifiers::None, None), Action::Slide);
        let off = inserter_rows(inserter(0, false, false, 0, 3), widths());
        assert_eq!(press(&off, 4, Part::Slider, Button::Left, Modifiers::None, None), Action::Nothing);
    }

    #[test]
    fn a_priority_box_turns_on_as_left_and_off_as_none_and_clears_the_output_filter_with_none() {
        let s = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::Right, ""),
            widths: widths(),
        };
        let input_on = Command::SetSplitter { unit: 5, input: Some(Side::Left), output: None, filter: None };
        assert_eq!(
            press(&s, 5, Part::Priority(Which::Input), Button::Left, Modifiers::None, None),
            Action::Send(input_on)
        );
        let output_off =
            Command::SetSplitter { unit: 5, input: None, output: Some(Side::None), filter: Some(String::new()) };
        assert_eq!(
            press(&s, 5, Part::Priority(Which::Output), Button::Left, Modifiers::None, None),
            Action::Send(output_off)
        );
        let on = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::Left, Side::Left, ""),
            widths: widths(),
        };
        let input_off = Command::SetSplitter { unit: 5, input: Some(Side::None), output: None, filter: None };
        assert_eq!(
            press(&on, 5, Part::Priority(Which::Input), Button::Left, Modifiers::None, None),
            Action::Send(input_off)
        );
    }

    #[test]
    fn a_switch_part_sends_its_side_even_when_the_priority_is_none() {
        let s = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::None, ""),
            widths: widths(),
        };
        let right = Command::SetSplitter { unit: 5, input: Some(Side::Right), output: None, filter: None };
        assert_eq!(
            press(&s, 5, Part::Switch(Which::Input, Side::Right), Button::Left, Modifiers::None, None),
            Action::Send(right)
        );
        let middle =
            Command::SetSplitter { unit: 5, input: None, output: Some(Side::None), filter: Some(String::new()) };
        assert_eq!(
            press(&s, 5, Part::Switch(Which::Output, Side::None), Button::Left, Modifiers::None, None),
            Action::Send(middle)
        );
    }

    #[test]
    fn a_side_word_sends_its_side_only_while_the_priority_is_not_none() {
        let none = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::None, ""),
            widths: widths(),
        };
        let word = Part::SideWord(Which::Input, Side::Right);
        assert_eq!(press(&none, 5, word, Button::Left, Modifiers::None, None), Action::Nothing);
        let on = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::Left, Side::None, ""),
            widths: widths(),
        };
        let sent = Command::SetSplitter { unit: 5, input: Some(Side::Right), output: None, filter: None };
        assert_eq!(press(&on, 5, word, Button::Left, Modifiers::None, None), Action::Send(sent));
        assert_eq!(press(&on, 5, word, Button::Left, Modifiers::Ctrl, None), Action::Nothing, "Ctrl: nothing");
    }

    #[test]
    fn a_filter_set_with_an_item_in_the_hand_and_picked_with_an_empty_hand() {
        let s = inserter_rows(inserter(5, true, false, 0, 1), widths());
        let set = Command::SetInserter {
            unit: 3,
            filters: Some(vec![String::new(), String::new(), "iron-plate".into(), String::new(), String::new()]),
            blacklist: None,
            use_filters: None,
            size: None,
        };
        assert_eq!(press(&s, 3, Part::Filter(3), Button::Left, Modifiers::None, Some("iron-plate")), Action::Send(set));
        assert_eq!(press(&s, 3, Part::Filter(3), Button::Left, Modifiers::None, None), Action::Pick(3));
        assert_eq!(
            press(&s, 3, Part::Filter(3), Button::Left, Modifiers::Shift, None),
            Action::Nothing,
            "Shift: nothing"
        );
    }

    #[test]
    fn a_right_press_on_a_filter_clears_it_plain_or_with_shift_and_not_with_ctrl() {
        let mut now = inserter(2, true, false, 0, 1);
        now.filters[0] = "gear".into();
        let s = inserter_rows(now, widths());
        let cleared = Command::SetInserter {
            unit: 3,
            filters: Some(vec![String::new(), String::new()]),
            blacklist: None,
            use_filters: None,
            size: None,
        };
        assert_eq!(press(&s, 3, Part::Filter(1), Button::Right, Modifiers::None, None), Action::Send(cleared.clone()));
        assert_eq!(press(&s, 3, Part::Filter(1), Button::Right, Modifiers::Shift, None), Action::Send(cleared));
        assert_eq!(press(&s, 3, Part::Filter(1), Button::Right, Modifiers::Ctrl, None), Action::Nothing);
    }

    #[test]
    fn no_filter_is_touched_while_the_filters_are_off() {
        let s = inserter_rows(inserter(2, false, false, 0, 1), widths());
        assert_eq!(press(&s, 3, Part::Filter(1), Button::Left, Modifiers::None, Some("gear")), Action::Nothing);
        assert_eq!(press(&s, 3, Part::Filter(1), Button::Right, Modifiers::None, None), Action::Nothing);
        assert_eq!(set_filter(&s, 3, 1, "gear"), None);
    }

    #[test]
    fn a_splitter_s_filter_set_while_its_output_is_none_also_sets_the_output_to_left() {
        let s = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::None, ""),
            widths: widths(),
        };
        let set = Command::SetSplitter { unit: 2, input: None, output: Some(Side::Left), filter: Some("gear".into()) };
        assert_eq!(press(&s, 2, Part::Filter(1), Button::Left, Modifiers::None, Some("gear")), Action::Send(set));
        let kept = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::Right, ""),
            widths: widths(),
        };
        let only = Command::SetSplitter { unit: 2, input: None, output: None, filter: Some("gear".into()) };
        assert_eq!(set_filter(&kept, 2, 1, "gear"), Some(only));
        let cleared = Command::SetSplitter { unit: 2, input: None, output: None, filter: Some(String::new()) };
        assert_eq!(set_filter(&s, 2, 1, ""), Some(cleared), "clearing leaves the priority");
    }

    #[test]
    fn a_splitter_s_filter_is_its_one_slot() {
        let s = Settings::Splitter {
            input: 196.0,
            output: 236.0,
            now: splitter(Side::None, Side::Left, "gear"),
            widths: widths(),
        };
        assert_eq!(s.filter(1), Some("gear"));
        assert_eq!(s.filter(2), None);
        assert_eq!(set_filter(&s, 2, 2, "gear"), None, "no second slot");
    }

    fn targets(list: &[&str], ignore: bool) -> TurretTargets {
        TurretTargets { list: list.iter().map(|s| s.to_string()).collect(), ignore }
    }

    #[test]
    fn a_turret_has_a_slot_per_target_and_one_empty_one_and_its_checkbox() {
        let w = Widths { ignore_unlisted: 100.0, ..Default::default() };
        let s = Settings::Turret { top: 196.0, now: targets(&["small-biter", "medium-biter"], true), widths: w };
        assert_eq!(rect_of(&s, Part::Target(1)), [12.0, 224.0, 40.0, 40.0]);
        assert_eq!(rect_of(&s, Part::Target(3)), [92.0, 224.0, 40.0, 40.0], "the empty slot after the two");
        assert_eq!(part_rect(&s, Part::Target(4)), None, "no slot past the empty one");
        assert_eq!(rect_of(&s, Part::IgnoreUnlisted), [12.0, 273.0, 122.0, 20.0]);
        let full = Settings::Turret {
            top: 196.0,
            now: TurretTargets { list: vec!["a".into(); 10], ignore: false },
            widths: w,
        };
        assert_eq!(part_rect(&full, Part::Target(11)), None, "ten at most");
        assert_eq!(full.target(10), Some("a"));
        assert_eq!(s.target(2), Some("medium-biter"));
        assert_eq!(s.target(3), None, "the empty slot has no target");
    }

    #[test]
    fn a_turret_s_targets_are_set_removed_and_swapped_by_their_slots() {
        let now = targets(&["a", "b"], false);
        let appended =
            Command::SetTargets { unit: 2, list: Some(vec!["a".into(), "b".into(), "c".into()]), ignore: None };
        assert_eq!(set_target(&now, 2, 3, "c"), Some(appended));
        assert_eq!(
            set_target(&now, 2, 1, "c"),
            Some(Command::SetTargets { unit: 2, list: Some(vec!["c".into(), "b".into()]), ignore: None })
        );
        assert_eq!(set_target(&now, 2, 2, "a"), None, "listed in another slot");
        assert_eq!(set_target(&now, 2, 4, "c"), None, "past the first empty slot");
        assert_eq!(
            remove_target(&now, 2, 1),
            Some(Command::SetTargets { unit: 2, list: Some(vec!["b".into()]), ignore: None })
        );
        assert_eq!(remove_target(&now, 2, 3), None, "an empty slot");
        assert_eq!(
            swap_targets(&now, 2, 1, 2),
            Some(Command::SetTargets { unit: 2, list: Some(vec!["b".into(), "a".into()]), ignore: None })
        );
        assert_eq!(swap_targets(&now, 2, 1, 3), None, "only two listed targets swap");
        assert_eq!(swap_targets(&now, 2, 2, 2), None, "the same slot");
        assert_eq!(
            log_line(&Command::SetTargets { unit: 1, list: Some(vec!["a".into(), "b".into()]), ignore: Some(true) })
                .as_deref(),
            Some("window: turret set l=[a,b] ign=1")
        );
    }

    #[test]
    fn a_turret_press_picks_on_the_release_removes_on_a_right_press_and_sends_its_checkbox() {
        let now = targets(&["a", "b"], false);
        let s = Settings::Turret { top: 196.0, now: now.clone(), widths: widths() };
        assert_eq!(press(&s, 4, Part::Target(3), Button::Left, Modifiers::None, None), Action::PickOnRelease(3));
        assert_eq!(
            press(&s, 4, Part::Target(1), Button::Left, Modifiers::None, Some("gear")),
            Action::Nothing,
            "a hand item"
        );
        let removed = Command::SetTargets { unit: 4, list: Some(vec!["b".into()]), ignore: None };
        assert_eq!(press(&s, 4, Part::Target(1), Button::Right, Modifiers::None, None), Action::Send(removed.clone()));
        assert_eq!(press(&s, 4, Part::Target(1), Button::Right, Modifiers::Shift, None), Action::Send(removed));
        assert_eq!(press(&s, 4, Part::Target(3), Button::Right, Modifiers::None, None), Action::Nothing, "no target");
        assert_eq!(press(&s, 4, Part::Target(1), Button::Middle, Modifiers::None, None), Action::Nothing);
        assert_eq!(press(&s, 4, Part::Target(1), Button::Left, Modifiers::Ctrl, None), Action::Nothing);
        let ignore = Command::SetTargets { unit: 4, list: None, ignore: Some(true) };
        assert_eq!(press(&s, 4, Part::IgnoreUnlisted, Button::Left, Modifiers::None, None), Action::Send(ignore));
        assert_eq!(s.chosen(Source::Targets, 2), Some("b"));
        assert_eq!(s.taken(Source::Targets, 2), vec!["a".to_string()]);
        assert!(s.can_pick(Source::Targets, 3) && !s.can_pick(Source::Targets, 4));
    }

    #[test]
    fn a_pump_s_filter_is_its_one_slot_and_sends_its_fluid_or_none() {
        let s = Settings::Pump { top: 196.0, filter: "water".into(), widths: widths() };
        assert_eq!(s.filter(1), Some("water"));
        assert_eq!(s.filter(2), None);
        assert_eq!(s.chosen(Source::Fluids, 1), Some("water"));
        assert_eq!(s.filter_source(), Source::Fluids);
        let set = Command::SetPump { unit: 6, fluid: "steam".into() };
        assert_eq!(
            press(&s, 6, Part::Filter(1), Button::Left, Modifiers::None, Some("gear")),
            Action::Pick(1),
            "no item sent"
        );
        assert_eq!(press(&s, 6, Part::Filter(1), Button::Left, Modifiers::None, None), Action::Pick(1));
        assert_eq!(press(&s, 6, Part::Filter(1), Button::Left, Modifiers::Shift, None), Action::Nothing);
        let cleared = Command::SetPump { unit: 6, fluid: String::new() };
        assert_eq!(press(&s, 6, Part::Filter(1), Button::Right, Modifiers::None, None), Action::Send(cleared.clone()));
        assert_eq!(press(&s, 6, Part::Filter(1), Button::Right, Modifiers::Shift, None), Action::Send(cleared));
        assert_eq!(set_filter(&s, 6, 1, "steam"), Some(set));
        assert_eq!(set_filter(&s, 6, 2, "steam"), None, "one slot");
        assert!(s.can_pick(Source::Fluids, 1) && !s.can_pick(Source::Targets, 1));
        assert_eq!(
            log_line(&Command::SetPump { unit: 1, fluid: "water".into() }).as_deref(),
            Some("window: pump set f=water")
        );
        let rect = s.parts().into_iter().find(|(p, _)| *p == Part::Filter(1)).map(|(_, r)| r);
        assert_eq!(rect, Some([12.0, 223.0, 40.0, 40.0]));
    }

    #[test]
    fn the_log_line_says_the_window_and_the_changed_fields() {
        let inserter =
            Command::SetInserter { unit: 1, filters: None, blacklist: None, use_filters: Some(true), size: Some(2) };
        assert_eq!(log_line(&inserter).as_deref(), Some("window: inserter set use=1 st=2"));
        let splitter =
            Command::SetSplitter { unit: 1, input: Some(Side::Left), output: None, filter: Some(String::new()) };
        assert_eq!(log_line(&splitter).as_deref(), Some("window: splitter set i=left f="));
        assert_eq!(log_line(&Command::CloseScreen), None);
    }

    #[test]
    fn the_size_at_a_slider_position_and_the_knob_s_middle_agree() {
        assert_eq!(knob_x(1, 3), 170.0);
        assert_eq!(knob_x(3, 3), 318.0);
        assert_eq!(knob_x(2, 3), 244.0);
        assert_eq!(knob_x(1, 1), 170.0, "one size: the bar's start");
        assert_eq!(size_at_x(knob_x(2, 3), 3), 2, "a knob's own middle is its size");
    }
}
