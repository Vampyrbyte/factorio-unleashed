//! Where an entity's fluid boxes connect, from the prototype dump: each connection's tile, the way it
//! leads out, its flow, and its pipe pictures. Read from every prototype's boxes (`fluid_box`,
//! `fluid_boxes`, `input_fluid_box`, `output_fluid_box`), so mods work as vanilla does.

use std::collections::HashMap;

use serde_json::Value;

/// Which way fluid may flow through a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Input,
    Output,
    InputOutput,
}

/// One pipe connection of an entity, with the entity facing north.
#[derive(Clone, Debug)]
pub struct FluidConn {
    /// Its tile's offset from the entity's position, the entity facing north (tiles).
    pub pos: [f64; 2],
    /// Which way it leads out, the entity facing north (16-way: 0, 4, 8, 12).
    pub dir16: u8,
    pub flow: Flow,
    /// An underground connection (pipe-to-ground's far side): `max_underground` tiles at most.
    pub underground: bool,
    pub max_underground: u32,
    /// Its fluid box's `pipe_picture` and `pipe_covers` (north/east/south/west sprites), if any.
    pub picture: Option<Value>,
    pub covers: Option<Value>,
    /// The fluid box hides its connection info (`hide_connection_info`: pipes, tanks, pumps, valves):
    /// a build preview draws no cover for it (arrows: see `hide_arrow`).
    pub hide_info: bool,
    /// No flow arrow for this connection in a build preview: its own `hide_connection_info` or its fluid box's.
    pub hide_arrow: bool,
    /// The draw order of its picture, for a pipe leading north, east, south and west: the fluid box's
    /// `secondary_draw_orders` for that way, else its `secondary_draw_order`, else 1. Negative draws
    /// under the machine (assembling machines 2 and 3, to the north).
    pub draw_orders: [i32; 4],
}

impl FluidConn {
    /// The layers of this connection's picture (or its cover, when `cover`) for a pipe leading `dir16`
    /// (16-way, as [`placed`] gives it). Empty when there is none.
    pub fn layers(&self, cover: bool, dir16: u8) -> Vec<crate::graphics::Layer> {
        let picture = if cover { self.covers.as_ref() } else { self.picture.as_ref() };
        let Some(picture) = picture else { return Vec::new() };
        let mut out = Vec::new();
        let sel = crate::graphics::Selector { dir16, ..Default::default() };
        crate::graphics::resolve(picture, sel, &mut out);
        out
    }
}

/// The connections of one prototype's fluid boxes.
#[derive(Clone, Debug, Default)]
pub struct FluidBoxes {
    pub conns: Vec<FluidConn>,
    /// `fluid_boxes_off_when_no_fluid_recipe`: the boxes are shut off until a recipe needs fluid.
    pub off_without_recipe: bool,
}

/// Every prototype with at least one fluid box connection, by name.
#[derive(Clone, Debug, Default)]
pub struct FluidDb {
    pub by_name: HashMap<String, FluidBoxes>,
}

impl FluidDb {
    /// Reads every prototype in the dump. A dump that isn't an object gives the default.
    pub fn from_dump(dump: &Value) -> Self {
        let mut db = Self::default();
        let Some(types) = dump.as_object() else { return db };
        for protos in types.values().filter_map(Value::as_object) {
            for (name, proto) in protos {
                let mut boxes = FluidBoxes {
                    off_without_recipe: proto
                        .get("fluid_boxes_off_when_no_fluid_recipe")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    ..FluidBoxes::default()
                };
                for key in ["fluid_box", "fluid_boxes", "input_fluid_box", "output_fluid_box"] {
                    match proto.get(key) {
                        Some(Value::Array(list)) => list.iter().for_each(|b| read_box(b, &mut boxes.conns)),
                        Some(b @ Value::Object(_)) => read_box(b, &mut boxes.conns),
                        _ => {}
                    }
                }
                if !boxes.conns.is_empty() {
                    db.by_name.insert(name.clone(), boxes);
                }
            }
        }
        db
    }
}

