//! The keys, mouse buttons and wheel turns the user's Factorio has bound to the controls the client
//! uses, read from their `config.ini` (`[controls]`). Nothing is assumed: a control the file
//! mentions is bound as the file says (an empty value unbinds it), and the built-in `DEFAULTS` are
//! used only for a control the file doesn't mention at all.
//!
//! Keys are winit's physical keys, which are the US positions: on another layout a key can be
//! named by its label and sit somewhere else. Known limit.

use std::collections::HashMap;
use std::path::Path;

use unleashed_assets::Words;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

/// The controls the client acts on, by their names in `config.ini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Mine,
    PickItems,
    Rotate,
    ReverseRotate,
    ToggleMap,
    ZoomIn,
    ZoomOut,
    Build,
    BuildGhost,
    SuperForcedBuild,
    ClearCursor,
    Pipette,
    FlipHorizontal,
    FlipVertical,
    /// Take the next higher quality of the held item, by level then order (Alt + wheel up by default).
    CycleQualityUp,
    /// Take the next lower quality of the held item (Alt + wheel down by default).
    CycleQualityDown,
    /// Make the next page of the book in the hand active (Shift + wheel down by default). Without a book in the hand
    /// the wheel zooms as before.
    CycleBlueprintForwards,
    /// Make the page before the active one of the book in the hand active (Shift + wheel up by default).
    CycleBlueprintBackwards,
    /// Put the held stack into the entity (Ctrl + left click by default).
    FastTransfer,
    /// The same with half the stack (Ctrl + right click by default).
    FastSplit,
    /// Drop one item of the held stack on the spot under the cursor (Z by default).
    DropCursor,
    /// Copy the hovered entity's settings (Shift + right click by default).
    CopySettings,
    /// Paste the copied settings onto each entity the cursor comes to, with an empty hand (Shift + left click).
    PasteSettings,
    /// Make the floor brush one tile larger (KP_PLUS by default).
    LargerFloor,
    /// Make the floor brush one tile smaller (KP_MINUS by default).
    SmallerFloor,
    /// Undo the last action the bridge remembers (Ctrl + Z by default).
    Undo,
    /// Redo the last undone action (Ctrl + Y by default).
    Redo,
    /// Shoot at the enemies near the character while held (Space by default; Ctrl or Alt with it too).
    ShootEnemy,
    /// Shoot at the aim point while held (Shift + Space by default).
    ShootSelected,
    /// Switch to the next gun (C by default).
    NextWeapon,
    /// Turn the quickbar's shown rows to the next pages (X by default): each row takes the page of the row below,
    /// and the last takes the top row's.
    RotateQuickBars,
    /// Open or close the character window (E by default).
    OpenCharacter,
    /// Open the chest of the entity under the cursor, when it is a chest and the hand does nothing on a click (left
    /// mouse button by default).
    OpenGui,
    /// Open the blueprint library at the shelf last shown, or close it (B by default).
    BlueprintLibrary,
    /// Use the item in the hand: throw a capsule, or eat a fish (right mouse button by default, as mine).
    UseItem,
    /// Put the keyboard into the character window's search field (Ctrl + F by default), while the window is open.
    FocusSearch,
    /// Alt mode: tap the key to switch it on or off (Alt by default, either Alt key).
    ShowInfo,
    /// The copy tool: drag out an area to copy it (Ctrl + C by default).
    Copy,
    /// The cut tool: drag out an area to copy it and mark it for deconstruction (Ctrl + X by default).
    Cut,
    /// Paste the copy held in the hand (Ctrl + V by default).
    Paste,
    /// The deconstruction planner, for an area to mark (Alt + D by default).
    Deconstruct,
    /// A new, empty blueprint in the hand (Alt + B by default).
    Blueprint,
    /// A new, empty upgrade planner in the hand (Alt + U by default).
    Upgrade,
    /// Switch the character's personal roboport on or off (Alt + F by default), when its armour has one.
    TogglePersonalRoboport,
    /// Switch the character's movement bonus equipment on or off (Alt + E by default), when its armour has one.
    ToggleMovementBonus,
    /// quick-bar-button-1 to 10: the number (1-10).
    QuickBar(u8),
}

/// The names of quick-bar-button-1 to 10, indexed by the number minus one.
const QUICK_BAR_NAMES: [&str; 10] = [
    "quick-bar-button-1",
    "quick-bar-button-2",
    "quick-bar-button-3",
    "quick-bar-button-4",
    "quick-bar-button-5",
    "quick-bar-button-6",
    "quick-bar-button-7",
    "quick-bar-button-8",
    "quick-bar-button-9",
    "quick-bar-button-10",
];

impl Control {
    /// Every control the client uses, in the order of `DEFAULTS`.
    pub const ALL: [Control; 59] = [
        Control::MoveUp,
        Control::MoveDown,
        Control::MoveLeft,
        Control::MoveRight,
        Control::Mine,
        Control::PickItems,
        Control::Rotate,
        Control::ReverseRotate,
        Control::ToggleMap,
        Control::ZoomIn,
        Control::ZoomOut,
        Control::Build,
        Control::BuildGhost,
        Control::SuperForcedBuild,
        Control::ClearCursor,
        Control::Pipette,
        Control::FlipHorizontal,
        Control::FlipVertical,
        Control::CycleQualityUp,
        Control::CycleQualityDown,
        Control::CycleBlueprintForwards,
        Control::CycleBlueprintBackwards,
        Control::FastTransfer,
        Control::FastSplit,
        Control::DropCursor,
        Control::CopySettings,
        Control::PasteSettings,
        Control::LargerFloor,
        Control::SmallerFloor,
        Control::Undo,
        Control::Redo,
        Control::ShootEnemy,
        Control::ShootSelected,
        Control::NextWeapon,
        Control::RotateQuickBars,
        Control::OpenCharacter,
        Control::OpenGui,
        Control::BlueprintLibrary,
        Control::UseItem,
        Control::FocusSearch,
        Control::ShowInfo,
        Control::Copy,
        Control::Cut,
        Control::Paste,
        Control::Deconstruct,
        Control::Blueprint,
        Control::Upgrade,
        Control::TogglePersonalRoboport,
        Control::ToggleMovementBonus,
        Control::QuickBar(1),
        Control::QuickBar(2),
        Control::QuickBar(3),
        Control::QuickBar(4),
        Control::QuickBar(5),
        Control::QuickBar(6),
        Control::QuickBar(7),
        Control::QuickBar(8),
        Control::QuickBar(9),
        Control::QuickBar(10),
    ];

