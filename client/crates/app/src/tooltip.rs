//! The info boxes: the small pictures that show what the mouse is over (an item, a recipe, a crafting group), as the
//! game shows them. What a box says comes from the prototype data, the words and the inventory. The text of a box is
//! made here as parts (`Tip`), laid out and placed by pure functions that are tested, and drawn through `ui`.

use std::collections::{BTreeMap, HashMap};

use unleashed_assets::Words;
use unleashed_assets::gui::{GuiDb, Quality};
use unleashed_protocol::{ItemId, Part as Ingredient, Recipe};
use unleashed_render::{Renderer, UiQuad};

use crate::hand::Slot;
use crate::inventory::fit;
use crate::machine::{Cell, Class};
use crate::ui::{Align, BLACK, TextAt, Ui, WHITE};

/// The box's side padding: a line's text is this far from its edges (px at interface scale 1).
const SIDE: f64 = 8.0;
/// The gap above a body's first line, which is then 14 from the body's top to its middle.
const TOP_PAD: f64 = 4.0;
/// The heights of the parts (px at interface scale 1).
const TITLE_H: f64 = 30.0;
/// A dark box's one line (a group's name): 26 high.
const NAME_H: f64 = 26.0;
/// A dark title's band.
const DARK_TITLE_H: f64 = 28.0;
const LINE_H: f64 = 20.0;
const ROW_H: f64 = 36.0;
const LINE_PART_H: f64 = 8.0;
/// The body ends this far below a text's bottom (13 below its last line's middle), and below any other part's
/// bottom by `PART_END` (a row: 2 below its 36).
const TEXT_END: f64 = 3.0;
const PART_END: f64 = 2.0;
/// The game's clock before a crafting time's number: 16 across, and 1 px to the number (px at scale 1).
const CLOCK: f64 = 16.0;
const CLOCK_GAP: f64 = 1.0;
/// Texts wrap at this width, and a recipe's rows and crafting time start this far in.
const WRAP: f64 = 356.0;
const INDENT: f64 = 44.0;
/// Where a row's icon's top sits in its row.
const ROW_ICON_TOP: f64 = 2.0;
/// The distance from a recipe's box to its product's box, and the group box's offset from the mouse (px at scale 1).
pub const PRODUCT_GAP: f64 = 5.0;
pub const GROUP_OFFSET: [f64; 2] = [20.0, 22.0];
/// The distance from a slot to the box of a recipe or a queue entry (px at scale 1).
pub const SLOT_SHIFT: f64 = 8.0;

/// The label colour (255, 230, 192), and the colours of a row (248, 167, 56 orange; 254, 141, 141 red).
const LABEL: [f32; 4] = [1.0, 230.0 / 255.0, 192.0 / 255.0, 1.0];
/// The colour the game writes keys in.
const KEY: [f32; 4] = [128.0 / 255.0, 206.0 / 255.0, 240.0 / 255.0, 1.0];
const ORANGE: [f32; 4] = [248.0 / 255.0, 167.0 / 255.0, 56.0 / 255.0, 1.0];
const RED: [f32; 4] = [254.0 / 255.0, 141.0 / 255.0, 141.0 / 255.0, 1.0];
/// The thin rule between a recipe's ingredients and its time (118 grey).
const RULE: [f32; 4] = [118.0 / 255.0, 118.0 / 255.0, 118.0 / 255.0, 1.0];
/// The two pixels of a body line: a dark one above a light one. Our own picks: the game's are not measured.
const DARK: [f32; 4] = [0.0, 0.0, 0.0, 0.6];
const LIGHT: [f32; 4] = [1.0, 1.0, 1.0, 0.2];

/// The icon a row shows: an item's, or a fluid's (which has none for now).
#[derive(Clone, Debug, PartialEq)]
pub enum IconOf {
    Item(String),
    Fluid(String),
}

/// A row's colour: white when enough is in the inventory, orange when it can be made by hand, red when it can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowColour {
    White,
    Orange,
    Red,
}

/// One part of an info box. Labels are given without their colon: the box adds it.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// The box's title, on its own band above the body, in the colour given (a quality's) or black.
    Title(String, Option<[f32; 4]>),
    /// A dark box's title: a shortcut's name, and its key in brackets when it has one.
    DarkTitle { name: String, key: Option<String> },
    /// A dark box's one line of text, in the default face: a crafting group's tab. Such a box has no body.
    Name(String),
    /// A text, wrapped at 356 pixels.
    Text(String),
    /// A label and its value on one line ("Stack size: 100").
    Pair { label: String, value: String },
    /// A heading ("Ingredients:").
    Heading(String),
    /// An ingredient or a product: its icon, its amount ("1 ×") and its name, in a colour.
    Row { icon: IconOf, amount: String, name: String, colour: RowColour },
    /// A crafting time, with the clock before it: its number and unit are drawn bold ("0.5 s Crafting time").
    Time(String),
    /// A line of text in pieces, each flagged when it is in the key's colour (a control's name, as the game writes it).
    Runs(Vec<(String, bool)>),
    /// The body line: a dark pixel above a light one, across the box.
    Line,
    /// The thin grey rule across a recipe's rows, from the indent.
    Rule,
}

/// What a box says: its parts in order. The first part is the title when it is a `Title`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    pub parts: Vec<Part>,
}

/// What a box is about, as the mouse sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    Item(ItemId),
    /// A vehicle's logistic request for an item: what its trunk holds (`held`) against what it needs (`needed`).
    Request {
        item: ItemId,
        held: u32,
        needed: u32,
    },
    Recipe(String),
    Group(String),
    /// A line of text in a dark box, as a crafting group's tab has (the chest's limit button).
    Text(String),
    /// A title and nothing else: a fluid, an empty module slot, the change-recipe button, a recipe without its data.
    Title(String),
    /// A shortcut button: its name, the first key the user's keybinds have for it (None when the client doesn't know
    /// its control), and the item it gives (for its description).
    Shortcut {
        name: String,
        key: Option<String>,
        item: Option<String>,
    },
    /// The minimap: the map's name, and the key that opens the map when the user has one.
    Minimap {
        key: Option<String>,
    },
    /// A button or a layer switch of the map's window: what it is (its words), and the key that does its control when
    /// the user has one (the search's).
    MapWindow {
        hit: crate::map_window::Hit,
        key: Option<String>,
    },
}

/// A box to show: what it is about, and where it hangs. `anchor` is a rectangle in window pixels (a slot's, or a
/// point's with no size); the box goes to the anchor's right (plus `shift`) and below, else above. Window pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub subject: Subject,
    pub anchor: [f64; 4],
    pub shift: f64,
}

/// An item's title: its name, and its quality's name in brackets with the quality's colour when the game knows that
/// quality (`qualities`). A normal item, or one of an unknown quality, has its name alone.
fn item_title(item: &ItemId, words: &Words, qualities: &HashMap<String, Quality>) -> (String, Option<[f32; 4]>) {
    let name = words.item(item.name());
    match item.quality().and_then(|q| qualities.get(q).map(|quality| (q, quality))) {
        Some((q, quality)) => (format!("{name} ({})", words.quality(q)), Some(quality.colour)),
        None => (name.to_string(), None),
    }
}

/// The box of an item: its name (with its quality), its description when it has one, and its stack size.
pub fn item_tip(
    item: &ItemId,
    words: &Words,
    stack_sizes: &HashMap<String, u32>,
    qualities: &HashMap<String, Quality>,
) -> Tip {
    let name = item.name();
    let (title, colour) = item_title(item, words, qualities);
    let mut parts = vec![Part::Title(title, colour)];
    let description = words.items.get(name).map_or("", |word| word.description.as_str());
    if !description.is_empty() {
        parts.push(Part::Text(description.to_string()));
    }
    if let Some(n) = stack_sizes.get(name) {
        parts.push(Part::Pair { label: words.ui("description", "stack-size").to_string(), value: n.to_string() });
    }
    Tip { parts }
}

/// The box of a shortcut button: its name, with the key when there is one ("Copy (Control + C)"), then the description
/// of its item when it has one.
pub fn shortcut_tip(name: &str, key: Option<&str>, item: Option<&str>, words: &Words) -> Tip {
    let mut parts = vec![Part::DarkTitle { name: words.shortcut(name).to_string(), key: key.map(str::to_string) }];
    let description = item.and_then(|item| words.items.get(item)).map_or("", |word| word.description.as_str());
    if !description.is_empty() {
        parts.push(Part::Text(description.to_string()));
    }
    Tip { parts }
}

/// The box of the minimap: the map's name with its key when there is one, then the line on Shift and the wheel (see
/// [`minimap_parts`]).
pub fn minimap_tip(key: Option<&str>, words: &Words) -> Tip {
    let shift = words.ui("control-keys", "shift");
    minimap_parts(words.ui("gui-side-menu", "map"), key, shift)
}

