//! The bridge wire protocol (unleashed-bridge `docs/PROTOCOL.md`), and a network thread that keeps
//! a session with the bridge.
//!
//! JSON lines only for now (binary frames come next). The thread owns the UDP socket. It says
//! `hello` every second, puts reliable messages back in order, asks for lost ones (`nack`) and
//! falls back to `resync`. The caller gets decoded messages in order through [`Connection::poll`].

pub mod binary;
pub mod messages;

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};

pub use messages::*;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_BRIDGE_PORT: u16 = 34200;
/// Ports a client may bind (one per client on the machine).
pub const CLIENT_PORTS: std::ops::RangeInclusive<u16> = 34201..=34208;
/// How far from the player, in tiles, the bridge sends decoratives (`dd` in hello).
pub const DECORATIVE_DISTANCE: u32 = 96;
/// Most chunk keys in one `bre` message.
const REREAD_BATCH: usize = 512;
/// Most splitter sides in one `bsx` message.
const HINT_ASK_BATCH: usize = 64;

const HELLO_EVERY: Duration = Duration::from_secs(1);
/// How long a reliable gap may stay open after a `nack` before falling back to `resync`.
const NACK_TIMEOUT: Duration = Duration::from_millis(250);
/// The bridge rate-limits `resync` to once every 2 s.
const RESYNC_EVERY: Duration = Duration::from_secs(2);
/// No datagram for this long while connected: the session is considered lost.
const SILENCE_LIMIT: Duration = Duration::from_secs(5);

/// What the network thread reports.
#[derive(Debug)]
pub enum NetEvent {
    /// A message, in order (reliable ones by `r`).
    Message(Envelope),
    /// The bridge went quiet; the thread keeps saying hello and a new `welcome` restarts things.
    Lost,
}

/// What the caller asks the network thread to send.
#[derive(Debug, Clone)]
pub enum Command {
    /// Stream the square of chunks around `centre` reaching `radius` chunks out.
    Subscribe { centre: (i32, i32), radius: u32 },
    /// Centre (tiles) and radius (tiles) for movers and machine states.
    Focus { x: f64, y: f64, radius: f64 },
    /// Ask the bridge to read these belt lanes again (`bre`), when a drift check disagrees.
    /// Not resent after a new session: the lanes it names belong to the old one.
    Reread { keys: Vec<i64> },
    /// Ask the bridge for these splitter sides' crossing hints (`bsx`): the client doesn't know their
    /// alternation yet. Not resent after a new session.
    HintAsks { sides: Vec<(u64, u8)> },
}

pub struct Connection {
    events: Receiver<NetEvent>,
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
    pub local_port: u16,
}