    /// The control's name in `config.ini`, such as "move-up" or "reverse-rotate".
    pub fn name(self) -> &'static str {
        match self {
            Control::MoveUp => "move-up",
            Control::MoveDown => "move-down",
            Control::MoveLeft => "move-left",
            Control::MoveRight => "move-right",
            Control::Mine => "mine",
            Control::PickItems => "pick-items",
            Control::Rotate => "rotate",
            Control::ReverseRotate => "reverse-rotate",
            Control::ToggleMap => "toggle-map",
            Control::ZoomIn => "zoom-in",
            Control::ZoomOut => "zoom-out",
            Control::Build => "build",
            Control::BuildGhost => "build-ghost",
            Control::SuperForcedBuild => "super-forced-build",
            Control::ClearCursor => "clear-cursor",
            Control::Pipette => "pipette",
            Control::FlipHorizontal => "flip-horizontal",
            Control::FlipVertical => "flip-vertical",
            Control::CycleQualityUp => "cycle-quality-up",
            Control::CycleQualityDown => "cycle-quality-down",
            Control::CycleBlueprintForwards => "cycle-blueprint-forwards",
            Control::CycleBlueprintBackwards => "cycle-blueprint-backwards",
            Control::FastTransfer => "fast-entity-transfer",
            Control::FastSplit => "fast-entity-split",
            Control::DropCursor => "drop-cursor",
            Control::CopySettings => "copy-entity-settings",
            Control::PasteSettings => "paste-entity-settings",
            Control::LargerFloor => "larger-terrain-building-area",
            Control::SmallerFloor => "smaller-terrain-building-area",
            Control::Undo => "undo",
            Control::Redo => "redo",
            Control::ShootEnemy => "shoot-enemy",
            Control::ShootSelected => "shoot-selected",
            Control::NextWeapon => "next-weapon",
            Control::RotateQuickBars => "rotate-active-quick-bars",
            Control::OpenCharacter => "open-character-gui",
            Control::OpenGui => "open-gui",
            Control::BlueprintLibrary => "toggle-blueprint-library",
            Control::UseItem => "use-item",
            Control::FocusSearch => "focus-search",
            Control::ShowInfo => "show-info",
            Control::Copy => "copy",
            Control::Cut => "cut",
            Control::Paste => "paste",
            Control::Deconstruct => "give-deconstruction-planner",
            Control::Blueprint => "give-blueprint",
            Control::Upgrade => "give-upgrade-planner",
            Control::TogglePersonalRoboport => "toggle-personal-roboport",
            Control::ToggleMovementBonus => "toggle-equipment-movement-bonus",
            Control::QuickBar(n) => QUICK_BAR_NAMES[usize::from(n) - 1],
        }
    }

    /// The control with `config.ini` name `name` (as `name` gives it). None for an unknown name.
    pub fn from_name(name: &str) -> Option<Control> {
        Control::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// The modifier keys held with an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// A key, a mouse button or a wheel turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Key(KeyCode),
    Mouse(MouseButton),
    WheelUp,
    WheelDown,
    /// Either Alt key, as the binding `ALT` names it (a key press of either one is `is_bound_input`'s match).
    Alt,
}

/// Whether the input `input` is the one a binding `bound` names: the same input, or either Alt key for the binding
/// `ALT`. Modifiers are not looked at.
pub fn is_bound_input(bound: Input, input: Input) -> bool {
    bound == input || (bound == Input::Alt && matches!(input, Input::Key(KeyCode::AltLeft | KeyCode::AltRight)))
}

/// One binding: an input with the modifiers that must be held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub mods: Mods,
    pub input: Input,
}

/// One binding as `config.ini` writes it ("R", "SHIFT + R", "CONTROL + mouse-button-1",
/// "mouse-wheel-up", "KP_PLUS"). None for an empty string or a name not in the table below.
pub fn parse_binding(s: &str) -> Option<Binding> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let input = parse_input(parts.pop()?)?;
    let mut mods = Mods::default();
    for part in parts {
        match part {
            "SHIFT" => mods.shift = true,
            "CONTROL" => mods.control = true,
            "ALT" => mods.alt = true,
            _ => return None,
        }
    }
    Some(Binding { mods, input })
}

/// A binding as a person reads it: modifiers, then the key (`W`, `1`, `ArrowUp`), mouse button or wheel.
pub fn describe(b: &Binding) -> String {
    let mut parts = Vec::new();
    for (on, name) in [(b.mods.shift, "SHIFT"), (b.mods.control, "CONTROL"), (b.mods.alt, "ALT")] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.push(match b.input {
        Input::Mouse(MouseButton::Left) => "left mouse button".to_string(),
        Input::Mouse(MouseButton::Right) => "right mouse button".to_string(),
        Input::Mouse(MouseButton::Middle) => "middle mouse button".to_string(),
        Input::Mouse(m) => format!("mouse {m:?}"),
        Input::WheelUp => "wheel up".to_string(),
        Input::WheelDown => "wheel down".to_string(),
        Input::Alt => "ALT".to_string(),
        Input::Key(k) => {
            let name = format!("{k:?}");
            name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(&name).to_string()
        }
    });
    parts.join(" + ")
}

