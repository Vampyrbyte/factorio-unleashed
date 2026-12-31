//! Water drawn by the game's own water shader (a [`GameProgram`]), per chunk, over the terrain:
//! near shores it turns see-through (by the water mask), showing the land's edges beneath, as in
//! the game.
//!
//! What the engine feeds the shader was worked out by experiment against the game's screenshots
//! (`game-shader-probe`, PLAN.md "Water"): one quad per water tile, `position` in world tiles
//! (`vsConstants.projection` maps them to the screen), `uv` the world position over 16 tiles, `color`
//! the tile's `effect_color`, both `masks` pointing at a full-coverage entry, and `time` the game
//! tick times the effect's `tick_scale`. The effect's parameters are set as uniforms by name. The
//! shorelines' effect maps are drawn into a frame-sized water mask the shader reads per pixel.

use std::collections::HashMap;

use anyhow::Result;
use glam::DVec2;
use unleashed_assets::shaders::{BindingKind, Compiled};

use crate::game_shader::GameProgram;

/// World tiles per unit of the shader's `uv` (one noise texture's span at zoom 1).
const UV_TILES: f64 = 16.0;

/// One water tile to draw.
#[derive(Clone, Copy, Debug)]
pub struct WaterTile {
    pub x: i32,
    pub y: i32,
    pub color: [f32; 4],
    /// The place of the tile's effect in the list the renderer was given (see `Renderer::enable_water`).
    pub effect: u16,
}

/// A water effect's inputs from the data: its name, its uniforms by name, time scale and noise texture.
pub struct WaterEffect<'a> {
    /// The tile effect's name in the data.
    pub name: &'a str,
    pub uniforms: Vec<(String, Vec<f64>)>,
    pub tick_scale: f64,
    /// RGBA8 pixels.
    pub noise: (u32, u32, &'a [u8]),
}

/// The shader's screen-space input that the shoreline effect maps are drawn into (found by
/// experiment: green cuts the water away towards land, blue deepens it).
const WATER_MASK: &str = "waterMaskTexture";

/// Splits a chunk's water tiles by their effect: `passes` lists, each with the tiles whose `effect` is
/// its place. Tiles of no pass are left out.
pub(crate) fn split_by_effect(tiles: &[WaterTile], passes: usize) -> Vec<Vec<WaterTile>> {
    let mut out = vec![Vec::new(); passes];
    for t in tiles {
        if let Some(own) = out.get_mut(t.effect as usize) {
            own.push(*t);
        }
    }
    out
}

/// The game's water shader for one water effect, drawing its own tiles.
pub(crate) struct WaterPass {
    program: GameProgram,
    /// Set by [`WaterPass::set_water_mask`].
    bind: Option<wgpu::BindGroup>,
    bindings: Vec<(String, BindingKind)>,
    noise_view: wgpu::TextureView,
    white_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    table: wgpu::Buffer,
    tick_scale: f64,
    chunks: HashMap<(i32, i32), (wgpu::Buffer, u32)>,
    /// The fragment outputs: only location 0 is drawn into.
    pub(crate) outputs: usize,
}

fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    (w, h, rgba): (u32, u32, &[u8]),
    mipmaps: bool,
) -> wgpu::Texture {
    let levels = if mipmaps { 32 - w.max(h).max(1).leading_zeros() } else { 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // Mip levels by 2x2 box filtering on the CPU (the noise is small).
    let (mut w, mut h, mut px) = (w, h, rgba.to_vec());
    for level in 0..levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let at = |xx: u32, yy: u32| px[((yy.min(h - 1) * w + xx.min(w - 1)) * 4 + c) as usize] as u32;
                    let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                    next[((y * nw + x) * 4 + c) as usize] = (sum / 4) as u8;
                }
            }
        }
        (w, h, px) = (nw, nh, next);
    }
    tex
}

