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
/// Swings within this of half a turn go round the leg's own side (radians): the short way is the
/// game's, but a half turn has none.
const HALF_TURN_SLACK: f64 = 0.05;
/// A probe whose hand has turned less than this from its leg's start (radians) says nothing of the way round.
const PROBE_MIN_TURN: f64 = 0.02;
/// How long a late event's glide lasts, in ticks: the difference fades out over this.
const BLEND_TICKS: f64 = 4.0;
/// A change of the drawn hand bigger than this (tiles) is a real jump (placed, teleported) and snaps.
const BLEND_MAX: f64 = 3.0;

/// One `ie` record, in tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// 1 picked, 2 dropped, 3 status, 4 sync, 5 gone, 6 placed, 7 set off, 8 creep (a collecting
    /// hand that stays out after a pick creeps along its belt: `a`, `b` the velocity in 1/65536 tile
    /// per tick, `c` 1 with its pick, 2 a correction from `hand` at `tick`).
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
    /// The side of the line from the pickup to the drop that a half turn passes (`side_of`): the
    /// game's hand swings back the way it came, and one taking from a chest sweeps the other side
    /// each cycle (measured with `held_stack_position`; the bridge's `ie` probes say so too).
    side: f64,
    /// Which way round the swing turns, as a probe saw the game's hand turn: +1 the angle grows
    /// (clockwise on screen), -1 it shrinks, 0 not seen (the leg turns as `side` says).
    turn: f64,
    held: Option<(u32, u32)>,
    /// The event kind that made the leg.
    kind: u8,
    /// The tick a set-off's swing ends (its start for other legs): statuses' stays that start before
    /// it are dropped (`insert_leg`).
    busy_until: u64,
    /// A pick's rest that creeps along the belt: the hand's velocity (tiles per tick) from `from` at
    /// `start` (the bridge's kind 8). [0, 0]: no creep, the rest goes back to the pickup.
    creep: [f64; 2],
}

/// The legs and recent events of one inserter.
#[derive(Default)]
struct Arm {
    legs: Vec<Leg>,
    seen: VecDeque<(u64, u8, i64, i64)>,
    /// The side the last swing passed, or would have at a half turn (0: none yet).
    side: f64,
    /// Whether the last pick came off a belt (a set-off carries no belt, so its side needs this).
    pick_belt: bool,
    /// A glide: the offset to add to the hand, and the animation tick it was made at. The offset
    /// fades to nothing over `BLEND_TICKS` from that tick.
    blend: Option<([f64; 2], f64)>,
}

/// The hands of every inserter the bridge has sent events for.
#[derive(Default)]
pub struct Hands {
    arms: HashMap<u64, Arm>,
    /// Set by the first set-off (kind 7): a bridge that sends them swings a hand only on a set-off,
    /// and until one is seen the picks and drops swing as before.
    set_offs: bool,
}

