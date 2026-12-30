//! Entity sprites: the graphics database (from the data dump, made or loaded in the background),
//! sprite pixels streamed into the atlas as they're first needed, and each frame's sorted list.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context, Result};
use unleashed_assets::cursor::corner_places;
use unleashed_assets::fluid::{self, Flow};
use unleashed_assets::graphics::PIXELS_PER_TILE;
use unleashed_assets::machines::STATUS_COUNT;
use unleashed_assets::wires::{WirePiece, hang, sag_scale};
use unleashed_assets::{
    BeltShape, BeltUnder, EntityGraphics, GraphicsDb, InserterArm, Install, Layer, LayerKind, ModuleLook, MoverKind,
    RenderLayer, Selector, SpriteLoader, SpriteRect, Visualisation, WorkingGraphics, pose, resource_stage,
};
use unleashed_render::{
    AtlasRegion, Renderer, SPRITE_ADDITIVE, SPRITE_AREA, SPRITE_DISC, SPRITE_DISPLAY, SPRITE_GHOST,
    SPRITE_GHOST_PLACED, SPRITE_LIGHT, SPRITE_SHADOW, SPRITE_SMOOTH, SpriteInstance,
};

use crate::alt_icons::{self, Building, Pict, Piece};
use crate::health_bar::{PIP, Pip};
use crate::highlight::quality_mark_square;
use crate::lighting::LitLamp;
use crate::machines::MachineLook;
use crate::ui::PictureLayer;

enum Region {
    Requested,
    Ready(AtlasRegion),
    Failed,
}

/// An entity's layers for one selector; `None` when it has no drawable picture.
type Resolved = Option<Arc<Vec<Layer>>>;

/// A pipe connection's picture or cover: the prototype name, the connection's index, whether it is the
/// cover, and the direction its pipe leads (see `Graphics::fluid_pictures`).
type FluidKey = (Arc<str>, usize, bool, u8);

/// A wall's or gate's extra picture by (prototype name, which picture, selector) (see `Graphics::extra_pictures`).
type ExtraKey = (Arc<str>, &'static str, Selector);

/// A wall's or gate's extra picture's layers, and the centre (tiles) they are drawn from before their shifts.
type ExtraLayers = (Arc<Vec<Layer>>, (f64, f64));

pub struct Graphics {
    install: Arc<Install>,
    /// The language the words are in (the running game's, see `Install::language`).
    language: String,
    loading: Option<Receiver<Result<GraphicsDb>>>,
    /// The mod set the database was made for.
    mods: Option<BTreeMap<String, String>>,
    pub db: Option<GraphicsDb>,
    /// Whether lights are drawn (it's night: the frame is lit, see `Lighting::is_night`). Set by
    /// `Game::scene`.
    pub night: bool,
    /// Whether the renderer has the database's night table (set in `update`).
    night_lut_ok: bool,
    loader: SpriteLoader,
    regions: HashMap<SpriteRect, Region>,
    /// Layers by (entity prototype name, selector).
    resolved: HashMap<(Arc<str>, Selector), Resolved>,
    /// The layers drawn as light at night, by (entity prototype name, selector).
    resolved_lights: HashMap<(Arc<str>, Selector), Resolved>,
    /// Pipe connections' pictures and covers, by `FluidKey` (see `fluid_layers`).
    fluid_pictures: HashMap<FluidKey, Arc<Vec<Layer>>>,
    /// Walls' and gates' extra pictures, by (prototype name, which picture, selector) (see `extra_layers`).
    extra_pictures: HashMap<ExtraKey, Arc<Vec<Layer>>>,
    /// Items' layers for each picture variation (without lights and shadows), by item name.
    item_layers: HashMap<Arc<str>, Vec<Arc<Vec<Layer>>>>,
    /// The picture each entity layer last drew, by (entity x, entity y, layer index). Drawn again
    /// while the newer picture loads, so sprites don't flicker away. With its size and whether it was mirrored.
    last_drawn: HashMap<(i64, i64, u16), KeptPicture>,
    /// The water effects turned on, by name, in the order the renderer has them (a tile's water
    /// effect is its place here). Empty: water is drawn as pictures.
    pub water_effects: Vec<String>,
}

/// A picture drawn for an entity layer: its rectangle, the size it was drawn at, and whether it was mirrored.
type KeptPicture = (SpriteRect, [f32; 2], bool);

/// How many `last_drawn` entries are kept before the map is cleared.
const LAST_DRAWN_LIMIT: usize = 100_000;

/// The colour runtime-tinted layers (character, turret and vehicle masks) take: Factorio's default
/// player colour, until the bridge sends the owner's. Its rgb is the colour as the game adds it, in
/// full, times the mask's alpha; its alpha is the game's 0.5, so the mask keeps half of the picture under
/// it (base * (1 - mask alpha * 0.5): a greyer car, as in the game). Premultiplied, like smoke's colours
/// are read (see `smoke_tint`).
const PLAYER_COLOUR: [f32; 4] = [0.869, 0.5, 0.13, 0.5];

/// A runtime-tinted layer's tint: its own tint times the player colour, as a straight-alpha tint for the
/// sprites (see `smoke_tint`), so the colour is added in full over the mask and not darkened by its alpha again.
fn runtime_tint(own: [f32; 4]) -> [f32; 4] {
    let player = smoke_tint(PLAYER_COLOUR, 1.0);
    std::array::from_fn(|k| own[k] * player[k])
}

/// The tint of a runtime-tinted layer drawn by the ghost shader (placed ghosts, and previews drawn as ghosts):
/// the layer's tint times the colour as it was before `runtime_tint`. The ghost shaders don't divide the colour's
/// rgb by its alpha, so these keep the tint they had: with it, the masks would be twice as bright.
fn ghost_runtime_tint(own: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|k| own[k] * PLAYER_COLOUR[k])
}

/// How high an inserter's arm joins its platform, and how high its hand is held, in tiles (drawn as
/// an upward offset; tuned against the game's screenshots).
const ARM_BASE_HEIGHT: f64 = -0.05;
const ARM_HAND_HEIGHT: f64 = 0.0;
/// How dark a shadow picture is drawn: `STRENGTH` in the renderer's `shadow.wgsl`.
const SHADOW_STRENGTH: f32 = 0.46;
/// How high the hand is lifted half way through a swing, in tiles (the game's held stack rises about
/// 0.5 to 0.65 tiles there, measured with `held_stack_position`).
const ARM_HAND_LIFT: f64 = 0.6;

/// The direction whose picture an entity's main layers use: an inserter's platform is the one for the
/// opposite direction (its direction is the side it picks up from); everything else its own.
fn platform_dir16(dir16: u8, is_inserter: bool) -> u8 {
    if is_inserter { (dir16 + 8) % 16 } else { dir16 }
}

/// Where an arm's elbow is drawn, as a screen point (tiles, height drawn as an upward offset), for a
/// base at `base` raised `base_h`, a hand at `hand` raised `hand_h`, and arm segments `l1` (base to
/// elbow) and `l2` (elbow to hand) long. The two segments keep their lengths and the elbow bends
/// upward; when the hand is out of reach, the elbow sits on the straight line, `l1 / (l1 + l2)` along it.
fn elbow(base: (f64, f64), base_h: f64, hand: (f64, f64), hand_h: f64, l1: f64, l2: f64) -> (f64, f64) {
    const EPS: f64 = 1e-9;
    // The ground direction from base to hand; any when they're on top of each other.
    let d = (hand.0 - base.0).hypot(hand.1 - base.1);
    let dir = if d > EPS { ((hand.0 - base.0) / d, (hand.1 - base.1) / d) } else { (1.0, 0.0) };
    // In the vertical plane through base and hand: the base at (0, base_h), the hand at (d, hand_h).
    let (vx, vy) = (d, hand_h - base_h);
    let big_d = vx.hypot(vy);
    let (ux, uy) = if big_d > EPS { (vx / big_d, vy / big_d) } else { (1.0, 0.0) };
    // The upward normal of the line from base to hand.
    let (nx, ny) = if ux > 0.0 { (-uy, ux) } else { (uy, -ux) };
    let (a, h) = if big_d < EPS || big_d >= l1 + l2 {
        (big_d * l1 / (l1 + l2), 0.0)
    } else {
        // Between the base and the hand: a hand closer than the segments' difference folds the arm up
        // over the line rather than past the hand.
        let a = ((big_d * big_d + l1 * l1 - l2 * l2) / (2.0 * big_d)).clamp(0.0, big_d);
        (a, (l1 * l1 - a * a).max(0.0).sqrt())
    };
    let (along, height) = (a * ux + h * nx, base_h + a * uy + h * ny);
    (base.0 + dir.0 * along, base.1 + dir.1 * along - height)
}

/// Each arm piece's length as a share of the inserter's reach: the elbow then rises a little at full reach.
const ARM_PIECE_SHARE: f64 = 0.55;

/// The screen points of an arm: the base piece runs from `base` to `elbow`, the hand piece from `elbow`
/// to `hand`. The base is raised `base_h` and the hand `hand_h` (as in `elbow`); `reach` is the
/// inserter's longest pickup or drop distance, in tiles.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ArmPoints {
    base: (f64, f64),
    elbow: (f64, f64),
    hand: (f64, f64),
}

fn arm_points(base: (f64, f64), base_h: f64, hand: (f64, f64), hand_h: f64, reach: f64) -> ArmPoints {
    let piece = ARM_PIECE_SHARE * reach;
    ArmPoints {
        base: (base.0, base.1 - base_h),
        elbow: elbow(base, base_h, hand, hand_h, piece, piece),
        hand: (hand.0, hand.1 - hand_h),
    }
}

/// The hand piece is never drawn shorter than this share of its picture, so a hand resting near the elbow
/// on screen doesn't flatten to a sliver; the game's hand stretches, so longer pieces still stretch.
const MIN_HAND_SHARE: f64 = 0.5;

/// The hand piece (as `segment` gives a piece): its tip at `hand`, running back towards `elbow`, at least
/// `MIN_HAND_SHARE` of its picture's `picture_len` long. With the elbow on the hand it runs back along
/// the way from `base`; with that on the hand too, it points north.
fn hand_piece(elbow: (f64, f64), base: (f64, f64), hand: (f64, f64), picture_len: f64) -> ((f64, f64), f32, f32) {
    let dist = |a: (f64, f64)| ((hand.0 - a.0).hypot(hand.1 - a.1), a);
    let (len, from) = [dist(elbow), dist(base)].into_iter().find(|(d, _)| *d > 1e-9).unwrap_or((0.0, hand));
    let (vx, vy) = if len > 0.0 { ((hand.0 - from.0) / len, (hand.1 - from.1) / len) } else { (0.0, -1.0) };
    let length = len.max(MIN_HAND_SHARE * picture_len);
    let mid = (hand.0 - vx * length / 2.0, hand.1 - vy * length / 2.0);
    (mid, length as f32, vx.atan2(-vy) as f32)
}

/// A straight arm piece from `from` to `to` (screen points): its midpoint, its length and its turn
/// (the pictures point up; turned clockwise to point from `from` to `to`).
fn segment(from: (f64, f64), to: (f64, f64)) -> ((f64, f64), f32, f32) {
    let (vx, vy) = (to.0 - from.0, to.1 - from.1);
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    (mid, (vx * vx + vy * vy).sqrt() as f32, vx.atan2(-vy) as f32)
}

/// The arm of an inserter's preview: the world's arm for a north-facing inserter whose empty hand rests at its pickup
/// place: its shadows, on the ground with a straight arm, and then its base piece and hand piece, with the
/// world's points and lengths (`arm_points`, `segment`, `hand_piece`). A north arm has no turn, so its pictures are not
/// turned. The shadows (they go under the platform) are made ordinary layers as dark as the world's, so the preview
/// draws them.
fn preview_arm(arm: &InserterArm) -> (Vec<PictureLayer>, Vec<PictureLayer>) {
    let base = (0.0, 0.0);
    let hand = (f64::from(arm.pickup[0]), f64::from(arm.pickup[1]));
    let reach = [arm.pickup, arm.drop].iter().map(|p| f64::from(p[0]).hypot(f64::from(p[1]))).fold(0.0, f64::max);
    let points = arm_points(base, ARM_BASE_HEIGHT, hand, ARM_HAND_HEIGHT, reach);
    let (vx, vy) = (hand.0 - base.0, hand.1 - base.1);
    let length = vx.hypot(vy).max(1e-6);
    let at = |l: &Layer, (x, y): (f64, f64), height: Option<f32>| PictureLayer {
        layer: Layer { shift: [x as f32, y as f32], kind: LayerKind::Normal, ..l.clone() },
        height,
    };
    let shadow =
        |l: &Layer| Layer { tint: [l.tint[0], l.tint[1], l.tint[2], l.tint[3] * SHADOW_STRENGTH], ..l.clone() };
    let mut shadows = Vec::new();
    if let Some(l) = &arm.hand_base_shadow {
        let (mid, len, _) = segment(base, hand);
        shadows.push(at(&shadow(l), mid, Some(len)));
    }
    // The empty hand's shadow keeps its own length: its tip is at the hand and the rest hangs back.
    if let Some(l) = &arm.hand_open_shadow {
        let back = l.size_tiles()[1] as f64 / 2.0 / length;
        shadows.push(at(&shadow(l), (hand.0 - vx * back, hand.1 - vy * back), None));
    }
    let (mid, len, _) = segment(points.base, points.elbow);
    let base_piece = at(&arm.hand_base, mid, Some(len));
    let hand_len = arm.hand_open.size_tiles()[1] as f64;
    let (mid, len, _) = hand_piece(points.elbow, points.base, points.hand, hand_len);
    (shadows, vec![base_piece, at(&arm.hand_open, mid, Some(len))])
}

/// The belts of a splitter's preview, first frame, as the world draws a lone splitter facing north: on each of its two
/// tiles the straight belt, then the caps (the start cap on the tile behind, the end cap on the tile ahead, which a lone
/// splitter's belts have, see `under_caps`). The caps go over the belts, and both lie under the splitter's picture.
fn preview_splitter_belts(under: &BeltUnder) -> Vec<Layer> {
    // Places the layers on `tile` (1/256 tiles): their shifts are from the tile.
    let place = |tile: (i64, i64), layers: Vec<Layer>| -> Vec<Layer> {
        layers
            .into_iter()
            .map(|l| Layer { shift: [tile.0 as f32 / 256.0 + l.shift[0], tile.1 as f32 / 256.0 + l.shift[1]], ..l })
            .collect()
    };
    let lanes = splitter_tiles(0, 0, 0);
    let mut out = Vec::new();
    for lane in lanes {
        let mut straight = Vec::new();
        under.resolve(0, 0, &mut straight);
        out.extend(place(lane, straight));
    }
    let (sx, sy) = crate::belts::STEP[0];
    for lane in lanes {
        for (shape, sign) in [(BeltShape::Start, -1), (BeltShape::End, 1)] {
            let mut cap = Vec::new();
            under.resolve_cap(shape, 0, 0, &mut cap);
            out.extend(place((lane.0 + sign * sx * 256, lane.1 + sign * sy * 256), cap));
        }
    }
    out
}

/// Sort key for one sprite: pass (ground, shadows, supply areas, objects, display previews, ghost previews,
/// lights), render layer, row, column, and the layer's place in its entity.
pub type SortKey = (u8, RenderLayer, i64, i64, u16);

/// The sort key's pass and render layer of a body (an entity's own sprites), which its covers and ghosts sort
/// against (see `body_sort`).
pub type BodySort = (u8, RenderLayer);

/// The pass and render layer a body's main picture is drawn with, at `belt` (a belt's ends go to the endings
/// layer). Its pass is the ground when the layer is the ground's and the picture is not drawn over shadows,
/// else the objects'. A body with no picture (`None`) is an object.
pub fn body_sort(g: Option<&EntityGraphics>, belt: BeltShape) -> BodySort {
    let Some(g) = g else { return (OBJECT_PASS, RenderLayer::Object) };
    let render = match belt {
        BeltShape::Start | BeltShape::End => RenderLayer::TransportBeltEndings,
        _ => g.render_layer,
    };
    let ground = render <= RenderLayer::TransportBeltEndings;
    (if ground && !g.over_shadows { 0 } else { OBJECT_PASS }, render)
}

/// A pipe connection's picture to draw (see `fluid_layers`): its layers, the tile it leads to, whether it goes
/// behind the entity, and for a joined cover to a ghost, the ghost's sort key and whether the cover sorts just
/// before the ghost's row.
type FluidPicture = (Arc<Vec<Layer>>, [f64; 2], bool, Option<(BodySort, bool)>);

/// Which picture a cursor box is drawn with: the regular (yellow) one round the hovered entity, the
/// white one round what is related to it, the green one round an underground's partner, the blue one for
/// power, or the orange-red one round the ghosts a build would remove. The green copy box is round what an area
/// copy takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoxKind {
    Regular,
    Related,
    Pair,
    Power,
    /// The orange-red one round the ghosts a build would remove.
    NotAllowed,
    /// The copy box, round each thing an area copy or cut would take.
    Copy,
}

/// The pixels `[x, y, w, h]` of the largest corner's picture that a snap frame's dash is cut from: the top bar of
/// the top-left corner.
const SNAP_DASH: [u32; 4] = [16, 0, 36, 12];

/// Most dashes drawn on one side of a snap frame. A side with more dashes than this has none, so a huge grid doesn't
/// cost thousands of sprites a frame.
const SNAP_DASHES_PER_SIDE: i64 = 512;

/// A held inserter's markers, measured from the game (the data has none): drawn this far nearer the inserter
/// than its pickup and drop points, at this share of the sprite's size. The line is inset `HELD_MARK_INSET_LINE`
/// tiles from the pickup, the arrow `HELD_MARK_INSET_ARROW` tiles from the drop.
const HELD_MARK_INSET_LINE: f64 = 0.39;
const HELD_MARK_INSET_ARROW: f64 = 0.48;
const HELD_MARK_SIZE: f32 = 0.75;

/// The turn of an indication from `pickup` to `drop` (tiles): radians clockwise from north, so a
/// drop to the south is PI and one to the east PI / 2.
fn indication_angle(pickup: [f64; 2], drop: [f64; 2]) -> f32 {
    let (dx, dy) = (drop[0] - pickup[0], drop[1] - pickup[1]);
    dx.atan2(-dy) as f32
}

/// The picture under a pipe's window piece, by the piece's name (the key of `vertical_window_background` in
/// the pipe's pictures, or the horizontal one).
fn window_background(piece: Option<&str>) -> Option<&'static str> {
    match piece? {
        "straight_vertical_window" => Some("vertical_window_background"),
        "straight_horizontal_window" => Some("horizontal_window_background"),
        _ => None,
    }
}

/// How opaque the game draws the deconstruction mark: steady, the same at every zoom (measured, 0.61 to 0.65).
const DECONSTRUCTION_MARK_ALPHA: f32 = 0.65;

/// The side of an upgrade target's quality mark, in tiles (see `upgrade_quality_square`).
const UPGRADE_QUALITY_SIDE: f64 = 0.3;

/// The bottom left corner of an upgrade target's quality mark, from the entity's position, in tiles.
const UPGRADE_QUALITY_CORNER: [f64; 2] = [-0.34, -0.36];

/// The side of the target's item icon on an upgrade mark, in tiles.
const UPGRADE_ICON_SIDE: f64 = 0.5;

/// The row of the held preview's quality mark: after every sprite of the preview (their rows are the lowest, the
/// belts' `i64::MIN + 2` and the rest's the tiles), and before the collision marks and cursor boxes (`i64::MAX - 1`
/// and up). See `order_preview_mark`.
const PREVIEW_MARK_ROW: i64 = i64::MAX - 2;

/// The sort key's pass for shadows: between the ground (0) and the objects, and drawn into the
/// renderer's shadow buffer.
const SHADOW_PASS: u8 = 1;

/// The sort key's pass for pole supply areas: after the shadows and before the objects, blended
/// in display values (see `SPRITE_AREA`).
const AREA_PASS: u8 = 2;

/// The sort key's pass for objects (and the boxes and marks drawn with them, and the placed ghosts, which
/// sort among them by row and column).
const OBJECT_PASS: u8 = 3;

/// The sort key's pass for display previews (the out-of-reach preview): after the objects and before
/// the ghost previews, blended in display values (see `SPRITE_DISPLAY`).
const DISPLAY_PASS: u8 = 4;

/// The sort key's pass for ghost previews (build previews): after the display previews and before the
/// lights, drawn into the renderer's ghost buffer and laid over the frame once.
const GHOST_PASS: u8 = 5;

/// The sort key's pass for lights: after everything else, and drawn into the renderer's light
/// buffer (night only).
const LIGHT_PASS: u8 = 6;

/// How opaque a supply area is: measured in the game's window (2026-12-10, a display-value blend of the
/// radius picture over the ground fits all three channels at 0.27-0.28). The data has no value for it.
const SUPPLY_AREA_ALPHA: f32 = 0.275;

/// A held pole's own supply area's alpha: measured in the game window (fit from two grounds).
const HELD_AREA_ALPHA: f32 = 0.8;

/// How dark an item's shadow on the ground is: its picture in black at this strength. Measured in the game
/// (2026-12-24, the best of 108 fits over strengths 0.4 to 0.6 for a gear, a circuit and uranium).
const GROUND_SHADOW_ALPHA: f32 = 0.5;

/// How far an item's shadow on the ground lies right of and below the item, in tiles, on each axis. Measured in
/// the game with the alpha above (the best of offsets 0 to 5 pixels).
const GROUND_SHADOW_SHIFT: f64 = 1.0 / 32.0;

/// Which pipe connections an entity draws: their pictures and covers (and, for a preview, a flow
/// arrow at each). Pipe connections are only drawn where the entity's fluid boxes have them.
#[derive(Clone, Copy, Default)]
pub enum Fluid<'a> {
    /// Nothing: no pipe connections are drawn (plain pipes and the like).
    #[default]
    None,
    /// A build preview: every normal connection, joined or not (but no cover or arrow where the
    /// connection hides its info). `mirror`: flipped, so its connections are mirrored before they turn.
    /// `arrows`: its flow arrows are drawn too (not for a copy's things in the blueprint window's preview).
    Preview { mirror: bool, arrows: bool },
    /// A placed entity: its joined connections (`joined`) get the picture, its open ones (`open`) the
    /// picture and the cover. Both are offsets of the neighbouring tile from the entity (1/256 tiles).
    /// `mirror`: as for `Preview`.
    World { joined: &'a [[i64; 2]], open: &'a [[i64; 2]], mirror: bool },
}

/// The extra pictures of a wall or gate, from its neighbours (see `joints`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallExtras {
    /// A wall's joined gates, as N/E/S/W bits: each gate's connection patch and diode go on the wall.
    pub gates: u8,
    /// The wall is the top right of a 2x2 block of walls, so the block's filling is drawn.
    pub filling: bool,
    /// A vertical gate with a wall to its south: the gate draws its own patch over itself.
    pub patch: bool,
    /// Of the sides in `gates`, those whose gate is fully open: their lamp is green, not red.
    pub open: u8,
}

/// One entity to draw: prototype name, position in 1/256 tiles, direction, variation.
pub struct Placed<'a> {
    pub name: &'a str,
    pub x: i64,
    pub y: i64,
    pub dir16: u8,
    pub variation: u32,
    /// Trees: the game's colour index (0-based), which picks the leaf tint over `variation`.
    pub tree_colour: Option<u32>,
    /// Resources: the amount left in them, which picks the picture's stage (see `resource_stage`).
    pub amount: Option<u32>,
    /// Underground belts: the output end's picture (see `Selector::belt_output`).
    pub belt_output: bool,
    /// Splitters: their belts run under the two tiles across their direction (see `splitter_tiles`).
    pub splitter: bool,
    /// Underground belts: their belt shows only on the open half of the tile (see `half_belt`).
    pub underground: bool,
    /// Transport belts: the piece, from the neighbours (see `belts`).
    pub belt: BeltShape,
    /// Transport belts, and the belts under splitters, undergrounds and loaders: the animation frame
    /// (see `Selector::frame`); 0 for other things.
    pub frame: u32,
    /// A lit lamp (`lighting::lamp_light`).
    pub lit: Option<LitLamp>,
    /// A machine with a working state, and how it looks now (`machines::MachineClocks`).
    pub machine: Option<MachineLook>,
    /// A machine's status from the bridge (`u.ss`: 0 working, 1 idle, 2 no power, ...), for its
    /// status lights (MV1).
    pub status: Option<u8>,
    /// The modules in a machine's slots, in slot order (None: an empty slot), for its module
    /// visualisations (MV1).
    pub modules: &'a [Option<unleashed_assets::ModuleLook>],
    /// A radar's dish orientation, in 1/65536 turns (RD1).
    pub orientation: Option<u16>,
    /// An inserter's hand, where the bridge's events put it (IH1); None: resting over its pickup.
    pub hand: Option<crate::inserters::HandLook>,
    /// The name of the item an inserter's hand holds (IH1).
    pub held_item: Option<&'a str>,
    /// Movers and the player: pose, frame and orientation (MW2).
    pub mover: Option<crate::movers::MoverLook>,
    /// Some: a ghost or build preview: shadows, lights and additive glow are left out and each
    /// sprite's tint is multiplied by this.
    pub tint: Option<[f32; 4]>,
    /// Some: every sprite goes on this render layer instead of its own.
    pub layer: Option<RenderLayer>,
    /// Drawn as a ghost (with `tint` as its colour): a placed ghost, or a preview (see `ghost_placed`).
    pub ghost: bool,
    /// The pipe connections to draw (see `Fluid`).
    pub fluid: Fluid<'a>,
    /// The named piece of the picture (a pipe's `straight_vertical`, a gate's `vertical_animation`), from
    /// its neighbours (see `game::joint_looks`); None: the usual pick.
    pub piece: Option<&'static str>,
    /// A wall's and a gate's extra pictures (see `WallExtras`).
    pub wall: WallExtras,
    /// A reactor's joined heat connections, as bit i - 1 for connection i (see `Entity::heat_joined`). Some for a
    /// real reactor or a ghost of one; None elsewhere, and for a held preview, which draws no patches.
    pub heat_joined: Option<u32>,
    /// The joined pipe connections that lead to a ghost, as offsets of the neighbouring tile in 1/256 tiles
    /// (see `game::cover_ends`). Such a cover is drawn with the ghost, under it or over it by its side.
    /// Empty for ghosts, previews and everything else.
    pub ghost_ends: &'a [([i64; 2], BodySort)],
}

/// A wire to draw, in tiles: the ends of the wire, and of its shadow.
pub struct WireEnds {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub shadow_a: [f64; 2],
    pub shadow_b: [f64; 2],
}

impl Graphics {
    /// Graphics read from `install`, with the words in `language`.
    pub fn new(install: Install, language: String) -> Self {
        let install = Arc::new(install);
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
        Self {
            loader: SpriteLoader::new(install.clone(), workers),
            install,
            language,
            loading: None,
            mods: None,
            db: None,
            night: false,
            night_lut_ok: false,
            regions: HashMap::new(),
            resolved: HashMap::new(),
            resolved_lights: HashMap::new(),
            fluid_pictures: HashMap::new(),
            extra_pictures: HashMap::new(),
            item_layers: HashMap::new(),
            last_drawn: HashMap::new(),
            water_effects: Vec::new(),
        }
    }

    /// Makes sure the graphics match the running game's mods (from the bridge's welcome).
    pub fn prepare(&mut self, mods: &BTreeMap<String, String>) {
        if self.mods.as_ref() == Some(mods) {
            return;
        }
        self.mods = Some(mods.clone());
        self.db = None;
        self.night_lut_ok = false;
        self.resolved.clear();
        self.resolved_lights.clear();
        self.fluid_pictures.clear();
        self.extra_pictures.clear();
        self.item_layers.clear();
        let install = self.install.clone();
        let language = self.language.clone();
        let mods = mods.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("graphics-db".into())
            .spawn(move || {
                let result = (|| {
                    let started = std::time::Instant::now();
                    let dump = unleashed_assets::ensure_dump(&install, &mods)?;
                    let mut db = GraphicsDb::from_dump(&unleashed_assets::load_dump(&dump)?);
                    // The names are a warning when they can't be made: the prototype names are shown then.
                    let names = match unleashed_assets::ensure_words(&install, &mods, &language) {
                        Ok(path) => Some(path),
                        Err(e) => {
                            log::warn!("prototype names not made, the prototype names are shown: {e:#}");
                            None
                        }
                    };
                    db.words = unleashed_assets::Words::load(&install, &language, names.as_deref());
                    if let Some(file) = db.daytime_lut.as_ref().and_then(|l| l.night_file.clone()) {
                        match unleashed_assets::lighting::load_lut(&install, &file) {
                            Ok(img) => db.night_lut = Some(img),
                            Err(e) => log::warn!("night drawn grey: {e:#}"),
                        }
                    }
                    match db.wire_pictures.as_ref().map(|p| p.measure(&install)) {
                        Some(Ok(style)) => db.wires = Some(style),
                        Some(Err(e)) => log::warn!("wires not drawn: {e:#}"),
                        None => log::warn!("wires not drawn: no wire pictures in the data"),
                    }
                    let missing: usize = db.missing.values().map(Vec::len).sum();
                    log::info!(
                        "graphics: {} entity prototypes with pictures, {missing} without ({:.1}s)",
                        db.entities.len(),
                        started.elapsed().as_secs_f64()
                    );
                    Ok(db)
                })();
                let _ = tx.send(result);
            })
            .expect("starting the graphics thread");
        self.loading = Some(rx);
    }

