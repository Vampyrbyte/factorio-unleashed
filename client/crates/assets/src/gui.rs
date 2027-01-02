//! The interface's pictures and fonts, read from the dump at run time: the `gui-style` buttons and frames
//! (the quickbar is drawn with them), the `font` prototypes, and the items' icons. A style is its parent's
//! fields with its own over them. Nothing here is copied from the game's files: the pictures are cut out
//! of the install's sheets when they are drawn.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};

use crate::Install;
use crate::building::colour;
use crate::death::fonts_from_info;
use crate::graphics::{Layer, LayerKind, SpriteRect, num};
use crate::planners::PlannerDb;

/// An icon's pixels per tile at scale 1: an icon of `icon_size` pixels is scaled to this many.
const ICON_PIXELS: f32 = 32.0;

/// One part of a picture stretched over a rectangle: which pixels of the sheet, and how they are laid.
/// Three forms, from the layer's fields: a corner piece (`position` and `corner_size`: a three by three
/// picture whose middle is `centre`, or one pixel), a square (`position`, `size` and `border`: the edges
/// are `corner` pixels wide), or a centre only (`center`: one stretched piece, `corner` 0).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The sheet's file, `__core__/...`.
    pub file: Arc<str>,
    /// The top left of the piece in the sheet, in pixels.
    pub x: u32,
    pub y: u32,
    /// The width of the edges and corners, in sheet pixels (0 for a centre only).
    pub corner: u32,
    /// The middle part's rectangle in the sheet (`x`, `y`, `w`, `h`), when the layer gives one.
    pub centre: Option<[u32; 4]>,
    /// The square's size in sheet pixels, for a square piece (None otherwise).
    pub size: Option<[u32; 2]>,
    /// Sheet pixels to screen pixels at interface scale 1 (`scale`, else the sheet's `default_sprite_scale`).
    pub scale: f32,
    /// The tint, RGBA 0-1 straight alpha (white when none).
    pub tint: [f32; 4],
    /// Drawn outside the rectangle (`draw_type` `outer`).
    pub outer: bool,
    /// Drawn inside the rectangle, over the look's middle (`draw_type` `inner`, a shadow's).
    pub inner: bool,
    /// The four `*_outer_border_shift` values, in top, right, bottom and left order. They are screen
    /// pixels at interface scale 1, whatever `scale` is, added to that edge's coordinate (a plus is down or right).
    pub shift: [f32; 4],
    /// The arrow form of a centre-only piece whose set has a point at its right end (see [`Arrow`]). Its `centre`
    /// is the middle that stretches between the left end and the point.
    pub arrow: Option<Arrow>,
}

/// The parts of an arrow button's set besides its middle: the left end (its top corner, its side and its bottom
/// corner) and the point at the right end. Each is a sheet rectangle (`x`, `y`, `w`, `h`).
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    pub left: [[u32; 4]; 3],
    pub point: [u32; 4],
}

/// A frame's border: the eight parts of its picture round its rectangle, with no middle. The corners are square
/// and the sides are one sheet pixel across; each part is stretched over its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    pub top_left: Piece,
    pub top_right: Piece,
    pub bottom_left: Piece,
    pub bottom_right: Piece,
    /// Drawn above and below the middle, one sheet row tall (`horizontal_line`).
    pub horizontal: Piece,
    /// Drawn left and right of the middle, one sheet column wide (`vertical_line`).
    pub vertical: Piece,
}

/// A look of a widget: its pictures for the base, the shadow and the glow (each may be missing), and a frame's
/// border when its style gives one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub base: Option<Piece>,
    pub shadow: Option<Piece>,
    pub glow: Option<Piece>,
    pub border: Option<Border>,
}

/// A button style: its size in pixels, its font's prototype name and its look in each state.
#[derive(Debug, Clone, Default)]
pub struct ButtonStyle {
    pub size: [f32; 2],
    /// The font prototype's name (`font`); empty when the style gives none.
    pub font: String,
    pub normal: Look,
    pub hovered: Look,
    pub clicked: Look,
    pub disabled: Look,
    pub selected: Look,
    /// The colour of the progress pie drawn over the button (`pie_progress_color`), RGBA 0-1; None when the style
    /// gives none.
    pub pie: Option<[f32; 4]>,
    /// The text colours of the states (`default_font_color` and the others), each None where the style gives none.
    pub font_colours: ButtonFontColours,
}

/// A button style's text colours by state: the default, hovered, selected and disabled ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ButtonFontColours {
    pub normal: Option<[f32; 4]>,
    pub hovered: Option<[f32; 4]>,
    pub selected: Option<[f32; 4]>,
    pub disabled: Option<[f32; 4]>,
}

/// A frame style: its padding (top, right, bottom and left, in pixels) and its look.
#[derive(Debug, Clone, Default)]
pub struct FrameStyle {
    pub padding: [f32; 4],
    pub look: Look,
}

/// A progress bar's style (`progressbar_style`): the background and the filled part's looks, the filled part's
/// colour and the colour of the text where the filled part covers it (RGBA 0-1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarStyle {
    pub background: Look,
    pub bar: Look,
    pub colour: [f32; 4],
    pub filled_font_colour: [f32; 4],
}

/// A quality: its icon (one tile, as an item's), its colour (the title of a box), its level and order (the next
/// quality up or down is by these) and whether its icon is drawn over an item's (`draw_sprite_by_default`; the
/// normal quality has none).
#[derive(Debug, Clone)]
pub struct Quality {
    pub icon: Vec<Layer>,
    pub colour: [f32; 4],
    pub level: u32,
    pub order: String,
    pub draws_mark: bool,
}

/// A technology: its icon (one tile, as an item's) and the names of the packs its research takes (`unit`'s
/// ingredients; empty without a unit).
#[derive(Debug, Clone, Default)]
pub struct Technology {
    pub icon: Vec<Layer>,
    pub packs: Vec<String>,
}

/// A text field's style (`textbox_style`): its font's prototype name, its width in pixels (0 when the style gives
/// none), and its look when it is not active, when it is (the keyboard is in it) and when it is disabled.
#[derive(Debug, Clone, Default)]
pub struct FieldStyle {
    pub font: String,
    pub width: f32,
    pub default: Look,
    pub active: Look,
    pub disabled: Look,
    /// Whether the text is centred (`horizontal_align` `center`) rather than at the left.
    pub centred: bool,
    /// The text's colour when the field is disabled (`disabled_font_color`), when the style gives one.
    pub disabled_font: Option<[f32; 4]>,
}

/// A checkbox's style (`checkbox`): its font's prototype name, its look when it is off and hovered, when it is on
/// and when it is on and hovered, and the mark drawn over it when it is on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckStyle {
    pub font: String,
    pub normal: Look,
    pub hovered: Look,
    pub selected: Look,
    pub selected_hovered: Look,
    pub mark: Look,
}

/// A switch's style (`switch`): its background (and the hovered one), its knob (the `button` it has, in its look
/// when it is not hovered and when it is), and the fonts and colours of its chosen and other sides' words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SwitchStyle {
    pub background: Look,
    pub hover_background: Look,
    pub knob: Look,
    pub knob_hovered: Look,
    pub active_font: String,
    pub active_colour: [f32; 4],
    pub inactive_font: String,
    pub inactive_colour: [f32; 4],
}

/// A notched slider's style (`notched_slider`): its full and empty bars (the empty one's left cap, middle and right
/// cap, the middle with the bar's shadow), its notch, and its knob's looks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SliderStyle {
    pub full: Look,
    pub full_disabled: Look,
    /// The empty bar's left cap, middle and right cap (the middle has the bar's shadow).
    pub empty: [Look; 3],
    pub empty_disabled: [Look; 3],
    pub notch: Look,
    pub knob: Look,
    pub knob_hovered: Look,
    pub knob_disabled: Look,
}

/// A slider handle's looks: not hovered, hovered, and disabled (a button's graphical sets).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Knob {
    pub normal: Look,
    pub hovered: Look,
    pub disabled: Look,
}

/// A double slider's style (`notched_double_slider`, with its parent `double_slider`): its full and empty bars (the
/// empty one's left cap, middle and right cap), each with its disabled form, its notch, and the looks of its two
/// handles: the low one (`button`) and the high one (`high_button`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DoubleSliderStyle {
    pub full: Look,
    pub full_disabled: Look,
    /// The empty bar's left cap, middle and right cap (the middle has the bar's shadow).
    pub empty: [Look; 3],
    pub empty_disabled: [Look; 3],
    pub notch: Look,
    pub low: Knob,
    pub high: Knob,
}

/// A font prototype: the font file's name in the game's `info.json`, its size, and whether it has a border.
#[derive(Debug, Clone, PartialEq)]
pub struct FontStyle {
    pub from: String,
    pub size: f32,
    pub border: bool,
}

/// An item's place in the item lists: its group and subgroup, and their orders.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemPlace {
    pub name: String,
    pub group: String,
    pub group_order: String,
    pub subgroup: String,
    pub subgroup_order: String,
    pub order: String,
}

/// Everything the interface draws with, by name.
#[derive(Debug, Clone, Default)]
pub struct GuiDb {
    /// `button_style` and `tab_style` entries of `gui-style.default` that can be read, by name.
    pub buttons: HashMap<String, ButtonStyle>,
    /// `frame_style` entries of `gui-style.default` that can be read, by name.
    pub frames: HashMap<String, FrameStyle>,
    /// `font` prototypes, by name.
    pub fonts: HashMap<String, FontStyle>,
    /// `textbox_style` entries of `gui-style.default` that can be read, by name.
    pub fields: HashMap<String, FieldStyle>,
    /// Items' icons (every prototype with a `stack_size` that has `icons` or `icon`), by name. Each layer is
    /// one icon, drawn so that its whole is one tile at scale 1 (32 pixels).
    pub icons: HashMap<String, Vec<Layer>>,
    /// The `utility-sprites` `default` entries of the form [`sprite_layer`] reads, by name (`hand_black`, `close`...).
    pub sprites: HashMap<String, Layer>,
    /// Each item's `stack_size`, by item name.
    pub stack_sizes: HashMap<String, u32>,
    /// The items a player can choose (the picker's), in no set order: see [`item_place`].
    pub items: Vec<ItemPlace>,
    /// The entities a turret can list as a priority target, in no set order: see [`target_place`]. Ones with no
    /// readable icon are left out.
    pub targets: Vec<ItemPlace>,
    /// Each target's icon (see `targets`), by entity name.
    pub target_icons: HashMap<String, Vec<Layer>>,
    /// The fluids a pump's filter can take, in no set order: see [`fluid_place`].
    pub fluids: Vec<ItemPlace>,
    /// The signals the blueprint window's picker lists, in no set order: every item of `items`, every fluid of
    /// `fluids` and every virtual signal (see [`virtual_place`]), each named by its [`signal_key`].
    pub signals: Vec<ItemPlace>,
    /// Each signal's icon, by its [`signal_key`]: every item, fluid and virtual signal that has one, hidden ones too,
    /// since a blueprint may already use one.
    pub signal_icons: HashMap<String, Vec<Layer>>,
    /// The names of the module items (the prototypes of the `module` type): what a machine's module slot takes.
    pub modules: HashSet<String>,
    /// The names of the prototypes whose count is never shown in a slot or at the cursor (blueprints, books,
    /// deconstruction and upgrade planners), even when they stack to one.
    pub uncounted: HashSet<String>,
    /// Each recipe's icon (see [`recipe_icon`]), by recipe name. Recipes with no readable icon are left out.
    pub recipe_icons: HashMap<String, Vec<Layer>>,
    /// Each item group's icon (`item-group`), by group name. Groups with no readable icon are left out.
    pub group_icons: HashMap<String, Vec<Layer>>,
    /// Each `progressbar_style` (one without a parent inherits `progressbar`), by name.
    pub bars: HashMap<String, BarStyle>,
    /// Each technology's icon and packs, by name.
    pub technologies: HashMap<String, Technology>,
    /// Each quality prototype's look, by quality name (see [`Quality`]).
    pub qualities: HashMap<String, Quality>,
    /// Each fluid's icon, drawn as an item's icon is (one tile at scale 1), by fluid name.
    pub fluid_icons: HashMap<String, Vec<Layer>>,
    /// Each fluid's `base_color` (RGB, 0-1), by fluid name: a storage tank's or pipe's bar is drawn in it.
    pub fluid_colours: HashMap<String, [f32; 3]>,
    /// Each equipment prototype's look, by name (see [`EquipmentLook`]): the types ending in `-equipment` whose shape
    /// is a full rectangle.
    pub equipment: HashMap<String, EquipmentLook>,
    /// Each item that places a piece of equipment, by item name: the equipment's name.
    pub equips: HashMap<String, String>,
    /// The equipment colours from `utility-constants` (see [`EquipmentStyle`]).
    pub equipment_style: EquipmentStyle,
    /// Each resource's icon, drawn as an item's icon is, by resource name.
    pub resource_icons: HashMap<String, Vec<Layer>>,
    /// The empty fuel slot's picture: `burner-usage` `fuel`'s `empty_slot_sprite`.
    pub empty_fuel: Option<Layer>,
    /// The any-quality sprite (`any_quality` in the utility sprites), for a filter or request of any quality. Empty
    /// when the game has none.
    pub any_quality: Vec<Layer>,
    /// The drop-down's arrow: the `icon` of the `dropdown` style, when it can be read.
    pub dropdown_arrow: Option<Layer>,
    /// The radius of the character's dot on the map, in tiles: `utility-constants` `default.chart`'s
    /// `chart_player_circle_size`, when the dump gives it.
    pub chart_player_radius: Option<f64>,
    /// The width of a tag's icon on the map, in tiles: `utility-constants` `chart.custom_tag_scale`, when the dump gives
    /// it.
    pub chart_tag_tiles: Option<f64>,
    /// Each `reactor`'s and heat-driven `boiler`'s temperature range, by entity name.
    pub heat: HashMap<String, HeatRange>,
    /// The lists of the planner windows (see [`PlannerDb`]).
    pub planners: PlannerDb,
    /// The `checkbox` style, when it can be read.
    pub checkbox: Option<CheckStyle>,
    /// The `radiobutton` style (drawn as a checkbox is, see [`CheckStyle`]), when it can be read.
    pub radio: Option<CheckStyle>,
    /// The `switch` style, when it can be read.
    pub switch: Option<SwitchStyle>,
    /// The `notched_slider` style, when it can be read.
    pub slider: Option<SliderStyle>,
    /// The `notched_double_slider` style (the request's slider), when it can be read.
    pub double_slider: Option<DoubleSliderStyle>,
    /// The shortcut bar's buttons, in their order (see [`crate::shortcuts::from_dump`]).
    pub shortcuts: Vec<crate::shortcuts::Shortcut>,
}

/// An equipment prototype's look in a grid: its type, its size in cells, its sprite (with its scale) and its two
/// background colours (premultiplied RGBA): the normal one, and the one it is drawn over when held over a grid. A
/// colour is None when neither the prototype nor `utility-constants` gives one. `item` is what taking the piece out
/// gives: its `take_result`, else the first item by name that places it (None when no item does).
#[derive(Debug, Clone)]
pub struct EquipmentLook {
    pub kind: String,
    pub w: u32,
    pub h: u32,
    pub sprite: Option<Layer>,
    pub background: Option<[f32; 4]>,
    pub grabbed: Option<[f32; 4]>,
    pub item: Option<String>,
}

/// The equipment colours from `utility-constants`: the backgrounds a prototype without its own takes, and the tints
/// a switched-off roboport or exoskeleton is drawn with. Each is None when the dump gives none.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EquipmentStyle {
    pub background: Option<[f32; 4]>,
    pub grabbed: Option<[f32; 4]>,
    /// Tints a switched-off piece's sprite (RGBA).
    pub disabled_tint: Option<[f32; 4]>,
    /// Tints a switched-off piece's background (RGB).
    pub disabled_background_tint: Option<[f32; 3]>,
}

