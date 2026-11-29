// The night lighting pass. The frame was drawn into the night scene (display values). Each pixel
// is mapped through the night colour table (by lut_weight), multiplied by the darkness (grey) when
// there's no table, and lifted back to its scene colour by the light buffer, where lights fell.
// Drawn through a non-sRGB view, so every value is a display value, as the shadows are.

@group(0) @binding(0) var light: texture_2d<f32>;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var lut: texture_3d<f32>;
@group(0) @binding(3) var lut_sampler: sampler;

struct Params {
    // The table's weight (0 by day, 1 at night), and the darkness used without a table.
    lut_weight: f32,
    grey: f32,
    _pad: vec2<f32>,
}

@group(0) @binding(4) var<uniform> u: Params;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(frag.xy);
    let c = textureLoad(scene, p, 0).rgb;
    // The table's texel centres sit at (i + 0.5) / 16, so an input of k / 15 lands on texel k.
    let night = textureSampleLevel(lut, lut_sampler, c * (15.0 / 16.0) + vec3<f32>(0.5 / 16.0), 0.0).rgb;
    let unlit = mix(c, night, u.lut_weight) * (1.0 - u.grey);
    let l = min(textureLoad(light, p, 0).rgb, vec3<f32>(1.0));
    return vec4<f32>(mix(unlit, c, l), 1.0);
}
