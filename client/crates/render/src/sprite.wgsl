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

const FLAG_MASKED: u32 = 2u;
const FLAG_ADDITIVE: u32 = 8u;
// A placed ghost (not a preview): drawn among the frame's sprites, blended as a translucent ghost (fs_sprite).
const FLAG_GHOST_PLACED: u32 = 32u;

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
    @location(4) mask_uv: vec2<f32>,
    @location(5) @interpolate(flat) mask_layer: u32,
    // The frame's and the mask's uv rectangles (min.xy, max.xy), to keep samples inside them.
    @location(6) @interpolate(flat) uv_rect: vec4<f32>,
    @location(7) @interpolate(flat) mask_rect: vec4<f32>,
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
    @location(8) mask_uv_min: vec2<f32>,
    @location(9) mask_uv_max: vec2<f32>,
    @location(10) mask_layer: u32,
    @location(11) rotation: f32,
) -> Out {
    let c = corner(vi);
    // Turned about the sprite's centre (clockwise on screen: y points down).
    let local = (c - vec2<f32>(0.5)) * size;
    let cs = cos(rotation);
    let sn = sin(rotation);
    let turned = vec2<f32>(local.x * cs - local.y * sn, local.x * sn + local.y * cs);
    let rel = vec2<f32>(tile - cam.tile) + offset + 0.5 * size + turned - cam.frac;
    let ndc = rel * cam.pixels_per_tile / (cam.viewport * 0.5);
    var out: Out;
    out.pos = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uv = mix(uv_min, uv_max, c);
    out.layer = layer;
    out.flags = flags;
    out.tint = tint;
    out.mask_uv = mix(mask_uv_min, mask_uv_max, c);
    out.mask_layer = mask_layer;
    out.uv_rect = vec4<f32>(min(uv_min, uv_max), max(uv_min, uv_max));
    out.mask_rect = vec4<f32>(min(mask_uv_min, mask_uv_max), max(mask_uv_min, mask_uv_max));
    return out;
}

/// `uv` on its texel's centre when magnified, as the game draws a zoomed-in view (crisp texels);
/// minified it is `uv`, filtered. Each pixel then takes one texel by the world point it shows, so
/// two overlapping sprites whose art meets at a texel edge (belt pieces at a tile boundary) never
/// both half-cover a pixel there, which let the ground show through as a line.
fn sharp(uv: vec2<f32>) -> vec2<f32> {
    let dims = vec2<f32>(textureDimensions(atlas));
    let t = uv * dims;
    let magnified = fwidth(t) < vec2<f32>(1.0);
    return select(t, floor(t) + 0.5, magnified) / dims;
}

/// `uv` kept half a texel inside `rect` (min.xy, max.xy): filtering at a frame's edge then doesn't
/// take in what lies beside it in the atlas (transparent padding or another frame), which showed as
/// a faint line between tiled sprites such as belt pieces when the camera sat between pixels.
fn inside(uv: vec2<f32>, rect: vec4<f32>) -> vec2<f32> {
    let half_texel = 0.5 / vec2<f32>(textureDimensions(atlas));
    let lo = rect.xy + half_texel;
    let hi = max(rect.zw - half_texel, lo);
    return clamp(uv, lo, hi);
}

/// The texel, with the mask applied.
fn masked_texel(in: Out) -> vec4<f32> {
    var texel = textureSample(atlas, atlas_sampler, inside(sharp(in.uv), in.uv_rect), in.layer);
    // Sampled unconditionally: textureSample must stay in uniform control flow.
    let mask = textureSample(atlas, atlas_sampler, inside(sharp(in.mask_uv), in.mask_rect), in.mask_layer).r;
    if ((in.flags & FLAG_MASKED) != 0u) {
        texel.a *= mask;
    }
    return texel;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    return masked_texel(in) * in.tint;
}

