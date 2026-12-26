//! The machine window's rows: what a machine's screen shows below its preview, for a crafter, a furnace, a lab, a
//! drill and a boiler. Pure: [`Machine::new`] makes the rows' cells, bars, dividers and lines from the screen, and
//! `chest.rs` draws them. Positions are the game's, at interface scale 1, from the right panel's top left (the first
//! row is at 196, below the preview).

use unleashed_protocol::{GuiState, Part, Role};
use unleashed_world::Parts;

/// The first row's top, below the preview.
pub const TOP: f64 = 196.0;
/// A cell's side; a row of cells is one cell high.
pub const CELL: f64 = 40.0;
/// The space after a row, and a divider's height (its space after is [`GAP`] too).
pub const GAP: f64 = 8.0;
pub const DIVIDER: f64 = 4.0;
/// The content's left and right edges.
pub const LEFT: f64 = 12.0;
pub const RIGHT: f64 = 412.0;
/// The recipe's icon (its x and size), its name's x and the button's x.
pub const ICON: f64 = 32.0;
pub const ICON_X: f64 = 16.0;
pub const NAME_X: f64 = 56.0;
pub const BUTTON_X: f64 = 372.0;
/// The mined thing's icon (or a fluid's rate) at its x, and where a drill's bars end when it has none.
pub const MINED_X: f64 = 380.0;
pub const DRILL_BARS_END: f64 = 404.0;
/// The lab's research box: its size, and inside it the icon's middle, the name's place, the bar (x, y, w, h) and the
/// percent's middle.
pub const BOX_H: f64 = 54.0;
pub const BOX_W: f64 = 400.0;
pub const BOX_ICON: (f64, f64) = (38.0, 27.0);
pub const BOX_NAME: (f64, f64) = (63.0, 23.0);
pub const BOX_BAR: [f64; 4] = [63.0, 34.0, 298.0, 8.0];
pub const BOX_PERCENT: (f64, f64) = (379.0, 38.0);
/// The craft and drill bar's height, and a bar's height of the fuel and the bonus.
const PROGRESS_H: f64 = 24.0;
const BAR_H: f64 = 8.0;

/// What kind of machine a screen is, from its prototype's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crafter,
    Furnace,
    Lab,
    Drill,
    Boiler,
}

impl Kind {
    /// The kind of a prototype of type `proto_type`; None for a type with no machine window.
    pub fn of(proto_type: &str) -> Option<Kind> {
        match proto_type {
            "assembling-machine" => Some(Kind::Crafter),
            "furnace" => Some(Kind::Furnace),
            "lab" => Some(Kind::Lab),
            "mining-drill" => Some(Kind::Drill),
            "boiler" => Some(Kind::Boiler),
            _ => None,
        }
    }
}

/// What a cell is for: an ingredient, a product, a fuel, a burnt result, a module or a lab's pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ingredient,
    Product,
    Fuel,
    Burnt,
    Module,
    Pack,
}

/// What a craft (or a lab's pack) needs or makes: an item or a fluid, and its amount for one craft.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub name: String,
    pub fluid: bool,
    pub amount: f64,
}

/// A cell of a machine's window. `rect` is in the right panel's coordinates (interface pixels, from its top left).
/// A fluid's cell has no slot: its name and amount are in `fluid`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub rect: [f64; 4],
    pub class: Class,
    /// The bridge's role and slot the cell shows (None for a fluid).
    pub slot: Option<(Role, u32)>,
    /// What the cell is for, when it belongs to a craft or is a lab's pack (its icon is shown faint when empty).
    pub want: Option<Want>,
    /// A fluid's name and its amount, in whole units.
    pub fluid: Option<(String, u32)>,
    /// The pack in use's durability left (`ld`, thousandths), drawn as a pie over the cell.
    pub pie: Option<u32>,
    /// A lab's pack that the current research needs.
    pub needed: bool,
}

impl Cell {
    /// A cell with nothing of its own but its rectangle, class and slot.
    fn plain(rect: [f64; 4], class: Class, slot: Option<(Role, u32)>) -> Self {
        Cell { rect, class, slot, want: None, fluid: None, pie: None, needed: false }
    }
}

/// What a bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    /// A craft's or a drill's progress: its percent is written in it.
    Production,
    /// A productivity bonus's progress (no text).
    Bonus,
    /// A fuel's burning, from the fuel left in the burning item (no text).
    Burning,
    /// A lab's research progress (its percent is written in the box).
    Research,
}

