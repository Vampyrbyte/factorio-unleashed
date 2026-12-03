//! Inserter hands replayed from the bridge's `ie` events: each swing from its pick or drop tick,
//! at the prototype's speeds (see `.claude/briefs/phase1-rest.md`, IE1).

// Used from the scene once the hands are drawn (wave 3).
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::f64::consts::{PI, TAU};

/// The legs an arm keeps (older ones are dropped).
const MAX_LEGS: usize = 4;
/// Events an arm remembers, to skip the bridge's repeats.
const SEEN: usize = 16;
/// Swings within this of half a turn go the leg's own way round (radians).
const HALF_TURN_SLACK: f64 = 0.05;

/// One `ie` record, in tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// 1 picked, 2 dropped, 3 status, 4 sync, 5 gone, 6 placed.
    pub kind: u8,
    pub tick: u64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
    /// The hand's map position, tiles.
    pub hand: [f64; 2],
    pub belt: u64,
}

/// An inserter's fixed geometry and speeds, in map tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmSpec {
    pub base: [f64; 2],
    /// Where the hand picks up and drops, on the map.
    pub pickup: [f64; 2],
    pub drop: [f64; 2],
    /// Turns per tick.
    pub rotation_speed: f64,
    /// Tiles per tick.
    pub extension_speed: f64,
}

/// Where an inserter's hand is at one tick, and what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandLook {
    pub pos: [f64; 2],
    /// (item id, count) while holding something.
    pub held: Option<(u32, u32)>,
    /// How far the hand is lifted off the ground, 0 at rest and 1 half way through a swing: the game
    /// lifts the hand in an arc over each swing (`sin(pi * progress)`), which the screen shows as the
    /// hand being pulled in and stretched out.
    pub lift: f64,
}

/// Where a leg ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Pickup,
    Drop,
    /// Stays where it is (a status that is not working or filling: waiting, or unpowered).
    /// Only lasts until the next working or filling status or sync.
    Stay,
}

/// One swing: from a point at `start`, towards a target, carrying `held`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    start: u64,
    from: [f64; 2],
    to: Target,
    /// +1: the long way goes clockwise on screen; -1: anticlockwise.
    dir: f64,
    held: Option<(u32, u32)>,
}

/// The legs and recent events of one inserter.
#[derive(Default)]
struct Arm {
    legs: Vec<Leg>,
    seen: VecDeque<(u64, u8, i64, i64)>,
    /// Whether the last pick came from a belt.
    from_belt: bool,
}

/// The hands of every inserter the bridge has sent events for.
#[derive(Default)]
pub struct Hands {
    arms: HashMap<u64, Arm>,
}

impl Hands {
    /// Applies one event of an inserter; true when it was new (repeats of an event already applied
    /// are skipped). A pick or drop starts a swing; a status or sync restarts the swing from the
    /// hand's position, with the target the swing was heading for, or, after a stay, the pickup
    /// (empty) or drop (holding).
    pub fn apply(&mut self, unit: u64, e: &Event) -> bool {
        if e.kind == 5 {
            self.arms.remove(&unit);
            return true;
        }
        if !(1..=4).contains(&e.kind) {
            // Placed (6) and unknown kinds don't move a hand.
            return false;
        }
        let arm = self.arms.entry(unit).or_default();
        let key = (e.tick, e.kind, e.a, e.c);
        if arm.seen.contains(&key) {
            return false;
        }
        arm.seen.push_back(key);
        while arm.seen.len() > SEEN {
            arm.seen.pop_front();
        }

        let from = e.hand;
        let held_now = if e.a > 0 { Some((e.b as u32, e.a as u32)) } else { None };
        let leg = match e.kind {
            1 => {
                arm.from_belt = e.belt != 0;
                Leg { start: e.tick, from, to: Target::Drop, dir: 1.0, held: held_now }
            }
            2 => Leg {
                start: e.tick,
                from,
                to: Target::Pickup,
                dir: if arm.from_belt { -1.0 } else { 1.0 },
                held: held_now,
            },
            _ => {
                // The leg in force at the tick: the last one that has started.
                let in_force = arm.legs.iter().rev().find(|l| l.start <= e.tick).copied();
                let to = if e.kind == 3 && e.c != 0 && e.c != 3 {
                    Target::Stay
                } else {
                    match in_force.map(|l| l.to) {
                        // Nothing to carry on from: the hand goes for what it holds, or for more.
                        None | Some(Target::Stay) => {
                            if e.a > 0 {
                                Target::Drop
                            } else {
                                Target::Pickup
                            }
                        }
                        Some(to) => to,
                    }
                };
                Leg { start: e.tick, from, to, dir: in_force.map_or(1.0, |l| l.dir), held: held_now }
            }
        };
        insert_leg(&mut arm.legs, leg);
        true
    }

