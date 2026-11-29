//! The client's copy of the game world, built from the bridge's messages.
//!
//! Phase 0: prototypes, chunk tiles and entities, the controlled character and movers, all as of
//! the latest message. No prediction (PLAN.md, "Presentation first").

use std::collections::{HashMap, HashSet};

use unleashed_protocol::{ChunkMsg, DayCycle, EntityRecord, EntsMsg, FIXED_ONE, ServerMsg, Sky, States};

pub const CHUNK_SIZE: i32 = 32;
pub const TILES_PER_CHUNK: usize = (CHUNK_SIZE * CHUNK_SIZE) as usize;

#[derive(Debug, Clone)]
pub struct EntityProto {
    pub name: String,
    pub kind: String,
    /// Selection box, north-facing, in tiles relative to the entity's position.
    pub selection: [f32; 4],
    pub map_colour: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct TileProto {
    pub name: String,
    pub map_colour: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub unit: u64,
    pub proto: u32,
    /// Position in 1/256 tiles.
    pub x: i64,
    pub y: i64,
    pub dir: u8,
    /// Unit numbers at the other end of its copper wires (`extra.w`), empty without any.
    pub copper: Vec<u64>,
}

impl From<&EntityRecord> for Entity {
    fn from(r: &EntityRecord) -> Self {
        // Entries that aren't unit numbers are skipped.
        let copper = r
            .extra
            .as_ref()
            .and_then(|e| e.get("w"))
            .and_then(|w| w.as_array())
            .map(|w| w.iter().filter_map(|u| u.as_u64()).collect())
            .unwrap_or_default();
        Self { unit: r.unit, proto: r.proto, x: r.x, y: r.y, dir: r.dir, copper }
    }
}

#[derive(Debug, Default)]
pub struct Chunk {
    /// Tile prototype ids, row by row. Empty until a snapshot arrives.
    pub tiles: Vec<u32>,
    pub entities: Vec<Entity>,
}

#[derive(Debug, Clone, Copy)]
pub struct Mover {
    pub proto: u32,
    pub x: i64,
    pub y: i64,
    pub orientation: Option<u32>,
}

#[derive(Default)]
pub struct World {
    pub surface: Option<String>,
    pub entity_protos: HashMap<u32, EntityProto>,
    pub tile_protos: HashMap<u32, TileProto>,
    pub prototypes_ready: bool,
    pub chunks: HashMap<(i32, i32), Chunk>,
    /// The controlled character: unit number and position in tiles.
    pub player: Option<(u64, [f64; 2])>,
    /// The controlled character's direction (16-way).
    pub player_dir: u8,
    pub movers: HashMap<u64, Mover>,
    pub tick: u64,
    /// Chunks whose tiles changed since the renderer last looked (see [`World::take_dirty_tiles`]).
    dirty_tiles: HashSet<(i32, i32)>,
    /// Set when chunks were dropped wholesale (new session or surface).
    pub cleared: bool,
    /// Movers seen in the last complete `mv` round, collected across its parts.
    mv_round: Vec<(u64, Mover)>,
    /// The latest time of day, once the bridge has sent one.
    pub sky: Option<Sky>,
    /// The surface's day/night cycle (defaults until a `planet` arrives).
    pub day: DayCycle,
    /// Entity states by unit number (`st`: 1 working, 0 not, other values for some types).
    pub states: HashMap<u64, i64>,
    /// Lit lamps showing a colour (0-1 RGB, as sent), by unit number.
    pub lamp_colours: HashMap<u64, [f32; 3]>,
    /// Lit lamps set to Always on.
    pub always_on: HashSet<u64>,
}

impl World {
    pub fn apply(&mut self, tick: Option<u64>, msg: &ServerMsg) {
        if let Some(t) = tick {
            self.tick = self.tick.max(t);
        }
        match msg {
            ServerMsg::Welcome(w) => {
                // A new session: everything about the world comes again.
                self.surface = Some(w.surface.clone());
                self.entity_protos.clear();
                self.tile_protos.clear();
                self.prototypes_ready = false;
                self.clear_world();
                self.player = Some((w.u, [w.x as f64 / FIXED_ONE, w.y as f64 / FIXED_ONE]));
            }
            ServerMsg::Surface(s) => {
                self.surface = Some(s.surface.clone());
                self.clear_world();
                if let Some((u, _)) = self.player {
                    self.player = Some((u, [s.x as f64 / FIXED_ONE, s.y as f64 / FIXED_ONE]));
                }
            }
            ServerMsg::Protos(p) => {
                for r in &p.l {
                    self.entity_protos.insert(
                        r.0,
                        EntityProto {
                            name: r.1.clone(),
                            kind: r.2.clone(),
                            selection: [r.3, r.4, r.5, r.6],
                            map_colour: [r.7, r.8, r.9],
                        },
                    );
                }
            }
            ServerMsg::TileProtos(p) => {
                for r in &p.l {
                    self.tile_protos.insert(r.0, TileProto { name: r.1.clone(), map_colour: [r.2, r.3, r.4] });
                }
                // Tiles that arrived before their prototype need redrawing.
                self.dirty_tiles.extend(self.chunks.keys().copied());
            }
            ServerMsg::Ready => self.prototypes_ready = true,
            ServerMsg::Chunk(c) => self.chunk(c),
            ServerMsg::Ents(e) => self.ents(e),
            ServerMsg::Me(m) => {
                self.player = Some((m.u, [m.x as f64 / FIXED_ONE, m.y as f64 / FIXED_ONE]));
                self.player_dir = m.d;
            }
            ServerMsg::Movers { part, parts, movers } => {
                if *part == 1 {
                    self.mv_round.clear();
                }
                self.mv_round.extend(
                    movers
                        .iter()
                        .map(|m| (m.unit, Mover { proto: m.proto, x: m.x, y: m.y, orientation: m.orientation })),
                );
                if part == parts {
                    self.movers = self.mv_round.drain(..).collect();
                }
            }
            ServerMsg::Sky(sky) => self.sky = Some(*sky),
            ServerMsg::Planet(day) => self.day = day.clone(),
            ServerMsg::States(st) => self.states(st),
            ServerMsg::Other(_) => {}
        }
    }

