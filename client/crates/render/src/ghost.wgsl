// Lays the ghost buffer over the frame, once: every ghost piece went into it (sprite.wgsl's
// fs_ghost), so where they overlap they don't add up. Drawn through the frame's own view, so the
// blend is in linear light, as the sprites' are.

@group(0) @binding(0) var ghosts: texture_2d<f32>;

// How see-through a ghost is: the game's ghosts show about half the ground beneath them.
const GHOST_ALPHA: f32 = 0.5;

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