/// The minimap's box from the game's text for its map button: two lines split at a backslash and an n. The first is the
/// name, before " (" (the key is `key`, in its brackets); the second is a line of control runs (see [`key_runs`]).
fn minimap_parts(text: &str, key: Option<&str>, shift: &str) -> Tip {
    let (first, second) = text.split_once("\\n").unwrap_or((text, ""));
    let name = first.split(" (").next().unwrap_or(first);
    let mut parts = vec![Part::DarkTitle { name: name.to_string(), key: key.map(str::to_string) }];
    if !second.is_empty() {
        parts.push(Part::Runs(key_runs(second, shift)));
    }
    Tip { parts }
}

/// The box of a button or a switch of the map's window: its name from the game's words, with the key when the user has
/// one. The game's text may carry its own key in brackets, which is left out. A frame has no box (`Tip` is empty).
pub fn map_window_tip(hit: crate::map_window::Hit, key: Option<&str>, words: &Words) -> Tip {
    let Some((section, name)) = crate::map_window::words(hit) else { return Tip::default() };
    let text = words.ui(section, name);
    let name = text.split(" (").next().unwrap_or(text);
    Tip { parts: vec![Part::DarkTitle { name: name.to_string(), key: key.map(str::to_string) }] }
}

/// The pieces of a line of the game's text. `__CONTROL_KEY_SHIFT__` is the Shift key's name (`shift`), in the key's
/// colour; the part between `__CONTROL_STYLE_BEGIN__` and `__CONTROL_STYLE_END__` is in the key's colour too; the rest
/// is plain. Other placeholders are kept as they are.
fn key_runs(line: &str, shift: &str) -> Vec<(String, bool)> {
    const SHIFT: &str = "__CONTROL_KEY_SHIFT__";
    const BEGIN: &str = "__CONTROL_STYLE_BEGIN__";
    const END: &str = "__CONTROL_STYLE_END__";
    let mut runs = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(SHIFT) {
            runs.push((shift.to_string(), true));
            rest = after;
        } else if let Some(after) = rest.strip_prefix(BEGIN) {
            let end = after.find(END).unwrap_or(after.len());
            runs.push((after[..end].to_string(), true));
            rest = after.get(end + END.len()..).unwrap_or("");
        } else {
            // Plain text, up to the next placeholder (the first character is never one: it was checked above).
            let next = rest.match_indices("__CONTROL_").map(|(i, _)| i).find(|&i| i > 0).unwrap_or(rest.len());
            runs.push((rest[..next].to_string(), false));
            rest = &rest[next..];
        }
    }
    runs
}

/// A dark title's pieces with their colours: the name, and the key between its brackets.
fn dark_title(name: &str, key: Option<&str>) -> Vec<(String, [f32; 4])> {
    match key {
        Some(key) => vec![(format!("{name} ("), LABEL), (key.to_string(), KEY), (")".to_string(), LABEL)],
        None => vec![(name.to_string(), LABEL)],
    }
}

/// The box of a vehicle's logistic request: the item's name with "description" / "logistic-request" in brackets, the
/// satisfaction line ("Satisfaction: held/needed"), then the item's own lines.
pub fn request_tip(
    item: &ItemId,
    held: u32,
    needed: u32,
    words: &Words,
    stack_sizes: &HashMap<String, u32>,
    qualities: &HashMap<String, Quality>,
) -> Tip {
    let own = item_tip(item, words, stack_sizes, qualities);
    let (name, colour) = item_title(item, words, qualities);
    let title = format!("{name} ({})", words.ui("description", "logistic-request"));
    let label = words.ui("description", "logistic-request-tooltip-satisfaction");
    let satisfaction = format!("{label}: {held}/{needed}");
    let mut parts = vec![Part::Title(title, colour), Part::Text(satisfaction)];
    parts.extend(own.parts.into_iter().skip(1));
    Tip { parts }
}

/// The box of a recipe: its name with "(Recipe)", its ingredients with what the inventory holds of each (`counts`),
/// its crafting time and its products. `recipes` are the hand-craftable ones, which can make what is missing.
pub fn recipe_tip(recipe: &Recipe, recipes: &[Recipe], words: &Words, counts: &HashMap<String, f64>) -> Tip {
    let title = format!("{} ({})", words.recipe(&recipe.name), words.ui("description", "recipe"));
    let mut parts = vec![Part::Title(title, None)];
    if !recipe.ingredients.is_empty() {
        parts.push(Part::Heading(words.ui("description", "ingredients").to_string()));
        let states = ingredient_state(recipe, recipes, counts);
        for (ingredient, state) in recipe.ingredients.iter().zip(states) {
            let (amount, colour) = match state {
                State::Enough => (format!("{} ×", amount(ingredient.amount)), RowColour::White),
                State::Makeable => (format!("{} ×", amount(ingredient.amount)), RowColour::Orange),
                State::Missing { have } => {
                    (format!("{}/{} ×", amount(have), amount(ingredient.amount)), RowColour::Red)
                }
            };
            parts.push(row_of(ingredient, amount, colour, words));
        }
        parts.push(Part::Rule);
    }
    parts.push(Part::Time(format!("{} {}", seconds(recipe.energy), words.ui("description", "crafting-time"))));
    if !recipe.products.is_empty() {
        parts.push(Part::Line);
        parts.push(Part::Heading(words.ui("description", "products").to_string()));
        for product in &recipe.products {
            let amount = format!("{} ×", amount(product.amount));
            parts.push(row_of(product, amount, RowColour::White, words));
        }
    }
    Tip { parts }
}

/// The subject of a machine's cell that holds nothing (or a fluid's cell, full or not): a fluid's name, the title
/// "module" for an empty module slot, or the item the cell is for (its box as in a chest). None when there is nothing
/// to say, as for an empty fuel or burnt-result cell.
pub fn cell_subject(cell: &Cell, words: &Words) -> Option<Subject> {
    if let Some((name, _)) = &cell.fluid {
        return Some(Subject::Title(words.fluid(name).to_string()));
    }
    if cell.class == Class::Module {
        return Some(Subject::Title(words.ui("gui", "module").to_string()));
    }
    match &cell.want {
        Some(want) if !want.fluid => Some(Subject::Item(ItemId::normal(&want.name))),
        _ => None,
    }
}

/// The subject of a machine's change-recipe button: its title.
pub fn change_recipe_subject(words: &Words) -> Subject {
    Subject::Title(words.ui("gui-assembling-machine", "change-recipe").to_string())
}

/// The box of a crafting group: its name, as the one line of a dark box.
pub fn group_tip(group: &str, words: &Words) -> Tip {
    Tip { parts: vec![Part::Name(words.group(group).to_string())] }
}

/// A row for an ingredient or a product: its icon and name (an item's or a fluid's) with its amount and colour.
fn row_of(part: &Ingredient, amount: String, colour: RowColour, words: &Words) -> Part {
    let (icon, name) = if part.fluid {
        (IconOf::Fluid(part.name.clone()), words.fluid(&part.name))
    } else {
        (IconOf::Item(part.name.clone()), words.item(&part.name))
    };
    Part::Row { icon, amount, name: name.to_string(), colour }
}

/// An amount as the game writes it: a whole number plain, else up to two decimals without trailing zeros.
pub fn amount(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{:.2}", x).trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A crafting time in seconds: "0.5 s", "2 s".
pub fn seconds(x: f64) -> String {
    format!("{} s", amount(x))
}

/// What one ingredient has: enough in the inventory, or what is missing can be made by hand, or neither (with what
/// there is).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Enough,
    Makeable,
    Missing { have: f64 },
}

/// How many steps of making an item by hand a chain may have, and how many recipes one ingredient's chain may visit
/// (past that, the ingredient is missing).
const MAX_DEPTH: usize = 8;
const MAX_VISITS: usize = 2000;

/// The state of each of a recipe's ingredients, in the recipe's order, from what the inventory holds (`have`). An
/// earlier ingredient takes what it needs, and what is left goes to the later ones. What is missing is made by the
/// first of `recipes` that has the item as a product, with its own ingredients taken the same way (at most
/// [`MAX_DEPTH`] steps, never the same recipe twice in one chain, and at most [`MAX_VISITS`] recipes visited). An item
/// being made may not be used up to make itself. A try that fails gives back what it took. Fluids are always
/// missing, and so is what can't be made: it takes what there is.
pub fn ingredient_state(recipe: &Recipe, recipes: &[Recipe], have: &HashMap<String, f64>) -> Vec<State> {
    ingredient_state_within(recipe, recipes, have, MAX_VISITS)
}

