//! The death screen: the view darkened, a dark panel in the middle with the title and a Respawn button.
//! It is our own window, not the game's: the words and the fonts are the game's, read from the install
//! at run time (see `unleashed_assets::death`), and the colours are ours.

use std::path::Path;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use anyhow::{Context, Result, anyhow};
use unleashed_assets::{DeathWords, Install, death_fonts, death_words};
use unleashed_render::Overlay;
use unleashed_world::Dead;

/// The panel's size in pixels at scale 1.
const PANEL: (f64, f64) = (420.0, 170.0);
/// The button's size in pixels at scale 1.
const BUTTON: (f64, f64) = (180.0, 44.0);
/// The button's centre, below the panel's centre, at scale 1.
const BUTTON_BELOW: f64 = 32.0;
/// The title's middle, above the panel's centre, at scale 1.
const TITLE_ABOVE: f64 = 36.0;
/// How much of the frame under the panel is darkened.
const DIM: f32 = 0.5;
/// The game's ticks per second: the waiting button counts in seconds.
const TICKS_PER_SECOND: u32 = 60;

const PANEL_FILL: [u8; 3] = [49, 48, 49];
const EDGE_LIGHT: [u8; 3] = [90, 88, 90];
const EDGE_DARK: [u8; 3] = [25, 24, 25];
const BUTTON_FILL: [u8; 3] = [142, 142, 142];
const BUTTON_HOVERED: [u8; 3] = [240, 190, 110];
const BUTTON_PRESSED: [u8; 3] = [200, 140, 60];
const BUTTON_DISABLED: [u8; 3] = [80, 80, 80];
const TEXT_BLACK: [u8; 3] = [0, 0, 0];
const TITLE_COLOUR: [u8; 3] = [255, 230, 192];

const TITLE_PX: f32 = 26.0;
const BUTTON_PX: f32 = 20.0;

/// A rectangle in window pixels: its top left corner and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Whether the point `p` (window pixels) is inside, edges included at the top left only.
    pub fn contains(&self, p: (f64, f64)) -> bool {
        p.0 >= f64::from(self.x)
            && p.0 < f64::from(self.x) + f64::from(self.w)
            && p.1 >= f64::from(self.y)
            && p.1 < f64::from(self.y) + f64::from(self.h)
    }
}

/// The game's two font faces the screen uses: bold for the title, semibold for the button.
pub struct Fonts {
    pub bold: FontVec,
    pub semibold: FontVec,
}

impl Fonts {
    /// Reads the two font files.
    pub fn load(bold: &Path, semibold: &Path) -> Result<Self> {
        let read = |p: &Path| -> Result<FontVec> {
            let bytes = std::fs::read(p).with_context(|| format!("reading {}", p.display()))?;
            FontVec::try_from_vec(bytes).map_err(|e| anyhow!("{}: {e}", p.display()))
        };
        Ok(Self { bold: read(bold)?, semibold: read(semibold)? })
    }
}

/// Where the screen's parts are, in window pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub panel: Rect,
    /// The title's middle, in window pixels.
    pub title_y: i32,
    pub button: Rect,
}

impl Layout {
    /// The layout for a window of `viewport` pixels at `scale` (its scale factor). The panel is centred in
    /// the window; a window smaller than the panel clips it.
    pub fn new(viewport: (u32, u32), scale: f64) -> Self {
        let (cx, cy) = (f64::from(viewport.0) / 2.0, f64::from(viewport.1) / 2.0);
        let rect = |cx: f64, cy: f64, (w, h): (f64, f64)| Rect {
            x: (cx - w * scale / 2.0).round() as i32,
            y: (cy - h * scale / 2.0).round() as i32,
            w: (w * scale).round() as u32,
            h: (h * scale).round() as u32,
        };
        Self {
            panel: rect(cx, cy, PANEL),
            title_y: (cy - TITLE_ABOVE * scale).round() as i32,
            button: rect(cx, cy + BUTTON_BELOW * scale, BUTTON),
        }
    }
}

