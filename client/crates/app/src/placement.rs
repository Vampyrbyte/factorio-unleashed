//! Whether the hand's entity can go at a spot: blocked by what stands there, out of the character's
//! reach, or buildable.
//!
//! The check works from the collision boxes and masks in the data dump, the entities and tiles the
//! bridge sent, and the character. It follows the game's rules as far as the client can see them;
//! planet conditions aren't checked (the bridge refuses those with a message). Cliffs block the tiles
//! their turned boxes cover.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use unleashed_assets::CollisionDb;
use unleashed_assets::building::{BuildDb, BuildProto, TileRule};
use unleashed_protocol::{FIXED_ONE, ItemId};
use unleashed_world::walk::Rect;
use unleashed_world::{CHUNK_SIZE, Entity, World};

use crate::ground::turned_cliff;

/// What the check says about a spot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It can go there.
    Buildable,
    /// Something in the way: an entity, the character, or the tiles.
    Blocked,
    /// It could go there, but the character is too far away to build it.
    TooFar,
}

/// The character, for the check: its position and its prototype's build data.
pub struct Builder<'a> {
    pub pos: [f64; 2],
    pub proto: &'a BuildProto,
}

/// What the build preview shows: the hand's entity where it would go.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    /// The item in the hand.
    pub item: ItemId,
    /// The entity it builds.
    pub entity: String,
    /// Snapped, tiles.
    pub pos: [f64; 2],
    /// Facing, 16-way.
    pub dir: u8,
    /// The entity's size, turned.
    pub size: [u32; 2],
    pub verdict: Verdict,
    /// Built as a ghost: Shift held, or none of the item left.
    pub ghost: bool,
    /// The blocked tiles (`blocked_tiles`), for the collision marks; empty unless Blocked.
    pub blocked: Vec<[i64; 2]>,
    /// An underground's partner: how far behind it the one it would pair with is (see underground_hand).
    pub pair: Option<u32>,
}

/// Whether `proto` (named `name`, in `quality`: None for normal) can go at `pos` (tiles, already snapped) facing
/// `dir`.
///
/// `reach`: None for a ghost (no reach); `me`: the character (None: no character check, no reach).
#[allow(clippy::too_many_arguments)]
pub fn check(
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    me: Option<&Builder>,
    reach: Option<f64>,
    quality: Option<&str>,
) -> Verdict {
    let ours = placed_box(proto.collision_box, dir, pos);
    verdict(world, db, name, proto, pos, dir, me, reach, quality, &ours, entities_round(world, &ours))
}

/// `check` from a `Nearby` index of the entities round the spot: the same verdict, looking at the entities of the cells
/// the building's box touches rather than at the chunks round it. The index must hold the spot's box.
#[allow(clippy::too_many_arguments)]
pub fn check_near(
    near: &Nearby,
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    me: Option<&Builder>,
    reach: Option<f64>,
    quality: Option<&str>,
) -> Verdict {
    let ours = placed_box(proto.collision_box, dir, pos);
    verdict(world, db, name, proto, pos, dir, me, reach, quality, &ours, near.near(ours.min, ours.max))
}

/// The verdict of a check of `proto` at `pos` (its box `ours`), from the entities `near` that may be in the way.
#[allow(clippy::too_many_arguments)]
fn verdict<'a>(
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    me: Option<&Builder>,
    reach: Option<f64>,
    quality: Option<&str>,
    ours: &Rect,
    near: impl Iterator<Item = &'a Entity>,
) -> Verdict {
    let blocked = !obstacles(world, db, name, proto, pos, dir, me, ours, quality, near).is_empty()
        || !tile_failures(world, db, proto, pos, dir, ours).is_empty();
    if blocked {
        return Verdict::Blocked;
    }
    if let (Some(reach), Some(me)) = (reach, me) {
        let d = ((pos[0] - me.pos[0]).powi(2) + (pos[1] - me.pos[1]).powi(2)).sqrt();
        if d > reach {
            return Verdict::TooFar;
        }
    }
    Verdict::Buildable
}

/// The tiles (x, y) under the entity's collision box (turned, at `pos`) where something blocks it:
/// a tile whose square overlaps an obstacle's box within our box, a tile whose layers collide with
/// ours (no rules), or a tile failing a rule (rule areas' tiles, even outside our box). Sorted, no
/// repeats. Empty when `check` would find nothing blocking. An identical entity at the spot blocks but
/// marks no tile. `quality` is the held item's (None: normal), as for `check`.
#[allow(clippy::too_many_arguments)]
pub fn blocked_tiles(
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    me: Option<&Builder>,
    quality: Option<&str>,
) -> Vec<[i64; 2]> {
    let ours = placed_box(proto.collision_box, dir, pos);
    let mut tiles = BTreeSet::new();
    for (b, marked) in obstacles(world, db, name, proto, pos, dir, me, &ours, quality, entities_round(world, &ours)) {
        if !marked {
            continue;
        }
        tiles.extend(tiles_in(&b).filter(|&(x, y)| tile_overlaps(&ours, x, y)));
    }
    tiles.extend(tile_failures(world, db, proto, pos, dir, &ours));
    tiles.into_iter().map(|(x, y)| [x, y]).collect()
}

/// Whether two masks collide: false when either is `tiles_only`, or both are the same prototype
/// and either is `not_self`; else whether their layers share one.
pub fn masks_collide(a: &BuildProto, b: &BuildProto, same: bool) -> bool {
    if a.tiles_only || b.tiles_only {
        return false;
    }
    if same && (a.not_self || b.not_self) {
        return false;
    }
    shares(&a.layers, &b.layers)
}

/// A north-facing box turned to `dir` and moved to `pos`, in tiles.
pub(crate) fn placed_box(b: [[f64; 2]; 2], dir: u8, pos: [f64; 2]) -> Rect {
    let [[x1, y1], [x2, y2]] = CollisionDb::turned(b, dir);
    Rect { min: [x1 + pos[0], y1 + pos[1]], max: [x2 + pos[0], y2 + pos[1]] }
}

/// Whether two layer sets have one in common.
fn shares(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    a.iter().any(|l| b.contains(l))
}

/// A building on a spot, as the placement rules see it: its name and quality (None: normal), its prototype and its
/// box there (tiles).
pub(crate) struct OnSpot<'a> {
    pub name: &'a str,
    pub quality: Option<&'a str>,
    pub proto: &'a BuildProto,
    pub rect: Rect,
}

/// Whether two buildings are alike: the same name and quality. An alike one is the same thing, not another tier.
pub(crate) fn alike(held: &OnSpot, other: &OnSpot) -> bool {
    held.name == other.name && held.quality == other.quality
}

/// Whether the held building replaces the one on its spot: not `alike`, and `replaces` (the same fast-replace group,
/// and the other's box inside the held one's). The rule `obstacles` applies, for the areas and wires of a held pole.
pub(crate) fn replaced_by(held: &OnSpot, other: &OnSpot) -> bool {
    !alike(held, other) && replaces(held.proto, &held.rect, other.proto, &other.rect)
}

/// Whether `proto` (its box `ours`) fast-replaces `other` (its box `theirs`): the same fast-replace group,
/// and `theirs` lies inside `ours` (1/256 tile slack), as a splitter covers the belts it replaces. Only for a
/// building that isn't `alike` the held one (the same name and quality); see `obstacles`.
fn replaces(proto: &BuildProto, ours: &Rect, other: &BuildProto, theirs: &Rect) -> bool {
    const SLACK: f64 = 1.0 / 256.0;
    proto.fast_replace.is_some()
        && proto.fast_replace == other.fast_replace
        && theirs.min[0] >= ours.min[0] - SLACK
        && theirs.min[1] >= ours.min[1] - SLACK
        && theirs.max[0] <= ours.max[0] + SLACK
        && theirs.max[1] <= ours.max[1] + SLACK
}

