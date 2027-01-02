//! The map's window: the remote view that covers the whole screen while the map is open, with its title bar, its history
//! and its layer switches. The layout, the hit test, the history and the cutting of quads are pure; the frame is drawn
//! through `ui` with the interface's styles, and is made again only when it has changed (as `minimap` is).

use glam::DVec2;
use unleashed_assets::gui::{GuiDb, Look};
use unleashed_render::{Renderer, UiQuad, UiRegion};

use crate::ui::{Align, ICON, TextAt, Ui};

/// The hole's left, right and bottom margins, and its top (the title bar's height) at interface scale 1 (px).
const SIDE: f64 = 12.0;
const TOP: f64 = 40.0;
/// A title bar button's side and its top, at interface scale 1 (px).
const BUTTON: f64 = 24.0;
const BUTTON_TOP: f64 = 8.0;
/// The layer switches' panel: its width, its inset from its edges and the places' side, at interface scale 1 (px).
const PANEL: f64 = 256.0;
const INSET: f64 = 8.0;
const PLACE: f64 = 40.0;
/// The places of the switches' grid: six to a row, two rows.
const COLUMNS: usize = 6;
const PANEL_HEIGHT: f64 = 2.0 * PLACE + 2.0 * INSET;
/// The title's colour, as the game's heading (255, 230, 192).
const TITLE: [f32; 4] = [1.0, 230.0 / 255.0, 192.0 / 255.0, 1.0];

/// A layer the map can show, in the order of the switches (filled row by row, the last place empty).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Logistic,
    Electric,
    Turrets,
    Pollution,
    Stops,
    Players,
    Tags,
    Robots,
    Signals,
    Recipes,
    Pipes,
}

impl Layer {
    /// In the order of the buttons.
    pub const ALL: [Layer; 11] = [
        Layer::Logistic,
        Layer::Electric,
        Layer::Turrets,
        Layer::Pollution,
        Layer::Stops,
        Layer::Players,
        Layer::Tags,
        Layer::Robots,
        Layer::Signals,
        Layer::Recipes,
        Layer::Pipes,
    ];

    /// Whether we can draw it yet: `Stops` and `Tags`. The others' switches are shown, and do nothing.
    pub fn ready(self) -> bool {
        matches!(self, Layer::Stops | Layer::Tags)
    }
}

/// What the mouse is over on the map's window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Search,
    Reset,
    Back,
    Forward,
    Close,
    Layer(Layer),
    /// The frame: the border, the title bar, and the switches' panel between its places.
    Frame,
}

/// The title bar's buttons, in the order the hit test looks at them.
const TITLE_BUTTONS: [Hit; 5] = [Hit::Search, Hit::Reset, Hit::Back, Hit::Forward, Hit::Close];

/// The button's left edge, in interface pixels from the window's right edge (scale 1). None for a hit that is not a
/// title bar button.
fn title_offset(hit: Hit) -> Option<f64> {
    Some(match hit {
        Hit::Search => 156.0,
        Hit::Reset => 124.0,
        Hit::Back => 92.0,
        Hit::Forward => 68.0,
        Hit::Close => 36.0,
        Hit::Layer(_) | Hit::Frame => return None,
    })
}

/// The words of a button or a switch: its section and key in the game's locale (for its tooltip). None for the frame.
pub fn words(hit: Hit) -> Option<(&'static str, &'static str)> {
    Some(match hit {
        Hit::Search => ("gui", "search-with-focus"),
        Hit::Reset => ("gui-remote-view", "reset"),
        Hit::Back => ("controls", "back"),
        Hit::Forward => ("controls", "forward"),
        Hit::Close => ("gui-mod-settings", "cancel"),
        Hit::Layer(layer) => match layer {
            Layer::Logistic => ("gui-map-view-settings", "show-logistic-network"),
            Layer::Electric => ("gui-map-view-settings", "show-electric-network"),
            Layer::Turrets => ("gui-map-view-settings", "show-turret-range"),
            Layer::Pollution => ("gui-map-generator", "pollution"),
            Layer::Stops => ("gui-map-view-settings", "show-map-stop"),
            Layer::Players => ("gui-map-view-settings", "show-player-names"),
            Layer::Tags => ("gui-map-view-settings", "show-tags"),
            Layer::Robots => ("gui-map-view-settings", "show-worker-robots"),
            Layer::Signals => ("gui-map-view-settings", "show-rail-signal-states"),
            Layer::Recipes => ("gui-map-view-settings", "show-recipe-icons"),
            Layer::Pipes => ("gui-map-view-settings", "show-pipelines"),
        },
        Hit::Frame => return None,
    })
}

