//! The interface's drawing helper. Its pictures (the pieces of the gui styles, the items' icons) come from the
//! install through the sprite loader, off the frame's thread; each is added to the renderer's interface atlas
//! when it arrives, and until then the part that needs it isn't drawn. Calls turn into quads: a look over a
//! rectangle (its shadow, base and glow, each stretched in nine parts), an icon, and a line of text (each glyph
//! its own picture, with a dark outline when the font has a border). Positions are whole pixels.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use anyhow::anyhow;
use unleashed_assets::gui::{Arrow, Border, FontStyle, GuiDb, Look, Piece, Quality, font_files};
use unleashed_assets::{Install, Layer, LayerKind, SpriteLoader, SpriteRect};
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
/// The quality mark's square, a third of an icon's 32 pixel box (measured: 10.67 pixels at scale 1).
pub const MARK_SIDE: f64 = ICON / 3.0;
/// The top left of a quality mark in an icon's box, in pixels at scale 1 (measured: 1.25 right, 19.33 down).
const MARK_AT: [f64; 2] = [1.25, 19.33];
/// How far a filter's mark moves right when its comparator is not "=", in pixels at scale 1 (measured).
pub const MARK_SHIFT: f64 = 10.0;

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

/// One character of a laid-out line: the face that draws it (an index into its font's faces) and where its pen is.
struct Pen {
    ch: char,
    face: usize,
    x: f32,
}

/// A line laid out in a font: its characters' pens, its width, each face's pixel size, and half of the first
/// face's ascent plus descent (the middle of the line, from its baseline).
struct Layout {
    pens: Vec<Pen>,
    width: f32,
    sizes: Vec<f32>,
    half: f32,
}

/// A layer of an entity's picture in a window. `height` is how high it is drawn, in tiles, when that isn't its picture's
/// own height: an inserter's arm is stretched between its ends.
#[derive(Clone, Debug)]
pub struct PictureLayer {
    pub layer: Layer,
    pub height: Option<f32>,
}

impl From<Layer> for PictureLayer {
    fn from(layer: Layer) -> Self {
        Self { layer, height: None }
    }
}

/// The interface's pictures and fonts, with the loader that reads them.
pub struct Ui {
    install: Arc<Install>,
    /// The language whose `info.json` names the fonts (see `font_files`).
    language: String,
    loader: SpriteLoader,
    pictures: HashMap<SpriteRect, Picture>,
    /// How many pictures have arrived: a drawing made without them is to be made again when this moves.
    pub arrivals: u64,
    /// The faces of each font file by the font's `from` name, in order (None when none can be read: its text isn't
    /// drawn).
    fonts: HashMap<String, Option<Vec<FontVec>>>,
    /// The glyph pictures by font, face, size in pixels and character.
    glyphs: HashMap<(String, usize, u32, char), Option<Glyph>>,
    /// The white picture for plain fills, added to the atlas on first use (None inside: the atlas has no room).
    white: Option<Option<UiRegion>>,
}

