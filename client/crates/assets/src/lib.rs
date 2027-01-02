//! Game assets: the user's Factorio install, the prototype data dump, and graphics compiled from
//! it. Wube's files are read from the install at runtime and never copied into this project.

pub mod alt_icons;
pub mod building;
pub mod collision;
pub mod cursor;
pub mod death;
pub mod effects;
pub mod fluid;
pub mod graphics;
pub mod gui;
pub mod install;
pub mod items;
pub mod lighting;
pub mod loader;
pub mod machines;
mod movers;
pub mod particles;
pub mod planners;
pub mod power;
pub mod running;
pub mod shaders;
pub mod shortcuts;
pub mod smoke;
pub mod tiles;
pub mod wires;
pub mod words;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

pub use alt_icons::{AltIcons, AltIconsDb};
pub use collision::CollisionDb;
pub use death::{DeathWords, death_fonts, death_words};
pub use effects::{AmmoLook, EffectSpawn, ExplosionLook, GunLook, ProjectileLook, ShellSpawn, TrailSmoke};
pub use graphics::{
    BeltShape, BeltUnder, EntityGraphics, InserterArm, Layer, LayerAnim, LayerKind, RenderLayer, Selector, SpriteRect,
    StructureAnim, resource_stage,
};
pub use install::{Install, cache_dir, ensure_dump, ensure_words, load_dump};
pub use items::{ItemGraphics, ModuleLook};
pub use lighting::{DaytimeLut, LampGraphics, LightDef};
pub use loader::{Loaded, Pixels, SpriteLoader};
pub use machines::{Visualisation, WorkingGraphics};
pub use movers::{GunRow, MoverAnims, MoverKind, pose, running_gun_row};
pub use particles::{
    Footprint, MovementParticles, ParticleLook, ParticleSpawn, TileTrigger, footprint_for, trigger_for,
};
pub use smoke::{SmokeLook, SmokeSource};
pub use tiles::{
    MainPictures, Material, Piece, PieceKind, PieceSet, SpecialTransition, TileEffect, TileGraphics, TilePictures,
    Transition, pick_weighted,
};
pub use wires::{PoleWires, WirePictures, WireStyle};
pub use words::Words;

/// The deconstruction mark's scale when the dump gives none: its 64 px picture is 0.8 tiles wide in the game
/// (measured at zooms 1, 2 and 4).
const DECONSTRUCTION_MARK_SCALE: f32 = 0.4;

/// The pictures of a damaged building's health bar (`utility-sprites`): one square per pip, by colour and
/// grey for the empty ones.
#[derive(Clone, Debug)]
pub struct HealthPips {
    pub green: Layer,
    pub yellow: Layer,
    pub red: Layer,
    pub grey: Layer,
}

impl HealthPips {
    /// The four pictures, or None unless all four are in the dump.
    pub fn from_dump(dump: &Value) -> Option<Self> {
        Some(Self {
            green: cursor::utility_layer(dump, "health_bar_green_pip")?,
            yellow: cursor::utility_layer(dump, "health_bar_yellow_pip")?,
            red: cursor::utility_layer(dump, "health_bar_red_pip")?,
            grey: cursor::utility_layer(dump, "bar_gray_pip")?,
        })
    }
}

/// The health bar's colour thresholds (`utility-constants.default.item_health_bar_colors`): the `threshold`
/// of its second and third entries, 1/3 and 2/3 when the dump gives none.
pub fn health_thresholds(dump: &Value) -> [f32; 2] {
    let colours = dump
        .get("utility-constants")
        .and_then(|u| u.get("default"))
        .and_then(|c| c.get("item_health_bar_colors"))
        .and_then(Value::as_array);
    let at = |i: usize, default: f32| {
        colours
            .and_then(|c| c.get(i))
            .and_then(|e| e.get("threshold"))
            .and_then(Value::as_f64)
            .map_or(default, |t| t as f32)
    };
    [at(1, 1.0 / 3.0), at(2, 2.0 / 3.0)]
}

