//! The interface's drawing helper. Its pictures (the pieces of the gui styles, the items' icons) come from the
//! install through the sprite loader, off the frame's thread; each is added to the renderer's interface atlas
//! when it arrives, and until then the part that needs it isn't drawn. Calls turn into quads: a look over a
//! rectangle (its shadow, base and glow, each stretched in nine parts), an icon, and a line of text (each glyph
//! its own picture, with a dark outline when the font has a border). Positions are whole pixels.

use std::collections::HashMap;
use std::sync::Arc;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use anyhow::anyhow;
use unleashed_assets::gui::{FontStyle, GuiDb, Look, Piece, font_file};
use unleashed_assets::{Install, Layer, SpriteLoader, SpriteRect};
use unleashed_render::{Renderer, UiQuad, UiRegion};

/// An item's icon box at interface scale 1 (px).
pub const ICON: f64 = 32.0;

/// How faint an item is drawn when the character has none of it (measured).
pub const FAINT: f32 = 0.45;

/// An item's icon in a slot: its top left this many interface pixels in from the slot's.
pub const SLOT_INSET: f64 = 4.0;

/// The text colours the interface uses.
pub const WHITE: [f32; 4] = [1.0; 4];
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// How a line of text is placed on its `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// `x` is the line's left edge.
    Left,
    /// `x` is the line's middle.
    Centre,
    /// `x` is the line's right edge.
    Right,
}

/// Where a line of text goes: `x` by `align`, and `y` as its baseline, or as the middle of its ascent and
/// descent when `middle` (as the death screen centres its words).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextAt {
    pub x: f64,
    pub y: f64,
    pub align: Align,
    pub middle: bool,
}

/// A picture's state in the interface atlas.
#[derive(Clone, Copy, Debug)]
enum Picture {
    /// Asked for from the loader, not back yet.
    Requested,
    /// In the atlas.
    Ready(UiRegion),
    /// Could not be loaded or added; never drawn.
    Failed,
}

/// A glyph's picture: its region, and where its top left sits from the pen's position and baseline.
#[derive(Clone, Copy, Debug)]
struct Glyph {
    region: UiRegion,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

/// The interface's pictures and fonts, with the loader that reads them.
pub struct Ui {
    install: Arc<Install>,
    loader: SpriteLoader,
    pictures: HashMap<SpriteRect, Picture>,
    /// How many pictures have arrived: a drawing made without them is to be made again when this moves.
    pub arrivals: u64,
    /// The font files by their `from` name (None when one can't be read: its text isn't drawn).
    fonts: HashMap<String, Option<FontVec>>,
    /// The glyph pictures by font, size in pixels and character.
    glyphs: HashMap<(String, u32, char), Option<Glyph>>,
    /// The white picture for plain fills, added to the atlas on first use (None inside: the atlas has no room).
    white: Option<Option<UiRegion>>,
}

impl Ui {
    /// A helper that reads its pictures from `install` with the same loader threads as the sprites.
    pub fn new(install: Arc<Install>) -> Self {
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
        Self {
            loader: SpriteLoader::new(install.clone(), workers),
            install,
            pictures: HashMap::new(),
            arrivals: 0,
            fonts: HashMap::new(),
            glyphs: HashMap::new(),
            white: None,
        }
    }

    /// The white 1 by 1 picture, added to the atlas the first time it is asked for. A fill is a quad of it in a tint
    /// (see [`Ui::fill`]). None when the atlas has no room.
    pub fn white(&mut self, renderer: &mut Renderer) -> Option<UiRegion> {
        *self.white.get_or_insert_with(|| renderer.add_ui_picture(1, 1, &[255, 255, 255, 255]))
    }

    /// A quad of `rect` (window pixels) in `tint` over the white picture `white` (see [`Ui::white`]).
    pub fn fill(out: &mut Vec<UiQuad>, rect: [f64; 4], white: UiRegion, tint: [f32; 4]) {
        out.push(quad(rect, white, tint));
    }

