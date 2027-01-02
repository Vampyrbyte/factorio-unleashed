//! The item picker: the window a filter slot of an inserter or a splitter opens when it is pressed with an empty hand,
//! and a turret's target slot, or a pump's fluid slot. It lists what the slot can take, grouped as the crafting panel
//! groups them (the same tabs, rows and cells as the recipe chooser), and a click on a cell sets the slot. Its window
//! sits over the slot it was opened for, and its places are the chooser's, so it draws with the chooser's helpers.

use std::collections::HashMap;
use std::time::Instant;

use unleashed_assets::Layer;
use unleashed_assets::gui::{GuiDb, ItemPlace};
use unleashed_protocol::{QualityInfo, Recipe};
use unleashed_render::{Renderer, UiQuad};
use unleashed_world::sort_recipes;

use crate::chooser;
use crate::crafting::{self, Page, Panel, Shape, VISIBLE_ROWS};
use crate::inventory::{self, Modifiers};
use crate::quality_bar::{self, Bar};
use crate::quickbar::Button;
use crate::ui::{Ui, WHITE};

/// The fluid picker shows at least this many rows, so that a short list still has room.
const FLUID_ROWS: usize = 5;

/// What the picker lists: the items (an inserter's or a splitter's filters), a turret's targets, the fluids (a
/// pump's filter), or the signals (a blueprint window's icons, or a planner's dialog icons). The planners' sources are
/// their filters and the two sides of an upgrade; their lists are set when the picker opens (see [`Items::set`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Items,
    Targets,
    Fluids,
    Signals,
    /// A deconstruction planner's entity filters, keyed `entity/NAME`.
    PlannerEntities,
    /// A deconstruction planner's tile filters, keyed `tile/NAME`; one group, with no tab row.
    PlannerTiles,
    /// The "From" side of an upgrade planner's mapping, keyed `entity/NAME` or `item/NAME`.
    UpgradeFrom,
    /// The "To" side of an upgrade planner's mapping, keyed as the "From" side.
    UpgradeTo,
}

impl Source {
    /// The position of the source's lists among the eight (see `App`).
    pub fn index(self) -> usize {
        match self {
            Source::Items => 0,
            Source::Targets => 1,
            Source::Fluids => 2,
            Source::Signals => 3,
            Source::PlannerEntities => 4,
            Source::PlannerTiles => 5,
            Source::UpgradeFrom => 6,
            Source::UpgradeTo => 7,
        }
    }
}

/// The number of the lists `Source::index` gives: one for each source.
pub const SOURCES: usize = 8;

/// The key of the picker's title in `[gui]`: "Select signal" for the signal picker, "Select upgrade" for an upgrade
/// planner's "To" side, else the filter's "Set filter".
pub fn title_key(source: Source) -> &'static str {
    match source {
        Source::Signals => "select-signal",
        Source::UpgradeTo => "select-upgrade",
        Source::Items
        | Source::Targets
        | Source::Fluids
        | Source::PlannerEntities
        | Source::PlannerTiles
        | Source::UpgradeFrom => "set-filter",
    }
}

/// The source's pictures by name: its items' icons, the targets' entity icons, the fluids' icons, the signals' icons
/// (by their keys, see `GuiDb::signal_icons`), or the planners' icons (by their keys, see `PlannerDb::icons`).
pub fn icons(source: Source, gui: &GuiDb) -> &HashMap<String, Vec<Layer>> {
    match source {
        Source::Items => &gui.icons,
        Source::Targets => &gui.target_icons,
        Source::Fluids => &gui.fluid_icons,
        Source::Signals => &gui.signal_icons,
        Source::PlannerEntities | Source::PlannerTiles | Source::UpgradeFrom | Source::UpgradeTo => &gui.planners.icons,
    }
}