/// Where the map's window is, at one window size and interface scale. Rectangles are (x, y, width, height) in window
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    scale: f64,
    window: (f64, f64),
    switches: bool,
}

impl Layout {
    /// The layout in a window of `window` pixels at interface scale `scale`. `switches` says whether the layer
    /// switches' panel shows (while the chart does).
    pub fn new(window: (u32, u32), scale: f64, switches: bool) -> Layout {
        Layout { scale, window: (f64::from(window.0), f64::from(window.1)), switches }
    }

    /// The hole the map is seen through: the window less its frame, 12 in from its sides and bottom and 40 down from
    /// its top.
    pub fn hole(&self) -> [f64; 4] {
        let (s, (w, h)) = (self.scale, self.window);
        [SIDE * s, TOP * s, w - 2.0 * SIDE * s, h - (SIDE + TOP) * s]
    }

    /// The switches' panel, in the hole's top right corner.
    fn panel(&self) -> [f64; 4] {
        let (s, (w, _)) = (self.scale, self.window);
        [w - (SIDE + PANEL) * s, TOP * s, PANEL * s, PANEL_HEIGHT * s]
    }

    /// The rectangle of a button (a title bar button, or a layer's switch while the panel shows). None for the frame,
    /// and for a switch while the panel doesn't show.
    pub fn button(&self, hit: Hit) -> Option<[f64; 4]> {
        let s = self.scale;
        if let Hit::Layer(layer) = hit {
            if !self.switches {
                return None;
            }
            let n = Layer::ALL.iter().position(|&l| l == layer)?;
            let [x, y, _, _] = self.panel();
            let (col, row) = (n % COLUMNS, n / COLUMNS);
            let at = [x + (INSET + PLACE * col as f64) * s, y + (INSET + PLACE * row as f64) * s];
            return Some([at[0], at[1], PLACE * s, PLACE * s]);
        }
        let offset = title_offset(hit)?;
        Some([self.window.0 - offset * s, BUTTON_TOP * s, BUTTON * s, BUTTON * s])
    }

    /// What the point (window pixels) is over: a button, the frame (the border, the title bar, the panel), or nothing
    /// in the hole or outside the window.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit> {
        let inside = |r: [f64; 4]| point.0 >= r[0] && point.0 < r[0] + r[2] && point.1 >= r[1] && point.1 < r[1] + r[3];
        for hit in TITLE_BUTTONS {
            if self.button(hit).is_some_and(inside) {
                return Some(hit);
            }
        }
        if self.switches {
            for layer in Layer::ALL {
                if self.button(Hit::Layer(layer)).is_some_and(inside) {
                    return Some(Hit::Layer(layer));
                }
            }
            if inside(self.panel()) {
                return Some(Hit::Frame);
            }
        }
        if inside(self.hole()) {
            return None;
        }
        inside([0.0, 0.0, self.window.0, self.window.1]).then_some(Hit::Frame)
    }
}

/// A place the map has been at: the centre of the view, and its zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub centre: DVec2,
    pub zoom: f64,
}

/// The places the map has been at, and the one it is at. Opening makes the first place, moving changes the present one,
/// and a push (a reset) makes a new one after it, dropping the places after the present.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    places: Vec<Place>,
    at: usize,
}

impl History {
    /// A history of one place: where the map opened.
    pub fn open(place: Place) -> History {
        History { places: vec![place], at: 0 }
    }

    /// The view moved: the present place is now `place`.
    pub fn moved(&mut self, place: Place) {
        self.places[self.at] = place;
    }

    /// A new place after the present one, which drops the places after it.
    pub fn push(&mut self, place: Place) {
        self.places.truncate(self.at + 1);
        self.places.push(place);
        self.at = self.places.len() - 1;
    }

