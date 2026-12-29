//! The marks round the hovered entity: the inserters that move items to or from it, the entities
//! its own inserter takes from or puts into, and the poles that power it.
//!
//! Pure: it reads the world and says what to draw; the drawing is in `graphics.rs` and `game.rs`.

use unleashed_assets::GraphicsDb;
use unleashed_assets::power::PowerDb;
use unleashed_protocol::{FIXED_ONE, Target, is_normal_quality};
use unleashed_world::{CHUNK_SIZE, Entity, EntityProto, PoleReach, World};

use crate::belts::dir4;
use crate::pick::{Picked, pick, turn_box};

/// What the highlights need from the prototypes (SH3 implements it for `GraphicsDb`).
pub trait Facts {
    /// An inserter's north-facing pickup and drop points (tiles from its position); None if not one.
    fn arm(&self, name: &str) -> Option<([f32; 2], [f32; 2])>;
    /// A pole's supply distance (tiles) in `quality` (None: normal), as `pole_supply` gives it; None if not a pole.
    fn supply(&self, world: &World, name: &str, quality: Option<&str>) -> Option<f64>;
    /// Whether the prototype runs on electricity.
    fn electric(&self, name: &str) -> bool;
}

impl Facts for GraphicsDb {
    fn arm(&self, name: &str) -> Option<([f32; 2], [f32; 2])> {
        let arm = self.entities.get(name)?.inserter.as_ref()?;
        Some((arm.pickup, arm.drop))
    }

    fn supply(&self, world: &World, name: &str, quality: Option<&str>) -> Option<f64> {
        pole_supply(world, &self.power, name, quality)
    }

    fn electric(&self, name: &str) -> bool {
        self.power.electric.contains(name)
    }
}

/// The reach of the copper wires of pole `name` in `quality` (None: normal), in tiles: the bridge's reach for that
/// quality when it sent one (`pq`), else the build data's. None for anything that isn't a pole in the build data.
pub fn pole_wire_reach(world: &World, power: &PowerDb, name: &str, quality: Option<&str>) -> Option<f64> {
    let base = power.wire_reach.get(name).copied()?;
    Some(quality_reach(world, name, quality).map_or(base, |r| r.wire))
}

/// The supply distance of pole `name` in `quality` (None: normal), in tiles from its centre: the bridge's distance
/// for that quality when it sent one (`pq`), else the build data's. None for anything that isn't a pole in the build
/// data.
pub fn pole_supply(world: &World, power: &PowerDb, name: &str, quality: Option<&str>) -> Option<f64> {
    let base = power.supply.get(name).copied()?;
    Some(quality_reach(world, name, quality).map_or(base, |r| r.supply))
}

/// The bridge's reaches of pole `name` in `quality`, when it sent them. Normal is never in the list. The pole's id is
/// read from `pole_ids`, so nothing is searched.
fn quality_reach<'a>(world: &'a World, name: &str, quality: Option<&str>) -> Option<&'a PoleReach> {
    let quality = quality.filter(|q| !is_normal_quality(q))?;
    let id = world.pole_ids.get(name)?;
    world.pole_quality.get(&(*id, quality.to_string()))
}

/// One thing to draw round the hovered entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    /// A box round a selection box `[x1, y1, x2, y2]`: white (false) or blue, for power (true).
    Box { sel: [f64; 4], power: bool },
    /// An inserter's arrows: from its pickup point to its drop point (tiles).
    Arrows { pickup: [f64; 2], drop: [f64; 2] },
}

/// An entity's identity for boxing it once: unit, x and y (1/256 tile).
type Key = (u64, i64, i64);

/// `v` turned a quarter clockwise `dir4` times (0 north .. 3 west), as `arm_spec` turns.
pub fn turn_quarter(v: [f64; 2], dir4: u8) -> [f64; 2] {
    match dir4 {
        0 => v,
        1 => [-v[1], v[0]],
        2 => [-v[0], -v[1]],
        _ => [v[1], -v[0]],
    }
}

