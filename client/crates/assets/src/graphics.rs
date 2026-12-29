//! Graphics: Factorio's many sprite shapes (Sprite, SpriteVariations, Animation, RotatedSprite,
//! RotatedAnimation, the 4-way kinds, sheets, layers, stripes, filenames) reduced to one form, a
//! list of [`Layer`]s: one rectangle of one image file each, placed relative to the entity.
//!
//! Everything is driven by the prototype data. Nothing is keyed on a prototype's name; where a
//! prototype *type* stores its pictures somewhere unusual, [`EntityGraphics::from_prototype`] says
//! where (PLAN.md, "Designing for Space Age and arbitrary mods").

use std::sync::Arc;

use serde_json::Value;

use crate::movers::MoverAnims;

/// Factorio draws 32 pixels per tile at scale 1.
pub const PIXELS_PER_TILE: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerKind {
    Normal,
    /// Drawn into the shadow pass (`draw_as_shadow`).
    Shadow,
    /// `draw_as_glow`: drawn normally and also as light.
    Glow,
    /// `draw_as_light`: only in the light pass (night). Not drawn by day.
    Light,
}

/// One rectangle of one image file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpriteRect {
    /// A Factorio path, `__mod__/...png`.
    pub file: Arc<str>,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One layer of a picture, ready to draw.
#[derive(Clone, Debug)]
pub struct Layer {
    pub rect: SpriteRect,
    /// Image pixels to tiles: `w * scale / 32` tiles wide.
    pub scale: f32,
    /// Offset of the rectangle's centre from the entity's position, in tiles.
    pub shift: [f32; 2],
    pub kind: LayerKind,
    pub tint: [f32; 4],
    pub additive: bool,
    /// Tinted at runtime by the owner's colour (player, train...).
    pub runtime_tint: bool,
    /// A tree's leaves: tinted by one of the prototype's `colors` ([`EntityGraphics::colors`]).
    pub leaves: bool,
    /// An animated layer's frames; None for a single picture (then `rect` is all there is).
    pub anim: Option<Arc<LayerAnim>>,
    /// The layer the picture is drawn in, when it's not the entity's own (a beacon's bottom is
    /// `floor-mechanics`, under its module slots). None: the entity's render layer.
    pub render_layer: Option<RenderLayer>,
    /// Drawn mirrored, left to right: the layers of a mirrored pose (a character aiming west with its eastern
    /// pictures). False for every other layer.
    pub mirrored: bool,
}

/// An animated layer's frames, in the order they play (after `frame_sequence` and `run_mode`).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerAnim {
    /// One rectangle per played frame; `frames[0]` is the layer's own `rect`.
    pub frames: Vec<SpriteRect>,
    /// `animation_speed`: frames per tick at speed 1.
    pub speed: f32,
}

impl Layer {
    pub fn size_tiles(&self) -> [f32; 2] {
        [self.rect.w as f32 * self.scale / PIXELS_PER_TILE, self.rect.h as f32 * self.scale / PIXELS_PER_TILE]
    }

    /// Where this layer of an icon goes in a square box of side `side`: the offset of its top left corner from
    /// the box's top left corner, and its size, in the box's units. An icon is one tile at scale 1, so the box is
    /// `side` tiles (or `ICON * scale` pixels in a window). The shift moves the layer in steps of the whole box, and
    /// the size is the picture's own at its scale.
    pub fn icon_box(&self, side: f64) -> ([f64; 2], [f64; 2]) {
        let offset = [f64::from(self.shift[0]) * side, f64::from(self.shift[1]) * side];
        let per_tile = f64::from(PIXELS_PER_TILE);
        let size = [
            f64::from(self.rect.w) * f64::from(self.scale) * side / per_tile,
            f64::from(self.rect.h) * f64::from(self.scale) * side / per_tile,
        ];
        (offset, size)
    }

    /// The picture to show after `progress` ticks of animation at speed 1 (the first frame at 0):
    /// frame `floor(progress * speed)`, wrapping round the frames.
    pub fn rect_at(&self, progress: f64) -> &SpriteRect {
        match &self.anim {
            Some(a) if !a.frames.is_empty() => {
                let i = (progress * a.speed as f64).floor() as i64;
                &a.frames[i.rem_euclid(a.frames.len() as i64) as usize]
            }
            _ => &self.rect,
        }
    }
}

/// How a splitter's structure animates: only while items move through it, and for a while after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StructureAnim {
    /// Ticks of animation (for `Layer::rect_at`) a tick of movement advances: the belt's `speed` x
    /// `animation_speed_coefficient` x `structure_animation_speed_coefficient`.
    pub progress_per_tick: f32,
    /// Ticks it keeps animating after items stop (`structure_animation_movement_cooldown`).
    pub cooldown: u32,
}

impl StructureAnim {
    fn from_prototype(proto: &Value) -> Option<Self> {
        let speed = num(proto, "speed")?;
        let coefficient = num(proto, "animation_speed_coefficient").unwrap_or(1.0);
        let structure = num(proto, "structure_animation_speed_coefficient").unwrap_or(1.0);
        let cooldown = num(proto, "structure_animation_movement_cooldown").unwrap_or(10.0);
        Some(Self { progress_per_tick: (speed * coefficient * structure) as f32, cooldown: cooldown as u32 })
    }
}

/// Which picture to choose from a prototype's graphics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selector {
    /// Factorio's 16-way direction (north 0, east 4, south 8, west 12).
    pub dir16: u8,
    /// Variation (trees, rocks, ores...): taken modulo the number available.
    pub variation: u32,
    /// Transport belts: the animation frame, taken modulo the frame count (other animations carry
    /// their frames, see `Layer::anim`).
    pub frame: u32,
    /// Transport belts: which piece (from the neighbours).
    pub belt: BeltShape,
    /// Pictures with many directions (a radar's 64): the orientation in 1/65536 turns, used instead
    /// of `dir16` when set.
    pub orientation: Option<u16>,
    /// Underground belts: the output (`direction_out`) picture rather than the entrance. The output
    /// is drawn facing back along its belt, so its picture is the one for the opposite direction.
    pub belt_output: bool,
    /// Resources: the stage (see [`resource_stage`]), which picks the sheet's row. None for the
    /// variation-only pick.
    pub stage: Option<u32>,
    /// A mover's pose (`movers::pose`); 0 the main picture.
    pub pose: u8,
    /// A named piece of a picture object (a pipe's `straight_vertical`, a wall's `ending_left`, a cliff's
    /// `none_to_south`): taken
    /// when the object has it, else the object's usual pick. Set from the neighbours (`joints`).
    pub piece: Option<&'static str>,
}

/// A transport belt piece, as its neighbours make it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BeltShape {
    #[default]
    Straight,
    /// Turning: fed from the side `from` (0 north .. 3 west): `<from>_to_<direction>_index`.
    Curve { from: u8 },
    /// The cap behind a belt nothing feeds (drawn on the belt's tile).
    Start,
    /// The cap after a belt nothing takes from (drawn on the tile ahead).
    End,
}

const DIR_NAMES: [&str; 4] = ["north", "east", "south", "west"];

/// A belt piece's row in its animation set: the set's `*_index` for it, else Factorio's default.
fn belt_row(set: Option<&Value>, shape: BeltShape, dir: u32) -> u32 {
    let d = DIR_NAMES[dir as usize % 4];
    let (key, default) = match shape {
        BeltShape::Straight => (format!("{d}_index"), [3, 1, 4, 2][dir as usize % 4]),
        BeltShape::Curve { from } => {
            let f = DIR_NAMES[from as usize % 4];
            let default = match (f, d) {
                ("east", "north") => 5,
                ("north", "east") => 6,
                ("west", "north") => 7,
                ("north", "west") => 8,
                ("south", "east") => 9,
                ("east", "south") => 10,
                ("south", "west") => 11,
                ("west", "south") => 12,
                _ => [3, 1, 4, 2][dir as usize % 4],
            };
            (format!("{f}_to_{d}_index"), default)
        }
        // Named for the side the cap is on: an east belt starts with `starting_west`.
        BeltShape::Start => {
            let back = ["south", "west", "north", "east"][dir as usize % 4];
            (format!("starting_{back}_index"), [13, 15, 17, 19][dir as usize % 4])
        }
        BeltShape::End => (format!("ending_{d}_index"), [18, 20, 14, 16][dir as usize % 4]),
    };
    let n = set.and_then(|s| s.get(&key)).and_then(Value::as_f64).map_or(default, |v| v as u32);
    n.max(1) - 1
}

/// The belt drawn under a splitter, underground belt or loader: its animation set's straight
/// pieces, and how fast it runs.
#[derive(Clone, Debug)]
pub struct BeltUnder {
    /// The prototype's `belt_animation_set`, which holds the rows by `*_index` keys.
    set: Value,
    /// Frames the animation advances per tick (`speed` x `animation_speed_coefficient`).
    pub frames_per_tick: f32,
    /// The animation's frame count (at least 1).
    pub frame_count: u32,
}

impl BeltUnder {
    /// Reads the belt from a prototype's `belt_animation_set`. `None` when it has none.
    fn from_prototype(proto: &Value) -> Option<Self> {
        let set = proto.get("belt_animation_set")?.clone();
        let frame_count = frame_count(set.get("animation_set")?).max(1);
        let speed = num(proto, "speed").unwrap_or(0.0);
        let coefficient = num(proto, "animation_speed_coefficient").unwrap_or(1.0);
        Some(Self { set, frames_per_tick: (speed * coefficient) as f32, frame_count })
    }

    /// The straight belt piece moving `dir16`, at `frame` (modulo the frame count). False if the
    /// set has no such piece.
    pub fn resolve(&self, dir16: u8, frame: u32, out: &mut Vec<Layer>) -> bool {
        self.resolve_shape(BeltShape::Straight, dir16, frame, out)
    }

    /// The cap piece (`shape` Start or End) for a belt moving `dir16`, at `frame`. False if the set
    /// has no such piece.
    pub fn resolve_cap(&self, shape: BeltShape, dir16: u8, frame: u32, out: &mut Vec<Layer>) -> bool {
        self.resolve_shape(shape, dir16, frame, out)
    }

    /// The belt piece `shape` moving `dir16`, at `frame` (modulo the frame count).
    fn resolve_shape(&self, shape: BeltShape, dir16: u8, frame: u32, out: &mut Vec<Layer>) -> bool {
        let Some(animation) = self.set.get("animation_set") else { return false };
        let row = belt_row(Some(&self.set), shape, dir4(dir16));
        resolve_leaf(animation, LeafPick::Index(row * self.frame_count + frame % self.frame_count), out)
    }
}

