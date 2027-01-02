# The map's window: title bar, layer switches, tags and stop names (phase 4, step 5b)

What Factorio does, measured 2027-01-02 in a 1856x1016 window at interface scale 1, then the tasks. The layers that cover ground (networks,
turrets, pollution, robots, signals, recipes, pipes) are step 5b-2; adding tags and pings, the search, research and the small buttons come later.

## Measured

**The frame.** While the map is open, zoomed in to the world or not, a window covers the whole screen: the style `frame`, with a hole
12 from the left, right and bottom edges and 40 from the top. The hole's edge has the inner shadow of `inside_deep_frame`. The title "Remote view"
(the word `remote-view` before the first section of `core.cfg`: `words.ui("", "remote-view")`) is in `heading-1`, (255, 230, 192), from x 12, its middle at y 19. The map's middle stays the window's middle. The quickbar and the
shortcut bar stand 12 higher, on the hole's lower edge. The minimap (zoomed in) moves into the hole: 12 left, 40 down.

**The title bar's buttons** (`frame_action_button`, 24 x 24, y 8 to 32), by their left edge from the window's right edge: search 156 (`search_icon`), reset 124 (`reset_white`),
back 92 (`backward_arrow`), forward 68 (`forward_arrow`), close 36 (`close`). Hovered they are orange with the picture's colours turned round.
Tooltips: "Search (Control + F)", "Reset remote view position", "Back (Alt + Left)", "Forward (Alt + Right)", "Cancel (Escape)".
Their words: `[gui] search-with-focus`, `[gui-remote-view] reset`, `[controls] back`, `[controls] forward`, `[gui-mod-settings] cancel` (`[gui] cancel` is "Back").
Every title picture is drawn 16 x scale wide, in the middle of its button.

**History.** Opening the map makes the first place. Moving or zooming changes the present place and makes no new one. Reset makes a new place: the
character, at the present zoom. Back goes to the place before, as it was left, and from the first place it closes the map. Forward goes to the place after,
and is dark when there is none. A reset after going back drops the places after.

**The layer switches** show only while the chart does (zoomed in, the minimap is there instead). A frame stands in the hole's top right corner, 256 wide; in it, 8 from its edges, a 6 x 2 grid
of 40 x 40 places, filled row by row: logistic networks, electric networks, turret coverage, pollution, train stop names, player names; tags, worker robots, rail signal
states, recipe icons, pipelines, and an empty place. Style `slot_sized_button`, its selected look when on. Stop names, player names and tags are on at the start.
The pictures are 32 wide, from `utility-sprites`: `show_logistics_network_in_map_view` and so on, 64 pixels a picture, one below the other; the dump names none
for pollution, which is the fourth, at y 192 of the same file. Tooltips, one line each: `[gui-map-view-settings]` `show-logistic-network`, `show-electric-network`, `show-turret-range`,
`show-map-stop`, `show-player-names`, `show-tags`, `show-worker-robots`, `show-rail-signal-states`, `show-recipe-icons`, `show-pipelines`, and `[gui-map-generator] pollution`.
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

- A `map` request may carry `lay`, a string of the kinds of `ov` rows wanted (any of `e w t l s g c b`; other letters are dropped, and with none left it is as without `lay`). Only looked at with `res` 1.
  `e` or `w` reads the poles, `t` the turrets, `l` the roboports, `s` the stops, `g` the signals, `c` the machines, `b` the robots.
- With it, each charted chunk's answer (picture or `same`) carries `ov`, left out when empty, with only the rows of the kinds asked for, made by `overlay` and `live_overlay`. Their
  format doesn't change. An uncharted chunk carries none. Without `lay` nothing changes.
- Nothing of it goes through `chart_cache`. Only the entity types of the kinds asked for are searched, and robots only with `b`. With only `b` the types to count and search are the robots' own: never pass an empty list of types.
- Work: with `lay` the job takes two steps. Step -1 counts the entities of those types in the chunk (`count_entities_filtered`, no more than 400, price 2) and stores the count in
  the job; the next sends, at price 6 + that count. `lay` and the count live in `storage` with the rest of the job, so every peer prices alike. Without `lay` there is one step, as now.
