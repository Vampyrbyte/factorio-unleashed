//! The client's belt simulation: lanes and their items from the bridge's `bs` stream, moved on
//! tick by tick by the belt rules (see `.claude/briefs/phase1-rest.md`, BS1 and BS2).

// Used from the scene once the belt items are drawn (wave 3).
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// The least distance between two items on a lane, 1/256 tile.
pub const GAP: i32 = 64;
/// How far a lane's exit may be from another lane's entry to feed it, 1/256 tile.
const JOIN_ENTRY: f64 = 64.0;
/// How far a lane's exit may be from another lane's line to side-load onto it, 1/256 tile.
const JOIN_SIDE: f64 = 128.0;
/// Ticks of lane summaries kept for drift checks.
const HISTORY: usize = 120;
/// The most ticks one `advance_to` simulates; further back is skipped.
const MAX_CATCH_UP: u64 = 300;
/// How far a drift check's front or back may be from the simulation, 1/256 tile.
const DRIFT: i32 = 8;
/// Map units per tile.
const TILE: f64 = 256.0;

/// One lane's shape, as the bridge's `lm` gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneShape {
    /// The belt's unit number x 8 + line index.
    pub key: i64,
    /// 1 straight, 2 curve, 3 underground's visible half, 4 hidden, 5 and 6 splitter, 7 loader, 8 other.
    pub kind: u8,
    /// The lane's length, 1/256 tile.
    pub length: i32,
    /// The belt's speed, 1/256 tile a tick.
    pub step: i32,
    /// Line positions 0 (exit), length / 2 and length (entry), 1/256 tile.
    pub points: [[i64; 2]; 3],
    /// A splitter's priorities and filter (0 otherwise): input priority `extra % 3`, output priority
    /// `extra / 3 % 3`, filter item `extra / 9` (0 none).
    pub extra: i64,
    /// The lane the items go on into (0: join by geometry), or negative when it leads out.
    pub next: i64,
}

/// One item on a lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimItem {
    /// The item's unique id on the lane.
    pub uid: u64,
    /// The item's prototype id (`iprotos`).
    pub item: u32,
    /// Line position, 1/256 tile (0 at the exit).
    pub pos: i32,
    /// The stack size, 1 to 4.
    pub stack: u8,
    /// Where it was a tick before (for drawing between ticks); its own `pos` after a jump.
    pub prev: i32,
}

/// A lane's count and front and back positions (-1, -1 when empty), as the bridge's drift checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Items on the lane.
    pub count: u32,
    /// The smallest position, or -1 when empty.
    pub front: i32,
    /// The largest position, or -1 when empty.
    pub back: i32,
}

/// An item to draw: its map position (tiles), unique id, item id and stack size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnItem {
    /// Map position in tiles.
    pub pos: [f64; 2],
    /// The item's unique id (`SimItem::uid`), for its picture variation.
    pub uid: u64,
    /// The item's prototype id.
    pub item: u32,
    /// The stack size, 1 to 4.
    pub stack: u8,
}

/// Where a lane's front item goes when it reaches the exit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Join {
    /// Into the entry end of this lane.
    Back(i64),
    /// Onto this lane at this line position (side-loading).
    Side(i64, i32),
    /// Into one half of a splitter's output, by the side and half of the splitter's input
    /// (see `BeltSim::hand_on_split`).
    Split { unit: u64, side: u8, half: u8 },
}

/// A loader lane's state from `la`: whether the loader moves items on the lane now, and the item and
/// stack size an output loader puts next (0 otherwise).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Loading {
    active: bool,
    item: u32,
    stack: u8,
}

/// One lane and its simulated state.
struct Lane {
    shape: LaneShape,
    /// Front first (smallest `pos` first).
    items: Vec<SimItem>,
    /// The front item stops here: 0, or the wall of a lane leading out.
    front_limit: i32,
    /// Switched off by its belt unit's circuit connection: its items stay put.
    off: bool,
    /// Held (`sh`): a splitter's input whose front item doesn't cross until its next read.
    held: bool,
    /// A loader lane's state (`la`), None until the bridge says.
    loader: Option<Loading>,
    /// Where the front item goes at the exit, worked out from the lanes around it.
    join: Option<Join>,
    /// Follows another lane in a chain (see `BeltSim::chains`): its items move with that chain, so
    /// `hand_on` leaves its `Join::Back` alone.
    follows: bool,
    /// The tick of the latest read applied to the lane.
    last_read: Option<u64>,
    /// Summaries of recent ticks, for drift checks: the tick, the summary, and the front and back
    /// items' ids (0 when empty).
    history: VecDeque<(u64, Summary, u64, u64)>,
}

impl Lane {
    /// An input loader lane that is active: its loader takes the items at its exit.
    fn takes_items(&self) -> bool {
        self.shape.kind == 7 && self.shape.extra == 1 && self.loader.is_some_and(|loader| loader.active)
    }

    /// An output loader lane that is active with an item to put: the loader puts items on it.
    fn makes_items(&self) -> bool {
        self.shape.kind == 7
            && self.shape.extra == 2
            && self.loader.is_some_and(|loader| loader.active && loader.item > 0)
    }
}

/// A bridge message waiting for its tick.
enum Pending {
    /// A lane's items as read on that tick.
    Items(i64, Vec<SimItem>),
    /// A lane leading out: its front item and where it was.
    Wall(i64, u64, i32),
    /// A drift check of a lane.
    Check(i64, Summary),
    /// A packed lane's drift check: its front and back items' ids.
    Packed(i64, u64, u64),
}

/// The lanes of every belt the client simulates, and the tick they are for.
#[derive(Default)]
pub struct BeltSim {
    lanes: HashMap<i64, Lane>,
    /// Lane keys in order (rebuilt when lanes come or go): the order lanes are stepped in.
    order: Vec<i64>,
    /// Each chain's lane keys, head first: the head is the most downstream lane; each next one feeds
    /// the one before by a `Join::Back`. Every lane is in one chain. Rebuilt with the joins.
    chains: Vec<Vec<i64>>,
    /// The tick the lanes' state is for; None before anything is known.
    tick: Option<u64>,
    /// Messages for ticks ahead of `tick`.
    pending: BTreeMap<u64, Vec<Pending>>,
    /// Set when lanes come or go or change shape, so the joins are worked out again.
    joins_dirty: bool,
    /// Set when a lane is switched on or off: the chains are worked out again, the joins are not.
    chains_dirty: bool,
    /// Lanes asked to be read again (`bre`), until taken.
    rereads: BTreeSet<i64>,
    /// Belt units switched off (`of`), applied to lanes that come later too.
    off_units: BTreeSet<u64>,
    /// The half (0 or 1) a splitter's side tries first when it alternates, by (unit, side).
    toggle: HashMap<(u64, u8), u8>,
    /// Items that a hint (`sx`) sends to one half of a splitter: item uid → (half, tick).
    hinted: HashMap<u64, (u8, u64)>,
    /// The lane each item is on: item uid → lane key. Kept up to date wherever items come, move or
    /// go, so an item is on one lane only (see `check_index`).
    where_uid: HashMap<u64, i64>,
    /// Items the toggle sent across a splitter: item uid → (unit, side, half, tick). What the game
    /// later shows of such an item says whether the toggle was in step with the game's.
    crossed: HashMap<u64, (u64, u8, u8, u64)>,
    /// The tick the toggle of a splitter side was last put right by what the game showed.
    learned: HashMap<(u64, u8), u64>,
    /// Splitter sides (unit, side) whose alternation is known from the game: a read of one of their
    /// outputs showed an item that had just crossed, or a hint sent an item across. Until then, an
    /// alternating side sends nothing across (the reads put its items on the outputs), and its
    /// hints are asked for (see `asked`).
    known: HashSet<(u64, u8)>,
    /// The last tick items moved on each splitter's lanes, by splitter unit (its structure animates
    /// while they do).
    splitter_moved: HashMap<u64, u64>,
    /// The tick each unknown splitter side was last asked for its hints (`ASK_EVERY`).
    asked: HashMap<(u64, u8), u64>,
    /// Splitter sides asked for their hints since `take_hint_asks` last ran.
    asks: Vec<(u64, u8)>,
    /// The client's own latest moves of each item: item uid → (the lane key it last put the item on,
    /// or `TAKEN`, and the tick it did so). A read applied late keeps these moves (see `apply_read`).
    moved: HashMap<u64, (i64, u64)>,
    /// How many items the client has put on output loaders: the last part of their ids (`CLIENT_UID`).
    client_items: u64,
    /// The output loader lane that made each client item: item uid → lane key. Kept as long as `moved`
    /// keeps the item (see `advance_to`).
    made: HashMap<u64, i64>,
}

/// Where an item goes onto a splitter's output lane (128 long), counted from the lane's exit like
/// every position: the item's distance to its own exit the tick before, plus this. Measured in the
/// game, the output position the tick an item crosses is its input position the tick before, plus
/// 69 (73 on the lane's 128, so 55 in from its back, and 0.285 tile from its exit).
const SPLIT_ENTRY: i32 = 69;

/// How many ticks after crossing an item read on a splitter's output still tells which output the
/// game used last (`BeltSim::known`).
const FRESH_TICKS: i32 = 3;

/// How many ticks apart the client asks again for an unknown splitter side's hints (`bsx`), while
/// it still doesn't know it.
const ASK_EVERY: u64 = 30;

/// How many lanes on `BeltSim::stands` looks for the wall a backed-up lane stands against.
const STAND_LANES: usize = 64;

/// How many ticks a hint is kept for an item that does not cross in time.
const HINT_AGE: u64 = 600;

/// The lane key `BeltSim::moved` records for an item an inserter took off the belts.
const TAKEN: i64 = -1;

/// The bit that marks an item id the client made (an output loader's item), not one from the game.
/// The game's ids are below it.
const CLIENT_UID: u64 = 1 << 62;

impl BeltSim {
    /// The tick the lanes are for, or None before any message.
    pub fn tick(&self) -> Option<u64> {
        self.tick
    }

    /// Adds or replaces a lane's shape, keeping its items if it had any.
    pub fn set_shape(&mut self, shape: LaneShape) {
        let key = shape.key;
        let next = shape.next;
        if let Some(lane) = self.lanes.get_mut(&key) {
            if lane.shape != shape {
                lane.shape = shape;
                self.joins_dirty = true;
            }
        } else {
            let off = self.off_units.contains(&unit_of(key));
            self.lanes.insert(
                key,
                Lane {
                    shape,
                    items: Vec::new(),
                    front_limit: 0,
                    off,
                    held: false,
                    loader: None,
                    join: None,
                    follows: false,
                    last_read: None,
                    history: VecDeque::new(),
                },
            );
            self.rebuild_order();
            self.joins_dirty = true;
        }
        if next >= 0 {
            // A lane that feeds another is no longer one that leads out.
            if let Some(lane) = self.lanes.get_mut(&key) {
                lane.front_limit = 0;
            }
        }
    }

    /// Removes a lane (its belt is gone or out of the square).
    pub fn remove(&mut self, key: i64) {
        if let Some(lane) = self.lanes.remove(&key) {
            // A splitter's lanes going is a splitter forgotten: its sides' alternation is unknown again.
            if matches!(lane.shape.kind, 5 | 6) {
                let unit = unit_of(key);
                for side in 0..2 {
                    self.known.remove(&(unit, side));
                    self.asked.remove(&(unit, side));
                }
                self.splitter_moved.remove(&unit);
            }
            for item in &lane.items {
                self.unrecord(key, item.uid);
            }
            self.rebuild_order();
            self.joins_dirty = true;
        }
    }

    /// An inserter took `item` (`iprotos` id) from the belt of unit `belt_unit`, at `near` (tiles).
    /// Removes the item of that id nearest to `near` on the unit's lanes, if it is within a tile.
    /// Returns whether one was removed.
    pub fn take_item(&mut self, belt_unit: u64, item: u32, near: [f64; 2]) -> bool {
        let base = belt_unit as i64 * 8;
        let mut best: Option<(f64, i64, u64)> = None;
        for key in base + 1..=base + 8 {
            let Some(lane) = self.lanes.get(&key) else {
                continue;
            };
            for found in lane.items.iter().filter(|found| found.item == item) {
                let [x, y] = lane_point(&lane.shape, f64::from(found.pos));
                let d = dist([x / TILE, y / TILE], near);
                if d <= 1.0 && best.is_none_or(|(best_d, ..)| d < best_d) {
                    best = Some((d, key, found.uid));
                }
            }
        }
        let Some((_, key, uid)) = best else {
            return false;
        };
        self.unrecord(key, uid);
        if let Some(lane) = self.lanes.get_mut(&key) {
            lane.items.retain(|found| found.uid != uid);
        }
        self.moved.insert(uid, (TAKEN, self.tick.unwrap_or(0)));
        true
    }

    /// The game's character picked up (`pku`) item `uid` off lane `key`, leaving `left` of its stack
    /// there (0: all of it). The item goes (or keeps that much of its stack), and a late read that
    /// still lists it doesn't put it back. Returns whether the client had it on that lane.
    pub fn take_picked(&mut self, key: i64, uid: u64, left: u32) -> bool {
        if self.where_uid.get(&uid) != Some(&key) {
            return false;
        }
        if left > 0 {
            if let Some(item) = self.lanes.get_mut(&key).and_then(|lane| lane.items.iter_mut().find(|i| i.uid == uid)) {
                item.stack = left.min(u32::from(u8::MAX)) as u8;
            }
            return true;
        }
        self.unrecord(key, uid);
        if let Some(lane) = self.lanes.get_mut(&key) {
            lane.items.retain(|found| found.uid != uid);
        }
        self.moved.insert(uid, (TAKEN, self.tick.unwrap_or(0)));
        true
    }

    /// An inserter put an item (`ie` kind 6) on lane `key` at `pos`. It is added when item `uid` is
    /// on no lane (the game says it is there, even within a gap of another item); otherwise nothing
    /// happens.
    pub fn put_item(&mut self, key: i64, pos: i32, uid: u64, item: u32, stack: u8) {
        if self.where_uid.contains_key(&uid) {
            return;
        }
        let Some(lane) = self.lanes.get(&key) else {
            return;
        };
        let at = lane.items.partition_point(|other| other.pos < pos);
        self.insert_item(key, at, SimItem { uid, item, pos, stack, prev: pos });
        self.moved.insert(uid, (key, self.tick.unwrap_or(0)));
    }

    /// The lane's items as the bridge read them on `tick`: (uid, item, pos, stack), front first.
    pub fn set_items(&mut self, key: i64, tick: u64, items: &[(u64, u32, i32, u8)]) {
        if !self.lanes.contains_key(&key) {
            return;
        }
        let items: Vec<SimItem> =
            items.iter().map(|&(uid, item, pos, stack)| SimItem { uid, item, pos, stack, prev: pos }).collect();
        let now = *self.tick.get_or_insert(tick);
        if tick <= now {
            let steps = (now - tick).min(MAX_CATCH_UP);
            self.apply_read(key, items, steps);
            self.restate(key, tick);
        } else {
            self.queue(tick, Pending::Items(key, items));
        }
    }

    /// A lane leading out: its front item `uid` was at `pos` on `tick` (`ew`).
    pub fn set_wall(&mut self, key: i64, tick: u64, uid: u64, pos: i32) {
        let now = *self.tick.get_or_insert(tick);
        if tick <= now {
            self.apply_wall(key, uid, pos);
            self.restate(key, tick);
        } else {
            self.queue(tick, Pending::Wall(key, uid, pos));
        }
    }

    /// A belt unit's lanes switched off (true) or on.
    pub fn set_off(&mut self, unit: u64, off: bool) {
        if off {
            self.off_units.insert(unit);
        } else {
            self.off_units.remove(&unit);
        }
        for lane in self.lanes.values_mut() {
            if unit_of(lane.shape.key) == unit {
                lane.off = off;
            }
        }
        self.chains_dirty = true;
    }

