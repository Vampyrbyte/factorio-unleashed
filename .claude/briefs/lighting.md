# Lighting: task briefs

Day and night, and lamps. Branch `lighting` already has: the protocol's `sky` / `planet` / `st`
decoding (`client/crates/protocol/src/messages.rs`: `Sky`, `DayCycle`, `States`), the world's
copy of them (`client/crates/world/src/lib.rs`: `World::sky`, `day`, `states`, `lamp_colours`,
`always_on`), the capture `lamps` scene and `capture.py --daytime`. `crate::lighting` in the
assets crate is a placeholder that L1 replaces.

**The model** (chosen for plausibility, not measured yet):
- At night every pixel is multiplied by a *night tint*. The game's night colour table
  (`daytime_color_lookup` in `utility-constants`, `lut-night.png`) is close to a per-channel
  multiply: white goes to about (0.21, 0.25, 0.43). So the tint is that table's average ratio,
  blended in by the table's weight at the time of day. Without a table: grey `1 - darkness`.
- Lights are added into a frame-sized *light buffer* (cleared to 0). Where it's lit, the
  tint gives way to full colour: `factor = tint + (1 - tint) * min(light, 1)`, per channel.
- Lights are: a lamp's `light` (the `light_medium` utility picture, `size` tiles across,
  coloured, times `intensity`), its `picture_on`, and every `draw_as_light` and
  `draw_as_glow` layer.
- By day (tint exactly 1, 1, 1) nothing of this runs, so day frames stay bit-identical.

**Order:** L1, L2 and L3 touch different files and run in parallel, each on its own branch from
`lighting`. L4 needs all three merged into `lighting` first.

Running cargo in a worktree: `export CARGO_TARGET_DIR=<main checkout>/client/target`
first, so the build is shared and fast. Every brief ends with `cargo fmt`,
`cargo clippy --workspace --all-targets` (no warnings) and `cargo test --workspace` in `client/`.

---

## L1: Lamp graphics and the night colour table

**Goal:** the graphics database knows what each lamp draws while lit, and the day/night colour
table's weight by time of day and its night tint.

**Context:** read `client/crates/assets/src/lib.rs` (`GraphicsDb::from_dump`),
`client/crates/assets/src/graphics.rs` (`Layer`, `resolve`, `single_layer`, `num`, `vec2`,
`colour`, all `pub(crate)`; `EntityGraphics::lamp` is already a field, set to `None`), and
`client/crates/assets/src/wires.rs` for a module of the same kind. Replace the placeholder
`client/crates/assets/src/lighting.rs`.

The data (from the dump): a `lamp` prototype has
```json
"darkness_for_all_lamps_on": 0.5, "darkness_for_all_lamps_off": 0.3,
"light": {"intensity": 0.9, "size": 40, "color": [1, 1, 1]},
"picture_on": {"filename": "__base__/graphics/entity/small-lamp/lamp-light.png", "width": 90, "height": 78, "shift": [0, -0.21875], "scale": 0.5}
```
`light` may also be an array of such objects, and may have its own `"picture"` (a sprite) and
`"shift"`. `utility-sprites.default.light_medium` is
`{"filename": "__core__/graphics/light-medium.png", "width": 300, "height": 300, "flags": ["light"], "priority": "extra-high"}`.
`utility-constants.default.daytime_color_lookup` is
`[[0, "identity"], [0.15, "identity"], [0.2, "identity"], [0.45, "__core__/graphics/color_luts/lut-night.png"], [0.55, "__core__/graphics/color_luts/lut-night.png"], [0.8, "identity"], [0.85, "identity"]]`.

A colour table image is 256 x 16 pixels: 16 slices of 16 x 16 side by side. At pixel (x, y) the
*input* colour is red `(x % 16) * 17`, green `y * 17`, blue `(x / 16) * 17` (0-255), and the
pixel's own colour is what the game turns that input into.

**Files:** `client/crates/assets/src/lighting.rs` (replace), `client/crates/assets/src/lib.rs`.