/// [`ingredient_state`] with at most `visits` recipes visited for each missing ingredient.
fn ingredient_state_within(
    recipe: &Recipe,
    recipes: &[Recipe],
    have: &HashMap<String, f64>,
    visits: usize,
) -> Vec<State> {
    let mut maker = Maker::new(recipes, have, visits);
    let own = recipes.iter().position(|r| r.name == recipe.name);
    let mut states = Vec::new();
    for part in &recipe.ingredients {
        if part.fluid {
            states.push(State::Missing { have: 0.0 });
            continue;
        }
        let here = maker.have(&part.name);
        if here >= part.amount {
            maker.set(&part.name, here - part.amount);
            states.push(State::Enough);
            continue;
        }
        let mark = maker.mark();
        maker.chain = own.into_iter().collect();
        maker.visited = 0;
        if maker.make(&part.name, part.amount, 0) {
            states.push(State::Makeable);
        } else {
            maker.undo(mark);
            maker.set(&part.name, 0.0);
            states.push(State::Missing { have: here });
        }
    }
    states
}

/// The state of making items for one ingredient list: what the inventory holds, the recipes that make each item, and
/// a log of each change, so that a failed try is undone by its log instead of a copy.
struct Maker<'a> {
    recipes: &'a [Recipe],
    /// The recipes that make each item (as an item product), in the recipes' order, with what one craft makes.
    makers: HashMap<&'a str, Vec<(usize, f64)>>,
    left: HashMap<String, f64>,
    /// Each change to `left`: the item and its value before the change.
    log: Vec<(String, f64)>,
    /// The recipes in the chain being tried (by index), and the items being made in it.
    chain: Vec<usize>,
    making: Vec<String>,
    /// The recipes visited for the ingredient being made, and the most that may be.
    visited: usize,
    limit: usize,
}

impl<'a> Maker<'a> {
    fn new(recipes: &'a [Recipe], have: &HashMap<String, f64>, limit: usize) -> Maker<'a> {
        let mut makers: HashMap<&'a str, Vec<(usize, f64)>> = HashMap::new();
        for (index, recipe) in recipes.iter().enumerate() {
            for product in recipe.products.iter().filter(|p| !p.fluid && p.amount > 0.0) {
                let list = makers.entry(product.name.as_str()).or_default();
                if !list.iter().any(|(i, _)| *i == index) {
                    list.push((index, product.amount));
                }
            }
        }
        Maker {
            recipes,
            makers,
            left: have.clone(),
            log: Vec::new(),
            chain: Vec::new(),
            making: Vec::new(),
            visited: 0,
            limit,
        }
    }

    fn have(&self, item: &str) -> f64 {
        self.left.get(item).copied().unwrap_or(0.0)
    }

    /// Sets what is left of `item`, keeping its old value in the log.
    fn set(&mut self, item: &str, value: f64) {
        let old = self.have(item);
        self.log.push((item.to_string(), old));
        self.left.insert(item.to_string(), value);
    }

    /// The log's length now: what `undo` goes back to.
    fn mark(&self) -> usize {
        self.log.len()
    }

    /// Undoes every change after `mark`, newest first.
    fn undo(&mut self, mark: usize) {
        while self.log.len() > mark {
            if let Some((item, old)) = self.log.pop() {
                self.left.insert(item, old);
            }
        }
    }

    /// Takes `need` of `item`, making what is missing by the first recipe (not in the chain) that makes it. True when
    /// it is done; a try that fails is undone by the caller (with `undo`). An item being made is never taken.
    fn make(&mut self, item: &str, need: f64, depth: usize) -> bool {
        if self.making.iter().any(|m| m == item) {
            return false;
        }
        let here = self.have(item);
        if here >= need {
            self.set(item, here - need);
            return true;
        }
        if depth >= MAX_DEPTH {
            return false;
        }
        let Some((index, made)) =
            self.makers.get(item).and_then(|list| list.iter().find(|(i, _)| !self.chain.contains(i)).copied())
        else {
            return false;
        };
        self.visited += 1;
        if self.visited > self.limit {
            return false;
        }
        let crafts = ((need - here) / made).ceil();
        let mark = self.mark();
        let recipes = self.recipes;
        self.chain.push(index);
        self.making.push(item.to_string());
        let done = recipes[index]
            .ingredients
            .iter()
            .all(|part| !part.fluid && self.make(&part.name, part.amount * crafts, depth + 1));
        self.chain.pop();
        self.making.pop();
        if done {
            // The surplus of the crafts is dropped: what was there is taken.
            self.set(item, 0.0);
        } else {
            self.undo(mark);
        }
        done
    }
}

/// Where a box goes: its top left, in window pixels, for a box of `size` (window pixels) at `anchor` (a rectangle
/// in window pixels) moved right by `shift`. Its top is the anchor's bottom, or its bottom is the anchor's top when
/// there is no room below. It is moved left to stay in the window's width, and up to its top.
pub fn place(anchor: [f64; 4], size: [f64; 2], shift: f64, window: (u32, u32)) -> [f64; 2] {
    let (width, height) = (f64::from(window.0), f64::from(window.1));
    let mut x = anchor[0] + anchor[2] + shift;
    let mut y = anchor[1] + anchor[3];
    if y + size[1] > height {
        y = anchor[1] - size[1];
    }
    if x + size[0] > width {
        x = width - size[0];
    }
    [x.max(0.0), y.max(0.0)]
}

/// The anchor of a group's box: a point at the mouse's offset (window pixels, at interface scale `scale`).
pub fn group_anchor(mouse: (f64, f64), scale: f64) -> [f64; 4] {
    [mouse.0 + GROUP_OFFSET[0] * scale, mouse.1 + GROUP_OFFSET[1] * scale, 0.0, 0.0]
}

/// The faces a box's text is set in: the bold, the semibold and the plain font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Bold,
    Semibold,
    Plain,
}

impl Face {
    /// The font prototype's name in the interface's styles.
    fn name(self) -> &'static str {
        match self {
            Face::Bold => "default-bold",
            Face::Semibold => "default-semibold",
            Face::Plain => "default",
        }
    }
}

/// How text is measured for a layout: its width in interface pixels, and its wrapping at a width.
pub trait Measure {
    fn width(&mut self, face: Face, text: &str) -> f64;
    fn wrap(&mut self, face: Face, text: &str, width: f64) -> Vec<String>;
}

/// A part laid out: its top (in the box's pixels, title included), and for a text its wrapped lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub top: f64,
    pub part: usize,
    pub lines: Vec<String>,
}

/// A box laid out at interface scale 1: its width, the title band's height (0 without a title), the body's height
/// (0 without body parts), and its parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub width: f64,
    pub title_h: f64,
    pub body_h: f64,
    pub parts: Vec<Placed>,
}

impl Laid {
    /// The box's whole height: the title band and the body.
    pub fn height(&self) -> f64 {
        self.title_h + self.body_h
    }
}

/// The height of a part (`lines` for a text).
fn height_of(part: &Part, lines: usize) -> f64 {
    match part {
        Part::Text(_) => LINE_H * lines as f64,
        Part::Title(..) | Part::Pair { .. } | Part::Heading(_) | Part::Time(_) | Part::Runs(_) => LINE_H,
        Part::DarkTitle { .. } => DARK_TITLE_H,
        Part::Name(_) => NAME_H,
        Part::Row { .. } => ROW_H,
        Part::Line | Part::Rule => LINE_PART_H,
    }
}

/// The width a part's text needs, from the indent for a row, the time and the rule. Without the box's padding.
fn content_width(part: &Part, lines: &[String], m: &mut impl Measure) -> f64 {
    match part {
        Part::Title(text, _) => m.width(Face::Bold, text),
        Part::Text(_) => lines.iter().map(|line| m.width(Face::Plain, line)).fold(0.0, f64::max),
        Part::Pair { label, value } => {
            m.width(Face::Semibold, &format!("{label}:")) + m.width(Face::Plain, &format!(" {value}"))
        }
        Part::Heading(text) => m.width(Face::Bold, &format!("{text}:")),
        Part::Row { amount, name, .. } => {
            INDENT + m.width(Face::Bold, amount) + m.width(Face::Plain, &format!(" {name}"))
        }
        Part::Time(text) => {
            let (number, rest) = split_time(text);
            INDENT + CLOCK + CLOCK_GAP + m.width(Face::Bold, number) + m.width(Face::Plain, &rest)
        }
        Part::Rule => INDENT,
        Part::Runs(runs) => runs.iter().map(|(text, _)| m.width(Face::Plain, text)).sum(),
        Part::Line | Part::Name(_) | Part::DarkTitle { .. } => 0.0,
    }
}

/// A time's text split into its number and unit, which are drawn bold ("0.5 s"), and the rest, which keeps its
/// leading space. The unit is the second word: a text with fewer words is all bold.
fn split_time(text: &str) -> (&str, String) {
    match text.match_indices(' ').nth(1) {
        Some((i, _)) => (&text[..i], text[i..].to_string()),
        None => (text, String::new()),
    }
}

/// Makes every box as wide as the widest of them: a recipe's box and its product's box.
pub fn same_width(laid: &mut [Laid]) {
    let widest = laid.iter().map(|l| l.width).fold(0.0, f64::max);
    for l in laid {
        l.width = widest;
    }
}

