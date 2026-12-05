//! Binary datagrams (unleashed-bridge `docs/PROTOCOL.md`, "Binary frames"), decoded into the same
//! JSON values the bridge would have sent as text. Everything after decoding is shared with the
//! JSON path. Mirrors `tools/protocol.py` `decode_frames`, and is tested against the bridge's
//! `wire_frames.json` fixture.

use anyhow::{Context, Result, bail, ensure};

use serde_json::{Map, Value, json};

pub const WIRE_MAGIC: u8 = 0xF3;
/// The newest wire version this client reads (asked for in `hello` as `bin`).
pub const WIRE_VERSION: u8 = 6;

const KIND_JSON: u8 = 0;
const KIND_DG: u8 = 1;
const KIND_MV: u8 = 16;
const KIND_BS: u8 = 17;
const KIND_BFAR: u8 = 18;
const KIND_CHUNK: u8 = 19;
const KIND_ENTS: u8 = 20;
const KIND_ST: u8 = 21;
const KIND_IH: u8 = 22;
const KIND_RB: u8 = 23;

const FLAG_RELIABLE: u8 = 1;
const MV_STRIDE: usize = 5;
const ENT_STRIDE: usize = 5;
const IH_STRIDE: usize = 4;
const RB_STRIDE: usize = 11;
const NO_ORIENTATION: i64 = -1;
const ST_LISTS: [&str; 3] = ["l", "lc", "ao"];

/// A bounds-checked little-endian reader over one frame's body.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    what: &'static str,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.at + n <= self.data.len(), "{} frame too short", self.what);
        let s = &self.data[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
    }
    /// A block: width (u8, 4 or 8), count (u32), then `count` signed integers of that width.
    fn block(&mut self) -> Result<Vec<i64>> {
        let width = self.u8()?;
        let count = self.u32()? as usize;
        ensure!(width == 4 || width == 8, "{}: block width {width}", self.what);
        let bytes = self.take(width as usize * count)?;
        Ok(if width == 4 {
            bytes.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b) as i64).collect()
        } else {
            bytes.as_chunks::<8>().0.iter().map(|b| i64::from_le_bytes(*b)).collect()
        })
    }
    fn rest(&mut self) -> &'a [u8] {
        let s = &self.data[self.at..];
        self.at = self.data.len();
        s
    }
    fn done(&self) -> Result<()> {
        ensure!(self.at == self.data.len(), "{} frame of the wrong length", self.what);
        Ok(())
    }
}

/// `k` and, on a reliable frame, `r`: the start of every packed body.
fn head(r: &mut Reader, t: &str, flags: u8) -> Result<Map<String, Value>> {
    let mut m = Map::new();
    m.insert("t".into(), json!(t));
    m.insert("k".into(), json!(r.u32()?));
    if flags & FLAG_RELIABLE != 0 {
        m.insert("r".into(), json!(r.u32()?));
    }
    Ok(m)
}

/// Decodes one binary datagram into its messages, as the JSON values the bridge would have sent.
pub fn decode_datagram(data: &[u8]) -> Result<Vec<Value>> {
    ensure!(data.len() >= 2 && data[0] == WIRE_MAGIC, "not a binary datagram");
    let version = data[1];
    ensure!((1..=WIRE_VERSION).contains(&version), "wire version {version}");
    let mut out = Vec::new();
    let mut at = 2;
    while at < data.len() {
        ensure!(at + 6 <= data.len(), "frame header past the datagram");
        let kind = data[at];
        let flags = data[at + 1];
        let len = u32::from_le_bytes(data[at + 2..at + 6].try_into()?) as usize;
        let start = at + 6;
        let end = start + len;
        ensure!(end <= data.len(), "frame past the datagram");
        let body = &data[start..end];
        let msg = match kind {
            KIND_JSON => serde_json::from_slice(body).context("kind 0: not JSON")?,
            KIND_DG => {
                ensure!(len == 12, "dg frame of the wrong length");
                let mut r = Reader { data: body, at: 0, what: "dg" };
                json!({"t": "dg", "n": r.u32()?, "k": r.u32()?, "b": r.u32()?})
            }
            KIND_MV => decode_mv(body, flags)?,
            KIND_CHUNK | KIND_ENTS | KIND_ST | KIND_IH if version >= 3 => decode_v3(kind, body, flags)?,
            KIND_RB if version >= 4 => decode_rb(body, flags)?,
            KIND_BFAR if version >= 2 => decode_bfar(body)?,
            KIND_BS if version >= 2 => decode_bs(body, flags, version)?,
            _ => bail!("unknown frame kind {kind} (wire version {version})"),
        };
        out.push(msg);
        at = end;
    }
    Ok(out)
}

