//! Sprites: a texture-array atlas filled on demand (shelf packing, edges extruded by a pixel so
//! linear filtering doesn't bleed between neighbours), and an instanced draw in caller order.
//!
//! Terrain uses the same atlas and shader, but its instances are kept on the GPU per chunk and only
//! replaced when that chunk's terrain changes (PLAN.md, "Terrain on the GPU").

use std::collections::HashMap;
use std::ops::Range;

use bytemuck::{Pod, Zeroable};

const PAGE: u32 = 4096;
/// The edge pixels a picture is extruded by in the atlas (see [`extrude`]).
pub(crate) const PAD: u32 = 1;

/// Where a sprite sits in the atlas.
#[derive(Clone, Copy, Debug)]
pub struct AtlasRegion {
    pub layer: u32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}

/// Drawn into the shadow buffer (coverage only), which darkens the frame once: see [`crate::Renderer::draw`].
pub const SPRITE_SHADOW: u32 = 1;
/// The texel's alpha is multiplied by the mask's red channel (`mask_*`): tile transitions.
pub const SPRITE_MASKED: u32 = 2;
/// Drawn into the light buffer, not the frame (night only): see [`crate::Renderer::draw`].
pub const SPRITE_LIGHT: u32 = 4;
/// Added onto the frame (the layer's `blend_mode: additive`), not blended over it.
pub const SPRITE_ADDITIVE: u32 = 8;
/// Drawn into the ghost buffer, not the frame: a translucent layer laid over the frame once, so
/// overlapping ghost pieces don't darken each other (see [`crate::Renderer::draw`]).
pub const SPRITE_GHOST: u32 = 16;
/// A placed ghost (not a preview): drawn with the frame's sprites in its sort order, and blended as a
/// translucent ghost by `fs_sprite` (`FLAG_GHOST_PLACED` in sprite.wgsl).
pub const SPRITE_GHOST_PLACED: u32 = 32;
/// An overlay blended in display values, through the frame's non-sRGB view (pole supply areas):
/// drawn after the shadows and before the objects.
pub const SPRITE_AREA: u32 = 64;
/// A build preview blended in display values through the frame's non-sRGB view (`fs_display`): the
/// out-of-reach preview. Drawn after the objects and before the ghost previews.
pub const SPRITE_DISPLAY: u32 = 128;
/// A disc that touches the quad's sides (uv 0 to 1 over it), in the tint with no texel: a range circle. Drawn by
/// `fs_sprite` (`FLAG_DISC` in sprite.wgsl), outside the circle transparent.
pub const SPRITE_DISC: u32 = 256;
/// Sampled at its uv as it is, not snapped to the texel centres: Alt mode's icons, which the game draws smoothly
/// when they are larger than their picture (`FLAG_SMOOTH` in sprite.wgsl).
pub const SPRITE_SMOOTH: u32 = 512;

/// One sprite to draw: `tile` + `offset` is its north-west corner, in tiles.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct SpriteInstance {
    pub tile: [i32; 2],
    pub offset: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub layer: u32,
    /// [`SPRITE_SHADOW`], [`SPRITE_MASKED`], [`SPRITE_LIGHT`], [`SPRITE_ADDITIVE`], [`SPRITE_GHOST`].
    pub flags: u32,
    /// Multiplies the texel (straight alpha).
    pub tint: [f32; 4],
    /// With [`SPRITE_MASKED`]: the mask's place in the atlas, over the same quad.
    pub mask_uv_min: [f32; 2],
    pub mask_uv_max: [f32; 2],
    pub mask_layer: u32,
    /// Turns the sprite about its centre, in radians (clockwise on screen).
    pub rotation: f32,
}

struct Shelf {
    y: u32,
    h: u32,
    x: u32,
}

/// One square page of an atlas layer, filled in shelves (rows of one height, left to right).
#[derive(Default)]
pub(crate) struct Page {
    shelves: Vec<Shelf>,
    next_y: u32,
}

