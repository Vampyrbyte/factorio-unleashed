//! The recipe chooser: the window a crafter with no recipe shows over its machine window. It lists the recipes grouped
//! as the crafting panel groups them, and a click on a recipe sends `set_recipe` with it. E, Escape and its close button
//! close the whole machine window (see `App::chest_input`), with no command for the recipe. Its places are those of the
//! brief: a window of 448 by 548 (at interface scale 1), centred above the bar, with its one panel of 424 by 496 at 12
//! from the left and the right, 40 below the top and 12 above the bottom.

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::{GuiState, Recipe};
use unleashed_render::{Renderer, UiQuad};

use crate::crafting::{self, Page, Panel};
use crate::inventory::{self, Modifiers};
use crate::machine::Kind;
use crate::quickbar::Button;
use crate::ui::Ui;

/// The window's size at interface scale 1 (px).
pub const WIDTH: f64 = 448.0;
pub const HEIGHT: f64 = 548.0;
/// The panel's inset from the window's left, right and bottom edges, its top below the title line, and its size.
const INSET: f64 = 12.0;
const TITLE: f64 = 40.0;
const PANEL_W: f64 = 424.0;
const PANEL_H: f64 = 496.0;
/// The title line's middle, and the close button's size (both at interface scale 1, px).
const TITLE_MIDDLE: f64 = 20.0;
const CLOSE: f64 = 24.0;

/// What the mouse is over in the chooser: its close button, the panel's crafting grid (a tab or a recipe cell), the
/// window's frame (else nothing, outside the chooser).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Crafting(crafting::Hit),
    Window,
}

/// What a click does in the chooser: nothing, opens a group's tab, or chooses a recipe by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Open(String),
    Choose(String),
}

/// Whether a screen shows the chooser: a crafter (by its prototype's type) with no recipe, not `fixed`, and with the
/// recipes in (until they are, nothing is shown). `kind` is the screen's prototype type.
pub fn shown(screen: &GuiState, kind: Option<&str>) -> bool {
    kind.and_then(Kind::of) == Some(Kind::Crafter)
        && screen.recipe.is_none()
        && !screen.fixed
        && screen.recipes.is_some()
}

/// The window's rectangle (x, y, width, height) in window pixels, at window scale `scale`, in a `window` of pixels
/// above a bar `bar_height` high: centred in the space above the bar.
pub fn window(window: (u32, u32), scale: f64, bar_height: f64) -> [f64; 4] {
    let (w, h) = (WIDTH * scale, HEIGHT * scale);
    let x = ((f64::from(window.0) - w) / 2.0).floor();
    let y = ((f64::from(window.1) - bar_height - h) / 2.0).floor();
    [x, y, w, h]
}

/// The panel's rectangle in window pixels, inside the chooser `window`.
pub fn panel(window: [f64; 4], scale: f64) -> [f64; 4] {
    [window[0] + INSET * scale, window[1] + TITLE * scale, PANEL_W * scale, PANEL_H * scale]
}

/// The close button's rectangle: its right edge at the panel's right, its middle on the title line's.
pub fn close(window: [f64; 4], scale: f64) -> [f64; 4] {
    let right = window[0] + (INSET + PANEL_W) * scale;
    [right - CLOSE * scale, window[1] + (TITLE_MIDDLE - CLOSE / 2.0) * scale, CLOSE * scale, CLOSE * scale]
}

/// The crafting grid of the chooser's panel, for the groups `pages`, the open one `panel` and the recipes `recipes`.
/// Every group has a tab; a group with nothing to show is disabled.
pub fn grid(window: [f64; 4], scale: f64, pages: &[Page], panel_state: &Panel) -> crafting::Grid {
    let rows: Vec<usize> =
        panel_state.page(pages).map(|i| pages[i].rows.iter().map(Vec::len).collect()).unwrap_or_default();
    let scroll = panel_state.scroll(rows.len());
    let disabled = pages.iter().map(|page| page.rows.is_empty()).collect();
    crafting::Grid::new(panel(window, scale), scale, pages.len(), &rows, scroll).disabled(disabled)
}

/// What the point is over in the chooser `window` (at `scale`, with `grid` its crafting grid): the close button, the
/// crafting grid's tabs and cells, else the window's frame. None outside the window.
pub fn hit(point: (f64, f64), window_rect: [f64; 4], scale: f64, grid: &crafting::Grid) -> Option<Hit> {
    if !inventory::inside(window_rect, point) {
        return None;
    }
    if inventory::inside(close(window_rect, scale), point) {
        return Some(Hit::Close);
    }
    Some(grid.hit(point).map_or(Hit::Window, Hit::Crafting))
}