fn decode_mv(body: &[u8], flags: u8) -> Result<Value> {
    let mut r = Reader { data: body, at: 0, what: "mv" };
    let mut m = head(&mut r, "mv", flags)?;
    m.insert("part".into(), json!(r.u32()?));
    m.insert("parts".into(), json!(r.u32()?));
    let period = r.u32()?;
    if period != 0 {
        m.insert("p".into(), json!(period));
    }
    let flat = r.block()?;
    r.done()?;
    ensure!(flat.len() % MV_STRIDE == 0, "mv records of the wrong size");
    let l: Vec<Value> = flat
        .as_chunks::<MV_STRIDE>()
        .0
        .iter()
        .map(|c| {
            let mut rec = c[..4].to_vec();
            if c[4] != NO_ORIENTATION {
                rec.push(c[4]);
            }
            json!(rec)
        })
        .collect();
    m.insert("l".into(), json!(l));
    Ok(Value::Object(m))
}

fn decode_v3(kind: u8, body: &[u8], flags: u8) -> Result<Value> {
    let name = match kind {
        KIND_CHUNK => "chunk",
        KIND_ENTS => "ents",
        KIND_ST => "st",
        _ => "ih",
    };
    let mut r = Reader { data: body, at: 0, what: name };
    let mut m = head(&mut r, name, flags)?;
    match kind {
        KIND_CHUNK => {
            m.insert("cx".into(), json!(r.i32()?));
            m.insert("cy".into(), json!(r.i32()?));
            for f in ["parts", "rs", "rv", "n"] {
                m.insert(f.into(), json!(r.u32()?));
            }
            let tiles = r.block()?;
            r.done()?;
            ensure!(tiles.len() % 2 == 0, "chunk tiles of the wrong size");
            m.insert("tiles".into(), json!(tiles));
        }
        KIND_ENTS => {
            m.insert("cx".into(), json!(r.i32()?));
            m.insert("cy".into(), json!(r.i32()?));
            m.insert("part".into(), json!(r.u32()?));
            m.insert("parts".into(), json!(r.u32()?));
            let flat = r.block()?;
            let xi = r.block()?;
            ensure!(flat.len() % ENT_STRIDE == 0, "ents records of the wrong size");
            let n = r.u32()? as usize;
            let text = r.rest();
            ensure!(text.len() == n, "ents extras of the wrong length");
            let extras: Vec<Value> = if n > 0 { serde_json::from_slice(text).context("ents extras")? } else { vec![] };
            let mut recs: Vec<Vec<Value>> =
                flat.as_chunks::<ENT_STRIDE>().0.iter().map(|c| c.iter().map(|v| json!(v)).collect()).collect();
            ensure!(extras.len() == xi.len(), "ents extras and their records differ");
            for (j, x) in xi.iter().zip(extras) {
                let rec = recs.get_mut(usize::try_from(*j)?).context("ents extra for a missing record")?;
                rec.push(x);
            }
            m.insert("e".into(), json!(recs));
        }
        KIND_ST => {
            for f in ST_LISTS {
                let flat = r.block()?;
                ensure!(flat.len() % 2 == 0, "st {f} of the wrong size");
                if !flat.is_empty() || f == "l" {
                    m.insert(f.into(), json!(flat));
                }
            }
            r.done()?;
        }
        _ => {
            m.insert("part".into(), json!(r.u32()?));
            m.insert("parts".into(), json!(r.u32()?));
            let period = r.u32()?;
            if period != 0 {
                m.insert("p".into(), json!(period));
            }
            let l = r.block()?;
            r.done()?;
            ensure!(l.len() % IH_STRIDE == 0, "ih hands of the wrong size");
            m.insert("l".into(), json!(l));
        }
    }
    Ok(Value::Object(m))
}

fn decode_rb(body: &[u8], flags: u8) -> Result<Value> {
    let mut r = Reader { data: body, at: 0, what: "rb" };
    let mut m = head(&mut r, "rb", flags)?;
    for f in ["part", "parts", "p", "sm"] {
        m.insert(f.into(), json!(r.u32()?));
    }
    let snap = r.u32()?;
    if snap != 0 {
        m.insert("snap".into(), json!(snap));
    }
    let u = r.block()?;
    let g = r.block()?;
    r.done()?;
    ensure!(u.len() % RB_STRIDE == 0, "rb records of the wrong size");
    m.insert("u".into(), json!(u));
    if !g.is_empty() {
        m.insert("g".into(), json!(g));
    }
    Ok(Value::Object(m))
}

