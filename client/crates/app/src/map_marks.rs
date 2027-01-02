//! The map's marks: the train stops' pictures and names, and the tags' pictures and words, drawn over the chart at the
//! map's zoom. A mark's place is worked out from the map's centre and zoom, as the chart's chunks are; its size follows
//! the zoom (a tag's icon keeps its tiles, the pins and stops shrink from a zoom of 0.1 down). Drawn again only when
//! what it shows has changed (as `minimap` is).

use glam::DVec2;
use unleashed_assets::Layer;
use unleashed_assets::gui::{GuiDb, signal_key};
use unleashed_protocol::Tag;
use unleashed_render::{PIXELS_PER_TILE_AT_ZOOM_1, Renderer, UiQuad};

use crate::ui::{Align, ICON, TextAt, Ui, WHITE};

/// A tag's icon is this many tiles wide when the dump gives no `chart.custom_tag_scale`.
const TAG_TILES: f64 = 18.0;
/// The name of a train stop's picture and of a tag's pin, and the font of the words (the game's).
const STOP_PICTURE: &str = "train_stop_in_map_view";
const PIN_PICTURE: &str = "custom_tag_in_map_view";
const WORDS_FONT: &str = "default-bold";
/// The words of a tag start this share of its picture's width right of its middle; a train stop's name, half.
const TAG_WORDS_SHARE: f64 = 0.25;
const STOP_WORDS_SHARE: f64 = 0.5;
/// A train stop's name is turned 30 degrees anticlockwise (negative: clockwise is positive on the screen).
const STOP_ANGLE: f32 = -std::f32::consts::PI / 6.0;

/// A tag's icon's width in window pixels at interface scale 1: 32 pixels a tile at zoom 1, so `tiles` tiles at `zoom`.
pub fn icon_width(zoom: f64, tiles: f64) -> f64 {
    ICON * tiles * zoom
}

/// The scale of a pin or a train stop at `zoom`, at interface scale `scale`: 1 up to a zoom of 0.1, then smaller, as the
/// game shrinks them (min(1, 10 zoom) times the scale).
pub fn mark_scale(zoom: f64, scale: f64) -> f64 {
    (10.0 * zoom).min(1.0) * scale
}

/// Where the words of a mark start: `share` of the picture's `width` right of its middle `centre`, on the middle's line.
pub fn words_at(centre: DVec2, width: f64, share: f64) -> DVec2 {
    DVec2::new(centre.x + width * share, centre.y)
}

/// Whether a square of half side `half` round `centre` can touch the window of `size` pixels: a cull, so a mark that
/// only might is drawn.
pub fn touches(size: (f64, f64), centre: DVec2, half: f64) -> bool {
    centre.x + half >= 0.0 && centre.x - half <= size.0 && centre.y + half >= 0.0 && centre.y - half <= size.1
}

/// What the marks show in one frame: the map's centre, zoom, window and interface scale, the surface's tags and the
/// train stops of the held chunks (positions in tiles), and whether tags and stop names show.
pub struct View<'a> {
    pub centre: DVec2,
    pub zoom: f64,
    pub window: (u32, u32),
    pub scale: f64,
    pub tags: &'a [Tag],
    pub stops: Vec<(f64, f64, &'a str)>,
    pub show_tags: bool,
    pub show_names: bool,
}

/// What the marks were last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    centre: DVec2,
    zoom: f64,
    window: (u32, u32),
    scale: f64,
    tags: Vec<Tag>,
    stops: Vec<(f64, f64, String)>,
    show_tags: bool,
    show_names: bool,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

impl Key {
    /// Whether this key is what `view` would draw now, with `arrivals` pictures. Compares without copying the view.
    fn matches(&self, view: &View, arrivals: u64) -> bool {
        self.centre == view.centre
            && self.zoom == view.zoom
            && self.window == view.window
            && self.scale == view.scale
            && self.show_tags == view.show_tags
            && self.show_names == view.show_names
            && self.arrivals == arrivals
            && self.tags == view.tags
            && self.stops.len() == view.stops.len()
            && self.stops.iter().zip(&view.stops).all(|(a, b)| a.0 == b.0 && a.1 == b.1 && a.2 == b.2)
    }

    fn of(view: &View, arrivals: u64) -> Key {
        Key {
            centre: view.centre,
            zoom: view.zoom,
            window: view.window,
            scale: view.scale,
            tags: view.tags.to_vec(),
            stops: view.stops.iter().map(|&(x, y, name)| (x, y, name.to_string())).collect(),
            show_tags: view.show_tags,
            show_names: view.show_names,
            arrivals,
        }
    }
}

