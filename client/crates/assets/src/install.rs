//! The user's Factorio install, and the prototype data dump (`factorio --dump-data`) made from it.
//!
//! The dump is the source of truth for graphics (PLAN.md, "Designing for Space Age and arbitrary
//! mods"). The client makes it itself, in a user-data folder of its own so it can run while the
//! game is running (the game locks its own folder), and caches it keyed on everything that changes
//! it: the game version, the active mods and their versions, and the mod settings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

use crate::death::cfg_value;

pub struct Install {
    pub root: PathBuf,
}

impl Install {
    /// The install at `path`, or `~/factorio` when none is given. Only the self-contained zip/tar
    /// layout is supported for now (data/, mods/ and bin/ under one folder).
    pub fn find(path: Option<PathBuf>) -> Result<Self> {
        let root = match path {
            Some(p) => p,
            None => home()?.join("factorio"),
        };
        let install = Self { root };
        ensure!(
            install.binary().is_file() && install.data_dir().join("base").is_dir(),
            "no Factorio install at {} (expected bin/x64/factorio and data/base; use --factorio PATH)",
            install.root.display()
        );
        Ok(install)
    }

    pub fn binary(&self) -> PathBuf {
        self.root.join("bin/x64/factorio")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.root.join("mods")
    }

    /// The game's version, from the base mod's info.json.
    pub fn version(&self) -> Result<String> {
        let path = self.data_dir().join("base/info.json");
        let info: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path)?).with_context(|| format!("reading {}", path.display()))?;
        info["version"].as_str().map(str::to_string).context("base/info.json has no version")
    }

    /// The user's `config.ini`: where the install's `config-path.cfg` puts it, else
    /// `~/.factorio/config/config.ini`. The file may not exist.
    pub fn config_ini(&self) -> PathBuf {
        let home = home().unwrap_or_else(|_| PathBuf::from("."));
        if let Ok(text) = std::fs::read_to_string(self.root.join("config-path.cfg"))
            && let Some(dir) = config_dir_from(&text, &self.root, &home)
        {
            return dir.join("config.ini");
        }
        home.join(".factorio/config/config.ini")
    }

    /// The language the interface and the names are in: `[general] locale=` of `config` (the running game's, as
    /// the keybinds are read), else the locale variables, else English. See [`language_from`].
    pub fn language(&self, config: Option<&Path>) -> String {
        let configured =
            config.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|text| cfg_value(&text, "general", "locale"));
        let locale =
            ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|var| std::env::var(var).ok().filter(|v| !v.is_empty()));
        let folders = self.data_dir().join("core/locale");
        language_from(configured.as_deref(), locale.as_deref(), |name| folders.join(name).is_dir())
    }

    /// Resolves a Factorio file path such as `__base__/graphics/entity/x.png`. Mods in folders are
    /// supported; zipped mods are not yet.
    pub fn resolve(&self, path: &str) -> Result<PathBuf> {
        let rest = path.strip_prefix("__").context("not a __mod__/ path")?;
        let (name, file) = rest.split_once("__/").context("not a __mod__/ path")?;
        let in_data = self.data_dir().join(name).join(file);
        if in_data.exists() {
            return Ok(in_data);
        }
        let in_mods = self.mods_dir().join(name).join(file);
        if in_mods.exists() {
            return Ok(in_mods);
        }
        bail!("can't find {path} (zipped mods aren't read yet)")
    }
}

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).context("HOME isn't set")
}

/// The language for the interface: the configured `locale` when it is set and not `auto`; else the first
/// locale variable that is set (`locale`), as its folder name (`de_DE.UTF-8` is `de-DE`, else `de`); else
/// `en`. `has_folder` tells whether the game has a locale folder of that name.
pub fn language_from(configured: Option<&str>, locale: Option<&str>, has_folder: impl Fn(&str) -> bool) -> String {
    if let Some(name) = configured.filter(|v| !v.is_empty() && *v != "auto") {
        return name.to_string();
    }
    locale.into_iter().flat_map(locale_candidates).find(|name| has_folder(name)).unwrap_or_else(|| "en".to_string())
}

