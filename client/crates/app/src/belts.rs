//! Transport belt pieces from their neighbours, as the game shapes them: a belt turns when nothing
//! feeds it from behind and exactly one side does; it gets a start cap when nothing feeds it from
//! behind (and it doesn't turn), and an end cap unless what's ahead carries straight on from it or
//! turns from it (side-loading onto a belt leaves the cap, under that belt). Two belts in line that
//! meet head-on or back to back get no caps where they meet.

use std::collections::HashMap;

use unleashed_assets::BeltShape;

/// Steps for the four directions (0 north, 1 east, 2 south, 3 west), in tiles.
pub(crate) const STEP: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// What occupies a tile, for belt shapes: something belt-like, moving `dir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub dir: u8,
}

/// Belt-like things by tile.
#[derive(Default)]
pub struct Belts {
    tiles: HashMap<(i64, i64), Node>,
}

/// What a belt looks like: its piece, and its caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pieces {
    pub shape: BeltShape,
    pub start_cap: bool,
    pub end_cap: bool,
}

impl Belts {
    pub fn clear(&mut self) {
        self.tiles.clear();
    }

    /// Adds a belt-like entity's tile (`kind` its prototype type; `x`, `y` in 1/256 tiles).
    /// Splitters take the two tiles across their direction.
    pub fn add(&mut self, kind: &str, x: i64, y: i64, dir: u8) {
        let tile = |x: i64, y: i64| (x.div_euclid(256), y.div_euclid(256));
        match kind {
            "transport-belt" | "underground-belt" | "loader" | "loader-1x1" | "linked-belt" => {
                self.tiles.insert(tile(x, y), Node { dir });
            }
            "splitter" => {
                let (sx, sy) = STEP[((dir + 1) % 4) as usize];
                self.tiles.insert(tile(x + sx * 128, y + sy * 128), Node { dir });
                self.tiles.insert(tile(x - sx * 128, y - sy * 128), Node { dir });
            }
            _ => {}
        }
    }

    /// The belt-like node on `tile`, if any.
    pub fn node(&self, tile: (i64, i64)) -> Option<Node> {
        self.tiles.get(&tile).copied()
    }

    fn at(&self, (x, y): (i64, i64), (dx, dy): (i64, i64)) -> Option<Node> {
        self.tiles.get(&(x + dx, y + dy)).copied()
    }

    /// The pieces of a belt on `tile` moving `dir`.
    pub fn pieces(&self, tile: (i64, i64), dir: u8) -> Pieces {
        let shape = self.shape(tile, dir);
        let (start, end) = self.caps(tile, dir);
        Pieces { shape, start_cap: start && shape == BeltShape::Straight, end_cap: end }
    }

    /// Which caps a belt-like lane on `tile` moving `dir` needs, whatever its shape: (start, end).
    /// Start: nothing feeds it from behind and it isn't back to back with a belt behind; end: what's
    /// ahead doesn't take it (the same rule as `pieces`' end cap).
    pub fn caps(&self, tile: (i64, i64), dir: u8) -> (bool, bool) {
        let d = dir as usize % 4;
        let (fx, fy) = STEP[d];
        // Something on `offset` feeds this tile when it moves towards it.
        let feeds = |offset: (i64, i64)| {
            self.at(tile, offset).is_some_and(|n| STEP[n.dir as usize % 4] == (-offset.0, -offset.1))
        };
        let behind = feeds((-fx, -fy));
        // Behind, a belt in line moving away (back to back).
        let back_to_back = self.at(tile, (-fx, -fy)).is_some_and(|n| n.dir as usize % 4 == (d + 2) % 4);
        // Ahead carries on from this belt: moving the same way, or turning from this side.
        let ahead = (tile.0 + fx, tile.1 + fy);
        // ... or meets it head-on.
        let taken = self.tiles.get(&ahead).is_some_and(|n| {
            n.dir as usize % 4 == d
                || n.dir as usize % 4 == (d + 2) % 4
                || self.shape(ahead, n.dir) == BeltShape::Curve { from: ((d + 2) % 4) as u8 }
        });
        (!behind && !back_to_back, !taken)
    }