/// A bar: its rectangle, the filled part (0 to 1) and the whole percent written in it, when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub rect: [f64; 4],
    pub kind: BarKind,
    pub fill: f64,
    pub percent: Option<u32>,
}

/// A crafter's recipe row (with its button when `button`), or a furnace's name row. `name` is the recipe shown (a
/// furnace's previous one when it has none); None shows "No recipe set".
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeLine {
    pub top: f64,
    pub height: f64,
    pub name: Option<String>,
    pub button: bool,
}

/// What a drill mines: its resource's name (its icon is drawn), or a fluid's rate text (`9.9/s`).
#[derive(Clone, Debug, PartialEq)]
pub enum Mined {
    Resource(String),
    Fluid(String),
}

/// The lab's research box: the research's name (None: none in progress) and its percent.
#[derive(Clone, Debug, PartialEq)]
pub struct ResearchBox {
    pub top: f64,
    pub name: Option<String>,
    pub percent: u32,
}

/// A machine's window content, below the preview: its dividers, cells, bars and lines, and the bottom of its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub kind: Kind,
    /// The bottom of the last row, from the panel's top: the right panel's content height.
    pub bottom: f64,
    /// Each divider's top (4 high), from the right panel's top.
    pub dividers: Vec<f64>,
    pub cells: Vec<Cell>,
    pub bars: Vec<Bar>,
    pub recipe: Option<RecipeLine>,
    /// A drill's mined thing.
    pub mined: Option<Mined>,
    /// A lab's research box.
    pub research: Option<ResearchBox>,
}

/// Whether the screen has a role (the bridge sends the roles an entity has).
fn has(gui: &GuiState, role: &str) -> bool {
    gui.slots.iter().any(|(name, _)| name == role)
}

/// How many slots a role has in the screen (0 when it has none).
fn role_len(gui: &GuiState, role: &str) -> u32 {
    gui.slots.iter().find(|(name, _)| name == role).map_or(0, |(_, list)| list.len() as u32)
}

/// The progress shown `elapsed` seconds after the screen's last `gui`: `progress` plus `rate` a second while the
/// machine is working, wrapped at 1000 (thousandths). Without a rate, or when not working, it is `progress`.
pub fn progress_now(progress: u32, rate: Option<u32>, working: bool, elapsed: f64) -> u32 {
    match rate {
        Some(rate) if working => {
            let at = f64::from(progress) + f64::from(rate) * elapsed.max(0.0);
            (at % 1000.0) as u32
        }
        _ => progress,
    }
}

/// The whole percent of thousandths, rounded down.
pub fn percent(thousandths: u32) -> u32 {
    thousandths / 10
}

/// How a cell is drawn: its usual look, red (a shortage: less than one craft needs, or a needed pack missing) or
/// yellow (a product that is held back while the output is full).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Red,
    Yellow,
}

/// The tone of `cell` when it holds `have` (its item's count, or a fluid's amount; 0 when empty) under the machine's
/// `status`.
pub fn tone(cell: &Cell, have: u32, status: Option<&str>) -> Tone {
    match (cell.class, status) {
        (Class::Ingredient, Some("item_ingredient_shortage" | "fluid_ingredient_shortage"))
            if cell.want.as_ref().is_some_and(|w| f64::from(have) < w.amount) =>
        {
            Tone::Red
        }
        (Class::Pack, Some("missing_science_packs")) if cell.needed && have == 0 => Tone::Red,
        (Class::Product, Some("full_output")) if have > 0 => Tone::Yellow,
        _ => Tone::Normal,
    }
}

/// A fluid resource's rate text: `mr` (hundredths of a unit a second) as `9.9/s`, a `.0` dropped.
pub fn fluid_rate(hundredths: u32) -> String {
    let text = format!("{:.1}", f64::from(hundredths) / 100.0);
    let text = text.strip_suffix(".0").map_or(text.clone(), str::to_string);
    format!("{text}/s")
}

/// What a machine's joined slot takes from a click (see `inventory::SlotsView::accepts`): anything (the bridge
/// decides), nothing (a product or a burnt result), only one item (a crafter's ingredient or a lab's pack), or a module
/// (room for one, whatever the stack size).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Accept {
    Any,
    Nothing,
    Only(String),
    Module,
}