/// The button's and the title's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Normal,
    Hovered,
    /// The left button is down on it.
    Pressed,
    /// The character waits for its own respawn: the button is off and counts the seconds left.
    Waiting(u32),
}

/// The seconds left of `ticks` (rounded up).
pub fn seconds_left(ticks: u32) -> u32 {
    ticks.div_ceil(TICKS_PER_SECOND)
}

/// The state for a frame: waiting while the character has ticks to wait, else by the cursor (`cursor`, in
/// window pixels) and whether the left button went down on the button (`armed`).
pub fn state_at(layout: &Layout, cursor: (f64, f64), armed: bool, left: u32) -> State {
    if left > 0 {
        return State::Waiting(seconds_left(left));
    }
    if !layout.button.contains(cursor) {
        State::Normal
    } else if armed {
        State::Pressed
    } else {
        State::Hovered
    }
}

/// The button's label: the game's Respawn word, with the seconds while waiting.
pub fn label(words: &DeathWords, state: State) -> String {
    match state {
        State::Waiting(seconds) => format!("{} ({seconds})", words.respawn),
        _ => words.respawn.clone(),
    }
}

/// What the overlay should do for a frame.
pub enum Change {
    /// Nothing new: the overlay stays as it is.
    Keep,
    /// The picture to lay over the frame from now on.
    Set(Overlay),
    /// The character is no longer dead: no overlay.
    Clear,
}

/// The death screen's state between frames: the words, the fonts, what was last shown and whether the
/// left button went down on the button.
pub struct DeathScreen {
    words: DeathWords,
    fonts: Option<Fonts>,
    /// The layout and state of the picture last made, while the screen is up.
    shown: Option<(Layout, State)>,
    /// The left button went down on the Respawn button (and is still down).
    armed: bool,
}

impl DeathScreen {
    /// A screen with these words and fonts (no fonts: no text is drawn, the button works all the same).
    pub fn new(words: DeathWords, fonts: Option<Fonts>) -> Self {
        Self { words, fonts, shown: None, armed: false }
    }

    /// The overlay for a frame of a window `viewport` pixels big at `scale`, with the cursor at `cursor` and
    /// the character's `dead` state (None while it is alive).
    pub fn frame(&mut self, viewport: (u32, u32), scale: f64, cursor: (f64, f64), dead: Option<Dead>) -> Change {
        let Some(dead) = dead else {
            self.armed = false;
            return if self.shown.take().is_some() { Change::Clear } else { Change::Keep };
        };
        let layout = Layout::new(viewport, scale);
        let state = state_at(&layout, cursor, self.armed, dead.left);
        if self.shown == Some((layout, state)) {
            return Change::Keep;
        }
        self.shown = Some((layout, state));
        Change::Set(picture(&layout, &self.words, self.fonts.as_ref(), scale, state))
    }

    /// The left button went down (`pressed`) or up at `cursor`, while the character is dead. Returns true when
    /// Respawn is asked: the button let go on the Respawn button, after a press on it, and not while waiting.
    /// Letting go anywhere disarms it.
    pub fn button(
        &mut self,
        pressed: bool,
        viewport: (u32, u32),
        scale: f64,
        cursor: (f64, f64),
        dead: Option<Dead>,
    ) -> bool {
        let Some(dead) = dead else {
            self.armed = false;
            return false;
        };
        let over = dead.left == 0 && Layout::new(viewport, scale).button.contains(cursor);
        if pressed {
            self.armed = over;
            return false;
        }
        std::mem::take(&mut self.armed) && over
    }
}