    /// A loader lane's state (`la`): whether it moves items now, and what an output loader puts next.
    /// Applied at once, as `set_off` is.
    pub fn set_loader(&mut self, key: i64, active: bool, item: u32, stack: u8) {
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        lane.loader = Some(Loading { active, item, stack });
        // An input loader that takes items has its exit as its wall, from now on (see `apply_read`).
        // When it goes inactive, front_limit stays 0: its items run to the lane's end and wait there,
        // as in the game.
        if lane.takes_items() {
            lane.front_limit = 0;
        }
    }

    /// A drift check (`pc`): asks for a re-read when it disagrees with the simulation at `tick`.
    pub fn check(&mut self, key: i64, tick: u64, summary: Summary) {
        if self.tick.is_none_or(|now| tick > now) {
            self.queue(tick, Pending::Check(key, summary));
        } else {
            self.compare(key, tick, summary);
        }
    }

    /// `sh`: the lane (a splitter's input) is held as its last read had it: its items don't cross
    /// until its next read is applied.
    pub fn set_hold(&mut self, key: i64) {
        if let Some(lane) = self.lanes.get_mut(&key) {
            lane.held = true;
        }
    }

    /// `sx`: on `tick`, splitter `unit`'s side `side` had item `out[0]` on its half 0 output and
    /// `out[1]` on its half 1 output (0: none). Item ids are unique across the game, so the hint is
    /// kept by item id alone, and `_unit` and `_side` are not used.
    pub fn hint(&mut self, _unit: u64, _side: u8, tick: u64, out: [u64; 2]) {
        for (half, uid) in out.into_iter().enumerate() {
            if uid != 0 {
                self.learn_half(uid, half as u8);
                self.hinted.insert(uid, (half as u8, tick));
            }
        }
    }

    /// Tests: marks a side's alternation as known, its next item going to `half`.
    #[cfg(test)]
    fn know_toggle(&mut self, unit: u64, side: u8, half: u8) {
        self.known.insert((unit, side));
        self.toggle.insert((unit, side), half);
    }

    /// `pu`: a packed lane's front and back item ids on `tick`; asks for a re-read when they differ.
    pub fn check_packed(&mut self, key: i64, tick: u64, front_uid: u64, back_uid: u64) {
        if self.tick.is_none_or(|now| tick > now) {
            self.queue(tick, Pending::Packed(key, front_uid, back_uid));
        } else {
            self.compare_packed(key, tick, front_uid, back_uid);
        }
    }

    /// Simulates on to `tick` (nothing when already there or past).
    pub fn advance_to(&mut self, tick: u64) {
        let Some(mut now) = self.tick else {
            self.tick = Some(tick);
            return;
        };
        if tick <= now {
            return;
        }
        if tick - now > MAX_CATCH_UP {
            now = tick - MAX_CATCH_UP;
            self.tick = Some(now);
        }
        self.pending = self.pending.split_off(&(now + 1));
        if self.joins_dirty {
            self.compute_joins();
        } else if self.chains_dirty {
            self.build_chains();
        }
        for t in now + 1..=tick {
            self.tick = Some(t);
            self.step(t);
        }
        self.hinted.retain(|_, (_, at)| *at + HINT_AGE >= tick);
        self.crossed.retain(|_, (.., at)| *at + HINT_AGE >= tick);
        self.moved.retain(|_, (_, at)| *at + MAX_CATCH_UP >= tick);
        self.made.retain(|uid, _| self.moved.contains_key(uid));
    }

    /// The last tick items moved on splitter `unit`'s lanes, if they have since it loaded.
    pub fn splitter_moved_at(&self, unit: u64) -> Option<u64> {
        self.splitter_moved.get(&unit).copied()
    }

    /// Lanes to re-read (`bre`), emptied.
    pub fn take_rereads(&mut self) -> Vec<i64> {
        std::mem::take(&mut self.rereads).into_iter().collect()
    }

    /// Splitter sides to ask for their hints (`bsx`), emptied.
    pub fn take_hint_asks(&mut self) -> Vec<(u64, u8)> {
        std::mem::take(&mut self.asks)
    }

    /// Every item, `frac` (0..1) of the way from its previous position to its current one.
    /// Appends to `out`.
    pub fn items(&self, frac: f64, out: &mut Vec<DrawnItem>) {
        for key in &self.order {
            let Some(lane) = self.lanes.get(key) else {
                continue;
            };
            // An underground entrance's hidden lines run under the ground: their items aren't seen.
            if lane.shape.kind == 4 {
                continue;
            }
            for item in &lane.items {
                let along = f64::from(item.prev) + f64::from(item.pos - item.prev) * frac;
                let [x, y] = lane_point(&lane.shape, along);
                out.push(DrawnItem { pos: [x / TILE, y / TILE], uid: item.uid, item: item.item, stack: item.stack });
            }
        }
    }

    /// The number of lanes.
    pub fn lane_count(&self) -> usize {
        self.lanes.len()
    }

    /// The items of one lane (for tests and debugging).
    pub fn lane_items(&self, key: i64) -> Option<&[SimItem]> {
        self.lanes.get(&key).map(|lane| lane.items.as_slice())
    }

    /// Rebuilds the sorted lane keys.
    fn rebuild_order(&mut self) {
        self.order = self.lanes.keys().copied().collect();
        self.order.sort_unstable();
    }

    /// Sets a lane's items as read, then simulates the lane `steps` ticks on (moving only).
    /// A lane leading out stops its items at its first one.
    /// A read applied `steps` ticks late keeps the client's moves since its tick: an item the client
    /// moved off the lane, or took, after that tick is not put back, and an item it put on this lane
    /// after that tick stays where it is. Everything else is the read's.
    fn apply_read(&mut self, key: i64, mut items: Vec<SimItem>, steps: u64) {
        let Some(lane) = self.lanes.get(&key) else {
            return;
        };
        items.sort_by_key(|item| item.pos);
        let kind = lane.shape.kind;
        let read_tick = self.tick.unwrap_or(0).saturating_sub(steps);
        let mut kept = Vec::new();
        if steps > 0 {
            // On a splitter's output, the game's read of this output wins over the client's own move
            // to the other output (the read's `learn_half` then corrects the toggle).
            let unit = unit_of(key);
            items.retain(|item| match self.moved.get(&item.uid) {
                Some(&(other, at)) if at > read_tick => {
                    kind == 6
                        && other != key
                        && self.lanes.get(&other).is_some_and(|lane| lane.shape.kind == 6 && unit_of(other) == unit)
                }
                _ => true,
            });
            kept = lane
                .items
                .iter()
                .copied()
                .filter(|item| {
                    self.moved.get(&item.uid).is_some_and(|&(k, at)| k == key && at > read_tick)
                        && !items.iter().any(|read| read.uid == item.uid)
                })
                .collect();
        }
        // An item that a splitter input still lists has already crossed to an output (the read is
        // older than the crossing, or on the same tick): it stays on that output, so a resync of the
        // input doesn't send it back across, possibly onto the other output.
        if lane.shape.kind == 5 {
            items.retain(|item| !self.on_splitter_output(item.uid));
        }
        // Until a splitter side's alternation is known, a read of its output with a fresh item (one
        // not already on an output of this splitter) shows the game's latest crossing: it was sent
        // to this output, so the game's next item goes to the other one. This is checked before the
        // read's items move, so the index still shows where they were.
        if kind == 6 && line_of(key) >= 5 {
            let unit = unit_of(key);
            let side = ((line_of(key) - 5) % 2) as u8;
            let half = ((line_of(key) - 5) / 2) as u8;
            // Only an item near the output's entry crossed just now: one further on (the whole lane is
            // fresh on the first read after loading) may be older than the other output's newest.
            let recent = split_entry(0, lane.shape.length) - FRESH_TICKS * lane.shape.step;
            if !self.known.contains(&(unit, side))
                && items.iter().any(|item| item.pos >= recent && !self.on_output_of_unit(item.uid, unit))
            {
                self.toggle.insert((unit, side), 1 - half);
                self.known.insert((unit, side));
                self.asked.remove(&(unit, side));
            }
        }
        // The read is the game's truth at its tick: the lane's old items are gone from it, and each
        // item it lists leaves any other lane it is on.
        let before: Vec<u64> = lane.items.iter().map(|item| item.uid).collect();
        for uid in before {
            self.unrecord(key, uid);
        }
        // An item read on a splitter's output shows which output the game sent it to.
        if kind == 6 && line_of(key) >= 5 {
            let half = ((line_of(key) - 5) / 2) as u8;
            for item in &items {
                self.learn_half(item.uid, half);
            }
        }
        for item in &items {
            self.remove_elsewhere(key, item.uid);
            self.where_uid.insert(item.uid, key);
        }
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        lane.items = items;
        lane.held = false;
        if lane.shape.next < 0 {
            // An input loader takes its items at the exit: its front item is not held where it is.
            lane.front_limit = if lane.takes_items() { 0 } else { lane.items.first().map_or(0, |item| item.pos) };
        }
        // The items run on for the ticks since the read, across the lane's end onto the lane it joins
        // (as `move_chain` does), where there is room.
        let onward = match lane.join {
            Some(Join::Back(k)) if k != key && !lane.off => Some(k),
            _ => None,
        };
        // The client's own copies of items an output loader handed on since the read don't take room.
        if lane.shape.kind == 7 && lane.shape.extra == 2 {
            self.drop_handed_on(key, read_tick);
        }
        // They run on no nearer than a gap behind the last item of the lane they join when that lane
        // is as the game has it: read at or since the read's tick, or standing (a lane backed up from
        // its far end stands still). Otherwise its items are the client's own, maybe behind the
        // game's, and `run_on` and `close_up` put them right.
        let onward_limit = onward.and_then(|k| {
            let next = self.lanes.get(&k)?;
            let last = next.items.last()?;
            (next.last_read.is_some_and(|at| at >= read_tick) || self.stands(k))
                .then_some(last.pos + GAP - next.shape.length)
        });
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        let front_limit = lane.front_limit;
        if onward.is_some() {
            lane.front_limit = onward_limit.unwrap_or(i32::MIN / 2);
        }
        for _ in 0..steps {
            move_lane(lane);
        }
        lane.front_limit = front_limit;
        lane.last_read = Some(read_tick);
        if onward.is_some() {
            self.run_on(key);
        }
        self.close_up(key, read_tick);
        for item in kept {
            let Some(lane) = self.lanes.get(&key) else {
                break;
            };
            // An item the client made (an output loader's put) within a gap of one the read lists is
            // the client's copy of a put the game made by the read's tick: the read has it already.
            if is_client(item.uid) && lane.items.iter().any(|other| (other.pos - item.pos).abs() < GAP) {
                self.moved.remove(&item.uid);
                self.made.remove(&item.uid);
                continue;
            }
            let at = lane.items.partition_point(|other| other.pos < item.pos);
            self.insert_item(key, at, item);
        }
        // A kept item can sit in front of the read's first item: the wall then moves up to it.
        if let Some(lane) = self.lanes.get_mut(&key).filter(|lane| lane.shape.next < 0)
            && let Some(front) = lane.items.first().map(|item| item.pos)
        {
            lane.front_limit = lane.front_limit.min(front);
        }
    }

    /// Whether lane `key`'s items can't move: it is off or held, or its items are packed a gap apart
    /// from a front that can go no further (at the lane's wall, or a gap behind the last item of a
    /// joined lane that stands too, looking `STAND_LANES` lanes on at most).
    fn stands(&self, key: i64) -> bool {
        let mut key = key;
        for _ in 0..STAND_LANES {
            let Some(lane) = self.lanes.get(&key) else {
                return false;
            };
            if lane.off || lane.held {
                return true;
            }
            let Some(front) = lane.items.first() else {
                return false;
            };
            if lane.takes_items() || lane.items.windows(2).any(|w| w[1].pos - w[0].pos != GAP) {
                return false;
            }
            match lane.join {
                Some(Join::Back(k)) if k != key => {
                    let Some(next) = self.lanes.get(&k) else {
                        return false;
                    };
                    let behind_last =
                        next.items.last().is_some_and(|last| front.pos == last.pos + GAP - next.shape.length);
                    if next.shape.step != lane.shape.step || !behind_last {
                        return false;
                    }
                    key = k;
                }
                // A lane that joins none: its front stops at its wall (its end, or where the game holds
                // a lane leading out).
                None => return front.pos <= lane.front_limit,
                _ => return false,
            }
        }
        false
    }

    /// After a read of lane `key` (at `read_tick`): the game keeps a gap between items, so items ahead
    /// of the read's front on the lanes it joins that the client moved itself (not read since) can't
    /// be nearer than a gap to it: they are further on than the client has them. They are moved on to
    /// a gap ahead of it, and the ones ahead of them too where they are nearer than a gap. Lanes read
    /// at or after `read_tick`, off or held lanes, input loader exits, and lanes where the items
    /// would pass the lane's wall are left alone. Without this, items the client simulated for a
    /// while hold back the items a read has just put right, and the lane is behind again by the next
    /// read.
    fn close_up(&mut self, key: i64, read_tick: u64) {
        let mut from = key;
        for _ in 0..4 {
            let Some(lane) = self.lanes.get(&from) else {
                return;
            };
            let (Some(front), Some(Join::Back(to))) = (lane.items.first().copied(), lane.join) else {
                return;
            };
            let step = lane.shape.step;
            let Some(target) = self.lanes.get_mut(&to) else {
                return;
            };
            if target.shape.step != step
                || to == key
                || target.off
                || target.held
                || target.takes_items()
                || target.last_read.is_some_and(|at| at >= read_tick)
            {
                return;
            }
            let mut bound = target.shape.length + front.pos - GAP;
            let mut new_pos = Vec::new();
            for item in target.items.iter().rev() {
                let pos = item.pos.min(bound);
                new_pos.push(pos);
                bound = pos - GAP;
            }
            new_pos.reverse();
            // Items can't be moved past the lane's wall: then nothing moves.
            if new_pos.first().is_some_and(|&pos| pos < target.front_limit) {
                return;
            }
            let mut moved = false;
            for (item, pos) in target.items.iter_mut().zip(new_pos) {
                if pos != item.pos {
                    item.pos = pos;
                    item.prev = pos;
                    moved = true;
                }
            }
            if !moved {
                return;
            }
            from = to;
        }
    }

    /// Moves the items of lane `key` that ran past its exit (a negative position) onto the lanes it
    /// joins, at the position that carries on from the exit, along the joins as far as a very late
    /// read needs. An item that has no room there stops a gap behind the last item of the lane it
    /// runs onto, on the lane before it. If that is lane `key`, it waits there with the items behind
    /// it a gap apart.
    fn run_on(&mut self, key: i64) {
        let tick = self.tick.unwrap_or(0);
        while self.lanes.get(&key).is_some_and(|lane| lane.items.first().is_some_and(|front| front.pos < 0)) {
            let front = self.lanes[&key].items[0];
            let mut from = key;
            let mut c = front.pos;
            // Lane by lane: an empty lane is run over; on one with items the item stops a gap behind
            // the last of them, and if that is past the lane's entry, on the lane before.
            let dest = loop {
                let lane = &self.lanes[&from];
                let Some(Join::Back(to)) = lane.join else {
                    break None;
                };
                let Some(target) = self.lanes.get(&to) else {
                    break None;
                };
                if target.shape.step != lane.shape.step || target.off || to == from {
                    break None;
                }
                c += target.shape.length;
                match target.items.last() {
                    Some(last) => {
                        let pos = c.max(last.pos + GAP);
                        if pos <= target.shape.length {
                            break Some((to, pos));
                        }
                        break Some((from, pos - target.shape.length));
                    }
                    None if c >= 0 => break Some((to, c)),
                    None => from = to,
                }
            };
            let (lane, pos) = dest.unwrap_or((from, 0));
            let Some(item) = self.take_front(key) else {
                break;
            };
            let (length, step) = self.lanes.get(&lane).map_or((0, 0), |l| (l.shape.length, l.shape.step));
            let pos = pos.max(0);
            if lane == key {
                // Waits at the exit (or a gap behind the join's last item).
                self.insert_item(key, 0, SimItem { pos, prev: pos, ..item });
                break;
            }
            let at = self.lanes[&lane].items.partition_point(|other| other.pos < pos);
            self.insert_item(lane, at, SimItem { pos, prev: (pos + step).min(length), ..item });
            self.moved.insert(item.uid, (lane, tick));
        }
        // What waits on the lane has the items behind it a gap apart.
        if let Some(lane) = self.lanes.get_mut(&key) {
            for i in 0..lane.items.len() {
                if lane.items[i].pos >= 0 && (i == 0 || lane.items[i - 1].pos + GAP <= lane.items[i].pos) {
                    continue;
                }
                let least = if i == 0 { 0 } else { lane.items[i - 1].pos + GAP };
                let pos = least.max(lane.items[i].pos);
                lane.items[i].pos = pos;
                lane.items[i].prev = pos;
            }
        }
    }

