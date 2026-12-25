//! The health bar under a damaged building: a row of square pips, lit by the building's health. The game
//! makes the row as many pips as its selection box is wide, 7 px of 32 px a tile each.

/// A pip's side in tiles: 7 px of a 32 px tile, at every zoom.
pub const PIP: f64 = 7.0 / 32.0;

/// One pip of a health bar: lit in a colour, or grey when the health doesn't reach it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pip {
    Green,
    Yellow,
    Red,
    Grey,
}

/// Where a health bar goes under a selection box `[x1, y1, x2, y2]` (tiles): its bottom left corner and its
/// width. The bar hangs under the box, so its corner is the box's bottom left.
pub fn corner_and_width(b: [f64; 4]) -> ((f64, f64), f64) {
    ((b[0], b[3]), b[2] - b[0])
}

/// The pips of a bar `width` tiles wide for a health `ratio` (0 to 1). The number of pips is how many fit in
/// the width; `floor(ratio * pips)` of them, from the left, are lit, in green from `thresholds[1]` up, yellow
/// from `thresholds[0]` up and red below. The rest are grey.
pub fn pips(width: f64, ratio: f32, thresholds: [f32; 2]) -> Vec<Pip> {
    let count = (width / PIP + 1e-6).floor().max(0.0) as usize;
    let ratio = ratio.clamp(0.0, 1.0);
    let lit = ((ratio * count as f32 + 1e-4).floor().max(0.0) as usize).min(count);
    let colour = if ratio >= thresholds[1] {
        Pip::Green
    } else if ratio >= thresholds[0] {
        Pip::Yellow
    } else {
        Pip::Red
    };
    (0..count).map(|i| if i < lit { colour } else { Pip::Grey }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const THRESHOLDS: [f32; 2] = [1.0 / 3.0, 2.0 / 3.0];

    /// How many pips a bar of `width` tiles has, and how many are lit at `ratio`.
    fn counts(width: f64, ratio: f32) -> (usize, usize) {
        let pips = pips(width, ratio, THRESHOLDS);
        (pips.len(), pips.iter().filter(|p| **p != Pip::Grey).count())
    }

    #[test]
    fn the_bar_hangs_under_the_box_bottom_left() {
        let ((x, y), width) = corner_and_width([0.6, 1.5, 1.4, 2.5]);
        assert!((x - 0.6).abs() < 1e-9 && (y - 2.5).abs() < 1e-9 && (width - 0.8).abs() < 1e-9);
    }

    #[test]
    fn the_character_bar_lights_as_the_game_does() {
        // The character's box is 0.8 tiles wide: three pips. Measured: 125 of 250 one yellow, 180 and 240 two
        // green, 60 and 20 none (all grey).
        let lit = |hp: f32| counts(0.8, hp / 250.0);
        assert_eq!(lit(125.0), (3, 1));
        assert_eq!(lit(180.0), (3, 2));
        assert_eq!(lit(240.0), (3, 2));
        assert_eq!(lit(60.0), (3, 0));
        assert_eq!(lit(20.0), (3, 0));
        assert_eq!(pips(0.8, 0.5, THRESHOLDS)[0], Pip::Yellow);
    }

    #[test]
    fn a_bar_has_as_many_pips_as_fit_its_width() {
        let widths = [1.0, 1.6, 3.0, 5.0, 1.8, 1.0, 0.8, 0.8, 3.0];
        let counts: Vec<usize> = widths.iter().map(|&w| pips(w, 1.0, THRESHOLDS).len()).collect();
        // Chest, furnace, assembling machine, refinery, splitter, the splitter turned, pole, inserter, steam engine.
        assert_eq!(counts, [4, 7, 13, 22, 8, 4, 3, 3, 13]);
    }

    #[test]
    fn a_chest_lights_floor_of_its_ratio_in_pips() {
        assert_eq!(counts(1.0, 0.99), (4, 3));
        assert_eq!(counts(1.0, 0.75), (4, 3));
        assert_eq!(counts(1.0, 0.67), (4, 2));
        assert_eq!(counts(1.0, 0.5), (4, 2));
        assert_eq!(counts(1.0, 0.34), (4, 1));
        assert_eq!(counts(1.0, 0.33), (4, 1));
        assert_eq!(counts(1.0, 0.1), (4, 0));
    }

    #[test]
    fn a_furnace_lights_floor_of_its_ratio_in_pips() {
        assert_eq!(counts(1.6, 0.95), (7, 6));
        assert_eq!(counts(1.6, 0.8), (7, 5));
        assert_eq!(counts(1.6, 0.6), (7, 4));
        assert_eq!(counts(1.6, 0.45), (7, 3));
        assert_eq!(counts(1.6, 0.2), (7, 1));
        assert_eq!(counts(1.6, 0.05), (7, 0));
    }

    #[test]
    fn the_lit_pips_take_the_colour_of_the_ratio() {
        let colour = |ratio: f32| pips(1.0, ratio, THRESHOLDS)[0];
        assert_eq!(colour(0.67), Pip::Green);
        assert_eq!(colour(0.66), Pip::Yellow);
        assert_eq!(colour(0.34), Pip::Yellow);
        assert_eq!(colour(0.33), Pip::Red);
    }

    #[test]
    fn the_lit_pips_come_first_and_the_rest_are_grey() {
        assert_eq!(pips(1.0, 0.5, THRESHOLDS), [Pip::Yellow, Pip::Yellow, Pip::Grey, Pip::Grey]);
        assert!(pips(0.1, 0.5, THRESHOLDS).is_empty(), "a width with no whole pip has none");
    }
}
