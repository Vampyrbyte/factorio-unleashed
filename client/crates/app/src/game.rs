//! The live game: the bridge connection, the world built from it, and keeping the bridge's
//! streaming area in step with the camera.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::Result;
use glam::DVec2;
use unleashed_assets::building::{BuildDb, BuildProto, PlannerKind, PreviewTints, ROLLING_STOCK};
use unleashed_assets::collision::BoxTiles;
use unleashed_assets::{
    BeltShape, CapsuleLook, GraphicsDb, InserterArm, ModuleLook, RenderLayer, SmokeSource, fluid, pose,
};
use unleashed_protocol::{
    BeltSimMsg, BlueprintStringPart, BookPart, Clip, ClipEntity, Command, Connection, EntityRecord, FIXED_ONE,
    FloorItem, Flying, GunSlot, Guns, HeldStack, ItemId, NetEvent, Role, ServerMsg, Shot, Tags, Target,
};
use unleashed_render::{
    BoxInstance, Lighting, Renderer, SPRITE_DISPLAY, SPRITE_GHOST, SPRITE_LIGHT, SPRITE_SHADOW, SpriteInstance,
    WaterTile,
};
use unleashed_world::motion::{Pose, Predicted, Sample, Tracks};
use unleashed_world::walk::Rect;
use unleashed_world::walk::{WalkPredictor, Walker};
use unleashed_world::{CHUNK_SIZE, Chunk, Entity, EntityProto, PlayerState, World};

use crate::alt_icons;
use crate::area::{self, AreaHand, Flips, Floor, Held, Thing, Tool};
use crate::belt_drag::{BeltDrag, Spot, Step, Under};
use crate::belt_sim::{BeltSim, LaneShape, Summary};
use crate::belts::dir4;
use crate::blueprint_window::{self, Part, PreviewThing};
use crate::chart::{Area, Asker, Charts};
use crate::control::{FastDrag, same_entity};
use crate::effects::{DrawnExplosion, DrawnProjectile, Effects, PROJECTILE_LAG};
use crate::floor_brush::{self, FloorVerdict};
use crate::graphics::{
    BodySort, BoxKind, Fluid, Graphics, Placed, SortKey, WallExtras, WireEnds, body_sort, display_placed,
    position_variation, splitter_tiles, stack_offsets,
};
use crate::ground::{NearGround, blocking_ids};
use crate::hand::{Hand, HandStack, Pipette, Slot, Slots, count};
use crate::health_bar;
use crate::highlight;
use crate::inserters::{ArmSpec, Event, HandLook, Hands};
use crate::joints::{E, Joints, N, S, W, heat_pipe_piece, pipe_piece, side_towards, sides_led_into, wall_piece};
use crate::lighting::{self, LitLamp};
use crate::machines::{MachineLook, gate_frame};
use crate::movers::{Aim, GunPose, MoverLook, aim_orientation, gun_pose, mover_look};
use crate::particles::{DrawnParticle, Particles, SpawnAt, foot_event, footprint_spawn, particle_seed, turned};
use crate::pick::{self, DrawnCar, Picked};
use crate::place_spots;
use crate::placement::{self, Builder, Nearby, Preview, Verdict};
use crate::smoke::{DrawnPuff, Emitter, Smoke};
use crate::underground_hand;
use crate::undo_order::UndoOrder;
use crate::wires;

/// Extra chunks streamed beyond the edge of the view, so panning doesn't reveal unloaded ones.
/// (Grows with pan speed later; PLAN.md, "Streaming ahead of the camera".)
const SUB_MARGIN_CHUNKS: u32 = 2;
/// The bridge's largest square, unless its welcome says otherwise.
const MAX_SUB_RADIUS: u32 = 50;
const FOCUS_MAX_RADIUS: f64 = 200.0;

/// Start-up: the window stays black until the first view has loaded.
enum Reveal {
    /// `since`: when the graphics and the bridge were both ready.
    Waiting {
        since: Option<std::time::Instant>,
        /// When the bridge's welcome was first seen.
        connected_at: Option<std::time::Instant>,
    },
    Shown,
}

impl Reveal {
    /// Whether the first view has been shown.
    fn shown(&self) -> bool {
        matches!(self, Reveal::Shown)
    }
}

/// The longest the first view is held back.
const REVEAL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// The longest the window stays black after the bridge connects, whatever else is ready.
const REVEAL_GIVE_UP: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether the first view can be shown: everything on screen has loaded, or the wait is over.
/// `waited`: time since the graphics and the bridge were both ready (None: not both ready yet).
fn reveal_now(
    has_chunks: bool,
    pending_sprites: usize,
    terrain_pending: usize,
    waited: Option<std::time::Duration>,
) -> bool {
    match waited {
        None => false,
        Some(w) => w >= REVEAL_WAIT || (has_chunks && pending_sprites == 0 && terrain_pending == 0),
    }
}

/// The placement spots kept between frames (`Game::spot_cache`): the entity's name, the view's chunk
/// bounds, the world's `tiles_rev` they were worked out at, and the spots.
type SpotCache = (String, [i64; 4], u64, Vec<[f64; 2]>);

/// The floor brush to draw this frame: what the hand's floor would do on each tile under the brush.
#[derive(Debug, Clone, PartialEq)]
pub struct FloorPreview {
    /// The item in the hand.
    pub item: ItemId,
    /// The tile it lays: the other one when turned.
    pub tile: String,
    pub turned: bool,
    /// The brush's size in tiles a side.
    pub n: u32,
    /// The brush's north-west tile.
    pub origin: [i64; 2],
    /// The builds are ghosts: nothing is out of reach.
    pub ghost: bool,
    /// Each tile under the brush with its verdict. A tile the client doesn't know (its chunk isn't loaded) is
    /// left out.
    pub tiles: Vec<([i64; 2], FloorVerdict)>,
}

/// Seconds after which the map view asks for the tags again.
const TAGS_AGAIN: f64 = 5.0;

/// Which map asks the bridge for charts: the map view, or the minimap (see `Game::ask_charts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asking {
    Map,
    Minimap,
}

pub struct Game {
    reveal: Reveal,
    conn: Connection,
    pub world: World,
    connected: bool,
    max_radius: u32,
    last_sub: Option<((i32, i32), u32)>,
    last_focus: Option<(DVec2, f64)>,
    boxes: Vec<BoxInstance>,
    /// Entity sprites; `None` without a Factorio install (boxes only).
    graphics: Option<Graphics>,
    sorted: Vec<(SortKey, SpriteInstance)>,
    /// Belt-like things near the view, for belt pieces (rebuilt each frame).
    belts: crate::belts::Belts,
    /// The same, with the ghosts' belts too: a ghost belt takes its piece from these (rebuilt each frame).
    ghost_belts: crate::belts::Belts,
    /// The pipes and walls near the view, with the ghosts' too, for their pieces (rebuilt each frame).
    joints: Joints,
    sprites: Vec<SpriteInstance>,
    /// Chunks whose terrain needs building (new tiles, or pictures still loading).
    terrain_dirty: HashSet<(i32, i32)>,
    /// Whether the terrain was built with the current graphics database.
    terrain_db: bool,
    terrain_scratch: Vec<SpriteInstance>,
    water_scratch: Vec<WaterTile>,
    effect_scratch: Vec<SpriteInstance>,
    /// Whether turning on the water shader was tried for the current graphics database.
    water_tried: bool,
    /// Animation time: an estimate of the game tick, advanced at 60 per second between frames and
    /// eased towards the ticks received.
    clock: Option<(f64, std::time::Instant)>,
    /// Age of the oldest message applied this frame, for latency stats (datagram arrival until
    /// the frame showing it is drawn).
    pub oldest_applied: Option<std::time::Instant>,
    /// `--daytime`: draw this time of day instead of the bridge's.
    pub daytime: Option<f32>,
    /// Machines' animation clocks (see `machines`).
    machines: crate::machines::MachineClocks,
    /// Splitters' structure animations, which run while items move through them.
    splitter_clocks: crate::machines::RunClocks,
    /// Gates' openness, which moves while they open or close.
    gate_clocks: crate::machines::GateClocks,
    /// Belt lanes and their items, simulated from the bridge's `bs` messages.
    pub belt_sim: BeltSim,
    /// Inserter hands, replayed from the bridge's `ie` events.
    pub hands: Hands,
    /// The geometry of each inserter drawn so far, by unit, for its hand's events (which side a swing
    /// passes: `Hands::apply`).
    arm_specs: HashMap<u64, ArmSpec>,
    /// `--hand-trace`'s log of drawn hands and applied events (see `hand_trace`).
    pub hand_trace: Option<crate::hand_trace::HandTrace>,
    /// The tick of the last `hands:` debug line.
    hand_log_tick: u64,
    /// The belt simulation's items in view, rebuilt each frame (see `scene`).
    item_scratch: Vec<crate::belt_sim::DrawnItem>,
    /// Machine smoke, simulated from the machines' emitters (see `smoke`).
    smoke: Smoke,
    /// The smoke emitters of this frame's machines, on or idle (rebuilt each frame).
    emitters: Vec<Emitter>,
    /// The puffs to draw this frame (rebuilt each frame).
    puff_scratch: Vec<DrawnPuff>,
    /// Movement particles (car dust, footsteps, footprints; see `particles`).
    particles: Particles,
    /// The particles to draw this frame (rebuilt each frame).
    particle_scratch: Vec<DrawnParticle>,
    /// The last tick movers made particles for.
    particle_tick: Option<u64>,
    /// Each character's running frame (1-based) the last time it was looked at, by unit.
    foot_frames: HashMap<u64, u32>,
    /// This frame's movers for particles (unit, prototype, pose, facing, and the running frame shown when they
    /// run: negative when the row plays backwards; None when not running), reused each frame.
    particle_entries: Vec<(u64, u32, Pose, f64, Option<f64>)>,
    /// The characters whose running frame was looked at this frame, reused each frame.
    foot_seen: HashSet<u64>,
    /// Each mover's last position and the direction it last moved in, by unit.
    last_pos: HashMap<u64, ([f64; 2], Option<[f64; 2]>)>,
    /// The movers' tracks, from the bridge's complete `mv` rounds (see `world::motion`).
    tracks: Tracks,
    /// The controlled character's track, from its `me` samples.
    predicted: Predicted,
    /// Draw movers `mover_period` ticks behind the clock and the player predicted to it (true), or both
    /// exactly where the bridge last put them (false: offscreen captures, which compare against the
    /// game's own frame of that tick).
    pub glide_movers: bool,
    /// The controlled character predicted from the client's own input (see `world::walk`).
    walk: WalkPredictor,
    /// The client plays (sends input and predicts): false for `--spectate` and offscreen.
    pub playing: bool,
    /// Alt mode, switched by the show-info key (see `keybinds::AltKey`). Off at the start. What it shows is drawn by
    /// the quality marks.
    pub alt_mode: bool,
    /// How many times Alt mode has been turned on: the `g` the bridge answers with (see [`Game::set_alt_mode`]).
    alt_turnings: u32,
    /// Paces the log line that counts the buildings with Alt-mode icons (see `alt_icons::CountLog`).
    alt_log: alt_icons::CountLog,
    /// The entity the cursor is on, boxed in the scene (set by the app each frame).
    pub hovered: Option<Picked>,
    /// The game's charts the map shows, by chunk (see `chart`).
    pub charts: Charts,
    /// The surface's map tags, as the bridge last sent them (whatever surface). `tags_heard` is when, in seconds on
    /// `chart_clock`.
    pub tags: Option<Tags>,
    tags_heard: Option<f64>,
    /// Says which chunks' charts to ask for while the map view shows them.
    asker: Asker,
    /// Says which chunks' charts to ask for while the minimap shows them.
    minimap_asker: Asker,
    /// Which of the two askers asks now (None: neither), see `ask_charts`.
    asking: Option<Asking>,
    /// The clock the asker's times are counted from.
    chart_clock: std::time::Instant,
    /// What the hand holds to build with (the quickbar, pipette, rotate and flip; see `hand`).
    pub hand: Hand,
    /// The area tools in the hand: a drag, the copy held to paste, and the copy the bridge answered with (see `area`).
    pub area: AreaHand,
    /// The blueprint window's contents (`bpw`) as they came, until its window opens or the request is dropped.
    pub blueprint_info: Option<Box<unleashed_protocol::BlueprintInfo>>,
    /// The blueprint window's save, copy and new-contents answers (`bp_ok`), in the order they came.
    pub blueprint_oks: Vec<unleashed_protocol::BlueprintOk>,
    /// The planner window's contents (`plw`) as they came: the answer to the last `pl_open` or `pl_set`.
    pub planner_info: Option<Box<unleashed_protocol::PlannerInfo>>,
    /// The book window's contents (`bkw`), joined from their parts, as they came: the answer to the last book command.
    pub book_info: Option<Box<unleashed_protocol::BookPart>>,
    /// The parts of a book window's answer still arriving (see `BookGather`).
    pub book_gather: BookGather,
    /// The parts of a `bp_get` answer still arriving (see `StringGather`).
    string_gather: StringGather,
    /// The string answer to `bp_get`, joined from its parts, until `take_string` takes it.
    string_info: Option<StringInfo>,
    /// Set when the blueprint window must go without a command: the character died or a new session began.
    pub blueprint_gone: bool,
    /// A click of the character window waiting for the bridge's `slots` (see `hand::Pending`).
    pub hand_pending: Option<crate::hand::Pending>,
    /// The main slot a page went out of into a book (`BookPut` from a slot): the hand holds what it holds at the next
    /// `slots` (see `hand::hold_slot`).
    pub book_put_from: Option<u32>,
    /// Set by `send` for a `BlueprintPut` that went out, and taken by the book window's frame, which asks for its book
    /// again (see `App::book_frame`).
    pub put_sent: std::cell::Cell<bool>,
    /// The number of `slots` messages that came so far: a click's slot change is seen by the next one.
    pub slots_seen: u64,
    /// The `gui` messages applied since the caller last took them, with when they came (see `take_screen_events`).
    screen_events: Vec<(std::time::Instant, unleashed_protocol::GuiState)>,
    /// The hand's item and its inventory count when `hand_ran_out` last looked.
    hand_seen: Option<(ItemId, u32)>,
    /// The number of the last fast transfer drag (see `fast_command`).
    fast_drag: u32,
    /// The item the last fast drag put in (None for a drag that took items, or none yet).
    fast_item: Option<ItemId>,
    /// The item the hand holds and how many of it are left, as the bridge counted them after a fast
    /// transfer (None: not known). Only a fast drag's number is known: see `fast_command`.
    hand_left: Option<(ItemId, u32)>,
    /// The hand emptied because the window's slots used up its last items: taken once by
    /// `take_hand_given_away`, which stops building.
    hand_given_away: bool,
    /// The current fast drag's stack has all gone in: the drag does nothing more.
    fast_spent: bool,
    /// The entity whose settings were copied (see `copy_settings`), for a paste to take them from.
    copied: Option<Target>,
    /// The cars and rolling stock as the last `scene` drew them, for picking the cars where they are seen (see
    /// `pick::pick_with_cars`) and for the boxes of a drag (see `drag_boxes`).
    drawn_cars: Vec<DrawnCar>,
    /// The underground belt entrance last built from the hand: (entity name, tile, dir 0..3). A held
    /// underground pairs only with it (the game ignores entrances already on the map). Cleared when an
    /// exit is built.
    pub last_entrance: Option<(String, [i64; 2], u8)>,
    /// The actions the bridge remembers for undo and redo, newest last (see `undo_order`).
    undo_order: UndoOrder,
    /// The preview to draw this frame (set by main.rs, drawn by `scene`).
    pub preview: Option<Preview>,
    /// Where the held copy's middle would go to draw it (set by main.rs, drawn by `scene`): the cursor's place while a
    /// copy is held and the cursor is in the world, else None.
    pub copy_at: Option<[f64; 2]>,
    /// The floor brush to draw this frame (set by main.rs, drawn by `scene`), with a floor item in the hand.
    pub floor: Option<FloorPreview>,
    /// The floor brush's size in tiles a side (kept in 1..=MAX_BRUSH) and whether the hand's floor is turned.
    floor_size: u32,
    floor_turned: bool,
    /// The blocking prototypes' collision boxes by id, and the (prototype count, database loaded) they
    /// were built for.
    blocking: HashMap<u32, BoxTiles>,
    blocking_for: usize,
    /// The player's pose this frame: the time it was asked for and the answer (the camera and the
    /// scene both ask; it is worked out once). Cleared when messages are applied.
    pose_cache: Option<(f64, Option<Pose>)>,
    /// The last answer to a pole question (`pwr`): the item and spot it is for (1/256 tiles) and the
    /// units the pole there would wire to (see `ask_pole_wires`).
    pole_probe: Option<(ItemId, [i64; 2], Vec<u64>)>,
    /// The last question: the item, the spot (1/256 tiles) and the frame it was asked on.
    pole_asked: Option<(ItemId, [i64; 2], u64)>,
    /// The frames the scene has been drawn for (counts for `pole_asked`).
    frame: u64,
    /// The placement spots of the hand's entity in view (see `place_spots`): the entity's name, the
    /// view's chunk-rounded tile bounds (`place_spots::view_chunks`), the world's `tiles_rev` they were
    /// worked out at, and the spots. Worked out again only when one of those changes.
    spot_cache: Option<SpotCache>,
    /// The last tick to apply messages of (offscreen `--sync`): messages of later ticks are skipped. None: no limit.
    pub stop_at: Option<u64>,
    /// A message of a later tick than `stop_at` has been skipped, so the world is at `stop_at`.
    stopped: bool,
    /// The gun slot last asked for with `gun` (see `next_weapon`), until the bridge's next `guns`.
    gun_ask: GunAsk,
    /// The player's last shot's aim (see `record_shot`); None until one, and after a new session.
    aim: Option<Aim>,
    /// The explosions, projectiles and shell casings playing (see `effects`).
    effects: Effects,
    /// Shots not yet handed to the scene, with the tick they came at (see `update`).
    pending_shots: Vec<(Shot, f64)>,
    /// Flying messages not yet handed to the scene, with their tick.
    pending_flying: Vec<(Flying, u64)>,
    /// The explosions and projectiles to draw this frame (rebuilt each frame).
    explosion_scratch: Vec<DrawnExplosion>,
    projectile_scratch: Vec<DrawnProjectile>,
}

/// Frames between two asks about the same pole spot (the answer changes when poles are built).
const POLE_ASK_FRAMES: u64 = 60;

impl Game {
    /// Connects to the bridge on `bridge_port`. `rs`: this client has a Respawn button (see `Connection::start`).
    pub fn connect(bridge_port: u16, binary: bool, rs: bool, graphics: Option<Graphics>) -> Result<Self> {
        let conn = Connection::start(bridge_port, binary, rs)?;
        log::info!("listening on 127.0.0.1:{} for the bridge on port {bridge_port}", conn.local_port);
        Ok(Self {
            reveal: Reveal::Waiting { since: None, connected_at: None },
            conn,
            world: World::default(),
            connected: false,
            max_radius: MAX_SUB_RADIUS,
            last_sub: None,
            last_focus: None,
            boxes: Vec::new(),
            graphics,
            sorted: Vec::new(),
            belts: Default::default(),
            ghost_belts: Default::default(),
            joints: Joints::default(),
            sprites: Vec::new(),
            terrain_dirty: HashSet::new(),
            terrain_db: false,
            terrain_scratch: Vec::new(),
            water_scratch: Vec::new(),
            effect_scratch: Vec::new(),
            water_tried: false,
            clock: None,
            oldest_applied: None,
            daytime: None,
            machines: Default::default(),
            splitter_clocks: Default::default(),
            gate_clocks: Default::default(),
            belt_sim: Default::default(),
            hands: Default::default(),
            arm_specs: HashMap::new(),
            hand_trace: None,
            hand_log_tick: 0,
            item_scratch: Vec::new(),
            smoke: Default::default(),
            emitters: Vec::new(),
            puff_scratch: Vec::new(),
            particles: Default::default(),
            particle_scratch: Vec::new(),
            particle_tick: None,
            foot_frames: HashMap::new(),
            particle_entries: Vec::new(),
            foot_seen: HashSet::new(),
            last_pos: HashMap::new(),
            tracks: Tracks::default(),
            predicted: Predicted::default(),
            glide_movers: true,
            walk: Default::default(),
            playing: true,
            alt_mode: false,
            alt_turnings: 0,
            alt_log: alt_icons::CountLog::default(),
            hovered: None,
            charts: Charts::new(),
            tags: None,
            tags_heard: None,
            asker: Asker::default(),
            minimap_asker: Asker::default(),
            asking: None,
            chart_clock: std::time::Instant::now(),
            hand: Hand::default(),
            area: AreaHand::default(),
            blueprint_info: None,
            blueprint_oks: Vec::new(),
            planner_info: None,
            book_info: None,
            book_gather: BookGather::default(),
            string_gather: StringGather::default(),
            string_info: None,
            blueprint_gone: false,
            book_put_from: None,
            put_sent: std::cell::Cell::new(false),
            slots_seen: 0,
            hand_pending: None,
            screen_events: Vec::new(),
            hand_seen: None,
            fast_drag: 0,
            fast_item: None,
            hand_left: None,
            hand_given_away: false,
            fast_spent: false,
            copied: None,
            drawn_cars: Vec::new(),
            last_entrance: None,
            undo_order: UndoOrder::default(),
            preview: None,
            copy_at: None,
            floor: None,
            floor_size: 2,
            floor_turned: false,
            blocking: HashMap::new(),
            blocking_for: 0,
            pose_cache: None,
            pole_probe: None,
            pole_asked: None,
            frame: 0,
            spot_cache: None,
            stop_at: None,
            stopped: false,
            gun_ask: GunAsk::default(),
            aim: None,
            effects: Effects::default(),
            pending_shots: Vec::new(),
            pending_flying: Vec::new(),
            explosion_scratch: Vec::new(),
            projectile_scratch: Vec::new(),
        })
    }