/// The places of a picker of `source` whose pages are `pages`: the tab rows (none for the fluids and the tiles, which
/// are one group, for an empty list, and for upgrades that are all in one group) and the rows in view, the most any of
/// its groups has (at most ten; at least five where there is no tab row).
pub fn shape(source: Source, pages: &[Page]) -> Shape {
    let rows = pages.iter().map(|page| page.rows.len()).max().unwrap_or(0).min(VISIBLE_ROWS);
    if pages.is_empty() {
        return Shape { tab_rows: 0, rows: FLUID_ROWS };
    }
    match source {
        Source::UpgradeTo if pages.len() == 1 => Shape { tab_rows: 0, rows: rows.max(FLUID_ROWS) },
        Source::Fluids | Source::PlannerTiles => Shape { tab_rows: 0, rows: rows.max(FLUID_ROWS) },
        Source::Items
        | Source::Targets
        | Source::Signals
        | Source::PlannerEntities
        | Source::UpgradeFrom
        | Source::UpgradeTo => Shape { tab_rows: crafting::tab_rows(pages.len()), rows },
    }
}

/// The items a player can choose, as recipes without parts (their names are the items'), sorted, and their pages. They
/// are made again only when the number of items changes, or set once by [`Items::set`], which the planners' lists are.
#[derive(Default)]
pub struct Items {
    count: Option<usize>,
    list: Vec<Recipe>,
    pages: Vec<Page>,
    /// Whether the list was set by [`Items::set`]: then `update` leaves it alone.
    set: bool,
}

impl Items {
    /// Makes the lists of `source` from the interface's places for it, when their number is not the one made last.
    /// Without an interface there are no items. A list that was set is left as it is, and the planners' sources have no
    /// places of the interface.
    pub fn update(&mut self, source: Source, gui: Option<&GuiDb>) {
        if self.set {
            return;
        }
        let places: &[ItemPlace] = match gui {
            Some(gui) => match source {
                Source::Items => &gui.items,
                Source::Targets => &gui.targets,
                Source::Fluids => &gui.fluids,
                Source::Signals => &gui.signals,
                Source::PlannerEntities | Source::PlannerTiles | Source::UpgradeFrom | Source::UpgradeTo => &[],
            },
            None => &[],
        };
        if self.count == Some(places.len()) {
            return;
        }
        self.make(places);
    }

    /// Sets the list to `places` (their names are the keys the picker shows and chooses by), whatever it was. Such a list
    /// is kept by [`Items::update`].
    pub fn set(&mut self, places: &[ItemPlace]) {
        self.make(places);
        self.set = true;
    }

