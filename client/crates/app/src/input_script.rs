//! `--input-script`: a script of named controls and mouse positions that the client plays itself,
//! for automated play tests. The controls are the user's own keybinds (from their `config.ini`), so
//! a script presses what a player with those keybinds would press. Nothing here is game logic: the
//! script only says which controls go down and up, and where the mouse is.
//!
//! The file is JSON: `{"steps": [...]}`, where each step is one of `{"wait_ms": N}`,
//! `{"press": NAME}`, `{"release": NAME}`, `{"tap": NAME}`, `{"mouse": [X, Y]}` (world tiles),
//! `{"mouse_stays": true}`, `{"shift": BOOL}`, `{"quickbar": N}` (the mouse over slot N, 1 to 10, of the quickbar's
//! top row), `{"shortcut": NAME}` (the mouse over that button of the shortcut bar), `{"inventory": N}` and `{"trash": N}` (the mouse over slot N of the character window's main inventory or
//! its trash, while the window is open), `{"click": BUTTON}` (BUTTON is `left`, `right` or `middle`; with
//! `"with": "shift"` or `"with": "ctrl"` added to the same step, that key is held from the press to the release),
//! `{"pick": ITEM}` (the mouse over that item's cell in the open item picker, its tab open and its row in view),
//! `{"setting": NAME}` (the mouse over a part of the open inserter's or splitter's window: `use_filters`, `filter_mode`,
//! `whitelist`, `blacklist`, `hand_size`, `input_priority`, `output_priority`, `input_left`, `input_middle`, `input_right`,
//! `output_left`, `output_middle` or `output_right`; `["filter", N]` for filter slot N, `["size", N]` for the place of
//! size N on its slider, `["target", N]` for target slot N of an open turret, `["flush", N]` for flush button N (1 to 3)
//! of an open storage tank or pipe, `["system", N]` for row N of its fluid system, and `ignore-unlisted` for its
//! "Ignore unlisted targets" box), `{"recipe": NAME}` (the mouse over that recipe's cell in the crafting panel, its group's tab open and its row in
//! view), `{"craft_tab": GROUP}` (the mouse over that group's tab, while the window is open) and `{"queue": N}` (the
//! mouse over entry N, from 1, of the crafting queue),
//! `{"type": TEXT}` (the text typed one character at a time into the open search field, as a player's keys would),
//! `{"key": "escape"}` or `{"key": "return"}` (the key, as a player's key would be), `{"shot": "NAME.png"}` and
//! `{"exit": true}`. The "Set request" and "Change logistic group" dialogs (see `request.rs` and `group.rs`) take
//! `{"request_field": "min"|"max"|"confirm"}`, `{"request_slider": ["min"|"max", POSITION or null]}` (over the handle when
//! the position is null, else pressed and dragged to that place from 0 to 11), `{"group_field": "name"|"multiplier"|
//! "confirm"}` and `{"group": [NAME, "row"|"delete"]}` (the mouse over that group's row or bin; "" is the empty group).
//! `pick`, `type` and `key` work in them too.
//!
//! The quality bar of an open item picker (an inserter's or a splitter's filter, with a bar) or of the "Set request"
//! dialog takes `{"quality": NAME}` (the mouse over that quality's button), `{"comparator": "open"|"any"|SIGN}` (over
//! the bar's drop-down, or over the row of its open list: "any" is the first row, then the comparators, and the list
//! must be open) and `{"confirm": true}` (over the green button of the picker with a bar, or of "Set request").
//!
//! `shot` writes the frame drawn next, as `NAME.png` in the script's folder. NAME is a plain file name ending
//! in `.png` (no folders), or the script is refused when it is read. The file is written in the background and
//! the client waits for the writes before it quits.

use std::fmt;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use unleashed_protocol::{Role, Side};

use crate::keybinds::Control;
use crate::quality_bar;
use crate::settings::{Part, Which};

/// A key a click's step holds with the button: Shift or Ctrl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickKey {
    Shift,
    Ctrl,
}

/// Where a `comparator` step puts the mouse on a quality bar: its drop-down (`Dropdown`), or a row of its open list
/// (`Row`, from 0: "any quality" first, then the comparators in the bar's order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparatorSpot {
    Dropdown,
    Row(usize),
}

/// Where a `setting` step puts the mouse: over a part of an inserter's or a splitter's window, or over the place of a
/// hand size on its slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingSpot {
    Part(Part),
    Size(u32),
}

impl fmt::Display for SettingSpot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingSpot::Part(Part::Filter(n)) => write!(f, "filter {n}"),
            SettingSpot::Part(Part::Target(n)) => write!(f, "target {n}"),
            SettingSpot::Part(part) => match part_name(*part) {
                Some(name) => write!(f, "{name}"),
                None => write!(f, "{part:?}"),
            },
            SettingSpot::Size(n) => write!(f, "size {n}"),
        }
    }
}

/// The name a part has in a script (`use_filters`, `input_left`...), None for a part no script names.
fn part_name(part: Part) -> Option<&'static str> {
    Some(match part {
        Part::UseFilters => "use_filters",
        Part::Mode => "filter_mode",
        Part::IgnoreUnlisted => "ignore-unlisted",
        Part::ModeWord { blacklist: false } => "whitelist",
        Part::ModeWord { blacklist: true } => "blacklist",
        Part::HandSize => "hand_size",
        Part::Priority(Which::Input) => "input_priority",
        Part::Priority(Which::Output) => "output_priority",
        Part::Switch(which, side) => match (which, side) {
            (Which::Input, Side::Left) => "input_left",
            (Which::Input, Side::None) => "input_middle",
            (Which::Input, Side::Right) => "input_right",
            (Which::Output, Side::Left) => "output_left",
            (Which::Output, Side::None) => "output_middle",
            (Which::Output, Side::Right) => "output_right",
        },
        _ => return None,
    })
}

/// The part a script's name (see [`part_name`]) gives. None for any other name.
fn part_named(name: &str) -> Option<Part> {
    Some(match name {
        "use_filters" => Part::UseFilters,
        "filter_mode" => Part::Mode,
        "ignore-unlisted" => Part::IgnoreUnlisted,
        "whitelist" => Part::ModeWord { blacklist: false },
        "blacklist" => Part::ModeWord { blacklist: true },
        "hand_size" => Part::HandSize,
        "input_priority" => Part::Priority(Which::Input),
        "output_priority" => Part::Priority(Which::Output),
        "input_left" => Part::Switch(Which::Input, Side::Left),
        "input_middle" => Part::Switch(Which::Input, Side::None),
        "input_right" => Part::Switch(Which::Input, Side::Right),
        "output_left" => Part::Switch(Which::Output, Side::Left),
        "output_middle" => Part::Switch(Which::Output, Side::None),
        "output_right" => Part::Switch(Which::Output, Side::Right),
        _ => return None,
    })
}

/// The switches of a vehicle's logistics panel: the vehicle logistics checkbox ("on"), the trash unrequested checkbox
/// ("trash") and the "Add section" button ("add").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogisticsSpot {
    On,
    Trash,
    Add,
}

/// The parts of a section of a vehicle's logistics panel: its checkbox ("active"), its group's pencil ("group") and its
/// bin ("remove").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionPart {
    Active,
    Group,
    Remove,
}

/// The parts of an open "Set request" dialog a `request_field` step names: its minimum or maximum field, or its green
/// button ("confirm").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestSpot {
    Min,
    Max,
    Confirm,
}

/// The parts of an open blueprint window a `blueprint` step names: the name or its pencil, the description, the icon
/// slot N (1 to 4), the component N, the filter N, the preview's thing N, the header's new contents, copy or delete
/// buttons, the green button, the close button, and the confirmation's back or discard button. N counts from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlueprintSpot {
    Name,
    Pencil,
    Text,
    Icon(u32),
    Component(usize),
    Filter(usize),
    Thing(usize),
    NewContents,
    Copy,
    Export,
    Delete,
    Confirm,
    Close,
    Back,
    Discard,
    /// The snap to grid's tick box.
    Grid,
    /// The grid's width, height, X and Y fields, and the absolute X and Y fields.
    GridWidth,
    GridHeight,
    GridX,
    GridY,
    /// The absolute and relative radio buttons.
    Absolute,
    Relative,
    AbsoluteX,
    AbsoluteY,
}

/// The parts of an open blueprint book window a `book` step names: the header's close, pencil, copy, export and delete buttons, the
/// view buttons, the name of the last line, the delete question's back button, the dialog's name, text and confirm, the
/// library's two shelves' tabs ("my-shelf" and "game-shelf"), and the numbered parts: the dialog's icon N (1 to 4), the
/// page N and the character's main slot N (from 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookSpot {
    Close,
    Pencil,
    Copy,
    Export,
    Delete,
    Back,
    Confirm,
    List,
    Grid,
    Slots,
    Name,
    Text,
    MyShelf,
    GameShelf,
    Icon(u32),
    Page(u32),
    Main(u32),
}

/// The parts of an open string window a `string` step names: its "Copy" button (in the import window, "Paste"), its close
/// button, and the import window's "Import" button and text box. `OpenImport` opens the import window instead of moving
/// the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringSpot {
    Copy,
    Close,
    Paste,
    Import,
    Text,
    OpenImport,
}