impl Machine {
    /// What each place of the screen's joined list takes, in the order of `parts`. Products and burnt results take
    /// nothing; a crafter's and a lab's ingredient and pack slots take only what they are for (an item; a fluid's
    /// place has none); module slots take a module; the rest is left to the bridge.
    pub fn accepts(&self, parts: &Parts) -> Vec<Accept> {
        (1..=parts.len())
            .map(|index| {
                let Some((role, slot)) = parts.place(index) else { return Accept::Any };
                match role {
                    Role::Output | Role::Burnt => Accept::Nothing,
                    Role::Modules => Accept::Module,
                    Role::Input if matches!(self.kind, Kind::Crafter | Kind::Lab) => self
                        .cells
                        .iter()
                        .find(|c| c.slot == Some((role, slot)))
                        .and_then(|c| c.want.as_ref())
                        .filter(|w| !w.fluid)
                        .map_or(Accept::Any, |w| Accept::Only(w.name.clone())),
                    _ => Accept::Any,
                }
            })
            .collect()
    }
}

/// The lines of one machine's rows, as they are laid one under the other from [`TOP`].
struct Rows {
    dividers: Vec<f64>,
    bottom: f64,
}

impl Rows {
    /// The bottom of a row at `top` of `height`, which is then the content's bottom.
    fn end(&mut self, top: f64, height: f64) -> f64 {
        self.bottom = top + height;
        self.bottom
    }

    /// The top of the next row after one that ends at `end`: with a divider between (its 4 high, with 8 either side),
    /// or after the row's 8 alone.
    fn next(&mut self, end: f64, divider: bool) -> f64 {
        if divider {
            self.dividers.push(end + GAP);
            end + GAP + DIVIDER + GAP
        } else {
            end + GAP
        }
    }
}

impl Machine {
    /// Lays out a machine's window. `elapsed` is the seconds since the screen's last `gui`, for the bars' progress
    /// between messages. `research` is the research in progress (`rs`), and `research_packs` the packs it needs (the
    /// lab's cells the research needs are marked).
    pub fn new(
        gui: &GuiState,
        kind: Kind,
        elapsed: f64,
        research: Option<(&str, u32)>,
        research_packs: &[String],
    ) -> Self {
        let working = gui.status.as_deref() == Some("working");
        let mut m = Machine {
            kind,
            bottom: TOP,
            dividers: Vec::new(),
            cells: Vec::new(),
            bars: Vec::new(),
            recipe: None,
            mined: None,
            research: None,
        };
        let mut rows = Rows { dividers: Vec::new(), bottom: TOP };
        match kind {
            Kind::Crafter => {
                m.recipe = Some(RecipeLine { top: TOP, height: CELL, name: gui.recipe.clone(), button: !gui.fixed });
                let end = rows.end(TOP, CELL);
                let craft = rows.next(end, true);
                let end = m.craft_row(gui, &mut rows, craft, elapsed, working, false);
                if has(gui, "modules") {
                    let modules = rows.next(end, true);
                    m.module_row(gui, &mut rows, modules);
                }
            }
            Kind::Furnace => {
                let name = gui.recipe.clone().or_else(|| gui.previous.clone());
                let height = if name.is_some() { 32.0 } else { 28.0 };
                m.recipe = Some(RecipeLine { top: TOP, height, name, button: false });
                let end = rows.end(TOP, height);
                let craft = rows.next(end, true);
                let mut end = m.craft_row(gui, &mut rows, craft, elapsed, working, true);
                if has(gui, "fuel") {
                    let fuel = rows.next(end, true);
                    end = m.fuel_row(gui, &mut rows, fuel);
                }
                if has(gui, "modules") {
                    let modules = rows.next(end, true);
                    m.module_row(gui, &mut rows, modules);
                }
            }
            Kind::Lab => {
                let (name, progress) = match research {
                    Some((name, progress)) => (Some(name.to_string()), progress),
                    None => (None, 0),
                };
                m.research = Some(ResearchBox { top: TOP, name, percent: percent(progress) });
                m.bars.push(Bar {
                    rect: [BOX_BAR[0], TOP + BOX_BAR[1], BOX_BAR[2], BOX_BAR[3]],
                    kind: BarKind::Research,
                    fill: f64::from(progress) / 1000.0,
                    percent: Some(percent(progress)),
                });
                let end = rows.end(TOP, BOX_H);
                let packs = rows.next(end, false);
                let end = m.pack_row(gui, &mut rows, packs, research_packs);
                if has(gui, "modules") {
                    let modules = rows.next(end, false);
                    m.module_row(gui, &mut rows, modules);
                }
            }
            Kind::Drill => {
                let bonus = gui.bonus.is_some();
                let height = if bonus { 36.0 } else { 24.0 };
                let mined = match (&gui.target, gui.yield_rate) {
                    (_, Some(rate)) => Some(Mined::Fluid(fluid_rate(rate))),
                    (Some(name), None) => Some(Mined::Resource(name.clone())),
                    (None, None) => None,
                };
                let bars_end = if mined.is_some() { MINED_X - GAP } else { DRILL_BARS_END };
                let progress = gui.progress.map_or(0, |p| progress_now(p, gui.rate, working, elapsed));
                m.bars.push(Bar {
                    rect: [LEFT, TOP, bars_end - LEFT, PROGRESS_H],
                    kind: BarKind::Production,
                    fill: f64::from(progress) / 1000.0,
                    percent: Some(percent(progress)),
                });
                if let Some((_, bp)) = gui.bonus {
                    m.bars.push(Bar {
                        rect: [LEFT, TOP + PROGRESS_H + 4.0, bars_end - LEFT, BAR_H],
                        kind: BarKind::Bonus,
                        fill: f64::from(bp) / 1000.0,
                        percent: None,
                    });
                }
                m.mined = mined;
                let end = rows.end(TOP, height);
                let mut end = end;
                if has(gui, "fuel") {
                    let fuel = rows.next(end, true);
                    end = m.fuel_row(gui, &mut rows, fuel);
                }
                if has(gui, "modules") {
                    let modules = rows.next(end, false);
                    m.module_row(gui, &mut rows, modules);
                }
            }
            Kind::Boiler => {
                m.fuel_row(gui, &mut rows, TOP);
            }
        }
        m.dividers = rows.dividers;
        m.bottom = rows.bottom;
        m
    }

