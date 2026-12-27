//! The item picker: the window a filter slot of an inserter or a splitter opens when it is pressed with an empty hand.
//! It lists every item a player can choose, grouped as the crafting panel groups them (the same tabs, rows and cells as
//! the recipe chooser), and a click on an item sets the slot's filter to it. Its window sits over the slot it was
//! opened for, and its places are the chooser's, so it draws with the chooser's helpers.

use unleashed_assets::gui::{GuiDb, ItemPlace};
use unleashed_protocol::Recipe;
use unleashed_render::{Renderer, UiQuad};
use unleashed_world::sort_recipes;

use crate::chooser;
use crate::crafting::{self, Page, Panel};
use crate::inventory::{self, Modifiers};
use crate::quickbar::Button;
use crate::ui::Ui;

/// The items a player can choose, as recipes without parts (their names are the items'), sorted, and their pages. They
/// are made again only when the number of items changes.
#[derive(Default)]
pub struct Items {
    count: Option<usize>,
    list: Vec<Recipe>,
    pages: Vec<Page>,
}

impl Items {
    /// Makes the lists from the interface's items, when their number is not the one made last. Without an interface
    /// there are no items.
    pub fn update(&mut self, gui: Option<&GuiDb>) {
        let places: &[ItemPlace] = match gui {
            Some(gui) => &gui.items,
            None => &[],
        };
        if self.count == Some(places.len()) {
            return;
        }
        let mut list: Vec<Recipe> = places.iter().map(recipe_of).collect();
        sort_recipes(&mut list);
        self.pages = crafting::pages(&list, |_| true);
        self.list = list;
        self.count = Some(places.len());
    }

    /// The items, sorted; the pages' indices are into this list.
    pub fn list(&self) -> &[Recipe] {
        &self.list
    }

    /// The groups' pages.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }
}

/// An item's place as a recipe without parts, for the lists and the crafting panel's sort.
fn recipe_of(place: &ItemPlace) -> Recipe {
    Recipe {
        name: place.name.clone(),
        energy: 0.0,
        group: place.group.clone(),
        group_order: place.group_order.clone(),
        subgroup: place.subgroup.clone(),
        subgroup_order: place.subgroup_order.clone(),
        order: place.order.clone(),
        ingredients: Vec::new(),
        products: Vec::new(),
    }
}

/// Where the item `name` is on the pages: its group, and its row (counted from the group's first row) and column. None
/// when there is no item of that name, or none is given.
pub fn find(items: &Items, name: Option<&str>) -> Option<(String, usize, usize)> {
    let name = name?;
    let index = items.list().iter().position(|item| item.name == name)?;
    let group = &items.list()[index].group;
    let page = items.pages().iter().find(|page| &page.group == group)?;
    let (row, col) = page
        .rows
        .iter()
        .enumerate()
        .find_map(|(row, cells)| cells.iter().position(|&i| i == index).map(|col| (row, col)))?;
    Some((group.clone(), row, col))
}

/// Scrolls `panel` just far enough that `row` of the open page is in view: it moves up to the row when the row is above
/// the view, down to make it the last row when it is below, and not at all when it is in view.
pub fn scroll_to(panel: &mut Panel, row: usize) {
    let top = panel.scroll;
    if row < top {
        panel.scroll = row;
    } else if row >= top + crafting::VISIBLE_ROWS {
        panel.scroll = row + 1 - crafting::VISIBLE_ROWS;
    }
}

/// An open picker: the screen's unit, the filter slot it was opened for (from 1), and its panel (the open tab and the
/// scroll).
pub struct Open {
    pub unit: u64,
    pub slot: u32,
    pub panel: Panel,
}

impl Open {
    /// The picker for filter `slot` of `unit`, with the item the slot holds (`item`) shown in its group's tab, scrolled
    /// to its row. Without one, or when the item is not listed, the first tab is open at the top.
    pub fn new(unit: u64, slot: u32, item: Option<&str>, items: &Items) -> Self {
        let mut panel = Panel::default();
        match find(items, item) {
            Some((group, row, _)) => {
                panel.open(&group);
                scroll_to(&mut panel, row);
            }
            None => {
                if let Some(first) = items.pages().first() {
                    panel.open(&first.group);
                }
            }
        }
        Self { unit, slot, panel }
    }
}

