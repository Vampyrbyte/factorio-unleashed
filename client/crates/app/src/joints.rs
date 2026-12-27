//! Which piece of a pipe, heat pipe or wall to draw, from the sides each one is joined to.
//!
//! The bridge sends the joined sides (`pc` for pipes, `jn` for walls, gates and heat pipes); the game
//! picks the picture from them, so the client does too. [`Joints`] holds the pipes and walls of the view
//! by tile, for the questions that look at neighbours (pipe windows, a wall's filling). Pure functions,
//! tested without a game.

use std::collections::HashMap;

use unleashed_world::{Entity, EntityProto};

use crate::graphics::BodySort;

/// North, as the bridge's side bit.
pub const N: u8 = 1;
/// East, as the bridge's side bit.
pub const E: u8 = 2;
/// South, as the bridge's side bit.
pub const S: u8 = 4;
/// West, as the bridge's side bit.
pub const W: u8 = 8;

const NS: u8 = N | S;
const EW: u8 = E | W;
const NE: u8 = N | E;
const NW: u8 = N | W;
const SE: u8 = S | E;
const SW: u8 = S | W;
const ES: u8 = E | S;
const ESW: u8 = E | S | W;
const NEW: u8 = N | E | W;
const NES: u8 = N | E | S;
const NSW: u8 = N | S | W;
const ALL: u8 = N | E | S | W;

/// The piece of a pipe with these joined sides (`sides`, N/E/S/W bits). `window` says the straight pipe
/// has a window (see [`Joints::window`]); only a straight pipe can have one.
pub fn pipe_piece(sides: u8, window: bool) -> &'static str {
    match sides & ALL {
        NS if window => "straight_vertical_window",
        NS => "straight_vertical",
        EW if window => "straight_horizontal_window",
        EW => "straight_horizontal",
        NE => "corner_up_right",
        NW => "corner_up_left",
        SE => "corner_down_right",
        SW => "corner_down_left",
        NEW => "t_up",
        ESW => "t_down",
        NES => "t_right",
        NSW => "t_left",
        ALL => "cross",
        N => "ending_up",
        S => "ending_down",
        E => "ending_right",
        W => "ending_left",
        // No sides: a lone pipe.
        _ => "straight_vertical_single",
    }
}

/// The piece of a heat pipe with these joined sides. Heat pipes have no windows; their corners are named
/// for the two sides they join in the other order.
pub fn heat_pipe_piece(sides: u8) -> &'static str {
    match sides & ALL {
        NS => "straight_vertical",
        EW => "straight_horizontal",
        NE => "corner_right_up",
        NW => "corner_left_up",
        SE => "corner_right_down",
        SW => "corner_left_down",
        NEW => "t_up",
        ESW => "t_down",
        NES => "t_right",
        NSW => "t_left",
        ALL => "cross",
        N => "ending_up",
        S => "ending_down",
        E => "ending_right",
        W => "ending_left",
        // No sides: a lone heat pipe.
        _ => "single",
    }
}

/// The piece of a wall joined to these sides. Only joined walls count: the high bits (gates) and the
/// north side change nothing.
pub fn wall_piece(joined: u8) -> &'static str {
    match joined & ESW {
        E => "ending_right",
        S => "straight_vertical",
        W => "ending_left",
        EW => "straight_horizontal",
        ES => "corner_right_down",
        SW => "corner_left_down",
        ESW => "t_up",
        // No walls beside it: a lone wall.
        _ => "single",
    }
}

/// Whether a pipe's joined sides run straight through: exactly north and south, or east and west.
fn is_straight(sides: u8) -> bool {
    matches!(sides & ALL, NS | EW)
}

/// The side of a tile that a connection leading `d` (16-way) into it comes from: a connection facing north
/// comes from the south, and so on. Other directions give none.
pub fn side_towards(d: u8) -> u8 {
    match d {
        0 => S,
        4 => W,
        8 => N,
        12 => E,
        _ => 0,
    }
}