    /// Drops an inserter's hand (it left the square, or was mined).
    pub fn forget(&mut self, unit: u64) {
        self.arms.remove(&unit);
    }

    /// The hand of inserter `unit` at tick `t`, with the prototype's `spec`. None for an
    /// inserter no event has come for.
    pub fn hand(&self, unit: u64, spec: &ArmSpec, t: f64) -> Option<HandLook> {
        let arm = self.arms.get(&unit)?;
        let (leg, elapsed) = match arm.legs.iter().rev().find(|l| l.start as f64 <= t) {
            Some(leg) => (leg, (t - leg.start as f64).max(0.0)),
            None => (arm.legs.first()?, 0.0),
        };
        let target = match leg.to {
            Target::Pickup => spec.pickup,
            Target::Drop => spec.drop,
            Target::Stay => leg.from,
        };
        let (a0, r0) = polar(leg.from, spec.base);
        let (a1, r1) = polar(target, spec.base);

        let short = wrap_angle(a1 - a0);
        let delta = if short.abs() > PI - HALF_TURN_SLACK { leg.dir * short.abs() } else { short };
        let turn = (spec.rotation_speed * TAU * elapsed).min(delta.abs());
        let a = a0 + delta.signum() * turn;
        let reach = (spec.extension_speed * elapsed).min((r1 - r0).abs());
        let r = r0 + (r1 - r0).signum() * reach;

        // How far round the swing between pickup and drop the hand is, going the leg's way.
        // A stay keeps the lift the hand has where it is (it isn't moving).
        let arc = |from: [f64; 2], to: [f64; 2], s: f64, a: f64| {
            let (af, _) = polar(from, spec.base);
            let (at, _) = polar(to, spec.base);
            let full = ((at - af) * s).rem_euclid(TAU);
            let done = ((a - af) * s).rem_euclid(TAU);
            if full < 1e-6 || done > full { 0.0 } else { (PI * done / full).sin() }
        };
        let lift = match leg.to {
            Target::Pickup => arc(spec.drop, spec.pickup, delta.signum(), a),
            Target::Drop => arc(spec.pickup, spec.drop, delta.signum(), a),
            Target::Stay => {
                // Which way round the hand was swinging is lost; take the arc that holds it.
                let (a0, _) = polar(leg.from, spec.base);
                arc(spec.pickup, spec.drop, 1.0, a0).max(arc(spec.pickup, spec.drop, -1.0, a0))
            }
        };
        Some(HandLook { pos: [spec.base[0] + r * a.cos(), spec.base[1] + r * a.sin()], held: leg.held, lift })
    }

    /// The number of inserters with an arm.
    pub fn len(&self) -> usize {
        self.arms.len()
    }

    /// Whether no inserter has an arm.
    pub fn is_empty(&self) -> bool {
        self.arms.is_empty()
    }
}

/// Puts a leg in start order, replacing one that starts on the same tick, and drops the oldest
/// legs past `MAX_LEGS`.
fn insert_leg(legs: &mut Vec<Leg>, leg: Leg) {
    match legs.binary_search_by_key(&leg.start, |l| l.start) {
        Ok(i) => legs[i] = leg,
        Err(i) => legs.insert(i, leg),
    }
    while legs.len() > MAX_LEGS {
        legs.remove(0);
    }
}

/// A point's angle (y down, so a growing angle turns clockwise on screen) and distance from
/// `base`.
fn polar(p: [f64; 2], base: [f64; 2]) -> (f64, f64) {
    let dx = p[0] - base[0];
    let dy = p[1] - base[1];
    (dy.atan2(dx), dx.hypot(dy))
}