/// A prototype name the dump gives either as a string or as an object with a `name`.
fn proto_name(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("name")?.as_str().map(str::to_owned),
        _ => None,
    }
}

/// An equipment prototype's look (see [`EquipmentLook`]). None without a shape, or with one that is not a full
/// rectangle (`type` other than `full`).
fn equipment_look(
    kind: &str,
    name: &str,
    proto: &Value,
    equips: &HashMap<String, String>,
    style: &EquipmentStyle,
) -> Option<EquipmentLook> {
    let shape = proto.get("shape")?;
    if shape.get("type").and_then(Value::as_str).is_some_and(|t| t != "full") {
        return None;
    }
    let cells = |k: &str| shape.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    let item = proto.get("take_result").and_then(proto_name).or_else(|| {
        equips.iter().filter(|(_, equipment)| equipment.as_str() == name).map(|(item, _)| item.clone()).min()
    });
    Some(EquipmentLook {
        kind: kind.to_string(),
        w: cells("width")?,
        h: cells("height")?,
        sprite: proto.get("sprite").and_then(sprite_layer),
        background: proto.get("background_color").and_then(colour).or(style.background),
        grabbed: proto.get("grabbed_background_color").and_then(colour).or(style.grabbed),
        item,
    })
}

/// What a heat bar runs from and to, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeatRange {
    pub start: f64,
    pub max: f64,
}

/// A heat range from a prototype's heat part (`heat_buffer`, or a heat boiler's `energy_source`): it starts at its
/// `default_temperature` (15 when it has none) and runs to its `max_temperature`. None without a maximum, or when the
/// maximum is not above the start.
fn heat_range(part: &Value) -> Option<HeatRange> {
    let start = part.get("default_temperature").and_then(Value::as_f64).unwrap_or(15.0);
    let max = part.get("max_temperature").and_then(Value::as_f64)?;
    (max > start).then_some(HeatRange { start, max })
}

/// A font colour, RGBA 0-1: a colour as `colour` reads it, or black for an empty table (`{}`), which is how the game's
/// styles give black. None for any other form.
fn font_colour(v: &Value) -> Option<[f32; 4]> {
    match v {
        Value::Object(o) if o.is_empty() => Some([0.0, 0.0, 0.0, 1.0]),
        _ => colour(v),
    }
}

/// A bar colour, RGBA 0-1, from `[r, g, b]` (or with `a`) or an object with any of `r`, `g`, `b` and `a`. A missing
/// r, g or b is 0 and a missing alpha is 1; when any value is over 1, all are of 255. None for any other form.
fn bar_colour(v: &Value) -> Option<[f32; 4]> {
    let raw: [Option<f64>; 4] = match v {
        Value::Array(a) => std::array::from_fn(|i| a.get(i).and_then(Value::as_f64)),
        Value::Object(o) => ["r", "g", "b", "a"].map(|k| o.get(k).and_then(Value::as_f64)),
        _ => return None,
    };
    let scale = if raw.iter().flatten().any(|c| *c > 1.0) { 255.0 } else { 1.0 };
    let channel = |i: usize, missing: f64| raw[i].map_or(missing, |c| c / scale) as f32;
    Some([channel(0, 0.0), channel(1, 0.0), channel(2, 0.0), channel(3, 1.0)])
}

impl BarStyle {
    /// A merged `progressbar_style`. Its colours are read as [`bar_colour`]; a style without a colour is white.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Self {
        Self {
            background: look(m.get("bar_background"), sheet),
            bar: look(m.get("bar"), sheet),
            colour: m.get("color").and_then(bar_colour).unwrap_or([1.0; 4]),
            filled_font_colour: m.get("filled_font_color").and_then(bar_colour).unwrap_or([0.0, 0.0, 0.0, 1.0]),
        }
    }
}

/// The pack names of a technology's `unit` ingredients: each `[name, count]`, or an object with a `name`. Other
/// entries are left out; no unit gives none.
fn technology_packs(proto: &Value) -> Vec<String> {
    let Some(list) = proto.get("unit").and_then(|u| u.get("ingredients")).and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|pack| match pack {
            Value::Array(a) => a.first()?.as_str().map(str::to_string),
            Value::Object(o) => o.get("name")?.as_str().map(str::to_string),
            _ => None,
        })
        .collect()
}

/// The sheet defaults of `gui-style.default`: the file a piece takes when it names none, and the scale
/// it takes when it gives none.
struct Sheet {
    tileset: Option<String>,
    scale: f32,
}

/// A piece from a layer (see [`Piece`]). None when the layer has no form it knows, or no file.
fn piece(v: &Value, sheet: &Sheet) -> Option<Piece> {
    let file: Arc<str> = v.get("filename").and_then(Value::as_str).or(sheet.tileset.as_deref())?.into();
    let position = uint_pair(v.get("position"));
    // A centre-only layer takes what it gives no tint or scale of its own from its `center`.
    let mut centre_only: Option<&Value> = None;
    let (x, y, corner, centre, size) = if let (Some(p), Some(c)) = (position, num(v, "corner_size")) {
        (p[0], p[1], c.max(0.0) as u32, rect(v.get("center")), None)
    } else if let (Some(p), Some(s)) = (position, v.get("size").and_then(dims)) {
        (p[0], p[1], num(v, "border").unwrap_or(0.0).max(0.0) as u32, None, Some(s))
    } else if position.is_none()
        && let Some(r) = rect(v.get("center"))
    {
        centre_only = v.get("center");
        (r[0], r[1], 0, Some(r), None)
    } else {
        return None;
    };
    let edge = |key: &str| num(v, key).unwrap_or(0.0) as f32;
    // The layer's opacity (a graphical set's, such as a frame's) multiplies the tint's alpha.
    let mut tint = tint_of(v, centre_only);
    tint[3] *= num(v, "opacity").unwrap_or(1.0) as f32;
    Some(Piece {
        file,
        x,
        y,
        corner,
        centre,
        size,
        scale: num(v, "scale").or(centre_only.and_then(|c| num(c, "scale"))).map_or(sheet.scale, |s| s as f32),
        tint,
        outer: v.get("draw_type").and_then(Value::as_str) == Some("outer"),
        inner: v.get("draw_type").and_then(Value::as_str) == Some("inner"),
        shift: [
            edge("top_outer_border_shift"),
            edge("right_outer_border_shift"),
            edge("bottom_outer_border_shift"),
            edge("left_outer_border_shift"),
        ],
        arrow: if centre_only.is_some() { arrow_of(v) } else { None },
    })
}

/// A layer's rectangle from its `position` and `size` (a square's size may be one number). None when either is missing.
fn sheet_rect(v: Option<&Value>) -> Option<[u32; 4]> {
    let v = v?;
    let p = uint_pair(v.get("position"))?;
    let s = dims(v.get("size")?)?;
    Some([p[0], p[1], s[0], s[1]])
}

/// The arrow form of a layer: a left end (`left_top`, `left`, `left_bottom`) and a point at the right (`right`), the
/// set of an arrow button. A layer with right corners is not one. None when it has no such parts.
fn arrow_of(v: &Value) -> Option<Arrow> {
    if v.get("right_top").is_some() || v.get("right_bottom").is_some() {
        return None;
    }
    Some(Arrow {
        left: [sheet_rect(v.get("left_top"))?, sheet_rect(v.get("left"))?, sheet_rect(v.get("left_bottom"))?],
        point: sheet_rect(v.get("right"))?,
    })
}

/// A frame's `border` table: its eight pieces by the game's names (the corners and the two lines). None when any of
/// them is missing.
fn border_of(v: Option<&Value>, sheet: &Sheet) -> Option<Border> {
    let v = v?;
    let part = |key: &str| v.get(key).and_then(|p| piece(p, sheet));
    Some(Border {
        top_left: part("top_left_coner")?,
        top_right: part("top_right_corner")?,
        bottom_left: part("bottom_left_corner")?,
        bottom_right: part("bottom_right_corner")?,
        horizontal: part("horizontal_line")?,
        vertical: part("vertical_line")?,
    })
}

/// A layer's tint: its own, multiplied with its `center`'s when it is centre-only (`centre`), else white. The
/// layer's own tint alone when the `center` gives none.
fn tint_of(layer: &Value, centre: Option<&Value>) -> [f32; 4] {
    let own = layer.get("tint").and_then(colour);
    let inner = centre.and_then(|c| c.get("tint")).and_then(colour);
    match (own, inner) {
        (Some(a), Some(b)) => [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]],
        (a, b) => a.or(b).unwrap_or([1.0; 4]),
    }
}

/// A look: `base`, `shadow` and `glow` when the value has any of them, else the value itself as `base`.
fn look(v: Option<&Value>, sheet: &Sheet) -> Look {
    let Some(v) = v else { return Look::default() };
    let part = |key: &str| v.get(key).and_then(|p| piece(p, sheet));
    if ["base", "shadow", "glow"].iter().any(|key| v.get(*key).is_some()) {
        Look { base: part("base"), shadow: part("shadow"), glow: part("glow"), border: None }
    } else {
        Look { base: piece(v, sheet), ..Look::default() }
    }
}

/// The two numbers of an `[x, y]` array, as sheet pixels (negative values are 0).
fn uint_pair(v: Option<&Value>) -> Option<[u32; 2]> {
    let a = v?.as_array()?;
    match a.as_slice() {
        [x, y] => Some([x.as_f64()?.max(0.0) as u32, y.as_f64()?.max(0.0) as u32]),
        _ => None,
    }
}

/// A `center` rectangle: its `position` and `size`, as `[x, y, w, h]`.
fn rect(v: Option<&Value>) -> Option<[u32; 4]> {
    let v = v?;
    let p = uint_pair(v.get("position"))?;
    let s = uint_pair(v.get("size"))?;
    Some([p[0], p[1], s[0], s[1]])
}

/// A square's `size`: one number, or two (`[w, h]`).
fn dims(v: &Value) -> Option<[u32; 2]> {
    match v {
        Value::Number(n) => {
            let s = n.as_f64()?.max(0.0) as u32;
            Some([s, s])
        }
        _ => uint_pair(Some(v)),
    }
}

/// The keys of a style's four side paddings: top, right, bottom and left.
const PADDING_SIDES: [&str; 4] = ["top_padding", "right_padding", "bottom_padding", "left_padding"];

/// A `padding` shorthand as the four sides: one number, or four in that order. None for anything else.
fn padding_sides(v: &Value) -> Option<[f64; 4]> {
    match v {
        Value::Number(n) => Some([n.as_f64()?; 4]),
        Value::Array(a) if a.len() == 4 => {
            let mut sides = [0.0; 4];
            for (slot, v) in sides.iter_mut().zip(a) {
                *slot = v.as_f64()?;
            }
            Some(sides)
        }
        _ => None,
    }
}

/// A `size` shorthand as `[width, height]`: one number, or two. None for anything else.
fn size_pair(v: &Value) -> Option<[f64; 2]> {
    match v {
        Value::Number(n) => Some([n.as_f64()?; 2]),
        Value::Array(a) if a.len() == 2 => Some([a[0].as_f64()?, a[1].as_f64()?]),
        _ => None,
    }
}

