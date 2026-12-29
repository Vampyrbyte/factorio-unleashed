//! The entity under a point of the map: what a click or the cursor picks.
//!
//! The static entities are picked, and the cars (the only movers that are picked), where the scene draws them. Of those
//! under the point, a building beats a resource or a floor's ghost, then the smaller selection box wins, then the lower
//! unit number.

use unleashed_assets::CollisionDb;
use unleashed_protocol::{FIXED_ONE, Target};
use unleashed_world::{CHUNK_SIZE, Entity, World};

/// A car as the scene drew it: its unit, its drawn position in tiles and its drawn orientation (thousandths of a turn
/// clockwise from north). Its prototype and place in `World::movers` are looked up by the unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnCar {
    pub unit: u64,
    pub pos: [f64; 2],
    pub orientation: u32,
}

/// The entity a point picks, and where its selection box lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picked {
    pub target: Target,
    /// Its selection box in the world, `[x1, y1, x2, y2]` tiles.
    pub sel: [f64; 4],
}

/// The static entity under `p` (tiles), if any: the chunks' entities only, as `highlight` looks at them. See
/// [`pick_with_cars`] for the cars too.
pub fn pick(world: &World, p: [f64; 2]) -> Option<Picked> {
    pick_with_cars(world, p, &[])
}

/// The entity under `p` (tiles), if any: a static entity, or one of the `cars` as they are drawn (its box turned as it
/// stands, see [`car_box`]). A car is picked only while it is in `World::movers`, and its target has its place there.
///
/// Only the chunk holding `p` and its eight neighbours are looked at. Among the entities whose
/// selection box holds `p`, one that isn't a resource or a tile ghost beats one that is, then the smaller box wins,
/// then the lower unit number.
pub fn pick_with_cars(world: &World, p: [f64; 2], cars: &[DrawnCar]) -> Option<Picked> {
    let size = CHUNK_SIZE as f64;
    let (cx, cy) = ((p[0] / size).floor() as i32, (p[1] / size).floor() as i32);
    // Ranks a candidate by (lies on the ground, area, unit): the smallest key wins.
    let mut best: Option<((bool, f64, u64), Picked)> = None;
    for dx in -1..=1 {
        for dy in -1..=1 {
            let Some(chunk) = world.chunks.get(&(cx + dx, cy + dy)) else { continue };
            for e in &chunk.entities {
                let Some(proto) = world.entity_protos.get(&e.proto) else { continue };
                // A ghost is picked by the entity it stands for, and ranks as a building.
                let Some(sel) = static_sel(world, e) else { continue };
                let on_ground = e.ghost.is_none() && matches!(proto.kind.as_str(), "resource" | "tile-ghost");
                if p[0] < sel[0] || p[0] > sel[2] || p[1] < sel[1] || p[1] > sel[3] {
                    continue;
                }
                let area = (sel[2] - sel[0]) * (sel[3] - sel[1]);
                let key = (on_ground, area, e.unit);
                let picked = Picked { target: Target { unit: e.unit, proto: e.proto, x: e.x, y: e.y }, sel };
                let better = match &best {
                    None => true,
                    Some((k, _)) => rank(key, *k).is_lt(),
                };
                if better {
                    best = Some((key, picked));
                }
            }
        }
    }
    // A car is a building-like box: it ranks by its area, as the others do, and is never on the ground.
    for car in cars {
        let Some(mover) = world.movers.get(&car.unit) else { continue };
        let Some(proto) = world.entity_protos.get(&mover.proto).filter(|p| p.kind == "car") else { continue };
        let selection = proto.selection.map(f64::from);
        if !in_turned_box(selection, car.pos, car.orientation, p) {
            continue;
        }
        let sel = car_box(selection, car.pos, car.orientation);
        let area = (sel[2] - sel[0]) * (sel[3] - sel[1]);
        let key = (false, area, car.unit);
        let target = Target { unit: car.unit, proto: mover.proto, x: mover.x, y: mover.y };
        let better = match &best {
            None => true,
            Some((k, _)) => rank(key, *k).is_lt(),
        };
        if better {
            best = Some((key, Picked { target, sel }));
        }
    }
    best.map(|(_, p)| p)
}

