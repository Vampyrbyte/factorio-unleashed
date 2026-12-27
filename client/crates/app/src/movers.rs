//! The looks of movers and the player: which pose they are in, which frame of a walk cycle, and
//! their orientation. The poses themselves are the assets' (`unleashed_assets::pose`).

use unleashed_assets::{MoverKind, pose, running_gun_row};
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
    /// Orientation in 1/65536 turns: where the picture faces (a gun's aim, when it has one).
    pub orientation: u16,
    /// The walking or facing direction in 1/65536 turns, as `orientation` is without a gun's aim. Footsteps
    /// and footprints turn by it.
    pub heading: u16,
    /// The mover's unit number (the player's character's for the player), so its pictures can be kept
    /// while new ones load. 0: none.
    pub unit: u64,
}

/// The player's last shot (`Game::aim`): when it was fired and the way the character aimed at its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// The game tick of the shot.
    pub tick: f64,
    /// The aim in turns (0 north, clockwise).
    pub orientation: f64,
}

/// A character's gun as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunPose {
    /// The way the gun points, in turns (0 north, clockwise). None: no aim, so it points where the
    /// character faces.
    pub aim: Option<f64>,
}

/// The gun of a character at `ticks` (game ticks). It is up while less than `keep_gun` ticks have passed since
/// the last shot, and still aimed while less than `keep_aim` have: a shot's aim is `aim`. Without a recent
/// shot, `shooting` (a flamethrower sends no shots) holds the gun up with no aim. None: the gun is down.
pub fn gun_pose(aim: Option<Aim>, shooting: bool, ticks: f64, keep_gun: f64, keep_aim: f64) -> Option<GunPose> {
    if let Some(a) = aim {
        let since = ticks - a.tick;
        if since < keep_gun {
            return Some(GunPose { aim: (since < keep_aim).then_some(a.orientation) });
        }
    }
    shooting.then_some(GunPose { aim: None })
}

/// The aim from `from` to `to` (tiles) in turns, 0 north and clockwise. None when they are the same place.
pub fn aim_orientation(from: [f64; 2], to: [f64; 2]) -> Option<f64> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    (dx * dx + dy * dy > 0.0).then(|| (dx.atan2(-dy) / std::f64::consts::TAU).rem_euclid(1.0))
}

/// The directions of the running-with-gun sheet (its rows, see `running_gun_row`).
const GUN_SHEET_DIRECTIONS: u32 = 18;

/// The look of a mover of `kind` at `p`. `state`: the player's (`me`), None for other movers.
/// `gun`: the character's gun when it has one (see `gun_pose`), None for other movers.
/// `gun_directions`: how many directions the running-with-gun pictures have. With 18, a walk with a gun takes
/// its picture from the table (`running_gun_row`).
/// `facing`: an orientation (turns) that overrides `p.orientation`, for the player.
#[allow(clippy::too_many_arguments)]
pub fn mover_look(
    kind: MoverKind,
    distance_per_frame: f64,
    gun_directions: u32,
    p: &Pose,
    ticks: f64,
    state: Option<&PlayerState>,
    gun: Option<GunPose>,
    facing: Option<f64>,
) -> MoverLook {
    let walk = facing.unwrap_or(p.orientation);
    let heading = orientation_code(walk);
    let dpf = if distance_per_frame > 0.0 { distance_per_frame } else { 1.0 };
    let walked = Some(p.distance / dpf);
    let (mut pose, mut frame) = match kind {
        MoverKind::Character => {
            // Only ore, trees and rocks swing the tool (the bridge says which); a building is picked up standing.
            let mining = state.is_some_and(|s| s.mining.is_some() && s.mining_tool);
            if p.speed > MOVING {
                (if gun.is_some() { pose::RUNNING_GUN } else { pose::RUNNING }, walked)
            } else if mining {
                (pose::MINING, None)
            } else {
                (if gun.is_some() { pose::IDLE_GUN } else { pose::IDLE }, None)
            }
        }
        // Units and cars have no standing pose yet: they always run (and turn their wheels) by distance.
        MoverKind::Unit | MoverKind::Car => (pose::RUNNING, walked),
    };
    // A gun in hand points at its aim, when there is one.
    let aim = gun.and_then(|g| g.aim);
    let mut orientation = match pose {
        pose::IDLE_GUN | pose::RUNNING_GUN => aim.map_or(heading, orientation_code),
        _ => heading,
    };
    // A walk with a gun on the 18-direction sheet takes its row from the table: the row of the aim (else of the
    // walking direction) and the walking direction, each rounded to eight directions.
    if pose == pose::RUNNING_GUN && gun_directions == GUN_SHEET_DIRECTIONS {
        let row = running_gun_row(eighth(aim.unwrap_or(walk)), eighth(walk));
        pose = if row.mirrored { pose::RUNNING_GUN_MIRRORED } else { pose::RUNNING_GUN };
        frame = frame.map(|f| if row.backwards { -f } else { f });
        orientation = orientation_code(row.row as f64 / GUN_SHEET_DIRECTIONS as f64);
    }
    MoverLook { pose, frame, ticks, orientation, heading, unit: 0 }
}

