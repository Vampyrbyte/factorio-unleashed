//! Underground belts dragged with the build key held, in pairs: an entrance, then an exit on the
//! farthest tile within the max distance that is buildable and has a buildable tile after it for the
//! next entrance (the user's rule: room for both, so a gap of one tile is skipped), then the next
//! entrance, and so on. An exit with nothing buildable in reach is placed beyond it, unpaired (a
//! broken exit). Letting go stops the drag. The next entrance goes on the first buildable tile after
//! an exit, as soon as the cursor reaches it. The caller sends the builds; this only says where they
//! go.

use crate::belts::STEP;

/// What a drag piece is: an entrance, an exit with its entrance in reach, or an exit with none in
/// reach (`BrokenExit`, built with `exit` Some(true)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Entrance,
    Exit,
    BrokenExit,
}

/// A drag of underground belts along a line from `origin` in direction `dir`. `last` is the offset
/// along the line of the last piece placed (0 is the origin); `last_is_exit` says whether that piece
/// is an exit, so the next one is an entrance.
#[derive(Debug, Clone, PartialEq)]
pub struct UndergroundDrag {
    origin: [i64; 2],
    dir: u8,
    max: u32,
    entity: String,
    last: i64,
    last_is_exit: bool,
}

impl UndergroundDrag {
    /// A drag of `entity` (max distance `max`) going `dir` (0 north .. 3 west) from `origin`, whose
    /// first piece is an exit if `start_is_exit`, else an entrance.
    pub fn start(origin: [i64; 2], dir: u8, max: u32, entity: &str, start_is_exit: bool) -> Self {
        Self { origin, dir, max, entity: entity.to_string(), last: 0, last_is_exit: start_is_exit }
    }

    /// The underground belt entity this drag is for.
    pub fn entity(&self) -> &str {
        &self.entity
    }

    /// The direction the drag goes (0 north .. 3 west).
    pub fn dir(&self) -> u8 {
        self.dir
    }

