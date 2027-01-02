// The map's pictures: black rectangles, chunks of the game's chart and dots, drawn in the window's pixels through
// the frame's non-sRGB view, so the values are display values. A chunk is read texel by texel with textureLoad, so
// neighbouring chunks never bleed into each other. Where a pixel covers more than one texel, it averages four
// samples a quarter of a pixel off its centre, each kept inside its own chunk.

struct Screen {
    // The window's size in pixels.
    size: vec2<f32>,
    _pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var charts: texture_2d<f32>;

// A slot that means black: the rectangle under a map, before its chunks.
const SLOT_BLACK: u32 = 0xFFFFFFFFu;

// Tiles along a chunk's side, and the slots along a row of the texture.
const CHUNK: i32 = 32;
const ROW: u32 = 64u;

struct Quad {
    @builtin(position) pos: vec4<f32>,
    // 0 to 1 across the rectangle.
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) slot: u32,
    @location(2) @interpolate(flat) bright: f32,
}

fn to_clip(px: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(px.x / screen.size.x * 2.0 - 1.0, 1.0 - px.y / screen.size.y * 2.0, 0.0, 1.0);
}

// Six vertices make a rectangle, as two triangles.
fn corner(v: u32) -> vec2<f32> {
    return vec2<f32>(f32(v == 1u || v == 4u || v == 5u), f32(v == 2u || v == 3u || v == 5u));
}

@vertex
fn vs_quad(
    @builtin(vertex_index) v: u32,
    @location(0) at: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) slot: u32,
    @location(3) bright: f32,
) -> Quad {
    var out: Quad;
    out.pos = to_clip(at + size * corner(v));
    out.uv = corner(v);
    out.slot = slot;
    out.bright = bright;
    return out;
}

// The texel of a slot at `uv` (0 to 1 across its chunk), clamped to the chunk.
fn texel(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    let origin = vec2<i32>(i32(slot % ROW), i32(slot / ROW)) * CHUNK;
    let t = clamp(vec2<i32>(floor(uv * f32(CHUNK))), vec2<i32>(0), vec2<i32>(CHUNK - 1));
    return textureLoad(charts, origin + t, 0);
}

@fragment
fn fs_quad(in: Quad) -> @location(0) vec4<f32> {
    // The derivatives come first, in uniform control flow.
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    if in.slot == SLOT_BLACK {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let span = (abs(dx) + abs(dy)) * f32(CHUNK);
    var colour: vec4<f32>;
    if max(span.x, span.y) > 1.0 {
        let q = 0.25;
        colour = (texel(in.slot, in.uv + (-dx - dy) * q) + texel(in.slot, in.uv + (dx - dy) * q)
            + texel(in.slot, in.uv + (-dx + dy) * q) + texel(in.slot, in.uv + (dx + dy) * q)) * 0.25;
    } else {
        colour = texel(in.slot, in.uv);
    }
    return vec4<f32>(colour.rgb * in.bright, 1.0);
}

struct Dot {
    @builtin(position) pos: vec4<f32>,
    @location(0) centre: vec2<f32>,
    @location(1) @interpolate(flat) radius: f32,
    @location(2) @interpolate(flat) colour: vec4<f32>,
}

@vertex
fn vs_dot(
    @builtin(vertex_index) v: u32,
    @location(0) at: vec2<f32>,
    @location(1) radius: f32,
    @location(2) colour: vec4<f32>,
) -> Dot {
    // The square round the dot, a pixel wider than its radius for the soft edge.
    let reach = radius + 1.0;
    var out: Dot;
    out.pos = to_clip(at + (corner(v) * 2.0 - 1.0) * reach);
    out.centre = at;
    out.radius = radius;
    out.colour = colour;
    return out;
}

@fragment
fn fs_dot(in: Dot) -> @location(0) vec4<f32> {
    // Full inside the radius, fading over one pixel at its edge.
    let d = distance(in.pos.xy, in.centre);
    let cover = clamp(in.radius + 0.5 - d, 0.0, 1.0);
    return vec4<f32>(in.colour.rgb, in.colour.a * cover);
}
