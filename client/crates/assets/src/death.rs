//! The words and the fonts of the death screen, read from the install at run time: the game's own
//! strings (`core/locale/en/core.cfg`) and its fonts (named by `core/locale/en/info.json`). English only.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::Install;
use crate::gui::font_files;

/// The death screen's words: its title and the Respawn button's label.
#[derive(Debug, Clone, PartialEq)]
pub struct DeathWords {
    pub title: String,
    pub respawn: String,
}

impl Default for DeathWords {
    /// The English words, for when the install's can't be read.
    fn default() -> Self {
        Self { title: "You have been defeated".into(), respawn: "Respawn".into() }
    }
}

/// The value of `key` in `[section]` of an ini-like text: `key=value` lines, the value trimmed. Lines
/// starting with `;` or `#` are comments. None when there is no such key.
pub fn cfg_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_section = name.trim() == section;
            continue;
        }
        if in_section
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// The death screen's words from the game's `core.cfg` text: `[gui-game-finished]` `lost` and `respawn`.
pub fn words_from_cfg(text: &str) -> Result<DeathWords> {
    let get = |key: &str| {
        cfg_value(text, "gui-game-finished", key).with_context(|| format!("core.cfg has no [gui-game-finished] {key}"))
    };
    Ok(DeathWords { title: get("lost")?, respawn: get("respawn")? })
}

/// The font files (`__core__/...`) of `font."{key}"` in the game's `info.json` text, in order. An `Err` when the
/// text isn't JSON or the font has no file.
pub fn fonts_from_info(text: &str, key: &str) -> Result<Vec<String>> {
    let info: Value = serde_json::from_str(text).context("reading info.json")?;
    let files: Vec<String> = info["font"][key]
        .as_array()
        .map(|files| files.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    ensure!(!files.is_empty(), "info.json has no font \"{key}\"");
    Ok(files)
}

/// The first font file (`__core__/...`) of `font."{key}"` in the game's `info.json` text.
pub fn font_from_info(text: &str, key: &str) -> Result<String> {
    fonts_from_info(text, key).map(|mut files| files.swap_remove(0))
}

/// The death screen's words, from the install's `core.cfg`. An `Err` when the file or a key is missing.
pub fn death_words(install: &Install) -> Result<DeathWords> {
    let path = install.resolve("__core__/locale/en/core.cfg")?;
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    words_from_cfg(&text)
}

/// The bold and the semibold font files the death screen draws with (the first of each in `en`'s `info.json`).
/// An `Err` when the file or a font is missing.
pub fn death_fonts(install: &Install) -> Result<(PathBuf, PathBuf)> {
    let first = |from: &str| -> Result<PathBuf> {
        font_files(install, "en", from)?.into_iter().next().with_context(|| format!("no font \"{from}\""))
    };
    Ok((first("default-bold")?, first("default-semibold")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = "; the game's strings\n[gui-game-finished]\nvictory=Victory!\nlost=You have been defeated\n\
        respawn = Respawn\n[other]\nrespawn=Not this one\n";

    #[test]
    fn a_value_is_read_from_its_own_section_only() {
        assert_eq!(cfg_value(CFG, "gui-game-finished", "lost").as_deref(), Some("You have been defeated"));
        assert_eq!(cfg_value(CFG, "gui-game-finished", "respawn").as_deref(), Some("Respawn"));
        assert_eq!(cfg_value(CFG, "other", "respawn").as_deref(), Some("Not this one"));
        assert_eq!(cfg_value(CFG, "gui-game-finished", "missing"), None);
        assert_eq!(cfg_value(CFG, "missing", "lost"), None);
    }

    #[test]
    fn the_words_come_from_the_death_section() {
        let words = words_from_cfg(CFG).unwrap();
        assert_eq!(words, DeathWords { title: "You have been defeated".into(), respawn: "Respawn".into() });
        assert!(words_from_cfg("[gui-game-finished]\nlost=x\n").is_err(), "no respawn is an error");
    }

    #[test]
    fn a_font_is_the_first_file_of_its_key() {
        let info = r#"{"font": {"default-bold": ["__core__/fonts/A-Bold.ttf", "__core__/fonts/B.ttf"],
            "default-semibold": ["__core__/fonts/C-SemiBold.ttf"], "empty": []}}"#;
        assert_eq!(font_from_info(info, "default-bold").unwrap(), "__core__/fonts/A-Bold.ttf");
        assert_eq!(font_from_info(info, "default-semibold").unwrap(), "__core__/fonts/C-SemiBold.ttf");
        assert!(font_from_info(info, "empty").is_err());
        assert!(font_from_info(info, "missing").is_err());
        assert!(font_from_info("not json", "default-bold").is_err());
    }

    #[test]
    fn a_font_has_all_its_files_in_order() {
        let info = r#"{"font": {"default": ["__core__/fonts/A.ttf", "__core__/fonts/B.ttf"]}}"#;
        assert_eq!(fonts_from_info(info, "default").unwrap(), ["__core__/fonts/A.ttf", "__core__/fonts/B.ttf"]);
        assert!(fonts_from_info(info, "missing").is_err());
    }
}
