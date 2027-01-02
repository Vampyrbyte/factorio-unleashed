//! Messages from the bridge (docs/PROTOCOL.md in unleashed-bridge, "Mod → client").
//!
//! Only what the client uses so far is typed; everything else arrives as [`ServerMsg::Other`].

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::{BlueprintGrid, BlueprintIcon, MapThing, PlannerFilter, TileMode};

/// Positions on the wire are fixed point: 1/256 tile, the engine's own resolution.
pub const FIXED_ONE: f64 = 256.0;

#[derive(Debug, Clone, Deserialize)]
pub struct Welcome {
    /// Protocol version.
    pub v: u32,
    /// The bridge mod's version.
    #[serde(default)]
    pub r#mod: String,
    pub surface: String,
    pub si: u32,
    /// The controlled character's unit number.
    pub u: u64,
    pub x: i64,
    pub y: i64,
    /// The furthest square `sub` the bridge takes, in chunks.
    #[serde(default)]
    pub sq: Option<u32>,
    /// The binary wire version the bridge sends this client, when its hello asked for binary.
    #[serde(default)]
    pub bin: Option<u8>,
    #[serde(default)]
    pub mods: std::collections::BTreeMap<String, String>,
}

/// Entity prototype: `[id, name, type, x1, y1, x2, y2, r, g, b, tile_w, tile_h]`.
/// Box = selection box (tiles, north-facing); colour = map colour.
#[derive(Debug, Clone, Deserialize)]
pub struct ProtoRow(
    pub u32,
    pub String,
    pub String,
    pub f32,
    pub f32,
    pub f32,
    pub f32,
    pub u8,
    pub u8,
    pub u8,
    pub u32,
    pub u32,
);

/// Tile prototype: `[id, name, r, g, b]` (map colour).
#[derive(Debug, Clone, Deserialize)]
pub struct TileProtoRow(pub u32, pub String, pub u8, pub u8, pub u8);

/// An item that lays a floor (`iuse`, kind "t").
#[derive(Debug, Clone, PartialEq)]
pub struct FloorItem {
    pub item: String,
    /// The tile it lays.
    pub tile: String,
    /// The other direction's tile (hazard concrete).
    pub other: Option<String>,
    /// The tile ids it may go on. The first tile (`tile`) is left out.
    pub on: Vec<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Parts<T> {
    pub part: u32,
    pub parts: u32,
    pub l: Vec<T>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChunkMsg {
    pub cx: i32,
    pub cy: i32,
    /// Run-length `[id, count, ...]`, row by row, 1024 tiles. Absent for `none` and `same`.
    #[serde(default)]
    pub tiles: Option<Vec<u32>>,
    /// The chunk isn't generated yet.
    #[serde(default)]
    pub none: bool,
    /// The chunk is unchanged since the copy the client offered.
    #[serde(default)]
    pub same: bool,
    #[serde(default)]
    pub rs: Option<u32>,
    #[serde(default)]
    pub rv: Option<u64>,
    #[serde(default)]
    pub n: Option<u32>,
}

impl ChunkMsg {
    /// Expands the run-length tiles to 1024 tile ids, row by row. `None` when there are no tiles
    /// or the runs don't add up to a chunk.
    pub fn expand_tiles(&self) -> Option<Vec<u32>> {
        let runs = self.tiles.as_ref()?;
        let mut out = Vec::with_capacity(1024);
        for pair in runs.as_chunks::<2>().0 {
            out.extend(std::iter::repeat_n(pair[0], pair[1] as usize));
        }
        (out.len() == 1024).then_some(out)
    }
}

/// An entity record: `[unit_number or 0, proto id, x, y, direction, extra?]`.
#[derive(Debug, Clone)]
pub struct EntityRecord {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    /// Factorio's 16-way direction (north 0, east 4, south 8, west 12).
    pub dir: u8,
    pub extra: Option<Value>,
}

impl EntityRecord {
    /// One record from its JSON array, or `None` when a field is missing or not a number.
    pub(crate) fn parse(v: &Value) -> Option<Self> {
        let a = v.as_array()?;
        Some(Self {
            unit: a.first()?.as_u64()?,
            proto: a.get(1)?.as_u64()? as u32,
            x: a.get(2)?.as_i64()?,
            y: a.get(3)?.as_i64()?,
            dir: a.get(4)?.as_u64()? as u8,
            extra: a.get(5).cloned(),
        })
    }
}

/// Which entity a `del` or `mnd` names: unit number (0 for trees, rocks, resources...), prototype id
/// and position (1/256 tile).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityRef {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
}

#[derive(Debug, Clone)]
pub struct EntsMsg {
    pub cx: i32,
    pub cy: i32,
    pub part: u32,
    pub parts: u32,
    pub entities: Vec<EntityRecord>,
}

/// The controlled character (`me`).
#[derive(Debug, Clone, Deserialize)]
pub struct Me {
    pub u: u64,
    pub x: i64,
    pub y: i64,
    #[serde(default)]
    pub d: u8,
    /// 1 while walking.
    #[serde(default)]
    pub w: u8,
    /// An angled walk's angle, thousandths of a turn (only while walking at an angle).
    #[serde(default)]
    pub a: Option<i64>,
    /// 1 while shooting.
    #[serde(default)]
    pub sh: u8,
    /// Mining progress 0-100, only while mining.
    #[serde(default)]
    pub m: Option<u32>,
    /// The vehicle the character sits in (its unit number); `x`, `y` are then the vehicle's.
    #[serde(default)]
    pub v: Option<u64>,
    /// The vehicle's speed, thousandths of a tile per tick (negative in reverse).
    #[serde(default)]
    pub vs: Option<i64>,
    /// While mining: the mined entity's position (1/256 tile).
    #[serde(default)]
    pub mx: Option<i64>,
    #[serde(default)]
    pub my: Option<i64>,
    /// 1 while mining something that swings the character's tool (ore, trees, rocks).
    #[serde(default)]
    pub tl: u8,
    /// The character's health and its maximum (`hp`, `mhp`), when the bridge sends them.
    #[serde(default)]
    pub hp: Option<u32>,
    #[serde(default)]
    pub mhp: Option<u32>,
}

/// The character tab (`cinfo`): multipliers in thousandths, distances in tenths of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Default)]
pub struct CharInfo {
    /// Running speed, thousandths of normal.
    #[serde(default)]
    pub run: i64,
    /// Equipment's movement bonus, thousandths.
    #[serde(default)]
    pub eqmv: i64,
    /// Mining speed, thousandths of normal.
    #[serde(default)]
    pub mine: i64,
    /// Reach, tenths of a tile.
    #[serde(default)]
    pub reach: i64,
    /// Reach for resources, tenths of a tile.
    #[serde(default)]
    pub rreach: i64,
    /// Pick-up distance, tenths of a tile.
    #[serde(default)]
    pub pick: i64,
    /// Build distance, tenths of a tile.
    #[serde(default)]
    pub build: i64,
}

/// The character's guns (`guns`): one slot per gun slot, the selected one (1-based) and, in a vehicle,
/// the vehicle's unit number.
#[derive(Debug, Clone, PartialEq)]
pub struct Guns {
    pub selected: u32,
    pub slots: Vec<GunSlot>,
    /// The vehicle's unit number when the guns are a vehicle's (`v`); None on foot.
    pub vehicle: Option<u64>,
}

/// One gun slot: the gun's name and the ammo in its ammo slot ("" and 0 when empty).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GunSlot {
    pub gun: String,
    pub ammo: String,
    /// The magazines in the ammo slot.
    pub magazines: u32,
    /// Rounds left in the magazine in use.
    pub rounds: u32,
    /// Rounds a full magazine holds.
    pub magazine_size: u32,
}

/// What a stack holds: its item's prototype name and its quality. A stack is the same as another only when both
/// are the same. `None` quality is normal, the game's default: the bridge sends `""` or `"normal"` for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId {
    name: String,
    quality: Option<String>,
}

impl ItemId {
    /// The item `name` of quality `quality` (`""` and `"normal"` both mean normal).
    pub fn new(name: &str, quality: &str) -> Self {
        let quality = (!is_normal_quality(quality)).then(|| quality.to_string());
        Self { name: name.to_string(), quality }
    }

    /// The item `name` of normal quality.
    pub fn normal(name: &str) -> Self {
        Self { name: name.to_string(), quality: None }
    }

    /// The item's prototype name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the item is of normal quality.
    pub fn is_normal(&self) -> bool {
        self.quality.is_none()
    }

    /// The quality's name, None for normal.
    pub fn quality(&self) -> Option<&str> {
        self.quality.as_deref()
    }
}

impl std::fmt::Display for ItemId {
    /// The name, and `name (quality)` when the item is not normal.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.quality {
            Some(quality) => write!(f, "{} ({quality})", self.name),
            None => f.write_str(&self.name),
        }
    }
}

/// Whether a quality name on the wire means normal (`""` or `"normal"`).
pub fn is_normal_quality(quality: &str) -> bool {
    quality.is_empty() || quality == "normal"
}

/// One inventory's slots as `slots` gives them: `Some((item, count))` for a stack, None for an empty slot.
pub type SlotList = Vec<Option<(ItemId, u32)>>;

/// The open machine screen (`gui`): the entity's unit, prototype id and kind (`container` for a chest...), its
/// status (`status`, None when the bridge gives none), its inventories by role (`slots`, each as `slots` gives its
/// list), and the limit on its slots (`bar`: how many machines may use; the slot count when none is set).
/// `closed` with the unit `u`: the screen of that unit was closed, and the other fields are left out.
///
/// The machine fields (every one absent or empty when the bridge doesn't send it): `recipe` (`recipe`, the current
/// recipe's name), `fixed` (`fixed`: the recipe can't be changed), `craft` (`rd`: the recipe's ingredients,
/// products and seconds), `previous` (`rp`: a furnace's last recipe while it has none), `progress` (`pr` for a
/// crafter, else a drill's `mp`, thousandths), `rate` (`ps`: thousandths of a craft a second of game time),
/// `bonus` (`pb` with `bp`: the productivity bonus and its progress, thousandths), `burning` (`bn`: the fuel left
/// in the burning item, thousandths), `target` (`mt`: a drill's mined entity), `yield_rate` (`mr`: a fluid
/// resource's yield, hundredths a second), `fluids` (`fb`: each box's fluid and amount), `packs` (`ld`: each
/// slot's pack durability left, thousandths), `recipes` (`rl` with `rg`: the recipes the machine can make) and
/// `lab` (`li`: the packs a lab takes), `temperature` (`tc`: a reactor's or heat boiler's, hundredths of a degree) and
/// `guns` (a vehicle's gun items, in the order of its ammo slots).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuiState {
    pub unit: u64,
    pub proto: u32,
    pub kind: String,
    pub status: Option<String>,
    pub slots: Vec<(String, SlotList)>,
    pub bar: Option<u32>,
    pub closed: bool,
    pub recipe: Option<String>,
    pub fixed: bool,
    pub craft: Option<Craft>,
    pub previous: Option<String>,
    pub progress: Option<u32>,
    pub rate: Option<u32>,
    pub bonus: Option<(u32, u32)>,
    pub burning: Option<u32>,
    pub target: Option<String>,
    pub yield_rate: Option<u32>,
    pub fluids: Vec<(String, u32)>,
    pub packs: Vec<(u32, u32)>,
    pub recipes: Option<Vec<Recipe>>,
    pub lab: Option<Vec<String>>,
    /// The temperature in hundredths of a degree (`tc`): a reactor's or a heat boiler's.
    pub temperature: Option<u32>,
    /// A vehicle's gun items, in the order of its ammo slots (`guns`).
    pub guns: Vec<String>,
    /// An inserter's settings (`ins`), for its window.
    pub inserter: Option<InserterSettings>,
    /// A splitter's settings (`spl`), for its window.
    pub splitter: Option<SplitterSettings>,
    /// A turret's priority targets and whether it shoots only at those (`tgt`), for its window.
    pub targets: Option<TurretTargets>,
    /// A pump's fluid filter (`pf`: the fluid's name, "" for none), for its window.
    pub pump_filter: Option<String>,
    /// A storage tank's or pipe's fluid and pipeline (`tk`), for its window.
    pub tank: Option<TankState>,
    /// Whether a vehicle has an equipment grid (`veh`'s `grid`): its window has the equipment button.
    pub has_grid: bool,
    /// A vehicle's logistics (`lc` with `on`): its switch, trash unrequested, sections and the force's groups. Chests'
    /// `lc` is not read here.
    pub logistics: Option<Logistics>,
}

/// A vehicle's logistics (`lc`): whether its requests are on, whether unrequested items go to its trash, its logistic
/// sections, and the force's logistic groups as `(name, number of sections)`. The groups come only with the lists (every
/// tenth state and after a command that may change them), so they are None when not sent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Logistics {
    pub on: bool,
    pub trash_unrequested: bool,
    pub sections: Vec<Section>,
    pub groups: Option<Vec<(String, u32)>>,
}

/// One logistic section (`sec`): its index (1-based), its group (`""` for none), whether it is active, its multiplier,
/// whether it can be edited (`manual`) and its requests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    pub index: u32,
    pub group: String,
    pub active: bool,
    pub multiplier: f64,
    pub manual: bool,
    pub requests: Vec<Request>,
}

/// One request of a section (`f`): the slot it is in (1-based), its item, its quality (`""` for any quality), its
/// comparator (`"="` when the row has none), its minimum and its maximum (None: no maximum).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub slot: u32,
    pub item: String,
    pub quality: String,
    pub comparator: String,
    pub min: u32,
    pub max: Option<u32>,
}

/// A quality of the game (`quals`): its name, its level (the lowest is first in the list) and whether the force has
/// unlocked it. Hidden qualities are not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityInfo {
    pub name: String,
    pub level: u32,
    pub unlocked: bool,
}

/// An electric pole in a quality above normal (`pq`): its prototype id, the quality's name, how far its copper
/// wires reach and how far its supply area reaches (tiles, from its centre).
#[derive(Debug, Clone, PartialEq)]
pub struct PoleQuality {
    pub proto: u32,
    pub quality: String,
    pub wire: f64,
    pub supply: f64,
}

/// A storage tank's or pipe's fluid (`tk`): the fluid its window shows and the amount in the entity and its pipeline.
/// Amounts are in thousandths; `temperature` is in tenths of a degree (absent for a filter or none); `system` is the
/// fluid system's contents, the most first (absent when Factorio's walk gave up).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TankState {
    pub fluid: String,
    pub amount: u64,
    pub capacity: u64,
    pub temperature: Option<i32>,
    pub pipeline: u64,
    pub pipeline_capacity: u64,
    pub system: Option<Vec<(String, u64)>>,
}

/// An equipment grid (`eq`): a vehicle's (`vehicle`, `kind` "veh") or the character's armour's. `w` and `h` are 0
/// without a grid. Amounts are in whole units (`battery` in joules, `solar` in watts, `movement` in thousandths).
/// `logistics` is the owner's logistics-while-moving switch (absent when it has none), `roboport_on` the personal
/// roboports' (absent when the owner can't have them) and `roboport` the owner's robots and charging spots (absent
/// without a roboport and a logistic cell).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grid {
    pub vehicle: bool,
    pub unit: u64,
    pub w: u32,
    pub h: u32,
    pub list: Vec<Equipped>,
    pub max_shield: u64,
    pub battery: u64,
    pub solar: u64,
    pub movement: i64,
    pub movement_on: bool,
    pub logistics: Option<bool>,
    pub roboport_on: Option<bool>,
    pub roboport: Option<Roboport>,
}

/// One piece of equipment in a grid (`l`): its name, its top left cell, its size in cells and its quality. A ghost
/// is planned, not there yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Equipped {
    pub name: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// The piece's quality name as the bridge sends it (`normal` for normal).
    pub quality: String,
    pub ghost: bool,
}

/// A grid's roboports (`rp`): the robots out and their limit, the charging spots and the construction area's side
/// in tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Roboport {
    pub out: u32,
    pub limit: u32,
    pub spots: u32,
    pub side: u32,
}

/// A machine's recipe as its window shows it (`rd`): the ingredients and products (averaged, as `rdet`'s are) and the
/// crafting time in seconds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Craft {
    pub ingredients: Vec<Part>,
    pub products: Vec<Part>,
    pub seconds: f64,
}

/// A splitter's or a priority's side: `left`, `none` or `right`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    None,
    Right,
}

impl Side {
    /// The side's protocol name.
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::None => "none",
            Side::Right => "right",
        }
    }

    /// The side of a protocol name. An unknown name is `None`.
    fn of(text: &str) -> Side {
        match text {
            "left" => Side::Left,
            "right" => Side::Right,
            _ => Side::None,
        }
    }
}

/// An inserter's settings (`ins`): its hand, its filter slots, whether the filters are used and are a blacklist, its
/// hand size override and the most it can be set to.
#[derive(Debug, Clone, PartialEq)]
pub struct InserterSettings {
    /// What the hand holds: an item and its count (None when empty).
    pub hand: Option<(String, u32)>,
    /// The filter items, one for each filter slot (`""` for none).
    pub filters: Vec<String>,
    /// Each filter's quality and comparator (`fq`), one for each filter slot; None for normal with "=", and for no
    /// filter. `("", "")` is any quality.
    pub filter_quality: Vec<Option<(String, String)>>,
    pub use_filters: bool,
    pub blacklist: bool,
    /// The hand size override (`st`): 0 when it is off.
    pub size: u32,
    /// The largest hand size (at least 1).
    pub max: u32,
}

/// A splitter's settings (`spl`): its input and output priorities and its filter item (`""` for none).
#[derive(Debug, Clone, PartialEq)]
pub struct SplitterSettings {
    pub input: Side,
    pub output: Side,
    pub filter: String,
    /// The filter's quality and comparator (`fq`): None for normal with "=", and for no filter.
    pub filter_quality: Option<(String, String)>,
}

/// A filter's quality and comparator as the wire has them (`[quality, comparator]`, as `fq` gives per slot), for the
/// filter whose item is `item`. None for a 0 (no filter), for anything malformed, and for the normal quality with "="
/// when the filter has an item. A filter with no item is its quality alone, so the normal quality with "=" is kept
/// for it.
fn filter_spec(v: &Value, item: &str) -> Option<(String, String)> {
    let a = v.as_array()?;
    let quality = a.first()?.as_str()?.to_string();
    let comparator = a.get(1)?.as_str()?.to_string();
    (item.is_empty() || quality != "normal" || comparator != "=").then_some((quality, comparator))
}

/// A turret's priority targets (`tgt`): the entity names it shoots first, in order, and whether it shoots only at
/// those (`ignore`: the unlisted targets are ignored).
#[derive(Debug, Clone, PartialEq)]
pub struct TurretTargets {
    pub list: Vec<String>,
    pub ignore: bool,
}

/// A moving entity (`mv`): `[unit, proto, x, y, orientation?]`.
#[derive(Debug, Clone)]
pub struct Mover {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    /// Thousandths of a turn, clockwise from north.
    pub orientation: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SurfaceMsg {
    pub surface: String,
    pub si: u32,
    pub x: i64,
    pub y: i64,
}

/// The time of day (`sky`, once a second).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
    /// 0 noon, 0.5 midnight.
    pub daytime: f32,
    /// 0 in daylight, up to about 0.85 at night (`LuaSurface.darkness`).
    pub darkness: f32,
}

/// A surface's day/night cycle, from `planet` (the parts lighting uses), as fractions of a day.
#[derive(Debug, Clone, PartialEq)]
pub struct DayCycle {
    /// The planet's name (`space` on a platform).
    pub planet: String,
    pub always_day: bool,
    pub min_brightness: f32,
    pub dusk: f32,
    pub evening: f32,
    pub morning: f32,
    pub dawn: f32,
}

impl Default for DayCycle {
    /// Factorio's defaults for a surface.
    fn default() -> Self {
        Self {
            planet: String::new(),
            always_day: false,
            min_brightness: 0.15,
            dusk: 0.25,
            evening: 0.45,
            morning: 0.55,
            dawn: 0.75,
        }
    }
}

impl DayCycle {
    fn parse(v: &Value) -> Self {
        let d = Self::default();
        let frac = |k: &str, default: f32| v.get(k).and_then(Value::as_f64).map_or(default, |t| t as f32 / 1000.0);
        Self {
            planet: v.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
            always_day: v.get("always").and_then(Value::as_u64) == Some(1),
            min_brightness: frac("mb", d.min_brightness),
            dusk: frac("dusk", d.dusk),
            evening: frac("evening", d.evening),
            morning: frac("morning", d.morning),
            dawn: frac("dawn", d.dawn),
        }
    }

    /// The darkness at `daytime` (for a time of day the bridge didn't send): none from dawn to
    /// dusk, falling linearly to the minimum brightness by the evening and back from the morning.
    pub fn darkness(&self, daytime: f32) -> f32 {
        if self.always_day {
            return 0.0;
        }
        let t = daytime.rem_euclid(1.0);
        let night = 1.0 - self.min_brightness;
        let ramp = |a: f32, b: f32| if b > a { ((t - a) / (b - a)).clamp(0.0, 1.0) } else { 1.0 };
        if t < self.dusk || t >= self.dawn {
            0.0
        } else if t < self.evening {
            night * ramp(self.dusk, self.evening)
        } else if t < self.morning {
            night
        } else {
            night * (1.0 - ramp(self.morning, self.dawn))
        }
    }
}

/// Entity states (`st`): flat `[unit, value, ...]` lists.
#[derive(Debug, Clone, Default)]
pub struct States {
    /// `l`: machines that started (1) or stopped (0) working; other values for signals, gates...
    pub states: Vec<(u64, i64)>,
    /// `lc`: the colour a lit lamp shows, `0xRRGGBB`, or -1 for plain white.
    pub lamp_colours: Vec<(u64, i64)>,
    /// `ao`: whether a lit lamp is set to Always on.
    pub always_on: Vec<(u64, bool)>,
}

impl States {
    fn parse(v: &Value) -> Self {
        let pairs = |k: &str| -> Vec<(u64, i64)> {
            let Some(list) = v.get(k).and_then(Value::as_array) else { return Vec::new() };
            list.as_chunks::<2>().0.iter().filter_map(|[u, s]| Some((u.as_u64()?, s.as_i64()?))).collect()
        };
        Self {
            states: pairs("l"),
            lamp_colours: pairs("lc"),
            always_on: pairs("ao").into_iter().map(|(u, a)| (u, a == 1)).collect(),
        }
    }
}

/// `iprotos` / `dprotos`: prototype ids and names, in parts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NamedProtos {
    pub part: u32,
    pub parts: u32,
    /// `(id, name)`.
    pub list: Vec<(u32, String)>,
}

/// One decorative: its prototype id, the tile within its chunk (0-31) and its amount (1-255).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decorative {
    pub id: u32,
    pub x: u8,
    pub y: u8,
    pub amount: u8,
}

/// `dec`: a chunk's decoratives (part `part` of `parts`; the first part replaces the chunk's list).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecorativesMsg {
    pub cx: i32,
    pub cy: i32,
    pub part: u32,
    pub parts: u32,
    pub list: Vec<Decorative>,
}

/// One `ie` record: `kind` 1 picked, 2 dropped, 3 status, 4 sync, 5 gone, 6 placed, 7 set off.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandEvent {
    pub kind: u8,
    pub unit: u64,
    pub tick: u64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
    /// The hand's position, 1/256 tile.
    pub hand: [i64; 2],
    pub belt: u64,
}

/// `pku`: what F (the bridge's character's `pickup`) took on tick `tick`, nearest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PickedUp {
    pub tick: u64,
    pub items: Vec<PickedItem>,
}

/// An item lying on the ground (`gi`): its `iprotos` id and where it lies, 1/256 tile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundItem {
    pub item: u32,
    pub at: [i64; 2],
}

/// One item `pku` took: off a belt's lane (`key`, the lane's item `uid`), or off the ground (`key` 0).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PickedItem {
    /// The item's `iprotos` id.
    pub item: u32,
    /// How many the character got.
    pub count: u32,
    /// Where it was on the tick, 1/256 tile.
    pub at: [i64; 2],
    pub key: i64,
    pub uid: u64,
    /// How many stayed where it was (0: all taken).
    pub left: u32,
}

/// `bs` `lm`: one lane's shape.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneMeta {
    pub key: i64,
    pub kind: u8,
    pub length: i32,
    pub step: i32,
    /// Line positions 0 (exit end), length / 2 and length (entry end) on the map.
    pub points: [[i64; 2]; 3],
    pub extra: i64,
    pub next: i64,
}