/// A direction in turns as the 1/65536-turn orientation of a look: rounded to 1/256 turn, which is finer than any
/// sheet's directions, and few enough distinct values to keep the layer cache, which is keyed on it, small while
/// movers turn.
fn orientation_code(turns: f64) -> u16 {
    (((turns.rem_euclid(1.0) * 256.0).round() as u32 % 256) << 8) as u16
}

/// A direction in turns rounded to one of eight directions (0 north, clockwise).
fn eighth(turns: f64) -> u8 {
    ((turns.rem_euclid(1.0) * 8.0).round() as u8) % 8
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
            health: None,
        }
    }

    /// A look with no gun and 8 gun directions.
    fn look(
        kind: MoverKind,
        dpf: f64,
        p: &Pose,
        ticks: f64,
        state: Option<&PlayerState>,
        facing: Option<f64>,
    ) -> MoverLook {
        mover_look(kind, dpf, 8, p, ticks, state, None, facing)
    }

    fn held(aim: Option<f64>) -> Option<GunPose> {
        Some(GunPose { aim })
    }

    #[test]
    fn walking_character_runs_by_its_distance() {
        let l = look(MoverKind::Character, 0.13, &at(0.15, 1.3, 0.0), 7.0, None, None);
        assert_eq!(l.pose, pose::RUNNING);
        assert!((l.frame.expect("frame") - 10.0).abs() < 1e-9);
        assert_eq!(l.ticks, 7.0);
    }

    #[test]
    fn character_poses_follow_its_state() {
        let p = |speed| at(speed, 0.0, 0.0);
        let mining = Some(0.5);
        let m = look(MoverKind::Character, 0.13, &p(0.0), 0.0, Some(&state(false, mining)), None);
        assert_eq!((m.pose, m.frame), (pose::MINING, None));
        let building = PlayerState { mining_tool: false, ..state(false, mining) };
        let b = look(MoverKind::Character, 0.13, &p(0.0), 0.0, Some(&building), None);
        assert_eq!((b.pose, b.frame), (pose::IDLE, None));
        let g = mover_look(MoverKind::Character, 0.13, 8, &p(0.0), 0.0, Some(&state(true, None)), held(None), None);
        assert_eq!((g.pose, g.frame), (pose::IDLE_GUN, None));
        let r = mover_look(MoverKind::Character, 0.13, 8, &p(0.15), 0.0, Some(&state(true, None)), held(None), None);
        assert_eq!(r.pose, pose::RUNNING_GUN);
        let i = look(MoverKind::Character, 0.13, &p(0.0), 42.0, None, None);
        assert_eq!((i.pose, i.frame, i.ticks), (pose::IDLE, None, 42.0));
    }

    #[test]
    fn moving_beats_mining() {
        let l = look(MoverKind::Character, 0.13, &at(0.15, 0.0, 0.0), 0.0, Some(&state(false, Some(0.5))), None);
        assert_eq!(l.pose, pose::RUNNING);
    }

    #[test]
    fn a_gun_points_at_its_aim_or_else_where_the_character_faces() {
        let stand = at(0.0, 0.0, 0.0);
        let aimed = mover_look(MoverKind::Character, 0.13, 8, &stand, 0.0, None, held(Some(0.5)), Some(0.25));
        assert_eq!((aimed.pose, aimed.orientation, aimed.heading), (pose::IDLE_GUN, 32768, 16384));
        let facing = mover_look(MoverKind::Character, 0.13, 8, &stand, 0.0, None, held(None), Some(0.25));
        assert_eq!((facing.pose, facing.orientation), (pose::IDLE_GUN, 16384));
        // Walking with a gun faces the aim too; the heading stays the walking direction.
        let walk = at(0.15, 0.0, 0.0);
        let walking = mover_look(MoverKind::Character, 0.13, 8, &walk, 0.0, None, held(Some(0.5)), Some(0.0));
        assert_eq!((walking.pose, walking.orientation, walking.heading), (pose::RUNNING_GUN, 32768, 0));
    }

    #[test]
    fn mining_keeps_its_pose_with_a_gun_up() {
        let mining = Some(0.5);
        let l = mover_look(
            MoverKind::Character,
            0.13,
            8,
            &at(0.0, 0.0, 0.25),
            0.0,
            Some(&state(false, mining)),
            held(Some(0.5)),
            None,
        );
        assert_eq!((l.pose, l.orientation), (pose::MINING, 16384));
    }

    /// A walk with a gun on the eighteen-direction sheet: the walk's heading `walk` and the gun's aim `aim`.
    fn walk_with_gun(aim: Option<f64>, walk: f64, distance: f64) -> MoverLook {
        let p = Pose { pos: [0.0, 0.0], orientation: walk, distance, speed: 0.15 };
        mover_look(MoverKind::Character, 0.13, 18, &p, 0.0, None, Some(GunPose { aim }), None)
    }

    #[test]
    fn a_walk_with_a_gun_takes_its_row_from_the_table() {
        // Aiming south, walking north: row 17, backwards (the frames count down).
        let back = walk_with_gun(Some(0.5), 0.0, 1.3);
        assert_eq!((back.pose, back.orientation), (pose::RUNNING_GUN, 242 << 8));
        assert!((back.frame.expect("frame") + 10.0).abs() < 1e-9);
        // Aiming west, walking north: row 7, mirrored.
        let mirrored = walk_with_gun(Some(0.75), 0.0, 1.3);
        assert_eq!((mirrored.pose, mirrored.orientation), (pose::RUNNING_GUN_MIRRORED, 100 << 8));
        assert!((mirrored.frame.expect("frame") - 10.0).abs() < 1e-9);
        // The heading is the walking direction either way.
        assert_eq!(back.heading, 0);
    }

    #[test]
    fn the_table_uses_the_walking_direction_without_an_aim() {
        // No aim: the walk itself is the aim, so walking east is row 9's (east, east): forwards.
        let l = walk_with_gun(None, 0.25, 0.0);
        assert_eq!((l.pose, l.orientation), (pose::RUNNING_GUN, (9 * 256 / 18) << 8));
        assert_eq!(l.frame, Some(0.0));
    }

    #[test]
    fn standing_with_a_gun_and_other_sheets_skip_the_table() {
        // Standing: the gun points at its aim (no table).
        let p = Pose { pos: [0.0, 0.0], orientation: 0.0, distance: 0.0, speed: 0.0 };
        let stand = mover_look(MoverKind::Character, 0.13, 18, &p, 0.0, None, Some(GunPose { aim: Some(0.5) }), None);
        assert_eq!((stand.pose, stand.orientation), (pose::IDLE_GUN, 32768));
        // A sheet of eight directions: the aim, as before the table.
        let p = Pose { pos: [0.0, 0.0], orientation: 0.0, distance: 0.0, speed: 0.15 };
        let eight = mover_look(MoverKind::Character, 0.13, 8, &p, 0.0, None, Some(GunPose { aim: Some(0.5) }), None);
        assert_eq!((eight.pose, eight.orientation), (pose::RUNNING_GUN, 32768));
    }

    #[test]
    fn walking_directions_round_to_eight() {
        assert_eq!(eighth(0.0), 0);
        assert_eq!(eighth(0.26), 2);
        assert_eq!(eighth(0.99), 0);
        assert_eq!(eighth(-0.25), 6);
    }

    #[test]
    fn gun_pose_follows_the_shot_and_its_keep_times() {
        let aim = Some(Aim { tick: 0.0, orientation: 0.25 });
        let at_tick = |t, shooting| gun_pose(aim, shooting, t, 600.0, 100.0);
        assert_eq!(at_tick(0.0, false), Some(GunPose { aim: Some(0.25) }));
        assert_eq!(at_tick(99.0, false), Some(GunPose { aim: Some(0.25) }));
        assert_eq!(at_tick(100.0, false), Some(GunPose { aim: None }));
        assert_eq!(at_tick(599.0, false), Some(GunPose { aim: None }));
        assert_eq!(at_tick(600.0, false), None);
        // Shooting holds the gun up with no aim, a shot or not.
        assert_eq!(at_tick(900.0, true), Some(GunPose { aim: None }));
        assert_eq!(gun_pose(None, true, 0.0, 600.0, 100.0), Some(GunPose { aim: None }));
        assert_eq!(gun_pose(None, false, 0.0, 600.0, 100.0), None);
    }

    #[test]
    fn aims_are_turns_from_north_clockwise() {
        assert_eq!(aim_orientation([0.0, 0.0], [0.0, -3.0]), Some(0.0));
        assert_eq!(aim_orientation([0.0, 0.0], [2.0, 0.0]), Some(0.25));
        assert_eq!(aim_orientation([0.0, 0.0], [0.0, 1.0]), Some(0.5));
        assert_eq!(aim_orientation([0.0, 0.0], [-1.0, 0.0]), Some(0.75));
        assert_eq!(aim_orientation([1.0, 1.0], [1.0, 1.0]), None);
    }

    #[test]
    fn unit_runs_by_its_distance() {
        let l = look(MoverKind::Unit, 0.125, &at(0.0, 0.25, 0.0), 0.0, None, None);
        assert_eq!(l.pose, pose::RUNNING);
        assert_eq!(l.frame, Some(2.0));
    }

    #[test]
    fn car_runs_by_its_distance() {
        let l = look(MoverKind::Car, 0.125, &at(0.1, 0.5, 0.0), 0.0, None, None);
        assert_eq!((l.pose, l.frame), (pose::RUNNING, Some(4.0)));
    }

    #[test]
    fn zero_distance_per_frame_counts_as_one() {
        let l = look(MoverKind::Unit, 0.0, &at(0.0, 3.0, 0.0), 0.0, None, None);
        assert_eq!(l.frame, Some(3.0));
    }

    #[test]
    fn orientation_is_in_65536ths_of_a_turn() {
        let orient = |o: f64, facing: Option<f64>| look(MoverKind::Unit, 0.125, &at(0.0, 0.0, o), 0.0, None, facing);
        assert_eq!(orient(0.25, None).orientation, 16384);
        assert_eq!(orient(0.25, Some(0.5)).orientation, 32768);
        assert_eq!(orient(1.0, None).orientation, 0);
        // Rounded to 1/256 turn.
        assert_eq!(orient(0.25 + 0.001, None).orientation, 16384);
        assert_eq!(orient(0.999, None).orientation, 0);
        // Without a gun the heading is the orientation.
        assert_eq!(orient(0.25, Some(0.5)).heading, 32768);
    }

    #[test]
    fn layer_progress_reaches_the_frame() {
        let walking =
            MoverLook { pose: pose::RUNNING, frame: Some(10.0), ticks: 0.0, orientation: 0, heading: 0, unit: 0 };
        let p = layer_progress(&walking, 0.6);
        assert!((p - 16.6667).abs() < 1e-4);
        assert_eq!((p * 0.6).floor() as i64, 10);

        let timed = MoverLook { pose: pose::IDLE, frame: None, ticks: 42.5, orientation: 0, heading: 0, unit: 0 };
        assert_eq!(layer_progress(&timed, 0.6), 42.5);

        let still =
            MoverLook { pose: pose::RUNNING, frame: Some(3.0), ticks: 0.0, orientation: 0, heading: 0, unit: 0 };
        assert_eq!(layer_progress(&still, 0.0), 0.0);
    }
}