/// A binding as the game's own key names read it, for a tooltip: the modifiers first (control, shift, alt), then the
/// key, joined by " + ". The words come from the interface's `control-keys` strings (`control`, `shift`, `alt`,
/// `left-alt` for a lone Alt, and `mouse-button-1` to `-3`). Any other input is written as `describe` writes it,
/// without its modifiers.
pub fn describe_for(b: &Binding, words: &Words) -> String {
    let word = |key: &str| words.ui("control-keys", key).to_string();
    let mut parts = Vec::new();
    for (on, key) in [(b.mods.control, "control"), (b.mods.shift, "shift"), (b.mods.alt, "alt")] {
        if on {
            parts.push(word(key));
        }
    }
    let key = match b.input {
        Input::Alt => word("left-alt"),
        Input::Mouse(MouseButton::Left) => word("mouse-button-1"),
        Input::Mouse(MouseButton::Right) => word("mouse-button-2"),
        Input::Mouse(MouseButton::Middle) => word("mouse-button-3"),
        input => describe(&Binding { mods: Mods::default(), input }),
    };
    parts.push(key);
    parts.join(" + ")
}

/// The input named by the last part of a binding: a mouse button, a wheel turn or a key.
fn parse_input(name: &str) -> Option<Input> {
    Some(match name {
        "mouse-button-1" => Input::Mouse(MouseButton::Left),
        "mouse-button-2" => Input::Mouse(MouseButton::Right),
        "mouse-button-3" => Input::Mouse(MouseButton::Middle),
        "mouse-button-4" => Input::Mouse(MouseButton::Back),
        "mouse-button-5" => Input::Mouse(MouseButton::Forward),
        "mouse-wheel-up" => Input::WheelUp,
        "mouse-wheel-down" => Input::WheelDown,
        "ALT" => Input::Alt,
        _ => Input::Key(parse_key(name)?),
    })
}

/// Letters, digits and the other keys `config.ini` names, as winit's physical keys.
fn parse_key(name: &str) -> Option<KeyCode> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let [c @ b'A'..=b'Z'] = name.as_bytes() {
        return Some(LETTERS[usize::from(c - b'A')]);
    }
    if let [c @ b'0'..=b'9'] = name.as_bytes() {
        return Some(DIGITS[usize::from(c - b'0')]);
    }
    Some(match name {
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "F12" => KeyCode::F12,
        "UP" => KeyCode::ArrowUp,
        "DOWN" => KeyCode::ArrowDown,
        "LEFT" => KeyCode::ArrowLeft,
        "RIGHT" => KeyCode::ArrowRight,
        "TAB" => KeyCode::Tab,
        "SPACE" => KeyCode::Space,
        "RETURN" => KeyCode::Enter,
        "ESCAPE" => KeyCode::Escape,
        "BACKSPACE" => KeyCode::Backspace,
        "PAUSE" => KeyCode::Pause,
        "PAGEUP" => KeyCode::PageUp,
        "PAGEDOWN" => KeyCode::PageDown,
        "HOME" => KeyCode::Home,
        "END" => KeyCode::End,
        "INSERT" => KeyCode::Insert,
        "DELETE" => KeyCode::Delete,
        "GRAVE" => KeyCode::Backquote,
        "MINUS" => KeyCode::Minus,
        "EQUALS" => KeyCode::Equal,
        "LEFTBRACKET" => KeyCode::BracketLeft,
        "RIGHTBRACKET" => KeyCode::BracketRight,
        "SEMICOLON" => KeyCode::Semicolon,
        "APOSTROPHE" => KeyCode::Quote,
        "COMMA" => KeyCode::Comma,
        "PERIOD" => KeyCode::Period,
        "SLASH" => KeyCode::Slash,
        "BACKSLASH" => KeyCode::Backslash,
        "CAPSLOCK" => KeyCode::CapsLock,
        "KP_0" => KeyCode::Numpad0,
        "KP_1" => KeyCode::Numpad1,
        "KP_2" => KeyCode::Numpad2,
        "KP_3" => KeyCode::Numpad3,
        "KP_4" => KeyCode::Numpad4,
        "KP_5" => KeyCode::Numpad5,
        "KP_6" => KeyCode::Numpad6,
        "KP_7" => KeyCode::Numpad7,
        "KP_8" => KeyCode::Numpad8,
        "KP_9" => KeyCode::Numpad9,
        "KP_PLUS" => KeyCode::NumpadAdd,
        "KP_MINUS" => KeyCode::NumpadSubtract,
        "KP_MULTIPLY" => KeyCode::NumpadMultiply,
        "KP_DIVIDE" => KeyCode::NumpadDivide,
        "KP_PERIOD" => KeyCode::NumpadDecimal,
        "KP_ENTER" => KeyCode::NumpadEnter,
        "LSHIFT" => KeyCode::ShiftLeft,
        "RSHIFT" => KeyCode::ShiftRight,
        "LCTRL" => KeyCode::ControlLeft,
        "RCTRL" => KeyCode::ControlRight,
        "LALT" => KeyCode::AltLeft,
        "RALT" => KeyCode::AltRight,
        _ => return None,
    })
}