- A request may carry `tags` 1: `tags` is sent with it, as at the other resolutions (`m.tags_dirty = true`). Without it res 1 sends no tags, as now.
- PROTOCOL.md: the `map` row, and the sentences that say there is no `ov` and no `tags` at res 1. `tools/protocol.py`: a chart with `z`, or with `same` and `v`, may carry `ov`.

Tests: a chunk with a stop, a pole and a robot: `lay` "s" gives the stop's row only; "sb" the robot too; no `lay` gives no `ov`; an answer with `same` carries `ov`; `tags` 1 sends `tags`, a request without it doesn't;
unknown letters in `lay` are ignored.

## MT1: the window (client, branch `auto/map-tools`)

Files: `app/src/map_window.rs` (new), `app/src/main.rs`, `app/src/tooltip.rs`, `app/src/camera.rs`, `app/src/minimap.rs`, `assets/src/gui.rs`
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
- `pub struct MapWindow` (`Default`) with `pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, title: &str, shown: Option<View>) -> bool` and
  `pub fn quads(&self) -> &[UiQuad]`; `View { layout: Layout, hit: Option<Hit>, on: Vec<Layer>, can_forward: bool }`. The key is the `View`, the title and `ui.arrivals`.
- Drawn as `minimap::Minimap` is (a key, drawn again only when it changes): the `frame` look over the whole window put through `cut`, the hole's edge (only the
  shadow of `inside_deep_frame`, over the hole), the title, the buttons, then the switches: `quick_bar_slot_window_frame` under the grid, as the shortcut bar draws its own.
  A switch that isn't `ready` has the style's disabled look and its picture at half opacity. Forward without a place after it, and search, have the disabled look too.
- Its quads are the first of the list given to `set_ui`, before `area_border`'s. The numbers for the blueprint panel (`under`) and for the minimap (`mini`) grow by its count.

### The app

- Shown while `controls.map` and `bar_shown()` hold, with or without the chart; the switches only while `shows_chart()`.
- `set_map(true)` starts the history with the place the map opens at. Each frame with the map open, `moved` is given the camera's centre and its target zoom (`zoom_target()`, not the
  zoom on its way there), and so is Reset's new place. `set_map(false)`, a new session and the character's death (which closes the map without `set_map`) drop it.
- Back and forward put the camera at the place's centre and zoom at once. The wheel must still land on the map's steps afterwards:
  add `Camera::jump_zoom(&mut self, zoom: f64)`, which keeps `zoom_base`, sets `zoom_notches` to ln(zoom / zoom_base) / ln(step), rounded to a whole number when within 1e-9 of it, and sets the zoom at once.
- Left clicks: as in "History"; Close as Escape does; a `ready` switch turns on or off. All other presses on the window's frame are taken and do nothing. The wheel on the frame is taken too.
  `gate_point` gets the window's hits after the bars' and before the world's.
