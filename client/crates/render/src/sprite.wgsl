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
    return out;
}

/// The texel, with the mask applied.
fn masked_texel(in: Out) -> vec4<f32> {
    var texel = textureSample(atlas, atlas_sampler, in.uv, in.layer);
    // Sampled unconditionally: textureSample must stay in uniform control flow.
    let mask = textureSample(atlas, atlas_sampler, in.mask_uv, in.mask_layer).r;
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

// A tint's colour as the game means it. The game multiplies a sprite by its tint in display values (a
// tree's red leaves are the grey leaves times the tint as written), but the atlas samples as linear and
// the frame is encoded afterwards, so a plain multiply here lifts a tint's weak channels (a red's green
// by about 1.7x). The tint's hue (each channel over the brightest) is decoded; its brightness is kept,
// so grey and premultiplied tints (fades, smoke) are unchanged.
fn display_tint(rgb: vec3<f32>) -> vec3<f32> {
    let m = max(max(rgb.r, rgb.g), rgb.b);
    if m <= 0.0 {
        return rgb;
    }
    return srgb_decode(min(rgb / m, vec3<f32>(1.0))) * m;
}

// The frame's sprites, premultiplied: an additive sprite has alpha 0, so the blend adds it. The tint's
// hue is corrected first (`display_tint`).
@fragment
fn fs_sprite(in: Out) -> @location(0) vec4<f32> {
    let texel = masked_texel(in);
    let t = vec4<f32>(texel.rgb * display_tint(in.tint.rgb), texel.a * in.tint.a);
    let a = select(t.a, 0.0, (in.flags & FLAG_ADDITIVE) != 0u);
    return vec4<f32>(t.rgb * t.a, a);
}

// Shadows go into the shadow buffer as coverage only (max-blended, so overlaps don't add up); the
// buffer darkens the frame once (shadow.wgsl).
@fragment
fn fs_shadow(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(masked_texel(in).a);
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
