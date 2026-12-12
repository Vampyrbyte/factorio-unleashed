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
    Belt {
        tile: [i64; 2],
        dir: u8,
    },
    Underground {
        tile: [i64; 2],
        dir: u8,
    },
    /// An underground of the pair round an obstacle, built as a ghost because the inventory has fewer
    /// than 2 (the game's rule); a real belt on its tile is taken back.
    GhostUnderground {
        tile: [i64; 2],
        dir: u8,
    },
    /// Moves the drag's exit from `from` on to `tile`, past an obstacle on the same line. The old exit
    /// is taken back and the new one built in its place.
    MoveExit {
        from: [i64; 2],
        tile: [i64; 2],
        dir: u8,
    },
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
/// going on as ghosts. `entrance` is the entrance of the pair the head exit was made with: the exit
/// moves on past an obstacle within that entrance's reach (see `Step::MoveExit`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeltDrag {
    head: [i64; 2],
    dir: u8,
    budget: Option<u32>,
    head_exit: bool,
    belts_left: Option<u32>,
    /// Whether the head belt was built as a ghost (the bridge's state of it, as the drag last built it).
    head_ghost: bool,
    entrance: Option<[i64; 2]>,
    /// The far end of the line behind the start, where a backwards drag goes on from.
    tail: [i64; 2],
    /// Whether the tail is an underground entrance (an exit can't go on one).
    tail_entrance: bool,
    /// The head exit is a ghost of a ghost pair (`Step::GhostUnderground`): it is not moved on.
    head_exit_ghost: bool,
}