impl Connection {
    /// Binds the first free client port and starts the network thread. With `binary`, asks the
    /// bridge for binary frames (cheaper for the game to write) instead of JSON text.
    pub fn start(bridge_port: u16, binary: bool) -> Result<Self> {
        let socket = CLIENT_PORTS
            .clone()
            .find_map(|p| UdpSocket::bind((Ipv4Addr::LOCALHOST, p)).ok())
            .with_context(|| format!("all client ports {CLIENT_PORTS:?} are taken"))?;
        let local_port = socket.local_addr()?.port();
        socket.set_read_timeout(Some(Duration::from_millis(10)))?;
        let bridge = SocketAddr::from((Ipv4Addr::LOCALHOST, bridge_port));
        let (event_tx, events) = mpsc::channel();
        let (commands, command_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("net".into())
            .spawn(move || Session::new(socket, bridge, binary, event_tx, command_rx).run())?;
        Ok(Self { events, commands, thread: Some(thread), local_port })
    }

    /// Everything received since the last call, in order.
    pub fn poll(&self) -> Vec<NetEvent> {
        let mut out = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(e) => out.push(e),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return out,
            }
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Dropping the command sender ends the thread, which says `bye`.
        let (dead, _) = mpsc::channel();
        self.commands = dead;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Session {
    socket: UdpSocket,
    bridge: SocketAddr,
    events: Sender<NetEvent>,
    commands: Receiver<Command>,
    sid: String,
    /// Ask for binary frames (`bin` in hello) rather than JSON text.
    binary: bool,
    welcomed: bool,
    last_hello: Option<Instant>,
    last_datagram: Instant,
    /// The next reliable sequence number to deliver.
    expected_r: u64,
    /// Reliable messages that arrived ahead of a gap, by `r`.
    held: BTreeMap<u64, Envelope>,
    gap_since: Option<Instant>,
    last_resync: Option<Instant>,
    /// Resent after every `welcome`: a new session starts with no subscriptions.
    last_sub: Option<Value>,
    last_focus: Option<Value>,
}

impl Session {
    fn new(
        socket: UdpSocket,
        bridge: SocketAddr,
        binary: bool,
        events: Sender<NetEvent>,
        commands: Receiver<Command>,
    ) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        Self {
            socket,
            bridge,
            events,
            commands,
            binary,
            sid: format!("unleashed-{}-{:x}", std::process::id(), nanos),
            welcomed: false,
            last_hello: None,
            last_datagram: Instant::now(),
            expected_r: 0,
            held: BTreeMap::new(),
            gap_since: None,
            last_resync: None,
            last_sub: None,
            last_focus: None,
        }
    }

    fn run(mut self) {
        let mut buf = vec![0u8; 65_536];
        loop {
            let now = Instant::now();
            if self.last_hello.is_none_or(|t| now - t >= HELLO_EVERY) {
                self.send(&self.hello());
                self.last_hello = Some(now);
            }
            loop {
                match self.commands.try_recv() {
                    Ok(c) => self.command(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.send(&json!({"t": "bye"}));
                        return;
                    }
                }
            }
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) if from == self.bridge => {
                    self.last_datagram = Instant::now();
                    if let Err(e) = self.datagram(&buf[..n]) {
                        log::warn!("bad datagram: {e:#}");
                    }
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => log::warn!("receive failed: {e}"),
            }
            self.check_gap();
            if self.welcomed && self.last_datagram.elapsed() > SILENCE_LIMIT {
                log::warn!("the bridge went quiet; waiting for it");
                self.welcomed = false;
                self.held.clear();
                self.gap_since = None;
                if self.events.send(NetEvent::Lost).is_err() {
                    return;
                }
            }
        }
    }

    fn hello(&self) -> Value {
        let mut m = json!({"t": "hello", "v": PROTOCOL_VERSION, "sid": self.sid, "w": self.welcomed as u8, "b": 1});
        if self.binary {
            m["bin"] = json!(binary::WIRE_VERSION);
        }
        hello_fields(&mut m);
        m
    }

    fn send(&self, msg: &Value) {
        if let Err(e) = self.socket.send_to(msg.to_string().as_bytes(), self.bridge) {
            log::debug!("send failed: {e}");
        }
    }

    fn command(&mut self, c: Command) {
        let msgs = match c {
            Command::Subscribe { centre: (cx, cy), radius } => {
                let r = radius as i32;
                let rows: Vec<Value> = (cy - r..=cy + r).map(|row| json!([row, cx - r, 2 * r + 1])).collect();
                let m = json!({"t": "sub", "o": [cx, cy], "r": radius, "w": rows});
                self.last_sub = Some(m.clone());
                vec![m]
            }
            Command::Focus { x, y, radius } => {
                let m = json!({"t": "focus", "x": (x * FIXED_ONE).round() as i64, "y": (y * FIXED_ONE).round() as i64, "r": radius.round() as i64});
                self.last_focus = Some(m.clone());
                vec![m]
            }
            Command::Reread { keys } => keys.chunks(REREAD_BATCH).map(|l| json!({"t": "bre", "l": l})).collect(),
            Command::HintAsks { sides } => hint_ask_messages(&sides),
        };
        if self.welcomed {
            for m in &msgs {
                self.send(m);
            }
        }
    }