/// The folder names a locale variable can mean, most exact first: `de_DE.UTF-8` gives `de-DE` and `de`. The
/// encoding and modifier (`.UTF-8`, `@euro`) are left out, and so is anything that isn't a plain name.
pub fn locale_candidates(value: &str) -> Vec<String> {
    let base = value.split(['.', '@']).next().unwrap_or("");
    let mut names = Vec::new();
    if let Some((lang, country)) = base.split_once('_') {
        names.push(format!("{lang}-{country}"));
    }
    if let Some(lang) = base.split('_').next() {
        names.push(lang.to_string());
    }
    names.retain(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    names
}

/// The config folder `config-path.cfg`'s text names: its `config-path=` value with
/// `__PATH__executable__` replaced by `<root>/bin/x64` and `__PATH__system-write-data__` by
/// `<home>/.factorio`. None when the text has no `config-path=` line.
pub fn config_dir_from(cfg: &str, root: &Path, home: &Path) -> Option<PathBuf> {
    let value = cfg.lines().map(str::trim).find_map(|l| l.strip_prefix("config-path="))?.trim();
    let value = value
        .replace("__PATH__executable__", &root.join("bin/x64").to_string_lossy())
        .replace("__PATH__system-write-data__", &home.join(".factorio").to_string_lossy());
    Some(PathBuf::from(value))
}

/// The client's cache folder (`$XDG_CACHE_HOME/factorio-unleashed`, or `~/.cache/...`).
pub fn cache_dir() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => home()?.join(".cache"),
    };
    Ok(base.join("factorio-unleashed"))
}

/// FNV-1a: a stable hash for cache keys (std's hasher may change between Rust versions).
pub(crate) struct Fnv(pub(crate) u64);

impl Fnv {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    pub(crate) fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        // A separator, so ("ab", "c") and ("a", "bc") differ.
        self.0 = (self.0 ^ 0xff).wrapping_mul(0x0100_0000_01b3);
    }
}

/// The cache folder of the data dump and the words for this install and mod set (`dumps/<key>`). Its key is the
/// game version, the mods and the mod settings. Nothing is made.
fn dump_folder(install: &Install, mods: &BTreeMap<String, String>) -> Result<PathBuf> {
    let mut key = Fnv::new();
    key.write(install.version()?.as_bytes());
    for (name, version) in mods {
        key.write(name.as_bytes());
        key.write(version.as_bytes());
    }
    let settings = install.mods_dir().join("mod-settings.dat");
    key.write(&std::fs::read(&settings).unwrap_or_default());
    Ok(cache_dir()?.join("dumps").join(format!("{:016x}", key.0)))
}