/// Where a prototype's pictures are, and how to choose among them.
#[derive(Clone, Debug)]
pub struct EntityGraphics {
    /// The prototype data holding the main picture (any of Factorio's sprite shapes).
    pub source: Value,
    /// Where in the prototype it came from, for reports.
    pub key: &'static str,
    /// Transport belts: their animation set (`belt_animation_set`), which holds every direction,
    /// curve and cap as rows.
    belt: Option<Value>,
    /// Transport belts: frames their animation advances per tick (`speed` x `animation_speed_coefficient`).
    pub belt_frames_per_tick: Option<f32>,
    /// Transport belts: their animation's frame count.
    pub belt_frame_count: u32,
    /// Splitters: how their structure animates while items move through them (see `StructureAnim`).
    pub structure_anim: Option<StructureAnim>,
    /// The belt drawn under a splitter, underground belt or loader (any belt-like prototype with a
    /// `belt_animation_set` other than a transport belt).
    pub belt_under: Option<BeltUnder>,
    pub render_layer: RenderLayer,
    /// Drawn after shadows even on a ground layer (pipes and pipes-to-ground: the game draws no shadow over
    /// them, captured 2026-12-14).
    pub over_shadows: bool,
    /// Trees: the colours their leaves are tinted with, one per tree (`colors`).
    pub colors: Vec<[f32; 4]>,
    /// Resources: the amounts at which the picture changes stage, richest first (`stage_counts`).
    pub stage_counts: Vec<u32>,
    /// Inserters: the arm and hand, drawn from the platform to the hand.
    pub inserter: Option<InserterArm>,
    /// The graphics set's working visualisations; the always-drawn ones are drawn idle too.
    visualisations: Vec<Value>,
    /// Further parts drawn on top of the main picture (see `type_parts`).
    parts: Vec<Value>,
    /// Parts drawn under the main picture (see `type_under_parts`).
    under_parts: Vec<Value>,
    /// Lamps: what's drawn while lit (see `GraphicsDb::from_dump`).
    pub lamp: Option<crate::lighting::LampGraphics>,
    /// Machines: what their state changes (see `GraphicsDb::from_dump`).
    pub working: Option<Arc<crate::machines::WorkingGraphics>>,
    /// Radars: turns per tick of the dish while working.
    pub rotation_speed: Option<f32>,
    /// Characters, units and cars: their poses.
    pub mover: Option<Arc<MoverAnims>>,
    /// Walls: the patch a joined gate draws on the wall (`pictures.gate_connection_patch`), one frame per side.
    pub gate_patch: Option<Value>,
    /// Walls: the diode a joined gate draws on the wall (`wall_diode_red`), one frame per side.
    pub diode: Option<Value>,
    /// Walls: the filling of a 2x2 block of walls (`pictures.filling`), by variation.
    pub filling: Option<Value>,
    /// Gates: the patch drawn over the gate when a wall is to its south (`wall_patch`).
    pub wall_patch: Option<Value>,
    /// Storage tanks: the window background under the tank's picture (`pictures.window_background`), and the
    /// centre of the prototype's `window_bounding_box`, in tiles from the tank's position.
    pub window: Option<(Value, [f32; 2])>,
    /// Walls: the lamp a joined gate that is fully open draws on the wall (`wall_diode_green`), one frame per side.
    pub diode_green: Option<Value>,
    /// Gates: how far a gate opens or closes per tick, as a fraction of its animation (`opening_speed`).
    pub opening_speed: Option<f32>,
    /// Gates: the frames of the gate's animation (`frame_count` of its horizontal animation's first layer, at
    /// least 1). 1 for other types.
    pub gate_frames: u32,
    /// Reactors and cliffs: how many of the layers in front of the entity's main picture are its lower layer (see
    /// `type_under_parts`, and `pictures_lower` for cliffs), which are drawn first. 0 for other types.
    pub lower_layers: usize,
    /// Cliffs: the lower layers are drawn with the ground, under every shadow (the cliff's own shadow darkens
    /// them) and under belts (a belt is drawn over them). False for other types.
    pub lower_on_ground: bool,
    /// Reactors: one patch per heat connection (`heat_buffer.connections`), drawn between the lower layer and
    /// the body. Empty when the prototype has no connection patches.
    pub heat_patches: Arc<[HeatPatch]>,
    /// Heat connections (reactors, heat pipes, heaters): each one's tile offset and 16-way direction, the entity
    /// facing north. Empty for other types (see [`heat_connections`]).
    pub heat_connections: Vec<([f64; 2], u8)>,
}

/// The heat connections of a prototype: `heat_buffer.connections`, else the `connections` of a heat
/// `energy_source`, else none. Each is its position and 16-way direction (0 when absent).
fn heat_connections(proto: &Value) -> Vec<([f64; 2], u8)> {
    let list = get_path(proto, "heat_buffer.connections").or_else(|| {
        let source = proto.get("energy_source")?;
        (source.get("type")?.as_str()? == "heat").then(|| source.get("connections")).flatten()
    });
    let Some(list) = list.and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .map(|c| {
            let [x, y] = vec2(c.get("position"));
            ([x as f64, y as f64], c.get("direction").and_then(Value::as_u64).unwrap_or(0) as u8)
        })
        .collect()
}

/// One heat connection of a reactor: its patch, joined or open, on the reactor's tile at `at`. The patches'
/// shadows are left out: they are part of the reactor's shadow, which is drawn already.
#[derive(Clone, Debug)]
pub struct HeatPatch {
    /// The connection's position, in tiles from the reactor's position.
    pub at: [f32; 2],
    /// The patch when the connection is joined (`connection_patches_connected`, its variation i).
    pub joined: Vec<Layer>,
    /// The patch when it is not (`connection_patches_disconnected`, its variation i).
    pub open: Vec<Layer>,
}

/// An inserter's arm pictures (one layer each, shadows apart) and where its hand rests.
#[derive(Clone, Debug)]
pub struct InserterArm {
    pub hand_base: Layer,
    pub hand_open: Layer,
    /// The hand holding something (`hand_closed_picture`); the open hand's layer when the prototype has none.
    pub hand_closed: Layer,
    pub hand_base_shadow: Option<Layer>,
    pub hand_open_shadow: Option<Layer>,
    pub hand_closed_shadow: Option<Layer>,
    /// Where the hand picks up, for a north-facing inserter (tiles from its position).
    pub pickup: [f32; 2],
    /// Where the hand drops, for a north-facing inserter (tiles from its position).
    pub drop: [f32; 2],
    /// Turns per tick.
    pub rotation_speed: f32,
    /// Tiles per tick.
    pub extension_speed: f32,
}

impl InserterArm {
    fn from_prototype(proto: &Value) -> Option<Self> {
        let layer = |key: &str| {
            let mut out = Vec::new();
            proto.get(key).filter(|v| resolve_leaf(v, LeafPick::Index(0), &mut out)).and(out.into_iter().next())
        };
        let position = |key: &str| {
            let p = proto.get(key)?.as_array()?;
            Some([p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])
        };
        let hand_open = layer("hand_open_picture")?;
        Some(Self {
            hand_base: layer("hand_base_picture")?,
            hand_closed: layer("hand_closed_picture").unwrap_or_else(|| hand_open.clone()),
            hand_open,
            hand_base_shadow: layer("hand_base_shadow"),
            hand_open_shadow: layer("hand_open_shadow"),
            hand_closed_shadow: layer("hand_closed_shadow"),
            pickup: position("pickup_position")?,
            drop: position("insert_position")?,
            rotation_speed: num(proto, "rotation_speed").unwrap_or(0.01) as f32,
            extension_speed: num(proto, "extension_speed").unwrap_or(0.03) as f32,
        })
    }
}

/// Factorio's render layers that matter for Phase 0, in drawing order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderLayer {
    Decals,
    /// A range circle (a thrown capsule's reach): on the ground, above the decals and under the resources.
    RadiusVisualization,
    Resource,
    /// Decoratives (grass, flowers, small rocks) and ground patches.
    Decorative,
    Floor,
    TransportBelt,
    /// Belts' start and end caps: over every belt, so a cap shows on the belt it runs into.
    TransportBeltEndings,
    /// Items on belts and on the ground.
    Item,
    LowerObject,
    Object,
    HigherObject,
    /// Wires between poles: above the buildings they hang from.
    Wires,
    /// Explosions (shots' flashes and hits, and where projectiles end): above the wires.
    Explosion,
    /// Projectiles in flight: above the explosions.
    Projectile,
    /// Alt mode's icons over the buildings: their blots, icons, red signs and arrows (`entity-info-icon`). Under the
    /// quality marks and the deconstruction and upgrade marks, which are in the air-object layer.
    EntityInfo,
    AirObject,
}

impl RenderLayer {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "decals" => Self::Decals,
            "radius-visualization" | "lower-radius-visualization" => Self::RadiusVisualization,
            "corpse" | "remnants" | "decorative" | "ground-patch" | "ground-patch-higher" | "ground-patch-higher2" => {
                Self::Decorative
            }
            "item" => Self::Item,
            "resource" => Self::Resource,
            "floor" | "floor-mechanics" => Self::Floor,
            "transport-belt" | "transport-belt-integration" => Self::TransportBelt,
            "transport-belt-endings" => Self::TransportBeltEndings,
            "lower-object" | "lower-object-above-shadow" => Self::LowerObject,
            "object" | "object-under" => Self::Object,
            "higher-object-under" | "higher-object-above" | "elevated-object" => Self::HigherObject,
            "wires" | "wires-above" => Self::Wires,
            "explosion" => Self::Explosion,
            "projectile" => Self::Projectile,
            "entity-info-icon" | "entity-info-icon-above" => Self::EntityInfo,
            "air-object" | "smoke" | "building-smoke" => Self::AirObject,
            _ => return None,
        })
    }

    /// The default for a prototype type that doesn't say.
    fn default_for(kind: &str) -> Self {
        match kind {
            "resource" => Self::Resource,
            "transport-belt" => Self::TransportBelt,
            // Their structures stand over the belt and its items; their belts are drawn separately.
            "underground-belt" | "splitter" | "lane-splitter" | "loader" | "loader-1x1" | "linked-belt" => Self::Object,
            "pipe"
            | "infinity-pipe"
            | "pipe-to-ground"
            | "straight-rail"
            | "curved-rail-a"
            | "curved-rail-b"
            | "half-diagonal-rail"
            | "legacy-straight-rail"
            | "legacy-curved-rail" => Self::Floor,
            // An inserter's platform: under the belts beside it, which cover its legs (its arm is drawn
            // over everything as an object).
            "inserter" => Self::Floor,
            "corpse" | "character-corpse" => Self::Decals,
            "optimized-decorative" => Self::Decorative,
            _ => Self::Object,
        }
    }
}

/// Keys that hold a prototype's main picture, by preference. Types not listed in
/// [`type_keys`] use this.
const GENERIC_KEYS: &[&str] = &[
    "graphics_set.animation",
    "graphics_set.idle_animation",
    "animation",
    "picture",
    "pictures",
    "sprite",
    "sprites",
    "structure",
    "base_picture",
    "chargable_graphics.picture",
    "idle_animation",
    // Machines are drawn idle until their states are used (a lab's `on_animation` has its light).
    "off_animation",
    "on_animation",
    "horizontal_animation",
    "power_on_animation",
    "platform_picture",
    "stages",
    "variations",
    "animations",
    "connection_sprites",
    "folded_animation",
    "graphics_set.base_visualisation.animation",
    "run_animation",
    "graphics_set.animations",
    "graphics_set.animation_list",
    "pictures.rotated",
    "base",
    "robot_door.animation",
    "idle",
    "picture_safe",
    "picture_set",
    "ground_picture_set.structure",
    "orientations.west_to_east.pictures",
];