/// The marks round `hovered`: boxes first (in the order found), then arrows.
///
/// White boxes come first: the hovered inserter's pickup and drop targets, then the inserters
/// whose points lie in the hovered entity's box. Then the blue boxes of the poles that power a
/// hovered electric entity. Each entity is boxed once.
pub fn secondary(world: &World, hovered: &Picked, facts: &impl Facts) -> Vec<Mark> {
    let Some((he, hp)) = find_hovered(world, &hovered.target) else { return Vec::new() };
    let hkey = (he.unit, he.x, he.y);
    let chunk = chunk_of(he.x, he.y);

    let mut white: Vec<(Key, [f64; 4])> = Vec::new();
    let mut blue: Vec<(Key, [f64; 4])> = Vec::new();
    let mut arrows: Vec<Mark> = Vec::new();
    let mut arrowed: Vec<Key> = Vec::new();

    // The hovered inserter: its own arrows, and the entities at its pickup and drop points.
    if let Some((pickup, drop)) = arm_at(facts, &hp.name, he) {
        arrows.push(Mark::Arrows { pickup, drop });
        arrowed.push(hkey);
        for p in [pickup, drop] {
            let Some(hit) = pick(world, p) else { continue };
            if hit.target == hovered.target || is_resource(world, &hit.target) {
                continue;
            }
            let key = (hit.target.unit, hit.target.x, hit.target.y);
            if !white.iter().any(|(k, _)| *k == key) {
                white.push((key, hit.sel));
            }
        }
    }

    // Inserters (not the hovered one) whose pickup or drop lies in the hovered entity's box.
    for (e, proto) in neighbours(world, chunk) {
        let key = (e.unit, e.x, e.y);
        if key == hkey {
            continue;
        }
        let Some((pickup, drop)) = arm_at(facts, &proto.name, e) else { continue };
        if !in_box(hovered.sel, pickup) && !in_box(hovered.sel, drop) {
            continue;
        }
        if !white.iter().any(|(k, _)| *k == key) {
            white.push((key, selection(e, proto)));
        }
        if !arrowed.contains(&key) {
            arrowed.push(key);
            arrows.push(Mark::Arrows { pickup, drop });
        }
    }

    // Poles whose supply square overlaps the hovered entity's box, if it uses electricity and
    // is not a pole itself.
    let hovered_is_pole = facts.supply(world, &hp.name, he.quality.as_deref()).is_some();
    if facts.electric(&hp.name) && !hovered_is_pole {
        for (e, proto) in neighbours(world, chunk) {
            let key = (e.unit, e.x, e.y);
            let Some(supply) = facts.supply(world, &proto.name, e.quality.as_deref()) else { continue };
            let [px, py] = position(e);
            if !overlaps([px - supply, py - supply, px + supply, py + supply], hovered.sel) {
                continue;
            }
            if white.iter().chain(blue.iter()).any(|(k, _)| *k == key) {
                continue;
            }
            blue.push((key, selection(e, proto)));
        }
    }

    let mut marks: Vec<Mark> = white.iter().map(|(_, sel)| Mark::Box { sel: *sel, power: false }).collect();
    marks.extend(blue.iter().map(|(_, sel)| Mark::Box { sel: *sel, power: true }));
    marks.extend(arrows);
    marks
}

/// The selection boxes of the entities a held inserter `name` at `pos` (tiles) facing `dir16` would take from and
/// put into: pickup first, then drop; none for open ground or a resource, one box for one entity at both; empty if
/// `name` is not an inserter.
pub fn held_inserter_targets(world: &World, facts: &impl Facts, name: &str, pos: [f64; 2], dir16: u8) -> Vec<[f64; 4]> {
    let Some((pickup, drop)) = facts.arm(name) else { return Vec::new() };
    let turn = dir4(dir16);
    let at = |[px, py]: [f32; 2]| {
        let t = turn_quarter([px as f64, py as f64], turn);
        [pos[0] + t[0], pos[1] + t[1]]
    };
    let mut keys: Vec<Key> = Vec::new();
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for p in [at(pickup), at(drop)] {
        let Some(hit) = pick(world, p) else { continue };
        if is_resource(world, &hit.target) {
            continue;
        }
        let key = (hit.target.unit, hit.target.x, hit.target.y);
        if !keys.contains(&key) {
            keys.push(key);
            boxes.push(hit.sel);
        }
    }
    boxes
}

