//! The crafting panel of the character window: the recipes grouped as the game groups them, the group tabs, the
//! places of the tabs and cells, and what a click does with a recipe or a queue entry. All of it is pure and tested;
//! the drawing is in `inventory`.

use unleashed_assets::Words;
use unleashed_protocol::Recipe;

use crate::inventory::Modifiers;
use crate::quickbar::Button;

/// Recipes per row of the grid.
pub const COLUMNS: usize = 10;
/// Rows of the grid in view at once (the grid is 10 by 10 cells).
pub const VISIBLE_ROWS: usize = 10;
/// A cell's size, and the most tabs in a tab row, at interface scale 1 (px).
pub const CELL: f64 = 40.0;
const TABS_PER_ROW: usize = 6;
/// A tab row's height, at interface scale 1 (px).
pub const TAB_H: f64 = 72.0;
/// The grid's top in the first tab row, and its left edge, from the panel's top left (px).
const GRID_TOP: f64 = 84.0;
const GRID_LEFT: f64 = 12.0;

/// The most characters the search field takes.
pub const SEARCH_MAX: usize = 100;

/// The search field's text, and whether the keyboard is in it (typing goes there, not to the controls).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub text: String,
    pub typing: bool,
}

/// The rows of tabs a panel with `tabs` group tabs needs: at least one, six tabs to a row.
pub fn tab_rows(tabs: usize) -> usize {
    tabs.div_ceil(TABS_PER_ROW).max(1)
}

/// A grid's places: its tab rows (0 for a grid with no tabs) and the rows of recipes in view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub tab_rows: usize,
    pub rows: usize,
}

impl Shape {
    /// The shape of a panel with `tabs` group tabs and the ten rows in view that the character's and the chooser's have.
    pub fn full(tabs: usize) -> Self {
        Self { tab_rows: tab_rows(tabs), rows: VISIBLE_ROWS }
    }
}

/// One group of the crafting panel: its name and its rows of recipes, in the order the game shows them. A row holds
/// the indices of its recipes in the list the page was made from (the world's, sorted), so a page is kept while the
/// list is. A subgroup starts a new row, and a row holds at most [`COLUMNS`] recipes.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub group: String,
    pub rows: Vec<Vec<usize>>,
}

/// The pages of `recipes`, which come sorted by group, subgroup, order and name (as the world keeps them). Every
/// group has a page, found or not; only the recipes `found` accepts go into its rows, and a subgroup with none
/// makes no row. A page with no rows is a group with nothing found.
pub fn pages(recipes: &[Recipe], found: impl Fn(&Recipe) -> bool) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    // The subgroup of the last recipe that went into a row, in the group's page.
    let mut shown: Option<&str> = None;
    for (index, recipe) in recipes.iter().enumerate() {
        if pages.last().is_none_or(|p| p.group != recipe.group) {
            pages.push(Page { group: recipe.group.clone(), rows: Vec::new() });
            shown = None;
        }
        if !found(recipe) {
            continue;
        }
        let Some(page) = pages.last_mut() else { continue };
        let full = page.rows.last().is_none_or(|row| row.len() >= COLUMNS);
        if shown != Some(recipe.subgroup.as_str()) || full {
            page.rows.push(Vec::new());
        }
        shown = Some(recipe.subgroup.as_str());
        if let Some(row) = page.rows.last_mut() {
            row.push(index);
        }
    }
    pages
}

/// The pages of the recipe list, made again only when the list, the search text or whether the words are loaded
/// has changed.
#[derive(Debug, Default)]
pub struct PageCache {
    key: Option<(u64, String, bool)>,
    pages: Vec<Page>,
}

impl PageCache {
    /// Makes the pages of `recipes` for the search `text`, when `rev`, `text` or `loaded` is not what they were made
    /// from. A recipe is found when its name in `words` (its prototype name without them) has `text` in it, in lower
    /// case.
    pub fn update(&mut self, recipes: &[Recipe], rev: u64, text: &str, words: &Words, loaded: bool) {
        let key = (rev, text.to_string(), loaded);
        if self.key.as_ref() != Some(&key) {
            let needle = text.to_lowercase();
            self.pages = pages(recipes, |recipe| words.recipe(&recipe.name).to_lowercase().contains(&needle));
            self.key = Some(key);
        }
    }