    /// Takes in the database once it's ready, and sprite pixels as they're decoded.
    pub fn update(&mut self, renderer: &mut Renderer) {
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(db) => {
                    self.db = Some(db);
                    self.night_lut_ok = false;
                    if let Some(img) = self.db.as_ref().and_then(|db| db.night_lut.as_ref()) {
                        match renderer.set_night_lut(img.as_raw(), img.width(), img.height()) {
                            Ok(()) => self.night_lut_ok = true,
                            Err(e) => log::warn!("night drawn grey: {e:#}"),
                        }
                    }
                }
                Err(e) => log::error!("graphics unavailable, drawing boxes: {e:#}"),
            }
        }
        for loaded in self.loader.poll() {
            let region = match loaded.pixels {
                Ok(px) => match renderer.add_sprite(px.w, px.h, &px.rgba) {
                    Some(r) => Region::Ready(r),
                    None => {
                        log::warn!("{}: {}x{} doesn't fit the atlas", loaded.rect.file, px.w, px.h);
                        Region::Failed
                    }
                },
                Err(e) => {
                    log::warn!("sprite not loaded: {e:#}");
                    Region::Failed
                }
            };
            self.regions.insert(loaded.rect, region);
        }
    }

    /// Turns on the game's water shader in `renderer`: one pass for each plain water effect of the
    /// database (see `TileEffect::is_plain_water`), sorted by name, with the shader pair in the
    /// install. An effect without a readable noise texture is left out. Logs and leaves water as
    /// pictures when none is left.
    pub fn enable_water(&mut self, renderer: &mut Renderer) {
        self.water_effects.clear();
        let result = (|| -> anyhow::Result<Vec<String>> {
            let db = self.db.as_ref().context("no graphics database")?;
            let mut plain: Vec<(&String, &unleashed_assets::TileEffect)> =
                db.tile_effects.iter().filter(|(_, e)| e.is_plain_water()).collect();
            plain.sort_by(|a, b| a.0.cmp(b.0));
            // The noise images first, so that the effects can borrow them.
            let mut loaded = Vec::new();
            for (name, effect) in plain {
                let noise = (|| -> anyhow::Result<image::RgbaImage> {
                    let file = effect.noise_texture().context("no noise texture")?;
                    Ok(image::open(self.install.resolve(file)?)?.to_rgba8())
                })();
                match noise {
                    Ok(noise) => loaded.push((name.clone(), effect, noise)),
                    Err(e) => log::warn!("water effect {name} left out: {e:#}"),
                }
            }
            anyhow::ensure!(!loaded.is_empty(), "no water tile effect in the data");
            let shaders = unleashed_assets::shaders::GameShaders::new(&self.install)?;
            let (vert, frag) = shaders.pair("tiles-water-effect", "tiles-water-effect")?;
            let effects: Vec<unleashed_render::WaterEffect> = loaded
                .iter()
                .map(|(name, effect, noise)| unleashed_render::WaterEffect {
                    name,
                    uniforms: effect.uniforms(),
                    tick_scale: effect.tick_scale(),
                    noise: (noise.width(), noise.height(), noise.as_raw()),
                })
                .collect();
            renderer.enable_water(&vert, &frag, &effects)?;
            Ok(loaded.into_iter().map(|(name, _, _)| name).collect())
        })();
        match result {
            Ok(names) => {
                log::info!("water: the game's water shader ({})", names.join(", "));
                self.water_effects = names;
            }
            Err(e) => log::warn!("water drawn as pictures: {e:#}"),
        }
    }

    /// An entity's picture layers for a window (its default pose, direction and variation), cached. None when it has no
    /// graphics, or they are not read yet. A car's is its running pose: the default pose leaves out its turret. An
    /// inserter's picture has its arm (see `preview_arm`) over its platform; a splitter's (not a lane splitter's) has its belts under it (see
    /// `preview_splitter_belts`).
    pub fn entity_picture(&mut self, name: &str) -> Option<Vec<PictureLayer>> {
        let db = self.db.as_ref()?;
        let g = db.entities.get(name)?;
        let car = g.mover.as_ref().is_some_and(|m| m.kind == MoverKind::Car);
        let pose = if car { pose::RUNNING } else { Selector::default().pose };
        let selector = Selector { pose, dir16: platform_dir16(0, g.inserter.is_some()), ..Default::default() };
        let layers = Self::resolve_layers(db, &mut self.resolved, name, selector)?;
        let own = layers.iter().cloned().map(PictureLayer::from);
        if let Some(arm) = &g.inserter {
            let (shadows, pieces) = preview_arm(arm);
            return Some(shadows.into_iter().chain(own).chain(pieces).collect());
        }
        let splitter = db.building.entities.get(name).is_some_and(|b| b.kind == "splitter");
        match &g.belt_under {
            Some(under) if splitter => {
                Some(preview_splitter_belts(under).into_iter().map(PictureLayer::from).chain(own).collect())
            }
            _ => Some(own.collect()),
        }
    }

    /// A prototype's mover animations, if it has any (characters, units, cars).
    pub fn mover_anims(&self, name: &str) -> Option<Arc<unleashed_assets::MoverAnims>> {
        self.db.as_ref()?.entities.get(name)?.mover.clone()
    }

    /// The install the pictures are read from.
    pub fn install(&self) -> Arc<Install> {
        self.install.clone()
    }

    pub fn ready(&self) -> bool {
        self.db.is_some()
    }

    /// Whether the database's night colour table is with the renderer (so night can use it).
    pub fn has_night_lut(&self) -> bool {
        self.night_lut_ok
    }

    /// A picture's place in the atlas for terrain, asking the loader for it when it's new.
    pub fn tile_region(&mut self, rect: &SpriteRect) -> crate::terrain::TileRegion {
        use crate::terrain::TileRegion;
        match self.regions.get(rect) {
            Some(Region::Ready(r)) => TileRegion::Ready(*r),
            Some(Region::Requested) => TileRegion::Loading,
            Some(Region::Failed) => TileRegion::Failed,
            None => {
                self.regions.insert(rect.clone(), Region::Requested);
                self.loader.request(rect.clone());
                TileRegion::Loading
            }
        }
    }

    /// One tile of a floor preview: the floor `name`'s picture at world tile `tile`, tinted. It lies over the
    /// ground's decoratives and under the floors-layer entities, belts and buildings. Nothing when the picture
    /// is missing or not loaded yet.
    pub fn place_floor_tile(
        &mut self,
        name: &str,
        tile: [i64; 2],
        tint: [f32; 4],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let picture = self
            .db
            .as_ref()
            .and_then(|db| db.tiles.get(name))
            .and_then(|g| crate::terrain::one_tile_picture(g, tile[0], tile[1]));
        let Some(rect) = picture else { return };
        let crate::terrain::TileRegion::Ready(r) = self.tile_region(&rect) else { return };
        // Sorted after the layer's other rows, by column and then by row (its low bits).
        let key = (0, RenderLayer::Decorative, i64::MAX, tile[0], tile[1] as u16);
        let sprite = SpriteInstance {
            tile: [tile[0] as i32, tile[1] as i32],
            size: [1.0, 1.0],
            uv_min: r.uv_min,
            uv_max: r.uv_max,
            layer: r.layer,
            tint,
            ..Default::default()
        };
        out.push((key, sprite));
    }

    /// Sprites requested from the loader and not back yet.
    pub fn pending(&self) -> usize {
        self.regions.values().filter(|r| matches!(r, Region::Requested)).count()
    }

    /// An entity's layers for a selector (cached), taking the fields apart so a caller can hold the
    /// entity's graphics while resolving.
    fn resolve_layers(
        db: &GraphicsDb,
        resolved: &mut HashMap<(Arc<str>, Selector), Resolved>,
        name: &str,
        sel: Selector,
    ) -> Option<Arc<Vec<Layer>>> {
        let key = (Arc::<str>::from(name), sel);
        if let Some(l) = resolved.get(&key) {
            return l.clone();
        }
        let layers = db.entities.get(name).and_then(|g| {
            let mut out = Vec::new();
            g.resolve(sel, &mut out);
            out.retain(|l| l.kind != LayerKind::Light);
            (!out.is_empty()).then(|| Arc::new(out))
        });
        resolved.insert(key, layers.clone());
        layers
    }

    /// The layers drawn as light at night: `draw_as_light` and `draw_as_glow` ones, additive or not.
    fn light_layers(&mut self, name: &str, sel: Selector) -> Option<Arc<Vec<Layer>>> {
        let db = self.db.as_ref()?;
        let key = (Arc::<str>::from(name), sel);
        if let Some(l) = self.resolved_lights.get(&key) {
            return l.clone();
        }
        let layers = db.entities.get(name).and_then(|g| {
            let mut out = Vec::new();
            g.resolve(sel, &mut out);
            out.retain(|l| matches!(l.kind, LayerKind::Light | LayerKind::Glow));
            (!out.is_empty()).then(|| Arc::new(out))
        });
        self.resolved_lights.insert(key, layers.clone());
        layers
    }

    /// Adds an entity's sprites to `out`. Returns false when it has no drawable picture yet (the
    /// caller draws its box instead).
    /// Adds one picture's sprite (the region `rect`) centred on `centre` (tiles), `size` tiles,
    /// turned by `rotation`. False while its picture is loading (it's requested) or when it failed.
    #[allow(clippy::too_many_arguments)]
    fn push_layer(
        &mut self,
        rect: &SpriteRect,
        centre: (f64, f64),
        size: [f32; 2],
        rotation: f32,
        tint: [f32; 4],
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) -> bool {
        let region = match self.regions.get(rect) {
            Some(Region::Ready(r)) => *r,
            _ => {
                self.request(rect);
                return false;
            }
        };
        // From the pass, not the layer: some shadow pictures (inserter hands) aren't marked
        // `draw_as_shadow` in the data.
        let flags = match key.0 {
            SHADOW_PASS => SPRITE_SHADOW,
            AREA_PASS => SPRITE_AREA,
            LIGHT_PASS => SPRITE_LIGHT,
            _ => 0,
        };
        // North-west corner half a size back from the centre.
        let cx = centre.0 - size[0] as f64 / 2.0;
        let cy = centre.1 - size[1] as f64 / 2.0;
        let (tx, ty) = (cx.floor(), cy.floor());
        out.push((
            key,
            SpriteInstance {
                tile: [tx as i32, ty as i32],
                offset: [(cx - tx) as f32, (cy - ty) as f32],
                size,
                uv_min: region.uv_min,
                uv_max: region.uv_max,
                layer: region.layer,
                flags,
                tint,
                rotation,
                ..Default::default()
            },
        ));
        true
    }

    /// Asks the loader for a picture the first time it's needed. Does nothing once it's requested.
    fn request(&mut self, rect: &SpriteRect) {
        if !self.regions.contains_key(rect) {
            self.regions.insert(rect.clone(), Region::Requested);
            self.loader.request(rect.clone());
        }
    }

    /// Whether a picture is in the atlas and can be drawn.
    fn is_ready(&self, rect: &SpriteRect) -> bool {
        matches!(self.regions.get(rect), Some(Region::Ready(_)))
    }

    /// Adds one layer's sprite at the frame `progress` reaches (see `Layer::rect_at`). While that
    /// frame's picture is still loading, its first frame instead, and then the picture drawn last
    /// for `last` (an entity layer's key), so animations and belts don't blink while their frames
    /// load. The picture drawn is stored under `last`.
    #[allow(clippy::too_many_arguments)]
    fn push_frame(
        &mut self,
        layer: &Layer,
        progress: f64,
        centre: (f64, f64),
        size: [f32; 2],
        tint: [f32; 4],
        key: SortKey,
        last: Option<(i64, i64, u16)>,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) -> bool {
        let rect = layer.rect_at(progress);
        // An animated layer's frames are all asked for together, the first time it's needed.
        if let Some(anim) = &layer.anim
            && !self.regions.contains_key(&layer.rect)
        {
            for f in &anim.frames {
                self.request(f);
            }
        }
        // The first frame is only asked for while the frame isn't ready.
        self.request(rect);
        if !self.is_ready(rect) {
            self.request(&layer.rect);
        }
        let kept = last.and_then(|k| self.last_drawn.get(&k));
        let kept_size = kept.map(|(_, s, _)| *s);
        let Some(chosen) = pick_rect(rect, &layer.rect, kept.map(|(r, _, _)| r), |r| self.is_ready(r)).cloned() else {
            return false;
        };
        // A kept picture is drawn at the size and with the mirroring it had; a picture of this layer
        // with this layer's.
        let from_kept = chosen != *rect && chosen != layer.rect;
        let drawn_size = match kept_size {
            Some(s) if from_kept => s,
            _ => size,
        };
        let mirrored = match kept {
            Some((_, _, m)) if from_kept => *m,
            _ => layer.mirrored,
        };
        let pushed = self.push_layer(&chosen, centre, drawn_size, 0.0, tint, key, out);
        if pushed {
            mark_additive(layer, out);
            // A mirrored picture shows left to right: the sprite's u range is swapped.
            if mirrored && let Some((_, sprite)) = out.last_mut() {
                std::mem::swap(&mut sprite.uv_min[0], &mut sprite.uv_max[0]);
            }
            // Stored only when it changed: most layers draw the same picture frame after frame.
            if let Some(k) = last
                && self.last_drawn.get(&k).map(|(r, _, m)| (r, *m)) != Some((&chosen, mirrored))
            {
                if self.last_drawn.len() > LAST_DRAWN_LIMIT {
                    self.last_drawn.clear();
                }
                self.last_drawn.insert(k, (chosen, drawn_size, mirrored));
            }
        }
        pushed
    }

    /// Draws one entity into `out`. Ghosts and build previews (`tint`, `layer`) are turned into
    /// tinted pictures on their layer (see `tint_placed`), and a `ghost` is blended as a ghost
    /// (see `ghost_placed`). False when nothing could be drawn yet.
    pub fn place(&mut self, e: &Placed, out: &mut Vec<(SortKey, SpriteInstance)>) -> bool {
        let start = out.len();
        let drawn = self.place_inner(e, out);
        match (e.tint, e.layer) {
            // A build preview always has a layer (the hand's); a placed ghost has none.
            _ if e.ghost => ghost_placed(out, start, e.tint.unwrap_or([1.0; 4]), e.layer, e.layer.is_some()),
            // A build preview keeps its shadows, as the game draws a held entity's; a ghost does not.
            (Some(tint), layer) => tint_placed(out, start, tint, layer, layer.is_some()),
            (None, Some(layer)) => {
                for (key, _) in &mut out[start..] {
                    key.1 = layer;
                }
            }
            (None, None) => {}
        }
        // A preview's flow arrows come after its tint: they stay their own colour.
        if matches!(e.fluid, Fluid::Preview { arrows: true, .. }) {
            self.place_fluid_arrows(e, out);
        }
        drawn
    }

    /// The layers of a wall's or gate's extra picture `which` (`gate_patch`, `diode`, `filling` or `wall_patch`,
    /// the fields of `EntityGraphics`) for `sel`. Cached by (name, which, selector). None when the prototype
    /// has no such picture or it resolves to nothing.
    fn extra_layers(&mut self, name: &str, which: &'static str, sel: Selector) -> Option<Arc<Vec<Layer>>> {
        let key: ExtraKey = (Arc::<str>::from(name), which, sel);
        if let Some(layers) = self.extra_pictures.get(&key) {
            return Some(layers.clone());
        }
        let g = self.db.as_ref()?.entities.get(name)?;
        let value = match which {
            "gate_patch" => g.gate_patch.as_ref(),
            "diode" => g.diode.as_ref(),
            "filling" => g.filling.as_ref(),
            "window" => g.window.as_ref().map(|w| &w.0),
            "diode_green" => g.diode_green.as_ref(),
            _ => g.wall_patch.as_ref(),
        }?;
        let mut out = Vec::new();
        unleashed_assets::graphics::resolve(value, sel, &mut out);
        if out.is_empty() {
            return None;
        }
        let layers = Arc::new(out);
        self.extra_pictures.insert(key, layers.clone());
        Some(layers)
    }

    /// The pipe pictures and covers of `e`'s connections to draw (see `Fluid`), each as its layers, the
    /// centre (tiles) they sit on (the neighbouring tile the connection leads to, as the game draws them),
    /// and whether they go behind the entity: a cover, or a picture with a negative draw order (see
    /// `FluidConn::draw_orders`). A joined cover to a ghost also has the ghost's sort key, and whether it sorts just
    /// before the ghost's row (a ghost to the south or east). Resolved layers are cached (see `fluid_pictures`).
    /// Owned, so the caller can draw them with `&mut self`.
    fn fluid_layers(&mut self, e: &Placed) -> Vec<FluidPicture> {
        let (mirror, world) = match e.fluid {
            Fluid::None => return Vec::new(),
            Fluid::Preview { mirror, .. } => (mirror, None),
            Fluid::World { joined, open, mirror } => (mirror, Some((joined, open))),
        };
        let Some(db) = self.db.as_ref() else { return Vec::new() };
        let Some(boxes) = db.fluid.by_name.get(e.name) else { return Vec::new() };
        // The game shuts these boxes off until a recipe needs fluid, and the hand holds no recipe, so a
        // preview draws no pipes and no arrows (see `place_fluid_arrows`).
        if world.is_none() && boxes.off_without_recipe {
            return Vec::new();
        }
        let (ex, ey) = (e.x as f64 / 256.0, e.y as f64 / 256.0);
        // The connections to draw: (index, the way its pipe leads, the tile it leads to, its cover too).
        let mut wanted = Vec::new();
        for (i, c) in boxes.conns.iter().enumerate().filter(|(_, c)| !c.underground) {
            let (_, next, d) = fluid::placed(c, [ex, ey], e.dir16, mirror);
            // The neighbouring tile as the bridge measures it: its offset from the entity, in 1/256 tiles.
            let offset = [((next[0] - ex) * 256.0).round() as i64, ((next[1] - ey) * 256.0).round() as i64];
            // A preview shows its cover unless the connection hides its info. A joined one to a ghost shows it too.
            let ghost = e.ghost_ends.iter().find(|(o, _)| *o == offset).map(|(_, sort)| *sort);
            let cover = match world {
                None => !c.hide_info,
                Some(_) if ghost.is_some() => true,
                Some((_, open)) if open.contains(&offset) => true,
                Some((joined, _)) if joined.contains(&offset) => false,
                Some(_) => continue,
            };
            wanted.push((i, d, next, cover, ghost));
        }
        let name: Arc<str> = Arc::from(e.name);
        let mut out = Vec::new();
        for (i, d, next, cover, ghost) in wanted {
            for is_cover in [false, true].into_iter().filter(|&is_cover| !is_cover || cover) {
                let key = (name.clone(), i, is_cover, d);
                let layers = match self.fluid_pictures.get(&key) {
                    Some(layers) => layers.clone(),
                    None => {
                        let layers = Arc::new(boxes.conns[i].layers(is_cover, d));
                        self.fluid_pictures.insert(key, layers.clone());
                        layers
                    }
                };
                let behind = is_cover || boxes.conns[i].draw_orders[crate::belts::dir4(d) as usize] < 0;
                // A cover to a ghost takes the ghost's sort key; one that leads east or south (d 4 or 8) also sorts
                // just before the ghost's row.
                let to_ghost = if is_cover { ghost.map(|sort| (sort, d == 4 || d == 8)) } else { None };
                out.push((layers, next, behind, to_ghost));
            }
        }
        out
    }

    /// Adds a flow arrow for each normal connection of a preview (`Fluid::Preview`) that doesn't hide its
    /// info: at the midpoint of its tile and the neighbouring one, turned the way fluid may flow. An
    /// input's arrow points back (one way), an output's forward, and an input and output's is the
    /// two-way arrow. Untinted, on the air layer. The arrow is in the object pass, not the ghost pass:
    /// the ghost buffer is laid over the frame translucent and would grey it, and the game keeps it blue.
    fn place_fluid_arrows(&mut self, e: &Placed, out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Fluid::Preview { mirror, .. } = e.fluid else { return };
        let Some(db) = self.db.as_ref() else { return };
        let Some(boxes) = db.fluid.by_name.get(e.name) else { return };
        // The game shuts these boxes off until a recipe needs fluid, and the hand holds no recipe, so there
        // are no connections to show (captured 2026-12-12).
        if boxes.off_without_recipe {
            return;
        }
        let (ex, ey) = (e.x as f64 / 256.0, e.y as f64 / 256.0);
        let mut arrows: Vec<(Layer, [f64; 2], u8)> = Vec::new();
        for c in boxes.conns.iter().filter(|c| !c.underground && !c.hide_arrow) {
            let (tile, next, d) = fluid::placed(c, [ex, ey], e.dir16, mirror);
            let (layer, turn) = match c.flow {
                Flow::Input => (db.fluid_arrow.as_ref(), d + 8),
                Flow::Output => (db.fluid_arrow.as_ref(), d),
                Flow::InputOutput => (db.fluid_arrow_both.as_ref(), d),
            };
            let Some(layer) = layer else { continue };
            let mid = [(tile[0] + next[0]) / 2.0, (tile[1] + next[1]) / 2.0];
            arrows.push((layer.clone(), mid, turn));
        }
        for (i, (layer, mid, turn)) in arrows.into_iter().enumerate() {
            let centre = (mid[0] + layer.shift[0] as f64, mid[1] + layer.shift[1] as f64);
            let rotation = f32::from(turn) * std::f32::consts::PI / 8.0;
            let key = (OBJECT_PASS, RenderLayer::AirObject, e.y, e.x, 400 + i as u16);
            self.push_layer(&layer.rect, centre, layer.size_tiles(), rotation, layer.tint, key, out);
        }
    }

    /// A cap on the belt under `name` (a splitter or underground): `shape` Start or End, drawn on the
    /// tile behind (Start) or ahead (End) of the lane at `lane` (1/256 tiles), as `shape_belt` places a
    /// transport belt's caps, on `TransportBeltEndings`. With `tint`, it is tinted (and a ghost with `ghost`,
    /// a build preview with `preview`) as `place` does.
    #[allow(clippy::too_many_arguments)]
    pub fn place_under_cap(
        &mut self,
        name: &str,
        lane: (i64, i64),
        dir16: u8,
        shape: BeltShape,
        frame: u32,
        tint: Option<[f32; 4]>,
        ghost: bool,
        preview: bool,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        // The cap's layers, resolved while the database is borrowed.
        let mut layers = Vec::new();
        let Some(under) = self.db.as_ref().and_then(|db| db.entities.get(name)).and_then(|g| g.belt_under.as_ref())
        else {
            return;
        };
        under.resolve_cap(shape, dir16, frame, &mut layers);
        // The tile behind (Start) or ahead (End) of the lane, in 1/256 tiles.
        let (sx, sy) = crate::belts::STEP[crate::belts::dir4(dir16) as usize];
        let sign = if shape == BeltShape::End { 1 } else { -1 };
        let tile = (lane.0 + sign * sx * 256, lane.1 + sign * sy * 256);
        let first = out.len();
        for (i, layer) in layers.iter().enumerate() {
            let centre = (tile.0 as f64 / 256.0 + layer.shift[0] as f64, tile.1 as f64 / 256.0 + layer.shift[1] as f64);
            let key = (0, RenderLayer::TransportBeltEndings, tile.1, tile.0, i as u16);
            self.push_frame(layer, 0.0, centre, layer.size_tiles(), layer.tint, key, None, out);
        }
        if ghost {
            ghost_placed(out, first, tint.unwrap_or([1.0; 4]), None, preview);
        } else if let Some(tint) = tint {
            tint_placed(out, first, tint, preview.then_some(RenderLayer::AirObject), false);
        }
    }

    fn place_inner(&mut self, e: &Placed, out: &mut Vec<(SortKey, SpriteInstance)>) -> bool {
        // A resource's stage, when its prototype gives the stage counts and the bridge the amount.
        let stage = e.amount.and_then(|amount| {
            let counts = &self.db.as_ref()?.entities.get(e.name)?.stage_counts;
            (!counts.is_empty()).then(|| resource_stage(amount, counts))
        });
        let Some(db) = self.db.as_ref() else { return false };
        let Some(g) = db.entities.get(e.name) else { return false };
        let sel = Selector {
            // (A mover's picture follows its orientation; its dir16 would only split the cache.)
            dir16: if e.mover.is_some() { 0 } else { platform_dir16(e.dir16, g.inserter.is_some()) },
            variation: e.variation,
            frame: e.frame,
            belt: e.belt,
            orientation: e.mover.map_or(e.orientation, |m| Some(m.orientation)),
            belt_output: e.belt_output,
            stage,
            pose: e.mover.map_or(0, |m| m.pose),
            piece: e.piece,
        };
        let Some(layers) = Self::resolve_layers(db, &mut self.resolved, e.name, sel) else { return false };
        // A pipe's window background, from the same pictures as its piece (only when the prototype has one). It
        // is drawn under the piece (see the loop below), on the piece's pass and layer.
        let window = window_background(e.piece).filter(|key| g.source.get(*key).is_some());
        let window_layers = window.and_then(|key| {
            Self::resolve_layers(db, &mut self.resolved, e.name, Selector { piece: Some(key), ..Default::default() })
        });
        let (body_pass, render_layer) = body_sort(Some(g), e.belt);
        // A tree's leaf colour: the game's own colour index when the bridge sent one, else chosen per tree
        // like its variation.
        let leaf_tint =
            (!g.colors.is_empty()).then(|| g.colors[tree_colour_index(e.variation, e.tree_colour, g.colors.len())]);
        let ground = render_layer <= RenderLayer::TransportBeltEndings;
        let arm = g.inserter.clone();
        let tank_window = g.window.as_ref().map(|w| w.1);
        // A reactor's heat patches, with its joined connections, drawn after its lower layer (see the loop below).
        let lower_layers = g.lower_layers;
        let lower_on_ground = g.lower_on_ground;
        let heat = e.heat_joined.filter(|_| !g.heat_patches.is_empty()).map(|joined| (joined, g.heat_patches.clone()));
        let lamp = g.lamp.clone();
        let working = g.working.clone();
        // The belt under a splitter, underground belt or loader: its straight piece, drawn at the entity's
        // tile(s) on the ground pass (its layers are resolved here, while `g` is borrowed).
        let mut under = Vec::new();
        if let Some(b) = &g.belt_under {
            b.resolve(e.dir16, e.frame, &mut under);
        }
        let progress = e.machine.map_or(0.0, |m| m.progress);
        // An inserter's reach: its longest pickup or drop distance, in tiles (turning doesn't change it).
        let reach = arm
            .as_ref()
            .map_or(0.0, |a| [a.pickup, a.drop].iter().map(|p| (p[0] as f64).hypot(p[1] as f64)).fold(0.0, f64::max));
        let d = crate::belts::dir4(e.dir16) as usize;
        // A state's own pictures replace the main ones (and their night light) while it lasts.
        let replaced = match (&working, e.machine) {
            (Some(w), Some(m)) => w.replace.iter().find(|(state, _)| *state == m.state).map(|(_, dirs)| &dirs[d]),
            _ => None,
        }
        .filter(|list| !list.is_empty());
        let (layers, night_lights) = match replaced {
            Some(list) => (
                Arc::new(list.iter().filter(|l| l.kind != LayerKind::Light).cloned().collect()),
                self.night.then(|| {
                    Arc::new(
                        list.iter().filter(|l| matches!(l.kind, LayerKind::Light | LayerKind::Glow)).cloned().collect(),
                    )
                }),
            ),
            None => (layers, if self.night { self.light_layers(e.name, sel) } else { None }),
        };
        let pass = |shadow: bool| if shadow { SHADOW_PASS } else { body_pass };
        let (ex, ey) = (e.x as f64 / 256.0, e.y as f64 / 256.0);
        let mut drawn = false;
        let tiles = if e.splitter { splitter_tiles(e.x, e.y, e.dir16).to_vec() } else { vec![(e.x, e.y)] };
        for &(tx, ty) in tiles.iter().filter(|_| !under.is_empty()) {
            for (i, layer) in under.iter().enumerate() {
                let centre = (tx as f64 / 256.0 + layer.shift[0] as f64, ty as f64 / 256.0 + layer.shift[1] as f64);
                let key = (0, RenderLayer::TransportBelt, ty, tx, i as u16);
                let first = out.len();
                drawn |= self.push_frame(layer, 0.0, centre, layer.size_tiles(), layer.tint, key, None, out);
                // An underground's hood covers the tile's far half: the entrance keeps the back half
                // of its belt, the exit the front half.
                if e.underground {
                    for (_, inst) in &mut out[first..] {
                        half_belt(inst, crate::belts::dir4(e.dir16), e.belt_output);
                    }
                }
            }
        }
        // The pipe's window background goes under its piece (see `window_layers`).
        for layer in window_layers.iter().flat_map(|l| l.iter()) {
            let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
            let key = (pass(layer.kind == LayerKind::Shadow), layer.render_layer.unwrap_or(render_layer), e.y, e.x, 0);
            drawn |= self.push_frame(layer, 0.0, centre, layer.size_tiles(), layer.tint, key, None, out);
        }
        // A storage tank's window background, under its picture (see `EntityGraphics::window`): the centre of
        // its window box from the tank's position, on the same pass and layer as the pipe's background.
        if let Some([wx, wy]) = tank_window
            && let Some(list) = self.extra_layers(e.name, "window", Selector::default())
        {
            for layer in list.iter() {
                let centre = (ex + wx as f64 + layer.shift[0] as f64, ey + wy as f64 + layer.shift[1] as f64);
                let key =
                    (pass(layer.kind == LayerKind::Shadow), layer.render_layer.unwrap_or(render_layer), e.y, e.x, 0);
                drawn |= self.push_frame(layer, 0.0, centre, layer.size_tiles(), layer.tint, key, None, out);
            }
        }
        for (i, layer) in layers.iter().enumerate() {
            // A reactor's heat patches come after its lower layer and before its body. Each sits on its
            // connection's tile; a joined connection's bit picks its joined patch, else the open one.
            if i == lower_layers
                && let Some((joined, patches)) = &heat
            {
                for (j, patch) in patches.iter().enumerate() {
                    let list = if (joined >> j) & 1 == 1 { &patch.joined } else { &patch.open };
                    for patch_layer in list {
                        let centre = (
                            ex + patch.at[0] as f64 + patch_layer.shift[0] as f64,
                            ey + patch.at[1] as f64 + patch_layer.shift[1] as f64,
                        );
                        let key = (
                            pass(false),
                            patch_layer.render_layer.unwrap_or(render_layer),
                            e.y,
                            e.x,
                            lower_layers.saturating_sub(1) as u16,
                        );
                        drawn |= self.push_frame(
                            patch_layer,
                            0.0,
                            centre,
                            patch_layer.size_tiles(),
                            patch_layer.tint,
                            key,
                            None,
                            out,
                        );
                    }
                }
            }
            let shadow = layer.kind == LayerKind::Shadow;
            let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
            let tint = match leaf_tint {
                Some(c) if layer.leaves => std::array::from_fn(|k| layer.tint[k] * c[k]),
                // A ghost (placed, or a preview drawn as one) keeps the tint of before; the others take the new.
                _ if layer.runtime_tint && e.ghost => ghost_runtime_tint(layer.tint),
                _ if layer.runtime_tint => runtime_tint(layer.tint),
                _ => layer.tint,
            };
            // A cliff's lower layers are on the ground, under every shadow (the cliff's own shadow darkens them)
            // and under the belts (the game draws a belt over a cliff's rubble), so they use the floor layer.
            let on_ground = lower_on_ground && i < lower_layers && !shadow;
            let key = if on_ground {
                (0, RenderLayer::Floor, e.y, e.x, i as u16)
            } else {
                (pass(shadow), layer.render_layer.unwrap_or(render_layer), e.y, e.x, i as u16)
            };
            // Keyed by place; a mover's key is its unit instead, so it stays put as it moves (and can't
            // clash with a placed entity: `i64::MIN` is never a y).
            let last = match e.mover {
                Some(m) if m.unit != 0 => Some((m.unit as i64, i64::MIN, i as u16)),
                Some(_) => None,
                None => Some((e.x, e.y, i as u16)),
            };
            // A mover's frame is its walk cycle's, at this layer's speed.
            let layer_at = match e.mover {
                Some(m) => crate::movers::layer_progress(&m, layer.anim.as_ref().map_or(1.0, |a| a.speed)),
                None => progress,
            };
            drawn |= self.push_frame(layer, layer_at, centre, layer.size_tiles(), tint, key, last, out);
        }
        // A wall's extras (see `game::joint_looks`): a joined gate's patch and diode on the wall, the block's
        // filling half a tile west, and a gate's patch over the gate. In the entity's pass and layer, from
        // sub-key 200 up, in this order.
        let mut extras: Vec<ExtraLayers> = Vec::new();
        for side in 0..4u8 {
            if e.wall.gates & (1 << side) == 0 {
                continue;
            }
            // One frame per side: the gate's side is the picture's direction.
            let sel = Selector { dir16: side * 4, ..Default::default() };
            // A fully open gate on this side lights the green lamp.
            let lamp = if e.wall.open & (1 << side) != 0 { "diode_green" } else { "diode" };
            for which in ["gate_patch", lamp] {
                if let Some(l) = self.extra_layers(e.name, which, sel) {
                    extras.push((l, (ex, ey)));
                }
            }
        }
        if e.wall.filling
            && let Some(l) =
                self.extra_layers(e.name, "filling", Selector { variation: e.variation, ..Default::default() })
        {
            extras.push((l, (ex - 0.5, ey)));
        }
        if e.wall.patch
            && let Some(l) = self.extra_layers(e.name, "wall_patch", Selector::default())
        {
            extras.push((l, (ex, ey)));
        }
        let mut extra_key = 200u16;
        for (list, (cx, cy)) in &extras {
            for layer in list.iter() {
                let centre = (cx + layer.shift[0] as f64, cy + layer.shift[1] as f64);
                let key = (
                    pass(layer.kind == LayerKind::Shadow),
                    layer.render_layer.unwrap_or(render_layer),
                    e.y,
                    e.x,
                    extra_key,
                );
                extra_key += 1;
                // A gate's patch is animated with the gate (see `progress`); the others are single pictures.
                drawn |= self.push_frame(layer, progress, centre, layer.size_tiles(), layer.tint, key, None, out);
            }
        }
        // An inserter's arm: its hand where the bridge's events put it (`e.hand`), else resting over its
        // pickup position.
        if let Some(arm) = arm {
            let [px, py] = arm.pickup;
            let (px, py) = match crate::belts::dir4(e.dir16) {
                0 => (px, py),
                1 => (-py, px),
                2 => (-px, -py),
                _ => (py, -px),
            };
            // A hand holding something shows its closed picture.
            let holding = e.hand.is_some_and(|h| h.held.is_some());
            let n = layers.len() as u16;
            // The arm stands over everything around it, whatever layer its platform is on.
            let arm_pass = |shadow: bool| if shadow { SHADOW_PASS } else { OBJECT_PASS };
            let render_layer = RenderLayer::Object;
            for (k, shadow) in [false, true].into_iter().enumerate() {
                let (hx, hy) = match e.hand {
                    Some(h) => (h.pos[0], h.pos[1]),
                    None => (ex + px as f64, ey + py as f64),
                };
                // The closed hand falls back to the open one's pictures where the prototype has none.
                let (arm_layer, hand_layer) = if shadow {
                    let closed = arm.hand_closed_shadow.as_ref().filter(|_| holding);
                    (arm.hand_base_shadow.as_ref(), closed.or(arm.hand_open_shadow.as_ref()))
                } else {
                    (Some(&arm.hand_base), Some(if holding { &arm.hand_closed } else { &arm.hand_open }))
                };
                // Shadows lie on the ground, with a straight arm. Otherwise the arm has an elbow, raised
                // above the ground (screen points, the height drawn as an upward offset).
                let (base, elbow, hand) = if shadow {
                    ((ex, ey), None, (hx, hy))
                } else {
                    let lift = e.hand.map_or(0.0, |h| h.lift) * ARM_HAND_LIFT;
                    let p = arm_points((ex, ey), ARM_BASE_HEIGHT, (hx, hy), ARM_HAND_HEIGHT + lift, reach);
                    (p.base, Some(p.elbow), p.hand)
                };
                if let Some(l) = arm_layer {
                    // The base's picture runs from the base to the elbow (or to the hand, when straight).
                    let (mid, length, rotation) = segment(base, elbow.unwrap_or(hand));
                    let key = (arm_pass(shadow), render_layer, e.y, e.x, n + 2 * k as u16);
                    self.push_layer(&l.rect, mid, [l.size_tiles()[0], length], rotation, l.tint, key, out);
                }
                if let Some(l) = hand_layer {
                    let key = (arm_pass(shadow), render_layer, e.y, e.x, n + 2 * k as u16 + 1);
                    if shadow {
                        // The shadow's hand keeps its own length: its tip is at the hand and the rest hangs back.
                        let (vx, vy) = (hand.0 - base.0, hand.1 - base.1);
                        let length = (vx * vx + vy * vy).sqrt().max(1e-6);
                        // The pictures point up; turned clockwise to point from the base to the hand.
                        let rotation = vx.atan2(-vy) as f32;
                        let back = l.size_tiles()[1] as f64 / 2.0 / length;
                        let centre = (hand.0 - vx * back, hand.1 - vy * back);
                        self.push_layer(&l.rect, centre, l.size_tiles(), rotation, l.tint, key, out);
                    } else {
                        // The hand picture runs from the elbow to the hand, stretched to that length like the
                        // base piece, so the two meet at the elbow (but see `hand_piece`).
                        let (mid, length, rotation) =
                            hand_piece(elbow.unwrap_or(base), base, hand, l.size_tiles()[1] as f64);
                        self.push_layer(&l.rect, mid, [l.size_tiles()[0], length], rotation, l.tint, key, out);
                    }
                }
                // The item in the hand, over the arm (the shadow doesn't get it).
                if let (false, Some(name)) = (shadow, e.held_item) {
                    let key = (OBJECT_PASS, render_layer, e.y, e.x, n + 8);
                    self.place_item(name, 0, hand, key, out);
                }
            }
        }
        // At night, the layers drawn as light (into the light buffer, after everything else).
        if let Some(lights) = night_lights {
            for (i, layer) in lights.iter().enumerate() {
                let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
                let key = (LIGHT_PASS, render_layer, e.y, e.x, i as u16);
                self.push_frame(layer, progress, centre, layer.size_tiles(), layer.tint, key, None, out);
            }
        }
        // A lit lamp: its picture on, tinted by its colour; at night also as light, and its light.
        if let (Some(lit), Some(lamp)) = (e.lit, lamp) {
            let c = lit.colour.unwrap_or([1.0; 3]);
            let c4 = [c[0], c[1], c[2], 1.0];
            let n = layers.len() as u16;
            for (i, layer) in lamp.picture_on.iter().enumerate() {
                let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
                let tint = std::array::from_fn(|k| layer.tint[k] * c4[k]);
                let key = (pass(false), render_layer, e.y, e.x, n + i as u16);
                self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, tint, key, out);
                if self.night {
                    let key = (LIGHT_PASS, render_layer, e.y, e.x, n + i as u16);
                    self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, tint, key, out);
                }
            }
            if self.night
                && let Some(light) = &lamp.light
            {
                let centre = (ex + light.shift[0] as f64, ey + light.shift[1] as f64);
                // The light's colour, times the lamp's colour and the light's intensity.
                let rgb: [f32; 3] = std::array::from_fn(|k| c[k] * light.color[k] * light.intensity);
                let i = [rgb[0], rgb[1], rgb[2], 1.0];
                let key = (LIGHT_PASS, render_layer, e.y, e.x, n + lamp.picture_on.len() as u16);
                self.push_layer(&light.picture.rect, centre, [light.size, light.size], 0.0, i, key, out);
            }
        }
        // Working visualisations (fire, glow, status lights), faded and tinted by the machine's look.
        if let (Some(w), Some(m)) = (&working, e.machine) {
            let mut k = layers.len() as u16 + 16;
            for v in &w.visualisations {
                let Some(alpha) = visualisation_alpha(v, &m) else { continue };
                let p = if v.constant_speed { m.ticks } else { m.progress };
                let status = status_tint(w, &m, e.status);
                for layer in &v.layers[d] {
                    let tint: [f32; 4] = std::array::from_fn(|c| {
                        let t = if v.status { layer.tint[c] * status[c] } else { layer.tint[c] };
                        if c == 3 { t * alpha } else { t }
                    });
                    let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
                    let size = layer.size_tiles();
                    match layer.kind {
                        LayerKind::Shadow => {
                            let key = (SHADOW_PASS, render_layer, e.y, e.x, k);
                            self.push_frame(layer, p, centre, size, tint, key, None, out);
                        }
                        LayerKind::Light => {
                            if self.night {
                                let key = (LIGHT_PASS, render_layer, e.y, e.x, k);
                                self.push_frame(layer, p, centre, size, tint, key, None, out);
                            }
                        }
                        LayerKind::Glow => {
                            let key = (pass(false), render_layer, e.y, e.x, k);
                            self.push_frame(layer, p, centre, size, tint, key, None, out);
                            k += 1;
                            if self.night {
                                let key = (LIGHT_PASS, render_layer, e.y, e.x, k);
                                self.push_frame(layer, p, centre, size, tint, key, None, out);
                            }
                        }
                        LayerKind::Normal => {
                            let key = (pass(false), render_layer, e.y, e.x, k);
                            self.push_frame(layer, p, centre, size, tint, key, None, out);
                        }
                    }
                    k += 1;
                }
                // A light: its colour times the light's colour, intensity and the visualisation's alpha.
                if self.night
                    && let Some(light) = &v.lights[d]
                {
                    let centre = (ex + light.shift[0] as f64, ey + light.shift[1] as f64);
                    let rgb: [f32; 3] = std::array::from_fn(|c| light.color[c] * light.intensity * alpha);
                    let i = [rgb[0], rgb[1], rgb[2], 1.0];
                    let key = (LIGHT_PASS, render_layer, e.y, e.x, k);
                    self.push_layer(&light.picture.rect, centre, [light.size, light.size], 0.0, i, key, out);
                    k += 1;
                }
            }
        }
        // Module slots: the modules' pictures (or an empty slot's), over the machine. Lights only
        // at night, like the others.
        if let Some(w) = working.as_ref().filter(|w| !w.modules.is_empty()) {
            let mut k = layers.len() as u16 + 200;
            for (layer, tint, part_layer) in module_layers(w, e.modules) {
                if layer.kind == LayerKind::Light && !self.night {
                    continue;
                }
                let centre = (ex + layer.shift[0] as f64, ey + layer.shift[1] as f64);
                let tint: [f32; 4] = std::array::from_fn(|c| layer.tint[c] * tint[c]);
                let render = part_layer.unwrap_or(render_layer);
                let size = layer.size_tiles();
                match layer.kind {
                    LayerKind::Shadow => {
                        self.push_frame(
                            &layer,
                            progress,
                            centre,
                            size,
                            tint,
                            (SHADOW_PASS, render, e.y, e.x, k),
                            None,
                            out,
                        );
                    }
                    LayerKind::Light => {
                        self.push_frame(
                            &layer,
                            progress,
                            centre,
                            size,
                            tint,
                            (LIGHT_PASS, render, e.y, e.x, k),
                            None,
                            out,
                        );
                    }
                    LayerKind::Glow => {
                        self.push_frame(
                            &layer,
                            progress,
                            centre,
                            size,
                            tint,
                            (pass(false), render, e.y, e.x, k),
                            None,
                            out,
                        );
                        k += 1;
                        if self.night {
                            let key = (LIGHT_PASS, render, e.y, e.x, k);
                            self.push_frame(&layer, progress, centre, size, tint, key, None, out);
                        }
                    }
                    LayerKind::Normal => {
                        self.push_frame(
                            &layer,
                            progress,
                            centre,
                            size,
                            tint,
                            (pass(false), render, e.y, e.x, k),
                            None,
                            out,
                        );
                    }
                }
                k += 1;
            }
        }
        // Pipe connections: their pictures and covers, on the entity's pass and layer (see `fluid_layers`).
        let mut k = 400u16;
        for (picture, next, behind, to_ghost) in self.fluid_layers(e) {
            // A cover (or a picture the game draws under its machine) takes the row of the tile it sits on, so it
            // is drawn behind or in front of the machine by its row. Pipes to ground keep the entity's row.
            let row = if behind && !ground { (next[1] * 256.0).round() as i64 } else { e.y };
            // A cover to a ghost to the south or east sorts just before that ghost's row, so the ghost shows
            // through it (the ghost's sprites sort by row, then column, as a real entity's do).
            let (row, ghost) = match to_ghost {
                Some((sort, before)) => (if before && !ground { row - 1 } else { row }, Some(sort)),
                None => (row, None),
            };
            for layer in picture.iter() {
                let centre = (next[0] + layer.shift[0] as f64, next[1] + layer.shift[1] as f64);
                let shadow = layer.kind == LayerKind::Shadow;
                // A cover to a ghost is on the ghost's pass and layer, whichever way it leads; its shadow keeps its own.
                let key = match ghost {
                    Some((ghost_pass, ghost_layer)) if !shadow => (ghost_pass, ghost_layer, row, e.x, k),
                    _ => (pass(shadow), layer.render_layer.unwrap_or(render_layer), row, e.x, k),
                };
                k += 1;
                drawn |= self.push_frame(layer, 0.0, centre, layer.size_tiles(), layer.tint, key, None, out);
            }
        }
        drawn || layers.iter().any(|l| matches!(self.regions.get(&l.rect), Some(Region::Requested)))
    }

    /// The layers of an item's picture variation (taken modulo the count), without lights and
    /// shadows, which aren't drawn for items. Cached by item name when first used.
    fn item_layers(&mut self, name: &str, variation: u32) -> Option<Arc<Vec<Layer>>> {
        if let Some(list) = self.item_layers.get(name) {
            return list.get(variation as usize % list.len().max(1)).cloned();
        }
        let db = self.db.as_ref()?;
        let item = db.items.get(name)?;
        let list: Vec<Arc<Vec<Layer>>> = item
            .variations
            .iter()
            .map(|layers| {
                let kept = layers.iter().filter(|l| !matches!(l.kind, LayerKind::Light | LayerKind::Shadow));
                Arc::new(kept.cloned().collect())
            })
            .collect();
        let pick = list.get(variation as usize % list.len().max(1)).cloned();
        self.item_layers.insert(Arc::from(name), list);
        pick
    }

    /// Adds an item's picture (variation `variation`) centred on `centre` (tiles), with sort keys
    /// `key` whose last part counts up from `key.4` for its layers. False when it has no picture
    /// or it is still loading.
    pub fn place_item(
        &mut self,
        name: &str,
        variation: u32,
        centre: (f64, f64),
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) -> bool {
        let Some(layers) = self.item_layers(name, variation) else { return false };
        let mut drawn = false;
        for (i, layer) in layers.iter().enumerate() {
            let key = (key.0, key.1, key.2, key.3, key.4 + i as u16);
            let c = (centre.0 + layer.shift[0] as f64, centre.1 + layer.shift[1] as f64);
            drawn |= self.push_frame(layer, 0.0, c, layer.size_tiles(), layer.tint, key, None, out);
        }
        drawn
    }

    /// Adds an item lying on the ground, centred on `centre` (tiles): its shadow, then its picture. The shadow is
    /// the first layer of the picture in black, in the ground pass, so it lies under its own item and over the
    /// item to the north. False when it has no picture or it is still loading.
    pub fn place_ground_item(
        &mut self,
        name: &str,
        variation: u32,
        centre: (f64, f64),
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) -> bool {
        let Some(layers) = self.item_layers(name, variation) else { return false };
        let Some(layer) = layers.first() else { return false };
        // Sorted by the spot's row and column, as belt items are: an item further south is drawn after this one.
        let row = (centre.1 * 256.0) as i64;
        let column = (centre.0 * 256.0) as i64;
        let c = (
            centre.0 + layer.shift[0] as f64 + GROUND_SHADOW_SHIFT,
            centre.1 + layer.shift[1] as f64 + GROUND_SHADOW_SHIFT,
        );
        let shadow = (0, RenderLayer::Item, row, column, 0);
        self.push_frame(layer, 0.0, c, layer.size_tiles(), [0.0, 0.0, 0.0, GROUND_SHADOW_ALPHA], shadow, None, out);
        self.place_item(name, variation, centre, (0, RenderLayer::Item, row, column, 1), out)
    }

    /// Adds the sprites of hanging copper wires and their shadows to `out`.
    pub fn place_wires(&mut self, wires: &[WireEnds], out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Some(style) = self.db.as_ref().and_then(|db| db.wires.clone()) else { return };
        let mut pieces: Vec<WirePiece> = Vec::new();
        for wire in wires {
            let length = (wire.b[0] - wire.a[0]).hypot(wire.b[1] - wire.a[1]);
            // The wire and its shadow share the scale, so the shadow bows as far as the wire sags.
            let scale = sag_scale(length);
            // Short (small-pole) wires sit ~1.5 px low at zoom 1 otherwise (measured against the game).
            let lift = if length < SHORT_WIRE { [0.0, -1.5 / 32.0] } else { [0.0, 0.0] };
            let up = |p: [f64; 2]| [p[0] + lift[0], p[1] + lift[1]];
            let parts = [
                (OBJECT_PASS, up(wire.a), up(wire.b), [0.0, 1.0], &style.copper),
                (SHADOW_PASS, wire.shadow_a, wire.shadow_b, [-1.0, 0.0], &style.shadow),
            ];
            for (pass, a, b, down, look) in parts {
                pieces.clear();
                hang(a, b, down, look, scale, &mut pieces);
                for (i, piece) in pieces.iter().enumerate() {
                    let key = (
                        pass,
                        RenderLayer::Wires,
                        (piece.centre[1] * 256.0) as i64,
                        (piece.centre[0] * 256.0) as i64,
                        i as u16,
                    );
                    // The 1/32 tile overlap hides the seams between pieces.
                    let size = [piece.length as f32 + 1.0 / 32.0, look.thickness()];
                    let centre = (piece.centre[0], piece.centre[1]);
                    self.push_layer(&look.strip.rect, centre, size, piece.angle as f32, look.strip.tint, key, out);
                }
            }
        }
    }

    /// Adds a pole's supply area: its `radius_visualisation_picture` stretched over the square of side
    /// `2 * supply` (tiles) centred on `at`, blended in display values (`SPRITE_AREA`). Sort key
    /// `(AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, sub)`. Nothing when the database has no
    /// picture for `entity`.
    ///
    /// With `held` (the held preview's tint), the area is that tint times the picture's, at
    /// `HELD_AREA_ALPHA`: the held pole's own area. Without it, the picture's tint at `SUPPLY_AREA_ALPHA`.
    pub fn place_supply_area(
        &mut self,
        entity: &str,
        at: [f64; 2],
        supply: f64,
        held: Option<[f32; 4]>,
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        // The database is taken out while the sprite is pushed (the picture is read from it).
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = db.power.radius_picture.get(entity) {
            let side = (2.0 * supply) as f32;
            let key = (AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, sub);
            let tint = match held {
                // The held pole's own area: in the preview's tint, stronger.
                Some(t) => {
                    [layer.tint[0] * t[0], layer.tint[1] * t[1], layer.tint[2] * t[2], layer.tint[3] * HELD_AREA_ALPHA]
                }
                None => [layer.tint[0], layer.tint[1], layer.tint[2], layer.tint[3] * SUPPLY_AREA_ALPHA],
            };
            self.push_layer(&layer.rect, (at[0], at[1]), [side, side], 0.0, tint, key, out);
        }
        self.db = Some(db);
    }

    /// Adds a cursor box round `b` (`[x1, y1, x2, y2]`, tiles) in the picture of `kind`: the whole-box
    /// picture when `b` is within 0.01 of one tile both ways, else the four corners from
    /// `corner_places`. Sort key `(OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, i)` with `i` from
    /// `sub` (over everything in the object pass). Nothing when the database has no such box.
    pub fn place_cursor_box_kind(
        &mut self,
        kind: BoxKind,
        b: [f64; 4],
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        // The database is taken out while the sprites are pushed (the pictures are read from it).
        let Some(db) = self.db.take() else { return };
        let cursor = match kind {
            BoxKind::Regular => db.cursor_box.as_ref(),
            BoxKind::Related => db.cursor_related.as_ref(),
            BoxKind::Pair => db.cursor_pair.as_ref(),
            BoxKind::Power => db.cursor_power.as_ref(),
            BoxKind::NotAllowed => db.cursor_not_allowed.as_ref(),
            BoxKind::Copy => db.cursor_copy.as_ref(),
        };
        if let Some(cursor) = cursor {
            let [x1, y1, x2, y2] = b;
            let (w, h) = (x2 - x1, y2 - y1);
            let whole = cursor.whole.as_ref().filter(|_| (w - 1.0).abs() <= 0.01 && (h - 1.0).abs() <= 0.01);
            if let Some(layer) = whole {
                let centre = ((x1 + x2) / 2.0 + layer.shift[0] as f64, (y1 + y2) / 2.0 + layer.shift[1] as f64);
                let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, sub);
                self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, layer.tint, key, out);
            } else {
                let corner = cursor.corner_for(w.min(h));
                for (i, (centre, rotation)) in corner_places(b, corner.shift).into_iter().enumerate() {
                    let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, sub + i as u16);
                    self.push_layer(&corner.rect, centre, corner.size_tiles(), rotation, corner.tint, key, out);
                }
            }
        }
        self.db = Some(db);
    }

    /// Adds the spawn flag (`spawn_flag`) centred on `centre` (tiles), one tile wide at the picture's own shape, with sort
    /// key `sub`. Nothing without the database or the picture.
    pub fn place_spawn_flag(&mut self, centre: [f64; 2], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = &db.spawn_flag {
            let [w, h] = layer.size_tiles();
            let size = [1.0, if w > 0.0 { h / w } else { 1.0 }];
            let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, sub);
            self.push_layer(&layer.rect, (centre[0], centre[1]), size, 0.0, [1.0; 4], key, out);
        }
        self.db = Some(db);
    }

    /// Adds the frame of a blueprint's snap to grid cell `b` (`[x1, y1, x2, y2]`, tiles), drawn with the snap box: its
    /// four corners as [`Graphics::place_cursor_box_kind`] draws them for a box of its shorter side (never the whole-tile
    /// picture, so a side of one tile has the corners and no dashes), and on each side one dash in the middle of every
    /// tile but the first and the last. A dash is the bar of the largest corner's picture (`SNAP_DASH`), at its scale,
    /// along the inside of the side and turned as `corner_places` turns the corners. Sort keys from `sub` on, as the
    /// cursor boxes'. Nothing when the database has no such box.
    pub fn place_snap_frame(&mut self, b: [f64; 4], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>) {
        // The database is taken out while the sprites are pushed (the pictures are read from it).
        let Some(db) = self.db.take() else { return };
        if let Some(cursor) = db.cursor_snap.as_ref() {
            let [x1, y1, x2, y2] = b;
            let corner = cursor.corner_for((x2 - x1).min(y2 - y1));
            let mut k = sub;
            for (centre, rotation) in corner_places(b, corner.shift) {
                let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, k);
                self.push_layer(&corner.rect, centre, corner.size_tiles(), rotation, corner.tint, key, out);
                k = k.saturating_add(1);
            }
            if let Some((_, large)) = cursor.corners.last() {
                let [px, py, pw, ph] = SNAP_DASH;
                let rect = SpriteRect {
                    file: large.rect.file.clone(),
                    x: large.rect.x + px,
                    y: large.rect.y + py,
                    w: pw,
                    h: ph,
                };
                let dash = [pw as f32 * large.scale / PIXELS_PER_TILE, ph as f32 * large.scale / PIXELS_PER_TILE];
                let half = f64::from(ph) * f64::from(large.scale) / f64::from(PIXELS_PER_TILE) / 2.0;
                // Each side from its start, with the tiles along it and the edge's point and inward offset at its
                // turn k (0 top, 1 right, 2 bottom, 3 left, as `corner_places` turns them).
                let sides = [(x1, x2, y1), (y1, y2, x2), (x1, x2, y2), (y1, y2, x1)];
                for (turn, (start, end, edge)) in sides.into_iter().enumerate() {
                    let tiles = (end - start).round() as i64;
                    if tiles < 3 || tiles - 2 > SNAP_DASHES_PER_SIDE {
                        continue;
                    }
                    let inward = [[0.0, half], [-half, 0.0], [0.0, -half], [half, 0.0]][turn];
                    for i in 1..tiles - 1 {
                        let t = start + i as f64 + 0.5;
                        // The top and bottom sides run along x, the right and left ones along y.
                        let point = if turn % 2 == 0 { [t, edge] } else { [edge, t] };
                        let centre = (point[0] + inward[0], point[1] + inward[1]);
                        let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, k);
                        let rotation = turn as f32 * std::f32::consts::FRAC_PI_2;
                        self.push_layer(&rect, centre, dash, rotation, large.tint, key, out);
                        k = k.saturating_add(1);
                    }
                }
            }
        }
        self.db = Some(db);
    }

    /// Adds a range circle: a disc of `radius` tiles round `centre` (tiles), in `colour` (premultiplied, as the
    /// game gives it, and blended in display values). It lies on the ground: sort key
    /// `(0, RenderLayer::RadiusVisualization, 0, 0, 0)`, above the decals and under the resources and belts.
    pub fn place_disc(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        colour: [f32; 4],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let key = (0, RenderLayer::RadiusVisualization, 0, 0, 0);
        // North-west corner half a size back from the centre, as `push_layer` gives it.
        let cx = centre[0] - radius;
        let cy = centre[1] - radius;
        let (tx, ty) = (cx.floor(), cy.floor());
        let size = (2.0 * radius) as f32;
        out.push((
            key,
            SpriteInstance {
                tile: [tx as i32, ty as i32],
                offset: [(cx - tx) as f32, (cy - ty) as f32],
                size: [size, size],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                layer: 0,
                flags: SPRITE_DISC,
                tint: smoke_tint(colour, 1.0),
                ..Default::default()
            },
        ));
    }

    /// Adds an inserter's indication: the indication line at `pickup` and the arrow at `drop` (tiles),
    /// both turned by `indication_angle`. The line's centre moves `inset[0]` tiles from `pickup` towards
    /// `drop`, and the arrow's centre `inset[1]` tiles from `drop` towards `pickup`. Each picture is drawn
    /// at `size` times its own size. Sort keys `sub` (line) and `sub + 1` (arrow), as the cursor box's.
    /// Each picture is skipped when the database has none.
    pub fn place_indication(
        &mut self,
        pickup: [f64; 2],
        drop: [f64; 2],
        inset: [f64; 2],
        size: f32,
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        let rotation = indication_angle(pickup, drop);
        let (dx, dy) = (drop[0] - pickup[0], drop[1] - pickup[1]);
        let length = dx.hypot(dy);
        // The unit vector from the pickup to the drop; with the two points together, nothing moves.
        let unit = if length > 0.0 { [dx / length, dy / length] } else { [0.0, 0.0] };
        let line_at = [pickup[0] + unit[0] * inset[0], pickup[1] + unit[1] * inset[0]];
        let arrow_at = [drop[0] - unit[0] * inset[1], drop[1] - unit[1] * inset[1]];
        let pictures = [(&db.indication_line, line_at, sub), (&db.indication_arrow, arrow_at, sub + 1)];
        for (layer, at, sub) in pictures {
            let Some(layer) = layer else { continue };
            let centre = (at[0] + layer.shift[0] as f64, at[1] + layer.shift[1] as f64);
            let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, sub);
            let picture_size = layer.size_tiles().map(|s| s * size);
            self.push_layer(&layer.rect, centre, picture_size, rotation, layer.tint, key, out);
        }
        self.db = Some(db);
    }

    /// Adds the gap pictures between an underground's entrance and its partner: `layer` on each tile
    /// from `from` (exclusive) `n - 1` tiles on in `step` (0..3), turned to `turn` (0..3, the way the
    /// belt runs), tinted `tint`. The partner's own tile is not drawn. Sort key `(OBJECT_PASS,
    /// RenderLayer::AirObject, i64::MIN + 2, i64::MIN + 2, i)`, under the collision marks.
    #[allow(clippy::too_many_arguments)]
    pub fn place_gap(
        &mut self,
        layer: &Layer,
        from: [i64; 2],
        step: u8,
        turn: u8,
        n: u32,
        tint: [f32; 4],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let (sx, sy) = crate::belts::STEP[step as usize % 4];
        let rotation = turn as f32 * std::f32::consts::FRAC_PI_2;
        for i in 1..n as i64 {
            let tile = [from[0] + i * sx, from[1] + i * sy];
            let centre = (tile[0] as f64 + 0.5 + layer.shift[0] as f64, tile[1] as f64 + 0.5 + layer.shift[1] as f64);
            let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, i64::MIN + 2, i as u16);
            self.push_layer(&layer.rect, centre, layer.size_tiles(), rotation, tint, key, out);
        }
    }

    /// Adds the placement-spot picture of entity `name` (its `placeable_position_visualization`) at each
    /// of `spots` (tiles), unturned and untinted by the game. Sort key `(0, RenderLayer::Floor, i64::MIN,
    /// i64::MIN, i)` with `i` the spot's index: the ground pass, so the belts and buildings draw over
    /// the squares. Nothing when the database has no such picture for `name`.
    pub fn place_spots(&mut self, entity: &str, spots: &[[f64; 2]], out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = db.placeable_spot.get(entity) {
            for (i, at) in spots.iter().enumerate() {
                let centre = (at[0] + layer.shift[0] as f64, at[1] + layer.shift[1] as f64);
                // Spots past the last u16 share the last key: the order among them doesn't matter.
                let key = (0, RenderLayer::Floor, i64::MIN, i64::MIN, u16::try_from(i).unwrap_or(u16::MAX));
                self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, layer.tint, key, out);
            }
        }
        self.db = Some(db);
    }

    /// Adds the build preview's marks for an inserter `name` at (`x`, `y`) (1/256 tiles) facing `dir16`: the
    /// indication line at its pickup point and the arrow at its drop point, both turned along the travel
    /// from one to the other. The points are turned by the direction as the arm drawing turns them. Nothing
    /// for an entity without an arm, or when the database lacks the pictures.
    pub fn place_inserter_marks(
        &mut self,
        name: &str,
        x: i64,
        y: i64,
        dir16: u8,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(arm) = self.db.as_ref().and_then(|db| db.entities.get(name)?.inserter.clone()) else { return };
        let (ex, ey) = (x as f64 / 256.0, y as f64 / 256.0);
        let turn = |[px, py]: [f32; 2]| {
            let (tx, ty) = match crate::belts::dir4(dir16) {
                0 => (px, py),
                1 => (-py, px),
                2 => (-px, -py),
                _ => (py, -px),
            };
            [ex + tx as f64, ey + ty as f64]
        };
        let inset = [HELD_MARK_INSET_LINE, HELD_MARK_INSET_ARROW];
        self.place_indication(turn(arm.pickup), turn(arm.drop), inset, HELD_MARK_SIZE, 0, out);
    }

    /// Adds the game's buildability mark (the red striped square) on tile `tile` (whole tiles) to `out`:
    /// the picture centred on the tile's centre plus its shift, with sort key `sub` as the last part.
    /// It sorts last on the object pass's air-object layer but for the cursor boxes: over the build
    /// preview, as the game draws it. Nothing when the database has no such picture.
    pub fn place_collision_mark(&mut self, tile: [i64; 2], sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = &db.buildability_collision {
            let (centre, key) = collision_mark_at(tile, layer.shift, sub);
            self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, layer.tint, key, out);
        }
        self.db = Some(db);
    }

    /// Adds the deconstruction mark (the red cross) of an entity marked for deconstruction, at (`x`, `y`)
    /// (1/256 tiles): see-through (`DECONSTRUCTION_MARK_ALPHA`), centred on the entity's position plus the picture's shift, on every building
    /// the same size (see `deconstruction_mark_at`). Nothing when the database has no such picture.
    pub fn place_deconstruction_mark(&mut self, x: i64, y: i64, sub: u16, out: &mut Vec<(SortKey, SpriteInstance)>) {
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = &db.deconstruction_mark {
            let (centre, key) = deconstruction_mark_at(x, y, layer.shift, sub);
            let tint = [1.0, 1.0, 1.0, DECONSTRUCTION_MARK_ALPHA];
            self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, tint, key, out);
        }
        self.db = Some(db);
    }

    /// Adds the quality mark of a building named `name` (a prototype's name) with selection box `sel` (tiles), in
    /// `quality`: the quality's icon, every layer laid out in the square `highlight::quality_mark_square` gives (see
    /// `icon_squares`), in `tint`. Nothing for a quality that draws no mark (normal), or without the building's data.
    pub fn place_quality_mark(
        &mut self,
        name: &str,
        quality: &str,
        sel: [f64; 4],
        tint: [f32; 4],
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        if let (Some(layers), Some(building)) = (db.quality_marks.get(quality), db.building.entities.get(name)) {
            let square = quality_mark_square(sel, building.quality_mark);
            let key = (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, (square[0] * 256.0) as i64, sub);
            self.push_icon(layers, square, tint, key, out);
        }
        self.db = Some(db);
    }

    /// Adds the held preview's quality mark, as `place_quality_mark` does, then puts it after the preview's own
    /// sprites (`order_preview_mark`): `display` when the preview is out of reach.
    #[allow(clippy::too_many_arguments)]
    pub fn place_preview_quality_mark(
        &mut self,
        name: &str,
        quality: &str,
        sel: [f64; 4],
        tint: [f32; 4],
        display: bool,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let start = out.len();
        self.place_quality_mark(name, quality, sel, tint, 0, out);
        order_preview_mark(out, start, display);
    }

    /// Adds the upgrade mark of an entity at (`x`, `y`) (1/256 tiles) marked for an upgrade to `target` (its
    /// prototype's name) in `quality` (None: normal), with sort key `sub`. It is the arrow (`upgrade_mark`), the
    /// target's item icon (of the first item that places it) in the square `upgrade_icon_square` gives, and the
    /// target's quality mark when its quality draws one. Without an item there is no icon, and no quality mark: the
    /// arrow alone. Each part is left out when the database has no picture for it.
    pub fn place_upgrade_mark(
        &mut self,
        x: i64,
        y: i64,
        target: Option<&str>,
        quality: Option<&str>,
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        if let Some(layer) = &db.upgrade_mark {
            let (centre, key) = deconstruction_mark_at(x, y, layer.shift, sub);
            self.push_layer(&layer.rect, centre, layer.size_tiles(), 0.0, [1.0; 4], key, out);
            let item = target.and_then(|t| db.building.placed_by.get(t)).and_then(|items| items.first());
            if let Some(icon) = item.and_then(|i| db.gui.icons.get(i)) {
                self.push_icon(icon, upgrade_icon_square(x, y, layer.shift), [1.0; 4], key, out);
                if let Some(marks) = quality.and_then(|q| db.quality_marks.get(q)) {
                    self.push_icon(marks, upgrade_quality_square(x, y), [1.0; 4], key, out);
                }
            }
        }
        self.db = Some(db);
    }

    /// Adds Alt mode's icons of building `b` (see `alt_icons::pieces`): each piece in the `EntityInfo` layer at the
    /// building's position, in the pieces' order, with the piece's index as the last part of its key. So a building
    /// further down lies over one behind it, and within it the blots lie under the icons, the signs and arrows over
    /// those, and the quality marks over all. Returns whether `b` has an icon, sign or arrow to draw, loaded or not.
    /// Nothing is drawn without the database, and an item without a picture leaves its place empty.
    pub fn place_alt(&mut self, b: &Building, out: &mut Vec<(SortKey, SpriteInstance)>) -> bool {
        let Some(db) = self.db.take() else { return false };
        let pieces = alt_icons::pieces(b, db.alt_icons.get(b.name));
        let shown = alt_icons::shows_icons(&pieces);
        let (x, y) = (b.x as f64 / 256.0, b.y as f64 / 256.0);
        for (i, piece) in pieces.iter().enumerate() {
            let key = (OBJECT_PASS, RenderLayer::EntityInfo, b.y, b.x, u16::try_from(i).unwrap_or(u16::MAX));
            let at = [x + piece.centre[0], y + piece.centre[1]];
            let start = out.len();
            self.place_alt_piece(&db, piece, at, key, out);
            // The game filters these icons when they are drawn larger than their picture (SPRITE_SMOOTH).
            for (_, sprite) in &mut out[start..] {
                sprite.flags |= SPRITE_SMOOTH;
            }
        }
        self.db = Some(db);
        shown
    }

    /// Adds one piece of Alt mode's icons at `at` (tiles), with sort key `key`. A picture that isn't in the database
    /// is left out.
    fn place_alt_piece(
        &mut self,
        db: &GraphicsDb,
        piece: &Piece,
        at: [f64; 2],
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let side = piece.side;
        let square = [at[0] - side / 2.0, at[1] - side / 2.0, at[0] + side / 2.0, at[1] + side / 2.0];
        match piece.pict {
            Pict::Blot => {
                if let Some(layer) = &db.entity_info_dark_background {
                    self.push_scaled(layer, at, side, 0.0, key, out);
                }
            }
            Pict::Sign => {
                if let Some(layer) = &db.filter_blacklist {
                    self.push_scaled(layer, at, side, 0.0, key, out);
                }
            }
            Pict::Arrow => {
                if let Some(layer) = &db.indication_arrow {
                    let turn = f32::from(piece.turn) * std::f32::consts::FRAC_PI_2;
                    // The arrow's visible middle is on its place; its sprite is moved forward to make up for its picture.
                    let height = f64::from(layer.size_tiles()[1]) * side;
                    let offset = alt_icons::arrow_sprite_offset(piece.turn, height);
                    let centre = [at[0] + offset[0], at[1] + offset[1]];
                    self.push_scaled(layer, centre, side, turn, key, out);
                }
            }
            Pict::Item(name) => {
                if let Some(layers) = db.gui.icons.get(name) {
                    self.push_icon(layers, square, [1.0; 4], key, out);
                }
            }
            Pict::Recipe(name) => {
                if let Some(layers) = db.gui.recipe_icons.get(name) {
                    self.push_icon(layers, square, [1.0; 4], key, out);
                }
            }
            Pict::Fluid(name) => {
                if let Some(layers) = db.gui.fluid_icons.get(name) {
                    self.push_icon(layers, square, [1.0; 4], key, out);
                }
            }
            Pict::Quality(quality) => {
                // A quality's own icon, of any quality (normal too), not its mark.
                if let Some(look) = db.gui.qualities.get(quality) {
                    self.push_icon(&look.icon, square, [1.0; 4], key, out);
                }
            }
            Pict::QualityMark(quality) => {
                if let Some(layers) = db.quality_marks.get(quality) {
                    self.push_icon(layers, alt_icons::quality_square(at, side), [1.0; 4], key, out);
                }
            }
            Pict::AnyQuality => {
                // The sprite is fitted to 32 pixels first, so that it fills the mark's square.
                let square = alt_icons::quality_square(at, side);
                if let Some(layer) = db.gui.any_quality.first() {
                    let fitted = crate::inventory::fit(layer, 32.0);
                    self.push_icon(std::slice::from_ref(&fitted), square, [1.0; 4], key, out);
                }
            }
        }
    }

    /// Adds a picture of `layer` at `at` (tiles, plus its shift), `side` times its own size, turned `rotation` radians
    /// clockwise. Its size is its sprite's, so `side` 1 draws it as it is.
    fn push_scaled(
        &mut self,
        layer: &Layer,
        at: [f64; 2],
        side: f64,
        rotation: f32,
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let centre = (at[0] + f64::from(layer.shift[0]), at[1] + f64::from(layer.shift[1]));
        let size = layer.size_tiles().map(|s| s * side as f32);
        self.push_layer(&layer.rect, centre, size, rotation, layer.tint, key, out);
    }

    /// Adds an icon's layers in the square `square` (x1, y1, x2, y2 in tiles), each as `icon_squares` lays it out,
    /// with sort key `key` for all of them (in their order).
    fn push_icon(
        &mut self,
        layers: &[Layer],
        square: [f64; 4],
        tint: [f32; 4],
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        for (layer, (layer_square, layer_tint)) in layers.iter().zip(icon_squares(layers, square, tint)) {
            let centre = ((layer_square[0] + layer_square[2]) / 2.0, (layer_square[1] + layer_square[3]) / 2.0);
            let size = [(layer_square[2] - layer_square[0]) as f32, (layer_square[3] - layer_square[1]) as f32];
            self.push_layer(&layer.rect, centre, size, 0.0, layer_tint, key, out);
        }
    }

    /// Adds a damaged building's health bar: one pip per entry of `pips`, from `corner` (the bottom left corner
    /// of its selection box, tiles) going right and down, each a `PIP` square. Over the objects, in the order
    /// given; `sub` is the bar's index in the frame. Nothing without the health pictures.
    pub fn place_health_bar(
        &mut self,
        corner: (f64, f64),
        pips: &[Pip],
        sub: u16,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        if let Some(health) = &db.health_pips {
            for (i, pip) in pips.iter().enumerate() {
                let layer = match pip {
                    Pip::Green => &health.green,
                    Pip::Yellow => &health.yellow,
                    Pip::Red => &health.red,
                    Pip::Grey => &health.grey,
                };
                let centre = (corner.0 + (i as f64 + 0.5) * PIP, corner.1 + 0.5 * PIP);
                let key = (OBJECT_PASS, RenderLayer::HigherObject, i64::MIN, i64::MIN, sub);
                self.push_layer(&layer.rect, centre, [PIP as f32; 2], 0.0, [1.0; 4], key, out);
            }
        }
        self.db = Some(db);
    }

    /// Adds the puffs' sprites (their smoke's animation frame, scaled, tinted by its colour and
    /// faded by their opacity) on the air-object layer. A puff whose smoke has no picture is skipped.
    pub fn place_smoke(&mut self, puffs: &[crate::smoke::DrawnPuff], out: &mut Vec<(SortKey, SpriteInstance)>) {
        // The database is taken out while the puffs are pushed (the pictures are read from it).
        let Some(db) = self.db.take() else { return };
        for p in puffs {
            let Some(look) = db.smokes.get(&*p.smoke) else { continue };
            let Some(layer) = look.layers.first() else { continue };
            let scale = p.scale as f32;
            let size = layer.size_tiles().map(|s| s * scale);
            // Drawn centred on the puff, without the animation's shift: the game's puffs are centred on
            // their source (measured for trivial-smoke).
            let centre = (p.pos[0], p.pos[1]);
            let tint = smoke_tint(look.colour, p.opacity as f32);
            let key = (
                OBJECT_PASS,
                RenderLayer::AirObject,
                (p.pos[1] * 256.0).floor() as i64,
                (p.pos[0] * 256.0).floor() as i64,
                0,
            );
            self.push_frame(layer, p.progress, centre, size, tint, key, None, out);
        }
        self.db = Some(db);
    }

    /// Adds the particles' pictures (and shadows) to `out`: the picture `height` tiles above the ground
    /// position, the shadow on it. A particle is on its render layer, or its ground one once landed.
    pub fn place_particles(
        &mut self,
        particles: &[crate::particles::DrawnParticle],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        // The database is taken out while the particles are pushed (the pictures are read from it).
        let Some(db) = self.db.take() else { return };
        for p in particles {
            let Some(look) = db.particles.get(&*p.name) else { continue };
            let opacity = p.opacity as f32;
            let tint_of = |layer: &Layer| {
                // A layer's tint colour is premultiplied by its alpha (the dust's `{0.443, 0.333, 0.189,
                // 0.502}` is sand's colour at half strength); the sprite shader applies the alpha itself,
                // so the colour is taken back out of it, and limited to 1 there. The fade only changes the alpha.
                let t = layer.tint;
                let un = |c: f32| if t[3] > 0.0 { (c / t[3]).min(1.0) } else { c };
                [un(t[0]) * p.tint[0], un(t[1]) * p.tint[1], un(t[2]) * p.tint[2], t[3] * p.tint[3] * opacity]
            };
            let row = (p.pos[1] * 256.0).floor() as i64;
            let column = (p.pos[0] * 256.0).floor() as i64;
            let render = if p.on_ground { look.ground_layer } else { look.render_layer };
            let pick = |list: &'_ [Vec<Layer>]| -> Option<usize> {
                (!list.is_empty()).then(|| p.variation as usize % list.len())
            };
            if let Some(v) = pick(&look.variations) {
                for (k, layer) in look.variations[v].iter().enumerate() {
                    let centre = (p.pos[0] + layer.shift[0] as f64, p.pos[1] - p.height + layer.shift[1] as f64);
                    let key = (OBJECT_PASS, render, row, column, k as u16);
                    self.push_particle_layer(layer, p, centre, tint_of(layer), key, out);
                }
            }
            if (!p.on_ground || look.shadow_on_ground)
                && let Some(v) = pick(&look.shadows)
            {
                for (k, layer) in look.shadows[v].iter().enumerate() {
                    let centre = (p.pos[0] + layer.shift[0] as f64, p.pos[1] + layer.shift[1] as f64);
                    let key = (SHADOW_PASS, render, row, column, k as u16);
                    self.push_particle_layer(layer, p, centre, tint_of(layer), key, out);
                }
            }
        }
        self.db = Some(db);
    }

    /// One particle layer: its animation frame by the particle's progress, or the fixed frame.
    fn push_particle_layer(
        &mut self,
        layer: &Layer,
        p: &crate::particles::DrawnParticle,
        centre: (f64, f64),
        tint: [f32; 4],
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let size = layer.size_tiles();
        match (p.frame, &layer.anim) {
            (Some(f), Some(anim)) if !anim.frames.is_empty() => {
                let rect = anim.frames[f as usize % anim.frames.len()].clone();
                self.request(&rect);
                self.push_layer(&rect, centre, size, 0.0, tint, key, out);
            }
            (Some(_), None) => {
                let rect = layer.rect.clone();
                self.request(&rect);
                self.push_layer(&rect, centre, size, 0.0, tint, key, out);
            }
            _ => {
                self.push_frame(layer, p.progress, centre, size, tint, key, None, out);
            }
        }
    }

    /// Adds the explosions' pictures to `out`: each layer of the explosion's variation at its place, `height`
    /// tiles up, turned when the explosion rotates. An explosion animates by its age in ticks (its first frame
    /// before it starts). Its additive layers also go into the light pass at night.
    pub fn place_explosions(
        &mut self,
        explosions: &[crate::effects::DrawnExplosion],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        for e in explosions {
            let Some(look) = db.explosions.get(&*e.name) else { continue };
            let Some(layers) = look.variations.get(e.variation) else { continue };
            let row = (e.pos[1] * 256.0).floor() as i64;
            let column = (e.pos[0] * 256.0).floor() as i64;
            let turns = if look.rotate { e.turns } else { 0.0 };
            let age = e.age.max(0.0);
            for (k, layer) in layers.iter().enumerate() {
                let shift = turned_shift(layer, turns);
                let centre = (e.pos[0] + shift[0], e.pos[1] - e.height + shift[1]);
                let size = layer.size_tiles().map(|s| s * e.scale as f32);
                let key = (OBJECT_PASS, RenderLayer::Explosion, row, column, k as u16);
                self.push_turned(layer, age, centre, size, layer.tint, turns, key, out);
                if draws_as_light(layer, self.night) {
                    let key = (LIGHT_PASS, RenderLayer::Explosion, row, column, k as u16);
                    self.push_turned(layer, age, centre, size, layer.tint, turns, key, out);
                }
            }
        }
        self.db = Some(db);
    }

    /// Adds the projectiles' pictures to `out`: the picture `height` tiles above the ground position, turned
    /// with the projectile, and its shadow on the ground in the shadow pass. They animate by the time in ticks.
    pub fn place_projectiles(
        &mut self,
        projectiles: &[crate::effects::DrawnProjectile],
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        let Some(db) = self.db.take() else { return };
        for p in projectiles {
            let Some(look) = db.projectiles.get(&*p.name) else { continue };
            let row = (p.pos[1] * 256.0).floor() as i64;
            let column = (p.pos[0] * 256.0).floor() as i64;
            for (k, layer) in look.shadow.iter().enumerate() {
                let shift = turned_shift(layer, p.turns);
                let centre = (p.pos[0] + shift[0], p.pos[1] + shift[1]);
                let key = (SHADOW_PASS, RenderLayer::Projectile, row, column, k as u16);
                self.push_turned(layer, p.ticks, centre, layer.size_tiles(), layer.tint, p.turns, key, out);
            }
            for (k, layer) in look.layers.iter().enumerate() {
                let shift = turned_shift(layer, p.turns);
                let centre = (p.pos[0] + shift[0], p.pos[1] - look.height as f64 + shift[1]);
                let key = (OBJECT_PASS, RenderLayer::Projectile, row, column, k as u16);
                self.push_turned(layer, p.ticks, centre, layer.size_tiles(), layer.tint, p.turns, key, out);
                if draws_as_light(layer, self.night) {
                    let key = (LIGHT_PASS, RenderLayer::Projectile, row, column, k as u16);
                    self.push_turned(layer, p.ticks, centre, layer.size_tiles(), layer.tint, p.turns, key, out);
                }
            }
        }
        self.db = Some(db);
    }

    /// One layer of an effect, its frame at `progress` (ticks), with its sprite turned by `turns` (turns, 0
    /// north). Nothing is pushed while its picture isn't ready.
    #[allow(clippy::too_many_arguments)]
    fn push_turned(
        &mut self,
        layer: &Layer,
        progress: f64,
        centre: (f64, f64),
        size: [f32; 2],
        tint: [f32; 4],
        turns: f64,
        key: SortKey,
        out: &mut Vec<(SortKey, SpriteInstance)>,
    ) {
        if self.push_frame(layer, progress, centre, size, tint, key, None, out)
            && let Some((_, sprite)) = out.last_mut()
        {
            sprite.rotation = (turns * std::f64::consts::TAU) as f32;
        }
    }

    /// Sends this frame's sprite requests to the loader threads.
    pub fn flush(&mut self) {
        self.loader.flush();
    }
}