    /// The craft row at `top`: a cell for each ingredient from the left and each product ending at the right, and the
    /// progress bar between them, 8 from either side (2 to 26 in the row, with a bonus, whose bar is 8 high at 30).
    /// A furnace with no recipe has one empty cell each side. Returns the row's end.
    fn craft_row(
        &mut self,
        gui: &GuiState,
        rows: &mut Rows,
        top: f64,
        elapsed: f64,
        working: bool,
        furnace: bool,
    ) -> f64 {
        let (ingredients, products): (&[Part], &[Part]) = match &gui.craft {
            Some(craft) => (&craft.ingredients, &craft.products),
            None => (&[], &[]),
        };
        let empty = furnace && ingredients.is_empty() && products.is_empty();
        let (left_cells, right_cells) = if empty { (1, 1) } else { (ingredients.len(), products.len()) };
        let mut item_in = 0;
        for (i, part) in ingredients.iter().enumerate() {
            let slot = (!part.fluid).then(|| {
                item_in += 1;
                (Role::Input, item_in)
            });
            let rect = [LEFT + CELL * i as f64, top, CELL, CELL];
            self.cells.push(part_cell(gui, part, rect, Class::Ingredient, slot, false));
        }
        let mut item_out = 0;
        for (j, part) in products.iter().enumerate() {
            let slot = (!part.fluid).then(|| {
                item_out += 1;
                (Role::Output, item_out)
            });
            let rect = [RIGHT - CELL * (products.len() - j) as f64, top, CELL, CELL];
            self.cells.push(part_cell(gui, part, rect, Class::Product, slot, true));
        }
        if empty {
            self.cells.push(Cell::plain([LEFT, top, CELL, CELL], Class::Ingredient, Some((Role::Input, 1))));
            self.cells.push(Cell::plain([RIGHT - CELL, top, CELL, CELL], Class::Product, Some((Role::Output, 1))));
        }
        let bar_left = LEFT + CELL * left_cells as f64 + GAP;
        let bar_right = RIGHT - CELL * right_cells as f64 - GAP;
        let progress = gui.progress.map_or(0, |p| progress_now(p, gui.rate, working, elapsed));
        let y = if gui.bonus.is_some() { top + 2.0 } else { top + (CELL - PROGRESS_H) / 2.0 };
        self.bars.push(Bar {
            rect: [bar_left, y, bar_right - bar_left, PROGRESS_H],
            kind: BarKind::Production,
            fill: f64::from(progress) / 1000.0,
            percent: Some(percent(progress)),
        });
        if let Some((_, bp)) = gui.bonus {
            self.bars.push(Bar {
                rect: [bar_left, top + 30.0, bar_right - bar_left, BAR_H],
                kind: BarKind::Bonus,
                fill: f64::from(bp) / 1000.0,
                percent: None,
            });
        }
        rows.end(top, CELL)
    }