    /// Whether a message of a later tick than `stop_at` has been skipped.
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// The game time to animate by, in ticks with a fraction: runs at 60 per second between
    /// frames, eased towards the latest tick received (snapping when far off).
    pub fn animation_ticks(&mut self, now: std::time::Instant) -> f64 {
        let received = self.world.tick as f64;
        let est = match self.clock {
            Some((est, at)) => {
                let est = est + (now - at).as_secs_f64() * 60.0;
                let error = received - est;
                if error.abs() > 30.0 { received } else { est + error * 0.05 }
            }
            None => received,
        };
        self.clock = Some((est, now));
        est
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    /// Whether the first view has been shown (the `first view shown` point, see `Reveal`).
    pub fn first_view_shown(&self) -> bool {
        self.reveal.shown()
    }

    /// Whether the world is drawn yet. Until it is, `main.rs` shows black (see `Reveal`).
    pub fn revealed(&mut self, now: std::time::Instant) -> bool {
        let Reveal::Waiting { since, connected_at } = self.reveal else { return true };
        // Before the bridge's welcome there's nothing to hold back: the window shows as it is.
        if !self.connected() {
            return true;
        }
        let connected_at = connected_at.unwrap_or(now);
        let since = match since {
            None if self.connected() && self.graphics_ready() && self.world.tick > 0 => Some(now),
            s => s,
        };
        self.reveal = Reveal::Waiting { since, connected_at: Some(connected_at) };
        let pending = self.pending_sprites();
        // The graphics may never load (a broken install): after REVEAL_GIVE_UP the world shows anyway.
        let waited = if now - connected_at >= REVEAL_GIVE_UP { Some(REVEAL_WAIT) } else { since.map(|s| now - s) };
        if reveal_now(!self.world.chunks.is_empty(), pending, self.terrain_pending(), waited) {
            self.reveal = Reveal::Shown;
            let ms = waited.map_or(0.0, |w| w.as_secs_f64() * 1000.0);
            log::info!("first view shown after {ms:.0} ms ({pending} sprites still loading)");
            return true;
        }
        false
    }

    /// Applies everything received, and returns the player's position when a new session starts
    /// (so the camera can jump there).
    pub fn update(&mut self, renderer: &mut Renderer) -> Option<DVec2> {
        self.pose_cache = None;
        let mut jump_to = None;
        for event in self.conn.poll() {
            match event {
                NetEvent::Message(env) => {
                    // Past the tick asked for (`--sync`): skipped, and so is every later message. Messages of
                    // ticks up to `stop_at` still apply when they arrive late.
                    if past_stop(self.stop_at, self.stopped, env.tick) {
                        self.stopped = true;
                        continue;
                    }
                    self.oldest_applied = Some(self.oldest_applied.map_or(env.received, |t| t.min(env.received)));
                    if let ServerMsg::Welcome(w) = &env.msg {
                        self.connected = true;
                        self.max_radius = w.sq.unwrap_or(MAX_SUB_RADIUS);
                        // The new session has no subscriptions: the next frame sends ours again.
                        self.last_sub = None;
                        self.last_focus = None;
                        log::info!("mods: {:?}", w.mods);
                        if let Some(g) = self.graphics.as_mut() {
                            g.prepare(&w.mods);
                        }
                    }
                    // The selected gun's name before a `guns` message, to log a change of gun.
                    let gun_before =
                        matches!(env.msg, ServerMsg::Guns(_)).then(|| selected_gun_name(self.world.guns.as_ref()));
                    let was_dead = self.world.dead.is_some();
                    // The held blueprint, planner or book has its number in the slots as they were.
                    let held_at = match (&env.msg, self.hand.stack) {
                        (ServerMsg::Slots { main: Some(_), numbers, .. }, Some(stack)) if stack.role == Role::Main => {
                            crate::hand::sorted_slot(stack.slot, &self.world.main_numbers, numbers)
                        }
                        _ => None,
                    };
                    self.world.apply(env.tick, &env.msg);
                    if let ServerMsg::Gui(gui) = &env.msg {
                        self.screen_events.push((std::time::Instant::now(), (**gui).clone()));
                    }
                    // A window click's hand waits for the slots; they then settle the window's stack.
                    if matches!(env.msg, ServerMsg::Slots { .. }) {
                        let had_item = self.hand.item.is_some();
                        self.slots_seen += 1;
                        // The inventory was sorted under the hand (no click of ours is on its way): it stays on its item.
                        if let Some(slot) =
                            held_at.filter(|_| self.hand_pending.is_none() && self.book_put_from.is_none())
                            && let Some(stack) = self.hand.stack.as_mut()
                        {
                            if i32::try_from(stack.slot) == Ok(self.area.slot) {
                                self.area.slot = slot as i32;
                            }
                            stack.slot = slot;
                        }
                        crate::hand::answered(
                            &mut self.hand,
                            &mut self.hand_pending,
                            &slots_of(&self.world),
                            crate::hand::Answer::Slots,
                            std::time::Instant::now(),
                        );
                        // A page that went out of a main slot into a book: the hand holds what the slot holds now.
                        if let Some(slot) = self.book_put_from.take() {
                            let graphics = self.graphics.as_ref();
                            let planner = |item: &ItemId| {
                                building_of(graphics).is_some_and(|db| db.planners.contains_key(item.name()))
                            };
                            crate::hand::hold_slot(&mut self.hand, &self.world.main_slots, slot, planner);
                        }
                        // The window stack's last item went: the hand is empty, and building stops (see
                        // `take_hand_given_away`).
                        if had_item && self.hand.item.is_none() {
                            self.hand_given_away = true;
                        }
                        // After a fast transfer the bridge has said what is left: that holds, not the slots' falls.
                        if let Some((item, left)) = &self.hand_left {
                            self.hand.left_by_drag(item, *left);
                        }
                    }
                    // The character was alive before this message and is dead after it.
                    let newly_dead = !was_dead && self.world.dead.is_some();
                    if let Some(before) = gun_before {
                        self.gun_ask.guns_came();
                        if selected_gun_name(self.world.guns.as_ref()) != before {
                            log::info!("{}", gun_line(self.world.guns.as_ref()));
                        }
                    }
                    match &env.msg {
                        ServerMsg::Movers { part, parts, .. } if part == parts => {
                            let movers = self.world.movers.iter().map(|(u, m)| {
                                let pos = [m.x as f64 / 256.0, m.y as f64 / 256.0];
                                (*u, pos, m.orientation.map(|o| o as f64 / 1000.0))
                            });
                            self.tracks.round(self.world.movers_tick, movers);
                        }
                        ServerMsg::Me(_) => {
                            if let Some((_, pos)) = self.world.player {
                                let state = self.world.player_state;
                                let walking = state.walking || state.vehicle_speed.is_some_and(|s| s.abs() > 1e-6);
                                let tick = env.tick.unwrap_or(self.world.tick);
                                self.predicted.push(Sample { tick, pos, orientation: None }, walking);
                                self.walk.push(tick, pos, walking);
                            }
                        }
                        // The character died: its prediction goes (the camera's jump is `message_jump`'s).
                        ServerMsg::Dead { .. } if newly_dead => {
                            self.predicted.clear();
                            self.walk.clear();
                            // The area hand goes with the character, and so does a blueprint in the library stack.
                            if let Some(cmd) = self.area.put_away() {
                                self.send(cmd);
                            }
                            // The blueprint window goes with the character, and so do its answers and requests.
                            self.blueprint_gone = true;
                            self.blueprint_info = None;
                            self.blueprint_oks.clear();
                            self.area.window_clip = None;
                            self.area.ask = None;
                            // The book window goes with the character too, with its answer.
                            self.book_info = None;
                            self.book_gather = BookGather::default();
                        }
                        ServerMsg::Clip(clip) => self.area.answer(clip.as_ref().clone()),
                        // A chart answers the map's ask, whatever it holds (a picture that doesn't unpack too).
                        ServerMsg::Chart(chart) => {
                            let heard = self.chart_clock.elapsed().as_secs_f64();
                            self.asker.answered(chart.cx, chart.cy, heard);
                            self.minimap_asker.answered(chart.cx, chart.cy, heard);
                            if let Some((slot, pixels)) = self.charts.take(chart, self.asking == Some(Asking::Map)) {
                                renderer.upload_chart(slot, &pixels);
                            }
                        }
                        ServerMsg::Tags(tags) => {
                            self.tags = Some(tags.clone());
                            self.tags_heard = Some(self.chart_clock.elapsed().as_secs_f64());
                        }
                        ServerMsg::Welcome(_) | ServerMsg::Surface(_) => {
                            // The charts belong to the session and the surface: they are asked for again.
                            self.charts.clear();
                            self.asker.clear();
                            self.tags = None;
                            self.tags_heard = None;
                            self.minimap_asker.clear();
                            self.asking = None;
                            self.tracks.clear();
                            self.predicted.clear();
                            self.walk.clear();
                            // The copied entity belongs to the old session or surface, and so do the cars drawn.
                            self.copied = None;
                            // The area copy's prototype ids are the old session's, so it goes. A new surface drops
                            // only the area drag and held paste, as the game does: the hand, its copy and its
                            // planner keep what they hold. A new session's copy and hand go without a command.
                            if matches!(env.msg, ServerMsg::Welcome(_)) {
                                self.area = AreaHand::default();
                                // A new session: the blueprint window goes, with its requests and answers.
                                self.blueprint_gone = true;
                                self.blueprint_info = None;
                                self.blueprint_oks.clear();
                                self.planner_info = None;
                                self.book_info = None;
                                self.book_gather = BookGather::default();
                            } else {
                                self.area.cancel_drag();
                                self.area.pasting = None;
                            }
                            self.drawn_cars.clear();
                            // Smoke and wind belong to the old surface.
                            self.smoke.clear();
                            // So do the particles, explosions and projectiles, and the shots and flying not yet drawn.
                            self.particles = Default::default();
                            self.particle_tick = None;
                            self.effects.clear();
                            self.pending_shots.clear();
                            self.pending_flying.clear();
                            // New prototypes (and ids) may come with the new session.
                            self.blocking_for = 0;
                        }
                        _ => {}
                    }
                    match &env.msg {
                        ServerMsg::Welcome(_) => {
                            // Another inventory, maybe: how much of its stack the hand held is of the old one.
                            self.hand_left = None;
                            self.fast_item = None;
                            self.fast_spent = false;
                            // The bridge's undo list is its own, per session.
                            self.undo_order.clear();
                            self.belt_sim = Default::default();
                            self.hands = Default::default();
                            self.arm_specs.clear();
                            self.foot_frames.clear();
                            self.last_pos.clear();
                            self.aim = None;
                        }
                        ServerMsg::Shot(shot) => {
                            self.record_shot(shot, env.tick);
                            // The effects are made by the scene, at the animation clock (see `scene`).
                            self.pending_shots.push((shot.clone(), env.tick.unwrap_or(self.world.tick) as f64));
                        }
                        ServerMsg::Flying(flying) => {
                            self.pending_flying.push((flying.clone(), env.tick.unwrap_or(self.world.tick)));
                        }
                        ServerMsg::Notice(text) => log::info!("bridge: {text}"),
                        ServerMsg::History { id } => self.undo_order.remember(*id),
                        // The blueprint window takes these in the app's frame (see `blueprint_frame`).
                        ServerMsg::BlueprintInfo(info) => {
                            log::debug!(
                                "bpw: slot {} request {} missing {} cut {}",
                                info.slot,
                                info.q,
                                info.missing,
                                info.cut
                            );
                            self.blueprint_info = Some(info.clone());
                        }
                        ServerMsg::BlueprintOk(ok) => {
                            log::debug!(
                                "bp_ok: slot {} request {} refused {} new {}",
                                ok.slot,
                                ok.q,
                                ok.refused,
                                ok.new
                            );
                            self.blueprint_oks.push(ok.clone());
                        }
                        ServerMsg::PlannerInfo(info) => {
                            log::debug!("plw: slot {} request {} missing {}", info.slot, info.q, info.missing);
                            self.planner_info = Some(info.clone());
                        }
                        ServerMsg::Book(part) => {
                            log::debug!(
                                "bkw: slot {} request {} part {} of {} missing {}",
                                part.slot,
                                part.q,
                                part.part,
                                part.parts,
                                part.missing
                            );
                            if let Some(whole) = self.book_gather.add((**part).clone()) {
                                self.book_info = Some(Box::new(whole));
                            }
                        }
                        ServerMsg::BlueprintString(part) => {
                            log::debug!(
                                "bp: slot {} request {} part {} of {} err {}",
                                part.slot,
                                part.q,
                                part.part,
                                part.parts,
                                part.err
                            );
                            if let Some(whole) = self.string_gather.add((**part).clone()) {
                                self.string_info = Some(whole);
                            }
                        }
                        ServerMsg::PoleWires { id, x, y, units } => {
                            // Only the answer to the last question counts, and it is for that question's item.
                            if let Some((item, spot, frame)) = &self.pole_asked
                                && *frame as u32 == *id
                                && *spot == [*x, *y]
                            {
                                self.pole_probe = Some((item.clone(), *spot, units.clone()));
                            }
                        }
                        ServerMsg::BeltSim(b) => {
                            apply_belt_sim(&mut self.belt_sim, b);
                            if !b.meta.is_empty() {
                                log::debug!("bs: {} lanes", self.belt_sim.lane_count());
                            }
                        }
                        ServerMsg::HandEvents(list) => {
                            if !list.is_empty() {
                                let picks = list.iter().filter(|e| e.kind == 1).count();
                                log::debug!("ie: {} events, {picks} picks, {} arms", list.len(), self.hands.len());
                            }
                            for e in list {
                                let event = Event {
                                    kind: e.kind,
                                    tick: e.tick,
                                    a: e.a,
                                    b: e.b,
                                    c: e.c,
                                    hand: [e.hand[0] as f64 / 256.0, e.hand[1] as f64 / 256.0],
                                    belt: e.belt,
                                };
                                let now = self.clock.map(|(t, _)| t);
                                let new = self.hands.apply_at(e.unit, &event, self.arm_specs.get(&e.unit), now);
                                if new && let Some(t) = self.hand_trace.as_mut() {
                                    t.event(self.world.tick, e.unit, &event);
                                }
                                match e.kind {
                                    // A pick from a belt takes the item off it (once: the bridge repeats events).
                                    1 if new && e.belt != 0 => {
                                        self.belt_sim.take_item(e.belt, e.b as u32, event.hand);
                                    }
                                    // An item an inserter put on a belt (`ho`): a the lane, b its line
                                    // position, c its id, hand x the item, hand y the stack size.
                                    6 => self.belt_sim.put_item(
                                        e.a,
                                        e.b as i32,
                                        e.c as u64,
                                        e.hand[0] as u32,
                                        e.hand[1] as u8,
                                    ),
                                    // Gone: left the square, or mined.
                                    5 => {
                                        self.arm_specs.remove(&e.unit);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                    // What the bridge's character picked up off belts (F): off the client's lanes at once,
                    // as an inserter's take.
                    if let ServerMsg::PickedUp(p) = &env.msg {
                        for item in p.items.iter().filter(|item| item.key != 0) {
                            self.belt_sim.take_picked(item.key, item.uid, item.left);
                        }
                    }
                    // What the bridge counted of the hand's stack after a fast transfer put items in.
                    if let ServerMsg::FastLeft { drag, left } = &env.msg {
                        self.apply_fast_left(*drag, *left);
                    }
                    if let ServerMsg::Speeds(l) = &env.msg {
                        log::debug!("u.sp: {} crafting speeds {:?}", l.len(), &l[..l.len().min(8)]);
                    }
                    let player = self.world.player.map(|(_, p)| p);
                    if let Some(j) = message_jump(&env.msg, newly_dead, self.playing, player) {
                        jump_to = Some(j);
                    }
                }
                NetEvent::Lost => self.connected = false,
            }
        }
        if let Some(g) = self.graphics.as_mut() {
            g.update(renderer);
        }
        if std::mem::take(&mut self.world.cleared) {
            renderer.clear_chunks();
            self.terrain_dirty.clear();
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
                    self.terrain_dirty.insert(key);
                }
                None => {
                    renderer.remove_chunk(key);
                    self.terrain_dirty.remove(&key);
                }
            }
            // Transitions reach one tile into the neighbours.
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let n = (key.0 + dx, key.1 + dy);
                if self.world.chunks.get(&n).is_some_and(|c| !c.tiles.is_empty()) {
                    self.terrain_dirty.insert(n);
                }
            }
        }
        self.build_terrain(renderer);
        jump_to
    }

    /// Builds the terrain of chunks that need it, once the graphics database is ready.
    fn build_terrain(&mut self, renderer: &mut Renderer) {
        let Some(g) = self.graphics.as_mut() else { return };
        if !g.ready() {
            self.terrain_db = false;
            self.water_tried = false;
            return;
        }
        if !self.water_tried {
            self.water_tried = true;
            g.enable_water(renderer);
        }
        if !self.terrain_db {
            // A new database (or the first): every chunk again.
            self.terrain_db = true;
            self.terrain_dirty.extend(self.world.chunks.keys().copied());
        }
        if self.terrain_dirty.is_empty() {
            return;
        }
        let db = g.db.take().expect("ready");
        let names = g.water_effects.clone();
        let keys: Vec<_> = self.terrain_dirty.iter().copied().collect();
        for key in keys {
            let Some(chunk) = self.world.chunks.get(&key).filter(|c| !c.tiles.is_empty()) else {
                self.terrain_dirty.remove(&key);
                continue;
            };
            self.terrain_scratch.clear();
            self.water_scratch.clear();
            self.effect_scratch.clear();
            let water = renderer.water_enabled().then_some(crate::terrain::WaterOut {
                tiles: &mut self.water_scratch,
                effects: &mut self.effect_scratch,
                names: &names,
            });
            let chunks = &self.world.chunks;
            let tile_at = |wx: i64, wy: i64| {
                let n = CHUNK_SIZE as i64;
                let c = chunks.get(&(wx.div_euclid(n) as i32, wy.div_euclid(n) as i32))?;
                c.tiles.get((wy.rem_euclid(n) * n + wx.rem_euclid(n)) as usize).copied()
            };
            let complete = crate::terrain::build_chunk(
                key,
                &chunk.tiles,
                &tile_at,
                &self.world.tile_protos,
                &db,
                &mut |rect| g.tile_region(rect),
                &mut self.terrain_scratch,
                water,
            );
            renderer.set_chunk_terrain(key, &self.terrain_scratch);
            renderer.set_chunk_water(key, &self.water_scratch, &self.effect_scratch);
            if complete {
                self.terrain_dirty.remove(&key);
            }
        }
        g.db = Some(db);
        g.flush();
    }

    /// Chunks whose terrain isn't complete yet.
    pub fn terrain_pending(&self) -> usize {
        self.terrain_dirty.len()
    }

    /// Asks the bridge for the charts of `ask`'s area, for the map view or the minimap, when that asker says it is time
    /// (see `Asker::next`). None asks for nothing. The bridge drops an unfinished request when a new one comes, so only
    /// one of the two asks at a time: when the asking changes, the asker that takes over is cleared.
    pub fn ask_charts(&mut self, ask: Option<(Asking, Area)>, now: std::time::Instant) {
        let who = ask.map(|(who, _)| who);
        if who != self.asking
            && let Some(who) = who
        {
            self.asker_of(who).clear();
        }
        self.asking = who;
        let Some((who, area)) = ask else { return };
        let secs = now.duration_since(self.chart_clock).as_secs_f64();
        if let Some([x1, y1, x2, y2]) = self.asker_of(who).next(area, secs) {
            // The map view asks for train stops always, and for the tags when they are due; the minimap for neither.
            let (layers, tags) = match who {
                Asking::Map => ("s", Self::tags_due(self.tags_heard, secs)),
                Asking::Minimap => ("", false),
            };
            let request = self.charts.request(x1, y1, x2, y2, layers, tags);
            self.send(request);
        }
    }

    /// Whether the map view should ask for the tags at `secs` (seconds on `chart_clock`): none came yet, or the last
    /// came more than `TAGS_AGAIN` seconds before.
    fn tags_due(heard: Option<f64>, secs: f64) -> bool {
        heard.is_none_or(|heard| secs - heard > TAGS_AGAIN)
    }

    /// The asker of `who`.
    fn asker_of(&mut self, who: Asking) -> &mut Asker {
        match who {
            Asking::Map => &mut self.asker,
            Asking::Minimap => &mut self.minimap_asker,
        }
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

    /// Whether entity graphics are loaded (always true without a Factorio install: boxes only).
    pub fn graphics_ready(&self) -> bool {
        self.graphics.as_ref().is_none_or(|g| g.ready())
    }

    /// The install the graphics were read from (None without one): the interface's pictures come from it too.
    pub fn interface_install(&self) -> Option<std::sync::Arc<unleashed_assets::Install>> {
        self.graphics.as_ref().map(|g| g.install())
    }

    /// The interface's styles, once the graphics data is read (None until then, and without an install).
    pub fn gui_db(&self) -> Option<&unleashed_assets::gui::GuiDb> {
        self.graphics.as_ref()?.db.as_ref().map(|db| &db.gui)
    }

    /// The area tools' border colours, once the graphics data is read (None until then, and without an install).
    pub fn area_borders(&self) -> Option<unleashed_assets::cursor::AreaBorders> {
        self.graphics.as_ref()?.db.as_ref().map(|db| db.area_borders)
    }

    /// The words in the player's language, once the graphics data is read (None until then, and without an install).
    pub fn words(&self) -> Option<&unleashed_assets::Words> {
        self.graphics.as_ref()?.db.as_ref().map(|db| &db.words)
    }

    /// An entity's picture layers for a window, once the graphics data is read (None until then, and without an install).
    pub fn entity_picture(&mut self, name: &str) -> Option<Vec<crate::ui::PictureLayer>> {
        self.graphics.as_mut()?.entity_picture(name)
    }

    /// Sprites requested and still loading.
    pub fn pending_sprites(&self) -> usize {
        self.graphics.as_ref().map_or(0, |g| g.pending())
    }

    /// The controlled character's pose at `ticks` (the animation time), from its predicted track. Before
    /// the track has a sample, where the world has the character. None without a character.
    /// Without `glide_movers` (offscreen), exactly where the last `me` put it.
    pub fn player_pose(&mut self, ticks: f64) -> Option<Pose> {
        if let Some((t, pose)) = self.pose_cache
            && t == ticks
        {
            return pose;
        }
        let pose = self.work_out_player_pose(ticks);
        self.pose_cache = Some((ticks, pose));
        pose
    }

    fn work_out_player_pose(&mut self, ticks: f64) -> Option<Pose> {
        let walker = if self.may_walk_predict() { self.walker() } else { None };
        if let Some(walker) = walker
            && let Some(db) = self.graphics.as_ref().and_then(|g| g.db.as_ref())
            && let Some((_, at)) = self.world.player
        {
            // Prototypes come in parts: rebuild when there are more.
            if self.blocking_for != self.world.entity_protos.len() {
                self.blocking = blocking_ids(&self.world, &db.collision);
                self.blocking_for = self.world.entity_protos.len();
            }
            // Round the game's own position: the replay goes a few tiles from it at most, well inside
            // the gathered radius.
            let ground = NearGround::gather(&self.world, &db.collision, &self.blocking, at);
            if let Some(pose) = self.walk.at(ticks, &walker, &ground) {
                return Some(pose);
            }
        }
        if self.glide_movers
            && let Some(pose) = self.predicted.at(ticks)
        {
            return Some(pose);
        }
        let (_, pos) = self.world.player?;
        Some(Pose { pos, orientation: 0.0, distance: 0.0, speed: 0.0 })
    }

    /// The walk the client asks for from now (clock time `ticks`): the predictor's input. Sends
    /// nothing (the app sends `Command::Walk`).
    pub fn set_walk(&mut self, ticks: f64, dir: Option<u8>) {
        self.walk.set_input(ticks.floor().max(0.0) as u64, dir);
    }

    /// Sends a command to the bridge.
    pub fn send(&self, c: Command) {
        if matches!(c, Command::BlueprintPut { .. }) {
            self.put_sent.set(true);
        }
        self.conn.send(c);
    }

    /// Switches Alt mode on or off, and tells the bridge (`altc`) for the chests' and machines' contents. Each turning
    /// on counts up `g`, from 1; the world keeps no contents of another turning, and nothing is kept while it is off.
    pub fn set_alt_mode(&mut self, on: bool) {
        self.alt_mode = on;
        if on {
            self.alt_turnings += 1;
            self.world.alt.turn_on(self.alt_turnings);
        } else {
            self.world.alt.turn_off();
        }
        self.send(Command::AltContents { on, g: self.alt_turnings });
    }

    /// The entity under `p` (tiles): a static entity, or a car as the last scene drew it.
    pub fn pick(&self, p: [f64; 2]) -> Option<Picked> {
        pick::pick_with_cars(&self.world, p, &self.drawn_cars)
    }

    /// The preview for the cursor at `at` (tiles): None without an item that builds something, without
    /// build data, or while not playing. `shift`: Shift held (a ghost). The character from `me`
    /// (its pose) and the `character` prototype of `entity_protos` (kind "character") in the build data.
    pub fn work_out_preview(&self, at: [f64; 2], me: Option<[f64; 2]>, shift: bool) -> Option<Preview> {
        if !self.playing {
            return None;
        }
        let item = self.hand.item.as_ref()?;
        let ghost = shift || count(&self.world.main_slots, item) == 0;
        self.preview_as(at, me, ghost)
    }

    /// The hand's preview at `at` as `work_out_preview` makes it, a ghost or not as `ghost` says, also
    /// while not playing: an offscreen capture with an item in the hand (`--hand`) shows the game's
    /// real preview of the cursor's item, which its own inventory need not hold.
    pub fn preview_as(&self, at: [f64; 2], me: Option<[f64; 2]>, ghost: bool) -> Option<Preview> {
        let db = building_of(self.graphics.as_ref())?;
        let item = self.hand.item.as_ref()?;
        let (entity, proto) = db.item_entity(item.name())?;
        let mut dir = self.hand.build_dir(proto);
        // By type, as the game does: a held offshore pump turns to face the water.
        if proto.kind == "offshore-pump" {
            dir = place_spots::turn_to_fit(&self.world, db, proto, at, dir);
        }
        let pos = proto.snapped(at, dir);
        let builder = match (me, self.character_build(db)) {
            (Some(pos), Some(proto)) => Some(Builder { pos, proto }),
            _ => None,
        };
        let reach = if ghost { None } else { Some(self.world.build_reach()) };
        let quality = item.quality();
        let verdict = placement::check(&self.world, db, entity, proto, pos, dir, builder.as_ref(), reach, quality);
        let blocked = if verdict == Verdict::Blocked {
            placement::blocked_tiles(&self.world, db, entity, proto, pos, dir, builder.as_ref(), quality)
        } else {
            Vec::new()
        };
        let pair = self.underground_pair(entity, proto, pos, dir);
        Some(Preview {
            item: item.clone(),
            entity: entity.to_string(),
            pos,
            dir,
            size: proto.turned_size(dir),
            verdict,
            ghost,
            blocked,
            pair,
        })
    }

    /// A held offshore pump keeps the facing its preview turned to fit the shore (by type, as the game does).
    pub fn keep_fitted_dir(&mut self) {
        let Some(p) = &self.preview else { return };
        let Some(db) = building_of(self.graphics.as_ref()) else { return };
        let Some((_, proto)) = db.item_entity(p.item.name()) else { return };
        let (proto, dir) = (proto.clone(), p.dir);
        self.hand.keep_fitted(&proto, dir);
    }

    /// The partner an underground belt or pipe-to-ground would pair with at `pos` facing `dir` (16-way),
    /// found among the undergrounds of its name on the chunks in reach, real or ghost (see
    /// `underground_hand`). Belts pair only with `last_entrance` (it must still be on the map, real or
    /// ghost, as `belt_partner` finds it); pipes pair with any partner facing back. None for other kinds,
    /// or when there is none. Pipes use their fluid box's underground reach.
    fn underground_pair(&self, entity: &str, proto: &BuildProto, pos: [f64; 2], dir: u8) -> Option<u32> {
        if !matches!(proto.kind.as_str(), "underground-belt" | "pipe-to-ground") {
            return None;
        }
        let max = underground_reach(self.graphics.as_ref()?.db.as_ref()?, entity)?;
        let ids: Vec<u32> =
            self.world.entity_protos.iter().filter(|(_, ep)| ep.name == entity).map(|(id, _)| *id).collect();
        let tile = [pos[0].floor() as i64, pos[1].floor() as i64];
        // The tiles in reach, one more than the max each way, and the chunks they lie in.
        let reach = max as i64 + 1;
        let (lo, hi) = ([tile[0] - reach, tile[1] - reach], [tile[0] + reach, tile[1] + reach]);
        let found = undergrounds_in(&self.world.chunks, &ids, lo, hi);
        let facing = dir4(dir);
        match proto.kind.as_str() {
            "underground-belt" => underground_hand::just_placed_partner(
                underground_hand::belt_partner(tile, facing, max, |t| found.get(&t).copied()),
                entity,
                tile,
                facing,
                self.last_entrance.as_ref(),
            ),
            _ => underground_hand::pipe_partner(tile, facing, max, |t| found.get(&t).map(|f| f.1)),
        }
    }

    /// Works out the placement spots of the hand's entity over the view (`centre`, `half_extent`, in
    /// tiles) into `spot_cache`, for `place_spots`. Cleared when the hand holds no entity with a spot
    /// picture. The spots cover whole chunks round the view and are worked out again only when the
    /// entity, those chunks or the world's tiles (`tiles_rev`, so chunks that arrive later) change.
    fn update_spots(&mut self, centre: DVec2, half_extent: DVec2) {
        let bounds = place_spots::view_chunks((centre - half_extent).to_array(), (centre + half_extent).to_array());
        let rev = self.world.tiles_rev;
        let Some(gdb) = self.graphics.as_ref().and_then(|g| g.db.as_ref()) else {
            self.spot_cache = None;
            return;
        };
        let hit = self.hand.item.as_ref().and_then(|item| {
            let (name, proto) = gdb.building.item_entity(item.name())?;
            gdb.placeable_spot.contains_key(name).then_some((name, proto))
        });
        let Some((name, proto)) = hit else {
            self.spot_cache = None;
            return;
        };
        if let Some((n, b, r, _)) = &self.spot_cache
            && n.as_str() == name
            && *b == bounds
            && *r == rev
        {
            return;
        }
        let spots = place_spots::spots(
            &self.world,
            &gdb.building,
            proto,
            [bounds[0], bounds[1]],
            [bounds[2] - 1, bounds[3] - 1],
        );
        self.spot_cache = Some((name.to_string(), bounds, rev, spots));
    }

    /// The character's build data: its prototype's entry in `db`, found by the `character` kind. The
    /// lowest id with that kind, so the same one each time.
    fn character_build<'a>(&self, db: &'a BuildDb) -> Option<&'a BuildProto> {
        let (_, ep) =
            self.world.entity_protos.iter().filter(|(_, ep)| ep.kind == "character").min_by_key(|(id, _)| **id)?;
        db.entities.get(&ep.name)
    }

    /// The `build` command for `p` (see `build_json_of`): whether the entity mirrors is read from the
    /// build data.
    pub fn build_command(&self, p: &Preview, super_forced: bool) -> Command {
        let mirrors =
            building_of(self.graphics.as_ref()).and_then(|db| db.entities.get(&p.entity)).is_some_and(|e| e.mirrors);
        build_json_of(p, &self.hand, mirrors, &self.world.main_slots, super_forced)
    }

    /// A belt drag starting at the preview `p`, when it is a transport belt (by type).
    pub fn belt_drag_start(&self, p: &Preview) -> Option<BeltDrag> {
        let db = building_of(self.graphics.as_ref())?;
        (db.entities.get(&p.entity)?.kind == "transport-belt")
            .then(|| BeltDrag::start([p.pos[0].floor() as i64, p.pos[1].floor() as i64], dir4(p.dir)))
    }

    /// How far the copper wires of pole entity `entity` in `quality` (None: normal) reach, in tiles (see
    /// `highlight::pole_wire_reach`); None for anything else, or without graphics data.
    pub fn pole_reach(&self, entity: &str, quality: Option<&str>) -> Option<f64> {
        let db = self.graphics.as_ref()?.db.as_ref()?;
        highlight::pole_wire_reach(&self.world, &db.power, entity, quality)
    }

    /// The max distance of underground belt `entity` (its build data's `max_distance`, by type); None
    /// for anything else, or without graphics data.
    pub fn underground_belt_reach(&self, entity: &str) -> Option<u32> {
        let e = building_of(self.graphics.as_ref())?.entities.get(entity)?;
        (e.kind == "underground-belt").then_some(e.max_distance)
    }

    /// Asks the bridge which poles the hand's pole would wire to at the preview's spot, for its item:
    /// once per item and spot, and again every `POLE_ASK_FRAMES` frames. Clears the answer while the
    /// hand holds no pole. Called once a frame, by `scene`.
    fn ask_pole_wires(&mut self) {
        self.frame += 1;
        let Some(p) = pole_preview(self.preview.as_ref(), self.graphics.as_ref()) else {
            self.pole_probe = None;
            self.pole_asked = None;
            return;
        };
        let (item, spot) = (p.item.clone(), fixed_spot(p.pos));
        if ask_due(self.pole_asked.as_ref(), &item, spot, self.frame) {
            self.pole_asked = Some((item.clone(), spot, self.frame));
            self.send(Command::PoleWires {
                item: item.name().to_string(),
                quality: item.quality().map(str::to_string),
                x: spot[0],
                y: spot[1],
                id: self.frame as u32,
            });
        }
    }

    /// Whether `entity` is a pipe-to-ground, by its type in the build data.
    pub fn is_pipe_to_ground(&self, entity: &str) -> bool {
        building_of(self.graphics.as_ref())
            .and_then(|db| db.entities.get(entity))
            .is_some_and(|e| e.kind == "pipe-to-ground")
    }

    /// One drag build: `item` on `tile` facing `dir` (0 north .. 3 west), a ghost or not.
    fn drag_build(&self, item: &ItemId, tile: [i64; 2], dir: u8, ghost: bool, super_forced: bool) -> Command {
        let (x, y) = tile_centre_fixed(tile);
        Command::Build {
            item: item.name().to_string(),
            quality: item.quality().map(String::from),
            x,
            y,
            dir: dir * 4,
            ghost,
            super_forced,
            mirror: false,
            slot: if ghost { None } else { crate::hand::slot_of(&self.hand, &self.world.main_slots, item) },
            replace_exit: None,
            exit: None,
            take_belt: false,
            press: 0,
        }
    }

    /// What `tile` is to a belt drag of `belt` (an entity name, in `quality`: None for normal) going `dir`: see
    /// `Spot`. `me` is the character's position; `ghost` drags have no reach.
    #[allow(clippy::too_many_arguments)]
    fn drag_spot(
        &self,
        db: &BuildDb,
        belt: &str,
        quality: Option<&str>,
        tile: [i64; 2],
        dir: u8,
        me: Option<[f64; 2]>,
        ghost: bool,
    ) -> Spot {
        if let Some(node) = self.belts.node((tile[0], tile[1])) {
            return match (node.dir + 4 - dir) % 4 {
                0 => Spot::Same,
                2 => Spot::Free,
                _ => Spot::Blocked,
            };
        }
        if ghost && let Some(d) = ghost_belt_in(&self.world.chunks, &self.world.entity_protos, tile) {
            return match (d + 4 - dir) % 4 {
                0 => Spot::Same,
                2 => Spot::Free,
                _ => Spot::Blocked,
            };
        }
        let Some(proto) = db.entities.get(belt) else { return Spot::Blocked };
        let builder = match (me, self.character_build(db)) {
            (Some(pos), Some(proto)) => Some(Builder { pos, proto }),
            _ => None,
        };
        let reach = if ghost { None } else { Some(self.world.build_reach()) };
        let pos = [tile[0] as f64 + 0.5, tile[1] as f64 + 0.5];
        match placement::check(&self.world, db, belt, proto, pos, dir * 4, builder.as_ref(), reach, quality) {
            Verdict::Buildable => Spot::Free,
            Verdict::Blocked => Spot::Blocked,
            Verdict::TooFar => Spot::TooFar,
        }
    }

    /// Moves the belt drag on to the cursor's `tile` and returns the `build` commands for it: belts with
    /// the preview's item, undergrounds with the item that places the belt's `related_underground`.
    /// `me`: the character's position.
    pub fn drag_belts(
        &self,
        drag: &mut BeltDrag,
        p: &Preview,
        tile: [i64; 2],
        me: Option<[f64; 2]>,
        super_forced: bool,
    ) -> Vec<Command> {
        let Some(db) = building_of(self.graphics.as_ref()) else { return Vec::new() };
        let Some(belt) = db.entities.get(&p.entity) else { return Vec::new() };
        let dir = drag.dir();
        // The underground pair is of the belt's quality, so that a drag of uncommon belts takes uncommon undergrounds.
        let quality = p.item.quality().unwrap_or("");
        let under_item = belt
            .related_underground
            .as_ref()
            .and_then(|u| db.placed_by.get(u)?.first())
            .map(|name| ItemId::new(name, quality));
        let under = belt.related_underground.as_ref().zip(under_item.as_ref()).and_then(|(u, item)| {
            let max_distance = db.entities.get(u)?.max_distance;
            let have = if p.ghost { u32::MAX } else { count(&self.world.main_slots, item) };
            Some(Under { max_distance, have })
        });
        let spot = |t| self.drag_spot(db, &p.entity, p.item.quality(), t, dir, me, p.ghost);
        // Ghosts use up no belts, so they don't count against the inventory's limit. A drag that
        // was ghosts so far takes the inventory's count when its builds turn real.
        if !p.ghost && !drag.has_belt_limit() {
            drag.limit_belts(count(&self.world.main_slots, &p.item));
        }
        let head_before = drag.head();
        let steps = if p.ghost { drag.advance_ghosts(tile, spot, under) } else { drag.advance(tile, spot, under) };
        if drag.head() != head_before {
            drag.set_head_ghost(p.ghost);
        }
        steps
            .into_iter()
            .filter_map(|step| match step {
                Step::Belt { tile, dir } => Some(self.drag_build(&p.item, tile, dir, p.ghost, super_forced)),
                Step::Underground { tile, dir } => {
                    Some(self.drag_build(under_item.as_ref()?, tile, dir, p.ghost, super_forced))
                }
                // A ghost pair round an obstacle: the real belt on the entrance tile is taken back.
                Step::GhostUnderground { tile, dir } => {
                    let mut build = self.drag_build(under_item.as_ref()?, tile, dir, true, super_forced);
                    if let Command::Build { take_belt, .. } = &mut build {
                        *take_belt = true;
                    }
                    Some(build)
                }
                // The new exit goes on the tile, taking the old one (at `from`) back first.
                Step::MoveExit { from, tile, dir } => {
                    let mut build = self.drag_build(under_item.as_ref()?, tile, dir, p.ghost, super_forced);
                    if let Command::Build { replace_exit, .. } = &mut build {
                        *replace_exit = Some(tile_centre_fixed(from));
                    }
                    Some(build)
                }
            })
            .collect()
    }

    /// Whether the hand holds an item whose entity is a transport belt (by type).
    pub fn hand_holds_belt(&self) -> bool {
        let Some(db) = building_of(self.graphics.as_ref()) else { return false };
        let Some(item) = self.hand.item.as_ref() else { return false };
        db.item_entity(item.name()).is_some_and(|(_, proto)| proto.kind == "transport-belt")
    }

    /// Rotate or reverse-rotate mid-drag with belts in the hand: the drag and the hand turn towards
    /// the cursor's tile (`BeltDrag::turn_towards`, which ignores Shift), and the turn builds at once:
    /// the head belt turned in place (a real build over a real head, or a ghost of it, see
    /// `head_turn_ghost`), then the belts along the new line towards the cursor (`drag_belts`).
    /// `ghost`: the turn's builds are ghosts. `me`: the character's position. Empty when the hand
    /// holds no transport belt or the head can't turn (then nothing changes, the hand included).
    pub fn turn_belt_drag(
        &mut self,
        drag: &mut BeltDrag,
        cursor: [i64; 2],
        me: Option<[f64; 2]>,
        ghost: bool,
        super_forced: bool,
    ) -> Vec<Command> {
        if !self.hand_holds_belt() {
            return Vec::new();
        }
        let Some(item) = self.hand.item.clone() else { return Vec::new() };
        let Some(dir) = drag.turn_towards(cursor, false) else { return Vec::new() };
        if drag.turn(dir).is_none() {
            return Vec::new();
        }
        self.hand.set_dir(dir * 4);
        let head = drag.head();
        // The head is real when the bridge has a belt there, or when the drag didn't build it as a ghost.
        let head_real = self.belts.node((head[0], head[1])).is_some() || !drag.head_ghost();
        let head_ghost = head_turn_ghost(ghost, head_real);
        let mut commands = vec![self.drag_build(&item, head, drag.dir(), head_ghost, super_forced)];
        drag.set_head_ghost(head_ghost);
        if let Some(preview) = self.preview.clone() {
            let preview = Preview { ghost, ..preview };
            commands.extend(self.drag_belts(drag, &preview, cursor, me, super_forced));
        }
        commands
    }

    /// Whether the hand's item has just run out: its inventory count went from some to none since the
    /// last call with the same item in the hand. The hand is then emptied (the game empties it rather
    /// than leaving a ghost of it). A hand that took an item there are none of (it builds ghosts) stays.
    pub fn hand_ran_out(&mut self) -> bool {
        crate::hand::ran_out_step(&mut self.hand, &mut self.hand_seen, &self.world.main_slots)
    }

    /// The main inventory slot the hand's item is taken from in a command (the `hs`): the window stack's slot while it
    /// holds the item, else the first slot with it. None with an empty hand.
    pub fn hand_hs(&self) -> Option<u32> {
        let item = self.hand.item.as_ref()?;
        crate::hand::slot_of(&self.hand, &self.world.main_slots, item)
    }

    /// The planner item in the hand (a blueprint, deconstruction or upgrade planner, by `BuildDb::planners`) and its
    /// main slot, when it has one. None for any other item, and for a planner without a slot (a chest's stack).
    pub fn planner_slot(&self) -> Option<(PlannerKind, i32)> {
        let item = self.hand.item.as_ref()?;
        let kind = self.planner_kind(item)?;
        let slot = i32::try_from(crate::hand::planner_main_slot(&self.hand, &self.world.main_slots, item)?).ok()?;
        Some((kind, slot))
    }

    /// The planner kind of `item` by `BuildDb::planners`, None for an item that is no planner.
    pub fn planner_kind(&self, item: &ItemId) -> Option<PlannerKind> {
        building_of(self.graphics.as_ref())?.planners.get(item.name()).copied()
    }

    /// The item of a planner kind by `BuildDb::planners`: the one with the smallest name, when more than one has the
    /// kind. None without build data.
    pub fn planner_item(&self, kind: PlannerKind) -> Option<ItemId> {
        let planners = &building_of(self.graphics.as_ref())?.planners;
        planners.iter().filter(|(_, k)| **k == kind).map(|(name, _)| name).min().map(|name| ItemId::new(name, "normal"))
    }

    /// Drops a waiting window click whose `slots` did not come in time (see `hand::expire_pending`).
    pub fn expire_hand_pending(&mut self, now: std::time::Instant) {
        crate::hand::expire_pending(&mut self.hand_pending, now);
    }

    /// The `fst` answer: what the bridge says is left of the hand's stack after drag `drag` (see
    /// `fast_left`). Empty: the whole stack has gone in, so the drag does nothing more. The hand keeps its
    /// item: it takes up the next stack from the inventory, and `hand_ran_out` empties it once none is left.
    fn apply_fast_left(&mut self, drag: u32, left: u32) {
        match fast_left(self.hand.item.as_ref(), self.fast_item.as_ref(), drag, self.fast_drag, left) {
            FastLeft::Ignore => {}
            FastLeft::Keep(n) => {
                if let Some(item) = self.hand.item.clone() {
                    self.hand.left_by_drag(&item, n);
                    self.hand.forget_counts();
                    self.hand_left = Some((item, n));
                }
                self.cancel_hand_wait();
            }
            FastLeft::Empty => {
                self.hand_left = None;
                // The window stack named the slot the bridge has now emptied: the item refills from the first main
                // slot with it (see `hand::fast_emptied`), once the window's slots settle.
                crate::hand::fast_emptied(&mut self.hand, &mut self.hand_seen, &self.world.main_slots);
                self.fast_spent = true;
                self.cancel_hand_wait();
            }
        }
    }

    /// Drops a waiting window click, as the hand changed another way: its `after` is out of date.
    pub fn cancel_hand_wait(&mut self) {
        crate::hand::cancel_pending(&mut self.hand_pending);
    }

    /// Takes the counts of the window stack from the slots as they are now (see `Hand::remember_counts`).
    pub fn hand_counts_taken(&mut self) {
        self.hand.remember_slots(&slots_of(&self.world));
    }

    /// Takes the string answer to `bp_get` once all its parts are in. The export window takes it.
    pub fn take_string(&mut self) -> Option<StringInfo> {
        self.string_info.take()
    }

    /// Whether the hand emptied since the last call: the window's slots used up its last items. Taken once; the
    /// caller stops building.
    pub fn take_hand_given_away(&mut self) -> bool {
        std::mem::take(&mut self.hand_given_away)
    }

    /// Forgets how many of the hand's stack are left (building refills the hand from the inventory, so
    /// the count no longer holds).
    pub fn forget_hand_left(&mut self) {
        self.hand_left = None;
    }

    /// The hovered entity, when it is something built (see `is_building`): what a fast transfer or a paste
    /// acts on.
    pub fn building_target(&self) -> Option<Target> {
        self.hovered.map(|h| h.target).filter(|t| is_building(&self.world, t))
    }

    /// Copies the settings of the hovered entity (Shift + right click): it becomes `copied`, which a paste
    /// takes them from. Nothing changes when the cursor is over nothing that is built.
    pub fn copy_settings(&mut self) {
        let Some(t) = self.building_target() else { return };
        let Some((name, _, _)) = target_entity(&self.world, &t) else { return };
        log::info!("settings: copied from {name}");
        self.copied = Some(t);
    }

    /// The `paste_settings` command that pastes the copied entity's settings onto `target`. None without a
    /// copied entity, or when `target` is that entity itself.
    pub fn paste_command(&self, target: Target) -> Option<Command> {
        let source = paste_source(&self.world, self.copied?, target)?;
        Some(Command::PasteSettings { source, target })
    }

    /// The `fast` command for `drag` at `target`. A drag that began with an item puts the hand's stack in
    /// (`held`), and gives None once the stack has all gone in (see `fast_goes_on`): a later entity then gets
    /// nothing, though the hand may hold a refilled stack. A drag that began with an empty hand takes
    /// items out (`held` None). The first entity of a drag starts its number, and names the stack's size
    /// (its count). The caller sets `drag.started` when it sends the command.
    pub fn fast_command(&mut self, drag: &FastDrag, target: Target) -> Option<Command> {
        let first = !drag.started;
        let stack = match drag.item.as_ref() {
            None => None,
            Some(item) => {
                if self.hand.item.as_ref() != Some(item) {
                    return None;
                }
                if !fast_goes_on(first, true, self.fast_spent) {
                    return None;
                }
                let slot = crate::hand::slot_of(&self.hand, &self.world.main_slots, item)?;
                let in_slot = self.world.main_slots.get(slot as usize - 1).and_then(Option::as_ref).map_or(0, |s| s.1);
                Some((item.clone(), slot, in_slot))
            }
        };
        if first {
            self.fast_drag += 1;
            self.fast_item = drag.item.clone();
            self.fast_spent = false;
        }
        // A window stack's count is what the hand's stack holds, as far as its slot has it; else what is known.
        let window = self.hand.stack;
        let held = stack.map(|(item, slot, in_slot)| HeldStack {
            count: first.then(|| match window {
                Some(s) => crate::hand::window_drag_count(&s, in_slot),
                None => drag_count(self.hand_left.as_ref(), &item, in_slot),
            }),
            item: item.name().to_string(),
            quality: item.quality().map(String::from),
            slot,
            drag: self.fast_drag,
        });
        Some(Command::Fast { target, half: drag.half, held })
    }

    /// The `drop` command for one item of the hand's stack, at `at` (tiles). None with an empty hand, or when
    /// the main inventory holds none of its item (a hand that builds ghosts). The count the hand is known to
    /// hold is forgotten: the bridge may refuse the drop and doesn't say how many are left.
    pub fn drop_command(&mut self, at: [f64; 2]) -> Option<Command> {
        let item = self.hand.item.clone()?;
        let slot = self.hand_hs()?;
        self.forget_hand_left();
        let [x, y] = fixed_spot(at);
        Some(Command::Drop {
            item: item.name().to_string(),
            quality: item.quality().map(String::from),
            x,
            y,
            slot: Some(slot),
        })
    }

    /// The `gui` messages applied since the last call, in order, with when each came. The chest window takes them.
    pub fn take_screen_events(&mut self) -> Vec<(std::time::Instant, unleashed_protocol::GuiState)> {
        std::mem::take(&mut self.screen_events)
    }

    /// Whether a left click with the hand does nothing: the hand is empty, or its item lays no entity, no floor, repairs
    /// nothing and is no capsule (so that a click on a chest may open it).
    pub fn hand_click_is_nothing(&self) -> bool {
        let Some(item) = self.hand.item.as_ref() else { return true };
        let builds = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .is_some_and(|db| db.building.item_entity(item.name()).is_some());
        !builds
            && !self.world.floor_items.contains_key(item.name())
            && !self.world.repair_tools.contains(item.name())
            && self.held_capsule().is_none()
    }

    /// What the hand's item does as a capsule (see `CapsuleLook`). None with an empty hand, an item that
    /// isn't a capsule, or no graphics.
    pub fn held_capsule(&self) -> Option<CapsuleLook> {
        let item = self.hand.item.as_ref()?;
        self.graphics.as_ref()?.db.as_ref()?.capsules.get(item.name()).copied()
    }

    /// Whether there is an action to undo (the undo button is usable).
    pub fn can_undo(&self) -> bool {
        self.undo_order.can_undo()
    }

    /// Whether there is an undone action to redo (the redo button is usable).
    pub fn can_redo(&self) -> bool {
        self.undo_order.can_redo()
    }

    /// Undoes the newest action the bridge remembers (Ctrl + Z). Logs when there is none.
    pub fn undo(&mut self) {
        match self.undo_order.undo() {
            Some(id) => self.send(Command::Undo { id }),
            None => log::info!("undo: nothing to undo"),
        }
    }

    /// Redoes the newest undone action (Ctrl + Y). Logs when there is none.
    pub fn redo(&mut self) {
        match self.undo_order.redo() {
            Some(id) => self.send(Command::Redo { id }),
            None => log::info!("redo: nothing to redo"),
        }
    }

    /// Quickbar key `n` (1-10): picks the item on the quickbar's page (see `Hand::quickbar`).
    /// Does nothing without build data.
    pub fn quickbar_key(&mut self, n: u8) {
        if building_of(self.graphics.as_ref()).is_none() {
            return;
        }
        let before = self.hand.clone();
        self.hand.quickbar(n, self.world.quickbar_page, &self.world.quickbar);
        self.cancel_hand_pending_if_moved(&before);
    }

    /// Cancels a waiting window click when the hand's item, stack or quickbar slot is no longer `before`'s: the change
    /// came from another key or click, so the click's `after` must not overwrite it when the `slots` arrive. A turn or
    /// a flip is not such a change.
    fn cancel_hand_pending_if_moved(&mut self, before: &Hand) {
        let moved =
            self.hand.item != before.item || self.hand.stack != before.stack || self.hand.from_slot != before.from_slot;
        if moved {
            self.cancel_hand_wait();
        }
    }

    /// Does the quickbar's actions (see `quickbar::click`): the hand's item changes at once, the slots are sent to
    /// the bridge (`qb_set`), which sends the quickbar back.
    pub fn apply_bar(&mut self, actions: &[crate::quickbar::Action]) {
        use crate::quickbar::Action;
        let before = self.hand.clone();
        for action in actions {
            match action {
                Action::Take { item, from } => self.hand.take(Some(item.clone()), *from),
                Action::EmptyHand => self.hand.clear(),
                Action::SetSlot { slot, item } => self.send(Command::QuickbarSet {
                    slot: *slot,
                    item: item.name().to_string(),
                    quality: item.quality().map(str::to_string),
                }),
                Action::ClearSlot { slot } => {
                    self.send(Command::QuickbarSet { slot: *slot, item: String::new(), quality: None })
                }
            }
        }
        self.cancel_hand_pending_if_moved(&before);
    }

    /// X: turns the shown rows (`rows`) to the next pages: each row takes the page of the row below, and the last
    /// takes the top row's. Nothing with one row.
    pub fn rotate_quickbar_pages(&mut self, rows: u32) {
        for (row, page) in crate::quickbar::turned_pages(&self.world.quickbar_pages, rows) {
            self.send(Command::QuickbarPage { row, page });
        }
    }

    /// Alt + wheel: the held item takes the next higher (`up`) or lower quality of its name that the main inventory
    /// holds, as a click on that slot would (see [`quality_step`]). Nothing with an empty hand, without the quality
    /// data, or when no such quality is held. No wrap.
    pub fn cycle_quality(&mut self, up: bool) {
        let Some(item) = self.hand.item.clone() else { return };
        let Some(qualities) = self.gui_db().map(|gui| &gui.qualities) else { return };
        let rank = |q: &str| qualities.get(q).map(|d| (d.level, d.order.clone()));
        let Some(index) = quality_step(&item, &self.world.main_slots, rank, up) else { return };
        let Some((found, n)) = self.world.main_slots.get(index).cloned().flatten() else { return };
        let before = self.hand.clone();
        self.hand.hold(found, HandStack::new(Role::Main, index as u32 + 1, n));
        self.cancel_hand_pending_if_moved(&before);
        self.forget_hand_left();
    }

    /// C: asks the bridge for the next gun slot after the selected one (round to the first) that has a gun
    /// (`gun`). Nothing without `guns`, or when no other slot has a gun. Two quick presses go two on: the slot
    /// asked for counts until the bridge's next `guns`.
    pub fn next_weapon(&mut self) {
        let Some(guns) = self.world.guns.as_ref() else { return };
        if let Some(slot) = self.gun_ask.next(guns) {
            self.send(Command::Gun { slot });
        }
    }

    /// Q: clear-cursor with an item in the hand empties it; else pipette over a hovered entity takes
    /// its item (a ghost: the entity it stands for), facing as it does.
    /// Does nothing without build data.
    pub fn clear_or_pipette(&mut self, clear: bool, pipette: bool) {
        let before = self.hand.clone();
        self.clear_or_pipette_now(clear, pipette);
        self.cancel_hand_pending_if_moved(&before);
    }

    /// The hand's part of `clear_or_pipette`, without the cancel of a waiting click.
    fn clear_or_pipette_now(&mut self, clear: bool, pipette: bool) {
        let Some(db) = building_of(self.graphics.as_ref()) else { return };
        if clear && self.hand.item.is_some() {
            self.hand.clear();
            return;
        }
        if !pipette {
            return;
        }
        let Some(hovered) = self.hovered else { return };
        let flipped = highlight::find_hovered(&self.world, &hovered.target).is_some_and(|(e, _)| e.mirror);
        if let Some((name, dir, quality)) = target_entity(&self.world, &hovered.target)
            && let Pipette::NoneHeld(item) =
                self.hand.pipette(&name, quality.as_deref(), dir, flipped, db, &self.world.main_slots)
        {
            // The game refuses it with an error sound.
            log::info!("pipette: no {item} in the inventory");
        }
    }

    /// The floor item in the hand, if it lays a floor (see `World::floor_items`).
    fn hand_floor(&self) -> Option<&FloorItem> {
        self.world.floor_items.get(self.hand.item.as_ref()?.name())
    }

    /// The floor brush one tile larger (`larger`) or smaller, kept in 1..=MAX_BRUSH. Only with a floor item
    /// in the hand.
    pub fn resize_floor(&mut self, larger: bool) {
        if self.hand_floor().is_none() {
            return;
        }
        self.floor_size = floor_brush::resized(self.floor_size, larger);
    }

    /// The floor brush for the cursor at `at` (tiles), with the hand's floor: None unless the hand holds a
    /// floor item. `me`: the character's position, for the reach (None: no character, nothing out of reach).
    /// `shift`: Shift held, so the builds are ghosts (as in `work_out_preview`); so is an item the inventory
    /// has none of. The tiles' verdicts are the same either way.
    pub fn floor_preview(&self, at: [f64; 2], me: Option<[f64; 2]>, shift: bool) -> Option<FloorPreview> {
        let item = self.hand.item.as_ref()?;
        let floor = self.world.floor_items.get(item.name())?;
        let turned = self.floor_turned && floor.other.is_some();
        let tile = match (turned, &floor.other) {
            (true, Some(other)) => other.clone(),
            _ => floor.tile.clone(),
        };
        let n = self.floor_size;
        let origin = floor_brush::origin(at, n);
        let ghost = shift || count(&self.world.main_slots, item) == 0;
        let reach = self.world.build_reach();
        let size = i64::from(n);
        let tiles = (0..size)
            .flat_map(|dy| (0..size).map(move |dx| [origin[0] + dx, origin[1] + dy]))
            .filter_map(|t| {
                let id = self.world.tile_at(t[0] as f64, t[1] as f64)?;
                let name = self.world.tile_protos.get(&id)?.name.as_str();
                let distance = me.map(|m| (t[0] as f64 + 0.5 - m[0]).hypot(t[1] as f64 + 0.5 - m[1]));
                Some((t, floor_brush::verdict(floor, &tile, id, name, distance, reach)))
            })
            .collect();
        Some(FloorPreview { item: item.clone(), tile, turned, n, origin, ghost, tiles })
    }

    /// Rotate with an item in the hand: true when the hand took it (see `Hand::rotate`). False
    /// without build data or an item, so the caller rotates the hovered entity. A floor item turns to its
    /// other tile when it has one, and the hand keeps it either way.
    pub fn rotate_hand(&mut self, reverse: bool) -> bool {
        if let Some(has_other) = self.hand_floor().map(|f| f.other.is_some()) {
            self.floor_turned ^= has_other;
            return true;
        }
        match building_of(self.graphics.as_ref()) {
            Some(db) => self.hand.rotate(reverse, db),
            None => false,
        }
    }

    /// Flip the hand's entity: horizontally, or vertically (see `Hand::flip`). True when the hand took
    /// it: it holds an item. False without build data or an item, so the caller flips the hovered entity.
    pub fn flip_hand(&mut self, vertical: bool) -> bool {
        match building_of(self.graphics.as_ref()) {
            Some(db) => self.hand.flip(vertical, db),
            None => false,
        }
    }

    /// The controlled character's walking speed and collision box, from the data dump. Slowed while it
    /// shoots with the selected gun (see `gun_factor`).
    fn walker(&self) -> Option<Walker> {
        let db = self.graphics.as_ref()?.db.as_ref()?;
        let (_, ep) = self.world.entity_protos.iter().find(|(_, ep)| ep.kind == "character")?;
        let c = db.collision.characters.get(&ep.name)?;
        Some(walker_of(c.running_speed, c.collision_box, walk_factor(&self.world, &db.gun_slow_down)))
    }

    /// Whether the controlled character may be drawn from the walk prediction (it also needs a walker).
    fn may_walk_predict(&self) -> bool {
        self.playing && self.glide_movers && self.world.player_state.vehicle.is_none()
    }

    /// Whether the controlled character is drawn from the walk prediction.
    fn walk_predicted(&self) -> bool {
        self.may_walk_predict() && self.walker().is_some()
    }

    /// Turns the player's gun to a shot of its character (`shot`): the aim runs from the character to the target.
    /// A target on the character keeps the last aim (or north without one).
    fn record_shot(&mut self, shot: &Shot, tick: Option<u64>) {
        let Some((unit, pos)) = self.world.player else { return };
        if unit != shot.unit {
            return;
        }
        let target = [shot.x as f64 / 256.0, shot.y as f64 / 256.0];
        let old = self.aim.map(|a| a.orientation);
        let orientation = aim_orientation(pos, target).or(old).unwrap_or(0.0);
        self.aim = Some(Aim { tick: tick.unwrap_or(self.world.tick) as f64, orientation });
    }

    /// The sprites and boxes the last `scene` built (so they can be taken again after other calls).
    pub fn last_scene(&self) -> (&[SpriteInstance], &[BoxInstance]) {
        (&self.sprites, &self.boxes)
    }

    /// The sprites of the blueprint window's preview for `open`: its copy's things as a held copy draws them, on their
    /// own layers, the taken-out ones blue, and the hovered one boxed. The copy's middle is at `area::snap` of the
    /// origin (the panel is centred there), so the things' places from the middle are added to it. Sorted as the
    /// frame's sprites are, and without the flags `preview_flags` leaves out. Empty without graphics data.
    pub fn blueprint_scene(&mut self, open: &blueprint_window::Open, hovered: Option<usize>) -> Vec<SpriteInstance> {
        let clip = &open.clip;
        let spot = area::snap([0.0, 0.0], clip.size);
        let Some(db) = self.graphics.as_ref().and_then(|g| g.db.as_ref()) else { return Vec::new() };
        let tints = db.building.tints;
        let turned: Vec<(usize, ClipEntity)> =
            area::turned(clip, 0, false, |p| flips_of(&self.world, &db.building, p)).into_iter().enumerate().collect();
        let (kept, ents, joints) = copy_joins(&self.world, db, &Nearby::empty(), turned, spot);
        let Some(g) = self.graphics.as_mut() else { return Vec::new() };
        let entities: Vec<ClipEntity> = kept.iter().map(|(_, e)| e.clone()).collect();
        let mut belts = crate::belts::Belts::default();
        add_copy_belts(&mut belts, &self.world, &entities, spot);
        let mut out: Vec<(SortKey, SpriteInstance)> = Vec::new();
        let world_joints = Joints::default();
        for ((index, e), ent) in kept.iter().zip(&ents) {
            let Some(proto) = self.world.entity_protos.get(&e.proto) else { continue };
            let (x, y) = copy_place(spot, e);
            let pos = [x as f64 / FIXED_ONE, y as f64 / FIXED_ONE];
            let taken = open.taken(Part::Entity, clip.numbers.get(*index).copied());
            // A thing taken out is drawn as a placed ghost is: the ghost tint, blended, with the ghost's edge wobble.
            let look = PreviewLook {
                tint: if taken { tints.ghost } else { [1.0; 4] },
                animated: false,
                marks: false,
                display: false,
                own_layers: true,
                ghost: taken,
            };
            let joins = Some((ent.joined, &joints));
            place_held_entity(
                g,
                &self.world,
                &world_joints,
                &mut belts,
                &mut out,
                0.0,
                &proto.name,
                pos,
                e.dir,
                e.exit,
                e.mirror,
                look,
                None,
                joins,
            );
        }
        for (i, tile) in clip.tiles.iter().enumerate() {
            let taken = open.taken(Part::Tile, clip.tile_numbers.get(i).copied());
            // The world draws no ghost floors, so a floor taken out keeps the ignorable tint.
            let tint = if taken { tints.ignorable } else { [1.0; 4] };
            let place = [
                (spot[0] + tile.x as f64 / FIXED_ONE).floor() as i64,
                (spot[1] + tile.y as f64 / FIXED_ONE).floor() as i64,
            ];
            g.place_floor_tile(&tile.name, place, tint, &mut out);
        }
        if let Some(thing) = hovered.and_then(|i| open.things.get(i)) {
            let b = thing.sel;
            let sel = [b[0] + spot[0], b[1] + spot[1], b[2] + spot[0], b[3] + spot[1]];
            g.place_cursor_box_kind(BoxKind::Regular, sel, 0, &mut out);
        }
        // The snap to grid frame and its spawn flag lie over everything, the flag a little right of and above the middle.
        if let Some([x1, y1, x2, y2]) = open.frame_tiles() {
            let cell = [spot[0] + x1, spot[1] + y1, spot[0] + x2, spot[1] + y2];
            g.place_snap_frame(cell, SNAP_FRAME_SUB, &mut out);
            let flag =
                [(cell[0] + cell[2]) / 2.0 + SPAWN_FLAG_OFFSET[0], (cell[1] + cell[3]) / 2.0 + SPAWN_FLAG_OFFSET[1]];
            g.place_spawn_flag(flag, SPAWN_FLAG_SUB, &mut out);
        }
        out.sort_by_key(|(k, _)| *k);
        let sprites: Vec<SpriteInstance> = out.iter().map(|(_, s)| *s).collect();
        preview_flags(&sprites)
    }

    /// The boxes of the drag in progress, drawn for what is in the view (`centre`, `half_extent`): the things its tool
    /// takes in the drag's area, each round its selection box, then the floor tiles it takes (see `drag_shapes`), with
    /// the picture the tool draws (the copy's green box, the not-allowed one for deconstruction). None without a drag
    /// or without build data.
    fn drag_boxes(&self, centre: DVec2, half_extent: DVec2) -> Option<(BoxKind, Vec<[f64; 4]>)> {
        let drag = self.area.drag_view()?;
        let building = building_of(self.graphics.as_ref())?;
        let view =
            [centre.x - half_extent.x, centre.y - half_extent.y, centre.x + half_extent.x, centre.y + half_extent.y];
        let picture = match drag.tool {
            Tool::Copy | Tool::Cut | Tool::Blueprint => BoxKind::Copy,
            Tool::Deconstruct | Tool::Upgrade | Tool::Book => BoxKind::NotAllowed,
        };
        // A planner from a slot may have its own filters or mappings, which the client doesn't know: no boxes for it.
        if !area::draws_boxes(drag.tool, self.area.slot) {
            return Some((picture, Vec::new()));
        }
        let boxes = match drag.tool {
            Tool::Upgrade => upgrade_shapes(&self.world, building, drag.rect, view, drag.kind),
            _ => drag_shapes(&self.world, building, &self.drawn_cars, drag.tool, drag.rect, view),
        };
        Some((picture, boxes))
    }

    /// What to draw for the chunks within `half_extent` (tiles) of `centre`: sprites in drawing
    /// order, boxes for entities without a picture, and how the frame is lit. `ticks`: the
    /// animation time (`animation_ticks`; offscreen, the world's tick).
    pub fn scene(
        &mut self,
        centre: DVec2,
        half_extent: DVec2,
        ticks: f64,
    ) -> (&[SpriteInstance], &[BoxInstance], Lighting) {
        let mut trace = self.hand_trace.take();
        self.boxes.clear();
        self.sorted.clear();
        self.ask_pole_wires();
        // The belt simulation runs at the animation clock; the lanes it asks to be read again go to
        // the bridge.
        let (tick, _) = belt_time(ticks);
        self.belt_sim.advance_to(tick);
        let keys = self.belt_sim.take_rereads();
        if !keys.is_empty() {
            log::debug!("bre: {} lanes to read again", keys.len());
            self.conn.send(Command::Reread { keys });
        }
        // Splitter sides whose alternation the client doesn't know yet: their hints are asked for.
        let sides = self.belt_sim.take_hint_asks();
        if !sides.is_empty() {
            log::debug!("bsx: {} splitter sides", sides.len());
            self.conn.send(Command::HintAsks { sides });
        }
        // The time of day, and how the frame is lit: with the night table's weight once the renderer
        // has the table, else greyed by the darkness.
        let (daytime, darkness) = lighting::sky_now(&self.world, self.daytime);
        let lut_weight = self
            .graphics
            .as_ref()
            .filter(|g| g.has_night_lut())
            .and_then(|g| g.db.as_ref())
            .and_then(|db| Some(db.daytime_lut.as_ref()?.weight(daytime)));
        let lighting = lighting::lighting(darkness, lut_weight);
        if let Some(g) = self.graphics.as_mut() {
            g.night = lighting.is_night();
        }
        // Movers and the player at the time they are drawn, from their motion tracks. The player's track
        // needs `self` mutably, so it is read before the world is borrowed.
        let player_pose = self.player_pose(ticks);
        let mt = mover_time(ticks, self.world.mover_period, self.glide_movers);
        let glide = self.glide_movers;
        let movers_tick = self.world.movers_tick as f64;
        let vehicle = self.world.player_state.vehicle;
        let mover_poses: Vec<(u32, u64, Pose, Option<MoverLook>)> = self
            .world
            .movers
            .iter()
            .map(|(u, m)| {
                let sent = Pose {
                    pos: [m.x as f64 / 256.0, m.y as f64 / 256.0],
                    orientation: m.orientation.map_or(0.0, |o| o as f64 / 1000.0),
                    distance: 0.0,
                    speed: 0.0,
                };
                let pose = match (glide, self.tracks.at(*u, if glide { mt } else { movers_tick })) {
                    // Offscreen: exactly where the last round put it (facing, distance and speed from its track).
                    (false, Some(t)) => Pose { pos: sent.pos, ..t },
                    // The vehicle the player drives goes with the player's predicted pose (the camera
                    // follows that), not behind the clock with the other movers.
                    (true, Some(t)) if vehicle == Some(*u) => match player_pose {
                        Some(p) => Pose { orientation: t.orientation, ..p },
                        None => t,
                    },
                    (_, Some(t)) => t,
                    (_, None) => sent,
                };
                let look =
                    look_of(self.graphics.as_ref(), &self.world.entity_protos, m.proto, &pose, mt, None, None, None);
                (m.proto, *u, pose, look.map(|l| MoverLook { unit: *u, ..l }))
            })
            .collect();
        // The cars as they are drawn, for picking them (see `pick`).
        self.drawn_cars = mover_poses
            .iter()
            .filter(|(proto, ..)| self.world.entity_protos.get(proto).is_some_and(|p| is_mover_type(&p.kind)))
            .map(|(_, unit, pose, _)| DrawnCar {
                unit: *unit,
                pos: pose.pos,
                orientation: (pose.orientation.rem_euclid(1.0) * 1000.0).round() as u32 % 1000,
            })
            .collect();
        // The controlled character's look, from its predicted pose. Its prototype is the one it's drawn with.
        let mut player_proto = None;
        // Facing the way the client walks while it asks to walk; else as the game says.
        let walk_facing = self.walk_predicted() && self.walk.asking();
        let player_look = player_pose.and_then(|pose| {
            let (&proto, ep) = self.world.entity_protos.iter().find(|(_, ep)| ep.kind == "character")?;
            let state = &self.world.player_state;
            let facing = match state.angle {
                _ if walk_facing => pose.orientation,
                Some(a) if state.walking => a,
                _ => self.world.player_dir as f64 / 16.0,
            };
            player_proto = Some(proto);
            let unit = self.world.player.map_or(0, |(u, _)| u);
            // The gun is up while the character shoots and for its keep times after the last shot.
            let keep = self.graphics.as_ref().and_then(|g| g.mover_anims(&ep.name));
            let gun = keep.and_then(|a| gun_pose(self.aim, state.shooting, ticks, a.keep_gun, a.keep_aim));
            look_of(
                self.graphics.as_ref(),
                &self.world.entity_protos,
                proto,
                &pose,
                ticks,
                Some(state),
                gun,
                Some(facing),
            )
            .map(|l| MoverLook { unit, ..l })
        });
        // The hand's entity's placement spots over the view, worked out before the world is borrowed.
        self.update_spots(centre, half_extent);
        let w = &self.world;
        let lo = ((centre - half_extent) / CHUNK_SIZE as f64).floor() - 1.0;
        let hi = ((centre + half_extent) / CHUNK_SIZE as f64).floor() + 1.0;
        // Belt-like things in reach, for belt pieces (one chunk more, for neighbours at the edge).
        self.belts.clear();
        self.ghost_belts.clear();
        self.joints.clear();
        // The graphics' database, for a ghost's pipe connections (its own field, so it borrows alongside `self.joints`).
        let db = self.graphics.as_ref().and_then(|g| g.db.as_ref());
        for cy in lo.y as i32 - 1..=hi.y as i32 + 1 {
            for cx in lo.x as i32 - 1..=hi.x as i32 + 1 {
                let Some(chunk) = w.chunks.get(&(cx, cy)) else { continue };
                for e in &chunk.entities {
                    // A ghost is no neighbour to a real belt, but it is to a ghost belt (which takes its shape).
                    let Some(p) = w.entity_protos.get(&e.ghost.unwrap_or(e.proto)) else { continue };
                    if e.ghost.is_none() {
                        self.belts.add(&p.kind, e.x, e.y, crate::belts::dir4(e.dir));
                    }
                    self.ghost_belts.add(&p.kind, e.x, e.y, crate::belts::dir4(e.dir));
                    // Pipes and walls, real or ghost, decide their neighbours' pieces.
                    self.joints.add_entity(e, &w.entity_protos, &w.states);
                    // A ghost's own pipe connections, where a real pipe's cover towards it is drawn (see `cover_ends`).
                    if e.ghost.is_some()
                        && let Some(boxes) = db.and_then(|db| db.fluid.by_name.get(&p.name))
                    {
                        let pos = [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE];
                        for c in boxes.conns.iter().filter(|c| !c.underground) {
                            let sort = body_sort(db.and_then(|db| db.entities.get(&p.name)), BeltShape::Straight);
                            self.joints.add_ghost_end(fluid::placed(c, pos, e.dir, e.mirror).0, sort);
                        }
                    }
                }
            }
        }
        // Poles in reach, for their copper wires: each pole's facing, and its wires between poles. With a
        // pole in the hand, the preview joins them, wired as the bridge's answer says (when the answer is
        // for its spot), and the supply areas are the preview's and the poles' in reach.
        // The database's borrow ends with `poles`, before the graphics are borrowed mutably.
        let hand = pole_preview(self.preview.as_ref(), self.graphics.as_ref());
        let (pole_dir, spans, areas) = {
            let db = self.graphics.as_ref().and_then(|g| g.db.as_ref());
            let mut poles = Vec::new();
            // The bool is true only for the preview's own pole (its area is the held one).
            let mut areas: Vec<(&str, [f64; 2], f64, bool)> = Vec::new();
            if let Some(db) = db {
                // The hand's pole: its building (name, quality, box) and its spot (1/256 tiles). A real pole on that
                // spot is replaced by it, or takes the spot (see `spot_pole`).
                let held = hand.and_then(|p| {
                    let proto = db.building.entities.get(&p.entity)?;
                    let rect = placement::placed_box(proto.collision_box, p.dir, p.pos);
                    let building = placement::OnSpot { name: &p.entity, quality: p.item.quality(), proto, rect };
                    Some((building, fixed_spot(p.pos)))
                });
                let mut taken = false;
                for cy in lo.y as i32 - 1..=hi.y as i32 + 1 {
                    for cx in lo.x as i32 - 1..=hi.x as i32 + 1 {
                        let Some(chunk) = w.chunks.get(&(cx, cy)) else { continue };
                        for e in &chunk.entities {
                            if e.unit == 0 || e.ghost.is_some() {
                                continue;
                            }
                            let Some(proto) = w.entity_protos.get(&e.proto) else { continue };
                            let pos = [e.x as f64 / 256.0, e.y as f64 / 256.0];
                            let on_spot = held
                                .as_ref()
                                .filter(|(_, spot)| db.poles.contains_key(&proto.name) && fixed_spot(pos) == *spot);
                            let verdict = on_spot.and_then(|(building, _)| {
                                let theirs = db.building.entities.get(&proto.name)?;
                                let there = placement::OnSpot {
                                    name: &proto.name,
                                    quality: e.quality.as_deref(),
                                    proto: theirs,
                                    rect: placement::placed_box(theirs.collision_box, e.dir, pos),
                                };
                                Some(spot_pole(building, &there))
                            });
                            match verdict {
                                // Replaced by the hand's pole: left out, with its areas and wires.
                                Some(SpotPole::Replaced) => continue,
                                Some(SpotPole::Taken) => taken = true,
                                Some(SpotPole::Free) | None => {}
                            }
                            if hand.is_some()
                                && let Some(supply) =
                                    highlight::pole_supply(w, &db.power, &proto.name, e.quality.as_deref())
                            {
                                areas.push((proto.name.as_str(), pos, supply, false));
                            }
                            let Some(ends) = db.poles.get(&proto.name) else { continue };
                            poles.push(wires::PoleAt { unit: e.unit, pos, ends, copper: &e.copper });
                        }
                    }
                }
                // A real pole of the held quality already on the preview's spot is drawn with its own areas and
                // wires: no preview.
                if let Some(p) = hand
                    && !taken
                {
                    let quality = p.item.quality();
                    if let Some(supply) = highlight::pole_supply(w, &db.power, &p.entity, quality) {
                        areas.push((p.entity.as_str(), p.pos, supply, true));
                    }
                    // The answer counts only for the preview's own item and spot (1/256 tiles).
                    let units = probe_units(self.pole_probe.as_ref(), &p.item, fixed_spot(p.pos));
                    if let (Some(ends), Some(units)) = (db.poles.get(&p.entity), units) {
                        poles.push(wires::PoleAt { unit: u64::MAX, pos: p.pos, ends, copper: units });
                    }
                }
            }
            let facing = wires::facings(&poles);
            let spans = wires::spans(&poles, &facing);
            let pole_dir: HashMap<u64, u8> =
                poles.iter().map(|p| (p.unit, wires::facing_dir16(facing[&p.unit], p.ends.ends.len()))).collect();
            (pole_dir, spans, areas)
        };
        // Lamps' darkness thresholds by prototype, read before the graphics are borrowed mutably.
        let lamps: HashMap<u32, (f32, f32)> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter(|(_, p)| p.kind == "lamp")
                    .filter_map(|(&id, p)| {
                        let lamp = db.entities.get(&p.name)?.lamp.as_ref()?;
                        Some((id, (lamp.darkness_on, lamp.darkness_off)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Machines with a working state, by prototype: their base speed, animation progress and
        // random-start flag.
        let machine_protos: HashMap<u32, (f32, f32, bool)> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| {
                        let working = db.entities.get(&p.name)?.working.as_ref()?;
                        Some((id, (working.base_speed, working.animation_progress, working.random_start)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Splitters' structure animations, by prototype.
        let splitter_protos: HashMap<u32, unleashed_assets::StructureAnim> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| Some((id, db.entities.get(&p.name)?.structure_anim?)))
                    .collect()
            })
            .unwrap_or_default();
        // Gates' opening speed and frame count, by prototype (only gates with an opening speed).
        let gate_protos: HashMap<u32, (f32, u32)> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| {
                        let g = db.entities.get(&p.name)?;
                        Some((id, (g.opening_speed?, g.gate_frames)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Entities' smoke sources, by prototype (the emitters are rebuilt each frame). Each source's
        // `rate` is puffs per tick, already worked out by the assets crate (`unleashed_assets::smoke`).
        let smoke_sources: HashMap<u32, Vec<SmokeSource>> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| {
                        let sources = db.entity_smoke.get(&p.name)?.clone();
                        Some((id, sources))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.emitters.clear();
        // Radars' dish speeds (turns per tick), by prototype.
        let radar_speeds: HashMap<u32, f32> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| {
                        let speed = db.entities.get(&p.name)?.rotation_speed?;
                        Some((id, speed))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Belts' animation rate and frame count, by prototype: transport belts, and the belts under
        // splitters, undergrounds and loaders.
        let belt_rates: HashMap<u32, (f32, u32)> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter_map(|(&id, p)| Some((id, belt_rate(db.entities.get(&p.name)?, &p.kind)?)))
                    .collect()
            })
            .unwrap_or_default();
        // Module items' looks by item id, for the machines' slots (a slot names its module by id).
        let module_items: HashMap<u32, ModuleLook> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.item_protos.iter().filter_map(|(&id, name)| Some((id, db.items.get(name)?.module.clone()?))).collect()
            })
            .unwrap_or_default();
        // Inserters' arm pictures and reach, by prototype (their hands are drawn from the events).
        // Debug counts of inserter hands this frame: drawn, with a replayed hand, holding something.
        let mut hand_counts = [0usize; 3];
        let arms: HashMap<u32, InserterArm> = self
            .graphics
            .as_ref()
            .and_then(|g| g.db.as_ref())
            .map(|db| {
                w.entity_protos
                    .iter()
                    .filter(|(_, p)| p.kind == "inserter")
                    .filter_map(|(&id, p)| Some((id, db.entities.get(&p.name)?.inserter.clone()?)))
                    .collect()
            })
            .unwrap_or_default();
        // One machine's module looks, filled per entity (cleared each time, so it's reused).
        let mut slot_looks: Vec<Option<ModuleLook>> = Vec::new();
        let belts = &self.belts;
        let ghost_belts = &self.ghost_belts;
        let joints = &self.joints;
        let hands = &self.hands;
        let arm_specs = &mut self.arm_specs;
        let machines = &mut self.machines;
        let splitter_clocks = &mut self.splitter_clocks;
        let gate_clocks = &mut self.gate_clocks;
        let belt_sim = &self.belt_sim;
        let (sim_tick, _) = belt_time(ticks);
        // The preview and ghost tints, read before the graphics are borrowed mutably.
        let tints: Option<PreviewTints> = building_of(self.graphics.as_ref()).map(|db| db.tints);
        // Ghosts in reach, as (prototype, entity): drawn tinted after the entities.
        let mut ghosts: Vec<(u32, &Entity)> = Vec::new();
        // Entities marked for deconstruction in reach, at their positions (1/256 tiles): ghosts too.
        let mut marks: Vec<(i64, i64)> = Vec::new();
        // Entities marked for an upgrade in reach (not also for deconstruction): their position, the target's
        // name and the target's quality (None: normal).
        let mut upgrades: Vec<(i64, i64, Option<&str>, Option<&str>)> = Vec::new();
        // The quality marks in Alt mode: each one's selection box, prototype name and quality (all in full colour,
        // ghosts too).
        let alt = self.alt_mode;
        let mut qmarks: Vec<([f64; 4], &str, &str)> = Vec::new();
        // The Alt-mode icons of the buildings and ghosts in reach that show any (see `alt_building`): drawn over the
        // buildings, in the `EntityInfo` layer.
        let mut alt_list: Vec<alt_icons::Building> = Vec::new();
        let mut alt_shown = 0usize;
        // The held preview's quality mark: its own selection box, prototype name, quality and the preview's tint. It
        // is drawn with the preview (see `place_preview_quality_mark`). A held mover has none.
        let mut preview_mark = None;
        let held_kind = match (&self.preview, building_of(self.graphics.as_ref())) {
            (Some(p), Some(db)) => db.entities.get(&p.entity).map(|b| b.kind.as_str()),
            _ => None,
        };
        if alt
            && let (Some(p), Some(t)) = (&self.preview, tints)
            && let Some(quality) = p.item.quality()
            && let Some(kind) = held_kind
            && !is_mover_type(kind)
            && let Some(proto) = w.entity_protos.values().find(|ep| ep.name == p.entity)
        {
            let sel = highlight::selection_at(proto.selection, p.dir, p.pos);
            preview_mark = Some((sel, quality, preview_look(p.verdict, p.ghost, &t).tint));
        }
        // Health bars in reach: each one's corner (the bottom left of its selection box), width and health ratio.
        let mut bars: Vec<((f64, f64), f64, f32)> = Vec::new();
        // The bars' colour thresholds, read before the graphics are borrowed.
        let health_thresholds = self.graphics.as_ref().and_then(|g| g.db.as_ref()).map(|db| db.health_thresholds);
        let mut graphics = self.graphics.as_mut().filter(|g| g.ready());
        // Decoratives in reach, at their tiles: they are on the ground pass (their render layer).
        if let Some(g) = graphics.as_mut() {
            for cy in lo.y as i32..=hi.y as i32 {
                for cx in lo.x as i32..=hi.x as i32 {
                    let Some(list) = w.decoratives.get(&(cx, cy)) else { continue };
                    for d in list {
                        let Some(name) = w.decorative_protos.get(&d.id).map(String::as_str) else { continue };
                        let tx = i64::from(cx) * i64::from(CHUNK_SIZE) + i64::from(d.x);
                        let ty = i64::from(cy) * i64::from(CHUNK_SIZE) + i64::from(d.y);
                        let (x, y, variation) = decorative_spot(tx, ty);
                        let placed = Placed {
                            name,
                            x,
                            y,
                            dir16: 0,
                            variation,
                            tree_colour: None,
                            amount: None,
                            belt_output: false,
                            splitter: false,
                            underground: false,
                            belt: BeltShape::Straight,
                            frame: 0,
                            lit: None,
                            machine: None,
                            status: None,
                            modules: &[],
                            orientation: None,
                            hand: None,
                            held_item: None,
                            mover: None,
                            tint: None,
                            layer: None,
                            ghost: false,
                            fluid: Fluid::None,
                            piece: None,
                            wall: WallExtras::default(),
                            heat_joined: None,
                            ghost_ends: &[],
                        };
                        g.place(&placed, &mut self.sorted);
                    }
                }
            }
        }
        // `unit`: the entity's unit number, for its state (0 for movers and the player).
        // `status` and `modules`: the bridge's machine status and the modules in its slots (None and
        // none for movers and the player).
        let mut draw = |proto: u32,
                        unit: u64,
                        x: i64,
                        y: i64,
                        dir16: u8,
                        lit: Option<LitLamp>,
                        machine: Option<MachineLook>,
                        status: Option<u8>,
                        modules: &[Option<ModuleLook>],
                        hand: Option<HandLook>,
                        held_item: Option<&str>,
                        looks: EntityLooks,
                        mover: Option<MoverLook>,
                        boxes: &mut Vec<BoxInstance>| {
            let Some(p) = w.entity_protos.get(&proto) else { return };
            let variation = looks.variation.unwrap_or_else(|| position_variation(x, y));
            // A working radar's dish turns with its work; idle, it keeps the north picture.
            let orientation = match (radar_speeds.get(&proto), machine) {
                (Some(&speed), Some(m)) if m.working() => Some(radar_orientation(m.ticks, speed)),
                _ => None,
            };
            // A cliff's own piece (from the bridge) replaces the joints, which cliffs don't have.
            let (piece, wall) = match looks.cliff {
                Some(c) => (Some(c), WallExtras::default()),
                None => joint_looks(&p.kind, x, y, dir16, looks.joined, joints),
            };
            let mut placed = Placed {
                name: &p.name,
                x,
                y,
                dir16,
                variation,
                tree_colour: looks.tree_colour,
                amount: looks.amount,
                belt_output: looks.belt_output,
                splitter: p.kind == "splitter",
                underground: p.kind == "underground-belt",
                belt: BeltShape::Straight,
                frame: 0,
                lit,
                machine,
                status,
                modules,
                orientation,
                hand,
                held_item,
                mover,
                tint: None,
                layer: None,
                ghost: false,
                fluid: looks.fluid,
                piece,
                wall,
                heat_joined: (p.kind == "reactor").then_some(looks.heat_joined),
                ghost_ends: looks.ghost_ends,
            };
            // Belts animate by the game tick, so every belt of a type is in step; a switched-off belt
            // (state 5) stands still. The caps below take the same frame.
            if let Some(&(rate, count)) = belt_rates.get(&proto)
                && w.states.get(&unit) != Some(&5)
            {
                placed.frame = belt_frame(rate, count, ticks);
            }
            let mut caps = [None, None];
            if p.kind == "transport-belt" {
                (placed, caps) = shape_belt(belts, placed);
            }
            if let Some(g) = graphics.as_mut() {
                for cap in caps.iter().flatten() {
                    g.place(cap, &mut self.sorted);
                }
                // A splitter's or underground's belt ends where nothing joins it, as a belt's does.
                for (lane, shape) in under_caps(belts, &p.kind, x, y, placed.dir16, placed.belt_output) {
                    g.place_under_cap(
                        &p.name,
                        lane,
                        placed.dir16,
                        shape,
                        placed.frame,
                        None,
                        false,
                        false,
                        &mut self.sorted,
                    );
                }
            }
            let drawn = graphics.as_mut().is_some_and(|g| g.place(&placed, &mut self.sorted));
            if !drawn && let Some(b) = entity_box(w, proto, x, y, dir16) {
                boxes.push(b);
            }
        };
        for cy in lo.y as i32..=hi.y as i32 {
            for cx in lo.x as i32..=hi.x as i32 {
                let Some(chunk) = w.chunks.get(&(cx, cy)) else { continue };
                for e in &chunk.entities {
                    if e.marked {
                        marks.push((e.x, e.y));
                    } else if let Some((target, quality)) = &e.upgrade {
                        let name = w.entity_protos.get(target).map(|p| p.name.as_str());
                        upgrades.push((e.x, e.y, name, quality.as_deref()));
                    }
                    // Alt mode: the quality mark of a building or ghost whose quality draws one (a mover has none).
                    if alt
                        && let Some(quality) = e.quality.as_deref()
                        && !(e.unit != 0 && w.movers.contains_key(&e.unit))
                        && let Some(proto) = w.entity_protos.get(&e.ghost.unwrap_or(e.proto))
                    {
                        qmarks.push((highlight::selection(e, proto), proto.name.as_str(), quality));
                    }
                    // Alt mode: the icons of a building or ghost that shows any (a mover shows none).
                    if alt
                        && !(e.unit != 0 && w.movers.contains_key(&e.unit))
                        && let Some(b) = alt_building(w, e)
                    {
                        alt_list.push(b);
                    }
                    // A damaged building (not a ghost, nor a mover, which is boxed where it is drawn) gets a bar.
                    if !w.health.is_empty()
                        && e.ghost.is_none()
                        && e.unit != 0
                        && !w.movers.contains_key(&e.unit)
                        && let Some(&ratio) = w.health.get(&e.unit)
                        && ratio < 1.0
                        && let Some(proto) = w.entity_protos.get(&e.proto)
                    {
                        let (corner, width) = health_bar::corner_and_width(highlight::selection(e, proto));
                        bars.push((corner, width, ratio));
                    }
                    if let Some(id) = e.ghost {
                        // A ghost is drawn tinted, after the entities (not with its own look).
                        ghosts.push((id, e));
                        continue;
                    }
                    if e.unit != 0 && w.movers.contains_key(&e.unit) {
                        continue; // drawn where the movers say it is now
                    }
                    let dir = pole_dir.get(&e.unit).copied().unwrap_or(e.dir);
                    let lit = lamps
                        .get(&e.proto)
                        .and_then(|&(on, off)| lighting::lamp_light(w, e.unit, e.lamp.as_ref(), darkness, on, off));
                    // A machine's look from its state, speed and clock.
                    let machine = match machine_protos.get(&e.proto) {
                        Some(&(base_speed, progress, random_start)) if e.unit != 0 => {
                            let state = w.states.get(&e.unit).copied().unwrap_or(0);
                            let speed = (w.speeds.get(&e.unit).copied().unwrap_or(base_speed) * progress) as f64;
                            Some(machines.look(e.unit, state, speed, random_start, ticks))
                        }
                        _ => match splitter_protos.get(&e.proto) {
                            // A splitter's structure runs while items move through it, and for its
                            // cooldown after; it holds its frame while they stand.
                            Some(anim) if e.unit != 0 => {
                                let runs = belt_sim
                                    .splitter_moved_at(e.unit)
                                    .is_some_and(|at| sim_tick <= at + u64::from(anim.cooldown));
                                let progress =
                                    splitter_clocks.advance(e.unit, runs, f64::from(anim.progress_per_tick), ticks);
                                Some(MachineLook { state: 0, progress, ticks: progress, fade: 0.0 })
                            }
                            // A gate's frame is how far it is open (its state from the bridge; closed without one).
                            _ => match gate_protos.get(&e.proto) {
                                Some(&(speed, frames)) if e.unit != 0 => {
                                    let state = w.states.get(&e.unit).copied().unwrap_or(0);
                                    let open = gate_clocks.open(e.unit, state, f64::from(speed), ticks);
                                    let progress = gate_frame(open, frames);
                                    Some(MachineLook { state: 0, progress, ticks: progress, fade: 0.0 })
                                }
                                _ => None,
                            },
                        },
                    };
                    // The bridge's status, and the module looks in the machine's slots (0 or an unknown id:
                    // an empty slot). Movers and the player have none.
                    let (status, modules): (Option<u8>, &[Option<ModuleLook>]) = if e.unit == 0 {
                        (None, &[])
                    } else {
                        let status = w.statuses.get(&e.unit).copied();
                        match w.modules.get(&e.unit) {
                            Some(ids) => {
                                slot_looks.clear();
                                slot_looks
                                    .extend(ids.iter().map(|id| module_items.get(id).filter(|_| *id != 0).cloned()));
                                (status, &slot_looks)
                            }
                            None => (status, &[]),
                        }
                    };
                    // An inserter's hand, from the events replayed so far, and the item it holds.
                    let (hand, held_item) = match arms.get(&e.proto) {
                        Some(arm) if e.unit != 0 => {
                            let spec = arm_spec([e.x as f64 / 256.0, e.y as f64 / 256.0], crate::belts::dir4(dir), arm);
                            let hand = hands.hand(e.unit, &spec, ticks);
                            if let (Some(t), Some(h)) = (trace.as_mut(), hand) {
                                t.frame(ticks, w.tick, e.unit, h.pos, h.lift);
                            }
                            arm_specs.insert(e.unit, spec);
                            let held = hand
                                .and_then(|h| h.held)
                                .and_then(|(id, _)| w.item_protos.get(&id))
                                .map(String::as_str);
                            hand_counts[0] += 1;
                            hand_counts[1] += hand.is_some() as usize;
                            hand_counts[2] += held.is_some() as usize;
                            (hand, held)
                        }
                        _ => (None, None),
                    };
                    // A pipe's cover towards a ghost is drawn with the ghost (see `cover_ends`).
                    let kind = w.entity_protos.get(&e.proto).map_or("", |p| p.kind.as_str());
                    let ghost_ends = if joints.has_ghost_ends() { cover_ends(e, kind, joints) } else { Vec::new() };
                    draw(
                        e.proto,
                        e.unit,
                        e.x,
                        e.y,
                        dir,
                        lit,
                        machine,
                        status,
                        modules,
                        hand,
                        held_item,
                        EntityLooks {
                            variation: e.variation,
                            tree_colour: e.tree_colour,
                            belt_output: e.belt_output,
                            amount: e.amount,
                            fluid: Fluid::World { joined: &e.fluid_joined, open: &e.fluid_open, mirror: e.mirror },
                            joined: e.joined,
                            heat_joined: e.heat_joined,
                            cliff: e.cliff,
                            ghost_ends: &ghost_ends,
                        },
                        None,
                        &mut self.boxes,
                    );
                    // A machine's smoke sources sit at its position. Only a working machine puffs; an idle
                    // one still has its emitters, so its plume starts at once when it starts working.
                    if let Some(sources) = smoke_sources.get(&e.proto)
                        && e.unit != 0
                        && let Some(&state) = w.states.get(&e.unit)
                    {
                        let pos = [e.x as f64 / 256.0, e.y as f64 / 256.0];
                        let dir4 = crate::belts::dir4(dir) as usize;
                        emitters_for(e.unit, pos, dir4, sources, state != 0, &mut self.emitters);
                    }
                }
            }
        }
        for (proto, _, pose, look) in &mover_poses {
            let x = (pose.pos[0] * 256.0).round() as i64;
            let y = (pose.pos[1] * 256.0).round() as i64;
            let dir16 = ((pose.orientation * 16.0).round() as u32 % 16) as u8;
            draw(*proto, 0, x, y, dir16, None, None, None, &[], None, None, EntityLooks::NONE, *look, &mut self.boxes);
        }
        // A damaged mover's bar: its drawn position and its prototype's selection box, unturned (measured: a
        // car's stays level whichever way it faces). Rolling stock's runs along it: not drawn yet.
        if !w.health.is_empty() {
            for (proto, unit, pose, _) in &mover_poses {
                let (Some(&ratio), Some(p)) = (w.health.get(unit), w.entity_protos.get(proto)) else { continue };
                if ratio >= 1.0 || ROLLING_STOCK.contains(&p.kind.as_str()) {
                    continue;
                }
                let [sx1, _, sx2, sy2] = p.selection.map(f64::from);
                bars.push(((pose.pos[0] + sx1, pose.pos[1] + sy2), sx2 - sx1, ratio));
            }
        }
        // The controlled character's own bar, while it is hurt: its selection box where it is drawn, as a
        // mover's bar is (not in a vehicle, which is drawn as a mover).
        if let Some(health) = w.player_state.health
            && let Some(pose) = player_pose
            && w.player_state.vehicle.is_none()
            && let Some(p) = w.entity_protos.values().find(|p| p.kind == "character")
        {
            let [sx1, sy1, sx2, sy2] = p.selection.map(f64::from);
            let [x, y] = pose.pos;
            let (corner, width) = health_bar::corner_and_width([x + sx1, y + sy1, x + sx2, y + sy2]);
            bars.push((corner, width, health));
        }
        // The controlled character, from its predicted pose (it isn't among the movers; in a vehicle it
        // is the vehicle's, drawn as a mover).
        if let Some((unit, _)) = w.player
            && !w.movers.contains_key(&unit)
            && w.player_state.vehicle.is_none()
            && let Some(pose) = player_pose
        {
            let x = (pose.pos[0] * 256.0).round() as i64;
            let y = (pose.pos[1] * 256.0).round() as i64;
            match w.entity_protos.iter().find(|(_, p)| p.kind == "character") {
                Some((&proto, _)) => draw(
                    proto,
                    0,
                    x,
                    y,
                    w.player_dir,
                    None,
                    None,
                    None,
                    &[],
                    None,
                    None,
                    EntityLooks::NONE,
                    player_look,
                    &mut self.boxes,
                ),
                None => self.boxes.push(make_box(x, y, [-0.3, -0.6, 0.3, 0.2], [1.0, 0.45, 0.0, 1.0])),
            }
        }
        // Ghosts: their entity's picture, tinted as ghosts (not animated).
        if let (Some(g), Some(tints)) = (graphics.as_mut(), tints) {
            for &(id, e) in &ghosts {
                let Some(p) = w.entity_protos.get(&id) else { continue };
                let (x, y, dir, belt_output) = (e.x, e.y, e.dir, e.belt_output);
                // Its pipe connections come from the bridge as a real entity's do (empty without them).
                let fluid = Fluid::World { joined: &e.fluid_joined, open: &e.fluid_open, mirror: e.mirror };
                let (piece, wall) = joint_looks(&p.kind, x, y, dir, e.joined, joints);
                let placed = Placed {
                    ghost: true,
                    fluid,
                    piece,
                    wall,
                    // A joined piece's picture is chosen by its place, as a real one's is.
                    variation: if piece.is_some() { position_variation(x, y) } else { 0 },
                    // A ghost reactor's connections are the bridge's, as a real one's are.
                    heat_joined: (p.kind == "reactor").then_some(e.heat_joined),
                    ..tinted(&p.name, &p.kind, x, y, dir, belt_output, tints.ghost, None)
                };
                let (placed, caps) =
                    if p.kind == "transport-belt" { shape_belt(ghost_belts, placed) } else { (placed, [None, None]) };
                for cap in caps.iter().flatten() {
                    g.place(cap, &mut self.sorted);
                }
                // A ghost splitter's or underground's belt is capped as a placed one is, in the ghost tint.
                for (lane, shape) in under_caps(ghost_belts, &p.kind, x, y, dir, belt_output) {
                    g.place_under_cap(&p.name, lane, dir, shape, 0, Some(tints.ghost), true, false, &mut self.sorted);
                }
                g.place(&placed, &mut self.sorted);
            }
        }
        // The marks for deconstruction, over the buildings, wires and ghosts (see `place_deconstruction_mark`).
        if let Some(g) = graphics.as_mut() {
            for (i, &(x, y)) in marks.iter().enumerate() {
                g.place_deconstruction_mark(x, y, u16::try_from(i).unwrap_or(u16::MAX), &mut self.sorted);
            }
            // The upgrade marks after them, then the quality marks (see `place_upgrade_mark`).
            for (j, &(x, y, target, quality)) in upgrades.iter().enumerate() {
                let sub = u16::try_from(marks.len() + j).unwrap_or(u16::MAX);
                g.place_upgrade_mark(x, y, target, quality, sub, &mut self.sorted);
            }
            for (k, &(sel, name, quality)) in qmarks.iter().enumerate() {
                let sub = u16::try_from(marks.len() + upgrades.len() + k).unwrap_or(u16::MAX);
                g.place_quality_mark(name, quality, sel, [1.0; 4], sub, &mut self.sorted);
            }
            // Alt mode's icons over the buildings (see `place_alt`); the count goes to the log below, for those in view.
            for b in &alt_list {
                let shown = g.place_alt(b, &mut self.sorted);
                if alt_icons::in_view(b.x, b.y, centre.to_array(), half_extent.to_array()) {
                    alt_shown += usize::from(shown);
                }
            }
        }
        if let Some(n) = self.alt_log.check(std::time::Instant::now(), alt, alt_shown) {
            log::info!("alt: {n} buildings with icons");
        }
        // The health bars, over the entities and the marks (see `place_health_bar`).
        if let (Some(g), Some(thresholds)) = (graphics.as_mut(), health_thresholds) {
            for (i, &(corner, width, ratio)) in bars.iter().enumerate() {
                let pips = health_bar::pips(width, ratio, thresholds);
                g.place_health_bar(corner, &pips, u16::try_from(i).unwrap_or(u16::MAX), &mut self.sorted);
            }
        }
        // Items on the belts, from the belt simulation at this frame's time. They're drawn after the
        // player and before the wires, on the ground pass (under the buildings' shadows).
        let (_, frac) = belt_time(ticks);
        self.item_scratch.clear();
        self.belt_sim.items(frac, &mut self.item_scratch);
        if let Some(g) = graphics.as_mut() {
            for item in &self.item_scratch {
                let [x, y] = item.pos;
                if (x - centre.x).abs() > half_extent.x + 1.0 || (y - centre.y).abs() > half_extent.y + 1.0 {
                    continue;
                }
                let Some(name) = w.item_protos.get(&item.item) else { continue };
                // A stack's items are drawn one above the other; each item's layers count up from its own key.
                let row = (y * 256.0) as i64;
                let column = (x * 256.0) as i64;
                for (s, dy) in stack_offsets(item.stack).enumerate() {
                    let key = (0, RenderLayer::Item, row, column, s as u16 * 8);
                    let variation = (item.uid % 16) as u32;
                    g.place_item(name, variation, (x, y + dy), key, &mut self.sorted);
                }
            }
        }
        // Items lying on the ground, from the bridge's latest update: drawn as belt items are, and with a shadow.
        if let Some(g) = graphics.as_mut() {
            for item in &w.ground_items {
                let [x, y] = [item.at[0] as f64 / FIXED_ONE, item.at[1] as f64 / FIXED_ONE];
                if (x - centre.x).abs() > half_extent.x + 0.5 || (y - centre.y).abs() > half_extent.y + 0.5 {
                    continue;
                }
                let Some(name) = w.item_protos.get(&item.item) else { continue };
                let variation = ground_variation(item.item, item.at);
                g.place_ground_item(name, variation, (x, y), &mut self.sorted);
            }
        }
        if hand_counts[0] > 0 && w.tick >= self.hand_log_tick + 60 {
            self.hand_log_tick = w.tick;
            log::debug!(
                "hands: {} inserters in view, {} replayed, {} holding (tick {}, at {ticks:.1})",
                hand_counts[0],
                hand_counts[1],
                hand_counts[2],
                w.tick
            );
        }
        // Clocks not looked at for a while belong to machines that are gone (or out of view).
        machines.forget_older(ticks - 600.0);
        splitter_clocks.forget_older(ticks - 600.0);
        gate_clocks.forget_older(ticks - 600.0);
        // The smoke simulation runs at the animation clock, like the belts; its puffs are drawn after
        // the entities (the database is read first, then the graphics are borrowed).
        // The shots and flying messages are taken here, so that without the data to draw them they are dropped.
        let shots = std::mem::take(&mut self.pending_shots);
        let flying = std::mem::take(&mut self.pending_flying);
        if let Some(g) = graphics.as_mut() {
            self.puff_scratch.clear();
            let (t, frac) = belt_time(ticks);
            if let Some(db) = g.db.as_ref() {
                self.smoke.follow_wind(w.wind.map(|(speed, orientation)| (speed as f64, orientation as f64)));
                // Shots fire from the character's drawn place (a mover's, else the player's), and the effects
                // start at the later of the message's tick and the clock, when live. Their puffs are made
                // before the smoke moves on.
                for (shot, sent) in &shots {
                    let from = if self.world.player.map(|(u, _)| u) == Some(shot.unit) {
                        player_pose.map(|p| p.pos)
                    } else {
                        mover_poses.iter().find(|m| m.1 == shot.unit).map(|m| m.2.pos)
                    };
                    let start = if glide { sent.max(ticks) } else { *sent };
                    self.effects.shot(shot, from, start, db, &mut self.particles, &mut self.smoke);
                }
                for (message, sent) in &flying {
                    self.effects.flying(message, *sent, glide, db);
                }
                // The effects run on the animation clock's whole tick, and their trails stop at the projectiles'.
                let projectile_tick = mover_time(ticks, PROJECTILE_LAG, glide).floor().max(0.0) as u64;
                // Flights go stale against the latest tick the game has sent, not the clock (which runs ahead of it).
                let received = self.world.tick;
                let clock = ticks.floor().max(0.0) as u64;
                self.effects.advance_to(clock, projectile_tick, received, db, &mut self.smoke);
                self.smoke.advance_to(t, &self.emitters, &db.smokes);
                self.smoke.puffs(frac, &db.smokes, &mut self.puff_scratch);
            }
            g.place_smoke(&self.puff_scratch, &mut self.sorted);
            // Movers' particles: made for each tick since the last frame (seeded by unit and tick, so
            // captures repeat), then simulated and drawn like the smoke.
            self.particle_scratch.clear();
            if let Some(db) = g.db.as_ref() {
                let from = match self.particle_tick {
                    Some(last) => last.max(t.saturating_sub(MAX_PARTICLE_TICKS)),
                    None => t,
                };
                // (unit, prototype, pose, facing, running frame shown)
                self.particle_entries.clear();
                for (proto, unit, pose, look) in &mover_poses {
                    let running = look.filter(|l| is_running(l.pose)).map(|l| l.frame.unwrap_or(0.0));
                    let facing = look.map_or(pose.orientation, |l| l.heading as f64 / 65536.0);
                    self.particle_entries.push((*unit, *proto, *pose, facing, running));
                }
                if let Some((unit, _)) = w.player
                    && !w.movers.contains_key(&unit)
                    && w.player_state.vehicle.is_none()
                    && let Some(((pose, look), proto)) = player_pose.zip(player_look).zip(player_proto)
                {
                    let running = is_running(look.pose).then(|| look.frame.unwrap_or(0.0));
                    self.particle_entries.push((unit, proto, pose, look.heading as f64 / 65536.0, running));
                }
                // Each mover's direction of travel, from where it was last seen to move from (a car in
                // reverse throws its dust backwards).
                let mut travel: Vec<Option<[f64; 2]>> = Vec::with_capacity(self.particle_entries.len());
                self.last_pos.retain(|u, _| self.particle_entries.iter().any(|e| e.0 == *u));
                for (unit, _, pose, _, _) in &self.particle_entries {
                    let kept = self.last_pos.get(unit).copied();
                    let dir = match kept {
                        Some((p, d)) => {
                            let (dx, dy) = (pose.pos[0] - p[0], pose.pos[1] - p[1]);
                            let len = dx.hypot(dy);
                            if len > 1e-4 {
                                self.last_pos.insert(*unit, (pose.pos, Some([dx / len, dy / len])));
                                Some([dx / len, dy / len])
                            } else {
                                d
                            }
                        }
                        None => {
                            self.last_pos.insert(*unit, (pose.pos, None));
                            None
                        }
                    };
                    travel.push(dir);
                }
                let tile_name =
                    |x: f64, y: f64| w.tile_at(x, y).and_then(|id| w.tile_protos.get(&id)).map(|t| &*t.name);
                // Cars and tanks: their tile's trigger every tick while moving. The frame's pose stands
                // in for each tick's (the tracks aren't read per tick). Each tick's particles are made
                // after the simulation reaches the tick before, so they have moved `t - s` ticks by `t`.
                for s in from + 1..=t {
                    self.particles.advance_to(s - 1, &db.particles);
                    for (e, dir) in self.particle_entries.iter().zip(&travel) {
                        let (unit, proto, pose, _, _) = e;
                        let Some(name) = w.entity_protos.get(proto).map(|p| &*p.name) else { continue };
                        let Some(m) = db.entity_movement.get(name) else { continue };
                        if m.track.is_empty() || pose.speed <= MOVING_SPEED {
                            continue;
                        }
                        let Some(tile) = tile_name(pose.pos[0], pose.pos[1]) else { continue };
                        let Some(trigger) = unleashed_assets::trigger_for(&m.track, tile) else { continue };
                        let a = pose.orientation * std::f64::consts::TAU;
                        let [dx, dy] = dir.unwrap_or([a.sin(), -a.cos()]);
                        let velocity = [dx * pose.speed, dy * pose.speed];
                        for (i, spawn) in trigger.spawns.iter().enumerate() {
                            self.particles.spawn(
                                SpawnAt {
                                    spawn,
                                    origin: pose.pos,
                                    orientation: pose.orientation,
                                    velocity,
                                    tile_tints: db.tile_particle_tints.get(tile).copied(),
                                    fixed: None,
                                    seed: particle_seed(*unit, s, i as u64),
                                },
                                &db.particles,
                            );
                        }
                    }
                }
                self.particles.advance_to(t, &db.particles);
                // Characters: when the running frame reaches a foot-down frame (once per frame).
                self.foot_seen.clear();
                for &(unit, proto, pose, facing, running) in &self.particle_entries {
                    let Some(name) = w.entity_protos.get(&proto).map(|p| &*p.name) else { continue };
                    let Some(m) = db.entity_movement.get(name) else { continue };
                    if m.footsteps.is_empty() && m.footprints.is_empty() {
                        continue;
                    }
                    let Some(anims) = db.entities.get(name).and_then(|e| e.mover.as_ref()) else { continue };
                    let frames = anims.running_frames();
                    let Some(shown) = running else { continue };
                    if frames == 0 {
                        continue;
                    }
                    self.foot_seen.insert(unit);
                    // The frame the picture shows, so the feet fall as it runs: down, for a row the game plays
                    // backwards (its frame is negative).
                    let backwards = shown < 0.0;
                    let now = ((shown.floor() as i64).rem_euclid(frames as i64) + 1) as u32;
                    let prev = self.foot_frames.insert(unit, now);
                    let Some(right) = foot_event(prev, now, frames, backwards, &m.left_frames, &m.right_frames) else {
                        continue;
                    };
                    let offset = if right { m.right_offset } else { m.left_offset };
                    let [dx, dy] = turned([offset[0] as f64, offset[1] as f64], facing);
                    let foot = [pose.pos[0] + dx, pose.pos[1] + dy];
                    let Some(tile) = tile_name(foot[0], foot[1]) else { continue };
                    if let Some(trigger) = unleashed_assets::trigger_for(&m.footsteps, tile) {
                        for (i, spawn) in trigger.spawns.iter().enumerate() {
                            self.particles.spawn(
                                SpawnAt {
                                    spawn,
                                    origin: foot,
                                    orientation: facing,
                                    velocity: [0.0; 2],
                                    tile_tints: db.tile_particle_tints.get(tile).copied(),
                                    fixed: None,
                                    seed: particle_seed(unit, t, 100 + i as u64),
                                },
                                &db.particles,
                            );
                        }
                    }
                    if let Some(particle) = unleashed_assets::footprint_for(&m.footprints, tile) {
                        let spawn = footprint_spawn(particle);
                        let variation = (facing * 8.0).round() as u32 % 8;
                        self.particles.spawn(
                            SpawnAt {
                                spawn: &spawn,
                                origin: foot,
                                orientation: facing,
                                velocity: [0.0; 2],
                                tile_tints: None,
                                fixed: Some((variation, right as u32)),
                                seed: particle_seed(unit, t, 200),
                            },
                            &db.particles,
                        );
                    }
                }
                // Characters not looked at this frame start afresh when they come back.
                self.foot_frames.retain(|u, _| self.foot_seen.contains(u));
                self.particle_tick = Some(t);
                self.particles.drawn(frac, &db.particles, &mut self.particle_scratch);
                // Explosions run on the clock; projectiles two ticks behind it, as their messages are drawn.
                self.explosion_scratch.clear();
                self.projectile_scratch.clear();
                let projectile_time = mover_time(ticks, PROJECTILE_LAG, glide);
                self.effects.drawn(
                    ticks,
                    projectile_time,
                    db,
                    &mut self.explosion_scratch,
                    &mut self.projectile_scratch,
                );
            }
            g.place_particles(&self.particle_scratch, &mut self.sorted);
            g.place_explosions(&self.explosion_scratch, &mut self.sorted);
            g.place_projectiles(&self.projectile_scratch, &mut self.sorted);
        }
        // While a build preview is shown, the hovered entity's marks and box aren't (the preview is).
        let hovered = if self.preview.is_some() { None } else { self.hovered };
        // The marks round the hovered entity, worked out before the graphics are borrowed.
        let marks = match (hovered, self.graphics.as_ref().and_then(|g| g.db.as_ref())) {
            (Some(h), Some(db)) => highlight::secondary(&self.world, &h, db),
            _ => Vec::new(),
        };
        // The farthest the preview's underground pairs (its gap's tint is the max tint at that distance).
        let reach = match (&self.preview, self.graphics.as_ref().and_then(|g| g.db.as_ref())) {
            (Some(p), Some(db)) => underground_reach(db, &p.entity),
            _ => None,
        };
        // The held pole's own area takes the preview's tint (see `areas` above).
        let held_tint = match (&self.preview, tints) {
            // Out of reach the held pole's area is drawn as any pole's: the too-far tint's colour is over 1.
            (Some(p), Some(_)) if p.verdict == Verdict::TooFar && !p.ghost => None,
            (Some(p), Some(t)) => Some(preview_look(p.verdict, p.ghost, &t).tint),
            _ => None,
        };
        // The ghosts a real build at the preview's spot would remove: each gets the not-allowed box, as the
        // game shows.
        let ghost_boxes: Vec<[f64; 4]> = match (&self.preview, building_of(self.graphics.as_ref())) {
            (Some(p), Some(db)) if !p.ghost && p.verdict != Verdict::TooFar => db
                .entities
                .get(&p.entity)
                .map(|proto| {
                    placement::ghosts_under(&self.world, db, &p.entity, proto, p.pos, p.dir)
                        .into_iter()
                        .filter_map(|e| {
                            let inner = self.world.entity_protos.get(&e.ghost?)?;
                            Some(highlight::selection(e, inner))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        // A held inserter boxes what it would take from and put into, as the game does.
        let inserter_boxes: Vec<[f64; 4]> = match (&self.preview, self.graphics.as_ref().and_then(|g| g.db.as_ref())) {
            (Some(p), Some(db)) => highlight::held_inserter_targets(&self.world, db, &p.entity, p.pos, p.dir),
            _ => Vec::new(),
        };
        // The drag's boxes, worked out before the graphics are borrowed.
        let drag_boxes = self.drag_boxes(centre, half_extent);
        // A thrown capsule in the hand shows its reach as a circle round the character (see `range_circle`).
        let capsule_reach = range_circle(self.playing, self.held_capsule(), player_pose.map(|p| p.pos));
        if let Some(g) = self.graphics.as_mut() {
            let wire_ends: Vec<WireEnds> =
                spans.iter().map(|s| WireEnds { a: s.a, b: s.b, shadow_a: s.shadow_a, shadow_b: s.shadow_b }).collect();
            g.place_wires(&wire_ends, &mut self.sorted);
            // The supply areas, with a pole in the hand (see `areas` above). The held pole's own area is
            // drawn in the preview's tint.
            for (sub, (entity, at, supply, held)) in areas.iter().enumerate() {
                let tint = if *held { held_tint } else { None };
                g.place_supply_area(entity, *at, *supply, tint, sub as u16, &mut self.sorted);
            }
            if let Some((centre, radius)) = capsule_reach
                && let Some(colour) = g.db.as_ref().map(|db| db.capsule_range_colour)
            {
                g.place_disc(centre, radius, colour, &mut self.sorted);
            }
            // The placement spots of the hand's entity: on the ground pass, under the belts and buildings.
            if let Some((name, _, _, spots)) = &self.spot_cache {
                g.place_spots(name, spots, &mut self.sorted);
            }
            // The floor brush: each tile under it in the tint of what the floor can do there.
            if let (Some(f), Some(t)) = (&self.floor, tints) {
                for (tile, verdict) in &f.tiles {
                    let tint = floor_tint(*verdict, f.ghost, &t);
                    g.place_floor_tile(&f.tile, *tile, tint, &mut self.sorted);
                }
            }
            // The build preview: the hand's entity at its spot, tinted by what the check said.
            if let (Some(p), Some(tints)) = (&self.preview, tints) {
                let look = preview_look(p.verdict, p.ghost, &tints);
                let x = (p.pos[0] * FIXED_ONE).round() as i64;
                let y = (p.pos[1] * FIXED_ONE).round() as i64;
                // The preview's kind from the build data. An underground belt that would pair with the
                // entrance just built shows as its exit; otherwise it shows an entrance.
                let kind = g.db.as_ref().and_then(|db| db.building.entities.get(&p.entity)).map(|b| b.kind.clone());
                let kind = kind.unwrap_or_default();
                let exit = kind == "underground-belt" && p.pair.is_some();
                place_held_entity(
                    g,
                    &self.world,
                    joints,
                    &mut self.ghost_belts,
                    &mut self.sorted,
                    ticks,
                    &p.entity,
                    p.pos,
                    p.dir,
                    exit,
                    self.hand.mirror,
                    look,
                    preview_mark,
                    None,
                );
                // An underground that would pair shows the gap to its partner, the partner's tile boxed.
                // The gap is the belt's (or pipe's) picture, turned the way the belt runs, and tinted
                // the max distance's tint at the max distance.
                if let (Some(k), Some(reach)) = (p.pair, reach) {
                    let belt = kind == "underground-belt";
                    let layer = g.db.as_ref().and_then(|db| {
                        if belt {
                            db.underground_sprite.get(&p.entity).cloned()
                        } else {
                            db.underground_pipe_line.clone()
                        }
                    });
                    let max_tint =
                        g.db.as_ref()
                            .map(|db| if belt { db.underground_belt_max_tint } else { db.underground_pipe_max_tint });
                    if let (Some(layer), Some(max_tint)) = (layer, max_tint) {
                        let from = [p.pos[0].floor() as i64, p.pos[1].floor() as i64];
                        // The partner lies behind the entrance, so the gap runs back from it.
                        let back = (dir4(p.dir) + 2) % 4;
                        let tint = if k == reach { max_tint } else { [1.0; 4] };
                        g.place_gap(&layer, from, back, dir4(p.dir), k, tint, &mut self.sorted);
                        let (sx, sy) = crate::belts::STEP[back as usize];
                        let (px, py) = ((from[0] + k as i64 * sx) as f64, (from[1] + k as i64 * sy) as f64);
                        g.place_cursor_box_kind(BoxKind::Pair, [px, py, px + 1.0, py + 1.0], 30, &mut self.sorted);
                    }
                }
                // An inserter also shows where it picks up and drops.
                if kind == "inserter" {
                    g.place_inserter_marks(&p.entity, x, y, p.dir, &mut self.sorted);
                    for (i, sel) in inserter_boxes.iter().enumerate() {
                        g.place_cursor_box_kind(BoxKind::Related, *sel, 10 + 4 * i as u16, &mut self.sorted);
                    }
                }
                // Where it is blocked, each tile of the footprint gets the game's collision mark.
                if look.marks {
                    for (sub, tile) in p.blocked.iter().enumerate() {
                        g.place_collision_mark(*tile, sub as u16, &mut self.sorted);
                    }
                }
                // Round each ghost the build would remove, the game's not-allowed box.
                for (i, b) in ghost_boxes.iter().enumerate() {
                    g.place_cursor_box_kind(BoxKind::NotAllowed, *b, 40 + 4 * i as u16, &mut self.sorted);
                }
            }
            // The held copy: each of its entities at the cursor's spot, drawn as the build preview is. The copy is
            // worked out once a frame, before the graphics are borrowed for the drawing.
            let view = [
                centre.x - half_extent.x - COPY_VIEW_MARGIN,
                centre.y - half_extent.y - COPY_VIEW_MARGIN,
                centre.x + half_extent.x + COPY_VIEW_MARGIN,
                centre.y + half_extent.y + COPY_VIEW_MARGIN,
            ];
            let copy = match (self.copy_at, tints, self.area.held_clip(), self.area.footprint()) {
                (Some(at), Some(t), Some(clip), Some(footprint))
                    if matches!(self.area.held, Some(Held::Clip | Held::Blueprint)) =>
                {
                    let turn = self.area.turn();
                    self.area.spot(at).and_then(|spot| {
                        g.db.as_ref()
                            .map(|d| {
                                copy_pieces(&self.world, d, clip, turn.dir, turn.mirror, (spot, footprint), &t, view)
                            })
                            .map(|draw| (spot, draw))
                    })
                }
                _ => None,
            };
            if let Some((spot, draw)) = copy {
                // The belts go in first, so that each joins the others as well as the world's.
                add_copy_belts(&mut self.ghost_belts, &self.world, &draw.entities, spot);
                for (i, e) in draw.entities.iter().enumerate() {
                    let Some(proto) = self.world.entity_protos.get(&e.proto) else { continue };
                    let (x, y) = copy_place(spot, e);
                    let pos = [x as f64 / FIXED_ONE, y as f64 / FIXED_ONE];
                    // Out of view, the entity is neither checked nor drawn (its joins still count, see `copy_pieces`).
                    let Some(look) = draw.looks[i] else { continue };
                    // A quality mark as the held item's is, in Alt mode, on everything but movers.
                    let mark = e
                        .quality
                        .as_deref()
                        .filter(|_| alt && !is_mover_type(&proto.kind))
                        .map(|quality| (highlight::selection_at(proto.selection, e.dir, pos), quality, look.tint));
                    place_held_entity(
                        g,
                        &self.world,
                        joints,
                        &mut self.ghost_belts,
                        &mut self.sorted,
                        ticks,
                        &proto.name,
                        pos,
                        e.dir,
                        e.exit,
                        e.mirror,
                        look,
                        mark,
                        Some((draw.joined[i], &draw.joints)),
                    );
                }
                // A blueprint with an absolute grid has its grid cell drawn round the copy (a relative one has none).
                let frame = self
                    .area
                    .held_clip()
                    .filter(|c| c.grid.as_ref().is_some_and(|grid| grid.absolute))
                    .and_then(|c| area::frame(c, self.area.turn()));
                if let Some([x1, y1, x2, y2]) = frame {
                    let cell = [spot[0] + x1, spot[1] + y1, spot[0] + x2, spot[1] + y2];
                    g.place_snap_frame(cell, SNAP_FRAME_SUB, &mut self.sorted);
                }
            }
            // A drag's boxes: the things its tool takes, each round its selection box (none while a tool is held
            // without a drag, and the hover is off then).
            if let Some((picture, boxes)) = &drag_boxes {
                for (i, b) in boxes.iter().enumerate() {
                    g.place_cursor_box_kind(*picture, *b, 4 * i as u16, &mut self.sorted);
                }
            }
            if let Some(h) = hovered {
                // The secondary marks first (boxes from 10, arrows from 200), then the hovered
                // entity's own box (sub 0).
                let (mut boxes, mut arrows) = (0u16, 0u16);
                for mark in &marks {
                    match *mark {
                        highlight::Mark::Box { sel, power } => {
                            let kind = if power { BoxKind::Power } else { BoxKind::Related };
                            g.place_cursor_box_kind(kind, sel, 10 + 4 * boxes, &mut self.sorted);
                            boxes += 1;
                        }
                        highlight::Mark::Arrows { pickup, drop } => {
                            g.place_indication(pickup, drop, [0.0, 0.0], 1.0, 200 + 2 * arrows, &mut self.sorted);
                            arrows += 1;
                        }
                    }
                }
                g.place_cursor_box_kind(BoxKind::Regular, h.sel, 0, &mut self.sorted);
            }
            g.flush();
        }
        self.sorted.sort_by_key(|(k, _)| *k);
        self.sprites.clear();
        self.sprites.extend(self.sorted.iter().map(|(_, s)| *s));
        if let Some(t) = trace.as_mut() {
            t.flush();
        }
        self.hand_trace = trace;
        (&self.sprites, &self.boxes, lighting)
    }
}

/// The range circle of a thrown capsule in the hand: its centre (the character's drawn position `me`) and radius
/// (the capsule's range, tiles). None unless playing with a character and a capsule that is thrown (not used on
/// the character) and has a range, e.g. a fish has none.
fn range_circle(playing: bool, capsule: Option<CapsuleLook>, me: Option<[f64; 2]>) -> Option<([f64; 2], f64)> {
    if !playing {
        return None;
    }
    let capsule = capsule?;
    if capsule.on_self || capsule.range <= 0.0 {
        return None;
    }
    Some((me?, capsule.range))
}

/// Whether a mover's pose is a walk: running, with a gun or mirrored (see `unleashed_assets::pose`).
fn is_running(pose_id: u8) -> bool {
    matches!(pose_id, pose::RUNNING | pose::RUNNING_GUN | pose::RUNNING_GUN_MIRRORED)
}

/// The look of the mover (or the player) of prototype `proto` at `pose`, from its prototype's animations.
/// `gun`: the character's gun (see `gun_pose`), None for other movers. None without graphics, or for a
/// prototype with no animations.
#[allow(clippy::too_many_arguments)]
fn look_of(
    graphics: Option<&Graphics>,
    protos: &HashMap<u32, EntityProto>,
    proto: u32,
    pose: &Pose,
    ticks: f64,
    state: Option<&PlayerState>,
    gun: Option<GunPose>,
    facing: Option<f64>,
) -> Option<MoverLook> {
    let anims = graphics?.mover_anims(&protos.get(&proto)?.name)?;
    Some(mover_look(anims.kind, anims.distance_per_frame, anims.gun_directions(), pose, ticks, state, gun, facing))
}

/// The build data of the graphics database, when it is loaded.
fn building_of(graphics: Option<&Graphics>) -> Option<&BuildDb> {
    graphics?.db.as_ref().map(|db| &db.building)
}

/// The things a drag over `area` (`[x1, y1, x2, y2]` tiles) may take, as `area::boxes` needs them: the entities and
/// ghosts of the chunks the area touches and one chunk more on each side, then the cars and rolling stock drawn last
/// frame (`cars`). Looks up the chunks it needs when the area covers fewer than the loaded ones, else walks the loaded
/// chunks.
pub fn drag_things<'w>(world: &'w World, building: &BuildDb, cars: &[DrawnCar], area: [f64; 4]) -> Vec<Thing<'w>> {
    let mut things = Vec::new();
    for key in drag_chunks(world, area) {
        let Some(chunk) = world.chunks.get(&key) else { continue };
        for e in &chunk.entities {
            let Some(proto) = world.entity_protos.get(&e.proto) else { continue };
            // A tile ghost is a floor (see `drag_floors`), not a thing.
            if proto.kind == TILE_GHOST {
                continue;
            }
            let Some(sel) = pick::static_sel(world, e) else { continue };
            let build = building.entities.get(&proto.name);
            things.push(Thing {
                sel,
                kind: &proto.kind,
                player_made: build.is_some_and(|b| b.player_made),
                ghost: e.ghost.is_some(),
                minable: build.is_some_and(|b| b.minable),
            });
        }
    }
    for car in cars {
        let Some(mover) = world.movers.get(&car.unit) else { continue };
        let Some(proto) = world.entity_protos.get(&mover.proto) else { continue };
        let sel = pick::car_box(proto.selection.map(f64::from), car.pos, car.orientation);
        let build = building.entities.get(&proto.name);
        things.push(Thing {
            sel,
            kind: &proto.kind,
            player_made: build.is_some_and(|b| b.player_made),
            ghost: false,
            minable: build.is_some_and(|b| b.minable),
        });
    }
    things
}

/// The entity prototype kind of a floor's ghost: a tile ghost is an entity of this kind, not a thing a drag takes.
const TILE_GHOST: &str = "tile-ghost";

/// The chunks a drag over `area` looks at: those it touches and one more on each side, sorted. Looks up the chunks it
/// needs when the area covers fewer than the loaded ones, else walks the loaded chunks.
fn drag_chunks(world: &World, area: [f64; 4]) -> Vec<(i32, i32)> {
    let size = CHUNK_SIZE as f64;
    let (cx1, cy1) = ((area[0] / size).floor() as i32 - 1, (area[1] / size).floor() as i32 - 1);
    let (cx2, cy2) = ((area[2] / size).floor() as i32 + 1, (area[3] / size).floor() as i32 + 1);
    let count = (i64::from(cx2) - i64::from(cx1) + 1).saturating_mul(i64::from(cy2) - i64::from(cy1) + 1);
    let mut keys: Vec<(i32, i32)> = if count <= world.chunks.len() as i64 {
        (cx1..=cx2)
            .flat_map(|cx| (cy1..=cy2).map(move |cy| (cx, cy)))
            .filter(|k| world.chunks.contains_key(k))
            .collect()
    } else {
        world
            .chunks
            .keys()
            .copied()
            .filter(|&(cx, cy)| (cx1..=cx2).contains(&cx) && (cy1..=cy2).contains(&cy))
            .collect()
    };
    // Sorted, so the boxes come in the same order each time.
    keys.sort_unstable();
    keys
}

/// The boxes of a drag over `area`, drawn for what is in `view` (both `[x1, y1, x2, y2]` tiles): the things its tool
/// takes in the area and the view, the entities and cars, then the floor tiles it takes in both (see `drag_floors`).
/// A floor is left out when an entity is taken anywhere in the area, in view or not. At most `area::MAX_BOXES`.
fn drag_shapes(
    world: &World,
    building: &BuildDb,
    cars: &[DrawnCar],
    tool: Tool,
    area: [f64; 4],
    view: [f64; 4],
) -> Vec<[f64; 4]> {
    let things = drag_things(world, building, cars, area);
    let entity_taken = things
        .iter()
        .any(|t| area::takes(tool, t.kind, t.player_made, t.ghost, t.minable) && area::inside(t.sel, area));
    let shown: Vec<Thing> = things.into_iter().filter(|t| area::inside(t.sel, view)).collect();
    let mut boxes = area::boxes(tool, area, &shown);
    let floors = drag_floors(world, building, area, view);
    boxes.extend(area::floor_boxes(tool, area, &floors, entity_taken));
    boxes.truncate(area::MAX_BOXES);
    boxes
}

/// The boxes of an upgrade drag over `area`, drawn for what is in `view` (both `[x1, y1, x2, y2]` tiles): the player's
/// entities and ghosts the drag's kind takes. A plain drag takes those that have a `next_upgrade` (the keys of
/// `building.upgrades`), a downgrade those that are some entity's `next_upgrade` (its values), and Shift those marked
/// for upgrade. No floors. At most `area::MAX_BOXES`.
fn upgrade_shapes(
    world: &World,
    building: &BuildDb,
    area: [f64; 4],
    view: [f64; 4],
    kind: area::DragKind,
) -> Vec<[f64; 4]> {
    let targets: HashSet<&str> = building.upgrades.values().map(String::as_str).collect();
    let mut boxes = Vec::new();
    for key in drag_chunks(world, area) {
        let Some(chunk) = world.chunks.get(&key) else { continue };
        for e in &chunk.entities {
            let Some(proto) = world.entity_protos.get(&e.ghost.unwrap_or(e.proto)) else { continue };
            if proto.kind == TILE_GHOST {
                continue;
            }
            let name = proto.name.as_str();
            if !building.entities.get(name).is_some_and(|b| b.player_made) {
                continue;
            }
            let takes = match kind {
                area::DragKind::Plain => building.upgrades.contains_key(name),
                area::DragKind::Reverse => targets.contains(name),
                area::DragKind::Shift => e.upgrade.is_some(),
            };
            if !takes {
                continue;
            }
            let Some(sel) = pick::static_sel(world, e) else { continue };
            if area::inside(sel, area) && area::inside(sel, view) {
                boxes.push(sel);
            }
            if boxes.len() >= area::MAX_BOXES {
                return boxes;
            }
        }
    }
    boxes
}

/// The floor tiles in a drag's area that are also in its view, as `area::floor_boxes` needs them. Only the chunks
/// where the area and the view meet are looked at, and each tile is tested against the area and the view: nothing when
/// they don't meet. The laid tiles are those whose name is a floor the player can mine (see `BuildDb::floors`); the
/// tile ghosts are the entities of the kind `tile-ghost`, at the tile their position is in.
fn drag_floors(world: &World, building: &BuildDb, area: [f64; 4], view: [f64; 4]) -> Vec<Floor> {
    let Some(shown) = area::common(area, view) else { return Vec::new() };
    let size = CHUNK_SIZE as i64;
    let in_both = |tile: [i64; 2]| {
        let square = [tile[0] as f64, tile[1] as f64, tile[0] as f64 + 1.0, tile[1] as f64 + 1.0];
        area::inside(square, area) && area::inside(square, view)
    };
    let mut floors = Vec::new();
    for key in drag_chunks(world, shown) {
        let Some(chunk) = world.chunks.get(&key) else { continue };
        for (i, &id) in chunk.tiles.iter().enumerate() {
            let tile = [key.0 as i64 * size + i as i64 % size, key.1 as i64 * size + i as i64 / size];
            if !in_both(tile) {
                continue;
            }
            let Some(name) = world.tile_protos.get(&id).map(|t| &t.name) else { continue };
            if let Some(&in_blueprint) = building.floors.get(name) {
                floors.push(Floor { tile, ghost: false, minable: true, in_blueprint });
            }
        }
        for e in &chunk.entities {
            if world.entity_protos.get(&e.proto).is_some_and(|p| p.kind == TILE_GHOST) {
                let tile = [e.x.div_euclid(256), e.y.div_euclid(256)];
                if in_both(tile) {
                    floors.push(Floor { tile, ghost: true, minable: true, in_blueprint: true });
                }
            }
        }
    }
    floors
}

/// The preview when it builds an electric pole (by its entity's type), else None.
fn pole_preview<'a>(preview: Option<&'a Preview>, graphics: Option<&Graphics>) -> Option<&'a Preview> {
    let p = preview?;
    let db = building_of(graphics)?;
    (db.entities.get(&p.entity)?.kind == "electric-pole").then_some(p)
}

/// A spot (tiles) as the bridge's 1/256 tile fixed point.
fn fixed_spot(pos: [f64; 2]) -> [i64; 2] {
    [(pos[0] * FIXED_ONE).round() as i64, (pos[1] * FIXED_ONE).round() as i64]
}

/// Whether a pole question must be asked now: none was asked for this item and spot, or the last one was
/// `POLE_ASK_FRAMES` or more frames ago. `asked`: the last question (item, spot, frame).
fn ask_due(asked: Option<&(ItemId, [i64; 2], u64)>, item: &ItemId, spot: [i64; 2], frame: u64) -> bool {
    match asked {
        Some((a_item, a_spot, at)) => a_item != item || *a_spot != spot || frame - at >= POLE_ASK_FRAMES,
        None => true,
    }
}

/// The units of the answer, when it is for this item at this spot (an answer for another item or spot
/// draws nothing).
fn probe_units<'a>(
    probe: Option<&'a (ItemId, [i64; 2], Vec<u64>)>,
    item: &ItemId,
    spot: [i64; 2],
) -> Option<&'a [u64]> {
    let (p_item, p_spot, units) = probe?;
    (p_item == item && *p_spot == spot).then_some(units.as_slice())
}

/// What a real pole on the hand's spot does to the hand's pole there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpotPole {
    /// Nothing: the hand's pole is drawn there as usual.
    Free,
    /// A pole alike the hand's (the same name and quality): the hand's pole is not drawn there, the real one keeps its
    /// areas and wires.
    Taken,
    /// A pole the hand's pole replaces (another name or quality, in its group and inside its box): the hand's pole
    /// stands there instead, so the real one is left out.
    Replaced,
}

/// What the pole `other` on the hand's spot does, against the held pole `held`, by the placement rules: `Taken` when
/// it is alike, `Replaced` when the held one replaces it (`placement::replaced_by`), else `Free`. The same rules as the
/// build's check, so a pole the build would replace is left out whatever its name.
fn spot_pole(held: &placement::OnSpot, other: &placement::OnSpot) -> SpotPole {
    if placement::alike(held, other) {
        SpotPole::Taken
    } else if placement::replaced_by(held, other) {
        SpotPole::Replaced
    } else {
        SpotPole::Free
    }
}

/// The farthest an underground named `name` pairs, in tiles: a belt's max distance, or a pipe-to-ground's
/// underground reach from its fluid box. None for other names.
fn underground_reach(db: &GraphicsDb, name: &str) -> Option<u32> {
    match db.building.entities.get(name)?.kind.as_str() {
        "underground-belt" => Some(db.building.entities.get(name)?.max_distance),
        "pipe-to-ground" => {
            db.fluid.by_name.get(name)?.conns.iter().filter(|c| c.underground).map(|c| c.max_underground).max()
        }
        _ => None,
    }
}

/// The undergrounds whose prototype id is in `ids` (a ghost by the id it stands for) on the chunks that
/// cover the tiles `lo..=hi`, by tile: (is exit, dir 0..3). A real one on a tile wins over a ghost there.
fn undergrounds_in(
    chunks: &HashMap<(i32, i32), Chunk>,
    ids: &[u32],
    lo: [i64; 2],
    hi: [i64; 2],
) -> HashMap<[i64; 2], (bool, u8)> {
    let size = CHUNK_SIZE as i64;
    let mut found: HashMap<[i64; 2], (bool, u8)> = HashMap::new();
    for cx in lo[0].div_euclid(size)..=hi[0].div_euclid(size) {
        for cy in lo[1].div_euclid(size)..=hi[1].div_euclid(size) {
            let Some(chunk) = chunks.get(&(cx as i32, cy as i32)) else { continue };
            // Real entities go in after the ghosts, so they replace one on the same tile.
            let mut entities: Vec<&Entity> = chunk.entities.iter().collect();
            entities.sort_by_key(|e| e.ghost.is_none());
            for e in entities {
                if !ids.contains(&e.ghost.unwrap_or(e.proto)) {
                    continue;
                }
                let at = [(e.x as f64 / FIXED_ONE).floor() as i64, (e.y as f64 / FIXED_ONE).floor() as i64];
                if at[0] < lo[0] || at[0] > hi[0] || at[1] < lo[1] || at[1] > hi[1] {
                    continue;
                }
                if e.ghost.is_some() {
                    found.entry(at).or_insert((e.belt_output, dir4(e.dir)));
                } else {
                    found.insert(at, (e.belt_output, dir4(e.dir)));
                }
            }
        }
    }
    found
}

/// The direction (0..3) of a ghost transport belt or underground belt on `tile`, if there is one.
fn ghost_belt_in(
    chunks: &HashMap<(i32, i32), Chunk>,
    protos: &HashMap<u32, EntityProto>,
    tile: [i64; 2],
) -> Option<u8> {
    let size = CHUNK_SIZE as i64;
    let chunk = chunks.get(&(tile[0].div_euclid(size) as i32, tile[1].div_euclid(size) as i32))?;
    chunk.entities.iter().find_map(|e| {
        let id = e.ghost?;
        let p = protos.get(&id)?;
        if p.kind != "transport-belt" && p.kind != "underground-belt" {
            return None;
        }
        let at = [(e.x as f64 / FIXED_ONE).floor() as i64, (e.y as f64 / FIXED_ONE).floor() as i64];
        (at == tile).then(|| dir4(e.dir))
    })
}

/// The entity a paste takes its settings from: `source`, with the place it has in `world.movers` when it is a mover (a car
/// moves). None when `source` is `target` itself (the same entity, see `same_entity`).
pub fn paste_source(world: &World, source: Target, target: Target) -> Option<Target> {
    if same_entity(&source, &target) {
        return None;
    }
    Some(match world.movers.get(&source.unit) {
        Some(mover) => Target { x: mover.x, y: mover.y, ..source },
        None => source,
    })
}

/// The prototype of the car (kind `car`) that the mover `unit` is, None for any other mover or unit.
fn car_proto(world: &World, unit: u64) -> Option<&EntityProto> {
    let mover = world.movers.get(&unit)?;
    world.entity_protos.get(&mover.proto).filter(|p| p.kind == "car")
}

/// What Alt mode shows of entity `e`, as `alt_icons` plans it: its view, and for a building its chest, tank or
/// machine contents and the rows of its inventories. None when it has none of these, so nothing more is read for it.
/// A ghost has a view only.
fn alt_building<'a>(w: &'a World, e: &'a Entity) -> Option<alt_icons::Building<'a>> {
    let view = e.view.as_deref();
    let (chest, fluid, machine) = match e.ghost {
        None if e.unit != 0 => (w.alt.chests.get(&e.unit), w.alt.fluids.get(&e.unit), w.alt.machines.get(&e.unit)),
        _ => (None, None, None),
    };
    if view.is_none() && chest.is_none() && fluid.is_none() && machine.is_none() {
        return None;
    }
    let proto = w.entity_protos.get(&e.ghost.unwrap_or(e.proto))?;
    let rows = match machine {
        Some(_) => w.alt_rows.get(&e.proto).map_or(&[][..], Vec::as_slice),
        None => &[][..],
    };
    Some(alt_icons::Building {
        x: e.x,
        y: e.y,
        name: proto.name.as_str(),
        dir: e.dir,
        sel: highlight::selection(e, proto),
        view,
        chest: chest.map_or(&[][..], Vec::as_slice),
        fluid: fluid.map(String::as_str),
        machine,
        rows,
    })
}

/// The entity a hovered target is: its prototype's name, facing and quality (None: normal), found by
/// `find_hovered`. A ghost is the entity it stands for, in its own quality. A car is its prototype's name,
/// facing north, and normal.
fn target_entity(world: &World, t: &Target) -> Option<(String, u8, Option<String>)> {
    if let Some(car) = car_proto(world, t.unit) {
        return Some((car.name.clone(), 0, None));
    }
    let (e, _) = highlight::find_hovered(world, t)?;
    let proto = world.entity_protos.get(&e.ghost.unwrap_or(e.proto))?;
    Some((proto.name.clone(), e.dir, e.quality.clone()))
}

/// The slots a hand stack can be in now: the character's main inventory and trash, and the chest of the world's screen
/// (none when the screen has no chest). A machine's screen gives its joined slots instead (see `Slots::machine`).
pub fn slots_of(world: &World) -> Slots<'_> {
    let machine = world.screen.as_ref().is_some_and(|s| {
        world.entity_protos.get(&s.proto).is_some_and(|p| crate::machine::Kind::of(&p.kind).is_some())
    });
    let chest = match &world.screen {
        Some(_) if machine => world.screen_slots.as_slice(),
        screen => screen.as_ref().and_then(crate::chest::chest_slots).unwrap_or(&[]),
    };
    Slots { main: &world.main_slots, trash: &world.trash_slots, chest, machine }
}

/// Whether the entity under `t` is something built, or a corpse with items, as far as its type says: not for
/// what grows or lies on the map, nor for a ghost. A car is built. A fast transfer drag and a paste pass over those.
fn is_building(world: &World, t: &Target) -> bool {
    if car_proto(world, t.unit).is_some() {
        return true;
    }
    highlight::find_hovered(world, t).is_some_and(|(e, proto)| {
        // (A dead character's corpse does hold items: its type is `character-corpse`.)
        let without =
            ["resource", "tree", "plant", "simple-entity", "cliff", "fish", "corpse", "rail-remnants", "tile-ghost"];
        e.ghost.is_none() && !without.contains(&proto.kind.as_str())
    })
}

/// The `build` command for `p`: the hand's item at the preview's spot (1/256 tile), facing `p.dir`.
/// `mirror` only when the hand is flipped and the entity mirrors. A ghost takes nothing from the
/// slots; a built entity takes its item from the first slot holding it.
fn build_json_of(p: &Preview, hand: &Hand, mirrors: bool, slots: &[Slot], super_forced: bool) -> Command {
    Command::Build {
        item: p.item.name().to_string(),
        quality: p.item.quality().map(String::from),
        x: (p.pos[0] * FIXED_ONE).round() as i64,
        y: (p.pos[1] * FIXED_ONE).round() as i64,
        dir: p.dir,
        ghost: p.ghost,
        super_forced,
        mirror: hand.mirror && mirrors,
        slot: if p.ghost { None } else { crate::hand::slot_of(hand, slots, &p.item) },
        replace_exit: None,
        exit: None,
        take_belt: false,
        press: 0,
    }
}

/// The centre of `tile` in 1/256 tiles, as the build command's `x` and `y`.
fn tile_centre_fixed(tile: [i64; 2]) -> (i64, i64) {
    (((tile[0] as f64 + 0.5) * FIXED_ONE).round() as i64, ((tile[1] as f64 + 0.5) * FIXED_ONE).round() as i64)
}

/// Whether a fast drag sends `first`'s entity or a later one. A drag that puts items in (`puts_in`) stops
/// once its stack has all gone in (`spent`); the first entity always goes on, and a drag that takes items
/// out is not stopped by it.
fn fast_goes_on(first: bool, puts_in: bool, spent: bool) -> bool {
    first || !puts_in || !spent
}

/// What the bridge's count of a fast transfer's stack leaves to do with the hand.
#[derive(Debug, PartialEq, Eq)]
enum FastLeft {
    /// Nothing: the count is about an earlier drag, the hand is empty, or it holds another item by now.
    Ignore,
    /// This many of the hand's item are left.
    Keep(u32),
    /// None left: the stack has all gone in.
    Empty,
}

/// What the bridge's count of the stack left after a fast transfer does to the hand: nothing when it is
/// about an earlier drag (`drag` is not `current`), or the hand holds another item by now (`hand` is not
/// `sent`, the item that drag put in) or none. `left` 0 spends the stack (see `fast_goes_on`).
fn fast_left(hand: Option<&ItemId>, sent: Option<&ItemId>, drag: u32, current: u32, left: u32) -> FastLeft {
    let about_the_hand = drag == current && hand.is_some() && hand == sent;
    match (about_the_hand, left) {
        (false, _) => FastLeft::Ignore,
        (true, 0) => FastLeft::Empty,
        (true, n) => FastLeft::Keep(n),
    }
}

/// How many a new fast drag starts with: what the hand is known to hold of `item` (`hand_left`), else
/// the count of its slot (`slot_count`).
fn drag_count(hand_left: Option<&(ItemId, u32)>, item: &ItemId, slot_count: u32) -> u32 {
    match hand_left {
        Some((known, n)) if known == item => *n,
        _ => slot_count,
    }
}

/// Whether a mid-drag turn's head build is a ghost: only for a ghost turn onto a head that is not a
/// real belt (a real head is turned by a real build over it, which costs nothing).
fn head_turn_ghost(turn_ghost: bool, head_real: bool) -> bool {
    turn_ghost && !head_real
}

/// How a build preview is drawn (see `preview_look`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewLook {
    /// The colour the picture is multiplied by.
    tint: [f32; 4],
    /// A belt animates, as it would once placed.
    animated: bool,
    /// Its blocked tiles get the collision mark.
    marks: bool,
    /// Blended in display values (`display_placed`): out of reach.
    display: bool,
    /// Drawn on the pictures' own layers, not on the preview's: the blueprint window's preview, where the things
    /// keep their own order. Their flow arrows are not drawn either.
    own_layers: bool,
    /// Drawn as a placed ghost is (blended, with the ghost's tint), as a thing taken out of a blueprint's preview is.
    ghost: bool,
}

/// The look of a build preview for the check's verdict and whether it is a ghost build. Blocked is
/// red whether or not it is a ghost (and marked). Out of reach is the game's too-far tint, animated and
/// blended in display values, unless it is a ghost build: a ghost build's preview is the buildable look
/// (green, animated) whatever the reach, as the game draws it. Else buildable, green and animated.
fn preview_look(v: Verdict, ghost_build: bool, t: &PreviewTints) -> PreviewLook {
    match (v, ghost_build) {
        (Verdict::Blocked, _) => PreviewLook {
            tint: t.not_buildable,
            animated: true,
            marks: true,
            display: false,
            own_layers: false,
            ghost: false,
        },
        (Verdict::TooFar, false) => PreviewLook {
            tint: t.too_far,
            animated: true,
            marks: false,
            display: true,
            own_layers: false,
            ghost: false,
        },
        _ => PreviewLook {
            tint: t.buildable,
            animated: true,
            marks: false,
            display: false,
            own_layers: false,
            ghost: false,
        },
    }
}

/// Draws the entity `entity` of the hand at `pos` (tiles) as a build preview, facing `dir`, in the look `look`: joined
/// to the pipes and belts round it as it would be once placed, with its caps. `exit` is an underground's output end,
/// and `mirror` flips it where the prototype mirrors. `mark` is its quality mark: selection box, quality and tint. The
/// caller draws the rest of the preview (gaps, inserter marks, collision marks and boxes).
#[allow(clippy::too_many_arguments)]
fn place_held_entity(
    g: &mut Graphics,
    world: &World,
    joints: &Joints,
    ghost_belts: &mut crate::belts::Belts,
    out: &mut Vec<(SortKey, SpriteInstance)>,
    ticks: f64,
    entity: &str,
    pos: [f64; 2],
    dir: u8,
    exit: bool,
    mirror: bool,
    look: PreviewLook,
    mark: Option<([f64; 4], &str, [f32; 4])>,
    joins: Option<(u8, &Joints)>,
) {
    let preview_start = out.len();
    let x = (pos[0] * FIXED_ONE).round() as i64;
    let y = (pos[1] * FIXED_ONE).round() as i64;
    // The kind from the build data, and whether the entity mirrors (then the hand's flip applies).
    let (kind, mirrors) = match g.db.as_ref().and_then(|db| db.building.entities.get(entity)) {
        Some(b) => (b.kind.clone(), b.mirrors),
        None => (String::new(), false),
    };
    // A held pipe or heat pipe is drawn as the piece it will be once built, joined to the pipes and
    // connections round it (its neighbours keep their own pieces). A held wall or gate is drawn alone,
    // and a held gate takes its direction's picture.
    let held_joint = matches!(kind.as_str(), "pipe" | "infinity-pipe" | "heat-pipe");
    let (piece, wall) = match joins {
        // A copy's entity: the sides it joins were worked out for the copy (see `join_copy`).
        Some((joined, copy_joints)) => joint_looks(&kind, x, y, dir, joined, copy_joints),
        None if held_joint => {
            let joined = match g.db.as_ref() {
                Some(db) => held_joined(world, db, &kind, x, y),
                None => 0,
            };
            joint_looks(&kind, x, y, dir, joined, joints)
        }
        None => joint_looks(&kind, x, y, dir, 0, &Joints::default()),
    };
    // A held pipe draws no fluid pictures: its pieces are the whole look.
    let fluid = match kind.as_str() {
        "pipe" | "infinity-pipe" => Fluid::None,
        _ => Fluid::Preview { mirror: mirror && mirrors, arrows: !look.own_layers },
    };
    let layer = (!look.own_layers).then_some(RenderLayer::AirObject);
    let mut placed =
        Placed { fluid, piece, wall, ghost: look.ghost, ..tinted(entity, &kind, x, y, dir, exit, look.tint, layer) };
    // A belt that can go there animates as it would once placed.
    if look.animated
        && let Some((rate, count)) =
            g.db.as_ref().and_then(|db| db.entities.get(entity)).and_then(|e| belt_rate(e, &kind))
    {
        placed.frame = belt_frame(rate, count, ticks);
    }
    // A belt joins the belts and ghosts round it as it would once placed: shaped as the
    // ghosts are (`ghost_belts`, rebuilt each frame), with itself in. Its caps are drawn
    // first, as a placed belt's are.
    if kind == "transport-belt" {
        ghost_belts.add(&kind, x, y, crate::belts::dir4(dir));
        let (shaped, caps) = shape_belt(ghost_belts, placed);
        for cap in caps.iter().flatten() {
            g.place(cap, out);
        }
        placed = shaped;
    }
    // A splitter's or underground preview gets the caps its belts would, in the preview's look.
    if matches!(kind.as_str(), "splitter" | "underground-belt") {
        ghost_belts.add(&kind, x, y, crate::belts::dir4(dir));
        let first = out.len();
        for (lane, shape) in under_caps(ghost_belts, &kind, x, y, dir, exit) {
            g.place_under_cap(
                entity,
                lane,
                dir,
                shape,
                placed.frame,
                Some(look.tint),
                look.ghost,
                !look.own_layers,
                out,
            );
        }
        // On the preview's layer, as a held belt's caps are, so nothing beside it covers them.
        if !look.own_layers {
            for (key, _) in &mut out[first..] {
                key.1 = RenderLayer::AirObject;
            }
        }
    }
    g.place(&placed, out);
    // Out of reach, the preview (its caps too) blends in display values, as the game's too-far tint does.
    if look.display {
        display_placed(out, preview_start);
    }
    // The held preview's quality mark goes over the preview's own sprites, in their pass (see
    // `place_preview_quality_mark`).
    if let Some((sel, quality, tint)) = mark {
        g.place_preview_quality_mark(entity, quality, sel, tint, look.display, out);
    }
}

/// Where an entity of a held copy lies in 1/256 tiles: its place from the copy's middle, which is at `spot` (tiles).
fn copy_place(spot: [f64; 2], e: &ClipEntity) -> (i64, i64) {
    ((spot[0] * FIXED_ONE).round() as i64 + e.x, (spot[1] * FIXED_ONE).round() as i64 + e.y)
}

/// A copy's entity at its drawn place, as the world keeps an entity: `spot` (tiles) is the copy's middle.
fn copy_entity(e: &ClipEntity, spot: [f64; 2]) -> Entity {
    let (x, y) = copy_place(spot, e);
    let record = EntityRecord { unit: 0, proto: e.proto, x, y, dir: e.dir, extra: None };
    Entity { mirror: e.mirror, belt_output: e.exit, ..Entity::from(&record) }
}

/// A prototype's name and building data, when the world and the building data both know it.
fn build_of<'a>(world: &'a World, db: &'a BuildDb, proto: u32) -> Option<(&'a str, &'a BuildProto)> {
    let name = world.entity_protos.get(&proto)?.name.as_str();
    Some((name, db.entities.get(name)?))
}

/// Adds the belts of a held copy to `belts` at `spot` (tiles), each by its kind and direction, so they join one another
/// and the belts round them as they would once placed. `entities` are the copy's turned entities (see `copy_pieces`).
fn add_copy_belts(belts: &mut crate::belts::Belts, world: &World, entities: &[ClipEntity], spot: [f64; 2]) {
    for e in entities {
        let Some(proto) = world.entity_protos.get(&e.proto) else { continue };
        let (x, y) = copy_place(spot, e);
        belts.add(&proto.kind, x, y, dir4(e.dir));
    }
}

/// Whether an entity of prototype `proto` stands at (`x`, `y`) (1/256 tiles) facing `dir`, or a ghost of it does. An
/// underground belt counts only at the same end (`exit`), and a prototype with `two_directions` stands the same way
/// half a turn round (its directions compared by eighths). Looks at the entities at the place in `near`.
fn stands(near: &Nearby, proto: u32, x: i64, y: i64, dir: u8, exit: bool, two_directions: bool) -> bool {
    near.at(x, y).any(|e| {
        e.x == x
            && e.y == y
            && same_way(e.dir, dir, two_directions)
            && e.belt_output == exit
            && ((e.ghost.is_none() && e.proto == proto) || e.ghost == Some(proto))
    })
}

/// Whether two directions are the same way: equal, or equal in eighths for a `two_directions` prototype.
fn same_way(a: u8, b: u8, two_directions: bool) -> bool {
    if two_directions { a % 8 == b % 8 } else { a == b }
}

/// Whether the same building or its ghost stands at (`x`, `y`) facing another way than `dir` (see `same_way`).
fn faces_other_way(near: &Nearby, proto: u32, x: i64, y: i64, dir: u8, two_directions: bool) -> bool {
    near.at(x, y).any(|e| {
        e.x == x
            && e.y == y
            && !same_way(e.dir, dir, two_directions)
            && ((e.ghost.is_none() && e.proto == proto) || e.ghost == Some(proto))
    })
}

/// The look of one entity of a held copy at `ent`: `ignorable` where the same building or its ghost already stands
/// the same way (see `stands`), else red where the same one stands another way, else the verdict's tint.
fn copy_look_at(
    near: &Nearby,
    e: &ClipEntity,
    ent: &Entity,
    two_directions: bool,
    verdict: Verdict,
    t: &PreviewTints,
) -> PreviewLook {
    let there = stands(near, e.proto, ent.x, ent.y, e.dir, e.exit, two_directions);
    let other_way = !there && faces_other_way(near, e.proto, ent.x, ent.y, e.dir, two_directions);
    copy_look(there, if other_way { Verdict::Blocked } else { verdict }, t)
}

/// The look of one entity of a held copy: `ignorable` where the same building or its ghost already stands the same
/// way, else green where it can go and red where it can't. Never the too-far tint: a ghost can be placed anywhere.
/// Animated, with no collision marks and no blend.
fn copy_look(stands: bool, verdict: Verdict, t: &PreviewTints) -> PreviewLook {
    let tint = match (stands, verdict) {
        (true, _) => t.ignorable,
        (false, Verdict::Buildable) => t.buildable,
        (false, _) => t.not_buildable,
    };
    PreviewLook { tint, animated: true, marks: false, display: false, own_layers: false, ghost: false }
}

/// How a prototype takes a flip of a copy, from the building data (nothing for a prototype it doesn't know).
fn flips_of(world: &World, db: &BuildDb, proto: u32) -> Flips {
    let kind = world.entity_protos.get(&proto).map_or("", |p| p.kind.as_str());
    build_of(world, db, proto)
        .map(|(_, b)| Flips { mirrors: b.mirrors, chiral_half: b.chiral_half, rail: area::rail_flip(kind) })
        .unwrap_or_default()
}

/// The crafting machines: a copy's pipe doesn't join one, as the use of a copy's machine isn't known.
const COPY_MACHINES: [&str; 3] = ["assembling-machine", "furnace", "rocket-silo"];

/// How far beyond the view a copy's entity may be and still be checked and drawn (its joins count all the same).
const COPY_VIEW_MARGIN: f64 = 16.0;

/// The sort key of the held blueprint's grid cell (`place_snap_frame`), high so that it lies over the other cursor
/// boxes of the frame.
const SNAP_FRAME_SUB: u16 = 60_000;

/// The sort key of the spawn flag over a window's snap to grid frame: above the frame's own keys.
const SPAWN_FLAG_SUB: u16 = 64_000;

/// Where the spawn flag's middle lies from the frame's middle, in tiles.
const SPAWN_FLAG_OFFSET: [f64; 2] = [0.27, -0.25];

/// A held copy as a frame draws it: the entities a paste would build here (turned and flipped, the ones whose prototype
/// the world and the building data know), the look of each (None for one out of view, which isn't checked or drawn),
/// the sides each joins, and the joints those are drawn with (see `join_copy`). The lists are in the same order. Places
/// are offsets from the copy's middle (`copy_place`).
struct CopyDraw {
    entities: Vec<ClipEntity>,
    looks: Vec<Option<PreviewLook>>,
    joined: Vec<u8>,
    joints: Joints,
}

/// The prototype kind of an entity, from the world's prototypes ("" for one it doesn't know).
fn kind_of<'a>(w: &'a World, e: &Entity) -> &'a str {
    w.entity_protos.get(&e.proto).map_or("", |p| p.kind.as_str())
}