/// The entity the hovered target names, with its prototype. The chunk holding its position is
/// searched: by unit when the unit isn't 0, else by prototype and position.
pub(crate) fn find_hovered<'a>(world: &'a World, t: &Target) -> Option<(&'a Entity, &'a EntityProto)> {
    let span = CHUNK_SIZE as i64 * FIXED_ONE as i64;
    let chunk = (t.x.div_euclid(span) as i32, t.y.div_euclid(span) as i32);
    let entities = &world.chunks.get(&chunk)?.entities;
    let e = entities
        .iter()
        .find(|e| if t.unit != 0 { e.unit == t.unit } else { e.proto == t.proto && e.x == t.x && e.y == t.y })?;
    Some((e, world.entity_protos.get(&e.proto)?))
}

/// The chunk holding fixed-point position (x, y).
fn chunk_of(x: i64, y: i64) -> (i32, i32) {
    let span = CHUNK_SIZE as i64 * FIXED_ONE as i64;
    (x.div_euclid(span) as i32, y.div_euclid(span) as i32)
}

/// The entities and prototypes in the chunk `chunk` and the eight round it.
fn neighbours(world: &World, chunk: (i32, i32)) -> Vec<(&Entity, &EntityProto)> {
    let mut out = Vec::new();
    for dx in -1..=1 {
        for dy in -1..=1 {
            let Some(c) = world.chunks.get(&(chunk.0 + dx, chunk.1 + dy)) else { continue };
            for e in &c.entities {
                if let Some(proto) = world.entity_protos.get(&e.proto) {
                    out.push((e, proto));
                }
            }
        }
    }
    out
}

/// Whether the entity under `t` is a resource (ore, and the like: never a highlight target).
fn is_resource(world: &World, t: &Target) -> bool {
    world.entity_protos.get(&t.proto).is_some_and(|p| p.kind == "resource")
}

/// An entity's position in tiles.
fn position(e: &Entity) -> [f64; 2] {
    [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE]
}

/// An entity's selection box in the world, as `pick` finds it.
pub(crate) fn selection(e: &Entity, proto: &EntityProto) -> [f64; 4] {
    selection_at(proto.selection, e.dir, position(e))
}

/// A north-facing selection box `selection` turned to `dir` and moved to `pos` (tiles): where an entity at `pos` facing
/// `dir` is selected.
pub(crate) fn selection_at(selection: [f32; 4], dir: u8, pos: [f64; 2]) -> [f64; 4] {
    let b = turn_box(selection.map(f64::from), dir);
    [b[0] + pos[0], b[1] + pos[1], b[2] + pos[0], b[3] + pos[1]]
}

/// The square of a quality mark (x1, y1, x2, y2 in tiles) on a building whose selection box is `sel`: its bottom left
/// corner is the box's bottom left corner, and its side is `0.5 * s` tiles, where `s` is the building's quality mark
/// scale (`BuildProto::quality_mark`).
pub(crate) fn quality_mark_square(sel: [f64; 4], s: f64) -> [f64; 4] {
    let side = 0.5 * s;
    [sel[0], sel[3] - side, sel[0] + side, sel[3]]
}

/// An inserter's pickup and drop points in the world, turned by its direction. None if the
/// prototype isn't an inserter.
fn arm_at(facts: &impl Facts, name: &str, e: &Entity) -> Option<([f64; 2], [f64; 2])> {
    let (pickup, drop) = facts.arm(name)?;
    let [x, y] = position(e);
    let turn = dir4(e.dir);
    let at = |[px, py]: [f32; 2]| {
        let t = turn_quarter([px as f64, py as f64], turn);
        [x + t[0], y + t[1]]
    };
    Some((at(pickup), at(drop)))
}