    /// The fuel row at `top`: the fuel cells from the left, the burnt results ending at the right, and the burning bar
    /// between them (to the right edge when there are no burnt results). Returns the row's end.
    fn fuel_row(&mut self, gui: &GuiState, rows: &mut Rows, top: f64) -> f64 {
        let fuel = role_len(gui, "fuel");
        let burnt = role_len(gui, "burnt");
        for i in 0..fuel {
            let rect = [LEFT + CELL * i as f64, top, CELL, CELL];
            self.cells.push(Cell::plain(rect, Class::Fuel, Some((Role::Fuel, i + 1))));
        }
        for j in 0..burnt {
            let rect = [RIGHT - CELL * (burnt - j) as f64, top, CELL, CELL];
            self.cells.push(Cell::plain(rect, Class::Burnt, Some((Role::Burnt, j + 1))));
        }
        let bar_left = LEFT + CELL * fuel as f64 + GAP;
        let bar_right = if burnt > 0 { RIGHT - CELL * burnt as f64 - GAP } else { RIGHT };
        self.bars.push(Bar {
            rect: [bar_left, top + (CELL - BAR_H) / 2.0, bar_right - bar_left, BAR_H],
            kind: BarKind::Burning,
            fill: gui.burning.map_or(0.0, |bn| f64::from(bn) / 1000.0),
            percent: None,
        });
        rows.end(top, CELL)
    }

    /// The module row at `top`: a cell for each module slot, from the left. Returns the row's end.
    fn module_row(&mut self, gui: &GuiState, rows: &mut Rows, top: f64) -> f64 {
        for i in 0..role_len(gui, "modules") {
            let rect = [LEFT + CELL * i as f64, top, CELL, CELL];
            self.cells.push(Cell::plain(rect, Class::Module, Some((Role::Modules, i + 1))));
        }
        rows.end(top, CELL)
    }

    /// A lab's pack row at `top`: a cell for each pack the lab takes (`lab`), the pack in use's pie from `ld`, and red
    /// marks on the packs the research needs. Returns the row's end.
    fn pack_row(&mut self, gui: &GuiState, rows: &mut Rows, top: f64, research_packs: &[String]) -> f64 {
        for (i, pack) in gui.lab.iter().flatten().enumerate() {
            let slot = i as u32 + 1;
            let rect = [LEFT + CELL * i as f64, top, CELL, CELL];
            let mut cell = Cell::plain(rect, Class::Pack, Some((Role::Input, slot)));
            cell.want = Some(Want { name: pack.clone(), fluid: false, amount: 1.0 });
            cell.pie = gui.packs.iter().find(|(s, _)| *s == slot).map(|(_, left)| *left);
            cell.needed = research_packs.contains(pack);
            self.cells.push(cell);
        }
        rows.end(top, CELL)
    }
}

