//! Which copper wires to draw between the poles in view, and where each one hangs from.
//!
//! A wire joins two poles when either lists the other among its copper wire targets. Each pole
//! turns its picture to face its wires (`PoleWires::facing`), and each wire starts and ends at the
//! wire ends of those facings. Pure: the game loop draws what this returns.

use std::collections::{BTreeSet, HashMap};

use unleashed_assets::PoleWires;

/// A pole in view: its unit number, position (tiles), copper wire ends, and the unit numbers
/// its copper wires go to.
pub struct PoleAt<'a> {
    pub unit: u64,
    pub pos: [f64; 2],
    pub ends: &'a PoleWires,
    pub copper: &'a [u64],
}

/// One wire to draw: where it joins each pole, and where its shadow does (tiles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireSpan {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub shadow_a: [f64; 2],
    pub shadow_b: [f64; 2],
}

/// Index of each pole in `poles`, by unit number.
fn by_unit(poles: &[PoleAt]) -> HashMap<u64, usize> {
    poles.iter().enumerate().map(|(i, p)| (p.unit, i)).collect()
}

/// The pairs of poles in `poles` joined by a wire, each once, as (lower unit, higher unit).
/// Sorted, so the order is stable.
fn joined_pairs(poles: &[PoleAt]) -> BTreeSet<(u64, u64)> {
    let units = by_unit(poles);
    let mut pairs = BTreeSet::new();
    for p in poles {
        for &other in p.copper {
            if other != p.unit && units.contains_key(&other) {
                pairs.insert((p.unit.min(other), p.unit.max(other)));
            }
        }
    }
    pairs
}

/// Each pole's facing (an index into its `ends`), by unit number.
pub fn facings(poles: &[PoleAt]) -> HashMap<u64, usize> {
    let units = by_unit(poles);
    // The directions from each pole to the poles it's joined with.
    let mut dirs: HashMap<u64, Vec<[f64; 2]>> = HashMap::new();
    for (lo, hi) in joined_pairs(poles) {
        let (a, b) = (&poles[units[&lo]], &poles[units[&hi]]);
        dirs.entry(lo).or_default().push([b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]]);
        dirs.entry(hi).or_default().push([a.pos[0] - b.pos[0], a.pos[1] - b.pos[1]]);
    }
    poles.iter().map(|p| (p.unit, p.ends.facing(dirs.get(&p.unit).into_iter().flatten().copied()))).collect()
}

/// The wires between poles in `poles`, each once.
pub fn spans(poles: &[PoleAt], facings: &HashMap<u64, usize>) -> Vec<WireSpan> {
    let units = by_unit(poles);
    // A pole's wire end and shadow end (tiles), for its facing.
    // `None` for a pole without any wire ends.
    let ends = |unit: u64| {
        let p = &poles[units[&unit]];
        let i = facings.get(&unit).copied().unwrap_or(0);
        let end = p.ends.ends.get(i).or(p.ends.ends.first())?;
        let at = |o: [f32; 2]| [p.pos[0] + o[0] as f64, p.pos[1] + o[1] as f64];
        Some((at(end.wire), at(end.shadow)))
    };
    joined_pairs(poles)
        .into_iter()
        .filter_map(|(lo, hi)| {
            let ((a, shadow_a), (b, shadow_b)) = (ends(lo)?, ends(hi)?);
            Some(WireSpan { a, b, shadow_a, shadow_b })
        })
        .collect()
}

/// The 16-way direction that picks picture `facing` of `count` (pictures with a
/// `direction_count` are chosen by direction: `round(dir16 / 16 * count) % count`).
pub fn facing_dir16(facing: usize, count: usize) -> u8 {
    (facing as f64 * 16.0 / count.max(1) as f64).round() as u8
}

#[cfg(test)]
mod tests {
    use unleashed_assets::wires::WireEnd;

    use super::*;

    /// Four ends, each with its own wire offset (`[i, -2.5]` for end `i`), so a test can tell
    /// which end a span used.
    fn wire_ends() -> PoleWires {
        let ends = (0..4).map(|i| WireEnd { wire: [i as f32, -2.5], shadow: [2.0, 0.0] }).collect();
        PoleWires { ends }
    }

    fn pole<'a>(unit: u64, pos: [f64; 2], ends: &'a PoleWires, copper: &'a [u64]) -> PoleAt<'a> {
        PoleAt { unit, pos, ends, copper }
    }

    #[test]
    fn one_span_from_one_side_listing() {
        let ends = wire_ends();
        let (c1, c2): (&[u64], &[u64]) = (&[2], &[]);
        let poles = [pole(1, [0.0, 0.0], &ends, c1), pole(2, [5.0, 0.0], &ends, c2)];
        let spans = spans(&poles, &facings(&poles));
        assert_eq!(spans.len(), 1);
        // Both poles face east-west, so they use end 2's offsets.
        let s = spans[0];
        assert_eq!(s.a, [2.0, -2.5]);
        assert_eq!(s.b, [7.0, -2.5]);
        assert_eq!(s.shadow_a, [2.0, 0.0]);
        assert_eq!(s.shadow_b, [7.0, 0.0]);
    }