**Interfaces:**
```rust
// lighting.rs
/// A light: its picture drawn `size` tiles across, centred on the entity plus `shift`.
#[derive(Clone, Debug)]
pub struct LightDef {
    pub picture: Layer,
    pub size: f32,
    pub intensity: f32,
    pub color: [f32; 3],
    pub shift: [f32; 2],
}

/// What a lamp draws while lit, and the darkness at which it switches.
#[derive(Clone, Debug)]
pub struct LampGraphics {
    /// `picture_on`'s layers (drawn over the lamp, and as light at night).
    pub picture_on: Vec<Layer>,
    pub light: Option<LightDef>,
    pub darkness_on: f32,
    pub darkness_off: f32,
}

impl LightDef {
    /// From a `light` value (an object, or an array whose first object is used). The picture is
    /// its own `picture` (via `single_layer`) or else `default_picture`; None without either.
    pub fn from_value(v: &Value, default_picture: Option<&Layer>) -> Option<Self>;
}

impl LampGraphics {
    /// From a lamp prototype. None when it has neither a `picture_on` nor a `light`.
    pub fn from_prototype(proto: &Value, default_light: Option<&Layer>) -> Option<Self>;
}

/// The day/night colour table: how much of the night table shows at each time of day.
#[derive(Clone, Debug, PartialEq)]
pub struct DaytimeLut {
    /// (daytime, weight) in the data's order: weight 0 for "identity", 1 for any other file.
    pub stops: Vec<(f32, f32)>,
    /// The first file that isn't "identity" (the night table), if any.
    pub night_file: Option<String>,
}

impl DaytimeLut {
    /// From the dump (`utility-constants.default.daytime_color_lookup`). None when missing or empty.
    pub fn from_dump(dump: &Value) -> Option<Self>;
    /// The night table's weight at `daytime`, taken modulo 1.
    pub fn weight(&self, daytime: f32) -> f32;
}

/// A colour table's average ratio of output to input, per channel (RGBA8 pixels, `w` x `h`).
pub fn night_tint(rgba: &[u8], w: u32, h: u32) -> [f32; 3];

/// Reads a colour table image from the install (`install.resolve(file)`, then `image::open`).
pub fn load_lut(install: &Install, file: &str) -> anyhow::Result<image::RgbaImage>;

// lib.rs, in GraphicsDb:
    /// The day/night colour table, from `utility-constants`.
    pub daytime_lut: Option<DaytimeLut>,
    /// The night table's tint ([`lighting::night_tint`]): filled by the caller (it reads the install).
    pub night_tint: Option<[f32; 3]>,
```

**Steps:**
1. `LightDef::from_value`: if `v` is an array take its first element (empty array: None). Then
   `size = num(v, "size")` (None if missing), `intensity = num(v, "intensity")` (default 1),
   `color` = the first three of `colour(v.get("color"))` (when `color` is missing use
   `[1, 1, 1]`), `shift = vec2(v.get("shift"))`, picture as in the doc comment.
2. `LampGraphics::from_prototype`: `picture_on` from `resolve(&proto["picture_on"],
   Selector::default(), &mut out)` when the key exists (else empty); `light` from
   `LightDef::from_value(&proto["light"], default_light)` when the key exists; the darkness
   fields from `num`, defaults 0.5 (on) and 0.3 (off).
3. `DaytimeLut::from_dump`: each entry is `[number, string]`; skip malformed entries.
4. `DaytimeLut::weight`: `t = daytime.rem_euclid(1.0)`. Before the first stop: the first stop's
   weight; after the last: the last's. Between two stops: linear interpolation (if two stops
   share a daytime, take the later one's weight).
5. `night_tint`: for each pixel, input channels from its position as above, output from its
   bytes. Per channel, `sum(output) / sum(input)` (as f32). If a sum of inputs is 0, that
   channel is 1.
6. In `GraphicsDb::from_dump`: set `db.daytime_lut = DaytimeLut::from_dump(dump)`; get the default
   light layer once with `single_layer` on `utility-sprites.default.light_medium`; for each
   entity of `kind == "lamp"` whose `EntityGraphics` was made, set
   `g.lamp = LampGraphics::from_prototype(proto, default_light.as_ref())` before inserting it.
   `night_tint` stays None here.