/// Lays a box out: its width (the widest part's text plus the padding on each side), the title band and the body.
/// The body starts 4 below the title band; each part is as high as [`height_of`]. The body ends `TEXT_END` below a
/// text's bottom and `PART_END` below any other last part's bottom.
pub fn lay_out(tip: &Tip, m: &mut impl Measure) -> Laid {
    let mut width: f64 = 0.0;
    let mut title_h = 0.0;
    let mut first = 0;
    match tip.parts.first() {
        Some(Part::Title(text, _)) => {
            width = width.max(m.width(Face::Bold, text));
            title_h = TITLE_H;
            first = 1;
        }
        Some(Part::DarkTitle { name, key }) => {
            let pieces = dark_title(name, key.as_deref());
            width = width.max(pieces.iter().map(|(text, _)| m.width(Face::Semibold, text)).sum());
            title_h = DARK_TITLE_H;
            first = 1;
        }
        Some(Part::Name(text)) => {
            width = width.max(m.width(Face::Plain, text));
            title_h = NAME_H;
            first = 1;
        }
        _ => {}
    }
    let mut top = title_h + TOP_PAD;
    // The absolute height the body ends at, once a part is laid.
    let mut end = None;
    let mut parts = Vec::new();
    for (index, part) in tip.parts.iter().enumerate().skip(first) {
        let lines = match part {
            Part::Text(text) => m.wrap(Face::Plain, text, WRAP),
            _ => Vec::new(),
        };
        let h = height_of(part, lines.len());
        width = width.max(content_width(part, &lines, m));
        let below = if matches!(part, Part::Text(_)) { TEXT_END } else { PART_END };
        parts.push(Placed { top, part: index, lines });
        end = Some(top + h + below);
        top += h;
    }
    let body_h = end.map_or(0.0, |end| end - title_h);
    Laid { width: width + 2.0 * SIDE, title_h, body_h, parts }
}

/// What the box drawing was last made from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    target: Target,
    window: (u32, u32),
    scale: f64,
    /// What the inventory holds, by item (the counts the recipes' rows show).
    have: Vec<(String, u32)>,
    recipes_rev: u64,
    arrivals: u64,
}

/// The info box's drawing state: what it last drew, so that it isn't drawn again while nothing changes.
#[derive(Default)]
pub struct Tooltip {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

/// What the box shows at one frame: the target, the window and its scale, the inventory and the recipes.
pub struct View<'a> {
    /// The window's size in physical pixels, and the bar's scale.
    pub window: (u32, u32),
    pub scale: f64,
    /// What the mouse is over, None for no box.
    pub target: Option<Target>,
    /// The hand-craftable recipes (the world's) and the character's main inventory.
    pub recipes: &'a [Recipe],
    /// The revision of `recipes`: a new list draws the box again.
    pub recipes_rev: u64,
    pub main: &'a [Slot],
}

/// The inventory's contents by item name, for the recipes' rows.
fn counts_of(main: &[Slot]) -> BTreeMap<String, u32> {
    let mut counts = BTreeMap::new();
    // Crafting counts only the normal items: the other qualities are not used in the recipes yet.
    for (item, n) in main.iter().flatten().filter(|(item, _)| item.is_normal()) {
        *counts.entry(item.name().to_string()).or_insert(0) += n;
    }
    counts
}

impl Tooltip {
    /// Draws the box for `view` (with the game's `gui` and `words`), or clears it. Call once a frame, after the
    /// interface has been updated. True when the drawing changed; [`Tooltip::quads`] is then what it is now.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, db: Option<(&GuiDb, &Words)>, view: &View) -> bool {
        let (Some((gui, words)), Some(target)) = (db, view.target.as_ref()) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = Key {
            target: target.clone(),
            window: view.window,
            scale: view.scale,
            have: counts_of(view.main).into_iter().collect(),
            recipes_rev: view.recipes_rev,
            arrivals: ui.arrivals,
        };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw_target(ui, renderer, gui, words, view, target, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The box's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The boxes for a subject: its own, and for a recipe with one product that is an item, that item's box.
fn tips_for(
    subject: &Subject,
    words: &Words,
    gui: &GuiDb,
    recipes: &[Recipe],
    counts: &HashMap<String, f64>,
) -> Vec<Tip> {
    match subject {
        Subject::Item(item) => vec![item_tip(item, words, &gui.stack_sizes, &gui.qualities)],
        Subject::Request { item, held, needed } => {
            vec![request_tip(item, *held, *needed, words, &gui.stack_sizes, &gui.qualities)]
        }
        Subject::Group(group) => vec![group_tip(group, words)],
        Subject::Text(text) => vec![Tip { parts: vec![Part::Name(text.clone())] }],
        Subject::Title(text) => vec![Tip { parts: vec![Part::Title(text.clone(), None)] }],
        Subject::Shortcut { name, key, item } => {
            vec![shortcut_tip(name, key.as_deref(), item.as_deref(), words)]
        }
        Subject::Minimap { key } => vec![minimap_tip(key.as_deref(), words)],
        Subject::MapWindow { hit, key } => vec![map_window_tip(*hit, key.as_deref(), words)],
        // A recipe the world doesn't list (a machine's, say) has no ingredients to show: its name alone.
        Subject::Recipe(name) => {
            let Some(recipe) = recipes.iter().find(|r| &r.name == name) else {
                return vec![Tip { parts: vec![Part::Title(words.recipe(name).to_string(), None)] }];
            };
            let mut tips = vec![recipe_tip(recipe, recipes, words, counts)];
            if let [product] = recipe.products.as_slice()
                && !product.fluid
            {
                tips.push(item_tip(&ItemId::normal(&product.name), words, &gui.stack_sizes, &gui.qualities));
            }
            tips
        }
    }
}

/// Where the boxes of a stack go (window pixels): the boxes, as `sizes` (each as wide as the widest, the same width),
/// are one box of their total height, placed by [`place`] at `anchor`, and stacked top to bottom `gap` apart.
pub fn stack_at(anchor: [f64; 4], sizes: &[[f64; 2]], gap: f64, shift: f64, window: (u32, u32)) -> Vec<[f64; 2]> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let width = sizes.iter().map(|size| size[0]).fold(0.0, f64::max);
    let height = sizes.iter().map(|size| size[1]).sum::<f64>() + gap * (sizes.len() - 1) as f64;
    let [x, mut y] = place(anchor, [width, height], shift, window);
    sizes
        .iter()
        .map(|size| {
            let at = [x, y];
            y += size[1] + gap;
            at
        })
        .collect()
}

/// Draws the boxes of `target`: the recipe's box, and its product's box below it (`PRODUCT_GAP` apart), placed as one
/// stack so that they never overlap.
fn draw_target(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    words: &Words,
    view: &View,
    target: &Target,
    out: &mut Vec<UiQuad>,
) {
    let s = view.scale;
    let counts: HashMap<String, f64> = counts_of(view.main).into_iter().map(|(k, v)| (k, f64::from(v))).collect();
    let tips = tips_for(&target.subject, words, gui, view.recipes, &counts);
    let mut laid: Vec<Laid> = tips.iter().map(|tip| lay_out(tip, &mut Faces { ui: &mut *ui, gui, scale: s })).collect();
    same_width(&mut laid);
    let sizes: Vec<[f64; 2]> = laid.iter().map(|l| [l.width * s, l.height() * s]).collect();
    let ats = stack_at(target.anchor, &sizes, PRODUCT_GAP * s, target.shift, view.window);
    for ((tip, laid), at) in tips.iter().zip(&laid).zip(ats) {
        draw_tip(ui, renderer, gui, tip, laid, at, s, out);
    }
}

/// The text of a face at `scale`, measured in interface pixels (0 when the style is missing).
fn width_of(ui: &mut Ui, gui: &GuiDb, scale: f64, face: Face, text: &str) -> f64 {
    match gui.fonts.get(face.name()) {
        Some(font) => f64::from(ui.text_width(font, font.size * scale as f32, text)) / scale,
        None => 0.0,
    }
}

/// The interface's text measured with the game's fonts at a scale.
struct Faces<'a> {
    ui: &'a mut Ui,
    gui: &'a GuiDb,
    scale: f64,
}

impl Measure for Faces<'_> {
    fn width(&mut self, face: Face, text: &str) -> f64 {
        width_of(self.ui, self.gui, self.scale, face, text)
    }

    fn wrap(&mut self, face: Face, text: &str, width: f64) -> Vec<String> {
        match self.gui.fonts.get(face.name()) {
            Some(font) => self.ui.wrap(font, font.size * self.scale as f32, text, (width * self.scale) as f32),
            None => vec![text.to_string()],
        }
    }
}

/// One line of `text` in `face` at interface pixels `x` and `middle` from the box's top left `at` (window pixels).
#[allow(clippy::too_many_arguments)]
fn put(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    face: Face,
    text: &str,
    (x, middle): (f64, f64),
    colour: [f32; 4],
    s: f64,
    at: [f64; 2],
) {
    let Some(font) = gui.fonts.get(face.name()) else { return };
    let line = TextAt { x: at[0] + x * s, y: at[1] + middle * s, align: Align::Left, middle: true };
    ui.text(renderer, out, font, font.size * s as f32, text, line, colour, 0.0);
}