fn decode_bfar(body: &[u8]) -> Result<Value> {
    let mut r = Reader { data: body, at: 0, what: "bfar" };
    let k = r.u32()?;
    let cx = r.i32()?;
    let cy = r.i32()?;
    let l = r.block()?;
    let c = r.block()?;
    let h = r.block()?;
    r.done()?;
    ensure!(
        l.len() % 5 == 0 && c.len() * 5 == l.len() * 2 && (h.is_empty() || h.len() == c.len()),
        "bfar blocks of the wrong size"
    );
    let mut m = json!({"t": "bfar", "k": k, "cx": cx, "cy": cy, "l": l, "c": c});
    if !h.is_empty() {
        m["h"] = json!(h);
    }
    Ok(m)
}

/// `bs` lists in wire order; per list, numbers per JSON record (0: `sl`, sized by its count) and
/// which positions in a record are lane keys (sent split as unit number and line).
const BS_FIELDS: [(&str, usize, &[usize]); 8] = [
    ("lm", 12, &[0, 11]),
    ("sl", 0, &[0]),
    ("ew", 4, &[0]),
    ("sh", 2, &[0]),
    ("pc", 5, &[0]),
    ("pu", 3, &[0]),
    ("dl", 1, &[0]),
    ("of", 2, &[]),
];
const LANE_KEYS: i64 = 8;
const SX_STRIDE: usize = 7;
/// Numbers per `la` record after the lane key is joined: key, active, item, stack.
const LA_STRIDE: usize = 4;

fn lane_key(unit: i64, line: i64) -> i64 {
    if line == 0 {
        return 0;
    }
    let key = unit * LANE_KEYS + line.abs();
    if line > 0 { key } else { -key }
}

/// A `bs` list from its binary layout (keys split) back to JSON's.
fn bs_join(field: &str, stride: usize, keys: &[usize], flat: &[i64]) -> Result<Vec<i64>> {
    let mut out = Vec::with_capacity(flat.len());
    if field == "sl" {
        let mut i = 0;
        while i < flat.len() {
            ensure!(i + 4 <= flat.len(), "bs sl lane cut short");
            let n = flat[i + 3];
            ensure!(n >= 0 && i + 4 + n as usize * 4 <= flat.len(), "bs sl lane's items past the block");
            out.push(lane_key(flat[i], flat[i + 1]));
            out.extend_from_slice(&flat[i + 2..i + 4 + n as usize * 4]);
            i += 4 + n as usize * 4;
        }
        return Ok(out);
    }
    let wide = stride + keys.len();
    ensure!(flat.len().is_multiple_of(wide), "bs {field}: {} numbers, not records of {wide}", flat.len());
    for rec in flat.chunks_exact(wide) {
        let mut at = 0;
        for j in 0..stride {
            if keys.contains(&j) {
                out.push(lane_key(rec[at], rec[at + 1]));
                at += 2;
            } else {
                out.push(rec[at]);
                at += 1;
            }
        }
    }
    Ok(out)
}

