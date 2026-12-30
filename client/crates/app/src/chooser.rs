//! The recipe chooser: the window a crafter with no recipe shows over its machine window. It lists the machine's own
//! recipes (the screen's list) grouped as the crafting panel groups them, and a click on a recipe sends `set_recipe`
//! with it. E, Escape and its close button close the whole machine window (see `App::chest_input`), with no command
//! for the recipe. Its places are those of the brief: a window of 448 by 548 (at interface scale 1), centred above the
//! bar, with its one panel of 424 by 496 at 12 from the left and the right, 40 below the top and 12 above the bottom.
//! Each further tab row adds 72 to the window and the panel, as the character window's crafting panel does.

use unleashed_assets::gui::GuiDb;
use unleashed_protocol::{GuiState, Recipe};
use unleashed_render::{Renderer, UiQuad};
use unleashed_world::sort_recipes;

use crate::crafting::{self, Page, Panel, Shape};
use crate::inventory::{self, Modifiers};
use crate::machine::Kind;
use crate::quickbar::Button;
use crate::ui::Ui;

/// The window's size at interface scale 1 (px), with one tab row.
pub const WIDTH: f64 = 448.0;
pub const HEIGHT: f64 = 548.0;
/// The panel's inset from the window's left, right and bottom edges, its top below the title line, and its size.
pub const INSET: f64 = 12.0;
const TITLE: f64 = 40.0;
const PANEL_W: f64 = 424.0;
const PANEL_H: f64 = 496.0;
/// The title line's middle, and the close button's size (both at interface scale 1, px).
pub const TITLE_MIDDLE: f64 = 20.0;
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

/// Whether a screen is waiting for its chooser: a crafter (by its prototype's type) with no recipe and not `fixed`. The
/// machine window is then neither drawn nor clickable, but the mouse is still the chooser's (see `shown`).
pub fn waiting(screen: &GuiState, kind: Option<&str>) -> bool {
    kind.and_then(Kind::of) == Some(Kind::Crafter) && screen.recipe.is_none() && !screen.fixed
}

/// Whether the chooser is shown: a screen waiting for it whose recipes are in (until they are, nothing is shown).
pub fn shown(screen: &GuiState, kind: Option<&str>) -> bool {
    waiting(screen, kind) && screen.recipes.is_some()
}

/// The machine's recipes in the order the groups show them, and their pages. They are made again only when the
/// screen's list changes (`generation` counts the changes).
#[derive(Default)]
pub struct Pages {
    source: Option<Vec<Recipe>>,
    recipes: Vec<Recipe>,
    pages: Vec<Page>,
    generation: u64,
}

impl Pages {
    /// Makes the pages of the `screen`'s recipes, when they differ from the ones made last.
    pub fn update(&mut self, screen: &GuiState) {
        let list = screen.recipes.as_deref().unwrap_or(&[]);
        if self.source.as_deref() == Some(list) {
            return;
        }
        let mut sorted = list.to_vec();
        sort_recipes(&mut sorted);
        self.pages = crafting::pages(&sorted, |_| true);
        self.recipes = sorted;
        self.source = Some(list.to_vec());
        self.generation += 1;
    }

