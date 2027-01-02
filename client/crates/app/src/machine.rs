//! The machine window's rows: what a machine's screen shows below its preview, for a crafter, a furnace, a lab, a
//! drill, a boiler, a reactor, an ammo turret, a car, a storage tank and a pipe. Pure: [`Machine::new`] makes the rows' cells, bars, dividers
//! and lines from the screen, and `chest.rs` draws them. Positions are the game's, at interface scale 1, from the right
//! panel's top left (the first row is at 196, below the preview).

use unleashed_assets::gui::HeatRange;
use unleashed_protocol::{GuiState, Part, Role};
use unleashed_world::Parts;

use crate::settings::{self, Settings, Widths};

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
/// A heat bar's width (the content's full width).
const HEAT_W: f64 = 400.0;
/// An inserter's filter row's and size row's heights, and a splitter's input row's.
const FILTERS_H: f64 = 44.0;
const SIZE_H: f64 = 28.0;
const SPLIT_INPUT_H: f64 = 20.0;
/// A vehicle's gun part: its height, the gun's offset in its cell, and the trunk's label and cells below its top.
const GUN_PART_H: f64 = 72.0;
const GUN_INSET: f64 = 4.0;
const TRUNK_LABEL: f64 = 10.0;
const TRUNK_CELLS: f64 = 28.0;
/// The trunk's cells to a row.
const TRUNK_ROW: u32 = 10;
/// A storage tank's or pipe's rows, from its top (see `settings`): the dividers' tops, the bottom without a system and
/// with one (of its first row of slots), the slots' row height and the slots a row.
const TANK_DIVIDER_1: f64 = 112.0;
const TANK_DIVIDER_2: f64 = 160.0;
const TANK_BOTTOM: f64 = 152.0;
const TANK_BOTTOM_SYSTEM: f64 = 248.0;
const TANK_SLOT_ROW: f64 = 40.0;
const TANK_SLOTS_ROW: usize = 10;

/// What kind of machine a screen is, from its prototype's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crafter,
    Furnace,
    Lab,
    Drill,
    Boiler,
    Reactor,
    Turret,
    Vehicle,
    Inserter,
    Splitter,
    Pump,
    Tank,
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
            "reactor" => Some(Kind::Reactor),
            "ammo-turret" | "electric-turret" | "fluid-turret" => Some(Kind::Turret),
            "car" => Some(Kind::Vehicle),
            "inserter" => Some(Kind::Inserter),
            "splitter" | "lane-splitter" => Some(Kind::Splitter),
            "pump" => Some(Kind::Pump),
            "storage-tank" | "pipe" | "pipe-to-ground" => Some(Kind::Tank),
            _ => None,
        }
    }
}

/// What a cell is for: an ingredient, a product, a fuel, a burnt result, a module, a lab's pack, an ammo (a turret's
/// or a vehicle's gun ammo) or a vehicle's trunk slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ingredient,
    Product,
    Fuel,
    Burnt,
    Module,
    Pack,
    Ammo,
    Trunk,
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
    /// A reactor's or heat boiler's temperature (its text is written in it, from `Machine::temperature`).
    Heat,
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