/// What a capsule item does when used from the hand (`capsule_action`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapsuleLook {
    /// Used on the character itself (`use-on-self`: a fish), not thrown.
    pub on_self: bool,
    /// How far it can be thrown, in tiles (`attack_parameters.range`; 0 for `on_self`).
    pub range: f64,
    /// Ticks between two uses (`attack_parameters.cooldown`).
    pub cooldown: f64,
}

impl CapsuleLook {
    /// Reads a prototype's `capsule_action`: `use-on-self`, `throw` and `destroy-cliffs` are kept, any other
    /// type (remotes) is not. None too without `attack_parameters`. A missing range or cooldown is 0.
    pub fn from_prototype(proto: &Value) -> Option<Self> {
        let action = proto.get("capsule_action")?;
        let on_self = match action.get("type")?.as_str()? {
            "use-on-self" => true,
            "throw" | "destroy-cliffs" => false,
            _ => return None,
        };
        let attack = action.get("attack_parameters")?;
        Some(Self {
            on_self,
            range: if on_self { 0.0 } else { graphics::num(attack, "range").unwrap_or(0.0) },
            cooldown: graphics::num(attack, "cooldown").unwrap_or(0.0),
        })
    }
}

/// The colour of the range circle a thrown capsule shows (`utility-constants.default`, premultiplied), as the
/// game has it when the dump gives none.
pub const CAPSULE_RANGE_COLOUR: [f32; 4] = [0.05, 0.1, 0.05, 0.15];