    /// The recipes, sorted; the pages' indices are into this list.
    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    /// The groups' pages.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// Counts the changes made, so a drawing can tell its pages are new.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// The chooser's shape: its tab rows for its groups, and the ten rows in view.
fn shape(pages: &[Page]) -> Shape {
    Shape::full(pages.len())
}

/// The height of a window of `shape` at interface scale 1 (px): the chooser's, with each tab row past the first 72 more
/// (or less, with none), and each row past the ten in view 40 more (or less).
pub fn height(shape: Shape) -> f64 {
    HEIGHT
        + crafting::TAB_H * (shape.tab_rows as f64 - 1.0)
        + crafting::CELL * (shape.rows as f64 - crafting::VISIBLE_ROWS as f64)
}

/// The window's rectangle (x, y, width, height) in window pixels, at window scale `scale`, with `shape`, in a `window`
/// of pixels above a bar `bar_height` high: centred in the space above the bar.
pub fn window(window: (u32, u32), scale: f64, bar_height: f64, shape: Shape) -> [f64; 4] {
    let (w, h) = (WIDTH * scale, height(shape) * scale);
    let x = ((f64::from(window.0) - w) / 2.0).floor();
    let y = ((f64::from(window.1) - bar_height - h) / 2.0).floor();
    [x, y, w, h]
}

/// The panel's rectangle in window pixels, inside the chooser `window`, with `shape`.
pub fn panel(window: [f64; 4], scale: f64, shape: Shape) -> [f64; 4] {
    let h = PANEL_H + height(shape) - HEIGHT;
    [window[0] + INSET * scale, window[1] + TITLE * scale, PANEL_W * scale, h * scale]
}

/// The close button's rectangle: its right edge at the panel's right, its middle on the title line's.
pub fn close(window: [f64; 4], scale: f64) -> [f64; 4] {
    let right = window[0] + (INSET + PANEL_W) * scale;
    [right - CLOSE * scale, window[1] + (TITLE_MIDDLE - CLOSE / 2.0) * scale, CLOSE * scale, CLOSE * scale]
}

/// The crafting grid of the chooser's panel in `window`, for the groups `pages` and the open one in `panel_state`.
/// Every group has a tab; a group with nothing to show is disabled.
pub fn grid(window: [f64; 4], scale: f64, pages: &[Page], panel_state: &Panel, shape: Shape) -> crafting::Grid {
    let rows_of_page: Vec<usize> =
        panel_state.page(pages).map(|i| pages[i].rows.iter().map(Vec::len).collect()).unwrap_or_default();
    let scroll = panel_state.scroll(rows_of_page.len(), shape.rows);
    let disabled = pages.iter().map(|page| page.rows.is_empty()).collect();
    let panel_rect = panel(window, scale, shape);
    crafting::Grid::new(panel_rect, scale, shape, pages.len(), &rows_of_page, scroll).disabled(disabled)
}

/// What the point is over in the chooser `window_rect` (at `scale`, with `grid` its crafting grid): the close button,
/// the crafting grid's tabs and cells, else the window's frame. None outside the window.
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
/// column name on the open page), and nothing else does anything.
pub fn click(button: Button, with: Modifiers, hit: crafting::Hit, pages: &Pages, panel_state: &Panel) -> Action {
    if button != Button::Left || with != Modifiers::None {
        return Action::Nothing;
    }
    match hit {
        crafting::Hit::Tab(n) => pages.pages().get(n).map_or(Action::Nothing, |page| Action::Open(page.group.clone())),
        crafting::Hit::Recipe { row, col } => {
            let Some(page) = panel_state.page(pages.pages()) else { return Action::Nothing };
            let Some(&index) = pages.pages()[page].rows.get(row).and_then(|cells| cells.get(col)) else {
                return Action::Nothing;
            };
            pages.recipes().get(index).map_or(Action::Nothing, |recipe| Action::Choose(recipe.name.clone()))
        }
    }
}

/// What the chooser shows at one frame: the window's size, scale and bar, the pages, the panel's state, the mouse and
/// the title.
pub struct View<'a> {
    pub window: (u32, u32),
    pub scale: f64,
    pub bar_height: f64,
    pub pages: &'a Pages,
    pub panel: &'a Panel,
    pub cursor: Option<(f64, f64)>,
    /// The title's words (`gui-assembling-machine`, `select-recipe`).
    pub title: &'a str,
}

/// What a drawing of the chooser depends on: when it differs from the last, the chooser is drawn again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    window: (u32, u32),
    scale: f64,
    bar_height: f64,
    hit: Option<Hit>,
    panel: Panel,
    generation: u64,
    title: String,
    /// The pictures that have come (`Ui::arrivals`): cells drawn without theirs are drawn again.
    arrivals: u64,
}

/// The chooser's drawn quads, made again only when what it shows has changed.
#[derive(Default)]
pub struct Window {
    quads: Vec<UiQuad>,
    drawn: Option<Key>,
}