/// The parts of an open planner window a `planner` step names: the header's close, pencil, copy, export and delete buttons, the
/// tick box, the tabs, the switches' words and the drop-down, the dialog's name, text and confirm, the current tab's
/// filter N, a mapping's side N ("from" or "to"), the character's main slot N, and, for the numbered parts, the dialog's
/// icon N (1 to 4) and the drop-down's row N (0 to 3, the list open). N counts from 1 except for the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannerSpot {
    Close,
    Pencil,
    Copy,
    Export,
    Delete,
    Trees,
    Entities,
    Tiles,
    Whitelist,
    Blacklist,
    Mode,
    ModeRow(u32),
    Confirm,
    Name,
    Text,
    Filter(u32),
    From(u32),
    To(u32),
    Icon(u32),
    Main(u32),
}

/// The parts of an open "Change logistic group" dialog a `group_field` step names: its name or multiplier field, or its
/// green button ("confirm").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSpot {
    Name,
    Multiplier,
    Confirm,
}

/// What a `group` step puts the mouse over: a group's row ("row"), or its bin ("delete").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupAct {
    Row,
    Delete,
}

impl LogisticsSpot {
    /// The word the step names it by.
    pub fn name(self) -> &'static str {
        match self {
            LogisticsSpot::On => "on",
            LogisticsSpot::Trash => "trash",
            LogisticsSpot::Add => "add",
        }
    }
}

impl SectionPart {
    /// The word the step names it by.
    pub fn name(self) -> &'static str {
        match self {
            SectionPart::Active => "active",
            SectionPart::Group => "group",
            SectionPart::Remove => "remove",
        }
    }
}

/// One step of a script.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Waits this long before the next step.
    Wait(Duration),
    /// Presses a control and holds it until a `Release`.
    Press(Control),
    /// Lets go of a control.
    Release(Control),
    /// Presses a control and lets go on the next frame.
    Tap(Control),
    /// Moves the mouse to this world position, in tiles, and keeps it there as the view moves.
    Mouse([f64; 2]),
    /// From now on the mouse keeps its place on the screen instead, as a player's does while zooming.
    MouseStays,
    /// Holds Shift (or lets it go) for the script's own input.
    Shift(bool),
    /// Puts the mouse over slot N (1 to 10) of the quickbar's top row, as a player's would be, until a `Mouse`.
    Quickbar(u32),
    /// Puts the mouse over the shortcut bar's button of this prototype name, as a player's would be. Does nothing, with
    /// an error in the log, while the bar isn't shown or has no such button.
    Shortcut(String),
    /// Puts the mouse over slot N (1 to 10) of the character window's main inventory (`Trash`: its trash), as a
    /// player's would be. Does nothing, with an error in the log, while the window isn't open.
    Inventory(u32),
    /// As `Inventory`, for the trash slots.
    Trash(u32),
    /// Puts the mouse over slot N (from 1) of the open chest window's chest. Does nothing, with an error in the log,
    /// while no chest window is open.
    Chest(u32),
    /// Puts the mouse over the open chest window's limit button. As `Chest`.
    Limit,
    /// Puts the mouse over slot N (from 1) of the open machine window's joined place of role ROLE (`input`, `output`,
    /// `fuel`, `burnt`, `modules`, `turret_ammo`, `car_ammo` or `trunk`). As `Chest`: an error in the log while no
    /// machine window is open or the place is not one of its own.
    Machine(Role, u32),
    /// Puts the mouse over the open machine window's change-recipe button. As `Chest`.
    ChangeRecipe,
    /// Puts the mouse over the open vehicle window's equipment button. As `ChangeRecipe`.
    EquipmentButton,
    /// Puts the mouse over the middle of cell (X, Y) of the open equipment window's grid (from 0, 0). Does nothing, with
    /// an error in the log, while the equipment window is not shown.
    Equipment(u32, u32),
    /// Puts the mouse over the equipment window's logistics checkbox.
    EquipmentLogistics,
    /// Puts the mouse over a switch of a vehicle's logistics panel (see [`LogisticsSpot`]).
    Logistics(LogisticsSpot),
    /// Puts the mouse over a part of section N of the vehicle's logistics panel (see [`SectionPart`]).
    Section(u32, SectionPart),
    /// Puts the mouse over slot SLOT of section N of the vehicle's logistics panel.
    Request(u32, u32),
    /// Puts the mouse over a part of the open "Set request" dialog (see [`RequestSpot`]). Does nothing, with an error in
    /// the log, while no such dialog is open.
    RequestField(RequestSpot),
    /// Moves the open "Set request" dialog's minimum (`low`) or maximum handle: with no position, the mouse goes over the
    /// handle; with one (0 to 11), the handle is pressed and dragged to that position, and let go there.
    RequestSlider { low: bool, position: Option<u32> },
    /// Puts the mouse over a part of the open blueprint window (see [`BlueprintSpot`]).
    Blueprint(BlueprintSpot),
    /// Puts the mouse over a part of the open planner window (see [`PlannerSpot`]). Does nothing, with an error in the log,
    /// while no such part is there.
    Planner(PlannerSpot),
    /// Puts the mouse over a part of the open blueprint book window (see [`BookSpot`]). Does nothing, with an error in the
    /// log, while no such part is there.
    Book(BookSpot),
    /// Puts the mouse over a part of the open string window (see [`StringSpot`]). Does nothing, with an error in the log,
    /// while the window is not open.
    String(StringSpot),
    /// Sets the script's clipboard to this text: the string windows' Copy writes it, and their Paste reads it, while a
    /// script runs (the system's clipboard is not used then).
    Clipboard(String),
    /// Puts the mouse over a part of the open "Change logistic group" dialog (see [`GroupSpot`]).
    GroupField(GroupSpot),
    /// Puts the mouse over a group's row (`row`) or bin (`delete`) in the open group dialog. The group is named NAME: ""
    /// is the empty group's row, which has no bin.
    Group(String, GroupAct),
    /// Puts the mouse over quality NAME's button of the open quality bar. Does nothing, with an error in the log, while
    /// no bar is open or the quality is not in its list.
    Quality(String),
    /// Puts the mouse over the quality bar's drop-down or a row of its open list (see [`ComparatorSpot`]). A row needs
    /// the list open: otherwise an error in the log, and the mouse stays.
    Comparator(ComparatorSpot),
    /// Puts the mouse over the green button of the item picker with a quality bar, or of the "Set request" dialog.
    Confirm,
    /// Puts the mouse over a part of the open inserter's or splitter's window, or over a size's place on its slider. Does
    /// nothing, with an error in the log, while no such window is open or it has no such part.
    Setting(SettingSpot),
    /// Puts the mouse over the crafting panel's cell of recipe NAME, as a player's would be. Does nothing, with an error
    /// in the log, unless the window is open, the recipe's group is open and its row is in view.
    Recipe(String),
    /// Puts the mouse over the item picker's cell of item NAME, its group's tab open and its row in view. Does nothing,
    /// with an error in the log, unless a picker is open and lists the item in view.
    Pick(String),
    /// Puts the mouse over the crafting panel's tab of group NAME, while the window is open.
    CraftTab(String),
    /// Puts the mouse over the crafting queue's entry N (from 1), as a player's would be.
    Queue(u32),
    /// Presses a mouse button and lets it go on the next frame, as a `Tap` does for a control. With a key, that key
    /// is held from the press to the release.
    Click(MouseButton, Option<ClickKey>),
    /// Presses a mouse button, holding a key if the click has one. Handed out for a `Click`.
    MouseDown(MouseButton, Option<ClickKey>),
    /// Lets a mouse button go. Handed out for a `Click`, on the frame after its `MouseDown`.
    MouseUp(MouseButton),
    /// Types this text into the open search field, one character at a time. Logs an error, and types nothing, while
    /// the keyboard isn't in the field.
    Type(String),
    /// Presses Escape, as a player's key would: it goes to the search field while the keyboard is in it, else to
    /// the window. Only Escape is read from a script.
    Key(KeyCode),
    /// Writes the frame drawn next to the script, as this plain `.png` file name.
    Shot(String),
    /// Ends the client.
    Exit,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Wait(d) => write!(f, "wait {} ms", d.as_millis()),
            Step::Press(c) => write!(f, "press {}", c.name()),
            Step::Release(c) => write!(f, "release {}", c.name()),
            Step::Tap(c) => write!(f, "tap {}", c.name()),
            Step::Mouse([x, y]) => write!(f, "mouse {x},{y}"),
            Step::MouseStays => write!(f, "mouse stays"),
            Step::Shift(on) => write!(f, "shift {}", if *on { "on" } else { "off" }),
            Step::Quickbar(slot) => write!(f, "quickbar {slot}"),
            Step::Shortcut(name) => write!(f, "shortcut {name}"),
            Step::Inventory(slot) => write!(f, "inventory {slot}"),
            Step::Trash(slot) => write!(f, "trash {slot}"),
            Step::Chest(slot) => write!(f, "chest {slot}"),
            Step::Limit => write!(f, "limit"),
            Step::Machine(role, slot) => write!(f, "machine {} {slot}", role.name()),
            Step::ChangeRecipe => write!(f, "change_recipe"),
            Step::EquipmentButton => write!(f, "equipment_button"),
            Step::Equipment(x, y) => write!(f, "equipment {x} {y}"),
            Step::EquipmentLogistics => write!(f, "equipment_logistics"),
            Step::Logistics(spot) => write!(f, "logistics {}", spot.name()),
            Step::Section(n, part) => write!(f, "section {n} {}", part.name()),
            Step::Request(n, slot) => write!(f, "request {n} {slot}"),
            Step::Setting(spot) => write!(f, "setting {spot}"),
            Step::Recipe(name) => write!(f, "recipe {name}"),
            Step::Pick(name) => write!(f, "pick {name}"),
            Step::CraftTab(group) => write!(f, "craft_tab {group}"),
            Step::Queue(slot) => write!(f, "queue {slot}"),
            Step::Type(text) => write!(f, "type {text:?}"),
            Step::Key(KeyCode::Enter) => write!(f, "key return"),
            Step::Key(_) => write!(f, "key escape"),
            Step::RequestField(spot) => write!(f, "request_field {}", request_spot_name(*spot)),
            Step::RequestSlider { low, position } => {
                let part = if *low { "min" } else { "max" };
                match position {
                    Some(p) => write!(f, "request_slider {part} {p}"),
                    None => write!(f, "request_slider {part} over"),
                }
            }
            Step::Blueprint(spot) => write!(f, "blueprint {}", blueprint_spot_name(*spot)),
            Step::Planner(spot) => write!(f, "planner {}", planner_spot_name(*spot)),
            Step::Book(spot) => write!(f, "book {}", book_spot_name(*spot)),
            Step::String(spot) => write!(f, "string {}", string_spot_name(*spot)),
            Step::Clipboard(text) => write!(f, "clipboard {text:?}"),
            Step::GroupField(spot) => write!(f, "group_field {}", group_spot_name(*spot)),
            Step::Quality(name) => write!(f, "quality {name}"),
            Step::Comparator(ComparatorSpot::Dropdown) => write!(f, "comparator open"),
            Step::Comparator(ComparatorSpot::Row(0)) => write!(f, "comparator any"),
            Step::Comparator(ComparatorSpot::Row(row)) => {
                write!(f, "comparator {}", quality_bar::COMPARATORS.get(row - 1).unwrap_or(&"?"))
            }
            Step::Confirm => write!(f, "confirm"),
            Step::Group(name, act) => {
                let act = if *act == GroupAct::Row { "row" } else { "delete" };
                write!(f, "group {name:?} {act}")
            }
            Step::Click(b, key) => write!(f, "click {}{}", button_name(*b), key_suffix(*key)),
            Step::MouseDown(b, key) => write!(f, "press {} mouse button{}", button_name(*b), key_suffix(*key)),
            Step::MouseUp(b) => write!(f, "release {} mouse button", button_name(*b)),
            Step::Shot(name) => write!(f, "shot {name}"),
            Step::Exit => write!(f, "exit"),
        }
    }
}