/// The marks as quads of the interface: drawn only when they have changed.
#[derive(Default)]
pub struct Marks {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl Marks {
    /// Draws the marks of `view`, or clears them when `view` is None (the chart doesn't show) or there are no interface
    /// styles. True when the drawing changed.
    pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool {
        let (Some(gui), Some(view)) = (gui, view) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        if self.drawn.as_ref().is_some_and(|key| key.matches(view, ui.arrivals)) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, view, &mut self.quads);
        self.drawn = Some(Key::of(view, ui.arrivals));
        true
    }

    /// The marks' quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The picture of a tag: its icon's layers and their scale (the icon is `icon_width` wide), or None for the pin with the
/// scale of a pin. An icon is looked up by its type; a type with no icon here is drawn as the pin.
fn tag_picture<'a>(gui: &'a GuiDb, tag: &Tag, zoom: f64, scale: f64) -> (Option<&'a [Layer]>, f64) {
    let tiles = gui.chart_tag_tiles.unwrap_or(TAG_TILES);
    let icon = tag.icon.as_ref().and_then(|(kind, name)| match kind.as_str() {
        "item" => gui.icons.get(name),
        "fluid" | "virtual" => gui.signal_icons.get(&signal_key(kind, name)),
        "entity" => gui.target_icons.get(name),
        _ => None,
    });
    match icon.filter(|layers| !layers.is_empty()) {
        Some(layers) => (Some(layers.as_slice()), icon_width(zoom, tiles) / ICON * scale),
        None => (None, mark_scale(zoom, scale)),
    }
}

/// The marks' quads: the stops' pictures, the tags' pictures, then the words of the stops and the tags. Each is left
/// out when it can't touch the window, and the pictures or words that aren't loaded are left out too.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, view: &View, out: &mut Vec<UiQuad>) {
    let s = view.scale;
    let zoom = view.zoom;
    let window = (f64::from(view.window.0), f64::from(view.window.1));
    let mid = DVec2::new(window.0 / 2.0, window.1 / 2.0);
    let ppt = PIXELS_PER_TILE_AT_ZOOM_1 * zoom;
    let place = |x: f64, y: f64| mid + (DVec2::new(x, y) - view.centre) * ppt;
    let font = gui.fonts.get(WORDS_FONT);
    let em = font.map_or(0.0, |f| (f64::from(f.size) * s) as f32);
    let stop_k = mark_scale(zoom, s);
    let stops: Vec<(DVec2, &str)> = view.stops.iter().map(|&(x, y, name)| (place(x, y), name)).collect();
    // The stops' pictures, always: their names only with their switch.
    if let Some(layer) = gui.sprites.get(STOP_PICTURE) {
        for (centre, _) in &stops {
            if let Some(half) = half_side(layer, stop_k)
                && touches(window, *centre, half)
            {
                centred(ui, out, layer, *centre, stop_k);
            }
        }
    }
    let tags: Vec<(DVec2, &Tag, Option<&[Layer]>, f64)> = if view.show_tags {
        view.tags
            .iter()
            .map(|tag| {
                let (layers, k) = tag_picture(gui, tag, zoom, s);
                (place(tag.x, tag.y), tag, layers, k)
            })
            .collect()
    } else {
        Vec::new()
    };
    for (centre, _, layers, k) in &tags {
        match layers {
            Some(layers) => {
                let half = ICON * k / 2.0;
                if touches(window, *centre, half) {
                    ui.icon(out, layers, [centre.x - half, centre.y - half], *k, 1.0);
                }
            }
            None => {
                if let Some(layer) = gui.sprites.get(PIN_PICTURE)
                    && let Some(half) = half_side(layer, *k)
                    && touches(window, *centre, half)
                {
                    centred(ui, out, layer, *centre, *k);
                }
            }
        }
    }
    let Some(font) = font else { return };
    if view.show_names {
        for (centre, name) in &stops {
            let at = words_at(*centre, ICON * stop_k, STOP_WORDS_SHARE);
            let reach = ui.text_width(font, em, name) as f64 + f64::from(em);
            if touches(window, at, reach) {
                let at = TextAt { x: at.x, y: at.y, align: Align::Left, middle: true };
                ui.text_turned(renderer, out, font, em, name, at, WHITE, outline(s), STOP_ANGLE);
            }
        }
    }
    for (centre, tag, _, k) in &tags {
        if tag.text.is_empty() {
            continue;
        }
        let at = words_at(*centre, ICON * k, TAG_WORDS_SHARE);
        let reach = ui.text_width(font, em, &tag.text) as f64 + f64::from(em);
        if touches(window, at, reach) {
            let at = TextAt { x: at.x, y: at.y, align: Align::Left, middle: true };
            ui.text(renderer, out, font, em, &tag.text, at, WHITE, outline(s));
        }
    }
}

