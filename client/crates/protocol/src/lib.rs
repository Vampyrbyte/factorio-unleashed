//! The bridge wire protocol (unleashed-bridge `docs/PROTOCOL.md`), and a network thread that keeps
//! a session with the bridge.
//!
//! JSON lines only for now (binary frames come next). The thread owns the UDP socket. It says
//! `hello` every second, puts reliable messages back in order, asks for lost ones (`nack`) and
//! falls back to `resync`. The caller gets decoded messages in order through [`Connection::poll`].

pub mod binary;
pub mod messages;

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};

pub use messages::*;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_BRIDGE_PORT: u16 = 34200;
/// Ports a client may bind (one per client on the machine).
pub const CLIENT_PORTS: std::ops::RangeInclusive<u16> = 34201..=34208;
/// How far from the player, in tiles, the bridge sends decoratives (`dd` in hello).
pub const DECORATIVE_DISTANCE: u32 = 96;
/// Most chunk keys in one `bre` message.
const REREAD_BATCH: usize = 512;
/// Most splitter sides in one `bsx` message.
const HINT_ASK_BATCH: usize = 64;

const HELLO_EVERY: Duration = Duration::from_secs(1);
/// How long a reliable gap may stay open after a `nack` before falling back to `resync`.
const NACK_TIMEOUT: Duration = Duration::from_millis(250);
/// The bridge rate-limits `resync` to once every 2 s.
const RESYNC_EVERY: Duration = Duration::from_secs(2);
/// No datagram for this long while connected: the session is considered lost.
const SILENCE_LIMIT: Duration = Duration::from_secs(5);

/// What the network thread reports.
#[derive(Debug)]
pub enum NetEvent {
    /// A message, in order (reliable ones by `r`).
    Message(Envelope),
    /// The bridge went quiet; the thread keeps saying hello and a new `welcome` restarts things.
    Lost,
}

/// An entity named in a command: its unit number (0 when it has none), its prototype id and its
/// position in 1/256 tile (the entity's identity, as the bridge's records give it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
}

/// A filter to set (`set_inserter`'s `f` entries, `set_splitter`'s `f`). `spec` None is a bare name: the bridge keeps a
/// slot's filter as it is when it has the item already, else gives the item in normal quality with "=". `spec`
/// `(quality, comparator)` sets both; `("", "")` is any quality. An empty item clears the filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub item: String,
    pub spec: Option<(String, String)>,
}

impl Filter {
    /// A bare name: the item, with no quality or comparator given (`""` clears).
    pub fn bare(item: &str) -> Self {
        Self { item: item.to_string(), spec: None }
    }

    /// The wire form: the bare name, or `[item, quality, comparator]`.
    fn wire(&self) -> Value {
        match &self.spec {
            None => json!(self.item),
            Some((quality, comparator)) => json!([self.item, quality, comparator]),
        }
    }
}

impl std::fmt::Display for Filter {
    /// The item's name, or `[item,quality,comparator]` for a filter with a quality or comparator.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.spec {
            None => write!(f, "{}", self.item),
            Some((quality, comparator)) => write!(f, "[{},{quality},{comparator}]", self.item),
        }
    }
}

/// The hand's stack a fast transfer puts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldStack {
    pub item: String,
    /// The stack's quality when it isn't normal (`q`).
    pub quality: Option<String>,
    /// The main inventory slot (1-based) it is in.
    pub slot: u32,
    /// Names the drag: the bridge counts the stack down over its entities.
    pub drag: u32,
    /// How many the hand holds, on a drag's first entity only.
    pub count: Option<u32>,
}

/// What the caller asks the network thread to send.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Stream the square of chunks around `centre` reaching `radius` chunks out.
    Subscribe {
        centre: (i32, i32),
        radius: u32,
    },
    /// Centre (tiles) and radius (tiles) for movers and machine states.
    Focus {
        x: f64,
        y: f64,
        radius: f64,
    },
    /// Ask for the game's own chart of the chunks `cx1..=cx2`, `cy1..=cy2` (`map`, at `res` 1). `have` holds the
    /// stamps of the charts the client holds, `(cx, cy, stamp)`; the bridge answers `same` for an unchanged one.
    /// `layers` are the kinds of map view rows wanted (`lay`, e.g. "s" for train stops; empty for none), and
    /// `tags` asks for the surface's tags after the charts (`tags` 1).
    Map {
        cx1: i32,
        cy1: i32,
        cx2: i32,
        cy2: i32,
        have: Vec<(i32, i32, u64)>,
        layers: String,
        tags: bool,
    },
    /// Ask the bridge to read these belt lanes again (`bre`), when a drift check disagrees.
    /// Not resent after a new session: the lanes it names belong to the old one.
    Reread {
        keys: Vec<i64>,
    },
    /// Ask the bridge for these splitter sides' crossing hints (`bsx`): the client doesn't know their
    /// alternation yet. Not resent after a new session.
    HintAsks {
        sides: Vec<(u64, u8)>,
    },
    /// Walk in a 16-way direction (only the 8 even ones are used), or stop (None). Repeat every
    /// ~150 ms while held: the bridge stops it 0.5 s after the last.
    Walk {
        dir: Option<u8>,
    },
    /// Mine `target` (None: nothing named, the bridge mines what is at the point), the cursor being
    /// `offset` tiles from the character as the client draws it. Repeat every ~150 ms while held.
    /// `press`: the mine key press it belongs to (`a`, from 1; 0 sends none). See `Command::Build`.
    Mine {
        target: Option<Target>,
        offset: [f64; 2],
        press: u32,
    },
    MineStop,
    /// Pick up items in reach (Factorio's pick-items held). Repeat every ~150 ms while held.
    Pickup,
    PickupStop,
    /// Rotate the entity (`reverse`: the other way).
    Rotate {
        target: Target,
        reverse: bool,
    },
    /// Flip the entity as the game does (`vertical`: top to bottom, else left to right): the direction
    /// reflected, and mirrored where its prototype mirrors.
    Flip {
        target: Target,
        vertical: bool,
    },
    /// Build one `item` at `x`, `y` (1/256 tile; the bridge snaps it) facing `dir` (16-way).
    /// `ghost`: an entity ghost instead; `super_forced`: a super-forced ghost; `mirror`: flipped;
    /// `slot`: the main inventory slot (1-based) the hand takes it from.
    /// `replace_exit`: an underground exit at this position (1/256 tile, as `x`, `y`) is taken back
    /// first, so the build moves the exit (`rx`, `ry`).
    /// `exit`: for an underground belt, Some(true) builds it as an exit and Some(false) as an entrance,
    /// whatever lies behind it (`ex` 1 / 0); None lets the bridge pick from what is behind it (no `ex`).
    /// `take_belt`: a real transport belt on the build's tile is taken back into the character first (`tb`);
    /// a belt drag sends it with the ghost underground pair it puts round an obstacle.
    /// `press`: the build key press it belongs to (`a`, from 1): one press's builds share it, so the bridge
    /// makes them one undo. 0 sends none.
    Build {
        item: String,
        /// The item's quality (`q`), None for normal; always sent. Ghosts too.
        quality: Option<String>,
        x: i64,
        y: i64,
        dir: u8,
        ghost: bool,
        super_forced: bool,
        mirror: bool,
        slot: Option<u32>,
        replace_exit: Option<(i64, i64)>,
        exit: Option<bool>,
        take_belt: bool,
        press: u32,
    },
    /// Ask which poles an electric pole `item` would wire to at `x`, `y` (1/256 tile; the bridge
    /// snaps it). `id` is echoed back in the answer (`pwr`). `quality`: the pole's (`q`), None for normal.
    PoleWires {
        item: String,
        quality: Option<String>,
        x: i64,
        y: i64,
        id: u32,
    },
    /// Drop one `item` of the hand's stack on the spot `x`, `y` (1/256 tile, as the build's). The bridge
    /// puts it into the entity there if it takes it, else on a belt or on the ground. `slot`: the main
    /// inventory slot (1-based) the hand holds it from (`hs`). `quality`: the item's (`q`), None for normal; always sent.
    Drop {
        item: String,
        quality: Option<String>,
        x: i64,
        y: i64,
        slot: Option<u32>,
    },
    /// Use the hand's `item` (a capsule) on the spot `x`, `y` (tiles, sent as 1/256 tile): thrown there, or
    /// eaten when it is used on the character (the bridge decides). `slot`: the main inventory slot (1-based)
    /// the hand holds it from (`hs`).
    Throw {
        item: String,
        x: f64,
        y: f64,
        slot: Option<u32>,
    },
    /// Ctrl + click: put the hand's stack into `target` (`held`), or take what it has out (`held` None).
    /// `half`: half the stack (the split control). `held` is sent with the hand's stack and its drag
    /// (see `HeldStack`).
    Fast {
        target: Target,
        half: bool,
        held: Option<HeldStack>,
    },
    /// Paste the settings `source` has (the copied entity) onto `target`: the bridge copies what the two
    /// have in common, as the game does. `source` is sent as `f` (unit, proto, x, y).
    PasteSettings {
        source: Target,
        target: Target,
    },
    /// Undo the action the bridge remembers as `id` (`hist`), or redo it (`Redo`).
    Undo {
        id: u32,
    },
    Redo {
        id: u32,
    },
    /// Repair with the repair tool `item` (held: its `slot` in the main inventory, `hs`) the building at `target`,
    /// held with the build key; `None` stops the repair (`{"t":"repair"}`). See PROTOCOL.md's `repair`.
    Repair {
        target: Option<Target>,
        item: String,
        /// The tool's quality when it isn't normal (`q`); None for normal.
        quality: Option<String>,
        slot: Option<u32>,
    },
    /// Lay the floor `item` on the `n` by `n` brush centred at `x`, `y` (1/256 tile). `turned`: the item's
    /// other tile (`r`). `slot`: the main inventory slot (1-based) the hand takes it from (`hs`).
    LayFloor {
        item: String,
        x: i64,
        y: i64,
        n: u32,
        turned: bool,
        slot: Option<u32>,
    },
    /// Take up the floors under the `n` by `n` brush centred at `x`, `y` (1/256 tile), as the mine key does
    /// with a floor in the hand.
    MineFloor {
        x: i64,
        y: i64,
        n: u32,
    },
    /// Shoot with the character's gun (`shoot`): at the enemies near it (the game picks the target),
    /// at the aim point `x`, `y` (tiles, sent as 1/256 tile), or stop (`mode` None). Repeat every ~150 ms
    /// while held: the bridge stops after 0.5 s without one.
    Shoot {
        mode: Option<ShootMode>,
        x: f64,
        y: f64,
    },
    /// Use the character's gun slot `slot` (1-based, `gun`).
    Gun {
        slot: u32,
    },
    /// Ask for the dead character's respawn (`respawn`): the bridge starts the game's own respawn.
    Respawn,
    /// Put `item` in the quickbar's slot `slot` (1 to 100, page-major; "" clears it) (`qb_set`).
    /// `quality` is the item's quality when it isn't normal (`q`); None for normal.
    QuickbarSet {
        slot: u32,
        item: String,
        quality: Option<String>,
    },
    /// Turn quickbar row `row` (1 to 4, the top first) to page `page` (1 to 10) (`qb_page`).
    QuickbarPage {
        row: u32,
        page: u32,
    },
    /// Move `n` of the stack in `from`'s slot `fi` (1-based) into `to`'s slot `ti` (1-based): `n` 0 moves the whole
    /// stack (`move`, no `n` sent then). `unit`: the open screen's entity (sent as `u`) when a role is its `chest`.
    Move {
        from: Role,
        fi: u32,
        to: Role,
        ti: u32,
        n: u32,
        unit: Option<u64>,
    },
    /// Factorio's Shift or Ctrl click on slot `fi` (1-based) of `from` (`xfer`): see `TransferKind`. `unit` as for
    /// `Move`.
    Transfer {
        from: Role,
        fi: u32,
        kind: TransferKind,
        unit: Option<u64>,
    },
    /// Open the machine screen of the entity `target` (`open`), within the character's reach.
    Open {
        target: Target,
    },
    /// Close the open machine screen (`close`).
    CloseScreen,
    /// Set the open chest's limit: machines may use its first `n` slots (`set_bar`).
    SetBar {
        unit: u64,
        n: u32,
    },
    /// Set the main inventory slot `slot`'s filter (1-based) to `item`; "" clears it (`inv_filter`).
    /// `quality` is the stack's quality when it isn't normal (`q`), so that the filter takes that quality only.
    InventoryFilter {
        slot: u32,
        item: String,
        quality: Option<String>,
    },
    /// Craft `n` of `recipe` by hand (`craft`): as many as can be made when `n` is more (the bridge caps it).
    Craft {
        recipe: String,
        n: u32,
    },
    /// Take `n` off the crafting queue's entry `i` (its index in `cq`), and give back what it had used (`cancel_craft`).
    CancelCraft {
        i: u32,
        n: u32,
    },
    /// Set the open machine's recipe (`set_recipe`), or clear it with None (sent as `""`). `unit` is the screen's.
    SetRecipe {
        unit: u64,
        recipe: Option<String>,
    },
    /// Change the open inserter's settings (`set_inserter`). Only the fields given are changed: `filters` is the whole
    /// list, `blacklist` the mode (true is a blacklist), `use_filters` whether the filters are used and `size` the hand
    /// size override (0 for none).
    SetInserter {
        unit: u64,
        filters: Option<Vec<Filter>>,
        blacklist: Option<bool>,
        use_filters: Option<bool>,
        size: Option<u32>,
    },
    /// Change the open splitter's priorities and filter (`set_splitter`). Only the fields given are changed; `filter`
    /// is `""` for none.
    SetSplitter {
        unit: u64,
        input: Option<Side>,
        output: Option<Side>,
        filter: Option<Filter>,
    },
    /// Change the open turret's priority targets (`set_targets`): `list` is the whole new list of entity names, and
    /// `ignore` whether the unlisted targets are ignored. Only the fields given are changed.
    SetTargets {
        unit: u64,
        list: Option<Vec<String>>,
        ignore: Option<bool>,
    },
    /// Set the open pump's fluid filter (`set_pump`): the fluid's name, "" for none.
    SetPump {
        unit: u64,
        fluid: String,
    },
    /// Set one slot of a section of the open requester chest or vehicle (`set_request`): `item` None clears the slot,
    /// else it asks for `item` from `min` to `max` (None: no maximum). `section` and `slot` are 1-based. `quality` is
    /// the quality and comparator the slot asks for (`""` any quality), sent as `q` and `c`; None sends neither.
    SetRequest {
        unit: u64,
        section: u32,
        slot: u32,
        item: Option<String>,
        min: u32,
        max: Option<u32>,
        quality: Option<(String, String)>,
    },
    /// Exchange two slots of a section of the open requester chest or vehicle (`swap_requests`).
    SwapRequests {
        unit: u64,
        section: u32,
        a: u32,
        b: u32,
    },
    /// A logistic section of the open requester chest or vehicle (`set_section`): 0 as `section` adds one (in `group`,
    /// when given); `remove` deletes it; `group` puts it in a group ("" takes it out); `active` and `multiplier` are
    /// set. Only the fields given are sent.
    SetSection {
        unit: u64,
        section: u32,
        remove: bool,
        group: Option<String>,
        active: Option<bool>,
        multiplier: Option<f64>,
    },
    /// The open requester chest's or vehicle's "Trash unrequested" (`trash_unrequested`), and a vehicle's logistics
    /// switch (`on`), as `set_chest_logistics` sends them. Only the fields given are sent.
    SetLogistics {
        unit: u64,
        trash_unrequested: Option<bool>,
        on: Option<bool>,
    },
    /// Deletes a logistic group of the force (`del_group`); its sections keep their requests.
    DeleteGroup {
        unit: u64,
        group: String,
    },
    /// Press one of a storage tank's or pipe's flush buttons (`flush`).
    Flush {
        unit: u64,
        what: Flush,
    },
    /// Put equipment from the vehicle's inventory into its grid (`eq_put`): from slot `slot` (0: none known, the
    /// bridge finds `item`), at `at` (the first place it fits when none), `how` much. `quality` is the item's quality
    /// (`q`), None for normal; always sent, and the bridge takes that quality only.
    EquipPut {
        unit: u64,
        slot: u32,
        item: String,
        quality: Option<String>,
        at: Option<(u32, u32)>,
        how: Amount,
    },
    /// Take equipment out of the vehicle's grid (`eq_take`): the piece over cell `at`, `how` much, into inventory slot
    /// `to` when it is empty (else wherever it fits).
    EquipTake {
        unit: u64,
        at: (u32, u32),
        to: Option<u32>,
        how: Amount,
    },
    /// Turn the vehicle's logistics while moving on or off (`eq_toggle`, "logistics").
    EquipToggle {
        unit: u64,
        on: bool,
    },
    /// Switch the character's personal roboport (`movement` false, `allow_dispatching_robots`) or its movement bonus
    /// equipment (`movement` true, the grid's `inhibit_movement_bonus`) on or off (`eq_toggle`, kind `char`).
    EquipSwitch {
        movement: bool,
        on: bool,
    },
    /// A new, empty blueprint book of `item` into the library stack (`bk_new`), answered with `bp_ok` for -1.
    BookNew {
        q: u32,
        item: String,
    },
    /// Alt mode switched on (`on`) or off, for the chests' and machines' contents (`altc`). `g` counts the turnings
    /// on, from 1; the bridge sends it back with each answer. An on is sent again after each welcome, as `Subscribe`.
    AltContents {
        on: bool,
        g: u32,
    },
    /// Copy the buildings, ghosts and rails in `area` (`x1`, `y1`, `x2`, `y2`, in tiles, sent as 1/256 tile) into the
    /// bridge's clipboard, which answers with `clip`. `cut`: the copy also marks what it copied for deconstruction
    /// (`cut`).
    Copy {
        area: [f64; 4],
        cut: bool,
    },
    /// Paste the copy at `at` (tiles, sent as 1/256 tile) facing `dir` (16-way), flipped when `mirror`. `mode` is the
    /// build mode (`bm`): 0 normal, 1 forced (marks trees and rocks in the way), 2 super-forced (marks buildings too).
    Paste {
        at: [f64; 2],
        dir: u8,
        mirror: bool,
        mode: u8,
    },
    /// Mark the entities in `area` for deconstruction, or unmark them (`cancel`). `area` as for `Copy`. `slot` is the
    /// deconstruction planner's main slot (-1 the library stack), or 0 for everything.
    Decon {
        area: [f64; 4],
        cancel: bool,
        slot: i32,
    },
    /// Ask for the copy of the blueprint in `slot` (main slot, or -1 the library stack): answered with `clip`, which
    /// says its `slot` (`bp_look`).
    BlueprintLook {
        slot: i32,
    },
    /// The hand lets go of the library stack (`bp_put`): a kept blueprint goes to the main inventory, else it is
    /// cleared. With `to`, a kept one goes into that main slot instead when it is empty. `record` says the stack is a
    /// copy of a library record (`rec`), which goes into `to` as a copy does; without `to` it changes nothing.
    BlueprintPut {
        to: Option<u32>,
        record: bool,
    },
    /// Copy `area` into a new blueprint in the library stack (`copy` with `bp`, `to` -1 and `new`), kept in the
    /// inventory later when `keep`. `area` as for `Copy`.
    BlueprintNew {
        area: [f64; 4],
        keep: bool,
    },
    /// Place the blueprint in `slot` (main slot, or -1 the library stack) at `at` facing `dir` (16-way), flipped when
    /// `mirror`. `mode` is the build mode, as for `Paste` (`blueprint`).
    BlueprintPlace {
        slot: i32,
        at: [f64; 2],
        dir: u8,
        mirror: bool,
        mode: u8,
    },
    /// Mark the area for upgrade by the upgrade planner in `slot` (main slot, or -1), or unmark it (`cancel`), or
    /// downgrade it (`down`). `area` as for `Copy` (`upgrade`).
    Upgrade {
        slot: i32,
        area: [f64; 4],
        cancel: bool,
        down: bool,
    },
    /// Ask for the blueprint in `slot` (main slot, or -1 the library stack) and its window's contents (`bp_open`):
    /// answered with `bpw` (see [`BlueprintInfo`](crate::BlueprintInfo)), then with its copy. `q` is the request's
    /// number, echoed back. `path` names a page of a book (see [`Command::BookOpen`]); empty for the stack itself.
    BlueprintOpen {
        q: u32,
        slot: i32,
        path: Vec<u32>,
    },
    /// Write the blueprint window's state into the blueprint in `slot` (`bp_save`). `copy`: the copy button, which puts
    /// the copy in the library stack and keeps the blueprint in `slot` (`to` -1). See [`BlueprintState`]. `path` as
    /// for `BlueprintOpen`.
    BlueprintSave {
        q: u32,
        slot: i32,
        path: Vec<u32>,
        copy: bool,
        state: BlueprintState,
    },
    /// Destroy the blueprint, book or planner in `slot` (`bp_del`), without asking. `path` as for `BlueprintOpen`.
    BlueprintDelete {
        slot: i32,
        path: Vec<u32>,
    },
    /// Ask for the deconstruction or upgrade planner in `slot` (main slot, or -1 the library stack) and its window's
    /// contents (`pl_open`): answered with `plw` (see [`PlannerInfo`](crate::PlannerInfo)). `q` is echoed back. `path`
    /// as for `BlueprintOpen`.
    PlannerOpen {
        q: u32,
        slot: i32,
        path: Vec<u32>,
    },
    /// The planner window's copy button for the planner in main slot `slot` (`pl_copy`): a copy goes to the hand.
    /// `path` as for `BlueprintOpen`.
    PlannerCopy {
        q: u32,
        slot: i32,
        path: Vec<u32>,
    },
    /// Change one setting of the planner in `slot` (`pl_set`). Answered with `plw`, also when it is refused. `path` as
    /// for `BlueprintOpen`.
    PlannerSet {
        q: u32,
        slot: i32,
        path: Vec<u32>,
        change: PlannerChange,
    },
    /// Ask for the book in `slot` at `path` and its window's pages (`bk_open`): answered with `bkw`
    /// (see [`BookPart`]). `path` names the page of the book to open: its places down from the main slot `slot`, the
    /// last one being the book. Empty for the book in `slot` itself.
    BookOpen {
        q: u32,
        slot: i32,
        path: Vec<u32>,
    },
    /// The book's name, description and icons (`bk_label`), all or nothing, answered with `bkw`. `name` and `text`
    /// are empty when none, as for a planner's label.
    BookLabel {
        q: u32,
        slot: i32,
        path: Vec<u32>,
        name: String,
        text: String,
        icons: Vec<BlueprintIcon>,
    },
    /// The book's active page moves on by `step` places (`bk_page`, 1 or -1): over the empty places and round the
    /// ends. Answered with `bkw` when `q` is set, else as `bp_look` is for `slot`.
    BookPage {
        q: Option<u32>,
        slot: i32,
        path: Vec<u32>,
        step: i32,
    },
    /// Takes the page at `path` out of its book (`bk_take`): into the hand, the main inventory, or every page of its
    /// item into the main inventory. Answered with `bp_ok` and `bp_look` for -1 (`how` `Hand`), and with `bkw` for the
    /// book.
    BookTake {
        q: u32,
        slot: i32,
        path: Vec<u32>,
        how: BookTake,
    },
    /// Puts the stack `from` (a main slot, or -1 the library stack) into place `place` of the book (`bk_put`), answered
    /// with `bkw` for the book.
    BookPut {
        q: u32,
        slot: i32,
        path: Vec<u32>,
        place: u32,
        from: i32,
    },
    /// Copy `area` into the blueprint in main slot `slot`, which the window's "new contents" fills (`copy` with `bp`
    /// and `to`). `area` as for `Copy`.
    BlueprintInto {
        slot: i32,
        area: [f64; 4],
    },
    /// Ask for the blueprint, book or planner in `slot` (main slot, or -1 the library stack), or the page at `path` in
    /// that book, as its exchange string (`bp_get`). `q` is the request's number, echoed back. The answer comes in
    /// `bp` parts (see [`BlueprintStringPart`]). `path` as for `BlueprintOpen`.
    StringGet {
        q: u32,
        slot: i32,
        path: Vec<u32>,
    },
    /// Import `text`, an exchange string, into the library stack and keep it (`bp_set` with `keep`): the hand lets go
    /// of what it holds first. The text goes in parts of 8000 characters. Answered with `bp_ok` for `q`: `item` when
    /// it imported, `no` when it didn't (`no` 2 for a bad string).
    StringImport {
        q: u32,
        text: String,
    },
}

