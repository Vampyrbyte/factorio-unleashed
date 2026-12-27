// Test grid for presentation work: Factorio-style tiles (checkerboard), tile lines when zoomed in,
// and chunk borders every 32 tiles. Each pixel's world position is computed from the camera, so
// panning is exact at any refresh rate and any distance from the origin.

struct Camera {
    // Integer tile of the camera centre, and the fraction within it. Split so that f32 keeps
    // sub-pixel precision a million tiles out.
    tile: vec2<i32>,
    frac: vec2<f32>,
    // Physical pixels per tile (32 at Factorio's zoom 1).
    pixels_per_tile: f32,
    // Game time in ticks (unused here).
    ticks: f32,
    // Render target size in physical pixels.
    viewport: vec2<f32>,
}

@group(0) @binding(0) var<uniform> cam: Camera;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Offset of this pixel's centre from the camera centre, in tiles.
    let offset = (frag.xy - cam.viewport * 0.5) / cam.pixels_per_tile;
    let local = cam.frac + offset;
    let whole = floor(local);
    let tile = cam.tile + vec2<i32>(whole);
    let within = local - whole; // 0..1 inside the tile

    let checker = ((tile.x + tile.y) & 1) == 0;
    var colour = select(vec3<f32>(0.20, 0.22, 0.18), vec3<f32>(0.24, 0.26, 0.21), checker);

    // One physical pixel, in tile units.
    let px = 1.0 / cam.pixels_per_tile;

    // Tile edges, when tiles are big enough for lines not to swamp them.
    if (cam.pixels_per_tile >= 12.0 && (within.x < px || within.y < px)) {
        colour = colour * 0.75;
    }

    // Chunk borders (32 tiles), drawn on the tile's west/north edge.
    let chunk_x = (tile.x & 31) == 0 && within.x < px;
    let chunk_y = (tile.y & 31) == 0 && within.y < px;
    if (chunk_x || chunk_y) {
        colour = vec3<f32>(0.55, 0.45, 0.15);
    }

    // The map origin's axes.
    if ((tile.x == 0 && within.x < px * 2.0) || (tile.y == 0 && within.y < px * 2.0)) {
        colour = vec3<f32>(0.75, 0.25, 0.20);
    }

    return vec4<f32>(colour, 1.0);
}
