//! The looks of movers and the player: which pose they are in, which frame of a walk cycle, and
//! their orientation. The poses themselves are the assets' (`unleashed_assets::pose`).

use unleashed_assets::{MoverKind, pose};
use unleashed_world::PlayerState;
use unleashed_world::motion::Pose;

/// Faster than this (tiles per tick) a character counts as moving.
pub const MOVING: f64 = 0.01;

/// How a mover or the player looks now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverLook {
    /// `unleashed_assets::pose` id.
    pub pose: u8,
    /// Distance-driven poses: the animation frame (fractional; frames advance one per
    /// `distance_per_frame` tiles). None: the pose plays by time.
    pub frame: Option<f64>,
    /// The animation clock (ticks), for poses that play by time.
    pub ticks: f64,
    /// Orientation in 1/65536 turns.
    pub orientation: u16,
    /// The mover's unit number (the player's character's for the player), so its pictures can be kept
    /// while new ones load. 0: none.
    pub unit: u64,
}

/// The look of a mover of `kind` at `p`. `state`: the player's (`me`), None for other movers.
/// `facing`: an orientation (turns) that overrides `p.orientation`, for the player.
pub fn mover_look(
    kind: MoverKind,
    distance_per_frame: f64,
    p: &Pose,
    ticks: f64,
    state: Option<&PlayerState>,
    facing: Option<f64>,
) -> MoverLook {
    // In 1/256 turns (stored as 1/65536): finer than any sheet's directions, and few enough distinct values to
    // keep the layer cache, which is keyed on it, small while movers turn.
    let orientation = (((facing.unwrap_or(p.orientation).rem_euclid(1.0) * 256.0).round() as u32 % 256) << 8) as u16;
    let dpf = if distance_per_frame > 0.0 { distance_per_frame } else { 1.0 };
    let walked = Some(p.distance / dpf);
    let (pose, frame) = match kind {
        MoverKind::Character => {
            let shooting = state.is_some_and(|s| s.shooting);
            // Only ore, trees and rocks swing the tool (the bridge says which); a building is picked up standing.
            let mining = state.is_some_and(|s| s.mining.is_some() && s.mining_tool);
            if p.speed > MOVING {
                (if shooting { pose::RUNNING_GUN } else { pose::RUNNING }, walked)
            } else if mining {
                (pose::MINING, None)
            } else {
                (if shooting { pose::IDLE_GUN } else { pose::IDLE }, None)
            }
        }
        // Units and cars have no standing pose yet: they always run (and turn their wheels) by distance.
        MoverKind::Unit | MoverKind::Car => (pose::RUNNING, walked),
    };
    MoverLook { pose, frame, ticks, orientation, unit: 0 }
}

/// How far past a frame's start (in frames) a distance-driven progress lands, so that rounding in
/// `frame * speed / speed` can't drop it onto the frame before.
const FRAME_NUDGE: f64 = 1e-6;