/// A style's own fields with its shorthands spelt out: `padding` into the four sides, and `size` into `width`,
/// `height`, `minimal_width` and `minimal_height`. A field the style gives itself beats a shorthand on the same
/// level. A shorthand that can't be read is kept, so the style reads as unreadable.
fn expand(obj: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(p) = obj.get("padding") {
        match padding_sides(p) {
            Some(sides) => {
                for (key, side) in PADDING_SIDES.iter().zip(sides) {
                    out.insert((*key).to_string(), json!(side));
                }
            }
            None => {
                out.insert("padding".to_string(), p.clone());
            }
        }
    }
    if let Some(s) = obj.get("size") {
        match size_pair(s) {
            Some([w, h]) => {
                for (key, v) in [("width", w), ("height", h), ("minimal_width", w), ("minimal_height", h)] {
                    out.insert(key.to_string(), json!(v));
                }
            }
            None => {
                out.insert("size".to_string(), s.clone());
            }
        }
    }
    for (key, value) in obj {
        if key != "padding" && key != "size" {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

/// A style's size in pixels, from its expanded `width` or `minimal_width` and `height` or `minimal_height`, else 0.
/// None when a `size` is left unexpanded (it was not a number or two numbers).
fn size_of(m: &Map<String, Value>) -> Option<[f32; 2]> {
    if m.contains_key("size") {
        return None;
    }
    let number = |a: &str, b: &str| m.get(a).or_else(|| m.get(b)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Some([number("width", "minimal_width"), number("height", "minimal_height")])
}

/// A style's padding, top, right, bottom and left, from its expanded side paddings (0 when unset). None when a
/// `padding` was left unexpanded, or a side is not a number.
fn padding_of(m: &Map<String, Value>) -> Option<[f32; 4]> {
    if m.contains_key("padding") {
        return None;
    }
    let mut out = [0.0; 4];
    for (slot, key) in out.iter_mut().zip(PADDING_SIDES) {
        if let Some(v) = m.get(key) {
            *slot = v.as_f64()? as f32;
        }
    }
    Some(out)
}

/// A style with its parent chain merged in, each level expanded first (see [`expand`]). The root's fields come
/// first, each overridden by the fields of the styles below it. A missing parent ends the chain; a loop is cut
/// where it closes. A style with no parent inherits the root of its type (`button` or `frame`).
fn merged(styles: &Map<String, Value>, name: &str) -> Map<String, Value> {
    let mut chain: Vec<Map<String, Value>> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut current: &str = name;
    while seen.insert(current) {
        let Some(obj) = styles.get(current).and_then(Value::as_object) else { break };
        chain.push(expand(obj));
        match obj.get("parent").and_then(Value::as_str) {
            Some(parent) => current = parent,
            None => {
                current = match obj.get("type").and_then(Value::as_str) {
                    Some("button_style") => "button",
                    Some("frame_style") => "frame",
                    Some("textbox_style") => "textbox",
                    Some("progressbar_style") => "progressbar",
                    Some("double_slider_style") => "double_slider",
                    Some("slider_style") => "slider",
                    _ => break,
                };
            }
        }
    }
    let mut out = Map::new();
    for obj in chain.iter().rev() {
        for (key, value) in obj {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

impl ButtonStyle {
    /// A merged `button_style`. None when a field it reads has the wrong type.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Option<Self> {
        let font = match m.get("font") {
            None => String::new(),
            Some(v) => v.as_str()?.to_string(),
        };
        Some(Self {
            size: size_of(m)?,
            font,
            normal: look(m.get("default_graphical_set"), sheet),
            hovered: look(m.get("hovered_graphical_set"), sheet),
            clicked: look(m.get("clicked_graphical_set"), sheet),
            disabled: look(m.get("disabled_graphical_set"), sheet),
            selected: look(m.get("selected_graphical_set"), sheet),
            pie: m.get("pie_progress_color").and_then(colour),
            font_colours: ButtonFontColours {
                normal: m.get("default_font_color").and_then(font_colour),
                hovered: m.get("hovered_font_color").and_then(font_colour),
                selected: m.get("selected_font_color").and_then(font_colour),
                disabled: m.get("disabled_font_color").and_then(font_colour),
            },
        })
    }
}

impl FrameStyle {
    /// A merged `frame_style`. None when a padding is not a number.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Option<Self> {
        // A frame whose graphical set draws nothing (no base, shadow or glow) is drawn with its border, when it has one.
        let mut look = look(m.get("graphical_set"), sheet);
        if look.base.is_none() && look.shadow.is_none() && look.glow.is_none() {
            look.border = border_of(m.get("border"), sheet);
        }
        Some(Self { padding: padding_of(m)?, look })
    }
}

impl FieldStyle {
    /// A merged `textbox_style`. None without a font.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Option<Self> {
        Some(Self {
            font: m.get("font")?.as_str()?.to_string(),
            width: m.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            default: look(m.get("default_background"), sheet),
            active: look(m.get("active_background"), sheet),
            disabled: look(m.get("disabled_background"), sheet),
            centred: m.get("horizontal_align").and_then(Value::as_str) == Some("center"),
            disabled_font: m.get("disabled_font_color").and_then(colour),
        })
    }
}

/// A font name and a colour from a label style's `font` and `font_color` (white and the default font when missing).
fn label_font(v: Option<&Value>) -> (String, [f32; 4]) {
    let font = v.and_then(|l| l.get("font")).and_then(Value::as_str).unwrap_or_default().to_string();
    let colour = v.and_then(|l| l.get("font_color")).and_then(colour).unwrap_or([1.0; 4]);
    (font, colour)
}

impl CheckStyle {
    /// A merged `checkbox`. None when its font is not a string.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Option<Self> {
        Some(Self {
            font: match m.get("font") {
                None => String::new(),
                Some(v) => v.as_str()?.to_string(),
            },
            normal: look(m.get("default_graphical_set"), sheet),
            hovered: look(m.get("hovered_graphical_set"), sheet),
            selected: look(m.get("selected_graphical_set"), sheet),
            selected_hovered: look(m.get("selected_hovered_graphical_set"), sheet),
            mark: look(m.get("checkmark"), sheet),
        })
    }
}

impl SwitchStyle {
    /// A merged `switch`. Its knob is the looks of the `button` it has.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Self {
        let button = m.get("button");
        let (active_font, active_colour) = label_font(m.get("active_label"));
        let (inactive_font, inactive_colour) = label_font(m.get("inactive_label"));
        Self {
            background: look(m.get("default_background"), sheet),
            hover_background: look(m.get("hover_background"), sheet),
            knob: look(button.and_then(|b| b.get("default_graphical_set")), sheet),
            knob_hovered: look(button.and_then(|b| b.get("hovered_graphical_set")), sheet),
            active_font,
            active_colour,
            inactive_font,
            inactive_colour,
        }
    }
}

/// The three parts of an empty bar's base (its left cap, middle and right cap), each read as a look of its own. The
/// middle one has the bar's shadow.
fn bar_ends(bar: Option<&Value>, sheet: &Sheet) -> [Look; 3] {
    let base = bar.and_then(|b| b.get("base"));
    let part = |key: &str| look(base.and_then(|b| b.get(key)), sheet);
    let mut middle = part("center");
    middle.shadow = look(bar.and_then(|b| b.get("shadow")), sheet).base;
    [part("left"), middle, part("right")]
}

impl SliderStyle {
    /// A merged `notched_slider`. Its knob is the looks of the `button` it has.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet) -> Self {
        let button = m.get("button");
        let knob = |key: &str| look(button.and_then(|b| b.get(key)), sheet);
        Self {
            full: look(m.get("full_bar"), sheet),
            full_disabled: look(m.get("full_bar_disabled"), sheet),
            empty: bar_ends(m.get("empty_bar"), sheet),
            empty_disabled: bar_ends(m.get("empty_bar_disabled"), sheet),
            notch: look(m.get("notch"), sheet),
            knob: knob("default_graphical_set"),
            knob_hovered: knob("hovered_graphical_set"),
            knob_disabled: knob("disabled_graphical_set"),
        }
    }
}

impl DoubleSliderStyle {
    /// A merged `double_slider` (with its `notched_double_slider` parent's fields). Its two handles are `button` and
    /// `high_button`, each a `button_style` with a parent (`left_slider_button`, `right_slider_button`): a graphical
    /// set the handle gives itself wins, else its parent's, read from `all`.
    fn from_merged(m: &Map<String, Value>, sheet: &Sheet, all: &Map<String, Value>) -> Self {
        let handle = |field: &str| {
            let inline = m.get(field);
            let parent = inline.and_then(|b| b.get("parent")).and_then(Value::as_str).map(|p| merged(all, p));
            let set =
                |name: &str| inline.and_then(|b| b.get(name)).or_else(|| parent.as_ref().and_then(|p| p.get(name)));
            Knob {
                normal: look(set("default_graphical_set"), sheet),
                hovered: look(set("hovered_graphical_set"), sheet),
                disabled: look(set("disabled_graphical_set"), sheet),
            }
        };
        Self {
            full: look(m.get("full_bar"), sheet),
            full_disabled: look(m.get("full_bar_disabled"), sheet),
            empty: bar_ends(m.get("empty_bar"), sheet),
            empty_disabled: bar_ends(m.get("empty_bar_disabled"), sheet),
            notch: look(m.get("notch"), sheet),
            low: handle("button"),
            high: handle("high_button"),
        }
    }
}

impl FontStyle {
    /// A `font` prototype. None without a `from`.
    fn from_prototype(proto: &Value) -> Option<Self> {
        Some(Self {
            from: proto.get("from")?.as_str()?.to_string(),
            size: num(proto, "size").unwrap_or(0.0) as f32,
            border: proto.get("border").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// An icon's layer from one `IconData`-like value (`icon`, `icon_size`, `scale`, `shift`, `tint`). Its `icon_size`
/// is 64 when it has none (an entry of `icons` never takes its prototype's). None without an `icon` file.
fn icon_layer(e: &Value) -> Option<Layer> {
    let file = e.get("icon")?.as_str()?;
    let size = num(e, "icon_size").unwrap_or(64.0).max(1.0) as u32;
    let shift = e.get("shift").and_then(Value::as_array).and_then(|a| match a.as_slice() {
        [x, y] => Some([x.as_f64()? as f32 / ICON_PIXELS, y.as_f64()? as f32 / ICON_PIXELS]),
        _ => None,
    });
    Some(Layer {
        rect: SpriteRect { file: file.into(), x: 0, y: 0, w: size, h: size },
        scale: num(e, "scale").map_or(ICON_PIXELS / size as f32, |s| s as f32),
        shift: shift.unwrap_or([0.0, 0.0]),
        kind: LayerKind::Normal,
        tint: e.get("tint").and_then(colour).unwrap_or([1.0; 4]),
        additive: false,
        runtime_tint: false,
        leaves: false,
        render_layer: None,
        anim: None,
        mirrored: false,
    })
}

/// A utility sprite's layer from its `filename`, its `width` and `height` (or a `size`: one number for a square, or
/// `[w, h]`), its `x` and `y` (0 when absent), `scale` (1 when absent) and `tint`. None for any other form. Drawn at
/// its own size: `w * scale` pixels at interface scale 1.
fn sprite_layer(e: &Value) -> Option<Layer> {
    let file = e.get("filename")?.as_str()?;
    let (w, h) = match (num(e, "width"), num(e, "height")) {
        (Some(w), Some(h)) => (w, h),
        _ => {
            let [w, h] = size_pair(e.get("size")?)?;
            (w, h)
        }
    };
    Some(Layer {
        rect: SpriteRect {
            file: file.into(),
            x: num(e, "x").unwrap_or(0.0).max(0.0) as u32,
            y: num(e, "y").unwrap_or(0.0).max(0.0) as u32,
            w: w.max(1.0) as u32,
            h: h.max(1.0) as u32,
        },
        scale: num(e, "scale").unwrap_or(1.0) as f32,
        shift: [0.0; 2],
        kind: LayerKind::Normal,
        tint: e.get("tint").and_then(colour).unwrap_or([1.0; 4]),
        additive: false,
        runtime_tint: false,
        leaves: false,
        render_layer: None,
        anim: None,
        mirrored: false,
    })
}

/// The layers of an item's icon: one per `icons` entry, else its `icon`. None when neither gives a layer
/// (`pictures` are not used).
pub(crate) fn icon_layers(proto: &Value) -> Option<Vec<Layer>> {
    if let Some(icons) = proto.get("icons").and_then(Value::as_array) {
        let layers: Vec<Layer> = icons.iter().filter_map(icon_layer).collect();
        return (!layers.is_empty()).then_some(layers);
    }
    // The prototype's own `icon` takes the prototype's `icon_size`, which is its own field.
    icon_layer(proto).map(|layer| vec![layer])
}

/// A recipe's results as `(type, name)`: its `results`, else its `result`, which is an item. Entries without a name
/// are left out; a missing type is an item.
fn results_of(proto: &Value) -> Vec<(String, String)> {
    if let Some(list) = proto.get("results").and_then(Value::as_array) {
        return list
            .iter()
            .filter_map(|r| {
                let name = r.get("name")?.as_str()?;
                let kind = r.get("type").and_then(Value::as_str).unwrap_or("item");
                Some((kind.to_string(), name.to_string()))
            })
            .collect();
    }
    proto.get("result").and_then(Value::as_str).map(|n| vec![("item".to_string(), n.to_string())]).unwrap_or_default()
}

/// The icon of the prototype `name` of type `kind` in the dump. An `item` is looked up in `items` (the icons of
/// every prototype with a stack size, whatever its type: a locomotive is an `item-with-entity-data`). Any other
/// kind (a fluid) is read from the dump. None when it has no readable icon.
fn prototype_icon(dump: &Value, items: &HashMap<String, Vec<Layer>>, kind: &str, name: &str) -> Option<Vec<Layer>> {
    if kind == "item" {
        return items.get(name).cloned();
    }
    icon_layers(dump.get(kind)?.get(name)?)
}

/// A recipe's icon: its own, else its `main_product`'s (the type from its result, else an item or a fluid), else
/// its first result's. None when none of them has a readable icon.
fn recipe_icon(dump: &Value, items: &HashMap<String, Vec<Layer>>, proto: &Value) -> Option<Vec<Layer>> {
    if let Some(layers) = icon_layers(proto) {
        return Some(layers);
    }
    let results = results_of(proto);
    match proto.get("main_product").and_then(Value::as_str).filter(|m| !m.is_empty()) {
        Some(main) => {
            let kinds: Vec<&str> = match results.iter().find(|(_, name)| name == main) {
                Some((kind, _)) => vec![kind.as_str()],
                None => vec!["item", "fluid"],
            };
            kinds.into_iter().find_map(|kind| prototype_icon(dump, items, kind, main))
        }
        None => {
            let (kind, name) = results.first()?;
            prototype_icon(dump, items, kind, name)
        }
    }
}

/// An item's place in the item lists, or None when a player can't choose it: it is hidden, a parameter, only in the
/// cursor, or its subgroup or group is not in the dump. A missing subgroup is `other`, and a missing order is "".
pub(crate) fn item_place(name: &str, proto: &Value, dump: &Value) -> Option<ItemPlace> {
    let flag = |key: &str| proto.get(key).and_then(Value::as_bool) == Some(true);
    let cursor_only = proto
        .get("flags")
        .and_then(Value::as_array)
        .is_some_and(|flags| flags.iter().any(|f| f.as_str() == Some("only-in-cursor")));
    if flag("hidden") || flag("parameter") || cursor_only {
        return None;
    }
    let subgroup = proto.get("subgroup").and_then(Value::as_str).unwrap_or("other");
    place_in(name, subgroup, proto, dump)
}

/// A fluid's place in the lists, or None when it is hidden or a parameter. A missing subgroup is `fluid`.
fn fluid_place(name: &str, proto: &Value, dump: &Value) -> Option<ItemPlace> {
    signal_place(name, proto, dump, "fluid")
}

/// A virtual signal's place in the signals, or None when it is hidden or a parameter (as for [`fluid_place`]). A
/// missing subgroup is `virtual-signal`.
fn virtual_place(name: &str, proto: &Value, dump: &Value) -> Option<ItemPlace> {
    signal_place(name, proto, dump, "virtual-signal")
}

/// The place of a fluid or a virtual signal, or None when it is hidden or a parameter. Its subgroup is
/// `default_subgroup` when it has none.
fn signal_place(name: &str, proto: &Value, dump: &Value, default_subgroup: &str) -> Option<ItemPlace> {
    let flag = |key: &str| proto.get(key).and_then(Value::as_bool) == Some(true);
    if flag("hidden") || flag("parameter") {
        return None;
    }
    let subgroup = proto.get("subgroup").and_then(Value::as_str).unwrap_or(default_subgroup);
    place_in(name, subgroup, proto, dump)
}

/// The key of a signal in [`GuiDb::signals`] and [`GuiDb::signal_icons`]: its kind (`item`, `fluid` or `virtual`) and
/// its name. The kind is in the key because an item and a fluid may share a name.
pub fn signal_key(kind: &str, name: &str) -> String {
    format!("{kind}/{name}")
}

/// Splits a signal's key (see [`signal_key`]) at its first `/`: its kind and its name. None when there is no `/`.
pub fn signal_parts(key: &str) -> Option<(&str, &str)> {
    key.split_once('/')
}

/// The place of `name` (its prototype `proto`) in `subgroup`, with the subgroup's and its group's orders. None when the
/// subgroup or its group is not in the dump.
pub(crate) fn place_in(name: &str, subgroup: &str, proto: &Value, dump: &Value) -> Option<ItemPlace> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let sub = dump.get("item-subgroup")?.get(subgroup)?;
    let group = text(sub, "group");
    let group_proto = dump.get("item-group")?.get(&group)?;
    Some(ItemPlace {
        name: name.to_string(),
        group_order: text(group_proto, "order"),
        group,
        subgroup: subgroup.to_string(),
        subgroup_order: text(sub, "order"),
        order: text(proto, "order"),
    })
}

/// The entity types that are military targets when their prototype has no `is_military_target` of its own.
const TARGET_TYPES: [&str; 15] = [
    "ammo-turret",
    "electric-turret",
    "fluid-turret",
    "artillery-turret",
    "turret",
    "unit",
    "unit-spawner",
    "character",
    "car",
    "spider-vehicle",
    "combat-robot",
    "construction-robot",
    "logistic-robot",
    "land-mine",
    "simple-entity-with-force",
];

/// The train cars, which a turret always lists as targets.
const CAR_TYPES: [&str; 4] = ["locomotive", "cargo-wagon", "fluid-wagon", "artillery-wagon"];

/// Whether an entity of `proto_type` (its prototype `proto`) is a military target: its own `is_military_target` when it
/// has one, else by its type. Train cars always are.
fn is_military_target(proto_type: &str, proto: &Value) -> bool {
    if CAR_TYPES.contains(&proto_type) {
        return true;
    }
    match proto.get("is_military_target").and_then(Value::as_bool) {
        Some(flag) => flag,
        None => TARGET_TYPES.contains(&proto_type),
    }
}

/// The item that places each entity, by the entity's name: the first item by name whose `place_result` it is.
pub(crate) fn placing_items(dump: &Value) -> HashMap<String, &Value> {
    let mut placed: HashMap<String, (&str, &Value)> = HashMap::new();
    for (item, proto) in
        dump.as_object().into_iter().flat_map(|types| types.values()).flat_map(|protos| {
            protos.as_object().into_iter().flatten().filter(|(_, p)| p.get("place_result").is_some())
        })
    {
        let Some(target) = proto.get("place_result").and_then(Value::as_str) else { continue };
        let earlier = placed.get(target).is_some_and(|(name, _)| *name <= item.as_str());
        if !earlier {
            placed.insert(target.to_string(), (item.as_str(), proto));
        }
    }
    placed.into_iter().map(|(entity, (_, proto))| (entity, proto)).collect()
}

/// A turret target's place in the picker's lists, or None when it is hidden or a parameter. Its subgroup is its own,
/// else that of the item that places it, else `other`. Its order is its own, else `z-` and the placing item's order,
/// else empty. Its group and orders come from its subgroup, as an item's do.
pub(crate) fn target_place(name: &str, proto: &Value, dump: &Value, placed_by: Option<&Value>) -> Option<ItemPlace> {
    let flag = |key: &str| {
        proto.get(key).and_then(Value::as_bool) == Some(true)
            || proto.get("flags").and_then(Value::as_array).is_some_and(|f| f.iter().any(|x| x.as_str() == Some(key)))
    };
    if flag("hidden") || flag("parameter") {
        return None;
    }
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let subgroup = match proto.get("subgroup").and_then(Value::as_str) {
        Some(sub) => sub.to_string(),
        None => placed_by.and_then(|i| i.get("subgroup")).and_then(Value::as_str).unwrap_or("other").to_string(),
    };
    let sub = dump.get("item-subgroup")?.get(&subgroup)?;
    let group = text(sub, "group");
    let group_proto = dump.get("item-group")?.get(&group)?;
    let order = match proto.get("order").and_then(Value::as_str) {
        Some(order) => order.to_string(),
        None => placed_by.map_or(String::new(), |i| format!("z-{}", text(i, "order"))),
    };
    Some(ItemPlace {
        name: name.to_string(),
        group_order: text(group_proto, "order"),
        group,
        subgroup,
        subgroup_order: text(sub, "order"),
        order,
    })
}

/// The prototype types whose items show no count in a slot or at the cursor: the blueprints, the book and the
/// deconstruction and upgrade planners.
const UNCOUNTED_TYPES: [&str; 4] = ["blueprint", "blueprint-book", "deconstruction-item", "upgrade-item"];

impl GuiDb {
    /// The interface's styles, fonts and icons from the dump. Styles or icons that can't be read are left out,
    /// and each kind is logged once.
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let styles = dump.get("gui-style").and_then(|g| g.get("default")).and_then(Value::as_object);
        let sheet = Sheet {
            tileset: styles.and_then(|s| s.get("default_tileset")).and_then(Value::as_str).map(String::from),
            scale: styles.and_then(|s| s.get("default_sprite_scale")).and_then(Value::as_f64).unwrap_or(1.0) as f32,
        };
        let empty = Map::new();
        let all = styles.unwrap_or(&empty);
        let mut left_out: Vec<String> = Vec::new();
        for (name, v) in all.iter() {
            let kind = v.get("type").and_then(Value::as_str);
            if !matches!(kind, Some("button_style" | "tab_style" | "frame_style" | "textbox_style")) {
                continue;
            }
            let m = merged(all, name);
            if kind == Some("textbox_style") {
                match FieldStyle::from_merged(&m, &sheet) {
                    Some(f) => {
                        db.fields.insert(name.clone(), f);
                    }
                    None => left_out.push(name.clone()),
                }
            // A tab style reads as a button: its size is its height and minimal width (it has no `size`).
            } else if matches!(kind, Some("button_style" | "tab_style")) {
                match ButtonStyle::from_merged(&m, &sheet) {
                    Some(b) => {
                        db.buttons.insert(name.clone(), b);
                    }
                    None => left_out.push(name.clone()),
                }
            } else {
                match FrameStyle::from_merged(&m, &sheet) {
                    Some(f) => {
                        db.frames.insert(name.clone(), f);
                    }
                    None => left_out.push(name.clone()),
                }
            }
        }
        if !left_out.is_empty() {
            left_out.sort();
            log::warn!("gui: {} styles left out: {}", left_out.len(), left_out.join(", "));
        }
        for (name, proto) in dump.get("font").and_then(Value::as_object).into_iter().flatten() {
            if let Some(f) = FontStyle::from_prototype(proto) {
                db.fonts.insert(name.clone(), f);
            }
        }
        for (name, e) in
            dump.get("utility-sprites").and_then(|u| u.get("default")).and_then(Value::as_object).into_iter().flatten()
        {
            if let Some(layer) = sprite_layer(e) {
                db.sprites.insert(name.clone(), layer);
            }
        }
        for name in dump.get("module").and_then(Value::as_object).into_iter().flat_map(|m| m.keys()) {
            db.modules.insert(name.clone());
        }
        for kind in UNCOUNTED_TYPES {
            for name in dump.get(kind).and_then(Value::as_object).into_iter().flat_map(|m| m.keys()) {
                db.uncounted.insert(name.clone());
            }
        }
        let mut no_icon = 0;
        for protos in dump.as_object().into_iter().flat_map(|types| types.values()) {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                let Some(stack) = proto.get("stack_size").and_then(Value::as_u64) else { continue };
                db.stack_sizes.insert(name.clone(), stack as u32);
                if let Some(place) = item_place(name, proto, dump) {
                    db.items.push(place);
                }
                match icon_layers(proto) {
                    Some(layers) => {
                        db.signal_icons.insert(signal_key("item", name), layers.clone());
                        db.icons.insert(name.clone(), layers);
                    }
                    None => no_icon += 1,
                }
            }
        }
        if no_icon > 0 {
            log::warn!("gui: {no_icon} items left out: no readable icon");
        }
        let placed = placing_items(dump);
        for protos in dump.as_object().into_iter().flat_map(|types| types.values()) {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                let Some(kind) = proto.get("type").and_then(Value::as_str) else { continue };
                if !is_military_target(kind, proto) {
                    continue;
                }
                let Some(layers) = icon_layers(proto) else { continue };
                if let Some(place) = target_place(name, proto, dump, placed.get(name).copied()) {
                    db.targets.push(place);
                    db.target_icons.insert(name.clone(), layers);
                }
            }
        }
        let (mut no_group, mut no_recipe) = (0, 0);
        for (name, proto) in dump.get("item-group").and_then(Value::as_object).into_iter().flatten() {
            match icon_layers(proto) {
                Some(layers) => {
                    db.group_icons.insert(name.clone(), layers);
                }
                None => no_group += 1,
            }
        }
        for (name, proto) in dump.get("recipe").and_then(Value::as_object).into_iter().flatten() {
            match recipe_icon(dump, &db.icons, proto) {
                Some(layers) => {
                    db.recipe_icons.insert(name.clone(), layers);
                }
                None => no_recipe += 1,
            }
        }
        for (name, proto) in dump.get("fluid").and_then(Value::as_object).into_iter().flatten() {
            if let Some(layers) = icon_layers(proto) {
                db.signal_icons.insert(signal_key("fluid", name), layers.clone());
                db.fluid_icons.insert(name.clone(), layers);
            }
            if let Some([r, g, b, _]) = proto.get("base_color").and_then(crate::building::colour) {
                db.fluid_colours.insert(name.clone(), [r, g, b]);
            }
            if let Some(place) = fluid_place(name, proto, dump) {
                db.fluids.push(place);
            }
        }
        let mut virtuals = Vec::new();
        for (name, proto) in dump.get("virtual-signal").and_then(Value::as_object).into_iter().flatten() {
            if let Some(layers) = icon_layers(proto) {
                db.signal_icons.insert(signal_key("virtual", name), layers);
            }
            if let Some(place) = virtual_place(name, proto, dump) {
                virtuals.push(place);
            }
        }
        let keyed = |kind: &str, places: &[ItemPlace]| -> Vec<ItemPlace> {
            places.iter().map(|p| ItemPlace { name: signal_key(kind, &p.name), ..p.clone() }).collect()
        };
        db.signals = keyed("item", &db.items);
        db.signals.extend(keyed("fluid", &db.fluids));
        db.signals.extend(keyed("virtual", &virtuals));
        for (name, proto) in dump.get("resource").and_then(Value::as_object).into_iter().flatten() {
            if let Some(layers) = icon_layers(proto) {
                db.resource_icons.insert(name.clone(), layers);
            }
        }
        for protos in dump.as_object().into_iter().flat_map(|types| types.values()) {
            for (name, proto) in protos.as_object().into_iter().flatten() {
                if let Some(equipment) = proto.get("place_as_equipment_result").and_then(proto_name) {
                    db.equips.insert(name.clone(), equipment);
                }
            }
        }
        let constants = dump.get("utility-constants").and_then(|u| u.get("default"));
        let constant = |k: &str| constants.and_then(|c| c.get(k)).and_then(colour);
        db.equipment_style = EquipmentStyle {
            background: constant("equipment_default_background_color"),
            grabbed: constant("equipment_default_grabbed_background_color"),
            disabled_tint: constant("equipment_disabled_tint"),
            disabled_background_tint: constant("equipment_disabled_background_tint").map(|c| [c[0], c[1], c[2]]),
        };
        db.chart_player_radius = constants
            .and_then(|c| c.get("chart"))
            .and_then(|c| c.get("chart_player_circle_size"))
            .and_then(Value::as_f64);
        db.chart_tag_tiles =
            constants.and_then(|c| c.get("chart")).and_then(|c| c.get("custom_tag_scale")).and_then(Value::as_f64);
        for (kind, protos) in dump.as_object().into_iter().flatten() {
            if !kind.ends_with("-equipment") {
                continue;
            }
            for (name, proto) in protos.as_object().into_iter().flatten() {
                if let Some(look) = equipment_look(kind, name, proto, &db.equips, &db.equipment_style) {
                    db.equipment.insert(name.clone(), look);
                }
            }
        }
        for (name, proto) in dump.get("technology").and_then(Value::as_object).into_iter().flatten() {
            let icon = icon_layers(proto).unwrap_or_default();
            db.technologies.insert(name.clone(), Technology { icon, packs: technology_packs(proto) });
        }
        for (name, proto) in dump.get("quality").and_then(Value::as_object).into_iter().flatten() {
            db.qualities.insert(name.clone(), quality_of(proto));
        }
        for (name, proto) in dump.get("reactor").and_then(Value::as_object).into_iter().flatten() {
            if let Some(range) = proto.get("heat_buffer").and_then(heat_range) {
                db.heat.insert(name.clone(), range);
            }
        }
        for (name, proto) in dump.get("boiler").and_then(Value::as_object).into_iter().flatten() {
            let source = proto.get("energy_source").filter(|s| s.get("type").and_then(Value::as_str) == Some("heat"));
            if let Some(range) = source.and_then(heat_range) {
                db.heat.insert(name.clone(), range);
            }
        }
        // The checkbox, switch and slider styles, each merged with its parents when it has any.
        let named = |name: &str| all.get(name).map(|_| merged(all, name));
        db.checkbox = named("checkbox").and_then(|m| CheckStyle::from_merged(&m, &sheet));
        db.radio = named("radiobutton").and_then(|m| CheckStyle::from_merged(&m, &sheet));
        db.switch = named("switch").map(|m| SwitchStyle::from_merged(&m, &sheet));
        db.slider = named("notched_slider").map(|m| SliderStyle::from_merged(&m, &sheet));
        db.double_slider = named("notched_double_slider").map(|m| DoubleSliderStyle::from_merged(&m, &sheet, all));
        db.empty_fuel = dump
            .get("burner-usage")
            .and_then(|b| b.get("fuel"))
            .and_then(|f| f.get("empty_slot_sprite"))
            .and_then(sprite_layer);
        db.any_quality = db.sprites.get("any_quality").cloned().into_iter().collect();
        db.dropdown_arrow = named("dropdown").and_then(|m| m.get("icon").and_then(sprite_layer));
        let bar_names = all
            .iter()
            .filter(|(_, v)| v.get("type").and_then(Value::as_str) == Some("progressbar_style"))
            .map(|(name, _)| name);
        for name in bar_names {
            db.bars.insert(name.clone(), BarStyle::from_merged(&merged(all, name), &sheet));
        }
        db.planners = PlannerDb::from_dump(dump);
        db.shortcuts = crate::shortcuts::from_dump(dump);
        if no_group > 0 {
            log::warn!("gui: {no_group} item groups left out: no readable icon");
        }
        if no_recipe > 0 {
            log::warn!("gui: {no_recipe} recipes left out: no readable icon");
        }
        db
    }
}

/// The files of the font `from` (its name in the game's `info.json`) for `language`, in the install, in order: a
/// character is drawn from the first that has it. The language's own list is taken when its `info.json` has the
/// font (see [`font_list`]). A file that can't be found is left out. An `Err` when no file is left or `en`'s
/// `info.json` can't be read.
pub fn font_files(install: &Install, language: &str, from: &str) -> Result<Vec<PathBuf>> {
    let path = install.resolve("__core__/locale/en/info.json")?;
    let en = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let own = install
        .resolve(&format!("__core__/locale/{language}/info.json"))
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok());
    let names = font_list(own.as_deref(), &en, from)?;
    let files: Vec<PathBuf> = names
        .iter()
        .filter_map(|name| install.resolve(name).map_err(|e| log::warn!("font file left out: {e:#}")).ok())
        .collect();
    ensure!(!files.is_empty(), "no font file for \"{from}\"");
    Ok(files)
}