    /// The pages as last updated.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }
}

/// What the mouse is over in the crafting panel: a group tab (its index among the pages), or a recipe cell: its row
/// (counted from the page's first row, so the scroll is in it) and its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Recipe { row: usize, col: usize },
}

/// The crafting panel's places at one size: the panel's rectangle in window pixels, the scale, the tabs, how many
/// recipes each row of the open page has, and the scroll (the first row in view).
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// The panel's top left in window pixels.
    origin: [f64; 2],
    scale: f64,
    /// The panel's width in interface pixels.
    width: f64,
    shape: Shape,
    tabs: usize,
    row_lens: Vec<usize>,
    scroll: usize,
    /// Which tabs can't be opened (their groups have nothing found); the others are all open.
    disabled: Vec<bool>,
}

impl Grid {
    /// The grid of the panel `panel` (x, y, width, height in window pixels) at window scale `scale`, with `shape`,
    /// `tabs` group tabs, the open page's `row_lens` (the recipes in each of its rows) and the first row in view `scroll`.
    pub fn new(panel: [f64; 4], scale: f64, shape: Shape, tabs: usize, row_lens: &[usize], scroll: usize) -> Self {
        let width = if scale > 0.0 { panel[2] / scale } else { 0.0 };
        Self {
            origin: [panel[0], panel[1]],
            scale,
            width,
            shape,
            tabs,
            row_lens: row_lens.to_vec(),
            scroll,
            disabled: Vec::new(),
        }
    }

    /// The same grid with the tabs `disabled` says disabled (one flag per tab, from the first).
    pub fn disabled(mut self, disabled: Vec<bool>) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether tab `n` is disabled.
    pub fn is_disabled(&self, n: usize) -> bool {
        self.disabled.get(n).copied().unwrap_or(false)
    }

    /// The top of the recipe grid in interface pixels: below the tab rows (with none, 72 higher than with one).
    fn grid_top(&self) -> f64 {
        GRID_TOP + TAB_H * (self.shape.tab_rows as f64 - 1.0)
    }

    /// How many rows of recipes are in view.
    pub fn rows(&self) -> usize {
        self.shape.rows
    }

    /// How many tabs are drawn and can be hit: all of them, or none when the grid has no tab rows.
    pub fn tab_count(&self) -> usize {
        if self.shape.tab_rows == 0 { 0 } else { self.tabs }
    }

    /// The width of a tab in interface pixels: the panel's width shared by the tabs of a row, which is up to six (so
    /// with more tabs each is a sixth, in every row).
    fn tab_width(&self) -> f64 {
        self.width / self.tabs.clamp(1, TABS_PER_ROW) as f64
    }

    /// A rectangle given in interface pixels from the panel's top left, in window pixels.
    fn at(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        [self.origin[0] + x * self.scale, self.origin[1] + y * self.scale, w * self.scale, h * self.scale]
    }

    /// A point in window pixels given in interface pixels from the panel's top left; None at scale 0.
    fn local(&self, point: (f64, f64)) -> Option<[f64; 2]> {
        (self.scale > 0.0).then(|| [(point.0 - self.origin[0]) / self.scale, (point.1 - self.origin[1]) / self.scale])
    }

    /// Tab `n`'s rectangle in window pixels. The tabs go in rows of six from the top, from the panel's left.
    pub fn tab(&self, n: usize) -> [f64; 4] {
        let row = n / TABS_PER_ROW;
        let w = self.tab_width();
        self.at(w * (n % TABS_PER_ROW) as f64, TAB_H * row as f64, w, TAB_H)
    }

    /// The rectangle in window pixels of the recipe cell at `row` (counted from the open page's first row) and `col`,
    /// where it is drawn now: out of the recess when its row is not in view.
    pub fn cell(&self, row: usize, col: usize) -> [f64; 4] {
        let y = self.grid_top() + CELL * (row as f64 - self.scroll as f64);
        self.at(GRID_LEFT + CELL * col as f64, y, CELL, CELL)
    }

