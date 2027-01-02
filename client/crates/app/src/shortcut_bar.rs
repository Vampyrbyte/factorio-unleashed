//! The shortcut bar: the buttons beside the quickbar (undo, copy, paste, the switches, ...). It stands against the
//! quickbar's right edge, as high as the quickbar and with as many rows, and its buttons go down the columns. The
//! layout, the hit test and what each button can do are pure; the drawing goes through `ui` with the interface's
//! styles, and is made again only when what it shows has changed.

use std::collections::HashMap;

use unleashed_assets::gui::{ButtonStyle, EquipmentLook, GuiDb};
use unleashed_assets::shortcuts::{Shortcut, ShortcutAct};
use unleashed_protocol::Grid;
use unleashed_render::UiQuad;

use crate::equipment;
use crate::game::Game;
use crate::keybinds::Mods;
use crate::quickbar;
use crate::ui::Ui;

/// A button's side at interface scale 1 (px).
const BUTTON: f64 = 40.0;
/// The buttons' panel's inset from the bar's top left, at interface scale 1 (px), and the bar's width past the last
/// column.
const INSET: f64 = 8.0;
const AFTER: f64 = 16.0;
/// A picture's side at interface scale 1 (px): drawn in the middle of its button.
const PICTURE: f64 = 28.0;

/// The bar's width at interface scale 1 (px) for `count` buttons in `rows` rows (the quickbar's rows, clamped as
/// the quickbar's are). Nothing for no buttons.
pub fn width(count: usize, rows: u32) -> f64 {
    if count == 0 {
        return 0.0;
    }
    INSET + BUTTON * columns(count, rows) as f64 + AFTER
}

/// The columns `count` buttons take in `rows` rows (the buttons go down the columns).
fn columns(count: usize, rows: u32) -> usize {
    count.div_ceil(rows.clamp(quickbar::MIN_ROWS, quickbar::MAX_ROWS) as usize)
}

/// Where things sit on the shortcut bar, at one window size, scale and row count. Rectangles are (x, y, width,
/// height) in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    rows: u32,
    count: usize,
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
}

/// What the mouse is over on the shortcut bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A button, by its number (0 for the first, which is the top of the first column).
    Button(usize),
    /// The bar's frame, between or around the buttons.
    Bar,
}

impl Layout {
    /// The bar beside `bar` (the quickbar's rectangle), in a window of `window` pixels at scale `scale`, with `count`
    /// buttons in `rows` rows. None with no buttons, or when the bar would end past the window's right edge (half a
    /// pixel of slack).
    pub fn new(bar: [f64; 4], window: (u32, u32), scale: f64, rows: u32, count: usize) -> Option<Self> {
        if count == 0 {
            return None;
        }
        let rows = rows.clamp(quickbar::MIN_ROWS, quickbar::MAX_ROWS);
        let x0 = bar[0] + bar[2];
        let w = width(count, rows) * scale;
        if x0 + w > f64::from(window.0) + 0.5 {
            return None;
        }
        Some(Self { scale, rows, count, x0, y0: bar[1], w, h: bar[3] })
    }

    /// The bar's own rectangle.
    pub fn bar(&self) -> [f64; 4] {
        [self.x0, self.y0, self.w, self.h]
    }

    /// A rectangle given in bar pixels at interface scale 1 (from the bar's top left), scaled into the window.
    fn at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        let s = self.scale;
        [self.x0 + x * s, self.y0 + y * s, w * s, h * s]
    }

    /// The buttons' panel: all the columns and rows, in one piece.
    pub fn panel(&self) -> [f64; 4] {
        self.at(INSET, INSET, BUTTON * columns(self.count, self.rows) as f64, BUTTON * f64::from(self.rows))
    }

    /// The button `n` (0 for the first): column `n / rows`, row `n % rows`.
    pub fn button(&self, n: usize) -> [f64; 4] {
        let rows = self.rows as usize;
        let (col, row) = (n / rows, n % rows);
        self.at(INSET + BUTTON * col as f64, INSET + BUTTON * row as f64, BUTTON, BUTTON)
    }

    /// What the point is over: a button, the bar's frame, or nothing (outside the bar).
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        let inside = |r: [f64; 4]| point.0 >= r[0] && point.0 < r[0] + r[2] && point.1 >= r[1] && point.1 < r[1] + r[3];
        (0..self.count)
            .find(|&n| inside(self.button(n)))
            .map(Hit::Button)
            .or_else(|| inside(self.bar()).then_some(Hit::Bar))
    }
}

/// What a button looks like and does: `Off` when it can't be used, `Ready` when it can and is not a switch that is on,
/// `On` for a switch that is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Ready,
    On,
}

