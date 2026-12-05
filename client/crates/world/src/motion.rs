//! Motion tracks: timed position samples turned into a smooth pose at any fractional tick.
//!
//! Movers are interpolated, a little behind the animation clock. The player is extrapolated from
//! its last samples while walking, and corrections from new samples fade out over a few ticks.

use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::TAU;

/// Samples kept per track.
pub const KEEP: usize = 8;
/// Past the last sample, a track goes on at its last velocity for at most this many ticks, then holds.
pub const EXTRAPOLATE_TICKS: f64 = 3.0;
/// A sample further from the one before than `TELEPORT_BASE + TELEPORT_PER_TICK * ticks between them`
/// tiles starts the track again (no gliding across, no distance travelled).
pub const TELEPORT_BASE: f64 = 2.0;
pub const TELEPORT_PER_TICK: f64 = 1.0;
/// The player is extrapolated at most this many ticks past its last sample.
pub const MAX_AHEAD: f64 = 6.0;
/// A correction fades as exp(-ticks / CORRECTION_TICKS).
pub const CORRECTION_TICKS: f64 = 4.0;
/// A correction larger than this (tiles) is not blended: the player jumps.
pub const SNAP: f64 = 2.0;
/// Below this movement (tiles) a sample without an orientation keeps the last one.
const STILL: f64 = 0.001;

/// One timed position of a mover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub tick: u64,
    pub pos: [f64; 2],
    /// Turns, when the bridge sends one.
    pub orientation: Option<f64>,
}

/// Where a mover is at some time, with the walk-cycle distance and the speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pos: [f64; 2],
    /// Turns, 0..1.
    pub orientation: f64,
    /// Tiles travelled along the track up to this time (for walk cycles).
    pub distance: f64,
    /// Tiles per tick at this time.
    pub speed: f64,
}

/// The samples of one mover, oldest first. Each keeps its odometer (tiles travelled up to it) and
/// its orientation.
#[derive(Debug, Clone, Default)]
pub struct Track {
    /// The last flag: the orientation was defaulted (no orientation came with the sample, nor before it).
    samples: VecDeque<(Sample, f64, f64, bool)>,
}

impl Track {
    /// Adds a sample. A sample at the newest tick replaces it; an older one is ignored.
    pub fn push(&mut self, s: Sample) {
        // The odometer, orientation and defaulted flag a sample starts from when no sample comes before it.
        let mut fallback = (0.0, 0.0, true);
        if let Some(&(last, odo, ori, defaulted)) = self.samples.back() {
            if s.tick < last.tick {
                return;
            }
            if s.tick == last.tick {
                self.samples.pop_back();
                fallback = (odo, ori, defaulted);
            }
        }
        let Some(&(last, odo, ori, last_defaulted)) = self.samples.back() else {
            let orientation = s.orientation.unwrap_or(fallback.1);
            let defaulted = s.orientation.is_none() && fallback.2;
            self.samples.push_back((s, fallback.0, orientation, defaulted));
            return;
        };
        let gap = (s.tick - last.tick) as f64;
        let d = [s.pos[0] - last.pos[0], s.pos[1] - last.pos[1]];
        let dist = d[0].hypot(d[1]);
        if dist > TELEPORT_BASE + TELEPORT_PER_TICK * gap {
            self.samples.clear();
            self.samples.push_back((s, odo, s.orientation.unwrap_or(ori), false));
            return;
        }
        // Defaulted orientations just before a movement take that movement's heading.
        let moved = s.orientation.is_none() && dist > STILL;
        if moved {
            for stored in self.samples.iter_mut().rev().take_while(|st| st.3) {
                stored.2 = heading(d);
                stored.3 = false;
            }
        }
        let (orientation, defaulted) = match s.orientation {
            Some(o) => (o, false),
            None if moved => (heading(d), false),
            None => (ori, last_defaulted),
        };
        self.samples.push_back((s, odo + dist, orientation, defaulted));
        while self.samples.len() > KEEP {
            self.samples.pop_front();
        }
    }