/// Every entity and tile prototype's graphics, by prototype name.
#[derive(Default)]
pub struct GraphicsDb {
    /// The words in the player's language: prototype names and descriptions, and the interface's strings.
    pub words: Words,
    pub entities: HashMap<String, EntityGraphics>,
    pub tiles: HashMap<String, TileGraphics>,
    /// Items (every prototype with a `stack_size`), by name: how they look on belts and in hands.
    pub items: HashMap<String, ItemGraphics>,
    /// Tile effects (`tile-effect` prototypes: water's look), by name.
    pub tile_effects: HashMap<String, TileEffect>,
    /// Where copper wires join each pole, by prototype name.
    pub poles: HashMap<String, PoleWires>,
    /// The copper wire and its shadow, as given (utility sprites).
    pub wire_pictures: Option<WirePictures>,
    /// The same, measured from their pixels: filled by the caller (it reads the install), see
    /// [`WirePictures::measure`].
    pub wires: Option<WireStyle>,
    /// Smoke looks (`trivial-smoke` prototypes), by name.
    pub smokes: HashMap<String, SmokeLook>,
    /// Explosions (`explosion` prototypes), by name.
    pub explosions: HashMap<String, ExplosionLook>,
    /// Projectiles (`projectile` prototypes), by name.
    pub projectiles: HashMap<String, ProjectileLook>,
    /// Guns' attack parameters (`gun` prototypes), by name.
    pub guns: HashMap<String, GunLook>,
    /// Ammo (`ammo` prototypes), by name.
    pub ammo: HashMap<String, AmmoLook>,
    /// Entities' smoke sources, by prototype name (entities with at least one).
    pub entity_smoke: HashMap<String, Vec<SmokeSource>>,
    /// Particle looks (`optimized-particle` prototypes), by name.
    pub particles: HashMap<String, ParticleLook>,
    /// Entities' movement particles, by prototype name (entities with any).
    pub entity_movement: HashMap<String, Arc<MovementParticles>>,
    /// Tiles' `particle_tints` (primary, secondary), by tile name (tiles with them).
    pub tile_particle_tints: HashMap<String, [[f32; 4]; 2]>,
    /// The day/night colour table, from `utility-constants`.
    pub daytime_lut: Option<DaytimeLut>,
    /// The night colour table (256 x 16 RGBA8): filled by the caller (it reads the install, see
    /// [`lighting::load_lut`]).
    pub night_lut: Option<image::RgbaImage>,
    /// Capsule items (any prototype with a `capsule_action`), by name: what using them from the hand does.
    pub capsules: HashMap<String, CapsuleLook>,
    /// The colour of the range circle a thrown capsule shows (premultiplied). Set by `from_dump`; zero
    /// without a dump.
    pub capsule_range_colour: [f32; 4],
    /// Entity prototypes with no drawable picture found, by type (for coverage reports).
    pub missing: BTreeMap<String, Vec<String>>,
    /// What blocks a character, and the tiles' walking speeds (see [`collision`]).
    pub collision: CollisionDb,
    /// What building needs: footprints, placements, tile rules and tints (see [`building`]).
    pub building: building::BuildDb,
    /// The cursor box's pictures (`utility-sprites`), see [`cursor::CursorBox`].
    pub cursor_box: Option<cursor::CursorBox>,
    /// The electricity cursor box (blue), see [`cursor::CursorBox::from_dump_kind`].
    pub cursor_power: Option<cursor::CursorBox>,
    /// The white cursor box, round the entities related to the hovered one (secondary highlights).
    pub cursor_related: Option<cursor::CursorBox>,
    /// The green cursor box, round the underground a held one would pair with.
    pub cursor_pair: Option<cursor::CursorBox>,
    /// The orange-red cursor box, round the ghosts a held build would remove.
    pub cursor_not_allowed: Option<cursor::CursorBox>,
    /// The cursor box round what an area copy takes (`utility-sprites` `copy`), see [`cursor::AreaBorders`].
    pub cursor_copy: Option<cursor::CursorBox>,
    /// The cursor box round a blueprint's snap to grid cell (`utility-sprites` `blueprint_snap_rectangle`): its corners
    /// and the dashes its sides are drawn with, see [`cursor::CursorBox::from_dump_kind`].
    pub cursor_snap: Option<cursor::CursorBox>,
    /// The area tools' border colours (see [`cursor::AreaBorders`]).
    pub area_borders: cursor::AreaBorders,
    /// An inserter's indication arrow (`utility-sprites`), see [`cursor::utility_layer`].
    pub indication_arrow: Option<Layer>,
    /// An inserter's indication line (`utility-sprites`).
    pub indication_line: Option<Layer>,
    /// The dark blot behind Alt-mode's icons (`utility-sprites` `entity_info_dark_background`).
    pub entity_info_dark_background: Option<Layer>,
    /// The red sign over a blacklist's filters (`utility-sprites` `filter_blacklist`).
    pub filter_blacklist: Option<Layer>,
    /// Alt mode's icon settings of each entity prototype (`icon_draw_specification` and the like), see [`alt_icons`].
    pub alt_icons: AltIconsDb,
    /// The red striped square marking a tile that blocks a build (`utility-sprites.buildability_collision`).
    pub buildability_collision: Option<Layer>,
    /// The red cross on a building marked for deconstruction (`utility-sprites`). The dump gives it no
    /// scale; the game draws it at `DECONSTRUCTION_MARK_SCALE`.
    pub deconstruction_mark: Option<Layer>,
    /// The icon drawn as a mark on each building of a quality that draws one (`draw_sprite_by_default`), by
    /// quality name: all its layers (see [`gui::Quality`]). The normal quality has none.
    pub quality_marks: HashMap<String, Vec<Layer>>,
    /// The arrow on a building marked for upgrade (`utility-sprites` `upgrade_mark`), at its own scale and shift.
    pub upgrade_mark: Option<Layer>,
    /// The flag drawn on a blueprint window's preview over the snap to grid frame's middle (`utility-sprites`
    /// `spawn_flag`), at its own scale.
    pub spawn_flag: Option<Layer>,
    /// The health bar's pictures (`utility-sprites`), None unless all four are in the dump.
    pub health_pips: Option<HealthPips>,
    /// The health bar's colour thresholds: green from the second, yellow from the first (see
    /// [`health_thresholds`]).
    pub health_thresholds: [f32; 2],
    /// Electric poles' reach and which entities use electricity, see [`power::PowerDb`].
    pub power: power::PowerDb,
    /// Each gun's `attack_parameters.movement_slow_down_factor` (0 to 1), by gun name. Guns without one are
    /// not in it: the walk is not slowed for them.
    pub gun_slow_down: HashMap<String, f32>,
    /// An entity's fluid box connections, by prototype name, see [`fluid::FluidDb`].
    pub fluid: fluid::FluidDb,
    /// The arrow that shows which way fluid flows (`utility-sprites`).
    pub fluid_arrow: Option<Layer>,
    /// The arrow that shows fluid flowing both ways (`utility-sprites`).
    pub fluid_arrow_both: Option<Layer>,
    /// The pipe line drawn under an underground pipe's connection (`utility-sprites`).
    pub underground_pipe_line: Option<Layer>,
    /// The tint of an underground belt's tile when it is at its maximum distance
    /// (`utility-constants`, default [0, 1, 0, 1]).
    pub underground_belt_max_tint: [f32; 4],
    /// The same for an underground pipe (`utility-constants`, default [0, 1, 0, 1]).
    pub underground_pipe_max_tint: [f32; 4],
    /// Underground belts by name: the picture on each tile between an entrance and its exit.
    pub underground_sprite: HashMap<String, Layer>,
    /// Entities by name: the picture on each spot they could be placed (`placeable_position_visualization`).
    pub placeable_spot: HashMap<String, Layer>,
    /// The interface's styles, fonts and item icons (see [`gui`]).
    pub gui: gui::GuiDb,
}

