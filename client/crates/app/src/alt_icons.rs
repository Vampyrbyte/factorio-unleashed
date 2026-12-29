//! Alt mode's icons, planned: what a building or entity ghost shows as its own icons (its recipe, filters, splitter
//! marks, fluid, chest items) and the rows of icons its inventories get (modules, packs, ammunition), each with its
//! place in tiles from the building's position. Pure: the graphics draw the pieces, and nothing is looked up here, so
//! a piece of an item without a picture is still planned (and counted).

use std::time::{Duration, Instant};

use unleashed_assets::AltIcons;
use unleashed_protocol::{AltFilter, AltItem, AltMachine, AltRow, AltView, Side};

use crate::belts::dir4;

/// Most icons a building shows of its own (its filters, its chest's items).
const MAX_OWN: usize = 4;
/// The side of a quality mark, as a share of the icon's side.
const QUALITY_MARK_SIDE: f64 = 0.42;
/// How far a quality mark's left and bottom edges are from the icon's middle, as a share of the icon's side.
const QUALITY_MARK_EDGE: f64 = 0.44;
/// The side of a quality shown alone (a filter of a quality alone), as a share of the icon's side.
const QUALITY_ALONE_SHARE: f64 = 0.875;
/// How far a splitter's filter sits forward of the splitter's position (tiles).
const FILTER_FORWARD: f64 = 0.1;
/// How far a splitter's arrows sit from the splitter's position, forward for the output's and back for the input's.
const ARROW_FORWARD: f64 = 0.25;

/// What a piece draws. The pictures are named, not looked up: the graphics find them by these names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pict<'a> {
    /// The dark blot behind an icon.
    Blot,
    /// An item's icon.
    Item(&'a str),
    /// A recipe's icon.
    Recipe(&'a str),
    /// A fluid's icon.
    Fluid(&'a str),
    /// A quality's own icon, in the middle of its place (a filter of a quality alone).
    Quality(&'a str),
    /// A quality's mark over an icon's bottom left corner.
    QualityMark(&'a str),
    /// The mark of any quality (an item filter without a quality), over an icon's bottom left corner.
    AnyQuality,
    /// The red sign of a blacklist, over its icon.
    Sign,
    /// A yellow arrow, turned by the piece's `turn`. It is drawn at its own size.
    Arrow,
}

impl Pict<'_> {
    /// The order of a building's pieces within it: blots, then icons, then signs and arrows, then quality marks.
    pub fn stage(self) -> u8 {
        match self {
            Pict::Blot => 0,
            Pict::Item(_) | Pict::Recipe(_) | Pict::Fluid(_) | Pict::Quality(_) => 1,
            Pict::Sign | Pict::Arrow => 2,
            Pict::QualityMark(_) | Pict::AnyQuality => 3,
        }
    }
}

/// One picture of a building's Alt-mode icons.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece<'a> {
    pub pict: Pict<'a>,
    /// The middle, in tiles from the building's position.
    pub centre: [f64; 2],
    /// The side of the icon in tiles. Not used by an arrow, which has its own size.
    pub side: f64,
    /// Quarter turns clockwise from north (arrows only): the way the splitter faces.
    pub turn: u8,
}

/// What a building or entity ghost shows in Alt mode: its view, its contents and the rows of its inventories.
#[derive(Debug, Clone, Copy)]
pub struct Building<'a> {
    /// The position in 1/256 tiles.
    pub x: i64,
    pub y: i64,
    /// The prototype's name, which finds its icon settings and pictures.
    pub name: &'a str,
    /// The direction in 1/16 turns.
    pub dir: u8,
    /// The selection box in tiles, turned to the building's direction.
    pub sel: [f64; 4],
    /// What the building shows as its own icons (`extra.av`, `avu`).
    pub view: Option<&'a AltView>,
    /// A chest's items, most first.
    pub chest: &'a [AltItem],
    /// A storage tank's fluid.
    pub fluid: Option<&'a str>,
    /// A machine's slots, or a lab's packs and an ammo turret's ammunition.
    pub machine: Option<&'a AltMachine>,
    /// The rows of icons the building's inventories get (by its prototype).
    pub rows: &'a [AltRow],
}

/// The pieces of what `b` shows, in stage order (see [`Pict::stage`]). Empty when it shows nothing. `icons` are the
/// building's settings: where its own icons are, their side, and whether they have a background.
pub fn pieces<'a>(b: &Building<'a>, icons: &AltIcons) -> Vec<Piece<'a>> {
    let mut out = Vec::new();
    match b.view {
        Some(AltView::Recipe { recipe, quality }) => {
            if icons.show_recipe_icon {
                place_own(&mut out, icons, &[OwnIcon::new(Pict::Recipe(recipe), quality.as_deref())]);
            }
        }
        Some(AltView::Filters { filters, blacklist }) => {
            if filters.is_empty() {
                // A whitelist with nothing passes nothing: the red sign alone. An empty blacklist shows nothing.
                if !blacklist {
                    place_own(&mut out, icons, &[OwnIcon::sign_alone()]);
                }
            } else {
                let items: Vec<OwnIcon> = filters.iter().take(MAX_OWN).map(|f| filter_icon(f, *blacklist)).collect();
                place_own(&mut out, icons, &items);
            }
        }
        Some(AltView::Splitter { filter, input, output }) => {
            splitter(&mut out, b, icons, filter.as_ref(), *input, *output);
        }
        Some(AltView::Pump { fluid }) => place_own(&mut out, icons, &[OwnIcon::plain(Pict::Fluid(fluid))]),
        None => {}
    }
    if !b.chest.is_empty() {
        let items: Vec<OwnIcon> = b
            .chest
            .iter()
            .take(MAX_OWN)
            .map(|item| OwnIcon::new(Pict::Item(item.name.as_str()), item.quality.as_deref()))
            .collect();
        place_own(&mut out, icons, &items);
    }
    if let Some(fluid) = b.fluid {
        place_own(&mut out, icons, &[OwnIcon::plain(Pict::Fluid(fluid))]);
    }
    if let Some(machine) = b.machine {
        machine_rows(&mut out, icons, machine, b.rows);
    }
    out.sort_by_key(|p| p.pict.stage());
    out
}

