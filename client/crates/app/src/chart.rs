//! What is known of the game's map: the charts the bridge has sent, by chunk, and the slot each picture sits in on the
//! GPU. No GPU and no clock here: the app uploads what `Charts::take` gives, and `Asker` says which chunks to ask for
//! and when.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::read::ZlibDecoder;
use unleashed_protocol::{Chart, ChartPart, Command};

/// Tiles along each side of a chunk.
pub const CHUNK: i32 = 32;

/// The display values of one chunk, 32x32 RGBA8, row by row from the north-west.
pub type Pixels = Box<[u8; 4096]>;

/// Picture slots the chart texture holds.
const SLOTS: usize = unleashed_render::CHART_SLOTS as usize;

/// Bytes of one chunk's packed picture: RGB565, 32x32 pixels, low byte first.
const PACKED_LEN: usize = 2048;

/// Chunks x1, y1, x2, y2, both ends in.
pub type Area = [i32; 4];

/// Tiles asked for at once: the nearest to the view's middle, as many chunks as there are slots.
const TILES: usize = 4;

/// Seconds after which a tile's area is asked for again.
const AGAIN: f64 = 4.0;

/// Seconds a request is in flight at most.
const FLIGHT: f64 = 1.0;

/// The least seconds between two requests.
const GAP: f64 = 0.2;

/// A chunk held: the stamp of its picture, whether it is seen now, the slot it sits in and the train stops the map
/// view asked for (`(x, y)` in tiles, and the name).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub stamp: u64,
    pub visible: bool,
    pub slot: u32,
    pub stops: Vec<(f64, f64, String)>,
}

/// The charts held for one surface, and which chunk each slot holds.
pub struct Charts {
    surface: Option<u32>,
    entries: HashMap<(i32, i32), Entry>,
    /// The chunk each slot holds; None when it is free.
    slots: Vec<Option<(i32, i32)>>,
}

impl Default for Charts {
    fn default() -> Self {
        Self::new()
    }
}

impl Charts {
    /// Empty: no surface, no chunks.
    pub fn new() -> Self {
        Self { surface: None, entries: HashMap::new(), slots: vec![None; SLOTS] }
    }

    /// Takes one answer. For a new picture: the slot to upload it to, and its pixels. A chart of another surface than the
    /// one held clears the held charts first. `stops` says the answer was asked for with the map view's layers: then its
    /// stops replace the held ones (a picture or a `same` with the stamp held). Otherwise the held stops stay.
    pub fn take(&mut self, chart: &Chart, stops: bool) -> Option<(u32, Pixels)> {
        if self.surface != Some(chart.surface) {
            self.clear();
            self.surface = Some(chart.surface);
        }
        let key = (chart.cx, chart.cy);
        match &chart.part {
            ChartPart::Uncharted => {
                if let Some(entry) = self.entries.remove(&key) {
                    self.slots[entry.slot as usize] = None;
                }
                None
            }
            ChartPart::Same { stamp, visible } => {
                if let Some(entry) = self.entries.get_mut(&key).filter(|e| e.stamp == *stamp) {
                    entry.visible = *visible;
                    if stops {
                        entry.stops = chart.stops.clone();
                    }
                }
                None
            }
            ChartPart::Picture { stamp, visible, packed } => {
                let Some(pixels) = unpack(packed) else {
                    log::warn!("chart: the picture of chunk {},{} doesn't unpack", chart.cx, chart.cy);
                    return None;
                };
                let (slot, held_stops) = match self.entries.get(&key) {
                    Some(entry) => (entry.slot, entry.stops.clone()),
                    None => (self.new_slot(key), Vec::new()),
                };
                let stops = if stops { chart.stops.clone() } else { held_stops };
                self.entries.insert(key, Entry { stamp: *stamp, visible: *visible, slot, stops });
                Some((slot, pixels))
            }
        }
    }

