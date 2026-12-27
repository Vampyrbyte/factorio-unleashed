// Lays the ghost buffer over the frame, once: every ghost piece went into it (sprite.wgsl's
// fs_ghost), so where they overlap they don't add up. Drawn through the frame's own view, so the
// blend is in linear light. (The sprites are blended in display values: see sprite.wgsl's fs_sprite.)
// Only the build previews come here; a placed ghost is an ordinary sprite.

@group(0) @binding(0) var ghosts: texture_2d<f32>;

// How much of the ground a ghost covers. Measured on the capture scene "ghosts" (2026-12-06, see
// sprite.wgsl's fs_ghost): fitted to the game's ghost pixels over its own ground, the best fit is 0.9,
// and where the picture is black the game's ghost shows almost none of the ground (a red channel of
// 0.015 over ground at 0.09). The ghosts look see-through because they are bright, not because they are thin.
const GHOST_ALPHA: f32 = 0.9;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Premultiplied: the colour and its coverage are both scaled.
    return textureLoad(ghosts, vec2<i32>(frag.xy), 0) * GHOST_ALPHA;
}
