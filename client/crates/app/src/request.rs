//! "Set request": the picker of a vehicle's logistic slot, with a taller bottom. Its picker (the same tabs, cells and
//! wheel) lists the items; the bottom holds a minimum and a maximum number, a double slider between them and a green
//! button that confirms. The state, the rules and the geometry are pure and tested with the game's measures; the
//! picker draws its own part (`picker::Window`), and the bottom is drawn here with the styles the gui has.
//! Measures are interface pixels from the window's top left unless said.

use std::time::{Duration, Instant};

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::{Command, ItemId, QualityInfo, Request};
use unleashed_render::{Renderer, UiQuad};

use crate::chooser;
use crate::crafting::{self, Panel, Shape};
use crate::inventory::{self, Modifiers};
use crate::picker::{self, Items, Source};
use crate::quality_bar::{self, Bar, Spec};
use crate::quickbar::Button;
use crate::text_field::{Allowed, Count, TextField};
use crate::ui::{BLACK, Ui};

/// The extra height under the picker's grid, for the bottom part (the window is `H0 + 64` high). With a quality bar the
/// window is `EXTRA` plus the bar's height taller (see [`extra`]).
pub const EXTRA: f64 = 64.0;
/// The height under the picker's grid: `EXTRA`, plus the quality bar's height with a bar.
pub fn extra(bar: bool) -> f64 {
    if bar { EXTRA + quality_bar::HEIGHT } else { EXTRA }
}
/// The bottom frame: x 12, width 424, height 52, below the picker's height `H0`.
const FRAME_X: f64 = 12.0;
const FRAME_W: f64 = 424.0;
const FRAME_H: f64 = 52.0;
/// The middle of the bottom row, below `H0`.
const ROW_MIDDLE: f64 = 26.0;
/// The number fields: 80 by 28, the minimum at x 24, the maximum at x 308, their top 12 below `H0`.
const FIELD_W: f64 = 80.0;
const FIELD_H: f64 = 28.0;
const FIELD_TOP: f64 = 12.0;
const MIN_X: f64 = 24.0;
const MAX_X: f64 = 308.0;
/// The green button: x 396, 28 square, its top 12 below `H0`.
const GREEN_X: f64 = 396.0;
const GREEN: f64 = 28.0;
/// The slider's track runs from x 112 to 300; the low handle's left edge is at `112 + step * p`, the high one's at
/// `132 + step * p`. Each handle is 20 wide and 12 high, its middle `SLIDER_DROP` below the row's middle.
const TRACK_LEFT: f64 = 112.0;
const TRACK_RIGHT: f64 = 300.0;
const TRACK_H: f64 = 12.0;
const LOW_LEFT: f64 = 112.0;
const HIGH_LEFT: f64 = 132.0;
const HANDLE_W: f64 = 20.0;
const HANDLE_H: f64 = 12.0;
/// The slider's bars, handles and empty line sit this far below the row's middle (interface pixels).
const SLIDER_DROP: f64 = 3.5;
/// The empty bar's line is 4 high, and its end caps 4 wide.
const LINE_H: f64 = 4.0;
const CAP_W: f64 = 4.0;
/// A mark is 2 wide and 8 high, from 10 above the row's middle to 2 above it.
const MARK_W: f64 = 2.0;
const MARK_H: f64 = 8.0;
const MARK_TOP: f64 = 10.0;
/// The positions run 0 to 11 (`SLIDER_STEPS` steps of `TRACK_SPAN / SLIDER_STEPS` each).
const SLIDER_STEPS: f64 = 11.0;
const TRACK_SPAN: f64 = 148.0;
/// The most stacks a number is drawn at (position 10); position 11 is "none" for a maximum.
const CAP: u32 = 10;
const NONE: u32 = 11;
/// The twelve marks above the track: the first at x 122, then 15.3 apart.
const MARKS: u32 = 12;
const MARK_FIRST: f64 = 122.0;
const MARK_GAP: f64 = 15.3;
/// A second click on the item within this time confirms.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// The most digits a number field takes.
const MAX_DIGITS: usize = 9;
/// The text of "no maximum".
const NONE_TEXT: &str = "inf.";

/// The slider's step, in interface pixels.
pub fn step() -> f64 {
    TRACK_SPAN / SLIDER_STEPS
}

/// The left edge of a handle at position `p`: the low handle's from x 112, the high handle's from x 132.
pub fn handle_left(low: bool, p: u32) -> f64 {
    let base = if low { LOW_LEFT } else { HIGH_LEFT };
    base + step() * f64::from(p)
}

/// The middle of a handle at position `p`, in interface pixels (a handle is 20 wide).
pub fn handle_centre(low: bool, p: u32) -> f64 {
    handle_left(low, p) + HANDLE_W / 2.0
}

/// The position a number is drawn at: `min(10, floor(n / stack))`.
pub fn position_of(n: u32, stack: u32) -> u32 {
    (n / stack.max(1)).min(CAP)
}

/// The position of a maximum: 11 for none, else its number's position.
pub fn max_position(max: Option<u32>, stack: u32) -> u32 {
    max.map_or(NONE, |n| position_of(n, stack))
}

/// The minimum at position `p`: `p` stacks, up to ten.
pub fn min_of(p: u32, stack: u32) -> u32 {
    p.min(CAP).saturating_mul(stack)
}

/// The maximum at position `p`: `p` stacks, and none at 11.
pub fn max_of(p: u32, stack: u32) -> Option<u32> {
    (p < NONE).then(|| p.saturating_mul(stack))
}

/// The position a dragged handle is at, when the mouse is at `mouse` and the handle was pressed `grab` into it: the
/// handle's left edge is `mouse - grab`, and its position is `floor((edge - left edge at 0) / step + 1e-6)`, kept
/// between 0 and 11.
pub fn dragged(mouse: f64, grab: f64, low: bool) -> u32 {
    let base = if low { LOW_LEFT } else { HIGH_LEFT };
    let p = ((mouse - grab - base) / step() + 1e-6).floor();
    p.clamp(0.0, f64::from(NONE)) as u32
}

/// A number field's text as a number: digits, and an empty field counts as 0.
pub fn number(text: &str) -> u32 {
    text.parse().unwrap_or(0)
}

/// A maximum field's text as a maximum: "inf." is none, else its number.
pub fn max_value(text: &str) -> Option<u32> {
    if text == NONE_TEXT { None } else { Some(number(text)) }
}

/// A request's spec: its quality and comparator, any quality for `""`.
pub fn request_spec(r: &Request) -> Spec {
    Spec::from_wire(Some(&(r.quality.clone(), r.comparator.clone())))
}

/// The slot of the section (other than `slot`) that already asks for `item` in a quality `spec` also takes, if one does.
/// Without a bar the pick is normal with "=", so it conflicts with normal and any quality, not with another quality.
pub fn conflict_slot(
    requests: &[Request],
    item: &str,
    slot: u32,
    spec: &Spec,
    qualities: &[QualityInfo],
) -> Option<u32> {
    requests
        .iter()
        .find(|r| r.item == item && r.slot != slot && quality_bar::overlap(spec, &request_spec(r), qualities))
        .map(|r| r.slot)
}

/// The names "Set request" draws red for the section's other slots: without a bar, every other slot's item; with one,
/// the items whose requests the bar's state also takes, without the chosen one (which stays orange).
pub fn red_items(
    requests: &[Request],
    slot: u32,
    chosen: Option<&str>,
    bar: Option<&Bar>,
    qualities: &[QualityInfo],
) -> Vec<String> {
    requests
        .iter()
        .filter(|r| r.slot != slot)
        .filter(|r| match bar {
            None => true,
            Some(bar) => {
                chosen != Some(r.item.as_str()) && quality_bar::overlap(&bar.spec, &request_spec(r), qualities)
            }
        })
        .map(|r| r.item.clone())
        .collect()
}

/// Whether the click on `name` is the second one of a double click: the last choice was the same name less than 0.4 s
/// before.
pub fn is_double(last: Option<(&str, Instant)>, name: &str, now: Instant) -> bool {
    last.is_some_and(|(n, at)| n == name && now.saturating_duration_since(at) < DOUBLE_CLICK)
}

/// The text of a maximum that is `max`: its number, or "inf." for none.
fn max_text(max: Option<u32>) -> String {
    max.map_or(NONE_TEXT.to_string(), |n| n.to_string())
}

/// Which number field: the minimum or the maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Min,
    Max,
}

/// A handle being dragged: the low (minimum) one or the high one, and where in it the press was (from its left edge).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub low: bool,
    pub grab: f64,
}

/// What the mouse is over in the dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// The picker's own parts: its close button, a tab or a cell, or its frame.
    Picker(chooser::Hit),
    /// The quality bar's parts (its open list first).
    Bar(quality_bar::Hit),
    /// The minimum or maximum field.
    Field(Field),
    /// A handle of the slider (low or high).
    Handle(bool),
    /// The green button.
    Green,
    /// The bottom's frame, where nothing is.
    Bottom,
}