    /// The surface the held charts are of, None when there are none held.
    // Read by the map's marks, which come in a later step.
    #[allow(dead_code)]
    pub fn surface(&self) -> Option<u32> {
        self.surface
    }

    /// A slot for a chunk that has none: a free one, else the slot of the held chunk farthest from `key` (ties by the
    /// lower `(cx, cy)`), which is forgotten.
    fn new_slot(&mut self, key: (i32, i32)) -> u32 {
        let slot = match self.slots.iter().position(Option::is_none) {
            Some(free) => free as u32,
            None => {
                let far = *self
                    .entries
                    .keys()
                    .max_by_key(|k| (dist2(**k, key), std::cmp::Reverse(**k)))
                    .expect("every slot is held, so some chunk is");
                self.entries.remove(&far).expect("the chunk was just found").slot
            }
        };
        self.slots[slot as usize] = Some(key);
        slot
    }

    /// Forgets every chunk and the surface (a new session, or another surface).
    pub fn clear(&mut self) {
        self.surface = None;
        self.entries.clear();
        self.slots.iter_mut().for_each(|s| *s = None);
    }

    /// The chunk's entry, if it is held (the maps walk [`Charts::held`]).
    #[cfg(test)]
    pub fn get(&self, cx: i32, cy: i32) -> Option<&Entry> {
        self.entries.get(&(cx, cy))
    }

    /// Every chunk held, with its entry (at most as many as there are slots, so a map view walks only these).
    pub fn held(&self) -> impl Iterator<Item = ((i32, i32), &Entry)> {
        self.entries.iter().map(|(key, entry)| (*key, entry))
    }

    /// The request for the chunks `x1..=x2`, `y1..=y2`, cut as the bridge cuts it (see `cut`), with the stamps held
    /// there, by `(cy, cx)`. `layers` and `tags` are asked as the command has them.
    pub fn request(&self, x1: i32, y1: i32, x2: i32, y2: i32, layers: &str, tags: bool) -> Command {
        let (cx1, cx2) = cut(x1, x2);
        let (cy1, cy2) = cut(y1, y2);
        let mut have: Vec<(i32, i32, u64)> = self
            .entries
            .iter()
            .filter(|(k, _)| (cx1..=cx2).contains(&k.0) && (cy1..=cy2).contains(&k.1))
            .map(|(k, e)| (k.0, k.1, e.stamp))
            .collect();
        have.sort_by_key(|&(cx, cy, _)| (cy, cx));
        Command::Map { cx1, cy1, cx2, cy2, have, layers: layers.to_owned(), tags }
    }
}

/// The bridge's cut of one axis of a request: at most 32 chunks, centred on the middle of the request.
fn cut(a: i32, b: i32) -> (i32, i32) {
    let mid = ((f64::from(a) + f64::from(b)) / 2.0).floor() as i32;
    (a.max(mid - 15), b.min(mid + 16))
}

/// The squared distance between two chunks, in chunks.
fn dist2(a: (i32, i32), b: (i32, i32)) -> i64 {
    let (dx, dy) = (i64::from(a.0) - i64::from(b.0), i64::from(a.1) - i64::from(b.1));
    dx * dx + dy * dy
}

/// Unpacks a chart picture: `packed` is base64 of a zlib stream of 2048 bytes, RGB565, low byte first. None when it is
/// anything else.
pub fn unpack(packed: &str) -> Option<Pixels> {
    let zlib = STANDARD.decode(packed).ok()?;
    // One byte more than a picture, so a longer stream is seen as wrong without filling the memory.
    let mut raw = Vec::with_capacity(PACKED_LEN + 1);
    ZlibDecoder::new(zlib.as_slice()).take(PACKED_LEN as u64 + 1).read_to_end(&mut raw).ok()?;
    if raw.len() != PACKED_LEN {
        return None;
    }
    let mut out: Pixels = Box::new([0; 4096]);
    for (i, px) in raw.as_chunks::<2>().0.iter().enumerate() {
        let v = u16::from_le_bytes(*px);
        let (r, g, b) = (v >> 11, (v >> 5) & 63, v & 31);
        out[i * 4..i * 4 + 4].copy_from_slice(&[expand(r, 31), expand(g, 63), expand(b, 31), 255]);
    }
    Some(out)
}

