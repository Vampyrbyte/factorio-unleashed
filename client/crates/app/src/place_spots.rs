//! Where the hand's entity could go, over the view: the spots whose tile rules pass, in any of the
//! four directions. The game marks these with a green square (the entity's placement-spot picture)
//! while the entity is in the hand. Entities and the character are ignored, as the game ignores them.

use std::collections::HashSet;

use unleashed_assets::building::{BuildDb, BuildProto};
use unleashed_world::{CHUNK_SIZE, World};

use crate::placement::{placed_box, tile_ok};

/// The facings the spots are checked in: north, east, south and west, 16-way.
const FACINGS: [u8; 4] = [0, 4, 8, 12];

/// The spots (snapped positions, tiles) in the tiles `lo..=hi` where `proto` passes its tile rules
/// facing some direction (0, 4, 8, 12), each once, sorted.
///
/// A tile the world hasn't got counts as failing (`tile_ok` reads it as blocked), so a spot over a
/// chunk that isn't loaded yet is left out until it is.
pub fn spots(world: &World, db: &BuildDb, proto: &BuildProto, lo: [i64; 2], hi: [i64; 2]) -> Vec<[f64; 2]> {
    let mut kept = HashSet::new();
    let mut out = Vec::new();
    for y in lo[1]..=hi[1] {
        for x in lo[0]..=hi[0] {
            for dir in FACINGS {
                let pos = proto.snapped([x as f64 + 0.5, y as f64 + 0.5], dir);
                let key = ((pos[0] * 256.0).round() as i64, (pos[1] * 256.0).round() as i64);
                // A spot already accepted at this position needs no other facing.
                if kept.contains(&key) {
                    continue;
                }
                let ours = placed_box(proto.collision_box, dir, pos);
                if tile_ok(world, db, proto, pos, dir, &ours) {
                    kept.insert(key);
                    out.push(pos);
                }
            }
        }
    }
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    out
}

/// The facing a held offshore pump takes at `at`: `dir` if its tile rules pass there, else the first
/// of the other facings, going clockwise from `dir`, that pass. If none passes, `dir` is kept.
///
/// The game turns a held offshore pump to face the water when the hand's facing doesn't fit
/// (captured 2026-12-12). Only the tile rules are checked here; entities and the character are left
/// to the placement check, as in `spots`.
pub fn turn_to_fit(world: &World, db: &BuildDb, proto: &BuildProto, at: [f64; 2], dir: u8) -> u8 {
    for turn in [0, 4, 8, 12] {
        let d = (dir + turn) % 16;
        let pos = proto.snapped(at, d);
        let ours = placed_box(proto.collision_box, d, pos);
        if tile_ok(world, db, proto, pos, d, &ours) {
            return d;
        }
    }
    dir
}