/// The progress to give `Layer::rect_at` for a layer of a mover (its animation speed `speed`).
/// A distance-driven frame becomes the progress that reaches it at that speed.
pub fn layer_progress(look: &MoverLook, speed: f32) -> f64 {
    match look.frame {
        Some(f) if speed > 0.0 => (f + FRAME_NUDGE) / speed as f64,
        Some(_) => 0.0,
        None => look.ticks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(speed: f64, distance: f64, orientation: f64) -> Pose {
        Pose { pos: [0.0, 0.0], orientation, distance, speed }
    }

    fn state(shooting: bool, mining: Option<f32>) -> PlayerState {
        PlayerState {
            walking: false,
            angle: None,
            shooting,
            mining,
            mining_tool: mining.is_some(),
            vehicle: None,
            vehicle_speed: None,
            mining_at: None,
        }
    }

    #[test]
    fn walking_character_runs_by_its_distance() {
        let l = mover_look(MoverKind::Character, 0.13, &at(0.15, 1.3, 0.0), 7.0, None, None);
        assert_eq!(l.pose, pose::RUNNING);
        assert!((l.frame.expect("frame") - 10.0).abs() < 1e-9);
        assert_eq!(l.ticks, 7.0);
    }

    #[test]
    fn character_poses_follow_its_state() {
        let p = |speed| at(speed, 0.0, 0.0);
        let mining = Some(0.5);
        let m = mover_look(MoverKind::Character, 0.13, &p(0.0), 0.0, Some(&state(false, mining)), None);
        assert_eq!((m.pose, m.frame), (pose::MINING, None));
        let building = PlayerState { mining_tool: false, ..state(false, mining) };
        let b = mover_look(MoverKind::Character, 0.13, &p(0.0), 0.0, Some(&building), None);
        assert_eq!((b.pose, b.frame), (pose::IDLE, None));
        let g = mover_look(MoverKind::Character, 0.13, &p(0.0), 0.0, Some(&state(true, None)), None);
        assert_eq!((g.pose, g.frame), (pose::IDLE_GUN, None));
        let r = mover_look(MoverKind::Character, 0.13, &p(0.15), 0.0, Some(&state(true, None)), None);
        assert_eq!(r.pose, pose::RUNNING_GUN);
        let i = mover_look(MoverKind::Character, 0.13, &p(0.0), 42.0, None, None);
        assert_eq!((i.pose, i.frame, i.ticks), (pose::IDLE, None, 42.0));
    }

    #[test]
    fn moving_beats_mining() {
        let l = mover_look(MoverKind::Character, 0.13, &at(0.15, 0.0, 0.0), 0.0, Some(&state(false, Some(0.5))), None);
        assert_eq!(l.pose, pose::RUNNING);
    }

    #[test]
    fn unit_runs_by_its_distance() {
        let l = mover_look(MoverKind::Unit, 0.125, &at(0.0, 0.25, 0.0), 0.0, None, None);
        assert_eq!(l.pose, pose::RUNNING);
        assert_eq!(l.frame, Some(2.0));
    }

    #[test]
    fn car_runs_by_its_distance() {
        let l = mover_look(MoverKind::Car, 0.125, &at(0.1, 0.5, 0.0), 0.0, None, None);
        assert_eq!((l.pose, l.frame), (pose::RUNNING, Some(4.0)));
    }

    #[test]
    fn zero_distance_per_frame_counts_as_one() {
        let l = mover_look(MoverKind::Unit, 0.0, &at(0.0, 3.0, 0.0), 0.0, None, None);
        assert_eq!(l.frame, Some(3.0));
    }

    #[test]
    fn orientation_is_in_65536ths_of_a_turn() {
        let look = |o: f64, facing: Option<f64>| {
            mover_look(MoverKind::Unit, 0.125, &at(0.0, 0.0, o), 0.0, None, facing).orientation
        };
        assert_eq!(look(0.25, None), 16384);
        assert_eq!(look(0.25, Some(0.5)), 32768);
        assert_eq!(look(1.0, None), 0);
        // Rounded to 1/256 turn.
        assert_eq!(look(0.25 + 0.001, None), 16384);
        assert_eq!(look(0.999, None), 0);
    }

    #[test]
    fn layer_progress_reaches_the_frame() {
        let walking = MoverLook { pose: pose::RUNNING, frame: Some(10.0), ticks: 0.0, orientation: 0, unit: 0 };
        let p = layer_progress(&walking, 0.6);
        assert!((p - 16.6667).abs() < 1e-4);
        assert_eq!((p * 0.6).floor() as i64, 10);

        let timed = MoverLook { pose: pose::IDLE, frame: None, ticks: 42.5, orientation: 0, unit: 0 };
        assert_eq!(layer_progress(&timed, 0.6), 42.5);

        let still = MoverLook { pose: pose::RUNNING, frame: Some(3.0), ticks: 0.0, orientation: 0, unit: 0 };
        assert_eq!(layer_progress(&still, 0.0), 0.0);
    }
}