/// One colour channel of `value` (0 to `max`) as 8 bits, rounded.
fn expand(value: u16, max: u32) -> u8 {
    ((u32::from(value) * 255 + max / 2) / max) as u8
}

/// The chunk a tile (`tx`, `ty`) holds: the tile is the 32x32 chunks whose `div_euclid` is the tile's.
fn tile_area((tx, ty): (i32, i32), view: Area) -> Area {
    [
        view[0].max(tx * CHUNK),
        view[1].max(ty * CHUNK),
        view[2].min(tx * CHUNK + CHUNK - 1),
        view[3].min(ty * CHUNK + CHUNK - 1),
    ]
}

/// Whether area `a` lies within area `b`.
fn within(a: Area, b: Area) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3]
}

/// Every chunk of an area.
fn chunks([x1, y1, x2, y2]: Area) -> HashSet<(i32, i32)> {
    (y1..=y2).flat_map(|cy| (x1..=x2).map(move |cx| (cx, cy))).collect()
}

/// A tile that is due for asking, with what orders it.
struct Due {
    /// 0 for a tile never asked, or whose area grew; 1 for one asked 4 seconds or more ago.
    group: u8,
    /// When the tile was last asked (before everything for one never asked).
    since: f64,
    /// Squared distance to the view's middle (doubled units), then the tile's `ty` and `tx`.
    near: (i64, i32, i32),
    tile: (i32, i32),
    area: Area,
}

/// Says which chunks to ask the bridge for, as the view moves. Tiles are 32x32 chunks; of the tiles the view
/// touches, the 4 nearest its middle are asked for, one request at a time.
#[derive(Default)]
pub struct Asker {
    /// Each tile's last asked area and when it was asked (seconds).
    asked: HashMap<(i32, i32), (Area, f64)>,
    /// The request in flight: its chunks still to answer, and when it was sent or last answered (a slow game may take
    /// longer than `FLIGHT` for all of it, and the bridge drops what is left when the next request comes).
    flight: Option<(HashSet<(i32, i32)>, f64)>,
    /// When the last request was sent.
    last: Option<f64>,
}

impl Asker {
    /// The next area to ask for at `now` (seconds), of what `view` shows, or None. What it gives counts as asked.
    pub fn next(&mut self, view: Area, now: f64) -> Option<Area> {
        let flying = self.flight.as_ref().is_some_and(|(pending, heard)| !pending.is_empty() && now - heard < FLIGHT);
        if flying {
            return None;
        }
        self.flight = None;
        if self.last.is_some_and(|last| now - last < GAP) {
            return None;
        }
        let due = self.due(view, now)?;
        self.asked.insert(due.tile, (due.area, now));
        self.flight = Some((chunks(due.area), now));
        self.last = Some(now);
        Some(due.area)
    }