/// A vehicle's gun: its rectangle (over its ammo cell) and the gun item's name (its icon is drawn).
#[derive(Clone, Debug, PartialEq)]
pub struct Gun {
    pub rect: [f64; 4],
    pub item: String,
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
    /// The temperature written in the heat bar, in hundredths of a degree.
    pub temperature: Option<u32>,
    /// A vehicle's guns, each over its ammo cell.
    pub guns: Vec<Gun>,
    /// The middle of the "Trunk" line, when there is a trunk.
    pub trunk_label: Option<f64>,
    /// Whether the window has this one panel only, without the character's (a heat exchanger's, a splitter's).
    pub alone: bool,
    /// An inserter's or a splitter's settings rows (None when the screen sent none).
    pub settings: Option<Settings>,
    /// A vehicle's equipment button, in the right panel's coordinates, after its last ammo cell (None without a grid).
    pub grid_button: Option<[f64; 4]>,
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

/// A heat bar's text from the word, the unit and a temperature in hundredths of a degree, with two decimals:
/// `Temperature: 129.73 °C`.
pub fn temperature_text(word: &str, unit: &str, hundredths: u32) -> String {
    format!("{word}: {:.2} {unit}", f64::from(hundredths) / 100.0)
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

/// The top of the next part of a vehicle's rows: [`TOP`] for the first (`end` None), else under a divider after `end`.
fn part_top(rows: &mut Rows, end: Option<f64>) -> f64 {
    match end {
        Some(end) => rows.next(end, true),
        None => TOP,
    }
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
    /// lab's cells the research needs are marked). `heat` is the entity's temperature range (see `GuiDb::heat`), for
    /// its heat bar.
    pub fn new(
        gui: &GuiState,
        kind: Kind,
        elapsed: f64,
        research: Option<(&str, u32)>,
        research_packs: &[String],
        heat: Option<HeatRange>,
        widths: &Widths,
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
            temperature: None,
            guns: Vec::new(),
            trunk_label: None,
            alone: false,
            settings: None,
            grid_button: None,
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
            Kind::Boiler => match gui.temperature {
                // A heat boiler has no fuel: its heat bar is its window, alone.
                Some(tc) if !has(gui, "fuel") => {
                    m.alone = true;
                    m.heat_row(tc, &mut rows, TOP, heat);
                }
                _ => {
                    m.fuel_row(gui, &mut rows, TOP);
                }
            },
            Kind::Reactor => {
                let top = if has(gui, "fuel") {
                    let end = m.fuel_row(gui, &mut rows, TOP);
                    rows.next(end, false)
                } else {
                    TOP
                };
                if let Some(tc) = gui.temperature {
                    m.heat_row(tc, &mut rows, top, heat);
                }
            }
            Kind::Turret => {
                for i in 0..role_len(gui, "turret_ammo") {
                    let rect = [LEFT + CELL * i as f64, TOP, CELL, CELL];
                    m.cells.push(Cell::plain(rect, Class::Ammo, Some((Role::TurretAmmo, i + 1))));
                }
                let ammo_end = rows.end(TOP, CELL);
                // The targets come under the ammo after a divider (a gun turret's), else first.
                if let Some(now) = gui.targets.clone() {
                    let top = if has(gui, "turret_ammo") { rows.next(ammo_end, true) } else { TOP };
                    rows.end(top, settings::TARGETS_H);
                    m.settings = Some(Settings::Turret { top, now, widths: *widths });
                }
            }
            Kind::Vehicle => m.vehicle_rows(gui, &mut rows),
            Kind::Inserter => {
                if let Some(now) = gui.inserter.clone() {
                    let mut end = rows.end(TOP, CELL);
                    if has(gui, "fuel") {
                        let fuel = rows.next(end, true);
                        end = m.fuel_row(gui, &mut rows, fuel);
                    }
                    let filters = if now.filters.is_empty() {
                        None
                    } else {
                        let top = rows.next(end, true);
                        end = rows.end(top, FILTERS_H);
                        Some(top)
                    };
                    let size = rows.next(end, true);
                    rows.end(size, SIZE_H);
                    m.settings = Some(Settings::Inserter { hand: TOP, filters, size, now, widths: *widths });
                }
            }
            Kind::Pump => {
                // A pump's window is its own panel alone, with or without its filter's row.
                m.alone = true;
                if let Some(filter) = gui.pump_filter.clone() {
                    rows.end(TOP, settings::PUMP_H);
                    m.settings = Some(Settings::Pump { top: TOP, filter, widths: *widths });
                }
            }
            Kind::Tank => {
                // A storage tank's or pipe's window is its own panel alone, with its rows when the screen sent `tk`.
                m.alone = true;
                if let Some(now) = gui.tank.clone() {
                    rows.dividers.push(TOP + TANK_DIVIDER_1);
                    match now.system.as_ref().map(|system| system.len().div_ceil(TANK_SLOTS_ROW).max(1)) {
                        Some(slot_rows) => {
                            rows.dividers.push(TOP + TANK_DIVIDER_2);
                            rows.end(TOP, TANK_BOTTOM_SYSTEM + TANK_SLOT_ROW * (slot_rows - 1) as f64);
                        }
                        None => {
                            rows.end(TOP, TANK_BOTTOM);
                        }
                    }
                    m.settings = Some(Settings::Tank { top: TOP, now });
                }
            }
            Kind::Splitter => {
                // A splitter's window is its own panel alone, with or without its settings.
                m.alone = true;
                if let Some(now) = gui.splitter.clone() {
                    let end = rows.end(TOP, SPLIT_INPUT_H);
                    let output = rows.next(end, true);
                    rows.end(output, CELL);
                    m.settings = Some(Settings::Splitter { input: TOP, output, now, widths: *widths });
                }
            }
        }
        m.dividers = rows.dividers;
        m.bottom = rows.bottom;
        m
    }

    /// The heat bar at `top` for a temperature `tc` (hundredths of a degree), filled from `heat`'s range (empty when
    /// there is none). Returns the bar's end.
    fn heat_row(&mut self, tc: u32, rows: &mut Rows, top: f64, heat: Option<HeatRange>) -> f64 {
        self.temperature = Some(tc);
        let fill = heat
            .filter(|h| h.max > h.start)
            .map_or(0.0, |h| ((f64::from(tc) / 100.0 - h.start) / (h.max - h.start)).clamp(0.0, 1.0));
        self.bars.push(Bar { rect: [LEFT, top, HEAT_W, PROGRESS_H], kind: BarKind::Heat, fill, percent: None });
        rows.end(top, PROGRESS_H)
    }

    /// A vehicle's rows: its fuel row, its guns with their ammo, and its trunk, each after the one before with a divider
    /// between (none before the first), as many of them as the screen has.
    fn vehicle_rows(&mut self, gui: &GuiState, rows: &mut Rows) {
        let mut end = None;
        if has(gui, "fuel") {
            let top = part_top(rows, end);
            end = Some(self.fuel_row(gui, rows, top));
        }
        if has(gui, "car_ammo") || gui.has_grid {
            let top = part_top(rows, end);
            end = Some(self.gun_row(gui, rows, top));
        }
        if has(gui, "trunk") {
            let top = part_top(rows, end);
            self.trunk_part(gui, rows, top);
        }
    }

    /// The gun part at `top`: each gun's icon over its ammo cell (the cells from the left, the guns for as many of them
    /// as there are guns), 72 high, and the equipment button after the last ammo cell when the vehicle has a grid.
    /// Returns the part's end.
    fn gun_row(&mut self, gui: &GuiState, rows: &mut Rows, top: f64) -> f64 {
        let ammo = role_len(gui, "car_ammo");
        for (i, item) in gui.guns.iter().take(ammo as usize).enumerate() {
            let rect = [LEFT + CELL * i as f64 + GUN_INSET, top, ICON, ICON];
            self.guns.push(Gun { rect, item: item.clone() });
        }
        for i in 0..ammo {
            let rect = [LEFT + CELL * i as f64, top + ICON, CELL, CELL];
            self.cells.push(Cell::plain(rect, Class::Ammo, Some((Role::CarAmmo, i + 1))));
        }
        if gui.has_grid {
            self.grid_button = Some([LEFT + CELL * ammo as f64, top + ICON, CELL, CELL]);
        }
        rows.end(top, GUN_PART_H)
    }

    /// The trunk part at `top`: the "Trunk" line, then the trunk's cells ten to a row. Returns the part's end.
    fn trunk_part(&mut self, gui: &GuiState, rows: &mut Rows, top: f64) -> f64 {
        self.trunk_label = Some(top + TRUNK_LABEL);
        let cells_top = top + TRUNK_CELLS;
        let trunk = role_len(gui, "trunk");
        for i in 0..trunk {
            let (row, col) = (i / TRUNK_ROW, i % TRUNK_ROW);
            let rect = [LEFT + CELL * f64::from(col), cells_top + CELL * f64::from(row), CELL, CELL];
            self.cells.push(Cell::plain(rect, Class::Trunk, Some((Role::Trunk, i + 1))));
        }
        rows.end(cells_top, CELL * f64::from(trunk.div_ceil(TRUNK_ROW)))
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
    use crate::settings;
    use unleashed_protocol::{Craft, ItemId};

    fn part(name: &str, amount: f64) -> Part {
        Part { fluid: false, name: name.into(), amount }
    }

    fn slots(role: &str, n: usize) -> (String, Vec<Option<(ItemId, u32)>>) {
        (role.to_string(), vec![None; n])
    }

    /// The rectangle of `part` in the settings' parts, if the window has it.
    fn part_of(settings: &settings::Settings, part: settings::Part) -> Option<[f64; 4]> {
        settings.parts().into_iter().find(|(p, _)| *p == part).map(|(_, r)| r)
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
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
        let bar = &m.bars[0];
        assert_eq!(bar.rect, [60.0, 264.0, 304.0, 24.0], "from 8 past the ingredient to 8 short of the product");
        assert_eq!((bar.percent, bar.fill), (Some(50), 0.5));
        gui.bonus = Some((100, 40));
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Furnace, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Furnace, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [236.0, 296.0]);
        assert_eq!(m.recipe.as_ref().map(|r| r.height), Some(32.0));
        assert!(m.cells.iter().any(|c| c.class == Class::Fuel && c.rect[1] == 308.0));
        let previous = GuiState { previous: Some("gear".into()), ..Default::default() };
        let m = Machine::new(&previous, Kind::Furnace, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Lab, 0.0, Some(("automation-2", 250)), &needed, None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Lab, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.research, Some(ResearchBox { top: 196.0, name: None, percent: 0 }));
    }

    #[test]
    fn a_drill_without_a_target_has_bars_to_404_and_no_icon() {
        let gui = GuiState { progress: Some(300), ..Default::default() };
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [240.0]);
        assert!(m.cells.iter().any(|c| c.rect[1] == 252.0), "the fuel row at 252");
        assert_eq!(m.mined, Some(Mined::Resource("iron-ore".into())));
        assert_eq!(m.bars[0].rect[2], 360.0, "the bars end at 372 with a target");
    }

