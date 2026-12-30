//! The ground the predicted character walks on: the blocking static entities and cliffs near it, the
//! tiles that block it, and the walking speed of the tile under a point.
//!
//! Gathered once a frame for `world::walk`. Movers (biters, cars) are not obstacles: the game
//! corrects the character when it walks into one.

use std::collections::HashMap;

use unleashed_assets::CollisionDb;
use unleashed_assets::collision::{BoxTiles, CliffBox};
use unleashed_protocol::FIXED_ONE;
use unleashed_world::walk::{Ground, Rect, TurnedBox};
use unleashed_world::{CHUNK_SIZE, Entity, World};

/// How far round the character obstacles are gathered (tiles).
pub const GROUND_RADIUS: f64 = 24.0;

/// What blocks the character near one point, gathered once a frame.
pub struct NearGround<'a> {
    world: &'a World,
    db: &'a CollisionDb,
    rects: Vec<Rect>,
    /// The cliffs whose turned boxes are near.
    cliffs: Vec<TurnedBox>,
}

/// The blocking entity prototypes' collision boxes by prototype id (from `db.blocking` by name).
/// Build it once per set of prototypes: `gather` runs every frame over thousands of entities.
pub fn blocking_ids(world: &World, db: &CollisionDb) -> HashMap<u32, BoxTiles> {
    world.entity_protos.iter().filter_map(|(id, p)| Some((*id, *db.blocking.get(&p.name)?))).collect()
}

/// A cliff's turned box in the world, from its prototype's boxes by piece (`boxes`). None when the entity
/// isn't a cliff, or its piece has no box.
pub fn turned_cliff(boxes: &HashMap<String, CliffBox>, e: &Entity) -> Option<TurnedBox> {
    let b = boxes.get(e.cliff?)?;
    let (ox, oy) = (e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE);
    Some(TurnedBox { centre: [ox + b.centre[0], oy + b.centre[1]], half: b.half, turn: b.turn })
}

impl<'a> NearGround<'a> {
    /// The blocking static entities and the cliffs whose turned collision box is within `GROUND_RADIUS` of
    /// `at`; `ids` from [`blocking_ids`].
    pub fn gather(world: &'a World, db: &'a CollisionDb, ids: &HashMap<u32, BoxTiles>, at: [f64; 2]) -> Self {
        let size = CHUNK_SIZE as f64;
        let square = Rect {
            min: [at[0] - GROUND_RADIUS, at[1] - GROUND_RADIUS],
            max: [at[0] + GROUND_RADIUS, at[1] + GROUND_RADIUS],
        };
        let lo = [(square.min[0] / size).floor() as i32, (square.min[1] / size).floor() as i32];
        let hi = [(square.max[0] / size).floor() as i32, (square.max[1] / size).floor() as i32];
        let mut rects = Vec::new();
        let mut cliffs = Vec::new();
        for cx in lo[0]..=hi[0] {
            for cy in lo[1]..=hi[1] {
                let Some(chunk) = world.chunks.get(&(cx, cy)) else { continue };
                for e in &chunk.entities {
                    // Cliffs aren't in `ids`: their box is their piece's, and ghosts are never cliffs.
                    let cliff = e
                        .cliff
                        .filter(|_| e.ghost.is_none())
                        .and_then(|_| world.entity_protos.get(&e.proto))
                        .and_then(|p| db.cliffs.get(&p.name))
                        .and_then(|boxes| turned_cliff(boxes, e));
                    if let Some(c) = cliff {
                        if c.bounds().overlaps(&square) {
                            cliffs.push(c);
                        }
                        continue;
                    }
                    let Some(b) = ids.get(&e.proto) else { continue };
                    let [[x1, y1], [x2, y2]] = CollisionDb::turned(*b, e.dir);
                    let (ox, oy) = (e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE);
                    let r = Rect { min: [x1 + ox, y1 + oy], max: [x2 + ox, y2 + oy] };
                    if r.overlaps(&square) {
                        rects.push(r);
                    }
                }
            }
        }
        Self { world, db, rects, cliffs }
    }
}