7. Re-export from `lib.rs`: `pub use lighting::{DaytimeLut, LampGraphics, LightDef};`. Write the
   module doc (a few lines: what's here, and that the table is read as a per-channel multiply).

**Out of scope:** drawing anything; other entities' `light` fields; `glow_*` fields;
`light_when_colored`.

**Acceptance:** tests in `lighting.rs` (build JSON with `serde_json::json!`):
- the small lamp above, with a default light layer from the `light_medium` JSON above:
  `picture_on.len() == 1`, `picture_on[0].rect.w == 90`; `light.size == 40.0`,
  `light.intensity == 0.9`, `light.color == [1.0, 1.0, 1.0]`, `light.picture.rect.w == 300`;
  `darkness_on == 0.5`, `darkness_off == 0.3`.
- `light` as an array of two objects (sizes 10 and 20): `size == 10.0`.
- `light` with its own `"picture": {"filename": "__base__/x.png", "width": 64, "height": 64}`:
  `picture.rect.w == 64`. Without a default and without its own picture: `light` is None.
- a lamp with no darkness fields: 0.5 and 0.3. A prototype with neither `picture_on` nor
  `light`: None.
- `DaytimeLut` from the table above: `stops.len() == 7`; `night_file ==
  Some("__core__/graphics/color_luts/lut-night.png")`; `weight(0.5) == 1.0`;
  `weight(0.325)` within 1e-5 of 0.5; `weight(0.1) == 0.0`; `weight(0.9) == 0.0`;
  `weight(1.5) == 1.0`; `weight(0.675)` within 1e-5 of 0.5.
- `night_tint` of a made identity table (each pixel its own input) is `[1, 1, 1]` within 1e-6;
  of the same table with every byte halved (integer `/ 2`) each channel is within 0.01 of 0.498.
- `GraphicsDb::from_dump` on a tiny dump with a `lamp` type holding the small lamp (plus a
  `collision_box` and a `picture_off` with one plain layer, so it has an `EntityGraphics`) and the `utility-sprites` / `utility-constants` above: the lamp's
  `EntityGraphics::lamp` is Some and `db.daytime_lut` is Some.

---

## L2: The light pass

**Goal:** the renderer tints the frame for night and lifts the tint where light sprites fall.

**Context:** read `client/crates/render/src/lib.rs` (`encode`, `shadow_run`, how the shadow
buffer is drawn and applied), `client/crates/render/src/shadow_pass.rs` and `shadow.wgsl`
(the same shape of pass), `client/crates/render/src/sprite_pass.rs` (`make_pipeline`,
`draw_shadows`) and `sprite.wgsl` (`fs_shadow`, `masked_texel`).

**Files:** create `client/crates/render/src/light_pass.rs` and `client/crates/render/src/light.wgsl`;
change `client/crates/render/src/sprite_pass.rs`, `client/crates/render/src/sprite.wgsl`,
`client/crates/render/src/lib.rs`.

**Interfaces:**
```rust
// sprite_pass.rs
/// Drawn into the light buffer, not the frame (night only).
pub const SPRITE_LIGHT: u32 = 4;
pub(crate) const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
impl SpritePass {
    pub(crate) fn draw_lights(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>);
}

// lib.rs
pub use sprite_pass::SPRITE_LIGHT;
/// How a frame is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// What an unlit pixel is multiplied by (display values); `[1, 1, 1]` by day.
    pub tint: [f32; 3],
}
impl Default for Lighting { /* tint [1.0, 1.0, 1.0] */ }
impl Renderer {
    /// The lighting for the next frames drawn or captured.
    pub fn set_lighting(&mut self, lighting: Lighting);
}
/// Where the light sprites start: they are the last run (`sprites.len()` when there are none).
fn light_start(sprites: &[SpriteInstance]) -> u32;

// light_pass.rs: shaped like ShadowPass
pub(crate) struct LightPass { /* pipeline, bind group layout, uniform buffer, buffer: Option<(Texture, BindGroup)> */ }
impl LightPass {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self;
    pub(crate) fn buffer(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::Texture;
    pub(crate) fn set_tint(&self, queue: &wgpu::Queue, tint: [f32; 3]);
    pub(crate) fn apply(&self, pass: &mut wgpu::RenderPass<'_>);
}
```

**Steps:**
1. `sprite.wgsl`: add `fs_light`: `let t = masked_texel(in); let rgb = t.rgb * t.a * in.tint.rgb * in.tint.a;
   return vec4<f32>(rgb, 0.0);`.
2. `sprite_pass.rs`: a `light_pipeline = make_pipeline("lights", "fs_light", LIGHT_FORMAT, add)`
   where `add` is `BlendState { color: BlendComponent { src_factor: One, dst_factor: One, operation: Add }, alpha: same }`.
   `draw_lights` uses it through `draw_with`.
3. `light.wgsl`: a full-screen triangle as in `shadow.wgsl`. Bindings: 0 the light buffer
   (`texture_2d<f32>`, read with `textureLoad`, not filterable), 1 a uniform `struct { tint: vec4<f32> }`.
   Fragment: `let l = min(textureLoad(light, vec2<i32>(frag.xy), 0).rgb, vec3<f32>(1.0));
   let f = u.tint.rgb + (vec3<f32>(1.0) - u.tint.rgb) * l; return vec4<f32>(f, 1.0);`
4. `light_pass.rs`: as `ShadowPass`, with the buffer in `LIGHT_FORMAT` (render attachment and
   texture binding) and a 16-byte uniform buffer (`[r, g, b, 0.0]`, written by `set_tint`).
   The pipeline's target is `format` with this blend, which multiplies the frame by the output:
   `color: { src_factor: Zero, dst_factor: Src, operation: Add }`,
   `alpha: { src_factor: Zero, dst_factor: One, operation: Add }`.
5. `lib.rs`: add fields `lights: LightPass` (made beside `shadows`, with the same format
   argument) and `lighting: Lighting` (default). `set_lighting` stores it.
   In `encode`: the "sprites" pass draws `shadows..light_start(sprites)` (not to the end). Then,
   only when `self.lighting.tint != [1.0, 1.0, 1.0]`:
   a. `set_tint(queue, tint)`;
   b. a "light buffer" pass into the light buffer (frame size), cleared to transparent black,
      drawing `light_start..sprites.len()` with `draw_lights`;
   c. a "lighting" pass through the frame's non-sRGB view (`raw`, as the shadows use; make it
      once for both) calling `apply`.
   When the tint is `[1, 1, 1]` neither pass runs and the light sprites aren't drawn.
