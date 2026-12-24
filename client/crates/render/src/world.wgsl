// World passes for Phase 0: chunk tiles in their map colours (one texel per tile, from an atlas),
// and entities as boxes in their map colours. Real sprites replace both in step 3.
//
// Positions arrive as an integer tile plus a fraction, and are made relative to the camera in
// integers first, so f32 keeps sub-pixel precision anywhere on the map.

struct Camera {
    tile: vec2<i32>,
    frac: vec2<f32>,
    pixels_per_tile: f32,
    ticks: f32,
    viewport: vec2<f32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var tile_atlas: texture_2d<f32>;
@group(1) @binding(1) var tile_sampler: sampler;

const ATLAS_SLOTS: f32 = 64.0; // slots per atlas row; each slot is one chunk (32x32 texels)

fn to_clip(tile: vec2<i32>, offset: vec2<f32>) -> vec4<f32> {
    let rel = vec2<f32>(tile - cam.tile) + offset - cam.frac;
    let px = rel * cam.pixels_per_tile;
    let ndc = px / (cam.viewport * 0.5);
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

fn corner(i: u32) -> vec2<f32> {
    // Two triangles: (0,0) (1,0) (0,1) / (0,1) (1,0) (1,1)
    var c = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    return c[i];
}

struct ChunkOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_chunk(@builtin(vertex_index) vi: u32, @location(0) chunk: vec2<i32>, @location(1) slot: u32) -> ChunkOut {
    let c = corner(vi);
    var out: ChunkOut;
    out.pos = to_clip(chunk * 32, c * 32.0);
    let slot_xy = vec2<f32>(f32(slot % 64u), f32(slot / 64u));
    out.uv = (slot_xy + c) / ATLAS_SLOTS;
    return out;
}

@fragment
fn fs_chunk(in: ChunkOut) -> @location(0) vec4<f32> {
    return textureSample(tile_atlas, tile_sampler, in.uv);
}

struct BoxOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) local: vec2<f32>,
    @location(2) size_px: vec2<f32>,
}

@vertex
fn vs_box(
    @builtin(vertex_index) vi: u32,
    @location(0) tile: vec2<i32>,
    @location(1) min_offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) colour: vec4<f32>,
) -> BoxOut {
    let c = corner(vi);
    var out: BoxOut;
    out.pos = to_clip(tile, min_offset + c * size);
    out.colour = colour;
    out.local = c * size * cam.pixels_per_tile;
    out.size_px = size * cam.pixels_per_tile;
    return out;
}

@fragment
fn fs_box(in: BoxOut) -> @location(0) vec4<f32> {
    // A one-pixel darker outline, so neighbouring boxes stay distinguishable.
    let edge = min(min(in.local.x, in.local.y), min(in.size_px.x - in.local.x, in.size_px.y - in.local.y));
    var c = in.colour;
    if (edge < 1.0) {
        c = vec4<f32>(c.rgb * 0.5, 1.0);
    }
    return c;
}
