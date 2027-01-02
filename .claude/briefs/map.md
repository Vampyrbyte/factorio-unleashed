# The map: the map view and the minimap (phase 4, step 5a)

What Factorio does, measured 2027-01-02 in a 1856x1016 window at interface scale 1, then the tasks. Part 5a is the picture, its zoom and
movement, and the minimap. The title bar, the small buttons, the research box, tags and the layer switches are later parts.

## Measured

**The picture.** `LuaForce.get_chunk_chart(surface, chunk)` gives the game's own map of a chunk: 2048 bytes, RGB565,
32x32 pixels (row by row from the north-west, low byte first), one per tile, in about 4.4 microseconds. `nil` for a chunk
that isn't charted. `helpers.encode_string` (zlib, then base64) makes it about 160 characters (32 to 288 in 64 chunks), and
`decode_string` gives the same bytes back. `LuaForce.is_chunk_visible(surface, chunk)` says whether it is seen now. The bridge's present `chart`
has at best two tiles per pixel and is computed from prototypes, so it can't show the ore's one-tile checkerboard.

**Opening.** The map key opens the map centred on the character, always at zoom 0.25 (8 pixels a tile), and the character
stands. The map key and Escape both close it. The world then has the zoom it had before the map was opened.

**Zoom** (pixels a tile = 32 x zoom):
- On the map, one wheel step is a factor of 2^(1/3): 0.25, 0.198, 0.157, 0.125 and so on, down to 1/256. The point under
  the mouse stays in place.
- In the world, one wheel step is 2^(1/7), down to 0.28222 in this window. That is the window's height / 3600 (112.5
  tiles high); measured at one window size only.
- Zooming in from the map at 0.25 goes to 0.28222 and is then the world itself, seen from afar (render mode
  `chart_zoomed_in`), then 0.397, 0.5, 0.63, 0.79, 1. Parts that no radar or character sees stay the darkened map there.

**Moving.** Dragging with the left button moves the map with the mouse, one to one. The middle button does nothing. The
movement keys move it about 2,750 window pixels a second at every zoom (342 tiles at 0.25, 878 at 0.099).

**Look.** Black where nothing is charted. Charted chunks that aren't seen now have 0.6 times the display values. The character is a dot of
(255, 168, 54) with a radius of 3 tiles at every zoom (48 pixels wide at 0.25, 24 at 0.125), the utility constants'
`chart.chart_player_circle_size`.

**The frame.** A title bar "Remote view" with search, back to the character, back, forward and close buttons. The quickbar
and shortcut bar stay. At the right: the research box, the small buttons, "Add tag" and "Add ping", and 11 layer switches.

**The minimap** (in the world, and zoomed in from the map): at the right edge under the research box and the small
buttons. The frame is 240 pixels square (`minimap_frame`), the picture 224, starting at half a pixel a tile (448 tiles).
Nothing is darkened on it. The character is a small orange dot. A click opens the map at the character, not at
the point clicked; with the map open and zoomed in, a click closes the map. The mouse over it gives an orange edge and the tooltip "Map (Tab)", "Shift + Mouse wheel to zoom in and out." The wheel
alone zooms the world. Shift + wheel zooms the minimap by 2^(1/3) a step, centred on the character, from 1/64 (half a pixel a
tile) down to 1/1024 and up to about 1/16.

## Not measured

The smallest world zoom at other window sizes, and when the game draws a chunk's chart again after a change. Neither is needed:
we keep our own world limit (0.25), and ask for the charts again on a timer.

## Decisions

- **The change between map and world is at zoom 0.25** (`camera::MIN_ZOOM`), not the game's 0.28: our world goes down to 0.25
  already. At 0.25 and below the map view shows the chart; above it, the world as the free camera shows it today.
- While the chart shows, the scene under it stays at the character with the world's size at zoom 0.25, so that far zooms don't
  make the bridge send the world.
- The minimap stands alone at the top right until the research box and the small buttons come.
- The player's dot is a circle we draw ourselves.