/// Prototypes the game places in the world have a selection or collision box.
fn is_entity(proto: &Value) -> bool {
    proto.get("selection_box").is_some() || proto.get("collision_box").is_some()
}

/// A tint from `utility-constants.default`, or the game's default (green, opaque) when it is missing.
fn tint_or(constants: Option<&Value>, key: &str) -> [f32; 4] {
    constants.and_then(|c| c.get(key)).and_then(building::colour).unwrap_or([0.0, 1.0, 0.0, 1.0])
}

impl GraphicsDb {
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let Some(types) = dump.as_object() else { return db };
        db.wire_pictures = WirePictures::from_dump(dump);
        db.gui = gui::GuiDb::from_dump(dump);
        db.quality_marks = db
            .gui
            .qualities
            .iter()
            .filter(|(_, q)| q.draws_mark && !q.icon.is_empty())
            .map(|(name, q)| (name.clone(), q.icon.clone()))
            .collect();
        db.upgrade_mark = cursor::utility_layer(dump, "upgrade_mark");
        db.spawn_flag = cursor::utility_layer(dump, "spawn_flag");
        db.daytime_lut = DaytimeLut::from_dump(dump);
        db.collision = CollisionDb::from_dump(dump);
        db.building = building::BuildDb::from_dump(dump);
        db.cursor_box = cursor::CursorBox::from_dump(dump);
        db.cursor_power = cursor::CursorBox::from_dump_kind(dump, "electricity");
        // The white box (the vanilla sheet's fifth, which "train_visualization" shares).
        db.cursor_related = cursor::CursorBox::from_dump_kind(dump, "multiplayer_selection");
        db.cursor_pair = cursor::CursorBox::from_dump_kind(dump, "pair");
        db.cursor_not_allowed = cursor::CursorBox::from_dump_kind(dump, "not_allowed");
        db.cursor_copy = cursor::CursorBox::from_dump_kind(dump, "copy");
        db.cursor_snap = cursor::CursorBox::from_dump_kind(dump, "blueprint_snap_rectangle");
        db.area_borders = cursor::AreaBorders::from_dump(dump);
        db.indication_arrow = cursor::utility_layer(dump, "indication_arrow");
        db.indication_line = cursor::utility_layer(dump, "indication_line");
        db.entity_info_dark_background = cursor::utility_layer(dump, "entity_info_dark_background");
        db.filter_blacklist = cursor::utility_layer(dump, "filter_blacklist");
        db.alt_icons = AltIconsDb::from_dump(dump);
        db.buildability_collision = cursor::utility_layer(dump, "buildability_collision");
        db.deconstruction_mark = cursor::utility_layer(dump, "deconstruction_mark").map(|mut mark| {
            let scaled = dump
                .get("utility-sprites")
                .and_then(|s| s.get("default"))
                .and_then(|s| s.get("deconstruction_mark"))
                .and_then(|m| m.get("scale"))
                .is_some();
            if !scaled {
                mark.scale = DECONSTRUCTION_MARK_SCALE;
            }
            mark
        });
        db.capsule_range_colour = dump
            .get("utility-constants")
            .and_then(|u| u.get("default"))
            .and_then(|c| c.get("capsule_range_visualization_color"))
            .map_or(CAPSULE_RANGE_COLOUR, |c| graphics::colour(Some(c)));
        db.health_pips = HealthPips::from_dump(dump);
        db.health_thresholds = health_thresholds(dump);
        db.power = power::PowerDb::from_dump(dump);
        if let Some(guns) = types.get("gun").and_then(Value::as_object) {
            for (name, proto) in guns {
                if let Some(g) = GunLook::from_prototype(proto) {
                    db.guns.insert(name.clone(), g);
                }
                let factor = proto
                    .get("attack_parameters")
                    .and_then(|a| a.get("movement_slow_down_factor"))
                    .and_then(Value::as_f64);
                if let Some(factor) = factor {
                    db.gun_slow_down.insert(name.clone(), factor as f32);
                }
            }
        }
        db.fluid = fluid::FluidDb::from_dump(dump);
        db.fluid_arrow = cursor::utility_layer(dump, "fluid_indication_arrow");
        db.fluid_arrow_both = cursor::utility_layer(dump, "fluid_indication_arrow_both_ways");
        db.underground_pipe_line = cursor::utility_layer(dump, "underground_pipe_connection");
        let constants = dump.get("utility-constants").and_then(|u| u.get("default"));
        db.underground_belt_max_tint = tint_or(constants, "underground_belt_max_distance_tint");
        db.underground_pipe_max_tint = tint_or(constants, "underground_pipe_max_distance_tint");
        log::info!(
            "collision: {} blocking entity prototypes, {} blocking tiles",
            db.collision.blocking.len(),
            db.collision.blocking_tiles.len()
        );
        let default_light = dump
            .get("utility-sprites")
            .and_then(|s| s.get("default"))
            .and_then(|s| s.get("light_medium"))
            .and_then(graphics::single_layer);
        if let Some(effects) = types.get("tile-effect").and_then(Value::as_object) {
            for (name, proto) in effects {
                if let Some(e) = TileEffect::from_prototype(proto) {
                    db.tile_effects.insert(name.clone(), e);
                }
            }
        }
        if let Some(smokes) = types.get("trivial-smoke").and_then(Value::as_object) {
            for (name, proto) in smokes {
                if let Some(s) = SmokeLook::from_prototype(proto) {
                    db.smokes.insert(name.clone(), s);
                }
            }
        }
        if let Some(explosions) = types.get("explosion").and_then(Value::as_object) {
            for (name, proto) in explosions {
                if let Some(e) = ExplosionLook::from_prototype(proto) {
                    db.explosions.insert(name.clone(), e);
                }
            }
        }
        // Projectiles and ammo name the explosions they make, so they are read after them.
        let explosion_names: HashSet<&str> = db.explosions.keys().map(String::as_str).collect();
        if let Some(projectiles) = types.get("projectile").and_then(Value::as_object) {
            for (name, proto) in projectiles {
                if let Some(p) = ProjectileLook::from_prototype(proto, &explosion_names) {
                    db.projectiles.insert(name.clone(), p);
                }
            }
        }
        if let Some(ammo) = types.get("ammo").and_then(Value::as_object) {
            for (name, proto) in ammo {
                if let Some(a) = AmmoLook::from_prototype(proto, &explosion_names) {
                    db.ammo.insert(name.clone(), a);
                }
            }
        }
        if let Some(ps) = types.get("optimized-particle").and_then(Value::as_object) {
            for (name, proto) in ps {
                if let Some(p) = ParticleLook::from_prototype(proto) {
                    db.particles.insert(name.clone(), p);
                }
            }
        }
        if let Some(tiles) = types.get("tile").and_then(Value::as_object) {
            for (name, proto) in tiles {
                if let Some(t) = proto.get("particle_tints")
                    && let (Some(a), Some(b)) = (t.get("primary"), t.get("secondary"))
                {
                    db.tile_particle_tints.insert(name.clone(), [graphics::colour(Some(a)), graphics::colour(Some(b))]);
                }
                if let Some(t) = TileGraphics::from_prototype(proto) {
                    db.tiles.insert(name.clone(), t);
                }
            }
        }
        for protos in types.values().filter_map(Value::as_object) {
            for (name, proto) in protos {
                if let Some(i) = ItemGraphics::from_prototype(proto) {
                    db.items.insert(name.clone(), i);
                }
                if let Some(c) = CapsuleLook::from_prototype(proto) {
                    db.capsules.insert(name.clone(), c);
                }
            }
        }
        for (kind, protos) in types {
            let Some(protos) = protos.as_object() else { continue };
            for (name, proto) in protos {
                if kind == "underground-belt"
                    && let Some(l) = proto.get("underground_sprite").and_then(graphics::single_layer)
                {
                    db.underground_sprite.insert(name.clone(), l);
                }
                if let Some(l) = proto.get("placeable_position_visualization").and_then(graphics::single_layer) {
                    db.placeable_spot.insert(name.clone(), l);
                }
                if !is_entity(proto) {
                    continue;
                }
                let smoke = smoke::entity_smoke(proto);
                if !smoke.is_empty() {
                    db.entity_smoke.insert(name.clone(), smoke);
                }
                if let Some(m) = MovementParticles::from_prototype(proto) {
                    db.entity_movement.insert(name.clone(), Arc::new(m));
                }
                if let Some(p) = PoleWires::from_prototype(proto) {
                    db.poles.insert(name.clone(), p);
                }
                match EntityGraphics::from_prototype(proto) {
                    Some(mut g) => {
                        if kind == "lamp" {
                            g.lamp = LampGraphics::from_prototype(proto, default_light.as_ref());
                        }
                        g.working =
                            WorkingGraphics::from_prototype(proto, default_light.as_ref()).map(std::sync::Arc::new);
                        db.entities.insert(name.clone(), g);
                    }
                    None => db.missing.entry(kind.clone()).or_default().push(name.clone()),
                }
            }
        }
        db
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn from_dump_reads_the_buildability_collision_mark() {
        let dump = json!({"utility-sprites": {"default": {"buildability_collision": {
            "filename": "__core__/graphics/utility/buildability-collision.png", "width": 64, "height": 64,
            "scale": 0.5}}}});
        let db = GraphicsDb::from_dump(&dump);
        let mark = db.buildability_collision.expect("the mark is read");
        assert_eq!(mark.size_tiles(), [1.0, 1.0]);
        assert_eq!(mark.shift, [0.0, 0.0]);
        assert!(GraphicsDb::from_dump(&json!({})).buildability_collision.is_none());
    }

