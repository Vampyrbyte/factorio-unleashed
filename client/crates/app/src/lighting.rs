//! What the night looks like, from the world: which lamps are lit (and their colour), the time of
//! day and darkness to draw, and the night tint. A lamp is lit when it's powered and either Always
//! on or dark enough; the live `st` state beats the lamp's hint in the entity records.

use unleashed_world::{LampHint, World};

/// A lit lamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LitLamp {
    /// 0-1 RGB; None for plain white.
    pub colour: Option<[f32; 3]>,
}

/// Whether the lamp `unit` is lit, and how. `darkness_on` / `darkness_off`: its prototype's.
pub fn lamp_light(
    world: &World,
    unit: u64,
    hint: Option<&LampHint>,
    darkness: f32,
    darkness_on: f32,
    darkness_off: f32,
) -> Option<LitLamp> {
    let (powered, always_on, colour) = match world.states.get(&unit) {
        Some(&state) => (state == 1, world.always_on.contains(&unit), world.lamp_colours.get(&unit).copied()),
        None => {
            let h = hint?;
            (true, h.always_on, h.colour)
        }
    };
    // Between the two thresholds a lamp keeps its state; this picks the middle.
    let lit = powered && (always_on || darkness >= (darkness_on + darkness_off) / 2.0);
    lit.then_some(LitLamp { colour })
}

/// The time of day and darkness to draw: `daytime` given (`--daytime`) gives it, and the surface's
/// cycle's darkness at it; else the bridge's latest `sky`; else noon (0, 0).
pub fn sky_now(world: &World, daytime: Option<f32>) -> (f32, f32) {
    if let Some(d) = daytime {
        return (d, world.day.darkness(d));
    }
    match world.sky {
        Some(sky) => (sky.daytime, sky.darkness),
        None => (0.0, 0.0),
    }
}

/// The night tint. `lut`: the night table's tint and its weight now; without one, grey `1 - darkness`.
pub fn tint(darkness: f32, lut: Option<([f32; 3], f32)>) -> [f32; 3] {
    match lut {
        Some((t, w)) => t.map(|c| 1.0 + (c - 1.0) * w),
        None => [1.0 - darkness; 3],
    }
}

#[cfg(test)]
mod tests {
    use unleashed_protocol::Sky;

    use super::*;

    /// The lamp thresholds the tests use (the middle is 0.4).
    const ON: f32 = 0.5;
    const OFF: f32 = 0.3;

    #[test]
    fn nothing_known_means_not_lit() {
        assert_eq!(lamp_light(&World::default(), 7, None, 0.9, ON, OFF), None);
    }

    #[test]
    fn plain_hint_is_lit_in_the_dark_only() {
        let hint = LampHint { always_on: false, colour: None };
        let w = World::default();
        assert_eq!(lamp_light(&w, 7, Some(&hint), 0.85, ON, OFF), Some(LitLamp { colour: None }));
        assert_eq!(lamp_light(&w, 7, Some(&hint), 0.2, ON, OFF), None);
    }

    #[test]
    fn hint_gives_its_colour_and_always_on_lights_by_day() {
        let c = [1.0, 0.5, 0.0];
        let hint = LampHint { always_on: true, colour: Some(c) };
        assert_eq!(lamp_light(&World::default(), 7, Some(&hint), 0.0, ON, OFF), Some(LitLamp { colour: Some(c) }));
    }

    #[test]
    fn live_state_overrides_the_hint() {
        let hint = LampHint { always_on: true, colour: Some([1.0, 0.0, 0.0]) };
        let mut w = World::default();
        w.states.insert(7, 0);
        assert_eq!(lamp_light(&w, 7, Some(&hint), 0.9, ON, OFF), None);
    }

    #[test]
    fn live_state_gives_the_lamp_colour() {
        let mut w = World::default();
        w.states.insert(7, 1);
        w.lamp_colours.insert(7, [1.0, 0.0, 0.0]);
        assert_eq!(lamp_light(&w, 7, None, 0.5, ON, OFF), Some(LitLamp { colour: Some([1.0, 0.0, 0.0]) }));
        // Between the thresholds (0.4 is the middle) it stays unlit.
        assert_eq!(lamp_light(&w, 7, None, 0.3, ON, OFF), None);
    }

    #[test]
    fn live_always_on_lights_by_day() {
        let mut w = World::default();
        w.states.insert(7, 1);
        w.lamp_colours.insert(7, [1.0, 0.0, 0.0]);
        w.always_on.insert(7);
        assert_eq!(lamp_light(&w, 7, None, 0.0, ON, OFF), Some(LitLamp { colour: Some([1.0, 0.0, 0.0]) }));
    }

    #[test]
    fn sky_now_defaults_to_noon() {
        assert_eq!(sky_now(&World::default(), None), (0.0, 0.0));
    }

    #[test]
    fn sky_now_takes_a_given_daytime_with_its_darkness() {
        let (d, dark) = sky_now(&World::default(), Some(0.5));
        assert!((d - 0.5).abs() < 1e-5);
        assert!((dark - 0.85).abs() < 1e-5);
    }

    #[test]
    fn sky_now_takes_the_bridges_sky() {
        let mut w = World::default();
        w.sky = Some(Sky { daytime: 0.3, darkness: 0.4 });
        assert_eq!(sky_now(&w, None), (0.3, 0.4));
    }

    #[test]
    fn tint_with_a_full_weight_table_is_the_table() {
        let t = tint(0.85, Some(([0.2, 0.3, 0.4], 1.0)));
        for (a, b) in t.iter().zip([0.2, 0.3, 0.4]) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn tint_blends_by_weight() {
        let t = tint(0.85, Some(([0.2, 0.3, 0.4], 0.5)));
        for (a, b) in t.iter().zip([0.6, 0.65, 0.7]) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn tint_without_a_table_is_grey() {
        let t = tint(0.85, None);
        for c in t {
            assert!((c - 0.15).abs() < 1e-6);
        }
        assert_eq!(tint(0.0, None), [1.0; 3]);
    }
}