## MB0: the bridge sends the game's own chart (`Unleashed-Bridge-rs`, branch `auto/map`)

Files: `mod/scripts/map.lua`, `docs/PROTOCOL.md`, `tools/protocol.py`, `tests/fake_factorio.lua`,
the test file that tests `map` today.

`map` with `res` 1 is answered per chunk, nearest the centre first as now:
`{"t": "chart", "cx", "cy", "si", "n": 32, "z": STRING, "v": 0 or 1, "st": NUMBER}`.
- `z` is `helpers.encode_string(force.get_chunk_chart(surface, {cx, cy}))`. `v` is 1 when `force.is_chunk_visible(surface, {cx, cy})`.
- Not charted (`get_chunk_chart` gives nil): `{"t": "chart", "cx", "cy", "si", "n": 0}`, as now.
- `st` is made from `z`: start with h = #z; for each byte b of `z`: h = (h * 31 + b) % 2147483647.
- When the request's `h` has the same stamp for the chunk: `{"t": "chart", "cx", "cy", "si", "same": st, "v"}` and no `z`.
- No `pal`, `px`, `pol` or `ov` at `res` 1. Nothing of it goes through `chart_cache`, `scratches` or `stamp_of`.

Steps:
1. Add 1 to `RESOLUTIONS`. Check every use of it and of `RES_INDEX`, so that `res` 1 never reaches the old path.
2. At the top of `chart_step`, `if m.res == 1 then` send as above, `m.job = nil`, return. The first line of `job_price` is
   `if res == 1 then return 4 end` (the job has only its step -1).
3. `st` and `v` come from the game's state only (every peer computes the same). `transport.send_now`, as the other charts.
4. The fake: `LuaForce.get_chunk_chart(surface, chunk)` (2048 bytes from a table the test can set, nil when not charted),
   which is `F.chunk_charts[cx .. "," .. cy]`; its `is_chunk_visible`, which always says false today, becomes
   `F.visible[cx .. "," .. cy] == true`; and `helpers.encode_string` (it has none; any reversible text encoding will do).
5. `tools/protocol.py`, the `chart` branch: a picture with `z` has `n` 32, `z` a string, `v` 0 or 1 and `st`, and no `pal` or `px`; `same` may
   carry `v`. Other charts are checked as now.
6. PROTOCOL.md: the `map` and `chart` rows, and a paragraph in "Map".

Tests: a charted chunk gives `z`, `v` 0 and `st`, a visible one `v` 1; the same stamp in `h` gives `same` and no `z`; a changed chart with the old stamp gives a new `z`;
an uncharted one gives `n` 0; `res` 2 still gives `pal` and `px`.

## MC1a: what is known of the map (client, branch `auto/map`)

Files: `protocol/src/lib.rs`, `protocol/src/messages.rs`, `world/src/lib.rs`, `app/src/chart.rs` (new), `app/src/main.rs` (only `mod chart;`),
`app/Cargo.toml`, `client/Cargo.toml`.

### Protocol

- `Command::Map { cx1: i32, cy1: i32, cx2: i32, cy2: i32, have: Vec<(i32, i32, u64)> }` is
  `{"t": "map", "cx1", "cy1", "cx2", "cy2", "res": 1, "h": [[cx, cy, stamp], ...]}`; `h` is left out when empty.
- `ServerMsg`'s new variant `Chart(Chart)`, with its arm in `parse_value` (`si` is `surface`) and in `world/src/lib.rs`'s match, among the messages
  the app takes: `pub struct Chart { pub cx: i32, pub cy: i32, pub surface: u32, pub part: ChartPart }`,
  `pub enum ChartPart { Uncharted, Same { stamp: u64, visible: bool }, Picture { stamp: u64, visible: bool, packed: String } }`.
  Follow how the neighbouring messages are parsed. A `chart` with `pal` isn't ours: an error, as for other malformed messages.

