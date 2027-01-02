//! The client's copy of the game world, built from the bridge's messages.
//!
//! Phase 0: prototypes, chunk tiles and entities, the controlled character and movers, all as of
//! the latest message. No prediction (PLAN.md, "Presentation first").

pub mod motion;
pub mod screen;
pub use screen::{Parts, screen_slots};
pub mod walk;

use std::collections::{HashMap, HashSet};

use unleashed_protocol::{
    AltItem, AltMachine, AltRow, AltView, CharInfo, ChunkMsg, DayCycle, Decorative, DecorativesMsg, EntityRecord,
    EntityRef, EntsMsg, FIXED_ONE, FloorItem, Grid, GroundItem, GuiState, Guns, ItemId, NamedProtos, PickedUp,
    PoleQuality, QualityInfo, QueueEntry, Recipe, ServerMsg, Sky, States, alt_view, is_normal_quality,
};

pub const CHUNK_SIZE: i32 = 32;
pub const TILES_PER_CHUNK: usize = (CHUNK_SIZE * CHUNK_SIZE) as usize;

/// The cliff pieces the dump names (the orientations of a cliff prototype, with underscores): the 12 pairs of
/// different sides and the 8 that end in `none`.
pub const CLIFF_PIECES: [&str; 20] = [
    "north_to_south",
    "south_to_north",
    "east_to_west",
    "west_to_east",
    "north_to_east",
    "north_to_west",
    "south_to_east",
    "south_to_west",
    "east_to_north",
    "east_to_south",
    "west_to_north",
    "west_to_south",
    "none_to_north",
    "none_to_east",
    "none_to_south",
    "none_to_west",
    "north_to_none",
    "east_to_none",
    "south_to_none",
    "west_to_none",
];

#[derive(Debug, Clone)]
pub struct EntityProto {
    pub name: String,
    pub kind: String,
    /// Selection box, north-facing, in tiles relative to the entity's position.
    pub selection: [f32; 4],
    pub map_colour: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct TileProto {
    pub name: String,
    pub map_colour: [u8; 3],
}

/// A lamp's state as its entity record gave it (`extra.lp`, `extra.lc`): only for powered lamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampHint {
    pub always_on: bool,
    /// 0-1 RGB; None for plain white.
    pub colour: Option<[f32; 3]>,
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub unit: u64,
    pub proto: u32,
    /// Position in 1/256 tiles.
    pub x: i64,
    pub y: i64,
    pub dir: u8,
    /// Unit numbers at the other end of its copper wires (`extra.w`), empty without any.
    pub copper: Vec<u64>,
    /// Some for a powered lamp.
    pub lamp: Option<LampHint>,
    /// The picture variation (0-based) of a tree or rock (`extra.tv`), when the bridge sent one.
    pub variation: Option<u32>,
    /// The tree colour index (0-based, `extra.tc`), for trees.
    pub tree_colour: Option<u32>,
    /// A belt's output end of an underground belt (`extra.u` is "o").
    pub belt_output: bool,
    /// A resource's amount left in it (`extra.a`), when the bridge sent one.
    pub amount: Option<u32>,
    /// On an entity ghost: the prototype id of the entity it stands for (`extra.gh`).
    pub ghost: Option<u32>,
    /// Offsets (1/256 tiles from its position) of the neighbouring tiles its pipe connections are
    /// joined to (`extra.fk`), empty without any. Also on an entity ghost of a fluid entity, as the
    /// bridge sends them for a real one.
    pub fluid_joined: Vec<[i64; 2]>,
    /// Offsets of the neighbouring tiles its open pipe connections lead to (`extra.fo`), empty
    /// without any. Also on an entity ghost of a fluid entity, as for `fluid_joined`.
    pub fluid_open: Vec<[i64; 2]>,
    /// Flipped (`extra.mr` is 1): its pipe connections are mirrored before they turn, as the game does.
    pub mirror: bool,
    /// Which sides this entity is joined to, as N=1, E=2, S=4, W=8 (`extra.pc` for pipes, `extra.jn` for
    /// walls, gates and heat pipes; 0 without either). Never both on one entity.
    pub joined: u8,
    /// Reactors: the heat connections joined to another entity, as bit i - 1 for connection i (`extra.hc`).
    /// 0 without any, and on other entities.
    pub heat_joined: u32,
    /// A cliff's piece (`extra.co`, its hyphens as underscores), an entry of `CLIFF_PIECES`. None for other
    /// entities, and for a name that isn't a piece.
    pub cliff: Option<&'static str>,
    /// Marked for deconstruction (`extra.d` is 1): the game draws a red cross on it. A record sent again
    /// without `d` is not marked any more.
    pub marked: bool,
    /// The entity's or ghost's quality (`extra.q`), None for normal: the game's default, also when the bridge
    /// sends `normal`.
    pub quality: Option<String>,
    /// Marked for upgrade (`extra.up`): the prototype id of the target, and the target's quality when it isn't
    /// normal (`extra.uq`). None when it isn't marked.
    pub upgrade: Option<(u32, Option<String>)>,
    /// What the building or ghost shows as its own icons in Alt mode (`extra.av`, replaced by `avu`). None when it
    /// shows none.
    pub view: Option<Box<AltView>>,
}

/// Alt mode's contents by unit number, from `ac`, `am` and `af`: the chests' items, the machines' slots and the
/// tanks' fluids. The rows answer one turning on of Alt mode (`g`); the rows of another are dropped.
#[derive(Debug, Default)]
pub struct AltContents {
    /// The count of the turning on Alt mode is on with, None while it is off.
    pub g: Option<u32>,
    /// Each chest's items, most first (none for a chest that has none now).
    pub chests: HashMap<u64, Vec<AltItem>>,
    /// Each machine's module slots and second list.
    pub machines: HashMap<u64, AltMachine>,
    /// Each storage tank's fluid.
    pub fluids: HashMap<u64, String>,
}

impl AltContents {
    /// Alt mode went on with count `g`: rows from now on are for it.
    pub fn turn_on(&mut self, g: u32) {
        self.g = Some(g);
        self.clear_rows();
    }

    /// Alt mode went off: nothing is kept.
    pub fn turn_off(&mut self) {
        self.g = None;
        self.clear_rows();
    }

    /// Forgets every row, as a new session or surface does. The count stays: the bridge is told it again.
    pub fn clear_rows(&mut self) {
        self.chests.clear();
        self.machines.clear();
        self.fluids.clear();
    }

    /// Forgets what the rows say about `unit`, which has gone.
    pub fn forget(&mut self, unit: u64) {
        self.chests.remove(&unit);
        self.machines.remove(&unit);
        self.fluids.remove(&unit);
    }

    /// Whether rows with count `g` are for the turning on Alt mode is on with.
    pub fn is_current(&self, g: u32) -> bool {
        self.g == Some(g)
    }
}

/// Adds a `iprotos` or `dprotos` message's names to `names`.
fn insert_names(names: &mut HashMap<u32, String>, p: &NamedProtos) {
    names.extend(p.list.iter().map(|(id, name)| (*id, name.clone())));
}

/// The reaches of a `pq` message's poles, by prototype id and quality name.
fn pole_reaches(list: &[PoleQuality]) -> HashMap<(u32, String), PoleReach> {
    list.iter().map(|p| ((p.proto, p.quality.clone()), PoleReach { wire: p.wire, supply: p.supply })).collect()
}

/// `0xRRGGBB` to 0-1 RGB.
pub fn rgb(colour: i64) -> [f32; 3] {
    let c = |shift: u32| ((colour >> shift) & 0xff) as f32 / 255.0;
    [c(16), c(8), c(0)]
}

impl From<&EntityRecord> for Entity {
    fn from(r: &EntityRecord) -> Self {
        let extra = r.extra.as_ref();
        // Entries that aren't unit numbers are skipped.
        let copper = extra
            .and_then(|e| e.get("w"))
            .and_then(|w| w.as_array())
            .map(|w| w.iter().filter_map(|u| u.as_u64()).collect())
            .unwrap_or_default();
        // Bit 0 says the lamp is powered, bit 1 that it is Always on.
        let lamp =
            extra.and_then(|e| e.get("lp")).and_then(|lp| lp.as_u64()).filter(|lp| lp & 1 == 1).map(|lp| LampHint {
                always_on: lp & 2 != 0,
                colour: extra.and_then(|e| e.get("lc")).and_then(|c| c.as_i64()).filter(|c| *c >= 0).map(rgb),
            });
        // The bridge counts variations from 1, so 0 (or a missing value) means none.
        let index = |key: &str| {
            extra
                .and_then(|e| e.get(key))
                .and_then(|v| u32::try_from(v.as_u64()?).ok())
                .filter(|v| *v >= 1)
                .map(|v| v - 1)
        };
        let belt_output = extra.and_then(|e| e.get("u")).and_then(|u| u.as_str()) == Some("o");
        let amount = extra.and_then(|e| e.get("a")).and_then(|a| u32::try_from(a.as_u64()?).ok());
        let ghost = extra.and_then(|e| e.get("gh")).and_then(|g| u32::try_from(g.as_u64()?).ok());
        // Pipe connection offsets: a flat [x1, y1, x2, y2, ...] of integers, read in pairs (other
        // entries skipped). Absent when the bridge has none.
        let offsets = |key: &str| {
            extra
                .and_then(|e| e.get(key))
                .and_then(|l| l.as_array())
                .map(|l| l.as_chunks::<2>().0.iter().filter_map(|p| Some([p[0].as_i64()?, p[1].as_i64()?])).collect())
                .unwrap_or_default()
        };
        // The joined sides: `pc` for pipes, `jn` for walls and heat pipes. The bridge sends one of them.
        let side_bits = |key: &str| extra.and_then(|e| e.get(key)).and_then(|v| u8::try_from(v.as_u64()?).ok());
        let joined = side_bits("pc").or_else(|| side_bits("jn")).unwrap_or(0);
        // A cliff's piece, as the dump names it with hyphens (`east-to-south`).
        let cliff = extra.and_then(|e| e.get("co")).and_then(|c| c.as_str()).and_then(|c| {
            let name = c.replace('-', "_");
            CLIFF_PIECES.iter().copied().find(|p| *p == name.as_str())
        });
        // A quality name, None for normal (or a missing or empty one).
        let quality_at = |key: &str| {
            extra
                .and_then(|e| e.get(key))
                .and_then(|q| q.as_str())
                .filter(|q| !is_normal_quality(q))
                .map(str::to_string)
        };
        let upgrade = extra
            .and_then(|e| e.get("up"))
            .and_then(|u| u32::try_from(u.as_u64()?).ok())
            .map(|target| (target, quality_at("uq")));
        Self {
            unit: r.unit,
            proto: r.proto,
            x: r.x,
            y: r.y,
            dir: r.dir,
            copper,
            lamp,
            variation: index("tv"),
            tree_colour: index("tc"),
            belt_output,
            amount,
            ghost,
            fluid_joined: offsets("fk"),
            fluid_open: offsets("fo"),
            mirror: extra.and_then(|e| e.get("mr")).and_then(|m| m.as_u64()) == Some(1),
            joined,
            heat_joined: extra.and_then(|e| e.get("hc")).and_then(|h| u32::try_from(h.as_u64()?).ok()).unwrap_or(0),
            cliff,
            marked: extra.and_then(|e| e.get("d")).and_then(|d| d.as_u64()) == Some(1),
            quality: quality_at("q"),
            upgrade,
            view: extra.and_then(|e| e.get("av")).and_then(alt_view).map(Box::new),
        }
    }
}

#[derive(Debug, Default)]
pub struct Chunk {
    /// Tile prototype ids, row by row. Empty until a snapshot arrives.
    pub tiles: Vec<u32>,
    pub entities: Vec<Entity>,
}

#[derive(Debug, Clone, Copy)]
pub struct Mover {
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    pub orientation: Option<u32>,
}

/// What the controlled character is doing (`me`'s fields beyond its position).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerState {
    pub walking: bool,
    /// Turns, when walking at an angle.
    pub angle: Option<f64>,
    pub shooting: bool,
    /// Mining progress 0-1.
    pub mining: Option<f32>,
    /// While mining: the mined thing swings the character's tool (ore, trees, rocks; not buildings).
    pub mining_tool: bool,
    pub vehicle: Option<u64>,
    /// Tiles per tick.
    pub vehicle_speed: Option<f64>,
    /// Where the character is mining (tiles), while it mines.
    pub mining_at: Option<[f64; 2]>,
    /// The character's health as a ratio of its maximum (0 to 1), only while it is hurt.
    pub health: Option<f32>,
}

/// The controlled character is dead (`dead`): ticks until it respawns by itself (0: it waits for the
/// Respawn button).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dead {
    pub left: u32,
    /// The latest tick that said so.
    pub tick: u64,
}

/// The bridge's allowance on the build distance (it measures to the entity's centre).
pub const REACH_SLACK: f64 = 1.5;

/// An electric pole's reaches in one quality above normal (`pq`), in tiles: how far its copper wires reach and how
/// far its supply area reaches from its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoleReach {
    pub wire: f64,
    pub supply: f64,
}