    /// Goes back to the place before the present one, as it was left. None from the first place: the map closes.
    pub fn back(&mut self) -> Option<Place> {
        self.at = self.at.checked_sub(1)?;
        Some(self.places[self.at])
    }

    /// Goes forward to the place after the present one. None when there is none.
    pub fn forward(&mut self) -> Option<Place> {
        if !self.can_forward() {
            return None;
        }
        self.at += 1;
        Some(self.places[self.at])
    }

    /// Whether there is a place after the present one.
    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.places.len()
    }
}

/// `quads` without the part of each inside `hole` (x, y, width, height). A quad that reaches into the hole becomes the
/// up to four parts round it (above and below it across the whole quad, and left and right of it beside it), each with
/// its own part of the picture. Quads outside the hole stay as they are, and those wholly inside it are gone.
pub fn cut(quads: &[UiQuad], hole: [f32; 4]) -> Vec<UiQuad> {
    let [hx, hy, hw, hh] = hole;
    let (hx1, hy1) = (hx + hw, hy + hh);
    let mut out = Vec::with_capacity(quads.len());
    for quad in quads {
        if quad.size[0] <= 0.0 || quad.size[1] <= 0.0 {
            continue;
        }
        let [x0, y0] = quad.at;
        let (x1, y1) = (x0 + quad.size[0], y0 + quad.size[1]);
        if x1 <= hx || x0 >= hx1 || y1 <= hy || y0 >= hy1 {
            out.push(*quad);
            continue;
        }
        let (top, bottom) = (hy.clamp(y0, y1), hy1.clamp(y0, y1));
        let (left, right) = (hx.clamp(x0, x1), hx1.clamp(x0, x1));
        for rect in [[x0, y0, x1, top], [x0, bottom, x1, y1], [x0, top, left, bottom], [right, top, x1, bottom]] {
            if rect[2] > rect[0] && rect[3] > rect[1] {
                out.push(part(quad, rect));
            }
        }
    }
    out
}

/// The part `[x0, y0, x1, y1]` of a quad, with the picture's part of the quad's own picture.
fn part(quad: &UiQuad, [x0, y0, x1, y1]: [f32; 4]) -> UiQuad {
    let [qx, qy] = quad.at;
    let (w, h) = (quad.size[0], quad.size[1]);
    let [u0, v0] = quad.region.uv_min;
    let [u1, v1] = quad.region.uv_max;
    let along = |t: f32, from: f32, span: f32, lo: f32, hi: f32| lo + (hi - lo) * ((t - from) / span);
    UiQuad {
        at: [x0, y0],
        size: [x1 - x0, y1 - y0],
        region: UiRegion {
            layer: quad.region.layer,
            uv_min: [along(x0, qx, w, u0, u1), along(y0, qy, h, v0, v1)],
            uv_max: [along(x1, qx, w, u0, u1), along(y1, qy, h, v0, v1)],
        },
        tint: quad.tint,
        invert: quad.invert,
        turn: quad.turn,
    }
}

/// What the window shows in one frame: its layout, the mouse's hit, the layers on, and whether Forward has a place.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub layout: Layout,
    pub hit: Option<Hit>,
    pub on: Vec<Layer>,
    pub can_forward: bool,
}

/// What the window was last drawn from: drawing again only when one of these has changed.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    view: View,
    title: String,
    /// The interface's pictures that have arrived (a picture arriving changes the drawing).
    arrivals: u64,
}

/// The map's window as quads of the interface: drawn only when it has changed.
#[derive(Default)]
pub struct MapWindow {
    drawn: Option<Key>,
    quads: Vec<UiQuad>,
}

impl MapWindow {
    /// Draws the window for `shown`, or clears it when `shown` is None (or there are no interface styles). `title` is the
    /// window's title in the game's words. True when the drawing changed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        renderer: &mut Renderer,
        gui: Option<&GuiDb>,
        title: &str,
        shown: Option<View>,
    ) -> bool {
        let (Some(gui), Some(view)) = (gui, shown) else {
            if self.drawn.take().is_none() {
                return false;
            }
            self.quads.clear();
            return true;
        };
        let key = Key { view, title: title.to_string(), arrivals: ui.arrivals };
        if self.drawn.as_ref() == Some(&key) {
            return false;
        }
        self.quads.clear();
        draw(ui, renderer, gui, &key.title, &key.view, &mut self.quads);
        self.drawn = Some(key);
        true
    }

    /// The window's quads as they were last drawn.
    pub fn quads(&self) -> &[UiQuad] {
        &self.quads
    }
}