/// The tile (1/256 tiles, as the joints key them) an entity lies in.
fn tile_of(e: &Entity) -> (i64, i64) {
    (e.x.div_euclid(256), e.y.div_euclid(256))
}

/// The sides a copy's wall or gate on tile `t` joins: the copy's walls beside it (the low bits), and its gates beside
/// it (the high bits), a gate joining on the two sides its line runs across (a vertical gate, the north and south).
fn copy_wall_joined(walls: &HashSet<(i64, i64)>, gates: &HashMap<(i64, i64), bool>, t: (i64, i64)) -> u8 {
    [(N, 0, -1, true), (E, 1, 0, false), (S, 0, 1, true), (W, -1, 0, false)].into_iter().fold(
        0,
        |mut joined, (side, dx, dy, along_vertical)| {
            let next = (t.0 + dx, t.1 + dy);
            if walls.contains(&next) {
                joined |= side;
            }
            if gates.get(&next) == Some(&along_vertical) {
                joined |= side << 4;
            }
            joined
        },
    )
}

/// Works out the joins of a held copy's entities at their drawn places (`ents`; each one's `joined` is set), and gives
/// the joints they are drawn with. A pipe joins the fluid connections that lead into it, from the world and from the
/// copy (but not a crafting machine's), as a held pipe does (`held_joined`). A wall or gate joins only the copy's walls
/// and gates. The world's pipes are in the joints too, so a copy's pipe sees the straight pipes beside it. `near` holds
/// the world's entities round the copy (see `copy_pieces`).
fn join_copy(w: &World, db: &GraphicsDb, near: &Nearby, ents: &mut [Entity]) -> Joints {
    // The fluid ends that lead into each place, for a held pipe and for a held heat pipe. Gathered once for the copy.
    let mut fluid: HashMap<(i64, i64), u8> = HashMap::new();
    let mut heat: HashMap<(i64, i64), u8> = HashMap::new();
    // `own` is set for the copy's own entities, whose every fluid connection counts (see `held_ends`).
    let note = |map: &mut HashMap<(i64, i64), u8>, held: &str, e: &Entity, proto: &EntityProto, own: bool| {
        for (next, d) in held_ends(db, held, e, proto, own) {
            let at = ((next[0] * FIXED_ONE).round() as i64, (next[1] * FIXED_ONE).round() as i64);
            *map.entry(at).or_insert(0) |= side_towards(d);
        }
    };
    for e in near.all() {
        if let Some(proto) = w.entity_protos.get(&e.ghost.unwrap_or(e.proto)) {
            note(&mut fluid, "pipe", e, proto, false);
            note(&mut heat, "heat-pipe", e, proto, false);
        }
    }
    for e in ents.iter() {
        let kind = kind_of(w, e);
        if let Some(proto) = w.entity_protos.get(&e.proto).filter(|_| !COPY_MACHINES.contains(&kind)) {
            note(&mut fluid, "pipe", e, proto, true);
            note(&mut heat, "heat-pipe", e, proto, true);
        }
    }
    let mut walls = HashSet::new();
    let mut gates = HashMap::new();
    for e in ents.iter() {
        match kind_of(w, e) {
            "wall" => {
                walls.insert(tile_of(e));
            }
            "gate" => {
                gates.insert(tile_of(e), matches!(dir4(e.dir), 0 | 2));
            }
            _ => {}
        }
    }
    for e in ents.iter_mut() {
        e.joined = match kind_of(w, e) {
            "pipe" | "infinity-pipe" => fluid.get(&(e.x, e.y)).copied().unwrap_or(0),
            "heat-pipe" => heat.get(&(e.x, e.y)).copied().unwrap_or(0),
            "wall" | "gate" => copy_wall_joined(&walls, &gates, tile_of(e)),
            _ => 0,
        };
    }
    let mut joints = Joints::default();
    let states = HashMap::new();
    for e in near.all().filter(|e| matches!(kind_of(w, e), "pipe" | "infinity-pipe")) {
        joints.add_entity(e, &w.entity_protos, &states);
    }
    for e in ents.iter() {
        joints.add_entity(e, &w.entity_protos, &states);
    }
    joints
}

