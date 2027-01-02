//! Dragging out an area with the copy, cut and deconstruction tools, and the copy held in the hand. Pure: no drawing
//! and no network. The bridge copies and marks; this decides what a press, a drag or a move asks for, and where a
//! held copy would go.

use unleashed_assets::building::PlannerKind;
use unleashed_assets::cursor::AreaBorders;
use unleashed_protocol::{Clip, ClipEntity, Command, HeldPage, PlannerChange};

use crate::control::BuildMode;
use crate::keybinds::{Control, Input, Keybinds, Mods};

/// The area tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Copies an area, and then holds the copy.
    Copy,
    /// Copies an area and marks what it copied for deconstruction.
    Cut,
    /// Marks an area for deconstruction (Shift with it unmarks).
    Deconstruct,
    /// Copies an area into a new blueprint (Shift: one that isn't kept).
    Blueprint,
    /// Marks an area for upgrade (Shift takes the marks off, the right button downgrades).
    Upgrade,
    /// A blueprint book in the hand: it drags nothing and places nothing. Its active page is what the hand uses (see
    /// `AreaHand::book`).
    Book,
}

/// What the hand holds for the area tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// One of the tools.
    Tool(Tool),
    /// The copy, to paste.
    Clip,
    /// A blueprint with contents, to place: its copy is `AreaHand::print`.
    Blueprint,
}

/// Which drag a button began, which the tool and the modifiers say: a plain one, one with Shift (the deconstruction,
/// upgrade and blueprint tools' second drag), or the right button's downgrade with the upgrade planner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DragKind {
    #[default]
    Plain,
    Shift,
    Reverse,
}

/// A drag in progress: where it began, and which kind it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaDrag {
    pub from: [f64; 2],
    pub kind: DragKind,
}

/// A copy's turn: its quarter turns in 16-way steps (0 to 15), and whether it is flipped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Turn {
    pub dir: u8,
    pub mirror: bool,
}

/// A paste held down: its build mode, the spot it last pasted at, and the first spot (a relative grid steps from it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pasting {
    pub mode: u8,
    pub last: [f64; 2],
    pub first: [f64; 2],
}

/// The area tools' state in the hand.
#[derive(Debug, Clone, Default)]
pub struct AreaHand {
    pub held: Option<Held>,
    pub drag: Option<AreaDrag>,
    /// The last copy the bridge answered with. It stays when the hand lets go of it.
    pub clip: Option<Clip>,
    /// The copy of the blueprint in the hand, when it is one (`Held::Blueprint`).
    pub print: Option<Clip>,
    /// Where the hand's item is: 0 for a new planner or tool, -1 for the library stack, above 0 the main slot.
    pub slot: i32,
    /// Whether the blueprint in the library stack is kept (set up in its window, to go to the inventory).
    pub keep: bool,
    /// Whether the library stack is a copy of a library record (taken from a shelf): it is not kept, so letting go
    /// of it clears it, and it goes into a main slot as a copy does (see `put_into`).
    pub record: bool,
    /// The turn of the clipboard's copy, and of the blueprint's copy: each keeps its own.
    pub clip_turn: Turn,
    pub print_turn: Turn,
    pub pasting: Option<Pasting>,
    /// The cursor's place in the world as the frame last had it: a drag's corner, which follows the cursor over the
    /// interface too.
    pub corner: [f64; 2],
    /// Whether the blueprint made by the last drag opens its window first: a plain drag with the blueprint tool, or a
    /// Shift drag with the copy tool (which makes one that isn't kept).
    pub window: bool,
    /// The main slot a drag fills with the empty blueprint in the hand (see `begin_into`).
    pub into: Option<i32>,
    /// Whether the hand's item is a blueprint book: what it holds is the book's active page, or the book itself when
    /// it is empty. Set by `answer` from a clip with `held`, cleared by `put_away`.
    pub book: bool,
    /// The contents of a blueprint whose window is asked for, with their numbers (see `answer`).
    pub window_clip: Option<Clip>,
    /// The slot whose window the caller asks for next: a new blueprint made for its window.
    pub ask: Option<i32>,
    /// A copy whose parts are still arriving.
    gathering: Option<Gather>,
}

/// A drag in progress as the frame draws it: its rectangle (`[x1, y1, x2, y2]` tiles), its tool and its kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragView {
    pub rect: [f64; 4],
    pub tool: Tool,
    pub kind: DragKind,
}

/// A copy arriving in parts: the parts so far, the number of the next part expected and how many parts there are.
#[derive(Debug, Clone)]
struct Gather {
    clip: Clip,
    next: u32,
    of: u32,
}

/// The corners of the rectangle between two points, the smaller first: `[x1, y1, x2, y2]`.
pub fn area(from: [f64; 2], to: [f64; 2]) -> [f64; 4] {
    [from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])]
}

/// Whether a selection box `sel` overlaps `area`. A box that only touches the area's edge doesn't count. An area
/// with no size (a click) is inside the boxes that hold its point strictly.
pub fn inside(sel: [f64; 4], area: [f64; 4]) -> bool {
    sel[0] < area[2] && sel[2] > area[0] && sel[1] < area[3] && sel[3] > area[1]
}

/// The part of `a` that is also in `b`, or None when they don't overlap (in the sense of [`inside`]). Where `a` is a
/// point, it is in `b` only strictly inside it, so a point at an edge gives None.
pub fn common(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    inside(a, b).then(|| [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])])
}

/// Prototype types the copy and cut tools leave alone: cars and rolling stock.
const COPY_LEAVES: [&str; 6] = ["car", "spider-vehicle", "locomotive", "cargo-wagon", "fluid-wagon", "artillery-wagon"];

/// Prototype types the deconstruction tool leaves alone: cars, the character, resources and items on the ground.
const DECON_LEAVES: [&str; 5] = ["car", "spider-vehicle", "character", "resource", "item-entity"];

/// Whether `tool` takes a thing of prototype type `kind` in its area. Ghosts always, but never for the upgrade tool,
/// whose boxes need the names (see the game's upgrade shapes). The copy and cut tools take what the player made, the
/// deconstruction tool what can be mined, each but the types they leave alone. A blueprint takes what the player made,
/// cars and rolling stock too.
pub fn takes(tool: Tool, kind: &str, player_made: bool, ghost: bool, minable: bool) -> bool {
    if tool == Tool::Upgrade {
        return false;
    }
    if ghost {
        return true;
    }
    match tool {
        Tool::Copy | Tool::Cut => player_made && !COPY_LEAVES.contains(&kind),
        Tool::Blueprint => player_made,
        Tool::Deconstruct => minable && !DECON_LEAVES.contains(&kind),
        Tool::Upgrade | Tool::Book => false,
    }
}

/// Most boxes a drag draws, the entities' and the floors' together; the rest are left out.
pub const MAX_BOXES: usize = 10_000;

/// A thing a drag may take, as [`boxes`] needs it: its selection box and what [`takes`] asks of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing<'a> {
    /// The selection box, `[x1, y1, x2, y2]` tiles.
    pub sel: [f64; 4],
    /// Its prototype type.
    pub kind: &'a str,
    pub player_made: bool,
    pub ghost: bool,
    pub minable: bool,
}

/// The selection boxes of the things `tool` takes in `area`, in the order given, at most `MAX_BOXES`. A thing is in
/// the area when its box overlaps it (see [`inside`]).
pub fn boxes(tool: Tool, area: [f64; 4], things: &[Thing<'_>]) -> Vec<[f64; 4]> {
    things
        .iter()
        .filter(|t| takes(tool, t.kind, t.player_made, t.ghost, t.minable) && inside(t.sel, area))
        .take(MAX_BOXES)
        .map(|t| t.sel)
        .collect()
}

/// A floor tile in a drag's area, as [`floor_boxes`] needs it. `tile` is the tile's north-west corner in whole tiles. A
/// ghost is a floor to be laid: it is both mineable and part of a blueprint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Floor {
    pub tile: [i64; 2],
    pub ghost: bool,
    /// The floor has a `minable` result.
    pub minable: bool,
    /// The floor can be part of a blueprint.
    pub in_blueprint: bool,
}

/// The boxes of the floor tiles `tool` takes in `area`, one tile large each. The copy, cut and blueprint tools take the
/// floors that can be copied, and none at all when an entity is taken. The deconstruction tool takes the ghosts always,
/// and the floors that can be mined only when no entity is taken. The upgrade tool takes no floor.
pub fn floor_boxes(tool: Tool, area: [f64; 4], floors: &[Floor], entity_taken: bool) -> Vec<[f64; 4]> {
    floors
        .iter()
        .filter(|f| match tool {
            Tool::Copy | Tool::Cut | Tool::Blueprint => f.in_blueprint && f.minable && !entity_taken,
            Tool::Deconstruct => f.ghost || (f.minable && !entity_taken),
            Tool::Upgrade | Tool::Book => false,
        })
        .map(|f| {
            let [x, y] = f.tile.map(|v| v as f64);
            [x, y, x + 1.0, y + 1.0]
        })
        .filter(|sel| inside(*sel, area))
        .take(MAX_BOXES)
        .collect()
}

/// The four edges of a border `width` pixels wide drawn inside the rectangle `rect` (`[x1, y1, x2, y2]`, pixels): top,
/// bottom, left and right, each as `[x, y, width, height]` for `Ui::fill`.
pub fn border(rect: [f64; 4], width: f64) -> [[f64; 4]; 4] {
    let [x1, y1, x2, y2] = rect;
    let (w, h) = (x2 - x1, y2 - y1);
    [[x1, y1, w, width], [x1, y2 - width, w, width], [x1, y1, width, h], [x2 - width, y1, width, h]]
}

/// The border colour of a drag: the tool's, or with Shift the deconstruction tool's unmarking one, and the upgrade
/// planner's Shift and downgrade ones.
pub fn border_colour(borders: &AreaBorders, tool: Tool, kind: DragKind) -> [f32; 4] {
    match (tool, kind) {
        (Tool::Copy, _) => borders.copy,
        (Tool::Cut, _) => borders.cut,
        (Tool::Deconstruct, DragKind::Shift) => borders.unmark,
        (Tool::Deconstruct, _) => borders.deconstruct,
        (Tool::Blueprint, DragKind::Shift) => borders.blueprint_shift,
        (Tool::Blueprint, _) => borders.blueprint,
        (Tool::Upgrade, DragKind::Shift) => borders.upgrade_cancel,
        (Tool::Upgrade, DragKind::Reverse) => borders.downgrade,
        (Tool::Upgrade, DragKind::Plain) => borders.upgrade,
        // The book drags nothing, so its colour is never drawn.
        (Tool::Book, _) => borders.blueprint,
    }
}

/// The name of the item a tool is, whose icon the hand shows by the cursor. None for the book: its item is the data's
/// planner of that kind (see `Game::planner_item`).
pub fn item_name(tool: Tool) -> Option<&'static str> {
    Some(match tool {
        Tool::Copy => "copy-paste-tool",
        Tool::Cut => "cut-paste-tool",
        Tool::Deconstruct => "deconstruction-planner",
        Tool::Blueprint => "blueprint",
        Tool::Upgrade => "upgrade-planner",
        Tool::Book => return None,
    })
}

/// Where a copy's middle goes for a cursor at `at`, on each axis: the middle of a tile for an odd number of tiles
/// across, a tile corner for an even number. `size` is the footprint as it is turned.
pub fn snap(at: [f64; 2], size: [u32; 2]) -> [f64; 2] {
    [snap_axis(at[0], size[0]), snap_axis(at[1], size[1])]
}

/// One axis of [`snap`].
fn snap_axis(v: f64, size: u32) -> f64 {
    if size % 2 == 1 { v.floor() + 0.5 } else { (v + 0.5).floor() }
}

/// A footprint turned by `dir`: swapped for a quarter turn east or west (`dir` 4 or 12).
fn turned_size(size: [u32; 2], dir: u8) -> [u32; 2] {
    if dir == 4 || dir == 12 { [size[1], size[0]] } else { size }
}

/// A copy's grid frame, as it is drawn and placed: `[x1, y1, x2, y2]` in tiles from the copy's middle. The frame is the
/// blueprint's grid cell at its origin, flipped with the copy (x negated when `mirror`) and then turned as [`turned`]
/// turns places. None without a grid, or with a width or height below 1.
pub fn frame(clip: &Clip, turn: Turn) -> Option<[f64; 4]> {
    let grid = clip.grid.as_ref()?;
    if grid.size.iter().any(|&s| s < 1) {
        return None;
    }
    let x1 = clip.origin[0] as f64 / 256.0;
    let y1 = clip.origin[1] as f64 / 256.0;
    let (x2, y2) = (x1 + f64::from(grid.size[0]), y1 + f64::from(grid.size[1]));
    let corners = [[x1, y1], [x2, y1], [x1, y2], [x2, y2]].map(|[x, y]| {
        let mut p = if turn.mirror { [-x, y] } else { [x, y] };
        for _ in 0..(turn.dir % 16) / 4 {
            p = [-p[1], p[0]];
        }
        p
    });
    let low = |axis: usize| corners.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let high = |axis: usize| corners.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
    Some([low(0), low(1), high(0), high(1)])
}

/// Where the middle of a copy goes for a cursor at `at`; see [`AreaHand::spot`]. Without a grid it is [`snap`]. With an
/// absolute grid it is the grid cell under the cursor, less the frame's top left. With a relative one, `first` (the
/// first spot of a paste) and steps of the grid's size from it; the first spot itself is [`snap`].
fn spot_for(clip: &Clip, turn: Turn, at: [f64; 2], first: Option<[f64; 2]>) -> [f64; 2] {
    let footprint = turned_size(clip.size, turn.dir);
    let (Some(grid), Some(frame)) = (clip.grid.as_ref(), frame(clip, turn)) else {
        return snap(at, footprint);
    };
    let size = [(frame[2] - frame[0]).round(), (frame[3] - frame[1]).round()];
    if grid.absolute {
        // The position is never turned or flipped, and 0, 0 when there is none.
        let pos = grid.position.unwrap_or([0, 0]).map(f64::from);
        let cell = |v: f64, axis: usize| ((v - pos[axis]) / size[axis]).floor() * size[axis] + pos[axis];
        return [cell(at[0], 0) - frame[0], cell(at[1], 1) - frame[1]];
    }
    // The first spot is the one of the press; a copy turned since then may need another half tile there.
    let Some(first) = first.map(|first| snap(first, footprint)) else {
        return snap(at, footprint);
    };
    // The cell of the first spot, half a grid back from its whole tile: the steps go on from the first spot.
    let step = |axis: usize| {
        let cell = first[axis].floor() - (size[axis] / 2.0).floor();
        first[axis] + ((at[axis] - cell) / size[axis]).floor() * size[axis]
    };
    [step(0), step(1)]
}

/// Whether the release of a button ends the area drag in progress, of `drag` kind (None without one). `right`: the
/// release is the right button's. `built`: a build key's release, whichever button that is. A downgrade ends with the
/// right button's release only, and every other drag with a build key's. With no drag, a build key's release is the one
/// that ends a held paste.
pub fn release_ends(drag: Option<DragKind>, right: bool, built: bool) -> bool {
    match drag {
        Some(DragKind::Reverse) => right,
        _ => built,
    }
}

/// Whether a drag with `tool` draws boxes from `slot` (see `AreaHand::slot`). A planner from a main slot or in the library
/// stack (a copy, or a book's page) may have its own filters or mappings, which the client doesn't know, so the
/// deconstruction and upgrade tools draw boxes only for a new one (slot 0).
pub fn draws_boxes(tool: Tool, slot: i32) -> bool {
    !(slot != 0 && matches!(tool, Tool::Deconstruct | Tool::Upgrade))
}

/// The tool a planner item from a slot is, by its kind.
pub fn planner_tool(kind: PlannerKind) -> Tool {
    match kind {
        PlannerKind::Blueprint => Tool::Blueprint,
        PlannerKind::Deconstruction => Tool::Deconstruct,
        PlannerKind::Upgrade => Tool::Upgrade,
        PlannerKind::Book => Tool::Book,
    }
}

/// What the frame does about the planner item in the hand, from its main slot: take it into the hand, put the hand's
/// slot item away, or nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotRule {
    /// Take the item in this slot as this tool (`take_slot`).
    Take(Tool, i32),
    /// Put the hand's item from a slot away (`put_away`).
    PutAway,
    /// Nothing.
    Nothing,
}

/// The slot rule of a frame. `usable`: the character may use the hand (not dead, spectating or in the map view).
/// `planner`: the planner item in the hand and its main slot, when it has one. `held`: the tool and slot the area hand
/// holds (see `AreaHand::slot_tool`). The item asked for is taken when it isn't held yet, and nothing is asked for
/// when it is. With no such item, a held item from a slot (slot above 0) is put away; a new one (slot 0 or -1) is
/// left alone.
pub fn slot_rule(usable: bool, planner: Option<(PlannerKind, i32)>, held: Option<(Tool, i32)>) -> SlotRule {
    let want = if usable { planner.map(|(kind, slot)| (planner_tool(kind), slot)) } else { None };
    match (want, held) {
        (Some(want), held) if held != Some(want) => SlotRule::Take(want.0, want.1),
        (Some(_), _) => SlotRule::Nothing,
        (None, Some((_, slot))) if slot > 0 => SlotRule::PutAway,
        (None, _) => SlotRule::Nothing,
    }
}