/// The belt family's fast-replace rule (types transport-belt, underground-belt and splitter), from the game's
/// table (capture.py --fast-replace-table): whether `held` (facing `dir`) is built over the placed `other` (the
/// entity `e`), `at_spot` when their centres are the same. `alike`: the same name and quality, else another tier
/// (the table's other-name rows). None when either isn't of the family, or their fast-replace groups differ (or
/// are None). The same underground over the same underground is never built over (the user, in the game).
fn belt_replaces(
    alike: bool,
    held: &BuildProto,
    dir: u8,
    other: &BuildProto,
    e: &Entity,
    at_spot: bool,
) -> Option<bool> {
    if held.fast_replace.is_none() || held.fast_replace != other.fast_replace {
        return None;
    }
    let rel = dir.wrapping_sub(e.dir) & 15;
    let same = rel == 0;
    let rev = rel == 8;
    match (held.kind.as_str(), other.kind.as_str()) {
        ("transport-belt", "transport-belt") => Some(!alike || !same),
        ("transport-belt", "underground-belt") | ("underground-belt", "transport-belt") => Some(same || rev),
        ("underground-belt", "underground-belt") => {
            if alike {
                Some(false)
            } else if e.belt_output {
                Some(rev)
            } else {
                Some(same)
            }
        }
        ("splitter", "splitter") => Some(at_spot && if alike { rev } else { same || rev }),
        ("splitter", "transport-belt" | "underground-belt") | ("transport-belt" | "underground-belt", "splitter") => {
            Some(same)
        }
        _ => None,
    }
}

/// The boxes that are in the way of `ours`, each with whether it is marked (drawn as a collision mark):
/// the static entities and the character that overlap it by the mask rules. Ghosts, entities the data
/// doesn't know and entities whose masks don't collide are skipped. An entity of our fast-replace group
/// inside our box is replaced (not an obstacle). The same entity facing another way at our spot is
/// replaced too. The same entity facing the same way at our spot blocks, but is not marked. Belts,
/// undergrounds and splitters follow the game's own table instead (`belt_replaces`): the same underground
/// blocks in every facing, unmarked. The same name in another quality is another tier: it is replaced only
/// where the table says so, else it blocks and is marked.
#[allow(clippy::too_many_arguments)]
fn obstacles<'a>(
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    me: Option<&Builder>,
    ours: &Rect,
    quality: Option<&str>,
    near: impl Iterator<Item = &'a Entity>,
) -> Vec<(Rect, bool)> {
    let mut out = entity_obstacles(world, db, name, proto, pos, dir, ours, quality, near);
    out.extend(
        me.filter(|m| masks_collide(proto, m.proto, false))
            .map(|m| (character_box(m), true))
            .filter(|(b, _)| b.overlaps(ours)),
    );
    out
}

/// The entities in the chunks round `ours`: the ones in the chunks that `ours` can reach into.
fn entities_round<'w>(world: &'w World, ours: &Rect) -> impl Iterator<Item = &'w Entity> {
    let size = CHUNK_SIZE as f64;
    let lo = [(ours.min[0] / size).floor() as i32 - 1, (ours.min[1] / size).floor() as i32 - 1];
    let hi = [(ours.max[0] / size).floor() as i32 + 1, (ours.max[1] / size).floor() as i32 + 1];
    (lo[0]..=hi[0])
        .flat_map(move |cx| (lo[1]..=hi[1]).map(move |cy| (cx, cy)))
        .filter_map(|key| world.chunks.get(&key))
        .flat_map(|chunk| chunk.entities.iter())
}

/// The side of a cell of `Nearby`, in tiles.
pub const CELL: f64 = 4.0;

/// The world's entities round a place, by cells of `CELL` tiles, for many checks round it (a copy's). A check looks at
/// the entities of the cells its box touches, not at the chunks round it. An entity is in each cell its box touches
/// (the bounds of a cliff's turned box; none for a ghost or an entity without build data, which is then in its own
/// place's cell only) and in the cell of its own place, so `at` finds it there. The cells are a dense grid over the
/// chunks an area touches and one more on each side. What lies beyond the grid is in its edge cells, so a place inside
/// the area finds everything that reaches it.
pub struct Nearby<'w> {
    /// The grid's top left corner, in tiles.
    origin: [f64; 2],
    /// The grid's size, in cells.
    size: [usize; 2],
    cells: Vec<Vec<&'w Entity>>,
    /// Every entity in the grid, each once.
    all: Vec<&'w Entity>,
}

impl<'w> Nearby<'w> {
    /// A grid with no entities in it: nothing is near anything, for a copy that stands alone (the blueprint window's
    /// preview).
    pub fn empty() -> Self {
        Nearby { origin: [0.0, 0.0], size: [1, 1], cells: vec![Vec::new()], all: Vec::new() }
    }

    /// The entities of the chunks `area` (tiles, `min` and `max` corners) touches and one more on each side, in their
    /// cells. `db` gives the boxes.
    pub fn new(world: &'w World, db: &BuildDb, area: Rect) -> Self {
        let size = CHUNK_SIZE as f64;
        let lo = [(area.min[0] / size).floor() as i32 - 1, (area.min[1] / size).floor() as i32 - 1];
        let hi = [(area.max[0] / size).floor() as i32 + 1, (area.max[1] / size).floor() as i32 + 1];
        let cells = [
            (((hi[0] - lo[0] + 1) as f64 * size) / CELL).ceil() as usize,
            (((hi[1] - lo[1] + 1) as f64 * size) / CELL).ceil() as usize,
        ];
        let mut near = Nearby {
            origin: [lo[0] as f64 * size, lo[1] as f64 * size],
            size: cells,
            cells: vec![Vec::new(); cells[0] * cells[1]],
            all: Vec::new(),
        };
        for cx in lo[0]..=hi[0] {
            for cy in lo[1]..=hi[1] {
                let Some(chunk) = world.chunks.get(&(cx, cy)) else { continue };
                for e in &chunk.entities {
                    near.add(world, db, e);
                }
            }
        }
        near
    }

    /// Puts an entity in the cells its box and its place touch.
    fn add(&mut self, world: &World, db: &BuildDb, e: &'w Entity) {
        let at = [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE];
        let (min, max) = match entity_box(world, db, e) {
            Some(b) => ([b.min[0].min(at[0]), b.min[1].min(at[1])], [b.max[0].max(at[0]), b.max[1].max(at[1])]),
            None => (at, at),
        };
        let ([x1, y1], [x2, y2]) = self.cell_range(min, max);
        for cy in y1..=y2 {
            for cx in x1..=x2 {
                self.cells[cy * self.size[0] + cx].push(e);
            }
        }
        self.all.push(e);
    }

    /// The cells (first and last, on each axis, inclusive) that the box `min`..`max` touches, clamped to the grid.
    fn cell_range(&self, min: [f64; 2], max: [f64; 2]) -> ([usize; 2], [usize; 2]) {
        let cell = |v: f64, axis: usize| {
            let c = ((v - self.origin[axis]) / CELL).floor().max(0.0) as usize;
            c.min(self.size[axis] - 1)
        };
        ([cell(min[0], 0), cell(min[1], 1)], [cell(max[0], 0), cell(max[1], 1)])
    }

    /// The entities that may be in the way of the box `min`..`max` (tiles): those in the cells it touches. An entity
    /// can come more than once, which a check doesn't mind.
    pub fn near(&self, min: [f64; 2], max: [f64; 2]) -> impl Iterator<Item = &'w Entity> + '_ {
        let ([x1, y1], [x2, y2]) = self.cell_range(min, max);
        (y1..=y2)
            .flat_map(move |cy| (x1..=x2).map(move |cx| cy * self.size[0] + cx))
            .flat_map(move |i| self.cells[i].iter().copied())
    }

    /// The entities at the place (1/256 tiles): those in its cell.
    pub fn at(&self, x: i64, y: i64) -> impl Iterator<Item = &'w Entity> + '_ {
        let p = [x as f64 / FIXED_ONE, y as f64 / FIXED_ONE];
        self.near(p, p)
    }

    /// Every entity in the grid, each once.
    pub fn all(&self) -> impl Iterator<Item = &'w Entity> + '_ {
        self.all.iter().copied()
    }
}

/// The box an entity takes in a check, as `entity_obstacles` has it: its placed collision box, or for a cliff the
/// bounds of its turned box. None for a ghost, and for an entity whose prototype or building data isn't known.
fn entity_box(world: &World, db: &BuildDb, e: &Entity) -> Option<Rect> {
    if e.ghost.is_some() {
        return None;
    }
    let eproto = world.entity_protos.get(&e.proto)?;
    let theirs = db.entities.get(&eproto.name)?;
    if e.cliff.is_some()
        && let Some(boxes) = db.cliffs.get(&eproto.name)
    {
        return turned_cliff(boxes, e).map(|c| c.bounds());
    }
    let (ox, oy) = (e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE);
    Some(placed_box(theirs.collision_box, e.dir, [ox, oy]))
}