6. `light_start`: index of the first sprite with `SPRITE_LIGHT`, else `len`;
   `debug_assert!` that every sprite after it has the flag (as `shadow_run` does).
7. Update `Renderer::draw`'s doc: sprites are ground, shadows, the rest, then lights.

**Out of scope:** where light sprites come from (L4); the app crate.

**Acceptance:** unit tests in `lib.rs` for `light_start` (with `SpriteInstance::default()` and
flags): no lights → `len`; `[0, 0, LIGHT, LIGHT]` → 2; `[LIGHT]` → 0; `[SHADOW, 0, LIGHT]` → 2.
Then the build checks, and `cargo run --release -- --offline --offscreen <scratch>/day.png`
in `client/` still writes an image (the day path is unchanged).

---

## L3: Which lamps are lit, and the night tint

**Goal:** the world keeps the bridge's lamp hints, and a pure app module says whether a lamp is
lit (and its colour) and what the night tint is.

**Context:** read `client/crates/world/src/lib.rs` (`Entity`, `From<&EntityRecord>`,
`World::states`, its tests) and the bridge protocol (`Unleashed-Bridge/docs/PROTOCOL.md`, `ents`
and `st`): a powered lamp's record has `extra.lp` (bit 0 powered, bit 1 Always on; no `lp`
when unpowered) and optionally `extra.lc` (`0xRRGGBB`, when not white). Live `st` states
override the hints. `client/crates/app/src/belts.rs` is a small pure module of the same kind.

**Files:** `client/crates/world/src/lib.rs`; create `client/crates/app/src/lighting.rs`; add
`mod lighting;` to `client/crates/app/src/main.rs` (alphabetical, after `mod graphics;`), with
`#[allow(dead_code)] // used from brief L4` on that line.

**Interfaces:**
```rust
// world/src/lib.rs
/// A lamp's state as its entity record gave it (`extra.lp`, `extra.lc`): only for powered lamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampHint {
    pub always_on: bool,
    /// 0-1 RGB; None for plain white.
    pub colour: Option<[f32; 3]>,
}
pub struct Entity {
    // ...existing fields...
    /// Some for a powered lamp.
    pub lamp: Option<LampHint>,
}
/// `0xRRGGBB` to 0-1 RGB.
pub fn rgb(colour: i64) -> [f32; 3];

// app/src/lighting.rs
use unleashed_world::{LampHint, World};
/// A lit lamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LitLamp {
    /// 0-1 RGB; None for plain white.
    pub colour: Option<[f32; 3]>,
}
/// Whether the lamp `unit` is lit, and how. `darkness_on` / `darkness_off`: its prototype's.
pub fn lamp_light(world: &World, unit: u64, hint: Option<&LampHint>, darkness: f32, darkness_on: f32, darkness_off: f32) -> Option<LitLamp>;
/// The time of day and darkness to draw: `daytime` given (`--daytime`) → it, and the surface's
/// cycle's darkness at it; else the bridge's latest `sky`; else noon (0, 0).
pub fn sky_now(world: &World, daytime: Option<f32>) -> (f32, f32);
/// The night tint. `lut`: the night table's tint and its weight now; without one, grey `1 - darkness`.
pub fn tint(darkness: f32, lut: Option<([f32; 3], f32)>) -> [f32; 3];
```