    /// The cursor is now on `tile`; `can` says whether a tile can take a piece. Returns the pieces due
    /// now, in order, and records them. Nothing is due off the line, or behind the last piece.
    pub fn step(&mut self, tile: [i64; 2], can: impl Fn([i64; 2]) -> bool) -> Vec<([i64; 2], Piece)> {
        let (sx, sy) = STEP[self.dir as usize];
        let (dx, dy) = (tile[0] - self.origin[0], tile[1] - self.origin[1]);
        let n = dx * sx + dy * sy;
        if [self.origin[0] + n * sx, self.origin[1] + n * sy] != tile || n <= self.last {
            return Vec::new();
        }
        let at = |k: i64| [self.origin[0] + k * sx, self.origin[1] + k * sy];
        let max = i64::from(self.max);
        let mut out = Vec::new();
        loop {
            if self.last_is_exit {
                // An entrance goes on the first buildable tile past the exit, once the cursor reaches it.
                let Some(k) = (self.last + 1..=n).find(|&k| can(at(k))) else { break };
                out.push((at(k), Piece::Entrance));
                self.last = k;
                self.last_is_exit = false;
            } else {
                // Within reach of the entrance, the cursor has not yet asked for an exit.
                if n - self.last <= max {
                    break;
                }
                // The exit goes on the farthest tile in reach that is buildable, with the tile after it
                // free for the next entrance (k + 1 is at most n here, so that entrance is placed in this
                // call). Else, beyond reach, a broken exit.
                if let Some(k) = (self.last + 1..=self.last + max).rev().find(|&k| can(at(k)) && can(at(k + 1))) {
                    out.push((at(k), Piece::Exit));
                    self.last = k;
                } else if let Some(k) = (self.last + max + 1..=n).find(|&k| can(at(k))) {
                    out.push((at(k), Piece::BrokenExit));
                    self.last = k;
                } else {
                    break;
                }
                self.last_is_exit = true;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drag of `ub` (max 5) from [0, 0] going east, its first piece an entrance.
    fn east() -> UndergroundDrag {
        UndergroundDrag::start([0, 0], 1, 5, "ub", false)
    }

    /// A `can` that refuses the `blocked` tiles.
    fn free(blocked: &[[i64; 2]]) -> impl Fn([i64; 2]) -> bool + '_ {
        move |t| !blocked.contains(&t)
    }

    /// Steps `drag` east along y 0 to each of `xs`, with `blocked` tiles, and returns what each gave.
    fn run(drag: &mut UndergroundDrag, blocked: &[[i64; 2]], xs: &[i64]) -> Vec<Vec<([i64; 2], Piece)>> {
        xs.iter().map(|&x| drag.step([x, 0], free(blocked))).collect()
    }

    #[test]
    fn exit_at_max_then_next_entrance() {
        let mut drag = east();
        let got = run(&mut drag, &[], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(got[0..5], vec![Vec::new(); 5][..]);
        assert_eq!(got[5], vec![([5, 0], Piece::Exit), ([6, 0], Piece::Entrance)]);
        assert_eq!(got[6..11], vec![Vec::new(); 5][..]);
        assert_eq!(got[11], vec![([11, 0], Piece::Exit), ([12, 0], Piece::Entrance)]);
    }

    #[test]
    fn blocked_farthest_tile_moves_exit_back() {
        let mut drag = east();
        let got = run(&mut drag, &[[4, 0], [5, 0]], &[6, 9]);
        assert_eq!(got[0], vec![([2, 0], Piece::Exit), ([3, 0], Piece::Entrance)]);
        assert_eq!(got[1], vec![([8, 0], Piece::Exit), ([9, 0], Piece::Entrance)]);
    }

    #[test]
    fn a_gap_of_one_is_skipped() {
        let mut drag = east();
        let got = run(&mut drag, &[[2, 0], [4, 0], [5, 0]], &[6, 7]);
        assert_eq!(got[0], vec![([6, 0], Piece::BrokenExit)]);
        assert_eq!(got[1], vec![([7, 0], Piece::Entrance)]);
    }

    #[test]
    fn the_exit_stops_one_before_a_single_wall() {
        let mut drag = east();
        let got = run(&mut drag, &[[5, 0]], &[6]);
        assert_eq!(got[0], vec![([3, 0], Piece::Exit), ([4, 0], Piece::Entrance)]);
    }

    #[test]
    fn nothing_in_reach_gives_broken_exit() {
        let blocked: Vec<[i64; 2]> = (1..=6).map(|x| [x, 0]).collect();
        let mut drag = east();
        let got = run(&mut drag, &blocked, &[6, 7, 8]);
        assert_eq!(got[0], Vec::new());
        assert_eq!(got[1], vec![([7, 0], Piece::BrokenExit)]);
        assert_eq!(got[2], vec![([8, 0], Piece::Entrance)]);
    }

    #[test]
    fn a_jump_places_every_piece_passed() {
        let mut drag = east();
        let got = run(&mut drag, &[], &[13]);
        assert_eq!(
            got[0],
            vec![([5, 0], Piece::Exit), ([6, 0], Piece::Entrance), ([11, 0], Piece::Exit), ([12, 0], Piece::Entrance)]
        );
    }

    #[test]
    fn off_the_line_or_backwards_places_nothing() {
        let mut drag = east();
        assert_eq!(drag.step([3, 1], free(&[])), Vec::new());
        assert_eq!(drag.step([-2, 0], free(&[])), Vec::new());
        assert_eq!(drag.step([6, 0], free(&[])), vec![([5, 0], Piece::Exit), ([6, 0], Piece::Entrance)]);
        assert_eq!(drag.step([4, 0], free(&[])), Vec::new());
    }

    #[test]
    fn a_start_on_an_exit_places_an_entrance_next() {
        let mut drag = UndergroundDrag::start([0, 0], 1, 5, "ub", true);
        assert_eq!(drag.step([1, 0], free(&[])), vec![([1, 0], Piece::Entrance)]);
    }

    #[test]
    fn north_runs_up_the_map() {
        let mut drag = UndergroundDrag::start([0, 0], 0, 5, "ub", false);
        assert_eq!(drag.step([0, -6], free(&[])), vec![([0, -5], Piece::Exit), ([0, -6], Piece::Entrance)]);
    }

    #[test]
    fn accessors() {
        let drag = east();
        assert_eq!(drag.entity(), "ub");
        assert_eq!(drag.dir(), 1);
    }
}