/// A held copy's entities at their drawn places, with `spot` (tiles) its middle: the entities whose prototype has no
/// build data are left out. The rest are returned with their place in the clip (so their numbers are still known),
/// as world entities, and with the joins they are drawn with (see `join_copy`). `near` holds the world's entities
/// round the copy.
fn copy_joins(
    world: &World,
    db: &GraphicsDb,
    near: &Nearby,
    entities: Vec<(usize, ClipEntity)>,
    spot: [f64; 2],
) -> (Vec<(usize, ClipEntity)>, Vec<Entity>, Joints) {
    let build = &db.building;
    let kept: Vec<(usize, ClipEntity)> =
        entities.into_iter().filter(|(_, e)| build_of(world, build, e.proto).is_some()).collect();
    let mut ents: Vec<Entity> = kept.iter().map(|(_, e)| copy_entity(e, spot)).collect();
    let joints = join_copy(world, db, near, &mut ents);
    (kept, ents, joints)
}

/// The things of a blueprint's copy for its window's preview: each entity whose prototype is known, with its selection
/// box, and each floor, with its tile's box. Their places are from the copy's middle (`x`, `y` in 1/256 tiles). Those
/// without a number in the clip (`numbers`, `tile_numbers`) are left out.
pub(crate) fn blueprint_things(world: &World, clip: &Clip) -> Vec<PreviewThing> {
    let entities = clip.entities.iter().enumerate().filter_map(|(i, e)| {
        let number = *clip.numbers.get(i)?;
        let proto = world.entity_protos.get(&e.proto)?;
        let place = [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE];
        let sel = highlight::selection_at(proto.selection, e.dir % 16, place);
        Some(PreviewThing { part: Part::Entity, number, sel })
    });
    let floors = clip.tiles.iter().enumerate().filter_map(|(i, t)| {
        let number = *clip.tile_numbers.get(i)?;
        let (x, y) = (t.x as f64 / FIXED_ONE, t.y as f64 / FIXED_ONE);
        Some(PreviewThing { part: Part::Tile, number, sel: [x - 0.5, y - 0.5, x + 0.5, y + 0.5] })
    });
    entities.chain(floors).collect()
}