/// `bs` `sl`: one item of a lane read in full.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneItem {
    pub uid: u64,
    pub item: u32,
    pub pos: i32,
    pub stack: u8,
}

/// `bs` `sl`: every item on one lane at `tick`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneRead {
    pub key: i64,
    pub tick: u64,
    pub items: Vec<LaneItem>,
}

/// `bs` `ew`: a lane leading out, its front item and where it was at `tick`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneWall {
    pub key: i64,
    pub tick: u64,
    pub uid: u64,
    pub pos: i32,
}

/// `bs` `pc`: a drift check (front and back -1 when empty).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneCheck {
    pub key: i64,
    pub tick: u64,
    pub count: u32,
    pub front: i32,
    pub back: i32,
}

/// `bs` `sx`: a splitter crossing hint.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SplitHint {
    pub unit: u64,
    pub side: u8,
    pub tick: u64,
    pub out: [u64; 2],
    pub inputs: [u64; 2],
}

/// `bs` `la`: a loader lane's state. `active` 1 when the loader moves items on that lane now; `item`
/// and `stack` are what an output loader puts next (0 otherwise).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoaderState {
    pub key: i64,
    pub active: bool,
    pub item: u32,
    pub stack: u8,
}

/// `bs`: one part of a belt simulation update.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BeltSimMsg {
    pub part: u32,
    pub parts: u32,
    /// `p`: ticks between updates.
    pub period: Option<u32>,
    /// `fx`, `fy`, `fr`: the simulated square's centre (1/256 tile) and half side (tiles).
    pub square: Option<([i64; 2], u32)>,
    pub meta: Vec<LaneMeta>,
    pub reads: Vec<LaneRead>,
    pub walls: Vec<LaneWall>,
    /// `sh`: (key, tick).
    pub holds: Vec<(i64, u64)>,
    pub checks: Vec<LaneCheck>,
    /// `pu`: (key, front uid, back uid).
    pub packed: Vec<(i64, u64, u64)>,
    /// `dl`.
    pub dropped: Vec<i64>,
    /// `of`: (belt unit, switched off).
    pub switched: Vec<(u64, bool)>,
    pub hints: Vec<SplitHint>,
    /// `la`: each loader lane's state, sent when it changes.
    pub loaders: Vec<LoaderState>,
}

/// A hand-craftable recipe (`rdet`): its name, crafting time in seconds, its group, subgroup and order (as the
/// bridge sends them, text compared in byte order), and its ingredients and products. Its categories are not kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub name: String,
    pub energy: f64,
    pub group: String,
    pub group_order: String,
    pub subgroup: String,
    pub subgroup_order: String,
    pub order: String,
    pub ingredients: Vec<Part>,
    pub products: Vec<Part>,
}

/// An ingredient or a product of a recipe (`[type, name, amount]`): a fluid when `fluid`, else an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub fluid: bool,
    pub name: String,
    pub amount: f64,
}

/// One entry of the crafting queue (`cq`): its index (what a cancel names), the recipe, how many are queued, and
/// whether it is a prerequisite of a later entry.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueEntry {
    pub index: u32,
    pub recipe: String,
    pub count: u32,
    pub prerequisite: bool,
}

/// An item in Alt mode's contents (`ac`, `am`, `af`): its name, and its quality when it isn't normal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltItem {
    pub name: String,
    /// The quality's name; None for the normal quality.
    pub quality: Option<String>,
}

/// A filter of an inserter, loader or splitter as Alt mode's views give it: an item, a quality alone (`name` ""),
/// or an item in a quality. `quality` is None for the normal quality (a plain name) and `Some("")` for any quality.
/// `comparator` is "=" for a plain name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltFilter {
    pub name: String,
    pub quality: Option<String>,
    pub comparator: String,
}

/// What a building shows as its own icons in Alt mode (`extra.av`, `avu`).
#[derive(Debug, Clone, PartialEq)]
pub enum AltView {
    /// A crafting machine's or furnace's recipe, with its quality when it isn't normal.
    Recipe { recipe: String, quality: Option<String> },
    /// An inserter's or loader's filters, a blacklist when `blacklist`. An empty list is a whitelist with none.
    Filters { filters: Vec<AltFilter>, blacklist: bool },
    /// A splitter's or lane splitter's filter (None for none) and its input and output priorities (`None` for none).
    Splitter { filter: Option<AltFilter>, input: Side, output: Side },
    /// A pump's filter fluid.
    Pump { fluid: String },
}

/// One row of small icons Alt mode draws for a building's inventory, from an `eprops` overlay's `isq`. `kind` is
/// 'm' (modules), 'l' (a lab's packs) or 'a' (an ammo turret's ammunition). The place of the icons is in tiles from
/// the building's centre (y south): `shift`, `scale` the side of each, `per_row` icons a row and `max_rows` rows,
/// `separation` the step between icons (a factor of `scale`) and `lift` added to the first row when there are several.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AltRow {
    pub kind: char,
    pub shift: [f64; 2],
    pub scale: f64,
    pub per_row: u32,
    pub max_rows: u32,
    pub separation: f64,
    pub lift: f64,
}

/// A machine's inventory as Alt mode draws it (`am`): its module slots and its second list (a lab's packs, an ammo
/// turret's ammunition), each slot None when empty. Both lists empty when there is nothing to show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AltMachine {
    pub modules: Vec<Option<AltItem>>,
    pub others: Vec<Option<AltItem>>,
}

impl AltMachine {
    /// True when no slot holds anything.
    pub fn is_empty(&self) -> bool {
        self.modules.iter().chain(&self.others).all(Option::is_none)
    }
}

/// One chunk's chart (`chart`), the answer to `Command::Map`: the chunk, its surface (`si`) and what the answer says.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub cx: i32,
    pub cy: i32,
    pub surface: u32,
    pub part: ChartPart,
    /// The train stops of `ov` (`["s", x, y, name]`), positions in tiles. None when the chart was made without them (its
    /// `lay` has no "s"), which says nothing of the stops there.
    pub stops: Option<Vec<(f64, f64, String)>>,
}

/// The surface's map tags (`tags`), the answer to a `map` that asked for them, or a tag change in the game.
#[derive(Debug, Clone, PartialEq)]
pub struct Tags {
    pub surface: u32,
    pub list: Vec<Tag>,
}

/// One map tag: its number, its place in tiles, its text and its icon (`(type, name)`, e.g. `("item", "iron-plate")`).
/// The icon is None when the tag has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub icon: Option<(String, String)>,
}

/// What a chunk's chart answer says.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartPart {
    /// Not charted (`n` 0): the client forgets the chunk.
    Uncharted,
    /// The chart is the one the client holds under `stamp` (`same`); `visible` is whether the chunk is seen now.
    Same { stamp: u64, visible: bool },
    /// A new picture (`z`, base64 of a zlib stream, see `chart::unpack`) under `stamp` (`st`).
    Picture { stamp: u64, visible: bool, packed: String },
}

#[derive(Debug, Clone)]
pub enum ServerMsg {
    Welcome(Welcome),
    /// `shot`: one round from a character (`unit`), with its gun and ammo, at the target (1/256 tiles).
    Shot(Shot),
    /// `pj`: what is in flight, the explosions the game reports and the projectiles that ended.
    Flying(Flying),
    Protos(Parts<ProtoRow>),
    TileProtos(Parts<TileProtoRow>),
    /// `iuse`: what items do besides building their entity, part by part: the items that lay a floor
    /// (kind "t", `floors`) and the repair tools (kind "h", `repair_tools`, by item name). The other kinds
    /// are not read here.
    ItemUses {
        part: u32,
        parts: u32,
        floors: Vec<FloorItem>,
        repair_tools: Vec<String>,
    },
    Ready,
    Chunk(ChunkMsg),
    /// `tiles`: tiles that changed, as `(x, y, tile id)` in map tiles.
    Tiles(Vec<(i32, i32, u32)>),
    Ents(EntsMsg),
    /// `add`: a new entity.
    Added(EntityRecord),
    /// `upd`: an entity changed (turned, rewired, repainted...): its whole record again.
    Updated(EntityRecord),
    /// `del`: an entity went.
    Removed(EntityRef),
    /// `mnd`: the character's hand mining finished; `gone` when the entity went with it.
    Mined {
        target: EntityRef,
        gone: bool,
    },
    Me(Me),
    /// `dead`: the controlled character died. `left`: ticks until it respawns by itself (0: it waits for
    /// the Respawn button). `at`: where the character lay, in 1/256 tiles, when the bridge knows it.
    Dead {
        left: u32,
        at: Option<[i64; 2]>,
    },
    /// `cinfo`: the character tab (speed multipliers, reach).
    CharInfo(CharInfo),
    /// `eq`: an equipment grid, the vehicle's or the character's (see [`Grid`]).
    Equipment(Grid),
    /// `mv`: one part of a round of movers. `period` is the ticks between rounds (`p`, 2 when
    /// absent or 0).
    Movers {
        part: u32,
        parts: u32,
        period: u32,
        movers: Vec<Mover>,
    },
    Surface(SurfaceMsg),
    Sky(Sky),
    Planet(DayCycle),
    /// `quals`: the qualities, lowest level first (hidden ones left out).
    Qualities(Vec<QualityInfo>),
    States(States),
    /// `u.sp`: crafting machines' current crafting speed (modules and beacons included), as
    /// `(unit, speed)`.
    Speeds(Vec<(u64, f32)>),
    /// `iprotos`: item prototype ids and names.
    ItemProtos(NamedProtos),
    /// `dprotos`: decorative prototype ids and names.
    DecorativeProtos(NamedProtos),
    /// `dec`: one chunk's decoratives.
    Decoratives(DecorativesMsg),
    /// `ie`: inserter hand events.
    HandEvents(Vec<HandEvent>),
    /// `pku`: what the bridge's character picked up (F) on one tick.
    PickedUp(PickedUp),
    /// `fst`: after a fast transfer that put items in, how many of the hand's stack are left for the
    /// drag `drag` (see `Command::Fast`).
    FastLeft {
        drag: u32,
        left: u32,
    },
    /// `gi`: one part of an update of the items lying on the ground round the focus. `part` counts from 1 of
    /// `parts`; each update replaces the last.
    GroundItems {
        part: u32,
        parts: u32,
        items: Vec<GroundItem>,
    },
    /// `hp`: one part of a round of damaged entities near the focus, as `(unit, health in thousandths)`.
    /// Entities at full health are left out; each complete round replaces the last.
    Health {
        part: u32,
        parts: u32,
        list: Vec<(u64, u16)>,
    },
    /// `bs`: one part of a belt simulation update.
    BeltSim(Box<BeltSimMsg>),
    /// `u.ss`: each machine's status, as `(unit, status)`.
    Statuses(Vec<(u64, u8)>),
    /// `u.md`: each machine's module item ids, as `(unit, modules)`.
    Modules(Vec<(u64, Vec<u32>)>),
    /// `u.wd`: the wind's speed (tiles per tick) and the way it blows towards (turns, 0 north,
    /// clockwise).
    Wind {
        speed: f32,
        orientation: f32,
    },
    /// `qb`: the quickbar: the active page (1-10) and its 100 slots' item names ("" empty). `pages` is each
    /// row's page (1-10, the top row first, four rows); a row the bridge doesn't give is the page after the one
    /// above, from `p` for the top row.
    /// `qb`: the page, each row's page, and each slot's item (None for an empty slot), with the quality from `lq`.
    Quickbar {
        page: u32,
        pages: Vec<u32>,
        items: Vec<Option<ItemId>>,
    },
    /// `slots`: the main inventory's slots in order (None empty), when the message has `main`; the trash slots
    /// the same when it has `trash`; and the main inventory's slot filters (`fl`: slot, item and quality), empty when
    /// there are none. `numbers` (`num`) has the game's own number of each blueprint, planner and book in the main
    /// inventory, `(slot 1-based, number)`: it stays the item's when the inventory is sorted.
    Slots {
        main: Option<Vec<Option<(ItemId, u32)>>>,
        trash: Option<Vec<Option<(ItemId, u32)>>>,
        filters: Vec<(u32, ItemId)>,
        numbers: Vec<(u32, u64)>,
    },
    /// `rdet`: one part of the hand-craftable recipes, `part` counting from 1 of `parts`.
    RecipeDetails {
        part: u32,
        parts: u32,
        recipes: Vec<Recipe>,
    },
    /// `craftable`: how many of each recipe the character could craft now (non-zero only), as `(recipe, count)`.
    Craftable(Vec<(String, u32)>),
    /// `cq`: the crafting queue, and the progress of its first entry in thousandths.
    CraftQueue {
        progress: u32,
        entries: Vec<QueueEntry>,
    },
    /// `rs`: the technology being researched (`cur`, None for `""`) and its progress in thousandths (`pr`).
    Research {
        current: Option<String>,
        progress: u32,
    },
    /// `guns`: the character's guns and their ammo (a vehicle's, when it sits in one).
    Guns(Guns),
    /// `gui`: the open machine screen, or its closing (see [`GuiState`]).
    Gui(Box<GuiState>),
    /// `msg`: a line the bridge has for the player (why a mine was refused...).
    Notice(String),
    /// `hist`: the bridge remembers an action (building, mining...) as `id`, for undo and redo (`Command::Undo`).
    History {
        id: u32,
    },
    /// `pwr`: the answer to `Command::PoleWires`: the request's `id`, the snapped spot (1/256 tiles)
    /// and the unit numbers of the poles a pole there would wire to (none when the spot is blocked).
    PoleWires {
        id: u32,
        x: i64,
        y: i64,
        units: Vec<u64>,
    },
    /// `pq`: the electric poles in the qualities above normal, with their wire reach and supply area. Sent once
    /// per load, after `eprops`; empty without such qualities.
    PoleQualities(Vec<PoleQuality>),
    /// `eprops`: the rows of small icons Alt mode draws for each prototype's inventories, by prototype id (only the
    /// entries whose overlay has an `isq`).
    EntityProps(Vec<(u32, Vec<AltRow>)>),
    /// `avu`: Alt mode's views that changed, by unit. None: the building shows none now.
    AltViews(Vec<(u64, Option<AltView>)>),
    /// `ac`: each chest's items, most first, of the Alt-mode count `g`. Empty: it has none now.
    AltChests {
        g: u32,
        rows: Vec<(u64, Vec<AltItem>)>,
    },
    /// `am`: each machine's module slots and second list, of the Alt-mode count `g`.
    AltSlots {
        g: u32,
        rows: Vec<(u64, AltMachine)>,
    },
    /// `af`: each storage tank's fluid, of the Alt-mode count `g`. None: it is empty now.
    AltFluids {
        g: u32,
        rows: Vec<(u64, Option<String>)>,
    },
    /// `clip`: what the copy tool copied (the answer to `copy`); empty when nothing was copied.
    Clip(Box<Clip>),
    /// `bkw`: a book window's contents, the answer to `bk_open` and the other book commands, in one or more parts (see
    /// [`BookPart`]). Boxed: it is large.
    Book(Box<BookPart>),
    /// `bpw`: the blueprint window's contents, the answer to `bp_open` (see [`BlueprintInfo`]). Boxed: it is large.
    BlueprintInfo(Box<BlueprintInfo>),
    /// `bp_ok`: the answer to a blueprint window's save, copy or new contents (see [`BlueprintOk`]).
    BlueprintOk(BlueprintOk),
    /// `bp`: one part of the exchange string answered to `bp_get` (see [`BlueprintStringPart`]). Boxed: it can be long.
    BlueprintString(Box<BlueprintStringPart>),
    /// `plw`: a planner window's contents, the answer to `pl_open` and to every `pl_set` (see [`PlannerInfo`]).
    /// Boxed: it is large.
    PlannerInfo(Box<PlannerInfo>),
    /// `chart`: the game's own chart of one chunk, the answer to `Command::Map` (see [`Chart`]).
    Chart(Chart),
    /// `tags`: every map tag on a surface (see [`Tags`]).
    Tags(Tags),
    /// A message type the client doesn't handle yet.
    Other(String),
}

/// What the copy tool holds (`clip`): the copied entities and tiles, at places relative to the copy's middle, and
/// the footprint in whole tiles (`[0, 0]` when there is none).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clip {
    pub entities: Vec<ClipEntity>,
    pub tiles: Vec<ClipTile>,
    pub size: [u32; 2],
    /// Which part of the copy this message is, from 1 (`p`), and how many parts there are (`n`). A big copy comes in
    /// several messages; the `size` is in the first.
    pub part: u32,
    pub parts: u32,
    /// The main slot of the blueprint it is a copy of (`i`: -1 the library stack), when it answers a blueprint's
    /// look or a new blueprint. None for the clipboard's copy.
    pub slot: Option<i32>,
    /// The entity numbers of the copy's entities (`en`), in the order of `entities`, and the places in the blueprint's
    /// tiles (1 based, `tn`) of its tiles, in the order of `tiles`. Empty when the message has none.
    pub numbers: Vec<u32>,
    pub tile_numbers: Vec<u32>,
    /// The blueprint's origin (`o`, fixed) seen from the middle of its contents, in the first part; `[0, 0]` when
    /// missing. The grid is the blueprint's snap to grid (`snap`, `abs`, `pos`), in the first part, or None.
    pub origin: [i64; 2],
    pub grid: Option<BlueprintGrid>,
    /// What the hand holds now, as `b` says it (see [`HeldPage`]). None when the message has no `b`, or an unknown one.
    pub held: Option<HeldPage>,
    /// Whether the stack the hand holds from is a book (`bk` 1): its page is what `held` describes.
    pub book: bool,
}

/// What the hand holds after a book's page was looked at, taken or put (`b` of `clip`). `Blueprint` has the page's
/// contents in the copy; `Empty` is an empty book or blueprint; `Gone` is nothing in the library stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldPage {
    Blueprint,
    Deconstruction,
    Upgrade,
    Empty,
    Gone,
}

/// One part of a book window's contents (`bkw`). `missing` (`no`) when there is no book at the path; then nothing
/// else is set. The name, description, icons, active place and size come in part 1; every part has its `pages`. `part`
/// is the part's number from 1 and `parts` the count of parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookPart {
    pub q: u32,
    pub slot: i32,
    pub missing: bool,
    pub name: String,
    pub text: String,
    pub icons: Vec<BlueprintIcon>,
    /// The active place (`a`), 0 when none.
    pub active: u32,
    /// The places in use: the last place a page holds (`size`).
    pub size: u32,
    pub pages: Vec<BookPage>,
    pub part: u32,
    pub parts: u32,
}

/// One page of a book: its place (from 1), its item, its label, its description (at most 200 bytes), its icons, and
/// `set`, false for a blueprint with nothing in it. A page without icons of its own has those of the active page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookPage {
    pub place: u32,
    pub item: String,
    pub label: String,
    pub text: String,
    pub icons: Vec<BlueprintIcon>,
    pub set: bool,
}

/// What the blueprint window shows (`bpw`, the answer to `bp_open`). `missing` (`no`) when the slot holds no blueprint.
/// `entity_items` are `(prototype id, item, count)` for each entity prototype, `tile_items` `(tile name, item, count)`
/// for each tile prototype, and `modules` `(entity number, item, count, quality)` for the item requests of each entity.
/// `cut` (`cut`) when the blueprint is too big for one message, and then only `modules` is left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlueprintInfo {
    pub q: u32,
    pub slot: i32,
    pub missing: bool,
    pub name: String,
    pub text: String,
    pub icons: Vec<BlueprintIcon>,
    pub grid: Option<BlueprintGrid>,
    pub entity_items: Vec<(u32, String, u32)>,
    pub tile_items: Vec<(String, String, u32)>,
    pub modules: Vec<(u32, String, u32, String)>,
    pub cut: bool,
}

/// The answer to a blueprint window's save, copy or new contents (`bp_ok`); a delete gets none. `refused` (`no`) when nothing was
/// done, and then a notice says why. `new` (`new`) when the blueprint is a new one. `item` is the item the string
/// went into (`""` when none). `bad_string` (`no` 2) when a string import didn't import: the bridge sends no notice for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintOk {
    pub q: u32,
    pub slot: i32,
    pub refused: bool,
    pub new: bool,
    pub item: String,
    pub bad_string: bool,
}

/// One part of the exchange string answered to `bp_get` (`bp`). The parts come in order from `part` 1 to `parts`.
/// `err` when there is nothing to export there: then `text` is empty and the answer is one part. `item` is the stack's
/// item (`""` for a library record), and `src` and `ix` name a library record (`bp_rec`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintStringPart {
    pub q: u32,
    pub slot: i32,
    pub part: u32,
    pub parts: u32,
    pub text: String,
    pub item: String,
    pub err: bool,
    pub src: Option<String>,
    pub ix: Option<u32>,
}

/// What a planner window shows (`plw`, the answer to `pl_open` and `pl_set`). `missing` when the slot holds no planner
/// of the two kinds (`no`, or a `kind` the client doesn't know); then `body` is an empty upgrade list. `name` and `text`
/// are the label, and `icons` the planner's icons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerInfo {
    pub q: u32,
    pub slot: i32,
    pub missing: bool,
    pub name: String,
    pub text: String,
    pub icons: Vec<BlueprintIcon>,
    pub body: PlannerBody,
}

/// A planner's settings: a deconstruction planner's (`kind` "d") or an upgrade planner's mappings (`kind` "u").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannerBody {
    Deconstruction(DeconstructionPlan),
    Upgrade(Vec<Mapping>),
}

/// A deconstruction planner's filters and modes. `entities` and `tiles` hold `(index, filter)` in the wire's order; the
/// index is the filter's place in the planner, and the places may have gaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeconstructionPlan {
    pub trees_only: bool,
    pub entity_blacklist: bool,
    pub tile_blacklist: bool,
    pub tile_mode: TileMode,
    pub entities: Vec<(u32, PlannerFilter)>,
    pub tiles: Vec<(u32, String)>,
}

/// One upgrade mapping at `index`: its "From" and "To" side, each None when empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    pub index: u32,
    pub from: Option<MapThing>,
    pub to: Option<MapThing>,
}

/// One copied entity: its prototype id, its place in 1/256 tile from the copy's middle, its direction (16-way), and
/// what a copy keeps of it: a quality, an underground belt's exit end, a mirror, and no direction (a chest).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipEntity {
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    pub dir: u8,
    pub quality: Option<String>,
    pub exit: bool,
    pub mirror: bool,
    pub no_dir: bool,
}

/// One copied floor tile: its name and its place in 1/256 tile from the copy's middle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipTile {
    pub name: String,
    pub x: i64,
    pub y: i64,
}

/// One round a character fired (`shot`): the character's unit, the gun and ammo names ("" when unknown)
/// and the target's position in 1/256 tiles.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub unit: u64,
    pub gun: String,
    pub ammo: String,
    pub x: i32,
    pub y: i32,
}

/// What is in flight (`pj`): the projectiles and streams flying, the explosions the game reports, and the
/// projectiles that ended. Positions are in 1/256 tiles.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Flying {
    /// Projectiles and streams in flight.
    pub projectiles: Vec<FlyingRec>,
    /// Explosions the game reports: prototype name and place.
    pub explosions: Vec<(String, i32, i32)>,
    /// Projectiles that ended: id and the place they ended at.
    pub ended: Vec<(u64, i32, i32)>,
}