    /// The pose at tick `t` (fractional). None when the track has no samples.
    pub fn at(&self, t: f64) -> Option<Pose> {
        self.pose_at(t, EXTRAPOLATE_TICKS)
    }

    /// The newest sample, if any.
    pub fn last(&self) -> Option<Sample> {
        self.samples.back().map(|(s, ..)| *s)
    }

    /// As `at`, but extrapolating up to `ahead` ticks past the last sample.
    fn pose_at(&self, t: f64, ahead: f64) -> Option<Pose> {
        let &(first, ..) = self.samples.front()?;
        let n = self.samples.len();
        if n == 1 || t.is_nan() || t <= first.tick as f64 {
            let (_, odo, ori, _) = self.samples[0];
            return Some(Pose { pos: first.pos, orientation: ori, distance: odo, speed: 0.0 });
        }
        // Samples at or before `t`; the segment runs from the last of them to the next.
        let idx = self.samples.partition_point(|(s, ..)| s.tick as f64 <= t);
        if idx == n {
            let (last, odo, ori, _) = self.samples[n - 1];
            let (prev, ..) = self.samples[n - 2];
            let gap = (last.tick - prev.tick) as f64;
            let v = [(last.pos[0] - prev.pos[0]) / gap, (last.pos[1] - prev.pos[1]) / gap];
            let v_len = v[0].hypot(v[1]);
            let since = t - last.tick as f64;
            let e = since.min(ahead);
            return Some(Pose {
                pos: [last.pos[0] + v[0] * e, last.pos[1] + v[1] * e],
                orientation: ori,
                distance: odo + v_len * e,
                speed: if since <= ahead { v_len } else { 0.0 },
            });
        }
        let (a, odo_a, ori_a, _) = self.samples[idx - 1];
        let (b, odo_b, ori_b, _) = self.samples[idx];
        let gap = (b.tick - a.tick) as f64;
        let f = (t - a.tick as f64) / gap;
        let seg = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]];
        let turn = ((ori_b - ori_a + 0.5).rem_euclid(1.0)) - 0.5;
        Some(Pose {
            pos: [a.pos[0] + seg[0] * f, a.pos[1] + seg[1] * f],
            orientation: (ori_a + f * turn).rem_euclid(1.0),
            distance: odo_a + (odo_b - odo_a) * f,
            speed: seg[0].hypot(seg[1]) / gap,
        })
    }
}

/// Every mover's track, by unit number.
#[derive(Debug, Default)]
pub struct Tracks {
    pub map: HashMap<u64, Track>,
}

impl Tracks {
    /// A complete `mv` round at `tick`: each listed mover's track gets the sample; movers not listed are
    /// forgotten.
    pub fn round(&mut self, tick: u64, movers: impl IntoIterator<Item = (u64, [f64; 2], Option<f64>)>) {
        let mut listed = HashSet::new();
        for (unit, pos, orientation) in movers {
            listed.insert(unit);
            self.map.entry(unit).or_default().push(Sample { tick, pos, orientation });
        }
        self.map.retain(|unit, _| listed.contains(unit));
    }

    /// The pose of `unit` at tick `t`, if it is tracked.
    pub fn at(&self, unit: u64, t: f64) -> Option<Pose> {
        self.map.get(&unit)?.at(t)
    }

    /// Forgets every track.
    pub fn clear(&mut self) {
        self.map.clear();
    }
}

/// The player: extrapolated to the clock while walking, corrections blended in.
#[derive(Debug, Default)]
pub struct Predicted {
    track: Track,
    walking: bool,
    /// A sample came in since the last `at`.
    fresh: bool,
    /// The difference between the shown position and the track's, fading out.
    offset: [f64; 2],
    /// The tick and position last shown.
    prev: Option<(f64, [f64; 2])>,
    distance: f64,
    speed: f64,
}

impl Predicted {
    /// Adds the player's sample, and whether it is walking.
    pub fn push(&mut self, s: Sample, walking: bool) {
        self.track.push(s);
        self.walking = walking;
        self.fresh = true;
    }