/// Whether a blueprint's copy has a rail: an entity whose prototype's type `area::rail_flip` knows. A window's snap to
/// grid then moves in steps of 2 tiles, as rails stand on every second tile.
pub(crate) fn clip_has_rails(world: &World, clip: &Clip) -> bool {
    clip.entities
        .iter()
        .any(|e| world.entity_protos.get(&e.proto).is_some_and(|p| area::rail_flip(p.kind.as_str()).is_some()))
}

/// The sprites of a blueprint's preview with the flags it leaves out: shadows and lights are dropped, and the ghost
/// and display flags are taken off the rest.
fn preview_flags(sprites: &[SpriteInstance]) -> Vec<SpriteInstance> {
    sprites
        .iter()
        .filter(|s| s.flags & (SPRITE_SHADOW | SPRITE_LIGHT) == 0)
        .map(|s| SpriteInstance { flags: s.flags & !(SPRITE_GHOST | SPRITE_DISPLAY), ..*s })
        .collect()
}

/// The copy as a frame draws it, from the copy's entities turned and flipped as the hand has them, at `spot` (tiles),
/// with a footprint of `footprint` tiles. `view` is the rectangle (tiles, `[x1, y1, x2, y2]`) an entity must be in,
/// with `COPY_VIEW_MARGIN`, to be checked and drawn. The turning is done once a frame (see `CopyDraw`), and the world's
/// entities round the copy are indexed once a frame (`Nearby`).
#[allow(clippy::too_many_arguments)]
fn copy_pieces(
    world: &World,
    db: &GraphicsDb,
    clip: &Clip,
    dir: u8,
    mirror: bool,
    (spot, footprint): ([f64; 2], [u32; 2]),
    t: &PreviewTints,
    view: [f64; 4],
) -> CopyDraw {
    let build = &db.building;
    let turned: Vec<(usize, ClipEntity)> =
        area::turned(clip, dir, mirror, |p| flips_of(world, build, p)).into_iter().enumerate().collect();
    let half = [footprint[0] as f64 / 2.0, footprint[1] as f64 / 2.0];
    let area = Rect { min: [spot[0] - half[0], spot[1] - half[1]], max: [spot[0] + half[0], spot[1] + half[1]] };
    let near = Nearby::new(world, build, area);
    let (kept, ents, joints) = copy_joins(world, db, &near, turned, spot);
    let entities: Vec<ClipEntity> = kept.into_iter().map(|(_, e)| e).collect();
    let looks = entities
        .iter()
        .zip(&ents)
        .map(|(e, ent)| {
            let at = [ent.x as f64 / FIXED_ONE, ent.y as f64 / FIXED_ONE];
            let out_of_view = at[0] < view[0] || at[1] < view[1] || at[0] > view[2] || at[1] > view[3];
            if out_of_view {
                return None;
            }
            let Some((name, bp)) = build_of(world, build, e.proto) else {
                return Some(copy_look(false, Verdict::Blocked, t));
            };
            let verdict =
                placement::check_near(&near, world, build, name, bp, at, e.dir, None, None, e.quality.as_deref());
            Some(copy_look_at(&near, e, ent, bp.two_directions, verdict, t))
        })
        .collect();
    CopyDraw { entities, looks, joined: ents.iter().map(|e| e.joined).collect(), joints }
}

/// Whether a prototype of type `kind` is a mover (a car, a spider vehicle or rolling stock, by type). Movers get no quality mark, on the
/// held preview either (the rest of the world's movers are left out by their unit, see the entity loop).
fn is_mover_type(kind: &str) -> bool {
    matches!(kind, "car" | "spider-vehicle") || ROLLING_STOCK.contains(&kind)
}

/// The tint of one floor tile's preview: what the floor can do there. Out of reach it is the too-far
/// tint, unless the builds are ghosts (nothing is out of reach for them): then the buildable tint.
fn floor_tint(v: FloorVerdict, ghost: bool, t: &PreviewTints) -> [f32; 4] {
    match v {
        FloorVerdict::Buildable => t.floor_buildable,
        FloorVerdict::Blocked => t.floor_not_buildable,
        FloorVerdict::TooFar if ghost => t.floor_buildable,
        FloorVerdict::TooFar => t.floor_too_far,
        FloorVerdict::Same => t.floor_same,
    }
}

/// A belt-like prototype's animation rate (frames a tick) and frame count, from its graphics: the belt
/// under a splitter, underground or loader, or a transport belt's own. None for other things.
fn belt_rate(g: &unleashed_assets::EntityGraphics, kind: &str) -> Option<(f32, u32)> {
    match &g.belt_under {
        Some(under) => Some((under.frames_per_tick, under.frame_count)),
        None if kind == "transport-belt" => Some((g.belt_frames_per_tick?, g.belt_frame_count)),
        None => None,
    }
}