/// Where a page taken out of a book goes (`bk_take`'s `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookTake {
    /// Into the hand: the library stack, kept (`k` 0).
    Hand,
    /// Into the main inventory (`k` 1).
    One,
    /// Every page of the same item into the main inventory, until it is full (`k` 2).
    All,
}

/// The blueprint window's state to write (`bp_save`): the name and description (empty when none), the icons, the grid
/// settings (None: snap to grid is off), and the numbers of the entities and tiles to take out of the blueprint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintState {
    pub name: String,
    pub text: String,
    pub icons: Vec<BlueprintIcon>,
    pub grid: Option<BlueprintGrid>,
    /// The entity numbers (as the window's preview names them) to take out, in any order.
    pub removed: Vec<u32>,
    /// The tile places (as the window's preview names them) to take out, in any order.
    pub removed_tiles: Vec<u32>,
    /// Whole tiles to move the kept things by (`mv`), so that the grid's frame becomes the blueprint's origin. `[0, 0]`
    /// when nothing moves.
    pub shift: [i32; 2],
}

/// One of a blueprint's icons: its place (1 to 4), its signal's kind (`item`, `fluid` or `virtual`), its name and its
/// quality ("normal" when it has none).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintIcon {
    pub index: u32,
    pub kind: String,
    pub name: String,
    pub quality: String,
}

/// A blueprint's snap to grid: the grid's width and height in tiles, whether the position is absolute, and the
/// grid position (`[x, y]`) when there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlueprintGrid {
    pub size: [i32; 2],
    pub absolute: bool,
    pub position: Option<[i32; 2]>,
}

/// One change to a planner (`pl_set`). Each one is a single setting; the answer is the planner as it now is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannerChange {
    /// The planner's name, description and icons (`label`). Empty name or description are not sent.
    Label { name: String, text: String, icons: Vec<BlueprintIcon> },
    /// Trees and rocks only (`trees`).
    TreesOnly(bool),
    /// The entity filters are a blacklist (`em`), not a whitelist.
    EntityBlacklist(bool),
    /// The tile filters are a blacklist (`tm`), not a whitelist.
    TileBlacklist(bool),
    /// The tile mode (`ts`).
    TileMode(TileMode),
    /// The entity filter at `index`; None empties it (`ef`).
    EntityFilter { index: u32, filter: Option<PlannerFilter> },
    /// The tile filter at `index`; None empties it (`tf`).
    TileFilter { index: u32, name: Option<String> },
    /// One side of the upgrade mapping at `index`; None empties the side (`map`).
    Mapping { index: u32, side: MapSide, thing: Option<MapThing> },
}

/// An entity filter of a deconstruction planner: an entity's name and its quality and comparator (`spec`). None is
/// any quality.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerFilter {
    pub name: String,
    pub spec: Option<(String, String)>,
}

/// What a mapping's side takes: an item or an entity (`kind` "item" or "entity"), its name, and its quality and
/// comparator when it has them. The "To" side has no comparator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapThing {
    pub kind: String,
    pub name: String,
    pub quality: Option<String>,
    pub comparator: Option<String>,
}

/// The side of an upgrade mapping: "From" (what is upgraded) or "To" (what it becomes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapSide {
    From,
    To,
}

/// A deconstruction planner's tile mode, in the order of the game's drop-down. The wire number is its position: 0
/// normal, 1 always, 2 never, 3 only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileMode {
    Normal,
    Always,
    Never,
    Only,
}

/// The sorted, duplicate-free numbers of `numbers` as ranges `[a, b, c, d, ...]` (both ends included, a single number
/// as `[n, n]`), which is how the bridge reads the numbers to take out.
pub fn ranges(numbers: &[u32]) -> Vec<u32> {
    let mut sorted = numbers.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut runs: Vec<[u32; 2]> = Vec::new();
    for n in sorted {
        match runs.last_mut() {
            Some(run) if run[1] + 1 == n => run[1] = n,
            _ => runs.push([n, n]),
        }
    }
    runs.iter().flatten().copied().collect()
}

/// How much an equipment command moves. A put takes one piece, the slot's stack, half of it, all of its item in the
/// inventory or half of those; a take takes one piece, every piece of its name, or half of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    One,
    Stack,
    HalfStack,
    All,
    Half,
}

impl Amount {
    /// The bridge's `m` for a put: 1 one, 2 the stack, 3 half of it, 4 all of the item, 5 half of those.
    pub fn put_code(self) -> u32 {
        match self {
            Amount::One => 1,
            Amount::Stack => 2,
            Amount::HalfStack => 3,
            Amount::All => 4,
            Amount::Half => 5,
        }
    }

    /// The bridge's `m` for a take: 1 one, 2 every piece of its name, 3 half of them. The stack amounts are no take.
    pub fn take_code(self) -> u32 {
        match self {
            Amount::All => 2,
            Amount::Half => 3,
            _ => 1,
        }
    }
}

/// What a flush button empties: the entity's own fluid, its pipeline, or the whole fluid system (of one fluid when
/// the system's row was pressed, else all of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flush {
    This,
    Pipeline,
    System(Option<String>),
}

/// An inventory the window shows: a character's main inventory or trash slots, or an open screen's slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Main,
    Trash,
    /// The open machine screen's chest (`gui`'s `chest` role).
    Chest,
    /// A machine's ingredient slots (`input`), its product slots (`output`), its fuel (`fuel`), its burnt results
    /// (`burnt`), its module slots (`modules`), an ammo turret's ammo (`turret_ammo`), a car's gun ammo (`car_ammo`)
    /// and its trunk (`trunk`). These are for the wire only: the client's slot lists treat them as empty (see the
    /// machine window's joined list).
    Input,
    Output,
    Fuel,
    Burnt,
    Modules,
    /// An ammo turret's ammo (`turret_ammo`).
    TurretAmmo,
    /// A car's or tank's gun ammo (`car_ammo`) and its trunk (`trunk`).
    CarAmmo,
    Trunk,
    /// A car's or spidertron's logistic trash slots (`vtrash`). Unlike `Trash`, these are the vehicle's, not the
    /// character's.
    VehicleTrash,
}