    /// After a read of output loader `loader` (applied from `read_tick`): drops the client items it
    /// made that have moved onto another lane since `read_tick`. They were on the loader at `read_tick`,
    /// so the read holds the game's versions of them on the loader, and the client's copies would be
    /// duplicates. Items moved before `read_tick` were not on the loader then, and stay.
    fn drop_handed_on(&mut self, loader: i64, read_tick: u64) {
        let made: Vec<u64> = self.made.iter().filter(|&(_, &lane)| lane == loader).map(|(&uid, _)| uid).collect();
        for uid in made {
            let Some(&(_, at)) = self.moved.get(&uid) else {
                continue;
            };
            if at > read_tick && self.where_uid.get(&uid).is_some_and(|&on| on != loader) {
                self.remove_elsewhere(loader, uid);
            }
        }
    }

    /// Queues a message for `tick`, unless it is more than `MAX_CATCH_UP` ticks ahead of a known
    /// tick (it would be dropped at the next catch-up anyway).
    fn queue(&mut self, tick: u64, pending: Pending) {
        if self.tick.is_some_and(|now| tick > now + MAX_CATCH_UP) {
            return;
        }
        self.pending.entry(tick).or_default().push(pending);
    }

    /// After a read or wall applied at `t` (on time or late): drops the lane's history from `t` on,
    /// and records its summary now. Checks for the ticks in between then find nothing.
    fn restate(&mut self, key: i64, t: u64) {
        let Some(now) = self.tick else {
            return;
        };
        if let Some(lane) = self.lanes.get_mut(&key) {
            while lane.history.back().is_some_and(|(ht, ..)| *ht >= t) {
                lane.history.pop_back();
            }
            lane.history.push_back(history_entry(now, &lane.items));
        }
    }

    /// Sets a lane's wall and moves its front item to it. Only a lane leading out has a wall.
    fn apply_wall(&mut self, key: i64, uid: u64, pos: i32) {
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        // An input loader takes its items at the exit, so a wall there doesn't hold them.
        if lane.shape.next >= 0 || lane.takes_items() {
            return;
        }
        lane.front_limit = pos;
        if let Some(item) = lane.items.iter_mut().find(|item| item.uid == uid) {
            item.pos = pos;
            item.prev = pos;
        }
    }

    /// Compares a drift check with the lane's summary on `t`, asking for a re-read when they differ.
    fn compare(&mut self, key: i64, t: u64, summary: Summary) {
        let Some(lane) = self.lanes.get(&key) else {
            return;
        };
        let Some(&(_, sim, _, _)) = lane.history.iter().find(|(ht, ..)| *ht == t) else {
            return;
        };
        if disagrees(sim, summary) {
            self.rereads.insert(key);
        }
    }

    /// Compares a packed lane's check with its front and back item ids on `t`, asking for a re-read
    /// when either differs.
    fn compare_packed(&mut self, key: i64, t: u64, front_uid: u64, back_uid: u64) {
        let Some(lane) = self.lanes.get(&key) else {
            return;
        };
        let Some(&(_, _, front, back)) = lane.history.iter().find(|(ht, ..)| *ht == t) else {
            return;
        };
        // Items the client put on an output loader have ids of their own: they can't be compared.
        if is_client(front) || is_client(back) {
            return;
        }
        if front != front_uid || back != back_uid {
            self.rereads.insert(key);
        }
    }

    /// Simulates one tick: moves, hands on, applies the messages for it, then records summaries.
    fn step(&mut self, t: u64) {
        self.drain_loaders();
        let chains = std::mem::take(&mut self.chains);
        for chain in &chains {
            self.move_chain(chain);
        }
        self.chains = chains;
        self.fill_loaders();
        self.hand_on();
        let due = self.pending.remove(&t).unwrap_or_default();
        let mut checks = Vec::new();
        let mut packed = Vec::new();
        for pending in due {
            match pending {
                Pending::Items(key, items) => self.apply_read(key, items, 0),
                Pending::Wall(key, uid, pos) => self.apply_wall(key, uid, pos),
                Pending::Check(key, summary) => checks.push((key, summary)),
                Pending::Packed(key, front, back) => packed.push((key, front, back)),
            }
        }
        for (&key, lane) in self.lanes.iter_mut() {
            if matches!(lane.shape.kind, 5 | 6) && lane.items.iter().any(|item| item.pos != item.prev) {
                self.splitter_moved.insert(unit_of(key), t);
            }
            lane.history.push_back(history_entry(t, &lane.items));
            while lane.history.len() > HISTORY {
                lane.history.pop_front();
            }
        }
        // Checks come after the summaries, so this tick's own summary is there to compare with.
        for (key, summary) in checks {
            self.compare(key, t, summary);
        }
        for (key, front, back) in packed {
            self.compare_packed(key, t, front, back);
        }
    }

    /// Takes the front item off each input loader lane that is active and whose front item is at its
    /// exit: the loader's container takes it, one tick after it arrives (the game takes it then too).
    fn drain_loaders(&mut self) {
        for i in 0..self.order.len() {
            let key = self.order[i];
            let Some(lane) = self.lanes.get(&key) else {
                continue;
            };
            if lane.off || !lane.takes_items() {
                continue;
            }
            if lane.items.first().is_some_and(|item| item.pos <= 0) {
                // Recorded as taken, as `take_item` does: a late read that still lists it doesn't put it back.
                if let Some(item) = self.take_front(key) {
                    self.moved.insert(item.uid, (TAKEN, self.tick.unwrap_or(0)));
                }
            }
        }
    }

    /// Puts an item on each active output loader lane that has room: at its entry when it is empty,
    /// else a gap behind its back item. The items are the client's own (`CLIENT_UID`), and a read
    /// replaces them.
    fn fill_loaders(&mut self) {
        for i in 0..self.order.len() {
            let key = self.order[i];
            let Some(lane) = self.lanes.get(&key) else {
                continue;
            };
            if lane.off || !lane.makes_items() {
                continue;
            }
            let Some(loader) = lane.loader else {
                continue;
            };
            let length = lane.shape.length;
            let pos = match lane.items.last() {
                None => length,
                Some(back) if back.pos + GAP <= length => back.pos + GAP,
                Some(_) => continue,
            };
            self.client_items += 1;
            let uid = CLIENT_UID | self.client_items;
            let at = lane.items.len();
            let item = SimItem { uid, item: loader.item, pos, stack: loader.stack, prev: pos };
            self.insert_item(key, at, item);
            self.made.insert(uid, key);
            self.moved.insert(uid, (key, self.tick.unwrap_or(0)));
        }
    }

    /// Moves the front items of the splitter inputs onto their outputs (see `hand_on_split`). They
    /// go first, in (unit, side) order, and within a side the priority input half first.
    fn hand_on_splitters(&mut self) {
        let mut inputs: Vec<(u64, u8, u8, i64)> = Vec::new();
        for &key in &self.order {
            let Some(lane) = self.lanes.get(&key) else {
                continue;
            };
            let Some(Join::Split { unit, side, half }) = lane.join else {
                continue;
            };
            if lane.off || lane.held || lane.shape.next < 0 {
                continue;
            }
            let priority_half = u8::from(lane.shape.extra % 3 == 2);
            inputs.push((unit, side, u8::from(half != priority_half), key));
        }
        inputs.sort_unstable();
        for (unit, side, _, key) in inputs {
            self.hand_on_split(unit, side, key);
        }
    }

    /// Moves a splitter input's front item, if it is at the exit, onto the first candidate output
    /// with room. The candidates come from a hint, the filter, the output priority, or else the
    /// alternation of the two outputs.
    fn hand_on_split(&mut self, unit: u64, side: u8, key: i64) {
        if !self.cross_split(unit, side, key) {
            self.hold_at_exit(key);
        }
    }

    /// Puts a splitter input's front item back at its exit when it has run past it (see `move_chain`)
    /// and did not cross: the items behind it are kept a gap behind it again.
    fn hold_at_exit(&mut self, key: i64) {
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        if lane.items.first().is_none_or(|front| front.pos >= 0) {
            return;
        }
        lane.items[0].pos = 0;
        for i in 1..lane.items.len() {
            let least = lane.items[i - 1].pos + GAP;
            if lane.items[i].pos < least {
                lane.items[i].pos = least;
                lane.items[i].prev = least;
            }
        }
    }

    /// `hand_on_split`'s work: whether the front item crossed, or was not due to (false: it is held).
    fn cross_split(&mut self, unit: u64, side: u8, key: i64) -> bool {
        let Some(lane) = self.lanes.get(&key) else {
            return true;
        };
        let Some(front) = lane.items.first().copied() else {
            return true;
        };
        if front.pos > 0 {
            return true;
        }
        let extra = lane.shape.extra;
        let out_priority = (extra / 3) % 3;
        let filter = extra / 9;
        let out_half = u8::from(out_priority == 2);
        let other = 1 - out_half;
        let lane_split = self.is_lane_splitter(unit);
        // A lane splitter has only half 0, so a hint for half 1 is ignored.
        let hinted = self.hinted.get(&front.uid).map(|&(half, _)| half).filter(|&half| !lane_split || half == 0);
        // An alternating side sends nothing across until the game has shown its alternation: the
        // item waits at the exit, and the reads put it on an output. The client asks the bridge for
        // the side's hints, again every `ASK_EVERY` ticks while it stays unknown.
        let alternates = hinted.is_none() && filter == 0 && out_priority == 0 && !lane_split;
        if alternates && !self.known.contains(&(unit, side)) {
            let now = self.tick.unwrap_or(0);
            if self.asked.get(&(unit, side)).is_none_or(|&at| now >= at + ASK_EVERY) {
                self.asked.insert((unit, side), now);
                self.asks.push((unit, side));
            }
            return false;
        }
        let toggle = self.toggle.get(&(unit, side)).copied().unwrap_or(0);
        let candidates = if let Some(half) = hinted {
            vec![half]
        } else if filter != 0 {
            if i64::from(front.item) == filter { vec![out_half] } else { vec![other] }
        } else if out_priority != 0 {
            vec![out_half, other]
        } else {
            vec![toggle, 1 - toggle]
        };
        // A lane splitter's output lane is the same for either half (see `split_output`), so both
        // candidates reach it: a filter or priority that names half 1 doesn't leave the item waiting.
        let Some(half) =
            candidates.into_iter().find(|&half| self.can_take(split_output(unit, side, half, lane_split), front.prev))
        else {
            return false;
        };
        let out = split_output(unit, side, half, lane_split);
        let Some(item) = self.take_front(key) else {
            return false;
        };
        if let Some(target) = self.lanes.get(&out) {
            let at = target.items.len();
            let pos = split_entry(front.prev, target.shape.length);
            let prev = (pos + target.shape.step).min(target.shape.length);
            self.insert_item(out, at, SimItem { pos, prev, ..item });
            self.moved.insert(item.uid, (out, self.tick.unwrap_or(0)));
        }
        if hinted.is_some() {
            self.hinted.remove(&front.uid);
        }
        if filter == 0 && out_priority == 0 {
            self.toggle.insert((unit, side), 1 - half);
            if !lane_split {
                self.crossed.insert(front.uid, (unit, side, half, self.tick.unwrap_or(0)));
                // A hint sent this item across an alternating side, so the game has shown its
                // alternation (a filter or priority's crossing shows nothing of it).
                if hinted.is_some() {
                    self.known.insert((unit, side));
                    self.asked.remove(&(unit, side));
                }
            }
        }
        true
    }

    /// Item `uid` was seen on output `half` of its splitter side (a hint or a read). The game
    /// alternates a side's items between the outputs, but where it starts is not known: when an item
    /// that the toggle sent the other way shows up, the toggle was out of step, so it is turned
    /// around for the items to come. Items sent before the last turning say nothing new.
    fn learn_half(&mut self, uid: u64, half: u8) {
        let Some(&(unit, side, chosen, tick)) = self.crossed.get(&uid) else {
            return;
        };
        if chosen == half || self.learned.get(&(unit, side)).is_some_and(|&at| tick <= at) {
            return;
        }
        let toggle = self.toggle.get(&(unit, side)).copied().unwrap_or(0);
        self.toggle.insert((unit, side), 1 - toggle);
        self.learned.insert((unit, side), self.tick.unwrap_or(tick));
    }

    /// Whether item `uid` is on a splitter's output lane (kind 6).
    fn on_splitter_output(&self, uid: u64) -> bool {
        self.where_uid.get(&uid).and_then(|key| self.lanes.get(key)).is_some_and(|lane| lane.shape.kind == 6)
    }

    /// Whether item `uid` is on a splitter output (kind 6) of unit `unit`.
    fn on_output_of_unit(&self, uid: u64, unit: u64) -> bool {
        self.where_uid
            .get(&uid)
            .and_then(|key| self.lanes.get(key))
            .is_some_and(|lane| lane.shape.kind == 6 && unit_of(lane.shape.key) == unit)
    }

    /// Whether a splitter output can take an item that was `prev` from its exit the tick before: it
    /// is a loaded output lane (kind 6) and the item's entry (`split_entry`) is a gap clear of the
    /// lane's last item. An output that isn't loaded yet takes nothing.
    fn can_take(&self, key: i64, prev: i32) -> bool {
        self.lanes.get(&key).is_some_and(|lane| {
            let entry = split_entry(prev, lane.shape.length);
            lane.shape.kind == 6 && lane.items.last().is_none_or(|last| last.pos + GAP <= entry)
        })
    }

    /// Whether a splitter is a lane splitter: its unit has an output lane (kind 6) on line 3 or 4.
    /// A full splitter's lines 3 and 4 are inputs (kind 5).
    fn is_lane_splitter(&self, unit: u64) -> bool {
        let base = unit as i64 * 8;
        [3, 4].iter().any(|&line| self.lanes.get(&(base + line)).is_some_and(|lane| lane.shape.kind == 6))
    }

    /// Moves the front item of each lane with a join onto the lane it feeds, when there is room.
    /// Splitter inputs go first (see `hand_on_splitters`).
    fn hand_on(&mut self) {
        self.hand_on_splitters();
        for i in 0..self.order.len() {
            let key = self.order[i];
            let Some(lane) = self.lanes.get(&key) else {
                continue;
            };
            if lane.off || lane.shape.next < 0 {
                continue;
            }
            let Some(join) = lane.join else {
                continue;
            };
            // A lane that follows another moves with its chain (see `move_chain`).
            if lane.follows && matches!(join, Join::Back(_)) {
                continue;
            }
            let Some(front) = lane.items.first().copied() else {
                continue;
            };
            if front.pos != 0 {
                continue;
            }
            match join {
                Join::Back(k) => {
                    let Some(target) = self.lanes.get(&k) else {
                        continue;
                    };
                    let (length, step) = (target.shape.length, target.shape.step);
                    // An item that landed exactly on the exit this tick stays there for it, and
                    // hands on next tick, as the game's does.
                    if lane.shape.step > 0 && front.prev == lane.shape.step {
                        continue;
                    }
                    // What was left of the source's step, in the target's step (a full step when the
                    // item waited at the exit).
                    let left = if lane.shape.step > 0 {
                        (i64::from(front.prev) * i64::from(step) / i64::from(lane.shape.step)) as i32
                    } else {
                        0
                    };
                    let pos = (length - step + left).clamp(0, length);
                    if target.items.last().is_some_and(|last| last.pos + GAP > pos) {
                        continue;
                    }
                    let at = target.items.len();
                    let Some(item) = self.take_front(key) else {
                        continue;
                    };
                    // The item carries on along the new lane with what it had left of this tick's
                    // step: item positions on joined belts go on as one, as the game's do.
                    self.insert_item(k, at, SimItem { pos, prev: (pos + step).min(length), ..item });
                    self.moved.insert(item.uid, (k, self.tick.unwrap_or(0)));
                }
                Join::Side(k, p) => {
                    let clear = self
                        .lanes
                        .get(&k)
                        .is_some_and(|target| target.items.iter().all(|other| (other.pos - p).abs() >= GAP));
                    if !clear {
                        continue;
                    }
                    let Some(item) = self.take_front(key) else {
                        continue;
                    };
                    let at = self.lanes.get(&k).map_or(0, |target| target.items.partition_point(|other| other.pos < p));
                    self.insert_item(k, at, SimItem { pos: p, prev: p, ..item });
                    self.moved.insert(item.uid, (k, self.tick.unwrap_or(0)));
                }
                // Splitter inputs were handled first (see `hand_on_splitters`).
                Join::Split { .. } => continue,
            }
        }
    }

