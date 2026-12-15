//! Which underground the hand's one would pair with. An underground belt pairs only with the entrance
//! just built from the hand (`Game::last_entrance`): the game ignores entrances already on the map, and
//! the build tells the bridge which end it is (`ex`). Pipes are unchanged: a pipe-to-ground's partner
//! is a pipe-to-ground facing back at it, and the bridge pairs them the same way (its
//! `underground_type`), so the preview can show the gap the game would show.

use crate::belts::STEP;

/// The tile `k` tiles behind `tile` against `dir` (0 north .. 3 west).
pub fn behind(tile: [i64; 2], dir: u8, k: u32) -> [i64; 2] {
    let (sx, sy) = STEP[dir as usize % 4];
    [tile[0] - k as i64 * sx, tile[1] - k as i64 * sy]
}

/// Belts: looking back from `tile` against `dir` (0 north .. 3 west) up to `max` tiles, the nearest
/// underground of the hand's name facing `dir` (`at` gives (is exit, dir 0..3) of one on a tile).
/// Some(distance) when it is an entrance; None otherwise.
pub fn belt_partner(tile: [i64; 2], dir: u8, max: u32, at: impl Fn([i64; 2]) -> Option<(bool, u8)>) -> Option<u32> {
    for k in 1..=max {
        let here = behind(tile, dir, k);
        if let Some((exit, d)) = at(here)
            && d == dir % 4
        {
            return (!exit).then_some(k);
        }
    }
    None
}

/// `k` (a `belt_partner` distance) when the partner it points at is `last`, the entrance just built
/// from the hand: same entity name, on the tile `k` behind `tile`, facing `dir`. None otherwise.
pub fn just_placed_partner(
    k: Option<u32>,
    entity: &str,
    tile: [i64; 2],
    dir: u8,
    last: Option<&(String, [i64; 2], u8)>,
) -> Option<u32> {
    let k = k?;
    let (name, at, d) = last?;
    (name == entity && *at == behind(tile, dir, k) && *d == dir % 4).then_some(k)
}

/// Notes an underground belt built from the hand: an entrance becomes `last`, an exit clears it.
pub fn note_built(last: &mut Option<(String, [i64; 2], u8)>, entity: &str, tile: [i64; 2], dir: u8, exit: bool) {
    *last = (!exit).then(|| (entity.to_string(), tile, dir % 4));
}

/// Pipes: looking from `tile` towards dir + 2 (its underground side) up to `max` tiles, the nearest
/// pipe-to-ground of the hand's name; Some(distance) when it faces dir + 2 (its underground side
/// points back here). `at` gives its dir (0..3).
pub fn pipe_partner(tile: [i64; 2], dir: u8, max: u32, at: impl Fn([i64; 2]) -> Option<u8>) -> Option<u32> {
    let back = (dir + 2) % 4;
    let (sx, sy) = STEP[back as usize];
    for k in 1..=max as i64 {
        let here = [tile[0] + k * sx, tile[1] + k * sy];
        if let Some(d) = at(here) {
            return (d % 4 == back).then_some(k as u32);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Belts on a map by tile: (is exit, dir).
    fn belts(list: &[([i64; 2], bool, u8)]) -> impl Fn([i64; 2]) -> Option<(bool, u8)> {
        let map: HashMap<[i64; 2], (bool, u8)> = list.iter().map(|&(t, e, d)| (t, (e, d))).collect();
        move |t| map.get(&t).copied()
    }

    /// Pipes on a map by tile: dir.
    fn pipes(list: &[([i64; 2], u8)]) -> impl Fn([i64; 2]) -> Option<u8> {
        let map: HashMap<[i64; 2], u8> = list.iter().copied().collect();
        move |t| map.get(&t).copied()
    }

    #[test]
    fn an_entrance_behind_a_belt_facing_the_same_way_is_its_partner() {
        // Belts east from [10, 0]: an entrance east at [7, 0] is 3 tiles back.
        let at = belts(&[([7, 0], false, 1)]);
        assert_eq!(belt_partner([10, 0], 1, 5, at), Some(3));
    }

    #[test]
    fn an_exit_behind_is_no_partner() {
        let at = belts(&[([7, 0], true, 1)]);
        assert_eq!(belt_partner([10, 0], 1, 5, at), None);
    }

    #[test]
    fn belts_facing_another_way_are_skipped() {
        // A north entrance at [8, 0] is skipped; the east one at [6, 0] is 4 back.
        let at = belts(&[([8, 0], false, 0), ([6, 0], false, 1)]);
        assert_eq!(belt_partner([10, 0], 1, 5, at), Some(4));
    }

    #[test]
    fn an_entrance_beyond_the_max_distance_is_no_partner() {
        // 6 tiles back, with a max of 5.
        let at = belts(&[([4, 0], false, 1)]);
        assert_eq!(belt_partner([10, 0], 1, 5, at), None);
    }

    #[test]
    fn behind_steps_k_tiles_against_the_direction() {
        assert_eq!(behind([2, -1], 1, 3), [-1, -1]);
        assert_eq!(behind([0, 0], 0, 2), [0, 2]);
        assert_eq!(behind([0, 0], 3, 1), [1, 0]);
    }

    #[test]
    fn only_the_entrance_just_placed_pairs() {
        let last = ("ub".to_string(), [-1, -1], 1);
        assert_eq!(just_placed_partner(Some(3), "ub", [2, -1], 1, Some(&last)), Some(3));
        // An entrance already on the map is ignored.
        assert_eq!(just_placed_partner(Some(3), "ub", [2, -1], 1, None), None);
        // Another entrance, nearer, is not the one just placed.
        assert_eq!(just_placed_partner(Some(2), "ub", [2, -1], 1, Some(&last)), None);
        // Another kind of underground.
        assert_eq!(just_placed_partner(Some(3), "fast-ub", [2, -1], 1, Some(&last)), None);
        assert_eq!(just_placed_partner(None, "ub", [2, -1], 1, Some(&last)), None);
        // The entrance faces another way.
        let other = ("ub".to_string(), [-1, -1], 3);
        assert_eq!(just_placed_partner(Some(3), "ub", [2, -1], 1, Some(&other)), None);
    }

    #[test]
    fn note_built_keeps_only_the_last_entrance() {
        let mut last = None;
        note_built(&mut last, "ub", [4, 0], 1, false);
        assert_eq!(last, Some(("ub".to_string(), [4, 0], 1)));
        note_built(&mut last, "ub", [8, 0], 1, true);
        assert_eq!(last, None);
        note_built(&mut last, "ub", [4, 0], 5, false);
        assert_eq!(last, Some(("ub".to_string(), [4, 0], 1)));
    }

    #[test]
    fn a_pipe_facing_back_within_reach_is_the_partner() {
        // Pipes north from [0, 0]: one facing south at [0, 4] is 4 tiles south.
        let at = pipes(&[([0, 4], 2)]);
        assert_eq!(pipe_partner([0, 0], 0, 10, at), Some(4));
    }

    #[test]
    fn the_nearest_pipe_decides() {
        // The one facing north at [0, 3] is nearer than the one facing south at [0, 6].
        let at = pipes(&[([0, 3], 0), ([0, 6], 2)]);
        assert_eq!(pipe_partner([0, 0], 0, 10, at), None);
    }
}