/// A mouse button's name in a script (`left`, `right` or `middle`).
fn button_name(b: MouseButton) -> &'static str {
    match b {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
        _ => "other",
    }
}

/// The text a click's key adds to its name in the log: " with shift", or nothing.
fn key_suffix(key: Option<ClickKey>) -> &'static str {
    match key {
        None => "",
        Some(ClickKey::Shift) => " with shift",
        Some(ClickKey::Ctrl) => " with ctrl",
    }
}

/// A parsed script, played a few steps at a time by `due`.
pub struct Script {
    steps: Vec<Step>,
    /// The index of the next step to hand out.
    next: usize,
    /// The time a wait ends, once a wait is reached.
    wait_until: Option<Instant>,
    /// The step that lets go of a tap or click, handed out on the next call.
    pending_release: Option<Step>,
}

impl Script {
    /// Parses `{"steps": [...]}`. An unknown control name or step shape is an error that names the
    /// step's index.
    pub fn parse(text: &str) -> Result<Script> {
        let root: Value = serde_json::from_str(text).context("the script isn't JSON")?;
        let list = root.get("steps").and_then(Value::as_array).context("the script needs a \"steps\" list")?;
        let steps = list
            .iter()
            .enumerate()
            .map(|(i, v)| parse_step(v).with_context(|| format!("step {i}")))
            .collect::<Result<Vec<_>>>()?;
        Ok(Script { steps, next: 0, wait_until: None, pending_release: None })
    }

    /// The steps to apply at `now`: each step from the next one up to (not including) a wait whose
    /// deadline hasn't come. A wait's deadline is set when the wait is reached. A `Tap(c)` is returned
    /// as `Press(c)`, and `Release(c)` is returned first on the following call; a `Click(b)` is likewise
    /// `MouseDown(b, key)`, then `MouseUp(b)`. Empty once all are done.
    pub fn due(&mut self, now: Instant) -> Vec<Step> {
        let mut out = Vec::new();
        if let Some(step) = self.pending_release.take() {
            out.push(step);
        }
        if let Some(until) = self.wait_until {
            if now < until {
                return out;
            }
            self.wait_until = None;
        }
        while let Some(step) = self.steps.get(self.next) {
            self.next += 1;
            match *step {
                Step::Wait(d) => {
                    self.wait_until = Some(now + d);
                    break;
                }
                Step::Tap(c) => {
                    out.push(Step::Press(c));
                    self.pending_release = Some(Step::Release(c));
                    break;
                }
                Step::Click(b, key) => {
                    out.push(Step::MouseDown(b, key));
                    self.pending_release = Some(Step::MouseUp(b));
                    break;
                }
                ref other => out.push(other.clone()),
            }
        }
        out
    }

    /// Whether every step has been handed out, with any wait and tap or click release finished.
    pub fn done(&self) -> bool {
        self.next >= self.steps.len() && self.pending_release.is_none() && self.wait_until.is_none()
    }
}

/// Reads a click: its button's name, and the key it holds (`with`, if the step has one).
fn parse_click(button: &Value, with: Option<&Value>) -> Result<Step> {
    let name = button.as_str().context("click needs left, right or middle")?;
    let button = match name {
        "left" => MouseButton::Left,
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        _ => bail!("click needs left, right or middle, not {name:?}"),
    };
    let key = match with {
        None => None,
        Some(value) => Some(match value.as_str() {
            Some("shift") => ClickKey::Shift,
            Some("ctrl") => ClickKey::Ctrl,
            _ => bail!("with needs shift or ctrl, not {value}"),
        }),
    };
    Ok(Step::Click(button, key))
}

/// A character window slot's number (from 1): the value of an `inventory` or `trash` step.
/// The switch a `logistics` step names: "on", "trash" or "add".
fn logistics_spot(value: &Value) -> Result<LogisticsSpot> {
    match value.as_str() {
        Some("on") => Ok(LogisticsSpot::On),
        Some("trash") => Ok(LogisticsSpot::Trash),
        Some("add") => Ok(LogisticsSpot::Add),
        _ => bail!("logistics needs \"on\", \"trash\" or \"add\""),
    }
}

/// The part a `section` step names: "active", "group" or "remove".
fn section_part(value: &Value) -> Result<SectionPart> {
    match value.as_str() {
        Some("active") => Ok(SectionPart::Active),
        Some("group") => Ok(SectionPart::Group),
        Some("remove") => Ok(SectionPart::Remove),
        _ => bail!("a section's part is \"active\", \"group\" or \"remove\""),
    }
}

/// A `request_field` step's part: "min", "max" or "confirm".
fn request_spot(value: &Value) -> Result<RequestSpot> {
    match value.as_str() {
        Some("min") => Ok(RequestSpot::Min),
        Some("max") => Ok(RequestSpot::Max),
        Some("confirm") => Ok(RequestSpot::Confirm),
        _ => bail!("request_field needs \"min\", \"max\" or \"confirm\""),
    }
}

/// A `blueprint` step's part: a word, and for the icon, component and filter a number from 1 after it ("icon 2").
fn blueprint_spot(value: &Value) -> Result<BlueprintSpot> {
    let text = value.as_str().context("blueprint needs a part's name")?;
    let mut words = text.split_whitespace();
    let word = words.next().unwrap_or("");
    let number = match words.next() {
        Some(n) => Some(n.parse::<usize>().ok().filter(|n| *n >= 1).context("blueprint needs a number from 1")?),
        None => None,
    };
    Ok(match (word, number) {
        ("name", None) => BlueprintSpot::Name,
        ("pencil", None) => BlueprintSpot::Pencil,
        ("text", None) => BlueprintSpot::Text,
        ("icon", Some(n)) if n <= 4 => BlueprintSpot::Icon(n as u32),
        ("component", Some(n)) => BlueprintSpot::Component(n - 1),
        ("filter", Some(n)) => BlueprintSpot::Filter(n - 1),
        ("thing", Some(n)) => BlueprintSpot::Thing(n - 1),
        ("new-contents", None) => BlueprintSpot::NewContents,
        ("copy", None) => BlueprintSpot::Copy,
        ("export", None) => BlueprintSpot::Export,
        ("delete", None) => BlueprintSpot::Delete,
        ("confirm", None) => BlueprintSpot::Confirm,
        ("close", None) => BlueprintSpot::Close,
        ("back", None) => BlueprintSpot::Back,
        ("discard", None) => BlueprintSpot::Discard,
        ("grid", None) => BlueprintSpot::Grid,
        ("grid-width", None) => BlueprintSpot::GridWidth,
        ("grid-height", None) => BlueprintSpot::GridHeight,
        ("grid-x", None) => BlueprintSpot::GridX,
        ("grid-y", None) => BlueprintSpot::GridY,
        ("absolute", None) => BlueprintSpot::Absolute,
        ("relative", None) => BlueprintSpot::Relative,
        ("absolute-x", None) => BlueprintSpot::AbsoluteX,
        ("absolute-y", None) => BlueprintSpot::AbsoluteY,
        _ => bail!(
            "blueprint needs name, pencil, text, icon N (1 to 4), component N, filter N, thing N, new-contents, copy, \
             export, delete, confirm, close, back, discard, grid, grid-width, grid-height, grid-x, grid-y, absolute, relative, \
             absolute-x or absolute-y"
        ),
    })
}

