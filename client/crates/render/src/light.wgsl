// Lifts the night tint where lights fell: the light buffer holds the lights' added colour, and
// each pixel's factor is the tint plus the rest of the way to 1 by the light (capped at 1). Drawn
// through a non-sRGB view, so the factor multiplies display values, as the shadows do.

@group(0) @binding(0) var light: texture_2d<f32>;

struct Tint {
    // The night tint in rgb; w unused.
    tint: vec4<f32>,
}

@group(0) @binding(1) var<uniform> u: Tint;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let l = min(textureLoad(light, vec2<i32>(frag.xy), 0).rgb, vec3<f32>(1.0));
    let f = u.tint.rgb + (vec3<f32>(1.0) - u.tint.rgb) * l;
    return vec4<f32>(f, 1.0);
}