/// The animation frame of a belt at animation time `ticks`, with `rate` frames a tick and `count` frames.
fn belt_frame(rate: f32, count: u32, ticks: f64) -> u32 {
    ((ticks * rate as f64).floor() as i64).rem_euclid(count as i64) as u32
}

/// The caps a splitter's or underground's belts need, as (lane in 1/256 tiles, shape): a splitter's two
/// lanes, an underground's one. An entrance takes its start cap only and an exit its end cap, since
/// the rest of the underground is out of sight. Empty for other kinds.
fn under_caps(
    belts: &crate::belts::Belts,
    kind: &str,
    x: i64,
    y: i64,
    dir16: u8,
    belt_output: bool,
) -> Vec<((i64, i64), BeltShape)> {
    let lanes = match kind {
        "splitter" => splitter_tiles(x, y, dir16).to_vec(),
        "underground-belt" => vec![(x, y)],
        _ => return Vec::new(),
    };
    let underground = kind == "underground-belt";
    let dir = crate::belts::dir4(dir16);
    let mut caps = Vec::new();
    for lane in lanes {
        let (start, end) = belts.caps((lane.0.div_euclid(256), lane.1.div_euclid(256)), dir);
        if start && (!underground || !belt_output) {
            caps.push((lane, BeltShape::Start));
        }
        if end && (!underground || belt_output) {
            caps.push((lane, BeltShape::End));
        }
    }
    caps
}

/// Shapes a transport belt from the belt-like things in `belts` (see `Belts::pieces`): `placed` gets its
/// piece, and the caps come back as the pictures on the tiles beside it (the start cap behind, the end
/// cap ahead), with the belt's frame, tint and layers. The caps draw over every belt, as the game's do.
fn shape_belt<'a>(belts: &crate::belts::Belts, mut placed: Placed<'a>) -> (Placed<'a>, [Option<Placed<'a>>; 2]) {
    // A belt has no variations: one cache entry per piece and frame, not per tile.
    placed.variation = 0;
    let dir = crate::belts::dir4(placed.dir16);
    let pieces = belts.pieces((placed.x.div_euclid(256), placed.y.div_euclid(256)), dir);
    placed.belt = pieces.shape;
    let (sx, sy) = [(0, -256), (256, 0), (0, 256), (-256, 0)][dir as usize];
    let (x, y) = (placed.x, placed.y);
    // The caps sit at the edge of their frames next to the belt: the start cap on the tile behind, the end
    // cap on the tile ahead.
    let end = pieces.end_cap.then(|| Placed {
        x: x + sx,
        y: y + sy,
        belt: BeltShape::End,
        lit: None,
        machine: None,
        ..placed
    });
    let start = pieces.start_cap.then(|| Placed {
        x: x - sx,
        y: y - sy,
        belt: BeltShape::Start,
        lit: None,
        machine: None,
        ..placed
    });
    (placed, [end, start])
}

/// A picture drawn tinted (a ghost or the build preview): no belt shape, modules, lights or
/// machine state, and drawn on `layer` (None: its own layers). `kind` is the prototype's kind, which
/// sets the splitter and underground flags as the entity loop does; `belt_output`: an underground's
/// output end.
#[allow(clippy::too_many_arguments)]
fn tinted<'a>(
    name: &'a str,
    kind: &str,
    x: i64,
    y: i64,
    dir16: u8,
    belt_output: bool,
    tint: [f32; 4],
    layer: Option<RenderLayer>,
) -> Placed<'a> {
    Placed {
        name,
        x,
        y,
        dir16,
        variation: 0,
        tree_colour: None,
        amount: None,
        belt_output,
        splitter: kind == "splitter",
        underground: kind == "underground-belt",
        belt: BeltShape::Straight,
        frame: 0,
        lit: None,
        machine: None,
        status: None,
        modules: &[],
        orientation: None,
        hand: None,
        held_item: None,
        mover: None,
        tint: Some(tint),
        layer,
        ghost: false,
        fluid: Fluid::None,
        piece: None,
        wall: WallExtras::default(),
        heat_joined: None,
        ghost_ends: &[],
    }
}

/// Cars and tanks make particles while faster than this (tiles a tick).
const MOVING_SPEED: f64 = 0.005;
/// The most ticks one frame makes movers' particles for.
const MAX_PARTICLE_TICKS: u64 = 10;

/// The walker for a character prototype: its running speed (tiles per tick) times the bridge's
/// multiplier, and its collision box.
fn walker_of(running_speed: f64, collision_box: BoxTiles, run_factor: f64) -> Walker {
    Walker { speed: running_speed * run_factor, collision_box }
}

/// The gun slot `from` (1-based) switches to: the next slot after it, round to the first, whose gun isn't
/// empty. None when no other slot has a gun.
pub fn next_gun(guns: &Guns, from: u32) -> Option<u32> {
    let n = u32::try_from(guns.slots.len()).ok().filter(|&n| n > 0)?;
    let start = from.saturating_sub(1) % n;
    (1..=n)
        .map(|step| (start + step) % n)
        .find(|&i| !guns.slots[i as usize].gun.is_empty())
        .map(|i| i + 1)
        .filter(|&slot| slot != from)
}

/// The slot last asked for with `gun`, kept until the bridge's next `guns` (its selection is the truth then).
/// Two quick presses go two slots on, as the second asks from the slot the first asked for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GunAsk {
    asked: Option<u32>,
}

impl GunAsk {
    /// The slot to switch to from `guns`: the next one after the slot asked for last (else the selected one),
    /// which is then kept as asked. None when no other slot has a gun (nothing is kept then).
    pub fn next(&mut self, guns: &Guns) -> Option<u32> {
        let from = self.asked.unwrap_or(guns.selected);
        let slot = next_gun(guns, from)?;
        self.asked = Some(slot);
        Some(slot)
    }

    /// A `guns` message came: what was asked for is no longer kept.
    pub fn guns_came(&mut self) {
        self.asked = None;
    }
}

/// The walking multiplier: the world's run factor times the gun factor of its guns and shooting (see
/// `gun_factor`), over the gun table `slow_down`.
fn walk_factor(world: &World, slow_down: &HashMap<String, f32>) -> f64 {
    world.run_factor() * gun_factor(slow_down, world.guns.as_ref(), world.player_state.shooting)
}

/// The selected gun slot (1-based), None without one.
fn selected_slot(guns: &Guns) -> Option<&GunSlot> {
    guns.slots.get((guns.selected as usize).checked_sub(1)?)
}

/// The selected gun's name, "" for an empty slot, None without `guns`.
fn selected_gun_name(guns: Option<&Guns>) -> Option<String> {
    guns.and_then(selected_slot).map(|s| s.gun.clone())
}

/// The log line for the selected gun: `gun: NAME (AMMO xN)`, `gun: NAME (no ammo)` or `gun: none`.
fn gun_line(guns: Option<&Guns>) -> String {
    match guns.and_then(selected_slot) {
        Some(slot) if !slot.gun.is_empty() && !slot.ammo.is_empty() && slot.magazines > 0 => {
            format!("gun: {} ({} x{})", slot.gun, slot.ammo, slot.magazines)
        }
        Some(slot) if !slot.gun.is_empty() => format!("gun: {} (no ammo)", slot.gun),
        _ => "gun: none".to_string(),
    }
}

/// The factor the walking speed is multiplied by while shooting: 1 minus the selected gun's
/// `movement_slow_down_factor` (`slow_down`, 0 for a gun not in it). 1 when not shooting, without `guns` or
/// with an empty slot.
fn gun_factor(slow_down: &HashMap<String, f32>, guns: Option<&Guns>, shooting: bool) -> f64 {
    if !shooting {
        return 1.0;
    }
    let Some(slot) = guns.and_then(selected_slot) else { return 1.0 };
    1.0 - f64::from(slow_down.get(&slot.gun).copied().unwrap_or(0.0))
}

/// The animation time movers are drawn at: `mover_period` ticks behind the clock when gliding.
fn mover_time(ticks: f64, period: u32, glide: bool) -> f64 {
    if glide { ticks - period as f64 } else { ticks }
}

/// A pose's velocity in tiles per second (x east, y south).
pub fn pose_velocity(p: &Pose) -> DVec2 {
    let a = p.orientation * std::f64::consts::TAU;
    DVec2::new(a.sin(), -a.cos()) * p.speed * 60.0
}

/// What the bridge says about one entity's picture: its variation, tree colour, underground belt
/// end, resource amount and pipe connections (see `Entity`). Movers and the player have none.
#[derive(Clone, Copy)]
struct EntityLooks<'a> {
    variation: Option<u32>,
    tree_colour: Option<u32>,
    belt_output: bool,
    amount: Option<u32>,
    fluid: Fluid<'a>,
    /// The sides the entity is joined to (see `Entity::joined`).
    joined: u8,
    /// A reactor's joined heat connections (see `Entity::heat_joined`).
    heat_joined: u32,
    /// A cliff's piece (see `Entity::cliff`).
    cliff: Option<&'static str>,
    /// The joined pipe connections that lead to a ghost (see `cover_ends`).
    ghost_ends: &'a [([i64; 2], BodySort)],
}

impl EntityLooks<'_> {
    const NONE: Self = Self {
        variation: None,
        tree_colour: None,
        belt_output: false,
        amount: None,
        fluid: Fluid::None,
        joined: 0,
        heat_joined: 0,
        cliff: None,
        ghost_ends: &[],
    };
}

/// The offsets (1/256 tiles, of the neighbouring tile) of a real entity's joined pipe connections that lead to
/// a ghost. A real pipe's cover towards a ghost is drawn with the ghost (see `Placed::ghost_ends`). A pipe's
/// joined sides are its `joined` bits; other kinds use the bridge's joined offsets. Ghosts have none.
fn cover_ends(e: &Entity, kind: &str, joints: &Joints) -> Vec<([i64; 2], BodySort)> {
    if e.ghost.is_some() {
        return Vec::new();
    }
    let offsets: Vec<[i64; 2]> = if matches!(kind, "pipe" | "infinity-pipe") {
        [(N, [0, -256]), (E, [256, 0]), (S, [0, 256]), (W, [-256, 0])]
            .into_iter()
            .filter(|&(side, _)| e.joined & side != 0)
            .map(|(_, offset)| offset)
            .collect()
    } else {
        e.fluid_joined.clone()
    };
    offsets
        .into_iter()
        .filter_map(|o| {
            let next = [(e.x + o[0]) as f64 / FIXED_ONE, (e.y + o[1]) as f64 / FIXED_ONE];
            joints.meets_ghost(next).map(|sort| (o, sort))
        })
        .collect()
}

/// The named piece and wall extras of an entity of `kind` at (x, y), facing `dir16`, joined to the sides
/// `joined`, with the view's `joints` for the questions about neighbours. Only pipes, heat pipes, walls
/// and gates have pieces; other kinds get none.
fn joint_looks(
    kind: &str,
    x: i64,
    y: i64,
    dir16: u8,
    joined: u8,
    joints: &Joints,
) -> (Option<&'static str>, WallExtras) {
    match kind {
        "pipe" | "infinity-pipe" => (Some(pipe_piece(joined, joints.window(x, y, joined))), WallExtras::default()),
        "heat-pipe" => (Some(heat_pipe_piece(joined)), WallExtras::default()),
        "wall" => (
            Some(wall_piece(joined)),
            WallExtras {
                gates: joined >> 4,
                filling: joints.filled(x, y, joined),
                patch: false,
                open: joints.open_gates(x, y, joined >> 4),
            },
        ),
        // A gate's line runs north-south for directions 0 and 2 (dir4), east-west for 1 and 3.
        "gate" => {
            let vertical = matches!(dir4(dir16), 0 | 2);
            let piece = if vertical { "vertical_animation" } else { "horizontal_animation" };
            // A wall to the south of a vertical gate (its joined south bit) draws the gate's own patch.
            let patch = vertical && joined & S != 0;
            (Some(piece), WallExtras { patch, ..WallExtras::default() })
        }
        _ => (None, WallExtras::default()),
    }
}

/// The sides a held pipe or heat pipe at (x, y) (1/256 tiles) would be joined to: the ends of the pipes,
/// heat connections or machines round it that lead into its tile. Other kinds have none. Entities more
/// than 16 tiles away are left out.
fn held_joined(w: &World, db: &GraphicsDb, kind: &str, x: i64, y: i64) -> u8 {
    if !matches!(kind, "pipe" | "infinity-pipe" | "heat-pipe") {
        return 0;
    }
    let size = CHUNK_SIZE as i64 * FIXED_ONE as i64;
    let (cx, cy) = (x.div_euclid(size), y.div_euclid(size));
    let reach = 16 * FIXED_ONE as i64;
    let mut ends = Vec::new();
    for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
        let Some(chunk) = w.chunks.get(&((cx + dx) as i32, (cy + dy) as i32)) else { continue };
        for e in &chunk.entities {
            if (e.x - x).abs() > reach || (e.y - y).abs() > reach {
                continue;
            }
            let Some(proto) = w.entity_protos.get(&e.ghost.unwrap_or(e.proto)) else { continue };
            ends.extend(held_ends(db, kind, e, proto, false));
        }
    }
    sides_led_into([x as f64 / FIXED_ONE, y as f64 / FIXED_ONE], ends)
}

/// The ends of one entity's connections that a held pipe or heat pipe of kind `held` could join: a held
/// heat pipe takes heat connections, a held pipe takes fluid box connections. A fluid connection of an
/// entity that is not a pipe counts only when the bridge says it is in use (`fluid_open`, `fluid_joined`),
/// unless `own` says it is one of a copy's own entities, where every connection that isn't underground counts.
fn held_ends(db: &GraphicsDb, held: &str, e: &Entity, proto: &EntityProto, own: bool) -> Vec<([f64; 2], u8)> {
    let pos = [e.x as f64 / FIXED_ONE, e.y as f64 / FIXED_ONE];
    if held == "heat-pipe" {
        let Some(graphics) = db.entities.get(&proto.name) else { return Vec::new() };
        return graphics
            .heat_connections
            .iter()
            .map(|&(at, dir)| {
                let (_, next, dir) = fluid::placed_at(at, dir, pos, e.dir, e.mirror);
                (next, dir)
            })
            .collect();
    }
    let Some(boxes) = db.fluid.by_name.get(&proto.name) else { return Vec::new() };
    let pipe = matches!(proto.kind.as_str(), "pipe" | "infinity-pipe");
    boxes
        .conns
        .iter()
        .filter(|c| !c.underground)
        .filter_map(|c| {
            let (_, next, dir) = fluid::placed(c, pos, e.dir, e.mirror);
            let offset =
                [((next[0] - pos[0]) * FIXED_ONE).round() as i64, ((next[1] - pos[1]) * FIXED_ONE).round() as i64];
            (own || pipe || e.fluid_open.contains(&offset) || e.fluid_joined.contains(&offset)).then_some((next, dir))
        })
        .collect()
}

/// An inserter's swing spec on the map: its base, and its pickup and drop points turned by its
/// direction (`dir4`, 0 north .. 3 west), as the arm drawing turns the pickup point.
fn arm_spec(pos: [f64; 2], dir4: u8, arm: &InserterArm) -> ArmSpec {
    let turned = |[x, y]: [f32; 2]| {
        let t = highlight::turn_quarter([x as f64, y as f64], dir4);
        [pos[0] + t[0], pos[1] + t[1]]
    };
    ArmSpec {
        base: pos,
        pickup: turned(arm.pickup),
        drop: turned(arm.drop),
        rotation_speed: arm.rotation_speed as f64,
        extension_speed: arm.extension_speed as f64,
    }
}

/// The belt simulation's tick for animation time `ticks`, and how far between its previous tick
/// and it the frame is (for `BeltSim::items`): the state after tick `floor(ticks) + 1`, `frac` of
/// the way from the tick before.
pub fn belt_time(ticks: f64) -> (u64, f64) {
    (ticks.floor().max(0.0) as u64 + 1, ticks - ticks.floor())
}

/// Whether a message is not to be applied, given the last tick to apply (`stop_at`), whether a later
/// message has already been held back (`stopped`), and the message's tick (None: a message without
/// one, which follows the ones before it).
fn past_stop(stop_at: Option<u64>, stopped: bool, tick: Option<u64>) -> bool {
    match (stop_at, tick) {
        (None, _) => false,
        (Some(stop), Some(t)) => t > stop,
        (Some(_), None) => stopped,
    }
}

/// An entity's smoke emitters: one per smoke source, at its position for the entity's direction.
/// Each source's id is its entity's unit times 8 plus its index, so it is stable between frames.
/// `on` is whether the entity works now: the emitters of an idle entity are kept, but do not puff.
fn emitters_for(unit: u64, pos: [f64; 2], dir4: usize, sources: &[SmokeSource], on: bool, out: &mut Vec<Emitter>) {
    for (i, src) in sources.iter().take(8).enumerate() {
        let offset = src.positions[dir4];
        out.push(Emitter {
            id: unit * 8 + i as u64,
            at: [pos[0] + offset[0] as f64, pos[1] + offset[1] as f64],
            smoke: Arc::clone(&src.name),
            rate: src.rate as f64,
            on,
            deviation: src.deviation.map(|d| d as f64),
            vertical_speed: src.vertical_speed as f64,
            vertical_speed_deviation: src.vertical_speed_deviation as f64,
            vertical_slowdown: src.vertical_slowdown as f64,
            frame_deviation: src.frame_deviation as f64,
            height: src.height as f64,
        });
    }
}

/// A radar's orientation after `ticks` of work at `speed` turns per tick, in 1/65536 turns, in
/// steps of 1/64 turn (the radar's pictures). The small offset keeps a step from being lost to
/// rounding in `speed`'s f32.
fn radar_orientation(ticks: f64, speed: f32) -> u16 {
    let k = ((ticks * speed as f64).rem_euclid(1.0) * 64.0 + 1e-3).floor() as u16 % 64;
    k * 1024
}

