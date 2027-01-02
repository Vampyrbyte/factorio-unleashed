//! The shortcut bar's buttons: the `shortcut` prototypes of the dump, what each one does, how it is drawn, and the
//! order the player has them in (`player-data.json`). All read at run time; nothing of the game is kept here.

use std::collections::HashSet;

use serde_json::Value;

use crate::Layer;
use crate::gui::icon_layers;

/// What a shortcut button does, by its prototype's `action` and the type of the item it gives.
#[derive(Debug, Clone, PartialEq)]
pub enum ShortcutAct {
    AltMode,
    Undo,
    Redo,
    Paste,
    ImportString,
    Roboport,
    Movement,
    Copy,
    Cut,
    Blueprint,
    Deconstruct,
    Upgrade,
    /// A new book of this item.
    Book(String),
    /// Something the client can't do yet.
    Other,
}

/// One shown shortcut. (`Layer` has no `PartialEq`, so neither has this: tests compare fields.)
#[derive(Debug, Clone)]
pub struct Shortcut {
    pub name: String,
    pub act: ShortcutAct,
    /// The item it gives, for the tooltip's text.
    pub item: Option<String>,
    /// The control of its key (`associated_control_input`).
    pub control: Option<String>,
    /// The button's style: `shortcut_bar_button`, or the one of its `style`.
    pub style: &'static str,
    pub icon: Vec<Layer>,
}

/// The shown shortcuts, sorted by `order` and then by name. A shortcut that is hidden, is a `lua` action or has no
/// readable icon is left out.
pub fn from_dump(dump: &Value) -> Vec<Shortcut> {
    let mut found: Vec<(String, Shortcut)> = Vec::new();
    for (name, proto) in dump.get("shortcut").and_then(Value::as_object).into_iter().flatten() {
        if proto.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let action = proto.get("action").and_then(Value::as_str).unwrap_or_default();
        if action == "lua" {
            continue;
        }
        let Some(icon) = icon_layers(proto) else { continue };
        let (act, item) = act_of(dump, action, proto);
        let order = proto.get("order").and_then(Value::as_str).unwrap_or_default().to_string();
        let control = proto.get("associated_control_input").and_then(Value::as_str).filter(|c| !c.is_empty());
        found.push((
            order,
            Shortcut {
                name: name.clone(),
                act,
                item,
                control: control.map(str::to_owned),
                style: style_of(proto),
                icon,
            },
        ));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found.into_iter().map(|(_, shortcut)| shortcut).collect()
}

/// The act of a shortcut with `action`, and the item it gives (`item_to_spawn`, for a `spawn-item` action). A
/// `spawn-item` is by the prototype type of its item, never by the item's name.
fn act_of(dump: &Value, action: &str, proto: &Value) -> (ShortcutAct, Option<String>) {
    let plain = match action {
        "toggle-alt-mode" => Some(ShortcutAct::AltMode),
        "undo" => Some(ShortcutAct::Undo),
        "redo" => Some(ShortcutAct::Redo),
        "paste" => Some(ShortcutAct::Paste),
        "import-string" => Some(ShortcutAct::ImportString),
        "toggle-personal-roboport" => Some(ShortcutAct::Roboport),
        "toggle-equipment-movement-bonus" => Some(ShortcutAct::Movement),
        _ => None,
    };
    if let Some(act) = plain {
        return (act, None);
    }
    if action != "spawn-item" {
        return (ShortcutAct::Other, None);
    }
    let Some(item) = proto.get("item_to_spawn").and_then(Value::as_str) else {
        return (ShortcutAct::Other, None);
    };
    let act = match item_proto(dump, item) {
        Some(("copy-paste-tool", p)) if p.get("cuts").and_then(Value::as_bool) == Some(true) => ShortcutAct::Cut,
        Some(("copy-paste-tool", _)) => ShortcutAct::Copy,
        Some(("blueprint", _)) => ShortcutAct::Blueprint,
        Some(("deconstruction-item", _)) => ShortcutAct::Deconstruct,
        Some(("upgrade-item", _)) => ShortcutAct::Upgrade,
        Some(("blueprint-book", _)) => ShortcutAct::Book(item.to_string()),
        _ => ShortcutAct::Other,
    };
    (act, Some(item.to_string()))
}

/// The item types a button's tool is known by.
const TOOL_TYPES: [&str; 5] = ["copy-paste-tool", "blueprint", "blueprint-book", "deconstruction-item", "upgrade-item"];

/// The type and the prototype of the tool item `name`. Only the item types of [`TOOL_TYPES`] are looked in: a recipe or
/// a shortcut may have the same name. None for any other item.
fn item_proto<'a>(dump: &'a Value, name: &str) -> Option<(&'static str, &'a Value)> {
    TOOL_TYPES.into_iter().find_map(|kind| Some((kind, dump.get(kind)?.get(name)?)))
}

/// The button style of a shortcut: its `style`'s colour (`blue`, `red`, `green`), else the plain one.
fn style_of(proto: &Value) -> &'static str {
    match proto.get("style").and_then(Value::as_str) {
        Some("blue") => "shortcut_bar_button_blue",
        Some("red") => "shortcut_bar_button_red",
        Some("green") => "shortcut_bar_button_green",
        _ => "shortcut_bar_button",
    }
}