/// The words a blueprint part is named by in the log (its number after it, where it has one).
fn blueprint_spot_name(spot: BlueprintSpot) -> String {
    match spot {
        BlueprintSpot::Name => "name".into(),
        BlueprintSpot::Pencil => "pencil".into(),
        BlueprintSpot::Text => "text".into(),
        BlueprintSpot::Icon(n) => format!("icon {n}"),
        BlueprintSpot::Component(i) => format!("component {}", i + 1),
        BlueprintSpot::Filter(i) => format!("filter {}", i + 1),
        BlueprintSpot::Thing(i) => format!("thing {}", i + 1),
        BlueprintSpot::NewContents => "new-contents".into(),
        BlueprintSpot::Copy => "copy".into(),
        BlueprintSpot::Export => "export".into(),
        BlueprintSpot::Delete => "delete".into(),
        BlueprintSpot::Confirm => "confirm".into(),
        BlueprintSpot::Close => "close".into(),
        BlueprintSpot::Back => "back".into(),
        BlueprintSpot::Discard => "discard".into(),
        BlueprintSpot::Grid => "grid".into(),
        BlueprintSpot::GridWidth => "grid-width".into(),
        BlueprintSpot::GridHeight => "grid-height".into(),
        BlueprintSpot::GridX => "grid-x".into(),
        BlueprintSpot::GridY => "grid-y".into(),
        BlueprintSpot::Absolute => "absolute".into(),
        BlueprintSpot::Relative => "relative".into(),
        BlueprintSpot::AbsoluteX => "absolute-x".into(),
        BlueprintSpot::AbsoluteY => "absolute-y".into(),
    }
}

/// A `planner` step's part: a word ("close", "pencil", "copy", "export", "delete", "trees", "entities", "tiles", "whitelist",
/// "blacklist", "mode", "confirm", "name" or "text"), or a pair `["word", N]`: "mode" with the drop-down's row 0 to 3,
/// "filter", "from", "to" and "main" with a number from 1, and "icon" with 1 to 4.
fn planner_spot(value: &Value) -> Result<PlannerSpot> {
    let (word, number) = match value {
        Value::String(word) => (word.as_str(), None),
        Value::Array(pair) => match pair.as_slice() {
            [Value::String(word), n] => {
                (word.as_str(), Some(n.as_u64().context("planner needs a number after its part's name")?))
            }
            _ => bail!("planner's pair is [\"part\", N]"),
        },
        _ => bail!("planner needs a part's name"),
    };
    Ok(match (word, number) {
        ("close", None) => PlannerSpot::Close,
        ("pencil", None) => PlannerSpot::Pencil,
        ("copy", None) => PlannerSpot::Copy,
        ("export", None) => PlannerSpot::Export,
        ("delete", None) => PlannerSpot::Delete,
        ("trees", None) => PlannerSpot::Trees,
        ("entities", None) => PlannerSpot::Entities,
        ("tiles", None) => PlannerSpot::Tiles,
        ("whitelist", None) => PlannerSpot::Whitelist,
        ("blacklist", None) => PlannerSpot::Blacklist,
        ("mode", None) => PlannerSpot::Mode,
        ("mode", Some(n)) if n <= 3 => PlannerSpot::ModeRow(n as u32),
        ("confirm", None) => PlannerSpot::Confirm,
        ("name", None) => PlannerSpot::Name,
        ("text", None) => PlannerSpot::Text,
        ("filter", Some(n)) if n >= 1 => PlannerSpot::Filter(n as u32),
        ("from", Some(n)) if n >= 1 => PlannerSpot::From(n as u32),
        ("to", Some(n)) if n >= 1 => PlannerSpot::To(n as u32),
        ("icon", Some(n)) if (1..=4).contains(&n) => PlannerSpot::Icon(n as u32),
        ("main", Some(n)) if n >= 1 => PlannerSpot::Main(n as u32),
        _ => bail!(
            "planner needs close, pencil, copy, export, delete, trees, entities, tiles, whitelist, blacklist, mode, confirm, \
             name or text, or [\"mode\", 0 to 3], [\"filter\", N], [\"from\", N], [\"to\", N], [\"icon\", 1 to 4] or \
             [\"main\", N]"
        ),
    })
}

/// The words a planner part is named by in the log (its number after it, where it has one).
fn planner_spot_name(spot: PlannerSpot) -> String {
    match spot {
        PlannerSpot::Close => "close".into(),
        PlannerSpot::Pencil => "pencil".into(),
        PlannerSpot::Copy => "copy".into(),
        PlannerSpot::Export => "export".into(),
        PlannerSpot::Delete => "delete".into(),
        PlannerSpot::Trees => "trees".into(),
        PlannerSpot::Entities => "entities".into(),
        PlannerSpot::Tiles => "tiles".into(),
        PlannerSpot::Whitelist => "whitelist".into(),
        PlannerSpot::Blacklist => "blacklist".into(),
        PlannerSpot::Mode => "mode".into(),
        PlannerSpot::ModeRow(n) => format!("mode {n}"),
        PlannerSpot::Confirm => "confirm".into(),
        PlannerSpot::Name => "name".into(),
        PlannerSpot::Text => "text".into(),
        PlannerSpot::Filter(n) => format!("filter {n}"),
        PlannerSpot::From(n) => format!("from {n}"),
        PlannerSpot::To(n) => format!("to {n}"),
        PlannerSpot::Icon(n) => format!("icon {n}"),
        PlannerSpot::Main(n) => format!("main {n}"),
    }
}

/// A `book` step's part: a word ("close", "pencil", "copy", "export", "delete", "back", "confirm", "list", "grid", "slots", "name",
/// "text", "my-shelf" or "game-shelf"), or a pair `["word", N]`: "icon" with 1 to 4, and "page" and "main" with a number from 1.
fn book_spot(value: &Value) -> Result<BookSpot> {
    let (word, number) = match value {
        Value::String(word) => (word.as_str(), None),
        Value::Array(pair) => match pair.as_slice() {
            [Value::String(word), n] => {
                (word.as_str(), Some(n.as_u64().context("book needs a number after its part's name")?))
            }
            _ => bail!("book's pair is [\"part\", N]"),
        },
        _ => bail!("book needs a part's name"),
    };
    Ok(match (word, number) {
        ("close", None) => BookSpot::Close,
        ("pencil", None) => BookSpot::Pencil,
        ("copy", None) => BookSpot::Copy,
        ("export", None) => BookSpot::Export,
        ("delete", None) => BookSpot::Delete,
        ("back", None) => BookSpot::Back,
        ("confirm", None) => BookSpot::Confirm,
        ("list", None) => BookSpot::List,
        ("grid", None) => BookSpot::Grid,
        ("slots", None) => BookSpot::Slots,
        ("name", None) => BookSpot::Name,
        ("text", None) => BookSpot::Text,
        ("my-shelf", None) => BookSpot::MyShelf,
        ("game-shelf", None) => BookSpot::GameShelf,
        ("icon", Some(n)) if (1..=4).contains(&n) => BookSpot::Icon(n as u32),
        ("page", Some(n)) if n >= 1 => BookSpot::Page(n as u32),
        ("main", Some(n)) if n >= 1 => BookSpot::Main(n as u32),
        _ => bail!(
            "book needs close, pencil, copy, export, delete, back, confirm, list, grid, slots, name, text, my-shelf or \
             game-shelf, or [\"icon\", 1 to 4], [\"page\", N] or [\"main\", N]"
        ),
    })
}

/// The words a book part is named by in the log (its number after it, where it has one).
fn book_spot_name(spot: BookSpot) -> String {
    match spot {
        BookSpot::Close => "close".into(),
        BookSpot::Pencil => "pencil".into(),
        BookSpot::Copy => "copy".into(),
        BookSpot::Export => "export".into(),
        BookSpot::Delete => "delete".into(),
        BookSpot::Back => "back".into(),
        BookSpot::Confirm => "confirm".into(),
        BookSpot::List => "list".into(),
        BookSpot::Grid => "grid".into(),
        BookSpot::Slots => "slots".into(),
        BookSpot::Name => "name".into(),
        BookSpot::Text => "text".into(),
        BookSpot::MyShelf => "my-shelf".into(),
        BookSpot::GameShelf => "game-shelf".into(),
        BookSpot::Icon(n) => format!("icon {n}"),
        BookSpot::Page(n) => format!("page {n}"),
        BookSpot::Main(n) => format!("main {n}"),
    }
}

/// A `string` step's part: "copy", "close", "paste", "import", "text" or "open-import".
fn string_spot(value: &Value) -> Result<StringSpot> {
    Ok(match value.as_str() {
        Some("copy") => StringSpot::Copy,
        Some("close") => StringSpot::Close,
        Some("paste") => StringSpot::Paste,
        Some("import") => StringSpot::Import,
        Some("text") => StringSpot::Text,
        Some("open-import") => StringSpot::OpenImport,
        _ => bail!("string needs copy, close, paste, import, text or open-import, not {value}"),
    })
}

/// The word a string window's part is named by in the log.
fn string_spot_name(spot: StringSpot) -> &'static str {
    match spot {
        StringSpot::Copy => "copy",
        StringSpot::Close => "close",
        StringSpot::Paste => "paste",
        StringSpot::Import => "import",
        StringSpot::Text => "text",
        StringSpot::OpenImport => "open-import",
    }
}