    /// The first row of the recess, where the "Nothing found" band goes, in window pixels.
    pub fn band(&self) -> [f64; 4] {
        let [x, y, w, _] = self.recess_local();
        self.at(x, y, w, CELL)
    }

    /// The recess behind the grid's cells, in window pixels.
    pub fn recess(&self) -> [f64; 4] {
        let [x, y, w, h] = self.recess_local();
        self.at(x, y, w, h)
    }

    /// The recess in interface pixels from the panel's top left: x, y, width, height.
    fn recess_local(&self) -> [f64; 4] {
        [GRID_LEFT, self.grid_top(), CELL * COLUMNS as f64, CELL * self.shape.rows as f64]
    }

    /// Whether the point is over the recipe grid's recess (where the wheel scrolls).
    pub fn over_recess(&self, point: (f64, f64)) -> bool {
        self.local(point).is_some_and(|p| inside(self.recess_local(), p))
    }

    /// What the point is over in the panel: a tab, or a recipe's cell (only where a recipe is). None elsewhere.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        let [x, y] = self.local(point)?;
        let tab_bottom = TAB_H * self.shape.tab_rows as f64;
        if y >= 0.0 && y < tab_bottom && x >= 0.0 && x < self.width {
            let row = (y / TAB_H) as usize;
            let col = (x / self.tab_width()) as usize;
            let n = row * TABS_PER_ROW + col.min(TABS_PER_ROW - 1);
            return (n < self.tabs && !self.is_disabled(n)).then_some(Hit::Tab(n));
        }
        if inside(self.recess_local(), [x, y]) {
            let [left, top, _, _] = self.recess_local();
            let col = ((x - left) / CELL) as usize;
            let row = self.scroll + ((y - top) / CELL) as usize;
            let filled = self.row_lens.get(row).is_some_and(|len| col < *len && col < COLUMNS);
            return filled.then_some(Hit::Recipe { row, col });
        }
        None
    }
}

/// Whether the point is inside the rectangle (x, y, width, height), in the same units.
fn inside(r: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

/// How many a click makes of a recipe, or takes off a queue entry. The left button makes 1 (takes 1 off), the right
/// 5, and Shift with the left all of `all` (what can be made, or the entry's count). Nothing else does anything: the
/// middle button, Ctrl, and Shift with the right button. The caller cuts the number to what there is.
pub fn click(button: Button, with: Modifiers, all: u32) -> Option<u32> {
    match (button, with) {
        (Button::Left, Modifiers::None) => Some(1),
        (Button::Right, Modifiers::None) => Some(5),
        (Button::Left, Modifiers::Shift) => Some(all),
        _ => None,
    }
}

/// A click as the log names it: the button, with its key before it (`shift+left`).
pub fn press_name(button: Button, with: Modifiers) -> String {
    let key = match with {
        Modifiers::None => "",
        Modifiers::Shift => "shift+",
        Modifiers::Ctrl => "ctrl+",
    };
    let name = match button {
        Button::Left => "left",
        Button::Right => "right",
        Button::Middle => "middle",
        Button::Other => "other",
    };
    format!("{key}{name}")
}

/// The panel's state: the group open, by name (kept while the window is shut; the first group with something is
/// shown when it is gone or none was chosen), the scroll in rows of the open page, and the search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    /// The chosen group's name; None until one is opened.
    pub group: Option<String>,
    /// The first row in view, in rows of the open page.
    pub scroll: usize,
    /// The search, while it is open (its field is shown); None without one.
    pub search: Option<Search>,
}

impl Panel {
    /// The index of the open page among `pages`: the chosen group's when it has rows, else the first with rows. None
    /// when no page has a row.
    pub fn page(&self, pages: &[Page]) -> Option<usize> {
        let chosen = self
            .group
            .as_deref()
            .and_then(|group| pages.iter().position(|page| page.group == group && !page.rows.is_empty()));
        chosen.or_else(|| pages.iter().position(|page| !page.rows.is_empty()))
    }