/// Whether the pieces have an icon, a sign or an arrow to draw (a quality mark or blot alone is not one).
pub fn shows_icons(pieces: &[Piece]) -> bool {
    pieces.iter().any(|p| matches!(p.pict.stage(), 1 | 2))
}

/// An icon a building shows of its own: its picture (None for none), its quality mark, whether a red sign is over it,
/// and its side as a share of the building's icon side.
#[derive(Debug, Clone, Copy)]
struct OwnIcon<'a> {
    pict: Option<Pict<'a>>,
    mark: Option<Pict<'a>>,
    sign: bool,
    share: f64,
}

impl<'a> OwnIcon<'a> {
    /// A picture with no mark, sign or change of side.
    fn plain(pict: Pict<'a>) -> Self {
        Self { pict: Some(pict), mark: None, sign: false, share: 1.0 }
    }

    /// A picture in an optional quality: normal has no mark, `Some("")` any quality.
    fn new(pict: Pict<'a>, quality: Option<&'a str>) -> Self {
        Self { mark: quality_mark(quality), ..Self::plain(pict) }
    }

    /// The red sign alone, with no picture (a whitelist with nothing in it).
    fn sign_alone() -> Self {
        Self { pict: None, mark: None, sign: true, share: 1.0 }
    }
}

/// The mark of a quality: None for normal, the any-quality mark for `Some("")`, else the quality's own mark.
fn quality_mark(quality: Option<&str>) -> Option<Pict<'_>> {
    match quality {
        None => None,
        Some("") => Some(Pict::AnyQuality),
        Some(q) => Some(Pict::QualityMark(q)),
    }
}

/// A filter as an icon: its item in its quality, a quality alone as that quality's smaller icon, with the red sign
/// when the filter belongs to a blacklist.
fn filter_icon<'a>(filter: &'a AltFilter, blacklist: bool) -> OwnIcon<'a> {
    let mut icon = if !filter.name.is_empty() {
        OwnIcon::new(Pict::Item(filter.name.as_str()), filter.quality.as_deref())
    } else {
        match filter.quality.as_deref() {
            Some(q) if !q.is_empty() => OwnIcon { share: QUALITY_ALONE_SHARE, ..OwnIcon::plain(Pict::Quality(q)) },
            // A quality alone that is normal or any: no picture to show.
            _ => OwnIcon { pict: None, mark: None, sign: false, share: 1.0 },
        }
    };
    icon.sign = blacklist;
    icon
}