/// One projectile or stream in flight: its id, prototype name and place.
#[derive(Debug, Clone, PartialEq)]
pub struct FlyingRec {
    pub id: u64,
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// A decoded message with its envelope: `k` the game tick it was sent on, `r` its reliable
/// sequence number (absent for immediate messages).
#[derive(Debug, Clone)]
pub struct Envelope {
    /// When the datagram carrying it arrived.
    pub received: std::time::Instant,
    pub tick: Option<u64>,
    pub r: Option<u64>,
    pub msg: ServerMsg,
}

pub fn parse_line(line: &str) -> Result<Envelope> {
    parse_value(serde_json::from_str(line).context("not JSON")?)
}

/// Decodes one message from its JSON value (from a text line, or a binary frame turned into the
/// value its text would have been).
pub fn parse_value(v: Value) -> Result<Envelope> {
    let t = v.get("t").and_then(Value::as_str).context("no `t`")?.to_string();
    let tick = v.get("k").and_then(Value::as_u64);
    let r = v.get("r").and_then(Value::as_u64);
    let typed = |v: Value| -> Result<ServerMsg> {
        Ok(match t.as_str() {
            "welcome" => ServerMsg::Welcome(serde_json::from_value(v)?),
            "protos" => ServerMsg::Protos(serde_json::from_value(v)?),
            "tprotos" => ServerMsg::TileProtos(serde_json::from_value(v)?),
            "iuse" => ServerMsg::ItemUses {
                part: count(&v, "part"),
                parts: count(&v, "parts"),
                floors: floor_items(array(&v, "l")),
                repair_tools: repair_tools(array(&v, "l")),
            },
            "ready" => ServerMsg::Ready,
            "chunk" => ServerMsg::Chunk(serde_json::from_value(v)?),
            "ents" => {
                let field = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("ents: no `{k}`"));
                let records = v.get("e").and_then(Value::as_array).context("ents: no `e`")?;
                ServerMsg::Ents(EntsMsg {
                    cx: field("cx")? as i32,
                    cy: field("cy")? as i32,
                    part: field("part")? as u32,
                    parts: field("parts")? as u32,
                    entities: records.iter().filter_map(EntityRecord::parse).collect(),
                })
            }
            "add" | "upd" => {
                let r = v.get("e").and_then(EntityRecord::parse).with_context(|| format!("{t}: no `e`"))?;
                if t == "add" { ServerMsg::Added(r) } else { ServerMsg::Updated(r) }
            }
            "del" => ServerMsg::Removed(entity_ref(&v)?),
            "mnd" => {
                let target = entity_ref(&v)?;
                ServerMsg::Mined { target, gone: v.get("g").and_then(Value::as_i64) == Some(1) }
            }
            "me" => ServerMsg::Me(serde_json::from_value(v)?),
            "dead" => ServerMsg::Dead {
                left: v.get("left").and_then(Value::as_u64).unwrap_or(0) as u32,
                at: match (v.get("x").and_then(Value::as_i64), v.get("y").and_then(Value::as_i64)) {
                    (Some(x), Some(y)) => Some([x, y]),
                    _ => None,
                },
            },
            "cinfo" => ServerMsg::CharInfo(serde_json::from_value(v)?),
            "eq" => ServerMsg::Equipment(grid(&v)),
            "qb" => {
                let page = v.get("p").and_then(Value::as_u64).map_or(1, |p| p as u32);
                let listed: Vec<u32> = array(&v, "pg").iter().filter_map(Value::as_u64).map(|p| p as u32).collect();
                // A row the bridge doesn't give is the page after the one above (from `p` for the top row).
                let pages = (0..4u32)
                    .map(|row| listed.get(row as usize).copied().unwrap_or((page.clamp(1, 10) - 1 + row) % 10 + 1))
                    .collect();
                ServerMsg::Quickbar { page, pages, items: quickbar_items(&v) }
            }
            "slots" => ServerMsg::Slots {
                main: main_slots(&v, "main"),
                trash: main_slots(&v, "trash"),
                filters: slot_filters(&v),
                numbers: array(&v, "num")
                    .iter()
                    .filter_map(|n| Some((u32::try_from(n.get(0)?.as_u64()?).ok()?, n.get(1)?.as_u64()?)))
                    .collect(),
            },
            "mv" => {
                let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(1) as u32;
                let list = v.get("l").and_then(Value::as_array).context("mv: no `l`")?;
                let movers = list
                    .iter()
                    .filter_map(|m| {
                        let a = m.as_array()?;
                        Some(Mover {
                            unit: a.first()?.as_u64()?,
                            proto: a.get(1)?.as_u64()? as u32,
                            x: a.get(2)?.as_i64()?,
                            y: a.get(3)?.as_i64()?,
                            orientation: a.get(4).and_then(Value::as_i64).filter(|o| *o >= 0).map(|o| o as u32),
                        })
                    })
                    .collect();
                let period = v.get("p").and_then(Value::as_u64).filter(|p| *p > 0).unwrap_or(2) as u32;
                ServerMsg::Movers { part: num("part"), parts: num("parts"), period, movers }
            }
            "surface" => ServerMsg::Surface(serde_json::from_value(v)?),
            "sky" => {
                let frac = |k: &str| v.get(k).and_then(Value::as_f64).map(|t| t as f32 / 1000.0);
                ServerMsg::Sky(Sky {
                    daytime: frac("d").context("sky: no `d`")?,
                    darkness: frac("n").context("sky: no `n`")?,
                })
            }
            "planet" => ServerMsg::Planet(DayCycle::parse(&v)),
            "quals" => ServerMsg::Qualities(qualities(&v)),
            "st" => ServerMsg::States(States::parse(&v)),
            "u.sp" => {
                let list = v.get("l").and_then(Value::as_array).context("u.sp: no `l`")?;
                let pairs = list.as_chunks::<2>().0.iter();
                ServerMsg::Speeds(pairs.filter_map(|[u, s]| Some((u.as_u64()?, s.as_f64()? as f32 / 1000.0))).collect())
            }
            "iprotos" => ServerMsg::ItemProtos(named_protos(&v)),
            "dprotos" => ServerMsg::DecorativeProtos(named_protos(&v)),
            "dec" => ServerMsg::Decoratives(decoratives(&v)?),
            "tiles" => {
                let list = records::<3>(array(&v, "l")).map(|[x, y, id]| (x as i32, y as i32, id as u32)).collect();
                ServerMsg::Tiles(list)
            }
            "ie" => ServerMsg::HandEvents(hand_events(&v)),
            "pku" => ServerMsg::PickedUp(picked_up(&v)),
            "fst" => ServerMsg::FastLeft {
                drag: v.get("g").and_then(Value::as_u64).unwrap_or(0) as u32,
                left: v.get("left").and_then(Value::as_u64).unwrap_or(0) as u32,
            },
            "gi" => ServerMsg::GroundItems {
                part: count(&v, "part"),
                parts: count(&v, "parts"),
                items: records::<3>(array(&v, "l"))
                    .map(|[item, x, y]| GroundItem { item: item as u32, at: [x, y] })
                    .collect(),
            },
            "hp" => ServerMsg::Health {
                part: count(&v, "part"),
                parts: count(&v, "parts"),
                list: records::<2>(array(&v, "l"))
                    .filter_map(|[unit, health]| Some((unit as u64, u16::try_from(health).ok()?)))
                    .collect(),
            },
            "bs" => ServerMsg::BeltSim(Box::new(belt_sim(&v))),
            "u.ss" => ServerMsg::Statuses(records::<2>(array(&v, "l")).map(|[u, s]| (u as u64, s as u8)).collect()),
            "u.md" => ServerMsg::Modules(modules(array(&v, "l"))),
            "u.wd" => wind(&v)?,
            "pwr" => pole_wires(&v)?,
            "pq" => ServerMsg::PoleQualities(pole_qualities(&v)),
            "eprops" => ServerMsg::EntityProps(entity_props(&v)),
            "avu" => ServerMsg::AltViews(alt_views(&v)),
            "ac" => ServerMsg::AltChests { g: alt_count(&v), rows: alt_chests(&v) },
            "am" => ServerMsg::AltSlots { g: alt_count(&v), rows: alt_machines(&v) },
            "af" => ServerMsg::AltFluids { g: alt_count(&v), rows: alt_fluids(&v) },
            "hist" => ServerMsg::History { id: v.get("h").and_then(Value::as_u64).context("hist: no `h`")? as u32 },
            "rdet" => {
                ServerMsg::RecipeDetails { part: count(&v, "part"), parts: count(&v, "parts"), recipes: recipes(&v) }
            }
            "craftable" => ServerMsg::Craftable(craftable(&v)),
            "cq" => ServerMsg::CraftQueue {
                progress: v.get("pr").and_then(Value::as_u64).unwrap_or(0) as u32,
                entries: queue_entries(&v),
            },
            "rs" => ServerMsg::Research {
                current: v.get("cur").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_owned),
                progress: v.get("pr").and_then(Value::as_u64).unwrap_or(0) as u32,
            },
            "guns" => guns(&v),
            "gui" => ServerMsg::Gui(Box::new(gui(&v))),
            "shot" => ServerMsg::Shot(shot(&v)?),
            "pj" => ServerMsg::Flying(flying(&v)),
            "msg" => ServerMsg::Notice(v.get("text").and_then(Value::as_str).unwrap_or_default().to_owned()),
            "clip" => ServerMsg::Clip(Box::new(clip(&v))),
            "bkw" => ServerMsg::Book(Box::new(book(&v))),
            "bpw" => ServerMsg::BlueprintInfo(Box::new(blueprint_info(&v))),
            "bp_ok" => ServerMsg::BlueprintOk(blueprint_ok(&v)),
            "bp" => ServerMsg::BlueprintString(Box::new(blueprint_string(&v))),
            "plw" => ServerMsg::PlannerInfo(Box::new(planner_info(&v))),
            "chart" => chart(&v)?,
            "tags" => tags(&v)?,
            _ => ServerMsg::Other(t.clone()),
        })
    };
    let msg = typed(v).with_context(|| format!("decoding `{t}`"))?;
    Ok(Envelope { received: std::time::Instant::now(), tick, r, msg })
}

/// A `shot`: `u`, `x` and `y` required; `g` and `a` are "" when absent.
fn shot(v: &Value) -> Result<Shot> {
    let int = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("shot: no `{k}`"));
    let name = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(Shot { unit: int("u")? as u64, gun: name("g"), ammo: name("a"), x: int("x")? as i32, y: int("y")? as i32 })
}

/// A `clip`: `l` the copied entities, `s` the footprint `[w, h]` and `tl` the copied tiles, and the part `p` of `n`
/// parts (1 and 1 when absent). `i`, when there is one, is the blueprint's slot. Missing fields are empty, false or 0,
/// and an entry that can't be read is left out.
fn clip(v: &Value) -> Clip {
    let size = ints::<2>(array(v, "s")).map_or([0, 0], |[w, h]| [w.max(0) as u32, h.max(0) as u32]);
    Clip {
        entities: array(v, "l").iter().filter_map(clip_entity).collect(),
        tiles: array(v, "tl").iter().filter_map(clip_tile).collect(),
        size,
        part: count(v, "p"),
        parts: count(v, "n"),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()),
        numbers: whole_numbers(array(v, "en")),
        tile_numbers: whole_numbers(array(v, "tn")),
        origin: ints::<2>(array(v, "o")).unwrap_or([0, 0]),
        grid: blueprint_grid(v),
        held: v.get("b").and_then(Value::as_str).and_then(held_page),
        book: v.get("bk").and_then(Value::as_u64).is_some_and(|n| n != 0),
    }
}

/// What the hand holds by `b` in a `clip`: None for an unknown word.
fn held_page(word: &str) -> Option<HeldPage> {
    Some(match word {
        "blueprint" => HeldPage::Blueprint,
        "deconstruction" => HeldPage::Deconstruction,
        "upgrade" => HeldPage::Upgrade,
        "none" => HeldPage::Empty,
        "gone" => HeldPage::Gone,
        _ => return None,
    })
}

/// A `bkw`: the book window's contents, one part. `no` makes it missing. A page row that can't be read is left out;
/// `label`, `text` and `icons` are empty when missing, and `set` is 1 unless the row says 0.
fn book(v: &Value) -> BookPart {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let number = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
    BookPart {
        q: blueprint_request(v),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        missing: v.get("no").and_then(Value::as_u64).is_some_and(|n| n != 0),
        name: text("name"),
        text: text("text"),
        icons: array(v, "ic").iter().filter_map(blueprint_icon).collect(),
        active: number("a"),
        size: number("size"),
        pages: array(v, "l").iter().filter_map(book_page).collect(),
        part: count(v, "p"),
        parts: count(v, "n"),
    }
}

/// One page row of a `bkw`: `[place, item, label, text, icons, set]`.
fn book_page(row: &Value) -> Option<BookPage> {
    let [place, item, label, text, icons, set] = row.as_array()?.as_slice() else { return None };
    Some(BookPage {
        place: u32::try_from(place.as_u64()?).ok()?,
        item: item.as_str()?.to_string(),
        label: label.as_str().unwrap_or_default().to_string(),
        text: text.as_str().unwrap_or_default().to_string(),
        // An empty list may come as `{}`, which is no array: no icons then.
        icons: icons.as_array().map_or_else(Vec::new, |l| l.iter().filter_map(blueprint_icon).collect()),
        set: set.as_u64().is_none_or(|n| n != 0),
    })
}

/// A blueprint's grid from `snap` (its size, left out when there is no grid), `abs` (1 when absolute) and `pos`.
fn blueprint_grid(v: &Value) -> Option<BlueprintGrid> {
    let flag = |k: &str| v.get(k).and_then(Value::as_u64).is_some_and(|n| n != 0);
    ints::<2>(array(v, "snap")).map(|[w, h]| BlueprintGrid {
        size: [w as i32, h as i32],
        absolute: flag("abs"),
        position: ints::<2>(array(v, "pos")).map(|[x, y]| [x as i32, y as i32]),
    })
}

/// The whole numbers of a list, and the ones that aren't are left out.
fn whole_numbers(list: &[Value]) -> Vec<u32> {
    list.iter().filter_map(|n| u32::try_from(n.as_i64()?).ok()).collect()
}

/// A `bpw`: the blueprint window's contents. Missing name, description and lists are empty, and the grid is there
/// only with `snap`. A row that can't be read is left out.
fn blueprint_info(v: &Value) -> BlueprintInfo {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |k: &str| v.get(k).and_then(Value::as_u64).is_some_and(|n| n != 0);
    BlueprintInfo {
        q: blueprint_request(v),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        missing: flag("no"),
        name: text("name"),
        text: text("text"),
        icons: array(v, "ic").iter().filter_map(blueprint_icon).collect(),
        grid: blueprint_grid(v),
        entity_items: array(v, "pl").iter().filter_map(entity_item).collect(),
        tile_items: array(v, "tpl").iter().filter_map(tile_item).collect(),
        modules: array(v, "mods").iter().filter_map(module_row).collect(),
        cut: flag("cut"),
    }
}

/// An icon `[index, type, name, quality?]`; its quality is "normal" when it is missing.
fn blueprint_icon(row: &Value) -> Option<BlueprintIcon> {
    let a = row.as_array()?;
    let index = u32::try_from(a.first()?.as_i64()?).ok()?;
    let kind = a.get(1)?.as_str()?.to_string();
    let name = a.get(2)?.as_str()?.to_string();
    let quality = a.get(3).and_then(Value::as_str).filter(|q| !q.is_empty()).unwrap_or("normal").to_string();
    Some(BlueprintIcon { index, kind, name, quality })
}

/// An entity prototype's items `[proto id, item, count]` in a `bpw`.
fn entity_item(row: &Value) -> Option<(u32, String, u32)> {
    let a = row.as_array()?;
    let proto = u32::try_from(a.first()?.as_i64()?).ok()?;
    let (item, count) = item_count(a, 1)?;
    Some((proto, item, count))
}

/// A tile prototype's items `[tile name, item, count]` in a `bpw`.
fn tile_item(row: &Value) -> Option<(String, String, u32)> {
    let a = row.as_array()?;
    let tile = a.first()?.as_str()?.to_string();
    let (item, count) = item_count(a, 1)?;
    Some((tile, item, count))
}

/// An entity's item request `[entity number, item, count, quality?]` in a `bpw`; its quality is "normal" when missing.
fn module_row(row: &Value) -> Option<(u32, String, u32, String)> {
    let a = row.as_array()?;
    let entity = u32::try_from(a.first()?.as_i64()?).ok()?;
    let (item, count) = item_count(a, 1)?;
    let quality = a.get(3).and_then(Value::as_str).filter(|q| !q.is_empty()).unwrap_or("normal").to_string();
    Some((entity, item, count, quality))
}

/// The item name and the count at `at` and `at + 1` of a row.
fn item_count(row: &[Value], at: usize) -> Option<(String, u32)> {
    let item = row.get(at)?.as_str()?.to_string();
    let count = u32::try_from(row.get(at + 1)?.as_i64()?).ok()?;
    Some((item, count))
}

/// The request number `q` of a blueprint answer, 0 when missing.
fn blueprint_request(v: &Value) -> u32 {
    v.get("q").and_then(Value::as_u64).unwrap_or(0) as u32
}

/// A `bp_ok`: `q` and `i` (0 when missing), `no` (0 when fine; 2 for a string that didn't import) and `new` as flags,
/// and the `item` ("" when missing).
fn blueprint_ok(v: &Value) -> BlueprintOk {
    let no = v.get("no").and_then(Value::as_u64).unwrap_or(0);
    BlueprintOk {
        q: blueprint_request(v),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        refused: no != 0,
        new: v.get("new").and_then(Value::as_u64).is_some_and(|n| n != 0),
        item: v.get("item").and_then(Value::as_str).unwrap_or_default().to_string(),
        bad_string: no == 2,
    }
}

/// A `bp` part of a `bp_get`'s answer: its text (`s`, "" when missing), its item, `err` when it is there, and the
/// library record's `src` and `ix`.
fn blueprint_string(v: &Value) -> BlueprintStringPart {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    BlueprintStringPart {
        q: blueprint_request(v),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        part: count(v, "part"),
        parts: count(v, "parts"),
        text: text("s"),
        item: text("item"),
        err: v.get("err").is_some(),
        src: v.get("src").and_then(Value::as_str).map(str::to_owned),
        ix: v.get("ix").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
    }
}

/// A `plw`: a planner window's contents. `no`, or a `kind` other than "d" and "u", makes it missing, with an empty
/// upgrade list. A missing name or text is "", and a row that can't be read is left out of a list.
fn planner_info(v: &Value) -> PlannerInfo {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let no = v.get("no").and_then(Value::as_u64).is_some_and(|n| n != 0);
    let kind = v.get("kind").and_then(Value::as_str).unwrap_or_default();
    let body = match kind {
        "d" if !no => PlannerBody::Deconstruction(deconstruction_plan(v)),
        "u" if !no => PlannerBody::Upgrade(array(v, "maps").iter().filter_map(planner_mapping).collect()),
        _ => PlannerBody::Upgrade(Vec::new()),
    };
    PlannerInfo {
        q: blueprint_request(v),
        slot: v.get("i").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        missing: no || !matches!(kind, "d" | "u"),
        name: text("name"),
        text: text("text"),
        icons: array(v, "ic").iter().filter_map(blueprint_icon).collect(),
        body,
    }
}

/// A deconstruction planner's settings from a `plw`: the flags, the tile mode (0 to 3, else normal), and the lists.
fn deconstruction_plan(v: &Value) -> DeconstructionPlan {
    let flag = |k: &str| v.get(k).and_then(Value::as_u64).is_some_and(|n| n != 0);
    let tile_mode = match v.get("ts").and_then(Value::as_u64) {
        Some(1) => TileMode::Always,
        Some(2) => TileMode::Never,
        Some(3) => TileMode::Only,
        _ => TileMode::Normal,
    };
    DeconstructionPlan {
        trees_only: flag("trees"),
        entity_blacklist: flag("em"),
        tile_blacklist: flag("tm"),
        tile_mode,
        entities: array(v, "ef").iter().filter_map(planner_filter_row).collect(),
        tiles: array(v, "tf").iter().filter_map(planner_tile_row).collect(),
    }
}

/// An entity filter `[index, name, quality?, comparator?]`; a quality without a comparator is "=".
fn planner_filter_row(row: &Value) -> Option<(u32, PlannerFilter)> {
    let a = row.as_array()?;
    let index = u32::try_from(a.first()?.as_i64()?).ok()?;
    let name = a.get(1)?.as_str()?.to_string();
    Some((index, PlannerFilter { name, spec: quality_spec(a, 2) }))
}

/// A tile filter `[index, name]`.
fn planner_tile_row(row: &Value) -> Option<(u32, String)> {
    let a = row.as_array()?;
    let index = u32::try_from(a.first()?.as_i64()?).ok()?;
    Some((index, a.get(1)?.as_str()?.to_string()))
}

/// A quality and comparator from `at` and `at + 1` of a row. None when there is no quality (any quality); a quality
/// without a comparator is "=".
fn quality_spec(a: &[Value], at: usize) -> Option<(String, String)> {
    let quality = a.get(at)?.as_str()?.to_string();
    let comparator = a.get(at + 1).and_then(Value::as_str).unwrap_or("=").to_string();
    Some((quality, comparator))
}

/// An upgrade mapping `[index, from, to]`; a side that is missing or `0` is None.
fn planner_mapping(row: &Value) -> Option<Mapping> {
    let a = row.as_array()?;
    let index = u32::try_from(a.first()?.as_i64()?).ok()?;
    Some(Mapping {
        index,
        from: a.get(1).and_then(|side| map_thing(side, true)),
        to: a.get(2).and_then(|side| map_thing(side, false)),
    })
}

/// One side of a mapping `[type, name, quality?, comparator?]`. The "From" side keeps its quality and comparator (a
/// quality without a comparator is "="); the "To" side keeps only its quality, and None there is normal. None for `0`.
fn map_thing(side: &Value, from: bool) -> Option<MapThing> {
    let a = side.as_array()?;
    let kind = a.first()?.as_str()?.to_string();
    let name = a.get(1)?.as_str()?.to_string();
    let (quality, comparator) = match quality_spec(a, 2) {
        Some((quality, comparator)) if from => (Some(quality), Some(comparator)),
        Some((quality, _)) => (Some(quality), None),
        None => (None, None),
    };
    Some(MapThing { kind, name, quality, comparator })
}

/// A copied entity `[proto, x, y, dir]`, with an optional fifth object: `q` the quality, `u` "o" for an underground
/// belt's exit, `mr` 1 when mirrored and `nd` 1 when it has no direction.
fn clip_entity(row: &Value) -> Option<ClipEntity> {
    let a = row.as_array()?;
    let [proto, x, y, dir] = ints::<4>(a)?;
    let o = a.get(4).and_then(Value::as_object);
    let field = |k: &str| o.and_then(|o| o.get(k));
    let flag = |k: &str| field(k).and_then(Value::as_u64).is_some_and(|n| n != 0);
    Some(ClipEntity {
        proto: u32::try_from(proto).ok()?,
        x,
        y,
        dir: u8::try_from(dir).ok()?,
        quality: field("q").and_then(Value::as_str).map(str::to_owned),
        exit: field("u").and_then(Value::as_str) == Some("o"),
        mirror: flag("mr"),
        no_dir: flag("nd"),
    })
}

/// A copied tile `[name, x, y]`.
fn clip_tile(row: &Value) -> Option<ClipTile> {
    let a = row.as_array()?;
    let name = a.first()?.as_str()?.to_string();
    let [x, y] = ints::<2>(a.get(1..)?)?;
    Some(ClipTile { name, x, y })
}

/// A `pj`: `p` as `[id, name, x, y, ...]`, `x` as `[name, x, y, ...]` and `e` as `[id, x, y, ...]`, flat lists.
/// An incomplete last record is left out. Beams (`b`) are not read.
fn flying(v: &Value) -> Flying {
    let int = |v: &Value| v.as_i64().map(|n| n as i32);
    let projectiles = array(v, "p")
        .as_chunks::<4>()
        .0
        .iter()
        .filter_map(|[id, name, x, y]| {
            Some(FlyingRec { id: id.as_u64()?, name: name.as_str()?.to_string(), x: int(x)?, y: int(y)? })
        })
        .collect();
    let explosions = array(v, "x")
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|[name, x, y]| Some((name.as_str()?.to_string(), int(x)?, int(y)?)))
        .collect();
    let ended = array(v, "e")
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|[id, x, y]| Some((id.as_u64()?, int(x)?, int(y)?)))
        .collect();
    Flying { projectiles, explosions, ended }
}

/// The entity a `del` or `mnd` names: `u` and `p` (0 when absent), `x` and `y` required.
fn entity_ref(v: &Value) -> Result<EntityRef> {
    let int = |k: &str| v.get(k).and_then(Value::as_i64);
    let coord = |k: &str| int(k).with_context(|| format!("no `{k}`"));
    Ok(EntityRef {
        unit: int("u").unwrap_or(0) as u64,
        proto: int("p").unwrap_or(0) as u32,
        x: coord("x")?,
        y: coord("y")?,
    })
}

/// `slots`' inventory `role` (`l.main` or `l.trash`): each `[item, count, ...]` as `Some((item, count))`, anything
/// else (an empty slot's `0`, a malformed entry) as `None`. `None` when there is no such list.
fn main_slots(v: &Value, role: &str) -> Option<Vec<Option<(ItemId, u32)>>> {
    let list = v.get("l")?.get(role)?.as_array()?;
    Some(slot_list(list))
}