    /// Makes the list and its pages from `places`, sorted.
    fn make(&mut self, places: &[ItemPlace]) {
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

/// Scrolls `panel` just far enough that `row` of the open page is in view, with `visible` rows in view: it moves up to
/// the row when the row is above the view, down to make it the last row when it is below, and not at all when it is in
/// view.
pub fn scroll_to(panel: &mut Panel, row: usize, visible: usize) {
    let top = panel.scroll;
    if row < top {
        panel.scroll = row;
    } else if row >= top + visible {
        panel.scroll = row + 1 - visible;
    }
}

/// An open picker: the source of its cells, the screen's unit, the slot it was opened for (from 1), and its panel (the
/// open tab and the scroll). With a quality bar, also the item chosen (orange, the slot's item at first), the bar's
/// state and the last item clicked (for a double click).
pub struct Open {
    pub source: Source,
    pub unit: u64,
    pub slot: u32,
    pub panel: Panel,
    pub chosen: Option<String>,
    pub bar: Option<Bar>,
    pub last: Option<(String, Instant)>,
}

impl Open {
    /// The picker of `source` for slot `slot` of `unit`, with the item the slot holds (`item`) shown in its group's tab,
    /// scrolled to its row. Without one, or when the item is not listed, the first tab is open at the top. The item is
    /// the one chosen; the picker has no bar until one is set.
    pub fn new(source: Source, unit: u64, slot: u32, item: Option<&str>, items: &Items) -> Self {
        let mut panel = Panel::default();
        let rows = shape(source, items.pages()).rows;
        match find(items, item) {
            Some((group, row, _)) => {
                panel.open(&group);
                scroll_to(&mut panel, row, rows);
            }
            None => {
                if let Some(first) = items.pages().first() {
                    panel.open(&first.group);
                }
            }
        }
        Self { source, unit, slot, panel, chosen: item.map(String::from), bar: None, last: None }
    }
}

/// The picker's window over `slot` (its rectangle in window pixels), inside a window of `size` pixels with a quickbar
/// `bar_height` high at the bottom, at window scale `scale`, with the places of `shape`, and `extra` interface pixels
/// more height under its grid (the request's bottom part; 0 for the pickers). Returns the window's rectangle and the
/// scale it is drawn at: the window's scale, or less when the chooser's size doesn't fit (its width in the window, its
/// height above the bar). Its top left is at the slot's bottom left when the whole height fits between there and the
/// quickbar's top, else its bottom left is at the slot's top left. Then it is moved in from the right edge and kept on
/// the window: at least 0 on each side.
pub fn window(
    slot: [f64; 4],
    size: (u32, u32),
    scale: f64,
    bar_height: f64,
    shape: Shape,
    extra: f64,
) -> ([f64; 4], f64) {
    let height = chooser::height(shape) + extra;
    let room = f64::from(size.1) - bar_height;
    let fit = scale.min(f64::from(size.0) / chooser::WIDTH).min(room / height);
    let (w, h) = (chooser::WIDTH * fit, height * fit);
    let below = slot[1] + slot[3];
    let y = if below + h <= room { below } else { slot[1] - h };
    let x = slot[0].min(f64::from(size.0) - w).max(0.0);
    ([x, y.max(0.0), w, h], fit)
}

/// What the picker shows at one frame: the window's size and scale, the slot it is over (window pixels), the source and
/// its items and pictures, the panel's state, the item the slot holds (if any), the names it can not take (the targets
/// in other slots), the mouse and the title.
pub struct View<'a> {
    pub size: (u32, u32),
    pub scale: f64,
    /// The quickbar's height at the bottom of the window (px): the picker stays above it.
    pub bar_height: f64,
    /// The slot it was opened for, in window pixels.
    pub slot: [f64; 4],
    pub source: Source,
    pub items: &'a Items,
    pub icons: &'a HashMap<String, Vec<Layer>>,
    pub panel: &'a Panel,
    /// The slot's item, if it has one.
    pub chosen: Option<&'a str>,
    /// The names that can not be chosen here (drawn red, and a click on them does nothing).
    pub taken: &'a [String],
    pub cursor: Option<(f64, f64)>,
    /// The title's words (`set-filter`).
    pub title: &'a str,
    /// The words shown in the middle of the grid when the list is empty (`nothing-found`).
    pub empty: &'a str,
    /// Interface pixels more height under the grid (see [`window`]): the bar's height with a bar, else 0 (the request
    /// dialog's own bottom).
    pub extra: f64,
    /// The quality bar, when the picker has one.
    pub bar: Option<&'a Bar>,
    /// The game's qualities, lowest level first (the bar's buttons).
    pub qualities: &'a [QualityInfo],
    /// What the mouse is over in the bar (see [`quality_bar::Layout::hit`]).
    pub bar_hit: Option<quality_bar::Hit>,
}

/// The grid's hit at the view's cursor. None while the quality bar has the mouse (its parts, and its open list over
/// the grid, are the bar's own), so that the cell under them is not drawn hovered.
pub fn grid_hit(view: &View, rect: [f64; 4], scale: f64, grid: &crafting::Grid) -> Option<chooser::Hit> {
    if view.bar_hit.is_some() {
        return None;
    }
    view.cursor.and_then(|p| chooser::hit(p, rect, scale, grid))
}

/// What a drawing of the picker depends on: when it differs from the last, the picker is drawn again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    size: (u32, u32),
    scale: f64,
    bar_height: f64,
    slot: [f64; 4],
    source: Source,
    shape: Shape,
    hit: Option<chooser::Hit>,
    panel: Panel,
    count: usize,
    chosen: Option<String>,
    taken: Vec<String>,
    title: String,
    empty: String,
    extra: f64,
    bar: Option<Bar>,
    bar_hit: Option<quality_bar::Hit>,
    /// The names of the qualities the bar's buttons are for.
    qualities: Vec<String>,
    /// The pictures that have come (`Ui::arrivals`): cells drawn without theirs are drawn again.
    arrivals: u64,
}