    fn clear_world(&mut self) {
        self.states.clear();
        self.lamp_colours.clear();
        self.always_on.clear();
        self.chunks.clear();
        self.movers.clear();
        self.mv_round.clear();
        self.dirty_tiles.clear();
        self.cleared = true;
    }

    fn chunk(&mut self, c: &ChunkMsg) {
        let key = (c.cx, c.cy);
        if c.same {
            return; // our copy is current
        }
        if c.none {
            self.chunks.remove(&key);
            self.dirty_tiles.insert(key);
            return;
        }
        match c.expand_tiles() {
            Some(tiles) => {
                let chunk = self.chunks.entry(key).or_default();
                chunk.tiles = tiles;
                chunk.entities.clear();
                self.dirty_tiles.insert(key);
            }
            None => log::warn!("chunk {key:?}: tile runs don't add up to {TILES_PER_CHUNK}"),
        }
    }

    fn ents(&mut self, e: &EntsMsg) {
        let chunk = self.chunks.entry((e.cx, e.cy)).or_default();
        if e.part <= 1 {
            chunk.entities.clear();
        }
        chunk.entities.extend(e.entities.iter().map(Entity::from));
    }

    /// A lamp's colour and Always on are forgotten with each state it gets, and come again with it
    /// when they still apply (PROTOCOL.md, `st`).
    fn states(&mut self, st: &States) {
        for &(unit, state) in &st.states {
            self.states.insert(unit, state);
            self.lamp_colours.remove(&unit);
            self.always_on.remove(&unit);
        }
        for &(unit, colour) in &st.lamp_colours {
            if colour < 0 {
                self.lamp_colours.remove(&unit);
            } else {
                let c = |shift: u32| ((colour >> shift) & 0xff) as f32 / 255.0;
                self.lamp_colours.insert(unit, [c(16), c(8), c(0)]);
            }
        }
        for &(unit, on) in &st.always_on {
            if on {
                self.always_on.insert(unit);
            } else {
                self.always_on.remove(&unit);
            }
        }
    }

    /// Chunks whose tiles changed since the last call.
    pub fn take_dirty_tiles(&mut self) -> Vec<(i32, i32)> {
        self.dirty_tiles.drain().collect()
    }

    pub fn tile_colour(&self, id: u32) -> [u8; 3] {
        self.tile_protos.get(&id).map_or([255, 0, 255], |t| t.map_colour)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn record(extra: Option<serde_json::Value>) -> EntityRecord {
        EntityRecord { unit: 1, proto: 2, x: 0, y: 0, dir: 0, extra }
    }

    #[test]
    fn copper_wires_come_from_extra_w() {
        let e = Entity::from(&record(Some(json!({"w": [5, 9]}))));
        assert_eq!(e.copper, vec![5, 9]);
    }

    #[test]
    fn no_extra_means_no_copper_wires() {
        assert!(Entity::from(&record(None)).copper.is_empty());
    }

    #[test]
    fn extra_without_w_means_no_copper_wires() {
        assert!(Entity::from(&record(Some(json!({"q": "rare"})))).copper.is_empty());
    }

    #[test]
    fn w_that_is_not_an_array_means_no_copper_wires() {
        assert!(Entity::from(&record(Some(json!({"w": "x"})))).copper.is_empty());
    }

    #[test]
    fn entries_that_are_not_unit_numbers_are_skipped() {
        let e = Entity::from(&record(Some(json!({"w": [5, "x", 7]}))));
        assert_eq!(e.copper, vec![5, 7]);
    }
}
