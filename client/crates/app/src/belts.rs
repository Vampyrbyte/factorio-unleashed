//! Transport belt pieces from their neighbours, as the game shapes them: a belt turns when nothing
//! feeds it from behind and exactly one side does; it gets a start cap when nothing feeds it from
//! behind (and it doesn't turn), and an end cap unless what's ahead carries straight on from it or
//! turns from it (side-loading onto a belt leaves the cap, under that belt).

use std::collections::HashMap;

use unleashed_assets::BeltShape;

/// Steps for the four directions (0 north, 1 east, 2 south, 3 west), in tiles.
const STEP: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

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

    fn at(&self, (x, y): (i64, i64), (dx, dy): (i64, i64)) -> Option<Node> {
        self.tiles.get(&(x + dx, y + dy)).copied()
    }

    /// The pieces of a belt on `tile` moving `dir`.
    pub fn pieces(&self, tile: (i64, i64), dir: u8) -> Pieces {
        let d = dir as usize % 4;
        let (fx, fy) = STEP[d];
        // Something on `offset` feeds this tile when it moves towards it.
        let feeds = |offset: (i64, i64)| {
            self.at(tile, offset).is_some_and(|n| STEP[n.dir as usize % 4] == (-offset.0, -offset.1))
        };
        let behind = feeds((-fx, -fy));
        let shape = self.shape(tile, dir);
        // Ahead carries on from this belt: moving the same way, or turning from this side.
        let ahead = (tile.0 + fx, tile.1 + fy);
        let taken = self.tiles.get(&ahead).is_some_and(|n| {
            n.dir as usize % 4 == d || self.shape(ahead, n.dir) == BeltShape::Curve { from: ((d + 2) % 4) as u8 }
        });
        Pieces { shape, start_cap: !behind && shape == BeltShape::Straight, end_cap: !taken }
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
    fn head_on_belts_dont_take_from_each_other() {
        let b = belts(&[((0, 0), 1), ((1, 0), 3)]);
        assert!(b.pieces((0, 0), 1).end_cap);
    }
}