/// Wires shorter than this (tiles) are small-pole wires.
const SHORT_WIRE: f64 = 8.0;

/// The picture to draw for a layer: `now` when it's ready, else `fallback` (its first frame) when
/// that is, else `last` (the one drawn before for this layer) when that is. None when nothing is
/// ready.
fn pick_rect<'a>(
    now: &'a SpriteRect,
    fallback: &'a SpriteRect,
    last: Option<&'a SpriteRect>,
    ready: impl Fn(&SpriteRect) -> bool,
) -> Option<&'a SpriteRect> {
    if ready(now) {
        return Some(now);
    }
    if ready(fallback) {
        return Some(fallback);
    }
    last.filter(|r| ready(r))
}

/// A layer's shift (tiles) turned by `turns`: an effect's offset turns with it. Zero turns leave it as it is.
fn turned_shift(layer: &Layer, turns: f64) -> [f64; 2] {
    crate::particles::turned([layer.shift[0] as f64, layer.shift[1] as f64], turns)
}

/// Whether an effect's layer is drawn again in the light pass: a glow layer (`draw_as_glow`) at night.
fn draws_as_light(layer: &Layer, night: bool) -> bool {
    layer.kind == LayerKind::Glow && night
}

#[cfg(test)]
mod runtime_tint_tests {
    use super::*;