    /// Adds the pictures that arrived since the last call to the atlas. Call once a frame.
    pub fn update(&mut self, renderer: &mut Renderer) {
        for loaded in self.loader.poll() {
            let picture = match loaded.pixels {
                Ok(px) => match renderer.add_ui_picture(px.w, px.h, &px.rgba) {
                    Some(region) => Picture::Ready(region),
                    None => {
                        log::warn!("interface: {} doesn't fit the atlas", loaded.rect.file);
                        Picture::Failed
                    }
                },
                Err(e) => {
                    log::warn!("interface picture not loaded: {e:#}");
                    Picture::Failed
                }
            };
            self.pictures.insert(loaded.rect, picture);
            self.arrivals += 1;
        }
    }

    /// Sends the requests made since the last call to the loader threads.
    pub fn flush(&mut self) {
        self.loader.flush();
    }

    /// The atlas region of `rect`, asking the loader for it the first time. None until it has arrived.
    fn region(&mut self, rect: &SpriteRect) -> Option<UiRegion> {
        match self.pictures.get(rect) {
            Some(Picture::Ready(region)) => Some(*region),
            Some(_) => None,
            None => {
                self.pictures.insert(rect.clone(), Picture::Requested);
                self.loader.request(rect.clone());
                None
            }
        }
    }

    /// Loads the font file `from` once. False when it can't be read.
    fn load_font(&mut self, from: &str) -> bool {
        if !self.fonts.contains_key(from) {
            let loaded = font_file(&self.install, from)
                .and_then(|path| std::fs::read(&path).map_err(|e| anyhow!("{}: {e}", path.display())))
                .and_then(|bytes| FontVec::try_from_vec(bytes).map_err(|e| anyhow!("{from}: {e}")));
            let font = match loaded {
                Ok(font) => Some(font),
                Err(e) => {
                    log::warn!("interface font not loaded, no text in it: {e:#}");
                    None
                }
            };
            self.fonts.insert(from.to_string(), font);
        }
        self.fonts.get(from).is_some_and(Option::is_some)
    }

    /// A look over the rectangle `at` (window pixels: x, y, width, height) at interface scale `scale`: its
    /// shadow, then its base. Its glow is [`Ui::glow`], drawn after the neighbours it falls on.
    pub fn look(&mut self, out: &mut Vec<UiQuad>, look: &Look, at: [f64; 4], scale: f64) {
        for piece in [&look.shadow, &look.base].into_iter().flatten() {
            self.piece(out, piece, at, scale);
        }
    }

    /// A slot's look over `at`. A hovered slot's glow is kept in `glow` to be drawn last (see [`Ui::glow`]), since it
    /// falls on its neighbours.
    pub fn slot_look<'a>(
        &mut self,
        out: &mut Vec<UiQuad>,
        glow: &mut Option<(&'a Look, [f64; 4])>,
        look: &'a Look,
        at: [f64; 4],
        scale: f64,
        hovered: bool,
    ) {
        self.look(out, look, at, scale);
        if hovered {
            *glow = Some((look, at));
        }
    }

    /// An item in a slot at `at` (window pixels) at interface scale `scale`: its icon `layers` in the slot's 32 pixel
    /// box, [`SLOT_INSET`] in from the top left, faint when `count` is 0 (the character has none of it), and the
    /// count when there is one.
    #[allow(clippy::too_many_arguments)]
    pub fn item_in_slot(
        &mut self,
        renderer: &mut Renderer,
        out: &mut Vec<UiQuad>,
        gui: &GuiDb,
        layers: &[Layer],
        at: [f64; 4],
        scale: f64,
        count: u32,
    ) {
        let icon_at = [at[0] + SLOT_INSET * scale, at[1] + SLOT_INSET * scale];
        let alpha = if count == 0 { FAINT } else { 1.0 };
        self.icon(out, layers, icon_at, scale, alpha);
        if count > 0 {
            count_text(self, renderer, gui, out, icon_at, scale, count);
        }
    }