pub struct World {
    pub surface: Option<String>,
    pub entity_protos: HashMap<u32, EntityProto>,
    pub tile_protos: HashMap<u32, TileProto>,
    /// The items that lay a floor, by item name (`iuse`, kind "t").
    pub floor_items: HashMap<String, FloorItem>,
    /// The repair tools' item names (`iuse`, kind "h").
    pub repair_tools: HashSet<String>,
    pub prototypes_ready: bool,
    pub chunks: HashMap<(i32, i32), Chunk>,
    /// The controlled character: unit number and position in tiles. None while it is dead.
    pub player: Option<(u64, [f64; 2])>,
    /// Set while the controlled character is dead (`dead`).
    pub dead: Option<Dead>,
    /// The latest tick of an applied `me`, or of a welcome with a character: an older `dead` is late.
    alive_tick: u64,
    /// The controlled character's direction (16-way).
    pub player_dir: u8,
    /// Moving things from `mv`, but the controlled character (drawn from its prediction).
    pub movers: HashMap<u64, Mover>,
    pub tick: u64,
    /// Chunks whose tiles changed since the renderer last looked (see [`World::take_dirty_tiles`]).
    dirty_tiles: HashSet<(i32, i32)>,
    /// Counts every change to the tiles (chunks put in or taken out, tile prototypes, a cleared world),
    /// so a cache of tile-based results knows when to work them out again.
    pub tiles_rev: u64,
    /// Set when chunks were dropped wholesale (new session or surface).
    pub cleared: bool,
    /// Movers seen in the last complete `mv` round, collected across its parts.
    mv_round: Vec<(u64, Mover)>,
    /// The latest time of day, once the bridge has sent one.
    pub sky: Option<Sky>,
    /// The surface's day/night cycle (defaults until a `planet` arrives).
    pub day: DayCycle,
    /// The game's qualities, lowest level first (`quals`; empty until the bridge sends them).
    pub qualities: Vec<QualityInfo>,
    /// The electric poles' reaches in the qualities above normal, by prototype id and quality name (`pq`). Empty
    /// until the bridge sends them; a pole in normal quality is not in it (its build data's reaches are).
    pub pole_quality: HashMap<(u32, String), PoleReach>,
    /// The ids of the poles in `pole_quality`, by prototype name, so a pole's reaches are found without a search of
    /// `entity_protos`. Made from the prototypes at the `pq` (which comes after them in the handshake).
    pub pole_ids: HashMap<String, u32>,
    /// Entity states by unit number (`st`: 1 working, 0 not, other values for some types).
    pub states: HashMap<u64, i64>,
    /// Lit lamps showing a colour (0-1 RGB, as sent), by unit number.
    pub lamp_colours: HashMap<u64, [f32; 3]>,
    /// Lit lamps set to Always on.
    pub always_on: HashSet<u64>,
    /// Crafting machines' current crafting speed by unit number (`u.sp`). Kept until the world is
    /// cleared: the bridge sends a speed again when it changes.
    pub speeds: HashMap<u64, f32>,
    /// Item prototype names by id (`iprotos`).
    pub item_protos: HashMap<u32, String>,
    /// Decorative prototype names by id (`dprotos`).
    pub decorative_protos: HashMap<u32, String>,
    /// Each chunk's decoratives (`dec`), by chunk.
    pub decoratives: HashMap<(i32, i32), Vec<Decorative>>,
    /// Machine statuses by unit number (`u.ss`: 0 working, 1 idle, 2 no power, ...).
    pub statuses: HashMap<u64, u8>,
    /// The modules in each machine's slots by unit number (`u.md`: item ids, 0 an empty slot).
    pub modules: HashMap<u64, Vec<u32>>,
    /// Alt mode's contents by unit number (`ac`, `am`, `af`), see [`AltContents`].
    pub alt: AltContents,
    /// The rows of small icons Alt mode draws for each prototype's inventories, by prototype id (`eprops`). Kept
    /// until a welcome; a later message for the same prototype replaces its rows.
    pub alt_rows: HashMap<u32, Vec<AltRow>>,
    /// The wind as `(speed in tiles per tick, orientation in turns)` (`u.wd`). Cleared when the
    /// surface changes and on a new session; the bridge sends it again after either.
    pub wind: Option<(f32, f32)>,
    /// The controlled character's state (`me`), beyond its position.
    pub player_state: PlayerState,
    /// The character tab, once the bridge sent it.
    pub char_info: Option<CharInfo>,
    /// The grid of the vehicle the character has open or sits in (`eq` with kind "veh"); None without a grid. The
    /// character's own armour grid is not kept here.
    pub vehicle_grid: Option<Grid>,
    /// The character's armour grid (`eq` with kind "char"); None without one. The bar's switches read it.
    pub character_grid: Option<Grid>,
    /// Ticks between mover updates (`mv`'s `p`), from the latest complete round. 2 until one comes.
    pub mover_period: u32,
    /// The tick of the latest complete `mv` round (the tick its last part was sent at).
    pub movers_tick: u64,
    /// Items lying on the ground round the focus, from the latest complete `gi` update, less the ones
    /// `pku` has since taken off the ground.
    pub ground_items: Vec<GroundItem>,
    /// The tick of the newest `gi` update used, or of the newest pickup off the ground: an older update
    /// is late and is ignored.
    gi_tick: u64,
    /// The tick of the `gi` update being collected, and its parts by part number (1 from).
    gi_round: (u64, HashMap<u32, Vec<GroundItem>>),
    /// The damaged entities near the focus by unit number, as a ratio of full health (0 to 1), from the
    /// latest complete `hp` round.
    pub health: HashMap<u64, f32>,
    /// Entities seen in the `hp` round being collected, across its parts.
    health_round: Vec<(u64, f32)>,
    /// The quickbar's 100 slots (`qb`): each item with its quality, None for an empty slot; empty until the bridge sends
    /// it.
    pub quickbar: Vec<Option<ItemId>>,
    /// The quickbar's active page, 1-10 (1 until the bridge says): the top row's.
    pub quickbar_page: u32,
    /// Each quickbar row's page, the top row first (`[quickbar_page]` until the bridge says more).
    pub quickbar_pages: Vec<u32>,
    /// The main inventory's slots (`slots`), None for an empty one.
    pub main_slots: Vec<Option<(ItemId, u32)>>,
    /// The trash slots (`slots`' `trash`), None for an empty one; empty when the character has none.
    pub trash_slots: Vec<Option<(ItemId, u32)>>,
    /// The main inventory's slot filters (`slots`' `fl`): (slot 1-based, item and quality).
    pub main_filters: Vec<(u32, ItemId)>,
    /// The game's numbers of the main inventory's blueprints, planners and books (`slots`' `num`): (slot 1-based, number).
    pub main_numbers: Vec<(u32, u64)>,
    /// The character's guns and their ammo (`guns`); None until the bridge sends them, and after a new session.
    pub guns: Option<Guns>,
    /// The open machine screen (`gui`), the last one the bridge sent; None when none is open. A `closed` for its
    /// unit clears it, and so does a new session.
    pub screen: Option<GuiState>,
    /// The hand-craftable recipes (`rdet`), sorted by group, subgroup and order, then name. Replaced only when a
    /// whole list has come (see [`World::recipe_part`]).
    pub recipes: Vec<Recipe>,
    /// Counts every complete recipe list, and a new session, so that a cache of the recipes knows when to work again.
    pub recipes_rev: u64,
    /// The parts of a recipe list still coming (`rdet`), when one has started.
    recipe_round: Option<RecipeRound>,
    /// How many of each recipe the character could craft now (`craftable`, non-zero only).
    pub craftable: HashMap<String, u32>,
    /// The crafting queue (`cq`), the entry being made first.
    pub craft_queue: Vec<QueueEntry>,
    /// The progress of the queue's first entry, in thousandths (`cq`'s `pr`).
    pub craft_progress: u32,
    /// The technology being researched and its progress in thousandths (`rs`); None when none is.
    pub research: Option<(String, u32)>,
    /// The open screen's joined slot list (see [`screen_slots`]); empty when no screen is open.
    pub screen_slots: Vec<Option<(ItemId, u32)>>,
}

/// A recipe list being collected from its parts: how many parts it has, the last part that came, and the recipes so far.
struct RecipeRound {
    parts: u32,
    last: u32,
    list: Vec<Recipe>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            surface: None,
            entity_protos: HashMap::new(),
            tile_protos: HashMap::new(),
            floor_items: HashMap::new(),
            repair_tools: HashSet::new(),
            prototypes_ready: false,
            chunks: HashMap::new(),
            player: None,
            dead: None,
            alive_tick: 0,
            player_dir: 0,
            movers: HashMap::new(),
            tick: 0,
            dirty_tiles: HashSet::new(),
            tiles_rev: 0,
            cleared: false,
            mv_round: Vec::new(),
            sky: None,
            day: DayCycle::default(),
            qualities: Vec::new(),
            pole_quality: HashMap::new(),
            pole_ids: HashMap::new(),
            states: HashMap::new(),
            lamp_colours: HashMap::new(),
            always_on: HashSet::new(),
            speeds: HashMap::new(),
            item_protos: HashMap::new(),
            decorative_protos: HashMap::new(),
            decoratives: HashMap::new(),
            statuses: HashMap::new(),
            modules: HashMap::new(),
            alt: AltContents::default(),
            alt_rows: HashMap::new(),
            wind: None,
            player_state: PlayerState::default(),
            char_info: None,
            vehicle_grid: None,
            character_grid: None,
            mover_period: 2,
            movers_tick: 0,
            ground_items: Vec::new(),
            gi_tick: 0,
            gi_round: (0, HashMap::new()),
            health: HashMap::new(),
            health_round: Vec::new(),
            quickbar: Vec::new(),
            quickbar_page: 1,
            quickbar_pages: vec![1],
            main_slots: Vec::new(),
            trash_slots: Vec::new(),
            main_filters: Vec::new(),
            main_numbers: Vec::new(),
            guns: None,
            screen: None,
            recipes: Vec::new(),
            recipes_rev: 0,
            recipe_round: None,
            craftable: HashMap::new(),
            craft_queue: Vec::new(),
            craft_progress: 0,
            research: None,
            screen_slots: Vec::new(),
        }
    }
}