    #[test]
    fn missing_facing_uses_end_zero() {
        let ends = wire_ends();
        let (c1, c2): (&[u64], &[u64]) = (&[2], &[]);
        let poles = [pole(1, [0.0, 0.0], &ends, c1), pole(2, [5.0, 0.0], &ends, c2)];
        let spans = spans(&poles, &HashMap::new());
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].a, [0.0, -2.5]);
        assert_eq!(spans[0].b, [5.0, -2.5]);
    }

    #[test]
    fn a_pole_listing_itself_makes_no_span() {
        let ends = wire_ends();
        let c1: &[u64] = &[1];
        let poles = [pole(1, [0.0, 0.0], &ends, c1)];
        assert!(spans(&poles, &facings(&poles)).is_empty());
    }

    #[test]
    fn no_poles_give_no_spans_or_facings() {
        assert!(spans(&[], &HashMap::new()).is_empty());
        assert!(facings(&[]).is_empty());
    }

    #[test]
    fn pole_without_ends_makes_no_span() {
        let ends = wire_ends();
        let no_ends = PoleWires { ends: Vec::new() };
        let (c1, c2): (&[u64], &[u64]) = (&[2], &[]);
        let poles = [pole(1, [0.0, 0.0], &ends, c1), pole(2, [5.0, 0.0], &no_ends, c2)];
        let f = facings(&poles);
        assert_eq!(f[&2], 0);
        assert!(spans(&poles, &f).is_empty());
    }

    #[test]
    fn listing_each_other_is_one_span() {
        let ends = wire_ends();
        let (c1, c2): (&[u64], &[u64]) = (&[2], &[1]);
        let poles = [pole(1, [0.0, 0.0], &ends, c1), pole(2, [5.0, 0.0], &ends, c2)];
        assert_eq!(spans(&poles, &facings(&poles)).len(), 1);
    }

    #[test]
    fn a_preview_pole_wires_to_the_units_its_answer_lists() {
        let ends = wire_ends();
        // The preview (unit u64::MAX, as the game draws the hand's pole) lists poles 1 and 2; neither
        // real pole lists anything.
        let preview: &[u64] = &[1, 2];
        let (none, none2): (&[u64], &[u64]) = (&[], &[]);
        let poles = [
            pole(u64::MAX, [10.0, 0.0], &ends, preview),
            pole(1, [0.0, 0.0], &ends, none),
            pole(2, [20.0, 0.0], &ends, none2),
        ];
        let spans = spans(&poles, &facings(&poles));
        assert_eq!(spans.len(), 2, "one wire to each real pole");
    }

    #[test]
    fn unknown_targets_make_no_span() {
        let ends = wire_ends();
        let (c1, c2): (&[u64], &[u64]) = (&[3], &[]);
        let poles = [pole(1, [0.0, 0.0], &ends, c1), pole(2, [5.0, 0.0], &ends, c2)];
        assert!(spans(&poles, &facings(&poles)).is_empty());
    }

    #[test]
    fn lower_unit_is_a() {
        let ends = wire_ends();
        let (c7, c3): (&[u64], &[u64]) = (&[3], &[]);
        let poles = [pole(7, [0.0, 0.0], &ends, c7), pole(3, [5.0, 0.0], &ends, c3)];
        let spans = spans(&poles, &facings(&poles));
        assert_eq!(spans.len(), 1);
        // Both face east-west, so the ends are end 2's offsets.
        assert_eq!(spans[0].a, [7.0, -2.5]);
        assert_eq!(spans[0].b, [2.0, -2.5]);
    }

    #[test]
    fn facings_follow_the_wires() {
        let ends = wire_ends();
        // East-west wire between 1 and 2; north-south wire between 4 and 5; 9 has none.
        let poles = [
            pole(1, [0.0, 0.0], &ends, &[2]),
            pole(2, [5.0, 0.0], &ends, &[]),
            pole(4, [20.0, 0.0], &ends, &[5]),
            pole(5, [20.0, 5.0], &ends, &[]),
            pole(9, [40.0, 40.0], &ends, &[]),
        ];
        let f = facings(&poles);
        assert_eq!(f[&1], 2);
        assert_eq!(f[&2], 2);
        assert_eq!(f[&4], 0);
        assert_eq!(f[&5], 0);
        assert_eq!(f[&9], 0);
    }

    #[test]
    fn facing_dir16_picks_pictures_by_direction() {
        for f in 0..4 {
            assert_eq!(facing_dir16(f, 4), 4 * f as u8);
        }
        assert_eq!(facing_dir16(0, 0), 0);
        for count in 1..=16 {
            for f in 0..count {
                let dir = facing_dir16(f, count);
                assert_eq!(((dir as f32 / 16.0 * count as f32).round() as usize) % count, f, "{f} of {count}");
            }
        }
    }
}