    /// The glow of a look over the rectangle `at`, if it has one.
    pub fn glow(&mut self, out: &mut Vec<UiQuad>, look: &Look, at: [f64; 4], scale: f64) {
        if let Some(piece) = &look.glow {
            self.piece(out, piece, at, scale);
        }
    }

    /// Asks for a look's pictures before it is first drawn, so that it shows at once when it is.
    pub fn prepare(&mut self, look: &Look) {
        let (mut unused, at) = (Vec::new(), [0.0, 0.0, 100.0, 100.0]);
        self.look(&mut unused, look, at, 1.0);
        self.glow(&mut unused, look, at, 1.0);
    }

    /// One piece over `at`: each part that has its picture is a quad. An outer piece is drawn round the rectangle
    /// `at` moved by its shifts: its corners and sides lie outside that, and its middle is not drawn.
    fn piece(&mut self, out: &mut Vec<UiQuad>, piece: &Piece, at: [f64; 4], scale: f64) {
        let parts = if piece.outer {
            outer_parts(piece, at, scale)
        } else {
            nine_parts(piece, at, f64::from(piece.scale) * scale, false)
        };
        for (src, rect) in parts {
            let sprite = SpriteRect { file: piece.file.clone(), x: src[0], y: src[1], w: src[2], h: src[3] };
            if let Some(region) = self.region(&sprite) {
                out.push(quad(rect, region, piece.tint));
            }
        }
    }

    /// An item's icon: its layers over the 32 pixel box at `at` (window pixels) at interface scale `scale`, in
    /// `alpha`. A layer is its picture at its own scale, moved by its shift in 32 pixel steps.
    pub fn icon(&mut self, out: &mut Vec<UiQuad>, layers: &[Layer], at: [f64; 2], scale: f64, alpha: f32) {
        for layer in layers {
            let Some(region) = self.region(&layer.rect) else { continue };
            let x = at[0] + f64::from(layer.shift[0]) * ICON * scale;
            let y = at[1] + f64::from(layer.shift[1]) * ICON * scale;
            let size = f64::from(layer.rect.w) * f64::from(layer.scale) * scale;
            let mut tint = layer.tint;
            tint[3] *= alpha;
            out.push(quad([x, y, size, size], region, tint));
        }
    }

    /// One line of `text` in `font` with the em size `em` (pixels, the font's `size` times the scale), placed by
    /// `at`, in `colour`. With `outline` pixels above 0 a dark outline of that width goes round it. Nothing when
    /// the font can't be read.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        renderer: &mut Renderer,
        out: &mut Vec<UiQuad>,
        font: &FontStyle,
        em: f32,
        text: &str,
        at: TextAt,
        colour: [f32; 4],
        outline: f32,
    ) {
        if !self.load_font(&font.from) {
            return;
        }
        let size = {
            let Some(Some(face)) = self.fonts.get(&font.from) else { return };
            let upem = face.units_per_em().filter(|u| *u > 0.0).unwrap_or(1.0);
            text_px(em, face.ascent_unscaled(), face.descent_unscaled(), upem).round().max(1.0)
        };
        // The pen's place of each character along the line, the line's width, and half of ascent plus descent.
        let (pens, width, half) = {
            let Some(Some(face)) = self.fonts.get(&font.from) else { return };
            let scaled = face.as_scaled(PxScale::from(size));
            let mut pens = Vec::new();
            let mut x = 0.0_f32;
            let mut last = None;
            for ch in text.chars() {
                let id = face.glyph_id(ch);
                if let Some(prev) = last {
                    x += scaled.kern(prev, id);
                }
                pens.push((ch, x));
                x += scaled.h_advance(id);
                last = Some(id);
            }
            (pens, x, (scaled.ascent() + scaled.descent()) / 2.0)
        };
        let (ax, ay) = (at.x as f32, at.y as f32);
        let left = match at.align {
            Align::Left => ax,
            Align::Centre => ax - width / 2.0,
            Align::Right => ax - width,
        };
        let baseline = if at.middle { ay + half } else { ay };
        for (ch, pen) in pens {
            let Some(glyph) = self.glyph(renderer, &font.from, size as u32, ch) else { continue };
            let (x, y) = (left + pen, baseline);
            if outline > 0.0 {
                for (dx, dy) in OUTLINE {
                    let at = [
                        f64::from(x + glyph.left + dx * outline),
                        f64::from(y + glyph.top + dy * outline),
                        f64::from(glyph.w),
                        f64::from(glyph.h),
                    ];
                    out.push(quad(at, glyph.region, BLACK));
                }
            }
            let at = [f64::from(x + glyph.left), f64::from(y + glyph.top), f64::from(glyph.w), f64::from(glyph.h)];
            out.push(quad(at, glyph.region, colour));
        }
    }