/// The boxes of the static entities among `near` that are in the way, with whether each is marked (see `obstacles`).
/// A cliff gives one marked tile per tile of `ours` its turned box covers.
#[allow(clippy::too_many_arguments)]
fn entity_obstacles<'a>(
    world: &World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    ours: &Rect,
    quality: Option<&str>,
    near: impl Iterator<Item = &'a Entity>,
) -> Vec<(Rect, bool)> {
    let mut out = Vec::new();
    let exact = [(pos[0] * FIXED_ONE).round() as i64, (pos[1] * FIXED_ONE).round() as i64];
    for e in near {
        if e.ghost.is_some() {
            continue;
        }
        let Some(eproto) = world.entity_protos.get(&e.proto) else { continue };
        let Some(theirs) = db.entities.get(&eproto.name) else { continue };
        // The masks go by the name alone; the replacing rules by the name and quality (`alike`).
        let same = eproto.name == name;
        if !masks_collide(proto, theirs, same) {
            continue;
        }
        let alike = same && e.quality.as_deref() == quality;
        // A cliff's box is its piece's, turned, so it blocks the tiles it covers rather than a box of its own.
        if e.cliff.is_some()
            && let Some(boxes) = db.cliffs.get(&eproto.name)
        {
            if let Some(cliff) = turned_cliff(boxes, e).filter(|c| c.overlaps(ours)) {
                for (x, y) in tiles_in(ours) {
                    let tile = Rect { min: [x as f64, y as f64], max: [x as f64 + 1.0, y as f64 + 1.0] };
                    if cliff.overlaps(&tile) {
                        out.push((tile, true));
                    }
                }
            }
            continue;
        }
        let (ox, oy) = (e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE);
        let b = placed_box(theirs.collision_box, e.dir, [ox, oy]);
        if !b.overlaps(ours) {
            continue;
        }
        let at_spot = e.x == exact[0] && e.y == exact[1];
        if let Some(built_over) = belt_replaces(alike, proto, dir, theirs, e, at_spot) {
            if !built_over {
                // Unmarked: the same entity facing the same way at our spot, or the same underground in any facing.
                let unmarked = alike && at_spot && (e.dir == dir || proto.kind == "underground-belt");
                out.push((b, !unmarked));
            }
            continue;
        }
        // The same entity facing another way at our spot would turn it, so it is replaced.
        if alike && at_spot && e.dir != dir {
            continue;
        }
        if !alike && replaces(proto, ours, theirs, &b) {
            continue;
        }
        // The same entity facing the same way at our spot blocks, but is not marked: the game shows it red.
        out.push((b, !(alike && at_spot && e.dir == dir)));
    }
    out
}

/// The ghosts a build of `proto` (named `name`) at `pos` facing `dir` would remove: those whose box (their
/// inner entity's, turned and placed) overlaps ours and whose masks collide with ours (`masks_collide`),
/// from the chunks round our box. Ghosts the data doesn't know are skipped.
pub fn ghosts_under<'w>(
    world: &'w World,
    db: &BuildDb,
    name: &str,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
) -> Vec<&'w Entity> {
    let ours = placed_box(proto.collision_box, dir, pos);
    let mut out = Vec::new();
    for e in entities_round(world, &ours) {
        let Some(inner) = e.ghost else { continue };
        let Some(eproto) = world.entity_protos.get(&inner) else { continue };
        let Some(theirs) = db.entities.get(&eproto.name) else { continue };
        let same = eproto.name == name;
        if !masks_collide(proto, theirs, same) {
            continue;
        }
        let at = [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE];
        if placed_box(theirs.collision_box, e.dir, at).overlaps(&ours) {
            out.push(e);
        }
    }
    out
}

/// The character's own box (not turned), at its position.
fn character_box(me: &Builder) -> Rect {
    let b = me.proto.collision_box;
    Rect { min: [b[0][0] + me.pos[0], b[0][1] + me.pos[1]], max: [b[1][0] + me.pos[0], b[1][1] + me.pos[1]] }
}

/// The tiles a rectangle overlaps (touching an edge doesn't count), as `(x, y)` tile corners.
fn tiles_in(r: &Rect) -> impl Iterator<Item = (i64, i64)> {
    let (x0, x1) = (r.min[0].floor() as i64, r.max[0].ceil() as i64 - 1);
    let (y0, y1) = (r.min[1].floor() as i64, r.max[1].ceil() as i64 - 1);
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

/// The collision layers of the tile at `(x, y)`: None when the world hasn't its chunk, else the
/// tile's layers (empty for a tile the data doesn't know).
fn tile_layers<'a>(world: &'a World, db: &'a BuildDb, x: i64, y: i64) -> Option<&'a HashSet<String>> {
    let id = world.tile_at(x as f64, y as f64)?;
    Some(world.tile_protos.get(&id).and_then(|t| db.tile_layers.get(&t.name)).unwrap_or(&NO_LAYERS))
}

/// The layers of a tile the data doesn't know: none.
static NO_LAYERS: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);

/// Whether a tile (x, y) overlaps the rectangle `r` (touching an edge doesn't count).
fn tile_overlaps(r: &Rect, x: i64, y: i64) -> bool {
    Rect { min: [x as f64, y as f64], max: [x as f64 + 1.0, y as f64 + 1.0] }.overlaps(r)
}

/// The tiles, as `(x, y)`, that stop the building. With tile rules, only the tiles under a rule's
/// area count, against that rule. Without rules, each tile under the box must not share a layer
/// with the building's mask. A tile the world hasn't got blocks.
pub(crate) fn tile_failures(
    world: &World,
    db: &BuildDb,
    proto: &BuildProto,
    pos: [f64; 2],
    dir: u8,
    ours: &Rect,
) -> Vec<(i64, i64)> {
    if proto.tile_rules.is_empty() {
        return tiles_in(ours).filter(|&(x, y)| mask_fails(world, db, proto, x, y)).collect();
    }
    let mut out = Vec::new();
    for rule in &proto.tile_rules {
        out.extend(tiles_in(&rule_area(rule, dir, pos)).filter(|&(x, y)| rule_fails(world, db, rule, x, y)));
    }
    out
}

/// Whether `proto` passes its tile rules at `pos` facing `dir`: the same tiles as `tile_failures`, but
/// stopping at the first failing one. `ours` is the building's box, used when it has no rules.
pub(crate) fn tile_ok(world: &World, db: &BuildDb, proto: &BuildProto, pos: [f64; 2], dir: u8, ours: &Rect) -> bool {
    if proto.tile_rules.is_empty() {
        return tiles_in(ours).all(|(x, y)| !mask_fails(world, db, proto, x, y));
    }
    proto
        .tile_rules
        .iter()
        .all(|rule| tiles_in(&rule_area(rule, dir, pos)).all(|(x, y)| !rule_fails(world, db, rule, x, y)))
}

/// A tile rule's area, turned to `dir` and moved to `pos`, in tiles.
fn rule_area(rule: &TileRule, dir: u8, pos: [f64; 2]) -> Rect {
    let [[x1, y1], [x2, y2]] = CollisionDb::turned(rule.area, dir);
    Rect { min: [x1 + pos[0], y1 + pos[1]], max: [x2 + pos[0], y2 + pos[1]] }
}

/// Whether the tile (x, y) fails the building's mask (with no tile rules): a missing tile, or one
/// whose layers share one with the building's. A tile the world hasn't got counts as failing.
fn mask_fails(world: &World, db: &BuildDb, proto: &BuildProto, x: i64, y: i64) -> bool {
    match tile_layers(world, db, x, y) {
        None => true,
        Some(layers) => shares(layers, &proto.layers),
    }
}