impl Page {
    /// Room for a `w` by `h` picture in a `page` square page: its top left corner, or None when the page is full.
    pub(crate) fn place(&mut self, page: u32, w: u32, h: u32) -> Option<(u32, u32)> {
        // The first shelf tall enough but not much taller, with room left.
        for s in &mut self.shelves {
            if h <= s.h && h * 4 >= s.h * 3 && s.x + w <= page {
                let at = (s.x, s.y);
                s.x += w;
                return Some(at);
            }
        }
        if self.next_y + h > page || w > page {
            return None;
        }
        let y = self.next_y;
        self.next_y += h;
        self.shelves.push(Shelf { y, h, x: w });
        Some((0, y))
    }
}

/// A `w` by `h` picture's straight-alpha RGBA8 pixels with each edge repeated `PAD` pixels out, so linear
/// filtering at its border reads its own edge. The result is `(w + 2 PAD)` by `(h + 2 PAD)`.
pub(crate) fn extrude(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (pw, ph) = (w + 2 * PAD, h + 2 * PAD);
    let mut padded = vec![0u8; (pw * ph * 4) as usize];
    for py in 0..ph {
        let sy = (py as i64 - PAD as i64).clamp(0, h as i64 - 1) as u32;
        for px in 0..pw {
            let sx = (px as i64 - PAD as i64).clamp(0, w as i64 - 1) as u32;
            let s = ((sy * w + sx) * 4) as usize;
            let d = ((py * pw + px) * 4) as usize;
            padded[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    padded
}

pub(crate) struct SpritePass {
    pipeline: wgpu::RenderPipeline,
    /// The terrain's pipeline: the chunks keep the frame's sRGB view and today's shading (`fs_terrain`).
    terrain_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    pages: Vec<Page>,
    max_layers: u32,
    instances: wgpu::Buffer,
    count: u32,
    /// Each chunk's terrain instances, by chunk position.
    chunks: HashMap<(i32, i32), (wgpu::Buffer, u32)>,
    effect_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    light_pipeline: wgpu::RenderPipeline,
    ghost_pipeline: wgpu::RenderPipeline,
    display_pipeline: wgpu::RenderPipeline,
    /// Each chunk's shoreline effect maps, drawn into the water mask.
    effects: HashMap<(i32, i32), (wgpu::Buffer, u32)>,
}

/// The water mask's format: sRGB, so effect maps sampled (decoded) from the sRGB atlas are stored
/// as their original values; the water shader reads it through a non-sRGB view.
pub(crate) const WATER_MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// The shadow buffer's format: one channel of coverage.
pub(crate) const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// The light buffer's format: linear colour that can go above 1 (lights add up).
pub(crate) const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The environment variable that overrides the ghost shader's `GHOST_KEEP` (a number from 0 to 1).
pub(crate) const GHOST_KEEP_ENV: &str = "UNLEASHED_GHOST_KEEP";

/// The line in `sprite.wgsl` that holds `GHOST_KEEP`, which [`sprite_source`] replaces.
const GHOST_KEEP_LINE: &str = "const GHOST_KEEP: f32 = 0.5;";

/// The sprite shader's source. When `keep` (the value of `UNLEASHED_GHOST_KEEP`) is a number, it is
/// clamped to 0 to 1 (values below 1e-6 become 0, so no denormal literal reaches the shader) and
/// written over the default `GHOST_KEEP`; any other value is ignored with a warning. If the shader
/// no longer has the `GHOST_KEEP` line, the override has no effect and that is warned too. Called
/// once, when the pass is made.
pub(crate) fn sprite_source(keep: Option<&str>) -> String {
    with_ghost_keep(include_str!("sprite.wgsl"), keep)
}

/// `sprite_source` for a given shader `source` (the sprite shader's text).
fn with_ghost_keep(source: &str, keep: Option<&str>) -> String {
    let Some(raw) = keep else { return source.to_string() };
    match raw.trim().parse::<f32>() {
        Ok(v) if v.is_finite() => {
            let v = v.clamp(0.0, 1.0);
            let v = if v < 1e-6 { 0.0 } else { v };
            if !source.contains(GHOST_KEEP_LINE) {
                log::warn!("{GHOST_KEEP_ENV} has no effect: sprite.wgsl's GHOST_KEEP line was changed");
                return source.to_string();
            }
            let line = format!("const GHOST_KEEP: f32 = {v:?};");
            source.replacen(GHOST_KEEP_LINE, &line, 1)
        }
        _ => {
            log::warn!("{GHOST_KEEP_ENV}={raw:?} isn't a number; the ghost tint keeps its default");
            source.to_string()
        }
    }
}

impl SpritePass {
    pub(crate) fn new(
        device: &wgpu::Device,
        camera_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> Self {
        let keep = std::env::var(GHOST_KEEP_ENV).ok();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprites"),
            source: wgpu::ShaderSource::Wgsl(sprite_source(keep.as_deref()).into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite atlas"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprites"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprites"),
            bind_group_layouts: &[Some(camera_layout), Some(&layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![
            0 => Sint32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2,
            4 => Float32x2, 5 => Uint32, 6 => Uint32, 7 => Float32x4,
            8 => Float32x2, 9 => Float32x2, 10 => Uint32, 11 => Float32
        ];
        let make_pipeline = |label: &str, fs: &str, format: wgpu::TextureFormat, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<SpriteInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // The frame's sprites come out premultiplied in display values (fs_sprite), through the non-sRGB view, so
        // additive ones can add onto it.
        let pipeline = make_pipeline(
            "sprites",
            "fs_sprite",
            format.remove_srgb_suffix(),
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let terrain_pipeline =
            make_pipeline("terrain", "fs_terrain", format, wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        // Effect maps into the water mask: the strongest value wins where pieces overlap.
        let max = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let max = wgpu::BlendState { color: max, alpha: max };
        let effect_pipeline = make_pipeline("effect maps", "fs_main", WATER_MASK_FORMAT, max);
        // Shadows into the shadow buffer: likewise, so overlapping shadows don't darken twice.
        let shadow_pipeline = make_pipeline("shadows", "fs_shadow", SHADOW_FORMAT, max);
        // Lights into the light buffer: added up, so overlapping lights brighten.
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let light_pipeline =
            make_pipeline("lights", "fs_light", LIGHT_FORMAT, wgpu::BlendState { color: add, alpha: add });
        // Ghosts into the ghost buffer: premultiplied over, as the frame's sprites (the buffer is laid over the
        // frame once, see ghost_pass.rs).
        let ghost_pipeline =
            make_pipeline("ghosts", "fs_ghost", format, wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        // Overlays in display values (supply areas): through the non-sRGB view, so the blend is on the encoded
        // values the game blends.
        let display_pipeline = make_pipeline(
            "display overlays",
            "fs_display",
            format.remove_srgb_suffix(),
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let max_layers = device.limits().max_texture_array_layers;
        let texture = Self::make_texture(device, 2);
        let bind_group = Self::make_bind_group(device, &layout, &texture, &sampler);
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite instances"),
            size: 1 << 20,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            terrain_pipeline,
            layout,
            sampler,
            texture,
            bind_group,
            pages: vec![Page::default(), Page::default()],
            max_layers,
            instances,
            count: 0,
            chunks: HashMap::new(),
            effect_pipeline,
            shadow_pipeline,
            light_pipeline,
            ghost_pipeline,
            display_pipeline,
            effects: HashMap::new(),
        }
    }

    /// Replaces a chunk's terrain instances (an empty list removes them).
    pub(crate) fn set_chunk(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunk: (i32, i32),
        instances: &[SpriteInstance],
    ) {
        upload_chunk(&mut self.chunks, device, queue, chunk, instances);
    }

    /// Replaces a chunk's shoreline effect maps (an empty list removes them).
    pub(crate) fn set_chunk_effects(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunk: (i32, i32),
        instances: &[SpriteInstance],
    ) {
        upload_chunk(&mut self.effects, device, queue, chunk, instances);
    }

    /// Draws the effect maps of the chunks in `x` and `y` (into the water mask).
    pub(crate) fn draw_effect_chunks(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        x: (i32, i32),
        y: (i32, i32),
    ) {
        pass.set_pipeline(&self.effect_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        for cy in y.0..=y.1 {
            for cx in x.0..=x.1 {
                if let Some((buffer, count)) = self.effects.get(&(cx, cy)) {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, 0..*count);
                }
            }
        }
    }

    pub(crate) fn remove_chunk(&mut self, chunk: (i32, i32)) {
        self.chunks.remove(&chunk);
        self.effects.remove(&chunk);
    }

    pub(crate) fn clear_chunks(&mut self) {
        self.chunks.clear();
        self.effects.clear();
    }

    /// Draws the terrain of the chunks in `x` and `y` (inclusive ranges of chunk positions).
    pub(crate) fn draw_chunks(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        x: (i32, i32),
        y: (i32, i32),
    ) {
        if self.chunks.is_empty() {
            return;
        }
        pass.set_pipeline(&self.terrain_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        for cy in y.0..=y.1 {
            for cx in x.0..=x.1 {
                if let Some((buffer, count)) = self.chunks.get(&(cx, cy)) {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, 0..*count);
                }
            }
        }
    }

    fn make_texture(device: &wgpu::Device, layers: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite atlas"),
            size: wgpu::Extent3d { width: PAGE, height: PAGE, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn make_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        texture: &wgpu::Texture,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite atlas"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        })
    }

    /// Doubles the atlas's layers, copying what's there.
    fn grow(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let old = self.pages.len() as u32;
        let new = (old * 2).min(self.max_layers);
        if new <= old {
            return false;
        }
        let texture = Self::make_texture(device, new);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("atlas grow") });
        encoder.copy_texture_to_texture(
            self.texture.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d { width: PAGE, height: PAGE, depth_or_array_layers: old },
        );
        queue.submit([encoder.finish()]);
        self.texture = texture;
        self.bind_group = Self::make_bind_group(device, &self.layout, &self.texture, &self.sampler);
        self.pages.resize_with(new as usize, Page::default);
        log::info!("sprite atlas grown to {new} pages of {PAGE}x{PAGE}");
        true
    }

    /// Adds a sprite's straight-alpha RGBA8 pixels; `None` if it can't fit.
    pub(crate) fn insert(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> Option<AtlasRegion> {
        let (pw, ph) = (w + 2 * PAD, h + 2 * PAD);
        if pw > PAGE || ph > PAGE || rgba.len() != (w * h * 4) as usize {
            return None;
        }
        let (layer, (x, y)) = loop {
            if let Some(found) =
                self.pages.iter_mut().enumerate().find_map(|(i, p)| p.place(PAGE, pw, ph).map(|at| (i, at)))
            {
                break found;
            }
            if !self.grow(device, queue) {
                return None;
            }
        };
        let padded = extrude(rgba, w, h);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: layer as u32 },
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pw * 4), rows_per_image: None },
            wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        );
        let p = PAGE as f32;
        Some(AtlasRegion {
            layer: layer as u32,
            uv_min: [(x + PAD) as f32 / p, (y + PAD) as f32 / p],
            uv_max: [(x + PAD + w) as f32 / p, (y + PAD + h) as f32 / p],
        })
    }

    pub(crate) fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, sprites: &[SpriteInstance]) {
        let bytes: &[u8] = bytemuck::cast_slice(sprites);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite instances"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.instances, 0, bytes);
        }
        self.count = sprites.len() as u32;
    }

    /// Draws the prepared sprites in `range` (instance indices) into the frame.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
        self.draw_with(&self.pipeline, pass, camera, range);
    }

    /// Draws the prepared shadow sprites in `range` into the shadow buffer.
    pub(crate) fn draw_shadows(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
        self.draw_with(&self.shadow_pipeline, pass, camera, range);
    }

    /// Draws the prepared light sprites in `range` into the light buffer.
    pub(crate) fn draw_lights(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
        self.draw_with(&self.light_pipeline, pass, camera, range);
    }

    /// Draws the prepared ghost sprites in `range` into the ghost buffer.
    pub(crate) fn draw_ghosts(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
        self.draw_with(&self.ghost_pipeline, pass, camera, range);
    }

    /// Draws the prepared sprites in `range` blended in display values, through the frame's non-sRGB view: the
    /// supply areas ([`SPRITE_AREA`]) and the out-of-reach preview ([`SPRITE_DISPLAY`]).
    pub(crate) fn draw_display(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, range: Range<u32>) {
        self.draw_with(&self.display_pipeline, pass, camera, range);
    }

    fn draw_with(
        &self,
        pipeline: &wgpu::RenderPipeline,
        pass: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        range: Range<u32>,
    ) {
        let range = range.start..range.end.min(self.count);
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..6, range);
    }
}

/// Replaces one chunk's instance buffer in `chunks` (an empty list removes it), reusing the buffer
/// when it's big enough.
fn upload_chunk(
    chunks: &mut HashMap<(i32, i32), (wgpu::Buffer, u32)>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    chunk: (i32, i32),
    instances: &[SpriteInstance],
) {
    if instances.is_empty() {
        chunks.remove(&chunk);
        return;
    }
    let bytes: &[u8] = bytemuck::cast_slice(instances);
    let reuse = chunks.get(&chunk).is_some_and(|(b, _)| b.size() >= bytes.len() as u64);
    if !reuse {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chunk instances"),
            size: (bytes.len() as u64).next_power_of_two(),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        chunks.insert(chunk, (buffer, 0));
    }
    let entry = chunks.get_mut(&chunk).expect("just inserted");
    queue.write_buffer(&entry.0, 0, bytes);
    entry.1 = instances.len() as u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smooth_flag_is_the_shaders_constant_and_is_read_once() {
        let source = include_str!("sprite.wgsl");
        let line = source.lines().find_map(|line| line.strip_prefix("const FLAG_SMOOTH: u32 = "));
        let value: u32 = line.and_then(|rest| rest.strip_suffix("u;")).expect("FLAG_SMOOTH").parse().unwrap();
        assert_eq!(value, SPRITE_SMOOTH);
        assert_eq!(source.matches("FLAG_SMOOTH").count(), 2, "the constant and its one use");
        validate(source);
    }

    /// Parses and validates a WGSL source, as `ghost_pass` tests do.
    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("sprite.wgsl: {e}"));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("sprite.wgsl: {e:?}"));
    }

    #[test]
    fn no_override_keeps_the_shader_as_written() {
        assert_eq!(sprite_source(None), include_str!("sprite.wgsl"));
    }

    #[test]
    fn override_replaces_the_ghost_keep_constant() {
        let source = sprite_source(Some("0.5"));
        assert!(source.contains("const GHOST_KEEP: f32 = 0.5;"));
        assert!(!source.contains("const GHOST_KEEP: f32 = 0.0;"));
        assert_eq!(source.matches("const GHOST_KEEP").count(), 1);
        validate(&source);
    }

    #[test]
    fn override_is_clamped_to_zero_and_one() {
        assert!(sprite_source(Some("2")).contains("const GHOST_KEEP: f32 = 1.0;"));
        assert!(sprite_source(Some(" -1 ")).contains("const GHOST_KEEP: f32 = 0.0;"));
        validate(&sprite_source(Some("1")));
    }

    #[test]
    fn tiny_override_becomes_zero() {
        // A denormal literal would be a bad shader constant; these are written as 0.
        assert!(sprite_source(Some("1e-7")).contains("const GHOST_KEEP: f32 = 0.0;"));
        assert!(sprite_source(Some("0.000002")).contains("const GHOST_KEEP: f32 = 2e-6;"));
    }

    #[test]
    fn default_shader_has_the_ghost_keep_line_once() {
        assert_eq!(include_str!("sprite.wgsl").matches(GHOST_KEEP_LINE).count(), 1);
    }

    #[test]
    fn override_without_the_line_changes_nothing() {
        let source = "fn main() {}\n";
        assert_eq!(with_ghost_keep(source, Some("0.5")), source);
    }

    #[test]
    fn bad_override_keeps_the_default() {
        for raw in ["abc", "NaN", "inf", ""] {
            assert_eq!(sprite_source(Some(raw)), include_str!("sprite.wgsl"), "value {raw:?}");
        }
    }

    #[test]
    fn default_shader_validates() {
        validate(include_str!("sprite.wgsl"));
    }

    #[test]
    fn smear_wrap_is_the_clients_and_a_multiple_of_the_time_cells() {
        // A `const NAME: u32 = 123u;` line's number.
        let constant = |name: &str| -> u32 {
            let start = format!("const {name}: u32 = ");
            let line = include_str!("sprite.wgsl").lines().find_map(|line| line.strip_prefix(start.as_str()));
            let number = line.and_then(|rest| rest.split_once("u;")).expect(name).0;
            number.parse().expect("a plain integer")
        };
        let wrap = constant("SMEAR_WRAP");
        assert_eq!(f64::from(wrap), crate::SMEAR_WRAP);
        assert_eq!(wrap % constant("SMEAR_TICKS"), 0);
        assert_eq!(wrap % constant("SMEAR_BURST_TICKS"), 0);
    }
}
