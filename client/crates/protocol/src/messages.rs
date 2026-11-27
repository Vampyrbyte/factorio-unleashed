//! Messages from the bridge (docs/PROTOCOL.md in unleashed-bridge, "Mod → client").
//!
//! Only what the client uses so far is typed; everything else arrives as [`ServerMsg::Other`].

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

/// Positions on the wire are fixed point: 1/256 tile, the engine's own resolution.
pub const FIXED_ONE: f64 = 256.0;

#[derive(Debug, Clone, Deserialize)]
pub struct Welcome {
    /// Protocol version.
    pub v: u32,
    /// The bridge mod's version.
    #[serde(default)]
    pub r#mod: String,
    pub surface: String,
    pub si: u32,
    /// The controlled character's unit number.
    pub u: u64,
    pub x: i64,
    pub y: i64,
    /// The furthest square `sub` the bridge takes, in chunks.
    #[serde(default)]
    pub sq: Option<u32>,
    /// The binary wire version the bridge sends this client, when its hello asked for binary.
    #[serde(default)]
    pub bin: Option<u8>,
    #[serde(default)]
    pub mods: std::collections::BTreeMap<String, String>,
}

/// Entity prototype: `[id, name, type, x1, y1, x2, y2, r, g, b, tile_w, tile_h]`.
/// Box = selection box (tiles, north-facing); colour = map colour.
#[derive(Debug, Clone, Deserialize)]
pub struct ProtoRow(
    pub u32,
    pub String,
    pub String,
    pub f32,
    pub f32,
    pub f32,
    pub f32,
    pub u8,
    pub u8,
    pub u8,
    pub u32,
    pub u32,
);

