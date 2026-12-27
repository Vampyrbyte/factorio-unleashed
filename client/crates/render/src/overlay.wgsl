// Lays a picture over the finished frame, and darkens the frame under it first. Drawn in the window's
// pixels, through the frame's non-sRGB view, so the colours are display values, as the other passes'
// are. The picture is straight alpha.

struct Params {
    // The picture's top left corner in the window's pixels.
    at: vec2<f32>,
    // How much the frame under the picture is darkened: 0 to 1, as black over it.
    dim: f32,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// Black over the whole frame, with the dim as its alpha.
@fragment
fn fs_dim() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, params.dim);
}

// The picture over the frame, where it is.
@fragment
fn fs_picture(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy - params.at));
    let size = vec2<i32>(textureDimensions(picture));
    if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
        discard;
    }
    return textureLoad(picture, p, 0);
}