/// One inventory's slot list, as `slots` gives it: each `[item, count, quality]` (the quality left out for
/// normal) as `Some((item, count))`, anything else (an empty slot's `0`, a malformed entry) as `None`.
fn slot_list(list: &[Value]) -> SlotList {
    list.iter()
        .map(|slot| {
            let a = slot.as_array()?;
            let item = item_id(a)?;
            let count = u32::try_from(a.get(1)?.as_u64()?).ok()?;
            Some((item, count))
        })
        .collect()
}

/// The item of a stack's row `[item, count, quality]`: its name at 0 and its quality at 2 (normal when there is none).
fn item_id(row: &[Value]) -> Option<ItemId> {
    let name = row.first()?.as_str()?;
    let quality = row.get(2).and_then(Value::as_str).unwrap_or("");
    Some(ItemId::new(name, quality))
}

/// The quickbar's slots (`qb`): each name in `l` with its quality from `lq` (`[slot, quality]`, slot 1-based; normal
/// when it is not listed). An empty name is an empty slot (None).
fn quickbar_items(v: &Value) -> Vec<Option<ItemId>> {
    let qualities: Vec<(usize, String)> = array(v, "lq")
        .iter()
        .filter_map(|e| {
            let a = e.as_array()?;
            let slot = usize::try_from(a.first()?.as_u64()?).ok()?;
            Some((slot, a.get(1)?.as_str()?.to_string()))
        })
        .collect();
    array(v, "l")
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let name = name.as_str().unwrap_or_default();
            let quality = qualities.iter().find(|(slot, _)| *slot == i + 1).map_or("", |(_, q)| q.as_str());
            (!name.is_empty()).then(|| ItemId::new(name, quality))
        })
        .collect()
}

/// `slots`' filters `fl`: each `[slot, item, quality]` (slot 1-based; the quality left out for normal) as
/// `(slot, item)`; malformed entries are left out.
fn slot_filters(v: &Value) -> Vec<(u32, ItemId)> {
    array(v, "fl")
        .iter()
        .filter_map(|f| {
            let a = f.as_array()?;
            let slot = u32::try_from(a.first()?.as_u64()?).ok().filter(|slot| *slot >= 1)?;
            let item = ItemId::new(a.get(1)?.as_str()?, a.get(2).and_then(Value::as_str).unwrap_or(""));
            Some((slot, item))
        })
        .collect()
}

/// `rdet`'s recipes: each row as [`Recipe`]. A malformed row (a missing or wrongly typed field, or a malformed
/// part) is left out.
fn recipes(v: &Value) -> Vec<Recipe> {
    array(v, "l").iter().filter_map(recipe).collect()
}

/// One `rdet` row: `[name, energy, categories, group, group order, subgroup, subgroup order, order, ingredients,
/// products]`.
fn recipe(row: &Value) -> Option<Recipe> {
    let a = row.as_array()?;
    let text = |i: usize| a.get(i)?.as_str().map(str::to_string);
    a.get(2)?.as_array()?;
    Some(Recipe {
        name: text(0)?,
        energy: a.get(1)?.as_f64()?,
        group: text(3)?,
        group_order: text(4)?,
        subgroup: text(5)?,
        subgroup_order: text(6)?,
        order: text(7)?,
        ingredients: parts(a.get(8)?)?,
        products: parts(a.get(9)?)?,
    })
}

/// A list of `[type, name, amount]` parts. An empty list may come as `{}`. None when one part is malformed.
fn parts(v: &Value) -> Option<Vec<Part>> {
    if v.as_object().is_some_and(serde_json::Map::is_empty) {
        return Some(Vec::new());
    }
    v.as_array()?
        .iter()
        .map(|p| {
            let a = p.as_array()?;
            Some(Part {
                fluid: a.first()?.as_str()? == "fluid",
                name: a.get(1)?.as_str()?.to_string(),
                amount: a.get(2)?.as_f64()?,
            })
        })
        .collect()
}

/// `craftable`'s `l`: each `[recipe, count]`; malformed rows are left out.
fn craftable(v: &Value) -> Vec<(String, u32)> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            Some((a.first()?.as_str()?.to_string(), u32::try_from(a.get(1)?.as_u64()?).ok()?))
        })
        .collect()
}

/// `cq`'s `l`: each `[index, recipe, count, prerequisite]` with the prerequisite 0 or 1; malformed rows are left out.
fn queue_entries(v: &Value) -> Vec<QueueEntry> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let prerequisite = match a.get(3)?.as_u64()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            Some(QueueEntry {
                index: u32::try_from(a.first()?.as_u64()?).ok()?,
                recipe: a.get(1)?.as_str()?.to_string(),
                count: u32::try_from(a.get(2)?.as_u64()?).ok()?,
                prerequisite,
            })
        })
        .collect()
}

/// The array at `k`, or an empty slice when it's missing.
fn array<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// A count field, 1 when it's missing (`part`, `parts`).
fn count(v: &Value, k: &str) -> u32 {
    v.get(k).and_then(Value::as_u64).unwrap_or(1) as u32
}

/// The first `N` values as integers, or `None` when there are fewer or one isn't an integer.
fn ints<const N: usize>(s: &[Value]) -> Option<[i64; N]> {
    ints_of(s.first_chunk::<N>()?)
}

/// `N` values as integers, or `None` when one isn't an integer.
fn ints_of<const N: usize>(r: &[Value; N]) -> Option<[i64; N]> {
    let mut out = [0; N];
    for (o, v) in out.iter_mut().zip(r) {
        *o = v.as_i64()?;
    }
    Some(out)
}

/// The flat list in records of `N` integers; a record with a non-integer field is skipped.
fn records<const N: usize>(l: &[Value]) -> impl Iterator<Item = [i64; N]> + '_ {
    l.as_chunks::<N>().0.iter().filter_map(ints_of)
}

/// `iprotos` / `dprotos` rows: `[id, name, ...]`; other rows are skipped.
fn named_protos(v: &Value) -> NamedProtos {
    let list = array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            Some((a.first()?.as_i64()? as u32, a.get(1)?.as_str()?.to_string()))
        })
        .collect();
    NamedProtos { part: count(v, "part"), parts: count(v, "parts"), list }
}

/// The floor rows of `iuse`: `[item, "t", tile, other tile or "", [tile ids]]`. Rows of other kinds and
/// malformed rows are left out.
fn floor_items(l: &[Value]) -> Vec<FloorItem> {
    l.iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            if a.get(1)?.as_str()? != "t" {
                return None;
            }
            let other = a.get(3)?.as_str()?;
            let on: Option<Vec<u32>> =
                a.get(4)?.as_array()?.iter().map(|id| u32::try_from(id.as_u64()?).ok()).collect();
            Some(FloorItem {
                item: a.first()?.as_str()?.to_string(),
                tile: a.get(2)?.as_str()?.to_string(),
                other: (!other.is_empty()).then(|| other.to_string()),
                on: on?,
            })
        })
        .collect()
}

/// `guns`: each row `[gun, ammo, magazines, rounds, magazine size]` (missing values 0 or ""), the selected
/// slot (1 when absent) and the vehicle's unit number (`v`, when it has one).
fn guns(v: &Value) -> ServerMsg {
    let slots = array(v, "l")
        .iter()
        .map(|row| {
            let a: &[Value] = row.as_array().map_or(&[], Vec::as_slice);
            let text = |i: usize| a.get(i).and_then(Value::as_str).unwrap_or_default().to_owned();
            let num = |i: usize| a.get(i).and_then(Value::as_u64).unwrap_or(0) as u32;
            GunSlot { gun: text(0), ammo: text(1), magazines: num(2), rounds: num(3), magazine_size: num(4) }
        })
        .collect();
    ServerMsg::Guns(Guns {
        selected: v.get("sel").and_then(Value::as_u64).map_or(1, |s| s as u32),
        slots,
        vehicle: v.get("v").and_then(Value::as_u64),
    })
}

/// `gui`: the screen's unit, prototype, kind, status, `slots` (an object from role to a slot list; `{}` or `[]`
/// for none, and a role whose list is not one is left out), and `bar`. A missing field is 0, "" or None.
fn gui(v: &Value) -> GuiState {
    let slots = match v.get("slots").and_then(Value::as_object) {
        Some(roles) => {
            roles.iter().filter_map(|(role, list)| Some((role.clone(), slot_list(list.as_array()?)))).collect()
        }
        None => Vec::new(),
    };
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let num = |k: &str| v.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    // A productivity bonus is sent only when above zero; its progress is 0 when not sent.
    let bonus = num("pb").filter(|pb| *pb > 0).map(|pb| (pb, num("bp").unwrap_or(0)));
    GuiState {
        unit: v.get("u").and_then(Value::as_u64).unwrap_or(0),
        proto: v.get("p").and_then(Value::as_u64).unwrap_or(0) as u32,
        kind: v.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned(),
        status: v.get("status").and_then(Value::as_str).map(str::to_owned),
        slots,
        bar: num("bar"),
        closed: v.get("closed").and_then(Value::as_bool).unwrap_or(false),
        recipe: text("recipe"),
        fixed: num("fixed").is_some_and(|f| f != 0),
        craft: v.get("rd").and_then(machine_craft),
        previous: text("rp"),
        progress: num("pr").or(num("mp")),
        rate: num("ps"),
        bonus,
        burning: num("bn"),
        target: text("mt"),
        yield_rate: num("mr"),
        fluids: array(v, "fb")
            .iter()
            .filter_map(|b| {
                let a = b.as_array()?;
                Some((a.first()?.as_str()?.to_string(), u32::try_from(a.get(1)?.as_u64()?).ok()?))
            })
            .collect(),
        packs: array(v, "ld")
            .iter()
            .filter_map(|row| {
                let a = row.as_array()?;
                Some((u32::try_from(a.first()?.as_u64()?).ok()?, u32::try_from(a.get(1)?.as_u64()?).ok()?))
            })
            .collect(),
        recipes: machine_recipes(v),
        lab: list(v, "li").map(|l| l.iter().filter_map(Value::as_str).map(str::to_owned).collect()),
        temperature: num("tc"),
        guns: array(v, "guns").iter().filter_map(|g| g.as_str().map(str::to_owned)).collect(),
        inserter: v.get("ins").and_then(inserter_settings),
        splitter: v.get("spl").and_then(splitter_settings),
        targets: v.get("tgt").and_then(turret_targets),
        pump_filter: text("pf"),
        tank: v.get("tk").and_then(tank_state),
        has_grid: v.get("veh").and_then(|veh| veh.get("grid")).and_then(Value::as_u64).is_some_and(|g| g != 0),
        logistics: vehicle_logistics(v.get("lc")),
    }
}

/// A vehicle's `lc` (`{tu, on, sec, gr?}`): read only when it has `on`, which chests' `lc` don't. `sec` is `[{i, g, on,
/// m, man, f}, ...]` and `gr` is `[[group, sections], ...]` when sent.
fn vehicle_logistics(value: Option<&Value>) -> Option<Logistics> {
    let value = value?;
    let on = value.get("on").and_then(Value::as_u64)?;
    let groups = list(value, "gr").map(|rows| {
        rows.iter()
            .filter_map(|row| {
                let a = row.as_array()?;
                Some((a.first()?.as_str()?.to_owned(), u32::try_from(a.get(1)?.as_u64()?).ok()?))
            })
            .collect()
    });
    Some(Logistics {
        on: on != 0,
        trash_unrequested: value.get("tu").and_then(Value::as_u64).is_some_and(|t| t != 0),
        sections: list(value, "sec").unwrap_or(&[]).iter().filter_map(section).collect(),
        groups,
    })
}

/// One section of a vehicle's `lc` (see [`vehicle_logistics`]); None when its index is missing.
fn section(v: &Value) -> Option<Section> {
    Some(Section {
        index: u32::try_from(v.get("i")?.as_u64()?).ok()?,
        group: v.get("g").and_then(Value::as_str).unwrap_or_default().to_owned(),
        active: v.get("on").and_then(Value::as_u64) == Some(1),
        multiplier: v.get("m").and_then(Value::as_f64).unwrap_or(1.0),
        manual: v.get("man").and_then(Value::as_u64) == Some(1),
        requests: list(v, "f").unwrap_or(&[]).iter().filter_map(request).collect(),
    })
}

/// One filter of a section (`[item, quality ("" any), min, max (-1 none), import from, minimum delivery, slot,
/// comparator (only when it isn't "=")]`); None when a part is missing or the slot is not a slot number.
fn request(v: &Value) -> Option<Request> {
    let a = v.as_array()?;
    Some(Request {
        slot: u32::try_from(a.get(6)?.as_u64()?).ok()?,
        item: a.first()?.as_str()?.to_owned(),
        quality: a.get(1)?.as_str()?.to_owned(),
        comparator: a.get(7).and_then(Value::as_str).filter(|c| !c.is_empty()).unwrap_or("=").to_owned(),
        min: u32::try_from(a.get(2)?.as_u64()?).ok()?,
        max: u32::try_from(a.get(3)?.as_i64()?).ok(),
    })
}

/// `quals`: each row `[name, level, unlocked (0/1), colour]` as a [`QualityInfo`]; a malformed row is left out.
fn qualities(v: &Value) -> Vec<QualityInfo> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            Some(QualityInfo {
                name: a.first()?.as_str()?.to_owned(),
                level: u32::try_from(a.get(1)?.as_u64()?).ok()?,
                unlocked: a.get(2).and_then(Value::as_u64).is_some_and(|u| u != 0),
            })
        })
        .collect()
}

/// `eq`: an equipment grid. `l` is the pieces, each `[name, x, y, w, h, quality, energy, max energy, shield, max
/// shield, ghost]` (`{}` for none); `rp` is `{out, limit, spots, side}`, see [`Roboport`].
fn grid(v: &Value) -> Grid {
    let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let on = |k: &str| v.get(k).and_then(Value::as_u64).map(|x| x != 0);
    let piece = |row: &Value| {
        let a = row.as_array()?;
        let int = |i: usize| a.get(i).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        Some(Equipped {
            name: a.first()?.as_str()?.to_string(),
            x: int(1)?,
            y: int(2)?,
            w: int(3)?,
            h: int(4)?,
            quality: a.get(5).and_then(Value::as_str).unwrap_or("").to_string(),
            ghost: a.get(10).and_then(Value::as_u64).is_some_and(|g| g != 0),
        })
    };
    let roboport = v.get("rp").and_then(|rp| {
        let n = |k: &str| rp.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        Some(Roboport { out: n("out")?, limit: n("limit")?, spots: n("spots")?, side: n("side")? })
    });
    Grid {
        vehicle: v.get("kind").and_then(Value::as_str) == Some("veh"),
        unit: num("u"),
        w: num("w") as u32,
        h: num("h") as u32,
        list: list(v, "l").unwrap_or(&[]).iter().filter_map(piece).collect(),
        max_shield: num("msh"),
        battery: num("mbat"),
        solar: num("sol"),
        movement: v.get("mv").and_then(Value::as_i64).unwrap_or(0),
        movement_on: on("mvon").unwrap_or(true),
        logistics: on("lm"),
        roboport_on: on("rb"),
        roboport,
    }
}

/// `tk`: a storage tank's or pipe's fluid. Missing amounts are 0; `s` is the fluid system's contents as `[fluid,
/// amount]` pairs, `{}` for none, and absent when there is none to show.
fn tank_state(v: &Value) -> Option<TankState> {
    let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let system = list(v, "s").map(|rows| {
        rows.iter()
            .filter_map(|row| {
                let a = row.as_array()?;
                Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_u64()?))
            })
            .collect()
    });
    Some(TankState {
        fluid: v.get("f").and_then(Value::as_str).unwrap_or_default().to_string(),
        amount: num("a"),
        capacity: num("c"),
        temperature: v.get("t").and_then(Value::as_i64).and_then(|t| i32::try_from(t).ok()),
        pipeline: num("pa"),
        pipeline_capacity: num("pc"),
        system,
    })
}

/// `tgt`: a turret's priority targets. `l` is the list of entity names (`{}` for none) and `ign` 1 when the unlisted
/// targets are ignored. A `tgt` without a list is none.
fn turret_targets(v: &Value) -> Option<TurretTargets> {
    let list = list(v, "l")?.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    Some(TurretTargets { list, ignore: v.get("ign").and_then(Value::as_u64).is_some_and(|i| i != 0) })
}

/// `ins`: an inserter's settings. The filters are cut or filled with `""` to `n`; `max` missing or 0 is 1; `h` is the
/// hand's item and count when it holds some. Missing `use` or `m` is off and whitelist.
fn inserter_settings(v: &Value) -> Option<InserterSettings> {
    let n = v.get("n").and_then(Value::as_u64).unwrap_or(0) as usize;
    let listed = list(v, "f").unwrap_or(&[]);
    let filters: Vec<String> =
        (0..n).map(|i| listed.get(i).and_then(Value::as_str).unwrap_or_default().to_string()).collect();
    let listed_quality = list(v, "fq").unwrap_or(&[]);
    let filter_quality = (0..n).map(|i| listed_quality.get(i).and_then(|q| filter_spec(q, &filters[i]))).collect();
    let hand = v.get("h").and_then(Value::as_array).and_then(|h| match h.as_slice() {
        [item, count] => Some((item.as_str()?.to_string(), u32::try_from(count.as_u64()?).ok()?)),
        _ => None,
    });
    let max = v.get("max").and_then(Value::as_u64).unwrap_or(0).max(1) as u32;
    Some(InserterSettings {
        hand,
        filters,
        filter_quality,
        use_filters: v.get("use").and_then(Value::as_u64).is_some_and(|u| u != 0),
        blacklist: v.get("m").and_then(Value::as_str) == Some("blacklist"),
        size: v.get("st").and_then(Value::as_u64).unwrap_or(0) as u32,
        max,
    })
}

/// `spl`: a splitter's settings. A missing or unknown side is none; the filter is `""` when missing.
fn splitter_settings(v: &Value) -> Option<SplitterSettings> {
    let side = |k: &str| v.get(k).and_then(Value::as_str).map_or(Side::None, Side::of);
    let filter = v.get("f").and_then(Value::as_str).unwrap_or_default().to_string();
    Some(SplitterSettings {
        input: side("i"),
        output: side("o"),
        filter_quality: v.get("fq").and_then(|q| filter_spec(q, &filter)),
        filter,
    })
}

/// A list field as its entries: an empty object (`{}`) is an empty list, and a field that is no list is None.
fn list<'a>(v: &'a Value, key: &str) -> Option<&'a [Value]> {
    match v.get(key)? {
        Value::Array(a) => Some(a.as_slice()),
        Value::Object(o) if o.is_empty() => Some(&[]),
        _ => None,
    }
}

/// `rd`: a machine's recipe, `{i, o, e}` (ingredients, products, seconds). None when `e` is missing or a part is
/// malformed; a missing `i` or `o` is none of them.
fn machine_craft(rd: &Value) -> Option<Craft> {
    let part_list = |k: &str| rd.get(k).map_or(Some(Vec::new()), parts);
    Some(Craft { ingredients: part_list("i")?, products: part_list("o")?, seconds: rd.get("e")?.as_f64()? })
}

/// `rl` with `rg`: the names of the recipes a machine can make, and each one's `rg` entry `[group, group order,
/// subgroup order + " " + subgroup, order]`. Both must come and be as long as each other; a malformed entry or
/// unequal lists give None. The subgroup's entry is kept whole, in `subgroup` and `subgroup_order` alike.
fn machine_recipes(v: &Value) -> Option<Vec<Recipe>> {
    let names = list(v, "rl")?;
    let groups = list(v, "rg")?;
    if names.len() != groups.len() {
        return None;
    }
    names
        .iter()
        .zip(groups)
        .map(|(name, group)| {
            let g = group.as_array()?;
            let text = |i: usize| Some(g.get(i)?.as_str()?.to_string());
            let subgroup = text(2)?;
            Some(Recipe {
                name: name.as_str()?.to_string(),
                energy: 0.0,
                group: text(0)?,
                group_order: text(1)?,
                subgroup_order: subgroup.clone(),
                subgroup,
                order: text(3)?,
                ingredients: Vec::new(),
                products: Vec::new(),
            })
        })
        .collect()
}

/// The repair tool rows of `iuse`: `[item, "h", speed, durability]`, as the item names. Other rows are left out.
fn repair_tools(l: &[Value]) -> Vec<String> {
    l.iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            (a.get(1)?.as_str()? == "h").then(|| a.first()?.as_str().map(str::to_owned)).flatten()
        })
        .collect()
}

/// `dec`: a chunk's decoratives, flat in fours `[id, x, y, amount]`.
fn decoratives(v: &Value) -> Result<DecorativesMsg> {
    let field = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("dec: no `{k}`"));
    let list = records::<4>(array(v, "l"))
        .map(|[id, x, y, amount]| Decorative { id: id as u32, x: x as u8, y: y as u8, amount: amount as u8 })
        .collect();
    Ok(DecorativesMsg {
        cx: field("cx")? as i32,
        cy: field("cy")? as i32,
        part: count(v, "part"),
        parts: count(v, "parts"),
        list,
    })
}

/// `ie`: hand events, flat in nines.
fn hand_events(v: &Value) -> Vec<HandEvent> {
    records::<9>(array(v, "l"))
        .map(|[kind, unit, tick, a, b, c, hx, hy, belt]| HandEvent {
            kind: kind as u8,
            unit: unit as u64,
            tick: tick as u64,
            a,
            b,
            c,
            hand: [hx, hy],
            belt: belt as u64,
        })
        .collect()
}

/// `pku`: `l` holds `[name, count, x, y, lane key, unique id, left, item id]` records; ones that don't
/// read are skipped.
fn picked_up(v: &Value) -> PickedUp {
    let items = array(v, "l")
        .iter()
        .filter_map(|r| {
            let r = r.as_array()?;
            let int = |i: usize| r.get(i).and_then(Value::as_i64);
            Some(PickedItem {
                item: int(7)? as u32,
                count: int(1)? as u32,
                at: [int(2)?, int(3)?],
                key: int(4)?,
                uid: int(5)? as u64,
                left: int(6)? as u32,
            })
        })
        .collect();
    PickedUp { tick: v.get("k").and_then(Value::as_u64).unwrap_or(0), items }
}

/// `bs`: one part of a belt simulation update. Each list is read on its own.
fn belt_sim(v: &Value) -> BeltSimMsg {
    let int = |k: &str| v.get(k).and_then(Value::as_i64);
    let square = match (int("fx"), int("fy"), int("fr")) {
        (Some(x), Some(y), Some(r)) => Some(([x, y], r as u32)),
        _ => None,
    };
    let meta = records::<12>(array(v, "lm"))
        .map(|[key, kind, length, step, x0, y0, xm, ym, x1, y1, extra, next]| LaneMeta {
            key,
            kind: kind as u8,
            length: length as i32,
            step: step as i32,
            points: [[x0, y0], [xm, ym], [x1, y1]],
            extra,
            next,
        })
        .collect();
    let walls = records::<4>(array(v, "ew"))
        .map(|[key, tick, uid, pos]| LaneWall { key, tick: tick as u64, uid: uid as u64, pos: pos as i32 })
        .collect();
    let checks = records::<5>(array(v, "pc"))
        .map(|[key, tick, count, front, back]| LaneCheck {
            key,
            tick: tick as u64,
            count: count as u32,
            front: front as i32,
            back: back as i32,
        })
        .collect();
    let hints = records::<7>(array(v, "sx"))
        .map(|[unit, side, tick, o0, o1, i0, i1]| SplitHint {
            unit: unit as u64,
            side: side as u8,
            tick: tick as u64,
            out: [o0 as u64, o1 as u64],
            inputs: [i0 as u64, i1 as u64],
        })
        .collect();
    BeltSimMsg {
        part: count(v, "part"),
        parts: count(v, "parts"),
        period: int("p").map(|p| p as u32),
        square,
        meta,
        reads: lane_reads(array(v, "sl")),
        walls,
        holds: records::<2>(array(v, "sh")).map(|[key, tick]| (key, tick as u64)).collect(),
        checks,
        packed: records::<3>(array(v, "pu")).map(|[key, front, back]| (key, front as u64, back as u64)).collect(),
        dropped: array(v, "dl").iter().filter_map(Value::as_i64).collect(),
        switched: records::<2>(array(v, "of")).map(|[unit, off]| (unit as u64, off == 1)).collect(),
        hints,
        loaders: records::<4>(array(v, "la"))
            .map(|[key, active, item, stack]| LoaderState {
                key,
                active: active == 1,
                item: item as u32,
                stack: stack as u8,
            })
            .collect(),
    }
}