impl Ui {
    /// A helper that reads its pictures from `install` with the same loader threads as the sprites, and its fonts
    /// as `language` names them.
    pub fn new(install: Arc<Install>, language: String) -> Self {
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
        Self {
            loader: SpriteLoader::new(install.clone(), workers),
            install,
            language,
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

    /// Loads the font `from` once: each of its files, in order. False when no file can be read.
    fn load_font(&mut self, from: &str) -> bool {
        if !self.fonts.contains_key(from) {
            let faces = match font_files(&self.install, &self.language, from) {
                Ok(paths) => paths
                    .iter()
                    .filter_map(|path| match read_face(path) {
                        Ok(face) => Some(face),
                        Err(e) => {
                            log::warn!("interface font file left out: {e:#}");
                            None
                        }
                    })
                    .collect::<Vec<_>>(),
                Err(e) => {
                    log::warn!("interface font not loaded, no text in it: {e:#}");
                    Vec::new()
                }
            };
            self.fonts.insert(from.to_string(), (!faces.is_empty()).then_some(faces));
        }
        self.fonts.get(from).is_some_and(Option::is_some)
    }

    /// The pens of `text` in the font `from` at the em size `em`: each character is drawn from the first file that
    /// has it, and kerned only against a character of the same file. None when the font can't be read.
    fn layout(&mut self, from: &str, em: f32, text: &str) -> Option<Layout> {
        if !self.load_font(from) {
            return None;
        }
        let faces = self.fonts.get(from)?.as_ref()?;
        let sizes: Vec<f32> = faces
            .iter()
            .map(|face| {
                let upem = face.units_per_em().filter(|u| *u > 0.0).unwrap_or(1.0);
                text_px(em, face.ascent_unscaled(), face.descent_unscaled(), upem).round().max(1.0)
            })
            .collect();
        let mut pens = Vec::new();
        let mut x = 0.0_f32;
        let mut last: Option<(usize, GlyphId)> = None;
        for ch in text.chars() {
            let found: Vec<bool> = faces.iter().map(|face| face.glyph_id(ch).0 != 0).collect();
            let index = first_face(&found);
            let face = &faces[index];
            let id = face.glyph_id(ch);
            let scaled = face.as_scaled(PxScale::from(sizes[index]));
            if let Some((prev_index, prev)) = last
                && prev_index == index
            {
                x += scaled.kern(prev, id);
            }
            pens.push(Pen { ch, face: index, x });
            x += scaled.h_advance(id);
            last = Some((index, id));
        }
        let first = faces.first()?.as_scaled(PxScale::from(sizes[0]));
        Some(Layout { pens, width: x, sizes, half: (first.ascent() + first.descent()) / 2.0 })
    }

    /// The width in pixels of `text` in `font` at the em size `em`, with the same pens as [`Ui::text`]. 0 when the
    /// font can't be read.
    pub fn text_width(&mut self, font: &FontStyle, em: f32, text: &str) -> f32 {
        self.layout(&font.from, em, text).map_or(0.0, |line| line.width)
    }

    /// `text` in lines no wider than `width` pixels in `font` at the em size `em`, broken at spaces (see
    /// [`wrap_words`]).
    pub fn wrap(&mut self, font: &FontStyle, em: f32, text: &str, width: f32) -> Vec<String> {
        wrap_words(text, width, |line| self.text_width(font, em, line))
    }

    /// A look over the rectangle `at` (window pixels: x, y, width, height) at interface scale `scale`: its
    /// shadow, then its base. Its glow is [`Ui::glow`], drawn after the neighbours it falls on.
    pub fn look(&mut self, out: &mut Vec<UiQuad>, look: &Look, at: [f64; 4], scale: f64) {
        for piece in look_order(look) {
            self.piece(out, piece, at, scale);
        }
        if let Some(border) = &look.border {
            for (piece, src, rect) in border_parts(border, at, scale) {
                self.part(out, piece, src, rect);
            }
        }
    }

    /// The same look as [`Ui::look`], with each picture's tint multiplied by `colour` (a bar's fill, for the game's
    /// progress bar look).
    pub fn look_tinted(&mut self, out: &mut Vec<UiQuad>, look: &Look, at: [f64; 4], scale: f64, colour: [f32; 4]) {
        for piece in look_order(look) {
            let mut tinted = piece.clone();
            for (channel, c) in tinted.tint.iter_mut().zip(colour) {
                *channel *= c;
            }
            self.piece(out, &tinted, at, scale);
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
    /// box, [`SLOT_INSET`] in from the top left, faint when `count` is 0 (the character has none of it), the quality
    /// mark of `quality` (see [`mark_quality`]) over the icon, and the count when there is one. `name` is the item's
    /// prototype name: an item in `gui.uncounted` (a blueprint or a planner) shows no count.
    #[allow(clippy::too_many_arguments)]
    pub fn item_in_slot(
        &mut self,
        renderer: &mut Renderer,
        out: &mut Vec<UiQuad>,
        gui: &GuiDb,
        name: &str,
        layers: &[Layer],
        at: [f64; 4],
        scale: f64,
        count: u32,
        quality: Option<&str>,
    ) {
        let icon_at = [at[0] + SLOT_INSET * scale, at[1] + SLOT_INSET * scale];
        let alpha = if count == 0 { FAINT } else { 1.0 };
        self.icon(out, layers, icon_at, scale, alpha);
        self.quality_mark(out, gui, quality, icon_at, scale, 0.0, alpha);
        if count > 0 && !gui.uncounted.contains(name) {
            count_text(self, renderer, gui, out, icon_at, scale, &short_count(count));
        }
    }

    /// A filter's icon at `icon_at` (the 32 pixel box's top left, window pixels, at interface scale `s`), with what
    /// its quality and comparator draw (see [`filter_mark`]). `layers` is empty for a filter with no item.
    #[allow(clippy::too_many_arguments)]
    pub fn filter_icon(
        &mut self,
        renderer: &mut Renderer,
        out: &mut Vec<UiQuad>,
        gui: &GuiDb,
        layers: &[Layer],
        icon_at: [f64; 2],
        s: f64,
        alpha: f32,
        spec: Option<(&str, &str)>,
    ) {
        self.icon(out, layers, icon_at, s, alpha);
        match filter_mark(spec) {
            FilterMark::Nothing => {}
            FilterMark::Any => self.any_quality_mark(out, gui, icon_at, s, 0.0, alpha),
            FilterMark::Quality { quality, sign: None } => {
                self.quality_mark(out, gui, Some(quality), icon_at, s, 0.0, alpha);
            }
            FilterMark::Quality { quality, sign: Some(sign) } => {
                let at =
                    TextAt { x: icon_at[0] + s, y: icon_at[1] + (ICON - 2.0) * s, align: Align::Left, middle: false };
                count_font_text(self, renderer, gui, out, at, s, sign, [1.0, 1.0, 1.0, alpha]);
                self.quality_mark(out, gui, Some(quality), icon_at, s, MARK_SHIFT, alpha);
            }
        }
    }

    /// The any-quality sprite over an icon whose 32 pixel box has its top left at `icon_at`, moved right by `shift`
    /// pixels at scale 1: drawn in the square a quality's mark takes, whatever the sprite's own scale. Nothing when the
    /// game has no such sprite.
    #[allow(clippy::too_many_arguments)]
    pub fn any_quality_mark(
        &mut self,
        out: &mut Vec<UiQuad>,
        gui: &GuiDb,
        icon_at: [f64; 2],
        s: f64,
        shift: f64,
        alpha: f32,
    ) {
        let Some(layer) = gui.any_quality.first() else { return };
        let [x, y, _, _] = mark_rect(icon_at, s, shift);
        let fitted = crate::inventory::fit(layer, MARK_SIDE * s);
        self.icon(out, std::slice::from_ref(&fitted), [x, y], 1.0, alpha);
    }

    /// The quality mark of `quality` over an icon whose 32 pixel box has its top left at `icon_at`, moved right by
    /// `shift` pixels at scale 1: the quality's own icon at a third of its size. Nothing when the quality is unknown or
    /// its prototype draws no mark (the normal quality; see [`mark_quality`]).
    #[allow(clippy::too_many_arguments)]
    pub fn quality_mark(
        &mut self,
        out: &mut Vec<UiQuad>,
        gui: &GuiDb,
        quality: Option<&str>,
        icon_at: [f64; 2],
        s: f64,
        shift: f64,
        alpha: f32,
    ) {
        let Some(mark) = mark_quality(gui, quality) else { return };
        let [x, y, _, _] = mark_rect(icon_at, s, shift);
        self.icon(out, &mark.icon, [x, y], s / 3.0, alpha);
    }

    /// An item's icon alone in a slot at `at` (no count, no faintness), as the recipe chooser's cells have it.
    pub fn icon_in_slot(&mut self, out: &mut Vec<UiQuad>, layers: &[Layer], at: [f64; 4], scale: f64) {
        let icon_at = [at[0] + SLOT_INSET * scale, at[1] + SLOT_INSET * scale];
        self.icon(out, layers, icon_at, scale, 1.0);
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
        let parts = match &piece.arrow {
            Some(arrow) => {
                let body = if piece.outer { outer(at, piece.shift, scale) } else { at };
                arrow_parts(piece, arrow, body, scale)
            }
            None if piece.outer => outer_parts(piece, at, scale),
            None => nine_parts(piece, at, f64::from(piece.scale) * scale, false),
        };
        for (src, rect) in parts {
            self.part(out, piece, src, rect);
        }
    }

    /// One sheet rectangle `src` of a piece, drawn over the window rectangle `rect`.
    fn part(&mut self, out: &mut Vec<UiQuad>, piece: &Piece, src: [u32; 4], rect: [f64; 4]) {
        let sprite = SpriteRect { file: piece.file.clone(), x: src[0], y: src[1], w: src[2], h: src[3] };
        if let Some(region) = self.region(&sprite) {
            out.push(quad(rect, region, piece.tint));
        }
    }

    /// An item's icon: its layers over the 32 pixel box at `at` (window pixels) at interface scale `scale`, in
    /// `alpha`. A layer is its picture at its own scale, moved by its shift in 32 pixel steps.
    pub fn icon(&mut self, out: &mut Vec<UiQuad>, layers: &[Layer], at: [f64; 2], scale: f64, alpha: f32) {
        for layer in layers {
            let Some(region) = self.region(&layer.rect) else { continue };
            // Each layer keeps its own width and height (an icon is square; a tall sprite is not), see `icon_box`.
            let ([dx, dy], [w, h]) = layer.icon_box(ICON * scale);
            let mut tint = layer.tint;
            tint[3] *= alpha;
            out.push(quad([at[0] + dx, at[1] + dy, w, h], region, tint));
        }
    }

    /// A shortcut's picture: its `layers` over the `size` pixel square in the middle of `at` (window pixels: x, y,
    /// width, height). `off`: the picture is inverted and drawn at a quarter of its opacity, as a button that can't
    /// be used shows it.
    pub fn shortcut_icon(&mut self, out: &mut Vec<UiQuad>, layers: &[Layer], at: [f64; 4], size: f64, off: bool) {
        let origin = [at[0] + (at[2] - size) / 2.0, at[1] + (at[3] - size) / 2.0];
        let (alpha, invert) = if off { (0.25, true) } else { (1.0, false) };
        for layer in layers {
            let Some(region) = self.region(&layer.rect) else { continue };
            let ([dx, dy], [w, h]) = layer.icon_box(size);
            let mut tint = layer.tint;
            tint[3] *= alpha;
            let mut drawn = quad([origin[0] + dx, origin[1] + dy, w, h], region, tint);
            drawn.invert = invert;
            out.push(drawn);
        }
    }

    /// An entity's picture: its `layers` (shadows left out), each drawn at its own size, `rect` pixels times its scale
    /// and `s` (as high as its `height` says, when it has one), its middle at `middle` (window pixels) moved by its shift in 32 pixel steps. Used for a machine's
    /// picture in a window, at interface scale `s`.
    pub fn picture(&mut self, out: &mut Vec<UiQuad>, layers: &[PictureLayer], middle: [f64; 2], s: f64) {
        for PictureLayer { layer, height } in layers.iter().filter(|l| l.layer.kind != LayerKind::Shadow) {
            let Some(region) = self.region(&layer.rect) else { continue };
            let w = f64::from(layer.rect.w) * f64::from(layer.scale) * s;
            let h =
                height.map_or(f64::from(layer.rect.h) * f64::from(layer.scale), |tiles| f64::from(tiles) * ICON) * s;
            let x = middle[0] + f64::from(layer.shift[0]) * ICON * s - w / 2.0;
            let y = middle[1] + f64::from(layer.shift[1]) * ICON * s - h / 2.0;
            out.push(quad([x, y, w, h], region, layer.tint));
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
        self.text_turned(renderer, out, font, em, text, at, colour, outline, 0.0);
    }

    /// As [`Ui::text`], with the line turned round the point `at` by `angle` radians, clockwise on the screen. Zero
    /// is no turn, and gives the same quads as [`Ui::text`].
    #[allow(clippy::too_many_arguments)]
    pub fn text_turned(
        &mut self,
        renderer: &mut Renderer,
        out: &mut Vec<UiQuad>,
        font: &FontStyle,
        em: f32,
        text: &str,
        at: TextAt,
        colour: [f32; 4],
        outline: f32,
        angle: f32,
    ) {
        let Some(line) = self.layout(&font.from, em, text) else { return };
        let from = out.len();
        let (ax, ay) = (at.x as f32, at.y as f32);
        let left = match at.align {
            Align::Left => ax,
            Align::Centre => ax - line.width / 2.0,
            Align::Right => ax - line.width,
        };
        let baseline = if at.middle { ay + line.half } else { ay };
        for pen in &line.pens {
            let px = line.sizes[pen.face] as u32;
            let Some(glyph) = self.glyph(renderer, &font.from, pen.face, px, pen.ch) else { continue };
            let (x, y) = (left + pen.x, baseline);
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
        turn_quads(&mut out[from..], angle, at);
    }

    /// The glyph's picture for `ch` at `px` pixels from face `face` of the font `from`, rasterised and added to the
    /// atlas once. None for a glyph with no outline (a space) or a face that can't give it.
    fn glyph(&mut self, renderer: &mut Renderer, from: &str, face: usize, px: u32, ch: char) -> Option<Glyph> {
        let key = (from.to_string(), face, px, ch);
        if let Some(glyph) = self.glyphs.get(&key) {
            return *glyph;
        }
        let raster = self
            .fonts
            .get(from)
            .and_then(Option::as_ref)
            .and_then(|faces| faces.get(face))
            .and_then(|face| raster_glyph(face, px as f32, ch));
        let glyph = raster.and_then(|(rgba, left, top, w, h)| {
            renderer.add_ui_picture(w, h, &rgba).map(|region| Glyph { region, left, top, w: w as f32, h: h as f32 })
        });
        self.glyphs.insert(key, glyph);
        glyph
    }
}

/// A font file read into a face.
fn read_face(path: &Path) -> anyhow::Result<FontVec> {
    let bytes = std::fs::read(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    FontVec::try_from_vec(bytes).map_err(|e| anyhow!("{}: {e}", path.display()))
}

/// The face that draws a character, from which faces have it: the first that does, the first face when none does.
pub fn first_face(found: &[bool]) -> usize {
    found.iter().position(|&has| has).unwrap_or(0)
}

/// The text in lines no wider than `width` as `measure` gives their widths. Each paragraph (a part between newlines)
/// is wrapped on its own, and an empty paragraph is an empty line. A paragraph is broken at spaces. A word too wide
/// for a line is cut where the next character no longer fits, and a character too wide for any line is a line of its
/// own. Text without spaces is cut the same way. Empty text is one empty line.
pub fn wrap_words(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<String> {
    text.split('\n').flat_map(|paragraph| wrap_paragraph(paragraph, width, &mut measure)).collect()
}

/// [`wrap_words`] for one paragraph: no newlines in `text`.
fn wrap_paragraph(text: &str, width: f32, measure: &mut impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if measure(&joined) <= width {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // The word on its own: whole when it fits, else cut where the next character would not.
        let mut piece = String::new();
        for ch in word.chars() {
            let mut next = piece.clone();
            next.push(ch);
            if !piece.is_empty() && measure(&next) > width {
                lines.push(std::mem::take(&mut piece));
                piece.push(ch);
            } else {
                piece = next;
            }
        }
        line = piece;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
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
    text: &str,
) {
    let at = TextAt { x: icon_at[0] + ICON * s, y: icon_at[1] + (ICON - 2.0) * s, align: Align::Right, middle: false };
    count_font_text(ui, renderer, gui, out, at, s, text, WHITE);
}

/// Text in the count's font and outline (the count-font's own border, at interface scale `s`), at `at`.
#[allow(clippy::too_many_arguments)]
fn count_font_text(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<unleashed_render::UiQuad>,
    at: TextAt,
    s: f64,
    text: &str,
    colour: [f32; 4],
) {
    let Some(font) = gui.fonts.get("count-font") else { return };
    let outline = if font.border { s as f32 } else { 0.0 };
    ui.text(renderer, out, font, font.size * s as f32, text, at, colour, outline);
}

/// The square a quality mark fills, over an icon whose 32 pixel box has its top left at `icon_at` (window pixels, at
/// interface scale `s`), moved right by `shift` pixels at scale 1: [x, y, side, side].
pub fn mark_rect(icon_at: [f64; 2], s: f64, shift: f64) -> [f64; 4] {
    let side = MARK_SIDE * s;
    [icon_at[0] + (MARK_AT[0] + shift) * s, icon_at[1] + MARK_AT[1] * s, side, side]
}

/// The quality whose mark is drawn for `quality` (a quality's name; None for none): the quality when the game knows it
/// and its prototype draws a mark (`draw_sprite_by_default`), else None.
pub fn mark_quality<'a>(gui: &'a GuiDb, quality: Option<&str>) -> Option<&'a Quality> {
    gui.qualities.get(quality?).filter(|q| q.draws_mark)
}

/// What a filter's or request's quality and comparator draw over its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMark<'a> {
    /// No quality at all (no filter): the icon alone.
    Nothing,
    /// Any quality (`""`): the any-quality sprite.
    Any,
    /// A quality's mark (none when its prototype draws none, as normal's), and the comparator's sign when it is not "=".
    Quality { quality: &'a str, sign: Option<&'a str> },
}

/// The mark for a filter's or request's spec (its quality and comparator): None is no quality, `""` any quality, and
/// a comparator other than "=" is its sign.
pub fn filter_mark<'a>(spec: Option<(&'a str, &'a str)>) -> FilterMark<'a> {
    match spec {
        None => FilterMark::Nothing,
        Some(("", _)) => FilterMark::Any,
        Some((quality, comparator)) => FilterMark::Quality { quality, sign: (comparator != "=").then_some(comparator) },
    }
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

/// Turns the quads of one line round its own point `at` by `angle` radians (clockwise on the screen). Zero leaves them
/// as they are, so an untuned line's quads are the same as before.
fn turn_quads(quads: &mut [UiQuad], angle: f32, at: TextAt) {
    if angle == 0.0 {
        return;
    }
    for quad in quads {
        quad.turn = [angle, at.x as f32, at.y as f32];
    }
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
    UiQuad {
        at: [x0 as f32, y0 as f32],
        size: [(x1 - x0) as f32, (y1 - y0) as f32],
        region,
        tint,
        invert: false,
        turn: [0.0; 3],
    }
}

/// The three parts of an axis: the start, the middle, the end, each as (sheet start, sheet length) in pixels.
/// `edge` is the length of each end (0 for a centre only), and `total` the whole length of the sheet's piece from
/// `start`. The middle is what is left between the ends.
fn split(start: u32, edge: u32, total: u32) -> [(u32, u32); 3] {
    [(start, edge), (start + edge, total.saturating_sub(2 * edge)), (start + total.saturating_sub(edge), edge)]
}

/// The pictures of a look in the order they are drawn: an outer or default shadow, then the base, then an inner shadow
/// (drawn over the base's middle, so the base can't hide it).
fn look_order(look: &Look) -> Vec<&Piece> {
    let mut order = Vec::new();
    if let Some(shadow) = look.shadow.as_ref().filter(|s| !s.inner) {
        order.push(shadow);
    }
    order.extend(look.base.as_ref());
    if let Some(shadow) = look.shadow.as_ref().filter(|s| s.inner) {
        order.push(shadow);
    }
    order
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

/// The parts of an arrow piece over `at` at window scale `scale`: the left end's top corner, side and bottom corner,
/// the piece's middle stretched between that end and the point, and the point at the right. The end is as wide as
/// the corner's sheet size times the piece's scale. The point is as wide as its sheet part scaled to the height of
/// `at`. Each part is its sheet rectangle with its screen rectangle.
pub fn arrow_parts(p: &Piece, a: &Arrow, at: [f64; 4], scale: f64) -> Vec<([u32; 4], [f64; 4])> {
    let k = f64::from(p.scale) * scale;
    let [x, y, w, h] = at;
    let end = f64::from(a.left[0][2]) * k;
    let top = f64::from(a.left[0][3]) * k;
    let bottom = f64::from(a.left[2][3]) * k;
    let side = (h - top - bottom).max(0.0);
    let point_w = f64::from(a.point[2]) * h / f64::from(a.point[3].max(1));
    let mut parts = vec![
        (a.left[0], [x, y, end, top]),
        (a.left[1], [x, y + top, end, side]),
        (a.left[2], [x, y + top + side, end, bottom]),
        (a.point, [x + w - point_w, y, point_w, h]),
    ];
    if let Some(src) = p.centre {
        let middle = (w - end - point_w).max(0.0);
        parts.push((src, [x + end, y, middle, h]));
    }
    parts.retain(|(src, r)| src[2] > 0 && src[3] > 0 && r[2] > 0.0 && r[3] > 0.0);
    parts
}

/// The parts of a frame's border over `at` at window scale `scale`: the four corners at the corners of `at`, the
/// horizontal lines above and below between them, and the vertical lines at the sides. Each part is its piece with
/// its sheet rectangle and its screen rectangle. Nothing is drawn in the middle.
pub fn border_parts(b: &Border, at: [f64; 4], scale: f64) -> Vec<(&Piece, [u32; 4], [f64; 4])> {
    let [x, y, w, h] = at;
    // A part's screen size (width, height) from its sheet size, and its sheet rectangle.
    let size = |p: &Piece| {
        let [sw, sh] = p.size.unwrap_or([0, 0]);
        let k = f64::from(p.scale) * scale;
        (f64::from(sw) * k, f64::from(sh) * k)
    };
    let src = |p: &Piece| {
        let [sw, sh] = p.size.unwrap_or([0, 0]);
        [p.x, p.y, sw, sh]
    };
    let (tl, tr, bl, br) = (size(&b.top_left), size(&b.top_right), size(&b.bottom_left), size(&b.bottom_right));
    let (hz, vt) = (size(&b.horizontal), size(&b.vertical));
    let mut parts = vec![
        (&b.top_left, src(&b.top_left), [x, y, tl.0, tl.1]),
        (&b.top_right, src(&b.top_right), [x + w - tr.0, y, tr.0, tr.1]),
        (&b.bottom_left, src(&b.bottom_left), [x, y + h - bl.1, bl.0, bl.1]),
        (&b.bottom_right, src(&b.bottom_right), [x + w - br.0, y + h - br.1, br.0, br.1]),
        (&b.horizontal, src(&b.horizontal), [x + tl.0, y, w - tl.0 - tr.0, hz.1]),
        (&b.horizontal, src(&b.horizontal), [x + bl.0, y + h - hz.1, w - bl.0 - br.0, hz.1]),
        (&b.vertical, src(&b.vertical), [x, y + tl.1, vt.0, h - tl.1 - bl.1]),
        (&b.vertical, src(&b.vertical), [x + w - vt.0, y + tr.1, vt.0, h - tr.1 - br.1]),
    ];
    parts.retain(|(_, _, r)| r[2] > 0.0 && r[3] > 0.0);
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
    // The edges come from the piece's own columns and rows; only the middle cell takes the centre's rectangle.
    let (cols, rows) = match p.size {
        Some([w, h]) => (split(x, c, w), split(y, c, h)),
        None if c > 0 => (split(x, c, 2 * c + 1), split(y, c, 2 * c + 1)),
        None => {
            let (cx, cy) = p.centre.map_or((x, y), |r| (r[0], r[1]));
            let (cw, ch) = p.centre.map_or((0, 0), |r| (r[2], r[3]));
            (split(cx, 0, cw), split(cy, 0, ch))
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
            let src = match p.centre {
                Some(r) if middle => r,
                _ => [col.0, row.0, col.1, row.1],
            };
            if src[2] > 0 && src[3] > 0 && widths[i] > 0.0 && heights[j] > 0.0 && !(skip_middle && middle) {
                parts.push((src, [xs[i], ys[j], widths[i], heights[j]]));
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

/// How long a notice shows, in seconds, and how long at its end it fades (its last half second).
pub const NOTICE_TIME: f64 = 2.0;
const NOTICE_FADE: f64 = 0.5;
/// A notice's middle is this far above the mouse (interface pixels), and it rises this far while it shows.
const NOTICE_ABOVE: f64 = 24.0;
const NOTICE_RISE: f64 = 30.0;

/// A line of text that shows over the windows for a moment, near the mouse (the logistic slots' conflict message). Only
/// one shows at a time: a new one replaces it.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    /// The mouse's place when it was made, in window pixels.
    pub at: (f64, f64),
    /// When it was made.
    pub since: Instant,
}

impl Notice {
    /// A notice of `text` made at `at` (window pixels) at `now`.
    pub fn new(text: String, at: (f64, f64), now: Instant) -> Self {
        Self { text, at, since: now }
    }

    /// The seconds it has shown at `now`.
    fn age(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.since).as_secs_f64()
    }

    /// Whether it still shows at `now`.
    pub fn shown(&self, now: Instant) -> bool {
        self.age(now) < NOTICE_TIME
    }

    /// How far it has risen above its place at `now`, in interface pixels, and its opacity: rising 30 over its time,
    /// with full opacity until the last half second and then fading.
    pub fn place(&self, now: Instant) -> (f64, f32) {
        notice_place(self.age(now))
    }
}

/// A notice's rise (interface pixels above its middle's start, 24 above the mouse) and opacity after `age` seconds.
pub fn notice_place(age: f64) -> (f64, f32) {
    let rise = NOTICE_ABOVE + NOTICE_RISE * (age / NOTICE_TIME).clamp(0.0, 1.0);
    let alpha = ((NOTICE_TIME - age) / NOTICE_FADE).clamp(0.0, 1.0);
    (rise, alpha as f32)
}

/// The middle of a notice `width` wide put at `x`, moved so that all of it is on a screen `screen` wide (its start,
/// when it is wider than the screen).
fn notice_x(x: f64, width: f64, screen: f64) -> f64 {
    x.min(screen - width / 2.0).max(width / 2.0)
}

/// Draws a notice at its place (window pixels) at interface scale `s`, in the game's default font and white. Nothing
/// without the font.
pub fn draw_notice(
    ui: &mut Ui,
    renderer: &mut Renderer,
    gui: &GuiDb,
    out: &mut Vec<UiQuad>,
    notice: &Notice,
    now: Instant,
    s: f64,
) {
    let Some(font) = gui.fonts.get("default-game") else { return };
    let (rise, alpha) = notice.place(now);
    let size = font.size * s as f32;
    let x = notice_x(notice.at.0, f64::from(ui.text_width(font, size, &notice.text)), f64::from(renderer.size().0));
    let at = TextAt { x, y: notice.at.1 - rise * s, align: Align::Centre, middle: true };
    ui.text(renderer, out, font, size, &notice.text, at, [1.0, 1.0, 1.0, alpha], 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_notice_near_an_edge_is_moved_onto_the_screen() {
        assert_eq!(notice_x(400.0, 200.0, 800.0), 400.0, "room on both sides");
        assert_eq!(notice_x(790.0, 200.0, 800.0), 700.0, "it ends at the right edge");
        assert_eq!(notice_x(10.0, 200.0, 800.0), 100.0, "it begins at the left edge");
        assert_eq!(notice_x(400.0, 1000.0, 800.0), 500.0, "too wide: its start is on the screen");
    }

    #[test]
    fn the_quality_mark_is_a_third_of_the_icon_at_its_measured_place() {
        let [x, y, w, h] = mark_rect([100.0, 50.0], 1.0, 0.0);
        assert!((x - 101.25).abs() < 0.01 && (y - 69.33).abs() < 0.01, "top left at (1.25, 19.33) of the box");
        assert!((w - 10.67).abs() < 0.01 && (h - 10.67).abs() < 0.01, "a side of 32/3");
        let [x2, _, _, _] = mark_rect([100.0, 50.0], 2.0, MARK_SHIFT);
        assert!((x2 - (100.0 + 2.0 * (1.25 + 10.0))).abs() < 0.01, "scaled, and moved 10 further right");
    }

    #[test]
    fn a_filter_with_no_quality_has_no_mark_and_any_quality_has_the_any_sprite() {
        assert_eq!(filter_mark(None), FilterMark::Nothing, "no filter: the icon alone");
        assert_eq!(filter_mark(Some(("", ""))), FilterMark::Any, "any quality: the any-quality sprite");
        assert_eq!(filter_mark(Some(("", "="))), FilterMark::Any, "any quality ignores the comparator");
    }

    #[test]
    fn a_quality_is_marked_with_its_sign_only_when_the_comparator_is_not_equal() {
        assert_eq!(
            filter_mark(Some(("rare", "="))),
            FilterMark::Quality { quality: "rare", sign: None },
            "= shows the quality's mark alone"
        );
        assert_eq!(
            filter_mark(Some(("normal", "="))),
            FilterMark::Quality { quality: "normal", sign: None },
            "normal with = is drawn by its prototype, which gives it no mark"
        );
        assert_eq!(
            filter_mark(Some(("normal", ">"))),
            FilterMark::Quality { quality: "normal", sign: Some(">") },
            "another comparator shows its sign too"
        );
    }

    #[test]
    fn a_notice_is_24_above_the_mouse_rises_30_in_two_seconds_and_fades_in_the_last_half_second() {
        assert_eq!(notice_place(0.0), (24.0, 1.0), "24 above at the start, fully opaque");
        assert_eq!(notice_place(1.0), (39.0, 1.0), "half way: 15 risen");
        assert_eq!(notice_place(2.0), (54.0, 0.0), "30 risen at the end, gone");
        assert_eq!(notice_place(1.5), (46.5, 1.0), "fully opaque until the last half second starts");
        assert_eq!(notice_place(1.75).1, 0.5, "half faded a quarter of a second into the fade");
    }

    #[test]
    fn a_notice_shows_for_two_seconds_from_its_making() {
        let start = Instant::now();
        let n = Notice::new("Conflicts with slot 3".into(), (100.0, 200.0), start);
        assert!(n.shown(start));
        assert!(n.shown(start + Duration::from_millis(1999)));
        assert!(!n.shown(start + Duration::from_millis(2000)), "gone at two seconds");
        let (rise, alpha) = n.place(start + Duration::from_secs(1));
        assert_eq!((rise, alpha), (39.0, 1.0));
    }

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
            inner: false,
            shift: [0.0; 4],
            arrow: None,
        }
    }

    #[test]
    fn an_inner_shadow_is_drawn_after_the_base_and_the_others_before_it() {
        let mut inner = piece(0, 0, 4, None, None);
        inner.inner = true;
        let shadow = piece(8, 8, 4, None, None);
        let base = piece(16, 16, 4, None, None);
        let with_inner = Look { base: Some(base.clone()), shadow: Some(inner.clone()), glow: None, border: None };
        assert_eq!(look_order(&with_inner), vec![&base, &inner], "the inner shadow is over the base");
        let with_shadow = Look { base: Some(base.clone()), shadow: Some(shadow.clone()), glow: None, border: None };
        assert_eq!(look_order(&with_shadow), vec![&shadow, &base], "an ordinary shadow is under it");
        let none = Look { base: None, shadow: None, glow: None, border: None };
        assert_eq!(look_order(&none), Vec::<&Piece>::new());
    }

    #[test]
    fn an_edge_is_sampled_from_the_piece_column_not_from_the_centre() {
        // A frame like the game's: 8 sheet pixels at each edge, the centre (76, 8) well away from the edge columns.
        let mut p = piece(17, 0, 8, Some([64, 32]), Some([76, 8, 20, 16]));
        p.scale = 1.0;
        let parts = nine_parts(&p, [0.0, 0.0, 100.0, 40.0], 1.0, false);
        let top = parts.iter().find(|(_, dst)| dst[1] == 0.0 && dst[0] == 8.0).expect("the top edge");
        assert_eq!(top.0, [25, 0, 48, 8], "the top edge's sheet column is the piece's own, at x 17 + 8");
        let middle = parts.iter().find(|(_, dst)| dst[0] == 8.0 && dst[1] == 8.0).expect("the middle");
        assert_eq!(middle.0, [76, 8, 20, 16], "the middle cell takes the centre's rectangle");
    }

    #[test]
    fn an_arrow_has_its_point_at_the_right_end_and_its_middle_between_the_end_and_the_point() {
        let mut p = piece(0, 0, 0, None, Some([8, 0, 1, 64]));
        p.scale = 1.0;
        p.arrow = Some(Arrow { left: [[0, 0, 8, 8], [0, 8, 8, 1], [0, 9, 8, 8]], point: [24, 0, 24, 64] });
        let arrow = p.arrow.clone().unwrap();
        let parts = arrow_parts(&p, &arrow, [10.0, 20.0, 100.0, 40.0], 1.0);
        let (src, point) = parts.iter().find(|(src, _)| *src == [24, 0, 24, 64]).expect("the point");
        assert_eq!(src, &[24, 0, 24, 64]);
        assert_eq!(point[0] + point[2], 110.0, "the point ends at the right end");
        assert_eq!((point[1], point[3]), (20.0, 40.0), "the point is the button's height");
        assert_eq!(point[2], 15.0, "24 wide at 64 high, scaled to 40 high");
        let (_, middle) = parts.iter().find(|(src, _)| *src == [8, 0, 1, 64]).expect("the middle");
        assert_eq!(middle[0], 18.0, "the middle starts after the left end");
        assert_eq!(middle[0] + middle[2], point[0], "and stops where the point starts");
    }

    #[test]
    fn a_frame_border_is_eight_parts_round_the_rectangle_and_none_in_the_middle() {
        let part = |x, y, w, h| {
            let mut p = piece(x, y, 0, Some([w, h]), None);
            p.scale = 1.0;
            p
        };
        let border = Border {
            top_left: part(40, 40, 8, 8),
            top_right: part(16, 40, 8, 8),
            bottom_left: part(32, 40, 8, 8),
            bottom_right: part(24, 40, 8, 8),
            horizontal: part(8, 40, 1, 8),
            vertical: part(0, 40, 8, 1),
        };
        let parts = border_parts(&border, [0.0, 0.0, 100.0, 50.0], 1.0);
        let rects: Vec<[f64; 4]> = parts.iter().map(|(_, _, r)| *r).collect();
        assert_eq!(rects.len(), 8, "four corners and four sides");
        for want in [
            [0.0, 0.0, 8.0, 8.0],
            [92.0, 0.0, 8.0, 8.0],
            [0.0, 42.0, 8.0, 8.0],
            [92.0, 42.0, 8.0, 8.0],
            [8.0, 0.0, 84.0, 8.0],
            [8.0, 42.0, 84.0, 8.0],
            [0.0, 8.0, 8.0, 34.0],
            [92.0, 8.0, 8.0, 34.0],
        ] {
            assert!(rects.contains(&want), "{want:?} is drawn");
        }
        let inside = |r: &[f64; 4]| r[0] < 50.0 && 50.0 < r[0] + r[2] && r[1] < 25.0 && 25.0 < r[1] + r[3];
        assert!(!rects.iter().any(inside), "nothing covers the middle");
        assert_eq!(parts[4].0.x, 8, "the top line is the horizontal line's piece");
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
    fn a_character_is_drawn_from_the_first_file_that_has_it() {
        assert_eq!(first_face(&[false, true, true]), 1);
        assert_eq!(first_face(&[true, false]), 0);
        assert_eq!(first_face(&[false, false]), 0, "none has it: the first file");
        assert_eq!(first_face(&[]), 0);
    }

    /// Each character is as wide as one unit, so the widths are the character counts.
    fn chars(s: &str) -> f32 {
        s.chars().count() as f32
    }

    #[test]
    fn text_wraps_at_spaces_while_the_words_fit() {
        assert_eq!(wrap_words("aa bb cc", 5.0, chars), ["aa bb", "cc"]);
        assert_eq!(wrap_words("one two", 100.0, chars), ["one two"]);
        assert_eq!(wrap_words("aa bb", 2.0, chars), ["aa", "bb"]);
    }

    #[test]
    fn a_word_too_wide_for_a_line_is_cut() {
        assert_eq!(wrap_words("aaaaaaaaaa", 4.0, chars), ["aaaa", "aaaa", "aa"]);
        assert_eq!(wrap_words("a bbbbbbbb c", 4.0, chars), ["a", "bbbb", "bbbb", "c"]);
        assert_eq!(wrap_words("abcdef", 1.0, chars), ["a", "b", "c", "d", "e", "f"]);
    }

    #[test]
    fn empty_text_is_one_empty_line() {
        assert_eq!(wrap_words("", 10.0, chars), [""]);
    }

    #[test]
    fn each_paragraph_is_wrapped_on_its_own_and_an_empty_one_is_a_line() {
        assert_eq!(wrap_words("aa bb\ncc", 5.0, chars), ["aa bb", "cc"], "a new line always breaks");
        assert_eq!(wrap_words("a\n\nb", 10.0, chars), ["a", "", "b"], "an empty paragraph is an empty line");
        assert_eq!(wrap_words("a\n", 10.0, chars), ["a", ""], "a trailing newline ends a line");
        assert_eq!(wrap_words("aa bb\nc", 2.0, chars), ["aa", "bb", "c"]);
    }

    #[test]
    fn a_quad_is_whole_pixels() {
        let region = UiRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        // The edges are rounded, not the sizes: 10.4 to 14.8 is 10 to 15, 20.6 to 24.2 is 21 to 24.
        let q = quad([10.4, 20.6, 4.4, 3.6], region, WHITE);
        assert_eq!((q.at, q.size), ([10.0, 21.0], [5.0, 3.0]));
    }

    #[test]
    fn a_line_turns_all_its_quads_round_its_point_and_zero_turns_none() {
        let region = UiRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let quads = || vec![quad([1.0, 2.0, 3.0, 4.0], region, WHITE), quad([5.0, 6.0, 7.0, 8.0], region, WHITE)];
        let at = TextAt { x: 3.0, y: 4.0, align: Align::Left, middle: true };
        let mut untouched = quads();
        turn_quads(&mut untouched, 0.0, at);
        assert_eq!(untouched, quads(), "zero is no turn: the same quads as an untuned line");
        let mut turned = quads();
        turn_quads(&mut turned, std::f32::consts::FRAC_PI_2, at);
        for (q, plain) in turned.iter().zip(quads()) {
            assert_eq!(q.turn, [std::f32::consts::FRAC_PI_2, 3.0, 4.0]);
            assert_eq!((q.at, q.size), (plain.at, plain.size), "the turn is all the helper changes");
        }
    }
}
