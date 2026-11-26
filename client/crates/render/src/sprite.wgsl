// Sprites from the atlas (a 2D texture array). Positions are int tile + fraction relative to the
// camera, as in world.wgsl.

struct Camera {
    tile: vec2<i32>,
    frac: vec2<f32>,
    pixels_per_tile: f32,
    _pad: f32,
    viewport: vec2<f32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var atlas: texture_2d_array<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

const FLAG_SHADOW: u32 = 1u;

fn corner(i: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    return c[i];
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
    @location(2) @interpolate(flat) flags: u32,
    @location(3) tint: vec4<f32>,
}

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) tile: vec2<i32>,
    @location(1) offset: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) uv_min: vec2<f32>,
    @location(4) uv_max: vec2<f32>,
    @location(5) layer: u32,
    @location(6) flags: u32,
    @location(7) tint: vec4<f32>,
) -> Out {
    let c = corner(vi);
    let rel = vec2<f32>(tile - cam.tile) + offset + c * size - cam.frac;
    let ndc = rel * cam.pixels_per_tile / (cam.viewport * 0.5);
    var out: Out;
    out.pos = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uv = mix(uv_min, uv_max, c);
    out.layer = layer;
    out.flags = flags;
    out.tint = tint;
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas, atlas_sampler, in.uv, in.layer);
    if ((in.flags & FLAG_SHADOW) != 0u) {
        // Shadows: darkening only, by the sprite's coverage. (Placeholder: Factorio composites all
        // shadows in a buffer of their own first, so overlapping shadows don't darken twice.)
        return vec4<f32>(0.0, 0.0, 0.0, texel.a * 0.5);
    }
    return texel * in.tint;
}