/// What the bar needs to know of the game to say what each button can do. `roboport` and `movement` are None without
/// such a piece in the worn armour, else whether it is switched on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub alt_mode: bool,
    pub undo: bool,
    pub redo: bool,
    pub roboport: Option<bool>,
    pub movement: Option<bool>,
}

/// Whether a press of `button` with `mods` on a button in `state` does the button's action: the left button, with no
/// Ctrl or Alt (Shift is as none), on a button that can be used. Any other press does nothing, and nothing behind the
/// bar is clicked either way.
pub fn click(button: quickbar::Button, mods: Mods, state: State) -> bool {
    button == quickbar::Button::Left && !mods.control && !mods.alt && state != State::Off
}

/// The state of a button of `act`, given the game's `now`.
pub fn state(act: &ShortcutAct, now: &Now) -> State {
    match act {
        ShortcutAct::AltMode => on_if(now.alt_mode),
        ShortcutAct::Undo => ready_if(now.undo),
        ShortcutAct::Redo => ready_if(now.redo),
        ShortcutAct::Roboport => switch(now.roboport),
        ShortcutAct::Movement => switch(now.movement),
        // Paste needs a copy; without one a click does nothing, but the button is there.
        ShortcutAct::Paste
        | ShortcutAct::ImportString
        | ShortcutAct::Copy
        | ShortcutAct::Cut
        | ShortcutAct::Blueprint
        | ShortcutAct::Deconstruct
        | ShortcutAct::Upgrade
        | ShortcutAct::Book(_) => State::Ready,
        ShortcutAct::Other => State::Off,
    }
}

/// A switch's state: Off without its piece, else On while it is on.
fn switch(on: Option<bool>) -> State {
    match on {
        None => State::Off,
        Some(on) => on_if(on),
    }
}

fn on_if(on: bool) -> State {
    if on { State::On } else { State::Ready }
}

fn ready_if(can: bool) -> State {
    if can { State::Ready } else { State::Off }
}

/// Whether a switch on the worn armour is on: None without a piece of `kind` in `grid` (a ghost doesn't count), else
/// whether its switch is on (a missing switch is on, as `equipment::disabled` says).
fn armour_switch(grid: Option<&Grid>, looks: Option<&HashMap<String, EquipmentLook>>, kind: &str) -> Option<bool> {
    let (grid, looks) = (grid?, looks?);
    equipment::has_kind(grid, looks, kind).then(|| !equipment::disabled(kind, grid))
}

/// The game's state for the bar: the character's armour and undo, redo and Alt mode.
pub fn now(game: &Game) -> Now {
    let grid = game.world.character_grid.as_ref();
    let looks = game.gui_db().map(|db| &db.equipment);
    Now {
        alt_mode: game.alt_mode,
        undo: game.can_undo(),
        redo: game.can_redo(),
        roboport: armour_switch(grid, looks, "roboport-equipment"),
        movement: armour_switch(grid, looks, "movement-bonus-equipment"),
    }
}

/// What the bar shows, read from the window and the game at one frame.
pub struct View<'a> {
    /// The bar's layout (None when it isn't shown: no room, or no buttons).
    pub layout: Option<Layout>,
    /// The buttons, in their order.
    pub shortcuts: &'a [Shortcut],
    /// What the game says of each button (see [`now`]).
    pub now: Now,
    /// The mouse in window pixels, None when it is outside the window.
    pub cursor: Option<(f64, f64)>,
}