    /// The tile to ask for first, if one is due.
    fn due(&self, view: Area, now: f64) -> Option<Due> {
        let [x1, y1, x2, y2] = view;
        // Doubled units, so that the view's middle and a tile's middle are whole numbers.
        let (mx, my) = (i64::from(x1) + i64::from(x2) + 1, i64::from(y1) + i64::from(y2) + 1);
        let mut near: Vec<(i64, i32, i32)> = Vec::new();
        for ty in y1.div_euclid(CHUNK)..=y2.div_euclid(CHUNK) {
            for tx in x1.div_euclid(CHUNK)..=x2.div_euclid(CHUNK) {
                let (cx, cy) = (i64::from(tx) * 64 + 32, i64::from(ty) * 64 + 32);
                near.push(((cx - mx).pow(2) + (cy - my).pow(2), ty, tx));
            }
        }
        near.sort();
        near.truncate(TILES);
        near.into_iter()
            .filter_map(|(d, ty, tx)| {
                let tile = (tx, ty);
                let area = tile_area(tile, view);
                let (group, since) = match self.asked.get(&tile) {
                    Some(&(last, at)) if within(area, last) => {
                        if now - at < AGAIN {
                            return None;
                        }
                        (1, at)
                    }
                    // One that grew waits its turn among the new ones, so that the nearest can't hold up the others.
                    Some(&(_, at)) => (0, at),
                    None => (0, f64::NEG_INFINITY),
                };
                Some(Due { group, since, near: (d, ty, tx), tile, area })
            })
            .min_by(|a, b| a.group.cmp(&b.group).then(a.since.total_cmp(&b.since)).then(a.near.cmp(&b.near)))
    }

    /// An answer for chunk `cx`, `cy` came at `now` (seconds): it is no longer waited for.
    pub fn answered(&mut self, cx: i32, cy: i32, now: f64) {
        if let Some((pending, heard)) = &mut self.flight {
            if pending.remove(&(cx, cy)) {
                *heard = now;
            }
            if pending.is_empty() {
                self.flight = None;
            }
        }
    }

    /// Forgets everything asked (a new session).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use super::*;

