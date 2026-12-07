//! Where the hand's entity could go, over the view: the spots whose tile rules pass, in any of the
//! four directions. The game marks these with a green square (the entity's placement-spot picture)
//! while the entity is in the hand. Entities and the character are ignored, as the game ignores them.

use std::collections::HashSet;

use unleashed_assets::building::{BuildDb, BuildProto};
use unleashed_world::World;

use crate::placement::{placed_box, tile_failures};

/// The facings the spots are checked in: north, east, south and west, 16-way.
const FACINGS: [u8; 4] = [0, 4, 8, 12];

/// The spots (snapped positions, tiles) in the tiles `lo..=hi` where `proto` passes its tile rules
/// facing some direction (0, 4, 8, 12), each once, sorted.
///
/// A tile the world hasn't got counts as failing (`tile_failures` reads it as blocked), so a spot
/// over a chunk that isn't loaded yet is left out until it is.
pub fn spots(world: &World, db: &BuildDb, proto: &BuildProto, lo: [i64; 2], hi: [i64; 2]) -> Vec<[f64; 2]> {
    let mut kept = HashSet::new();
    let mut out = Vec::new();
    for y in lo[1]..=hi[1] {
        for x in lo[0]..=hi[0] {
            for dir in FACINGS {
                let pos = proto.snapped([x as f64 + 0.5, y as f64 + 0.5], dir);
                let key = ((pos[0] * 256.0).round() as i64, (pos[1] * 256.0).round() as i64);
                if kept.contains(&key) {
                    continue;
                }
                let ours = placed_box(proto.collision_box, dir, pos);
                if tile_failures(world, db, proto, pos, dir, &ours).is_empty() {
                    kept.insert(key);
                    out.push(pos);
                }
            }
        }
    }
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use unleashed_assets::building::TileRule;
    use unleashed_world::{Chunk, Entity, TILES_PER_CHUNK, TileProto};

    use super::*;

    /// The layers a set of names makes.
    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// A straight shore: water in chunk (0, -1) (so every tile with y < 0), ground in chunk (0, 0)
    /// (so every tile with y >= 0 in the chunk). Nothing else is in the world.
    fn shore() -> World {
        let mut w = World::default();
        w.tile_protos.insert(1, TileProto { name: "grass-1".into(), map_colour: [0, 0, 0] });
        w.tile_protos.insert(2, TileProto { name: "water".into(), map_colour: [0, 0, 0] });
        w.chunks.insert((0, 0), Chunk { tiles: vec![1u32; TILES_PER_CHUNK], entities: vec![] });
        w.chunks.insert((0, -1), Chunk { tiles: vec![2u32; TILES_PER_CHUNK], entities: vec![] });
        w
    }

    /// The build data: a 1x2 entity whose rules need ground under its centre and water in the tile
    /// in front (north of it), as a pump does.
    fn db() -> BuildDb {
        let mut tile_layers = HashMap::new();
        tile_layers.insert("grass-1".to_string(), set(&["ground_tile"]));
        tile_layers.insert("water".to_string(), set(&["water_tile"]));
        let proto = BuildProto {
            kind: "test".into(),
            size: [1, 2],
            grid: 1,
            rotation: 4,
            fast_replace: None,
            collision_box: [[-0.4, -0.9], [0.4, 0.9]],
            layers: set(&["object"]),
            tiles_only: false,
            not_self: false,
            tile_rules: vec![
                TileRule {
                    area: [[-0.4, -0.4], [0.4, 0.4]],
                    required: set(&["ground_tile"]),
                    colliding: set(&["water_tile"]),
                },
                TileRule { area: [[-0.5, -2.0], [0.5, -1.0]], required: set(&["water_tile"]), colliding: set(&[]) },
            ],
            flippable: false,
            related_underground: None,
            max_distance: 0,
        };
        let mut entities = HashMap::new();
        entities.insert("pump".to_string(), proto);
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
        }
    }

    #[test]
    fn the_spots_are_the_ground_tiles_of_the_shore_row_at_their_snapped_positions() {
        let w = shore();
        let db = db();
        let proto = &db.entities["pump"];
        // A 1x2 entity snaps to y = 1 for tile row 0, so its spot is (x + 0.5, 1).
        let expected: Vec<[f64; 2]> = (0..5).map(|x| [x as f64 + 0.5, 1.0]).collect();
        assert_eq!(spots(&w, &db, proto, [0, 0], [4, 0]), expected);
    }

    #[test]
    fn rows_further_inland_give_no_spots() {
        let w = shore();
        let db = db();
        let proto = &db.entities["pump"];
        assert!(spots(&w, &db, proto, [0, 1], [4, 3]).is_empty());
    }

    #[test]
    fn a_tile_with_no_chunk_gives_no_spot() {
        let mut w = shore();
        w.chunks.remove(&(0, 0));
        let db = db();
        let proto = &db.entities["pump"];
        assert!(spots(&w, &db, proto, [0, 0], [4, 0]).is_empty());
    }

    #[test]
    fn an_entity_standing_on_a_spot_does_not_remove_it() {
        let mut w = shore();
        w.chunks.get_mut(&(0, 0)).unwrap().entities.push(entity(3, 2.5, 1.0, 0));
        let db = db();
        let proto = &db.entities["pump"];
        let found = spots(&w, &db, proto, [0, 0], [4, 0]);
        assert!(found.contains(&[2.5, 1.0]));
        assert_eq!(found.len(), 5);
    }
}