### `app/src/chart.rs` (new): what is known of the map. No GPU, no clock

```rust
pub const CHUNK: i32 = 32;
/// The display values of one chunk, 32x32 RGBA8, row by row from the north-west.
pub type Pixels = Box<[u8; 4096]>;
pub struct Entry { pub stamp: u64, pub visible: bool, pub slot: u32 }
pub struct Charts { /* surface, HashMap<(i32, i32), Entry>, slots */ }
impl Charts {
    pub fn new() -> Self;
    /// Takes an answer. For a new picture: the slot to upload it to, and its pixels.
    pub fn take(&mut self, chart: &Chart) -> Option<(u32, Pixels)>;
    /// Forgets everything (a new session, or another surface).
    pub fn clear(&mut self);
    pub fn get(&self, cx: i32, cy: i32) -> Option<&Entry>;
    /// The request for the chunks `x1..=x2`, `y1..=y2`: cut as the bridge cuts it (below), with the stamps held there, by (cy, cx).
    pub fn request(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Command;
}
/// `packed` (base64 of a zlib stream of 2048 bytes, RGB565, low byte first) as pixels. None when it is anything else.
pub fn unpack(packed: &str) -> Option<Pixels>;
```

- 565 to 8 bits: `(r5 * 255 + 15) / 31`, `(g6 * 255 + 31) / 63`, `(b5 * 255 + 15) / 31`; alpha 255.
- `flate2` and `base64` become dependencies of `app` (workspace style as the others; `flate2` is already in the lock file). Inflate at
  most 2049 bytes, so a bad stream can't fill the memory.
- Slots: 4096 (`unleashed_render::CHART_SLOTS`). A new chunk takes a free slot; with none left, the slot of the chunk farthest (squared
  chunk distance, ties by lower `(cx, cy)`) from the chunk just received, which is forgotten.
- `take` of another surface than the one held clears first. `Same` changes `visible` only, and only when the stamps match. `Uncharted`
  forgets the chunk.
- The bridge's cut: `mx = (x1 + x2) / 2` as a float, `x1 = max(x1, floor(mx) - 15)`, `x2 = min(x2, floor(mx) + 16)`; y the same.

### When to ask (also in `chart.rs`)

```rust
/// Chunks x1, y1, x2, y2, both ends in.
pub type Area = [i32; 4];
#[derive(Default)]
pub struct Asker { /* when each tile was last asked for, the request in flight */ }
impl Asker {
    /// The next area to ask for at `now` (seconds), of what `view` shows, or None. What it gives counts as asked.
    pub fn next(&mut self, view: Area, now: f64) -> Option<Area>;
    /// An answer for a chunk came.
    pub fn answered(&mut self, cx: i32, cy: i32);
    pub fn clear(&mut self);
}
```

- `view` is cut into tiles: tile (tx, ty) holds the chunks whose `div_euclid(32)` is (tx, ty). Only the 4 tiles nearest the view's middle count (their centre's
  squared distance to the view's, ties by lower (ty, tx)): together they are as many chunks as there are slots.
- The area asked for is the tile cut to `view`. A tile is due when it was never asked for, when the area is not within the one asked for last, or 4 seconds
  after it was last asked for. Never-asked and grown ones go first, then the one asked for longest ago; ties by nearness.
- A request is in flight until each chunk of its area has been answered, or 1 second has passed without an answer (a full one takes the
  bridge about 0.6 s, longer in a slow game). The next is given only then, and at least 0.2 s after the last.

Tests: `unpack` of a hand-made picture, of rubbish, of a stream of 2047 and of 2049 bytes; slots reused when full; `take` in each of its cases; the
request's cut, order and stamps; `Asker`: the order, a view that grows, the 4 seconds, in flight until answered, the 1 second.

## MC1b: the pass that draws it (after MC1a, same branch)

Files: `render/src/chart_pass.rs` (new), `render/src/chart.wgsl` (new), `render/src/lib.rs`.