/// Places `items` as a building's own icons: one at its shift, or several on the grid `own_places` gives.
fn place_own<'a>(out: &mut Vec<Piece<'a>>, icons: &AltIcons, items: &[OwnIcon<'a>]) {
    let places = own_places(items.len(), icons.shift, icons.scale, icons.scale_for_many);
    for (item, (centre, side)) in items.iter().zip(places) {
        place_icon(out, icons, item, centre, side * item.share);
    }
}

/// Adds one icon at `centre` of side `side`: its blot (when the building's icons have one), its picture, its red sign
/// and its quality mark, in that order. An icon with no picture and no sign is nothing.
fn place_icon<'a>(out: &mut Vec<Piece<'a>>, icons: &AltIcons, item: &OwnIcon<'a>, centre: [f64; 2], side: f64) {
    if item.pict.is_none() && !item.sign {
        return;
    }
    let mut add = |pict: Pict<'a>| out.push(Piece { pict, centre, side, turn: 0 });
    // The prototype's setting is about its recipe's icon; every other icon has its blot.
    if icons.draw_background || !matches!(item.pict, Some(Pict::Recipe(_))) {
        add(Pict::Blot);
    }
    if let Some(pict) = item.pict {
        add(pict);
    }
    if item.sign {
        add(Pict::Sign);
    }
    if let Some(mark) = item.mark {
        add(mark);
    }
}

/// A splitter's own marks: its filter over the output's side, or the output's arrow when it has no filter, and the
/// input's arrow. The filter's side is the building's icon side.
fn splitter<'a>(
    out: &mut Vec<Piece<'a>>,
    b: &Building<'a>,
    icons: &AltIcons,
    filter: Option<&'a AltFilter>,
    input: Side,
    output: Side,
) {
    // The tiles it covers across its direction: the selection box's x extent facing north or south, else its y
    // extent, up to whole tiles (a splitter's box is a little narrower than its two tiles).
    let extent = if dir4(b.dir).is_multiple_of(2) { b.sel[2] - b.sel[0] } else { b.sel[3] - b.sel[1] };
    let across = (extent - 1e-6).ceil();
    let places = splitter_places(dir4(b.dir), across, input, output);
    match (filter, places.filter, places.output) {
        (Some(filter), Some(at), _) => {
            let icon = filter_icon(filter, false);
            place_icon(out, icons, &icon, at, icons.scale * icon.share);
        }
        (None, _, Some(at)) => arrow(out, at, dir4(b.dir)),
        _ => {}
    }
    if let Some(at) = places.input {
        arrow(out, at, dir4(b.dir));
    }
}

/// Adds a yellow arrow at `at`, turned to `turn` quarter turns.
fn arrow<'a>(out: &mut Vec<Piece<'a>>, at: [f64; 2], turn: u8) {
    out.push(Piece { pict: Pict::Arrow, centre: at, side: 1.0, turn });
}

/// The icons of a machine's inventories: its module slots (with quality marks, unless a beacon shows its own), a
/// lab's packs and an ammo turret's ammunition (without marks). Each slot is in its place, empty or not.
fn machine_rows<'a>(out: &mut Vec<Piece<'a>>, icons: &AltIcons, machine: &'a AltMachine, rows: &[AltRow]) {
    for row in rows {
        let (slots, marks) = match row.kind {
            'm' if !icons.module_icons_suppressed => (&machine.modules, true),
            'l' => (&machine.others, true),
            'a' => (&machine.others, false),
            _ => continue,
        };
        for (slot, place) in slots.iter().zip(row_places(slots.len(), row)) {
            let (Some(item), Some(at)) = (slot, place) else { continue };
            let quality = if marks { item.quality.as_deref() } else { None };
            let icon = OwnIcon::new(Pict::Item(item.name.as_str()), quality);
            place_icon(out, icons, &icon, at, row.scale);
        }
    }
}

/// The places of `n` icons a building shows of its own (tiles from its position, and each icon's side). One icon is at
/// `shift` with the side `scale`. Two or more (at most four) are `0.5 * scale_for_many` square on a grid of that step,
/// the grid's middle at `shift`: two a row, the third icon below the first.
pub fn own_places(n: usize, shift: [f64; 2], scale: f64, scale_for_many: f64) -> Vec<([f64; 2], f64)> {
    match n {
        0 => Vec::new(),
        1 => vec![(shift, scale)],
        _ => {
            let n = n.min(MAX_OWN);
            let step = 0.5 * scale_for_many;
            let rows = n.div_ceil(2) as f64;
            (0..n)
                .map(|i| {
                    let (column, row) = ((i % 2) as f64, (i / 2) as f64);
                    let x = shift[0] + (column - 0.5) * step;
                    let y = shift[1] + (row - (rows - 1.0) / 2.0) * step;
                    ([x, y], step)
                })
                .collect()
        }
    }
}