    /// Removes and returns a lane's front item.
    fn take_front(&mut self, key: i64) -> Option<SimItem> {
        let lane = self.lanes.get_mut(&key)?;
        if lane.items.is_empty() {
            return None;
        }
        let item = lane.items.remove(0);
        self.unrecord(key, item.uid);
        Some(item)
    }

    /// Adds an item to a lane at `index` (in front-first order) and records that it is on the lane.
    /// Does nothing when the lane is gone.
    fn insert_item(&mut self, key: i64, index: usize, item: SimItem) {
        let Some(lane) = self.lanes.get_mut(&key) else {
            return;
        };
        lane.items.insert(index, item);
        self.where_uid.insert(item.uid, key);
    }

    /// Forgets that item `uid` is on lane `key`, if the index says it is there.
    fn unrecord(&mut self, key: i64, uid: u64) {
        if self.where_uid.get(&uid) == Some(&key) {
            self.where_uid.remove(&uid);
        }
    }

    /// Takes item `uid` off the lane the index has it on, when that is not lane `key`.
    fn remove_elsewhere(&mut self, key: i64, uid: u64) {
        let Some(&other) = self.where_uid.get(&uid) else {
            return;
        };
        if other == key {
            return;
        }
        if let Some(lane) = self.lanes.get_mut(&other) {
            lane.items.retain(|item| item.uid != uid);
        }
        self.where_uid.remove(&uid);
    }

    /// Checks that the index matches the lanes: each item is recorded on its own lane, each record
    /// is an item on that lane, and no item is on two lanes or twice on one.
    #[cfg(test)]
    fn check_index(&self) {
        let mut count = 0;
        for (&key, lane) in &self.lanes {
            for item in &lane.items {
                count += 1;
                assert_eq!(self.where_uid.get(&item.uid), Some(&key), "item {} is not indexed on lane {key}", item.uid);
            }
        }
        for (&uid, &key) in &self.where_uid {
            let on_lane = self.lanes.get(&key).is_some_and(|lane| lane.items.iter().any(|item| item.uid == uid));
            assert!(on_lane, "index has item {uid} on lane {key}, which does not hold it");
        }
        assert_eq!(count, self.where_uid.len(), "an item is on two lanes, or twice on one");
    }

    /// Works out every lane's join, from the lanes around it.
    fn compute_joins(&mut self) {
        let grid = JoinGrid::new(self);
        let joins: Vec<(i64, Option<Join>)> = self.order.iter().map(|&key| (key, self.join_for(key, &grid))).collect();
        for (key, join) in joins {
            if let Some(lane) = self.lanes.get_mut(&key) {
                lane.join = join;
            }
        }
        self.joins_dirty = false;
        self.build_chains();
    }

    /// Works out the chains from the joins (see `chains`). A lane `b` follows `a` when `b` joins
    /// back into `a`, they have the same step, neither is off, and `b` is the smallest-keyed lane
    /// to do so. A ring has no head: it is cut at the first of its lanes reached (in key order, once
    /// the heads' chains are walked), which is not always its smallest key.
    fn build_chains(&mut self) {
        let mut follower: HashMap<i64, i64> = HashMap::new();
        for &key in &self.order {
            let lane = &self.lanes[&key];
            let Some(Join::Back(a)) = lane.join else {
                continue;
            };
            let Some(target) = self.lanes.get(&a) else {
                continue;
            };
            if lane.off || target.off || lane.shape.step != target.shape.step || a == key {
                continue;
            }
            follower.entry(a).or_insert(key);
        }
        let followers: BTreeSet<i64> = follower.values().copied().collect();
        let mut chains: Vec<Vec<i64>> = Vec::new();
        let mut seen: BTreeSet<i64> = BTreeSet::new();
        let mut starts: Vec<i64> = self.order.iter().copied().filter(|key| !followers.contains(key)).collect();
        // Lanes of a ring come after the heads, smallest key first.
        let mut pass = 0;
        loop {
            for &head in &starts {
                if seen.contains(&head) {
                    continue;
                }
                let mut chain = vec![head];
                seen.insert(head);
                while let Some(&next) = follower.get(chain.last().unwrap()) {
                    if !seen.insert(next) {
                        break;
                    }
                    chain.push(next);
                }
                chains.push(chain);
            }
            if pass > 0 {
                break;
            }
            starts = self.order.iter().copied().filter(|key| !seen.contains(key)).collect();
            if starts.is_empty() {
                break;
            }
            // Each ring's smallest key is first in `starts`; the walk marks the rest of its ring.
            pass += 1;
        }
        let heads: BTreeSet<i64> = chains.iter().map(|chain| chain[0]).collect();
        for (&key, lane) in self.lanes.iter_mut() {
            lane.follows = !heads.contains(&key);
        }
        self.chains = chains;
        self.chains_dirty = false;
    }

    /// Moves one chain's items a tick, as one run of positions along its lanes. An item moves at the
    /// chain's step but stops a gap behind the item in front (the head's front item stops at the
    /// head's front limit). An item that moves past its lane's exit goes onto the lane ahead.
    fn move_chain(&mut self, chain: &[i64]) {
        let Some(head) = self.lanes.get(&chain[0]) else {
            return;
        };
        if head.off {
            return;
        }
        let step = head.shape.step;
        // A splitter input's front item runs on past its exit when it crosses (as the game's does), so
        // the items behind it keep moving as if it were gone. `hand_on_split` settles an item that
        // can't cross, back at the exit.
        let crosses = !head.held && matches!(head.join, Some(Join::Split { .. }));
        let mut limit = if crosses { -step } else { head.front_limit };
        let mut offsets = Vec::with_capacity(chain.len());
        let mut length_sum = 0;
        for key in chain {
            offsets.push(length_sum);
            length_sum += self.lanes[key].shape.length;
        }
        // (lane index, item index, new lane index, new pos) of items that change lane.
        let mut crossers: Vec<(usize, usize, usize, i32)> = Vec::new();
        for (li, key) in chain.iter().enumerate() {
            let Some(lane) = self.lanes.get_mut(key) else {
                continue;
            };
            for (i, item) in lane.items.iter_mut().enumerate() {
                item.prev = item.pos;
                let c = offsets[li] + item.pos;
                let new = (c - step).max(limit);
                if new < c {
                    let to = offsets.partition_point(|&offset| offset <= new).saturating_sub(1);
                    if to == li {
                        item.pos = new - offsets[li];
                    } else {
                        crossers.push((li, i, to, new - offsets[to]));
                    }
                    limit = new + GAP;
                } else {
                    limit = c + GAP;
                }
            }
        }
        if crossers.is_empty() {
            return;
        }
        let tick = self.tick.unwrap_or(0);
        let mut arrivals = Vec::with_capacity(crossers.len());
        for &(li, i, to, pos) in &crossers {
            let item = self.lanes[&chain[li]].items[i];
            let length = self.lanes[&chain[to]].shape.length;
            arrivals.push((to, SimItem { pos, prev: (pos + step).min(length), ..item }));
        }
        for (li, key) in chain.iter().enumerate() {
            let gone: Vec<usize> = crossers.iter().filter(|c| c.0 == li).map(|c| c.1).collect();
            if gone.is_empty() {
                continue;
            }
            let mut index = 0;
            if let Some(lane) = self.lanes.get_mut(key) {
                lane.items.retain(|_| {
                    index += 1;
                    !gone.contains(&(index - 1))
                });
            }
        }
        for (to, item) in arrivals {
            let key = chain[to];
            let at = self.lanes[&key].items.partition_point(|other| other.pos < item.pos);
            self.insert_item(key, at, item);
            self.moved.insert(item.uid, (key, tick));
        }
    }

    /// The join of one lane: the lane it feeds, or the one it side-loads onto. Only the lanes in
    /// the cells round its exit are looked at (see `JoinGrid`).
    fn join_for(&self, key: i64, grid: &JoinGrid) -> Option<Join> {
        let a = &self.lanes.get(&key)?.shape;
        if a.next > 0 {
            return self.lanes.contains_key(&a.next).then_some(Join::Back(a.next));
        }
        if a.next < 0 || a.kind == 4 {
            return None;
        }
        if a.kind == 5 {
            // Lines 1-2 are half 0, 3-4 half 1; the side is the line's parity.
            let line = line_of(a.key);
            return Some(Join::Split {
                unit: unit_of(a.key),
                side: ((line - 1) % 2) as u8,
                half: ((line - 1) / 2) as u8,
            });
        }
        let exit = point(a.points[0]);
        let unit = unit_of(a.key);
        let (cx, cy) = cell_of(exit);
        let mut entries = Vec::new();
        let mut lines = Vec::new();
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                if let Some(keys) = grid.entries.get(&(x, y)) {
                    entries.extend_from_slice(keys);
                }
                if let Some(keys) = grid.lines.get(&(x, y)) {
                    lines.extend_from_slice(keys);
                }
            }
        }
        // Ascending key order, so ties go to the smaller key.
        entries.sort_unstable();
        entries.dedup();
        lines.sort_unstable();
        lines.dedup();

        let mut back: Option<(f64, i64)> = None;
        for &k in &entries {
            let b = &self.lanes[&k].shape;
            if unit_of(b.key) == unit {
                continue;
            }
            let d = dist(point(b.points[2]), exit);
            if d <= JOIN_ENTRY && back.is_none_or(|(best, _)| d < best) {
                back = Some((d, k));
            }
        }
        if let Some((_, k)) = back {
            return Some(Join::Back(k));
        }

        // The way the lane runs at its exit: a side-load lands ahead of the exit, never behind it
        // (a loader's exit is within reach of the end of the belt that feeds it).
        let middle = point(a.points[1]);
        let way = if dist(exit, middle) > 0.0 { middle } else { point(a.points[2]) };
        let way = [exit[0] - way[0], exit[1] - way[1]];
        let mut side: Option<(f64, i64, i32)> = None;
        for &k in &lines {
            let b = &self.lanes[&k].shape;
            if unit_of(b.key) == unit {
                continue;
            }
            let (d, p) = nearest_on_lane(b, exit);
            let at = lane_point(b, f64::from(p));
            let ahead = (at[0] - exit[0]) * way[0] + (at[1] - exit[1]) * way[1];
            if d <= JOIN_SIDE && ahead > 0.0 && side.is_none_or(|(best, _, _)| d < best) {
                side = Some((d, k, p));
            }
        }
        side.map(|(_, k, p)| Join::Side(k, p))
    }
}

/// Lanes binned by the tile they are in, so a lane's joins are looked for near its exit only.
/// `entries` holds each lane's entry point (for a join into it); `lines` holds the straight and
/// curved lanes, in every cell their two segments reach within `JOIN_SIDE` (for side-loading).
/// Both limits are under one tile, so the cells round a point are enough.
struct JoinGrid {
    entries: HashMap<(i64, i64), Vec<i64>>,
    lines: HashMap<(i64, i64), Vec<i64>>,
}

impl JoinGrid {
    /// Bins every lane of `sim`. Lanes come in key order, so each cell lists its keys in order.
    fn new(sim: &BeltSim) -> JoinGrid {
        let mut grid = JoinGrid { entries: HashMap::new(), lines: HashMap::new() };
        for &k in &sim.order {
            let b = &sim.lanes[&k].shape;
            if b.kind != 4 {
                grid.entries.entry(cell_of(point(b.points[2]))).or_default().push(k);
            }
            if b.kind == 1 || b.kind == 2 {
                let [exit, middle, entry] = b.points.map(point);
                let reach = JOIN_SIDE;
                let min = [exit[0].min(middle[0]).min(entry[0]) - reach, exit[1].min(middle[1]).min(entry[1]) - reach];
                let max = [exit[0].max(middle[0]).max(entry[0]) + reach, exit[1].max(middle[1]).max(entry[1]) + reach];
                let (x0, y0) = cell_of(min);
                let (x1, y1) = cell_of(max);
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        grid.lines.entry((x, y)).or_default().push(k);
                    }
                }
            }
        }
        grid
    }
}

/// The tile cell (`TILE` units square) that a map point is in.
fn cell_of(p: [f64; 2]) -> (i64, i64) {
    ((p[0] / TILE).floor() as i64, (p[1] / TILE).floor() as i64)
}

/// Moves a lane's items one tick, unless it is off. Each item moves at the lane's speed, but
/// stops a gap behind the item in front (the front item stops at the lane's front limit).
fn move_lane(lane: &mut Lane) {
    if lane.off {
        return;
    }
    let step = lane.shape.step;
    for item in lane.items.iter_mut() {
        item.prev = item.pos;
    }
    for i in 0..lane.items.len() {
        let limit = if i == 0 { lane.front_limit } else { lane.items[i - 1].pos + GAP };
        let item = &mut lane.items[i];
        let new = (item.pos - step).max(limit);
        if new < item.pos {
            item.pos = new;
        }
    }
}

/// Whether an item id is one the client made (see `CLIENT_UID`).
fn is_client(uid: u64) -> bool {
    uid & CLIENT_UID != 0
}

/// A lane's summary: its count and its front and back positions.
fn summary(items: &[SimItem]) -> Summary {
    match (items.first(), items.last()) {
        (Some(front), Some(back)) => Summary { count: items.len() as u32, front: front.pos, back: back.pos },
        _ => Summary { count: 0, front: -1, back: -1 },
    }
}

/// Whether a drift check disagrees with the simulation: the counts differ, or an end is more
/// than `DRIFT` away.
fn disagrees(sim: Summary, read: Summary) -> bool {
    sim.count != read.count || (sim.front - read.front).abs() > DRIFT || (sim.back - read.back).abs() > DRIFT
}

/// Where an item that was `prev` from its exit the tick before goes onto a splitter's output lane of
/// `length`: `SPLIT_ENTRY` further, kept on the lane.
fn split_entry(prev: i32, length: i32) -> i32 {
    (prev + SPLIT_ENTRY).clamp(0, length)
}

/// A belt unit's number, from a lane key (unit x 8 + line, lines 1 to 8).
fn unit_of(key: i64) -> u64 {
    (key - 1).div_euclid(8) as u64
}

/// A lane's line index (1 to 8), from its key.
fn line_of(key: i64) -> i64 {
    (key - 1).rem_euclid(8) + 1
}

/// The output lane of a splitter's side and half: lines 5 + 2 × half + side, or for a lane
/// splitter (one half) lines 3 + side.
fn split_output(unit: u64, side: u8, half: u8, lane_split: bool) -> i64 {
    let base = unit as i64 * 8;
    if lane_split { base + 3 + i64::from(side) } else { base + 5 + 2 * i64::from(half) + i64::from(side) }
}

/// A lane's history entry for `tick`: its summary, and its front and back items' ids (0 when empty).
fn history_entry(tick: u64, items: &[SimItem]) -> (u64, Summary, u64, u64) {
    let front = items.first().map_or(0, |item| item.uid);
    let back = items.last().map_or(0, |item| item.uid);
    (tick, summary(items), front, back)
}