/// Whether the tile (x, y) fails a tile rule: one without the rule's required layers, or with a
/// colliding one. A tile the world hasn't got counts as failing.
fn rule_fails(world: &World, db: &BuildDb, rule: &TileRule, x: i64, y: i64) -> bool {
    match tile_layers(world, db, x, y) {
        None => true,
        Some(layers) => {
            (!rule.required.is_empty() && !shares(layers, &rule.required)) || shares(layers, &rule.colliding)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;
    use unleashed_assets::building::TileRule;

    use unleashed_world::{Chunk, Entity, EntityProto, TILES_PER_CHUNK, TileProto};

    use super::*;

    /// A building prototype with a square box of half-width `h` and the given mask layers.
    fn proto(h: f64, layers: &[&str]) -> BuildProto {
        BuildProto {
            kind: "test".into(),
            size: [1, 1],
            grid: 1,
            rotation: 4,
            fast_replace: None,
            collision_box: [[-h, -h], [h, h]],
            layers: layers.iter().map(|l| l.to_string()).collect(),
            tiles_only: false,
            not_self: false,
            tile_rules: vec![],
            mirrors: false,
            chiral_half: false,
            two_directions: false,
            related_underground: None,
            max_distance: 0,
            quality_mark: 1.0,
            player_made: false,
            minable: false,
        }
    }

    /// The layers a set of names makes.
    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// The test world: grass everywhere in chunk (0, 0), water on tiles x 8-13, y 8-11, and the
    /// entity prototypes the tests place (ids by name in `ids`).
    fn world() -> World {
        let mut w = World::default();
        w.tile_protos.insert(1, TileProto { name: "grass-1".into(), map_colour: [0, 0, 0] });
        w.tile_protos.insert(2, TileProto { name: "water".into(), map_colour: [0, 0, 0] });
        let mut tiles = vec![1u32; TILES_PER_CHUNK];
        for y in 8..=11 {
            for x in 8..=13 {
                tiles[(y * CHUNK_SIZE + x) as usize] = 2;
            }
        }
        w.chunks.insert((0, 0), Chunk { tiles, entities: vec![] });
        for (id, name) in [
            (20, "chest"),
            (21, "belt"),
            (22, "fast-belt"),
            (23, "pump"),
            (24, "character"),
            (25, "pipe"),
            (26, "box"),
            (27, "entity-ghost"),
            (28, "cliff"),
        ] {
            w.entity_protos.insert(
                id,
                EntityProto { name: name.into(), kind: name.into(), selection: [0.0; 4], map_colour: [0, 0, 0] },
            );
        }
        w
    }

    /// The prototypes the checks use, by name.
    fn db() -> BuildDb {
        let grass = set(&["ground_tile"]);
        let water = set(&["water_tile", "player"]);
        let mut tile_layers = HashMap::new();
        tile_layers.insert("grass-1".to_string(), grass);
        tile_layers.insert("water".to_string(), water);

        let mut entities = HashMap::new();
        entities.insert("chest".to_string(), proto(0.35, &["object"]));
        let mut belt = proto(0.4, &["object", "water_tile"]);
        belt.kind = "transport-belt".into();
        belt.fast_replace = Some("belt".into());
        entities.insert("belt".to_string(), belt.clone());
        let mut fast = belt;
        fast.fast_replace = Some("belt".into());
        entities.insert("fast-belt".to_string(), fast);
        entities.insert("box".to_string(), proto(0.35, &["object", "player"]));
        entities.insert("character".to_string(), proto(0.2, &["player"]));
        let mut pipe = proto(0.29, &["object"]);
        pipe.tiles_only = true;
        entities.insert("pipe".to_string(), pipe);
        let mut pump = proto(0.5, &["object"]);
        pump.collision_box = [[-0.6, -1.05], [0.6, 0.3]];
        pump.tile_rules = vec![
            TileRule {
                area: [[-0.4, -0.4], [0.4, 0.4]],
                required: set(&["ground_tile"]),
                colliding: set(&["water_tile"]),
            },
            TileRule { area: [[-1.0, -2.0], [1.0, -1.0]], required: set(&["water_tile"]), colliding: set(&[]) },
        ];
        entities.insert("pump".to_string(), pump);
        BuildDb { entities, tile_layers, ..BuildDb::default() }
    }

    /// An entity of prototype `proto` at `(x, y)` tiles facing `dir`, not a ghost.
    fn entity(proto: u32, x: f64, y: f64, dir: u8) -> Entity {
        Entity {
            unit: 1,
            proto,
            x: (x * 256.0).round() as i64,
            y: (y * 256.0).round() as i64,
            dir,
            copper: vec![],
            lamp: None,
            variation: None,
            tree_colour: None,
            belt_output: false,
            amount: None,
            ghost: None,
            fluid_joined: vec![],
            fluid_open: vec![],
            mirror: false,
            joined: 0,
            heat_joined: 0,
            cliff: None,
            marked: false,
            quality: None,
            upgrade: None,
            view: None,
        }
    }

    /// Adds an entity to the chunk (0, 0).
    fn place(w: &mut World, e: Entity) {
        w.chunks.get_mut(&(0, 0)).unwrap().entities.push(e);
    }

    /// The verdict for `name` at `pos` facing north, with no character and no reach.
    fn at(w: &World, db: &BuildDb, name: &str, pos: [f64; 2]) -> Verdict {
        check(w, db, name, &db.entities[name], pos, 0, None, None, None)
    }

    #[test]
    fn a_cliff_blocks_the_tiles_its_turned_box_covers() {
        let mut w = world();
        // A small dump as the game gives it: the cliff's box has its turn as a third element.
        let dump = json!({
            "tile": {"grass-1": {"collision_mask": {"layers": {"ground_tile": true}}}},
            "container": {"chest": {
                "collision_box": [[-0.35, -0.35], [0.35, 0.35]],
                "collision_mask": {"layers": {"object": true}},
            }},
            "cliff": {"cliff": {
                "collision_box": [[-0.99, -0.49], [0.99, 0.49], 0],
                "collision_mask": {"layers": {"object": true}},
                "orientations": {"east_to_south": {"collision_bounding_box": [[-0.2, -0.4], [1.7, 2.9], 0.125]}},
            }},
        });
        let db = BuildDb::from_dump(&dump);
        let mut cliff = entity(28, 4.0, 4.0, 0);
        cliff.cliff = Some("east_to_south");
        place(&mut w, cliff);
        assert_eq!(at(&w, &db, "chest", [4.5, 5.5]), Verdict::Blocked);
        assert_eq!(blocked_tiles(&w, &db, "chest", &db.entities["chest"], [4.5, 5.5], 0, None, None), vec![[4, 5]]);
        assert_eq!(at(&w, &db, "chest", [3.5, 4.0]), Verdict::Buildable);
    }

    #[test]
    fn check_near_agrees_with_check_at_every_spot_of_a_grid_in_a_mixed_world() {
        let mut w = world();
        w.chunks.insert((1, 0), Chunk { tiles: vec![1; TILES_PER_CHUNK], entities: vec![] });
        w.entity_protos.insert(
            29,
            EntityProto { name: "large".into(), kind: "large".into(), selection: [0.0; 4], map_colour: [0, 0, 0] },
        );
        let dump = json!({
            "tile": {"grass-1": {"collision_mask": {"layers": {"ground_tile": true}}}},
            "container": {
                "chest": {
                    "collision_box": [[-0.35, -0.35], [0.35, 0.35]],
                    "collision_mask": {"layers": {"object": true}},
                },
                "large": {"collision_box": [[-1.9, -1.9], [1.9, 1.9]], "collision_mask": {"layers": {"object": true}}},
            },
            "cliff": {"cliff": {
                "collision_box": [[-0.99, -0.49], [0.99, 0.49], 0],
                "collision_mask": {"layers": {"object": true}},
                "orientations": {"east_to_south": {"collision_bounding_box": [[-0.2, -0.4], [1.7, 2.9], 0.125]}},
            }},
        });
        let db = BuildDb::from_dump(&dump);
        place(&mut w, entity(20, 6.0, 2.0, 0));
        place(&mut w, entity(20, 12.5, 6.5, 0));
        place(&mut w, entity(21, 3.5, 12.5, 4));
        place(&mut w, Entity { ghost: Some(20), ..entity(27, 9.5, 2.5, 0) });
        // A large building across a cell's edge (x = 4), and one across the chunk's edge (x = 32, in chunk (1, 0)).
        place(&mut w, entity(29, 4.2, 20.0, 0));
        w.chunks.get_mut(&(1, 0)).unwrap().entities.push(entity(29, 31.8, 5.5, 0));
        let mut cliff = entity(28, 16.0, 16.0, 0);
        cliff.cliff = Some("east_to_south");
        place(&mut w, cliff);
        let near = Nearby::new(&w, &db, Rect { min: [0.0, 0.0], max: [40.0, 40.0] });
        for name in ["chest", "large"] {
            let proto = &db.entities[name];
            for ix in 0..=80 {
                for iy in 0..=80 {
                    let pos = [ix as f64 * 0.5, iy as f64 * 0.5];
                    let want = check(&w, &db, name, proto, pos, 0, None, None, None);
                    let got = check_near(&near, &w, &db, name, proto, pos, 0, None, None, None);
                    assert_eq!(got, want, "{name} at {pos:?}");
                }
            }
        }
        // The grid really had blocked and open spots in it, so the agreement is not trivial.
        assert_eq!(at(&w, &db, "large", [4.5, 20.0]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "chest", [20.5, 20.5]), Verdict::Buildable);
    }

    #[test]
    fn a_chest_on_grass_is_buildable() {
        let w = world();
        assert_eq!(at(&w, &db(), "chest", [5.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn an_entity_in_the_way_blocks_even_the_same_chest_at_the_exact_spot() {
        let mut w = world();
        place(&mut w, entity(20, 5.5, 5.5, 0));
        let db = db();
        assert_eq!(at(&w, &db, "chest", [5.5, 5.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "box", [5.5, 5.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "chest", [5.5, 5.75]), Verdict::Blocked);
    }

    #[test]
    fn an_identical_belt_at_the_spot_blocks_it_but_one_facing_another_way_does_not() {
        let mut w = world();
        place(&mut w, entity(21, 5.5, 5.5, 4));
        let db = db();
        let belt = &db.entities["belt"];
        // The same belt facing the same way changes nothing: the spot is blocked, but not marked (the
        // game shows it red with no mark).
        assert_eq!(check(&w, &db, "belt", belt, [5.5, 5.5], 4, None, None, None), Verdict::Blocked);
        assert!(blocked_tiles(&w, &db, "belt", belt, [5.5, 5.5], 4, None, None).is_empty());
        // The same belt facing another way would turn it, so it is buildable.
        assert_eq!(check(&w, &db, "belt", belt, [5.5, 5.5], 0, None, None, None), Verdict::Buildable);
    }

    #[test]
    fn belts_replace_belts_at_the_same_spot() {
        let mut w = world();
        place(&mut w, entity(21, 5.5, 5.5, 0));
        let db = db();
        assert_eq!(check(&w, &db, "belt", &db.entities["belt"], [5.5, 5.5], 4, None, None, None), Verdict::Buildable);
        assert_eq!(at(&w, &db, "fast-belt", [5.5, 5.5]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "chest", [5.5, 5.5]), Verdict::Blocked);
    }

    #[test]
    fn water_stops_what_has_water_in_its_mask_only() {
        let w = world();
        let db = db();
        assert_eq!(at(&w, &db, "belt", [10.5, 10.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "chest", [10.5, 10.5]), Verdict::Buildable);
    }

    #[test]
    fn a_ghost_is_no_obstacle() {
        let mut w = world();
        let mut g = entity(27, 5.5, 5.5, 0);
        g.ghost = Some(20);
        place(&mut w, g);
        assert_eq!(at(&w, &db(), "chest", [5.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn the_character_blocks_only_what_shares_its_layers() {
        let w = world();
        let db = db();
        let character = &db.entities["character"];
        let me = Builder { pos: [5.5, 5.5], proto: character };
        let check_at =
            |name: &str, pos: [f64; 2]| check(&w, &db, name, &db.entities[name], pos, 0, Some(&me), None, None);
        assert_eq!(check_at("chest", [5.5, 5.5]), Verdict::Buildable);
        assert_eq!(check_at("box", [5.5, 5.5]), Verdict::Blocked);
        assert_eq!(check_at("box", [7.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn reach_limits_a_build_but_not_a_ghost() {
        let w = world();
        let db = db();
        let character = &db.entities["character"];
        let me = Builder { pos: [0.5, 0.5], proto: character };
        let chest = &db.entities["chest"];
        let go = |pos: [f64; 2], reach: Option<f64>| check(&w, &db, "chest", chest, pos, 0, Some(&me), reach, None);
        assert_eq!(go([6.5, 0.5], Some(5.0)), Verdict::TooFar);
        assert_eq!(go([4.5, 0.5], Some(5.0)), Verdict::Buildable);
        assert_eq!(go([20.5, 0.5], None), Verdict::Buildable);
    }

    #[test]
    fn a_pipe_ignores_entities_and_only_meets_tiles() {
        let mut w = world();
        place(&mut w, entity(20, 5.5, 5.5, 0));
        assert_eq!(at(&w, &db(), "pipe", [5.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn a_pump_needs_water_ahead_and_grass_under_it() {
        let w = world();
        let db = db();
        assert_eq!(at(&w, &db, "pump", [10.5, 12.5]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "pump", [5.5, 5.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "pump", [10.5, 10.5]), Verdict::Blocked);
    }

    #[test]
    fn a_spot_in_a_chunk_the_world_hasnt_got_is_blocked() {
        let w = world();
        assert_eq!(at(&w, &db(), "chest", [100.5, 100.5]), Verdict::Blocked);
    }

    #[test]
    fn masks_collide_follows_tiles_only_self_and_layers() {
        let a = proto(0.3, &["object"]);
        let b = proto(0.3, &["object", "player"]);
        let c = proto(0.3, &["player"]);
        assert!(masks_collide(&a, &b, false));
        assert!(!masks_collide(&a, &c, false));
        let mut pipe = a.clone();
        pipe.tiles_only = true;
        assert!(!masks_collide(&pipe, &b, false));
        let mut alone = a.clone();
        alone.not_self = true;
        assert!(!masks_collide(&alone, &a, true));
        assert!(masks_collide(&alone, &a, false));
    }

    #[test]
    fn tiles_in_takes_only_tiles_the_box_overlaps() {
        let r = Rect { min: [5.0, 5.5], max: [6.0, 7.5] };
        let tiles: Vec<_> = tiles_in(&r).collect();
        assert_eq!(tiles, vec![(5, 5), (5, 6), (5, 7)]);
    }

    /// Adds the fixtures the edge-case tests use, to the world and the db: a 3x3 "assembler" and a
    /// "wet-assembler" that also masks water, a 2x1 "wide" that turns (and "wide-fast", its
    /// fast-replace twin), and a 1x1 "block" with half-tile edges. Ids 30 to 34 in the world.
    fn edge_fixtures(w: &mut World, db: &mut BuildDb) {
        for (id, name) in [(30, "assembler"), (31, "wet-assembler"), (32, "wide"), (33, "wide-fast"), (34, "block")] {
            w.entity_protos.insert(
                id,
                EntityProto { name: name.into(), kind: name.into(), selection: [0.0; 4], map_colour: [0, 0, 0] },
            );
        }
        let mut assembler = proto(1.4, &["object"]);
        assembler.size = [3, 3];
        let mut wet = assembler.clone();
        wet.layers = set(&["object", "water_tile"]);
        let wide = BuildProto {
            size: [2, 1],
            rotation: 4,
            fast_replace: Some("wide".into()),
            collision_box: [[-0.9, -0.4], [0.9, 0.4]],
            ..proto(0.5, &["object"])
        };
        db.entities.insert("assembler".into(), assembler);
        db.entities.insert("wet-assembler".into(), wet);
        db.entities.insert("wide".into(), wide.clone());
        db.entities.insert("wide-fast".into(), wide);
        db.entities.insert("block".into(), proto(0.5, &["object"]));
    }

    /// Adds the belt family's fixtures: "ug" and "fast-ug" (underground-belt), "splitter" and
    /// "fast-splitter" (2x1, box x -0.9 to 0.9, y -0.4 to 0.4), all in the belts' fast-replace group "belt".
    /// Ids 40 to 43 in the world.
    fn belt_family(w: &mut World, db: &mut BuildDb) {
        for (id, name) in [(40, "ug"), (41, "fast-ug"), (42, "splitter"), (43, "fast-splitter")] {
            w.entity_protos.insert(
                id,
                EntityProto { name: name.into(), kind: name.into(), selection: [0.0; 4], map_colour: [0, 0, 0] },
            );
        }
        let underground = BuildProto {
            kind: "underground-belt".into(),
            fast_replace: Some("belt".into()),
            ..proto(0.4, &["object", "water_tile"])
        };
        let splitter = BuildProto {
            kind: "splitter".into(),
            size: [2, 1],
            fast_replace: Some("belt".into()),
            collision_box: [[-0.9, -0.4], [0.9, 0.4]],
            ..proto(0.5, &["object", "water_tile"])
        };
        db.entities.insert("ug".into(), underground.clone());
        db.entities.insert("fast-ug".into(), underground);
        db.entities.insert("splitter".into(), splitter.clone());
        db.entities.insert("fast-splitter".into(), splitter);
    }

    /// The verdict for `name` at `pos` facing `dir`, with no character and no reach.
    fn dir_at(w: &World, db: &BuildDb, name: &str, pos: [f64; 2], dir: u8) -> Verdict {
        check(w, db, name, &db.entities[name], pos, dir, None, None, None)
    }

    #[test]
    fn a_belt_goes_over_a_splitter_only_facing_its_way() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(42, 4.0, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 4), Verdict::Blocked);
        assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 8), Verdict::Blocked);
        assert_eq!(blocked_tiles(&w, &db, "belt", &db.entities["belt"], [3.5, 3.5], 4, None, None), vec![[3, 3]]);
    }

    #[test]
    fn belts_and_undergrounds_replace_each_other_the_same_or_reverse_way() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        for belt_output in [false, true] {
            let mut w = world();
            belt_family(&mut w, &mut db);
            let mut ug = entity(40, 3.5, 3.5, 0);
            ug.belt_output = belt_output;
            place(&mut w, ug);
            assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 0), Verdict::Buildable);
            assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 8), Verdict::Buildable);
            assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 4), Verdict::Blocked);
            assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 12), Verdict::Blocked);
        }
        let mut w = world();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(21, 3.5, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], 8), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], 4), Verdict::Blocked);
    }

    #[test]
    fn another_tier_of_underground_upgrades_an_entrance_its_way_and_an_exit_reversed() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        let mut entrance = entity(40, 3.5, 3.5, 0);
        entrance.belt_output = false;
        place(&mut w, entrance);
        assert_eq!(dir_at(&w, &db, "fast-ug", [3.5, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "fast-ug", [3.5, 3.5], 8), Verdict::Blocked);

        let mut w = world();
        belt_family(&mut w, &mut db);
        let mut exit = entity(40, 3.5, 3.5, 0);
        exit.belt_output = true;
        place(&mut w, exit);
        assert_eq!(dir_at(&w, &db, "fast-ug", [3.5, 3.5], 8), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "fast-ug", [3.5, 3.5], 0), Verdict::Blocked);
    }

    #[test]
    fn the_same_underground_over_an_underground_is_red_without_a_mark() {
        for belt_output in [false, true] {
            let mut w = world();
            let mut db = db();
            belt_family(&mut w, &mut db);
            let mut ug = entity(40, 3.5, 3.5, 0);
            ug.belt_output = belt_output;
            place(&mut w, ug);
            for d in [0, 4, 8, 12] {
                assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], d), Verdict::Blocked);
                assert!(blocked_tiles(&w, &db, "ug", &db.entities["ug"], [3.5, 3.5], d, None, None).is_empty());
            }
        }
    }

    #[test]
    fn another_tier_of_underground_the_wrong_way_is_marked() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        let mut entrance = entity(40, 3.5, 3.5, 0);
        entrance.belt_output = false;
        place(&mut w, entrance);
        assert_eq!(dir_at(&w, &db, "fast-ug", [3.5, 3.5], 4), Verdict::Blocked);
        assert_eq!(blocked_tiles(&w, &db, "fast-ug", &db.entities["fast-ug"], [3.5, 3.5], 4, None, None), vec![[3, 3]]);
    }

    #[test]
    fn a_splitter_goes_over_belts_and_undergrounds_facing_its_way() {
        let mut db = db();
        let mut w = world();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(21, 3.5, 3.5, 0));
        place(&mut w, entity(21, 4.5, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 8), Verdict::Blocked);

        let mut w = world();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(21, 3.5, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 0), Verdict::Buildable);

        let mut w = world();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(21, 3.5, 3.5, 0));
        place(&mut w, entity(21, 4.5, 3.5, 4));
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 0), Verdict::Blocked);

        let mut w = world();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(40, 3.5, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 8), Verdict::Blocked);
    }

    #[test]
    fn an_underground_goes_over_a_splitter_only_facing_its_way() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(42, 4.0, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "ug", [3.5, 3.5], 8), Verdict::Blocked);
    }

    #[test]
    fn a_splitter_over_a_splitter_needs_the_exact_spot() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(42, 4.0, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 8), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "splitter", [4.0, 3.5], 0), Verdict::Blocked);
        assert!(blocked_tiles(&w, &db, "splitter", &db.entities["splitter"], [4.0, 3.5], 0, None, None).is_empty());
        assert_eq!(dir_at(&w, &db, "splitter", [5.0, 3.5], 0), Verdict::Blocked);
        assert_eq!(dir_at(&w, &db, "fast-splitter", [4.0, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "fast-splitter", [4.0, 3.5], 8), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "fast-splitter", [5.0, 3.5], 0), Verdict::Blocked);
    }

    #[test]
    fn another_tier_of_belt_upgrades_a_belt_facing_its_way() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        place(&mut w, entity(21, 3.5, 3.5, 0));
        assert_eq!(dir_at(&w, &db, "fast-belt", [3.5, 3.5], 0), Verdict::Buildable);
        assert_eq!(dir_at(&w, &db, "belt", [3.5, 3.5], 0), Verdict::Blocked);
    }

    /// The verdict for `name` at `pos` facing `dir`, held in `quality` (None: normal), with no character and no reach.
    fn in_quality(w: &World, db: &BuildDb, name: &str, pos: [f64; 2], dir: u8, quality: Option<&str>) -> Verdict {
        check(w, db, name, &db.entities[name], pos, dir, None, None, quality)
    }

    /// An entity of `proto` at `(x, y)` tiles facing `dir` in `quality` (None: normal).
    fn in_quality_entity(proto: u32, x: f64, y: f64, dir: u8, quality: Option<&str>) -> Entity {
        Entity { quality: quality.map(String::from), ..entity(proto, x, y, dir) }
    }

    #[test]
    fn a_belt_of_another_quality_is_replaced_in_every_direction() {
        // Both ways round: the held one is the other quality, or the placed one is.
        for (held, placed) in [(None, Some("rare")), (Some("rare"), None)] {
            let mut w = world();
            let mut db = db();
            belt_family(&mut w, &mut db);
            place(&mut w, in_quality_entity(21, 3.5, 3.5, 0, placed));
            for d in [0, 4, 8, 12] {
                assert_eq!(in_quality(&w, &db, "belt", [3.5, 3.5], d, held), Verdict::Buildable, "facing {d}");
                assert!(blocked_tiles(&w, &db, "belt", &db.entities["belt"], [3.5, 3.5], d, None, held).is_empty());
            }
        }
    }

    #[test]
    fn the_same_quality_keeps_the_belt_rules_of_its_name() {
        let mut w = world();
        let mut db = db();
        belt_family(&mut w, &mut db);
        place(&mut w, in_quality_entity(21, 3.5, 3.5, 0, Some("rare")));
        assert_eq!(
            in_quality(&w, &db, "belt", [3.5, 3.5], 0, Some("rare")),
            Verdict::Blocked,
            "the same belt, same way"
        );
        assert!(blocked_tiles(&w, &db, "belt", &db.entities["belt"], [3.5, 3.5], 0, None, Some("rare")).is_empty());
        assert_eq!(in_quality(&w, &db, "belt", [3.5, 3.5], 4, Some("rare")), Verdict::Buildable, "turned");
        assert_eq!(in_quality(&w, &db, "belt", [3.5, 3.5], 0, None), Verdict::Buildable, "a normal one replaces it");
    }

    #[test]
    fn a_splitter_of_another_quality_is_replaced_facing_its_way_or_back_only() {
        for (held, placed) in [(None, Some("rare")), (Some("rare"), None)] {
            let mut w = world();
            let mut db = db();
            belt_family(&mut w, &mut db);
            place(&mut w, in_quality_entity(42, 4.0, 3.5, 0, placed));
            assert_eq!(in_quality(&w, &db, "splitter", [4.0, 3.5], 0, held), Verdict::Buildable, "the same way");
            assert_eq!(in_quality(&w, &db, "splitter", [4.0, 3.5], 8, held), Verdict::Buildable, "the opposite way");
            assert_eq!(in_quality(&w, &db, "splitter", [4.0, 3.5], 4, held), Verdict::Blocked, "across: refused");
            assert!(
                !blocked_tiles(&w, &db, "splitter", &db.entities["splitter"], [4.0, 3.5], 4, None, held).is_empty()
            );
        }
    }

    #[test]
    fn an_underground_of_another_quality_follows_the_entrance_and_exit_rows() {
        for (held, placed) in [(None, Some("rare")), (Some("rare"), None)] {
            // An entrance is replaced facing its way only.
            let mut w = world();
            let mut db = db();
            belt_family(&mut w, &mut db);
            let mut entrance = in_quality_entity(40, 3.5, 3.5, 0, placed);
            entrance.belt_output = false;
            place(&mut w, entrance);
            assert_eq!(in_quality(&w, &db, "ug", [3.5, 3.5], 0, held), Verdict::Buildable, "entrance, its way");
            assert_eq!(in_quality(&w, &db, "ug", [3.5, 3.5], 8, held), Verdict::Blocked, "entrance, reversed");

            // An exit is replaced reversed only.
            let mut w = world();
            belt_family(&mut w, &mut db);
            let mut exit = in_quality_entity(40, 3.5, 3.5, 0, placed);
            exit.belt_output = true;
            place(&mut w, exit);
            assert_eq!(in_quality(&w, &db, "ug", [3.5, 3.5], 8, held), Verdict::Buildable, "exit, reversed");
            assert_eq!(in_quality(&w, &db, "ug", [3.5, 3.5], 0, held), Verdict::Blocked, "exit, its way");
        }
    }

    #[test]
    fn a_building_without_a_fast_replace_group_blocks_and_is_marked_in_another_quality() {
        for (held, placed) in [(None, Some("rare")), (Some("rare"), None)] {
            let mut w = world();
            let db = db();
            place(&mut w, in_quality_entity(20, 5.5, 5.5, 0, placed));
            for d in [0, 8] {
                assert_eq!(in_quality(&w, &db, "chest", [5.5, 5.5], d, held), Verdict::Blocked, "facing {d}");
            }
            assert_eq!(blocked_tiles(&w, &db, "chest", &db.entities["chest"], [5.5, 5.5], 0, None, held), vec![[5, 5]]);
        }
    }

    #[test]
    fn a_building_of_another_quality_in_its_fast_replace_group_is_replaced_in_every_direction() {
        // Both ways round: the held one is the other quality, or the placed one is.
        for (held, placed) in [(None, Some("rare")), (Some("rare"), None)] {
            let mut w = world();
            let mut db = db();
            db.entities.get_mut("chest").unwrap().fast_replace = Some("chest".into());
            place(&mut w, in_quality_entity(20, 5.5, 5.5, 0, placed));
            for d in [0, 4, 8, 12] {
                assert_eq!(in_quality(&w, &db, "chest", [5.5, 5.5], d, held), Verdict::Buildable, "facing {d}");
                assert!(
                    blocked_tiles(&w, &db, "chest", &db.entities["chest"], [5.5, 5.5], d, None, held).is_empty(),
                    "facing {d}"
                );
            }
        }
    }

    #[test]
    fn the_same_quality_of_a_fast_replace_group_blocks_unmarked_only_facing_the_same_way() {
        let mut w = world();
        let mut db = db();
        db.entities.get_mut("chest").unwrap().fast_replace = Some("chest".into());
        place(&mut w, in_quality_entity(20, 5.5, 5.5, 0, Some("rare")));
        assert_eq!(in_quality(&w, &db, "chest", [5.5, 5.5], 0, Some("rare")), Verdict::Blocked, "the same way");
        assert!(
            blocked_tiles(&w, &db, "chest", &db.entities["chest"], [5.5, 5.5], 0, None, Some("rare")).is_empty(),
            "the same way is not marked"
        );
        assert_eq!(in_quality(&w, &db, "chest", [5.5, 5.5], 8, Some("rare")), Verdict::Buildable, "turned");
        assert_eq!(in_quality(&w, &db, "chest", [5.5, 5.5], 0, None), Verdict::Buildable, "a normal one replaces it");
    }

    #[test]
    fn a_chest_beside_a_chest_is_buildable() {
        let mut w = world();
        place(&mut w, entity(20, 5.5, 5.5, 0));
        assert_eq!(at(&w, &db(), "chest", [6.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn boxes_that_only_touch_do_not_block() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        // The block at 5.5 spans 5.0..6.0 exactly. At 6.5 it spans 6.0..7.0 (touching): clear. At
        // 6.4 it spans 5.9..6.9 (overlapping): blocked.
        place(&mut w, entity(34, 5.5, 5.5, 0));
        assert_eq!(at(&w, &db, "block", [6.5, 5.5]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "block", [6.4, 5.5]), Verdict::Blocked);
    }

    #[test]
    fn a_belt_beside_an_assembler_is_judged_by_the_edges() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        // The assembler at 10.5 spans x 9.1..11.9. A belt at 12.5 spans 12.1..12.9, clear of it;
        // a belt at 11.5 spans 11.1..11.9, inside it.
        place(&mut w, entity(30, 10.5, 20.5, 0));
        assert_eq!(at(&w, &db, "belt", [12.5, 20.5]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "belt", [11.5, 20.5]), Verdict::Blocked);
    }

    #[test]
    fn an_entity_across_a_chunk_edge_blocks() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        // The assembler centre is at x 32.5, in chunk (1, 0): it spans x 31.1..33.9.
        w.chunks.insert((1, 0), Chunk { tiles: vec![1; TILES_PER_CHUNK], entities: vec![entity(30, 32.5, 5.5, 0)] });
        // A chest at 31.5 spans 31.15..31.85 (inside the assembler, across the chunk edge). At 30.5
        // it spans 30.15..30.85, clear of 31.1.
        assert_eq!(at(&w, &db, "chest", [31.5, 5.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "chest", [30.5, 5.5]), Verdict::Buildable);
    }

    #[test]
    fn negative_coordinates_use_their_own_chunks() {
        let mut w = world();
        let db = db();
        // Chunk (-1, -1) is all grass, with a chest at -0.5, -0.5.
        w.chunks.insert((-1, -1), Chunk { tiles: vec![1; TILES_PER_CHUNK], entities: vec![entity(20, -0.5, -0.5, 0)] });
        assert_eq!(at(&w, &db, "chest", [-0.5, -0.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "box", [-0.5, -0.5]), Verdict::Blocked);
        // A chest at -1.5 spans -1.85..-1.15, clear of the chest at -0.5 (-0.85..-0.15).
        assert_eq!(at(&w, &db, "chest", [-1.5, -0.5]), Verdict::Buildable);
    }

    #[test]
    fn a_three_by_three_on_tile_edges_meets_only_the_tiles_it_covers() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        // Water on tile (7, 25) only.
        w.chunks.get_mut(&(0, 0)).unwrap().tiles[(25 * CHUNK_SIZE + 7) as usize] = 2;
        // At 5.5 the 3x3 spans x 4.1..6.9: it stops short of tile 7, so the wet one is clear.
        assert_eq!(at(&w, &db, "assembler", [5.5, 25.5]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "wet-assembler", [5.5, 25.5]), Verdict::Buildable);
        // At 6.5 it spans 5.1..7.9: it reaches tile 7, so the wet one is blocked; the dry one is not.
        assert_eq!(at(&w, &db, "wet-assembler", [6.5, 25.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "assembler", [6.5, 25.5]), Verdict::Buildable);
        // At 4.5 it spans 3.1..5.9 (tiles 3 to 5): clear.
        assert_eq!(at(&w, &db, "wet-assembler", [4.5, 25.5]), Verdict::Buildable);
    }

    #[test]
    fn a_turned_entity_blocks_by_its_turned_box() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        // The wide at 15.0, 15.5 facing east: its box is turned to x 14.6..15.4, y 14.6..16.4.
        place(&mut w, entity(32, 15.0, 15.5, 4));
        assert_eq!(at(&w, &db, "chest", [15.5, 14.5]), Verdict::Blocked);
        assert_eq!(at(&w, &db, "chest", [15.0, 16.9]), Verdict::Buildable);
        assert_eq!(at(&w, &db, "chest", [16.5, 15.5]), Verdict::Buildable);
    }

    #[test]
    fn a_wide_entity_replaces_the_belts_of_its_group_inside_it() {
        // A fresh world and db, with the "wide" in the belts' fast-replace group.
        let grouped = || {
            let mut w = world();
            let mut db = db();
            edge_fixtures(&mut w, &mut db);
            db.entities.get_mut("wide").unwrap().fast_replace = Some("belt".into());
            (w, db)
        };
        // Two belts inside the wide's box (x 14.1..15.9, y 15.1..15.9) are replaced by it.
        let (mut w, db) = grouped();
        place(&mut w, entity(21, 14.5, 15.5, 0));
        place(&mut w, entity(21, 15.5, 15.5, 0));
        assert_eq!(at(&w, &db, "wide", [15.0, 15.5]), Verdict::Buildable);

        // A belt inside it and a chest inside it: the chest is not of the group, so it blocks.
        let (mut w, db) = grouped();
        place(&mut w, entity(21, 14.5, 15.5, 0));
        place(&mut w, entity(20, 15.5, 15.5, 0));
        assert_eq!(at(&w, &db, "wide", [15.0, 15.5]), Verdict::Blocked);

        // A wide inside a belt's spot is not inside the belt, so the belt is blocked by it.
        let (mut w, db) = grouped();
        place(&mut w, entity(32, 15.0, 15.5, 0));
        assert_eq!(at(&w, &db, "belt", [14.5, 15.5]), Verdict::Blocked);
    }

    #[test]
    fn ghosts_under_lists_the_ghosts_our_box_overlaps() {
        let mut w = world();
        let db = db();
        for x in [5.5, 8.5] {
            let mut g = entity(27, x, 5.5, 0);
            g.ghost = Some(20);
            place(&mut w, g);
        }
        place(&mut w, entity(20, 6.5, 5.5, 0));
        let chest = &db.entities["chest"];
        let under = ghosts_under(&w, &db, "chest", chest, [5.5, 5.5], 0);
        assert_eq!(under.len(), 1);
        assert_eq!(under[0].x, 5 * 256 + 128);
        assert!(ghosts_under(&w, &db, "chest", chest, [7.5, 5.5], 0).is_empty());
    }

    #[test]
    fn fast_replace_needs_the_same_turned_footprint() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        place(&mut w, entity(32, 15.0, 15.5, 0));
        // "wide-fast" shares the group and the footprint facing north: it replaces the wide.
        assert_eq!(at(&w, &db, "wide-fast", [15.0, 15.5]), Verdict::Buildable);
        // Facing east the footprint is 1x2 against 2x1: no replacement, and the boxes overlap.
        assert_eq!(
            check(&w, &db, "wide-fast", &db.entities["wide-fast"], [15.0, 15.5], 4, None, None, None),
            Verdict::Blocked
        );
        // The same name always replaces at the exact spot (the bridge turns it), whatever its footprint.
        assert_eq!(check(&w, &db, "wide", &db.entities["wide"], [15.0, 15.5], 4, None, None, None), Verdict::Buildable);
    }

    #[test]
    fn a_south_facing_pump_needs_water_ahead_turned_round() {
        let w = world();
        let db = db();
        let pump = &db.entities["pump"];
        // Facing south (dir 8) the pump's box is north's turned 180 degrees: x -0.6..0.6, y -0.3..1.05.
        // Its rule areas: the first is x -0.4..0.4, y -0.4..0.4 (unchanged); the second, north's
        // [[-1, -2], [1, -1]], is [[-1, 1], [1, 2]].
        // At 10.5, 7.5 the second rule covers x 9.5..11.5, y 8.5..9.5: all water. The first covers
        // x 10.1..10.9, y 7.1..7.9: grass. Buildable.
        assert_eq!(check(&w, &db, "pump", pump, [10.5, 7.5], 8, None, None, None), Verdict::Buildable);
        // At 10.5, 6.5 the second rule covers y 7.5..8.5, which includes grass in row 7. Blocked.
        assert_eq!(check(&w, &db, "pump", pump, [10.5, 6.5], 8, None, None, None), Verdict::Blocked);
    }

    #[test]
    fn a_chest_under_an_assembler_blocks_one_tile() {
        let mut w = world();
        let mut db = db();
        edge_fixtures(&mut w, &mut db);
        place(&mut w, entity(20, 5.5, 5.5, 0));
        // The assembler at 6.5 spans 5.1..7.9; the chest spans 5.15..5.85, all in tile (5, 5).
        let assembler = &db.entities["assembler"];
        assert_eq!(check(&w, &db, "assembler", assembler, [6.5, 6.5], 0, None, None, None), Verdict::Blocked);
        assert_eq!(blocked_tiles(&w, &db, "assembler", assembler, [6.5, 6.5], 0, None, None), vec![[5, 5]]);
    }

    #[test]
    fn a_belt_on_water_blocks_its_one_water_tile() {
        let w = world();
        let db = db();
        assert_eq!(blocked_tiles(&w, &db, "belt", &db.entities["belt"], [10.5, 10.5], 0, None, None), vec![[10, 10]]);
    }

    #[test]
    fn a_pump_without_water_ahead_lists_its_rule_tiles_outside_its_box() {
        let w = world();
        let db = db();
        // Rule 1 (tile (5, 5)) passes: grass and no water. Rule 2 is x 4.5..6.5, y 3.5..4.5 at 5.5,
        // so tiles x 4..6 and y 3..4, all grass: all six fail. The pump's own box (x 4.9..6.1,
        // y 4.45..5.8) doesn't reach row 3, so these tiles are outside it.
        let pump = &db.entities["pump"];
        assert_eq!(
            blocked_tiles(&w, &db, "pump", pump, [5.5, 5.5], 0, None, None),
            vec![[4, 3], [4, 4], [5, 3], [5, 4], [6, 3], [6, 4]]
        );
    }

    #[test]
    fn a_buildable_spot_has_no_blocked_tiles() {
        let w = world();
        let db = db();
        assert!(blocked_tiles(&w, &db, "chest", &db.entities["chest"], [2.5, 2.5], 0, None, None).is_empty());
        assert!(blocked_tiles(&w, &db, "pump", &db.entities["pump"], [10.5, 12.5], 0, None, None).is_empty());
    }

    #[test]
    fn a_ghost_and_a_replaced_belt_block_no_tiles() {
        let mut w = world();
        let mut g = entity(27, 5.5, 5.5, 0);
        g.ghost = Some(20);
        place(&mut w, g);
        let db = db();
        // A ghost is no obstacle.
        assert!(blocked_tiles(&w, &db, "chest", &db.entities["chest"], [5.5, 5.5], 0, None, None).is_empty());
        // A belt at the exact spot is replaced by a belt.
        let mut w = world();
        place(&mut w, entity(21, 5.5, 5.5, 0));
        assert!(blocked_tiles(&w, &db, "belt", &db.entities["belt"], [5.5, 5.5], 4, None, None).is_empty());
    }

    #[test]
    fn the_character_blocks_the_tile_under_its_box() {
        let w = world();
        let db = db();
        let me = Builder { pos: [5.5, 5.5], proto: &db.entities["character"] };
        // The character's box (x 5.3..5.7) is in tile (5, 5); a box at 5.5 sits on it too.
        assert_eq!(blocked_tiles(&w, &db, "box", &db.entities["box"], [5.5, 5.5], 0, Some(&me), None), vec![[5, 5]]);
        assert!(blocked_tiles(&w, &db, "box", &db.entities["box"], [7.5, 5.5], 0, Some(&me), None).is_empty());
    }
}