/// The places of `n` icons in an inventory's row (tiles from the building's position), one per slot: None past the
/// row's `max_rows`. Slot `i` is in column `i % per_row` and row `i / per_row`; the columns are centred on `shift`. The
/// first row is lifted by `lift` when there are several rows.
pub fn row_places(n: usize, row: &AltRow) -> Vec<Option<[f64; 2]>> {
    let per = (row.per_row.max(1)) as usize;
    let columns = n.min(per);
    let rows = n.div_ceil(per);
    (0..n)
        .map(|i| {
            let (column, line) = (i % per, i / per);
            if line >= row.max_rows as usize {
                return None;
            }
            let x = row.shift[0] + (column as f64 - (columns as f64 - 1.0) / 2.0) * row.scale * row.separation;
            let mut y = row.shift[1] + line as f64 * row.scale;
            if line == 0 && rows > 1 {
                y += row.lift;
            }
            Some([x, y])
        })
        .collect()
}

/// Where a splitter's marks go (tiles from its position): the filter, the output's arrow and the input's arrow. A side
/// with no priority has none: the filter and the output's arrow are both None when the output has none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitterPlaces {
    pub filter: Option<[f64; 2]>,
    pub output: Option<[f64; 2]>,
    pub input: Option<[f64; 2]>,
}

/// The splitter's marks for a splitter `width` tiles across, facing `dir` quarter turns clockwise from north. Its
/// priorities are `input` and `output`, each `Left` or `Right` (seen from the way it faces) or `None`. The filter is
/// `FILTER_FORWARD` ahead, the output's arrow `ARROW_FORWARD` ahead and the input's `ARROW_FORWARD` behind; each sits
/// a quarter of the width to its priority's side.
pub fn splitter_places(dir: u8, width: f64, input: Side, output: Side) -> SplitterPlaces {
    let quarter = width / 4.0;
    // The place with the side's offset across the splitter and `forward` tiles ahead, before it is turned.
    let at = |side: Side, forward: f64| {
        let across = match side {
            Side::Left => -quarter,
            Side::Right => quarter,
            Side::None => return None,
        };
        Some(turn_quarters([across, -forward], dir))
    };
    SplitterPlaces {
        filter: at(output, FILTER_FORWARD),
        output: at(output, ARROW_FORWARD),
        input: at(input, -ARROW_FORWARD),
    }
}

/// Turns the point `p` (y south) by `quarters` quarter turns clockwise.
fn turn_quarters(p: [f64; 2], quarters: u8) -> [f64; 2] {
    (0..quarters % 4).fold(p, |[x, y], _| [-y, x])
}

/// The square (x1, y1, x2, y2 in tiles) of a quality mark over an icon of side `side` whose middle is `centre`: its
/// left edge `QUALITY_MARK_EDGE` of the side left of the middle, its bottom edge as far below it, and its own side
/// `QUALITY_MARK_SIDE` of the icon's.
pub fn quality_square(centre: [f64; 2], side: f64) -> [f64; 4] {
    let left = centre[0] - QUALITY_MARK_EDGE * side;
    let bottom = centre[1] + QUALITY_MARK_EDGE * side;
    let mark = QUALITY_MARK_SIDE * side;
    [left, bottom - mark, left + mark, bottom]
}

/// Paces the log line that counts the buildings with icons in Alt mode: one second after Alt mode went on, then
/// whenever the count has changed, at most once a second.
#[derive(Debug, Default)]
pub struct CountLog {
    /// When Alt mode went on, None while it is off.
    on_since: Option<Instant>,
    /// The last line's time and count.
    last: Option<(Instant, usize)>,
}

