//! Belt drags: building belts with the build key held. The drag stays on the line the head belt
//! faces, can be turned by rotate, and crosses obstacles with an underground pair when one fits (else
//! it skips them, leaving a gap). It only plans the builds; the caller sends them.

use crate::placement::Verdict;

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

/// Whether a belt drag may start on a preview with this verdict: where it can be built, or a ghost
/// that isn't blocked.
pub fn start_due(verdict: Verdict, ghost: bool) -> bool {
    verdict == Verdict::Buildable || (ghost && verdict != Verdict::Blocked)
}

/// A belt drag: the head belt (the last one built or kept), the way it goes, the undergrounds it has
/// left (counted once, at its first use, so the inventory's changes don't count twice) and whether the
/// head is an underground exit (an entrance can't go on one). A drag of real belts also counts the
/// belts it may still lay (`limit_belts`): when they run out it stops, as the game's does, rather than
/// going on as ghosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeltDrag {
    head: [i64; 2],
    dir: u8,
    budget: Option<u32>,
    head_exit: bool,
    belts_left: Option<u32>,
    /// Whether the head belt was built as a ghost (the bridge's state of it, as the drag last built it).
    head_ghost: bool,
}

impl BeltDrag {
    /// A drag whose head belt is on `tile`, facing `dir`. Its head is not a ghost (see `set_head_ghost`).
    pub fn start(tile: [i64; 2], dir: u8) -> Self {
        Self { head: tile, dir: dir % 4, budget: None, head_exit: false, belts_left: None, head_ghost: false }
    }

    /// Lets the drag lay at most `n` more belts (the inventory's count, less any the starting build
    /// used): counted by the drag, so the inventory's late echo can't let it lay more than there are.
    pub fn limit_belts(&mut self, n: u32) {
        self.belts_left = Some(n);
    }

    /// Whether the drag has a limit on its real belts yet (see `limit_belts`).
    pub fn has_belt_limit(&self) -> bool {
        self.belts_left.is_some()
    }

    /// Records whether the head belt was built as a ghost, so a turn knows if a real build is needed.
    pub fn set_head_ghost(&mut self, ghost: bool) {
        self.head_ghost = ghost;
    }