impl Window {
    /// Draws the chooser for `view` when `gui` and the view are there, else clears it. True when the quads changed.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            let changed = self.drawn.take().is_some();
            self.quads.clear();
            return changed;
        };
        let shape = shape(view.pages.pages());
        let window_rect = window(view.window, view.scale, view.bar_height, shape);
        let grid = grid(window_rect, view.scale, view.pages.pages(), view.panel, shape);
        let key = Key {
            window: view.window,
            scale: view.scale,
            bar_height: view.bar_height,
            hit: view.cursor.and_then(|p| hit(p, window_rect, view.scale, &grid)),
            panel: view.panel.clone(),
            generation: view.pages.generation(),
            title: view.title.to_string(),
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, view, &key, &grid, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The quads as last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// Draws the chooser: its frame and panel, its title and close button, and the crafting grid's tabs and recipes (with
/// no counts).
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    key: &Key,
    grid: &crafting::Grid,
    out: &mut Vec<UiQuad>,
) {
    let s = view.scale;
    let shape = shape(view.pages.pages());
    let window_rect = window(view.window, s, view.bar_height, shape);
    inventory::frame(ui, out, gui, window_rect, &[panel(window_rect, s, shape)], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [window_rect[0] + INSET * s, window_rect[1] + TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, view.title, inventory::TITLE_COLOUR, s);
    }
    let mut glow = None;
    let hovered_close = key.hit == Some(Hit::Close);
    inventory::close_button(ui, out, gui, &mut glow, close(window_rect, s), hovered_close, s);
    let open = key.panel.page(view.pages.pages());
    let scroll = open.map_or(0, |i| key.panel.scroll(view.pages.pages()[i].rows.len(), shape.rows));
    let hovered = match key.hit {
        Some(Hit::Crafting(hit)) => Some(hit),
        _ => None,
    };
    inventory::draw_crafting(
        ui,
        renderer,
        gui,
        grid,
        view.pages.pages(),
        open,
        scroll,
        hovered,
        view.pages.recipes(),
        |_| None,
        &gui.recipe_icons,
        None,
        &[],
        s,
        out,
        &mut glow,
    );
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

    fn screen(recipes: Option<Vec<Recipe>>) -> GuiState {
        GuiState { recipes, ..Default::default() }
    }

    fn pages_of(list: Vec<Recipe>) -> Pages {
        let mut pages = Pages::default();
        pages.update(&screen(Some(list)));
        pages
    }

    #[test]
    fn the_places_are_centred_above_the_bar_with_one_panel_inside() {
        let w = window((1856, 1016), 1.0, 96.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS });
        assert_eq!(w, [704.0, 186.0, 448.0, 548.0], "the measured place at 1856 by 1016 with a bar of 96");
        assert_eq!(
            panel(w, 1.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS }),
            [716.0, 226.0, 424.0, 496.0],
            "12 in from the sides, 40 below the top"
        );
        assert_eq!(
            panel(w, 1.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS })[1] + 496.0 + 12.0,
            w[1] + 548.0,
            "and 12 above the bottom"
        );
        let close = close(w, 1.0);
        assert_eq!(close[0] + close[2], 716.0 + 424.0, "the close button's right edge is the panel's");
    }

    #[test]
    fn each_tab_row_past_the_first_makes_the_window_and_panel_72_higher() {
        let one = window((1856, 1016), 1.0, 96.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS });
        let two = window((1856, 1016), 1.0, 96.0, Shape { tab_rows: 2, rows: crafting::VISIBLE_ROWS });
        assert_eq!(two[3], one[3] + 72.0, "the window grows by one tab row");
        assert_eq!(
            panel(two, 1.0, Shape { tab_rows: 2, rows: crafting::VISIBLE_ROWS })[3],
            panel(one, 1.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS })[3] + 72.0,
            "and so does the panel"
        );
        // Seven groups need two rows of six: the window is 72 higher.
        let groups: Vec<Recipe> = (0..7).map(|i| recipe(&format!("r{i}"), &format!("g{i}"))).collect();
        let pages = pages_of(groups);
        assert_eq!(crafting::tab_rows(pages.pages().len()), 2);
    }

    #[test]
    fn a_plain_left_click_chooses_a_recipe_and_opens_a_tab_and_nothing_else_does() {
        let pages =
            pages_of(vec![recipe("gear", "intermediate"), recipe("pipe", "intermediate"), recipe("belt", "logistics")]);
        let mut panel_state = Panel::default();
        panel_state.open("intermediate");
        let cell = crafting::Hit::Recipe { row: 0, col: 1 };
        assert_eq!(click(Button::Left, Modifiers::None, cell, &pages, &panel_state), Action::Choose("pipe".into()));
        assert_eq!(click(Button::Right, Modifiers::None, cell, &pages, &panel_state), Action::Nothing, "a right click");
        assert_eq!(click(Button::Left, Modifiers::Shift, cell, &pages, &panel_state), Action::Nothing);
        assert_eq!(click(Button::Middle, Modifiers::None, cell, &pages, &panel_state), Action::Nothing);
        let tab = crafting::Hit::Tab(1);
        assert_eq!(click(Button::Left, Modifiers::None, tab, &pages, &panel_state), Action::Open("logistics".into()));
        assert_eq!(click(Button::Right, Modifiers::None, tab, &pages, &panel_state), Action::Nothing);
    }

    #[test]
    fn the_chooser_lists_the_machine_s_recipes_and_every_cell_names_one_of_them() {
        // The pages index the screen's recipes (sorted): every cell of the open group chooses one of them.
        let pages = pages_of(vec![recipe("pipe", "intermediate"), recipe("gear", "intermediate")]);
        let mut panel_state = Panel::default();
        panel_state.open("intermediate");
        let mut chosen: Vec<String> = (0..2)
            .filter_map(|col| {
                match click(Button::Left, Modifiers::None, crafting::Hit::Recipe { row: 0, col }, &pages, &panel_state)
                {
                    Action::Choose(name) => Some(name),
                    _ => None,
                }
            })
            .collect();
        chosen.sort();
        assert_eq!(chosen, vec!["gear".to_string(), "pipe".to_string()], "the machine's two recipes, and no others");
    }

    #[test]
    fn a_crafter_with_no_recipe_waits_for_its_chooser_and_shows_it_once_the_list_is_in() {
        let crafter = GuiState { recipes: None, ..Default::default() };
        assert!(waiting(&crafter, Some("assembling-machine")), "a crafter waits");
        assert!(!shown(&crafter, Some("assembling-machine")), "until the recipes come nothing is shown");
        let listed = GuiState { recipes: Some(Vec::new()), ..Default::default() };
        assert!(shown(&listed, Some("assembling-machine")));
        assert!(!waiting(&listed, Some("furnace")), "a furnace has no chooser");
        assert!(!waiting(&GuiState { recipe: Some("gear".into()), ..listed.clone() }, Some("assembling-machine")));
        assert!(!waiting(&GuiState { fixed: true, ..listed.clone() }, Some("assembling-machine")), "a fixed recipe");
    }

    #[test]
    fn the_pages_are_made_again_only_when_the_list_changes() {
        let mut pages = Pages::default();
        let list = vec![recipe("gear", "intermediate")];
        pages.update(&screen(Some(list.clone())));
        let made = pages.generation();
        pages.update(&screen(Some(list.clone())));
        assert_eq!(pages.generation(), made, "the same list keeps its pages");
        pages.update(&screen(Some(vec![recipe("gear", "intermediate"), recipe("pipe", "intermediate")])));
        assert_ne!(pages.generation(), made, "a new list makes new pages");
    }

    #[test]
    fn the_chooser_has_the_mouse_over_its_close_button_grid_and_frame_only() {
        let w = window((1856, 1016), 1.0, 96.0, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS });
        let pages = pages_of(vec![recipe("gear", "intermediate")]);
        let mut panel_state = Panel::default();
        panel_state.open("intermediate");
        let grid = grid(w, 1.0, pages.pages(), &panel_state, Shape { tab_rows: 1, rows: crafting::VISIBLE_ROWS });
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