/// Wraps an angle into (-π, π].
fn wrap_angle(a: f64) -> f64 {
    let d = a.rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: ArmSpec = ArmSpec {
        base: [0.0, 0.0],
        pickup: [0.0, -1.0],
        drop: [0.0, 1.2],
        rotation_speed: 0.014,
        extension_speed: 0.035,
    };

    /// Ticks for a quarter turn at the spec's rotation speed.
    fn quarter() -> f64 {
        0.25 / 0.014
    }

    fn event(kind: u8, tick: u64, a: i64, b: i64, c: i64, hand: [f64; 2], belt: u64) -> Event {
        Event { kind, tick, a, b, c, hand, belt }
    }

    fn assert_near(got: [f64; 2], want: [f64; 2]) {
        assert!((got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6, "got {got:?}, want {want:?}");
    }

    #[test]
    fn no_events_means_no_hand() {
        let hands = Hands::default();
        assert!(hands.hand(1, &SPEC, 100.0).is_none());
        assert!(hands.is_empty());
    }

    #[test]
    fn pick_then_drop_from_a_chest_swings_clockwise() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));

        let at_pick = hands.hand(5, &SPEC, 100.0).unwrap();
        assert_near(at_pick.pos, [0.0, -1.0]);
        assert_eq!(at_pick.held, Some((7, 1)));

        assert_near(hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos, [1.2, 0.0]);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);

        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0));
        let dropped = hands.hand(5, &SPEC, 140.0 + quarter()).unwrap();
        assert_near(dropped.pos, [-1.0, 0.0]);
        assert_eq!(dropped.held, None);
    }

    #[test]
    fn drop_back_to_a_belt_pick_swings_the_other_way() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0));
        assert_near(hands.hand(5, &SPEC, 140.0 + quarter()).unwrap().pos, [1.0, 0.0]);
    }

    #[test]
    fn before_the_first_event_the_hand_is_where_it_first_was() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        assert_near(hands.hand(5, &SPEC, 50.0).unwrap().pos, [0.0, -1.0]);
    }

    #[test]
    fn repeated_events_make_one_leg() {
        let mut hands = Hands::default();
        let pick = event(1, 100, 1, 7, 0, [0.0, -1.0], 0);
        hands.apply(5, &pick);
        hands.apply(5, &pick);
        hands.apply(5, &pick);
        assert_eq!(hands.len(), 1);
        assert_eq!(hands.arms[&5].legs.len(), 1);

        // A later drop still works after the repeats.
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0));
        assert_near(hands.hand(5, &SPEC, 140.0 + quarter()).unwrap().pos, [-1.0, 0.0]);
    }

    #[test]
    fn a_waiting_status_holds_the_hand_still() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0));
        hands.apply(5, &event(3, 150, 0, 0, 2, [0.0, 1.2], 0));
        assert_near(hands.hand(5, &SPEC, 300.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn placed_events_do_not_make_an_arm() {
        let mut hands = Hands::default();
        hands.apply(5, &event(6, 100, 0, 0, 0, [0.0, 1.2], 0));
        assert!(hands.is_empty());
    }

    #[test]
    fn gone_removes_the_arm() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(5, 120, 0, 0, 0, [0.0, 0.0], 0));
        assert!(hands.hand(5, &SPEC, 150.0).is_none());
        assert_eq!(hands.len(), 0);
    }

    #[test]
    fn a_stay_ends_at_the_next_working_status_empty_or_holding() {
        // Waiting with nothing, then working with nothing: back to the pickup.
        let mut empty = Hands::default();
        empty.apply(5, &event(3, 100, 0, 0, 2, [0.0, 1.2], 0));
        empty.apply(5, &event(3, 200, 0, 0, 0, [0.0, 1.2], 0));
        assert_near(empty.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);
        let look = empty.hand(5, &SPEC, 200.0 + quarter()).unwrap();
        assert_near(look.pos, [-1.0, 0.0]);
        assert_eq!(look.held, None);

        // Waiting at the pickup, then working while holding: on to the drop.
        let mut holding = Hands::default();
        holding.apply(5, &event(3, 100, 0, 0, 2, [0.0, -1.0], 0));
        holding.apply(5, &event(3, 200, 1, 7, 0, [0.0, -1.0], 0));
        assert_near(holding.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, -1.0]);
        let look = holding.hand(5, &SPEC, 200.0 + quarter()).unwrap();
        assert_near(look.pos, [1.2, 0.0]);
        assert_eq!(look.held, Some((7, 1)));
    }

    #[test]
    fn a_filling_status_keeps_the_swing_going() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(3, 120, 2, 7, 3, [1.0, 0.0], 0));
        assert_near(hands.hand(5, &SPEC, 120.0 + quarter()).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_sync_resets_the_position_and_keeps_the_target() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(4, 120, 1, 7, 0, [1.0, 0.0], 0));
        let look = hands.hand(5, &SPEC, 120.0).unwrap();
        assert_near(look.pos, [1.0, 0.0]);
        assert_eq!(look.held, Some((7, 1)));
        assert_near(hands.hand(5, &SPEC, 120.0 + quarter()).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_long_time_later_the_hand_stays_at_the_target() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        assert_near(hands.hand(5, &SPEC, 1_000_000.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn past_max_legs_the_oldest_is_dropped() {
        let mut hands = Hands::default();
        for tick in [100, 200, 300, 400, 500] {
            hands.apply(5, &event(1, tick, 1, 7, 0, [0.0, -1.0], 0));
        }
        let starts: Vec<u64> = hands.arms[&5].legs.iter().map(|l| l.start).collect();
        assert_eq!(starts, vec![200, 300, 400, 500]);
        // Before the oldest kept leg, the hand is where that leg starts.
        assert_near(hands.hand(5, &SPEC, 50.0).unwrap().pos, [0.0, -1.0]);
    }

    #[test]
    fn a_leg_on_the_same_tick_replaces_the_old_one() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(4, 100, 1, 7, 0, [1.0, 0.0], 0));
        assert_eq!(hands.arms[&5].legs.len(), 1);
        assert_near(hands.hand(5, &SPEC, 100.0).unwrap().pos, [1.0, 0.0]);
    }

    #[test]
    fn an_earlier_event_arriving_late_sits_in_order() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 300, 1, 7, 0, [0.0, -1.0], 0));
        hands.apply(5, &event(2, 100, 0, 7, 0, [0.0, 1.2], 0));
        let starts: Vec<u64> = hands.arms[&5].legs.iter().map(|l| l.start).collect();
        assert_eq!(starts, vec![100, 300]);
        // Between the two, the earlier drop's swing to the pickup is in force.
        let look = hands.hand(5, &SPEC, 150.0).unwrap();
        assert_near(look.pos, [0.0, -1.0]);
        assert_eq!(look.held, None);
        // After the later pick, its swing to the drop wins.
        let look = hands.hand(5, &SPEC, 400.0).unwrap();
        assert_near(look.pos, [0.0, 1.2]);
        assert_eq!(look.held, Some((7, 1)));
    }

    #[test]
    fn the_geometry_follows_the_base() {
        let shifted = ArmSpec { base: [5.0, 5.0], pickup: [5.0, 4.0], drop: [5.0, 6.2], ..SPEC };
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [5.0, 4.0], 0));
        assert_near(hands.hand(5, &shifted, 100.0).unwrap().pos, [5.0, 4.0]);
        assert_near(hands.hand(5, &shifted, 100.0 + quarter()).unwrap().pos, [6.2, 5.0]);
        assert_near(hands.hand(5, &shifted, 200.0).unwrap().pos, [5.0, 6.2]);
    }

    /// The hand's distance from the base on screen, with the lift drawn as an upward offset of
    /// `amplitude` tiles.
    fn screen_distance(look: &HandLook, amplitude: f64) -> f64 {
        look.pos[0].hypot(look.pos[1] - amplitude * look.lift)
    }

    #[test]
    fn the_hand_lifts_in_an_arc_over_a_swing() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        let half = 0.5 / 0.014 / 2.0;
        assert!(hands.hand(5, &SPEC, 100.0).unwrap().lift.abs() < 1e-6);
        assert!((hands.hand(5, &SPEC, 100.0 + half).unwrap().lift - 1.0).abs() < 1e-6);
        assert!(hands.hand(5, &SPEC, 300.0).unwrap().lift.abs() < 1e-6);
    }

    #[test]
    fn the_hand_pulls_in_and_stretches_out_like_the_games() {
        // The game's basic inserter, pickup to drop (one tile out, 1.2 back; 0.6 lift): its hand is 1.0
        // from the base at the start, about 1.55 a third of the way, 1.33 half way, 1.2 at the end.
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        let swing = 0.5 / 0.014;
        for (p, want) in [(0.0, 1.0), (0.29, 1.55), (0.5, 1.33), (1.0, 1.2)] {
            let d = screen_distance(&hands.hand(5, &SPEC, 100.0 + p * swing).unwrap(), 0.6);
            assert!((d - want).abs() < 0.1 * want, "at {p}: {d}, want {want}");
        }
    }

    #[test]
    fn a_stay_mid_swing_keeps_the_lift() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        let tick = 100.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        assert!(before.lift > 0.5);
        // The status stops the hand where it is.
        hands.apply(5, &event(3, tick as u64, 1, 7, 1, before.pos, 0));
        let after = hands.hand(5, &SPEC, tick as u64 as f64 + 5.0).unwrap();
        let at = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert_near(after.pos, at.pos);
        assert!((after.lift - at.lift).abs() < 0.01 && (at.lift - before.lift).abs() < 0.05);
    }

    #[test]
    fn a_leg_starting_mid_swing_keeps_the_lift_without_a_jump() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0));
        let tick = 100.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        // A sync restarts the swing from the hand's position, towards the same target.
        hands.apply(5, &event(4, tick as u64, 1, 7, 0, before.pos, 0));
        let after = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert!((after.lift - before.lift).abs() < 0.05, "{} then {}", before.lift, after.lift);
    }

    #[test]
    fn a_reversed_swing_lifts_without_a_jump_at_its_start() {
        let mut hands = Hands::default();
        // Picked from a belt: the drop swings back the other way (dir -1).
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0));
        let start = hands.hand(5, &SPEC, 140.0).unwrap();
        assert!(start.lift.abs() < 1e-6);
        let mid = hands.hand(5, &SPEC, 140.0 + 0.5 / 0.014 / 2.0).unwrap();
        assert!((mid.lift - 1.0).abs() < 1e-6);
        let tick = 140.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        hands.apply(5, &event(4, tick as u64, 0, 7, 0, before.pos, 0));
        let after = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert!((after.lift - before.lift).abs() < 0.05, "{} then {}", before.lift, after.lift);
    }
}