/// Runs `factorio <flag>` with the install's data and mods, in the client's work folder of this process
/// (`dump-work-<pid>`), and calls `read` with that folder's `script-output` once every file in `made` is there. The
/// folder is removed afterwards, whatever `read` gave. `locale` sets the config's `[general] locale=`, when given.
/// Blocks while Factorio runs, so call it off the render thread.
fn run_dump<T>(
    install: &Install,
    flag: &str,
    locale: Option<&str>,
    made: &[String],
    read: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let work = cache_dir()?.join(format!("dump-work-{}", std::process::id()));
    // A folder left by an earlier process with the same id must not pass its files for this run's.
    let _ = std::fs::remove_dir_all(&work);
    let result = dump_into(install, &work, flag, locale, made).and_then(|written| read(&written));
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The run of [`run_dump`] in `work`: the config is written there, and the output folder is returned once the files
/// in `made` are there.
fn dump_into(install: &Install, work: &Path, flag: &str, locale: Option<&str>, made: &[String]) -> Result<PathBuf> {
    std::fs::create_dir_all(work)?;
    let config = work.join("config.ini");
    let mut text = format!("[path]\nread-data={}\nwrite-data={}\n", install.data_dir().display(), work.display());
    if let Some(locale) = locale {
        text.push_str(&format!("[general]\nlocale={locale}\n"));
    }
    std::fs::write(&config, text)?;
    let written = work.join("script-output");
    let out = Command::new(install.binary())
        .arg("--config")
        .arg(&config)
        .arg("--mod-directory")
        .arg(install.mods_dir())
        .arg(flag)
        .output()
        .with_context(|| format!("starting factorio {flag}"))?;
    if !out.status.success() || !made.iter().all(|file| written.join(file).is_file()) {
        let log = String::from_utf8_lossy(&out.stdout);
        let tail: Vec<&str> = log.lines().rev().take(15).collect();
        bail!("factorio {flag} failed ({}):\n{}", out.status, tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    Ok(written)
}

/// A temporary name beside `path`, for a file that is written whole and then renamed into place.
fn temp_beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp-{}", std::process::id()));
    path.with_file_name(name)
}

/// Writes `bytes` to `path` through a temporary file beside it, renamed into place, so that no reader sees part of it.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = temp_beside(path);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).with_context(|| format!("putting {} in place", path.display()))
}

/// Copies `from` to `path` the same way as [`write_whole`].
fn copy_whole(from: &Path, path: &Path) -> Result<()> {
    let tmp = temp_beside(path);
    std::fs::copy(from, &tmp)?;
    std::fs::rename(&tmp, path).with_context(|| format!("putting {} in place", path.display()))
}

/// Whether a cached words file can be used: it parses and has the `entity` kind, which a file made before the
/// entities were dumped lacks, and the others (see [`words_have_entities`]). Such a file is made again.
fn cached_words_readable(path: &Path) -> bool {
    path.is_file() && load_dump(path).is_ok_and(|words| words_have_entities(&words))
}

/// Whether a joined words value has the `entity`, `technology`, `quality`, `virtual-signal`, `tile` and `shortcut`
/// kinds (see [`cached_words_readable`]).
fn words_have_entities(words: &serde_json::Value) -> bool {
    ["entity", "technology", "quality", "virtual-signal", "tile", "shortcut"]
        .iter()
        .all(|kind| words.get(kind).is_some())
}

/// The data dump for this install and mod set: from the cache, or made now. `mods` is the
/// running game's active mods and versions (the bridge's `welcome` says them). Blocks while
/// Factorio runs (seconds for vanilla), so call it off the render thread.
pub fn ensure_dump(install: &Install, mods: &BTreeMap<String, String>) -> Result<PathBuf> {
    let dir = dump_folder(install, mods)?;
    let dump = dir.join("data-raw-dump.json");
    if dump.is_file() {
        log::info!("prototype data: cached {}", dump.display());
        return Ok(dump);
    }
    log::info!("prototype data: running factorio --dump-data for {} mods", mods.len());
    let started = std::time::Instant::now();
    std::fs::create_dir_all(&dir)?;
    run_dump(install, "--dump-data", None, &["data-raw-dump.json".to_string()], |written| {
        copy_whole(&written.join("data-raw-dump.json"), &dump)
    })?;
    write_whole(&dir.join("mods.txt"), mods.iter().map(|(n, v)| format!("{n} {v}\n")).collect::<String>().as_bytes())?;
    log::info!("prototype data: made in {:.1}s, cached {}", started.elapsed().as_secs_f64(), dump.display());
    Ok(dump)
}

/// The prototype names and descriptions in `language` (`words-<language>.json`, beside the data dump): from the
/// cache, or made now by `factorio --dump-prototype-locale` and joined from its four kinds of file. A cached file
/// that can't be read is made again. Call it after [`ensure_dump`] has made the cache folder's data, off the render
/// thread.
pub fn ensure_words(install: &Install, mods: &BTreeMap<String, String>, language: &str) -> Result<PathBuf> {
    let dir = dump_folder(install, mods)?;
    let words = dir.join(format!("words-{language}.json"));
    if cached_words_readable(&words) {
        log::info!("prototype words: cached {}", words.display());
        return Ok(words);
    }
    if words.is_file() {
        log::warn!("prototype words: the cached {} can't be read or has no entities, making it again", words.display());
    }
    log::info!("prototype words: running factorio --dump-prototype-locale in {language}");
    let started = std::time::Instant::now();
    let kinds = [
        "item",
        "recipe",
        "fluid",
        "item-group",
        "entity",
        "technology",
        "quality",
        "virtual-signal",
        "tile",
        "shortcut",
    ];
    let files: Vec<String> = kinds.iter().map(|kind| format!("{kind}-locale.json")).collect();
    let joined = run_dump(install, "--dump-prototype-locale", Some(language), &files, |written| {
        let mut joined = serde_json::Map::new();
        for (kind, file) in kinds.iter().zip(&files) {
            joined.insert(kind.to_string(), load_dump(&written.join(file))?);
        }
        Ok(serde_json::to_vec(&serde_json::Value::Object(joined))?)
    })?;
    std::fs::create_dir_all(&dir)?;
    write_whole(&words, &joined)?;
    log::info!("prototype words: made in {:.1}s, cached {}", started.elapsed().as_secs_f64(), words.display());
    Ok(words)
}

/// Reads a dump file.
pub fn load_dump(path: &Path) -> Result<serde_json::Value> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_words_need_the_entity_kind() {
        let old = serde_json::json!({"item": {"names": {}}, "recipe": {"names": {}}});
        assert!(!words_have_entities(&old), "a cache from before the entities is made again");
        let no_tech = serde_json::json!({"item": {}, "entity": {"names": {"pipe": "Pipe"}}});
        assert!(!words_have_entities(&no_tech), "a cache from before the technologies is made again");
        let no_quality = serde_json::json!({"item": {}, "entity": {}, "technology": {}});
        assert!(!words_have_entities(&no_quality), "a cache from before the qualities is made again");
        let no_signals = serde_json::json!({"item": {}, "entity": {}, "technology": {}, "quality": {}});
        assert!(!words_have_entities(&no_signals), "a cache from before the virtual signals is made again");
        let no_tiles = serde_json::json!({
            "item": {},
            "entity": {},
            "technology": {},
            "quality": {},
            "virtual-signal": {}
        });
        assert!(!words_have_entities(&no_tiles), "a cache from before the tiles is made again");
        let no_shortcuts = serde_json::json!({
            "item": {},
            "entity": {},
            "technology": {},
            "quality": {},
            "virtual-signal": {},
            "tile": {}
        });
        assert!(!words_have_entities(&no_shortcuts), "a cache from before the shortcuts is made again");
        let new = serde_json::json!({
            "item": {},
            "entity": {"names": {"pipe": "Pipe"}},
            "technology": {},
            "quality": {},
            "virtual-signal": {},
            "tile": {"names": {"concrete": "Concrete"}},
            "shortcut": {"names": {"copy-tool": "Copy"}}
        });
        assert!(words_have_entities(&new));
        assert!(!cached_words_readable(Path::new("/nonexistent/words-en.json")));
    }

    #[test]
    fn config_dir_from_executable_path() {
        let cfg = "config-path=__PATH__executable__/../../config\nuse-system=false";
        assert_eq!(
            config_dir_from(cfg, Path::new("/f"), Path::new("/h")),
            Some(PathBuf::from("/f/bin/x64/../../config"))
        );
    }

    #[test]
    fn config_dir_from_system_write_data() {
        let cfg = "config-path=__PATH__system-write-data__/config";
        assert_eq!(config_dir_from(cfg, Path::new("/f"), Path::new("/h")), Some(PathBuf::from("/h/.factorio/config")));
    }

    #[test]
    fn a_locale_variable_names_its_folder_most_exact_first() {
        assert_eq!(locale_candidates("de_DE.UTF-8"), ["de-DE", "de"]);
        assert_eq!(locale_candidates("pt_BR"), ["pt-BR", "pt"]);
        assert_eq!(locale_candidates("fr@euro"), ["fr"]);
        assert_eq!(locale_candidates("C"), ["C"]);
        assert!(locale_candidates("").is_empty());
        assert!(locale_candidates("../x").is_empty(), "only plain names are folders");
    }

    #[test]
    fn the_language_is_the_configured_one_then_the_locale_then_english() {
        let folders = ["en", "de", "pt-BR", "pt"];
        let has = |name: &str| folders.contains(&name);
        assert_eq!(language_from(Some("fr"), Some("de_DE"), has), "fr", "a set locale= wins, folder or not");
        assert_eq!(language_from(Some("auto"), Some("de_DE.UTF-8"), has), "de");
        assert_eq!(language_from(Some(""), Some("pt_BR"), has), "pt-BR");
        assert_eq!(
            language_from(None, Some("pt_PT"), has),
            "pt",
            "the language's own folder when the country's is missing"
        );
        assert_eq!(language_from(None, Some("C"), has), "en");
        assert_eq!(language_from(None, None, has), "en");
    }

    #[test]
    fn config_dir_from_without_the_line() {
        assert_eq!(config_dir_from("nothing", Path::new("/f"), Path::new("/h")), None);
    }

    #[test]
    fn a_file_is_put_in_place_through_a_temporary_name_beside_it() {
        let path = Path::new("/cache/dumps/abc/words-en.json");
        let tmp = temp_beside(path);
        assert_eq!(tmp.parent(), path.parent(), "the same folder, so the rename is one step");
        assert_ne!(tmp, path);
        assert!(tmp.to_string_lossy().starts_with("/cache/dumps/abc/words-en.json.tmp-"));
    }

    #[test]
    fn a_cached_words_file_needs_json_and_the_entities() {
        let dir = std::env::temp_dir().join(format!("unleashed-install-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.json");
        let bad = dir.join("bad.json");
        let old = dir.join("old.json");
        write_whole(
            &good,
            br#"{"item": {}, "entity": {}, "technology": {}, "quality": {}, "virtual-signal": {}, "tile": {}, "shortcut": {}}"#,
        )
        .unwrap();
        write_whole(&bad, b"{\"item\": ").unwrap();
        write_whole(&old, br#"{"item": {}}"#).unwrap();
        assert!(cached_words_readable(&good));
        assert!(!cached_words_readable(&bad), "a file that doesn't parse is made again");
        assert!(!cached_words_readable(&old), "a file without entities is made again");
        let no_signals = dir.join("no-signals.json");
        write_whole(&no_signals, br#"{"item": {}, "entity": {}, "technology": {}, "quality": {}}"#).unwrap();
        assert!(!cached_words_readable(&no_signals), "a file without virtual signals is made again");
        let no_shortcuts = dir.join("no-shortcuts.json");
        write_whole(
            &no_shortcuts,
            br#"{"item": {}, "entity": {}, "technology": {}, "quality": {}, "virtual-signal": {}, "tile": {}}"#,
        )
        .unwrap();
        assert!(!cached_words_readable(&no_shortcuts), "a file without shortcuts is made again");
        assert!(!cached_words_readable(&dir.join("missing.json")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