/// Whether point `p` lies in box `b`, edges included.
fn in_box(b: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

/// Whether boxes `a` and `b` overlap with area: touching edges don't count.
fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[cfg(test)]
mod tests {
    use unleashed_world::{Chunk, TILES_PER_CHUNK};

    use super::*;

    #[test]
    fn a_quality_mark_sits_on_the_bottom_left_corner_of_the_box_with_side_half_s() {
        // A 3x3 building (s 1), 2x2 (s 2/3), 1x1 (s 0.5) and a small pole (s 0.75): sides 0.5, 1/3, 0.25, 0.375.
        let three = [-1.5, -1.5, 1.5, 1.5];
        assert_eq!(quality_mark_square(three, 1.0), [-1.5, 1.0, -1.0, 1.5]);
        let two = [-1.0, -1.0, 1.0, 1.0];
        let s = quality_mark_square(two, 2.0 / 3.0);
        assert!((s[2] - s[0] - 1.0 / 3.0).abs() < 1e-9 && s[0] == -1.0 && s[3] == 1.0);
        assert_eq!(quality_mark_square([0.0, 0.0, 1.0, 1.0], 0.5), [0.0, 0.75, 0.25, 1.0]);
        assert_eq!(quality_mark_square([0.0, 0.0, 1.0, 1.0], 0.75), [0.0, 0.625, 0.375, 1.0]);
    }

    #[test]
    fn a_turned_selection_box_is_moved_to_the_position_and_turned() {
        // A 2x1 box (x -1..1, y -0.5..0.5) turned to east is 1 wide and 2 high, at (10, 20).
        let sel = [-1.0, -0.5, 1.0, 0.5];
        assert_eq!(selection_at(sel, 0, [10.0, 20.0]), [9.0, 19.5, 11.0, 20.5]);
        assert_eq!(selection_at(sel, 4, [10.0, 20.0]), [9.5, 19.0, 10.5, 21.0]);
        // A 2x1 turned to east: its square is the turned box's bottom left corner (s 0.5, as a 1-tile side gives).
        let turned = selection_at(sel, 4, [0.0, 0.0]);
        assert_eq!(quality_mark_square(turned, 0.5), [-0.5, 0.75, -0.25, 1.0]);
    }

    /// The test prototypes: a chest, an inserter (electric), a pole (supply 2.5) and ore.
    struct TestFacts;

    impl Facts for TestFacts {
        fn arm(&self, name: &str) -> Option<([f32; 2], [f32; 2])> {
            (name == "inserter").then_some(([0.0, -1.0], [0.0, 1.2]))
        }
        fn supply(&self, _world: &World, name: &str, _quality: Option<&str>) -> Option<f64> {
            (name == "small-electric-pole").then_some(2.5)
        }
        fn electric(&self, name: &str) -> bool {
            name == "inserter"
        }
    }

    /// A world with one chunk of grass and the test prototypes.
    fn world() -> World {
        let mut w = World::default();
        let protos = [
            (10, "wooden-chest", "container"),
            (20, "inserter", "inserter"),
            (30, "small-electric-pole", "electric-pole"),
            (40, "iron-ore", "resource"),
        ];
        for (id, name, kind) in protos {
            let selection = [-0.5, -0.5, 0.5, 0.5];
            w.entity_protos
                .insert(id, EntityProto { name: name.into(), kind: kind.into(), selection, map_colour: [0, 0, 0] });
        }
        w.chunks.insert((0, 0), Chunk { tiles: vec![1; TILES_PER_CHUNK], entities: vec![] });
        w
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

    /// Whether two points are the same to within rounding of the prototype data (f32).
    fn approx(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    /// Checks marks against expected ones, with arrows compared to within rounding.
    fn assert_marks(got: &[Mark], want: &[Mark]) {
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (g, w) in got.iter().zip(want) {
            match (g, w) {
                (Mark::Box { sel: a, power: pa }, Mark::Box { sel: b, power: pb }) => {
                    assert_eq!((a, pa), (b, pb), "{got:?}");
                }
                (Mark::Arrows { pickup: a1, drop: a2 }, Mark::Arrows { pickup: b1, drop: b2 }) => {
                    assert!(approx(*a1, *b1) && approx(*a2, *b2), "{got:?}");
                }
                _ => panic!("{g:?} is not {w:?}"),
            }
        }
    }

    /// The layout the tests share: chest A (unit 1), inserter I (unit 2, dir 0) taking from A and
    /// dropping into chest B (unit 3), pole P (unit 4) and ore (unit 5).
    fn layout(w: &mut World) {
        place(w, 10, 0.5, 0.5, 0, 1);
        place(w, 20, 0.5, 1.5, 0, 2);
        place(w, 10, 0.5, 2.5, 0, 3);
        place(w, 30, 2.5, 1.5, 0, 4);
        place(w, 40, 0.5, 5.5, 0, 5);
    }

    fn box_of(sel: [f64; 4], power: bool) -> Mark {
        Mark::Box { sel, power }
    }

    fn arrows_of_i() -> Mark {
        Mark::Arrows { pickup: [0.5, 0.5], drop: [0.5, 2.7] }
    }

    #[test]
    fn turn_quarter_turns_clockwise() {
        assert_eq!(turn_quarter([0.0, -1.0], 1), [1.0, 0.0]);
        assert_eq!(turn_quarter([0.0, -1.0], 2), [0.0, 1.0]);
        assert_eq!(turn_quarter([0.0, -1.0], 3), [-1.0, 0.0]);
        assert_eq!(turn_quarter([0.0, -1.0], 0), [0.0, -1.0]);
    }

    #[test]
    fn hovered_inserter_boxes_its_pickup_and_drop_and_its_power() {
        let mut w = world();
        layout(&mut w);
        let hovered = pick(&w, [0.5, 1.5]).unwrap();
        let got = secondary(&w, &hovered, &TestFacts);
        let want = [
            box_of([0.0, 0.0, 1.0, 1.0], false),
            box_of([0.0, 2.0, 1.0, 3.0], false),
            box_of([2.0, 1.0, 3.0, 2.0], true),
            arrows_of_i(),
        ];
        assert_marks(&got, &want);
    }

    #[test]
    fn hovered_chest_boxes_the_inserter_that_takes_from_it() {
        let mut w = world();
        layout(&mut w);
        let hovered = pick(&w, [0.5, 0.5]).unwrap();
        let got = secondary(&w, &hovered, &TestFacts);
        assert_marks(&got, &[box_of([0.0, 1.0, 1.0, 2.0], false), arrows_of_i()]);
    }

    /// The world the held-inserter tests share: chest 1 at (0.5, 0.5) and chest 3 at (0.5, 2.5).
    fn held_world() -> World {
        let mut w = world();
        place(&mut w, 10, 0.5, 0.5, 0, 1);
        place(&mut w, 10, 0.5, 2.5, 0, 3);
        w
    }

    #[test]
    fn held_inserter_boxes_its_pickup_and_drop() {
        let w = held_world();
        let got = held_inserter_targets(&w, &TestFacts, "inserter", [0.5, 1.5], 0);
        assert_eq!(got, vec![[0.0, 0.0, 1.0, 1.0], [0.0, 2.0, 1.0, 3.0]]);
    }

    #[test]
    fn held_inserter_turned_round_swaps_them() {
        let w = held_world();
        let got = held_inserter_targets(&w, &TestFacts, "inserter", [0.5, 1.5], 8);
        assert_eq!(got, vec![[0.0, 2.0, 1.0, 3.0], [0.0, 0.0, 1.0, 1.0]]);
    }

    #[test]
    fn held_inserter_over_open_ground_boxes_nothing() {
        let w = held_world();
        assert!(held_inserter_targets(&w, &TestFacts, "inserter", [5.5, 1.5], 0).is_empty());
    }

    #[test]
    fn held_inserter_does_not_box_ore() {
        let mut w = world();
        place(&mut w, 40, 0.5, 5.5, 0, 5);
        assert!(held_inserter_targets(&w, &TestFacts, "inserter", [0.5, 4.5], 0).is_empty());
    }

    #[test]
    fn a_held_non_inserter_boxes_nothing() {
        let w = held_world();
        assert!(held_inserter_targets(&w, &TestFacts, "wooden-chest", [0.5, 1.5], 0).is_empty());
    }

    #[test]
    fn hovered_pole_has_no_marks() {
        let mut w = world();
        layout(&mut w);
        let hovered = pick(&w, [2.5, 1.5]).unwrap();
        assert!(secondary(&w, &hovered, &TestFacts).is_empty());
    }

    #[test]
    fn a_pole_out_of_reach_boxes_nothing() {
        let mut w = world();
        place(&mut w, 10, 0.5, 0.5, 0, 1);
        place(&mut w, 20, 0.5, 1.5, 0, 2);
        place(&mut w, 10, 0.5, 2.5, 0, 3);
        place(&mut w, 30, 5.5, 1.5, 0, 4);
        let hovered = pick(&w, [0.5, 1.5]).unwrap();
        let got = secondary(&w, &hovered, &TestFacts);
        assert_marks(&got, &[box_of([0.0, 0.0, 1.0, 1.0], false), box_of([0.0, 2.0, 1.0, 3.0], false), arrows_of_i()]);
    }

    #[test]
    fn resources_are_not_boxed() {
        let mut w = world();
        place(&mut w, 10, 0.5, 0.5, 0, 1);
        place(&mut w, 20, 0.5, 1.5, 0, 2);
        place(&mut w, 40, 0.5, 2.5, 0, 5);
        place(&mut w, 30, 2.5, 1.5, 0, 4);
        let hovered = pick(&w, [0.5, 1.5]).unwrap();
        let got = secondary(&w, &hovered, &TestFacts);
        assert_marks(&got, &[box_of([0.0, 0.0, 1.0, 1.0], false), box_of([2.0, 1.0, 3.0, 2.0], true), arrows_of_i()]);
    }

    /// The build data of two poles: a medium one (wires 9, supply 3.5) and a small one (7.5, 2.5).
    fn power() -> PowerDb {
        let mut p = PowerDb::default();
        p.wire_reach.insert("medium-electric-pole".into(), 9.0);
        p.supply.insert("medium-electric-pole".into(), 3.5);
        p.wire_reach.insert("small-electric-pole".into(), 7.5);
        p.supply.insert("small-electric-pole".into(), 2.5);
        p
    }

    /// The test world with a medium pole (id 31) and its rare reaches, as `pq` sends them.
    fn rare_world() -> World {
        let mut w = world();
        let selection = [-0.5, -0.5, 0.5, 0.5];
        let medium = EntityProto {
            name: "medium-electric-pole".into(),
            kind: "electric-pole".into(),
            selection,
            map_colour: [0, 0, 0],
        };
        w.entity_protos.insert(31, medium);
        w.pole_quality.insert((31, "rare".into()), PoleReach { wire: 13.0, supply: 5.5 });
        w.pole_ids.insert("medium-electric-pole".into(), 31);
        w
    }

    #[test]
    fn a_rare_pole_reaches_as_the_bridge_says() {
        let (w, p) = (rare_world(), power());
        assert_eq!(pole_wire_reach(&w, &p, "medium-electric-pole", Some("rare")), Some(13.0));
        assert_eq!(pole_supply(&w, &p, "medium-electric-pole", Some("rare")), Some(5.5));
    }

    #[test]
    fn a_normal_pole_or_one_without_pq_reaches_as_the_build_data_says() {
        let (w, p) = (rare_world(), power());
        assert_eq!(pole_wire_reach(&w, &p, "medium-electric-pole", None), Some(9.0), "normal");
        assert_eq!(pole_supply(&w, &p, "medium-electric-pole", None), Some(3.5));
        assert_eq!(pole_supply(&w, &p, "medium-electric-pole", Some("normal")), Some(3.5), "normal by name");
        assert_eq!(pole_supply(&w, &p, "medium-electric-pole", Some("uncommon")), Some(3.5), "no pq for it");
        let mut without = rare_world();
        without.pole_quality.clear();
        assert_eq!(pole_wire_reach(&without, &p, "medium-electric-pole", Some("rare")), Some(9.0), "without pq");
        assert_eq!(pole_supply(&without, &p, "medium-electric-pole", Some("rare")), Some(3.5));
    }

    #[test]
    fn what_is_no_pole_has_no_reach() {
        let (w, p) = (rare_world(), power());
        assert_eq!(pole_wire_reach(&w, &p, "wooden-chest", Some("rare")), None);
        assert_eq!(pole_supply(&w, &p, "wooden-chest", None), None);
    }

    #[test]
    fn a_name_the_build_data_has_no_pole_for_has_no_reach_even_with_pq() {
        let (mut w, p) = (rare_world(), power());
        w.pole_quality.insert((32, "rare".into()), PoleReach { wire: 13.0, supply: 5.5 });
        w.pole_ids.insert("ghost-pole".into(), 32);
        assert_eq!(pole_wire_reach(&w, &p, "ghost-pole", Some("rare")), None, "not in the build data");
        assert_eq!(pole_supply(&w, &p, "ghost-pole", Some("rare")), None);
    }

    #[test]
    fn a_pole_reach_is_found_by_the_name_in_pole_ids() {
        let (mut w, p) = (rare_world(), power());
        w.pole_ids.clear();
        assert_eq!(pole_wire_reach(&w, &p, "medium-electric-pole", Some("rare")), Some(9.0), "no id, no pq reach");
        w.pole_ids.insert("medium-electric-pole".into(), 31);
        assert_eq!(pole_supply(&w, &p, "medium-electric-pole", Some("rare")), Some(5.5));
    }
}