/// A recipe part's cell at `rect`: its want, and for a fluid its name and amount (the first of its name in `fluids` for
/// an ingredient, the last for a product). An item's cell has its slot (`slot`).
fn part_cell(
    gui: &GuiState,
    part: &Part,
    rect: [f64; 4],
    class: Class,
    slot: Option<(Role, u32)>,
    product: bool,
) -> Cell {
    let mut cell = Cell::plain(rect, class, slot);
    cell.want = Some(Want { name: part.name.clone(), fluid: part.fluid, amount: part.amount });
    if part.fluid {
        let found = if product {
            gui.fluids.iter().rev().find(|(name, _)| *name == part.name)
        } else {
            gui.fluids.iter().find(|(name, _)| *name == part.name)
        };
        cell.fluid = Some((part.name.clone(), found.map_or(0, |(_, amount)| *amount)));
    }
    cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use unleashed_protocol::Craft;

    fn part(name: &str, amount: f64) -> Part {
        Part { fluid: false, name: name.into(), amount }
    }

    fn slots(role: &str, n: usize) -> (String, Vec<Option<(String, u32)>>) {
        (role.to_string(), vec![None; n])
    }

    #[test]
    fn the_kinds_are_read_from_the_prototype_type() {
        assert_eq!(Kind::of("assembling-machine"), Some(Kind::Crafter));
        assert_eq!(Kind::of("furnace"), Some(Kind::Furnace));
        assert_eq!(Kind::of("lab"), Some(Kind::Lab));
        assert_eq!(Kind::of("mining-drill"), Some(Kind::Drill));
        assert_eq!(Kind::of("boiler"), Some(Kind::Boiler));
        assert_eq!(Kind::of("container"), None);
    }

    #[test]
    fn an_assembler_has_its_recipe_craft_and_module_rows_at_the_measured_places() {
        let gui = GuiState {
            recipe: Some("gear".into()),
            craft: Some(Craft {
                ingredients: vec![part("iron-plate", 2.0)],
                products: vec![part("iron-gear-wheel", 1.0)],
                seconds: 0.5,
            }),
            slots: vec![slots("modules", 2)],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        assert_eq!(m.recipe.as_ref().map(|r| r.top), Some(196.0));
        assert_eq!(m.dividers, [244.0, 304.0]);
        assert_eq!(m.cells[0].rect, [12.0, 256.0, 40.0, 40.0], "the ingredient from x 12");
        assert_eq!(m.cells[1].rect, [372.0, 256.0, 40.0, 40.0], "the product ends at x 412");
        assert_eq!(m.cells[0].slot, Some((Role::Input, 1)));
        assert_eq!(m.cells[1].slot, Some((Role::Output, 1)));
        let modules: Vec<&Cell> = m.cells.iter().filter(|c| c.class == Class::Module).collect();
        assert_eq!(modules.len(), 2);
        assert_eq!(modules[0].rect[1], 316.0, "the module row at 316");
        assert_eq!(m.bottom, 356.0);
    }

    #[test]
    fn the_bar_sits_between_the_ends_and_a_bonus_moves_it() {
        let mut gui = GuiState {
            craft: Some(Craft { ingredients: vec![part("a", 1.0)], products: vec![part("b", 1.0)], seconds: 1.0 }),
            progress: Some(500),
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        let bar = &m.bars[0];
        assert_eq!(bar.rect, [60.0, 264.0, 304.0, 24.0], "from 8 past the ingredient to 8 short of the product");
        assert_eq!((bar.percent, bar.fill), (Some(50), 0.5));
        gui.bonus = Some((100, 40));
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        assert_eq!(m.bars[0].rect[1], 258.0, "at 2 into the row with a bonus");
        assert_eq!(m.bars[1].rect[1], 286.0, "the bonus bar at 30 into the row");
        assert_eq!(m.bars[1].fill, 0.04);
    }

    #[test]
    fn a_furnace_without_a_recipe_has_its_28_high_name_row_and_fuel_at_304() {
        let gui = GuiState {
            slots: vec![slots("input", 1), slots("output", 1), slots("fuel", 1), slots("burnt", 0)],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Furnace, 0.0, None, &[]);
        assert_eq!(m.recipe.as_ref().map(|r| (r.top, r.height, r.name.is_none())), Some((196.0, 28.0, true)));
        assert_eq!(m.dividers, [232.0, 292.0], "the craft row at 244 is 40 high: its divider 8 after");
        assert!(m.cells.iter().any(|c| c.class == Class::Fuel && c.rect[1] == 304.0), "the fuel row at 304");
        assert!(m.cells.iter().any(|c| c.class == Class::Ingredient && c.slot == Some((Role::Input, 1))));
        assert!(m.cells.iter().any(|c| c.class == Class::Product && c.slot == Some((Role::Output, 1))));
        let bar = m.bars.iter().find(|b| b.kind == BarKind::Production).unwrap();
        assert_eq!(bar.rect[0], 60.0, "between the empty cells: from 8 past the first");
        assert_eq!(bar.rect[0] + bar.rect[2], 364.0, "to 8 short of the last");
    }

    #[test]
    fn a_furnace_with_a_recipe_names_it_in_a_32_high_row_and_its_previous_one_otherwise() {
        let gui = GuiState {
            recipe: Some("iron-plate".into()),
            craft: Some(Craft {
                ingredients: vec![part("iron-ore", 1.0)],
                products: vec![part("iron-plate", 1.0)],
                seconds: 3.2,
            }),
            slots: vec![slots("input", 1), slots("output", 1), slots("fuel", 1)],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Furnace, 0.0, None, &[]);
        assert_eq!(m.dividers, [236.0, 296.0]);
        assert_eq!(m.recipe.as_ref().map(|r| r.height), Some(32.0));
        assert!(m.cells.iter().any(|c| c.class == Class::Fuel && c.rect[1] == 308.0));
        let previous = GuiState { previous: Some("gear".into()), ..Default::default() };
        let m = Machine::new(&previous, Kind::Furnace, 0.0, None, &[]);
        assert_eq!(m.recipe.as_ref().and_then(|r| r.name.clone()), Some("gear".to_string()));
    }

    #[test]
    fn a_lab_has_its_box_and_packs_without_dividers_and_marks_the_needed_ones() {
        let gui = GuiState {
            lab: Some(vec!["automation-science-pack".into(), "logistic-science-pack".into()]),
            packs: vec![(2, 500)],
            slots: vec![slots("input", 2), slots("modules", 1)],
            ..Default::default()
        };
        let needed = ["logistic-science-pack".to_string()];
        let m = Machine::new(&gui, Kind::Lab, 0.0, Some(("automation-2", 250)), &needed);
        assert!(m.dividers.is_empty());
        assert_eq!(m.research.as_ref().map(|r| (r.top, r.percent)), Some((196.0, 25)));
        let packs: Vec<&Cell> = m.cells.iter().filter(|c| c.class == Class::Pack).collect();
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[1].rect, [52.0, 258.0, 40.0, 40.0]);
        assert_eq!(packs[1].pie, Some(500), "the pack in use's pie");
        assert_eq!(packs[0].pie, None);
        assert!(!packs[0].needed && packs[1].needed);
        assert!(m.cells.iter().any(|c| c.class == Class::Module && c.rect[1] == 306.0), "the modules at 306");
    }

    #[test]
    fn a_lab_without_research_shows_none_at_zero() {
        let gui = GuiState { lab: Some(vec![]), ..Default::default() };
        let m = Machine::new(&gui, Kind::Lab, 0.0, None, &[]);
        assert_eq!(m.research, Some(ResearchBox { top: 196.0, name: None, percent: 0 }));
    }

    #[test]
    fn a_drill_without_a_target_has_bars_to_404_and_no_icon() {
        let gui = GuiState { progress: Some(300), ..Default::default() };
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[]);
        assert_eq!(m.bars[0].rect, [12.0, 196.0, 392.0, 24.0]);
        assert_eq!(m.mined, None);
        assert_eq!(m.bottom, 220.0);
    }

    #[test]
    fn a_drill_with_a_bonus_and_fuel_places_its_rows() {
        let gui = GuiState {
            bonus: Some((100, 0)),
            target: Some("iron-ore".into()),
            progress: Some(0),
            slots: vec![slots("fuel", 1)],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[]);
        assert_eq!(m.dividers, [240.0]);
        assert!(m.cells.iter().any(|c| c.rect[1] == 252.0), "the fuel row at 252");
        assert_eq!(m.mined, Some(Mined::Resource("iron-ore".into())));
        assert_eq!(m.bars[0].rect[2], 360.0, "the bars end at 372 with a target");
    }

    #[test]
    fn a_fluid_drill_shows_its_rate() {
        let gui = GuiState { target: Some("crude-oil".into()), yield_rate: Some(990), ..Default::default() };
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[]);
        assert_eq!(m.mined, Some(Mined::Fluid("9.9/s".into())));
    }

    #[test]
    fn a_boiler_has_its_fuel_row_at_the_top() {
        let gui =
            GuiState { slots: vec![slots("fuel", 1), slots("burnt", 1)], burning: Some(250), ..Default::default() };
        let m = Machine::new(&gui, Kind::Boiler, 0.0, None, &[]);
        assert_eq!(m.bottom, 236.0);
        assert_eq!(m.bars[0].fill, 0.25);
        assert!(m.cells.iter().any(|c| c.class == Class::Burnt && c.rect[0] == 372.0));
    }

    #[test]
    fn a_fluid_cell_has_no_slot_and_its_amount_from_the_fluids() {
        let gui = GuiState {
            craft: Some(Craft {
                ingredients: vec![Part { fluid: true, name: "water".into(), amount: 10.0 }],
                products: vec![Part { fluid: true, name: "steam".into(), amount: 60.0 }],
                seconds: 1.0,
            }),
            fluids: vec![("water".into(), 25), ("steam".into(), 5), ("steam".into(), 7)],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        assert_eq!(m.cells[0].slot, None);
        assert_eq!(m.cells[0].fluid, Some(("water".into(), 25)));
        assert_eq!(m.cells[1].fluid, Some(("steam".into(), 7)), "a product's is the last of its name");
    }

    #[test]
    fn progress_moves_on_while_working_and_wraps() {
        assert_eq!(progress_now(500, Some(1000), true, 0.25), 750);
        assert_eq!(progress_now(900, Some(1000), true, 0.5), 400, "wraps at 1000");
        assert_eq!(progress_now(500, Some(1000), false, 5.0), 500, "not working: stays");
        assert_eq!(progress_now(500, None, true, 5.0), 500, "no rate: stays");
    }

    #[test]
    fn a_shortage_is_red_when_less_than_one_craft_needs_and_a_full_output_is_yellow() {
        let gui = GuiState {
            craft: Some(Craft {
                ingredients: vec![part("iron-plate", 2.0)],
                products: vec![part("gear", 1.0)],
                seconds: 0.5,
            }),
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        let (ingredient, product) = (&m.cells[0], &m.cells[1]);
        assert_eq!(tone(ingredient, 1, Some("item_ingredient_shortage")), Tone::Red, "one of two is red too");
        assert_eq!(tone(ingredient, 2, Some("item_ingredient_shortage")), Tone::Normal);
        assert_eq!(tone(ingredient, 0, Some("working")), Tone::Normal, "only the shortage statuses");
        assert_eq!(tone(product, 3, Some("full_output")), Tone::Yellow);
        assert_eq!(tone(product, 0, Some("full_output")), Tone::Normal, "nothing in it: not yellow");
    }

    #[test]
    fn a_lab_pack_the_research_needs_is_red_while_it_is_missing() {
        let gui = GuiState { lab: Some(vec!["red".into(), "blue".into()]), ..Default::default() };
        let m = Machine::new(&gui, Kind::Lab, 0.0, Some(("t", 0)), &["blue".to_string()]);
        let (red, blue) = (&m.cells[0], &m.cells[1]);
        assert_eq!(tone(blue, 0, Some("missing_science_packs")), Tone::Red);
        assert_eq!(tone(blue, 1, Some("missing_science_packs")), Tone::Normal);
        assert_eq!(tone(red, 0, Some("missing_science_packs")), Tone::Normal, "not needed by the research");
    }

    #[test]
    fn fluid_rates_drop_a_point_zero() {
        assert_eq!(fluid_rate(990), "9.9/s");
        assert_eq!(fluid_rate(1200), "12/s");
        assert_eq!(fluid_rate(0), "0/s");
    }

    #[test]
    fn a_machine_s_places_say_what_they_take() {
        let gui = GuiState {
            craft: Some(Craft {
                ingredients: vec![Part { fluid: false, name: "iron-plate".into(), amount: 1.0 }],
                products: vec![Part { fluid: false, name: "gear".into(), amount: 1.0 }],
                seconds: 0.5,
            }),
            slots: vec![("input".into(), vec![None]), ("output".into(), vec![None]), ("modules".into(), vec![None])],
            ..Default::default()
        };
        let parts = Parts::of(&gui);
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[]);
        assert_eq!(
            m.accepts(&parts),
            vec![Accept::Only("iron-plate".into()), Accept::Nothing, Accept::Module],
            "an ingredient takes its item, a product nothing, a module one"
        );
        // A furnace's input takes anything: the bridge decides.
        let furnace = GuiState { slots: vec![("input".into(), vec![None])], ..Default::default() };
        let f = Machine::new(&furnace, Kind::Furnace, 0.0, None, &[]);
        assert_eq!(f.accepts(&Parts::of(&furnace)), vec![Accept::Any]);
    }
}