/// What a press in the dialog does for the rest of the client.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing changes.
    Nothing,
    /// The dialog closes without a change (Escape, its close button, or a press outside).
    Close,
    /// The dialog closes with this command (the green button, Return in a field, E, or a double click).
    Confirm(Command),
    /// The item is the one another slot of the section has in a quality the bar takes: a message, naming that slot. The
    /// dialog stays.
    Conflict(u32),
}

/// What the dialog needs from the rest of the client for a press or a key: the picker's lists, the section's other
/// requests (for the conflicts), the stack sizes of the items and the game's qualities (for the bar).
pub struct Context<'a> {
    pub items: &'a Items,
    pub requests: &'a [Request],
    pub stack_of: &'a dyn Fn(&str) -> u32,
    pub qualities: &'a [QualityInfo],
}

/// The state of an open "Set request" dialog: the vehicle (`unit`), the section and slot it edits, the chosen item (none
/// while nothing is), the two number fields, the handles' positions, the picker's panel, the handle being dragged, the
/// field the keyboard is in, and the last choice (for a double click).
pub struct Open {
    pub unit: u64,
    pub section: u32,
    pub slot: u32,
    pub item: Option<String>,
    /// The chosen item's stack size (1 while there is none).
    pub stack: u32,
    pub min: TextField,
    pub max: TextField,
    /// The handles' positions (0 to 11).
    pub min_at: u32,
    pub max_at: u32,
    pub panel: Panel,
    pub drag: Option<Drag>,
    pub focus: Option<Field>,
    /// The quality bar, when the game has a quality besides normal unlocked (see `quality_bar::shown`).
    pub bar: Option<Bar>,
    last: Option<(String, Instant)>,
}

