//! `--input-script`: a script of named controls and mouse positions that the client plays itself,
//! for automated play tests. The controls are the user's own keybinds (from their `config.ini`), so
//! a script presses what a player with those keybinds would press. Nothing here is game logic: the
//! script only says which controls go down and up, and where the mouse is.
//!
//! The file is JSON: `{"steps": [...]}`, where each step is one of `{"wait_ms": N}`,
//! `{"press": NAME}`, `{"release": NAME}`, `{"tap": NAME}`, `{"mouse": [X, Y]}` (world tiles),
//! `{"mouse_stays": true}`, `{"shift": BOOL}`, `{"quickbar": N}` (the mouse over slot N, 1 to 10, of the quickbar's
//! top row), `{"click": BUTTON}` (BUTTON is `left`, `right` or `middle`), `{"shot": "NAME.png"}` and `{"exit": true}`.
//!
//! `shot` writes the frame drawn next, as `NAME.png` in the script's folder. NAME is a plain file name ending
//! in `.png` (no folders), or the script is refused when it is read. The file is written in the background and
//! the client waits for the writes before it quits.

use std::fmt;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use winit::event::MouseButton;

use crate::keybinds::Control;

/// One step of a script.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Waits this long before the next step.
    Wait(Duration),
    /// Presses a control and holds it until a `Release`.
    Press(Control),
    /// Lets go of a control.
    Release(Control),
    /// Presses a control and lets go on the next frame.
    Tap(Control),
    /// Moves the mouse to this world position, in tiles, and keeps it there as the view moves.
    Mouse([f64; 2]),
    /// From now on the mouse keeps its place on the screen instead, as a player's does while zooming.
    MouseStays,
    /// Holds Shift (or lets it go) for the script's own input.
    Shift(bool),
    /// Puts the mouse over slot N (1 to 10) of the quickbar's top row, as a player's would be, until a `Mouse`.
    Quickbar(u32),
    /// Presses a mouse button and lets it go on the next frame, as a `Tap` does for a control.
    Click(MouseButton),
    /// Presses a mouse button. Handed out for a `Click`.
    MouseDown(MouseButton),
    /// Lets a mouse button go. Handed out for a `Click`, on the frame after its `MouseDown`.
    MouseUp(MouseButton),
    /// Writes the frame drawn next to the script, as this plain `.png` file name.
    Shot(String),
    /// Ends the client.
    Exit,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Wait(d) => write!(f, "wait {} ms", d.as_millis()),
            Step::Press(c) => write!(f, "press {}", c.name()),
            Step::Release(c) => write!(f, "release {}", c.name()),
            Step::Tap(c) => write!(f, "tap {}", c.name()),
            Step::Mouse([x, y]) => write!(f, "mouse {x},{y}"),
            Step::MouseStays => write!(f, "mouse stays"),
            Step::Shift(on) => write!(f, "shift {}", if *on { "on" } else { "off" }),
            Step::Quickbar(slot) => write!(f, "quickbar {slot}"),
            Step::Click(b) => write!(f, "click {}", button_name(*b)),
            Step::MouseDown(b) => write!(f, "press {} mouse button", button_name(*b)),
            Step::MouseUp(b) => write!(f, "release {} mouse button", button_name(*b)),
            Step::Shot(name) => write!(f, "shot {name}"),
            Step::Exit => write!(f, "exit"),
        }
    }
}

/// A mouse button's name in a script (`left`, `right` or `middle`).
fn button_name(b: MouseButton) -> &'static str {
    match b {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
        _ => "other",
    }
}

/// A parsed script, played a few steps at a time by `due`.
pub struct Script {
    steps: Vec<Step>,
    /// The index of the next step to hand out.
    next: usize,
    /// The time a wait ends, once a wait is reached.
    wait_until: Option<Instant>,
    /// The step that lets go of a tap or click, handed out on the next call.
    pending_release: Option<Step>,
}

impl Script {
    /// Parses `{"steps": [...]}`. An unknown control name or step shape is an error that names the
    /// step's index.
    pub fn parse(text: &str) -> Result<Script> {
        let root: Value = serde_json::from_str(text).context("the script isn't JSON")?;
        let list = root.get("steps").and_then(Value::as_array).context("the script needs a \"steps\" list")?;
        let steps = list
            .iter()
            .enumerate()
            .map(|(i, v)| parse_step(v).with_context(|| format!("step {i}")))
            .collect::<Result<Vec<_>>>()?;
        Ok(Script { steps, next: 0, wait_until: None, pending_release: None })
    }