impl World {
    pub fn apply(&mut self, tick: Option<u64>, msg: &ServerMsg) {
        if let Some(t) = tick {
            self.tick = self.tick.max(t);
        }
        match msg {
            ServerMsg::Welcome(w) => {
                // A new session: everything about the world comes again.
                self.surface = Some(w.surface.clone());
                self.entity_protos.clear();
                self.pole_quality.clear();
                self.pole_ids.clear();
                self.alt_rows.clear();
                self.tile_protos.clear();
                self.floor_items.clear();
                self.repair_tools.clear();
                self.item_protos.clear();
                self.decorative_protos.clear();
                self.prototypes_ready = false;
                self.wind = None;
                self.char_info = None;
                self.guns = None;
                self.screen = None;
                self.screen_slots.clear();
                self.recipes.clear();
                self.recipe_round = None;
                self.recipes_rev += 1;
                self.craftable.clear();
                self.craft_queue.clear();
                self.craft_progress = 0;
                self.research = None;
                self.clear_world();
                // A welcome with a character brings it back. One without (`u` 0) keeps a `dead` we had, with its tick
                // reset: a new session's ticks may be lower than the old one's.
                let at = tick.unwrap_or(self.tick);
                if w.u == 0 {
                    self.dead = self.dead.map(|d| Dead { tick: 0, ..d });
                    self.alive_tick = 0;
                } else {
                    self.dead = None;
                    self.alive_tick = at;
                }
                self.player = (w.u != 0).then(|| (w.u, [w.x as f64 / FIXED_ONE, w.y as f64 / FIXED_ONE]));
            }
            ServerMsg::Surface(s) => {
                self.surface = Some(s.surface.clone());
                self.wind = None;
                self.clear_world();
                if let Some((u, _)) = self.player {
                    self.player = Some((u, [s.x as f64 / FIXED_ONE, s.y as f64 / FIXED_ONE]));
                }
            }
            ServerMsg::Protos(p) => {
                for r in &p.l {
                    self.entity_protos.insert(
                        r.0,
                        EntityProto {
                            name: r.1.clone(),
                            kind: r.2.clone(),
                            selection: [r.3, r.4, r.5, r.6],
                            map_colour: [r.7, r.8, r.9],
                        },
                    );
                }
            }
            ServerMsg::TileProtos(p) => {
                for r in &p.l {
                    self.tile_protos.insert(r.0, TileProto { name: r.1.clone(), map_colour: [r.2, r.3, r.4] });
                }
                // Tiles that arrived before their prototype need redrawing.
                self.dirty_tiles.extend(self.chunks.keys().copied());
                self.tiles_rev += 1;
            }
            ServerMsg::ItemUses { floors, repair_tools, .. } => {
                for item in floors {
                    self.floor_items.insert(item.item.clone(), item.clone());
                }
                self.repair_tools.extend(repair_tools.iter().cloned());
            }
            ServerMsg::Ready => self.prototypes_ready = true,
            ServerMsg::Chunk(c) => self.chunk(c),
            ServerMsg::Tiles(l) => self.set_tiles(l),
            ServerMsg::Ents(e) => self.ents(e),
            ServerMsg::Added(r) | ServerMsg::Updated(r) => self.put_entity(r),
            ServerMsg::Removed(r) => {
                self.remove_entity(r);
            }
            ServerMsg::Mined { target, gone: true } => {
                self.remove_entity(target);
            }
            ServerMsg::Mined { gone: false, .. } => {}
            ServerMsg::Me(m) => {
                let at = tick.unwrap_or(self.tick);
                // While dead, only a `me` sent after the `dead` brings the character back (a late one doesn't).
                if let Some(dead) = self.dead {
                    if tick.is_none() || at <= dead.tick {
                        return;
                    }
                    self.dead = None;
                }
                self.alive_tick = self.alive_tick.max(at);
                self.player = Some((m.u, [m.x as f64 / FIXED_ONE, m.y as f64 / FIXED_ONE]));
                self.player_dir = m.d;
                self.player_state = PlayerState {
                    walking: m.w == 1,
                    angle: m.a.map(|a| a as f64 / 1000.0),
                    shooting: m.sh == 1,
                    mining: m.m.map(|m| m.min(100) as f32 / 100.0),
                    mining_tool: m.m.is_some() && m.tl == 1,
                    vehicle: m.v,
                    vehicle_speed: m.vs.map(|s| s as f64 / 1000.0),
                    mining_at: match (m.m, m.mx, m.my) {
                        (Some(_), Some(x), Some(y)) => Some([x as f64 / FIXED_ONE, y as f64 / FIXED_ONE]),
                        _ => None,
                    },
                    health: match (m.hp, m.mhp) {
                        (Some(hp), Some(mhp)) if mhp > 0 && hp < mhp => Some(hp as f32 / mhp as f32),
                        _ => None,
                    },
                };
            }
            ServerMsg::Dead { left, .. } => {
                let at = tick.unwrap_or(self.tick);
                // A late `dead`, older than the character's last sign of life or the last one said, is ignored.
                if at < self.alive_tick || self.dead.is_some_and(|d| at < d.tick) {
                    return;
                }
                self.dead = Some(Dead { left: *left, tick: at });
                self.player = None;
                self.player_state = PlayerState::default();
            }
            ServerMsg::CharInfo(c) => self.char_info = Some(*c),
            ServerMsg::Equipment(g) => {
                if g.vehicle {
                    self.vehicle_grid = (g.w > 0).then(|| g.clone());
                } else {
                    self.character_grid = (g.w > 0).then(|| g.clone());
                }
            }
            ServerMsg::Movers { part, parts, period, movers } => {
                if *part == 1 {
                    self.mv_round.clear();
                }
                self.mv_round.extend(
                    movers
                        .iter()
                        .map(|m| (m.unit, Mover { proto: m.proto, x: m.x, y: m.y, orientation: m.orientation })),
                );
                if part == parts {
                    self.movers = self.mv_round.drain(..).collect();
                    // The bridge sends every character, the controlled one too: that one is drawn from
                    // its prediction, which runs on the spot against a wall where a track stands still.
                    if let Some((u, _)) = self.player {
                        self.movers.remove(&u);
                    }
                    self.mover_period = *period;
                    self.movers_tick = tick.unwrap_or(self.tick);
                }
            }
            ServerMsg::GroundItems { part, parts, items } => {
                self.ground_part(tick.unwrap_or(self.tick), *part, *parts, items);
            }
            ServerMsg::PickedUp(p) => self.ground_picked_up(p),
            ServerMsg::Health { part, parts, list } => {
                if *part == 1 {
                    self.health_round.clear();
                }
                self.health_round
                    .extend(list.iter().map(|&(unit, thousandths)| (unit, f32::from(thousandths) / 1000.0)));
                if part == parts {
                    self.health = self.health_round.drain(..).collect();
                }
            }
            ServerMsg::Sky(sky) => self.sky = Some(*sky),
            ServerMsg::Planet(day) => self.day = day.clone(),
            ServerMsg::Qualities(list) => self.qualities = list.clone(),
            ServerMsg::PoleQualities(list) => {
                self.pole_quality = pole_reaches(list);
                self.pole_ids = list
                    .iter()
                    .filter_map(|p| Some((self.entity_protos.get(&p.proto)?.name.clone(), p.proto)))
                    .collect();
            }
            ServerMsg::EntityProps(list) => {
                for (proto, rows) in list {
                    self.alt_rows.insert(*proto, rows.clone());
                }
            }
            ServerMsg::AltViews(rows) => self.alt_views(rows),
            ServerMsg::AltChests { g, rows } if self.alt.is_current(*g) => {
                for (unit, items) in rows {
                    if items.is_empty() {
                        self.alt.chests.remove(unit);
                    } else {
                        self.alt.chests.insert(*unit, items.clone());
                    }
                }
            }
            ServerMsg::AltSlots { g, rows } if self.alt.is_current(*g) => {
                for (unit, machine) in rows {
                    if machine.is_empty() {
                        self.alt.machines.remove(unit);
                    } else {
                        self.alt.machines.insert(*unit, machine.clone());
                    }
                }
            }
            ServerMsg::AltFluids { g, rows } if self.alt.is_current(*g) => {
                for (unit, fluid) in rows {
                    match fluid {
                        Some(fluid) => self.alt.fluids.insert(*unit, fluid.clone()),
                        None => self.alt.fluids.remove(unit),
                    };
                }
            }
            ServerMsg::AltChests { .. } | ServerMsg::AltSlots { .. } | ServerMsg::AltFluids { .. } => {}
            ServerMsg::States(st) => self.states(st),
            ServerMsg::Speeds(l) => self.speeds.extend(l.iter().copied()),
            ServerMsg::ItemProtos(p) => insert_names(&mut self.item_protos, p),
            ServerMsg::DecorativeProtos(p) => insert_names(&mut self.decorative_protos, p),
            ServerMsg::Decoratives(d) => self.add_decoratives(d),
            ServerMsg::Statuses(l) => self.statuses.extend(l.iter().copied()),
            ServerMsg::Modules(l) => self.modules.extend(l.iter().cloned()),
            ServerMsg::Wind { speed, orientation } => self.wind = Some((*speed, *orientation)),
            ServerMsg::Quickbar { page, pages, items } => {
                self.quickbar = items.clone();
                self.quickbar_page = *page;
                self.quickbar_pages = pages.clone();
            }
            // The filters come with the main inventory, and replace the old ones whenever it is there (none sent: none).
            ServerMsg::Slots { main, trash, filters, numbers } => {
                if let Some(main) = main {
                    self.main_slots = main.clone();
                    self.main_filters = filters.clone();
                    self.main_numbers = numbers.clone();
                }
                if let Some(trash) = trash {
                    self.trash_slots = trash.clone();
                }
            }
            ServerMsg::Guns(g) => self.guns = Some(g.clone()),
            // The last screen replaces the one before. Its closing ends the screen only when it is the same unit's.
            ServerMsg::Gui(gui) if gui.closed => {
                if self.screen.as_ref().is_some_and(|s| s.unit == gui.unit) {
                    self.screen = None;
                    self.screen_slots.clear();
                }
            }
            ServerMsg::Gui(gui) => {
                let mut next = (**gui).clone();
                // The recipe list and a lab's packs come only now and then: the same unit's last ones stay until then.
                if let Some(old) = self.screen.as_ref().filter(|s| s.unit == gui.unit) {
                    next.recipes = next.recipes.or_else(|| old.recipes.clone());
                    next.lab = next.lab.or_else(|| old.lab.clone());
                    // A vehicle's logistic groups come with the lists only, so the same unit's last ones stay.
                    if let (Some(now), Some(before)) = (next.logistics.as_mut(), old.logistics.as_ref()) {
                        now.groups = now.groups.clone().or_else(|| before.groups.clone());
                    }
                }
                if let Some(list) = next.recipes.as_mut() {
                    sort_recipes(list);
                }
                self.screen_slots = screen_slots(&next);
                self.screen = Some(next);
            }
            ServerMsg::Research { current, progress } => {
                self.research = current.as_ref().map(|name| (name.clone(), *progress));
            }
            ServerMsg::RecipeDetails { part, parts, recipes } => self.recipe_part(*part, *parts, recipes),
            ServerMsg::Craftable(list) => self.craftable = list.iter().cloned().collect(),
            ServerMsg::CraftQueue { progress, entries } => {
                self.craft_progress = *progress;
                self.craft_queue = entries.clone();
            }
            // The client doesn't take these in yet (the app does).
            ServerMsg::HandEvents(_)
            | ServerMsg::BeltSim(_)
            | ServerMsg::Notice(_)
            | ServerMsg::PoleWires { .. }
            | ServerMsg::FastLeft { .. }
            | ServerMsg::History { .. }
            | ServerMsg::Shot(_)
            | ServerMsg::Flying(_)
            | ServerMsg::Clip(_)
            | ServerMsg::Book(_)
            | ServerMsg::BlueprintInfo(_)
            | ServerMsg::BlueprintOk(_)
            | ServerMsg::BlueprintString(_)
            | ServerMsg::PlannerInfo(_)
            | ServerMsg::Chart(_)
            | ServerMsg::Tags(_)
            | ServerMsg::Other(_) => {}
        }
    }

    /// The character's running speed multiplier: (run + eqmv) / 1000, or 1 before any `cinfo` (and
    /// 1 when the result isn't positive).
    pub fn run_factor(&self) -> f64 {
        let f = self.char_info.map_or(1.0, |c| (c.run + c.eqmv) as f64 / 1000.0);
        if f <= 0.0 { 1.0 } else { f }
    }

    /// How far from the character a build may go, in tiles, as the bridge checks it: `cinfo.build`
    /// tenths of a tile (10 tiles when there is no `cinfo` or it is 0), plus `REACH_SLACK`.
    pub fn build_reach(&self) -> f64 {
        let build = self.char_info.map_or(0, |c| c.build);
        let tiles = if build > 0 { build as f64 / 10.0 } else { 10.0 };
        tiles + REACH_SLACK
    }

    /// Takes in one part of a `gi` update sent on `tick`. A part of an older update is ignored, and a newer
    /// one starts a new round, which drops the unfinished one: a lost part loses its update. When all the
    /// parts are in, they replace `ground_items`.
    fn ground_part(&mut self, tick: u64, part: u32, parts: u32, items: &[GroundItem]) {
        let parts = parts.max(1);
        if tick < self.gi_tick || tick < self.gi_round.0 || part == 0 || part > parts {
            return;
        }
        if tick > self.gi_round.0 {
            self.gi_round = (tick, HashMap::new());
        }
        self.gi_round.1.insert(part, items.to_vec());
        if (1..=parts).all(|p| self.gi_round.1.contains_key(&p)) {
            self.ground_items = (1..=parts).flat_map(|p| self.gi_round.1[&p].iter().copied()).collect();
            self.gi_tick = tick;
        }
    }

    /// Takes off the ground the items `pku` picked up off it (a record with key 0 and nothing of its stack left
    /// there): the first ground item with the same id and spot. Each one removed moves `gi_tick` to the
    /// pickup's tick, so an older update can't bring it back.
    fn ground_picked_up(&mut self, p: &PickedUp) {
        for pick in p.items.iter().filter(|i| i.key == 0 && i.left == 0) {
            if let Some(at) = self.ground_items.iter().position(|g| g.item == pick.item && g.at == pick.at) {
                self.ground_items.remove(at);
                self.gi_tick = self.gi_tick.max(p.tick);
            }
        }
    }

    /// One part of a recipe list (`rdet`). Part 1 starts a new list; each part must follow the last one of the same
    /// list, else the unfinished list is dropped. The list replaces `recipes` (sorted) when its last part has come,
    /// and until then `recipes` stays as it was.
    fn recipe_part(&mut self, part: u32, parts: u32, recipes: &[Recipe]) {
        let fits = (1..=parts).contains(&part);
        let round = match self.recipe_round.take() {
            _ if !fits => None,
            _ if part == 1 => Some(RecipeRound { parts, last: 0, list: Vec::new() }),
            Some(r) if r.parts == parts && part == r.last + 1 => Some(r),
            _ => None,
        };
        let Some(mut round) = round else { return };
        round.last = part;
        round.list.extend(recipes.iter().cloned());
        if part == parts {
            sort_recipes(&mut round.list);
            self.recipes = round.list;
            self.recipes_rev += 1;
        } else {
            self.recipe_round = Some(round);
        }
    }

    fn clear_world(&mut self) {
        self.ground_items.clear();
        self.gi_round = (0, HashMap::new());
        self.gi_tick = 0;
        self.health.clear();
        self.health_round.clear();
        self.states.clear();
        self.lamp_colours.clear();
        self.always_on.clear();
        self.speeds.clear();
        self.decoratives.clear();
        self.statuses.clear();
        self.modules.clear();
        self.alt.clear_rows();
        self.sky = None;
        self.day = DayCycle::default();
        self.chunks.clear();
        self.movers.clear();
        self.mv_round.clear();
        self.player_state = PlayerState::default();
        self.dirty_tiles.clear();
        self.tiles_rev += 1;
        self.cleared = true;
    }

    fn chunk(&mut self, c: &ChunkMsg) {
        let key = (c.cx, c.cy);
        if c.same {
            return; // our copy is current
        }
        if c.none {
            self.chunks.remove(&key);
            self.dirty_tiles.insert(key);
            self.tiles_rev += 1;
            return;
        }
        match c.expand_tiles() {
            Some(tiles) => {
                let chunk = self.chunks.entry(key).or_default();
                chunk.tiles = tiles;
                chunk.entities.clear();
                self.dirty_tiles.insert(key);
                self.tiles_rev += 1;
            }
            None => log::warn!("chunk {key:?}: tile runs don't add up to {TILES_PER_CHUNK}"),
        }
    }

    /// Tiles that changed in chunks we have; the others come with their chunk. A chunk with no tiles
    /// yet is skipped too.
    fn set_tiles(&mut self, tiles: &[(i32, i32, u32)]) {
        let mut changed = false;
        for &(x, y, id) in tiles {
            let key = (x.div_euclid(CHUNK_SIZE), y.div_euclid(CHUNK_SIZE));
            let Some(chunk) = self.chunks.get_mut(&key) else { continue };
            let index = (y.rem_euclid(CHUNK_SIZE) * CHUNK_SIZE + x.rem_euclid(CHUNK_SIZE)) as usize;
            let Some(slot) = chunk.tiles.get_mut(index) else { continue };
            if *slot != id {
                *slot = id;
                self.dirty_tiles.insert(key);
                changed = true;
            }
        }
        if changed {
            self.tiles_rev += 1;
        }
    }

    /// Entities as the bridge sends them. A lamp record's hints are fresher than any state the
    /// bridge sent for it before, so a lamp's state (and its colour and Always on) is forgotten.
    /// Other entities keep theirs: the bridge sends a state again only when it changes.
    fn ents(&mut self, e: &EntsMsg) {
        for r in &e.entities {
            if self.entity_protos.get(&r.proto).is_none_or(|p| p.kind != "lamp") {
                continue;
            }
            self.states.remove(&r.unit);
            self.lamp_colours.remove(&r.unit);
            self.always_on.remove(&r.unit);
        }
        let chunk = self.chunks.entry((e.cx, e.cy)).or_default();
        if e.part <= 1 {
            chunk.entities.clear();
        }
        chunk.entities.extend(e.entities.iter().map(Entity::from));
    }