impl Open {
    /// The dialog for slot `slot` of section `section` of `unit`. A used slot opens with its request. An empty one opens
    /// with the hand's item chosen when the hand holds one (the minimum one stack, no maximum, the item's own quality
    /// with "="), else with nothing chosen (the minimum 1, no maximum). The picker's tab is the chosen item's, scrolled
    /// to its row. With `shown` the dialog has a quality bar, which opens on the request's filter (any quality for an
    /// empty slot). A bar with a minimum that is not free sets the minimum to 0.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        unit: u64,
        section: u32,
        slot: u32,
        current: Option<&Request>,
        hand: Option<&ItemId>,
        shown: bool,
        items: &Items,
        stack_of: &dyn Fn(&str) -> u32,
    ) -> Self {
        let (item, min, max, wire) = match (current, hand) {
            (Some(r), _) => (Some(r.item.clone()), r.min, r.max, Some((r.quality.clone(), r.comparator.clone()))),
            (None, Some(h)) => {
                let quality = h.quality().unwrap_or("normal");
                (Some(h.name().to_string()), stack_of(h.name()), None, Some((quality.to_string(), "=".to_string())))
            }
            (None, None) => (None, 1, None, None),
        };
        let bar = shown.then(|| Bar::new(quality_bar::opened(item.as_deref(), wire.as_ref())));
        let min = if bar.as_ref().is_some_and(|b| !b.spec.free_minimum()) { 0 } else { min };
        let stack = item.as_deref().map_or(1, |name| stack_of(name).max(1));
        let panel = picker::Open::new(Source::Items, unit, slot, item.as_deref(), items).panel;
        Self {
            unit,
            section,
            slot,
            stack,
            min: field(min.to_string()),
            max: field(max_text(max)),
            // Nothing chosen: the left handle is at the start, though the field shows 1.
            min_at: if item.is_some() { position_of(min, stack) } else { 0 },
            max_at: max_position(max, stack),
            panel,
            drag: None,
            focus: None,
            bar,
            last: None,
            item,
        }
    }

    /// Whether the dialog's item is chosen: without one, the fields, the slider and the green button do nothing.
    pub fn chosen(&self) -> bool {
        self.item.is_some()
    }

    /// Whether the minimum can be set: the item is chosen and the bar (if any) leaves the minimum free. Otherwise the
    /// minimum is 0 and its field and handle are disabled.
    pub fn min_on(&self) -> bool {
        self.chosen() && self.min_free()
    }

    /// Whether the bar leaves the minimum free (always, without a bar).
    fn min_free(&self) -> bool {
        self.bar.as_ref().is_none_or(|b| b.spec.free_minimum())
    }

    /// The spec the dialog asks for: the bar's, or normal with "=" without a bar.
    pub fn spec(&self) -> Spec {
        self.bar.as_ref().map_or_else(|| Spec::from_wire(None), |b| b.spec.clone())
    }

    /// Changes the bar with `change`, then the minimum follows its rule: a comparator other than "=" or any quality sets
    /// it to 0 and disables it; "=" leaves it at 0 until it is set again.
    fn with_bar(&mut self, change: impl FnOnce(&mut Bar)) {
        if let Some(bar) = self.bar.as_mut() {
            change(bar);
        }
        if !self.min_free() {
            self.focus = self.focus.filter(|f| *f != Field::Min);
            self.min_at = 0;
            self.set_text(Field::Min, "0".to_string());
        }
    }

    /// Chooses `name`: its minimum is one stack (0 when the bar leaves no free minimum), its maximum none. A choice with
    /// nothing chosen in an empty slot makes a bar of any quality normal with "=" (see `Bar::item`).
    fn choose(&mut self, name: &str, stack: u32) {
        if self.item.is_none() {
            self.with_bar(|bar| bar.item(true, true));
        }
        self.item = Some(name.to_string());
        self.stack = stack.max(1);
        let min = if self.min_free() { self.stack } else { 0 };
        self.set_text(Field::Min, min.to_string());
        self.min_at = position_of(min, self.stack);
        self.set_text(Field::Max, NONE_TEXT.to_string());
        self.max_at = NONE;
    }

    /// The text of the minimum after a drag: the number of the position `p`.
    fn min_text(&mut self, p: u32) {
        self.set_text(Field::Min, min_of(p, self.stack).to_string());
    }

    /// Puts the keyboard in `field` with its text selected (a click on it). Nothing without a chosen item, and nothing in
    /// a minimum the bar leaves disabled.
    pub fn click_field(&mut self, field: Field) {
        if !self.chosen() || (field == Field::Min && !self.min_free()) {
            return;
        }
        self.focus = Some(field);
        self.field_mut(field).focus();
    }

    /// Sets a field's text after a choice, a drag or a push. The text is selected only while the keyboard is in the
    /// field, so a typed digit replaces it and never appends to "inf." or to a number.
    fn set_text(&mut self, field: Field, text: String) {
        let focused = self.focus == Some(field);
        let f = self.field_mut(field);
        f.text = text;
        f.selected = focused;
    }

    /// The field the keyboard is in, as the field itself.
    fn field_mut(&mut self, field: Field) -> &mut TextField {
        match field {
            Field::Min => &mut self.min,
            Field::Max => &mut self.max,
        }
    }

    /// Typed text goes into the field the keyboard is in. True when there is one.
    pub fn typed(&mut self, text: &str) -> bool {
        let Some(field) = self.focus else { return false };
        if self.field_mut(field).type_text(text) {
            self.synced(field);
        }
        true
    }

    /// Backspace in the field the keyboard is in. True when there is one.
    pub fn backspace(&mut self) -> bool {
        let Some(field) = self.focus else { return false };
        if self.field_mut(field).text == NONE_TEXT {
            // "inf." is not a number: Backspace empties it whole.
            self.set_text(field, String::new());
        } else if self.field_mut(field).backspace() {
            self.synced(field);
            return true;
        }
        self.synced(field);
        true
    }

    /// The handles follow a changed number. A minimum typed raises a smaller maximum with it at once; a maximum typed
    /// leaves the minimum, which is lowered at the confirmation.
    fn synced(&mut self, field: Field) {
        match field {
            Field::Min => {
                let v = number(&self.min.text);
                self.min_at = position_of(v, self.stack);
                if max_value(&self.max.text).is_some_and(|m| v > m) {
                    self.set_text(Field::Max, v.to_string());
                    self.max_at = position_of(v, self.stack);
                }
            }
            Field::Max => self.max_at = max_position(max_value(&self.max.text), self.stack),
        }
    }

    /// Presses a handle: a drag starts (nothing changes until it moves). Nothing without a chosen item, and nothing for
    /// the minimum's handle while the bar leaves it disabled.
    pub fn press_handle(&mut self, low: bool, x: f64) {
        if !self.chosen() || (low && !self.min_free()) {
            return;
        }
        let at = if low { self.min_at } else { self.max_at };
        self.drag = Some(Drag { low, grab: x - handle_left(low, at) });
    }

    /// The mouse moves to `x` while a handle is dragged: the handle goes to its position, and a handle pushed past the
    /// other takes it along (the other gets the same position). The fields follow the positions.
    pub fn drag_to(&mut self, x: f64) {
        let Some(drag) = self.drag else { return };
        let p = dragged(x, drag.grab, drag.low);
        // A field changes only when its handle moves, so a typed number stays while the mouse moves within a place.
        if drag.low {
            if p != self.min_at {
                self.min_at = p;
                self.min_text(p);
            }
            if p > self.max_at {
                self.max_at = p;
                self.set_text(Field::Max, max_text(max_of(p, self.stack)));
            }
        } else {
            if p != self.max_at {
                self.max_at = p;
                self.set_text(Field::Max, max_text(max_of(p, self.stack)));
            }
            if p < self.min_at {
                self.min_at = p;
                self.min_text(p);
            }
        }
    }

    /// The mouse lets go: a drag ends.
    pub fn release(&mut self) {
        self.drag = None;
    }

    /// The request the dialog confirms: the chosen item, the minimum (lowered to the maximum when it is above it; 0 while
    /// the bar leaves no free minimum) and the maximum, with the bar's quality and comparator when there is a bar. None
    /// without a chosen item.
    pub fn command(&self, unit: u64) -> Option<Command> {
        let item = self.item.clone()?;
        let max = max_value(&self.max.text);
        let min = if self.min_free() { number(&self.min.text) } else { 0 };
        let min = max.map_or(min, |m| min.min(m));
        Some(Command::SetRequest {
            unit,
            section: self.section,
            slot: self.slot,
            item: Some(item),
            min,
            max,
            quality: self.bar.as_ref().map(|b| b.spec.to_wire()),
        })
    }

    /// The green button, Return in a field, E, or a double click: the dialog confirms when an item is chosen, else
    /// nothing. With a bar, an item that another slot asks for in a quality the bar's state takes is a conflict, as
    /// it is when it is chosen.
    pub fn confirm(&self, ctx: &Context) -> Outcome {
        if self.bar.is_some()
            && let Some(slot) = self.conflict(ctx.requests, ctx.qualities)
        {
            return Outcome::Conflict(slot);
        }
        self.command(self.unit).map_or(Outcome::Nothing, Outcome::Confirm)
    }

    /// The slot of the section (other than this one) that asks for the chosen item in a quality the dialog's spec takes,
    /// if one does. None without a chosen item.
    pub fn conflict(&self, requests: &[Request], qualities: &[QualityInfo]) -> Option<u32> {
        let item = self.item.as_deref()?;
        conflict_slot(requests, item, self.slot, &self.spec(), qualities)
    }

    /// Whether the bar's open list is up.
    pub fn list_open(&self) -> bool {
        self.bar.as_ref().is_some_and(|b| b.open)
    }

    /// Closes the bar's open list, and nothing else.
    pub fn close_list(&mut self) {
        if let Some(bar) = self.bar.as_mut() {
            bar.open = false;
        }
    }

    /// Return: confirms while the keyboard is in a field, and does nothing otherwise.
    pub fn enter(&self, ctx: &Context) -> Outcome {
        if self.focus.is_some() { self.confirm(ctx) } else { Outcome::Nothing }
    }

    /// What is over the point (window pixels): the quality bar's parts (its open list first, wherever it is), the picker's
    /// parts, the fields, the handles, the green button or the bottom's frame. None outside the window, unless the open
    /// list is under the point.
    pub fn hit(&self, geo: &Geometry, point: (f64, f64), items: &Items, qualities: &[QualityInfo]) -> Option<Hit> {
        if let Some(bar) = self.bar.as_ref()
            && let Some(part) = geo.bar_layout().hit(point, bar, qualities.len())
        {
            return Some(Hit::Bar(part));
        }
        let grid = geo.grid(items, &self.panel);
        let hit = geo.picker_hit(point, &grid)?;
        if hit != chooser::Hit::Window {
            return Some(Hit::Picker(hit));
        }
        if inside(geo.min_box(), point) {
            return Some(Hit::Field(Field::Min));
        }
        if inside(geo.max_box(), point) {
            return Some(Hit::Field(Field::Max));
        }
        if inside(geo.green_box(), point) {
            return Some(Hit::Green);
        }
        if self.chosen() {
            let near = |low: bool| {
                if low && !self.min_free() {
                    return None;
                }
                let at = if low { self.min_at } else { self.max_at };
                let r = geo.handle(low, at);
                inside(r, point).then(|| (point.0 - (r[0] + r[2] / 2.0)).abs())
            };
            match (near(true), near(false)) {
                (Some(a), Some(b)) => return Some(Hit::Handle(a <= b)),
                (Some(_), None) => return Some(Hit::Handle(true)),
                (None, Some(_)) => return Some(Hit::Handle(false)),
                (None, None) => {}
            }
        }
        Some(Hit::Bottom)
    }

    /// A press with the left button (`left`) or the right one at `point`, at `now`. Outside the window it closes the
    /// dialog. While the bar's open list is up, a left press on a row chooses that row, and any press closes the list
    /// only. Otherwise the bar's drop-down opens the list and a quality's button chooses that quality. The picker's cells
    /// choose an item (a taken one gives the conflict); the fields, handles and the green button do their parts. Only the
    /// left button does anything.
    pub fn press(&mut self, geo: &Geometry, point: (f64, f64), left: bool, now: Instant, ctx: &Context) -> Outcome {
        if self.bar.as_ref().is_some_and(|b| b.open) {
            let row = self.bar.as_ref().and_then(|bar| match geo.bar_layout().hit(point, bar, ctx.qualities.len()) {
                Some(quality_bar::Hit::Row(row)) if left => Some(row),
                _ => None,
            });
            if let Some(row) = row {
                self.with_bar(|bar| bar.row(row));
            }
            if let Some(bar) = self.bar.as_mut() {
                bar.open = false;
            }
            return Outcome::Nothing;
        }
        let Some(hit) = self.hit(geo, point, ctx.items, ctx.qualities) else { return Outcome::Close };
        if !left {
            return Outcome::Nothing;
        }
        match hit {
            Hit::Bar(quality_bar::Hit::Dropdown) => {
                if let Some(bar) = self.bar.as_mut() {
                    bar.open = true;
                }
                Outcome::Nothing
            }
            Hit::Bar(quality_bar::Hit::Quality(k)) => {
                if let Some(name) = ctx.qualities.get(k).map(|q| q.name.clone()) {
                    self.with_bar(|bar| bar.quality(&name));
                }
                Outcome::Nothing
            }
            Hit::Bar(_) => Outcome::Nothing,
            Hit::Picker(chooser::Hit::Close) => Outcome::Close,
            Hit::Picker(chooser::Hit::Crafting(cell)) => {
                match picker::click(Button::Left, Modifiers::None, cell, ctx.items, &self.panel, &[]) {
                    chooser::Action::Nothing => Outcome::Nothing,
                    chooser::Action::Open(group) => {
                        self.panel.open(&group);
                        Outcome::Nothing
                    }
                    chooser::Action::Choose(name) => self.choose_name(&name, now, ctx),
                }
            }
            Hit::Field(field) => {
                self.click_field(field);
                Outcome::Nothing
            }
            Hit::Handle(low) => {
                self.press_handle(low, geo.to_interface_x(point.0));
                Outcome::Nothing
            }
            Hit::Green => self.confirm(ctx),
            Hit::Picker(_) | Hit::Bottom => Outcome::Nothing,
        }
    }

    /// A click on an item's cell: a taken name (in a quality the bar's state takes) is the conflict, a second click on the
    /// chosen item confirms, and any other click chooses it.
    fn choose_name(&mut self, name: &str, now: Instant, ctx: &Context) -> Outcome {
        if let Some(slot) = conflict_slot(ctx.requests, name, self.slot, &self.spec(), ctx.qualities) {
            return Outcome::Conflict(slot);
        }
        if is_double(self.last.as_ref().map(|(n, at)| (n.as_str(), *at)), name, now)
            && self.item.as_deref() == Some(name)
        {
            return self.confirm(ctx);
        }
        self.choose(name, (ctx.stack_of)(name));
        self.last = Some((name.to_string(), now));
        Outcome::Nothing
    }

    /// The wheel by `steps` (positive: down) over the picker's grid or frame, scrolls its list. Nothing elsewhere.
    pub fn wheel(&mut self, geo: &Geometry, point: (f64, f64), steps: i32, items: &Items, qualities: &[QualityInfo]) {
        if matches!(
            self.hit(geo, point, items, qualities),
            Some(Hit::Picker(chooser::Hit::Crafting(_) | chooser::Hit::Window))
        ) {
            let pages = items.pages();
            if let Some(page) = self.panel.page(pages) {
                let rows = geo.shape.rows;
                self.panel.scroll_by(steps as isize, pages[page].rows.len(), rows);
            }
        }
    }
}