    #[test]
    fn from_dump_reads_the_alt_mode_sprites_and_the_icon_settings_of_the_entities() {
        let sprite = json!({"filename": "a.png", "width": 32, "height": 32, "scale": 0.5});
        let dump = json!({
            "utility-sprites": {"default": {
                "entity_info_dark_background": sprite,
                "filter_blacklist": sprite,
            }},
            "assembling-machine": {"crafter": {"icon_draw_specification": {"shift": [0, 0.5]}}},
        });
        let db = GraphicsDb::from_dump(&dump);
        assert!(db.entity_info_dark_background.is_some() && db.filter_blacklist.is_some());
        assert_eq!(db.alt_icons.get("crafter").shift, [0.0, 0.5]);
        let bare = GraphicsDb::from_dump(&json!({}));
        assert!(bare.entity_info_dark_background.is_none() && bare.filter_blacklist.is_none());
    }

    #[test]
    fn from_dump_reads_the_icons_of_the_qualities_that_draw_a_mark_and_the_upgrade_arrow() {
        let dump = json!({
            "quality": {
                "normal": {"color": [1.0, 1.0, 1.0], "draw_sprite_by_default": false, "icon": "n.png", "icon_size": 64},
                "rare": {"color": [1.0, 0.0, 0.0], "level": 3, "icon": "rare.png", "icon_size": 64},
                "hidden": {"color": [0.0, 0.0, 0.0], "draw_sprite_by_default": false, "icon": "h.png", "icon_size": 64}
            },
            "utility-sprites": {"default": {"upgrade_mark": {"filename": "u.png", "width": 32, "height": 32, "scale": 2.0}}}
        });
        let db = GraphicsDb::from_dump(&dump);
        assert_eq!(db.quality_marks.len(), 1, "only the quality that draws a mark");
        assert_eq!(db.quality_marks["rare"].len(), 1, "every layer of the icon is kept");
        assert_eq!(db.quality_marks["rare"][0].rect.file.as_ref(), "rare.png");
        assert_eq!(db.quality_marks["rare"][0].rect.w, 64);
        assert_eq!(db.upgrade_mark.as_ref().map(|m| m.scale), Some(2.0), "the arrow at its own scale");
        assert!(GraphicsDb::from_dump(&json!({})).quality_marks.is_empty());
    }

