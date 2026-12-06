//! Belt drags: building belts with the build key held. The drag stays on the line the head belt
//! faces, can be turned by rotate, and crosses obstacles with an underground pair when one fits (else
//! it skips them, leaving a gap). It only plans the builds; the caller sends them.

/// Steps for the four directions (0 north, 1 east, 2 south, 3 west), in tiles.
const STEP: [[i64; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

/// What a tile is to a belt drag going `dir`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// A belt can be built here.
    Free,
    /// Something is in the way.
    Blocked,
    /// A belt could go here, but it is out of the character's reach.
    TooFar,
    /// A belt facing the drag's direction is already here.
    Same,
}

/// The underground a drag may use: how far it reaches and how many there are (`u32::MAX` for ghosts).
#[derive(Debug, Clone, Copy)]
pub struct Under {
    pub max_distance: u32,
    pub have: u32,
}

/// One build the drag asks for, facing `dir` (0 north .. 3 west).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Belt { tile: [i64; 2], dir: u8 },
    Underground { tile: [i64; 2], dir: u8 },
}

/// A belt drag: the head belt (the last one built or kept), the way it goes, and how many
/// undergrounds it has used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeltDrag {
    head: [i64; 2],
    dir: u8,
    used: u32,
}

impl BeltDrag {
    /// A drag whose head belt is on `tile`, facing `dir`.
    pub fn start(tile: [i64; 2], dir: u8) -> Self {
        Self { head: tile, dir: dir % 4, used: 0 }
    }

    /// The head belt's tile.
    pub fn head(&self) -> [i64; 2] {
        self.head
    }

    /// The way the drag goes.
    pub fn dir(&self) -> u8 {
        self.dir
    }

    /// The builds for the cursor now on tile `cursor`. The cursor is projected on the line; nothing
    /// happens at or behind the head. Free tiles get belts; an obstacle is crossed by an underground
    /// pair (the entrance on the last belt before it) once the cursor has passed it, if the exit is
    /// within `under`'s reach and enough are left; otherwise it is skipped and a gap is left.
    pub fn advance(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step> {
        let step = STEP[self.dir as usize];
        let k = (cursor[0] - self.head[0]) * step[0] + (cursor[1] - self.head[1]) * step[1];
        let mut out = Vec::new();
        if k <= 0 {
            return out;
        }
        let head0 = self.head;
        let dir = self.dir;
        let tile = |j: i64| [head0[0] + j * step[0], head0[1] + j * step[1]];
        let mut last = 0;
        let mut j = 1;
        while j <= k {
            match spot(tile(j)) {
                Spot::Same => {
                    last = j;
                    j += 1;
                }
                Spot::Free => {
                    out.push(Step::Belt { tile: tile(j), dir });
                    last = j;
                    j += 1;
                }
                Spot::TooFar => break,
                Spot::Blocked => {
                    let reach = under.filter(|u| u.have.saturating_sub(self.used) >= 2).map(|u| u.max_distance as i64);
                    let exit = reach.and_then(|r| (j + 1..=last + r).find(|&e| spot(tile(e)) == Spot::Free));
                    match exit {
                        Some(e) if e > k => break,
                        Some(e) => {
                            out.push(Step::Underground { tile: tile(last), dir });
                            out.push(Step::Underground { tile: tile(e), dir });
                            self.used += 2;
                            last = e;
                            j = e + 1;
                        }
                        None => match (j + 1..=k).find(|&e| spot(tile(e)) == Spot::Free) {
                            Some(e) => j = e,
                            None => break,
                        },
                    }
                }
            }
        }
        self.head = tile(last);
        out
    }

    /// Turns the drag to `dir`: the head belt is rebuilt facing it.
    pub fn turn(&mut self, dir: u8) -> Step {
        self.dir = dir % 4;
        Step::Belt { tile: self.head, dir: self.dir }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// East along y = 0 from x = 0: `blocked` and `far` are x values; everything else is free.
    fn line(blocked: &'static [i64], far: &'static [i64], same: &'static [i64]) -> impl Fn([i64; 2]) -> Spot {
        move |t| {
            if blocked.contains(&t[0]) {
                Spot::Blocked
            } else if far.contains(&t[0]) {
                Spot::TooFar
            } else if same.contains(&t[0]) {
                Spot::Same
            } else {
                Spot::Free
            }
        }
    }

    fn belt(x: i64) -> Step {
        Step::Belt { tile: [x, 0], dir: 1 }
    }

    fn under(x: i64) -> Step {
        Step::Underground { tile: [x, 0], dir: 1 }
    }

    const BIG: Option<Under> = Some(Under { max_distance: 5, have: 10 });

    #[test]
    fn a_straight_run_of_three() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[], &[], &[]), BIG), vec![belt(1), belt(2), belt(3)]);
        assert_eq!(d.head(), [3, 0]);
    }

    #[test]
    fn the_cursor_off_to_the_side_still_builds_along_the_line() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([2, 7], line(&[], &[], &[]), BIG), vec![belt(1), belt(2)]);
    }

    #[test]
    fn behind_the_head_nothing_is_built() {
        let mut d = BeltDrag::start([4, 0], 1);
        assert!(d.advance([2, 0], line(&[], &[], &[]), BIG).is_empty());
        assert!(d.advance([4, 0], line(&[], &[], &[]), BIG).is_empty());
        assert_eq!(d.head(), [4, 0]);
    }

    #[test]
    fn too_far_stops_the_drag_and_keeps_the_head() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([5, 0], line(&[], &[3, 4, 5], &[]), BIG), vec![belt(1), belt(2)]);
        assert_eq!(d.head(), [2, 0]);
    }

    #[test]
    fn an_obstacle_waits_until_the_cursor_has_passed_it() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[2, 3], &[], &[]), BIG), vec![belt(1)]);
        assert_eq!(d.head(), [1, 0]);
    }

    #[test]
    fn an_obstacle_is_crossed_with_an_underground_pair() {
        let mut d = BeltDrag::start([0, 0], 1);
        let steps = d.advance([5, 0], line(&[2, 3], &[], &[]), BIG);
        assert_eq!(steps, vec![belt(1), under(1), under(4), belt(5)]);
        assert_eq!(d.head(), [5, 0]);
    }

    #[test]
    fn an_exit_beyond_the_reach_leaves_a_gap() {
        let mut d = BeltDrag::start([0, 0], 1);
        let short = Some(Under { max_distance: 2, have: 10 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), short), vec![belt(1), belt(4), belt(5)]);
    }

    #[test]
    fn too_few_undergrounds_leave_a_gap() {
        let mut d = BeltDrag::start([0, 0], 1);
        let one = Some(Under { max_distance: 5, have: 1 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), one), vec![belt(1), belt(4), belt(5)]);
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), None), vec![belt(1), belt(4), belt(5)]);
    }

    #[test]
    fn a_belt_already_there_is_kept_without_a_build() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[], &[], &[2]), BIG), vec![belt(1), belt(3)]);
        assert_eq!(d.head(), [3, 0]);
    }

    #[test]
    fn turning_then_advancing_goes_along_the_new_line() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([2, 0], line(&[], &[], &[]), BIG);
        assert_eq!(d.turn(2), Step::Belt { tile: [2, 0], dir: 2 });
        let steps = d.advance([2, 2], |_| Spot::Free, BIG);
        assert_eq!(steps, vec![Step::Belt { tile: [2, 1], dir: 2 }, Step::Belt { tile: [2, 2], dir: 2 }]);
        assert_eq!(d.head(), [2, 2]);
    }
}