    /// The glyph's picture for `ch` at `px` pixels, rasterised and added to the atlas once. None for a glyph with
    /// no outline (a space) or a font that can't give it.
    fn glyph(&mut self, renderer: &mut Renderer, from: &str, px: u32, ch: char) -> Option<Glyph> {
        let key = (from.to_string(), px, ch);
        if let Some(glyph) = self.glyphs.get(&key) {
            return *glyph;
        }
        let raster = self.fonts.get(from).and_then(Option::as_ref).and_then(|face| raster_glyph(face, px as f32, ch));
        let glyph = raster.and_then(|(rgba, left, top, w, h)| {
            renderer.add_ui_picture(w, h, &rgba).map(|region| Glyph { region, left, top, w: w as f32, h: h as f32 })
        });
        self.glyphs.insert(key, glyph);
        glyph
    }
}

/// A count as the game shows it on a slot, cut off and never rounded (measured): the number below 1000; from 1000
/// to 9999 one decimal and `k` (1049 is "1.0k", 1999 "1.9k"); from 10000 whole thousands (12345 is "12k"). A
/// million and more isn't measured: whole thousands too.
pub fn short_count(n: u32) -> String {
    if n < 1000 {
        n.to_string()
    } else if n < 10_000 {
        format!("{}.{}k", n / 1000, (n % 1000) / 100)
    } else {
        format!("{}k", n / 1000)
    }
}

/// An item's count at the bottom right of its icon at `icon_at` (the 32 pixel box at interface scale `s`): its
/// right edge at the icon's, its baseline 2 pixels above the icon's bottom (measured).
pub fn count_text(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<unleashed_render::UiQuad>,
    icon_at: [f64; 2],
    s: f64,
    count: u32,
) {
    let Some(font) = gui.fonts.get("count-font") else { return };
    let at = TextAt { x: icon_at[0] + ICON * s, y: icon_at[1] + (ICON - 2.0) * s, align: Align::Right, middle: false };
    let outline = if font.border { s as f32 } else { 0.0 };
    ui.text(renderer, out, font, font.size * s as f32, &short_count(count), at, WHITE, outline);
}

/// The eight neighbours, in steps of the outline's width: where a text's dark outline is drawn.
const OUTLINE: [(f32, f32); 8] =
    [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)];

/// A character's coverage as white pixels with its alpha, and the place of its top left from the pen and baseline:
/// (pixels, left, top, width, height). None when the character has no outline.
fn raster_glyph(face: &FontVec, px: f32, ch: char) -> Option<(Vec<u8>, f32, f32, u32, u32)> {
    let scaled = face.as_scaled(PxScale::from(px));
    let outlined = face.outline_glyph(scaled.scaled_glyph(ch))?;
    let bounds = outlined.px_bounds();
    let (x0, y0) = (bounds.min.x.floor(), bounds.min.y.floor());
    let w = (bounds.max.x.ceil() - x0).max(1.0) as u32;
    let h = (bounds.max.y.ceil() - y0).max(1.0) as u32;
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    outlined.draw(|x, y, cover| {
        if x < w && y < h {
            let i = (y as usize * w as usize + x as usize) * 4;
            rgba[i..i + 3].copy_from_slice(&[255, 255, 255]);
            rgba[i + 3] = (cover * 255.0).round() as u8;
        }
    });
    Some((rgba, x0, y0, w, h))
}