/// The picker's window over `slot` (its rectangle in window pixels), inside a window of `size` pixels with a quickbar
/// `bar_height` high at the bottom, at window scale `scale`, with `tab_rows` tab rows. Returns the window's rectangle and
/// the scale it is drawn at: the window's scale, or less when the chooser's size doesn't fit (its width in the window, its
/// height above the bar). It is placed with its top left at the slot's and moved up by its height and in from the right
/// edge, so that it stays on the window; at least 0 on each side.
pub fn window(slot: [f64; 4], size: (u32, u32), scale: f64, bar_height: f64, tab_rows: usize) -> ([f64; 4], f64) {
    let height = chooser::HEIGHT + chooser::extra(tab_rows, 1.0);
    let fit = scale.min(f64::from(size.0) / chooser::WIDTH).min((f64::from(size.1) - bar_height) / height);
    let (w, h) = (chooser::WIDTH * fit, height * fit);
    let x = slot[0].min(f64::from(size.0) - w).max(0.0);
    let y = (slot[1] - h).max(0.0);
    ([x, y, w, h], fit)
}

/// What the picker shows at one frame: the window's size and scale, the slot it is over (window pixels), the items, the
/// panel's state, the item the slot holds (if any), the mouse and the title.
pub struct View<'a> {
    pub size: (u32, u32),
    pub scale: f64,
    /// The quickbar's height at the bottom of the window (px): the picker stays above it.
    pub bar_height: f64,
    /// The slot it was opened for, in window pixels.
    pub slot: [f64; 4],
    pub items: &'a Items,
    pub panel: &'a Panel,
    /// The slot's item, if it has one.
    pub chosen: Option<&'a str>,
    pub cursor: Option<(f64, f64)>,
    /// The title's words (`set-filter`).
    pub title: &'a str,
}

/// What a drawing of the picker depends on: when it differs from the last, the picker is drawn again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    size: (u32, u32),
    scale: f64,
    bar_height: f64,
    slot: [f64; 4],
    hit: Option<chooser::Hit>,
    panel: Panel,
    count: usize,
    chosen: Option<String>,
    title: String,
    /// The pictures that have come (`Ui::arrivals`): cells drawn without theirs are drawn again.
    arrivals: u64,
}

/// The picker's drawn quads, made again only when what it shows has changed.
#[derive(Default)]
pub struct Window {
    quads: Vec<UiQuad>,
    drawn: Option<Key>,
}

impl Window {
    /// Draws the picker for `view` when `gui` and the view are there, else clears it. True when the quads changed.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            let changed = self.drawn.take().is_some();
            self.quads.clear();
            return changed;
        };
        let rows = crafting::tab_rows(view.items.pages().len());
        let (rect, scale) = window(view.slot, view.size, view.scale, view.bar_height, rows);
        let grid = chooser::grid(rect, scale, view.items.pages(), view.panel);
        let key = Key {
            size: view.size,
            scale: view.scale,
            bar_height: view.bar_height,
            slot: view.slot,
            hit: view.cursor.and_then(|p| chooser::hit(p, rect, scale, &grid)),
            panel: view.panel.clone(),
            count: view.items.list().len(),
            chosen: view.chosen.map(String::from),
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

/// Draws the picker: its frame and panel, its title and close button, and the crafting grid's tabs and items, the
/// chosen item drawn as the hovered one.
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    key: &Key,
    grid: &crafting::Grid,
    out: &mut Vec<UiQuad>,
) {
    let rows = crafting::tab_rows(view.items.pages().len());
    let (rect, s) = window(view.slot, view.size, view.scale, view.bar_height, rows);
    inventory::frame(ui, out, gui, rect, &[chooser::panel(rect, s, rows)], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [rect[0] + chooser::INSET * s, rect[1] + chooser::TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, view.title, inventory::TITLE_COLOUR, s);
    }
    let mut glow = None;
    let hovered_close = key.hit == Some(chooser::Hit::Close);
    inventory::close_button(ui, out, gui, &mut glow, chooser::close(rect, s), hovered_close, s);
    let pages = view.items.pages();
    let open = key.panel.page(pages);
    let scroll = open.map_or(0, |i| key.panel.scroll(pages[i].rows.len()));
    let hovered = match key.hit {
        Some(chooser::Hit::Crafting(hit)) => Some(hit),
        _ => None,
    };
    inventory::draw_crafting(
        ui,
        renderer,
        gui,
        grid,
        pages,
        open,
        scroll,
        hovered,
        view.items.list(),
        |_| None,
        &gui.icons,
        view.chosen,
        s,
        out,
        &mut glow,
    );
    // The hovered button's glow falls on its neighbours, so it is drawn last.
    if let Some((look, at)) = glow {
        ui.glow(out, look, at, s);
    }
}