/// The picker's drawn quads, made again only when what it shows has changed. The open list of its quality bar is kept
/// apart, as it is drawn over the quickbar and the crafting queue.
#[derive(Default)]
pub struct Window {
    quads: Vec<UiQuad>,
    list: Vec<UiQuad>,
    drawn: Option<Key>,
}

impl Window {
    /// Draws the picker for `view` when `gui` and the view are there, else clears it. True when the quads changed.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            let changed = self.drawn.take().is_some();
            self.quads.clear();
            self.list.clear();
            return changed;
        };
        let shape = shape(view.source, view.items.pages());
        let (rect, scale) = window(view.slot, view.size, view.scale, view.bar_height, shape, view.extra);
        let grid = chooser::grid(rect, scale, view.items.pages(), view.panel, shape);
        let key = Key {
            size: view.size,
            scale: view.scale,
            bar_height: view.bar_height,
            slot: view.slot,
            source: view.source,
            shape,
            hit: grid_hit(view, rect, scale, &grid),
            panel: view.panel.clone(),
            count: view.items.list().len(),
            chosen: view.chosen.map(String::from),
            taken: view.taken.to_vec(),
            title: view.title.to_string(),
            empty: view.empty.to_string(),
            extra: view.extra,
            bar: view.bar.cloned(),
            bar_hit: view.bar_hit,
            qualities: view.qualities.iter().map(|q| q.name.clone()).collect(),
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        self.list.clear();
        draw(ui, renderer, gui, view, &key, &grid, &mut self.quads, &mut self.list);
        self.drawn = Some(key);
        true
    }

    /// The quads as last drawn, without the open list of the quality bar.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }

    /// The quality bar's open list as last drawn: drawn over the quickbar and the crafting queue.
    pub fn list_quads(&self) -> &[UiQuad] {
        &self.list
    }
}

/// Draws the picker: its frame and panel, its title and close button, and the crafting grid's tabs and cells, the
/// chosen cell drawn as the hovered one and the taken ones red. The quality bar's open list goes to `list`.
#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    view: &View,
    key: &Key,
    grid: &crafting::Grid,
    out: &mut Vec<UiQuad>,
    list: &mut Vec<UiQuad>,
) {
    let shape = key.shape;
    let (rect, s) = window(view.slot, view.size, view.scale, view.bar_height, shape, view.extra);
    inventory::frame(ui, out, gui, rect, &[chooser::panel(rect, s, shape)], s);
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = [rect[0] + chooser::INSET * s, rect[1] + chooser::TITLE_MIDDLE * s];
        inventory::label(ui, renderer, out, font, at, view.title, inventory::TITLE_COLOUR, s);
    }
    let mut glow = None;
    let hovered_close = key.hit == Some(chooser::Hit::Close);
    inventory::close_button(ui, out, gui, &mut glow, chooser::close(rect, s), hovered_close, s);
    let pages = view.items.pages();
    let open = key.panel.page(pages);
    let scroll = open.map_or(0, |i| key.panel.scroll(pages[i].rows.len(), shape.rows));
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
        view.icons,
        view.chosen,
        view.taken,
        s,
        out,
        &mut glow,
    );
    // An empty list says so in the middle of the grid's panel, where its cells would be.
    if view.items.list().is_empty()
        && let Some(font) = gui.fonts.get("default-bold").or_else(|| gui.fonts.get("default"))
    {
        let panel = chooser::panel(rect, s, shape);
        let width = f64::from(ui.text_width(font, font.size * s as f32, view.empty));
        let at = [panel[0] + (panel[2] - width) / 2.0, panel[1] + panel[3] / 2.0];
        inventory::label(ui, renderer, out, font, at, view.empty, WHITE, s);
    }
    // The hovered button's glow falls on its neighbours, so it is drawn last of the grid's parts.
    if let Some((look, at)) = glow {
        ui.glow(out, look, at, s);
    }
    // The quality bar is under the grid. Its open list is drawn to its own quads, over the quickbar too.
    if let Some(bar) = view.bar {
        let layout = quality_bar::Layout::new(rect, s, chooser::height(shape), true, f64::from(view.size.1));
        let chosen = key.chosen.is_some();
        quality_bar::draw_bar(ui, renderer, gui, &layout, bar, view.qualities, chosen, key.bar_hit, out);
        quality_bar::draw_list(ui, renderer, gui, &layout, bar, key.bar_hit, list);
    }
}