/// The sides of the tile at `at` (tiles) that the connections `ends` lead into: each end is the tile it
/// leads to and its 16-way direction, and counts when that tile is `at`.
pub fn sides_led_into(at: [f64; 2], ends: impl IntoIterator<Item = ([f64; 2], u8)>) -> u8 {
    ends.into_iter()
        .filter(|(next, _)| (next[0] - at[0]).abs() < 0.01 && (next[1] - at[1]).abs() < 0.01)
        .fold(0, |sides, (_, d)| sides | side_towards(d))
}

/// The pipes, infinity pipes and walls of the view by tile, each with its joined sides. Fill it with
/// real entities and ghosts, then ask about neighbours. Positions are in 1/256 tiles.
#[derive(Default)]
pub struct Joints {
    pipes: HashMap<(i64, i64), u8>,
    walls: HashMap<(i64, i64), u8>,
    /// Gates by tile: whether each is fully open.
    gates: HashMap<(i64, i64), bool>,
    /// The tiles where a ghost has a pipe connection of its own, with its body's sort key (pass and layer). A real
    /// pipe joined to one draws its cover, sorted with the ghost.
    ghost_ends: HashMap<(i64, i64), BodySort>,
}

/// The tile a 1/256-tile position is in.
fn tile(x: i64, y: i64) -> (i64, i64) {
    (x.div_euclid(256), y.div_euclid(256))
}

impl Joints {
    /// Forgets everything.
    pub fn clear(&mut self) {
        self.pipes.clear();
        self.walls.clear();
        self.gates.clear();
        self.ghost_ends.clear();
    }

    /// Notes that a ghost whose body sorts as `sort` has a pipe connection in the tile `at` (tiles).
    pub fn add_ghost_end(&mut self, at: [f64; 2], sort: BodySort) {
        self.ghost_ends.insert((at[0].floor() as i64, at[1].floor() as i64), sort);
    }

    /// The sort key of the ghost with a pipe connection in the tile `next` (tiles), if there is one.
    pub fn meets_ghost(&self, next: [f64; 2]) -> Option<BodySort> {
        self.ghost_ends.get(&(next[0].floor() as i64, next[1].floor() as i64)).copied()
    }

    /// Whether any ghost has a pipe connection in the view, so a real pipe may need to draw a cover to it.
    pub fn has_ghost_ends(&self) -> bool {
        !self.ghost_ends.is_empty()
    }

    /// Adds an entity, or a ghost by the prototype it stands for (`ghost`), with its joined sides. `protos` are
    /// the world's entity prototypes; an entity whose prototype is unknown is left out. `states` are the
    /// bridge's entity states by unit: a real gate in state 2 (fully open) counts as open.
    pub fn add_entity(&mut self, e: &Entity, protos: &HashMap<u32, EntityProto>, states: &HashMap<u64, i64>) {
        if let Some(p) = protos.get(&e.ghost.unwrap_or(e.proto)) {
            self.add(&p.kind, e.x, e.y, e.joined);
            if p.kind == "gate" {
                // A ghost is never open.
                let open = e.ghost.is_none() && states.get(&e.unit) == Some(&2);
                self.gates.insert(tile(e.x, e.y), open);
            }
        }
    }

    /// The bits of `gates` (N, E, S, W, as a wall's joined gates) whose neighbouring tile holds a fully open
    /// gate, for the wall at (x, y). Those sides draw the green lamp.
    pub fn open_gates(&self, x: i64, y: i64, gates: u8) -> u8 {
        let (tx, ty) = tile(x, y);
        [(N, 0, -1), (E, 1, 0), (S, 0, 1), (W, -1, 0)].into_iter().fold(0, |open, (side, dx, dy)| {
            if gates & side != 0 && self.gates.get(&(tx + dx, ty + dy)) == Some(&true) { open | side } else { open }
        })
    }

