// Darkens the frame by the shadow buffer, once: all shadows were composited there first (max of
// their coverage), so where shadows overlap the ground isn't darkened twice, as in the game.
// Drawn through a non-sRGB view, so the darkening is a factor on display values.

@group(0) @binding(0) var shadows: texture_2d<f32>;

// How much a fully covered pixel darkens: the game's shadows leave about 54% of the ground's
// display value (measured on sand in its screenshots).
const STRENGTH: f32 = 0.46;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let coverage = textureLoad(shadows, vec2<i32>(frag.xy), 0).r;
    return vec4<f32>(0.0, 0.0, 0.0, coverage * STRENGTH);
}