/// Factorio 2.1's default for each control, as `config.ini` writes it: (name, main, alternative).
/// An empty alternative means none.
const DEFAULTS: [(&str, &str, &str); 59] = [
    ("move-up", "W", ""),
    ("move-down", "S", ""),
    ("move-left", "A", ""),
    ("move-right", "D", ""),
    ("mine", "mouse-button-2", ""),
    ("pick-items", "F", ""),
    ("rotate", "R", ""),
    ("reverse-rotate", "SHIFT + R", ""),
    ("toggle-map", "TAB", "M"),
    ("zoom-in", "mouse-wheel-up", "SHIFT + mouse-wheel-up"),
    ("zoom-out", "mouse-wheel-down", "SHIFT + mouse-wheel-down"),
    ("build", "mouse-button-1", ""),
    ("build-ghost", "SHIFT + mouse-button-1", ""),
    ("super-forced-build", "CONTROL + SHIFT + mouse-button-1", ""),
    ("clear-cursor", "Q", ""),
    ("pipette", "Q", ""),
    ("flip-horizontal", "H", ""),
    ("flip-vertical", "V", ""),
    ("cycle-quality-up", "ALT + mouse-wheel-up", ""),
    ("cycle-quality-down", "ALT + mouse-wheel-down", ""),
    ("cycle-blueprint-forwards", "SHIFT + mouse-wheel-down", ""),
    ("cycle-blueprint-backwards", "SHIFT + mouse-wheel-up", ""),
    ("fast-entity-transfer", "CONTROL + mouse-button-1", ""),
    ("fast-entity-split", "CONTROL + mouse-button-2", ""),
    ("drop-cursor", "Z", ""),
    ("copy-entity-settings", "SHIFT + mouse-button-2", ""),
    ("paste-entity-settings", "SHIFT + mouse-button-1", ""),
    ("larger-terrain-building-area", "KP_PLUS", ""),
    ("smaller-terrain-building-area", "KP_MINUS", ""),
    ("undo", "CONTROL + Z", ""),
    ("redo", "CONTROL + Y", ""),
    ("shoot-enemy", "SPACE", ""),
    ("shoot-selected", "SHIFT + SPACE", ""),
    ("next-weapon", "C", ""),
    ("rotate-active-quick-bars", "X", ""),
    ("open-character-gui", "E", ""),
    ("open-gui", "mouse-button-1", ""),
    ("toggle-blueprint-library", "B", ""),
    ("use-item", "mouse-button-2", ""),
    ("focus-search", "CONTROL + F", ""),
    ("show-info", "ALT", ""),
    ("copy", "CONTROL + C", ""),
    ("cut", "CONTROL + X", ""),
    ("paste", "CONTROL + V", ""),
    ("give-deconstruction-planner", "ALT + D", ""),
    ("give-blueprint", "ALT + B", ""),
    ("give-upgrade-planner", "ALT + U", ""),
    ("toggle-personal-roboport", "ALT + F", ""),
    ("toggle-equipment-movement-bonus", "ALT + E", ""),
    ("quick-bar-button-1", "1", ""),
    ("quick-bar-button-2", "2", ""),
    ("quick-bar-button-3", "3", ""),
    ("quick-bar-button-4", "4", ""),
    ("quick-bar-button-5", "5", ""),
    ("quick-bar-button-6", "6", ""),
    ("quick-bar-button-7", "7", ""),
    ("quick-bar-button-8", "8", ""),
    ("quick-bar-button-9", "9", ""),
    ("quick-bar-button-10", "0", ""),
];

/// The bindings of every control the client uses.
#[derive(Debug, Clone, Default)]
pub struct Keybinds {
    map: HashMap<Control, Vec<Binding>>,
}

impl Keybinds {
    /// From a `config.ini`'s text: the `[controls]` section, where a line starting `;` is
    /// Factorio's default and any other line is the user's choice.
    pub fn parse(text: &str) -> Self {
        // The last line for each (control, is the alternative slot) wins, in each source.
        let mut user: HashMap<(Control, bool), &str> = HashMap::new();
        let mut default: HashMap<(Control, bool), &str> = HashMap::new();
        let mut in_controls = false;
        for raw in text.lines() {
            let line = raw.trim();
            if line.starts_with('[') {
                in_controls = line == "[controls]";
                continue;
            }
            if !in_controls {
                continue;
            }
            let (is_default, body) = match line.strip_prefix(';') {
                Some(rest) => (true, rest.trim()),
                None => (false, line),
            };
            let Some((name, value)) = body.split_once('=') else {
                continue;
            };
            let name = name.trim();
            let (base, alternative) = match name.strip_suffix("-alternative") {
                Some(base) => (base, true),
                None => (name, false),
            };
            let Some(control) = Control::ALL.into_iter().find(|c| c.name() == base) else {
                continue;
            };
            let source = if is_default { &mut default } else { &mut user };
            source.insert((control, alternative), value.trim());
        }

        let mut map = HashMap::new();
        for control in Control::ALL {
            let mentioned = [false, true]
                .into_iter()
                .any(|alt| user.contains_key(&(control, alt)) || default.contains_key(&(control, alt)));
            // [main, alternative] as text; None for a slot the file doesn't mention.
            let values: [Option<&str>; 2] = if mentioned {
                [false, true].map(|alt| user.get(&(control, alt)).or(default.get(&(control, alt))).copied())
            } else {
                let (_, main, alternative) =
                    DEFAULTS.into_iter().find(|d| d.0 == control.name()).expect("every control has a default");
                [Some(main), Some(alternative)]
            };
            let mut bindings = Vec::new();
            for (alt, value) in [false, true].into_iter().zip(values) {
                let Some(value) = value.filter(|v| !v.is_empty()) else {
                    continue;
                };
                match parse_binding(value) {
                    Some(binding) => bindings.push(binding),
                    None => {
                        let slot = if alt { "-alternative" } else { "" };
                        log::warn!("config.ini: can't read the binding {value:?} of {}{slot}", control.name());
                    }
                }
            }
            map.insert(control, bindings);
        }
        Self { map }
    }