### `render/src/chart_pass.rs` and `chart.wgsl` (new)

```rust
pub const CHART_SLOTS: u32 = 4096;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartQuad { pub at: [f32; 2], pub size: [f32; 2], pub slot: u32, pub bright: f32 }
/// A map drawn in one rectangle of the window: black, the chunks' quads, then the dots, all cut to `rect`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPanel { pub rect: [u32; 4], pub quads: Vec<ChartQuad>, pub dots: Vec<ChartDot> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartDot { pub at: [f32; 2], pub radius: f32, pub colour: [f32; 4] }
```

`Renderer::upload_chart(&mut self, slot: u32, pixels: &[u8; 4096])`, `Renderer::set_charts(&mut self, view: Option<ChartPanel>, mini: Option<(usize, ChartPanel)>)`.

- One 2048 x 2048 `Rgba8Unorm` texture, slot `i` at `(i % 64, i / 64) * 32`. The pass draws through the frame's non-sRGB view, as `ui_pass`.
- The fragment shader reads with `textureLoad`, so chunks can't bleed into each other: the texel is `floor(uv * 32)`, clamped to 0..31, from the slot's
  corner. When a pixel covers more than one texel (`fwidth(uv) * 32 > 1`), it averages 2 x 2 samples a quarter of a pixel off the centre, each clamped.
  The colour is the texel's times `bright`, alpha 1.
- Dots are quads with the distance from the centre in the fragment shader, with an edge one pixel soft.
- `rect` is the scissor rectangle, cut to the target; an empty one draws nothing.
- `view` is drawn after the lit scene and before the interface's quads. `mini`'s number is how many of `set_ui`'s quads are drawn before it, as `Panel.after`.
  Where the interface is drawn: the quads `0..mini`, the minimap, `mini..panel.after`, the blueprint panel, the rest. The minimap's number is never
  past the panel's (cut it if it is).
- The window's frame, `shot` steps and offscreen captures all draw it, in the same order.

Test: a GPU test like `ui_pass`'s (ignored as those are): a slot's pixels come out, cut to `rect`, a dot over them, and an interface quad over a minimap.

## MC1c: the map view (after MC1b, same branch)