/// A rectangle grown or shrunk by a piece's outer shifts (top, right, bottom and left, in pixels at
/// interface scale 1; a plus is down or right). Measured: a slot's glow, shifted by 4, starts right at the slot's
/// visible edge, 2 pixels further in than sheet pixels at the picture's scale of 0.5 would put it.
fn outer(at: [f64; 4], shift: [f32; 4], scale: f64) -> [f64; 4] {
    let [top, right, bottom, left] = shift.map(|s| f64::from(s) * scale);
    [at[0] + left, at[1] + top, at[2] + right - left, at[3] + bottom - top]
}

/// The window quad for a rectangle `rect` (x, y, width, height) in whole pixels.
fn quad(rect: [f64; 4], region: UiRegion, tint: [f32; 4]) -> UiQuad {
    let (x0, y0) = (rect[0].round(), rect[1].round());
    let (x1, y1) = ((rect[0] + rect[2]).round(), (rect[1] + rect[3]).round());
    UiQuad { at: [x0 as f32, y0 as f32], size: [(x1 - x0) as f32, (y1 - y0) as f32], region, tint }
}

/// The three parts of an axis: the start, the middle, the end, each as (sheet start, sheet length) in pixels.
/// `edge` is the length of each end (0 for a centre only), `total` the whole length of the sheet's piece from
/// `start`, and `middle` the sheet's own middle (`center`) when it gives one.
fn split(start: u32, edge: u32, total: u32, middle: Option<(u32, u32)>) -> [(u32, u32); 3] {
    let middle = middle.unwrap_or((start + edge, total.saturating_sub(2 * edge)));
    [(start, edge), middle, (start + total.saturating_sub(edge), edge)]
}

/// The parts of an outer piece over `at` at window scale `scale`: its corners and sides, drawn outside the
/// rectangle `at` moved by its shifts on each side. Its middle is drawn only when the piece has its own `center`
/// (the game's panels do): that centre fills the moved rectangle.
fn outer_parts(p: &Piece, at: [f64; 4], scale: f64) -> Vec<([u32; 4], [f64; 4])> {
    let k = f64::from(p.scale) * scale;
    let inner = outer(at, p.shift, scale);
    let edge = f64::from(p.corner) * k;
    let frame = [inner[0] - edge, inner[1] - edge, inner[2] + 2.0 * edge, inner[3] + 2.0 * edge];
    let mut parts = nine_parts(p, frame, k, true);
    if let Some([x, y, w, h]) = p.centre
        && inner[2] > 0.0
        && inner[3] > 0.0
    {
        parts.push(([x, y, w, h], inner));
    }
    parts
}

/// The pixel size to rasterise a face at, from a font's em size and its metrics. ab_glyph's scale is the height
/// from the ascent to the descent, so the em is scaled by that height over the units per em.
pub fn text_px(em: f32, ascent: f32, descent: f32, units_per_em: f32) -> f32 {
    em * (ascent - descent) / units_per_em
}