/// The window's quads: the frame over the whole window with the hole cut out, the hole's edge, the title, the title bar's
/// buttons, then the switches' panel with its places. A hovered button's glow is drawn last.
fn draw(ui: &mut Ui, renderer: &mut Renderer, gui: &GuiDb, title: &str, view: &View, out: &mut Vec<UiQuad>) {
    let layout = &view.layout;
    let s = layout.scale;
    let hole = layout.hole();
    let (w, h) = layout.window;
    let mut frame = Vec::new();
    if let Some(style) = gui.frames.get("frame") {
        ui.look(&mut frame, &style.look, [0.0, 0.0, w, h], s);
    }
    out.extend(cut(&frame, hole.map(|v| v as f32)));
    // The hole's edge is the inner shadow of the deep frame, over the hole.
    if let Some(style) = gui.frames.get("inside_deep_frame") {
        let edge = Look { shadow: style.look.shadow.clone(), ..Look::default() };
        ui.look(out, &edge, hole, s);
    }
    if let Some(font) = gui.fonts.get("heading-1") {
        let at = TextAt { x: SIDE * s, y: 19.0 * s, align: Align::Left, middle: true };
        ui.text(renderer, out, font, (f64::from(font.size) * s) as f32, title, at, TITLE, 0.0);
    }
    draw_title_bar(ui, gui, view, out);
    draw_switches(ui, gui, view, out);
}

/// The title bar's buttons. Search and a Forward with no place after it can't be used: they have the disabled look and
/// a paler picture. A hovered button has the hovered look, and its picture's colours turned round.
fn draw_title_bar(ui: &mut Ui, gui: &GuiDb, view: &View, out: &mut Vec<UiQuad>) {
    let layout = &view.layout;
    let s = layout.scale;
    let Some(style) = gui.buttons.get("frame_action_button") else { return };
    for look in [&style.normal, &style.hovered, &style.disabled] {
        ui.prepare(look);
    }
    for hit in TITLE_BUTTONS {
        let Some(rect) = layout.button(hit) else { continue };
        let ready = match hit {
            Hit::Search => false,
            Hit::Forward => view.can_forward,
            _ => true,
        };
        let hovered = ready && view.hit == Some(hit);
        let look = if !ready {
            &style.disabled
        } else if hovered {
            &style.hovered
        } else {
            &style.normal
        };
        ui.look(out, look, rect, s);
        let picture = match hit {
            Hit::Search => "search_icon",
            Hit::Reset => "reset_white",
            Hit::Back => "backward_arrow",
            Hit::Forward => "forward_arrow",
            _ => "close",
        };
        if let Some(layer) = gui.sprites.get(picture) {
            let centre = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
            picture_at(ui, out, layer, centre, 16.0 * s, if ready { 1.0 } else { 0.5 }, hovered);
        }
    }
}

/// The layer switches: the panel's frame, then each layer's place with its look and picture. A switch that isn't ready
/// has the disabled look and a paler picture; one that is on has the selected look.
fn draw_switches(ui: &mut Ui, gui: &GuiDb, view: &View, out: &mut Vec<UiQuad>) {
    let layout = &view.layout;
    let s = layout.scale;
    if !layout.switches {
        return;
    }
    if let Some(style) = gui.frames.get("quick_bar_slot_window_frame") {
        ui.look(out, &style.look, layout.panel(), s);
    }
    let Some(style) = gui.buttons.get("slot_sized_button") else { return };
    for look in [&style.normal, &style.hovered, &style.selected, &style.disabled] {
        ui.prepare(look);
    }
    let mut glow = None;
    for layer in Layer::ALL {
        let Some(rect) = layout.button(Hit::Layer(layer)) else { continue };
        let ready = layer.ready();
        let hovered = ready && view.hit == Some(Hit::Layer(layer));
        let look = if !ready {
            &style.disabled
        } else if hovered {
            &style.hovered
        } else if view.on.contains(&layer) {
            &style.selected
        } else {
            &style.normal
        };
        ui.slot_look(out, &mut glow, look, rect, s, hovered);
        if let Some(picture) = sprite(gui, layer) {
            let centre = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
            picture_at(ui, out, &picture, centre, 32.0 * s, if ready { 1.0 } else { 0.5 }, false);
        }
    }
    if let Some((look, rect)) = glow {
        ui.glow(out, look, rect, s);
    }
}