    fn datagram(&mut self, data: &[u8]) -> Result<()> {
        if data.first() == Some(&binary::WIRE_MAGIC) {
            for v in binary::decode_datagram(data)? {
                match parse_value(v) {
                    Ok(env) => self.message(env),
                    Err(e) => log::warn!("skipped a message: {e:#}"),
                }
            }
            return Ok(());
        }
        let text = std::str::from_utf8(data).context("not UTF-8")?;
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            match parse_line(line) {
                Ok(env) => self.message(env),
                Err(e) => log::warn!("skipped a message: {e:#}"),
            }
        }
        Ok(())
    }

    fn message(&mut self, env: Envelope) {
        if let ServerMsg::Welcome(w) = &env.msg {
            // A (new) session: reliable numbering restarts at the welcome's own `r`.
            log::info!(
                "welcome: protocol {}, bridge {}, surface {}, {}",
                w.v,
                w.r#mod,
                w.surface,
                w.bin.map_or("JSON text".to_string(), |v| format!("binary frames (wire {v})"))
            );
            self.welcomed = true;
            self.held.clear();
            self.gap_since = None;
            self.expected_r = env.r.map_or(1, |r| r + 1);
            self.deliver(env);
            for m in [self.last_sub.clone(), self.last_focus.clone()].into_iter().flatten() {
                self.send(&m);
            }
            return;
        }
        let Some(r) = env.r else {
            self.deliver(env);
            return;
        };
        if !self.welcomed || r < self.expected_r {
            return; // before the session, or a duplicate
        }
        if r > self.expected_r {
            self.held.insert(r, env);
            if self.gap_since.is_none() {
                self.gap_since = Some(Instant::now());
                self.nack();
            }
            return;
        }
        self.deliver(env);
        self.expected_r += 1;
        while let Some(next) = self.held.remove(&self.expected_r) {
            self.deliver(next);
            self.expected_r += 1;
        }
        self.gap_since = None;
        if !self.held.is_empty() {
            self.gap_since = Some(Instant::now());
            self.nack();
        }
    }

    /// Asks for the missing reliable messages before the first held one (at most 64).
    fn nack(&self) {
        let Some((&first_held, _)) = self.held.first_key_value() else { return };
        let missing: Vec<u64> = (self.expected_r..first_held).take(64).collect();
        log::debug!("nack {missing:?}");
        self.send(&json!({"t": "nack", "r": missing}));
    }

    fn check_gap(&mut self) {
        let Some(since) = self.gap_since else { return };
        if since.elapsed() < NACK_TIMEOUT || self.last_resync.is_some_and(|t| t.elapsed() < RESYNC_EVERY) {
            return;
        }
        log::warn!("reliable message {} still missing; asking for a full resync", self.expected_r);
        self.send(&json!({"t": "resync", "full": 1}));
        self.last_resync = Some(Instant::now());
        self.gap_since = None;
    }

    fn deliver(&self, env: Envelope) {
        let _ = self.events.send(NetEvent::Message(env));
    }
}

/// The `bsx` messages for these splitter sides: `s` holds each side's unit and side, flat, and a
/// message has at most `HINT_ASK_BATCH` sides.
fn hint_ask_messages(sides: &[(u64, u8)]) -> Vec<Value> {
    sides
        .chunks(HINT_ASK_BATCH)
        .map(|chunk| {
            let s: Vec<u64> = chunk.iter().flat_map(|&(unit, side)| [unit, u64::from(side)]).collect();
            json!({"t": "bsx", "s": s})
        })
        .collect()
}

/// The streams this client asks for in `hello`: decoratives, the belt simulation, inserter events
/// and the items inserters have placed.
fn hello_fields(m: &mut Value) {
    m["dc"] = json!(1);
    m["dd"] = json!(DECORATIVE_DISTANCE);
    m["bs"] = json!(1);
    m["ie"] = json!(1);
    m["ho"] = json!(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_asks_for_the_new_streams() {
        let mut m = json!({"t": "hello"});
        hello_fields(&mut m);
        assert_eq!(m["dc"], 1);
        assert_eq!(m["dd"], 96);
        assert_eq!(m["bs"], 1);
        assert_eq!(m["ie"], 1);
        assert_eq!(m["ho"], 1);
    }

    #[test]
    fn hint_asks_go_in_batches_of_64_sides() {
        let sides: Vec<(u64, u8)> = (0..65).map(|unit| (unit, 1)).collect();
        let msgs = hint_ask_messages(&sides);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["t"], "bsx");
        let first = msgs[0]["s"].as_array().unwrap();
        assert_eq!(first.len(), 128);
        assert_eq!(first[0], 0);
        assert_eq!(first[1], 1);
        assert_eq!(first[126], 63);
        assert_eq!(msgs[1]["s"], json!([64, 1]));
    }
}
