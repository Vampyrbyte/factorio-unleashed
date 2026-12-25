// The interface's pictures: textured rectangles in the window's pixels, drawn one after another over the lit
// scene. Drawn through the frame's non-sRGB view, so the picture's values are display values, as the
// overlay's are. The pictures are straight alpha, blended over the frame in the order given.

struct Screen {
    // The window's size in pixels.
    size: vec2<f32>,
    _pad: vec2<f32>,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(0) @binding(2) var<uniform> screen: Screen;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
    @location(2) tint: vec4<f32>,
}

// Six vertices make the rectangle `at` .. `at + size`, as two triangles.
@vertex
fn vs_main(
    @builtin(vertex_index) v: u32,
    @location(0) at: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv_min: vec2<f32>,
    @location(3) uv_max: vec2<f32>,
    @location(4) layer: u32,
    @location(5) tint: vec4<f32>,
) -> Out {
    let corner = vec2<f32>(f32(v == 1u || v == 4u || v == 5u), f32(v == 2u || v == 3u || v == 5u));
    let px = at + size * corner;
    var out: Out;
    out.pos = vec4<f32>(px.x / screen.size.x * 2.0 - 1.0, 1.0 - px.y / screen.size.y * 2.0, 0.0, 1.0);
    out.uv = mix(uv_min, uv_max, corner);
    out.layer = layer;
    out.tint = tint;
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    return textureSample(atlas, atlas_sampler, in.uv, in.layer) * in.tint;
}