impl BeltDrag {
    /// A drag whose head belt is on `tile`, facing `dir`. Its head is not a ghost (see `set_head_ghost`).
    pub fn start(tile: [i64; 2], dir: u8) -> Self {
        Self {
            head: tile,
            dir: dir % 4,
            budget: None,
            head_exit: false,
            belts_left: None,
            head_ghost: false,
            entrance: None,
            tail: tile,
            tail_entrance: false,
            head_exit_ghost: false,
        }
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
    /// within `under`'s reach and enough are left. With fewer than 2 left the pair is ghosts instead
    /// (`Step::GhostUnderground`), as the game places it, and the real belt on its entrance tile goes
    /// back to the inventory (once per pair, unless that belt is a ghost). Otherwise it is skipped and
    /// a gap is left.
    pub fn advance(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step> {
        let step = STEP[self.dir as usize];
        let k = (cursor[0] - self.head[0]) * step[0] + (cursor[1] - self.head[1]) * step[1];
        let mut out = Vec::new();
        if k <= 0 {
            return self.advance_back(cursor, spot, under);
        }
        if self.budget.is_none() {
            self.budget = under.map(|u| u.have);
        }
        let mut exit_head = self.head_exit;
        let mut ghost_exit = self.head_exit_ghost;
        let mut entrance = self.entrance;
        let head0 = self.head;
        let dir = self.dir;
        let tile = |j: i64| [head0[0] + j * step[0], head0[1] + j * step[1]];
        let mut last = 0;
        let mut j = 1;
        while j <= k {
            match spot(tile(j)) {
                Spot::Same => {
                    exit_head = false;
                    ghost_exit = false;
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
                    ghost_exit = false;
                    entrance = None;
                    last = j;
                    j += 1;
                }
                Spot::TooFar => break,
                Spot::Blocked => {
                    // An exit this drag made moves on past the obstacle to the first free tile within
                    // its entrance's reach, as the game does. The entrance is `ent_j` tiles along the line.
                    let ent_j = entrance
                        .filter(|_| exit_head && !ghost_exit)
                        .map(|ent| (ent[0] - head0[0]) * step[0] + (ent[1] - head0[1]) * step[1]);
                    let moved = ent_j.zip(under).and_then(|(ent_j, u)| {
                        (j + 1..=ent_j + u.max_distance as i64).find(|&e| spot(tile(e)) == Spot::Free)
                    });
                    if let Some(e) = moved {
                        if e > k {
                            break;
                        }
                        // An exit laid in this same call isn't built yet: it goes straight to `e`, so
                        // nothing is built and taken back at once. An earlier one is moved.
                        match out.last_mut() {
                            Some(Step::Underground { tile: t, .. } | Step::MoveExit { tile: t, .. })
                                if *t == tile(last) =>
                            {
                                *t = tile(e);
                            }
                            _ => out.push(Step::MoveExit { from: tile(last), tile: tile(e), dir }),
                        }
                        last = e;
                        j = e + 1;
                        continue;
                    }
                    let left = self.budget.unwrap_or(0);
                    let reach = under.filter(|_| left >= 2 && !exit_head).map(|u| u.max_distance as i64);
                    let exit = reach.and_then(|r| (j + 1..=last + r).find(|&e| spot(tile(e)) == Spot::Free));
                    // The game's rule: with fewer than 2 undergrounds the pair is still placed, both ends as
                    // ghosts. The exit may be out of reach, as a ghost's is.
                    if exit.is_none()
                        && !exit_head
                        && left < 2
                        && let Some(u) = under
                    {
                        let r = u.max_distance as i64;
                        match (j + 1..=last + r).find(|&e| matches!(spot(tile(e)), Spot::Free | Spot::TooFar)) {
                            Some(e) if e > k => break,
                            Some(e) => {
                                // The entrance tile's real belt goes back to the inventory: a belt laid in this
                                // call is not built, and one from an earlier call or a Same belt is taken back
                                // by the bridge (`tb`). A ghost head belt has no real belt to take back.
                                let popped = matches!(out.last(), Some(Step::Belt { tile: t, .. }) if *t == tile(last));
                                if popped {
                                    out.pop();
                                }
                                if (popped || !(last == 0 && self.head_ghost))
                                    && let Some(n) = self.belts_left
                                {
                                    self.belts_left = Some(n + 1);
                                }
                                out.push(Step::GhostUnderground { tile: tile(last), dir });
                                out.push(Step::GhostUnderground { tile: tile(e), dir });
                                if last == 0 && self.tail == head0 {
                                    self.tail_entrance = true;
                                }
                                exit_head = true;
                                ghost_exit = true;
                                entrance = Some(tile(last));
                                last = e;
                                j = e + 1;
                                continue;
                            }
                            None => {} // The existing `match` below skips to the next free tile.
                        }
                    }
                    match exit {
                        Some(e) if e > k => break,
                        Some(e) => {
                            out.push(Step::Underground { tile: tile(last), dir });
                            out.push(Step::Underground { tile: tile(e), dir });
                            if last == 0 && self.tail == head0 {
                                self.tail_entrance = true;
                            }
                            self.budget = Some(left - 2);
                            exit_head = true;
                            ghost_exit = false;
                            entrance = Some(tile(last));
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
        self.head_exit_ghost = ghost_exit;
        self.entrance = entrance;
        out
    }

    /// The builds for a cursor behind the start: the mirror of `advance` from the tail, along the
    /// opposite step. The belts still face the drag's own direction; an obstacle is crossed with the
    /// far (upstream) underground as the entrance and the one by the tail as the exit.
    fn advance_back(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step> {
        let back = STEP[((self.dir + 2) % 4) as usize];
        let kb = (cursor[0] - self.tail[0]) * back[0] + (cursor[1] - self.tail[1]) * back[1];
        let mut out = Vec::new();
        if kb <= 0 {
            return out;
        }
        if self.budget.is_none() {
            self.budget = under.map(|u| u.have);
        }
        let tail0 = self.tail;
        let dir = self.dir;
        let tile = |j: i64| [tail0[0] + j * back[0], tail0[1] + j * back[1]];
        let mut tail_entrance = self.tail_entrance;
        let mut last = 0;
        let mut j = 1;
        while j <= kb {
            match spot(tile(j)) {
                Spot::Same => {
                    tail_entrance = false;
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
                    tail_entrance = false;
                    last = j;
                    j += 1;
                }
                Spot::TooFar => break,
                Spot::Blocked => {
                    let left = self.budget.unwrap_or(0);
                    let reach = under.filter(|_| left >= 2 && !tail_entrance).map(|u| u.max_distance as i64);
                    let far = reach.and_then(|r| (j + 1..=last + r).find(|&e| spot(tile(e)) == Spot::Free));
                    match far {
                        Some(e) if e > kb => break,
                        Some(e) => {
                            out.push(Step::Underground { tile: tile(e), dir });
                            out.push(Step::Underground { tile: tile(last), dir });
                            self.budget = Some(left - 2);
                            tail_entrance = true;
                            last = e;
                            j = e + 1;
                        }
                        None => match (j + 1..=kb).find(|&e| spot(tile(e)) == Spot::Free) {
                            Some(e) => j = e,
                            None => break,
                        },
                    }
                }
            }
        }
        self.tail = tile(last);
        self.tail_entrance = tail_entrance;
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
        self.tail = self.head;
        self.tail_entrance = false;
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

    fn gunder(x: i64) -> Step {
        Step::GhostUnderground { tile: [x, 0], dir: 1 }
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
    fn on_the_start_nothing_is_built_and_behind_it_builds_backwards() {
        let mut d = BeltDrag::start([4, 0], 1);
        assert!(d.advance([4, 0], line(&[], &[], &[]), BIG).is_empty());
        assert_eq!(d.advance([2, 0], line(&[], &[], &[]), BIG), vec![belt(3), belt(2)]);
        assert_eq!(d.head(), [4, 0]);
    }

    #[test]
    fn a_backwards_drag_lays_belts_facing_the_drags_way() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([-3, 0], line(&[], &[], &[]), BIG), vec![belt(-1), belt(-2), belt(-3)]);
    }

    #[test]
    fn a_backwards_drag_crosses_an_obstacle_entrance_first() {
        let mut d = BeltDrag::start([0, 0], 1);
        let steps = d.advance([-4, 0], line(&[-2], &[], &[]), BIG);
        assert_eq!(steps, vec![belt(-1), under(-3), under(-1), belt(-4)]);
    }

    #[test]
    fn a_turn_moves_the_tail_to_the_head() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([3, 0], line(&[], &[], &[]), BIG);
        assert!(d.turn(2).is_some());
        let south = |y: i64| Step::Belt { tile: [3, y], dir: 2 };
        let steps = d.advance([3, -2], |_| Spot::Free, BIG);
        assert_eq!(steps, vec![south(-1), south(-2)]);
    }

    #[test]
    fn a_start_tile_made_an_entrance_gets_no_backward_exit() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[1], &[], &[]), BIG), vec![under(0), under(2), belt(3)]);
        let back = d.advance([-3, 0], line(&[-1], &[], &[]), BIG);
        assert!(!back.contains(&under(0)));
    }

    #[test]
    fn head_and_tail_are_kept_apart() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([2, 0], line(&[], &[], &[]), BIG), vec![belt(1), belt(2)]);
        assert_eq!(d.advance([-1, 0], line(&[], &[], &[]), BIG), vec![belt(-1)]);
        assert_eq!(d.advance([3, 0], line(&[], &[], &[]), BIG), vec![belt(3)]);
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
    fn too_few_undergrounds_make_a_ghost_pair() {
        let mut d = BeltDrag::start([0, 0], 1);
        let one = Some(Under { max_distance: 5, have: 1 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), one), vec![gunder(1), gunder(4), belt(5)]);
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
        // Obstacles at 2 and 4, free at 3: the exit at 3 is followed at once by an obstacle. With the
        // cursor already past it, the exit goes straight to 5 (the first free tile in reach), not an
        // entrance, and is built once.
        let steps = d.advance([6, 0], line(&[2, 4], &[], &[]), BIG);
        assert_eq!(steps, vec![belt(1), under(1), under(5), belt(6)]);
    }

    /// A move of the exit from x `from` to x `to` on the line y = 0 going east.
    fn moved(from: i64, to: i64) -> Step {
        Step::MoveExit { from: [from, 0], tile: [to, 0], dir: 1 }
    }

    #[test]
    fn an_exit_in_a_one_tile_gap_is_moved_on_past_the_obstacle() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[2, 4], &[], &[]), BIG), vec![belt(1), under(1), under(3)]);
        assert_eq!(d.advance([6, 0], line(&[2, 4], &[], &[]), BIG), vec![moved(3, 5), belt(6)]);
        assert_eq!(d.head(), [6, 0]);
    }

    #[test]
    fn a_moved_exit_waits_until_the_cursor_is_past_it() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[2, 4], &[], &[]), BIG), vec![belt(1), under(1), under(3)]);
        // The free tile 6 is past the cursor at 4: the exit stays at 3 until the cursor reaches it.
        assert!(d.advance([4, 0], line(&[2, 4, 5], &[], &[]), BIG).is_empty());
        assert_eq!(d.head(), [3, 0]);
        assert_eq!(d.advance([6, 0], line(&[2, 4, 5], &[], &[]), BIG), vec![moved(3, 6)]);
    }

    #[test]
    fn an_exit_moves_to_the_last_free_tile_within_the_entrance_reach() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[2, 4], &[], &[]), BIG), vec![belt(1), under(1), under(3)]);
        // Tile 5 is blocked, so the exit goes to 6 (entrance 1 + reach 5).
        assert_eq!(d.advance([6, 0], line(&[2, 4, 5], &[], &[]), BIG), vec![moved(3, 6)]);
    }

    #[test]
    fn an_exit_with_nothing_free_in_reach_leaves_a_gap() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance([3, 0], line(&[2, 4], &[], &[]), BIG), vec![belt(1), under(1), under(3)]);
        // Tiles 5 and 6 are blocked too: no move, the gap as before (belts from the next free tile).
        assert_eq!(d.advance([8, 0], line(&[2, 4, 5, 6], &[], &[]), BIG), vec![belt(7), belt(8)]);
    }

    #[test]
    fn a_moved_exit_needs_no_underground_from_the_budget() {
        let mut d = BeltDrag::start([0, 0], 1);
        let two = Some(Under { max_distance: 5, have: 2 });
        assert_eq!(d.advance([3, 0], line(&[2, 4], &[], &[]), two), vec![belt(1), under(1), under(3)]);
        // The pair used both; the move takes the old one back and lays one: still allowed.
        assert_eq!(d.advance([6, 0], line(&[2, 4, 5], &[], &[]), two), vec![moved(3, 6)]);
    }

    #[test]
    fn a_ghost_exit_is_moved_on_too() {
        let mut d = BeltDrag::start([0, 0], 1);
        assert_eq!(d.advance_ghosts([3, 0], line(&[2, 4], &[], &[]), BIG), vec![belt(1), under(1), under(3)]);
        assert_eq!(d.advance_ghosts([6, 0], line(&[2, 4], &[], &[]), BIG), vec![moved(3, 5), belt(6)]);
    }

    #[test]
    fn an_exit_moves_twice_while_the_entrance_reaches() {
        let mut d = BeltDrag::start([0, 0], 1);
        let far = Some(Under { max_distance: 8, have: 10 });
        assert_eq!(d.advance([3, 0], line(&[2, 4, 6], &[], &[]), far), vec![belt(1), under(1), under(3)]);
        assert_eq!(d.advance([5, 0], line(&[2, 4, 6], &[], &[]), far), vec![moved(3, 5)]);
        // The second move starts from the moved exit, and the reach is still the entrance's (1 + 8).
        assert_eq!(d.advance([7, 0], line(&[2, 4, 6], &[], &[]), far), vec![moved(5, 7)]);
        assert_eq!(d.head(), [7, 0]);
    }

    #[test]
    fn a_belt_after_a_move_ends_the_pair() {
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([3, 0], line(&[2, 4], &[], &[]), BIG);
        d.advance([6, 0], line(&[2, 4], &[], &[]), BIG);
        // The head is a belt now: the drag turns, and an obstacle after it gets a new pair, not a move.
        assert_eq!(d.turn(2), Some(Step::Belt { tile: [6, 0], dir: 2 }));
        let mut d = BeltDrag::start([0, 0], 1);
        d.advance([3, 0], line(&[2, 4], &[], &[]), BIG);
        d.advance([6, 0], line(&[2, 4], &[], &[]), BIG);
        assert_eq!(d.advance([9, 0], line(&[2, 4, 7], &[], &[]), BIG), vec![under(6), under(8), belt(9)]);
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
        // The real drag has none to use: the pair is ghosts, and the belt on the entrance tile is not built.
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([9, 0], line(&[7, 8], &[], &[]), none), vec![gunder(6), gunder(9)]);
    }

    #[test]
    fn a_real_underground_does_not_limit_the_ghost_budget() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), none), vec![gunder(1), gunder(4), belt(5)]);
        // The ghost has its own budget: it makes the pair across the next obstacle.
        let plenty = Some(Under { max_distance: 5, have: u32::MAX });
        assert_eq!(d.advance_ghosts([9, 0], line(&[7, 8], &[], &[]), plenty), vec![belt(6), under(6), under(9)]);
    }

    #[test]
    fn a_real_drag_with_one_underground_makes_a_ghost_pair() {
        let mut d = BeltDrag::start([0, 0], 1);
        let one = Some(Under { max_distance: 5, have: 1 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), one), vec![gunder(1), gunder(4), belt(5)]);
        // The budget stays at 1, so the next obstacle gets a ghost pair too; belt(6) is taken back.
        assert_eq!(d.advance([9, 0], line(&[2, 3, 7, 8], &[], &[]), one), vec![gunder(6), gunder(9)]);
    }

    #[test]
    fn a_ghost_pair_takes_the_head_belt_built_earlier() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([1, 0], line(&[2, 3], &[], &[]), none), vec![belt(1)]);
        assert_eq!(d.advance([4, 0], line(&[2, 3], &[], &[]), none), vec![gunder(1), gunder(4)]);
    }

    #[test]
    fn a_ghost_pair_waits_for_the_cursor_to_reach_its_exit() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        // The exit at 4 is past the cursor: the drag stops before the pair and the belt at 1 stays.
        assert_eq!(d.advance([3, 0], line(&[2, 3], &[], &[]), none), vec![belt(1)]);
        assert_eq!(d.head(), [1, 0]);
    }

    #[test]
    fn a_ghost_exit_may_be_out_of_reach() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[4], &[]), none), vec![gunder(1), gunder(4), belt(5)]);
    }

    #[test]
    fn a_ghost_pair_gives_back_the_head_belt_built_earlier() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        d.limit_belts(2);
        assert_eq!(d.advance([1, 0], line(&[2, 3], &[], &[]), none), vec![belt(1)]);
        // The head belt at 1 goes back to the inventory: two belts are left again.
        assert_eq!(d.advance([4, 0], line(&[2, 3], &[], &[]), none), vec![gunder(1), gunder(4)]);
        assert_eq!(d.advance([6, 0], line(&[2, 3], &[], &[]), none), vec![belt(5), belt(6)]);
        assert!(d.advance([7, 0], line(&[2, 3], &[], &[]), none).is_empty());
    }

    #[test]
    fn a_ghost_pair_gives_its_entrance_belt_back() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        d.limit_belts(2);
        assert_eq!(d.advance([5, 0], line(&[2, 3], &[], &[]), none), vec![gunder(1), gunder(4), belt(5)]);
        // Two belts: belt(1) was given back, so belt(5) and belt(6) use them and none is left for 7.
        assert_eq!(d.advance([7, 0], line(&[2, 3], &[], &[]), none), vec![belt(6)]);
    }

    #[test]
    fn a_ghost_exit_is_not_moved_on() {
        let mut d = BeltDrag::start([0, 0], 1);
        let none = Some(Under { max_distance: 5, have: 0 });
        assert_eq!(d.advance([4, 0], line(&[2, 3, 5], &[], &[]), none), vec![gunder(1), gunder(4)]);
        // The obstacle at 5 is skipped: no move of the ghost exit, and no second pair from it.
        assert_eq!(d.advance([7, 0], line(&[2, 3, 5], &[], &[]), none), vec![belt(6), belt(7)]);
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