impl Hands {
    /// Applies one event of an inserter; true when it was new (repeats of an event already applied
    /// are skipped). A pick or drop starts a swing; a status or sync restarts the swing from the
    /// hand's position, with the target the swing was heading for, or, after a stay, the pickup
    /// (empty) or drop (holding). Once a set-off has been seen, a pick or drop only leaves the hand
    /// where it is, and a set-off (kind 7) starts the swing; a status or sync while the hand rests
    /// keeps it resting. `spec`, the inserter's geometry when the client has it, places
    /// the side a swing passes: a pick off the line to the drop (a hand that chased an item along a
    /// belt) turns the short way, and a mid-swing probe (a sync with `belt` 1) says the side the
    /// hand is on.
    pub fn apply(&mut self, unit: u64, e: &Event, spec: Option<&ArmSpec>) -> bool {
        if e.kind == 5 {
            self.arms.remove(&unit);
            return true;
        }
        // A set-off says which way the hand goes only with 1 (to the drop) or 2 (to the pickup).
        if !matches!(e.kind, 1..=4 | 7 | 8)
            || (e.kind == 7 && !matches!(e.c, 1 | 2))
            || (e.kind == 8 && !matches!(e.c, 1 | 2))
        {
            // Placed (6), a kind 8 with no c and unknown kinds don't move a hand.
            return false;
        }
        let set_offs = self.set_offs || e.kind == 7;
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
        // The leg in force at the tick: the last one that has started.
        let in_force = arm.legs.iter().rev().find(|l| l.start <= e.tick).copied();
        // The side a swing with no geometry to place it keeps: the one in force, else the last one's.
        let carried_side = in_force.map_or(if arm.side == 0.0 { -1.0 } else { arm.side }, |l| l.side);
        if e.kind == 1 {
            arm.pick_belt = e.belt != 0;
        }
        if e.kind == 8 {
            let creep = [e.a as f64 / 65536.0, e.b as f64 / 65536.0];
            if e.c == 1 {
                // With its pick (same tick): the pick's rest creeps.
                if let Some(leg) =
                    arm.legs.iter_mut().find(|l| l.start == e.tick && l.kind == 1 && l.to == Target::Stay)
                {
                    leg.creep = creep;
                    return true;
                }
                return false;
            }
            // A correction: a pick's rest from where the hand is at the tick, creeping or (0, 0) going back.
            // Only while the hand rests after a pick; a swing or other rest in force ignores it.
            let Some(rest) = in_force.filter(|l| l.kind == 1 && l.to == Target::Stay) else {
                return false;
            };
            let leg = Leg { start: e.tick, from, creep, busy_until: e.tick, ..rest };
            insert_leg(&mut arm.legs, leg);
            return true;
        }
        let leg = match e.kind {
            // With set-offs a pick or drop only fills or empties the hand: it stays until the set-off.
            1 | 2 if set_offs => Leg {
                start: e.tick,
                from,
                to: Target::Stay,
                side: carried_side,
                turn: 0.0,
                held: held_now,
                kind: e.kind,
                busy_until: e.tick,
                creep: [0.0, 0.0],
            },
            1 => {
                // A half turn from a chest sweeps the other side from the last cycle's; from a belt the
                // same side. A pick off the line turns the short way, which passes its own side.
                let side = match spec.and_then(|s| off_line_side(s, from, s.drop)) {
                    Some(side) => side,
                    None if arm.side == 0.0 => -1.0,
                    None if e.belt != 0 => arm.side,
                    None => -arm.side,
                };
                arm.side = side;
                Leg {
                    start: e.tick,
                    from,
                    to: Target::Drop,
                    side,
                    turn: 0.0,
                    held: held_now,
                    kind: 1,
                    busy_until: e.tick,
                    creep: [0.0, 0.0],
                }
            }
            // The hand swings back the way it came (seen in the game, from belts and chests alike).
            2 => {
                let side = match spec.and_then(|s| off_line_side(s, from, s.pickup)) {
                    Some(side) => side,
                    None if arm.side == 0.0 => -1.0,
                    None => arm.side,
                };
                arm.side = side;
                Leg {
                    start: e.tick,
                    from,
                    to: Target::Pickup,
                    side,
                    turn: 0.0,
                    held: held_now,
                    kind: 2,
                    busy_until: e.tick,
                    creep: [0.0, 0.0],
                }
            }
            // A set-off swings the hand from where it is: to the drop (1, the side a pick from a chest
            // or belt would have passed) or to the pickup (2, the side a drop would have).
            7 => {
                self.set_offs = true;
                let (to, side) = if e.c == 1 {
                    let side = match spec.and_then(|s| off_line_side(s, from, s.drop)) {
                        Some(side) => side,
                        None if arm.side == 0.0 => -1.0,
                        None if arm.pick_belt => arm.side,
                        None => -arm.side,
                    };
                    (Target::Drop, side)
                } else {
                    let side = match spec.and_then(|s| off_line_side(s, from, s.pickup)) {
                        Some(side) => side,
                        None if arm.side == 0.0 => -1.0,
                        None => arm.side,
                    };
                    (Target::Pickup, side)
                };
                arm.side = side;
                let busy_until = spec.map_or(e.tick, |s| {
                    let target = if to == Target::Drop { s.drop } else { s.pickup };
                    e.tick.saturating_add(swing_ticks(s, from, target))
                });
                Leg { start: e.tick, from, to, side, turn: 0.0, held: held_now, kind: 7, busy_until, creep: [0.0, 0.0] }
            }
            // A probe mid-swing: the side the hand is on. The swing in force keeps its start (its pick
            // or drop tick is exact; the probe's position has the hand's lift in it), turned to that side.
            4 if e.belt == 1 && matches!(in_force.map(|l| l.to), Some(Target::Pickup | Target::Drop)) => {
                let Some(spec) = spec else { return true };
                let mut leg = in_force.expect("matched above");
                let (a0, _) = polar(leg.from, spec.base);
                let (ap, _) = polar(from, spec.base);
                let seen = wrap_angle(ap - a0);
                if seen.abs() < PROBE_MIN_TURN {
                    return true;
                }
                leg.turn = seen.signum();
                // The side the swing passes: the middle of the turn taken that way.
                let target = if leg.to == Target::Pickup { spec.pickup } else { spec.drop };
                let (a1, _) = polar(target, spec.base);
                let mid = a0 + turned_delta(wrap_angle(a1 - a0), leg.turn) / 2.0;
                let side = side_of(spec, [spec.base[0] + mid.cos(), spec.base[1] + mid.sin()]);
                if side != 0.0 {
                    arm.side = side;
                    leg.side = side;
                }
                // A set-off's hold lasts as long as its swing takes the long way, not the short one.
                if leg.kind == 7 {
                    let ticks = turned_swing_ticks(spec, leg.from, target, leg.turn);
                    if ticks > 0 {
                        leg.busy_until = leg.start.saturating_add(ticks);
                    }
                }
                leg
            }
            _ => {
                // With set-offs a resting hand doesn't set off by itself: a status or sync (not a mid-swing
                // probe) keeps it where it is, also when no leg is in force yet. A stack or bulk hand first
                // seen partway through its stack is sent as a sync, its set-off comes later, back-dated.
                let rests = set_offs
                    && matches!(e.kind, 3 | 4)
                    && !(e.kind == 4 && e.belt == 1)
                    && in_force.is_none_or(|l| l.to == Target::Stay);
                let to = if rests || (e.kind == 3 && e.c != 0 && e.c != 3) {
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
                // A swing that sets off from off the line (a filling hand that chased items along a
                // belt, a sync mid-way) turns the short way, and its way back passes the same side.
                let target = match to {
                    Target::Pickup => spec.map(|s| s.pickup),
                    Target::Drop => spec.map(|s| s.drop),
                    Target::Stay => None,
                };
                let side = match spec.zip(target).and_then(|(s, t)| off_line_side(s, from, t)) {
                    Some(side) => {
                        arm.side = side;
                        side
                    }
                    None => carried_side,
                };
                Leg {
                    start: e.tick,
                    from,
                    to,
                    side,
                    turn: 0.0,
                    held: held_now,
                    kind: e.kind,
                    busy_until: e.tick,
                    creep: [0.0, 0.0],
                }
            }
        };
        insert_leg(&mut arm.legs, leg);
        true
    }

    /// `apply`, then, when the hand drawn at animation tick `now` moved by more than 0.01 and at most
    /// `BLEND_MAX` tiles, keeps the difference as a glide that fades out over `BLEND_TICKS`, so a
    /// late event shows as a short slide rather than a jump. A bigger change snaps. Without a spec
    /// or a clock this is `apply`.
    pub fn apply_at(&mut self, unit: u64, e: &Event, spec: Option<&ArmSpec>, now: Option<f64>) -> bool {
        let (Some(s), Some(now)) = (spec, now) else {
            return self.apply(unit, e, spec);
        };
        // The hand as drawn now, glide included, against where the event puts it with no glide.
        let before = self.hand(unit, s, now);
        let old = self.arms.get(&unit).and_then(|a| a.blend);
        if let Some(arm) = self.arms.get_mut(&unit) {
            arm.blend = None;
        }
        let new = self.apply(unit, e, Some(s));
        let after = self.hand(unit, s, now);
        let blend = match (before, after) {
            (Some(b), Some(a)) if new => {
                let d = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]];
                let len = d[0].hypot(d[1]);
                (len > 0.01 && len <= BLEND_MAX).then_some((d, now))
            }
            _ => None,
        };
        // A new event replaces the old glide (its offset is relative to the old hand); an event that
        // did nothing leaves it running.
        if let Some(arm) = self.arms.get_mut(&unit) {
            arm.blend = if new { blend } else { old };
        }
        new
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
        let creeps = leg.to == Target::Stay && leg.kind == 1 && leg.creep != [0.0, 0.0];
        let from = if creeps { rest_point(leg, spec, elapsed) } else { leg.from };
        let target = match leg.to {
            Target::Pickup => spec.pickup,
            Target::Drop => spec.drop,
            // A creeping rest is where the creep has taken it.
            Target::Stay if creeps => from,
            // A hand resting after a pick goes back to the pickup, as the game's does (in 2-3 ticks), and
            // waits there for the next pick or the set-off.
            Target::Stay if leg.kind == 1 => spec.pickup,
            Target::Stay => from,
        };
        let (a0, r0) = polar(from, spec.base);
        let (a1, r1) = polar(target, spec.base);

