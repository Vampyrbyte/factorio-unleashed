//! The floor brush: the square of tiles a floor laid (or taken up) by the hand covers, and what the floor
//! can do on each of them. Pure: the game's state comes in as arguments.

use unleashed_protocol::FloorItem;

/// The largest brush, in tiles a side (the bridge's limit).
pub const MAX_BRUSH: u32 = 32;

/// The brush one size larger (`larger`) or smaller, kept in 1..=MAX_BRUSH.
pub fn resized(n: u32, larger: bool) -> u32 {
    if larger { (n + 1).min(MAX_BRUSH) } else { n.saturating_sub(1).max(1) }
}

/// The brush's north-west tile for the cursor at `at` (tiles), as the bridge's `M.brush` has it. An odd
/// size centres on the tile under the cursor; an even one on the tile corner nearest it.
pub fn origin(at: [f64; 2], n: u32) -> [i64; 2] {
    at.map(|v| {
        if n % 2 == 1 { v.floor() as i64 - i64::from(n - 1) / 2 } else { (v + 0.5).floor() as i64 - i64::from(n) / 2 }
    })
}

/// The same point as `centre`, in tiles: where a cursor gives the brush `origin` (see `origin`).
pub fn centre_at(origin: [i64; 2], n: u32) -> [f64; 2] {
    centre(origin, n).map(|v| v as f64 / 256.0)
}

/// The point to send for a brush with its north-west tile at `origin`: its centre, in 1/256 tile. For an
/// odd size that is the middle tile's centre; for an even one, a tile corner.
pub fn centre(origin: [i64; 2], n: u32) -> [i64; 2] {
    origin.map(|o| o * 256 + i64::from(n) * 128)
}

/// What a floor can do on one tile of the brush.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorVerdict {
    /// The floor can go there.
    Buildable,
    /// The tile can't take the floor (water, or a tile the floor can't lie on).
    Blocked,
    /// The floor could go there, but the tile is out of reach.
    TooFar,
    /// The tile already has this floor.
    Same,
}

/// What `floor` (laying its tile `tile`) can do on a tile with id `id` and name `name`, whose centre is
/// `distance` tiles from the character (None: no character), with `reach`.
pub fn verdict(floor: &FloorItem, tile: &str, id: u32, name: &str, distance: Option<f64>, reach: f64) -> FloorVerdict {
    if name == tile {
        return FloorVerdict::Same;
    }
    // `on` leaves out the item's first tile, so the other tile of a turned hazard concrete lies on it.
    let over_first = name == floor.tile && tile != floor.tile;
    if !floor.on.contains(&id) && !over_first {
        return FloorVerdict::Blocked;
    }
    if distance.is_some_and(|d| d > reach) {
        return FloorVerdict::TooFar;
    }
    FloorVerdict::Buildable
}

/// The brushes from `last` to `now` (north-west tiles), so that a fast drag leaves no gap: `now` is the
/// last, `last` is not among them, and they are at most `max(1, n / 2)` tiles apart on either axis.
pub fn path(last: [i64; 2], now: [i64; 2], n: u32) -> Vec<[i64; 2]> {
    let step = i64::from((n / 2).max(1));
    let d = [now[0] - last[0], now[1] - last[1]];
    let far = d[0].abs().max(d[1].abs());
    let k = (far + step - 1) / step;
    (1..=k).map(|i| [0, 1].map(|a| last[a] + (d[a] * i).div_euclid(k))).collect()
}

/// The brushes a held build key lays at this frame. Nothing when `laying` is false (ghost builds, or the
/// inventory has none of the item). A press lays `now` whatever the tiles are. Held on, it lays each brush of
/// the drag from `last` (the brush laid before; None when the floor came into the hand while the key was
/// down, so nothing) for which `buildable` says some tile is buildable.
pub fn laid(
    last: Option<[i64; 2]>,
    now: [i64; 2],
    n: u32,
    pressed: bool,
    laying: bool,
    mut buildable: impl FnMut([i64; 2]) -> bool,
) -> Vec<[i64; 2]> {
    match (pressed, last) {
        _ if !laying => Vec::new(),
        (true, _) => vec![now],
        (false, Some(last)) => path(last, now, n).into_iter().filter(|&brush| buildable(brush)).collect(),
        (false, None) => Vec::new(),
    }
}