/// The nine parts of a piece stretched over `dst` (x, y, width, height, in pixels) when its sheet pixels are
/// `k` screen pixels each: each part's sheet rectangle (x, y, w, h) with its screen rectangle. The corners keep
/// their size (`corner` times `k`) and the middle takes the rest. Parts with no size are left out, and so is the
/// middle when `skip_middle` is set.
pub fn nine_parts(p: &Piece, dst: [f64; 4], k: f64, skip_middle: bool) -> Vec<([u32; 4], [f64; 4])> {
    let (x, y, c) = (p.x, p.y, p.corner);
    let mid_x = p.centre.map(|r| (r[0], r[2]));
    let mid_y = p.centre.map(|r| (r[1], r[3]));
    let (cols, rows) = match p.size {
        Some([w, h]) => (split(x, c, w, mid_x), split(y, c, h, mid_y)),
        None if c > 0 => (split(x, c, 2 * c + 1, mid_x), split(y, c, 2 * c + 1, mid_y)),
        None => {
            let (cx, cy) = p.centre.map_or((x, y), |r| (r[0], r[1]));
            let (cw, ch) = p.centre.map_or((0, 0), |r| (r[2], r[3]));
            (split(cx, 0, cw, Some((cx, cw))), split(cy, 0, ch, Some((cy, ch))))
        }
    };
    // The ends on screen are their sheet lengths times k; the middle takes what is left.
    let widths = end_sizes(dst[2], cols, k);
    let heights = end_sizes(dst[3], rows, k);
    let xs = [dst[0], dst[0] + widths[0], dst[0] + widths[0] + widths[1]];
    let ys = [dst[1], dst[1] + heights[0], dst[1] + heights[0] + heights[1]];
    let mut parts = Vec::new();
    for (i, col) in cols.iter().enumerate() {
        for (j, row) in rows.iter().enumerate() {
            let middle = i == 1 && j == 1;
            if col.1 > 0 && row.1 > 0 && widths[i] > 0.0 && heights[j] > 0.0 && !(skip_middle && middle) {
                parts.push(([col.0, row.0, col.1, row.1], [xs[i], ys[j], widths[i], heights[j]]));
            }
        }
    }
    parts
}

