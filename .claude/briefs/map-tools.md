# The map's window: title bar, layer switches, tags and stop names (phase 4, step 5b)

What Factorio does, measured 2027-01-02 in a 1856x1016 window at interface scale 1, then the tasks. The layers that cover ground (networks,
turrets, pollution, robots, signals, recipes, pipes) are step 5b-2; adding tags and pings, the search, research and the small buttons come later.

## Measured

**The frame.** While the map is open, zoomed in to the world or not, a window covers the whole screen: the style `frame`, with a hole
12 from the left, right and bottom edges and 40 from the top. The hole's edge has the inner shadow of `inside_deep_frame`. The title "Remote view"
(`[gui] remote-view`) is in `heading-1`, (255, 230, 192), from x 12, its middle at y 19. The map's middle stays the window's middle. The quickbar and the
shortcut bar stand 12 higher, on the hole's lower edge. The minimap (zoomed in) moves into the hole: 12 left, 40 down.

**The title bar's buttons** (`frame_action_button`, 24 x 24, y 8 to 32), by their left edge from the window's right edge: search 156 (`search_icon`), reset 124 (`reset_white`),
back 92 (`backward_arrow`), forward 68 (`forward_arrow`), close 36 (`close`). Hovered they are orange with the picture's colours turned round.
Tooltips: "Search (Control + F)", "Reset remote view position", "Back (Alt + Left)", "Forward (Alt + Right)", "Cancel (Escape)".

**History.** Opening the map makes the first place. Moving or zooming changes the present place and makes no new one. Reset makes a new place: the
character, at the present zoom. Back goes to the place before, as it was left, and from the first place it closes the map. Forward goes to the place after,
and is dark when there is none. A reset after going back drops the places after.

**The layer switches** show only while the chart does (zoomed in, the minimap is there instead). A frame stands in the hole's top right corner, 256 wide; in it, 8 from its edges, a 6 x 2 grid
of 40 x 40 places, filled row by row: logistic networks, electric networks, turret coverage, pollution, train stop names, player names; tags, worker robots, rail signal
states, recipe icons, pipelines, and an empty place. Style `slot_sized_button`, its selected look when on. Stop names, player names and tags are on at the start.
The pictures are 32 wide, from `utility-sprites`: `show_logistics_network_in_map_view` and so on, 64 pixels a picture, one below the other; the dump names none
for pollution, which is the fourth, at y 192 of the same file. Tooltips, one line each: `[gui-map-view-settings]` `show-logistic-network`, `show-electric-network`, `show-turret-range`,
`show-map-stop`, `show-player-names`, `show-tags`, `show-worker-robots`, `show-rail-signal-states`, `show-recipe-icons`, `show-pipelines`, and "Pollution".
`LuaPlayer.map_view_settings` can only be written, so nobody can tell us what the player had on.