    /// The steps to apply at `now`: each step from the next one up to (not including) a wait whose
    /// deadline hasn't come. A wait's deadline is set when the wait is reached. A `Tap(c)` is returned
    /// as `Press(c)`, and `Release(c)` is returned first on the following call; a `Click(b)` is likewise
    /// `MouseDown(b)`, then `MouseUp(b)`. Empty once all are done.
    pub fn due(&mut self, now: Instant) -> Vec<Step> {
        let mut out = Vec::new();
        if let Some(step) = self.pending_release.take() {
            out.push(step);
        }
        if let Some(until) = self.wait_until {
            if now < until {
                return out;
            }
            self.wait_until = None;
        }
        while let Some(step) = self.steps.get(self.next) {
            self.next += 1;
            match *step {
                Step::Wait(d) => {
                    self.wait_until = Some(now + d);
                    break;
                }
                Step::Tap(c) => {
                    out.push(Step::Press(c));
                    self.pending_release = Some(Step::Release(c));
                    break;
                }
                Step::Click(b) => {
                    out.push(Step::MouseDown(b));
                    self.pending_release = Some(Step::MouseUp(b));
                    break;
                }
                ref other => out.push(other.clone()),
            }
        }
        out
    }

    /// Whether every step has been handed out, with any wait and tap or click release finished.
    pub fn done(&self) -> bool {
        self.next >= self.steps.len() && self.pending_release.is_none() && self.wait_until.is_none()
    }
}

/// Reads one step: an object with one key.
fn parse_step(v: &Value) -> Result<Step> {
    let obj = v.as_object().context("a step is an object with one key")?;
    let mut pairs = obj.iter();
    let (Some((key, value)), None) = (pairs.next(), pairs.next()) else {
        bail!("a step has one key, such as {{\"press\": NAME}}");
    };
    let control = |value: &Value| -> Result<Control> {
        let name = value.as_str().with_context(|| format!("{key} needs a control name"))?;
        Control::from_name(name).with_context(|| format!("unknown control {name:?}"))
    };
    Ok(match key.as_str() {
        "wait_ms" => {
            let ms = value.as_u64().context("wait_ms needs a whole number of milliseconds")?;
            Step::Wait(Duration::from_millis(ms))
        }
        "press" => Step::Press(control(value)?),
        "release" => Step::Release(control(value)?),
        "tap" => Step::Tap(control(value)?),
        "mouse" => {
            let xy = value.as_array().filter(|a| a.len() == 2).context("mouse needs [X, Y]")?;
            let coord = |v: &Value| v.as_f64().context("mouse needs [X, Y] numbers");
            Step::Mouse([coord(&xy[0])?, coord(&xy[1])?])
        }
        "mouse_stays" => {
            if value.as_bool() != Some(true) {
                bail!("mouse_stays needs true");
            }
            Step::MouseStays
        }
        "shift" => Step::Shift(value.as_bool().context("shift needs true or false")?),
        "quickbar" => {
            let slot = value.as_u64().filter(|n| (1..=10).contains(n)).context("quickbar needs a slot from 1 to 10")?;
            Step::Quickbar(slot as u32)
        }
        "click" => {
            let name = value.as_str().context("click needs left, right or middle")?;
            Step::Click(match name {
                "left" => MouseButton::Left,
                "right" => MouseButton::Right,
                "middle" => MouseButton::Middle,
                _ => bail!("click needs left, right or middle, not {name:?}"),
            })
        }
        "shot" => Step::Shot(png_name(value)?),
        "exit" => {
            if value.as_bool() != Some(true) {
                bail!("exit needs true");
            }
            Step::Exit
        }
        other => bail!("unknown step {other:?}"),
    })
}