/// Tile prototype: `[id, name, r, g, b]` (map colour).
#[derive(Debug, Clone, Deserialize)]
pub struct TileProtoRow(pub u32, pub String, pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Deserialize)]
pub struct Parts<T> {
    pub part: u32,
    pub parts: u32,
    pub l: Vec<T>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChunkMsg {
    pub cx: i32,
    pub cy: i32,
    /// Run-length `[id, count, ...]`, row by row, 1024 tiles. Absent for `none` and `same`.
    #[serde(default)]
    pub tiles: Option<Vec<u32>>,
    /// The chunk isn't generated yet.
    #[serde(default)]
    pub none: bool,
    /// The chunk is unchanged since the copy the client offered.
    #[serde(default)]
    pub same: bool,
    #[serde(default)]
    pub rs: Option<u32>,
    #[serde(default)]
    pub rv: Option<u64>,
    #[serde(default)]
    pub n: Option<u32>,
}

impl ChunkMsg {
    /// Expands the run-length tiles to 1024 tile ids, row by row. `None` when there are no tiles
    /// or the runs don't add up to a chunk.
    pub fn expand_tiles(&self) -> Option<Vec<u32>> {
        let runs = self.tiles.as_ref()?;
        let mut out = Vec::with_capacity(1024);
        for pair in runs.as_chunks::<2>().0 {
            out.extend(std::iter::repeat_n(pair[0], pair[1] as usize));
        }
        (out.len() == 1024).then_some(out)
    }
}

/// An entity record: `[unit_number or 0, proto id, x, y, direction, extra?]`.
#[derive(Debug, Clone)]
pub struct EntityRecord {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    /// Factorio's 16-way direction (north 0, east 4, south 8, west 12).
    pub dir: u8,
    pub extra: Option<Value>,
}

impl EntityRecord {
    fn parse(v: &Value) -> Option<Self> {
        let a = v.as_array()?;
        Some(Self {
            unit: a.first()?.as_u64()?,
            proto: a.get(1)?.as_u64()? as u32,
            x: a.get(2)?.as_i64()?,
            y: a.get(3)?.as_i64()?,
            dir: a.get(4)?.as_u64()? as u8,
            extra: a.get(5).cloned(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct EntsMsg {
    pub cx: i32,
    pub cy: i32,
    pub part: u32,
    pub parts: u32,
    pub entities: Vec<EntityRecord>,
}

/// The controlled character (`me`). Only the fields used so far.
#[derive(Debug, Clone, Deserialize)]
pub struct Me {
    pub u: u64,
    pub x: i64,
    pub y: i64,
    #[serde(default)]
    pub d: u8,
}

/// A moving entity (`mv`): `[unit, proto, x, y, orientation?]`.
#[derive(Debug, Clone)]
pub struct Mover {
    pub unit: u64,
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    /// Thousandths of a turn, clockwise from north.
    pub orientation: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SurfaceMsg {
    pub surface: String,
    pub si: u32,
    pub x: i64,
    pub y: i64,
}

#[derive(Debug, Clone)]
pub enum ServerMsg {
    Welcome(Welcome),
    Protos(Parts<ProtoRow>),
    TileProtos(Parts<TileProtoRow>),
    Ready,
    Chunk(ChunkMsg),
    Ents(EntsMsg),
    Me(Me),
    Movers {
        part: u32,
        parts: u32,
        movers: Vec<Mover>,
    },
    Surface(SurfaceMsg),
    /// A message type the client doesn't handle yet.
    Other(String),
}

/// A decoded message with its envelope: `k` the game tick it was sent on, `r` its reliable
/// sequence number (absent for immediate messages).
#[derive(Debug, Clone)]
pub struct Envelope {
    /// When the datagram carrying it arrived.
    pub received: std::time::Instant,
    pub tick: Option<u64>,
    pub r: Option<u64>,
    pub msg: ServerMsg,
}

pub fn parse_line(line: &str) -> Result<Envelope> {
    parse_value(serde_json::from_str(line).context("not JSON")?)
}

/// Decodes one message from its JSON value (from a text line, or a binary frame turned into the
/// value its text would have been).
pub fn parse_value(v: Value) -> Result<Envelope> {
    let t = v.get("t").and_then(Value::as_str).context("no `t`")?.to_string();
    let tick = v.get("k").and_then(Value::as_u64);
    let r = v.get("r").and_then(Value::as_u64);
    let typed = |v: Value| -> Result<ServerMsg> {
        Ok(match t.as_str() {
            "welcome" => ServerMsg::Welcome(serde_json::from_value(v)?),
            "protos" => ServerMsg::Protos(serde_json::from_value(v)?),
            "tprotos" => ServerMsg::TileProtos(serde_json::from_value(v)?),
            "ready" => ServerMsg::Ready,
            "chunk" => ServerMsg::Chunk(serde_json::from_value(v)?),
            "ents" => {
                let field = |k: &str| v.get(k).and_then(Value::as_i64).with_context(|| format!("ents: no `{k}`"));
                let records = v.get("e").and_then(Value::as_array).context("ents: no `e`")?;
                ServerMsg::Ents(EntsMsg {
                    cx: field("cx")? as i32,
                    cy: field("cy")? as i32,
                    part: field("part")? as u32,
                    parts: field("parts")? as u32,
                    entities: records.iter().filter_map(EntityRecord::parse).collect(),
                })
            }
            "me" => ServerMsg::Me(serde_json::from_value(v)?),
            "mv" => {
                let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(1) as u32;
                let list = v.get("l").and_then(Value::as_array).context("mv: no `l`")?;
                let movers = list
                    .iter()
                    .filter_map(|m| {
                        let a = m.as_array()?;
                        Some(Mover {
                            unit: a.first()?.as_u64()?,
                            proto: a.get(1)?.as_u64()? as u32,
                            x: a.get(2)?.as_i64()?,
                            y: a.get(3)?.as_i64()?,
                            orientation: a.get(4).and_then(Value::as_i64).filter(|o| *o >= 0).map(|o| o as u32),
                        })
                    })
                    .collect();
                ServerMsg::Movers { part: num("part"), parts: num("parts"), movers }
            }
            "surface" => ServerMsg::Surface(serde_json::from_value(v)?),
            _ => ServerMsg::Other(t.clone()),
        })
    };
    let msg = typed(v).with_context(|| format!("decoding `{t}`"))?;
    Ok(Envelope { received: std::time::Instant::now(), tick, r, msg })
}