/// A number field's state: digits only, at most nine, selected when made as the game's are (its text is replaced by
/// the first key typed, after a click).
fn field(text: String) -> TextField {
    TextField::with_text(text, MAX_DIGITS, Count::Chars, Allowed::Digits)
}

/// Whether a point (window pixels) is inside a rectangle, its left and top edges included.
fn inside(rect: [f64; 4], point: (f64, f64)) -> bool {
    point.0 >= rect[0] && point.0 < rect[0] + rect[2] && point.1 >= rect[1] && point.1 < rect[1] + rect[3]
}

/// The dialog's place in the window: the picker's window (with the extra height) over the slot, at the scale it is
/// drawn at, with the picker's shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    /// The window's rectangle in window pixels.
    pub rect: [f64; 4],
    /// The scale the window is drawn at (interface pixels to window pixels).
    pub scale: f64,
    pub shape: Shape,
    /// Whether the dialog has a quality bar under its grid: the bottom part is then `HEIGHT` lower.
    pub bar: bool,
    /// The screen's height in window pixels (the bar's open list goes upwards when it doesn't fit below).
    pub screen: f64,
}

impl Geometry {
    /// The dialog's window over `slot` (window pixels), as the picker's is (see `picker::window`) with its extra height,
    /// which has the bar's height with a bar.
    pub fn new(slot: [f64; 4], size: (u32, u32), scale: f64, bar_height: f64, shape: Shape, bar: bool) -> Self {
        let (rect, fit) = picker::window(slot, size, scale, bar_height, shape, extra(bar));
        Self { rect, scale: fit, shape, bar, screen: f64::from(size.1) }
    }

    /// The picker's height `H0` (interface pixels): where the grid ends.
    pub fn height(&self) -> f64 {
        chooser::height(self.shape)
    }

    /// Where the bottom part starts (interface pixels): `H0`, or the bar's height lower with a bar.
    pub fn bottom_top(&self) -> f64 {
        self.height() + if self.bar { quality_bar::HEIGHT } else { 0.0 }
    }

    /// The quality bar's places in this window (with no green button: the dialog's green button is its own).
    pub fn bar_layout(&self) -> quality_bar::Layout {
        quality_bar::Layout::new(self.rect, self.scale, self.height(), false, self.screen)
    }

    /// A window x (window pixels) as the interface x the slider's measures use (from the window's left edge).
    pub fn to_interface_x(&self, x: f64) -> f64 {
        (x - self.rect[0]) / self.scale
    }

    /// A rectangle given in interface pixels from the window's top left, in window pixels.
    fn area(&self, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
        [self.rect[0] + x * self.scale, self.rect[1] + y * self.scale, w * self.scale, h * self.scale]
    }

    /// The bottom frame: `[12, H0, 424, 52]`.
    pub fn bottom(&self) -> [f64; 4] {
        self.area([FRAME_X, self.bottom_top(), FRAME_W, FRAME_H])
    }

    /// The middle of the bottom row, in interface pixels from the top (`H0 + 26`).
    pub fn row_middle(&self) -> f64 {
        self.bottom_top() + ROW_MIDDLE
    }

    /// The minimum field: `[24, H0 + 12, 80, 28]`.
    pub fn min_box(&self) -> [f64; 4] {
        self.area([MIN_X, self.bottom_top() + FIELD_TOP, FIELD_W, FIELD_H])
    }

    /// The maximum field: `[308, H0 + 12, 80, 28]`.
    pub fn max_box(&self) -> [f64; 4] {
        self.area([MAX_X, self.bottom_top() + FIELD_TOP, FIELD_W, FIELD_H])
    }

    /// The green button: `[396, H0 + 12, 28, 28]`.
    pub fn green_box(&self) -> [f64; 4] {
        self.area([GREEN_X, self.bottom_top() + FIELD_TOP, GREEN, GREEN])
    }

    /// The slider's track: x 112 to 300, 12 high, on the row's middle.
    pub fn track(&self) -> [f64; 4] {
        let mid = self.row_middle() + SLIDER_DROP;
        self.area([TRACK_LEFT, mid - TRACK_H / 2.0, TRACK_RIGHT - TRACK_LEFT, TRACK_H])
    }

    /// A handle at position `p`: 20 wide, 12 high, its middle `SLIDER_DROP` below the row's middle.
    pub fn handle(&self, low: bool, p: u32) -> [f64; 4] {
        let mid = self.row_middle() + SLIDER_DROP;
        self.area([handle_left(low, p), mid - HANDLE_H / 2.0, HANDLE_W, HANDLE_H])
    }

    /// The twelve marks' rectangles above the track: 2 wide, 8 high, from 10 above the row's middle; the first's middle
    /// is at x 122.
    pub fn marks(&self) -> Vec<[f64; 4]> {
        let top = self.row_middle() - MARK_TOP;
        (0..MARKS)
            .map(|i| self.area([MARK_FIRST + MARK_GAP * f64::from(i) - MARK_W / 2.0, top, MARK_W, MARK_H]))
            .collect()
    }

    /// The picker's grid for `items` and `panel`, in this window.
    pub fn grid(&self, items: &Items, panel: &Panel) -> crafting::Grid {
        chooser::grid(self.rect, self.scale, items.pages(), panel, self.shape)
    }

    /// The picker's own hit (its close button, grid or frame) at `point`, or None outside the window.
    fn picker_hit(&self, point: (f64, f64), grid: &crafting::Grid) -> Option<chooser::Hit> {
        chooser::hit(point, self.rect, self.scale, grid)
    }
}

/// Draws the dialog's quality bar (with its open list, which goes to `list`) and its bottom part: the frame, the slider
/// (its bars, marks and handles), the two number fields and the green button. Nothing is drawn without the styles (the
/// gui lacks one).
#[allow(clippy::too_many_arguments)]
pub fn draw_bottom(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    geo: &Geometry,
    open: &Open,
    hit: Option<Hit>,
    qualities: &[QualityInfo],
    out: &mut Vec<UiQuad>,
    list: &mut Vec<UiQuad>,
) {
    let s = geo.scale;
    let enabled = open.chosen();
    if let Some(bar) = open.bar.as_ref() {
        let part = match hit {
            Some(Hit::Bar(part)) => Some(part),
            _ => None,
        };
        let layout = geo.bar_layout();
        quality_bar::draw_bar(ui, renderer, gui, &layout, bar, qualities, enabled, part, out);
        quality_bar::draw_list(ui, renderer, gui, &layout, bar, part, list);
    }
    if let Some(frame) = gui.frames.get("inside_shallow_frame") {
        ui.look(out, &frame.look, geo.bottom(), s);
    }
    if let Some(slider) = gui.double_slider.as_ref() {
        let track = geo.track();
        let bar = |x: f64, w: f64| [x, track[1], w, track[3]];
        let (empty, full) =
            if enabled { (&slider.empty, &slider.full) } else { (&slider.empty_disabled, &slider.full_disabled) };
        // The empty bar is a line through the track's middle, with its caps at the ends.
        let middle_y = track[1] + track[3] / 2.0;
        let line = |x: f64, w: f64| [x, middle_y - LINE_H * s / 2.0, w, LINE_H * s];
        let cap = CAP_W * s;
        let left = track[0];
        let right = track[0] + track[2];
        ui.look(out, &empty[0], line(left, cap), s);
        ui.look(out, &empty[1], line(left + cap, track[2] - 2.0 * cap), s);
        ui.look(out, &empty[2], line(right - cap, cap), s);
        // The bar between the two handles is the full one.
        let from = geo.handle(true, open.min_at)[0] + HANDLE_W * s;
        let to = geo.handle(false, open.max_at)[0];
        if to > from {
            ui.look(out, full, bar(from, to - from), s);
        }
        for mark in geo.marks() {
            ui.look(out, &slider.notch, mark, s);
        }
        for low in [true, false] {
            let knob = if low { &slider.low } else { &slider.high };
            let at = if low { open.min_at } else { open.max_at };
            let on = if low { open.min_on() } else { enabled };
            let look = if !on {
                &knob.disabled
            } else if hit == Some(Hit::Handle(low)) || open.drag.is_some_and(|d| d.low == low) {
                &knob.hovered
            } else {
                &knob.normal
            };
            ui.look(out, look, geo.handle(low, at), s);
        }
    }
    if let Some(field_style) = gui.fields.get("slider_value_textfield")
        && let Some(font) = gui.fonts.get(&field_style.font)
    {
        for (field, rect, text) in
            [(Field::Min, geo.min_box(), open.min.text.as_str()), (Field::Max, geo.max_box(), open.max.text.as_str())]
        {
            let on = if field == Field::Min { open.min_on() } else { enabled };
            let look = if !on {
                &field_style.disabled
            } else if open.focus == Some(field) {
                &field_style.active
            } else {
                &field_style.default
            };
            ui.look(out, look, rect, s);
            let typing = on && open.focus == Some(field);
            // The text is centred, and a disabled field's text takes the style's disabled colour.
            let colour = if on { BLACK } else { field_style.disabled_font.unwrap_or(BLACK) };
            inventory::field_text_in(ui, renderer, font, out, rect, text, typing, s, field_style.centred, colour);
        }
    }
    if let Some(style) = gui.buttons.get("green_button") {
        let look = if !enabled {
            &style.disabled
        } else if hit == Some(Hit::Green) {
            &style.hovered
        } else {
            &style.normal
        };
        ui.look(out, look, geo.green_box(), s);
        if let Some(picture) = gui.sprites.get("check_mark") {
            inventory::centred(
                ui,
                out,
                &inventory::fit(picture, GREEN - 8.0),
                geo.green_box(),
                s,
                if enabled { 1.0 } else { 0.5 },
            );
        }
    }
}