impl Ground for NearGround<'_> {
    fn blocked(&self, r: &Rect) -> bool {
        if self.rects.iter().any(|o| o.overlaps(r)) || self.cliffs.iter().any(|c| c.overlaps(r)) {
            return true;
        }
        // Every tile the box overlaps (touching only an edge doesn't count).
        let cols = r.min[0].floor() as i64..=r.max[0].ceil() as i64 - 1;
        let rows = r.min[1].floor() as i64..=r.max[1].ceil() as i64 - 1;
        for ty in rows {
            for tx in cols.clone() {
                let Some(id) = self.world.tile_at(tx as f64, ty as f64) else { continue };
                let blocks = self.world.tile_protos.get(&id).is_some_and(|t| self.db.blocking_tiles.contains(&t.name));
                if blocks {
                    return true;
                }
            }
        }
        false
    }

    fn slope(&self, r: &Rect) -> Option<f64> {
        self.cliffs.iter().find(|c| c.turn != 0.0 && c.overlaps(r)).map(|c| c.turn)
    }

    fn speed_modifier(&self, pos: [f64; 2]) -> f64 {
        self.world
            .tile_at(pos[0], pos[1])
            .and_then(|id| self.world.tile_protos.get(&id))
            .map_or(1.0, |t| self.db.tile_speed(&t.name))
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_1_SQRT_2;

    use unleashed_world::{Chunk, Entity, EntityProto, TILES_PER_CHUNK, TileProto};

    use super::*;

    /// A world with one chunk of grass (water at tile (5, 5), concrete at (20, 20)) and the
    /// prototypes the tests place.
    fn world() -> World {
        let mut w = World::default();
        for (id, name) in [(1, "grass-1"), (2, "water"), (3, "concrete")] {
            w.tile_protos.insert(id, TileProto { name: name.into(), map_colour: [0, 0, 0] });
        }
        let protos = [
            (10, "wooden-chest", "container", [-0.5, -0.5, 0.5, 0.5]),
            (11, "iron-ore", "resource", [-0.5, -0.5, 0.5, 0.5]),
            (12, "furnace", "furnace", [-1.0, -1.0, 1.0, 1.0]),
            (13, "transport-belt", "transport-belt", [-0.5, -0.5, 0.5, 0.5]),
            (14, "rock", "simple-entity", [-1.5, -1.0, 1.5, 1.0]),
            (15, "cliff", "cliff", [-2.0, -0.5, 2.0, 0.5]),
        ];
        for (id, name, kind, selection) in protos {
            let selection = selection.map(|v| v as f32);
            w.entity_protos
                .insert(id, EntityProto { name: name.into(), kind: kind.into(), selection, map_colour: [0, 0, 0] });
        }
        let mut tiles = vec![1u32; TILES_PER_CHUNK];
        tiles[(5 * CHUNK_SIZE + 5) as usize] = 2;
        tiles[(20 * CHUNK_SIZE + 20) as usize] = 3;
        w.chunks.insert((0, 0), Chunk { tiles, entities: vec![] });
        w
    }

    fn db() -> CollisionDb {
        let mut db = CollisionDb::default();
        db.blocking.insert("wooden-chest".into(), [[-0.35, -0.35], [0.35, 0.35]]);
        db.blocking.insert("furnace".into(), [[-0.9, -0.9], [0.9, 0.9]]);
        db.blocking.insert("rock".into(), [[-1.5, -1.0], [1.5, 1.0]]);
        let east_to_south = CliffBox { centre: [0.75, 1.25], half: [FRAC_1_SQRT_2, 1.7678], turn: 0.125 };
        db.cliffs.insert("cliff".into(), HashMap::from([("east_to_south".to_string(), east_to_south)]));
        db.blocking_tiles.insert("water".into());
        db.tile_speed.insert("concrete".into(), 1.4);
        db
    }

    fn place(w: &mut World, proto: u32, x: f64, y: f64, dir: u8, unit: u64) {
        let e = Entity {
            unit,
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
        };
        w.chunks.get_mut(&(0, 0)).unwrap().entities.push(e);
    }

    fn rect(min: [f64; 2], max: [f64; 2]) -> Rect {
        Rect { min, max }
    }

    #[test]
    fn a_chest_blocks_near_it_only() {
        let mut w = world();
        place(&mut w, 10, 2.5, 2.5, 0, 1);
        place(&mut w, 13, 8.5, 8.5, 0, 2);
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [2.5, 2.5]);
        assert!(g.blocked(&rect([2.0, 2.0], [2.3, 2.3])));
        assert!(!g.blocked(&rect([1.0, 1.0], [1.5, 1.5])));
        let belt_only = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [8.5, 8.5]);
        assert!(!belt_only.blocked(&rect([8.0, 8.0], [9.0, 9.0])));
    }

    #[test]
    fn water_tiles_block_but_only_their_own_tile() {
        let w = world();
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [2.5, 2.5]);
        assert!(g.blocked(&rect([5.2, 5.2], [5.4, 5.4])));
        assert!(!g.blocked(&rect([4.0, 4.0], [5.0, 5.0])));
    }

    #[test]
    fn a_rock_facing_east_gathers_its_turned_box() {
        let mut w = world();
        place(&mut w, 14, 10.0, 10.0, 4, 1);
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [2.5, 2.5]);
        assert_eq!(g.rects, vec![rect([9.0, 8.5], [11.0, 11.5])]);
    }

    #[test]
    fn a_cliff_blocks_by_its_turned_box_and_only_with_a_piece() {
        let mut w = world();
        place(&mut w, 15, 10.0, 10.0, 0, 1);
        let db = db();
        // No piece: the cliff has no box to block with.
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [10.0, 10.0]);
        assert!(!g.blocked(&rect([10.55, 11.05], [10.95, 11.45])));
        w.chunks.get_mut(&(0, 0)).unwrap().entities[0].cliff = Some("east_to_south");
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [10.0, 10.0]);
        assert!(g.blocked(&rect([10.55, 11.05], [10.95, 11.45])));
        assert!(!g.blocked(&rect([9.0, 9.5], [9.4, 9.9])));
    }

    #[test]
    fn a_chest_outside_the_radius_is_not_gathered() {
        let mut w = world();
        w.chunks.insert((1, 0), Chunk { tiles: vec![], entities: vec![] });
        let e = Entity {
            unit: 1,
            proto: 10,
            x: (40.5 * 256.0) as i64,
            y: (2.5 * 256.0) as i64,
            dir: 0,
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
        };
        w.chunks.get_mut(&(1, 0)).unwrap().entities.push(e);
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [2.5, 2.5]);
        assert!(g.rects.is_empty());
    }

    #[test]
    fn speed_modifier_follows_the_tile() {
        let mut w = world();
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [0.0, 0.0]);
        assert_eq!(g.speed_modifier([20.5, 20.5]), 1.4);
        assert_eq!(g.speed_modifier([1.5, 1.5]), 1.0);
        assert_eq!(g.speed_modifier([100.0, 100.0]), 1.0);
        w.tile_protos.clear();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [0.0, 0.0]);
        assert_eq!(g.speed_modifier([20.5, 20.5]), 1.0);
    }

    #[test]
    fn negative_chunks_and_tiles() {
        let mut w = world();
        // Chunk (-1, -1): grass, with water at tile (-1, -1).
        let mut tiles = vec![1u32; 32 * 32];
        tiles[31 * 32 + 31] = 2;
        w.chunks.insert((-1, -1), Chunk { tiles, entities: vec![] });
        // A chest at (-3.5, -3.5), kept in its own chunk.
        place(&mut w, 10, -3.5, -3.5, 0, 1);
        let chest = w.chunks.get_mut(&(0, 0)).unwrap().entities.pop().unwrap();
        w.chunks.get_mut(&(-1, -1)).unwrap().entities.push(chest);
        let db = db();
        let g = NearGround::gather(&w, &db, &blocking_ids(&w, &db), [-1.0, -1.0]);
        assert!(g.blocked(&Rect { min: [-3.6, -3.6], max: [-3.4, -3.4] }));
        assert!(g.blocked(&Rect { min: [-0.8, -0.8], max: [-0.6, -0.6] }));
        assert!(!g.blocked(&Rect { min: [-2.0, -2.0], max: [-1.0, -1.0] }));
    }
}