/// A screenshot's file name: a plain name ending in `.png`, with a stem, and no folders in it. Anything else is
/// refused when the script is read.
fn png_name(value: &Value) -> Result<String> {
    let name = value.as_str().context("shot needs a file name")?;
    let plain = !name.contains(['/', '\\']) && name.len() > ".png".len() && name.ends_with(".png") && name != "..";
    if !plain {
        bail!("shot needs a plain file name ending in .png (no folders), not {name:?}");
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_names_a_plain_png_file() {
        let script = Script::parse(r#"{"steps": [{"shot": "after-shot.png"}]}"#).unwrap();
        assert_eq!(script.steps, vec![Step::Shot("after-shot.png".into())]);
        assert_eq!(Step::Shot("a.png".into()).to_string(), "shot a.png");
    }

    #[test]
    fn a_shot_with_a_folder_or_another_name_is_refused() {
        for bad in ["sub/a.png", "..\\\\a.png", "/tmp/a.png", "a.jpg", "a", ".png", "", "..", "a.png.bak"] {
            let text = format!(r#"{{"steps": [{{"shot": "{bad}"}}]}}"#);
            let err = Script::parse(&text).err().unwrap_or_else(|| panic!("{bad:?} should be refused"));
            let message = format!("{err:#}");
            assert!(message.contains("step 0"), "{message}");
        }
        assert!(Script::parse(r#"{"steps": [{"shot": 3}]}"#).is_err(), "a number isn't a name");
    }

    #[test]
    fn parses_every_step_shape() {
        let script = Script::parse(
            r#"{"steps": [
                {"wait_ms": 250},
                {"press": "build"},
                {"release": "build"},
                {"tap": "rotate"},
                {"mouse": [1.5, -2]},
                {"mouse_stays": true},
                {"shift": true},
                {"exit": true}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Wait(Duration::from_millis(250)),
                Step::Press(Control::Build),
                Step::Release(Control::Build),
                Step::Tap(Control::Rotate),
                Step::Mouse([1.5, -2.0]),
                Step::MouseStays,
                Step::Shift(true),
                Step::Exit,
            ]
        );
    }

    #[test]
    fn an_unknown_control_names_its_step() {
        let err = Script::parse(r#"{"steps": [{"wait_ms": 5}, {"press": "nope"}]}"#).err().unwrap();
        let text = format!("{err:#}");
        assert!(text.contains("step 1"), "{text}");
        assert!(text.contains("nope"), "{text}");
    }

    #[test]
    fn a_malformed_script_is_an_error() {
        assert!(Script::parse("not json").is_err());
        assert!(Script::parse(r#"{"moves": []}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"press": "build", "release": "build"}]}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"mouse": [1]}]}"#).is_err());
        assert!(Script::parse(r#"{"steps": [{"jump": 1}]}"#).is_err());
    }

    #[test]
    fn due_hands_out_every_shot_before_a_wait() {
        let mut script =
            Script::parse(r#"{"steps": [{"shot": "a.png"}, {"shot": "b.png"}, {"wait_ms": 100}, {"shot": "c.png"}]}"#)
                .unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Shot("a.png".into()), Step::Shot("b.png".into())]);
        assert!(script.due(t0 + Duration::from_millis(50)).is_empty());
        assert_eq!(script.due(t0 + Duration::from_millis(100)), vec![Step::Shot("c.png".into())]);
        assert!(script.done());
    }

    #[test]
    fn due_stops_at_a_wait_until_its_deadline() {
        let mut script = Script::parse(
            r#"{"steps": [{"press": "build"}, {"mouse": [1.5, 2.5]}, {"wait_ms": 100}, {"press": "rotate"}]}"#,
        )
        .unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Press(Control::Build), Step::Mouse([1.5, 2.5])]);
        assert!(script.due(t0 + Duration::from_millis(50)).is_empty());
        assert_eq!(script.due(t0 + Duration::from_millis(100)), vec![Step::Press(Control::Rotate)]);
        assert!(script.done());
    }

    #[test]
    fn a_tap_is_a_press_then_a_release_on_the_next_call() {
        let mut script = Script::parse(r#"{"steps": [{"tap": "build"}, {"exit": true}]}"#).unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::Press(Control::Build)]);
        assert!(!script.done(), "the release is still to come");
        assert_eq!(script.due(t0), vec![Step::Release(Control::Build), Step::Exit]);
        assert!(script.done());
    }

    #[test]
    fn a_click_is_a_button_down_then_up_on_the_next_call() {
        let mut script = Script::parse(r#"{"steps": [{"click": "right"}, {"exit": true}]}"#).unwrap();
        let t0 = Instant::now();
        assert_eq!(script.due(t0), vec![Step::MouseDown(MouseButton::Right)]);
        assert!(!script.done(), "the release is still to come");
        assert_eq!(script.due(t0), vec![Step::MouseUp(MouseButton::Right), Step::Exit]);
        assert!(script.done());
    }

    #[test]
    fn a_quickbar_step_is_a_slot_from_1_to_10_and_a_click_a_known_button() {
        let script =
            Script::parse(r#"{"steps": [{"quickbar": 1}, {"quickbar": 10}, {"click": "left"}, {"click": "middle"}]}"#)
                .unwrap();
        assert_eq!(
            script.steps,
            vec![
                Step::Quickbar(1),
                Step::Quickbar(10),
                Step::Click(MouseButton::Left),
                Step::Click(MouseButton::Middle),
            ]
        );
        for bad in [r#"{"quickbar": 0}"#, r#"{"quickbar": 11}"#, r#"{"quickbar": "2"}"#, r#"{"quickbar": 1.5}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
        for bad in [r#"{"click": "back"}"#, r#"{"click": 1}"#] {
            let text = format!(r#"{{"steps": [{bad}]}}"#);
            assert!(Script::parse(&text).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn the_new_steps_read_as_the_log_names_them() {
        assert_eq!(Step::Quickbar(3).to_string(), "quickbar 3");
        assert_eq!(Step::Click(MouseButton::Left).to_string(), "click left");
        assert_eq!(Step::MouseDown(MouseButton::Middle).to_string(), "press middle mouse button");
        assert_eq!(Step::MouseUp(MouseButton::Right).to_string(), "release right mouse button");
    }

    #[test]
    fn done_once_the_last_step_is_handed_out() {
        let mut script = Script::parse(r#"{"steps": [{"shift": false}]}"#).unwrap();
        assert!(!script.done());
        assert_eq!(script.due(Instant::now()), vec![Step::Shift(false)]);
        assert!(script.done());
        assert!(script.due(Instant::now()).is_empty());
    }

    #[test]
    fn steps_read_as_the_log_names_them() {
        assert_eq!(Step::Press(Control::Build).to_string(), "press build");
        assert_eq!(Step::Mouse([-60.5, -80.5]).to_string(), "mouse -60.5,-80.5");
        assert_eq!(Step::Shift(false).to_string(), "shift off");
    }
}