    /// The chunk holding fixed-point position (x, y): the one its centre is in, as `ents` sorts them.
    fn chunk_of(x: i64, y: i64) -> (i32, i32) {
        let size = CHUNK_SIZE as i64 * FIXED_ONE as i64;
        (x.div_euclid(size) as i32, y.div_euclid(size) as i32)
    }

    /// Takes the entity `r` names out of its chunk: the one with r's unit when r.unit != 0, else the
    /// one with r's proto, x and y. True if one was taken.
    fn take_entity(&mut self, r: &EntityRef) -> bool {
        let Some(chunk) = self.chunks.get_mut(&Self::chunk_of(r.x, r.y)) else { return false };
        let found = chunk
            .entities
            .iter()
            .position(|e| if r.unit != 0 { e.unit == r.unit } else { e.proto == r.proto && e.x == r.x && e.y == r.y });
        match found {
            Some(i) => {
                chunk.entities.remove(i);
                true
            }
            None => false,
        }
    }

    /// Removes the entity `r` names (`del`, or a `mnd` that took it) and what the world keeps about
    /// its unit. True if one was removed; naming nothing is not an error.
    fn remove_entity(&mut self, r: &EntityRef) -> bool {
        let removed = self.take_entity(r);
        if r.unit != 0 {
            self.states.remove(&r.unit);
            self.lamp_colours.remove(&r.unit);
            self.always_on.remove(&r.unit);
            self.speeds.remove(&r.unit);
            self.statuses.remove(&r.unit);
            self.modules.remove(&r.unit);
            self.alt.forget(r.unit);
            self.health.remove(&r.unit);
        }
        removed
    }

    /// Puts an `add` or `upd` record's entity in its chunk, replacing the one it names if there. A
    /// change to a chunk the world doesn't hold is dropped: the chunk's snapshot will have it. A
    /// lamp's states are forgotten, as `ents` does; other entities keep theirs. A new entity (not a
    /// ghost) drops the ghost on its spot.
    fn put_entity(&mut self, r: &EntityRecord) {
        let key = Self::chunk_of(r.x, r.y);
        if !self.chunks.contains_key(&key) {
            return;
        }
        self.take_entity(&EntityRef { unit: r.unit, proto: r.proto, x: r.x, y: r.y });
        if self.entity_protos.get(&r.proto).is_some_and(|p| p.kind == "lamp") {
            self.states.remove(&r.unit);
            self.lamp_colours.remove(&r.unit);
            self.always_on.remove(&r.unit);
        }
        let entity = Entity::from(r);
        if let Some(chunk) = self.chunks.get_mut(&key) {
            // An entity built on a ghost's spot replaces the ghost (robots don't say so).
            if entity.ghost.is_none() {
                chunk.entities.retain(|e| !(e.ghost == Some(r.proto) && e.x == r.x && e.y == r.y));
            }
            chunk.entities.push(entity);
        }
    }

    /// `avu`: each unit's view replaces the one on its entity. A unit the world doesn't hold is skipped, and so is
    /// unit 0 (trees and rocks have no views).
    fn alt_views(&mut self, rows: &[(u64, Option<AltView>)]) {
        let wanted: HashMap<u64, &Option<AltView>> =
            rows.iter().filter(|(unit, _)| *unit != 0).map(|(unit, view)| (*unit, view)).collect();
        if wanted.is_empty() {
            return;
        }
        for entity in self.chunks.values_mut().flat_map(|chunk| chunk.entities.iter_mut()) {
            if let Some(view) = wanted.get(&entity.unit) {
                entity.view = (*view).clone().map(Box::new);
            }
        }
    }

    /// A lamp's colour and Always on are forgotten with each state it gets, and come again with it
    /// when they still apply (PROTOCOL.md, `st`).
    fn states(&mut self, st: &States) {
        for &(unit, state) in &st.states {
            self.states.insert(unit, state);
            self.lamp_colours.remove(&unit);
            self.always_on.remove(&unit);
        }
        for &(unit, colour) in &st.lamp_colours {
            if colour < 0 {
                self.lamp_colours.remove(&unit);
            } else {
                self.lamp_colours.insert(unit, rgb(colour));
            }
        }
        for &(unit, on) in &st.always_on {
            if on {
                self.always_on.insert(unit);
            } else {
                self.always_on.remove(&unit);
            }
        }
    }

    /// A chunk's decoratives. The first part replaces the chunk's list, later parts add to it.
    fn add_decoratives(&mut self, d: &DecorativesMsg) {
        let list = self.decoratives.entry((d.cx, d.cy)).or_default();
        if d.part <= 1 {
            list.clear();
        }
        list.extend(d.list.iter().cloned());
    }

    /// Chunks whose tiles changed since the last call.
    pub fn take_dirty_tiles(&mut self) -> Vec<(i32, i32)> {
        self.dirty_tiles.drain().collect()
    }

    /// The tile prototype id at a map position (tiles), if its chunk's tiles are in.
    pub fn tile_at(&self, x: f64, y: f64) -> Option<u32> {
        let (tx, ty) = (x.floor() as i64, y.floor() as i64);
        let size = CHUNK_SIZE as i64;
        let (cx, cy) = (tx.div_euclid(size), ty.div_euclid(size));
        let chunk = self.chunks.get(&(cx as i32, cy as i32))?;
        let index = (ty - cy * size) * size + (tx - cx * size);
        chunk.tiles.get(index as usize).copied()
    }

    pub fn tile_colour(&self, id: u32) -> [u8; 3] {
        self.tile_protos.get(&id).map_or([255, 0, 255], |t| t.map_colour)
    }
}

/// The sort key of a recipe: its group's order and name, its subgroup's, then its own order and name.
fn order_key(r: &Recipe) -> [&str; 6] {
    [&r.group_order, &r.group, &r.subgroup_order, &r.subgroup, &r.order, &r.name]
}