- A drag that starts on the map goes on when the mouse crosses the frame.
- While the window shows, the bars' and the minimap's layouts are made for the hole: `quickbar_layout`, `shortcut_bar::Layout::new` and `craft_queue::Layout::new` all get the window's
  height less `round(12 * scale)`, and the minimap is moved 12 left and 40 down by a new `minimap::Layout::moved(self, dx: f64, dy: f64) -> Layout` (times the scale; its border stays inside the hole). Every user of those layouts (drawing, hits, tooltips, the minimap's picture) uses the same function.
- Keys: none new. The tooltips name the keys from the config the game loaded when our keybinds have them, else only the words.
- Tooltips: the title bar's buttons and the switches, in the style the shortcut bar's tooltips use, by `Subject::MapWindow { hit: Hit, key: Option<String> }`. Only Search has a control of ours (`FocusSearch`). `Frame` has none.

Tests: the layout at 1856x1016 and scale 1 gives the measured places, and doubles at scale 2; `hit` in the hole, on each button and on the frame; the history: each sentence of "History" above; `cut`: a quad outside, one
over the whole hole (four parts that cover the rest, with the right parts of the picture), one wholly inside (gone); the
camera: three notches out, a jump to 0.25 and back, then a notch lands on the map's steps exactly.

## MT2a: tags and stops as data (client, after MT1, same branch)

Files: `protocol/src/lib.rs`, `protocol/src/messages.rs`, `world/src/lib.rs` (the match arm), `app/src/chart.rs`, `app/src/game.rs`, `app/src/main.rs` (the call of `ask_charts`).

- `Command::Map` gains `layers: String` (sent as `lay`, left out when empty) and `tags: bool` (sent as `tags` 1, left out when false).
- `Chart` gains `stops: Vec<(f64, f64, String)>`: the `["s", x, y, name]` rows of `ov`, positions in tiles (fixed / 256). Rows of other kinds are skipped.
- `ServerMsg::Tags(Tags)`: `pub struct Tags { pub surface: u32, pub list: Vec<Tag> }`, `pub struct Tag { pub id: u32, pub x: f64, pub y: f64, pub text: String, pub icon: Option<(String, String)> }`
  from `{"t": "tags", "si", "l": [[id, x, y, text, icon type, icon name], ...]}`; the icon is None when its name is "".
- `chart::Entry` gains `stops`. A `Picture`, or a `Same` with the stamp held, replaces them while the map view asks; the minimap's answers carry no stops and leave the held ones alone
  (`Charts::take` gets a `stops: bool` that says which). `Charts::request` gets the layers and the tags flag. `Charts::surface(&self) -> Option<u32>` is new.
- The map view asks with `layers` "s" always (a stop's picture shows with the names off), and with `tags` when the last `Tags` came more than 5 seconds ago or never; the minimap asks with neither.
- `Game` keeps the last `Tags` as it came, whatever its surface (the bridge sends it before the first chart), and clears it where it clears the charts. It is drawn only when its surface is `Charts::surface()`.

Tests: the parsing and the two commands; stops replaced by a picture and a `same`, left alone by the minimap's, gone with the chunk.

## MT2b: turned quads (client, after MT2a, same branch)

Files: `render/src/ui_pass.rs`, `render/src/ui.wgsl`, `render/src/lib.rs`, `render/src/chart_pass.rs`, `app/src/ui.rs`, `app/src/map_window.rs` (`cut` copies it).

- `UiQuad` gains `turn: [f32; 3]`: an angle in radians (clockwise on the screen) and the window point it turns round. `[0.0; 3]` is no turn, and every present maker gives that.
  The vertex shader turns the corner's pixel round the point before clip space. `cut` is for unturned quads.
- `Ui::text_turned`, as `text` with the angle as its last argument; the point is the text's own `at`. They share their body.

Tests: a turned quad in a GPU test (ignored as the others); `text_turned` with the angle 0 gives `text`'s quads.

## MT2c: the marks (client, after MT2b, same branch)

Files: `app/src/map_marks.rs` (new), `app/src/main.rs`, `assets/src/gui.rs`.

- `GuiDb::chart_tag_tiles: Option<f64>`, the utility constants' `chart.custom_tag_scale`, read beside `chart_player_radius`; 18 when it isn't there.
- Sizes: `pub fn icon_width(zoom: f64, tiles: f64) -> f64` (32 x tiles x zoom) and `pub fn mark_scale(zoom: f64, scale: f64) -> f64` (min(1, 10 zoom) x scale), pure.
- `pub struct Marks` (`Default`) with `pub fn update(&mut self, ui: &mut Ui, renderer: &mut Renderer, gui: Option<&GuiDb>, view: Option<&View>) -> bool` and `pub fn quads(&self) -> &[UiQuad]`;
  `View<'a> { centre: DVec2, zoom: f64, window: (u32, u32), scale: f64, tags: &'a [Tag], stops: Vec<(f64, f64, &'a str)>, show_tags: bool, show_names: bool }`. Made again when any of it or `ui.arrivals` changed.
- Order: the stops' pictures, the tags' pictures, then the words of both. Only those whose picture or words can touch the window. The stops' pictures always, their names with their switch, tags (picture and words) with theirs.
  A tag's icon is looked up by its type: `item` in `icons`, `fluid` and `virtual` in `signal_icons`, `entity` in `target_icons`, else the pin. The words are as written (no rich text yet), with an outline of 1 x scale.
- Shown only while `shows_chart()`. Its quads are the very first given to `set_ui`, before the map window's, whose frame covers what sticks out. `under` and `mini` count them too.

Tests: the sizes at zooms 0.25, 0.125, 0.0787 and 0.0197: a tag's icon is 144, 72, 45.3 and 11.3 pixels wide and a stop 32, 32, 25.2 and 6.3; the words start a quarter and a half of that right of the middle.