    /// The pose to show at `t`. Call with non-decreasing `t` (a smaller `t` is treated as the previous one).
    pub fn at(&mut self, t: f64) -> Option<Pose> {
        let last = self.track.last()?;
        // A NaN time means the last time shown (or the newest sample, before anything was shown).
        let t = match self.prev {
            _ if t.is_nan() => self.prev.map_or(last.tick as f64, |(pt, _)| pt),
            Some((pt, _)) => t.max(pt),
            None => t,
        };
        if self.fresh {
            self.fresh = false;
            if let Some((pt, shown)) = self.prev {
                // Keep the picture where it was: the new samples move the track, the offset makes up the gap.
                let raw = self.raw(pt)?;
                let offset = [shown[0] - raw[0], shown[1] - raw[1]];
                self.offset = if offset[0].hypot(offset[1]) > SNAP { [0.0, 0.0] } else { offset };
            }
        }
        if let Some((pt, _)) = self.prev {
            let k = (-(t - pt) / CORRECTION_TICKS).exp();
            self.offset = [self.offset[0] * k, self.offset[1] * k];
        }
        let raw = self.raw(t)?;
        let pos = [raw[0] + self.offset[0], raw[1] + self.offset[1]];
        if let Some((pt, shown)) = self.prev {
            let step = (pos[0] - shown[0]).hypot(pos[1] - shown[1]);
            if step > SNAP {
                // A jump is not a speed.
                self.speed = 0.0;
            } else {
                self.distance += step;
                if t > pt {
                    self.speed = step / (t - pt);
                }
            }
        }
        let orientation = self.track.at(t)?.orientation;
        self.prev = Some((t, pos));
        Some(Pose { pos, orientation, distance: self.distance, speed: self.speed })
    }

    /// Forgets the track and what was shown.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The track's position at `t`, extrapolated up to `MAX_AHEAD` ticks while walking.
    fn raw(&self, t: f64) -> Option<[f64; 2]> {
        let ahead = if self.walking { MAX_AHEAD } else { 0.0 };
        self.track.pose_at(t, ahead).map(|p| p.pos)
    }
}