    /// From the file at `path`; logs which file it read (info), or that it is missing (warn), in
    /// which case every control has its default.
    pub fn load(path: &Path) -> Self {
        let binds = match std::fs::read_to_string(path) {
            Ok(text) => {
                log::info!("keybinds: read {}", path.display());
                Self::parse(&text)
            }
            Err(e) => {
                log::warn!("keybinds: can't read {} ({e}); using the default keys", path.display());
                Self::parse("")
            }
        };
        // One line naming every control's keys (tools/capture/look.py shows it to the tester).
        log::info!("keys: {}", binds.summary());
        binds
    }

    /// Every control and its bindings, e.g. `move-up=W, pick-items=F, reverse-rotate=SHIFT + R`
    /// (alternatives after `/`; `(unbound)` for none).
    pub fn summary(&self) -> String {
        Control::ALL
            .iter()
            .map(|&c| {
                let keys: Vec<String> = self.bindings(c).iter().map(describe).collect();
                let keys = if keys.is_empty() { "(unbound)".to_string() } else { keys.join(" / ") };
                format!("{}={keys}", c.name())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The control's bindings (main first, then the alternative), possibly none.
    pub fn bindings(&self, c: Control) -> &[Binding] {
        self.map.get(&c).map_or(&[], Vec::as_slice)
    }

    /// Whether `input` is bound to `c` whatever the modifiers: for held controls (moving, mining,
    /// picking up), which go on while a modifier is pressed too.
    pub fn held(&self, c: Control, input: Input) -> bool {
        self.bindings(c).iter().any(|b| b.input == input)
    }

    /// Whether `input` with exactly `mods` is bound to `c`: for pressed controls (rotate,
    /// reverse-rotate, toggle-map, zoom).
    pub fn pressed(&self, c: Control, input: Input, mods: Mods) -> bool {
        self.bindings(c).iter().any(|b| b.input == input && b.mods == mods)
    }
}

/// Alt mode's switch (the show-info control): armed by its key going down, it switches Alt mode when the key goes up
/// while still armed. A press of anything else (a key, a button or a wheel notch) disarms it, so Alt with a click or
/// a turn of the wheel does not switch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AltKey {
    armed: bool,
}

impl AltKey {
    /// One input going down (`pressed`) or up. `its_key`: the input is the show-info key. True when Alt mode switches
    /// (its key went up while armed).
    pub fn step(&mut self, its_key: bool, pressed: bool) -> bool {
        if its_key {
            if pressed {
                self.armed = true;
                return false;
            }
            return std::mem::take(&mut self.armed);
        }
        if pressed {
            self.armed = false;
        }
        false
    }

    /// Disarms it: the window lost the focus, or a text field or a spectator has the keys.
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: KeyCode) -> Input {
        Input::Key(k)
    }

    fn shift() -> Mods {
        Mods { shift: true, ..Mods::default() }
    }

    #[test]
    fn focus_search_is_ctrl_f_by_default() {
        let kb = Keybinds::parse("");
        let ctrl = Mods { control: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::FocusSearch), &[Binding { mods: ctrl, input: key(KeyCode::KeyF) }]);
        assert_eq!(Control::from_name("focus-search"), Some(Control::FocusSearch));
    }

    #[test]
    fn parses_modifiers_and_inputs() {
        assert_eq!(parse_binding("SHIFT + R"), Some(Binding { mods: shift(), input: key(KeyCode::KeyR) }));
        assert_eq!(
            parse_binding("CONTROL + mouse-button-1"),
            Some(Binding { mods: Mods { control: true, ..Mods::default() }, input: Input::Mouse(MouseButton::Left) })
        );
        assert_eq!(parse_binding("mouse-button-2").map(|b| b.input), Some(Input::Mouse(MouseButton::Right)));
        assert_eq!(parse_binding("KP_PLUS").map(|b| b.input), Some(key(KeyCode::NumpadAdd)));
        assert_eq!(parse_binding("mouse-wheel-down").map(|b| b.input), Some(Input::WheelDown));
        assert_eq!(parse_binding("ALT + F12").map(|b| b.input), Some(key(KeyCode::F12)));
        assert_eq!(parse_binding("RALT").map(|b| b.input), Some(key(KeyCode::AltRight)));
    }

    #[test]
    fn rejects_unknown_and_empty_bindings() {
        assert_eq!(parse_binding("FOO"), None);
        assert_eq!(parse_binding(""), None);
        assert_eq!(parse_binding("HYPER + R"), None);
        assert_eq!(parse_binding("SHIFT + "), None);
    }

