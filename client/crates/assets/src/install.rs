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

/// The data dump for this install and mod set: from the cache, or made now. `mods` is the
/// running game's active mods and versions (the bridge's `welcome` says them). Blocks while
/// Factorio runs (seconds for vanilla), so call it off the render thread.
pub fn ensure_dump(install: &Install, mods: &BTreeMap<String, String>) -> Result<PathBuf> {
    let mut key = Fnv::new();
    key.write(install.version()?.as_bytes());
    for (name, version) in mods {
        key.write(name.as_bytes());
        key.write(version.as_bytes());
    }
    let settings = install.mods_dir().join("mod-settings.dat");
    key.write(&std::fs::read(&settings).unwrap_or_default());

    let dir = cache_dir()?.join("dumps").join(format!("{:016x}", key.0));
    let dump = dir.join("data-raw-dump.json");
    if dump.is_file() {
        log::info!("prototype data: cached {}", dump.display());
        return Ok(dump);
    }
    log::info!("prototype data: running factorio --dump-data for {} mods", mods.len());
    let work = cache_dir()?.join("dump-work");
    std::fs::create_dir_all(&work)?;
    let config = work.join("config.ini");
    std::fs::write(
        &config,
        format!("[path]\nread-data={}\nwrite-data={}\n", install.data_dir().display(), work.display()),
    )?;
    let started = std::time::Instant::now();
    let out = Command::new(install.binary())
        .arg("--config")
        .arg(&config)
        .arg("--mod-directory")
        .arg(install.mods_dir())
        .arg("--dump-data")
        .output()
        .context("starting factorio --dump-data")?;
    let made = work.join("script-output/data-raw-dump.json");
    if !out.status.success() || !made.is_file() {
        let log = String::from_utf8_lossy(&out.stdout);
        let tail: Vec<&str> = log.lines().rev().take(15).collect();
        bail!(
            "factorio --dump-data failed ({}):\n{}",
            out.status,
            tail.into_iter().rev().collect::<Vec<_>>().join("\n")
        );
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::rename(&made, &dump).or_else(|_| std::fs::copy(&made, &dump).map(|_| ()))?;
    std::fs::write(dir.join("mods.txt"), mods.iter().map(|(n, v)| format!("{n} {v}\n")).collect::<String>())?;
    log::info!("prototype data: made in {:.1}s, cached {}", started.elapsed().as_secs_f64(), dump.display());
    Ok(dump)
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
    fn config_dir_from_without_the_line() {
        assert_eq!(config_dir_from("nothing", Path::new("/f"), Path::new("/h")), None);
    }
}