/// The font file names (`__core__/...`) of `from`: from the language's `info.json` text when it has that font, else
/// from `en`'s text. Most languages' files have no `font` part at all, so `en`'s is the usual one.
pub fn font_list(language_info: Option<&str>, en_info: &str, from: &str) -> Result<Vec<String>> {
    language_info.and_then(|text| fonts_from_info(text, from).ok()).map_or_else(|| fonts_from_info(en_info, from), Ok)
}

/// A quality prototype's look (see [`Quality`]). The colour is the dump's `color`; a missing level is 0 and a missing
/// `draw_sprite_by_default` is true.
fn quality_of(proto: &Value) -> Quality {
    Quality {
        icon: icon_layers(proto).unwrap_or_default(),
        colour: crate::graphics::colour(proto.get("color")),
        level: proto.get("level").and_then(Value::as_u64).unwrap_or(0) as u32,
        order: proto.get("order").and_then(Value::as_str).unwrap_or_default().to_string(),
        draws_mark: proto.get("draw_sprite_by_default").and_then(Value::as_bool).unwrap_or(true),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_style_without_a_parent_inherits_the_slider_root_and_an_inner_shadow_and_centred_text_are_read() {
        let all = json!({
            "slider": {"type": "slider_style", "font": "x"},
            "notched": {"type": "slider_style", "draw_notches": true},
            "short_number_textfield": {"type": "textbox_style", "font": "default"},
            "slider_value_textfield": {
                "type": "textbox_style", "parent": "short_number_textfield",
                "horizontal_align": "center", "disabled_font_color": [0.5, 0.5, 0.5]
            }
        });
        let all = all.as_object().expect("an object");
        assert_eq!(merged(all, "notched").get("font").and_then(Value::as_str), Some("x"), "the slider root's font");
        let field = FieldStyle::from_merged(&merged(all, "slider_value_textfield"), &sheet()).expect("the field");
        assert!(field.centred, "centred by its own align");
        assert!(near(field.disabled_font.expect("its disabled colour"), [0.5, 0.5, 0.5, 1.0]));
        let s = sheet();
        let l = look(
            Some(&json!({
                "base": {"position": [0, 0], "corner_size": 4},
                "shadow": {"position": [8, 8], "corner_size": 4, "draw_type": "inner"}
            })),
            &s,
        );
        assert!(l.shadow.as_ref().is_some_and(|p| p.inner), "an inner shadow");
        assert!(l.base.as_ref().is_some_and(|p| !p.inner), "the base is not");
    }

    fn sheet() -> Sheet {
        Sheet { tileset: Some("__core__/gui.png".into()), scale: 0.5 }
    }

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    fn styles(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn a_corner_piece_has_a_position_and_a_corner_size() {
        let p = piece(&json!({"position": [312, 744], "corner_size": 8}), &sheet()).unwrap();
        assert_eq!(&*p.file, "__core__/gui.png");
        assert_eq!((p.x, p.y, p.corner), (312, 744, 8));
        assert_eq!((p.centre, p.size), (None, None));
        assert_eq!(p.scale, 0.5, "the sheet's scale");
        assert_eq!(p.tint, [1.0; 4]);
        assert!(!p.outer);
        assert_eq!(p.shift, [0.0; 4]);
    }

    #[test]
    fn a_square_piece_has_a_size_and_its_border_as_the_corner() {
        let v = json!({
            "border": 4, "position": [0, 736], "size": 80, "draw_type": "outer",
            "top_outer_border_shift": 4, "bottom_outer_border_shift": -4, "scale": 1, "filename": "other.png"
        });
        let p = piece(&v, &sheet()).unwrap();
        assert_eq!((p.x, p.y, p.corner), (0, 736, 4));
        assert_eq!(p.size, Some([80, 80]));
        assert_eq!(&*p.file, "other.png", "its own file over the sheet's");
        assert_eq!(p.scale, 1.0, "its own scale over the sheet's");
        assert!(p.outer);
        assert_eq!(p.shift, [4.0, 0.0, -4.0, 0.0], "top, right, bottom, left");
    }

    #[test]
    fn a_centre_only_layer_is_one_stretched_piece() {
        let p = piece(&json!({"center": {"position": [42, 8], "size": [1, 1]}}), &sheet()).unwrap();
        assert_eq!((p.x, p.y, p.corner), (42, 8, 0));
        assert_eq!(p.centre, Some([42, 8, 1, 1]));
        assert_eq!(p.size, None);
    }

    #[test]
    fn a_base_given_part_by_part_is_its_centre_only() {
        // The tab styles give their base as nine parts; only the centre is read, as one stretched piece.
        let base = json!({
            "left_top": {"position": [0, 17], "size": [8, 8]},
            "left": {"position": [0, 25], "size": [8, 1]},
            "center": {"position": [8, 25], "size": [1, 1]},
            "right_bottom": {"position": [9, 25], "size": [8, 8]}
        });
        let p = piece(&base, &sheet()).unwrap();
        assert_eq!((p.x, p.y, p.corner, p.size), (8, 25, 0, None));
        assert_eq!(p.centre, Some([8, 25, 1, 1]));
    }

    #[test]
    fn a_tab_style_is_a_button_with_its_height_and_its_selected_look() {
        let dump = json!({
            "gui-style": {"default": {
                "default_tileset": "__core__/gui.png",
                "tab": {"type": "tab_style", "height": 72, "minimal_width": 71, "left_padding": 3,
                    "default_graphical_set": {"base": {"position": [0, 0], "corner_size": 8}},
                    "selected_graphical_set": {"base": {"center": {"position": [76, 8], "size": [1, 1]}}}}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let tab = &db.buttons["tab"];
        assert_eq!(tab.size, [71.0, 72.0], "no size: its minimal width and its height");
        let selected = tab.selected.base.as_ref().expect("the selected base");
        assert_eq!((selected.x, selected.y, selected.corner), (76, 8, 0), "a centre-only piece");
        assert!(tab.normal.base.is_some());
    }

    #[test]
    fn a_layer_of_no_known_form_is_none() {
        assert!(piece(&json!({"filename": "a.png"}), &sheet()).is_none(), "no position, size or center");
        assert!(piece(&json!({"position": [1, 2]}), &sheet()).is_none(), "a position alone");
        let no_file = Sheet { tileset: None, scale: 0.5 };
        assert!(piece(&json!({"position": [1, 2], "corner_size": 2}), &no_file).is_none(), "no file at all");
    }

    #[test]
    fn a_language_without_the_font_takes_english_s_files() {
        let en = r#"{"font": {"default": ["__core__/fonts/En.ttf"], "default-bold": ["__core__/fonts/EnBold.ttf"]}}"#;
        let no_font = r#"{"completed": true}"#;
        assert_eq!(font_list(Some(no_font), en, "default").unwrap(), ["__core__/fonts/En.ttf"]);
        assert_eq!(font_list(None, en, "default-bold").unwrap(), ["__core__/fonts/EnBold.ttf"]);
        let other = r#"{"font": {"default": ["__core__/fonts/Xx.ttf", "__core__/fonts/Yy.ttf"]}}"#;
        assert_eq!(
            font_list(Some(other), en, "default").unwrap(),
            ["__core__/fonts/Xx.ttf", "__core__/fonts/Yy.ttf"],
            "the language's own list"
        );
        assert_eq!(font_list(Some(other), en, "default-bold").unwrap(), ["__core__/fonts/EnBold.ttf"]);
        let empty = r#"{"font": {"default": []}}"#;
        assert_eq!(font_list(Some(empty), en, "default").unwrap(), ["__core__/fonts/En.ttf"]);
        assert!(font_list(None, en, "missing").is_err());
        assert!(font_list(Some("not json"), "not json", "default").is_err());
    }

    #[test]
    fn a_tint_is_read_in_either_scale() {
        let p = piece(&json!({"position": [0, 0], "corner_size": 1, "tint": [15, 7, 3, 100]}), &sheet()).unwrap();
        assert!(near(p.tint, [15.0 / 255.0, 7.0 / 255.0, 3.0 / 255.0, 100.0 / 255.0]));
    }

    #[test]
    fn a_look_is_its_three_parts_or_a_layer_given_as_base() {
        let parts = look(
            Some(
                &json!({"base": {"position": [0, 0], "corner_size": 1}, "glow": {"center": {"position": [1, 1], "size": [1, 1]}}}),
            ),
            &sheet(),
        );
        assert!(parts.base.is_some() && parts.glow.is_some() && parts.shadow.is_none());
        let direct = look(Some(&json!({"position": [0, 0], "corner_size": 1})), &sheet());
        assert_eq!(direct.base, piece(&json!({"position": [0, 0], "corner_size": 1}), &sheet()));
        assert_eq!(look(None, &sheet()).base, None);
    }

    #[test]
    fn a_style_takes_its_parents_fields_and_its_own_over_them() {
        let s = styles(json!({
            "a": {"type": "button_style", "size": 40, "font": "x"},
            "b": {"parent": "a", "size": 20},
            "c": {"parent": "b", "font": "y"}
        }));
        let m = merged(&s, "c");
        assert_eq!(size_of(&m), Some([20.0, 20.0]), "the middle parent's size");
        assert_eq!(m.get("font"), Some(&json!("y")), "its own font");
        assert_eq!(m.get("type"), Some(&json!("button_style")), "the root's type");
    }

    #[test]
    fn a_loop_or_a_missing_parent_ends_the_chain() {
        let s = styles(json!({
            "l1": {"parent": "l2", "size": 1},
            "l2": {"parent": "l1", "font": "f"},
            "g": {"parent": "ghost", "size": 8}
        }));
        let looped = merged(&s, "l1");
        assert_eq!(size_of(&looped), Some([1.0, 1.0]));
        assert_eq!(looped.get("font"), Some(&json!("f")));
        assert_eq!(size_of(&merged(&s, "g")), Some([8.0, 8.0]), "what there is");
        assert!(merged(&s, "nothing").is_empty());
    }

    #[test]
    fn a_button_takes_its_size_or_its_width_and_height() {
        let sized = expand(&styles(json!({"size": 40})));
        assert_eq!(size_of(&sized), Some([40.0, 40.0]));
        let pair = expand(&styles(json!({"size": [30, 20]})));
        assert_eq!(size_of(&pair), Some([30.0, 20.0]));
        let minimal = expand(&styles(json!({"minimal_width": 468, "height": 12})));
        assert_eq!(size_of(&minimal), Some([468.0, 12.0]));
        assert_eq!(size_of(&expand(&styles(json!({})))), Some([0.0, 0.0]));
        assert_eq!(size_of(&expand(&styles(json!({"size": "big"})))), None, "not a size: left out");
    }

    #[test]
    fn a_frame_pads_all_round_then_each_side_over_it() {
        let padded = |v: Value| padding_of(&expand(&styles(v)));
        assert_eq!(padded(json!({"padding": 2, "top_padding": 4})), Some([4.0, 2.0, 2.0, 2.0]));
        assert_eq!(padded(json!({"padding": [1, 2, 3, 4]})), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(padded(json!({})), Some([0.0; 4]));
        assert_eq!(padded(json!({"padding": "x"})), None);
    }

    #[test]
    fn shorthands_are_spelt_out_at_each_level_before_merging() {
        // A child's padding beats its parent's side; a side of the child's own beats its own padding.
        let s = styles(json!({
            "p": {"padding": 2},
            "c": {"parent": "p", "padding": 5},
            "t": {"top_padding": 9},
            "u": {"parent": "t", "padding": 5},
            "o": {"padding": 5, "top_padding": 1},
            "w": {"width": 100},
            "z": {"parent": "w", "size": 40}
        }));
        assert_eq!(padding_of(&merged(&s, "c")), Some([5.0; 4]));
        assert_eq!(padding_of(&merged(&s, "u")), Some([5.0; 4]), "the child's padding beats the parent's top");
        assert_eq!(padding_of(&merged(&s, "o")), Some([1.0, 5.0, 5.0, 5.0]));
        assert_eq!(size_of(&merged(&s, "z")), Some([40.0, 40.0]), "a child's size beats the parent's width");
        assert!(!merged(&s, "z").contains_key("size"), "the shorthand is gone once spelt out");
    }

    #[test]
    fn a_style_without_a_parent_inherits_the_root_of_its_type() {
        let s = styles(json!({
            "button": {"type": "button_style", "size": 40, "font": "root-font"},
            "x": {"type": "button_style"},
            "frame": {"type": "frame_style", "padding": 4, "graphical_set": {"base": {"position": [0, 0], "corner_size": 8}}},
            "q": {"type": "frame_style", "padding": 0},
            "r": {"type": "frame_style", "parent": "q"}
        }));
        let x = merged(&s, "x");
        assert_eq!(x.get("font"), Some(&json!("root-font")), "the button root's font");
        assert_eq!(size_of(&x), Some([40.0, 40.0]));
        assert_eq!(padding_of(&merged(&s, "q")), Some([0.0; 4]), "its own padding beats the root's");
        assert_eq!(merged(&s, "q").get("graphical_set"), s["frame"].get("graphical_set"));
        assert_eq!(padding_of(&merged(&s, "r")), Some([0.0; 4]), "a parent's padding, not the root's");
        assert_eq!(merged(&s, "button").get("font"), Some(&json!("root-font")), "a root has no root above it");
    }

    #[test]
    fn a_centre_only_piece_takes_its_centre_s_tint_and_scale_when_it_gives_none() {
        let centre = json!({"position": [1, 2], "size": [1, 1], "tint": [0.5, 0.5, 0.5, 1], "scale": 0.25});
        let both = piece(&json!({"center": centre, "tint": [1, 0, 0, 1], "scale": 1}), &sheet()).unwrap();
        assert!(near(both.tint, [0.5, 0.0, 0.0, 1.0]), "the tints multiply");
        assert_eq!(both.scale, 1.0, "the layer's scale wins");
        let own_centre_only = piece(&json!({"center": centre}), &sheet()).unwrap();
        assert!(near(own_centre_only.tint, [0.5, 0.5, 0.5, 1.0]));
        assert_eq!(own_centre_only.scale, 0.25, "the centre's scale");
        let plain = piece(&json!({"center": {"position": [1, 2], "size": [1, 1]}}), &sheet()).unwrap();
        assert_eq!((plain.scale, plain.tint), (0.5, [1.0; 4]), "the sheet's scale, white");
    }

    #[test]
    fn a_text_field_without_a_parent_inherits_the_textbox_root() {
        let s = styles(json!({
            "textbox": {"type": "textbox_style", "font": "default", "active_background": {"base": {"position": [265, 0], "corner_size": 8}}},
            "search": {"type": "textbox_style", "width": 104}
        }));
        let m = merged(&s, "search");
        assert_eq!(m.get("width"), Some(&json!(104)), "its own width");
        assert_eq!(m.get("font"), Some(&json!("default")), "the root's font");
        assert!(m.get("active_background").is_some(), "the root's look");
    }

    #[test]
    fn a_layer_opacity_multiplies_the_tint_alpha() {
        let faded =
            piece(&json!({"position": [1, 2], "corner_size": 4, "tint": [1, 0, 0, 0.5], "opacity": 0.5}), &sheet());
        assert!(near(faded.unwrap().tint, [1.0, 0.0, 0.0, 0.25]));
        let plain = piece(&json!({"position": [1, 2], "corner_size": 4}), &sheet()).unwrap();
        assert_eq!(plain.tint, [1.0; 4], "no opacity: the tint as it was");
    }

    #[test]
    fn icons_take_their_size_scale_shift_and_tint() {
        let proto = json!({"stack_size": 50, "icon_size": 32, "icons": [
            {"icon": "a.png", "icon_size": 32, "tint": [1, 0, 0, 1], "shift": [16, -8]},
            {"icon": "b.png", "scale": 0.25}
        ]});
        let layers = icon_layers(&proto).unwrap();
        assert_eq!(layers.len(), 2);
        assert_eq!((layers[0].rect.w, layers[0].rect.h), (32, 32));
        assert_eq!(layers[0].scale, 1.0, "32 over its 32 pixels");
        assert_eq!(layers[0].shift, [0.5, -0.25]);
        assert!(near(layers[0].tint, [1.0, 0.0, 0.0, 1.0]));
        assert_eq!(&*layers[1].rect.file, "b.png");
        assert_eq!(layers[1].rect.w, 64, "an entry without an icon_size is 64, not the prototype's 32");
        assert_eq!(layers[1].scale, 0.25);
        assert_eq!(layers[1].shift, [0.0, 0.0]);
        assert!(near(layers[1].tint, [1.0; 4]));
    }

    #[test]
    fn a_plain_icon_is_one_tile_and_pictures_are_not_used() {
        let plain = json!({"stack_size": 1, "icon": "c.png"});
        let layers = icon_layers(&plain).unwrap();
        assert_eq!(layers[0].rect.w, 64);
        assert_eq!(layers[0].scale, 0.5);
        assert_eq!(layers[0].size_tiles(), [1.0, 1.0]);
        assert!(icon_layers(&json!({"stack_size": 1, "pictures": [{"filename": "p.png"}]})).is_none());
        assert!(icon_layers(&json!({"stack_size": 1, "icons": [{"tint": [1, 1, 1]}]})).is_none());
    }

    #[test]
    fn the_items_a_player_can_choose_are_listed_with_their_places() {
        let dump = json!({
            "item-group": {"logistics": {"order": "b"}},
            "item-subgroup": {
                "belt": {"group": "logistics", "order": "a"},
                "other": {"group": "logistics", "order": "z"}
            },
            "item": {
                "belt": {"stack_size": 100, "subgroup": "belt", "order": "a"},
                "plain": {"stack_size": 50},
                "hidden-one": {"stack_size": 1, "hidden": true, "subgroup": "belt"},
                "param": {"stack_size": 1, "parameter": true, "subgroup": "belt"},
                "cursor": {"stack_size": 1, "flags": ["only-in-cursor"], "subgroup": "belt"},
                "no-group": {"stack_size": 1, "subgroup": "gone"},
                "not-stack": {"subgroup": "belt"}
            }
        });
        let db = GuiDb::from_dump(&dump);
        let mut names: Vec<&str> = db.items.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["belt", "plain"], "hidden, parameter, cursor-only, groupless and unstacked are out");
        let plain = db.items.iter().find(|p| p.name == "plain").unwrap();
        let expected = ItemPlace {
            name: "plain".into(),
            group: "logistics".into(),
            group_order: "b".into(),
            subgroup: "other".into(),
            subgroup_order: "z".into(),
            order: String::new(),
        };
        assert_eq!(plain, &expected, "no subgroup is other, and missing orders are empty");
        let belt = db.items.iter().find(|p| p.name == "belt").unwrap();
        assert_eq!((belt.subgroup.as_str(), belt.order.as_str()), ("belt", "a"));
    }

    #[test]
    fn the_turret_targets_are_listed_with_their_places_and_icons() {
        let dump = json!({
            "item-group": {"combat": {"order": "e"}, "logistics": {"order": "a"}, "enemies": {"order": "h"}},
            "item-subgroup": {
                "turret": {"group": "combat", "order": "i"},
                "train-transport": {"group": "logistics", "order": "e"},
                "enemies": {"group": "enemies", "order": "a"}
            },
            "item": {
                "gun-turret": {"stack_size": 50, "subgroup": "turret", "order": "b", "place_result": "gun-turret",
                    "icon": "g.png"},
                "locomotive": {"stack_size": 1, "subgroup": "train-transport", "order": "c",
                    "place_result": "locomotive", "icon": "l.png"}
            },
            "ammo-turret": {
                "gun-turret": {"type": "ammo-turret", "icon": "g.png"},
                "flagged": {"type": "ammo-turret", "is_military_target": false, "icon": "f.png"},
                "hidden-turret": {"type": "ammo-turret", "flags": ["hidden"], "icon": "h.png"},
                "no-icon": {"type": "ammo-turret"}
            },
            "locomotive": {"locomotive": {"type": "locomotive", "icon": "l.png"}},
            "logistic-robot": {"logistic-robot": {"type": "logistic-robot", "is_military_target": false, "icon": "r.png"}},
            "wall": {"stone-wall": {"type": "wall", "icon": "w.png"}},
            "unit": {"big-biter": {"type": "unit", "subgroup": "enemies", "order": "a", "icon": "b.png"}}
        });
        let db = GuiDb::from_dump(&dump);
        let mut names: Vec<&str> = db.targets.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["big-biter", "gun-turret", "locomotive"], "the flag, the type's default and a car");
        assert_eq!(db.target_icons.len(), 3, "a target with an icon has one in both");
        let gun = db.targets.iter().find(|p| p.name == "gun-turret").unwrap();
        let expected = ItemPlace {
            name: "gun-turret".into(),
            group: "combat".into(),
            group_order: "e".into(),
            subgroup: "turret".into(),
            subgroup_order: "i".into(),
            order: "z-b".into(),
        };
        assert_eq!(gun, &expected, "the item's subgroup, and z- and the item's order");
        let big = db.targets.iter().find(|p| p.name == "big-biter").unwrap();
        assert_eq!((big.subgroup.as_str(), big.order.as_str()), ("enemies", "a"), "its own subgroup and order");
        let loco = db.targets.iter().find(|p| p.name == "locomotive").unwrap();
        assert_eq!((loco.group.as_str(), loco.order.as_str()), ("logistics", "z-c"));
    }

    #[test]
    fn the_fluids_a_pump_can_take_are_listed_with_their_places() {
        let dump = json!({
            "item-group": {"fluids": {"order": "f"}},
            "item-subgroup": {"fluid": {"group": "fluids", "order": "a"}},
            "fluid": {
                "water": {"icon": "w.png", "order": "a[water]"},
                "steam": {"subgroup": "fluid", "order": "b[steam]", "icon": "s.png"},
                "hidden-fluid": {"hidden": true, "icon": "h.png"},
                "param-fluid": {"parameter": true, "icon": "p.png"}
            }
        });
        let db = GuiDb::from_dump(&dump);
        let mut names: Vec<&str> = db.fluids.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["steam", "water"], "a hidden fluid and a parameter are no choice");
        let water = db.fluids.iter().find(|p| p.name == "water").unwrap();
        assert_eq!(
            (water.group.as_str(), water.subgroup.as_str(), water.order.as_str()),
            ("fluids", "fluid", "a[water]")
        );
    }

    #[test]
    fn signals_are_keyed_by_kind_and_name_with_their_icons() {
        let dump = json!({
            "item-group": {"logistics": {"order": "b"}, "fluids": {"order": "f"}, "signals": {"order": "g"}},
            "item-subgroup": {
                "belt": {"group": "logistics", "order": "a"},
                "fluid": {"group": "fluids", "order": "a"},
                "virtual-signal": {"group": "signals", "order": "a"}
            },
            "item": {
                "iron": {"stack_size": 100, "subgroup": "belt", "order": "a", "icon": "i.png"},
                "hidden-iron": {"stack_size": 1, "hidden": true, "subgroup": "belt", "icon": "h.png"}
            },
            "fluid": {
                "iron": {"subgroup": "fluid", "order": "b", "icon": "f.png"},
                "hidden-fluid": {"hidden": true, "icon": "x.png"}
            },
            "virtual-signal": {
                "signal-A": {"subgroup": "virtual-signal", "order": "a", "icon": "a.png"},
                "signal-hidden": {"hidden": true, "subgroup": "virtual-signal", "icon": "s.png"},
                "signal-bare": {"icon": "b.png"}
            }
        });
        let db = GuiDb::from_dump(&dump);
        let mut names: Vec<&str> = db.signals.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["fluid/iron", "item/iron", "virtual/signal-A", "virtual/signal-bare"]);
        let bare = db.signals.iter().find(|p| p.name == "virtual/signal-bare").unwrap();
        assert_eq!(bare.subgroup, "virtual-signal", "a virtual signal without a subgroup is in its own");
        for key in ["item/iron", "item/hidden-iron", "fluid/iron", "fluid/hidden-fluid", "virtual/signal-A"] {
            assert!(db.signal_icons.contains_key(key), "{key} has an icon");
        }
        assert!(db.signal_icons.contains_key("virtual/signal-hidden"), "a hidden signal keeps its icon");
        assert!(!db.signal_icons.contains_key("item/iron-not-there"));
        assert_eq!(&*db.signal_icons["item/iron"][0].rect.file, "i.png", "an item's icon, not the fluid's");
        assert_eq!(&*db.signal_icons["fluid/iron"][0].rect.file, "f.png", "a fluid's icon under its own key");
    }

    #[test]
    fn a_signal_key_is_its_kind_and_name_split_at_the_first_slash() {
        assert_eq!(signal_key("fluid", "water"), "fluid/water");
        assert_eq!(signal_parts("fluid/water"), Some(("fluid", "water")));
        assert_eq!(signal_parts("virtual/signal-A"), Some(("virtual", "signal-A")));
        assert_eq!(signal_parts("a/b/c"), Some(("a", "b/c")), "the name keeps its own slashes");
        assert_eq!(signal_parts("water"), None, "no kind, no signal");
    }

    #[test]
    fn chart_player_radius_is_read_from_the_utility_constants() {
        let dump = json!({"utility-constants": {"default": {"chart": {"chart_player_circle_size": 5}}}});
        assert_eq!(GuiDb::from_dump(&dump).chart_player_radius, Some(5.0));
        let none = json!({"utility-constants": {"default": {}}});
        assert_eq!(GuiDb::from_dump(&none).chart_player_radius, None);
    }

    #[test]
    fn chart_tag_tiles_is_read_from_the_utility_constants() {
        let dump = json!({"utility-constants": {"default": {"chart": {"custom_tag_scale": 18}}}});
        assert_eq!(GuiDb::from_dump(&dump).chart_tag_tiles, Some(18.0));
        let none = json!({"utility-constants": {"default": {"chart": {}}}});
        assert_eq!(GuiDb::from_dump(&none).chart_tag_tiles, None, "the caller's 18 is the fallback");
    }

    #[test]
    fn equipment_reads_its_grid_sprite_colours_and_item() {
        let dump = json!({
            "utility-constants": {"default": {
                "equipment_default_background_color": [0.1, 0.2, 0.3, 0.4],
                "equipment_default_grabbed_background_color": [0.5, 0.6, 0.7, 0.8],
                "equipment_disabled_tint": [0.3, 0.3, 0.3, 1.0],
                "equipment_disabled_background_tint": {"r": 0.5, "g": 0.5, "b": 0.5, "a": 1.0}
            }},
            "utility-sprites": {"default": {
                "equipment_slot": {"filename": "__core__/graphics/equipment.png", "width": 40, "height": 40},
                "equipment_grid": {"filename": "__core__/graphics/equipment.png", "size": 20}
            }},
            "battery-equipment": {
                "battery": {
                    "shape": {"width": 1, "height": 2},
                    "sprite": {"filename": "__base__/graphics/equipment/battery.png", "width": 64, "height": 128, "scale": 0.5},
                    "background_color": {"r": 0.2, "g": 0.3, "b": 0.4, "a": 0.5},
                    "take_result": "battery-item"
                },
                "partial": {"shape": {"width": 2, "height": 2, "type": "partial"}}
            },
            "solar-panel-equipment": {
                "solar": {"shape": {"width": 1, "height": 1}, "sprite": {"filename": "__base__/s.png", "width": 32, "height": 32}}
            },
            "item": {
                "battery-item": {"place_as_equipment_result": "battery", "stack_size": 20},
                "solar-panel-equipment": {"place_as_equipment_result": {"name": "solar", "type": "equipment"}, "stack_size": 50},
                "aa-solar-kit": {"place_as_equipment_result": "solar", "stack_size": 50},
                "iron-plate": {"stack_size": 100}
            }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.equips.get("battery-item").map(String::as_str), Some("battery"));
        assert_eq!(
            db.equips.get("solar-panel-equipment").map(String::as_str),
            Some("solar"),
            "a name in an object too"
        );
        assert!(!db.equips.contains_key("iron-plate"), "an item that places nothing is left out");
        let battery = &db.equipment["battery"];
        assert_eq!((battery.kind.as_str(), battery.w, battery.h), ("battery-equipment", 1, 2));
        assert_eq!(battery.background, Some([0.2, 0.3, 0.4, 0.5]), "its own colour");
        assert_eq!(battery.grabbed, Some([0.5, 0.6, 0.7, 0.8]), "the default when it has none");
        assert_eq!(battery.item.as_deref(), Some("battery-item"), "its take_result");
        assert_eq!(
            battery.sprite.as_ref().map(|s| (s.scale, s.rect.h)),
            Some((0.5, 128)),
            "the sprite keeps its scale"
        );
        let solar = &db.equipment["solar"];
        assert_eq!(solar.background, Some([0.1, 0.2, 0.3, 0.4]), "the default background");
        assert_eq!(
            solar.item.as_deref(),
            Some("aa-solar-kit"),
            "without a take_result, the first item by name that places it"
        );
        assert!(!db.equipment.contains_key("partial"), "a shape that is not a full rectangle is left out");
        assert_eq!(db.equipment_style.disabled_tint, Some([0.3, 0.3, 0.3, 1.0]));
        assert_eq!(db.equipment_style.disabled_background_tint, Some([0.5, 0.5, 0.5]));
        assert!(db.sprites.contains_key("equipment_slot") && db.sprites.contains_key("equipment_grid"));
    }

    #[test]
    fn equipment_without_constants_has_no_colours_of_its_own() {
        let dump = json!({"solar-panel-equipment": {"solar": {"shape": {"width": 1, "height": 1}}}});
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.equipment_style, EquipmentStyle::default());
        assert_eq!((db.equipment["solar"].background, db.equipment["solar"].item.clone()), (None, None));
    }

    #[test]
    fn a_fluid_s_base_colour_is_read_in_either_scale_and_shape() {
        let dump = json!({
            "fluid": {
                "water": {"base_color": {"r": 0.37, "g": 0.6, "b": 0.8}},
                "steam": {"base_color": [204, 204, 204]},
                "crude-oil": {"base_color": [0.1, 0.1, 0.1, 0.5]},
                "uncoloured": {}
            }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.fluid_colours["water"], [0.37, 0.6, 0.8]);
        assert_eq!(db.fluid_colours["steam"], [0.8, 0.8, 0.8], "0-255 is divided by 255");
        assert_eq!(db.fluid_colours["crude-oil"], [0.1, 0.1, 0.1], "the alpha is not kept");
        assert!(!db.fluid_colours.contains_key("uncoloured"), "a fluid with no colour is left out");
    }

    #[test]
    fn the_db_reads_styles_fonts_and_icons_and_leaves_out_what_it_cannot() {
        let dump = json!({
            "gui-style": {"default": {
                "default_tileset": "t.png",
                "default_sprite_scale": 0.5,
                "b": {"type": "button_style", "size": 40, "font": "default-bold", "default_graphical_set": {
                    "base": {"border": 4, "position": [0, 0], "size": 80}}},
                "bad": {"type": "button_style", "size": "x"},
                "f": {"type": "frame_style", "parent": "missing", "padding": 3}
            }},
            "font": {"default-bold": {"type": "font", "from": "default-bold", "size": 14}},
            "item": {"iron": {"stack_size": 100, "icon": "i.png"}, "nothing": {"stack_size": 1}}
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.buttons.len(), 1, "the unreadable one is left out");
        let b = &db.buttons["b"];
        assert_eq!((b.size, b.font.as_str()), ([40.0, 40.0], "default-bold"));
        let base = b.normal.base.as_ref().unwrap();
        assert_eq!((base.size, base.corner, &*base.file), (Some([80, 80]), 4, "t.png"));
        assert_eq!(db.frames["f"].padding, [3.0; 4]);
        assert_eq!(db.fonts["default-bold"], FontStyle { from: "default-bold".into(), size: 14.0, border: false });
        assert_eq!(db.icons.len(), 1, "the item with no icon is left out");
        assert!(db.icons.contains_key("iron"));
        assert_eq!(db.stack_sizes.get("iron"), Some(&100));
        assert_eq!(db.stack_sizes.get("nothing"), Some(&1), "an item with no icon still has its stack size");
        assert!(GuiDb::from_dump(&Value::Null).buttons.is_empty());
    }

    #[test]
    fn a_recipe_takes_its_own_icon_or_its_main_products_or_its_first_result_s() {
        let dump = json!({
            "item": {"plate": {"icon": "plate.png", "stack_size": 100}, "gear": {"icon": "gear.png", "stack_size": 100}},
            "item-with-entity-data": {"loco": {"icon": "loco.png", "stack_size": 5}},
            "fluid": {"oil": {"icon": "oil.png", "icon_size": 32}},
            "item-group": {"logistics": {"icon": "group.png", "icon_size": 128}, "bare": {"order": "a"}},
            "recipe": {
                "own": {"icon": "own.png", "icon_size": 64, "results": [{"type": "item", "name": "plate", "amount": 1}]},
                "main": {"main_product": "gear", "results": [
                    {"type": "item", "name": "plate", "amount": 1}, {"type": "item", "name": "gear", "amount": 1}]},
                "fluid_main": {"main_product": "oil", "results": [{"type": "fluid", "name": "oil", "amount": 5}]},
                "first": {"results": [{"type": "fluid", "name": "oil", "amount": 5}, {"type": "item", "name": "gear"}]},
                "old_form": {"result": "plate"},
                "nothing": {"results": [{"type": "item", "name": "missing"}]},
                "blank_main": {"main_product": "", "results": [{"type": "item", "name": "gear"}]},
                "train": {"results": [{"type": "item", "name": "loco", "amount": 1}]}
            }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(&*db.recipe_icons["train"][0].rect.file, "loco.png", "an item of another type has its icon");
        assert_eq!(&*db.recipe_icons["own"][0].rect.file, "own.png", "its own icon first");
        assert_eq!(&*db.recipe_icons["main"][0].rect.file, "gear.png", "the main product's");
        assert_eq!(&*db.recipe_icons["fluid_main"][0].rect.file, "oil.png", "a fluid's own icon");
        assert_eq!(&*db.recipe_icons["first"][0].rect.file, "oil.png", "the first result's");
        assert_eq!(&*db.recipe_icons["old_form"][0].rect.file, "plate.png", "a bare result is an item");
        assert_eq!(&*db.recipe_icons["blank_main"][0].rect.file, "gear.png", "an empty main product is none");
        assert!(!db.recipe_icons.contains_key("nothing"), "no readable icon: left out");
        assert_eq!(db.recipe_icons.len(), 7);
        assert_eq!(&*db.group_icons["logistics"][0].rect.file, "group.png");
        assert!(!db.group_icons.contains_key("bare"));
    }

    #[test]
    fn a_main_product_not_among_the_results_is_an_item_or_a_fluid() {
        let dump = json!({
            "fluid": {"water": {"icon": "water.png"}},
            "recipe": {"r": {"main_product": "water", "results": [{"type": "item", "name": "x"}]}}
        });
        assert_eq!(&*GuiDb::from_dump(&dump).recipe_icons["r"][0].rect.file, "water.png");
    }

    #[test]
    fn a_bar_colour_misses_channels_as_zero_and_scales_either_way() {
        assert_eq!(bar_colour(&json!({"g": 1})), Some([0.0, 1.0, 0.0, 1.0]), "missing r and b are 0");
        assert_eq!(bar_colour(&json!([43, 227, 39])), Some([43.0 / 255.0, 227.0 / 255.0, 39.0 / 255.0, 1.0]));
        assert_eq!(bar_colour(&json!([0.8, 0.1, 0.8])), Some([0.8, 0.1, 0.8, 1.0]));
        assert_eq!(bar_colour(&json!("red")), None);
    }

    #[test]
    fn a_bar_style_without_a_parent_inherits_the_progressbar_and_keeps_its_own_colour() {
        let dump = json!({
            "gui-style": {"default": {
                "default_tileset": "__core__/gui.png",
                "progressbar": {"type": "progressbar_style", "color": {"g": 1}, "bar_background": {"base": {"position": [1, 2], "corner_size": 8}}, "bar": {"position": [3, 4], "corner_size": 8}},
                "bonus_progressbar": {"type": "progressbar_style", "color": [0.8, 0.1, 0.8]},
                "plain_bar": {"type": "progressbar_style"}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let bonus = &db.bars["bonus_progressbar"];
        assert_eq!(bonus.colour, [0.8, 0.1, 0.8, 1.0]);
        assert!(bonus.bar.base.is_some(), "the bar's look is inherited from progressbar");
        assert!(bonus.background.base.is_some());
        assert_eq!(db.bars["plain_bar"].colour, [0.0, 1.0, 0.0, 1.0], "no colour of its own: progressbar's");
        assert_eq!(bonus.filled_font_colour, [0.0, 0.0, 0.0, 1.0], "no filled font colour is black");
    }

    #[test]
    fn a_quality_has_its_icon_colour_level_and_mark_rule() {
        let dump = json!({
            "quality": {
                "normal": {"icon": "n.png", "icon_size": 64, "color": {"r": 178.5, "g": 178.5, "b": 178.5},
                    "level": 0, "order": "a", "draw_sprite_by_default": false},
                "rare": {"icon": "r.png", "icon_size": 64, "color": [25, 104, 178], "level": 2, "order": "c"}
            }
        });
        let db = GuiDb::from_dump(&dump);
        let normal = &db.qualities["normal"];
        assert!(!normal.draws_mark, "the normal quality draws no mark");
        assert_eq!((normal.level, normal.order.as_str()), (0, "a"));
        assert_eq!(normal.icon.len(), 1);
        let rare = &db.qualities["rare"];
        assert!(rare.draws_mark, "the default is to draw the mark");
        assert_eq!(rare.level, 2);
        assert!((rare.colour[2] - 178.0 / 255.0).abs() < 1e-4, "0-255 colours are scaled");
        assert_eq!(rare.colour[3], 1.0);
    }

    #[test]
    fn a_technology_has_its_icon_and_the_packs_of_its_unit() {
        let dump = json!({
            "technology": {
                "automation-2": {"icon": "t.png", "icon_size": 256,
                    "unit": {"count": 40, "ingredients": [["automation-science-pack", 1], {"name": "logistic-science-pack", "count": 1}, [3]]}},
                "steam-power": {"icon": "s.png", "icon_size": 256}
            }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.technologies["automation-2"].packs, ["automation-science-pack", "logistic-science-pack"]);
        assert_eq!(db.technologies["automation-2"].icon.len(), 1);
        assert!(db.technologies["steam-power"].packs.is_empty(), "no unit: no packs");
    }

    #[test]
    fn a_button_style_has_its_pie_colour_or_inherits_it() {
        let dump = json!({
            "gui-style": {"default": {
                "slot": {"type": "button_style", "size": 40,
                    "pie_progress_color": [0.98, 0.66, 0.22, 0.5]},
                "child": {"type": "button_style", "parent": "slot"},
                "plain": {"type": "button_style", "size": 40}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.buttons["slot"].pie, Some([0.98, 0.66, 0.22, 0.5]));
        assert_eq!(db.buttons["child"].pie, Some([0.98, 0.66, 0.22, 0.5]), "inherited through the parent");
        assert_eq!(db.buttons["plain"].pie, None);
    }

    #[test]
    fn a_button_style_has_its_font_colours_by_state() {
        let dump = json!({
            "gui-style": {"default": {
                "drop": {"type": "button_style", "size": 28,
                    "default_font_color": [1, 1, 1], "selected_font_color": [0, 0, 0]},
                "plain": {"type": "button_style", "size": 28}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let colours = &db.buttons["drop"].font_colours;
        assert_eq!(colours.normal, Some([1.0, 1.0, 1.0, 1.0]), "a colour of three numbers is opaque");
        assert_eq!(colours.selected, Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(colours.hovered, None, "a state the style gives no colour for");
        assert_eq!(db.buttons["plain"].font_colours, ButtonFontColours::default());
    }

    #[test]
    fn an_empty_font_colour_table_is_black_and_inherited_from_the_parent() {
        let dump = json!({
            "gui-style": {"default": {
                "button": {"type": "button_style", "size": 28,
                    "default_font_color": {}, "hovered_font_color": [1, 1, 1]},
                "dropdown": {"type": "button_style", "parent": "button", "size": 28},
                "other": {"type": "button_style", "parent": "button", "size": 28, "default_font_color": [0.5, 0.5, 0.5]}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let inherited = &db.buttons["dropdown"].font_colours;
        assert_eq!(inherited.normal, Some([0.0, 0.0, 0.0, 1.0]), "{{}} is black, taken from the parent");
        assert_eq!(inherited.hovered, Some([1.0, 1.0, 1.0, 1.0]), "the parent's other colours come too");
        assert_eq!(db.buttons["other"].font_colours.normal, Some([0.5, 0.5, 0.5, 1.0]), "its own colour wins");
        assert_eq!(db.buttons["button"].font_colours.selected, None, "a state no style gives stays None");
    }

    #[test]
    fn a_utility_sprite_is_read_from_its_size_or_width_and_height() {
        let dump = json!({
            "utility-sprites": {"default": {
                "hand_black": {"type": "sprite", "filename": "h.png", "width": 64, "height": 32, "scale": 0.5, "x": 4},
                "empty_trash_slot": {"type": "sprite", "filename": "t.png", "size": 64},
                "tinted": {"filename": "c.png", "size": 16, "tint": [255, 0, 0, 255]},
                "no_size": {"filename": "n.png"},
                "half_size": {"filename": "n.png", "width": 16},
                "no_file": {"size": 16},
                "pair": {"filename": "p.png", "size": [16, 8]}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.sprites.len(), 4, "the four of a readable form");
        assert_eq!((db.sprites["pair"].rect.w, db.sprites["pair"].rect.h), (16, 8), "size as [w, h]");
        let hand = &db.sprites["hand_black"];
        assert_eq!((hand.rect.w, hand.rect.h, hand.rect.x, hand.rect.y), (64, 32, 4, 0));
        assert_eq!(hand.scale, 0.5);
        let trash = &db.sprites["empty_trash_slot"];
        assert_eq!((trash.rect.w, trash.rect.h, trash.scale), (64, 64, 1.0), "a square size, scale 1 when absent");
        assert_eq!(db.sprites["tinted"].tint, [1.0, 0.0, 0.0, 1.0]);
        assert!(GuiDb::from_dump(&Value::Null).sprites.is_empty());
    }

    #[test]
    fn the_any_quality_sprite_and_the_dropdown_arrow_are_read_when_they_are_there() {
        let dump = json!({
            "utility-sprites": {"default": {
                "any_quality": {"type": "sprite", "filename": "a.png", "size": 64}
            }},
            "gui-style": {"default": {
                "dropdown": {"type": "dropdown_style", "icon": {"filename": "d.png", "size": 16}}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.any_quality.len(), 1, "the utility sprite, as one layer");
        assert_eq!((db.any_quality[0].rect.w, db.any_quality[0].rect.file.as_ref()), (64, "a.png"));
        let arrow = db.dropdown_arrow.as_ref().expect("the dropdown's icon");
        assert_eq!((arrow.rect.w, arrow.rect.h), (16, 16));
        let bare = GuiDb::from_dump(&json!({"utility-sprites": {"default": {}}}));
        assert!(bare.any_quality.is_empty() && bare.dropdown_arrow.is_none(), "neither when the game has none");
    }

    #[test]
    fn a_reactor_and_a_heat_boiler_have_their_heat_range_and_a_burner_boiler_none() {
        let dump = serde_json::json!({
            "reactor": {
                "nuclear-reactor": { "heat_buffer": { "max_temperature": 1000 } },
                "hot-reactor": { "heat_buffer": { "default_temperature": 20, "max_temperature": 500 } },
                "cold-reactor": { "heat_buffer": { "max_temperature": 10 } }
            },
            "boiler": {
                "burner-boiler": { "energy_source": { "type": "burner", "max_temperature": 1000 } },
                "heat-boiler": { "energy_source": { "type": "heat", "default_temperature": 15, "max_temperature": 500 } }
            }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.heat["nuclear-reactor"], HeatRange { start: 15.0, max: 1000.0 }, "no default: 15");
        assert_eq!(db.heat["hot-reactor"], HeatRange { start: 20.0, max: 500.0 });
        assert!(!db.heat.contains_key("cold-reactor"), "a maximum not above the start is left out");
        assert!(!db.heat.contains_key("burner-boiler"), "a burner boiler has no heat range");
        assert_eq!(db.heat["heat-boiler"], HeatRange { start: 15.0, max: 500.0 });
        assert!(GuiDb::from_dump(&Value::Null).heat.is_empty());
    }

    #[test]
    fn the_module_set_is_the_prototypes_of_the_module_type() {
        // A module by its type, under any name; an item of another type is not one, and a mod's module counts too.
        let dump = serde_json::json!({
            "module": { "speed-module": { "name": "speed-module" }, "mod-module": { "name": "mod-module" } },
            "item": { "iron-plate": { "name": "iron-plate", "stack_size": 100 } }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.modules.len(), 2);
        assert!(db.modules.contains("mod-module"));
        assert!(!db.modules.contains("iron-plate"));
        assert!(GuiDb::from_dump(&Value::Null).modules.is_empty());
    }

    #[test]
    fn the_uncounted_set_is_the_planner_and_blueprint_types_whatever_their_stack_size() {
        // Blueprints and planners show no count; an armour that stacks to one still shows its 1.
        let dump = serde_json::json!({
            "blueprint": { "blueprint": { "name": "blueprint", "stack_size": 1 } },
            "blueprint-book": { "blueprint-book": { "name": "blueprint-book", "stack_size": 1 } },
            "deconstruction-item": { "deconstruction-planner": { "name": "deconstruction-planner", "stack_size": 1 } },
            "upgrade-item": { "upgrade-planner": { "name": "upgrade-planner", "stack_size": 1 } },
            "armor": { "heavy-armor": { "name": "heavy-armor", "stack_size": 1 } },
            "item": { "iron-plate": { "name": "iron-plate", "stack_size": 100 } }
        });
        let db = GuiDb::from_dump(&dump);
        assert_eq!(db.uncounted.len(), 4);
        for name in ["blueprint", "blueprint-book", "deconstruction-planner", "upgrade-planner"] {
            assert!(db.uncounted.contains(name), "{name} shows no count");
        }
        assert!(!db.uncounted.contains("heavy-armor"), "an armour of stack size 1 shows its 1");
        assert!(!db.uncounted.contains("iron-plate"));
        assert_eq!(db.stack_sizes.get("heavy-armor"), Some(&1));
        assert!(GuiDb::from_dump(&Value::Null).uncounted.is_empty());
    }

    #[test]
    fn the_checkbox_switch_and_slider_styles_are_read_with_their_parents_and_none_without() {
        let dump = json!({
            "gui-style": {"default": {
                "default_tileset": "__core__/gui.png",
                "checkbox": {
                    "type": "checkbox_style", "font": "default",
                    "default_graphical_set": {"position": [0, 132], "size": 28},
                    "checkmark": {"position": [112, 132], "size": 28}
                },
                "radiobutton": {
                    "type": "radiobutton_style", "font": "default",
                    "default_graphical_set": {"position": [0, 160], "size": 24},
                    "checkmark": {"position": [24, 160], "size": 24}
                },
                "switch": {
                    "type": "switch_style",
                    "active_label": {"type": "label_style", "font": "default-bold", "font_color": [241, 190, 100]},
                    "inactive_label": {"type": "label_style", "font": "default", "font_color": [1, 1, 1]},
                    "default_background": {"position": [0, 96], "size": [64, 32]},
                    "button": {
                        "type": "button_style",
                        "default_graphical_set": {"position": [128, 96], "size": 28},
                        "hovered_graphical_set": {"position": [156, 96], "size": 28}
                    }
                },
                "slider": {
                    "type": "slider_style",
                    "full_bar": {"base": {"position": [73, 72], "corner_size": 8}},
                    "empty_bar": {
                        "base": {
                            "left": {"position": [56, 72], "size": [8, 8]},
                            "right": {"position": [65, 72], "size": [8, 8]},
                            "center": {"position": [64, 72], "size": [1, 8]}
                        },
                        "shadow": {"position": [200, 128], "corner_size": 8}
                    }
                },
                "notched_slider": {
                    "type": "slider_style", "parent": "slider",
                    "notch": {"base": {"position": [138, 200], "size": [4, 16]}},
                    "button": {
                        "type": "button_style",
                        "default_graphical_set": {"position": [64, 48], "size": [40, 24]}
                    }
                }
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let check = db.checkbox.as_ref().expect("the checkbox");
        assert_eq!(check.font, "default");
        assert_eq!(check.normal.base.as_ref().map(|p| p.size), Some(Some([28, 28])), "a square piece");
        assert_eq!(check.mark.base.as_ref().map(|p| (p.x, p.y)), Some((112, 132)), "the checkmark is a base");
        assert!(check.hovered.base.is_none(), "no hovered set given");
        assert!(db.radio.is_some(), "the radio button is read as a check style");
        let switch = db.switch.as_ref().expect("the switch");
        assert_eq!(switch.active_font, "default-bold");
        assert!(near(switch.active_colour, [241.0 / 255.0, 190.0 / 255.0, 100.0 / 255.0, 1.0]));
        assert_eq!((switch.inactive_font.as_str(), switch.inactive_colour), ("default", [1.0; 4]));
        assert!(switch.background.base.is_some());
        assert!(switch.knob.base.is_some() && switch.knob_hovered.base.is_some(), "the button's sets");
        let slider = db.slider.as_ref().expect("the slider");
        assert!(slider.full.base.is_some(), "the full bar is the parent's");
        assert!(slider.empty[0].base.is_some() && slider.empty[2].base.is_some(), "both caps");
        assert!(slider.empty[0].shadow.is_none(), "only the middle has the shadow");
        assert!(slider.empty[1].shadow.is_some(), "the middle has the bar's shadow");
        assert!(slider.notch.base.is_some() && slider.knob.base.is_some());
        assert!(slider.knob_disabled.base.is_none(), "no disabled knob given");
        let none = GuiDb::from_dump(&json!({"gui-style": {"default": {"default_tileset": "__core__/gui.png"}}}));
        assert!(none.checkbox.is_none() && none.switch.is_none() && none.slider.is_none());
    }

    #[test]
    fn the_double_slider_reads_its_handles_from_their_parents_unless_they_give_their_own() {
        let dump = json!({
            "gui-style": {"default": {
                "default_tileset": "__core__/gui.png",
                "button": {"type": "button_style", "default_graphical_set": {"position": [1, 1], "size": 24}},
                "slider_button": {"type": "button_style", "parent": "button"},
                "left_slider_button": {
                    "type": "button_style", "parent": "slider_button",
                    "default_graphical_set": {"position": [489, 0], "size": [40, 24]},
                    "disabled_graphical_set": {"position": [489, 24], "size": [40, 24]}
                },
                "right_slider_button": {
                    "type": "button_style", "parent": "slider_button",
                    "default_graphical_set": {"position": [529, 0], "size": [40, 24]}
                },
                "double_slider": {
                    "type": "double_slider_style", "height": 12,
                    "button": {"type": "button_style", "parent": "left_slider_button"},
                    "high_button": {
                        "type": "button_style", "parent": "right_slider_button",
                        "hovered_graphical_set": {"position": [529, 48], "size": [40, 24]}
                    },
                    "full_bar": {"base": {"position": [73, 72], "corner_size": 8}},
                    "empty_bar": {
                        "base": {
                            "left": {"position": [56, 72], "size": [8, 8]},
                            "right": {"position": [65, 72], "size": [8, 8]},
                            "center": {"position": [64, 72], "size": [1, 8]}
                        }
                    },
                    "notch": {"base": {"position": [138, 200], "size": [4, 16]}}
                },
                "notched_double_slider": {"type": "double_slider_style", "draw_notches": true}
            }}
        });
        let db = GuiDb::from_dump(&dump);
        let s = db.double_slider.as_ref().expect("the double slider");
        assert!(s.full.base.is_some(), "the full bar is the parent's");
        assert!(s.empty[0].base.is_some() && s.empty[2].base.is_some(), "both caps");
        assert!(s.notch.base.is_some());
        let low = s.low.normal.base.as_ref().expect("the low handle's look");
        assert_eq!((low.x, low.y), (489, 0), "from the left slider button, through its parent");
        assert!(s.low.disabled.base.is_some(), "its disabled set comes too");
        assert!(s.low.hovered.base.is_none(), "no hovered set anywhere in its chain");
        let high = s.high.normal.base.as_ref().expect("the high handle's look");
        assert_eq!((high.x, high.y), (529, 0), "from the right slider button");
        assert!(s.high.hovered.base.as_ref().is_some_and(|p| p.y == 48), "the high button gives its own hovered set");
        assert!(GuiDb::from_dump(&json!({"gui-style": {"default": {}}})).double_slider.is_none());
    }

    #[test]
    fn the_shortcut_bar_styles_are_buttons_and_its_shortcuts_are_read() {
        let dump = json!({
            "gui-style": {"default": {
                "shortcut_bar_button": {"type": "button_style", "size": 40},
                "shortcut_bar_button_blue": {"type": "button_style", "size": 40},
                "shortcut_bar_button_red": {"type": "button_style", "parent": "shortcut_bar_button"},
                "shortcut_bar_button_green": {"type": "button_style", "size": 40}
            }},
            "shortcut": {"undo": {
                "type": "shortcut", "action": "undo", "icon": "__x__/undo.png", "icon_size": 56, "order": "a"
            }}
        });
        let db = GuiDb::from_dump(&dump);
        for style in
            ["shortcut_bar_button", "shortcut_bar_button_blue", "shortcut_bar_button_red", "shortcut_bar_button_green"]
        {
            assert!(db.buttons.contains_key(style), "{style} is read as a button style");
        }
        assert_eq!(db.buttons["shortcut_bar_button_red"].size, [40.0, 40.0], "a child takes its parent's size");
        assert_eq!(db.shortcuts.len(), 1);
        assert_eq!(db.shortcuts[0].name, "undo");
    }

    /// The real dump's quickbar styles, icons and leftovers. Reads the dump named by the environment variable
    /// `UNLEASHED_DUMP` (a file of the game's data), and does nothing without it: run with `--ignored --nocapture`.
    #[test]
    #[ignore = "needs the real dump: set UNLEASHED_DUMP"]
    fn the_real_dump_gives_the_quickbar_its_styles() {
        let Ok(path) = std::env::var("UNLEASHED_DUMP") else { return };
        let dump: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let db = GuiDb::from_dump(&dump);
        let styles = dump["gui-style"]["default"].as_object().unwrap();
        let typed = |t: &str| styles.values().filter(|v| v.get("type").and_then(Value::as_str) == Some(t)).count();
        println!("buttons {} of {}", db.buttons.len(), typed("button_style"));
        println!("frames {} of {}", db.frames.len(), typed("frame_style"));
        let stack_items = dump
            .as_object()
            .unwrap()
            .values()
            .filter_map(Value::as_object)
            .flat_map(|t| t.values())
            .filter(|p| p.get("stack_size").is_some())
            .count();
        println!("icons {} of {} items with a stack size", db.icons.len(), stack_items);
        // Nothing left out: every style and icon the dump has is read.
        assert_eq!(db.buttons.len(), typed("button_style") + typed("tab_style"));
        assert_eq!(db.frames.len(), typed("frame_style"));
        assert_eq!(db.icons.len(), stack_items);
        // The inventory window's pictures, buttons and frame, and an item's stack size.
        // The chest window's lamp (its status light) comes as a size pair.
        for name in ["hand_black", "empty_trash_slot", "close", "status_working", "status_not_working"] {
            assert!(db.sprites.contains_key(name), "sprite {name}");
        }
        for name in ["inventory_slot", "filter_inventory_slot", "close_button"] {
            assert!(db.buttons.contains_key(name), "button {name}");
        }
        assert!(db.frames.contains_key("inside_shallow_frame"));
        assert_eq!(db.stack_sizes.get("iron-plate"), Some(&100));
        // The module items (by their type): there are some, and a vanilla one is among them.
        assert!(!db.modules.is_empty(), "the dump's module prototypes");
        assert!(db.modules.contains("speed-module"), "a vanilla module");
        assert!(!db.modules.contains("iron-plate"), "an item of another type is no module");
        // A recipe's icon from its result, and an item group's.
        assert!(db.recipe_icons.contains_key("iron-chest"), "a recipe with no icon of its own");
        assert!(db.group_icons.contains_key("logistics"));
        // The items a player can choose: iron-chest is in logistics, and a hidden item and a parameter are no choice.
        let chest = db.items.iter().find(|p| p.name == "iron-chest").expect("iron-chest is a choice");
        assert_eq!(chest.group, "logistics");
        assert!(
            !db.items.iter().any(|p| p.name == "red-wire" || p.name == "parameter-0"),
            "no hidden item, no parameter"
        );
        // The turret targets: four groups in their order, the flagged and the hidden ones out, cars and robots in.
        let mut targets = db.targets.clone();
        targets.sort_by(|a, b| {
            (&a.group_order, &a.subgroup_order, &a.order, &a.name).cmp(&(
                &b.group_order,
                &b.subgroup_order,
                &b.order,
                &b.name,
            ))
        });
        let mut groups: Vec<&str> = targets.iter().map(|p| p.group.as_str()).collect();
        groups.dedup();
        assert_eq!(groups, ["logistics", "combat", "enemies", "environment"]);
        let listed = |name: &str| db.targets.iter().any(|p| p.name == name);
        for name in ["logistic-robot", "radar", "stone-wall"] {
            assert!(!listed(name), "{name} is no target");
        }
        for name in ["construction-robot", "cargo-wagon", "character"] {
            assert!(listed(name), "{name} is a target");
        }
        assert_eq!(db.target_icons.len(), db.targets.len(), "every target has its icon");
        // An item of another type (a locomotive is item-with-entity-data) has its icon, and so does its recipe.
        assert!(db.icons.contains_key("locomotive"), "an item-with-entity-data's icon");
        assert!(db.recipe_icons.contains_key("locomotive"), "the locomotive's recipe has an icon");
        // The crafting tab's open look: the grey selected base of filter_group_tab, given part by part.
        let tab = &db.buttons["filter_group_tab"];
        assert!(tab.selected.base.is_some(), "filter_group_tab has a selected base");
        // The machine window's bars (the craft, bonus, burning and lab bars), its slot looks, the recipe button and
        // its sprites, the empty fuel picture, and a lab's pack of research (automation-2 takes two).
        for name in ["production_progressbar", "bonus_progressbar", "burning_progressbar", "progressbar"] {
            assert!(db.bars.contains_key(name), "bar {name}");
        }
        assert_eq!(db.bars["production_progressbar"].filled_font_colour, [0.0, 0.0, 0.0, 1.0]);
        for name in ["red_slot_button", "yellow_slot_button", "slot_sized_button", "lab_research_info_button"] {
            assert!(db.buttons.contains_key(name), "button {name}");
        }
        for name in ["change_recipe", "empty_module_slot"] {
            assert!(db.sprites.contains_key(name), "sprite {name}");
        }
        assert!(db.empty_fuel.is_some(), "the empty fuel slot's picture");
        assert_eq!(db.technologies["automation-2"].packs.len(), 2, "automation-2's two packs");
        // The storage tank's and pipe's flush buttons and the trash can's picture.
        assert!(db.buttons.contains_key("tool_button_flush_fluid"), "the flush button");
        assert!(db.sprites.contains_key("trash"), "the trash utility sprite");
        assert!(!db.fluid_colours.is_empty(), "the fluids' base colours");

        // slot_button: a square of 80 pixels with edges of 4, 40 pixels on screen.
        let slot = &db.buttons["slot_button"];
        assert_eq!(slot.size, [40.0, 40.0]);
        let base = slot.normal.base.as_ref().expect("slot_button's base");
        assert_eq!((base.corner, base.size, base.centre), (4, Some([80, 80]), None), "a square piece");

        // quick_bar_inner_panel: no padding, a centre-only base and an outer corner shadow.
        let panel = &db.frames["quick_bar_inner_panel"];
        assert_eq!(panel.padding, [0.0; 4]);
        let base = panel.look.base.as_ref().expect("the panel's base");
        assert_eq!((base.corner, base.size, base.centre), (0, None, Some([42, 8, 1, 1])), "a centre-only piece");
        let shadow = panel.look.shadow.as_ref().expect("the panel's shadow");
        assert_eq!((shadow.corner, shadow.outer), (8, true), "an outer corner piece");

        // quick_bar_page_button: 40 pixels, a corner piece.
        let page = &db.buttons["quick_bar_page_button"];
        assert_eq!(page.size, [40.0, 40.0]);
        let base = page.normal.base.as_ref().expect("the page button's base");
        assert_eq!((base.corner, base.size, base.centre), (8, None, None), "a corner piece");

        // frame: its padding and corner picture, which quick_bar_slot_window_frame inherits.
        let frame = &db.frames["frame"];
        assert_eq!(frame.padding, [4.0, 8.0, 8.0, 8.0]);
        let picture = frame.look.base.as_ref().expect("the frame's base");
        assert_eq!((picture.corner, picture.x, picture.y), (8, 0, 0));
        assert_eq!(
            db.frames["quick_bar_slot_window_frame"].look.base.as_ref(),
            Some(picture),
            "the slot window frame takes the frame's picture"
        );
    }

    #[test]
    fn a_frame_with_a_border_and_no_picture_reads_its_eight_pieces_and_no_middle() {
        let border = json!({
            "top_left_coner": {"position": [40, 40], "size": [8, 8]},
            "top_right_corner": {"position": [16, 40], "size": [8, 8]},
            "bottom_left_corner": {"position": [32, 40], "size": [8, 8]},
            "bottom_right_corner": {"position": [24, 40], "size": [8, 8]},
            "horizontal_line": {"position": [8, 40], "size": [1, 8]},
            "vertical_line": {"position": [0, 40], "size": [8, 1]}
        });
        let s = styles(json!({"f": {"type": "frame_style", "graphical_set": {}, "border": border.clone()}}));
        let frame = FrameStyle::from_merged(&merged(&s, "f"), &sheet()).unwrap();
        let b = frame.look.border.expect("the border");
        assert_eq!(frame.look.base, None, "no picture of its own");
        assert_eq!((b.top_left.x, b.top_left.y, b.top_left.size), (40, 40, Some([8, 8])));
        assert_eq!((b.horizontal.x, b.horizontal.y, b.horizontal.size), (8, 40, Some([1, 8])));
        assert_eq!((b.vertical.x, b.vertical.y, b.vertical.size), (0, 40, Some([8, 1])));
        assert_eq!(b.top_left.corner, 0, "stretched whole, with no edges of its own");
        assert_eq!(b.top_left.centre, None);

        let missing =
            styles(json!({"f": {"type": "frame_style", "border": {"vertical_line": border["vertical_line"]}}}));
        let frame = FrameStyle::from_merged(&merged(&missing, "f"), &sheet()).unwrap();
        assert!(frame.look.border.is_none(), "a border without its pieces is not read");
    }

    #[test]
    fn a_frame_that_draws_a_picture_is_read_without_its_border() {
        let border = json!({"top_left_coner": {"position": [40, 40], "size": [8, 8]}});
        let s = styles(json!({"f": {"type": "frame_style", "border": border,
            "graphical_set": {"base": {"position": [0, 0], "corner_size": 8}}}}));
        let frame = FrameStyle::from_merged(&merged(&s, "f"), &sheet()).unwrap();
        assert!(frame.look.base.is_some());
        assert!(frame.look.border.is_none());
    }

    #[test]
    fn a_frame_that_draws_only_a_shadow_or_a_glow_is_read_without_its_border() {
        let border = json!({"top_left_coner": {"position": [40, 40], "size": [8, 8]}});
        for part in ["shadow", "glow"] {
            let set = json!({ part: {"position": [0, 0], "corner_size": 8} });
            let s = styles(json!({"f": {"type": "frame_style", "border": border.clone(), "graphical_set": set}}));
            let frame = FrameStyle::from_merged(&merged(&s, "f"), &sheet()).unwrap();
            assert!(frame.look.base.is_none(), "{part}: no base");
            let drawn = if part == "shadow" { frame.look.shadow.is_some() } else { frame.look.glow.is_some() };
            assert!(drawn, "{part}: the piece is read");
            assert!(frame.look.border.is_none(), "{part}: the border is not drawn over a {part}");
        }
    }

    #[test]
    fn an_arrow_set_has_its_left_end_and_its_point_at_the_right() {
        let arrow = json!({
            "center": {"position": [336, 424], "size": [1, 80]},
            "left_top": {"position": [200, 128], "size": 8},
            "left": {"position": [200, 136], "size": [8, 1]},
            "left_bottom": {"position": [200, 137], "size": 8},
            "right": {"position": [336, 424], "size": [32, 80]}
        });
        let p = piece(&arrow, &sheet()).unwrap();
        let a = p.arrow.expect("the arrow");
        assert_eq!(a.left, [[200, 128, 8, 8], [200, 136, 8, 1], [200, 137, 8, 8]]);
        assert_eq!(a.point, [336, 424, 32, 80]);
        assert_eq!(p.centre, Some([336, 424, 1, 80]), "the middle is the centre");

        let mut corners = arrow.clone();
        corners["right_top"] = json!({"position": [1, 1], "size": 8});
        assert!(piece(&corners, &sheet()).unwrap().arrow.is_none(), "a right corner makes it no arrow");
        let plain = json!({"position": [312, 744], "corner_size": 8});
        assert!(piece(&plain, &sheet()).unwrap().arrow.is_none());
    }
}