/// What a click on the grid's `hit` does: a plain left click opens a tab or chooses a recipe (the one its row and
/// column name on the open page), and nothing else does anything. `recipes` is the world's list, `pages` its pages.
pub fn click(
    button: Button,
    with: Modifiers,
    hit: crafting::Hit,
    pages: &[Page],
    panel_state: &Panel,
    recipes: &[Recipe],
) -> Action {
    if button != Button::Left || with != Modifiers::None {
        return Action::Nothing;
    }
    match hit {
        crafting::Hit::Tab(n) => pages.get(n).map_or(Action::Nothing, |page| Action::Open(page.group.clone())),
        crafting::Hit::Recipe { row, col } => {
            let Some(page) = panel_state.page(pages) else { return Action::Nothing };
            let Some(&index) = pages[page].rows.get(row).and_then(|cells| cells.get(col)) else {
                return Action::Nothing;
            };
            recipes.get(index).map_or(Action::Nothing, |recipe| Action::Choose(recipe.name.clone()))
        }
    }
}

/// What the chooser shows at one frame: the window's size, scale and bar, the recipes, their pages, the panel's state
/// and the mouse.
pub struct View<'a> {
    pub window: (u32, u32),
    pub scale: f64,
    pub bar_height: f64,
    pub recipes: &'a [Recipe],
    pub pages: &'a [Page],
    pub panel: &'a Panel,
    pub cursor: Option<(f64, f64)>,
    /// The words the title is in (`gui-assembling-machine`, `select-recipe`).
    pub title: &'a str,
}

/// The chooser's drawn quads, made again each frame it is shown.
#[derive(Default)]
pub struct Window {
    quads: Vec<UiQuad>,
}