/// What the bar was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    layout: Layout,
    hit: Option<Hit>,
    states: Vec<State>,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The shortcut bar's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Bar {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Bar {
    /// Draws the bar for `view` when `show` (and the interface's styles are there), or clears it. Call once a frame,
    /// after the interface has been updated. True when the drawing changed; [`Bar::quads`] is then what it is now.
    pub fn update(&mut self, ui: &mut Ui, gui: Option<&GuiDb>, show: bool, view: &View) -> bool {
        let (Some(gui), Some(layout)) = (gui.filter(|_| show), view.layout) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let hit = view.cursor.and_then(|p| layout.hit(p));
        let states: Vec<State> = view.shortcuts.iter().map(|sc| state(&sc.act, &view.now)).collect();
        let key = Key { layout, hit, states, arrivals: ui.arrivals };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, gui, &layout, view.shortcuts, &key.states, hit, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The bar's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The quads of the bar: its frame, the panel, then each button's look and picture. A hovered button's glow is drawn
/// last, as it falls on its neighbours.
fn draw(
    ui: &mut Ui,
    gui: &GuiDb,
    layout: &Layout,
    shortcuts: &[Shortcut],
    states: &[State],
    hit: Option<Hit>,
    out: &mut Vec<UiQuad>,
) {
    let s = layout.scale;
    if let Some(frame) = gui.frames.get("quick_bar_slot_window_frame") {
        ui.look(out, &frame.look, layout.bar(), s);
    }
    if let Some(panel) = gui.frames.get("quick_bar_inner_panel") {
        ui.look(out, &panel.look, layout.panel(), s);
    }
    let styles: Vec<Option<&ButtonStyle>> = shortcuts.iter().map(|sc| gui.buttons.get(sc.style)).collect();
    for style in styles.iter().flatten() {
        ui.prepare(&style.hovered);
        ui.prepare(&style.selected);
        ui.prepare(&style.disabled);
    }
    let mut glow = None;
    for (n, ((sc, state), style)) in shortcuts.iter().zip(states).zip(&styles).enumerate() {
        let rect = layout.button(n);
        let hovered = hit == Some(Hit::Button(n));
        if let Some(style) = style {
            // A button that can't be used has its disabled look, hovered or not, and no glow.
            let (look, glows) = match (state, hovered) {
                (State::Off, _) => (&style.disabled, false),
                (_, true) => (&style.hovered, true),
                (State::On, false) => (&style.selected, false),
                (State::Ready, false) => (&style.normal, false),
            };
            ui.slot_look(out, &mut glow, look, rect, s, glows);
        }
        ui.shortcut_icon(out, &sc.icon, rect, PICTURE * s, *state == State::Off);
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1856 by 1016 window at scale 1, the size the game's measurements were taken at.
    const WINDOW: (u32, u32) = (1856, 1016);

    /// The quickbar's rectangle at 2 rows in the window, and the shortcut bar beside it for `count` buttons.
    fn beside(count: usize, rows: u32) -> Option<Layout> {
        let bar = quickbar::Layout::new(WINDOW, 1.0, rows, width(count, rows)).bar();
        Layout::new(bar, WINDOW, 1.0, rows, count)
    }

    #[test]
    fn nineteen_buttons_in_two_rows_are_ten_columns_and_424_wide() {
        assert_eq!(width(19, 2), 424.0);
        let l = beside(19, 2).expect("room");
        let bar = quickbar::Layout::new(WINDOW, 1.0, 2, 424.0).bar();
        assert_eq!(l.bar(), [bar[0] + bar[2], bar[1], 424.0, bar[3]], "against the quickbar's right edge");
        assert_eq!(l.panel(), [l.bar()[0] + 8.0, l.bar()[1] + 8.0, 400.0, 80.0]);
    }

    #[test]
    fn the_buttons_go_down_the_columns() {
        let l = beside(19, 2).expect("room");
        let bar = l.bar();
        assert_eq!(l.button(0), [bar[0] + 8.0, bar[1] + 8.0, 40.0, 40.0], "the first, top left");
        assert_eq!(l.button(1), [bar[0] + 8.0, bar[1] + 48.0, 40.0, 40.0], "the second under it");
        assert_eq!(l.button(2), [bar[0] + 48.0, bar[1] + 8.0, 40.0, 40.0], "the third at the top of the next column");
        assert_eq!(l.button(18), [bar[0] + 8.0 + 40.0 * 9.0, bar[1] + 8.0, 40.0, 40.0], "the last, top of column 10");
    }

    #[test]
    fn rows_of_one_three_and_four_give_the_columns_they_need() {
        // 19 buttons: 19 columns in one row, 7 in three, 5 in four.
        assert_eq!(width(19, 1), 8.0 + 40.0 * 19.0 + 16.0);
        assert_eq!(width(19, 3), 8.0 + 40.0 * 7.0 + 16.0);
        assert_eq!(width(19, 4), 8.0 + 40.0 * 5.0 + 16.0);
        let three = beside(19, 3).expect("room");
        assert_eq!(
            three.button(3),
            [three.bar()[0] + 48.0, three.bar()[1] + 8.0, 40.0, 40.0],
            "the fourth is column 2"
        );
        assert_eq!(three.bar()[3], 16.0 + 120.0, "as high as the quickbar with three rows");
    }

    #[test]
    fn no_buttons_means_no_bar() {
        assert_eq!(width(0, 2), 0.0);
        assert!(Layout::new([0.0, 0.0, 468.0, 96.0], WINDOW, 1.0, 2, 0).is_none());
    }

    #[test]
    fn a_bar_that_ends_past_the_window_is_not_shown() {
        // The quickbar centred in an 800 window leaves no room for 424 more pixels.
        let bar = quickbar::Layout::new((800, 600), 1.0, 2, 0.0).bar();
        assert!(Layout::new(bar, (800, 600), 1.0, 2, 19).is_none());
        // Eight buttons in two rows are 184 wide: a bar ending exactly at the edge is shown, and half a pixel of
        // slack is allowed but not more.
        // The quickbar's rectangle ends where the shortcut bar starts: 616 for the first, 616.4 and 616.6 after.
        assert!(Layout::new([148.0, 0.0, 468.0, 96.0], (800, 600), 1.0, 2, 8).is_some(), "ends at 800 exactly");
        assert!(Layout::new([148.4, 0.0, 468.0, 96.0], (800, 600), 1.0, 2, 8).is_some(), "ends at 800.4");
        assert!(Layout::new([148.6, 0.0, 468.0, 96.0], (800, 600), 1.0, 2, 8).is_none(), "ends at 800.6");
    }

    #[test]
    fn the_hit_test_finds_buttons_the_frame_and_nothing_outside() {
        let l = beside(19, 2).expect("room");
        let bar = l.bar();
        assert_eq!(l.hit((bar[0] + 10.0, bar[1] + 10.0)), Some(Hit::Button(0)));
        assert_eq!(l.hit((bar[0] + 10.0, bar[1] + 50.0)), Some(Hit::Button(1)));
        assert_eq!(l.hit((bar[0] + 50.0, bar[1] + 10.0)), Some(Hit::Button(2)));
        assert_eq!(l.hit((bar[0] + 400.0, bar[1] + 2.0)), Some(Hit::Bar), "the frame past the last column");
        assert_eq!(l.hit((bar[0] + 60.0, bar[1] + 50.0)), Some(Hit::Button(3)), "column 2, row 2");
        assert_eq!(l.hit((bar[0] - 1.0, bar[1] + 2.0)), None, "left of the bar, on the quickbar's side");
        assert_eq!(l.hit((bar[0] + bar[2] + 1.0, bar[1] + 2.0)), None, "past the bar");
    }

    #[test]
    fn an_empty_place_in_a_short_last_column_is_the_frame() {
        // 3 buttons in 2 rows: the second column has one button, so its second row is the frame.
        let l = beside(3, 2).expect("room");
        let bar = l.bar();
        assert_eq!(l.hit((bar[0] + 50.0, bar[1] + 50.0)), Some(Hit::Bar), "no button under the second column's row 2");
    }

    #[test]
    fn only_a_left_click_without_ctrl_or_alt_on_a_usable_button_acts() {
        let left = quickbar::Button::Left;
        let shift = Mods { shift: true, ..Mods::default() };
        assert!(click(left, Mods::default(), State::Ready));
        assert!(click(left, shift, State::On), "Shift + left click is as a left click");
        assert!(!click(left, Mods::default(), State::Off), "a button that is off does nothing");
        assert!(!click(quickbar::Button::Right, Mods::default(), State::Ready));
        assert!(!click(quickbar::Button::Middle, Mods::default(), State::Ready));
        assert!(!click(left, Mods { control: true, ..Mods::default() }, State::Ready));
        assert!(!click(left, Mods { alt: true, ..Mods::default() }, State::Ready));
    }

    #[test]
    fn every_act_has_its_state() {
        let none = Now::default();
        let now = Now { alt_mode: true, undo: true, redo: false, roboport: Some(false), movement: None };
        assert_eq!(state(&ShortcutAct::AltMode, &none), State::Ready);
        assert_eq!(state(&ShortcutAct::AltMode, &now), State::On);
        assert_eq!(state(&ShortcutAct::Undo, &now), State::Ready);
        assert_eq!(state(&ShortcutAct::Undo, &none), State::Off);
        assert_eq!(state(&ShortcutAct::Redo, &now), State::Off);
        assert_eq!(state(&ShortcutAct::Redo, &Now { redo: true, ..none }), State::Ready);
        assert_eq!(state(&ShortcutAct::Roboport, &now), State::Ready, "a roboport that is off");
        assert_eq!(state(&ShortcutAct::Roboport, &Now { roboport: Some(true), ..none }), State::On);
        assert_eq!(state(&ShortcutAct::Roboport, &none), State::Off, "without the piece");
        assert_eq!(state(&ShortcutAct::Movement, &none), State::Off);
        assert_eq!(state(&ShortcutAct::Movement, &Now { movement: Some(false), ..none }), State::Ready);
        for act in [
            ShortcutAct::Paste,
            ShortcutAct::ImportString,
            ShortcutAct::Copy,
            ShortcutAct::Cut,
            ShortcutAct::Blueprint,
            ShortcutAct::Deconstruct,
            ShortcutAct::Upgrade,
            ShortcutAct::Book("blueprint-book".to_string()),
        ] {
            assert_eq!(state(&act, &none), State::Ready, "{act:?} needs nothing");
        }
        assert_eq!(state(&ShortcutAct::Other, &now), State::Off, "what the client can't do yet");
    }
}
