//! The Factorio process that runs the bridge, found through its UDP port, and what its log says.
//!
//! The game keeps `factorio-current.log` open in its write-data folder, and its first lines name
//! the `config.ini` it loaded and its data folder. The client reads those, so keybinds and the
//! install come from the game the user actually runs, not from a guess. Linux only for now: other
//! systems get `None`.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// How much of the log is read: the paths are in its first lines.
#[cfg(target_os = "linux")]
const LOG_LIMIT: u64 = 64 * 1024;

/// A running Factorio game, as its process and log say.
#[derive(Debug, Clone, PartialEq)]
pub struct RunningGame {
    pub pid: u32,
    /// The log the game keeps open (`factorio-current.log`).
    pub log: PathBuf,
    /// The `config.ini` it loaded (`Config path:`).
    pub config: Option<PathBuf>,
    /// Its data folder (`Read data path:`); the install is this folder's parent.
    pub read_data: Option<PathBuf>,
}

impl RunningGame {
    /// The install folder (the read data path's parent), when the log named one.
    pub fn install_root(&self) -> Option<PathBuf> {
        self.read_data.as_ref()?.parent().map(Path::to_path_buf)
    }
}

/// The local Factorio process with a UDP socket on `port`, and what its log says. None when there
/// is none (the game runs elsewhere, or not on Linux), or its log can't be found or read.
pub fn find(port: u16) -> Option<RunningGame> {
    #[cfg(target_os = "linux")]
    {
        find_linux(port)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = port;
        None
    }
}

/// The inode of a socket bound to local `port` in a `/proc/net/udp` or `udp6` text.
pub fn udp_inode(table: &str, port: u16) -> Option<u64> {
    table.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // The header's `local_address` has no port, so it fails to parse and is skipped.
        let (_, hex_port) = fields.get(1)?.rsplit_once(':')?;
        if u16::from_str_radix(hex_port, 16).ok()? != port {
            return None;
        }
        let inode: u64 = fields.get(9)?.parse().ok()?;
        (inode != 0).then_some(inode)
    })
}

/// `Config path:` and `Read data path:` from a log's text (first 100 lines).
pub fn log_paths(log: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut config = None;
    let mut read_data = None;
    for line in log.lines().take(100) {
        if config.is_none()
            && let Some(rest) = after(line, "Config path: ")
        {
            config = Some(PathBuf::from(rest));
        }
        if read_data.is_none()
            && let Some(rest) = after(line, "Read data path: ")
        {
            read_data = Some(PathBuf::from(rest));
        }
    }
    (config, read_data)
}

/// The text after `marker` in `line`, trimmed; None when the marker isn't there or nothing follows.
fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let (_, rest) = line.split_once(marker)?;
    let rest = rest.trim();
    (!rest.is_empty()).then_some(rest)
}

/// The paths of each link in a process's `fd` folder (unreadable links are skipped).
#[cfg(target_os = "linux")]
fn fd_links(fd_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(fd_dir) else { return Vec::new() };
    entries.flatten().filter_map(|e| std::fs::read_link(e.path()).ok()).collect()
}

#[cfg(target_os = "linux")]
fn find_linux(port: u16) -> Option<RunningGame> {
    let inode = ["/proc/net/udp", "/proc/net/udp6"].iter().find_map(|path| {
        let table = std::fs::read_to_string(path).ok()?;
        udp_inode(&table, port)
    });
    let Some(inode) = inode else {
        log::info!("no local UDP socket on port {port}, so no running Factorio found");
        return None;
    };
    let socket = PathBuf::from(format!("socket:[{inode}]"));
    // Several processes can hold one socket (a wrapper, an inherited fd): the game is the one that
    // also has its log open.
    let log_name = OsStr::new("factorio-current.log");
    let mut holders = 0;
    let found = std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let pid: u32 = e.file_name().to_str()?.parse().ok()?;
        let links = fd_links(&e.path().join("fd"));
        if !links.contains(&socket) {
            return None;
        }
        holders += 1;
        let log = links.into_iter().find(|l| l.file_name() == Some(log_name))?;
        Some((pid, log))
    });
    let Some((pid, log)) = found else {
        log::info!(
            "{holders} process(es) hold socket {inode} (the bridge's port), none with a factorio-current.log: \
             no running Factorio found"
        );
        return None;
    };
    let text = match File::open(&log).and_then(|f| {
        let mut buf = Vec::new();
        f.take(LOG_LIMIT).read_to_end(&mut buf).map(|_| buf)
    }) {
        Ok(text) => text,
        Err(e) => {
            log::info!("can't read {} for pid {pid}: {e}", log.display());
            return None;
        }
    };
    let (config, read_data) = log_paths(&String::from_utf8_lossy(&text));
    let shown = |p: &Option<PathBuf>| p.as_ref().map_or("unknown".to_string(), |p| p.display().to_string());
    log::info!("running Factorio (pid {pid}): config {}, data {}", shown(&config), shown(&read_data));
    Some(RunningGame { pid, log, config, read_data })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UDP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
         1234: 0100007F:8598 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 987654 2 0000000000000000 0\n";

    const LOG: &str = "   0.006 Program arguments: \"/home/u/factorio/bin/x64/factorio\" \"--start-server\"\n\
         0.006 Config path: /home/u/factorio/config/config.ini\n\
         0.006 Read data path: /home/u/factorio/data\n\
         0.006 Write data path: /home/u/factorio [377101/1876180MB]\n\
         0.006 Binaries path: /home/u/factorio/bin\n";

    #[test]
    fn udp_inode_finds_the_port() {
        assert_eq!(udp_inode(UDP, 34200), Some(987654));
        assert_eq!(udp_inode(UDP, 34201), None);
    }

    #[test]
    fn udp_inode_skips_inode_zero() {
        let table = UDP.replace(" 987654 ", " 0 ");
        assert_eq!(udp_inode(&table, 34200), None);
    }

    #[test]
    fn log_paths_reads_the_two_paths() {
        assert_eq!(
            log_paths(LOG),
            (Some(PathBuf::from("/home/u/factorio/config/config.ini")), Some(PathBuf::from("/home/u/factorio/data")),)
        );
    }

    #[test]
    fn log_paths_of_nothing_is_none() {
        assert_eq!(log_paths(""), (None, None));
    }

    #[test]
    fn log_paths_ignores_lines_after_the_first_hundred() {
        let text = format!("{}{LOG}", "filler\n".repeat(100));
        assert_eq!(log_paths(&text), (None, None));
    }

    #[test]
    fn install_root_is_the_data_folders_parent() {
        let game = RunningGame {
            pid: 1,
            log: PathBuf::from("/x/factorio-current.log"),
            config: None,
            read_data: Some(PathBuf::from("/s/Factorio/data")),
        };
        assert_eq!(game.install_root(), Some(PathBuf::from("/s/Factorio")));
        let none = RunningGame { read_data: None, ..game };
        assert_eq!(none.install_root(), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn own_socket_is_found_in_proc() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        let table = std::fs::read_to_string("/proc/net/udp").unwrap();
        let inode = udp_inode(&table, port).expect("the test's socket is in /proc/net/udp");
        let link = PathBuf::from(format!("socket:[{inode}]"));
        assert!(fd_links(Path::new("/proc/self/fd")).contains(&link));
        // The test process has no factorio-current.log, so it isn't a running game.
        assert_eq!(find(port), None);
    }
}