    /// The search text ("" without a search).
    pub fn search_text(&self) -> &str {
        self.search.as_ref().map_or("", |search| search.text.as_str())
    }

    /// Changes the search text (when there is a search), and the scroll goes back to the top.
    pub fn set_search_text(&mut self, text: String) {
        if let Some(search) = self.search.as_mut() {
            search.text = text;
        }
        self.scroll = 0;
    }

    /// Opens the tab of `group`: its scroll starts at its first row.
    pub fn open(&mut self, group: &str) {
        self.group = Some(group.to_string());
        self.scroll = 0;
    }

    /// The scroll for a page of `rows` rows with `visible` in view: the stored one, cut to the rows out of view.
    pub fn scroll(&self, rows: usize, visible: usize) -> usize {
        self.scroll.min(rows.saturating_sub(visible))
    }

    /// Moves the scroll by `by` rows (up is negative) on a page of `rows` rows with `visible` in view, within what is out
    /// of view.
    pub fn scroll_by(&mut self, by: isize, rows: usize, visible: usize) {
        let most = rows.saturating_sub(visible) as isize;
        self.scroll = (self.scroll(rows, visible) as isize + by).clamp(0, most) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(name: &str, group: &str, subgroup: &str) -> Recipe {
        Recipe {
            name: name.into(),
            energy: 1.0,
            group: group.into(),
            group_order: String::new(),
            subgroup: subgroup.into(),
            subgroup_order: String::new(),
            order: String::new(),
            ingredients: Vec::new(),
            products: Vec::new(),
        }
    }

    /// Names of a page's rows, as "a b|c" (row by row, `|` between rows).
    fn rows_of(page: &Page, recipes: &[Recipe]) -> String {
        page.rows
            .iter()
            .map(|row| row.iter().map(|&i| recipes[i].name.as_str()).collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("|")
    }

    /// A panel of 424 x 496 window pixels at scale 2, at (10, 20).
    fn panel() -> [f64; 4] {
        [10.0, 20.0, 848.0, 992.0]
    }

    #[test]
    fn tab_rows_are_six_to_a_row_and_at_least_one() {
        assert_eq!([0, 1, 6, 7, 12, 13].map(tab_rows), [1, 1, 1, 2, 2, 3]);
    }

    #[test]
    fn a_subgroup_starts_a_row_and_a_row_holds_ten() {
        let mut list: Vec<Recipe> = (1..=11).map(|i| recipe(&format!("a{i:02}"), "g", "s")).collect();
        list.push(recipe("b1", "g", "t"));
        list.push(recipe("c1", "h", "u"));
        let made = pages(&list, |_| true);
        assert_eq!(made.iter().map(|p| p.group.as_str()).collect::<Vec<_>>(), ["g", "h"]);
        let first = rows_of(&made[0], &list);
        assert_eq!(first.split('|').map(|row| row.split(' ').count()).collect::<Vec<_>>(), [10, 1, 1]);
        assert!(first.ends_with("|b1"), "a new subgroup goes on a new row");
        assert_eq!(rows_of(&made[1], &list), "c1");
    }

    #[test]
    fn no_recipes_no_pages() {
        assert!(pages(&[], |_| true).is_empty());
    }

    #[test]
    fn the_tabs_share_the_width_of_their_row() {
        // Four tabs: each a quarter of the 424 pixels (of 848 window pixels at scale 2).
        let grid = Grid::new(panel(), 2.0, Shape::full(4), 4, &[], 0);
        assert_eq!(grid.tab(1), [10.0 + 212.0, 20.0, 212.0, 144.0]);
        // More than six tabs: each is a sixth in every row, so the second row's tabs don't stretch.
        let grid = Grid::new(panel(), 2.0, Shape::full(8), 8, &[], 0);
        let sixth = 848.0 / 6.0;
        assert_eq!(grid.tab(0), [10.0, 20.0, sixth, 144.0], "the first row: a sixth each");
        assert_eq!(grid.tab(7), [10.0 + sixth, 20.0 + 144.0, sixth, 144.0], "the second row: a sixth too");
        let centre = (10.0 + sixth * 1.5, 20.0 + 144.0 + 72.0);
        assert_eq!(grid.hit(centre), Some(Hit::Tab(7)), "the middle of the second row's second tab");
    }

    #[test]
    fn the_grid_starts_below_the_tab_rows() {
        // One tab row: the recess at 84 pixels; two tab rows: at 156.
        let one = Grid::new(panel(), 2.0, Shape::full(6), 6, &[], 0);
        assert_eq!(one.recess(), [10.0 + 24.0, 20.0 + 168.0, 800.0, 800.0]);
        let two = Grid::new(panel(), 2.0, Shape::full(7), 7, &[], 0);
        assert_eq!(two.recess()[1], 20.0 + 2.0 * (84.0 + 72.0));
        assert!(!one.over_recess((10.0 + 24.0 + 1.0, 20.0 + 100.0)), "above the grid is the tabs' row");
    }

    #[test]
    fn a_cell_is_40_and_the_scroll_moves_the_rows_up() {
        let grid = Grid::new(panel(), 1.0, Shape::full(1), 1, &[10, 10, 10], 1);
        assert_eq!(grid.cell(1, 0), [10.0 + 12.0, 20.0 + 84.0, 40.0, 40.0], "row 1 is the first in view");
        assert_eq!(grid.cell(0, 0)[1], 20.0 + 84.0 - 40.0, "the row above the view is out of it");
        let cell = grid.cell(2, 9);
        assert_eq!(cell[0], 10.0 + 12.0 + 9.0 * 40.0);
    }

    #[test]
    fn a_click_finds_a_tab_or_a_filled_cell_and_nothing_else() {
        let grid = Grid::new(panel(), 1.0, Shape::full(2), 2, &[10, 3], 0);
        let at = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let scaled = |g: &Grid, r: [f64; 4]| g.hit(at(r));
        assert_eq!(scaled(&grid, grid.tab(1)), Some(Hit::Tab(1)));
        assert_eq!(scaled(&grid, grid.cell(0, 9)), Some(Hit::Recipe { row: 0, col: 9 }));
        assert_eq!(scaled(&grid, grid.cell(1, 2)), Some(Hit::Recipe { row: 1, col: 2 }));
        assert_eq!(scaled(&grid, grid.cell(1, 3)), None, "no recipe there");
        assert_eq!(scaled(&grid, grid.cell(5, 0)), None, "no such row");
        assert_eq!(grid.hit((10.0 + 2.0, 20.0 + 84.0 + 10.0)), None, "the recess's margin is nothing");
        assert_eq!(grid.hit((5.0, 5.0)), None, "outside the panel");
    }

    #[test]
    fn with_a_scroll_the_row_is_counted_from_the_first_page_row() {
        let rows = [10usize; 12];
        let grid = Grid::new(panel(), 1.0, Shape::full(1), 1, &rows, 2);
        // The first row in view is row 2; the cell below it is row 3.
        let [x, y, w, h] = grid.cell(2, 4);
        let centre = (x + w / 2.0, y + h / 2.0);
        assert_eq!(grid.hit(centre), Some(Hit::Recipe { row: 2, col: 4 }));
        assert_eq!(grid.hit((centre.0, centre.1 + 40.0)), Some(Hit::Recipe { row: 3, col: 4 }));
        assert!(grid.over_recess(centre));
    }

    #[test]
    fn the_click_table_makes_one_five_or_all_and_nothing_else() {
        use crate::quickbar::Button::{Left, Middle, Right};
        use Modifiers::{Ctrl, None as Plain, Shift};
        assert_eq!(click(Left, Plain, 247), Some(1));
        assert_eq!(click(Right, Plain, 247), Some(5));
        assert_eq!(click(Left, Shift, 247), Some(247));
        assert_eq!(click(Left, Shift, 0), Some(0), "the caller sees nothing to make");
        for (button, with) in [(Middle, Plain), (Left, Ctrl), (Right, Ctrl), (Right, Shift)] {
            assert_eq!(click(button, with, 247), None, "{button:?} {with:?}");
        }
    }

    #[test]
    fn a_click_is_named_with_its_key() {
        use crate::quickbar::Button::{Left, Right};
        assert_eq!(press_name(Left, Modifiers::None), "left");
        assert_eq!(press_name(Right, Modifiers::Shift), "shift+right");
        assert_eq!(press_name(Left, Modifiers::Ctrl), "ctrl+left");
    }

    #[test]
    fn the_page_cache_is_made_again_only_when_the_revision_changes() {
        let mut cache = PageCache::default();
        let words = Words::default();
        let first = [recipe("a", "g", "s")];
        cache.update(&first, 1, "", &words, false);
        assert_eq!(cache.pages().len(), 1);
        // The same revision keeps the pages, whatever the list now is.
        cache.update(&[recipe("a", "g", "s"), recipe("b", "h", "s")], 1, "", &words, false);
        assert_eq!(cache.pages().len(), 1, "same revision: not made again");
        cache.update(&[recipe("a", "g", "s"), recipe("b", "h", "s")], 2, "", &words, false);
        assert_eq!(cache.pages().len(), 2);
        assert_eq!(cache.pages()[1].rows, [vec![1]], "the indices of the list");
    }

    #[test]
    fn the_panel_opens_the_chosen_group_or_the_first() {
        let list = [recipe("a", "first", "s"), recipe("b", "second", "s")];
        let pages = pages(&list, |_| true);
        let mut panel = Panel::default();
        assert_eq!(panel.page(&pages), Some(0), "none chosen: the first");
        panel.open("second");
        assert_eq!(panel.page(&pages), Some(1));
        panel.group = Some("gone".into());
        assert_eq!(panel.page(&pages), Some(0), "a group that is gone: the first");
        assert_eq!(Panel::default().page(&[]), None, "no pages, no page");
    }

    #[test]
    fn opening_a_tab_starts_its_scroll_and_the_scroll_stays_in_the_rows() {
        let mut panel = Panel { group: None, scroll: 5, search: None };
        panel.open("g");
        assert_eq!((panel.group.as_deref(), panel.scroll), (Some("g"), 0));
        panel.scroll_by(3, 12, VISIBLE_ROWS);
        assert_eq!(panel.scroll, 2, "12 rows, 10 in view: 2 out of view");
        panel.scroll_by(-5, 12, VISIBLE_ROWS);
        assert_eq!(panel.scroll, 0, "not above the top");
        panel.scroll_by(1, 8, VISIBLE_ROWS);
        assert_eq!(panel.scroll, 0, "a page that fits does not scroll");
        panel.scroll = 9;
        assert_eq!(panel.scroll(10, VISIBLE_ROWS), 0, "cut to what there is");
    }

    #[test]
    fn a_search_keeps_the_groups_and_only_the_found_recipes_in_rows() {
        let list =
            [recipe("gear", "g", "s"), recipe("belt", "g", "t"), recipe("pipe", "g", "u"), recipe("chest", "h", "v")];
        let made = pages(&list, |r| r.name != "belt" && r.name != "chest");
        assert_eq!(made.iter().map(|p| p.group.as_str()).collect::<Vec<_>>(), ["g", "h"], "every group is a page");
        assert_eq!(rows_of(&made[0], &list), "gear|pipe", "a subgroup with nothing found makes no row");
        assert!(made[1].rows.is_empty(), "a group with nothing found has no rows");
    }

    #[test]
    fn the_page_is_the_chosen_group_with_rows_else_the_first_with_rows_else_none() {
        let list = [recipe("gear", "g", "s"), recipe("chest", "h", "v")];
        let made = pages(&list, |r| r.name == "chest");
        let mut panel = Panel::default();
        assert_eq!(panel.page(&made), Some(1), "the first with rows");
        panel.open("g");
        assert_eq!(panel.page(&made), Some(1), "the chosen group has no rows: the first with some");
        assert_eq!(panel.group.as_deref(), Some("g"), "the chosen group is kept");
        assert_eq!(panel.page(&pages(&list, |_| false)), None, "nothing found: no page");
    }

    #[test]
    fn a_grid_with_no_tab_rows_has_no_tabs_and_a_recess_of_the_rows_it_is_given() {
        let shape = Shape { tab_rows: 0, rows: 3 };
        let grid = Grid::new(panel(), 1.0, shape, 2, &[10, 3, 1], 0);
        assert_eq!(grid.tab_count(), 0, "no tab is drawn or hit");
        assert_eq!(grid.recess()[3], 120.0, "three rows of 40");
        assert_eq!(grid.recess()[1], 20.0 + 12.0, "from 12 below the panel's top");
        let [x, y, w, h] = grid.cell(0, 0);
        assert_eq!(grid.hit((x + w / 2.0, y + h / 2.0)), Some(Hit::Recipe { row: 0, col: 0 }));
        assert_eq!(grid.hit((10.0 + 2.0, 20.0 + 2.0)), None, "where a tab would be is nothing");
        assert!(!grid.over_recess((x + w / 2.0, grid.cell(3, 0)[1] + 20.0)), "the fourth row is out of the recess");
    }

    #[test]
    fn a_grid_of_three_rows_with_a_tab_row_has_no_cell_below_its_third_row() {
        let grid = Grid::new(panel(), 1.0, Shape { tab_rows: 1, rows: 3 }, 1, &[10, 10, 10, 10], 0);
        let [x, y, w, h] = grid.cell(3, 0);
        assert_eq!(grid.hit((x + w / 2.0, y + h / 2.0)), None, "the fourth row is out of the recess");
        let [x, y, w, h] = grid.cell(2, 0);
        assert_eq!(grid.hit((x + w / 2.0, y + h / 2.0)), Some(Hit::Recipe { row: 2, col: 0 }));
    }

    #[test]
    fn a_disabled_tab_can_not_be_hit() {
        let grid = Grid::new([0.0, 0.0, 848.0, 992.0], 1.0, Shape::full(2), 2, &[], 0).disabled(vec![false, true]);
        assert!(grid.is_disabled(1) && !grid.is_disabled(0));
        let [x, y, w, h] = grid.tab(1);
        assert_eq!(grid.hit((x + w / 2.0, y + h / 2.0)), None, "a disabled tab is not a hit");
        let [x, y, w, h] = grid.tab(0);
        assert_eq!(grid.hit((x + w / 2.0, y + h / 2.0)), Some(Hit::Tab(0)));
    }

    #[test]
    fn the_search_text_is_found_in_lower_case_with_the_words_names() {
        let mut cache = PageCache::default();
        let list = [recipe("iron-gear-wheel", "g", "s"), recipe("belt", "g", "t")];
        let mut words = Words::default();
        words.recipes.insert(
            "belt".to_string(),
            unleashed_assets::words::Word { name: "Transport Belt".to_string(), description: String::new() },
        );
        cache.update(&list, 1, "GEAR", &words, true);
        assert_eq!(rows_of(&cache.pages()[0], &list), "iron-gear-wheel");
        cache.update(&list, 1, "port be", &words, true);
        assert_eq!(rows_of(&cache.pages()[0], &list), "belt", "the words' name, lower case");
        cache.update(&list, 1, "belt fast", &words, true);
        assert!(cache.pages()[0].rows.is_empty(), "a space in the text must be in the name");
    }

    #[test]
    fn a_change_of_the_text_goes_back_to_the_top_and_only_with_a_search() {
        let mut panel = Panel { group: None, scroll: 4, search: Some(Search::default()) };
        panel.set_search_text("gear".into());
        assert_eq!((panel.search_text(), panel.scroll), ("gear", 0));
        let mut shut = Panel { group: None, scroll: 4, search: None };
        shut.set_search_text("gear".into());
        assert_eq!((shut.search_text(), shut.scroll), ("", 0), "no search: nothing typed");
    }
}