    /// The packed form of a picture's bytes, as the bridge sends it.
    fn pack(raw: &[u8]) -> String {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).unwrap();
        STANDARD.encode(enc.finish().unwrap())
    }

    /// A picture of black pixels, packed.
    fn black() -> String {
        pack(&[0; 2048])
    }

    fn picture(cx: i32, cy: i32, stamp: u64, visible: bool, packed: &str) -> Chart {
        Chart {
            cx,
            cy,
            surface: 1,
            part: ChartPart::Picture { stamp, visible, packed: packed.to_owned() },
            stops: vec![],
        }
    }

    fn chart(cx: i32, cy: i32, part: ChartPart) -> Chart {
        Chart { cx, cy, surface: 1, part, stops: vec![] }
    }

    #[test]
    fn unpack_reads_rgb565_low_byte_first_and_expands_to_8_bits() {
        let mut raw = vec![0u8; 2048];
        // Pixel 0 red (0xF800), pixel 1 green (0x07E0), pixel 2 blue (0x001F), pixel 3 white (0xFFFF).
        raw[0..2].copy_from_slice(&[0x00, 0xF8]);
        raw[2..4].copy_from_slice(&[0xE0, 0x07]);
        raw[4..6].copy_from_slice(&[0x1F, 0x00]);
        raw[6..8].copy_from_slice(&[0xFF, 0xFF]);
        let px = unpack(&pack(&raw)).expect("a picture of 2048 bytes unpacks");
        assert_eq!(px[0..4], [255, 0, 0, 255]);
        assert_eq!(px[4..8], [0, 255, 0, 255]);
        assert_eq!(px[8..12], [0, 0, 255, 255]);
        assert_eq!(px[12..16], [255, 255, 255, 255]);
        assert_eq!(px[16..20], [0, 0, 0, 255], "the rest is black");
    }

    #[test]
    fn unpack_refuses_rubbish_and_the_wrong_length() {
        assert!(unpack("not base64 !").is_none());
        assert!(unpack(&STANDARD.encode(b"xyz")).is_none(), "not a zlib stream");
        assert!(unpack(&pack(b"hello")).is_none(), "a short stream");
        assert!(unpack(&pack(&[0; 2047])).is_none(), "one byte short");
        assert!(unpack(&pack(&[0; 2049])).is_none(), "one byte over");
        assert!(unpack(&pack(&[0; 2048])).is_some());
    }

    #[test]
    fn take_gives_a_new_picture_its_slot_and_keeps_the_slot_for_a_changed_one() {
        let mut c = Charts::new();
        let (slot, _) = c.take(&picture(3, 4, 10, true, &black()), true).expect("a new picture");
        assert_eq!(slot, 0);
        assert_eq!(c.get(3, 4), Some(&Entry { stamp: 10, visible: true, slot: 0, stops: Vec::new() }));
        let (again, _) = c.take(&picture(3, 4, 11, false, &black()), true).expect("a changed picture");
        assert_eq!(again, 0, "the chunk keeps its slot");
        assert_eq!(c.get(3, 4), Some(&Entry { stamp: 11, visible: false, slot: 0, stops: Vec::new() }));
    }

    #[test]
    fn take_same_changes_only_visibility_and_only_with_the_stamp_held() {
        let mut c = Charts::new();
        c.take(&picture(0, 0, 5, false, &black()), true);
        assert!(c.take(&chart(0, 0, ChartPart::Same { stamp: 5, visible: true }), true).is_none());
        assert_eq!(c.get(0, 0), Some(&Entry { stamp: 5, visible: true, slot: 0, stops: Vec::new() }));
        c.take(&chart(0, 0, ChartPart::Same { stamp: 6, visible: false }), true);
        assert_eq!(
            c.get(0, 0),
            Some(&Entry { stamp: 5, visible: true, slot: 0, stops: Vec::new() }),
            "another stamp changes nothing"
        );
    }

    #[test]
    fn take_uncharted_forgets_the_chunk_and_frees_its_slot() {
        let mut c = Charts::new();
        c.take(&picture(0, 0, 1, true, &black()), true);
        assert!(c.take(&chart(0, 0, ChartPart::Uncharted), true).is_none());
        assert!(c.get(0, 0).is_none());
        let (slot, _) = c.take(&picture(7, 7, 1, true, &black()), true).unwrap();
        assert_eq!(slot, 0, "the freed slot is the first free one");
    }

    #[test]
    fn take_of_another_surface_clears_first() {
        let mut c = Charts::new();
        c.take(&picture(0, 0, 1, true, &black()), true);
        let other = Chart { cx: 1, cy: 1, surface: 2, part: ChartPart::Uncharted, stops: vec![] };
        c.take(&other, true);
        assert!(c.get(0, 0).is_none(), "the surface 1 charts are gone");
    }

    #[test]
    fn take_of_a_picture_that_doesnt_unpack_keeps_the_chunk_out() {
        let mut c = Charts::new();
        assert!(c.take(&picture(0, 0, 1, true, "rubbish!"), true).is_none());
        assert!(c.get(0, 0).is_none());
    }

    #[test]
    fn stops_come_with_the_map_views_answers_and_stay_for_the_minimaps() {
        let mut c = Charts::new();
        assert_eq!(c.surface(), None);
        let p = black();
        let stops = |name: &str| vec![(1.5, -2.0, name.to_owned())];
        c.take(&Chart { stops: stops("A"), ..picture(0, 0, 1, true, &p) }, true);
        assert_eq!(c.surface(), Some(1));
        assert_eq!(c.get(0, 0).map(|e| e.stops.clone()), Some(stops("A")));
        // The minimap asked without the layers: its picture keeps the held stops.
        c.take(&picture(0, 0, 2, true, &p), false);
        assert_eq!(c.get(0, 0).map(|e| e.stops.clone()), Some(stops("A")));
        // The map view's same answer (the stamp held) replaces them, and another stamp changes nothing.
        c.take(&Chart { stops: stops("B"), ..chart(0, 0, ChartPart::Same { stamp: 2, visible: true }) }, true);
        assert_eq!(c.get(0, 0).map(|e| e.stops.clone()), Some(stops("B")));
        c.take(&Chart { stops: stops("C"), ..chart(0, 0, ChartPart::Same { stamp: 9, visible: true }) }, true);
        assert_eq!(c.get(0, 0).map(|e| e.stops.clone()), Some(stops("B")));
        // Uncharted forgets them with the chunk.
        c.take(&chart(0, 0, ChartPart::Uncharted), true);
        assert!(c.get(0, 0).is_none());
    }

    #[test]
    fn request_asks_for_the_layers_and_the_tags_given() {
        let c = Charts::new();
        assert_eq!(
            c.request(0, 0, 10, 2, "s", true),
            Command::Map { cx1: 0, cy1: 0, cx2: 10, cy2: 2, have: vec![], layers: "s".into(), tags: true }
        );
    }

    #[test]
    fn a_full_set_of_slots_gives_the_farthest_chunk_its_slot() {
        let mut c = Charts::new();
        let p = black();
        for cy in 0..64 {
            for cx in 0..64 {
                c.take(&picture(cx, cy, 1, true, &p), true);
            }
        }
        // From (100, 0) the farthest held chunk is (0, 63).
        let old = c.get(0, 63).expect("held").slot;
        let (slot, _) = c.take(&picture(100, 0, 2, true, &p), true).expect("a new picture");
        assert_eq!(slot, old, "the slot is reused");
        assert!(c.get(0, 63).is_none(), "the farthest chunk is forgotten");
        assert_eq!(c.get(100, 0).map(|e| e.slot), Some(old));
    }

    #[test]
    fn request_cuts_the_area_as_the_bridge_does_and_sends_the_stamps_held() {
        let mut c = Charts::new();
        let p = black();
        c.take(&picture(40, 2, 40, true, &p), true);
        c.take(&picture(36, 1, 36, true, &p), true);
        c.take(&picture(90, 0, 9, true, &p), true);
        // x 0..=100 is centred on 50, so 35..=66; y 0..=2 is short enough to stay.
        assert_eq!(
            c.request(0, 0, 100, 2, "", false),
            Command::Map {
                cx1: 35,
                cy1: 0,
                cx2: 66,
                cy2: 2,
                have: vec![(36, 1, 36), (40, 2, 40)],
                layers: String::new(),
                tags: false
            }
        );
        assert_eq!(
            c.request(0, 0, 10, 2, "", false),
            Command::Map { cx1: 0, cy1: 0, cx2: 10, cy2: 2, have: vec![], layers: String::new(), tags: false },
            "a short request is not cut, and holds nothing in it"
        );
        assert_eq!(
            c.request(0, 0, 0, 100, "", false),
            Command::Map { cx1: 0, cy1: 35, cx2: 0, cy2: 66, have: vec![], layers: String::new(), tags: false },
            "the cut is on each axis"
        );
    }

    /// Answers every chunk of `area` (at time 0: a request with nothing left to answer is over whenever it was).
    fn answer_all(a: &mut Asker, [x1, y1, x2, y2]: Area) {
        for cy in y1..=y2 {
            for cx in x1..=x2 {
                a.answered(cx, cy, 0.0);
            }
        }
    }

    #[test]
    fn asker_goes_through_the_view_nearest_first() {
        let mut a = Asker::default();
        // Two tiles side by side, at the same distance from the middle: the lower tx first.
        let view = [0, 0, 63, 0];
        assert_eq!(a.next(view, 0.0), Some([0, 0, 31, 0]));
        answer_all(&mut a, [0, 0, 31, 0]);
        assert_eq!(a.next(view, 0.5), Some([32, 0, 63, 0]));
    }

    #[test]
    fn asker_asks_for_the_four_nearest_tiles_only() {
        let mut a = Asker::default();
        // Six tiles across; the middle is at 96, so tiles 2 and 3 are nearest, then 1 and 4.
        let view = [0, 0, 191, 0];
        let mut now = 0.0;
        let mut order = Vec::new();
        for _ in 0..4 {
            let area = a.next(view, now).expect("a tile is due");
            order.push(area[0] / CHUNK);
            answer_all(&mut a, area);
            now += 0.3;
        }
        assert_eq!(order, [2, 3, 1, 4]);
        assert_eq!(a.next(view, now), None, "the four are asked for, none is stale yet");
    }

    #[test]
    fn asker_waits_for_each_request_to_be_answered_or_a_second() {
        let mut a = Asker::default();
        let view = [0, 0, 63, 0];
        assert_eq!(a.next(view, 0.0), Some([0, 0, 31, 0]));
        assert_eq!(a.next(view, 0.9), None, "still in flight");
        assert_eq!(a.next(view, 1.0), Some([32, 0, 63, 0]), "a second has passed, so the next one");
    }

    #[test]
    fn asker_gives_the_next_only_0_2_seconds_after_the_last() {
        let mut a = Asker::default();
        let view = [0, 0, 63, 0];
        a.next(view, 0.0);
        answer_all(&mut a, [0, 0, 31, 0]);
        assert_eq!(a.next(view, 0.1), None, "too soon after the last");
        assert_eq!(a.next(view, 0.2), Some([32, 0, 63, 0]));
    }

    #[test]
    fn asker_asks_again_after_4_seconds_and_sends_the_longest_ago_first() {
        let mut a = Asker::default();
        let view = [0, 0, 63, 0];
        assert_eq!(a.next(view, 0.0), Some([0, 0, 31, 0]));
        answer_all(&mut a, [0, 0, 31, 0]);
        assert_eq!(a.next(view, 0.3), Some([32, 0, 63, 0]));
        answer_all(&mut a, [32, 0, 63, 0]);
        assert_eq!(a.next(view, 3.9), None, "asked less than 4 seconds ago");
        assert_eq!(a.next(view, 4.0), Some([0, 0, 31, 0]), "the first one was asked longest ago");
        answer_all(&mut a, [0, 0, 31, 0]);
        assert_eq!(a.next(view, 4.3), Some([32, 0, 63, 0]));
    }

    #[test]
    fn asker_asks_for_a_tile_whose_area_grew_at_once() {
        let mut a = Asker::default();
        assert_eq!(a.next([0, 0, 20, 0], 0.0), Some([0, 0, 20, 0]));
        answer_all(&mut a, [0, 0, 20, 0]);
        assert_eq!(a.next([0, 0, 31, 0], 1.0), Some([0, 0, 31, 0]), "the view grew, so the tile is due");
    }

    #[test]
    fn answers_of_every_chunk_end_a_request_early() {
        let mut a = Asker::default();
        a.next([0, 0, 63, 0], 0.0);
        // Only some of the first area's chunks answered: it is still in flight.
        a.answered(0, 0, 0.1);
        assert_eq!(a.next([0, 0, 63, 0], 0.5), None);
        answer_all(&mut a, [0, 0, 31, 0]);
        assert_eq!(a.next([0, 0, 63, 0], 0.5), Some([32, 0, 63, 0]));
    }

    #[test]
    fn a_request_still_being_answered_is_not_cut_off() {
        let mut a = Asker::default();
        let view = [0, 0, 63, 0];
        a.next(view, 0.0);
        a.answered(0, 0, 0.8);
        a.answered(1, 0, 1.6);
        assert_eq!(a.next(view, 2.5), None, "the last answer is less than a second old");
        a.answered(40, 0, 2.5);
        assert_eq!(a.next(view, 2.6), Some([32, 0, 63, 0]), "silent for a second; other chunks' answers don't count");
    }

    #[test]
    fn tiles_that_keep_growing_take_turns() {
        let mut a = Asker::default();
        // A view two tiles wide that grows down by a chunk each time: both tiles are due each time.
        let mut order = Vec::new();
        for n in 0..4 {
            let area = a.next([0, 0, 63, n], f64::from(n)).expect("a tile is due");
            order.push(area[0] / CHUNK);
            answer_all(&mut a, area);
        }
        assert_eq!(order, [0, 1, 0, 1]);
    }
}