/// The black outline of the words: one pixel at interface scale 1.
fn outline(scale: f64) -> f32 {
    scale as f32
}

/// Half the side of the square that holds `layer` drawn at scale `k` (the larger of its width and height), or None when
/// the picture has no size.
fn half_side(layer: &Layer, k: f64) -> Option<f64> {
    let (_, [w, h]) = layer.icon_box(ICON * k);
    let side = w.max(h);
    (side > 0.0).then_some(side / 2.0)
}

/// Draws `layer` with its middle at `centre`, at scale `k` (its own size is `ICON` pixels to a tile, so `k` is the
/// fraction of a 32 pixel box).
fn centred(ui: &mut Ui, out: &mut Vec<UiQuad>, layer: &Layer, centre: DVec2, k: f64) {
    let ([dx, dy], [w, h]) = layer.icon_box(ICON * k);
    ui.icon(out, std::slice::from_ref(layer), [centre.x - w / 2.0 - dx, centre.y - h / 2.0 - dy], k, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sizes of the measured zooms: a tag's icon (18 tiles) and a stop (32 pixels at zoom 1 and above 0.1).
    #[test]
    fn a_tag_icon_and_a_stop_shrink_with_the_zoom_as_measured() {
        for (zoom, icon, stop) in [(0.25, 144.0, 32.0), (0.125, 72.0, 32.0), (0.0787, 45.3, 25.2), (0.0197, 11.3, 6.3)]
        {
            assert!(
                (icon_width(zoom, TAG_TILES) - icon).abs() < 0.05,
                "icon at {zoom}: {}",
                icon_width(zoom, TAG_TILES)
            );
            assert!((ICON * mark_scale(zoom, 1.0) - stop).abs() < 0.05, "stop at {zoom}");
        }
    }

    #[test]
    fn the_marks_scale_with_the_interface_scale_too() {
        assert_eq!(mark_scale(0.25, 2.0), 2.0, "a stop at zoom 0.25 is 32 pixels at scale 1, 64 at 2");
        assert_eq!(mark_scale(1.0, 1.0), 1.0, "no bigger than its picture");
        assert!((icon_width(0.25, TAG_TILES) * 2.0 - 288.0).abs() < 1e-9, "an icon doubles with the scale");
    }

    #[test]
    fn the_words_start_a_share_of_the_picture_right_of_its_middle() {
        let centre = DVec2::new(100.0, 50.0);
        let tag = words_at(centre, icon_width(0.25, TAG_TILES), TAG_WORDS_SHARE);
        assert_eq!(tag, DVec2::new(136.0, 50.0), "a quarter of the icon's 144 pixels, on the middle's line");
        let stop = words_at(centre, ICON, STOP_WORDS_SHARE);
        assert_eq!(stop, DVec2::new(116.0, 50.0), "half of the stop's 32 pixels");
    }

    #[test]
    fn a_mark_is_culled_only_when_it_cannot_touch_the_window() {
        let window = (100.0, 50.0);
        assert!(touches(window, DVec2::new(-5.0, 10.0), 6.0), "its edge reaches in");
        assert!(!touches(window, DVec2::new(-7.0, 10.0), 6.0), "wholly left of it");
        assert!(!touches(window, DVec2::new(50.0, 60.0), 9.0), "wholly below it");
        assert!(touches(window, DVec2::new(50.0, 25.0), 0.0), "its middle is in it");
    }

    #[test]
    fn the_key_matches_the_view_it_was_made_from_and_nothing_else() {
        let tags = vec![Tag { id: 1, x: 2.0, y: 3.0, text: "Iron".into(), icon: None }];
        let view = View {
            centre: DVec2::new(1.0, 2.0),
            zoom: 0.25,
            window: (800, 600),
            scale: 1.0,
            tags: &tags,
            stops: vec![(4.0, 5.0, "Stop")],
            show_tags: true,
            show_names: true,
        };
        let key = Key::of(&view, 3);
        assert!(key.matches(&view, 3));
        assert!(!key.matches(&view, 4), "a picture arrived");
        let moved = View { centre: DVec2::new(1.5, 2.0), ..clone_view(&view) };
        assert!(!key.matches(&moved, 3), "the centre moved");
        let renamed = View { stops: vec![(4.0, 5.0, "Other")], ..clone_view(&view) };
        assert!(!key.matches(&renamed, 3), "a stop's name changed");
    }

    /// A view with the same fields as `view`, for the tests that change one.
    fn clone_view<'a>(view: &View<'a>) -> View<'a> {
        View {
            centre: view.centre,
            zoom: view.zoom,
            window: view.window,
            scale: view.scale,
            tags: view.tags,
            stops: view.stops.clone(),
            show_tags: view.show_tags,
            show_names: view.show_names,
        }
    }
}