/// The overlay's picture for a layout and state: the panel alone, at its corner, darkening the frame by
/// `DIM` under it. Without fonts no text is drawn.
pub fn picture(layout: &Layout, words: &DeathWords, fonts: Option<&Fonts>, scale: f64, state: State) -> Overlay {
    let panel = layout.panel;
    let (w, h) = (panel.w as i32, panel.h as i32);
    let mut canvas = Canvas::new(panel.w, panel.h, PANEL_FILL);
    // A one pixel edge: lighter at the top and left, darker at the bottom and right.
    canvas.fill(0, 0, w, 1, EDGE_LIGHT);
    canvas.fill(0, 0, 1, h, EDGE_LIGHT);
    canvas.fill(0, h - 1, w, h, EDGE_DARK);
    canvas.fill(w - 1, 0, w, h, EDGE_DARK);

    let button = layout.button;
    let (bx, by) = (button.x - panel.x, button.y - panel.y);
    let fill = match state {
        State::Normal => BUTTON_FILL,
        State::Hovered => BUTTON_HOVERED,
        State::Pressed => BUTTON_PRESSED,
        State::Waiting(_) => BUTTON_DISABLED,
    };
    canvas.fill(bx, by, bx + button.w as i32, by + button.h as i32, fill);

    if let Some(fonts) = fonts {
        let scale = scale as f32;
        draw_text(
            &mut canvas,
            &fonts.bold,
            TITLE_PX * scale,
            &words.title,
            (f64::from(w) / 2.0, f64::from(layout.title_y - panel.y)),
            TITLE_COLOUR,
        );
        let centre = (f64::from(bx) + f64::from(button.w) / 2.0, f64::from(by) + f64::from(button.h) / 2.0);
        draw_text(&mut canvas, &fonts.semibold, BUTTON_PX * scale, &label(words, state), centre, TEXT_BLACK);
    }
    Overlay { dim: DIM, size: (panel.w, panel.h), at: (panel.x, panel.y), rgba: canvas.px }
}

/// An opaque picture being drawn: straight-alpha RGBA8, with the panel's pixels.
struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32, colour: [u8; 3]) -> Self {
        let px = (0..w as usize * h as usize).flat_map(|_| [colour[0], colour[1], colour[2], 255]).collect();
        Self { w: w as i32, h: h as i32, px }
    }

    /// Fills the pixels from `(x0, y0)` up to `(x1, y1)` (not included), clipped to the picture.
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: [u8; 3]) {
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                self.blend(x, y, colour, 1.0);
            }
        }
    }

    /// Blends `colour` over the pixel at `(x, y)` by `cover` (0 to 1), in straight sRGB values.
    fn blend(&mut self, x: i32, y: i32, colour: [u8; 3], cover: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let at = (y * self.w + x) as usize * 4;
        for (dst, src) in self.px[at..at + 3].iter_mut().zip(colour) {
            *dst = (f32::from(*dst) * (1.0 - cover) + f32::from(src) * cover).round() as u8;
        }
    }
}

/// Draws `text` centred on `centre` (picture pixels), in `font` at `size` pixels, in `colour`, by coverage.
fn draw_text(canvas: &mut Canvas, font: &FontVec, size: f32, text: &str, centre: (f64, f64), colour: [u8; 3]) {
    let scaled = font.as_scaled(PxScale::from(size));
    // The glyphs in a row from the origin, with their kerning and advances.
    let mut glyphs = Vec::new();
    let mut caret = 0.0_f32;
    let mut last = None;
    for ch in text.chars() {
        let mut glyph = scaled.scaled_glyph(ch);
        if let Some(prev) = last {
            caret += scaled.kern(prev, glyph.id);
        }
        glyph.position = point(caret, 0.0);
        caret += scaled.h_advance(glyph.id);
        last = Some(glyph.id);
        glyphs.push(glyph);
    }
    // The middle of the line (ascent to descent) on the centre.
    let baseline = centre.1 as f32 + (scaled.ascent() + scaled.descent()) / 2.0;
    let left = centre.0 as f32 - caret / 2.0;
    for mut glyph in glyphs {
        glyph.position = point(left + glyph.position.x, baseline);
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let (x0, y0) = (bounds.min.x as i32, bounds.min.y as i32);
            outlined.draw(|x, y, cover| canvas.blend(x0 + x as i32, y0 + y as i32, colour, cover));
        }
    }
}