impl Role {
    /// The role's name in the protocol (`from`, `to`).
    pub fn name(self) -> &'static str {
        match self {
            Role::Main => "main",
            Role::Trash => "trash",
            Role::Chest => "chest",
            Role::Input => "input",
            Role::Output => "output",
            Role::Fuel => "fuel",
            Role::Burnt => "burnt",
            Role::Modules => "modules",
            Role::TurretAmmo => "turret_ammo",
            Role::CarAmmo => "car_ammo",
            Role::Trunk => "trunk",
            Role::VehicleTrash => "vtrash",
        }
    }
}

/// What a Shift or Ctrl click on a slot does (`xfer`'s `k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    /// Shift + left: the whole stack.
    Stack,
    /// Shift + right: the smaller half, at least 1.
    Half,
    /// Ctrl + left: every stack of that item.
    All,
    /// Ctrl + right: the smaller half of each of its stacks.
    AllHalf,
}

impl TransferKind {
    /// The kind's name in the protocol (`k`).
    pub fn name(self) -> &'static str {
        match self {
            TransferKind::Stack => "stack",
            TransferKind::Half => "half",
            TransferKind::All => "all",
            TransferKind::AllHalf => "allhalf",
        }
    }
}

/// What a `shoot` command aims at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShootMode {
    /// The enemies near the character (Space): the game picks the target.
    Enemies,
    /// The aim point (the shoot-selected control).
    Aim,
}

pub struct Connection {
    events: Receiver<NetEvent>,
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
    pub local_port: u16,
}

impl Connection {
    /// Binds the first free client port and starts the network thread. With `binary`, asks the
    /// bridge for binary frames (cheaper for the game to write) instead of JSON text. With `rs`, says in
    /// `hello` that this client has a Respawn button (see `Session::hello`).
    pub fn start(bridge_port: u16, binary: bool, rs: bool) -> Result<Self> {
        let socket = CLIENT_PORTS
            .clone()
            .find_map(|p| UdpSocket::bind((Ipv4Addr::LOCALHOST, p)).ok())
            .with_context(|| format!("all client ports {CLIENT_PORTS:?} are taken"))?;
        let local_port = socket.local_addr()?.port();
        socket.set_read_timeout(Some(Duration::from_millis(10)))?;
        let bridge = SocketAddr::from((Ipv4Addr::LOCALHOST, bridge_port));
        let (event_tx, events) = mpsc::channel();
        let (commands, command_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("net".into())
            .spawn(move || Session::new(socket, bridge, binary, rs, event_tx, command_rx).run())?;
        Ok(Self { events, commands, thread: Some(thread), local_port })
    }

    /// Everything received since the last call, in order.
    pub fn poll(&self) -> Vec<NetEvent> {
        let mut out = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(e) => out.push(e),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return out,
            }
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Dropping the command sender ends the thread, which says `bye`.
        let (dead, _) = mpsc::channel();
        self.commands = dead;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Session {
    socket: UdpSocket,
    bridge: SocketAddr,
    events: Sender<NetEvent>,
    commands: Receiver<Command>,
    sid: String,
    /// Ask for binary frames (`bin` in hello) rather than JSON text.
    binary: bool,
    /// Says in hello (`rs`: 1) that this client has a Respawn button, so the bridge leaves a dead character's
    /// respawn to it.
    rs: bool,
    welcomed: bool,
    last_hello: Option<Instant>,
    last_datagram: Instant,
    /// The next reliable sequence number to deliver.
    expected_r: u64,
    /// Reliable messages that arrived ahead of a gap, by `r`.
    held: BTreeMap<u64, Envelope>,
    gap_since: Option<Instant>,
    last_resync: Option<Instant>,
    /// Resent after every `welcome`: a new session starts with no subscriptions.
    last_sub: Option<Value>,
    last_focus: Option<Value>,
    /// The `altc` that turned Alt mode on, sent again after each welcome (the bridge turns it off then).
    last_alt: Option<Value>,
}

impl Session {
    fn new(
        socket: UdpSocket,
        bridge: SocketAddr,
        binary: bool,
        rs: bool,
        events: Sender<NetEvent>,
        commands: Receiver<Command>,
    ) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        Self {
            socket,
            bridge,
            events,
            commands,
            binary,
            rs,
            sid: format!("unleashed-{}-{:x}", std::process::id(), nanos),
            welcomed: false,
            last_hello: None,
            last_datagram: Instant::now(),
            expected_r: 0,
            held: BTreeMap::new(),
            gap_since: None,
            last_resync: None,
            last_sub: None,
            last_focus: None,
            last_alt: None,
        }
    }

    fn run(mut self) {
        let mut buf = vec![0u8; 65_536];
        loop {
            let now = Instant::now();
            if self.last_hello.is_none_or(|t| now - t >= HELLO_EVERY) {
                self.send(&self.hello());
                self.last_hello = Some(now);
            }
            loop {
                match self.commands.try_recv() {
                    Ok(c) => self.command(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.send(&json!({"t": "bye"}));
                        return;
                    }
                }
            }
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) if from == self.bridge => {
                    self.last_datagram = Instant::now();
                    if let Err(e) = self.datagram(&buf[..n]) {
                        log::warn!("bad datagram: {e:#}");
                    }
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => log::warn!("receive failed: {e}"),
            }
            self.check_gap();
            if self.welcomed && self.last_datagram.elapsed() > SILENCE_LIMIT {
                log::warn!("the bridge went quiet; waiting for it");
                self.welcomed = false;
                self.held.clear();
                self.gap_since = None;
                if self.events.send(NetEvent::Lost).is_err() {
                    return;
                }
            }
        }
    }

    fn hello(&self) -> Value {
        let mut m = json!({"t": "hello", "v": PROTOCOL_VERSION, "sid": self.sid, "w": self.welcomed as u8, "b": 1});
        if self.binary {
            m["bin"] = json!(binary::WIRE_VERSION);
        }
        if self.rs {
            m["rs"] = json!(1);
        }
        hello_fields(&mut m);
        m
    }

    fn send(&self, msg: &Value) {
        if let Err(e) = self.socket.send_to(msg.to_string().as_bytes(), self.bridge) {
            log::debug!("send failed: {e}");
        }
    }

    fn command(&mut self, c: Command) {
        let msgs = match c {
            Command::Subscribe { centre: (cx, cy), radius } => {
                let r = radius as i32;
                let rows: Vec<Value> = (cy - r..=cy + r).map(|row| json!([row, cx - r, 2 * r + 1])).collect();
                let m = json!({"t": "sub", "o": [cx, cy], "r": radius, "w": rows});
                self.last_sub = Some(m.clone());
                vec![m]
            }
            Command::Focus { x, y, radius } => {
                let m = json!({"t": "focus", "x": (x * FIXED_ONE).round() as i64, "y": (y * FIXED_ONE).round() as i64, "r": radius.round() as i64});
                self.last_focus = Some(m.clone());
                vec![m]
            }
            Command::Reread { keys } => keys.chunks(REREAD_BATCH).map(|l| json!({"t": "bre", "l": l})).collect(),
            Command::HintAsks { sides } => hint_ask_messages(&sides),
            Command::AltContents { on, g } => {
                let m = json!({"t": "altc", "on": u8::from(on), "g": g});
                self.last_alt = on.then(|| m.clone());
                vec![m]
            }
            c @ (Command::Walk { .. }
            | Command::Mine { .. }
            | Command::MineStop
            | Command::Pickup
            | Command::PickupStop
            | Command::Rotate { .. }
            | Command::Flip { .. }
            | Command::Build { .. }
            | Command::PoleWires { .. }
            | Command::Map { .. }
            | Command::Fast { .. }
            | Command::Drop { .. }
            | Command::Throw { .. }
            | Command::PasteSettings { .. }
            | Command::LayFloor { .. }
            | Command::MineFloor { .. }
            | Command::Repair { .. }
            | Command::Undo { .. }
            | Command::Redo { .. }
            | Command::Shoot { .. }
            | Command::Gun { .. }
            | Command::Respawn
            | Command::QuickbarSet { .. }
            | Command::QuickbarPage { .. }
            | Command::Move { .. }
            | Command::Transfer { .. }
            | Command::Open { .. }
            | Command::CloseScreen
            | Command::SetBar { .. }
            | Command::InventoryFilter { .. }
            | Command::Craft { .. }
            | Command::CancelCraft { .. }
            | Command::SetRecipe { .. }
            | Command::SetInserter { .. }
            | Command::SetSplitter { .. }
            | Command::SetTargets { .. }
            | Command::SetPump { .. }
            | Command::SetRequest { .. }
            | Command::SwapRequests { .. }
            | Command::SetSection { .. }
            | Command::SetLogistics { .. }
            | Command::DeleteGroup { .. }
            | Command::Flush { .. }
            | Command::EquipPut { .. }
            | Command::EquipTake { .. }
            | Command::EquipToggle { .. }
            | Command::EquipSwitch { .. }
            | Command::BookNew { .. }
            | Command::Copy { .. }
            | Command::Paste { .. }
            | Command::Decon { .. }
            | Command::BlueprintLook { .. }
            | Command::BlueprintPut { .. }
            | Command::BlueprintNew { .. }
            | Command::BlueprintPlace { .. }
            | Command::Upgrade { .. }
            | Command::BlueprintOpen { .. }
            | Command::BlueprintSave { .. }
            | Command::BlueprintDelete { .. }
            | Command::PlannerOpen { .. }
            | Command::PlannerCopy { .. }
            | Command::PlannerSet { .. }
            | Command::BookOpen { .. }
            | Command::BookLabel { .. }
            | Command::BookPage { .. }
            | Command::BookTake { .. }
            | Command::BookPut { .. }
            | Command::BlueprintInto { .. }
            | Command::StringGet { .. }
            | Command::StringImport { .. }) => command_json(&c),
        };
        if self.welcomed {
            for m in &msgs {
                self.send(m);
            }
        }
    }

    fn datagram(&mut self, data: &[u8]) -> Result<()> {
        if data.first() == Some(&binary::WIRE_MAGIC) {
            for v in binary::decode_datagram(data)? {
                match parse_value(v) {
                    Ok(env) => self.message(env),
                    Err(e) => log::warn!("skipped a message: {e:#}"),
                }
            }
            return Ok(());
        }
        let text = std::str::from_utf8(data).context("not UTF-8")?;
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            match parse_line(line) {
                Ok(env) => self.message(env),
                Err(e) => log::warn!("skipped a message: {e:#}"),
            }
        }
        Ok(())
    }

    fn message(&mut self, env: Envelope) {
        if let ServerMsg::Welcome(w) = &env.msg {
            // A (new) session: reliable numbering restarts at the welcome's own `r`.
            log::info!(
                "welcome: protocol {}, bridge {}, surface {}, {}",
                w.v,
                w.r#mod,
                w.surface,
                w.bin.map_or("JSON text".to_string(), |v| format!("binary frames (wire {v})"))
            );
            self.welcomed = true;
            self.held.clear();
            self.gap_since = None;
            self.expected_r = env.r.map_or(1, |r| r + 1);
            self.deliver(env);
            for m in [self.last_sub.clone(), self.last_focus.clone(), self.last_alt.clone()].into_iter().flatten() {
                self.send(&m);
            }
            return;
        }
        let Some(r) = env.r else {
            self.deliver(env);
            return;
        };
        if !self.welcomed || r < self.expected_r {
            return; // before the session, or a duplicate
        }
        if r > self.expected_r {
            self.held.insert(r, env);
            if self.gap_since.is_none() {
                self.gap_since = Some(Instant::now());
                self.nack();
            }
            return;
        }
        self.deliver(env);
        self.expected_r += 1;
        while let Some(next) = self.held.remove(&self.expected_r) {
            self.deliver(next);
            self.expected_r += 1;
        }
        self.gap_since = None;
        if !self.held.is_empty() {
            self.gap_since = Some(Instant::now());
            self.nack();
        }
    }

    /// Asks for the missing reliable messages before the first held one (at most 64).
    fn nack(&self) {
        let Some((&first_held, _)) = self.held.first_key_value() else { return };
        let missing: Vec<u64> = (self.expected_r..first_held).take(64).collect();
        log::debug!("nack {missing:?}");
        self.send(&json!({"t": "nack", "r": missing}));
    }

    fn check_gap(&mut self) {
        let Some(since) = self.gap_since else { return };
        if since.elapsed() < NACK_TIMEOUT || self.last_resync.is_some_and(|t| t.elapsed() < RESYNC_EVERY) {
            return;
        }
        log::warn!("reliable message {} still missing; asking for a full resync", self.expected_r);
        self.send(&json!({"t": "resync", "full": 1}));
        self.last_resync = Some(Instant::now());
        self.gap_since = None;
    }

    fn deliver(&self, env: Envelope) {
        let _ = self.events.send(NetEvent::Message(env));
    }
}

/// The `bsx` messages for these splitter sides: `s` holds each side's unit and side, flat, and a
/// message has at most `HINT_ASK_BATCH` sides.
fn hint_ask_messages(sides: &[(u64, u8)]) -> Vec<Value> {
    sides
        .chunks(HINT_ASK_BATCH)
        .map(|chunk| {
            let s: Vec<u64> = chunk.iter().flat_map(|&(unit, side)| [unit, u64::from(side)]).collect();
            json!({"t": "bsx", "s": s})
        })
        .collect()
}

/// The message for each of the play commands (`walk`, `mine`, `mine_stop`, `pickup`,
/// `pickup_stop`, `rotate`, `build`, `pole_wires`, `fast`, `drop`, `paste_settings`, `repair`). Any other
/// command gives no message here (see `Session::command`).
/// Adds the quality `q` to a command when it isn't normal (normal is left out, as the bridge takes it as normal).
fn with_quality(m: &mut Value, quality: Option<&str>) {
    if let Some(q) = quality.filter(|q| !is_normal_quality(q)) {
        m["q"] = json!(q);
    }
}

/// Names the quality `q` of what the command uses, "normal" too: without it the bridge goes by the main slot the
/// command names, which may hold another stack by the time it arrives.
fn name_quality(m: &mut Value, quality: Option<&str>) {
    m["q"] = json!(quality.unwrap_or("normal"));
}

/// An area's corners in 1/256 tile. Where rounding leaves no width or height, the far corner moves by 1/256, so the
/// bridge always gets an area with some size.
fn fixed_area(area: [f64; 4]) -> [i64; 4] {
    let mut r = area.map(|v| (v * FIXED_ONE).round() as i64);
    if r[2] <= r[0] {
        r[2] = r[0] + 1;
    }
    if r[3] <= r[1] {
        r[3] = r[1] + 1;
    }
    r
}

/// The icons as the wire has them, `[index, type, name, quality?]` each, the quality left out when it is normal. Used
/// by `bp_save` and by a planner's label.
fn icon_rows(icons: &[BlueprintIcon]) -> Vec<Value> {
    icons
        .iter()
        .map(|icon| {
            let mut row = vec![json!(icon.index), json!(icon.kind), json!(icon.name)];
            if !is_normal_quality(&icon.quality) {
                row.push(json!(icon.quality));
            }
            json!(row)
        })
        .collect()
}