/// A line position's place on the map (1/256 tile): along exit → middle for the first half,
/// middle → entry for the second.
pub fn lane_point(shape: &LaneShape, pos: f64) -> [f64; 2] {
    let length = f64::from(shape.length);
    let pos = pos.max(0.0).min(length);
    let half = length / 2.0;
    let [exit, middle, entry] = shape.points.map(point);
    if pos <= half {
        lerp(exit, middle, ratio(pos, half))
    } else {
        lerp(middle, entry, ratio(pos - half, length - half))
    }
}

/// A map point as floats.
fn point(p: [i64; 2]) -> [f64; 2] {
    [p[0] as f64, p[1] as f64]
}

/// The distance between two points.
fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// `a` to `b` by `t`.
fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// `a / b`, or 0 when `b` is not positive.
fn ratio(a: f64, b: f64) -> f64 {
    if b > 0.0 { a / b } else { 0.0 }
}

/// The distance from `p` to the segment `a`-`b`, and the fraction along it (0 at `a`).
fn project(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (dist(p, [a[0] + dx * t, a[1] + dy * t]), t)
}

/// How far a lane is from `p`, and the line position of the nearest point on it, by its two
/// segments (exit to middle, middle to entry).
fn nearest_on_lane(lane: &LaneShape, p: [f64; 2]) -> (f64, i32) {
    let length = f64::from(lane.length);
    let half = length / 2.0;
    let [exit, middle, entry] = lane.points.map(point);
    let (d1, t1) = project(p, exit, middle);
    let (d2, t2) = project(p, middle, entry);
    if d1 <= d2 { (d1, (half * t1).round() as i32) } else { (d2, (half + (length - half) * t2).round() as i32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight lane east of length 256 from `x0` at `y = 128`, in unit `unit` on line `line`.
    fn east(unit: i64, line: i64, x0: i64, next: i64) -> LaneShape {
        LaneShape {
            key: unit * 8 + line,
            kind: 1,
            length: 256,
            step: 8,
            points: [[x0 + 256, 128], [x0 + 128, 128], [x0, 128]],
            extra: 0,
            next,
        }
    }

    /// A straight lane east of length 256 from `x0` at height `y`, in unit `unit` on line `line`.
    fn east_at(unit: i64, line: i64, x0: i64, y: i64, next: i64) -> LaneShape {
        LaneShape {
            key: unit * 8 + line,
            kind: 1,
            length: 256,
            step: 8,
            points: [[x0 + 256, y], [x0 + 128, y], [x0, y]],
            extra: 0,
            next,
        }
    }

    /// A straight lane south through `x` from `y = 0` (entry) to `y = 256` (exit).
    fn south(unit: i64, line: i64, x: i64, next: i64) -> LaneShape {
        LaneShape {
            key: unit * 8 + line,
            kind: 1,
            length: 256,
            step: 8,
            points: [[x, 256], [x, 128], [x, 0]],
            extra: 0,
            next,
        }
    }

    /// The positions of a lane's items, front first.
    fn positions(sim: &BeltSim, key: i64) -> Vec<i32> {
        sim.lane_items(key).unwrap().iter().map(|item| item.pos).collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn items_under_the_ground_are_not_drawn() {
        let mut sim = BeltSim::default();
        sim.set_shape(LaneShape { kind: 4, ..east(1, 3, 0, 0) });
        sim.check_index();
        sim.set_shape(east(2, 1, 512, 0));
        sim.check_index();
        sim.set_items(11, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_items(17, 0, &[(2, 5, 100, 1)]);
        sim.check_index();
        let mut out = Vec::new();
        sim.items(0.0, &mut out);
        assert_eq!(out.iter().map(|d| d.uid).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn lane_point_runs_from_exit_to_entry() {
        let lane = east(1, 1, 0, 0);
        assert_eq!(lane_point(&lane, 128.0), [128.0, 128.0]);
        assert_eq!(lane_point(&lane, 0.0), [256.0, 128.0]);
        assert_eq!(lane_point(&lane, 256.0), [0.0, 128.0]);
        assert_eq!(lane_point(&lane, 999.0), [0.0, 128.0]);
    }

    #[test]
    fn zero_length_lane_is_its_exit() {
        let mut lane = east(1, 1, 0, 0);
        lane.length = 0;
        assert_eq!(lane_point(&lane, 5.0), [256.0, 128.0]);
    }

    #[test]
    fn item_moves_at_the_lane_step() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![60]);
    }

    #[test]
    fn items_keep_a_gap() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1), (2, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(10);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0, GAP]);
    }

    #[test]
    fn item_hands_on_to_the_lane_it_feeds() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_shape(east(2, 1, 256, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), Vec::<i32>::new());
        // The item waited at the exit, so it has moved a full step on its new lane already.
        assert_eq!(positions(&sim, 17), vec![248]);
        sim.advance_to(2);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![240]);
    }

    #[test]
    fn item_carries_what_is_left_of_its_step_onto_the_next_lane() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        // 3 from the exit, it crosses with 5 of its 8 left: the belts' item positions go on as one.
        sim.set_items(9, 0, &[(1, 5, 3, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![256 - 5]);
    }

    /// Lane 9 feeding lane 17, which has the given length and step and an item at `last`.
    fn hand_on_pair(length: i32, step: i32, last: Option<i32>, prev: i32) -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(LaneShape { length, step, ..east(2, 1, 256, 0) });
        if let Some(pos) = last {
            sim.set_items(17, 0, &[(9, 5, pos, 1)]);
        }
        sim.set_items(9, 0, &[(1, 5, prev, 1)]);
        sim.advance_to(1);
        sim.check_index();
        sim
    }

    #[test]
    fn hand_on_is_refused_when_the_item_would_land_within_a_gap_of_the_last() {
        // The last item is at 192 after its step; the new one would land at 248, 56 from it.
        let sim = hand_on_pair(256, 8, Some(256 - GAP + 8), 0);
        assert_eq!(uids(&sim, 9), vec![1]);
        assert_eq!(uids(&sim, 17), vec![9]);
        // A last item at 184 after its step leaves exactly a gap: it goes.
        let sim = hand_on_pair(256, 8, Some(256 - GAP), 0);
        assert!(uids(&sim, 9).is_empty());
        assert_eq!(positions(&sim, 17), vec![256 - GAP - 8, 248]);
    }

    #[test]
    fn hand_on_to_a_lane_shorter_than_a_step_lands_at_its_exit() {
        let sim = hand_on_pair(4, 8, None, 0);
        assert_eq!(positions(&sim, 17), vec![0]);
    }

    #[test]
    fn hand_on_scales_what_is_left_of_the_step_to_the_next_lanes_step() {
        // 3 of the source's 8 left is 6 of a target step of 16.
        let sim = hand_on_pair(256, 16, None, 3);
        assert_eq!(positions(&sim, 17), vec![256 - 16 + 6]);
    }

    #[test]
    fn item_waits_when_the_next_lane_is_full() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_shape(east(2, 1, 256, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.set_items(17, 0, &[(2, 5, 210, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0]);
        assert_eq!(positions(&sim, 17), vec![202]);
    }

    #[test]
    fn lane_leading_out_stops_its_items() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 200, 1)]);
        sim.check_index();
        sim.advance_to(100);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![40, 104]);
    }

    #[test]
    fn wall_moves_the_front_item_and_its_limit() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 200, 1)]);
        sim.check_index();
        sim.advance_to(100);
        sim.check_index();
        sim.set_wall(9, 100, 1, 20);
        sim.check_index();
        sim.advance_to(110);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![20, 84]);
    }

    #[test]
    fn side_loads_onto_a_lane_it_runs_past() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 64, 0));
        sim.check_index();
        sim.set_shape(south(3, 1, 384, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), Vec::<i32>::new());
        assert_eq!(positions(&sim, 25), vec![128]);
    }

    #[test]
    fn a_lane_never_side_loads_behind_its_exit() {
        // A loader's half-tile lane east of a belt's end: the belt feeds it, and its exit is half a
        // tile past the belt's exit, where the belt's nearest point is behind it.
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(LaneShape {
            key: 3 * 8 + 1,
            kind: 7,
            length: 128,
            step: 8,
            points: [[384, 128], [320, 128], [256, 128]],
            extra: 0,
            next: 0,
        });
        sim.set_items(25, 0, &[(1, 5, 0, 1)]);
        sim.advance_to(1);
        assert_eq!(sim.lanes[&9].join, Some(Join::Back(25)));
        assert_eq!(sim.lanes[&25].join, None);
        assert_eq!(positions(&sim, 25), vec![0]);
        assert_eq!(positions(&sim, 9), Vec::<i32>::new());
    }

    #[test]
    fn past_read_is_applied_and_simulated_on() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(10);
        sim.check_index();
        sim.set_items(9, 5, &[(1, 5, 100, 1)]);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![60]);
    }

    #[test]
    fn future_read_waits_for_its_tick() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(10);
        sim.check_index();
        sim.set_items(9, 12, &[(2, 5, 200, 1)]);
        sim.check_index();
        sim.advance_to(11);
        sim.check_index();
        let uids: Vec<u64> = sim.lane_items(9).unwrap().iter().map(|item| item.uid).collect();
        assert_eq!(uids, vec![1]);
        sim.advance_to(12);
        sim.check_index();
        let items = sim.lane_items(9).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].uid, items[0].pos), (2, 200));
    }

    #[test]
    fn drift_check_asks_for_a_reread_only_when_it_disagrees() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(5);
        sim.check_index();
        sim.check(9, 5, Summary { count: 1, front: 60, back: 60 });
        assert!(sim.take_rereads().is_empty());
        sim.check(9, 5, Summary { count: 1, front: 80, back: 80 });
        assert_eq!(sim.take_rereads(), vec![9]);
        assert!(sim.take_rereads().is_empty());
    }

    #[test]
    fn line_eight_belongs_to_its_own_unit() {
        assert_eq!(unit_of(8), 0);
        assert_eq!(unit_of(88), 10);
        assert_eq!(unit_of(89), 11);
        let mut sim = BeltSim::default();
        sim.set_shape(east(10, 8, 0, 0));
        sim.check_index();
        sim.set_items(88, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_off(11, true);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 88), vec![60]);
        sim.set_off(10, true);
        sim.advance_to(10);
        sim.check_index();
        assert_eq!(positions(&sim, 88), vec![60]);
    }

    #[test]
    fn switched_off_belt_does_not_move() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_off(1, true);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![100]);
        sim.set_off(1, false);
        sim.advance_to(10);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![60]);
    }

    #[test]
    fn items_are_drawn_between_ticks() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        let mut out = Vec::new();
        sim.items(0.5, &mut out);
        assert_eq!(out.len(), 1);
        assert!(close(out[0].pos[0], 0.625));
        assert!(close(out[0].pos[1], 0.5));
        assert_eq!((out[0].uid, out[0].item, out[0].stack), (1, 5, 1));
    }

    #[test]
    fn long_jump_catches_up_and_ends_on_the_tick() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[]);
        sim.check_index();
        sim.advance_to(10_000);
        sim.check_index();
        assert_eq!(sim.tick(), Some(10_000));
    }

    #[test]
    fn pending_wall_applies_at_its_tick() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_wall(9, 5, 1, 20);
        sim.check_index();
        sim.advance_to(4);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![100]);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![20]);
    }

    #[test]
    fn wall_is_ignored_on_a_lane_that_feeds_another() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_wall(9, 0, 1, 20);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![92]);
    }

    #[test]
    fn pending_check_applies_at_its_tick() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.check(9, 5, Summary { count: 1, front: 80, back: 80 });
        sim.advance_to(4);
        sim.check_index();
        assert!(sim.take_rereads().is_empty());
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(sim.take_rereads(), vec![9]);
    }

    #[test]
    fn stale_pending_is_dropped_after_a_catch_up_jump() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_wall(9, 50, 1, 20);
        sim.check_index();
        sim.advance_to(1000);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![100]);
    }

    #[test]
    fn message_far_ahead_is_not_queued() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.set_wall(9, 400, 1, 20);
        sim.check_index();
        sim.set_wall(9, 300, 1, 30);
        sim.check_index();
        sim.advance_to(400);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![30]);
    }

    #[test]
    fn history_is_capped() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(200);
        sim.check_index();
        assert_eq!(sim.lanes[&9].history.len(), HISTORY);
    }

    #[test]
    fn read_at_the_current_tick_matches_a_check_on_it() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.advance_to(5);
        sim.check_index();
        sim.set_items(9, 5, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.check(9, 5, Summary { count: 1, front: 100, back: 100 });
        assert!(sim.take_rereads().is_empty());
    }

    #[test]
    fn late_read_leaves_no_history_for_the_ticks_before_it() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.advance_to(10);
        sim.check_index();
        sim.set_items(9, 5, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.check(9, 6, Summary { count: 1, front: 100, back: 100 });
        assert!(sim.take_rereads().is_empty());
        sim.check(9, 10, Summary { count: 1, front: 60, back: 60 });
        assert!(sim.take_rereads().is_empty());
    }

    #[test]
    fn off_unit_applies_to_a_lane_added_later() {
        let mut sim = BeltSim::default();
        sim.set_off(1, true);
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.check_index();
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![100]);
    }

    #[test]
    fn side_load_keeps_order_with_items_ahead_and_behind() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 64, 0));
        sim.check_index();
        let mut belt = south(3, 1, 384, 0);
        belt.step = 0;
        sim.set_shape(belt);
        sim.check_index();
        sim.set_items(25, 0, &[(2, 5, 40, 1), (3, 5, 200, 1)]);
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 25), vec![40, 128, 200]);
        assert_eq!(positions(&sim, 9), Vec::<i32>::new());
    }

    #[test]
    fn side_load_is_refused_within_a_gap() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 64, 0));
        sim.check_index();
        let mut belt = south(3, 1, 384, 0);
        belt.step = 0;
        sim.set_shape(belt);
        sim.check_index();
        sim.set_items(25, 0, &[(2, 5, 190, 1)]);
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0]);
        assert_eq!(positions(&sim, 25), vec![190]);
    }

    #[test]
    fn join_tie_goes_to_the_smaller_key() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_shape(east(4, 1, 256, 0));
        sim.check_index();
        sim.set_shape(east(2, 1, 256, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![248]);
        assert!(sim.lane_items(33).unwrap().is_empty());
    }

    #[test]
    fn parallel_belts_one_tile_apart_do_not_join() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_shape(east_at(2, 1, 0, 384, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(3);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0]);
        assert!(sim.lane_items(17).unwrap().is_empty());
    }

    /// A splitter's lane 128 long, going east, at `y = 128`.
    fn short_lane(key: i64, kind: u8, next: i64, extra: i64) -> LaneShape {
        LaneShape { key, kind, length: 128, step: 8, points: [[128, 128], [64, 128], [0, 128]], extra, next }
    }

    /// Splitter 10 (inputs 81, 83; outputs 85, 87) at tick 0, with the given priorities and filter.
    fn splitter(extra: i64) -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(short_lane(81, 5, 0, extra));
        sim.check_index();
        sim.set_shape(short_lane(83, 5, 0, extra));
        sim.check_index();
        sim.set_shape(short_lane(85, 6, -1, 0));
        sim.check_index();
        sim.set_shape(short_lane(87, 6, -1, 0));
        sim.check_index();
        sim.advance_to(0);
        sim.check_index();
        sim
    }

    /// Puts item `item` (id `uid`) at the exit of lane `key` on the current tick, and simulates one
    /// tick, so the item hands on if the splitter takes it.
    fn feed(sim: &mut BeltSim, key: i64, uid: u64, item: u32) {
        let now = sim.tick().unwrap();
        sim.set_items(key, now, &[(uid, item, 0, 1)]);
        sim.check_index();
        sim.advance_to(now + 1);
        sim.check_index();
    }

    /// The item ids on a lane, front first.
    fn uids(sim: &BeltSim, key: i64) -> Vec<u64> {
        sim.lane_items(key).unwrap().iter().map(|item| item.uid).collect()
    }

    #[test]
    fn items_behind_a_crossing_front_keep_their_pace() {
        // Output priority on half 0 (extra 3): the item at 3 crosses on the tick it would pass the exit
        // (to 3 - 8 = -5 on, 72 on the output), and the one behind it keeps moving a full step.
        let mut sim = splitter(3);
        sim.set_items(81, 0, &[(1, 5, 3, 1), (2, 5, 67, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 81), vec![59]);
        assert_eq!(pos_on(&sim, 85, 1), Some(72));
    }

    #[test]
    fn items_behind_a_held_front_stay_a_gap_behind_it() {
        // Both outputs have an item at their entry, so the item at 3 can't cross: it waits at the exit.
        let mut sim = splitter(3);
        sim.set_items(85, 0, &[(7, 5, 100, 1)]);
        sim.set_items(87, 0, &[(8, 5, 100, 1)]);
        sim.set_items(81, 0, &[(1, 5, 3, 1), (2, 5, 67, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 81), vec![0, 64]);
    }

    #[test]
    fn read_runs_its_items_on_across_the_lane_end_for_the_ticks_since() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.advance_to(0);
        sim.advance_to(3);
        // The game had the item 8 from the exit of lane 9 on tick 0; three ticks on it is 16 into 17.
        sim.set_items(9, 0, &[(1, 5, 8, 1)]);
        sim.check_index();
        assert_eq!(pos_on(&sim, 17, 1), Some(240));
        assert!(positions(&sim, 9).is_empty());
    }

    #[test]
    fn read_leaves_an_item_that_has_no_room_ahead_at_the_exit() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.advance_to(0);
        sim.advance_to(3);
        sim.set_items(17, 3, &[(5, 5, 200, 1)]);
        sim.set_items(9, 0, &[(1, 5, 8, 1)]);
        sim.check_index();
        // It stops a gap behind the item ahead (200 + 64 - 256 = 8 on its own lane), not at the exit.
        assert_eq!(positions(&sim, 9), vec![8]);
        assert_eq!(positions(&sim, 17), vec![200]);
        let item = sim.lane_items(9).unwrap()[0];
        assert!(item.prev >= item.pos);
    }

    #[test]
    fn read_moves_on_the_items_ahead_that_are_nearer_than_a_gap() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.advance_to(0);
        sim.advance_to(1);
        // The client has an item on lane 17 at 250 and one at 100; the read puts lane 9's front at 20,
        // so the first is nearer than a gap to it: the game has it at 212 or further on.
        sim.put_item(17, 100, 5, 5, 1);
        sim.put_item(17, 250, 6, 5, 1);
        sim.set_items(9, 1, &[(1, 5, 20, 1)]);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![100, 212]);
        assert_eq!(positions(&sim, 9), vec![20]);
    }

    #[test]
    fn close_up_leaves_a_lane_read_since_alone() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.advance_to(0);
        sim.advance_to(1);
        sim.set_items(17, 1, &[(5, 5, 250, 1)]);
        sim.set_items(9, 1, &[(1, 5, 20, 1)]);
        assert_eq!(positions(&sim, 17), vec![250]);
    }

    #[test]
    fn close_up_stops_at_a_wall() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, -1));
        sim.advance_to(0);
        sim.advance_to(1);
        // A packed, stopped lane ahead with its wall at 8: nothing can be closer to the front at 0.
        for (i, pos) in [8, 72, 136, 200].into_iter().enumerate() {
            sim.put_item(17, pos, 10 + i as u64, 5, 1);
        }
        sim.lanes.get_mut(&17).unwrap().front_limit = 8;
        sim.set_items(9, 1, &[(1, 5, 0, 1)]);
        assert_eq!(positions(&sim, 17), vec![8, 72, 136, 200]);
    }

    #[test]
    fn close_up_leaves_an_off_lane_alone() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_off(2, true);
        sim.advance_to(0);
        sim.advance_to(1);
        sim.put_item(17, 250, 5, 5, 1);
        sim.set_items(9, 1, &[(1, 5, 20, 1)]);
        assert_eq!(positions(&sim, 17), vec![250]);
    }

    #[test]
    fn close_up_goes_on_along_a_chain() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_shape(east(3, 1, 512, 0));
        sim.advance_to(0);
        sim.advance_to(1);
        for (i, pos) in [20, 84, 148, 212].into_iter().enumerate() {
            sim.put_item(17, pos, 10 + i as u64, 5, 1);
        }
        sim.put_item(25, 200, 20, 5, 1);
        sim.set_items(9, 1, &[(1, 5, 0, 1)]);
        assert_eq!(positions(&sim, 17), vec![0, 64, 128, 192]);
        assert_eq!(positions(&sim, 25), vec![192]);
    }

    /// Every lane's items are in order, front first, and a gap apart.
    fn assert_sorted(sim: &BeltSim) {
        for (key, lane) in &sim.lanes {
            for pair in lane.items.windows(2) {
                assert!(
                    pair[0].pos + GAP <= pair[1].pos,
                    "lane {key} is out of order or too close: {:?}",
                    positions(sim, *key)
                );
            }
        }
    }

    #[test]
    fn item_running_over_several_lanes_stops_a_gap_behind_the_first_item_it_meets() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_shape(east(3, 1, 512, 0));
        sim.advance_to(0);
        sim.advance_to(40);
        sim.put_item(17, 50, 5, 5, 1);
        sim.put_item(25, 200, 6, 5, 1);
        // The read puts the item 312 past lane 9's exit: 200 on lane 25, but lane 17 has an item at 50.
        sim.set_items(9, 0, &[(1, 5, 8, 1)]);
        sim.check_index();
        assert_sorted(&sim);
        assert_eq!(positions(&sim, 17), vec![50, 114]);
        assert_eq!(positions(&sim, 25), vec![200]);
    }

    #[test]
    fn very_late_read_runs_an_item_on_over_more_than_a_lane() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_shape(east(3, 1, 512, 0));
        sim.advance_to(0);
        sim.advance_to(40);
        // 40 ticks on from 8 is -312 from the exit of lane 9: -56 on lane 17, so 200 on lane 25.
        sim.set_items(9, 0, &[(1, 5, 8, 1)]);
        sim.check_index();
        assert_eq!(pos_on(&sim, 25, 1), Some(200));
        assert_sorted(&sim);
    }

    #[test]
    fn a_picked_up_item_leaves_its_lane_and_a_late_read_does_not_bring_it_back() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 104, 3)]);
        sim.advance_to(5);
        assert!(sim.take_picked(9, 1, 0));
        assert!(sim.take_picked(9, 2, 1));
        assert!(!sim.take_picked(9, 77, 0), "an item it doesn't have");
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![2]);
        assert_eq!(sim.lane_items(9).unwrap()[0].stack, 1);
        // A read from before the pick still lists item 1: it stays gone.
        sim.set_items(9, 3, &[(1, 5, 40, 1), (2, 5, 104, 1)]);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![2]);
    }

    #[test]
    fn a_splitter_records_the_last_tick_items_moved_through_it() {
        let mut sim = splitter(0);
        sim.advance_to(3);
        assert_eq!(sim.splitter_moved_at(10), None);
        sim.set_items(81, 3, &[(1, 5, 100, 1)]);
        sim.advance_to(6);
        assert_eq!(sim.splitter_moved_at(10), Some(6));
        // Only an item standing at an output's wall: nothing moves any more.
        sim.set_items(81, 6, &[]);
        sim.set_items(85, 6, &[(2, 5, 0, 1)]);
        sim.advance_to(20);
        assert_eq!(sim.splitter_moved_at(10), Some(6));
    }

    #[test]
    fn splitter_alternates_between_its_outputs() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        // Ten ticks between items: an item on an output lane must run past the gap before the next
        // one can go there (8 ticks at step 8).
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 10);
        sim.check_index();
        feed(&mut sim, 81, 2, 5);
        sim.advance_to(sim.tick().unwrap() + 10);
        sim.check_index();
        feed(&mut sim, 81, 3, 5);
        assert_eq!(uids(&sim, 85), vec![1, 3]);
        assert_eq!(uids(&sim, 87), vec![2]);
        assert!(uids(&sim, 81).is_empty());
    }

    #[test]
    fn output_priority_sends_to_the_left_until_it_is_full() {
        let mut sim = splitter(3);
        // Two items at the exits on the same tick: the first goes left and goes in at `SPLIT_ENTRY`,
        // still past the gap (64) at the back of 85, so the second goes right.
        sim.set_items(81, 0, &[(1, 5, 0, 1)]);
        sim.set_items(83, 0, &[(2, 5, 0, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(uids(&sim, 85), vec![1]);
        assert_eq!(uids(&sim, 87), vec![2]);
        // Once 85's back item has run to its exit, it has room again.
        sim.advance_to(sim.tick().unwrap() + 20);
        sim.check_index();
        feed(&mut sim, 81, 3, 5);
        assert_eq!(uids(&sim, 85), vec![1, 3]);
    }

    #[test]
    fn filter_sends_the_matching_item_left_and_the_rest_right() {
        let mut sim = splitter(9 * 7 + 3);
        feed(&mut sim, 81, 1, 7);
        feed(&mut sim, 81, 2, 8);
        assert_eq!(uids(&sim, 85), vec![1]);
        assert_eq!(uids(&sim, 87), vec![2]);
        // With 87 full, the item that goes right waits on its input.
        sim.set_items(87, sim.tick().unwrap(), &[(9, 1, 100, 1)]);
        sim.check_index();
        feed(&mut sim, 81, 3, 8);
        assert_eq!(uids(&sim, 81), vec![3]);
    }

    #[test]
    fn held_input_waits_until_it_is_read_again() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        sim.set_items(81, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.set_hold(81);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 81), vec![0]);
        sim.set_items(81, 5, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(6);
        sim.check_index();
        assert!(uids(&sim, 81).is_empty());
        assert_eq!(uids(&sim, 85), vec![1]);
    }

    #[test]
    fn hint_sends_an_item_to_the_half_it_was_on() {
        let mut sim = splitter(0);
        sim.hint(10, 0, 0, [0, 55]);
        feed(&mut sim, 81, 55, 5);
        assert_eq!(uids(&sim, 87), vec![55]);
        assert!(uids(&sim, 85).is_empty());
    }

    #[test]
    fn hint_is_dropped_after_its_age() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        sim.hint(10, 0, 0, [0, 55]);
        sim.advance_to(HINT_AGE + 1);
        sim.check_index();
        feed(&mut sim, 81, 55, 5);
        assert_eq!(uids(&sim, 85), vec![55]);
    }

    #[test]
    fn same_tick_inputs_take_the_priority_half_first() {
        // Input priority 2: lane 83 (half 1) takes the first output.
        let mut sim = splitter(2);
        sim.know_toggle(10, 0, 0);
        sim.know_toggle(10, 1, 0);
        sim.set_items(81, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.set_items(83, 0, &[(2, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(uids(&sim, 85), vec![2]);
        assert_eq!(uids(&sim, 87), vec![1]);
    }

    #[test]
    fn lane_splitter_has_one_half_and_lines_3_and_4_out() {
        let mut sim = BeltSim::default();
        sim.set_shape(short_lane(89, 5, 0, 0));
        sim.check_index();
        sim.set_shape(short_lane(90, 5, 0, 0));
        sim.check_index();
        sim.set_shape(short_lane(91, 6, -1, 0));
        sim.check_index();
        sim.set_shape(short_lane(92, 6, -1, 0));
        sim.check_index();
        sim.advance_to(0);
        sim.check_index();
        feed(&mut sim, 89, 1, 5);
        feed(&mut sim, 90, 2, 5);
        assert_eq!(uids(&sim, 91), vec![1]);
        assert_eq!(uids(&sim, 92), vec![2]);
    }

    #[test]
    fn packed_check_compares_the_front_and_back_ids() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.check_index();
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 200, 1)]);
        sim.check_index();
        sim.advance_to(5);
        sim.check_index();
        sim.check_packed(9, 5, 1, 2);
        assert!(sim.take_rereads().is_empty());
        sim.check_packed(9, 5, 3, 2);
        assert_eq!(sim.take_rereads(), vec![9]);
    }

    #[test]
    fn splitter_waits_until_its_outputs_load() {
        let mut sim = BeltSim::default();
        sim.set_shape(short_lane(81, 5, 0, 0));
        sim.check_index();
        sim.set_shape(short_lane(83, 5, 0, 0));
        sim.check_index();
        sim.advance_to(0);
        sim.check_index();
        sim.set_items(81, 0, &[(1, 5, 0, 1)]);
        sim.check_index();
        sim.advance_to(3);
        sim.check_index();
        // Line 3 is an input, not a lane splitter's output, so nothing crosses.
        assert_eq!(uids(&sim, 81), vec![1]);
        assert!(uids(&sim, 83).is_empty());
        sim.set_shape(short_lane(85, 6, -1, 0));
        sim.check_index();
        sim.set_shape(short_lane(87, 6, -1, 0));
        sim.check_index();
        sim.know_toggle(10, 0, 0);
        sim.advance_to(4);
        sim.check_index();
        assert!(uids(&sim, 81).is_empty());
        assert_eq!(uids(&sim, 85), vec![1]);
    }

    #[test]
    fn lane_splitter_ignores_a_hint_for_half_one() {
        let mut sim = BeltSim::default();
        sim.set_shape(short_lane(89, 5, 0, 0));
        sim.check_index();
        sim.set_shape(short_lane(90, 5, 0, 0));
        sim.check_index();
        sim.set_shape(short_lane(91, 6, -1, 0));
        sim.check_index();
        sim.set_shape(short_lane(92, 6, -1, 0));
        sim.check_index();
        sim.advance_to(0);
        sim.check_index();
        sim.hint(11, 0, 0, [0, 55]);
        feed(&mut sim, 89, 55, 5);
        assert_eq!(uids(&sim, 91), vec![55]);
        assert!(uids(&sim, 92).is_empty());
    }

    #[test]
    fn read_moves_an_item_to_the_lane_it_is_read_on() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_shape(east(2, 1, 512, -1));
        sim.set_items(9, 0, &[(7, 5, 100, 1)]);
        sim.check_index();
        sim.set_items(17, 0, &[(7, 5, 200, 1)]);
        sim.check_index();
        assert!(uids(&sim, 9).is_empty());
        assert_eq!(uids(&sim, 17), vec![7]);
        let mut out = Vec::new();
        sim.items(0.0, &mut out);
        assert_eq!(out.iter().filter(|d| d.uid == 7).count(), 1);
    }

    #[test]
    fn read_without_an_item_takes_it_off_its_lane() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[(7, 5, 100, 1)]);
        sim.set_items(9, 0, &[]);
        sim.check_index();
        assert!(sim.where_uid.is_empty());
    }

    #[test]
    fn hand_on_and_split_record_the_lane_an_item_moves_to() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(sim.where_uid.get(&1), Some(&17));
        let mut split = splitter(0);
        split.know_toggle(10, 0, 0);
        feed(&mut split, 81, 2, 5);
        split.check_index();
        assert_eq!(split.where_uid.get(&2), Some(&85));
    }

    #[test]
    fn removing_a_lane_forgets_its_items() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 200, 1)]);
        sim.remove(9);
        sim.check_index();
        assert!(sim.where_uid.is_empty());
    }

    #[test]
    fn take_item_picks_the_nearer_of_two() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        // Lane point 0 is the exit at tile x 1.0, and pos 128 is tile x 0.5.
        sim.set_items(9, 0, &[(1, 5, 0, 1), (2, 5, 128, 1)]);
        assert!(sim.take_item(1, 5, [0.6, 0.5]));
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![1]);
        assert!(sim.take_item(1, 5, [1.2, 0.5]));
        sim.check_index();
        assert!(uids(&sim, 9).is_empty());
    }

    #[test]
    fn take_item_needs_an_item_within_a_tile() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        assert!(!sim.take_item(1, 5, [3.0, 0.5]));
        assert!(!sim.take_item(1, 6, [1.0, 0.5]));
        assert!(!sim.take_item(2, 5, [1.0, 0.5]));
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![1]);
    }

    #[test]
    fn put_item_adds_an_item_that_is_on_no_lane() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        // Within a gap of item 1, but the game says it is there.
        sim.put_item(9, 120, 2, 6, 2);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![100, 120]);
        assert_eq!(sim.lane_items(9).unwrap()[1].prev, 120);
        sim.put_item(9, 30, 3, 5, 1);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![3, 1, 2]);
        // An item already on a lane is not added again.
        sim.put_item(9, 50, 1, 5, 1);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![3, 1, 2]);
    }

    /// The item's position on `key`, if it is on that lane.
    fn pos_on(sim: &BeltSim, key: i64, uid: u64) -> Option<i32> {
        sim.lane_items(key)?.iter().find(|item| item.uid == uid).map(|item| item.pos)
    }

    #[test]
    fn item_leaving_each_output_stays_on_it() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        // Item 1 goes to 85 (the toggle starts at half 0), item 2 to 87.
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 2, 5);
        let mut last = [(1u64, i32::MAX), (2u64, i32::MAX)];
        for _ in 0..40 {
            sim.advance_to(sim.tick().unwrap() + 1);
            sim.check_index();
            for (uid, lane) in [(1u64, 85i64), (2, 87)] {
                let other = if lane == 85 { 87 } else { 85 };
                assert_eq!(pos_on(&sim, other, uid), None, "item {uid} is on the other output");
                if let Some(pos) = pos_on(&sim, lane, uid) {
                    let before = last.iter().find(|(id, _)| *id == uid).unwrap().1;
                    assert!(pos <= before, "item {uid} moved back from {before} to {pos}");
                    assert!((0..=128).contains(&pos), "item {uid} left its lane at {pos}");
                    last.iter_mut().find(|(id, _)| *id == uid).unwrap().1 = pos;
                }
            }
        }
        // Both items reached the exit of their own output and stopped there.
        assert_eq!(pos_on(&sim, 85, 1), Some(0));
        assert_eq!(pos_on(&sim, 87, 2), Some(0));
    }

    #[test]
    fn item_goes_onto_the_output_at_its_entry() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        // The item was 4 from the exit a tick ago, so it crosses with 4 to spare.
        sim.set_items(81, 0, &[(1, 5, 4, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(pos_on(&sim, 85, 1), Some(4 + SPLIT_ENTRY));
        // An item that waited at the exit goes in at the entry itself.
        feed(&mut sim, 83, 2, 5);
        assert_eq!(pos_on(&sim, 87, 2), Some(SPLIT_ENTRY));
    }

    #[test]
    fn output_of_128_takes_an_item_only_when_its_last_is_a_gap_clear_of_the_entry() {
        // The entry is 73 on a lane of 128 (SPLIT_ENTRY 69 from a waiting item's 4): the last item
        // must be at 9 or less.
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        sim.set_items(85, 0, &[(7, 5, 10, 1)]);
        sim.set_items(87, 0, &[(8, 5, 120, 1)]);
        sim.set_items(81, 0, &[(1, 5, 4, 1)]);
        sim.advance_to(1);
        sim.check_index();
        // Both outputs are busy at the entry, so the item waits at the exit.
        assert_eq!(uids(&sim, 81), vec![1]);
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        sim.set_items(85, 0, &[(7, 5, 9, 1)]);
        sim.set_items(81, 0, &[(1, 5, 4, 1)]);
        sim.advance_to(1);
        sim.check_index();
        // The last item (held at its wall) is at 9: exactly a gap from the entry at 73, and in order.
        assert_eq!(positions(&sim, 85), vec![9, 73]);
    }

    #[test]
    fn crossings_are_forgotten_after_the_hint_age() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        assert!(sim.crossed.contains_key(&1));
        sim.advance_to(sim.tick().unwrap() + HINT_AGE + 1);
        sim.check_index();
        assert!(sim.crossed.is_empty());
    }

    #[test]
    fn hint_for_an_item_the_toggle_sent_the_other_way_turns_the_toggle() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        assert_eq!(uids(&sim, 85), vec![1]);
        // The game had item 1 on the right output: the toggle was out of step.
        sim.hint(10, 0, sim.tick().unwrap(), [0, 1]);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 2, 5);
        // (Item 1 itself stays where it was put: only a read moves it.)
        assert_eq!(uids(&sim, 85), vec![1, 2]);
        assert!(uids(&sim, 87).is_empty());
    }

    #[test]
    fn hint_in_step_with_the_toggle_leaves_it() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        sim.hint(10, 0, sim.tick().unwrap(), [1, 0]);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 87), vec![2]);
    }

    #[test]
    fn items_sent_before_the_toggle_was_turned_do_not_turn_it_back() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 2, 5);
        // The game sent 1 right and 2 left; both hints come after both crossings.
        sim.hint(10, 0, sim.tick().unwrap(), [0, 1]);
        sim.hint(10, 0, sim.tick().unwrap(), [2, 0]);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 3, 5);
        assert_eq!(uids(&sim, 87), vec![2, 3]);
    }

    #[test]
    fn read_of_an_output_turns_the_toggle_too() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        assert_eq!(uids(&sim, 85), vec![1]);
        let now = sim.tick().unwrap();
        sim.set_items(87, now, &[(1, 5, 60, 1)]);
        sim.check_index();
        assert_eq!(uids(&sim, 87), vec![1]);
        sim.advance_to(now + 10);
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 85), vec![2]);
    }

    #[test]
    fn resync_of_the_input_does_not_send_a_crossed_item_across() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 4);
        assert_eq!(uids(&sim, 85), vec![1]);
        let before = pos_on(&sim, 85, 1).unwrap();
        // The input's read from 3 ticks ago still lists the item at its exit.
        let late = sim.tick().unwrap() - 3;
        sim.set_items(81, late, &[(1, 5, 0, 1)]);
        sim.check_index();
        assert!(uids(&sim, 81).is_empty());
        assert!(uids(&sim, 87).is_empty());
        assert_eq!(uids(&sim, 85), vec![1]);
        assert!(pos_on(&sim, 85, 1).unwrap() <= before);
        sim.advance_to(sim.tick().unwrap() + 20);
        sim.check_index();
        assert!(uids(&sim, 87).is_empty());
    }

    #[test]
    fn resync_of_the_output_with_the_same_items_does_not_move_them() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 5);
        let now = sim.tick().unwrap();
        let at_now = pos_on(&sim, 85, 1).unwrap();
        // A read of 85 on this tick with the item where it is changes nothing, and the item stays
        // on its output.
        sim.set_items(85, now, &[(1, 5, at_now, 1)]);
        sim.check_index();
        assert_eq!(pos_on(&sim, 85, 1), Some(at_now));
        assert!(uids(&sim, 87).is_empty());
    }

    #[test]
    fn unknown_alternation_waits_at_the_exit() {
        let mut sim = splitter(0);
        feed(&mut sim, 81, 1, 5);
        sim.advance_to(sim.tick().unwrap() + 1);
        sim.check_index();
        assert_eq!(positions(&sim, 81), vec![0]);
        assert!(uids(&sim, 85).is_empty());
        assert!(uids(&sim, 87).is_empty());
    }

    #[test]
    fn unknown_side_asks_for_hints_once_then_again_later() {
        let mut sim = splitter(0);
        feed(&mut sim, 81, 1, 5);
        // Unit 10, side 0 (lane 81 is line 1 of the splitter's side 0).
        let first = sim.tick().unwrap();
        assert_eq!(sim.take_hint_asks(), vec![(10, 0)]);
        sim.advance_to(first + 1);
        assert!(sim.take_hint_asks().is_empty());
        sim.advance_to(first + ASK_EVERY - 1);
        assert!(sim.take_hint_asks().is_empty());
        sim.advance_to(first + ASK_EVERY);
        assert_eq!(sim.take_hint_asks(), vec![(10, 0)]);
        // Nothing crossed in the meantime: the item still waits at the exit.
        assert_eq!(positions(&sim, 81), vec![0]);
        assert!(uids(&sim, 85).is_empty());
        assert!(uids(&sim, 87).is_empty());
    }

    #[test]
    fn a_hint_makes_the_side_known() {
        let mut sim = splitter(0);
        feed(&mut sim, 81, 1, 5);
        assert_eq!(sim.take_hint_asks(), vec![(10, 0)]);
        // The game sent item 1 to half 0: the hint lets it cross there.
        let now = sim.tick().unwrap();
        sim.hint(10, 0, now, [1, 0]);
        sim.advance_to(now + 1);
        sim.check_index();
        assert_eq!(uids(&sim, 85), vec![1]);
        // Item 2 crosses without a hint, to the other half, and the side asks for nothing more.
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 87), vec![2]);
        assert!(sim.take_hint_asks().is_empty());
    }

    #[test]
    fn a_hint_on_a_filtered_side_does_not_make_it_known() {
        // Filter item 5 (extra 9 x 5): item 1 of kind 5 goes to the filter's half whatever the toggle.
        let mut sim = splitter(45);
        feed(&mut sim, 81, 1, 5);
        let now = sim.tick().unwrap();
        sim.hint(10, 0, now, [1, 0]);
        sim.advance_to(now + 1);
        sim.check_index();
        assert!(uids(&sim, 81).is_empty());
        assert!(!sim.known.contains(&(10, 0)));
    }

    #[test]
    fn read_of_a_fresh_item_makes_the_side_known() {
        let mut sim = splitter(0);
        feed(&mut sim, 81, 1, 5);
        let now = sim.tick().unwrap();
        // The game had item 1 on output 87 (half 1): the toggle was out of step.
        sim.set_items(87, now, &[(1, 5, 60, 1)]);
        sim.advance_to(now + 1);
        sim.check_index();
        assert!(uids(&sim, 81).is_empty());
        assert!(uids(&sim, 85).is_empty());
        assert_eq!(uids(&sim, 87), vec![1]);
        sim.advance_to(sim.tick().unwrap() + 10);
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 85), vec![2]);
    }

    #[test]
    fn newest_fresh_item_sets_the_toggle() {
        let mut sim = splitter(0);
        let now = sim.tick().unwrap();
        sim.set_items(85, now, &[(1, 5, 20, 1), (2, 5, 100, 1)]);
        sim.check_index();
        feed(&mut sim, 81, 3, 5);
        assert_eq!(uids(&sim, 87), vec![3]);
    }

    #[test]
    fn item_far_from_the_entry_does_not_make_the_side_known() {
        let mut sim = splitter(0);
        let now = sim.tick().unwrap();
        // Entry 69, so recent from 69 - 3 x 8 = 45: an item at 20 crossed too long ago to say.
        sim.set_items(85, now, &[(1, 5, 20, 1)]);
        sim.check_index();
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 81), vec![2]);
    }

    #[test]
    fn item_already_on_an_output_is_not_fresh() {
        let mut sim = splitter(0);
        let now = sim.tick().unwrap();
        sim.put_item(85, 50, 1, 5, 1);
        sim.check_index();
        sim.set_items(87, now, &[(1, 5, 40, 1)]);
        sim.check_index();
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 81), vec![2]);
        assert!(uids(&sim, 85).is_empty());
    }

    #[test]
    fn removing_a_splitter_lane_forgets_its_sides() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        sim.remove(85);
        sim.check_index();
        sim.set_shape(short_lane(85, 6, -1, 0));
        sim.check_index();
        feed(&mut sim, 81, 1, 5);
        assert_eq!(uids(&sim, 81), vec![1]);
        assert!(uids(&sim, 85).is_empty());
    }

    #[test]
    fn output_priority_right_sends_to_the_right_output_first() {
        // Output priority 2 (right) is `extra` 6.
        let mut sim = splitter(6);
        feed(&mut sim, 81, 1, 5);
        assert_eq!(uids(&sim, 87), vec![1]);
        assert!(uids(&sim, 85).is_empty());
    }

    #[test]
    fn filter_sends_the_matching_item_right_and_the_rest_left() {
        // Filter item 7 with output priority right (6): item 7 goes right, item 8 left.
        let mut sim = splitter(9 * 7 + 6);
        feed(&mut sim, 81, 1, 7);
        feed(&mut sim, 81, 2, 8);
        assert_eq!(uids(&sim, 87), vec![1]);
        assert_eq!(uids(&sim, 85), vec![2]);
    }

    /// A lane splitter (unit 11, inputs 89, 90, output 91, 92) with the given `extra`.
    fn lane_splitter(extra: i64) -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(short_lane(89, 5, 0, extra));
        sim.set_shape(short_lane(90, 5, 0, extra));
        sim.set_shape(short_lane(91, 6, -1, 0));
        sim.set_shape(short_lane(92, 6, -1, 0));
        sim.advance_to(0);
        sim
    }

    #[test]
    fn lane_splitter_with_right_priority_sends_its_items_on() {
        // Output priority right (6): the lane splitter has one output, so the item still goes on.
        let mut sim = lane_splitter(6);
        feed(&mut sim, 89, 1, 5);
        assert_eq!(uids(&sim, 91), vec![1]);
        assert!(uids(&sim, 89).is_empty());
    }

    #[test]
    fn lane_splitter_filter_sends_items_that_do_not_match_on() {
        // Filter item 7: item 8 doesn't match, and must still go on rather than wait at the input.
        let mut sim = lane_splitter(9 * 7);
        feed(&mut sim, 89, 1, 8);
        assert_eq!(uids(&sim, 91), vec![1]);
        assert!(uids(&sim, 89).is_empty());
    }

    /// Lanes 9 and 17 joined end to end, with an item on lane 9 at `pos` that hands on to lane 17
    /// at tick 5.
    fn hand_on_at_tick_five() -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_items(9, 0, &[(1, 5, 32, 1)]);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(sim.where_uid.get(&1), Some(&17));
        sim
    }

    #[test]
    fn late_read_keeps_an_item_handed_on_after_its_tick() {
        let mut sim = hand_on_at_tick_five();
        let before = pos_on(&sim, 17, 1);
        // Read on tick 3, applied at tick 5: the item isn't in it, but it was handed on after tick 3.
        sim.set_items(17, 3, &[]);
        sim.check_index();
        assert_eq!(pos_on(&sim, 17, 1), before);
        assert_eq!(uids(&sim, 17), vec![1]);
    }

    #[test]
    fn late_read_does_not_pull_back_an_item_handed_on_after_its_tick() {
        let mut sim = hand_on_at_tick_five();
        // Lane 9 as it was on tick 3: the item was still on it.
        sim.set_items(9, 3, &[(1, 5, 8, 1)]);
        sim.check_index();
        assert!(uids(&sim, 9).is_empty());
        assert_eq!(uids(&sim, 17), vec![1]);
    }

    #[test]
    fn late_read_does_not_put_back_a_taken_item() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        // The item stops at the lane's front, pos 100, which is tile x 0.609.
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.advance_to(5);
        assert!(sim.take_item(1, 5, [156.0 / 256.0, 0.5]));
        sim.check_index();
        sim.set_items(9, 3, &[(1, 5, 100, 1)]);
        sim.check_index();
        assert!(uids(&sim, 9).is_empty());
        assert!(!sim.where_uid.contains_key(&1));
    }

    #[test]
    fn late_read_keeps_a_put_item() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[]);
        sim.advance_to(5);
        sim.put_item(9, 100, 2, 6, 2);
        sim.check_index();
        sim.set_items(9, 3, &[]);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![2]);
        assert_eq!(pos_on(&sim, 9, 2), Some(100));
    }

    #[test]
    fn read_after_the_move_still_decides() {
        let mut sim = hand_on_at_tick_five();
        // A read of lane 17 on tick 6, newer than the hand-on, says the item is gone.
        sim.set_items(17, 6, &[]);
        sim.advance_to(6);
        sim.check_index();
        assert!(uids(&sim, 17).is_empty());
    }

    #[test]
    fn moves_are_forgotten_after_the_catch_up() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        sim.set_items(9, 0, &[]);
        sim.advance_to(5);
        sim.put_item(9, 100, 2, 6, 2);
        sim.advance_to(5 + MAX_CATCH_UP);
        assert!(sim.moved.contains_key(&2));
        sim.advance_to(5 + MAX_CATCH_UP + 1);
        assert!(!sim.moved.contains_key(&2));
        sim.check_index();
    }

    #[test]
    fn late_read_wall_moves_up_to_a_kept_item_ahead_of_it() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, -1));
        // Item 1 is stopped at the lane's wall, pos 100, on tick 0.
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.advance_to(5);
        // Item 2 is put in front of it on tick 5; a read of tick 3 doesn't list it.
        sim.put_item(9, 50, 2, 6, 2);
        sim.set_items(9, 3, &[(1, 5, 100, 1)]);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![2, 1]);
        assert!(sim.lanes[&9].front_limit <= 50);
    }

    #[test]
    fn late_read_of_an_output_keeps_an_item_the_client_crossed_to_the_other_output() {
        let mut sim = splitter(0);
        sim.know_toggle(10, 0, 0);
        // The client sends item 1 across to output 85 on tick 1.
        feed(&mut sim, 81, 1, 5);
        assert_eq!(uids(&sim, 85), vec![1]);
        // The game sent it to output 87 instead: its read of 87 for tick 0 (applied on tick 1) lists it.
        sim.set_items(87, 0, &[(1, 5, 60, 1)]);
        sim.check_index();
        assert_eq!(uids(&sim, 87), vec![1]);
        assert!(uids(&sim, 85).is_empty());
        // The toggle was turned by that read, so item 2 now goes to output 85 as the game's alternation says.
        sim.advance_to(11);
        feed(&mut sim, 81, 2, 5);
        assert_eq!(uids(&sim, 85), vec![2]);
        sim.check_index();
    }

    /// Three lanes east of each other, 9 feeding 17 feeding 25 (the head), each of length 256 and the
    /// given step. The head leads nowhere, so its front stops at 0.
    fn three_chain(step: i32) -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(LaneShape { step, ..east(1, 1, 0, 0) });
        sim.set_shape(LaneShape { step, ..east(2, 1, 256, 0) });
        sim.set_shape(LaneShape { step, ..east(3, 1, 512, 0) });
        sim
    }

    /// The chain coordinates of every item on lanes `keys` (head first, 256 long each), front first.
    fn chain_cs(sim: &BeltSim, keys: &[i64]) -> Vec<i32> {
        let mut out = Vec::new();
        for (i, &key) in keys.iter().enumerate() {
            out.extend(positions(sim, key).iter().map(|pos| pos + 256 * i as i32));
        }
        out
    }

    #[test]
    fn chains_run_head_first() {
        let mut sim = three_chain(8);
        sim.advance_to(0);
        sim.advance_to(1);
        assert_eq!(sim.chains, vec![vec![25, 17, 9]]);
    }

    #[test]
    fn a_moving_chain_keeps_its_gaps_across_belt_ends() {
        let mut sim = three_chain(2);
        // Chain coordinates 200, 264, ..., 520: 64 apart over the two boundaries.
        sim.set_items(25, 0, &[(1, 5, 200, 1)]);
        sim.set_items(17, 0, &[(2, 5, 8, 1), (3, 5, 72, 1), (4, 5, 136, 1), (5, 5, 200, 1)]);
        sim.set_items(9, 0, &[(6, 5, 8, 1)]);
        sim.check_index();
        let before = chain_cs(&sim, &[25, 17, 9]);
        assert_eq!(before, vec![200, 264, 328, 392, 456, 520]);
        for t in 1..=40 {
            sim.advance_to(t);
            sim.check_index();
            let cs = chain_cs(&sim, &[25, 17, 9]);
            assert!(cs.windows(2).all(|w| w[1] - w[0] == 64), "gaps changed at tick {t}: {cs:?}");
        }
        let after = chain_cs(&sim, &[25, 17, 9]);
        assert_eq!(after, before.iter().map(|c| c - 80).collect::<Vec<_>>());
    }

    #[test]
    fn a_queue_closes_up_across_a_belt_end() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(2, 1, 256, -1));
        sim.set_shape(east(1, 1, 0, 0));
        // The head's two items sit at its wall; one more is 100 into the lane behind.
        sim.set_items(17, 0, &[(1, 5, 0, 1), (2, 5, GAP, 1)]);
        sim.set_items(9, 0, &[(3, 5, 100, 1)]);
        sim.check_index();
        let c_of = |sim: &BeltSim| {
            let on9 = sim.lane_items(9).unwrap().first().map(|item| item.pos + 256);
            on9.unwrap_or_else(|| sim.lane_items(17).unwrap()[2].pos)
        };
        let mut c = c_of(&sim);
        for t in 1..=40 {
            sim.advance_to(t);
            sim.check_index();
            let now = c_of(&sim);
            if c - 2 * GAP > 8 {
                assert_eq!(c - now, 8, "stood still at tick {t}, {c} from the wall");
            }
            c = now;
        }
        assert_eq!(c, 2 * GAP);
    }

    #[test]
    fn an_item_crossing_a_belt_end_is_drawn_moving() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(2, 1, 256, 0));
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_items(9, 0, &[(1, 5, 3, 1)]);
        sim.advance_to(1);
        sim.check_index();
        let item = sim.lane_items(17).unwrap()[0];
        assert_eq!((item.pos, item.prev), (251, 256));
        // Drawn from 259 on the old lane (pos + step), clamped to this lane's length of 256; a short lane clamps lower.
        let mut sim = BeltSim::default();
        sim.set_shape(LaneShape { length: 4, ..east(2, 1, 256, 0) });
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_items(9, 0, &[(1, 5, 0, 1)]);
        sim.advance_to(1);
        let item = sim.lane_items(17).unwrap()[0];
        assert_eq!((item.pos, item.prev), (0, 4));
    }

    #[test]
    fn a_loop_is_cut_and_still_moves() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 17));
        sim.set_shape(east(2, 1, 256, 25));
        sim.set_shape(east(3, 1, 512, 33));
        sim.set_shape(east(4, 1, 768, 9));
        sim.set_items(9, 0, &[(1, 5, 100, 1)]);
        sim.advance_to(1);
        // Cut at the smallest key, which heads the one chain.
        assert_eq!(sim.chains, vec![vec![9, 33, 25, 17]]);
        sim.advance_to(100);
        sim.check_index();
        // 800 along the ring: 100 to lane 9's exit, then 256 each over lanes 17 and 25, and 188 on 33.
        assert_eq!(sim.where_uid.get(&1), Some(&33));
        assert_eq!(positions(&sim, 33), vec![256 - 188]);
    }

    #[test]
    fn lanes_of_different_speeds_are_separate_chains() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(LaneShape { step: 16, ..east(2, 1, 256, 0) });
        sim.advance_to(0);
        sim.advance_to(1);
        assert_eq!(sim.chains, vec![vec![9], vec![17]]);
    }

    #[test]
    fn an_off_lane_ends_a_chain() {
        let mut sim = three_chain(8);
        sim.set_off(2, true);
        sim.advance_to(0);
        sim.advance_to(1);
        assert_eq!(sim.chains, vec![vec![9], vec![17], vec![25]]);
        sim.set_items(17, 1, &[(1, 5, 100, 1)]);
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![100]);
    }

    #[test]
    fn switching_a_lane_off_rebuilds_the_chains_but_not_the_joins() {
        let mut sim = three_chain(8);
        sim.advance_to(0);
        sim.advance_to(1);
        sim.set_off(2, true);
        assert!(!sim.joins_dirty);
        assert!(sim.chains_dirty);
        sim.advance_to(2);
        assert!(!sim.chains_dirty);
        assert_eq!(sim.chains.len(), 3);
    }

    #[test]
    fn a_head_keeps_an_item_that_landed_on_its_exit_for_a_tick() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 0));
        sim.set_shape(LaneShape { step: 16, ..east(2, 1, 256, 0) });
        sim.set_items(9, 0, &[(1, 5, 8, 1)]);
        sim.advance_to(1);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0]);
        sim.advance_to(2);
        sim.check_index();
        assert_eq!(positions(&sim, 17), vec![256 - 16]);
    }

    /// A loader lane (kind 7) on line `line` of unit 1, 256 long: `extra` 1 for an input loader, 2 for
    /// an output loader. It runs east to `next`.
    fn loader_lane(line: i64, extra: i64, next: i64) -> LaneShape {
        LaneShape { kind: 7, extra, ..east(1, line, 0, next) }
    }

    #[test]
    fn active_input_loader_takes_its_front_item_a_tick_after_it_arrives() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 1, -1));
        sim.set_loader(9, true, 0, 0);
        sim.set_items(9, 0, &[(1, 5, 40, 1), (2, 5, 200, 1)]);
        sim.check_index();
        // Item 1 reaches the exit on tick 5 and stays there for that tick; item 2 is 64 behind it.
        sim.advance_to(5);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![0, 160]);
        sim.advance_to(6);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![2]);
        assert_eq!(positions(&sim, 9), vec![152]);
    }

    #[test]
    fn inactive_input_loader_holds_its_items() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 1, -1));
        sim.set_loader(9, false, 0, 0);
        sim.set_items(9, 0, &[(1, 5, 40, 1)]);
        sim.advance_to(10);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![40]);
        // Once active, the held item goes to the exit and is taken there.
        sim.set_loader(9, true, 0, 0);
        sim.advance_to(15);
        assert_eq!(positions(&sim, 9), vec![0]);
        sim.advance_to(16);
        sim.check_index();
        assert!(sim.lane_items(9).unwrap().is_empty());
    }

    #[test]
    fn active_output_loader_packs_its_belt_with_client_items() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, 17));
        sim.set_shape(east(2, 1, 256, -1));
        sim.set_loader(9, true, 5, 2);
        // The first advance only sets the tick: the lanes are simulated from the next one.
        sim.advance_to(0);
        sim.advance_to(100);
        sim.check_index();
        // The lane feeds the belt, so the belt's lanes chain: items keep a gap of 64 across them.
        assert_eq!(sim.chains, vec![vec![17, 9]]);
        let chain = chain_cs(&sim, &[17, 9]);
        assert!(chain.len() >= 4, "the belt fills: {chain:?}");
        assert!(chain.windows(2).all(|w| w[1] - w[0] == GAP), "gaps of 64: {chain:?}");
        for key in [9, 17] {
            for item in sim.lane_items(key).unwrap() {
                assert!(is_client(item.uid) && item.item == 5 && item.stack == 2);
            }
        }
    }

    #[test]
    fn a_read_replaces_the_items_an_output_loader_put() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, -1));
        sim.set_loader(9, true, 5, 1);
        sim.advance_to(0);
        sim.advance_to(3);
        assert!(!sim.lane_items(9).unwrap().is_empty());
        let now = sim.tick().unwrap();
        sim.set_items(9, now, &[(7, 5, 100, 1)]);
        sim.check_index();
        assert_eq!(uids(&sim, 9), vec![7]);
    }

    #[test]
    fn output_loader_with_no_item_puts_nothing() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, -1));
        sim.set_loader(9, true, 0, 0);
        sim.advance_to(0);
        sim.advance_to(5);
        assert!(sim.lane_items(9).unwrap().is_empty());
    }

    #[test]
    fn packed_check_skips_items_the_client_put_on_a_loader() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, -1));
        sim.set_loader(9, true, 5, 1);
        sim.advance_to(0);
        sim.advance_to(1);
        assert!(!sim.lane_items(9).unwrap().is_empty());
        // The game's ids are not the client's: no re-read, whatever they are.
        sim.check_packed(9, 1, 3, 4);
        sim.check_packed(9, 1, 0, 0);
        assert!(sim.take_rereads().is_empty());
    }

    /// Output loader 9 (active, item 5) feeding belt 17, run to tick 40, with client items on both.
    fn loader_feeding_a_belt_at_40() -> BeltSim {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, 17));
        sim.set_shape(east(2, 1, 256, -1));
        sim.set_loader(9, true, 5, 1);
        sim.advance_to(0);
        sim.advance_to(40);
        sim.check_index();
        assert!(uids(&sim, 17).iter().any(|&uid| is_client(uid)), "the belt has client items at 40");
        sim
    }

    /// Late reads (10 ticks back, from tick 30) of the belt and of the loader, in the given order:
    /// the belt is empty, the loader holds four game items.
    fn late_reads(sim: &mut BeltSim, belt_first: bool) {
        let game = [(101, 5, 24, 1), (102, 5, 88, 1), (103, 5, 152, 1), (104, 5, 216, 1)];
        if belt_first {
            sim.set_items(17, 30, &[]);
            sim.set_items(9, 30, &game);
        } else {
            sim.set_items(9, 30, &game);
            sim.set_items(17, 30, &[]);
        }
        sim.check_index();
    }

    /// Only the game's items are left, once each, and no client item is on the belt. The loader is
    /// still active, so the client items it put on itself after tick 30 may stay.
    fn assert_only_game_items(sim: &BeltSim) {
        assert!(uids(sim, 17).iter().all(|&uid| !is_client(uid)), "no client item on the belt");
        let mut game: Vec<u64> = uids(sim, 9).into_iter().chain(uids(sim, 17)).filter(|&uid| !is_client(uid)).collect();
        game.sort_unstable();
        assert_eq!(game, vec![101, 102, 103, 104], "the game's items, once each");
        for uid in uids(sim, 9).into_iter().filter(|&uid| is_client(uid)) {
            assert!(sim.moved[&uid].1 > 30, "client item {uid} on the loader was made before the read");
        }
    }

    #[test]
    fn late_read_of_a_loader_drops_the_items_it_handed_on_read_belt_first() {
        let mut sim = loader_feeding_a_belt_at_40();
        late_reads(&mut sim, true);
        assert_only_game_items(&sim);
    }

    #[test]
    fn late_read_of_a_loader_drops_the_items_it_handed_on_read_loader_first() {
        let mut sim = loader_feeding_a_belt_at_40();
        late_reads(&mut sim, false);
        assert_only_game_items(&sim);
        // The loader's game items run on from tick 30: the first onto the belt, where the client's
        // own copies of what it handed on don't take its room.
        assert_eq!(pos_on(&sim, 17, 101), Some(200));
        assert_eq!(positions(&sim, 9)[..3].to_vec(), vec![8, 72, 136]);
    }

    #[test]
    fn a_late_read_of_a_lane_backed_up_from_the_lane_it_joins_stands_still() {
        let mut sim = BeltSim::default();
        sim.set_shape(east(1, 1, 0, 17));
        sim.set_shape(east(2, 1, 256, -1));
        sim.set_items(17, 0, &[(1, 5, 0, 1), (2, 5, 64, 1), (3, 5, 128, 1), (4, 5, 192, 1), (5, 5, 256, 1)]);
        sim.advance_to(10);
        // Read 4 ticks back: its front is a gap behind the joined lane's back item, as it stays.
        sim.set_items(9, 6, &[(6, 5, 64, 1), (7, 5, 128, 1), (8, 5, 192, 1)]);
        sim.check_index();
        assert_eq!(positions(&sim, 9), vec![64, 128, 192]);
        assert_eq!(positions(&sim, 17), vec![0, 64, 128, 192, 256]);
    }

    #[test]
    fn late_read_of_an_output_loader_drops_the_clients_later_copy_of_a_put_it_lists() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 2, 17));
        sim.set_shape(east(2, 1, 256, -1));
        sim.set_loader(9, true, 5, 1);
        sim.set_items(9, 0, &[(1, 5, 200, 1)]);
        sim.advance_to(10);
        assert!(uids(&sim, 9).iter().any(|&uid| is_client(uid)), "the client put items of its own");
        // The game put its item on tick 0; the client's copy of it came a tick later.
        sim.set_items(9, 0, &[(1, 5, 200, 1), (2, 5, 256, 1)]);
        sim.check_index();
        let pos = positions(&sim, 9);
        assert!(pos.windows(2).all(|w| w[1] - w[0] >= GAP), "{pos:?}");
        assert!(uids(&sim, 9).contains(&2));
    }

    #[test]
    fn late_read_of_an_input_loader_does_not_put_back_an_item_it_took() {
        let mut sim = BeltSim::default();
        sim.set_shape(loader_lane(1, 1, -1));
        sim.set_loader(9, true, 0, 0);
        sim.set_items(9, 0, &[(1, 5, 40, 1)]);
        sim.advance_to(10);
        // Item 1 was taken on tick 6. A read of tick 5 still lists it: it stays out.
        sim.set_items(9, 5, &[(1, 5, 40, 1)]);
        sim.check_index();
        assert!(sim.lane_items(9).unwrap().is_empty());
    }
}