**Steps:**
1. World: `rgb` gives `[((c >> 16) & 0xff) / 255, ((c >> 8) & 0xff) / 255, (c & 0xff) / 255]`
   as f32; use it in `World::states` in place of its closure. In `From<&EntityRecord>`:
   `lp = extra["lp"].as_u64()`; if `lp & 1 == 1` then `lamp = Some(LampHint { always_on: lp & 2 != 0,
   colour: extra["lc"].as_i64().filter(|c| *c >= 0).map(rgb) })`, else None.
2. `lamp_light`:
   - if `world.states` has `unit`: powered = state == 1; always on =
     `world.always_on.contains(&unit)`; colour = `world.lamp_colours.get(&unit).copied()`;
   - else if `hint` is Some: powered = true; always on and colour from the hint;
   - else None.
   Lit when powered and (always on, or `darkness >= (darkness_on + darkness_off) / 2`).
3. `sky_now` as documented (`world.day.darkness(d)` for a given daytime; `world.sky`'s
   `daytime` and `darkness` otherwise).
4. `tint`: with `Some((t, w))`, each channel `1 + (t[k] - 1) * w`; with None,
   `[1 - darkness; 3]`.
5. Module doc for `lighting.rs`: two or three lines on what it decides.

**Out of scope:** drawing; graphics; `main.rs` beyond the `mod` line.

**Acceptance:**
- World tests (beside the copper-wire ones, with `record(...)`): `{"lp": 1}` → `Some(LampHint {
  always_on: false, colour: None })`; `{"lp": 3, "lc": 16744448}` (0xff8000) →
  `always_on: true, colour: Some([1.0, 128.0 / 255.0, 0.0])`; `{"lp": 0}`, `{"lp": 2}` and
  no extra → None. `rgb(0x0000ff) == [0.0, 0.0, 1.0]`.
- App tests in `lighting.rs`, with `World::default()` and its pub fields set directly
  (on 0.5, off 0.3, so the threshold is 0.4):
  - nothing known → None;
  - hint `{false, None}`, darkness 0.85 → `Some(LitLamp { colour: None })`; darkness 0.2 → None;
  - hint `{true, Some(c)}`, darkness 0 → `Some(LitLamp { colour: Some(c) })`;
  - `states[7] = 0` with a hint → None (the live state wins);
  - `states[7] = 1`, `lamp_colours[7] = [1, 0, 0]`, darkness 0.5 → `Some` with that colour;
    the same at darkness 0.3 → None; with `always_on` holding 7, at darkness 0.0 → Some.
  - `sky_now(&World::default(), None) == (0.0, 0.0)`; with `Some(0.5)` → `(0.5, 0.85)`
    (within 1e-5); with `world.sky = Some(Sky { daytime: 0.3, darkness: 0.4 })` and None →
    `(0.3, 0.4)`.
  - `tint(0.85, Some(([0.2, 0.3, 0.4], 1.0))) == [0.2, 0.3, 0.4]`; weight 0.5 →
    `[0.6, 0.65, 0.7]` (within 1e-6); `tint(0.85, None)` → `[0.15; 3]` (within 1e-6);
    `tint(0.0, None) == [1.0; 3]`.

---

## L4: Lamps and lights in the client, and `--daytime`

**Goal:** the client draws lit lamps, their light and every light/glow layer at night, tints
the frame by the time of day, and takes `--daytime D` (for captures).