/// A `group_field` step's part: "name", "multiplier" or "confirm".
fn group_spot(value: &Value) -> Result<GroupSpot> {
    match value.as_str() {
        Some("name") => Ok(GroupSpot::Name),
        Some("multiplier") => Ok(GroupSpot::Multiplier),
        Some("confirm") => Ok(GroupSpot::Confirm),
        _ => bail!("group_field needs \"name\", \"multiplier\" or \"confirm\""),
    }
}

/// The word a request part is named by in the log.
fn request_spot_name(spot: RequestSpot) -> &'static str {
    match spot {
        RequestSpot::Min => "min",
        RequestSpot::Max => "max",
        RequestSpot::Confirm => "confirm",
    }
}

/// The word a group part is named by in the log.
fn group_spot_name(spot: GroupSpot) -> &'static str {
    match spot {
        GroupSpot::Name => "name",
        GroupSpot::Multiplier => "multiplier",
        GroupSpot::Confirm => "confirm",
    }
}

fn window_slot(value: &Value, what: &str) -> Result<u32> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n >= 1)
        .with_context(|| format!("{what} needs a slot number from 1"))
}

/// A name given as a string (a recipe's or a group's): the value of a `recipe` or `craft_tab` step.
fn name_of(value: &Value, what: &str) -> Result<String> {
    let name = value.as_str().with_context(|| format!("{what} needs a name"))?;
    if name.is_empty() {
        bail!("{what} needs a name");
    }
    Ok(name.to_string())
}

/// Reads one step: an object with one key, or a click with its `with` key.
fn parse_step(v: &Value) -> Result<Step> {
    let obj = v.as_object().context("a step is an object with one key")?;
    if obj.len() == 2
        && let (Some(button), Some(with)) = (obj.get("click"), obj.get("with"))
    {
        return parse_click(button, Some(with));
    }
    let mut pairs = obj.iter();
    let (Some((key, value)), None) = (pairs.next(), pairs.next()) else {
        bail!("a step has one key, such as {{\"press\": NAME}}");
    };
    let control = |value: &Value| -> Result<Control> {
        let name = value.as_str().with_context(|| format!("{key} needs a control name"))?;
        Control::from_name(name).with_context(|| format!("unknown control {name:?}"))
    };
    Ok(match key.as_str() {
        "wait_ms" => {
            let ms = value.as_u64().context("wait_ms needs a whole number of milliseconds")?;
            Step::Wait(Duration::from_millis(ms))
        }
        "press" => Step::Press(control(value)?),
        "release" => Step::Release(control(value)?),
        "tap" => Step::Tap(control(value)?),
        "mouse" => {
            let xy = value.as_array().filter(|a| a.len() == 2).context("mouse needs [X, Y]")?;
            let coord = |v: &Value| v.as_f64().context("mouse needs [X, Y] numbers");
            Step::Mouse([coord(&xy[0])?, coord(&xy[1])?])
        }
        "mouse_stays" => {
            if value.as_bool() != Some(true) {
                bail!("mouse_stays needs true");
            }
            Step::MouseStays
        }
        "shift" => Step::Shift(value.as_bool().context("shift needs true or false")?),
        "quickbar" => {
            let slot = value.as_u64().filter(|n| (1..=10).contains(n)).context("quickbar needs a slot from 1 to 10")?;
            Step::Quickbar(slot as u32)
        }
        "shortcut" => {
            let name = value.as_str().filter(|n| !n.is_empty()).context("shortcut needs a button's name")?;
            Step::Shortcut(name.to_string())
        }
        "click" => parse_click(value, None)?,
        "inventory" => Step::Inventory(window_slot(value, "inventory")?),
        "trash" => Step::Trash(window_slot(value, "trash")?),
        "chest" => Step::Chest(window_slot(value, "chest")?),
        "limit" => {
            if value.as_bool() != Some(true) {
                bail!("limit needs true");
            }
            Step::Limit
        }
        "machine" => {
            let pair = value.as_array().filter(|a| a.len() == 2).context("machine needs [ROLE, N]")?;
            let role = match pair[0].as_str() {
                Some("input") => Role::Input,
                Some("output") => Role::Output,
                Some("fuel") => Role::Fuel,
                Some("burnt") => Role::Burnt,
                Some("modules") => Role::Modules,
                Some("turret_ammo") => Role::TurretAmmo,
                Some("car_ammo") => Role::CarAmmo,
                Some("trunk") => Role::Trunk,
                _ => bail!("machine needs a role: input, output, fuel, burnt, modules, turret_ammo, car_ammo or trunk"),
            };
            Step::Machine(role, window_slot(&pair[1], "machine")?)
        }
        "change_recipe" => {
            if value.as_bool() != Some(true) {
                bail!("change_recipe needs true");
            }
            Step::ChangeRecipe
        }
        "equipment_button" | "equipment_logistics" => {
            if value.as_bool() != Some(true) {
                bail!("equipment_button and equipment_logistics need true");
            }
            if key == "equipment_button" { Step::EquipmentButton } else { Step::EquipmentLogistics }
        }
        "equipment" => {
            let pair = value.as_array().filter(|a| a.len() == 2).context("equipment needs [X, Y]")?;
            let cell =
                |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).context("equipment needs [X, Y] from 0");
            Step::Equipment(cell(&pair[0])?, cell(&pair[1])?)
        }
        "logistics" => Step::Logistics(logistics_spot(value)?),
        "section" => {
            let pair = value
                .as_array()
                .filter(|a| a.len() == 2)
                .context("section needs [N, \"active\"|\"group\"|\"remove\"]")?;
            Step::Section(window_slot(&pair[0], "section")?, section_part(&pair[1])?)
        }
        "request" => {
            let pair = value.as_array().filter(|a| a.len() == 2).context("request needs [SECTION, SLOT]")?;
            Step::Request(window_slot(&pair[0], "request")?, window_slot(&pair[1], "request")?)
        }
        "request_field" => Step::RequestField(request_spot(value)?),
        "request_slider" => {
            let pair = value
                .as_array()
                .filter(|a| a.len() == 2)
                .context("request_slider needs [\"min\"|\"max\", POSITION or null]")?;
            let low = match pair[0].as_str() {
                Some("min") => true,
                Some("max") => false,
                _ => bail!("request_slider needs \"min\" or \"max\""),
            };
            let position = match &pair[1] {
                Value::Null => None,
                v => Some(
                    v.as_u64()
                        .filter(|p| *p <= 11)
                        .context("request_slider's position is a place from 0 to 11, or null")?
                        as u32,
                ),
            };
            Step::RequestSlider { low, position }
        }
        "blueprint" => Step::Blueprint(blueprint_spot(value)?),
        "planner" => Step::Planner(planner_spot(value)?),
        "book" => Step::Book(book_spot(value)?),
        "string" => Step::String(string_spot(value)?),
        "clipboard" => Step::Clipboard(value.as_str().context("clipboard needs the text")?.to_string()),
        "group_field" => Step::GroupField(group_spot(value)?),
        "group" => {
            let pair = value.as_array().filter(|a| a.len() == 2).context("group needs [NAME, \"row\"|\"delete\"]")?;
            let name = pair[0].as_str().context("group needs the group's name (\"\" for the empty one)")?;
            let act = match pair[1].as_str() {
                Some("row") => GroupAct::Row,
                Some("delete") => GroupAct::Delete,
                _ => bail!("group needs \"row\" or \"delete\""),
            };
            Step::Group(name.to_string(), act)
        }
        "quality" => Step::Quality(name_of(value, "quality")?),
        "comparator" => Step::Comparator(comparator_spot(value)?),
        "confirm" => {
            if value.as_bool() != Some(true) {
                bail!("confirm needs true");
            }
            Step::Confirm
        }
        "setting" => Step::Setting(setting_spot(value)?),
        "recipe" => Step::Recipe(name_of(value, "recipe")?),
        "pick" => Step::Pick(name_of(value, "pick")?),
        "craft_tab" => Step::CraftTab(name_of(value, "craft_tab")?),
        "queue" => Step::Queue(window_slot(value, "queue")?),
        "type" => Step::Type(value.as_str().context("type needs the text to type")?.to_string()),
        "key" => match value.as_str() {
            Some("escape") => Step::Key(KeyCode::Escape),
            Some("return") => Step::Key(KeyCode::Enter),
            _ => bail!("key needs escape or return, not {value}"),
        },
        "shot" => Step::Shot(png_name(value)?),
        "exit" => {
            if value.as_bool() != Some(true) {
                bail!("exit needs true");
            }
            Step::Exit
        }
        other => bail!("unknown step {other:?}"),
    })
}

/// A `comparator` step's value: "open" (the drop-down), "any" (the list's first row) or one of the comparators' signs.
/// Any other value is refused when the script is read.
fn comparator_spot(value: &Value) -> Result<ComparatorSpot> {
    let text = value.as_str().context("comparator needs open, any or a comparator's sign")?;
    match text {
        "open" => Ok(ComparatorSpot::Dropdown),
        "any" => Ok(ComparatorSpot::Row(0)),
        _ => match quality_bar::COMPARATORS.iter().position(|sign| *sign == text) {
            Some(index) => Ok(ComparatorSpot::Row(index + 1)),
            None => bail!("comparator needs open, any or one of {:?}, not {text:?}", quality_bar::COMPARATORS),
        },
    }
}