impl WaterPass {
    /// `format` is the (non-sRGB) format of the view the water is drawn through.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vert: &Compiled,
        frag: &Compiled,
        format: wgpu::TextureFormat,
        effect: &WaterEffect,
    ) -> Result<Self> {
        let blend = wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let mut outputs: Vec<u32> = frag.interface.outputs.iter().map(|o| o.2).collect();
        outputs.sort();
        let targets: Vec<Option<wgpu::ColorTargetState>> =
            outputs.iter().map(|l| (*l == 0).then(|| blend.clone())).collect();
        let mut program = GameProgram::new(device, "water", vert, frag, &targets)?;
        for (name, values) in &effect.uniforms {
            program.set(name, values);
        }
        // Values the engine sets that plain water doesn't depend on (checked by experiment).
        program.set("daytimeAlpha", &[1.0]);
        program.set("lightmapAlpha", &[1.0]);
        program.set("imageVariationsCount", &[1.0]);
        program.set("isPuddle", &[0.0]);

        let noise = texture(device, queue, "water noise", effect.noise, true);
        let white = texture(device, queue, "white", (1, 1, &[255; 4]), false);
        let noise_view = noise.create_view(&Default::default());
        let white_view = white.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Mask entry 0: the whole of the (white) mask texture.
        let table = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water mask table"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&table, 0, bytemuck::cast_slice(&[0.0f32, 0.0, 1.0, 1.0]));
        let bindings: Vec<(String, BindingKind)> = vert
            .interface
            .bindings
            .iter()
            .chain(&frag.interface.bindings)
            .map(|b| (b.name.clone(), b.kind.clone()))
            .collect();
        Ok(Self {
            program,
            bind: None,
            bindings,
            noise_view,
            white_view,
            sampler,
            table,
            tick_scale: effect.tick_scale,
            chunks: HashMap::new(),
            outputs: outputs.len(),
        })
    }

    /// Binds everything, with `water_mask` (the frame-sized effect-map target, through a non-sRGB
    /// view) as the shader's water mask. Again whenever that target is recreated.
    pub(crate) fn set_water_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        water_mask: &wgpu::TextureView,
    ) -> Result<()> {
        let mut textures = HashMap::new();
        let mut samplers = HashMap::new();
        let mut buffers = HashMap::new();
        for (name, kind) in &self.bindings {
            match kind {
                BindingKind::Texture { .. } => {
                    let v = match name.as_str() {
                        WATER_MASK => water_mask,
                        n if n.contains("Noise") => &self.noise_view,
                        _ => &self.white_view,
                    };
                    textures.insert(name.as_str(), v);
                }
                BindingKind::Sampler { .. } => {
                    samplers.insert(name.as_str(), &self.sampler);
                }
                BindingKind::TexelBuffer { .. } => {
                    buffers.insert(name.as_str(), &self.table);
                }
                BindingKind::UniformBlock { .. } => {}
            }
        }
        self.bind = Some(self.program.bind_group(device, queue, &textures, &samplers, &buffers)?);
        Ok(())
    }

    pub(crate) fn set_chunk(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: (i32, i32),
        tiles: &[WaterTile],
    ) {
        if tiles.is_empty() {
            self.chunks.remove(&key);
            return;
        }
        let mut data = Vec::with_capacity(tiles.len() * 6 * self.program.stride);
        for t in tiles {
            let color = t.color.map(|c| c as f64);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (0, 1), (1, 0), (1, 1)] {
                let (x, y) = ((t.x + dx) as f64, (t.y + dy) as f64);
                self.program.push_vertex(
                    &[
                        ("position", &[x, y]),
                        ("uv", &[x / UV_TILES, y / UV_TILES]),
                        ("color", &color),
                        ("masks", &[0.0, 0.0]),
                    ],
                    &mut data,
                );
            }
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water chunk"),
            size: data.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, &data);
        self.chunks.insert(key, (buffer, (tiles.len() * 6) as u32));
    }

    pub(crate) fn remove_chunk(&mut self, key: (i32, i32)) {
        self.chunks.remove(&key);
    }

    pub(crate) fn clear(&mut self) {
        self.chunks.clear();
    }

    pub(crate) fn has_chunks(&self) -> bool {
        !self.chunks.is_empty()
    }

    /// Sets the frame's uniforms: view, viewport (pixels) and game time in ticks.
    pub(crate) fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        centre: DVec2,
        pixels_per_tile: f64,
        viewport: (u32, u32),
        ticks: f64,
    ) {
        let (w, h) = (viewport.0 as f64, viewport.1 as f64);
        let (sx, sy) = (2.0 * pixels_per_tile / w, -2.0 * pixels_per_tile / h);
        // World tiles to clip space, column-major.
        let projection =
            [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -sx * centre.x, -sy * centre.y, 0.0, 1.0];
        self.program.set("projection", &projection);
        self.program.set("time", &[ticks * self.tick_scale]);
        self.program.set("timeRaw", &[ticks / 60.0]);
        self.program.set("zoom", &[pixels_per_tile / 32.0]);
        self.program.set("resolution", &[w, h]);
        self.program.upload(queue);
    }

    /// Draws the chunks in the given chunk ranges.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, xs: (i32, i32), ys: (i32, i32)) {
        let Some(bind) = &self.bind else { return };
        pass.set_pipeline(self.program.pipeline());
        pass.set_bind_group(0, bind, &[]);
        for (key, (buffer, count)) in &self.chunks {
            if (xs.0..=xs.1).contains(&key.0) && (ys.0..=ys.1).contains(&key.1) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(x: i32, effect: u16) -> WaterTile {
        WaterTile { x, y: 0, color: [1.0; 4], effect }
    }

    #[test]
    fn each_pass_gets_its_own_tiles() {
        let tiles = [tile(0, 0), tile(1, 2), tile(2, 0), tile(3, 5)];
        let split = split_by_effect(&tiles, 3);
        let xs: Vec<Vec<i32>> = split.iter().map(|v| v.iter().map(|t| t.x).collect()).collect();
        assert_eq!(xs, [vec![0, 2], vec![], vec![1]]);
    }

    #[test]
    fn a_pass_without_tiles_gets_an_empty_list() {
        let split = split_by_effect(&[tile(0, 1)], 2);
        assert!(split[0].is_empty());
        assert_eq!(split[1].len(), 1);
        assert!(split_by_effect(&[], 2).iter().all(Vec::is_empty));
    }
}