**Context:** needs L1-L3 merged. Read `client/crates/app/src/graphics.rs` (`Graphics::prepare`,
`layers`, `push_layer`, `place`, `SortKey`, `SHADOW_PASS`), `client/crates/app/src/game.rs`
(`scene`, its `draw` closure), `client/crates/app/src/main.rs` (`Options`, `parse_args`,
`USAGE`, the frame loop's `renderer.draw`), `client/crates/app/src/offscreen.rs`, and
`client/crates/app/src/lighting.rs` (L3).

**Files:** `client/crates/app/src/graphics.rs`, `game.rs`, `main.rs`, `offscreen.rs`,
`lighting.rs` (remove the `allow(dead_code)` in `main.rs`).

**Interfaces:**
```rust
// graphics.rs
const LIGHT_PASS: u8 = 3; // sorts after everything; pushed with SPRITE_LIGHT
pub struct Placed<'a> {
    // ...existing fields...
    /// A lit lamp (`lighting::lamp_light`).
    pub lit: Option<LitLamp>,
}
impl Graphics {
    /// Whether lights are drawn (it's night: the tint isn't 1, 1, 1). Set by `Game::scene`.
    pub night: bool,   // a pub field
}
// game.rs
impl Game {
    /// `--daytime`: draw this time of day instead of the bridge's.
    pub daytime: Option<f32>,   // a pub field, None from connect()
    /// The lighting worked out by the last `scene`.
    pub fn lighting(&self) -> unleashed_render::Lighting;
}
// offscreen.rs Request: pub daytime: Option<f32>
```

**Steps:**
1. `Graphics::prepare`, where the db is made (beside the wires): when
   `db.daytime_lut` has a `night_file`, `load_lut(&install, file)` and set
   `db.night_tint = Some(night_tint(img.as_raw(), img.width(), img.height()))`; on error
   `log::warn!("night drawn grey: {e:#}")`.
2. `graphics.rs`:
   - `push_layer`'s flags: `SPRITE_SHADOW` for `SHADOW_PASS`, `SPRITE_LIGHT` for `LIGHT_PASS`,
     else 0.
   - A second cache like `layers`, `light_layers(name, sel)`, holding the resolved layers whose
     kind is `Light` or `Glow` (additive ones included).
   - In `place`, after the main layers: if `self.night`, push each light layer at its centre
     and size with key `(LIGHT_PASS, render_layer, e.y, e.x, i)`.
   - If `e.lit` is Some and the entity's `EntityGraphics::lamp` is Some: let `c` be the colour
     or `[1, 1, 1]`. Push each `picture_on` layer normally (key `pass(false)`, indices after the
     main layers'), tint = layer tint times `c` (RGB). If `self.night`, push the same layers
     again with `LIGHT_PASS`, and the `light` (if any): `push_layer(&light.picture, (ex +
     shift x, ey + shift y), [light.size, light.size], 0.0, [c[0] * light.intensity, c[1] * ..,
     c[2] * .., 1.0], (LIGHT_PASS, ..), out)`. Light sprites don't count towards `drawn`.
3. `game.rs` `scene`, first: `let (daytime, darkness) = lighting::sky_now(&self.world, self.daytime);`
   `lut` = the db's `daytime_lut` and `night_tint`, both Some → `Some((tint, lut.weight(daytime)))`;
   `let tint = lighting::tint(darkness, lut);` store `Lighting { tint }` in a new field
   (returned by `lighting()`), and set `graphics.night = tint != [1.0; 3]`.
   The `draw` closure takes one more argument, `lit: Option<LitLamp>`, put into `Placed`
   (and into the belt caps' copies as None). For chunk entities whose proto `kind == "lamp"` and
   whose graphics have a `lamp`: `lighting::lamp_light(w, e.unit, e.lamp.as_ref(), darkness,
   lamp.darkness_on, lamp.darkness_off)`; everything else (movers, the player) passes None.
   Look the lamp's thresholds up before the closure borrows the graphics mutably, as the
   poles are (a small `HashMap<u32, (f32, f32)>` by proto id is fine).
4. `main.rs`: `--daytime D` (f32; error "--daytime needs a value"), `Options::daytime`,
   a USAGE line `  --daytime D               Draw this time of day (0 noon, 0.5 midnight) instead of the game's`;
   set `game.daytime = opts.daytime` after connecting; call `renderer.set_lighting(game.lighting())`
   right before `renderer.draw`. Pass it into `offscreen::Request { daytime, .. }`.
5. `offscreen.rs`: set `game.daytime = req.daytime` after connecting; `renderer.set_lighting(game.lighting())`
   before each `capture`.

**Out of scope:** machine working states; other entities' `light` fields; flicker.

**Acceptance:** build checks; `cargo run --release -- --offline --offscreen <scratch>/day.png`
still works; a unit test in `graphics.rs` is not needed. The tester then runs
`capture.py --scene lamps --daytime 0.5` and `--daytime 0` against the game.