Files: `app/src/camera.rs`, `app/src/map_view.rs` (new: the panel's quads), `app/src/game.rs`, `app/src/main.rs`, and where the dump's utility constants are
read, for the dot.

### Camera (`camera.rs`)

- `pub fn set_map(&mut self, on: bool)`. On: the present zoom target is kept aside, the zoom is 0.25 at once, and the limits become 1/256 to `MAX_ZOOM`.
  Off: the kept zoom comes back at once. Calling it twice with the same value does nothing.
- The step is 2^(1/3) on the map and 2^(1/7) in the world, in place of `ZOOM_STEP` 1.1 (the game's measured steps). Counting notches from `zoom_base` stays: 0.25
  after three notches down and three up is 0.25 exactly. The limits are right to 1e-9. The present tests that use `ZOOM_STEP` take the world's step.
- `pub const MAP_ZOOM: f64 = MIN_ZOOM;` and `pub fn shows_chart(&self) -> bool`: the map is on and `zoom() <= MAP_ZOOM * 1.0001`.
- The keys' pan speed is 2750 pixels a second with the map on, 1600 otherwise.
- Zooming on the map keeps the point under the mouse in place, as `free_camera` does now.

### The app (`main.rs`)

- `controls.map` changes in two places, the press of ToggleMap and the character's death: both call `camera.set_map`. Put opening and closing in one
  function. Opening puts the camera on the character (`camera.jump_to` with `game.world.player`). A new session closes the map.
- Escape: in `App::input`, after `area_press`, a pressed Escape with `controls.map` closes the map as the key does, and returns.
- `Game` owns `charts: Charts` and `asker: Asker`. `Game::update` calls `take`, `answered` and `renderer.upload_chart`, and clears both in the
  `Welcome | Surface` arm.
- While `shows_chart()`: the chart panel covers the whole window, one quad for each held chunk in view (edges rounded to whole pixels, so neighbours share an edge),
  `bright` 1 when visible, else 0.6; the character's dot has the colour (255, 168, 54) and a radius of `chart_player_circle_size` tiles, read from the
  dump's `utility-constants` `default.chart` (3 when it isn't there). The scene and the focus use the character's
  position, and `viewport * 0.5 / (32 * MIN_ZOOM)` as the half extent, in place of the camera's. `game.hovered` is None, as are the held
  preview and the mark under the mouse. No `BoxInstance`s are passed to the renderer; `set_overlay` (the death screen) stays as it is.
- `map_view.rs`: `pub fn quads(charts: &Charts, centre: DVec2, pixels_per_tile: f64, rect: [u32; 4], dark: bool) -> Vec<ChartQuad>`, the held chunks that
  touch `rect`, whose middle shows `centre`; `dark` false gives every chunk `bright` 1. `pub fn area(centre: DVec2, pixels_per_tile: f64, rect: [u32; 4]) -> Area`,
  the chunks it shows. The minimap uses both too.
- Asking, each frame while `shows_chart()`: `asker.next(area, now)`, and `charts.request` of what it gives.
- Dragging with the middle button stays, though the game has none.
- Logs: `map: open`, `map: closed`.
- The input script needs nothing new: `tap zoom-in` and `tap zoom-out` are one notch of the wheel, and a `shift` step before them makes it Shift + wheel.

Tests: the camera: open, zoom, close gives the old zoom exactly, the limits, the steps; the quads share edges at zooms 0.25, 0.157 and 1/256; `area` at
the same zooms; the dot's radius from a small dump.

## MC2: the minimap (after MC1c, same branch)

Files: `app/src/minimap.rs` (new), `app/src/main.rs`, `app/src/tooltip.rs`.

- `app/src/minimap.rs` (new): `Layout::new(window: (u32, u32), scale: f64) -> Layout` with the frame, 240 x 240 times scale at the top right corner, and the picture,
  224 x 224 in its middle; `hit(mouse) -> bool` (the whole frame). Drawn with the style `minimap_frame`, and under the mouse
  `minimap_slot`'s hovered graphics, as the other windows draw frames.
- Shown in the world, and on the map while the chart isn't (`!shows_chart()`), when `bar_shown()`. Its quads come right
  after `area_border`'s and before `inventory`'s, so that every window covers it, and its panel right after its own frame (the number for `set_charts`).
- It shows the character's surroundings, never darkened (`bright` 1), at zoom 1/64 at the start. Shift + wheel over it steps by 2^(1/3) between 1/1024 and 1/16, counted in notches;
  the world's zoom doesn't move then. Pixels a tile are `32 * zoom * scale`, so it shows the same area at every interface scale. The wheel without Shift over it zooms the world, as in the game.
- The dot is the character's, with a radius of `3 * pixels per tile`, at least `1.5 * scale` pixels.
- A left click on it opens the map, as the key does. It is part of `interface_point` when no window covers it, and its wheel and clicks are taken where
  `bar_input` is, returning true. A held blueprint book keeps Shift + wheel, as now.
- The tooltip is one word, `[gui-side-menu] map` of `core.cfg`: split at the literal `\\n`. First line: the text before ` (`, with the map key as the shortcut
  bar's tooltips show theirs (`DarkTitle`). Second line: `__CONTROL_KEY_SHIFT__` and the part between `__CONTROL_STYLE_BEGIN__` and `__CONTROL_STYLE_END__` in the key's blue, the
  rest plain. A new `Subject::Minimap`; if no part can show two colours in a line, add one.
- It asks with `Asker` and `request` as the map view does, for its own area, with an `Asker` of its own; while the chart shows it asks for nothing.

Tests: the layout at scales 1 and 2, `hit`, the zoom's limits and exact return, the wheel with and without Shift, the click.