    #[test]
    fn a_default_line_is_overridden_by_the_users() {
        let kb = Keybinds::parse("[controls]\n; rotate=R\n\nrotate=T\n; rotate-alternative=\n[other]\nmine=G\n");
        assert_eq!(kb.bindings(Control::Rotate), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyT) }]);
        assert_eq!(
            kb.bindings(Control::Mine),
            &[Binding { mods: Mods::default(), input: Input::Mouse(MouseButton::Right) }]
        );
    }

    #[test]
    fn an_empty_users_line_unbinds_the_control() {
        let kb = Keybinds::parse("[controls]\n; move-up=W\nmove-up=\n");
        assert!(kb.bindings(Control::MoveUp).is_empty());
    }

    #[test]
    fn a_users_line_before_the_default_still_wins() {
        let kb = Keybinds::parse("[controls]\nmove-up=UP\n; move-up=W\n");
        assert_eq!(kb.bindings(Control::MoveUp), &[Binding { mods: Mods::default(), input: key(KeyCode::ArrowUp) }]);
    }

    #[test]
    fn an_unreadable_value_is_unbound() {
        let kb = Keybinds::parse("[controls]\nrotate=NOPE\n");
        assert!(kb.bindings(Control::Rotate).is_empty());
    }

    #[test]
    fn no_file_gives_the_defaults() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::ToggleMap),
            &[
                Binding { mods: Mods::default(), input: key(KeyCode::Tab) },
                Binding { mods: Mods::default(), input: key(KeyCode::KeyM) },
            ]
        );
        for c in Control::ALL {
            assert!(!kb.bindings(c).is_empty(), "{} has no default", c.name());
        }
    }

    #[test]
    fn held_ignores_modifiers_and_pressed_needs_them() {
        let kb = Keybinds::parse("");
        assert!(kb.held(Control::MoveUp, key(KeyCode::KeyW)));
        assert!(kb.pressed(Control::ReverseRotate, key(KeyCode::KeyR), shift()));
        assert!(!kb.pressed(Control::ReverseRotate, key(KeyCode::KeyR), Mods::default()));
        assert!(kb.pressed(Control::ZoomIn, Input::WheelUp, shift()));
        assert!(kb.pressed(Control::ZoomIn, Input::WheelUp, Mods::default()));
        assert!(!kb.held(Control::Rotate, key(KeyCode::KeyW)));
    }

    #[test]
    fn reads_the_real_config_when_there_is_one() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let install = unleashed_assets::install::Install { root: Path::new(&home).join("factorio") };
        let path = install.config_ini();
        if !path.is_file() {
            return;
        }
        let kb = Keybinds::load(&path);
        assert!(!kb.bindings(Control::PickItems).is_empty());
    }

    #[test]
    fn the_summary_names_every_control_in_readable_keys() {
        let s = Keybinds::parse("").summary();
        assert!(s.starts_with("move-up=W, move-down=S"), "{s}");
        assert!(s.contains("mine=right mouse button"), "{s}");
        assert!(s.contains("reverse-rotate=SHIFT + R"), "{s}");
        assert!(s.contains("toggle-map=Tab / M"), "{s}");
    }

    #[test]
    fn the_building_controls_have_their_defaults() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::BuildGhost),
            &[Binding { mods: shift(), input: Input::Mouse(MouseButton::Left) }]
        );
        assert_eq!(
            kb.bindings(Control::QuickBar(10)),
            &[Binding { mods: Mods::default(), input: key(KeyCode::Digit0) }]
        );
        assert_eq!(
            kb.bindings(Control::QuickBar(3)),
            &[Binding { mods: Mods::default(), input: key(KeyCode::Digit3) }]
        );
        assert_eq!(kb.bindings(Control::ClearCursor), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyQ) }]);
    }

    #[test]
    fn a_users_quick_bar_line_wins_and_an_empty_one_unbinds_pipette() {
        let kb = Keybinds::parse("[controls]\nquick-bar-button-2=F2\n; pipette=Q\npipette=\n");
        assert_eq!(kb.bindings(Control::QuickBar(2)), &[Binding { mods: Mods::default(), input: key(KeyCode::F2) }]);
        assert!(kb.bindings(Control::Pipette).is_empty());
        assert_eq!(kb.bindings(Control::ClearCursor), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyQ) }]);
    }

    #[test]
    fn the_area_tools_have_their_keys_by_default() {
        let kb = Keybinds::parse("");
        let ctrl = Mods { control: true, ..Mods::default() };
        let alt = Mods { alt: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::Copy), &[Binding { mods: ctrl, input: key(KeyCode::KeyC) }]);
        assert_eq!(kb.bindings(Control::Cut), &[Binding { mods: ctrl, input: key(KeyCode::KeyX) }]);
        assert_eq!(kb.bindings(Control::Paste), &[Binding { mods: ctrl, input: key(KeyCode::KeyV) }]);
        assert_eq!(kb.bindings(Control::Deconstruct), &[Binding { mods: alt, input: key(KeyCode::KeyD) }]);
        assert_eq!(Control::from_name("give-deconstruction-planner"), Some(Control::Deconstruct));
    }

    #[test]
    fn build_needs_no_shift_and_build_ghost_needs_it() {
        let kb = Keybinds::parse("");
        assert!(kb.pressed(Control::Build, Input::Mouse(MouseButton::Left), Mods::default()));
        assert!(!kb.pressed(Control::Build, Input::Mouse(MouseButton::Left), shift()));
        assert!(kb.pressed(Control::BuildGhost, Input::Mouse(MouseButton::Left), shift()));
    }

    #[test]
    fn the_fast_transfer_controls_default_to_ctrl_clicks() {
        let kb = Keybinds::parse("");
        let ctrl = Mods { control: true, ..Mods::default() };
        assert_eq!(
            kb.bindings(Control::FastTransfer),
            &[Binding { mods: ctrl, input: Input::Mouse(MouseButton::Left) }]
        );
        assert_eq!(kb.bindings(Control::FastSplit), &[Binding { mods: ctrl, input: Input::Mouse(MouseButton::Right) }]);
    }

    #[test]
    fn a_config_can_rebind_the_fast_transfer_controls() {
        let kb = Keybinds::parse("[controls]\nfast-entity-split=SHIFT + F\n");
        assert_eq!(kb.bindings(Control::FastSplit), &[Binding { mods: shift(), input: key(KeyCode::KeyF) }]);
        assert!(kb.pressed(
            Control::FastTransfer,
            Input::Mouse(MouseButton::Left),
            Mods { control: true, ..Mods::default() }
        ));
    }

    #[test]
    fn the_drop_control_defaults_to_z_and_is_read_by_its_config_name() {
        let kb = Keybinds::parse("");
        assert_eq!(kb.bindings(Control::DropCursor), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyZ) }]);
        assert_eq!(Control::from_name("drop-cursor"), Some(Control::DropCursor));
    }

    #[test]
    fn the_settings_controls_default_to_shift_clicks() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::CopySettings),
            &[Binding { mods: shift(), input: Input::Mouse(MouseButton::Right) }]
        );
        assert_eq!(
            kb.bindings(Control::PasteSettings),
            &[Binding { mods: shift(), input: Input::Mouse(MouseButton::Left) }]
        );
        assert_eq!(Control::from_name("copy-entity-settings"), Some(Control::CopySettings));
        assert_eq!(Control::from_name("paste-entity-settings"), Some(Control::PasteSettings));
    }

    #[test]
    fn controls_are_found_by_their_config_names() {
        assert_eq!(Control::from_name("reverse-rotate"), Some(Control::ReverseRotate));
        assert_eq!(Control::from_name("quick-bar-button-3"), Some(Control::QuickBar(3)));
        assert_eq!(Control::from_name("nope"), None);
    }

    #[test]
    fn undo_and_redo_default_to_ctrl_z_and_ctrl_y() {
        let kb = Keybinds::parse("");
        let ctrl = Mods { control: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::Undo), &[Binding { mods: ctrl, input: key(KeyCode::KeyZ) }]);
        assert_eq!(kb.bindings(Control::Redo), &[Binding { mods: ctrl, input: key(KeyCode::KeyY) }]);
        assert!(!kb.pressed(Control::DropCursor, key(KeyCode::KeyZ), ctrl), "Ctrl + Z is not a drop");
        assert!(kb.pressed(Control::Undo, key(KeyCode::KeyZ), ctrl));
        assert_eq!(Control::from_name("undo"), Some(Control::Undo));
        assert_eq!(Control::from_name("redo"), Some(Control::Redo));
    }

    #[test]
    fn the_shoot_and_weapon_keys_default_to_space_shift_space_and_c() {
        let kb = Keybinds::parse("");
        assert_eq!(kb.bindings(Control::ShootEnemy), &[Binding { mods: Mods::default(), input: key(KeyCode::Space) }]);
        assert_eq!(kb.bindings(Control::ShootSelected), &[Binding { mods: shift(), input: key(KeyCode::Space) }]);
        assert_eq!(kb.bindings(Control::NextWeapon), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyC) }]);
        assert_eq!(Control::from_name("shoot-selected"), Some(Control::ShootSelected));
        assert_eq!(Control::from_name("next-weapon"), Some(Control::NextWeapon));
        // The Space the shoot control holds is not the shoot-selected one: it ignores modifiers.
        assert!(kb.held(Control::ShootEnemy, key(KeyCode::Space)));
        assert!(kb.pressed(Control::ShootSelected, key(KeyCode::Space), shift()));
        assert!(!kb.pressed(Control::ShootSelected, key(KeyCode::Space), Mods::default()));
    }

    #[test]
    fn the_use_item_key_defaults_to_the_right_button_and_is_read_by_its_name() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::UseItem),
            &[Binding { mods: Mods::default(), input: Input::Mouse(MouseButton::Right) }]
        );
        assert_eq!(Control::from_name("use-item"), Some(Control::UseItem));
        let kb = Keybinds::parse("[controls]\nuse-item=F\n");
        assert_eq!(kb.bindings(Control::UseItem), &[Binding { mods: Mods::default(), input: key(KeyCode::KeyF) }]);
    }

    #[test]
    fn the_floor_brush_keys_default_to_the_keypad_plus_and_minus() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::LargerFloor),
            &[Binding { mods: Mods::default(), input: key(KeyCode::NumpadAdd) }]
        );
        assert_eq!(
            kb.bindings(Control::SmallerFloor),
            &[Binding { mods: Mods::default(), input: key(KeyCode::NumpadSubtract) }]
        );
    }

    #[test]
    fn the_blueprint_and_upgrade_keys_are_alt_b_and_alt_u() {
        let kb = Keybinds::parse("");
        let alt = Mods { alt: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::Blueprint), &[Binding { mods: alt, input: key(KeyCode::KeyB) }]);
        assert_eq!(kb.bindings(Control::Upgrade), &[Binding { mods: alt, input: key(KeyCode::KeyU) }]);
        assert_eq!(Control::from_name("give-blueprint"), Some(Control::Blueprint));
        assert_eq!(Control::from_name("give-upgrade-planner"), Some(Control::Upgrade));
    }

    #[test]
    fn shift_and_the_wheel_turn_a_book_s_pages_by_default() {
        let kb = Keybinds::parse("");
        let shift = Mods { shift: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::CycleBlueprintForwards), &[Binding { mods: shift, input: Input::WheelDown }]);
        assert_eq!(kb.bindings(Control::CycleBlueprintBackwards), &[Binding { mods: shift, input: Input::WheelUp }]);
        assert_eq!(Control::from_name("cycle-blueprint-forwards"), Some(Control::CycleBlueprintForwards));
        assert_eq!(Control::from_name("cycle-blueprint-backwards"), Some(Control::CycleBlueprintBackwards));
    }

    #[test]
    fn b_opens_and_closes_the_blueprint_library_by_default() {
        let kb = Keybinds::parse("");
        assert_eq!(
            kb.bindings(Control::BlueprintLibrary),
            &[Binding { mods: Mods::default(), input: key(KeyCode::KeyB) }]
        );
        assert_eq!(Control::from_name("toggle-blueprint-library"), Some(Control::BlueprintLibrary));
    }

    #[test]
    fn every_control_has_a_distinct_name_and_a_matching_default() {
        let names: Vec<&str> = Control::ALL.iter().map(|c| c.name()).collect();
        for (i, name) in names.iter().enumerate() {
            assert!(!names[..i].contains(name), "{name} is named twice");
            assert_eq!(DEFAULTS[i].0, *name);
        }
    }

    #[test]
    fn alt_is_read_alone_and_either_alt_key_is_read_as_before() {
        assert_eq!(parse_binding("ALT"), Some(Binding { mods: Mods::default(), input: Input::Alt }));
        assert_eq!(parse_binding("LALT").map(|b| b.input), Some(key(KeyCode::AltLeft)));
        assert_eq!(parse_binding("RALT").map(|b| b.input), Some(key(KeyCode::AltRight)));
        assert_eq!(describe(&parse_binding("ALT").unwrap()), "ALT");
        assert_eq!(
            parse_binding("CONTROL + ALT"),
            Some(Binding { mods: Mods { control: true, ..Mods::default() }, input: Input::Alt })
        );
    }

    #[test]
    fn show_info_is_alt_by_default_and_follows_the_config() {
        let kb = Keybinds::parse("");
        assert_eq!(kb.bindings(Control::ShowInfo), &[Binding { mods: Mods::default(), input: Input::Alt }]);
        assert_eq!(Control::from_name("show-info"), Some(Control::ShowInfo));
        let rebound = Keybinds::parse("[controls]\nshow-info=F4\n");
        assert_eq!(rebound.bindings(Control::ShowInfo), &[Binding { mods: Mods::default(), input: key(KeyCode::F4) }]);
    }

    #[test]
    fn either_alt_key_is_the_alt_binding_and_nothing_else_is() {
        assert!(is_bound_input(Input::Alt, key(KeyCode::AltLeft)));
        assert!(is_bound_input(Input::Alt, key(KeyCode::AltRight)));
        assert!(is_bound_input(Input::Alt, Input::Alt), "the script's tap");
        assert!(!is_bound_input(Input::Alt, key(KeyCode::ControlLeft)));
        assert!(!is_bound_input(Input::Alt, Input::WheelUp));
        assert!(is_bound_input(key(KeyCode::AltLeft), key(KeyCode::AltLeft)));
        assert!(!is_bound_input(key(KeyCode::AltLeft), key(KeyCode::AltRight)), "LALT is not RALT");
    }

    #[test]
    fn a_tap_of_the_alt_key_switches_and_anything_pressed_while_it_is_down_does_not() {
        let mut alt = AltKey::default();
        assert!(!alt.step(true, true), "down arms it");
        assert!(alt.step(true, false), "up while armed switches");
        assert!(!alt.step(true, false), "an up when not armed does nothing");

        alt.step(true, true);
        alt.step(false, true);
        assert!(!alt.step(true, false), "a key pressed while Alt is down disarms it");
        alt.step(true, true);
        assert!(!alt.step(false, false), "letting another key go doesn't disarm");
        assert!(alt.step(true, false), "and the Alt release still switches");
    }

    #[test]
    fn a_click_or_a_wheel_notch_while_alt_is_down_disarms_it() {
        // The main loop passes a button or a wheel notch as an input that isn't the key: a press of it is `step(false, true)`.
        let mut alt = AltKey::default();
        alt.step(true, true);
        alt.step(false, true);
        assert!(!alt.step(true, false), "a button press");
        alt.step(true, true);
        alt.step(false, true);
        assert!(!alt.step(true, false), "a wheel notch");
    }

    #[test]
    fn losing_the_focus_disarms_the_alt_key() {
        let mut alt = AltKey::default();
        alt.step(true, true);
        alt.disarm();
        assert!(!alt.step(true, false));
    }
    #[test]
    fn the_equipment_switches_are_alt_f_and_alt_e_and_alt_e_is_not_the_character_window() {
        let kb = Keybinds::parse("");
        let alt = Mods { alt: true, ..Mods::default() };
        assert_eq!(kb.bindings(Control::TogglePersonalRoboport), &[Binding { mods: alt, input: key(KeyCode::KeyF) }]);
        assert_eq!(kb.bindings(Control::ToggleMovementBonus), &[Binding { mods: alt, input: key(KeyCode::KeyE) }]);
        assert_eq!(Control::from_name("toggle-personal-roboport"), Some(Control::TogglePersonalRoboport));
        assert_eq!(Control::from_name("toggle-equipment-movement-bonus"), Some(Control::ToggleMovementBonus));
        assert!(!kb.pressed(Control::OpenCharacter, key(KeyCode::KeyE), alt), "Alt + E isn't the character window");
        assert!(kb.pressed(Control::OpenCharacter, key(KeyCode::KeyE), Mods::default()));
        // F without Alt is still the pick-up key.
        assert!(kb.held(Control::PickItems, key(KeyCode::KeyF)));
    }

    #[test]
    fn a_binding_reads_for_a_tooltip_with_the_interface_words() {
        let mut words = Words::default();
        for (key, text) in [
            ("control", "Control"),
            ("shift", "Shift"),
            ("alt", "Alt"),
            ("left-alt", "Left Alt"),
            ("mouse-button-1", "Left click"),
            ("mouse-button-2", "Right click"),
        ] {
            words.ui.insert(("control-keys".to_string(), key.to_string()), text.to_string());
        }
        let ctrl = Mods { control: true, ..Mods::default() };
        let both = Mods { shift: true, alt: true, ..Mods::default() };
        let read = |mods, input| describe_for(&Binding { mods, input }, &words);
        assert_eq!(read(ctrl, key(KeyCode::KeyC)), "Control + C");
        assert_eq!(read(both, key(KeyCode::KeyR)), "Shift + Alt + R", "shift before alt, as the order says");
        assert_eq!(read(Mods::default(), Input::Alt), "Left Alt", "a lone Alt");
        assert_eq!(read(Mods::default(), Input::Mouse(MouseButton::Left)), "Left click");
        assert_eq!(read(ctrl, Input::Mouse(MouseButton::Right)), "Control + Right click");
        let wheel = read(Mods::default(), Input::WheelUp);
        assert_eq!(wheel, "wheel up", "any other input as describe writes it");
    }
}