    #[test]
    fn a_fluid_drill_shows_its_rate() {
        let gui = GuiState { target: Some("crude-oil".into()), yield_rate: Some(990), ..Default::default() };
        let m = Machine::new(&gui, Kind::Drill, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.mined, Some(Mined::Fluid("9.9/s".into())));
    }

    #[test]
    fn a_boiler_has_its_fuel_row_at_the_top() {
        let gui =
            GuiState { slots: vec![slots("fuel", 1), slots("burnt", 1)], burning: Some(250), ..Default::default() };
        let m = Machine::new(&gui, Kind::Boiler, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Lab, 0.0, Some(("t", 0)), &["blue".to_string()], None, &Widths::default());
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
        let m = Machine::new(&gui, Kind::Crafter, 0.0, None, &[], None, &Widths::default());
        assert_eq!(
            m.accepts(&parts),
            vec![Accept::Only("iron-plate".into()), Accept::Nothing, Accept::Module],
            "an ingredient takes its item, a product nothing, a module one"
        );
        // A furnace's input takes anything: the bridge decides.
        let furnace = GuiState { slots: vec![("input".into(), vec![None])], ..Default::default() };
        let f = Machine::new(&furnace, Kind::Furnace, 0.0, None, &[], None, &Widths::default());
        assert_eq!(f.accepts(&Parts::of(&furnace)), vec![Accept::Any]);
    }