/// What a plain left click on the picker's grid `hit` does: it opens a tab, or chooses the item its cell names on the
/// open page. Any other button or modifier does nothing.
pub fn click(button: Button, with: Modifiers, hit: crafting::Hit, items: &Items, panel: &Panel) -> chooser::Action {
    if button != Button::Left || with != Modifiers::None {
        return chooser::Action::Nothing;
    }
    match hit {
        crafting::Hit::Tab(n) => {
            items.pages().get(n).map_or(chooser::Action::Nothing, |page| chooser::Action::Open(page.group.clone()))
        }
        crafting::Hit::Recipe { row, col } => {
            let Some(page) = panel.page(items.pages()) else { return chooser::Action::Nothing };
            let Some(&index) = items.pages()[page].rows.get(row).and_then(|cells| cells.get(col)) else {
                return chooser::Action::Nothing;
            };
            items.list().get(index).map_or(chooser::Action::Nothing, |item| chooser::Action::Choose(item.name.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, group: &str, subgroup: &str, order: &str) -> ItemPlace {
        ItemPlace {
            name: name.into(),
            group: group.into(),
            group_order: group.into(),
            subgroup: subgroup.into(),
            subgroup_order: subgroup.into(),
            order: order.into(),
        }
    }

    /// The items of `places`, made into `Items` as the interface's list would be.
    fn items_of(places: Vec<ItemPlace>) -> Items {
        let gui = GuiDb { items: places, ..Default::default() };
        let mut items = Items::default();
        items.update(Some(&gui));
        items
    }

    #[test]
    fn two_subgroups_give_two_rows_in_the_subgroups_order() {
        let items = items_of(vec![place("x", "g", "b", "a"), place("y", "g", "a", "a")]);
        let pages = items.pages();
        assert_eq!(pages.len(), 1, "one group");
        assert_eq!(pages[0].rows.len(), 2, "a subgroup starts a row");
        assert_eq!(items.list()[pages[0].rows[0][0]].name, "y", "subgroup a is first");
        assert_eq!(items.list()[pages[0].rows[1][0]].name, "x");
    }

    #[test]
    fn eleven_items_of_one_subgroup_give_a_row_of_ten_and_one() {
        let places = (0..11).map(|i| place(&format!("i{i:02}"), "g", "s", &format!("{i:02}"))).collect();
        let items = items_of(places);
        let lens: Vec<usize> = items.pages()[0].rows.iter().map(Vec::len).collect();
        assert_eq!(lens, [10, 1]);
    }

    #[test]
    fn the_items_are_made_again_only_when_their_number_changes() {
        let mut items = items_of(vec![place("a", "g", "s", "a")]);
        let gui = GuiDb { items: vec![place("b", "g", "s", "a")], ..Default::default() };
        items.update(Some(&gui));
        assert_eq!(items.list()[0].name, "a", "the same number keeps the list made last");
        let gui = GuiDb { items: vec![place("b", "g", "s", "a"), place("c", "g", "s", "b")], ..Default::default() };
        items.update(Some(&gui));
        assert_eq!(items.list().len(), 2, "a new number makes them again");
        items.update(None);
        assert!(items.list().is_empty(), "no interface, no items");
    }

    #[test]
    fn the_window_is_the_chooser_s_size_above_the_slot_and_on_the_window() {
        let at = |slot: [f64; 4], rows| window(slot, (1856, 1016), 1.0, 96.0, rows);
        assert_eq!(at([1088.0, 566.0, 40.0, 40.0], 1), ([1088.0, 18.0, 448.0, 548.0], 1.0));
        assert_eq!(at([1146.0, 528.0, 40.0, 40.0], 1).0[1], 0.0, "no higher than the top");
        assert_eq!(at([1700.0, 566.0, 40.0, 40.0], 1).0[0], 1408.0, "no further right than the edge");
        assert_eq!(at([1088.0, 566.0, 40.0, 40.0], 2).0[3], 620.0, "each tab row adds 72");
    }

    #[test]
    fn the_window_shrinks_to_fit_above_the_quickbar_and_within_the_width() {
        // 800 by 600 with a bar of 96: the height is the limit (504 of the 548), and the window is at the top.
        let (rect, scale) = window([100.0, 300.0, 40.0, 40.0], (800, 600), 1.0, 96.0, 1);
        assert!((scale - 504.0 / 548.0).abs() < 1e-9);
        assert_eq!(rect[1], 0.0, "from the top");
        assert!((rect[1] + rect[3] - 504.0).abs() < 1e-9, "its bottom is the quickbar's top");
        assert!((rect[2] - 448.0 * scale).abs() < 1e-9, "and as wide as its scale");
        // A narrow window: the width is the limit.
        let (_, narrow) = window([10.0, 500.0, 40.0, 40.0], (400, 1016), 1.0, 96.0, 1);
        assert!((narrow - 400.0 / 448.0).abs() < 1e-9);
        // The window's own scale is the most it is drawn at.
        assert_eq!(window([1088.0, 566.0, 40.0, 40.0], (1856, 1016), 0.5, 96.0, 1).1, 0.5);
    }

    #[test]
    fn a_picker_opened_on_an_item_shows_its_tab() {
        let places = vec![place("a", "ga", "s", "a"), place("b", "gb", "s", "a"), place("c", "gc", "s", "a")];
        let items = items_of(places);
        let open = Open::new(1, 1, Some("c"), &items);
        assert_eq!(open.panel.group.as_deref(), Some("gc"), "the third tab");
        assert_eq!(open.panel.scroll, 0);
        let first = Open::new(1, 1, None, &items);
        assert_eq!(first.panel.group.as_deref(), Some("ga"), "without an item the first tab");
    }

    #[test]
    fn an_item_on_row_14_is_the_last_row_in_view_with_a_scroll_of_5() {
        // Fifteen subgroups of one item each: one row each.
        let places = (0..15).map(|i| place(&format!("i{i:02}"), "g", &format!("s{i:02}"), "a")).collect();
        let items = items_of(places);
        let open = Open::new(1, 3, Some("i14"), &items);
        assert_eq!(open.panel.scroll, 5);
        assert_eq!(open.slot, 3);
        assert_eq!(find(&items, Some("i14")), Some(("g".into(), 14, 0)));
    }

    #[test]
    fn a_click_chooses_an_item_or_opens_a_tab_and_only_a_plain_left_click_counts() {
        let items = items_of(vec![place("a", "ga", "s", "a"), place("b", "gb", "s", "a")]);
        let panel = Panel::default();
        let cell = crafting::Hit::Recipe { row: 0, col: 0 };
        assert_eq!(click(Button::Left, Modifiers::None, cell, &items, &panel), chooser::Action::Choose("a".into()));
        assert_eq!(
            click(Button::Left, Modifiers::None, crafting::Hit::Tab(1), &items, &panel),
            chooser::Action::Open("gb".into())
        );
        assert_eq!(click(Button::Right, Modifiers::None, cell, &items, &panel), chooser::Action::Nothing);
        assert_eq!(click(Button::Left, Modifiers::Shift, cell, &items, &panel), chooser::Action::Nothing);
    }
}
