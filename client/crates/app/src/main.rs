//! Factorio Unleashed client.
//!
//! Phase 0: a Wayland window with display settings and a free camera; the live game from the
//! bridge, drawn as tiles and entity boxes in their map colours (sprites come next).

mod alt_icons;
mod area;
mod area_border;
mod belt_drag;
mod belt_sim;
mod belts;
mod blueprint_window;
mod book_window;
mod camera;
mod chart;
mod chest;
mod chooser;
mod clipboard;
mod control;
mod craft_queue;
mod crafting;
mod death_screen;
mod effects;
mod equipment;
mod floor_brush;
mod game;
mod graphics;
mod ground;
mod group;
mod hand;
mod hand_trace;
mod health_bar;
mod highlight;
mod input_script;
mod inserters;
mod inventory;
mod joints;
mod keybinds;
mod lighting;
mod logistics;
mod machine;
mod machines;
mod map_marks;
mod map_view;
mod map_window;
mod minimap;
mod movers;
mod offscreen;
mod particles;
mod pick;
mod picker;
mod place_spots;
mod placement;
mod planner_window;
mod pole_drag;
mod quality_bar;
mod quickbar;
mod request;
mod settings;
mod shortcut_bar;
mod smoke;
mod stats;
mod string_window;
mod terrain;
mod text_field;
mod tooltip;
mod ui;
mod underground_drag;
mod underground_hand;
mod undo_order;
mod wires;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use blueprint_window::Outcome as BlueprintOutcome;
use book_window::Outcome as BookOutcome;
use glam::DVec2;
use planner_window::Outcome as PlannerOutcome;
use unleashed_assets::DeathWords;
use unleashed_assets::building::PlannerKind;
use unleashed_assets::shortcuts::{Shortcut, ShortcutAct};
use unleashed_protocol::MapSide;
use unleashed_protocol::{
    Amount, BlueprintIcon, BlueprintOk, BookTake, Command, Filter, Grid, ItemId, QualityInfo, Role, Target,
};
use unleashed_render::{
    ChartPanel, Lighting, PIXELS_PER_TILE_AT_ZOOM_1, Panel, PresentMode, Renderer, SpriteInstance, UiQuad,
};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowId};

use area::{Held, Shortcuts, SlotRule, Tool, command_line, is_shortcut, release_ends, slot_rule, stops_at_tool};
use belt_drag::start_due;
use belts::dir4;
use camera::{Camera, PanKeys};
use control::{
    BuildMode, Controls, EachEntity, FastDrag, RepairHold, build_due, build_mode, fast_mode, ghost_builds, mines_now,
    starts_use, turn_ghost,
};
use death_screen::{Change, DeathScreen};
use floor_brush::FloorVerdict;
use game::{Asking, Game, blueprint_things, clip_has_rails, pose_velocity, slots_of};
use hand::{Hand, Slot, count, footprint};
use input_script::{ClickKey, ComparatorSpot, Script, SettingSpot, Step, StringSpot};
use keybinds::{AltKey, Control, Input, Keybinds, Mods, is_bound_input};
use machine::{Accept, Kind, Machine};
use placement::Preview;
use pole_drag::PoleDrag;
use stats::{FrameLog, FrameStats};
use underground_drag::{Piece, UndergroundDrag};
use unleashed_world::{Parts, screen_slots};

/// The longest an `--input-script` waits for the first view and the quickbar before it starts anyway.
const SCRIPT_VIEW_WAIT: Duration = Duration::from_secs(60);

const USAGE: &str = "\
Usage: unleashed [options]

  --list-outputs            List monitors (Wayland outputs) and exit
  --fullscreen[=OUTPUT]     Start fullscreen, on OUTPUT (a name from --list-outputs) or the current one
  --window-size WxH         The window's size at the start, in pixels
  --present-mode MODE       fifo (vsync, default) | mailbox (low latency) | immediate (tearing) | fifo-relaxed
  --frame-latency N         Frames the GPU may queue ahead of the display (default 2)
  --zoom Z                  Start at zoom Z (1 = Factorio's default, 32 pixels per tile)
  --auto-pan PX_PER_SEC     Pan east at a constant speed (for judging smoothness)
  --stats-csv PATH          Write one CSV row per presented frame (timing, camera step) to PATH
  --hand-trace PATH         Write one CSV row per drawn inserter hand and per hand event to PATH
  --exit-after SECONDS      Quit cleanly that long after the first frame is drawn (for tests)
  --bridge PORT             The bridge's UDP port (Factorio's --enable-lua-udp; default 34200)
  --input-script PATH       Play a script of controls and mouse positions (JSON; for automated play tests)
                            (starts once connected to the game with a character; give --exit-after too)
  --offline                 Don't connect to the bridge (test grid only)
  --factorio PATH           The Factorio install whose graphics to use (default: the running game's, else ~/factorio)
  --factorio-config PATH    The config.ini to read the keybinds from (default: the running game's)
  --spectate                Only watch: send no input, free camera (--auto-pan implies it)
  --quickbar-rows N         The quickbar's rows, 1 to 4 (default 2)
  --json                    Ask the bridge for JSON text instead of binary frames (for debugging)
  --offscreen OUT.png       No window: draw one view once it has loaded, write it to OUT.png, exit
                            (for comparing with the game's screenshots; see tools/capture)
    --at X,Y                  The view's centre in tiles (default 0,0)
    --hand ITEM               Draw with ITEM in the hand and its building preview at the cursor
    --cursor X,Y              The cursor's tile for --hand (default: the view's centre)
    --size WxH                The image size in pixels (default 1024x1024)
    --timeout SECONDS         Give up if the view hasn't loaded by then (default 60)
    --sync                    Print \"ready TICK\" once the view has loaded, then draw the tick read from stdin
  --daytime D               Draw this time of day (0 noon, 0.5 midnight) instead of the game's
  --help                    Show this

Keys: Factorio's own (from the config.ini the running game loaded): move, mine, pick up, rotate,
      zoom, map view (free camera: move keys pan, drag, screen edges). F11 fullscreen, F10 next
      present mode, Ctrl+Q quits.";

struct Options {
    list_outputs: bool,
    /// `Some(None)`: fullscreen on the current output; `Some(Some(name))`: on that output.
    fullscreen: Option<Option<String>>,
    /// `--window-size`: the window's first inner size in pixels (fullscreen wins over it).
    window_size: Option<(u32, u32)>,
    present_mode: PresentMode,
    frame_latency: u32,
    auto_pan_px: f64,
    /// `--stats-csv`: the per-frame log's file.
    stats_csv: Option<std::path::PathBuf>,
    /// `--hand-trace`: the inserter hand log's file, written by the game (see `hand_trace`).
    hand_trace: Option<std::path::PathBuf>,
    /// `--exit-after`: quit this many seconds after the first frame.
    exit_after: Option<f64>,
    zoom: f64,
    bridge_port: u16,
    offline: bool,
    json: bool,
    factorio: Option<std::path::PathBuf>,
    /// `--factorio-config`: the `config.ini` to read keybinds from.
    factorio_config: Option<std::path::PathBuf>,
    /// `--spectate`: no input is sent and the camera is free.
    spectate: bool,
    /// `--quickbar-rows`: the quickbar's rows (1 to 4).
    quickbar_rows: u32,
    offscreen: Option<std::path::PathBuf>,
    at: DVec2,
    size: (u32, u32),
    timeout: f64,
    /// `--daytime`: draw this time of day instead of the game's.
    daytime: Option<f32>,
    /// `--hand`: the item in the hand (offscreen only).
    hand: Option<String>,
    /// `--cursor`: where the hand's preview is, in tiles (offscreen only).
    cursor: Option<DVec2>,
    /// `--input-script`: the JSON script the client plays (see `input_script`).
    input_script: Option<std::path::PathBuf>,
    /// `--sync`: the offscreen view waits for a tick on stdin and draws it (see `offscreen`).
    sync: bool,
}

fn parse_args() -> Result<Options> {
    let mut opts = Options {
        list_outputs: false,
        fullscreen: None,
        window_size: None,
        present_mode: PresentMode::Fifo,
        frame_latency: 2,
        auto_pan_px: 0.0,
        stats_csv: None,
        hand_trace: None,
        exit_after: None,
        zoom: 1.0,
        bridge_port: unleashed_protocol::DEFAULT_BRIDGE_PORT,
        offline: false,
        json: false,
        factorio: None,
        factorio_config: None,
        spectate: false,
        quickbar_rows: quickbar::DEFAULT_ROWS,
        offscreen: None,
        at: DVec2::ZERO,
        size: (1024, 1024),
        timeout: 60.0,
        daytime: None,
        hand: None,
        cursor: None,
        input_script: None,
        sync: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--list-outputs" => opts.list_outputs = true,
            "--fullscreen" => opts.fullscreen = Some(None),
            s if s.starts_with("--fullscreen=") => opts.fullscreen = Some(Some(s["--fullscreen=".len()..].to_string())),
            "--window-size" => {
                let Some(v) = args.next() else { bail!("--window-size needs WxH") };
                let Some((w, h)) = v.split_once('x') else { bail!("--window-size needs WxH, got {v:?}") };
                let (w, h): (u32, u32) = (w.parse()?, h.parse()?);
                if w == 0 || h == 0 {
                    bail!("--window-size needs both numbers over 0, got {v:?}");
                }
                opts.window_size = Some((w, h));
            }
            "--present-mode" => {
                let Some(v) = args.next() else { bail!("--present-mode needs a value") };
                opts.present_mode = parse_present_mode(&v)?;
            }
            "--auto-pan" => {
                let Some(v) = args.next() else { bail!("--auto-pan needs a value") };
                opts.auto_pan_px = v.parse()?;
            }
            "--stats-csv" => {
                let Some(v) = args.next() else { bail!("--stats-csv needs a path") };
                opts.stats_csv = Some(v.into());
            }
            "--hand-trace" => {
                let Some(v) = args.next() else { bail!("--hand-trace needs a path") };
                opts.hand_trace = Some(v.into());
            }
            "--exit-after" => {
                let Some(v) = args.next() else { bail!("--exit-after needs seconds") };
                opts.exit_after = Some(v.parse()?);
            }
            "--offline" => opts.offline = true,
            "--zoom" => {
                let Some(v) = args.next() else { bail!("--zoom needs a value") };
                opts.zoom = v.parse()?;
            }
            "--json" => opts.json = true,
            "--factorio" => {
                let Some(v) = args.next() else { bail!("--factorio needs a path") };
                opts.factorio = Some(v.into());
            }
            "--factorio-config" => {
                let Some(v) = args.next() else { bail!("--factorio-config needs a path") };
                opts.factorio_config = Some(v.into());
            }
            "--spectate" => opts.spectate = true,
            "--quickbar-rows" => {
                let Some(v) = args.next() else { bail!("--quickbar-rows needs a value") };
                opts.quickbar_rows = match v.parse::<u32>() {
                    Ok(n) if (quickbar::MIN_ROWS..=quickbar::MAX_ROWS).contains(&n) => n,
                    _ => bail!("--quickbar-rows needs 1 to 4, not {v}"),
                };
            }
            "--input-script" => {
                let Some(v) = args.next() else { bail!("--input-script needs a path") };
                opts.input_script = Some(v.into());
            }
            "--bridge" => {
                let Some(v) = args.next() else { bail!("--bridge needs a port") };
                opts.bridge_port = v.parse()?;
            }
            "--offscreen" => {
                let Some(v) = args.next() else { bail!("--offscreen needs an output path") };
                opts.offscreen = Some(v.into());
            }
            "--hand" => {
                let Some(v) = args.next() else { bail!("--hand needs an item name") };
                opts.hand = Some(v);
            }
            "--cursor" => {
                let Some(v) = args.next() else { bail!("--cursor needs X,Y") };
                let Some((x, y)) = v.split_once(',') else { bail!("--cursor needs X,Y, got {v:?}") };
                opts.cursor = Some(DVec2::new(x.trim().parse()?, y.trim().parse()?));
            }
            "--at" => {
                let Some(v) = args.next() else { bail!("--at needs X,Y") };
                let Some((x, y)) = v.split_once(',') else { bail!("--at needs X,Y, got {v:?}") };
                opts.at = DVec2::new(x.trim().parse()?, y.trim().parse()?);
            }
            "--size" => {
                let Some(v) = args.next() else { bail!("--size needs WxH") };
                let Some((w, h)) = v.split_once('x') else { bail!("--size needs WxH, got {v:?}") };
                opts.size = (w.parse()?, h.parse()?);
            }
            "--timeout" => {
                let Some(v) = args.next() else { bail!("--timeout needs seconds") };
                opts.timeout = v.parse()?;
            }
            "--daytime" => {
                let Some(v) = args.next() else { bail!("--daytime needs a value") };
                opts.daytime = Some(v.parse()?);
            }
            "--frame-latency" => {
                let Some(v) = args.next() else { bail!("--frame-latency needs a value") };
                opts.frame_latency = v.parse()?;
            }
            "--sync" => opts.sync = true,
            other => bail!("unknown option {other:?}\n\n{USAGE}"),
        }
    }
    opts.spectate |= opts.auto_pan_px != 0.0;
    Ok(opts)
}

fn parse_present_mode(s: &str) -> Result<PresentMode> {
    Ok(match s {
        "fifo" => PresentMode::Fifo,
        "fifo-relaxed" => PresentMode::FifoRelaxed,
        "mailbox" => PresentMode::Mailbox,
        "immediate" => PresentMode::Immediate,
        _ => bail!("unknown present mode {s:?} (fifo, fifo-relaxed, mailbox, immediate)"),
    })
}

fn describe_monitor(m: &MonitorHandle) -> String {
    let size = m.size();
    let hz = m.refresh_rate_millihertz().map_or("?".to_string(), |mhz| format!("{:.2}", mhz as f64 / 1000.0));
    format!(
        "{}: {}x{} @ {} Hz, scale {}",
        m.name().unwrap_or_else(|| "(unnamed)".into()),
        size.width,
        size.height,
        hz,
        m.scale_factor()
    )
}

/// The refresh interval frames are paced to, in seconds: only under vsync, where each frame is
/// shown for whole intervals.
fn vsync_interval(window: &Window, renderer: &Renderer) -> Option<f64> {
    if !matches!(renderer.present_mode(), PresentMode::Fifo | PresentMode::FifoRelaxed) {
        return None;
    }
    let mhz = window.current_monitor()?.refresh_rate_millihertz()?;
    (mhz > 0).then(|| 1000.0 / mhz as f64)
}

/// A press on a storage tank's or pipe's flush part: its window's unit, the part and, for a system row, the fluid the row
/// showed when it was pressed.
#[derive(Clone, Debug, PartialEq)]
struct FlushPress {
    unit: u64,
    part: settings::Part,
    fluid: Option<String>,
}

struct App {
    opts: Options,
    /// The system's clipboard of the window's display. Declared before the window, so that it is dropped first.
    clipboard: Option<clipboard::Clipboard>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: Camera,
    stats: FrameStats,
    /// `--stats-csv`'s per-frame log, once the window is up.
    frame_log: Option<FrameLog>,
    last_tick: Instant,
    modifiers: ModifiersState,
    cursor: DVec2,
    /// Whether the cursor is over the window (for edge scrolling).
    cursor_inside: bool,
    dragging: bool,
    /// Touchpad scrolling (pixel deltas) adds up here; each whole step zooms once.
    scroll: f64,
    /// The display's refresh interval in seconds, if known (for pacing camera motion).
    refresh: Option<f64>,
    /// The last frame's camera centre (unsnapped and snapped) and zoom, for the pan stats.
    last_view: Option<(DVec2, DVec2, f64)>,
    game: Option<Game>,
    /// The camera follows the controlled character.
    follow: bool,
    /// The user's keybinds.
    keybinds: Keybinds,
    /// The show-info key's switch of Alt mode (see `AltKey`).
    alt_key: AltKey,
    /// The key event being handled is one the window made itself (`is_synthetic`, on a focus change): it doesn't
    /// count for Alt mode.
    synthetic_key: bool,
    /// Held input and what was sent for it.
    controls: Controls,
    /// `--input-script`: the steps the client plays, once the game is ready.
    script: Option<Script>,
    /// Whether the script has started (the character is in the world).
    script_started: bool,
    /// When the script began to wait for the first view (and the quickbar), if it has had to.
    script_view_since: Option<Instant>,
    /// Whether the script's last step has been handed out and logged.
    script_done: bool,
    /// Script steps were applied and no frame has been drawn since.
    script_undrawn: bool,
    /// Where the script has put the mouse, in world tiles.
    script_mouse: Option<DVec2>,
    /// The controls the script holds down.
    script_held: Vec<Control>,
    /// Whether the script holds Shift.
    script_shift: bool,
    /// The key a script's click holds, from its press to its release.
    script_click_key: Option<ClickKey>,
    /// Set by an `exit` step: the client quits after this frame.
    script_exit: bool,
    /// The controlled character was dead when the last frame was drawn (for the `died` and `respawned` logs).
    was_dead: bool,
    /// The movement keys whose press was an area shortcut, which don't walk until pressed anew (see `Shortcuts`).
    area_keys: Shortcuts,
    /// The death screen: the picture over the frame while the character is dead, and the Respawn button.
    death: DeathScreen,
    /// The interface's pictures and fonts, once the install is known (the quickbar's pictures come from it).
    ui: Option<ui::Ui>,
    /// The language of the interface and the names: the running game's (see `Install::language`).
    language: String,
    /// The quickbar, as it was last drawn.
    bar: quickbar::Bar,
    /// The mouse buttons the bar took on a press: their releases are the bar's too, wherever the cursor is.
    bar_held: quickbar::Held<Input>,
    /// The shortcut bar beside the quickbar, as it was last drawn.
    shortcut_bar: shortcut_bar::Bar,
    /// The shortcut bar's buttons in the player's order, made once the interface's data is there (`shortcut_list`).
    shortcuts: Vec<Shortcut>,
    /// Whether `shortcuts` has been made.
    shortcuts_made: bool,
    /// The request number of a new book the shortcut bar asked for (`bk_new`), until its answer comes.
    book_new_q: Option<u32>,
    /// The running game's folder (the log's), where the player's `player-data.json` is; None when there is none.
    game_dir: Option<PathBuf>,
    /// The character window (E): whether it is open, and what it was last drawn from.
    inventory: inventory::Window,
    /// The chest window of an open machine screen, shown while the character window is shut: what it was last drawn
    /// from.
    chest: chest::Window,
    /// The recipe chooser's drawing, and the panel of its groups (kept while the machine window is open).
    chooser: chooser::Window,
    chooser_panel: crafting::Panel,
    chooser_pages: chooser::Pages,
    /// Whether the chooser was shown at the last frame: its panel starts anew each time it appears.
    chooser_was_shown: bool,
    /// The chest window's open state: the press waiting for its screen, and the unit whose window is open.
    chest_session: chest::Session,
    /// The mouse buttons the chest window took on a press: their releases are its too.
    chest_held: quickbar::Held<Input>,
    /// The mouse buttons whose presses the open dialogs took (their releases end there, see [`dialog_route`]).
    dialog_held: quickbar::Held<Input>,
    /// The widths of an inserter's or a splitter's window words, measured while its screen is open.
    setting_widths: settings::Widths,
    /// The hand size a slider drag sent last, while the left button is held on the slider (None: not sliding).
    sliding: Option<u32>,
    /// The item picker's lists (one for each source, see `picker::Source::index`) and drawing, and the picker open now
    /// (over a filter or target slot, see `picker`).
    picker_items: [picker::Items; picker::SOURCES],
    picker_window: picker::Window,
    picker: Option<picker::Open>,
    /// The turret's target slot a left press is on, with the turret's unit, until the button is let go.
    target_press: Option<(u64, u32)>,
    /// The storage tank's or pipe's flush part a left press is on (with its unit and, for a system row, the fluid it
    /// shows), until the button is let go.
    flush_press: Option<FlushPress>,
    /// The vehicle logistics panel's list scroll, in interface pixels; forgotten when the chest window closes.
    logistics_scroll: f64,
    /// The logistics panel's press, while the left button is held on one of its request slots (see `logistics_release`).
    logistics_drag: Option<logistics::Hit>,
    /// The "Set request" dialog, when it is open over a logistic slot, and its quads (its picker's window is its own).
    request: Option<request::Open>,
    request_window: picker::Window,
    request_quads: Vec<UiQuad>,
    /// The open list of the "Set request" dialog's quality bar, drawn over the quickbar and the crafting queue.
    request_list: Vec<UiQuad>,
    /// The "Change logistic group" dialog, when it is open over a section's pencil, and its quads.
    group: Option<group::Open>,
    /// The blueprint window, while it is open (see `blueprint_window`).
    blueprint: Option<blueprint_window::Open>,
    /// The planner window (a deconstruction or upgrade planner), while it is open (see `planner_window`).
    planner: Option<planner_window::Open>,
    /// A planner window's request on its way: its window opens with the answer for its number.
    planner_ask: Option<PlannerAsk>,
    /// The planner window's quads, drawn again each frame while it is open.
    planner_quads: Vec<UiQuad>,
    /// The blueprint book window, while it is open (see `book_window`).
    book: Option<book_window::Open>,
    /// The book window's request on its way, and the book of the window: its answer must have the request's number.
    book_ask: Option<BookAsk>,
    /// The book a page window opened from a book goes back to when it closes (see `page_back`). It stays while the
    /// character's window waits for the book, and goes when the book window closes.
    book_back: Option<book_window::BookRef>,
    /// The main inventory's item the open blueprint, planner or book window shows (see `book_window::follow`).
    window_item: Option<book_window::Followed>,
    /// The view the book window was last shown in: the next book opens in it.
    book_view: book_window::View,
    /// The library's shelf last shown (`MY_SHELF` or `GAME_SHELF`): the library opens at it.
    shelf: i32,
    /// The book window's quads, drawn again each frame while it is open.
    book_quads: Vec<UiQuad>,
    /// The string window (an export's text, see `string_window`), while it is open: over the window it came from.
    string: Option<string_window::Open>,
    /// The string window's request on its way: its window opens with the answer for its number.
    string_ask: Option<StringAsk>,
    /// The number of the import's request on its way: its answer (`bp_ok`) is the import's, and no window's.
    import_ask: Option<u32>,
    /// The string window's quads, drawn again each frame while it is open.
    string_quads: Vec<UiQuad>,
    /// The clipboard of the string windows under a script (the system's is not used while a script runs).
    script_clipboard: String,
    /// A click on the open book's own main slot, with the `slots` count when it was made: the book is asked for again
    /// once a later `slots` has come (see `book_window::slots_changed`).
    book_touch: Option<u64>,
    /// The last blueprint window request sent (`bp_open`): its answer must have its number.
    blueprint_ask: Option<BlueprintAsk>,
    /// The number the next blueprint window request gets.
    blueprint_next: u32,
    /// Whether the character window is open again when the blueprint window goes (it was open when the window came).
    blueprint_back: bool,
    /// The quads of the open dialogs' other parts (the group dialog and the conflict message).
    dialog_quads: Vec<UiQuad>,
    /// The blueprint window's quads, drawn again each frame while it is open (see `blueprint_window::draw`).
    blueprint_quads: Vec<UiQuad>,
    /// The conflict message, when one shows (see `ui::Notice`).
    notice: Option<ui::Notice>,
    /// Whether the chest's limit is being aimed (the button was pressed with no limit set): the slots from the hovered
    /// one to the last are drawn as over the limit.
    chest_aiming: bool,
    /// The vehicle whose equipment window is open, by its unit (see `equipment.rs`). Shown while its screen is open.
    equipment_unit: Option<u64>,
    /// The drag of puts from the hand into the equipment window, while the left button is held.
    equipment_drag: Option<equipment::Drag>,
    /// The equipment window's drawing, and the width of its checkbox's words.
    equipment_window: equipment::Window,
    equipment_widths: equipment::Widths,
    /// The mouse buttons the window took on a press: their releases are its too, wherever the cursor is then.
    inventory_held: quickbar::Held<Input>,
    /// The crafting queue at the bottom left, as it was last drawn.
    craft_queue: craft_queue::Queue,
    /// The item in the hand beside the mouse, as it was last drawn.
    hand_item: quickbar::HandItem,
    /// The border of an area tool's drag, as it was last drawn (see `area_border`).
    area_border: area_border::AreaBorder,
    /// The minimap's zoom, in notches from its start (see `minimap::zoom`).
    minimap_notch: i32,
    /// The minimap's frame as it was last drawn (see `minimap`).
    minimap: minimap::Minimap,
    /// The map's window as it was last drawn (see `map_window`).
    map_window: map_window::MapWindow,
    /// The map's marks (train stops and tags) as they were last drawn (see `map_marks`).
    marks: map_marks::Marks,
    /// The places the map has been at while it is open, from its opening (None while it is closed).
    map_history: Option<map_window::History>,
    /// The layers the map's switches have on. They are kept while the client runs, and are not the game's settings.
    map_layers: HashSet<map_window::Layer>,
    /// The info box of what the mouse is over, drawn over everything.
    tooltip: tooltip::Tooltip,
    /// The thing last logged as hovered (`tip:` lines in the log), for a script's checks.
    tip_logged: Option<tooltip::Subject>,
    /// The file names the `shot` steps asked for since the last frame: the frame drawn next is written under each.
    script_shot: Vec<String>,
    /// The folder of the script, where `shot` files go.
    script_dir: std::path::PathBuf,
    /// The background writes of `shot` files, joined before the client quits.
    script_writes: Vec<std::thread::JoinHandle<()>>,
    error: Option<anyhow::Error>,
}

/// Where an input goes, with the dialogs as they are. A press, a wheel turn or a key press goes to an open dialog. A
/// release of a press the dialog took (`taken`) ends there, even once the dialog has closed, so that it never acts on
/// what lies behind. Anything else goes on to the window under the dialogs.
#[derive(Debug, PartialEq, Eq)]
enum DialogRoute {
    /// The window (or the rest of the input path) gets it.
    Window,
    /// The open dialog takes it.
    Dialog,
    /// A release of a press the dialog took: nothing else hears it.
    Drop,
}

/// The last blueprint window request sent: its number, the slot asked for and the path of its page (empty for the stack).
#[derive(Debug, Clone)]
struct BlueprintAsk {
    q: u32,
    slot: i32,
    path: Vec<u32>,
}

/// A planner window's request on its way: its number, the planner's main slot, its item's name (the window's title) and
/// the path of its page (empty for the planner in the slot).
#[derive(Debug, Clone)]
struct PlannerAsk {
    q: u32,
    item: String,
    path: Vec<u32>,
}

/// The last book window request sent (or the window's last command): its number and the book it is for.
#[derive(Debug, Clone)]
struct BookAsk {
    q: u32,
    book: book_window::BookRef,
}

/// The string window's request on its way: its number and the kind of window it opens (its title and its log word).
#[derive(Debug, Clone)]
struct StringAsk {
    q: u32,
    kind: string_window::Kind,
}

/// The hit that is over a book window's part a script names, as `open` has it now: the dialog's parts while the dialog is
/// open, the question's two buttons while it asks (the delete button is the question's then), and else the window's. None
/// when the window has no such part now.
fn book_spot_hit(open: &book_window::Open, spot: input_script::BookSpot) -> Option<book_window::Hit> {
    use book_window::{Hit, View};
    use input_script::BookSpot as Spot;
    let dialog = open.edit.is_some();
    let asking = open.asking;
    let window = |hit: Hit| (!dialog && !asking).then_some(hit);
    match spot {
        Spot::Close => {
            if dialog {
                Some(Hit::EditClose)
            } else {
                window(Hit::Close)
            }
        }
        Spot::Name => {
            if dialog {
                Some(Hit::EditName)
            } else {
                window(Hit::Name)
            }
        }
        Spot::Text => dialog.then_some(Hit::EditText),
        Spot::Confirm => dialog.then_some(Hit::Confirm),
        Spot::Icon(n) => dialog.then_some(Hit::EditIcon(n)),
        Spot::Back => asking.then_some(Hit::Back),
        Spot::Delete => {
            if asking {
                Some(Hit::DeleteBook)
            } else {
                window(Hit::Delete)
            }
        }
        Spot::Pencil => window(Hit::Pencil),
        Spot::Copy => window(Hit::Copy),
        Spot::Export => window(Hit::Export),
        Spot::List => window(Hit::View(View::List)),
        Spot::Grid => window(Hit::View(View::Grid)),
        Spot::Slots => window(Hit::View(View::Slots)),
        Spot::Page(n) => window(Hit::Place(n)),
        Spot::Main(n) => window(Hit::Main(n)),
        Spot::MyShelf => window(Hit::Shelf(book_window::MY_SHELF)),
        Spot::GameShelf => window(Hit::Shelf(book_window::GAME_SHELF)),
    }
}

/// The hit that is over a planner window's part a script names, as `open` has it now: the dialog's parts while the dialog
/// is open (and the window's are not there), the current tab's filter, the drop-down's rows only while its list is open,
/// and a deconstruction planner's parts or an upgrade planner's sides, as the planner has them. None when the window has
/// no such part now.
fn planner_spot_hit(open: &planner_window::Open, spot: input_script::PlannerSpot) -> Option<planner_window::Hit> {
    use input_script::PlannerSpot as Spot;
    use planner_window::{Hit, Tab};
    let dialog = open.edit.is_some();
    let deconstruction = open.plan().is_some();
    let window = |hit: Hit| (!dialog).then_some(hit);
    let plan_only = |hit: Hit| window(hit).filter(|_| deconstruction);
    let upgrade_only = |hit: Hit| window(hit).filter(|_| !deconstruction);
    match spot {
        Spot::Close => Some(if dialog { Hit::EditClose } else { Hit::Close }),
        Spot::Name => Some(if dialog { Hit::EditName } else { Hit::Name }),
        Spot::Confirm => dialog.then_some(Hit::Confirm),
        Spot::Text => dialog.then_some(Hit::EditText),
        Spot::Icon(n) => dialog.then_some(Hit::EditIcon(n)),
        Spot::Pencil => window(Hit::Pencil),
        Spot::Copy => window(Hit::Copy),
        Spot::Export => window(Hit::Export),
        Spot::Delete => window(Hit::Delete),
        Spot::Main(n) => window(Hit::Main(n)).filter(|_| n <= open.slots),
        Spot::Trees => plan_only(Hit::Trees),
        Spot::Entities => plan_only(Hit::Tab(Tab::Entities)),
        Spot::Tiles => plan_only(Hit::Tab(Tab::Tiles)),
        Spot::Whitelist => plan_only(Hit::Switch(false)),
        Spot::Blacklist => plan_only(Hit::Switch(true)),
        Spot::Mode => plan_only(Hit::Dropdown).filter(|_| open.tab == Tab::Tiles),
        Spot::ModeRow(k) => {
            (!dialog && open.list_open && open.tab == Tab::Tiles && deconstruction).then_some(Hit::Row(k as usize))
        }
        Spot::Filter(n) => plan_only(match open.tab {
            Tab::Entities => Hit::Entity(n),
            Tab::Tiles => Hit::Tile(n),
        }),
        Spot::From(n) => upgrade_only(Hit::Map(n, MapSide::From)),
        Spot::To(n) => upgrade_only(Hit::Map(n, MapSide::To)),
    }
}

/// The blueprint window's preview for a frame: the panel over the interface's first `after` quads (those of the
/// windows under the blueprint window and the window itself), and the sprites of its things. Nothing while no window is
/// open or it asks. The thing under the pointer is boxed, none while the signal picker is open (`signals`). `screen`
/// is the window's size and its scale.
fn blueprint_panel(
    game: &mut Game,
    open: Option<&blueprint_window::Open>,
    after: usize,
    signals: bool,
    pointer: Option<(f64, f64)>,
    screen: ((u32, u32), f64),
) -> (Option<Panel>, Vec<SpriteInstance>) {
    let (size, scale) = screen;
    let Some(open) = open.filter(|o| !o.asking) else { return (None, Vec::new()) };
    let hovered = match (pointer, signals) {
        (Some(p), false) => match open.hit(p, size, scale) {
            Some(blueprint_window::Hit::Preview(i)) => i,
            _ => None,
        },
        _ => None,
    };
    let place = open.window(size, scale);
    let ground = open.preview_rect();
    // The preview's tiles are interface pixels at the window's scale, as the window's places are.
    let (view, scale) = open.view();
    let per_tile = scale * place.1;
    // The view's middle is in tiles from the contents' middle, so it is added to the snapped middle.
    let contents = area::snap([0.0, 0.0], open.clip.size);
    let panel = Panel {
        after,
        rect: blueprint_window::to_screen(place, ground).map(|v| v as f32),
        centre: [contents[0] + view[0], contents[1] + view[1]].into(),
        pixels_per_tile: per_tile,
    };
    (Some(panel), game.blueprint_scene(open, hovered))
}

/// The release of a mouse button that a dialog took the press of: it ends the dialog's record of the press, and the
/// signal picker's (which the picker records in `chest_held` when the dialog routes its press to it). True when the
/// dialog had the press, so that the release ends here.
fn release_taken(dialog: &mut quickbar::Held<Input>, chest: &mut quickbar::Held<Input>, input: &Input) -> bool {
    let taken = dialog.release(input);
    if taken {
        chest.release(input);
    }
    taken
}

/// The route of an input (see [`DialogRoute`]): `open` is whether a dialog is open, `pressed` the input's state, and
/// `taken` whether its release ends a press the dialog took.
fn dialog_route(open: bool, input: Input, pressed: bool, taken: bool) -> DialogRoute {
    if taken {
        return DialogRoute::Drop;
    }
    let press = pressed && matches!(input, Input::Mouse(_) | Input::WheelUp | Input::WheelDown | Input::Key(_));
    if open && press { DialogRoute::Dialog } else { DialogRoute::Window }
}

impl App {
    fn new(opts: Options, script: Option<Script>) -> Self {
        // The script's folder (the current one for a bare file name), where its screenshots go.
        let script_dir = opts
            .input_script
            .as_deref()
            .and_then(std::path::Path::parent)
            .map_or_else(|| std::path::PathBuf::from("."), std::path::Path::to_path_buf);
        let mut camera = Camera::new();
        camera.auto_pan_px = opts.auto_pan_px;
        camera.set_zoom(opts.zoom);
        Self {
            opts,
            script,
            script_started: false,
            script_view_since: None,
            script_done: false,
            script_undrawn: false,
            script_mouse: None,
            script_held: Vec::new(),
            script_shift: false,
            script_click_key: None,
            script_exit: false,
            was_dead: false,
            area_keys: Shortcuts::default(),
            death: DeathScreen::new(DeathWords::default(), None),
            ui: None,
            language: "en".to_string(),
            bar: quickbar::Bar::default(),
            bar_held: quickbar::Held::default(),
            shortcut_bar: shortcut_bar::Bar::default(),
            shortcuts: Vec::new(),
            shortcuts_made: false,
            book_new_q: None,
            game_dir: None,
            inventory: inventory::Window::default(),
            chest: chest::Window::default(),
            chooser: chooser::Window::default(),
            chooser_panel: crafting::Panel::default(),
            chooser_pages: chooser::Pages::default(),
            chooser_was_shown: false,
            chest_session: chest::Session::default(),
            chest_held: quickbar::Held::default(),
            dialog_held: quickbar::Held::default(),
            setting_widths: settings::Widths::default(),
            sliding: None,
            picker_items: Default::default(),
            picker_window: picker::Window::default(),
            picker: None,
            target_press: None,
            flush_press: None,
            logistics_scroll: 0.0,
            logistics_drag: None,
            request: None,
            request_window: picker::Window::default(),
            request_quads: Vec::new(),
            request_list: Vec::new(),
            group: None,
            blueprint: None,
            blueprint_ask: None,
            blueprint_next: 1,
            blueprint_back: false,
            dialog_quads: Vec::new(),
            blueprint_quads: Vec::new(),
            planner: None,
            planner_ask: None,
            planner_quads: Vec::new(),
            book: None,
            book_ask: None,
            book_back: None,
            window_item: None,
            book_view: book_window::View::List,
            shelf: book_window::MY_SHELF,
            book_quads: Vec::new(),
            string: None,
            string_ask: None,
            import_ask: None,
            string_quads: Vec::new(),
            script_clipboard: String::new(),
            book_touch: None,
            notice: None,
            chest_aiming: false,
            equipment_unit: None,
            equipment_drag: None,
            equipment_window: equipment::Window::default(),
            equipment_widths: equipment::Widths::default(),
            inventory_held: quickbar::Held::default(),
            craft_queue: craft_queue::Queue::default(),
            hand_item: quickbar::HandItem::default(),
            area_border: area_border::AreaBorder::default(),
            minimap_notch: 0,
            minimap: minimap::Minimap::default(),
            map_window: map_window::MapWindow::default(),
            marks: map_marks::Marks::default(),
            map_history: None,
            map_layers: HashSet::from([map_window::Layer::Stops, map_window::Layer::Players, map_window::Layer::Tags]),
            tooltip: tooltip::Tooltip::default(),
            tip_logged: None,
            script_shot: Vec::new(),
            script_dir,
            script_writes: Vec::new(),
            clipboard: None,
            window: None,
            renderer: None,
            camera,
            stats: FrameStats::new(),
            frame_log: None,
            last_tick: Instant::now(),
            modifiers: ModifiersState::empty(),
            cursor: DVec2::ZERO,
            cursor_inside: false,
            dragging: false,
            scroll: 0.0,
            refresh: None,
            last_view: None,
            game: None,
            follow: true,
            keybinds: Keybinds::parse(""),
            alt_key: AltKey::default(),
            synthetic_key: false,
            controls: Controls::default(),
            error: None,
        }
    }

    fn find_output(event_loop: &ActiveEventLoop, name: &str) -> Option<MonitorHandle> {
        event_loop.available_monitors().find(|m| m.name().as_deref() == Some(name))
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if self.opts.list_outputs {
            for m in event_loop.available_monitors() {
                println!("{}", describe_monitor(&m));
            }
            event_loop.exit();
            return Ok(());
        }

        if let Some(path) = &self.opts.stats_csv {
            self.frame_log = Some(FrameLog::create(path)?);
        }

        let mut attrs = Window::default_attributes().with_title("Factorio Unleashed");
        if let Some((w, h)) = self.opts.window_size {
            attrs = attrs.with_inner_size(winit::dpi::PhysicalSize::new(w, h));
        }
        if let Some(output) = &self.opts.fullscreen {
            let monitor = match output {
                Some(name) => match Self::find_output(event_loop, name) {
                    Some(m) => Some(m),
                    None => bail!("no output named {name:?} (see --list-outputs)"),
                },
                None => None,
            };
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(monitor)));
        }
        let window = Arc::new(event_loop.create_window(attrs)?);
        let size = window.inner_size();
        let renderer =
            Renderer::new(window.clone(), (size.width, size.height), self.opts.present_mode, self.opts.frame_latency)?;
        log::info!("GPU: {}", renderer.adapter_summary());
        log::info!("present mode {:?} (supported: {:?})", renderer.present_mode(), renderer.supported_present_modes());
        if let Some(m) = window.current_monitor() {
            log::info!("output {}", describe_monitor(&m));
        }
        let running = if self.opts.offline { None } else { unleashed_assets::running::find(self.opts.bridge_port) };
        // The running game's folder: its `player-data.json` holds the shortcut bar's order.
        self.game_dir = running.as_ref().and_then(|r| r.log.parent()).map(Path::to_path_buf);
        let install = if self.opts.offline {
            None
        } else {
            let root = self.opts.factorio.clone().or_else(|| running.as_ref().and_then(|r| r.install_root()));
            let shown = root.as_ref().map_or("the default".to_string(), |r| r.display().to_string());
            match unleashed_assets::Install::find(root) {
                Ok(install) => Some(install),
                Err(e) => {
                    log::warn!("no sprites, drawing boxes ({shown} install): {e:#}");
                    None
                }
            }
        };
        let (config, why) = if let Some(p) = &self.opts.factorio_config {
            (Some(p.clone()), "--factorio-config")
        } else if let Some(p) = running.as_ref().and_then(|r| r.config.clone()) {
            (Some(p), "the running game's log")
        } else if let Some(i) = &install {
            (Some(i.config_ini()), "the install's config-path.cfg (no config from a running game)")
        } else {
            (None, "")
        };
        // The language is the running game's, from the same config as the keybinds.
        self.language = install.as_ref().map_or_else(|| "en".to_string(), |i| i.language(config.as_deref()));
        log::info!("language: {}", self.language);
        match config {
            Some(path) => {
                log::info!("keybinds from {} ({why})", path.display());
                self.keybinds = Keybinds::load(&path);
            }
            None => log::info!("keybinds: the defaults (no config.ini found)"),
        }
        self.death = death_screen::load(install.as_ref());
        if !self.opts.offline {
            let language = self.language.clone();
            let graphics = install.map(|install| graphics::Graphics::new(install, language));
            // A client that plays has a Respawn button (not one that only watches).
            let mut game = Game::connect(self.opts.bridge_port, !self.opts.json, !self.opts.spectate, graphics)?;
            if let Some(path) = &self.opts.hand_trace {
                game.hand_trace = Some(hand_trace::HandTrace::create(path)?);
            }
            game.daytime = self.opts.daytime;
            game.playing = !self.opts.spectate;
            self.game = Some(game);
        }
        self.refresh = vsync_interval(&window, &renderer);
        // Made only now, when nothing above can fail any more: the clipboard must not outlive the window's display.
        self.clipboard = clipboard::Clipboard::new(&window);
        self.window = Some(window);
        self.renderer = Some(renderer);
        self.last_tick = Instant::now();
        Ok(())
    }

    fn toggle_fullscreen(&self) {
        if let Some(w) = &self.window {
            let next = if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(w.current_monitor())) };
            w.set_fullscreen(next);
        }
    }

    fn next_present_mode(&mut self) {
        let Some(r) = self.renderer.as_mut() else { return };
        let order = [PresentMode::Fifo, PresentMode::Mailbox, PresentMode::Immediate, PresentMode::FifoRelaxed];
        let supported: Vec<_> = order.into_iter().filter(|m| r.supported_present_modes().contains(m)).collect();
        let i = supported.iter().position(|m| *m == r.present_mode()).unwrap_or(0);
        let mode = r.set_present_mode(supported[(i + 1) % supported.len()]);
        log::info!("present mode {mode:?}");
    }

    /// Whether the camera is free (the map view, spectating, or no game): it pans by hand and
    /// does not follow the character.
    fn free_camera(&self) -> bool {
        self.opts.spectate || self.controls.map || self.game.is_none()
    }

    /// Points the camera's pan keys at the held movement keys while the camera is free.
    fn sync_pan(&mut self) {
        let c = &self.controls;
        self.camera.keys = if self.free_camera() {
            PanKeys { left: c.left, right: c.right, up: c.up, down: c.down }
        } else {
            PanKeys::default()
        };
    }

    /// Opens or closes the map view, as the map key and Escape do. It stops what the map key stops (mining,
    /// building, shooting and so on). Opening puts the camera on the character, at the chart's zoom; closing puts it on
    /// the character again and gives the world's zoom back.
    fn set_map(&mut self, on: bool) {
        if self.controls.map == on {
            return;
        }
        let player = self.game.as_ref().and_then(|g| g.world.player).map(|(_, p)| DVec2::from(p));
        self.controls.map = on;
        self.camera.set_map(on);
        self.dragging = false;
        if on {
            self.follow = false;
            self.camera.stop_following();
        } else {
            self.follow = true;
        }
        if let Some(p) = player {
            self.camera.jump_to(p);
        }
        self.controls.mine = false;
        self.controls.floor_mine = None;
        self.controls.pick = false;
        self.controls.fast = None;
        self.controls.paste = None;
        self.controls.shoot = None;
        self.controls.drop = None;
        self.controls.use_hold.stop();
        self.controls.stop_building();
        self.sync_pan();
        // The history starts at the place the map opens at, and goes with the map.
        self.map_history = on.then(|| map_window::History::open(self.present_place()));
        log::info!("map: {}", if on { "open" } else { "closed" });
    }

    /// The place the map is at now: the camera's centre, at its target zoom (not the zoom on its way there).
    fn present_place(&self) -> map_window::Place {
        map_window::Place { centre: self.camera.centre, zoom: self.camera.zoom_target() }
    }

    /// Whether the map's window shows: the map is open while the character plays and lives (see `bar_shown`).
    fn map_window_shown(&self) -> bool {
        self.controls.map && self.bar_shown()
    }

    /// The window size the bars are laid out in: see `bar_window`, with the map's window as it is now.
    fn bars_size(&self, size: (u32, u32), scale: f64) -> (u32, u32) {
        bar_window(size, scale, self.map_window_shown())
    }

    /// The map's window's layout now, with its switches while the chart shows. None without a renderer or window.
    fn map_window_layout(&self) -> Option<map_window::Layout> {
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        Some(map_window::Layout::new(renderer.size(), window.scale_factor(), self.camera.shows_chart()))
    }

    /// The map's window's hit at the last cursor point, while the window shows and no other window is open over it.
    fn map_window_point(&self) -> Option<map_window::Hit> {
        if !self.map_window_shown() || self.window_covers() {
            return None;
        }
        self.map_window_layout()?.hit((self.cursor.x, self.cursor.y))
    }

    /// Puts the camera at a place of the map's history, its centre and zoom at once.
    fn map_go(&mut self, place: map_window::Place) {
        self.camera.jump_to(place.centre);
        self.camera.jump_zoom(place.zoom);
    }

    /// A left click on the map's window. Reset goes to the character at the present zoom, as a new place. Back and
    /// Forward go to the places of the history, and Back from the first one closes the map, as Close does. A switch
    /// that is ready turns on or off. Any other press does nothing.
    fn map_window_press(&mut self, hit: map_window::Hit) {
        match hit {
            map_window::Hit::Reset => {
                let player = self.game.as_ref().and_then(|g| g.world.player).map(|(_, p)| DVec2::from(p));
                let Some(player) = player else { return };
                self.camera.jump_to(player);
                let place = self.present_place();
                if let Some(history) = self.map_history.as_mut() {
                    history.push(place);
                }
                log_place("reset", place);
            }
            map_window::Hit::Back => match self.map_history.as_mut().and_then(|h| h.back()) {
                Some(place) => {
                    self.map_go(place);
                    log_place("back", place);
                }
                None => self.set_map(false),
            },
            map_window::Hit::Forward => {
                if let Some(place) = self.map_history.as_mut().and_then(|h| h.forward()) {
                    self.map_go(place);
                    log_place("forward", place);
                }
            }
            map_window::Hit::Close => self.set_map(false),
            map_window::Hit::Layer(layer) if layer.ready() => {
                if !self.map_layers.remove(&layer) {
                    self.map_layers.insert(layer);
                }
                log::info!("map: {layer:?} {}", if self.map_layers.contains(&layer) { "on" } else { "off" });
            }
            map_window::Hit::Search | map_window::Hit::Layer(_) | map_window::Hit::Frame => {}
        }
    }

    fn mods(&self) -> Mods {
        Mods { shift: self.modifiers.shift_key(), control: self.modifiers.control_key(), alt: self.modifiers.alt_key() }
    }

    /// Plays the input script's steps for the frame about to be drawn (`--input-script`). Nothing
    /// happens until the character is in the world, so the controls have something to act on.
    /// `viewport` is the window size in pixels.
    fn apply_script(&mut self, viewport: DVec2, now: Instant) {
        if self.script.is_none() {
            return;
        }
        let ready = self.game.as_ref().is_some_and(|g| g.playing && g.connected() && g.world.player.is_some());
        if !self.script_started {
            if !ready {
                return;
            }
            // The script waits for the first view and the quickbar (both come late with Space Age, or with a cache made
            // anew), for at most SCRIPT_VIEW_WAIT; early keys would be lost. Logged, so the run shows what it waited for.
            let shown = self.game.as_ref().is_some_and(|g| g.first_view_shown() && !g.world.quickbar.is_empty());
            if !shown {
                let since = *self.script_view_since.get_or_insert(now);
                if now.duration_since(since) < SCRIPT_VIEW_WAIT {
                    return;
                }
                log::info!("script: the first view isn't shown after {} s; going on", SCRIPT_VIEW_WAIT.as_secs());
            } else if let Some(since) = self.script_view_since {
                log::info!(
                    "script: the first view came {} ms after the wait began",
                    now.duration_since(since).as_millis()
                );
            }
            log::info!("script: start");
            self.script_started = true;
        }
        let Some(script) = self.script.as_mut() else { return };
        // Steps wait for a drawn frame after the last ones, so a skipped frame can't swallow a tap's press.
        let steps = if self.script_undrawn { Vec::new() } else { script.due(now) };
        let done = script.done();
        self.script_undrawn |= !steps.is_empty();
        for step in steps {
            // A shot is logged with its tick when the frame is taken (see `redraw`).
            if !matches!(step, Step::Shot(_)) {
                log::info!("script: {step}");
            }
            self.script_step(step);
        }
        if let Some(p) = self.script_mouse {
            self.cursor = self.camera.world_to_screen(p, viewport);
            self.cursor_inside = true;
        }
        if done && !self.script_done {
            self.script_done = true;
            log::info!("script: done");
        }
    }

    /// Acts on one step of the script (see `apply_script`).
    fn script_step(&mut self, step: Step) {
        match step {
            Step::Press(c) => {
                let Some(binding) = self.keybinds.bindings(c).first().copied() else {
                    log::info!("script: no binding for {}", c.name());
                    return;
                };
                if !self.script_held.contains(&c) {
                    self.script_held.push(c);
                }
                self.set_script_modifiers();
                self.input(binding.input, true);
            }
            Step::Release(c) => {
                if let Some(binding) = self.keybinds.bindings(c).first().copied() {
                    self.input(binding.input, false);
                }
                if let Some(i) = self.script_held.iter().position(|h| *h == c) {
                    self.script_held.remove(i);
                }
                self.set_script_modifiers();
            }
            Step::Mouse(p) => self.script_mouse = Some(DVec2::from(p)),
            // `cursor` keeps the pixel the last frame gave it.
            Step::MouseStays => self.script_mouse = None,
            Step::Shift(on) => {
                self.script_shift = on;
                self.set_script_modifiers();
            }
            Step::Quickbar(slot) => self.script_quickbar(slot),
            Step::Shortcut(name) => self.script_shortcut(&name),
            Step::Inventory(slot) => self.script_window(Role::Main, slot),
            Step::Trash(slot) => self.script_window(Role::Trash, slot),
            Step::Chest(slot) => self.script_chest(slot),
            Step::Limit => self.script_limit(),
            Step::Machine(role, slot) => self.script_machine(role, slot),
            Step::ChangeRecipe => self.script_change_recipe(),
            Step::EquipmentButton => self.script_equipment_button(),
            Step::Equipment(x, y) => self.script_equipment(x, y),
            Step::EquipmentLogistics => self.script_equipment_logistics(),
            Step::Logistics(spot) => self.script_logistics(spot),
            Step::Section(index, part) => self.script_section(index, part),
            Step::Request(index, slot) => self.script_request(index, slot),
            Step::RequestField(spot) => self.script_request_field(spot),
            Step::RequestSlider { low, position } => self.script_request_slider(low, position),
            Step::Blueprint(spot) => self.script_blueprint(spot),
            Step::Planner(spot) => self.script_planner(spot),
            Step::Book(spot) => self.script_book(spot),
            Step::String(spot) => self.script_string(spot),
            Step::Clipboard(text) => self.script_clipboard = text,
            Step::GroupField(spot) => self.script_group_field(spot),
            Step::Group(name, act) => self.script_group(&name, act),
            Step::Setting(spot) => self.script_setting(spot),
            Step::Quality(name) => self.script_quality(&name),
            Step::Comparator(spot) => self.script_comparator(spot),
            Step::Confirm => self.script_confirm(),
            Step::Recipe(name) => self.script_recipe(&name),
            Step::Pick(name) => self.script_pick(&name),
            Step::CraftTab(group) => self.script_craft_tab(&group),
            Step::Queue(slot) => self.script_queue(slot),
            Step::Type(text) => self.script_type(&text),
            Step::Key(code) => self.script_key(code),
            Step::MouseDown(b, key) => {
                self.script_click_key = key;
                self.set_script_modifiers();
                self.mouse_button(b, true);
            }
            Step::MouseUp(b) => {
                self.mouse_button(b, false);
                self.script_click_key = None;
                self.set_script_modifiers();
            }
            Step::Shot(name) => self.script_shot.push(name),
            Step::Exit => self.script_exit = true,
            // `Script::due` turns a tap or a click into presses and releases, and never hands out a wait.
            Step::Tap(_) | Step::Click(..) | Step::Wait(_) => {}
        }
    }

    /// Puts the script's mouse over slot `slot` of the character window's `role` (main inventory or trash), at the
    /// slot's centre. Only while the window is open and shown: otherwise it logs an error and the mouse stays.
    fn script_window(&mut self, role: Role, slot: u32) {
        // With a vehicle's logistics panel shown, the trash slot is the vehicle's.
        let vehicle_trash = match role {
            Role::Trash if self.chest_screen().is_some() => self.chest_layout().and_then(|l| l.trash_rect(slot)),
            _ => None,
        };
        if let Some(rect) = vehicle_trash {
            self.script_at(rect);
            return;
        }
        let name = role.name();
        if self.chest_screen().is_some() {
            // The chest window has the character's main inventory on its left, and no trash.
            let Some(game) = self.game.as_ref() else { return };
            if role != Role::Main || slot as usize > game.world.main_slots.len() {
                log::info!("script: error: the chest window has no {name} slot {slot}");
                return;
            }
            // The equipment window has its own places for them. No slot is shown where the window has no character's
            // slots (a heat exchanger's window).
            let rect = match self.equipment_shown_geometry() {
                Some(geometry) => geometry.slot(slot),
                None => self.chest_layout().and_then(|layout| layout.slot(Role::Main, slot)),
            };
            let Some(rect) = rect else {
                log::info!("script: error: the chest window shows no {name} slot {slot}");
                return;
            };
            self.script_at(rect);
            return;
        }
        if !self.character_covers() {
            log::info!("script: error: the character window isn't open, so {name} slot {slot} isn't under the mouse");
            return;
        }
        let count = self.game.as_ref().map_or(0, |game| match role {
            Role::Main => game.world.main_slots.len(),
            Role::Trash => game.world.trash_slots.len(),
            Role::Chest
            | Role::VehicleTrash
            | Role::Input
            | Role::Output
            | Role::Fuel
            | Role::Burnt
            | Role::Modules
            | Role::TurretAmmo
            | Role::CarAmmo
            | Role::Trunk => 0,
        });
        let Some(layout) = self.window_layout() else { return };
        if slot as usize > count {
            log::info!("script: error: {name} slot {slot} is past the {count} the character has");
            return;
        }
        self.script_at(layout.slot(role, slot));
    }

    /// Puts the script's mouse over the centre of the rectangle `[x, y, w, h]`, as a player's would be.
    fn script_at(&mut self, [x, y, w, h]: [f64; 4]) {
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// Puts the script's mouse over chest slot `slot` (from 1) of the open chest window. Only while the window is shown
    /// and the slot is one of its chest's; otherwise it logs an error and the mouse stays.
    fn script_chest(&mut self, slot: u32) {
        if self.chest_screen().is_none() {
            log::info!("script: error: no chest window is open, so chest slot {slot} isn't under the mouse");
            return;
        };
        let count = self.game.as_ref().map_or(0, |game| game.world.screen_slots.len());
        if slot as usize > count {
            log::info!("script: error: chest slot {slot} is past the {count} the chest has");
            return;
        }
        let Some(rect) = self.chest_layout().and_then(|layout| layout.slot(Role::Chest, slot)) else { return };
        self.script_at(rect);
    }

    /// Puts the script's mouse over slot `slot` (from 1) of the open machine window's place `role`. Only while a machine
    /// window is shown and the place is one of its own; otherwise it logs an error and the mouse stays.
    fn script_machine(&mut self, role: Role, slot: u32) {
        let Some(screen) = self.chest_screen() else {
            log::info!("script: error: no machine window is open, so {} {slot} isn't under the mouse", role.name());
            return;
        };
        let parts = Parts::of(screen);
        if parts.index(role, slot).is_none() {
            log::info!("script: error: the machine has no {} slot {slot}, so it isn't under the mouse", role.name());
            return;
        }
        // The place's cell is the window's chest cell with its index in the joined list.
        let Some(index) = parts.index(role, slot) else { return };
        let Some(rect) = self.chest_layout().and_then(|layout| layout.slot(Role::Chest, index)) else { return };
        self.script_at(rect);
    }

    /// Puts the script's mouse over a part of the open settings window (an inserter's, splitter's, turret's or
    /// pump's), or over a size's place on its slider. Only while such a window is shown and has the part; otherwise
    /// it logs an error and the mouse stays.
    fn script_setting(&mut self, spot: SettingSpot) {
        let (Some(settings), Some(layout)) = (self.chest_settings(), self.chest_layout()) else {
            log::info!("script: error: no window with settings is open, so {spot} isn't under the mouse");
            return;
        };
        let rect = match spot {
            SettingSpot::Part(part) => layout.setting(part),
            SettingSpot::Size(n) => settings::slider_point(&settings, n).map(|[x, y]| {
                let [px, py] = layout.layout.right_point(x, y);
                [px - 0.5, py - 0.5, 1.0, 1.0]
            }),
        };
        match rect {
            Some(rect) => self.script_at(rect),
            None => log::info!("script: error: the window has no {spot}, so it isn't under the mouse"),
        }
    }

    /// The quality bar a script's step acts on: the open "Set request" dialog's (with a bar), else the item picker's
    /// (with one). Its layout and its state; None when neither has a bar.
    fn script_bar(&self) -> Option<(quality_bar::Layout, quality_bar::Bar)> {
        if let Some(open) = self.request.as_ref() {
            let geometry = self.request_geometry(open)?;
            return Some((geometry.bar_layout(), open.bar.clone()?));
        }
        let bar = self.picker.as_ref()?.bar.clone()?;
        Some((self.picker_bar_layout()?, bar))
    }

    /// Puts the script's mouse over quality NAME's button of the open quality bar (see `script_bar`). Logs an error,
    /// and the mouse stays, when there is no bar or the quality is not in its list.
    fn script_quality(&mut self, name: &str) {
        let Some((layout, bar)) = self.script_bar() else {
            log::info!("script: error: no quality bar is open, so quality {name} isn't under the mouse");
            return;
        };
        let Some(index) = self.qualities().iter().position(|q| q.name == name) else {
            log::info!("script: error: the quality bar has no quality {name}, so it isn't under the mouse");
            return;
        };
        self.script_at(layout.quality_at(index, bar.plain));
    }

    /// Puts the script's mouse over the quality bar's drop-down, or over a row of its open list. A row needs the list
    /// open; otherwise it logs an error and the mouse stays.
    fn script_comparator(&mut self, spot: ComparatorSpot) {
        let Some((layout, bar)) = self.script_bar() else {
            log::info!("script: error: no quality bar is open, so its comparator isn't under the mouse");
            return;
        };
        let rect = match spot {
            ComparatorSpot::Dropdown => layout.dropdown(),
            ComparatorSpot::Row(_) if !bar.open => {
                log::info!("script: error: the comparator list is closed, so its row isn't under the mouse");
                return;
            }
            ComparatorSpot::Row(row) => layout.row(row),
        };
        self.script_at(rect);
    }

    /// Puts the script's mouse over the green button of the open "Set request" dialog, or of the item picker with a
    /// bar. Logs an error, and the mouse stays, when there is neither.
    fn script_confirm(&mut self) {
        if let Some(open) = self.request.as_ref() {
            let Some(geometry) = self.request_geometry(open) else { return };
            self.script_at(geometry.green_box());
            return;
        }
        match self.picker_bar_layout() {
            Some(layout) => self.script_at(layout.green()),
            None => log::info!("script: error: no green button is open, so it isn't under the mouse"),
        }
    }

    /// Puts the script's mouse over the open machine window's change-recipe button. Only while a machine window with
    /// the button is shown; otherwise it logs an error and the mouse stays.
    fn script_change_recipe(&mut self) {
        let Some(rect) = self.chest_layout().and_then(|layout| layout.recipe) else {
            log::info!("script: error: no machine window with a recipe button is open");
            return;
        };
        self.script_at(rect);
    }

    /// Puts the script's mouse over the open vehicle window's equipment button. As [`App::script_change_recipe`].
    fn script_equipment_button(&mut self) {
        let Some(rect) = self.chest_layout().and_then(|layout| layout.equipment) else {
            log::info!("script: error: no vehicle window with an equipment button is open");
            return;
        };
        self.script_at(rect);
    }

    /// The equipment window's geometry now, while it is shown (see [`App::equipment_geometry`]).
    fn equipment_shown_geometry(&self) -> Option<equipment::Geometry> {
        let grid = self.equipment_grid()?;
        self.equipment_geometry(self.game.as_ref()?, &grid)
    }

    /// Puts the script's mouse over the middle of cell (`x`, `y`) of the equipment window's grid. Only while the window
    /// is shown and the cell is in its grid; otherwise it logs an error and the mouse stays.
    fn script_equipment(&mut self, x: u32, y: u32) {
        let Some(geometry) = self.equipment_shown_geometry().filter(|g| x < g.w && y < g.h) else {
            log::info!("script: error: no equipment cell {x},{y} is shown");
            return;
        };
        self.script_at(geometry.cell(x, y));
    }

    /// Puts the script's mouse over the equipment window's logistics checkbox, while it has one.
    fn script_equipment_logistics(&mut self) {
        let Some(geometry) = self.equipment_shown_geometry().filter(|g| g.logistics.is_some()) else {
            log::info!("script: error: no equipment window with a logistics switch is shown");
            return;
        };
        self.script_at(geometry.logistics_rect());
    }

    /// Puts the script's mouse over a rectangle of the vehicle's logistics panel (`rect` in the panel's coordinates), when
    /// the chest window shows the panel. Otherwise it logs an error and the mouse stays.
    fn script_panel_at(&mut self, rect: Option<[f64; 4]>, what: &str) {
        let Some(layout) = self.chest_layout() else {
            log::info!("script: error: no chest window is open, so the vehicle's {what} isn't under the mouse");
            return;
        };
        match rect {
            Some([x, y, w, h]) => self.script_at(layout.layout.third_at(x, y, w, h)),
            None => log::info!("script: error: the vehicle's logistics panel shows no {what}"),
        }
    }

    /// Puts the script's mouse over a switch of the vehicle's logistics panel.
    fn script_logistics(&mut self, spot: input_script::LogisticsSpot) {
        let rect = self.chest_layout().and_then(|layout| {
            layout.logistics.as_ref().map(|panel| match spot {
                input_script::LogisticsSpot::On => panel.logistics_row(),
                input_script::LogisticsSpot::Trash => panel.trash_row(),
                input_script::LogisticsSpot::Add => panel.add_button(),
            })
        });
        self.script_panel_at(rect, "switch");
    }

    /// Puts the script's mouse over a part of a section of the vehicle's logistics panel: its switch, its bin, or its
    /// group's pencil (measured with its name, as the panel draws it).
    fn script_section(&mut self, index: u32, part: input_script::SectionPart) {
        if part == input_script::SectionPart::Group {
            match self.pencil_rects().into_iter().find(|(i, _)| *i == index) {
                Some((_, rect)) => self.script_at(rect),
                None => {
                    log::info!("script: error: the vehicle's logistics panel shows no group pencil for section {index}")
                }
            }
            return;
        }
        let rect = self.chest_layout().and_then(|layout| {
            layout.logistics.as_ref().and_then(|panel| match part {
                input_script::SectionPart::Active => panel.section_box(index),
                input_script::SectionPart::Remove => panel.section_bin(index),
                input_script::SectionPart::Group => None,
            })
        });
        self.script_panel_at(rect, "section part");
    }

    /// Puts the script's mouse over slot `slot` of section `index` of the vehicle's logistics panel.
    fn script_request(&mut self, index: u32, slot: u32) {
        let rect =
            self.chest_layout().and_then(|layout| layout.logistics.as_ref().and_then(|p| p.slot_rect(index, slot)));
        self.script_panel_at(rect, "request slot");
    }

    /// Puts the script's mouse over a part of the open "Set request" dialog: its minimum or maximum field, or its green
    /// button. Logs an error, and the mouse stays, while no such dialog is open.
    fn script_request_field(&mut self, spot: input_script::RequestSpot) {
        let Some(open) = self.request.as_ref() else {
            log::info!("script: error: no set request dialog is open, so its field isn't under the mouse");
            return;
        };
        let Some(geometry) = self.request_geometry(open) else { return };
        let rect = match spot {
            input_script::RequestSpot::Min => geometry.min_box(),
            input_script::RequestSpot::Max => geometry.max_box(),
            input_script::RequestSpot::Confirm => geometry.green_box(),
        };
        self.script_at(rect);
    }

    /// The open "Set request" dialog's slider: with no position the mouse goes over the minimum's or maximum's handle;
    /// with one, the handle is pressed on its middle, dragged to the middle of that place, and let go there. Needs a
    /// chosen item (else an error in the log).
    fn script_request_slider(&mut self, low: bool, position: Option<u32>) {
        let Some(mut open) = self.request.take() else {
            log::info!("script: error: no set request dialog is open, so its slider isn't moved");
            return;
        };
        let geometry = self.request_geometry(&open);
        let (Some(geometry), true) = (geometry, open.chosen()) else {
            self.request = Some(open);
            log::info!("script: error: the set request dialog has no item, so its slider isn't moved");
            return;
        };
        let at = if low { open.min_at } else { open.max_at };
        let handle = geometry.handle(low, at);
        match position {
            None => {
                self.request = Some(open);
                self.script_at(handle);
            }
            Some(place) => {
                let centre = geometry.to_interface_x(handle[0] + handle[2] / 2.0);
                open.press_handle(low, centre);
                open.drag_to(request::handle_centre(low, place));
                open.release();
                let rect = geometry.handle(low, place);
                self.request = Some(open);
                self.script_at(rect);
            }
        }
    }

    /// Puts the script's mouse over a part of the open "Change logistic group" dialog: its name or multiplier field, or
    /// its green button. Logs an error, and the mouse stays, while no such dialog is open.
    fn script_group_field(&mut self, spot: input_script::GroupSpot) {
        let Some(open) = self.group.as_ref() else {
            log::info!("script: error: no change logistic group dialog is open, so its field isn't under the mouse");
            return;
        };
        let rect = match spot {
            input_script::GroupSpot::Name => open.name_box(),
            input_script::GroupSpot::Multiplier => open.multiplier_box(),
            input_script::GroupSpot::Confirm => open.enter_box(),
        };
        self.script_at(rect);
    }

    /// Puts the script's mouse over the open group dialog's row or bin for group `name` (the empty name is the empty
    /// group's row, which has no bin). Logs an error, and the mouse stays, when there is no such row.
    fn script_group(&mut self, name: &str, act: input_script::GroupAct) {
        let Some(open) = self.group.as_ref() else {
            log::info!(
                "script: error: no change logistic group dialog is open, so group {name:?} isn't under the mouse"
            );
            return;
        };
        let groups = self.force_groups();
        // Row 0 is the empty group; the force's groups follow in order.
        let row = if name.is_empty() { Some(0) } else { groups.iter().position(|(g, _)| g == name).map(|i| i + 1) };
        let rect = row.and_then(|row| match act {
            input_script::GroupAct::Row => open.row_box(row),
            input_script::GroupAct::Delete => open.bin_box(row),
        });
        match rect {
            Some(rect) => self.script_at(rect),
            None => log::info!("script: error: the group dialog shows no {act:?} for group {name:?}"),
        }
    }

    /// Puts the script's mouse over the open machine window's limit button. Only while the window is shown and has a
    /// limit button (its bar is sent); otherwise it logs an error and the mouse stays.
    fn script_limit(&mut self) {
        let Some(layout) = self.chest_layout() else {
            log::info!("script: error: no chest window is open, so the limit button isn't under the mouse");
            return;
        };
        let Some(rect) = layout.limit_button() else {
            log::info!("script: error: the chest window has no limit button");
            return;
        };
        self.script_at(rect);
    }

    /// The picker's pieces of a frame: its lists are kept up to date, and it is dropped when its window or slot is gone
    /// (the window closed, another unit's, or the slot can't be set now). A target press is dropped the same way. Called
    /// before the frame is drawn.
    fn picker_frame(&mut self) {
        if let Some(game) = self.game.as_ref() {
            for source in
                [picker::Source::Items, picker::Source::Targets, picker::Source::Fluids, picker::Source::Signals]
            {
                self.picker_items[source.index()].update(source, game.gui_db());
            }
        }
        if let Some((unit, _)) = self.target_press
            && self.chest_screen().is_none_or(|screen| screen.unit != unit)
        {
            self.target_press = None;
        }
        if let Some(unit) = self.flush_press.as_ref().map(|p| p.unit)
            && self.chest_screen().is_none_or(|screen| screen.unit != unit)
        {
            self.flush_press = None;
        }
        let Some(open) = self.picker.as_ref() else { return };
        let (unit, slot, source) = (open.unit, open.slot, open.source);
        // A planner's picker hangs on its place (or its dialog's icon) while that is in view.
        let kept = if self.planner_pick().is_some() {
            self.planner_pick_screen().is_some()
        } else if source == picker::Source::Signals {
            // The signal picker hangs on the blueprint window (or the book's dialog), and stays while it is open.
            self.blueprint.is_some() || self.book_dialog_open()
        } else {
            self.chest_screen().is_some_and(|screen| screen.unit == unit)
                && self.chest_settings().is_some_and(|s| s.can_pick(source, slot))
        };
        if !kept {
            self.picker = None;
        }
    }

    /// The part of the open picker's slot: a target slot for the targets, else a filter slot.
    fn picker_part(&self) -> Option<settings::Part> {
        let open = self.picker.as_ref()?;
        Some(match open.source {
            picker::Source::Targets => settings::Part::Target(open.slot),
            _ => settings::Part::Filter(open.slot),
        })
    }

    /// The rectangle of the picker's slot in window pixels, while a picker is open and its window is shown.
    fn picker_slot(&self) -> Option<[f64; 4]> {
        if self.planner_pick().is_some() {
            return self.planner_pick_screen();
        }
        if let Some(open) = self.picker.as_ref()
            && open.source == picker::Source::Signals
        {
            return self.blueprint_icon_rect(open.slot);
        }
        self.chest_layout()?.setting(self.picker_part()?)
    }

    /// The rectangle of icon `index` of the open blueprint window, in screen pixels, while the window is open.
    fn blueprint_icon_rect(&self, index: u32) -> Option<[f64; 4]> {
        // The book's dialog has the icons too: its slot is the dialog's.
        if self.book_dialog_open() {
            let (size, scale) = self.screen_scale()?;
            let place = planner_window::edit_place(size, scale);
            return Some(blueprint_window::to_screen(place, planner_window::edit_icon(index)));
        }
        let open = self.blueprint.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let place = open.window(renderer.size(), window.scale_factor());
        Some(blueprint_window::to_screen(place, blueprint_window::icon_slot(index)))
    }

    /// The name the picker shows as chosen: with a quality bar, the item it has chosen (which may differ from the slot's
    /// until it is confirmed); else the name the slot holds, if any. A signal picker shows the icon's own signal.
    fn picker_chosen(&self) -> Option<String> {
        let open = self.picker.as_ref()?;
        if open.source == picker::Source::Signals || self.planner_pick().is_some() {
            return open.chosen.clone();
        }
        if open.bar.is_some() {
            return open.chosen.clone();
        }
        self.chest_settings()?.chosen(open.source, open.slot).map(String::from)
    }

    /// The names the picker can not take: the targets in the turret's other slots.
    fn picker_taken(&self) -> Vec<String> {
        if self.planner_pick().is_some()
            || self.picker.as_ref().is_some_and(|open| open.source == picker::Source::Signals)
        {
            return Vec::new();
        }
        match (self.picker.as_ref(), self.chest_settings()) {
            (Some(open), Some(settings)) => settings.taken(open.source, open.slot),
            _ => Vec::new(),
        }
    }

    /// The picker's window rectangle and the window scale, while a picker is open over a slot that is shown.
    fn picker_geometry(&self) -> Option<([f64; 4], f64)> {
        let slot = self.picker_slot()?;
        let open = self.picker.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let scale = window.scale_factor();
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), scale),
            scale,
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar()[3];
        let items = &self.picker_items[open.source.index()];
        let shape = picker::shape(open.source, items.pages());
        Some(picker::window(slot, renderer.size(), scale, bar, shape, self.picker_extra()))
    }

    /// The height the picker has under its grid for its quality bar: the bar's, while the picker has one, else none.
    fn picker_extra(&self) -> f64 {
        match self.picker.as_ref().and_then(|open| open.bar.as_ref()) {
            Some(_) => quality_bar::HEIGHT,
            None => 0.0,
        }
    }

    /// The game's qualities, lowest level first (the quality bar's buttons). None until the game is there.
    fn qualities(&self) -> &[QualityInfo] {
        match self.game.as_ref() {
            Some(game) => &game.world.qualities,
            None => &[],
        }
    }

    /// The quality bar of the open picker over its window: its places, while the picker has a bar and its window is shown.
    fn picker_bar_layout(&self) -> Option<quality_bar::Layout> {
        let open = self.picker.as_ref()?;
        open.bar.as_ref()?;
        let (rect, scale) = self.picker_geometry()?;
        let items = &self.picker_items[open.source.index()];
        let h0 = chooser::height(picker::shape(open.source, items.pages()));
        let screen = f64::from(self.renderer.as_ref()?.size().1);
        Some(quality_bar::Layout::new(rect, scale, h0, true, screen))
    }

    /// What the mouse is over in the open picker's quality bar (its open list first, wherever it is). None without a bar,
    /// or with the cursor off the window.
    fn picker_bar_point(&self) -> Option<quality_bar::Hit> {
        if !self.cursor_inside {
            return None;
        }
        let open = self.picker.as_ref()?;
        let bar = open.bar.as_ref()?;
        let layout = self.picker_bar_layout()?;
        layout.hit((self.cursor.x, self.cursor.y), bar, self.qualities().len())
    }

    /// The picker's window rectangle, its scale and its crafting grid, while it is open over a slot that is shown.
    fn picker_grid(&self) -> Option<([f64; 4], f64, crafting::Grid)> {
        let (rect, scale) = self.picker_geometry()?;
        let open = self.picker.as_ref()?;
        let items = &self.picker_items[open.source.index()];
        let shape = picker::shape(open.source, items.pages());
        let grid = chooser::grid(rect, scale, items.pages(), &open.panel, shape);
        Some((rect, scale, grid))
    }

    /// The picker's hit at the cursor, while it is open. None outside its window (or with the cursor off the window), and
    /// over its quality bar, whose parts are the bar's own.
    fn picker_point(&self) -> Option<chooser::Hit> {
        if !self.cursor_inside || self.picker_bar_point().is_some() {
            return None;
        }
        let (rect, scale, grid) = self.picker_grid()?;
        chooser::hit((self.cursor.x, self.cursor.y), rect, scale, &grid)
    }

    /// Opens the picker of `source` for slot `slot` of the open inserter, turret or pump, with the name the slot holds.
    /// An inserter's or a splitter's item filter gets the quality bar, once a quality besides normal is unlocked; it
    /// starts from the slot's quality and comparator (any quality for an empty slot).
    fn open_picker(&mut self, source: picker::Source, slot: u32) {
        let (Some(unit), Some(settings)) = (self.chest_screen().map(|s| s.unit), self.chest_settings()) else {
            return;
        };
        let items = &self.picker_items[source.index()];
        let mut open = picker::Open::new(source, unit, slot, settings.chosen(source, slot), items);
        let filters = matches!(settings, settings::Settings::Inserter { .. } | settings::Settings::Splitter { .. });
        if source == picker::Source::Items && filters && quality_bar::shown(self.qualities()) {
            let spec = quality_bar::opened(settings.filter(slot), settings.filter_spec(slot).as_ref());
            open.bar = Some(quality_bar::Bar::new(spec));
        }
        self.picker = Some(open);
    }

    /// The picker's share of an input, while it is open: it has the mouse and the wheel, and no other key. Escape and
    /// the open-character control close it alone. A press on its close button closes it, a tab opens, and a cell sets
    /// the slot and closes it, or with a quality bar only chooses the item (see `picker_choose`). A press elsewhere
    /// closes it. The wheel scrolls its grid. True when taken.
    fn picker_input(&mut self, input: Input, mods: Mods) -> bool {
        if matches!(input, Input::Mouse(_)) {
            self.chest_held.press(input);
        }
        if matches!(input, Input::Key(KeyCode::Escape)) {
            // Escape closes the quality bar's open list first, then the picker.
            match self.picker.as_mut().and_then(|open| open.bar.as_mut()) {
                Some(bar) if bar.open => bar.open = false,
                _ => self.picker = None,
            }
            return true;
        }
        if self.keybinds.pressed(Control::OpenCharacter, input, mods) {
            // The character key confirms a picker with a quality bar when it has something to confirm, and closes it
            // otherwise.
            if !self.picker_confirm() {
                self.picker = None;
            }
            return true;
        }
        let point = self.picker_point();
        match input {
            Input::WheelUp | Input::WheelDown => {
                if let Some(chooser::Hit::Crafting(_) | chooser::Hit::Window) = point
                    && let Some(open) = self.picker.as_mut()
                {
                    let by = if input == Input::WheelUp { -1 } else { 1 };
                    let pages = self.picker_items[open.source.index()].pages();
                    if let Some(page) = open.panel.page(pages) {
                        let shape = picker::shape(open.source, pages);
                        open.panel.scroll_by(by, pages[page].rows.len(), shape.rows);
                    }
                }
                true
            }
            Input::Mouse(button) => {
                let button = quickbar_button(button);
                if self.picker_bar_press(button) {
                    return true;
                }
                match point {
                    // Outside it, it closes, with any modifiers.
                    None => self.picker = None,
                    // Inside, a press with Alt, or with Shift and Ctrl, is taken and does nothing.
                    Some(hit) => {
                        if let Some(with) = self.window_modifiers() {
                            let plain = button == quickbar::Button::Left && with == inventory::Modifiers::None;
                            match hit {
                                chooser::Hit::Close if plain => self.picker = None,
                                chooser::Hit::Crafting(hit) => self.picker_click(button, with, hit),
                                _ => {}
                            }
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// What a click on the picker's grid does (see `picker::click`): it opens the tab, or sets the slot to the name of
    /// its cell and closes the picker.
    fn picker_click(&mut self, button: quickbar::Button, with: inventory::Modifiers, hit: crafting::Hit) {
        let taken = self.picker_taken();
        let planner = self.planner_pick();
        let Some(open) = self.picker.as_mut() else { return };
        let items = &self.picker_items[open.source.index()];
        match picker::click(button, with, hit, items, &open.panel, &taken) {
            chooser::Action::Nothing => {}
            chooser::Action::Open(group) => open.panel.open(&group),
            chooser::Action::Choose(name) => {
                let (unit, slot, source) = (open.unit, open.slot, open.source);
                if source == picker::Source::Signals {
                    self.picker = None;
                    if planner.is_some() {
                        self.planner_set_icon(slot, &name);
                    } else if self.book_dialog_open() {
                        self.book_set_icon(slot, &name);
                    } else {
                        self.blueprint_set_signal(slot, &name);
                    }
                    return;
                }
                if open.bar.is_some() {
                    self.picker_choose(name);
                    return;
                }
                self.picker = None;
                if let Some(pick) = planner {
                    self.planner_pick_set(pick, &name, None);
                    return;
                }
                if let Some(command) =
                    self.chest_settings().and_then(|s| settings::set_chosen(&s, source, unit, slot, &name))
                {
                    self.send_setting(command);
                }
            }
        }
    }

    /// Chooses `name` in the picker with a quality bar: the item is chosen (orange) and the bar takes it, and the picker
    /// stays open. A second click on the same item within the double-click time confirms, as the green button does.
    fn picker_choose(&mut self, name: String) {
        let now = Instant::now();
        let Some(slot) = self.picker.as_ref().map(|open| open.slot) else { return };
        let slot_empty = match self.planner_pick() {
            Some(pick) => self.planner.as_ref().is_some_and(|p| p.choice(pick).0.is_none()),
            None => self.chest_settings().is_some_and(|s| s.filter(slot).is_none()),
        };
        let Some(open) = self.picker.as_mut() else { return };
        let double = request::is_double(open.last.as_ref().map(|(n, at)| (n.as_str(), *at)), &name, now);
        let nothing_chosen = open.chosen.is_none();
        if let Some(bar) = open.bar.as_mut() {
            bar.item(nothing_chosen, slot_empty);
        }
        open.chosen = Some(name.clone());
        open.last = Some((name, now));
        if double {
            self.picker_confirm();
        }
    }

    /// Confirms the picker with its quality bar: the slot is set to the chosen item (none for a quality alone) with the
    /// bar's quality and comparator, and the picker closes. False, and nothing changes, when the bar has nothing to
    /// confirm (no item and any quality) or the picker has no bar.
    fn picker_confirm(&mut self) -> bool {
        let Some(open) = self.picker.as_ref() else { return false };
        let Some(bar) = open.bar.as_ref() else { return false };
        if !bar.confirms(open.chosen.is_some()) {
            return false;
        }
        if let Some(pick) = self.planner_pick() {
            // A planner's bar confirms only with its item chosen, so the key is there.
            let (Some(key), spec) = (open.chosen.clone(), bar.spec.clone()) else { return false };
            self.picker = None;
            self.planner_pick_set(pick, &key, Some(&spec));
            return true;
        }
        let filter = Filter { item: open.chosen.clone().unwrap_or_default(), spec: Some(bar.spec.to_wire()) };
        let (unit, slot) = (open.unit, open.slot);
        self.picker = None;
        if let Some(command) = self.chest_settings().and_then(|s| settings::set_filter(&s, unit, slot, filter)) {
            self.send_setting(command);
        }
        true
    }

    /// The quality bar's share of a press in the open picker, true when the bar takes it. While its list is open, a left
    /// press on a row chooses that row, and any other press closes the list only. Otherwise the drop-down opens the list,
    /// a quality's button chooses that quality and the green button confirms; the bar's frame takes a press and does
    /// nothing. Off the bar, false.
    fn picker_bar_press(&mut self, button: quickbar::Button) -> bool {
        let Some(bar) = self.picker.as_ref().and_then(|open| open.bar.as_ref()) else { return false };
        let list_open = bar.open;
        let hit = self.picker_bar_point();
        let left = button == quickbar::Button::Left;
        if list_open {
            let row = match hit {
                Some(quality_bar::Hit::Row(row)) if left => Some(row),
                _ => None,
            };
            if let Some(bar) = self.picker.as_mut().and_then(|open| open.bar.as_mut()) {
                if let Some(row) = row {
                    bar.row(row);
                }
                bar.open = false;
            }
            return true;
        }
        let Some(hit) = hit else { return false };
        if !left {
            return true;
        }
        match hit {
            quality_bar::Hit::Dropdown => {
                if let Some(bar) = self.picker.as_mut().and_then(|open| open.bar.as_mut()) {
                    bar.open = true;
                }
            }
            quality_bar::Hit::Quality(k) => {
                let name = self.qualities().get(k).map(|q| q.name.clone());
                if let Some(name) = name
                    && let Some(bar) = self.picker.as_mut().and_then(|open| open.bar.as_mut())
                {
                    bar.quality(&name);
                }
            }
            quality_bar::Hit::Green => {
                self.picker_confirm();
            }
            quality_bar::Hit::Row(_) | quality_bar::Hit::Frame => {}
        }
        true
    }

    /// The tooltip of the blueprint window's part under the mouse: the signal picker's, while it is open, else the
    /// window's own (a header button's text or a component's item).
    fn blueprint_target(&self, mouse: (f64, f64)) -> Option<tooltip::Target> {
        if self.picker.is_some() {
            return self.picker_target(mouse);
        }
        let open = self.blueprint.as_ref()?;
        let words = self.game.as_ref()?.words()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let scale = window.scale_factor();
        let hit = open.hit(mouse, renderer.size(), scale)?;
        let subject = open.tip_subject(hit, words)?;
        let rect = open.hit_rect(hit)?;
        let place = open.window(renderer.size(), scale);
        Some(tooltip::Target {
            subject,
            anchor: blueprint_window::to_screen(place, rect),
            shift: tooltip::SLOT_SHIFT * scale,
        })
    }

    /// The tooltip of the planner window's part under the mouse: its picker's cell, while the picker is open, else the
    /// window's own (see `planner_window::Open::tip_subject`), over the part's rectangle (a main slot as the character's
    /// window shows it, with no shift).
    fn planner_target(&self, mouse: (f64, f64)) -> Option<tooltip::Target> {
        if self.picker.is_some() {
            return self.picker_target(mouse);
        }
        let open = self.planner.as_ref()?;
        let game = self.game.as_ref()?;
        let words = game.words()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let (size, scale) = (renderer.size(), window.scale_factor());
        let hit = open.hit(mouse, size, scale)?;
        // As in the character's window, the slots have no box while the hand holds something.
        if matches!(hit, planner_window::Hit::Main(_)) && game.hand.item.is_some() {
            return None;
        }
        let subject = open.tip_subject(hit, words, &game.world.main_slots)?;
        let rect = open.hit_rect(hit)?;
        let place = open.window(size, scale);
        let shift = if matches!(hit, planner_window::Hit::Main(_)) { 0.0 } else { tooltip::SLOT_SHIFT * scale };
        Some(tooltip::Target { subject, anchor: blueprint_window::to_screen(place, rect), shift })
    }

    /// The info box of the item picker under the mouse: a cell's name (an item's, an entity's or a fluid's) or a group's
    /// tab, placed as the chooser's are. Nothing else has one while the picker is open.
    fn picker_target(&self, mouse: (f64, f64)) -> Option<tooltip::Target> {
        let open = self.picker.as_ref()?;
        let (_, scale, grid) = self.picker_grid()?;
        let items = &self.picker_items[open.source.index()];
        let pages = items.pages();
        let words = self.game.as_ref()?.words()?;
        if let Some(quality_bar::Hit::Quality(k)) = self.picker_bar_point() {
            // A quality's button has its name in a plain line, placed as a cell's box is.
            let name = self.qualities().get(k)?.name.as_str();
            let text = words.ui("", "quality-selection-tooltip").replace("__1__", words.quality(name));
            let anchor = self.picker_bar_layout()?.quality_at(k, open.bar.as_ref()?.plain);
            return Some(tooltip::Target {
                subject: tooltip::Subject::Title(text),
                anchor,
                shift: tooltip::SLOT_SHIFT * scale,
            });
        }
        match self.picker_point()? {
            chooser::Hit::Crafting(crafting::Hit::Recipe { row, col }) => {
                let page = open.panel.page(pages)?;
                let index = *pages[page].rows.get(row)?.get(col)?;
                let name = items.list().get(index)?.name.as_str();
                let subject = match open.source {
                    picker::Source::Items => tooltip::Subject::Item(ItemId::normal(name)),
                    picker::Source::Targets => tooltip::Subject::Title(words.entity(name).to_string()),
                    picker::Source::Fluids => tooltip::Subject::Title(words.fluid(name).to_string()),
                    picker::Source::PlannerEntities
                    | picker::Source::PlannerTiles
                    | picker::Source::UpgradeFrom
                    | picker::Source::UpgradeTo => {
                        planner_window::key_subject(name, words).unwrap_or_else(|| tooltip::Subject::Title(name.into()))
                    }
                    picker::Source::Signals => match unleashed_assets::gui::signal_parts(name) {
                        Some(("item", item)) => tooltip::Subject::Item(ItemId::normal(item)),
                        Some(("fluid", fluid)) => tooltip::Subject::Title(words.fluid(fluid).to_string()),
                        // The words don't name virtual signals yet, so the signal's own name is shown.
                        Some((_, signal)) => tooltip::Subject::Title(signal.to_string()),
                        None => tooltip::Subject::Title(name.to_string()),
                    },
                };
                Some(tooltip::Target { subject, anchor: grid.cell(row, col), shift: tooltip::SLOT_SHIFT * scale })
            }
            chooser::Hit::Crafting(crafting::Hit::Tab(n)) => Some(tooltip::Target {
                subject: tooltip::Subject::Group(pages.get(n)?.group.clone()),
                anchor: tooltip::group_anchor(mouse, scale),
                shift: 0.0,
            }),
            _ => None,
        }
    }

    /// Puts the script's mouse over the item picker's cell of item `name`: its group's tab is opened and its row is
    /// scrolled into view first. Otherwise it logs an error and the mouse stays.
    fn script_pick(&mut self, name: &str) {
        if self.request.is_some() {
            return self.script_request_pick(name);
        }
        let Some(source) = self.picker.as_ref().map(|open| open.source) else {
            log::info!("script: error: no item picker is open, so item {name} isn't under the mouse");
            return;
        };
        let items = &self.picker_items[source.index()];
        // A planner's list is keyed (`entity/NAME`), so a bare name is the key of its entry with that name.
        let key = match self.planner_pick() {
            Some(_) if !name.contains('/') => items
                .list()
                .iter()
                .map(|recipe| recipe.name.as_str())
                .find(|key| unleashed_assets::gui::signal_parts(key).is_some_and(|(_, bare)| bare == name))
                .unwrap_or(name)
                .to_string(),
            _ => name.to_string(),
        };
        let Some((group, row, col)) = picker::find(items, Some(&key)) else {
            log::info!("script: error: there is no item {name} to pick, so it isn't under the mouse");
            return;
        };
        let visible = picker::shape(source, items.pages()).rows;
        let Some(open) = self.picker.as_mut() else { return };
        open.panel.open(&group);
        picker::scroll_to(&mut open.panel, row, visible);
        let Some((_, _, grid)) = self.picker_grid() else { return };
        let [x, y, w, h] = grid.cell(row, col);
        self.script_at([x, y, w, h]);
    }

    /// Puts the script's mouse over the "Set request" dialog's cell of item `name`, its tab open and its row in view, as
    /// `script_pick` does for the item picker. Logs an error, and the mouse stays, when there is no such item.
    fn script_request_pick(&mut self, name: &str) {
        let Some(mut open) = self.request.take() else { return };
        let items = &self.picker_items[picker::Source::Items.index()];
        let Some((group, row, col)) = picker::find(items, Some(name)) else {
            self.request = Some(open);
            log::info!("script: error: there is no item {name} to pick, so it isn't under the mouse");
            return;
        };
        let visible = picker::shape(picker::Source::Items, items.pages()).rows;
        open.panel.open(&group);
        picker::scroll_to(&mut open.panel, row, visible);
        let cell = self
            .request_geometry(&open)
            .map(|geometry| geometry.grid(&self.picker_items[0], &open.panel).cell(row, col));
        self.request = Some(open);
        match cell {
            Some(rect) => self.script_at(rect),
            None => log::info!("script: error: the set request dialog has no picker to pick {name} in"),
        }
    }

    /// Puts the script's mouse over the recipe `name` in the open recipe chooser: its group's tab is opened first, and
    /// the cell must then be in view. Otherwise it logs an error and the mouse stays.
    fn script_chooser_recipe(&mut self, name: &str) {
        let Some(index) = self.chooser_pages.recipes().iter().position(|r| r.name == name) else {
            log::info!("script: error: there is no recipe {name} in the machine's list, so it isn't under the mouse");
            return;
        };
        let group = self.chooser_pages.recipes()[index].group.clone();
        self.chooser_panel.open(&group);
        let pages = self.chooser_pages.pages();
        let found = self.chooser_panel.page(pages).and_then(|page| {
            pages[page]
                .rows
                .iter()
                .enumerate()
                .find_map(|(row, cells)| cells.iter().position(|&i| i == index).map(|col| (row, col)))
        });
        let Some((row, col)) = found else {
            log::info!("script: error: recipe {name} isn't in the open group, so it isn't under the mouse");
            return;
        };
        let page = self.chooser_panel.page(pages).unwrap_or(0);
        let scroll = self.chooser_panel.scroll(pages[page].rows.len(), crafting::VISIBLE_ROWS);
        if row < scroll || row >= scroll + crafting::VISIBLE_ROWS {
            log::info!("script: error: recipe {name} isn't in view, so it isn't under the mouse");
            return;
        }
        let Some((rect, scale)) = self.chooser_geometry() else { return };
        let shape = crafting::Shape::full(self.chooser_pages.pages().len());
        let grid = chooser::grid(rect, scale, self.chooser_pages.pages(), &self.chooser_panel, shape);
        let [x, y, w, h] = grid.cell(row, col);
        self.script_at([x, y, w, h]);
    }

    /// Puts the script's mouse over the crafting panel's cell of recipe `name`, at the cell's centre. Only while the
    /// window is open, the recipe's group is open and its row is in view; otherwise it logs an error and the mouse stays.
    fn script_recipe(&mut self, name: &str) {
        if self.chooser_screen().is_some() {
            self.script_chooser_recipe(name);
            return;
        }
        if !self.character_covers() {
            log::info!("script: error: the character window isn't open, so recipe {name} isn't under the mouse");
            return;
        }
        let Some(layout) = self.window_layout() else { return };
        let grid = self.crafting_grid(&layout);
        let Some(game) = self.game.as_ref() else { return };
        let pages = self.inventory.crafting_pages();
        let Some(page) = self.inventory.crafting().page(pages) else {
            log::info!("script: error: there are no recipes, so recipe {name} isn't under the mouse");
            return;
        };
        let found = pages[page].rows.iter().enumerate().find_map(|(row, cells)| {
            cells.iter().position(|&i| game.world.recipes.get(i).is_some_and(|r| r.name == name)).map(|col| (row, col))
        });
        let Some((row, col)) = found else {
            log::info!("script: error: recipe {name} isn't in the open group, so it isn't under the mouse");
            return;
        };
        let scroll = self.inventory.crafting().scroll(pages[page].rows.len(), crafting::VISIBLE_ROWS);
        if row < scroll || row >= scroll + crafting::VISIBLE_ROWS {
            log::info!("script: error: recipe {name} isn't in view, so it isn't under the mouse");
            return;
        }
        let [x, y, w, h] = grid.cell(row, col);
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// Puts the script's mouse over the crafting panel's tab of group `group`, at the tab's centre. Only while the
    /// window is open; otherwise, or with no such group, it logs an error and the mouse stays.
    fn script_craft_tab(&mut self, group: &str) {
        if !self.character_covers() {
            log::info!("script: error: the character window isn't open, so tab {group} isn't under the mouse");
            return;
        }
        let Some(layout) = self.window_layout() else { return };
        let grid = self.crafting_grid(&layout);
        let Some(n) = self.inventory.crafting_pages().iter().position(|page| page.group == group) else {
            log::info!("script: error: there is no crafting tab {group}");
            return;
        };
        let [x, y, w, h] = grid.tab(n);
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// Types `text` into the search field, one character at a time, as the keyboard would. Logs an error, and types
    /// nothing, unless the keyboard is in the field.
    fn script_type(&mut self, text: &str) {
        if !self.dialog_typing() && (!self.character_covers() || !self.inventory.search_typing()) {
            log::info!("script: error: nothing is typing, so {text:?} isn't typed");
            return;
        }
        for c in text.chars() {
            let mut buf = [0u8; 4];
            self.typed(None, Some(c.encode_utf8(&mut buf)));
        }
    }

    /// Presses `code` (Escape) as a player's key would: the search field takes it while the keyboard is in it, else
    /// the key goes to the window and its keybinds as a real press and release do.
    fn script_key(&mut self, code: KeyCode) {
        if !self.typed(Some(code), None) {
            self.input(Input::Key(code), true);
            self.input(Input::Key(code), false);
        }
    }

    /// Logs a `tip:` line when the hovered thing changes: its kind and its name in the data, or `none`. A change of
    /// counts alone isn't logged.
    fn log_tip(&mut self, subject: Option<tooltip::Subject>) {
        if subject == self.tip_logged {
            return;
        }
        log::info!("tip: {}", tip_name(subject.as_ref()));
        self.tip_logged = subject;
    }

    /// Puts the script's mouse over the shortcut button `name`, at its centre. Logs an error, and the mouse stays, when
    /// the bar isn't shown or has no such button.
    fn script_shortcut(&mut self, name: &str) {
        let Some(layout) = self.shortcut_layout() else {
            log::info!("script: error: the shortcut bar isn't shown, so {name} isn't under the mouse");
            return;
        };
        let Some(n) = self.shortcuts.iter().position(|sc| sc.name == name) else {
            log::info!("script: error: there is no shortcut {name} on the shortcut bar");
            return;
        };
        let [x, y, w, h] = layout.button(n);
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// Puts the script's mouse over slot `slot` (1 to 10) of the quickbar's top row, at the slot's centre, as a
    /// player's mouse would be. The mouse stays there until a `mouse` step. Does nothing before the window exists.
    fn script_quickbar(&mut self, slot: u32) {
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else { return };
        let layout = quickbar_layout(
            self.bars_size(renderer.size(), window.scale_factor()),
            window.scale_factor(),
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        );
        let [x, y, w, h] = layout.slot(0, slot - 1);
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// A mouse button going down or up. A press over the bar is the bar's, so it doesn't start a drag of the camera.
    fn mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if matches!(button, MouseButton::Left | MouseButton::Middle) {
            self.dragging = pressed && self.free_camera() && !self.interface_hit();
        }
        self.input(Input::Mouse(button), pressed);
    }

    /// Sets the modifiers the script presses: Shift if the script holds it, or a control it holds
    /// needs it (a held build-ghost keeps Shift down until it is released).
    fn set_script_modifiers(&mut self) {
        let (mut shift, mut control, mut alt) = (self.script_shift, false, false);
        match self.script_click_key {
            Some(ClickKey::Shift) => shift = true,
            Some(ClickKey::Ctrl) => control = true,
            None => {}
        }
        for c in &self.script_held {
            if let Some(b) = self.keybinds.bindings(*c).first() {
                shift |= b.mods.shift;
                control |= b.mods.control;
                alt |= b.mods.alt;
            }
        }
        let mut state = ModifiersState::empty();
        for (on, flag) in
            [(shift, ModifiersState::SHIFT), (control, ModifiersState::CONTROL), (alt, ModifiersState::ALT)]
        {
            if on {
                state |= flag;
            }
        }
        self.modifiers = state;
    }

    fn key(&mut self, code: KeyCode, pressed: bool, event_loop: &ActiveEventLoop) {
        // The window's own keys return below, before `input` (see `is_window_key`): Alt mode's switch hears them here.
        if is_window_key(code, pressed) {
            self.alt_step(Input::Key(code), pressed);
        }
        match code {
            KeyCode::F11 if pressed => return self.toggle_fullscreen(),
            KeyCode::F10 if pressed => return self.next_present_mode(),
            KeyCode::KeyQ if pressed && self.modifiers.control_key() => return event_loop.exit(),
            _ => {}
        }
        self.input(Input::Key(code), pressed);
    }

    /// Alt mode's switch, first of all: the show-info key going down arms it, and going up while armed switches
    /// Alt mode (logged). Any other press disarms it. Nothing switches with a text field taking the keys, while
    /// spectating, or for a key the window made itself. Modifiers aren't looked at, and nothing is consumed: the
    /// input goes on to the others as before.
    fn alt_step(&mut self, input: Input, pressed: bool) {
        if self.synthetic_key {
            return;
        }
        let blocked =
            self.opts.spectate || self.dialog_typing() || (self.character_covers() && self.inventory.search_typing());
        if blocked {
            self.alt_key.disarm();
            return;
        }
        let its_key = self.keybinds.bindings(Control::ShowInfo).iter().any(|b| is_bound_input(b.input, input));
        if self.alt_key.step(its_key, pressed) {
            self.switch_alt_mode();
        }
    }

    /// Switches Alt mode, logged. The show-info key and the Alt mode button both do this.
    fn switch_alt_mode(&mut self) {
        if let Some(game) = self.game.as_mut() {
            let on = !game.alt_mode;
            game.set_alt_mode(on);
            log::info!("alt mode {}", if on { "on" } else { "off" });
        }
    }

    /// Acts on a key, mouse button or wheel turn as the user's keybinds say.
    fn input(&mut self, input: Input, pressed: bool) {
        self.alt_step(input, pressed);
        let mods = self.mods();
        // While dead, only the Respawn button works (the plain left button, whatever the keybinds); other
        // presses do nothing. Letting go still works.
        if self.game.as_ref().is_some_and(|g| g.playing && g.world.dead.is_some()) {
            if matches!(input, Input::Mouse(MouseButton::Left)) && !self.opts.spectate {
                self.death_button(pressed);
            }
            if pressed {
                return;
            }
        }
        // The library key comes before the windows, so that it opens the library over any of them.
        if self.library_key(input, pressed, mods) {
            return;
        }
        // An open dialog (the "Set request" or the group one) has the mouse, the wheel and the keys first.
        if self.dialog_input(input, pressed, mods) {
            return;
        }
        // Alt + wheel takes the next quality of the held item, before the windows. The notch is used up even when no
        // other quality is held. Nothing while spectating, or with an empty hand.
        if pressed
            && !self.opts.spectate
            && let Some(game) = self.game.as_mut()
            && game.hand.item.is_some()
        {
            let up = self.keybinds.pressed(Control::CycleQualityUp, input, mods);
            let down = self.keybinds.pressed(Control::CycleQualityDown, input, mods);
            if up || down {
                let before = game.hand.clone();
                game.cycle_quality(up);
                if let Some(line) = hand_line(&before, &game.hand, &game.world.main_slots) {
                    log::info!("{line}");
                }
                return;
            }
        }
        // Shift + wheel turns the pages of a book in the hand, before the zoom. Without a book in the hand nothing
        // here takes the input, and the wheel zooms as before.
        if pressed
            && !self.opts.spectate
            && let Some(game) = self.game.as_mut()
            && game.area.book
        {
            let forwards = self.keybinds.pressed(Control::CycleBlueprintForwards, input, mods);
            let backwards = self.keybinds.pressed(Control::CycleBlueprintBackwards, input, mods);
            if forwards || backwards {
                if let Some(command) = game.area.page_step(if forwards { 1 } else { -1 }) {
                    game.send(command);
                }
                return;
            }
        }
        // A release ends a held area tool's drag or paste, whatever the modifiers, and before any window takes it.
        if !pressed {
            self.area_release(input);
        }
        // The character window takes its keys and the mouse over it, then the quickbar takes the mouse and the wheel
        // over it: nothing else of the world hears them.
        // The chest window comes first: it is shown only with the character window shut.
        if self.equipment_input(input, pressed, mods)
            || self.chest_input(input, pressed, mods)
            || self.inventory_keys(input, pressed, mods)
            || self.window_input(input, pressed)
        {
            return;
        }
        if self.bar_input(input, pressed) {
            return;
        }
        // With an area tool in the hand, a build press goes to it (and Escape drops a drag).
        if self.area_press(input, pressed, mods) {
            return;
        }
        // Escape closes the map, as the map key does.
        if pressed && matches!(input, Input::Key(KeyCode::Escape)) && self.controls.map {
            self.set_map(false);
            return;
        }
        // Asking for a chest starts nothing else with the press.
        if self.open_chest(input, pressed, mods) {
            return;
        }
        // The press of an area shortcut on a movement key (Alt + D walks with D) doesn't walk until pressed anew.
        if pressed {
            self.area_keys.pressed(input, is_shortcut(&self.keybinds, input, mods));
        } else {
            self.area_keys.let_go(input);
        }
        let spectate = self.opts.spectate;
        let kb = &self.keybinds;
        let c = &mut self.controls;
        for (control, flag) in [
            (Control::MoveUp, &mut c.up),
            (Control::MoveDown, &mut c.down),
            (Control::MoveLeft, &mut c.left),
            (Control::MoveRight, &mut c.right),
        ] {
            if kb.held(control, input) {
                *flag = pressed && self.area_keys.walks(input);
            }
        }
        // With a capsule in the hand, the use-item control uses it, and that press doesn't mine (the right
        // button is both by default). Not while spectating or in the map view.
        let capsule = !spectate && !c.map && self.game.as_ref().is_some_and(|g| g.held_capsule().is_some());
        // Mining and picking up are off in the map view, where a click drags the camera. A fast
        // transfer (Ctrl + click) is not mining, though the right button is the mine control too.
        if !spectate && kb.held(Control::Mine, input) {
            let was = c.mine;
            c.mine = pressed && !c.map && mines_now(kb, input, mods, capsule);
            if !c.mine {
                c.floor_mine = None;
            } else if !was {
                c.mine_press = c.next_press();
            }
        }
        if !spectate && kb.held(Control::PickItems, input) {
            c.pick = pressed && !c.map && pick_press(kb, input, mods);
        }
        // Letting go of a fast transfer's input ends the drag.
        if !pressed && (kb.held(Control::FastTransfer, input) || kb.held(Control::FastSplit, input)) {
            c.fast = None;
        }
        // Letting go of a paste's input ends it, whatever the modifiers.
        // Letting go of the drop key's input stops the held drops.
        if !pressed && kb.held(Control::DropCursor, input) {
            c.drop = None;
        }
        if !pressed && kb.held(Control::PasteSettings, input) {
            c.paste = None;
        }
        // The use-item press with a capsule in the hand starts a use (see `UseHold`); letting go of its input ends it.
        if pressed && starts_use(kb, input, mods, capsule) {
            c.use_hold.press(input);
        }
        if !pressed {
            c.use_hold.release(input);
        }
        // A press of a fast transfer starts a drag with the hand's item (none: taking items out).
        if !spectate
            && pressed
            && !c.map
            && let Some(half) = fast_mode(kb, input, mods)
            && let Some(game) = self.game.as_ref()
        {
            c.fast = Some(FastDrag::start(half, game.hand.item.clone()));
            c.stop_building();
        }
        // Copy and paste of settings: not while spectating or in the map view. A paste needs an empty
        // hand; with an item in it, the press is a build as ever.
        let mut pasting = false;
        if !spectate
            && !c.map
            && let Some(game) = self.game.as_mut()
        {
            if pressed && kb.pressed(Control::CopySettings, input, mods) {
                game.copy_settings();
            }
            if pressed && kb.pressed(Control::PasteSettings, input, mods) && game.hand.item.is_none() {
                c.paste = Some(EachEntity::default());
                pasting = true;
            }
        }
        self.sync_pan();
        if !spectate && !pasting {
            self.controls.build_input(&self.keybinds, input, mods, pressed);
        }
        if !spectate {
            self.controls.shoot_input(&self.keybinds, input, mods, pressed);
        }
        if !pressed {
            return;
        }
        if !spectate && self.keybinds.pressed(Control::ToggleMap, input, mods) {
            self.set_map(!self.controls.map);
        }
        if !spectate
            && pressed
            && self.keybinds.pressed(Control::RotateQuickBars, input, mods)
            && let Some(game) = self.game.as_mut()
        {
            game.rotate_quickbar_pages(self.opts.quickbar_rows);
        }
        if !spectate && !self.controls.map {
            self.hand_keys(input, mods);
            self.equip_keys(input, mods);
        }
        for (control, steps) in [(Control::ZoomIn, 1.0), (Control::ZoomOut, -1.0)] {
            if self.keybinds.pressed(control, input, mods)
                && let Some(r) = &self.renderer
            {
                let (w, h) = r.size();
                // Following, zoom about the player (the centre), as the game does.
                let anchor = if self.follow { DVec2::new(w as f64, h as f64) * 0.5 } else { self.cursor };
                self.camera.zoom_at(steps, anchor);
            }
        }
    }

    /// The cursor's place in the world, in tiles, when the renderer is up.
    fn cursor_tile(&self) -> Option<[f64; 2]> {
        let r = self.renderer.as_ref()?;
        let (w, h) = r.size();
        Some(self.camera.screen_to_world(self.cursor, DVec2::new(w as f64, h as f64)).into())
    }

    /// Sends an area command, with its log line.
    fn send_area(game: &Game, cmd: Command) {
        if let Some(line) = command_line(&cmd) {
            log::info!("{line}");
        }
        game.send(cmd);
    }

    /// A release of a build key ends the held area tool's drag or paste, whatever the modifiers are by now. The
    /// release goes on to the rest as well: the press it answers may have been a window's.
    fn area_release(&mut self, input: Input) {
        // A downgrade drag ends with the right button's release, and the other drags with a build key's release (only
        // the release itself: a press of the same key is the press's). See `area::release_ends`.
        let builds = [Control::Build, Control::BuildGhost, Control::SuperForcedBuild];
        let built = builds.into_iter().any(|c| self.keybinds.held(c, input));
        let right = input == Input::Mouse(MouseButton::Right);
        let drag = self.game.as_ref().and_then(|g| g.area.drag).map(|d| d.kind);
        if !release_ends(drag, right, built) {
            return;
        }
        let Some(at) = self.cursor_tile() else { return };
        let Some(game) = self.game.as_mut() else { return };
        if game.area.held.is_none() {
            return;
        }
        if let Some(cmd) = game.area.release(at) {
            Self::send_area(game, cmd);
        }
    }

    /// The area tools' presses while one is held: a build key starts a drag or pastes, over the world only. Escape
    /// drops a drag. Returns whether the press was the tools'.
    fn area_press(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        if !pressed {
            return false;
        }
        let at = self.cursor_tile();
        let on_world = self.cursor_inside && !self.interface_point();
        let Some(game) = self.game.as_mut() else { return false };
        if game.area.held.is_none() {
            return false;
        }
        if matches!(input, Input::Key(KeyCode::Escape)) && game.area.drag.is_some() {
            game.area.cancel_drag();
            return true;
        }
        // The right button over the world with the upgrade planner begins a downgrade, and mines nothing.
        if input == Input::Mouse(MouseButton::Right)
            && on_world
            && let Some(at) = at
            && game.area.press_reverse(at)
        {
            return true;
        }
        let mode = build_mode(&self.keybinds, input, mods);
        // Without a build key, the press still stops here when it is the world's (mining, the use-item key, a fast
        // transfer, ...), and the walking, shooting and tool keys go on.
        let Some(mode) = mode else { return stops_at_tool(&self.keybinds, input, mods) };
        if on_world
            && let Some(at) = at
            && let Some(cmd) = game.area.press(at, mode)
        {
            Self::send_area(game, cmd);
        }
        true
    }

    /// The left button went down or up while the character is dead: the Respawn button asks for the respawn
    /// when let go on it (see `DeathScreen::button`).
    fn death_button(&mut self, pressed: bool) {
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else { return };
        let dead = self.game.as_ref().and_then(|g| g.world.dead);
        let cursor = (self.cursor.x, self.cursor.y);
        if self.death.button(pressed, renderer.size(), window.scale_factor(), cursor, dead) {
            log::info!("respawn asked");
            if let Some(game) = self.game.as_ref() {
                game.send(Command::Respawn);
            }
        }
    }

    /// Takes an area tool into the hand, as its key does: the hand's item goes away first (its command is sent), and
    /// the hand's wait ends. Used by the tool keys and the tool's button.
    fn take_area_tool(game: &mut Game, tool: Tool) {
        if let Some(cmd) = game.area.take(tool) {
            Self::send_area(game, cmd);
        }
        game.hand.clear();
        game.cancel_hand_wait();
    }

    /// Takes the copy into the hand, as the paste key does (nothing without a copy). Used by the key and the button.
    fn take_copy(game: &mut Game) {
        let (taken, command) = game.area.take_clip();
        if let Some(cmd) = command {
            Self::send_area(game, cmd);
        }
        if taken {
            game.hand.clear();
            game.cancel_hand_wait();
        }
    }

    /// Undoes or redoes as Ctrl+Z or Ctrl+Y does, and splits a build press that is held. Used by the keys and the
    /// buttons.
    fn undo_or_redo(game: &mut Game, controls: &mut Controls, undo: bool) {
        if undo {
            game.undo();
        } else {
            game.redo();
        }
        controls.split_build_press();
    }

    /// Switches the character's roboport (`movement` false) or movement bonus equipment on or off, sent with the
    /// opposite of what the bridge last said (`character_grid`). Its look changes only when the bridge's `eq` comes.
    /// Nothing is sent without the piece.
    fn equip_switch(&mut self, movement: bool) {
        let Some(game) = self.game.as_ref() else { return };
        let now = shortcut_bar::now(game);
        let (what, current) = if movement { ("movement", now.movement) } else { ("roboport", now.roboport) };
        let Some(on) = current else { return };
        log::info!("equipment: {what} switched {}", if on { "off" } else { "on" });
        game.send(Command::EquipSwitch { movement, on: !on });
    }

    /// The equipment switches' keys (Alt + F and Alt + E, by the keybinds), after the hand's keys.
    fn equip_keys(&mut self, input: Input, mods: Mods) {
        if self.keybinds.pressed(Control::TogglePersonalRoboport, input, mods) {
            self.equip_switch(false);
        }
        if self.keybinds.pressed(Control::ToggleMovementBonus, input, mods) {
            self.equip_switch(true);
        }
    }

    /// Does what a shortcut button's action does, as its key does (see `hand_keys`). A press that the hand changes is
    /// logged and forgets the count of a fast transfer, as the keys' presses do.
    fn shortcut_act(&mut self, act: &ShortcutAct) {
        let before = self.game.as_ref().map(|g| g.hand.clone());
        match act {
            ShortcutAct::AltMode => self.switch_alt_mode(),
            ShortcutAct::ImportString => {
                self.open_import();
            }
            ShortcutAct::Book(item) => self.book_new(item),
            ShortcutAct::Roboport => self.equip_switch(false),
            ShortcutAct::Movement => self.equip_switch(true),
            _ => {
                if let Some(game) = self.game.as_mut() {
                    match act {
                        ShortcutAct::Undo => Self::undo_or_redo(game, &mut self.controls, true),
                        ShortcutAct::Redo => Self::undo_or_redo(game, &mut self.controls, false),
                        ShortcutAct::Paste => Self::take_copy(game),
                        ShortcutAct::Copy => Self::take_area_tool(game, Tool::Copy),
                        ShortcutAct::Cut => Self::take_area_tool(game, Tool::Cut),
                        ShortcutAct::Blueprint => Self::take_area_tool(game, Tool::Blueprint),
                        ShortcutAct::Deconstruct => Self::take_area_tool(game, Tool::Deconstruct),
                        ShortcutAct::Upgrade => Self::take_area_tool(game, Tool::Upgrade),
                        _ => {}
                    }
                }
            }
        }
        if let (Some(before), Some(game)) = (before, self.game.as_mut()) {
            if before.item != game.hand.item {
                game.forget_hand_left();
            }
            if let Some(line) = hand_line(&before, &game.hand, &game.world.main_slots) {
                log::info!("{line}");
            }
        }
    }

    /// A press on the shortcut bar's button `n` (in the bar's order). A mouse press is logged first, with "is off" for a
    /// button that can't be used; the button's action is done when `shortcut_bar::click` says so.
    fn shortcut_press(&mut self, n: usize, input: Input, button: quickbar::Button, mods: Mods) {
        let Some(sc) = self.shortcuts.get(n).cloned() else { return };
        let Some(game) = self.game.as_ref() else { return };
        let state = shortcut_bar::state(&sc.act, &shortcut_bar::now(game));
        if matches!(input, Input::Mouse(_)) {
            let off = if state == shortcut_bar::State::Off { " is off" } else { "" };
            log::info!("shortcut: {}{off}", sc.name);
        }
        if shortcut_bar::click(button, mods, state) {
            self.shortcut_act(&sc.act);
        }
    }

    /// Holds a new, empty blueprint book of `item` in the hand, as `library_take` holds a library stack for a record:
    /// what the hand held goes home, and the library stack is held for a copy of a record. The answer is kept in
    /// `book_new_q` (see `blueprint_answer`).
    fn book_new(&mut self, item: &str) {
        // One at a time: a refusal is known by its number, and the hand must end as the library stack does.
        if self.book_new_q.is_some() {
            log::info!("book: the last new book isn't answered yet");
            return;
        }
        self.hand_home();
        let put = self.game.as_mut().and_then(|g| g.area.begin_record());
        if let Some(put) = put {
            self.blueprint_send(put);
        }
        let q = self.next_request();
        self.book_new_q = Some(q);
        self.blueprint_send(Command::BookNew { q, item: item.to_string() });
    }

    /// Whether the quickbar and the shortcut bar are shown: the character plays and lives (not in --spectate), and the
    /// interface's styles are read.
    fn bar_shown(&self) -> bool {
        self.game.as_ref().is_some_and(|game| {
            !self.opts.spectate && game.playing && game.world.dead.is_none() && game.gui_db().is_some()
        })
    }

    /// The shortcut bar's layout now, beside the quickbar: None when it isn't shown (see `bar_shown`), or when there is
    /// no room for it in the window.
    fn shortcut_layout(&self) -> Option<shortcut_bar::Layout> {
        if !self.bar_shown() {
            return None;
        }
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let (size, scale) = (renderer.size(), window.scale_factor());
        let bars = self.bars_size(size, scale);
        let rows = self.opts.quickbar_rows;
        let bar = quickbar_layout(bars, scale, rows, self.shortcuts.len()).bar();
        shortcut_bar::Layout::new(bar, bars, scale, rows, self.shortcuts.len())
    }

    /// The shortcut bar's hit at the last cursor point, while the bar is shown.
    fn shortcut_point(&self) -> Option<shortcut_bar::Hit> {
        self.shortcut_layout()?.hit((self.cursor.x, self.cursor.y))
    }

    /// The minimap's layout where it can be shown: as the bar is (see `bar_shown`), and not in an offscreen run. It
    /// doesn't look at the chart, which the map view's zoom decides (see `minimap_layout`). None when it can't.
    fn minimap_base(&self) -> Option<minimap::Layout> {
        if self.opts.offscreen.is_some() || !self.bar_shown() {
            return None;
        }
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let layout = minimap::Layout::new(renderer.size(), window.scale_factor());
        // On the map's window the minimap moves into its hole: 12 left and 40 down.
        Some(if self.map_window_shown() { layout.moved(-12.0, 40.0) } else { layout })
    }

    /// The minimap's layout now: shown in the world, and on the map while the chart isn't (see `minimap_base`).
    fn minimap_layout(&self) -> Option<minimap::Layout> {
        if self.camera.shows_chart() { None } else { self.minimap_base() }
    }

    /// Whether the last cursor point is on the minimap. No window covers it: the windows lie over it.
    fn minimap_point(&self) -> bool {
        !self.window_covers() && self.minimap_layout().is_some_and(|layout| layout.hit((self.cursor.x, self.cursor.y)))
    }

    /// The box of the shortcut button `n`: its name, with the first key the user's keybinds have for its control (when
    /// the client has that control), and the description of its item.
    fn shortcut_target(&self, n: usize, game: &Game) -> Option<tooltip::Target> {
        let sc = self.shortcuts.get(n)?;
        let words = game.words()?;
        let key = sc
            .control
            .as_deref()
            .and_then(Control::from_name)
            .and_then(|c| self.keybinds.bindings(c).first())
            .map(|b| keybinds::describe_for(b, words));
        Some(tooltip::Target {
            subject: tooltip::Subject::Shortcut { name: sc.name.clone(), key, item: sc.item.clone() },
            anchor: self.shortcut_layout()?.button(n),
            shift: 0.0,
        })
    }

    /// The hand's keys: quickbar, clear or pipette, flip, and rotate (the hand's item when it holds
    /// one, else the hovered entity). Logs a line when the hand's item or its flip changes.
    fn hand_keys(&mut self, input: Input, mods: Mods) {
        let kb = &self.keybinds;
        // The spot a drop would go, under the cursor, when the cursor is in the window.
        // Over the quickbar there is no spot: a drop key there does nothing.
        let spot: Option<[f64; 2]> = match self.renderer.as_ref() {
            Some(r) if self.cursor_inside && !self.interface_point() => {
                let (w, h) = r.size();
                Some(self.camera.screen_to_world(self.cursor, DVec2::new(w as f64, h as f64)).into())
            }
            _ => None,
        };
        // The quickbar slot under the cursor, when it holds something: the pipette key over it is the Q rule there.
        let over_slot = self.bar_slot().filter(|(_, item, _)| item.is_some());
        let Some(game) = self.game.as_mut() else { return };
        let before = game.hand.clone();
        for n in 1..=10 {
            if kb.pressed(Control::QuickBar(n), input, mods) {
                game.quickbar_key(n);
            }
        }
        // The area tools: a tool key takes its tool (the hand's item goes back first), and the paste key brings the copy.
        for (control, tool) in [
            (Control::Copy, Tool::Copy),
            (Control::Cut, Tool::Cut),
            (Control::Deconstruct, Tool::Deconstruct),
            (Control::Blueprint, Tool::Blueprint),
            (Control::Upgrade, Tool::Upgrade),
        ] {
            if kb.pressed(control, input, mods) {
                Self::take_area_tool(game, tool);
            }
        }
        if kb.pressed(Control::Paste, input, mods) {
            Self::take_copy(game);
        }
        let (clear, pipette) =
            (kb.pressed(Control::ClearCursor, input, mods), kb.pressed(Control::Pipette, input, mods));
        // With an area tool held, the clear and pipette keys only put it away, unless its item is from a slot: that
        // goes on to clear the hand, and the frame puts the tool away.
        if (clear || pipette) && game.area.held.is_some() && game.area.slot <= 0 {
            if let Some(cmd) = game.area.put_away() {
                Self::send_area(game, cmd);
            }
        } else {
            match over_slot.as_ref() {
                Some((slot, item, count)) if pipette => {
                    let target = quickbar::Target { slot: *slot, item: item.as_ref(), count: *count };
                    let actions = quickbar::q_over(game.hand.item.as_ref(), target);
                    game.apply_bar(&actions);
                }
                _ if clear || pipette => game.clear_or_pipette(clear, pipette),
                _ => {}
            }
        }
        // With an item in the hand it flips (the hand's entity); with an empty hand the hovered entity. The copy in
        // the hand flips first.
        for (control, vertical) in [(Control::FlipHorizontal, false), (Control::FlipVertical, true)] {
            if kb.pressed(control, input, mods) {
                let refused =
                    |proto: u32| game.world.entity_protos.get(&proto).is_some_and(|p| area::flip_refused(&p.kind));
                if game.area.flip(vertical, refused) {
                    continue;
                }
                let hovered = game.hovered.map(|h| h.target);
                if let Some(command) = flip_command(game.flip_hand(vertical), hovered, vertical) {
                    game.send(command);
                }
            }
        }
        for (control, larger) in [(Control::LargerFloor, true), (Control::SmallerFloor, false)] {
            if kb.pressed(control, input, mods) {
                game.resize_floor(larger);
            }
        }
        for (control, reverse) in [(Control::Rotate, false), (Control::ReverseRotate, true)] {
            if !kb.pressed(control, input, mods) {
                continue;
            }
            // The copy in the hand turns first.
            if game.area.rotate(reverse) {
                continue;
            }
            // Mid-drag with belts in the hand, the drag and the hand turn towards the preview's tile
            // in the frame (`turn_with_hand`), where the character's position is known. Shift does
            // not change the turn, only whether its builds are ghosts. Otherwise the hand rotates, or
            // the hovered entity.
            if self.controls.belt_drag.is_some() && game.preview.is_some() && game.hand_holds_belt() {
                // Shift from this key event as well as the preview's ghost (see `turn_ghost`).
                let preview_ghost = game.preview.as_ref().is_some_and(|p| p.ghost);
                let ghost = turn_ghost(self.controls.build, mods.shift, preview_ghost);
                self.controls.turn_pending = Some(ghost);
            } else if !game.rotate_hand(reverse)
                && let Some(h) = game.hovered
            {
                game.send(Command::Rotate { target: h.target, reverse });
            }
        }
        // Drop: one item of the hand's stack on the spot under the cursor. A held drop key goes on (`redraw`).
        // The hand's last item running out is seen when the bridge's next slots arrive (`hand_ran_out`).
        if kb.pressed(Control::DropCursor, input, mods) {
            // A wheel notch is never let go, so it drops one and holds nothing.
            if !matches!(input, Input::WheelUp | Input::WheelDown) {
                self.controls.drop = Some(Instant::now());
            }
            if let Some(at) = spot {
                drop_one(game, at);
            }
        }
        if kb.pressed(Control::Undo, input, mods) {
            Self::undo_or_redo(game, &mut self.controls, true);
        }
        if kb.pressed(Control::Redo, input, mods) {
            Self::undo_or_redo(game, &mut self.controls, false);
        }
        if kb.pressed(Control::NextWeapon, input, mods) {
            game.next_weapon();
        }
        // The count of the stack a fast transfer left is no longer known once the hand's item changed.
        if before.item != game.hand.item {
            game.forget_hand_left();
        }
        if let Some(line) = hand_line(&before, &game.hand, &game.world.main_slots) {
            log::info!("{line}");
        }
        // An item the keys put in the hand (a quickbar key) puts the area tool away at once, but a planner from a slot
        // stays for the frame's slot rule.
        if game.hand.item.is_some()
            && game.planner_slot().is_none()
            && let Some(cmd) = game.area.put_away()
        {
            Self::send_area(game, cmd);
        }
    }

    /// Whether `--exit-after` has passed, `now` being after the first frame was presented.
    fn exit_due(&self, now: Instant) -> bool {
        match (self.opts.exit_after, self.stats.first_presented()) {
            (Some(limit), Some(t0)) => (now - t0).as_secs_f64() >= limit,
            _ => false,
        }
    }

    fn redraw(&mut self) -> Result<()> {
        // The script acts on the frame about to be drawn, so it goes before the frame's state is read.
        let viewport = self.renderer.as_ref().map(|r| {
            let (w, h) = r.size();
            DVec2::new(w as f64, h as f64)
        });
        if let Some(v) = viewport {
            self.apply_script(v, Instant::now());
        }
        // The equipment window goes when its vehicle's screen goes; a drag of puts goes on while the button is held.
        if let Some(unit) = self.equipment_unit
            && self.chest_session.open_unit() != Some(unit)
        {
            self.equipment_forget();
        }
        self.equipment_drag_step();
        // Over the bar nothing in the world is hovered, previewed or acted on (the held actions wait).
        let over_ui = self.interface_hit();
        let window_open = self.window_covers();
        // The held actions wait while the last cursor point is on the bar, also after the mouse has left the window.
        let held_over_ui = self.interface_point();
        let tip_target = self.tooltip_target();
        self.log_tip(tip_target.as_ref().map(|target| target.subject.clone()));
        // A slider drag sends the size under the pointer, before the window is drawn with it.
        self.slide_frame();
        self.window_follow();
        // The blueprint window's requests and answers come first: the signal picker hangs on it.
        self.blueprint_frame();
        // The picker is dropped when its window is gone, and its lists are kept, before the frame is drawn.
        self.picker_frame();
        let picker_slot = self.picker_slot();
        let picker_chosen = self.picker_chosen();
        let picker_taken = self.picker_taken();
        let picker_bar_hit = self.picker_bar_point();
        let picker_extra = self.picker_extra();
        // The dialogs' places and names, taken before the frame is drawn (the drawing borrows the interface).
        self.dialogs_frame();
        let request_view = self.request.as_ref().and_then(|open| {
            let geometry = self.request_geometry(open)?;
            let slot = self.request_slot(open.section, open.slot)?;
            // The items the other slots ask for in a quality the bar's state takes (every other one without a bar).
            let taken = request::red_items(
                &self.section_requests(open.section),
                open.slot,
                open.item.as_deref(),
                open.bar.as_ref(),
                self.qualities(),
            );
            Some((geometry, slot, taken))
        });
        // The list may have shrunk (a group deleted): its scroll is kept within its rows.
        let group_rows = self.force_groups().len() + 1;
        if let Some(open) = self.group.as_mut() {
            open.fit(group_rows);
        }
        let group_view = self.group.as_ref().map(|_| {
            let empty = self
                .game
                .as_ref()
                .and_then(|g| g.words())
                .map_or_else(String::new, |w| w.ui("gui-train", "empty-train-group").to_string());
            (self.force_groups(), empty)
        });
        // The aim's marks follow the hovered chest slot; read before the renderer and the game are borrowed.
        let chest_aim = self.chest_aim();
        // The planner window's open pick, which its drawing marks orange.
        let planner_picking = self.planner_pick();
        // The minimap's layout, and whether a window covers it: read here too. Its chart check is made once the camera
        // has moved, see below.
        let minimap_base = self.minimap_base();
        let minimap_covered = self.window_covers();
        // The map's window, and the bars laid out in what it leaves of the window (read before the renderer is borrowed).
        let map_shown = self.map_window_shown();
        let (Some(window), Some(renderer)) = (&self.window, self.renderer.as_mut()) else { return Ok(()) };
        // Wait for an image first, then gather the newest state: less latency than the other
        // way round (the wait is up to a frame).
        let Some(frame) = renderer.acquire()? else {
            self.stats.skipped();
            window.request_redraw();
            return Ok(());
        };
        self.script_undrawn = false;
        let now = Instant::now();
        let dt = stats::paced_dt((now - self.last_tick).as_secs_f64(), self.refresh).min(0.1);
        self.last_tick = now;

        let (w, h) = renderer.size();
        // The window the bars are laid out in (less the map's window's 12 pixels while it shows).
        let bars = bar_window((w, h), window.scale_factor(), map_shown);
        let viewport = DVec2::new(w as f64, h as f64);
        let spot: Option<[f64; 2]> =
            self.cursor_inside.then(|| self.camera.screen_to_world(self.cursor, viewport).into());
        let free = self.opts.spectate || self.controls.map || self.game.is_none();
        self.follow = !free;
        // Edge scrolling only fullscreen: in a window, the cursor crosses the edges on its way
        // elsewhere.
        self.camera.edge = DVec2::ZERO;
        if free && self.cursor_inside && !self.dragging && window.fullscreen().is_some() {
            let e = camera::EDGE_SCROLL_PX;
            let axis = |p: f64, size: f64| -> f64 {
                if p < e {
                    -1.0
                } else if p >= size - e {
                    1.0
                } else {
                    0.0
                }
            };
            self.camera.edge = DVec2::new(axis(self.cursor.x, viewport.x), axis(self.cursor.y, viewport.y));
        }
        self.camera.update(dt, viewport);
        // The history's present place follows the camera, at its target zoom, while the map is open.
        if self.controls.map {
            let place = map_window::Place { centre: self.camera.centre, zoom: self.camera.zoom_target() };
            if let Some(history) = self.map_history.as_mut() {
                history.moved(place);
            }
        }
        // The map's chart shows at the map's zoom and below it. Then the scene is drawn round the character, at the
        // map's zoom, so that far zooms don't stream the world; the chart covers it.
        let chart = self.camera.shows_chart();
        // The minimap, where it shows (not while the chart does), and whether the mouse is on it.
        let minimap = if chart { None } else { minimap_base };
        let minimap_hover = self.cursor_inside
            && !minimap_covered
            && minimap.is_some_and(|layout| layout.hit((self.cursor.x, self.cursor.y)));
        let half_extent = if chart {
            viewport * 0.5 / (PIXELS_PER_TILE_AT_ZOOM_1 * camera::MAP_ZOOM)
        } else {
            viewport * 0.5 / self.camera.pixels_per_tile()
        };
        let mut focus = self.camera.centre;
        let mut chart_panel: Option<ChartPanel> = None;
        let mut mini_panel: Option<ChartPanel> = None;
        let mut boxes: &[unleashed_render::BoxInstance] = &[];
        let mut sprites: &[unleashed_render::SpriteInstance] = &[];
        let mut lighting = Lighting::default();
        let mut shown = true;
        let mut applied = None;
        let mut ticks = 0.0;
        let mut dead = None;
        if let Some(game) = self.game.as_mut() {
            ticks = game.animation_ticks(now);
            if let Some(p) = game.update(renderer) {
                // A new session closes the map, and the world's zoom comes back with it.
                if self.controls.map {
                    log::info!("map: closed");
                }
                self.controls.map = false;
                self.camera.set_map(false);
                self.map_history = None;
                self.camera.keys = PanKeys::default();
                self.camera.jump_to(p);
            }
            chest_frame(game, &mut self.chest_session, Instant::now());
            applied = game.oldest_applied.take();
            dead = game.world.dead;
            // The quickbar: over the frame while the character plays and lives (not in --spectate, not dead).
            if self.ui.is_none() {
                self.ui = game.interface_install().map(|install| ui::Ui::new(install, self.language.clone()));
            }
            if !self.shortcuts_made
                && let Some(gui) = game.gui_db()
            {
                self.shortcuts = shortcut_list(gui, self.game_dir.as_deref());
                self.shortcuts_made = true;
            }
            // Whether the interface's quads changed; the area tool's border joins them below, once the camera is final.
            let mut ui_changed = false;
            if let Some(ui) = self.ui.as_mut() {
                ui.update(renderer);
                ui.flush();
                let view = quickbar::View {
                    window: bars,
                    scale: window.scale_factor(),
                    rows: self.opts.quickbar_rows,
                    side: shortcut_bar::width(self.shortcuts.len(), self.opts.quickbar_rows),
                    items: &game.world.quickbar,
                    pages: &game.world.quickbar_pages,
                    main: &game.world.main_slots,
                    hand: game.hand.item.as_ref(),
                    cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                };
                let show = !self.opts.spectate && dead.is_none() && game.playing;
                let mut changed = self.bar.update(ui, renderer, game.gui_db(), show, &view);
                let shortcut_layout = shortcut_bar::Layout::new(
                    quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len()).bar(),
                    bars,
                    window.scale_factor(),
                    self.opts.quickbar_rows,
                    self.shortcuts.len(),
                );
                let shortcut_view = shortcut_bar::View {
                    layout: shortcut_layout,
                    shortcuts: &self.shortcuts,
                    now: shortcut_bar::now(game),
                    cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                };
                changed |= self.shortcut_bar.update(ui, game.gui_db(), show, &shortcut_view);
                let queue_layout = craft_queue::Layout::new(
                    bars,
                    window.scale_factor(),
                    quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len()).bar()
                        [0],
                    game.world.craft_queue.len(),
                );
                changed |= self.craft_queue.update(
                    ui,
                    renderer,
                    game.gui_db(),
                    show,
                    queue_layout,
                    &game.world.craft_queue,
                    game.world.craft_progress,
                );
                let no_words = unleashed_assets::Words::default();
                let window_view = inventory::View {
                    window: renderer.size(),
                    scale: window.scale_factor(),
                    bar_height: bar_room(
                        renderer.size(),
                        quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                            .bar(),
                    ),
                    main: &game.world.main_slots,
                    trash: &game.world.trash_slots,
                    filters: &game.world.main_filters,
                    hand: &game.hand,
                    cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                    recipes: &game.world.recipes,
                    recipes_rev: game.world.recipes_rev,
                    craftable: &game.world.craftable,
                    words: game.words().unwrap_or(&no_words),
                    words_loaded: game.words().is_some(),
                };
                let inventory_shown = window_can_show(game, self.opts.spectate, self.opts.offscreen.is_some());
                changed |= self.inventory.update(ui, renderer, game.gui_db(), inventory_shown, &window_view);
                // The chest window: the open screen's chest, while the character's window is shut and can be seen.
                let shown = inventory_shown && !self.inventory.is_open();
                let name = shown_chest(game, &self.chest_session, shown)
                    .and_then(|s| game.world.entity_protos.get(&s.proto))
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let picture = match shown_chest(game, &self.chest_session, shown) {
                    Some(_) => game.entity_picture(&name),
                    None => None,
                };
                let screen = shown_chest(game, &self.chest_session, shown);
                let elapsed = self.chest_session.since().map_or(0.0, |at| at.elapsed().as_secs_f64());
                // An inserter's or a splitter's words are measured while its window is open, before its rows are laid.
                if screen.is_some_and(|s| settings_screen(game, s))
                    && let (Some(db), Some(words)) = (game.gui_db(), game.words())
                {
                    self.setting_widths = settings::Widths::measure(ui, db, words);
                }
                // The equipment window stands in for the vehicle's window while its grid is shown (see `equipment_grid`).
                let equipment_grid = self
                    .equipment_unit
                    .filter(|&unit| shown && self.chest_session.open_unit() == Some(unit))
                    .and_then(|unit| game.world.vehicle_grid.clone().filter(|g| g.unit == unit));
                let equipment_on = equipment_grid.is_some();
                if equipment_on && let (Some(db), Some(words)) = (game.gui_db(), game.words()) {
                    self.equipment_widths = equipment::Widths::measure(ui, db, words);
                }
                let chest_machine = screen.and_then(|s| machine_rows(game, s, elapsed, &self.setting_widths));
                let chest_parts = screen.map(Parts::of).unwrap_or_default();
                // A crafter waiting for its chooser shows neither its window nor its slots (the chooser takes the mouse).
                let chooser_kind = screen.and_then(|s| game.world.entity_protos.get(&s.proto)).map(|p| p.kind.as_str());
                let waiting = screen.is_some_and(|s| chooser::waiting(s, chooser_kind));
                let chooser_on = screen.is_some_and(|s| chooser::shown(s, chooser_kind));
                // While the picker is open, nothing of the chest window is under the mouse.
                let chest_mouse =
                    (picker_slot.is_none() && self.cursor_inside).then_some((self.cursor.x, self.cursor.y));
                let chest_view = screen.filter(|_| !waiting && !equipment_on).map(|s| chest::View {
                    window: renderer.size(),
                    scale: window.scale_factor(),
                    bar_height: bar_room(
                        renderer.size(),
                        quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                            .bar(),
                    ),
                    main: &game.world.main_slots,
                    filters: &game.world.main_filters,
                    hand: &game.hand,
                    cursor: chest_mouse,
                    chest: &game.world.screen_slots,
                    machine: chest_machine.as_ref(),
                    parts: &chest_parts,
                    status: s.status.as_deref(),
                    bar: s.bar,
                    name: &name,
                    size: game
                        .world
                        .entity_protos
                        .get(&s.proto)
                        .map_or([1.0, 1.0], |p| chest::selection_size(p.selection)),
                    picture: picture.as_deref(),
                    words: game.words().unwrap_or(&no_words),
                    qualities: &game.world.qualities,
                    aim: chest_aim,
                    picking: picker_slot.and(self.picker.as_ref()).map(|p| p.slot),
                    pressed: self.flush_press.as_ref().map(|p| p.part),
                    logistics: s.logistics.as_ref(),
                    logistics_editing: self.request.as_ref().map(|r| (r.section, r.slot)),
                    logistics_scroll: self.logistics_scroll,
                });
                // The list's scroll is forgotten when the screen closes, as the window does.
                if chest_view.is_none() {
                    self.logistics_scroll = 0.0;
                }
                changed |= self.chest.update(ui, renderer, game.gui_db(), chest_view.as_ref());
                let equipment_lines = equipment_grid.as_ref().map(|g| equipment_lines(game, g)).unwrap_or_default();
                let equipment_title = game.words().map_or_else(String::new, |w| {
                    w.ui("gui", "entity-equipment-grid").replace("__1__", w.entity(&name))
                });
                let equipment_view = match (equipment_grid.as_ref(), game.gui_db(), game.words()) {
                    (Some(grid), Some(db), Some(words)) => Some(equipment::View {
                        window: renderer.size(),
                        scale: window.scale_factor(),
                        bar_height: bar_room(
                            renderer.size(),
                            quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                                .bar(),
                        ),
                        main: &game.world.main_slots,
                        filters: &game.world.main_filters,
                        hand: &game.hand,
                        cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                        grid,
                        title: &equipment_title,
                        lines: &equipment_lines,
                        logistics_w: self.equipment_widths.logistics,
                        style: &db.equipment_style,
                        words,
                    }),
                    _ => None,
                };
                changed |= self.equipment_window.update(ui, renderer, game.gui_db(), equipment_view.as_ref());
                // The recipe chooser over a crafter with no recipe. Its pages follow the screen's list, and its panel
                // starts anew each time it appears (after a change-recipe button too).
                if let Some(s) = screen.filter(|_| chooser_on || waiting) {
                    self.chooser_pages.update(s);
                }
                if chooser_on && !self.chooser_was_shown {
                    self.chooser_panel = crafting::Panel::default();
                }
                self.chooser_was_shown = chooser_on;
                let chooser_view = chooser_on.then(|| chooser::View {
                    window: renderer.size(),
                    scale: window.scale_factor(),
                    bar_height: bar_room(
                        renderer.size(),
                        quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                            .bar(),
                    ),
                    pages: &self.chooser_pages,
                    panel: &self.chooser_panel,
                    cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                    title: game.words().map_or("", |w| w.ui("gui-assembling-machine", "select-recipe")),
                });
                changed |= self.chooser.update(ui, renderer, game.gui_db(), chooser_view.as_ref());
                // The picker over a filter or target slot, drawn after the chooser's quads.
                let picker_view = match (self.picker.as_ref(), picker_slot, game.gui_db()) {
                    (Some(open), Some(slot), Some(gui)) => Some(picker::View {
                        size: renderer.size(),
                        scale: window.scale_factor(),
                        bar_height: bar_room(
                            renderer.size(),
                            quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                                .bar(),
                        ),
                        slot,
                        source: open.source,
                        items: &self.picker_items[open.source.index()],
                        icons: picker::icons(open.source, gui),
                        panel: &open.panel,
                        chosen: picker_chosen.as_deref(),
                        taken: &picker_taken,
                        cursor: self.cursor_inside.then_some((self.cursor.x, self.cursor.y)),
                        title: game.words().map_or("", |w| w.ui("gui", picker::title_key(open.source))),
                        empty: game.words().map_or("", |w| w.ui("gui", "nothing-found")),
                        extra: picker_extra,
                        bar: open.bar.as_ref(),
                        qualities: &game.world.qualities,
                        bar_hit: picker_bar_hit,
                    }),
                    _ => None,
                };
                changed |= self.picker_window.update(ui, renderer, game.gui_db(), picker_view.as_ref());
                // The "Set request" dialog: its picker (with its own window), then its bottom part. The group dialog and
                // the conflict message are drawn after them. These are drawn again each frame while they show.
                let dialog_was =
                    !self.request_quads.is_empty() || !self.request_list.is_empty() || !self.dialog_quads.is_empty();
                self.request_quads.clear();
                self.request_list.clear();
                self.dialog_quads.clear();
                // The blueprint window is drawn again each frame while it is open, so it counts as changed like the dialogs.
                let blueprint_was = !self.blueprint_quads.is_empty();
                self.blueprint_quads.clear();
                let planner_was = !self.planner_quads.is_empty();
                self.planner_quads.clear();
                let book_was = !self.book_quads.is_empty();
                self.book_quads.clear();
                let string_was = !self.string_quads.is_empty();
                self.string_quads.clear();
                let cursor = self.cursor_inside.then_some((self.cursor.x, self.cursor.y));
                // The dialog's quality bar takes the mouse before the picker under it (its open list is over the grid).
                let request_bar_hit = match (self.request.as_ref(), request_view.as_ref(), cursor) {
                    (Some(open), Some((geometry, _, _)), Some(p)) => {
                        let items = &self.picker_items[picker::Source::Items.index()];
                        match open.hit(geometry, p, items, &game.world.qualities) {
                            Some(request::Hit::Bar(part)) => Some(part),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let request_picker = match (self.request.as_ref(), request_view.as_ref(), game.gui_db()) {
                    (Some(open), Some((_, slot, taken)), Some(gui)) => Some(picker::View {
                        size: renderer.size(),
                        scale: window.scale_factor(),
                        bar_height: bar_room(
                            renderer.size(),
                            quickbar_layout(bars, window.scale_factor(), self.opts.quickbar_rows, self.shortcuts.len())
                                .bar(),
                        ),
                        slot: *slot,
                        source: picker::Source::Items,
                        items: &self.picker_items[picker::Source::Items.index()],
                        icons: picker::icons(picker::Source::Items, gui),
                        panel: &open.panel,
                        chosen: open.item.as_deref(),
                        taken,
                        cursor,
                        title: game.words().map_or("", |w| w.ui("gui-logistic", "set-request")),
                        empty: game.words().map_or("", |w| w.ui("gui", "nothing-found")),
                        extra: request::extra(open.bar.is_some()),
                        bar: None,
                        qualities: &[],
                        bar_hit: request_bar_hit,
                    }),
                    _ => None,
                };
                changed |= self.request_window.update(ui, renderer, game.gui_db(), request_picker.as_ref());
                if let (Some(open), Some((geometry, _, _)), Some(gui)) =
                    (self.request.as_ref(), request_view.as_ref(), game.gui_db())
                {
                    let items = &self.picker_items[picker::Source::Items.index()];
                    let qualities = &game.world.qualities;
                    let hit = cursor.and_then(|p| open.hit(geometry, p, items, qualities));
                    request::draw_bottom(
                        ui,
                        renderer,
                        gui,
                        geometry,
                        open,
                        hit,
                        qualities,
                        &mut self.request_quads,
                        &mut self.request_list,
                    );
                }
                if let (Some(open), Some((groups, empty)), Some(gui)) =
                    (self.group.as_ref(), group_view.as_ref(), game.gui_db())
                {
                    let hit = cursor.and_then(|p| open.hit(p, groups.len() + 1));
                    let title = game.words().map_or("", |w| w.ui("gui-rename", "rename-group"));
                    group::draw(ui, renderer, gui, open, groups, empty, title, hit, &mut self.dialog_quads);
                }
                if let (Some(open), Some(gui), Some(words)) = (self.blueprint.as_mut(), game.gui_db(), game.words()) {
                    let size = renderer.size();
                    let scale = window.scale_factor();
                    let hit = cursor.and_then(|p| open.hit(p, size, scale));
                    open.measure(ui, gui, words);
                    let place = open.window(size, scale);
                    let confirm = blueprint_window::confirm_place(size, scale);
                    blueprint_window::draw(
                        ui,
                        renderer,
                        gui,
                        words,
                        open,
                        place,
                        confirm,
                        hit,
                        &mut self.blueprint_quads,
                    );
                }
                if let (Some(open), Some(gui), Some(words)) = (self.planner.as_mut(), game.gui_db(), game.words()) {
                    let size = renderer.size();
                    let scale = window.scale_factor();
                    let hit = cursor.and_then(|p| open.hit(p, size, scale));
                    open.measure(ui, gui, words);
                    let place = open.window(size, scale);
                    let edit = planner_window::edit_place(size, scale);
                    let stack = game.hand.stack;
                    planner_window::draw(
                        ui,
                        renderer,
                        gui,
                        words,
                        open,
                        &game.world.main_slots,
                        stack,
                        place,
                        edit,
                        hit,
                        planner_picking,
                        &mut self.planner_quads,
                    );
                }
                if let (Some(open), Some(gui), Some(words)) = (self.book.as_mut(), game.gui_db(), game.words()) {
                    let size = renderer.size();
                    let scale = window.scale_factor();
                    let hit = cursor.and_then(|p| open.hit(p, size, scale));
                    open.measure(ui, gui, words);
                    // The book's picture is its item's, which the slot holds while the window is open. A library's book
                    // has no slot of its own, so it has the book item's picture.
                    let library_item = game.planner_item(PlannerKind::Book);
                    let book = if open.in_library() {
                        library_item.as_ref().and_then(|item| gui.icons.get(item.name()))
                    } else {
                        book_window::slot_item(&game.world.main_slots, open.slot)
                            .and_then(|item| gui.icons.get(item.name()))
                    }
                    .map_or(&[][..], Vec::as_slice);
                    let keys = book_window::CycleKeys::of(&self.keybinds, words);
                    let books = |item: &str| game.planner_kind(&ItemId::normal(item)) == Some(PlannerKind::Book);
                    book_window::draw(
                        ui,
                        renderer,
                        gui,
                        words,
                        open,
                        book,
                        &game.world.main_slots,
                        game.hand.stack,
                        &keys,
                        &books,
                        size,
                        scale,
                        hit,
                        &mut self.book_quads,
                    );
                }
                // The string window lies over the windows it came from, and under the pickers and the notice.
                if let (Some(open), Some(gui), Some(words)) = (self.string.as_ref(), game.gui_db(), game.words()) {
                    let size = renderer.size();
                    let scale = window.scale_factor();
                    let hit = cursor.and_then(|p| open.hit(p, size, scale));
                    let place = open.window(size, scale);
                    string_window::draw(ui, renderer, gui, words, open, place, hit, &mut self.string_quads);
                }
                if let (Some(notice), Some(gui)) = (self.notice.as_ref(), game.gui_db()) {
                    ui::draw_notice(
                        ui,
                        renderer,
                        gui,
                        &mut self.dialog_quads,
                        notice,
                        Instant::now(),
                        window.scale_factor(),
                    );
                }
                changed |= blueprint_was || !self.blueprint_quads.is_empty();
                changed |= planner_was || !self.planner_quads.is_empty();
                changed |= book_was || !self.book_quads.is_empty();
                changed |= string_was || !self.string_quads.is_empty();
                changed |= dialog_was
                    || !self.request_quads.is_empty()
                    || !self.request_list.is_empty()
                    || !self.dialog_quads.is_empty();
                // The item in the hand hangs at the mouse while the mouse is over the interface. An area tool held
                // shows its item by the cursor, over the world too.
                // A planner from a slot hangs at the cursor over the world too, but a held blueprint's picture replaces it.
                let from_slot = game.planner_slot().is_some() && game.area.held != Some(area::Held::Blueprint);
                let held_item =
                    game.hand.item.as_ref().zip((over_ui || from_slot).then_some([self.cursor.x, self.cursor.y]));
                // Nothing hangs at the cursor while the blueprint window is open.
                let blueprint_open = self.blueprint.is_some();
                let shown = held_item
                    .filter(|_| !blueprint_open)
                    .map(|(item, at)| (item, inventory::hand_count(&game.hand, &game.world.main_slots), at));
                // A book in the hand shows the book's picture whichever page it holds.
                let tool_item = if game.area.book {
                    game.planner_item(unleashed_assets::building::PlannerKind::Book)
                } else {
                    match game.area.held {
                        Some(area::Held::Tool(tool)) => area::item_name(tool).map(|name| ItemId::new(name, "normal")),
                        _ => None,
                    }
                };
                let tool_shown = tool_item
                    .as_ref()
                    .filter(|_| !blueprint_open)
                    .map(|item| (item, 0, [self.cursor.x, self.cursor.y]));
                changed |=
                    self.hand_item.update(ui, renderer, game.gui_db(), shown.or(tool_shown), window.scale_factor());
                let tip_view = tooltip::View {
                    window: renderer.size(),
                    scale: window.scale_factor(),
                    target: tip_target,
                    recipes: &game.world.recipes,
                    recipes_rev: game.world.recipes_rev,
                    main: &game.world.main_slots,
                };
                changed |= self.tooltip.update(ui, renderer, game.gui_db().zip(game.words()), &tip_view);
                ui_changed = changed;
            }
            // Dying lets go of the controls, closes the map and empties the hand, once.
            let is_dead = game.world.dead.is_some();
            if is_dead && !self.was_dead && game.playing {
                log::info!("died");
                self.controls.release_all();
                if self.controls.map {
                    log::info!("map: closed");
                }
                self.controls.map = false;
                self.camera.set_map(false);
                self.map_history = None;
                self.inventory.set_open(false);
                // The chest window goes, and a press waiting for its screen is dropped: `close` is sent for either.
                let was_open = self.chest_session.open_unit().is_some();
                let waiting = self.chest_session.waiting();
                self.chest_session.close();
                self.chest_aiming = false;
                if was_open {
                    end_chest(game);
                } else if waiting {
                    game.send(Command::CloseScreen);
                }
                self.dragging = false;
                game.hand.clear();
                game.cancel_hand_wait();
                // The held controls are all let go, so the camera's keys are none: as `sync_pan` gives.
                self.camera.keys = PanKeys::default();
            }
            if !is_dead && self.was_dead && game.world.player.is_some() {
                log::info!("respawned");
            }
            self.was_dead = is_dead;
            // An area tool's hand ends where the character can't use it (dying, spectating, the map view), and an
            // item in the hand puts it away.
            // A planner from a slot is the slot rule's, not the hand's: it stays unless the character can't use it.
            let usable = !is_dead && !self.opts.spectate && !self.controls.map;
            if (!usable || (game.hand.item.is_some() && game.planner_slot().is_none()))
                && let Some(cmd) = game.area.put_away()
            {
                Self::send_area(game, cmd);
            }
            // The planner item from a slot: taken into the hand as its tool, or put away, once (see `slot_rule`).
            match slot_rule(usable, game.planner_slot(), game.area.slot_tool()) {
                SlotRule::Take(tool, slot) => {
                    for cmd in game.area.take_slot(tool, slot) {
                        Self::send_area(game, cmd);
                    }
                }
                SlotRule::PutAway => {
                    if let Some(cmd) = game.area.put_away() {
                        Self::send_area(game, cmd);
                    }
                }
                SlotRule::Nothing => {}
            }
            let pose = game.player_pose(ticks);
            if game.playing && game.connected() && !is_dead {
                let at = self.camera.screen_to_world(self.cursor, viewport);
                game.hovered = if self.cursor_inside && !over_ui && game.area.held.is_none() && !chart {
                    game.pick(at.into())
                } else {
                    None
                };
                // The held area tool follows the cursor, pasting again where the copy moves on. Over the interface
                // or outside the window nothing is pasted; a held paste goes on once the cursor is back in the world.
                if self.cursor_inside
                    && !over_ui
                    && let Some(cmd) = game.area.moved(at.into())
                {
                    Self::send_area(game, cmd);
                }
                let me = pose.map_or(at, |p| DVec2::from(p.pos));
                // The preview: the hand's item at the cursor, a ghost while builds are ghosts. Shift
                // is read each frame, so letting go of it mid-drag makes real builds again.
                let shift = ghost_builds(self.controls.build, self.modifiers.shift_key());
                // Using up the hand's last item empties the hand and stops building, as in the game
                // (not a ghost of it). Both are asked, so neither is skipped.
                // A waiting window click gives up when no slots came in time. While the window is open the hand's item
                // has its stack in the window (the first main slot with it), which its clicks need.
                game.expire_hand_pending(Instant::now());
                if window_open {
                    game.hand.fix_stack(&game.world.main_slots);
                }
                let ran_out = game.hand_ran_out();
                let given_away = game.take_hand_given_away();
                if ran_out || given_away {
                    self.controls.stop_building();
                    log::info!("hand: empty");
                }
                let hidden = self.controls.map || over_ui || game.area.held.is_some();
                game.preview = if hidden { None } else { game.work_out_preview(at.into(), pose.map(|p| p.pos), shift) };
                // The held copy's middle follows the cursor over the world only: not over the interface or in the map
                // view.
                let copying = matches!(game.area.held, Some(area::Held::Clip | area::Held::Blueprint));
                game.copy_at = (copying && self.cursor_inside && !over_ui && !self.controls.map).then(|| at.into());
                game.floor = if hidden { None } else { game.floor_preview(at.into(), pose.map(|p| p.pos), shift) };
                // The bar cuts a floor drag off; the bar's own frames don't end it as "no floor in the hand".
                self.controls.bar_cuts_floor(held_over_ui);
                if game.floor.is_none() && !held_over_ui {
                    // No floor in the hand: the next floor's drag starts afresh.
                    self.controls.floor_drag = None;
                    self.controls.floor_resume = false;
                }
                game.keep_fitted_dir();
                turn_with_hand(game, &mut self.controls, pose.map(|p| p.pos));
                // Building refills the hand from the inventory, so the count a fast transfer left is
                // no longer known.
                if self.controls.build.is_some() {
                    game.forget_hand_left();
                }
                // A floor in the hand lays with the build key; it builds no entity, so `build_with_hand` gets no press.
                // Over the bar these skip (building, repairing, throwing, transferring, dropping, pasting and
                // mining); their held state stays, so they go on when the mouse leaves the bar.
                if game.floor.is_some() && !held_over_ui {
                    lay_with_hand(game, &mut self.controls, pose.map(|p| p.pos), self.modifiers.shift_key());
                }
                if !held_over_ui {
                    build_with_hand(game, &mut self.controls, pose.map(|p| p.pos));
                    repair_with_hand(game, &mut self.controls, now);
                    throw_with_hand(game, &mut self.controls, pose.map(|p| p.pos), spot, now);
                    fast_with_hand(game, &mut self.controls);
                    // A held drop key drops again every `DROP_EVERY`, on the spot under the cursor in this frame.
                    if self.controls.drop_due(now)
                        && let Some(at) = spot
                    {
                        drop_one(game, at);
                    }
                    paste_with_hand(game, &mut self.controls);
                }
                // The game stands the character while it mines.
                let mining = self.controls.mine && game.world.player_state.mining.is_some();
                game.set_walk(ticks, if mining { None } else { self.controls.walk() });
                if !held_over_ui {
                    mine_with_hand(game, &mut self.controls);
                }
                let target = game.hovered.map(|h| h.target);
                // A car is mined only while the cursor is on it (see `Controls::due`): told by its prototype's type.
                let car =
                    target.is_some_and(|t| game.world.entity_protos.get(&t.proto).is_some_and(|p| p.kind == "car"));
                for c in self.controls.due(now, target, (at - me).into(), at.into(), held_over_ui, car) {
                    game.send(c);
                }
            } else {
                game.hovered = None;
                game.preview = None;
                game.copy_at = None;
                game.floor = None;
                self.controls.floor_drag = None;
                self.controls.drop = None;
                self.controls.stop_building();
                self.controls.floor_mine = None;
                self.controls.fast = None;
                self.controls.paste = None;
                self.controls.shoot = None;
                self.controls.use_hold.stop();
                self.controls.repair = RepairHold::default();
            }
            if self.follow
                && let Some(pose) = pose
            {
                self.camera.follow_now(DVec2::from(pose.pos), pose_velocity(&pose), dt);
            }
            // The area tool's drag corner follows the cursor's place in the world, over the interface too. The border
            // is worked out with the camera the scene is drawn with, so after the camera has followed.
            game.area.corner = self.camera.screen_to_world(self.cursor, viewport).into();
            // A drag's border over the world and under the windows, in its tool's colour.
            let border = match (game.area.drag_view(), game.area_borders()) {
                (Some(view), Some(borders)) => {
                    let [x1, y1, x2, y2] = view.rect;
                    let a = self.camera.world_to_screen(DVec2::new(x1, y1), viewport);
                    let b = self.camera.world_to_screen(DVec2::new(x2, y2), viewport);
                    Some(([a.x, a.y, b.x, b.y], area::border_colour(&borders, view.tool, view.kind)))
                }
                _ => None,
            };
            if let Some(ui) = self.ui.as_mut() {
                // The map's marks over the chart: the tags of the surface the chart is of, and the held chunks' stops.
                // The stops are drawn always; their names and the tags with their switches.
                let surface = game.charts.surface();
                let tags =
                    game.tags.as_ref().filter(|t| Some(t.surface) == surface).map_or(&[][..], |t| t.list.as_slice());
                let stops = game
                    .charts
                    .held()
                    .flat_map(|(_, entry)| entry.stops.iter().map(|(x, y, name)| (*x, *y, name.as_str())))
                    .collect();
                let marks_view = chart.then(|| map_marks::View {
                    centre: self.camera.centre,
                    zoom: self.camera.zoom(),
                    window: (w, h),
                    scale: window.scale_factor(),
                    tags,
                    stops,
                    show_tags: self.map_layers.contains(&map_window::Layer::Tags),
                    show_names: self.map_layers.contains(&map_window::Layer::Stops),
                });
                ui_changed |= self.marks.update(ui, renderer, game.gui_db(), marks_view.as_ref());
                // The map's window: its view as the cursor and the layers are now. Its quads come first of all.
                let layout = map_window::Layout::new((w, h), window.scale_factor(), self.camera.shows_chart());
                let pointer = self.cursor_inside.then_some((self.cursor.x, self.cursor.y));
                let map_view = map_shown.then(|| map_window::View {
                    layout,
                    hit: pointer.and_then(|p| layout.hit(p)),
                    on: map_window::Layer::ALL.into_iter().filter(|l| self.map_layers.contains(l)).collect(),
                    can_forward: self.map_history.as_ref().is_some_and(|h| h.can_forward()),
                });
                let map_title = game.words().map_or("", |words| words.ui("", "remote-view"));
                ui_changed |= self.map_window.update(ui, renderer, game.gui_db(), map_title, map_view);
                ui_changed |= self.area_border.update(ui, renderer, border, window.scale_factor());
                let white = ui.white(renderer);
                let shown = minimap.map(|layout| (layout, minimap_hover));
                ui_changed |= self.minimap.update(ui, game.gui_db(), shown, white);
                // The blueprint window's preview: its panel lies over the quads of the windows under it, so the
                // picker, tooltip and held item lie over the preview.
                let under = self.marks.quads().len()
                    + self.map_window.quads().len()
                    + self.area_border.quads().len()
                    + self.minimap.quads().len()
                    + self.inventory.quads().len()
                    + self.chest.quads().len()
                    + self.equipment_window.quads().len()
                    + self.chooser.quads().len()
                    + self.bar.quads().len()
                    + self.shortcut_bar.quads().len();
                let pointer = self.cursor_inside.then_some((self.cursor.x, self.cursor.y));
                let signals = self.picker.as_ref().is_some_and(|p| p.source == picker::Source::Signals);
                let (panel, sprites) = blueprint_panel(
                    game,
                    self.blueprint.as_ref(),
                    under + self.blueprint_quads.len(),
                    signals,
                    pointer,
                    (renderer.size(), window.scale_factor()),
                );
                renderer.set_panel(panel, sprites);
                if ui_changed {
                    let quads = [
                        // The marks are first, over the chart: the map's window's frame covers what sticks out of it.
                        self.marks.quads(),
                        self.map_window.quads(),
                        self.area_border.quads(),
                        // The minimap's frame lies under the windows, as the area border does.
                        self.minimap.quads(),
                        self.inventory.quads(),
                        self.chest.quads(),
                        self.equipment_window.quads(),
                        self.chooser.quads(),
                        // The game's blueprint window covers the quickbar, and so do the dialogs over it.
                        self.bar.quads(),
                        self.shortcut_bar.quads(),
                        self.blueprint_quads.as_slice(),
                        self.planner_quads.as_slice(),
                        self.book_quads.as_slice(),
                        self.string_quads.as_slice(),
                        self.picker_window.quads(),
                        self.request_window.quads(),
                        self.request_quads.as_slice(),
                        self.dialog_quads.as_slice(),
                        self.craft_queue.quads(),
                        self.picker_window.list_quads(),
                        self.request_list.as_slice(),
                        self.hand_item.quads(),
                        self.tooltip.quads(),
                    ]
                    .concat();
                    renderer.set_ui(&quads);
                }
            }
            let player = game.world.player.map(|(_, p)| DVec2::from(p));
            if chart {
                focus = player.unwrap_or(self.camera.centre);
            }
            game.follow_camera(focus, half_extent);
            lighting = game.scene(focus, half_extent, ticks).2;
            // After the scene, so what it asked for counts as pending.
            shown = game.revealed(now);
            // The chunks held are drawn over the scene, and the ones in view not held are asked for.
            // The map view asks while the chart shows, else the minimap asks while it is shown: never both (see
            // `Game::ask_charts`). The minimap is centred on the character, or the camera without one.
            let radius = game.gui_db().and_then(|db| db.chart_player_radius).unwrap_or(map_view::PLAYER_RADIUS);
            let minimap_centre = player.unwrap_or(self.camera.centre);
            let minimap_ppt = minimap::pixels_per_tile(self.minimap_notch, window.scale_factor());
            let ask = if chart {
                let ppt = self.camera.pixels_per_tile();
                Some((Asking::Map, map_view::area(self.camera.centre, ppt, [0, 0, w, h])))
            } else {
                minimap
                    .map(|layout| (Asking::Minimap, map_view::area(minimap_centre, minimap_ppt, layout.picture_px())))
            };
            if game.connected() {
                game.ask_charts(ask, now);
            }
            if chart {
                let rect = [0, 0, w, h];
                let ppt = self.camera.pixels_per_tile();
                let dots = player
                    .map(|at| map_view::player_dot(at, self.camera.centre, ppt, rect, radius))
                    .into_iter()
                    .collect();
                chart_panel = Some(ChartPanel {
                    rect,
                    quads: map_view::quads(&game.charts, self.camera.centre, ppt, rect, true),
                    dots,
                });
            } else if let Some(layout) = minimap {
                let rect = layout.picture_px();
                // The minimap's dot is at least 1.5 pixels at scale 1, so that a small zoom still shows it.
                let min = 1.5 * window.scale_factor();
                let dots = player
                    .map(|at| map_view::minimap_dot(at, minimap_centre, minimap_ppt, rect, radius, min))
                    .into_iter()
                    .collect();
                mini_panel = Some(ChartPanel {
                    rect,
                    quads: map_view::quads(&game.charts, minimap_centre, minimap_ppt, rect, false),
                    dots,
                });
            }
            (sprites, boxes) = game.last_scene();
            if chart {
                // The chart covers the world, so no boxes are drawn.
                boxes = &[];
            }
        }
        let mut view = self.camera.view(viewport);
        view.ticks = ticks;
        let zoom = self.camera.zoom();
        // The camera's step this frame, if measured (not on the first frame or after a zoom).
        let mut step = None;
        if let Some((raw, snapped, z)) = self.last_view
            && z == zoom
        {
            let ppt = view.pixels_per_tile;
            let measured = ((self.camera.centre - raw).length() * ppt, (view.centre - snapped).length() * ppt);
            self.stats.camera_step(measured.0, measured.1);
            step = Some(measured);
        }
        self.last_view = Some((self.camera.centre, view.centre, zoom));
        if chart {
            // The scene is drawn round the character, as the chart's half extent says.
            view = camera::snapped_view(focus, PIXELS_PER_TILE_AT_ZOOM_1 * camera::MAP_ZOOM, viewport);
            view.ticks = ticks;
        }
        renderer.set_lighting(lighting);
        // The minimap's panel lies after the quads before it: the area border's and its own frame's.
        let mini = mini_panel.map(|panel| {
            (
                self.marks.quads().len()
                    + self.map_window.quads().len()
                    + self.area_border.quads().len()
                    + self.minimap.quads().len(),
                panel,
            )
        });
        renderer.set_charts(chart_panel, mini);
        // The death screen: while the character is dead, the picture over the frame (not in --spectate).
        if shown && !self.opts.spectate {
            let cursor = (self.cursor.x, self.cursor.y);
            match self.death.frame((w, h), window.scale_factor(), cursor, dead) {
                Change::Set(overlay) => renderer.set_overlay(Some(&overlay)),
                Change::Clear => renderer.set_overlay(None),
                Change::Keep => {}
            }
        }
        // A `shot` step takes the frame drawn now: read back here, and written in the background (joined before
        // the client quits). Nothing is drawn of a frame that isn't shown, so the shot is blank too.
        // Several shots with no wait between them take this one frame, each written under its own name.
        let names = std::mem::take(&mut self.script_shot);
        if !names.is_empty() {
            let (cap_sprites, cap_boxes): (&[unleashed_render::SpriteInstance], &[unleashed_render::BoxInstance]) =
                if shown { (sprites, boxes) } else { (&[], &[]) };
            let pixels = renderer.capture(&view, cap_sprites, cap_boxes)?;
            let (w, h) = renderer.size();
            let image = image::RgbaImage::from_raw(w, h, pixels).context("the screenshot's size doesn't match")?;
            for name in names {
                let copy = image.clone();
                let path = self.script_dir.join(&name);
                self.script_writes.push(std::thread::spawn(move || {
                    if let Err(e) = copy.save(&path) {
                        log::error!("script: writing {}: {e}", path.display());
                    }
                }));
                log::info!("script: shot {name} at tick {ticks:.1}");
            }
        }
        if !shown {
            renderer.draw_blank(frame);
        } else {
            renderer.draw(frame, &view, sprites, boxes);
        }
        let submitted = Instant::now();
        let interval = self.stats.presented(submitted);
        if let Some(log) = self.frame_log.as_mut() {
            let t0 = self.stats.first_presented().unwrap_or(submitted);
            let (raw, snapped) = step.unwrap_or((0.0, 0.0));
            let skipped = self.stats.take_skipped_row();
            log.row((submitted - t0).as_secs_f64() * 1000.0, interval * 1000.0, raw, snapped, skipped);
        }
        if let Some(received) = applied {
            self.stats.net_applied(received, submitted);
        }
        if let Some(line) = self.stats.report(Instant::now()) {
            let net = match &self.game {
                None => "offline".to_string(),
                Some(g) if !g.connected() => "waiting for the bridge".to_string(),
                Some(g) => format!("tick {} | {} chunks", g.world.tick, g.world.chunks.len()),
            };
            log::info!("{line} | {:?} {}x{} zoom {:.3} | {net}", renderer.present_mode(), w, h, zoom);
            // Present mode and output can change at run time.
            self.refresh = vsync_interval(window, renderer);
        }
        window.request_redraw();
        Ok(())
    }
}

/// What the mouse is over on the interface's gate: a quickbar slot, or a slot of the crafting queue (by its place in the
/// queue, from 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateHit {
    Bar(quickbar::Hit),
    Queue(usize),
    /// A shortcut button, or the shortcut bar's frame.
    Shortcut(shortcut_bar::Hit),
    /// The minimap's frame, when no window covers it.
    Minimap,
    /// The map's window: its frame, title bar, buttons and switches (not the hole).
    Window(map_window::Hit),
}

/// What an input does in the equipment window, decided before anything changes (see `App::equipment_work`).
enum Work {
    Nothing,
    /// The window closes.
    Forget,
    /// A command to send, and its log line.
    Send(Command, String),
    /// A put of the hand's equipment: the command, its log line, the item, the piece's size, its place, and how many
    /// the hand shows after this put.
    Put {
        command: Command,
        log: String,
        item: ItemId,
        size: (u32, u32),
        at: (u32, u32),
        left: u32,
    },
    /// A take into the hand: the command, its log line, the item, and the main slot it lands in.
    TakeHand {
        command: Command,
        log: String,
        item: ItemId,
        slot: u32,
    },
    /// The hand takes this item from the inventory (Q over a piece).
    Hand(ItemId),
    /// A plain press on a character's main slot: the window's own click there (see `window_slot`).
    Slot {
        button: MouseButton,
        slot: u32,
    },
}

/// The info lines of a vehicle's `grid`, with the game's `description` words and the energy units' symbols.
fn equipment_lines(game: &Game, grid: &Grid) -> Vec<equipment::Line> {
    let (Some(gui), Some(words)) = (game.gui_db(), game.words()) else { return Vec::new() };
    let text = |key: &str| words.ui("description", key).to_string();
    let joule = words.ui("", "si-unit-symbol-joule");
    let watt = words.ui("", "si-unit-symbol-watt");
    equipment::info_lines(grid, equipment::has_movement(grid, &gui.equipment), &text, joule, watt)
}

/// Logs the place a button of the map's title bar went to.
fn log_place(what: &str, place: map_window::Place) {
    log::info!("map: {what} to {:.1},{:.1} at {:.4}", place.centre.x, place.centre.y, place.zoom);
}

/// The window size the bars are laid out in: the window's own, or while the map's window shows, its height less 12
/// interface pixels, since the map's hole stands 12 above the window's bottom and the bars stand on its lower edge.
fn bar_window(size: (u32, u32), scale: f64, map: bool) -> (u32, u32) {
    if map { (size.0, size.1.saturating_sub((12.0 * scale).round() as u32)) } else { size }
}

/// The height the bar `bar` takes from the bottom of a window of `size` pixels: its own, and the 12 interface pixels
/// under it while the map's window shows (see `bar_window`). The other windows stand above it.
fn bar_room(size: (u32, u32), bar: [f64; 4]) -> f64 {
    f64::from(size.1) - bar[1]
}

/// The quickbar's layout in a window of `window` pixels at `scale`, with `rows` rows, beside a shortcut bar of
/// `shortcuts` buttons (the bar moves left to make room for it, see [`quickbar::Layout::new`]).
fn quickbar_layout(window: (u32, u32), scale: f64, rows: u32, shortcuts: usize) -> quickbar::Layout {
    quickbar::Layout::new(window, scale, rows, shortcut_bar::width(shortcuts, rows))
}

/// The shortcut bar's buttons in the player's order: the interface's list arranged by the `player-data.json` in the
/// running game's folder, when it can be read. The file's text is read here and dropped: it also holds the account
/// token, so it is never logged or kept.
fn shortcut_list(gui: &unleashed_assets::gui::GuiDb, game_dir: Option<&Path>) -> Vec<Shortcut> {
    let text = match game_dir.map(|dir| std::fs::read_to_string(dir.join("player-data.json"))) {
        Some(Ok(text)) => Some(text),
        Some(Err(_)) => {
            log::warn!("shortcut bar: player-data.json couldn't be read");
            None
        }
        None => None,
    };
    let (list, own) = unleashed_assets::shortcuts::arranged(gui.shortcuts.clone(), text.as_deref().unwrap_or(""));
    let order = if own { "in the player's own order" } else { "in the default order" };
    log::info!("shortcut bar: {} buttons, {order}", list.len());
    list
}

/// Whether a press of `input` with `mods` starts a pick-up (the pick-up key is held while pressed). Alt + F is the
/// personal roboport's switch, which is not a pick-up.
fn pick_press(kb: &Keybinds, input: Input, mods: Mods) -> bool {
    !kb.pressed(Control::TogglePersonalRoboport, input, mods)
}

/// The interface's button for a mouse button: the left, right and middle ones, and any other as `Other`.
fn quickbar_button(button: MouseButton) -> quickbar::Button {
    match button {
        MouseButton::Left => quickbar::Button::Left,
        MouseButton::Right => quickbar::Button::Right,
        MouseButton::Middle => quickbar::Button::Middle,
        _ => quickbar::Button::Other,
    }
}

/// The open screen, when the chest window is shown: the screen of the unit the window opened for, with a chest, while
/// `shown` (the character's window is shut and can be seen).
fn shown_chest<'a>(game: &'a Game, session: &chest::Session, shown: bool) -> Option<&'a unleashed_protocol::GuiState> {
    let screen = game.world.screen.as_ref()?;
    let kind = game.world.entity_protos.get(&screen.proto).map(|p| p.kind.as_str());
    (shown && session.open_unit() == Some(screen.unit) && chest::has_window(screen, kind)).then_some(screen)
}

/// The machine window's rows for the open screen `screen`, with the bars at `elapsed` seconds after its last `gui`.
/// None for a chest, or an entity of a type with no machine window. The research (`rs`) and its packs are the lab's.
fn machine_rows(
    game: &Game,
    screen: &unleashed_protocol::GuiState,
    elapsed: f64,
    widths: &settings::Widths,
) -> Option<Machine> {
    let proto = game.world.entity_protos.get(&screen.proto)?;
    let kind = Kind::of(&proto.kind)?;
    let research = game.world.research.as_ref().map(|(name, progress)| (name.as_str(), *progress));
    let packs = research
        .and_then(|(name, _)| game.gui_db()?.technologies.get(name))
        .map_or_else(Vec::new, |tech| tech.packs.clone());
    let heat = game.gui_db().and_then(|db| db.heat.get(&proto.name)).copied();
    Some(Machine::new(screen, kind, elapsed, research, &packs, heat, widths))
}

/// Whether the screen is an inserter's or a splitter's, whose window has settings rows (see `settings`).
fn settings_screen(game: &Game, screen: &unleashed_protocol::GuiState) -> bool {
    let kind = game.world.entity_protos.get(&screen.proto).and_then(|p| Kind::of(&p.kind));
    matches!(kind, Some(Kind::Inserter | Kind::Splitter | Kind::Turret | Kind::Pump))
}

/// Closes the chest window in `game` from the client's side: sends `close` to the bridge, forgets the screen and logs
/// the closing.
fn end_chest(game: &mut Game) {
    game.send(Command::CloseScreen);
    let machine = game.world.screen.as_ref().is_some_and(|s| screen_is_machine(game, s.proto));
    log_closed(machine);
    game.world.screen = None;
    game.world.screen_slots.clear();
}

/// Whether the entity of prototype `proto` is a machine (by its type).
fn screen_is_machine(game: &Game, proto: u32) -> bool {
    game.world.entity_protos.get(&proto).is_some_and(|p| Kind::of(&p.kind).is_some())
}

/// Logs the chest window's closing, as a machine's or a chest's (`machine`, the kind of the screen that closed).
fn log_closed(machine: bool) {
    log::info!("window: {} closed", if machine { "machine" } else { "chest" });
}

/// Puts the hand's chest stack into the character's inventory as the chest closes from the client's side, as
/// `hand::chest_home` decides: a `move` to the first home slot, sent before the `close`, and the hand waits for it.
fn chest_stack_home(game: &mut Game, unit: u64) {
    let plan = hand::chest_home(
        game.hand_pending.as_ref(),
        &game.hand,
        &game.world.main_slots,
        &game.world.main_filters,
        unit,
        Instant::now(),
    );
    if let Some(command) = plan.send {
        // The screen's joined places become the bridge's roles and slots before it is cleared (see `Parts::wire`).
        let parts = game.world.screen.as_ref().map(Parts::of).unwrap_or_default();
        game.send(parts.wire(command));
    }
    game.hand = plan.hand;
    game.hand_pending = plan.pending;
}

/// Ends the chest window's screen as the bridge's `closed` does, or a screen that went away: a chest stack leaves the
/// hand, a waiting click is dropped, and the closing is logged. Nothing is sent to the bridge.
fn chest_gone(game: &mut Game, machine: bool) {
    if game.hand.stack.is_some_and(|s| s.role == Role::Chest) {
        game.hand.clear();
    }
    game.hand_pending = None;
    log_closed(machine);
    game.world.screen = None;
    game.world.screen_slots.clear();
}

/// Applies the frame's `gui` messages to the chest window's session, and its timeouts: a window opens or closes (the
/// bridge's closing, or a screen with no chest), a press that waited over a second is dropped (its `close` is sent),
/// and an open window whose screen has been silent for three seconds closes (the client sends `close`). The window's
/// screen answers a waiting click (see `hand::answered`); a screen that went away, or is another unit's, ends it.
fn chest_frame(game: &mut Game, session: &mut chest::Session, now: Instant) {
    for (at, gui) in game.take_screen_events() {
        let kind = game.world.entity_protos.get(&gui.proto).map(|p| p.kind.as_str());
        let event = session.gui(gui.unit, chest::has_window(&gui, kind), gui.closed, at);
        match event {
            chest::Event::Opened | chest::Event::Kept => {
                // Kept for the closing's log: the bridge's closing message doesn't name the entity's prototype.
                session.machine = kind.and_then(Kind::of).is_some();
                if event == chest::Event::Opened {
                    let name = game.world.entity_protos.get(&gui.proto).map_or("", |p| p.name.as_str());
                    let what = if session.machine { "machine" } else { "chest" };
                    log::info!("window: {what} {name} open");
                }
                let list = screen_slots(&gui);
                hand::answered(
                    &mut game.hand,
                    &mut game.hand_pending,
                    &slots_of(&game.world),
                    hand::Answer::Chest(&list),
                    at,
                );
            }
            chest::Event::Closed => chest_gone(game, session.machine),
            chest::Event::Ignored => {}
        }
    }
    if session.expire_press(now) {
        game.send(Command::CloseScreen);
    }
    if session.silent(now) {
        if let Some(unit) = session.open_unit() {
            chest_stack_home(game, unit);
        }
        session.forget_open();
        end_chest(game);
    }
    if let Some(unit) = session.open_unit()
        && game.world.screen.as_ref().map(|s| s.unit) != Some(unit)
    {
        session.forget_open();
        chest_gone(game, session.machine);
    }
}

impl App {
    /// Whether the character window can be seen: the character plays and lives, the interface's styles are read, and
    /// it is not --spectate or offscreen.
    fn window_shown(&self) -> bool {
        self.game.as_ref().is_some_and(|game| window_can_show(game, self.opts.spectate, self.opts.offscreen.is_some()))
    }

    /// The character window's layout now: the window's size, the bar's height, the slots the character has and the
    /// crafting panel's group tabs.
    fn window_layout(&self) -> Option<inventory::Layout> {
        let game = self.game.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), window.scale_factor()),
            window.scale_factor(),
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar();
        Some(inventory::Layout::new(
            renderer.size(),
            window.scale_factor(),
            game.world.main_slots.len() as u32,
            game.world.trash_slots.len() as u32,
            bar_room(renderer.size(), bar),
            self.inventory.crafting_pages().len(),
        ))
    }

    /// The open screen, when the chest window is shown (see [`shown_chest`]): the character's window is shut and can be
    /// seen.
    fn chest_screen(&self) -> Option<&unleashed_protocol::GuiState> {
        let shown = self.window_shown() && !self.inventory.is_open();
        shown_chest(self.game.as_ref()?, &self.chest_session, shown)
    }

    /// The chest window's geometry now, while it is shown (see [`App::chest_screen`]).
    fn chest_layout(&self) -> Option<chest::Geometry> {
        let game = self.game.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let screen = self.chest_screen()?;
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), window.scale_factor()),
            window.scale_factor(),
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar();
        let machine = machine_rows(game, screen, 0.0, &self.setting_widths);
        Some(chest::Geometry::with_logistics(
            renderer.size(),
            window.scale_factor(),
            game.world.main_slots.len() as u32,
            bar_room(renderer.size(), bar),
            machine.as_ref(),
            &Parts::of(screen),
            game.world.screen_slots.len() as u32,
            screen.bar.is_some(),
            screen.logistics.as_ref().map(|l| (l, self.logistics_scroll)),
        ))
    }

    /// The crafting panel's grid now, for the window's layout.
    fn crafting_grid(&self, layout: &inventory::Layout) -> crafting::Grid {
        inventory::crafting_grid(layout, self.inventory.crafting_pages(), self.inventory.crafting())
    }

    /// The window's hit at the last cursor point, while the window is open and shown; whether or not the cursor is
    /// still in the window (a held button keeps waiting, as the bar's does).
    fn window_point(&self) -> Option<inventory::Hit> {
        if !self.inventory.is_open() || !self.window_shown() {
            return None;
        }
        let layout = self.window_layout()?;
        let grid = self.crafting_grid(&layout);
        layout.hit((self.cursor.x, self.cursor.y), &grid, self.inventory.searching())
    }

    /// The window's hit under the cursor.
    fn window_hit(&self) -> Option<inventory::Hit> {
        if !self.cursor_inside {
            return None;
        }
        self.window_point()
    }

    /// Whether the interface has the last cursor point: held actions wait then. The bar has its own spot; the
    /// character window, while it is open, has the whole screen.
    fn interface_point(&self) -> bool {
        self.gate_point().is_some() || self.window_covers()
    }

    /// What the mouse is over, for its info box: nothing while an item is in the hand. With the character window
    /// open, its slots, recipes and group tabs; else the queue's entries and the bar's filled slots.
    fn tooltip_target(&self) -> Option<tooltip::Target> {
        // The string window has none, and the windows under it don't show theirs through it.
        if self.string.is_some() {
            return None;
        }
        // The blueprint window has its own tooltips, asked before the checks for the hand's item and the dialogs.
        if self.blueprint.is_some() {
            return if self.cursor_inside { self.blueprint_target((self.cursor.x, self.cursor.y)) } else { None };
        }
        // The planner window has its own tooltips, as the blueprint window has.
        if self.planner.is_some() {
            return if self.cursor_inside { self.planner_target((self.cursor.x, self.cursor.y)) } else { None };
        }
        // The book window has its own tooltips too.
        if self.book.is_some() {
            return if self.cursor_inside { self.book_target((self.cursor.x, self.cursor.y)) } else { None };
        }
        let game = self.game.as_ref()?;
        if game.hand.item.is_some() || !self.cursor_inside {
            return None;
        }
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let scale = window.scale_factor();
        let mouse = (self.cursor.x, self.cursor.y);
        // An open dialog has no boxes of the window behind it (the picker of the "Set request" dialog has none yet).
        if self.dialog_open() {
            return None;
        }
        // While the item picker is open, only its items and groups have boxes.
        if self.picker.is_some() {
            return self.picker_target(mouse);
        }
        // The recipe chooser's cells and tabs have the crafting panel's boxes (see `chooser_point`).
        if let Some((rect, _)) = self.chooser_geometry() {
            let hit = self.chooser_point()?;
            let pages = self.chooser_pages.pages();
            let grid = chooser::grid(rect, scale, pages, &self.chooser_panel, crafting::Shape::full(pages.len()));
            return match hit {
                chooser::Hit::Crafting(crafting::Hit::Recipe { row, col }) => {
                    let page = self.chooser_panel.page(pages)?;
                    let index = *pages[page].rows.get(row)?.get(col)?;
                    let recipe = self.chooser_pages.recipes().get(index)?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Recipe(recipe.name.clone()),
                        anchor: grid.cell(row, col),
                        shift: tooltip::SLOT_SHIFT * scale,
                    })
                }
                chooser::Hit::Crafting(crafting::Hit::Tab(n)) => Some(tooltip::Target {
                    subject: tooltip::Subject::Group(pages.get(n)?.group.clone()),
                    anchor: tooltip::group_anchor(mouse, scale),
                    shift: 0.0,
                }),
                _ => None,
            };
        }
        // The shortcut bar stands clear of the windows below, and its buttons work while one is open.
        if let Some(shortcut_bar::Hit::Button(n)) = self.shortcut_point() {
            return self.shortcut_target(n, game);
        }
        // The map's window: a button or a switch has its name (the search has its key). Its frame has no box, and
        // nothing behind the window does either.
        if let Some(hit) = self.map_window_point() {
            if hit == map_window::Hit::Frame {
                return None;
            }
            let anchor = self.map_window_layout()?.button(hit)?;
            let words = game.words()?;
            let key = match self.keybinds.bindings(Control::FocusSearch).first() {
                Some(b) if hit == map_window::Hit::Search => Some(keybinds::describe_for(b, words)),
                _ => None,
            };
            return Some(tooltip::Target { subject: tooltip::Subject::MapWindow { hit, key }, anchor, shift: 0.0 });
        }
        // The minimap's box: its name with the map key, and the line on Shift and the wheel.
        if self.minimap_point() {
            let words = game.words()?;
            let key = self.keybinds.bindings(Control::ToggleMap).first().map(|b| keybinds::describe_for(b, words));
            return Some(tooltip::Target {
                subject: tooltip::Subject::Minimap { key },
                anchor: self.minimap_layout()?.frame(),
                shift: 0.0,
            });
        }
        // The equipment window stands in for the vehicle's: its pieces have their items' boxes, and nothing else does.
        if let Some(grid) = self.equipment_grid() {
            let geometry = self.equipment_geometry(game, &grid)?;
            return match geometry.hit(mouse)? {
                equipment::Hit::Cell(i, j) => {
                    let piece = equipment::piece_at(&grid, i, j)?;
                    let item = game.gui_db()?.equipment.get(&piece.name)?.item.clone()?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Item(ItemId::new(&item, &piece.quality)),
                        anchor: geometry.cell(i, j),
                        shift: 0.0,
                    })
                }
                equipment::Hit::Slot(n) => {
                    let (name, _) = game.world.main_slots.get(n as usize - 1)?.as_ref()?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Item(name.clone()),
                        anchor: geometry.layout.slot(Role::Main, n),
                        shift: 0.0,
                    })
                }
                _ => None,
            };
        }
        // The chest window is over the character's (it is shown only with the character window shut).
        if let Some(layout) = self.chest_layout() {
            self.chest_screen()?;
            return match layout.hit(mouse)? {
                chest::Hit::Logistics(part) => {
                    let state = self.chest_screen()?.logistics.as_ref()?;
                    let panel = layout.logistics.as_ref()?;
                    // The trunk's items, which a request's satisfaction counts.
                    let parts = Parts::of(self.chest_screen()?);
                    let screen = &game.world.screen_slots;
                    let trunk: Vec<_> = (1..=screen.len() as u32)
                        .filter(|i| matches!(parts.place(*i), Some((Role::Trunk, _))))
                        .filter_map(|i| screen.get(i as usize - 1).cloned())
                        .collect();
                    let qualities = self.qualities();
                    let (subject, [x, y, w, h]) = logistics::tip(panel, part, state, &trunk, qualities, game.words()?)?;
                    Some(tooltip::Target { subject, anchor: layout.layout.third_at(x, y, w, h), shift: 0.0 })
                }
                chest::Hit::Equipment => Some(tooltip::Target {
                    subject: tooltip::Subject::Title(game.words()?.ui("gui", "open-equipment-grid").to_string()),
                    anchor: layout.equipment?,
                    shift: 0.0,
                }),
                chest::Hit::Slot { role: Role::Chest, slot } => {
                    let subject = match game.world.screen_slots.get(slot as usize - 1)? {
                        Some((name, _)) => tooltip::Subject::Item(name.clone()),
                        // An empty vehicle trash slot says what it is for.
                        None if layout.trash_joined.contains(&slot) => {
                            tooltip::Subject::Text(game.words()?.ui("gui", "logistic-trash-slots").to_string())
                        }
                        // An empty machine cell: what it is for, or nothing (a chest's cells, a fuel cell).
                        None => tooltip::cell_subject(&self.machine_cell(slot)?, game.words()?)?,
                    };
                    Some(tooltip::Target { subject, anchor: layout.slot(Role::Chest, slot)?, shift: 0.0 })
                }
                chest::Hit::Fluid(cell) => {
                    let fluid = layout.fluids.iter().find(|f| f.cell == cell)?;
                    let subject = tooltip::Subject::Title(game.words()?.fluid(&fluid.name).to_string());
                    Some(tooltip::Target { subject, anchor: fluid.rect, shift: 0.0 })
                }
                chest::Hit::Recipe => Some(tooltip::Target {
                    subject: tooltip::change_recipe_subject(game.words()?),
                    anchor: layout.recipe?,
                    shift: 0.0,
                }),
                chest::Hit::Slot { role, slot } => {
                    let (name, _) = game.world.main_slots.get(slot as usize - 1)?.as_ref()?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Item(name.clone()),
                        anchor: layout.slot(role, slot)?,
                        shift: 0.0,
                    })
                }
                chest::Hit::Limit => Some(tooltip::Target {
                    subject: tooltip::Subject::Text(game.words()?.ui("gui", "set-inventory-bar-title").to_string()),
                    anchor: layout.limit_button()?,
                    shift: 0.0,
                }),
                // A pump's slot shows its fluid's name, as a fluid cell does.
                chest::Hit::Setting(part @ settings::Part::Filter(1))
                    if game.hand.item.is_none()
                        && matches!(self.chest_settings()?, settings::Settings::Pump { .. }) =>
                {
                    let fluid = self.chest_settings()?.filter(1)?.to_string();
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Title(game.words()?.fluid(&fluid).to_string()),
                        anchor: layout.setting(part)?,
                        shift: 0.0,
                    })
                }
                // A filter slot with an item shows its item, while the hand is empty.
                chest::Hit::Setting(part @ settings::Part::Filter(n)) if game.hand.item.is_none() => {
                    let item = self.chest_settings()?.filter_item(n)?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Item(item),
                        anchor: layout.setting(part)?,
                        shift: 0.0,
                    })
                }
                // A target slot with a target shows its entity's name, while the hand is empty.
                chest::Hit::Setting(part @ settings::Part::Target(n)) if game.hand.item.is_none() => {
                    let name = self.chest_settings()?.target(n)?.to_string();
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Title(game.words()?.entity(&name).to_string()),
                        anchor: layout.setting(part)?,
                        shift: 0.0,
                    })
                }
                chest::Hit::Setting(part @ (settings::Part::Flush(_) | settings::Part::SystemFluid(_))) => {
                    let subject = self.flush_subject(game, part)?;
                    Some(tooltip::Target { subject, anchor: layout.setting(part)?, shift: 0.0 })
                }
                _ => None,
            };
        }
        if self.character_covers() {
            let layout = self.window_layout()?;
            return match self.window_point()? {
                inventory::Hit::Slot { role, slot } => {
                    let slots = match role {
                        Role::Main => &game.world.main_slots,
                        Role::Trash => &game.world.trash_slots,
                        // A chest's tooltip comes with its window.
                        Role::Chest
                        | Role::VehicleTrash
                        | Role::Input
                        | Role::Output
                        | Role::Fuel
                        | Role::Burnt
                        | Role::Modules
                        | Role::TurretAmmo
                        | Role::CarAmmo
                        | Role::Trunk => {
                            return None;
                        }
                    };
                    let (name, _) = slots.get(slot as usize - 1)?.as_ref()?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Item(name.clone()),
                        anchor: layout.slot(role, slot),
                        shift: 0.0,
                    })
                }
                inventory::Hit::Crafting(crafting::Hit::Recipe { row, col }) => {
                    let pages = self.inventory.crafting_pages();
                    let page = self.inventory.crafting().page(pages)?;
                    let index = *pages[page].rows.get(row)?.get(col)?;
                    let recipe = game.world.recipes.get(index)?;
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Recipe(recipe.name.clone()),
                        anchor: self.crafting_grid(&layout).cell(row, col),
                        shift: tooltip::SLOT_SHIFT * scale,
                    })
                }
                inventory::Hit::Crafting(crafting::Hit::Tab(n)) => {
                    let group = self.inventory.crafting_pages().get(n)?.group.clone();
                    Some(tooltip::Target {
                        subject: tooltip::Subject::Group(group),
                        anchor: tooltip::group_anchor(mouse, scale),
                        shift: 0.0,
                    })
                }
                _ => None,
            };
        }
        if let Some(n) = self.queue_point() {
            let entry = game.world.craft_queue.get(n)?;
            return Some(tooltip::Target {
                subject: tooltip::Subject::Recipe(entry.recipe.clone()),
                anchor: self.queue_layout()?.slot(n),
                shift: tooltip::SLOT_SHIFT * scale,
            });
        }
        let quickbar::Hit::Slot { row, col } = self.bar_point()? else { return None };
        let index = quickbar::slot_index(&game.world.quickbar_pages, row, col);
        let item = game.world.quickbar.get(index).and_then(Option::as_ref)?;
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), scale),
            scale,
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        );
        Some(tooltip::Target { subject: tooltip::Subject::Item(item.clone()), anchor: bar.slot(row, col), shift: 0.0 })
    }

    /// Whether the character window is open and can be seen: then it has the mouse everywhere.
    fn character_covers(&self) -> bool {
        self.inventory.is_open() && self.window_shown()
    }

    /// Whether a window of the interface is open and can be seen (the character's or the chest's): then it has the mouse
    /// everywhere.
    fn window_covers(&self) -> bool {
        self.character_covers()
            || self.chest_screen().is_some()
            || self.blueprint.is_some()
            || self.planner.is_some()
            || self.book.is_some()
            || self.string.is_some()
    }

    /// Closes the chest window from the client's side (its close button, E, Escape, or the screen's silence): sends
    /// `close` to the bridge when it is open, and drops a press that waits for it.
    fn close_chest(&mut self) {
        let unit = self.chest_session.open_unit();
        self.chest_aiming = false;
        self.logistics_scroll = 0.0;
        self.logistics_drag = None;
        self.request = None;
        self.group = None;
        self.chest_session.close();
        if let (Some(unit), Some(game)) = (unit, self.game.as_mut()) {
            chest_stack_home(game, unit);
            end_chest(game);
        }
    }

    /// The chest's aim as the window draws it: while aiming, the slots from the hovered chest slot to the last are over
    /// the limit (none when the cursor is over no chest slot).
    fn chest_aim(&self) -> chest::Aim {
        let from = match self.chest_point() {
            Some(chest::Hit::Slot { role: Role::Chest, slot }) if self.chest_aiming => Some(slot),
            _ => None,
        };
        chest::Aim { from, on: self.chest_aiming }
    }

    /// Drops a chest press still waiting for its screen, and sends `close` for it: the window it asked for is not
    /// opening now. Nothing when no press waits.
    fn drop_chest_press(&mut self) {
        if self.chest_session.waiting() {
            self.chest_session.close();
            if let Some(game) = self.game.as_ref() {
                game.send(Command::CloseScreen);
            }
        }
    }

    /// A left or right press on the limit button, or on a chest slot while aiming: what it does to the limit
    /// (`chest::press_bar`). A limit is sent as `set_bar` to the chest's unit.
    fn chest_bar(&mut self, target: chest::BarTarget, left: bool) {
        let Some(screen) = self.chest_screen() else { return };
        let (unit, limit) = (screen.unit, screen.bar);
        let slots = chest::chest_slots(screen).map_or(0, |list| list.len() as u32);
        match chest::press_bar(limit, slots, self.chest_aiming, target, left) {
            chest::BarPress::Nothing => {}
            chest::BarPress::Aim => self.chest_aiming = true,
            chest::BarPress::Stop => self.chest_aiming = false,
            chest::BarPress::Set(n) | chest::BarPress::Clear(n) => {
                self.chest_aiming = false;
                if let Some(game) = self.game.as_ref() {
                    game.send(Command::SetBar { unit, n });
                }
                log::info!("window: chest limit {n}");
            }
        }
    }

    /// The machine's cell of the chest window's joined place `slot` (1-based), while the open screen is a machine.
    fn machine_cell(&self, slot: u32) -> Option<machine::Cell> {
        let game = self.game.as_ref()?;
        let screen = self.chest_screen()?;
        let place = Parts::of(screen).place(slot)?;
        machine_rows(game, screen, 0.0, &self.setting_widths)?.cells.into_iter().find(|cell| cell.slot == Some(place))
    }

    /// The settings of the open window (an inserter's, splitter's, turret's or pump's), while it is shown.
    fn chest_settings(&self) -> Option<settings::Settings> {
        let game = self.game.as_ref()?;
        let screen = self.chest_screen()?;
        machine_rows(game, screen, 0.0, &self.setting_widths)?.settings
    }

    /// The open screen's unit, and the hand size its slider has at the pointer. None when the open window has no slider
    /// that is on (see `settings::Settings::size_at`).
    fn slider_size(&self) -> Option<(u64, u32)> {
        let unit = self.chest_screen()?.unit;
        let layout = self.chest_layout()?;
        let x = layout.panel_point((self.cursor.x, self.cursor.y))[0];
        let size = self.chest_settings()?.size_at(x)?;
        Some((unit, size))
    }

    /// Sends a settings command, and logs its line.
    fn send_setting(&self, command: Command) {
        if let Some(line) = settings::log_line(&command) {
            log::info!("{line}");
        }
        if let Some(game) = self.game.as_ref() {
            game.send(command);
        }
    }

    /// A setting's press (see `settings::press`): sends its command, starts a slide, or opens the picker. Alt, or Shift
    /// with Ctrl, makes no click. A tank's flush parts take any modifiers and whatever is in the hand.
    fn setting_click(&mut self, part: settings::Part, button: MouseButton) {
        let flush = matches!(part, settings::Part::Flush(_) | settings::Part::SystemFluid(_));
        let Some(with) = (if flush { Some(inventory::Modifiers::None) } else { self.window_modifiers() }) else {
            return;
        };
        let (Some(settings), Some(screen)) = (self.chest_settings(), self.chest_screen()) else { return };
        let unit = screen.unit;
        let button = quickbar_button(button);
        let held = self.game.as_ref().and_then(|game| game.hand.item.clone());
        match settings::press(&settings, unit, part, button, with, held.as_ref()) {
            settings::Action::Nothing => {}
            settings::Action::Pick(slot) => self.open_picker(settings.filter_source(), slot),
            settings::Action::PickOnRelease(slot) => self.target_press = Some((unit, slot)),
            settings::Action::FlushOnRelease(part) => {
                let fluid = match part {
                    settings::Part::SystemFluid(n) => settings::system_fluid(&settings, n).map(str::to_string),
                    _ => None,
                };
                self.flush_press = Some(FlushPress { unit, part, fluid });
            }
            settings::Action::Send(command) => self.send_setting(command),
            settings::Action::Slide => {
                if let Some((unit, size)) = self.slider_size() {
                    self.sliding = Some(size);
                    self.send_setting(settings::size_command(unit, size));
                }
            }
        }
    }

    /// While the left button is held on an inserter's slider, sends the size under the pointer whenever it changes. Ends
    /// when there is no slider that is on (the window is shut, or its override is off).
    fn slide_frame(&mut self) {
        if self.sliding.is_none() {
            return;
        }
        let (sliding, command) = settings::slide_step(self.sliding, self.slider_size());
        self.sliding = sliding;
        if let Some(command) = command {
            self.send_setting(command);
        }
    }

    /// A turret's target slot's left button is let go: over the same slot the picker opens for it, over another listed
    /// target the two swap, and anywhere else nothing. The press is forgotten either way.
    fn target_release(&mut self) {
        let Some((unit, from)) = self.target_press.take() else { return };
        let Some(chest::Hit::Setting(settings::Part::Target(to))) = self.chest_point() else { return };
        let Some(settings) = self.chest_settings() else { return };
        let settings::Settings::Turret { now, .. } = settings else { return };
        if to == from {
            self.open_picker(picker::Source::Targets, from);
        } else if let Some(command) = settings::swap_targets(&now, unit, from, to) {
            self.send_setting(command);
        }
    }

    /// A tank's flush part is let go: when the mouse is still on the part it was pressed on, and it is still enabled
    /// (a system row still shows the fluid it showed), its flush is sent. The press is forgotten either way.
    fn flush_release(&mut self) {
        let Some(press) = self.flush_press.take() else { return };
        let Some(chest::Hit::Setting(part)) = self.chest_point() else { return };
        if part != press.part {
            return;
        }
        let Some(settings) = self.chest_settings() else { return };
        // A system row sends only while it still shows the fluid that was pressed.
        if let settings::Part::SystemFluid(n) = part
            && settings::system_fluid(&settings, n) != press.fluid.as_deref()
        {
            return;
        }
        if let Some(command) = settings::flush_command(&settings, press.unit, part) {
            self.send_setting(command);
        }
    }

    /// The box of a storage tank's flush part, while it is enabled: button 1 flushes the fluid from the entity, 2 from
    /// the pipeline, 3 from the system, and a system row shows the fluid's name. The game's words, with the fluid and
    /// the entity's names for the parameters.
    fn flush_subject(&self, game: &Game, part: settings::Part) -> Option<tooltip::Subject> {
        let settings = self.chest_settings()?;
        let settings::Settings::Tank { now, .. } = &settings else { return None };
        settings::flush_command(&settings, 0, part)?;
        let words = game.words()?;
        let fluid = |name: &str| words.fluid(name).to_string();
        let text = match part {
            settings::Part::Flush(1) => {
                let proto = game.world.entity_protos.get(&self.chest_screen()?.proto)?;
                let entity = words.entity(&proto.name).to_string();
                words.ui("gui-fluidbox", "flush-this").replace("__1__", &fluid(&now.fluid)).replace("__2__", &entity)
            }
            settings::Part::Flush(2) => words.ui("gui-fluidbox", "flush-pipeline").replace("__1__", &fluid(&now.fluid)),
            settings::Part::Flush(_) => words.ui("gui-fluidbox", "flush-all-system").to_string(),
            settings::Part::SystemFluid(n) => {
                return Some(tooltip::Subject::Title(fluid(settings::system_fluid(&settings, n)?)));
            }
            _ => return None,
        };
        Some(tooltip::Subject::Text(text))
    }

    /// The chest window's hit at the cursor, while it is shown.
    fn chest_point(&self) -> Option<chest::Hit> {
        // The vehicle's window is neither hit nor hovered while the equipment window stands in for it.
        if !self.cursor_inside || self.equipment_grid().is_some() {
            return None;
        }
        self.chest_layout()?.hit((self.cursor.x, self.cursor.y))
    }

    /// The vehicle logistics panel's geometry (as the chest window has it) and the cursor's point in its coordinates.
    /// None when the window has no panel.
    fn logistics_at_cursor(&self) -> Option<(logistics::Geometry, (f64, f64))> {
        let layout = self.chest_layout()?;
        let panel = layout.logistics.clone()?;
        let [x, y] = layout.third_point((self.cursor.x, self.cursor.y));
        Some((panel, (x, y)))
    }

    /// Sends a command of the open vehicle's logistics, with its log line (see [`logistics::log_line`]).
    fn send_logistics(&self, command: Command, state: &unleashed_protocol::Logistics) {
        if let Some(line) = logistics::log_line(&command, state) {
            log::info!("{line}");
        }
        if let Some(game) = self.game.as_ref() {
            game.send(command);
        }
    }

    /// A press on the logistics panel. A left press on a request's slot starts a drag, which ends in
    /// [`App::logistics_release`]; any other press is `logistics::press`'s command, if it has one.
    fn logistics_press(&mut self, hit: logistics::Hit, left: bool) {
        let Some(unit) = self.chest_session.open_unit() else { return };
        let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) else { return };
        if logistics::starts_drag(hit, left, &state) {
            self.logistics_drag = Some(hit);
            return;
        }
        if let Some(command) = logistics::press(unit, hit, left, &state) {
            self.send_logistics(command, &state);
        }
    }

    /// The section's pencil under the cursor (its index and its rectangle in window pixels), if any.
    fn pencil_at_cursor(&mut self) -> Option<(u32, [f64; 4])> {
        let point = (self.cursor.x, self.cursor.y);
        self.pencil_rects().into_iter().find(|(_, rect)| inventory::inside(*rect, point))
    }

    /// The release of the left button ends a logistics drag. Released on the slot it was pressed on, it is a click, and
    /// opens the slot's "Set request" dialog; from a request's slot to another slot of its section, the two requests
    /// swap (the drop is held inside the section's own rows and columns).
    fn logistics_release(&mut self) {
        let Some(from) = self.logistics_drag.take() else { return };
        if let logistics::Hit::Request { section, slot } = from
            && self.logistics_at_cursor().is_some_and(|(panel, point)| panel.hit(point) == Some(from))
        {
            self.open_request(section, slot);
            return;
        }
        let Some(unit) = self.chest_session.open_unit() else { return };
        let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) else { return };
        let target = match (from, self.logistics_at_cursor()) {
            (logistics::Hit::Request { section, .. }, Some((panel, point))) => panel.drag_target(section, point),
            _ => None,
        };
        if let Some(command) = logistics::release(unit, from, target, &state) {
            self.send_logistics(command, &state);
        }
    }

    /// The wheel over a vehicle's logistics list scrolls it, 40 interface pixels a notch (`down` is positive). True when
    /// the list took the wheel.
    fn logistics_wheel(&mut self, down: bool) -> bool {
        let Some((panel, point)) = self.logistics_at_cursor() else { return false };
        if !panel.over_list(point) {
            return false;
        }
        let steps = if down { 1 } else { -1 };
        self.logistics_scroll = logistics::scrolled(panel.scroll, panel.content, panel.list, steps);
        true
    }

    /// The "Set request" dialog's window rectangle over logistic slot `section`/`slot` (window pixels), with its
    /// geometry at the window's scale and the picker's shape, while the slot is in the window.
    fn request_geometry(&self, open: &request::Open) -> Option<request::Geometry> {
        let slot = self.request_slot(open.section, open.slot)?;
        let window = self.window.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let scale = window.scale_factor();
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), scale),
            scale,
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar()[3];
        let shape = picker::shape(picker::Source::Items, self.picker_items[0].pages());
        Some(request::Geometry::new(slot, renderer.size(), scale, bar, shape, open.bar.is_some()))
    }

    /// The rectangle of slot `slot` of section `section` of the open vehicle's logistics panel, in window pixels.
    fn request_slot(&self, section: u32, slot: u32) -> Option<[f64; 4]> {
        let layout = self.chest_layout()?;
        let [x, y, w, h] = layout.logistics.as_ref()?.slot_rect(section, slot)?;
        Some(layout.layout.third_at(x, y, w, h))
    }

    /// The requests of section `section` of the open vehicle (none when it has no such section).
    fn section_requests(&self, section: u32) -> Vec<unleashed_protocol::Request> {
        self.chest_screen()
            .and_then(|s| s.logistics.as_ref())
            .and_then(|l| l.sections.iter().find(|s| s.index == section))
            .map_or_else(Vec::new, |s| s.requests.clone())
    }

    /// The group names of the force, with their numbers of sections (`gr`), or none when the bridge has not sent them.
    fn force_groups(&self) -> Vec<(String, u32)> {
        self.chest_screen().and_then(|s| s.logistics.as_ref()).and_then(|l| l.groups.clone()).unwrap_or_default()
    }

    /// Opens the "Set request" dialog for slot `slot` of section `section`, from a click on the slot. With an item in the
    /// hand and an empty slot, the item is chosen; an item the section already has gives the conflict instead.
    fn open_request(&mut self, section: u32, slot: u32) {
        let Some(unit) = self.chest_session.open_unit() else { return };
        let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) else { return };
        let current = logistics::request_in(&state.sections, section, slot).cloned();
        let hand = match current {
            Some(_) => None,
            None => self.game.as_ref().and_then(|g| g.hand.item.clone()),
        };
        let requests = self.section_requests(section);
        let shown = quality_bar::shown(self.qualities());
        let open = {
            let Some(gui) = self.game.as_ref().and_then(|g| g.gui_db()) else { return };
            let stack_of = |name: &str| gui.stack_sizes.get(name).copied().unwrap_or(1);
            request::Open::new(
                unit,
                section,
                slot,
                current.as_ref(),
                hand.as_ref(),
                shown,
                &self.picker_items[picker::Source::Items.index()],
                &stack_of,
            )
        };
        // A held item that another slot asks for (in a quality the bar takes) is the conflict, and nothing opens.
        if hand.is_some()
            && let Some(other) = open.conflict(&requests, self.qualities())
        {
            self.conflict(other);
            return;
        }
        self.request = Some(open);
    }

    /// The conflict message for another slot `slot` of the section: logged, and shown near the mouse.
    fn conflict(&mut self, slot: u32) {
        log::info!("window: request conflict with slot {slot}");
        let text = self.game.as_ref().and_then(|g| g.words()).map_or_else(String::new, |w| {
            w.ui("gui-logistic-section", "conflict-error").replace("__1__", &slot.to_string())
        });
        self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
    }

    /// A press with `button` while the "Set request" dialog is open: its press, and what it does (see [`request::Open::press`]).
    fn request_press(&mut self, button: MouseButton) {
        let Some(mut open) = self.request.take() else { return };
        let point = (self.cursor.x, self.cursor.y);
        let outcome = match self.request_geometry(&open) {
            Some(geometry) => self.with_request_context(open.section, |ctx| {
                open.press(&geometry, point, button == MouseButton::Left, Instant::now(), ctx)
            }),
            None => request::Outcome::Close,
        };
        self.request_outcome(open, outcome);
    }

    /// Runs `f` with the context of a "Set request" dialog of section `section`: the picker's lists, the section's
    /// requests (for the conflicts), the stack sizes of the items and the game's qualities.
    fn with_request_context<T>(&self, section: u32, f: impl FnOnce(&request::Context) -> T) -> T {
        let requests = self.section_requests(section);
        let gui = self.game.as_ref().and_then(|g| g.gui_db());
        let stack_of = |name: &str| gui.and_then(|g| g.stack_sizes.get(name).copied()).unwrap_or(1);
        let ctx = request::Context {
            items: &self.picker_items[picker::Source::Items.index()],
            requests: &requests,
            stack_of: &stack_of,
            qualities: self.qualities(),
        };
        f(&ctx)
    }

    /// Acts on what the "Set request" dialog's `outcome` says: it stays (`open` again) for nothing or a conflict, and
    /// closes for a confirmation (its command is sent) or a close.
    fn request_outcome(&mut self, open: request::Open, outcome: request::Outcome) {
        match outcome {
            request::Outcome::Nothing => self.request = Some(open),
            request::Outcome::Close => {}
            request::Outcome::Confirm(command) => {
                if let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) {
                    self.send_logistics(command, &state);
                }
            }
            request::Outcome::Conflict(slot) => {
                self.conflict(slot);
                self.request = Some(open);
            }
        }
    }

    /// A drag of the "Set request" dialog's handle follows the mouse (no change while no handle is dragged).
    fn request_drag(&mut self) {
        let Some(mut open) = self.request.take() else { return };
        if let Some(geometry) = self.request_geometry(&open) {
            let x = geometry.to_interface_x(self.cursor.x);
            open.drag_to(x);
        }
        self.request = Some(open);
    }

    /// The "Change logistic group" dialog's window: the pencil's rectangle (window pixels) of section `index`, where the
    /// pencil of every manual, shown section is measured with its name. The name's width is the drawing's.
    fn pencil_rects(&mut self) -> Vec<(u32, [f64; 4])> {
        let Some(layout) = self.chest_layout() else { return Vec::new() };
        let Some(panel) = layout.logistics.clone() else { return Vec::new() };
        let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) else { return Vec::new() };
        let empty = self
            .game
            .as_ref()
            .and_then(|g| g.words())
            .map_or_else(String::new, |w| w.ui("gui-train", "empty-train-group").to_string());
        let scale = layout.layout.scale();
        let (Some(ui), Some(gui)) = (self.ui.as_mut(), self.game.as_ref().and_then(|g| g.gui_db())) else {
            return Vec::new();
        };
        let Some(bold) = gui.fonts.get("default-bold").or_else(|| gui.fonts.get("default-semibold")) else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        for section in &state.sections {
            let name = logistics::header_text(section, &section.group, &empty);
            let width = f64::from(ui.text_width(bold, bold.size * scale as f32, &name)) / scale;
            if let Some([x, y, w, h]) = panel.group_pencil(section.index, width) {
                rects.push((section.index, layout.layout.third_at(x, y, w, h)));
            }
        }
        rects
    }

    /// Opens the "Change logistic group" dialog for section `index`, from its pencil at `rect` (window pixels).
    fn open_group(&mut self, index: u32, rect: [f64; 4]) {
        let Some(unit) = self.chest_session.open_unit() else { return };
        let Some(section) = self
            .chest_screen()
            .and_then(|s| s.logistics.as_ref())
            .and_then(|l| l.sections.iter().find(|s| s.index == index).cloned())
        else {
            return;
        };
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else { return };
        let at = (rect[0], rect[1] + rect[3]);
        self.group = Some(group::Open::new(
            unit,
            index,
            &section.group,
            section.multiplier,
            at,
            renderer.size(),
            window.scale_factor(),
        ));
    }

    /// A press with `button` while the group dialog is open: a row, a field, a bin or the green button, or the dialog
    /// closes (see [`group::Open::press`]).
    fn group_press(&mut self, button: MouseButton) {
        let Some(mut open) = self.group.take() else { return };
        let point = (self.cursor.x, self.cursor.y);
        let groups = self.force_groups();
        open.fit(groups.len() + 1);
        let outcome = if button == MouseButton::Left {
            open.press(point, &groups)
        } else if open.hit(point, groups.len() + 1).is_none() {
            // Any button outside the dialog leaves it; inside, only the left button does anything.
            group::Outcome::Close
        } else {
            group::Outcome::Nothing
        };
        self.group_outcome(open, outcome);
    }

    /// Acts on the group dialog's `outcome`: a confirmation sends its command and closes; a deletion sends its command and
    /// stays; a close leaves; anything else keeps the dialog.
    fn group_outcome(&mut self, open: group::Open, outcome: group::Outcome) {
        match outcome {
            group::Outcome::Nothing => self.group = Some(open),
            group::Outcome::Close => {}
            group::Outcome::Confirm(command) => {
                if let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) {
                    self.send_logistics(command, &state);
                }
            }
            group::Outcome::Delete(command) => {
                if let Some(state) = self.chest_screen().and_then(|s| s.logistics.clone()) {
                    self.send_logistics(command, &state);
                }
                self.group = Some(open);
            }
        }
    }

    /// Asks for the blueprint in `slot` and its window's contents (`bp_open`). The answers come in `blueprint_frame`.
    fn blueprint_request(&mut self, slot: i32) {
        self.blueprint_request_at(slot, Vec::new());
    }

    /// Asks for the blueprint at `path` of the book in `slot` (`path` empty: the stack itself), as `blueprint_request`.
    fn blueprint_request_at(&mut self, slot: i32, path: Vec<u32>) {
        let q = self.blueprint_next;
        self.blueprint_next += 1;
        self.blueprint_ask = Some(BlueprintAsk { q, slot, path: path.clone() });
        if let Some(game) = self.game.as_ref() {
            game.send(Command::BlueprintOpen { q, slot, path });
        }
    }

    /// Sends a command to the bridge, when there is a game.
    fn blueprint_send(&self, command: Command) {
        if let Some(game) = self.game.as_ref() {
            // Logged once here, as the area's commands are in `send_area`; a command goes through this only.
            if let Some(line) = command_line(&command) {
                log::info!("{line}");
            }
            game.send(command);
        }
    }

    /// Shows a notice of the `[gui]` section's `key` at the cursor.
    fn blueprint_notice(&mut self, key: &str) {
        let text =
            self.game.as_ref().and_then(|g| g.words()).map_or_else(String::new, |w| w.ui("gui", key).to_string());
        self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
    }

    /// A notice at the cursor for a grid that can't be saved: the word `key` at the top of the locale, with `number` for
    /// its `__1__`.
    fn blueprint_refused(&mut self, key: &str, number: i32) {
        let text = self
            .game
            .as_ref()
            .and_then(|g| g.words())
            .map_or_else(String::new, |w| w.ui("", key).to_string().replace("__1__", &number.to_string()));
        self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
    }

    /// The hand's item goes home, as the tool keys do it, before the blueprint tool takes a slot or the library stack.
    fn hand_home(&mut self) {
        if let Some(game) = self.game.as_mut() {
            game.hand.clear();
            game.cancel_hand_wait();
        }
    }

    /// The blueprint window's share of a frame: the hand's requests go out, the answers are taken, and the window opens
    /// once its request has both its info and its contents. It goes without a command when the character died or a new
    /// session began.
    fn blueprint_frame(&mut self) {
        let gone = self.game.as_mut().is_some_and(|g| {
            let gone = std::mem::take(&mut g.blueprint_gone) || g.world.dead.is_some();
            if gone {
                g.blueprint_info = None;
                g.blueprint_oks.clear();
                g.area.window_clip = None;
                g.area.ask = None;
            }
            gone
        });
        if gone {
            self.blueprint_ask = None;
            self.string_ask = None;
            self.import_ask = None;
            self.book_new_q = None;
            self.end_string();
            self.end_blueprint();
            self.end_planner();
            self.end_book();
            return;
        }
        // A blueprint window of a page closes by itself when its slot no longer holds a book (no page is asked for then).
        if self.blueprint.as_ref().is_some_and(|open| !open.path.is_empty() && !self.slot_is_book(open.slot)) {
            self.blueprint = None;
            self.book_back = None;
            log::info!("blueprint window: closed");
            self.back_to_character();
        }
        let asked = self.game.as_mut().and_then(|g| g.area.ask.take());
        if let Some(slot) = asked {
            self.blueprint_request(slot);
        }
        let oks = self.game.as_mut().map(|g| std::mem::take(&mut g.blueprint_oks)).unwrap_or_default();
        for ok in oks {
            self.blueprint_answer(ok);
        }
        self.blueprint_open_when_ready();
        self.planner_frame();
        self.book_frame();
        self.string_frame();
        // The name and the green button's word are measured as soon as the window and its fonts are there, so that a
        // click before the first drawn frame counts (see `Open::measure`).
        let game = self.game.as_ref();
        if let (Some(open), Some(ui), Some(gui), Some(words)) =
            (self.blueprint.as_mut(), self.ui.as_mut(), game.and_then(|g| g.gui_db()), game.and_then(|g| g.words()))
        {
            open.measure(ui, gui, words);
        }
    }

    /// One answer to a save, copy, deletion or new contents. A new blueprint that a drag filled opens its window; else
    /// the open window takes it, and with no window a refused copy of the hand's library stack is given up.
    fn blueprint_answer(&mut self, ok: BlueprintOk) {
        // The new book's answer comes first (see `book_new`): a refused one leaves the library stack as it was, and its
        // clip for the hand may come before or after this.
        if self.book_new_q == Some(ok.q) {
            self.book_new_q = None;
            if ok.refused
                && let Some(game) = self.game.as_mut()
            {
                game.area.library_kept();
            }
            return;
        }
        // The import's answer is its own, whichever window is open (see `import_answer`).
        if string_window::take_import_answer(&mut self.import_ask, ok.q) {
            self.import_answer(ok);
            return;
        }
        let filled = self.game.as_ref().is_some_and(|g| ok.new && ok.slot > 0 && g.area.into == Some(ok.slot));
        if filled {
            if let Some(game) = self.game.as_mut()
                && let Some(command) = game.area.filled()
            {
                game.send(command);
            }
            self.blueprint_request(ok.slot);
            return;
        }
        // A copy of a library record refused for the kept blueprint of the library stack: that blueprint is still there,
        // and its clip (for the hand) may come before or after this. Nothing is forgotten then.
        if ok.refused && book_window::is_shelf(ok.slot) {
            if let Some(game) = self.game.as_mut() {
                game.area.library_kept();
            }
            self.book_put_sent();
            return;
        }
        if let Some(mut open) = self.blueprint.take() {
            let outcome = open.ok(&ok);
            self.blueprint_outcome(open, outcome, true);
            return;
        }
        // A refused copy of a planner holds its tool at slot -1 as well (see `planner_outcome`).
        if ok.refused {
            self.forget_empty_library();
        }
    }

    /// Empties the hand when it waits for a library stack that isn't coming (a refused copy, a bad string): it is one of
    /// the tools at slot -1 that has no contents yet. Anything else taken into the hand since stays.
    fn forget_empty_library(&mut self) {
        if let Some(game) = self.game.as_mut()
            && matches!(game.area.held, Some(Held::Tool(Tool::Blueprint | Tool::Deconstruct | Tool::Upgrade)))
            && game.area.slot == -1
            && game.area.print.is_none()
        {
            game.area.forget();
        }
    }

    /// Opens the blueprint window once its request's info and contents have both come. An info that isn't the request's
    /// is dropped, and so is one that is missing or empty (its request too); a contents of another slot is dropped.
    fn blueprint_open_when_ready(&mut self) {
        let Some(ask) = self.blueprint_ask.clone() else { return };
        let Some(game) = self.game.as_mut() else { return };
        enum Next {
            Wait,
            Other,
            Missing,
            Empty,
            Open,
        }
        let next = match game.blueprint_info.as_deref() {
            None => Next::Wait,
            Some(info) if info.q != ask.q => Next::Other,
            Some(info) if info.missing => Next::Missing,
            Some(info) if info.entity_items.is_empty() && info.tile_items.is_empty() => Next::Empty,
            Some(_) => {
                if game.area.window_clip.as_ref().is_some_and(|c| c.slot != Some(ask.slot)) {
                    game.area.window_clip = None;
                }
                if game.area.window_clip.is_some() { Next::Open } else { Next::Wait }
            }
        };
        match next {
            Next::Wait => {}
            Next::Other => game.blueprint_info = None,
            Next::Missing | Next::Empty => {
                game.blueprint_info = None;
                if matches!(next, Next::Missing) && ask.slot == -1 {
                    game.area.forget();
                }
                if matches!(next, Next::Empty) {
                    log::debug!("blueprint window: slot {} holds nothing, so no window", ask.slot);
                }
                self.blueprint_ask = None;
                self.page_missing();
            }
            Next::Open => {
                let (Some(info), Some(clip)) = (game.blueprint_info.take(), game.area.window_clip.take()) else {
                    return;
                };
                let items = self.picker_items[picker::Source::Items.index()].list();
                let mut open = blueprint_window::Open::new(*info, clip, items, &game.world.qualities);
                open.things = blueprint_things(&game.world, &open.clip);
                open.rails = clip_has_rails(&game.world, &open.clip);
                open.path = ask.path.clone();
                self.blueprint_ask = None;
                self.blueprint_show(open);
            }
        }
    }

    /// Shows the blueprint window: the character's window and a chest's close first (the character's comes back when the
    /// window goes, and not after a chest's), the other dialogs go, and the window's components are logged.
    fn blueprint_show(&mut self, open: blueprint_window::Open) {
        let parts: Vec<String> = open
            .components
            .iter()
            .map(|c| {
                let quality = if c.quality == "normal" { String::new() } else { format!(" ({})", c.quality) };
                format!("{} x{}{quality}", c.item, c.total)
            })
            .collect();
        let items = if parts.is_empty() { String::new() } else { format!(", {}", parts.join(", ")) };
        log::info!("blueprint window: slot {} {:?}{items}", open.slot, open.info.name);
        // A window that replaces the planner's (or another blueprint's) keeps whether the character's window comes back. A
        // page that comes from a book keeps it too: the book's window has it.
        if self.blueprint.is_none() && self.planner.is_none() && self.book.is_none() && self.book_back.is_none() {
            self.blueprint_back = self.inventory.is_open();
            if self.chest_session.open_unit().is_some() || self.chest_screen().is_some() {
                self.blueprint_back = false;
                self.close_chest();
            }
            self.close_window();
        }
        self.request = None;
        self.group = None;
        self.picker = None;
        self.planner = None;
        self.book = None;
        self.blueprint = Some(open);
    }

    /// Drops the blueprint window without a command (the character died, or a new session began).
    fn end_blueprint(&mut self) {
        if self.blueprint.take().is_some() {
            log::info!("blueprint window: closed");
        }
        if self.picker.as_ref().is_some_and(|p| p.source == picker::Source::Signals) {
            self.picker = None;
        }
    }

    /// Whether the main slot `slot` holds a blueprint book (see `book_window::slot_holds_book`). A library's shelf is
    /// always there: it is no slot of the character's.
    fn slot_is_book(&self, slot: i32) -> bool {
        book_window::is_shelf(slot)
            || self.game.as_ref().is_some_and(|g| {
                book_window::slot_holds_book(&g.world.main_slots, slot, |item| {
                    g.planner_kind(item) == Some(PlannerKind::Book)
                })
            })
    }

    /// Asks the bridge to look at the blueprint in `slot` again, so that it comes into the hand, when the hand holds the
    /// blueprint tool with that slot (after the window saved it).
    fn blueprint_look(&self, slot: i32) {
        if slot <= 0 {
            return;
        }
        let held =
            self.game.as_ref().is_some_and(|g| g.area.held == Some(Held::Tool(Tool::Blueprint)) && g.area.slot == slot);
        if held {
            self.blueprint_send(Command::BlueprintLook { slot });
        }
    }

    /// Opens the signal picker for icon `index` of the open window, with the icon's signal chosen.
    fn blueprint_picker(&mut self, open: &blueprint_window::Open, index: u32) {
        let chosen = open
            .state
            .icons
            .iter()
            .find(|i| i.index == index)
            .map(|i| unleashed_assets::gui::signal_key(&i.kind, &i.name));
        let items = &self.picker_items[picker::Source::Signals.index()];
        self.picker = Some(picker::Open::new(picker::Source::Signals, 0, index, chosen.as_deref(), items));
    }

    /// Sets icon `index` to the signal `key` (`KIND/NAME`). A quality other than normal can't be chosen yet: there is no
    /// quality bar for signals.
    // TODO: a quality bar for the signal picker, when the blueprint icons can be of another quality.
    fn blueprint_set_signal(&mut self, index: u32, key: &str) {
        let Some((kind, name)) = unleashed_assets::gui::signal_parts(key) else { return };
        let icon = BlueprintIcon { index, kind: kind.into(), name: name.into(), quality: "normal".into() };
        if let Some(open) = self.blueprint.as_mut() {
            open.set_icon(index, Some(icon));
        }
    }

    /// What the window does with its outcome (see `blueprint_window::Outcome`). `back` is false only for the window's own
    /// close button: after the others the character's window comes back when it was open before.
    fn blueprint_outcome(&mut self, open: blueprint_window::Open, outcome: BlueprintOutcome, back: bool) {
        match outcome {
            BlueprintOutcome::Nothing => self.blueprint = Some(open),
            BlueprintOutcome::Send(command) => {
                self.blueprint_send(command);
                self.blueprint = Some(open);
            }
            BlueprintOutcome::NoIcon => {
                self.blueprint_notice("blueprint-icons-empty-error");
                self.blueprint = Some(open);
            }
            BlueprintOutcome::Refused { key, number } => {
                self.blueprint_refused(key, number);
                self.blueprint = Some(open);
            }
            BlueprintOutcome::OpenPicker(index) => {
                self.blueprint_picker(&open, index);
                self.blueprint = Some(open);
            }
            BlueprintOutcome::Export => {
                self.string_request(string_window::Kind::BlueprintExport, open.slot, open.path.clone());
                self.blueprint = Some(open);
            }
            BlueprintOutcome::Close(command) => {
                let delete = matches!(command, Some(Command::BlueprintDelete { .. }));
                let copy = matches!(command, Some(Command::BlueprintSave { copy: true, .. }));
                if copy {
                    // A copy closes to the character's window, not to the book (see `page_back`).
                    self.book_back = None;
                    self.hand_home();
                    let put = self.game.as_mut().and_then(|g| g.area.begin_copy());
                    if let Some(put) = put {
                        self.blueprint_send(put);
                    }
                }
                if let Some(command) = command {
                    self.blueprint_send(command);
                }
                if delete && open.is_new() {
                    if let Some(game) = self.game.as_mut() {
                        game.area.forget();
                    }
                } else if !delete && !copy {
                    self.blueprint_look(open.slot);
                }
                // A page of a book goes back to its book, also by the window's own close button; else the character's
                // window comes back as it did, unless that button closed it.
                match self.book_back.clone() {
                    Some(book) => self.book_request(book),
                    None if back => self.back_to_character(),
                    None => {}
                }
                log::info!("blueprint window: closed");
            }
            BlueprintOutcome::NewContents(command) => {
                let slot = open.slot;
                self.hand_home();
                self.blueprint_send(command);
                let put = self.game.as_mut().and_then(|g| g.area.begin_into(slot));
                if let Some(put) = put {
                    self.blueprint_send(put);
                }
                log::info!("blueprint window: closed");
            }
        }
    }

    /// A press in the blueprint window, with `button` (and Shift held or not): the window's outcome of it.
    fn blueprint_press(&mut self, button: MouseButton, shift: bool) {
        let Some(mut open) = self.blueprint.take() else { return };
        let point = (self.cursor.x, self.cursor.y);
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else {
            self.blueprint = Some(open);
            return;
        };
        let (screen, scale) = (renderer.size(), window.scale_factor());
        let on_close = open.hit(point, screen, scale) == Some(blueprint_window::Hit::Close);
        let outcome = open.press(point, button, screen, scale, shift);
        self.blueprint_outcome(open, outcome, !on_close);
    }

    /// The blueprint window's share of an input, while it is open: the signal picker has everything when it is open;
    /// else the mouse presses, Escape, Enter and the open-character key (which confirms when no field types).
    fn blueprint_take(&mut self, input: Input, mods: Mods) {
        if self.picker.is_some() {
            self.picker_input(input, mods);
            return;
        }
        match input {
            Input::Mouse(button) => self.blueprint_press(button, mods.shift),
            Input::Key(KeyCode::Escape) => {
                if let Some(mut open) = self.blueprint.take() {
                    let outcome = open.escape();
                    self.blueprint_outcome(open, outcome, true);
                }
            }
            Input::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                if let Some(open) = self.blueprint.as_mut() {
                    open.enter();
                }
            }
            Input::Key(_) if self.keybinds.pressed(Control::OpenCharacter, input, mods) => {
                if let Some(mut open) = self.blueprint.take() {
                    let outcome = open.confirm(true);
                    self.blueprint_outcome(open, outcome, true);
                }
            }
            _ => {}
        }
    }

    /// A right click with an empty hand on the blueprint in main slot `slot` asks for its window (`bp_open`). True when
    /// the slot holds a blueprint and the hand is empty, so that the click is the window's.
    fn blueprint_slot_click(&mut self, slot: u32) -> bool {
        let Some(game) = self.game.as_ref() else { return false };
        if game.hand.item.is_some() || game.area.held.is_some() {
            return false;
        }
        let item = slot
            .checked_sub(1)
            .and_then(|i| game.world.main_slots.get(i as usize))
            .and_then(Option::as_ref)
            .map(|(item, _)| item.clone());
        let Some(item) = item else { return false };
        let Some(kind) = game.planner_kind(&item) else { return false };
        let name = item.name().to_string();
        let Ok(slot) = i32::try_from(slot) else { return false };
        match kind {
            PlannerKind::Blueprint => self.blueprint_request(slot),
            PlannerKind::Book => self.book_request(book_window::BookRef { slot, path: Vec::new(), names: Vec::new() }),
            PlannerKind::Deconstruction | PlannerKind::Upgrade => self.planner_request(slot, name),
        }
        true
    }

    /// The part of the open blueprint window a script step names, on the screen: its place, else an error logged.
    fn script_blueprint(&mut self, spot: input_script::BlueprintSpot) {
        let Some(open) = self.blueprint.as_ref() else {
            log::info!("script: error: no blueprint window is open, so its part isn't under the mouse");
            return;
        };
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else { return };
        // The confirmation's buttons are in the confirmation's own window, not in the blueprint's.
        let confirming = matches!(spot, input_script::BlueprintSpot::Back | input_script::BlueprintSpot::Discard);
        let place = if confirming {
            blueprint_window::confirm_place(renderer.size(), window.scale_factor())
        } else {
            open.window(renderer.size(), window.scale_factor())
        };
        let Some(rect) = open.part(spot) else {
            log::info!("script: error: the blueprint window has no {spot:?} now");
            return;
        };
        self.script_at(blueprint_window::to_screen(place, rect));
    }

    /// Puts the script's mouse over a part of the open planner window (see `input_script::PlannerSpot`): the dialog's part
    /// while the dialog is open, else the window's. Logs an error, and the mouse stays, when there is no such part now.
    fn script_planner(&mut self, spot: input_script::PlannerSpot) {
        let Some(open) = self.planner.as_ref() else {
            log::info!("script: error: no planner window is open, so its part isn't under the mouse");
            return;
        };
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else { return };
        let (size, scale) = (renderer.size(), window.scale_factor());
        let Some((rect, in_dialog)) = planner_spot_hit(open, spot).and_then(|hit| open.part_rect(hit)) else {
            log::info!("script: error: the planner window has no {spot:?} now, so it isn't under the mouse");
            return;
        };
        let place = if in_dialog { planner_window::edit_place(size, scale) } else { open.window(size, scale) };
        let screen = blueprint_window::to_screen(place, rect);
        self.script_at(screen);
    }

    /// Puts the script's mouse over a part of the open book window (see `input_script::BookSpot`): the dialog's, the
    /// question's or the window's. Logs an error, and the mouse stays, when there is no such part now.
    fn script_book(&mut self, spot: input_script::BookSpot) {
        let Some(open) = self.book.as_ref() else {
            log::info!("script: error: no book window is open, so its part isn't under the mouse");
            return;
        };
        let Some((size, scale)) = self.screen_scale() else { return };
        let Some((rect, plane)) = book_spot_hit(open, spot).and_then(|hit| open.part_rect(hit, size, scale)) else {
            log::info!("script: error: the book window has no {spot:?} now, so it isn't under the mouse");
            return;
        };
        let place = match plane {
            book_window::Plane::Window => open.window(size, scale),
            book_window::Plane::Edit => planner_window::edit_place(size, scale),
            book_window::Plane::Question => open.question_place(size, scale),
        };
        self.script_at(blueprint_window::to_screen(place, rect));
    }

    /// Asks the bridge for the window of the planner in `slot` (`pl_open`), whose item is `item`. The window opens with
    /// the answer for the request's number, as the blueprint's does.
    fn planner_request(&mut self, slot: i32, item: String) {
        self.planner_request_at(slot, item, Vec::new());
    }

    /// Asks for the planner at `path` of the book in `slot` (`path` empty: the planner in the slot), as `planner_request`.
    fn planner_request_at(&mut self, slot: i32, item: String, path: Vec<u32>) {
        let q = self.blueprint_next;
        self.blueprint_next += 1;
        self.planner_ask = Some(PlannerAsk { q, item, path: path.clone() });
        self.blueprint_send(Command::PlannerOpen { q, slot, path });
    }

    /// The next request number, for a command whose answer is not waited for by a window (a change or a copy).
    fn next_request(&mut self) -> u32 {
        let q = self.blueprint_next;
        self.blueprint_next += 1;
        q
    }

    /// The planner window's share of a frame: an answer (`plw`) for the request opens the window (a missing planner opens
    /// nothing); one for the open window answers it, and a missing planner closes it.
    fn planner_frame(&mut self) {
        // The window closes by itself when its slot no longer holds its planner (the character's window comes back), or,
        // for a page of a book, when the slot no longer holds the book. Such a window goes back to no book.
        let gone = match (self.planner.as_ref(), self.game.as_ref()) {
            (Some(open), Some(game)) if open.path.is_empty() => {
                !planner_window::slot_holds(&game.world.main_slots, open.slot, &open.item)
            }
            (Some(open), Some(_)) => !self.slot_is_book(open.slot),
            _ => false,
        };
        if gone {
            self.planner = None;
            self.book_back = None;
            self.planner_back();
        }
        let Some(info) = self.game.as_mut().and_then(|g| g.planner_info.take()) else { return };
        // The line the window writes for the answer it takes (see `planner_window::log_line`).
        let line = planner_window::log_line(&info);
        if self.planner_ask.as_ref().is_some_and(|ask| ask.q == info.q) {
            let Some(ask) = self.planner_ask.take() else { return };
            if info.missing {
                self.page_missing();
                return;
            }
            let slots = self.game.as_ref().map_or(0, |g| g.world.main_slots.len());
            let mut open = planner_window::Open::new(*info, ask.item, u32::try_from(slots).unwrap_or(0));
            open.path = ask.path;
            self.planner_show(open);
            log::info!("{line}");
        } else if let Some(open) = self.planner.as_mut() {
            let same_slot = open.slot == info.slot;
            if !open.answer(*info) {
                self.planner = None;
                self.planner_back();
            } else if same_slot {
                log::info!("{line}");
            }
        }
    }

    /// Shows the planner window: the character's window and a chest's close first, as the blueprint's does (a window
    /// that replaces another keeps whether the character's comes back), and the other dialogs go.
    fn planner_show(&mut self, open: planner_window::Open) {
        if self.blueprint.is_none() && self.planner.is_none() && self.book.is_none() && self.book_back.is_none() {
            self.blueprint_back = self.inventory.is_open();
            if self.chest_session.open_unit().is_some() || self.chest_screen().is_some() {
                self.blueprint_back = false;
                self.close_chest();
            }
            self.close_window();
        }
        self.request = None;
        self.group = None;
        self.picker = None;
        self.blueprint = None;
        self.book = None;
        self.planner = Some(open);
    }

    /// Drops the planner window without a command (the character died, or a new session began).
    fn end_planner(&mut self) {
        self.planner_ask = None;
        if self.planner.take().is_some() {
            log::info!("planner window: closed");
        }
    }

    /// The planner window closed: a planner of a book goes back to its book (see `page_back`), else the character's
    /// window comes back after it, when it was open before.
    fn planner_back(&mut self) {
        log::info!("planner window: closed");
        self.page_back();
    }

    /// A page window (a blueprint's or a planner's) closed, other than by its copy: the book it came from is asked for
    /// again, and else the character's window comes back when it was open before.
    fn page_back(&mut self) {
        match self.book_back.clone() {
            Some(book) => self.book_request(book),
            None => self.back_to_character(),
        }
    }

    /// The character's window comes back, when it was open before the window that hid it.
    fn back_to_character(&mut self) {
        if self.blueprint_back {
            self.inventory.set_open(true);
        }
    }

    /// A press in the planner window, with `button`: the window's outcome of it.
    fn planner_press(&mut self, button: MouseButton) {
        let Some(mut open) = self.planner.take() else { return };
        let point = (self.cursor.x, self.cursor.y);
        let (Some(renderer), Some(window)) = (self.renderer.as_ref(), self.window.as_ref()) else {
            self.planner = Some(open);
            return;
        };
        let (screen, scale) = (renderer.size(), window.scale_factor());
        let hit = open.hit(point, screen, scale);
        let outcome = open.press(hit, button);
        self.planner_outcome(open, outcome, button);
    }

    /// What the planner window does with its outcome (see `planner_window::Outcome`). `button` is the press that made it.
    fn planner_outcome(&mut self, open: planner_window::Open, outcome: PlannerOutcome, button: MouseButton) {
        match outcome {
            PlannerOutcome::Nothing => self.planner = Some(open),
            PlannerOutcome::Pick(pick) => {
                self.planner = Some(open);
                self.planner_open_picker(pick);
            }
            PlannerOutcome::Main(n) => {
                self.planner = Some(open);
                self.window_slot(button, (Role::Main, n));
            }
            PlannerOutcome::Set(change) => {
                let q = self.next_request();
                self.blueprint_send(Command::PlannerSet { q, slot: open.slot, path: open.path.clone(), change });
                self.planner = Some(open);
            }
            PlannerOutcome::Copy => {
                let tool = if open.is_upgrade() { Tool::Upgrade } else { Tool::Deconstruct };
                let (q, slot, path) = (self.next_request(), open.slot, open.path.clone());
                self.hand_home();
                let put = self.game.as_mut().and_then(|g| g.area.begin_planner_copy(tool));
                if let Some(put) = put {
                    self.blueprint_send(put);
                }
                self.blueprint_send(Command::PlannerCopy { q, slot, path });
                // A copy closes to the character's window, not to the book (see `page_back`).
                self.book_back = None;
                self.planner_back();
            }
            PlannerOutcome::Delete => {
                self.blueprint_send(Command::BlueprintDelete { slot: open.slot, path: open.path.clone() });
                self.planner_back();
            }
            PlannerOutcome::Export => {
                let kind = if open.is_upgrade() {
                    string_window::Kind::UpgradeExport
                } else {
                    string_window::Kind::DeconstructionExport
                };
                self.string_request(kind, open.slot, open.path.clone());
                self.planner = Some(open);
            }
            PlannerOutcome::Close => self.planner_back(),
        }
    }

    /// The planner window's share of an input, while it is open: the mouse presses, the wheel over it, Escape, Enter and
    /// the open-character key (which closes the window, unless a field types).
    fn planner_take(&mut self, input: Input, mods: Mods) {
        // An open picker of the planner has everything, as the blueprint window's does.
        if self.picker.is_some() {
            self.picker_input(input, mods);
            return;
        }
        match input {
            Input::Mouse(button) => self.planner_press(button),
            Input::WheelUp | Input::WheelDown => {
                // Wheel up is negative for the window's scroll (see `planner_window::Open::wheel`).
                let steps = -request::notch(input == Input::WheelDown);
                let point = (self.cursor.x, self.cursor.y);
                let over = self.planner_hit(point).is_some_and(|hit| !matches!(hit, planner_window::Hit::Main(_)));
                if let Some(open) = self.planner.as_mut().filter(|_| over) {
                    open.wheel(steps);
                }
            }
            Input::Key(KeyCode::Escape) => {
                if let Some(mut open) = self.planner.take() {
                    let outcome = open.escape();
                    self.planner_outcome(open, outcome, MouseButton::Left);
                }
            }
            Input::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                if let Some(mut open) = self.planner.take() {
                    let outcome = open.enter();
                    self.planner_outcome(open, outcome, MouseButton::Left);
                }
            }
            Input::Key(_)
                if self.keybinds.pressed(Control::OpenCharacter, input, mods)
                    && self.planner.as_ref().is_some_and(|open| !open.typing()) =>
            {
                self.planner = None;
                self.planner_back();
            }
            _ => {}
        }
    }

    /// What the planner window's hit is at a screen point, for the window placed as it is drawn.
    fn planner_hit(&self, point: (f64, f64)) -> Option<planner_window::Hit> {
        let open = self.planner.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        open.hit(point, renderer.size(), window.scale_factor())
    }

    /// The planner's pick the open picker is for: a filter, a side of a mapping, or an icon while the planner's dialog is
    /// open. None when the picker is not a planner's.
    fn planner_pick(&self) -> Option<planner_window::Pick> {
        let open = self.picker.as_ref()?;
        let planner = self.planner.as_ref()?;
        planner_window::pick_of(open.source, open.slot)
            .filter(|pick| !matches!(pick, planner_window::Pick::Icon(_)) || planner.edit.is_some())
    }

    /// The rectangle of the open planner's pick in screen pixels, while it is in view (an icon's is the dialog's).
    fn planner_pick_screen(&self) -> Option<[f64; 4]> {
        let pick = self.planner_pick()?;
        let open = self.planner.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let (size, scale) = (renderer.size(), window.scale_factor());
        let rect = open.pick_rect(pick)?;
        let place = match pick {
            planner_window::Pick::Icon(_) => planner_window::edit_place(size, scale),
            _ => open.window(size, scale),
        };
        Some(blueprint_window::to_screen(place, rect))
    }

    /// Sets the planner's place for the choice `key` (an entity, a tile or an item, keyed) with the quality `spec` the bar
    /// chose (none without a bar), as `PlannerSet`. Nothing when the key is of the wrong kind for the pick.
    fn planner_pick_set(&mut self, pick: planner_window::Pick, key: &str, spec: Option<&quality_bar::Spec>) {
        let Some(open) = self.planner.as_ref() else { return };
        let Some(change) = open.chosen(pick, key, spec) else { return };
        let (slot, path) = (open.slot, open.path.clone());
        let q = self.next_request();
        self.blueprint_send(Command::PlannerSet { q, slot, path, change });
    }

    /// Sets the planner's dialog icon `index` to the signal `key` (`kind/NAME`), as the blueprint's icons are set.
    fn planner_set_icon(&mut self, index: u32, key: &str) {
        let Some((kind, name)) = unleashed_assets::gui::signal_parts(key) else { return };
        let icon = BlueprintIcon { index, kind: kind.into(), name: name.into(), quality: "normal".into() };
        if let Some(open) = self.planner.as_mut() {
            open.set_icon(index, Some(icon));
        }
    }

    /// Opens the picker for a planner's `pick`. Its list is the planners' (see `planner_window::places`), set on its
    /// source, with the item the place holds chosen. A filter or a side has the quality bar when it is shown (the
    /// upgrade's "To" a plain one, as it has no drop-down); tiles have none. An icon opens the signal picker.
    fn planner_open_picker(&mut self, pick: planner_window::Pick) {
        if let planner_window::Pick::Icon(index) = pick {
            return self.planner_icon_picker(index);
        }
        let Some(open) = self.planner.as_ref() else { return };
        let quality = quality_bar::shown(self.qualities());
        let (key, spec) = open.choice(pick);
        let other = match pick {
            planner_window::Pick::Map(n, MapSide::From) => open.choice(planner_window::Pick::Map(n, MapSide::To)).0,
            planner_window::Pick::Map(n, MapSide::To) => open.choice(planner_window::Pick::Map(n, MapSide::From)).0,
            _ => None,
        };
        let source = planner_window::source_of(pick);
        let slot = match pick {
            planner_window::Pick::Entity(n) | planner_window::Pick::Tile(n) | planner_window::Pick::Map(n, _) => n,
            planner_window::Pick::Icon(n) => n,
        };
        let Some(gui) = self.game.as_ref().and_then(|g| g.gui_db()) else { return };
        let places = planner_window::places(pick, &gui.planners, other.as_deref(), quality);
        self.picker_items[source.index()].set(&places);
        let items = &self.picker_items[source.index()];
        let mut picker_open = picker::Open::new(source, 0, slot, key.as_deref(), items);
        if quality && !matches!(pick, planner_window::Pick::Tile(_)) {
            let plain = matches!(pick, planner_window::Pick::Map(_, MapSide::To));
            picker_open.bar = Some(quality_bar::Bar::planner(spec.unwrap_or(quality_bar::Spec::Any), plain));
        }
        self.picker = Some(picker_open);
    }

    /// Opens the signal picker for the planner's dialog icon `index`, with the icon's signal chosen.
    fn planner_icon_picker(&mut self, index: u32) {
        let Some(open) = self.planner.as_ref() else { return };
        let chosen = open.choice(planner_window::Pick::Icon(index)).0;
        let items = &self.picker_items[picker::Source::Signals.index()];
        let picker_open = picker::Open::new(picker::Source::Signals, 0, index, chosen.as_deref(), items);
        self.picker = Some(picker_open);
    }

    /// Asks the bridge for the book at `book` (`bk_open`). The window opens with the answer for the request's number, as
    /// the planner's does; the number is the window's from now on, until it closes.
    fn book_request(&mut self, book: book_window::BookRef) {
        let q = self.next_request();
        self.book_ask = Some(BookAsk { q, book: book.clone() });
        self.blueprint_send(Command::BookOpen { q, slot: book.slot, path: book.path });
    }

    /// The open book window asks for its book again, after a page went back into it: the window shows the answer. Nothing
    /// without the window.
    fn book_refresh(&mut self) {
        if let Some(book) = self.book.as_ref().map(book_window::Open::book_ref) {
            self.book_request(book);
        }
    }

    /// A command of the open book window, for `outcome`, with a new request number: its answer is the window's (see
    /// `book_window::command`). Nothing is sent for an outcome with no command.
    fn book_command(&mut self, open: &book_window::Open, outcome: &BookOutcome) {
        let q = self.next_request();
        let Some(command) = book_window::command(outcome, q, open.slot, &open.path) else { return };
        if let Some(ask) = self.book_ask.as_mut() {
            ask.q = q;
        }
        self.blueprint_send(command);
    }

    /// A take out of a shelf or a book of the library (see `book_window::Outcome::Take`): a copy to the hand holds the
    /// library stack as a record's copy (`begin_record`), and a copy to the inventory (`One`) needs nothing held. The
    /// take has a request number of its own, and the window's `book_ask` stays as it is, so that an answer still on its
    /// way for a tab or a book is kept. The library's answers are the blueprint's (see `blueprint_answer`).
    fn library_take(&mut self, slot: i32, path: Vec<u32>, how: BookTake) {
        if how == BookTake::Hand {
            self.hand_home();
            let put = self.game.as_mut().and_then(|g| g.area.begin_record());
            if let Some(put) = put {
                self.blueprint_send(put);
            }
        }
        let q = self.next_request();
        self.blueprint_send(Command::BookTake { q, slot, path, how });
    }

    /// Shows the book window: the character's window and a chest's close first, as the planner's does, unless the book
    /// comes back from one of its pages (then the character's window waits for the book). The other windows go.
    fn book_show(&mut self, open: book_window::Open) {
        if self.blueprint.is_none() && self.planner.is_none() && self.book.is_none() && self.book_back.is_none() {
            self.blueprint_back = self.inventory.is_open();
            if self.chest_session.open_unit().is_some() || self.chest_screen().is_some() {
                self.blueprint_back = false;
                self.close_chest();
            }
            self.close_window();
        }
        self.request = None;
        self.group = None;
        self.picker = None;
        self.blueprint = None;
        self.planner = None;
        self.book = Some(open);
    }

    /// The book window closed (its close button, Escape, E, its delete, its copy, or its book gone): the character's window
    /// comes back, and the book is no longer asked for.
    fn book_closed(&mut self) {
        self.book = None;
        self.book_ask = None;
        self.book_back = None;
        self.back_to_character();
        log::info!("book: closed");
    }

    /// Drops the book window without a command (the character died, or a new session began).
    fn end_book(&mut self) {
        self.book_ask = None;
        self.book_back = None;
        if self.book.take().is_some() {
            log::info!("book: closed");
        }
    }

    /// A page window asked for came back missing or empty: the book it came from is asked for again, and else nothing.
    fn page_missing(&mut self) {
        if let Some(book) = self.book_back.clone() {
            self.book_request(book);
        }
    }

    /// The book window's share of a frame. The hand's page from the book is forgotten as soon as the library stack no longer
    /// holds it. The window closes by itself when its slot no longer holds a book. An answer for its request opens the window
    /// or answers the open one; a missing book opens nothing, and the character's window comes back. The hand's book is
    /// looked at again after each answer for it, so that its page is shown.
    fn book_frame(&mut self) {
        let library =
            self.game.as_ref().is_some_and(|g| book_window::library_holds(g.area.held.is_some(), g.area.slot));
        if let Some(open) = self.book.as_mut()
            && !library
        {
            open.hand_from = None;
        }
        // A `BlueprintPut` sent since the last frame (by any part of the client) and a click on the book's own slot, once
        // a later `slots` has come, are each followed by the book's request (`BookOpen`), so that the window shows the
        // book as it is now.
        let put = self.game.as_ref().is_some_and(|g| g.put_sent.replace(false));
        let seen = self.game.as_ref().map_or(0, |g| g.slots_seen);
        let touched = book_window::slots_changed(self.book_touch, seen);
        if touched {
            self.book_touch = None;
        }
        if self.book.as_ref().is_some_and(|open| !self.slot_is_book(open.slot)) {
            self.book_closed();
            return;
        }
        // A library's window is not asked for again: nothing put into the character's slots changes the library.
        if self.book.as_ref().is_some_and(|open| !open.in_library()) && (put || touched) {
            self.book_refresh();
        }
        let Some(info) = self.game.as_mut().and_then(|g| g.book_info.take()) else { return };
        let Some(pending) = self.book_ask.clone() else { return };
        if !book_window::answer_taken(Some(pending.q), info.q) {
            return;
        }
        // The answer is for the slot asked for, which may have moved on since (see `window_follow`).
        let mut info = *info;
        info.slot = pending.book.slot;
        let slot = info.slot;
        // A window of another book (a book asked for from the inventory while one is open) is replaced by the answer's.
        let here = self.book.as_ref().is_some_and(|open| {
            !book_window::replaces_window(open.slot, &open.path, &pending.book) && open.slot == slot
        });
        if here {
            if let Some(open) = self.book.as_mut() {
                if !open.answer(info) {
                    self.book_closed();
                    return;
                }
                log::info!("{}", book_window::log_line(&open.info, &open.path, true));
            }
        } else if info.missing {
            if self.book.is_some() {
                self.book_closed();
            } else {
                self.book_ask = None;
                self.book_back = None;
                self.back_to_character();
            }
            return;
        } else {
            let slots = self.game.as_ref().map_or(0, |g| g.world.main_slots.len());
            let slots = u32::try_from(slots).unwrap_or(0);
            let open = book_window::Open::new(info, pending.book.path, pending.book.names, slots, self.book_view);
            log::info!("{}", book_window::log_line(&open.info, &open.path, false));
            self.book_show(open);
        }
        if self.game.as_ref().is_some_and(|g| g.area.book && g.area.slot == slot) {
            self.blueprint_send(Command::BlueprintLook { slot });
        }
    }

    /// Whether a blueprint, planner or book window is open: the string window lies over one of them.
    fn window_below(&self) -> bool {
        self.blueprint.is_some() || self.planner.is_some() || self.book.is_some()
    }

    /// Asks the bridge for the export string of the blueprint, planner or book at `slot` and `path` (`bp_get`, with a new
    /// request number). The string window of `kind` opens with the answer for that number.
    fn string_request(&mut self, kind: string_window::Kind, slot: i32, path: Vec<u32>) {
        let q = self.next_request();
        self.string_ask = Some(StringAsk { q, kind });
        self.blueprint_send(Command::StringGet { q, slot, path });
    }

    /// The string window's share of a frame: an export closes with the window it lies over (the import stands by itself),
    /// and an answer (`bp_get`) for its request opens it with the text. An answer without a text, or for another request,
    /// opens nothing, and the log says so.
    fn string_frame(&mut self) {
        if self.string.as_ref().is_some_and(|open| !open.kind.editable()) && !self.window_below() {
            self.end_string();
        }
        let scale = self.screen_scale().map(|(size, ui_scale)| string_window::window_place(size, ui_scale).1);
        let font = self.game.as_ref().and_then(|g| g.gui_db()).and_then(string_window::text_font);
        if let (Some(open), Some(ui), Some(font), Some(scale)) = (self.string.as_mut(), self.ui.as_mut(), font, scale) {
            open.rescale(scale, |c| string_window::char_width(ui, font, scale, c));
        }
        let Some(info) = self.game.as_mut().and_then(|g| g.take_string()) else { return };
        let Some(ask) = self.string_ask.take() else {
            log::info!("string: answer {} has no request, so no window opens", info.q);
            return;
        };
        if ask.q != info.q {
            log::info!("string: answer {} is not the request {}, so it opens nothing", info.q, ask.q);
            self.string_ask = Some(ask);
            return;
        }
        let Some(text) = info.text else {
            log::info!("string: error: no string in slot {}, so no window opens", info.slot);
            return;
        };
        if !self.window_below() {
            log::info!("string: no window is open to lie over, so no window opens");
            return;
        }
        let font = self.game.as_ref().and_then(|g| g.gui_db()).and_then(string_window::text_font);
        let (Some(ui), Some(font), Some(scale)) = (self.ui.as_mut(), font, scale) else {
            log::info!("string: error: the interface isn't ready, so no window opens");
            return;
        };
        let measure = |c| string_window::char_width(ui, font, scale, c);
        let open = string_window::Open::new(ask.kind, text, scale, measure);
        log::info!("string: opened {}, {} bytes", ask.kind.log_name(), open.text.len());
        self.string = Some(open);
    }

    /// Copies a string window's text as its Copy does: to the script's clipboard while a script runs, else to the system's
    /// (when the window has one). Logs the size and the digest of what was copied.
    fn string_copy(&mut self, text: &str) {
        if self.script.is_some() {
            self.script_clipboard = text.to_string();
        } else if let Some(clipboard) = self.clipboard.as_ref() {
            clipboard.write(text.to_string());
        } else {
            log::info!("string: error: no system clipboard, so nothing is copied");
            return;
        }
        log::info!("string: copied {} bytes, {}", text.len(), string_window::digest(text));
    }

    /// Closes the string window, when it is open, and logs it. The window below stays.
    fn end_string(&mut self) {
        if self.string.take().is_some() {
            log::info!("string: closed");
        }
    }

    /// The string window's share of an input, while it is open: a press goes to its buttons, the wheel scrolls its lines,
    /// and a key closes it (Escape, or the open-character key) or copies (Ctrl + C). Nothing else hears the input.
    fn string_take(&mut self, input: Input, mods: Mods) {
        let Some(mut open) = self.string.take() else { return };
        let outcome = match input {
            Input::Mouse(button) => {
                let point = (self.cursor.x, self.cursor.y);
                let hit = self.screen_scale().and_then(|(size, scale)| open.hit(point, size, scale));
                open.press(hit, button)
            }
            Input::WheelUp | Input::WheelDown => {
                // Wheel up is negative for the window's scroll (see `book_take`).
                open.wheel(-request::notch(input == Input::WheelDown));
                string_window::Outcome::Nothing
            }
            Input::Key(code) => {
                // An import's keys are typed, so its open-character key (an E, typed into it) doesn't close it.
                let open_key = !open.kind.editable() && self.keybinds.pressed(Control::OpenCharacter, input, mods);
                let key = if code == KeyCode::Escape || open_key {
                    string_window::Key::Close
                } else if code == KeyCode::KeyC && mods.control {
                    string_window::Key::Copy
                } else if code == KeyCode::KeyV && mods.control {
                    string_window::Key::Paste
                } else if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter) {
                    string_window::Key::Enter
                } else {
                    string_window::Key::Other
                };
                if key == string_window::Key::Enter && open.kind.editable() {
                    self.string_add(&mut open, "\n");
                    string_window::Outcome::Nothing
                } else {
                    open.key(key)
                }
            }
            _ => string_window::Outcome::Nothing,
        };
        self.string_outcome(open, outcome);
    }

    /// What the string window does with its outcome: it stays, copies or pastes (and stays), imports (and closes, unless
    /// the text is empty), or closes (only it).
    fn string_outcome(&mut self, open: string_window::Open, outcome: string_window::Outcome) {
        match outcome {
            string_window::Outcome::Nothing => self.string = Some(open),
            string_window::Outcome::Copy => {
                self.string_copy(&open.text);
                self.string = Some(open);
            }
            string_window::Outcome::Paste => self.string_paste(open),
            string_window::Outcome::Import => self.string_import(open),
            string_window::Outcome::Close => log::info!("string: closed"),
        }
    }

    /// Adds `text` to the end of the open import's text, its characters measured in the box's font at the window's scale
    /// (see `string_window::Open::add_text`). Logs an error, and adds nothing, while the interface isn't ready.
    fn string_add(&mut self, open: &mut string_window::Open, text: &str) -> bool {
        let font = self.game.as_ref().and_then(|g| g.gui_db()).and_then(string_window::text_font);
        let (Some(ui), Some(font)) = (self.ui.as_mut(), font) else {
            log::info!("string: error: the interface isn't ready, so nothing is typed");
            return false;
        };
        let scale = open.scale();
        open.add_text(text, |c| string_window::char_width(ui, font, scale, c))
    }

    /// Pastes the clipboard's text at the end of the import's text: the script's clipboard while a script runs, else the
    /// system's. The window stays.
    fn string_paste(&mut self, mut open: string_window::Open) {
        let text = if self.script.is_some() {
            Some(self.script_clipboard.clone())
        } else if let Some(clipboard) = self.clipboard.as_ref() {
            clipboard.read()
        } else {
            log::info!("string: error: no system clipboard, so nothing is pasted");
            None
        };
        if let Some(text) = text {
            self.string_add(&mut open, &text);
        }
        self.string = Some(open);
    }

    /// The import's "Import": an empty text keeps the window; a text that isn't ASCII sends nothing and shows the notice
    /// for a bad string. Otherwise the hand goes home and the library stack takes the text, as a copy does, and the
    /// bridge is asked with a new number (`import_ask`). The window closes in every case but an empty text and an import
    /// whose last one has no answer yet.
    fn string_import(&mut self, open: string_window::Open) {
        match string_window::import_of(&open.text) {
            string_window::Import::Empty => self.string = Some(open),
            string_window::Import::Bad => {
                log::info!("string: bad string");
                self.bad_string_notice();
            }
            // One import at a time: the hand waits for the answer to the last one.
            string_window::Import::Send(_) if self.import_ask.is_some() => {
                log::info!("string: the last import has no answer yet, so nothing is imported");
                self.string = Some(open);
            }
            string_window::Import::Send(text) => {
                log::info!("string: importing {} bytes, {}", text.len(), string_window::digest(&text));
                let q = self.next_request();
                self.import_ask = Some(q);
                self.hand_home();
                let put = self.game.as_mut().and_then(|g| g.area.begin_copy());
                if let Some(put) = put {
                    self.blueprint_send(put);
                }
                self.blueprint_send(Command::StringImport { q, text });
            }
        }
    }

    /// The notice that a string didn't import, at the cursor: the locale's `failed-to-import-string` without its reason
    /// (the bridge doesn't know it).
    fn bad_string_notice(&mut self) {
        let text = self
            .game
            .as_ref()
            .and_then(|g| g.words())
            .map_or_else(String::new, |w| w.ui("", "failed-to-import-string").replace(": __1__", ""));
        self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
    }

    /// The answer to an import's request (see `blueprint_answer`). A bad string shows its notice and empties the hand,
    /// as the bridge sends no notice for it. An import shows the localised item's "imported successfully" notice, and a
    /// refusal shows nothing (the bridge's message does). The clip that the bridge sends after an import or a refusal
    /// makes the hand.
    fn import_answer(&mut self, ok: BlueprintOk) {
        match string_window::answer_of(ok.refused, ok.bad_string) {
            string_window::Answer::BadString => {
                log::info!("string: bad string");
                self.bad_string_notice();
                self.forget_empty_library();
            }
            string_window::Answer::Imported => {
                log::info!("string: imported {}", ok.item);
                let text = self.game.as_ref().and_then(|g| g.words()).map_or_else(String::new, |w| {
                    w.ui("", "string-import-successful").replace("__1__", w.item(&ok.item))
                });
                self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
            }
            string_window::Answer::Refused => {}
        }
    }

    /// Opens the import window for a script (`{"string": "open-import"}`). It stands by itself, over any window that is
    /// open. Logs an error, and opens nothing, while the interface isn't ready.
    fn script_open_import(&mut self) {
        if !self.open_import() {
            log::info!("script: error: the interface isn't ready, so no import window opens");
        }
    }

    /// Opens the import window, over any window that is open (the script's and the shortcut bar's button). False, and
    /// nothing opens, while the interface isn't ready.
    fn open_import(&mut self) -> bool {
        let Some((size, ui_scale)) = self.screen_scale() else { return false };
        let scale = string_window::window_place(size, ui_scale).1;
        let font = self.game.as_ref().and_then(|g| g.gui_db()).and_then(string_window::text_font);
        let (Some(ui), Some(font)) = (self.ui.as_mut(), font) else { return false };
        let open = string_window::Open::new(string_window::Kind::Import, String::new(), scale, |c| {
            string_window::char_width(ui, font, scale, c)
        });
        log::info!("string: opened import");
        self.string = Some(open);
        true
    }

    /// Puts the script's mouse over a part of the open string window (see `input_script::StringSpot`), or opens the import
    /// window. Logs an error, and the mouse stays, when the window is not open.
    fn script_string(&mut self, spot: StringSpot) {
        if spot == StringSpot::OpenImport {
            self.script_open_import();
            return;
        }
        let Some(open) = self.string.as_ref() else {
            log::info!("script: error: no string window is open, so its part isn't under the mouse");
            return;
        };
        let Some((size, scale)) = self.screen_scale() else { return };
        let hit = match spot {
            StringSpot::Copy | StringSpot::Paste => string_window::Hit::Copy,
            StringSpot::Import => string_window::Hit::Import,
            StringSpot::Text => string_window::Hit::Text,
            StringSpot::Close => string_window::Hit::Close,
            StringSpot::OpenImport => return,
        };
        let Some(rect) = open.part_rect(hit) else { return };
        let place = open.window(size, scale);
        self.script_at(blueprint_window::to_screen(place, rect));
    }

    /// Keeps the open blueprint, planner or book window, and the book to go back to, on their item when the inventory is
    /// sorted under them (see `book_window::follow`).
    fn window_follow(&mut self) {
        let slot = (self.book.as_ref().map(|open| open.slot))
            .or_else(|| self.blueprint.as_ref().map(|open| open.slot))
            .or_else(|| self.planner.as_ref().map(|open| open.slot))
            .or_else(|| self.book_back.as_ref().map(|book| book.slot))
            .filter(|slot| *slot > 0);
        let (Some(slot), Some(game)) = (slot, self.game.as_ref()) else {
            self.window_item = None;
            return;
        };
        let now = book_window::follow(&mut self.window_item, slot, &game.world.main_numbers);
        if now == slot {
            return;
        }
        let slots = [
            self.book.as_mut().map(|open| &mut open.slot),
            self.blueprint.as_mut().map(|open| &mut open.slot),
            self.planner.as_mut().map(|open| &mut open.slot),
            self.book_back.as_mut().map(|book| &mut book.slot),
            self.book_ask.as_mut().map(|ask| &mut ask.book.slot),
        ];
        for at in slots.into_iter().flatten().filter(|at| **at == slot) {
            *at = now;
        }
    }

    /// The screen's size and the window's scale, when both are there.
    fn screen_scale(&self) -> Option<((u32, u32), f64)> {
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        Some((renderer.size(), window.scale_factor()))
    }

    /// Whether the book window has a field the keyboard is in, so that the keys are its text.
    fn book_typing(&self) -> bool {
        self.book.as_ref().is_some_and(|open| open.typing())
    }

    /// Whether the book window's dialog is open (its icons are picked from the signal picker).
    fn book_dialog_open(&self) -> bool {
        self.book.as_ref().is_some_and(|open| open.edit.is_some())
    }

    /// The book window's hit at a screen point, for the window as it is drawn.
    fn book_hit(&self, point: (f64, f64)) -> Option<book_window::Hit> {
        let open = self.book.as_ref()?;
        let (size, scale) = self.screen_scale()?;
        open.hit(point, size, scale)
    }

    /// What the hand is to the book window's clicks (see `book_window::hand_item`).
    fn book_hand(&self) -> book_window::HandItem {
        let Some(game) = self.game.as_ref() else { return book_window::HandItem::Empty };
        let library = book_window::library_holds(game.area.held.is_some(), game.area.slot);
        let planner = game.planner_slot().map(|(_, slot)| slot);
        book_window::hand_item(library, planner, game.hand.item.is_some() || game.area.held.is_some())
    }

    /// The planner kind of the item in main slot `n` (from 1), if it is a blueprint, planner or book.
    fn main_planner_kind(&self, n: u32) -> Option<PlannerKind> {
        let game = self.game.as_ref()?;
        let (item, _) = game.world.main_slots.get((n as usize).checked_sub(1)?)?.as_ref()?;
        game.planner_kind(item)
    }

    /// A press in the book window, with `button`: the window's outcome of it.
    fn book_press(&mut self, button: MouseButton) {
        let Some(mut open) = self.book.take() else { return };
        let point = (self.cursor.x, self.cursor.y);
        let Some((size, scale)) = self.screen_scale() else {
            self.book = Some(open);
            return;
        };
        let hit = open.hit(point, size, scale);
        let hand = self.book_hand();
        let outcome = open.press(hit, button, self.modifiers, hand);
        self.book_outcome(open, outcome, button);
    }

    /// The cycle keys: the active page moves on by `step`, as the window's own `cycle` has it.
    fn book_cycle(&mut self, step: i32) {
        if let Some(open) = self.book.take() {
            let outcome = open.cycle(step);
            self.book_outcome(open, outcome, MouseButton::Left);
        }
    }

    /// The book window's share of an input, while it is open: the mouse presses; the cycle keys turn the pages and the
    /// plain wheel scrolls the places; Escape and Enter go to the window (its dialog or question); E closes the window
    /// (unless a field types); and Q puts the page in the hand back into its place in the book.
    fn book_take(&mut self, input: Input, mods: Mods) {
        // An open picker of the book's icons has everything, as the planner's and the blueprint's pickers do.
        if self.picker.is_some() {
            self.picker_input(input, mods);
            return;
        }
        // The cycle keys turn the pages whatever they are bound to (by default, Shift with the wheel).
        let forwards = self.keybinds.pressed(Control::CycleBlueprintForwards, input, mods);
        let backwards = self.keybinds.pressed(Control::CycleBlueprintBackwards, input, mods);
        if forwards || backwards {
            self.book_cycle(if forwards { 1 } else { -1 });
            return;
        }
        match input {
            Input::Mouse(button) => self.book_press(button),
            Input::WheelUp | Input::WheelDown => {
                // Wheel up is negative for the window's scroll (see `book_window::Open::wheel`).
                let steps = -request::notch(input == Input::WheelDown);
                let over = self
                    .book_hit((self.cursor.x, self.cursor.y))
                    .is_some_and(|hit| !matches!(hit, book_window::Hit::Main(_)));
                if let Some((size, scale)) = self.screen_scale().filter(|_| over)
                    && let Some(open) = self.book.as_mut()
                {
                    open.wheel(steps, size, scale);
                }
            }
            Input::Key(KeyCode::Escape) => {
                if let Some(mut open) = self.book.take() {
                    let outcome = open.escape();
                    self.book_outcome(open, outcome, MouseButton::Left);
                }
            }
            Input::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                if let Some(mut open) = self.book.take() {
                    let outcome = open.enter();
                    self.book_outcome(open, outcome, MouseButton::Left);
                }
            }
            Input::Key(_) if self.keybinds.pressed(Control::ClearCursor, input, mods) && !self.book_typing() => {
                self.book_put_away();
            }
            Input::Key(_) if self.keybinds.pressed(Control::OpenCharacter, input, mods) && !self.book_typing() => {
                self.book_closed();
            }
            _ => {}
        }
    }

    /// Q in the book window, as Q does elsewhere: a page of the library stack goes back into its place in the book (the
    /// area hand lets go of it), a new tool goes away, and anything else in the hand is cleared. The book is shown anew
    /// after a put (see `book_frame`).
    fn book_put_away(&mut self) {
        let Some(game) = self.game.as_mut() else { return };
        match book_window::q_action(game.area.held.is_some(), game.area.slot) {
            book_window::QAction::Library => {
                if let Some(command) = game.area.put_away() {
                    self.blueprint_send(command);
                    self.book_put_sent();
                }
            }
            book_window::QAction::Tool => {
                game.area.put_away();
            }
            book_window::QAction::Hand => game.clear_or_pipette(true, false),
        }
    }

    /// A page went back into a book (or into a main slot) by a command outside the window's own: the window forgets the
    /// place the hand took it from. The book is asked for again by `book_frame`, which sees the `BlueprintPut` sent.
    fn book_put_sent(&mut self) {
        if let Some(open) = self.book.as_mut() {
            open.hand_from = None;
        }
    }

    /// A left click on an empty main slot with a kept library stack, or a copy of a record, in the hand puts the stack
    /// there (`BlueprintPut` with `to`, and `rec` for a copy) and empties the hand. On a slot with another blueprint,
    /// planner or book the two change places, and the answer's clip says what the hand holds then. True when the click
    /// was one of these.
    fn library_to_slot(&mut self, slot: u32) -> bool {
        let empty = self.game.as_ref().is_some_and(|g| {
            (slot as usize).checked_sub(1).and_then(|i| g.world.main_slots.get(i)).is_some_and(Option::is_none)
        });
        let swap = self.main_planner_kind(slot).is_some();
        let Some(game) = self.game.as_mut() else { return false };
        if !(empty || swap) || !game.area.holds_library() {
            return false;
        }
        let put = game.area.put_into(slot, empty);
        if empty {
            game.hand.clear();
            game.cancel_hand_wait();
        }
        self.blueprint_send(put);
        // After a swap too: what the hand holds then didn't come from the window's place.
        self.book_put_sent();
        true
    }

    /// What the book window does with its outcome (see `book_window::Outcome`). `button` is the press that made it.
    fn book_outcome(&mut self, mut open: book_window::Open, outcome: BookOutcome, button: MouseButton) {
        match outcome {
            BookOutcome::Nothing => self.book = Some(open),
            BookOutcome::Close => self.book_closed(),
            BookOutcome::Main(n) => {
                let own = book_window::is_own_slot(n, open.slot);
                self.book = Some(open);
                self.window_slot(button, (Role::Main, n));
                // The click may swap the book out of its slot: the book is asked for again after the next `slots`.
                if own && let Some(game) = self.game.as_ref() {
                    self.book_touch = Some(game.slots_seen);
                }
            }
            BookOutcome::MoveIn(n) => {
                // A blueprint, planner or book from the inventory goes into the book's first empty place; other items stay.
                if self.main_planner_kind(n).is_some() {
                    self.book_command(&open, &BookOutcome::Put { place: 0, from: n as i32 });
                }
                self.book = Some(open);
            }
            BookOutcome::Take(page, how) if open.in_library() => {
                self.library_take(open.slot, page, how);
                self.book = Some(open);
            }
            BookOutcome::LetGo => {
                self.book = Some(open);
                self.book_put_away();
            }
            BookOutcome::Take(page, how) => {
                // A page to the hand: the hand's item goes home, and the library stack is held as a copy, which the answer
                // makes into the page's tool or blueprint.
                if how == BookTake::Hand {
                    self.hand_home();
                    let put = self.game.as_mut().and_then(|g| g.area.begin_copy());
                    if let Some(put) = put {
                        self.blueprint_send(put);
                    }
                }
                self.book_command(&open, &BookOutcome::Take(page, how));
                self.book = Some(open);
            }
            BookOutcome::OpenPage(path, item) => self.book_open_page(open, path, &item),
            BookOutcome::Put { place, from } => {
                self.book_command(&open, &BookOutcome::Put { place, from });
                // A page from a main slot: the slot's own contents come into the hand at the next `slots` (see
                // `Game::book_put_from`), and the area hand lets go of its tool now, so that it takes them again.
                if let (Some(slot), Some(game)) = (book_window::from_slot(from), self.game.as_mut()) {
                    game.area.forget();
                    game.book_put_from = Some(slot);
                }
                open.hand_from = None;
                self.book = Some(open);
            }
            BookOutcome::Refused => {
                self.book_refused();
                self.book = Some(open);
            }
            BookOutcome::Page(step) => {
                self.book_command(&open, &BookOutcome::Page(step));
                self.book = Some(open);
            }
            BookOutcome::Copy => {
                // The copy goes into the hand as the planners' does, and the window closes to the character's.
                self.hand_home();
                let put = self.game.as_mut().and_then(|g| g.area.begin_planner_copy(Tool::Book));
                if let Some(put) = put {
                    self.blueprint_send(put);
                }
                self.book_command(&open, &BookOutcome::Copy);
                self.book_closed();
            }
            BookOutcome::Delete => {
                self.book_command(&open, &BookOutcome::Delete);
                self.book_closed();
            }
            BookOutcome::Label { name, text, icons } => {
                self.book_command(&open, &BookOutcome::Label { name, text, icons });
                self.book = Some(open);
            }
            BookOutcome::Pick(index) => {
                self.book = Some(open);
                self.book_icon_picker(index);
            }
            BookOutcome::View(view) => {
                self.book_view = view;
                self.book = Some(open);
            }
            BookOutcome::Export => {
                self.string_request(string_window::Kind::BookExport, open.slot, open.path.clone());
                self.book = Some(open);
            }
            BookOutcome::Shelf(slot) => {
                self.shelf = slot;
                self.book_request(book_window::BookRef { slot, path: Vec::new(), names: Vec::new() });
                self.book = Some(open);
            }
            BookOutcome::Back => match open.parent_ref() {
                Some(back) => {
                    self.book_request(back);
                    self.book = Some(open);
                }
                None => self.book_closed(),
            },
        }
    }

    /// The blueprint library key (B by default): the library opens at the shelf last shown, or closes when it is open. It
    /// works from the world and from the character's, a chest's, a blueprint's, a planner's and a book's window, and not
    /// while a dialog, a picker or a field has the keyboard, nor with the map or the equipment window open. True when
    /// the key was the library's.
    fn library_key(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        if !pressed || !self.keybinds.pressed(Control::BlueprintLibrary, input, mods) {
            return false;
        }
        let busy = self.request.is_some()
            || self.group.is_some()
            || self.picker.is_some()
            || self.string.is_some()
            || self.dialog_typing()
            || self.controls.map
            || self.equipment_grid().is_some();
        if busy || !self.window_shown() {
            return false;
        }
        if self.book.as_ref().is_some_and(book_window::Open::in_library) {
            self.book_closed();
            return true;
        }
        // An open blueprint window closes as Escape closes it: a new blueprint is let go, and a window that asks about
        // its changes stays.
        if let Some(mut open) = self.blueprint.take() {
            let outcome = open.escape();
            self.blueprint_outcome(open, outcome, true);
            if self.blueprint.is_some() {
                return true;
            }
        }
        self.open_library();
        true
    }

    /// Asks for the library at the shelf last shown, as a book from the inventory opens (see `book_show`). Nothing the
    /// window came back from is kept, so that nothing leads back to a book of the inventory.
    fn open_library(&mut self) {
        self.book_back = None;
        self.book_request(book_window::BookRef { slot: self.shelf, path: Vec::new(), names: Vec::new() });
    }

    /// A right click on a page: its own window opens, for a blueprint, a planner or a book (with the path of the page). The
    /// book window goes meanwhile, and the page's window goes back to this book when it closes (see `page_back`). A page
    /// that is no planner opens nothing.
    fn book_open_page(&mut self, open: book_window::Open, path: Vec<u32>, item: &str) {
        let kind = self.game.as_ref().and_then(|g| g.planner_kind(&ItemId::normal(item)));
        let slot = open.slot;
        let back = open.book_ref();
        // The library shows only its books' windows: a blueprint or a planner of it opens nothing.
        if open.in_library() && kind != Some(PlannerKind::Book) {
            self.book = Some(open);
            return;
        }
        match kind {
            Some(PlannerKind::Blueprint) => {
                self.book_back = Some(back);
                self.blueprint_request_at(slot, path);
            }
            Some(PlannerKind::Deconstruction | PlannerKind::Upgrade) => {
                self.book_back = Some(back);
                self.planner_request_at(slot, item.to_string(), path);
            }
            Some(PlannerKind::Book) => {
                let names = open.child_names();
                self.book_back = Some(back);
                self.book_request(book_window::BookRef { slot, path, names });
            }
            None => self.book = Some(open),
        }
    }

    /// Opens the signal picker for the book dialog's icon `index`, with the icon's signal chosen.
    fn book_icon_picker(&mut self, index: u32) {
        let Some(edit) = self.book.as_ref().and_then(|open| open.edit.as_ref()) else { return };
        let chosen =
            edit.icons.iter().find(|i| i.index == index).map(|i| unleashed_assets::gui::signal_key(&i.kind, &i.name));
        let items = &self.picker_items[picker::Source::Signals.index()];
        self.picker = Some(picker::Open::new(picker::Source::Signals, 0, index, chosen.as_deref(), items));
    }

    /// Sets the book dialog's icon `index` to the signal `key` (`kind/NAME`).
    fn book_set_icon(&mut self, index: u32, key: &str) {
        let Some((kind, name)) = unleashed_assets::gui::signal_parts(key) else { return };
        let icon = BlueprintIcon { index, kind: kind.into(), name: name.into(), quality: "normal".into() };
        if let Some(open) = self.book.as_mut() {
            open.set_icon(index, Some(icon));
        }
    }

    /// The notice for a thing no place of the book takes: "Only Blueprints can be inserted here, not Iron plate." (the
    /// locale's words, with the hand's item's name).
    fn book_refused(&mut self) {
        let text = self
            .game
            .as_ref()
            .and_then(|g| {
                let words = g.words()?;
                let item = g.hand.item.as_ref().map_or_else(String::new, |item| words.item(item.name()).to_string());
                let kinds = words.ui("gui-blueprint-book", "blueprints");
                let text = words.ui("inventory-restriction", "cant-insert-into-restricted-slot");
                Some(text.replace("__1__", kinds).replace("__2__", &item))
            })
            .unwrap_or_default();
        self.notice = Some(ui::Notice::new(text, (self.cursor.x, self.cursor.y), Instant::now()));
    }

    /// The tooltip of the book window's part under the mouse: its picker's cell while the picker is open, else the window's
    /// own (see `book_window::Open::tip_subject`), over the part's rectangle (a main slot as the character's window shows it).
    fn book_target(&self, mouse: (f64, f64)) -> Option<tooltip::Target> {
        if self.picker.is_some() {
            return self.picker_target(mouse);
        }
        let open = self.book.as_ref()?;
        let game = self.game.as_ref()?;
        let words = game.words()?;
        let (size, scale) = self.screen_scale()?;
        let hit = open.hit(mouse, size, scale)?;
        let main = matches!(hit, book_window::Hit::Main(_));
        // As in the character's window, the slots have no box while the hand holds something.
        if main && game.hand.item.is_some() {
            return None;
        }
        let subject = open.tip_subject(hit, words, &game.world.main_slots)?;
        let rect = open.hit_rect(hit, size, scale)?;
        let place = open.window(size, scale);
        let shift = if main { 0.0 } else { tooltip::SLOT_SHIFT * scale };
        Some(tooltip::Target { subject, anchor: blueprint_window::to_screen(place, rect), shift })
    }

    /// Whether a dialog (the "Set request" or the group one) is open.
    fn dialog_open(&self) -> bool {
        self.request.is_some()
            || self.group.is_some()
            || self.blueprint.is_some()
            || self.planner.is_some()
            || self.book.is_some()
            || self.string.is_some()
    }

    /// Whether an open dialog has a field the keyboard is in, so that typed text goes to it.
    fn dialog_typing(&self) -> bool {
        self.request.as_ref().is_some_and(|r| r.focus.is_some())
            || self.group.as_ref().is_some_and(|g| g.focus.is_some())
            || self.blueprint.as_ref().is_some_and(|b| b.typing())
            || self.planner.as_ref().is_some_and(|p| p.typing())
            || self.book_typing()
            || self.string.as_ref().is_some_and(|open| open.kind.editable())
    }

    /// The open dialogs' share of a mouse button, wheel or key (see [`dialog_route`]). While a dialog is open it has the
    /// presses, the wheel and the keys. A release of a press the dialog took ends here too, so it never acts on what lies
    /// behind. True when the dialog took the input.
    fn dialog_input(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        let mouse = matches!(input, Input::Mouse(_));
        let taken = !pressed && mouse && release_taken(&mut self.dialog_held, &mut self.chest_held, &input);
        match dialog_route(self.dialog_open(), input, pressed, taken) {
            DialogRoute::Window => false,
            DialogRoute::Drop => {
                if let Some(open) = self.request.as_mut() {
                    open.release();
                }
                true
            }
            DialogRoute::Dialog => {
                if mouse {
                    self.dialog_held.press(input);
                }
                self.dialog_take(input, mods);
                true
            }
        }
    }

    /// Does an input the open dialogs take: a press (a click outside a dialog closes it), a wheel turn over the list, or
    /// a key. Escape closes; Return, and the open-character key for the "Set request", confirm. Backspace is `dialog_typed`'s.
    fn dialog_take(&mut self, input: Input, mods: Mods) {
        // The string window lies over the others, so it is asked first.
        if self.string.is_some() {
            self.string_take(input, mods);
            return;
        }
        // The blueprint window is asked next; its signal picker has everything while it is open.
        if self.blueprint.is_some() {
            self.blueprint_take(input, mods);
            return;
        }
        if self.planner.is_some() {
            self.planner_take(input, mods);
            return;
        }
        if self.book.is_some() {
            self.book_take(input, mods);
            return;
        }
        match input {
            Input::Mouse(button) => {
                if self.request.is_some() {
                    self.request_press(button);
                } else {
                    self.group_press(button);
                }
            }
            Input::WheelUp | Input::WheelDown => {
                let steps = request::notch(input == Input::WheelDown);
                let point = (self.cursor.x, self.cursor.y);
                if let Some(mut open) = self.request.take() {
                    if let Some(geometry) = self.request_geometry(&open) {
                        let items = &self.picker_items[picker::Source::Items.index()];
                        open.wheel(&geometry, point, steps, items, self.qualities());
                    }
                    self.request = Some(open);
                } else if let Some(mut open) = self.group.take() {
                    let rows = self.force_groups().len() + 1;
                    open.wheel(point, rows, steps);
                    self.group = Some(open);
                }
            }
            // The Alt key is no press a dialog takes (see `dialog_route`).
            Input::Alt => {}
            Input::Key(code) => match code {
                KeyCode::Escape => match self.request.as_mut() {
                    // Escape closes the quality bar's open list first, then the dialog.
                    Some(open) if open.list_open() => open.close_list(),
                    _ => {
                        self.request = None;
                        self.group = None;
                    }
                },
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    if let Some(open) = self.request.take() {
                        let outcome = self.with_request_context(open.section, |ctx| open.enter(ctx));
                        self.request_outcome(open, outcome);
                    } else if let Some(open) = self.group.take() {
                        let outcome = open.confirm();
                        self.group_outcome(open, outcome);
                    }
                }
                _ if self.request.is_some() && self.keybinds.pressed(Control::OpenCharacter, input, mods) => {
                    if let Some(open) = self.request.take() {
                        let outcome = self.with_request_context(open.section, |ctx| open.confirm(ctx));
                        self.request_outcome(open, outcome);
                    }
                }
                _ => {}
            },
        }
    }

    /// Typed text (or a key's text) for an open dialog's field: true when it took it. The keys that are the dialog's own
    /// (E for the "Set request", which confirms) are left to `dialog_input`.
    fn dialog_typed(&mut self, code: Option<KeyCode>, text: Option<&str>) -> bool {
        if !self.dialog_open() {
            return false;
        }
        // The string window takes the keys: an import's text is typed into, an export's is not (its keys go to `string_take`).
        if self.string.is_some() {
            return self.string_typed(code, text);
        }
        // Backspace goes to the field, and a held one repeats, as in the crafting search.
        if code == Some(KeyCode::Backspace) {
            if let Some(open) = self.blueprint.as_mut() {
                open.backspace();
            } else if let Some(open) = self.planner.as_mut() {
                open.backspace();
            } else if let Some(open) = self.book.as_mut() {
                open.backspace();
            } else if let Some(open) = self.request.as_mut() {
                open.backspace();
            } else if let Some(open) = self.group.as_mut() {
                open.backspace();
            }
            return true;
        }
        if let Some(code) = code
            && self.request.is_some()
            && self.keybinds.pressed(Control::OpenCharacter, Input::Key(code), self.mods())
        {
            return false;
        }
        let typed = text_field::typed_chars(text, self.modifiers).unwrap_or("");
        if !typed.chars().any(|c| !c.is_control()) {
            return false;
        }
        // The open-character key is the window's to confirm when no field types: then nothing is typed (its `typed`).
        if let Some(open) = self.blueprint.as_mut() {
            return open.typed(typed);
        }
        if let Some(open) = self.planner.as_mut() {
            return open.typed(typed);
        }
        if let Some(open) = self.book.as_mut() {
            return open.typed(typed);
        }
        if let Some(open) = self.request.as_mut() {
            return open.typed(typed);
        }
        self.group.as_mut().is_some_and(|open| open.typed(typed))
    }

    /// The import window's share of a key press or typed text: Backspace takes the last character, and the typed characters
    /// are added at the end. False for an export, and for a press that types nothing (Escape, Enter, Ctrl + V), which go
    /// on to `string_take`.
    fn string_typed(&mut self, code: Option<KeyCode>, text: Option<&str>) -> bool {
        let Some(mut open) = self.string.take() else { return false };
        let taken = if !open.kind.editable() {
            false
        } else if code == Some(KeyCode::Backspace) {
            open.backspace();
            true
        } else {
            let typed = text_field::typed_chars(text, self.modifiers).unwrap_or("");
            let any = typed.chars().any(|c| !c.is_control());
            if any {
                self.string_add(&mut open, typed);
            }
            any
        };
        self.string = Some(open);
        taken
    }

    /// Drops the dialogs that can't stay: when the window closed or is another vehicle's, or their section is gone. The
    /// conflict message goes when its time is up.
    fn dialogs_frame(&mut self) {
        let screen = self.chest_screen().map(|s| (s.unit, s.logistics.clone()));
        let section_gone = |section: u32| match &screen {
            Some((_, Some(l))) => !l.sections.iter().any(|s| s.index == section),
            _ => true,
        };
        if let Some(open) = self.request.as_ref()
            && (screen.as_ref().is_none_or(|(unit, _)| *unit != open.unit) || section_gone(open.section))
        {
            self.request = None;
        }
        if let Some(open) = self.group.as_ref()
            && (screen.as_ref().is_none_or(|(unit, _)| *unit != open.unit) || section_gone(open.section))
        {
            self.group = None;
        }
        if self.notice.as_ref().is_some_and(|n| !n.shown(Instant::now())) {
            self.notice = None;
        }
    }

    /// The chest window's share of an input, while it is shown. It has the mouse on the whole screen and takes the
    /// wheel, and does nothing with it; a press on its close button closes it. E and Escape close it too. The bar's
    /// presses are the bar's (`bar_input`), and so are their releases. True when the window took it.
    /// The open screen while its chooser is waiting or shown (see [`chooser::waiting`]): the machine window is then
    /// neither drawn nor clickable, and the mouse is the chooser's.
    fn chooser_screen(&self) -> Option<&unleashed_protocol::GuiState> {
        let screen = self.chest_screen()?;
        let kind = self.game.as_ref()?.world.entity_protos.get(&screen.proto).map(|p| p.kind.as_str());
        chooser::waiting(screen, kind).then_some(screen)
    }

    /// Whether the chooser is drawn now (its recipes are in): the open screen is one of [`chooser::shown`].
    fn chooser_is_shown(&self) -> bool {
        let Some(screen) = self.chooser_screen() else { return false };
        let kind = self.game.as_ref().and_then(|g| g.world.entity_protos.get(&screen.proto)).map(|p| p.kind.as_str());
        chooser::shown(screen, kind)
    }

    /// The chooser's window rectangle and scale now, while it is waiting.
    fn chooser_geometry(&self) -> Option<([f64; 4], f64)> {
        self.chooser_screen()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let scale = window.scale_factor();
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), scale),
            scale,
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar();
        let shape = crafting::Shape::full(self.chooser_pages.pages().len());
        Some((chooser::window(renderer.size(), scale, bar_room(renderer.size(), bar), shape), scale))
    }

    /// The chooser's hit at the cursor, while it is shown.
    fn chooser_point(&self) -> Option<chooser::Hit> {
        if !self.cursor_inside || !self.chooser_is_shown() {
            return None;
        }
        let (rect, scale) = self.chooser_geometry()?;
        let shape = crafting::Shape::full(self.chooser_pages.pages().len());
        let grid = chooser::grid(rect, scale, self.chooser_pages.pages(), &self.chooser_panel, shape);
        chooser::hit((self.cursor.x, self.cursor.y), rect, scale, &grid)
    }

    /// The chooser's share of an input, while its screen waits: it has the mouse, and takes the wheel over its grid
    /// (its groups scroll). A press on its close button closes the whole machine window; a press on a tab opens it; a
    /// plain left press on a recipe chooses it (`set_recipe`). Nothing else, and no slot of the window, is clicked.
    /// While the recipes are not in, nothing is drawn and a press does nothing.
    fn chooser_input(&mut self, input: Input) -> bool {
        if let Input::Mouse(_) = input {
            self.chest_held.press(input);
        }
        if !self.chooser_is_shown() {
            return true;
        }
        let point = self.chooser_point();
        match input {
            Input::WheelUp | Input::WheelDown => {
                if let Some(chooser::Hit::Crafting(_) | chooser::Hit::Window) = point {
                    let by = if input == Input::WheelUp { -1 } else { 1 };
                    if let Some(page) = self.chooser_panel.page(self.chooser_pages.pages()) {
                        let rows = self.chooser_pages.pages()[page].rows.len();
                        self.chooser_panel.scroll_by(by, rows, crafting::VISIBLE_ROWS);
                    }
                }
            }
            Input::Mouse(button) => {
                let button = quickbar_button(button);
                // A press inside the chooser with Alt, or with Shift and Ctrl, is taken and does nothing.
                let Some(with) = self.window_modifiers() else { return true };
                match point {
                    Some(chooser::Hit::Close) if button == quickbar::Button::Left => self.close_chest(),
                    Some(chooser::Hit::Crafting(hit)) => {
                        match chooser::click(button, with, hit, &self.chooser_pages, &self.chooser_panel) {
                            chooser::Action::Nothing => {}
                            chooser::Action::Open(group) => self.chooser_panel.open(&group),
                            chooser::Action::Choose(recipe) => {
                                if let (Some(unit), Some(game)) = (self.chest_session.open_unit(), self.game.as_ref()) {
                                    game.send(Command::SetRecipe { unit, recipe: Some(recipe.clone()) });
                                    log::info!("window: machine recipe {recipe} chosen");
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        true
    }

    fn chest_input(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        if !pressed && matches!(input, Input::Mouse(_)) {
            if input == Input::Mouse(MouseButton::Left) {
                // The last place of a slide is sent before the slide ends.
                self.slide_frame();
                self.sliding = None;
                self.target_release();
                self.flush_release();
                self.logistics_release();
            }
            return self.chest_held.release(&input);
        }
        if self.chest_screen().is_none() || !pressed {
            return false;
        }
        // An open picker takes the mouse and the wheel first; its own Escape and open-character close it alone.
        if self.picker.is_some() {
            return self.picker_input(input, mods);
        }
        if matches!(input, Input::WheelUp | Input::WheelDown) && self.logistics_wheel(input == Input::WheelDown) {
            return true;
        }
        if matches!(input, Input::Key(KeyCode::Escape)) || self.keybinds.pressed(Control::OpenCharacter, input, mods) {
            self.close_chest();
            return true;
        }
        if !matches!(input, Input::Mouse(_) | Input::WheelUp | Input::WheelDown) || self.gate_hit().is_some() {
            return false;
        }
        if self.chooser_screen().is_some() {
            return self.chooser_input(input);
        }
        let Input::Mouse(button) = input else { return true };
        self.chest_held.press(input);
        let left = button == MouseButton::Left;
        let plain = matches!(self.window_modifiers(), Some(inventory::Modifiers::None));
        let aim_key = plain && (left || button == MouseButton::Right);
        // A plain left press on a section's pencil opens its group dialog (the pencil is after the name, so it is measured).
        if left
            && plain
            && let Some((index, rect)) = self.pencil_at_cursor()
        {
            self.chest_aiming = false;
            self.open_group(index, rect);
            return true;
        }
        match self.chest_point() {
            Some(chest::Hit::Close) if left => self.close_chest(),
            Some(chest::Hit::Limit) => self.chest_bar(chest::BarTarget::Button, left),
            Some(chest::Hit::Recipe) if left => self.change_recipe(),
            Some(chest::Hit::Equipment) if left => self.equipment_open(),
            // A fluid's cell does nothing with any button or modifier, and leaves an aim as it is.
            Some(chest::Hit::Fluid(_)) => {}
            // While aiming, a plain left or right press on a chest slot sets the limit; Shift and Ctrl clicks are the
            // table's, and leave the aim as it is.
            Some(chest::Hit::Slot { role: Role::Chest, slot }) if self.chest_aiming && aim_key => {
                self.chest_bar(chest::BarTarget::Slot(slot), left);
            }
            // A plain press on any other slot ends the aim, and does its own work.
            Some(chest::Hit::Slot { role, slot }) => {
                if plain {
                    self.chest_aiming = false;
                }
                self.window_slot(button, (role, slot));
            }
            // A setting of the window: what it sends, as the table says (see `settings::press`).
            Some(chest::Hit::Setting(part)) => {
                if plain {
                    self.chest_aiming = false;
                }
                self.setting_click(part, button);
            }
            // A plain left or right press on the vehicle's logistics panel (its trash slots are chest slots, above).
            // With Shift, Ctrl or Alt, or another button, the panel's own parts do nothing.
            Some(chest::Hit::Logistics(hit)) if plain && matches!(button, MouseButton::Left | MouseButton::Right) => {
                self.chest_aiming = false;
                self.logistics_press(hit, left);
            }
            Some(chest::Hit::Logistics(_)) => {}
            // A press elsewhere ends the aim, but a Shift or Ctrl press doesn't.
            _ if plain => self.chest_aiming = false,
            _ => {}
        }
        true
    }

    /// Asks the bridge to open the chest under the cursor, when the open-gui control is pressed with no window open,
    /// the cursor on a container, and the hand doing nothing on a click (so the press is the chest's). The window opens
    /// with the screen the bridge sends back (see `chest::Session`). True when the press asked.
    /// The vehicle whose equipment window is shown: its unit, while its screen is the open window with the character's
    /// window shut. None otherwise.
    fn equipment_active(&self) -> Option<u64> {
        let unit = self.equipment_unit?;
        let open = self.window_shown() && !self.inventory.is_open() && self.chest_session.open_unit() == Some(unit);
        open.then_some(unit)
    }

    /// The grid of the vehicle whose equipment window is shown (see [`App::equipment_active`]), None when the window
    /// is not shown or the vehicle has no grid.
    fn equipment_grid(&self) -> Option<Grid> {
        let unit = self.equipment_active()?;
        self.game.as_ref()?.world.vehicle_grid.clone().filter(|g| g.unit == unit)
    }

    /// The equipment window's geometry now, for `grid` (see [`equipment::Geometry`]). None without a window to size.
    fn equipment_geometry(&self, game: &Game, grid: &Grid) -> Option<equipment::Geometry> {
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let scale = window.scale_factor();
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), scale),
            scale,
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar();
        let lines = equipment_lines(game, grid);
        Some(equipment::Geometry::new(
            renderer.size(),
            scale,
            game.world.main_slots.len() as u32,
            bar_room(renderer.size(), bar),
            grid,
            lines.len(),
            self.equipment_widths.logistics,
        ))
    }

    /// Opens the equipment window of the open vehicle, from its grid button. A stack held from the trunk goes home
    /// first, as at a closing.
    fn equipment_open(&mut self) {
        let Some(unit) = self.chest_session.open_unit() else { return };
        if let Some(game) = self.game.as_mut() {
            chest_stack_home(game, unit);
        }
        self.equipment_unit = Some(unit);
        self.equipment_drag = None;
        let name = self
            .game
            .as_ref()
            .and_then(|game| game.world.screen.as_ref().and_then(|s| game.world.entity_protos.get(&s.proto)))
            .map_or("", |p| p.name.as_str());
        log::info!("window: equipment {name} open");
    }

    /// Forgets the equipment window: its screen closed or changed, or E, Escape or its close button. Logs the close when
    /// it was open. Nothing is sent to the bridge; the screen stays open.
    fn equipment_forget(&mut self) {
        self.equipment_drag = None;
        if self.equipment_unit.take().is_some() {
            log::info!("window: equipment closed");
        }
    }

    /// The equipment window's share of an input, while it is shown. It has the mouse and the wheel over the whole screen
    /// (the wheel does nothing), E and Escape close it and nothing else, and a key Q over a piece takes its item into the
    /// hand. The presses do what [`equipment::click`] and [`App::equipment_work`] say. True when the window took it.
    fn equipment_input(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        let Some(grid) = self.equipment_grid() else { return false };
        let button = match input {
            Input::Mouse(button) => {
                if !pressed {
                    if button == MouseButton::Left {
                        self.equipment_drag = None;
                    }
                    return false;
                }
                // The quickbar and the crafting queue take their presses and wheel notches (see `gate_hit`).
                if self.gate_hit().is_some() {
                    return false;
                }
                Some(button)
            }
            Input::WheelUp | Input::WheelDown => return self.gate_hit().is_none(),
            Input::Key(_) | Input::Alt => None,
        };
        if !pressed {
            return false;
        }
        if matches!(input, Input::Key(KeyCode::Escape)) || self.keybinds.pressed(Control::OpenCharacter, input, mods) {
            self.equipment_forget();
            return true;
        }
        match self.equipment_work(&grid, input, button, mods) {
            Work::Nothing => return button.is_some(),
            Work::Forget => self.equipment_forget(),
            Work::Send(command, log) => {
                if let Some(game) = self.game.as_mut() {
                    game.send(command);
                    game.forget_hand_left();
                }
                log::info!("{log}");
            }
            Work::Put { command, log, item, size, at, left } => {
                if let Some(game) = self.game.as_mut() {
                    game.send(command);
                    game.forget_hand_left();
                }
                log::info!("{log}");
                self.equipment_drag = Some(equipment::Drag {
                    unit: grid.unit,
                    item,
                    size,
                    placed: vec![(at.0, at.1, size.0, size.1)],
                    left,
                });
            }
            Work::TakeHand { command, log, item, slot } => {
                if let Some(game) = self.game.as_mut() {
                    game.send(command);
                    let mut after = game.hand.clone();
                    after.take(Some(item), None);
                    after.stack = Some(hand::HandStack::new(Role::Main, slot, 1));
                    game.hand_pending = Some(hand::Pending::new(after, Instant::now(), true, None));
                    game.forget_hand_left();
                }
                log::info!("{log}");
            }
            Work::Hand(item) => {
                if let Some(game) = self.game.as_mut() {
                    game.hand.take(Some(item), None);
                    game.cancel_hand_wait();
                    game.forget_hand_left();
                }
            }
            Work::Slot { button, slot } => {
                // The press is held for its release, and ends an aim, as a press on a slot does in `chest_input`.
                self.chest_held.press(input);
                self.chest_aiming = false;
                self.window_slot(button, (Role::Main, slot));
            }
        }
        true
    }

    /// What an input does in the equipment window, decided from its state now, with nothing changed. A key does only Q
    /// over a piece with the hand empty; a press does what [`equipment::click`] says, and Shift or Ctrl on a character
    /// slot whose item is equipment puts it (see the brief's table).
    fn equipment_work(&self, grid: &Grid, input: Input, button: Option<MouseButton>, mods: Mods) -> Work {
        let Some(game) = self.game.as_ref() else { return Work::Nothing };
        let Some(gui) = game.gui_db() else { return Work::Nothing };
        let Some(geometry) = self.equipment_geometry(game, grid) else { return Work::Nothing };
        let point = self.cursor_inside.then_some((self.cursor.x, self.cursor.y));
        let hit = point.and_then(|p| geometry.hit(p));
        let unit = grid.unit;
        let main = &game.world.main_slots;
        let Some(button) = button else {
            if game.hand.item.is_some() || !self.keybinds.pressed(Control::ClearCursor, input, mods) {
                return Work::Nothing;
            }
            let Some(equipment::Hit::Cell(i, j)) = hit else { return Work::Nothing };
            let Some(item) = equipment::piece_at(grid, i, j)
                .and_then(|p| Some(ItemId::new(&gui.equipment.get(&p.name)?.item.clone()?, &p.quality)))
            else {
                return Work::Nothing;
            };
            return if count(main, &item) > 0 { Work::Hand(item) } else { Work::Nothing };
        };
        let Some(with) = self.window_modifiers() else { return Work::Nothing };
        if let Some(equipment::Hit::Slot(n)) = hit
            && !matches!(with, inventory::Modifiers::None)
        {
            let item = main.get(n as usize - 1).and_then(|s| s.as_ref()).map(|(item, _)| item.clone());
            let how = match (with, button) {
                (inventory::Modifiers::Shift, MouseButton::Left) => (Amount::Stack, "stack"),
                (inventory::Modifiers::Shift, MouseButton::Right) => (Amount::HalfStack, "half-stack"),
                (inventory::Modifiers::Ctrl, MouseButton::Left) => (Amount::All, "all"),
                (inventory::Modifiers::Ctrl, MouseButton::Right) => (Amount::Half, "half"),
                _ => return Work::Nothing,
            };
            return match item {
                Some(item) if equipment::equipment_of(gui, item.name()).is_some() => Work::Send(
                    Command::EquipPut {
                        unit,
                        slot: n,
                        item: item.name().to_string(),
                        quality: item.quality().map(str::to_string),
                        at: None,
                        how: how.0,
                    },
                    format!("window: equipment put {item} {}", how.1),
                ),
                _ => Work::Nothing,
            };
        }
        // Any other press on a character's slot (no Shift or Ctrl, which the block above has taken) is the slot's.
        if let Some(equipment::Hit::Slot(slot)) = hit {
            return Work::Slot { button, slot };
        }
        let hand_item = game.hand.item.clone();
        let hand = equipment::hand_of(gui, hand_item.as_ref());
        let cells = point.map_or((0.0, 0.0), |p| geometry.cells_under(p));
        let action = equipment::click(&equipment::Press {
            hit,
            button: quickbar_button(button),
            with,
            hand,
            grid,
            cells,
            logistics: grid.logistics == Some(true),
        });
        match action {
            equipment::Action::Nothing => Work::Nothing,
            equipment::Action::Close => Work::Forget,
            equipment::Action::Logistics(on) => Work::Send(
                Command::EquipToggle { unit, on },
                format!("window: equipment logistics {}", if on { "on" } else { "off" }),
            ),
            equipment::Action::Put { at } => {
                let equipment::InHand::Equipment { item, w, h } = hand else { return Work::Nothing };
                // Nothing goes when the hand's item is no longer in the main inventory: the bridge would not find it.
                if hand::count(main, item) == 0 {
                    return Work::Nothing;
                }
                let Some(slot) = hand::command_slot(&game.hand, main, item) else { return Work::Nothing };
                let left = game.hand.shown_stack(main).map_or(0, |s| s.n).saturating_sub(1);
                Work::Put {
                    command: Command::EquipPut {
                        unit,
                        slot,
                        item: item.name().to_string(),
                        quality: item.quality().map(str::to_string),
                        at: Some(at),
                        how: Amount::One,
                    },
                    log: format!("window: equipment put {item} at {},{}", at.0, at.1),
                    item: item.clone(),
                    size: (w, h),
                    at,
                    left,
                }
            }
            equipment::Action::Take { at, how, into_hand: false } => {
                let name = equipment::piece_at(grid, at.0, at.1).map_or_else(String::new, |p| p.name.clone());
                let word = match how {
                    Amount::All => "all",
                    Amount::Half => "half",
                    _ => "one",
                };
                Work::Send(
                    Command::EquipTake { unit, at, to: None, how },
                    format!("window: equipment take {name} {word}"),
                )
            }
            equipment::Action::Take { at, into_hand: true, .. } => {
                if game.hand_pending.is_some() {
                    return Work::Nothing;
                }
                let Some(piece) = equipment::piece_at(grid, at.0, at.1) else { return Work::Nothing };
                let Some(item) = gui.equipment.get(&piece.name).and_then(|l| l.item.clone()) else {
                    return Work::Nothing;
                };
                let item = ItemId::new(&item, &piece.quality);
                // The first empty main slot that no other item is filtered to.
                let free = (1..=main.len() as u32).find(|&slot| {
                    main[slot as usize - 1].is_none()
                        && game.world.main_filters.iter().all(|(f, name)| *f != slot || *name == item)
                });
                match free {
                    Some(slot) => Work::TakeHand {
                        command: Command::EquipTake { unit, at, to: Some(slot), how: Amount::One },
                        log: format!("window: equipment take {} hand", piece.name),
                        item,
                        slot,
                    },
                    None => Work::Nothing,
                }
            }
        }
    }

    /// The drag of puts (see [`equipment::Drag`]): while the left button is held, each new free place under the cursor
    /// gets a put of the hand's equipment, until the hand shows none left. The drag ends when the hand's item changes or
    /// the window goes; a release ends it in [`App::equipment_input`].
    fn equipment_drag_step(&mut self) {
        let Some(drag) = self.equipment_drag.clone() else { return };
        let Some(grid) = self.equipment_grid() else {
            self.equipment_drag = None;
            return;
        };
        let Some(game) = self.game.as_ref() else { return };
        if game.hand.item.as_ref() != Some(&drag.item) || drag.left == 0 {
            self.equipment_drag = None;
            return;
        }
        if game.hand_pending.is_some() || !self.cursor_inside {
            return;
        }
        let Some(geometry) = self.equipment_geometry(game, &grid) else { return };
        let cells = geometry.cells_under((self.cursor.x, self.cursor.y));
        let Some(at) = equipment::drag_place(&grid, cells, drag.size, &drag.placed) else { return };
        if hand::count(&game.world.main_slots, &drag.item) == 0 {
            return;
        }
        let Some(slot) = hand::command_slot(&game.hand, &game.world.main_slots, &drag.item) else { return };
        let command = Command::EquipPut {
            unit: grid.unit,
            slot,
            item: drag.item.name().to_string(),
            quality: drag.item.quality().map(str::to_string),
            at: Some(at),
            how: Amount::One,
        };
        let log = format!("window: equipment put {} at {},{}", drag.item, at.0, at.1);
        if let Some(game) = self.game.as_mut() {
            game.send(command);
            game.forget_hand_left();
        }
        log::info!("{log}");
        if let Some(drag) = self.equipment_drag.as_mut() {
            drag.placed.push((at.0, at.1, drag.size.0, drag.size.1));
            drag.left -= 1;
        }
    }

    /// Sends the change-recipe button of the open machine: a stack of the machine's from the hand goes home first (as
    /// at a closing), then the recipe is cleared. The chooser comes with the next `gui`.
    fn change_recipe(&mut self) {
        let Some(unit) = self.chest_session.open_unit() else { return };
        let Some(game) = self.game.as_mut() else { return };
        chest_stack_home(game, unit);
        game.send(Command::SetRecipe { unit, recipe: None });
    }

    fn open_chest(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        if !pressed || !self.keybinds.pressed(Control::OpenGui, input, mods) {
            return false;
        }
        if self.controls.map || self.inventory.is_open() || self.chest_session.open_unit().is_some() {
            return false;
        }
        if !self.window_shown() {
            return false;
        }
        let Some(game) = self.game.as_mut() else { return false };
        let Some(target) = game.building_target().filter(|t| t.unit != 0) else { return false };
        let kind = game.world.entity_protos.get(&target.proto).map(|p| p.kind.as_str());
        let machine = kind.and_then(Kind::of).is_some();
        if !(matches!(kind, Some("container" | "logistic-container")) || machine) || !game.hand_click_is_nothing() {
            return false;
        }
        game.send(Command::Open { target });
        self.chest_session.press(target.unit, Instant::now());
        self.chest_aiming = false;
        true
    }

    /// Closes the character window. A stack taken from the trash empties the hand: it can't be held outside.
    fn close_window(&mut self) {
        self.inventory.set_open(false);
        let Some(game) = self.game.as_mut() else { return };
        // A click waiting for its slots is dropped: the window that sent it is shut.
        game.cancel_hand_wait();
        if game.hand.stack.is_some_and(|s| s.role == Role::Trash) {
            let before = game.hand.clone();
            game.hand.clear();
            if let Some(line) = hand_line(&before, &game.hand, &game.world.main_slots) {
                log::info!("{line}");
            }
        }
    }

    /// Whether the cursor is on the interface (the bar or the window), which takes the mouse then.
    fn interface_hit(&self) -> bool {
        self.cursor_inside && self.interface_point()
    }

    /// E opens the character window where it can be seen, and closes it anywhere; Escape closes it. True when the key
    /// was the window's (nothing else does with these keys then). Keys on release are never the window's.
    fn inventory_keys(&mut self, input: Input, pressed: bool, mods: Mods) -> bool {
        if !pressed || self.opts.spectate || self.opts.offscreen.is_some() {
            return false;
        }
        if self.inventory.is_open() && matches!(input, Input::Key(KeyCode::Escape)) {
            // Escape closes the search first; the window only when there is none.
            if self.inventory.searching() {
                self.inventory.search_close();
            } else {
                self.close_window();
            }
            return true;
        }
        if self.inventory.is_open() && self.keybinds.pressed(Control::FocusSearch, input, mods) {
            self.focus_search();
            return true;
        }
        if self.keybinds.pressed(Control::OpenCharacter, input, mods) {
            if self.inventory.is_open() {
                self.close_window();
            } else if self.window_shown() {
                // A chest press still waiting for its screen is dropped, so that no chest window opens with it.
                self.drop_chest_press();
                self.inventory.set_open(true);
            }
            return true;
        }
        false
    }

    /// The character window's share of a mouse button or wheel input. While it is open it has the mouse on the whole
    /// screen: a press on its close button closes it, a press on a slot is a click there, and any other press does
    /// nothing. The bar's presses are the bar's (`bar_input`), and so are their releases. True when the window took it.
    fn window_input(&mut self, input: Input, pressed: bool) -> bool {
        if !matches!(input, Input::Mouse(_) | Input::WheelUp | Input::WheelDown) {
            return false;
        }
        if !pressed {
            return self.inventory_held.release(&input);
        }
        // A mouse press but one on the search field ends the typing, also one on the bar or the queue.
        if ends_typing(input, matches!(self.window_hit(), Some(inventory::Hit::Field))) {
            self.inventory.search_set_typing(false);
        }
        // The bar takes its own presses, also with the window open.
        if self.gate_hit().is_some() {
            return false;
        }
        let hit = self.window_hit();
        let Input::Mouse(button) = input else {
            // A wheel notch over the recipe grid scrolls it; over the rest of the window it does nothing there.
            // Elsewhere it still zooms.
            if hit.is_some() {
                self.scroll_crafting(matches!(input, Input::WheelUp));
            }
            return hit.is_some();
        };
        if hit.is_none() && !self.character_covers() {
            return false;
        }
        // A press is remembered, so that its release is the window's too.
        self.inventory_held.press(input);
        match hit {
            Some(inventory::Hit::Close) if button == MouseButton::Left => self.close_window(),
            Some(inventory::Hit::Search) if button == MouseButton::Left => self.toggle_search(),
            Some(inventory::Hit::Field) => self.focus_search(),
            Some(inventory::Hit::Slot { role, slot }) => self.window_slot(button, (role, slot)),
            Some(inventory::Hit::Crafting(hit)) => self.crafting_press(button, hit),
            _ => {}
        }
        true
    }

    /// Lets go of the controls and the camera's keys, as typing starts (the held buttons and modifiers stay).
    fn release_for_typing(&mut self) {
        self.controls.release_all();
        self.camera.keys = PanKeys::default();
    }

    /// Opens the search, or puts the keyboard in its field when it is open. Typing starts only when it wasn't.
    fn focus_search(&mut self) {
        if !self.inventory.search_typing() {
            self.release_for_typing();
        }
        self.inventory.search_open();
    }

    /// The search button: opens the search when it is shut, closes it when it is open.
    fn toggle_search(&mut self) {
        if self.inventory.searching() {
            self.inventory.search_close();
        } else {
            self.focus_search();
        }
    }

    /// Sets the search text, and logs it with how many recipes it finds (by their names in the language).
    fn set_search_text(&mut self, text: String) {
        if text == self.inventory.search_text() {
            return;
        }
        let no_words = unleashed_assets::Words::default();
        let found = self.game.as_ref().map_or(0, |game| {
            let words = game.words().unwrap_or(&no_words);
            let needle = text.to_lowercase();
            game.world.recipes.iter().filter(|r| words.recipe(&r.name).to_lowercase().contains(&needle)).count()
        });
        log::info!("search: \"{text}\": {found} found");
        self.inventory.search_set_text(text);
    }

    /// The search field's share of a key press (`code`, or none for a script's typed text): while the keyboard is in
    /// the field, the press goes there (true), so that no control acts. F11, F10 and Ctrl + Q keep working, and the
    /// focus-search key does nothing. Escape closes the search, Backspace takes the last character off, and the other
    /// presses add their `text` (the control characters aren't added), up to the most a search takes.
    fn typed(&mut self, code: Option<KeyCode>, text: Option<&str>) -> bool {
        if self.dialog_typed(code, text) {
            return true;
        }
        // The other keys of an open string window are its own too (`string_take`), not the search's below it.
        if self.string.is_some() || !self.character_covers() || !self.inventory.search_typing() {
            return false;
        }
        if let Some(code) = code {
            match code {
                KeyCode::F11 | KeyCode::F10 => return false,
                KeyCode::KeyQ if self.modifiers.control_key() => return false,
                _ => {}
            }
            if self.keybinds.pressed(Control::FocusSearch, Input::Key(code), self.mods()) {
                return true;
            }
        }
        match code {
            Some(KeyCode::Escape) => self.inventory.search_close(),
            Some(KeyCode::Backspace) => {
                let mut next = self.inventory.search_text().to_string();
                next.pop();
                self.set_search_text(next);
            }
            _ => {
                let next = text_field::with_typed(
                    self.inventory.search_text(),
                    text_field::typed_chars(text, self.modifiers).unwrap_or(""),
                );
                self.set_search_text(next);
            }
        }
        true
    }

    /// The Shift and Ctrl keys as a click's modifier: None when neither or Shift or Ctrl alone is held. Alt, or
    /// both, makes no click at all.
    fn window_modifiers(&self) -> Option<inventory::Modifiers> {
        let mods = self.mods();
        match (mods.shift, mods.control, mods.alt) {
            (false, false, false) => Some(inventory::Modifiers::None),
            (true, false, false) => Some(inventory::Modifiers::Shift),
            (false, true, false) => Some(inventory::Modifiers::Ctrl),
            _ => None,
        }
    }

    /// Scrolls the crafting panel's recipe grid one row up (`up`) or down, when the cursor is over the grid's recess
    /// and the open page has more rows than fit.
    fn scroll_crafting(&mut self, up: bool) {
        let Some(layout) = self.window_layout() else { return };
        let grid = self.crafting_grid(&layout);
        if !grid.over_recess((self.cursor.x, self.cursor.y)) {
            return;
        }
        let pages = self.inventory.crafting_pages();
        let Some(page) = self.inventory.crafting().page(pages) else { return };
        let by = if up { -1 } else { 1 };
        let rows = pages[page].rows.len();
        self.inventory.crafting_mut().scroll_by(by, rows, crafting::VISIBLE_ROWS);
    }

    /// A press on the crafting panel. A tab opens its group (left button only). A recipe's cell makes the recipe as the
    /// click table says (`crafting::click`), unless nothing can be made of it: `Craft` is sent, and the hand and the
    /// slots stay as they are until the bridge's answers.
    fn crafting_press(&mut self, button: MouseButton, hit: crafting::Hit) {
        let button = quickbar_button(button);
        let Some(with) = self.window_modifiers() else { return };
        let Some(game) = self.game.as_ref() else { return };
        let pages = self.inventory.crafting_pages();
        match hit {
            crafting::Hit::Tab(n) => {
                if button != quickbar::Button::Left {
                    return;
                }
                let Some(page) = pages.get(n) else { return };
                let group = page.group.clone();
                log::info!("crafting: tab {group}");
                self.inventory.crafting_mut().open(&group);
            }
            crafting::Hit::Recipe { row, col } => {
                let index = self.inventory.crafting().page(pages).and_then(|i| pages[i].rows.get(row)?.get(col));
                let Some(recipe) = index.and_then(|&i| game.world.recipes.get(i)) else { return };
                let name = recipe.name.clone();
                let can = game.world.craftable.get(&name).copied().unwrap_or(0);
                let Some(n) = crafting::click(button, with, can) else { return };
                let press = crafting::press_name(button, with);
                if can == 0 {
                    log::info!("crafting: {press} on {name}, nothing to make it from");
                    return;
                }
                log::info!("crafting: {press} on {name}, craft {n}");
                if let Some(game) = self.game.as_mut() {
                    game.send(Command::Craft { recipe: name, n });
                }
            }
        }
    }

    /// A press on a slot of the character window: the click table (`inventory::click`) with the button, and Shift or
    /// Ctrl held. A click that sends a command leaves the hand as it is until the bridge's `slots` come (or for a
    /// second, then not at all); a click that sends nothing changes the hand at once, and ends such a wait.
    fn window_slot(&mut self, button: MouseButton, at: (Role, u32)) {
        let button = quickbar_button(button);
        let Some(with) = self.window_modifiers() else { return };
        // A right click with an empty hand on a blueprint in the main inventory asks for its window instead.
        if button == quickbar::Button::Right && with == inventory::Modifiers::None && at.0 == Role::Main {
            let slot = at.1;
            if self.blueprint_slot_click(slot) {
                return;
            }
        }
        // A left click on an empty main slot puts a kept library stack there, as a page taken out of a book is (see
        // `library_to_slot`).
        if button == quickbar::Button::Left
            && with == inventory::Modifiers::None
            && at.0 == Role::Main
            && self.library_to_slot(at.1)
        {
            return;
        }
        // The open chest's screen, while its window is shown: its slots, its unit and its limit.
        let chest = self.chest_screen();
        let chest_list: Vec<Slot> = match (chest, self.game.as_ref()) {
            (Some(_), Some(game)) => game.world.screen_slots.clone(),
            _ => Vec::new(),
        };
        let chest_parts = chest.map(Parts::of).unwrap_or_default();
        // A machine's places say what they take; a chest's take anything.
        let accepts: Option<Vec<Accept>> = match (chest, self.game.as_ref()) {
            (Some(screen), Some(game)) => {
                machine_rows(game, screen, 0.0, &self.setting_widths).map(|m| m.accepts(&chest_parts))
            }
            _ => None,
        };
        let click = {
            let Some(game) = self.game.as_ref() else { return };
            let Some(gui) = game.gui_db() else { return };
            let view = inventory::SlotsView {
                main: &game.world.main_slots,
                trash: &game.world.trash_slots,
                filters: &game.world.main_filters,
                stack_sizes: &gui.stack_sizes,
                modules: &gui.modules,
                chest: &chest_list,
                unit: chest.map(|screen| screen.unit),
                accepts: accepts.as_deref(),
            };
            inventory::click(button, with, &game.hand, at, &view)
        };
        let chest_now = chest_list.clone();
        let Some(click) = click else { return };
        let Some(game) = self.game.as_mut() else { return };
        // The clicks that send a command wait while the bridge answers the last one.
        if click.send.is_some() && game.hand_pending.is_some() {
            return;
        }
        if click.send.is_none() && click.after == inventory::HandAfter::Same {
            return;
        }
        log::info!("{}", inventory::click_line(at, button, with, &click));
        let before = game.hand.clone();
        let then = click.then;
        match click.send {
            Some(command) => {
                let mut after = game.hand.clone();
                inventory::apply(&mut after, &click.after);
                // The answers the hand waits for: the character's slots when a part of them moves, and the chest's list
                // when the chest does (as it was when the command went).
                // A second command (a module swap) is judged in place of the first, and a put from the character into a
                // machine waits for the slots only: what was put may be used up before the next `gui`.
                let judged = then.as_ref().unwrap_or(&command);
                let (need_slots, _) = inventory::touches(judged);
                // A module swap's second command names the item it puts in, which the machine's list must show.
                let want = then.as_ref().and_then(|_| game.hand.item.clone());
                let waits = inventory::waits_on_chest(judged, accepts.is_some(), want.is_some());
                let chest_before = waits.then_some(chest_now);
                let named = inventory::chest_slot_of(judged);
                game.send(chest_parts.wire(command));
                if let Some(then) = then {
                    game.send(chest_parts.wire(then));
                }
                // What a fast transfer left is out of date once the window moves some of it.
                game.forget_hand_left();
                game.hand_pending = Some(
                    hand::Pending::new(after, Instant::now(), need_slots, chest_before).naming(named).wanting(want),
                );
            }
            None => {
                game.hand_pending = None;
                inventory::apply(&mut game.hand, &click.after);
                // A take is the window's own look at the slots: its counts are taken now, and a fast transfer's
                // count is forgotten, as the stack now is another one.
                game.hand_counts_taken();
                game.forget_hand_left();
            }
        }
        // As the bar's clicks do: the count a fast transfer left is forgotten once the hand's item changes.
        if before.item != game.hand.item {
            game.forget_hand_left();
        }
    }

    /// The gate's hit under the cursor, while the bar or the queue is shown: the cursor is in the window and over one of
    /// their slots.
    fn gate_hit(&self) -> Option<GateHit> {
        if !self.cursor_inside {
            return None;
        }
        self.gate_point()
    }

    /// The gate's hit at the last cursor point, whether or not the cursor is still in the window: a held action keeps
    /// waiting while the mouse is on the queue or the bar, even if it has left the window from there (`self.cursor`
    /// keeps its last point). Hover uses `gate_hit`. The queue's slots come first.
    fn gate_point(&self) -> Option<GateHit> {
        if let Some(n) = self.queue_point() {
            return Some(GateHit::Queue(n));
        }
        if let Some(hit) = self.shortcut_point() {
            return Some(GateHit::Shortcut(hit));
        }
        if self.minimap_point() {
            return Some(GateHit::Minimap);
        }
        if let Some(hit) = self.bar_point() {
            return Some(GateHit::Bar(hit));
        }
        self.map_window_point().map(GateHit::Window)
    }

    /// The quickbar's hit at the last cursor point, while the bar is shown: the character plays and lives (not in
    /// --spectate), and the interface's styles are read.
    fn bar_point(&self) -> Option<quickbar::Hit> {
        if !self.bar_shown() {
            return None;
        }
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let layout = quickbar_layout(
            self.bars_size(renderer.size(), window.scale_factor()),
            window.scale_factor(),
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        );
        layout.hit((self.cursor.x, self.cursor.y))
    }

    /// Whether the crafting queue is shown: the bar is, and the queue has an entry.
    fn queue_visible(&self) -> bool {
        self.game.as_ref().is_some_and(|game| {
            !self.opts.spectate
                && game.playing
                && game.world.dead.is_none()
                && game.gui_db().is_some()
                && !game.world.craft_queue.is_empty()
        })
    }

    /// The queue's layout now: its entries, beside the quickbar's left edge.
    fn queue_layout(&self) -> Option<craft_queue::Layout> {
        let game = self.game.as_ref()?;
        let renderer = self.renderer.as_ref()?;
        let window = self.window.as_ref()?;
        let bar = quickbar_layout(
            self.bars_size(renderer.size(), window.scale_factor()),
            window.scale_factor(),
            self.opts.quickbar_rows,
            self.shortcuts.len(),
        )
        .bar();
        let bars = self.bars_size(renderer.size(), window.scale_factor());
        Some(craft_queue::Layout::new(bars, window.scale_factor(), bar[0], game.world.craft_queue.len()))
    }

    /// The queue's slot under the cursor, while the queue is shown.
    fn queue_point(&self) -> Option<usize> {
        if !self.queue_visible() {
            return None;
        }
        self.queue_layout()?.hit((self.cursor.x, self.cursor.y))
    }

    /// A press on a queue slot: the click table (`crafting::click`) takes that many off the entry, at most what it has,
    /// and sends `CancelCraft` for the entry's index. Other presses do nothing.
    fn queue_press(&mut self, button: quickbar::Button, n: usize) {
        let Some(with) = self.window_modifiers() else { return };
        let Some(game) = self.game.as_ref() else { return };
        let Some(entry) = game.world.craft_queue.get(n).cloned() else { return };
        let Some(take) = crafting::click(button, with, entry.count).map(|take| take.min(entry.count)) else { return };
        if take == 0 {
            return;
        }
        let press = crafting::press_name(button, with);
        log::info!("queue: {press} on {} ({}), cancel {take}", entry.index, entry.recipe);
        if let Some(game) = self.game.as_mut() {
            game.send(Command::CancelCraft { i: entry.index, n: take });
        }
    }

    /// Puts the script's mouse over the queue's slot `slot` (from 1), at the slot's centre. Does nothing, with an error in
    /// the log, while the queue is not shown or has no such entry.
    fn script_queue(&mut self, slot: u32) {
        let entries = self.game.as_ref().map_or(0, |game| game.world.craft_queue.len());
        if !self.queue_visible() || slot as usize > entries {
            log::info!("script: error: there is no crafting queue entry {slot} under the mouse");
            return;
        }
        let Some(layout) = self.queue_layout() else { return };
        let [x, y, w, h] = layout.slot(slot as usize - 1);
        self.script_mouse = None;
        self.cursor = DVec2::new(x + w / 2.0, y + h / 2.0);
        self.cursor_inside = true;
    }

    /// The quickbar slot under the cursor, when the cursor is over a slot of the shown bar: its number (1 to 100),
    /// its item (None when empty) and how many of the item the main inventory holds.
    fn bar_slot(&self) -> Option<(u32, Option<ItemId>, u32)> {
        let GateHit::Bar(quickbar::Hit::Slot { row, col }) = self.gate_hit()? else { return None };
        let game = self.game.as_ref()?;
        let index = quickbar::slot_index(&game.world.quickbar_pages, row, col);
        let item = game.world.quickbar.get(index).cloned().flatten();
        let count = item.as_ref().map_or(0, |item| hand::count(&game.world.main_slots, item));
        Some((index as u32 + 1, item, count))
    }

    /// The bar's share of a mouse button or wheel input. A press over the bar is the bar's (a click on a slot, or
    /// nothing), and so is the release of a button it took, wherever the cursor is then. True when the bar took it.
    fn bar_input(&mut self, input: Input, pressed: bool) -> bool {
        if !matches!(input, Input::Mouse(_) | Input::WheelUp | Input::WheelDown) {
            return false;
        }
        if !pressed {
            return self.bar_held.release(&input);
        }
        let Some(hit) = self.gate_hit() else { return false };
        // A wheel notch is never let go, so only a button is remembered.
        if let Input::Mouse(_) = input {
            self.bar_held.press(input);
        }
        let button = match input {
            Input::Mouse(MouseButton::Left) => quickbar::Button::Left,
            Input::Mouse(MouseButton::Right) => quickbar::Button::Right,
            Input::Mouse(MouseButton::Middle) => quickbar::Button::Middle,
            _ => quickbar::Button::Other,
        };
        if let GateHit::Queue(n) = hit {
            self.queue_press(button, n);
            return true;
        }
        let mods = self.mods();
        // The shortcut bar's frame takes its presses too, and does nothing with them.
        if let GateHit::Shortcut(hit) = hit {
            if let shortcut_bar::Hit::Button(n) = hit {
                self.shortcut_press(n, input, button, mods);
            }
            return true;
        }
        // The map's window takes the presses and the wheel on its frame: only its buttons and switches do anything.
        if let GateHit::Window(hit) = hit {
            if let Input::Mouse(MouseButton::Left) = input {
                self.map_window_press(hit);
            }
            return true;
        }
        // The minimap: a left click opens or closes the map, as the map key does. Shift + wheel zooms the minimap, and a
        // plain wheel goes on to the world's zoom.
        if let GateHit::Minimap = hit {
            match input {
                Input::Mouse(MouseButton::Left) => self.set_map(!self.controls.map),
                Input::WheelUp | Input::WheelDown => {
                    match minimap::wheel(self.minimap_notch, input == Input::WheelUp, mods.shift) {
                        Some(notch) => self.minimap_notch = notch,
                        None => return false,
                    }
                }
                _ => {}
            }
            return true;
        }
        let modified = mods.shift || mods.control || mods.alt;
        if let Some((slot, item, count)) = self.bar_slot()
            && let Some(game) = self.game.as_mut()
        {
            let target = quickbar::Target { slot, item: item.as_ref(), count };
            // The item the hand's source slot holds now (the game window may have changed it since).
            let from_now = game.hand.from_slot.and_then(|s| game.world.quickbar.get(s as usize - 1).cloned().flatten());
            let actions = quickbar::click(
                button,
                modified,
                game.hand.item.as_ref(),
                game.hand.from_slot,
                from_now.as_ref(),
                target,
            );
            let before = game.hand.clone();
            game.apply_bar(&actions);
            // As the keys do: the count a fast transfer left is forgotten once the hand's item changes.
            if before.item != game.hand.item {
                game.forget_hand_left();
            }
            if let Some(line) = hand_line(&before, &game.hand, &game.world.main_slots) {
                log::info!("{line}");
            }
        }
        true
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && self.error.is_none()
            && let Err(e) = self.init(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            // With a script, the window's own modifiers, pointer and focus don't disturb it.
            WindowEvent::ModifiersChanged(m) if self.script.is_none() => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    // A press (a repeat too) goes to the search field first, while the keyboard is in it.
                    let typed = event.state == ElementState::Pressed && self.typed(Some(code), event.text.as_deref());
                    if !typed && !event.repeat {
                        self.synthetic_key = is_synthetic;
                        self.key(code, event.state == ElementState::Pressed, event_loop);
                        self.synthetic_key = false;
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } if self.script.is_none() => {
                let p = DVec2::new(position.x, position.y);
                if self.dragging {
                    self.camera.drag(p - self.cursor);
                }
                self.cursor = p;
                self.cursor_inside = true;
                // A held handle of the "Set request" dialog follows the mouse.
                if self.request.as_ref().is_some_and(|r| r.drag.is_some()) {
                    self.request_drag();
                }
            }
            WindowEvent::CursorEntered { .. } if self.script.is_none() => self.cursor_inside = true,
            WindowEvent::CursorLeft { .. } if self.script.is_none() => self.cursor_inside = false,
            WindowEvent::MouseInput { state, button, .. } => self.mouse_button(button, state == ElementState::Pressed),
            // A script holds its controls whatever the compositor's focus does.
            WindowEvent::Focused(false) if self.script.is_some() => {}
            WindowEvent::Focused(false) => {
                self.alt_key.disarm();
                self.controls.release_all();
                self.camera.keys = PanKeys::default();
                self.dragging = false;
                self.equipment_drag = None;
                self.logistics_drag = None;
                // The area tools' drag and paste go with the focus, and the shortcuts' keys with their releases.
                if let Some(game) = self.game.as_mut() {
                    game.area.drag = None;
                    game.area.pasting = None;
                }
                self.area_keys.clear();
                self.modifiers = ModifiersState::empty();
                // The bar and the window forget the buttons they took: their releases may never come.
                self.bar_held.forget();
                self.inventory_held.forget();
                self.chest_held.forget();
                self.dialog_held.forget();
                if let Some(open) = self.request.as_mut() {
                    open.release();
                }
                self.sliding = None;
                self.target_press = None;
                self.flush_press = None;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // A wheel's notch is one step (at least one, for a fraction of one); a touchpad's pixels
                // add up and zoom a step each 50.
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        let y = y as f64;
                        y.signum() * y.abs().round().max(if y != 0.0 { 1.0 } else { 0.0 })
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        self.scroll += p.y / 50.0;
                        let whole = self.scroll.trunc();
                        self.scroll -= whole;
                        whole
                    }
                };
                let input = if steps > 0.0 { Input::WheelUp } else { Input::WheelDown };
                for _ in 0..steps.abs() as u32 {
                    self.input(input, true);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.error = Some(e);
                    event_loop.exit();
                } else if self.script_exit || self.exit_due(Instant::now()) {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

/// What a `tip:` line names: the kind and the name in the data (`item iron-plate`), or `none`.
fn tip_name(subject: Option<&tooltip::Subject>) -> String {
    match subject {
        Some(tooltip::Subject::Item(name)) => format!("item {name}"),
        Some(tooltip::Subject::Recipe(name)) => format!("recipe {name}"),
        Some(tooltip::Subject::Group(name)) => format!("group {name}"),
        Some(tooltip::Subject::Request { item, .. }) => format!("request {item}"),
        Some(tooltip::Subject::Shortcut { name, .. }) => format!("shortcut {name}"),
        Some(tooltip::Subject::Minimap { .. }) => "minimap".to_string(),
        Some(tooltip::Subject::MapWindow { hit, .. }) => format!("map {hit:?}"),
        Some(tooltip::Subject::Text(text)) => format!("text {text}"),
        Some(tooltip::Subject::Title(text)) => format!("title {text}"),
        None => "none".to_string(),
    }
}

/// Whether a press ends the typing in the search field: a mouse press that isn't on the field. A wheel turn doesn't.
fn ends_typing(input: Input, on_field: bool) -> bool {
    matches!(input, Input::Mouse(_)) && !on_field
}

/// Whether the character window can be seen in `game`: the character plays and lives, the interface's styles are read,
/// and the run is not --spectate or offscreen.
fn window_can_show(game: &Game, spectate: bool, offscreen: bool) -> bool {
    !spectate && !offscreen && game.playing && game.world.dead.is_none() && game.gui_db().is_some()
}

/// Whether a press of `code` is one the window takes for itself before the keybinds (F10 and F11). `key` returns for
/// these before `input`, so Alt mode must hear them first, as any other key.
fn is_window_key(code: KeyCode, pressed: bool) -> bool {
    pressed && matches!(code, KeyCode::F10 | KeyCode::F11)
}

/// The log line for a change to the hand: its item (with how many the inventory holds) or its flip,
/// None when neither changed.
fn hand_line(before: &Hand, after: &Hand, slots: &[Slot]) -> Option<String> {
    if before.item != after.item {
        return Some(match &after.item {
            Some(item) => format!("hand: {item} ({} in the inventory)", count(slots, item)),
            None => "hand: empty".to_string(),
        });
    }
    if before.mirror != after.mirror {
        return Some(if after.mirror { "hand: flipped" } else { "hand: unflipped" }.to_string());
    }
    None
}

/// The command for a flip key: nothing when the hand took it (`hand_took`, it holds an item), else a flip of
/// the hovered entity `hovered` (none when nothing is under the cursor).
fn flip_command(hand_took: bool, hovered: Option<Target>, vertical: bool) -> Option<Command> {
    if hand_took {
        return None;
    }
    hovered.map(|target| Command::Flip { target, vertical })
}

/// Drops one item of the hand's stack on the spot `at` (tiles): the drop key's press, and each drop while it is held.
fn drop_one(game: &mut Game, at: [f64; 2]) {
    if let Some(command) = game.drop_command(at) {
        game.send(command);
    }
}

/// Sends the repair due now (see `RepairHold::due`): with the build key held and a repair tool in the hand, the
/// damaged building under the cursor is repaired, and letting go stops it. A repair tool has no preview, so
/// `build_with_hand` builds nothing with it.
fn repair_with_hand(game: &mut Game, c: &mut Controls, now: Instant) {
    let target = match game.hand.item.as_ref() {
        Some(item) if c.build.is_some() && game.world.repair_tools.contains(item.name()) => {
            game.building_target().filter(|t| game.world.health.contains_key(&t.unit))
        }
        _ => None,
    };
    let Some(due) = c.repair.due(now, target) else { return };
    let command = match due {
        Some(target) => {
            let (item, quality) = match &game.hand.item {
                Some(item) => (item.name().to_string(), item.quality().map(String::from)),
                None => (String::new(), None),
            };
            let slot = game.hand_hs();
            // Another quality's tool with no slot can't be found by the bridge: nothing is sent.
            if slot.is_none() && quality.is_some() {
                return;
            }
            Command::Repair { target: Some(target), item, quality, slot }
        }
        None => Command::Repair { target: None, item: String::new(), quality: None, slot: None },
    };
    game.send(command);
}

/// Uses the hand's capsule while its use key is held (see `UseHold::due`): a thrown capsule lands at `at`, the spot
/// under the cursor (None outside the window: nothing is used); a fish is eaten by the character `me`. Nothing
/// without a capsule in the hand or without `me`, which also ends the hold.
fn throw_with_hand(game: &mut Game, c: &mut Controls, me: Option<[f64; 2]>, at: Option<[f64; 2]>, now: Instant) {
    let (Some(capsule), Some(me)) = (game.held_capsule(), me) else {
        c.use_hold.stop();
        return;
    };
    let Some(at) = at else {
        c.use_hold.outside(capsule);
        return;
    };
    let distance = (at[0] - me[0]).hypot(at[1] - me[1]);
    if !c.use_hold.due(now, capsule, distance) {
        return;
    }
    let Some(item) = game.hand.item.clone() else { return };
    let slot = game.hand_hs();
    // Another quality's capsule with no slot can't be found by the bridge: nothing is thrown.
    if slot.is_none() && !item.is_normal() {
        return;
    }
    let spot = if capsule.on_self { me } else { at };
    log::info!("used {item}");
    game.send(Command::Throw { item: item.name().to_string(), x: spot[0], y: spot[1], slot });
    game.forget_hand_left();
}

/// Sends a fast transfer drag's command for the entity under the cursor, when the drag is due there (see
/// `FastDrag::due`). The drag's first entity that gets a command starts it (`started`).
fn fast_with_hand(game: &mut Game, c: &mut Controls) {
    let Some(drag) = c.fast.as_mut() else { return };
    let Some(target) = drag.due(game.building_target()) else { return };
    if let Some(command) = game.fast_command(drag, target) {
        drag.started = true;
        game.send(command);
    }
}

/// Sends a paste of settings for the entity under the cursor, while a paste is held with an empty hand and
/// the paste is due there (see `EachEntity::due`). Nothing while the hand holds an item.
fn paste_with_hand(game: &mut Game, c: &mut Controls) {
    let Some(each) = c.paste.as_mut() else { return };
    if game.hand.item.is_some() {
        return;
    }
    let Some(target) = each.due(game.building_target()) else { return };
    if let Some(command) = game.paste_command(target) {
        game.send(command);
    }
}

/// Makes a rotate key's turn pressed mid-drag (`Controls::turn_pending`): the drag and the hand turn
/// towards the preview's tile, and the turn's builds are sent (see `Game::turn_belt_drag`). `me`: the
/// character's position.
fn turn_with_hand(game: &mut Game, c: &mut Controls, me: Option<[f64; 2]>) {
    let Some(ghost) = c.turn_pending.take() else { return };
    // (No preview this frame, e.g. the cursor left the window: the press is dropped.)
    let Some(p) = game.preview.as_ref() else { return };
    let cursor = [p.pos[0].floor() as i64, p.pos[1].floor() as i64];
    let Some(drag) = c.belt_drag.as_mut() else { return };
    let super_forced = c.build == Some(BuildMode::SuperForced);
    for command in game.turn_belt_drag(drag, cursor, me, ghost, super_forced) {
        send_build(game, c.build_press, command);
    }
}

/// Sets a `Command::Build`'s `exit` to Some(`exit`); other commands are left alone.
fn set_exit(command: &mut Command, exit: bool) {
    if let Command::Build { exit: e, .. } = command {
        *e = Some(exit);
    }
}

/// Sets a `Command::Build`'s `press` (the build key press it belongs to); other commands are left alone.
fn set_press(command: &mut Command, press: u32) {
    if let Command::Build { press: p, .. } = command {
        *p = press;
    }
}

/// Sends a build a build key press made, stamped with the press's number (see `set_press`).
fn send_build(game: &Game, press: u32, mut command: Command) {
    set_press(&mut command, press);
    game.send(command);
}

/// A floor in the hand, laid with the build key. The press is taken in any case. A press lays its brush
/// whatever the tiles are; held on, the drag lays each brush it moves over that has a buildable tile (see
/// `floor_brush::laid`). Nothing is sent for ghost builds (Shift, or a ghost mode) or when the inventory has
/// none of the item, but the drag still follows the brush, so letting go of Shift doesn't fill a line.
fn lay_with_hand(game: &mut Game, c: &mut Controls, me: Option<[f64; 2]>, shift: bool) {
    let pressed = c.floor_press();
    let Some(floor) = game.floor.as_ref() else { return };
    if c.build.is_none() {
        return;
    }
    let laying = !ghost_builds(c.build, shift);
    let slot = game.hand_hs();
    // Each brush's verdicts come from the preview's own code, at the brush's centre, as the cursor there would give.
    let brushes = floor_brush::laid(c.floor_drag, floor.origin, floor.n, pressed, laying && slot.is_some(), |brush| {
        game.floor_preview(floor_brush::centre_at(brush, floor.n), me, false)
            .is_some_and(|p| p.tiles.iter().any(|(_, v)| *v == FloorVerdict::Buildable))
    });
    for brush in brushes {
        let [x, y] = floor_brush::centre(brush, floor.n);
        game.send(Command::LayFloor {
            item: floor.item.name().to_string(),
            x,
            y,
            n: floor.n,
            turned: floor.turned,
            slot,
        });
    }
    c.floor_drag = Some(floor.origin);
}

/// The mine key over a floor in the hand takes up the floors under the brush, not the ore under the cursor:
/// on while the key is held and the cursor is on nothing or on ore (`Controls::floor_mining`). Its brush goes
/// to the bridge at once and then along the drag.
fn mine_with_hand(game: &mut Game, c: &mut Controls) {
    let on_ore = game
        .hovered
        .is_none_or(|h| game.world.entity_protos.get(&h.target.proto).is_some_and(|p| p.kind == "resource"));
    c.floor_mining = c.mine && on_ore && game.floor.is_some();
    let Some(floor) = game.floor.as_ref().filter(|_| c.floor_mining) else {
        c.floor_mine = None;
        return;
    };
    for brush in floor_brush::mined(c.floor_mine, floor.origin, floor.n) {
        let [x, y] = floor_brush::centre(brush, floor.n);
        game.send(Command::MineFloor { x, y, n: floor.n });
    }
    c.floor_mine = Some(floor.origin);
}

/// Builds with the hand while a build key is held: at once for a press, else as a drag moves on to a
/// spot it doesn't overlap, and only where the preview is buildable. Power poles are placed at their
/// wire reach instead, not on every spot (see `pole_drag.rs`). Underground belts are placed in pairs
/// at their max distance (see `underground_drag.rs`). A press is used up this frame, with or without
/// a preview to build.
fn build_with_hand(game: &mut Game, c: &mut Controls, me: Option<[f64; 2]>) {
    let pressed = std::mem::take(&mut c.build_pressed);
    let (Some(mode), Some(p)) = (c.build, game.preview.as_ref()) else {
        c.pole_drag = None;
        c.under_drag = None;
        return;
    };
    let super_forced = mode == BuildMode::SuperForced;
    let fp = footprint(p.pos, p.size);
    // Power poles: a press builds, and a drag builds a pole each time the cursor leaves wire reach of
    // the last one (see `PoleDrag`). They never start a belt drag or use the plain drag's spacing.
    if let Some(reach) = game.pole_reach(&p.entity, p.item.quality()) {
        c.under_drag = None;
        // A drag of another pole entity or quality (the hand changed mid-drag) starts afresh.
        let quality = p.item.quality();
        if c.pole_drag.as_ref().is_some_and(|d| d.entity() != p.entity || d.quality() != quality) {
            c.pole_drag = None;
        }
        let can = start_due(p.verdict, p.ghost);
        if pressed {
            send_build(game, c.build_press, game.build_command(p, super_forced));
            c.pole_drag = can.then(|| PoleDrag::start(p.pos, reach, &p.entity, quality, p.ghost));
        } else if let Some(drag) = c.pole_drag.as_mut() {
            drag.set_ghost(p.ghost);
            if let Some(spot) = drag.step(p.pos, can) {
                let at = Preview { pos: spot, ..p.clone() };
                send_build(game, c.build_press, game.build_command(&at, super_forced));
            }
        } else if can {
            send_build(game, c.build_press, game.build_command(p, super_forced));
            c.pole_drag = Some(PoleDrag::start(p.pos, reach, &p.entity, quality, p.ghost));
        }
        return;
    }
    // Underground belts: a press builds, and a drag places the pairs (see `UndergroundDrag`). Each
    // piece is built on its own tile, so the preview's spot is replaced by the piece's.
    if let Some(max) = game.underground_belt_reach(&p.entity) {
        c.pole_drag = None;
        c.belt_drag = None;
        let tile = [p.pos[0].floor() as i64, p.pos[1].floor() as i64];
        let dir = dir4(p.dir);
        // A drag of another entity, or after the hand turned, starts afresh.
        if c.under_drag.as_ref().is_some_and(|d| d.entity() != p.entity || d.dir() != dir) {
            c.under_drag = None;
        }
        let can = start_due(p.verdict, p.ghost);
        let start = UndergroundDrag::start(tile, dir, max, &p.entity, p.pair.is_some());
        if pressed {
            // The build says which end it is: an exit when it pairs with the entrance just placed.
            let exit = p.pair.is_some();
            let mut command = game.build_command(p, super_forced);
            set_exit(&mut command, exit);
            send_build(game, c.build_press, command);
            if can {
                underground_hand::note_built(&mut game.last_entrance, &p.entity, tile, dir, exit);
            }
            c.under_drag = can.then_some(start);
        } else if let Some(drag) = c.under_drag.as_mut() {
            let ghost = p.ghost;
            let pieces = drag.step(tile, |t| {
                game.preview_as([t[0] as f64 + 0.5, t[1] as f64 + 0.5], me, ghost)
                    .is_some_and(|q| start_due(q.verdict, q.ghost))
            });
            for (t, piece) in pieces {
                let at = Preview { pos: [t[0] as f64 + 0.5, t[1] as f64 + 0.5], ..p.clone() };
                let exit = piece != Piece::Entrance;
                let mut command = game.build_command(&at, super_forced);
                set_exit(&mut command, exit);
                send_build(game, c.build_press, command);
                underground_hand::note_built(&mut game.last_entrance, &p.entity, t, dir, exit);
            }
        } else if can {
            let exit = p.pair.is_some();
            let mut command = game.build_command(p, super_forced);
            set_exit(&mut command, exit);
            send_build(game, c.build_press, command);
            underground_hand::note_built(&mut game.last_entrance, &p.entity, tile, dir, exit);
            c.under_drag = Some(start);
        }
        return;
    }
    c.under_drag = None;
    c.pole_drag = None;
    // A belt drag stays on its line (see `BeltDrag`); a press starts it, and it ends with a hand of
    // something else.
    let start = game.belt_drag_start(p);
    if start.is_none() {
        c.belt_drag = None;
    }
    let may_start = start.is_some() && start_due(p.verdict, p.ghost);
    if pressed || (c.belt_drag.is_none() && may_start) {
        // A press builds whatever the preview says; a belt drag that hasn't started waits for a
        // preview that can be built, and starts there.
        send_build(game, c.build_press, game.build_command(p, super_forced));
        // A pipe-to-ground built by a press turns the hand round, so the next one faces back at it. A
        // press the preview refuses (as `start_due` judges it) builds nothing, so the hand stays.
        if pressed && start_due(p.verdict, p.ghost) && game.is_pipe_to_ground(&p.entity) {
            game.hand.set_dir((game.hand.dir + 8) % 16);
        }
        c.drag.built(fp);
        c.belt_drag = if may_start { start } else { None };
        if let Some(drag) = c.belt_drag.as_mut() {
            drag.set_head_ghost(p.ghost);
        }
        // Real belts: the drag lays no more than the inventory holds, less the one just built.
        if let (Some(drag), false) = (c.belt_drag.as_mut(), p.ghost) {
            drag.limit_belts(count(&game.world.main_slots, &p.item).saturating_sub(1));
        }
    } else if let Some(drag) = c.belt_drag.as_mut() {
        let tile = [p.pos[0].floor() as i64, p.pos[1].floor() as i64];
        for command in game.drag_belts(drag, p, tile, me, super_forced) {
            send_build(game, c.build_press, command);
        }
    } else if start.is_none() && build_due(false, p.verdict, &c.drag, fp) {
        send_build(game, c.build_press, game.build_command(p, super_forced));
        c.drag.built(fp);
    }
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn"))
        .init();
    let opts = parse_args()?;
    if let Some(out) = opts.offscreen.clone() {
        return offscreen::run(offscreen::Request {
            out,
            at: opts.at,
            zoom: opts.zoom,
            size: opts.size,
            timeout: Duration::from_secs_f64(opts.timeout),
            bridge_port: opts.bridge_port,
            binary: !opts.json,
            factorio: opts.factorio,
            daytime: opts.daytime,
            hand: opts.hand,
            cursor: opts.cursor,
            sync: opts.sync,
        });
    }
    // Read and parse the script before the window opens, so a bad script ends the program at once.
    let script = match &opts.input_script {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading the input script {}", path.display()))?;
            Some(Script::parse(&text).with_context(|| format!("in the input script {}", path.display()))?)
        }
        None => None,
    };
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(opts, script);
    event_loop.run_app(&mut app)?;
    // The screenshots of the script are written before the client quits.
    for handle in app.script_writes.drain(..) {
        if handle.join().is_err() {
            log::error!("script: a screenshot's writer stopped");
        }
    }
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{book_spot_hit, planner_spot_hit};
    use crate::{book_window, input_script, planner_window};
    use unleashed_protocol::{DeconstructionPlan, ItemId, PlannerBody, PlannerInfo, TileMode};

    /// A deconstruction planner's window with no filters, its dialog shut or open (`dialog`), its tab and list as given.
    fn planner_open(dialog: bool, tab: planner_window::Tab, list_open: bool) -> planner_window::Open {
        let plan = DeconstructionPlan {
            trees_only: false,
            entity_blacklist: false,
            tile_blacklist: false,
            tile_mode: TileMode::Normal,
            entities: Vec::new(),
            tiles: Vec::new(),
        };
        let info = PlannerInfo {
            q: 1,
            slot: 3,
            missing: false,
            name: String::new(),
            text: String::new(),
            icons: Vec::new(),
            body: PlannerBody::Deconstruction(plan),
        };
        let mut open = planner_window::Open::new(info, "deconstruction-planner".into(), 90);
        open.tab = tab;
        open.list_open = list_open;
        if dialog {
            open.press(Some(planner_window::Hit::Pencil), winit::event::MouseButton::Left);
        }
        open
    }

    #[test]
    fn a_planner_script_step_names_the_parts_the_window_has_now() {
        use input_script::PlannerSpot as Spot;
        use planner_window::{Hit, Tab};
        let window = planner_open(false, Tab::Entities, false);
        assert_eq!(planner_spot_hit(&window, Spot::Pencil), Some(Hit::Pencil));
        assert_eq!(planner_spot_hit(&window, Spot::Filter(2)), Some(Hit::Entity(2)));
        assert_eq!(planner_spot_hit(&window, Spot::Mode), None, "the drop-down is on the tiles' tab only");
        assert_eq!(planner_spot_hit(&window, Spot::From(1)), None, "a deconstruction planner has no mappings");
        assert_eq!(planner_spot_hit(&window, Spot::Confirm), None, "the dialog is shut");
        let tiles = planner_open(false, Tab::Tiles, true);
        assert_eq!(planner_spot_hit(&tiles, Spot::Mode), Some(Hit::Dropdown));
        assert_eq!(planner_spot_hit(&tiles, Spot::ModeRow(2)), Some(Hit::Row(2)));
        assert_eq!(planner_spot_hit(&tiles, Spot::Filter(1)), Some(Hit::Tile(1)));
        let closed = planner_open(false, Tab::Tiles, false);
        assert_eq!(planner_spot_hit(&closed, Spot::ModeRow(2)), None, "the rows need the list open");
        let dialog = planner_open(true, Tab::Entities, false);
        assert_eq!(planner_spot_hit(&dialog, Spot::Name), Some(Hit::EditName));
        assert_eq!(planner_spot_hit(&dialog, Spot::Icon(4)), Some(Hit::EditIcon(4)));
        assert_eq!(planner_spot_hit(&dialog, Spot::Pencil), None, "the header is the window's, not the dialog's");
        assert_eq!(planner_spot_hit(&dialog, Spot::Main(1)), None);
    }

    #[test]
    fn a_book_script_step_names_the_parts_the_window_has_now() {
        use book_window::{HandItem, Hit, View};
        use input_script::BookSpot as Spot;
        use unleashed_protocol::{BookPage, BookPart};
        use winit::event::MouseButton;
        use winit::keyboard::ModifiersState;
        let info = BookPart {
            slot: 2,
            name: "Book".into(),
            size: 1,
            pages: vec![BookPage { place: 1, item: "iron-plate".into(), set: true, ..BookPage::default() }],
            ..BookPart::default()
        };
        let mut window = book_window::Open::new(info, Vec::new(), Vec::new(), 90, View::List);
        assert_eq!(book_spot_hit(&window, Spot::Pencil), Some(Hit::Pencil));
        assert_eq!(book_spot_hit(&window, Spot::Page(1)), Some(Hit::Place(1)));
        assert_eq!(book_spot_hit(&window, Spot::Main(90)), Some(Hit::Main(90)));
        assert_eq!(book_spot_hit(&window, Spot::Grid), Some(Hit::View(View::Grid)));
        assert_eq!(book_spot_hit(&window, Spot::Name), Some(Hit::Name));
        assert_eq!(book_spot_hit(&window, Spot::Text), None, "the dialog is shut");
        assert_eq!(book_spot_hit(&window, Spot::Back), None, "the question is not asked");
        // The dialog: its own parts, and none of the window's.
        window.press(Some(Hit::Pencil), MouseButton::Left, ModifiersState::empty(), HandItem::Empty);
        assert_eq!(book_spot_hit(&window, Spot::Name), Some(Hit::EditName));
        assert_eq!(book_spot_hit(&window, Spot::Text), Some(Hit::EditText));
        assert_eq!(book_spot_hit(&window, Spot::Icon(2)), Some(Hit::EditIcon(2)));
        assert_eq!(book_spot_hit(&window, Spot::Confirm), Some(Hit::Confirm));
        assert_eq!(book_spot_hit(&window, Spot::Close), Some(Hit::EditClose));
        assert_eq!(book_spot_hit(&window, Spot::Page(1)), None, "the places are under the dialog");
        window.escape();
        // The question: its two buttons, and the header's delete is the question's delete.
        window.press(Some(Hit::Delete), MouseButton::Left, ModifiersState::empty(), HandItem::Empty);
        assert_eq!(book_spot_hit(&window, Spot::Delete), Some(Hit::DeleteBook));
        assert_eq!(book_spot_hit(&window, Spot::Back), Some(Hit::Back));
        assert_eq!(book_spot_hit(&window, Spot::Copy), None, "the question is over the window");
    }

    #[test]
    fn the_hand_of_the_book_window_and_the_slot_of_its_book_are_read_from_the_game() {
        use book_window::HandItem;
        // A page of the library stack is the hand's, whatever the main slots hold.
        assert_eq!(book_window::hand_item(true, None, true), HandItem::Planner(-1));
        assert_eq!(book_window::hand_item(false, None, false), HandItem::Empty);
        let main = vec![Some((ItemId::normal("blueprint-book"), 1)), None];
        let is_book = |item: &ItemId| item.name() == "blueprint-book";
        assert!(book_window::slot_holds_book(&main, 1, is_book));
        assert!(!book_window::slot_holds_book(&main, 2, is_book));
        assert_eq!(book_window::slot_item(&main, 1).map(ItemId::name), Some("blueprint-book"));
    }

    #[test]
    fn a_dialog_release_ends_the_pickers_press_too_and_an_untaken_one_does_not() {
        let left = Input::Mouse(MouseButton::Left);
        let (mut dialog, mut chest) = (quickbar::Held::default(), quickbar::Held::default());
        // The signal picker's press: the dialog routes it and both records take it.
        dialog.press(left);
        chest.press(left);
        assert!(release_taken(&mut dialog, &mut chest, &left), "the dialog had the press");
        assert!(!chest.release(&left), "the picker's record ends with it, so the next release is the world's");
        // A release of a press the dialog never had is left alone.
        assert!(!release_taken(&mut dialog, &mut chest, &left));
    }

    use super::*;

    #[test]
    fn with_a_dialog_open_its_presses_wheel_and_keys_are_its_and_its_releases_go_on() {
        let left = Input::Mouse(MouseButton::Left);
        // Open: a press, a wheel turn and a key press are the dialog's; a release goes on to the window.
        assert_eq!(dialog_route(true, left, true, false), DialogRoute::Dialog, "a press");
        assert_eq!(dialog_route(true, Input::WheelUp, true, false), DialogRoute::Dialog, "a wheel turn");
        assert_eq!(dialog_route(true, Input::Key(KeyCode::KeyE), true, false), DialogRoute::Dialog, "a key press");
        assert_eq!(dialog_route(true, left, false, false), DialogRoute::Window, "a release it did not take");
        assert_eq!(dialog_route(true, Input::Key(KeyCode::KeyE), false, false), DialogRoute::Window, "a key release");
        // Closed: everything is the window's.
        assert_eq!(dialog_route(false, left, true, false), DialogRoute::Window, "a press with no dialog");
        assert_eq!(dialog_route(false, Input::WheelDown, true, false), DialogRoute::Window, "a wheel with no dialog");
        // A release of a press the dialog took ends there, even after the dialog closed.
        assert_eq!(dialog_route(false, left, false, true), DialogRoute::Drop, "a taken release, dialog closed");
        assert_eq!(dialog_route(true, left, false, true), DialogRoute::Drop, "a taken release, dialog open");
    }

    #[test]
    fn f10_and_f11_presses_are_window_keys_and_their_releases_are_not() {
        assert!(is_window_key(KeyCode::F11, true));
        assert!(is_window_key(KeyCode::F10, true));
        assert!(!is_window_key(KeyCode::F11, false), "a release goes on to the keybinds");
        assert!(!is_window_key(KeyCode::KeyE, true));
    }

    #[test]
    fn a_tip_line_names_the_kind_and_the_data_name_or_none() {
        assert_eq!(tip_name(Some(&tooltip::Subject::Item(ItemId::normal("iron-plate")))), "item iron-plate");
        assert_eq!(tip_name(Some(&tooltip::Subject::Recipe("transport-belt".into()))), "recipe transport-belt");
        assert_eq!(tip_name(Some(&tooltip::Subject::Group("combat".into()))), "group combat");
        assert_eq!(tip_name(None), "none");
    }

    #[test]
    fn only_a_mouse_press_off_the_field_ends_the_typing() {
        assert!(ends_typing(Input::Mouse(MouseButton::Left), false));
        assert!(!ends_typing(Input::Mouse(MouseButton::Left), true), "the field's own press");
        assert!(!ends_typing(Input::WheelUp, false), "a wheel turn");
        assert!(!ends_typing(Input::WheelDown, false), "a wheel turn");
    }

    fn slots() -> Vec<Slot> {
        vec![Some((ItemId::normal("transport-belt"), 30)), None, Some((ItemId::normal("transport-belt"), 7))]
    }

    #[test]
    fn a_flip_key_flips_the_hand_or_else_the_hovered_entity() {
        let target = Target { unit: 7, proto: 3, x: 256, y: -128 };
        // Command has no PartialEq, so the flip is matched.
        let flip = |c: Option<Command>| match c {
            Some(Command::Flip { target, vertical }) => Some((target, vertical)),
            Some(_) => panic!("not a flip"),
            None => None,
        };
        assert_eq!(flip(flip_command(true, Some(target), true)), None, "the hand took the key");
        assert_eq!(flip(flip_command(true, None, false)), None);
        assert_eq!(
            flip(flip_command(false, Some(target), true)),
            Some((target, true)),
            "an empty hand flips the entity under the cursor"
        );
        assert_eq!(flip(flip_command(false, Some(target), false)), Some((target, false)));
        assert_eq!(flip(flip_command(false, None, true)), None, "nothing under the cursor");
    }

    #[test]
    fn the_log_names_the_hands_item_and_how_many_are_held() {
        let empty = Hand::default();
        let belt = Hand { item: Some(ItemId::normal("transport-belt")), ..Hand::default() };
        assert_eq!(hand_line(&empty, &belt, &slots()).as_deref(), Some("hand: transport-belt (37 in the inventory)"));
        assert_eq!(hand_line(&belt, &empty, &slots()).as_deref(), Some("hand: empty"));
    }

    #[test]
    fn the_log_says_when_the_hand_flips_and_nothing_else_changes() {
        let plain = Hand { item: Some(ItemId::normal("pump-item")), ..Hand::default() };
        let flipped = Hand { mirror: true, ..plain.clone() };
        assert_eq!(hand_line(&plain, &flipped, &[]).as_deref(), Some("hand: flipped"));
        assert_eq!(hand_line(&flipped, &plain, &[]).as_deref(), Some("hand: unflipped"));
        assert_eq!(hand_line(&plain, &plain, &[]), None);
        let turned = Hand { dir: 4, ..plain.clone() };
        assert_eq!(hand_line(&plain, &turned, &[]), None, "a turn isn't logged");
    }

    #[test]
    fn the_bars_room_grows_by_the_maps_lower_edge() {
        let size = (1280, 720);
        let room = |map: bool| bar_room(size, quickbar_layout(bar_window(size, 1.0, map), 1.0, 2, 0).bar());
        assert_eq!(room(true), room(false) + 12.0);
        assert_eq!(room(false), quickbar_layout(size, 1.0, 2, 0).bar()[3], "without the map, the bar's own height");
    }

    #[test]
    fn alt_f_is_the_roboport_switch_and_not_a_pick_up() {
        let kb = crate::keybinds::Keybinds::parse("");
        let alt = crate::keybinds::Mods { alt: true, ..Default::default() };
        let f = crate::keybinds::Input::Key(winit::keyboard::KeyCode::KeyF);
        assert!(super::pick_press(&kb, f, Default::default()), "F picks up");
        assert!(!super::pick_press(&kb, f, alt), "Alt + F is the switch, and doesn't pick up");
    }
}