/// The `pl_set` message for one planner change: `set` names the kind, `n` the filter or mapping's place, and the
/// rest are the change's fields. Empty names and descriptions are left out, and so is a missing quality or comparator.
fn planner_set_json(q: u32, slot: i32, change: &PlannerChange) -> Value {
    let mut m = json!({"t": "pl_set", "q": q, "i": slot});
    match change {
        PlannerChange::Label { name, text, icons } => {
            m["set"] = json!("label");
            if !name.is_empty() {
                m["name"] = json!(name);
            }
            if !text.is_empty() {
                m["text"] = json!(text);
            }
            m["ic"] = json!(icon_rows(icons));
        }
        PlannerChange::TreesOnly(on) => {
            m["set"] = json!("trees");
            m["v"] = json!(u8::from(*on));
        }
        PlannerChange::EntityBlacklist(on) => {
            m["set"] = json!("em");
            m["v"] = json!(u8::from(*on));
        }
        PlannerChange::TileBlacklist(on) => {
            m["set"] = json!("tm");
            m["v"] = json!(u8::from(*on));
        }
        PlannerChange::TileMode(mode) => {
            m["set"] = json!("ts");
            m["v"] = json!(*mode as u8);
        }
        PlannerChange::EntityFilter { index, filter } => {
            m["set"] = json!("ef");
            m["n"] = json!(index);
            if let Some(filter) = filter {
                m["name"] = json!(filter.name);
                if let Some((quality, comparator)) = &filter.spec {
                    m["quality"] = json!(quality);
                    m["cmp"] = json!(comparator);
                }
            }
        }
        PlannerChange::TileFilter { index, name } => {
            m["set"] = json!("tf");
            m["n"] = json!(index);
            if let Some(name) = name {
                m["name"] = json!(name);
            }
        }
        PlannerChange::Mapping { index, side, thing } => {
            m["set"] = json!("map");
            m["n"] = json!(index);
            m["side"] = json!(match side {
                MapSide::From => "from",
                MapSide::To => "to",
            });
            if let Some(thing) = thing {
                m["type"] = json!(thing.kind);
                m["name"] = json!(thing.name);
                if let Some(quality) = &thing.quality {
                    m["quality"] = json!(quality);
                }
                if let Some(comparator) = &thing.comparator {
                    m["cmp"] = json!(comparator);
                }
            }
        }
    }
    m
}

/// The `bp_save` message for the window's `state`. The name and description are left out when empty, a normal icon's
/// quality too, and the grid's `abs` and `pos` only when they are set. `copy` sends `to` -1 (the copy button).
fn blueprint_save_json(q: u32, slot: i32, copy: bool, state: &BlueprintState) -> Value {
    let mut m = json!({"t": "bp_save", "q": q, "i": slot});
    if copy {
        m["to"] = json!(-1);
    }
    if !state.name.is_empty() {
        m["name"] = json!(state.name);
    }
    if !state.text.is_empty() {
        m["text"] = json!(state.text);
    }
    m["ic"] = json!(icon_rows(&state.icons));
    if let Some(grid) = &state.grid {
        m["snap"] = json!(grid.size);
        if grid.absolute {
            m["abs"] = json!(1);
        }
        if let Some(pos) = grid.position {
            m["pos"] = json!(pos);
        }
    }
    let removed = ranges(&state.removed);
    if !removed.is_empty() {
        m["re"] = json!(removed);
    }
    let removed_tiles = ranges(&state.removed_tiles);
    if !removed_tiles.is_empty() {
        m["rt"] = json!(removed_tiles);
    }
    if state.shift != [0, 0] {
        m["mv"] = json!(state.shift);
    }
    m
}

/// The most bytes of a string that go in one `bp_set` part (the bridge refuses longer parts).
const STRING_PART: usize = 8000;

/// A string import (`bp_set` with `keep`, into the library stack): one message for each part of at most
/// [`STRING_PART`] bytes, numbered from 1 and all with the request's `id`. A part ends on a character boundary.
fn string_import(q: u32, text: &str) -> Vec<Value> {
    let mut parts = Vec::new();
    let mut from = 0;
    loop {
        let mut to = (from + STRING_PART).min(text.len());
        while !text.is_char_boundary(to) {
            to -= 1;
        }
        parts.push(&text[from..to]);
        from = to;
        if from == text.len() {
            break;
        }
    }
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(k, d)| json!({"t": "bp_set", "q": q, "i": -1, "keep": 1, "id": q, "part": k + 1, "parts": n, "d": d}))
        .collect()
}

/// Adds a page's path (`pt`) to a command, when it names one: an empty path is not sent.
fn with_path(mut m: Value, path: &[u32]) -> Value {
    if !path.is_empty() {
        m["pt"] = json!(path);
    }
    m
}

fn command_json(c: &Command) -> Vec<Value> {
    let target = |t: &Target| json!({"u": t.unit, "p": t.proto, "x": t.x, "y": t.y});
    let fixed = |v: f64| (v * FIXED_ONE).round() as i64;
    let m = match c {
        Command::Walk { dir } => json!({"t": "walk", "d": dir.map_or(-1, i64::from)}),
        Command::Mine { target: Some(t), offset, press } => {
            let mut m = json!({"t": "mine"});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m["ox"] = json!(fixed(offset[0]));
            m["oy"] = json!(fixed(offset[1]));
            with_press(&mut m, *press);
            m
        }
        Command::Mine { target: None, offset, press } => {
            let mut m = json!({"t": "mine", "n": 1, "ox": fixed(offset[0]), "oy": fixed(offset[1])});
            with_press(&mut m, *press);
            m
        }
        Command::MineStop => json!({"t": "mine_stop"}),
        Command::Pickup => json!({"t": "pickup"}),
        Command::PickupStop => json!({"t": "pickup_stop"}),
        Command::Rotate { target: t, reverse } => {
            let mut m = json!({"t": "rotate"});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m["rev"] = json!(u8::from(*reverse));
            m
        }
        Command::Flip { target: t, vertical } => {
            let mut m = json!({"t": "flip"});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m["v"] = json!(u8::from(*vertical));
            m
        }
        Command::Build {
            item,
            quality,
            x,
            y,
            dir,
            ghost,
            super_forced,
            mirror,
            slot,
            replace_exit,
            exit,
            take_belt,
            press,
        } => {
            let mut m = json!({"t": "build", "item": item, "x": x, "y": y, "d": dir});
            with_press(&mut m, *press);
            name_quality(&mut m, quality.as_deref());
            if *ghost {
                m["ghost"] = json!(1);
            }
            if *super_forced {
                m["sf"] = json!(1);
            }
            if *mirror {
                m["m"] = json!(1);
            }
            if let Some(slot) = slot {
                m["hs"] = json!(slot);
            }
            if let Some((rx, ry)) = replace_exit {
                m["rx"] = json!(rx);
                m["ry"] = json!(ry);
            }
            if let Some(e) = exit {
                m["ex"] = json!(u8::from(*e));
            }
            if *take_belt {
                m["tb"] = json!(1);
            }
            m
        }
        Command::PoleWires { item, quality, x, y, id } => {
            let mut m = json!({"t": "pole_wires", "item": item, "x": x, "y": y, "i": id});
            with_quality(&mut m, quality.as_deref());
            m
        }
        Command::Fast { target: t, half, held } => {
            let mut m = json!({"t": "fast"});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m["half"] = json!(u8::from(*half));
            if let Some(h) = held {
                m["item"] = json!(h.item);
                with_quality(&mut m, h.quality.as_deref());
                m["hs"] = json!(h.slot);
                m["g"] = json!(h.drag);
                if let Some(n) = h.count {
                    m["n"] = json!(n);
                }
            }
            m
        }
        Command::Drop { item, quality, x, y, slot } => {
            let mut m = json!({"t": "drop", "item": item, "x": x, "y": y});
            name_quality(&mut m, quality.as_deref());
            if let Some(slot) = slot {
                m["hs"] = json!(slot);
            }
            m
        }
        Command::Throw { item, x, y, slot } => {
            let mut m = json!({"t": "throw", "item": item, "x": fixed(*x), "y": fixed(*y)});
            if let Some(slot) = slot {
                m["hs"] = json!(slot);
            }
            m
        }
        Command::PasteSettings { source, target: t } => {
            let mut m = json!({"t": "paste_settings", "f": [source.unit, source.proto, source.x, source.y]});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m
        }
        Command::Repair { target: Some(t), item, quality, slot } => {
            let mut m = json!({"t": "repair", "item": item});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            with_quality(&mut m, quality.as_deref());
            if let Some(slot) = slot {
                m["hs"] = json!(slot);
            }
            m
        }
        Command::Repair { target: None, .. } => json!({"t": "repair"}),
        Command::Map { cx1, cy1, cx2, cy2, have, layers, tags } => {
            let mut m = json!({"t": "map", "cx1": cx1, "cy1": cy1, "cx2": cx2, "cy2": cy2, "res": 1});
            if !have.is_empty() {
                m["h"] = json!(have.iter().map(|&(cx, cy, stamp)| json!([cx, cy, stamp])).collect::<Vec<_>>());
            }
            if !layers.is_empty() {
                m["lay"] = json!(layers);
            }
            if *tags {
                m["tags"] = json!(1);
            }
            m
        }
        Command::Undo { id } => json!({"t": "undo", "h": id}),
        Command::Redo { id } => json!({"t": "redo", "h": id}),
        Command::LayFloor { item, x, y, n, turned, slot } => {
            let mut m = json!({"t": "tile", "item": item, "x": x, "y": y, "n": n});
            if *turned {
                m["r"] = json!(1);
            }
            if let Some(slot) = slot {
                m["hs"] = json!(slot);
            }
            m
        }
        Command::MineFloor { x, y, n } => json!({"t": "tile_mine", "x": x, "y": y, "n": n}),
        Command::Copy { area, cut } => {
            let [x1, y1, x2, y2] = fixed_area(*area);
            json!({"t": "copy", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "cut": u8::from(*cut), "bp": 0})
        }
        Command::Paste { at, dir, mirror, mode } => {
            let mut m = json!({"t": "paste", "x": fixed(at[0]), "y": fixed(at[1]), "d": dir, "bm": mode});
            if *mirror {
                m["m"] = json!(1);
            }
            m
        }
        Command::Decon { area, cancel, slot } => {
            let [x1, y1, x2, y2] = fixed_area(*area);
            json!({"t": "decon", "i": slot, "x1": x1, "y1": y1, "x2": x2, "y2": y2, "cancel": u8::from(*cancel)})
        }
        Command::BlueprintLook { slot } => json!({"t": "bp_look", "i": slot}),
        Command::BlueprintPut { to, record } => {
            let mut m = json!({"t": "bp_put"});
            if let Some(to) = to {
                m["to"] = json!(to);
            }
            if *record {
                m["rec"] = json!(1);
            }
            m
        }
        Command::BlueprintNew { area, keep } => {
            let [x1, y1, x2, y2] = fixed_area(*area);
            let mut m =
                json!({"t": "copy", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "cut": 0, "bp": 1, "to": -1, "new": 1});
            if *keep {
                m["keep"] = json!(1);
            }
            m
        }
        Command::BlueprintPlace { slot, at, dir, mirror, mode } => {
            let mut m =
                json!({"t": "blueprint", "i": slot, "x": fixed(at[0]), "y": fixed(at[1]), "d": dir, "bm": mode});
            if *mirror {
                m["m"] = json!(1);
            }
            m
        }
        Command::Upgrade { slot, area, cancel, down } => {
            let [x1, y1, x2, y2] = fixed_area(*area);
            let mut m =
                json!({"t": "upgrade", "i": slot, "x1": x1, "y1": y1, "x2": x2, "y2": y2, "cancel": u8::from(*cancel)});
            if *down {
                m["down"] = json!(1);
            }
            m
        }
        Command::BlueprintOpen { q, slot, path } => with_path(json!({"t": "bp_open", "q": q, "i": slot}), path),
        Command::BlueprintSave { q, slot, path, copy, state } => {
            with_path(blueprint_save_json(*q, *slot, *copy, state), path)
        }
        Command::BlueprintDelete { slot, path } => with_path(json!({"t": "bp_del", "i": slot}), path),
        Command::PlannerOpen { q, slot, path } => with_path(json!({"t": "pl_open", "q": q, "i": slot}), path),
        Command::PlannerCopy { q, slot, path } => with_path(json!({"t": "pl_copy", "q": q, "i": slot}), path),
        Command::PlannerSet { q, slot, path, change } => with_path(planner_set_json(*q, *slot, change), path),
        Command::BookOpen { q, slot, path } => with_path(json!({"t": "bk_open", "q": q, "i": slot}), path),
        Command::BookLabel { q, slot, path, name, text, icons } => {
            let mut m = json!({"t": "bk_label", "q": q, "i": slot});
            if !name.is_empty() {
                m["name"] = json!(name);
            }
            if !text.is_empty() {
                m["text"] = json!(text);
            }
            m["ic"] = json!(icon_rows(icons));
            with_path(m, path)
        }
        Command::BookPage { q, slot, path, step } => {
            let mut m = json!({"t": "bk_page", "i": slot, "d": step});
            if let Some(q) = q {
                m["q"] = json!(q);
            }
            with_path(m, path)
        }
        Command::BookTake { q, slot, path, how } => {
            let k = match how {
                BookTake::Hand => 0,
                BookTake::One => 1,
                BookTake::All => 2,
            };
            with_path(json!({"t": "bk_take", "q": q, "i": slot, "k": k}), path)
        }
        Command::BookPut { q, slot, path, place, from } => {
            with_path(json!({"t": "bk_put", "q": q, "i": slot, "n": place, "s": from}), path)
        }
        Command::BlueprintInto { slot, area } => {
            let [x1, y1, x2, y2] = fixed_area(*area);
            json!({"t": "copy", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "cut": 0, "bp": 1, "to": slot})
        }
        Command::StringGet { q, slot, path } => with_path(json!({"t": "bp_get", "q": q, "i": slot}), path),
        Command::StringImport { q, text } => return string_import(*q, text),
        Command::Shoot { mode, x, y } => {
            let m = match mode {
                Some(ShootMode::Enemies) => 0,
                Some(ShootMode::Aim) => 1,
                None => -1,
            };
            json!({"t": "shoot", "m": m, "x": fixed(*x), "y": fixed(*y)})
        }
        Command::Gun { slot } => json!({"t": "gun", "i": slot}),
        Command::Respawn => json!({"t": "respawn"}),
        Command::QuickbarSet { slot, item, quality } => {
            let mut m = json!({"t": "qb_set", "i": slot, "item": item});
            with_quality(&mut m, quality.as_deref());
            m
        }
        Command::QuickbarPage { row, page } => json!({"t": "qb_page", "r": row, "p": page}),
        Command::Move { from, fi, to, ti, n, unit } => {
            let mut m = json!({"t": "move", "from": from.name(), "fi": fi, "to": to.name(), "ti": ti});
            if *n > 0 {
                m["n"] = json!(n);
            }
            if let Some(unit) = unit {
                m["u"] = json!(unit);
            }
            m
        }
        Command::Transfer { from, fi, kind, unit } => {
            let mut m = json!({"t": "xfer", "from": from.name(), "fi": fi, "k": kind.name()});
            if let Some(unit) = unit {
                m["u"] = json!(unit);
            }
            m
        }
        Command::Open { target: t } => {
            let mut m = json!({"t": "open"});
            m.as_object_mut().unwrap().extend(target(t).as_object().unwrap().clone());
            m
        }
        Command::CloseScreen => json!({"t": "close"}),
        Command::SetBar { unit, n } => json!({"t": "set_bar", "u": unit, "n": n}),
        Command::InventoryFilter { slot, item, quality } => {
            let mut m = json!({"t": "inv_filter", "i": slot, "item": item});
            with_quality(&mut m, quality.as_deref());
            m
        }
        Command::Craft { recipe, n } => json!({"t": "craft", "recipe": recipe, "n": n}),
        Command::CancelCraft { i, n } => json!({"t": "cancel_craft", "i": i, "n": n}),
        Command::SetRecipe { unit, recipe } => {
            json!({"t": "set_recipe", "u": unit, "recipe": recipe.clone().unwrap_or_default()})
        }
        Command::SetInserter { unit, filters, blacklist, use_filters, size } => {
            let mut m = json!({"t": "set_inserter", "u": unit});
            if let Some(filters) = filters {
                m["f"] = json!(filters.iter().map(Filter::wire).collect::<Vec<_>>());
            }
            if let Some(blacklist) = blacklist {
                m["m"] = json!(if *blacklist { "blacklist" } else { "whitelist" });
            }
            if let Some(use_filters) = use_filters {
                m["use"] = json!(u8::from(*use_filters));
            }
            if let Some(size) = size {
                m["st"] = json!(size);
            }
            m
        }
        Command::SetSplitter { unit, input, output, filter } => {
            let mut m = json!({"t": "set_splitter", "u": unit});
            if let Some(input) = input {
                m["i"] = json!(input.name());
            }
            if let Some(output) = output {
                m["o"] = json!(output.name());
            }
            if let Some(filter) = filter {
                m["f"] = filter.wire();
            }
            m
        }
        Command::SetPump { unit, fluid } => json!({"t": "set_pump", "u": unit, "f": fluid}),
        Command::SetRequest { unit, section, slot, item, min, max, quality } => {
            let mut m = json!({"t": "set_request", "u": unit, "i": section, "s": slot});
            if let Some(item) = item {
                m["item"] = json!(item);
                m["min"] = json!(min);
                if let Some(max) = max {
                    m["max"] = json!(max);
                }
                if let Some((q, c)) = quality {
                    m["q"] = json!(q);
                    m["c"] = json!(c);
                }
            }
            m
        }
        Command::SwapRequests { unit, section, a, b } => {
            json!({"t": "swap_requests", "u": unit, "i": section, "a": a, "b": b})
        }
        Command::SetSection { unit, section, remove, group, active, multiplier } => {
            let mut m = json!({"t": "set_section", "u": unit, "i": section});
            if *remove {
                m["del"] = json!(1);
            }
            if let Some(group) = group {
                m["g"] = json!(group);
            }
            if let Some(active) = active {
                m["on"] = json!(u8::from(*active));
            }
            if let Some(multiplier) = multiplier {
                m["m"] = json!(multiplier);
            }
            m
        }
        Command::SetLogistics { unit, trash_unrequested, on } => {
            let mut m = json!({"t": "set_chest_logistics", "u": unit});
            if let Some(tu) = trash_unrequested {
                m["tu"] = json!(u8::from(*tu));
            }
            if let Some(on) = on {
                m["on"] = json!(u8::from(*on));
            }
            m
        }
        Command::DeleteGroup { unit, group } => json!({"t": "del_group", "u": unit, "g": group}),
        Command::Flush { unit, what } => {
            let (pipe, fluid) = match what {
                Flush::This => (0, None),
                Flush::Pipeline => (1, None),
                Flush::System(fluid) => (2, fluid.as_deref()),
            };
            let mut m = json!({"t": "flush", "u": unit, "pipe": pipe});
            if let Some(fluid) = fluid {
                m["f"] = json!(fluid);
            }
            m
        }
        Command::EquipPut { unit, slot, item, quality, at, how } => {
            let mut m = json!({"t": "eq_put", "kind": "veh", "u": unit, "fi": slot, "i": item, "m": how.put_code()});
            name_quality(&mut m, quality.as_deref());
            if let Some((x, y)) = at {
                m["x"] = json!(x);
                m["y"] = json!(y);
            }
            m
        }
        Command::EquipTake { unit, at, to, how } => {
            let mut m = json!({"t": "eq_take", "kind": "veh", "u": unit, "x": at.0, "y": at.1, "m": how.take_code()});
            if let Some(to) = to {
                m["ti"] = json!(to);
            }
            m
        }
        Command::EquipToggle { unit, on } => {
            json!({"t": "eq_toggle", "kind": "veh", "u": unit, "what": "logistics", "on": u8::from(*on)})
        }
        Command::EquipSwitch { movement, on } => {
            let what = if *movement { "movement" } else { "roboport" };
            json!({"t": "eq_toggle", "kind": "char", "what": what, "on": u8::from(*on)})
        }
        Command::BookNew { q, item } => json!({"t": "bk_new", "q": q, "item": item}),
        Command::SetTargets { unit, list, ignore } => {
            let mut m = json!({"t": "set_targets", "u": unit});
            if let Some(list) = list {
                m["l"] = json!(list);
            }
            if let Some(ignore) = ignore {
                m["ign"] = json!(u8::from(*ignore));
            }
            m
        }
        _ => return Vec::new(),
    };
    vec![m]
}