    /// Adds a thing of `kind` at (x, y) with its joined sides. Other kinds are ignored.
    fn add(&mut self, kind: &str, x: i64, y: i64, joined: u8) {
        match kind {
            "pipe" | "infinity-pipe" => {
                self.pipes.insert(tile(x, y), joined);
            }
            "wall" => {
                self.walls.insert(tile(x, y), joined);
            }
            _ => {}
        }
    }

    /// Whether the pipe at (x, y), joined to `sides`, has a window. Only a straight pipe (exactly north and
    /// south, or east and west) can. It has one when its tile's x + y is odd, or when either pipe it joins
    /// isn't a straight pipe too (an end, a corner, a tee, a pipe-to-ground or a machine).
    pub fn window(&self, x: i64, y: i64, sides: u8) -> bool {
        let (tx, ty) = tile(x, y);
        let (a, b) = match sides & ALL {
            NS => ((tx, ty - 1), (tx, ty + 1)),
            EW => ((tx - 1, ty), (tx + 1, ty)),
            _ => return false,
        };
        let straight = |t: (i64, i64)| self.pipes.get(&t).is_some_and(|j| is_straight(*j));
        (tx + ty).rem_euclid(2) == 1 || !straight(a) || !straight(b)
    }

    /// Whether the wall at (x, y), joined to `joined`, is the top right wall of a 2x2 block of walls. Its
    /// west and south walls are joined to it, and the wall to its west is joined to the one south of it.
    /// That wall draws the block's filling.
    pub fn filled(&self, x: i64, y: i64, joined: u8) -> bool {
        let (tx, ty) = tile(x, y);
        joined & W != 0 && joined & S != 0 && self.walls.get(&(tx - 1, ty)).is_some_and(|west| west & S != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The centre of tile (tx, ty), in 1/256 tiles.
    fn at(tx: i64, ty: i64) -> (i64, i64) {
        (tx * 256 + 128, ty * 256 + 128)
    }

    /// Adds a thing of `kind` on tile (tx, ty) with its joined sides.
    fn put(joints: &mut Joints, kind: &str, tx: i64, ty: i64, joined: u8) {
        let (x, y) = at(tx, ty);
        joints.add(kind, x, y, joined);
    }

    /// A world's prototype of `kind`, for `add_entity`.
    fn proto(kind: &str) -> EntityProto {
        EntityProto { name: kind.into(), kind: kind.into(), selection: [0.0; 4], map_colour: [0; 3] }
    }

    /// An entity (or a ghost, when `ghost` is its real prototype's id) of prototype `proto` on tile (tx, ty).
    fn entity(proto: u32, ghost: Option<u32>, tx: i64, ty: i64, joined: u8) -> Entity {
        let (x, y) = at(tx, ty);
        let extra = ghost.map(|g| serde_json::json!({"gh": g}));
        let record = unleashed_protocol::EntityRecord { unit: 1, proto, x, y, dir: 0, extra };
        Entity { joined, ..Entity::from(&record) }
    }

    #[test]
    fn add_entity_takes_real_pipes_and_ghosts_by_their_kind_and_skips_the_rest() {
        // Prototype 10 is the ghost prototype: a ghost is its real prototype's kind (`ghost`).
        let protos =
            HashMap::from([(1, proto("pipe")), (2, proto("wall")), (3, proto("lamp")), (10, proto("entity-ghost"))]);
        let none = HashMap::new();
        let mut joints = Joints::default();
        joints.add_entity(&entity(1, None, 0, 0, E | W), &protos, &none);
        joints.add_entity(&entity(10, Some(1), 1, 0, N | S), &protos, &none);
        joints.add_entity(&entity(2, None, 2, 0, S), &protos, &none);
        joints.add_entity(&entity(10, Some(2), 3, 0, E), &protos, &none);
        joints.add_entity(&entity(3, None, 4, 0, E | W), &protos, &none);
        joints.add_entity(&entity(99, None, 5, 0, E | W), &protos, &none);
        assert_eq!(joints.pipes.get(&(0, 0)), Some(&(E | W)), "a real pipe");
        assert_eq!(joints.pipes.get(&(1, 0)), Some(&(N | S)), "a ghost pipe, by its real kind");
        assert_eq!(joints.walls.get(&(2, 0)), Some(&S), "a wall");
        assert_eq!(joints.walls.get(&(3, 0)), Some(&E), "a ghost wall, by its real kind");
        assert!(!joints.pipes.contains_key(&(4, 0)) && !joints.walls.contains_key(&(4, 0)), "a lamp adds nothing");
        assert!(!joints.pipes.contains_key(&(5, 0)), "an unknown prototype adds nothing");
    }

    #[test]
    fn pipe_pieces_follow_the_joined_sides() {
        let cases = [
            (0, "straight_vertical_single"),
            (N | S, "straight_vertical"),
            (E | W, "straight_horizontal"),
            (N | E, "corner_up_right"),
            (N | W, "corner_up_left"),
            (S | E, "corner_down_right"),
            (S | W, "corner_down_left"),
            (N | E | W, "t_up"),
            (E | S | W, "t_down"),
            (N | E | S, "t_right"),
            (N | S | W, "t_left"),
            (ALL, "cross"),
            (N, "ending_up"),
            (S, "ending_down"),
            (E, "ending_right"),
            (W, "ending_left"),
        ];
        for (sides, piece) in cases {
            assert_eq!(pipe_piece(sides, false), piece, "sides {sides:04b}");
        }
    }

    #[test]
    fn a_straight_pipe_with_a_window_takes_the_window_piece() {
        assert_eq!(pipe_piece(N | S, true), "straight_vertical_window");
        assert_eq!(pipe_piece(E | W, true), "straight_horizontal_window");
        assert_eq!(pipe_piece(N | E, true), "corner_up_right", "only straight pipes have windows");
    }

    #[test]
    fn heat_pipe_pieces_follow_the_joined_sides() {
        let cases = [
            (0, "single"),
            (N | S, "straight_vertical"),
            (E | W, "straight_horizontal"),
            (N | E, "corner_right_up"),
            (N | W, "corner_left_up"),
            (S | E, "corner_right_down"),
            (S | W, "corner_left_down"),
            (N | E | W, "t_up"),
            (E | S | W, "t_down"),
            (N | E | S, "t_right"),
            (N | S | W, "t_left"),
            (ALL, "cross"),
            (N, "ending_up"),
            (S, "ending_down"),
            (E, "ending_right"),
            (W, "ending_left"),
        ];
        for (sides, piece) in cases {
            assert_eq!(heat_pipe_piece(sides), piece, "sides {sides:04b}");
        }
    }

    #[test]
    fn wall_pieces_follow_the_joined_walls_and_ignore_north_and_gates() {
        let cases = [
            (0, "single"),
            (S, "straight_vertical"),
            (E, "ending_right"),
            (W, "ending_left"),
            (E | W, "straight_horizontal"),
            (E | S, "corner_right_down"),
            (W | S, "corner_left_down"),
            (E | S | W, "t_up"),
        ];
        for (joined, piece) in cases {
            assert_eq!(wall_piece(joined), piece, "joined {joined:08b}");
            assert_eq!(wall_piece(joined | N), piece, "north changes nothing");
            assert_eq!(wall_piece(joined | 0x80), piece, "a gate changes nothing");
        }
    }

    #[test]
    fn a_run_of_six_pipes_has_windows_by_the_tile_parity_inside_it() {
        // Six pipes along a row, from tile x0: the ends are endings, so the pipes beside them always have
        // a window. Between them a pipe has one only on an odd tile.
        for x0 in [0, 1] {
            let mut joints = Joints::default();
            for i in 0..6 {
                let sides = match i {
                    0 => E,
                    5 => W,
                    _ => E | W,
                };
                put(&mut joints, "pipe", x0 + i, 0, sides);
            }
            let window = |i: i64| {
                let (x, y) = at(x0 + i, 0);
                joints.window(x, y, E | W)
            };
            for i in 1..5 {
                let odd = (x0 + i).rem_euclid(2) == 1;
                let beside_end = i == 1 || i == 4;
                assert_eq!(window(i), odd || beside_end, "run from {x0}, pipe {i}");
            }
        }
    }

    #[test]
    fn a_pipe_beside_something_that_is_not_a_straight_pipe_has_a_window() {
        // An even tile with a straight pipe to the east and nothing (a machine, say) to the west.
        let mut joints = Joints::default();
        put(&mut joints, "pipe", 2, 0, E | W);
        put(&mut joints, "pipe", 3, 0, E | W);
        let (x, y) = at(2, 0);
        assert!(joints.window(x, y, E | W), "the west side isn't a straight pipe");
        // Both neighbours straight on an even tile: no window.
        put(&mut joints, "pipe", 1, 0, E | W);
        assert!(!joints.window(x, y, E | W), "both neighbours straight, even tile");
    }

    #[test]
    fn a_window_needs_a_straight_pipe() {
        let mut joints = Joints::default();
        put(&mut joints, "pipe", 1, 0, E | W);
        let (x, y) = at(1, 0);
        assert!(!joints.window(x, y, N | E), "a corner has none");
        assert!(!joints.window(x, y, 0), "a lone pipe has none");
    }

    #[test]
    fn infinity_pipes_count_as_pipes_and_other_kinds_do_not() {
        let mut joints = Joints::default();
        put(&mut joints, "infinity-pipe", -1, 0, E | W);
        put(&mut joints, "pipe", 0, 0, E | W);
        put(&mut joints, "pipe", 1, 0, E | W);
        let (x, y) = at(0, 0);
        assert!(!joints.window(x, y, E | W), "an infinity pipe to the west is straight, so both sides are");
        // A pipe-to-ground to the east is not in the map, so the pipe on tile 2 has a window.
        put(&mut joints, "pipe-to-ground", 3, 0, E | W);
        put(&mut joints, "pipe", 2, 0, E | W);
        let (x, y) = at(2, 0);
        assert!(joints.window(x, y, E | W), "a pipe-to-ground isn't a straight pipe");
        // A gate is not a pipe either: the pipe on tile 4 has a window next to one.
        put(&mut joints, "gate", 5, 0, E | W);
        put(&mut joints, "pipe", 4, 0, E | W);
        let (x, y) = at(4, 0);
        assert!(joints.window(x, y, E | W), "a gate isn't a straight pipe");
    }

    /// Walls of a 2x2 block at tiles (0,0)..(1,1), joined as the game joins them.
    fn block() -> Joints {
        let mut joints = Joints::default();
        let walls = [((0, 0), E | S), ((1, 0), W | S), ((0, 1), N | E), ((1, 1), N | W)];
        for ((tx, ty), joined) in walls {
            let (x, y) = at(tx, ty);
            joints.add("wall", x, y, joined);
        }
        joints
    }

    #[test]
    fn only_the_top_right_wall_of_a_block_is_filled() {
        let joints = block();
        let filled = |tx, ty, joined| {
            let (x, y) = at(tx, ty);
            joints.filled(x, y, joined)
        };
        assert!(filled(1, 0, W | S), "the top right wall");
        assert!(!filled(0, 0, E | S), "the top left wall");
        assert!(!filled(0, 1, N | E), "the bottom left wall");
        assert!(!filled(1, 1, N | W), "the bottom right wall");
    }

    #[test]
    fn a_wall_is_lit_green_only_beside_a_fully_open_gate() {
        // An open gate east of tile (1,0), a closed one west of it, and a ghost gate south of it (never open).
        let protos = HashMap::from([(4, proto("gate")), (10, proto("entity-ghost"))]);
        let open = HashMap::from([(1u64, 2i64)]);
        let mut joints = Joints::default();
        joints.add_entity(&entity(4, None, 2, 0, 0), &protos, &open);
        joints.add_entity(&entity(4, None, 0, 0, 0), &protos, &HashMap::from([(1u64, 0i64)]));
        joints.add_entity(&entity(10, Some(4), 1, 1, 0), &protos, &open);
        let (x, y) = at(1, 0);
        assert_eq!(joints.open_gates(x, y, E | W), E, "the open gate east, not the closed one west");
        assert_eq!(joints.open_gates(x, y, N | E | S | W), E, "only the sides with a gate count");
        assert_eq!(joints.open_gates(x, y, 0), 0);
        assert_eq!(joints.open_gates(x, y, S), 0, "a ghost gate is never open");
    }

    #[test]
    fn an_l_of_three_walls_has_no_filling() {
        // Walls at (0,0), (0,1) and (1,1): the top right tile (1,0) is empty, so nothing is filled.
        let mut joints = Joints::default();
        joints.add("wall", at(0, 0).0, at(0, 0).1, E | S);
        joints.add("wall", at(0, 1).0, at(0, 1).1, N | E);
        joints.add("wall", at(1, 1).0, at(1, 1).1, N | W);
        let (x, y) = at(1, 1);
        assert!(!joints.filled(x, y, N | W));
        let (x, y) = at(0, 1);
        assert!(!joints.filled(x, y, N | E));
    }

    #[test]
    fn a_connection_comes_from_the_side_opposite_its_direction() {
        assert_eq!(side_towards(0), S, "north leads into a tile from the south");
        assert_eq!(side_towards(4), W);
        assert_eq!(side_towards(8), N);
        assert_eq!(side_towards(12), E);
        assert_eq!(side_towards(2), 0, "other directions give no side");
    }

    #[test]
    fn sides_led_into_counts_the_ends_on_the_tile() {
        let here = [5.5, 3.5];
        // A pipe to the west leads east into the tile, one to the east leads west into it.
        let west = (here, 4);
        let east = (here, 12);
        assert_eq!(sides_led_into(here, [west, east]), E | W);
        // An end a tile away leads into another tile (4.5), so it doesn't count.
        let far = ([4.5, 3.5], 4);
        assert_eq!(sides_led_into(here, [west, far]), W);
        assert_eq!(sides_led_into(here, [far]), 0, "none");
        assert_eq!(sides_led_into(here, []), 0);
    }

    #[test]
    fn a_held_pipe_between_two_ends_has_a_straight_window() {
        // Ends on tiles 1 and 3 join the held pipe on even tile 2: it is straight with a window.
        let mut joints = Joints::default();
        put(&mut joints, "pipe", 1, 0, E);
        put(&mut joints, "pipe", 3, 0, W);
        let (x, y) = at(2, 0);
        assert_eq!(pipe_piece(E | W, joints.window(x, y, E | W)), "straight_horizontal_window");
    }

    #[test]
    fn a_ghost_end_is_met_in_its_whole_tile_only() {
        use unleashed_assets::RenderLayer;
        let mut joints = Joints::default();
        let sort = (0, RenderLayer::Floor);
        joints.add_ghost_end([5.2, 3.9], sort);
        assert_eq!(joints.meets_ghost([5.0, 3.0]), Some(sort), "the tile's corner");
        assert_eq!(joints.meets_ghost([5.99, 3.01]), Some(sort), "the tile's other corner");
        assert_eq!(joints.meets_ghost([6.0, 3.0]), None, "the next tile");
        assert_eq!(joints.meets_ghost([5.5, 2.99]), None, "the tile above");
        joints.clear();
        assert_eq!(joints.meets_ghost([5.5, 3.5]), None, "forgotten by clear");
    }
}