fn decode_bs(body: &[u8], flags: u8, version: u8) -> Result<Value> {
    let mut r = Reader { data: body, at: 0, what: "bs" };
    let mut m = head(&mut r, "bs", flags)?;
    for f in ["part", "parts", "p", "w"] {
        m.insert(f.into(), json!(r.u32()?));
    }
    m.insert("fx".into(), json!(r.i32()?));
    m.insert("fy".into(), json!(r.i32()?));
    m.insert("fr".into(), json!(r.u32()?));
    let ld = r.u32()?;
    if ld != 0 {
        m.insert("ld".into(), json!(ld));
    }
    for (field, stride, keys) in BS_FIELDS {
        let flat = r.block()?;
        if !flat.is_empty() {
            m.insert(field.into(), json!(bs_join(field, stride, keys, &flat)?));
        }
    }
    let uids = r.block()?;
    let n = r.u32()? as usize;
    let text = r.take(n).context("bs qu names past the frame")?;
    if r.at != body.len() {
        ensure!(version >= 5, "bs qu names of the wrong length");
        let sx = r.block()?;
        ensure!(sx.len() % SX_STRIDE == 0, "bs sx: not records of 7");
        if !sx.is_empty() {
            m.insert("sx".into(), json!(sx));
        }
        // The loaders' block, after `sx`, from wire version 6 (the `sx` block is empty when there are no hints).
        if r.at != body.len() {
            ensure!(version >= 6, "bs la block in wire version {version}");
            let la = r.block()?;
            let la = bs_join("la", LA_STRIDE, &[0], &la)?;
            if !la.is_empty() {
                m.insert("la".into(), json!(la));
            }
        }
        r.done()?;
    }
    let text = std::str::from_utf8(text).context("bs qu names")?;
    let names: Vec<&str> = if n > 0 { text.split(',').collect() } else { vec![] };
    ensure!(names.len() == uids.len(), "bs qu: ids and names differ in number");
    if !uids.is_empty() {
        let qu: Vec<Value> = uids.iter().zip(names).flat_map(|(u, name)| [json!(u), json!(name)]).collect();
        m.insert("qu".into(), json!(qu));
    }
    Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block of `i32` values: width 4, the count, then the values.
    fn block(values: &[i32]) -> Vec<u8> {
        let mut b = vec![4];
        b.extend((values.len() as u32).to_le_bytes());
        for v in values {
            b.extend(v.to_le_bytes());
        }
        b
    }

    /// A datagram of one `bs` frame with no lane data: the `sx` block given, then the `la` block
    /// when there is one.
    fn bs_datagram(version: u8, sx: &[i32], la: Option<&[i32]>) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend(1u32.to_le_bytes());
        // k, then part, parts, p and w.
        body.extend([1u32, 1, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
        // fx, fy, fr and ld.
        body.extend([0i32, 0].iter().flat_map(|v| v.to_le_bytes()));
        body.extend([0u32, 0].iter().flat_map(|v| v.to_le_bytes()));
        for _ in BS_FIELDS {
            body.extend(block(&[]));
        }
        // The uids, then the names (none).
        body.extend(block(&[]));
        body.extend(0u32.to_le_bytes());
        body.extend(block(sx));
        if let Some(la) = la {
            body.extend(block(la));
        }
        let mut data = vec![WIRE_MAGIC, version, KIND_BS, 0];
        data.extend((body.len() as u32).to_le_bytes());
        data.extend(body);
        data
    }

    #[test]
    fn la_block_decodes_from_wire_6() {
        // Unit 2 line 3 (key 19), unit 2 line -3 (key -19, a negative line), and one empty record.
        let data = bs_datagram(6, &[], Some(&[2, 3, 1, 3, 2, 2, -3, 0, 0, 0, 0, 0, 0, 0, 0]));
        let msgs = decode_datagram(&data).unwrap();
        assert_eq!(msgs[0]["la"], json!([19, 1, 3, 2, -19, 0, 0, 0, 0, 0, 0, 0]));
        assert!(msgs[0].get("sx").is_none());
    }

    #[test]
    fn la_comes_after_sx_when_both_are_sent() {
        let sx = [5, 1, 100, 9, 0, 3, 4];
        let data = bs_datagram(6, &sx, Some(&[2, 3, 1, 3, 2]));
        let msgs = decode_datagram(&data).unwrap();
        assert_eq!(msgs[0]["sx"], json!(sx));
        assert_eq!(msgs[0]["la"], json!([19, 1, 3, 2]));
    }

    #[test]
    fn empty_la_block_adds_nothing() {
        let data = bs_datagram(6, &[], Some(&[]));
        let msgs = decode_datagram(&data).unwrap();
        assert!(msgs[0].get("la").is_none());
    }

    #[test]
    fn wire_5_frame_without_la_still_parses() {
        let data = bs_datagram(5, &[5, 1, 100, 9, 0, 3, 4], None);
        let msgs = decode_datagram(&data).unwrap();
        assert_eq!(msgs[0]["sx"], json!([5, 1, 100, 9, 0, 3, 4]));
        assert!(msgs[0].get("la").is_none());
    }

    #[test]
    fn wire_5_frame_with_an_la_block_is_refused() {
        let data = bs_datagram(5, &[], Some(&[2, 3, 1, 3, 2]));
        assert!(decode_datagram(&data).is_err());
    }

    #[test]
    fn la_records_of_the_wrong_size_are_refused() {
        // Three numbers is not a whole record of five.
        let data = bs_datagram(6, &[], Some(&[2, 3, 1]));
        assert!(decode_datagram(&data).is_err());
    }
}