/// A static entity's selection box in the world (`[x1, y1, x2, y2]` tiles). A ghost's is the box of the entity it
/// stands for. None when that prototype is unknown.
pub fn static_sel(world: &World, e: &Entity) -> Option<[f64; 4]> {
    let shape = match e.ghost {
        Some(stands_for) => world.entity_protos.get(&stands_for)?,
        None => world.entity_protos.get(&e.proto)?,
    };
    let b = turn_box(shape.selection.map(f64::from), e.dir);
    let (ox, oy) = (e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE);
    Some([b[0] + ox, b[1] + oy, b[2] + ox, b[3] + oy])
}

/// A car's selection box in the world (`[x1, y1, x2, y2]` tiles): its north-facing box turned to the nearest quarter of
/// its `orientation` (thousandths of a turn clockwise from north), at its position `o`.
pub fn car_box(selection: [f64; 4], o: [f64; 2], orientation: u32) -> [f64; 4] {
    let dir = ((((orientation + 125) / 250) % 4) * 4) as u8;
    let b = turn_box(selection, dir);
    [b[0] + o[0], b[1] + o[1], b[2] + o[0], b[3] + o[1]]
}

/// Whether `p` (tiles) is in a car's box `selection` (north-facing) at `o`, facing `orientation`: the point is turned
/// back by that orientation round `o`, and then tested against the box as it is drawn turned to any angle.
fn in_turned_box(selection: [f64; 4], o: [f64; 2], orientation: u32, p: [f64; 2]) -> bool {
    let a = f64::from(orientation) / 1000.0 * std::f64::consts::TAU;
    let (dx, dy) = (p[0] - o[0], p[1] - o[1]);
    let (x, y) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
    x >= selection[0] && x <= selection[2] && y >= selection[1] && y <= selection[3]
}

/// Orders two candidates' keys (on-the-ground flag, area, unit): the one to pick first is `Less`.
fn rank(a: (bool, f64, u64), b: (bool, f64, u64)) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))
}

/// A north-facing box `[x1, y1, x2, y2]` turned to 16-way `dir` (the nearest quarter, as
/// `CollisionDb::turned`).
pub fn turn_box(b: [f64; 4], dir: u8) -> [f64; 4] {
    let [[x1, y1], [x2, y2]] = CollisionDb::turned([[b[0], b[1]], [b[2], b[3]]], dir);
    [x1, y1, x2, y2]
}

#[cfg(test)]
mod tests {
    use unleashed_world::{Chunk, Entity, EntityProto, Mover, TILES_PER_CHUNK, TileProto};

    use super::*;