/// The brushes a held mine key takes up at this frame: `now` at once, then each brush of the drag from `last`
/// (the brush taken up before, None at the start).
pub fn mined(last: Option<[i64; 2]>, now: [i64; 2], n: u32) -> Vec<[i64; 2]> {
    match last {
        Some(last) => path(last, now, n),
        None => vec![now],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concrete() -> FloorItem {
        FloorItem { item: "concrete".into(), tile: "concrete".into(), other: None, on: vec![3, 7] }
    }

    fn hazard() -> FloorItem {
        FloorItem {
            item: "hazard-concrete-left".into(),
            tile: "hazard-concrete-left".into(),
            other: Some("hazard-concrete-right".into()),
            on: vec![4],
        }
    }

    #[test]
    fn the_size_steps_by_one_within_the_limits() {
        assert_eq!(resized(2, true), 3);
        assert_eq!(resized(3, false), 2);
        assert_eq!(resized(31, true), MAX_BRUSH);
        assert_eq!(resized(MAX_BRUSH, true), MAX_BRUSH);
        assert_eq!(resized(2, false), 1);
        assert_eq!(resized(1, false), 1);
    }

    #[test]
    fn origin_of_each_size_follows_the_bridge() {
        // The measured cursor: 2 by 2 covers x -198 to -196 and y -283 to -281.
        assert_eq!(origin([-197.5, -282.5], 2), [-198, -283]);
        assert_eq!(origin([0.2, -0.7], 1), [0, -1]);
        assert_eq!(origin([0.5, 10.9], 3), [-1, 9]);
        assert_eq!(origin([0.0, 0.0], 2), [-1, -1]);
        assert_eq!(origin([3.4, -3.6], 4), [1, -6]);
    }

    #[test]
    fn the_centre_is_the_middle_of_the_brush() {
        // 2 by 2 from -198, -283: its middle is the corner at -197, -282.
        assert_eq!(centre([-198, -283], 2), [-197 * 256, -282 * 256]);
        // 1 by 1 is its tile's centre.
        assert_eq!(centre([3, -2], 1), [3 * 256 + 128, -2 * 256 + 128]);
    }

    #[test]
    fn the_centre_gives_back_the_origin() {
        for n in 1..=5 {
            for o in [[-40, 7], [0, -1], [12, 0]] {
                assert_eq!(origin(centre_at(o, n), n), o, "n {n}, origin {o:?}");
            }
        }
        assert_eq!(centre_at([-198, -283], 2), [-197.0, -282.0]);
    }

    #[test]
    fn a_tile_with_the_floor_is_the_same() {
        assert_eq!(verdict(&concrete(), "concrete", 99, "concrete", Some(1.0), 11.5), FloorVerdict::Same);
    }

    #[test]
    fn the_verdict_follows_the_tile_ids_and_the_reach() {
        let c = concrete();
        assert_eq!(verdict(&c, "concrete", 5, "grass-1", Some(1.0), 11.5), FloorVerdict::Blocked);
        assert_eq!(verdict(&c, "concrete", 3, "grass-1", Some(12.0), 11.5), FloorVerdict::TooFar);
        assert_eq!(verdict(&c, "concrete", 3, "grass-1", Some(11.5), 11.5), FloorVerdict::Buildable);
        // No character: nothing is out of reach.
        assert_eq!(verdict(&c, "concrete", 3, "grass-1", None, 11.5), FloorVerdict::Buildable);
    }

    #[test]
    fn a_turned_hazard_concrete_lies_over_the_unturned_one() {
        let h = hazard();
        // The turned tile over the unturned one: its ground's name is the item's first tile, not in `on`.
        assert_eq!(
            verdict(&h, "hazard-concrete-right", 9, "hazard-concrete-left", Some(1.0), 11.5),
            FloorVerdict::Buildable
        );
        // The unturned tile over the same ground: already there.
        assert_eq!(verdict(&h, "hazard-concrete-left", 9, "hazard-concrete-left", Some(1.0), 11.5), FloorVerdict::Same);
        // Any other ground the first tile can't go on stays blocked.
        assert_eq!(verdict(&h, "hazard-concrete-left", 9, "water", Some(1.0), 11.5), FloorVerdict::Blocked);
        // The other tile over its own ground: in `on`.
        assert_eq!(
            verdict(&h, "hazard-concrete-left", 4, "hazard-concrete-right", Some(1.0), 11.5),
            FloorVerdict::Buildable
        );
    }

    #[test]
    fn one_step_is_the_brush_itself() {
        assert_eq!(path([0, 0], [1, 0], 2), vec![[1, 0]]);
    }

    #[test]
    fn no_move_gives_nothing() {
        assert!(path([4, -2], [4, -2], 3).is_empty());
    }

    #[test]
    fn a_long_diagonal_is_cut_into_steps_of_half_the_brush() {
        // 4 by 4: steps of 2 tiles, so six tiles along the major axis make three brushes.
        assert_eq!(path([0, 0], [6, 3], 4), vec![[2, 1], [4, 2], [6, 3]]);
    }

    #[test]
    fn a_small_brush_moves_a_tile_at_a_time() {
        assert_eq!(path([0, 0], [10, 1], 2), (1..=10).map(|x| [x, if x == 10 { 1 } else { 0 }]).collect::<Vec<_>>());
        assert_eq!(path([0, 0], [-3, 0], 1), vec![[-1, 0], [-2, 0], [-3, 0]]);
    }

    #[test]
    fn a_press_lays_its_brush_whatever_the_tiles_are() {
        assert_eq!(laid(None, [4, 5], 2, true, true, |_| false), vec![[4, 5]]);
        assert_eq!(laid(Some([0, 0]), [4, 5], 2, true, true, |_| false), vec![[4, 5]]);
    }

    #[test]
    fn a_held_drag_lays_only_the_brushes_with_a_buildable_tile() {
        // The brushes of the drag are [1,0] to [4,0]; only those from x 3 have a buildable tile.
        let buildable = |brush: [i64; 2]| brush[0] >= 3;
        assert_eq!(laid(Some([0, 0]), [4, 0], 2, false, true, buildable), vec![[3, 0], [4, 0]]);
        assert!(laid(Some([0, 0]), [4, 0], 2, false, true, |_| false).is_empty(), "none buildable: nothing");
        assert_eq!(laid(Some([0, 0]), [2, 0], 2, false, true, |_| true), vec![[1, 0], [2, 0]]);
        assert!(laid(None, [2, 0], 2, false, true, |_| true).is_empty(), "a floor that came in mid-hold: nothing");
        assert!(laid(Some([2, 0]), [2, 0], 2, false, true, |_| true).is_empty(), "no move: nothing");
    }

    #[test]
    fn nothing_is_laid_when_not_laying_even_on_a_press() {
        // Ghost builds, or none of the item in the inventory: the drag still follows, but nothing is sent.
        assert!(laid(None, [4, 5], 2, true, false, |_| true).is_empty());
        assert!(laid(Some([0, 0]), [4, 0], 2, false, false, |_| true).is_empty());
    }

    #[test]
    fn mining_takes_up_the_brush_at_once_then_along_the_drag() {
        assert_eq!(mined(None, [-3, 1], 4), vec![[-3, 1]]);
        assert_eq!(mined(Some([-3, 1]), [-3, 1], 4), Vec::<[i64; 2]>::new());
        assert_eq!(mined(Some([-3, 1]), [-7, 1], 4), vec![[-5, 1], [-7, 1]]);
    }

    #[test]
    fn a_short_move_of_a_big_brush_is_one_brush() {
        assert_eq!(path([0, 0], [3, 0], 8), vec![[3, 0]]);
    }
}