/// A `setting` step's value: a part's name (see [`part_named`]), or `["filter", N]`, `["size", N]`, `["target", N]`,
/// `["flush", N]` (N from 1 to 3) or `["system", N]` with N from 1.
fn setting_spot(value: &Value) -> Result<SettingSpot> {
    if let Some(pair) = value.as_array() {
        let [name, n] = pair.as_slice() else {
            bail!("setting needs a name, or [\"filter\", \"size\", \"target\", \"flush\" or \"system\", N]");
        };
        let n = window_slot(n, "setting")?;
        return match name.as_str() {
            Some("filter") => Ok(SettingSpot::Part(Part::Filter(n))),
            Some("size") => Ok(SettingSpot::Size(n)),
            Some("target") => Ok(SettingSpot::Part(Part::Target(n))),
            Some("flush") if (1..=3).contains(&n) => Ok(SettingSpot::Part(Part::Flush(n))),
            Some("system") => Ok(SettingSpot::Part(Part::SystemFluid(n))),
            _ => bail!("setting needs filter, size, target, flush (1 to 3) or system with a number, not {name}"),
        };
    }
    let name = value
        .as_str()
        .context("setting needs a name, or [\"filter\", \"size\", \"target\", \"flush\" or \"system\", N]")?;
    let part = part_named(name).with_context(|| format!("unknown setting {name:?}"))?;
    Ok(SettingSpot::Part(part))
}