    #[test]
    fn a_reactor_has_its_fuel_row_and_its_heat_bar_under_it() {
        let gui = GuiState {
            slots: vec![slots("fuel", 1), slots("burnt", 1)],
            burning: Some(500),
            temperature: Some(12973),
            ..Default::default()
        };
        let heat = HeatRange { start: 15.0, max: 1000.0 };
        let m = Machine::new(&gui, Kind::Reactor, 0.0, None, &[], Some(heat), &Widths::default());
        assert_eq!(m.bars[0].rect, [60.0, 212.0, 304.0, 8.0], "the burning bar between the fuel and the burnt");
        assert_eq!(m.bars[1].rect, [12.0, 244.0, 400.0, 24.0], "the heat bar 8 under the fuel row, no divider");
        assert_eq!(m.bars[1].kind, BarKind::Heat);
        assert!((m.bars[1].fill - 0.11648).abs() < 0.0001, "(129.73 - 15) / (1000 - 15)");
        assert_eq!(m.bars[1].percent, None);
        assert!(m.dividers.is_empty());
        assert_eq!(m.bottom, 268.0);
        assert_eq!(m.temperature, Some(12973));
    }

    #[test]
    fn a_reactor_without_fuel_has_its_heat_bar_at_the_top_and_none_below_the_range_start() {
        let gui = GuiState { temperature: Some(1500), ..Default::default() };
        let m = Machine::new(
            &gui,
            Kind::Reactor,
            0.0,
            None,
            &[],
            Some(HeatRange { start: 15.0, max: 1000.0 }),
            &Widths::default(),
        );
        assert_eq!(m.bars[0].rect, [12.0, 196.0, 400.0, 24.0]);
        assert_eq!(m.bottom, 220.0);
        let cold = GuiState { temperature: Some(1500), ..Default::default() };
        let m = Machine::new(&cold, Kind::Reactor, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.bars[0].fill, 0.0, "no range: nothing filled");
        let none = Machine::new(&GuiState::default(), Kind::Reactor, 0.0, None, &[], None, &Widths::default());
        assert!(none.bars.is_empty(), "no temperature: no heat bar");
    }