/// Applies one `bs` message to the belt simulation: shapes first, then the removals, switches and
/// loader states, reads, walls and drift checks, then holds, splitter hints and packed checks.
fn apply_belt_sim(sim: &mut BeltSim, b: &BeltSimMsg) {
    for m in &b.meta {
        sim.set_shape(LaneShape {
            key: m.key,
            kind: m.kind,
            length: m.length,
            step: m.step,
            points: m.points,
            extra: m.extra,
            next: m.next,
        });
    }
    for &key in &b.dropped {
        sim.remove(key);
    }
    for &(unit, off) in &b.switched {
        sim.set_off(unit, off);
    }
    for l in &b.loaders {
        sim.set_loader(l.key, l.active, l.item, l.stack);
    }
    for r in &b.reads {
        let items: Vec<(u64, u32, i32, u8)> = r.items.iter().map(|i| (i.uid, i.item, i.pos, i.stack)).collect();
        sim.set_items(r.key, r.tick, &items);
    }
    for w in &b.walls {
        sim.set_wall(w.key, w.tick, w.uid, w.pos);
    }
    for c in &b.checks {
        sim.check(c.key, c.tick, Summary { count: c.count, front: c.front, back: c.back });
    }
    // After the reads, so a hold isn't cleared by a read in the same message.
    for &(key, _) in &b.holds {
        sim.set_hold(key);
    }
    for h in &b.hints {
        sim.hint(h.unit, h.side, h.tick, h.out);
    }
    // A packed lane's ids belong with its drift check in the same message, read on that check's tick.
    for &(key, front, back) in &b.packed {
        if let Some(c) = b.checks.iter().find(|c| c.key == key) {
            sim.check_packed(key, c.tick, front, back);
        }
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

/// Which picture an item on the ground shows. The game's follows the order of creation, which isn't sent: this one
/// is fixed by the item and its spot, so it stays the same while the item lies there.
fn ground_variation(item: u32, at: [i64; 2]) -> u32 {
    let mut v = item.wrapping_mul(0x9E37_79B1);
    v ^= (at[0] as u32).wrapping_mul(0x85EB_CA6B);
    v ^= v >> 13;
    v ^= (at[1] as u32).wrapping_mul(0xC2B2_AE35);
    v ^= v >> 16;
    v = v.wrapping_mul(0x27D4_EB2F);
    v ^ (v >> 15)
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Where a decorative on tile (`tx`, `ty`) is drawn (1/256 tiles, the tile's centre moved up to
/// 0.3 tiles each way) and its picture variation (0..60), stable per tile.
fn decorative_spot(tx: i64, ty: i64) -> (i64, i64, u32) {
    let h = position_variation(tx, ty);
    // One byte of the hash per axis, from -128 to 127, scaled to about -77..77 (0.3 of a tile).
    let jx = ((h & 0xff) as i64 - 128) * 77 / 128;
    let jy = (((h >> 8) & 0xff) as i64 - 128) * 77 / 128;
    (tx * 256 + 128 + jx, ty * 256 + 128 + jy, (h >> 16) % 60)
}

/// Where the camera jumps for a message: the place of a character that newly died (while playing), or the
/// player's place after a welcome or a surface change (`player`, when there is one). None otherwise, so an
/// earlier jump in the same round of messages stays.
fn message_jump(msg: &ServerMsg, newly_dead: bool, playing: bool, player: Option<[f64; 2]>) -> Option<DVec2> {
    match msg {
        ServerMsg::Dead { at, .. } if newly_dead && playing => {
            at.map(|[x, y]| DVec2::new(x as f64 / FIXED_ONE, y as f64 / FIXED_ONE))
        }
        ServerMsg::Welcome(_) | ServerMsg::Surface(_) => player.map(DVec2::from),
        _ => None,
    }
}

/// The index in `main` of the first slot holding the quality the held item steps to: the next higher quality with `up`
/// (else the next lower) among the qualities the main inventory holds of the item's name. `rank` gives a quality's
/// (level, order); a quality it doesn't know is never stepped to or from. No wrap: None at the top or bottom.
fn quality_step(held: &ItemId, main: &[Slot], rank: impl Fn(&str) -> Option<(u32, String)>, up: bool) -> Option<usize> {
    let current = rank(held.quality().unwrap_or("normal"))?;
    let options: Vec<(usize, &str, (u32, String))> = main
        .iter()
        .enumerate()
        .filter_map(|(i, slot)| {
            let (item, _) = slot.as_ref()?;
            if item.name() != held.name() {
                return None;
            }
            let quality = item.quality().unwrap_or("normal");
            Some((i, quality, rank(quality)?))
        })
        .collect();
    let steps = options.iter().filter(|(_, _, r)| if up { *r > current } else { *r < current });
    let next = if up { steps.min_by(|a, b| a.2.cmp(&b.2)) } else { steps.max_by(|a, b| a.2.cmp(&b.2)) }?;
    let quality = next.1;
    options.iter().find(|(_, q, _)| *q == quality).map(|(i, _, _)| *i)
}

/// A string answer (`bp_get`) as it came: the question's `q`, the slot asked about and the exchange string, or None
/// when the bridge answered `err` (nothing there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringInfo {
    pub q: u32,
    pub slot: i32,
    pub text: Option<String>,
}

/// A string answer (`bp`) as its parts come. Part 1 begins anew, and a part out of order or of another question
/// drops what was gathered, as `BookGather` does. An answer with `err` is whole at once, with no text.
#[derive(Debug, Default)]
pub struct StringGather {
    gathering: Option<StringParts>,
}

/// The text so far of a string answer in parts, with the number of the next part expected and how many there are.
#[derive(Debug)]
struct StringParts {
    q: u32,
    slot: i32,
    text: String,
    next: u32,
    of: u32,
}

impl StringGather {
    /// Adds one part. Returns the whole answer when this part completes it.
    pub fn add(&mut self, part: BlueprintStringPart) -> Option<StringInfo> {
        if part.err {
            self.gathering = None;
            return Some(StringInfo { q: part.q, slot: part.slot, text: None });
        }
        let no = part.part.max(1);
        if no == 1 {
            let of = part.parts.max(1);
            if of == 1 {
                self.gathering = None;
                return Some(StringInfo { q: part.q, slot: part.slot, text: Some(part.text) });
            }
            self.gathering = Some(StringParts { q: part.q, slot: part.slot, text: part.text, next: 2, of });
            return None;
        }
        // Taken out first, so that a part that doesn't fit drops the gathering.
        let mut g = self.gathering.take()?;
        if g.next != no || part.q != g.q || part.slot != g.slot {
            return None;
        }
        g.text.push_str(&part.text);
        if no == g.of {
            return Some(StringInfo { q: g.q, slot: g.slot, text: Some(g.text) });
        }
        g.next += 1;
        self.gathering = Some(g);
        None
    }
}

/// A book window's answer (`bkw`) as its parts come. Part 1 begins anew, and a part out of order drops what was
/// gathered, as a copy's parts are gathered in `AreaHand`. The parts' pages are joined in order.
#[derive(Debug, Default)]
pub struct BookGather {
    gathering: Option<Gathering>,
}

/// The answer so far: the first part with the pages of the parts after it, the number of the next part expected and
/// how many parts there are.
#[derive(Debug)]
struct Gathering {
    book: BookPart,
    next: u32,
    of: u32,
}

impl BookGather {
    /// Adds one part. Returns the whole answer when this part completes it. A part of another book or question
    /// (another `q` or `slot` than the first part's) or out of order drops what was gathered.
    pub fn add(&mut self, part: BookPart) -> Option<BookPart> {
        let no = part.part.max(1);
        if no == 1 {
            let of = part.parts.max(1);
            if of == 1 {
                self.gathering = None;
                return Some(part);
            }
            self.gathering = Some(Gathering { book: part, next: 2, of });
            return None;
        }
        // Taken out first, so that a part that doesn't fit drops the gathering.
        let mut g = self.gathering.take()?;
        if g.next != no || part.q != g.book.q || part.slot != g.book.slot {
            return None;
        }
        g.book.pages.extend(part.pages);
        if no == g.of {
            return Some(g.book);
        }
        g.next += 1;
        self.gathering = Some(g);
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use unleashed_assets::{Layer, LayerKind, SpriteRect};
    use unleashed_world::{Chunk, Entity, Mover, TILES_PER_CHUNK, TileProto};

    use unleashed_protocol::{BlueprintStringPart, BookPage, ItemId};

    use super::*;
    use crate::joints::{E, N, W};

    #[test]
    fn the_map_view_asks_for_tags_when_none_came_or_the_last_is_over_5_seconds_old() {
        assert!(Game::tags_due(None, 0.0), "none came yet");
        assert!(!Game::tags_due(Some(10.0), 14.9), "came less than 5 seconds ago");
        assert!(!Game::tags_due(Some(10.0), 15.0), "came 5 seconds ago: not yet over");
        assert!(Game::tags_due(Some(10.0), 15.5), "came more than 5 seconds ago");
    }

    #[test]
    fn a_death_jumps_to_its_place_once_and_a_welcome_without_a_character_keeps_it() {
        let mut w = World::default();
        let mut jump = None;
        let mut newly = 0;
        let poll = [
            r#"{"t":"dead","k":20,"left":600,"x":256,"y":512}"#,
            r#"{"t":"welcome","k":5,"v":1,"surface":"nauvis","si":1,"u":0,"x":0,"y":0}"#,
            r#"{"t":"dead","k":10,"left":0}"#,
        ];
        for line in poll {
            let env = unleashed_protocol::parse_line(line).unwrap();
            let was_dead = w.dead.is_some();
            w.apply(env.tick, &env.msg);
            let now_newly = !was_dead && w.dead.is_some();
            newly += usize::from(now_newly);
            if let Some(j) = message_jump(&env.msg, now_newly, true, w.player.map(|(_, p)| p)) {
                jump = Some(j);
            }
            assert!(w.dead.is_some(), "still dead after {line}");
        }
        assert_eq!(newly, 1, "newly dead only once");
        assert_eq!(jump, Some(DVec2::new(1.0, 2.0)), "the camera stays on the corpse");
    }

    #[test]
    fn the_camera_jumps_to_a_new_death_only_while_playing() {
        let dead = unleashed_protocol::parse_line(r#"{"t":"dead","left":0,"x":256,"y":512}"#).unwrap();
        assert_eq!(message_jump(&dead.msg, true, true, None), Some(DVec2::new(1.0, 2.0)));
        assert_eq!(message_jump(&dead.msg, true, false, None), None, "spectating: no jump");
        assert_eq!(message_jump(&dead.msg, false, true, None), None, "not a new death");
        let none = unleashed_protocol::parse_line(r#"{"t":"dead","left":0}"#).unwrap();
        assert_eq!(message_jump(&none.msg, true, true, None), None, "no place, no jump");
        let welcome =
            unleashed_protocol::parse_line(r#"{"t":"welcome","v":1,"surface":"n","si":1,"u":2,"x":4,"y":-8}"#).unwrap();
        assert_eq!(message_jump(&welcome.msg, false, false, Some([4.0, -8.0])), Some(DVec2::new(4.0, -8.0)));
        assert_eq!(message_jump(&welcome.msg, false, false, None), None, "no player: no jump, the earlier one stays");
    }

    #[test]
    fn a_fast_transfer_count_of_none_left_spends_the_stack() {
        assert_eq!(
            fast_left(Some(&ItemId::normal("steel-plate")), Some(&ItemId::normal("steel-plate")), 2, 2, 0),
            FastLeft::Empty
        );
        assert_eq!(
            fast_left(Some(&ItemId::normal("steel-plate")), Some(&ItemId::normal("steel-plate")), 2, 2, 5),
            FastLeft::Keep(5)
        );
    }

    #[test]
    fn a_fast_drag_goes_on_to_later_entities_only_while_its_stack_is_not_spent() {
        assert!(fast_goes_on(true, true, true), "a first entity always goes on");
        assert!(fast_goes_on(true, true, false), "a first entity always goes on");
        assert!(!fast_goes_on(false, true, true), "a later entity once the stack is spent");
        assert!(fast_goes_on(false, true, false), "a later entity while the stack is not spent");
        assert!(fast_goes_on(false, false, true), "a drag that takes items out is not stopped");
    }

    #[test]
    fn a_fast_transfer_count_about_another_drag_or_hand_is_ignored() {
        assert_eq!(
            fast_left(Some(&ItemId::normal("steel-plate")), Some(&ItemId::normal("steel-plate")), 1, 2, 0),
            FastLeft::Ignore,
            "an earlier drag"
        );
        assert_eq!(
            fast_left(None, Some(&ItemId::normal("steel-plate")), 2, 2, 3),
            FastLeft::Ignore,
            "the hand is empty"
        );
        assert_eq!(
            fast_left(Some(&ItemId::normal("coal")), Some(&ItemId::normal("steel-plate")), 2, 2, 3),
            FastLeft::Ignore,
            "another item now"
        );
        assert_eq!(
            fast_left(Some(&ItemId::normal("steel-plate")), None, 2, 2, 3),
            FastLeft::Ignore,
            "a drag that took items"
        );
    }

    #[test]
    fn a_new_drag_starts_with_the_known_count_or_the_slot_count() {
        let known = (ItemId::normal("steel-plate"), 13);
        assert_eq!(drag_count(Some(&known), &ItemId::normal("steel-plate"), 50), 13);
        assert_eq!(drag_count(Some(&known), &ItemId::normal("explosives"), 50), 50, "another item is known");
        assert_eq!(drag_count(None, &ItemId::normal("steel-plate"), 50), 50, "nothing is known");
    }

    #[test]
    fn messages_past_the_stop_tick_are_skipped() {
        assert!(!past_stop(None, false, Some(9)));
        assert!(!past_stop(Some(10), false, Some(10)));
        assert!(past_stop(Some(10), false, Some(11)));
        assert!(!past_stop(Some(10), true, Some(9)), "a message up to the stop tick still applies");
        assert!(!past_stop(Some(10), false, None));
        assert!(past_stop(Some(10), true, None));
    }

    #[test]
    fn walker_speed_is_scaled_by_the_run_factor() {
        let w = walker_of(0.15, [[-0.2, -0.2], [0.2, 0.2]], 1.3);
        assert!((w.speed - 0.195).abs() < 1e-12);
        assert_eq!(w.collision_box, [[-0.2, -0.2], [0.2, 0.2]]);
    }

    fn gun_slot(gun: &str, ammo: &str, magazines: u32) -> GunSlot {
        GunSlot { gun: gun.into(), ammo: ammo.into(), magazines, rounds: 0, magazine_size: 0 }
    }

    fn guns_of(selected: u32, names: &[&str]) -> Guns {
        let slots = names.iter().map(|g| gun_slot(g, if g.is_empty() { "" } else { "ammo" }, 1)).collect();
        Guns { selected, slots, vehicle: None }
    }

    #[test]
    fn next_gun_goes_to_the_next_slot_with_a_gun_and_wraps() {
        let guns = guns_of(1, &["submachine-gun", "shotgun", "", "rocket-launcher"]);
        assert_eq!(next_gun(&guns, 1), Some(2));
        assert_eq!(next_gun(&guns, 2), Some(4), "the empty slot 3 is skipped");
        assert_eq!(next_gun(&guns, 4), Some(1), "round to the first");
    }

    #[test]
    fn two_quick_presses_go_two_slots_on_until_guns_comes() {
        let guns = guns_of(1, &["submachine-gun", "shotgun", "", "rocket-launcher"]);
        let mut ask = GunAsk::default();
        assert_eq!(ask.next(&guns), Some(2));
        assert_eq!(ask.next(&guns), Some(4), "from the slot asked for, not the selected one");
        ask.guns_came();
        assert_eq!(ask.next(&guns), Some(2), "a guns message in between starts again from the selected slot");
    }

    #[test]
    fn a_press_with_no_other_gun_keeps_nothing() {
        let mut ask = GunAsk::default();
        assert_eq!(ask.next(&guns_of(1, &["shotgun"])), None);
        assert_eq!(ask, GunAsk::default());
    }

    #[test]
    fn next_gun_is_none_when_there_is_no_other_gun() {
        assert_eq!(next_gun(&guns_of(1, &["shotgun"]), 1), None);
        assert_eq!(next_gun(&guns_of(1, &["shotgun", ""]), 1), None);
        assert_eq!(next_gun(&guns_of(1, &["", ""]), 1), None);
        assert_eq!(next_gun(&guns_of(1, &[]), 1), None);
    }

    #[test]
    fn the_gun_log_names_the_gun_with_its_ammo_or_says_none() {
        assert_eq!(gun_line(Some(&guns_of(1, &["submachine-gun"]))), "gun: submachine-gun (ammo x1)");
        let empty_ammo = Guns { selected: 1, slots: vec![gun_slot("shotgun", "", 0)], vehicle: None };
        assert_eq!(gun_line(Some(&empty_ammo)), "gun: shotgun (no ammo)");
        assert_eq!(gun_line(Some(&guns_of(2, &["shotgun", ""]))), "gun: none");
        assert_eq!(gun_line(None), "gun: none");
    }

    #[test]
    fn the_walk_is_slowed_by_the_selected_gun_while_shooting_in_the_world() {
        let table: HashMap<String, f32> = [("submachine-gun".to_string(), 0.7)].into_iter().collect();
        let mut world = World::default();
        world.apply(None, &ServerMsg::Guns(guns_of(1, &["submachine-gun"])));
        world.player_state.shooting = true;
        let speed = |world: &World| walker_of(0.15, [[-0.2, -0.2], [0.2, 0.2]], walk_factor(world, &table)).speed;
        assert!((speed(&world) - 0.045).abs() < 1e-6, "the gun's slow-down applies");
        world.player_state.shooting = false;
        assert!((speed(&world) - 0.15).abs() < 1e-6, "not shooting: full speed");
        world.player_state.shooting = true;
        world.char_info = Some(unleashed_protocol::CharInfo { run: 1300, ..Default::default() });
        assert!((speed(&world) - 0.15 * 1.3 * 0.3).abs() < 1e-6, "the run factor multiplies it");
    }

    #[test]
    fn shooting_slows_the_walk_by_the_selected_guns_factor() {
        let table: HashMap<String, f32> =
            [("submachine-gun", 0.7), ("rocket-launcher", 0.8)].into_iter().map(|(g, f)| (g.to_string(), f)).collect();
        let walk = |guns: &Guns, shooting| {
            let f = gun_factor(&table, Some(guns), shooting);
            walker_of(0.15, [[-0.2, -0.2], [0.2, 0.2]], f).speed
        };
        assert!((walk(&guns_of(1, &["submachine-gun"]), true) - 0.045).abs() < 1e-6);
        assert!((walk(&guns_of(1, &["rocket-launcher"]), true) - 0.03).abs() < 1e-6);
        assert!((walk(&guns_of(1, &["shotgun"]), true) - 0.15).abs() < 1e-6, "a gun with no factor");
        assert!((walk(&guns_of(1, &["submachine-gun"]), false) - 0.15).abs() < 1e-6, "not shooting");
        assert_eq!(gun_factor(&table, None, true), 1.0, "no guns");
        assert_eq!(gun_factor(&table, Some(&guns_of(2, &["submachine-gun", ""])), true), 1.0, "an empty slot");
    }

    #[test]
    fn the_first_view_waits_for_what_is_on_screen() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert!(reveal_now(true, 0, 0, Some(ms(0))));
        assert!(!reveal_now(true, 3, 0, Some(ms(1000))));
        assert!(!reveal_now(true, 0, 2, Some(ms(1000))));
        assert!(!reveal_now(false, 0, 0, Some(ms(1000))));
        assert!(reveal_now(true, 3, 2, Some(ms(5000))));
        assert!(!reveal_now(true, 0, 0, None));
    }

    #[test]
    fn movers_are_drawn_a_period_behind_when_gliding() {
        assert_eq!(mover_time(100.5, 2, true), 98.5);
        assert_eq!(mover_time(100.5, 2, false), 100.5);
    }

    #[test]
    fn pose_velocity_points_along_the_orientation() {
        let pose = |orientation| Pose { pos: [0.0, 0.0], orientation, distance: 0.0, speed: 0.1 };
        let east = pose_velocity(&pose(0.25));
        assert!((east - DVec2::new(6.0, 0.0)).length() < 1e-9, "{east}");
        let south = pose_velocity(&pose(0.5));
        assert!((south - DVec2::new(0.0, 6.0)).length() < 1e-9, "{south}");
        let north = pose_velocity(&pose(0.0));
        assert!((north - DVec2::new(0.0, -6.0)).length() < 1e-9, "{north}");
    }

    #[test]
    fn radar_turns_in_steps_of_a_64th() {
        assert_eq!(radar_orientation(0.0, 0.01), 0);
        assert_eq!(radar_orientation(25.0, 0.01), 16 * 1024);
        assert_eq!(radar_orientation(150.0, 0.01), 32 * 1024);
        // Whole turns wrap round to the north picture.
        assert_eq!(radar_orientation(6400.0, 0.01), 0);
    }

    #[test]
    fn belt_time_is_the_tick_after_with_the_fraction() {
        assert_eq!(belt_time(1000.25), (1001, 0.25));
        assert_eq!(belt_time(0.0), (1, 0.0));
    }

    fn source(name: &str, rate: f32) -> SmokeSource {
        SmokeSource {
            name: Arc::from(name),
            rate,
            positions: [[1.0, 2.0], [-2.0, 1.0], [-1.0, -2.0], [2.0, -1.0]],
            deviation: [0.1, 0.2],
            vertical_speed: 0.05,
            vertical_speed_deviation: 0.01,
            vertical_slowdown: 0.9,
            frame_deviation: 3.0,
            height: 0.5,
        }
    }

    #[test]
    fn an_emitter_sits_at_the_entity_plus_the_source_position_for_its_direction() {
        let mut out = Vec::new();
        emitters_for(7, [10.0, 10.0], 1, &[source("smoke", 4.0)], true, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, 56);
        assert_eq!(out[0].at, [8.0, 11.0]);
        assert_eq!(&*out[0].smoke, "smoke");
        assert_eq!(out[0].rate, 4.0);
        assert!(out[0].on);
        assert_eq!(out[0].deviation, [0.1f32 as f64, 0.2f32 as f64]);
        assert_eq!(out[0].height, 0.5);
    }

    #[test]
    fn each_source_of_an_entity_gets_its_own_id() {
        let mut out = Vec::new();
        emitters_for(7, [0.0, 0.0], 0, &[source("a", 1.0), source("b", 1.0)], true, &mut out);
        let ids: Vec<u64> = out.iter().map(|e| e.id).collect();
        assert_eq!(ids, [56, 57]);
        assert_eq!(out[1].at, [1.0, 2.0]);
    }

    #[test]
    fn an_idle_entitys_emitters_are_off() {
        let mut out = Vec::new();
        emitters_for(7, [0.0, 0.0], 0, &[source("smoke", 1.0)], false, &mut out);
        assert_eq!(out.len(), 1);
        assert!(!out[0].on);
    }

    #[test]
    fn decorative_spot_is_near_the_tile_centre_and_stable() {
        // 1000 tiles, spread over negative and positive coordinates.
        for i in 0..1000i64 {
            let (cx, cy) = (i * 37 % 211 - 100, i * 53 % 197 - 90);
            let (x, y, variation) = decorative_spot(cx, cy);
            let (centre_x, centre_y) = (cx * 256 + 128, cy * 256 + 128);
            assert!((x - centre_x).abs() <= 77, "x {x} off the centre of tile {cx}");
            assert!((y - centre_y).abs() <= 77, "y {y} off the centre of tile {cy}");
            assert!(variation < 60);
            assert_eq!(decorative_spot(cx, cy), (x, y, variation));
        }
    }

    fn arm(pickup: [f32; 2], drop: [f32; 2]) -> InserterArm {
        let layer = Layer {
            rect: SpriteRect { file: "__base__/x.png".into(), x: 0, y: 0, w: 32, h: 32 },
            scale: 1.0,
            shift: [0.0, 0.0],
            kind: LayerKind::Normal,
            tint: [1.0; 4],
            additive: false,
            runtime_tint: false,
            leaves: false,
            render_layer: None,
            anim: None,
            mirrored: false,
        };
        InserterArm {
            hand_base: layer.clone(),
            hand_open: layer.clone(),
            hand_closed: layer,
            hand_base_shadow: None,
            hand_open_shadow: None,
            hand_closed_shadow: None,
            pickup,
            drop,
            rotation_speed: 0.02,
            extension_speed: 0.04,
        }
    }

    #[test]
    fn arm_spec_turns_the_pickup_and_drop_by_direction() {
        let spec = arm_spec([10.0, 10.0], 1, &arm([0.0, -1.0], [0.0, 1.2]));
        assert_eq!(spec.base, [10.0, 10.0]);
        assert!((spec.pickup[0] - 11.0).abs() < 1e-6 && (spec.pickup[1] - 10.0).abs() < 1e-6);
        assert!((spec.drop[0] - 8.8).abs() < 1e-6 && (spec.drop[1] - 10.0).abs() < 1e-6);
        assert!((spec.rotation_speed - 0.02).abs() < 1e-6);
        assert!((spec.extension_speed - 0.04).abs() < 1e-6);
        // North-facing keeps the points; south turns them round.
        let north = arm_spec([0.0, 0.0], 0, &arm([0.0, -1.0], [0.0, 1.0]));
        assert_eq!((north.pickup, north.drop), ([0.0, -1.0], [0.0, 1.0]));
        let south = arm_spec([0.0, 0.0], 2, &arm([0.0, -1.0], [0.0, 1.0]));
        assert_eq!((south.pickup, south.drop), ([0.0, 1.0], [0.0, -1.0]));
    }

    /// A preview of `entity` at `pos` facing `dir`, not a ghost, buildable.
    fn preview(item: &str, entity: &str, pos: [f64; 2], dir: u8, ghost: bool) -> Preview {
        Preview {
            item: ItemId::normal(item),
            entity: entity.into(),
            pos,
            dir,
            size: [1, 1],
            verdict: Verdict::Buildable,
            ghost,
            blocked: vec![],
            pair: None,
        }
    }

    /// An entity at tile (`x`, `y`) (may be negative) with prototype `proto`, a ghost of `ghost` if given.
    fn under_at(x: i64, y: i64, proto: u32, ghost: Option<u32>, exit: bool) -> Entity {
        Entity {
            unit: 1,
            proto,
            x: x * 256 + 128,
            y: y * 256 + 128,
            dir: 4,
            copper: vec![],
            lamp: None,
            variation: None,
            tree_colour: None,
            belt_output: exit,
            amount: None,
            ghost,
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

    /// The chunks holding `list`, each entity in the chunk its tile lies in (negative tiles too).
    fn chunks_of(list: Vec<Entity>) -> HashMap<(i32, i32), Chunk> {
        let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
        for e in list {
            let tile = [e.x.div_euclid(256), e.y.div_euclid(256)];
            let key = (tile[0].div_euclid(CHUNK_SIZE as i64) as i32, tile[1].div_euclid(CHUNK_SIZE as i64) as i32);
            chunks.entry(key).or_default().entities.push(e);
        }
        chunks
    }

    #[test]
    fn a_partner_across_a_chunk_border_at_negative_tiles_is_found() {
        // Belts east: the entrance at [-1, -1] (chunk (-1, -1)) is 3 tiles behind the preview at [2, -1]
        // (chunk (0, -1)).
        let chunks = chunks_of(vec![under_at(-1, -1, 7, None, false)]);
        let found = undergrounds_in(&chunks, &[7], [2 - 6, -1 - 6], [2 + 6, -1 + 6]);
        assert_eq!(found.get(&[-1, -1]), Some(&(false, 1)));
        assert_eq!(underground_hand::belt_partner([2, -1], 1, 5, |t| found.get(&t).copied()), Some(3));
    }

    #[test]
    fn a_ghost_is_matched_by_the_id_it_stands_for_and_others_are_not() {
        // The ghost's own prototype is 9 and it stands for 7; the one standing for 8 is no underground of ours.
        let chunks = chunks_of(vec![under_at(3, 3, 9, Some(7), true), under_at(4, 3, 9, Some(8), false)]);
        let found = undergrounds_in(&chunks, &[7], [0, 0], [6, 6]);
        assert_eq!(found.get(&[3, 3]), Some(&(true, 1)));
        assert!(!found.contains_key(&[4, 3]));
    }

    #[test]
    fn a_ghost_belt_is_found_by_tile_and_kind_and_real_ones_are_not() {
        let protos: HashMap<u32, EntityProto> = [
            (7, proto("transport-belt", "transport-belt")),
            (8, proto("wall", "wall")),
            (9, proto("transport-belt", "transport-belt")),
        ]
        .into();
        let mut east = under_at(-1, -1, 9, Some(7), true);
        east.dir = 4;
        let chunks = chunks_of(vec![east, under_at(3, 3, 9, Some(8), true), under_at(4, 3, 7, None, false)]);
        assert_eq!(ghost_belt_in(&chunks, &protos, [-1, -1]), Some(1));
        assert_eq!(ghost_belt_in(&chunks, &protos, [3, 3]), None);
        assert_eq!(ghost_belt_in(&chunks, &protos, [4, 3]), None);
        assert_eq!(ghost_belt_in(&chunks, &protos, [0, 0]), None);
    }

    #[test]
    fn a_real_underground_wins_over_a_ghost_on_its_tile() {
        // Whichever order they are listed in, the real one (exit false) is the one found.
        for list in [
            vec![under_at(3, 3, 9, Some(7), true), under_at(3, 3, 7, None, false)],
            vec![under_at(3, 3, 7, None, false), under_at(3, 3, 9, Some(7), true)],
        ] {
            let found = undergrounds_in(&chunks_of(list), &[7], [0, 0], [6, 6]);
            assert_eq!(found.get(&[3, 3]), Some(&(false, 1)));
        }
    }

    #[test]
    fn a_pole_question_is_asked_once_per_item_and_spot_and_again_after_sixty_frames() {
        let asked = (ItemId::normal("small-electric-pole"), [256, 512], 10);
        let same = Some(&asked);
        assert!(!ask_due(same, &ItemId::normal("small-electric-pole"), [256, 512], 11));
        assert!(!ask_due(same, &ItemId::normal("small-electric-pole"), [256, 512], 69));
        assert!(ask_due(same, &ItemId::normal("small-electric-pole"), [256, 512], 70), "60 frames on");
        assert!(ask_due(same, &ItemId::normal("small-electric-pole"), [512, 512], 11), "another spot");
        assert!(
            ask_due(same, &ItemId::normal("medium-electric-pole"), [256, 512], 11),
            "another item at the same spot"
        );
        assert!(ask_due(None, &ItemId::normal("small-electric-pole"), [256, 512], 0));
    }

    #[test]
    fn an_answer_draws_only_for_its_item_and_spot() {
        let probe = (ItemId::normal("small-electric-pole"), [256, 512], vec![7, 9]);
        let some = Some(&probe);
        assert_eq!(probe_units(some, &ItemId::normal("small-electric-pole"), [256, 512]), Some(&[7, 9][..]));
        assert_eq!(probe_units(some, &ItemId::normal("medium-electric-pole"), [256, 512]), None);
        assert_eq!(probe_units(some, &ItemId::normal("small-electric-pole"), [0, 0]), None);
        assert_eq!(probe_units(None, &ItemId::normal("small-electric-pole"), [256, 512]), None);
    }

    /// A pole's build data for the spot rules: a square box of half-width `h`, in the group every pole shares.
    fn pole_proto(h: f64) -> BuildProto {
        BuildProto {
            kind: "electric-pole".into(),
            size: [1, 1],
            grid: 1,
            rotation: 0,
            fast_replace: Some("electric-pole".into()),
            collision_box: [[-h, -h], [h, h]],
            layers: HashSet::new(),
            tiles_only: false,
            not_self: false,
            tile_rules: vec![],
            mirrors: false,
            chiral_half: false,
            two_directions: false,
            related_underground: None,
            max_distance: 0,
            quality_mark: 1.0,
            player_made: false,
            minable: false,
        }
    }

    /// A pole named `name` in `quality` at the spot (the origin), for `spot_pole`.
    fn pole_at<'a>(name: &'a str, quality: Option<&'a str>, proto: &'a BuildProto) -> placement::OnSpot<'a> {
        placement::OnSpot { name, quality, proto, rect: placement::placed_box(proto.collision_box, 0, [0.0, 0.0]) }
    }

    #[test]
    fn a_pole_alike_on_the_spot_takes_it_and_one_the_held_pole_replaces_is_left_out() {
        let small = pole_proto(0.15);
        let s = "small-electric-pole";
        let held = pole_at(s, Some("rare"), &small);
        assert_eq!(spot_pole(&held, &pole_at(s, Some("rare"), &small)), SpotPole::Taken, "the same pole");
        assert_eq!(spot_pole(&held, &pole_at(s, None, &small)), SpotPole::Replaced, "a normal one of its name");
        let normal = pole_at(s, None, &small);
        assert_eq!(spot_pole(&normal, &pole_at(s, None, &small)), SpotPole::Taken, "a normal one takes it");
        assert_eq!(spot_pole(&normal, &pole_at(s, Some("rare"), &small)), SpotPole::Replaced);
    }

    #[test]
    fn a_medium_pole_replaces_a_small_one_in_any_quality_and_a_small_one_does_not_replace_a_medium() {
        let (small, medium) = (pole_proto(0.15), pole_proto(0.35));
        let (s, m) = ("small-electric-pole", "medium-electric-pole");
        let rare_medium = pole_at(m, Some("rare"), &medium);
        assert_eq!(spot_pole(&rare_medium, &pole_at(s, None, &small)), SpotPole::Replaced, "rare over normal");
        assert_eq!(spot_pole(&rare_medium, &pole_at(s, Some("rare"), &small)), SpotPole::Replaced, "rare over rare");
        let normal_medium = pole_at(m, None, &medium);
        assert_eq!(spot_pole(&normal_medium, &pole_at(s, None, &small)), SpotPole::Replaced, "normal over normal");
        let rare_small = pole_at(s, Some("rare"), &small);
        assert_eq!(spot_pole(&rare_small, &pole_at(m, Some("rare"), &medium)), SpotPole::Free, "a bigger box stays");
        assert_eq!(spot_pole(&rare_small, &pole_at(m, None, &medium)), SpotPole::Free, "another name, another quality");
        assert_eq!(spot_pole(&rare_medium, &pole_at(m, Some("rare"), &medium)), SpotPole::Taken, "the same pole");
    }

    #[test]
    fn a_pole_with_no_fast_replace_group_replaces_nothing_but_an_alike_one() {
        let (mut small, bare) = (pole_proto(0.15), pole_proto(0.15));
        small.fast_replace = None;
        let s = "small-electric-pole";
        let held = pole_at(s, Some("rare"), &small);
        assert_eq!(spot_pole(&held, &pole_at(s, None, &bare)), SpotPole::Free, "no group, no replacing");
        assert_eq!(spot_pole(&held, &pole_at(s, Some("rare"), &small)), SpotPole::Taken, "alike still takes it");
    }

    #[test]
    fn vehicles_and_rolling_stock_are_movers_by_type_and_nothing_else_is() {
        assert!(is_mover_type("car"));
        assert!(is_mover_type("spider-vehicle"));
        assert!(is_mover_type("locomotive"));
        assert!(is_mover_type("cargo-wagon"));
        assert!(!is_mover_type("assembling-machine"));
        assert!(!is_mover_type("transport-belt"));
    }

    #[test]
    fn the_preview_look_follows_the_verdict_and_ghosts() {
        let t = PreviewTints::default();
        let buildable = PreviewLook {
            tint: t.buildable,
            animated: true,
            marks: false,
            display: false,
            own_layers: false,
            ghost: false,
        };
        let blocked = PreviewLook {
            tint: t.not_buildable,
            animated: true,
            marks: true,
            display: false,
            own_layers: false,
            ghost: false,
        };
        let too_far = PreviewLook {
            tint: t.too_far,
            animated: true,
            marks: false,
            display: true,
            own_layers: false,
            ghost: false,
        };
        assert_eq!(preview_look(Verdict::Buildable, false, &t), buildable);
        assert_eq!(preview_look(Verdict::Blocked, false, &t), blocked);
        assert_eq!(preview_look(Verdict::TooFar, false, &t), too_far);
        // A ghost build is drawn as a buildable preview, in reach or not: the game's ghost blue is only for
        // ghosts already placed.
        assert_eq!(preview_look(Verdict::Buildable, true, &t), buildable);
        assert_eq!(preview_look(Verdict::TooFar, true, &t), buildable);
        // A blocked ghost build is drawn as blocked: red, marked.
        assert_eq!(preview_look(Verdict::Blocked, true, &t), blocked);
    }

    #[test]
    fn a_floor_out_of_reach_as_a_ghost_is_drawn_buildable() {
        let t = PreviewTints::default();
        assert_eq!(floor_tint(FloorVerdict::TooFar, true, &t), t.floor_buildable);
        assert_eq!(floor_tint(FloorVerdict::TooFar, false, &t), t.floor_too_far);
        assert_eq!(floor_tint(FloorVerdict::Blocked, true, &t), t.floor_not_buildable);
        assert_eq!(floor_tint(FloorVerdict::Blocked, false, &t), t.floor_not_buildable);
        assert_eq!(floor_tint(FloorVerdict::Same, true, &t), t.floor_same);
        assert_eq!(floor_tint(FloorVerdict::Same, false, &t), t.floor_same);
        assert_eq!(floor_tint(FloorVerdict::Buildable, true, &t), t.floor_buildable);
    }

    #[test]
    fn a_lone_splitter_gets_caps_on_both_lanes() {
        // An east splitter with nothing round it: each of its two lanes gets a start and an end cap.
        let belts = crate::belts::Belts::default();
        let caps = under_caps(&belts, "splitter", 6 * 256, 5 * 256 + 128, 4, false);
        assert_eq!(caps.len(), 4);
        for lane in [(6 * 256, 5 * 256), (6 * 256, 6 * 256)] {
            assert!(caps.contains(&(lane, BeltShape::Start)), "{lane:?}");
            assert!(caps.contains(&(lane, BeltShape::End)), "{lane:?}");
        }
    }

    #[test]
    fn an_underground_entrance_has_a_start_cap_and_an_exit_an_end_cap() {
        let belts = crate::belts::Belts::default();
        let lane = (6 * 256 + 128, 5 * 256 + 128);
        assert_eq!(under_caps(&belts, "underground-belt", lane.0, lane.1, 4, false), [(lane, BeltShape::Start)]);
        assert_eq!(under_caps(&belts, "underground-belt", lane.0, lane.1, 4, true), [(lane, BeltShape::End)]);
    }

    #[test]
    fn an_underground_with_a_belt_into_it_or_out_of_it_has_no_cap_there() {
        let mut belts = crate::belts::Belts::default();
        // A belt feeds the entrance from behind, and one takes the exit's output ahead.
        belts.add("transport-belt", 5 * 256 + 128, 5 * 256 + 128, 1);
        belts.add("transport-belt", 7 * 256 + 128, 5 * 256 + 128, 1);
        let (x, y) = (6 * 256 + 128, 5 * 256 + 128);
        assert!(under_caps(&belts, "underground-belt", x, y, 4, false).is_empty());
        assert!(under_caps(&belts, "underground-belt", x, y, 4, true).is_empty());
    }

    #[test]
    fn other_kinds_get_no_under_caps() {
        let belts = crate::belts::Belts::default();
        assert!(under_caps(&belts, "transport-belt", 0, 0, 0, false).is_empty());
    }

    #[test]
    fn a_belt_frame_steps_by_its_rate_and_wraps_at_its_count() {
        // Four frames, one a tick: frame n at tick n, and back to 0 after the last.
        assert_eq!(belt_frame(1.0, 4, 0.0), 0);
        assert_eq!(belt_frame(1.0, 4, 2.5), 2);
        assert_eq!(belt_frame(1.0, 4, 5.0), 1);
        // Half a frame a tick: two ticks for each.
        assert_eq!(belt_frame(0.5, 4, 3.0), 1);
    }

    #[test]
    fn a_ghost_belt_curves_into_a_real_belt_beside_it() {
        // A real belt moves east on (0, 1) and a ghost belt moves south on (1, 1): the ghost is fed from
        // its west side, so it curves, and its one cap (the end, nothing ahead) is a ghost too.
        // `Belts` takes 4-way directions: east 1, south 2.
        let mut ghosts = crate::belts::Belts::default();
        ghosts.add("transport-belt", 128, 256 + 128, 1);
        ghosts.add("transport-belt", 256 + 128, 256 + 128, 2);
        let ghost = Placed { ghost: true, ..belt_placed(256 + 128, 256 + 128, 8) };
        let (shaped, caps) = shape_belt(&ghosts, ghost);
        assert_eq!(shaped.belt, BeltShape::Curve { from: 3 });
        assert!(shaped.ghost);
        let caps: Vec<_> = caps.iter().flatten().collect();
        assert_eq!(caps.len(), 1);
        assert!(caps[0].ghost && caps[0].frame == 0 && caps[0].belt == BeltShape::End);
    }

    /// A transport belt picture at `x`, `y` (1/256 tiles) facing `dir16`, with nothing else on it.
    fn belt_placed(x: i64, y: i64, dir16: u8) -> Placed<'static> {
        tinted("transport-belt", "transport-belt", x, y, dir16, false, [1.0; 4], None)
    }

    #[test]
    fn a_build_command_takes_the_spot_facing_and_slot_of_the_preview() {
        let slots = [None, Some((ItemId::normal("transport-belt"), 9))];
        let hand =
            Hand { item: Some(ItemId::normal("transport-belt")), dir: 4, mirror: false, from_slot: None, stack: None };
        let p = preview("transport-belt", "transport-belt", [3.5, -0.5], 4, false);
        let Command::Build {
            item, x, y, dir, ghost, super_forced, mirror, slot, replace_exit, exit, take_belt, ..
        } = build_json_of(&p, &hand, false, &slots, false)
        else {
            panic!("not a build");
        };
        assert_eq!(
            (item.as_str(), x, y, dir, ghost, super_forced, mirror, slot),
            ("transport-belt", 896, -128, 4, false, false, false, Some(2))
        );
        assert_eq!(replace_exit, None);
        assert!(exit.is_none());
        assert!(!take_belt);
    }

    #[test]
    fn a_tile_centre_is_given_in_fixed_point() {
        assert_eq!(tile_centre_fixed([0, 0]), (128, 128));
        assert_eq!(tile_centre_fixed([5, -2]), (1408, -384));
    }

    #[test]
    fn a_ghost_build_is_super_forced_when_asked_and_takes_no_slot() {
        let slots = [None, Some((ItemId::normal("transport-belt"), 9))];
        let hand =
            Hand { item: Some(ItemId::normal("transport-belt")), dir: 4, mirror: false, from_slot: None, stack: None };
        let p = preview("transport-belt", "transport-belt", [3.5, -0.5], 4, true);
        let Command::Build { item, x, y, dir, ghost, super_forced, mirror, slot, .. } =
            build_json_of(&p, &hand, false, &slots, true)
        else {
            panic!("not a build");
        };
        assert_eq!(
            (item.as_str(), x, y, dir, ghost, super_forced, mirror, slot),
            ("transport-belt", 896, -128, 4, true, true, false, None)
        );
    }

    #[test]
    fn a_flipped_hand_mirrors_only_an_entity_that_mirrors() {
        let slots: [Slot; 0] = [];
        let hand = Hand { item: Some(ItemId::normal("pump")), dir: 0, mirror: true, from_slot: None, stack: None };
        let p = preview("pump", "pump", [0.5, 0.5], 0, false);
        let mirrored = |mirrors| match build_json_of(&p, &hand, mirrors, &slots, false) {
            Command::Build { mirror, .. } => mirror,
            _ => panic!("not a build"),
        };
        assert!(mirrored(true));
        assert!(!mirrored(false));
    }

    /// An entity of prototype `proto` at tile (`x`, `y`) with unit `unit`; `ghost` for a ghost.
    fn ent(unit: u64, proto: u32, x: f64, y: f64, dir: u8, ghost: Option<u32>) -> Entity {
        Entity {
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
            ghost,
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

    /// A prototype of `name` and `kind`.
    fn proto(name: &str, kind: &str) -> EntityProto {
        EntityProto { name: name.into(), kind: kind.into(), selection: [0.0; 4], map_colour: [0; 3] }
    }

    #[test]
    fn a_copy_finds_the_building_or_its_ghost_standing_the_same_way_in_its_place() {
        let mut world = World::default();
        let chest = ent(1, 3, 1.0, 2.0, 0, None);
        // A ghost is an entity-ghost (9) standing for the building 7.
        let ghost = ent(2, 9, 4.0, 2.0, 4, Some(7));
        world.chunks.insert((0, 0), Chunk { tiles: vec![], entities: vec![chest, ghost] });
        let near = near_round(&world, 0.0, 0.0, 8.0, 8.0);
        assert!(stands(&near, 3, 256, 512, 0, false, false), "the building itself");
        assert!(!stands(&near, 3, 256, 512, 4, false, false), "facing another way");
        assert!(!stands(&near, 3, 512, 512, 0, false, false), "another place");
        assert!(!stands(&near, 4, 256, 512, 0, false, false), "another building");
        assert!(stands(&near, 7, 1024, 512, 4, false, false), "a ghost of it");
        assert!(!stands(&near, 7, 1024, 512, 0, false, false), "a ghost facing another way");
        assert!(!stands(&near, 9, 1024, 512, 4, false, false), "the ghost's own prototype is not the building");
        assert!(!stands(&near, 3, 40 * 256, 0, 0, false, false), "a chunk with nothing in it");
    }

    #[test]
    fn a_copy_entity_lies_at_the_spot_plus_its_offset_in_sixteenths_of_a_tile() {
        let e = ClipEntity { x: -128, y: 256, ..ClipEntity::default() };
        assert_eq!(copy_place([0.5, 2.0], &e), (0, 768));
    }

    #[test]
    fn a_copy_is_ignorable_where_it_stands_and_otherwise_green_or_red_never_too_far() {
        let t = PreviewTints::default();
        assert_eq!(copy_look(true, Verdict::Blocked, &t).tint, t.ignorable, "it stands there, whatever the check says");
        assert_eq!(copy_look(true, Verdict::Buildable, &t).tint, t.ignorable);
        assert_eq!(copy_look(false, Verdict::Buildable, &t).tint, t.buildable);
        assert_eq!(copy_look(false, Verdict::Blocked, &t).tint, t.not_buildable);
        assert_eq!(copy_look(false, Verdict::TooFar, &t).tint, t.not_buildable, "never the too-far tint");
        let look = copy_look(false, Verdict::Buildable, &t);
        assert!(look.animated && !look.marks && !look.display);
    }

    #[test]
    fn a_copy_underground_stands_only_at_the_same_end_and_a_two_directions_one_half_a_turn_round() {
        let mut world = World::default();
        let underground = Entity { belt_output: true, ..ent(1, 5, 1.0, 1.0, 0, None) };
        let tank = ent(1, 6, 3.0, 1.0, 0, None);
        world.chunks.insert((0, 0), Chunk { tiles: vec![], entities: vec![underground, tank] });
        let near = near_round(&world, 0.0, 0.0, 8.0, 8.0);
        assert!(stands(&near, 5, 256, 256, 0, true, false), "the same end");
        assert!(!stands(&near, 5, 256, 256, 0, false, false), "the other end");
        assert!(stands(&near, 6, 768, 256, 8, false, true), "half a turn round, as its eighth");
        assert!(!stands(&near, 6, 768, 256, 4, false, true), "a quarter turn is another way");
        assert!(!stands(&near, 6, 768, 256, 8, false, false), "without two_directions, half a turn is another way");
    }

    /// The index of `w`'s entities round the tiles `x1..x2`, `y1..y2`, with no build data: their places only.
    fn near_round(w: &World, x1: f64, y1: f64, x2: f64, y2: f64) -> Nearby<'_> {
        Nearby::new(w, &BuildDb::default(), Rect { min: [x1, y1], max: [x2, y2] })
    }

    /// A copy's entity of prototype `proto` on tile (`tx`, `ty`) facing `dir`, placed as `copy_entity` places it.
    fn copy_ent(proto: u32, tx: i64, ty: i64, dir: u8) -> Entity {
        let record = EntityRecord { unit: 0, proto, x: tx * 256 + 128, y: ty * 256 + 128, dir, extra: None };
        Entity::from(&record)
    }

    #[test]
    fn a_copy_of_four_pipes_joins_its_neighbours_and_the_ends_are_one_sided() {
        let (w, db) = held_world(vec![]);
        let mut row: Vec<Entity> = (0..4).map(|x| copy_ent(1, x, 0, 0)).collect();
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut row);
        let joined: Vec<u8> = row.iter().map(|e| e.joined).collect();
        assert_eq!(joined, vec![E, E | W, E | W, W], "two ends, two middles");
    }

    #[test]
    fn a_copy_pipe_joins_a_pipe_of_the_world_beside_it() {
        let (w, db) = held_world(vec![under_at(-1, 0, 1, None, false)]);
        let mut pipe = vec![copy_ent(1, 0, 0, 0)];
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut pipe);
        assert_eq!(pipe[0].joined, W, "the world's pipe on its west");
    }

    /// A world with a pipe (1), a pipe-to-ground (6), a storage tank (7) and an assembler (3), each with one connection
    /// that leads into its tile from the east or the west: a pipe-to-ground's normal one leads west, its
    /// underground one east. The entities `list` are in its chunks, and nothing else.
    fn fluid_world(list: Vec<Entity>) -> (World, GraphicsDb) {
        let mut w = World::default();
        w.entity_protos.insert(1, proto("pipe", "pipe"));
        w.entity_protos.insert(3, proto("assembling-machine-1", "assembling-machine"));
        w.entity_protos.insert(6, proto("pipe-to-ground", "pipe-to-ground"));
        w.entity_protos.insert(7, proto("storage-tank", "storage-tank"));
        w.chunks = chunks_of(list);
        let dump = json!({
            "pipe": {"pipe": {"fluid_box": {"pipe_connections": [
                {"position": [0, 0], "direction": 4}, {"position": [0, 0], "direction": 12},
            ]}}},
            "pipe-to-ground": {"pipe-to-ground": {"fluid_box": {"pipe_connections": [
                {"position": [0, 0], "direction": 12},
                {"connection_type": "underground", "direction": 4, "position": [0, 0], "max_underground_distance": 10},
            ]}}},
            "storage-tank": {"storage-tank": {"fluid_box": {"pipe_connections": [
                {"position": [0, 0], "direction": 12},
            ]}}},
            "assembling-machine": {"assembling-machine-1": {"fluid_box": {"pipe_connections": [
                {"position": [0, 0], "direction": 4},
            ]}}},
        });
        (w, GraphicsDb::from_dump(&dump))
    }

    #[test]
    fn a_copy_pipe_joins_its_own_pipe_to_ground_and_tank_but_not_their_underground_side_or_a_machine() {
        // A copy pipe at (0, 0) with a pipe-to-ground to its east (its normal connection leads west into it).
        let (w, db) = fluid_world(vec![]);
        let near = near_round(&w, -2.0, -2.0, 6.0, 2.0);
        let mut row = vec![copy_ent(1, 0, 0, 0), copy_ent(6, 1, 0, 0)];
        join_copy(&w, &db, &near, &mut row);
        assert_eq!(row[0].joined, E, "a pipe-to-ground's normal connection counts");
        // The same, with a tank in the place of the pipe-to-ground.
        let mut row = vec![copy_ent(1, 0, 0, 0), copy_ent(7, 1, 0, 0)];
        join_copy(&w, &db, &near, &mut row);
        assert_eq!(row[0].joined, E, "a tank's connection counts");
        // A pipe-to-ground's underground connection leads east, into the pipe at (2, 0): no join there.
        let mut row = vec![copy_ent(6, 1, 0, 0), copy_ent(1, 2, 0, 0)];
        join_copy(&w, &db, &near, &mut row);
        assert_eq!(row[1].joined, 0, "its underground side doesn't count");
        // A copy's own assembler is not joined, and neither is a world one that isn't in use.
        let mut row = vec![copy_ent(1, 0, 0, 0), copy_ent(3, 1, 0, 0)];
        join_copy(&w, &db, &near, &mut row);
        assert_eq!(row[0].joined, 0, "a copy's machine is not joined");
        let (w, db) = fluid_world(vec![under_at(-1, 0, 3, None, false)]);
        let mut pipe = vec![copy_ent(1, 0, 0, 0)];
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut pipe);
        assert_eq!(pipe[0].joined, 0, "a world machine not in use is not joined");
    }

    #[test]
    fn a_copy_entity_facing_another_way_from_the_same_building_is_red_and_a_half_turn_of_two_directions_is_blue() {
        let t = PreviewTints::default();
        let mut w = World::default();
        // An inserter (1) facing north, and a steam engine (2) and a tank (3) facing north, all on tile (0, 0).
        let inserter = Entity { dir: 0, ..under_at(0, 0, 1, None, false) };
        let steam = Entity { dir: 0, ..under_at(0, 0, 2, None, false) };
        let tank = Entity { dir: 0, ..under_at(0, 0, 3, None, false) };
        w.chunks = chunks_of(vec![inserter.clone()]);
        let near = near_round(&w, -2.0, -2.0, 2.0, 2.0);
        let quarter = |proto, dir| ClipEntity { proto, dir, ..ClipEntity::default() };
        let at = copy_ent(1, 0, 0, 4);
        let look = |e: &ClipEntity, ent: &Entity, two: bool| copy_look_at(&near, e, ent, two, Verdict::Buildable, &t);
        assert_eq!(look(&quarter(1, 4), &at, false).tint, t.not_buildable, "an inserter turned a quarter is red");
        assert_eq!(look(&quarter(1, 0), &copy_ent(1, 0, 0, 0), false).tint, t.ignorable, "the same way stands");
        w.chunks = chunks_of(vec![steam.clone()]);
        let near = near_round(&w, -2.0, -2.0, 2.0, 2.0);
        let look = |e: &ClipEntity, ent: &Entity, two: bool| copy_look_at(&near, e, ent, two, Verdict::Buildable, &t);
        assert_eq!(look(&quarter(2, 4), &at, true).tint, t.not_buildable, "a steam engine turned a quarter is red");
        w.chunks = chunks_of(vec![tank.clone()]);
        let near = near_round(&w, -2.0, -2.0, 2.0, 2.0);
        let look = |e: &ClipEntity, ent: &Entity, two: bool| copy_look_at(&near, e, ent, two, Verdict::Buildable, &t);
        assert_eq!(look(&quarter(3, 8), &at, true).tint, t.ignorable, "a tank turned half round is the same way: blue");
        assert_eq!(look(&quarter(3, 8), &at, false).tint, t.not_buildable, "without two_directions it is another way");
    }

    #[test]
    fn a_copy_of_walls_joins_each_other_and_a_lone_wall_joins_nothing() {
        let (mut w, db) = held_world(vec![]);
        w.entity_protos.insert(6, proto("stone-wall", "wall"));
        w.entity_protos.insert(7, proto("gate", "gate"));
        let mut row = vec![copy_ent(6, 0, 0, 0), copy_ent(6, 1, 0, 0), copy_ent(6, 2, 0, 0)];
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut row);
        let joined: Vec<u8> = row.iter().map(|e| e.joined).collect();
        assert_eq!(joined, vec![E, E | W, W]);
        assert_eq!(wall_piece(joined[1]), "straight_horizontal");
        assert_eq!(wall_piece(joined[0]), "ending_right");
        let mut lone = vec![copy_ent(6, 5, 0, 0)];
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut lone);
        assert_eq!(wall_piece(lone[0].joined), "single");
        // A vertical gate under a wall: the wall joins it on the south, and the gate joins the wall.
        let mut pair = vec![copy_ent(6, 0, 0, 0), copy_ent(7, 0, 1, 0)];
        join_copy(&w, &db, &near_round(&w, -2.0, -2.0, 6.0, 2.0), &mut pair);
        assert_eq!(pair[0].joined, S << 4, "the gate on its south, in the high bits");
        assert_eq!(pair[1].joined, N, "the wall on its north");
    }

    /// A world of chests with `per_chunk` a chunk, in chunks -1 to 3 on each axis, grass everywhere.
    fn timing_world(per_chunk: usize) -> World {
        let mut w = World::default();
        w.entity_protos.insert(1, proto("wooden-chest", "container"));
        w.tile_protos.insert(1, TileProto { name: "grass-1".into(), map_colour: [0; 3] });
        let side = (per_chunk as f64).sqrt().ceil() as i64;
        let step = (CHUNK_SIZE as i64 / side.max(1)).max(1);
        for cx in -1..=3i64 {
            for cy in -1..=3i64 {
                let mut entities = Vec::new();
                'grid: for j in 0..side {
                    for i in 0..side {
                        if entities.len() == per_chunk {
                            break 'grid;
                        }
                        let (tx, ty) = (cx * CHUNK_SIZE as i64 + i * step, cy * CHUNK_SIZE as i64 + j * step);
                        let record = EntityRecord {
                            unit: 0,
                            proto: 1,
                            x: tx * 256 + 128,
                            y: ty * 256 + 128,
                            dir: 0,
                            extra: None,
                        };
                        entities.push(Entity::from(&record));
                    }
                }
                w.chunks.insert((cx as i32, cy as i32), Chunk { tiles: vec![1; TILES_PER_CHUNK], entities });
            }
        }
        w
    }

    /// A held copy of `n` chests in a square of odd side, with its middle at the spot.
    fn chest_copy(n: usize) -> Clip {
        let side = (n as f64).sqrt().ceil() as i64;
        let entities = (0..n as i64)
            .map(|i| ClipEntity {
                proto: 1,
                x: ((i % side) - side / 2) * 256,
                y: ((i / side) - side / 2) * 256,
                ..ClipEntity::default()
            })
            .collect();
        Clip {
            entities,
            tiles: Vec::new(),
            size: [side as u32, side as u32],
            part: 1,
            parts: 1,
            slot: None,
            ..Clip::default()
        }
    }

    /// The timing table of a held copy's frame work (see `copy_pieces`): 500 and 3,000 chests in the hand over 0, 100
    /// and 1,000 chests a chunk. Prints each time, the best of five runs after one warm-up. Run it in release:
    /// `cargo test --release -p unleashed -- --ignored --nocapture copy_timing_table`. It checks no time.
    #[test]
    #[ignore = "a timing table: run in release with --ignored --nocapture"]
    fn copy_timing_table() {
        let t = PreviewTints::default();
        let db = GraphicsDb::from_dump(&json!({
            "tile": {"grass-1": {"collision_mask": {"layers": {"ground_tile": true}}}},
            "container": {"wooden-chest": {
                "collision_box": [[-0.35, -0.35], [0.35, 0.35]],
                "collision_mask": {"layers": {"object": true}},
            }},
        }));
        let view = [-1000.0, -1000.0, 1000.0, 1000.0];
        let spot = [48.5, 48.5];
        println!("copy_pieces per frame, best of 5 after a warm-up (no drawing):");
        println!("{:>6} {:>10} {:>10} {:>10}", "copy", "per chunk", "best ms", "mean ms");
        for n in [500usize, 3000] {
            let clip = chest_copy(n);
            let side = clip.size[0];
            for per in [0usize, 100, 1000] {
                let w = timing_world(per);
                let mut best = f64::MAX;
                let mut total = 0.0;
                for run in 0..6 {
                    let start = std::time::Instant::now();
                    let draw = copy_pieces(&w, &db, &clip, 0, false, (spot, [side, side]), &t, view);
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    std::hint::black_box(&draw);
                    if run > 0 {
                        best = best.min(ms);
                        total += ms;
                    }
                }
                println!("{n:>6} {per:>10} {best:>10.2} {:>10.2}", total / 5.0);
            }
        }
    }

    #[test]
    fn the_preview_drops_shadows_and_lights_and_takes_ghost_and_display_off_the_rest() {
        let sprite = |flags: u32| SpriteInstance { flags, ..Default::default() };
        let kept = preview_flags(&[
            sprite(0),
            sprite(SPRITE_SHADOW),
            sprite(SPRITE_LIGHT),
            sprite(SPRITE_GHOST | unleashed_render::SPRITE_MASKED),
            sprite(SPRITE_DISPLAY),
            sprite(unleashed_render::SPRITE_GHOST_PLACED),
        ]);
        let flags: Vec<u32> = kept.iter().map(|s| s.flags).collect();
        assert_eq!(
            flags,
            vec![0, unleashed_render::SPRITE_MASKED, 0, unleashed_render::SPRITE_GHOST_PLACED],
            "the shadow and the light are gone, and a placed ghost keeps its flag"
        );
    }

    #[test]
    fn a_copy_has_rails_when_one_of_its_entities_is_a_rail_type() {
        let mut world = World::default();
        world.entity_protos.insert(1, proto("straight-rail", "straight-rail"));
        world.entity_protos.insert(2, proto("wooden-chest", "container"));
        let copy = |proto| Clip {
            entities: vec![ClipEntity { proto, ..ClipEntity::default() }],
            size: [1, 1],
            numbers: vec![1],
            ..Clip::default()
        };
        assert!(clip_has_rails(&world, &copy(1)));
        assert!(!clip_has_rails(&world, &copy(2)));
        assert!(!clip_has_rails(&world, &copy(9)), "an unknown prototype is no rail");
    }

    #[test]
    fn a_blueprints_things_keep_their_numbers_and_their_boxes_from_the_middle_for_odd_and_even_copies() {
        let mut world = World::default();
        let mut chest = proto("wooden-chest", "container");
        chest.selection = [-0.5, -0.5, 0.5, 0.5];
        world.entity_protos.insert(3, chest);
        let copy = |size: u32| Clip {
            entities: vec![
                ClipEntity { proto: 3, ..ClipEntity::default() },
                ClipEntity { proto: 3, x: 128, ..ClipEntity::default() },
                // Its prototype is unknown: it is not a thing.
                ClipEntity { proto: 9, y: 128, ..ClipEntity::default() },
            ],
            tiles: vec![unleashed_protocol::ClipTile { name: "stone-path".into(), x: -128, y: -128 }],
            size: [size, size],
            numbers: vec![4, 5, 6],
            tile_numbers: vec![2],
            ..Clip::default()
        };
        let odd = blueprint_things(&world, &copy(3));
        assert_eq!(odd, blueprint_things(&world, &copy(2)), "the boxes do not depend on the copy's size");
        assert_eq!(
            odd,
            vec![
                PreviewThing { part: Part::Entity, number: 4, sel: [-0.5, -0.5, 0.5, 0.5] },
                PreviewThing { part: Part::Entity, number: 5, sel: [0.0, -0.5, 1.0, 0.5] },
                PreviewThing { part: Part::Tile, number: 2, sel: [-1.0, -1.0, 0.0, 0.0] },
            ]
        );
    }

    #[test]
    fn copy_joins_leaves_out_the_unknown_and_keeps_the_places_in_the_clip() {
        let (w, db) = held_world(Vec::new());
        let entities = vec![
            (0, ClipEntity { proto: 99, ..ClipEntity::default() }),
            (1, ClipEntity { proto: 1, x: 256, ..ClipEntity::default() }),
        ];
        let (kept, ents, _) = copy_joins(&w, &db, &Nearby::empty(), entities, [0.5, 0.5]);
        assert_eq!(kept.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1]);
        assert_eq!((ents[0].x, ents[0].y), (384, 128), "the middle at (0.5, 0.5) plus the entity's 1 tile");
    }

    #[test]
    fn a_blueprint_copy_joins_no_pipe_of_the_world_beside_it() {
        let (w, db) = held_world(vec![under_at(-1, 0, 1, None, false)]);
        let copy = || vec![(0, ClipEntity { proto: 1, ..ClipEntity::default() })];
        let (_, alone, _) = copy_joins(&w, &db, &Nearby::empty(), copy(), [0.5, 0.5]);
        assert_eq!(alone[0].joined, 0, "the world's pipe is not in the preview's grid");
        // The same copy beside the world's pipe does join it.
        let near = near_round(&w, -2.0, -2.0, 6.0, 2.0);
        let (_, beside, _) = copy_joins(&w, &db, &near, copy(), [0.5, 0.5]);
        assert_eq!(beside[0].joined, W, "the world's pipe on its west, as a held copy joins it");
    }

    #[test]
    fn two_belts_of_a_copy_end_to_end_have_no_cap_between_them() {
        let mut world = World::default();
        world.entity_protos.insert(3, proto("transport-belt", "transport-belt"));
        // Two belts facing east, one tile apart, with the copy's middle on a tile's middle.
        let belt = |x: i64| ClipEntity { proto: 3, x, y: 0, dir: 4, ..ClipEntity::default() };
        let mut belts = crate::belts::Belts::default();
        add_copy_belts(&mut belts, &world, &[belt(-128), belt(128)], [0.5, 0.5]);
        assert!(!belts.pieces((0, 0), 1).end_cap, "the belt ahead takes the end cap's place");
        assert!(!belts.pieces((1, 0), 1).start_cap, "the belt behind takes the start cap's place");
        assert!(belts.pieces((5, 5), 1).start_cap && belts.pieces((5, 5), 1).end_cap, "a lone belt has both caps");
    }

    /// A target naming `unit`, or a unitless one at prototype `proto` and tile (`x`, `y`).
    fn target(unit: u64, proto: u32, x: f64, y: f64) -> Target {
        Target { unit, proto, x: (x * 256.0).round() as i64, y: (y * 256.0).round() as i64 }
    }

    /// A world with a chest (unit 7) and a ghost of a chest (unit 8) in chunk (0, 0), and a chest
    /// (unit 9) in chunk (-1, -1).
    fn chest_world() -> World {
        let mut w = World::default();
        w.entity_protos.insert(3, proto("wooden-chest", "container"));
        w.entity_protos.insert(9, proto("entity-ghost", "entity-ghost"));
        let chest = ent(7, 3, 12.0, 12.0, 0, None);
        let ghost = ent(8, 9, 20.0, 12.0, 4, Some(3));
        w.chunks.insert((0, 0), Chunk { tiles: vec![], entities: vec![chest, ghost] });
        w.chunks.insert((-1, -1), Chunk { tiles: vec![], entities: vec![ent(9, 3, -10.0, -10.0, 8, None)] });
        w
    }

    #[test]
    fn a_hovered_entity_resolves_to_its_name_and_facing() {
        let w = chest_world();
        assert_eq!(target_entity(&w, &target(7, 3, 12.0, 12.0)), Some(("wooden-chest".into(), 0, None)));
        assert_eq!(target_entity(&w, &target(9, 3, -10.0, -10.0)), Some(("wooden-chest".into(), 8, None)));
        assert_eq!(target_entity(&w, &target(99, 3, 12.0, 12.0)), None);
    }

    #[test]
    fn a_ghost_resolves_to_the_entity_it_stands_for_with_its_own_facing() {
        let w = chest_world();
        assert_eq!(target_entity(&w, &target(8, 9, 20.0, 12.0)), Some(("wooden-chest".into(), 4, None)));
    }

    #[test]
    fn a_hovered_building_or_ghost_names_its_quality() {
        let mut w = chest_world();
        // The ghost is the second entity of chunk (0, 0): a rare ghost of the chest.
        w.chunks.get_mut(&(0, 0)).unwrap().entities[1].quality = Some("rare".into());
        assert_eq!(target_entity(&w, &target(8, 9, 20.0, 12.0)), Some(("wooden-chest".into(), 4, Some("rare".into()))));
        assert_eq!(
            target_entity(&w, &target(7, 3, 12.0, 12.0)),
            Some(("wooden-chest".into(), 0, None)),
            "a normal chest"
        );
    }

    #[test]
    fn a_fast_transfer_passes_over_ghosts_and_what_grows_on_the_map() {
        let mut w = chest_world();
        assert!(is_building(&w, &target(7, 3, 12.0, 12.0)), "a chest");
        assert!(!is_building(&w, &target(8, 9, 20.0, 12.0)), "a chest's ghost");
        assert!(!is_building(&w, &target(99, 3, 12.0, 12.0)), "nothing there");
        w.entity_protos.get_mut(&3).unwrap().kind = "tree".into();
        assert!(!is_building(&w, &target(7, 3, 12.0, 12.0)), "a tree");
    }

    #[test]
    fn a_car_is_built_and_named_facing_north_and_another_mover_is_not() {
        let mut w = chest_world();
        w.entity_protos.insert(5, proto("car", "car"));
        w.entity_protos.insert(6, proto("character", "character"));
        w.movers.insert(40, unleashed_world::Mover { proto: 5, x: 2560, y: 2560, orientation: Some(250) });
        w.movers.insert(41, unleashed_world::Mover { proto: 6, x: 2560, y: 2560, orientation: None });
        assert!(is_building(&w, &target(40, 5, 10.0, 10.0)), "a car");
        assert_eq!(
            target_entity(&w, &target(40, 5, 10.0, 10.0)),
            Some(("car".into(), 0, None)),
            "facing north, whatever its turn"
        );
        assert!(!is_building(&w, &target(41, 6, 10.0, 10.0)), "a character is not built");
    }

    #[test]
    fn a_paste_from_a_moved_car_takes_its_place_and_is_not_onto_itself() {
        let mut w = chest_world();
        w.entity_protos.insert(5, proto("car", "car"));
        w.movers.insert(40, unleashed_world::Mover { proto: 5, x: 3000, y: 2000, orientation: None });
        let copied = target(40, 5, 10.0, 10.0);
        let got = paste_source(&w, copied, target(7, 3, 12.0, 12.0)).expect("another entity");
        assert_eq!((got.unit, got.x, got.y), (40, 3000, 2000), "the car's current place, not where it was copied");
        assert_eq!(paste_source(&w, copied, target(40, 5, 12.0, 12.0)), None, "the car itself, moved or not");
        let chest = target(7, 3, 12.0, 12.0);
        assert_eq!(paste_source(&w, chest, target(8, 9, 20.0, 12.0)), Some(chest), "a building keeps its place");
    }

    #[test]
    fn a_unitless_target_is_found_by_prototype_and_position() {
        let w = chest_world();
        assert_eq!(target_entity(&w, &target(0, 3, 12.0, 12.0)), Some(("wooden-chest".into(), 0, None)));
        assert_eq!(target_entity(&w, &target(0, 3, 13.0, 12.0)), None);
    }

    #[test]
    fn a_tinted_splitter_is_a_splitter_and_not_underground() {
        let p = tinted("splitter", "splitter", 0, 0, 0, false, [1.0; 4], None);
        assert!(p.splitter);
        assert!(!p.underground);
    }

    #[test]
    fn a_tinted_underground_keeps_its_output_end() {
        let p = tinted("underground-belt", "underground-belt", 0, 0, 0, true, [1.0; 4], None);
        assert!(p.underground);
        assert!(!p.splitter);
        assert!(p.belt_output);
        let input = tinted("underground-belt", "underground-belt", 0, 0, 0, false, [1.0; 4], None);
        assert!(!input.belt_output);
    }

    #[test]
    fn a_tinted_chest_has_no_belt_flags() {
        let p = tinted("wooden-chest", "container", 0, 0, 0, false, [1.0; 4], None);
        assert!(!p.splitter);
        assert!(!p.underground);
        assert!(!p.belt_output);
    }

    #[test]
    fn a_turned_head_is_a_ghost_only_when_it_is_not_a_real_belt() {
        assert!(!head_turn_ghost(true, true), "a real head is turned by a real build");
        assert!(head_turn_ghost(true, false));
        assert!(!head_turn_ghost(false, false));
        assert!(!head_turn_ghost(false, true));
    }

    #[test]
    fn joint_looks_gives_each_kind_its_piece() {
        use crate::joints::{E, N, S, W};
        let none = Joints::default();
        let look = |kind, dir16, joined| joint_looks(kind, 128, 128, dir16, joined, &none);
        assert_eq!(look("pipe", 0, N | E).0, Some("corner_up_right"));
        // No pipes beside it in the view, so its straight run has a window.
        assert_eq!(look("infinity-pipe", 0, E | W).0, Some("straight_horizontal_window"));
        assert_eq!(look("pipe", 0, 0).0, Some("straight_vertical_single"));
        assert_eq!(look("heat-pipe", 0, N | S).0, Some("straight_vertical"));
        assert_eq!(look("heat-pipe", 0, 0).0, Some("single"));
        assert_eq!(look("wall", 0, E | S | W).0, Some("t_up"));
        assert_eq!(look("wall", 0, E | S | W | 0x20).1.gates, E, "a joined gate's side, from the high bits");
        assert_eq!(look("gate", 0, 0).0, Some("vertical_animation"));
        assert_eq!(look("gate", 8, 0).0, Some("vertical_animation"), "south is vertical too");
        assert_eq!(look("gate", 4, 0).0, Some("horizontal_animation"));
        assert_eq!(look("gate", 12, 0).0, Some("horizontal_animation"), "west is horizontal too");
        assert!(look("gate", 0, S).1.patch, "a wall south of a vertical gate");
        assert!(!look("gate", 4, S).1.patch, "a horizontal gate has no patch");
        assert_eq!(look("transport-belt", 0, N | S), (None, WallExtras::default()), "other kinds have no piece");
    }

    /// A world with the prototypes of `held_joined`'s tests (1 pipe, 2 ghost, 3 assembler, 4 heat pipe,
    /// 5 reactor) and the entities `list` in its chunks, and the graphics database of their dump.
    fn held_world(list: Vec<Entity>) -> (World, GraphicsDb) {
        let mut w = World::default();
        w.entity_protos.insert(1, proto("pipe", "pipe"));
        w.entity_protos.insert(2, proto("entity-ghost", "entity-ghost"));
        w.entity_protos.insert(3, proto("assembling-machine-1", "assembling-machine"));
        w.entity_protos.insert(4, proto("heat-pipe", "heat-pipe"));
        w.entity_protos.insert(5, proto("reactor", "reactor"));
        w.chunks = chunks_of(list);
        let boxed = json!([[-0.4, -0.4], [0.4, 0.4]]);
        let picture = json!({"filename": "t.png", "width": 32, "height": 32});
        let dump = json!({
            "pipe": {"pipe": {"collision_box": boxed.clone(), "fluid_box": {"pipe_connections": [
                {"position": [0, 0], "direction": 0}, {"position": [0, 0], "direction": 4},
                {"position": [0, 0], "direction": 8}, {"position": [0, 0], "direction": 12},
            ]}}},
            "assembling-machine": {"assembling-machine-1": {"collision_box": boxed.clone(), "fluid_box": {
                "pipe_connections": [{"flow_direction": "input", "direction": 8, "position": [0, 1]}]
            }}},
            "heat-pipe": {"heat-pipe": {"type": "heat-pipe", "collision_box": boxed.clone(), "picture": picture.clone(),
                "heat_buffer": {"connections": [
                    {"position": [0, 0], "direction": 0}, {"position": [0, 0], "direction": 4},
                    {"position": [0, 0], "direction": 8}, {"position": [0, 0], "direction": 12},
                ]}}},
            "reactor": {"reactor": {"type": "reactor", "collision_box": boxed, "picture": picture,
                "heat_buffer": {"connections": [{"position": [0, 1], "direction": 8}]}}},
        });
        (w, GraphicsDb::from_dump(&dump))
    }

    #[test]
    fn a_held_pipe_joins_the_pipes_on_either_side() {
        let (w, db) = held_world(vec![under_at(-1, 0, 1, None, false), under_at(1, 0, 1, None, false)]);
        assert_eq!(held_joined(&w, &db, "pipe", 128, 128), E | W);
        assert_eq!(held_joined(&w, &db, "infinity-pipe", 128, 128), E | W, "infinity pipes join the same way");
    }

    #[test]
    fn a_ghost_pipe_joins_the_held_pipe_by_the_pipe_it_stands_for() {
        // A ghost pipe to the north leads south into the held tile.
        let (w, db) = held_world(vec![under_at(0, -1, 2, Some(1), false)]);
        assert_eq!(held_joined(&w, &db, "pipe", 128, 128), N);
    }

    #[test]
    fn a_machine_connection_counts_only_when_the_bridge_says_it_is_in_use() {
        // A machine on tile (0, -2), facing north, with its connection leading south into the held tile (0, 0).
        let machine = Entity { dir: 0, ..under_at(0, -2, 3, None, false) };
        let (w, db) = held_world(vec![machine.clone()]);
        assert_eq!(held_joined(&w, &db, "pipe", 128, 128), 0, "not in use");
        let open = Entity { fluid_open: vec![[0, 512]], ..machine.clone() };
        let (w, db) = held_world(vec![open]);
        assert_eq!(held_joined(&w, &db, "pipe", 128, 128), N, "its open connection leads in");
        let joined = Entity { fluid_joined: vec![[0, 512]], ..machine };
        let (w, db) = held_world(vec![joined]);
        assert_eq!(held_joined(&w, &db, "pipe", 128, 128), N, "or its joined one");
    }

    #[test]
    fn a_held_wall_or_gate_is_joined_to_nothing() {
        let (w, db) = held_world(vec![under_at(-1, 0, 1, None, false), under_at(1, 0, 1, None, false)]);
        assert_eq!(held_joined(&w, &db, "wall", 128, 128), 0);
        assert_eq!(held_joined(&w, &db, "gate", 128, 128), 0);
    }

    #[test]
    fn a_held_heat_pipe_joins_a_heat_pipe_and_a_connection_turned_east() {
        // A heat pipe west of the held tile leads east into it. A reactor on tile (2, 0), turned east, has
        // its connection at (1, 0) leading west into it.
        let reactor = Entity { dir: 4, ..under_at(2, 0, 5, None, false) };
        let (w, db) = held_world(vec![under_at(-1, 0, 4, None, false), reactor]);
        assert_eq!(held_joined(&w, &db, "heat-pipe", 128, 128), E | W);
        assert_eq!(heat_pipe_piece(held_joined(&w, &db, "heat-pipe", 128, 128)), "straight_horizontal");
        // A held heat pipe takes no fluid ends: the pipe beside it doesn't count.
        let (w, db) = held_world(vec![under_at(-1, 0, 1, None, false)]);
        assert_eq!(held_joined(&w, &db, "heat-pipe", 128, 128), 0);
    }

    #[test]
    fn a_real_pipes_cover_is_drawn_only_towards_a_ghost() {
        // A ghost pipe on tile (0, 1), south of the real pipe on tile (0, 0), on the object pass.
        let sort = (3, RenderLayer::Object);
        let mut joints = Joints::default();
        joints.add_ghost_end([0.5, 1.5], sort);
        let pipe = Entity { joined: S, ..under_at(0, 0, 1, None, false) };
        assert_eq!(cover_ends(&pipe, "pipe", &joints), vec![([0, 256], sort)], "a cover towards the ghost");
        let beside = Entity { joined: E | S, ..pipe.clone() };
        assert_eq!(cover_ends(&beside, "pipe", &joints), vec![([0, 256], sort)], "only the side that meets the ghost");
        assert!(cover_ends(&pipe, "pipe", &Joints::default()).is_empty(), "a real pipe there: no cover");
        let ghost = Entity { ghost: Some(1), ..pipe.clone() };
        assert!(cover_ends(&ghost, "pipe", &joints).is_empty(), "a ghost has none");
    }

    #[test]
    fn a_pipe_to_ground_with_a_ghost_to_the_south_has_its_cover_there() {
        let sort = (0, RenderLayer::Floor);
        let mut joints = Joints::default();
        joints.add_ghost_end([0.5, 1.5], sort);
        let ground = Entity { fluid_joined: vec![[0, 256]], ..under_at(0, 0, 1, None, false) };
        assert_eq!(cover_ends(&ground, "pipe-to-ground", &joints), vec![([0, 256], sort)]);
    }

    #[test]
    fn a_ground_items_picture_is_the_same_for_the_same_item_and_spot() {
        assert_eq!(ground_variation(7, [256, -512]), ground_variation(7, [256, -512]));
    }

    #[test]
    fn a_ground_item_along_a_row_shows_all_four_pictures() {
        let shown: std::collections::HashSet<u32> = (0..32).map(|i| ground_variation(1, [i * 256, 0]) % 4).collect();
        assert_eq!(shown.len(), 4, "coal has four pictures, and each shows somewhere along the row");
    }

    #[test]
    fn a_thrown_capsule_in_hand_shows_its_range_round_the_character() {
        let grenade = CapsuleLook { on_self: false, range: 15.0, cooldown: 30.0 };
        let fish = CapsuleLook { on_self: true, range: 0.0, cooldown: 30.0 };
        let me = Some([3.5, -2.0]);
        assert_eq!(range_circle(true, Some(grenade), me), Some(([3.5, -2.0], 15.0)));
        let cliffs = CapsuleLook { on_self: false, range: 10.0, cooldown: 60.0 };
        assert_eq!(range_circle(true, Some(cliffs), me), Some(([3.5, -2.0], 10.0)));
        assert_eq!(range_circle(true, Some(fish), me), None, "a fish has no circle");
        assert_eq!(range_circle(true, None, me), None, "an empty hand or another item");
        assert_eq!(range_circle(false, Some(grenade), me), None, "spectating");
        assert_eq!(range_circle(true, Some(grenade), None), None, "no character");
        let no_range = CapsuleLook { on_self: false, range: 0.0, cooldown: 0.0 };
        assert_eq!(range_circle(true, Some(no_range), me), None, "a capsule with no range");
    }

    /// The ranks the tests give qualities: normal, uncommon and rare by level; anything else is unknown.
    fn rank(q: &str) -> Option<(u32, String)> {
        match q {
            "normal" => Some((0, "a".into())),
            "uncommon" => Some((1, "b".into())),
            "rare" => Some((2, "c".into())),
            _ => None,
        }
    }

    #[test]
    fn the_quality_steps_to_the_next_held_one_up_or_down_and_stops_at_the_ends() {
        let main = vec![
            Some((ItemId::normal("gear"), 5)),
            Some((ItemId::new("gear", "rare"), 2)),
            None,
            Some((ItemId::new("gear", "uncommon"), 1)),
        ];
        let uncommon = ItemId::new("gear", "uncommon");
        assert_eq!(quality_step(&ItemId::normal("gear"), &main, rank, true), Some(3), "the uncommon one");
        assert_eq!(quality_step(&uncommon, &main, rank, true), Some(1), "the rare one");
        assert_eq!(quality_step(&uncommon, &main, rank, false), Some(0), "the normal one");
        assert_eq!(quality_step(&ItemId::new("gear", "rare"), &main, rank, true), None, "no wrap at the top");
        assert_eq!(quality_step(&ItemId::normal("gear"), &main, rank, false), None, "no wrap at the bottom");
    }

    #[test]
    fn the_quality_only_counts_the_same_item_and_known_qualities() {
        let main = vec![
            Some((ItemId::new("gear", "rare"), 2)),
            Some((ItemId::new("plate", "uncommon"), 3)),
            Some((ItemId::new("gear", "mystery"), 1)),
        ];
        assert_eq!(
            quality_step(&ItemId::normal("gear"), &main, rank, true),
            Some(0),
            "the plate and the mystery aren't"
        );
        assert_eq!(quality_step(&ItemId::new("plate", "uncommon"), &main, rank, true), None, "no higher plate");
        assert_eq!(quality_step(&ItemId::normal("plate"), &main, rank, true), Some(1), "the uncommon plate is higher");
        assert_eq!(quality_step(&ItemId::new("gear", "mystery"), &main, rank, false), None, "unknown: never stepped");
    }

    #[test]
    fn the_quality_takes_the_first_slot_of_that_quality_and_an_item_from_a_chest_steps_from_the_inventory() {
        let main = vec![
            None,
            Some((ItemId::new("gear", "rare"), 1)),
            Some((ItemId::new("gear", "rare"), 9)),
            Some((ItemId::normal("gear"), 5)),
        ];
        assert_eq!(quality_step(&ItemId::normal("gear"), &main, rank, true), Some(1), "the first rare slot");
        let from_chest = ItemId::new("gear", "uncommon");
        assert_eq!(quality_step(&from_chest, &main, rank, true), Some(1), "the inventory's rare is above it");
        assert_eq!(quality_step(&from_chest, &main, rank, false), Some(3), "and its normal is below");
    }

    /// Build data for an entity prototype with the given flags (the rest as a plain square building).
    fn build_proto(player_made: bool, minable: bool) -> BuildProto {
        BuildProto {
            kind: "test".into(),
            size: [1, 1],
            grid: 1,
            rotation: 4,
            fast_replace: None,
            collision_box: [[-0.5, -0.5], [0.5, 0.5]],
            layers: HashSet::new(),
            tiles_only: false,
            not_self: false,
            tile_rules: vec![],
            mirrors: false,
            chiral_half: false,
            two_directions: false,
            related_underground: None,
            max_distance: 0,
            quality_mark: 1.0,
            player_made,
            minable,
        }
    }

    /// An entity of prototype `proto` at the tile `(x, y)`, as a ghost of `ghost` when given.
    fn entity_at(proto: u32, x: f64, y: f64, ghost: Option<u32>) -> Entity {
        Entity {
            unit: 0,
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
            ghost,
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

    /// A world with a chest (10), a ghost of it (11), a tree (12), a cargo wagon (13, drawn as car unit 7), and the
    /// build data of the chest, the tree and the wagon. The chest is at (2, 2), its ghost at (3, 3), the tree at
    /// (1, 1), and a chest far off at (100, 100) in a chunk of its own.
    fn drag_world() -> (World, BuildDb) {
        let mut world = World::default();
        let protos = [
            (10, "wooden-chest", "container"),
            (11, "entity-ghost", "entity-ghost"),
            (12, "tree-01", "tree"),
            (13, "cargo-wagon", "cargo-wagon"),
        ];
        for (id, name, kind) in protos {
            let selection = [-0.5, -0.5, 0.5, 0.5].map(|v| v as f32);
            let proto = EntityProto { name: name.into(), kind: kind.into(), selection, map_colour: [0, 0, 0] };
            world.entity_protos.insert(id, proto);
        }
        let mut near = Chunk { tiles: vec![], entities: vec![entity_at(10, 2.0, 2.0, None)] };
        near.entities.push(entity_at(11, 3.0, 3.0, Some(10)));
        near.entities.push(entity_at(12, 1.0, 1.0, None));
        world.chunks.insert((0, 0), near);
        world.chunks.insert((3, 3), Chunk { tiles: vec![], entities: vec![entity_at(10, 100.0, 100.0, None)] });
        world.movers.insert(7, Mover { proto: 13, x: 5 * 256, y: 5 * 256, orientation: Some(0) });
        let mut db = BuildDb::default();
        db.entities.insert("wooden-chest".into(), build_proto(true, true));
        db.entities.insert("tree-01".into(), build_proto(false, true));
        db.entities.insert("cargo-wagon".into(), build_proto(true, true));
        (world, db)
    }

    #[test]
    fn a_drag_takes_the_building_and_ghost_with_the_copy_and_all_four_with_deconstruction() {
        let (world, db) = drag_world();
        let cars = [DrawnCar { unit: 7, pos: [5.0, 5.0], orientation: 0 }];
        let area = [0.0, 0.0, 8.0, 8.0];
        let things = drag_things(&world, &db, &cars, area);
        assert_eq!(things.len(), 4, "the chest, its ghost, the tree and the wagon; not the far chest");
        assert_eq!(area::boxes(Tool::Copy, area, &things).len(), 2, "the copy takes the chest and its ghost");
        assert_eq!(area::boxes(Tool::Deconstruct, area, &things).len(), 4, "deconstruction takes all four");
    }

    #[test]
    fn an_upgrade_drag_boxes_what_upgrades_what_downgrades_and_what_is_marked_in_view() {
        let (mut world, mut db) = drag_world();
        let area = [0.0, 0.0, 8.0, 8.0];
        // Plain: the wooden chests have an upgrade, so the chest and its ghost are boxed.
        db.upgrades.insert("wooden-chest".into(), "iron-chest".into());
        assert_eq!(upgrade_shapes(&world, &db, area, area, area::DragKind::Plain).len(), 2);
        // Reverse: a wooden chest is a target only of a steel chest's upgrade, which there is none of here.
        assert!(upgrade_shapes(&world, &db, area, area, area::DragKind::Reverse).is_empty());
        db.upgrades.insert("steel-chest".into(), "wooden-chest".into());
        assert_eq!(upgrade_shapes(&world, &db, area, area, area::DragKind::Reverse).len(), 2);
        // Shift: only the entities marked for upgrade.
        assert!(upgrade_shapes(&world, &db, area, area, area::DragKind::Shift).is_empty());
        world.chunks.get_mut(&(0, 0)).expect("the near chunk").entities[0].upgrade = Some((5, None));
        assert_eq!(upgrade_shapes(&world, &db, area, area, area::DragKind::Shift).len(), 1, "the marked chest");
        // The chests are out of view, so none is boxed.
        assert_eq!(upgrade_shapes(&world, &db, area, [0.0, 0.0, 1.0, 1.0], area::DragKind::Plain).len(), 0);
    }

    #[test]
    fn a_drag_looks_at_the_chunks_next_to_its_area_in_either_walk() {
        let (mut world, db) = drag_world();
        // A chest in the chunk to the west, whose box reaches into the area from its position at (-0.3, 2).
        world.chunks.insert((-1, 0), Chunk { tiles: vec![], entities: vec![entity_at(10, -0.3, 2.0, None)] });
        let area = [0.0, 0.0, 8.0, 8.0];
        // Three loaded chunks against the nine the area's margin asks for: the loaded chunks are walked.
        assert_eq!(drag_things(&world, &db, &[], area).len(), 4, "walked: the neighbour's chest is found");
        // Ten empty chunks more: now the chunks are looked up one by one, and the neighbour is still found.
        for x in 0..10 {
            world.chunks.insert((x, 20), Chunk { tiles: vec![], entities: vec![] });
        }
        assert_eq!(drag_things(&world, &db, &[], area).len(), 4, "looked up: the neighbour's chest is found");
        let far = [100.0, 100.0, 101.0, 101.0];
        assert_eq!(drag_things(&world, &db, &[], far).len(), 1, "the chest far off");
    }

    #[test]
    fn a_building_out_of_view_gives_no_box_but_still_keeps_the_laid_floor_out_of_the_copy() {
        let (mut world, mut db) = drag_world();
        world.tile_protos.insert(1, TileProto { name: "stone-path".into(), map_colour: [0, 0, 0] });
        db.floors.insert("stone-path".into(), true);
        let mut tiles = vec![0u32; TILES_PER_CHUNK];
        tiles[0] = 1;
        world.chunks.get_mut(&(0, 0)).expect("the near chunk").tiles = tiles;
        let area = [0.0, 0.0, 8.0, 8.0];
        // Only the laid tile at (0, 0) is in view. The chest at (2, 2) is in the area, so the copy takes it and the floor
        // stays out, though the chest isn't drawn.
        let view = [0.0, 0.0, 1.0, 1.0];
        assert!(drag_shapes(&world, &db, &[], Tool::Copy, area, view).is_empty(), "no box, and no floor");
        assert_eq!(drag_shapes(&world, &db, &[], Tool::Copy, area, area).len(), 2, "in view, the chest and its ghost");
    }

    #[test]
    fn a_tile_ghost_is_a_floor_and_no_thing_and_only_a_mineable_laid_tile_is_a_floor() {
        let (mut world, mut db) = drag_world();
        world.entity_protos.insert(
            20,
            EntityProto {
                name: "tile-ghost".into(),
                kind: "tile-ghost".into(),
                selection: [0.0; 4],
                map_colour: [0; 3],
            },
        );
        world.tile_protos.insert(1, TileProto { name: "stone-path".into(), map_colour: [0, 0, 0] });
        world.tile_protos.insert(2, TileProto { name: "water".into(), map_colour: [0, 0, 0] });
        db.floors.insert("stone-path".into(), true);
        let mut tiles = vec![0u32; TILES_PER_CHUNK];
        tiles[(5 * CHUNK_SIZE + 5) as usize] = 1;
        tiles[(6 * CHUNK_SIZE + 6) as usize] = 2;
        let near = world.chunks.get_mut(&(0, 0)).expect("the near chunk");
        near.tiles = tiles;
        near.entities.push(entity_at(20, 4.5, 4.5, None));
        let area = [0.0, 0.0, 8.0, 8.0];
        assert_eq!(drag_things(&world, &db, &[], area).len(), 3, "the tile ghost is no thing");
        assert_eq!(
            drag_floors(&world, &db, area, area),
            vec![
                Floor { tile: [5, 5], ghost: false, minable: true, in_blueprint: true },
                Floor { tile: [4, 4], ghost: true, minable: true, in_blueprint: true },
            ],
            "the mineable laid tile and the ghost, not the water"
        );
    }

    /// One part of a book's answer: its question `q`, slot, part number `p` of `n`, and its pages (places from `first`).
    fn book_part(p: u32, n: u32, first: u32, pages: u32) -> BookPart {
        let pages = (first..first + pages)
            .map(|place| BookPage { place, item: "iron-chest".into(), ..BookPage::default() })
            .collect();
        BookPart { q: 7, slot: 2, part: p, parts: n, pages, ..BookPart::default() }
    }

    #[test]
    fn a_book_answer_in_one_part_is_whole_at_once() {
        let mut gather = BookGather::default();
        let whole = gather.add(book_part(1, 1, 1, 2)).expect("one part is the whole");
        assert_eq!(whole.pages.len(), 2);
    }

    #[test]
    fn a_book_answer_in_parts_is_joined_in_order_and_only_when_complete() {
        let mut gather = BookGather::default();
        assert!(gather.add(book_part(1, 3, 1, 2)).is_none());
        assert!(gather.add(book_part(2, 3, 10, 1)).is_none());
        let whole = gather.add(book_part(3, 3, 20, 2)).expect("the third part completes it");
        let places: Vec<u32> = whole.pages.iter().map(|p| p.place).collect();
        assert_eq!(places, vec![1, 2, 10, 20, 21]);
        assert!(gather.gathering.is_none(), "nothing is kept after the whole answer");
    }

    /// One part of a `bp` answer: its question `q`, slot, part number `p` of `n`, and its text.
    fn string_part(p: u32, n: u32, text: &str) -> BlueprintStringPart {
        BlueprintStringPart { q: 7, slot: 2, part: p, parts: n, text: text.into(), ..BlueprintStringPart::default() }
    }

    #[test]
    fn a_string_answer_in_one_part_is_whole_at_once() {
        let mut gather = StringGather::default();
        let whole = gather.add(string_part(1, 1, "0eNq")).expect("one part is the whole");
        assert_eq!(whole, StringInfo { q: 7, slot: 2, text: Some("0eNq".into()) });
    }

    #[test]
    fn a_string_answer_in_parts_is_joined_in_order_and_only_when_complete() {
        let mut gather = StringGather::default();
        assert!(gather.add(string_part(1, 3, "0ab")).is_none());
        assert!(gather.add(string_part(2, 3, "cd")).is_none());
        let whole = gather.add(string_part(3, 3, "ef")).expect("the third part completes it");
        assert_eq!(whole.text.as_deref(), Some("0abcdef"));
        assert!(gather.gathering.is_none(), "nothing is kept after the whole answer");
    }

    #[test]
    fn a_string_part_out_of_order_drops_what_was_gathered() {
        let mut gather = StringGather::default();
        assert!(gather.add(string_part(1, 3, "a")).is_none());
        assert!(gather.add(string_part(3, 3, "c")).is_none(), "part 2 is missing");
        assert!(gather.add(string_part(2, 3, "b")).is_none(), "what was gathered is gone");
        assert!(gather.add(string_part(3, 3, "c")).is_none());
    }

    #[test]
    fn a_string_answer_of_a_newer_question_drops_the_older_one() {
        let mut gather = StringGather::default();
        assert!(gather.add(string_part(1, 2, "old")).is_none());
        let newer = BlueprintStringPart { q: 8, ..string_part(1, 2, "new") };
        assert!(gather.add(newer).is_none(), "a new first part begins again");
        let whole =
            gather.add(BlueprintStringPart { q: 8, ..string_part(2, 2, "er") }).expect("the newer one completes");
        assert_eq!(whole.text.as_deref(), Some("newer"));
        assert!(gather.add(string_part(1, 2, "old")).is_none());
        let stale = BlueprintStringPart { q: 8, ..string_part(2, 2, "!") };
        assert!(gather.add(stale).is_none(), "another question's part is not joined");
    }

    #[test]
    fn an_err_answer_is_whole_at_once_with_no_text() {
        let mut gather = StringGather::default();
        assert!(gather.add(string_part(1, 2, "half")).is_none());
        let err = BlueprintStringPart { err: true, ..string_part(1, 1, "") };
        let whole = gather.add(err).expect("an err is the whole answer");
        assert_eq!(whole, StringInfo { q: 7, slot: 2, text: None });
        assert!(gather.gathering.is_none());
    }

    #[test]
    fn a_book_part_out_of_order_drops_what_was_gathered() {
        let mut gather = BookGather::default();
        assert!(gather.add(book_part(1, 3, 1, 1)).is_none());
        assert!(gather.add(book_part(3, 3, 20, 1)).is_none(), "part 2 is missing");
        assert!(gather.add(book_part(2, 3, 10, 1)).is_none(), "what was gathered is gone");
        assert!(gather.add(book_part(3, 3, 20, 1)).is_none());
    }

    #[test]
    fn a_new_first_part_begins_anew_and_another_question_drops_the_gathering() {
        let mut gather = BookGather::default();
        assert!(gather.add(book_part(1, 2, 1, 1)).is_none());
        assert!(gather.add(book_part(1, 2, 5, 1)).is_none(), "a new first part begins again");
        let whole = gather.add(book_part(2, 2, 9, 1)).expect("the second part of the new answer");
        assert_eq!(whole.pages.iter().map(|p| p.place).collect::<Vec<_>>(), vec![5, 9]);
        assert!(gather.add(book_part(1, 2, 1, 1)).is_none());
        let other = BookPart { q: 8, ..book_part(2, 2, 9, 1) };
        assert!(gather.add(other).is_none(), "another question's part drops it");
    }
}