/// A filled rectangle (window pixels) in `colour`, when the white picture is there.
fn fill(ui: &mut Ui, renderer: &mut Renderer, out: &mut Vec<UiQuad>, rect: [f64; 4], colour: [f32; 4]) {
    if let Some(white) = ui.white(renderer) {
        Ui::fill(out, rect, white, colour);
    }
}

/// The quads of one box at `at` (window pixels): its title band and body frames, then each part's text, icons and
/// lines.
#[allow(clippy::too_many_arguments)]
fn draw_tip(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    tip: &Tip,
    laid: &Laid,
    at: [f64; 2],
    s: f64,
    out: &mut Vec<UiQuad>,
) {
    let [x, y] = at;
    let width = laid.width * s;
    // A group's dark box is one band in its own frame, and a shortcut's title has that frame too; the others have a
    // title band in the light frame.
    let dark = matches!(tip.parts.first(), Some(Part::Name(_) | Part::DarkTitle { .. }));
    let band = if dark { "tooltip_frame" } else { "tooltip_title_frame_light" };
    if laid.title_h > 0.0
        && let Some(frame) = gui.frames.get(band)
    {
        ui.look(out, &frame.look, [x, y, width, laid.title_h * s], s);
    }
    if laid.body_h > 0.0
        && let Some(frame) = gui.frames.get("tooltip_panel_background")
    {
        ui.look(out, &frame.look, [x, y + laid.title_h * s, width, laid.body_h * s], s);
    }
    match tip.parts.first().filter(|_| laid.title_h > 0.0) {
        Some(Part::Title(text, colour)) => {
            put(ui, renderer, gui, out, Face::Bold, text, (SIDE, 14.0), colour.unwrap_or(BLACK), s, at)
        }
        Some(Part::DarkTitle { name, key }) => {
            let mut x = SIDE;
            for (text, colour) in dark_title(name, key.as_deref()) {
                put(ui, renderer, gui, out, Face::Semibold, &text, (x, DARK_TITLE_H / 2.0), colour, s, at);
                x += width_of(ui, gui, s, Face::Semibold, &text);
            }
        }
        Some(Part::Name(text)) => put(ui, renderer, gui, out, Face::Plain, text, (SIDE, NAME_H / 2.0), WHITE, s, at),
        _ => {}
    }
    for placed in &laid.parts {
        let top = placed.top;
        let middle = top + LINE_H / 2.0;
        match &tip.parts[placed.part] {
            Part::Text(_) => {
                for (i, line) in placed.lines.iter().enumerate() {
                    let middle = top + LINE_H * i as f64 + LINE_H / 2.0;
                    put(ui, renderer, gui, out, Face::Plain, line, (SIDE, middle), WHITE, s, at);
                }
            }
            Part::Pair { label, value } => {
                let label = format!("{label}:");
                put(ui, renderer, gui, out, Face::Semibold, &label, (SIDE, middle), LABEL, s, at);
                let x = SIDE + width_of(ui, gui, s, Face::Semibold, &label) + width_of(ui, gui, s, Face::Plain, " ");
                put(ui, renderer, gui, out, Face::Plain, value, (x, middle), WHITE, s, at);
            }
            Part::Heading(text) => {
                put(ui, renderer, gui, out, Face::Bold, &format!("{text}:"), (SIDE, middle), LABEL, s, at);
            }
            Part::Runs(runs) => {
                let mut x = SIDE;
                for (text, key) in runs {
                    let colour = if *key { KEY } else { WHITE };
                    put(ui, renderer, gui, out, Face::Plain, text, (x, middle), colour, s, at);
                    x += width_of(ui, gui, s, Face::Plain, text);
                }
            }
            Part::Row { icon, amount, name, colour } => {
                let rgb = match colour {
                    RowColour::White => WHITE,
                    RowColour::Orange => ORANGE,
                    RowColour::Red => RED,
                };
                let row_middle = top + ROW_H / 2.0;
                if let IconOf::Item(item) = icon
                    && let Some(layers) = gui.icons.get(item)
                {
                    let icon_at = [x + SIDE * s, y + (top + ROW_ICON_TOP) * s];
                    ui.icon(out, layers, icon_at, s, 1.0);
                }
                put(ui, renderer, gui, out, Face::Bold, amount, (INDENT, row_middle), rgb, s, at);
                let x = INDENT + width_of(ui, gui, s, Face::Bold, amount);
                put(ui, renderer, gui, out, Face::Plain, &format!(" {name}"), (x, row_middle), rgb, s, at);
            }
            Part::Time(text) => {
                if let Some(picture) = gui.sprites.get("clock") {
                    let clock = [fit(picture, CLOCK)];
                    let clock_at = [x + INDENT * s, y + (top + (LINE_H - CLOCK) / 2.0) * s];
                    ui.icon(out, &clock, clock_at, s, 1.0);
                }
                let (number, rest) = split_time(text);
                let number_x = INDENT + CLOCK + CLOCK_GAP;
                put(ui, renderer, gui, out, Face::Bold, number, (number_x, middle), WHITE, s, at);
                let x = number_x + width_of(ui, gui, s, Face::Bold, number);
                put(ui, renderer, gui, out, Face::Plain, &rest, (x, middle), WHITE, s, at);
            }
            Part::Line => {
                let (left, w) = (x + SIDE * s, width - 2.0 * SIDE * s);
                fill(ui, renderer, out, [left, y + (top + 3.0) * s, w, s], DARK);
                fill(ui, renderer, out, [left, y + (top + 4.0) * s, w, s], LIGHT);
            }
            Part::Rule => {
                let left = x + INDENT * s;
                let w = width - (INDENT + SIDE) * s;
                fill(ui, renderer, out, [left, y + (top + 3.0) * s, w, s], RULE);
            }
            Part::Title(..) | Part::Name(_) | Part::DarkTitle { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A measure where every character is 6 pixels wide and a wrap cuts at spaces (as the real one does).
    struct Fake;

    impl Measure for Fake {
        fn width(&mut self, _: Face, text: &str) -> f64 {
            text.chars().count() as f64 * 6.0
        }

        fn wrap(&mut self, _: Face, text: &str, width: f64) -> Vec<String> {
            crate::ui::wrap_words(text, width as f32, |line| line.chars().count() as f32 * 6.0)
        }
    }

    fn recipe(name: &str, energy: f64, ingredients: &[(&str, f64)], products: &[(&str, f64)]) -> Recipe {
        let parts = |list: &[(&str, f64)]| {
            list.iter()
                .map(|(name, amount)| Ingredient { fluid: false, name: name.to_string(), amount: *amount })
                .collect()
        };
        Recipe {
            name: name.into(),
            energy,
            group: String::new(),
            group_order: String::new(),
            subgroup: String::new(),
            subgroup_order: String::new(),
            order: String::new(),
            ingredients: parts(ingredients),
            products: parts(products),
        }
    }

    fn have(items: &[(&str, f64)]) -> HashMap<String, f64> {
        items.iter().map(|(name, n)| (name.to_string(), *n)).collect()
    }

    /// Words with the names given (the prototype's name is the word's name when none is given).
    fn words(names: &[(&str, &str)]) -> Words {
        let mut words = Words::default();
        for (proto, name) in names {
            words.items.insert(
                proto.to_string(),
                unleashed_assets::words::Word { name: name.to_string(), description: String::new() },
            );
        }
        words
    }

    /// A request's box: its title is the item's name with the bracketed word, its second line the satisfaction with the
    /// two numbers filled in, then the item's own description.
    #[test]
    fn a_request_s_box_has_its_satisfaction_before_the_item_s_own_lines() {
        let mut words = words(&[("iron-plate", "Iron plate")]);
        words.ui.insert(("description".into(), "logistic-request-tooltip-satisfaction".into()), "Satisfaction".into());
        words.ui.insert(("description".into(), "logistic-request".into()), "Logistic request".into());
        words.items.get_mut("iron-plate").unwrap().description = "A plate.".into();
        let tip = request_tip(&ItemId::normal("iron-plate"), 60, 50, &words, &HashMap::new(), &HashMap::new());
        assert_eq!(
            tip.parts,
            vec![
                Part::Title("Iron plate (Logistic request)".into(), None),
                Part::Text("Satisfaction: 60/50".into()),
                Part::Text("A plate.".into()),
            ]
        );
    }

    /// A machine cell with `class`, its want (an item of `name`, when given) and its fluid's amount (a fluid's cell).
    fn cell(class: Class, want: Option<(&str, bool)>, fluid: Option<(&str, u32)>) -> Cell {
        Cell {
            rect: [0.0, 0.0, 40.0, 40.0],
            class,
            slot: None,
            want: want.map(|(name, fluid)| crate::machine::Want { name: name.into(), fluid, amount: 1.0 }),
            fluid: fluid.map(|(name, amount)| (name.to_string(), amount)),
            pie: None,
            needed: false,
        }
    }

    #[test]
    fn an_empty_ingredient_product_or_pack_cell_has_its_items_box() {
        let plate = cell(Class::Ingredient, Some(("iron-plate", false)), None);
        assert_eq!(cell_subject(&plate, &words(&[])), Some(Subject::Item(ItemId::normal("iron-plate"))));
        let gear = cell(Class::Product, Some(("iron-gear-wheel", false)), None);
        assert_eq!(cell_subject(&gear, &words(&[])), Some(Subject::Item(ItemId::normal("iron-gear-wheel"))));
        let pack = cell(Class::Pack, Some(("automation-science-pack", false)), None);
        assert_eq!(cell_subject(&pack, &words(&[])), Some(Subject::Item(ItemId::normal("automation-science-pack"))));
    }

    #[test]
    fn an_empty_fuel_or_burnt_result_cell_has_no_box() {
        assert_eq!(cell_subject(&cell(Class::Fuel, None, None), &words(&[])), None);
        assert_eq!(cell_subject(&cell(Class::Burnt, None, None), &words(&[])), None);
        assert_eq!(
            cell_subject(&cell(Class::Ingredient, None, None), &words(&[])),
            None,
            "a furnace's cell, no recipe"
        );
    }

    #[test]
    fn a_fluid_cell_is_titled_with_the_fluid_full_or_not() {
        let mut words = words(&[]);
        words.fluids.insert(
            "water".into(),
            unleashed_assets::words::Word { name: "Made-up water".into(), description: String::new() },
        );
        let empty = cell(Class::Ingredient, Some(("water", true)), Some(("water", 0)));
        let full = cell(Class::Product, Some(("crude-oil", true)), Some(("crude-oil", 100)));
        assert_eq!(cell_subject(&empty, &words), Some(Subject::Title("Made-up water".into())));
        assert_eq!(cell_subject(&full, &words), Some(Subject::Title("crude-oil".into())), "no word: the name");
    }

    #[test]
    fn an_empty_module_slot_is_titled_module() {
        let mut words = words(&[]);
        words.ui.insert(("gui".into(), "module".into()), "Made-up module".into());
        let slot = cell(Class::Module, None, None);
        assert_eq!(cell_subject(&slot, &words), Some(Subject::Title("Made-up module".into())));
    }

    #[test]
    fn the_change_recipe_button_is_titled_from_the_words() {
        let mut words = words(&[]);
        words.ui.insert(("gui-assembling-machine".into(), "change-recipe".into()), "Made-up change".into());
        assert_eq!(change_recipe_subject(&words), Subject::Title("Made-up change".into()));
    }

    #[test]
    fn a_recipe_the_world_does_not_list_is_its_name_alone() {
        let mut words = words(&[]);
        words.recipes.insert(
            "made-up-recipe".into(),
            unleashed_assets::words::Word { name: "Made-up recipe".into(), description: String::new() },
        );
        let tips = tips_for(&Subject::Recipe("made-up-recipe".into()), &words, &GuiDb::default(), &[], &HashMap::new());
        assert_eq!(tips, vec![Tip { parts: vec![Part::Title("Made-up recipe".into(), None)] }]);
    }

    #[test]
    fn a_title_only_box_has_its_title_band_and_no_body() {
        let tip = Tip { parts: vec![Part::Title("Made-up".into(), None)] };
        let laid = lay_out(&tip, &mut Fake);
        assert_eq!(laid.title_h, TITLE_H);
        assert_eq!(laid.body_h, 0.0, "nothing under the title");
    }

    #[test]
    fn amounts_are_whole_or_two_decimals_without_trailing_zeros() {
        assert_eq!([amount(8.0), amount(0.0), amount(1000.0)], ["8", "0", "1000"]);
        assert_eq!([amount(0.5), amount(2.25), amount(1.333), amount(2.9999)], ["0.5", "2.25", "1.33", "3"]);
        assert_eq!([seconds(0.5), seconds(2.0)], ["0.5 s", "2 s"]);
    }

    #[test]
    fn a_box_is_below_the_anchor_then_above_then_moved_left_then_down_to_the_top() {
        let window = (1000, 800);
        let slot = [100.0, 100.0, 40.0, 40.0];
        // Below the slot's bottom, to its right.
        assert_eq!(place(slot, [200.0, 50.0], 0.0, window), [140.0, 140.0]);
        // No room below: its bottom at the slot's top.
        assert_eq!(place([100.0, 700.0, 40.0, 40.0], [200.0, 150.0], 0.0, window), [140.0, 550.0]);
        // The shift is added to the right, and the box is moved left when it would pass the window's right edge.
        assert_eq!(place([900.0, 100.0, 40.0, 40.0], [200.0, 50.0], 8.0, window), [800.0, 140.0]);
        assert_eq!(place([900.0, 100.0, 40.0, 40.0], [100.0, 50.0], 8.0, window), [900.0, 140.0]);
        // A box that has no room above either is put at the window's top.
        assert_eq!(place([100.0, 20.0, 40.0, 40.0], [200.0, 900.0], 0.0, window), [140.0, 0.0]);
        // A point with no size: the box's top left is the point.
        assert_eq!(place(group_anchor((300.0, 200.0), 2.0), [50.0, 20.0], 0.0, window), [340.0, 244.0]);
    }

    #[test]
    fn a_title_and_a_pair_make_the_bands_and_the_padding_round_them() {
        let tip = Tip {
            parts: vec![
                Part::Title("Iron".into(), None),
                Part::Pair { label: "Stack size".into(), value: "100".into() },
            ],
        };
        let laid = lay_out(&tip, &mut Fake);
        // The title band is 30; the pair is 34 to 54 and the body ends 2 below it, at 56: 26 under the band.
        assert_eq!((laid.title_h, laid.body_h), (30.0, 26.0));
        assert_eq!(laid.height(), 56.0);
        // The widest line is the label with its colon ("Stack size:", 11 characters) and the value with its space
        // (" 100", 4): 15 characters of 6 pixels, plus 16. The title is 4 characters.
        assert_eq!(laid.width, 15.0 * 6.0 + 16.0);
        assert_eq!(laid.parts, [Placed { top: 34.0, part: 1, lines: Vec::new() }]);
    }

    #[test]
    fn a_text_wraps_at_356_and_each_line_is_20_high() {
        let long = "word ".repeat(100);
        let tip = Tip { parts: vec![Part::Title("T".into(), None), Part::Text(long.trim().to_string())] };
        let laid = lay_out(&tip, &mut Fake);
        let lines = &laid.parts[0].lines;
        assert!(lines.len() > 1, "a long text wraps");
        assert!(lines.iter().all(|l| l.chars().count() as f64 * 6.0 <= WRAP), "no line wider than 356");
        // The body: 4 above the lines, each 20, and 13 below the last line's middle (3 below its bottom).
        assert_eq!(laid.body_h, 20.0 * lines.len() as f64 + 7.0);
    }

    #[test]
    fn rows_and_lines_have_their_heights() {
        let row = Part::Row {
            icon: IconOf::Item("x".into()),
            amount: "1 ×".into(),
            name: "n".into(),
            colour: RowColour::White,
        };
        let tip = Tip { parts: vec![Part::Heading("H".into()), row, Part::Line, Part::Rule] };
        let laid = lay_out(&tip, &mut Fake);
        let tops: Vec<f64> = laid.parts.iter().map(|p| p.top).collect();
        assert_eq!(tops, [4.0, 24.0, 60.0, 68.0]);
        // The parts end at 76; the last is a rule 8 high, so the body ends 2 below that bottom, at 78.
        assert_eq!(laid.body_h, 76.0 + PART_END);
    }

    #[test]
    fn a_row_is_indented_to_44_in_its_width() {
        let row = Part::Row {
            icon: IconOf::Item("x".into()),
            amount: "1 ×".into(),
            name: "n".into(),
            colour: RowColour::Red,
        };
        let laid = lay_out(&Tip { parts: vec![row] }, &mut Fake);
        // "1 ×" (3) then " n" (2) after the indent of 44, and the padding on both sides.
        assert_eq!(laid.width, INDENT + 5.0 * 6.0 + 16.0);
    }

    #[test]
    fn an_item_has_its_name_its_description_and_its_stack_size() {
        let mut words = words(&[("plate", "Iron plate")]);
        words.items.get_mut("plate").unwrap().description = "A plate.".into();
        let sizes = HashMap::from([("plate".to_string(), 100)]);
        let tip = item_tip(&ItemId::normal("plate"), &words, &sizes, &HashMap::new());
        assert_eq!(
            tip.parts,
            [
                Part::Title("Iron plate".into(), None),
                Part::Text("A plate.".into()),
                Part::Pair { label: "stack-size".into(), value: "100".into() },
            ],
            "no words for the label: its key"
        );
        // Without a description, and without a stack size, the item has its title alone.
        let bare = item_tip(&ItemId::normal("gear"), &words, &HashMap::new(), &HashMap::new());
        assert_eq!(bare.parts, [Part::Title("gear".into(), None)]);
    }

    #[test]
    fn a_stack_at_the_bottom_goes_above_its_slot_without_overlap() {
        let window = (1000, 800);
        // A queue slot at the bottom: the recipe's box (50 high) and its product's (40) stack 5 apart above it.
        let slot = [100.0, 760.0, 40.0, 40.0];
        let ats = stack_at(slot, &[[200.0, 50.0], [120.0, 40.0]], 5.0, 8.0, window);
        assert_eq!(ats, [[148.0, 665.0], [148.0, 720.0]], "the stack's bottom is the slot's top");
        assert!(ats[1][1] >= ats[0][1] + 50.0 + 5.0 - 1e-9, "the product's box starts below the recipe's");
        assert!(ats[1][1] + 40.0 <= slot[1] + 1e-9, "the product's box ends above the slot");
        assert!(stack_at(slot, &[], 5.0, 8.0, window).is_empty());
    }

    #[test]
    fn a_text_subject_is_its_text_in_a_dark_box_too() {
        let tips =
            tips_for(&Subject::Text("Set limit".into()), &Words::default(), &GuiDb::default(), &[], &HashMap::new());
        assert_eq!(tips, [Tip { parts: vec![Part::Name("Set limit".into())] }]);
    }

    #[test]
    fn a_group_is_its_name_in_a_dark_box() {
        let words = Words::default();
        assert_eq!(group_tip("logistics", &words).parts, [Part::Name("logistics".into())]);
        // One line: 26 high, and the name's width with the padding on each side.
        let laid = lay_out(&group_tip("logistics", &words), &mut Fake);
        assert_eq!((laid.title_h, laid.body_h, laid.height()), (26.0, 0.0, 26.0));
        assert_eq!(laid.width, 9.0 * 6.0 + 16.0);
    }

    #[test]
    fn a_text_ends_13_below_its_last_line_and_a_row_2_below_its_bottom() {
        // A one-line text at 34 (the band 30 and the 4 above): its middle at 44, so the body ends 13 below, at 57.
        let text = Tip { parts: vec![Part::Title("T".into(), None), Part::Text("a".into())] };
        assert_eq!(lay_out(&text, &mut Fake).body_h, 57.0 - 30.0);
        // A row at 34 is 36 high, so its bottom is 70 and the body ends 2 below it, at 72.
        let row = Part::Row {
            icon: IconOf::Item("x".into()),
            amount: "1 ×".into(),
            name: "n".into(),
            colour: RowColour::White,
        };
        assert_eq!(lay_out(&Tip { parts: vec![Part::Title("T".into(), None), row] }, &mut Fake).body_h, 72.0 - 30.0);
    }

    #[test]
    fn a_recipe_and_its_product_boxes_are_as_wide_as_the_wider() {
        let words = words(&[("gear", "Iron gear wheel")]);
        let rec = recipe("gear-r", 0.5, &[("plate", 2.0)], &[("gear", 1.0)]);
        let mut laid = [
            lay_out(&recipe_tip(&rec, &[], &words, &HashMap::new()), &mut Fake),
            lay_out(&item_tip(&ItemId::normal("gear"), &words, &HashMap::new(), &HashMap::new()), &mut Fake),
        ];
        assert_ne!(laid[0].width, laid[1].width, "the two boxes differ before");
        let wider = laid[0].width.max(laid[1].width);
        same_width(&mut laid);
        assert_eq!([laid[0].width, laid[1].width], [wider, wider]);
    }

    #[test]
    fn a_time_is_the_clock_then_the_bold_number_and_unit_then_the_rest() {
        assert_eq!(split_time("0.5 s Crafting time"), ("0.5 s", " Crafting time".to_string()));
        assert_eq!(split_time("2 s"), ("2 s", String::new()));
        assert_eq!(split_time("0.5"), ("0.5", String::new()), "no unit: all bold");
        // The clock (16) and its gap (1) come before the 5 bold characters and the 14 plain ones.
        let laid = lay_out(&Tip { parts: vec![Part::Time("0.5 s Crafting time".into())] }, &mut Fake);
        assert_eq!(laid.width, INDENT + CLOCK + CLOCK_GAP + 5.0 * 6.0 + 14.0 * 6.0 + 16.0);
    }

    #[test]
    fn the_belt_is_plate_white_and_gear_red_as_measured() {
        // The belt takes 1 plate, then 1 gear. With 2 plates and no gear: the plate is there, and the gear needs 2
        // plates the belt's own plate has taken.
        let belt = recipe("belt", 0.5, &[("iron-plate", 1.0), ("gear", 1.0)], &[("belt", 2.0)]);
        let recipes = [recipe("gear", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0)]), belt.clone()];
        let states = ingredient_state(&belt, &recipes, &have(&[("iron-plate", 2.0)]));
        assert_eq!(states, [State::Enough, State::Missing { have: 0.0 }]);
    }

    #[test]
    fn a_pump_with_plates_and_no_pipe_is_pipe_orange_and_steel_and_engine_red() {
        let pump = recipe("pump", 2.0, &[("engine", 1.0), ("steel", 1.0), ("pipe", 1.0)], &[("pump", 1.0)]);
        let recipes = [
            recipe("pipe", 0.5, &[("iron-plate", 1.0)], &[("pipe", 1.0)]),
            recipe("engine", 10.0, &[("steel", 1.0), ("gear", 1.0)], &[("engine", 1.0)]),
        ];
        let states = ingredient_state(&pump, &recipes, &have(&[("iron-plate", 1000.0)]));
        assert_eq!(
            states,
            [State::Missing { have: 0.0 }, State::Missing { have: 0.0 }, State::Makeable],
            "the engine and the steel are red, the pipe is made"
        );
    }

    #[test]
    fn two_ingredients_that_each_need_two_plates_share_the_plates_in_order() {
        let x = recipe("x", 1.0, &[("a", 1.0), ("b", 1.0)], &[("x", 1.0)]);
        let recipes =
            [recipe("a", 1.0, &[("plate", 2.0)], &[("a", 1.0)]), recipe("b", 1.0, &[("plate", 2.0)], &[("b", 1.0)])];
        // Three plates: a takes two and is made; b has one plate left, not two.
        let states = ingredient_state(&x, &recipes, &have(&[("plate", 3.0)]));
        assert_eq!(states, [State::Makeable, State::Missing { have: 0.0 }]);
    }

    #[test]
    fn a_loop_of_two_recipes_is_missing_not_made() {
        let top = recipe("top", 1.0, &[("a", 1.0)], &[("top", 1.0)]);
        let recipes =
            [recipe("make-a", 1.0, &[("b", 1.0)], &[("a", 1.0)]), recipe("make-b", 1.0, &[("a", 1.0)], &[("b", 1.0)])];
        assert_eq!(ingredient_state(&top, &recipes, &HashMap::new()), [State::Missing { have: 0.0 }]);
    }

    #[test]
    fn a_missing_ingredient_takes_what_there_is_and_a_fluid_is_missing() {
        let top = recipe("top", 1.0, &[("gear", 3.0)], &[("top", 1.0)]);
        let recipes = [recipe("gear", 1.0, &[("plate", 2.0)], &[("gear", 1.0)])];
        // One plate: no gear can be made (2 plates), so the 1 gear it has is shown as what there is.
        let states = ingredient_state(&top, &recipes, &have(&[("gear", 2.0), ("plate", 1.0)]));
        assert_eq!(states, [State::Missing { have: 2.0 }]);
        let fluid = Recipe { ingredients: vec![Ingredient { fluid: true, name: "water".into(), amount: 1.0 }], ..top };
        assert_eq!(ingredient_state(&fluid, &[], &have(&[("water", 9.0)])), [State::Missing { have: 0.0 }]);
    }

    #[test]
    fn a_recipe_box_has_its_ingredients_coloured_its_time_and_its_product() {
        let belt = recipe("belt", 0.5, &[("iron-plate", 1.0), ("gear", 1.0)], &[("belt", 2.0)]);
        let recipes = [recipe("gear", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0)]), belt.clone()];
        let counts = have(&[("iron-plate", 2.0)]);
        let tip = recipe_tip(&belt, &recipes, &Words::default(), &counts);
        assert_eq!(tip.parts[0], Part::Title("belt (recipe)".into(), None));
        assert_eq!(tip.parts[1], Part::Heading("ingredients".into()));
        assert_eq!(
            tip.parts[2],
            Part::Row {
                icon: IconOf::Item("iron-plate".into()),
                amount: "1 ×".into(),
                name: "iron-plate".into(),
                colour: RowColour::White,
            }
        );
        assert_eq!(
            tip.parts[3],
            Part::Row {
                icon: IconOf::Item("gear".into()),
                amount: "0/1 ×".into(),
                name: "gear".into(),
                colour: RowColour::Red,
            }
        );
        assert_eq!(tip.parts[4], Part::Rule);
        assert_eq!(tip.parts[5], Part::Time("0.5 s crafting-time".into()));
        assert_eq!(tip.parts[6], Part::Line);
        assert_eq!(tip.parts[7], Part::Heading("products".into()));
    }

    #[test]
    fn a_makeable_row_shows_the_amount_the_recipe_needs_in_orange() {
        // Two gears are needed and one is held: the second is made from two plates, so it is orange, and the row
        // shows the 2 the recipe needs (what is missing is 1, but that is not what the row says).
        let gear = recipe("gear", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0)]);
        let top = recipe("top", 1.0, &[("gear", 2.0)], &[("top", 1.0)]);
        let recipes = [gear];
        let tip = recipe_tip(&top, &recipes, &Words::default(), &have(&[("iron-plate", 2.0), ("gear", 1.0)]));
        let Part::Row { amount, colour, .. } = &tip.parts[2] else { panic!("the row") };
        assert_eq!((amount.as_str(), *colour), ("2 ×", RowColour::Orange), "2 gears needed, 1 held");
    }

    #[test]
    fn an_orange_row_shows_its_need_when_an_earlier_ingredient_took_some() {
        // The first gear takes one of the two held, so the second needs 2 and has 1: it is made from two plates, and
        // its row shows the 2 it needs.
        let gear = recipe("gear", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0)]);
        let top = recipe("top", 1.0, &[("gear", 1.0), ("gear", 2.0)], &[("top", 1.0)]);
        let recipes = [gear];
        let tip = recipe_tip(&top, &recipes, &Words::default(), &have(&[("iron-plate", 2.0), ("gear", 2.0)]));
        let Part::Row { amount, colour, .. } = &tip.parts[3] else { panic!("the second row") };
        assert_eq!((amount.as_str(), *colour), ("2 ×", RowColour::Orange));
    }

    #[test]
    fn a_chain_past_its_visit_limit_is_missing() {
        // x from y, y from z, z from plate: three recipes visited for x. Three visits make it; two do not.
        let top = recipe("top", 1.0, &[("x", 1.0)], &[("top", 1.0)]);
        let recipes = [
            recipe("make-x", 1.0, &[("y", 1.0)], &[("x", 1.0)]),
            recipe("make-y", 1.0, &[("z", 1.0)], &[("y", 1.0)]),
            recipe("make-z", 1.0, &[("plate", 1.0)], &[("z", 1.0)]),
        ];
        let held = have(&[("plate", 1.0)]);
        assert_eq!(ingredient_state_within(&top, &recipes, &held, 3), [State::Makeable]);
        assert_eq!(ingredient_state_within(&top, &recipes, &held, 2), [State::Missing { have: 0.0 }]);
        assert_eq!(ingredient_state(&top, &recipes, &held), [State::Makeable], "the game's limit is far above");
    }

    #[test]
    fn an_item_being_made_is_not_used_up_to_make_itself() {
        // A from B and B from A, one A held and two needed: the held A may not make the B that makes the A.
        let top = recipe("top", 1.0, &[("a", 2.0)], &[("top", 1.0)]);
        let recipes =
            [recipe("make-a", 1.0, &[("b", 1.0)], &[("a", 1.0)]), recipe("make-b", 1.0, &[("a", 1.0)], &[("b", 1.0)])];
        assert_eq!(ingredient_state(&top, &recipes, &have(&[("a", 1.0)])), [State::Missing { have: 1.0 }]);
        // With the second A held, nothing needs making.
        assert_eq!(ingredient_state(&top, &recipes, &have(&[("a", 2.0)])), [State::Enough]);
    }

    #[test]
    fn the_product_box_is_only_for_one_item_product() {
        let gear = recipe("gear", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0)]);
        let recipes = [gear.clone()];
        let gui = GuiDb::default();
        let words = Words::default();
        let tips = tips_for(&Subject::Recipe("gear".into()), &words, &gui, &recipes, &HashMap::new());
        assert_eq!(tips.len(), 2, "one item product: its box follows");
        let two = recipe("two", 0.5, &[("iron-plate", 2.0)], &[("gear", 1.0), ("pipe", 1.0)]);
        let tips = tips_for(&Subject::Recipe("two".into()), &words, &gui, &[two], &HashMap::new());
        assert_eq!(tips.len(), 1, "two products: none");
        let missing = tips_for(&Subject::Recipe("missing".into()), &words, &gui, &recipes, &HashMap::new());
        assert_eq!(missing.len(), 1, "a recipe the world doesn't list: its name alone, no product box");
    }

    #[test]
    fn crafting_counts_only_the_normal_items() {
        let main: Vec<Slot> = vec![
            Some((ItemId::normal("plate"), 158)),
            Some((ItemId::new("plate", "uncommon"), 120)),
            Some((ItemId::new("plate", "rare"), 100)),
        ];
        assert_eq!(counts_of(&main).get("plate"), Some(&158));
    }

    #[test]
    fn a_quality_item_s_title_names_its_quality_in_the_quality_s_colour() {
        let words = words(&[]);
        let rare =
            Quality { icon: Vec::new(), colour: [0.1, 0.6, 0.2, 1.0], level: 1, order: "b".into(), draws_mark: true };
        let qualities = HashMap::from([("uncommon".to_string(), rare)]);
        let tip = item_tip(&ItemId::new("plate", "uncommon"), &words, &HashMap::new(), &qualities);
        assert_eq!(tip.parts[0], Part::Title("plate (uncommon)".into(), Some([0.1, 0.6, 0.2, 1.0])));
        let unknown = item_tip(&ItemId::new("plate", "mystery"), &words, &HashMap::new(), &qualities);
        assert_eq!(unknown.parts[0], Part::Title("plate".into(), None), "a quality the game doesn't know is not named");
        let normal = item_tip(&ItemId::normal("plate"), &words, &HashMap::new(), &qualities);
        assert_eq!(normal.parts[0], Part::Title("plate".into(), None), "a normal item's title is unchanged");
    }

    #[test]
    fn a_shortcut_box_has_its_key_and_its_items_description() {
        let mut words = Words::default();
        let word = |name: &str, description: &str| unleashed_assets::words::Word {
            name: name.to_string(),
            description: description.to_string(),
        };
        words.shortcuts.insert("copy".to_string(), word("Copy", ""));
        words.items.insert("copy-paste-tool".to_string(), word("Copy", "Save an area."));
        let keyed = shortcut_tip("copy", Some("Control + C"), Some("copy-paste-tool"), &words);
        let title = |key: Option<&str>| Part::DarkTitle { name: "Copy".to_string(), key: key.map(str::to_string) };
        assert_eq!(keyed.parts, vec![title(Some("Control + C")), Part::Text("Save an area.".to_string())]);
        let written: String = dark_title("Copy", Some("Control + C")).into_iter().map(|(text, _)| text).collect();
        assert_eq!(written, "Copy (Control + C)");
        let bare = shortcut_tip("copy", None, Some("copy-paste-tool"), &words);
        assert_eq!(bare.parts[0], title(None), "no key: the name alone");
        let no_item = shortcut_tip("copy", None, None, &words);
        assert_eq!(no_item.parts, vec![title(None)], "no item: no description");
    }

    /// The game's text for the map button, as `core.cfg` has it: its two lines are split at a literal backslash and n.
    const MAP_TEXT: &str = "Map (__CONTROL__toggle-map__)\\n\
        __CONTROL_KEY_SHIFT____CONTROL_STYLE_BEGIN__ + Mouse wheel__CONTROL_STYLE_END__ to zoom in and out.";

    #[test]
    fn the_minimap_box_is_the_map_name_with_its_key_and_the_shift_line() {
        let tip = minimap_parts(MAP_TEXT, Some("Tab"), "Shift");
        assert_eq!(
            tip.parts,
            vec![
                Part::DarkTitle { name: "Map".into(), key: Some("Tab".into()) },
                Part::Runs(vec![
                    ("Shift".into(), true),
                    (" + Mouse wheel".into(), true),
                    (" to zoom in and out.".into(), false),
                ]),
            ]
        );
        let unbound = minimap_parts(MAP_TEXT, None, "Shift");
        assert_eq!(unbound.parts[0], Part::DarkTitle { name: "Map".into(), key: None }, "no key: the name alone");
    }

    #[test]
    fn a_text_with_one_line_has_no_runs() {
        let tip = minimap_parts("Map", None, "Shift");
        assert_eq!(tip.parts, vec![Part::DarkTitle { name: "Map".into(), key: None }]);
    }

    #[test]
    fn key_runs_keep_other_placeholders_and_plain_text() {
        assert_eq!(key_runs("plain text", "Shift"), vec![("plain text".to_string(), false)]);
        assert_eq!(
            key_runs("a __CONTROL__other__ b", "Shift"),
            vec![("a ".to_string(), false), ("__CONTROL__other__ b".to_string(), false)],
            "an unknown placeholder stays as it is"
        );
        assert_eq!(key_runs("", "Shift"), Vec::new());
    }
}