    #[test]
    fn a_heat_boiler_is_its_heat_bar_alone_and_a_fuel_boiler_is_not() {
        let heat = GuiState { temperature: Some(1500), ..Default::default() };
        let m = Machine::new(
            &heat,
            Kind::Boiler,
            0.0,
            None,
            &[],
            Some(HeatRange { start: 15.0, max: 1000.0 }),
            &Widths::default(),
        );
        assert_eq!(m.bars[0].rect, [12.0, 196.0, 400.0, 24.0]);
        assert_eq!(m.bars[0].fill, 0.0, "15 is the start of the range");
        assert!(m.alone);
        assert_eq!(m.bottom, 220.0);
        let fuel = GuiState { slots: vec![slots("fuel", 1)], temperature: Some(1500), ..Default::default() };
        let m = Machine::new(&fuel, Kind::Boiler, 0.0, None, &[], None, &Widths::default());
        assert!(!m.alone, "a boiler with fuel is not alone");
        assert!(m.bars.iter().all(|b| b.kind != BarKind::Heat), "and has no heat bar");
    }

    #[test]
    fn a_gun_turret_has_its_targets_under_its_ammo_after_a_divider() {
        use unleashed_protocol::TurretTargets;
        let gui = GuiState {
            slots: vec![slots("turret_ammo", 1)],
            targets: Some(TurretTargets { list: vec!["small-biter".into()], ignore: false }),
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Turret, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [244.0]);
        assert_eq!(m.bottom, 353.0, "the targets' block of 97 from 256");
        let s = m.settings.as_ref().expect("the targets");
        assert_eq!(part_of(s, settings::Part::Target(2)), Some([52.0, 284.0, 40.0, 40.0]));
    }

    #[test]
    fn an_electric_turret_has_its_targets_first_and_no_divider() {
        use unleashed_protocol::TurretTargets;
        let gui = GuiState { targets: Some(TurretTargets { list: Vec::new(), ignore: true }), ..Default::default() };
        let m = Machine::new(&gui, Kind::Turret, 0.0, None, &[], None, &Widths::default());
        assert!(m.dividers.is_empty() && m.cells.is_empty());
        assert_eq!(m.bottom, 293.0, "the block from 196 is 97 high");
        assert_eq!(Kind::of("electric-turret"), Some(Kind::Turret));
        assert_eq!(Kind::of("fluid-turret"), Some(Kind::Turret));
        let no_targets = GuiState::default();
        let bare = Machine::new(&no_targets, Kind::Turret, 0.0, None, &[], None, &Widths::default());
        assert!(bare.settings.is_none(), "no tgt: no targets");
    }