/// How a prototype takes a flip of the copy: whether its `mirror` toggles (`mirrors`), and whether its direction swaps
/// 0 and 4 instead of being reflected (`chiral_half`, a storage tank with two directions only).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Flips {
    pub mirrors: bool,
    pub chiral_half: bool,
    /// A rail's flip: its direction becomes (`.0` - d) mod `.1` (see `rail_flip`).
    pub rail: Option<(u8, u8)>,
}

/// A rail's flip by its prototype type, as the bridge's `RAIL_MIRROR` has it: the new direction is (c - d) mod m for
/// `(c, m)` returned. Elevated rails flip as their ground ones do. None for other types.
pub fn rail_flip(kind: &str) -> Option<(u8, u8)> {
    match kind {
        "straight-rail" | "elevated-straight-rail" => Some((16, 8)),
        "half-diagonal-rail" | "elevated-half-diagonal-rail" => Some((18, 8)),
        "curved-rail-a" | "elevated-curved-rail-a" | "curved-rail-b" | "elevated-curved-rail-b" => Some((18, 16)),
        _ => None,
    }
}

/// The prototype types a copy can't be flipped with: the game refuses to flip them in a blueprint (a train stop is
/// measured; the other types are as the brief has them).
const FLIP_REFUSED: [&str; 7] =
    ["rail-signal", "rail-chain-signal", "train-stop", "locomotive", "cargo-wagon", "fluid-wagon", "artillery-wagon"];

/// Whether a copy holding a prototype of type `kind` can't be flipped (see `AreaHand::flip`).
pub fn flip_refused(kind: &str) -> bool {
    FLIP_REFUSED.contains(&kind)
}

/// The copy's entities as a paste puts them: first flipped when `mirror` (x negated, the direction reflected, and
/// the mirror toggled where `flips` says the prototype mirrors), then turned `dir / 4` quarter turns. An entity
/// with no direction keeps 0; only its place turns.
pub fn turned(clip: &Clip, dir: u8, mirror: bool, flips: impl Fn(u32) -> Flips) -> Vec<ClipEntity> {
    let dir = dir % 16;
    clip.entities.iter().map(|e| turn_one(e, dir, mirror, flips(e.proto))).collect()
}

/// One entity of [`turned`]; `flips` is how its prototype takes a flip.
fn turn_one(e: &ClipEntity, dir: u8, mirror: bool, flips: Flips) -> ClipEntity {
    let mut e = e.clone();
    e.dir %= 16;
    if mirror {
        e.x = -e.x;
        // A chiral half (a tank facing north or east only) swaps 0 and 4 and so keeps to the two directions, whatever
        // the eighth it is stored at. The `% 8` keeps the subtraction from underflowing.
        e.dir = match (flips.rail, flips.chiral_half) {
            (Some((c, m)), _) => (c as i32 - e.dir as i32).rem_euclid(m as i32) as u8,
            (None, true) => (12 - e.dir % 8) % 8,
            (None, false) => (16 - e.dir) % 16,
        };
        if flips.mirrors {
            e.mirror = !e.mirror;
        }
    }
    for _ in 0..dir / 4 {
        (e.x, e.y) = (-e.y, e.x);
    }
    e.dir = (e.dir + dir) % 16;
    if e.no_dir {
        e.dir = 0;
    }
    e
}

/// The bridge's build mode for a paste: 0 normal, 1 forced (Shift), 2 super-forced (Ctrl + Shift).
fn paste_mode(mode: BuildMode) -> u8 {
    match mode {
        BuildMode::Normal => 0,
        BuildMode::Ghost => 1,
        BuildMode::SuperForced => 2,
    }
}

impl AreaHand {
    /// Whether a copy, or a blueprint with contents, is in the hand.
    fn holds_clip(&self) -> bool {
        matches!(self.held, Some(Held::Clip | Held::Blueprint))
    }

    /// The copy in the hand: the clipboard's when it is held, the blueprint's copy when a blueprint is.
    pub fn held_clip(&self) -> Option<&Clip> {
        match self.held? {
            Held::Clip => self.clip.as_ref(),
            Held::Blueprint => self.print.as_ref(),
            Held::Tool(_) => None,
        }
    }

    /// The tool and slot the hand holds from a slot, for the slot rule (see [`slot_rule`]): the tool's own, or Blueprint
    /// for a held blueprint. A book in the hand is Book whatever page it holds, so that the slot rule doesn't take it
    /// again. None for a copy, or nothing held.
    pub fn slot_tool(&self) -> Option<(Tool, i32)> {
        if self.book {
            return Some((Tool::Book, self.slot));
        }
        match self.held? {
            Held::Tool(tool) => Some((tool, self.slot)),
            Held::Blueprint => Some((Tool::Blueprint, self.slot)),
            Held::Clip => None,
        }
    }

    /// The turn of the held copy: the blueprint's when a blueprint is held, else the clipboard's.
    pub fn turn(&self) -> Turn {
        match self.held {
            Some(Held::Blueprint) => self.print_turn,
            _ => self.clip_turn,
        }
    }

    /// The turn of the held copy, to change (see `turn`).
    fn held_turn_mut(&mut self) -> &mut Turn {
        match self.held {
            Some(Held::Blueprint) => &mut self.print_turn,
            _ => &mut self.clip_turn,
        }
    }

    /// The held copy's footprint as it is turned now: swapped for a quarter turn east or west.
    pub fn footprint(&self) -> Option<[u32; 2]> {
        let clip = self.held_clip()?;
        Some(turned_size(clip.size, self.turn().dir))
    }

    /// Where the held copy's middle goes for a cursor at `at`: the snapped spot without a grid; with the blueprint's
    /// grid, the cell under the cursor (absolute), or the steps of a paste from its first spot (relative). None without
    /// a copy in the hand.
    pub fn spot(&self, at: [f64; 2]) -> Option<[f64; 2]> {
        let clip = self.held_clip()?;
        Some(spot_for(clip, self.turn(), at, self.pasting.map(|p| p.first)))
    }

    /// The command to place the held copy at `at` in build mode `mode`, with its turn and flip: a paste, or for a
    /// blueprint in the hand its placing in its slot.
    fn place(&self, at: [f64; 2], mode: u8) -> Command {
        let Turn { dir, mirror } = self.turn();
        match self.held {
            Some(Held::Blueprint) => Command::BlueprintPlace { slot: self.slot, at, dir, mirror, mode },
            _ => Command::Paste { at, dir, mirror, mode },
        }
    }

    /// Takes an area tool into the hand, dropping any drag or paste. Returns the command the hand's item going away
    /// gives (see `put_away`).
    pub fn take(&mut self, tool: Tool) -> Option<Command> {
        let command = self.put_away();
        self.held = Some(Held::Tool(tool));
        command
    }

    /// Takes the copy into the hand, when there is one. Its turn and flip stay as they were. Returns whether it did,
    /// and the command the hand's item going away gives (when there was a clip to take).
    pub fn take_clip(&mut self) -> (bool, Option<Command>) {
        if self.clip.is_none() {
            return (false, None);
        }
        let command = self.put_away();
        self.held = Some(Held::Clip);
        (true, command)
    }

    /// Takes the item in main slot `slot` into the hand as `tool`: the hand's item goes away first, and its command is
    /// returned with the new one. A blueprint or a book asks for its copy (`BlueprintLook`), and holds what the answer
    /// says (see `answer`).
    pub fn take_slot(&mut self, tool: Tool, slot: i32) -> Vec<Command> {
        let mut commands: Vec<Command> = self.put_away().into_iter().collect();
        self.held = Some(Held::Tool(tool));
        self.slot = slot;
        if matches!(tool, Tool::Blueprint | Tool::Book) {
            commands.push(Command::BlueprintLook { slot });
        }
        commands
    }

    /// Keeps the bridge's answer to a copy as the copy, with its turn and flip reset. A copy in parts counts only
    /// when all its parts have come. An answer for a slot other than the hand's is dropped. An empty answer changes
    /// nothing, except that a new blueprint (slot -1) that found nothing goes back to a new one (slot 0). An answer
    /// with a slot is a blueprint's copy, held as `print`; one without is the clipboard's, which is held only while a
    /// copy or cut tool is and no drag is going on, so a drag still sends its command.
    pub fn answer(&mut self, part: Clip) {
        let Some(clip) = self.gather(part) else { return };
        // What the hand holds as a book or its page (`held`) is for the hand's slot, and comes before the empty case,
        // which would put a library stack's slot back to 0.
        if let Some(held) = clip.held {
            if clip.slot == Some(self.slot) {
                self.hold_page(clip, held);
            }
            return;
        }
        // A blueprint's contents for its window come with their numbers, whichever slot they are for.
        if !clip.numbers.is_empty() || !clip.tile_numbers.is_empty() {
            self.window_clip = Some(clip);
            return;
        }
        if clip.slot.is_some_and(|s| s != self.slot) {
            return;
        }
        if clip.entities.is_empty() && clip.tiles.is_empty() {
            if let Some(slot) = clip.slot.filter(|s| *s > 0) {
                log::info!("area: the blueprint in slot {slot} has nothing in it");
                // The empty blueprint is in the hand: a drag fills it.
                if matches!(self.held, Some(Held::Tool(Tool::Blueprint))) {
                    self.into = Some(slot);
                }
            }
            if clip.slot == Some(-1) {
                self.window = false;
            }
            if clip.slot.is_some() && self.slot == -1 {
                self.slot = 0;
            }
            return;
        }
        // A new blueprint made for its window is not held: its window asks for its contents.
        if clip.slot == Some(-1) && self.window {
            self.window = false;
            self.ask = Some(-1);
            return;
        }
        let from_slot = clip.slot.is_some();
        if from_slot {
            self.print = Some(clip);
            self.print_turn = Turn::default();
        } else {
            self.clip = Some(clip);
            self.clip_turn = Turn::default();
        }
        if self.drag.is_some() {
            return;
        }
        match self.held {
            Some(Held::Tool(Tool::Blueprint)) if from_slot => self.held = Some(Held::Blueprint),
            Some(Held::Tool(Tool::Copy | Tool::Cut)) if !from_slot => self.held = Some(Held::Clip),
            _ => {}
        }
    }

    /// Holds what the bridge says the hand holds for its slot (`held`, with `book` for a book's stack): a page's copy,
    /// or the tool a deconstruction, upgrade, empty page or empty book makes. Its slot stays, so a library stack stays
    /// -1. A drag or a held paste in progress is dropped, and an empty page's fill (`into`) is not set. `Gone` lets go
    /// of the hand without a command.
    fn hold_page(&mut self, clip: Clip, held: HeldPage) {
        self.drag = None;
        self.pasting = None;
        self.into = None;
        self.book = clip.book;
        self.print = None;
        self.print_turn = Turn::default();
        match held {
            HeldPage::Blueprint => {
                self.held = Some(Held::Blueprint);
                self.print = Some(clip);
            }
            HeldPage::Deconstruction => self.held = Some(Held::Tool(Tool::Deconstruct)),
            HeldPage::Upgrade => self.held = Some(Held::Tool(Tool::Upgrade)),
            HeldPage::Empty => self.held = Some(Held::Tool(if clip.book { Tool::Book } else { Tool::Blueprint })),
            HeldPage::Gone => self.forget(),
        }
    }

    /// Adds one part of a copy. Part 1 begins anew, and a part out of order drops what was gathered. Returns the whole
    /// copy when this part completes it.
    fn gather(&mut self, part: Clip) -> Option<Clip> {
        let no = part.part.max(1);
        if no == 1 {
            let of = part.parts.max(1);
            self.gathering = None;
            if of == 1 {
                return Some(part);
            }
            self.gathering = Some(Gather { clip: part, next: 2, of });
            return None;
        }
        // A part of another blueprint, or out of order, drops what was gathered: it is taken out above.
        let mut g = self.gathering.take()?;
        if g.next != no || part.slot != g.clip.slot {
            return None;
        }
        g.clip.entities.extend(part.entities);
        g.clip.tiles.extend(part.tiles);
        g.clip.numbers.extend(part.numbers);
        g.clip.tile_numbers.extend(part.tile_numbers);
        if no == g.of {
            return Some(g.clip);
        }
        g.next += 1;
        self.gathering = Some(g);
        None
    }

    /// A press with a build key at `at`. With a tool in the hand it begins a drag: a plain press, or Shift with the
    /// deconstruction, upgrade and blueprint tools (which unmark, take the marks off, or make a blueprint that isn't
    /// kept). With the copy, or a blueprint with contents, it places there, and keeps placing while it is held. A
    /// blueprint tool begins no drag unless its slot is 0: a blueprint from a slot that holds nothing or whose copy
    /// hasn't come, and a new one whose answer is still out, wait for the answer. A drag in progress goes on, and a
    /// press during it begins nothing.
    pub fn press(&mut self, at: [f64; 2], mode: BuildMode) -> Option<Command> {
        match self.held? {
            Held::Tool(tool) => {
                // A book in the hand drags nothing. A page in it places (see the copy's press below).
                if self.drag.is_some() || tool == Tool::Book {
                    return None;
                }
                let kind = match (mode, tool) {
                    (BuildMode::Normal, _) => DragKind::Plain,
                    (BuildMode::Ghost, Tool::Deconstruct | Tool::Upgrade | Tool::Blueprint | Tool::Copy) => {
                        DragKind::Shift
                    }
                    _ => return None,
                };
                if tool == Tool::Blueprint && self.slot != 0 && self.into.is_none() {
                    return None;
                }
                self.drag = Some(AreaDrag { from: at, kind });
                None
            }
            Held::Clip | Held::Blueprint => {
                let spot = spot_for(self.held_clip()?, self.turn(), at, None);
                let mode = paste_mode(mode);
                self.pasting = Some(Pasting { mode, last: spot, first: spot });
                Some(self.place(spot, mode))
            }
        }
    }

    /// The right button pressed at `at`: with the upgrade planner in the hand it begins a downgrade drag, and returns
    /// true. A drag in progress goes on, and the press begins nothing more. With anything else it does nothing and
    /// returns false.
    pub fn press_reverse(&mut self, at: [f64; 2]) -> bool {
        if self.held != Some(Held::Tool(Tool::Upgrade)) {
            return false;
        }
        if self.drag.is_none() {
            self.drag = Some(AreaDrag { from: at, kind: DragKind::Reverse });
        }
        true
    }

    /// The cursor moved to `at`. While a paste is held, pastes again when the snapped spot has changed.
    pub fn moved(&mut self, at: [f64; 2]) -> Option<Command> {
        let pasting = self.pasting?;
        if !self.holds_clip() {
            return None;
        }
        let spot = spot_for(self.held_clip()?, self.turn(), at, Some(pasting.first));
        if spot == pasting.last {
            return None;
        }
        self.pasting = Some(Pasting { last: spot, ..pasting });
        Some(self.place(spot, pasting.mode))
    }

    /// The button let go at `at`: ends a held paste, and gives the drag's command, once. A blueprint tool's drag makes
    /// a new blueprint in the library stack, which the hand then holds (slot -1, `keep` unless Shift).
    pub fn release(&mut self, at: [f64; 2]) -> Option<Command> {
        self.pasting = None;
        let drag = self.drag.take()?;
        let Some(Held::Tool(tool)) = self.held else { return None };
        let rect = area(drag.from, at);
        // With an empty blueprint in the hand a drag fills it, and the hand keeps it.
        if let Some(slot) = self.into.filter(|_| tool == Tool::Blueprint) {
            return Some(Command::BlueprintInto { slot, area: rect });
        }
        Some(match tool {
            Tool::Copy if drag.kind == DragKind::Shift => {
                // The copy tool's Shift drag makes a new blueprint that isn't kept, and the hand holds it.
                self.held = Some(Held::Tool(Tool::Blueprint));
                self.slot = -1;
                self.keep = false;
                self.record = false;
                self.window = true;
                Command::BlueprintNew { area: rect, keep: false }
            }
            Tool::Copy => Command::Copy { area: rect, cut: false },
            Tool::Cut => Command::Copy { area: rect, cut: true },
            Tool::Deconstruct => Command::Decon { area: rect, cancel: drag.kind == DragKind::Shift, slot: self.slot },
            Tool::Blueprint => {
                self.slot = -1;
                self.keep = drag.kind == DragKind::Plain;
                self.record = false;
                self.window = drag.kind == DragKind::Plain;
                Command::BlueprintNew { area: rect, keep: self.keep }
            }
            Tool::Upgrade => Command::Upgrade {
                slot: self.slot,
                area: rect,
                cancel: drag.kind == DragKind::Shift,
                down: drag.kind == DragKind::Reverse,
            },
            Tool::Book => return None,
        })
    }