/// Orientation (turns) of a movement by `d` (x east, y south): 0 north, 0.25 east.
pub fn heading(d: [f64; 2]) -> f64 {
    (d[0].atan2(-d[1]) / TAU).rem_euclid(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-6;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < EPS
    }

    fn s(tick: u64, pos: [f64; 2]) -> Sample {
        Sample { tick, pos, orientation: None }
    }

    fn track(samples: &[Sample]) -> Track {
        let mut t = Track::default();
        for &x in samples {
            t.push(x);
        }
        t
    }

    fn assert_pos(p: Pose, want: [f64; 2]) {
        assert!(close(p.pos[0], want[0]) && close(p.pos[1], want[1]), "pos {:?} want {want:?}", p.pos);
    }

    #[test]
    fn interpolates_and_extrapolates() {
        let t = track(&[s(10, [0.0, 0.0]), s(12, [2.0, 0.0])]);
        let p = t.at(11.0).unwrap();
        assert_pos(p, [1.0, 0.0]);
        assert!(close(p.distance, 1.0));
        assert!(close(p.speed, 1.0));
        assert!(close(p.orientation, 0.25));

        let p = t.at(10.0).unwrap();
        assert_pos(p, [0.0, 0.0]);
        assert!(close(p.distance, 0.0));

        let p = t.at(9.0).unwrap();
        assert_pos(p, [0.0, 0.0]);
        assert!(close(p.speed, 0.0));

        let p = t.at(13.0).unwrap();
        assert_pos(p, [3.0, 0.0]);
        assert!(close(p.distance, 3.0));
        assert!(close(p.speed, 1.0));

        let p = t.at(20.0).unwrap();
        assert_pos(p, [5.0, 0.0]);
        assert!(close(p.distance, 5.0));
        assert!(close(p.speed, 0.0));
    }

    #[test]
    fn empty_track_has_no_pose() {
        assert!(Track::default().at(1.0).is_none());
        assert!(Track::default().last().is_none());
    }

    #[test]
    fn orientation_takes_the_shortest_arc() {
        let a = Sample { tick: 0, pos: [0.0, 0.0], orientation: Some(0.95) };
        let b = Sample { tick: 2, pos: [0.0, 0.0], orientation: Some(0.05) };
        let p = track(&[a, b]).at(1.0).unwrap();
        assert!(close(p.orientation, 0.0));
    }

    #[test]
    fn defaulted_orientation_takes_the_next_heading() {
        // First sample has no orientation; the next one moves east: the first takes 0.25 too.
        let t = track(&[s(10, [0.0, 0.0]), s(12, [2.0, 0.0])]);
        assert!(close(t.at(11.0).unwrap().orientation, 0.25));

        // Moving north is 0 everywhere along the segment.
        let t = track(&[s(0, [0.0, 0.0]), s(2, [0.0, -1.0])]);
        assert!(close(t.at(1.0).unwrap().orientation, 0.0));

        // Moving west is 0.75 everywhere along the segment.
        let t = track(&[s(0, [0.0, 0.0]), s(2, [-1.0, 0.0])]);
        assert!(close(t.at(1.0).unwrap().orientation, 0.75));
        assert!(close(t.at(0.5).unwrap().orientation, 0.75));
    }

    #[test]
    fn teleport_restarts_the_track() {
        let t = track(&[s(0, [0.0, 0.0]), s(2, [50.0, 0.0])]);
        let p = t.at(1.0).unwrap();
        assert_pos(p, [50.0, 0.0]);
        assert!(close(p.distance, 0.0));
    }

    #[test]
    fn push_ignores_older_and_replaces_same_tick() {
        let mut t = track(&[s(5, [0.0, 0.0]), s(6, [1.0, 0.0])]);
        t.push(s(5, [9.0, 9.0]));
        assert_eq!(t.last().unwrap().tick, 6);
        assert_eq!(t.last().unwrap().pos, [1.0, 0.0]);

        t.push(s(6, [2.0, 0.0]));
        assert_eq!(t.samples.len(), 2);
        assert_eq!(t.last().unwrap().pos, [2.0, 0.0]);
        assert!(close(t.at(6.0).unwrap().distance, 2.0));
    }

    #[test]
    fn nan_time_is_the_first_pose() {
        let t = track(&[s(0, [0.0, 0.0]), s(2, [1.0, 0.0])]);
        let p = t.at(f64::NAN).unwrap();
        assert_pos(p, [0.0, 0.0]);
        assert!(close(p.distance, 0.0));

        let mut fresh = Predicted::default();
        assert!(fresh.at(f64::NAN).is_none());
        fresh.push(s(0, [0.0, 0.0]), true);
        fresh.push(s(2, [0.3, 0.0]), true);
        assert_pos(fresh.at(f64::NAN).unwrap(), [0.3, 0.0]);
    }

    #[test]
    fn walk_back_gives_the_heading_to_every_defaulted_sample() {
        // The first two samples have no orientation; the third moves east.
        let t = track(&[s(0, [0.0, 0.0]), s(2, [0.0, 0.0]), s(4, [1.0, 0.0])]);
        assert!(close(t.at(1.0).unwrap().orientation, 0.25));
    }

    #[test]
    fn trimming_keeps_the_odometer() {
        let mut t = Track::default();
        for i in 0..10u64 {
            t.push(s(i, [i as f64, 0.0]));
        }
        assert_eq!(t.samples.len(), KEEP);
        let p = t.at(2.0).unwrap();
        assert_pos(p, [2.0, 0.0]);
        assert!(close(p.distance, 2.0));
    }

    #[test]
    fn equal_tick_replaces_a_first_sample() {
        let mut t = track(&[s(0, [0.0, 0.0])]);
        t.push(s(0, [1.0, 0.0]));
        let p = t.at(0.0).unwrap();
        assert_pos(p, [1.0, 0.0]);
        assert!(close(p.distance, 0.0));
    }

    #[test]
    fn keeps_at_most_eight_samples() {
        let mut t = Track::default();
        for i in 0..10u64 {
            t.push(s(i, [i as f64 * 0.1, 0.0]));
        }
        assert_eq!(t.samples.len(), KEEP);
        // The oldest kept sample is the 3rd pushed, at tick 2.
        let p = t.at(1.0).unwrap();
        assert_pos(p, [0.2, 0.0]);
    }

    #[test]
    fn orientation_kept_while_still_and_from_movement() {
        let t = track(&[s(0, [0.0, 0.0]), s(2, [1.0, 0.0]), s(4, [1.0, 0.0])]);
        assert!(close(t.at(4.0).unwrap().orientation, 0.25));

        let t = track(&[s(0, [0.0, 0.0]), s(2, [0.0, -1.0])]);
        assert!(close(t.at(2.0).unwrap().orientation, 0.0));
    }

    #[test]
    fn heading_is_clockwise_from_north() {
        assert!(close(heading([0.0, 1.0]), 0.5));
        assert!(close(heading([-1.0, 0.0]), 0.75));
    }

    #[test]
    fn rounds_forget_unlisted_movers() {
        let mut tracks = Tracks::default();
        tracks.round(1, [(1, [0.0, 0.0], None), (2, [0.0, 0.0], None)]);
        tracks.round(3, [(2, [0.0, 0.0], None)]);
        assert!(tracks.at(1, 2.0).is_none());
        assert!(tracks.at(2, 2.0).is_some());
        tracks.clear();
        assert!(tracks.at(2, 2.0).is_none());
    }

    #[test]
    fn predicted_still_holds_position() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), false);
        p.push(s(2, [0.0, 0.0]), false);
        assert_pos(p.at(5.0).unwrap(), [0.0, 0.0]);
    }

    #[test]
    fn predicted_walking_extrapolates_up_to_six_ticks() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), true);
        p.push(s(2, [0.3, 0.0]), true);
        assert_pos(p.at(3.0).unwrap(), [0.45, 0.0]);

        let mut fresh = Predicted::default();
        fresh.push(s(0, [0.0, 0.0]), true);
        fresh.push(s(2, [0.3, 0.0]), true);
        assert_pos(fresh.at(10.0).unwrap(), [1.2, 0.0]);
    }

    #[test]
    fn predicted_blends_a_correction() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), true);
        p.push(s(2, [0.3, 0.0]), true);
        assert_pos(p.at(3.0).unwrap(), [0.45, 0.0]);
        p.push(s(4, [0.5, 0.0]), true);
        let want = 0.5 + 0.05 * (-0.25f64).exp();
        assert_pos(p.at(4.0).unwrap(), [want, 0.0]);
        // No new sample: the track runs on at 0.1 tiles a tick (4 ticks past the last sample), and the
        // offset fades by exp(-4 / 4) more.
        let want = 0.9 + 0.05 * (-1.25f64).exp();
        assert_pos(p.at(8.0).unwrap(), [want, 0.0]);
    }

    #[test]
    fn predicted_distance_sums_the_steps() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), true);
        p.push(s(2, [0.3, 0.0]), true);
        assert!(close(p.at(2.0).unwrap().distance, 0.0));
        // Each tick after is a step of 0.15 tiles along the extrapolation.
        assert!(close(p.at(3.0).unwrap().distance, 0.15));
        let pose = p.at(4.0).unwrap();
        assert!(close(pose.distance, 0.3));
        assert!(close(pose.speed, 0.15));
    }

    #[test]
    fn predicted_snaps_over_a_big_correction() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), true);
        p.push(s(2, [0.3, 0.0]), true);
        let before = p.at(3.0).unwrap().distance;
        p.push(s(4, [10.0, 0.0]), true);
        let pose = p.at(4.0).unwrap();
        assert_pos(pose, [10.0, 0.0]);
        assert!(close(pose.speed, 0.0));
        assert!(close(pose.distance, before));
    }

    #[test]
    fn predicted_clear_forgets_everything() {
        let mut p = Predicted::default();
        p.push(s(0, [0.0, 0.0]), true);
        p.at(0.0).unwrap();
        p.clear();
        assert!(p.at(1.0).is_none());
    }
}