/// Sorts recipes by group, subgroup and order, then name (byte order): the order the crafting panel and the
/// recipe chooser show them in.
pub fn sort_recipes(list: &mut [Recipe]) {
    list.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A recipe row as `rdet` sends it, with the group and order given and no parts.
    fn recipe_line(name: &str, group: &str, group_order: &str, subgroup: &str, order: &str) -> String {
        format!(r#"["{name}",1,["crafting"],"{group}","{group_order}","{subgroup}","a","{order}",{{}},[]]"#)
    }

    /// Applies an `rdet` with the given rows as part `part` of `parts`.
    fn rdet(w: &mut World, part: u32, parts: u32, rows: &[String]) {
        let line = format!(r#"{{"t":"rdet","part":{part},"parts":{parts},"l":[{}]}}"#, rows.join(","));
        apply_line(w, &line);
    }

    fn names(w: &World) -> Vec<&str> {
        w.recipes.iter().map(|r| r.name.as_str()).collect()
    }

    fn record(extra: Option<serde_json::Value>) -> EntityRecord {
        EntityRecord { unit: 1, proto: 2, x: 0, y: 0, dir: 0, extra }
    }

    #[test]
    fn heat_joined_is_the_bridge_mask_or_zero() {
        assert_eq!(Entity::from(&record(Some(json!({"hc": 10})))).heat_joined, 10);
        assert_eq!(Entity::from(&record(None)).heat_joined, 0);
        assert_eq!(Entity::from(&record(Some(json!({"hc": -1})))).heat_joined, 0, "not a mask");
    }

    #[test]
    fn tile_at_reads_the_chunk_tile() {
        let mut w = World::default();
        let mut tiles = vec![0u32; TILES_PER_CHUNK];
        tiles[(2 * CHUNK_SIZE + 5) as usize] = 7;
        w.chunks.insert((-1, 0), Chunk { tiles, entities: vec![] });
        w.chunks.insert((0, 0), Chunk::default());
        let size = CHUNK_SIZE as f64;
        assert_eq!(w.tile_at(5.5 - size, 2.9), Some(7));
        assert_eq!(w.tile_at(6.5 - size, 2.9), Some(0));
        // A chunk without tiles, and one that is missing.
        assert_eq!(w.tile_at(1.0, 1.0), None);
        assert_eq!(w.tile_at(100.0, 1.0), None);
    }

    #[test]
    fn set_tiles_changes_a_known_chunk_once_per_message() {
        let mut w = World::default();
        w.chunks.insert((-1, 0), Chunk { tiles: vec![0; TILES_PER_CHUNK], entities: vec![] });
        // (-27, 2) is index 2 * 32 + 5 of chunk (-1, 0), and (-26, 2) the next tile.
        w.set_tiles(&[(-27, 2, 7), (-26, 2, 9)]);
        assert_eq!(w.tile_at(-26.5, 2.5), Some(7));
        assert_eq!(w.tile_at(-25.5, 2.5), Some(9));
        assert_eq!(w.take_dirty_tiles(), [(-1, 0)]);
        assert_eq!(w.tiles_rev, 1, "two changes in one message count once");

        // The same id again changes nothing.
        w.set_tiles(&[(-27, 2, 7)]);
        assert!(w.take_dirty_tiles().is_empty());
        assert_eq!(w.tiles_rev, 1);
    }

    #[test]
    fn set_tiles_ignores_missing_chunks_and_chunks_without_tiles() {
        let mut w = World::default();
        w.chunks.insert((0, 0), Chunk::default());
        w.set_tiles(&[(100, 100, 5), (1, 1, 5)]);
        assert!(w.take_dirty_tiles().is_empty());
        assert_eq!(w.tiles_rev, 0);
        assert!(!w.chunks.contains_key(&(3, 3)), "a missing chunk is not made");
        assert_eq!(w.tile_at(1.0, 1.0), None);
    }

    #[test]
    fn copper_wires_come_from_extra_w() {
        let e = Entity::from(&record(Some(json!({"w": [5, 9]}))));
        assert_eq!(e.copper, vec![5, 9]);
    }

    #[test]
    fn no_extra_means_no_copper_wires() {
        assert!(Entity::from(&record(None)).copper.is_empty());
    }

    #[test]
    fn extra_without_w_means_no_copper_wires() {
        assert!(Entity::from(&record(Some(json!({"q": "rare"})))).copper.is_empty());
    }

    #[test]
    fn w_that_is_not_an_array_means_no_copper_wires() {
        assert!(Entity::from(&record(Some(json!({"w": "x"})))).copper.is_empty());
    }

    #[test]
    fn entries_that_are_not_unit_numbers_are_skipped() {
        let e = Entity::from(&record(Some(json!({"w": [5, "x", 7]}))));
        assert_eq!(e.copper, vec![5, 7]);
    }

    #[test]
    fn powered_lamp_hint_comes_from_extra_lp() {
        let e = Entity::from(&record(Some(json!({"lp": 1}))));
        assert_eq!(e.lamp, Some(LampHint { always_on: false, colour: None }));
    }

    #[test]
    fn lamp_hint_has_always_on_and_colour() {
        let e = Entity::from(&record(Some(json!({"lp": 3, "lc": 16744448}))));
        assert_eq!(e.lamp, Some(LampHint { always_on: true, colour: Some([1.0, 128.0 / 255.0, 0.0]) }));
    }

    #[test]
    fn unpowered_or_missing_lamp_has_no_hint() {
        assert_eq!(Entity::from(&record(Some(json!({"lp": 0})))).lamp, None);
        assert_eq!(Entity::from(&record(Some(json!({"lp": 2})))).lamp, None);
        assert_eq!(Entity::from(&record(None)).lamp, None);
    }

    #[test]
    fn rgb_splits_0xrrggbb() {
        assert_eq!(rgb(0x0000ff), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn ents_forget_the_states_of_the_lamps_they_carry() {
        let mut w = World::default();
        let st = States { states: vec![(7, 1), (8, 1)], lamp_colours: vec![(7, 0xff8000)], always_on: vec![(7, true)] };
        w.apply(None, &ServerMsg::States(st));
        assert!(w.always_on.contains(&7));
        let proto =
            |kind: &str| EntityProto { name: kind.into(), kind: kind.into(), selection: [0.0; 4], map_colour: [0; 3] };
        w.entity_protos.insert(2, proto("lamp"));
        w.entity_protos.insert(3, proto("assembling-machine"));
        let lamp = EntityRecord { unit: 7, proto: 2, x: 0, y: 0, dir: 0, extra: None };
        let machine = EntityRecord { unit: 8, proto: 3, x: 0, y: 0, dir: 0, extra: None };
        let ents = EntsMsg { cx: 0, cy: 0, part: 1, parts: 1, entities: vec![lamp, machine] };
        w.apply(None, &ServerMsg::Ents(ents));
        assert!(!w.states.contains_key(&7));
        assert!(!w.lamp_colours.contains_key(&7));
        assert!(!w.always_on.contains(&7));
        // Other entities keep their states, even when the message carries them.
        assert_eq!(w.states.get(&8), Some(&1));
    }

    fn decorative(id: u32) -> Decorative {
        Decorative { id, x: 1, y: 2, amount: 3 }
    }

    fn decoratives_part(part: u32, parts: u32, list: Vec<Decorative>) -> ServerMsg {
        ServerMsg::Decoratives(DecorativesMsg { cx: 4, cy: -1, part, parts, list })
    }

    #[test]
    fn decorative_parts_append_and_a_first_part_replaces() {
        let mut w = World::default();
        w.apply(None, &decoratives_part(1, 2, vec![decorative(1), decorative(2)]));
        w.apply(None, &decoratives_part(2, 2, vec![decorative(3)]));
        assert_eq!(w.decoratives[&(4, -1)].len(), 3);
        w.apply(None, &decoratives_part(1, 1, vec![decorative(9)]));
        assert_eq!(w.decoratives[&(4, -1)], vec![decorative(9)]);
    }

    #[test]
    fn item_and_decorative_names_come_by_id() {
        let mut w = World::default();
        let items = NamedProtos { part: 1, parts: 1, list: vec![(3, "iron-plate".into()), (4, "rail".into())] };
        w.apply(None, &ServerMsg::ItemProtos(items));
        let decs = NamedProtos { part: 1, parts: 1, list: vec![(7, "rock-big".into())] };
        w.apply(None, &ServerMsg::DecorativeProtos(decs));
        assert_eq!(w.item_protos.get(&3).map(String::as_str), Some("iron-plate"));
        assert_eq!(w.item_protos.get(&4).map(String::as_str), Some("rail"));
        assert_eq!(w.decorative_protos.get(&7).map(String::as_str), Some("rock-big"));
    }

    #[test]
    fn newer_status_replaces_the_older_one_for_the_same_unit() {
        let mut w = World::default();
        w.apply(None, &ServerMsg::Statuses(vec![(5, 1), (6, 0)]));
        w.apply(None, &ServerMsg::Statuses(vec![(5, 2)]));
        assert_eq!(w.statuses.get(&5), Some(&2));
        assert_eq!(w.statuses.get(&6), Some(&0));
    }

    #[test]
    fn newer_modules_replace_the_older_ones_for_the_same_unit() {
        let mut w = World::default();
        w.apply(None, &ServerMsg::Modules(vec![(5, vec![10, 0])]));
        w.apply(None, &ServerMsg::Modules(vec![(5, vec![0, 11])]));
        assert_eq!(w.modules.get(&5), Some(&vec![0, 11]));
    }

    #[test]
    fn welcome_empties_names_decoratives_statuses_and_modules() {
        let mut w = World::default();
        w.apply(None, &ServerMsg::ItemProtos(NamedProtos { part: 1, parts: 1, list: vec![(3, "rail".into())] }));
        w.apply(None, &ServerMsg::DecorativeProtos(NamedProtos { part: 1, parts: 1, list: vec![(7, "rock".into())] }));
        w.apply(None, &decoratives_part(1, 1, vec![decorative(1)]));
        w.apply(None, &ServerMsg::Statuses(vec![(5, 1)]));
        w.apply(None, &ServerMsg::Modules(vec![(5, vec![10])]));
        let welcome = serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 2, "x": 0, "y": 0
        }))
        .unwrap();
        w.apply(None, &ServerMsg::Welcome(welcome));
        assert!(w.item_protos.is_empty());
        assert!(w.decorative_protos.is_empty());
        assert!(w.decoratives.is_empty());
        assert!(w.statuses.is_empty());
        assert!(w.modules.is_empty());
    }

    #[test]
    fn floor_items_are_kept_by_item_until_the_welcome() {
        let mut w = World::default();
        let concrete = FloorItem { item: "concrete".into(), tile: "concrete".into(), other: None, on: vec![3] };
        w.apply(None, &ServerMsg::ItemUses { part: 1, parts: 2, floors: vec![concrete.clone()], repair_tools: vec![] });
        w.apply(None, &ServerMsg::ItemUses { part: 2, parts: 2, floors: vec![], repair_tools: vec![] });
        assert_eq!(w.floor_items.get("concrete"), Some(&concrete));
        let welcome = serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 2, "x": 0, "y": 0
        }))
        .unwrap();
        w.apply(None, &ServerMsg::Welcome(welcome));
        assert!(w.floor_items.is_empty());
    }

    #[test]
    fn repair_tools_are_kept_by_item_until_the_welcome() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"iuse","part":1,"parts":2,"l":[["repair-pack","h",2,300]]}"#);
        feed(&mut w, r#"{"t":"iuse","part":2,"parts":2,"l":[["concrete","t","concrete","",[3]]]}"#);
        assert!(w.repair_tools.contains("repair-pack"));
        assert!(!w.repair_tools.contains("concrete"), "a floor is not a repair tool");
        let welcome = serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 2, "x": 0, "y": 0
        }))
        .unwrap();
        w.apply(None, &ServerMsg::Welcome(welcome));
        assert!(w.repair_tools.is_empty());
    }

    #[test]
    fn variation_tree_colour_and_belt_output_come_from_extra() {
        let e = Entity::from(&record(Some(json!({"tv": 3, "tc": 2, "u": "o"}))));
        assert_eq!((e.variation, e.tree_colour, e.belt_output), (Some(2), Some(1), true));
    }

    #[test]
    fn no_extra_means_no_variation_colour_or_belt_output() {
        let e = Entity::from(&record(None));
        assert_eq!((e.variation, e.tree_colour, e.belt_output), (None, None, false));
    }

    #[test]
    fn zero_or_bad_variation_means_none() {
        let e = Entity::from(&record(Some(json!({"tv": 0, "tc": "x", "u": "i"}))));
        assert_eq!((e.variation, e.tree_colour, e.belt_output), (None, None, false));
    }

    #[test]
    fn cliff_piece_comes_from_extra_co_with_underscores() {
        let piece = |extra| Entity::from(&record(extra)).cliff;
        assert_eq!(piece(Some(json!({"co": "none-to-south"}))), Some("none_to_south"));
        assert_eq!(piece(Some(json!({"co": "sideways"}))), None, "not a piece");
        assert_eq!(piece(None), None);
    }

    #[test]
    fn marked_for_deconstruction_comes_from_extra_d() {
        assert!(Entity::from(&record(Some(json!({"d": 1})))).marked);
        assert!(!Entity::from(&record(Some(json!({"d": 0})))).marked);
        assert!(!Entity::from(&record(Some(json!({"tv": 2})))).marked, "a record without d is not marked");
        assert!(!Entity::from(&record(None)).marked);
    }

    #[test]
    fn quality_comes_from_extra_q_with_normal_as_none() {
        let quality = |extra| Entity::from(&record(extra)).quality;
        assert_eq!(quality(Some(json!({"q": "rare"}))), Some("rare".into()));
        assert_eq!(quality(Some(json!({"q": "normal"}))), None, "normal is no quality");
        assert_eq!(quality(Some(json!({"q": ""}))), None, "an empty name is normal too");
        assert_eq!(quality(Some(json!({"tv": 2}))), None, "a record without q is normal");
        assert_eq!(quality(None), None);
    }

    #[test]
    fn upgrade_comes_from_extra_up_and_its_quality_from_uq() {
        let upgrade = |extra| Entity::from(&record(extra)).upgrade;
        assert_eq!(upgrade(Some(json!({"up": 7, "uq": "rare"}))), Some((7, Some("rare".into()))));
        assert_eq!(upgrade(Some(json!({"up": 7}))), Some((7, None)), "a normal target has no uq");
        assert_eq!(upgrade(Some(json!({"up": 7, "uq": "normal"}))), Some((7, None)));
        assert_eq!(upgrade(Some(json!({"uq": "rare"}))), None, "uq alone marks nothing");
        assert_eq!(upgrade(Some(json!({"up": -1}))), None, "not an id");
        assert_eq!(upgrade(None), None);
    }

    #[test]
    fn resource_amount_comes_from_extra_a() {
        let e = Entity::from(&record(Some(json!({"a": 500}))));
        assert_eq!(e.amount, Some(500));
        let none = Entity::from(&record(None));
        assert_eq!(none.amount, None);
        let bad = Entity::from(&record(Some(json!({"a": "lots"}))));
        assert_eq!(bad.amount, None);
    }

    fn welcome_message() -> ServerMsg {
        serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 2, "x": 0, "y": 0
        }))
        .map(ServerMsg::Welcome)
        .unwrap()
    }

    #[test]
    fn wind_is_cleared_by_a_surface_change_and_by_welcome() {
        let mut w = World::default();
        w.apply(None, &ServerMsg::Wind { speed: 0.02, orientation: 0.25 });
        assert_eq!(w.wind, Some((0.02, 0.25)));
        w.apply(
            None,
            &ServerMsg::Surface(serde_json::from_value(json!({"surface": "nauvis", "si": 1, "x": 0, "y": 0})).unwrap()),
        );
        assert_eq!(w.wind, None, "the old surface's wind goes with it");
        w.apply(None, &ServerMsg::Wind { speed: 0.02, orientation: 0.25 });
        assert_eq!(w.wind, Some((0.02, 0.25)));
        w.apply(None, &welcome_message());
        assert_eq!(w.wind, None);
    }

    #[test]
    fn clear_world_forgets_the_sky_and_the_day_cycle() {
        let mut w = World::default();
        w.apply(None, &ServerMsg::Sky(Sky { daytime: 0.3, darkness: 0.4 }));
        w.day.planet = "nauvis".into();
        w.day.always_day = true;
        w.clear_world();
        assert!(w.sky.is_none());
        assert_eq!(w.day, DayCycle::default());
    }

    #[test]
    fn me_sets_the_player_state() {
        let mut w = World::default();
        let env = unleashed_protocol::parse_line(
            r#"{"t":"me","u":5,"x":256,"y":-512,"d":4,"w":1,"a":125,"sh":1,"m":40,"tl":1,"v":9,"vs":-150}"#,
        )
        .unwrap();
        w.apply(env.tick, &env.msg);
        assert_eq!(
            w.player_state,
            PlayerState {
                walking: true,
                angle: Some(0.125),
                shooting: true,
                mining: Some(0.4),
                mining_tool: true,
                vehicle: Some(9),
                vehicle_speed: Some(-0.15),
                mining_at: None,
                health: None,
            }
        );
        w.clear_world();
        assert_eq!(w.player_state, PlayerState::default());
    }

    #[test]
    fn the_controlled_character_is_not_a_mover() {
        let mut w = World::default();
        for line in [r#"{"t":"me","u":5,"x":0,"y":0}"#, r#"{"t":"mv","part":1,"parts":1,"l":[[5,1,0,0],[6,1,256,0]]}"#]
        {
            let env = unleashed_protocol::parse_line(line).unwrap();
            w.apply(env.tick, &env.msg);
        }
        assert_eq!(w.movers.keys().copied().collect::<Vec<_>>(), vec![6]);
    }

    #[test]
    fn me_sets_the_mined_position_only_while_mining() {
        let mut w = World::default();
        let mining =
            unleashed_protocol::parse_line(r#"{"t":"me","u":5,"x":0,"y":0,"m":40,"mx":512,"my":-256}"#).unwrap();
        w.apply(mining.tick, &mining.msg);
        assert_eq!(w.player_state.mining_at, Some([2.0, -1.0]));
        let stopped = unleashed_protocol::parse_line(r#"{"t":"me","u":5,"x":0,"y":0}"#).unwrap();
        w.apply(stopped.tick, &stopped.msg);
        assert_eq!(w.player_state.mining_at, None);
    }

    #[test]
    fn cinfo_sets_the_run_factor_and_a_welcome_forgets_it() {
        let mut w = World::default();
        assert_eq!(w.run_factor(), 1.0);
        let env = unleashed_protocol::parse_line(
            r#"{"t":"cinfo","k":5,"run":1300,"eqmv":0,"reach":100,"pick":10,"craft":1000}"#,
        )
        .unwrap();
        w.apply(env.tick, &env.msg);
        assert_eq!(w.char_info.map(|c| (c.reach, c.pick)), Some((100, 10)));
        assert_eq!(w.run_factor(), 1.3);
        w.apply(None, &welcome_message());
        assert_eq!(w.char_info, None);
        assert_eq!(w.run_factor(), 1.0);
    }

    #[test]
    fn guns_are_kept_until_a_new_session() {
        let mut w = World::default();
        let guns = Guns { selected: 1, slots: Vec::new(), vehicle: None };
        w.apply(None, &ServerMsg::Guns(guns.clone()));
        assert_eq!(w.guns, Some(guns));
        w.apply(None, &welcome_message());
        assert_eq!(w.guns, None);
    }

    #[test]
    fn run_factor_adds_equipment_and_never_goes_to_zero() {
        let with =
            |run, eqmv| World { char_info: Some(CharInfo { run, eqmv, ..Default::default() }), ..Default::default() };
        assert_eq!(with(1000, 250).run_factor(), 1.25);
        assert_eq!(with(-2000, 500).run_factor(), 1.0);
    }

    #[test]
    fn a_complete_mv_round_sets_the_period_and_tick() {
        let mut w = World::default();
        assert_eq!(w.mover_period, 2);
        let part = |n: u32| {
            unleashed_protocol::parse_line(&format!(
                r#"{{"t":"mv","k":{},"part":{n},"parts":2,"p":4,"l":[[1,7,0,0]]}}"#,
                100 + n - 1
            ))
            .unwrap()
        };
        let p1 = part(1);
        w.apply(p1.tick, &p1.msg);
        assert_eq!((w.mover_period, w.movers_tick), (2, 0));
        let p2 = part(2);
        w.apply(p2.tick, &p2.msg);
        assert_eq!((w.mover_period, w.movers_tick), (4, 101));
    }

    /// A world with chunk (0, 0): a machine (unit 9, proto 3 at 256, 256) and a tree (unit 0, proto 4
    /// at 512, 512).
    fn world_with_a_machine_and_a_tree() -> World {
        let mut w = World::default();
        let ents = EntsMsg {
            cx: 0,
            cy: 0,
            part: 1,
            parts: 1,
            entities: vec![
                EntityRecord { unit: 9, proto: 3, x: 256, y: 256, dir: 0, extra: None },
                EntityRecord { unit: 0, proto: 4, x: 512, y: 512, dir: 0, extra: None },
            ],
        };
        w.apply(None, &ServerMsg::Ents(ents));
        w
    }

    fn units_in(w: &World, key: (i32, i32)) -> Vec<u64> {
        w.chunks.get(&key).map_or(vec![], |c| c.entities.iter().map(|e| e.unit).collect())
    }

    fn record_at(unit: u64, x: i64, y: i64, dir: u8) -> EntityRecord {
        EntityRecord { unit, proto: 3, x, y, dir, extra: None }
    }

    #[test]
    fn upd_replaces_the_entity_with_its_new_record() {
        let mut w = world_with_a_machine_and_a_tree();
        w.apply(None, &ServerMsg::Updated(record_at(9, 256, 256, 4)));
        let machines: Vec<_> = w.chunks[&(0, 0)].entities.iter().filter(|e| e.unit == 9).collect();
        assert_eq!(machines.len(), 1);
        assert_eq!(machines[0].dir, 4);
    }

    #[test]
    fn mined_tree_that_is_gone_is_removed() {
        let mut w = world_with_a_machine_and_a_tree();
        let target = EntityRef { unit: 0, proto: 4, x: 512, y: 512 };
        w.apply(None, &ServerMsg::Mined { target, gone: true });
        assert_eq!(units_in(&w, (0, 0)), vec![9]);
    }

    #[test]
    fn mined_entity_still_there_is_kept() {
        let mut w = world_with_a_machine_and_a_tree();
        let target = EntityRef { unit: 9, proto: 3, x: 256, y: 256 };
        w.apply(None, &ServerMsg::Mined { target, gone: false });
        assert_eq!(units_in(&w, (0, 0)), vec![9, 0]);
    }

    #[test]
    fn del_empties_the_chunk_and_a_second_del_changes_nothing() {
        let mut w = world_with_a_machine_and_a_tree();
        let machine = EntityRef { unit: 9, proto: 3, x: 256, y: 256 };
        w.apply(None, &ServerMsg::Removed(machine));
        assert_eq!(units_in(&w, (0, 0)), vec![0]);
        w.apply(None, &ServerMsg::Removed(machine));
        assert_eq!(units_in(&w, (0, 0)), vec![0]);
        w.apply(None, &ServerMsg::Removed(EntityRef { unit: 0, proto: 4, x: 512, y: 512 }));
        assert!(units_in(&w, (0, 0)).is_empty());
    }

    #[test]
    fn add_goes_to_the_chunk_its_position_is_in() {
        let mut w = world_with_a_machine_and_a_tree();
        w.chunks.insert((-1, 0), Chunk::default());
        w.apply(None, &ServerMsg::Added(record_at(5, -1, 0, 0)));
        assert_eq!(units_in(&w, (-1, 0)), vec![5]);
        assert_eq!(units_in(&w, (0, 0)), vec![9, 0]);
    }

    #[test]
    fn add_to_a_chunk_the_world_lacks_is_dropped() {
        let mut w = world_with_a_machine_and_a_tree();
        w.apply(None, &ServerMsg::Added(record_at(5, -1, 0, 0)));
        assert!(!w.chunks.contains_key(&(-1, 0)));
        assert_eq!(units_in(&w, (0, 0)), vec![9, 0]);
    }

    #[test]
    fn add_twice_of_the_same_unit_leaves_one() {
        let mut w = world_with_a_machine_and_a_tree();
        w.apply(None, &ServerMsg::Added(record_at(9, 256, 256, 2)));
        w.apply(None, &ServerMsg::Added(record_at(9, 256, 256, 2)));
        assert_eq!(units_in(&w, (0, 0)), vec![0, 9]);
    }

    #[test]
    fn upd_keeps_a_machines_states_but_a_lamps_are_forgotten() {
        let mut w = world_with_a_machine_and_a_tree();
        let proto =
            |kind: &str| EntityProto { name: kind.into(), kind: kind.into(), selection: [0.0; 4], map_colour: [0; 3] };
        w.entity_protos.insert(2, proto("lamp"));
        w.statuses.insert(9, 0);
        w.states.insert(9, 1);
        w.states.insert(7, 1);
        w.apply(None, &ServerMsg::Updated(record_at(9, 256, 256, 4)));
        assert_eq!(w.states.get(&9), Some(&1));
        w.apply(None, &ServerMsg::Added(EntityRecord { unit: 7, proto: 2, x: 0, y: 0, dir: 0, extra: None }));
        assert!(!w.states.contains_key(&7));
    }

    #[test]
    fn fluid_offsets_come_from_extra_fk_and_fo_in_pairs() {
        let e = Entity::from(&record(Some(json!({"fk": [0, -512, 256, 0, 7], "fo": [-256, 128]}))));
        assert_eq!(e.fluid_joined, vec![[0, -512], [256, 0]], "an odd last entry is dropped");
        assert_eq!(e.fluid_open, vec![[-256, 128]]);
        let bad = Entity::from(&record(Some(json!({"fk": "x", "fo": [1, "y", 2, 3]}))));
        assert!(bad.fluid_joined.is_empty());
        assert_eq!(bad.fluid_open, vec![[2, 3]], "a pair with a non-integer is skipped");
        let none = Entity::from(&record(None));
        assert!(none.fluid_joined.is_empty() && none.fluid_open.is_empty());
    }

    #[test]
    fn mirror_comes_from_extra_mr_one() {
        assert!(Entity::from(&record(Some(json!({"mr": 1})))).mirror);
        assert!(!Entity::from(&record(Some(json!({"mr": 0})))).mirror);
        assert!(!Entity::from(&record(Some(json!({"mr": "1"})))).mirror);
        assert!(!Entity::from(&record(None)).mirror);
    }

    #[test]
    fn joined_sides_come_from_pc_or_jn() {
        assert_eq!(Entity::from(&record(Some(json!({"pc": 3})))).joined, 3, "pipes send pc");
        assert_eq!(Entity::from(&record(Some(json!({"jn": 130})))).joined, 130, "walls send jn");
        assert_eq!(Entity::from(&record(Some(json!({"jn": 4})))).joined, 4, "heat pipes send jn");
        assert_eq!(Entity::from(&record(Some(json!({"pc": 1, "jn": 2})))).joined, 1, "pc comes first");
        assert_eq!(Entity::from(&record(Some(json!({"jn": 300})))).joined, 0, "a value past a byte is dropped");
        assert_eq!(Entity::from(&record(None)).joined, 0);
    }

    #[test]
    fn ghost_comes_from_extra_gh() {
        let e = Entity::from(&record(Some(json!({"gh": 3}))));
        assert_eq!(e.ghost, Some(3));
        assert_eq!(Entity::from(&record(Some(json!({"gh": "x"})))).ghost, None);
        assert_eq!(Entity::from(&record(None)).ghost, None);
    }

    /// A world with chunk (0, 0) holding a ghost of proto 3 (unit 5, at 384, 384).
    fn world_with_a_ghost() -> World {
        let mut w = World::default();
        let ghost = EntityRecord { unit: 5, proto: 9, x: 384, y: 384, dir: 0, extra: Some(json!({"gh": 3})) };
        w.apply(None, &ServerMsg::Ents(EntsMsg { cx: 0, cy: 0, part: 1, parts: 1, entities: vec![ghost] }));
        w
    }

    #[test]
    fn an_entity_built_on_a_ghost_drops_the_ghost() {
        let mut w = world_with_a_ghost();
        w.apply(None, &ServerMsg::Added(record_at(7, 384, 384, 0)));
        assert_eq!(units_in(&w, (0, 0)), vec![7]);
    }

    #[test]
    fn a_ghost_stays_for_another_spot_or_another_entity() {
        let mut w = world_with_a_ghost();
        w.apply(None, &ServerMsg::Added(record_at(7, 640, 384, 0)));
        assert_eq!(units_in(&w, (0, 0)), vec![5, 7]);
        let other = EntityRecord { unit: 8, proto: 4, x: 384, y: 384, dir: 0, extra: None };
        w.apply(None, &ServerMsg::Added(other));
        assert_eq!(units_in(&w, (0, 0)), vec![5, 7, 8]);
    }

    #[test]
    fn a_new_ghost_keeps_the_ghost_on_its_spot() {
        let mut w = world_with_a_ghost();
        let again = EntityRecord { unit: 6, proto: 9, x: 384, y: 384, dir: 0, extra: Some(json!({"gh": 3})) };
        w.apply(None, &ServerMsg::Added(again));
        assert_eq!(units_in(&w, (0, 0)), vec![5, 6]);
    }

    #[test]
    fn build_reach_is_the_build_distance_plus_the_slack() {
        let with = |build| World { char_info: Some(CharInfo { build, ..Default::default() }), ..Default::default() };
        assert_eq!(with(100).build_reach(), 11.5);
        assert_eq!(with(60).build_reach(), 7.5);
        assert_eq!(with(0).build_reach(), 11.5);
        assert_eq!(World::default().build_reach(), 11.5);
    }

    #[test]
    fn cinfo_build_is_read_into_the_char_info() {
        let mut w = World::default();
        let env = unleashed_protocol::parse_line(r#"{"t":"cinfo","k":5,"build":100}"#).unwrap();
        w.apply(env.tick, &env.msg);
        assert_eq!(w.char_info.map(|c| c.build), Some(100));
        assert_eq!(w.build_reach(), 11.5);
    }

    #[test]
    fn quickbar_keeps_each_rows_page_and_the_top_rows_as_the_page() {
        let mut w = World::default();
        assert_eq!(w.quickbar_pages, [1]);
        let qb = unleashed_protocol::parse_line(r#"{"t":"qb","p":3,"pg":[3,1,2,4],"l":[]}"#).unwrap();
        w.apply(qb.tick, &qb.msg);
        assert_eq!((w.quickbar_page, w.quickbar_pages.as_slice()), (3, [3, 1, 2, 4].as_slice()));
    }

    #[test]
    fn quickbar_and_main_inventory_are_kept_and_an_absent_main_keeps_the_old() {
        let mut w = World::default();
        assert_eq!(w.quickbar_page, 1);
        let qb = unleashed_protocol::parse_line(r#"{"t":"qb","p":2,"l":["iron-chest","",""]}"#).unwrap();
        w.apply(qb.tick, &qb.msg);
        assert_eq!((w.quickbar_page, w.quickbar.len()), (2, 3));
        assert_eq!(w.quickbar[0], Some(ItemId::normal("iron-chest")));
        let slots = unleashed_protocol::parse_line(r#"{"t":"slots","l":{"main":[["iron-plate",50],0]}}"#).unwrap();
        w.apply(slots.tick, &slots.msg);
        assert_eq!(w.main_slots, vec![Some((ItemId::normal("iron-plate"), 50)), None]);
        let none = unleashed_protocol::parse_line(r#"{"t":"slots","l":{}}"#).unwrap();
        w.apply(none.tick, &none.msg);
        assert_eq!(w.main_slots.len(), 2);
    }

    #[test]
    fn trash_and_filters_follow_the_slots_message() {
        let mut w = World::default();
        let first = unleashed_protocol::parse_line(
            r#"{"t":"slots","l":{"main":[["iron-plate",50]],"trash":[["stone",3]]},"fl":[[1,"iron-plate"]]}"#,
        )
        .unwrap();
        w.apply(first.tick, &first.msg);
        assert_eq!(w.trash_slots, vec![Some((ItemId::normal("stone"), 3))]);
        assert_eq!(w.main_filters, [(1, ItemId::normal("iron-plate"))]);
        // A message with only the trash keeps the main inventory and its filters.
        let trash = unleashed_protocol::parse_line(r#"{"t":"slots","l":{"trash":[0]}}"#).unwrap();
        w.apply(trash.tick, &trash.msg);
        assert_eq!((w.trash_slots.clone(), w.main_slots.len()), (vec![None], 1));
        assert_eq!(w.main_filters.len(), 1, "no main, so the filters stay");
        // A main inventory with no filters clears them, as the bridge sends none when there are none.
        let cleared = unleashed_protocol::parse_line(r#"{"t":"slots","l":{"main":[0]}}"#).unwrap();
        w.apply(cleared.tick, &cleared.msg);
        assert!(w.main_filters.is_empty());
    }

    #[test]
    fn the_open_screen_is_the_last_gui_until_its_unit_closes_or_a_new_session() {
        let mut w = World::default();
        let open = unleashed_protocol::parse_line(r#"{"t":"gui","u":5,"p":3,"kind":"container","bar":4}"#).unwrap();
        w.apply(open.tick, &open.msg);
        assert_eq!(w.screen.as_ref().map(|s| (s.unit, s.bar)), Some((5, Some(4))));
        let other = unleashed_protocol::parse_line(r#"{"t":"gui","u":9,"closed":true}"#).unwrap();
        w.apply(other.tick, &other.msg);
        assert!(w.screen.is_some(), "another unit's closing keeps it");
        let closed = unleashed_protocol::parse_line(r#"{"t":"gui","u":5,"closed":true}"#).unwrap();
        w.apply(closed.tick, &closed.msg);
        assert!(w.screen.is_none(), "the same unit's closing clears it");
        w.apply(open.tick, &open.msg);
        w.apply(None, &welcome_message());
        assert!(w.screen.is_none(), "a new session clears it");
    }

    #[test]
    fn a_screen_keeps_the_last_recipes_and_packs_of_its_unit_until_new_ones_come() {
        let mut w = World::default();
        let list = unleashed_protocol::parse_line(
            r#"{"t":"gui","u":5,"kind":"crafter","rl":["b","a"],"rg":[["g","1","s","1"],["g","1","s","1"]]}"#,
        )
        .unwrap();
        w.apply(list.tick, &list.msg);
        let sorted: Vec<&str> =
            w.screen.as_ref().unwrap().recipes.as_ref().unwrap().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(sorted, ["a", "b"], "the list is sorted as rdet's is");
        let plain = unleashed_protocol::parse_line(r#"{"t":"gui","u":5,"kind":"crafter","pr":10}"#).unwrap();
        w.apply(plain.tick, &plain.msg);
        assert_eq!(w.screen.as_ref().unwrap().recipes.as_ref().map(Vec::len), Some(2), "kept without rl");
        let other = unleashed_protocol::parse_line(r#"{"t":"gui","u":6,"kind":"lab","li":["x"]}"#).unwrap();
        w.apply(other.tick, &other.msg);
        assert_eq!(w.screen.as_ref().unwrap().recipes, None, "another unit's list is not kept");
        let lab = unleashed_protocol::parse_line(r#"{"t":"gui","u":6,"kind":"lab"}"#).unwrap();
        w.apply(lab.tick, &lab.msg);
        assert_eq!(w.screen.as_ref().unwrap().lab, Some(vec!["x".to_string()]), "kept without li");
    }

    #[test]
    fn a_vehicle_s_logistic_groups_are_kept_for_its_unit_until_new_ones_come() {
        let mut w = World::default();
        let first = unleashed_protocol::parse_line(
            r#"{"t":"gui","u":5,"kind":"car","lc":{"tu":0,"on":1,"sec":{},"gr":[["Ammo",2]]}}"#,
        )
        .unwrap();
        w.apply(first.tick, &first.msg);
        let plain =
            unleashed_protocol::parse_line(r#"{"t":"gui","u":5,"kind":"car","lc":{"tu":1,"on":0,"sec":{}}}"#).unwrap();
        w.apply(plain.tick, &plain.msg);
        let logistics = w.screen.as_ref().unwrap().logistics.clone().unwrap();
        assert_eq!((logistics.trash_unrequested, logistics.on), (true, false), "the new state");
        assert_eq!(logistics.groups, Some(vec![("Ammo".to_string(), 2)]), "kept without gr");
        let other =
            unleashed_protocol::parse_line(r#"{"t":"gui","u":6,"kind":"car","lc":{"tu":0,"on":1,"sec":{}}}"#).unwrap();
        w.apply(other.tick, &other.msg);
        assert_eq!(w.screen.as_ref().unwrap().logistics.as_ref().unwrap().groups, None, "another unit's are not kept");
    }

    #[test]
    fn research_is_the_current_technology_and_its_progress_until_a_new_session() {
        let mut w = World::default();
        let rs = unleashed_protocol::parse_line(r#"{"t":"rs","cur":"automation-2","pr":420}"#).unwrap();
        w.apply(rs.tick, &rs.msg);
        assert_eq!(w.research, Some(("automation-2".to_string(), 420)));
        let none = unleashed_protocol::parse_line(r#"{"t":"rs","cur":"","pr":0}"#).unwrap();
        w.apply(none.tick, &none.msg);
        assert_eq!(w.research, None);
        w.apply(rs.tick, &rs.msg);
        w.apply(None, &welcome_message());
        assert_eq!(w.research, None, "a new session clears it");
    }

    #[test]
    fn removing_a_unit_drops_what_the_world_keeps_about_it() {
        let mut w = world_with_a_machine_and_a_tree();
        w.states.insert(9, 1);
        w.statuses.insert(9, 0);
        w.apply(None, &ServerMsg::Removed(EntityRef { unit: 9, proto: 3, x: 256, y: 256 }));
        assert!(!w.states.contains_key(&9));
        assert!(!w.statuses.contains_key(&9));
    }

    /// Applies one line from the bridge.
    fn feed(w: &mut World, line: &str) {
        let env = unleashed_protocol::parse_line(line).unwrap();
        w.apply(env.tick, &env.msg);
    }

    /// The item ids of the world's ground items, in order.
    fn ground_ids(w: &World) -> Vec<u32> {
        w.ground_items.iter().map(|g| g.item).collect()
    }

    #[test]
    fn two_ground_parts_make_one_list_in_part_order() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":50,"part":2,"parts":2,"l":[2,0,0]}"#);
        assert!(w.ground_items.is_empty(), "a part alone isn't an update");
        feed(&mut w, r#"{"t":"gi","k":50,"part":1,"parts":2,"l":[1,256,0]}"#);
        assert_eq!(
            w.ground_items,
            [GroundItem { item: 1, at: [256, 0] }, GroundItem { item: 2, at: [0, 0] }],
            "part 1 first, whichever came first"
        );
    }

    #[test]
    fn a_lost_part_keeps_the_old_list_until_a_full_update_replaces_it() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":10,"part":1,"parts":2,"l":[1,0,0]}"#);
        feed(&mut w, r#"{"t":"gi","k":10,"part":2,"parts":2,"l":[2,0,0]}"#);
        assert_eq!(ground_ids(&w), [1, 2]);
        // The part 2 of this update is lost: the list stays as it was.
        feed(&mut w, r#"{"t":"gi","k":20,"part":1,"parts":2,"l":[3,0,0]}"#);
        assert_eq!(ground_ids(&w), [1, 2]);
        feed(&mut w, r#"{"t":"gi","k":30,"part":1,"parts":2,"l":[4,0,0]}"#);
        feed(&mut w, r#"{"t":"gi","k":30,"part":2,"parts":2,"l":[5,0,0]}"#);
        assert_eq!(ground_ids(&w), [4, 5]);
    }

    #[test]
    fn an_empty_update_clears_the_ground_items() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":10,"part":1,"parts":1,"l":[1,0,0]}"#);
        assert_eq!(ground_ids(&w), [1]);
        feed(&mut w, r#"{"t":"gi","k":20,"part":1,"parts":1,"l":[]}"#);
        assert!(w.ground_items.is_empty());
        // An older update is late, and doesn't bring the item back.
        feed(&mut w, r#"{"t":"gi","k":15,"part":1,"parts":1,"l":[1,0,0]}"#);
        assert!(w.ground_items.is_empty());
    }

    #[test]
    fn a_late_part_of_an_older_round_does_not_drop_the_newer_one() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":10,"part":1,"parts":2,"l":[1,0,0]}"#);
        feed(&mut w, r#"{"t":"gi","k":20,"part":1,"parts":2,"l":[2,0,0]}"#);
        feed(&mut w, r#"{"t":"gi","k":10,"part":2,"parts":2,"l":[3,0,0]}"#);
        assert!(w.ground_items.is_empty(), "the older round's part is no part of the newer one");
        feed(&mut w, r#"{"t":"gi","k":20,"part":2,"parts":2,"l":[4,0,0]}"#);
        assert_eq!(ground_ids(&w), [2, 4]);
    }

    #[test]
    fn a_pickup_off_the_ground_removes_one_item_at_its_spot() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":100,"part":1,"parts":1,"l":[1,256,256,1,256,256,2,0,0]}"#);
        assert_eq!(w.ground_items.len(), 3);
        // Key 0 and nothing of the stack left: one of the two plates at (256, 256) goes.
        feed(&mut w, r#"{"t":"pku","k":110,"l":[["iron-plate",1,256,256,0,0,0,1]]}"#);
        assert_eq!(w.ground_items, [GroundItem { item: 1, at: [256, 256] }, GroundItem { item: 2, at: [0, 0] }]);
        // A belt's key, or a stack with some left there, takes nothing.
        feed(&mut w, r#"{"t":"pku","k":120,"l":[["iron-plate",1,256,256,817,18001,0,1]]}"#);
        feed(&mut w, r#"{"t":"pku","k":120,"l":[["iron-plate",1,256,256,0,0,3,1]]}"#);
        assert_eq!(w.ground_items.len(), 2);
    }

    #[test]
    fn an_update_older_than_a_pickup_does_not_bring_the_item_back() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":100,"part":1,"parts":1,"l":[1,0,0]}"#);
        feed(&mut w, r#"{"t":"pku","k":110,"l":[["iron-plate",1,0,0,0,0,0,1]]}"#);
        assert!(w.ground_items.is_empty());
        feed(&mut w, r#"{"t":"gi","k":100,"part":1,"parts":1,"l":[1,0,0]}"#);
        assert!(w.ground_items.is_empty(), "the update is older than the pickup");
        feed(&mut w, r#"{"t":"gi","k":120,"part":1,"parts":1,"l":[1,0,0]}"#);
        assert_eq!(ground_ids(&w), [1], "a newer update shows it again");
    }

    #[test]
    fn clearing_the_world_empties_the_ground_items_and_the_tick() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"gi","k":100,"part":1,"parts":1,"l":[1,0,0]}"#);
        w.apply(None, &welcome_message());
        assert!(w.ground_items.is_empty());
        feed(&mut w, r#"{"t":"gi","k":5,"part":1,"parts":1,"l":[2,0,0]}"#);
        assert_eq!(ground_ids(&w), [2], "the new session's updates aren't late");
    }

    #[test]
    fn a_complete_health_round_replaces_the_damaged_entities() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"hp","k":10,"part":1,"parts":2,"l":[41,250]}"#);
        assert!(w.health.is_empty(), "a part alone isn't a round");
        feed(&mut w, r#"{"t":"hp","k":10,"part":2,"parts":2,"l":[42,1000]}"#);
        assert_eq!(w.health.get(&41), Some(&0.25));
        assert_eq!(w.health.get(&42), Some(&1.0));
        feed(&mut w, r#"{"t":"hp","k":20,"part":1,"parts":1,"l":[43,500]}"#);
        assert_eq!(w.health.len(), 1, "a newer round replaces the last");
        assert_eq!(w.health.get(&43), Some(&0.5));
        feed(&mut w, r#"{"t":"hp","k":30,"part":1,"parts":1,"l":[]}"#);
        assert!(w.health.is_empty(), "an empty round empties it");
    }

    #[test]
    fn a_removed_entity_leaves_the_health_and_a_new_session_forgets_it() {
        let mut w = World::default();
        feed(&mut w, r#"{"t":"hp","k":10,"part":1,"parts":1,"l":[41,250,42,600]}"#);
        feed(&mut w, r#"{"t":"del","k":11,"u":41,"p":1,"x":0,"y":0}"#);
        assert_eq!(w.health.get(&41), None);
        assert_eq!(w.health.get(&42), Some(&0.6));
        w.apply(None, &welcome_message());
        assert!(w.health.is_empty());
    }

    #[test]
    fn a_welcome_without_a_character_keeps_dead_and_a_lower_dead_counts_after_it() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"dead","k":20,"left":600}"#);
        let none = serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 0, "x": 0, "y": 0
        }))
        .map(ServerMsg::Welcome)
        .unwrap();
        w.apply(Some(5), &none);
        assert_eq!(w.dead, Some(Dead { left: 600, tick: 0 }), "still dead, its tick reset");
        apply_line(&mut w, r#"{"t":"dead","k":10,"left":0}"#);
        assert_eq!(w.dead, Some(Dead { left: 0, tick: 10 }), "a lower tick of the new session counts");
    }

    /// Applies one message as the wire would give it (its tick from `k`).
    fn apply_line(w: &mut World, line: &str) {
        let env = unleashed_protocol::parse_line(line).unwrap();
        w.apply(env.tick, &env.msg);
    }

    #[test]
    fn dead_empties_the_player_and_a_late_me_does_not_bring_it_back() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"me","k":10,"u":5,"x":0,"y":0,"w":1}"#);
        apply_line(&mut w, r#"{"t":"dead","k":20,"left":600}"#);
        assert_eq!(w.player, None);
        assert_eq!(w.player_state, PlayerState::default());
        assert_eq!(w.dead, Some(Dead { left: 600, tick: 20 }));
        // A `me` sent before the death is late; one with no tick can't be placed, so it is late too.
        apply_line(&mut w, r#"{"t":"me","k":15,"u":5,"x":256,"y":0}"#);
        apply_line(&mut w, r#"{"t":"me","u":5,"x":256,"y":0}"#);
        assert_eq!((w.player, w.dead.is_some()), (None, true));
        // One sent after it brings the character back.
        apply_line(&mut w, r#"{"t":"me","k":25,"u":5,"x":256,"y":0}"#);
        assert_eq!((w.player, w.dead), (Some((5, [1.0, 0.0])), None));
    }

    #[test]
    fn the_vehicle_grid_is_kept_and_the_characters_is_not() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"eq","kind":"char","u":3,"w":10,"h":10,"l":{}}"#);
        assert_eq!(w.vehicle_grid, None, "the character's armour grid is not the vehicle's");
        apply_line(&mut w, r#"{"t":"eq","kind":"veh","u":7,"w":6,"h":8,"l":{}}"#);
        assert_eq!(w.vehicle_grid.as_ref().map(|g| (g.unit, g.w, g.h)), Some((7, 6, 8)));
        apply_line(&mut w, r#"{"t":"eq","kind":"veh","u":0,"w":0,"h":0,"l":{}}"#);
        assert_eq!(w.vehicle_grid, None, "a vehicle with no grid, or none open, has none");
        apply_line(&mut w, r#"{"t":"eq","kind":"char","u":3,"w":10,"h":10,"l":{}}"#);
        assert_eq!(w.character_grid.as_ref().map(|g| (g.unit, g.w, g.h)), Some((3, 10, 10)));
        apply_line(&mut w, r#"{"t":"eq","kind":"char","u":3,"w":0,"h":0,"l":{}}"#);
        assert_eq!(w.character_grid, None, "a character with no armour grid has none");
    }

    #[test]
    fn a_dead_older_than_the_last_sign_of_life_is_ignored() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"me","k":50,"u":5,"x":0,"y":0}"#);
        apply_line(&mut w, r#"{"t":"dead","k":40,"left":0}"#);
        assert_eq!((w.player.is_some(), w.dead), (true, None));
        // A newer one counts, and an older one after it is ignored too.
        apply_line(&mut w, r#"{"t":"dead","k":60,"left":0}"#);
        apply_line(&mut w, r#"{"t":"dead","k":55,"left":9}"#);
        assert_eq!(w.dead, Some(Dead { left: 0, tick: 60 }));
    }

    #[test]
    fn a_welcome_with_a_character_brings_it_back_and_one_without_has_no_player() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"dead","k":20,"left":0}"#);
        w.apply(None, &welcome_message());
        assert_eq!((w.player.map(|(u, _)| u), w.dead), (Some(2), None));
        let mut w = World::default();
        let none = serde_json::from_value(json!({
            "v": 1, "surface": "nauvis", "si": 1, "u": 0, "x": 0, "y": 0
        }))
        .map(ServerMsg::Welcome)
        .unwrap();
        w.apply(None, &none);
        assert_eq!((w.player, w.dead), (None, None));
    }

    #[test]
    fn health_is_a_ratio_only_while_hurt() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"me","u":5,"x":0,"y":0,"hp":125,"mhp":250}"#);
        assert_eq!(w.player_state.health, Some(0.5));
        apply_line(&mut w, r#"{"t":"me","u":5,"x":0,"y":0,"hp":250,"mhp":250}"#);
        assert_eq!(w.player_state.health, None, "full health is no bar");
        apply_line(&mut w, r#"{"t":"me","u":5,"x":0,"y":0,"hp":10,"mhp":0}"#);
        assert_eq!(w.player_state.health, None, "an unknown maximum is no bar");
        apply_line(&mut w, r#"{"t":"me","u":5,"x":0,"y":0}"#);
        assert_eq!(w.player_state.health, None);
    }

    #[test]
    fn a_recipe_list_comes_in_parts_and_is_sorted_when_it_is_whole() {
        let mut w = World::default();
        let rows = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        rdet(&mut w, 1, 2, &rows(&[&recipe_line("gear", "intermediate", "b", "x", "b")]));
        assert!(w.recipes.is_empty(), "not whole yet");
        assert_eq!(w.recipes_rev, 0);
        rdet(&mut w, 2, 2, &rows(&[&recipe_line("chest", "logistics", "a", "s", "a")]));
        assert_eq!(names(&w), ["chest", "gear"], "by group order, then subgroup, then order");
        assert_eq!(w.recipes_rev, 1);
    }

    #[test]
    fn recipes_order_by_group_then_subgroup_then_order_then_name() {
        let mut w = World::default();
        let rows = [
            recipe_line("c", "g2", "b", "s", "a"),
            recipe_line("b", "g1", "a", "s2", "a"),
            recipe_line("a2", "g1", "a", "s1", "b"),
            recipe_line("a1", "g1", "a", "s1", "b"),
            recipe_line("z", "g1", "a", "s1", "a"),
        ];
        rdet(&mut w, 1, 1, &rows);
        assert_eq!(names(&w), ["z", "a1", "a2", "b", "c"]);
    }

    #[test]
    fn a_part_that_does_not_follow_drops_the_unfinished_list() {
        let mut w = World::default();
        let one = [recipe_line("first", "g", "a", "s", "a")];
        rdet(&mut w, 1, 3, &one);
        rdet(&mut w, 3, 3, &one);
        rdet(&mut w, 2, 3, &one);
        assert!(w.recipes.is_empty(), "the list was dropped at part 3, so part 2 starts nothing");
        assert_eq!(w.recipes_rev, 0);
        rdet(&mut w, 1, 1, &[recipe_line("only", "g", "a", "s", "a")]);
        assert_eq!(names(&w), ["only"]);
    }

    #[test]
    fn a_part_of_another_list_size_or_out_of_range_is_dropped() {
        let mut w = World::default();
        rdet(&mut w, 1, 2, &[recipe_line("a", "g", "a", "s", "a")]);
        rdet(&mut w, 2, 3, &[recipe_line("b", "g", "a", "s", "a")]);
        rdet(&mut w, 5, 2, &[recipe_line("c", "g", "a", "s", "a")]);
        assert!(w.recipes.is_empty());
        rdet(&mut w, 1, 1, &[recipe_line("d", "g", "a", "s", "a")]);
        assert_eq!(names(&w), ["d"]);
    }

    #[test]
    fn a_new_list_keeps_the_old_one_until_it_is_whole() {
        let mut w = World::default();
        rdet(&mut w, 1, 1, &[recipe_line("old", "g", "a", "s", "a")]);
        rdet(&mut w, 1, 2, &[recipe_line("new", "g", "a", "s", "a")]);
        assert_eq!(names(&w), ["old"], "the old list stays while the new one comes");
        assert_eq!(w.recipes_rev, 1);
        rdet(&mut w, 2, 2, &[]);
        assert_eq!(names(&w), ["new"]);
        assert_eq!(w.recipes_rev, 2);
    }

    #[test]
    fn a_new_session_empties_the_recipes_and_the_queue_but_a_surface_change_keeps_them() {
        let mut w = World::default();
        rdet(&mut w, 1, 1, &[recipe_line("a", "g", "a", "s", "a")]);
        apply_line(&mut w, r#"{"t":"craftable","l":[["a",3]]}"#);
        apply_line(&mut w, r#"{"t":"cq","pr":500,"l":[[1,"a",2,0]]}"#);
        w.clear_world();
        assert_eq!((names(&w), w.craftable.len(), w.craft_queue.len()), (vec!["a"], 1, 1));
        let rev = w.recipes_rev;
        w.apply(None, &welcome_message());
        assert!(w.recipes.is_empty());
        assert!(w.craftable.is_empty() && w.craft_queue.is_empty());
        assert_eq!(w.craft_progress, 0);
        assert_eq!(w.recipes_rev, rev + 1);
    }

    #[test]
    fn a_new_session_drops_an_unfinished_list() {
        let mut w = World::default();
        rdet(&mut w, 1, 2, &[recipe_line("a", "g", "a", "s", "a")]);
        w.apply(None, &welcome_message());
        rdet(&mut w, 2, 2, &[]);
        assert!(w.recipes.is_empty());
    }

    #[test]
    fn craftable_and_the_queue_are_replaced_each_time() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"craftable","l":[["a",3],["b",1]]}"#);
        apply_line(&mut w, r#"{"t":"craftable","l":[["b",2]]}"#);
        assert_eq!(w.craftable.len(), 1);
        assert_eq!(w.craftable.get("b"), Some(&2));
        apply_line(&mut w, r#"{"t":"cq","pr":250,"l":[[3,"a",6,0],[4,"g",2,1]]}"#);
        assert_eq!((w.craft_progress, w.craft_queue.len()), (250, 2));
        assert_eq!((w.craft_queue[1].index, w.craft_queue[1].prerequisite), (4, true));
        apply_line(&mut w, r#"{"t":"cq","l":{}}"#);
        assert_eq!((w.craft_progress, w.craft_queue.is_empty()), (0, true));
    }

    #[test]
    fn pq_gives_each_pole_quality_its_reaches_and_a_later_list_replaces_them() {
        let mut w = World::default();
        assert!(w.pole_quality.is_empty(), "none until the bridge sends them");
        apply_line(&mut w, r#"{"t":"pq","l":[[12,"rare",13,5.5],[12,"uncommon",11,4.5]]}"#);
        assert_eq!(w.pole_quality.len(), 2);
        assert_eq!(w.pole_quality[&(12, "rare".to_string())], PoleReach { wire: 13.0, supply: 5.5 });
        apply_line(&mut w, r#"{"t":"pq","l":[[12,"rare",13,5.5]]}"#);
        assert_eq!(w.pole_quality.len(), 1, "a later list replaces the earlier one");
        apply_line(&mut w, r#"{"t":"pq","l":[]}"#);
        assert!(w.pole_quality.is_empty(), "an empty list says there are none");
    }

    #[test]
    fn pq_names_its_poles_by_their_prototypes_and_welcome_clears_them() {
        let mut w = World::default();
        let medium = EntityProto {
            name: "medium-electric-pole".into(),
            kind: "electric-pole".into(),
            selection: [-0.5, -0.5, 0.5, 0.5],
            map_colour: [0, 0, 0],
        };
        w.entity_protos.insert(12, medium);
        apply_line(&mut w, r#"{"t":"pq","l":[[12,"rare",13,5.5],[99,"rare",11,4.5]]}"#);
        assert_eq!(w.pole_ids.get("medium-electric-pole"), Some(&12), "the id by the name");
        assert_eq!(w.pole_ids.len(), 1, "an id without a prototype has no name");
        w.apply(None, &welcome_message());
        assert!(w.pole_quality.is_empty() && w.pole_ids.is_empty(), "a welcome clears the pole reaches");
    }

    #[test]
    fn quals_are_kept_in_the_bridge_s_order_and_replaced_when_sent_again() {
        let mut w = World::default();
        assert!(w.qualities.is_empty(), "none until the bridge sends them");
        apply_line(&mut w, r#"{"t":"quals","l":[["normal",0,1,"ffffff"],["rare",3,0,"ff8000"]]}"#);
        let names: Vec<(&str, u32, bool)> =
            w.qualities.iter().map(|q| (q.name.as_str(), q.level, q.unlocked)).collect();
        assert_eq!(names, [("normal", 0, true), ("rare", 3, false)]);
        apply_line(&mut w, r#"{"t":"quals","l":[["normal",0,1,"ffffff"]]}"#);
        assert_eq!(w.qualities.len(), 1, "a later list replaces the earlier one");
    }

    /// A chunk with a machine (unit 9) whose `av` is a recipe, and a chest (unit 11) with none.
    fn world_with_alt_entities() -> World {
        let machine = EntityRecord {
            unit: 9,
            proto: 3,
            x: 256,
            y: 256,
            dir: 0,
            extra: Some(json!({"av": ["r", "iron-gear-wheel"]})),
        };
        let chest = EntityRecord { unit: 11, proto: 5, x: 512, y: 512, dir: 0, extra: None };
        let mut w = World::default();
        w.apply(None, &ServerMsg::Ents(EntsMsg { cx: 0, cy: 0, part: 1, parts: 1, entities: vec![machine, chest] }));
        w
    }

    fn view_of(w: &World, unit: u64) -> Option<AltView> {
        let entity = w.chunks[&(0, 0)].entities.iter().find(|e| e.unit == unit)?;
        entity.view.as_deref().cloned()
    }

    #[test]
    fn an_entity_reads_its_view_from_extra_av_and_none_without_one() {
        let w = world_with_alt_entities();
        assert_eq!(view_of(&w, 9), Some(AltView::Recipe { recipe: "iron-gear-wheel".into(), quality: None }));
        assert_eq!(view_of(&w, 11), None);
    }

    #[test]
    fn avu_replaces_a_view_skips_units_the_world_lacks_and_zero_clears_one() {
        let mut w = world_with_alt_entities();
        apply_line(&mut w, r#"{"t":"avu","l":[[9,["f",["iron-plate"],1]],[77,["p","water"]],[11,["p","water"]]]}"#);
        assert_eq!(view_of(&w, 9), Some(AltView::Filters { filters: vec![filter("iron-plate")], blacklist: true }));
        assert_eq!(view_of(&w, 11), Some(AltView::Pump { fluid: "water".into() }));
        apply_line(&mut w, r#"{"t":"avu","l":[[11,0]]}"#);
        assert_eq!(view_of(&w, 11), None, "0 says it shows none now");
        assert_eq!(w.chunks[&(0, 0)].entities.len(), 2, "a unit the world lacks adds no entity");
    }

    fn filter(name: &str) -> unleashed_protocol::AltFilter {
        unleashed_protocol::AltFilter { name: name.into(), quality: None, comparator: "=".into() }
    }

    #[test]
    fn eprops_rows_are_kept_by_prototype_and_a_welcome_clears_them() {
        let mut w = World::default();
        apply_line(&mut w, r#"{"t":"eprops","l":[[12,0,0,0,{"isq":[["m",0,0.7,0.5,4,1,1.1,-0.1]]}]]}"#);
        apply_line(&mut w, r#"{"t":"eprops","l":[[13,0,0,0,{"isq":[["l",0,0.5,0.5,6,2,1,0]]}]]}"#);
        assert_eq!(w.alt_rows.len(), 2, "a later message adds to the earlier ones");
        assert_eq!(w.alt_rows[&12][0].per_row, 4);
        apply_line(&mut w, r#"{"t":"eprops","l":[[12,0,0,0,{"isq":[["a",0,0,1,2,1,1,0]]}]]}"#);
        assert_eq!(w.alt_rows[&12][0].kind, 'a', "the same prototype's rows are replaced");
        w.apply(None, &welcome_message());
        assert!(w.alt_rows.is_empty());
    }

    #[test]
    fn alt_contents_are_kept_only_for_the_turning_they_answer() {
        let mut w = world_with_alt_entities();
        apply_line(&mut w, r#"{"t":"ac","g":1,"l":[[11,"iron-plate"]]}"#);
        assert!(w.alt.chests.is_empty(), "no turning on: nothing is kept");
        w.alt.turn_on(2);
        apply_line(&mut w, r#"{"t":"ac","g":1,"l":[[11,"iron-plate"]]}"#);
        assert!(w.alt.chests.is_empty(), "an answer to another turning is dropped");
        apply_line(&mut w, r#"{"t":"ac","g":2,"l":[[11,"iron-plate",["copper-plate",["iron-plate","rare"]]]]}"#);
        assert_eq!(w.alt.chests[&11].len(), 3, "the kinds, with their qualities");
        apply_line(&mut w, r#"{"t":"ac","g":2,"l":[[11]]}"#);
        assert!(!w.alt.chests.contains_key(&11), "[unit] says it has none now");
        w.alt.turn_off();
        apply_line(&mut w, r#"{"t":"ac","g":2,"l":[[11,"iron-plate"]]}"#);
        assert!(w.alt.chests.is_empty(), "off keeps nothing");
    }

    #[test]
    fn machine_and_tank_rows_go_with_their_unit_and_a_removed_unit_forgets_them() {
        let mut w = world_with_alt_entities();
        w.alt.turn_on(3);
        apply_line(&mut w, r#"{"t":"am","g":3,"l":[[9,["speed-module",0]]]}"#);
        apply_line(&mut w, r#"{"t":"af","g":3,"l":[[11,"water"]]}"#);
        assert_eq!(w.alt.machines[&9].modules.len(), 2);
        assert_eq!(w.alt.fluids[&11], "water");
        apply_line(&mut w, r#"{"t":"af","g":3,"l":[[11]]}"#);
        assert!(w.alt.fluids.is_empty(), "[unit] says the tank is empty now");
        apply_line(&mut w, r#"{"t":"af","g":3,"l":[[11,"water"]]}"#);
        w.apply(None, &ServerMsg::Removed(EntityRef { unit: 11, proto: 5, x: 512, y: 512 }));
        assert!(w.alt.fluids.is_empty(), "a tank that went takes its row");
        assert!(w.alt.machines.contains_key(&9));
    }

    #[test]
    fn a_welcome_clears_the_contents_but_keeps_the_turning() {
        let mut w = world_with_alt_entities();
        w.alt.turn_on(4);
        apply_line(&mut w, r#"{"t":"af","g":4,"l":[[11,"water"]]}"#);
        w.apply(None, &welcome_message());
        assert!(w.alt.fluids.is_empty());
        assert_eq!(w.alt.g, Some(4), "the bridge is told the count again after a welcome");
    }
}