    /// The piece of a belt on `tile` moving `dir`: turning when fed from one side only (`from`
    /// names that side), else straight.
    fn shape(&self, tile: (i64, i64), dir: u8) -> BeltShape {
        let d = dir as usize % 4;
        let feeds = |side: usize| {
            let offset = STEP[side];
            self.at(tile, offset).is_some_and(|n| STEP[n.dir as usize % 4] == (-offset.0, -offset.1))
        };
        match (feeds((d + 2) % 4), feeds((d + 3) % 4), feeds((d + 1) % 4)) {
            (false, true, false) => BeltShape::Curve { from: ((d + 3) % 4) as u8 },
            (false, false, true) => BeltShape::Curve { from: ((d + 1) % 4) as u8 },
            _ => BeltShape::Straight,
        }
    }
}

/// The direction (0 north .. 3 west) of a 16-way direction.
pub fn dir4(dir16: u8) -> u8 {
    ((dir16 as u32 + 2) / 4 % 4) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belts(list: &[((i64, i64), u8)]) -> Belts {
        let mut b = Belts::default();
        for &((x, y), dir) in list {
            b.add("transport-belt", x * 256 + 128, y * 256 + 128, dir);
        }
        b
    }

    #[test]
    fn a_run_east_then_south() {
        // Three east, then two south from the end: (0,0) (1,0) (2,0) east; (3,0) (3,1) south.
        let b = belts(&[((0, 0), 1), ((1, 0), 1), ((2, 0), 1), ((3, 0), 2), ((3, 1), 2)]);
        let first = b.pieces((0, 0), 1);
        assert_eq!(first, Pieces { shape: BeltShape::Straight, start_cap: true, end_cap: false });
        let middle = b.pieces((1, 0), 1);
        assert_eq!(middle, Pieces { shape: BeltShape::Straight, start_cap: false, end_cap: false });
        // The corner: moving south, fed from the west.
        let corner = b.pieces((3, 0), 2);
        assert_eq!(corner, Pieces { shape: BeltShape::Curve { from: 3 }, start_cap: false, end_cap: false });
        let last = b.pieces((3, 1), 2);
        assert_eq!(last, Pieces { shape: BeltShape::Straight, start_cap: false, end_cap: true });
    }

    #[test]
    fn side_loading_from_both_sides_stays_straight() {
        // (1,1) moves north; (0,1) moves east into it, (2,1) west into it.
        let b = belts(&[((1, 1), 0), ((0, 1), 1), ((2, 1), 3)]);
        assert_eq!(b.pieces((1, 1), 0).shape, BeltShape::Straight);
    }

    #[test]
    fn side_loading_keeps_its_end_cap() {
        // (0,1) moves east into the side of (1,1), which moves south and is fed from behind too.
        let b = belts(&[((1, 0), 2), ((1, 1), 2), ((0, 1), 1)]);
        assert!(b.pieces((0, 1), 1).end_cap);
        assert_eq!(b.pieces((1, 1), 2).shape, BeltShape::Straight);
    }

    #[test]
    fn head_on_belts_have_no_end_caps_where_they_meet() {
        let b = belts(&[((0, 0), 1), ((1, 0), 3)]);
        assert!(!b.pieces((0, 0), 1).end_cap);
        assert!(!b.pieces((1, 0), 3).end_cap);
        // Their outer ends keep their start caps.
        assert!(b.pieces((0, 0), 1).start_cap);
    }

    #[test]
    fn a_lone_splitter_has_both_caps_on_each_lane() {
        // An east splitter across tiles (6,5) and (6,6): its lanes take both caps.
        let mut b = Belts::default();
        b.add("splitter", 6 * 256, 5 * 256 + 128, 1);
        assert_eq!(b.caps((6, 5), 1), (true, true));
        assert_eq!(b.caps((6, 6), 1), (true, true));
    }

    #[test]
    fn a_splitter_lane_with_a_belt_ahead_has_no_end_cap() {
        let mut b = Belts::default();
        b.add("splitter", 6 * 256, 5 * 256 + 128, 1);
        b.add("transport-belt", 7 * 256 + 128, 5 * 256 + 128, 1);
        assert_eq!(b.caps((6, 5), 1), (true, false));
        assert_eq!(b.caps((6, 6), 1), (true, true));
    }

    #[test]
    fn back_to_back_belts_have_no_start_caps_where_they_meet() {
        // (0,0) moves west, (1,0) east, upright too: (5,0) moves north, (5,1) south.
        let b = belts(&[((0, 0), 3), ((1, 0), 1), ((5, 0), 0), ((5, 1), 2)]);
        for (tile, dir) in [((0, 0), 3), ((1, 0), 1), ((5, 0), 0), ((5, 1), 2)] {
            let p = b.pieces(tile, dir);
            assert!(!p.start_cap && p.end_cap, "{tile:?}: {p:?}");
        }
    }
}