    #[test]
    fn an_ammo_turret_has_its_ammo_cells_from_the_left() {
        let gui = GuiState { slots: vec![slots("turret_ammo", 1)], ..Default::default() };
        let m = Machine::new(&gui, Kind::Turret, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.cells.len(), 1);
        assert_eq!(m.cells[0].rect, [12.0, 196.0, 40.0, 40.0]);
        assert_eq!(m.cells[0].class, Class::Ammo);
        assert_eq!(m.cells[0].slot, Some((Role::TurretAmmo, 1)));
        assert_eq!(m.bottom, 236.0);
    }

    #[test]
    fn a_car_has_its_fuel_its_guns_and_ammo_and_its_trunk_with_dividers_between() {
        let gui = GuiState {
            slots: vec![slots("fuel", 1), slots("car_ammo", 1), slots("trunk", 80)],
            guns: vec!["pistol".into()],
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Vehicle, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [244.0, 336.0]);
        assert_eq!(m.guns, [Gun { rect: [16.0, 256.0, 32.0, 32.0], item: "pistol".into() }]);
        let ammo = m.cells.iter().find(|c| c.class == Class::Ammo).unwrap();
        assert_eq!(ammo.rect, [12.0, 288.0, 40.0, 40.0]);
        assert_eq!(ammo.slot, Some((Role::CarAmmo, 1)));
        assert_eq!(m.trunk_label, Some(358.0));
        let first = m.cells.iter().find(|c| c.slot == Some((Role::Trunk, 1))).unwrap();
        assert_eq!(first.rect, [12.0, 376.0, 40.0, 40.0]);
        let last = m.cells.iter().find(|c| c.slot == Some((Role::Trunk, 80))).unwrap();
        assert_eq!(last.rect, [372.0, 656.0, 40.0, 40.0], "the eighth row, the tenth cell");
        assert_eq!(m.bottom, 696.0);
    }

    #[test]
    fn a_vehicle_with_a_grid_has_its_button_after_the_last_ammo_cell() {
        let gui = GuiState {
            slots: vec![slots("car_ammo", 2), slots("trunk", 10)],
            guns: vec!["pistol".into()],
            has_grid: true,
            ..Default::default()
        };
        let m = Machine::new(&gui, Kind::Vehicle, 0.0, None, &[], None, &Widths::default());
        let button = m.grid_button.expect("a vehicle with a grid has its button");
        let ammo = m.cells.iter().find(|c| c.class == Class::Ammo).unwrap();
        assert_eq!(button, [12.0 + 2.0 * 40.0, ammo.rect[1], 40.0, 40.0], "after the two ammo cells, on their row");
        let plain = GuiState { slots: vec![slots("trunk", 10)], ..Default::default() };
        let m = Machine::new(&plain, Kind::Vehicle, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.grid_button, None, "no grid, no button");
    }

    #[test]
    fn a_car_without_fuel_and_guns_has_no_dividers_and_its_trunk_at_the_top() {
        let gui = GuiState { slots: vec![slots("trunk", 10)], ..Default::default() };
        let m = Machine::new(&gui, Kind::Vehicle, 0.0, None, &[], None, &Widths::default());
        assert!(m.dividers.is_empty());
        assert_eq!(m.trunk_label, Some(206.0));
        assert_eq!(m.cells[0].rect, [12.0, 224.0, 40.0, 40.0]);
        assert!(m.guns.is_empty());
    }