/// Adds the connections of one fluid box to `out`. Linked connections are skipped (they join boxes
/// inside one entity), and a connection without a readable position is left out.
fn read_box(bx: &Value, out: &mut Vec<FluidConn>) {
    let picture = bx.get("pipe_picture").cloned();
    let covers = bx.get("pipe_covers").cloned();
    let hide_info = bx.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);
    let all_ways = bx.get("secondary_draw_order").and_then(Value::as_i64).unwrap_or(1) as i32;
    let ways = bx.get("secondary_draw_orders");
    let draw_orders = ["north", "east", "south", "west"]
        .map(|way| ways.and_then(|w| w.get(way)).and_then(Value::as_i64).map_or(all_ways, |o| o as i32));
    let Some(conns) = bx.get("pipe_connections").and_then(Value::as_array) else { return };
    for c in conns {
        let kind = c.get("connection_type").and_then(Value::as_str).unwrap_or("normal");
        if kind == "linked" {
            continue;
        }
        let pos = match (c.get("position"), c.get("positions").and_then(|p| p.get(0))) {
            (Some(p), _) | (None, Some(p)) => vec2(p),
            _ => None,
        };
        let Some(pos) = pos else { continue };
        let flow = match c.get("flow_direction").and_then(Value::as_str) {
            Some("input") => Flow::Input,
            Some("output") => Flow::Output,
            _ => Flow::InputOutput,
        };
        let own = c.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);
        out.push(FluidConn {
            pos,
            dir16: c.get("direction").and_then(Value::as_u64).unwrap_or(0) as u8,
            flow,
            underground: kind == "underground",
            max_underground: c.get("max_underground_distance").and_then(Value::as_u64).unwrap_or(0) as u32,
            picture: picture.clone(),
            covers: covers.clone(),
            hide_info,
            hide_arrow: hide_info || own,
            draw_orders,
        });
    }
}