    /// Whether the head belt was last built as a ghost (see `set_head_ghost`).
    pub fn head_ghost(&self) -> bool {
        self.head_ghost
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
        if self.budget.is_none() {
            self.budget = under.map(|u| u.have);
        }
        let mut exit_head = self.head_exit;
        let head0 = self.head;
        let dir = self.dir;
        let tile = |j: i64| [head0[0] + j * step[0], head0[1] + j * step[1]];
        let mut last = 0;
        let mut j = 1;
        while j <= k {
            match spot(tile(j)) {
                Spot::Same => {
                    exit_head = false;
                    last = j;
                    j += 1;
                }
                Spot::Free => {
                    match self.belts_left {
                        Some(0) => break,
                        Some(n) => self.belts_left = Some(n - 1),
                        None => {}
                    }
                    out.push(Step::Belt { tile: tile(j), dir });
                    exit_head = false;
                    last = j;
                    j += 1;
                }
                Spot::TooFar => break,
                Spot::Blocked => {
                    let left = self.budget.unwrap_or(0);
                    let reach = under.filter(|_| left >= 2 && !exit_head).map(|u| u.max_distance as i64);
                    let exit = reach.and_then(|r| (j + 1..=last + r).find(|&e| spot(tile(e)) == Spot::Free));
                    match exit {
                        Some(e) if e > k => break,
                        Some(e) => {
                            out.push(Step::Underground { tile: tile(last), dir });
                            out.push(Step::Underground { tile: tile(e), dir });
                            self.budget = Some(left - 2);
                            exit_head = true;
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
        self.head_exit = exit_head;
        out
    }

    /// `advance` without the real-belt limit: for ghosts, which use up no belts (`belts_left` is
    /// neither checked nor counted down). The limit is kept for the real belts after it. The
    /// underground budget is kept apart too: a ghost's undergrounds neither use nor set the real one,
    /// and the ghost's `under` budget is dropped after the call.
    pub fn advance_ghosts(
        &mut self,
        cursor: [i64; 2],
        spot: impl Fn([i64; 2]) -> Spot,
        under: Option<Under>,
    ) -> Vec<Step> {
        let kept = self.belts_left.take();
        let budget = self.budget.take();
        let steps = self.advance(cursor, spot, under);
        self.belts_left = kept;
        self.budget = budget;
        steps
    }

    /// Turns the drag to `dir`: the head belt is rebuilt facing it. None (nothing changes) when the
    /// head is an underground exit, which can't turn.
    pub fn turn(&mut self, dir: u8) -> Option<Step> {
        if self.head_exit {
            return None;
        }
        self.dir = dir % 4;
        Some(Step::Belt { tile: self.head, dir: self.dir })
    }

    /// The direction a rotate key turns the drag to: of the two directions across the line, the one
    /// on the cursor's side of it (`cursor` a tile). With the cursor on the line, clockwise for
    /// rotate and anticlockwise for `reverse`. None at an underground exit, which can't turn.
    pub fn turn_towards(&self, cursor: [i64; 2], reverse: bool) -> Option<u8> {
        if self.head_exit {
            return None;
        }
        let right = STEP[((self.dir + 1) % 4) as usize];
        let side = (cursor[0] - self.head[0]) * right[0] + (cursor[1] - self.head[1]) * right[1];
        let clockwise = (self.dir + 1) % 4;
        let anticlockwise = (self.dir + 3) % 4;
        Some(if side > 0 || (side == 0 && !reverse) { clockwise } else { anticlockwise })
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
        assert_eq!(d.turn(2), Some(Step::Belt { tile: [2, 0], dir: 2 }));
        let steps = d.advance([2, 2], |_| Spot::Free, BIG);
        assert_eq!(steps, vec![Step::Belt { tile: [2, 1], dir: 2 }, Step::Belt { tile: [2, 2], dir: 2 }]);
        assert_eq!(d.head(), [2, 2]);
    }

    #[test]
    fn a_rotate_mid_drag_turns_towards_the_cursor() {
        let east = || BeltDrag::start([5, 0], 1);
        // Above the line: north, with either key.
        assert_eq!(east().turn_towards([7, -3], false), Some(0));
        assert_eq!(east().turn_towards([7, -3], true), Some(0));
        // Below the line: south, with either key.
        assert_eq!(east().turn_towards([7, 2], false), Some(2));
        assert_eq!(east().turn_towards([7, 2], true), Some(2));
        // On the line: clockwise for rotate, anticlockwise for reverse.
        assert_eq!(east().turn_towards([9, 0], false), Some(2));
        assert_eq!(east().turn_towards([9, 0], true), Some(0));
        // A second press, after turning north, turns it east again towards the cursor.
        let mut d = east();
        assert_eq!(d.turn(0), Some(Step::Belt { tile: [5, 0], dir: 0 }));
        assert_eq!(d.turn_towards([8, -3], false), Some(1));
    }

    #[test]
    fn a_drag_on_an_exit_does_not_turn_towards_the_cursor() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([3, 0], line(&[2], &[], &[]), BIG);
        assert_eq!(d.head(), [3, 0]);
        assert_eq!(d.turn_towards([3, -3], false), None);
        assert_eq!(d.turn_towards([3, -3], true), None);
    }

    #[test]
    fn turning_towards_the_cursor_then_advancing_follows_the_cursor() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([2, 0], line(&[], &[], &[]), BIG);
        let dir = d.turn_towards([4, -3], false).unwrap();
        assert_eq!(dir, 0);
        assert_eq!(d.turn(dir), Some(Step::Belt { tile: [2, 0], dir: 0 }));
        let steps = d.advance([4, -3], |_| Spot::Free, BIG);
        assert_eq!(
            steps,
            vec![
                Step::Belt { tile: [2, -1], dir: 0 },
                Step::Belt { tile: [2, -2], dir: 0 },
                Step::Belt { tile: [2, -3], dir: 0 },
            ]
        );
    }

    #[test]
    fn the_budget_is_kept_by_the_drag_not_the_inventory() {
        let mut d = BeltDrag::start([0, 0], 1);
        let two = Some(Under { max_distance: 5, have: 2 });
        assert_eq!(d.advance([1, 0], line(&[], &[], &[]), two), vec![belt(1)]);
        // The echo has lowered `have`; the drag still holds its two.
        let none_left = Some(Under { max_distance: 5, have: 0 });
        let steps = d.advance([4, 0], line(&[2], &[], &[]), none_left);
        assert_eq!(steps, vec![under(1), under(3), belt(4)]);
    }

    #[test]
    fn an_entrance_never_goes_on_an_exit() {
        let mut d = BeltDrag::start([0, 0], 1);
        // Obstacles at 2 and 4, free at 3: the exit at 3 is followed at once by an obstacle.
        let steps = d.advance([6, 0], line(&[2, 4], &[], &[]), BIG);
        assert_eq!(steps, vec![belt(1), under(1), under(3), belt(5), belt(6)]);
    }

    #[test]
    fn a_drag_on_an_exit_does_not_turn() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([3, 0], line(&[2], &[], &[]), BIG);
        assert_eq!(d.head(), [3, 0]);
        assert_eq!(d.turn(2), None);
        assert_eq!(d.dir(), 1);
    }

    #[test]
    fn a_drag_stops_when_its_belts_run_out() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.limit_belts(2);
        assert_eq!(d.advance([5, 0], line(&[], &[], &[]), None), vec![belt(1), belt(2)]);
        assert_eq!(d.head(), [2, 0]);
        // The inventory's echo doesn't matter: the drag lays no more.
        assert!(d.advance([6, 0], line(&[], &[], &[]), None).is_empty());
    }

    #[test]
    fn ghosts_use_no_belts_and_leave_the_limit_for_real_ones() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.limit_belts(1);
        // Ghosts lay all three without using up the one belt left.
        assert_eq!(d.advance_ghosts([3, 0], line(&[], &[], &[]), None), vec![belt(1), belt(2), belt(3)]);
        // A real belt after them is still the one the limit allows.
        assert_eq!(d.advance([5, 0], line(&[], &[], &[]), None), vec![belt(4)]);
        assert!(d.advance([6, 0], line(&[], &[], &[]), None).is_empty());
    }