    #[test]
    fn a_player_coloured_mask_adds_the_colour_in_full_over_half_the_picture() {
        let t = runtime_tint([1.0; 4]);
        // The sprite blends premultiplied: the mask's pixel of alpha m adds its colour times m, and the base
        // shows through by what is left, 1 - m * the tint's alpha.
        let blend =
            |m: f32, base: f32| -> [f32; 3] { std::array::from_fn(|k| m * t[k] * t[3] + base * (1.0 - m * t[3])) };
        let colour = [0.869, 0.5, 0.13];
        for m in [1.0_f32, 0.5] {
            let out = blend(m, 0.2);
            for k in 0..3 {
                let want = m * colour[k] + 0.2 * (1.0 - 0.5 * m);
                assert!((out[k] - want).abs() < 1e-6, "channel {k} at mask {m}: {} not {want}", out[k]);
            }
        }
        // Fully masked over a white base: the colour plus half the white.
        let full = blend(1.0, 1.0);
        assert!((full[0] - (0.869 + 0.5)).abs() < 1e-6);
        assert!((t[3] - 0.5).abs() < 1e-6, "the tint keeps the game's alpha");
    }

    #[test]
    fn a_ghost_keeps_the_tint_it_had_and_other_passes_take_the_new_one() {
        // Normal and too-far passes: the colour divided by its alpha (1.738, 1, 0.26), alpha 0.5.
        let normal = runtime_tint([1.0; 4]);
        for (got, want) in normal.iter().zip([1.738, 1.0, 0.26, 0.5]) {
            assert!((got - want).abs() < 1e-5, "normal {normal:?}");
        }
        // Ghosts: the colour as it was, (0.869, 0.5, 0.13) at alpha 0.5, so not twice as bright.
        let ghost = ghost_runtime_tint([1.0; 4]);
        for (got, want) in ghost.iter().zip([0.869, 0.5, 0.13, 0.5]) {
            assert!((got - want).abs() < 1e-5, "ghost {ghost:?}");
        }
        // A layer's own tint still multiplies in both.
        assert!((ghost_runtime_tint([0.5; 4])[0] - 0.4345).abs() < 1e-5);
        assert!((runtime_tint([0.5; 4])[0] - 0.869).abs() < 1e-5);
    }
}

