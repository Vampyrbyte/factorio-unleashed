//! Held input turned into the commands the bridge wants: walk, mine and pick up, each sent when it
//! changes and repeated while held (the bridge drops one 0.5 s after the last).

use std::time::{Duration, Instant};

use unleashed_protocol::{Command, Target};

/// How often held input is repeated to the bridge (it drops a walk 0.5 s after the last).
pub const REPEAT: Duration = Duration::from_millis(150);

/// The 16-way direction of the held movement keys (None: none, or they cancel out).
pub fn walk_dir(up: bool, down: bool, left: bool, right: bool) -> Option<u8> {
    let dx = right as i32 - left as i32;
    let dy = down as i32 - up as i32;
    match (dx, dy) {
        (0, -1) => Some(0),
        (1, -1) => Some(2),
        (1, 0) => Some(4),
        (1, 1) => Some(6),
        (0, 1) => Some(8),
        (-1, 1) => Some(10),
        (-1, 0) => Some(12),
        (-1, -1) => Some(14),
        _ => None,
    }
}

/// Held input, and what was last sent for it.
#[derive(Default)]
pub struct Controls {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub mine: bool,
    pub pick: bool,
    /// The map view: the movement keys pan the camera, the character stands.
    pub map: bool,
    sent_walk: Option<(Option<u8>, Instant)>,
    sent_mine: Option<(Option<Target>, Instant)>,
    sent_pick: Option<Instant>,
}

impl Controls {
    /// The walk to ask for now: the held direction, None in the map view.
    pub fn walk(&self) -> Option<u8> {
        if self.map { None } else { walk_dir(self.up, self.down, self.left, self.right) }
    }

    /// Lets go of every held control (the window lost focus). What was sent is kept, so the next
    /// `due` sends the stops.
    pub fn release_all(&mut self) {
        self.up = false;
        self.down = false;
        self.left = false;
        self.right = false;
        self.mine = false;
        self.pick = false;
    }

    /// The commands due at `now` given the walk, the hovered target and the cursor's offset from the
    /// character, updating what was sent.
    pub fn due(&mut self, now: Instant, target: Option<Target>, offset: [f64; 2]) -> Vec<Command> {
        self.due_walk(now, self.walk(), target, offset)
    }

    /// `due` with the walk given: the app holds the character still while it mines.
    pub fn due_walk(&mut self, now: Instant, w: Option<u8>, target: Option<Target>, offset: [f64; 2]) -> Vec<Command> {
        let mut out = Vec::new();
        let repeat = |t: Instant| now.saturating_duration_since(t) >= REPEAT;

        match self.sent_walk {
            Some((last, t)) if last == w => {
                if w.is_some() && repeat(t) {
                    out.push(Command::Walk { dir: w });
                    self.sent_walk = Some((w, now));
                }
            }
            None if w.is_none() => {}
            _ => {
                out.push(Command::Walk { dir: w });
                self.sent_walk = Some((w, now));
            }
        }

        if self.mine {
            let due = match self.sent_mine {
                Some((last, t)) => last != target || repeat(t),
                None => true,
            };
            if due {
                out.push(Command::Mine { target, offset });
                self.sent_mine = Some((target, now));
            }
        } else if self.sent_mine.take().is_some() {
            out.push(Command::MineStop);
        }

        if self.pick {
            if self.sent_pick.is_none_or(repeat) {
                out.push(Command::Pickup);
                self.sent_pick = Some(now);
            }
        } else if self.sent_pick.take().is_some() {
            out.push(Command::PickupStop);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    fn tgt(unit: u64) -> Target {
        Target { unit, proto: 1, x: 0, y: 0 }
    }

    #[test]
    fn directions() {
        assert_eq!(walk_dir(true, false, false, false), Some(0));
        assert_eq!(walk_dir(true, false, false, true), Some(2));
        assert_eq!(walk_dir(false, true, true, false), Some(10));
        assert_eq!(walk_dir(true, true, false, false), None);
        assert_eq!(walk_dir(false, false, true, false), Some(12));
    }

    #[test]
    fn walk_is_sent_on_change_and_repeated() {
        let t0 = Instant::now();
        let mut c = Controls { up: true, ..Default::default() };
        let walk = |d| vec![Command::Walk { dir: d }];
        let got = |v: Vec<Command>| format!("{v:?}");
        assert_eq!(got(c.due(t0, None, [0.0; 2])), got(walk(Some(0))));
        assert!(c.due(ms(t0, 100), None, [0.0; 2]).is_empty());
        assert_eq!(got(c.due(ms(t0, 160), None, [0.0; 2])), got(walk(Some(0))));
        c.up = false;
        assert_eq!(got(c.due(ms(t0, 200), None, [0.0; 2])), got(walk(None)));
        assert!(c.due(ms(t0, 400), None, [0.0; 2]).is_empty());
    }

    #[test]
    fn map_view_stands_still() {
        let t0 = Instant::now();
        let mut c = Controls { up: true, ..Default::default() };
        assert_eq!(c.due(t0, None, [0.0; 2]).len(), 1);
        c.map = true;
        assert_eq!(c.walk(), None);
        let v = c.due(ms(t0, 10), None, [0.0; 2]);
        assert!(matches!(v[..], [Command::Walk { dir: None }]));
        assert!(c.due(ms(t0, 500), None, [0.0; 2]).is_empty());
    }

    #[test]
    fn mine_follows_the_target_and_stops() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, ..Default::default() };
        let v = c.due(t0, Some(tgt(1)), [1.0, 2.0]);
        assert!(matches!(&v[..], [Command::Mine { target: Some(t), .. }] if t.unit == 1));
        assert!(c.due(ms(t0, 20), Some(tgt(1)), [1.0, 2.0]).is_empty());
        let v = c.due(ms(t0, 50), Some(tgt(2)), [1.0, 2.0]);
        assert!(matches!(&v[..], [Command::Mine { target: Some(t), .. }] if t.unit == 2));
        c.mine = false;
        let v = c.due(ms(t0, 60), None, [0.0; 2]);
        assert!(matches!(v[..], [Command::MineStop]));
        assert!(c.due(ms(t0, 70), None, [0.0; 2]).is_empty());
    }

    #[test]
    fn pick_repeats_and_stops() {
        let t0 = Instant::now();
        let mut c = Controls { pick: true, ..Default::default() };
        assert!(matches!(c.due(t0, None, [0.0; 2])[..], [Command::Pickup]));
        assert!(c.due(ms(t0, 100), None, [0.0; 2]).is_empty());
        assert!(matches!(c.due(ms(t0, 150), None, [0.0; 2])[..], [Command::Pickup]));
        c.pick = false;
        assert!(matches!(c.due(ms(t0, 160), None, [0.0; 2])[..], [Command::PickupStop]));
        assert!(c.due(ms(t0, 200), None, [0.0; 2]).is_empty());
    }
}