    #[test]
    fn tiles_out_of_reach_are_built_once_the_player_comes_closer() {
        let mut d = BeltDrag::start([0, 0], 1);
        // Out of reach from 3 on: the drag waits at 2.
        assert_eq!(d.advance([5, 0], line(&[], &[3, 4, 5], &[]), None), vec![belt(1), belt(2)]);
        // The player has walked on: the same cursor now reaches them.
        assert_eq!(d.advance([5, 0], line(&[], &[], &[]), None), vec![belt(3), belt(4), belt(5)]);
    }

    #[test]
    fn a_drag_starts_where_it_can_build() {
        assert!(start_due(Verdict::Buildable, false));
        assert!(!start_due(Verdict::Blocked, false));
        assert!(!start_due(Verdict::TooFar, false));
        assert!(start_due(Verdict::TooFar, true));
        assert!(!start_due(Verdict::Blocked, true));
    }

    #[test]
    fn a_drag_that_turns_real_after_ghosts_is_limited_then() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert!(!d.has_belt_limit());
        assert_eq!(d.advance_ghosts([3, 0], line(&[], &[], &[]), None), vec![belt(1), belt(2), belt(3)]);
        assert!(!d.has_belt_limit(), "ghosts don't set the limit");
        d.limit_belts(2);
        assert!(d.has_belt_limit());
        assert_eq!(d.advance([9, 0], line(&[], &[], &[]), None), vec![belt(4), belt(5)]);
        assert_eq!(d.head(), [5, 0]);
    }

    #[test]
    fn a_ghost_underground_does_not_set_the_real_budget() {
        let mut d = BeltDrag::start([0, 0], 1);
        let plenty = Some(Under { max_distance: 5, have: u32::MAX });
        assert_eq!(
            d.advance_ghosts([5, 0], line(&[2, 3], &[], &[]), plenty),
            vec![belt(1), under(1), under(4), belt(5)]
        );
        // The real drag has none to use: it leaves a gap, not a pair.
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([9, 0], line(&[7, 8], &[], &[]), none), vec![belt(6), belt(9)]);
    }

    #[test]
    fn a_real_underground_does_not_limit_the_ghost_budget() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), none), vec![belt(1), belt(4), belt(5)]);
        // The ghost has its own budget: it makes the pair across the next obstacle.
        let plenty = Some(Under { max_distance: 5, have: u32::MAX });
        assert_eq!(d.advance_ghosts([9, 0], line(&[7, 8], &[], &[]), plenty), vec![belt(6), under(6), under(9)]);
    }

    #[test]
    fn the_head_is_not_a_ghost_until_set() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert!(!d.head_ghost());
        d.set_head_ghost(true);
        assert!(d.head_ghost());
        d.set_head_ghost(false);
        assert!(!d.head_ghost());
    }
}