/// Sets the `a` of a build or mine command to its key press, when it has one (0 has none).
fn with_press(m: &mut Value, press: u32) {
    if press != 0 {
        m["a"] = json!(press);
    }
}

/// The streams this client asks for in `hello`: decoratives, the belt simulation, inserter events,
/// the items inserters have placed, the set-offs of their hands and Alt-mode's views.
fn hello_fields(m: &mut Value) {
    m["dc"] = json!(1);
    m["dd"] = json!(DECORATIVE_DISTANCE);
    m["bs"] = json!(1);
    m["ie"] = json!(1);
    m["ho"] = json!(1);
    m["so"] = json!(1);
    m["cv"] = json!(1);
    m["av"] = json!(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session that sends nothing, for its hello.
    fn session(rs: bool) -> Session {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bridge = SocketAddr::from((Ipv4Addr::LOCALHOST, 9));
        let (events, _) = mpsc::channel();
        let (_, commands) = mpsc::channel();
        Session::new(socket, bridge, false, rs, events, commands)
    }

    #[test]
    fn hello_says_rs_only_when_the_client_has_a_respawn_button() {
        assert_eq!(session(true).hello()["rs"], 1);
        assert!(session(false).hello().get("rs").is_none(), "left out when false");
    }

    #[test]
    fn hello_asks_for_the_new_streams() {
        let mut m = json!({"t": "hello"});
        hello_fields(&mut m);
        assert_eq!(m["dc"], 1);
        assert_eq!(m["dd"], 96);
        assert_eq!(m["bs"], 1);
        assert_eq!(m["ie"], 1);
        assert_eq!(m["ho"], 1);
        assert_eq!(m["so"], 1);
        assert_eq!(m["cv"], 1);
        assert_eq!(m["av"], 1);
    }

    #[test]
    fn alt_contents_command_is_kept_for_a_welcome_only_while_alt_mode_is_on() {
        let mut s = session(false);
        s.command(Command::AltContents { on: true, g: 2 });
        assert_eq!(s.last_alt, Some(json!({"t": "altc", "on": 1, "g": 2})));
        s.command(Command::AltContents { on: false, g: 2 });
        assert!(s.last_alt.is_none(), "an off is not sent again after a welcome");
    }

    #[test]
    fn hint_asks_go_in_batches_of_64_sides() {
        let sides: Vec<(u64, u8)> = (0..65).map(|unit| (unit, 1)).collect();
        let msgs = hint_ask_messages(&sides);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["t"], "bsx");
        let first = msgs[0]["s"].as_array().unwrap();
        assert_eq!(first.len(), 128);
        assert_eq!(first[0], 0);
        assert_eq!(first[1], 1);
        assert_eq!(first[126], 63);
        assert_eq!(msgs[1]["s"], json!([64, 1]));
    }

    #[test]
    fn walk_says_its_direction_or_stops() {
        assert_eq!(command_json(&Command::Walk { dir: Some(4) }), [json!({"t": "walk", "d": 4})]);
        assert_eq!(command_json(&Command::Walk { dir: None }), [json!({"t": "walk", "d": -1})]);
    }

    #[test]
    fn mine_without_a_target_names_nothing_and_gives_the_offset_in_fixed_point() {
        let c = Command::Mine { target: None, offset: [1.5, -0.25], press: 0 };
        assert_eq!(command_json(&c), [json!({"t": "mine", "n": 1, "ox": 384, "oy": -64})]);
    }

    #[test]
    fn mine_says_its_key_press_only_when_it_has_one() {
        let c = Command::Mine { target: None, offset: [0.0, 0.0], press: 4 };
        assert_eq!(command_json(&c)[0]["a"], 4);
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        let c = Command::Mine { target: Some(target), offset: [0.0, 1.0], press: 0 };
        assert!(command_json(&c)[0].get("a").is_none());
    }

    #[test]
    fn mine_with_a_target_names_its_identity() {
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        let c = Command::Mine { target: Some(target), offset: [0.0, 1.0], press: 0 };
        assert_eq!(command_json(&c), [json!({"t": "mine", "u": 7, "p": 3, "x": 256, "y": -128, "ox": 0, "oy": 256})]);
    }

    #[test]
    fn build_says_its_key_press_only_when_it_has_one() {
        let build = |press| Command::Build {
            item: "transport-belt".into(),
            quality: None,
            x: 0,
            y: 0,
            dir: 0,
            ghost: false,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: None,
            exit: None,
            take_belt: false,
            press,
        };
        assert_eq!(command_json(&build(3))[0]["a"], 3);
        assert!(command_json(&build(0))[0].get("a").is_none());
    }

    #[test]
    fn map_asks_for_chunks_with_the_stamps_held() {
        let ask = Command::Map {
            cx1: -2,
            cy1: 0,
            cx2: 3,
            cy2: 1,
            have: vec![(1, 0, 77)],
            layers: String::new(),
            tags: false,
        };
        assert_eq!(
            command_json(&ask),
            [json!({"t": "map", "cx1": -2, "cy1": 0, "cx2": 3, "cy2": 1, "res": 1, "h": [[1, 0, 77]]})]
        );
        let bare = Command::Map { cx1: 0, cy1: 0, cx2: 0, cy2: 0, have: vec![], layers: String::new(), tags: false };
        assert!(command_json(&bare)[0].get("h").is_none(), "h is left out when empty");
    }

    #[test]
    fn map_says_its_layers_and_asks_for_tags_when_wanted() {
        let asks = Command::Map { cx1: 0, cy1: 0, cx2: 0, cy2: 0, have: vec![], layers: "s".into(), tags: true };
        let m = &command_json(&asks)[0];
        assert_eq!(m["lay"], "s");
        assert_eq!(m["tags"], 1);
        let plain = Command::Map { cx1: 0, cy1: 0, cx2: 0, cy2: 0, have: vec![], layers: String::new(), tags: false };
        let m = &command_json(&plain)[0];
        assert!(m.get("lay").is_none(), "lay is left out when empty");
        assert!(m.get("tags").is_none(), "tags is left out when false");
    }

    #[test]
    fn undo_and_redo_say_which_action() {
        assert_eq!(command_json(&Command::Undo { id: 12 }), [json!({"t": "undo", "h": 12})]);
        assert_eq!(command_json(&Command::Redo { id: 12 }), [json!({"t": "redo", "h": 12})]);
    }

    #[test]
    fn copy_paste_and_decon_say_their_areas_and_modes() {
        let copy = Command::Copy { area: [1.0, 2.0, 3.5, 4.0], cut: true };
        assert_eq!(
            command_json(&copy),
            [json!({"t": "copy", "x1": 256, "y1": 512, "x2": 896, "y2": 1024, "cut": 1, "bp": 0})]
        );
        let paste = Command::Paste { at: [-0.5, 2.0], dir: 4, mirror: false, mode: 1 };
        assert_eq!(command_json(&paste), [json!({"t": "paste", "x": -128, "y": 512, "d": 4, "bm": 1})]);
        let flipped = Command::Paste { at: [0.0, 0.0], dir: 12, mirror: true, mode: 0 };
        assert_eq!(command_json(&flipped)[0]["m"], 1);
        let decon = Command::Decon { area: [0.0, 0.0, 1.0, 1.0], cancel: false, slot: 0 };
        assert_eq!(
            command_json(&decon),
            [json!({"t": "decon", "i": 0, "x1": 0, "y1": 0, "x2": 256, "y2": 256, "cancel": 0})]
        );
    }

    #[test]
    fn decon_says_the_planners_slot() {
        let from_slot = Command::Decon { area: [0.0, 0.0, 1.0, 1.0], cancel: true, slot: 4 };
        assert_eq!(command_json(&from_slot)[0]["i"], 4);
        let library = Command::Decon { area: [0.0, 0.0, 1.0, 1.0], cancel: false, slot: -1 };
        assert_eq!(command_json(&library)[0]["i"], -1);
    }

    #[test]
    fn the_blueprint_commands_say_their_slots_and_areas() {
        assert_eq!(command_json(&Command::BlueprintLook { slot: 3 }), [json!({"t": "bp_look", "i": 3})]);
        assert_eq!(command_json(&Command::BlueprintLook { slot: -1 }), [json!({"t": "bp_look", "i": -1})]);
        assert_eq!(command_json(&Command::BlueprintPut { to: None, record: false }), [json!({"t": "bp_put"})]);
        let new = Command::BlueprintNew { area: [1.0, 2.0, 3.0, 4.0], keep: false };
        assert_eq!(
            command_json(&new),
            [json!({"t": "copy", "x1": 256, "y1": 512, "x2": 768, "y2": 1024, "cut": 0, "bp": 1, "to": -1, "new": 1})]
        );
        let kept = Command::BlueprintNew { area: [1.0, 2.0, 3.0, 4.0], keep: true };
        assert_eq!(command_json(&kept)[0]["keep"], 1, "keep says the copy is kept");
        assert!(command_json(&new)[0].get("keep").is_none(), "without keep, no keep field");
    }

    #[test]
    fn a_blueprint_place_says_its_slot_place_turn_flip_and_mode() {
        let place = Command::BlueprintPlace { slot: 2, at: [-0.5, 2.0], dir: 4, mirror: false, mode: 1 };
        assert_eq!(command_json(&place), [json!({"t": "blueprint", "i": 2, "x": -128, "y": 512, "d": 4, "bm": 1})]);
        let flipped = Command::BlueprintPlace { slot: -1, at: [0.0, 0.0], dir: 12, mirror: true, mode: 0 };
        assert_eq!(command_json(&flipped)[0]["m"], 1);
        assert_eq!(command_json(&flipped)[0]["i"], -1);
        assert!(command_json(&place)[0].get("m").is_none(), "unflipped, no m");
    }

    #[test]
    fn an_upgrade_says_its_planner_area_cancel_and_downgrade_only_when_set() {
        let plain = Command::Upgrade { slot: 0, area: [0.0, 0.0, 1.0, 1.0], cancel: false, down: false };
        assert_eq!(
            command_json(&plain),
            [json!({"t": "upgrade", "i": 0, "x1": 0, "y1": 0, "x2": 256, "y2": 256, "cancel": 0})]
        );
        let cancel = Command::Upgrade { slot: 5, area: [0.0, 0.0, 1.0, 1.0], cancel: true, down: false };
        assert_eq!(command_json(&cancel)[0]["cancel"], 1);
        assert_eq!(command_json(&cancel)[0]["i"], 5);
        let down = Command::Upgrade { slot: 0, area: [0.0, 0.0, 1.0, 1.0], cancel: false, down: true };
        assert_eq!(command_json(&down)[0]["down"], 1);
        assert!(command_json(&plain)[0].get("down").is_none(), "down is sent only when set");
    }

    #[test]
    fn ranges_join_the_sorted_numbers_into_ends() {
        assert_eq!(ranges(&[]), Vec::<u32>::new());
        assert_eq!(ranges(&[3]), [3, 3], "a single number is a range of its own");
        assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), [1, 3, 7, 7, 9, 10]);
        assert_eq!(ranges(&[2, 2, 1]), [1, 2], "sorted, and no duplicates");
    }

    #[test]
    fn the_blueprint_window_says_its_slots_and_the_copy_into_a_slot() {
        assert_eq!(
            command_json(&Command::BlueprintOpen { q: 4, slot: 2, path: vec![] }),
            [json!({"t": "bp_open", "q": 4, "i": 2})]
        );
        assert_eq!(
            command_json(&Command::BlueprintDelete { slot: -1, path: vec![] }),
            [json!({"t": "bp_del", "i": -1})]
        );
        let into = Command::BlueprintInto { slot: 5, area: [1.0, 2.0, 3.0, 4.0] };
        assert_eq!(
            command_json(&into),
            [json!({"t": "copy", "x1": 256, "y1": 512, "x2": 768, "y2": 1024, "cut": 0, "bp": 1, "to": 5})]
        );
    }

    #[test]
    fn a_save_says_its_name_and_icons_and_leaves_out_what_is_empty() {
        let icon = BlueprintIcon { index: 1, kind: "item".into(), name: "iron-plate".into(), quality: "normal".into() };
        let state = BlueprintState { name: "Mine".into(), icons: vec![icon], ..BlueprintState::default() };
        let save = Command::BlueprintSave { q: 7, slot: 3, path: vec![], copy: false, state };
        assert_eq!(
            command_json(&save),
            [json!({"t": "bp_save", "q": 7, "i": 3, "name": "Mine", "ic": [[1, "item", "iron-plate"]]})],
            "no to, no text, no snap, no ranges, and a normal quality is not sent"
        );
    }

    #[test]
    fn a_copy_save_says_the_grid_the_ranges_and_the_quality() {
        let icon =
            BlueprintIcon { index: 2, kind: "virtual".into(), name: "signal-A".into(), quality: "uncommon".into() };
        let grid = BlueprintGrid { size: [3, 4], absolute: true, position: Some([1, -2]) };
        let state = BlueprintState {
            text: "Hi".into(),
            icons: vec![icon],
            grid: Some(grid),
            removed: vec![5, 4, 3, 9],
            removed_tiles: vec![7],
            ..BlueprintState::default()
        };
        let save = Command::BlueprintSave { q: 8, slot: -1, path: vec![], copy: true, state };
        assert_eq!(
            command_json(&save),
            [json!({
                "t": "bp_save", "q": 8, "i": -1, "to": -1, "text": "Hi",
                "ic": [[2, "virtual", "signal-A", "uncommon"]],
                "snap": [3, 4], "abs": 1, "pos": [1, -2],
                "re": [3, 5, 9, 9], "rt": [7, 7]
            })]
        );
    }

    #[test]
    fn the_planner_window_says_its_open_and_copy_and_its_slot() {
        assert_eq!(
            command_json(&Command::PlannerOpen { q: 3, slot: 4, path: vec![] }),
            [json!({"t": "pl_open", "q": 3, "i": 4})]
        );
        assert_eq!(
            command_json(&Command::PlannerCopy { q: 3, slot: -1, path: vec![] }),
            [json!({"t": "pl_copy", "q": 3, "i": -1})]
        );
    }

    #[test]
    fn a_planner_label_says_its_name_text_and_icons_and_leaves_out_what_is_empty() {
        let icon = BlueprintIcon { index: 1, kind: "item".into(), name: "iron-plate".into(), quality: "normal".into() };
        let set = |name: &str, text: &str, icons: Vec<BlueprintIcon>| PlannerChange::Label {
            name: name.into(),
            text: text.into(),
            icons,
        };
        let bare = Command::PlannerSet { q: 1, slot: 2, path: vec![], change: set("", "", vec![]) };
        assert_eq!(command_json(&bare), [json!({"t": "pl_set", "q": 1, "i": 2, "set": "label", "ic": []})]);
        let full = Command::PlannerSet { q: 1, slot: 2, path: vec![], change: set("Clear", "Hi", vec![icon]) };
        assert_eq!(
            command_json(&full),
            [
                json!({"t": "pl_set", "q": 1, "i": 2, "set": "label", "name": "Clear", "text": "Hi", "ic": [[1, "item", "iron-plate"]]})
            ]
        );
    }

    #[test]
    fn the_planner_switches_and_the_tile_mode_say_their_numbers() {
        let set = |change| command_json(&Command::PlannerSet { q: 1, slot: 2, path: vec![], change })[0].clone();
        assert_eq!(set(PlannerChange::TreesOnly(true)), json!({"t": "pl_set", "q": 1, "i": 2, "set": "trees", "v": 1}));
        assert_eq!(
            set(PlannerChange::EntityBlacklist(false)),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "em", "v": 0})
        );
        assert_eq!(
            set(PlannerChange::TileBlacklist(true)),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "tm", "v": 1})
        );
        assert_eq!(
            set(PlannerChange::TileMode(TileMode::Only)),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "ts", "v": 3})
        );
        assert_eq!(
            set(PlannerChange::TileMode(TileMode::Normal)),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "ts", "v": 0})
        );
    }

    #[test]
    fn a_planner_filter_says_its_name_and_quality_only_when_it_has_them() {
        let set = |filter| {
            command_json(&Command::PlannerSet {
                q: 1,
                slot: 2,
                path: vec![],
                change: PlannerChange::EntityFilter { index: 12, filter },
            })[0]
                .clone()
        };
        let any = PlannerFilter { name: "tree-01".into(), spec: None };
        assert_eq!(set(Some(any)), json!({"t": "pl_set", "q": 1, "i": 2, "set": "ef", "n": 12, "name": "tree-01"}));
        let at_least = PlannerFilter { name: "wall".into(), spec: Some(("uncommon".into(), "≥".into())) };
        assert_eq!(
            set(Some(at_least)),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "ef", "n": 12, "name": "wall", "quality": "uncommon", "cmp": "≥"})
        );
        assert_eq!(
            set(None),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "ef", "n": 12}),
            "an emptied filter has no name"
        );
        let tile = Command::PlannerSet {
            q: 1,
            slot: 2,
            path: vec![],
            change: PlannerChange::TileFilter { index: 3, name: Some("concrete".into()) },
        };
        assert_eq!(
            command_json(&tile),
            [json!({"t": "pl_set", "q": 1, "i": 2, "set": "tf", "n": 3, "name": "concrete"})]
        );
        let emptied = Command::PlannerSet {
            q: 1,
            slot: 2,
            path: vec![],
            change: PlannerChange::TileFilter { index: 3, name: None },
        };
        assert_eq!(command_json(&emptied), [json!({"t": "pl_set", "q": 1, "i": 2, "set": "tf", "n": 3})]);
    }

    #[test]
    fn a_mapping_says_its_side_and_its_thing_with_what_it_has() {
        let thing = |quality: Option<&str>, comparator: Option<&str>| MapThing {
            kind: "item".into(),
            name: "transport-belt".into(),
            quality: quality.map(Into::into),
            comparator: comparator.map(Into::into),
        };
        let map = |side, thing| {
            command_json(&Command::PlannerSet {
                q: 1,
                slot: 2,
                path: vec![],
                change: PlannerChange::Mapping { index: 5, side, thing },
            })[0]
                .clone()
        };
        assert_eq!(
            map(MapSide::From, Some(thing(Some("rare"), Some("≥")))),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "map", "n": 5, "side": "from", "type": "item", "name": "transport-belt", "quality": "rare", "cmp": "≥"})
        );
        assert_eq!(
            map(MapSide::To, Some(thing(None, None))),
            json!({"t": "pl_set", "q": 1, "i": 2, "set": "map", "n": 5, "side": "to", "type": "item", "name": "transport-belt"})
        );
        assert_eq!(map(MapSide::To, None), json!({"t": "pl_set", "q": 1, "i": 2, "set": "map", "n": 5, "side": "to"}));
    }

    #[test]
    fn a_save_moves_the_kept_things_by_its_shift_only_when_there_is_one() {
        let moved = BlueprintState { shift: [196, -3], ..BlueprintState::default() };
        let value =
            &command_json(&Command::BlueprintSave { q: 2, slot: 1, path: vec![], copy: false, state: moved })[0];
        assert_eq!(value["mv"], json!([196, -3]));
        let still = BlueprintState::default();
        let value =
            &command_json(&Command::BlueprintSave { q: 2, slot: 1, path: vec![], copy: false, state: still })[0];
        assert!(value.get("mv").is_none(), "a zero shift is left out");
    }

    #[test]
    fn a_relative_grid_says_no_abs_and_no_pos() {
        let grid = BlueprintGrid { size: [2, 2], absolute: false, position: None };
        let state = BlueprintState { grid: Some(grid), ..BlueprintState::default() };
        let value = &command_json(&Command::BlueprintSave { q: 1, slot: 0, path: vec![], copy: false, state })[0];
        assert_eq!(value["snap"], json!([2, 2]));
        assert!(value.get("abs").is_none() && value.get("pos").is_none());
        assert!(value.get("re").is_none() && value.get("rt").is_none(), "no removals, no ranges");
    }

    #[test]
    fn an_area_without_width_or_height_gets_one_256th_more() {
        // A click without a move: both corners are the same spot.
        let click = Command::Decon { area: [1.0, 1.0, 1.0, 1.0], cancel: true, slot: 0 };
        assert_eq!(
            command_json(&click),
            [json!({"t": "decon", "i": 0, "x1": 256, "y1": 256, "x2": 257, "y2": 257, "cancel": 1})]
        );
        // Rounding to 1/256 closes the width of a very thin area.
        let thin = Command::Copy { area: [0.0, 0.0, 0.001, 2.0], cut: false };
        assert_eq!(command_json(&thin)[0]["x2"], 1);
        assert_eq!(command_json(&thin)[0]["y2"], 512);
    }

    #[test]
    fn repair_names_the_target_and_the_tool_or_stops() {
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        let c = Command::Repair { target: Some(target), item: "repair-pack".into(), quality: None, slot: Some(4) };
        assert_eq!(
            command_json(&c),
            [json!({"t": "repair", "u": 7, "p": 3, "x": 256, "y": -128, "item": "repair-pack", "hs": 4})]
        );
        let c = Command::Repair { target: Some(target), item: "repair-pack".into(), quality: None, slot: None };
        assert!(command_json(&c)[0].get("hs").is_none());
        let stop = Command::Repair { target: None, item: String::new(), quality: None, slot: None };
        assert_eq!(command_json(&stop), [json!({"t": "repair"})]);
    }

    #[test]
    fn rotate_says_which_way() {
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        let c = Command::Rotate { target, reverse: true };
        assert_eq!(command_json(&c), [json!({"t": "rotate", "u": 7, "p": 3, "x": 256, "y": -128, "rev": 1})]);
        let c = Command::Rotate { target, reverse: false };
        assert_eq!(command_json(&c)[0]["rev"], 0);
    }

    #[test]
    fn flip_says_which_way() {
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        let c = Command::Flip { target, vertical: true };
        assert_eq!(command_json(&c), [json!({"t": "flip", "u": 7, "p": 3, "x": 256, "y": -128, "v": 1})]);
        let c = Command::Flip { target, vertical: false };
        assert_eq!(command_json(&c)[0]["v"], 0);
    }

    #[test]
    fn build_says_what_where_and_which_slot() {
        let c = Command::Build {
            item: "transport-belt".into(),
            quality: None,
            x: 384,
            y: -128,
            dir: 4,
            ghost: false,
            super_forced: false,
            mirror: false,
            slot: Some(3),
            replace_exit: None,
            exit: None,
            take_belt: false,
            press: 0,
        };
        assert_eq!(
            command_json(&c),
            [json!({"t": "build", "item": "transport-belt", "x": 384, "y": -128, "d": 4, "q": "normal", "hs": 3})]
        );
    }

    #[test]
    fn build_says_which_exit_it_replaces() {
        let c = Command::Build {
            item: "underground-belt".into(),
            quality: None,
            x: 1792,
            y: 128,
            dir: 4,
            ghost: false,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: Some((1280, 128)),
            exit: None,
            take_belt: false,
            press: 0,
        };
        let m = &command_json(&c)[0];
        assert_eq!((m["rx"].as_i64(), m["ry"].as_i64()), (Some(1280), Some(128)));
        assert_eq!((m["x"].as_i64(), m["y"].as_i64()), (Some(1792), Some(128)));
    }

    #[test]
    fn build_says_when_an_exit_is_forced() {
        let c = Command::Build {
            item: "underground-belt".into(),
            quality: None,
            x: 1792,
            y: 128,
            dir: 4,
            ghost: false,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: None,
            exit: Some(true),
            take_belt: false,
            press: 0,
        };
        assert_eq!(command_json(&c)[0]["ex"], 1);
    }

    #[test]
    fn build_says_when_an_entrance_is_forced() {
        let c = Command::Build {
            item: "underground-belt".into(),
            quality: None,
            x: 1792,
            y: 128,
            dir: 4,
            ghost: false,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: None,
            exit: Some(false),
            take_belt: false,
            press: 0,
        };
        assert_eq!(command_json(&c)[0]["ex"], 0);
    }

    #[test]
    fn build_take_belt_sends_tb() {
        let build = |take_belt| Command::Build {
            item: "underground-belt".into(),
            quality: None,
            x: 0,
            y: 0,
            dir: 4,
            ghost: true,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: None,
            exit: None,
            take_belt,
            press: 0,
        };
        let m = &command_json(&build(true))[0];
        assert_eq!((m["tb"].as_u64(), m["ghost"].as_u64()), (Some(1), Some(1)));
        assert!(command_json(&build(false))[0].get("tb").is_none());
    }

    #[test]
    fn build_flags_are_sent_only_when_set() {
        let c = Command::Build {
            item: "stone-wall".into(),
            quality: None,
            x: 0,
            y: 0,
            dir: 0,
            ghost: true,
            super_forced: true,
            mirror: true,
            slot: None,
            replace_exit: None,
            exit: None,
            take_belt: false,
            press: 0,
        };
        let m = &command_json(&c)[0];
        assert_eq!((m["ghost"].as_u64(), m["sf"].as_u64(), m["m"].as_u64()), (Some(1), Some(1), Some(1)));
        assert!(m.get("hs").is_none());
        assert!(m.get("rx").is_none() && m.get("ry").is_none());
        assert!(m.get("ex").is_none());
    }

    #[test]
    fn pole_wires_says_what_where_and_which_request() {
        let c = Command::PoleWires { item: "small-electric-pole".into(), quality: None, x: 1280, y: -512, id: 9 };
        assert_eq!(
            command_json(&c),
            [json!({"t": "pole_wires", "item": "small-electric-pole", "x": 1280, "y": -512, "i": 9})]
        );
    }

    #[test]
    fn pole_wires_says_its_quality_only_when_it_is_not_normal() {
        let rare =
            Command::PoleWires { item: "medium-electric-pole".into(), quality: Some("rare".into()), x: 0, y: 0, id: 1 };
        assert_eq!(
            command_json(&rare),
            [json!({"t": "pole_wires", "item": "medium-electric-pole", "x": 0, "y": 0, "i": 1, "q": "rare"})]
        );
        let normal = Command::PoleWires {
            item: "medium-electric-pole".into(),
            quality: Some("normal".into()),
            x: 0,
            y: 0,
            id: 1,
        };
        assert!(command_json(&normal)[0].get("q").is_none(), "normal is left out");
    }

    #[test]
    fn builds_always_say_their_quality_and_held_stacks_only_when_it_is_not_normal() {
        let build = |quality: Option<&str>| Command::Build {
            item: "plate".into(),
            quality: quality.map(String::from),
            x: 0,
            y: 0,
            dir: 0,
            ghost: true,
            super_forced: false,
            mirror: false,
            slot: None,
            replace_exit: None,
            exit: None,
            take_belt: false,
            press: 0,
        };
        assert_eq!(command_json(&build(Some("uncommon")))[0]["q"], "uncommon");
        assert_eq!(command_json(&build(Some("normal")))[0]["q"], "normal");
        assert_eq!(command_json(&build(None))[0]["q"], "normal");
        let target = Target { unit: 7, proto: 3, x: 512, y: -256 };
        let held = Command::Fast {
            target,
            half: false,
            held: Some(HeldStack { item: "plate".into(), quality: Some("rare".into()), slot: 4, drag: 2, count: None }),
        };
        assert_eq!(command_json(&held)[0]["q"], "rare");
        let repair = Command::Repair {
            target: Some(target),
            item: "repair-pack".into(),
            quality: Some("epic".into()),
            slot: None,
        };
        assert_eq!(command_json(&repair)[0]["q"], "epic");
    }

    #[test]
    fn fast_says_the_target_and_half_and_the_held_stack_only_when_given() {
        let target = Target { unit: 7, proto: 3, x: 512, y: -256 };
        let bare = Command::Fast { target, half: true, held: None };
        assert_eq!(command_json(&bare), [json!({"t": "fast", "u": 7, "p": 3, "x": 512, "y": -256, "half": 1})]);
        let held = |count| Command::Fast {
            target,
            half: false,
            held: Some(HeldStack { item: "explosives".into(), quality: None, slot: 4, drag: 2, count }),
        };
        assert_eq!(
            command_json(&held(Some(50))),
            [json!({"t": "fast", "u": 7, "p": 3, "x": 512, "y": -256, "half": 0,
                "item": "explosives", "hs": 4, "g": 2, "n": 50})]
        );
        let later = &command_json(&held(None))[0];
        assert_eq!((later["g"].as_u64(), later.get("n")), (Some(2), None));
    }

    #[test]
    fn drop_says_what_quality_and_where_and_which_slot_only_when_given() {
        let drop = |slot| Command::Drop { item: "explosives".into(), quality: None, x: -51200, y: -71680, slot };
        assert_eq!(
            command_json(&drop(Some(3))),
            [json!({"t": "drop", "item": "explosives", "q": "normal", "x": -51200, "y": -71680, "hs": 3})]
        );
        assert_eq!(command_json(&drop(None))[0].get("hs"), None);
        let rare = Command::Drop { item: "explosives".into(), quality: Some("rare".into()), x: 0, y: 0, slot: None };
        assert_eq!(command_json(&rare)[0]["q"], "rare");
    }

    #[test]
    fn throw_says_what_where_in_fixed_point_and_which_slot_only_when_given() {
        let throw = |slot| Command::Throw { item: "grenade".into(), x: -8.5, y: 0.25, slot };
        assert_eq!(
            command_json(&throw(Some(3))),
            [json!({"t": "throw", "item": "grenade", "x": -2176, "y": 64, "hs": 3})]
        );
        assert_eq!(command_json(&throw(None)), [json!({"t": "throw", "item": "grenade", "x": -2176, "y": 64})]);
    }

    #[test]
    fn paste_settings_says_the_source_then_the_target() {
        let source = Target { unit: 7, proto: 3, x: 512, y: -256 };
        let target = Target { unit: 8, proto: 3, x: 1280, y: -256 };
        let c = Command::PasteSettings { source, target };
        assert_eq!(
            command_json(&c),
            [json!({"t": "paste_settings", "f": [7, 3, 512, -256], "u": 8, "p": 3, "x": 1280, "y": -256})]
        );
    }

    #[test]
    fn lay_floor_says_what_where_size_and_slot_and_the_turn_only_when_set() {
        let lay = |turned, slot| Command::LayFloor { item: "concrete".into(), x: -50688, y: 1024, n: 2, turned, slot };
        assert_eq!(
            command_json(&lay(false, None)),
            [json!({"t": "tile", "item": "concrete", "x": -50688, "y": 1024, "n": 2})]
        );
        assert_eq!(
            command_json(&lay(true, Some(4))),
            [json!({"t": "tile", "item": "concrete", "x": -50688, "y": 1024, "n": 2, "r": 1, "hs": 4})]
        );
    }

    #[test]
    fn mine_floor_says_the_brush() {
        let c = Command::MineFloor { x: 256, y: -512, n: 3 };
        assert_eq!(command_json(&c), [json!({"t": "tile_mine", "x": 256, "y": -512, "n": 3})]);
    }

    #[test]
    fn the_hold_and_stop_commands_are_bare() {
        assert_eq!(command_json(&Command::MineStop), [json!({"t": "mine_stop"})]);
        assert_eq!(command_json(&Command::Pickup), [json!({"t": "pickup"})]);
        assert_eq!(command_json(&Command::PickupStop), [json!({"t": "pickup_stop"})]);
    }

    #[test]
    fn shoot_says_its_mode_and_aim_point_or_stops() {
        let at = |mode| Command::Shoot { mode, x: -8.5, y: 0.25 };
        assert_eq!(command_json(&at(Some(ShootMode::Enemies))), [json!({"t": "shoot", "m": 0, "x": -2176, "y": 64})]);
        assert_eq!(command_json(&at(Some(ShootMode::Aim))), [json!({"t": "shoot", "m": 1, "x": -2176, "y": 64})]);
        assert_eq!(command_json(&at(None)), [json!({"t": "shoot", "m": -1, "x": -2176, "y": 64})]);
    }

    #[test]
    fn gun_says_its_slot() {
        assert_eq!(command_json(&Command::Gun { slot: 2 }), [json!({"t": "gun", "i": 2})]);
    }

    #[test]
    fn respawn_is_a_bare_command() {
        assert_eq!(command_json(&Command::Respawn), [json!({"t": "respawn"})]);
    }

    #[test]
    fn the_quickbar_commands_say_their_slot_item_row_and_page() {
        let set = Command::QuickbarSet { slot: 13, item: "iron-chest".into(), quality: None };
        assert_eq!(command_json(&set), [json!({"t": "qb_set", "i": 13, "item": "iron-chest"})]);
        let rare = Command::QuickbarSet { slot: 13, item: "iron-chest".into(), quality: Some("rare".into()) };
        assert_eq!(command_json(&rare)[0]["q"], "rare");
        let clear = Command::QuickbarSet { slot: 1, item: String::new(), quality: None };
        assert_eq!(command_json(&clear), [json!({"t": "qb_set", "i": 1, "item": ""})]);
        assert_eq!(command_json(&Command::QuickbarPage { row: 2, page: 7 }), [json!({"t": "qb_page", "r": 2, "p": 7})]);
    }

    #[test]
    fn the_inventory_commands_say_their_roles_slots_and_kinds() {
        let whole = Command::Move { from: Role::Main, fi: 4, to: Role::Trash, ti: 1, n: 0, unit: None };
        assert_eq!(command_json(&whole), [json!({"t": "move", "from": "main", "fi": 4, "to": "trash", "ti": 1})]);
        let one = Command::Move { from: Role::Trash, fi: 2, to: Role::Main, ti: 9, n: 1, unit: None };
        assert_eq!(command_json(&one), [json!({"t": "move", "from": "trash", "fi": 2, "to": "main", "ti": 9, "n": 1})]);
        let shift = Command::Transfer { from: Role::Main, fi: 1, kind: TransferKind::Stack, unit: None };
        assert_eq!(command_json(&shift), [json!({"t": "xfer", "from": "main", "fi": 1, "k": "stack"})]);
        for (kind, name) in
            [(TransferKind::Half, "half"), (TransferKind::All, "all"), (TransferKind::AllHalf, "allhalf")]
        {
            let c = Command::Transfer { from: Role::Main, fi: 3, kind, unit: None };
            assert_eq!(command_json(&c), [json!({"t": "xfer", "from": "main", "fi": 3, "k": name})]);
        }
        let chest_move = Command::Move { from: Role::Chest, fi: 2, to: Role::Main, ti: 1, n: 0, unit: Some(7) };
        assert_eq!(
            command_json(&chest_move),
            [json!({"t": "move", "from": "chest", "fi": 2, "to": "main", "ti": 1, "u": 7})],
            "the unit goes with a chest's move"
        );
        let chest_shift = Command::Transfer { from: Role::Chest, fi: 4, kind: TransferKind::Half, unit: Some(7) };
        assert_eq!(command_json(&chest_shift), [json!({"t": "xfer", "from": "chest", "fi": 4, "k": "half", "u": 7})]);
    }

    #[test]
    fn the_screen_commands_say_their_target_and_limit() {
        let target = Target { unit: 7, proto: 3, x: 512, y: -256 };
        assert_eq!(
            command_json(&Command::Open { target }),
            [json!({"t": "open", "u": 7, "p": 3, "x": 512, "y": -256})]
        );
        assert_eq!(command_json(&Command::CloseScreen), [json!({"t": "close"})]);
        assert_eq!(command_json(&Command::SetBar { unit: 7, n: 16 }), [json!({"t": "set_bar", "u": 7, "n": 16})]);
    }

    #[test]
    fn set_recipe_sends_the_recipe_or_an_empty_string_for_none() {
        let set = Command::SetRecipe { unit: 9, recipe: Some("gear".into()) };
        assert_eq!(command_json(&set), [json!({"t": "set_recipe", "u": 9, "recipe": "gear"})]);
        let clear = Command::SetRecipe { unit: 9, recipe: None };
        assert_eq!(command_json(&clear), [json!({"t": "set_recipe", "u": 9, "recipe": ""})]);
    }

    #[test]
    fn set_inserter_sends_only_the_fields_given() {
        let one = Command::SetInserter { unit: 4, filters: None, blacklist: None, use_filters: None, size: Some(2) };
        assert_eq!(command_json(&one), [json!({"t": "set_inserter", "u": 4, "st": 2})]);
        let all = Command::SetInserter {
            unit: 4,
            filters: Some(vec![Filter::bare("iron-plate"), Filter::bare("")]),
            blacklist: Some(true),
            use_filters: Some(true),
            size: Some(0),
        };
        assert_eq!(
            command_json(&all),
            [json!({"t": "set_inserter", "u": 4, "f": ["iron-plate", ""], "m": "blacklist", "use": 1, "st": 0})]
        );
        let triples = Command::SetInserter {
            unit: 4,
            filters: Some(vec![
                Filter { item: "plate".into(), spec: Some(("rare".into(), "=".into())) },
                Filter { item: "plate".into(), spec: Some((String::new(), String::new())) },
                Filter { item: "gear".into(), spec: Some(("normal".into(), ">".into())) },
            ]),
            blacklist: None,
            use_filters: None,
            size: None,
        };
        assert_eq!(
            command_json(&triples),
            [
                json!({"t": "set_inserter", "u": 4, "f": [["plate", "rare", "="], ["plate", "", ""], ["gear", "normal", ">"]]})
            ]
        );
        let off = Command::SetInserter {
            unit: 4,
            filters: None,
            blacklist: Some(false),
            use_filters: Some(false),
            size: None,
        };
        assert_eq!(command_json(&off), [json!({"t": "set_inserter", "u": 4, "m": "whitelist", "use": 0})]);
    }

    #[test]
    fn set_splitter_sends_the_sides_and_the_filter_given() {
        let one = Command::SetSplitter { unit: 5, input: Some(Side::None), output: None, filter: None };
        assert_eq!(command_json(&one), [json!({"t": "set_splitter", "u": 5, "i": "none"})]);
        let all = Command::SetSplitter {
            unit: 5,
            input: Some(Side::Right),
            output: Some(Side::Left),
            filter: Some(Filter::bare("")),
        };
        assert_eq!(command_json(&all), [json!({"t": "set_splitter", "u": 5, "i": "right", "o": "left", "f": ""})]);
        let spec = Command::SetSplitter {
            unit: 5,
            input: None,
            output: None,
            filter: Some(Filter { item: "plate".into(), spec: Some(("uncommon".into(), "≥".into())) }),
        };
        assert_eq!(command_json(&spec), [json!({"t": "set_splitter", "u": 5, "f": ["plate", "uncommon", "≥"]})]);
    }

    #[test]
    fn an_item_less_filter_is_sent_as_its_quality_and_comparator_and_a_bare_empty_one_clears() {
        let quality = Filter { item: String::new(), spec: Some(("rare".into(), ">".into())) };
        let normal = Filter { item: String::new(), spec: Some(("normal".into(), "=".into())) };
        let inserter = Command::SetInserter {
            unit: 4,
            filters: Some(vec![quality.clone(), Filter::bare(""), normal.clone()]),
            blacklist: None,
            use_filters: None,
            size: None,
        };
        assert_eq!(
            command_json(&inserter),
            [json!({"t": "set_inserter", "u": 4, "f": [["", "rare", ">"], "", ["", "normal", "="]]})]
        );
        let splitter = Command::SetSplitter { unit: 5, input: None, output: None, filter: Some(normal) };
        assert_eq!(command_json(&splitter), [json!({"t": "set_splitter", "u": 5, "f": ["", "normal", "="]})]);
        assert_eq!(quality.to_string(), "[,rare,>]", "the display keeps the empty name");
    }

    #[test]
    fn set_targets_sends_the_list_and_the_ignore_flag_given() {
        let list = Command::SetTargets { unit: 6, list: Some(vec!["small-biter".into()]), ignore: None };
        assert_eq!(command_json(&list), [json!({"t": "set_targets", "u": 6, "l": ["small-biter"]})]);
        let ignore = Command::SetTargets { unit: 6, list: None, ignore: Some(true) };
        assert_eq!(command_json(&ignore), [json!({"t": "set_targets", "u": 6, "ign": 1})]);
        let empty = Command::SetTargets { unit: 6, list: Some(Vec::new()), ignore: Some(false) };
        assert_eq!(command_json(&empty), [json!({"t": "set_targets", "u": 6, "l": [], "ign": 0})]);
    }

    #[test]
    fn flush_sends_the_pipe_and_the_fluid_of_a_system_row() {
        let this = Command::Flush { unit: 2, what: Flush::This };
        assert_eq!(command_json(&this), [json!({"t": "flush", "u": 2, "pipe": 0})]);
        let pipeline = Command::Flush { unit: 2, what: Flush::Pipeline };
        assert_eq!(command_json(&pipeline), [json!({"t": "flush", "u": 2, "pipe": 1})]);
        let all = Command::Flush { unit: 2, what: Flush::System(None) };
        assert_eq!(command_json(&all), [json!({"t": "flush", "u": 2, "pipe": 2})]);
        let row = Command::Flush { unit: 2, what: Flush::System(Some("water".into())) };
        assert_eq!(command_json(&row), [json!({"t": "flush", "u": 2, "pipe": 2, "f": "water"})]);
    }

    #[test]
    fn equipment_commands_send_the_slot_the_place_and_the_amount() {
        let put = Command::EquipPut {
            unit: 9,
            slot: 14,
            item: "battery-equipment".into(),
            quality: None,
            at: Some((2, 3)),
            how: Amount::Half,
        };
        assert_eq!(
            command_json(&put),
            [
                json!({"t": "eq_put", "kind": "veh", "u": 9, "fi": 14, "i": "battery-equipment", "q": "normal", "m": 5, "x": 2, "y": 3})
            ],
            "normal is named too"
        );
        let stack = Command::EquipPut {
            unit: 9,
            slot: 0,
            item: "battery-equipment".into(),
            quality: None,
            at: None,
            how: Amount::Stack,
        };
        assert_eq!(
            command_json(&stack),
            [json!({"t": "eq_put", "kind": "veh", "u": 9, "fi": 0, "i": "battery-equipment", "q": "normal", "m": 2})],
            "no place: the first that fits; no slot known: the bridge finds the item"
        );
        let rare = Command::EquipPut {
            unit: 9,
            slot: 0,
            item: "battery-equipment".into(),
            quality: Some("rare".into()),
            at: None,
            how: Amount::One,
        };
        assert_eq!(
            command_json(&rare),
            [json!({"t": "eq_put", "kind": "veh", "u": 9, "fi": 0, "i": "battery-equipment", "m": 1, "q": "rare"})],
            "a quality that isn't normal goes as q"
        );
        let take = Command::EquipTake { unit: 9, at: (4, 5), to: Some(20), how: Amount::One };
        assert_eq!(
            command_json(&take),
            [json!({"t": "eq_take", "kind": "veh", "u": 9, "x": 4, "y": 5, "m": 1, "ti": 20})]
        );
        let all = Command::EquipTake { unit: 9, at: (4, 5), to: None, how: Amount::All };
        assert_eq!(command_json(&all), [json!({"t": "eq_take", "kind": "veh", "u": 9, "x": 4, "y": 5, "m": 2})]);
        let logistics = Command::EquipToggle { unit: 9, on: false };
        assert_eq!(
            command_json(&logistics),
            [json!({"t": "eq_toggle", "kind": "veh", "u": 9, "what": "logistics", "on": 0})]
        );
        assert_eq!(
            [Amount::One, Amount::Stack, Amount::HalfStack, Amount::All, Amount::Half].map(Amount::put_code),
            [1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn slot_commands_send_the_fields_given() {
        let set = Command::SetRequest {
            unit: 4,
            section: 1,
            slot: 2,
            item: Some("iron-plate".into()),
            min: 50,
            max: None,
            quality: None,
        };
        assert_eq!(
            command_json(&set),
            [json!({"t": "set_request", "u": 4, "i": 1, "s": 2, "item": "iron-plate", "min": 50})]
        );
        let capped = Command::SetRequest {
            unit: 4,
            section: 1,
            slot: 2,
            item: Some("wood".into()),
            min: 5,
            max: Some(20),
            quality: None,
        };
        assert_eq!(
            command_json(&capped),
            [json!({"t": "set_request", "u": 4, "i": 1, "s": 2, "item": "wood", "min": 5, "max": 20})]
        );
        let clear = Command::SetRequest { unit: 4, section: 1, slot: 2, item: None, min: 0, max: None, quality: None };
        assert_eq!(command_json(&clear), [json!({"t": "set_request", "u": 4, "i": 1, "s": 2})]);
        let rare = Command::SetRequest {
            unit: 4,
            section: 1,
            slot: 2,
            item: Some("plate".into()),
            min: 0,
            max: Some(9),
            quality: Some(("rare".into(), "≥".into())),
        };
        assert_eq!(
            command_json(&rare),
            [
                json!({"t": "set_request", "u": 4, "i": 1, "s": 2, "item": "plate", "min": 0, "max": 9, "q": "rare", "c": "≥"})
            ]
        );
        let any = Command::SetRequest {
            unit: 4,
            section: 1,
            slot: 2,
            item: Some("plate".into()),
            min: 0,
            max: None,
            quality: Some((String::new(), "=".into())),
        };
        assert_eq!(
            command_json(&any),
            [json!({"t": "set_request", "u": 4, "i": 1, "s": 2, "item": "plate", "min": 0, "q": "", "c": "="})]
        );
        let swap = Command::SwapRequests { unit: 4, section: 1, a: 1, b: 3 };
        assert_eq!(command_json(&swap), [json!({"t": "swap_requests", "u": 4, "i": 1, "a": 1, "b": 3})]);
    }

    #[test]
    fn section_logistics_and_group_commands_send_the_fields_given() {
        let add = Command::SetSection {
            unit: 4,
            section: 0,
            remove: false,
            group: Some("Ammo".into()),
            active: None,
            multiplier: None,
        };
        assert_eq!(command_json(&add), [json!({"t": "set_section", "u": 4, "i": 0, "g": "Ammo"})]);
        let off = Command::SetSection {
            unit: 4,
            section: 2,
            remove: false,
            group: None,
            active: Some(false),
            multiplier: Some(2.0),
        };
        assert_eq!(command_json(&off), [json!({"t": "set_section", "u": 4, "i": 2, "on": 0, "m": 2.0})]);
        let del =
            Command::SetSection { unit: 4, section: 2, remove: true, group: None, active: None, multiplier: None };
        assert_eq!(command_json(&del), [json!({"t": "set_section", "u": 4, "i": 2, "del": 1})]);
        let tu = Command::SetLogistics { unit: 4, trash_unrequested: Some(true), on: None };
        assert_eq!(command_json(&tu), [json!({"t": "set_chest_logistics", "u": 4, "tu": 1})]);
        let on = Command::SetLogistics { unit: 4, trash_unrequested: None, on: Some(false) };
        assert_eq!(command_json(&on), [json!({"t": "set_chest_logistics", "u": 4, "on": 0})]);
        let group = Command::DeleteGroup { unit: 4, group: "Ammo".into() };
        assert_eq!(command_json(&group), [json!({"t": "del_group", "u": 4, "g": "Ammo"})]);
    }

    #[test]
    fn set_pump_sends_the_fluid_or_an_empty_name_for_none() {
        let set = Command::SetPump { unit: 3, fluid: "water".into() };
        assert_eq!(command_json(&set), [json!({"t": "set_pump", "u": 3, "f": "water"})]);
        let clear = Command::SetPump { unit: 3, fluid: String::new() };
        assert_eq!(command_json(&clear), [json!({"t": "set_pump", "u": 3, "f": ""})]);
    }

    #[test]
    fn the_machine_roles_have_their_protocol_names() {
        let names = [Role::Input, Role::Output, Role::Fuel, Role::Burnt, Role::Modules].map(Role::name);
        assert_eq!(names, ["input", "output", "fuel", "burnt", "modules"]);
        let vehicles = [Role::TurretAmmo, Role::CarAmmo, Role::Trunk].map(Role::name);
        assert_eq!(vehicles, ["turret_ammo", "car_ammo", "trunk"]);
    }

    #[test]
    fn the_inventory_filters_say_their_slot_and_item() {
        let set = Command::InventoryFilter { slot: 5, item: "iron-plate".into(), quality: None };
        assert_eq!(command_json(&set), [json!({"t": "inv_filter", "i": 5, "item": "iron-plate"})]);
        let rare = Command::InventoryFilter { slot: 5, item: "iron-plate".into(), quality: Some("rare".into()) };
        assert_eq!(command_json(&rare)[0]["q"], "rare");
        let clear = Command::InventoryFilter { slot: 5, item: String::new(), quality: None };
        assert_eq!(command_json(&clear), [json!({"t": "inv_filter", "i": 5, "item": ""})]);
    }

    #[test]
    fn the_crafting_commands_say_their_recipe_count_and_index() {
        let craft = Command::Craft { recipe: "iron-chest".into(), n: 5 };
        assert_eq!(command_json(&craft), [json!({"t": "craft", "recipe": "iron-chest", "n": 5})]);
        let cancel = Command::CancelCraft { i: 3, n: 1 };
        assert_eq!(command_json(&cancel), [json!({"t": "cancel_craft", "i": 3, "n": 1})]);
    }

    #[test]
    fn a_page_path_is_sent_only_when_there_is_one() {
        let path = vec![4, 1];
        let open = |path: Vec<u32>| command_json(&Command::BlueprintOpen { q: 2, slot: 5, path })[0].clone();
        assert_eq!(open(path.clone()), json!({"t": "bp_open", "q": 2, "i": 5, "pt": [4, 1]}));
        assert_eq!(open(Vec::new()), json!({"t": "bp_open", "q": 2, "i": 5}), "an empty path is not sent");
        let delete = Command::BlueprintDelete { slot: 3, path: path.clone() };
        assert_eq!(command_json(&delete), [json!({"t": "bp_del", "i": 3, "pt": [4, 1]})]);
        let copy = Command::PlannerCopy { q: 1, slot: 2, path: path.clone() };
        assert_eq!(command_json(&copy), [json!({"t": "pl_copy", "q": 1, "i": 2, "pt": [4, 1]})]);
        let planner = Command::PlannerOpen { q: 1, slot: 2, path: path.clone() };
        assert_eq!(command_json(&planner), [json!({"t": "pl_open", "q": 1, "i": 2, "pt": [4, 1]})]);
        let set = Command::PlannerSet { q: 1, slot: 2, path: path.clone(), change: PlannerChange::TreesOnly(true) };
        assert_eq!(command_json(&set)[0]["pt"], json!([4, 1]));
        let save = Command::BlueprintSave { q: 1, slot: 2, path, copy: false, state: BlueprintState::default() };
        assert_eq!(command_json(&save)[0]["pt"], json!([4, 1]));
        let bare =
            Command::BlueprintSave { q: 1, slot: 2, path: Vec::new(), copy: false, state: BlueprintState::default() };
        assert!(command_json(&bare)[0].get("pt").is_none());
    }

    #[test]
    fn blueprint_put_says_its_main_slot_only_when_it_has_one() {
        assert_eq!(command_json(&Command::BlueprintPut { to: None, record: false }), [json!({"t": "bp_put"})]);
        assert_eq!(
            command_json(&Command::BlueprintPut { to: Some(6), record: false }),
            [json!({"t": "bp_put", "to": 6})]
        );
    }

    #[test]
    fn blueprint_put_says_a_copy_of_a_record_only_when_it_is_one() {
        assert_eq!(command_json(&Command::BlueprintPut { to: None, record: true }), [json!({"t": "bp_put", "rec": 1})]);
        assert_eq!(
            command_json(&Command::BlueprintPut { to: Some(6), record: true }),
            [json!({"t": "bp_put", "to": 6, "rec": 1})]
        );
    }

    #[test]
    fn the_book_commands_say_their_slot_path_and_numbers() {
        assert_eq!(
            book(Command::BookOpen { q: 4, slot: 2, path: vec![3, 1] }),
            json!({"t": "bk_open", "q": 4, "i": 2, "pt": [3, 1]})
        );
        let icon = BlueprintIcon { index: 1, kind: "item".into(), name: "iron-plate".into(), quality: "normal".into() };
        let label = Command::BookLabel {
            q: 5,
            slot: 2,
            path: Vec::new(),
            name: "Mine".into(),
            text: String::new(),
            icons: vec![icon],
        };
        assert_eq!(
            book(label),
            json!({"t": "bk_label", "q": 5, "i": 2, "name": "Mine", "ic": [[1, "item", "iron-plate"]]})
        );
        let bare = Command::BookLabel {
            q: 5,
            slot: -1,
            path: vec![7],
            name: String::new(),
            text: "Hi".into(),
            icons: Vec::new(),
        };
        assert_eq!(book(bare), json!({"t": "bk_label", "q": 5, "i": -1, "pt": [7], "text": "Hi", "ic": []}));
        let page = Command::BookPage { q: None, slot: 2, path: Vec::new(), step: -1 };
        assert_eq!(book(page), json!({"t": "bk_page", "i": 2, "d": -1}), "without q it is answered as bp_look");
        let with_q = Command::BookPage { q: Some(9), slot: 2, path: vec![1], step: 1 };
        assert_eq!(book(with_q), json!({"t": "bk_page", "i": 2, "d": 1, "q": 9, "pt": [1]}));
    }

    #[test]
    fn book_new_and_the_character_switches_say_what_they_do() {
        let new = Command::BookNew { q: 4, item: "blueprint-book".to_string() };
        assert_eq!(book(new), json!({"t": "bk_new", "q": 4, "item": "blueprint-book"}));
        let roboport = Command::EquipSwitch { movement: false, on: true };
        assert_eq!(book(roboport), json!({"t": "eq_toggle", "kind": "char", "what": "roboport", "on": 1}));
        let movement = Command::EquipSwitch { movement: true, on: false };
        assert_eq!(book(movement), json!({"t": "eq_toggle", "kind": "char", "what": "movement", "on": 0}));
    }

    #[test]
    fn book_take_says_its_way_as_k_and_book_put_its_place_and_stack() {
        let take = |how| book(Command::BookTake { q: 3, slot: 4, path: vec![2, 1], how });
        assert_eq!(take(BookTake::Hand), json!({"t": "bk_take", "q": 3, "i": 4, "pt": [2, 1], "k": 0}));
        assert_eq!(take(BookTake::One)["k"], json!(1));
        assert_eq!(take(BookTake::All)["k"], json!(2));
        let put = Command::BookPut { q: 3, slot: 4, path: Vec::new(), place: 5, from: -1 };
        assert_eq!(book(put), json!({"t": "bk_put", "q": 3, "i": 4, "n": 5, "s": -1}));
    }

    #[test]
    fn string_get_says_its_slot_and_the_page_it_is_in_a_book_of() {
        let get = |path: Vec<u32>| command_json(&Command::StringGet { q: 4, slot: -1, path });
        assert_eq!(get(Vec::new()), [json!({"t": "bp_get", "q": 4, "i": -1})]);
        assert_eq!(get(vec![2, 1]), [json!({"t": "bp_get", "q": 4, "i": -1, "pt": [2, 1]})]);
    }

    #[test]
    fn string_import_goes_in_parts_of_8000_bytes_with_one_id() {
        let text = "a".repeat(16_001);
        let msgs = command_json(&Command::StringImport { q: 6, text });
        let sizes: Vec<usize> = msgs.iter().map(|m| m["d"].as_str().unwrap().len()).collect();
        assert_eq!(sizes, [8000, 8000, 1]);
        for (k, m) in msgs.iter().enumerate() {
            assert_eq!(m["t"], json!("bp_set"));
            assert_eq!((m["id"].clone(), m["q"].clone()), (json!(6), json!(6)));
            assert_eq!((m["part"].clone(), m["parts"].clone()), (json!(k + 1), json!(3)));
            assert_eq!((m["i"].clone(), m["keep"].clone()), (json!(-1), json!(1)));
        }
    }

    #[test]
    fn string_import_parts_join_back_to_the_text_on_character_boundaries() {
        // After the "a", each "é" (two bytes) starts at an odd byte, so the 8000th byte falls inside one.
        let text = format!("a{}", "é".repeat(5_000));
        let msgs = command_json(&Command::StringImport { q: 1, text: text.clone() });
        assert_eq!(msgs.len(), 2);
        let joined: String = msgs.iter().map(|m| m["d"].as_str().unwrap()).collect();
        assert_eq!(joined, text);
        let empty = command_json(&Command::StringImport { q: 1, text: String::new() });
        assert_eq!((empty.len(), empty[0]["d"].clone()), (1, json!("")));
    }

    /// The JSON of a book command (see `command_json`).
    fn book(command: Command) -> Value {
        command_json(&command).swap_remove(0)
    }
}