// The linear value of an sRGB-encoded colour, per channel.
fn srgb_decode(x: vec3<f32>) -> vec3<f32> {
    let lo = x / 12.92;
    let hi = pow((x + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, x <= vec3<f32>(0.04045));
}

// A tint's colour as the game means it, for the terrain (fs_terrain) and the held ghost previews (fs_ghost),
// which blend in linear light. The game multiplies a sprite by its tint in display values (a tree's red
// leaves are the grey leaves times the tint as written), but the atlas samples as linear and the frame is
// encoded afterwards, so a plain multiply here lifts a tint's weak channels (a red's green by about 1.7x).
// The other sprites blend in display values and use the tint as written (fs_sprite). The tint's hue (each channel over the brightest) is decoded; its brightness is kept,
// so grey and premultiplied tints (fades, smoke) are unchanged.
fn display_tint(rgb: vec3<f32>) -> vec3<f32> {
    let m = max(max(rgb.r, rgb.g), rgb.b);
    if m <= 0.0 {
        return rgb;
    }
    return srgb_decode(min(rgb / m, vec3<f32>(1.0))) * m;
}

// The terrain's sprites, premultiplied: an additive sprite has alpha 0, so the blend adds it. The tint's
// hue is corrected first (`display_tint`). Drawn through the sRGB view, so the blend is in linear light.
@fragment
fn fs_terrain(in: Out) -> @location(0) vec4<f32> {
    let texel = masked_texel(in);
    let t = vec4<f32>(texel.rgb * display_tint(in.tint.rgb), texel.a * in.tint.a);
    let a = select(t.a, 0.0, (in.flags & FLAG_ADDITIVE) != 0u);
    return vec4<f32>(t.rgb * t.a, a);
}

// The placed ghost's colour, in display values: the game's ghost tint (the tint as written) times
// LIFT + GAIN * s, with s halfway between the picture's grey luminance and its own colour (both in display
// values). Measured on 2026-12-24 from the game's ghosts beside real ones, over dark, white and grass ground:
// the game's ghosts are 0.63 opaque, so the tint's alpha is used as it is (see building.rs).
const PLACED_GHOST_LIFT: vec3<f32> = vec3<f32>(-0.02, 0.26, 0.26);
const PLACED_GHOST_GAIN: vec3<f32> = vec3<f32>(0.55, 1.17, 1.11);

// The frame's sprites, premultiplied in display values: the colour is the texel encoded back from the linear
// value the sampler gave, times the tint as written (not clamped: smoke and the too-far tint go over 1). An
// additive sprite has alpha 0, so the blend adds it. A placed ghost (FLAG_GHOST_PLACED) takes its own colour.
@fragment
fn fs_sprite(in: Out) -> @location(0) vec4<f32> {
    let texel = masked_texel(in);
    if ((in.flags & FLAG_GHOST_PLACED) != 0u) {
        let d = srgb_encode(texel.rgb);
        let s = mix(vec3<f32>(dot(d, vec3<f32>(0.2126, 0.7152, 0.0722))), d, 0.5);
        let c = clamp(in.tint.rgb * (PLACED_GHOST_LIFT + PLACED_GHOST_GAIN * s), vec3<f32>(0.0), vec3<f32>(1.0));
        let a = texel.a * in.tint.a;
        return vec4<f32>(c * a, a);
    }
    let a = texel.a * in.tint.a;
    return vec4<f32>(srgb_encode(texel.rgb) * in.tint.rgb * a, select(a, 0.0, (in.flags & FLAG_ADDITIVE) != 0u));
}

// Shadows go into the shadow buffer as coverage only (max-blended, so overlaps don't add up); the
// buffer darkens the frame once (shadow.wgsl).
@fragment
fn fs_shadow(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(masked_texel(in).a);
}

// Ghosts go into the ghost buffer, which is laid over the frame once (ghost.wgsl): the texel's
// luminance, lifted off black, in the tint's hue, premultiplied. The tint's alpha isn't used: the whole
// layer's transparency is applied once, so overlapping pieces don't darken each other.
//
// Measured on the capture scene "ghosts" (2026-12-06; a chest, an inserter and an assembling machine 2
// as ghosts on grass, against the same real entities and the bare ground, 9466 pixels, fitted in
// linear light by least squares to the game's screenshot): a ghost pixel is the shade
// GHOST_LIFT + (1 - GHOST_LIFT) * l (l the texel's luminance), times the game's ghost tint times GHOST_GAIN.
const GHOST_LIFT: f32 = 0.05;
// The fitted colour over the decoded ghost tint (147, 168, 255): the game's ghosts push green up and
// red down further than the tint alone does (a fitted colour of 0.14, 0.76, 1.15 in linear light).
const GHOST_GAIN: vec3<f32> = vec3<f32>(0.47, 1.93, 1.155);
// How much of the texel's own colour a ghost keeps, 0 to 1: 0 is the grey luminance alone, 1 is the
// full colour. Swept on the capture scene "ghosts" (2026-12-07, 0 to 1 in quarters): 0.5 has the
// lowest MAE (9.78 against 9.99 for 0) and the belt's arrows keep a green-teal of their own colour, as
// the game's do. UNLEASHED_GHOST_KEEP overrides it when the shader is built (sprite_pass.rs
// `sprite_source`), so the line below must stay in this exact form.
const GHOST_KEEP: f32 = 0.5;

@fragment
fn fs_ghost(in: Out) -> @location(0) vec4<f32> {
    let texel = masked_texel(in);
    let l = dot(texel.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shade_rgb = mix(vec3<f32>(l), texel.rgb, GHOST_KEEP);
    let shade = mix(vec3<f32>(GHOST_LIFT), vec3<f32>(1.0), shade_rgb);
    let colour = min(shade * GHOST_GAIN * display_tint(in.tint.rgb), vec3<f32>(1.0));
    return vec4<f32>(colour * texel.a, texel.a);
}

// Overlays in display values (supply areas), drawn through the frame's non-sRGB view: the texel's
// colour encoded back from the linear value the sampler gave, times the tint as written, premultiplied.
@fragment
fn fs_display(in: Out) -> @location(0) vec4<f32> {
    let texel = masked_texel(in);
    let a = texel.a * in.tint.a;
    return vec4<f32>(srgb_encode(texel.rgb) * in.tint.rgb * a, a);
}

// The sRGB encoding of a linear colour, per channel: the light buffer holds display values.
fn srgb_encode(x: vec3<f32>) -> vec3<f32> {
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(hi, lo, x <= vec3<f32>(0.0031308));
}

// Lights go into the light buffer as additive display colour: the texel's colour (encoded back from
// the linear value the sampler gave), scaled by its alpha and the sprite's tint (light.wgsl lifts
// the night colours by it).
@fragment
fn fs_light(in: Out) -> @location(0) vec4<f32> {
    let t = masked_texel(in);
    let rgb = srgb_encode(t.rgb) * t.a * in.tint.rgb * in.tint.a;
    return vec4<f32>(rgb, 0.0);
}