/// The steps of one wheel notch over the picker's list (positive: down).
pub fn notch(down: bool) -> i32 {
    if down { 1 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request in slot `slot` of `item`, between `min` and `max`.
    fn request(slot: u32, item: &str, min: u32, max: Option<u32>) -> Request {
        Request { slot, item: item.into(), quality: "normal".into(), comparator: "=".into(), min, max }
    }

    /// The stack sizes of the test: 100 for every item.
    fn hundred(_: &str) -> u32 {
        100
    }

    /// Items with no real places: the picker's lists are made from them as the interface's are.
    fn items() -> Items {
        let gui = unleashed_assets::gui::GuiDb::default();
        let mut items = Items::default();
        items.update(Source::Items, Some(&gui));
        items
    }

    /// A geometry for the picker with `shape` over a slot at (946, 554), in a 1856 by 1016 window above a 96 bar.
    fn geo(shape: Shape) -> Geometry {
        Geometry::new([946.0, 554.0, 40.0, 40.0], (1856, 1016), 1.0, 96.0, shape, false)
    }

    /// A dialog for an empty slot with `item` in the hand (or none), over an empty section, without a bar.
    fn open(current: Option<&Request>, hand: Option<&str>) -> Open {
        Open::new(7, 1, 3, current, hand.map(ItemId::normal).as_ref(), false, &items(), &hundred)
    }

    /// The game's qualities of the tests: normal, uncommon, rare and epic, all unlocked.
    fn qualities() -> Vec<QualityInfo> {
        ["normal", "uncommon", "rare", "epic"]
            .iter()
            .enumerate()
            .map(|(level, name)| QualityInfo { name: name.to_string(), level: level as u32, unlocked: true })
            .collect()
    }

    /// A context over `requests` with the test items and qualities.
    fn ctx_of<'a>(items: &'a Items, requests: &'a [Request], qualities: &'a [QualityInfo]) -> Context<'a> {
        Context { items, requests, stack_of: &hundred, qualities }
    }

    #[test]
    fn the_window_is_the_picker_s_height_plus_64_and_the_bottom_frame_is_at_the_picker_s_bottom() {
        let shape = Shape { tab_rows: 1, rows: 3 };
        let g = geo(shape);
        let h0 = chooser::height(shape);
        assert_eq!(g.rect[3], h0 + 64.0, "H0 + 64");
        assert_eq!(g.bottom(), [946.0 + 12.0, g.rect[1] + h0, 424.0, 52.0]);
        assert_eq!(g.row_middle(), h0 + 26.0, "in interface pixels from the window's top");
        assert_eq!(g.rect[2], 448.0, "as wide as the picker");
    }

    #[test]
    fn the_fields_the_slider_and_the_green_button_are_where_they_are_measured() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let (x, y) = (g.rect[0], g.rect[1] + g.height());
        assert_eq!(g.min_box(), [x + 24.0, y + 12.0, 80.0, 28.0]);
        assert_eq!(g.max_box(), [x + 308.0, y + 12.0, 80.0, 28.0]);
        assert_eq!(g.green_box(), [x + 396.0, y + 12.0, 28.0, 28.0]);
        assert_eq!(g.track(), [x + 112.0, y + 29.5 - 6.0, 188.0, 12.0], "x 112 to 300, 3.5 below the middle");
        assert_eq!(g.handle(true, 0)[2], 20.0, "a handle is 20 wide");
    }

    #[test]
    fn the_steps_put_the_handles_from_112_and_132_by_148_over_11() {
        assert!((step() - 148.0 / 11.0).abs() < 1e-12);
        assert_eq!(handle_left(true, 0), 112.0);
        assert_eq!(handle_left(false, 0), 132.0);
        assert!((handle_left(true, 11) - (112.0 + 148.0)).abs() < 1e-9, "the last place ends the track");
        assert!((handle_left(false, 11) + 20.0 - 300.0).abs() < 1e-9, "the high handle ends at 300");
    }

    #[test]
    fn the_marks_are_twelve_from_x_122_15_3_apart() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let marks = g.marks();
        assert_eq!(marks.len(), 12);
        // The first mark's middle is at x 122 (its left edge at 120), the last at 122 + 11 * 15.3.
        assert!((marks[0][0] - g.rect[0] - 121.0).abs() < 1e-9, "2 wide, its middle at 122");
        assert!((marks[11][0] - g.rect[0] - (121.0 + 11.0 * 15.3)).abs() < 1e-9);
    }

    #[test]
    fn a_number_is_drawn_at_its_stacks_up_to_ten_and_none_is_11() {
        assert_eq!(position_of(50, 100), 0);
        assert_eq!(position_of(600, 100), 6);
        assert_eq!(position_of(1500, 100), 10, "capped at ten");
        assert_eq!(max_position(None, 100), 11, "no maximum is position 11");
        assert_eq!(min_of(11, 100), 1000, "the minimum of 11 is ten stacks");
        assert_eq!(max_of(11, 100), None, "11 is no maximum");
        assert_eq!(max_of(6, 100), Some(600));
    }

    #[test]
    fn a_drag_goes_to_the_floor_of_the_edge_over_the_step_and_stays_between_0_and_11() {
        // The low handle from its edge at 112: 58 to the right is 4.31 steps.
        assert_eq!(dragged(112.0 + 58.0, 0.0, true), 4);
        assert_eq!(dragged(-500.0, 0.0, true), 0, "not past the start");
        assert_eq!(dragged(5000.0, 0.0, false), 11, "not past the end");
        // The grab is held where the press was: the same press without a move gives the same place.
        let at = handle_left(true, 4) + 9.0;
        assert_eq!(dragged(at, 9.0, true), 4, "no movement, no change");
    }

    #[test]
    fn the_examples_of_the_slider_with_stacks_of_100_from_50_and_100() {
        // Start: the minimum 50 (position 0), the maximum 100 (position 1). Drag the maximum right by 78: 600.
        let mut o = open(Some(&request(3, "wood", 50, Some(100))), None);
        assert_eq!((o.min_at, o.max_at), (0, 1));
        o.press_handle(false, handle_left(false, 1) + 5.0);
        o.drag_to(handle_left(false, 1) + 5.0 + 78.0);
        assert_eq!(o.max.text, "600", "the maximum's handle dragged right by 78 gives 600");
        assert_eq!(o.max_at, 6);
        o.release();
        // Then the minimum by 58: 400.
        o.press_handle(true, handle_left(true, 0) + 2.0);
        o.drag_to(handle_left(true, 0) + 2.0 + 58.0);
        assert_eq!(o.min.text, "400", "the minimum's handle dragged by 58 gives 400");
        o.release();
        // Then the minimum by 105 gives 1000 with no maximum: the minimum pushed past the maximum takes it along.
        o.press_handle(true, handle_left(true, 4) + 1.0);
        o.drag_to(handle_left(true, 4) + 1.0 + 105.0);
        assert_eq!(o.min.text, "1000");
        assert_eq!(o.max.text, "inf.", "the maximum went to none with it");
        assert_eq!(o.max_at, 11);
    }

    #[test]
    fn a_press_on_a_handle_without_a_movement_changes_nothing() {
        let mut o = open(Some(&request(3, "wood", 250, Some(900))), None);
        let before = (o.min.text.clone(), o.max.text.clone(), o.min_at, o.max_at);
        o.press_handle(true, handle_left(true, o.min_at) + 3.0);
        o.drag_to(handle_left(true, o.min_at) + 3.0);
        o.release();
        assert_eq!((o.min.text.clone(), o.max.text.clone(), o.min_at, o.max_at), before);
    }

    #[test]
    fn a_handle_pushed_past_the_other_takes_it_along() {
        let mut o = open(Some(&request(3, "wood", 200, Some(400))), None);
        // The high handle (at 4) dragged to the left of the low one (at 2), to place 1: the low one gets its position.
        o.press_handle(false, handle_left(false, 4));
        o.drag_to(handle_left(false, 1) + 0.5);
        assert_eq!(o.max_at, 1);
        assert_eq!((o.min_at, o.min.text.as_str()), (1, "100"), "the minimum gets the same position");
    }

    #[test]
    fn a_used_slot_opens_with_its_item_minimum_and_maximum_and_an_empty_one_with_nothing() {
        let o = open(Some(&request(3, "wood", 5, Some(20))), None);
        assert_eq!(o.item.as_deref(), Some("wood"));
        assert_eq!((o.min.text.as_str(), o.max.text.as_str()), ("5", "20"));
        let empty = open(None, None);
        assert_eq!(empty.item, None);
        assert_eq!((empty.min.text.as_str(), empty.max.text.as_str()), ("1", "inf."), "1 and inf. with no item");
        assert!(!empty.chosen());
    }

    #[test]
    fn an_item_in_the_hand_is_chosen_with_one_stack_and_no_maximum() {
        let o = open(None, Some("iron-plate"));
        assert_eq!(o.item.as_deref(), Some("iron-plate"));
        assert_eq!((o.min.text.as_str(), o.max.text.as_str()), ("100", "inf."));
        assert_eq!((o.min_at, o.max_at), (1, 11));
    }

    #[test]
    fn a_choice_sets_one_stack_and_no_maximum_and_a_second_click_within_04_s_confirms() {
        let items = items();
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        let t0 = Instant::now();
        let requests = [request(3, "wood", 5, Some(20))];
        let ctx = ctx_of(&items, &requests, &[]);
        // A choice of another item: its minimum one stack, its maximum none.
        assert_eq!(o.choose_name("stone", t0, &ctx), Outcome::Nothing);
        assert_eq!((o.item.as_deref(), o.min.text.as_str(), o.max.text.as_str()), (Some("stone"), "100", "inf."));
        // Its second click, 0.3 s later, confirms with the values as they are.
        let second = o.choose_name("stone", t0 + Duration::from_millis(300), &ctx);
        assert_eq!(
            second,
            Outcome::Confirm(Command::SetRequest {
                unit: 7,
                section: 1,
                slot: 3,
                item: Some("stone".into()),
                min: 100,
                max: None,
                quality: None
            })
        );
    }

    #[test]
    fn a_second_click_after_04_s_only_chooses_again() {
        let t0 = Instant::now();
        assert!(is_double(Some(("x", t0)), "x", t0 + Duration::from_millis(399)));
        assert!(!is_double(Some(("x", t0)), "x", t0 + Duration::from_millis(400)), "0.4 s is too late");
        assert!(!is_double(Some(("y", t0)), "x", t0), "another item is not a double click");
        assert!(!is_double(None, "x", t0));
    }

    #[test]
    fn a_taken_item_gives_the_conflict_with_its_slot_and_is_not_chosen() {
        let items = items();
        let mut o = open(None, None);
        let others = [request(2, "wood", 5, None)];
        let ctx = ctx_of(&items, &others, &[]);
        let normal = Spec::from_wire(None);
        assert_eq!(conflict_slot(&others, "wood", 3, &normal, &[]), Some(2), "the other slot names the conflict");
        assert_eq!(conflict_slot(&others, "wood", 2, &normal, &[]), None, "its own slot is not another");
        assert_eq!(o.choose_name("wood", Instant::now(), &ctx), Outcome::Conflict(2));
        assert_eq!(o.item, None, "nothing was chosen");
    }

    #[test]
    fn a_field_rewritten_while_the_keyboard_is_in_it_stays_selected_so_a_digit_replaces_it() {
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        o.click_field(Field::Max);
        o.choose("wood", 100);
        assert_eq!(o.max.text, "inf.", "the choice sets no maximum");
        assert!(o.max.selected, "the field with the keyboard keeps its text selected");
        assert!(o.typed("300"));
        assert_eq!(o.max.text, "300", "the digits replace 'inf.', never append to it");
    }

    #[test]
    fn a_drag_into_a_minimum_with_the_keyboard_in_it_is_replaced_by_a_typed_digit() {
        let mut o = open(Some(&request(3, "wood", 100, Some(200))), None);
        o.click_field(Field::Min);
        o.press_handle(true, handle_left(true, 1) + 1.0);
        o.drag_to(handle_left(true, 9) + 1.0);
        assert_eq!(o.min.text, "900", "the drag rewrote the minimum");
        assert!(o.min.selected, "and it stays selected");
        assert!(o.typed("5"));
        assert_eq!(o.min.text, "5", "a typed 5 does not make 9005");
    }

    #[test]
    fn a_pushed_maximum_without_the_keyboard_is_not_selected() {
        let mut o = open(Some(&request(3, "wood", 100, Some(200))), None);
        o.click_field(Field::Min);
        o.press_handle(true, handle_left(true, 1) + 1.0);
        o.drag_to(handle_left(true, 9) + 1.0);
        assert_eq!(o.max.text, "900", "the maximum is pushed along");
        assert!(!o.max.selected, "a field without the keyboard is not selected");
    }

    #[test]
    fn backspace_on_inf_empties_it_and_a_digit_typed_after_is_the_only_text() {
        let mut o = open(Some(&request(3, "wood", 5, None)), None);
        o.click_field(Field::Max);
        assert_eq!(o.max.text, "inf.");
        assert!(o.backspace());
        assert_eq!(o.max.text, "", "backspace on inf. empties it");
        assert!(o.typed("3"));
        assert_eq!(o.max.text, "3");
        // Unselected "inf." (no selection) also empties on Backspace.
        o.max.text = "inf.".to_string();
        o.max.selected = false;
        assert!(o.backspace());
        assert_eq!(o.max.text, "", "and without a selection too");
    }

    #[test]
    fn a_typed_number_over_inf_replaces_it_when_the_keyboard_is_in_the_maximum() {
        let mut o = open(Some(&request(3, "wood", 5, None)), None);
        o.click_field(Field::Max);
        assert!(o.typed("300"));
        assert_eq!(o.max.text, "300", "not inf.300");
    }

    #[test]
    fn the_position_arithmetic_saturates_and_never_overflows() {
        assert_eq!(min_of(10, u32::MAX), u32::MAX);
        assert_eq!(max_of(5, u32::MAX), Some(u32::MAX));
        assert_eq!(max_of(11, u32::MAX), None, "11 is none");
    }

    #[test]
    fn the_fields_take_digits_only_and_a_click_selects_the_text() {
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        o.click_field(Field::Min);
        assert!(o.min.selected, "its text is selected");
        assert!(o.typed("7"));
        assert_eq!(o.min.text, "7", "the first key replaces the selection");
        o.typed("x");
        assert_eq!(o.min.text, "7", "a letter is not typed");
    }

    #[test]
    fn a_minimum_typed_raises_a_smaller_maximum_and_a_maximum_leaves_the_minimum() {
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        o.click_field(Field::Min);
        o.typed("50");
        assert_eq!(o.max.text, "50", "the smaller maximum goes up with it");
        let mut p = open(Some(&request(3, "wood", 5, Some(20))), None);
        p.click_field(Field::Max);
        p.typed("7");
        assert_eq!(p.min.text, "5", "the minimum stays");
        assert!(p.command(7).is_some(), "and the request confirms with its item");
    }

    #[test]
    fn a_maximum_is_lowered_under_the_minimum_when_confirmed_and_an_empty_field_counts_as_0() {
        let mut o = open(Some(&request(3, "wood", 50, Some(100))), None);
        o.click_field(Field::Max);
        o.typed("20");
        assert_eq!(
            o.command(7),
            Some(Command::SetRequest {
                unit: 7,
                section: 1,
                slot: 3,
                item: Some("wood".into()),
                min: 20,
                max: Some(20),
                quality: None
            })
        );
        let mut e = open(Some(&request(3, "wood", 50, Some(100))), None);
        e.click_field(Field::Min);
        e.backspace();
        assert_eq!(number(&e.min.text), 0, "an empty field is 0");
        assert_eq!(max_value("inf."), None);
        assert_eq!(max_value(""), Some(0), "empty is 0, not none");
    }

    #[test]
    fn without_a_chosen_item_the_green_button_and_return_do_nothing_and_the_fields_do_not_take_the_keyboard() {
        let mut o = open(None, None);
        let it = items();
        let ctx = ctx_of(&it, &[], &[]);
        assert_eq!(o.confirm(&ctx), Outcome::Nothing);
        o.click_field(Field::Min);
        assert_eq!(o.focus, None, "no field takes the keyboard without an item");
        assert_eq!(o.enter(&ctx), Outcome::Nothing);
        let chosen = open(None, Some("wood"));
        assert_eq!(chosen.enter(&ctx), Outcome::Nothing, "Return outside a field does nothing");
    }

    #[test]
    fn a_disabled_field_handle_and_button_take_no_click_without_an_item() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let it = items();
        let ctx = ctx_of(&it, &[], &[]);
        let now = Instant::now();
        let mut o = open(None, None);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        for point in [centre(g.min_box()), centre(g.max_box()), centre(g.handle(true, 0)), centre(g.handle(false, 0))] {
            assert_eq!(o.press(&g, point, true, now, &ctx), Outcome::Nothing, "a click does nothing");
        }
        assert_eq!(
            o.press(&g, centre(g.green_box()), true, now, &ctx),
            Outcome::Nothing,
            "the green button does nothing"
        );
        assert_eq!(o.focus, None, "no field took the keyboard");
        assert!(o.drag.is_none(), "no handle is dragged");
        assert_eq!((o.min_at, o.max_at), (0, NONE), "the handles stay where they were");
    }

    #[test]
    fn return_in_a_field_confirms_and_a_press_outside_closes() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let items = items();
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        o.click_field(Field::Min);
        let ctx = ctx_of(&items, &[], &[]);
        assert!(matches!(o.enter(&ctx), Outcome::Confirm(_)));
        assert_eq!(o.press(&g, (5.0, 5.0), true, Instant::now(), &ctx), Outcome::Close, "outside the window");
    }

    #[test]
    fn the_green_button_is_at_its_measured_place_and_confirms_with_a_chosen_item() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let items = items();
        let mut o = open(Some(&request(3, "wood", 5, Some(20))), None);
        let ctx = ctx_of(&items, &[], &[]);
        let at = g.green_box();
        let point = (at[0] + 14.0, at[1] + 14.0);
        assert_eq!(o.hit(&g, point, &items, &[]), Some(Hit::Green));
        assert!(matches!(o.press(&g, point, true, Instant::now(), &ctx), Outcome::Confirm(_)));
    }

    #[test]
    fn a_wheel_turn_over_the_grid_scrolls_it_and_a_notch_is_one_step() {
        assert_eq!(notch(true), 1);
        assert_eq!(notch(false), -1);
        // Nothing to scroll with no pages: the wheel does nothing and does not fail.
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let items = items();
        let mut o = open(None, None);
        o.wheel(&g, (g.rect[0] + 20.0, g.rect[1] + 20.0), 1, &items, &[]);
        assert_eq!(o.panel.scroll(0, 3), 0);
    }

    #[test]
    fn a_normal_pick_conflicts_with_normal_and_any_quality_only() {
        let list = qualities();
        let pick = Spec::from_wire(None);
        let normal = request(2, "wood", 5, None);
        let any = Request { quality: String::new(), ..request(3, "wood", 5, None) };
        let uncommon = Request { quality: "uncommon".into(), ..request(4, "wood", 5, None) };
        assert_eq!(conflict_slot(std::slice::from_ref(&normal), "wood", 9, &pick, &list), Some(2));
        assert_eq!(
            conflict_slot(std::slice::from_ref(&any), "wood", 9, &pick, &list),
            Some(3),
            "any quality conflicts with every one"
        );
        assert_eq!(
            conflict_slot(std::slice::from_ref(&uncommon), "wood", 9, &pick, &list),
            None,
            "an uncommon request is no conflict"
        );
    }

    /// An open dialog with a quality bar (shown) over an empty section, or over `current`, with `hand` in the hand.
    fn barred(current: Option<&Request>, hand: Option<&ItemId>) -> Open {
        Open::new(7, 1, 3, current, hand, true, &items(), &hundred)
    }

    /// Sets the bar of `o` to `spec`, as the bar's clicks do (through its own change).
    fn set_spec(o: &mut Open, spec: &Spec) {
        let spec = spec.clone();
        o.with_bar(|bar| bar.spec = spec);
    }

    #[test]
    fn a_bar_opens_on_the_request_and_a_minimum_that_is_not_free_is_0() {
        let plain = barred(Some(&request(3, "wood", 100, Some(200))), None);
        assert_eq!(
            plain.bar.as_ref().map(|b| b.spec.clone()),
            Some(Spec::from_wire(Some(&("normal".into(), "=".into()))))
        );
        assert_eq!(plain.min.text, "100", "an equal minimum is kept");
        let greater = Request { comparator: ">".into(), ..request(3, "wood", 100, Some(200)) };
        let o = barred(Some(&greater), None);
        assert_eq!(o.min.text, "0", "a request with > has no minimum");
        assert!(!o.min_on(), "and its minimum is disabled");
        assert_eq!(o.min_at, 0);
    }

    #[test]
    fn a_minimum_is_0_and_disabled_for_any_quality_and_comes_back_at_0_for_equal() {
        let mut o = barred(Some(&request(3, "wood", 100, Some(200))), None);
        set_spec(&mut o, &Spec::Any);
        assert_eq!(o.min.text, "0", "any quality sets the minimum to 0");
        assert!(!o.min_on());
        set_spec(&mut o, &Spec::from_wire(Some(&("rare".into(), "=".into()))));
        assert!(o.min_on(), "= enables the minimum again");
        assert_eq!(o.min.text, "0", "and the minimum stays 0");
        assert_eq!(o.min_at, 0);
    }

    #[test]
    fn a_plain_equal_minimum_changed_to_greater_and_back_is_0_not_100() {
        let mut o = barred(Some(&request(3, "wood", 100, Some(200))), None);
        let rare_equal = Spec::from_wire(Some(&("rare".into(), "=".into())));
        set_spec(&mut o, &Spec::Is { quality: "rare".into(), comparator: ">".into() });
        assert_eq!(o.min.text, "0");
        set_spec(&mut o, &rare_equal);
        assert_eq!(o.min.text, "0", "not 100 again");
    }

    #[test]
    fn a_maximum_drag_and_a_typed_maximum_leave_a_locked_minimum_alone() {
        let mut o = barred(Some(&request(3, "wood", 0, Some(200))), None);
        set_spec(&mut o, &Spec::Any);
        o.press_handle(false, handle_left(false, o.max_at));
        o.drag_to(handle_left(false, 6) + 3.0);
        assert_eq!(o.min.text, "0", "the maximum drag does not push the minimum");
        assert_eq!(o.min_at, 0);
        o.click_field(Field::Max);
        assert!(o.typed("500"));
        assert_eq!(o.min.text, "0", "a typed maximum leaves the minimum");
        let mut p = barred(Some(&request(3, "wood", 0, Some(200))), None);
        set_spec(&mut p, &Spec::Any);
        p.click_field(Field::Min);
        assert_eq!(p.focus, None, "the minimum's field takes no keyboard");
        p.press_handle(true, handle_left(true, 0) + 1.0);
        assert!(p.drag.is_none(), "nor its handle a drag");
    }

    #[test]
    fn the_command_sends_the_bar_s_quality_and_comparator_and_a_locked_minimum_as_0() {
        let mut o = barred(Some(&request(3, "wood", 500, Some(900))), None);
        assert_eq!(
            o.command(7),
            Some(Command::SetRequest {
                unit: 7,
                section: 1,
                slot: 3,
                item: Some("wood".into()),
                min: 500,
                max: Some(900),
                quality: Some(("normal".into(), "=".into())),
            })
        );
        set_spec(&mut o, &Spec::Any);
        assert!(
            matches!(
                o.command(7),
                Some(Command::SetRequest { min: 0, quality: Some((ref q, ref c)), .. }) if q.is_empty() && c.is_empty()
            ),
            "any quality: minimum 0 and no quality or comparator"
        );
        set_spec(&mut o, &Spec::Is { quality: "rare".into(), comparator: "≥".into() });
        assert!(
            matches!(o.command(7), Some(Command::SetRequest { min: 0, quality: Some((_, ref c)), .. }) if c.as_str() == "≥")
        );
    }

    #[test]
    fn a_hand_item_opens_with_its_own_quality_and_equal_and_no_bar_without_shown() {
        let rare = ItemId::new("iron-plate", "rare");
        let with = barred(None, Some(&rare));
        assert_eq!(with.item.as_deref(), Some("iron-plate"));
        assert_eq!(
            with.bar.as_ref().map(|b| b.spec.clone()),
            Some(Spec::Is { quality: "rare".into(), comparator: "=".into() })
        );
        assert_eq!(with.min.text, "100", "one stack");
        let without = Open::new(7, 1, 3, None, Some(&rare), false, &items(), &hundred);
        assert!(without.bar.is_none(), "no bar without shown");
    }

    #[test]
    fn an_empty_slot_with_a_bar_opens_on_any_quality_and_the_first_item_makes_it_normal_equal() {
        let mut o = barred(None, None);
        assert_eq!(o.bar.as_ref().map(|b| b.spec.clone()), Some(Spec::Any));
        assert!(!o.chosen(), "nothing chosen: the number row is disabled");
        o.choose("iron-plate", 100);
        assert_eq!(o.bar.as_ref().map(|b| b.spec.clone()), Some(Spec::from_wire(None)), "normal with =");
        assert_eq!(o.min.text, "100", "and the minimum one stack");
    }

    #[test]
    fn red_items_are_the_others_the_bar_takes_without_the_chosen_one() {
        let requests = [request(1, "iron", 5, None), request(2, "copper", 5, None)];
        let requests = [
            Request { quality: "rare".into(), comparator: "=".into(), ..requests[0].clone() },
            Request { quality: "normal".into(), comparator: "=".into(), ..requests[1].clone() },
        ];
        let list = qualities();
        let bar = |spec: Spec| Bar::new(spec);
        let any = bar(Spec::Any);
        assert_eq!(red_items(&requests, 3, None, Some(&any), &list), ["iron", "copper"], "any makes both red");
        let rare = bar(Spec::Is { quality: "rare".into(), comparator: "=".into() });
        assert_eq!(red_items(&requests, 3, None, Some(&rare), &list), ["iron"], "rare only the iron");
        let normal = bar(Spec::Is { quality: "normal".into(), comparator: "=".into() });
        assert_eq!(red_items(&requests, 3, None, Some(&normal), &list), ["copper"], "normal only the copper");
        assert_eq!(red_items(&requests, 3, Some("iron"), Some(&any), &list), ["copper"], "the chosen one is orange");
        assert_eq!(red_items(&requests, 1, None, Some(&any), &list), ["copper"], "its own slot is not another");
        assert_eq!(red_items(&requests, 3, None, None, &list), ["iron", "copper"], "without a bar, every other");
    }

    #[test]
    fn an_item_chosen_before_a_bar_change_that_conflicts_gives_the_conflict_on_confirm() {
        let it = items();
        let requests = [Request { quality: "rare".into(), comparator: "=".into(), ..request(1, "iron", 5, None) }];
        let list = qualities();
        let ctx = ctx_of(&it, &requests, &list);
        let mut o = barred(None, None);
        o.choose("iron", 100);
        assert!(matches!(o.confirm(&ctx), Outcome::Confirm(_)), "normal beside rare is no conflict");
        set_spec(&mut o, &Spec::Is { quality: "rare".into(), comparator: "=".into() });
        assert_eq!(o.item.as_deref(), Some("iron"), "the item stays chosen");
        assert_eq!(o.confirm(&ctx), Outcome::Conflict(1), "every way of confirming names the conflict");
        assert_eq!(o.enter(&ctx), Outcome::Nothing, "Return outside a field does nothing");
        o.click_field(Field::Max);
        assert_eq!(o.enter(&ctx), Outcome::Conflict(1));
    }

    #[test]
    fn a_bar_list_press_chooses_a_row_and_any_other_press_closes_the_list_only() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let it = items();
        let list = qualities();
        let ctx = ctx_of(&it, &[], &list);
        let mut o = barred(Some(&request(3, "wood", 5, Some(20))), None);
        if let Some(b) = o.bar.as_mut() {
            b.open = true;
        }
        // Row 0 (any quality) is below the grid: a left press on it chooses it and closes the list.
        let row = g.bar_layout().row(0);
        let at = (row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
        assert_eq!(o.press(&g, at, true, Instant::now(), &ctx), Outcome::Nothing);
        assert_eq!(o.bar.as_ref().map(|b| b.spec.clone()), Some(Spec::Any));
        assert!(!o.bar.as_ref().is_some_and(|b| b.open), "the list is closed");
        // A press outside the window with the list open closes the list only: the dialog stays.
        if let Some(b) = o.bar.as_mut() {
            b.open = true;
        }
        assert_eq!(o.press(&g, (5.0, 5.0), true, Instant::now(), &ctx), Outcome::Nothing, "not a close");
        assert!(!o.bar.as_ref().is_some_and(|b| b.open));
        // A right press on the list's row closes it without a change.
        if let Some(b) = o.bar.as_mut() {
            b.open = true;
        }
        assert_eq!(o.press(&g, at, false, Instant::now(), &ctx), Outcome::Nothing);
        assert_eq!(o.bar.as_ref().map(|b| b.spec.clone()), Some(Spec::Any), "unchanged");
    }

    #[test]
    fn a_quality_button_chooses_its_quality_and_the_drop_down_opens_the_list() {
        let g = geo(Shape { tab_rows: 1, rows: 3 });
        let it = items();
        let list = qualities();
        let ctx = ctx_of(&it, &[], &list);
        let mut o = barred(Some(&request(3, "wood", 5, Some(20))), None);
        let rect = g.bar_layout().quality_at(2, false);
        let at = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        assert_eq!(o.press(&g, at, true, Instant::now(), &ctx), Outcome::Nothing);
        assert_eq!(
            o.bar.as_ref().map(|b| b.spec.clone()),
            Some(Spec::Is { quality: "rare".into(), comparator: "=".into() })
        );
        let drop = g.bar_layout().dropdown();
        let at = (drop[0] + drop[2] / 2.0, drop[1] + drop[3] / 2.0);
        o.press(&g, at, true, Instant::now(), &ctx);
        assert!(o.bar.as_ref().is_some_and(|b| b.open), "the drop-down opens the list");
    }

    #[test]
    fn a_dialog_with_a_bar_is_36_higher_and_its_number_row_is_36_lower() {
        let shape = Shape { tab_rows: 1, rows: 3 };
        let plain = geo(shape);
        let barred_geo = Geometry::new([946.0, 554.0, 40.0, 40.0], (1856, 1016), 1.0, 96.0, shape, true);
        let h0 = chooser::height(shape);
        assert_eq!(barred_geo.rect[3], h0 + 100.0, "H0 + 36 + 64");
        assert_eq!(barred_geo.rect[3] - plain.rect[3], quality_bar::HEIGHT);
        // The window itself may move (it doesn't fit under the slot), so the rows are compared from the window's top.
        let from_top = |g: &Geometry, r: [f64; 4]| r[1] - g.rect[1];
        assert_eq!(
            from_top(&barred_geo, barred_geo.min_box()) - from_top(&plain, plain.min_box()),
            quality_bar::HEIGHT,
            "the number row is 36 lower"
        );
        assert_eq!(
            from_top(&barred_geo, barred_geo.green_box()) - from_top(&plain, plain.green_box()),
            quality_bar::HEIGHT
        );
        assert_eq!(from_top(&barred_geo, barred_geo.bottom()) - from_top(&plain, plain.bottom()), quality_bar::HEIGHT);
        assert_eq!(extra(true) - extra(false), quality_bar::HEIGHT);
        // The bar is under the grid: its frame starts 12 above H0.
        assert_eq!(barred_geo.bar_layout().frame()[1], barred_geo.rect[1] + (h0 - 12.0));
    }

    #[test]
    fn at_scale_1_5_the_bar_is_36_interface_pixels_higher_and_the_slider_drags_where_it_is_drawn() {
        let shape = Shape { tab_rows: 1, rows: 3 };
        let slot = [946.0, 554.0, 40.0, 40.0];
        let plain = Geometry::new(slot, (1856, 1016), 1.5, 96.0, shape, false);
        let barred_geo = Geometry::new(slot, (1856, 1016), 1.5, 96.0, shape, true);
        let h0 = chooser::height(shape);
        let k = quality_bar::HEIGHT * 1.5;
        assert_eq!(barred_geo.scale, 1.5, "the window is drawn at its scale");
        assert_eq!(barred_geo.rect[3] - plain.rect[3], k, "54 window pixels taller");
        // Rows are compared from each window's top, as the window may move to stay on the screen.
        let from_top = |g: &Geometry, r: [f64; 4]| r[1] - g.rect[1];
        let lower = |r: fn(&Geometry) -> [f64; 4]| from_top(&barred_geo, r(&barred_geo)) - from_top(&plain, r(&plain));
        assert_eq!(lower(|g| g.min_box()), k, "the number row is 54 lower");
        assert_eq!(lower(|g| g.green_box()), k);
        assert_eq!(lower(|g| g.bottom()), k);
        assert_eq!(lower(|g| g.handle(false, 4)), k, "the slider is 54 lower too");
        assert_eq!(barred_geo.bar_layout().frame()[1], barred_geo.rect[1] + (h0 - 12.0) * 1.5);
        // A press on the high handle where it is drawn, and a drag of 3 stacks, take the maximum to 7.
        let items = items();
        let qs = qualities();
        let mut o = barred(Some(&request(3, "wood", 200, Some(400))), None);
        let at = o.max_at;
        assert_eq!(at, 4);
        let h = barred_geo.handle(false, at);
        let grab = (h[0] + h[2] / 2.0, h[1] + h[3] / 2.0);
        assert_eq!(o.hit(&barred_geo, grab, &items, &qs), Some(Hit::Handle(false)), "the handle is under the mouse");
        let x = barred_geo.to_interface_x(grab.0);
        o.press_handle(false, x);
        o.drag_to(x + 3.0 * step());
        o.release();
        assert_eq!(o.max_at, at + 3, "the handle moved by 3 places");
        assert_eq!(o.max.text, "700", "and the field follows it");
        assert_eq!(o.min.text, "200", "the minimum is left alone");
    }
}