/// The screen sizes of an axis's three parts: the two ends, then the middle (what is left of `total`).
fn end_sizes(total: f64, parts: [(u32, u32); 3], k: f64) -> [f64; 3] {
    let (start, end) = (f64::from(parts[0].1) * k, f64::from(parts[2].1) * k);
    [start, (total - start - end).max(0.0), end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(x: u32, y: u32, corner: u32, size: Option<[u32; 2]>, centre: Option<[u32; 4]>) -> Piece {
        Piece {
            file: "gui.png".into(),
            x,
            y,
            corner,
            centre,
            size,
            scale: 0.5,
            tint: [1.0; 4],
            outer: false,
            shift: [0.0; 4],
        }
    }

    #[test]
    fn a_corner_piece_is_nine_parts_with_one_pixel_sides() {
        // Corners of 8 sheet pixels (4 on screen at scale 0.5), the sides 1 pixel wide and stretched.
        let parts = nine_parts(&piece(312, 744, 8, None, None), [10.0, 20.0, 100.0, 40.0], 0.5, false);
        assert_eq!(parts.len(), 9);
        assert_eq!(parts[0], ([312, 744, 8, 8], [10.0, 20.0, 4.0, 4.0]), "the top left corner");
        assert_eq!(parts[4], ([320, 752, 1, 1], [14.0, 24.0, 92.0, 32.0]), "the middle stretches");
        assert_eq!(parts[8], ([321, 753, 8, 8], [106.0, 56.0, 4.0, 4.0]), "the bottom right corner");
        let top_row: f64 = parts.iter().filter(|p| p.1[1] == 20.0).map(|p| p.1[2]).sum();
        assert_eq!(top_row, 100.0, "the top row is the whole width");
    }

    #[test]
    fn a_square_piece_keeps_its_border_and_takes_the_rest_in_the_middle() {
        // The slot's base: an 80 pixel square at (0, 736) with 4-pixel edges, drawn 40 pixels on screen.
        let parts = nine_parts(&piece(0, 736, 4, Some([80, 80]), None), [0.0, 0.0, 40.0, 40.0], 0.5, false);
        assert_eq!(parts.len(), 9);
        assert_eq!(parts[4], ([4, 740, 72, 72], [2.0, 2.0, 36.0, 36.0]));
        assert_eq!(parts[8], ([76, 812, 4, 4], [38.0, 38.0, 2.0, 2.0]), "the bottom right edge");
    }

    #[test]
    fn a_centre_only_piece_is_one_stretched_part() {
        let parts = nine_parts(&piece(0, 0, 0, None, Some([42, 8, 1, 1])), [5.0, 5.0, 30.0, 30.0], 0.5, false);
        assert_eq!(parts, [([42, 8, 1, 1], [5.0, 5.0, 30.0, 30.0])]);
    }

    #[test]
    fn an_outer_piece_is_moved_by_its_shifts() {
        // Top 4, right -4, bottom -4, left 4 at interface scale 1: the shadow is inset by 4 on each side.
        let shifted = outer([10.0, 20.0, 100.0, 40.0], [4.0, -4.0, -4.0, 4.0], 1.0);
        assert_eq!(shifted, [14.0, 24.0, 92.0, 32.0]);
    }

    #[test]
    fn an_outer_piece_is_drawn_round_its_moved_rectangle_with_no_middle() {
        // Corners of 8 sheet pixels (4 on screen) and the shifts of the test above, which don't take the piece's
        // scale of 0.5: the rectangle (10, 20, 100 x 40) moves in to (14, 24, 92 x 32).
        let p = Piece { outer: true, shift: [4.0, -4.0, -4.0, 4.0], ..piece(312, 744, 8, None, None) };
        let parts = outer_parts(&p, [10.0, 20.0, 100.0, 40.0], 1.0);
        assert_eq!(parts.len(), 8, "four corners and four sides, no middle");
        let inner = [14.0, 24.0, 92.0, 32.0];
        for (_, r) in &parts {
            let outside = r[0] + r[2] <= inner[0]
                || r[0] >= inner[0] + inner[2]
                || r[1] + r[3] <= inner[1]
                || r[1] >= inner[1] + inner[3];
            assert!(outside, "{r:?} lies over the moved rectangle");
        }
        assert!(parts.iter().any(|(_, r)| *r == [10.0, 20.0, 4.0, 4.0]), "the top left corner, outside");
        assert!(parts.iter().any(|(_, r)| *r == [14.0, 20.0, 92.0, 4.0]), "the top side spans the moved rectangle");
    }

    #[test]
    fn an_outer_piece_with_its_own_centre_fills_the_moved_rectangle() {
        // The same piece with a centre: the eight outside parts, and the centre over (14, 24, 92 x 32), not the frame.
        let p =
            Piece { outer: true, shift: [4.0, -4.0, -4.0, 4.0], ..piece(312, 744, 8, None, Some([320, 752, 1, 1])) };
        let parts = outer_parts(&p, [10.0, 20.0, 100.0, 40.0], 1.0);
        assert_eq!(parts.len(), 9);
        assert_eq!(parts[8], ([320, 752, 1, 1], [14.0, 24.0, 92.0, 32.0]), "the centre over the moved rectangle");
    }

    #[test]
    fn a_font_size_is_its_em_scaled_to_the_ascent_to_descent_height() {
        // Ascent 0.9 and descent -0.3 em: 1.2 em from top to bottom, so a 10 pixel em is 12 pixels of scale.
        assert!((text_px(10.0, 0.9, -0.3, 1.0) - 12.0).abs() < 1e-4);
        // The same metrics in 2000 units per em.
        assert!((text_px(10.0, 1800.0, -600.0, 2000.0) - 12.0).abs() < 1e-4);
    }

    #[test]
    fn counts_are_cut_off_as_the_game_shows_them() {
        assert_eq!(short_count(0), "0");
        assert_eq!(short_count(999), "999");
        assert_eq!(short_count(1000), "1.0k");
        assert_eq!(short_count(1049), "1.0k");
        assert_eq!(short_count(1099), "1.0k");
        assert_eq!(short_count(1999), "1.9k");
        assert_eq!(short_count(9999), "9.9k");
        assert_eq!(short_count(10000), "10k");
        assert_eq!(short_count(12345), "12k");
        assert_eq!(short_count(100501), "100k");
    }

    #[test]
    fn a_quad_is_whole_pixels() {
        let region = UiRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        // The edges are rounded, not the sizes: 10.4 to 14.8 is 10 to 15, 20.6 to 24.2 is 21 to 24.
        let q = quad([10.4, 20.6, 4.4, 3.6], region, WHITE);
        assert_eq!((q.at, q.size), ([10.0, 21.0], [5.0, 3.0]));
    }
}
