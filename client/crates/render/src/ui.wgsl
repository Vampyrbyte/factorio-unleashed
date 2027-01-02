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
    @location(3) @interpolate(flat) invert: f32,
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
    @location(6) invert: f32,
    @location(7) turn: vec3<f32>,
) -> Out {
    let corner = vec2<f32>(f32(v == 1u || v == 4u || v == 5u), f32(v == 2u || v == 3u || v == 5u));
    let corner_px = at + size * corner;
    // A turned quad turns its corners round the point `turn.yz` by the angle `turn.x`, clockwise on the screen (the
    // y axis points down). Zero turns the corner nowhere.
    let rel = corner_px - turn.yz;
    let c = cos(turn.x);
    let s = sin(turn.x);
    let px = turn.yz + vec2<f32>(rel.x * c - rel.y * s, rel.x * s + rel.y * c);
    var out: Out;
    out.pos = vec4<f32>(px.x / screen.size.x * 2.0 - 1.0, 1.0 - px.y / screen.size.y * 2.0, 0.0, 1.0);
    out.uv = mix(uv_min, uv_max, corner);
    out.layer = layer;
    out.tint = tint;
    out.invert = invert;
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    var colour = textureSample(atlas, atlas_sampler, in.uv, in.layer);
    // An inverted picture turns its colours round, its alpha kept, before the tint.
    if in.invert > 0.5 {
        colour = vec4<f32>(1.0 - colour.rgb, colour.a);
    }
    return colour * in.tint;
}