/// What a plain left click on the picker's grid `hit` does: it opens a tab, or chooses the item its cell names on the
/// open page. A name in `taken` is not chosen. Any other button or modifier does nothing.
pub fn click(
    button: Button,
    with: Modifiers,
    hit: crafting::Hit,
    items: &Items,
    panel: &Panel,
    taken: &[String],
) -> chooser::Action {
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
            match items.list().get(index) {
                Some(item) if !taken.contains(&item.name) => chooser::Action::Choose(item.name.clone()),
                _ => chooser::Action::Nothing,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signal_picker_is_titled_select_signal_and_the_others_set_filter() {
        assert_eq!(title_key(Source::Signals), "select-signal");
        for source in [Source::Items, Source::Targets, Source::Fluids] {
            assert_eq!(title_key(source), "set-filter", "{source:?}");
        }
    }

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
        items.update(Source::Items, Some(&gui));
        items
    }

    const FULL: Shape = Shape { tab_rows: 1, rows: 10 };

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
        items.update(Source::Items, Some(&gui));
        assert_eq!(items.list()[0].name, "a", "the same number keeps the list made last");
        let gui = GuiDb { items: vec![place("b", "g", "s", "a"), place("c", "g", "s", "b")], ..Default::default() };
        items.update(Source::Items, Some(&gui));
        assert_eq!(items.list().len(), 2, "a new number makes them again");
        items.update(Source::Items, None);
        assert!(items.list().is_empty(), "no interface, no items");
    }

    #[test]
    fn each_source_has_its_own_places_from_the_interface() {
        let gui = GuiDb {
            targets: vec![place("gun-turret", "combat", "turret", "a")],
            fluids: vec![place("water", "fluids", "fluid", "a"), place("steam", "fluids", "fluid", "b")],
            ..Default::default()
        };
        let mut targets = Items::default();
        targets.update(Source::Targets, Some(&gui));
        assert_eq!(targets.list().len(), 1);
        let mut fluids = Items::default();
        fluids.update(Source::Fluids, Some(&gui));
        assert_eq!(fluids.list().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["water", "steam"]);
    }

    #[test]
    fn the_planners_sources_have_their_own_lists_and_only_the_upgrade_to_is_titled_select_upgrade() {
        let mut indices = [
            Source::PlannerEntities,
            Source::PlannerTiles,
            Source::UpgradeFrom,
            Source::UpgradeTo,
            Source::Items,
            Source::Targets,
            Source::Fluids,
            Source::Signals,
        ]
        .map(Source::index);
        indices.sort_unstable();
        assert_eq!(indices, [0, 1, 2, 3, 4, 5, 6, 7], "each source has a list of its own");
        assert_eq!(title_key(Source::UpgradeTo), "select-upgrade");
        for source in [Source::PlannerEntities, Source::PlannerTiles, Source::UpgradeFrom] {
            assert_eq!(title_key(source), "set-filter", "{source:?}");
        }
    }

    #[test]
    fn a_set_list_is_kept_by_update_and_the_tiles_are_one_group_with_no_tab_row() {
        let mut items = items_of(vec![place("wooden-chest", "storage", "storage", "a")]);
        items.set(&[place("tile/concrete", "tiles", "concrete", "a"), place("tile/stone-path", "tiles", "stone", "b")]);
        let gui = GuiDb { items: vec![place("iron-plate", "intermediate", "plate", "a")], ..Default::default() };
        items.update(Source::Items, Some(&gui));
        items.update(Source::PlannerTiles, Some(&gui));
        assert_eq!(items.list().len(), 2, "the set list is kept");
        assert_eq!(items.pages().len(), 1, "the tiles are one page");
        let tiles = shape(Source::PlannerTiles, items.pages());
        assert_eq!((tiles.tab_rows, tiles.rows), (0, 5), "no tab row, at least five rows");
    }

    #[test]
    fn an_empty_list_has_no_tab_row_and_five_rows_and_the_entities_keep_their_tabs() {
        let empty = shape(Source::PlannerEntities, Items::default().pages());
        assert_eq!((empty.tab_rows, empty.rows), (0, 5));
        let entities = items_of(vec![place("wooden-chest", "storage", "storage", "a")]);
        assert_eq!(shape(Source::PlannerEntities, entities.pages()).tab_rows, 1);
        assert_eq!(
            shape(Source::UpgradeTo, entities.pages()),
            Shape { tab_rows: 0, rows: 5 },
            "one group has no tab row"
        );
    }

    #[test]
    fn the_signals_are_a_source_of_their_own_named_by_their_keys() {
        let gui = GuiDb {
            signals: vec![place("item/iron-plate", "g", "s", "a"), place("virtual/signal-A", "signals", "v", "a")],
            signal_icons: HashMap::from([("virtual/signal-A".to_string(), Vec::new())]),
            ..Default::default()
        };
        let mut signals = Items::default();
        signals.update(Source::Signals, Some(&gui));
        let mut names: Vec<&str> = signals.list().iter().map(|r| r.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["item/iron-plate", "virtual/signal-A"]);
        assert!(icons(Source::Signals, &gui).contains_key("virtual/signal-A"), "its pictures are the signals'");
        assert_eq!(Source::Signals.index(), 3, "after the other three");
        let mut items = Items::default();
        items.update(Source::Items, Some(&gui));
        assert!(items.list().is_empty(), "the signals are not the items");
    }

    #[test]
    fn the_window_is_the_chooser_s_size_above_the_slot_and_on_the_window() {
        let at = |slot: [f64; 4], shape| window(slot, (1856, 1016), 1.0, 96.0, shape, 0.0);
        assert_eq!(at([1088.0, 566.0, 40.0, 40.0], FULL), ([1088.0, 18.0, 448.0, 548.0], 1.0));
        assert_eq!(at([1146.0, 528.0, 40.0, 40.0], FULL).0[1], 0.0, "no higher than the top");
        assert_eq!(at([1700.0, 566.0, 40.0, 40.0], FULL).0[0], 1408.0, "no further right than the edge");
        let two = Shape { tab_rows: 2, rows: 10 };
        assert_eq!(at([1088.0, 566.0, 40.0, 40.0], two).0[3], 620.0, "each tab row adds 72");
    }

    #[test]
    fn the_window_shrinks_to_fit_above_the_quickbar_and_within_the_width() {
        // 800 by 600 with a bar of 96: the height is the limit (504 of the 548), and the window is at the top.
        let (rect, scale) = window([100.0, 300.0, 40.0, 40.0], (800, 600), 1.0, 96.0, FULL, 0.0);
        assert!((scale - 504.0 / 548.0).abs() < 1e-9);
        assert_eq!(rect[1], 0.0, "from the top");
        assert!((rect[1] + rect[3] - 504.0).abs() < 1e-9, "its bottom is the quickbar's top");
        assert!((rect[2] - 448.0 * scale).abs() < 1e-9, "and as wide as its scale");
        // A narrow window: the width is the limit.
        let (_, narrow) = window([10.0, 500.0, 40.0, 40.0], (400, 1016), 1.0, 96.0, FULL, 0.0);
        assert!((narrow - 400.0 / 448.0).abs() < 1e-9);
        // The window's own scale is the most it is drawn at.
        assert_eq!(window([1088.0, 566.0, 40.0, 40.0], (1856, 1016), 0.5, 96.0, FULL, 0.0).1, 0.5);
        // The request's extra height (64) is added below the grid: the window is 64 taller, and no wider.
        let (rect, _) = window([1088.0, 566.0, 40.0, 40.0], (1856, 1016), 1.0, 96.0, FULL, 64.0);
        assert_eq!(rect[3], 548.0 + 64.0, "the chooser's height plus the extra");
        assert_eq!(rect[2], 448.0);
    }

    #[test]
    fn a_window_of_three_rows_and_one_tab_row_is_448_by_268_and_with_no_tabs_276_for_five() {
        let three = Shape { tab_rows: 1, rows: 3 };
        let (rect, _) = window([946.0, 554.0, 40.0, 40.0], (1856, 1016), 1.0, 96.0, three, 0.0);
        assert_eq!(rect, [946.0, 594.0, 448.0, 268.0]);
        let fluids = Shape { tab_rows: 0, rows: 5 };
        let (rect, _) = window([946.0, 554.0, 40.0, 40.0], (1856, 1016), 1.0, 96.0, fluids, 0.0);
        assert_eq!((rect[2], rect[3]), (448.0, 276.0));
    }

    #[test]
    fn with_no_tab_rows_the_first_cell_is_72_higher_in_its_window_than_with_one() {
        let items = items_of((0..5).map(|i| place(&format!("f{i}"), "g", &format!("s{i}"), "a")).collect());
        let pages = items.pages();
        let slot = [946.0, 554.0, 40.0, 40.0];
        let offset = |shape: Shape| {
            let (rect, scale) = window(slot, (1856, 1016), 1.0, 96.0, shape, 0.0);
            let grid = chooser::grid(rect, scale, pages, &Panel::default(), shape);
            grid.cell(0, 0)[1] - rect[1]
        };
        assert_eq!(offset(Shape { tab_rows: 1, rows: 5 }) - offset(Shape { tab_rows: 0, rows: 5 }), 72.0);
    }

    #[test]
    fn the_shape_is_the_most_rows_of_a_group_at_most_ten_and_fluids_have_no_tabs_and_five_rows() {
        let fifteen = items_of((0..15).map(|i| place(&format!("i{i:02}"), "g", &format!("s{i:02}"), "a")).collect());
        assert_eq!(shape(Source::Items, fifteen.pages()), Shape { tab_rows: 1, rows: 10 });
        let two = items_of(vec![place("a", "g", "s", "a"), place("b", "h", "s", "a")]);
        assert_eq!(shape(Source::Targets, two.pages()), Shape { tab_rows: 1, rows: 1 });
        assert_eq!(shape(Source::Fluids, two.pages()), Shape { tab_rows: 0, rows: 5 }, "at least five");
    }

    #[test]
    fn a_picker_starts_with_the_slot_s_item_chosen_and_no_bar() {
        let items = items_of(vec![place("a", "ga", "s", "a"), place("b", "gb", "s", "a")]);
        let open = Open::new(Source::Items, 1, 1, Some("b"), &items);
        assert_eq!(open.chosen.as_deref(), Some("b"));
        assert!(open.bar.is_none(), "a picker has a bar only when one is set");
        assert!(open.last.is_none());
        assert_eq!(Open::new(Source::Items, 1, 1, None, &items).chosen, None, "an empty slot chooses nothing");
    }

    #[test]
    fn a_picker_opened_on_an_item_shows_its_tab() {
        let places = vec![place("a", "ga", "s", "a"), place("b", "gb", "s", "a"), place("c", "gc", "s", "a")];
        let items = items_of(places);
        let open = Open::new(Source::Items, 1, 1, Some("c"), &items);
        assert_eq!(open.panel.group.as_deref(), Some("gc"), "the third tab");
        assert_eq!(open.panel.scroll, 0);
        let first = Open::new(Source::Items, 1, 1, None, &items);
        assert_eq!(first.panel.group.as_deref(), Some("ga"), "without an item the first tab");
    }

    #[test]
    fn an_item_on_row_14_is_the_last_row_in_view_with_a_scroll_of_5() {
        // Fifteen subgroups of one item each: one row each.
        let places = (0..15).map(|i| place(&format!("i{i:02}"), "g", &format!("s{i:02}"), "a")).collect();
        let items = items_of(places);
        let open = Open::new(Source::Items, 1, 3, Some("i14"), &items);
        assert_eq!(open.panel.scroll, 5);
        assert_eq!(open.slot, 3);
        assert_eq!(find(&items, Some("i14")), Some(("g".into(), 14, 0)));
    }

    #[test]
    fn a_click_chooses_an_item_or_opens_a_tab_and_only_a_plain_left_click_counts() {
        let items = items_of(vec![place("a", "ga", "s", "a"), place("b", "gb", "s", "a")]);
        let panel = Panel::default();
        let cell = crafting::Hit::Recipe { row: 0, col: 0 };
        assert_eq!(
            click(Button::Left, Modifiers::None, cell, &items, &panel, &[]),
            chooser::Action::Choose("a".into())
        );
        assert_eq!(
            click(Button::Left, Modifiers::None, crafting::Hit::Tab(1), &items, &panel, &[]),
            chooser::Action::Open("gb".into())
        );
        assert_eq!(click(Button::Right, Modifiers::None, cell, &items, &panel, &[]), chooser::Action::Nothing);
        assert_eq!(click(Button::Left, Modifiers::Shift, cell, &items, &panel, &[]), chooser::Action::Nothing);
    }

    #[test]
    fn a_taken_cell_can_not_be_chosen() {
        let items = items_of(vec![place("a", "ga", "s", "a"), place("b", "ga", "t", "a")]);
        let panel = Panel { group: Some("ga".into()), scroll: 0, search: None };
        let taken = ["a".to_string()];
        let first = crafting::Hit::Recipe { row: 0, col: 0 };
        assert_eq!(click(Button::Left, Modifiers::None, first, &items, &panel, &taken), chooser::Action::Nothing);
        let second = crafting::Hit::Recipe { row: 1, col: 0 };
        assert_eq!(
            click(Button::Left, Modifiers::None, second, &items, &panel, &taken),
            chooser::Action::Choose("b".into())
        );
    }

    #[test]
    fn the_grid_is_not_hovered_while_the_quality_bar_has_the_mouse() {
        let items = items_of(vec![place("a", "ga", "s", "a"), place("b", "ga", "t", "a")]);
        let mut panel = Panel::default();
        panel.open("ga");
        let slot = [946.0, 554.0, 40.0, 40.0];
        let shape = shape(Source::Items, items.pages());
        let (rect, scale) = window(slot, (1856, 1016), 1.0, 96.0, shape, 0.0);
        let grid = chooser::grid(rect, scale, items.pages(), &panel, shape);
        let cell = grid.cell(0, 0);
        let at = (cell[0] + cell[2] / 2.0, cell[1] + cell[3] / 2.0);
        let icons = HashMap::new();
        let view = |bar_hit| View {
            size: (1856, 1016),
            scale: 1.0,
            bar_height: 96.0,
            slot,
            source: Source::Items,
            items: &items,
            empty: "Nothing found",
            icons: &icons,
            panel: &panel,
            chosen: None,
            taken: &[],
            cursor: Some(at),
            title: "",
            extra: 0.0,
            bar: None,
            qualities: &[],
            bar_hit,
        };
        let cell_hit = Some(chooser::Hit::Crafting(crafting::Hit::Recipe { row: 0, col: 0 }));
        assert_eq!(grid_hit(&view(None), rect, scale, &grid), cell_hit, "the cell under the mouse");
        assert_eq!(grid_hit(&view(Some(quality_bar::Hit::Quality(0))), rect, scale, &grid), None);
        assert_eq!(grid_hit(&view(Some(quality_bar::Hit::Row(3))), rect, scale, &grid), None, "an open list's row");
    }
}