impl Window {
    /// Draws the chooser for `view` when `gui` and the view are there, else clears it. True when the quads changed.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            let had = !self.quads.is_empty();
            self.quads.clear();
            return had;
        };
        self.quads.clear();
        draw(ui, renderer, gui, view, &mut self.quads);
        true
    }

    /// The quads as last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// Draws the chooser: its frame and panel, its title and close button, the tabs and the recipes' icons.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, view: &View, out: &mut Vec<UiQuad>) {
    let s = view.scale;
    let window_rect = window(view.window, s, view.bar_height);
    let panel_rect = panel(window_rect, s);
    inventory::frame(ui, out, gui, window_rect, &[panel_rect], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [window_rect[0] + INSET * s, window_rect[1] + TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, view.title, inventory::TITLE_COLOUR, s);
    }
    let mut glow = None;
    let hovered_close = view.cursor.is_some_and(|p| inventory::inside(close(window_rect, s), p));
    inventory::close_button(ui, out, gui, &mut glow, close(window_rect, s), hovered_close, s);
    let grid = grid(window_rect, s, view.pages, view.panel);
    let hovered = view.cursor.and_then(|p| hit(p, window_rect, s, &grid));
    let tab_style = gui.buttons.get("filter_group_button_tab_slightly_larger");
    let open = view.panel.page(view.pages);
    for (n, page) in view.pages.iter().enumerate() {
        let rect = grid.tab(n);
        let over = hovered == Some(Hit::Crafting(crafting::Hit::Tab(n)));
        if let Some(style) = tab_style {
            let look = if grid.is_disabled(n) {
                &style.disabled
            } else if open == Some(n) {
                &style.selected
            } else if over {
                &style.hovered
            } else {
                &style.normal
            };
            ui.slot_look(out, &mut glow, look, rect, s, over && open != Some(n));
        }
        if let Some(layers) = gui.group_icons.get(&page.group) {
            let icon = 64.0;
            let at = [rect[0] + (rect[2] - icon * s) / 2.0, rect[1] + (rect[3] - icon * s) / 2.0];
            ui.icon(out, layers, at, 2.0 * s, if grid.is_disabled(n) { 0.5 } else { 1.0 });
        }
    }
    let Some(i) = open else { return };
    let page = &view.pages[i];
    let scroll = view.panel.scroll(page.rows.len());
    let slot_style = gui.buttons.get("slot");
    for (row, cells) in page.rows.iter().enumerate().skip(scroll).take(crafting::VISIBLE_ROWS) {
        for (col, &index) in cells.iter().enumerate() {
            let Some(recipe) = view.recipes.get(index) else { continue };
            let rect = grid.cell(row, col);
            let over = hovered == Some(Hit::Crafting(crafting::Hit::Recipe { row, col }));
            if let Some(style) = slot_style {
                let look = if over { &style.hovered } else { &style.normal };
                ui.slot_look(out, &mut glow, look, rect, s, over);
            }
            // The count is not shown here, so every recipe is drawn as found (a count of 1 is not faint).
            if let Some(layers) = gui.recipe_icons.get(&recipe.name) {
                ui.item_in_slot(renderer, out, gui, layers, rect, s, 1);
            }
        }
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    if let Some((look, at)) = glow {
        ui.glow(out, look, at, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(name: &str, group: &str) -> Recipe {
        Recipe {
            name: name.into(),
            energy: 1.0,
            group: group.into(),
            group_order: String::new(),
            subgroup: "s".into(),
            subgroup_order: String::new(),
            order: String::new(),
            ingredients: Vec::new(),
            products: Vec::new(),
        }
    }

    #[test]
    fn the_places_are_centred_above_the_bar_with_one_panel_inside() {
        let w = window((1856, 1016), 1.0, 96.0);
        assert_eq!(w, [704.0, 186.0, 448.0, 548.0], "the measured place at 1856 by 1016 with a bar of 96");
        assert_eq!(panel(w, 1.0), [716.0, 226.0, 424.0, 496.0], "12 in from the sides, 40 below the top");
        assert_eq!(panel(w, 1.0)[1] + 496.0 + 12.0, w[1] + 548.0, "and 12 above the bottom");
        let close = close(w, 1.0);
        assert_eq!(close[0] + close[2], 716.0 + 424.0, "the close button's right edge is the panel's");
    }

    #[test]
    fn a_plain_left_click_chooses_a_recipe_and_opens_a_tab_and_nothing_else_does() {
        let recipes = vec![recipe("gear", "intermediate"), recipe("pipe", "intermediate"), recipe("belt", "logistics")];
        let pages = crafting::pages(&recipes, |_| true);
        let mut panel_state = Panel::default();
        panel_state.open("intermediate");
        let cell = crafting::Hit::Recipe { row: 0, col: 1 };
        assert_eq!(
            click(Button::Left, Modifiers::None, cell, &pages, &panel_state, &recipes),
            Action::Choose("pipe".into())
        );
        assert_eq!(
            click(Button::Right, Modifiers::None, cell, &pages, &panel_state, &recipes),
            Action::Nothing,
            "a right click"
        );
        assert_eq!(click(Button::Left, Modifiers::Shift, cell, &pages, &panel_state, &recipes), Action::Nothing);
        assert_eq!(click(Button::Middle, Modifiers::None, cell, &pages, &panel_state, &recipes), Action::Nothing);
        let tab = crafting::Hit::Tab(1);
        assert_eq!(
            click(Button::Left, Modifiers::None, tab, &pages, &panel_state, &recipes),
            Action::Open("logistics".into())
        );
        assert_eq!(click(Button::Right, Modifiers::None, tab, &pages, &panel_state, &recipes), Action::Nothing);
    }

    #[test]
    fn a_crafter_with_no_recipe_shows_the_chooser_and_others_do_not() {
        let crafter = GuiState { recipes: Some(Vec::new()), ..Default::default() };
        assert!(shown(&crafter, Some("assembling-machine")));
        assert!(!shown(&crafter, Some("furnace")), "a furnace has no chooser");
        assert!(!shown(&GuiState { recipe: Some("gear".into()), ..crafter.clone() }, Some("assembling-machine")));
        assert!(!shown(&GuiState { fixed: true, ..crafter.clone() }, Some("assembling-machine")), "a fixed recipe");
        assert!(!shown(&GuiState { recipes: None, ..crafter }, Some("assembling-machine")), "until the recipes come");
    }

    #[test]
    fn the_chooser_has_the_mouse_over_its_close_button_grid_and_frame_only() {
        let w = window((1856, 1016), 1.0, 96.0);
        let recipes = vec![recipe("gear", "intermediate")];
        let pages = crafting::pages(&recipes, |_| true);
        let mut panel_state = Panel::default();
        panel_state.open("intermediate");
        let grid = grid(w, 1.0, &pages, &panel_state);
        let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(hit(centre(close(w, 1.0)), w, 1.0, &grid), Some(Hit::Close));
        assert_eq!(
            hit(centre(grid.cell(0, 0)), w, 1.0, &grid),
            Some(Hit::Crafting(crafting::Hit::Recipe { row: 0, col: 0 }))
        );
        assert_eq!(hit((w[0] + 2.0, w[1] + 2.0), w, 1.0, &grid), Some(Hit::Window));
        assert_eq!(hit((0.0, 0.0), w, 1.0, &grid), None, "outside the window");
    }
}