#[cfg(test)]
mod light_tests {
    use super::*;

    /// A plain layer, the one the tests change a field of.
    fn test_layer() -> Layer {
        Layer {
            rect: unleashed_assets::SpriteRect { file: Arc::from("x.png"), x: 0, y: 0, w: 1, h: 1 },
            scale: 1.0,
            shift: [0.0; 2],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        }
    }

    #[test]
    fn only_glow_layers_are_drawn_again_at_night() {
        let layer = |kind| Layer { kind, ..test_layer() };
        assert!(draws_as_light(&layer(LayerKind::Glow), true));
        assert!(!draws_as_light(&layer(LayerKind::Glow), false), "not by day");
        assert!(!draws_as_light(&layer(LayerKind::Normal), true), "a normal layer is not light");
        assert!(!draws_as_light(&layer(LayerKind::Light), true), "a light layer is only in the light pass");
        // An additive layer that isn't a glow one is not light either.
        let additive = Layer { additive: true, ..test_layer() };
        assert!(!draws_as_light(&additive, true));
    }
}

/// Marks the sprite pushed last to `out` as additive when `layer` is one (`blend_mode: additive`).
/// Only sprites with no pass flags of their own (not shadows or lights) are marked.
fn mark_additive(layer: &Layer, out: &mut [(SortKey, SpriteInstance)]) {
    if !layer.additive {
        return;
    }
    if let Some((_, sprite)) = out.last_mut()
        && sprite.flags == 0
    {
        sprite.flags |= SPRITE_ADDITIVE;
    }
}

/// Turns the sprites `out[start..]` into a tinted entity's (a ghost or build preview): drops the
/// lights and additive glow, multiplies each other's tint by `tint`, and with `layer` puts
/// them all on that render layer. The kept sprites keep their order. With `layer`, a sprite on the
/// ground pass (a preview's belt) moves to the object pass, first on that layer: it draws over the
/// placed ghosts and belts, under the rest of the preview. Shadows are dropped unless `keep_shadows`,
/// and a kept shadow stays as it is (its tint, key and flags).
pub fn tint_placed(
    out: &mut Vec<(SortKey, SpriteInstance)>,
    start: usize,
    tint: [f32; 4],
    layer: Option<RenderLayer>,
    keep_shadows: bool,
) {
    let mut kept = start;
    for i in start..out.len() {
        let (mut key, mut sprite) = out[i];
        if sprite.flags & (SPRITE_LIGHT | SPRITE_ADDITIVE) != 0 {
            continue;
        }
        if sprite.flags & SPRITE_SHADOW != 0 {
            if !keep_shadows {
                continue;
            }
        } else {
            sprite.tint = std::array::from_fn(|c| sprite.tint[c] * tint[c]);
            if let Some(layer) = layer {
                key.1 = layer;
                // A preview's ground pieces (belts) go to the object pass, first on its layer: over the placed
                // ghosts and the real belts, under the rest of the preview and its collision marks.
                if key.0 == 0 {
                    key.0 = OBJECT_PASS;
                    key.2 = i64::MIN + 2;
                }
            }
        }
        out[kept] = (key, sprite);
        kept += 1;
    }
    out.truncate(kept);
}

/// Where the buildability mark on `tile` (whole tiles) goes: its centre (tiles), the tile's centre plus
/// the picture's `shift`, and its sort key. The key sits just below the cursor boxes (`i64::MAX`), so the
/// marks draw over a preview on the AirObject layer, as the game does, and under the cursor boxes.
fn collision_mark_at(tile: [i64; 2], shift: [f32; 2], sub: u16) -> ((f64, f64), SortKey) {
    let centre = (tile[0] as f64 + 0.5 + shift[0] as f64, tile[1] as f64 + 0.5 + shift[1] as f64);
    (centre, (OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, sub))
}

/// Where the deconstruction mark of an entity at (`x`, `y`) (1/256 tiles) goes: its centre (tiles), the
/// entity's position plus the picture's `shift`, and its sort key. The key is over the buildings and wires
/// (the air-object layer, after the objects' rows), under the build preview's marks, the ghosts' pass and the
/// lights.
fn deconstruction_mark_at(x: i64, y: i64, shift: [f32; 2], sub: u16) -> ((f64, f64), SortKey) {
    let centre = (x as f64 / 256.0 + shift[0] as f64, y as f64 / 256.0 + shift[1] as f64);
    (centre, (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, x, sub))
}

/// The square (x1, y1, x2, y2 in tiles) of the quality mark of an upgrade target on an entity at (`x`, `y`)
/// (1/256 tiles): see `UPGRADE_QUALITY_CORNER` and `UPGRADE_QUALITY_SIDE`.
fn upgrade_quality_square(x: i64, y: i64) -> [f64; 4] {
    let x1 = x as f64 / 256.0 + UPGRADE_QUALITY_CORNER[0];
    let y2 = y as f64 / 256.0 + UPGRADE_QUALITY_CORNER[1];
    [x1, y2 - UPGRADE_QUALITY_SIDE, x1 + UPGRADE_QUALITY_SIDE, y2]
}

/// The square (x1, y1, x2, y2 in tiles) of the item icon of an upgrade target on an entity at (`x`, `y`) (1/256
/// tiles): `UPGRADE_ICON_SIDE` tiles, centred on the entity's position plus the arrow's `shift`, as the arrow is.
fn upgrade_icon_square(x: i64, y: i64, shift: [f32; 2]) -> [f64; 4] {
    let (cx, cy) = (x as f64 / 256.0 + f64::from(shift[0]), y as f64 / 256.0 + f64::from(shift[1]));
    let half = UPGRADE_ICON_SIDE / 2.0;
    [cx - half, cy - half, cx + half, cy + half]
}

/// Each layer of an icon in the square `square` (x1, y1, x2, y2 in tiles), as `Ui::icon` lays it out: the layer's own
/// square (its top left corner moved by its shift, its size at its own scale, see `Layer::icon_box`) and its tint
/// times `tint`. In the icon's order.
fn icon_squares(layers: &[Layer], square: [f64; 4], tint: [f32; 4]) -> Vec<([f64; 4], [f32; 4])> {
    let side = square[2] - square[0];
    layers
        .iter()
        .map(|layer| {
            let ([dx, dy], [w, h]) = layer.icon_box(side);
            let (x1, y1) = (square[0] + dx, square[1] + dy);
            let layer_tint = std::array::from_fn(|c| layer.tint[c] * tint[c]);
            ([x1, y1, x1 + w, y1 + h], layer_tint)
        })
        .collect()
}

/// Puts the held preview's quality mark `out[start..]` after the preview's own sprites `out[..start]`: in their pass
/// and layer, on the row `PREVIEW_MARK_ROW`, so it draws over them and under the collision marks and cursor boxes.
/// Out of reach (`display`) it blends as the preview does (`display_placed`).
fn order_preview_mark(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize, display: bool) {
    for (key, _) in &mut out[start..] {
        key.0 = OBJECT_PASS;
        key.1 = RenderLayer::AirObject;
        key.2 = PREVIEW_MARK_ROW;
    }
    if display {
        display_placed(out, start);
    }
}

/// Moves the build preview's sprites `out[start..]` to the display pass: blended in display values after
/// the objects (the out-of-reach preview, see `SPRITE_DISPLAY`). Its shadows are dropped: a faint preview
/// casts none.
pub fn display_placed(out: &mut Vec<(SortKey, SpriteInstance)>, start: usize) {
    let mut kept = start;
    for i in start..out.len() {
        let (mut key, mut sprite) = out[i];
        if sprite.flags & SPRITE_SHADOW != 0 {
            continue;
        }
        key.0 = DISPLAY_PASS;
        sprite.flags |= SPRITE_DISPLAY;
        out[kept] = (key, sprite);
        kept += 1;
    }
    out.truncate(kept);
}

/// As `tint_placed`, and the kept sprites are ghosts. A build preview (`preview`) gets `SPRITE_GHOST` and
/// a ghost pass, so it is drawn into the ghost buffer and laid over the frame once (translucent, no darker
/// overlaps), after the objects. A placed ghost keeps its pass, layer and row, so it is drawn among the
/// objects, and gets `SPRITE_GHOST_PLACED`; its column is one less, so on a real entity's spot it sorts just
/// before that entity, which then covers it.
pub fn ghost_placed(
    out: &mut Vec<(SortKey, SpriteInstance)>,
    start: usize,
    tint: [f32; 4],
    layer: Option<RenderLayer>,
    preview: bool,
) {
    tint_placed(out, start, tint, layer, false);
    for (key, sprite) in &mut out[start..] {
        if preview {
            key.0 = GHOST_PASS;
            sprite.flags |= SPRITE_GHOST;
        } else {
            key.3 -= 1;
            sprite.flags |= SPRITE_GHOST_PLACED;
        }
    }
}

/// How strongly a visualisation shows: None when hidden. Always-drawn ones show at full strength;
/// the others show while the machine works, and fading ones also while they fade out.
fn visualisation_alpha(v: &Visualisation, m: &MachineLook) -> Option<f32> {
    if v.always {
        Some(1.0)
    } else if m.working() {
        Some(if v.fadeout { m.fade } else { 1.0 })
    } else if v.fadeout && m.fade > 0.0 {
        Some(m.fade)
    } else {
        None
    }
}

/// The status light's tint: the colour of the bridge's status when the prototype has one, else
/// the working tint while the machine works, else the idle one.
fn status_tint(w: &WorkingGraphics, m: &MachineLook, status: Option<u8>) -> [f32; 4] {
    let own = status.map(usize::from).filter(|&c| c < STATUS_COUNT).and_then(|c| w.status_colours[c]);
    match own {
        Some(colour) => colour,
        None if m.working() => w.status_working,
        None => w.status_idle,
    }
}

/// The layers to draw in a machine's module slots, each with its tint and render layer (None:
/// the entity's own). Slot `i` takes its module's picture from the first set whose `art_style`
/// matches the module's (else the first set); an empty slot takes the first set with
/// `use_for_empty_slots`, and is skipped when there's none.
fn module_layers(w: &WorkingGraphics, modules: &[Option<ModuleLook>]) -> Vec<(Layer, [f32; 4], Option<RenderLayer>)> {
    let slots = w.modules.iter().map(|s| s.slots.len()).max().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..slots {
        let module = modules.get(i).cloned().flatten();
        let set = match &module {
            Some(m) => w.modules.iter().find(|s| s.art_style == m.art_style).or(w.modules.first()),
            None => w.modules.iter().find(|s| s.use_for_empty_slots),
        };
        let Some(set) = set else { continue };
        let Some(parts) = set.slots.get(i) else { continue };
        let tier = module.as_ref().map(|m| m.tier);
        for part in parts {
            let Some(layers) = part.pick(tier, set.tier_offset, set.use_for_empty_slots) else { continue };
            let tint = match (&module, part.tint) {
                (Some(m), Some(t)) => m.tints.get(usize::from(t)).copied().unwrap_or([1.0; 4]),
                _ => [1.0; 4],
            };
            out.extend(layers.iter().map(|l| (l.clone(), tint, part.render_layer)));
        }
    }
    out
}

/// How far up (tiles) each item of a stack is drawn: 0, -0.08, -0.16, ... A stack of 0 is drawn
/// as one item.
pub fn stack_offsets(stack: u8) -> impl Iterator<Item = f64> {
    (0..stack.max(1)).map(|s| -0.08 * f64::from(s))
}

/// A stable per-position variation until the bridge sends the game's own (`graphics_variation`).
pub fn position_variation(x: i64, y: i64) -> u32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    (h & 0xffff_ffff) as u32
}

/// The index (of `count` colours) of a tree's leaf tint: the game's colour index when the bridge sent
/// one, else a colour picked from the variation.
fn tree_colour_index(variation: u32, tree_colour: Option<u32>, count: usize) -> usize {
    match tree_colour {
        Some(i) => i as usize % count,
        None => variation.rotate_left(13) as usize % count,
    }
}

/// Cuts a straight belt piece to one half along its direction of travel (`dir4`: north 0, east 1,
/// south 2, west 3): the front half when `front`, else the back half. It cuts at the picture's middle,
/// so it assumes a one-tile picture with no shift along the belt (true of the base game's belts).
fn half_belt(inst: &mut SpriteInstance, dir4: u8, front: bool) {
    let axis = usize::from(dir4.is_multiple_of(2));
    // Whether the kept half is the one with the larger coordinate (east and south fronts are).
    let high = front == (dir4 == 1 || dir4 == 2);
    let (lo, hi) = (inst.uv_min[axis], inst.uv_max[axis]);
    let mid = (lo + hi) / 2.0;
    let half = inst.size[axis] / 2.0;
    inst.size[axis] = half;
    if high {
        inst.uv_min[axis] = mid;
        // The north-west corner moves half a size on.
        let pos = inst.tile[axis] as f32 + inst.offset[axis] + half;
        inst.tile[axis] = pos.floor() as i32;
        inst.offset[axis] = pos - pos.floor();
    } else {
        inst.uv_max[axis] = mid;
    }
}

/// The tint of a puff of smoke of `colour`, `opacity` (0-1) as opaque as that. Smoke colours are premultiplied
/// (`{0.4, 0.4, 0.4, 0.4}` is white at 40%), and the sprite shader applies the alpha itself: the colour is taken back out
/// of it. Not limited to 1: a steam engine's `{0.5, 0.5, 0.5, 0.3}` lightens more than it covers.
fn smoke_tint([r, g, b, a]: [f32; 4], opacity: f32) -> [f32; 4] {
    let un = |c: f32| if a > 0.0 { c / a } else { c };
    [un(r), un(g), un(b), a * opacity]
}