/// `bs` `sl`: `[key, tick, n, then n x (uid, item, pos, stack)]`, record after record. Stops at
/// the first record that runs past the end.
fn lane_reads(l: &[Value]) -> Vec<LaneRead> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some([key, tick, n]) = ints::<3>(&l[i..]) {
        let start = i + 3;
        let Ok(n) = usize::try_from(n) else { break };
        if n > (l.len() - start) / 4 {
            break;
        }
        let items = records::<4>(&l[start..start + 4 * n])
            .map(|[uid, item, pos, stack]| LaneItem {
                uid: uid as u64,
                item: item as u32,
                pos: pos as i32,
                stack: stack as u8,
            })
            .collect();
        out.push(LaneRead { key, tick: tick as u64, items });
        i = start + 4 * n;
    }
    out
}

/// `pwr`: `i` (the request's id), `x`, `y` (the snapped spot, 1/256 tiles) required; `w` the unit
/// numbers (none when absent).
fn pole_wires(v: &Value) -> Result<ServerMsg> {
    let int = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("pwr: no `{k}`"));
    let units =
        v.get("w").and_then(Value::as_array).map_or_else(Vec::new, |l| l.iter().filter_map(Value::as_u64).collect());
    Ok(ServerMsg::PoleWires { id: int("i")? as u32, x: int("x")?, y: int("y")?, units })
}

/// `chart`: `cx`, `cy` and `si` (the surface) are required. `n` 0 is an uncharted chunk; `same` (the stamp the client
/// holds) an unchanged one; otherwise `n` 32, `z` (the packed picture) and `st` (its stamp) are required. `v` 1 means
/// the chunk is seen now. A palette picture (`pal`) isn't the map's: it is an error, as is anything else malformed.
fn chart(v: &Value) -> Result<ServerMsg> {
    let int = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("chart: no `{k}`"));
    if v.get("pal").is_some() {
        anyhow::bail!("chart: a palette picture is not the map's");
    }
    let part = if let Some(stamp) = v.get("same") {
        ChartPart::Same { stamp: stamp.as_u64().context("chart: `same` is not a stamp")?, visible: visible(v) }
    } else if int("n")? == 0 {
        ChartPart::Uncharted
    } else {
        anyhow::ensure!(int("n")? == 32, "chart: a picture is 32 tiles wide");
        let packed = v.get("z").and_then(Value::as_str).context("chart: no `z`")?.to_owned();
        let stamp = v.get("st").and_then(Value::as_u64).context("chart: no `st`")?;
        ChartPart::Picture { stamp, visible: visible(v), packed }
    };
    let asked = v.get("lay").and_then(Value::as_str).is_some_and(|lay| lay.contains('s'));
    let stops = asked.then(|| {
        array(v, "ov")
            .iter()
            .filter_map(|row| {
                let a = row.as_array()?;
                if a.first()?.as_str()? != "s" {
                    return None;
                }
                Some((fixed_tile(a.get(1)?)?, fixed_tile(a.get(2)?)?, a.get(3)?.as_str()?.to_owned()))
            })
            .collect()
    });
    Ok(ServerMsg::Chart(Chart {
        cx: int("cx")? as i32,
        cy: int("cy")? as i32,
        surface: int("si")? as u32,
        part,
        stops,
    }))
}

/// A fixed-point position (1/256 tile) as tiles; None when it isn't a whole number.
fn fixed_tile(v: &Value) -> Option<f64> {
    Some(v.as_i64()? as f64 / FIXED_ONE)
}

/// `tags`: `si` (the surface) is required. `l` holds `[id, x, y, text, icon type, icon name]` per tag, positions fixed;
/// an icon name of "" means no icon. Malformed rows are left out.
fn tags(v: &Value) -> Result<ServerMsg> {
    let surface = v.get("si").and_then(Value::as_u64).context("tags: no `si`")? as u32;
    let list = array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let icon_name = a.get(5)?.as_str()?;
            let icon = (!icon_name.is_empty())
                .then(|| (a.get(4).and_then(Value::as_str).unwrap_or("item").to_owned(), icon_name.to_owned()));
            Some(Tag {
                id: u32::try_from(a.first()?.as_u64()?).ok()?,
                x: fixed_tile(a.get(1)?)?,
                y: fixed_tile(a.get(2)?)?,
                text: a.get(3)?.as_str()?.to_owned(),
                icon,
            })
        })
        .collect();
    Ok(ServerMsg::Tags(Tags { surface, list }))
}

/// Whether a `chart` says its chunk is seen now (`v` 1).
fn visible(v: &Value) -> bool {
    v.get("v").and_then(Value::as_u64) == Some(1)
}

/// `pq`: `l`: `[[proto id, quality, wire reach, supply area], ...]`. A row short of a field is left out.
fn pole_qualities(v: &Value) -> Vec<PoleQuality> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            Some(PoleQuality {
                proto: u32::try_from(a.first()?.as_u64()?).ok()?,
                quality: a.get(1)?.as_str()?.to_owned(),
                wire: a.get(2)?.as_f64()?,
                supply: a.get(3)?.as_f64()?,
            })
        })
        .collect()
}

/// `u.wd`: the speed in 1/100000 tiles per tick and the orientation in 1/1000 turn.
fn wind(v: &Value) -> Result<ServerMsg> {
    let field = |k: &str| v.get(k).and_then(Value::as_f64).with_context(|| format!("u.wd: no `{k}`"));
    Ok(ServerMsg::Wind { speed: (field("s")? / 100000.0) as f32, orientation: (field("o")? / 1000.0) as f32 })
}

/// `u.md`: `[unit, n, item id x n, unit, n, ...]`, walked like `sl`. Stops at the first record
/// that runs past the end.
fn modules(l: &[Value]) -> Vec<(u64, Vec<u32>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some([unit, n]) = ints::<2>(&l[i..]) {
        let start = i + 2;
        let Ok(n) = usize::try_from(n) else { break };
        if n > l.len() - start {
            break;
        }
        let items = l[start..start + n].iter().filter_map(|v| Some(v.as_i64()? as u32)).collect();
        out.push((unit as u64, items));
        i = start + n;
    }
    out
}

/// `eprops`: `l`: `[[proto id, reaches..., overlay?], ...]`. The `isq` rows of each entry's overlay are kept (those of
/// other kinds left out); an entry without any is left out.
fn entity_props(v: &Value) -> Vec<(u32, Vec<AltRow>)> {
    array(v, "l")
        .iter()
        .filter_map(|entry| {
            let a = entry.as_array()?;
            let id = u32::try_from(a.first()?.as_u64()?).ok()?;
            let rows: Vec<AltRow> = a.get(4)?.get("isq")?.as_array()?.iter().filter_map(alt_row).collect();
            (!rows.is_empty()).then_some((id, rows))
        })
        .collect()
}

/// One `isq` row: `[kind, shift x, shift y, scale, icons a row, rows, separation, lift]`. None for another kind, or a
/// row short of a field.
fn alt_row(v: &Value) -> Option<AltRow> {
    let a = v.as_array()?;
    let kind = match a.first()?.as_str()? {
        "m" => 'm',
        "l" => 'l',
        "a" => 'a',
        _ => return None,
    };
    let num = |i: usize| a.get(i)?.as_f64();
    let whole = |i: usize| u32::try_from(a.get(i)?.as_u64()?).ok();
    Some(AltRow {
        kind,
        shift: [num(1)?, num(2)?],
        scale: num(3)?,
        per_row: whole(4)?,
        max_rows: whole(5)?,
        separation: num(6)?,
        lift: num(7)?,
    })
}

/// An item's quality as the wire has it: None for the normal quality (`""` or `normal`).
fn item_quality(quality: &str) -> Option<String> {
    (!is_normal_quality(quality)).then(|| quality.to_owned())
}

/// A filter's quality: `""` is any quality, the normal one None, another name itself.
fn filter_quality(quality: &str) -> Option<String> {
    if quality.is_empty() { Some(String::new()) } else { item_quality(quality) }
}

/// An item: its name, or `[name, quality]`. None for an entry with no name.
fn alt_item(v: &Value) -> Option<AltItem> {
    let (name, quality) = match v {
        Value::String(name) => (name.as_str(), None),
        Value::Array(a) => (a.first()?.as_str()?, a.get(1).and_then(Value::as_str)),
        _ => return None,
    };
    (!name.is_empty()).then(|| AltItem { name: name.to_owned(), quality: quality.and_then(item_quality) })
}

/// A filter: an item's name, or `[name, quality, comparator]` (the comparator "=" when left out). None when it names
/// neither an item nor a quality.
fn alt_filter(v: &Value) -> Option<AltFilter> {
    let (name, raw, comparator) = match v {
        Value::String(name) => (name.as_str(), None, "="),
        Value::Array(a) => {
            (a.first()?.as_str()?, a.get(1).and_then(Value::as_str), a.get(2).and_then(Value::as_str).unwrap_or("="))
        }
        _ => return None,
    };
    // A quality alone that is normal is kept, so that its icon is drawn; with an item, normal is no mark.
    let quality = match raw {
        Some("normal") if name.is_empty() => Some("normal".to_owned()),
        _ => raw.and_then(filter_quality),
    };
    if name.is_empty() && quality.as_deref().is_none_or(str::is_empty) {
        return None;
    }
    Some(AltFilter { name: name.to_owned(), quality, comparator: comparator.to_owned() })
}

/// A filter list: `[...]`, or `{}` for an empty one. None when it is neither.
fn alt_filters(v: &Value) -> Option<Vec<AltFilter>> {
    match v {
        Value::Array(a) => Some(a.iter().filter_map(alt_filter).collect()),
        Value::Object(o) if o.is_empty() => Some(Vec::new()),
        _ => None,
    }
}

/// A splitter's priority: "l" left, "r" right, and 0 (or anything else) none.
fn priority(v: &Value) -> Side {
    match v.as_str() {
        Some("l") => Side::Left,
        Some("r") => Side::Right,
        _ => Side::None,
    }
}

/// Alt mode's view of a building (`extra.av` or `avu`): `["r", recipe, quality?]`, `["f", filters, blacklist?]`,
/// `["s", filter or 0, input, output]` or `["p", fluid]`. None for another form, or a part that can't be read.
pub fn alt_view(v: &Value) -> Option<AltView> {
    let a = v.as_array()?;
    match a.first()?.as_str()? {
        "r" => Some(AltView::Recipe {
            recipe: a.get(1)?.as_str().filter(|r| !r.is_empty())?.to_owned(),
            quality: a.get(2).and_then(Value::as_str).and_then(item_quality),
        }),
        "f" => Some(AltView::Filters {
            filters: alt_filters(a.get(1)?)?,
            blacklist: a.get(2).and_then(Value::as_u64) == Some(1),
        }),
        "s" => Some(AltView::Splitter {
            filter: match a.get(1)? {
                Value::Number(_) => None,
                filter => alt_filter(filter),
            },
            input: priority(a.get(2)?),
            output: priority(a.get(3)?),
        }),
        "p" => Some(AltView::Pump { fluid: a.get(1)?.as_str().filter(|f| !f.is_empty())?.to_owned() }),
        _ => None,
    }
}

/// `avu`: `l`: `[[unit, view or 0], ...]`. A row with 0 (or no view) says the building shows none now; a row whose
/// view can't be read is left out.
fn alt_views(v: &Value) -> Vec<(u64, Option<AltView>)> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let unit = a.first()?.as_u64()?;
            match a.get(1) {
                None | Some(Value::Number(_)) => Some((unit, None)),
                Some(view) => Some((unit, Some(alt_view(view)?))),
            }
        })
        .collect()
}

/// The `altc` count an Alt-mode message answers (`g`); 0 when missing, which no turning on has.
fn alt_count(v: &Value) -> u32 {
    v.get("g").and_then(Value::as_u64).and_then(|g| u32::try_from(g).ok()).unwrap_or(0)
}

/// `ac`: `l`: `[[unit, item, [more items]?] or [unit], ...]`, items as names or `[name, quality]`. A row with an item
/// that can't be read is left out.
fn alt_chests(v: &Value) -> Vec<(u64, Vec<AltItem>)> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let unit = a.first()?.as_u64()?;
            let mut items = Vec::new();
            if let Some(first) = a.get(1) {
                items.push(alt_item(first)?);
            }
            if let Some(more) = a.get(2) {
                for item in more.as_array()? {
                    items.push(alt_item(item)?);
                }
            }
            Some((unit, items))
        })
        .collect()
}

/// A slot list: 0 for none, else one entry per slot, None for an empty one. None when an entry can't be read.
fn slots(v: &Value) -> Option<Vec<Option<AltItem>>> {
    match v {
        Value::Number(_) => Some(Vec::new()),
        Value::Array(a) => a.iter().map(|s| if s.is_number() { Some(None) } else { alt_item(s).map(Some) }).collect(),
        _ => None,
    }
}

/// `am`: `l`: `[[unit, modules, packs or ammunition?] or [unit], ...]`, each list 0 or a slot per entry (0 an empty
/// one). A row with a slot that can't be read is left out.
fn alt_machines(v: &Value) -> Vec<(u64, AltMachine)> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let unit = a.first()?.as_u64()?;
            let modules = a.get(1).map_or(Some(Vec::new()), slots)?;
            let others = a.get(2).map_or(Some(Vec::new()), slots)?;
            Some((unit, AltMachine { modules, others }))
        })
        .collect()
}