impl CountLog {
    /// Called each frame with the time, whether Alt mode is on and the count. Returns the count when a line is due.
    /// Off, it starts again from nothing, so the next turning on logs its own first line.
    pub fn check(&mut self, now: Instant, on: bool, count: usize) -> Option<usize> {
        if !on {
            *self = Self::default();
            return None;
        }
        let since = *self.on_since.get_or_insert(now);
        if now.duration_since(since) < Duration::from_secs(1) {
            return None;
        }
        let due = match self.last {
            None => true,
            Some((at, shown)) => shown != count && now.duration_since(at) >= Duration::from_secs(1),
        };
        if !due {
            return None;
        }
        self.last = Some((now, count));
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use unleashed_assets::AltIcons;
    use unleashed_protocol::{AltFilter, AltItem, AltMachine, AltRow, AltView, Side};

    use super::*;

    /// Whether two positions are the same to 1e-3.
    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    fn row() -> AltRow {
        AltRow { kind: 'm', shift: [0.0, 0.7], scale: 0.5, per_row: 4, max_rows: 3, separation: 1.1, lift: -0.1 }
    }

    fn item(name: &str, quality: Option<&str>) -> AltItem {
        AltItem { name: name.into(), quality: quality.map(str::to_owned) }
    }

    fn filter(name: &str, quality: Option<&str>) -> AltFilter {
        AltFilter { name: name.into(), quality: quality.map(str::to_owned), comparator: "=".into() }
    }

    /// A building at the origin facing north, with nothing to show.
    fn building<'a>() -> Building<'a> {
        Building {
            x: 0,
            y: 0,
            name: "b",
            dir: 0,
            sel: [-1.0, -1.0, 1.0, 1.0],
            view: None,
            chest: &[],
            fluid: None,
            machine: None,
            rows: &[],
        }
    }

    fn picts<'a>(pieces: &[Piece<'a>]) -> Vec<Pict<'a>> {
        pieces.iter().map(|p| p.pict).collect()
    }

    #[test]
    fn one_own_icon_is_at_the_shift_with_the_scale() {
        let places = own_places(1, [0.0, -0.3], 1.0, 1.0);
        assert_eq!(places.len(), 1);
        assert!(near(places[0].0, [0.0, -0.3]) && (places[0].1 - 1.0).abs() < 1e-3);
    }

    #[test]
    fn three_own_icons_are_two_over_one_on_a_grid_of_the_half_side() {
        let places = own_places(3, [0.0, -0.3], 1.0, 1.0);
        let at: Vec<[f64; 2]> = places.iter().map(|p| p.0).collect();
        assert!(near(at[0], [-0.25, -0.55]) && near(at[1], [0.25, -0.55]) && near(at[2], [-0.25, -0.05]));
        assert!(places.iter().all(|p| (p.1 - 0.5).abs() < 1e-3));
    }

    #[test]
    fn two_own_icons_are_side_by_side_and_more_than_four_are_cut_to_four() {
        let two = own_places(2, [0.0, 0.0], 1.0, 1.0);
        assert!(near(two[0].0, [-0.25, 0.0]) && near(two[1].0, [0.25, 0.0]));
        assert_eq!(own_places(5, [0.0, 0.0], 1.0, 1.0).len(), 4);
        assert!(own_places(0, [0.0, 0.0], 1.0, 1.0).is_empty());
    }

    #[test]
    fn two_module_slots_in_a_row_are_centred_on_the_shift() {
        let places = row_places(2, &row());
        assert!(near(places[0].unwrap(), [-0.275, 0.7]) && near(places[1].unwrap(), [0.275, 0.7]));
    }

    #[test]
    fn eight_slots_in_two_rows_are_lifted_in_the_first_row_only() {
        let places = row_places(8, &AltRow { shift: [0.0, 0.95], ..row() });
        let at: Vec<[f64; 2]> = places.iter().map(|p| p.unwrap()).collect();
        assert!(near(at[0], [-0.825, 0.85]) && near(at[3], [0.825, 0.85]));
        assert!(near(at[4], [-0.825, 1.45]) && near(at[7], [0.825, 1.45]));
    }

    #[test]
    fn a_slot_in_the_third_place_stands_third_and_the_row_is_centred_on_its_slots() {
        // Three slots in a row of four: the columns are centred on the three, so the third is 0.55 to the right.
        let places = row_places(3, &row());
        assert!(near(places[2].unwrap(), [0.55, 0.7]), "{:?}", places[2]);
        assert_eq!(places.len(), 3);
        // Three slots of scale 1, separation 1, centred on 0: the first at -1, the third at 1.
        let spaced = row_places(3, &AltRow { shift: [0.0, 0.0], scale: 1.0, separation: 1.0, lift: 0.0, ..row() });
        assert!(near(spaced[0].unwrap(), [-1.0, 0.0]) && near(spaced[2].unwrap(), [1.0, 0.0]));
    }

    #[test]
    fn twelve_slots_in_rows_of_six_with_a_separation_are_placed_by_the_row() {
        let places = row_places(12, &AltRow { shift: [0.0, 0.0], separation: 0.909, per_row: 6, ..row() });
        assert!(near(places[0].unwrap(), [-1.136, -0.1]));
        assert!(near(places[6].unwrap(), [-1.136, 0.5]));
    }

    #[test]
    fn a_row_stops_at_its_max_rows_and_an_empty_inventory_has_no_places() {
        let places = row_places(8, &AltRow { max_rows: 1, ..row() });
        assert!(places[..4].iter().all(Option::is_some) && places[4..].iter().all(Option::is_none));
        assert!(row_places(0, &row()).is_empty());
    }

    #[test]
    fn a_north_facing_splitter_has_its_filter_and_arrows_on_the_left() {
        let p = splitter_places(0, 2.0, Side::Left, Side::Left);
        assert!(near(p.filter.unwrap(), [-0.5, -0.1]));
        assert!(near(p.output.unwrap(), [-0.5, -0.25]));
        assert!(near(p.input.unwrap(), [-0.5, 0.25]));
    }

    #[test]
    fn an_east_facing_splitter_turns_its_places_with_it() {
        let p = splitter_places(1, 2.0, Side::Left, Side::Right);
        assert!(near(p.input.unwrap(), [-0.25, -0.5]));
        assert!(near(p.output.unwrap(), [0.25, 0.5]));
        assert!(near(p.filter.unwrap(), [0.1, 0.5]));
    }

    #[test]
    fn a_splitter_without_an_output_priority_has_no_filter_or_output_arrow() {
        let p = splitter_places(0, 2.0, Side::Right, Side::None);
        assert!(p.filter.is_none() && p.output.is_none() && p.input.is_some());
    }

    #[test]
    fn a_quality_mark_is_in_the_bottom_left_of_its_icon() {
        let square = quality_square([0.0, 0.0], 1.0);
        let expected = [-0.44, 0.02, -0.02, 0.44];
        assert!(square.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "{square:?}");
    }

    #[test]
    fn a_recipe_with_a_quality_shows_its_blot_icon_and_mark_in_that_order() {
        let view = AltView::Recipe { recipe: "gear".into(), quality: Some("rare".into()) };
        let b = Building { view: Some(&view), ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        assert_eq!(picts(&p), vec![Pict::Blot, Pict::Recipe("gear"), Pict::QualityMark("rare")]);
        assert!(near(p[1].centre, [0.0, 0.0]) && (p[1].side - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_silo_and_a_recipe_without_its_background_show_less() {
        let view = AltView::Recipe { recipe: "gear".into(), quality: None };
        let silo = AltIcons { show_recipe_icon: false, ..AltIcons::DEFAULT };
        let plain = AltIcons { draw_background: false, ..AltIcons::DEFAULT };
        let b = Building { view: Some(&view), ..building() };
        assert!(pieces(&b, &silo).is_empty(), "a rocket silo has no recipe icon");
        assert_eq!(picts(&pieces(&b, &plain)), vec![Pict::Recipe("gear")]);
        let pump = AltView::Pump { fluid: "water".into() };
        let b = Building { view: Some(&pump), ..building() };
        assert_eq!(picts(&pieces(&b, &plain)), vec![Pict::Blot, Pict::Fluid("water")], "only the recipe's icon");
    }

    #[test]
    fn a_splitters_marks_go_by_the_tiles_it_covers_not_by_its_narrower_box() {
        let view = AltView::Splitter { filter: None, input: Side::None, output: Side::Left };
        let wide = Building { view: Some(&view), sel: [-0.9, -0.5, 0.9, 0.5], ..building() };
        assert!(near(pieces(&wide, &AltIcons::DEFAULT)[0].centre, [-0.5, -0.25]));
        let lane = Building { view: Some(&view), sel: [-0.5, -0.5, 0.5, 0.5], ..building() };
        assert!(near(pieces(&lane, &AltIcons::DEFAULT)[0].centre, [-0.25, -0.25]));
        let east = Building { dir: 4, view: Some(&view), sel: [-0.5, -0.9, 0.5, 0.9], ..building() };
        assert!(near(pieces(&east, &AltIcons::DEFAULT)[0].centre, [0.25, -0.5]));
    }

    #[test]
    fn a_blacklist_puts_a_red_sign_over_each_filter() {
        let filters = vec![filter("iron-plate", None), filter("copper-plate", None)];
        let view = AltView::Filters { filters, blacklist: true };
        let b = Building { view: Some(&view), ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        let signs = p.iter().filter(|x| x.pict == Pict::Sign).count();
        assert_eq!(signs, 2);
        assert_eq!(p.iter().filter(|x| x.pict == Pict::Blot).count(), 2, "each icon has its blot");
    }

    #[test]
    fn an_empty_whitelist_shows_the_red_sign_alone_and_an_empty_blacklist_nothing() {
        let whitelist = AltView::Filters { filters: vec![], blacklist: false };
        let blacklist = AltView::Filters { filters: vec![], blacklist: true };
        let shift = AltIcons { shift: [0.0, 0.5], ..AltIcons::DEFAULT };
        let b = Building { view: Some(&whitelist), ..building() };
        let p = pieces(&b, &shift);
        assert_eq!(picts(&p), vec![Pict::Blot, Pict::Sign]);
        assert!(near(p[1].centre, [0.0, 0.5]));
        let b = Building { view: Some(&blacklist), ..building() };
        assert!(pieces(&b, &shift).is_empty());
    }

    #[test]
    fn a_filter_with_any_quality_has_the_any_mark_and_a_quality_alone_is_a_smaller_icon() {
        let view =
            AltView::Filters { filters: vec![filter("gear", Some("")), filter("", Some("rare"))], blacklist: false };
        let b = Building { view: Some(&view), ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        assert!(p.iter().any(|x| x.pict == Pict::AnyQuality));
        let alone = p.iter().find(|x| x.pict == Pict::Quality("rare")).expect("the quality's icon");
        assert!(
            (alone.side - 0.5 * 0.875).abs() < 1e-3,
            "two filters: each side is half of the scale 1, then 0.875 of it"
        );
    }

    #[test]
    fn a_splitter_with_a_filter_shows_it_over_the_output_and_an_arrow_at_the_input() {
        let f = filter("iron-plate", None);
        let view = AltView::Splitter { filter: Some(f), input: Side::Left, output: Side::Right };
        let b = Building { view: Some(&view), sel: [-1.0, -0.5, 1.0, 0.5], ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        let icon = p.iter().find(|x| x.pict == Pict::Item("iron-plate")).expect("the filter");
        assert!(near(icon.centre, [0.5, -0.1]), "{:?}", icon.centre);
        assert!((icon.side - 1.0).abs() < 1e-3, "the building's icon side");
        let arrows: Vec<&Piece> = p.iter().filter(|x| x.pict == Pict::Arrow).collect();
        assert_eq!(arrows.len(), 1, "the input's arrow alone: no arrow at the output");
        assert!(near(arrows[0].centre, [-0.5, 0.25]));
    }

    #[test]
    fn a_splitter_filter_of_a_quality_alone_is_the_smaller_quality_icon_on_the_output_side() {
        let f = filter("", Some("rare"));
        let view = AltView::Splitter { filter: Some(f), input: Side::None, output: Side::Left };
        let b = Building { view: Some(&view), sel: [-1.0, -0.5, 1.0, 0.5], ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        let icon = p.iter().find(|x| x.pict == Pict::Quality("rare")).expect("the quality's icon");
        assert!(near(icon.centre, [-0.5, -0.1]), "{:?}", icon.centre);
        assert!((icon.side - 0.875).abs() < 1e-3, "0.875 of the splitter's icon side of 1");
    }

    #[test]
    fn a_splitter_without_a_filter_has_a_yellow_arrow_at_the_output() {
        let view = AltView::Splitter { filter: None, input: Side::None, output: Side::Left };
        let b = Building { view: Some(&view), sel: [-1.0, -0.5, 1.0, 0.5], ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        assert_eq!(picts(&p), vec![Pict::Arrow]);
        assert!(near(p[0].centre, [-0.5, -0.25]), "the output's arrow, a quarter of the width to its side");
        assert_eq!(p[0].turn, 0);
    }

    #[test]
    fn a_chest_shows_its_four_most_items_each_with_its_quality_mark() {
        let chest = vec![
            item("iron-plate", None),
            item("iron-plate", Some("rare")),
            item("copper-plate", None),
            item("gear", None),
            item("pipe", None),
        ];
        let b = Building { chest: &chest, ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        assert_eq!(p.iter().filter(|x| matches!(x.pict, Pict::Item(_))).count(), 4);
        assert_eq!(p.iter().filter(|x| matches!(x.pict, Pict::QualityMark("rare"))).count(), 1);
    }

    #[test]
    fn a_pump_and_a_tank_show_their_fluid() {
        let pump = AltView::Pump { fluid: "water".into() };
        let b = Building { view: Some(&pump), ..building() };
        assert_eq!(picts(&pieces(&b, &AltIcons::DEFAULT)), vec![Pict::Blot, Pict::Fluid("water")]);
        let tank = Building { fluid: Some("crude-oil"), ..building() };
        assert_eq!(picts(&pieces(&tank, &AltIcons::DEFAULT)), vec![Pict::Blot, Pict::Fluid("crude-oil")]);
    }

    #[test]
    fn a_module_in_the_third_slot_stands_third_and_an_ammunition_has_no_mark() {
        let machine = AltMachine {
            modules: vec![None, None, Some(item("speed-module", Some("rare"))), None],
            others: vec![Some(item("firearm-magazine", Some("rare")))],
        };
        let rows = [AltRow { kind: 'm', ..row() }, AltRow { kind: 'a', shift: [0.0, 2.0], ..row() }];
        let b = Building { machine: Some(&machine), rows: &rows, ..building() };
        let p = pieces(&b, &AltIcons::DEFAULT);
        // Four slots in a row of four: the third is 0.275 right of the middle.
        let module = p.iter().find(|x| x.pict == Pict::Item("speed-module")).expect("the module");
        assert!(near(module.centre, [0.275, 0.7]), "{:?}", module.centre);
        assert!(p.iter().any(|x| x.pict == Pict::QualityMark("rare")), "the module's mark");
        let ammo = p.iter().find(|x| x.pict == Pict::Item("firearm-magazine")).expect("the ammunition");
        assert!(near(ammo.centre, [0.0, 2.0]), "one ammunition in the row's shift");
        assert_eq!(p.iter().filter(|x| matches!(x.pict, Pict::QualityMark(_))).count(), 1, "ammunition has no mark");
    }

    #[test]
    fn a_beacon_that_shows_its_own_modules_gets_no_module_icons() {
        let machine = AltMachine { modules: vec![Some(item("speed-module", None))], others: vec![] };
        let rows = [AltRow { kind: 'm', ..row() }];
        let suppressed = AltIcons { module_icons_suppressed: true, ..AltIcons::DEFAULT };
        let b = Building { machine: Some(&machine), rows: &rows, ..building() };
        assert!(pieces(&b, &suppressed).is_empty());
        assert!(!pieces(&b, &AltIcons::DEFAULT).is_empty());
    }

    #[test]
    fn a_building_with_nothing_to_show_has_no_pieces_and_a_blot_alone_is_not_an_icon() {
        assert!(pieces(&building(), &AltIcons::DEFAULT).is_empty());
        let blot_only = vec![Piece { pict: Pict::Blot, centre: [0.0, 0.0], side: 1.0, turn: 0 }];
        assert!(!shows_icons(&blot_only));
        let icon = vec![Piece { pict: Pict::Item("gear"), centre: [0.0, 0.0], side: 1.0, turn: 0 }];
        assert!(shows_icons(&icon));
    }

    #[test]
    fn the_count_log_is_written_a_second_after_alt_mode_went_on_then_when_the_count_changes_a_second_apart() {
        let t0 = Instant::now();
        let s = |secs: f64| t0 + Duration::from_secs_f64(secs);
        let mut log = CountLog::default();
        assert_eq!(log.check(s(0.0), true, 3), None, "not yet a second");
        assert_eq!(log.check(s(0.5), true, 3), None);
        assert_eq!(log.check(s(1.0), true, 3), Some(3), "the first line, a second on");
        assert_eq!(log.check(s(1.5), true, 5), None, "changed, but less than a second after the last");
        assert_eq!(log.check(s(2.0), true, 5), Some(5), "changed, a second after");
        assert_eq!(log.check(s(4.0), true, 5), None, "no change, no line");
        assert_eq!(log.check(s(5.0), false, 0), None, "off writes nothing");
        assert_eq!(log.check(s(5.5), true, 2), None, "a new turning on waits a second again");
        assert_eq!(log.check(s(6.5), true, 2), Some(2));
    }
}