    /// The drag in progress, its rectangle taken to the corner (see `corner`). None without a drag, or with a copy in
    /// the hand.
    pub fn drag_view(&self) -> Option<DragView> {
        let drag = self.drag?;
        let Some(Held::Tool(tool)) = self.held else { return None };
        Some(DragView { rect: area(drag.from, self.corner), tool, kind: drag.kind })
    }

    /// Drops the drag, without a command (Escape).
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    /// Puts the hand's area item away: nothing held, no drag, and the slot, keep, record and copy of a blueprint
    /// forgotten. The clipboard's copy stays for a paste. Returns `BlueprintPut` when the blueprint was in the library
    /// stack, which the hand lets go of.
    pub fn put_away(&mut self) -> Option<Command> {
        let command = (self.slot == -1).then_some(Command::BlueprintPut { to: None, record: false });
        self.held = None;
        self.drag = None;
        self.pasting = None;
        self.slot = 0;
        self.keep = false;
        self.record = false;
        self.window = false;
        self.into = None;
        self.book = false;
        self.print = None;
        self.print_turn = Turn::default();
        command
    }

    /// The bridge filled the blueprint a drag was for (`bp_ok` new). The hand stops filling. The empty blueprint from
    /// slot 0 (see `begin_into`) is let go, with its command returned; the tool from a slot keeps its slot, and the look
    /// after the window's save brings the filled blueprint into the hand.
    pub fn filled(&mut self) -> Option<Command> {
        self.into = None;
        if self.slot == 0 { self.put_away() } else { None }
    }

    /// Puts the hand's item away without a command: the bridge has thrown the blueprint away itself.
    pub fn forget(&mut self) {
        self.put_away();
    }

    /// Holds the empty blueprint in main slot `slot` for a drag to fill (see `into`). What the hand held goes away, and
    /// its command is returned.
    pub fn begin_into(&mut self, slot: i32) -> Option<Command> {
        let command = self.put_away();
        self.held = Some(Held::Tool(Tool::Blueprint));
        self.slot = 0;
        self.into = Some(slot);
        command
    }

    /// Holds the library stack for the copy of a blueprint: the copy's contents come as `Held::Blueprint`. What the hand
    /// held goes away, and its command is returned.
    pub fn begin_copy(&mut self) -> Option<Command> {
        let command = self.put_away();
        self.held = Some(Held::Tool(Tool::Blueprint));
        self.slot = -1;
        self.keep = true;
        command
    }

    /// Holds the library stack for a copy of a library record: as `begin_copy`, but the copy is not kept (`record`, and
    /// letting go of it clears it). What the hand held goes away, and its command is returned.
    pub fn begin_record(&mut self) -> Option<Command> {
        let command = self.put_away();
        self.held = Some(Held::Tool(Tool::Blueprint));
        self.slot = -1;
        self.record = true;
        command
    }

    /// Holds the copy of a planner as `begin_copy` holds a blueprint's: `tool` is the planner's own tool (deconstruction
    /// or upgrade), so that the hand shows its picture. The copy comes in with the planner's answer.
    pub fn begin_planner_copy(&mut self, tool: Tool) -> Option<Command> {
        let command = self.put_away();
        self.held = Some(Held::Tool(tool));
        self.slot = -1;
        self.keep = true;
        command
    }

    /// Whether the hand holds the library stack (a kept blueprint or a copy of a record), which a main slot takes.
    pub fn holds_library(&self) -> bool {
        self.held.is_some() && self.slot == -1 && (self.keep || self.record)
    }

    /// The library stack goes into main slot `to` (`BlueprintPut` with `to`, with `record` for a copy). When the slot
    /// was empty (`empty`) the hand forgets it; else the slot's blueprint, planner or book changes places with it, and
    /// what the hand holds then is the player's own, so it is kept and not a record. Returns the command.
    pub fn put_into(&mut self, to: u32, empty: bool) -> Command {
        let record = self.record;
        if empty {
            self.forget();
        } else {
            self.keep = true;
            self.record = false;
        }
        Command::BlueprintPut { to: Some(to), record }
    }

    /// A refused copy of the library stack (the answer `bp_ok` with a shelf as its slot): the blueprint of before is
    /// still in the stack, and it is the player's own, so it is kept and not a record. What the hand holds is the clip
    /// that comes with the answer, in either order.
    pub fn library_kept(&mut self) {
        self.keep = true;
        self.record = false;
    }

    /// The command that moves the book in the hand's active page on by `step` (1 or -1), for the cycle keys. None
    /// without a book in the hand, so that the key does nothing there.
    pub fn page_step(&self, step: i32) -> Option<Command> {
        self.book.then_some(Command::BookPage { q: None, slot: self.slot, path: Vec::new(), step })
    }

    /// Turns the held copy a quarter (`reverse`: the other way). Returns whether there was a copy to turn.
    pub fn rotate(&mut self, reverse: bool) -> bool {
        if !self.holds_clip() {
            return false;
        }
        let quarter = if reverse { 12 } else { 4 };
        let turn = self.held_turn_mut();
        turn.dir = (turn.dir + quarter) % 16;
        true
    }

    /// Flips the held copy: left to right, or top to bottom (`vertical`). Returns whether there was a copy to flip. A
    /// copy with a prototype `refused` says can't be flipped stays as it is, with one log line, and still counts as
    /// flipped, so that nothing behind the key flips either.
    pub fn flip(&mut self, vertical: bool, refused: impl Fn(u32) -> bool) -> bool {
        if !self.holds_clip() {
            return false;
        }
        if self.held_clip().is_some_and(|c| c.entities.iter().any(|e| refused(e.proto))) {
            log::info!("area: a copy with a train stop, a rail signal or rolling stock in it can't be flipped");
            return true;
        }
        let turn = self.held_turn_mut();
        turn.mirror = !turn.mirror;
        turn.dir = if vertical { (24 - turn.dir) % 16 } else { (16 - turn.dir) % 16 };
        true
    }
}

/// Whether an area shortcut takes this press: Copy, Cut, Paste, Deconstruct, Blueprint or Upgrade, or one of the
/// equipment switches (Alt + F and Alt + E), with the keys and modifiers the keybinds say.
pub fn is_shortcut(kb: &Keybinds, input: Input, mods: Mods) -> bool {
    [
        Control::Copy,
        Control::Cut,
        Control::Paste,
        Control::Deconstruct,
        Control::Blueprint,
        Control::Upgrade,
        Control::TogglePersonalRoboport,
        Control::ToggleMovementBonus,
    ]
    .into_iter()
    .any(|c| kb.pressed(c, input, mods))
}

/// The controls an area tool's press passes through to: the tools' own keys, the clear, pipette and pick-up keys, the
/// turns and flips, the equipment switches, the quickbar (see `stops_at_tool`), walking, shooting and zoom.
const PASS: [Control; 24] = [
    Control::TogglePersonalRoboport,
    Control::ToggleMovementBonus,
    Control::Copy,
    Control::Cut,
    Control::Paste,
    Control::Deconstruct,
    Control::Blueprint,
    Control::Upgrade,
    Control::ClearCursor,
    Control::Pipette,
    Control::PickItems,
    Control::Rotate,
    Control::ReverseRotate,
    Control::FlipHorizontal,
    Control::FlipVertical,
    Control::MoveUp,
    Control::MoveDown,
    Control::MoveLeft,
    Control::MoveRight,
    Control::ShootEnemy,
    Control::ShootSelected,
    Control::NextWeapon,
    Control::ZoomIn,
    Control::ZoomOut,
];

/// The world's controls that a press doesn't reach while an area tool is held: mining, opening, the use-item key,
/// fast transfer, the settings' copy and paste, and the drop. Picking up is not one: F picks up with a tool in the hand.
const WORLD_CONTROLS: [Control; 8] = [
    Control::Mine,
    Control::OpenGui,
    Control::UseItem,
    Control::FastTransfer,
    Control::FastSplit,
    Control::CopySettings,
    Control::PasteSettings,
    Control::DropCursor,
];

/// Whether a press stops at the area tool held in the hand. A press bound to one of `PASS` (or a quickbar key) never
/// stops. Otherwise a mouse button always stops, and a key or wheel turn stops when it is bound to one of the world's
/// controls. A release is not asked about: the caller asks only for presses.
pub fn stops_at_tool(kb: &Keybinds, input: Input, mods: Mods) -> bool {
    let passes = PASS.into_iter().chain((1..=10).map(Control::QuickBar)).any(|c| kb.pressed(c, input, mods));
    if passes {
        return false;
    }
    matches!(input, Input::Mouse(_)) || WORLD_CONTROLS.into_iter().any(|c| kb.pressed(c, input, mods))
}

/// The movement keys whose press was an area shortcut. Alt + D walks with D, but the D of the shortcut doesn't walk:
/// the key walks again once it has been let go and pressed anew, or pressed again without a shortcut.
#[derive(Debug, Clone, Default)]
pub struct Shortcuts {
    keys: Vec<Input>,
}

impl Shortcuts {
    /// A press of `input`; `shortcut` says whether the press was an area shortcut. A press that is no shortcut frees
    /// the key, so it walks again even without a release before it.
    pub fn pressed(&mut self, input: Input, shortcut: bool) {
        if !shortcut {
            self.keys.retain(|k| *k != input);
        } else if !self.keys.contains(&input) {
            self.keys.push(input);
        }
    }

    /// `input` was let go: it may walk when next pressed.
    pub fn let_go(&mut self, input: Input) {
        self.keys.retain(|k| *k != input);
    }

    /// Frees every key: the window lost its focus, and their releases may never come.
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Whether a movement key `input` walks now.
    pub fn walks(&self, input: Input) -> bool {
        !self.keys.contains(&input)
    }
}