**Tags and train stops on the chart.** With z the map's zoom:
- A tag with an icon: the icon, 18 tiles wide (the utility constants' `chart.custom_tag_scale`; 576 x z pixels), its middle at the tag.
- A tag without one: the picture `custom_tag_in_map_view` (32 x 49), its middle at the tag, at scale min(1, 10 z).
- The tag's words: white, black outline, always the same size (`default-bold`, 14), from a quarter of the picture's width right of its middle, the middle of the line at the tag.
- A train stop: `train_stop_in_map_view` (32 x 32), its middle at the stop, at scale min(1, 10 z), drawn whether names are on or not. Its name: the same font, turned
  30 degrees anticlockwise, starting half the picture's width right of its middle.
- Interface scale: measured at 1 only. We multiply the pin's, the stop's and the words' sizes by it.

## Decisions

- The switches whose layer isn't there yet (all but stop names and tags) are shown in their disabled look and do nothing, as is the search button.
- The bridge is asked only for the layers that are on, so a switch that is off costs nothing.
- The switches keep their state while the client runs. Nothing is written to the game's settings.
- On the minimap nothing of this is drawn yet.

## MT0: the bridge sends layers with the game's chart (`Unleashed-Bridge-rs`, branch `auto/map-tools`)

Files: `mod/scripts/map.lua`, `docs/PROTOCOL.md`, `tools/protocol.py`, the test file that tests `map` res 1 today.

- A `map` request may carry `lay`, a string of the kinds of `ov` rows wanted (any of `e w t l s g c b`; others are ignored). Only looked at with `res` 1.
  `e` or `w` reads the poles, `t` the turrets, `l` the roboports, `s` the stops, `g` the signals, `c` the machines, `b` the robots.
- With it, each charted chunk's answer (picture or `same`) carries `ov`, left out when empty, with only the rows of the kinds asked for, made by `overlay` and `live_overlay`. Their
  format doesn't change. An uncharted chunk carries none. Without `lay` nothing changes.
- Nothing of it goes through `chart_cache`. Only the entity types of the kinds asked for are searched, and robots only with `b`.
- Work: with `lay` the job takes two steps. Step -1 counts the entities of those types in the chunk (`count_entities_filtered`, no more than 400, price 2) and stores the count in
  the job; the next sends, at price 6 + that count. `lay` and the count live in `storage` with the rest of the job, so every peer prices alike. Without `lay` there is one step, as now.
- A request may carry `tags` 1: `tags` is sent with it, as at the other resolutions (`m.tags_dirty = true`). Without it res 1 sends no tags, as now.
- PROTOCOL.md: the `map` row, and the sentences that say there is no `ov` and no `tags` at res 1. `tools/protocol.py`: a chart with `z`, or with `same` and `v`, may carry `ov`.

Tests: a chunk with a stop, a pole and a robot: `lay` "s" gives the stop's row only; "sb" the robot too; no `lay` gives no `ov`; an answer with `same` carries `ov`; `tags` 1 sends `tags`, a request without it doesn't;
unknown letters in `lay` are ignored.

## MT1: the window (client, branch `auto/map-tools`)

Files: `app/src/map_window.rs` (new), `app/src/main.rs`, `app/src/tooltip.rs`, `app/src/camera.rs` (only if a setter for centre and zoom is needed), `assets/src/gui.rs`
(only for the pictures' names, if they aren't read already).

### `map_window.rs` (new): layout, history, switches; pure but for `draw`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer { Logistic, Electric, Turrets, Pollution, Stops, Players, Tags, Robots, Signals, Recipes, Pipes }
impl Layer {
    /// In the order of the buttons.
    pub const ALL: [Layer; 11];
    /// Whether we can draw it yet: `Stops` and `Tags`.
    pub fn ready(self) -> bool;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit { Search, Reset, Back, Forward, Close, Layer(Layer), Frame }
pub struct Layout { /* scale, window size, whether the switches show */ }
impl Layout {
    pub fn new(window: (u32, u32), scale: f64, switches: bool) -> Layout;
    pub fn hole(&self) -> [f64; 4];
    pub fn button(&self, hit: Hit) -> Option<[f64; 4]>;
    /// Frame for the border, the title bar and the switches' panel between its buttons; None in the hole.
    pub fn hit(&self, point: (f64, f64)) -> Option<Hit>;
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place { pub centre: DVec2, pub zoom: f64 }
pub struct History { /* places, the present one's index */ }
impl History {
    pub fn open(place: Place) -> History;
    /// The view moved: the present place is now here.
    pub fn moved(&mut self, place: Place);
    pub fn push(&mut self, place: Place);
    /// None from the first place: the map closes.
    pub fn back(&mut self) -> Option<Place>;
    pub fn forward(&mut self) -> Option<Place>;
    pub fn can_forward(&self) -> bool;
}
/// `quads` without the part of each inside `hole`: a quad that reaches into it becomes the up to four parts round it, each with its own part of the picture.
pub fn cut(quads: &[UiQuad], hole: [f32; 4]) -> Vec<UiQuad>;
```

- The switches' state is a set of `Layer` in `App`, `Stops`, `Players` and `Tags` at the start.
- Drawn as `minimap::Minimap` is (a key, drawn again only when it changes): the `frame` look over the whole window put through `cut`, the hole's edge (only the
  shadow of `inside_deep_frame`, over the hole), the title, the buttons, then the switches: `quick_bar_slot_window_frame` under the grid, as the shortcut bar draws its own.
  A switch that isn't `ready` has the style's disabled look and its picture at half opacity. Forward without a place after it, and search, have the disabled look too.
- Its quads are the first of the list given to `set_ui`, before `area_border`'s. The numbers for the blueprint panel (`under`) and for the minimap (`mini`) grow by its count.

### The app

- Shown while `controls.map` and `bar_shown()` hold, with or without the chart; the switches only while `shows_chart()`.
- `set_map(true)` starts the history with the place the map opens at. Each frame with the map open, `moved` is given the camera's centre and zoom. `set_map(false)` and a new session drop it.
- Back and forward put the camera at the place's centre and zoom at once. The wheel's notches must still land on the map's steps afterwards: keep the notch count with the zoom if the camera
  counts from a base (see `zoom_base` in `camera.rs`).
- Left clicks: as in "History"; Close as Escape does; a `ready` switch turns on or off. All other presses on the window's frame are taken and do nothing. The wheel on the frame is taken too.
  `gate_point` gets the window's hits after the bars' and before the world's.
- A drag that starts on the map goes on when the mouse crosses the frame.
- While the window shows, the bars' and the minimap's layouts are made for the hole: the bars as if the window were 12 x scale lower in height, the minimap moved 12 left and 40 down
  (times the scale; its border stays inside the hole). Every user of those layouts (drawing, hits, tooltips, the minimap's picture) uses the same function.
- Keys: none new. The tooltips name the keys from the config the game loaded when our keybinds have them, else only the words.
- Tooltips: the title bar's buttons and the switches, in the style the shortcut bar's tooltips use, by `Subject::MapWindow(Hit)`. `Frame` has none.

Tests: the layout at 1856x1016 and scale 1 gives the measured places, and doubles at scale 2; `hit` in the hole, on each button and on the frame; the history: each sentence of "History" above; `cut`: a quad outside, one
over the whole hole (four parts that cover the rest, with the right parts of the picture), one wholly inside (gone).

## MT2: tags and train stops (client, after MT1, same branch)

Files: `protocol/src/lib.rs`, `protocol/src/messages.rs`, `world/src/lib.rs` (the match arm), `render/src/ui_pass.rs`, `render/src/ui.wgsl`, the other makers of `UiQuad` (`render/src/lib.rs`, `render/src/chart_pass.rs`, `app/src/ui.rs`),
`app/src/ui.rs`, `app/src/chart.rs`, `app/src/map_marks.rs` (new), `app/src/game.rs`, `app/src/main.rs`, `assets/src/gui.rs`.

### Protocol

- `Command::Map` gains `layers: String` (sent as `lay`, left out when empty) and `tags: bool` (sent as `tags` 1, left out when false).
- `Chart` gains `stops: Vec<(f64, f64, String)>`: the `["s", x, y, name]` rows of `ov`, positions in tiles (fixed / 256). Rows of other kinds are skipped.
- `ServerMsg::Tags(Tags)`: `pub struct Tags { pub surface: u32, pub list: Vec<Tag> }`, `pub struct Tag { pub id: u32, pub x: f64, pub y: f64, pub text: String, pub icon: Option<(String, String)> }`
  from `{"t": "tags", "si", "l": [[id, x, y, text, icon type, icon name], ...]}`; the icon is None when its name is "".

### What is known (`chart.rs`, `game.rs`)

- `Entry` gains `stops`. Each `Picture` or `Same` answer with the stamp held replaces them; `request` takes the layers and the tags flag. An answer to a request without "s" carries
  none, so stops vanish when the switch turns off: that is why "s" is asked for always while the chart shows (the stop's picture shows with names off).
- `Game` keeps the last `Tags` of the charts' surface; cleared with the charts. The map view asks with `tags` when the last `tags` message is older than 5 seconds; the minimap asks with neither.
- Switching between the minimap's and the map's asking already clears the asker, so the map's first requests go out at once.

### Turned quads

- `UiQuad` gains `turn: [f32; 3]`: an angle in radians (clockwise on the screen) and the window point it turns round. `[0.0; 3]` is no turn. The vertex shader turns the corner's pixel round the point before clip space.
- `Ui::text_turned`, as `text` with the angle; the point is the text's own `at`. `text` and it share their body.

### `map_marks.rs` (new)

`pub fn draw(...)`: the chart's tags and stops as quads, as measured, in this order: the stops' pictures, the tags' pictures, then the words of both. Only those whose picture or words can touch the hole. Words only when their switch is on; a tag's picture only
with the switch on, the stops' pictures always. A tag's icon is looked up by its type: `item` in `icons`, `fluid` and `virtual` in `signal_icons`, `entity` in `target_icons`, else the pin. The words are as written (no rich text yet).
Its quads come before the window's own, so the frame covers what sticks out. They are drawn again each frame in which the camera, the marks or a switch changed.

Tests: the parsing; the sizes and starts at zooms 0.25, 0.125, 0.0787 and 0.0197 (tag 144 pixels and words 36 right of it at 0.25; stop 32, 32, 25.2 and 6.3); stops replaced, kept and cleared; a turned quad in a GPU test (ignored as the others).