    /// A world with one chunk of grass, and the prototypes the tests place.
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
            (14, "entity-ghost", "entity-ghost", [0.0, 0.0, 0.0, 0.0]),
            (15, "car", "car", [-0.7, -1.0, 0.7, 1.0]),
            (16, "character", "character", [-0.7, -1.0, 0.7, 1.0]),
        ];
        for (id, name, kind, selection) in protos {
            let selection = selection.map(|v| v as f32);
            w.entity_protos
                .insert(id, EntityProto { name: name.into(), kind: kind.into(), selection, map_colour: [0, 0, 0] });
        }
        let mut tiles = vec![1u32; TILES_PER_CHUNK];
        tiles[(5 * CHUNK_SIZE + 5) as usize] = 2;
        w.chunks.insert((0, 0), Chunk { tiles, entities: vec![] });
        w
    }

    fn place(w: &mut World, proto: u32, x: f64, y: f64, unit: u64) {
        let e = Entity {
            unit,
            proto,
            x: (x * 256.0).round() as i64,
            y: (y * 256.0).round() as i64,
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
        w.chunks.get_mut(&(0, 0)).unwrap().entities.push(e);
    }

    #[test]
    fn turn_box_turns_to_the_nearest_quarter() {
        assert_eq!(turn_box([-1.0, -2.0, 0.0, 1.0], 4), [-1.0, -1.0, 2.0, 0.0]);
        assert_eq!(turn_box([-1.0, -2.0, 0.0, 1.0], 0), [-1.0, -2.0, 0.0, 1.0]);
    }

    #[test]
    fn picks_a_building_over_ore_under_it() {
        let mut w = world();
        place(&mut w, 11, 3.5, 3.5, 1);
        place(&mut w, 10, 3.5, 3.5, 2);
        let got = pick(&w, [3.6, 3.4]).unwrap();
        assert_eq!(got.target.unit, 2);
        assert_eq!(got.sel, [3.0, 3.0, 4.0, 4.0]);
    }

    #[test]
    fn picks_a_building_over_a_floors_ghost() {
        let mut w = world();
        w.entity_protos.get_mut(&13).unwrap().kind = "tile-ghost".into();
        w.entity_protos.get_mut(&13).unwrap().selection = [-0.4, -0.4, 0.4, 0.4];
        place(&mut w, 13, 3.5, 3.5, 1);
        assert_eq!(pick(&w, [3.5, 3.5]).unwrap().target.unit, 1, "alone it is picked");
        place(&mut w, 10, 3.5, 3.5, 2);
        assert_eq!(pick(&w, [3.5, 3.5]).unwrap().target.unit, 2, "its smaller box doesn't win");
    }

    #[test]
    fn picks_ore_alone() {
        let mut w = world();
        place(&mut w, 11, 6.5, 6.5, 1);
        let got = pick(&w, [6.5, 6.5]).unwrap();
        assert_eq!(got.target, Target { unit: 1, proto: 11, x: 1664, y: 1664 });
        assert_eq!(got.sel, [6.0, 6.0, 7.0, 7.0]);
    }

    #[test]
    fn picks_the_smaller_of_two_buildings() {
        let mut w = world();
        place(&mut w, 12, 12.0, 12.0, 1);
        place(&mut w, 10, 12.5, 12.5, 2);
        assert_eq!(pick(&w, [12.6, 12.6]).unwrap().target.unit, 2);
    }

    #[test]
    fn a_tie_goes_to_the_lower_unit() {
        let mut w = world();
        place(&mut w, 10, 3.5, 3.5, 9);
        place(&mut w, 13, 3.5, 3.5, 4);
        assert_eq!(pick(&w, [3.5, 3.5]).unwrap().target.unit, 4);
    }

    #[test]
    fn a_ghost_is_picked_by_the_entity_it_stands_for() {
        let mut w = world();
        place(&mut w, 14, 3.5, 3.5, 1);
        w.chunks.get_mut(&(0, 0)).unwrap().entities[0].ghost = Some(10);
        let got = pick(&w, [3.8, 3.2]).unwrap();
        assert_eq!(got.target.unit, 1);
        assert_eq!(got.target.proto, 14);
        assert_eq!(got.sel, [3.0, 3.0, 4.0, 4.0]);
        // The ghost's own prototype has an empty selection box, so it is found by the chest's box.
        assert!(pick(&w, [2.5, 2.5]).is_none());
    }

    #[test]
    fn a_ghost_of_ore_ranks_as_a_building() {
        let mut w = world();
        place(&mut w, 11, 3.5, 3.5, 1);
        place(&mut w, 14, 3.5, 3.5, 2);
        w.chunks.get_mut(&(0, 0)).unwrap().entities[1].ghost = Some(11);
        assert_eq!(pick(&w, [3.5, 3.5]).unwrap().target.unit, 2);
    }

    /// Puts a mover of prototype `proto` at (x, y) tiles in `World::movers`, facing `orientation` (None: north).
    fn place_mover(w: &mut World, proto: u32, x: f64, y: f64, unit: u64, orientation: Option<u32>) {
        let m = Mover { proto, x: (x * 256.0).round() as i64, y: (y * 256.0).round() as i64, orientation };
        w.movers.insert(unit, m);
    }

    /// A car drawn at (x, y) tiles facing `orientation` (thousandths of a turn).
    fn drawn(unit: u64, x: f64, y: f64, orientation: u32) -> DrawnCar {
        DrawnCar { unit, pos: [x, y], orientation }
    }

    #[test]
    fn a_car_is_picked_by_its_box_as_it_faces() {
        let mut w = world();
        place_mover(&mut w, 15, 10.0, 10.0, 1, None);
        let north = [drawn(1, 10.0, 10.0, 0)];
        assert_eq!(pick_with_cars(&w, [10.6, 10.9], &north).unwrap().target.unit, 1);
        assert!(pick_with_cars(&w, [10.9, 10.6], &north).is_none(), "narrow across the car when it faces north");
        // Facing east (a quarter turn clockwise), the box is wide across: the other way round.
        let east = [drawn(1, 10.0, 10.0, 250)];
        assert!(pick_with_cars(&w, [10.6, 10.9], &east).is_none());
        let got = pick_with_cars(&w, [10.9, 10.6], &east).unwrap();
        assert_eq!(got.target, Target { unit: 1, proto: 15, x: 2560, y: 2560 });
        for (a, b) in got.sel.iter().zip([9.0, 9.3, 11.0, 10.7]) {
            assert!((a - b).abs() < 0.001, "the box turned to the east: {:?}", got.sel);
        }
    }

    #[test]
    fn a_car_is_picked_where_it_is_drawn_and_its_target_has_its_place_in_movers() {
        let mut w = world();
        // The `mv` place is (10, 10); the scene draws the car at (12, 12).
        place_mover(&mut w, 15, 10.0, 10.0, 1, Some(0));
        let drawn_at = [drawn(1, 12.0, 12.0, 0)];
        let got = pick_with_cars(&w, [12.0, 12.0], &drawn_at).unwrap();
        assert_eq!(got.target, Target { unit: 1, proto: 15, x: 2560, y: 2560 }, "the target keeps the mv place");
        for (a, b) in got.sel.iter().zip([11.3, 11.0, 12.7, 13.0]) {
            assert!((a - b).abs() < 0.001, "the box follows the drawn place: {:?}", got.sel);
        }
        assert!(pick_with_cars(&w, [10.0, 10.0], &drawn_at).is_none(), "not where only the mv place is");
        assert!(pick(&w, [12.0, 12.0]).is_none(), "the chunks' pick never has a car");
    }

    #[test]
    fn a_car_not_in_movers_or_a_character_is_never_picked() {
        let mut w = world();
        place_mover(&mut w, 16, 10.0, 10.0, 1, None);
        assert!(pick_with_cars(&w, [10.0, 10.0], &[drawn(1, 10.0, 10.0, 0)]).is_none(), "a character is not picked");
        assert!(pick_with_cars(&w, [10.0, 10.0], &[drawn(9, 10.0, 10.0, 0)]).is_none(), "no mover of unit 9");
        place_mover(&mut w, 15, 10.0, 10.0, 2, None);
        place(&mut w, 10, 10.0, 10.0, 3);
        let cars = [drawn(2, 10.0, 10.0, 0)];
        assert_eq!(pick_with_cars(&w, [10.3, 10.3], &cars).unwrap().target.unit, 3, "the chest's box is smaller");
    }

    #[test]
    fn nothing_under_the_point_picks_nothing() {
        let mut w = world();
        place(&mut w, 10, 3.5, 3.5, 1);
        assert!(pick(&w, [20.0, 20.0]).is_none());
    }
}