/// One log line for an area command, as the log names the other actions. None for other commands.
pub fn command_line(c: &Command) -> Option<String> {
    fn nums(v: &[f64]) -> String {
        v.iter().map(|n| format!("{n:.2}")).collect::<Vec<_>>().join(", ")
    }
    Some(match c {
        Command::Copy { area, cut } => {
            format!("area: {} [{}]", if *cut { "cut" } else { "copy" }, nums(area))
        }
        Command::Paste { at, dir, mirror, mode } => {
            format!("area: paste at [{}] dir {dir} flipped {} build mode {mode}", nums(at), u8::from(*mirror))
        }
        Command::Decon { area, cancel, .. } => {
            format!("area: {} [{}]", if *cancel { "unmark" } else { "deconstruct" }, nums(area))
        }
        Command::BlueprintNew { area, keep } => {
            format!("area: new blueprint{} [{}]", if *keep { ", kept" } else { "" }, nums(area))
        }
        Command::BlueprintPlace { slot, at, dir, mirror, mode } => format!(
            "area: blueprint in slot {slot} at [{}] dir {dir} flipped {} build mode {mode}",
            nums(at),
            u8::from(*mirror)
        ),
        Command::BlueprintLook { slot } => format!("area: look at the blueprint in slot {slot}"),
        Command::BlueprintPut { .. } => "area: the library stack's blueprint goes back".to_string(),
        Command::Upgrade { slot, area, cancel, down } => {
            let what = match (cancel, down) {
                (true, _) => "unmark upgrade",
                (_, true) => "downgrade",
                _ => "upgrade",
            };
            format!("area: {what} from the planner in slot {slot} [{}]", nums(area))
        }
        Command::BlueprintOpen { slot, .. } => format!("blueprint window: open slot {slot}"),
        Command::BlueprintSave { slot, copy, .. } => {
            if *copy {
                format!("blueprint window: copy of slot {slot}")
            } else {
                format!("blueprint window: save slot {slot}")
            }
        }
        Command::BlueprintDelete { slot, .. } => format!("blueprint window: delete slot {slot}"),
        Command::PlannerOpen { slot, .. } => format!("planner window: open slot {slot}"),
        Command::PlannerCopy { slot, .. } => format!("planner window: copy slot {slot}"),
        Command::PlannerSet { slot, change, .. } => {
            let what = match change {
                PlannerChange::Label { .. } => "label",
                PlannerChange::TreesOnly(_) => "trees",
                PlannerChange::EntityBlacklist(_) => "em",
                PlannerChange::TileBlacklist(_) => "tm",
                PlannerChange::TileMode(_) => "ts",
                PlannerChange::EntityFilter { .. } => "ef",
                PlannerChange::TileFilter { .. } => "tf",
                PlannerChange::Mapping { .. } => "map",
            };
            format!("planner window: slot {slot} set {what}")
        }
        Command::BlueprintInto { slot, area } => format!("area: new contents of slot {slot} [{}]", nums(area)),
        Command::BookNew { item, .. } => format!("book: new {item} in the library stack"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use unleashed_protocol::{BlueprintGrid, ClipTile};
    use winit::event::MouseButton;
    use winit::keyboard::KeyCode;

    use super::*;

    /// A copy of the given entities, with no tiles, `size` tiles across.
    fn clip(entities: Vec<ClipEntity>, size: [u32; 2]) -> Clip {
        Clip { entities, tiles: Vec::new(), size, part: 1, parts: 1, slot: None, ..Clip::default() }
    }

    /// Part `part` of `of` of a copy of one entity `proto` (the footprint in the first part only).
    fn part_of(part: u32, of: u32, proto: u32) -> Clip {
        let size = if part == 1 { [1, 1] } else { [0, 0] };
        Clip {
            entities: vec![ent(proto, 0, 0, 0)],
            tiles: Vec::new(),
            size,
            part,
            parts: of,
            slot: None,
            ..Clip::default()
        }
    }

    /// An entity of prototype `proto` at `x`, `y` (1/256) facing `dir`.
    fn ent(proto: u32, x: i64, y: i64, dir: u8) -> ClipEntity {
        ClipEntity { proto, x, y, dir, ..ClipEntity::default() }
    }

    /// A copy of three entities: a machine facing east, a chest with no direction, and a turned belt.
    fn three() -> Clip {
        let chest = ClipEntity { no_dir: true, ..ent(2, 0, -128, 0) };
        clip(vec![ent(1, 256, 0, 2), chest, ent(3, 384, 512, 10)], [3, 3])
    }

    /// Flips of a prototype that mirrors, or not.
    fn mirrors_if(mirrors: bool) -> Flips {
        Flips { mirrors, chiral_half: false, ..Flips::default() }
    }

    /// Flips of every prototype that mirrors.
    const MIRRORS: Flips = Flips { mirrors: true, chiral_half: false, rail: None };

    /// Mirroring `places` by hand: x negated, the direction reflected, the mirror toggled for mirrored prototypes.
    fn mirrored(places: &[ClipEntity], flips: impl Fn(u32) -> Flips) -> Vec<ClipEntity> {
        places
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.x = -e.x;
                e.dir = (16 - e.dir) % 16;
                if flips(e.proto).mirrors {
                    e.mirror = !e.mirror;
                }
                e
            })
            .collect()
    }

    #[test]
    fn the_area_has_its_corners_in_order() {
        assert_eq!(area([3.0, -1.0], [1.0, 2.0]), [1.0, -1.0, 3.0, 2.0]);
        assert_eq!(area([0.5, 0.5], [0.5, 0.5]), [0.5, 0.5, 0.5, 0.5], "a click has no size");
    }

    #[test]
    fn a_box_inside_or_across_the_area_overlaps_and_one_touching_it_does_not() {
        assert!(inside([0.0, 0.0, 2.0, 2.0], [1.0, 1.0, 3.0, 3.0]), "a corner in");
        assert!(inside([0.0, 0.0, 4.0, 4.0], [1.0, 1.0, 2.0, 2.0]), "the area inside the box");
        assert!(!inside([0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 2.0, 1.0]), "touching the edge is not overlapping");
        assert!(!inside([0.0, 0.0, 4.0, 1.0], [1.0, 1.0, 2.0, 2.0]), "the same on the other axis");
    }

    #[test]
    fn a_click_takes_the_box_holding_its_point_and_not_one_touching_it() {
        let point = area([0.5, 0.5], [0.5, 0.5]);
        assert!(inside([0.05, 0.05, 0.95, 0.95], point), "a point strictly inside");
        assert!(!inside([0.5, 0.0, 1.0, 1.0], point), "a point on the box's edge");
        assert!(!inside([0.0, 0.0, 0.5, 1.0], point), "a box ending at the point");
    }

    #[test]
    fn boxes_at_negative_places_overlap_the_same_way() {
        assert!(inside([-3.0, -3.0, -1.0, -1.0], [-2.0, -2.0, -1.5, -1.5]));
        assert!(!inside([-3.0, -3.0, -2.0, -2.0], [-1.5, -1.5, -1.0, -1.0]));
    }

    #[test]
    fn the_copy_takes_player_buildings_and_ghosts_but_not_cars_or_trees() {
        assert!(takes(Tool::Copy, "assembling-machine", true, false, true));
        assert!(!takes(Tool::Copy, "tree", false, false, true), "a tree isn't the player's");
        assert!(!takes(Tool::Copy, "car", true, false, true), "a car is left alone");
        assert!(!takes(Tool::Copy, "cargo-wagon", true, false, true));
        assert!(takes(Tool::Cut, "chest", true, false, true));
        assert!(takes(Tool::Copy, "tree", false, true, false), "a ghost is always taken");
        assert!(takes(Tool::Copy, "car", false, true, false), "even a ghost of a car");
    }

    #[test]
    fn deconstruction_takes_what_can_be_mined_but_not_cars_or_the_character() {
        assert!(takes(Tool::Deconstruct, "tree", false, false, true));
        assert!(takes(Tool::Deconstruct, "cargo-wagon", false, false, true), "a wagon can be marked");
        assert!(!takes(Tool::Deconstruct, "car", true, false, true));
        assert!(!takes(Tool::Deconstruct, "character", false, false, true));
        assert!(!takes(Tool::Deconstruct, "resource", false, false, true));
        assert!(!takes(Tool::Deconstruct, "wall", true, false, false), "nothing to mine");
        assert!(takes(Tool::Deconstruct, "wall", true, true, false), "a ghost is always taken");
    }

    #[test]
    fn odd_sizes_centre_on_a_tile_and_even_ones_on_a_corner() {
        assert_eq!(snap([0.4, 0.6], [1, 1]), [0.5, 0.5]);
        assert_eq!(snap([-0.4, -0.6], [1, 1]), [-0.5, -0.5], "negative places too");
        assert_eq!(snap([10.2, 0.4], [3, 2]), [10.5, 0.0]);
        assert_eq!(snap([0.4, 0.6], [2, 2]), [0.0, 1.0]);
        assert_eq!(snap([-0.4, -0.6], [2, 2]), [0.0, -1.0]);
    }

    #[test]
    fn a_copy_turned_four_times_is_itself() {
        let start = three();
        let mut turns = start.clone();
        for _ in 0..4 {
            turns = clip(turned(&turns, 4, false, |_| Flips::default()), start.size);
        }
        assert_eq!(turns.entities, start.entities);
    }

    #[test]
    fn a_copy_flipped_twice_is_itself() {
        let start = three();
        let mut flips = start.clone();
        for _ in 0..2 {
            flips = clip(turned(&flips, 0, true, |_| MIRRORS), start.size);
        }
        assert_eq!(flips.entities, start.entities);
    }

    #[test]
    fn a_quarter_turn_moves_the_place_and_the_direction() {
        let c = clip(vec![ent(1, 256, 0, 2), ClipEntity { no_dir: true, ..ent(2, 256, 0, 0) }], [1, 1]);
        let t = turned(&c, 4, false, |_| Flips::default());
        assert_eq!((t[0].x, t[0].y, t[0].dir), (0, 256, 6));
        assert_eq!((t[1].x, t[1].y, t[1].dir), (0, 256, 0), "no direction stays 0, its place turns");
    }

    #[test]
    fn a_flip_reflects_the_direction_and_toggles_mirrored_prototypes_only() {
        let c = clip(vec![ent(1, 256, 128, 2), ent(2, 256, 128, 2)], [1, 1]);
        let t = turned(&c, 0, true, |proto| mirrors_if(proto == 1));
        assert_eq!((t[0].x, t[0].dir, t[0].mirror), (-256, 14, true));
        assert_eq!((t[1].x, t[1].dir, t[1].mirror), (-256, 14, false));
    }

    #[test]
    fn each_rail_kind_flips_by_the_bridges_direction_table() {
        let rail = |kind: &str, dir: u8| {
            let flips = |_: u32| Flips { rail: rail_flip(kind), ..Flips::default() };
            turned(&clip(vec![ent(1, 0, 0, dir)], [1, 1]), 0, true, flips)[0].dir
        };
        assert_eq!(rail("straight-rail", 2), 6, "(16 - d) % 8");
        assert_eq!(rail("half-diagonal-rail", 2), 0, "(18 - d) % 8");
        assert_eq!(rail("curved-rail-a", 2), 0, "(18 - d) % 16");
        assert_eq!(rail("curved-rail-b", 4), 14, "(18 - d) % 16 of a curve turned a quarter");
        assert_eq!(rail("elevated-straight-rail", 2), 6, "an elevated rail as its ground one");
        assert_eq!(rail("elevated-curved-rail-a", 4), 14);
        assert_eq!(rail("elevated-half-diagonal-rail", 6), 4, "(18 - 6) % 8");
        assert_eq!(rail_flip("chest"), None, "other types keep the reflection");
    }

    #[test]
    fn a_chiral_tank_flipped_swaps_north_and_east_instead_of_reflecting() {
        let tank = |dir: u8| clip(vec![ent(4, 0, 0, dir)], [3, 3]);
        let chiral = |proto: u32| Flips { mirrors: false, chiral_half: proto == 4, ..Flips::default() };
        assert_eq!(turned(&tank(0), 0, true, chiral)[0].dir, 4, "north becomes east");
        assert_eq!(turned(&tank(4), 0, true, chiral)[0].dir, 0, "east becomes north");
        assert_eq!(turned(&tank(0), 8, true, chiral)[0].dir, 12, "flipped to east, then turned a half");
        assert_eq!(turned(&tank(8), 0, true, chiral)[0].dir, 4, "stored at 8, it swaps as 0 does");
        assert_eq!(turned(&tank(0), 0, false, chiral)[0].dir, 0, "not flipped: unchanged");
    }

    #[test]
    fn flipping_a_turned_copy_mirrors_its_turned_places() {
        let c = clip(vec![ent(1, 256, 128, 2)], [1, 1]);
        let flips = |proto: u32| mirrors_if(proto == 1);
        let turned_places = turned(&c, 4, false, flips);
        let flipped = turned(&c, 12, true, flips);
        assert_eq!(flipped, mirrored(&turned_places, flips));
    }

    #[test]
    fn a_turn_swaps_the_footprint_east_and_west() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [2, 1]));
        assert!(hand.take_clip().0);
        assert!(hand.rotate(false));
        // Turned, the copy is 1 by 2: its middle is on a tile's middle across and a corner down.
        assert_eq!(
            hand.press([0.2, 0.2], BuildMode::Normal),
            Some(Command::Paste { at: [0.5, 0.0], dir: 4, mirror: false, mode: 0 })
        );
    }

    /// A blueprint's copy of two chests in its own grid: the chests at (-1, -0.5) and (1, 0.5) tiles from the copy's
    /// middle, the origin at (-1.5, -1), a footprint of 3 by 2, and a grid of `size` at `position`.
    fn gridded(size: [i32; 2], absolute: bool, position: Option<[i32; 2]>) -> Clip {
        Clip {
            entities: vec![ent(2, -256, -128, 0), ent(2, 256, 128, 0)],
            size: [3, 2],
            origin: [-384, -256],
            grid: Some(BlueprintGrid { size, absolute, position }),
            ..Clip::default()
        }
    }

    /// The same copy with no grid.
    fn no_grid() -> Clip {
        Clip { grid: None, ..gridded([1, 1], true, None) }
    }

    /// Where each chest of `clip` stands for a cursor at `at`, with the copy turned and flipped as `turn`.
    fn chests(clip: &Clip, turn: Turn, at: [f64; 2], first: Option<[f64; 2]>) -> Vec<[f64; 2]> {
        let spot = spot_for(clip, turn, at, first);
        turned(clip, turn.dir, turn.mirror, |_| Flips::default())
            .iter()
            .map(|e| [spot[0] + e.x as f64 / 256.0, spot[1] + e.y as f64 / 256.0])
            .collect()
    }

    /// The spot of a paste command, or None for another command or none.
    fn pasted_at(command: Option<Command>) -> Option<[f64; 2]> {
        match command? {
            Command::Paste { at, .. } => Some(at),
            _ => None,
        }
    }

    #[test]
    fn an_absolute_grid_puts_the_copy_in_the_cell_under_the_cursor() {
        let turn = Turn::default();
        let east = Turn { dir: 4, mirror: false };
        let flipped = Turn { dir: 0, mirror: true };
        let rows = [
            (gridded([4, 3], true, Some([0, 0])), turn, [-200.3, -305.3], vec![[-203.5, -305.5]]),
            (gridded([4, 3], true, Some([0, 0])), turn, [-196.3, -302.3], vec![[-199.5, -302.5]]),
            (gridded([4, 3], true, Some([1, 0])), turn, [-199.3, -305.3], vec![[-202.5, -305.5]]),
            (gridded([4, 3], true, Some([1, 0])), turn, [-198.3, -304.3], vec![[-198.5, -305.5]]),
            (gridded([4, 3], true, None), turn, [-200.3, -305.3], vec![[-203.5, -305.5]]),
            (gridded([4, 3], true, Some([1, 0])), east, [-200.3, -305.3], vec![[-200.5, -307.5], [-201.5, -305.5]]),
            (gridded([4, 3], true, Some([1, 0])), east, [-197.3, -303.3], vec![[-197.5, -303.5]]),
            (gridded([4, 3], true, Some([1, 0])), flipped, [-198.3, -304.3], vec![[-195.5, -305.5], [-197.5, -304.5]]),
        ];
        for (clip, turn, at, want) in rows {
            let got = chests(&clip, turn, at, None);
            assert_eq!(&got[..want.len()], &want[..], "cursor {at:?}, turn {turn:?}");
        }
    }

    #[test]
    fn a_relative_grid_steps_from_the_first_spot_by_its_size() {
        let turn = Turn::default();
        let six = gridded([6, 6], false, None);
        let first = spot_for(&six, turn, [-203.3, -305.3], None);
        assert_eq!(first, [-203.5, -305.0], "the first spot is the snapped one");
        assert_eq!(spot_for(&six, turn, [-200.3, -305.3], Some(first)), [-197.5, -305.0]);
        assert_eq!(spot_for(&six, turn, [-201.3, -305.3], Some(first)), first, "the next step needs the cursor in it");
        let first = spot_for(&six, turn, [-196.3, -305.3], None);
        assert_eq!(spot_for(&six, turn, [-200.3, -305.3], Some(first)), [-202.5, -305.0]);
        let first = spot_for(&six, turn, [-200.3, -308.3], None);
        assert_eq!(first, [-200.5, -308.0]);
        assert_eq!(spot_for(&six, turn, [-200.3, -304.3], Some(first)), [-200.5, -302.0]);
        assert_eq!(spot_for(&six, turn, [-200.3, -305.3], Some(first)), first, "no step on the other axis");
        let two_by_three = gridded([2, 3], false, None);
        let first = spot_for(&two_by_three, turn, [-203.3, -305.3], None);
        assert_eq!(spot_for(&two_by_three, turn, [-202.3, -305.3], Some(first)), [-201.5, -305.0]);
        assert_eq!(spot_for(&two_by_three, turn, [-200.3, -305.3], Some(first)), [-199.5, -305.0]);
    }

    #[test]
    fn a_turn_during_a_relative_paste_keeps_the_copy_on_whole_tiles() {
        let mut hand = AreaHand {
            held: Some(Held::Blueprint),
            print: Some(gridded([6, 6], false, None)),
            slot: 1,
            ..AreaHand::default()
        };
        hand.press([-203.3, -305.3], BuildMode::Normal);
        assert!(hand.rotate(false));
        let spot = hand.spot([-203.3, -305.3]).unwrap();
        assert_eq!(spot, snap(spot, [2, 3]), "the turned copy is 2 by 3");
        for _ in 0..3 {
            assert!(hand.rotate(false));
        }
        assert_eq!(hand.spot([-203.3, -305.3]), Some([-203.5, -305.0]), "a full turn is back at the first spot");
    }

    #[test]
    fn the_frame_is_the_cell_at_the_origin_turned_and_flipped_with_the_copy() {
        let clip = gridded([4, 3], true, Some([1, 0]));
        assert_eq!(frame(&clip, Turn::default()), Some([-1.5, -1.0, 2.5, 2.0]));
        assert_eq!(frame(&clip, Turn { dir: 4, mirror: false }), Some([-2.0, -1.5, 1.0, 2.5]), "turned east: swapped");
        assert_eq!(frame(&clip, Turn { dir: 0, mirror: true }), Some([-2.5, -1.0, 1.5, 2.0]), "flipped: x negated");
        assert_eq!(frame(&gridded([0, 3], true, None), Turn::default()), None, "a width below 1 is no grid");
        assert_eq!(frame(&no_grid(), Turn::default()), None, "no grid, no frame");
    }

    #[test]
    fn a_copy_without_a_grid_is_snapped_whatever_the_first_spot() {
        let plain = no_grid();
        assert_eq!(spot_for(&plain, Turn::default(), [-200.3, -305.3], None), [-200.5, -305.0]);
        assert_eq!(spot_for(&plain, Turn::default(), [-200.3, -305.3], Some([0.0, 0.0])), [-200.5, -305.0]);
    }

    #[test]
    fn a_drag_over_an_absolute_grid_gives_one_command_for_each_cell() {
        let mut hand =
            AreaHand { held: Some(Held::Clip), clip: Some(gridded([4, 3], true, Some([0, 0]))), ..AreaHand::default() };
        assert_eq!(pasted_at(hand.press([-200.3, -305.3], BuildMode::Normal)), Some([-202.5, -305.0]));
        assert_eq!(hand.moved([-202.3, -305.3]), None, "the same cell");
        assert_eq!(pasted_at(hand.moved([-196.3, -305.3])), Some([-198.5, -305.0]), "the next cell across");
        assert_eq!(pasted_at(hand.moved([-196.3, -302.3])), Some([-198.5, -302.0]), "the next cell down");
        assert_eq!(hand.moved([-196.4, -302.4]), None);
        hand.release([-196.4, -302.4]);
        assert_eq!(hand.moved([-196.4, -302.4]), None, "a released drag pastes nothing more");
    }

    #[test]
    fn a_copy_in_parts_keeps_the_origin_and_grid_of_its_first_part() {
        let mut hand = AreaHand::default();
        let first = Clip {
            origin: [-384, -256],
            grid: Some(BlueprintGrid { size: [4, 3], absolute: true, position: None }),
            ..part_of(1, 2, 1)
        };
        assert!(hand.gather(first).is_none());
        let whole = hand.gather(part_of(2, 2, 2)).expect("the second part completes the copy");
        assert_eq!(whole.origin, [-384, -256]);
        assert_eq!(whole.grid.as_ref().map(|g| g.size), Some([4, 3]));
    }

    #[test]
    fn a_drag_gives_one_command_and_a_second_release_none() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        assert_eq!(hand.press([0.0, 0.0], BuildMode::Normal), None, "a press only begins the drag");
        assert_eq!(hand.release([2.0, 3.0]), Some(Command::Copy { area: [0.0, 0.0, 2.0, 3.0], cut: false }));
        assert_eq!(hand.release([2.0, 3.0]), None);
    }

    #[test]
    fn the_cut_and_deconstruction_drags_say_what_they_do() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Cut);
        hand.press([1.0, 1.0], BuildMode::Normal);
        assert_eq!(hand.release([0.0, 0.0]), Some(Command::Copy { area: [0.0, 0.0, 1.0, 1.0], cut: true }));
        hand.take(Tool::Deconstruct);
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert_eq!(
            hand.release([1.0, 1.0]),
            Some(Command::Decon { area: [0.0, 0.0, 1.0, 1.0], cancel: true, slot: 0 })
        );
        hand.press([0.0, 0.0], BuildMode::SuperForced);
        assert_eq!(hand.release([1.0, 1.0]), None, "Ctrl + Shift begins nothing");
    }

    #[test]
    fn a_held_paste_gives_one_command_per_spot() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert!(hand.take_clip().0);
        let paste = |at| Command::Paste { at, dir: 0, mirror: false, mode: 0 };
        assert_eq!(hand.press([0.5, 0.5], BuildMode::Normal), Some(paste([0.5, 0.5])));
        assert_eq!(hand.moved([0.9, 0.1]), None, "the same spot gives nothing");
        assert_eq!(hand.moved([1.5, 0.5]), Some(paste([1.5, 0.5])));
        assert_eq!(hand.moved([2.5, 0.5]), Some(paste([2.5, 0.5])));
        hand.release([2.5, 0.5]);
        assert_eq!(hand.moved([3.5, 0.5]), None, "after the release nothing is pasted");
    }

    #[test]
    fn a_paste_with_shift_or_ctrl_and_shift_carries_its_mode() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        hand.take_clip();
        let Some(Command::Paste { mode, .. }) = hand.press([0.5, 0.5], BuildMode::Ghost) else { panic!("no paste") };
        assert_eq!(mode, 1);
        assert_eq!(hand.moved([1.5, 0.5]), Some(Command::Paste { at: [1.5, 0.5], dir: 0, mirror: false, mode: 1 }));
        let Some(Command::Paste { mode, .. }) = hand.press([0.5, 0.5], BuildMode::SuperForced) else { panic!() };
        assert_eq!(mode, 2);
    }

    #[test]
    fn a_tool_taken_in_mid_drag_drops_the_drag() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.take(Tool::Deconstruct);
        assert_eq!(hand.drag, None);
        assert_eq!(hand.release([1.0, 1.0]), None);
    }

    #[test]
    fn a_cancelled_drag_gives_no_command() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Deconstruct);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.cancel_drag();
        assert_eq!(hand.release([1.0, 1.0]), None);
    }

    #[test]
    fn an_empty_answer_keeps_the_tool() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.answer(Clip::default());
        assert_eq!(hand.held, Some(Held::Tool(Tool::Copy)));
        assert_eq!(hand.clip, None);
    }

    #[test]
    fn an_answer_with_only_tiles_is_a_copy() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        let tiles = Clip { tiles: vec![ClipTile { name: "stone-path".into(), x: 0, y: 0 }], ..Clip::default() };
        hand.answer(tiles);
        assert_eq!(hand.held, Some(Held::Clip));
        assert!(hand.clip.is_some());
    }

    #[test]
    fn a_late_answer_after_putting_away_is_kept_and_not_held() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.put_away();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.held, None);
        assert!(hand.clip.is_some());
        hand.take(Tool::Deconstruct);
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.held, Some(Held::Tool(Tool::Deconstruct)), "a deconstruction tool doesn't hold a copy");
    }

    #[test]
    fn the_copy_comes_back_with_its_turn_and_flip_as_they_were() {
        let mut hand = AreaHand::default();
        hand.answer(three());
        assert!(hand.take_clip().0);
        hand.rotate(false);
        hand.flip(false, |_| false);
        hand.put_away();
        assert!(hand.take_clip().0);
        assert_eq!((hand.turn().dir, hand.turn().mirror), (12, true), "Q and Ctrl + V keep the turn and flip");
    }

    #[test]
    fn a_copy_with_a_refused_type_is_not_flipped_but_the_key_still_counts() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 2), ent(5, 256, 0, 0)], [2, 1]));
        hand.take_clip();
        let refused = |proto: u32| proto == 5;
        assert!(hand.flip(false, refused), "the key is taken, so nothing behind it flips");
        assert_eq!((hand.turn().dir, hand.turn().mirror), (0, false), "the copy stays as it was");
        assert!(hand.flip(false, |_| false), "a copy without one flips");
        assert_eq!((hand.turn().dir, hand.turn().mirror), (0, true));
        assert!(flip_refused("train-stop") && flip_refused("cargo-wagon"));
        assert!(!flip_refused("assembling-machine") && !flip_refused("chest"));
    }

    #[test]
    fn with_no_copy_nothing_is_taken_or_turned() {
        let mut hand = AreaHand::default();
        assert!(!hand.take_clip().0);
        assert!(!hand.rotate(false));
        assert!(!hand.flip(true, |_| false));
        assert_eq!(hand.held, None);
    }

    #[test]
    fn a_new_answer_starts_with_no_turn_and_no_flip() {
        let mut hand = AreaHand::default();
        hand.answer(three());
        hand.take_clip();
        hand.rotate(true);
        hand.flip(true, |_| false);
        hand.answer(three());
        assert_eq!((hand.turn().dir, hand.turn().mirror), (0, false));
    }

    #[test]
    fn rotating_steps_a_quarter_and_wraps() {
        let mut hand = AreaHand::default();
        hand.answer(three());
        hand.take_clip();
        hand.rotate(false);
        assert_eq!(hand.turn().dir, 4);
        hand.rotate(true);
        assert_eq!(hand.turn().dir, 0, "reverse is three quarters the other way: 4 + 12 wraps to 0");
        hand.rotate(true);
        assert_eq!(hand.turn().dir, 12);
        hand.rotate(false);
        assert_eq!(hand.turn().dir, 0);
    }

    #[test]
    fn flips_reflect_the_direction_one_way_or_the_other() {
        let mut hand = AreaHand::default();
        hand.answer(three());
        hand.take_clip();
        hand.rotate(false);
        hand.flip(false, |_| false);
        assert_eq!((hand.turn().dir, hand.turn().mirror), (12, true), "east-west takes east to west");
        hand.flip(true, |_| false);
        assert_eq!((hand.turn().dir, hand.turn().mirror), (12, false), "top to bottom keeps west, and un-mirrors");
    }

    #[test]
    fn a_copy_turned_four_times_and_flipped_twice_is_itself() {
        let mut hand = AreaHand::default();
        let start = three();
        hand.answer(start.clone());
        hand.take_clip();
        for _ in 0..4 {
            hand.rotate(false);
        }
        hand.flip(false, |_| false);
        hand.flip(false, |_| false);
        assert_eq!((hand.turn().dir, hand.turn().mirror), (0, false), "the turns and flips cancel out");
        let c = hand.clip.as_ref().unwrap();
        assert_eq!(turned(c, hand.turn().dir, hand.turn().mirror, |_| Flips::default()), start.entities);
    }

    #[test]
    fn shift_and_ctrl_shift_with_the_copy_or_cut_tool_begin_no_drag() {
        let mut cut = AreaHand::default();
        cut.take(Tool::Cut);
        assert_eq!(cut.press([0.0, 0.0], BuildMode::Ghost), None);
        assert_eq!(cut.press([0.0, 0.0], BuildMode::SuperForced), None);
        assert_eq!(cut.drag, None, "the cut tool begins no drag with Shift or Ctrl + Shift");
        assert_eq!(cut.release([1.0, 1.0]), None);

        // The copy tool's Shift drag makes a blueprint (see `shift_drag_with_the_copy_tool_makes_a_blueprint`).
        let mut copy = AreaHand::default();
        copy.take(Tool::Copy);
        assert_eq!(copy.press([0.0, 0.0], BuildMode::SuperForced), None);
        assert_eq!(copy.drag, None, "Ctrl + Shift begins no drag");
    }

    #[test]
    fn shift_drag_with_the_copy_tool_makes_a_blueprint_that_is_not_kept_and_its_window_opens() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        assert_eq!(hand.press([0.0, 0.0], BuildMode::Ghost), None);
        assert_eq!(hand.release([2.0, 2.0]), Some(Command::BlueprintNew { area: [0.0, 0.0, 2.0, 2.0], keep: false }));
        assert_eq!(
            (hand.held, hand.slot, hand.keep, hand.window),
            (Some(Held::Tool(Tool::Blueprint)), -1, false, true)
        );
    }

    #[test]
    fn a_plain_drag_with_the_blueprint_tool_opens_its_window_and_a_shift_drag_does_not() {
        let mut plain = AreaHand::default();
        plain.take(Tool::Blueprint);
        plain.press([0.0, 0.0], BuildMode::Normal);
        plain.release([1.0, 1.0]);
        assert!(plain.window && plain.keep);
        let mut shift = AreaHand::default();
        shift.take(Tool::Blueprint);
        shift.press([0.0, 0.0], BuildMode::Ghost);
        shift.release([1.0, 1.0]);
        assert!(!shift.window && !shift.keep, "Shift: not kept, straight to the hand");
    }

    #[test]
    fn a_drag_fills_the_empty_blueprint_in_the_hand_and_keeps_it() {
        let mut hand = AreaHand::default();
        hand.begin_into(3);
        assert_eq!((hand.held, hand.slot, hand.into), (Some(Held::Tool(Tool::Blueprint)), 0, Some(3)));
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert!(hand.drag.is_some(), "a drag begins although the slot is 0 and the tool is from a slot");
        assert_eq!(hand.release([2.0, 2.0]), Some(Command::BlueprintInto { slot: 3, area: [0.0, 0.0, 2.0, 2.0] }));
        assert_eq!((hand.held, hand.into), (Some(Held::Tool(Tool::Blueprint)), Some(3)), "the hand keeps it");
    }

    #[test]
    fn an_empty_area_still_fills_the_blueprint_and_the_next_drag_tries_again() {
        let mut hand = AreaHand::default();
        hand.begin_into(3);
        hand.press([1.0, 1.0], BuildMode::Normal);
        assert_eq!(hand.release([1.0, 1.0]), Some(Command::BlueprintInto { slot: 3, area: [1.0, 1.0, 1.0, 1.0] }));
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert!(hand.drag.is_some(), "the next drag begins");
    }

    #[test]
    fn an_empty_answer_about_the_blueprint_in_the_hand_fills_it_and_a_clip_with_numbers_is_the_window_s() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 3);
        hand.answer(empty_slotted(3));
        assert_eq!(hand.into, Some(3), "an empty blueprint in the hand is filled by a drag");
        let numbered = Clip { slot: Some(3), numbers: vec![1], ..clip(vec![ent(1, 0, 0, 0)], [1, 1]) };
        hand.answer(numbered.clone());
        assert_eq!(hand.window_clip, Some(numbered));
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Blueprint)), 3), "nothing else changes");
        assert_eq!(hand.print, None);
    }

    #[test]
    fn a_new_blueprint_with_contents_for_its_window_is_not_held_but_asked_for() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([2.0, 2.0]);
        hand.answer(Clip { slot: Some(-1), ..clip(vec![ent(1, 0, 0, 0)], [2, 2]) });
        assert_eq!(hand.ask, Some(-1));
        assert!(!hand.window, "the window was asked for once");
        assert_eq!(hand.print, None);
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)), "held as the tool, not the blueprint");
    }

    #[test]
    fn an_empty_answer_for_the_library_stack_clears_the_window() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([2.0, 2.0]);
        hand.answer(empty_slotted(-1));
        assert!(!hand.window);
        assert_eq!(hand.ask, None);
    }

    #[test]
    fn forget_puts_the_item_away_and_begin_copy_holds_the_library_stack_for_the_copy() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([2.0, 2.0]);
        hand.forget();
        assert_eq!((hand.held, hand.slot, hand.window), (None, 0, false));
        let command = hand.begin_copy();
        assert_eq!(command, None);
        assert_eq!(
            (hand.held, hand.slot, hand.keep, hand.window),
            (Some(Held::Tool(Tool::Blueprint)), -1, true, false)
        );
    }

    #[test]
    fn begin_planner_copy_holds_the_planners_own_tool_at_slot_minus_one() {
        let mut hand = AreaHand::default();
        hand.forget();
        assert_eq!(hand.begin_planner_copy(Tool::Upgrade), None);
        assert_eq!((hand.held, hand.slot, hand.keep), (Some(Held::Tool(Tool::Upgrade)), -1, true));
        hand.forget();
        assert_eq!(hand.begin_planner_copy(Tool::Deconstruct), None);
        assert_eq!(hand.held, Some(Held::Tool(Tool::Deconstruct)));
    }

    #[test]
    fn a_filled_blueprint_from_slot_zero_is_let_go_and_from_its_own_slot_is_kept() {
        let mut from_zero = AreaHand::default();
        from_zero.begin_into(4);
        assert_eq!(from_zero.filled(), None);
        assert_eq!((from_zero.held, from_zero.into), (None, None), "the tool from slot 0 is put away");

        let mut from_slot = AreaHand::default();
        from_slot.take_slot(Tool::Blueprint, 4);
        from_slot.answer(empty_slotted(4));
        assert_eq!(from_slot.into, Some(4));
        assert_eq!(from_slot.filled(), None);
        assert_eq!(
            (from_slot.held, from_slot.slot, from_slot.into),
            (Some(Held::Tool(Tool::Blueprint)), 4, None),
            "the tool stays on its slot until the look brings the blueprint in"
        );
    }

    #[test]
    fn begin_into_returns_what_the_hand_held_from_the_library_stack() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([2.0, 2.0]);
        assert_eq!(hand.begin_into(4), Some(Command::BlueprintPut { to: None, record: false }));
        assert_eq!((hand.slot, hand.into), (0, Some(4)));
    }

    #[test]
    fn slot_rule_leaves_the_empty_blueprint_in_slot_zero_alone() {
        assert_eq!(slot_rule(true, None, Some((Tool::Blueprint, 0))), SlotRule::Nothing);
    }

    #[test]
    fn the_footprint_is_swapped_at_a_quarter_turn_west_as_well_as_east() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [2, 1]));
        hand.take_clip();
        hand.rotate(true);
        assert_eq!(hand.turn().dir, 12);
        // Turned west the copy is 1 by 2, so across it centres on a tile and down on a corner.
        assert_eq!(
            hand.press([0.2, 0.2], BuildMode::Normal),
            Some(Command::Paste { at: [0.5, 0.0], dir: 12, mirror: false, mode: 0 })
        );
    }

    #[test]
    fn put_away_drops_a_drag() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Deconstruct);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.put_away();
        assert_eq!(hand.drag, None);
        assert_eq!(hand.release([1.0, 1.0]), None);
    }

    /// A held paste, begun with the copy in the hand.
    fn pasting_hand() -> AreaHand {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        hand.take_clip();
        hand.press([0.5, 0.5], BuildMode::Normal);
        assert!(hand.pasting.is_some());
        hand
    }

    #[test]
    fn taking_a_tool_ends_a_held_paste() {
        let mut hand = pasting_hand();
        hand.take(Tool::Copy);
        assert_eq!(hand.pasting, None);
        assert_eq!(hand.moved([1.5, 0.5]), None);
    }

    #[test]
    fn taking_the_copy_ends_a_held_paste() {
        let mut hand = pasting_hand();
        hand.put_away();
        assert!(hand.take_clip().0);
        assert_eq!(hand.pasting, None);
        assert_eq!(hand.moved([1.5, 0.5]), None);
    }

    #[test]
    fn putting_away_ends_a_held_paste() {
        let mut hand = pasting_hand();
        hand.put_away();
        assert_eq!(hand.pasting, None);
        assert_eq!(hand.moved([1.5, 0.5]), None);
    }

    #[test]
    fn a_drag_sends_its_command_when_the_copy_arrives_during_it() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Cut);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(hand.release([1.0, 1.0]), Some(Command::Copy { area: [0.0, 0.0, 1.0, 1.0], cut: true }));
        hand.press([2.0, 2.0], BuildMode::Normal);
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.held, Some(Held::Tool(Tool::Cut)), "the copy is kept, but not held during the drag");
        assert!(hand.clip.is_some());
        assert_eq!(hand.release([3.0, 3.0]), Some(Command::Copy { area: [2.0, 2.0, 3.0, 3.0], cut: true }));
    }

    #[test]
    fn a_copy_in_parts_counts_only_when_all_its_parts_have_come() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.answer(part_of(1, 3, 1));
        hand.answer(part_of(2, 3, 2));
        assert_eq!(hand.clip, None, "not complete yet");
        hand.answer(part_of(3, 3, 3));
        let clip = hand.clip.clone().expect("the whole copy");
        assert_eq!(clip.entities.iter().map(|e| e.proto).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(hand.held, Some(Held::Clip));
    }

    #[test]
    fn the_numbers_of_a_blueprint_window_copy_in_parts_are_joined_as_its_rows_are() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.answer(Clip { numbers: vec![4, 5], tile_numbers: vec![1], ..part_of(1, 2, 1) });
        hand.answer(Clip { numbers: vec![6], tile_numbers: vec![2, 3], ..part_of(2, 2, 2) });
        let clip = hand.window_clip.clone().expect("the whole copy, for the window");
        assert_eq!(hand.clip, None, "the clipboard is not changed");
        assert_eq!(clip.numbers, [4, 5, 6]);
        assert_eq!(clip.tile_numbers, [1, 2, 3]);
    }

    #[test]
    fn a_part_out_of_order_drops_what_was_gathered() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.answer(part_of(1, 3, 1));
        hand.answer(part_of(3, 3, 3));
        hand.answer(part_of(2, 3, 2));
        assert_eq!(hand.clip, None, "the first part was dropped, so nothing completes");
        hand.answer(part_of(1, 2, 4));
        hand.answer(part_of(2, 2, 5));
        let clip = hand.clip.clone().expect("a new copy begun at part 1 counts");
        assert_eq!(clip.entities.iter().map(|e| e.proto).collect::<Vec<_>>(), vec![4, 5]);
    }

    #[test]
    fn an_empty_copy_in_parts_changes_nothing() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Copy);
        hand.answer(Clip { part: 1, parts: 2, ..Clip::default() });
        hand.answer(Clip { part: 2, parts: 2, ..Clip::default() });
        assert_eq!(hand.clip, None);
        assert_eq!(hand.held, Some(Held::Tool(Tool::Copy)));
    }

    #[test]
    fn alt_d_is_a_shortcut_but_ctrl_d_and_plain_d_are_not() {
        let kb = Keybinds::parse("");
        let d = Input::Key(KeyCode::KeyD);
        let alt = Mods { alt: true, ..Mods::default() };
        let ctrl = Mods { control: true, ..Mods::default() };
        assert!(is_shortcut(&kb, d, alt));
        assert!(!is_shortcut(&kb, d, ctrl), "Ctrl + D walks");
        assert!(!is_shortcut(&kb, d, Mods::default()), "D walks");
        assert!(is_shortcut(&kb, Input::Key(KeyCode::KeyV), Mods { control: true, ..Mods::default() }));
    }

    #[test]
    fn alt_b_and_alt_u_are_shortcuts_that_pass_to_the_tool() {
        let kb = Keybinds::parse("");
        let alt = Mods { alt: true, ..Mods::default() };
        for key in [KeyCode::KeyB, KeyCode::KeyU] {
            assert!(is_shortcut(&kb, Input::Key(key), alt), "{key:?}");
            assert!(!stops_at_tool(&kb, Input::Key(key), alt), "{key:?} passes to the tool");
        }
        assert!(!is_shortcut(&kb, Input::Key(KeyCode::KeyB), Mods::default()), "a plain B is no shortcut");
    }

    #[test]
    fn a_shortcut_s_movement_key_walks_again_only_when_pressed_anew() {
        let d = Input::Key(KeyCode::KeyD);
        let mut keys = Shortcuts::default();
        assert!(keys.walks(d));
        keys.pressed(d, true);
        assert!(!keys.walks(d), "the D of Alt + D doesn't walk");
        keys.pressed(d, true);
        keys.let_go(d);
        assert!(keys.walks(d), "let go, then pressed anew it walks");
        keys.pressed(d, false);
        assert!(keys.walks(d), "a plain press of D walks");
    }

    #[test]
    fn with_a_tool_held_the_world_stops_its_presses_and_the_tools_keys_do_not() {
        let kb = Keybinds::parse("");
        let none = Mods::default();
        let ctrl = Mods { control: true, ..Mods::default() };
        let shift = Mods { shift: true, ..Mods::default() };
        let key = Input::Key;
        assert!(stops_at_tool(&kb, Input::Mouse(MouseButton::Right), none), "mining, and the use-item key");
        assert!(stops_at_tool(&kb, Input::Mouse(MouseButton::Left), ctrl), "a fast transfer");
        assert!(stops_at_tool(&kb, Input::Mouse(MouseButton::Right), shift), "copying settings");
        assert!(stops_at_tool(&kb, Input::Mouse(MouseButton::Middle), none), "a middle press");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyF), none), "picking up passes: F picks up with a tool in the hand");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyW), none), "walking");
        assert!(!stops_at_tool(&kb, key(KeyCode::Space), none), "shooting");
        assert!(!stops_at_tool(&kb, Input::WheelUp, none), "zooming");
        assert!(!stops_at_tool(&kb, key(KeyCode::Digit1), none), "a quickbar key");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyQ), none), "clearing the hand");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyR), none), "turning");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyC), ctrl), "the copy key");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyV), ctrl), "the paste key");
        assert!(!stops_at_tool(&kb, key(KeyCode::KeyE), none), "the character window");
    }

    #[test]
    fn a_mouse_button_bound_to_a_pass_control_is_not_stopped() {
        let none = Mods::default();
        let back = Input::Mouse(MouseButton::Back);
        let rotate = Keybinds::parse("[controls]\nrotate=mouse-button-4\n");
        assert!(!stops_at_tool(&rotate, back, none), "rotate on the back button passes");
        let clear = Keybinds::parse("[controls]\nclear-cursor=mouse-button-4\n");
        assert!(!stops_at_tool(&clear, back, none), "clear-cursor on the back button passes");
        let pick = Keybinds::parse("[controls]\npick-items=mouse-button-4\n");
        assert!(!stops_at_tool(&pick, back, none), "pick-items on the back button passes");
        let kb = Keybinds::parse("");
        assert!(stops_at_tool(&kb, back, none), "an unbound back button stops");
        assert!(stops_at_tool(&rotate, Input::Mouse(MouseButton::Middle), none), "a middle press stops");
        let alt = Mods { alt: true, ..Mods::default() };
        assert!(stops_at_tool(&kb, Input::Mouse(MouseButton::Right), alt), "Alt + right stops");
    }

    #[test]
    fn a_press_that_is_no_shortcut_frees_the_key_without_a_release() {
        let d = Input::Key(KeyCode::KeyD);
        let mut keys = Shortcuts::default();
        keys.pressed(d, true);
        assert!(!keys.walks(d));
        keys.pressed(d, false);
        assert!(keys.walks(d), "a plain press frees it, no release needed");
        keys.pressed(d, true);
        keys.clear();
        assert!(keys.walks(d), "clearing frees every key");
    }

    /// A thing of kind `kind` in the box `sel`, with the given flags.
    fn thing(kind: &str, sel: [f64; 4], player_made: bool, ghost: bool, minable: bool) -> Thing<'_> {
        Thing { sel, kind, player_made, ghost, minable }
    }

    #[test]
    fn a_tree_has_a_box_only_with_the_deconstruction_tool() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let tree = thing("tree", [0.2, 0.2, 0.8, 0.8], false, false, true);
        assert!(boxes(Tool::Copy, area, &[tree]).is_empty(), "the copy tool leaves a tree");
        assert!(boxes(Tool::Cut, area, &[tree]).is_empty(), "the cut tool leaves a tree");
        assert_eq!(boxes(Tool::Deconstruct, area, &[tree]), vec![[0.2, 0.2, 0.8, 0.8]]);
    }

    #[test]
    fn a_ghost_has_a_box_with_each_tool() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let ghost = thing("entity-ghost", [1.0, 1.0, 2.0, 2.0], false, true, false);
        for tool in [Tool::Copy, Tool::Cut, Tool::Deconstruct] {
            assert_eq!(boxes(tool, area, &[ghost]), vec![[1.0, 1.0, 2.0, 2.0]]);
        }
    }

    #[test]
    fn a_building_outside_the_area_has_no_box_and_one_inside_has_one_with_the_copy() {
        let chest = thing("container", [10.0, 10.0, 11.0, 11.0], true, false, true);
        assert!(boxes(Tool::Copy, [0.0, 0.0, 4.0, 4.0], &[chest]).is_empty(), "outside");
        let inside_chest = thing("container", [1.0, 1.0, 2.0, 2.0], true, false, true);
        assert_eq!(boxes(Tool::Copy, [0.0, 0.0, 4.0, 4.0], &[inside_chest]), vec![[1.0, 1.0, 2.0, 2.0]]);
        let car = thing("car", [1.0, 1.0, 2.0, 2.0], true, false, true);
        assert!(boxes(Tool::Copy, [0.0, 0.0, 4.0, 4.0], &[car]).is_empty(), "the copy leaves a car");
    }

    #[test]
    fn at_most_ten_thousand_boxes_are_drawn() {
        let chest = thing("container", [1.0, 1.0, 2.0, 2.0], true, false, true);
        let many = vec![chest; MAX_BOXES + 1];
        assert_eq!(boxes(Tool::Copy, [0.0, 0.0, 4.0, 4.0], &many).len(), MAX_BOXES);
    }

    /// A laid floor on the tile `(x, y)`, which can be mined and be in a blueprint.
    fn laid(x: i64, y: i64) -> Floor {
        Floor { tile: [x, y], ghost: false, minable: true, in_blueprint: true }
    }

    /// A floor ghost on the tile `(x, y)`.
    fn ghost(x: i64, y: i64) -> Floor {
        Floor { tile: [x, y], ghost: true, minable: true, in_blueprint: true }
    }

    #[test]
    fn a_laid_floor_alone_gets_a_box_from_each_tool() {
        let area = [0.0, 0.0, 4.0, 4.0];
        assert_eq!(floor_boxes(Tool::Copy, area, &[laid(1, 1)], false), vec![[1.0, 1.0, 2.0, 2.0]]);
        assert_eq!(floor_boxes(Tool::Cut, area, &[laid(1, 1)], false), vec![[1.0, 1.0, 2.0, 2.0]]);
        assert_eq!(floor_boxes(Tool::Deconstruct, area, &[laid(1, 1)], false), vec![[1.0, 1.0, 2.0, 2.0]]);
    }

    #[test]
    fn ghosts_alone_get_a_box_from_each_tool() {
        let area = [0.0, 0.0, 4.0, 4.0];
        for tool in [Tool::Copy, Tool::Cut, Tool::Deconstruct] {
            assert_eq!(floor_boxes(tool, area, &[ghost(2, 2)], false), vec![[2.0, 2.0, 3.0, 3.0]], "{tool:?}");
        }
    }

    #[test]
    fn a_laid_floor_and_a_ghost_both_get_a_box_when_no_entity_is_taken() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let floors = [laid(1, 1), ghost(2, 2)];
        assert_eq!(floor_boxes(Tool::Copy, area, &floors, false).len(), 2);
        assert_eq!(floor_boxes(Tool::Deconstruct, area, &floors, false).len(), 2);
    }

    #[test]
    fn an_entity_taken_leaves_the_copy_no_floor_and_the_deconstruction_only_the_ghosts() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let floors = [laid(1, 1), ghost(2, 2)];
        assert!(floor_boxes(Tool::Copy, area, &floors, true).is_empty(), "the copy takes no floor at all");
        assert_eq!(floor_boxes(Tool::Deconstruct, area, &floors, true), vec![[2.0, 2.0, 3.0, 3.0]], "ghosts only");
    }

    #[test]
    fn a_floor_that_cant_be_mined_or_copied_gets_no_box_where_the_rule_needs_it() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let unmined = Floor { minable: false, ..laid(1, 1) };
        for tool in [Tool::Copy, Tool::Cut, Tool::Deconstruct] {
            assert!(floor_boxes(tool, area, &[unmined], false).is_empty(), "{tool:?}: nothing to mine");
        }
        let not_in_blueprint = Floor { in_blueprint: false, ..laid(1, 1) };
        assert!(floor_boxes(Tool::Copy, area, &[not_in_blueprint], false).is_empty(), "the copy needs a blueprint");
        assert_eq!(floor_boxes(Tool::Deconstruct, area, &[not_in_blueprint], false).len(), 1);
    }

    #[test]
    fn a_tree_in_the_area_leaves_the_laid_floor_out_of_the_deconstruction_only() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let tree = Thing { sel: [0.2, 0.2, 0.8, 0.8], kind: "tree", player_made: false, ghost: false, minable: true };
        let floors = [laid(1, 1)];
        let decon_taken = !boxes(Tool::Deconstruct, area, &[tree]).is_empty();
        assert!(floor_boxes(Tool::Deconstruct, area, &floors, decon_taken).is_empty(), "the tree is taken");
        let copy_taken = !boxes(Tool::Copy, area, &[tree]).is_empty();
        assert!(!copy_taken, "the copy leaves a tree");
        assert_eq!(floor_boxes(Tool::Copy, area, &floors, copy_taken).len(), 1, "so the copy keeps the floor");
    }

    #[test]
    fn floors_outside_the_area_have_no_box() {
        let area = [0.0, 0.0, 4.0, 4.0];
        assert!(floor_boxes(Tool::Copy, area, &[laid(4, 4), ghost(-1, 0)], false).is_empty());
    }

    #[test]
    fn the_part_of_an_area_in_a_view_is_none_when_apart_or_touching() {
        assert_eq!(common([0.0, 0.0, 1.0, 1.0], [2.0, 2.0, 3.0, 3.0]), None, "apart");
        assert_eq!(common([0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 2.0, 1.0]), None, "touching an edge");
    }

    #[test]
    fn a_point_is_in_a_view_only_strictly_inside_it() {
        let view = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(common([0.5, 0.5, 0.5, 0.5], view), Some([0.5, 0.5, 0.5, 0.5]), "a point inside");
        assert_eq!(common([1.0, 0.5, 1.0, 0.5], view), None, "a point on the edge");
    }

    #[test]
    fn one_inside_the_other_gives_the_smaller_either_way() {
        let small = [1.0, 1.0, 2.0, 2.0];
        let big = [0.0, 0.0, 4.0, 4.0];
        assert_eq!(common(small, big), Some(small));
        assert_eq!(common(big, small), Some(small));
        assert_eq!(common([0.0, 0.0, 2.0, 4.0], [1.0, -1.0, 3.0, 2.0]), Some([1.0, 0.0, 2.0, 2.0]), "partly over");
    }

    #[test]
    fn a_border_has_its_four_edges_inside_the_rectangle() {
        assert_eq!(
            border([10.0, 20.0, 50.0, 60.0], 2.0),
            [[10.0, 20.0, 40.0, 2.0], [10.0, 58.0, 40.0, 2.0], [10.0, 20.0, 2.0, 40.0], [48.0, 20.0, 2.0, 40.0]]
        );
    }

    #[test]
    fn a_drag_is_bordered_in_its_tools_colour_and_shift_takes_the_unmarking_one() {
        let b = AreaBorders {
            copy: [1.0; 4],
            cut: [0.0, 1.0, 0.0, 1.0],
            deconstruct: [1.0, 0.1, 0.1, 1.0],
            unmark: [1.0, 0.5, 0.0, 1.0],
            ..AreaBorders::default()
        };
        assert_eq!(border_colour(&b, Tool::Copy, DragKind::Plain), b.copy);
        assert_eq!(border_colour(&b, Tool::Cut, DragKind::Plain), b.cut);
        assert_eq!(border_colour(&b, Tool::Deconstruct, DragKind::Plain), b.deconstruct);
        assert_eq!(border_colour(&b, Tool::Deconstruct, DragKind::Shift), b.unmark);
    }

    #[test]
    fn each_tool_has_its_own_item() {
        let names = [Tool::Copy, Tool::Cut, Tool::Deconstruct].map(item_name);
        assert_eq!(names, [Some("copy-paste-tool"), Some("cut-paste-tool"), Some("deconstruction-planner")]);
        assert_eq!(item_name(Tool::Book), None, "the book's item is the data's, not the tool's");
    }

    #[test]
    fn a_drag_view_runs_to_the_corner_and_is_none_without_a_drag() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Deconstruct);
        assert_eq!(hand.drag_view(), None, "no drag yet");
        hand.press([1.0, 1.0], BuildMode::Ghost);
        hand.corner = [3.0, 4.0];
        let view = hand.drag_view().expect("a drag");
        assert_eq!(view, DragView { rect: [1.0, 1.0, 3.0, 4.0], tool: Tool::Deconstruct, kind: DragKind::Shift });
        hand.corner = [0.0, 0.0];
        assert_eq!(hand.drag_view().map(|v| v.rect), Some([0.0, 0.0, 1.0, 1.0]), "the corner may go past the start");
        hand.release([0.0, 0.0]);
        assert_eq!(hand.drag_view(), None, "the drag is over");
    }

    #[test]
    fn an_area_command_has_a_log_line_and_others_none() {
        let line = command_line(&Command::Copy { area: [0.0, 1.0, 2.5, 3.0], cut: true }).unwrap();
        assert_eq!(line, "area: cut [0.00, 1.00, 2.50, 3.00]");
        let paste = Command::Paste { at: [0.5, 0.5], dir: 4, mirror: true, mode: 2 };
        assert_eq!(command_line(&paste).unwrap(), "area: paste at [0.50, 0.50] dir 4 flipped 1 build mode 2");
        assert!(command_line(&Command::Decon { area: [0.0; 4], cancel: true, slot: 0 }).unwrap().contains("unmark"));
        assert_eq!(command_line(&Command::Undo { id: 1 }), None);
        let delete = Command::BlueprintDelete { slot: 3, path: Vec::new() };
        assert_eq!(command_line(&delete).unwrap(), "blueprint window: delete slot 3");
        let save = Command::BlueprintSave { q: 1, slot: 2, path: Vec::new(), copy: true, state: Default::default() };
        assert_eq!(command_line(&save).unwrap(), "blueprint window: copy of slot 2");
    }

    #[test]
    fn the_planner_window_says_its_slot_and_what_it_sets() {
        let open = Command::PlannerOpen { q: 1, slot: 4, path: Vec::new() };
        assert_eq!(command_line(&open).unwrap(), "planner window: open slot 4");
        let copy = Command::PlannerCopy { q: 1, slot: -1, path: Vec::new() };
        assert_eq!(command_line(&copy).unwrap(), "planner window: copy slot -1");
        let set = Command::PlannerSet { q: 1, slot: 4, path: Vec::new(), change: PlannerChange::TreesOnly(true) };
        assert_eq!(command_line(&set).unwrap(), "planner window: slot 4 set trees");
    }

    /// A copy of one entity from a blueprint in `slot` (`clip` with the slot the bridge sends).
    fn slotted(slot: i32, entities: Vec<ClipEntity>) -> Clip {
        Clip { slot: Some(slot), ..clip(entities, [1, 1]) }
    }

    /// An empty answer about a blueprint in `slot`.
    fn empty_slotted(slot: i32) -> Clip {
        Clip { slot: Some(slot), ..Clip::default() }
    }

    #[test]
    fn a_blueprint_takes_what_the_player_made_cars_included_and_the_upgrade_tool_nothing() {
        assert!(takes(Tool::Blueprint, "car", true, false, true), "cars too, unlike the copy");
        assert!(takes(Tool::Blueprint, "cargo-wagon", true, false, true));
        assert!(!takes(Tool::Blueprint, "tree", false, false, true), "a tree isn't the player's");
        assert!(takes(Tool::Blueprint, "tree", false, true, false), "a ghost is always taken");
        assert!(!takes(Tool::Upgrade, "transport-belt", true, false, true), "the upgrade tool takes nothing");
        assert!(!takes(Tool::Upgrade, "entity-ghost", false, true, false), "not even a ghost");
    }

    #[test]
    fn a_blueprint_takes_floors_as_the_copy_does_and_the_upgrade_tool_none() {
        let area = [0.0, 0.0, 4.0, 4.0];
        let floors = [laid(1, 1), ghost(2, 2)];
        assert_eq!(floor_boxes(Tool::Blueprint, area, &floors, false), floor_boxes(Tool::Copy, area, &floors, false));
        assert!(floor_boxes(Tool::Blueprint, area, &floors, true).is_empty(), "an entity taken: no floor");
        assert!(floor_boxes(Tool::Upgrade, area, &floors, false).is_empty(), "the upgrade tool: no floor");
    }

    #[test]
    fn each_drag_kind_has_its_own_border() {
        let b = AreaBorders {
            upgrade: [0.0, 1.0, 0.0, 1.0],
            upgrade_cancel: [1.0, 0.0, 0.0, 1.0],
            downgrade: [1.0, 0.5, 0.0, 1.0],
            blueprint: [0.0, 0.0, 1.0, 1.0],
            blueprint_shift: [0.5, 0.5, 1.0, 1.0],
            ..AreaBorders::default()
        };
        assert_eq!(border_colour(&b, Tool::Upgrade, DragKind::Plain), b.upgrade);
        assert_eq!(border_colour(&b, Tool::Upgrade, DragKind::Shift), b.upgrade_cancel);
        assert_eq!(border_colour(&b, Tool::Upgrade, DragKind::Reverse), b.downgrade);
        assert_eq!(border_colour(&b, Tool::Blueprint, DragKind::Plain), b.blueprint);
        assert_eq!(border_colour(&b, Tool::Blueprint, DragKind::Shift), b.blueprint_shift);
    }

    #[test]
    fn the_new_tools_have_their_items() {
        assert_eq!(item_name(Tool::Blueprint), Some("blueprint"));
        assert_eq!(item_name(Tool::Upgrade), Some("upgrade-planner"));
    }

    #[test]
    fn the_upgrade_tool_drags_plain_with_shift_and_with_the_right_button_only() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        assert_eq!(hand.press([0.0, 0.0], BuildMode::SuperForced), None);
        assert_eq!(hand.drag, None, "Ctrl + Shift begins nothing");
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert_eq!(hand.drag.map(|d| d.kind), Some(DragKind::Shift));
        hand.release([1.0, 1.0]);
        assert!(hand.press_reverse([0.0, 0.0]));
        assert_eq!(hand.drag.map(|d| d.kind), Some(DragKind::Reverse));
        assert_eq!(
            hand.release([1.0, 1.0]),
            Some(Command::Upgrade { slot: 0, area: [0.0, 0.0, 1.0, 1.0], cancel: false, down: true })
        );
    }

    #[test]
    fn the_upgrade_drags_say_their_cancel_and_downgrade_and_the_planners_slot() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(
            hand.release([2.0, 1.0]),
            Some(Command::Upgrade { slot: 0, area: [0.0, 0.0, 2.0, 1.0], cancel: false, down: false })
        );
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert_eq!(
            hand.release([2.0, 1.0]),
            Some(Command::Upgrade { slot: 0, area: [0.0, 0.0, 2.0, 1.0], cancel: true, down: false })
        );
        hand.take_slot(Tool::Upgrade, 4);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(
            hand.release([1.0, 1.0]),
            Some(Command::Upgrade { slot: 4, area: [0.0, 0.0, 1.0, 1.0], cancel: false, down: false }),
            "a planner from a slot says its slot"
        );
    }

    #[test]
    fn the_right_button_is_the_upgrade_tools_only() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Deconstruct);
        assert!(!hand.press_reverse([0.0, 0.0]), "the deconstruction planner doesn't downgrade");
        assert_eq!(hand.drag, None);
        let mut none = AreaHand::default();
        assert!(!none.press_reverse([0.0, 0.0]), "nothing held");
    }

    #[test]
    fn the_deconstruction_drag_says_its_planners_slot() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Deconstruct, 6);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(
            hand.release([1.0, 1.0]),
            Some(Command::Decon { area: [0.0, 0.0, 1.0, 1.0], cancel: false, slot: 6 })
        );
    }

    #[test]
    fn a_blueprint_drag_makes_a_kept_or_a_temporary_new_one_in_the_library_stack() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(hand.release([2.0, 2.0]), Some(Command::BlueprintNew { area: [0.0, 0.0, 2.0, 2.0], keep: true }));
        assert_eq!((hand.slot, hand.keep), (-1, true));
        hand.answer(empty_slotted(-1));
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert_eq!(
            hand.release([2.0, 2.0]),
            Some(Command::BlueprintNew { area: [0.0, 0.0, 2.0, 2.0], keep: false }),
            "Shift: not kept"
        );
        assert_eq!((hand.slot, hand.keep), (-1, false));
    }

    #[test]
    fn a_second_blueprint_press_begins_nothing_until_the_answer_is_there() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(hand.drag, None, "the answer to the first is out");
        assert_eq!(hand.release([1.0, 1.0]), None);
        hand.answer(empty_slotted(-1));
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert!(hand.drag.is_some(), "after an empty answer it begins again");
    }

    #[test]
    fn a_copy_that_comes_back_stops_the_blueprint_press_for_the_paste() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Ghost);
        hand.release([1.0, 1.0]);
        hand.answer(slotted(-1, vec![ent(1, 0, 0, 0)]));
        assert_eq!(
            hand.press([0.5, 0.5], BuildMode::Normal),
            Some(Command::BlueprintPlace { slot: -1, at: [0.5, 0.5], dir: 0, mirror: false, mode: 0 }),
            "a held blueprint places"
        );
    }

    #[test]
    fn a_blueprint_from_a_slot_that_holds_nothing_begins_no_drag() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 3);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert_eq!(hand.drag, None, "the empty blueprint from a slot: no drag");
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert_eq!(hand.drag, None, "nor with Shift");
        assert_eq!(hand.release([1.0, 1.0]), None);
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)), "it stays in the hand");
    }

    #[test]
    fn a_new_blueprint_answered_with_a_copy_is_held_as_a_blueprint_and_placed_in_the_library() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Ghost);
        hand.release([1.0, 1.0]);
        hand.answer(slotted(-1, vec![ent(1, 0, 0, 0)]));
        assert_eq!(hand.held, Some(Held::Blueprint));
        assert!(hand.held_clip().is_some(), "its copy is held");
        assert_eq!(hand.clip, None, "the clipboard is not changed");
        assert_eq!(
            hand.press([0.5, 0.5], BuildMode::Normal),
            Some(Command::BlueprintPlace { slot: -1, at: [0.5, 0.5], dir: 0, mirror: false, mode: 0 })
        );
    }

    #[test]
    fn an_empty_answer_to_a_new_blueprint_puts_the_new_tool_back_in_the_hand() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        hand.answer(empty_slotted(-1));
        assert_eq!(hand.slot, 0, "back to a new one");
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)), "the tool stays in the hand");
        assert_eq!(hand.print, None);
    }

    #[test]
    fn a_blueprint_from_a_slot_is_looked_at_and_then_held_and_placed_in_its_slot() {
        let mut hand = AreaHand::default();
        let commands = hand.take_slot(Tool::Blueprint, 3);
        assert_eq!(commands, vec![Command::BlueprintLook { slot: 3 }]);
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Blueprint)), 3));
        hand.answer(slotted(3, vec![ent(1, 0, 0, 0)]));
        assert_eq!(hand.held, Some(Held::Blueprint));
        assert_eq!(
            hand.press([0.5, 0.5], BuildMode::Normal),
            Some(Command::BlueprintPlace { slot: 3, at: [0.5, 0.5], dir: 0, mirror: false, mode: 0 })
        );
    }

    #[test]
    fn a_turned_and_flipped_blueprint_places_turned_and_flipped() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 2);
        hand.answer(slotted(2, vec![ent(1, 0, 0, 0)]));
        hand.rotate(false);
        hand.flip(false, |_| false);
        assert_eq!((hand.turn().dir, hand.turn().mirror), (12, true));
        assert_eq!(
            hand.press([0.5, 0.5], BuildMode::Normal),
            Some(Command::BlueprintPlace { slot: 2, at: [0.5, 0.5], dir: 12, mirror: true, mode: 0 })
        );
    }

    #[test]
    fn an_empty_look_at_a_slot_changes_nothing_but_keeps_the_tool() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 3);
        hand.answer(empty_slotted(3));
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Blueprint)), 3));
    }

    #[test]
    fn an_answer_for_another_slot_is_dropped() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 3);
        hand.answer(slotted(4, vec![ent(1, 0, 0, 0)]));
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)));
        assert_eq!(hand.print, None);
        hand.answer(empty_slotted(-1));
        assert_eq!(hand.slot, 3, "an empty answer for another slot doesn't change this one");
    }

    #[test]
    fn a_blueprint_answer_in_parts_is_held_once_all_its_parts_have_come() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 2);
        let part = |part: u32, proto: u32| Clip { slot: Some(2), ..part_of(part, 2, proto) };
        hand.answer(part(1, 1));
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)), "not complete yet");
        hand.answer(part(2, 2));
        assert_eq!(hand.held, Some(Held::Blueprint));
        assert_eq!(hand.print.as_ref().map(|c| c.entities.len()), Some(2));
    }

    #[test]
    fn a_clip_without_a_slot_leaves_the_blueprints_copy_alone() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 2);
        hand.answer(slotted(2, vec![ent(1, 0, 0, 0)]));
        let print = hand.print.clone();
        hand.answer(clip(vec![ent(5, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.print, print, "print never changes for a clip without a slot");
        assert!(hand.clip.is_some());
    }

    #[test]
    fn put_away_gives_the_library_back_only_from_the_library_stack() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        hand.answer(slotted(-1, vec![ent(1, 0, 0, 0)]));
        assert_eq!(hand.put_away(), Some(Command::BlueprintPut { to: None, record: false }));
        assert_eq!((hand.slot, hand.keep, hand.print.clone(), hand.held), (0, false, None, None));

        let mut from_slot = AreaHand::default();
        from_slot.take_slot(Tool::Blueprint, 2);
        assert_eq!(from_slot.put_away(), None, "a slot's blueprint is not the library's");
        assert_eq!(from_slot.slot, 0);
        assert_eq!(AreaHand::default().put_away(), None);
    }

    #[test]
    fn taking_another_tool_gives_the_library_back_first() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        assert_eq!(
            hand.take(Tool::Copy),
            Some(Command::BlueprintPut { to: None, record: false }),
            "the library stack goes back first"
        );
        assert_eq!(hand.held, Some(Held::Tool(Tool::Copy)));
        assert_eq!(hand.take(Tool::Cut), None, "nothing more to give");
    }

    #[test]
    fn taking_the_copy_gives_the_library_back_only_when_there_is_a_copy_to_take() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        assert_eq!(hand.take_clip(), (false, None), "no copy: nothing taken, nothing put away");
        assert_eq!(hand.slot, -1, "the library stack stays in the hand");
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.take_clip(), (true, Some(Command::BlueprintPut { to: None, record: false })));
        assert_eq!(hand.held, Some(Held::Clip));
    }

    #[test]
    fn taking_a_slot_gives_the_library_back_and_only_a_blueprint_asks_for_its_copy() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Blueprint);
        hand.press([0.0, 0.0], BuildMode::Normal);
        hand.release([1.0, 1.0]);
        let commands = hand.take_slot(Tool::Upgrade, 4);
        assert_eq!(
            commands,
            vec![Command::BlueprintPut { to: None, record: false }],
            "the upgrade planner asks for nothing"
        );
        assert_eq!((hand.slot, hand.held), (4, Some(Held::Tool(Tool::Upgrade))));
    }

    #[test]
    fn the_held_copy_is_the_clipboards_or_the_blueprints() {
        let mut hand = AreaHand::default();
        hand.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.held_clip(), None, "a tool's hand holds no copy");
        hand.take_clip();
        assert_eq!(hand.held_clip().map(|c| c.entities.len()), Some(1));
        let mut blueprint = AreaHand::default();
        blueprint.take_slot(Tool::Blueprint, 1);
        blueprint.answer(slotted(1, vec![ent(1, 0, 0, 0), ent(2, 0, 0, 0)]));
        assert_eq!(blueprint.held_clip().map(|c| c.entities.len()), Some(2), "the blueprint's copy");
        assert!(blueprint.rotate(true), "a held blueprint turns like a copy");
    }

    #[test]
    fn a_refused_entity_in_a_held_blueprint_keeps_it_from_flipping() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 1);
        hand.answer(slotted(1, vec![ent(5, 0, 0, 0)]));
        assert!(hand.flip(false, |proto| proto == 5), "the key counts, nothing flips");
        assert!(!hand.turn().mirror);
    }

    #[test]
    fn a_blueprint_footprint_is_its_copys_as_turned() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 1);
        hand.answer(Clip { slot: Some(1), ..clip(vec![ent(1, 0, 0, 0)], [2, 1]) });
        assert_eq!(hand.footprint(), Some([2, 1]));
        hand.rotate(false);
        assert_eq!(hand.footprint(), Some([1, 2]));
    }

    #[test]
    fn the_slot_rule_takes_the_planner_and_asks_for_nothing_on_the_next_frame() {
        let planner = Some((PlannerKind::Upgrade, 4));
        let SlotRule::Take(tool, slot) = slot_rule(true, planner, None) else { panic!("a take") };
        assert_eq!((tool, slot), (Tool::Upgrade, 4));
        let mut hand = AreaHand::default();
        hand.take_slot(tool, slot);
        assert_eq!(slot_rule(true, planner, hand.slot_tool()), SlotRule::Nothing, "the second frame asks nothing");
    }

    #[test]
    fn a_planner_of_another_slot_or_kind_is_taken_and_a_held_blueprint_is_a_blueprint() {
        let blueprint = |slot| Some((PlannerKind::Blueprint, slot));
        assert_eq!(slot_rule(true, blueprint(3), Some((Tool::Blueprint, 2))), SlotRule::Take(Tool::Blueprint, 3));
        let decon = Some((PlannerKind::Deconstruction, 3));
        assert_eq!(slot_rule(true, decon, Some((Tool::Blueprint, 3))), SlotRule::Take(Tool::Deconstruct, 3));
        assert_eq!(slot_rule(true, blueprint(3), Some((Tool::Blueprint, 3))), SlotRule::Nothing);
    }

    #[test]
    fn an_unusable_hand_puts_an_item_from_a_slot_away_and_takes_nothing() {
        let blueprint = Some((PlannerKind::Blueprint, 3));
        assert_eq!(slot_rule(false, blueprint, Some((Tool::Blueprint, 3))), SlotRule::PutAway);
        assert_eq!(slot_rule(false, blueprint, None), SlotRule::Nothing);
        assert_eq!(slot_rule(false, blueprint, Some((Tool::Copy, 0))), SlotRule::Nothing);
    }

    #[test]
    fn with_no_planner_only_an_item_from_a_slot_is_put_away() {
        assert_eq!(slot_rule(true, None, Some((Tool::Deconstruct, 4))), SlotRule::PutAway);
        assert_eq!(slot_rule(true, None, Some((Tool::Blueprint, -1))), SlotRule::Nothing, "the library stack stays");
        assert_eq!(slot_rule(true, None, Some((Tool::Upgrade, 0))), SlotRule::Nothing, "a new tool stays");
        assert_eq!(slot_rule(true, None, None), SlotRule::Nothing);
    }

    #[test]
    fn the_held_slot_tool_is_the_tools_own_or_blueprint_and_a_copy_has_none() {
        let mut copy = AreaHand::default();
        copy.answer(clip(vec![ent(1, 0, 0, 0)], [1, 1]));
        copy.take_clip();
        assert_eq!(copy.slot_tool(), None);
        let mut blueprint = AreaHand::default();
        blueprint.take_slot(Tool::Blueprint, 2);
        assert_eq!(blueprint.slot_tool(), Some((Tool::Blueprint, 2)));
        assert_eq!(planner_tool(PlannerKind::Deconstruction), Tool::Deconstruct);
        assert_eq!(planner_tool(PlannerKind::Upgrade), Tool::Upgrade);
    }

    #[test]
    fn the_blueprint_and_upgrade_commands_have_log_lines() {
        let new = command_line(&Command::BlueprintNew { area: [0.0, 0.0, 1.0, 1.0], keep: true }).unwrap();
        assert_eq!(new, "area: new blueprint, kept [0.00, 0.00, 1.00, 1.00]");
        let temp = command_line(&Command::BlueprintNew { area: [0.0; 4], keep: false }).unwrap();
        assert!(!temp.contains("kept"));
        let place = Command::BlueprintPlace { slot: 2, at: [0.5, 0.5], dir: 4, mirror: true, mode: 0 };
        assert_eq!(
            command_line(&place).unwrap(),
            "area: blueprint in slot 2 at [0.50, 0.50] dir 4 flipped 1 build mode 0"
        );
        assert_eq!(
            command_line(&Command::BlueprintLook { slot: -1 }).unwrap(),
            "area: look at the blueprint in slot -1"
        );
        assert!(command_line(&Command::BlueprintPut { to: None, record: false }).unwrap().contains("library"));
        let down = Command::Upgrade { slot: 3, area: [0.0; 4], cancel: false, down: true };
        assert!(command_line(&down).unwrap().starts_with("area: downgrade from the planner in slot 3"));
        let cancel = Command::Upgrade { slot: 0, area: [0.0; 4], cancel: true, down: false };
        assert!(command_line(&cancel).unwrap().starts_with("area: unmark upgrade"));
    }

    #[test]
    fn the_copy_and_the_blueprint_keep_their_own_turns() {
        let mut hand = AreaHand::default();
        hand.answer(three());
        hand.take_clip();
        hand.rotate(false);
        assert_eq!(hand.turn(), Turn { dir: 4, mirror: false });
        hand.put_away();
        hand.take_slot(Tool::Blueprint, 2);
        hand.answer(slotted(2, vec![ent(1, 0, 0, 0)]));
        hand.rotate(true);
        hand.flip(false, |_| false);
        assert_eq!(hand.turn(), Turn { dir: 4, mirror: true }, "the blueprint's own turn");
        hand.put_away();
        assert_eq!(hand.print_turn, Turn::default(), "put away, the blueprint's turn goes");
        assert!(hand.take_clip().0);
        assert_eq!(hand.turn(), Turn { dir: 4, mirror: false }, "the copy comes back with its own turn");
    }

    #[test]
    fn a_late_clipboard_answer_leaves_a_held_blueprints_turn() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 2);
        hand.answer(slotted(2, vec![ent(1, 0, 0, 0)]));
        hand.rotate(false);
        let before = hand.turn();
        hand.answer(clip(vec![ent(5, 0, 0, 0)], [1, 1]));
        assert_eq!(hand.turn(), before, "the held blueprint keeps its turn");
        assert_eq!(hand.held, Some(Held::Blueprint));
    }

    #[test]
    fn a_part_of_another_blueprint_drops_what_was_gathered() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 2);
        let part = |part: u32, slot: i32| Clip { slot: Some(slot), ..part_of(part, 2, 1) };
        hand.answer(part(1, 2));
        hand.answer(part(2, 3));
        assert_eq!(hand.print, None, "the other blueprint's part is no part of this one");
        hand.answer(part(2, 2));
        assert_eq!(hand.print, None, "what was gathered went with it");
        assert_eq!(hand.held, Some(Held::Tool(Tool::Blueprint)));
    }

    /// A release as the app gives it: a left release is a build key's, and it ends the drag when `release_ends` says.
    fn release_by(hand: &mut AreaHand, at: [f64; 2], right: bool) -> Option<Command> {
        if release_ends(hand.drag.map(|d| d.kind), right, !right) { hand.release(at) } else { None }
    }

    #[test]
    fn a_press_during_a_drag_begins_nothing_and_still_counts_as_taken() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert!(hand.press_reverse([3.0, 3.0]), "the right button is taken");
        assert_eq!(hand.drag, Some(AreaDrag { from: [0.0, 0.0], kind: DragKind::Plain }), "the drag goes on");
        assert_eq!(hand.press([1.0, 1.0], BuildMode::Ghost), None);
        assert_eq!(hand.drag, Some(AreaDrag { from: [0.0, 0.0], kind: DragKind::Plain }), "Shift begins nothing");

        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        assert!(hand.press_reverse([0.0, 0.0]));
        hand.press([1.0, 1.0], BuildMode::Normal);
        assert_eq!(hand.drag, Some(AreaDrag { from: [0.0, 0.0], kind: DragKind::Reverse }), "the downgrade goes on");
    }

    #[test]
    fn each_drag_kind_has_its_own_release() {
        assert!(release_ends(Some(DragKind::Plain), false, true), "a build key ends a plain drag");
        assert!(release_ends(Some(DragKind::Shift), false, true), "and a shift drag");
        assert!(!release_ends(Some(DragKind::Plain), true, false), "the right button doesn't end it");
        assert!(release_ends(Some(DragKind::Plain), true, true), "unless it is the player's build key");
        assert!(release_ends(Some(DragKind::Reverse), true, false), "the right button ends a downgrade");
        assert!(!release_ends(Some(DragKind::Reverse), false, true), "a build key doesn't end it");
        assert!(
            release_ends(None, false, true) && !release_ends(None, true, false),
            "with no drag, a build key's release"
        );
    }

    #[test]
    fn a_left_drag_ends_with_the_left_release_through_a_right_press() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        hand.press([0.0, 0.0], BuildMode::Normal);
        assert!(hand.press_reverse([2.0, 2.0]));
        assert_eq!(release_by(&mut hand, [4.0, 5.0], true), None, "the right release ends no plain drag");
        assert!(hand.drag.is_some());
        assert_eq!(
            release_by(&mut hand, [4.0, 5.0], false),
            Some(Command::Upgrade { slot: 0, area: [0.0, 0.0, 4.0, 5.0], cancel: false, down: false })
        );
    }

    #[test]
    fn a_right_drag_ends_with_the_right_release_through_a_left_press() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Upgrade);
        assert!(hand.press_reverse([0.0, 0.0]));
        hand.press([1.0, 1.0], BuildMode::Normal);
        assert_eq!(release_by(&mut hand, [3.0, 3.0], false), None, "a left release ends no downgrade");
        assert!(hand.drag.is_some());
        assert_eq!(
            release_by(&mut hand, [3.0, 3.0], true),
            Some(Command::Upgrade { slot: 0, area: [0.0, 0.0, 3.0, 3.0], cancel: false, down: true })
        );
    }

    #[test]
    fn a_planner_from_a_slot_draws_no_boxes_and_the_others_do() {
        assert!(!draws_boxes(Tool::Upgrade, 3), "its own filters and mappings are unknown");
        assert!(!draws_boxes(Tool::Deconstruct, 1));
        assert!(draws_boxes(Tool::Upgrade, 0), "a new planner");
        assert!(!draws_boxes(Tool::Deconstruct, -1), "a copy or a book's page may have filters too");
        assert!(draws_boxes(Tool::Copy, 3), "the copy and blueprint tools are not planners");
        assert!(draws_boxes(Tool::Blueprint, 3));
    }

    #[test]
    fn a_copy_of_a_record_is_not_kept_and_letting_go_of_it_clears_it() {
        let mut hand = AreaHand::default();
        assert_eq!(hand.begin_record(), None);
        assert_eq!((hand.slot, hand.keep, hand.record), (-1, false, true));
        assert!(hand.holds_library());
        assert_eq!(hand.put_away(), Some(Command::BlueprintPut { to: None, record: false }));
        assert_eq!((hand.held, hand.keep, hand.record), (None, false, false));
        assert!(!hand.holds_library());
    }

    #[test]
    fn a_copy_of_a_record_goes_into_an_empty_slot_as_a_copy_and_a_swap_keeps_the_players_own() {
        let mut hand = AreaHand::default();
        hand.begin_record();
        assert_eq!(hand.put_into(5, true), Command::BlueprintPut { to: Some(5), record: true });
        assert_eq!((hand.held, hand.slot), (None, 0));
        hand.begin_record();
        assert_eq!(hand.put_into(6, false), Command::BlueprintPut { to: Some(6), record: true });
        assert_eq!((hand.keep, hand.record), (true, false), "what came out of the slot is the player's own");
        assert!(hand.holds_library());
    }

    #[test]
    fn a_kept_blueprint_goes_into_a_slot_without_the_record_flag() {
        let mut hand = AreaHand::default();
        hand.begin_copy();
        assert_eq!(hand.put_into(3, true), Command::BlueprintPut { to: Some(3), record: false });
    }

    #[test]
    fn a_refused_copy_of_the_library_is_kept_whichever_of_its_two_answers_comes_first() {
        let mut clip_first = AreaHand::default();
        clip_first.begin_record();
        clip_first.answer(held_clip(-1, HeldPage::Blueprint, false));
        clip_first.library_kept();
        let mut refusal_first = AreaHand::default();
        refusal_first.begin_record();
        refusal_first.library_kept();
        refusal_first.answer(held_clip(-1, HeldPage::Blueprint, false));
        for hand in [&clip_first, &refusal_first] {
            assert_eq!((hand.held, hand.slot, hand.keep, hand.record), (Some(Held::Blueprint), -1, true, false));
            assert!(hand.print.is_some(), "the kept blueprint is held");
        }
    }

    #[test]
    fn a_record_that_cannot_be_read_is_let_go_by_its_clip_whichever_comes_first() {
        let mut hand = AreaHand::default();
        hand.begin_record();
        hand.answer(held_clip(-1, HeldPage::Gone, false));
        assert_eq!((hand.held, hand.slot), (None, 0), "the hand is empty");
        assert!(!hand.holds_library());
    }

    /// The clip the bridge sends for what the hand holds from `slot` (`b`), with `book` for a book's stack (`bk`). A
    /// blueprint's page has one entity; the other words have none.
    fn held_clip(slot: i32, held: HeldPage, book: bool) -> Clip {
        let entities = if held == HeldPage::Blueprint { vec![ent(1, 0, 0, 0)] } else { Vec::new() };
        Clip { slot: Some(slot), held: Some(held), book, entities, ..Clip::default() }
    }

    #[test]
    fn a_held_book_page_makes_the_hand_for_each_kind_from_a_slot() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Book, 4);
        hand.answer(held_clip(4, HeldPage::Blueprint, true));
        assert_eq!((hand.held, hand.slot, hand.book), (Some(Held::Blueprint), 4, true));
        assert_eq!(hand.slot_tool(), Some((Tool::Book, 4)), "the book's tool, whatever the page");
        hand.answer(held_clip(4, HeldPage::Deconstruction, true));
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Deconstruct)), 4));
        hand.answer(held_clip(4, HeldPage::Upgrade, true));
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Upgrade)), 4));
        hand.answer(held_clip(4, HeldPage::Empty, true));
        assert_eq!((hand.held, hand.slot, hand.book), (Some(Held::Tool(Tool::Book)), 4, true));
    }

    #[test]
    fn a_held_book_page_keeps_the_library_stack_at_slot_minus_one() {
        let mut hand = AreaHand::default();
        hand.begin_copy();
        hand.answer(held_clip(-1, HeldPage::Blueprint, true));
        assert_eq!((hand.held, hand.slot), (Some(Held::Blueprint), -1));
        assert!(hand.print.is_some(), "the page's copy is held");
        hand.answer(held_clip(-1, HeldPage::Empty, false));
        assert_eq!((hand.held, hand.slot), (Some(Held::Tool(Tool::Blueprint)), -1), "an empty blueprint, not 0");
        assert!(!hand.book);
        assert_eq!(hand.into, None, "an empty page in a book is not filled by a drag");
    }

    #[test]
    fn a_held_answer_for_another_slot_is_dropped_and_a_page_in_a_book_starts_with_no_turn() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Book, 4);
        hand.answer(held_clip(5, HeldPage::Blueprint, true));
        assert_eq!(hand.held, Some(Held::Tool(Tool::Book)), "another slot's answer is dropped");
        hand.answer(held_clip(4, HeldPage::Blueprint, true));
        hand.rotate(false);
        hand.answer(held_clip(4, HeldPage::Blueprint, true));
        assert_eq!(hand.turn(), Turn::default(), "a new page starts with no turn");
    }

    #[test]
    fn a_held_answer_drops_a_drag_in_progress() {
        let mut hand = AreaHand::default();
        hand.take(Tool::Deconstruct);
        hand.press([0.0, 0.0], BuildMode::Ghost);
        assert!(hand.drag.is_some());
        hand.answer(held_clip(0, HeldPage::Upgrade, false));
        assert_eq!((hand.drag, hand.held), (None, Some(Held::Tool(Tool::Upgrade))));
    }

    #[test]
    fn gone_lets_go_of_the_hand_without_a_command() {
        let mut hand = AreaHand::default();
        hand.begin_copy();
        hand.answer(held_clip(-1, HeldPage::Gone, false));
        assert_eq!((hand.held, hand.slot, hand.book), (None, 0, false));
        assert_eq!(hand.put_away(), None, "nothing is left to put away");
    }

    #[test]
    fn a_slot_rule_is_quiet_for_a_held_book_whatever_its_page() {
        let mut hand = AreaHand::default();
        assert_eq!(slot_rule(true, Some((PlannerKind::Book, 4)), hand.slot_tool()), SlotRule::Take(Tool::Book, 4));
        assert_eq!(hand.take_slot(Tool::Book, 4), vec![Command::BlueprintLook { slot: 4 }]);
        assert_eq!(slot_rule(true, Some((PlannerKind::Book, 4)), hand.slot_tool()), SlotRule::Nothing, "asked once");
        for held in [HeldPage::Blueprint, HeldPage::Deconstruction, HeldPage::Upgrade, HeldPage::Empty] {
            hand.answer(held_clip(4, held, true));
            assert_eq!(slot_rule(true, Some((PlannerKind::Book, 4)), hand.slot_tool()), SlotRule::Nothing, "{held:?}");
        }
        hand.begin_copy();
        hand.answer(held_clip(-1, HeldPage::Deconstruction, true));
        assert_eq!(slot_rule(true, None, hand.slot_tool()), SlotRule::Nothing, "a book in the library stack");
    }

    #[test]
    fn a_blueprint_that_is_not_in_a_book_is_still_its_own_tool() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Blueprint, 4);
        hand.answer(held_clip(4, HeldPage::Blueprint, false));
        assert_eq!(hand.slot_tool(), Some((Tool::Blueprint, 4)));
        assert_eq!(slot_rule(true, Some((PlannerKind::Blueprint, 4)), hand.slot_tool()), SlotRule::Nothing);
    }

    #[test]
    fn a_book_in_the_hand_drags_and_places_nothing() {
        let mut hand = AreaHand::default();
        hand.take_slot(Tool::Book, 4);
        hand.answer(held_clip(4, HeldPage::Empty, true));
        assert_eq!(hand.press([0.0, 0.0], BuildMode::Normal), None);
        assert_eq!(hand.press([0.0, 0.0], BuildMode::Ghost), None);
        assert!(!hand.press_reverse([0.0, 0.0]));
        assert_eq!(hand.release([2.0, 2.0]), None);
        assert_eq!(hand.drag_view(), None);
        assert_eq!(hand.held, Some(Held::Tool(Tool::Book)), "it stays in the hand");
    }

    #[test]
    fn the_cycle_keys_send_one_page_step_only_with_a_book_in_the_hand() {
        let mut hand = AreaHand::default();
        assert_eq!(hand.page_step(1), None, "no book, no step: the wheel zooms");
        hand.take_slot(Tool::Book, 4);
        hand.answer(held_clip(4, HeldPage::Deconstruction, true));
        assert_eq!(hand.page_step(1), Some(Command::BookPage { q: None, slot: 4, path: Vec::new(), step: 1 }));
        assert_eq!(hand.page_step(-1), Some(Command::BookPage { q: None, slot: 4, path: Vec::new(), step: -1 }));
        let mut plain = AreaHand::default();
        plain.take_slot(Tool::Blueprint, 4);
        plain.answer(held_clip(4, HeldPage::Blueprint, false));
        assert_eq!(plain.page_step(1), None, "a blueprint that is not in a book");
        hand.begin_copy();
        hand.answer(held_clip(-1, HeldPage::Empty, true));
        assert_eq!(hand.page_step(1), Some(Command::BookPage { q: None, slot: -1, path: Vec::new(), step: 1 }));
    }

    #[test]
    fn putting_the_book_away_clears_it_and_a_library_book_gives_the_library_back() {
        let mut hand = AreaHand::default();
        hand.begin_copy();
        hand.answer(held_clip(-1, HeldPage::Empty, true));
        assert!(hand.book);
        assert_eq!(hand.put_away(), Some(Command::BlueprintPut { to: None, record: false }));
        assert!(!hand.book && hand.held.is_none());
    }

    #[test]
    fn the_equipment_switches_are_shortcuts_that_pass_an_area_tool() {
        let kb = Keybinds::parse("");
        let alt = Mods { alt: true, ..Mods::default() };
        for key in [KeyCode::KeyF, KeyCode::KeyE] {
            assert!(is_shortcut(&kb, Input::Key(key), alt));
            assert!(!stops_at_tool(&kb, Input::Key(key), alt), "{key:?} with Alt goes on to the switches");
        }
    }
}