/// A screenshot's file name: a plain name ending in `.png`, with a stem, and no folders in it. Anything else is
/// refused when the script is read.
fn png_name(value: &Value) -> Result<String> {
    let name = value.as_str().context("shot needs a file name")?;
    let plain = !name.contains(['/', '\\']) && name.len() > ".png".len() && name.ends_with(".png") && name != "..";
    if !plain {
        bail!("shot needs a plain file name ending in .png (no folders), not {name:?}");
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_names_a_plain_png_file() {
        let script = Script::parse(r#"{"steps": [{"shot": "after-shot.png"}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Shot("after-shot.png".into())]);
        assert_eq!(Step::Shot("a.png".into()).to_string(), "shot a.png");
    }

    #[test]
    fn a_setting_names_a_part_a_filter_or_a_size() {
        let script = Script::parse(
            r#"{"steps": [{"setting": "use_filters"}, {"setting": ["filter", 2]}, {"setting": ["size", 3]},
                {"setting": "input_middle"}, {"setting": "filter_mode"}]}"#,
        )
        .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Setting(SettingSpot::Part(Part::UseFilters)),
                Step::Setting(SettingSpot::Part(Part::Filter(2))),
                Step::Setting(SettingSpot::Size(3)),
                Step::Setting(SettingSpot::Part(Part::Switch(Which::Input, Side::None))),
                Step::Setting(SettingSpot::Part(Part::Mode)),
            ]
        );
        assert_eq!(Step::Setting(SettingSpot::Part(Part::Filter(2))).to_string(), "setting filter 2");
        assert_eq!(Step::Setting(SettingSpot::Size(3)).to_string(), "setting size 3");
        assert_eq!(Step::Setting(SettingSpot::Part(Part::UseFilters)).to_string(), "setting use_filters");
    }

    #[test]
    fn a_setting_names_a_turret_s_target_or_its_checkbox() {
        let script =
            Script::parse(r#"{"steps": [{"setting": ["target", 3]}, {"setting": "ignore-unlisted"}]}"#).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Setting(SettingSpot::Part(Part::Target(3))),
                Step::Setting(SettingSpot::Part(Part::IgnoreUnlisted)),
            ]
        );
        assert_eq!(Step::Setting(SettingSpot::Part(Part::Target(3))).to_string(), "setting target 3");
        assert_eq!(Step::Setting(SettingSpot::Part(Part::IgnoreUnlisted)).to_string(), "setting ignore-unlisted");
        let err = Script::parse(r#"{"steps": [{"setting": ["target", 0]}]}"#).err();
        assert!(err.is_some(), "a target from 1");
    }

    #[test]
    fn a_setting_names_a_tank_s_flush_button_or_system_row() {
        let script = Script::parse(r#"{"steps": [{"setting": ["flush", 2]}, {"setting": ["system", 4]}]}"#).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Setting(SettingSpot::Part(Part::Flush(2))),
                Step::Setting(SettingSpot::Part(Part::SystemFluid(4))),
            ]
        );
        for bad in [r#"["flush", 4]"#, r#"["flush", 0]"#, r#"["system", 0]"#] {
            let text = format!(r#"{{"steps": [{{"setting": {bad}}}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} is refused");
        }
    }

    #[test]
    fn a_bad_setting_is_refused_when_the_script_is_read() {
        for bad in [r#""nope""#, r#"["filter", 0]"#, r#"["size", 0]"#, r#"["other", 1]"#, "3", r#"["size"]"#] {
            let text = format!(r#"{{"steps": [{{"setting": {bad}}}]}}"#);
            let err = Script::parse(&text).err().unwrap_or_else(|| panic!("{bad} should be refused"));
            assert!(format!("{err:#}").contains("step 0"), "{bad}");
        }
    }

    #[test]
    fn a_shot_with_a_folder_or_another_name_is_refused() {
        for bad in ["sub/a.png", "..\\\\a.png", "/tmp/a.png", "a.jpg", "a", ".png", "", "..", "a.png.bak"] {
            let text = format!(r#"{{"steps": [{{"shot": "{bad}"}}]}}"#);
            let err = Script::parse(&text).err().unwrap_or_else(|| panic!("{bad:?} should be refused"));
            let message = format!("{err:#}");
            assert!(message.contains("step 0"), "{message}");
        }
        assert!(Script::parse(r#"{"steps": [{"shot": 3}]}"#).is_err(), "a number isn't a name");
    }

    #[test]
    fn parses_every_step_shape() {
        let script = Script::parse(
            r#"{"steps": [
                {"wait_ms": 250},
                {"press": "build"},
                {"release": "build"},
                {"tap": "rotate"},
                {"mouse": [1.5, -2]},
                {"mouse_stays": true},
                {"shift": true},
                {"exit": true}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Wait(Duration::from_millis(250)),
                Step::Press(Control::Build),
                Step::Release(Control::Build),
                Step::Tap(Control::Rotate),
                Step::Mouse([1.5, -2.0]),
                Step::MouseStays,
                Step::Shift(true),
                Step::Exit,
            ]
        );
    }

    #[test]
    fn an_unknown_control_names_its_step() {
        let err = Script::parse(r#"{"steps": [{"wait_ms": 5}, {"press": "nope"}]}"#).err().unwrap();
        let text = format!("{err:#}");
        assert!(text.contains("step 1"), "{text}");
        assert!(text.contains("nope"), "{text}");
    }

    #[test]
    fn a_malformed_script_is_an_error() {
        assert!(Script::parse("not json").is_err());
        assert!(Script::parse(r#"{"moves": []}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"press": "build", "release": "build"}]}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"mouse": [1]}]}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"jump": 1}]}"#).is_err());
    }

    #[test]
    fn due_hands_out_every_shot_before_a_wait() {
        let mut script =
            Script::parse(r#"{"steps": [{"shot": "a.png"}, {"shot": "b.png"}, {"wait_ms": 100}, {"shot": "c.png"}]}"#)
                .unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Shot("a.png".into()), Step::Shot("b.png".into())]);
        assert!(script.due(t0 + Duration::from_millis(50)).is_empty());
        assert_eq!(script.due(t0 + Duration::from_millis(100)), vec![Step::Shot("c.png".into())]);
        assert!(script.done());
    }

    #[test]
    fn due_stops_at_a_wait_until_its_deadline() {
        let mut script = Script::parse(
            r#"{"steps": [{"press": "build"}, {"mouse": [1.5, 2.5]}, {"wait_ms": 100}, {"press": "rotate"}]}"#,
        )
        .unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Press(Control::Build), Step::Mouse([1.5, 2.5])]);
        assert!(script.due(t0 + Duration::from_millis(50)).is_empty());
        assert_eq!(script.due(t0 + Duration::from_millis(100)), vec![Step::Press(Control::Rotate)]);
        assert!(script.done());
    }

    #[test]
    fn a_tap_is_a_press_then_a_release_on_the_next_call() {
        let mut script = Script::parse(r#"{"steps": [{"tap": "build"}, {"exit": true}]}"#).unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Press(Control::Build)]);
        assert!(!script.done(), "the release is still to come");
        assert_eq!(script.due(t0), vec![Step::Release(Control::Build), Step::Exit]);
        assert!(script.done());
    }

    #[test]
    fn a_click_is_a_button_down_then_up_on_the_next_call() {
        let mut script = Script::parse(r#"{"steps": [{"click": "right"}, {"exit": true}]}"#).unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::MouseDown(MouseButton::Right, None)]);
        assert!(!script.done(), "the release is still to come");
        assert_eq!(script.due(t0), vec![Step::MouseUp(MouseButton::Right), Step::Exit]);
        assert!(script.done());
    }

    #[test]
    fn a_click_with_a_key_holds_that_key_from_its_press_to_its_release() {
        let mut script = Script::parse(
            r#"{"steps": [{"click": "left", "with": "shift"}, {"click": "right", "with": "ctrl"}, {"exit": true}]}"#,
        )
        .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Click(MouseButton::Left, Some(ClickKey::Shift)),
                Step::Click(MouseButton::Right, Some(ClickKey::Ctrl)),
                Step::Exit,
            ]
        );
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::MouseDown(MouseButton::Left, Some(ClickKey::Shift))]);
        // The release comes first, and the next click's press with it.
        assert_eq!(
            script.due(t0),
            vec![Step::MouseUp(MouseButton::Left), Step::MouseDown(MouseButton::Right, Some(ClickKey::Ctrl))]
        );
        assert_eq!(script.due(t0), vec![Step::MouseUp(MouseButton::Right), Step::Exit]);
    }

    #[test]
    fn a_key_is_refused_unless_it_is_shift_or_ctrl_on_a_click() {
        for bad in [
            r#"{"click": "left", "with": "alt"}"#,
            r#"{"click": "left", "with": 1}"#,
            r#"{"press": "build", "with": "shift"}"#,
            r#"{"with": "shift"}"#,
            r#"{"click": "left", "with": "shift", "wait_ms": 5}"#,
        ] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn a_recipe_or_craft_tab_step_is_a_name() {
        let script = Script::parse(r#"{"steps": [{"recipe": "iron-chest"}, {"craft_tab": "logistics"}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Recipe("iron-chest".into()), Step::CraftTab("logistics".into())]);
        for bad in [r#"{"recipe": ""}"#, r#"{"craft_tab": 3}"#] {
            assert!(Script::parse(&format!("{{\"steps\": [{bad}]}}")).is_err(), "{bad}");
        }
        assert_eq!(Step::Recipe("iron-chest".into()).to_string(), "recipe iron-chest");
        let queue = Script::parse(r#"{"steps": [{"queue": 2}]}"#).unwrap();
        assert_eq!(queue.steps, vec![Step::Queue(2)]);
        assert!(Script::parse(r#"{"steps": [{"queue": 0}]}"#).is_err());
    }

    #[test]
    fn a_pick_step_is_an_item_name() {
        let script = Script::parse(r#"{"steps": [{"pick": "iron-chest"}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Pick("iron-chest".into())]);
        assert!(Script::parse(r#"{"steps": [{"pick": ""}]}"#).is_err());
        assert_eq!(Step::Pick("iron-chest".into()).to_string(), "pick iron-chest");
    }

    #[test]
    fn a_quality_bar_step_names_a_quality_a_drop_down_row_or_the_green_button() {
        let script = Script::parse(
            r#"{"steps": [{"quality": "epic"}, {"comparator": "open"}, {"comparator": "any"}, {"comparator": "≥"},
                {"confirm": true}]}"#,
        )
        .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Quality("epic".into()),
                Step::Comparator(ComparatorSpot::Dropdown),
                Step::Comparator(ComparatorSpot::Row(0)),
                Step::Comparator(ComparatorSpot::Row(4)),
                Step::Confirm,
            ]
        );
        assert_eq!(Step::Comparator(ComparatorSpot::Row(1)).to_string(), "comparator >");
        assert_eq!(Step::Comparator(ComparatorSpot::Row(0)).to_string(), "comparator any");
        assert_eq!(Step::Comparator(ComparatorSpot::Dropdown).to_string(), "comparator open");
        assert_eq!(Step::Quality("rare".into()).to_string(), "quality rare");
        assert_eq!(Step::Confirm.to_string(), "confirm");
    }

    #[test]
    fn a_bad_quality_bar_step_is_refused_when_read() {
        for bad in [
            r#"{"quality": ""}"#,
            r#"{"quality": 3}"#,
            r#"{"comparator": "=="}"#,
            r#"{"comparator": "above"}"#,
            r#"{"comparator": 1}"#,
            r#"{"confirm": false}"#,
            r#"{"confirm": "yes"}"#,
        ] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} is refused");
        }
    }

    #[test]
    fn an_inventory_or_trash_step_is_a_slot_from_1() {
        let script = Script::parse(r#"{"steps": [{"inventory": 1}, {"trash": 20}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Inventory(1), Step::Trash(20)]);
        for bad in [r#"{"inventory": 0}"#, r#"{"trash": -1}"#, r#"{"inventory": "3"}"#, r#"{"trash": 1.5}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        assert_eq!(Step::Inventory(3).to_string(), "inventory 3");
        assert_eq!(Step::Trash(1).to_string(), "trash 1");
    }

    #[test]
    fn a_chest_step_is_a_slot_from_1_and_a_limit_step_is_true() {
        let script = Script::parse(r#"{"steps": [{"chest": 2}, {"limit": true}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Chest(2), Step::Limit]);
        for bad in [r#"{"chest": 0}"#, r#"{"chest": "2"}"#, r#"{"limit": false}"#, r#"{"limit": 1}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        assert_eq!(Step::Chest(4).to_string(), "chest 4");
        assert_eq!(Step::Limit.to_string(), "limit");
    }

    #[test]
    fn the_vehicle_logistics_steps_name_a_switch_a_section_s_part_and_a_request() {
        let text = r#"{"steps": [{"logistics": "add"}, {"section": [2, "remove"]}, {"request": [1, 12]}]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![Step::Logistics(LogisticsSpot::Add), Step::Section(2, SectionPart::Remove), Step::Request(1, 12)]
        );
        assert_eq!(Step::Section(3, SectionPart::Active).to_string(), "section 3 active");
        assert_eq!(Step::Request(1, 12).to_string(), "request 1 12");
        for bad in [
            r#"{"steps": [{"logistics": "hub"}]}"#,
            r#"{"steps": [{"section": [1, "colour"]}]}"#,
            r#"{"steps": [{"request": [1]}]}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad} is not a step");
        }
    }

    #[test]
    fn the_equipment_steps_are_a_button_a_cell_and_the_logistics_switch() {
        let text = r#"{"steps": [{"equipment_button": true}, {"equipment": [1, 0]}, {"equipment_logistics": true}]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(script.steps, vec![Step::EquipmentButton, Step::Equipment(1, 0), Step::EquipmentLogistics]);
        for bad in [
            r#"{"equipment_button": false}"#,
            r#"{"equipment_logistics": 1}"#,
            r#"{"equipment": [1]}"#,
            r#"{"equipment": [-1, 0]}"#,
            r#"{"equipment": "1,0"}"#,
        ] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        assert_eq!(Step::Equipment(2, 3).to_string(), "equipment 2 3");
        assert_eq!(Step::EquipmentButton.to_string(), "equipment_button");
    }

    #[test]
    fn a_machine_step_is_a_role_and_a_slot_and_change_recipe_is_true() {
        let script = Script::parse(r#"{"steps": [{"machine": ["input", 2]}, {"change_recipe": true}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Machine(Role::Input, 2), Step::ChangeRecipe]);
        for bad in [
            r#"{"machine": ["chest", 1]}"#,
            r#"{"machine": ["input", 0]}"#,
            r#"{"machine": ["input"]}"#,
            r#"{"change_recipe": false}"#,
        ] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        assert_eq!(Step::Machine(Role::Modules, 3).to_string(), "machine modules 3");
        assert_eq!(Step::ChangeRecipe.to_string(), "change_recipe");
    }

    #[test]
    fn a_machine_step_takes_a_vehicle_role() {
        let script = Script::parse(r#"{"steps": [{"machine": ["trunk", 3]}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Machine(Role::Trunk, 3)]);
        assert_eq!(Step::Machine(Role::CarAmmo, 1).to_string(), "machine car_ammo 1");
    }

    #[test]
    fn a_quickbar_step_is_a_slot_from_1_to_10_and_a_click_a_known_button() {
        let script =
            Script::parse(r#"{"steps": [{"quickbar": 1}, {"quickbar": 10}, {"click": "left"}, {"click": "middle"}]}"#)
                .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Quickbar(1),
                Step::Quickbar(10),
                Step::Click(MouseButton::Left, None),
                Step::Click(MouseButton::Middle, None),
            ]
        );
        for bad in [r#"{"quickbar": 0}"#, r#"{"quickbar": 11}"#, r#"{"quickbar": "2"}"#, r#"{"quickbar": 1.5}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        for bad in [r#"{"click": "back"}"#, r#"{"click": 1}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn a_shortcut_step_names_a_button() {
        let script = Script::parse(r#"{"steps": [{"shortcut": "copy-paste-tool"}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Shortcut("copy-paste-tool".to_string())]);
        assert_eq!(Step::Shortcut("undo".to_string()).to_string(), "shortcut undo");
        for bad in [r#"{"shortcut": ""}"#, r#"{"shortcut": 3}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn the_new_steps_read_as_the_log_names_them() {
        assert_eq!(Step::Quickbar(3).to_string(), "quickbar 3");
        assert_eq!(Step::Click(MouseButton::Left, None).to_string(), "click left");
        assert_eq!(Step::Click(MouseButton::Left, Some(ClickKey::Shift)).to_string(), "click left with shift");
        assert_eq!(Step::MouseDown(MouseButton::Middle, None).to_string(), "press middle mouse button");
        assert_eq!(
            Step::MouseDown(MouseButton::Right, Some(ClickKey::Ctrl)).to_string(),
            "press right mouse button with ctrl"
        );
        assert_eq!(Step::MouseUp(MouseButton::Right).to_string(), "release right mouse button");
    }

    #[test]
    fn done_once_the_last_step_is_handed_out() {
        let mut script = Script::parse(r#"{"steps": [{"shift": false}]}"#).unwrap();
        assert!(!script.done());
        assert_eq!(script.due(Instant::now()), vec![Step::Shift(false)]);
        assert!(script.done());
        assert!(script.due(Instant::now()).is_empty());
    }

    #[test]
    fn a_type_step_is_text_and_a_key_step_is_escape_or_return() {
        let script = Script::parse(r#"{"steps": [{"type": "gear"}, {"key": "escape"}, {"key": "return"}]}"#).unwrap();
        assert_eq!(
            script.steps,
            vec![Step::Type("gear".into()), Step::Key(KeyCode::Escape), Step::Key(KeyCode::Enter)]
        );
        assert_eq!(Step::Type("gear".into()).to_string(), "type \"gear\"");
        assert_eq!(Step::Key(KeyCode::Escape).to_string(), "key escape");
        assert_eq!(Step::Key(KeyCode::Enter).to_string(), "key return");
        assert!(Script::parse(r#"{"steps": [{"key": "enter"}]}"#).is_err(), "only escape and return");
        assert!(Script::parse(r#"{"steps": [{"type": 5}]}"#).is_err(), "text needs a string");
    }

    #[test]
    fn the_request_and_group_dialog_steps_parse_and_read_as_the_log_names_them() {
        let text = r#"{"steps": [
            {"request_field": "min"}, {"request_field": "confirm"},
            {"request_slider": ["max", 6]}, {"request_slider": ["min", null]},
            {"group_field": "multiplier"}, {"group": ["Ammo", "row"]}, {"group": ["", "row"]}, {"group": ["Ammo", "delete"]}
        ]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::RequestField(RequestSpot::Min),
                Step::RequestField(RequestSpot::Confirm),
                Step::RequestSlider { low: false, position: Some(6) },
                Step::RequestSlider { low: true, position: None },
                Step::GroupField(GroupSpot::Multiplier),
                Step::Group("Ammo".into(), GroupAct::Row),
                Step::Group(String::new(), GroupAct::Row),
                Step::Group("Ammo".into(), GroupAct::Delete),
            ]
        );
        assert_eq!(Step::RequestSlider { low: false, position: Some(6) }.to_string(), "request_slider max 6");
        assert_eq!(Step::RequestSlider { low: true, position: None }.to_string(), "request_slider min over");
        assert_eq!(Step::Group("Ammo".into(), GroupAct::Delete).to_string(), "group \"Ammo\" delete");
        assert_eq!(Step::GroupField(GroupSpot::Name).to_string(), "group_field name");
        for bad in [
            r#"{"steps": [{"request_field": "name"}]}"#,
            r#"{"steps": [{"request_slider": ["mid", 2]}]}"#,
            r#"{"steps": [{"request_slider": ["min", 12]}]}"#,
            r#"{"steps": [{"request_slider": ["min"]}]}"#,
            r#"{"steps": [{"group_field": "colour"}]}"#,
            r#"{"steps": [{"group": ["Ammo", "open"]}]}"#,
            r#"{"steps": [{"group": ["Ammo"]}]}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad} is not a step");
        }
    }

    #[test]
    fn steps_read_as_the_log_names_them() {
        assert_eq!(Step::Press(Control::Build).to_string(), "press build");
        assert_eq!(Step::Mouse([-60.5, -80.5]).to_string(), "mouse -60.5,-80.5");
        assert_eq!(Step::Shift(false).to_string(), "shift off");
    }

    #[test]
    fn the_snap_to_grid_parts_are_named_as_the_script_names_them() {
        let pairs = [
            ("grid", BlueprintSpot::Grid),
            ("grid-width", BlueprintSpot::GridWidth),
            ("grid-height", BlueprintSpot::GridHeight),
            ("grid-x", BlueprintSpot::GridX),
            ("grid-y", BlueprintSpot::GridY),
            ("absolute", BlueprintSpot::Absolute),
            ("relative", BlueprintSpot::Relative),
            ("absolute-x", BlueprintSpot::AbsoluteX),
            ("absolute-y", BlueprintSpot::AbsoluteY),
        ];
        for (name, spot) in pairs {
            assert_eq!(blueprint_spot(&Value::from(name)).unwrap(), spot, "{name}");
            assert_eq!(blueprint_spot_name(spot), name);
        }
        assert!(blueprint_spot(&Value::from("grid 2")).is_err(), "the grid's parts take no number");
    }

    #[test]
    fn blueprint_steps_name_their_parts_and_numbers_from_one() {
        let text = r#"{"steps": [
            {"blueprint": "name"}, {"blueprint": "icon 2"}, {"blueprint": "component 1"},
            {"blueprint": "filter 3"}, {"blueprint": "thing 2"}, {"blueprint": "new-contents"},
            {"blueprint": "discard"}
        ]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Blueprint(BlueprintSpot::Name),
                Step::Blueprint(BlueprintSpot::Icon(2)),
                Step::Blueprint(BlueprintSpot::Component(0)),
                Step::Blueprint(BlueprintSpot::Filter(2)),
                Step::Blueprint(BlueprintSpot::Thing(1)),
                Step::Blueprint(BlueprintSpot::NewContents),
                Step::Blueprint(BlueprintSpot::Discard),
            ]
        );
        assert_eq!(Step::Blueprint(BlueprintSpot::Component(0)).to_string(), "blueprint component 1");
        assert_eq!(Step::Blueprint(BlueprintSpot::Thing(1)).to_string(), "blueprint thing 2");
        for bad in [
            r#"{"steps": [{"blueprint": "icon 5"}]}"#,
            r#"{"steps": [{"blueprint": "icon"}]}"#,
            r#"{"steps": [{"blueprint": "name 1"}]}"#,
            r#"{"steps": [{"blueprint": "thing"}]}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn planner_steps_name_their_parts_and_their_numbers() {
        let text = r#"{"steps": [
            {"planner": "pencil"}, {"planner": "whitelist"}, {"planner": "mode"}, {"planner": ["mode", 3]},
            {"planner": ["filter", 3]}, {"planner": ["from", 1]}, {"planner": ["to", 2]},
            {"planner": ["icon", 4]}, {"planner": ["main", 10]}, {"planner": "text"}
        ]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Planner(PlannerSpot::Pencil),
                Step::Planner(PlannerSpot::Whitelist),
                Step::Planner(PlannerSpot::Mode),
                Step::Planner(PlannerSpot::ModeRow(3)),
                Step::Planner(PlannerSpot::Filter(3)),
                Step::Planner(PlannerSpot::From(1)),
                Step::Planner(PlannerSpot::To(2)),
                Step::Planner(PlannerSpot::Icon(4)),
                Step::Planner(PlannerSpot::Main(10)),
                Step::Planner(PlannerSpot::Text),
            ]
        );
        assert_eq!(Step::Planner(PlannerSpot::Filter(3)).to_string(), "planner filter 3");
        assert_eq!(Step::Planner(PlannerSpot::ModeRow(0)).to_string(), "planner mode 0");
        for bad in [
            r#"{"steps": [{"planner": "icon 2"}]}"#,
            r#"{"steps": [{"planner": ["icon", 5]}]}"#,
            r#"{"steps": [{"planner": ["filter", 0]}]}"#,
            r#"{"steps": [{"planner": ["mode", 4]}]}"#,
            r#"{"steps": [{"planner": ["filter"]}]}"#,
            r#"{"steps": [{"planner": ["filter", "3"]}]}"#,
            r#"{"steps": [{"planner": "fence"}]}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn book_steps_name_their_parts_and_numbers_from_one() {
        let text = r#"{"steps": [
            {"book": "pencil"}, {"book": "delete"}, {"book": "back"}, {"book": "confirm"},
            {"book": "list"}, {"book": "grid"}, {"book": "slots"}, {"book": "name"}, {"book": "text"},
            {"book": ["icon", 4]}, {"book": ["page", 3]}, {"book": ["main", 10]}, {"book": "close"}, {"book": "copy"}, {"book": "export"}
        ]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Book(BookSpot::Pencil),
                Step::Book(BookSpot::Delete),
                Step::Book(BookSpot::Back),
                Step::Book(BookSpot::Confirm),
                Step::Book(BookSpot::List),
                Step::Book(BookSpot::Grid),
                Step::Book(BookSpot::Slots),
                Step::Book(BookSpot::Name),
                Step::Book(BookSpot::Text),
                Step::Book(BookSpot::Icon(4)),
                Step::Book(BookSpot::Page(3)),
                Step::Book(BookSpot::Main(10)),
                Step::Book(BookSpot::Close),
                Step::Book(BookSpot::Copy),
                Step::Book(BookSpot::Export),
            ]
        );
        assert_eq!(Step::Book(BookSpot::Page(3)).to_string(), "book page 3");
        assert_eq!(Step::Book(BookSpot::Delete).to_string(), "book delete");
        // The string window's steps, and the script's clipboard.
        let text = r#"{"steps": [{"string": "copy"}, {"string": "close"}, {"clipboard": "0eNp"}]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![Step::String(StringSpot::Copy), Step::String(StringSpot::Close), Step::Clipboard("0eNp".into()),]
        );
        assert_eq!(Step::String(StringSpot::Copy).to_string(), "string copy");
        assert_eq!(Step::Clipboard("0eNp".into()).to_string(), "clipboard \"0eNp\"");
        // The import window's steps.
        let text =
            r#"{"steps": [{"string": "open-import"}, {"string": "paste"}, {"string": "import"}, {"string": "text"}]}"#;
        let script = Script::parse(text).unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::String(StringSpot::OpenImport),
                Step::String(StringSpot::Paste),
                Step::String(StringSpot::Import),
                Step::String(StringSpot::Text),
            ]
        );
        assert_eq!(Step::String(StringSpot::OpenImport).to_string(), "string open-import");
        for bad in [r#"{"steps": [{"string": "fence"}]}"#, r#"{"steps": [{"clipboard": 3}]}"#] {
            assert!(Script::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"steps": [{"book": "icon 2"}]}"#,
            r#"{"steps": [{"book": ["icon", 5]}]}"#,
            r#"{"steps": [{"book": ["page", 0]}]}"#,
            r#"{"steps": [{"book": ["page"]}]}"#,
            r#"{"steps": [{"book": "fence"}]}"#,
            r#"{"steps": [{"book": "Pencil"}]}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad}");
        }
    }
}