    #[test]
    fn an_inserter_s_filter_row_and_size_row_sit_under_the_hand_with_dividers() {
        use unleashed_protocol::InserterSettings;
        let now = InserterSettings {
            hand: None,
            filters: vec![String::new(); 5],
            filter_quality: vec![None; 5],
            use_filters: false,
            blacklist: false,
            size: 0,
            max: 3,
        };
        let gui = GuiState { inserter: Some(now), ..Default::default() };
        let widths = Widths { whitelist: 57.0, use_filters: 60.0, hand_size: 80.0, ..Default::default() };
        let m = Machine::new(&gui, Kind::Inserter, 0.0, None, &[], None, &widths);
        assert_eq!(m.dividers, [244.0, 308.0]);
        assert_eq!(m.bottom, 348.0);
        assert!(!m.alone);
        let s = m.settings.as_ref().expect("the settings rows");
        assert_eq!(part_of(s, settings::Part::Filter(1)), Some([212.0, 258.0, 40.0, 40.0]));
        assert_eq!(part_of(s, settings::Part::Slider), Some([164.0, 324.0, 160.0, 20.0]));
    }

    #[test]
    fn a_burner_inserter_has_its_fuel_row_between_the_hand_and_the_filters() {
        use unleashed_protocol::InserterSettings;
        let now = InserterSettings {
            hand: Some(("iron-plate".into(), 2)),
            filters: vec![String::new(); 5],
            filter_quality: vec![None; 5],
            use_filters: true,
            blacklist: true,
            size: 2,
            max: 3,
        };
        let gui = GuiState { inserter: Some(now), slots: vec![slots("fuel", 1)], ..Default::default() };
        let m = Machine::new(&gui, Kind::Inserter, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [244.0, 304.0, 368.0]);
        assert!(m.cells.iter().any(|c| c.class == Class::Fuel && c.rect[1] == 256.0), "the fuel row at 256");
        assert_eq!(m.bottom, 408.0);
        let s = m.settings.as_ref().expect("the settings rows");
        assert_eq!(part_of(s, settings::Part::Filter(1)).map(|r| r[1]), Some(318.0), "the filters at 316 plus 2");
        assert_eq!(s.size_at(244.0), Some(2), "the override is on at 2");
    }

    #[test]
    fn an_inserter_without_filter_slots_has_no_filter_row_and_its_size_row_under_the_hand() {
        use unleashed_protocol::InserterSettings;
        let now = InserterSettings {
            hand: None,
            filters: Vec::new(),
            filter_quality: Vec::new(),
            use_filters: false,
            blacklist: false,
            size: 0,
            max: 1,
        };
        let gui = GuiState { inserter: Some(now), ..Default::default() };
        let m = Machine::new(&gui, Kind::Inserter, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [244.0]);
        assert_eq!(m.bottom, 284.0);
        let s = m.settings.as_ref().expect("the settings rows");
        assert_eq!(part_of(s, settings::Part::Mode), None, "no filter row, no mode");
    }

    #[test]
    fn a_splitter_has_its_two_rows_with_a_divider_and_is_alone() {
        use unleashed_protocol::{Side, SplitterSettings};
        let now =
            SplitterSettings { input: Side::Left, output: Side::None, filter: String::new(), filter_quality: None };
        let gui = GuiState { splitter: Some(now), ..Default::default() };
        let widths = Widths { input: 74.0, output: 85.0, left: 24.0, ..Default::default() };
        let m = Machine::new(&gui, Kind::Splitter, 0.0, None, &[], None, &widths);
        assert!(m.alone, "a splitter is its panel alone");
        assert_eq!(m.dividers, [224.0]);
        assert_eq!(m.bottom, 276.0);
        let s = m.settings.as_ref().expect("the settings rows");
        assert_eq!(
            part_of(s, settings::Part::Switch(settings::Which::Input, Side::Left)),
            Some([163.0, 198.0, 11.0, 16.0])
        );
        assert_eq!(
            part_of(s, settings::Part::Switch(settings::Which::Output, Side::Right)),
            Some([184.0, 248.0, 11.0, 16.0])
        );
        assert_eq!(part_of(s, settings::Part::Filter(1)), Some([372.0, 236.0, 40.0, 40.0]));
    }