/// `af`: `l`: `[[unit, fluid] or [unit], ...]`.
fn alt_fluids(v: &Value) -> Vec<(u64, Option<String>)> {
    array(v, "l")
        .iter()
        .filter_map(|row| {
            let a = row.as_array()?;
            let unit = a.first()?.as_u64()?;
            let fluid = match a.get(1) {
                None => None,
                Some(f) => Some(f.as_str().filter(|f| !f.is_empty())?.to_owned()),
            };
            Some((unit, fluid))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_come_in_thousandths() {
        let env = parse_line(r#"{"t":"u.sp","k":5,"l":[7,750,9,2500]}"#).unwrap();
        let ServerMsg::Speeds(l) = env.msg else { panic!("not speeds: {:?}", env.msg) };
        assert_eq!(l, vec![(7, 0.75), (9, 2.5)]);
    }

    #[test]
    fn darkness_follows_the_cycle() {
        let c = DayCycle::default();
        assert_eq!(c.darkness(0.0), 0.0);
        assert_eq!(c.darkness(0.25), 0.0);
        assert!((c.darkness(0.35) - 0.425).abs() < 1e-5);
        assert!((c.darkness(0.5) - 0.85).abs() < 1e-5);
        assert!((c.darkness(0.65) - 0.425).abs() < 1e-5);
        assert_eq!(c.darkness(0.8), 0.0);
        assert_eq!(DayCycle { always_day: true, ..c }.darkness(0.5), 0.0);
    }

    #[test]
    fn sky_and_states_decode() {
        let sky = parse_line(r#"{"t":"sky","d":500,"n":850}"#).unwrap();
        assert!(matches!(sky.msg, ServerMsg::Sky(Sky { daytime: 0.5, darkness: 0.85 })));
        let st = parse_line(r#"{"t":"st","l":[7,1,8,0],"lc":[7,16711680],"ao":[7,1]}"#).unwrap();
        let ServerMsg::States(s) = st.msg else { panic!("not states") };
        assert_eq!(s.states, [(7, 1), (8, 0)]);
        assert_eq!(s.lamp_colours, [(7, 0xff0000)]);
        assert_eq!(s.always_on, [(7, true)]);
    }

    #[test]
    fn item_protos_skip_bad_rows() {
        let env =
            parse_line(r#"{"t":"iprotos","part":1,"parts":2,"l":[[3,"iron-plate"],[4,"rail","straight-rail"],["x"]]}"#)
                .unwrap();
        let ServerMsg::ItemProtos(p) = env.msg else { panic!("not item protos") };
        assert_eq!(p, NamedProtos { part: 1, parts: 2, list: vec![(3, "iron-plate".into()), (4, "rail".into())] });
    }

    #[test]
    fn iuse_gives_the_floor_rows_only() {
        let line = r#"{"t":"iuse","part":2,"parts":3,"l":[
            ["concrete","t","concrete","",[3,7]],
            ["hazard-concrete-left","t","hazard-concrete-left","hazard-concrete-right",[4]],
            ["repair-pack","h",2,300],
            ["bad","t","x","",[1,"no"]],
            ["cliff-explosives","c","destroy-cliffs",10,1.5]]}"#;
        let env = parse_line(line).unwrap();
        let ServerMsg::ItemUses { part, parts, floors, repair_tools } = env.msg else { panic!("not item uses") };
        assert_eq!((part, parts), (2, 3));
        assert_eq!(repair_tools, ["repair-pack"]);
        assert_eq!(
            floors,
            vec![
                FloorItem { item: "concrete".into(), tile: "concrete".into(), other: None, on: vec![3, 7] },
                FloorItem {
                    item: "hazard-concrete-left".into(),
                    tile: "hazard-concrete-left".into(),
                    other: Some("hazard-concrete-right".into()),
                    on: vec![4],
                },
            ]
        );
    }

    #[test]
    fn decoratives_come_in_fours() {
        let env = parse_line(r#"{"t":"dec","cx":-1,"cy":2,"l":[5,0,31,200,6,3,4,1]}"#).unwrap();
        let ServerMsg::Decoratives(d) = env.msg else { panic!("not decoratives") };
        assert_eq!((d.cx, d.cy, d.part, d.parts), (-1, 2, 1, 1));
        assert_eq!(
            d.list,
            [Decorative { id: 5, x: 0, y: 31, amount: 200 }, Decorative { id: 6, x: 3, y: 4, amount: 1 }]
        );
    }

    #[test]
    fn dec_needs_its_chunk() {
        assert!(parse_line(r#"{"t":"dec","cx":1,"l":[]}"#).is_err());
    }

    #[test]
    fn tiles_come_in_threes() {
        let env = parse_line(r#"{"t":"tiles","l":[-1,3,7,32,0,9]}"#).unwrap();
        let ServerMsg::Tiles(list) = env.msg else { panic!("not tiles") };
        assert_eq!(list, [(-1, 3, 7), (32, 0, 9)]);
    }

    #[test]
    fn empty_tiles_list_is_empty() {
        let env = parse_line(r#"{"t":"tiles","l":[]}"#).unwrap();
        let ServerMsg::Tiles(list) = env.msg else { panic!("not tiles") };
        assert!(list.is_empty());
    }

    #[test]
    fn hand_events_come_in_nines() {
        let env = parse_line(r#"{"t":"ie","l":[1,77,1000,2,9,0,512,-256,33, 5,78,1001,0,0,0,0,0,0]}"#).unwrap();
        let ServerMsg::HandEvents(e) = env.msg else { panic!("not hand events") };
        assert_eq!(e.len(), 2);
        assert_eq!(e[0], HandEvent { kind: 1, unit: 77, tick: 1000, a: 2, b: 9, c: 0, hand: [512, -256], belt: 33 });
        assert_eq!((e[1].kind, e[1].unit, e[1].tick), (5, 78, 1001));
    }

    #[test]
    fn fast_transfer_left_decodes() {
        let env = parse_line(r#"{"t":"fst","r":12,"g":3,"left":2}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::FastLeft { drag: 3, left: 2 }));
        assert_eq!(env.r, Some(12));
    }

    #[test]
    fn picked_up_items_decode() {
        let line =
            r#"{"t":"pku","k":900,"l":[["iron-plate",1,2560,-512,817,18001,0,7],["coal",5,0,0,0,0,0,9],["bad"]]}"#;
        let ServerMsg::PickedUp(p) = parse_line(line).unwrap().msg else { panic!("not pku") };
        assert_eq!(p.tick, 900);
        assert_eq!(
            p.items,
            [
                PickedItem { item: 7, count: 1, at: [2560, -512], key: 817, uid: 18001, left: 0 },
                PickedItem { item: 9, count: 5, at: [0, 0], key: 0, uid: 0, left: 0 },
            ]
        );
    }

    #[test]
    fn health_round_decodes_units_and_thousandths() {
        let line = r#"{"t":"hp","k":900,"part":2,"parts":2,"l":[41,250,42,1000,43,"x",44,70000]}"#;
        let ServerMsg::Health { part, parts, list } = parse_line(line).unwrap().msg else { panic!("not hp") };
        assert_eq!((part, parts), (2, 2));
        // The record with a text field and the one too big for a u16 are skipped.
        assert_eq!(list, [(41, 250), (42, 1000)]);
        let empty = parse_line(r#"{"t":"hp","k":900,"l":[]}"#).unwrap();
        let ServerMsg::Health { part, parts, list } = empty.msg else { panic!("not hp") };
        assert_eq!((part, parts), (1, 1));
        assert!(list.is_empty());
    }

    #[test]
    fn ground_items_decode_in_fixed_point() {
        let line = r#"{"t":"gi","k":700,"part":2,"parts":3,"l":[1,256,-512,4,0,128,9,"bad",3]}"#;
        let ServerMsg::GroundItems { part, parts, items } = parse_line(line).unwrap().msg else { panic!("not gi") };
        assert_eq!((part, parts), (2, 3));
        // The record with a text field is skipped; the other two are read as they are.
        assert_eq!(items, [GroundItem { item: 1, at: [256, -512] }, GroundItem { item: 4, at: [0, 128] }]);
    }

    #[test]
    fn an_empty_ground_items_update_and_missing_part_counts() {
        let empty = parse_line(r#"{"t":"gi","k":700,"part":1,"parts":1,"l":[]}"#).unwrap();
        let ServerMsg::GroundItems { part, parts, items } = empty.msg else { panic!("not gi") };
        assert_eq!((part, parts), (1, 1));
        assert!(items.is_empty());
        let bare = parse_line(r#"{"t":"gi","k":700,"l":[7,0,0]}"#).unwrap();
        let ServerMsg::GroundItems { part, parts, items } = bare.msg else { panic!("not gi") };
        assert_eq!((part, parts), (1, 1), "a missing part and parts count as one part");
        assert_eq!(items, [GroundItem { item: 7, at: [0, 0] }]);
    }

    #[test]
    fn belt_sim_parts_decode() {
        let line = r#"{"t":"bs","k":50,"p":6,"fx":0,"fy":256,"fr":24,"lm":[81,1,256,8,0,128,128,128,256,128,0,0],
            "sl":[81,48,2,10,3,0,1,11,3,64,2, 82,49,0],"pc":[81,48,2,0,64],"dl":[90],"of":[10,1,11,0]}"#;
        let env = parse_line(line).unwrap();
        let ServerMsg::BeltSim(b) = env.msg else { panic!("not belt sim") };
        assert_eq!(b.square, Some(([0, 256], 24)));
        assert_eq!(b.period, Some(6));
        assert_eq!(b.meta.len(), 1);
        assert_eq!(b.meta[0].key, 81);
        assert_eq!(b.meta[0].points, [[0, 128], [128, 128], [256, 128]]);
        assert_eq!(b.reads.len(), 2);
        assert_eq!(b.reads[0].key, 81);
        assert_eq!(b.reads[0].tick, 48);
        assert_eq!(
            b.reads[0].items,
            [LaneItem { uid: 10, item: 3, pos: 0, stack: 1 }, LaneItem { uid: 11, item: 3, pos: 64, stack: 2 },]
        );
        assert_eq!((b.reads[1].key, b.reads[1].items.len()), (82, 0));
        assert_eq!(b.checks, [LaneCheck { key: 81, tick: 48, count: 2, front: 0, back: 64 }]);
        assert_eq!(b.dropped, [90]);
        assert_eq!(b.switched, [(10, true), (11, false)]);
    }

    #[test]
    fn loader_states_come_in_fours() {
        // The last record is cut short: it is dropped.
        let env = parse_line(r#"{"t":"bs","la":[9,1,3,2, 10,0,0,0, 11,1]}"#).unwrap();
        let ServerMsg::BeltSim(b) = env.msg else { panic!("not belt sim") };
        assert_eq!(
            b.loaders,
            [
                LoaderState { key: 9, active: true, item: 3, stack: 2 },
                LoaderState { key: 10, active: false, item: 0, stack: 0 },
            ]
        );
    }

    #[test]
    fn belt_sim_without_square_or_period() {
        let env = parse_line(r#"{"t":"bs","k":50,"fx":0,"fy":256}"#).unwrap();
        let ServerMsg::BeltSim(b) = env.msg else { panic!("not belt sim") };
        assert_eq!((b.square, b.period, b.part, b.parts), (None, None, 1, 1));
        assert!(b.reads.is_empty() && b.meta.is_empty());
    }

    #[test]
    fn lane_reads_stop_at_a_short_record() {
        // The second record claims three items but only one is there: it and the rest are dropped.
        let env = parse_line(r#"{"t":"bs","sl":[81,48,1,10,3,0,1, 82,49,3,11,3,0,1]}"#).unwrap();
        let ServerMsg::BeltSim(b) = env.msg else { panic!("not belt sim") };
        assert_eq!(b.reads.len(), 1);
        assert_eq!(b.reads[0].items, [LaneItem { uid: 10, item: 3, pos: 0, stack: 1 }]);
    }

    #[test]
    fn statuses_come_in_twos() {
        let env = parse_line(r#"{"t":"u.ss","l":[7,3,8,1]}"#).unwrap();
        let ServerMsg::Statuses(s) = env.msg else { panic!("not statuses") };
        assert_eq!(s, [(7, 3), (8, 1)]);
    }

    #[test]
    fn guns_come_per_slot_with_the_selected_one() {
        let env = parse_line(
            r#"{"t":"guns","sel":2,"l":[["submachine-gun","firearm-magazine",10,12,30],["","",0,0,0],["shotgun"]]}"#,
        )
        .unwrap();
        let ServerMsg::Guns(g) = env.msg else { panic!("not guns") };
        assert_eq!((g.selected, g.vehicle), (2, None));
        assert_eq!(g.slots.len(), 3);
        assert_eq!(
            g.slots[0],
            GunSlot {
                gun: "submachine-gun".into(),
                ammo: "firearm-magazine".into(),
                magazines: 10,
                rounds: 12,
                magazine_size: 30
            }
        );
        assert_eq!(g.slots[1], GunSlot::default());
        // An older mod sends the first three values only.
        assert_eq!(g.slots[2], GunSlot { gun: "shotgun".into(), ..GunSlot::default() });
    }

    #[test]
    fn guns_in_a_vehicle_carry_its_unit_and_a_missing_selection_is_slot_one() {
        let env = parse_line(r#"{"t":"guns","l":[["tank-cannon","",0,0,0]],"v":77}"#).unwrap();
        let ServerMsg::Guns(g) = env.msg else { panic!("not guns") };
        assert_eq!((g.selected, g.vehicle), (1, Some(77)));
    }

    #[test]
    fn history_names_its_action() {
        let env = parse_line(r#"{"t":"hist","h":42,"what":"build","r":3}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::History { id: 42 }), "{:?}", env.msg);
        assert!(parse_line(r#"{"t":"hist","what":"build"}"#).is_err());
    }

    #[test]
    fn pole_wires_answer_says_its_spot_and_units() {
        let env = parse_line(r#"{"t":"pwr","i":5,"x":1280,"y":-512,"w":[7,9]}"#).unwrap();
        let ServerMsg::PoleWires { id, x, y, units } = env.msg else { panic!("not pole wires: {:?}", env.msg) };
        assert_eq!((id, x, y), (5, 1280, -512));
        assert_eq!(units, [7, 9]);
    }

    #[test]
    fn a_blocked_spot_has_no_units() {
        let env = parse_line(r#"{"t":"pwr","i":6,"x":0,"y":0,"w":[]}"#).unwrap();
        let ServerMsg::PoleWires { units, .. } = env.msg else { panic!("not pole wires") };
        assert!(units.is_empty());
    }

    #[test]
    fn chart_says_a_picture_uncharted_or_the_same_stamp() {
        let pic = r#"{"t":"chart","cx":-2,"cy":5,"si":1,"n":32,"z":"eJw=","v":1,"st":99}"#;
        let ServerMsg::Chart(c) = parse_line(pic).unwrap().msg else { panic!("not a chart") };
        assert_eq!((c.cx, c.cy, c.surface), (-2, 5, 1));
        assert_eq!(c.part, ChartPart::Picture { stamp: 99, visible: true, packed: "eJw=".into() });

        let same = r#"{"t":"chart","cx":0,"cy":0,"si":1,"same":99,"v":0}"#;
        let ServerMsg::Chart(c) = parse_line(same).unwrap().msg else { panic!("not a chart") };
        assert_eq!(c.part, ChartPart::Same { stamp: 99, visible: false });

        let none = r#"{"t":"chart","cx":0,"cy":0,"si":1,"n":0}"#;
        let ServerMsg::Chart(c) = parse_line(none).unwrap().msg else { panic!("not a chart") };
        assert_eq!(c.part, ChartPart::Uncharted);
    }

    #[test]
    fn chart_with_a_palette_or_no_picture_is_an_error() {
        assert!(parse_line(r#"{"t":"chart","cx":0,"cy":0,"si":1,"n":32,"pal":"x","px":"y","st":1}"#).is_err());
        assert!(parse_line(r#"{"t":"chart","cx":0,"cy":0,"si":1,"n":32,"st":1}"#).is_err(), "no z");
        assert!(parse_line(r#"{"t":"chart","cx":0,"cy":0,"n":0}"#).is_err(), "no si");
    }

    #[test]
    fn chart_takes_the_stops_of_ov_and_skips_the_other_kinds() {
        let line = r#"{"t":"chart","cx":0,"cy":0,"si":1,"same":9,"v":1,"lay":"se","ov":[["s",512,-256,"Depot"],["e",0,0,3],["s",1,2,""]]}"#;
        let ServerMsg::Chart(c) = parse_line(line).unwrap().msg else { panic!("not a chart") };
        assert_eq!(c.part, ChartPart::Same { stamp: 9, visible: true });
        let stops = vec![(2.0, -1.0, "Depot".to_owned()), (1.0 / 256.0, 2.0 / 256.0, String::new())];
        assert_eq!(c.stops, Some(stops));
        let stops = |line: &str| {
            let ServerMsg::Chart(c) = parse_line(line).unwrap().msg else { panic!("not a chart") };
            c.stops
        };
        let none_there = r#"{"t":"chart","cx":0,"cy":0,"si":1,"same":9,"v":1,"lay":"s"}"#;
        assert_eq!(stops(none_there), Some(vec![]), "made with the stops, and there are none");
        let without = r#"{"t":"chart","cx":0,"cy":0,"si":1,"same":9,"v":1}"#;
        assert_eq!(stops(without), None, "made without the stops");
    }

    #[test]
    fn tags_say_their_places_text_and_icon() {
        let line = r#"{"t":"tags","si":2,"l":[[7,512,-768,"Iron",
            "item","iron-plate"],[8,0,0,"","",""],[9,256,256,"bad","fluid"]]}"#;
        let ServerMsg::Tags(tags) = parse_line(line).unwrap().msg else { panic!("not tags") };
        assert_eq!(tags.surface, 2);
        assert_eq!(
            tags.list,
            [
                Tag { id: 7, x: 2.0, y: -3.0, text: "Iron".into(), icon: Some(("item".into(), "iron-plate".into())) },
                Tag { id: 8, x: 0.0, y: 0.0, text: String::new(), icon: None },
            ],
            "a row too short is left out"
        );
        let ServerMsg::Tags(none) = parse_line(r#"{"t":"tags","si":1,"l":[]}"#).unwrap().msg else {
            panic!("not tags")
        };
        assert!(none.list.is_empty());
        assert!(parse_line(r#"{"t":"tags","l":[]}"#).is_err(), "no si");
    }

    #[test]
    fn pole_wires_need_their_spot() {
        assert!(parse_line(r#"{"t":"pwr","i":6,"y":0,"w":[]}"#).is_err());
    }

    #[test]
    fn pq_reads_each_pole_quality_with_its_reaches() {
        let line = r#"{"t":"pq","l":[[12,"rare",13,5.5],[12,"bad"]]}"#;
        let ServerMsg::PoleQualities(list) = parse_line(line).unwrap().msg else { panic!("not pole qualities") };
        assert_eq!(
            list,
            [PoleQuality { proto: 12, quality: "rare".into(), wire: 13.0, supply: 5.5 }],
            "a row short of a field is left out"
        );
        let ServerMsg::PoleQualities(none) = parse_line(r#"{"t":"pq","l":[]}"#).unwrap().msg else {
            panic!("not pole qualities")
        };
        assert!(none.is_empty());
    }

    #[test]
    fn wind_comes_in_fixed_point() {
        let env = parse_line(r#"{"t":"u.wd","s":2000,"o":250}"#).unwrap();
        let ServerMsg::Wind { speed, orientation } = env.msg else { panic!("not wind: {:?}", env.msg) };
        assert!((speed - 0.02).abs() < 1e-6);
        assert!((orientation - 0.25).abs() < 1e-6);
    }

    #[test]
    fn wind_without_a_speed_is_skipped() {
        assert!(parse_line(r#"{"t":"u.wd","o":250}"#).is_err());
    }

    #[test]
    fn modules_come_counted() {
        let env = parse_line(r#"{"t":"u.md","l":[7,2,40,41,8,0]}"#).unwrap();
        let ServerMsg::Modules(m) = env.msg else { panic!("not modules") };
        assert_eq!(m, [(7, vec![40, 41]), (8, vec![])]);
    }

    #[test]
    fn me_carries_walking_shooting_and_vehicle_fields() {
        let env = parse_line(r#"{"t":"me","u":5,"x":256,"y":-512,"d":4,"w":1,"a":125,"sh":1,"m":40,"v":9,"vs":-150}"#)
            .unwrap();
        let ServerMsg::Me(m) = env.msg else { panic!("not me") };
        assert_eq!(m.u, 5);
        assert_eq!((m.x, m.y, m.d), (256, -512, 4));
        assert_eq!((m.w, m.a, m.sh, m.m, m.v, m.vs), (1, Some(125), 1, Some(40), Some(9), Some(-150)));
    }

    #[test]
    fn shot_carries_the_unit_gun_ammo_and_target() {
        let env =
            parse_line(r#"{"t":"shot","u":5,"g":"submachine-gun","a":"firearm-magazine","x":-256,"y":512}"#).unwrap();
        let ServerMsg::Shot(s) = env.msg else { panic!("not a shot") };
        assert_eq!(s, Shot { unit: 5, gun: "submachine-gun".into(), ammo: "firearm-magazine".into(), x: -256, y: 512 });
        // The gun and ammo may be missing: then they are empty.
        let env = parse_line(r#"{"t":"shot","u":5,"x":0,"y":0}"#).unwrap();
        let ServerMsg::Shot(s) = env.msg else { panic!("not a shot") };
        assert_eq!((s.gun.as_str(), s.ammo.as_str()), ("", ""));
        // A shot without its target is refused.
        assert!(parse_line(r#"{"t":"shot","u":5,"g":"x"}"#).is_err());
    }

    #[test]
    fn pj_reads_projectiles_explosions_and_ended_records() {
        let env =
            parse_line(r#"{"t":"pj","p":[7,"bullet",256,512,8,"rocket",0,0],"x":["explosion",10,20],"e":[7,300,400]}"#)
                .unwrap();
        let ServerMsg::Flying(f) = env.msg else { panic!("not pj") };
        assert_eq!(
            f.projectiles,
            vec![
                FlyingRec { id: 7, name: "bullet".into(), x: 256, y: 512 },
                FlyingRec { id: 8, name: "rocket".into(), x: 0, y: 0 },
            ]
        );
        assert_eq!(f.explosions, vec![("explosion".to_string(), 10, 20)]);
        assert_eq!(f.ended, vec![(7, 300, 400)]);
    }

    #[test]
    fn pj_leaves_out_an_incomplete_last_record() {
        // Eleven projectile numbers: two records and three numbers left over; the ended list has two numbers left.
        let env = parse_line(
            r#"{"t":"pj","p":[7,"bullet",256,512,8,"rocket",0,0,9,"x",1],"x":["a",1,2,"b",3],"e":[7,300,400,8,1]}"#,
        )
        .unwrap();
        let ServerMsg::Flying(f) = env.msg else { panic!("not pj") };
        assert_eq!(f.projectiles.len(), 2);
        assert_eq!(f.explosions, vec![("a".to_string(), 1, 2)]);
        assert_eq!(f.ended, vec![(7, 300, 400)]);
        // A message with none of the lists is empty.
        let env = parse_line(r#"{"t":"pj"}"#).unwrap();
        let ServerMsg::Flying(f) = env.msg else { panic!("not pj") };
        assert_eq!(f, Flying::default());
    }

    #[test]
    fn me_without_the_new_fields_gives_defaults() {
        let env = parse_line(r#"{"t":"me","u":5,"x":0,"y":0}"#).unwrap();
        let ServerMsg::Me(m) = env.msg else { panic!("not me") };
        assert_eq!((m.d, m.w, m.a, m.sh, m.m, m.v, m.vs), (0, 0, None, 0, None, None, None));
    }

    #[test]
    fn me_carries_the_health_when_sent() {
        let env = parse_line(r#"{"t":"me","u":5,"x":0,"y":0,"hp":125,"mhp":250}"#).unwrap();
        let ServerMsg::Me(m) = env.msg else { panic!("not me") };
        assert_eq!((m.hp, m.mhp), (Some(125), Some(250)));
        let env = parse_line(r#"{"t":"me","u":5,"x":0,"y":0}"#).unwrap();
        let ServerMsg::Me(m) = env.msg else { panic!("not me") };
        assert_eq!((m.hp, m.mhp), (None, None));
    }

    #[test]
    fn dead_carries_the_wait_and_the_place_when_there_is_one() {
        let env = parse_line(r#"{"t":"dead","k":900,"left":600,"x":256,"y":-512}"#).unwrap();
        assert_eq!(env.tick, Some(900));
        assert!(matches!(env.msg, ServerMsg::Dead { left: 600, at: Some([256, -512]) }));
        // No wait is the Respawn button's; one coordinate alone is no place.
        let env = parse_line(r#"{"t":"dead","x":1}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Dead { left: 0, at: None }));
    }

    #[test]
    fn me_carries_the_mined_position() {
        let env = parse_line(r#"{"t":"me","u":5,"x":0,"y":0,"m":40,"mx":512,"my":-256}"#).unwrap();
        let ServerMsg::Me(m) = env.msg else { panic!("not me") };
        assert_eq!((m.m, m.mx, m.my), (Some(40), Some(512), Some(-256)));
    }

    #[test]
    fn cinfo_is_decoded_and_unknown_fields_are_ignored() {
        let env = parse_line(r#"{"t":"cinfo","k":5,"run":1300,"eqmv":0,"reach":100,"pick":10,"craft":1000}"#).unwrap();
        let ServerMsg::CharInfo(c) = env.msg else { panic!("not cinfo: {:?}", env.msg) };
        assert_eq!((c.run, c.eqmv, c.reach, c.pick), (1300, 0, 100, 10));
        assert_eq!((c.mine, c.rreach), (0, 0));
    }

    #[test]
    fn cinfo_build_distance_is_read() {
        let env = parse_line(r#"{"t":"cinfo","k":5,"build":100}"#).unwrap();
        let ServerMsg::CharInfo(c) = env.msg else { panic!("not cinfo") };
        assert_eq!(c.build, 100);
    }

    #[test]
    fn qb_gives_the_page_and_its_item_names() {
        let env = parse_line(r#"{"t":"qb","p":2,"sel":0,"held":"","l":["iron-chest","",5]}"#).unwrap();
        let ServerMsg::Quickbar { page, pages, items } = env.msg else { panic!("not qb") };
        assert_eq!(page, 2);
        assert_eq!(pages, [2, 3, 4, 5], "no pg: each row is the page after the one above");
        assert_eq!(items, [Some(ItemId::normal("iron-chest")), None, None]);
        let env = parse_line(r#"{"t":"qb","l":[]}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Quickbar { page: 1, .. }));
    }

    #[test]
    fn qb_gives_each_slot_its_quality_from_lq() {
        let env = parse_line(r#"{"t":"qb","l":["inserter","belt",""],"lq":[[2,"rare"],[3,"normal"]]}"#).unwrap();
        let ServerMsg::Quickbar { items, .. } = env.msg else { panic!("not qb") };
        assert_eq!(items, [Some(ItemId::normal("inserter")), Some(ItemId::new("belt", "rare")), None]);
    }

    #[test]
    fn inserter_and_splitter_read_their_filter_qualities() {
        let line = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":3,"f":["plate","gear",""],
            "fq":[[ "rare","="],0,["","" ]]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let settings = gui.inserter.unwrap();
        assert_eq!(
            settings.filter_quality,
            [Some(("rare".to_string(), "=".to_string())), None, Some((String::new(), String::new()))],
            "a 0 is no filter; normal with = is none too"
        );
        let line = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":2,"f":["plate"],"fq":[["normal",">"]]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.inserter.unwrap().filter_quality, [Some(("normal".to_string(), ">".to_string())), None]);
        let line = r#"{"t":"gui","u":6,"kind":"splitter","spl":{"i":"left","f":"plate","fq":["uncommon","≠"]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.splitter.unwrap().filter_quality, Some(("uncommon".to_string(), "≠".to_string())));
    }

    #[test]
    fn an_item_less_filter_keeps_normal_with_equal_and_an_item_does_not() {
        let line = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":3,"f":["plate","",""],
            "fq":[["normal","="],["normal","="],["rare",">"]]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(
            gui.inserter.unwrap().filter_quality,
            [None, Some(("normal".to_string(), "=".to_string())), Some(("rare".to_string(), ">".to_string()))],
            "an item's normal with = is none; an item-less filter is its quality alone"
        );
        let line = r#"{"t":"gui","u":6,"kind":"splitter","spl":{"i":"left","f":"","fq":["normal","="]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.splitter.unwrap().filter_quality, Some(("normal".to_string(), "=".to_string())));
        let line = r#"{"t":"gui","u":6,"kind":"splitter","spl":{"i":"left","f":"plate","fq":["normal","="]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.splitter.unwrap().filter_quality, None, "with an item, normal with = is none");
    }

    #[test]
    fn a_request_keeps_any_quality_as_empty_and_reads_its_comparator() {
        let line = r#"{"t":"gui","u":8,"kind":"car","lc":{"tu":1,"on":0,"sec":[{"i":1,"g":"","on":1,"m":1,"man":1,
            "f":[["plate","",0,-1,"",-1,1],["plate","rare",0,-1,"",-1,2,"≥"],["plate","normal",5,9,"",-1,3]]}],"gr":[]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let requests = &gui.logistics.unwrap().sections[0].requests;
        let got: Vec<(&str, &str, &str)> =
            requests.iter().map(|r| (r.quality.as_str(), r.comparator.as_str(), r.item.as_str())).collect();
        assert_eq!(
            got,
            [("", "=", "plate"), ("rare", "≥", "plate"), ("normal", "=", "plate")],
            "any quality is \"\"; the comparator is \"=\" when the row has none"
        );
    }

    #[test]
    fn quals_reads_each_quality_with_its_level_and_unlocked_flag_in_order() {
        let line = r#"{"t":"quals","l":[["normal",0,1,"ffffff"],["uncommon",1,0,"1eff00"],["bad"]]}"#;
        let ServerMsg::Qualities(list) = parse_line(line).unwrap().msg else { panic!("not qualities") };
        assert_eq!(
            list,
            [
                QualityInfo { name: "normal".into(), level: 0, unlocked: true },
                QualityInfo { name: "uncommon".into(), level: 1, unlocked: false },
            ],
            "a row without a level is left out"
        );
        let ServerMsg::Qualities(none) = parse_line(r#"{"t":"quals","l":[]}"#).unwrap().msg else {
            panic!("not qualities")
        };
        assert!(none.is_empty());
    }

    #[test]
    fn a_vehicle_s_logistics_are_read_and_a_chest_s_lc_is_not() {
        // A car's lc: its sections (empty `f` as `{}`, slot numbers kept), its groups, trash unrequested.
        let line = r#"{"t":"gui","u":8,"kind":"car","lc":{"tu":1,"on":0,"sec":[{"i":1,"g":"Ammo","on":1,"m":2.0,"man":1,"f":[["iron-plate","",50,200,"",-1,3],["wood","normal",5,-1,"",-1,1]]},{"i":2,"g":"","on":0,"m":1,"man":1,"f":{}}],"gr":[["Ammo",1],["Bus",0]]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(
            gui.logistics,
            Some(Logistics {
                on: false,
                trash_unrequested: true,
                sections: vec![
                    Section {
                        index: 1,
                        group: "Ammo".into(),
                        active: true,
                        multiplier: 2.0,
                        manual: true,
                        requests: vec![
                            Request {
                                slot: 3,
                                item: "iron-plate".into(),
                                quality: String::new(),
                                comparator: "=".into(),
                                min: 50,
                                max: Some(200)
                            },
                            Request {
                                slot: 1,
                                item: "wood".into(),
                                quality: "normal".into(),
                                comparator: "=".into(),
                                min: 5,
                                max: None
                            },
                        ],
                    },
                    Section {
                        index: 2,
                        group: String::new(),
                        active: false,
                        multiplier: 1.0,
                        manual: true,
                        requests: vec![],
                    },
                ],
                groups: Some(vec![("Ammo".into(), 1), ("Bus".into(), 0)]),
            })
        );
        // Without `gr` the groups are not sent (None), and a car's lc with `on` 1 and no sections is on.
        let line = r#"{"t":"gui","u":8,"kind":"car","lc":{"tu":0,"on":1,"sec":{}}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let logistics = gui.logistics.expect("a vehicle's lc with on");
        assert!(
            logistics.on && !logistics.trash_unrequested && logistics.sections.is_empty() && logistics.groups.is_none()
        );
        // A chest's lc has no on: nothing is read.
        let chest = r#"{"t":"gui","u":4,"kind":"container","lc":{"tu":0,"rb":1,"sec":[]}}"#;
        let ServerMsg::Gui(gui) = parse_line(chest).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.logistics, None);
    }

    #[test]
    fn an_older_bridge_s_rows_are_the_pages_after_each_other_from_the_top_row() {
        // Page 1 without pg: rows 1 and 2 are pages 1 and 2, not 1 and 1.
        let env = parse_line(r#"{"t":"qb","p":1,"l":[]}"#).unwrap();
        let ServerMsg::Quickbar { pages, .. } = env.msg else { panic!("not qb") };
        assert_eq!(pages, [1, 2, 3, 4]);
        // Page 10 wraps to 1 after it.
        let env = parse_line(r#"{"t":"qb","p":10,"l":[]}"#).unwrap();
        let ServerMsg::Quickbar { pages, .. } = env.msg else { panic!("not qb") };
        assert_eq!(pages, [10, 1, 2, 3]);
        // A short pg keeps its rows and fills the rest from the top row's page.
        let env = parse_line(r#"{"t":"qb","p":4,"pg":[7],"l":[]}"#).unwrap();
        let ServerMsg::Quickbar { pages, .. } = env.msg else { panic!("not qb") };
        assert_eq!(pages, [7, 5, 6, 7]);
    }

    #[test]
    fn qb_gives_every_rows_page_when_it_has_them() {
        let env = parse_line(r#"{"t":"qb","p":1,"pg":[1,2,3,4],"l":[]}"#).unwrap();
        let ServerMsg::Quickbar { page, pages, .. } = env.msg else { panic!("not qb") };
        assert_eq!((page, pages), (1, vec![1, 2, 3, 4]));
    }

    #[test]
    fn slots_gives_the_main_inventory_and_skips_what_is_not_a_stack() {
        let env =
            parse_line(r#"{"t":"slots","l":{"main":[["iron-plate",50],0,["copper-cable",7,"rare"]],"guns":[0]}}"#)
                .unwrap();
        let ServerMsg::Slots { main, trash, filters, .. } = env.msg else { panic!("not slots") };
        let want = vec![Some((ItemId::normal("iron-plate"), 50)), None, Some((ItemId::new("copper-cable", "rare"), 7))];
        assert_eq!((main, trash, filters.len()), (Some(want), None, 0));
        let env = parse_line(r#"{"t":"slots","l":{}}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Slots { main: None, trash: None, .. }));
    }

    #[test]
    fn gui_gives_the_screen_its_slots_limit_and_status() {
        let line = r#"{"t":"gui","u":5,"p":12,"kind":"container","status":"normal","inv":{},"slots":{"chest":[["iron-plate",50],0],"trash":[]},"bar":1}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!((gui.unit, gui.proto, gui.kind.as_str()), (5, 12, "container"));
        assert_eq!((gui.status.as_deref(), gui.bar, gui.closed), (Some("normal"), Some(1), false));
        let chest = vec![Some((ItemId::normal("iron-plate"), 50)), None];
        assert!(gui.slots.contains(&("chest".to_string(), chest)), "the chest's slots by role");
        assert!(gui.slots.contains(&("trash".to_string(), Vec::new())), "an empty list is kept");
    }

    #[test]
    fn gui_closed_has_only_its_unit_and_an_empty_slots_object_is_none() {
        let ServerMsg::Gui(gui) = parse_line(r#"{"t":"gui","u":5,"closed":true}"#).unwrap().msg else {
            panic!("not gui")
        };
        assert_eq!(*gui, GuiState { unit: 5, closed: true, ..Default::default() });
        let ServerMsg::Gui(gui) = parse_line(r#"{"t":"gui","u":6,"slots":[],"bar":70000000000}"#).unwrap().msg else {
            panic!("not gui")
        };
        assert!(gui.slots.is_empty());
        assert_eq!(gui.bar, None, "a limit too big for a u32 is none");
    }

    #[test]
    fn gui_reads_a_crafter_s_recipe_window_fields() {
        let line = r#"{"t":"gui","u":3,"p":7,"kind":"crafter","status":"working","recipe":"gear","fixed":1,
            "rd":{"i":[["item","iron-plate",2]],"o":[["item","iron-gear-wheel",1]],"e":0.5},
            "pr":250,"ps":1500,"pb":100,"bp":40,"bn":700,"fb":[["water",20,100,15]],
            "rl":["gear","pipe"],"rg":[["intermediate-products","a","a iron","a"],["intermediate-products","a","a iron","b"]]}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.recipe.as_deref(), Some("gear"));
        assert!(gui.fixed);
        let craft = gui.craft.expect("rd is read");
        assert_eq!(craft.seconds, 0.5);
        assert_eq!(craft.ingredients[0].name, "iron-plate");
        assert_eq!(craft.products[0].name, "iron-gear-wheel");
        assert_eq!(
            (gui.progress, gui.rate, gui.bonus, gui.burning),
            (Some(250), Some(1500), Some((100, 40)), Some(700))
        );
        assert_eq!(gui.fluids, [("water".to_string(), 20)]);
        let recipes = gui.recipes.expect("rl with rg");
        assert_eq!(recipes.len(), 2);
        assert_eq!(recipes[1].name, "pipe");
        assert_eq!(recipes[1].order, "b");
        assert_eq!(recipes[1].subgroup, "a iron", "the subgroup entry is kept whole");
        assert_eq!(recipes[1].subgroup_order, "a iron");
    }

    #[test]
    fn gui_reads_a_temperature_and_a_vehicle_s_guns() {
        let line = r#"{"t":"gui","u":8,"kind":"car","tc":12973,"guns":["a","b"]}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.temperature, Some(12973));
        assert_eq!(gui.guns, ["a".to_string(), "b".to_string()]);
        let plain = r#"{"t":"gui","u":9,"kind":"car","guns":{}}"#;
        let ServerMsg::Gui(gui) = parse_line(plain).unwrap().msg else { panic!("not gui") };
        assert_eq!((gui.temperature, gui.guns.is_empty()), (None, true), "without them: none, and empty");
    }

    #[test]
    fn gui_reads_a_lab_a_drill_and_unequal_recipe_lists() {
        let lab = r#"{"t":"gui","u":4,"kind":"lab","li":["automation-science-pack"],"ld":[[1,500]],"rl":{},"rg":{}}"#;
        let ServerMsg::Gui(gui) = parse_line(lab).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.lab, Some(vec!["automation-science-pack".to_string()]));
        assert_eq!(gui.packs, [(1, 500)]);
        assert_eq!(gui.recipes, Some(Vec::new()), "an empty list may come as {{}}");
        let drill = r#"{"t":"gui","u":5,"kind":"other","mp":300,"mt":"iron-ore","mr":0,"rl":["a"],"rg":[]}"#;
        let ServerMsg::Gui(gui) = parse_line(drill).unwrap().msg else { panic!("not gui") };
        assert_eq!((gui.progress, gui.target.as_deref(), gui.yield_rate), (Some(300), Some("iron-ore"), Some(0)));
        assert_eq!(gui.recipes, None, "unequal lists: no recipes");
        assert_eq!(gui.packs, [], "no ld: none");
    }

    #[test]
    fn gui_reads_an_inserter_s_settings_with_its_filters_cut_or_filled_to_n() {
        let line = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":5,"f":["iron-plate"],"use":1,"m":"blacklist",
            "st":2,"max":3,"h":["iron-plate",2],"sp":0}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let want = InserterSettings {
            hand: Some(("iron-plate".into(), 2)),
            filters: vec!["iron-plate".into(), String::new(), String::new(), String::new(), String::new()],
            filter_quality: vec![None; 5],
            use_filters: true,
            blacklist: true,
            size: 2,
            max: 3,
        };
        assert_eq!(gui.inserter, Some(want), "one filter is filled to five");
        let cut = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":2,"f":["a","b","c"]}}"#;
        let ServerMsg::Gui(gui) = parse_line(cut).unwrap().msg else { panic!("not gui") };
        let settings = gui.inserter.unwrap();
        assert_eq!(settings.filters, ["a", "b"], "three are cut to two");
        assert_eq!((settings.hand, settings.use_filters, settings.size, settings.max), (None, false, 0, 1));
        let empty = r#"{"t":"gui","u":4,"kind":"inserter","ins":{"n":5,"f":{}}}"#;
        let ServerMsg::Gui(gui) = parse_line(empty).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.inserter.unwrap().filters, [""; 5], "an empty object is an empty list");
    }

    #[test]
    fn gui_reads_a_splitter_s_sides_and_filter_and_a_chest_has_neither() {
        let line = r#"{"t":"gui","u":6,"kind":"splitter","spl":{"i":"left","o":"none","f":"iron-plate"}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let want = SplitterSettings {
            input: Side::Left,
            output: Side::None,
            filter: "iron-plate".into(),
            filter_quality: None,
        };
        assert_eq!(gui.splitter, Some(want));
        assert_eq!(gui.inserter, None);
        let odd = r#"{"t":"gui","u":6,"kind":"splitter","spl":{"i":"up","f":""}}"#;
        let ServerMsg::Gui(gui) = parse_line(odd).unwrap().msg else { panic!("not gui") };
        let settings = gui.splitter.unwrap();
        assert_eq!((settings.input, settings.output), (Side::None, Side::None), "an unknown or missing side is none");
        let chest = r#"{"t":"gui","u":5,"kind":"container","slots":{"chest":[]}}"#;
        let ServerMsg::Gui(gui) = parse_line(chest).unwrap().msg else { panic!("not gui") };
        assert_eq!((gui.inserter, gui.splitter), (None, None));
    }

    #[test]
    fn eq_reads_a_grid_with_its_pieces_and_switches() {
        let line = r#"{"t":"eq","kind":"veh","u":7,"w":6,"h":8,"l":[["roboport-equipment",0,0,2,2,"normal",0,0,0,0,0],["solar-panel-equipment",2,0,1,1,"normal",0,0,0,0,1]],"sol":60000,"msh":50,"mbat":20000000,"mv":300,"mvon":1,"lm":0,"rb":1,"rp":{"out":57,"limit":50,"spots":6,"side":50}}"#;
        let ServerMsg::Equipment(g) = parse_line(line).unwrap().msg else { panic!("not eq") };
        assert!(g.vehicle && g.unit == 7 && (g.w, g.h) == (6, 8));
        assert_eq!(
            g.list[0],
            Equipped {
                name: "roboport-equipment".into(),
                x: 0,
                y: 0,
                w: 2,
                h: 2,
                quality: "normal".into(),
                ghost: false
            }
        );
        assert!(g.list[1].ghost, "the last number is 1 for a ghost");
        assert_eq!((g.solar, g.max_shield, g.battery, g.movement), (60000, 50, 20000000, 300));
        assert!(g.movement_on);
        assert_eq!((g.logistics, g.roboport_on), (Some(false), Some(true)));
        assert_eq!(g.roboport, Some(Roboport { out: 57, limit: 50, spots: 6, side: 50 }));
        let empty = r#"{"t":"eq","kind":"char","u":3,"w":10,"h":10,"l":{}}"#;
        let ServerMsg::Equipment(g) = parse_line(empty).unwrap().msg else { panic!("not eq") };
        assert!(
            !g.vehicle && g.list.is_empty() && g.logistics.is_none() && g.roboport.is_none() && g.roboport_on.is_none()
        );
        let none = r#"{"t":"eq","kind":"veh","u":0,"w":0,"h":0,"l":{}}"#;
        let ServerMsg::Equipment(g) = parse_line(none).unwrap().msg else { panic!("not eq") };
        assert_eq!((g.w, g.h, g.unit), (0, 0, 0));
    }

    #[test]
    fn gui_reads_whether_a_vehicle_has_a_grid() {
        let with = r#"{"t":"gui","u":4,"kind":"veh","veh":{"grid":1,"lbl":"","at":[0,0]}}"#;
        let ServerMsg::Gui(gui) = parse_line(with).unwrap().msg else { panic!("not gui") };
        assert!(gui.has_grid);
        let without = r#"{"t":"gui","u":4,"kind":"veh","veh":{"grid":0}}"#;
        let ServerMsg::Gui(gui) = parse_line(without).unwrap().msg else { panic!("not gui") };
        assert!(!gui.has_grid);
    }

    #[test]
    fn gui_reads_a_tank_s_fluid_and_its_system() {
        let line = r#"{"t":"gui","u":4,"kind":"other","tk":{"f":"water","a":12345678,"c":25000,"t":150,"pa":12345678,"pc":25000,"s":[["crude-oil",43000],["water",12500]]}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(
            gui.tank,
            Some(TankState {
                fluid: "water".into(),
                amount: 12345678,
                capacity: 25000,
                temperature: Some(150),
                pipeline: 12345678,
                pipeline_capacity: 25000,
                system: Some(vec![("crude-oil".into(), 43000), ("water".into(), 12500)]),
            })
        );
        let empty = r#"{"t":"gui","u":4,"kind":"other","tk":{"f":"","a":0,"c":25000,"pa":0,"pc":25000,"s":{}}}"#;
        let ServerMsg::Gui(gui) = parse_line(empty).unwrap().msg else { panic!("not gui") };
        let tank = gui.tank.unwrap();
        assert_eq!((tank.fluid.as_str(), tank.temperature, tank.system), ("", None, Some(Vec::new())));
        let no_system = r#"{"t":"gui","u":4,"kind":"other","tk":{"f":"water","a":5,"c":25000,"pa":5,"pc":25000}}"#;
        let ServerMsg::Gui(gui) = parse_line(no_system).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.tank.map(|t| t.system), Some(None), "without s there is no system to show");
        let missing = r#"{"t":"gui","u":4,"kind":"other"}"#;
        let ServerMsg::Gui(gui) = parse_line(missing).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.tank, None);
    }

    #[test]
    fn gui_reads_a_pump_s_filter_and_an_empty_one() {
        let line = r#"{"t":"gui","u":9,"kind":"other","pf":"water"}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.pump_filter.as_deref(), Some("water"));
        let none = r#"{"t":"gui","u":9,"kind":"other","pf":""}"#;
        let ServerMsg::Gui(gui) = parse_line(none).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.pump_filter.as_deref(), Some(""), "an empty name is no filter");
        let missing = r#"{"t":"gui","u":9,"kind":"other"}"#;
        let ServerMsg::Gui(gui) = parse_line(missing).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.pump_filter, None);
    }

    #[test]
    fn gui_reads_a_turret_s_targets_with_an_empty_list_and_without_any() {
        let line = r#"{"t":"gui","u":8,"kind":"turret","tgt":{"l":["small-biter","medium-biter"],"ign":1}}"#;
        let ServerMsg::Gui(gui) = parse_line(line).unwrap().msg else { panic!("not gui") };
        let want = TurretTargets { list: vec!["small-biter".into(), "medium-biter".into()], ignore: true };
        assert_eq!(gui.targets, Some(want));
        let empty = r#"{"t":"gui","u":8,"kind":"turret","tgt":{"l":{},"ign":0}}"#;
        let ServerMsg::Gui(gui) = parse_line(empty).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.targets, Some(TurretTargets { list: Vec::new(), ignore: false }), "{{}} is an empty list");
        let none = r#"{"t":"gui","u":8,"kind":"turret","slots":{"turret_ammo":[]}}"#;
        let ServerMsg::Gui(gui) = parse_line(none).unwrap().msg else { panic!("not gui") };
        assert_eq!(gui.targets, None, "no tgt: no targets");
    }

    #[test]
    fn rs_gives_the_research_and_an_empty_name_is_none() {
        let ServerMsg::Research { current, progress } =
            parse_line(r#"{"t":"rs","cur":"automation-2","pr":420}"#).unwrap().msg
        else {
            panic!("not rs")
        };
        assert_eq!((current.as_deref(), progress), (Some("automation-2"), 420));
        let ServerMsg::Research { current, .. } = parse_line(r#"{"t":"rs","cur":"","pr":0}"#).unwrap().msg else {
            panic!("not rs")
        };
        assert_eq!(current, None);
    }

    #[test]
    fn slots_gives_the_trash_and_the_filters_when_they_are_there() {
        let line = r#"{"t":"slots","l":{"main":[0],"trash":[["stone",20],0]},"fl":[[1,"iron-plate"],[4,"coal"],"bad",[0,"x"]],"num":[[1,77],"bad",[2]]}"#;
        let ServerMsg::Slots { main, trash, filters, numbers } = parse_line(line).unwrap().msg else {
            panic!("not slots")
        };
        assert_eq!(numbers, [(1, 77)]);
        assert_eq!(main, Some(vec![None]));
        assert_eq!(trash, Some(vec![Some((ItemId::normal("stone"), 20)), None]));
        assert_eq!(
            filters,
            [(1, ItemId::normal("iron-plate")), (4, ItemId::normal("coal"))],
            "malformed entries are left out"
        );
    }

    #[test]
    fn a_stack_and_a_filter_carry_their_quality_when_it_is_not_normal() {
        let line = r#"{"t":"slots","l":{"main":[["plate",5,"uncommon"],["plate",5,"normal"],["plate",3]]},"fl":[[2,"plate","rare"],[3,"plate","normal"]]}"#;
        let ServerMsg::Slots { main, filters, .. } = parse_line(line).unwrap().msg else { panic!("not slots") };
        assert_eq!(
            main,
            Some(vec![
                Some((ItemId::new("plate", "uncommon"), 5)),
                Some((ItemId::normal("plate"), 5)),
                Some((ItemId::normal("plate"), 3)),
            ])
        );
        assert_eq!(filters, [(2, ItemId::new("plate", "rare")), (3, ItemId::normal("plate"))]);
    }

    #[test]
    fn item_id_is_name_and_quality_and_shows_the_quality_when_not_normal() {
        assert_eq!(ItemId::new("plate", ""), ItemId::new("plate", "normal"));
        assert_ne!(ItemId::normal("plate"), ItemId::new("plate", "rare"));
        assert_eq!(ItemId::new("plate", "rare").quality(), Some("rare"));
        assert!(ItemId::new("plate", "normal").is_normal());
        assert_eq!(ItemId::normal("plate").to_string(), "plate");
        assert_eq!(ItemId::new("plate", "uncommon").to_string(), "plate (uncommon)");
    }

    #[test]
    fn mv_period_comes_from_p_and_defaults_to_two() {
        let period = |line: &str| match parse_line(line).unwrap().msg {
            ServerMsg::Movers { period, .. } => period,
            other => panic!("not movers: {other:?}"),
        };
        assert_eq!(period(r#"{"t":"mv","k":9,"part":1,"parts":1,"p":6,"l":[]}"#), 6);
        assert_eq!(period(r#"{"t":"mv","k":9,"part":1,"parts":1,"l":[]}"#), 2);
        assert_eq!(period(r#"{"t":"mv","k":9,"part":1,"parts":1,"p":0,"l":[]}"#), 2);
    }

    #[test]
    fn del_and_mnd_name_their_entity() {
        let env = parse_line(r#"{"t":"del","u":7,"p":3,"x":256,"y":-128}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Removed(r) if r == EntityRef { unit: 7, proto: 3, x: 256, y: -128 }));
        let env = parse_line(r#"{"t":"mnd","u":0,"p":4,"x":512,"y":512,"g":1,"l":[]}"#).unwrap();
        let want = EntityRef { unit: 0, proto: 4, x: 512, y: 512 };
        assert!(matches!(env.msg, ServerMsg::Mined { target, gone: true } if target == want));
        let env = parse_line(r#"{"t":"mnd","u":7,"p":3,"x":256,"y":-128,"g":0}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Mined { gone: false, .. }));
        let env = parse_line(r#"{"t":"mnd","u":7,"p":3,"x":256,"y":-128}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Mined { gone: false, .. }));
    }

    #[test]
    fn del_without_u_or_p_defaults_to_zero_and_without_x_is_an_error() {
        let env = parse_line(r#"{"t":"del","x":1,"y":2}"#).unwrap();
        assert!(matches!(env.msg, ServerMsg::Removed(r) if r == EntityRef { unit: 0, proto: 0, x: 1, y: 2 }));
        assert!(parse_line(r#"{"t":"del","u":7,"p":3,"y":2}"#).is_err());
        assert!(parse_line(r#"{"t":"mnd","u":7,"p":3,"x":1}"#).is_err());
    }

    #[test]
    fn add_and_upd_carry_one_entity_record() {
        let env = parse_line(r#"{"t":"add","e":[9,3,256,256,4]}"#).unwrap();
        let ServerMsg::Added(r) = env.msg else { panic!("not add: {:?}", env.msg) };
        assert_eq!((r.unit, r.proto, r.x, r.y, r.dir), (9, 3, 256, 256, 4));
        let env = parse_line(r#"{"t":"upd","e":[9,3,256,256,8,{"w":[5]}]}"#).unwrap();
        let ServerMsg::Updated(r) = env.msg else { panic!("not upd: {:?}", env.msg) };
        assert_eq!((r.dir, r.extra.is_some()), (8, true));
    }

    #[test]
    fn rdet_gives_the_recipes_and_leaves_out_malformed_rows() {
        let line = r#"{"t":"rdet","part":2,"parts":3,"l":[
            ["iron-chest",0.5,["crafting"],"logistics","g","storage","a","a",[["item","iron-plate",8]],[["item","iron-chest",1]]],
            ["bad",0.5,["crafting"],"logistics","g","storage","a","b",[["item","iron-plate"]],[]],
            ["oil",5,["oil"],"fluids","a","b","c","d",{},[["fluid","petroleum-gas",45.5]]],
            ["short",1]
        ]}"#;
        let ServerMsg::RecipeDetails { part, parts, recipes } = parse_line(line).unwrap().msg else {
            panic!("not rdet")
        };
        assert_eq!((part, parts, recipes.len()), (2, 3, 2));
        let chest = &recipes[0];
        assert_eq!((chest.name.as_str(), chest.energy, chest.group.as_str()), ("iron-chest", 0.5, "logistics"));
        assert_eq!((chest.subgroup.as_str(), chest.order.as_str()), ("storage", "a"));
        let want = Part { fluid: false, name: "iron-plate".into(), amount: 8.0 };
        assert_eq!(chest.ingredients, [want]);
        assert_eq!(chest.products, [Part { fluid: false, name: "iron-chest".into(), amount: 1.0 }]);
        let oil = &recipes[1];
        assert!(oil.ingredients.is_empty(), "an empty list may come as {{}}");
        assert_eq!(oil.products, [Part { fluid: true, name: "petroleum-gas".into(), amount: 45.5 }]);
    }

    #[test]
    fn rdet_without_parts_is_one_part_of_one() {
        let ServerMsg::RecipeDetails { part, parts, recipes } = parse_line(r#"{"t":"rdet","l":{}}"#).unwrap().msg
        else {
            panic!("not rdet")
        };
        assert_eq!((part, parts, recipes.is_empty()), (1, 1, true));
    }

    #[test]
    fn craftable_gives_the_counts_and_skips_malformed_rows() {
        let line = r#"{"t":"craftable","l":[["iron-chest",247],["belt",-1],["gear",3],["x"],{}]}"#;
        let ServerMsg::Craftable(list) = parse_line(line).unwrap().msg else { panic!("not craftable") };
        assert_eq!(list, [("iron-chest".to_string(), 247), ("gear".to_string(), 3)]);
        let ServerMsg::Craftable(none) = parse_line(r#"{"t":"craftable","l":{}}"#).unwrap().msg else {
            panic!("not craftable")
        };
        assert!(none.is_empty());
    }

    #[test]
    fn cq_gives_the_progress_and_the_entries() {
        let line = r#"{"t":"cq","pr":250,"l":[[3,"iron-chest",6,0],[4,"iron-gear-wheel",2,1],[5,"x",1,2],[6,"y"]]}"#;
        let ServerMsg::CraftQueue { progress, entries } = parse_line(line).unwrap().msg else { panic!("not cq") };
        let want = [
            QueueEntry { index: 3, recipe: "iron-chest".into(), count: 6, prerequisite: false },
            QueueEntry { index: 4, recipe: "iron-gear-wheel".into(), count: 2, prerequisite: true },
        ];
        assert_eq!((progress, entries), (250, want.to_vec()), "a prerequisite that is not 0 or 1 is left out");
        let ServerMsg::CraftQueue { progress, entries } = parse_line(r#"{"t":"cq","l":{}}"#).unwrap().msg else {
            panic!("not cq")
        };
        assert_eq!((progress, entries.is_empty()), (0, true));
    }

    #[test]
    fn add_and_upd_without_an_entity_are_errors() {
        assert!(parse_line(r#"{"t":"upd"}"#).is_err());
        assert!(parse_line(r#"{"t":"add","e":[9,3]}"#).is_err());
    }

    fn view(text: &str) -> Option<AltView> {
        alt_view(&serde_json::from_str(text).unwrap())
    }

    fn filter(name: &str, quality: Option<&str>, comparator: &str) -> AltFilter {
        AltFilter { name: name.into(), quality: quality.map(str::to_owned), comparator: comparator.into() }
    }

    #[test]
    fn eprops_keeps_the_module_pack_and_ammo_rows_of_each_overlay() {
        let line = r#"{"t":"eprops","l":[[12,0,0,0,{"isq":[["m",0,0.7,0.5,4,1,1.1,-0.1],["f",0,0.3,0.5,3,1,1,0],["a",0,-0.25,0.5,3,1,1.1,0]]}],[13,4,9,0],[14,0,0,0,{"ip":[0,1]}]]}"#;
        let ServerMsg::EntityProps(list) = parse_line(line).unwrap().msg else { panic!("not eprops") };
        assert_eq!(list.len(), 1, "an entry without isq is left out");
        let (id, rows) = &list[0];
        assert_eq!(*id, 12);
        assert_eq!(rows.len(), 2, "the fuel row is skipped");
        assert_eq!(
            rows[0],
            AltRow { kind: 'm', shift: [0.0, 0.7], scale: 0.5, per_row: 4, max_rows: 1, separation: 1.1, lift: -0.1 }
        );
        assert_eq!(rows[1].kind, 'a');
        assert_eq!(rows[1].shift, [0.0, -0.25]);
    }

    #[test]
    fn avu_gives_each_view_or_none_and_leaves_out_an_unreadable_row() {
        let line = r#"{"t":"avu","l":[[5,["r","iron-gear-wheel"]],[6,0],[7,["x"]],[8,["p","water"]]]}"#;
        let ServerMsg::AltViews(rows) = parse_line(line).unwrap().msg else { panic!("not avu") };
        assert_eq!(
            rows,
            vec![
                (5, Some(AltView::Recipe { recipe: "iron-gear-wheel".into(), quality: None })),
                (6, None),
                (8, Some(AltView::Pump { fluid: "water".into() })),
            ]
        );
    }

    #[test]
    fn a_recipe_view_keeps_its_quality_when_it_is_not_normal() {
        assert_eq!(
            view(r#"["r","concrete","rare"]"#),
            Some(AltView::Recipe { recipe: "concrete".into(), quality: Some("rare".into()) })
        );
        assert_eq!(
            view(r#"["r","concrete","normal"]"#),
            Some(AltView::Recipe { recipe: "concrete".into(), quality: None })
        );
        assert_eq!(view(r#"["r",""]"#), None, "a recipe needs a name");
    }

    #[test]
    fn filter_views_read_plain_names_qualities_and_the_blacklist() {
        assert_eq!(
            view(r#"["f",["iron-plate","copper-plate"]]"#),
            Some(AltView::Filters {
                filters: vec![filter("iron-plate", None, "="), filter("copper-plate", None, "=")],
                blacklist: false,
            })
        );
        assert_eq!(
            view(r#"["f",[["iron-gear-wheel","rare","="],["","rare","="],["copper-plate","","="]]]"#),
            Some(AltView::Filters {
                filters: vec![
                    filter("iron-gear-wheel", Some("rare"), "="),
                    filter("", Some("rare"), "="),
                    filter("copper-plate", Some(""), "="),
                ],
                blacklist: false,
            })
        );
        assert_eq!(
            view(r#"["f",["iron-plate"],1]"#),
            Some(AltView::Filters { filters: vec![filter("iron-plate", None, "=")], blacklist: true })
        );
    }

    #[test]
    fn a_normal_quality_alone_is_kept_as_normal() {
        assert_eq!(
            view(r#"["f",[["","normal","="]]]"#),
            Some(AltView::Filters { filters: vec![filter("", Some("normal"), "=")], blacklist: false })
        );
        assert_eq!(
            view(r#"["f",[["iron-plate","normal","="]]]"#),
            Some(AltView::Filters { filters: vec![filter("iron-plate", None, "=")], blacklist: false }),
            "with an item, normal is no quality"
        );
    }

    #[test]
    fn an_empty_whitelist_is_an_empty_list_or_an_empty_object() {
        let empty = AltView::Filters { filters: vec![], blacklist: false };
        assert_eq!(view(r#"["f",[]]"#), Some(empty.clone()));
        assert_eq!(view(r#"["f",{}]"#), Some(empty));
        assert_eq!(view(r#"["f",5]"#), None, "neither a list nor an object");
    }

    #[test]
    fn a_splitter_view_has_its_filter_and_priorities_and_0_is_none() {
        assert_eq!(
            view(r#"["s","iron-plate","l","r"]"#),
            Some(AltView::Splitter {
                filter: Some(filter("iron-plate", None, "=")),
                input: Side::Left,
                output: Side::Right,
            })
        );
        assert_eq!(
            view(r#"["s",["iron-plate","rare",">"],0,"l"]"#),
            Some(AltView::Splitter {
                filter: Some(filter("iron-plate", Some("rare"), ">")),
                input: Side::None,
                output: Side::Left,
            })
        );
        assert_eq!(
            view(r#"["s",0,0,"l"]"#),
            Some(AltView::Splitter { filter: None, input: Side::None, output: Side::Left })
        );
    }

    #[test]
    fn a_pump_view_is_its_fluid_and_other_forms_are_none() {
        assert_eq!(view(r#"["p","water"]"#), Some(AltView::Pump { fluid: "water".into() }));
        assert_eq!(view(r#"["p",""]"#), None);
        assert_eq!(view(r#"["z","water"]"#), None);
    }

    #[test]
    fn ac_rows_keep_each_kind_with_its_quality_in_order() {
        let line = r#"{"t":"ac","g":3,"l":[[9,"iron-plate",["copper-plate",["iron-plate","rare"],"iron-ore"]],[10],[11,["gear","uncommon"]],[12,5]]}"#;
        let ServerMsg::AltChests { g, rows } = parse_line(line).unwrap().msg else { panic!("not ac") };
        assert_eq!(g, 3);
        let item =
            |name: &str, quality: Option<&str>| AltItem { name: name.into(), quality: quality.map(str::to_owned) };
        assert_eq!(
            rows,
            vec![
                (
                    9,
                    vec![
                        item("iron-plate", None),
                        item("copper-plate", None),
                        item("iron-plate", Some("rare")),
                        item("iron-ore", None)
                    ]
                ),
                (10, vec![]),
                (11, vec![item("gear", Some("uncommon"))]),
            ],
            "the row with an unreadable item is left out"
        );
    }

    #[test]
    fn am_rows_list_every_slot_with_none_for_an_empty_one() {
        let line = r#"{"t":"am","g":2,"l":[[4,[0,0,"speed-module",0]],[5,0,["automation-science-pack",0]],[6,0,[0]],[7,0,["firearm-magazine"]]]}"#;
        let ServerMsg::AltSlots { g, rows } = parse_line(line).unwrap().msg else { panic!("not am") };
        assert_eq!(g, 2);
        let speed = AltItem { name: "speed-module".into(), quality: None };
        assert_eq!(
            rows[0],
            (4, AltMachine { modules: vec![None, None, Some(speed), None], others: vec![] }),
            "the third slot stands third"
        );
        assert_eq!(
            rows[1],
            (
                5,
                AltMachine {
                    modules: vec![],
                    others: vec![Some(AltItem { name: "automation-science-pack".into(), quality: None }), None],
                }
            )
        );
        assert!(rows[2].1.is_empty(), "a list that is all empty is left empty");
        assert_eq!(rows[3].1.others, vec![Some(AltItem { name: "firearm-magazine".into(), quality: None })]);
    }

    #[test]
    fn af_rows_give_each_tanks_fluid_or_none() {
        let line = r#"{"t":"af","g":1,"l":[[20,"water"],[21]]}"#;
        let ServerMsg::AltFluids { g, rows } = parse_line(line).unwrap().msg else { panic!("not af") };
        assert_eq!(g, 1);
        assert_eq!(rows, vec![(20, Some("water".to_string())), (21, None)]);
    }

    #[test]
    fn clip_reads_entries_with_and_without_the_new_fields() {
        // The last two entries of `l` and the second of `tl` can't be read, so they are left out.
        let line = r#"{"t":"clip","l":[[7,256,-512,4],[9,0,0,12,{"q":"rare","u":"o","mr":1,"nd":1}],[3,1,2],["bad"]],"s":[3,2],"tl":[["stone-path",-128,64],[5]]}"#;
        let ServerMsg::Clip(clip) = parse_line(line).unwrap().msg else { panic!("not clip") };
        assert_eq!(clip.size, [3, 2]);
        assert_eq!(
            clip.entities,
            vec![
                ClipEntity { proto: 7, x: 256, y: -512, dir: 4, ..ClipEntity::default() },
                ClipEntity {
                    proto: 9,
                    dir: 12,
                    quality: Some("rare".into()),
                    exit: true,
                    mirror: true,
                    no_dir: true,
                    ..ClipEntity::default()
                },
            ]
        );
        assert_eq!(clip.tiles, vec![ClipTile { name: "stone-path".into(), x: -128, y: 64 }]);
    }

    #[test]
    fn an_empty_clip_has_no_size_and_no_entries() {
        let ServerMsg::Clip(clip) = parse_line(r#"{"t":"clip","l":[]}"#).unwrap().msg else { panic!("not clip") };
        assert!(clip.entities.is_empty() && clip.tiles.is_empty());
        assert_eq!(clip.size, [0, 0]);
        assert_eq!((clip.part, clip.parts), (1, 1), "one part when there is no count");
    }

    #[test]
    fn clip_says_which_blueprint_slot_it_is_of_and_none_for_the_clipboard() {
        let ServerMsg::Clip(clip) = parse_line(r#"{"t":"clip","i":-1,"l":[]}"#).unwrap().msg else { panic!() };
        assert_eq!(clip.slot, Some(-1), "the library stack");
        let ServerMsg::Clip(look) = parse_line(r#"{"t":"clip","i":3,"p":2,"n":2,"l":[[7,0,0,0]]}"#).unwrap().msg else {
            panic!()
        };
        assert_eq!((look.slot, look.part, look.parts), (Some(3), 2, 2), "every part says its slot");
        let ServerMsg::Clip(plain) = parse_line(r#"{"t":"clip","l":[]}"#).unwrap().msg else { panic!() };
        assert_eq!(plain.slot, None, "no i: the clipboard's copy");
    }

    #[test]
    fn clip_reads_the_origin_and_the_grid_and_none_when_missing() {
        let line = r#"{"t":"clip","o":[-256,128],"snap":[4,3],"abs":1,"pos":[1,-2],"l":[]}"#;
        let ServerMsg::Clip(clip) = parse_line(line).unwrap().msg else { panic!("not clip") };
        assert_eq!(clip.origin, [-256, 128]);
        assert_eq!(clip.grid, Some(BlueprintGrid { size: [4, 3], absolute: true, position: Some([1, -2]) }));
        let ServerMsg::Clip(relative) = parse_line(r#"{"t":"clip","snap":[2,2],"l":[]}"#).unwrap().msg else {
            panic!()
        };
        assert_eq!(relative.origin, [0, 0], "no o: the origin is 0, 0");
        assert_eq!(relative.grid, Some(BlueprintGrid { size: [2, 2], absolute: false, position: None }));
        let ServerMsg::Clip(plain) = parse_line(r#"{"t":"clip","l":[]}"#).unwrap().msg else { panic!() };
        assert_eq!(plain.grid, None, "no snap: no grid");
    }

    #[test]
    fn clip_reads_the_entity_and_tile_numbers_and_none_when_missing() {
        let line = r#"{"t":"clip","en":[4,5],"tn":[1,2,3],"l":[[7,0,0,0],[8,0,0,0]],"tl":[["stone-path",0,0]]}"#;
        let ServerMsg::Clip(clip) = parse_line(line).unwrap().msg else { panic!("not clip") };
        assert_eq!(clip.numbers, [4, 5]);
        assert_eq!(clip.tile_numbers, [1, 2, 3]);
        let ServerMsg::Clip(plain) = parse_line(r#"{"t":"clip","en":{},"l":[]}"#).unwrap().msg else { panic!() };
        assert!(plain.numbers.is_empty() && plain.tile_numbers.is_empty(), "an empty table and no field are empty");
    }

    #[test]
    fn bpw_reads_the_blueprint_window_with_its_lists() {
        let line = r#"{"t":"bpw","q":9,"i":3,"name":"Mine","text":"Hi","ic":[[1,"item","iron-plate"],[2,"virtual","signal-A","rare"],["bad"]],"snap":[3,4],"abs":1,"pos":[1,-2],"pl":[[7,"transport-belt",2],[8,"x"]],"tpl":[["stone-path","stone-path",3]],"mods":[[1,"speed-module",2,"uncommon"],[2,"productivity-module",1]],"cut":0}"#;
        let ServerMsg::BlueprintInfo(info) = parse_line(line).unwrap().msg else { panic!("not bpw") };
        assert_eq!((info.q, info.slot, info.missing, info.cut), (9, 3, false, false));
        assert_eq!((info.name.as_str(), info.text.as_str()), ("Mine", "Hi"));
        assert_eq!(
            info.icons,
            [
                BlueprintIcon { index: 1, kind: "item".into(), name: "iron-plate".into(), quality: "normal".into() },
                BlueprintIcon { index: 2, kind: "virtual".into(), name: "signal-A".into(), quality: "rare".into() },
            ],
            "a row that can't be read is left out, and a missing quality is normal"
        );
        assert_eq!(info.grid, Some(BlueprintGrid { size: [3, 4], absolute: true, position: Some([1, -2]) }));
        assert_eq!(info.entity_items, [(7, "transport-belt".to_string(), 2)], "a row without its count is left out");
        assert_eq!(info.tile_items, [("stone-path".to_string(), "stone-path".to_string(), 3)]);
        assert_eq!(
            info.modules,
            [
                (1, "speed-module".to_string(), 2, "uncommon".to_string()),
                (2, "productivity-module".to_string(), 1, "normal".to_string()),
            ]
        );
    }

    #[test]
    fn bpw_without_a_blueprint_or_with_empty_tables_is_empty() {
        let ServerMsg::BlueprintInfo(gone) = parse_line(r#"{"t":"bpw","q":2,"i":-1,"no":1}"#).unwrap().msg else {
            panic!("not bpw")
        };
        assert!(gone.missing);
        assert_eq!((gone.q, gone.slot), (2, -1));
        assert!(gone.name.is_empty() && gone.text.is_empty() && gone.icons.is_empty() && gone.grid.is_none());
        assert!(gone.entity_items.is_empty() && gone.tile_items.is_empty() && gone.modules.is_empty());
        let line = r#"{"t":"bpw","q":2,"i":1,"ic":{},"pl":{},"tpl":{},"mods":{},"abs":1,"cut":1}"#;
        let ServerMsg::BlueprintInfo(info) = parse_line(line).unwrap().msg else { panic!("not bpw") };
        assert!(!info.missing && info.cut);
        assert!(info.icons.is_empty() && info.entity_items.is_empty(), "empty tables read as empty");
        assert!(info.grid.is_none(), "no snap, no grid, whatever abs says");
    }

    fn planner(line: &str) -> PlannerInfo {
        let ServerMsg::PlannerInfo(info) = parse_line(line).unwrap().msg else { panic!("not plw") };
        *info
    }

    #[test]
    fn plw_reads_a_deconstruction_planner_with_every_field() {
        let line = r#"{"t":"plw","q":4,"i":2,"kind":"d","name":"Clear","text":"Hi","ic":[[1,"item","iron-plate"]],"trees":1,"em":1,"tm":0,"ts":3,"ef":[[1,"tree-01"],[12,"iron-chest","uncommon","≥"],[13,"wall","rare"],["bad","x"]],"tf":[[2,"concrete"],[3]]}"#;
        let info = planner(line);
        assert_eq!((info.q, info.slot, info.missing), (4, 2, false));
        assert_eq!((info.name.as_str(), info.text.as_str()), ("Clear", "Hi"));
        assert_eq!(
            info.icons,
            [BlueprintIcon { index: 1, kind: "item".into(), name: "iron-plate".into(), quality: "normal".into() }]
        );
        let PlannerBody::Deconstruction(plan) = info.body else { panic!("not a deconstruction planner") };
        assert!(plan.trees_only && plan.entity_blacklist && !plan.tile_blacklist);
        assert_eq!(plan.tile_mode, TileMode::Only);
        assert_eq!(
            plan.entities,
            [
                (1, PlannerFilter { name: "tree-01".into(), spec: None }),
                (12, PlannerFilter { name: "iron-chest".into(), spec: Some(("uncommon".into(), "≥".into())) }),
                (13, PlannerFilter { name: "wall".into(), spec: Some(("rare".into(), "=".into())) }),
            ],
            "a quality without a comparator is =, and a bad row is left out"
        );
        assert_eq!(plan.tiles, [(2, "concrete".to_string())], "a bad tile row is left out");
    }

    #[test]
    fn plw_reads_the_upgrade_mappings_with_their_sides() {
        let line = r#"{"t":"plw","q":5,"i":3,"kind":"u","maps":[[1,["item","fast-transport-belt","rare","≥"],["item","transport-belt","uncommon"]],[2,["entity","stone-wall"],["entity","gate","rare","="]],[3,0,["item","speed-module","uncommon"]],[4,["item"],0],["bad"]]}"#;
        let info = planner(line);
        assert!(!info.missing);
        let PlannerBody::Upgrade(maps) = info.body else { panic!("not an upgrade planner") };
        let thing = |kind: &str, name: &str, quality: Option<&str>, cmp: Option<&str>| MapThing {
            kind: kind.into(),
            name: name.into(),
            quality: quality.map(Into::into),
            comparator: cmp.map(Into::into),
        };
        assert_eq!(maps.len(), 4, "the row that is not a list is left out");
        assert_eq!(
            maps[0],
            Mapping {
                index: 1,
                from: Some(thing("item", "fast-transport-belt", Some("rare"), Some("≥"))),
                to: Some(thing("item", "transport-belt", Some("uncommon"), None)),
            },
            "the To side has no comparator"
        );
        assert_eq!(
            maps[1],
            Mapping {
                index: 2,
                from: Some(thing("entity", "stone-wall", None, None)),
                to: Some(thing("entity", "gate", Some("rare"), None)),
            }
        );
        assert_eq!(maps[2].from, None, "a 0 side is empty");
        assert_eq!(maps[2].to, Some(thing("item", "speed-module", Some("uncommon"), None)));
        assert_eq!(maps[3], Mapping { index: 4, from: None, to: None }, "a side without a name is empty");
    }

    #[test]
    fn plw_without_a_planner_or_with_an_unknown_kind_is_missing_and_empty() {
        let gone = planner(r#"{"t":"plw","q":2,"i":-1,"no":1}"#);
        assert!(gone.missing && gone.name.is_empty() && gone.icons.is_empty());
        assert_eq!(gone.body, PlannerBody::Upgrade(Vec::new()));
        let odd = planner(r#"{"t":"plw","q":2,"i":1,"kind":"x","ef":[[1,"a"]]}"#);
        assert!(odd.missing);
        assert_eq!(odd.body, PlannerBody::Upgrade(Vec::new()));
    }

    #[test]
    fn plw_with_empty_lists_has_no_filters_and_the_defaults() {
        let info = planner(r#"{"t":"plw","q":6,"i":1,"kind":"d","ef":{},"tf":{},"ts":9}"#);
        let PlannerBody::Deconstruction(plan) = info.body else { panic!("not a deconstruction planner") };
        assert!(plan.entities.is_empty() && plan.tiles.is_empty());
        assert_eq!(plan.tile_mode, TileMode::Normal, "a tile mode that is not 0 to 3 is normal");
        assert!(!plan.trees_only && !plan.entity_blacklist && !plan.tile_blacklist);
        let upgrade = planner(r#"{"t":"plw","q":6,"i":1,"kind":"u","maps":{}}"#);
        assert_eq!(upgrade.body, PlannerBody::Upgrade(Vec::new()));
    }

    #[test]
    fn bp_ok_says_whether_it_was_refused_and_whether_it_is_new() {
        let ServerMsg::BlueprintOk(refused) = parse_line(r#"{"t":"bp_ok","q":5,"i":-1,"item":"","no":1}"#).unwrap().msg
        else {
            panic!("not bp_ok")
        };
        assert_eq!(refused, BlueprintOk { q: 5, slot: -1, refused: true, ..Default::default() });
        let ServerMsg::BlueprintOk(new) =
            parse_line(r#"{"t":"bp_ok","q":0,"i":4,"item":"blueprint","new":1}"#).unwrap().msg
        else {
            panic!("not bp_ok")
        };
        assert_eq!(new, BlueprintOk { q: 0, slot: 4, new: true, item: "blueprint".into(), ..Default::default() });
        let ServerMsg::BlueprintOk(plain) = parse_line(r#"{"t":"bp_ok","q":7,"i":2,"item":"blueprint"}"#).unwrap().msg
        else {
            panic!("not bp_ok")
        };
        assert_eq!(plain, BlueprintOk { q: 7, slot: 2, item: "blueprint".into(), ..Default::default() });
    }

    #[test]
    fn bp_ok_says_no_0_is_fine_1_is_refused_and_2_is_a_bad_string() {
        let answer = |no: u32| {
            let line = format!(r#"{{"t":"bp_ok","q":3,"i":-1,"item":"","no":{no}}}"#);
            let ServerMsg::BlueprintOk(ok) = parse_line(&line).unwrap().msg else { panic!("not bp_ok") };
            ok
        };
        assert!(!answer(0).refused && !answer(0).bad_string);
        assert!(answer(1).refused && !answer(1).bad_string);
        let bad = answer(2);
        assert!(bad.refused && bad.bad_string, "a bad string is refused too");
        let imported = parse_line(r#"{"t":"bp_ok","q":3,"i":-1,"item":"blueprint-book"}"#).unwrap();
        let ServerMsg::BlueprintOk(ok) = imported.msg else { panic!("not bp_ok") };
        assert_eq!(ok, BlueprintOk { q: 3, slot: -1, item: "blueprint-book".into(), ..Default::default() });
    }

    #[test]
    fn bp_says_its_part_of_how_many_its_text_item_and_record() {
        let line = r#"{"t":"bp","q":4,"part":2,"parts":3,"s":"0eNq","item":"blueprint","i":5}"#;
        let ServerMsg::BlueprintString(part) = parse_line(line).unwrap().msg else { panic!("not bp") };
        assert_eq!(
            *part,
            BlueprintStringPart {
                q: 4,
                slot: 5,
                part: 2,
                parts: 3,
                text: "0eNq".into(),
                item: "blueprint".into(),
                ..Default::default()
            }
        );
        let record = r#"{"t":"bp","q":1,"part":1,"parts":1,"s":"0","item":"","i":0,"src":"game","ix":3}"#;
        let ServerMsg::BlueprintString(record) = parse_line(record).unwrap().msg else { panic!("not bp") };
        assert_eq!((record.src.as_deref(), record.ix), (Some("game"), Some(3)));
    }

    #[test]
    fn bp_with_err_has_no_text_and_says_so() {
        let line = r#"{"t":"bp","q":9,"part":1,"parts":1,"s":"","item":"","i":2,"err":"Nothing to export there"}"#;
        let ServerMsg::BlueprintString(part) = parse_line(line).unwrap().msg else { panic!("not bp") };
        assert!(part.err && part.text.is_empty());
        assert_eq!((part.q, part.slot, part.parts), (9, 2, 1));
    }

    #[test]
    fn clip_says_which_part_of_how_many_it_is() {
        let line = r#"{"t":"clip","p":2,"n":3,"l":[[7,0,0,0]]}"#;
        let ServerMsg::Clip(clip) = parse_line(line).unwrap().msg else { panic!("not clip") };
        assert_eq!((clip.part, clip.parts), (2, 3));
        assert_eq!(clip.entities.len(), 1);
    }

    #[test]
    fn clip_says_what_the_hand_holds_by_b_and_whether_it_is_a_book() {
        let held = |word: &str| {
            let line = format!(r#"{{"t":"clip","i":3,"bk":1,"b":"{word}","l":[]}}"#);
            let ServerMsg::Clip(clip) = parse_line(&line).unwrap().msg else { panic!("not clip") };
            (clip.held, clip.book)
        };
        assert_eq!(held("blueprint"), (Some(HeldPage::Blueprint), true));
        assert_eq!(held("deconstruction"), (Some(HeldPage::Deconstruction), true));
        assert_eq!(held("upgrade"), (Some(HeldPage::Upgrade), true));
        assert_eq!(held("none"), (Some(HeldPage::Empty), true));
        assert_eq!(held("gone"), (Some(HeldPage::Gone), true));
        assert_eq!(held("mystery"), (None, true), "an unknown word is no hand");
        let plain = parse_line(r#"{"t":"clip","i":-1,"l":[]}"#).unwrap().msg;
        let ServerMsg::Clip(plain) = plain else { panic!("not clip") };
        assert_eq!((plain.held, plain.book), (None, false), "a clip without b is as before");
    }

    #[test]
    fn bkw_whole_says_its_name_active_place_size_and_pages() {
        let line = r#"{"t":"bkw","q":4,"i":2,"name":"Book","text":"Hi","ic":[[1,"item","iron-plate"]],"a":3,"size":5,"l":[[1,"transport-belt","Belts","",[],1],[3,"iron-chest","","",[[1,"item","iron-plate"]],0],["bad"]]}"#;
        let ServerMsg::Book(book) = parse_line(line).unwrap().msg else { panic!("not bkw") };
        assert_eq!((book.q, book.slot, book.missing), (4, 2, false));
        assert_eq!((book.name.as_str(), book.text.as_str()), ("Book", "Hi"));
        assert_eq!(book.icons.len(), 1);
        assert_eq!((book.active, book.size), (3, 5));
        assert_eq!((book.part, book.parts), (1, 1));
        let belts = BookPage {
            place: 1,
            item: "transport-belt".into(),
            label: "Belts".into(),
            text: String::new(),
            icons: Vec::new(),
            set: true,
        };
        let chest = BookPage {
            place: 3,
            item: "iron-chest".into(),
            label: String::new(),
            text: String::new(),
            icons: vec![BlueprintIcon {
                index: 1,
                kind: "item".into(),
                name: "iron-plate".into(),
                quality: "normal".into(),
            }],
            set: false,
        };
        assert_eq!(book.pages, vec![belts, chest], "a row that can't be read is left out");
    }

    #[test]
    fn bkw_with_empty_lists_as_objects_and_missing_says_no() {
        let ServerMsg::Book(empty) = parse_line(r#"{"t":"bkw","q":1,"i":2,"ic":{},"l":{}}"#).unwrap().msg else {
            panic!("not bkw")
        };
        assert!(empty.icons.is_empty() && empty.pages.is_empty() && !empty.missing);
        let ServerMsg::Book(gone) = parse_line(r#"{"t":"bkw","q":5,"i":-1,"no":1}"#).unwrap().msg else {
            panic!("not bkw")
        };
        assert!(gone.missing && gone.pages.is_empty(), "nothing else is set then");
        assert_eq!(gone.slot, -1);
    }

    #[test]
    fn bkw_in_parts_says_its_part_and_count() {
        let line = r#"{"t":"bkw","q":1,"i":2,"p":2,"n":2,"l":[[7,"wooden-chest","","",{},1]]}"#;
        let ServerMsg::Book(part) = parse_line(line).unwrap().msg else { panic!("not bkw") };
        assert_eq!((part.part, part.parts), (2, 2));
        assert_eq!(part.pages.len(), 1);
        assert_eq!(part.pages[0].place, 7);
        assert!(part.pages[0].set && part.pages[0].icons.is_empty());
    }
}
