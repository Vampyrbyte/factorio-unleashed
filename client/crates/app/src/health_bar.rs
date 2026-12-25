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
