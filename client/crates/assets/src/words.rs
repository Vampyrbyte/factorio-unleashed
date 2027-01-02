//! The words the client shows, in the player's language: the prototype names and descriptions from the game's own
//! locale dump (`ensure_words`), and the interface's strings from the install's `core.cfg`. All read at run time.
//! English is read first, so a string the language's files lack is shown in English.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::Install;

/// Marks a line of a description that the dump can't fill in (a key binding). Such lines are left out.
const NO_KEY_MARKER: &str = "KEY-CODE-NOT-DEFINE-IN-HEADLESS-MODE";

/// Tags whose value is the text to show (`[item=iron-plate]` shows `iron-plate`, which is then the name).
const VALUE_TAGS: [&str; 11] =
    ["item", "fluid", "recipe", "entity", "technology", "virtual-signal", "tile", "item-group", "img", "gps", "tip"];

/// A prototype's name and description in the player's language.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Word {
    pub name: String,
    /// Plain text (see [`plain`]); empty when the prototype has none.
    pub description: String,
}

/// The words the client shows: prototype names and descriptions by kind, and the interface's strings by section
/// and key (`[gui]` `character`, for example).
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub items: HashMap<String, Word>,
    pub recipes: HashMap<String, Word>,
    pub fluids: HashMap<String, Word>,
    pub groups: HashMap<String, Word>,
    /// Entity prototypes' names (the `entity` kind of the dump).
    pub entities: HashMap<String, Word>,
    /// Technologies' names (the `technology` kind of the dump).
    pub technologies: HashMap<String, Word>,
    /// Quality prototypes' names (the `quality` kind of the dump).
    pub qualities: HashMap<String, Word>,
    /// Tile prototypes' names (the `tile` kind of the dump).
    pub tiles: HashMap<String, Word>,
    /// Shortcut prototypes' names and descriptions (the `shortcut` kind of the dump).
    pub shortcuts: HashMap<String, Word>,
    pub ui: HashMap<(String, String), String>,
}

impl Words {
    /// The words for `language`. `names` is the joined dump from [`crate::ensure_words`], None when it couldn't be
    /// made: the prototype names are then used. The interface's strings are read from the install's `core.cfg`,
    /// English first and the language's over it. Problems are logged, not returned.
    pub fn load(install: &Install, language: &str, names: Option<&Path>) -> Self {
        let mut words = Self::default();
        if let Some(path) = names {
            match read_json(path) {
                Ok(value) => words = Self::from_dump(&value),
                Err(e) => log::warn!("prototype names not read, the prototype names are shown: {e:#}"),
            }
        }
        let languages: Vec<&str> = if language == "en" { vec!["en"] } else { vec!["en", language] };
        for lang in languages {
            match read_text(install, &format!("__core__/locale/{lang}/core.cfg")) {
                Ok(text) => cfg_into(&mut words.ui, &text),
                Err(e) => log::warn!("interface strings not read for {lang}: {e:#}"),
            }
        }
        words
    }

    /// The words of the joined dump: `{"item": {"names": {}, "descriptions": {}}, "recipe": .., "fluid": ..,
    /// "item-group": ..}`. All the names are read first, so that a linked name (`[item=x]`) in a name or a description
    /// shows the name of `x` in the language; then each name and description is made [`plain`].
    fn from_dump(value: &Value) -> Self {
        let raw = |kind: &str| -> HashMap<String, String> {
            let names = value.get(kind).and_then(|s| s.get("names")).and_then(Value::as_object);
            names
                .into_iter()
                .flatten()
                .map(|(proto, name)| (proto.clone(), name.as_str().unwrap_or(proto.as_str()).to_string()))
                .collect()
        };
        let (items, recipes, fluids) = (raw("item"), raw("recipe"), raw("fluid"));
        let linked = |tag: &str, proto: &str| -> Option<String> {
            match tag {
                "item" => items.get(proto).cloned(),
                "recipe" => recipes.get(proto).cloned(),
                "fluid" => fluids.get(proto).cloned(),
                _ => None,
            }
        };
        Self {
            items: kind_words(value, "item", &linked),
            recipes: kind_words(value, "recipe", &linked),
            fluids: kind_words(value, "fluid", &linked),
            groups: kind_words(value, "item-group", &linked),
            entities: kind_words(value, "entity", &linked),
            technologies: kind_words(value, "technology", &linked),
            qualities: kind_words(value, "quality", &linked),
            tiles: kind_words(value, "tile", &linked),
            shortcuts: kind_words(value, "shortcut", &linked),
            ui: HashMap::new(),
        }
    }