    #[test]
    fn a_storage_tank_or_pipe_is_its_own_panel_with_its_flush_rows_and_dividers() {
        use unleashed_protocol::TankState;
        let tank = |system: Option<usize>| TankState {
            fluid: "water".into(),
            amount: 12345678,
            capacity: 25000,
            temperature: Some(150),
            pipeline: 12345678,
            pipeline_capacity: 25000,
            system: system.map(|n| vec![("water".to_string(), 1000); n]),
        };
        assert_eq!(Kind::of("storage-tank"), Some(Kind::Tank));
        assert_eq!(Kind::of("pipe"), Some(Kind::Tank));
        assert_eq!(Kind::of("pipe-to-ground"), Some(Kind::Tank));
        let without = GuiState { tank: Some(tank(None)), ..Default::default() };
        let m = Machine::new(&without, Kind::Tank, 0.0, None, &[], None, &Widths::default());
        assert!(m.alone && m.cells.is_empty(), "no slots of its own");
        assert_eq!(m.dividers, [308.0], "the divider under the entity's contents");
        assert_eq!(m.bottom, 348.0, "T+152 without a system");
        assert!(matches!(m.settings, Some(Settings::Tank { top, .. }) if top == TOP));
        let with = GuiState { tank: Some(tank(Some(11))), ..Default::default() };
        let m = Machine::new(&with, Kind::Tank, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.dividers, [308.0, 356.0], "and the one above the system");
        assert_eq!(m.bottom, 484.0, "T+248, and 40 more for the second row of slots");
        let empty = GuiState { tank: Some(tank(Some(0))), ..Default::default() };
        let m = Machine::new(&empty, Kind::Tank, 0.0, None, &[], None, &Widths::default());
        assert_eq!(m.bottom, 444.0, "one row of slots, empty");
        let bare = Machine::new(&GuiState::default(), Kind::Tank, 0.0, None, &[], None, &Widths::default());
        assert!(bare.alone && bare.settings.is_none() && bare.dividers.is_empty(), "no tk: no rows");
        assert_eq!(bare.bottom, TOP);
    }

    #[test]
    fn a_pump_has_its_filter_row_alone_at_67_high() {
        let gui = GuiState { pump_filter: Some("water".into()), ..Default::default() };
        let m = Machine::new(&gui, Kind::Pump, 0.0, None, &[], None, &Widths::default());
        assert!(m.alone && m.dividers.is_empty());
        assert_eq!(m.bottom, 263.0, "from 196, 67 high");
        let s = m.settings.as_ref().expect("the filter row");
        assert_eq!(part_of(s, settings::Part::Filter(1)), Some([12.0, 223.0, 40.0, 40.0]));
        assert_eq!(Kind::of("pump"), Some(Kind::Pump));
        let bare = Machine::new(&GuiState::default(), Kind::Pump, 0.0, None, &[], None, &Widths::default());
        assert!(bare.alone && bare.settings.is_none(), "no pf: no filter row, still alone");
    }

    #[test]
    fn a_screen_without_settings_has_no_rows_and_a_splitter_is_still_alone() {
        let inserter = Machine::new(&GuiState::default(), Kind::Inserter, 0.0, None, &[], None, &Widths::default());
        assert!(inserter.settings.is_none() && inserter.dividers.is_empty());
        assert_eq!(inserter.bottom, TOP);
        let splitter = Machine::new(&GuiState::default(), Kind::Splitter, 0.0, None, &[], None, &Widths::default());
        assert!(splitter.settings.is_none() && splitter.alone);
        assert_eq!(Kind::of("lane-splitter"), Some(Kind::Splitter));
        assert_eq!(Kind::of("inserter"), Some(Kind::Inserter));
    }

    #[test]
    fn a_temperature_is_written_with_two_decimals() {
        assert_eq!(temperature_text("Temperature", "°C", 12973), "Temperature: 129.73 °C");
        assert_eq!(temperature_text("Temperature", "°C", 1500), "Temperature: 15.00 °C");
    }
}