/// The whole chunks that cover the view from `lo` to `hi` (tiles): `[x0, y0, x1, y1]` in tiles, with
/// `x1` and `y1` exclusive. The spots are worked out for this range, so the view's edges don't
/// change the cache's key as it pans; the renderer clips what is outside the view.
pub fn view_chunks(lo: [f64; 2], hi: [f64; 2]) -> [i64; 4] {
    let size = CHUNK_SIZE as i64;
    let sized = |v: f64, round: fn(f64) -> f64| round(v / size as f64) as i64 * size;
    [sized(lo[0], f64::floor), sized(lo[1], f64::floor), sized(hi[0], f64::ceil), sized(hi[1], f64::ceil)]
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use unleashed_assets::building::TileRule;
    use unleashed_world::{Chunk, Entity, TILES_PER_CHUNK, TileProto};

    use super::*;
    use crate::placement::tile_failures;

    /// The layers a set of names makes.
    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// A straight shore along x: ground on every tile with y >= 0 (chunk (0, 0)), water on every tile
    /// with y < 0 in the chunk (0, -1) only. The chunks beside them are missing, so the shore's ends
    /// (x = 0 and x = 31) have no water beside them to the west and east.
    fn shore() -> World {
        let mut w = World::default();
        w.tile_protos.insert(1, TileProto { name: "grass-1".into(), map_colour: [0, 0, 0] });
        w.tile_protos.insert(2, TileProto { name: "water".into(), map_colour: [0, 0, 0] });
        w.chunks.insert((0, 0), Chunk { tiles: vec![1u32; TILES_PER_CHUNK], entities: vec![] });
        w.chunks.insert((0, -1), Chunk { tiles: vec![2u32; TILES_PER_CHUNK], entities: vec![] });
        w
    }

    /// The build data of the offshore pump, as the dump has it: 1x1, a centre rule needing ground
    /// and colliding with water, and an area of 2x2 tiles in front needing water.
    fn db() -> BuildDb {
        let mut tile_layers = HashMap::new();
        tile_layers.insert("grass-1".to_string(), set(&["ground_tile"]));
        tile_layers.insert("water".to_string(), set(&["water_tile"]));
        let proto = BuildProto {
            kind: "offshore-pump".into(),
            size: [1, 1],
            grid: 1,
            rotation: 4,
            fast_replace: Some("offshore-pump".into()),
            collision_box: [[-0.6, -1.05], [0.6, 0.3]],
            layers: set(&["object", "train", "is_object", "is_lower_object"]),
            tiles_only: false,
            not_self: false,
            tile_rules: vec![
                TileRule {
                    area: [[-0.4, -0.4], [0.4, 0.4]],
                    required: set(&["ground_tile"]),
                    colliding: set(&["water_tile"]),
                },
                TileRule { area: [[-1.0, -2.0], [1.0, -1.0]], required: set(&["water_tile"]), colliding: set(&[]) },
            ],
            mirrors: false,
            chiral_half: false,
            two_directions: false,
            related_underground: None,
            max_distance: 0,
            quality_mark: 1.0,
            player_made: false,
            minable: false,
        };
        let mut entities = HashMap::new();
        entities.insert("offshore-pump".to_string(), proto);
        BuildDb { entities, tile_layers, ..BuildDb::default() }
    }

    /// An entity of prototype `proto` at `(x, y)` tiles facing `dir`, not a ghost.
    fn entity(proto: u32, x: f64, y: f64, dir: u8) -> Entity {
        Entity {
            unit: 1,
            proto,
            x: (x * 256.0).round() as i64,
            y: (y * 256.0).round() as i64,
            dir,
            copper: vec![],
            lamp: None,
            variation: None,
            tree_colour: None,
            belt_output: false,
            amount: None,
            ghost: None,
            fluid_joined: vec![],
            fluid_open: vec![],
            mirror: false,
            joined: 0,
            heat_joined: 0,
            cliff: None,
            marked: false,
            quality: None,
            upgrade: None,
            view: None,
        }
    }

    #[test]
    fn a_straight_shore_gives_a_spot_per_shore_tile_but_the_two_at_its_ends() {
        let w = shore();
        let db = db();
        let proto = &db.entities["offshore-pump"];
        // Row 0 is the shore. The rule's area reaches x - 1 and x + 1 in the water, so the ends (x 0
        // and x 31) fail and the 30 tiles between have a spot each, at the tile centre. Rows in the
        // water fail on their centre tile, and rows inland on the water in front of them.
        let expected: Vec<[f64; 2]> = (1..31).map(|x| [x as f64 + 0.5, 0.5]).collect();
        assert_eq!(spots(&w, &db, proto, [0, 0], [31, 0]), expected);
        assert_eq!(spots(&w, &db, proto, [0, -2], [31, 3]), expected);
    }

    #[test]
    fn a_missing_chunk_gives_no_spot_there() {
        let mut w = shore();
        w.chunks.remove(&(0, 0));
        let db = db();
        let proto = &db.entities["offshore-pump"];
        assert!(spots(&w, &db, proto, [0, 0], [5, 0]).is_empty());
    }

    #[test]
    fn an_entity_standing_on_a_spot_does_not_remove_it() {
        let mut w = shore();
        w.chunks.get_mut(&(0, 0)).unwrap().entities.push(entity(3, 2.5, 0.5, 0));
        let db = db();
        let proto = &db.entities["offshore-pump"];
        let found = spots(&w, &db, proto, [0, 0], [31, 0]);
        assert!(found.contains(&[2.5, 0.5]));
        assert_eq!(found.len(), 30);
    }

    #[test]
    fn tile_ok_agrees_with_tile_failures_on_every_tile_and_facing() {
        let w = shore();
        let db = db();
        let proto = &db.entities["offshore-pump"];
        for y in -3..3 {
            for x in -2..8 {
                for dir in FACINGS {
                    let pos = proto.snapped([x as f64 + 0.5, y as f64 + 0.5], dir);
                    let ours = placed_box(proto.collision_box, dir, pos);
                    let failing = !tile_failures(&w, &db, proto, pos, dir, &ours).is_empty();
                    assert_eq!(tile_ok(&w, &db, proto, pos, dir, &ours), !failing, "at {pos:?} facing {dir}");
                }
            }
        }
    }

    #[test]
    fn a_facing_that_fits_is_kept() {
        let w = shore();
        let db = db();
        let proto = &db.entities["offshore-pump"];
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, 0.5], 0), 0);
    }

    #[test]
    fn a_pump_turns_clockwise_to_the_first_facing_that_fits() {
        let w = shore();
        let db = db();
        let proto = &db.entities["offshore-pump"];
        // Water lies north of the shore, so east, south and west don't fit and north, tried last, does.
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, 0.5], 4), 0);
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, 0.5], 8), 0);
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, 0.5], 12), 0);
    }

    #[test]
    fn with_no_facing_that_fits_the_hands_stays() {
        let w = shore();
        let db = db();
        let proto = &db.entities["offshore-pump"];
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, 5.5], 4), 4);
        assert_eq!(turn_to_fit(&w, &db, proto, [5.5, -5.5], 8), 8);
    }

    #[test]
    fn the_view_rounds_out_to_whole_chunks() {
        assert_eq!(view_chunks([10.5, -0.5], [40.2, 0.0]), [0, -32, 64, 0]);
        assert_eq!(view_chunks([32.0, 32.0], [64.0, 64.0]), [32, 32, 64, 64]);
    }
}
