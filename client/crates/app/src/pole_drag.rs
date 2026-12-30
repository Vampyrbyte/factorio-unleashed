//! Power poles dragged with the build key held: each pole goes at the farthest buildable spot the
//! cursor has passed within wire reach of the last pole, so a line of poles is spaced by the wires'
//! reach (not one on every tile). The caller sends the builds; this only says where they go.

/// Slack on the reach comparison, so a spot exactly one reach away still counts as within it.
const EPS: f64 = 1e-9;

/// A drag of power poles: where the last one went, how far a wire reaches, and the farthest
/// buildable spot the cursor has passed within reach of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PoleDrag {
    last: [f64; 2],
    reach: f64,
    candidate: Option<[f64; 2]>,
    /// The pole entity being dragged: a drag of another entity starts afresh.
    entity: String,
    /// The pole's quality (None: normal): a drag of another quality starts afresh too.
    quality: Option<String>,
    /// Whether the poles are ghosts: a change of it drops the candidate, which was for the other kind.
    ghost: bool,
}

impl PoleDrag {
    /// A drag of poles called `entity` in `quality` (None: normal; a ghost or not) whose first pole is at `at`
    /// (tiles), with wires that reach `reach` tiles.
    pub fn start(at: [f64; 2], reach: f64, entity: &str, quality: Option<&str>, ghost: bool) -> Self {
        Self {
            last: at,
            reach,
            candidate: None,
            entity: entity.to_string(),
            quality: quality.map(str::to_string),
            ghost,
        }
    }

    /// The pole entity this drag is for.
    pub fn entity(&self) -> &str {
        &self.entity
    }

    /// The quality of the poles this drag is for (None: normal).
    pub fn quality(&self) -> Option<&str> {
        self.quality.as_deref()
    }

    /// Whether the drag's poles are ghosts now. A change drops the candidate spot, which was
    /// recorded for the other kind.
    pub fn set_ghost(&mut self, ghost: bool) {
        if ghost != self.ghost {
            self.ghost = ghost;
            self.candidate = None;
        }
    }

    /// The preview is now at `pos` (snapped, tiles); `can_build`: it could be built there. Returns
    /// the spot of the next pole when one is due: the cursor has left wire reach of the last pole, and
    /// a buildable spot within reach was passed (that spot; it becomes the last pole).
    pub fn step(&mut self, pos: [f64; 2], can_build: bool) -> Option<[f64; 2]> {
        if dist(self.last, pos) <= self.reach + EPS {
            if can_build && pos != self.last {
                self.candidate = Some(pos);
            }
            return None;
        }
        let spot = self.candidate.take()?;
        self.last = spot;
        if dist(self.last, pos) <= self.reach + EPS && can_build && pos != self.last {
            self.candidate = Some(pos);
        }
        Some(spot)
    }
}

/// The distance between two points (tiles).
fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drag of real poles called `pole-a`, started at [0.5, 0.5] with a reach of 7.5.
    fn start_drag() -> PoleDrag {
        PoleDrag::start([0.5, 0.5], 7.5, "pole-a", None, false)
    }

    /// Steps the drag along `xs` (y 0.5) with every spot buildable or not as `buildable` says, and
    /// returns what each step gave.
    fn run(drag: &mut PoleDrag, xs: &[(f64, bool)]) -> Vec<Option<[f64; 2]>> {
        xs.iter().map(|&(x, ok)| drag.step([x, 0.5], ok)).collect()
    }

    #[test]
    fn a_drag_keeps_the_entity_it_started_with() {
        let drag = PoleDrag::start([0.5, 0.5], 7.5, "pole-a", None, true);
        assert_eq!(drag.entity(), "pole-a");
        assert_ne!(drag.entity(), "pole-b", "another entity is a new drag");
    }

    #[test]
    fn a_drag_keeps_the_quality_it_started_with() {
        let drag = PoleDrag::start([0.5, 0.5], 7.5, "pole-a", Some("rare"), false);
        assert_eq!(drag.quality(), Some("rare"));
        assert_ne!(drag.quality(), start_drag().quality(), "a normal pole is another drag");
        assert_eq!(start_drag().quality(), None, "normal when none is given");
    }

    #[test]
    fn a_change_of_ghost_drops_the_candidate() {
        let mut drag = PoleDrag::start([0.5, 0.5], 7.5, "pole-a", None, true);
        assert_eq!(drag.step([5.5, 0.5], true), None, "a ghost spot within reach");
        drag.set_ghost(false);
        assert_eq!(drag.step([8.5, 0.5], true), None, "the ghost candidate was dropped");
    }

    #[test]
    fn the_same_ghost_flag_keeps_the_candidate() {
        let mut drag = PoleDrag::start([0.5, 0.5], 7.5, "pole-a", None, true);
        assert_eq!(drag.step([5.5, 0.5], true), None);
        drag.set_ghost(true);
        assert_eq!(drag.step([8.5, 0.5], true), Some([5.5, 0.5]));
    }

    #[test]
    fn a_pole_goes_at_the_farthest_spot_in_reach() {
        let mut drag = start_drag();
        let xs: Vec<(f64, bool)> = (1..=7).map(|i| (i as f64 + 0.5, true)).collect();
        assert!(run(&mut drag, &xs).iter().all(|s| s.is_none()), "within reach: no pole yet");
        assert_eq!(drag.step([8.5, 0.5], true), Some([7.5, 0.5]), "out of reach: the spot at 7.5");
        let xs: Vec<(f64, bool)> = (9..=14).map(|i| (i as f64 + 0.5, true)).collect();
        assert!(run(&mut drag, &xs).iter().all(|s| s.is_none()), "within reach of 7.5");
        assert_eq!(drag.step([15.5, 0.5], true), Some([14.5, 0.5]), "the next pole at 14.5");
    }

    #[test]
    fn an_unbuildable_farthest_spot_falls_back_to_the_one_before() {
        let mut drag = start_drag();
        let xs = [(1.5, true), (2.5, true), (3.5, true), (4.5, true), (5.5, true), (6.5, false), (7.5, false)];
        assert!(run(&mut drag, &xs).iter().all(|s| s.is_none()));
        assert_eq!(drag.step([8.5, 0.5], true), Some([5.5, 0.5]), "6.5 and 7.5 can't be built");
    }

    #[test]
    fn nothing_buildable_in_reach_gives_no_pole() {
        let mut drag = start_drag();
        assert_eq!(drag.step([8.5, 0.5], false), None, "nothing built in reach");
        assert_eq!(drag.step([9.0, 0.5], true), None, "out of reach of the last pole, no candidate");
    }

    #[test]
    fn a_diagonal_uses_the_straight_line_distance() {
        let mut drag = start_drag();
        assert_eq!(drag.step([5.5, 5.5], true), None, "7.07 tiles: within reach");
        assert_eq!(drag.step([6.5, 6.5], true), Some([5.5, 5.5]), "8.49 tiles: out of reach");
    }

    #[test]
    fn a_spot_exactly_one_reach_away_is_in_reach() {
        let mut drag = start_drag();
        assert_eq!(drag.step([8.0, 0.5], true), None, "exactly 7.5 tiles away");
        assert_eq!(drag.step([8.5, 0.5], true), Some([8.0, 0.5]));
    }
}