        let short = wrap_angle(a1 - a0);
        let delta = if leg.turn != 0.0 {
            turned_delta(short, leg.turn)
        } else if short.abs() > PI - HALF_TURN_SLACK {
            // A half turn: the way round whose middle is on the leg's side.
            let mid = |s: f64| {
                let a = a0 + s * short.abs() / 2.0;
                [spec.base[0] + a.cos(), spec.base[1] + a.sin()]
            };
            let s = if side_of(spec, mid(1.0)) == leg.side { 1.0 } else { -1.0 };
            s * short.abs()
        } else {
            short
        };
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
            // Which way round the hand was swinging is lost; take the arc that holds it.
            Target::Stay => arc(spec.pickup, spec.drop, 1.0, a).max(arc(spec.pickup, spec.drop, -1.0, a)),
        };
        let mut pos = [spec.base[0] + r * a.cos(), spec.base[1] + r * a.sin()];
        if let Some((d, t0)) = arm.blend
            && t0 <= t
            && t < t0 + BLEND_TICKS
        {
            let k = 1.0 - (t - t0) / BLEND_TICKS;
            pos = [pos[0] + d[0] * k, pos[1] + d[1] * k];
        }
        Some(HandLook { pos, held: leg.held, lift })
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
///
/// A set-off's swing holds the hand: a status's or sync's stay that starts inside it is dropped, and
/// one that was already in the legs is taken out (the events of a set-off can arrive late, its tick
/// in the past). A set-off also keeps its start against a pick or drop of the same tick.
fn insert_leg(legs: &mut Vec<Leg>, leg: Leg) {
    let in_a_swing = |l: &Leg| l.kind == 7 && l.start < leg.start && leg.start < l.busy_until;
    let is_stay_of_status = |l: &Leg| matches!(l.kind, 3 | 4) && l.to == Target::Stay;
    if is_stay_of_status(&leg) && legs.iter().any(in_a_swing) {
        return;
    }
    if leg.kind == 7 {
        legs.retain(|l| !(is_stay_of_status(l) && l.start > leg.start && l.start < leg.busy_until));
    }
    match legs.binary_search_by_key(&leg.start, |l| l.start) {
        Ok(i) if legs[i].kind == 7 && leg.kind != 7 => {}
        Ok(i) => legs[i] = leg,
        Err(i) => legs.insert(i, leg),
    }
    while legs.len() > MAX_LEGS {
        legs.remove(0);
    }
}

/// Where a creeping rest has the hand `elapsed` ticks after its start: from `leg.from` at `leg.creep`,
/// each axis held inside the pickup tile, widened to take in `from` (a hand already past an edge isn't
/// pulled back).
fn rest_point(leg: &Leg, spec: &ArmSpec, elapsed: f64) -> [f64; 2] {
    let axis = |i: usize| {
        let p = leg.from[i] + leg.creep[i] * elapsed;
        let lo = spec.pickup[i].floor();
        p.clamp(lo.min(leg.from[i]), (lo + 1.0).max(leg.from[i]))
    };
    [axis(0), axis(1)]
}

/// Which side of the line from the pickup through the drop point `p` is: +1, -1, or 0 on it.
fn side_of(spec: &ArmSpec, p: [f64; 2]) -> f64 {
    let (px, py) = (spec.pickup[0], spec.pickup[1]);
    let cross = (spec.drop[0] - px) * (p[1] - py) - (spec.drop[1] - py) * (p[0] - px);
    if cross.abs() < 1e-9 { 0.0 } else { cross.signum() }
}

/// The side a swing from `from` to `to` passes when it is not a half turn (it then turns the short
/// way); None for a half turn.
fn off_line_side(spec: &ArmSpec, from: [f64; 2], to: [f64; 2]) -> Option<f64> {
    let (a0, _) = polar(from, spec.base);
    let (a1, _) = polar(to, spec.base);
    let short = wrap_angle(a1 - a0);
    if short.abs() > PI - HALF_TURN_SLACK {
        return None;
    }
    let a = a0 + short / 2.0;
    let side = side_of(spec, [spec.base[0] + a.cos(), spec.base[1] + a.sin()]);
    (side != 0.0).then_some(side)
}

/// The turn from `a0` to its target given as `short` (wrapped, (-π, π]), going the way `turn` says
/// (+1 / -1): `short` itself when `turn` is 0 or already goes that way.
fn turned_delta(short: f64, turn: f64) -> f64 {
    if turn == 0.0 || short * turn >= 0.0 { short } else { short + turn * TAU }
}