/// The death screen for a run: the install's words and fonts when they can be read (a warning when they
/// can't: the English words, no text), or the English words with no fonts.
pub fn load(install: Option<&Install>) -> DeathScreen {
    let Some(install) = install else { return DeathScreen::new(DeathWords::default(), None) };
    let words = death_words(install).unwrap_or_else(|e| {
        log::warn!("death screen: {e:#}; using the English words");
        DeathWords::default()
    });
    let fonts = death_fonts(install)
        .and_then(|(bold, semibold)| Fonts::load(&bold, &semibold))
        .map_err(|e| log::warn!("death screen: no fonts, no text on it: {e:#}"))
        .ok();
    DeathScreen::new(words, fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: fn() -> DeathWords =
        || DeathWords { title: "You have been defeated".into(), respawn: "Respawn".into() };

    fn dead(left: u32) -> Option<Dead> {
        Some(Dead { left, tick: 0 })
    }

    #[test]
    fn the_panel_is_centred_and_the_button_sits_below_its_centre() {
        let l = Layout::new((1000, 800), 1.0);
        assert_eq!(l.panel, Rect { x: 290, y: 315, w: 420, h: 170 });
        assert_eq!(l.button, Rect { x: 410, y: 410, w: 180, h: 44 }, "centre 500 x 432");
        assert_eq!(l.title_y, 364, "36 above the centre");
    }

    #[test]
    fn the_layout_scales_with_the_window() {
        let l = Layout::new((2000, 1600), 2.0);
        assert_eq!(l.panel, Rect { x: 580, y: 630, w: 840, h: 340 });
        assert_eq!(l.button, Rect { x: 820, y: 820, w: 360, h: 88 });
        assert_eq!(l.title_y, 728);
    }

    #[test]
    fn a_small_window_clips_the_panel_and_keeps_its_layout() {
        let l = Layout::new((200, 100), 1.0);
        assert_eq!(l.panel.x, -110, "centred, the panel reaches past both sides");
        assert_eq!(l.panel.w, 420);
        assert_eq!(l.button.y, 60, "centre 50 + 32, less half the height");
    }

    #[test]
    fn the_seconds_round_up() {
        assert_eq!(seconds_left(600), 10);
        assert_eq!(seconds_left(601), 11);
        assert_eq!(seconds_left(1), 1);
    }

    #[test]
    fn the_state_follows_the_cursor_and_the_wait() {
        let l = Layout::new((1000, 800), 1.0);
        let inside = (500.0, 430.0);
        assert_eq!(state_at(&l, (0.0, 0.0), false, 0), State::Normal);
        assert_eq!(state_at(&l, inside, false, 0), State::Hovered);
        assert_eq!(state_at(&l, inside, true, 0), State::Pressed);
        assert_eq!(state_at(&l, inside, true, 130), State::Waiting(3), "waiting wins over the cursor");
    }

    #[test]
    fn the_label_counts_while_waiting() {
        let w = WORDS();
        assert_eq!(label(&w, State::Normal), "Respawn");
        assert_eq!(label(&w, State::Waiting(7)), "Respawn (7)");
    }

    #[test]
    fn respawn_is_asked_by_a_press_and_a_let_go_on_the_button() {
        let (view, scale, inside) = ((1000, 800), 1.0, (500.0, 430.0));
        let mut s = DeathScreen::new(WORDS(), None);
        assert!(!s.button(true, view, scale, inside, dead(0)), "a press asks nothing");
        assert!(s.button(false, view, scale, inside, dead(0)), "let go on it asks");
        assert!(!s.button(false, view, scale, inside, dead(0)), "and it is disarmed after");
    }

    #[test]
    fn a_press_let_go_elsewhere_disarms_and_waiting_asks_nothing() {
        let (view, scale, inside) = ((1000, 800), 1.0, (500.0, 430.0));
        let mut s = DeathScreen::new(WORDS(), None);
        s.button(true, view, scale, inside, dead(0));
        assert!(!s.button(false, view, scale, (10.0, 10.0), dead(0)), "let go elsewhere");
        s.button(true, view, scale, (10.0, 10.0), dead(0));
        assert!(!s.button(false, view, scale, inside, dead(0)), "a press elsewhere isn't armed on the button");
        s.button(true, view, scale, inside, dead(9));
        assert!(!s.button(false, view, scale, inside, dead(9)), "not while waiting");
    }

    #[test]
    fn the_picture_is_made_again_only_when_it_changes() {
        let (view, scale) = ((1000, 800), 1.0);
        let mut s = DeathScreen::new(WORDS(), None);
        assert!(matches!(s.frame(view, scale, (0.0, 0.0), dead(0)), Change::Set(_)));
        assert!(matches!(s.frame(view, scale, (0.0, 0.0), dead(0)), Change::Keep));
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), dead(0)), Change::Set(_)), "the cursor hovers");
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), dead(0)), Change::Keep));
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), dead(60)), Change::Set(_)), "the wait counts");
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), dead(60)), Change::Keep));
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), None), Change::Clear), "alive: cleared once");
        assert!(matches!(s.frame(view, scale, (500.0, 430.0), None), Change::Keep));
    }

    #[test]
    fn the_picture_is_the_panel_dimmed_with_its_edges_and_button() {
        let (view, scale) = ((1000, 800), 1.0);
        let layout = Layout::new(view, scale);
        let o = picture(&layout, &WORDS(), None, scale, State::Normal);
        assert_eq!((o.size, o.at, o.dim), ((420, 170), (290, 315), 0.5));
        let px = |x: usize, y: usize| {
            let at = (y * 420 + x) * 4;
            [o.rgba[at], o.rgba[at + 1], o.rgba[at + 2], o.rgba[at + 3]]
        };
        assert_eq!(px(0, 0), [90, 88, 90, 255], "the top left edge is lighter");
        assert_eq!(px(419, 169), [25, 24, 25, 255], "the bottom right edge is darker");
        assert_eq!(px(200, 60), PANEL_FILL_OPAQUE, "above the button");
        // The button at (120, 95) in the panel, 180 by 44.
        assert_eq!(px(120, 95), [142, 142, 142, 255]);
        assert_eq!(px(119, 95), PANEL_FILL_OPAQUE, "just left of the button");
        assert_eq!(px(299, 138), [142, 142, 142, 255]);
        assert_eq!(px(300, 138), PANEL_FILL_OPAQUE, "just right of the button");
    }

    const PANEL_FILL_OPAQUE: [u8; 4] = [49, 48, 49, 255];

    #[test]
    fn the_button_colour_follows_the_state() {
        let layout = Layout::new((1000, 800), 1.0);
        let colour = |state| {
            let o = picture(&layout, &WORDS(), None, 1.0, state);
            let at = (100 * 420 + 170) * 4;
            [o.rgba[at], o.rgba[at + 1], o.rgba[at + 2]]
        };
        assert_eq!(colour(State::Normal), [142, 142, 142]);
        assert_eq!(colour(State::Hovered), [240, 190, 110]);
        assert_eq!(colour(State::Pressed), [200, 140, 60]);
        assert_eq!(colour(State::Waiting(5)), [80, 80, 80]);
    }

    #[test]
    fn a_blend_is_by_coverage_in_straight_values() {
        let mut c = Canvas::new(2, 1, [0, 0, 0]);
        c.blend(0, 0, [255, 255, 255], 0.5);
        c.blend(1, 0, [255, 255, 255], 1.0);
        c.blend(2, 0, [255, 255, 255], 1.0);
        assert_eq!(c.px, [128, 128, 128, 255, 255, 255, 255, 255]);
    }
}