/// Per-type preferences where the generic order picks the wrong thing.
fn type_keys(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "inserter" => &["platform_picture"],
        "transport-belt" => &["belt_animation_set.animation_set"],
        "lamp" => &["picture_off"],
        "cliff" => &["orientations"],
        "rocket-silo" => &["base_day_sprite"],
        "character" => &["animations"],
        "ammo-turret" | "electric-turret" | "fluid-turret" => {
            &["graphics_set.base_visualisation.animation", "base_picture", "folded_animation"]
        }
        _ => return None,
    })
}

/// Further keys drawn on top of the main picture, for types whose picture comes in parts.
fn type_parts(kind: &str) -> &'static [&'static str] {
    match kind {
        "roboport" => &["base_patch", "base_animation", "door_animation_down", "door_animation_up"],
        // The gun on its base, raised as the game shows an idle turret.
        "ammo-turret" | "electric-turret" | "fluid-turret" => &["prepared_animation"],
        "splitter" => &["structure_patch"],
        _ => &[],
    }
}

/// Further keys drawn under the main picture, for types whose picture stands on a base: the offshore pump's legs.
fn type_under_parts(kind: &str) -> &'static [&'static str] {
    match kind {
        "offshore-pump" => &["graphics_set.base_pictures"],
        // A reactor's lower layer: the pipes' picture round its body.
        "reactor" => &["lower_layer_picture"],
        _ => &[],
    }
}

fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, k| v.get(k))
}

/// A cliff's pictures by piece: each orientation's `list` (`pictures` or `pictures_lower`), under the
/// orientation's name (the piece a `Selector` names, see `Selector::piece`).
fn cliff_pieces(proto: &Value, list: &str) -> Value {
    let mut pieces = serde_json::Map::new();
    if let Some(orientations) = proto.get("orientations").and_then(Value::as_object) {
        for (name, orientation) in orientations {
            if let Some(pictures) = orientation.get(list) {
                pieces.insert(name.clone(), pictures.clone());
            }
        }
    }
    Value::Object(pieces)
}

/// A storage tank's window: its background picture and the centre of its window box (`[[x1, y1], [x2, y2]]`).
/// None when either is missing.
fn tank_window(proto: &Value) -> Option<(Value, [f32; 2])> {
    let picture = get_path(proto, "pictures.window_background")?.clone();
    let bounds = proto.get("window_bounding_box")?.as_array()?;
    let (a, b) = (vec2(bounds.first()), vec2(bounds.get(1)));
    Some((picture, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]))
}

/// A reactor's heat patches: one per entry of `heat_buffer.connections`, each with the variation of its
/// index from the joined and the open connection sheets. Shadows are left out (see [`HeatPatch`]).
fn heat_patches(proto: &Value) -> Vec<HeatPatch> {
    let Some(connections) = get_path(proto, "heat_buffer.connections").and_then(Value::as_array) else {
        return Vec::new();
    };
    let variation = |key: &str, i: usize| {
        let mut layers = Vec::new();
        if let Some(v) = proto.get(key) {
            resolve_variation(v, i as u32, &mut layers);
        }
        layers.retain(|l| l.kind != LayerKind::Shadow);
        layers
    };
    connections
        .iter()
        .enumerate()
        .map(|(i, c)| HeatPatch {
            at: vec2(c.get("position")),
            joined: variation("connection_patches_connected", i),
            open: variation("connection_patches_disconnected", i),
        })
        .collect()
}