/// Ticks for a hand to swing from `from` to `to` at the prototype's speeds: as long as its turn or
/// its reach takes, whichever is longer. A half turn counts the same either way round. Zero when
/// the time isn't finite and positive (a speed of 0 or missing), so the window is empty.
fn swing_ticks(spec: &ArmSpec, from: [f64; 2], to: [f64; 2]) -> u64 {
    let (a0, r0) = polar(from, spec.base);
    let (a1, r1) = polar(to, spec.base);
    let turn = wrap_angle(a1 - a0).abs() / (spec.rotation_speed * TAU);
    let reach = (r1 - r0).abs() / spec.extension_speed;
    let ticks = turn.max(reach);
    if ticks.is_finite() && ticks > 0.0 { ticks.ceil() as u64 } else { 0 }
}

/// Ticks for a hand to swing from `from` to `to` going the way `turn` says (`turned_delta`), at the
/// prototype's speeds, as `swing_ticks` counts them. Zero when the time isn't finite and positive.
fn turned_swing_ticks(spec: &ArmSpec, from: [f64; 2], to: [f64; 2], turn: f64) -> u64 {
    let (a0, r0) = polar(from, spec.base);
    let (a1, r1) = polar(to, spec.base);
    let turn_ticks = turned_delta(wrap_angle(a1 - a0), turn).abs() / (spec.rotation_speed * TAU);
    let reach = (r1 - r0).abs() / spec.extension_speed;
    let ticks = turn_ticks.max(reach);
    if ticks.is_finite() && ticks > 0.0 { ticks.ceil() as u64 } else { 0 }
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
    fn pick_then_drop_from_a_chest_swings_back_the_way_it_came() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));

        let at_pick = hands.hand(5, &SPEC, 100.0).unwrap();
        assert_near(at_pick.pos, [0.0, -1.0]);
        assert_eq!(at_pick.held, Some((7, 1)));

        assert_near(hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos, [1.2, 0.0]);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);

        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        let dropped = hands.hand(5, &SPEC, 140.0 + quarter()).unwrap();
        assert_near(dropped.pos, [1.0, 0.0]);
        assert_eq!(dropped.held, None);
    }

    /// Where the hand is a quarter turn into the swing that starts at `tick`.
    fn quarter_in(hands: &Hands, tick: u64) -> [f64; 2] {
        hands.hand(5, &SPEC, tick as f64 + quarter()).unwrap().pos
    }

    #[test]
    fn a_hand_taking_from_a_chest_sweeps_the_other_side_each_cycle() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 100), [1.2, 0.0]);
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 140), [1.0, 0.0]);
        hands.apply(5, &event(1, 180, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 180), [-1.2, 0.0]);
        hands.apply(5, &event(2, 220, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 220), [-1.0, 0.0]);
    }

    #[test]
    fn a_hand_taking_from_a_belt_sweeps_the_same_side_at_a_half_turn() {
        let mut hands = Hands::default();
        for (tick, kind) in [(100, 1), (140, 2), (180, 1)] {
            let at = if kind == 1 { [0.0, -1.0] } else { [0.0, 1.2] };
            hands.apply(5, &event(kind, tick, 2 - kind as i64, 7, 0, at, 33), Some(&SPEC));
        }
        assert_near(quarter_in(&hands, 180), [1.2, 0.0]);
    }

    #[test]
    fn a_pick_off_the_line_turns_the_short_way() {
        let mut hands = Hands::default();
        // The hand chased an item west of the pickup point: it swings round the west side.
        let at = [-0.2, -1.0];
        hands.apply(5, &event(1, 100, 1, 7, 0, at, 33), Some(&SPEC));
        let (a0, r0) = polar(at, SPEC.base);
        let look = hands.hand(5, &SPEC, 105.0).unwrap();
        assert!(look.pos[0] < at[0], "{look:?} (from angle {a0}, reach {r0})");
        // And back the same way.
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 140), [-1.0, 0.0]);
    }

    #[test]
    fn a_filling_hand_that_sets_off_off_the_line_comes_back_the_same_side() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33), Some(&SPEC));
        // It chased more items west along the belt, then set off from there.
        hands.apply(5, &event(3, 110, 2, 7, 0, [-0.3, -1.05], 33), Some(&SPEC));
        hands.apply(5, &event(2, 150, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 150), [-1.0, 0.0]);
    }

    #[test]
    fn a_probe_turns_the_swing_to_its_side_from_its_start() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 100), [1.2, 0.0]);
        // Mid-swing the game's hand is on the west side, lifted (its y is off).
        hands.apply(5, &event(4, 110, 1, 7, 0, [-1.1, -0.4], 1), Some(&SPEC));
        assert_eq!(hands.arms[&5].legs.len(), 1);
        assert_near(quarter_in(&hands, 100), [-1.2, 0.0]);
        // The next cycle from the chest sweeps the other side from that.
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 140), [-1.0, 0.0]);
        hands.apply(5, &event(1, 180, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(quarter_in(&hands, 180), [1.2, 0.0]);
    }

    #[test]
    fn a_probe_turns_the_swing_the_long_way_round() {
        let mut hands = Hands::default();
        // A pick off the line to the drop: the short way, via the east.
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.45, -1.2], 107), Some(&SPEC));
        assert!(hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos[0] > 0.0);
        // Two ticks in, the game's hand is 0.176 rad round towards the west: the swing goes that way.
        hands.apply(5, &event(4, 102, 1, 7, 0, [0.234, -1.258], 1), Some(&SPEC));
        assert!(hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos[0] < 0.0);
        assert_eq!(hands.arms[&5].legs.len(), 1);
        assert_eq!(hands.arms[&5].legs[0].turn, -1.0);
        assert_eq!(hands.arms[&5].side, 1.0);
    }

    #[test]
    fn a_probe_that_has_not_turned_changes_nothing() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.45, -1.2], 107), Some(&SPEC));
        let before = hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos;
        hands.apply(5, &event(4, 101, 1, 7, 0, [0.45, -1.2], 1), Some(&SPEC));
        assert_eq!(hands.arms[&5].legs[0].turn, 0.0);
        assert_near(hands.hand(5, &SPEC, 100.0 + quarter()).unwrap().pos, before);
    }

    #[test]
    fn a_probe_that_turns_a_set_off_the_long_way_lengthens_its_swing() {
        let mut hands = Hands::default();
        // A set-off to the drop from off the line: its hold is the short way's length.
        hands.apply(5, &event(7, 100, 1, 7, 1, [0.45, -1.2], 0), Some(&SPEC));
        let before = hands.arms[&5].legs[0].busy_until;
        assert_eq!(before, 132);
        // Two ticks in, the hand is 0.176 rad round towards the west: the swing takes the long way.
        hands.apply(5, &event(4, 102, 1, 7, 0, [0.234, -1.258], 1), Some(&SPEC));
        let after = hands.arms[&5].legs[0].busy_until;
        assert_eq!(after, 100 + 40);
        assert!(after > before);
    }

    #[test]
    fn turned_delta_goes_the_way_the_turn_says() {
        let close = |got: f64, want: f64| assert!((got - want).abs() < 1e-9, "got {got}, want {want}");
        close(turned_delta(2.8, -1.0), 2.8 - TAU);
        close(turned_delta(-2.8, 1.0), -2.8 + TAU);
        close(turned_delta(2.8, 1.0), 2.8);
        close(turned_delta(1.0, 0.0), 1.0);
    }

    #[test]
    fn drop_back_to_a_belt_pick_swings_the_other_way() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33), Some(&SPEC));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 140.0 + quarter()).unwrap().pos, [1.0, 0.0]);
    }

    #[test]
    fn before_the_first_event_the_hand_is_where_it_first_was() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 50.0).unwrap().pos, [0.0, -1.0]);
    }

    #[test]
    fn repeated_events_make_one_leg() {
        let mut hands = Hands::default();
        let pick = event(1, 100, 1, 7, 0, [0.0, -1.0], 0);
        hands.apply(5, &pick, Some(&SPEC));
        hands.apply(5, &pick, Some(&SPEC));
        hands.apply(5, &pick, Some(&SPEC));
        assert_eq!(hands.len(), 1);
        assert_eq!(hands.arms[&5].legs.len(), 1);

        // A later drop still works after the repeats.
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 140.0 + quarter()).unwrap().pos, [1.0, 0.0]);
    }

    #[test]
    fn a_waiting_status_holds_the_hand_still() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        hands.apply(5, &event(3, 150, 0, 0, 2, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 300.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn placed_events_do_not_make_an_arm() {
        let mut hands = Hands::default();
        hands.apply(5, &event(6, 100, 0, 0, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert!(hands.is_empty());
    }

    #[test]
    fn gone_removes_the_arm() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(5, 120, 0, 0, 0, [0.0, 0.0], 0), Some(&SPEC));
        assert!(hands.hand(5, &SPEC, 150.0).is_none());
        assert_eq!(hands.len(), 0);
    }

    #[test]
    fn a_stay_ends_at_the_next_working_status_empty_or_holding() {
        // Waiting with nothing, then working with nothing: back to the pickup.
        let mut empty = Hands::default();
        empty.apply(5, &event(3, 100, 0, 0, 2, [0.0, 1.2], 0), Some(&SPEC));
        empty.apply(5, &event(3, 200, 0, 0, 0, [0.0, 1.2], 0), Some(&SPEC));
        assert_near(empty.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);
        // (No pick or probe yet says the side: the first guess, the east side here.)
        let look = empty.hand(5, &SPEC, 200.0 + quarter()).unwrap();
        assert_near(look.pos, [1.0, 0.0]);
        assert_eq!(look.held, None);

        // Waiting at the pickup, then working while holding: on to the drop.
        let mut holding = Hands::default();
        holding.apply(5, &event(3, 100, 0, 0, 2, [0.0, -1.0], 0), Some(&SPEC));
        holding.apply(5, &event(3, 200, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(holding.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, -1.0]);
        let look = holding.hand(5, &SPEC, 200.0 + quarter()).unwrap();
        assert_near(look.pos, [1.2, 0.0]);
        assert_eq!(look.held, Some((7, 1)));
    }

    #[test]
    fn a_filling_status_keeps_the_swing_going() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(3, 120, 2, 7, 3, [1.0, 0.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 120.0 + quarter()).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_sync_resets_the_position_and_keeps_the_target() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(4, 120, 1, 7, 0, [1.0, 0.0], 0), Some(&SPEC));
        let look = hands.hand(5, &SPEC, 120.0).unwrap();
        assert_near(look.pos, [1.0, 0.0]);
        assert_eq!(look.held, Some((7, 1)));
        assert_near(hands.hand(5, &SPEC, 120.0 + quarter()).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_long_time_later_the_hand_stays_at_the_target() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 1_000_000.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn past_max_legs_the_oldest_is_dropped() {
        let mut hands = Hands::default();
        for tick in [100, 200, 300, 400, 500] {
            hands.apply(5, &event(1, tick, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        }
        let starts: Vec<u64> = hands.arms[&5].legs.iter().map(|l| l.start).collect();
        assert_eq!(starts, vec![200, 300, 400, 500]);
        // Before the oldest kept leg, the hand is where that leg starts.
        assert_near(hands.hand(5, &SPEC, 50.0).unwrap().pos, [0.0, -1.0]);
    }

    #[test]
    fn a_leg_on_the_same_tick_replaces_the_old_one() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(4, 100, 1, 7, 0, [1.0, 0.0], 0), Some(&SPEC));
        assert_eq!(hands.arms[&5].legs.len(), 1);
        assert_near(hands.hand(5, &SPEC, 100.0).unwrap().pos, [1.0, 0.0]);
    }

    #[test]
    fn an_earlier_event_arriving_late_sits_in_order() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 300, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(2, 100, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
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
        hands.apply(5, &event(1, 100, 1, 7, 0, [5.0, 4.0], 0), Some(&SPEC));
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
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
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
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        let swing = 0.5 / 0.014;
        for (p, want) in [(0.0, 1.0), (0.29, 1.55), (0.5, 1.33), (1.0, 1.2)] {
            let d = screen_distance(&hands.hand(5, &SPEC, 100.0 + p * swing).unwrap(), 0.6);
            assert!((d - want).abs() < 0.1 * want, "at {p}: {d}, want {want}");
        }
    }

    #[test]
    fn a_stay_mid_swing_keeps_the_lift() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        let tick = 100.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        assert!(before.lift > 0.5);
        // The status stops the hand where it is.
        hands.apply(5, &event(3, tick as u64, 1, 7, 1, before.pos, 0), Some(&SPEC));
        let after = hands.hand(5, &SPEC, tick as u64 as f64 + 5.0).unwrap();
        let at = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert_near(after.pos, at.pos);
        assert!((after.lift - at.lift).abs() < 0.01 && (at.lift - before.lift).abs() < 0.05);
    }

    #[test]
    fn a_leg_starting_mid_swing_keeps_the_lift_without_a_jump() {
        let mut hands = Hands::default();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        let tick = 100.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        // A sync restarts the swing from the hand's position, towards the same target.
        hands.apply(5, &event(4, tick as u64, 1, 7, 0, before.pos, 0), Some(&SPEC));
        let after = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert!((after.lift - before.lift).abs() < 0.05, "{} then {}", before.lift, after.lift);
    }

    #[test]
    fn a_reversed_swing_lifts_without_a_jump_at_its_start() {
        let mut hands = Hands::default();
        // Picked from a belt: the drop swings back the other way (dir -1).
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33), Some(&SPEC));
        hands.apply(5, &event(2, 140, 0, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        let start = hands.hand(5, &SPEC, 140.0).unwrap();
        assert!(start.lift.abs() < 1e-6);
        let mid = hands.hand(5, &SPEC, 140.0 + 0.5 / 0.014 / 2.0).unwrap();
        assert!((mid.lift - 1.0).abs() < 1e-6);
        let tick = 140.0 + 0.5 / 0.014 * 0.3;
        let before = hands.hand(5, &SPEC, tick).unwrap();
        hands.apply(5, &event(4, tick as u64, 0, 7, 0, before.pos, 0), Some(&SPEC));
        let after = hands.hand(5, &SPEC, tick as u64 as f64).unwrap();
        assert!((after.lift - before.lift).abs() < 0.05, "{} then {}", before.lift, after.lift);
    }

    /// Hands whose bridge sends set-offs: one set-off, long before the tests' events, has been seen (a
    /// swing from the drop back to the pickup).
    fn with_set_offs() -> Hands {
        let mut hands = Hands::default();
        hands.apply(5, &event(7, 10, 0, 7, 2, [0.0, 1.2], 0), Some(&SPEC));
        assert!(hands.set_offs);
        hands
    }

    #[test]
    fn a_set_off_with_no_direction_is_ignored() {
        let mut hands = Hands::default();
        assert!(!hands.apply(5, &event(7, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC)));
        assert!(!hands.set_offs);
        assert!(hands.is_empty());
    }

    #[test]
    fn with_set_offs_a_pick_waits_for_the_set_off() {
        let mut hands = with_set_offs();
        for (tick, count) in [(100, 1), (102, 2), (104, 3)] {
            hands.apply(5, &event(1, tick, count, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        }
        hands.apply(5, &event(7, 104, 3, 7, 1, [0.0, -1.0], 0), Some(&SPEC));

        let waiting = hands.hand(5, &SPEC, 103.0).unwrap();
        assert_near(waiting.pos, [0.0, -1.0]);
        assert_eq!(waiting.held, Some((7, 2)));
        // The swing starts at the set-off: a quarter turn in, the hand is off the pickup.
        assert!(hands.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0].abs() > 1.0);
        let dropped = hands.hand(5, &SPEC, 200.0).unwrap();
        assert_near(dropped.pos, [0.0, 1.2]);
        assert_eq!(dropped.held, Some((7, 3)));
    }

    #[test]
    fn a_set_off_applied_before_a_pick_of_the_same_tick_still_swings() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(1, 104, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        // The pick's stay didn't take the set-off's place: the warm-up's swing and the set-off's are left.
        assert_eq!(hands.arms[&5].legs.len(), 2);
        assert!(hands.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0].abs() > 1.0);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_set_off_from_a_belt_pick_swings_the_side_a_belt_pick_would() {
        let mut hands = with_set_offs();
        // The warm-up left the side at -1 (east); a chest pick would flip it to west, a belt pick keeps it.
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 33), Some(&SPEC));
        hands.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert!(hands.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0] > 1.0);

        // A chest pick flips the side: the same set-off swings west.
        let mut chest = with_set_offs();
        chest.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        chest.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert!(chest.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0] < -1.0);
    }

    #[test]
    fn with_set_offs_drops_hold_the_hand_until_the_set_off() {
        let mut hands = with_set_offs();
        for (tick, count) in [(200, 3), (201, 2), (202, 1), (203, 0)] {
            hands.apply(5, &event(2, tick, count, 7, 0, [0.0, 1.2], 0), Some(&SPEC));
        }
        hands.apply(5, &event(7, 203, 0, 7, 2, [0.0, 1.2], 0), Some(&SPEC));

        let waiting = hands.hand(5, &SPEC, 202.0).unwrap();
        assert_near(waiting.pos, [0.0, 1.2]);
        assert_eq!(waiting.held, Some((7, 1)));
        // A quarter turn into the swing back to the pickup, on the east side (the warm-up's side, -1).
        assert_near(hands.hand(5, &SPEC, 203.0 + quarter()).unwrap().pos, [1.0, 0.0]);
        let back = hands.hand(5, &SPEC, 300.0).unwrap();
        assert_near(back.pos, [0.0, -1.0]);
        assert_eq!(back.held, None);
    }

    #[test]
    fn a_status_before_a_late_set_off_does_not_hold_the_hand() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        // A working status from a tick after the set-off arrives first: while the hand rests it would stay.
        hands.apply(5, &event(3, 106, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        // The warm-up's swing, the pick's stay and the set-off's swing: the status's stay is gone.
        assert_eq!(hands.arms[&5].legs.len(), 3);
        assert!(hands.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0].abs() > 1.0);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_waiting_status_after_a_set_off_in_its_swing_is_dropped() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        // Waiting for items (code 1): a stay, inside the swing, so it is not kept.
        hands.apply(5, &event(3, 106, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert_eq!(hands.arms[&5].legs.len(), 2);
    }

    #[test]
    fn with_set_offs_a_resting_hand_stays_on_a_status_or_sync() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(3, 150, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(4, 160, 1, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        let look = hands.hand(5, &SPEC, 300.0).unwrap();
        assert_near(look.pos, [0.0, -1.0]);
        assert_eq!(look.held, Some((7, 1)));
    }

    #[test]
    fn a_sync_with_no_leg_in_force_rests_until_a_back_dated_set_off() {
        // Set-offs on, but no leg yet: a stack hand first seen partway through its stack is a sync.
        let mut hands = Hands { set_offs: true, ..Default::default() };
        hands.apply(5, &event(4, 100, 2, 7, 0, [0.0, -1.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 105.0).unwrap().pos, [0.0, -1.0]);
        assert_eq!(hands.hand(5, &SPEC, 105.0).unwrap().held, Some((7, 2)));
        // Its set-off came later, back-dated to 104: the swing starts there.
        hands.apply(5, &event(7, 104, 2, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert!(hands.hand(5, &SPEC, 104.0 + quarter()).unwrap().pos[0].abs() > 1.0);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [0.0, 1.2]);
    }

    #[test]
    fn a_status_at_the_swings_end_is_kept_and_one_just_before_it_is_dropped() {
        // A set-off at 104 from the pickup: a half turn, 36 ticks, so it is busy until 140.
        let mut before = with_set_offs();
        before.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        let busy = before.arms[&5].legs.iter().find(|l| l.kind == 7 && l.start == 104).unwrap().busy_until;
        assert_eq!(busy, 140);
        before.apply(5, &event(3, busy - 1, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert_eq!(before.arms[&5].legs.len(), 2);

        let mut at_end = with_set_offs();
        at_end.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        at_end.apply(5, &event(3, busy, 1, 7, 1, [0.0, -1.0], 0), Some(&SPEC));
        assert_eq!(at_end.arms[&5].legs.len(), 3);
    }

    #[test]
    fn a_zero_speed_gives_an_empty_swing_window() {
        let stopped = ArmSpec { rotation_speed: 0.0, ..SPEC };
        assert_eq!(swing_ticks(&stopped, [0.0, -1.0], [0.0, 1.2]), 0);
        assert_eq!(swing_ticks(&SPEC, [0.0, -1.0], [0.0, 1.2]), 36);
        let mut hands = with_set_offs();
        hands.apply(5, &event(7, 104, 1, 7, 1, [0.0, -1.0], 0), Some(&stopped));
        let leg = hands.arms[&5].legs.iter().find(|l| l.kind == 7 && l.start == 104).unwrap();
        assert_eq!(leg.busy_until, 104);
        // The window is empty, so a status just after the set-off is kept.
        hands.apply(5, &event(3, 106, 1, 7, 1, [0.0, -1.0], 0), Some(&stopped));
        assert_eq!(hands.arms[&5].legs.len(), 3);
    }

    /// A point in SPEC's pickup tile, 0.5 tiles from each edge.
    const IN_TILE: [f64; 2] = [0.5, -0.5];

    #[test]
    fn a_pick_rest_goes_back_to_the_pickup() {
        let mut hands = with_set_offs();
        let hand = [0.3, -1.0];
        hands.apply(5, &event(1, 100, 2, 7, 0, hand, 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 100.0).unwrap().pos, hand);
        // The turn takes 3.3 ticks and the reach 1.3: the hand is on its way, nearer the pickup.
        let at_101 = hands.hand(5, &SPEC, 101.0).unwrap().pos;
        assert!(0.0 < at_101[0] && at_101[0] < 0.3, "got {at_101:?}");
        let dist = |p: [f64; 2]| (p[0] - SPEC.pickup[0]).hypot(p[1] - SPEC.pickup[1]);
        assert!(dist(at_101) < dist(hand));
        // Back at the pickup by 104, and it waits there.
        assert_near(hands.hand(5, &SPEC, 104.0).unwrap().pos, [0.0, -1.0]);
        assert_near(hands.hand(5, &SPEC, 150.0).unwrap().pos, [0.0, -1.0]);
        assert_eq!(hands.hand(5, &SPEC, 150.0).unwrap().held, Some((7, 2)));
    }

    #[test]
    fn a_drop_rest_stays_where_it_dropped() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(2, 100, 1, 7, 0, [0.3, 1.2], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 150.0).unwrap().pos, [0.3, 1.2]);
    }

    #[test]
    fn a_creep_with_its_pick_moves_the_rest_along_the_belt() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        assert!(hands.apply(5, &event(8, 100, 2048, 0, 1, [0.3, -1.0], 0), Some(&SPEC)));
        assert_near(hands.hand(5, &SPEC, 100.0).unwrap().pos, [0.3, -1.0]);
        assert_near(hands.hand(5, &SPEC, 108.0).unwrap().pos, [0.3 + 8.0 * 2048.0 / 65536.0, -1.0]);
    }

    #[test]
    fn a_creep_stops_at_the_pickup_tile_edge() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(8, 100, 8192, 0, 1, [0.3, -1.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 110.0).unwrap().pos, [1.0, -1.0]);
        assert_near(hands.hand(5, &SPEC, 200.0).unwrap().pos, [1.0, -1.0]);
    }

    #[test]
    fn a_creep_never_pulls_a_hand_back_into_the_tile() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [1.2, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(8, 100, 2048, 0, 1, [1.2, -1.0], 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 104.0).unwrap().pos, [1.2, -1.0]);
    }

    #[test]
    fn a_creep_without_its_pick_is_ignored() {
        let mut hands = with_set_offs();
        assert!(!hands.apply(5, &event(8, 100, 2048, 0, 1, [0.3, -1.0], 0), Some(&SPEC)));
    }

    #[test]
    fn a_correction_starts_a_creep_from_where_the_hand_is() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        assert!(hands.apply(5, &event(8, 102, 2048, 0, 2, [0.31, -1.0], 0), Some(&SPEC)));
        assert_near(hands.hand(5, &SPEC, 102.0).unwrap().pos, [0.31, -1.0]);
        assert_near(hands.hand(5, &SPEC, 110.0).unwrap().pos, [0.31 + 0.25, -1.0]);
        assert_eq!(hands.hand(5, &SPEC, 110.0).unwrap().held, Some((7, 2)));
    }

    #[test]
    fn a_correction_with_no_velocity_goes_back_to_the_pickup() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(8, 100, 2048, 0, 1, [0.3, -1.0], 0), Some(&SPEC));
        assert!(hands.apply(5, &event(8, 102, 0, 0, 2, [0.35, -1.0], 0), Some(&SPEC)));
        assert_near(hands.hand(5, &SPEC, 102.0).unwrap().pos, [0.35, -1.0]);
        assert_near(hands.hand(5, &SPEC, 150.0).unwrap().pos, [0.0, -1.0]);
    }

    #[test]
    fn a_correction_during_a_swing_is_ignored() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        hands.apply(5, &event(7, 104, 2, 7, 1, [0.3, -1.0], 0), Some(&SPEC));
        let before = hands.hand(5, &SPEC, 106.0).unwrap().pos;
        assert!(!hands.apply(5, &event(8, 106, 2048, 0, 2, [0.5, -0.5], 0), Some(&SPEC)));
        assert_near(hands.hand(5, &SPEC, 106.0).unwrap().pos, before);
    }

    #[test]
    fn a_kind_8_with_no_c_is_ignored() {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, [0.3, -1.0], 0), Some(&SPEC));
        assert!(!hands.apply(5, &event(8, 100, 2048, 0, 4, [0.3, -1.0], 0), Some(&SPEC)));
    }

    /// A hand resting at `IN_TILE` after a status at the pick's tick (a status while resting rests
    /// where it says; a pick's rest would go back to the pickup), with set-offs seen: the start of
    /// the glide tests.
    fn resting_at_in_tile() -> Hands {
        let mut hands = with_set_offs();
        hands.apply(5, &event(1, 100, 2, 7, 0, IN_TILE, 0), Some(&SPEC));
        hands.apply(5, &event(3, 100, 2, 7, 0, IN_TILE, 0), Some(&SPEC));
        assert_near(hands.hand(5, &SPEC, 103.0).unwrap().pos, IN_TILE);
        hands
    }

    #[test]
    fn a_late_event_glides() {
        let a = IN_TILE;
        let mut hands = resting_at_in_tile();
        let late = [a[0] + 0.3, a[1]];
        assert!(hands.apply_at(5, &event(4, 100, 1, 7, 0, late, 0), Some(&SPEC), Some(103.0)));

        // The drawn hand stays where it was, then slides the rest of the way over BLEND_TICKS.
        assert_near(hands.hand(5, &SPEC, 103.0).unwrap().pos, a);
        assert_near(hands.hand(5, &SPEC, 105.0).unwrap().pos, [a[0] + 0.15, a[1]]);
        assert_near(hands.hand(5, &SPEC, 107.0).unwrap().pos, late);
    }

    #[test]
    fn a_far_jump_snaps() {
        let a = IN_TILE;
        let mut hands = resting_at_in_tile();
        let far = [a[0] + 5.0, a[1]];
        hands.apply_at(5, &event(4, 100, 1, 7, 0, far, 0), Some(&SPEC), Some(103.0));
        assert_near(hands.hand(5, &SPEC, 103.0).unwrap().pos, far);
    }

    #[test]
    fn blends_chain_without_a_jump() {
        let a = IN_TILE;
        let mut hands = resting_at_in_tile();
        hands.apply_at(5, &event(4, 100, 1, 7, 0, [a[0] + 0.3, a[1]], 0), Some(&SPEC), Some(103.0));
        // A second sync, at 105, is taken from the hand as drawn there (A + 0.15): no jump.
        let before = hands.hand(5, &SPEC, 105.0).unwrap().pos;
        assert_near(before, [a[0] + 0.15, a[1]]);
        hands.apply_at(5, &event(4, 101, 1, 7, 0, [a[0] + 0.6, a[1]], 0), Some(&SPEC), Some(105.0));
        assert_near(hands.hand(5, &SPEC, 105.0).unwrap().pos, before);
    }

    #[test]
    fn no_clock_no_blend() {
        let a = IN_TILE;
        let late = [a[0] + 0.3, a[1]];
        let mut with_clock = resting_at_in_tile();
        let mut without = resting_at_in_tile();
        assert!(without.apply_at(5, &event(4, 100, 1, 7, 0, late, 0), Some(&SPEC), None));
        with_clock.apply(5, &event(4, 100, 1, 7, 0, late, 0), Some(&SPEC));
        assert_eq!(without.arms[&5].blend, None);
        assert_near(without.hand(5, &SPEC, 103.0).unwrap().pos, late);
        assert_eq!(without.hand(5, &SPEC, 103.0), with_clock.hand(5, &SPEC, 103.0));
    }
}
