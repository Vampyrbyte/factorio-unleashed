//! The live game: the bridge connection, the world built from it, and keeping the bridge's
//! streaming area in step with the camera.

use anyhow::Result;
use glam::DVec2;
use unleashed_protocol::{Command, Connection, NetEvent, ServerMsg};
use unleashed_render::{BoxInstance, Renderer};
use unleashed_world::{CHUNK_SIZE, World};

/// Extra chunks streamed beyond the edge of the view, so panning doesn't reveal unloaded ones.
/// (Grows with pan speed later; PLAN.md, "Streaming ahead of the camera".)
const SUB_MARGIN_CHUNKS: u32 = 2;
/// The bridge's largest square, unless its welcome says otherwise.
const MAX_SUB_RADIUS: u32 = 50;
const FOCUS_MAX_RADIUS: f64 = 200.0;

pub struct Game {
    conn: Connection,
    pub world: World,
    connected: bool,
    max_radius: u32,
    last_sub: Option<((i32, i32), u32)>,
    last_focus: Option<(DVec2, f64)>,
    boxes: Vec<BoxInstance>,
}

impl Game {
    pub fn connect(bridge_port: u16, binary: bool) -> Result<Self> {
        let conn = Connection::start(bridge_port, binary)?;
        log::info!("listening on 127.0.0.1:{} for the bridge on port {bridge_port}", conn.local_port);
        Ok(Self {
            conn,
            world: World::default(),
            connected: false,
            max_radius: MAX_SUB_RADIUS,
            last_sub: None,
            last_focus: None,
            boxes: Vec::new(),
        })
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    /// Applies everything received, and returns the player's position when a new session starts
    /// (so the camera can jump there).
    pub fn update(&mut self, renderer: &mut Renderer) -> Option<DVec2> {
        let mut jump_to = None;
        for event in self.conn.poll() {
            match event {
                NetEvent::Message(env) => {
                    if let ServerMsg::Welcome(w) = &env.msg {
                        self.connected = true;
                        self.max_radius = w.sq.unwrap_or(MAX_SUB_RADIUS);
                        // The new session has no subscriptions: the next frame sends ours again.
                        self.last_sub = None;
                        self.last_focus = None;
                        log::info!("mods: {:?}", w.mods);
                    }
                    self.world.apply(env.tick, &env.msg);
                    if let ServerMsg::Welcome(_) | ServerMsg::Surface(_) = &env.msg {
                        jump_to = self.world.player.map(|(_, p)| DVec2::from(p));
                    }
                }
                NetEvent::Lost => self.connected = false,
            }
        }
        if std::mem::take(&mut self.world.cleared) {
            renderer.clear_chunks();
        }
        let mut rgba = vec![0u8; 32 * 32 * 4];
        for key in self.world.take_dirty_tiles() {
            match self.world.chunks.get(&key).filter(|c| !c.tiles.is_empty()) {
                Some(chunk) => {
                    for (i, id) in chunk.tiles.iter().enumerate() {
                        let [r, g, b] = self.world.tile_colour(*id);
                        rgba[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, 255]);
                    }
                    renderer.set_chunk_tiles(key, &rgba);
                }
                None => renderer.remove_chunk(key),
            }
        }
        jump_to
    }

    /// Keeps the bridge streaming what the camera can see. `half_extent` is half the view, in tiles.
    pub fn follow_camera(&mut self, centre: DVec2, half_extent: DVec2) {
        if !self.connected {
            return;
        }
        let chunk = ((centre.x / CHUNK_SIZE as f64).floor() as i32, (centre.y / CHUNK_SIZE as f64).floor() as i32);
        let reach = (half_extent.max_element() / CHUNK_SIZE as f64).ceil() as u32 + SUB_MARGIN_CHUNKS;
        let radius = reach.min(self.max_radius);
        if self.last_sub != Some((chunk, radius)) {
            self.conn.send(Command::Subscribe { centre: chunk, radius });
            self.last_sub = Some((chunk, radius));
        }
        let focus_r = half_extent.length().min(FOCUS_MAX_RADIUS);
        let moved = self.last_focus.is_none_or(|(c, r)| c.distance(centre) > 8.0 || (r - focus_r).abs() > 8.0);
        if moved {
            self.conn.send(Command::Focus { x: centre.x, y: centre.y, radius: focus_r });
            self.last_focus = Some((centre, focus_r));
        }
    }

    pub fn player_position(&self) -> Option<DVec2> {
        self.world.player.map(|(_, p)| DVec2::from(p))
    }

    /// Entity boxes for the chunks within `half_extent` (tiles) of `centre`.
    pub fn boxes(&mut self, centre: DVec2, half_extent: DVec2) -> &[BoxInstance] {
        self.boxes.clear();
        let w = &self.world;
        let lo = ((centre - half_extent) / CHUNK_SIZE as f64).floor() - 1.0;
        let hi = ((centre + half_extent) / CHUNK_SIZE as f64).floor() + 1.0;
        for cy in lo.y as i32..=hi.y as i32 {
            for cx in lo.x as i32..=hi.x as i32 {
                let Some(chunk) = w.chunks.get(&(cx, cy)) else { continue };
                for e in &chunk.entities {
                    if e.unit != 0 && w.movers.contains_key(&e.unit) {
                        continue; // drawn where the movers say it is now
                    }
                    if let Some(b) = entity_box(w, e.proto, e.x, e.y, e.dir) {
                        self.boxes.push(b);
                    }
                }
            }
        }
        for m in w.movers.values() {
            if let Some(b) = entity_box(w, m.proto, m.x, m.y, 0) {
                self.boxes.push(b);
            }
        }
        if let Some((_, [x, y])) = w.player {
            let (x, y) = ((x * 256.0) as i64, (y * 256.0) as i64);
            self.boxes.push(make_box(x, y, [-0.3, -0.6, 0.3, 0.2], [1.0, 0.45, 0.0, 1.0]));
        }
        &self.boxes
    }
}

fn entity_box(w: &World, proto: u32, x: i64, y: i64, dir: u8) -> Option<BoxInstance> {
    let p = w.entity_protos.get(&proto)?;
    let [mut x1, mut y1, mut x2, mut y2] = p.selection;
    if dir == 4 || dir == 12 {
        // East/west: the north-facing box turned a quarter.
        (x1, y1, x2, y2) = (-y2, x1, -y1, x2);
    }
    let [r, g, b] = p.map_colour.map(srgb_to_linear);
    Some(make_box(x, y, [x1, y1, x2, y2], [r, g, b, 0.85]))
}

fn make_box(x: i64, y: i64, sel: [f32; 4], colour: [f32; 4]) -> BoxInstance {
    let tile = [x.div_euclid(256) as i32, y.div_euclid(256) as i32];
    let frac = [x.rem_euclid(256) as f32 / 256.0, y.rem_euclid(256) as f32 / 256.0];
    BoxInstance {
        tile,
        min_offset: [frac[0] + sel[0], frac[1] + sel[1]],
        size: [(sel[2] - sel[0]).max(0.1), (sel[3] - sel[1]).max(0.1)],
        colour,
    }
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