impl EntityGraphics {
    /// Finds a prototype's main picture. `None` when nothing drawable was found (the client then
    /// draws the prototype's box).
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let kind = proto.get("type")?.as_str()?;
        let keys = type_keys(kind).unwrap_or(GENERIC_KEYS);
        let render_layer = proto
            .get("render_layer")
            .and_then(Value::as_str)
            .and_then(RenderLayer::parse)
            .unwrap_or_else(|| RenderLayer::default_for(kind));
        for key in keys {
            let Some(source) = get_path(proto, key) else { continue };
            let colors = proto
                .get("colors")
                .and_then(Value::as_array)
                .map(|c| c.iter().map(|v| colour(Some(v))).collect())
                .unwrap_or_default();
            let stage_counts = proto
                .get("stage_counts")
                .and_then(Value::as_array)
                .map(|c| c.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
                .unwrap_or_default();
            let mover = MoverAnims::from_prototype(proto).map(Arc::new);
            let belt = (kind == "transport-belt").then(|| proto.get("belt_animation_set").cloned()).flatten();
            // A belt's animation runs at its speed, scaled by the prototype's coefficient (32 in vanilla).
            let belt_frames_per_tick = (kind == "transport-belt")
                .then(|| Some((num(proto, "speed")? * num(proto, "animation_speed_coefficient").unwrap_or(1.0)) as f32))
                .flatten();
            let belt_frame_count = if kind == "transport-belt" { frame_count(source).max(1) } else { 1 };
            let belt_under = (kind != "transport-belt").then(|| BeltUnder::from_prototype(proto)).flatten();
            let structure_anim =
                matches!(kind, "splitter" | "lane-splitter").then(|| StructureAnim::from_prototype(proto)).flatten();
            let inserter = (kind == "inserter").then(|| InserterArm::from_prototype(proto)).flatten();
            let rotation_speed = (kind == "radar").then(|| num(proto, "rotation_speed")).flatten().map(|s| s as f32);
            let visualisations = proto
                .get("graphics_set")
                .and_then(|g| g.get("working_visualisations"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let parts = type_parts(kind).iter().filter_map(|k| get_path(proto, k).cloned()).collect();
            let mut under_parts: Vec<Value> =
                type_under_parts(kind).iter().filter_map(|k| get_path(proto, k).cloned()).collect();
            // A cliff's lower picture (`pictures_lower`) is drawn under the upper one, by the same piece and entry.
            if kind == "cliff" {
                let lower = cliff_pieces(proto, "pictures_lower");
                if lower.as_object().is_some_and(|o| !o.is_empty()) {
                    under_parts.push(lower);
                }
            }
            let lower_on_ground = kind == "cliff";
            let lower_layers = if matches!(kind, "reactor" | "cliff") {
                let mut layers = Vec::new();
                for p in &under_parts {
                    resolve(p, Selector::default(), &mut layers);
                }
                // Lights are drawn apart, so they aren't among the layers the patches are put between.
                layers.iter().filter(|l| l.kind != LayerKind::Light).count()
            } else {
                0
            };
            let heat_patches = if kind == "reactor" { heat_patches(proto) } else { Vec::new() }.into();
            let over_shadows = matches!(kind, "pipe" | "infinity-pipe" | "pipe-to-ground");
            // A gate's two animations under their names, so a piece can take one (see `Selector::piece`).
            let source = if kind == "gate" {
                let mut both = serde_json::Map::new();
                both.insert("horizontal_animation".into(), source.clone());
                if let Some(vertical) = proto.get("vertical_animation") {
                    both.insert("vertical_animation".into(), vertical.clone());
                }
                Value::Object(both)
            } else if kind == "cliff" {
                cliff_pieces(proto, "pictures")
            } else {
                source.clone()
            };
            // The extra pictures of walls and gates (see the fields).
            let extra = |key: &str| get_path(proto, key).cloned();
            let (gate_patch, diode, filling, wall_patch) = match kind {
                "wall" => {
                    (extra("pictures.gate_connection_patch"), extra("wall_diode_red"), extra("pictures.filling"), None)
                }
                "gate" => (None, None, None, extra("wall_patch")),
                _ => (None, None, None, None),
            };
            let window = (kind == "storage-tank").then(|| tank_window(proto)).flatten();
            let diode_green = (kind == "wall").then(|| extra("wall_diode_green")).flatten();
            let opening_speed = (kind == "gate").then(|| num(proto, "opening_speed")).flatten().map(|s| s as f32);
            let gate_frames = match (kind == "gate").then(|| proto.get("horizontal_animation")).flatten() {
                Some(h) => {
                    let first = h.get("layers").and_then(Value::as_array).and_then(|l| l.first()).unwrap_or(h);
                    frame_count(first).max(1)
                }
                None => 1,
            };
            let g = Self {
                source,
                gate_patch,
                diode,
                filling,
                wall_patch,
                window,
                diode_green,
                opening_speed,
                gate_frames,
                lower_layers,
                lower_on_ground,
                heat_patches,
                heat_connections: heat_connections(proto),
                key,
                belt,
                belt_frames_per_tick,
                belt_frame_count,
                structure_anim,
                belt_under,
                render_layer,
                over_shadows,
                colors,
                stage_counts,
                inserter,
                visualisations,
                parts,
                under_parts,
                lamp: None,
                working: None,
                rotation_speed,
                mover,
            };
            let mut probe = Vec::new();
            if g.resolve(Selector::default(), &mut probe) && probe.iter().any(|l| l.kind != LayerKind::Light) {
                return Some(g);
            }
        }
        None
    }

    /// The layers to draw for `sel`, appended to `out`. Returns false if nothing could be resolved.
    pub fn resolve(&self, sel: Selector, out: &mut Vec<Layer>) -> bool {
        if sel.pose != 0
            && let Some(m) = &self.mover
            && m.resolve(sel, out)
        {
            return true;
        }
        if let Some(set) = &self.belt {
            let row = belt_row(Some(set), sel.belt, dir4(sel.dir16));
            let fc = frame_count(&self.source).max(1);
            return resolve_leaf(&self.source, LeafPick::Index(row * fc + sel.frame % fc), out);
        }
        for p in &self.under_parts {
            resolve(p, sel, out);
        }
        let any = resolve(&self.source, sel, out);
        for p in &self.parts {
            resolve(p, sel, out);
        }
        resolve_visualisations(&self.visualisations, sel, out);
        any
    }
}

/// A resource's stage for its amount: the first row whose count the amount reaches (`stage_counts`
/// is richest first), else the last row. Zero when there are no counts.
pub fn resource_stage(amount: u32, stage_counts: &[u32]) -> u32 {
    match stage_counts.iter().position(|&count| amount >= count) {
        Some(stage) => stage as u32,
        None => stage_counts.len().saturating_sub(1) as u32,
    }
}

/// Whether an animation element or working visualisation is drawn even when idle.
fn always_drawn(v: &Value) -> bool {
    v.get("always_draw").and_then(Value::as_bool) == Some(true)
}

/// The always-drawn working visualisations' animations for a direction (`<dir>_animation`, else
/// `animation`), appended to `out`.
fn resolve_visualisations(list: &[Value], sel: Selector, out: &mut Vec<Layer>) {
    let dir = DIR_NAMES[dir4(sel.dir16) as usize];
    // Status lights are tinted by the machine's state, which isn't known yet: left out.
    let status = |v: &Value| v.get("apply_tint").and_then(Value::as_str) == Some("status");
    for v in list.iter().filter(|v| always_drawn(v) && !status(v)) {
        if let Some(a) = v.get(format!("{dir}_animation")).or_else(|| v.get("animation")) {
            resolve(a, sel, out);
        }
    }
}

/// 0 north, 1 east, 2 south, 3 west (nearest).
fn dir4(dir16: u8) -> u32 {
    ((dir16 as u32 + 2) / 4) % 4
}

pub(crate) fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn frame_count(v: &Value) -> u32 {
    num(v, "frame_count").unwrap_or(1.0) as u32
}

fn is_leaf(v: &Value) -> bool {
    v.get("filename").is_some() || v.get("filenames").is_some() || v.get("stripes").is_some()
}

/// Parts of a composite picture drawn together (trees), and alternatives tried in turn
/// (the character's animation sets).
const COMPOSITE_PARTS: &[&str] = &["shadow", "trunk", "leaves"];
const ALTERNATIVES: &[&str] = &[
    "idle_with_gun",
    "idle",
    "animation",
    "picture",
    "structure",
    "sprite",
    // Pipes, walls and heat pipes before their connections are known (that needs the bridge's
    // connection data), and underground belts and loaders by their entrance picture.
    "single",
    "straight_vertical_single",
    "direction_in",
    // A gate's pictures: the horizontal one when nothing says which (the probe in `from_prototype`).
    "horizontal_animation",
    // A cliff's pictures without a piece: the west-to-east one.
    "west_to_east",
];

/// The layers of a picture (any prototype graphics value, such as a fluid box's `pipe_picture`) for
/// `sel`, appended to `out`. False if nothing resolved.
pub fn resolve(v: &Value, sel: Selector, out: &mut Vec<Layer>) -> bool {
    match v {
        Value::Array(items) => {
            if items.is_empty() {
                return false;
            }
            // A list of animation elements (beacons' `animation_list`): each one that's always
            // drawn, not one of them as a variation. Its layers are drawn in its own render layer.
            if items.iter().all(|i| i.get("animation").is_some()) {
                let mut any = false;
                for i in items.iter().filter(|i| always_drawn(i)) {
                    let start = out.len();
                    any |= resolve(&i["animation"], sel, out);
                    let render = i.get("render_layer").and_then(Value::as_str).and_then(RenderLayer::parse);
                    for l in &mut out[start..] {
                        l.render_layer = render;
                    }
                }
                return any;
            }
            resolve(&items[sel.variation as usize % items.len()], sel, out)
        }
        Value::Object(o) => {
            if let Some(layers) = o.get("layers").and_then(Value::as_array) {
                let mut any = false;
                for l in layers {
                    any |= resolve(l, sel, out);
                }
                return any;
            }
            if o.contains_key("north") {
                let key = ["north", "east", "south", "west"][dir4(sel.dir16) as usize];
                return resolve(o.get(key).unwrap_or(&o["north"]), sel, out);
            }
            if let Some(sheets) = o.get("sheets").and_then(Value::as_array) {
                let mut any = false;
                for s in sheets {
                    any |= resolve_sheet(s, sel, out);
                }
                return any;
            }
            if let Some(sheet) = o.get("sheet") {
                return resolve_sheet(sheet, sel, out);
            }
            if is_leaf(v) {
                let base = match num(v, "direction_count") {
                    Some(n) if n > 1.0 => {
                        let n = n as u32;
                        let d = match sel.orientation {
                            Some(o) => ((o as f64 / 65536.0 * n as f64).round() as u32) % n,
                            None => ((sel.dir16 as f32 / 16.0 * n as f32).round() as u32) % n,
                        };
                        d * frame_count(v).max(1)
                    }
                    // A picture with variations (a wall's pieces): each variation's frames follow the last.
                    _ => match num(v, "variation_count") {
                        Some(n) if n > 1.0 => (sel.variation % n as u32) * frame_count(v).max(1),
                        _ => 0,
                    },
                };
                return resolve_animated(v, FrameBase::Index(base), out);
            }
            let mut any = false;
            for part in COMPOSITE_PARTS {
                if let Some(p) = o.get(*part) {
                    let first = out.len();
                    any |= resolve(p, sel, out);
                    if *part == "leaves" {
                        out[first..].iter_mut().for_each(|l| l.leaves = true);
                    }
                }
            }
            if any {
                return true;
            }
            // An underground belt's output picture, when asked for; else its entrance (below). The game
            // keeps the belt's direction of travel on both ends but draws the output turned back the other
            // way (the sheet's east picture is the entrance's, its west one the exit's), so it takes the
            // opposite direction's picture.
            if sel.belt_output
                && let Some(out_picture) = o.get("direction_out")
            {
                let facing = Selector {
                    dir16: (sel.dir16 + 8) % 16,
                    orientation: sel.orientation.map(|o| o.wrapping_add(0x8000)),
                    ..sel
                };
                return resolve(out_picture, facing, out);
            }
            // The named piece, when the object has it; a mod's picture without it takes the usual pick.
            if let Some(piece) = sel.piece
                && let Some(named) = o.get(piece)
            {
                return resolve(named, sel, out);
            }
            ALTERNATIVES.iter().filter_map(|k| o.get(*k)).any(|alt| resolve(alt, sel, out))
        }
        _ => false,
    }
}

/// A sheet (SpriteSheet in Sprite4Way, SpriteVariations or AnimationVariations): with
/// `variation_count`, rows are variations and columns frames (or variations along the line when
/// there's one frame); without, its frames are the four directions. A sheet with two frames has
/// one for north and south and one for east and west, as a storage tank's does; one frame is
/// the same picture for every direction.
fn resolve_sheet(v: &Value, sel: Selector, out: &mut Vec<Layer>) -> bool {
    if v.get("layers").is_some() {
        return resolve(v, sel, out);
    }
    let frames = frame_count(v);
    let pick = match num(v, "variation_count") {
        Some(n) if n >= 1.0 => {
            // A resource's sheet: the stage picks the row and the variation the column, one fixed cell.
            if let Some(stage) = sel.stage
                && n > 1.0
            {
                let row = stage.min(n as u32 - 1);
                return resolve_leaf(v, LeafPick::Index(row * frames.max(1) + sel.variation % frames.max(1)), out);
            }
            let variation = sel.variation % n as u32;
            if frames > 1 {
                return resolve_animated(v, FrameBase::Row(variation), out);
            }
            LeafPick::Index(variation)
        }
        _ => {
            let dirs = num(v, "frames").unwrap_or(4.0) as u32;
            LeafPick::Index(dir4(sel.dir16) % dirs.max(1))
        }
    };
    resolve_leaf(v, pick, out)
}

/// The layers of variation `variation` of a picture: a sheet with `variation_count` (rows or cells of
/// variations), a list of variations, or any other picture `resolve` takes. False if nothing resolved.
pub(crate) fn resolve_variation(v: &Value, variation: u32, out: &mut Vec<Layer>) -> bool {
    let sel = Selector { variation, ..Default::default() };
    if v.get("variation_count").is_some() && v.get("layers").is_none() {
        resolve_sheet(v, sel, out)
    } else {
        resolve(v, sel, out)
    }
}

/// A plain picture (one `filename`, no frames to choose from) as its one layer.
pub(crate) fn single_layer(v: &Value) -> Option<Layer> {
    let mut out = Vec::new();
    resolve_leaf(v, LeafPick::Index(0), &mut out).then(|| out.pop()).flatten()
}

enum LeafPick {
    /// The n-th frame, counted along lines of `line_length` and across files and stripes.
    Index(u32),
    /// A cell by column and row (sheets of variations by frames).
    Cell { col: u32, row: u32 },
}

/// Where an animated leaf's frames are: frame k at `LeafPick::Index(base + k)`, or at
/// `LeafPick::Cell { col: k, row }`.
enum FrameBase {
    /// Frames counted from `base`, as for `LeafPick::Index` (a direction's frames start at its own base).
    Index(u32),
    /// Frames along sheet row `row`, one per column.
    Row(u32),
}

impl FrameBase {
    fn pick(&self, k: u32) -> LeafPick {
        match *self {
            Self::Index(base) => LeafPick::Index(base + k),
            Self::Row(row) => LeafPick::Cell { col: k, row },
        }
    }
}

/// The frames of a leaf in the order they play, as frame numbers 0..frame_count. `frame_sequence`
/// picks and orders them (its numbers count from 1 in the data), then `run_mode` reverses or bounces
/// them. `repeat_count` is ignored: the frames wrap round instead, so a repeated layer stays in step.
fn play_order(v: &Value) -> Vec<u32> {
    let fc = frame_count(v).max(1);
    let mut seq: Vec<u32> = match v.get("frame_sequence").and_then(Value::as_array) {
        Some(items) => items
            .iter()
            .filter_map(Value::as_f64)
            .map(|f| f as i64 - 1)
            .filter(|&k| k >= 0 && k < fc as i64)
            .map(|k| k as u32)
            .collect(),
        None => (0..fc).collect(),
    };
    if seq.is_empty() {
        seq.push(0);
    }
    match v.get("run_mode").and_then(Value::as_str) {
        Some("backward") => seq.reverse(),
        // Forward, then back without repeating the first or last frame (0,1,2,3 gives 0,1,2,3,2,1).
        Some("forward-then-backward") if seq.len() > 2 => {
            let back: Vec<u32> = seq[1..seq.len() - 1].iter().rev().copied().collect();
            seq.extend(back);
        }
        _ => {}
    }
    seq
}

/// Resolves an animated leaf: its first played frame as the layer (as `resolve_leaf` does), with
/// `anim` set when it plays more than one frame. Returns false if nothing could be resolved.
fn resolve_animated(v: &Value, base: FrameBase, out: &mut Vec<Layer>) -> bool {
    let order = play_order(v);
    if !resolve_leaf(v, base.pick(order[0]), out) {
        return false;
    }
    if order.len() > 1 {
        let mut frames = Vec::with_capacity(order.len());
        for &k in &order {
            let mut one = Vec::with_capacity(1);
            // A frame that can't be found: the layer stays a single picture.
            if !resolve_leaf(v, base.pick(k), &mut one) {
                return true;
            }
            frames.extend(one.into_iter().map(|l| l.rect));
        }
        if let Some(layer) = out.last_mut() {
            let speed = num(v, "animation_speed").unwrap_or(1.0) as f32;
            layer.anim = Some(Arc::new(LayerAnim { frames, speed }));
        }
    }
    true
}

fn size(v: &Value) -> Option<(u32, u32)> {
    if let (Some(w), Some(h)) = (num(v, "width"), num(v, "height")) {
        return Some((w as u32, h as u32));
    }
    match v.get("size")? {
        Value::Number(n) => n.as_f64().map(|s| (s as u32, s as u32)),
        Value::Array(a) if a.len() == 2 => Some((a[0].as_f64()? as u32, a[1].as_f64()? as u32)),
        _ => None,
    }
}

fn origin(v: &Value) -> (u32, u32) {
    if let Some(Value::Array(p)) = v.get("position") {
        let x = p.first().and_then(Value::as_f64).unwrap_or(0.0);
        let y = p.get(1).and_then(Value::as_f64).unwrap_or(0.0);
        return (x as u32, y as u32);
    }
    (num(v, "x").unwrap_or(0.0) as u32, num(v, "y").unwrap_or(0.0) as u32)
}

pub(crate) fn vec2(v: Option<&Value>) -> [f32; 2] {
    match v {
        Some(Value::Array(a)) if a.len() == 2 => {
            [a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]
        }
        Some(Value::Object(o)) => [
            o.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            o.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        ],
        _ => [0.0, 0.0],
    }
}

/// A Factorio colour: `{r, g, b, a}` or `[r, g, b, a]`, in 0-1, or 0-255 when any part is over 1.
pub(crate) fn colour(v: Option<&Value>) -> [f32; 4] {
    let parts: Vec<f64> = match v {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).collect(),
        Some(Value::Object(o)) => {
            ["r", "g", "b", "a"].iter().filter_map(|k| o.get(*k).and_then(Value::as_f64)).collect()
        }
        _ => return [1.0; 4],
    };
    let scale = if parts.iter().any(|p| *p > 1.0) { 255.0 } else { 1.0 };
    let get = |i: usize, d: f64| parts.get(i).copied().unwrap_or(d) / if i < parts.len() { scale } else { 1.0 };
    [get(0, 1.0) as f32, get(1, 1.0) as f32, get(2, 1.0) as f32, get(3, 1.0) as f32]
}

fn resolve_leaf(v: &Value, pick: LeafPick, out: &mut Vec<Layer>) -> bool {
    let Some((w, h)) = size(v) else { return false };
    let (x0, y0) = origin(v);
    let line_length = num(v, "line_length").filter(|l| *l > 0.0).map(|l| l as u32);

    let (file, col, row): (Option<&str>, u32, u32) = if let Some(stripes) = v.get("stripes").and_then(Value::as_array) {
        let LeafPick::Index(mut i) = pick else { return false };
        fn stripe(s: &Value) -> (Option<&str>, u32, u32) {
            let sw = num(s, "width_in_frames").unwrap_or(1.0).max(1.0) as u32;
            let sh = num(s, "height_in_frames").unwrap_or(1.0).max(1.0) as u32;
            (s.get("filename").and_then(Value::as_str), sw, sh)
        }
        let mut found = None;
        if num(v, "direction_count").is_some_and(|n| n > 1.0) {
            // Directions down, frames across: the stripes tile that grid left to right, starting a
            // new band of directions once a band's frames are all there. So a stripe may hold every
            // frame of its directions (the car's body) or just one (its mask and shadow, one stripe
            // per frame, the same file repeated).
            let fc = frame_count(v).max(1);
            let (d, k) = (i / fc, i % fc);
            let (mut col0, mut row0) = (0, 0);
            for s in stripes {
                let (file, sw, sh) = stripe(s);
                if (col0..col0 + sw).contains(&k) && (row0..row0 + sh).contains(&d) {
                    found = Some((file, k - col0, d - row0));
                    break;
                }
                col0 += sw;
                if col0 >= fc {
                    col0 = 0;
                    row0 += sh;
                }
            }
        } else {
            // Frames counted row by row through each stripe in turn.
            for s in stripes {
                let (file, sw, sh) = stripe(s);
                if i < sw * sh {
                    found = Some((file, i % sw, i / sw));
                    break;
                }
                i -= sw * sh;
            }
        }
        match found {
            Some(f) => f,
            None => return false,
        }
    } else if let Some(files) = v.get("filenames").and_then(Value::as_array) {
        let LeafPick::Index(i) = pick else { return false };
        let per_line = line_length.unwrap_or(1);
        let lines = num(v, "lines_per_file").unwrap_or(1.0) as u32;
        let per_file = (per_line * lines).max(1);
        let Some(f) = files.get((i / per_file) as usize).and_then(Value::as_str) else { return false };
        let j = i % per_file;
        (Some(f), j % per_line, j / per_line)
    } else {
        let f = v.get("filename").and_then(Value::as_str);
        match pick {
            LeafPick::Cell { col, row } => (f, col, row),
            LeafPick::Index(i) => match line_length {
                Some(l) => (f, i % l, i / l),
                // No line length: an animation's frames make one line, so with several frames each
                // direction starts a line of its own (belts); single frames stay on one line
                // (rotated sprites).
                None => match frame_count(v) {
                    fc if fc > 1 => (f, i % fc, i / fc),
                    _ => (f, i, 0),
                },
            },
        }
    };
    let Some(file) = file else { return false };

    let kind = if v.get("draw_as_shadow").and_then(Value::as_bool) == Some(true) {
        LayerKind::Shadow
    } else if v.get("draw_as_light").and_then(Value::as_bool) == Some(true) {
        LayerKind::Light
    } else if v.get("draw_as_glow").and_then(Value::as_bool) == Some(true) {
        LayerKind::Glow
    } else {
        LayerKind::Normal
    };
    out.push(Layer {
        rect: SpriteRect { file: Arc::from(file), x: x0 + col * w, y: y0 + row * h, w, h },
        scale: num(v, "scale").unwrap_or(1.0) as f32,
        shift: vec2(v.get("shift")),
        kind,
        tint: colour(v.get("tint")),
        additive: v.get("blend_mode").and_then(Value::as_str).is_some_and(|m| m.starts_with("additive")),
        runtime_tint: v.get("apply_runtime_tint").and_then(Value::as_bool) == Some(true),
        leaves: false,
        render_layer: None,
        anim: None,
        mirrored: false,
    });
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A four-frame strip, two frames to a line, 0.5 frames per tick.
    fn strip() -> Value {
        json!({"filename":"a.png","width":10,"height":20,"frame_count":4,"line_length":2,"animation_speed":0.5})
    }

    /// The (x, y) of each of a layer's animation frames.
    fn frame_xys(l: &Layer) -> Vec<(u32, u32)> {
        l.anim.as_ref().expect("animated").frames.iter().map(|f| (f.x, f.y)).collect()
    }

    /// The (x, y) of the picture shown at `progress`.
    fn at(l: &Layer, progress: f64) -> (u32, u32) {
        let r = l.rect_at(progress);
        (r.x, r.y)
    }

    fn resolve_all(v: &Value, sel: Selector) -> Vec<Layer> {
        let mut out = Vec::new();
        assert!(resolve(v, sel, &mut out));
        out
    }

    #[test]
    fn an_icon_layer_is_placed_by_its_shift_and_its_own_size_in_the_box() {
        // A 16 pixel picture at scale 1 is half a tile; the shift is in whole boxes.
        let small = Layer {
            rect: SpriteRect { file: Arc::from("small.png"), x: 0, y: 0, w: 16, h: 16 },
            scale: 1.0,
            shift: [0.25, -0.25],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            anim: None,
            render_layer: None,
            mirrored: false,
        };
        let (offset, size) = small.icon_box(0.3);
        assert!((offset[0] - 0.075).abs() < 1e-12 && (offset[1] + 0.075).abs() < 1e-12, "{offset:?}");
        assert!((size[0] - 0.15).abs() < 1e-12 && (size[1] - 0.15).abs() < 1e-12, "{size:?}");
        // In a 32 pixel box (one icon's pixels) the layer is 16 pixels, with its shift in pixels.
        let (offset, size) = small.icon_box(32.0);
        assert_eq!((offset, size), ([8.0, -8.0], [16.0, 16.0]));
    }

    #[test]
    fn strip_plays_forward_and_wraps() {
        let out = resolve_all(&strip(), Selector::default());
        assert_eq!(out.len(), 1);
        let anim = out[0].anim.as_ref().expect("animated");
        assert_eq!(frame_xys(&out[0]), vec![(0, 0), (10, 0), (0, 20), (10, 20)]);
        assert_eq!(anim.speed, 0.5);
        assert_eq!(at(&out[0], 3.0), (10, 0));
        assert_eq!(at(&out[0], 16.0), (0, 0));
        assert_eq!(at(&out[0], -1.0), (10, 20));
    }

    #[test]
    fn backward_run_mode_reverses_frames() {
        let mut v = strip();
        v["run_mode"] = json!("backward");
        let out = resolve_all(&v, Selector::default());
        assert_eq!(frame_xys(&out[0])[0], (10, 20));
        assert_eq!((out[0].rect.x, out[0].rect.y), (10, 20));
    }

    #[test]
    fn forward_then_backward_bounces_without_repeating_ends() {
        let mut v = strip();
        v["run_mode"] = json!("forward-then-backward");
        let out = resolve_all(&v, Selector::default());
        let xys = frame_xys(&out[0]);
        assert_eq!(xys.len(), 6);
        assert_eq!(xys.iter().map(|p| p.0).collect::<Vec<_>>(), vec![0, 10, 0, 10, 0, 10]);
        assert_eq!(xys.iter().map(|p| p.1).collect::<Vec<_>>(), vec![0, 0, 20, 20, 20, 0]);
    }

    #[test]
    fn frame_sequence_picks_and_orders_frames() {
        let mut v = strip();
        v["frame_sequence"] = json!([1, 3, 2]);
        let out = resolve_all(&v, Selector::default());
        assert_eq!(frame_xys(&out[0]), vec![(0, 0), (0, 20), (10, 0)]);

        // Frame 9 doesn't exist, so it's dropped.
        v["frame_sequence"] = json!([1, 9, 2]);
        let out = resolve_all(&v, Selector::default());
        assert_eq!(frame_xys(&out[0]).len(), 2);
    }

    #[test]
    fn direction_frames_start_at_the_direction() {
        let v = json!({"filename":"a.png","width":10,"height":10,"frame_count":3,"line_length":3,"direction_count":2});
        let out = resolve_all(&v, Selector { dir16: 8, ..Default::default() });
        assert_eq!(frame_xys(&out[0]), vec![(0, 10), (10, 10), (20, 10)]);
    }

    #[test]
    fn sheet_variation_frames_run_along_the_row() {
        let v = json!({"sheet":{"filename":"a.png","width":10,"height":10,"frame_count":3,"variation_count":2}});
        let out = resolve_all(&v, Selector { variation: 1, ..Default::default() });
        assert_eq!(frame_xys(&out[0]), vec![(0, 10), (10, 10), (20, 10)]);
    }

    #[test]
    fn stripes_play_across_files() {
        let v = json!({
            "stripes": [
                {"filename":"s1.png","width_in_frames":2,"height_in_frames":1},
                {"filename":"s2.png","width_in_frames":2,"height_in_frames":1}
            ],
            "width": 10,
            "height": 10,
            "frame_count": 4
        });
        let out = resolve_all(&v, Selector::default());
        let files: Vec<&str> = out[0].anim.as_ref().expect("animated").frames.iter().map(|f| &*f.file).collect();
        assert_eq!(files, vec!["s1.png", "s1.png", "s2.png", "s2.png"]);
        assert_eq!(frame_xys(&out[0]).iter().map(|p| p.0).collect::<Vec<_>>(), vec![0, 10, 0, 10]);
    }

    #[test]
    fn rotated_stripes_tile_frames_across_and_directions_down() {
        // The car's shadow: 2 frames, 64 directions, one stripe per frame per band of directions.
        let st = |f: &str, h: u32| json!({"filename": f, "width_in_frames": 1, "height_in_frames": h});
        let v = json!({
            "stripes": [st("s1.png", 22), st("s1.png", 22), st("s2.png", 22), st("s2.png", 22), st("s3.png", 20), st("s3.png", 20)],
            "width": 10, "height": 10, "frame_count": 2, "direction_count": 64
        });
        // Direction 30 (orientation 30/64): the second band, row 8, in both frames.
        let out = resolve_all(&v, Selector { orientation: Some(30 * 1024), ..Default::default() });
        let frames = &out[0].anim.as_ref().expect("animated").frames;
        assert_eq!(
            frames.iter().map(|f| (&*f.file, f.x, f.y)).collect::<Vec<_>>(),
            vec![("s2.png", 0, 80), ("s2.png", 0, 80)]
        );

        // The car's body: both frames in each stripe.
        let body = json!({
            "stripes": [{"filename":"b1.png","width_in_frames":2,"height_in_frames":11}, {"filename":"b2.png","width_in_frames":2,"height_in_frames":11}],
            "width": 10, "height": 10, "frame_count": 2, "direction_count": 22
        });
        let out =
            resolve_all(&body, Selector { orientation: Some((12 * 65536 / 22 + 1) as u16), ..Default::default() });
        let frames = &out[0].anim.as_ref().expect("animated").frames;
        assert_eq!(
            frames.iter().map(|f| (&*f.file, f.x, f.y)).collect::<Vec<_>>(),
            vec![("b2.png", 0, 10), ("b2.png", 10, 10)]
        );
    }

    /// An iron-ore-shaped sheet: 8 variations (rows, the stages) of 8 frames (columns), 128 pixels a cell.
    fn ore_sheet() -> Value {
        json!({"sheet": {"filename":"ore.png","width":128,"height":128,"frame_count":8,"variation_count":8}})
    }

    /// The (column, row) of a cell of `ore_sheet`, from the layer's rect.
    fn cell(l: &Layer) -> (u32, u32) {
        (l.rect.x / 128, l.rect.y / 128)
    }

    #[test]
    fn resource_stage_picks_the_first_count_the_amount_reaches() {
        let counts = [15000, 9500, 5500, 2900, 1300, 400, 150, 80];
        assert_eq!(resource_stage(100000, &counts), 0);
        assert_eq!(resource_stage(15000, &counts), 0);
        assert_eq!(resource_stage(14999, &counts), 1);
        assert_eq!(resource_stage(80, &counts), 7);
        assert_eq!(resource_stage(10, &counts), 7);
        assert_eq!(resource_stage(10, &[]), 0);
    }

    #[test]
    fn resource_sheet_picks_stage_row_and_variation_column() {
        let mut out = Vec::new();
        let sel = Selector { variation: 3, stage: Some(0), ..Default::default() };
        assert!(resolve(&ore_sheet(), sel, &mut out));
        assert_eq!(cell(&out[0]), (3, 0));
        assert!(out[0].anim.is_none());

        let mut out = Vec::new();
        let sel = Selector { variation: 9, stage: Some(2), ..Default::default() };
        assert!(resolve(&ore_sheet(), sel, &mut out));
        assert_eq!(cell(&out[0]), (1, 2));
        assert!(out[0].anim.is_none());
    }

    #[test]
    fn resource_stage_past_the_last_row_uses_the_last_row() {
        let mut out = Vec::new();
        let sel = Selector { variation: 0, stage: Some(20), ..Default::default() };
        assert!(resolve(&ore_sheet(), sel, &mut out));
        assert_eq!(cell(&out[0]), (0, 7));
    }

    #[test]
    fn without_a_stage_the_sheet_is_still_an_animation() {
        let out = resolve_all(&ore_sheet(), Selector { variation: 2, ..Default::default() });
        assert_eq!(out[0].anim.as_ref().expect("animated").frames.len(), 8);
        assert_eq!(cell(&out[0]), (0, 2));
    }

    #[test]
    fn single_frames_are_not_animated() {
        let one = json!({"filename":"a.png","width":10,"height":10});
        assert!(resolve_all(&one, Selector::default())[0].anim.is_none());

        // A repeat count alone doesn't make an animation.
        let repeated = json!({"filename":"a.png","width":10,"height":10,"repeat_count":64});
        assert!(resolve_all(&repeated, Selector::default())[0].anim.is_none());
    }

    #[test]
    fn missing_speed_is_one() {
        let mut v = strip();
        v.as_object_mut().expect("object").remove("animation_speed");
        let out = resolve_all(&v, Selector::default());
        assert_eq!(out[0].anim.as_ref().expect("animated").speed, 1.0);
    }

    #[test]
    fn only_animated_layers_carry_frames() {
        let v = json!({"layers": [strip(), {"filename":"b.png","width":5,"height":5}]});
        let out = resolve_all(&v, Selector::default());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].anim.as_ref().expect("animated").frames.len(), 4);
        assert!(out[1].anim.is_none());
    }

    /// A transport belt prototype whose animation set has 16 frames in one line (no `*_index`
    /// keys, so every direction takes Factorio's default row).
    fn belt_proto(speed: Option<f64>, coefficient: Option<f64>) -> Value {
        let mut v = json!({
            "type": "transport-belt",
            "name": "belt",
            "belt_animation_set": {"animation_set": {
                "filename": "belt.png", "width": 64, "height": 64, "frame_count": 16, "line_length": 16
            }}
        });
        if let Some(s) = speed {
            v["speed"] = json!(s);
        }
        if let Some(c) = coefficient {
            v["animation_speed_coefficient"] = json!(c);
        }
        v
    }

    #[test]
    fn belt_frames_per_tick_is_speed_times_coefficient() {
        let g = EntityGraphics::from_prototype(&belt_proto(Some(0.0625), Some(32.0))).expect("a belt");
        assert_eq!(g.belt_frames_per_tick, Some(2.0));
        assert_eq!(g.belt_frame_count, 16);
        // The coefficient is 1 when the prototype doesn't say.
        let g = EntityGraphics::from_prototype(&belt_proto(Some(0.0625), None)).expect("a belt");
        assert_eq!(g.belt_frames_per_tick, Some(0.0625));
        // No speed, no rate.
        let g = EntityGraphics::from_prototype(&belt_proto(None, Some(32.0))).expect("a belt");
        assert_eq!(g.belt_frames_per_tick, None);
    }

    #[test]
    fn belt_frames_wrap_round_the_frame_count() {
        let g = EntityGraphics::from_prototype(&belt_proto(Some(0.0625), Some(32.0))).expect("a belt");
        let at = |frame: u32| {
            let mut out = Vec::new();
            assert!(g.resolve(Selector { frame, ..Selector::default() }, &mut out));
            (out[0].rect.file.clone(), out[0].rect.x, out[0].rect.y)
        };
        assert_eq!(at(3), at(19));
        assert_ne!(at(3), at(4));
    }

    /// An inserter prototype with plain pictures. `closed` adds a `hand_closed_picture`.
    fn inserter_proto(closed: bool) -> Value {
        let pic = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let mut v = json!({
            "type": "inserter",
            "name": "inserter",
            "platform_picture": pic("platform.png"),
            "hand_base_picture": pic("base.png"),
            "hand_open_picture": pic("open.png"),
            "pickup_position": [0.0, -1.0],
            "insert_position": [0.0, 1.2],
            "rotation_speed": 0.014,
            "extension_speed": 0.035,
        });
        if closed {
            v["hand_closed_picture"] = pic("closed.png");
            v["hand_closed_shadow"] = pic("closed-shadow.png");
        }
        v
    }

    #[test]
    fn inserter_arm_reads_drop_and_speeds() {
        let g = EntityGraphics::from_prototype(&inserter_proto(true)).expect("an inserter");
        assert_eq!(g.render_layer, RenderLayer::Floor, "the platform lies under the belts");
        let arm = g.inserter.expect("an inserter arm");
        assert_eq!(arm.drop, [0.0, 1.2]);
        assert_eq!(arm.pickup, [0.0, -1.0]);
        assert_eq!(arm.rotation_speed, 0.014);
        assert_eq!(arm.extension_speed, 0.035);
        assert_eq!(&*arm.hand_closed.rect.file, "closed.png");
        assert!(arm.hand_closed_shadow.is_some());
    }

    #[test]
    fn pipes_are_drawn_over_shadows() {
        let pic = json!({"filename": "p.png", "width": 32, "height": 32});
        let ptg = json!({"type": "pipe-to-ground", "name": "p", "picture": pic});
        let g = EntityGraphics::from_prototype(&ptg).expect("a pipe-to-ground");
        assert!(g.over_shadows);
        assert_eq!(g.render_layer, RenderLayer::Floor);
        let pipe = json!({"type": "pipe", "name": "p", "picture": pic});
        assert!(EntityGraphics::from_prototype(&pipe).expect("a pipe").over_shadows);
        // An infinity pipe has the pipe's pictures, so it is drawn the same way.
        let infinity = json!({"type": "infinity-pipe", "name": "p", "picture": pic});
        let g = EntityGraphics::from_prototype(&infinity).expect("an infinity pipe");
        assert!(g.over_shadows);
        assert_eq!(g.render_layer, RenderLayer::Floor);
        let inserter = EntityGraphics::from_prototype(&inserter_proto(true)).expect("an inserter");
        assert!(!inserter.over_shadows, "an inserter's shadows still darken the ground");
    }

    #[test]
    fn inserter_arm_falls_back_to_the_open_hand() {
        let g = EntityGraphics::from_prototype(&inserter_proto(false)).expect("an inserter");
        let arm = g.inserter.expect("an inserter arm");
        assert_eq!(arm.hand_closed.rect, arm.hand_open.rect);
        assert!(arm.hand_closed_shadow.is_none());
    }

    #[test]
    fn inserter_arm_speeds_default_when_missing() {
        let mut v = inserter_proto(false);
        v.as_object_mut().expect("an object").remove("rotation_speed");
        v.as_object_mut().expect("an object").remove("extension_speed");
        let arm = EntityGraphics::from_prototype(&v).and_then(|g| g.inserter).expect("an inserter arm");
        assert_eq!(arm.rotation_speed, 0.01);
        assert_eq!(arm.extension_speed, 0.03);
    }

    #[test]
    fn orientation_picks_the_direction_of_a_many_direction_leaf() {
        // 64 directions, 8 to a line: a quarter turn (index 16) is the third line's first picture.
        let v = json!({"filename":"r.png","width":10,"height":10,"direction_count":64,"line_length":8});
        let out = resolve_all(&v, Selector { orientation: Some(16384), ..Default::default() });
        assert_eq!((out[0].rect.x, out[0].rect.y), (0, 20));
    }

    /// An underground belt's structure as the game has it: a 768 px sheet of 192 px cells, four
    /// directions across a row (north, east, south, west). The entrance is the row at y 192, the
    /// output the row at y 0.
    fn underground_proto() -> Value {
        let sheet =
            |y: u32| json!({"sheet": {"filename": "ug.png", "width": 192, "height": 192, "y": y, "scale": 0.5}});
        json!({
            "type": "underground-belt",
            "name": "underground",
            "structure": {"direction_in": sheet(192), "direction_out": sheet(0)}
        })
    }

    #[test]
    fn underground_pair_going_east_draws_entrance_facing_east_and_exit_facing_west() {
        let g = EntityGraphics::from_prototype(&underground_proto()).expect("an underground belt");
        let mut entrance = Vec::new();
        assert!(g.resolve(Selector { dir16: 4, ..Default::default() }, &mut entrance));
        assert_eq!((entrance[0].rect.x, entrance[0].rect.y), (192, 192));

        // The exit keeps the belt's direction (east) but its picture is the west one, in the output row.
        let mut output = Vec::new();
        assert!(g.resolve(Selector { dir16: 4, belt_output: true, ..Default::default() }, &mut output));
        assert_eq!((output[0].rect.x, output[0].rect.y), (576, 0));
    }

    #[test]
    fn underground_output_picture_is_chosen_by_belt_output() {
        let g = EntityGraphics::from_prototype(&underground_proto()).expect("an underground belt");
        // North-going: the entrance's north picture, and the output's south one from the output row.
        let mut entrance = Vec::new();
        assert!(g.resolve(Selector::default(), &mut entrance));
        assert_eq!((entrance[0].rect.x, entrance[0].rect.y), (0, 192));

        let mut output = Vec::new();
        assert!(g.resolve(Selector { belt_output: true, ..Default::default() }, &mut output));
        assert_eq!((output[0].rect.x, output[0].rect.y), (384, 0));
    }

    /// A splitter with a four-way structure, a structure patch, and a belt animation set of 16
    /// frames in one line (no `*_index` keys, so the straight north belt takes row 2).
    fn splitter_proto() -> Value {
        let pic = |y: u32| json!({"filename": "sp.png", "width": 32, "height": 32, "x": 0, "y": y});
        json!({
            "type": "splitter",
            "name": "splitter",
            "speed": 0.03125,
            "animation_speed_coefficient": 32.0,
            "structure": {"north": pic(0), "east": pic(0), "south": pic(0), "west": pic(0)},
            "structure_patch": {"north": pic(96), "east": pic(96), "south": pic(96), "west": pic(96)},
            "belt_animation_set": {"animation_set": {
                "filename": "belt.png", "width": 64, "height": 64, "frame_count": 16, "line_length": 16
            }}
        })
    }

    #[test]
    fn splitter_structure_animates_at_its_belt_speed_and_coefficients() {
        let mut proto = splitter_proto();
        proto["structure_animation_speed_coefficient"] = json!(0.7);
        proto["structure_animation_movement_cooldown"] = json!(12);
        let g = EntityGraphics::from_prototype(&proto).expect("a splitter");
        let anim = g.structure_anim.expect("an animated structure");
        assert!((anim.progress_per_tick - 0.03125 * 32.0 * 0.7).abs() < 1e-6);
        assert_eq!(anim.cooldown, 12);
    }

    #[test]
    fn splitter_draws_its_structure_and_patch() {
        let g = EntityGraphics::from_prototype(&splitter_proto()).expect("a splitter");
        let mut out = Vec::new();
        assert!(g.resolve(Selector::default(), &mut out));
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].rect.x, out[0].rect.y), (0, 0));
        assert_eq!((out[1].rect.x, out[1].rect.y), (0, 96));
        assert_eq!(g.render_layer, RenderLayer::Object);
    }

    /// An offshore pump: a four-direction body (a picture and a shadow layer each, the pictures' `y`
    /// being 0, 10, 20, 30 for north, east, south, west) and its legs (`y` 200, 210, 220, 230).
    fn offshore_pump_proto() -> Value {
        let body = |y: u32| {
            json!({"layers": [
                {"filename": "pump.png", "width": 32, "height": 32, "x": 0, "y": y},
                {"filename": "pump.png", "width": 32, "height": 32, "x": 0, "y": y + 100, "draw_as_shadow": true}
            ]})
        };
        let legs = |y: u32| json!({"filename": "legs.png", "width": 16, "height": 16, "x": 0, "y": y});
        json!({
            "type": "offshore-pump",
            "name": "offshore-pump",
            "graphics_set": {
                "animation": {"north": body(0), "east": body(10), "south": body(20), "west": body(30)},
                "base_pictures": {"north": legs(200), "east": legs(210), "south": legs(220), "west": legs(230)}
            }
        })
    }

    #[test]
    fn offshore_pump_draws_its_legs_under_its_body() {
        let g = EntityGraphics::from_prototype(&offshore_pump_proto()).expect("an offshore pump");
        let mut north = Vec::new();
        assert!(g.resolve(Selector { dir16: 0, ..Default::default() }, &mut north));
        let ys: Vec<u32> = north.iter().map(|l| l.rect.y).collect();
        assert_eq!(ys, vec![200, 0, 100]);

        let mut east = Vec::new();
        assert!(g.resolve(Selector { dir16: 4, ..Default::default() }, &mut east));
        let ys: Vec<u32> = east.iter().map(|l| l.rect.y).collect();
        assert_eq!(ys, vec![210, 10, 110]);
    }

    #[test]
    fn other_types_with_base_pictures_draw_no_legs() {
        let mut proto = offshore_pump_proto();
        proto["type"] = json!("pump");
        let g = EntityGraphics::from_prototype(&proto).expect("a picture");
        let mut out = Vec::new();
        assert!(g.resolve(Selector { dir16: 0, ..Default::default() }, &mut out));
        let ys: Vec<u32> = out.iter().map(|l| l.rect.y).collect();
        assert_eq!(ys, vec![0, 100]);
    }

    #[test]
    fn splitter_belt_under_runs_its_straight_belt() {
        let g = EntityGraphics::from_prototype(&splitter_proto()).expect("a splitter");
        let under = g.belt_under.expect("a belt under the splitter");
        assert_eq!(under.frame_count, 16);
        assert_eq!(under.frames_per_tick, 1.0);
        let at = |frame: u32| {
            let mut out = Vec::new();
            assert!(under.resolve(0, frame, &mut out));
            (out[0].rect.file.clone(), out[0].rect.x, out[0].rect.y)
        };
        assert_eq!(at(3), at(19));
        assert_ne!(at(3), at(4));
        // The row for a north belt: 2 rows of 16 frames in, so y is 2 * 64.
        assert_eq!(at(0).2, 128);
    }

    #[test]
    fn splitter_belt_under_resolves_its_end_cap_row() {
        // The set's `ending_north_index` is 14 (1-based), so the north end cap is row 13.
        let mut proto = splitter_proto();
        proto["belt_animation_set"]["ending_north_index"] = json!(14);
        let g = EntityGraphics::from_prototype(&proto).expect("a splitter");
        let under = g.belt_under.expect("a belt under the splitter");
        let mut out = Vec::new();
        assert!(under.resolve_cap(BeltShape::End, 0, 0, &mut out));
        assert_eq!((out[0].rect.x, out[0].rect.y), (0, 13 * 64));
    }

    #[test]
    fn transport_belts_have_no_belt_under() {
        let g = EntityGraphics::from_prototype(&belt_proto(Some(0.0625), Some(32.0))).expect("a belt");
        assert!(g.belt_under.is_none());
    }

    #[test]
    fn beacon_bottom_is_under_its_module_slots_and_top_over_them() {
        // A beacon's animation list, shaped as the game's: a floor-mechanics bottom and an object top.
        let leaf = |w: u32| json!({"filename": "x.png", "width": w, "height": w});
        let proto = json!({"type": "beacon", "graphics_set": {"animation_list": [
            {"render_layer": "floor-mechanics", "always_draw": true, "animation": leaf(212)},
            {"render_layer": "object", "always_draw": true, "animation": leaf(96)},
            {"render_layer": "object", "always_draw": false, "animation": leaf(40)}
        ]}});
        let g = EntityGraphics::from_prototype(&proto).expect("a beacon");
        let mut out = Vec::new();
        g.resolve(Selector::default(), &mut out);
        // The two always-drawn pictures; the working one is left to the machine's visualisations.
        assert_eq!(out.len(), 2);
        let bottom = out[0].render_layer.expect("the bottom's own layer");
        let top = out[1].render_layer.expect("the top's own layer");
        // The module slots are lower-object (drawn in between): bottom, then slots, then top.
        let slots = RenderLayer::parse("lower-object").expect("a layer");
        assert!(bottom < slots && slots < top);
        assert_eq!(top, RenderLayer::Object);
    }

    /// The file names of a selection's layers, in order.
    fn files(g: &EntityGraphics, sel: Selector) -> Vec<String> {
        let mut out = Vec::new();
        g.resolve(sel, &mut out);
        out.iter().map(|l| l.rect.file.to_string()).collect()
    }

    #[test]
    fn a_named_piece_is_taken_and_a_missing_one_falls_back() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({"type": "pipe", "pictures": {
            "straight_vertical": leaf("v.png"),
            "single": leaf("s.png"),
        }});
        let g = EntityGraphics::from_prototype(&proto).expect("a pipe");
        let piece = |p| Selector { piece: Some(p), ..Default::default() };
        assert_eq!(files(&g, piece("straight_vertical")), ["v.png"]);
        assert_eq!(files(&g, Selector::default()), ["s.png"], "no piece: the usual pick");
        assert_eq!(files(&g, piece("ending_up")), ["s.png"], "a piece the object lacks falls back");
    }

    #[test]
    fn a_gate_resolves_both_animations_and_defaults_to_horizontal() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({"type": "gate", "horizontal_animation": leaf("h.png"), "vertical_animation": leaf("v.png")});
        let g = EntityGraphics::from_prototype(&proto).expect("a gate");
        assert_eq!(files(&g, Selector::default()), ["h.png"]);
        assert_eq!(files(&g, Selector { piece: Some("vertical_animation"), ..Default::default() }), ["v.png"]);
        assert_eq!(files(&g, Selector { piece: Some("horizontal_animation"), ..Default::default() }), ["h.png"]);
    }

    #[test]
    fn a_cliff_takes_its_piece_and_its_picture_by_variation() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({"type": "cliff", "orientations": {
            "west_to_east": {"pictures": [leaf("w0.png"), leaf("w1.png")]},
            "none_to_south": {"pictures": [leaf("s0.png"), leaf("s1.png"), leaf("s2.png")]},
        }});
        let g = EntityGraphics::from_prototype(&proto).expect("a cliff");
        let with = |piece, variation| {
            let mut out = Vec::new();
            g.resolve(Selector { piece, variation, ..Default::default() }, &mut out);
            out.iter().map(|l| l.rect.file.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(with(Some("none_to_south"), 1), ["s1.png"]);
        assert_eq!(with(Some("none_to_south"), 4), ["s1.png"], "variation modulo the count");
        assert_eq!(with(Some("west_to_east"), 7), ["w1.png"]);
        assert_eq!(with(None, 0), ["w0.png"], "no piece: west to east");
        assert_eq!(with(Some("sideways"), 0), ["w0.png"], "a piece the cliff lacks falls back");
    }

    #[test]
    fn a_cliffs_lower_picture_is_drawn_under_its_upper_one_by_the_same_entry() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({"type": "cliff", "orientations": {
            "west_to_east": {
                "pictures": [leaf("w0.png"), leaf("w1.png")],
                "pictures_lower": [leaf("wl0.png"), leaf("wl1.png")],
            },
            "none_to_south": {
                "pictures": [leaf("s0.png"), leaf("s1.png"), leaf("s2.png")],
                "pictures_lower": [leaf("sl0.png"), leaf("sl1.png"), leaf("sl2.png")],
            },
        }});
        let g = EntityGraphics::from_prototype(&proto).expect("a cliff");
        let with = |piece, variation| {
            let mut out = Vec::new();
            g.resolve(Selector { piece, variation, ..Default::default() }, &mut out);
            out.iter().map(|l| l.rect.file.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(with(Some("none_to_south"), 1), ["sl1.png", "s1.png"]);
        assert_eq!(with(Some("west_to_east"), 7), ["wl1.png", "w1.png"]);
        assert_eq!(with(None, 0), ["wl0.png", "w0.png"], "no piece: west to east, lower first");

        let without = json!({"type": "cliff", "orientations": {
            "west_to_east": {"pictures": [leaf("w0.png"), leaf("w1.png")]},
        }});
        let g = EntityGraphics::from_prototype(&without).expect("a cliff");
        assert_eq!(files(&g, Selector::default()), ["w0.png"], "no lower pictures: the upper one alone");
    }

    #[test]
    fn a_leaf_with_variations_takes_its_variation_column() {
        // Three variations of one frame, along one line: variation 2 is the third, variation 4 the second.
        let proto = json!({"type": "wall", "pictures": {"single": {
            "filename": "w.png", "width": 32, "height": 32, "variation_count": 3,
        }}});
        let g = EntityGraphics::from_prototype(&proto).expect("a wall");
        let xs = |variation| {
            let mut out = Vec::new();
            g.resolve(Selector { variation, ..Default::default() }, &mut out);
            out[0].rect.x
        };
        assert_eq!((xs(0), xs(2), xs(4)), (0, 64, 32));
    }

    #[test]
    fn a_reactor_has_a_patch_per_heat_connection_joined_or_open() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        // Three connections, at tiles (-2, -2), (0, 2) and (2, 0); the joined and open sheets have 3 variations
        // each, along one row.
        let sheet = |file: &str| json!({"sheet": {"filename": file, "width": 32, "height": 32, "variation_count": 3}});
        let proto = json!({
            "type": "reactor", "name": "reactor",
            "picture": leaf("body.png"),
            // Its light is drawn apart, so it doesn't count as a lower layer.
            "lower_layer_picture": {"layers": [
                leaf("lower.png"),
                {"filename": "glow.png", "width": 32, "height": 32, "draw_as_light": true},
            ]},
            "heat_buffer": {"connections": [
                {"position": [-2, -2], "direction": 0},
                {"position": {"x": 0, "y": 2}, "direction": 4},
                {"position": [2, 0], "direction": 8},
            ]},
            "connection_patches_connected": sheet("joined.png"),
            "connection_patches_disconnected": sheet("open.png"),
        });
        let g = EntityGraphics::from_prototype(&proto).expect("a reactor");
        assert_eq!(g.lower_layers, 1, "the lower layer is drawn first");
        assert_eq!(g.heat_patches.len(), 3);
        assert_eq!(g.heat_patches[0].at, [-2.0, -2.0]);
        assert_eq!(g.heat_patches[1].at, [0.0, 2.0], "a position as an object");
        assert_eq!(g.heat_patches[2].at, [2.0, 0.0]);
        // Patch i takes variation i of each sheet: one layer each, the i-th cell along the sheet.
        for (i, patch) in g.heat_patches.iter().enumerate() {
            assert_eq!(patch.joined.len(), 1);
            assert_eq!(patch.joined[0].rect.x, 32 * i as u32);
            assert_eq!(&*patch.joined[0].rect.file, "joined.png");
            assert_eq!(&*patch.open[0].rect.file, "open.png");
        }
    }

    #[test]
    fn a_reactor_without_its_sheets_has_no_patches_and_other_types_no_lower_layer() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({
            "type": "reactor", "name": "reactor", "picture": leaf("body.png"),
            "heat_buffer": {"connections": [{"position": [0, 0]}]},
        });
        let g = EntityGraphics::from_prototype(&proto).expect("a reactor");
        assert_eq!(g.heat_patches.len(), 1, "a patch per connection, even with no sheets");
        assert!(g.heat_patches[0].joined.is_empty() && g.heat_patches[0].open.is_empty());

        let mut other = proto;
        other["type"] = json!("boiler");
        let g = EntityGraphics::from_prototype(&other).expect("a boiler");
        assert_eq!((g.lower_layers, g.heat_patches.len()), (0, 0));
        assert!(!g.lower_on_ground, "a boiler's lower layers are not on the ground");
    }

    #[test]
    fn a_cliffs_lower_picture_is_a_lower_layer_on_the_ground() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let with_lower = json!({"type": "cliff", "orientations": {
            "west_to_east": {"pictures": [leaf("w.png")], "pictures_lower": [leaf("wl.png")]},
        }});
        let g = EntityGraphics::from_prototype(&with_lower).expect("a cliff");
        assert_eq!((g.lower_layers, g.lower_on_ground), (1, true));

        let without = json!({"type": "cliff", "orientations": {
            "west_to_east": {"pictures": [leaf("w.png")]},
        }});
        let g = EntityGraphics::from_prototype(&without).expect("a cliff");
        assert_eq!((g.lower_layers, g.lower_on_ground), (0, true));
    }

    #[test]
    fn heat_connections_come_from_the_heat_buffer_or_a_heat_source() {
        let leaf = json!({"filename": "t.png", "width": 32, "height": 32});
        let reactor = json!({
            "type": "reactor", "name": "reactor", "picture": leaf.clone(),
            "heat_buffer": {"connections": [
                {"position": [-2, -2], "direction": 0},
                {"position": {"x": 0, "y": 2}, "direction": 4},
            ]},
        });
        let g = EntityGraphics::from_prototype(&reactor).expect("a reactor");
        assert_eq!(g.heat_connections, vec![([-2.0, -2.0], 0), ([0.0, 2.0], 4)]);

        let heat = json!({
            "type": "heat-pipe", "name": "heat", "picture": leaf.clone(),
            "energy_source": {"type": "heat", "connections": [{"position": [1, 0], "direction": 8}]},
        });
        let g = EntityGraphics::from_prototype(&heat).expect("a heat pipe");
        assert_eq!(g.heat_connections, vec![([1.0, 0.0], 8)]);

        // An electric source's connections are not heat connections.
        let electric = json!({
            "type": "lab", "name": "lab", "picture": leaf,
            "energy_source": {"type": "electric", "connections": [{"position": [1, 0], "direction": 8}]},
        });
        let g = EntityGraphics::from_prototype(&electric).expect("a lab");
        assert!(g.heat_connections.is_empty());
    }

    #[test]
    fn a_gate_reads_its_opening_speed_and_frames_and_a_wall_its_green_diode() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let gate = json!({
            "type": "gate", "name": "gate", "opening_speed": 0.0666,
            "horizontal_animation": {"layers": [
                {"filename": "g.png", "width": 32, "height": 32, "frame_count": 16, "line_length": 8},
                {"filename": "g-shadow.png", "width": 32, "height": 32, "frame_count": 16, "draw_as_shadow": true}
            ]},
            "vertical_animation": leaf("v.png"),
        });
        let g = EntityGraphics::from_prototype(&gate).expect("a gate");
        assert_eq!(g.opening_speed, Some(0.0666_f32));
        assert_eq!(g.gate_frames, 16);
        // A gate with no speed has none, and its frames default to one.
        let mut bare = gate.clone();
        bare.as_object_mut().expect("an object").remove("opening_speed");
        bare["horizontal_animation"] = leaf("h.png");
        let g = EntityGraphics::from_prototype(&bare).expect("a gate");
        assert_eq!((g.opening_speed, g.gate_frames), (None, 1));

        let wall = json!({
            "type": "wall", "name": "wall",
            "pictures": {"single": leaf("w.png")},
            "wall_diode_red": leaf("red.png"),
            "wall_diode_green": leaf("green.png"),
        });
        let g = EntityGraphics::from_prototype(&wall).expect("a wall");
        assert_eq!(g.diode_green, Some(leaf("green.png")));
        assert!(g.diode.is_some());
        assert_eq!(g.opening_speed, None);
        assert_eq!(g.gate_frames, 1, "walls have no gate frames");
    }

    #[test]
    fn a_storage_tank_has_its_window_background_and_the_centre_of_its_window_box() {
        let leaf = |file: &str| json!({"filename": file, "width": 32, "height": 32});
        let proto = json!({
            "type": "storage-tank", "name": "tank",
            "pictures": {"picture": leaf("tank.png"), "window_background": leaf("window.png")},
            "window_bounding_box": [[-1.0, -1.5], [1.0, 0.5]],
        });
        let g = EntityGraphics::from_prototype(&proto).expect("a tank");
        let (picture, centre) = g.window.expect("a window");
        assert_eq!(centre, [0.0, -0.5]);
        assert_eq!(picture, leaf("window.png"));

        // Without a background, or without a box, there is no window.
        let mut no_background = proto.clone();
        no_background["pictures"].as_object_mut().expect("an object").remove("window_background");
        assert!(EntityGraphics::from_prototype(&no_background).expect("a tank").window.is_none());
        let mut no_box = proto.clone();
        no_box.as_object_mut().expect("an object").remove("window_bounding_box");
        assert!(EntityGraphics::from_prototype(&no_box).expect("a tank").window.is_none());

        // Only tanks have one: a pipe's background is read by its piece, not here.
        let mut other = proto;
        other["type"] = json!("container");
        assert!(EntityGraphics::from_prototype(&other).expect("a container").window.is_none());
    }

    /// The x of each direction's picture (north, east, south, west, then north again) in a sheet of
    /// `frames` pictures, side by side.
    fn sheet_xs(frames: u32) -> Vec<u32> {
        let v = json!({"sheets": [{"filename": "t.png", "width": 10, "height": 10, "frames": frames}]});
        [0u8, 4, 8, 12]
            .iter()
            .map(|&dir16| {
                let out = resolve_all(&v, Selector { dir16, ..Default::default() });
                out[0].rect.x
            })
            .collect()
    }

    #[test]
    fn a_two_frame_sheet_has_one_picture_for_north_south_and_one_for_east_west() {
        assert_eq!(sheet_xs(2), vec![0, 10, 0, 10]);
    }

    #[test]
    fn a_four_frame_sheet_has_a_picture_per_direction() {
        assert_eq!(sheet_xs(4), vec![0, 10, 20, 30]);
    }

    #[test]
    fn a_one_frame_sheet_is_the_same_picture_in_every_direction() {
        assert_eq!(sheet_xs(1), vec![0, 0, 0, 0]);
    }

    #[test]
    fn explosions_and_projectiles_draw_between_the_wires_and_the_air() {
        assert_eq!(RenderLayer::parse("explosion"), Some(RenderLayer::Explosion));
        assert_eq!(RenderLayer::parse("projectile"), Some(RenderLayer::Projectile));
        assert_eq!(RenderLayer::parse("smoke"), Some(RenderLayer::AirObject));
        assert!(RenderLayer::Wires < RenderLayer::Explosion);
        assert!(RenderLayer::Explosion < RenderLayer::Projectile);
        assert!(RenderLayer::Projectile < RenderLayer::AirObject);
    }

    #[test]
    fn alt_mode_icons_draw_over_the_buildings_and_under_the_air_objects() {
        assert_eq!(RenderLayer::parse("entity-info-icon"), Some(RenderLayer::EntityInfo));
        assert_eq!(RenderLayer::parse("entity-info-icon-above"), Some(RenderLayer::EntityInfo));
        assert!(RenderLayer::Projectile < RenderLayer::EntityInfo);
        assert!(RenderLayer::EntityInfo < RenderLayer::AirObject);
    }
}