/// A two-number array as a point (tiles).
fn vec2(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

/// The tile step a connection facing `dir16` leads to (16-way; the cardinal directions the game
/// uses for pipes). Other directions give no step.
fn step(dir16: u8) -> [f64; 2] {
    match dir16 {
        0 => [0.0, -1.0],
        4 => [1.0, 0.0],
        8 => [0.0, 1.0],
        12 => [-1.0, 0.0],
        _ => [0.0, 0.0],
    }
}

/// Connection `c` of an entity at `at` (tiles) facing `dir16` (0, 4, 8, 12), flipped first when
/// `mirror`: (its tile's centre, the neighbouring tile it leads to, its direction).
pub fn placed(c: &FluidConn, at: [f64; 2], dir16: u8, mirror: bool) -> ([f64; 2], [f64; 2], u8) {
    placed_at(c.pos, c.dir16, at, dir16, mirror)
}

/// As [`placed`], for any connection given by its offset `pos` and 16-way direction `dir` (a heat
/// connection, say), with the entity's position `at`, facing `dir16`, and whether it is `mirror`ed.
pub fn placed_at(pos: [f64; 2], dir: u8, at: [f64; 2], dir16: u8, mirror: bool) -> ([f64; 2], [f64; 2], u8) {
    let [mut x, mut y] = pos;
    let mut d = dir % 16;
    if mirror {
        x = -x;
        d = (16 - d) % 16;
    }
    // Each quarter turn clockwise: [x, y] -> [-y, x] (y points south).
    for _ in 0..dir16 / 4 {
        [x, y] = [-y, x];
    }
    let d = (d + dir16) % 16;
    let tile = [at[0] + x, at[1] + y];
    let s = step(d);
    let neighbour = [tile[0] + s[0], tile[1] + s[1]];
    (tile, neighbour, d)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Whether two points match to within a small error.
    fn near2(a: [f64; 2], b: [f64; 2]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    /// An assembler-like prototype: an input box to the north and an output box to the south.
    fn assembler() -> Value {
        json!({
            "assembling-machine-2": {
                "assembling-machine-2": {
                    "fluid_boxes_off_when_no_fluid_recipe": true,
                    "fluid_boxes": [
                        {"pipe_picture": {"north": {"filename": "a"}},
                         "pipe_covers": {"north": {"filename": "c"}},
                         "pipe_connections": [{"flow_direction": "input", "direction": 0, "position": [0, -1]}]},
                        {"pipe_picture": {"north": {"filename": "b"}},
                         "pipe_connections": [{"flow_direction": "output", "direction": 8, "position": [0, 1]}]}
                    ]
                }
            }
        })
    }

    #[test]
    fn placed_turns_the_connection_with_the_entity() {
        let am2 = FluidConn {
            pos: [0.0, -1.0],
            dir16: 0,
            flow: Flow::Input,
            underground: false,
            max_underground: 0,
            picture: None,
            covers: None,
            hide_info: false,
            hide_arrow: false,
            draw_orders: [1; 4],
        };
        let (tile, to, d) = placed(&am2, [10.5, 10.5], 4, false);
        assert!(near2(tile, [11.5, 10.5]) && near2(to, [12.5, 10.5]) && d == 4);
        let (tile, to, d) = placed(&am2, [10.5, 10.5], 8, false);
        assert!(near2(tile, [10.5, 11.5]) && near2(to, [10.5, 12.5]) && d == 8);
        // Mirrored and facing north: the connection moves to the west side and leads west.
        let east = FluidConn { pos: [1.0, 0.0], dir16: 4, ..am2 };
        let (tile, to, d) = placed(&east, [10.5, 10.5], 0, true);
        assert!(near2(tile, [9.5, 10.5]) && near2(to, [8.5, 10.5]) && d == 12);
    }

    #[test]
    fn a_mirrored_connection_is_mirrored_before_it_turns() {
        // A pumpjack-like connection at (1, -1) facing north. Mirrored and turned east, it sits on
        // (1, -1) and leads to (2, -1), as the game's own mirror does (the mirror comes first).
        let conn = FluidConn {
            pos: [1.0, -1.0],
            dir16: 0,
            flow: Flow::Output,
            underground: false,
            max_underground: 0,
            picture: None,
            covers: None,
            hide_info: false,
            hide_arrow: false,
            draw_orders: [1; 4],
        };
        let (tile, to, d) = placed(&conn, [0.0, 0.0], 4, true);
        assert!(near2(tile, [1.0, -1.0]) && near2(to, [2.0, -1.0]) && d == 4);
        // Unturned and mirrored: the connection moves to (-1, -1) and leads north to (-1, -2).
        let (tile, to, d) = placed(&conn, [0.0, 0.0], 0, true);
        assert!(near2(tile, [-1.0, -1.0]) && near2(to, [-1.0, -2.0]) && d == 0);
    }

    #[test]
    fn hide_connection_info_is_read_from_the_fluid_box() {
        let dump = json!({"pump": {"p": {"fluid_box": {
            "hide_connection_info": true,
            "pipe_connections": [{"flow_direction": "output", "direction": 8, "position": [0, 0]}]
        }}}, "machine": {"m": {"fluid_box": {
            "pipe_connections": [{"flow_direction": "input", "direction": 0, "position": [0, -1]}]
        }}}});
        let db = FluidDb::from_dump(&dump);
        assert!(db.by_name["p"].conns[0].hide_info);
        assert!(!db.by_name["m"].conns[0].hide_info);
        assert!(db.by_name["p"].conns[0].hide_arrow);
        assert!(!db.by_name["m"].conns[0].hide_arrow);
    }

    #[test]
    fn hide_arrow_is_read_per_connection() {
        let dump = json!({"pump": {"p": {"fluid_box": {
            "pipe_connections": [
                {"flow_direction": "output", "direction": 0, "position": [0, -0.5]},
                {"flow_direction": "input", "direction": 8, "position": [0, 0.5], "hide_connection_info": true}
            ]
        }}}});
        let db = FluidDb::from_dump(&dump);
        let conns = &db.by_name["p"].conns;
        assert!(!conns[0].hide_arrow);
        assert!(conns[1].hide_arrow);
        assert!(!conns[0].hide_info && !conns[1].hide_info);
    }

    #[test]
    fn from_dump_reads_the_fluid_boxes() {
        let db = FluidDb::from_dump(&assembler());
        let am2 = &db.by_name["assembling-machine-2"];
        assert_eq!(am2.conns.len(), 2);
        assert!(am2.off_without_recipe);
        assert_eq!(am2.conns[0].flow, Flow::Input);
        assert_eq!(am2.conns[0].dir16, 0);
        assert_eq!(am2.conns[1].flow, Flow::Output);
        assert_eq!(am2.conns[1].pos, [0.0, 1.0]);
        assert_eq!(am2.conns[1].dir16, 8);
        assert!(am2.conns[0].picture.is_some() && am2.conns[0].covers.is_some());
        assert!(am2.conns[1].covers.is_none());
    }

    #[test]
    fn from_dump_reads_pipe_to_ground_and_skips_bare_prototypes() {
        let dump = json!({
            "pipe-to-ground": {"pipe-to-ground": {"fluid_box": {"pipe_connections": [
                {"direction": 0, "position": [0, 0]},
                {"connection_type": "underground", "direction": 8, "position": [0, 0], "max_underground_distance": 10},
                {"connection_type": "linked", "direction": 4, "position": [0, 0]}
            ]}}},
            "wall": {"stone-wall": {"collision_box": [[-0.4, -0.4], [0.4, 0.4]]}}
        });
        let db = FluidDb::from_dump(&dump);
        let ptg = &db.by_name["pipe-to-ground"];
        assert_eq!(ptg.conns.len(), 2);
        assert!(!ptg.conns[0].underground && ptg.conns[0].flow == Flow::InputOutput);
        assert!(ptg.conns[1].underground && ptg.conns[1].max_underground == 10 && ptg.conns[1].dir16 == 8);
        assert!(!db.by_name.contains_key("stone-wall"));
        assert!(FluidDb::from_dump(&json!([1, 2])).by_name.is_empty());
    }

    #[test]
    fn draw_orders_come_from_the_fluid_box_per_way_then_all_ways_then_one() {
        let conn = |box_: Value| {
            let dump = json!({"assembling-machine-2": {"am": {"fluid_boxes": [box_]}}});
            FluidDb::from_dump(&dump).by_name["am"].conns[0].draw_orders
        };
        let pipes = json!([{"position": [0, 0], "direction": 0}]);
        // Per way: the north one is -1, the others fall back to the default of 1.
        let per_way = json!({"secondary_draw_orders": {"north": -1}, "pipe_connections": pipes.clone()});
        assert_eq!(conn(per_way), [-1, 1, 1, 1]);
        // All ways at once, with one way overridden.
        let all = json!({"secondary_draw_order": 2, "secondary_draw_orders": {"west": -1}, "pipe_connections": pipes.clone()});
        assert_eq!(conn(all), [2, 2, 2, -1]);
        // Neither: 1 for every way.
        let none = json!({"pipe_connections": pipes.clone()});
        assert_eq!(conn(none), [1; 4]);
        // Only all ways: the same for every way.
        let only_all = json!({"secondary_draw_order": -1, "pipe_connections": pipes.clone()});
        assert_eq!(conn(only_all), [-1; 4]);
    }

    #[test]
    fn a_position_list_is_read_from_its_first_entry() {
        let dump = json!({"pipe": {"p": {"fluid_box": {"pipe_connections": [{"positions": [[1, 2], [3, 4]]}]}}}});
        let db = FluidDb::from_dump(&dump);
        assert_eq!(db.by_name["p"].conns[0].pos, [1.0, 2.0]);
    }
}