/// The utility sprite of a layer's switch. The dump names no picture for pollution: it is the fourth of the
/// `show_logistics_network_in_map_view` sheet, 192 pixels down.
fn sprite(gui: &GuiDb, layer: Layer) -> Option<unleashed_assets::Layer> {
    let (name, y) = match layer {
        Layer::Logistic => ("show_logistics_network_in_map_view", None),
        Layer::Electric => ("show_electric_network_in_map_view", None),
        Layer::Turrets => ("show_turret_range_in_map_view", None),
        Layer::Pollution => ("show_logistics_network_in_map_view", Some(192)),
        Layer::Stops => ("show_train_station_names_in_map_view", None),
        Layer::Players => ("show_player_names_in_map_view", None),
        Layer::Tags => ("show_tags_in_map_view", None),
        Layer::Robots => ("show_worker_robots_in_map_view", None),
        Layer::Signals => ("show_rail_signal_states_in_map_view", None),
        Layer::Recipes => ("show_recipe_icons_in_map_view", None),
        Layer::Pipes => ("show_pipelines_in_map_view", None),
    };
    let mut picture = gui.sprites.get(name)?.clone();
    if let Some(y) = y {
        picture.rect.y = y;
    }
    Some(picture)
}

/// A picture drawn `width` window pixels wide (scale already applied), centred on `centre`, at `alpha`, with its colours
/// turned round when `invert`. Its height follows its own proportions.
fn picture_at(
    ui: &mut Ui,
    out: &mut Vec<UiQuad>,
    layer: &unleashed_assets::Layer,
    centre: [f64; 2],
    width: f64,
    alpha: f32,
    invert: bool,
) {
    let (_, [unit, _]) = layer.icon_box(ICON);
    if unit <= 0.0 {
        return;
    }
    // Scale the icon so that it is `width` wide, then put its drawn box in the middle.
    let k = width / unit;
    let ([dx, dy], [w, h]) = layer.icon_box(ICON * k);
    let at = [centre[0] - w / 2.0 - dx, centre[1] - h / 2.0 - dy];
    let from = out.len();
    ui.icon(out, std::slice::from_ref(layer), at, k, alpha);
    for quad in &mut out[from..] {
        quad.invert = invert;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (u32, u32) = (1856, 1016);

    fn quad(at: [f32; 2], size: [f32; 2], uv: [f32; 4]) -> UiQuad {
        UiQuad {
            at,
            size,
            region: UiRegion { layer: 3, uv_min: [uv[0], uv[1]], uv_max: [uv[2], uv[3]] },
            tint: [1.0; 4],
            invert: false,
            turn: [0.0; 3],
        }
    }

    #[test]
    fn the_hole_is_twelve_in_from_the_sides_and_bottom_and_forty_down() {
        let l = Layout::new(WINDOW, 1.0, true);
        assert_eq!(l.hole(), [12.0, 40.0, 1832.0, 964.0]);
        assert_eq!(Layout::new(WINDOW, 2.0, true).hole(), [24.0, 80.0, 1808.0, 912.0], "doubles at scale 2");
    }

    #[test]
    fn the_title_bar_buttons_are_at_their_measured_places() {
        let l = Layout::new(WINDOW, 1.0, true);
        assert_eq!(l.button(Hit::Search), Some([1700.0, 8.0, 24.0, 24.0]));
        assert_eq!(l.button(Hit::Reset), Some([1732.0, 8.0, 24.0, 24.0]));
        assert_eq!(l.button(Hit::Back), Some([1764.0, 8.0, 24.0, 24.0]));
        assert_eq!(l.button(Hit::Forward), Some([1788.0, 8.0, 24.0, 24.0]));
        assert_eq!(l.button(Hit::Close), Some([1820.0, 8.0, 24.0, 24.0]));
        assert_eq!(l.button(Hit::Frame), None);
        let two = Layout::new(WINDOW, 2.0, true);
        assert_eq!(two.button(Hit::Close), Some([1784.0, 16.0, 48.0, 48.0]), "doubles at scale 2");
    }

    #[test]
    fn the_switches_fill_the_panel_row_by_row_from_its_corner() {
        let l = Layout::new(WINDOW, 1.0, true);
        assert_eq!(l.button(Hit::Layer(Layer::Logistic)), Some([1596.0, 48.0, 40.0, 40.0]), "8 in from the panel");
        assert_eq!(l.button(Hit::Layer(Layer::Pollution)), Some([1716.0, 48.0, 40.0, 40.0]), "the fourth place");
        assert_eq!(l.button(Hit::Layer(Layer::Pipes)), Some([1756.0, 88.0, 40.0, 40.0]), "row 2, the fifth place");
        assert_eq!(
            Layout::new(WINDOW, 1.0, false).button(Hit::Layer(Layer::Logistic)),
            None,
            "no panel without a chart"
        );
    }

    #[test]
    fn the_hit_is_the_frame_the_buttons_and_the_switches_and_nothing_in_the_hole() {
        let l = Layout::new(WINDOW, 1.0, true);
        assert_eq!(l.hit((1830.0, 20.0)), Some(Hit::Close));
        assert_eq!(l.hit((1701.0, 9.0)), Some(Hit::Search));
        assert_eq!(l.hit((1600.0, 50.0)), Some(Hit::Layer(Layer::Logistic)));
        assert_eq!(l.hit((1800.0, 100.0)), Some(Hit::Frame), "the empty last place");
        assert_eq!(l.hit((1590.0, 60.0)), Some(Hit::Frame), "the panel's margin");
        assert_eq!(l.hit((5.0, 5.0)), Some(Hit::Frame), "the title bar");
        assert_eq!(l.hit((5.0, 500.0)), Some(Hit::Frame), "the left border");
        assert_eq!(l.hit((1850.0, 500.0)), Some(Hit::Frame), "the right border");
        assert_eq!(l.hit((500.0, 1012.0)), Some(Hit::Frame), "the bottom border");
        assert_eq!(l.hit((500.0, 500.0)), None, "in the hole");
        assert_eq!(l.hit((1900.0, 10.0)), None, "outside the window");
        assert_eq!(
            Layout::new(WINDOW, 1.0, false).hit((1600.0, 50.0)),
            None,
            "the hole, with no switch without a chart"
        );
    }

    #[test]
    fn the_first_place_is_where_the_map_opened_and_back_from_it_closes_the_map() {
        let first = Place { centre: DVec2::new(1.0, 2.0), zoom: 0.25 };
        let mut h = History::open(first);
        assert!(!h.can_forward());
        assert_eq!(h.back(), None, "from the first place the map closes");
        assert_eq!(h.forward(), None, "and there is no place after it");
    }

    #[test]
    fn moving_changes_the_present_place_and_makes_no_new_one() {
        let mut h = History::open(Place { centre: DVec2::ZERO, zoom: 0.25 });
        let moved = Place { centre: DVec2::new(5.0, 6.0), zoom: 0.125 };
        h.moved(moved);
        assert!(!h.can_forward(), "still one place");
        assert_eq!(h.back(), None);
    }

    #[test]
    fn back_goes_to_the_place_before_as_it_was_left_and_forward_to_the_one_after() {
        let a = Place { centre: DVec2::new(1.0, 0.0), zoom: 0.25 };
        let b = Place { centre: DVec2::new(2.0, 0.0), zoom: 0.25 };
        let mut h = History::open(a);
        h.push(b);
        h.moved(Place { centre: DVec2::new(3.0, 0.0), zoom: 0.5 });
        assert!(!h.can_forward(), "at the last place");
        assert_eq!(h.back(), Some(a));
        assert!(h.can_forward());
        assert_eq!(h.forward(), Some(Place { centre: DVec2::new(3.0, 0.0), zoom: 0.5 }), "as it was left");
        assert_eq!(h.forward(), None, "dark when there is none");
    }

    #[test]
    fn a_reset_after_going_back_drops_the_places_after() {
        let a = Place { centre: DVec2::new(1.0, 0.0), zoom: 0.25 };
        let b = Place { centre: DVec2::new(2.0, 0.0), zoom: 0.25 };
        let c = Place { centre: DVec2::new(9.0, 0.0), zoom: 0.25 };
        let mut h = History::open(a);
        h.push(b);
        assert_eq!(h.back(), Some(a));
        h.push(c);
        assert!(!h.can_forward(), "b was dropped");
        assert_eq!(h.back(), Some(a));
        assert_eq!(h.forward(), Some(c));
    }

    #[test]
    fn cut_keeps_a_quad_outside_the_hole() {
        let q = quad([0.0, 0.0], [10.0, 10.0], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(cut(&[q], [20.0, 20.0, 50.0, 50.0]), vec![q]);
        let beside = quad([70.0, 20.0], [10.0, 10.0], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(cut(&[beside], [20.0, 20.0, 50.0, 50.0]), vec![beside], "touching the hole's edge is outside");
    }

    #[test]
    fn cut_drops_a_quad_wholly_inside_the_hole() {
        let q = quad([25.0, 25.0], [10.0, 10.0], [0.0, 0.0, 1.0, 1.0]);
        assert!(cut(&[q], [20.0, 20.0, 50.0, 50.0]).is_empty());
    }

    #[test]
    fn cut_makes_four_parts_round_a_hole_that_is_in_the_middle_of_a_quad() {
        // A quad of 100 by 100 whose picture runs from 0 to 1 across it; the hole is its middle 50 by 50.
        let q = quad([0.0, 0.0], [100.0, 100.0], [0.0, 0.0, 1.0, 1.0]);
        let parts = cut(&[q], [25.0, 25.0, 50.0, 50.0]);
        assert_eq!(parts.len(), 4);
        // Above and below the hole, across the whole width.
        assert_eq!((parts[0].at, parts[0].size), ([0.0, 0.0], [100.0, 25.0]));
        assert_eq!(parts[0].region.uv_min, [0.0, 0.0]);
        assert_eq!(parts[0].region.uv_max, [1.0, 0.25]);
        assert_eq!((parts[1].at, parts[1].size), ([0.0, 75.0], [100.0, 25.0]));
        assert_eq!(parts[1].region.uv_min, [0.0, 0.75]);
        assert_eq!(parts[1].region.uv_max, [1.0, 1.0]);
        // Left and right of it, beside the hole.
        assert_eq!((parts[2].at, parts[2].size), ([0.0, 25.0], [25.0, 50.0]));
        assert_eq!(parts[2].region.uv_min, [0.0, 0.25]);
        assert_eq!(parts[2].region.uv_max, [0.25, 0.75]);
        assert_eq!((parts[3].at, parts[3].size), ([75.0, 25.0], [25.0, 50.0]));
        assert_eq!(parts[3].region.uv_min, [0.75, 0.25]);
        assert_eq!(parts[3].region.uv_max, [1.0, 0.75]);
    }

    #[test]
    fn cut_keeps_the_part_of_a_quad_that_sticks_out() {
        // A quad that sticks into the hole from the left: its part to the left of the hole is the only one left.
        let q = quad([0.0, 20.0], [40.0, 10.0], [0.0, 0.0, 0.4, 1.0]);
        let parts = cut(&[q], [30.0, 0.0, 50.0, 100.0]);
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].at, parts[0].size), ([0.0, 20.0], [30.0, 10.0]));
        assert!((parts[0].region.uv_max[0] - 0.3).abs() < 1e-6, "three quarters of the picture's width");
    }

    #[test]
    fn only_stops_and_tags_are_ready_to_draw() {
        assert!(Layer::Stops.ready() && Layer::Tags.ready());
        assert!(!Layer::Players.ready() && !Layer::Pollution.ready());
        assert_eq!(Layer::ALL.len(), 11, "the twelfth place is empty");
        assert_eq!(words(Hit::Frame), None);
        assert_eq!(words(Hit::Search), Some(("gui", "search-with-focus")));
    }
}