/// The two tiles a splitter's belts lie on, in 1/256 tiles: its position half a tile to either side,
/// across its direction (`dir16`). The first is the one on the left of its direction of travel.
pub fn splitter_tiles(x: i64, y: i64, dir16: u8) -> [(i64, i64); 2] {
    // East and west run across the y axis; north and south across the x axis.
    let (sx, sy) = match crate::belts::dir4(dir16) {
        0 | 2 => (128, 0),
        _ => (0, 128),
    };
    [(x - sx, y - sy), (x + sx, y + sy)]
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use unleashed_assets::machines::{ModulePart, ModuleVisuals};
    use unleashed_assets::wires::{WireLook, WireStyle};
    use unleashed_protocol::{AltFilter, AltView};

    use super::*;

    fn working_graphics() -> WorkingGraphics {
        WorkingGraphics {
            replace: Vec::new(),
            visualisations: Vec::new(),
            status_working: [0.0, 1.0, 0.0, 1.0],
            status_idle: [1.0, 0.0, 0.0, 1.0],
            base_speed: 1.0,
            animation_progress: 1.0,
            random_start: false,
            modules: Vec::new(),
            status_colours: Default::default(),
        }
    }

    fn look(state: i64, fade: f32) -> MachineLook {
        MachineLook { state, fade, ..Default::default() }
    }

    #[test]
    fn a_range_circle_is_a_disc_round_its_centre_in_the_colour_above_the_decals_and_under_the_resources() {
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let colour = [0.05, 0.1, 0.05, 0.15];
        let mut out = Vec::new();
        g.place_disc([3.5, -2.25], 15.0, colour, &mut out);
        assert_eq!(out.len(), 1);
        let (key, s) = out[0];
        assert!(RenderLayer::Decals < key.1 && key.1 < RenderLayer::Resource, "{key:?}");
        assert_eq!(key.0, 0, "the ground pass");
        assert_eq!(s.flags, SPRITE_DISC);
        assert_eq!(s.size, [30.0, 30.0]);
        assert_eq!((s.uv_min, s.uv_max, s.layer), ([0.0, 0.0], [1.0, 1.0], 0));
        // The quad's centre is the disc's centre.
        let centre = [s.tile[0] as f64 + s.offset[0] as f64 + 15.0, s.tile[1] as f64 + s.offset[1] as f64 + 15.0];
        assert!((centre[0] - 3.5).abs() < 1e-6 && (centre[1] + 2.25).abs() < 1e-6, "{centre:?}");
        // Blended with its alpha, the tint gives the colour as written (premultiplied).
        for c in 0..3 {
            assert!((s.tint[c] * s.tint[3] - colour[c]).abs() < 1e-6, "channel {c}: {:?}", s.tint);
        }
        assert!((s.tint[3] - colour[3]).abs() < 1e-6);
    }

    #[test]
    fn a_smoke_tint_times_its_alpha_is_the_smokes_colour() {
        for colour in [[0.4, 0.4, 0.4, 0.4], [0.5, 0.5, 0.5, 0.3], [0.1, 0.2, 0.3, 0.6]] {
            let t = smoke_tint(colour, 0.5);
            assert!((t[3] - colour[3] * 0.5).abs() < 1e-6, "alpha of {colour:?}: {t:?}");
            for c in 0..3 {
                assert!((t[c] * t[3] - colour[c] * 0.5).abs() < 1e-6, "channel {c} of {colour:?}: {t:?}");
            }
        }
        assert_eq!(smoke_tint([0.2, 0.3, 0.4, 0.0], 1.0), [0.2, 0.3, 0.4, 0.0]);
    }

    #[test]
    fn half_belt_keeps_the_right_half() {
        let make = || SpriteInstance {
            tile: [3, 5],
            offset: [0.5, 0.0],
            size: [1.0, 1.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            ..Default::default()
        };
        // An east entrance keeps its back (west) half: same corner, half the width, left half of the picture.
        let mut a = make();
        half_belt(&mut a, 1, false);
        assert_eq!(
            (a.tile, a.offset, a.size, a.uv_min, a.uv_max),
            ([3, 5], [0.5, 0.0], [0.5, 1.0], [0.0, 0.0], [0.5, 1.0])
        );
        // An east exit keeps its front (east) half: the corner moves half a tile on.
        let mut b = make();
        half_belt(&mut b, 1, true);
        assert_eq!(
            (b.tile, b.offset, b.size, b.uv_min, b.uv_max),
            ([4, 5], [0.0, 0.0], [0.5, 1.0], [0.5, 0.0], [1.0, 1.0])
        );
        // A north entrance keeps its south half.
        let mut c = make();
        half_belt(&mut c, 0, false);
        assert_eq!((c.tile, c.size, c.uv_min, c.uv_max), ([3, 5], [1.0, 0.5], [0.0, 0.5], [1.0, 1.0]));
        // A north exit keeps its north half: same corner, top of the picture.
        let mut d = make();
        half_belt(&mut d, 0, true);
        assert_eq!((d.tile, d.size, d.uv_min, d.uv_max), ([3, 5], [1.0, 0.5], [0.0, 0.0], [1.0, 0.5]));
        // A south exit keeps its south half: the corner moves half a tile down.
        let mut e = make();
        half_belt(&mut e, 2, true);
        assert_eq!((e.tile, e.offset, e.uv_min), ([3, 5], [0.5, 0.5], [0.0, 0.5]));
        // A west entrance keeps its back (east) half: the corner moves half a tile on.
        let mut f = make();
        half_belt(&mut f, 3, false);
        assert_eq!((f.tile, f.offset, f.size, f.uv_min), ([4, 5], [0.0, 0.0], [0.5, 1.0], [0.5, 0.0]));
    }

    #[test]
    fn always_visualisations_show_whatever_the_state() {
        let v = Visualisation { always: true, fadeout: true, ..Default::default() };
        assert_eq!(visualisation_alpha(&v, &look(0, 0.0)), Some(1.0));
        assert_eq!(visualisation_alpha(&v, &look(1, 0.25)), Some(1.0));
    }

    #[test]
    fn working_visualisations_follow_the_fade() {
        let fading = Visualisation { fadeout: true, ..Default::default() };
        let steady = Visualisation::default();
        assert_eq!(visualisation_alpha(&fading, &look(1, 0.25)), Some(0.25));
        assert_eq!(visualisation_alpha(&steady, &look(1, 0.25)), Some(1.0));
    }

    #[test]
    fn idle_visualisations_fade_out_or_hide() {
        let fading = Visualisation { fadeout: true, ..Default::default() };
        let steady = Visualisation::default();
        assert_eq!(visualisation_alpha(&fading, &look(0, 0.5)), Some(0.5));
        assert_eq!(visualisation_alpha(&fading, &look(0, 0.0)), None);
        assert_eq!(visualisation_alpha(&steady, &look(0, 0.5)), None);
    }

    fn layer(additive: bool) -> Layer {
        Layer {
            rect: SpriteRect { file: Arc::from("__base__/x.png"), x: 0, y: 0, w: 32, h: 32 },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        }
    }

    fn pushed(flags: u32) -> (SortKey, SpriteInstance) {
        ((0, RenderLayer::Object, 0, 0, 0), SpriteInstance { flags, ..Default::default() })
    }

    #[test]
    fn additive_layers_mark_their_plain_sprite() {
        let mut out = vec![pushed(0)];
        mark_additive(&layer(true), &mut out);
        assert_eq!(out[0].1.flags, SPRITE_ADDITIVE);
    }

    #[test]
    fn shadow_sprites_are_not_marked_additive() {
        let mut out = vec![pushed(SPRITE_SHADOW)];
        mark_additive(&layer(true), &mut out);
        assert_eq!(out[0].1.flags, SPRITE_SHADOW);
    }

    #[test]
    fn plain_layers_are_not_marked_additive() {
        let mut out = vec![pushed(0)];
        mark_additive(&layer(false), &mut out);
        assert_eq!(out[0].1.flags, 0);
    }

    /// A picture `w` pixels wide, to tell pictures apart in the `pick_rect` tests.
    fn rect_w(w: u32) -> SpriteRect {
        SpriteRect { file: Arc::from("__base__/y.png"), x: 0, y: 0, w, h: 8 }
    }

    #[test]
    fn pick_rect_prefers_the_frame_when_it_is_ready() {
        let (now, fallback, last) = (rect_w(1), rect_w(2), rect_w(3));
        let picked = pick_rect(&now, &fallback, Some(&last), |_| true);
        assert_eq!(picked, Some(&now));
    }

    #[test]
    fn pick_rect_falls_back_to_the_first_frame() {
        let (now, fallback, last) = (rect_w(1), rect_w(2), rect_w(3));
        let picked = pick_rect(&now, &fallback, Some(&last), |r| r.w != 1);
        assert_eq!(picked, Some(&fallback));
    }

    #[test]
    fn pick_rect_keeps_the_last_picture_while_loading() {
        let (now, fallback, last) = (rect_w(1), rect_w(2), rect_w(3));
        let picked = pick_rect(&now, &fallback, Some(&last), |r| r.w == 3);
        assert_eq!(picked, Some(&last));
        // With nothing kept, nothing is drawn.
        assert_eq!(pick_rect(&now, &fallback, None, |r| r.w == 3), None);
    }

    #[test]
    fn pick_rect_draws_nothing_when_nothing_is_ready() {
        let (now, fallback, last) = (rect_w(1), rect_w(2), rect_w(3));
        assert_eq!(pick_rect(&now, &fallback, Some(&last), |_| false), None);
    }

    #[test]
    fn stacks_are_drawn_up_the_belt() {
        let offsets = |n: u8| stack_offsets(n).collect::<Vec<f64>>();
        assert_eq!(offsets(1).len(), 1);
        assert!(close(offsets(1)[0], 0.0));
        let three = offsets(3);
        assert_eq!(three.len(), 3);
        assert!(close(three[1], -0.08));
        assert!(close(three[2], -0.16));
        assert_eq!(offsets(0), offsets(1));
    }

    #[test]
    fn indication_turns_from_the_pickup_to_the_drop() {
        let turn = |drop: [f64; 2]| indication_angle([0.0, 0.0], drop);
        assert!((turn([0.0, 1.0]) - std::f32::consts::PI).abs() < 1e-6, "south");
        assert!((turn([1.0, 0.0]) - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "east");
        assert!(turn([0.0, -1.0]).abs() < 1e-6, "north");
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn status_tint_is_working_or_idle() {
        let w = working_graphics();
        assert_eq!(status_tint(&w, &look(1, 1.0), None), w.status_working);
        assert_eq!(status_tint(&w, &look(0, 0.0), None), w.status_idle);
        assert_eq!(status_tint(&w, &look(2, 1.0), None), w.status_working);
    }

    #[test]
    fn status_tint_takes_the_bridge_status_colour_when_there_is_one() {
        let mut w = working_graphics();
        w.status_colours[2] = Some([0.0; 4]);
        assert_eq!(status_tint(&w, &look(1, 1.0), Some(2)), [0.0; 4]);
        // No colour for status 1: the idle tint, as the machine isn't working.
        assert_eq!(status_tint(&w, &look(0, 0.0), Some(1)), w.status_idle);
        // A status code past the table is ignored.
        assert_eq!(status_tint(&w, &look(1, 1.0), Some(200)), w.status_working);
    }

    /// A layer whose picture is `w` pixels wide, to tell layers apart in tests.
    fn layer_w(w: u32) -> Layer {
        let mut l = layer(false);
        l.rect.w = w;
        l
    }

    /// A module part with `n` variations, variation `k` drawn as a layer `100 * (k + 1)` wide.
    fn part(has_empty_slot: bool, tint: Option<u8>, n: u32) -> ModulePart {
        ModulePart {
            has_empty_slot,
            tint,
            render_layer: None,
            variations: (0..n).map(|k| vec![layer_w(100 * (k + 1))]).collect(),
        }
    }

    /// Working graphics with one module set of one slot, the given parts and settings.
    fn module_graphics(style: &str, use_for_empty: bool, parts: Vec<ModulePart>) -> WorkingGraphics {
        let mut w = working_graphics();
        w.modules = vec![ModuleVisuals {
            art_style: style.to_string(),
            use_for_empty_slots: use_for_empty,
            tier_offset: 0,
            slots: vec![parts],
        }];
        w
    }

    fn tier_two(style: &str) -> ModuleLook {
        ModuleLook { tier: 2, art_style: style.to_string(), tints: [[0.5, 0.5, 1.0, 1.0]; 4] }
    }

    #[test]
    fn module_layers_pick_the_tier_and_tint_per_part() {
        let w = module_graphics("std", false, vec![part(true, None, 4), part(false, Some(0), 3)]);
        let layers = module_layers(&w, &[Some(tier_two("std"))]);
        assert_eq!(layers.len(), 2);
        // Part A: the empty-slot picture comes first, so tier 2 is variation 2; untinted.
        assert_eq!(layers[0].0.rect.w, 300);
        assert_eq!(layers[0].1, [1.0; 4]);
        // Part B: tier 2 is variation 1, tinted by the module's primary colour.
        assert_eq!(layers[1].0.rect.w, 200);
        assert_eq!(layers[1].1, [0.5, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn module_layers_empty_slot_uses_tier_zero_when_asked() {
        let w = module_graphics("std", true, vec![part(true, None, 4), part(false, Some(0), 3)]);
        let layers = module_layers(&w, &[None]);
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].0.rect.w, 100);
    }

    #[test]
    fn module_layers_skip_an_empty_slot_without_use_for_empty_slots() {
        let w = module_graphics("std", false, vec![part(true, None, 4)]);
        assert!(module_layers(&w, &[None]).is_empty());
    }

    #[test]
    fn module_layers_pick_the_set_by_art_style() {
        let mut w = module_graphics("std", false, vec![part(false, None, 2)]);
        // The second set has an empty-slot picture first, so its tier 2 is variation 2 (width 300).
        let mut other = module_graphics("alt", false, vec![part(true, None, 3)]).modules;
        w.modules.append(&mut other);
        let layers = module_layers(&w, &[Some(tier_two("alt"))]);
        assert_eq!(layers[0].0.rect.w, 300);
        // An unknown style falls back to the first set (tier 2 is variation 1, width 200).
        let layers = module_layers(&w, &[Some(tier_two("other"))]);
        assert_eq!(layers[0].0.rect.w, 200);
    }

    /// Whether two screen points match to within a small error.
    fn near_point(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    /// Registers every picture leaf in `v` (at its first frame and its animation's frames) as ready.
    fn ready_leaves(g: &mut Graphics, v: &serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                if o.contains_key("filename") {
                    let mut layers = Vec::new();
                    unleashed_assets::graphics::resolve(v, Selector::default(), &mut layers);
                    for l in layers {
                        let frames = l.anim.iter().flat_map(|a| a.frames.clone());
                        for rect in std::iter::once(l.rect).chain(frames) {
                            let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
                            g.regions.insert(rect, Region::Ready(region));
                        }
                    }
                }
                o.values().for_each(|x| ready_leaves(g, x));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| ready_leaves(g, x)),
            _ => {}
        }
    }

    /// A database with a pipe (its window and the window's background, tinted grey), a wall (a gate's patch
    /// that casts a shadow, a diode, a filling) and a gate (its two animations, the vertical one tinted, and a
    /// wall patch tinted). Every picture is ready.
    fn joint_graphics() -> Graphics {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let tinted = |file: &str, tint: [f32; 4]| json!({"filename": file, "width": 32, "height": 32, "tint": tint});
        let box_ = json!([[-0.5, -0.5], [0.5, 0.5]]);
        let dump = json!({
            "pipe": {"pipe": {
                "type": "pipe", "name": "pipe", "selection_box": box_,
                "pictures": {
                    "single": leaf("pipe-single.png"),
                    "straight_vertical": leaf("pipe-v.png"),
                    "straight_vertical_window": leaf("pipe-v-window.png"),
                    "vertical_window_background": tinted("pipe-bg.png", [0.5, 0.5, 0.5, 1.0]),
                },
            }},
            "wall": {"wall": {
                "type": "wall", "name": "wall", "selection_box": box_,
                "pictures": {
                    "single": leaf("wall-single.png"),
                    "straight_vertical": leaf("wall-v.png"),
                    "gate_connection_patch": {
                        "filename": "patch.png", "width": 32, "height": 32, "draw_as_shadow": true,
                    },
                    "filling": leaf("filling.png"),
                },
                "wall_diode_red": leaf("diode.png"),
                "wall_diode_green": tinted("diode-green.png", [0.0, 1.0, 0.0, 1.0]),
            }},
            "gate": {"gate": {
                "type": "gate", "name": "gate", "selection_box": box_,
                "horizontal_animation": leaf("gate-h.png"),
                "vertical_animation": tinted("gate-v.png", [0.1, 0.2, 0.3, 1.0]),
                "wall_patch": tinted("gate-patch.png", [0.25, 0.25, 0.25, 1.0]),
            }},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_leaves(&mut g, &dump);
        g
    }

    /// A machine with a fluid input to the north, drawn under it (a negative draw order), and an output to
    /// the south. Each box has a picture and a cover, tinted (0.1 .. 0.4) so a test can find them; the
    /// machine's body is untinted. Every picture is ready.
    fn machine_graphics() -> Graphics {
        let tinted = |file: &str, tint: [f32; 4]| json!({"filename": file, "width": 32, "height": 32, "tint": tint});
        let sides = |stem: &str, tint: [f32; 4]| {
            json!({
                "north": tinted(&format!("{stem}-n.png"), tint), "east": tinted(&format!("{stem}-e.png"), tint),
                "south": tinted(&format!("{stem}-s.png"), tint), "west": tinted(&format!("{stem}-w.png"), tint),
            })
        };
        let dump = json!({
            "assembling-machine": {"am": {
                "type": "assembling-machine", "name": "am", "selection_box": [[-1.5, -1.5], [1.5, 1.5]],
                "picture": tinted("am.png", [1.0; 4]),
                "fluid_boxes": [
                    {
                        "secondary_draw_orders": {"north": -1},
                        "pipe_picture": sides("in-pipe", [0.1, 0.1, 0.1, 1.0]),
                        "pipe_covers": sides("in-cover", [0.2, 0.2, 0.2, 1.0]),
                        "pipe_connections": [{"flow_direction": "input", "direction": 0, "position": [0, -1]}],
                    },
                    {
                        "pipe_picture": sides("out-pipe", [0.3, 0.3, 0.3, 1.0]),
                        "pipe_covers": sides("out-cover", [0.4, 0.4, 0.4, 1.0]),
                        "pipe_connections": [{"flow_direction": "output", "direction": 8, "position": [0, 1]}],
                    },
                ],
            }},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_leaves(&mut g, &dump);
        g
    }

    #[test]
    fn a_cover_sorts_by_its_tile_and_a_picture_under_the_machine_with_it() {
        let mut g = machine_graphics();
        // Both connections lead two tiles out (the pipe's tile is one tile off the machine's centre, and the
        // connection leads on from it), so their neighbouring tiles are 2 tiles north and south.
        let open = [[0, -512], [0, 512]];
        let am = fluid_placed("am", Fluid::World { joined: &[], open: &open, mirror: false }, None);
        let mut out = Vec::new();
        assert!(g.place(&am, &mut out));
        let key_of = |tint: [f32; 4]| {
            let found = out.iter().find(|(_, s)| s.tint == tint);
            found.expect("a sprite with that tint").0
        };
        let body = key_of([1.0; 4]);
        let north_pipe = key_of([0.1, 0.1, 0.1, 1.0]);
        let north_cover = key_of([0.2, 0.2, 0.2, 1.0]);
        let south_pipe = key_of([0.3, 0.3, 0.3, 1.0]);
        let south_cover = key_of([0.4, 0.4, 0.4, 1.0]);
        assert_eq!(body.2, am.y, "the body is keyed by the entity's row");
        // The north cover lies behind the machine, the south one in front, each by its own tile's row.
        assert_eq!(north_cover.2, am.y - 512);
        assert!(north_cover < body, "a north cover sorts before the body");
        assert_eq!(south_cover.2, am.y + 512);
        assert!(south_cover > body, "a south cover sorts after the body");
        // A picture the game draws under its machine (negative draw order) takes the cover's row, and is
        // pushed before its cover, so it stays under it.
        assert_eq!(north_pipe.2, am.y - 512, "under the machine, on the cover's row");
        assert!(north_pipe < body && north_pipe < north_cover, "before the body and before its cover");
        // A picture with the default draw order keeps the entity's row.
        assert_eq!(south_pipe.2, am.y, "a picture drawn over its machine keeps the entity's row");
    }

    #[test]
    fn a_pipe_window_draws_its_background_under_the_piece() {
        let mut g = joint_graphics();
        let mut out = Vec::new();
        let window = Placed { piece: Some("straight_vertical_window"), ..fluid_placed("pipe", Fluid::None, None) };
        assert!(g.place(&window, &mut out));
        assert_eq!(out.len(), 2, "the background and the piece");
        assert_eq!(out[0].1.tint, [0.5, 0.5, 0.5, 1.0], "the background is pushed first");
        assert_eq!(out[1].1.tint, [1.0; 4], "then the piece");
        assert_eq!(out[0].0, out[1].0, "the same key, so the stable sort keeps the background under");
        // A piece without a window, or a prototype without a background, has no background.
        let plain = Placed { piece: Some("straight_vertical"), ..fluid_placed("pipe", Fluid::None, None) };
        let mut out = Vec::new();
        assert!(g.place(&plain, &mut out));
        assert_eq!(out.len(), 1);
    }

    /// A graphics database with one item `gear` whose variations are the given layer lists, every picture ready.
    fn ground_item_graphics(variations: Vec<Vec<Layer>>) -> Graphics {
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        for layer in variations.iter().flatten() {
            g.regions.insert(
                layer.rect.clone(),
                Region::Ready(AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] }),
            );
        }
        let gear = unleashed_assets::ItemGraphics { variations, module: None };
        g.db = Some(GraphicsDb { items: HashMap::from([("gear".to_string(), gear)]), ..Default::default() });
        g
    }

    /// A one-picture layer of `size` pixels, unshifted.
    fn item_layer(file: &str, size: u32) -> Layer {
        Layer {
            rect: SpriteRect { file: Arc::from(file), x: 0, y: 0, w: size, h: size },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        }
    }

    #[test]
    fn a_ground_item_shadow_sorts_just_before_it_and_a_southern_item_after_both() {
        let mut g = ground_item_graphics(vec![vec![item_layer("gear.png", 32)]]);
        let mut north = Vec::new();
        assert!(g.place_ground_item("gear", 0, (2.0, 3.0), &mut north));
        let mut south = Vec::new();
        assert!(g.place_ground_item("gear", 0, (2.0, 3.5), &mut south));
        let (shadow, picture) = (north[0].0, north[1].0);
        assert_eq!(shadow.0, 0, "the shadow is in the ground pass, not the shadow pass");
        assert!(shadow < picture, "the shadow lies under its item");
        assert!(picture < south[0].0, "an item further south is drawn after both");
        assert!(north.iter().chain(&south).all(|(k, _)| k.0 < SHADOW_PASS), "everything is before the shadow pass");
    }

    #[test]
    fn a_ground_item_shadow_is_black_at_half_strength_and_a_32nd_of_a_tile_down_right() {
        let mut g = ground_item_graphics(vec![vec![item_layer("gear.png", 32)]]);
        let mut out = Vec::new();
        g.place_ground_item("gear", 0, (2.0, 3.0), &mut out);
        assert_eq!(out.len(), 2);
        let (_, shadow) = &out[0];
        let (_, picture) = &out[1];
        assert_eq!(shadow.tint, [0.0, 0.0, 0.0, GROUND_SHADOW_ALPHA]);
        assert_eq!(picture.tint, [1.0; 4]);
        // Each sprite's north-west corner: the tile plus the offset.
        let corner =
            |s: &SpriteInstance| (s.tile[0] as f64 + s.offset[0] as f64, s.tile[1] as f64 + s.offset[1] as f64);
        let (sx, sy) = corner(shadow);
        let (px, py) = corner(picture);
        assert!((sx - px - 1.0 / 32.0).abs() < 1e-4 && (sy - py - 1.0 / 32.0).abs() < 1e-4);
    }

    #[test]
    fn a_ground_item_has_one_shadow_however_many_layers_its_picture_has() {
        let two = vec![item_layer("gear-a.png", 32), item_layer("gear-b.png", 32)];
        let mut g = ground_item_graphics(vec![two]);
        let mut out = Vec::new();
        assert!(g.place_ground_item("gear", 0, (2.0, 3.0), &mut out));
        assert_eq!(out.len(), 3, "one shadow, then the two pictures");
        let subs: Vec<u16> = out.iter().map(|(k, _)| k.4).collect();
        assert_eq!(subs, [0, 1, 2]);
    }

    /// A storage tank whose window background (tinted grey) lies under its picture, centred one tile north of
    /// the tank's position by its window box. Every picture is ready.
    fn tank_graphics() -> Graphics {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let dump = json!({
            "storage-tank": {"tank": {
                "type": "storage-tank", "name": "tank", "selection_box": [[-1.0, -1.0], [1.0, 1.0]],
                "pictures": {
                    "picture": leaf("tank.png"),
                    "window_background": {"filename": "tank-bg.png", "width": 32, "height": 32, "tint": [0.5, 0.5, 0.5, 1.0]},
                },
                "window_bounding_box": [[-1.0, -2.0], [1.0, 0.0]],
            }},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_leaves(&mut g, &dump);
        g
    }

    /// Registers every variation 0..`count` of a sheet's pictures as ready (`ready_leaves` only has the first).
    fn ready_variations(g: &mut Graphics, v: &serde_json::Value, count: u32) {
        for variation in 0..count {
            let mut layers = Vec::new();
            unleashed_assets::graphics::resolve(v, Selector { variation, ..Default::default() }, &mut layers);
            for l in layers {
                g.regions.insert(l.rect, Region::Ready(AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] }));
            }
        }
    }

    /// A reactor with a lower layer, a body, and two heat connections (at tiles (-2, 0) and (0, 2) from it) whose
    /// joined and open patches are sheets of two variations, each tinted so a test can tell them apart. Every
    /// picture is ready.
    fn reactor_graphics() -> Graphics {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let tinted = |file: &str, tint: [f32; 4]| json!({"filename": file, "width": 32, "height": 32, "tint": tint});
        let sheet = |file: &str, tint: [f32; 4]| json!({"sheet": {"filename": file, "width": 32, "height": 32, "variation_count": 2, "tint": tint}});
        let dump = json!({
            "reactor": {"reactor": {
                "type": "reactor", "name": "reactor", "selection_box": [[-2.0, -2.0], [2.0, 2.0]],
                "picture": leaf("body.png"),
                "lower_layer_picture": tinted("lower.png", [0.1, 0.1, 0.1, 1.0]),
                "heat_buffer": {"connections": [{"position": [-2, 0]}, {"position": {"x": 0, "y": 2}}]},
                "connection_patches_connected": sheet("joined.png", [0.2, 0.2, 0.2, 1.0]),
                "connection_patches_disconnected": sheet("open.png", [0.3, 0.3, 0.3, 1.0]),
            }},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_leaves(&mut g, &dump);
        ready_variations(&mut g, &dump["reactor"]["reactor"]["connection_patches_connected"], 2);
        ready_variations(&mut g, &dump["reactor"]["reactor"]["connection_patches_disconnected"], 2);
        g
    }

    #[test]
    fn a_reactor_draws_its_patches_between_its_lower_layer_and_its_body() {
        let mut g = reactor_graphics();
        let tints = |out: &[(SortKey, SpriteInstance)]| out.iter().map(|(_, s)| s.tint).collect::<Vec<_>>();
        let place = |g: &mut Graphics, heat_joined: Option<u32>| {
            let mut out = Vec::new();
            let placed = Placed { heat_joined, ..fluid_placed("reactor", Fluid::None, None) };
            assert!(g.place(&placed, &mut out));
            out
        };
        // Connection 0 joined, connection 1 open: the lower layer, then the patches, then the body.
        let out = place(&mut g, Some(0b01));
        let lower = [0.1, 0.1, 0.1, 1.0];
        let (joined, open) = ([0.2, 0.2, 0.2, 1.0], [0.3, 0.3, 0.3, 1.0]);
        assert_eq!(tints(&out), vec![lower, joined, open, [1.0; 4]]);
        let keys: Vec<u16> = out.iter().map(|(k, _)| k.4).collect();
        assert_eq!(keys, vec![0, 0, 0, 1], "the body after the lower layer's and the patches' sub-key");
        assert!(near_point(centre_of(&out[1].1), (1.5, 3.5)), "connection 0 at (-2, 0) from the reactor's centre");
        assert!(near_point(centre_of(&out[2].1), (3.5, 5.5)), "connection 1 at (0, 2)");

        // The bits pick the patches: connection 1 joined, connection 0 open.
        let out = place(&mut g, Some(0b10));
        assert_eq!(tints(&out), vec![lower, open, joined, [1.0; 4]]);

        // No connections joined: both open. A held preview (no heat_joined) draws no patches.
        let out = place(&mut g, Some(0));
        assert_eq!(tints(&out), vec![lower, open, open, [1.0; 4]]);
        let out = place(&mut g, None);
        assert_eq!(tints(&out), vec![lower, [1.0; 4]]);
    }

    #[test]
    fn a_cliffs_lower_picture_is_on_the_floor_layer_and_its_upper_one_is_an_object() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let dump = json!({"cliff": {"cliff": {
            "type": "cliff", "name": "cliff", "selection_box": [[-2.0, -0.5], [2.0, 0.5]],
            "orientations": {"west_to_east": {
                "pictures": [leaf("upper.png")],
                "pictures_lower": [leaf("lower.png")],
            }},
        }}});
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_leaves(&mut g, &dump);
        let mut out = Vec::new();
        let placed = Placed { piece: Some("west_to_east"), ..fluid_placed("cliff", Fluid::None, None) };
        assert!(g.place(&placed, &mut out));
        // The lower picture under everything (ground pass, floor layer, so belts draw over it); the upper one in
        // the object pass, after.
        let keys: Vec<(u8, RenderLayer, u16)> = out.iter().map(|(k, _)| (k.0, k.1, k.4)).collect();
        assert_eq!(keys, vec![(0, RenderLayer::Floor, 0), (OBJECT_PASS, RenderLayer::Object, 1)]);
    }

    #[test]
    fn a_storage_tank_draws_its_window_background_under_the_picture() {
        let mut g = tank_graphics();
        let mut out = Vec::new();
        assert!(g.place(&fluid_placed("tank", Fluid::None, None), &mut out));
        assert_eq!(out.len(), 2, "the background and the picture");
        assert_eq!(out[0].1.tint, [0.5, 0.5, 0.5, 1.0], "the background is pushed first");
        assert_eq!(out[1].1.tint, [1.0; 4], "then the picture");
        assert_eq!(out[0].0, out[1].0, "the same key, so the stable sort keeps the background under");
        assert!(near_point(centre_of(&out[0].1), (3.5, 2.5)), "the window's centre, one tile north");
        assert!(near_point(centre_of(&out[1].1), (3.5, 3.5)), "the picture on the tank's tile");
    }

    #[test]
    fn a_wall_beside_a_gate_draws_the_patch_and_diode_after_its_piece() {
        let mut g = joint_graphics();
        let mut out = Vec::new();
        // A gate to the east (its side bit is E).
        let wall = WallExtras { gates: crate::joints::E, ..Default::default() };
        let placed = Placed { piece: Some("straight_vertical"), wall, ..fluid_placed("wall", Fluid::None, None) };
        assert!(g.place(&placed, &mut out));
        let piece = out.iter().find(|(k, _)| k.4 == 0).expect("the wall's piece");
        let extras: Vec<_> = out.iter().filter(|(k, _)| k.4 >= 200).collect();
        assert_eq!(extras.len(), 2, "the patch and the diode");
        assert_eq!(extras[0].0.0, SHADOW_PASS, "the patch casts its shadow in the shadow pass");
        assert_eq!(extras[1].0.0, OBJECT_PASS, "the diode is drawn over the patch");
        assert!(extras[1].0 > piece.0, "the diode sorts after the wall's piece");
        assert!(near_point(centre_of(&extras[0].1), (3.5, 3.5)), "the patch is centred on the wall");
        // Without a gate beside it, nothing extra is drawn.
        let lone = Placed { piece: Some("straight_vertical"), ..fluid_placed("wall", Fluid::None, None) };
        let mut out = Vec::new();
        assert!(g.place(&lone, &mut out));
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn a_wall_between_an_open_and_a_closed_gate_has_one_green_and_one_red_lamp() {
        let mut g = joint_graphics();
        let mut out = Vec::new();
        // Gates east (open) and west (closed): the east side's lamp is green, the west side's red.
        let wall =
            WallExtras { gates: crate::joints::E | crate::joints::W, open: crate::joints::E, ..Default::default() };
        let placed = Placed { piece: Some("straight_vertical"), wall, ..fluid_placed("wall", Fluid::None, None) };
        assert!(g.place(&placed, &mut out));
        let extras: Vec<[f32; 4]> = out.iter().filter(|(k, _)| k.4 >= 200).map(|(_, s)| s.tint).collect();
        // Each gate's patch and its lamp, the east side first.
        assert_eq!(extras.len(), 4, "two patches and two lamps");
        assert_eq!(extras.iter().filter(|t| **t == [0.0, 1.0, 0.0, 1.0]).count(), 1, "one green lamp");
        assert_eq!(extras.iter().filter(|t| **t == [1.0; 4]).count(), 3, "two patches and the red lamp, untinted");
        // A gate's lamps are never green while it is closed.
        let closed = WallExtras { open: 0, ..wall };
        let placed =
            Placed { piece: Some("straight_vertical"), wall: closed, ..fluid_placed("wall", Fluid::None, None) };
        let mut out = Vec::new();
        assert!(g.place(&placed, &mut out));
        assert!(out.iter().all(|(_, s)| s.tint != [0.0, 1.0, 0.0, 1.0]));
    }

    #[test]
    fn a_wall_block_draws_its_filling_half_a_tile_west() {
        let mut g = joint_graphics();
        let mut out = Vec::new();
        let wall = WallExtras { filling: true, ..Default::default() };
        let placed = Placed { piece: Some("straight_vertical"), wall, ..fluid_placed("wall", Fluid::None, None) };
        assert!(g.place(&placed, &mut out));
        let filling = out.iter().find(|(k, _)| k.4 == 200).expect("the filling, from sub-key 200");
        assert!(near_point(centre_of(&filling.1), (3.0, 3.5)), "centre {:?}", centre_of(&filling.1));
    }

    #[test]
    fn a_vertical_gate_takes_its_animation_and_its_patch_over_it() {
        let mut g = joint_graphics();
        let mut out = Vec::new();
        let gate = Placed {
            piece: Some("vertical_animation"),
            wall: WallExtras { patch: true, ..Default::default() },
            ..fluid_placed("gate", Fluid::None, None)
        };
        assert!(g.place(&gate, &mut out));
        assert_eq!(out.len(), 2, "the gate and its patch");
        assert_eq!(out[0].1.tint, [0.1, 0.2, 0.3, 1.0], "the vertical animation");
        assert_eq!(out[1].1.tint, [0.25, 0.25, 0.25, 1.0], "the patch");
        assert_eq!(out[1].0.4, 200, "over the gate");
        // A horizontal gate draws its horizontal animation, untinted, and no patch.
        let mut out = Vec::new();
        let horizontal = Placed { piece: Some("horizontal_animation"), ..fluid_placed("gate", Fluid::None, None) };
        assert!(g.place(&horizontal, &mut out));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1.tint, [1.0; 4]);
    }

    #[test]
    fn elbow_bends_up_between_base_and_hand() {
        // A hand 1.2 tiles along, both arm pieces 1 tile: the elbow is up and forward of the base.
        assert!(near_point(elbow((0.0, 0.0), 0.0, (1.2, 0.0), 0.0, 1.0, 1.0), (0.6, -0.8)));
    }

    #[test]
    fn elbow_on_the_line_when_out_of_reach() {
        // A hand 3 tiles away, past the arm's 2 tiles: the elbow sits half way along.
        assert!(near_point(elbow((0.0, 0.0), 0.0, (3.0, 0.0), 0.0, 1.0, 1.0), (1.5, 0.0)));
    }

    #[test]
    fn elbow_straight_south_bends_up_on_screen() {
        // The hand is south of the base, so the elbow is drawn above the straight line (smaller y).
        assert!(near_point(elbow((0.0, 0.0), 0.0, (0.0, 1.2), 0.0, 1.0, 1.0), (0.0, -0.2)));
    }

    #[test]
    fn elbow_keeps_both_segment_lengths() {
        // Reachable hands, straight east so the screen keeps the lengths: the elbow is l1 from the raised
        // base and l2 from the raised hand.
        let base = (2.0, 3.0);
        let hand = (3.5, 3.0);
        let (l1, l2) = (1.1, 0.8);
        let e = elbow(base, 0.2, hand, 0.1, l1, l2);
        let raised_base = (base.0, base.1 - 0.2);
        let raised_hand = (hand.0, hand.1 - 0.1);
        let len = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        assert!((len(raised_base, e) - l1).abs() < 1e-9);
        assert!((len(e, raised_hand) - l2).abs() < 1e-9);
    }

    #[test]
    fn elbow_of_a_folded_arm_stays_between_base_and_hand() {
        // l2 much longer than l1 and the hand near: no exact pose, the elbow stays over the line.
        let (x, y) = elbow((0.0, 0.0), 0.0, (0.3, 0.0), 0.0, 1.0, 2.0);
        assert!((0.0..=0.3).contains(&x), "x {x}");
        assert!(y < 0.0, "y {y}");
        let (x, _) = elbow((0.0, 0.0), 0.0, (0.3, 0.0), 0.0, 2.0, 0.5);
        assert!((0.0..=0.3).contains(&x), "x {x}");
    }

    #[test]
    fn elbow_with_hand_on_the_base_is_the_base() {
        // The hand is on the base (no direction to bend in): the elbow stays at the base, not NaN.
        assert!(near_point(elbow((1.0, 1.0), 0.0, (1.0, 1.0), 0.0, 1.0, 1.0), (1.0, 1.0)));
    }

    #[test]
    fn arm_elbow_rises_a_little_at_full_reach() {
        // A hand 1.2 tiles out, the inserter's reach: the elbow is 0.25 to 0.45 tiles above the ground.
        let p = arm_points((0.0, 0.0), 0.2, (1.2, 0.0), 0.0, 1.2);
        let rise = -p.elbow.1;
        assert!((0.25..=0.45).contains(&rise), "rise {rise}");
    }

    /// The two ends of a piece made by `segment`, from its midpoint, length and turn.
    fn piece_ends(piece: ((f64, f64), f32, f32)) -> ((f64, f64), (f64, f64)) {
        let (mid, length, rotation) = piece;
        let (half_x, half_y) =
            (length as f64 / 2.0 * (rotation as f64).sin(), -length as f64 / 2.0 * (rotation as f64).cos());
        ((mid.0 - half_x, mid.1 - half_y), (mid.0 + half_x, mid.1 + half_y))
    }

    #[test]
    fn arm_pieces_meet_at_the_elbow_in_every_direction() {
        // Pickup and drop for each direction, the north-facing offsets turned clockwise (north, east, south,
        // west). The hand is at the pickup, the drop and half way between.
        let turns = [
            ((0.0, -1.0), (0.0, 1.0)),
            ((1.0, 0.0), (-1.0, 0.0)),
            ((0.0, 1.0), (0.0, -1.0)),
            ((-1.0, 0.0), (1.0, 0.0)),
        ];
        let base = (2.0, 3.0);
        for (pickup, drop) in turns {
            for hand_offset in [pickup, drop, (pickup.0 / 2.0 + drop.0 / 2.0, pickup.1 / 2.0 + drop.1 / 2.0)] {
                let hand = (base.0 + hand_offset.0, base.1 + hand_offset.1);
                for lift in [0.0, 0.3, 0.6] {
                    let p = arm_points(base, ARM_BASE_HEIGHT, hand, ARM_HAND_HEIGHT + lift, 1.2);
                    let (base_start, base_end) = piece_ends(segment(p.base, p.elbow));
                    let (hand_start, hand_end) = piece_ends(segment(p.elbow, p.hand));
                    // The pieces store their lengths and turns as f32, so allow for that rounding.
                    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5;
                    assert!(same(base_start, p.base), "base {base_start:?}");
                    assert!(same(base_end, hand_start), "elbow {base_end:?} {hand_start:?}");
                    assert!(same(hand_end, p.hand), "hand {hand_end:?}");
                }
            }
        }
    }

    #[test]
    fn segment_points_from_one_end_to_the_other() {
        // Straight up on screen: a piece of length 2, no turn.
        let (mid, length, rotation) = segment((0.0, 0.0), (0.0, -2.0));
        assert!(near_point(mid, (0.0, -1.0)));
        assert!((length - 2.0).abs() < 1e-6);
        assert!(rotation.abs() < 1e-6);
    }

    /// A one-tile picture of `kind` (a 32 by 32 image at scale 1).
    fn tile_picture(kind: LayerKind) -> Layer {
        let rect = SpriteRect { file: "p.png".into(), x: 0, y: 0, w: 32, h: 32 };
        Layer {
            rect,
            scale: 1.0,
            shift: [0.0; 2],
            kind,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            anim: None,
            render_layer: None,
            mirrored: false,
        }
    }

    #[test]
    fn an_inserter_preview_arm_is_its_shadows_then_its_two_pieces_straight_up() {
        let arm = InserterArm {
            hand_base: tile_picture(LayerKind::Normal),
            hand_open: tile_picture(LayerKind::Normal),
            hand_closed: tile_picture(LayerKind::Normal),
            hand_base_shadow: Some(tile_picture(LayerKind::Shadow)),
            hand_open_shadow: Some(tile_picture(LayerKind::Shadow)),
            hand_closed_shadow: None,
            pickup: [0.0, -1.0],
            drop: [0.0, 1.2],
            rotation_speed: 0.01,
            extension_speed: 0.03,
        };
        let (shadows, pieces) = preview_arm(&arm);
        assert_eq!((shadows.len(), pieces.len()), (2, 2), "two shadows; the base piece and the hand piece");
        assert!(shadows.iter().all(|l| l.layer.tint == [1.0, 1.0, 1.0, SHADOW_STRENGTH]), "as dark as in the world");
        let out = [shadows, pieces].concat();
        assert!(out.iter().all(|l| l.layer.kind == LayerKind::Normal), "the shadows are drawn by the preview too");
        // The shadows lie on the ground, from the base (0, 0) to the hand (0, -1): their middles at -0.5.
        assert_eq!(out[0].layer.shift, [0.0, -0.5]);
        assert_eq!(out[0].height, Some(1.0), "the straight arm's shadow is as long as the way to the hand");
        assert_eq!(out[1].layer.shift, [0.0, -0.5], "the empty hand's shadow ends at the hand");
        // The pieces rise from the base to the elbow and to the hand, straight up: no turn, so no sideways shift.
        for PictureLayer { layer: piece, .. } in &out[2..] {
            assert!(piece.shift[0].abs() < 1e-6, "a north arm stands straight");
            assert!(piece.shift[1] < 0.05 && piece.shift[1] > -1.0, "between the base and the hand: {:?}", piece.shift);
        }
        // The hand piece ends at the hand, whatever its picture's length.
        let hand = &out[3];
        let tip = hand.layer.shift[1] - hand.height.unwrap() / 2.0;
        assert!((tip + 1.0).abs() < 1e-6, "the hand's tip is at the pickup place: {tip}");
        let bare = InserterArm { hand_base_shadow: None, hand_open_shadow: None, ..arm };
        assert!(preview_arm(&bare).0.is_empty(), "no shadows, no shadow layers");
    }

    #[test]
    fn splitter_belts_lie_across_an_east_facing_splitter() {
        // East (dir16 4): the two tiles are half a tile north and south of its position.
        assert_eq!(splitter_tiles(256 * 10 + 128, 256 * 5, 4), [(2688, 1152), (2688, 1408)]);
    }

    #[test]
    fn splitter_belts_lie_across_a_north_facing_splitter() {
        // North (dir16 0): the two tiles are half a tile west and east of its position.
        assert_eq!(splitter_tiles(256 * 5, 256 * 10 + 128, 0), [(1152, 2688), (1408, 2688)]);
    }

    #[test]
    fn tree_colour_index_is_the_bridge_colour_or_a_variation_pick() {
        // The game's colour index, taken modulo the colours there are.
        assert_eq!(tree_colour_index(7, Some(5), 3), 2);
        assert_eq!(tree_colour_index(7, Some(1), 3), 1);
        // Without one, the variation picks (as before the bridge sent colours).
        assert_eq!(tree_colour_index(7, None, 3), (7u32.rotate_left(13) % 3) as usize);
    }

    #[test]
    fn an_inserters_platform_takes_the_opposite_direction() {
        for d in 0..16u8 {
            assert_eq!(platform_dir16(d, true), (d + 8) % 16);
            assert_eq!(platform_dir16(d, false), d);
        }
        assert_eq!(platform_dir16(0, true), 8);
        assert_eq!(platform_dir16(12, true), 4);
    }

    /// A sprite with `flags` and `tint` on the object layer, row 0, column `x`.
    fn sprite_at(x: i64, flags: u32, tint: [f32; 4]) -> (SortKey, SpriteInstance) {
        ((0, RenderLayer::Object, 0, x, 0), SpriteInstance { flags, tint, ..Default::default() })
    }

    #[test]
    fn tint_placed_drops_shadows_lights_and_glow_and_tints_the_rest() {
        let mut out = vec![
            sprite_at(0, 0, [1.0; 4]),
            sprite_at(1, SPRITE_SHADOW, [1.0; 4]),
            sprite_at(2, 0, [1.0; 4]),
            sprite_at(3, SPRITE_LIGHT, [1.0; 4]),
            sprite_at(4, SPRITE_ADDITIVE, [1.0; 4]),
            sprite_at(5, 0, [0.5, 1.0, 1.0, 1.0]),
        ];
        let a = (out[0].0, out[0].1.tint);
        tint_placed(&mut out, 1, [1.0, 0.4, 0.4, 0.5], Some(RenderLayer::AirObject), false);
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].0, out[0].1.tint), a);
        // The kept sprites keep their order: the plain one, then the one with its own tint. They were on the
        // ground pass; with a layer they move to the object pass, first on that layer (so they draw over the
        // placed ghosts and belts, under the rest of the preview).
        assert_eq!(out[1].0, (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 2, 0));
        assert_eq!(out[1].1.tint, [1.0, 0.4, 0.4, 0.5]);
        assert_eq!(out[2].0, (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 5, 0));
        assert_eq!(out[2].1.tint, [0.5, 0.4, 0.4, 0.5]);
    }

    #[test]
    fn tint_placed_with_keep_shadows_keeps_a_shadow_as_it_is() {
        let shadow = sprite_at(1, SPRITE_SHADOW, [0.5, 0.5, 0.5, 1.0]);
        let mut out = vec![shadow, sprite_at(2, SPRITE_LIGHT, [1.0; 4]), sprite_at(3, 0, [1.0; 4])];
        tint_placed(&mut out, 0, [1.0, 0.4, 0.4, 0.5], Some(RenderLayer::AirObject), true);
        assert_eq!(out.len(), 2);
        // The shadow keeps its key, flags and tint; the light is dropped.
        assert_eq!(out[0].0, shadow.0);
        assert_eq!(out[0].1.flags, SPRITE_SHADOW);
        assert_eq!(out[0].1.tint, [0.5, 0.5, 0.5, 1.0]);
        // The plain sprite is tinted and moves to the object pass as before.
        assert_eq!(out[1].0, (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 3, 0));
        assert_eq!(out[1].1.tint, [1.0, 0.4, 0.4, 0.5]);
    }

    #[test]
    fn tint_placed_moves_only_the_ground_pass_to_the_object_pass() {
        // An object-pass sprite keeps its pass, row and column; only its layer changes.
        let mut out = vec![((OBJECT_PASS, RenderLayer::Object, 7, 3, 1), SpriteInstance::default())];
        tint_placed(&mut out, 0, [1.0; 4], Some(RenderLayer::AirObject), false);
        assert_eq!(out[0].0, (OBJECT_PASS, RenderLayer::AirObject, 7, 3, 1));
        // Without a layer a ground sprite keeps its pass and its row.
        let mut out = vec![((0, RenderLayer::Object, 9, 3, 0), SpriteInstance::default())];
        tint_placed(&mut out, 0, [1.0; 4], None, false);
        assert_eq!(out[0].0, (0, RenderLayer::Object, 9, 3, 0));
    }

    #[test]
    fn collision_mark_sits_on_its_tiles_centre_plus_the_shift() {
        let (centre, key) = collision_mark_at([3, -2], [0.0, 0.0], 7);
        assert_eq!(centre, (3.5, -1.5));
        assert_eq!(key, (OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, 7));
        let (centre, key) = collision_mark_at([3, -2], [0.25, -0.5], 0);
        assert_eq!(centre, (3.75, -2.0));
        assert_eq!(key.4, 0);
    }

    #[test]
    fn deconstruction_mark_sits_on_the_entitys_position_plus_the_shift() {
        let (centre, key) = deconstruction_mark_at(256 * 3 + 128, -256, [0.0, 0.0], 4);
        assert_eq!(centre, (3.5, -1.0));
        assert_eq!(key, (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, 256 * 3 + 128, 4));
        let (centre, _) = deconstruction_mark_at(0, 0, [0.25, -0.5], 0);
        assert_eq!(centre, (0.25, -0.5));
    }

    #[test]
    fn an_upgrade_targets_quality_mark_sits_0_34_left_and_0_36_above_the_entity() {
        let close = |got: [f64; 4], want: [f64; 4]| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9);
        // At (0, 0) the square covers x -0.34 to -0.04 and y -0.66 to -0.36.
        assert!(close(upgrade_quality_square(0, 0), [-0.34, -0.66, -0.04, -0.36]));
        // At (3, -2) tiles it moves with the entity.
        assert!(close(upgrade_quality_square(256 * 3, -256 * 2), [2.66, -2.66, 2.96, -2.36]));
    }

    #[test]
    fn an_upgrade_arrow_and_its_icon_sit_on_the_entitys_position_plus_the_arrows_shift() {
        // The arrow's shift moves both the arrow and the icon, which are centred there.
        let (centre, _) = deconstruction_mark_at(256 * 4, 256, [0.0, -0.71875], 0);
        assert_eq!(centre, (4.0, 1.0 - 0.71875));
    }

    #[test]
    fn deconstruction_marks_sort_over_the_buildings_under_the_preview() {
        let (_, mark) = deconstruction_mark_at(0, 0, [0.0, 0.0], 0);
        // A building's body (far down the map), a wire, and the build preview's collision mark.
        let building = (OBJECT_PASS, RenderLayer::Object, 1_000_000 * 256, 1_000_000 * 256, u16::MAX);
        let wire = (OBJECT_PASS, RenderLayer::Wires, 1_000_000 * 256, 1_000_000 * 256, u16::MAX);
        let preview = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, 0);
        assert!(building < mark && wire < mark && mark < preview);
    }

    #[test]
    fn collision_marks_sort_over_the_preview_under_the_cursor_boxes() {
        let (_, mark) = collision_mark_at([0, 0], [0.0, 0.0], 0);
        // A preview's ground piece (a belt), its body far down the map, and the cursor box.
        let ground = (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 0, u16::MAX);
        let body = (OBJECT_PASS, RenderLayer::AirObject, 1_000_000 * 256, 1_000_000 * 256, u16::MAX);
        let cursor = (OBJECT_PASS, RenderLayer::AirObject, i64::MAX, i64::MAX, 0);
        assert!(ground < mark && body < mark && mark < cursor);
    }

    #[test]
    fn ghost_placed_drops_shadows_and_keeps_the_rest_on_its_pass_with_the_flag() {
        let plain = sprite_at(0, 0, [1.0; 4]);
        let mut out = vec![plain, sprite_at(1, SPRITE_SHADOW, [1.0; 4]), sprite_at(2, 0, [0.5, 1.0, 1.0, 1.0])];
        ghost_placed(&mut out, 1, [1.0, 0.4, 0.4, 0.5], None, false);
        assert_eq!(out.len(), 2);
        // Before the start: untouched.
        assert_eq!(out[0].0, plain.0);
        assert_eq!(out[0].1.flags, 0);
        assert_eq!(out[0].1.tint, [1.0; 4]);
        // The kept sprite: a placed ghost, on its own pass and layer and row, one column before its entity,
        // its tint multiplied, and not a preview.
        assert_eq!(out[1].0, (0, RenderLayer::Object, 0, 1, 0));
        assert_eq!(out[1].1.flags, SPRITE_GHOST_PLACED);
        assert_eq!(out[1].1.tint, [0.5, 0.4, 0.4, 0.5]);
    }

    #[test]
    fn a_preview_is_a_ghost_after_the_objects() {
        let mut out = vec![sprite_at(0, 0, [1.0; 4]), sprite_at(1, 0, [1.0; 4])];
        ghost_placed(&mut out, 0, [1.0; 4], Some(RenderLayer::AirObject), true);
        for (key, sprite) in &out {
            assert_eq!(key.0, GHOST_PASS);
            assert_eq!(key.1, RenderLayer::AirObject);
            assert_eq!(sprite.flags, SPRITE_GHOST);
        }
    }

    #[test]
    fn passes_sort_ground_shadows_areas_objects_display_ghost_previews_then_lights() {
        const { assert!(SHADOW_PASS < AREA_PASS && AREA_PASS < OBJECT_PASS) };
        const { assert!(OBJECT_PASS < DISPLAY_PASS && DISPLAY_PASS < GHOST_PASS && GHOST_PASS < LIGHT_PASS) };
        let mut keys: Vec<SortKey> = vec![
            (LIGHT_PASS, RenderLayer::Object, 0, 0, 0),
            (GHOST_PASS, RenderLayer::Object, 0, 0, 0),
            (DISPLAY_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, 0),
            (OBJECT_PASS, RenderLayer::AirObject, i64::MAX - 1, i64::MAX - 1, 0),
            (AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, 0),
            (SHADOW_PASS, RenderLayer::Object, 0, 0, 0),
            (0, RenderLayer::Object, 0, 0, 0),
        ];
        keys.sort();
        let passes: Vec<u8> = keys.iter().map(|k| k.0).collect();
        assert_eq!(passes, [0, SHADOW_PASS, AREA_PASS, OBJECT_PASS, DISPLAY_PASS, GHOST_PASS, LIGHT_PASS]);
    }

    #[test]
    fn display_placed_moves_to_the_display_pass_and_flags() {
        let mut out = vec![
            ((OBJECT_PASS, RenderLayer::AirObject, 10, 20, 0), SpriteInstance { flags: 0, ..Default::default() }),
            (
                (OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 2, 0, 1),
                SpriteInstance { flags: SPRITE_ADDITIVE, ..Default::default() },
            ),
        ];
        display_placed(&mut out, 0);
        assert_eq!(out[0].0, (DISPLAY_PASS, RenderLayer::AirObject, 10, 20, 0));
        assert_eq!(out[1].0, (DISPLAY_PASS, RenderLayer::AirObject, i64::MIN + 2, 0, 1));
        assert_eq!(out[0].1.flags, SPRITE_DISPLAY);
        assert_eq!(out[1].1.flags, SPRITE_ADDITIVE | SPRITE_DISPLAY);
    }

    #[test]
    fn display_placed_drops_the_shadows_of_an_out_of_reach_preview() {
        // A sprite before the preview's start is left alone, shadow or not.
        let before = sprite_at(0, SPRITE_SHADOW, [1.0; 4]);
        let mut out = vec![before, sprite_at(1, SPRITE_SHADOW, [1.0; 4]), sprite_at(2, 0, [1.0; 4])];
        display_placed(&mut out, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, before.0);
        assert_eq!(out[0].1.flags, SPRITE_SHADOW);
        // The preview's own shadow is gone; the rest is in the display pass.
        assert_eq!(out[1].0, (DISPLAY_PASS, RenderLayer::Object, 0, 2, 0));
        assert_eq!(out[1].1.flags, SPRITE_DISPLAY);
    }

    #[test]
    fn tint_placed_without_a_layer_keeps_the_layers() {
        let mut out = vec![sprite_at(0, 0, [1.0; 4]), sprite_at(1, 0, [1.0; 4])];
        tint_placed(&mut out, 0, [1.0, 0.5, 1.0, 1.0], None, false);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|(key, _)| key.1 == RenderLayer::Object));
        assert_eq!(out[1].1.tint, [1.0, 0.5, 1.0, 1.0]);
    }

    /// A `Graphics` whose Alt-mode pictures are all loaded: the blot, the sign, the arrow and the any-quality sprite,
    /// and one 32 pixel picture for every item, recipe, fluid and quality the tests name. Each is a copy of the arrow;
    /// the any-quality one has the size and scale of the game's.
    fn alt_graphics() -> Graphics {
        let pic = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let dump = json!({"utility-sprites": {"default": {
            "entity_info_dark_background": pic("blot.png"), "filter_blacklist": pic("sign.png"),
            "indication_arrow": pic("arrow.png"),
        }}});
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let mut db = GraphicsDb::from_dump(&dump);
        let layer = db.indication_arrow.clone().expect("the arrow");
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let mut rects = vec![layer.rect.clone()];
        rects.extend(db.entity_info_dark_background.iter().chain(&db.filter_blacklist).map(|l| l.rect.clone()));
        db.gui.icons.insert("iron-plate".into(), vec![layer.clone()]);
        db.gui.icons.insert("gear".into(), vec![layer.clone()]);
        db.gui.recipe_icons.insert("gear".into(), vec![layer.clone()]);
        // As the game's: 64 pixels at scale 0.25, so half a tile until it is fitted to its square.
        let mut any = layer.clone();
        (any.rect.w, any.rect.h, any.scale) = (64, 64, 0.25);
        db.gui.any_quality = vec![any];
        db.gui.qualities.insert(
            "normal".into(),
            unleashed_assets::gui::Quality {
                icon: vec![layer.clone()],
                colour: [1.0; 4],
                level: 0,
                order: "a".into(),
                draws_mark: false,
            },
        );
        db.quality_marks.insert("rare".into(), vec![layer.clone()]);
        for layers in db.gui.icons.values().chain(db.gui.qualities.values().map(|q| &q.icon)) {
            rects.extend(layers.iter().map(|l| l.rect.clone()));
        }
        rects.extend(db.gui.any_quality.iter().map(|l| l.rect.clone()));
        for r in rects {
            g.regions.insert(r, Region::Ready(region));
        }
        g.db = Some(db);
        g
    }

    /// A filter of `name` in `quality` (None: normal), in the comparator `=`.
    fn filter(name: &str, quality: Option<&str>) -> AltFilter {
        AltFilter { name: name.into(), quality: quality.map(str::to_owned), comparator: "=".into() }
    }

    /// A building at the origin facing north, showing `view`, with the sides of its selection box.
    fn alt_building(view: &AltView) -> alt_icons::Building<'_> {
        alt_icons::Building {
            x: 0,
            y: 0,
            name: "test-building",
            dir: 0,
            sel: [-1.0, -1.0, 1.0, 1.0],
            view: Some(view),
            chest: &[],
            fluid: None,
            machine: None,
            rows: &[],
        }
    }

    #[test]
    fn alt_mode_icons_are_smooth_and_nothing_else_is_drawn_with_the_flag() {
        let mut g = alt_graphics();
        let view = AltView::Recipe { recipe: "gear".into(), quality: Some("rare".into()) };
        let mut out = Vec::new();
        assert!(g.place_alt(&alt_building(&view), &mut out), "a recipe icon is shown");
        assert!(!out.is_empty());
        assert!(out.iter().all(|(_, s)| s.flags & SPRITE_SMOOTH != 0), "every Alt-mode sprite is smooth");
        // A picture of the game's own objects, which is not Alt mode's, is drawn without the flag.
        let mut plain = Vec::new();
        let arrow = g.db.as_ref().and_then(|db| db.indication_arrow.clone()).expect("the arrow");
        let key = (OBJECT_PASS, RenderLayer::Object, 0, 0, 0);
        g.push_layer(&arrow.rect, (0.0, 0.0), [1.0, 1.0], 0.0, [1.0; 4], key, &mut plain);
        assert!(!plain.is_empty(), "the picture is drawn");
        assert!(plain.iter().all(|(_, s)| s.flags & SPRITE_SMOOTH == 0), "another picture is not");
    }

    #[test]
    fn an_any_quality_mark_fills_its_square() {
        let mut g = alt_graphics();
        let view = AltView::Filters { filters: vec![filter("gear", Some(""))], blacklist: false };
        let mut out = Vec::new();
        g.place_alt(&alt_building(&view), &mut out);
        // The mark is the last sprite: 0.467 of the icon's drawn side (0.9 of 1), so 0.4203 square.
        let (_, mark) = out.last().expect("the any-quality mark");
        assert!((mark.size[0] - 0.4203).abs() < 1e-3 && (mark.size[1] - 0.4203).abs() < 1e-3, "{:?}", mark.size);
        // Its left and bottom edges are 0.489 of the drawn side from the icon's middle.
        let [x, y] = corner_of(mark);
        assert!((x + 0.4401).abs() < 1e-3 && (y - 0.0198).abs() < 1e-3, "({x}, {y})");
    }

    /// A sprite's north-west corner in tiles.
    fn corner_of(s: &SpriteInstance) -> [f32; 2] {
        [s.tile[0] as f32 + s.offset[0], s.tile[1] as f32 + s.offset[1]]
    }

    #[test]
    fn a_splitters_arrow_is_moved_forward_by_its_pictures_sink() {
        let mut g = alt_graphics();
        let view = AltView::Splitter {
            filter: None,
            input: unleashed_protocol::Side::Left,
            output: unleashed_protocol::Side::None,
        };
        let mut out = Vec::new();
        assert!(g.place_alt(&alt_building(&view), &mut out), "the input's arrow is shown");
        assert_eq!(out.len(), 1);
        let s = &out[0].1;
        // The building's icon scale is 1, so the arrow is one tile square, with its visible middle at (-0.5, 0.25).
        assert!((s.size[0] - 1.0).abs() < 1e-4 && (s.size[1] - 1.0).abs() < 1e-4, "{:?}", s.size);
        let [x, y] = corner_of(s);
        assert!((x + 1.0).abs() < 1e-4 && (y - (0.25 - 3.0 / 64.0 - 0.5)).abs() < 1e-4, "({x}, {y})");
    }

    #[test]
    fn a_normal_quality_alone_is_drawn_with_its_own_picture_at_0_875() {
        let mut g = alt_graphics();
        let view = AltView::Filters { filters: vec![filter("", Some("normal"))], blacklist: false };
        let mut out = Vec::new();
        assert!(g.place_alt(&alt_building(&view), &mut out), "the quality's icon is shown");
        let picture = out.iter().find(|(_, s)| (s.size[0] - 0.875).abs() < 1e-3).expect("the quality's picture");
        assert!((picture.1.size[1] - 0.875).abs() < 1e-3);
    }

    #[test]
    fn a_building_whose_icons_have_no_picture_is_not_shown() {
        let mut g = alt_graphics();
        let view = AltView::Filters { filters: vec![], blacklist: true };
        let mut out = Vec::new();
        assert!(!g.place_alt(&alt_building(&view), &mut out), "an empty blacklist shows nothing");
        assert!(out.is_empty());
    }

    /// A `Graphics` with one inserter (plain pictures, 32 pixels square) whose every picture is "loaded".
    fn inserter_graphics() -> Graphics {
        let pic = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let dump = json!({"inserter": {"inserter": {
            "type": "inserter", "name": "inserter", "selection_box": [[-0.15, -0.15], [0.15, 0.15]],
            "platform_picture": pic("platform.png"),
            "hand_base_picture": pic("base.png"), "hand_open_picture": pic("open.png"),
            "hand_base_shadow": pic("base-shadow.png"), "hand_open_shadow": pic("open-shadow.png"),
            "pickup_position": [0.0, -1.0], "insert_position": [0.0, 1.2],
        }}, "utility-sprites": {"default": {
            "indication_line": pic("line.png"), "indication_arrow": pic("arrow.png"),
        }}});
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let db = GraphicsDb::from_dump(&dump);
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let ent = db.entities.get("inserter").expect("the inserter");
        let arm = ent.inserter.as_ref().expect("its arm");
        let mut rects = vec![arm.hand_base.rect.clone(), arm.hand_open.rect.clone()];
        rects.extend(arm.hand_base_shadow.iter().chain(&arm.hand_open_shadow).map(|l| l.rect.clone()));
        rects.extend(db.indication_line.iter().chain(&db.indication_arrow).map(|l| l.rect.clone()));
        let mut main = Vec::new();
        ent.resolve(Selector::default(), &mut main);
        rects.extend(main.iter().map(|l| l.rect.clone()));
        for r in rects {
            g.regions.insert(r, Region::Ready(region));
        }
        g.db = Some(db);
        g
    }

    fn inserter_placed<'a>(tint: Option<[f32; 4]>, layer: Option<RenderLayer>, ghost: bool) -> Placed<'a> {
        Placed {
            name: "inserter",
            x: 256 * 3 + 128,
            y: 256 * 3 + 128,
            dir16: 0,
            variation: 0,
            tree_colour: None,
            amount: None,
            belt_output: false,
            splitter: false,
            underground: false,
            belt: BeltShape::Straight,
            frame: 0,
            lit: None,
            machine: None,
            status: None,
            modules: &[],
            orientation: None,
            hand: None,
            held_item: None,
            mover: None,
            tint,
            layer,
            ghost,
            fluid: Fluid::None,
            piece: None,
            wall: WallExtras::default(),
            heat_joined: None,
            ghost_ends: &[],
        }
    }

    /// The arm sprites (sub keys of the arm's pieces: past the platform's one layer) out of `out`.
    fn arm_sprites(out: &[(SortKey, SpriteInstance)]) -> usize {
        out.iter().filter(|(key, _)| key.4 >= 1 && key.0 != SHADOW_PASS).count()
    }

    #[test]
    fn a_tinted_or_ghost_inserter_keeps_its_arm() {
        let mut g = inserter_graphics();
        let tint = [0.5, 1.0, 0.5, 0.6];
        let mut plain = Vec::new();
        assert!(g.place(&inserter_placed(None, None, false), &mut plain));
        let mut preview = Vec::new();
        assert!(g.place(&inserter_placed(Some(tint), Some(RenderLayer::AirObject), false), &mut preview));
        let mut ghost = Vec::new();
        assert!(g.place(&inserter_placed(Some(tint), None, true), &mut ghost));
        let want = arm_sprites(&plain);
        assert_eq!(want, 2, "a base piece and a hand piece");
        assert_eq!(arm_sprites(&preview), want, "the preview");
        assert_eq!(arm_sprites(&ghost), want, "the ghost");
    }

    #[test]
    fn a_plain_entity_and_its_wires_are_in_the_object_pass() {
        let mut g = inserter_graphics();
        let mut out = Vec::new();
        assert!(g.place(&inserter_placed(None, None, false), &mut out));
        // The platform is on the floor (the ground pass); the arm and its hand are objects.
        let objects: Vec<_> = out.iter().filter(|(k, s)| s.flags & SPRITE_SHADOW == 0 && k.0 != 0).collect();
        assert!(!objects.is_empty(), "the inserter's arm");
        assert!(objects.iter().all(|(k, _)| k.0 == OBJECT_PASS));

        // A wire with a copper piece and a shadow piece, both in their own passes.
        let mut g = wire_graphics();
        let mut wires = Vec::new();
        let ends = WireEnds { a: [0.0, 0.0], b: [3.0, 0.0], shadow_a: [0.0, 0.1], shadow_b: [3.0, 0.1] };
        g.place_wires(&[ends], &mut wires);
        let passes: Vec<u8> = wires.iter().map(|(k, _)| k.0).collect();
        assert!(passes.contains(&OBJECT_PASS), "the copper wire");
        assert!(passes.contains(&SHADOW_PASS), "the wire's shadow");
        assert!(passes.iter().all(|&p| p == OBJECT_PASS || p == SHADOW_PASS));
    }

    #[test]
    fn a_gap_is_one_picture_per_tile_strictly_between_the_entrance_and_the_partner() {
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let gap = Layer {
            rect: SpriteRect { file: std::sync::Arc::from("gap.png"), x: 0, y: 0, w: 32, h: 32 },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        };
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        g.regions.insert(gap.rect.clone(), Region::Ready(region));
        // A partner n tiles east of the entrance at [0, 0]: the n - 1 tiles between get a picture.
        for (n, pictures) in [(1u32, 0usize), (2, 1), (5, 4)] {
            let mut out = Vec::new();
            g.place_gap(&gap, [0, 0], 1, 1, n, [1.0; 4], &mut out);
            assert_eq!(out.len(), pictures, "for a partner {n} tiles on");
            for (i, (_, s)) in out.iter().enumerate() {
                assert_eq!(s.tile, [i as i32 + 1, 0]);
                assert!((s.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_supply_area_is_a_square_of_twice_the_supply_distance() {
        let picture = Layer {
            rect: SpriteRect { file: Arc::from("supply.png"), x: 0, y: 0, w: 64, h: 64 },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        };
        let power = unleashed_assets::power::PowerDb {
            radius_picture: HashMap::from([("pole".to_string(), picture.clone())]),
            ..Default::default()
        };
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.regions
            .insert(picture.rect.clone(), Region::Ready(AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] }));
        g.db = Some(GraphicsDb { power, ..Default::default() });

        let mut out = Vec::new();
        g.place_supply_area("pole", [4.5, 4.5], 2.5, None, 3, &mut out);
        assert_eq!(out.len(), 1, "one sprite");
        let (key, sprite) = &out[0];
        assert_eq!(*key, (AREA_PASS, RenderLayer::AirObject, i64::MIN, i64::MIN, 3));
        assert!(sprite.flags & SPRITE_AREA != 0, "a display-value overlay");
        assert_eq!(sprite.tint, [1.0, 1.0, 1.0, 0.275]);
        assert_eq!(sprite.size, [5.0, 5.0]);

        // A held pole's own area: the held preview's tint, at its own alpha.
        let mut held = Vec::new();
        g.place_supply_area("pole", [4.5, 4.5], 2.5, Some([0.4, 1.0, 0.4, 1.0]), 4, &mut held);
        assert_eq!(held.len(), 1, "one sprite");
        assert_eq!(held[0].1.tint, [0.4, 1.0, 0.4, 0.8]);

        // An entity without a supply picture draws nothing.
        let mut none = Vec::new();
        g.place_supply_area("bare", [0.0, 0.0], 2.5, None, 0, &mut none);
        assert!(none.is_empty());
    }

    /// A wire graphics database: a flat copper wire and shadow, each one region ready.
    fn wire_graphics() -> Graphics {
        let strip = |file: &str| Layer {
            rect: SpriteRect { file: std::sync::Arc::from(file), x: 0, y: 0, w: 32, h: 4 },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        };
        let (copper, shadow) = (strip("copper.png"), strip("shadow.png"));
        let look = |strip: &Layer| WireLook { strip: strip.clone(), sag: vec![0.0; 33] };
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let db = GraphicsDb {
            wires: Some(WireStyle { copper: look(&copper), shadow: look(&shadow) }),
            ..Default::default()
        };
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        for layer in [&copper, &shadow] {
            g.regions.insert(layer.rect.clone(), Region::Ready(region));
        }
        g.db = Some(db);
        g
    }

    #[test]
    fn a_placed_ghost_sorts_before_an_ordinary_entity() {
        let mut g = inserter_graphics();
        let mut out = Vec::new();
        assert!(g.place(&inserter_placed(None, None, false), &mut out));
        let tint = [0.5, 1.0, 0.5, 0.6];
        assert!(g.place(&inserter_placed(Some(tint), None, true), &mut out));
        out.sort_by_key(|(k, _)| *k);
        let first_object =
            out.iter().position(|(k, s)| k.0 == OBJECT_PASS && s.flags & SPRITE_GHOST_PLACED == 0).expect("the entity");
        let last_ghost = out.iter().rposition(|(_, s)| s.flags & SPRITE_GHOST_PLACED != 0).expect("the ghost");
        assert!(last_ghost < first_object, "the ghost's sprites come before the entity's");
    }

    #[test]
    fn inserter_marks_run_from_the_pickup_to_the_drop() {
        let mut g = inserter_graphics();
        let centre = |s: &SpriteInstance| {
            (
                s.tile[0] as f64 + s.offset[0] as f64 + s.size[0] as f64 / 2.0,
                s.tile[1] as f64 + s.offset[1] as f64 + s.size[1] as f64 / 2.0,
            )
        };
        let marks = |g: &mut Graphics, dir16: u8| {
            let mut out = Vec::new();
            g.place_inserter_marks("inserter", 256 * 10, 256 * 20, dir16, &mut out);
            out
        };
        // Facing south (dir16 8): the prototype's pickup (0, -1) lies north and the drop (0, 1.2) south
        // turned by a half turn, so the hand moves north: rotation 0.
        let out = marks(&mut g, 8);
        assert_eq!(out.len(), 2);
        let (line, arrow) = (&out[0], &out[1]);
        assert_eq!((line.0.4, arrow.0.4), (0, 1));
        assert_eq!(line.0.1, RenderLayer::AirObject);
        let (lc, ac) = (centre(&line.1), centre(&arrow.1));
        // The held markers sit nearer the inserter than the points, at 0.75 of the sprite's size.
        assert!((lc.0 - 10.0).abs() < 1e-5 && (lc.1 - 20.61).abs() < 1e-5, "line {lc:?}");
        assert!((ac.0 - 10.0).abs() < 1e-5 && (ac.1 - 19.28).abs() < 1e-5, "arrow {ac:?}");
        let (line_full, arrow_full) = full_marks_size(&g);
        assert!((line.1.size[0] - 0.75 * line_full[0]).abs() < 1e-6, "line size {:?}", line.1.size);
        assert!((arrow.1.size[1] - 0.75 * arrow_full[1]).abs() < 1e-6, "arrow size {:?}", arrow.1.size);
        assert!(line.1.rotation.abs() < 1e-6 && arrow.1.rotation.abs() < 1e-6);
        // Facing west (dir16 12): the hand moves east, a quarter turn clockwise.
        let out = marks(&mut g, 12);
        assert!((out[1].1.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((centre(&out[1].1).0 - 10.72).abs() < 1e-5);
        // Facing north (dir16 0): south, half a turn.
        let out = marks(&mut g, 0);
        assert!((out[0].1.rotation.abs() - std::f32::consts::PI).abs() < 1e-6);
    }

    /// The full size (tiles) of the indication line and the arrow in `g`'s database.
    fn full_marks_size(g: &Graphics) -> ([f32; 2], [f32; 2]) {
        let db = g.db.as_ref().expect("the database");
        let line = db.indication_line.as_ref().expect("a line").size_tiles();
        let arrow = db.indication_arrow.as_ref().expect("an arrow").size_tiles();
        (line, arrow)
    }

    #[test]
    fn indication_without_an_inset_or_scale_sits_on_its_points() {
        let mut g = inserter_graphics();
        let mut out = Vec::new();
        g.place_indication([10.0, 21.0], [10.0, 18.8], [0.0, 0.0], 1.0, 0, &mut out);
        assert_eq!(out.len(), 2);
        let (line_full, arrow_full) = full_marks_size(&g);
        let centre = |s: &SpriteInstance| {
            (
                s.tile[0] as f64 + s.offset[0] as f64 + s.size[0] as f64 / 2.0,
                s.tile[1] as f64 + s.offset[1] as f64 + s.size[1] as f64 / 2.0,
            )
        };
        let (lc, ac) = (centre(&out[0].1), centre(&out[1].1));
        assert!((lc.0 - 10.0).abs() < 1e-5 && (lc.1 - 21.0).abs() < 1e-5, "line {lc:?}");
        assert!((ac.0 - 10.0).abs() < 1e-5 && (ac.1 - 18.8).abs() < 1e-5, "arrow {ac:?}");
        assert_eq!(out[0].1.size, line_full);
        assert_eq!(out[1].1.size, arrow_full);
    }

    #[test]
    fn inserter_marks_need_an_arm() {
        let mut g = inserter_graphics();
        let mut out = Vec::new();
        g.place_inserter_marks("chest", 0, 0, 0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn a_hand_near_the_elbow_keeps_half_its_picture() {
        // North-facing rest: the elbow almost on the hand (0.117 apart) on screen.
        let (mid, length, rotation) = hand_piece((0.0, 0.1), (0.0, 1.0), (0.0, 0.0), 1.28);
        assert!((length as f64 - 0.64).abs() < 1e-6, "length {length}");
        assert!(rotation.abs() < 1e-6 || (rotation.abs() - std::f32::consts::PI).abs() < 1e-6);
        // The tip stays at the hand.
        let (_, tip) = piece_ends((mid, length, rotation));
        assert!(tip.0.abs() < 1e-6 && tip.1.abs() < 1e-6, "tip {tip:?}");
        // A longer segment is unchanged.
        let (mid, length, rotation) = hand_piece((0.0, 0.0), (0.0, 0.0), (1.0, 0.0), 1.28);
        assert_eq!((mid, length), ((0.5, 0.0), 1.0));
        assert!((rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Everything on the hand: north.
        let (mid, _, rotation) = hand_piece((2.0, 2.0), (2.0, 2.0), (2.0, 2.0), 1.0);
        assert!(rotation.abs() < 1e-6 && (mid.1 - 2.25).abs() < 1e-9);
    }

    /// Registers every picture of the fluid test database as ready (one region for all of them).
    fn ready_fluid_pictures(g: &mut Graphics) {
        let mut layers = Vec::new();
        let db = g.db.as_ref().expect("the database");
        for entity in db.entities.values() {
            for dir16 in [0, 4, 8, 12] {
                entity.resolve(Selector { dir16, ..Selector::default() }, &mut layers);
            }
        }
        for boxes in db.fluid.by_name.values() {
            for conn in &boxes.conns {
                for picture in [&conn.picture, &conn.covers].into_iter().flatten() {
                    for dir16 in [0, 4, 8, 12] {
                        unleashed_assets::graphics::resolve(
                            picture,
                            Selector { dir16, ..Selector::default() },
                            &mut layers,
                        );
                    }
                }
            }
        }
        layers.extend(db.fluid_arrow.clone());
        layers.extend(db.fluid_arrow_both.clone());
        let rects: Vec<SpriteRect> = layers.into_iter().map(|l| l.rect).collect();
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        for rect in rects {
            g.regions.insert(rect, Region::Ready(region));
        }
    }

    /// A graphics database with two fluid prototypes, each with pictures ready. `pump` has one output
    /// connection to the south, with a cover and no pipe picture (as an offshore pump's). `stub` has one
    /// input connection to the south, with a pipe picture and a cover. Both have a 1 x 1 main picture.
    fn fluid_graphics() -> Graphics {
        let pic = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let sides = |stem: &str| {
            json!({
                "north": pic(&format!("{stem}-n.png")), "east": pic(&format!("{stem}-e.png")),
                "south": pic(&format!("{stem}-s.png")), "west": pic(&format!("{stem}-w.png")),
            })
        };
        let dump = json!({
            "offshore-pump": {
                "pump": {
                    "type": "offshore-pump", "name": "pump", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("pump.png"),
                    "fluid_box": {
                        "pipe_covers": sides("cover"),
                        "pipe_connections": [{"flow_direction": "output", "direction": 8, "position": [0, 0]}],
                    },
                },
                "stub": {
                    "type": "offshore-pump", "name": "stub", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("stub.png"),
                    "fluid_box": {
                        "pipe_picture": sides("pipe"),
                        "pipe_covers": sides("cover"),
                        "pipe_connections": [{"flow_direction": "input", "direction": 8, "position": [0, 0]}],
                    },
                },
                "floor-stub": {
                    "type": "offshore-pump", "name": "floor-stub", "render_layer": "floor",
                    "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("stub.png"),
                    "fluid_box": {
                        "pipe_picture": sides("pipe"),
                        "pipe_covers": sides("cover"),
                        "pipe_connections": [{"flow_direction": "input", "direction": 8, "position": [0, 0]}],
                    },
                },
                "shut": {
                    "type": "offshore-pump", "name": "shut", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("shut.png"),
                    "fluid_boxes_off_when_no_fluid_recipe": true,
                    "fluid_box": {
                        "pipe_picture": sides("pipe"),
                        "pipe_covers": sides("cover"),
                        "pipe_connections": [{"flow_direction": "input", "direction": 8, "position": [0, 0]}],
                    },
                },
                "hidden": {
                    "type": "offshore-pump", "name": "hidden", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("hidden.png"),
                    "fluid_box": {
                        "hide_connection_info": true,
                        "pipe_covers": sides("cover"),
                        "pipe_connections": [{"flow_direction": "output", "direction": 8, "position": [0, 0]}],
                    },
                },
            },
            "pipe-to-ground": {
                "ptg": {
                    "type": "pipe-to-ground", "name": "ptg", "selection_box": [[-0.5, -0.5], [0.5, 0.5]],
                    "picture": pic("ptg.png"),
                },
            },
            "utility-sprites": {"default": {
                "fluid_indication_arrow": pic("arrow.png"),
                "fluid_indication_arrow_both_ways": pic("arrow-both.png"),
            }},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        g.db = Some(GraphicsDb::from_dump(&dump));
        ready_fluid_pictures(&mut g);
        g
    }

    /// A fluid test entity, `name`, at tile (3, 3) facing north.
    fn fluid_placed<'a>(name: &'a str, fluid: Fluid<'a>, tint: Option<[f32; 4]>) -> Placed<'a> {
        Placed {
            name,
            x: 3 * 256 + 128,
            y: 3 * 256 + 128,
            dir16: 0,
            variation: 0,
            tree_colour: None,
            amount: None,
            belt_output: false,
            splitter: false,
            underground: false,
            belt: BeltShape::Straight,
            frame: 0,
            lit: None,
            machine: None,
            status: None,
            modules: &[],
            orientation: None,
            hand: None,
            held_item: None,
            mover: None,
            tint,
            layer: tint.map(|_| RenderLayer::AirObject),
            ghost: false,
            fluid,
            piece: None,
            wall: WallExtras::default(),
            heat_joined: None,
            ghost_ends: &[],
        }
    }

    /// A sprite's centre, in tiles.
    fn centre_of(s: &SpriteInstance) -> (f64, f64) {
        (
            s.tile[0] as f64 + s.offset[0] as f64 + s.size[0] as f64 / 2.0,
            s.tile[1] as f64 + s.offset[1] as f64 + s.size[1] as f64 / 2.0,
        )
    }

    /// The fluid sprites out of `out` (the ones keyed past the entity's own layers).
    fn fluid_sprites(out: &[(SortKey, SpriteInstance)]) -> Vec<SpriteInstance> {
        out.iter().filter(|(key, _)| key.4 >= 400).map(|(_, s)| *s).collect()
    }

    #[test]
    fn a_preview_draws_each_connections_cover_and_one_arrow() {
        let mut g = fluid_graphics();
        let tint = [0.5, 1.0, 0.5, 0.6];
        let mut out = Vec::new();
        let preview = Fluid::Preview { mirror: false, arrows: true };
        assert!(g.place(&fluid_placed("pump", preview, Some(tint)), &mut out));
        let fluid = fluid_sprites(&out);
        assert_eq!(fluid.len(), 2, "the cover and one arrow");
        // The cover sits on the tile the connection leads to, south of the pump: (3.5, 4.5), tinted.
        let cover = fluid.iter().find(|s| s.rotation == 0.0).expect("the cover");
        assert!(near_point(centre_of(cover), (3.5, 4.5)), "cover at {:?}", centre_of(cover));
        assert_eq!(cover.tint, tint);
        // The arrow sits between the pump's tile and the one it leads to, turned south (PI) and untinted.
        let arrow = fluid.iter().find(|s| s.rotation != 0.0).expect("the arrow");
        assert!(near_point(centre_of(arrow), (3.5, 4.0)), "arrow at {:?}", centre_of(arrow));
        assert!((arrow.rotation - std::f32::consts::PI).abs() < 1e-6);
        assert_eq!(arrow.tint, [1.0; 4]);
    }

    #[test]
    fn a_preview_of_a_prototype_with_boxes_off_without_a_recipe_draws_no_pipes_and_no_arrows() {
        let mut g = fluid_graphics();
        let mut out = Vec::new();
        let preview = Fluid::Preview { mirror: false, arrows: true };
        assert!(g.place(&fluid_placed("shut", preview, None), &mut out));
        // The boxes are off, so the preview has no picture, no cover and no arrow.
        assert!(fluid_sprites(&out).is_empty(), "no picture, cover or arrow");
        // A placed one still draws its picture and cover.
        let open = [[0, 256]];
        let mut out = Vec::new();
        let world = Fluid::World { joined: &[], open: &open, mirror: false };
        assert!(g.place(&fluid_placed("shut", world, None), &mut out));
        assert_eq!(fluid_sprites(&out).len(), 2, "the picture and the cover");
    }

    #[test]
    fn a_placed_pipe_to_ground_is_drawn_after_shadows() {
        let mut g = fluid_graphics();
        let mut out = Vec::new();
        assert!(g.place(&fluid_placed("ptg", Fluid::None, None), &mut out));
        assert!(!out.is_empty());
        for (key, _) in &out {
            if key.0 != SHADOW_PASS {
                assert_eq!(key.0, OBJECT_PASS, "a pipe-to-ground's picture is drawn after the shadows");
                assert_eq!(key.1, RenderLayer::Floor);
            }
        }
    }

    #[test]
    fn a_preview_of_a_prototype_that_hides_its_info_draws_no_cover_and_no_arrow() {
        let mut g = fluid_graphics();
        let mut out = Vec::new();
        let preview = Fluid::Preview { mirror: false, arrows: true };
        assert!(g.place(&fluid_placed("hidden", preview, Some([0.5; 4])), &mut out));
        assert!(fluid_sprites(&out).is_empty(), "no cover and no arrow");
    }

    #[test]
    fn a_placed_connection_draws_its_picture_and_cover_when_open_and_its_picture_when_joined() {
        let mut g = fluid_graphics();
        // The stub's connection leads to the tile south of it: an offset of [0, 256] (1/256 tiles).
        let open = [[0, 256]];
        let cases: [(Fluid, usize, &str); 4] = [
            (Fluid::World { joined: &[], open: &open, mirror: false }, 2, "open: the picture and the cover"),
            (Fluid::World { joined: &open, open: &[], mirror: false }, 1, "joined: the picture only"),
            (Fluid::World { joined: &[], open: &[], mirror: false }, 0, "neither: nothing"),
            (Fluid::World { joined: &[[0, -256]], open: &[], mirror: false }, 0, "another tile: nothing"),
        ];
        for (fluid, want, what) in cases {
            let mut out = Vec::new();
            assert!(g.place(&fluid_placed("stub", fluid, None), &mut out));
            assert_eq!(fluid_sprites(&out).len(), want, "{what}");
        }
    }

    #[test]
    fn a_placed_ghost_draws_its_connections_tinted_as_a_placed_ghost() {
        let mut g = fluid_graphics();
        let tint = [0.5, 1.0, 0.5, 0.6];
        let open = [[0, 256]];
        let cases: [(Fluid, usize, &str); 3] = [
            (Fluid::World { joined: &[], open: &open, mirror: false }, 2, "open: the picture and the cover"),
            (Fluid::World { joined: &open, open: &[], mirror: false }, 1, "joined: the picture only"),
            (Fluid::World { joined: &[], open: &[], mirror: false }, 0, "neither: nothing"),
        ];
        for (fluid, want, what) in cases {
            let mut out = Vec::new();
            let ghost = Placed { ghost: true, layer: None, ..fluid_placed("stub", fluid, Some(tint)) };
            assert!(g.place(&ghost, &mut out));
            let sprites = fluid_sprites(&out);
            assert_eq!(sprites.len(), want, "{what}");
            for s in &sprites {
                assert_eq!(s.tint, tint, "{what}: tinted as the ghost is");
                assert_ne!(s.flags & SPRITE_GHOST_PLACED, 0, "{what}: a placed ghost sprite");
                assert_eq!(s.flags & SPRITE_GHOST, 0, "{what}: not a preview");
            }
            for (key, _) in out.iter().filter(|(key, _)| key.4 >= 400) {
                assert_ne!(key.0, GHOST_PASS, "{what}: not in the ghost buffer's pass");
            }
        }
    }

    #[test]
    fn a_placed_ghost_sorts_among_the_real_entities_by_row_then_column() {
        let mut g = fluid_graphics();
        let tint = [0.5, 1.0, 0.5, 0.6];
        // The keys of a pump at tile (3, y), a real one or a placed ghost.
        let mut keys = |y: i64, ghost: bool| {
            let tint = ghost.then_some(tint);
            let e = Placed {
                x: 3 * 256 + 128,
                y: y * 256 + 128,
                ghost,
                layer: None,
                ..fluid_placed("pump", Fluid::None, tint)
            };
            let mut out = Vec::new();
            assert!(g.place(&e, &mut out));
            out.iter().map(|(k, _)| *k).collect::<Vec<SortKey>>()
        };
        let north = keys(2, false);
        let ghost = keys(3, true);
        let same = keys(3, false);
        let south = keys(4, false);
        let max = |v: &[SortKey]| *v.iter().max().expect("a sprite");
        let min = |v: &[SortKey]| *v.iter().min().expect("a sprite");
        assert!(max(&north) < min(&ghost), "a real one a tile north comes first");
        assert!(max(&ghost) < min(&same), "a ghost sorts before a real one on its own spot");
        assert!(max(&ghost) < min(&south), "a ghost comes before a real one a tile south");
    }

    /// The sort key a ghost `name` gives its body, as the client takes it from the graphics.
    fn ghost_sort(g: &Graphics, name: &str) -> BodySort {
        body_sort(g.db.as_ref().and_then(|db| db.entities.get(name)), BeltShape::Straight)
    }

    /// The sort keys of a placed ghost `name` on tile (tx, ty), with no pipes of its own.
    fn ghost_keys(g: &mut Graphics, name: &str, tile: (i64, i64)) -> Vec<SortKey> {
        let tint = [0.5, 1.0, 0.5, 0.6];
        let e = Placed {
            x: tile.0 * 256 + 128,
            y: tile.1 * 256 + 128,
            ghost: true,
            layer: None,
            ..fluid_placed(name, Fluid::None, Some(tint))
        };
        let mut out = Vec::new();
        assert!(g.place(&e, &mut out));
        out.iter().map(|(key, _)| *key).collect()
    }

    /// The cover key of a real pipe `name` on tile (3, 3), facing `dir16`, joined to a ghost at `offset`
    /// (1/256 tiles) whose body sorts as `sort`.
    fn cover_key(g: &mut Graphics, name: &str, dir16: u8, offset: [i64; 2], sort: BodySort) -> SortKey {
        let joined = [offset];
        let ends = [(offset, sort)];
        let fluid = Fluid::World { joined: &joined, open: &[], mirror: false };
        let real = Placed { ghost_ends: &ends, dir16, ..fluid_placed(name, fluid, None) };
        let mut out = Vec::new();
        assert!(g.place(&real, &mut out));
        // The entity's own picture, its pipe's picture, then the cover: the cover is the last connection sprite.
        out.iter().filter(|(key, _)| key.4 >= 400).map(|(key, _)| *key).next_back().expect("the cover")
    }

    #[test]
    fn a_real_cover_to_a_ghost_sorts_by_row_and_column_from_the_ghost_on_every_side() {
        let mut g = fluid_graphics();
        // (the connection's dir16, its offset, the ghost's tile, whether the cover comes before the ghost)
        let cases = [
            (0, [0, 256], (3, 4), true, "south"),
            (12, [256, 0], (4, 3), true, "east"),
            (8, [0, -256], (3, 2), false, "north"),
            (4, [-256, 0], (2, 3), false, "west"),
        ];
        for (dir16, offset, tile, before, side) in cases {
            let sort = ghost_sort(&g, "stub");
            let cover = cover_key(&mut g, "stub", dir16, offset, sort);
            let ghost = ghost_keys(&mut g, "stub", tile);
            assert_eq!((cover.0, cover.1), sort, "{side}: the cover is on the ghost's pass and layer");
            if before {
                assert!(cover < *ghost.iter().min().expect("the ghost"), "{side}: before the ghost");
            } else {
                assert!(cover > *ghost.iter().max().expect("the ghost"), "{side}: after the ghost");
            }
        }
    }

    #[test]
    fn a_real_object_cover_to_a_floor_ghost_sorts_on_the_ghosts_layer() {
        let mut g = fluid_graphics();
        // A real pipe (object layer) with a floor ghost to its south and to its east: the cover comes before them.
        for (dir16, offset, tile) in [(0, [0, 256], (3, 4)), (12, [256, 0], (4, 3))] {
            let sort = ghost_sort(&g, "floor-stub");
            assert_eq!(sort.1, RenderLayer::Floor, "the floor ghost's body is on the floor");
            let cover = cover_key(&mut g, "stub", dir16, offset, sort);
            let ghost = ghost_keys(&mut g, "floor-stub", tile);
            assert_eq!(cover.1, RenderLayer::Floor, "the cover takes the floor layer, not the object layer");
            assert!(cover < *ghost.iter().min().expect("the ghost"), "the cover comes before the floor ghost");
        }
    }

    #[test]
    fn a_real_floor_cover_to_an_object_ghost_sorts_after_it_on_the_ghosts_layer() {
        let mut g = fluid_graphics();
        // A real floor pipe with an object ghost to its north: the cover sorts after the ghost, on its layer.
        let sort = ghost_sort(&g, "stub");
        let cover = cover_key(&mut g, "floor-stub", 8, [0, -256], sort);
        let ghost = ghost_keys(&mut g, "stub", (3, 2));
        assert_eq!(cover.1, RenderLayer::Object, "the cover takes the object layer, not the floor");
        assert!(cover > *ghost.iter().max().expect("the ghost"), "the cover comes after the object ghost");
    }

    #[test]
    fn a_real_cover_to_a_ghost_alone_is_not_drawn() {
        let mut g = fluid_graphics();
        let alone = fluid_placed("stub", Fluid::World { joined: &[[0, 256]], open: &[], mirror: false }, None);
        let mut out = Vec::new();
        assert!(g.place(&alone, &mut out));
        assert_eq!(fluid_sprites(&out).len(), 1, "the picture only");
    }

    /// A `Graphics` with the upgrade mark (a 32 pixel arrow with a shift), an iron chest that places an item of the same
    /// name, and the quality "rare" whose icon has two layers: a whole one, and a small one shifted to the lower left.
    /// Every picture is loaded.
    fn upgrade_graphics() -> Graphics {
        let dump = json!({
            "utility-sprites": {"default": {"upgrade_mark": {
                "filename": "upgrade.png", "width": 32, "height": 32, "shift": [0.0, -0.71875]}}},
            "quality": {"rare": {"color": [1.0, 0.0, 0.0], "level": 3, "icons": [
                {"icon": "big.png", "icon_size": 32},
                {"icon": "small.png", "icon_size": 16, "scale": 1.0, "shift": [8, -8], "tint": [1.0, 0.0, 0.0, 1.0]}
            ]}},
            "item": {"iron-chest": {"type": "item", "name": "iron-chest", "stack_size": 50,
                "icon": "chest.png", "icon_size": 32, "place_result": "iron-chest"}},
        });
        let mut g = Graphics::new(Install { root: std::path::PathBuf::from("/nonexistent") }, "en".to_string());
        let db = GraphicsDb::from_dump(&dump);
        let region = AtlasRegion { layer: 0, uv_min: [0.0; 2], uv_max: [1.0; 2] };
        let mut rects = vec![db.upgrade_mark.as_ref().expect("the arrow").rect.clone()];
        rects.extend(db.gui.icons["iron-chest"].iter().map(|l| l.rect.clone()));
        rects.extend(db.quality_marks["rare"].iter().map(|l| l.rect.clone()));
        for r in rects {
            g.regions.insert(r, Region::Ready(region));
        }
        g.db = Some(db);
        g
    }

    #[test]
    fn an_upgrade_mark_is_the_arrow_and_the_items_icon_half_a_tile_on_the_arrows_centre() {
        let mut g = upgrade_graphics();
        let mut out = Vec::new();
        g.place_upgrade_mark(256 * 3, -256 * 2, Some("iron-chest"), None, 0, &mut out);
        assert_eq!(out.len(), 2, "the arrow and the icon's one layer");
        let shift = g.db.as_ref().and_then(|db| db.upgrade_mark.as_ref()).expect("the arrow").shift;
        let (ax, ay) = centre_of(&out[0].1);
        assert!((ax - 3.0).abs() < 1e-6 && (ay - (-2.0 + f64::from(shift[1]))).abs() < 1e-6, "the arrow at {ax}, {ay}");
        // The icon is 0.5 tiles square, centred where the arrow is.
        assert!(out[1].1.size.iter().all(|s| (s - 0.5).abs() < 1e-6), "{:?}", out[1].1.size);
        let (ix, iy) = centre_of(&out[1].1);
        assert!((ix - ax).abs() < 1e-6 && (iy - ay).abs() < 1e-6, "the icon at {ix}, {iy}");
    }

    #[test]
    fn a_target_without_an_item_shows_the_arrow_alone() {
        let mut g = upgrade_graphics();
        for target in [None, Some("no-such-entity")] {
            let mut out = Vec::new();
            g.place_upgrade_mark(0, 0, target, Some("rare"), 0, &mut out);
            assert_eq!(out.len(), 1, "the arrow alone for {target:?}, with no quality mark");
        }
    }

    #[test]
    fn an_upgrade_targets_quality_mark_keeps_each_layer_its_own_size_and_shift() {
        let mut g = upgrade_graphics();
        let mut out = Vec::new();
        g.place_upgrade_mark(0, 0, Some("iron-chest"), Some("rare"), 0, &mut out);
        // The arrow, the icon, then the two layers of the quality's icon in their order.
        assert_eq!(out.len(), 4);
        // The whole layer fills the 0.3 square at (-0.34, -0.66): its centre is (-0.19, -0.51).
        assert!(out[2].1.size.iter().all(|s| (s - 0.3).abs() < 1e-6), "{:?}", out[2].1.size);
        let (x, y) = centre_of(&out[2].1);
        assert!((x + 0.19).abs() < 1e-6 && (y + 0.51).abs() < 1e-6, "the whole layer at {x}, {y}");
        // The small layer is half the square's size. Its shift is a quarter of the square (0.25 * 0.3 = 0.075): its
        // top left corner moves to (-0.265, -0.735), so its centre is (-0.19, -0.66).
        assert!(out[3].1.size.iter().all(|s| (s - 0.15).abs() < 1e-6), "{:?}", out[3].1.size);
        let (x, y) = centre_of(&out[3].1);
        assert!((x + 0.19).abs() < 1e-6 && (y + 0.66).abs() < 1e-6, "the small layer at {x}, {y}");
        assert_eq!(out[3].1.tint, [1.0, 0.0, 0.0, 1.0], "the layer's own tint");
    }

    #[test]
    fn the_upgrade_icon_is_half_a_tile_centred_on_the_entity_plus_the_shift() {
        let square = upgrade_icon_square(256 * 3, -256 * 2, [0.0, -0.71875]);
        assert!((square[2] - square[0] - 0.5).abs() < 1e-9 && (square[3] - square[1] - 0.5).abs() < 1e-9);
        assert!(((square[0] + square[2]) / 2.0 - 3.0).abs() < 1e-9);
        assert!(((square[1] + square[3]) / 2.0 + 2.71875).abs() < 1e-9);
    }

    #[test]
    fn a_held_preview_mark_sorts_after_the_preview_in_reach_and_out_of_reach() {
        // A machine's body on the object layer, and a belt's ground piece (the preview moves it to the object pass).
        let machine = ((OBJECT_PASS, RenderLayer::Object, 3 * 256, 2 * 256, 0), SpriteInstance::default());
        let belt = ((0, RenderLayer::TransportBeltEndings, 5 * 256, 2 * 256, 0), SpriteInstance::default());
        for piece in [machine, belt] {
            for display in [false, true] {
                let mut out = vec![piece];
                tint_placed(&mut out, 0, [0.5, 1.0, 0.5, 0.6], Some(RenderLayer::AirObject), true);
                if display {
                    display_placed(&mut out, 0);
                }
                let mark_start = out.len();
                out.push(((OBJECT_PASS, RenderLayer::AirObject, i64::MIN + 1, 0, 0), SpriteInstance::default()));
                order_preview_mark(&mut out, mark_start, display);
                let (mark_key, mark_sprite) = out[mark_start];
                for (key, sprite) in &out[..mark_start] {
                    assert!(*key < mark_key, "the mark after the preview's {key:?}");
                    assert_eq!(key.0, mark_key.0, "the same pass");
                    assert_eq!(key.1, mark_key.1, "the same layer");
                    assert_eq!((sprite.flags & SPRITE_DISPLAY) != 0, display);
                }
                assert_eq!(mark_sprite.flags, if display { SPRITE_DISPLAY } else { 0 }, "the same blending");
            }
        }
    }
}