    /// An item's name in the language, or `name` itself when there is none.
    pub fn item<'a>(&'a self, name: &'a str) -> &'a str {
        self.items.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A recipe's name in the language, or `name` itself when there is none.
    pub fn recipe<'a>(&'a self, name: &'a str) -> &'a str {
        self.recipes.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A fluid's name in the language, or `name` itself when there is none.
    pub fn fluid<'a>(&'a self, name: &'a str) -> &'a str {
        self.fluids.get(name).map_or(name, |w| w.name.as_str())
    }

    /// An item group's name in the language, or `name` itself when there is none.
    pub fn group<'a>(&'a self, name: &'a str) -> &'a str {
        self.groups.get(name).map_or(name, |w| w.name.as_str())
    }

    /// An entity prototype's name in the language, or `name` itself when there is none.
    pub fn entity<'a>(&'a self, name: &'a str) -> &'a str {
        self.entities.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A tile prototype's name in the language, or `name` itself when there is none.
    pub fn tile<'a>(&'a self, name: &'a str) -> &'a str {
        self.tiles.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A shortcut prototype's name in the language, or `name` itself when there is none.
    pub fn shortcut<'a>(&'a self, name: &'a str) -> &'a str {
        self.shortcuts.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A technology's name in the language, or `name` itself when there is none.
    pub fn technology<'a>(&'a self, name: &'a str) -> &'a str {
        self.technologies.get(name).map_or(name, |w| w.name.as_str())
    }

    /// A quality's name in the language, or `name` itself when there is none.
    pub fn quality<'a>(&'a self, name: &'a str) -> &'a str {
        self.qualities.get(name).map_or(name, |w| w.name.as_str())
    }
    /// The interface's string `key` in `[section]`, or `key` itself when the install gives none.
    pub fn ui<'a>(&'a self, section: &'a str, key: &'a str) -> &'a str {
        self.ui.get(&(section.to_string(), key.to_string())).map_or(key, String::as_str)
    }
}

/// The names and descriptions of one kind of the joined dump, made plain with `linked`. A name that isn't a string
/// is the prototype's name.
fn kind_words(value: &Value, kind: &str, linked: &dyn Fn(&str, &str) -> Option<String>) -> HashMap<String, Word> {
    let section = value.get(kind);
    let names = section.and_then(|s| s.get("names")).and_then(Value::as_object);
    let descriptions = section.and_then(|s| s.get("descriptions")).and_then(Value::as_object);
    let mut words = HashMap::new();
    for (proto, name) in names.into_iter().flatten() {
        let name = plain(name.as_str().unwrap_or(proto.as_str()), linked);
        let description = descriptions
            .and_then(|d| d.get(proto))
            .and_then(Value::as_str)
            .map(|text| plain(text, linked))
            .unwrap_or_default();
        words.insert(proto.clone(), Word { name, description });
    }
    words
}

/// The text with its rich text taken away. Colour and font tags are removed; `[item=x]`, `[fluid=x]` and
/// `[recipe=x]` become the name `linked` gives `x` in that kind (`x` itself when it gives none), and the tags that
/// name an entity, a technology, a signal and the like become `x`. Any other bracketed text stays. A literal `\n` is
/// a new line, and a line with [`NO_KEY_MARKER`] is left out.
pub fn plain(text: &str, linked: &dyn Fn(&str, &str) -> Option<String>) -> String {
    let text = text.replace("\\n", "\n");
    let kept: Vec<&str> = text.split('\n').filter(|line| !line.contains(NO_KEY_MARKER)).collect();
    let text = kept.join("\n");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        // A bracket that is never closed stays as it is, with the rest of the text.
        let after = &rest[1..];
        let Some(end) = after.find(']') else { break };
        let inner = &after[..end];
        match tag_text(inner, linked) {
            Some(shown) => out.push_str(&shown),
            None => {
                out.push('[');
                out.push_str(inner);
                out.push(']');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// What a tag's inside shows: `Some("")` for a colour or font tag, the linked name for an item, fluid or recipe tag
/// (see [`plain`]), the value for another tag of [`VALUE_TAGS`], else None.
fn tag_text(inner: &str, linked: &dyn Fn(&str, &str) -> Option<String>) -> Option<String> {
    match inner.split_once('=') {
        Some(("color" | "font", _)) => Some(String::new()),
        Some((tag @ ("item" | "fluid" | "recipe"), value)) => {
            Some(linked(tag, value).unwrap_or_else(|| value.to_string()))
        }
        Some((tag, value)) if VALUE_TAGS.contains(&tag) => Some(value.to_string()),
        Some(_) => None,
        None if matches!(inner, "/color" | "/font") => Some(String::new()),
        None => None,
    }
}

/// Adds the entries of a `core.cfg` text to `ui`: each `key=value` under its `[section]`, the value trimmed. Lines
/// starting with `;` or `#` are comments. A key that is already there is replaced.
fn cfg_into(ui: &mut HashMap<(String, String), String>, text: &str) {
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            ui.insert((section.clone(), key.trim().to_string()), value.trim().to_string());
        }
    }
}

/// A file of the install, by its `__core__/...` path, as text.
fn read_text(install: &Install, path: &str) -> Result<String> {
    let path = install.resolve(path)?;
    std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
}

/// A JSON file as a value.
fn read_json(path: &Path) -> Result<Value> {
    crate::install::load_dump(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dump() -> Value {
        json!({
            "item": {
                "names": {"plate": "Plate", "gear": "Gear", "bad": 3, "tinted": "[color=1,0,0]Tinted[/color] item"},
                "descriptions": {"plate": "A [color=1,0,0]flat[/color] [item=gear] piece.\\nSecond line."}
            },
            "recipe": {"names": {"belt": "Belt"}, "descriptions": {}},
            "fluid": {"names": {"water": "Water"}, "descriptions": {}},
            "item-group": {"names": {"logistics": "Logistics"}, "descriptions": {}},
            "entity": {"names": {"pipe": "Pipe", "chest": 7}, "descriptions": {"chest": "Holds [item=gear]."}},
            "technology": {"names": {"automation-2": "Automation 2"}, "descriptions": {}},
            "tile": {"names": {"concrete": "Concrete"}, "descriptions": {}},
            "shortcut": {"names": {"copy-tool": "Copy"}, "descriptions": {"copy-tool": "Copies [item=gear]."}}
        })
    }

    #[test]
    fn names_come_from_their_kind_and_fall_back_to_the_prototype_name() {
        let words = Words::from_dump(&dump());
        assert_eq!(words.item("plate"), "Plate");
        assert_eq!(words.item("gear"), "Gear");
        assert_eq!(words.item("bad"), "bad", "a name that isn't a string is the prototype's");
        assert_eq!(words.item("tinted"), "Tinted item", "a name is made plain too");
        assert_eq!(words.item("missing"), "missing", "no entry: the name asked for");
        assert_eq!(words.recipe("belt"), "Belt");
        assert_eq!(words.fluid("water"), "Water");
        assert_eq!(words.group("logistics"), "Logistics");
        assert_eq!(words.recipe("plate"), "plate", "a recipe's name is not an item's");
        assert_eq!(words.entity("pipe"), "Pipe");
        assert_eq!(words.entity("chest"), "chest", "a name that isn't a string is the prototype's");
        assert_eq!(words.entity("plate"), "plate", "an item's name is not an entity's");
        assert_eq!(words.entities["chest"].description, "Holds Gear.");
        assert_eq!(words.technology("automation-2"), "Automation 2");
        assert_eq!(words.technology("pipe"), "pipe", "no technology: the name asked for");
        assert_eq!(words.tile("concrete"), "Concrete");
        assert_eq!(words.tile("pipe"), "pipe", "an entity's name is not a tile's");
        assert_eq!(words.shortcut("copy-tool"), "Copy");
        assert_eq!(words.shortcut("pipe"), "pipe", "no shortcut: the name asked for");
        assert_eq!(words.shortcuts["copy-tool"].description, "Copies Gear.");
    }

    #[test]
    fn descriptions_are_made_plain() {
        let words = Words::from_dump(&dump());
        assert_eq!(words.items["plate"].description, "A flat Gear piece.\nSecond line.", "the linked item's name");
        assert_eq!(words.items["gear"].description, "", "no description: empty");
    }

    /// The linked names of the tests: only `iron-plate` (an item) and `pipe` (a fluid) have one.
    fn linked(tag: &str, proto: &str) -> Option<String> {
        match (tag, proto) {
            ("item", "iron-plate") => Some("Iron plate".into()),
            ("fluid", "pipe") => Some("Pipe fluid".into()),
            _ => None,
        }
    }

    #[test]
    fn plain_takes_colour_and_font_tags_away() {
        assert_eq!(plain("[color=1,0.5,0]Iron[/color] plate", &linked), "Iron plate");
        assert_eq!(plain("[font=default-bold]Bold[/font]", &linked), "Bold");
    }

    #[test]
    fn plain_shows_the_name_of_a_linked_thing_in_the_language() {
        // A linked item or fluid shows its name from the lookup; one it doesn't know shows the value.
        assert_eq!(plain("[item=iron-plate] and [recipe=belt]", &linked), "Iron plate and belt");
        assert_eq!(plain("[fluid=pipe] [item=gear]", &linked), "Pipe fluid gear");
        assert_eq!(
            plain("[entity=pipe] [virtual-signal=signal-A] [img=item/gear]", &linked),
            "pipe signal-A item/gear"
        );
    }

    #[test]
    fn plain_keeps_other_brackets_and_a_lone_bracket() {
        assert_eq!(plain("[unknown=x] and [/item] stay", &linked), "[unknown=x] and [/item] stay");
        assert_eq!(plain("open [ bracket", &linked), "open [ bracket");
    }

    #[test]
    fn plain_makes_new_lines_and_leaves_out_key_lines() {
        assert_eq!(plain("one\\ntwo", &linked), "one\ntwo");
        assert_eq!(plain("Press X\nKEY-CODE-NOT-DEFINE-IN-HEADLESS-MODE\nKept", &linked), "Press X\nKept");
    }

    #[test]
    fn the_interface_strings_are_read_by_section_and_later_ones_replace_earlier() {
        let mut ui = HashMap::new();
        cfg_into(
            &mut ui,
            "; comment\n[gui]\ncharacter = Character\n# another\ncrafting=Crafting\n[gui-logistic]\ntrash-slots=Trash\n",
        );
        cfg_into(&mut ui, "[gui]\ncharacter=Persoon\n");
        let words = Words { ui, ..Words::default() };
        assert_eq!(words.ui("gui", "character"), "Persoon", "the language's over the English");
        assert_eq!(words.ui("gui", "crafting"), "Crafting");
        assert_eq!(words.ui("gui-logistic", "trash-slots"), "Trash");
        assert_eq!(words.ui("gui", "trash-slots"), "trash-slots", "a missing key is the key");
        assert_eq!(words.ui("gui-logistic", "character"), "character", "a key is only in its own section");
    }
}