    #[test]
    fn from_dump_reads_the_deconstruction_mark_at_its_measured_size_without_a_scale() {
        let pic = json!({"filename": "__core__/graphics/utility/deconstruction-mark.png", "width": 64, "height": 64});
        let dump = json!({"utility-sprites": {"default": {"deconstruction_mark": pic}}});
        let mark = GraphicsDb::from_dump(&dump).deconstruction_mark.expect("the mark is read");
        assert_eq!(mark.size_tiles(), [0.8, 0.8]);
        let mut scaled = dump.clone();
        scaled["utility-sprites"]["default"]["deconstruction_mark"]["scale"] = json!(1.0);
        let mark = GraphicsDb::from_dump(&scaled).deconstruction_mark.expect("the mark is read");
        assert_eq!(mark.size_tiles(), [2.0, 2.0], "a scale in the dump is used");
        assert!(GraphicsDb::from_dump(&json!({})).deconstruction_mark.is_none());
    }

    #[test]
    fn from_dump_reads_the_underground_tints_with_their_defaults() {
        let dump = json!({"utility-constants": {"default": {
            "underground_belt_max_distance_tint": [1, 0, 0, 1],
            "underground_pipe_max_distance_tint": [0, 0, 255, 255],
        }}});
        let db = GraphicsDb::from_dump(&dump);
        assert_eq!(db.underground_belt_max_tint, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(db.underground_pipe_max_tint, [0.0, 0.0, 1.0, 1.0]);
        let bare = GraphicsDb::from_dump(&json!({}));
        assert_eq!(bare.underground_belt_max_tint, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(bare.underground_pipe_max_tint, [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn from_dump_reads_the_underground_and_placement_pictures() {
        let pic = |file: &str| json!({"filename": file, "width": 64, "height": 64, "scale": 0.5});
        let dump = json!({
            "underground-belt": {"underground-belt": {"underground_sprite": pic("__core__/a.png")}},
            "offshore-pump": {"offshore-pump": {"placeable_position_visualization": pic("__core__/b.png")}},
            "utility-sprites": {"default": {"fluid_indication_arrow": pic("__core__/c.png")}},
        });
        let db = GraphicsDb::from_dump(&dump);
        assert!(db.underground_sprite.contains_key("underground-belt"));
        assert!(db.placeable_spot.contains_key("offshore-pump"));
        assert!(db.fluid_arrow.is_some() && db.fluid_arrow_both.is_none());
    }

    #[test]
    fn from_dump_reads_the_inserter_indication_pictures() {
        let pic = |file: &str| json!({"filename": file, "width": 64, "height": 64, "scale": 0.5});
        let dump = json!({"utility-sprites": {"default": {
            "indication_arrow": pic("__core__/graphics/arrows/indication-arrow.png"),
            "indication_line": pic("__core__/graphics/arrows/indication-line.png")}}});
        let db = GraphicsDb::from_dump(&dump);
        let arrow = db.indication_arrow.expect("the arrow is read");
        assert_eq!(arrow.size_tiles(), [1.0, 1.0]);
        assert!(db.indication_line.is_some());
        let bare = GraphicsDb::from_dump(&json!({}));
        assert!(bare.indication_arrow.is_none() && bare.indication_line.is_none());
    }

    #[test]
    fn from_dump_reads_the_health_pips_only_when_all_four_are_there() {
        let pic = |file: &str| json!({"filename": file, "width": 7, "height": 7});
        let all = json!({"utility-sprites": {"default": {
            "health_bar_green_pip": pic("__core__/a.png"),
            "health_bar_yellow_pip": pic("__core__/a.png"),
            "health_bar_red_pip": pic("__core__/a.png"),
            "bar_gray_pip": pic("__core__/a.png")}}});
        let pips = HealthPips::from_dump(&all).expect("all four are read");
        assert_eq!(pips.grey.rect.w, 7);
        let mut missing = all.clone();
        missing["utility-sprites"]["default"].as_object_mut().unwrap().remove("bar_gray_pip");
        assert!(HealthPips::from_dump(&missing).is_none());
        assert!(GraphicsDb::from_dump(&json!({})).health_pips.is_none());
    }

    #[test]
    fn gun_slow_downs_are_read_from_the_attack_parameters() {
        let dump = json!({"gun": {
            "submachine-gun": {"attack_parameters": {"movement_slow_down_factor": 0.7}},
            "shotgun": {"attack_parameters": {"type": "projectile"}}
        }});
        let db = GraphicsDb::from_dump(&dump);
        assert_eq!(db.gun_slow_down.len(), 1, "a gun without a factor is not kept");
        assert!((db.gun_slow_down["submachine-gun"] - 0.7).abs() < 1e-6);
        assert!(GraphicsDb::from_dump(&json!({})).gun_slow_down.is_empty());
    }

    #[test]
    fn capsules_are_read_by_their_action_type() {
        let dump = json!({
            "capsule": {
                "grenade": {"capsule_action": {"type": "throw", "attack_parameters": {
                    "cooldown": 30, "range": 15}}},
                "cliff-explosives": {"capsule_action": {"type": "destroy-cliffs", "attack_parameters": {
                    "cooldown": 60, "range": 10}}},
                "raw-fish": {"capsule_action": {"type": "use-on-self", "attack_parameters": {
                    "cooldown": 30, "range": 0}}},
                "remote": {"capsule_action": {"type": "throw-remote"}},
            },
            "item": {"no-attack": {"capsule_action": {"type": "throw"}}},
        });
        let db = GraphicsDb::from_dump(&dump);
        assert_eq!(db.capsules["grenade"], CapsuleLook { on_self: false, range: 15.0, cooldown: 30.0 });
        assert_eq!(db.capsules["cliff-explosives"], CapsuleLook { on_self: false, range: 10.0, cooldown: 60.0 });
        assert_eq!(db.capsules["raw-fish"], CapsuleLook { on_self: true, range: 0.0, cooldown: 30.0 });
        assert!(!db.capsules.contains_key("remote"), "an action of another type is not kept");
        assert!(!db.capsules.contains_key("no-attack"), "an action without attack parameters is not kept");
        assert_eq!(db.capsules.len(), 3);
    }

    #[test]
    fn a_missing_range_or_cooldown_is_zero() {
        let proto = json!({"capsule_action": {"type": "throw", "attack_parameters": {}}});
        assert_eq!(
            CapsuleLook::from_prototype(&proto),
            Some(CapsuleLook { on_self: false, range: 0.0, cooldown: 0.0 })
        );
    }

    #[test]
    fn the_range_colour_is_the_utility_constant_or_the_documented_default() {
        let dump = json!({"utility-constants": {"default": {"capsule_range_visualization_color": [0.5, 0.25, 0, 1]}}});
        assert_eq!(GraphicsDb::from_dump(&dump).capsule_range_colour, [0.5, 0.25, 0.0, 1.0]);
        assert_eq!(GraphicsDb::from_dump(&json!({})).capsule_range_colour, [0.05, 0.1, 0.05, 0.15]);
    }

    #[test]
    fn health_thresholds_are_the_second_and_third_entries_or_the_defaults() {
        let dump = json!({"utility-constants": {"default": {"item_health_bar_colors": [
            {"threshold": 0, "color": [0.78, 0, 0]},
            {"threshold": 0.25, "color": [1, 0.85, 0]},
            {"threshold": 0.75, "color": [0, 0.78, 0]}]}}});
        assert_eq!(health_thresholds(&dump), [0.25, 0.75]);
        let bare = health_thresholds(&json!({}));
        assert!((bare[0] - 1.0 / 3.0).abs() < 1e-6 && (bare[1] - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(GraphicsDb::from_dump(&dump).health_thresholds, [0.25, 0.75]);
    }
}