/// `list` in the player's own order, without the ones the player took off the bar. `player_data` is the text of the
/// game's `player-data.json`. A shortcut the file doesn't name comes after the named ones, in `list`'s order. Without
/// a readable `shortcut-bar` list, `list` as it is. Also whether the player's order was there.
pub fn arranged(list: Vec<Shortcut>, player_data: &str) -> (Vec<Shortcut>, bool) {
    let Ok(data) = serde_json::from_str::<Value>(player_data) else {
        log::warn!("shortcut order: player-data.json can't be read, the default order is used");
        return (list, false);
    };
    let Some(entries) = data.get("shortcut-bar").and_then(Value::as_array) else {
        return (list, false);
    };
    // Each name counts once, by its first entry. A name that is docked or disabled is named but not on the bar.
    let mut named: HashSet<String> = HashSet::new();
    let mut on_bar: Vec<String> = Vec::new();
    for entry in entries {
        let Some(name) = entry.get("name").and_then(Value::as_str) else { continue };
        if !named.insert(name.to_string()) {
            continue;
        }
        let off = entry.get("enabled") == Some(&Value::Bool(false)) || entry.get("docked") == Some(&Value::Bool(false));
        if !off {
            on_bar.push(name.to_string());
        }
    }
    let mut pool = list;
    let mut out = Vec::new();
    for name in &on_bar {
        if let Some(i) = pool.iter().position(|s| s.name == *name) {
            out.push(pool.remove(i));
        }
    }
    out.extend(pool.into_iter().filter(|s| !named.contains(&s.name)));
    (out, true)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A shortcut prototype with a small icon, and the given fields.
    fn proto(extra: Value) -> Value {
        let mut p = json!({"type": "shortcut", "icon": "__x__/i.png", "icon_size": 56, "action": "undo"});
        for (k, v) in extra.as_object().expect("an object") {
            p[k] = v.clone();
        }
        p
    }

    /// The names of the shortcuts, in order.
    fn names(list: &[Shortcut]) -> Vec<&str> {
        list.iter().map(|s| s.name.as_str()).collect()
    }

    /// A small dump: shortcuts, and the items they give under made-up names, by type.
    fn dump() -> Value {
        json!({
            "shortcut": {
                "b": proto(json!({"order": "b"})),
                "a": proto(json!({"order": "b"})),
                "first": proto(json!({"order": "a"})),
                "secret": proto(json!({"hidden": true})),
                "lua-one": proto(json!({"action": "lua"})),
                "no-icon": {"type": "shortcut", "action": "undo"}
            },
            "copy-paste-tool": {
                "made-up-copy": {"name": "made-up-copy"},
                "made-up-cut": {"name": "made-up-cut", "cuts": true}
            },
            "blueprint": {"made-up-blueprint": {"name": "made-up-blueprint"}},
            "blueprint-book": {"made-up-book": {"name": "made-up-book"}},
            "deconstruction-item": {"made-up-deconstruct": {"name": "made-up-deconstruct"}},
            "upgrade-item": {"made-up-upgrade": {"name": "made-up-upgrade"}},
            "recipe": {"made-up-upgrade": {"name": "made-up-upgrade"}, "made-up-copy": {"name": "made-up-copy"}},
            "selection-tool": {"made-up-selector": {"name": "made-up-selector"}}
        })
    }

    #[test]
    fn shortcuts_sort_by_order_then_name_and_leave_out_hidden_lua_and_iconless() {
        let list = from_dump(&dump());
        assert_eq!(names(&list), vec!["first", "a", "b"]);
        assert_eq!(list[0].icon.len(), 1, "the icon is read");
    }

    #[test]
    fn a_shortcut_with_no_order_sorts_first() {
        let dump = json!({"shortcut": {"z": proto(json!({})), "m": proto(json!({"order": "c"}))}});
        assert_eq!(names(&from_dump(&dump)), vec!["z", "m"], "a missing order is an empty one");
    }

    #[test]
    fn every_action_gives_its_act() {
        let acts = |extra: Value| {
            let dump = json!({"shortcut": {"s": proto(extra)}});
            from_dump(&dump).pop().map(|s| (s.act, s.item))
        };
        assert_eq!(acts(json!({"action": "toggle-alt-mode"})), Some((ShortcutAct::AltMode, None)));
        assert_eq!(acts(json!({"action": "undo"})), Some((ShortcutAct::Undo, None)));
        assert_eq!(acts(json!({"action": "redo"})), Some((ShortcutAct::Redo, None)));
        assert_eq!(acts(json!({"action": "paste"})), Some((ShortcutAct::Paste, None)));
        assert_eq!(acts(json!({"action": "import-string"})), Some((ShortcutAct::ImportString, None)));
        assert_eq!(acts(json!({"action": "toggle-personal-roboport"})), Some((ShortcutAct::Roboport, None)));
        assert_eq!(acts(json!({"action": "toggle-equipment-movement-bonus"})), Some((ShortcutAct::Movement, None)));
        assert_eq!(acts(json!({"action": "wire-something"})), Some((ShortcutAct::Other, None)));
    }

    #[test]
    fn a_spawned_item_is_by_its_prototype_type() {
        let dump = dump();
        let act = |item: &str| {
            let shortcuts = json!({"shortcut": {"s": proto(json!({"action": "spawn-item", "item_to_spawn": item}))}});
            let mut dump = dump.clone();
            dump["shortcut"] = shortcuts["shortcut"].clone();
            from_dump(&dump).pop().map(|s| (s.act, s.item))
        };
        assert_eq!(act("made-up-copy"), Some((ShortcutAct::Copy, Some("made-up-copy".into()))));
        assert_eq!(act("made-up-cut"), Some((ShortcutAct::Cut, Some("made-up-cut".into()))));
        assert_eq!(act("made-up-blueprint"), Some((ShortcutAct::Blueprint, Some("made-up-blueprint".into()))));
        assert_eq!(act("made-up-book"), Some((ShortcutAct::Book("made-up-book".into()), Some("made-up-book".into()))));
        assert_eq!(act("made-up-deconstruct"), Some((ShortcutAct::Deconstruct, Some("made-up-deconstruct".into()))));
        assert_eq!(act("made-up-upgrade"), Some((ShortcutAct::Upgrade, Some("made-up-upgrade".into()))));
        assert_eq!(act("made-up-selector"), Some((ShortcutAct::Other, Some("made-up-selector".into()))));
        assert_eq!(act("no-such-item"), Some((ShortcutAct::Other, Some("no-such-item".into()))));
    }

    #[test]
    fn a_spawned_item_without_a_name_is_other() {
        let dump = json!({"shortcut": {"s": proto(json!({"action": "spawn-item"}))}});
        let list = from_dump(&dump);
        assert_eq!(list[0].act, ShortcutAct::Other);
        assert_eq!(list[0].item, None);
    }

    #[test]
    fn styles_and_controls_come_from_the_prototype() {
        let dump = json!({"shortcut": {
            "plain": proto(json!({"order": "a"})),
            "blue": proto(json!({"order": "b", "style": "blue", "associated_control_input": "copy"})),
            "red": proto(json!({"order": "c", "style": "red"})),
            "green": proto(json!({"order": "d", "style": "green", "associated_control_input": ""})),
            "other": proto(json!({"order": "e", "style": "default"}))
        }});
        let list = from_dump(&dump);
        let styles: Vec<&str> = list.iter().map(|s| s.style).collect();
        assert_eq!(
            styles,
            vec![
                "shortcut_bar_button",
                "shortcut_bar_button_blue",
                "shortcut_bar_button_red",
                "shortcut_bar_button_green",
                "shortcut_bar_button"
            ]
        );
        assert_eq!(list[1].control.as_deref(), Some("copy"));
        assert_eq!(list[3].control, None, "an empty control is none");
    }

    /// The shortcut list of the tests: `a`, `b`, `c`, `d` (by name).
    fn four() -> Vec<Shortcut> {
        let dump = json!({"shortcut": {
            "a": proto(json!({})), "b": proto(json!({})), "c": proto(json!({})), "d": proto(json!({}))
        }});
        from_dump(&dump)
    }

    #[test]
    fn the_players_order_comes_first_without_the_ones_taken_off() {
        let text = r#"{"shortcut-bar": [
            {"name": "c", "docked": true, "enabled": true},
            {"name": "x-unknown", "docked": true, "enabled": true},
            {"name": "a", "docked": true, "enabled": false},
            {"name": "d", "docked": true, "enabled": true},
            {"name": "a", "docked": true, "enabled": true},
            {"docked": true}
        ]}"#;
        assert_eq!(names(&arranged(four(), text).0), vec!["c", "d", "b"], "a off, unknown skipped, missing one after");
    }

    #[test]
    fn a_name_counts_once_and_a_missing_flag_is_on() {
        let text =
            r#"{"shortcut-bar": [{"name": "b"}, {"name": "b", "enabled": false}, {"name": "a", "docked": false}]}"#;
        assert_eq!(names(&arranged(four(), text).0), vec!["b", "c", "d"]);
    }

    #[test]
    fn without_a_readable_list_the_order_is_kept() {
        let none = "{\"other\": []}";
        assert_eq!(names(&arranged(four(), none).0), vec!["a", "b", "c", "d"], "no list: as it is");
        assert_eq!(names(&arranged(four(), "not json {").0), vec!["a", "b", "c", "d"], "text that isn't JSON");
        assert_eq!(names(&arranged(four(), "").0), vec!["a", "b", "c", "d"], "empty text");
        assert!(!arranged(four(), "").1 && !arranged(four(), "{}").1, "no order of the player's own");
        assert!(arranged(four(), r#"{"shortcut-bar": []}"#).1);
        assert_eq!(
            names(&arranged(four(), r#"{"shortcut-bar": 3}"#).0),
            vec!["a", "b", "c", "d"],
            "a list that isn't one"
        );
    }
}
