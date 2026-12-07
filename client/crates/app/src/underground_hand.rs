//! Which underground the hand's one would pair with: an underground belt's exit for an entrance behind
//! it, and a pipe-to-ground's partner facing back at it. The bridge pairs them the same way (its
//! `underground_type`), so the preview can show the gap the game would show.

use crate::belts::STEP;

/// Belts: looking back from `tile` against `dir` (0 north .. 3 west) up to `max` tiles, the nearest
/// underground of the hand's name facing `dir` (`at` gives (is exit, dir 0..3) of one on a tile).
/// Some(distance) when it is an entrance (the preview is its exit); None otherwise.
pub fn belt_partner(tile: [i64; 2], dir: u8, max: u32, at: impl Fn([i64; 2]) -> Option<(bool, u8)>) -> Option<u32> {
    let (sx, sy) = STEP[dir as usize % 4];
    for k in 1..=max as i64 {
        let here = [tile[0] - k * sx, tile[1] - k * sy];
        if let Some((exit, d)) = at(here)
            && d == dir % 4
        {
            return (!exit).then_some(k as u32);
        }
    }
    None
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
