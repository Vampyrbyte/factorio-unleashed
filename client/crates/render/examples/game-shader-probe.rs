//! Runs a pair of the game's shaders over one quad, offscreen, with inputs given on the command
//! line, and writes the result: for working out what the engine feeds a shader, by experiment.
//!
//! Usage: game-shader-probe STEM OUT.png [--size N] [--set member=v,v,...]... [--vertex attr=v,v;v,v;v,v;v,v]...
//!     [--texture name=__mod__/path.png | name=white | name=black | name=fill:r,g,b,a]
//!     [--buffer name=v,v,v,v;...]
//!
//! The quad's corners are (0,0), (N,0), (0,N), (N,N) in `position` unless --vertex gives them
//! (four `;`-separated values, in that corner order); `vsConstants.projection` defaults to pixels
//! to clip space. Unbound textures are white (1x1), unbound buffers one (0,0,1,1) entry; `fill`
//! makes a texture the probe's size.

use std::collections::HashMap;

use anyhow::{Context, Result};
use unleashed_assets::Install;
use unleashed_assets::shaders::GameShaders;
use unleashed_render::game_shader::GameProgram;

fn floats(s: &str) -> Vec<f64> {
    if let Some(file) = s.strip_prefix('@') {
        let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"));
        return floats(&text);
    }
    s.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.trim().parse().unwrap_or(0.0))
        .collect()
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let stem = args.next().context("STEM")?;
    let out = args.next().context("OUT.png")?;
    let mut size = 512u32;
    let mut sets: Vec<(String, Vec<f64>)> = Vec::new();
    let mut verts: Vec<(String, Vec<Vec<f64>>)> = Vec::new();
    let mut texture_args: Vec<(String, String)> = Vec::new();
    let mut buffer_args: Vec<(String, Vec<f64>)> = Vec::new();
    while let Some(a) = args.next() {
        let v = args.next().unwrap_or_default();
        let (name, value) = v.split_once('=').map_or((v.clone(), String::new()), |(a, b)| (a.into(), b.into()));
        match a.as_str() {
            "--size" => size = v.parse()?,
            "--set" => sets.push((name, floats(&value))),
            "--vertex" => verts.push((name, value.split(';').map(floats).collect())),
            "--texture" => texture_args.push((name, value)),
            "--buffer" => buffer_args.push((name, value.split(';').flat_map(floats).collect())),
            _ => anyhow::bail!("unknown option {a}"),
        }
    }

    let install = Install::find(None)?;
    let (vert, frag) = GameShaders::new(&install)?.pair(&stem, &stem)?;

    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))?;

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let targets: Vec<Option<wgpu::ColorTargetState>> = frag
        .interface
        .outputs
        .iter()
        .map(|(_, _, l)| (*l == 0).then(|| wgpu::ColorTargetState::from(format)))
        .collect();
    let mut program = GameProgram::new(&device, &stem, &vert, &frag, &targets)?;
    let n = size as f64;
    // Pixels (y down) to clip space, column-major.
    program
        .set("projection", &[2.0 / n, 0.0, 0.0, 0.0, 0.0, -2.0 / n, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0]);
    for (name, v) in &sets {
        if !program.set(name, v) {
            eprintln!("no uniform member {name}; members: {:?}", program.members());
        }
    }

    // Textures by name.
    let load = |spec: &str| -> Result<(u32, u32, Vec<u8>)> {
        Ok(match spec {
            "white" | "" => (1, 1, vec![255; 4]),
            "black" => (1, 1, vec![0, 0, 0, 255]),
            // fill:r,g,b,a (0-255): the probe's size, one colour.
            fill if fill.starts_with("fill:") => {
                let c: Vec<u8> = floats(&fill[5..]).iter().map(|v| *v as u8).collect();
                let px = [
                    c.first().copied().unwrap_or(0),
                    c.get(1).copied().unwrap_or(0),
                    c.get(2).copied().unwrap_or(0),
                    c.get(3).copied().unwrap_or(255),
                ];
                (size, size, px.repeat((size * size) as usize))
            }
            path => {
                // A game path (`__mod__/...`) or a file on disk.
                let file = if path.starts_with("__") { install.resolve(path)? } else { path.into() };
                let img = image::open(file)?.to_rgba8();
                (img.width(), img.height(), img.into_raw())
            }
        })
    };
    let mut views = Vec::new();
    let names: Vec<String> = frag
        .interface
        .bindings
        .iter()
        .chain(&vert.interface.bindings)
        .filter(|b| matches!(b.kind, unleashed_assets::shaders::BindingKind::Texture { .. }))
        .map(|b| b.name.clone())
        .collect();
    for name in &names {
        let spec = texture_args.iter().find(|(n, _)| n == name).map_or("white", |(_, s)| s.as_str());
        let (w, h, px) = load(spec)?;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            tex.as_image_copy(),
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        views.push((name.clone(), tex.create_view(&Default::default())));
    }
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let mut buffers = Vec::new();
    for b in vert.interface.bindings.iter().chain(&frag.interface.bindings) {
        if !matches!(b.kind, unleashed_assets::shaders::BindingKind::TexelBuffer { .. }) {
            continue;
        }
        let data: Vec<f32> = buffer_args
            .iter()
            .find(|(n, _)| *n == b.name)
            .map_or(vec![0.0, 0.0, 1.0, 1.0], |(_, v)| v.iter().map(|x| *x as f32).collect());
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&b.name),
            size: (data.len() * 4).max(16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&data));
        buffers.push((b.name.clone(), buf));
    }
    let textures: HashMap<&str, &wgpu::TextureView> = views.iter().map(|(n, v)| (n.as_str(), v)).collect();
    let samplers: HashMap<&str, &wgpu::Sampler> = views.iter().map(|(n, _)| (n.as_str(), &sampler)).collect();
    let buffer_map: HashMap<&str, &wgpu::Buffer> = buffers.iter().map(|(n, b)| (n.as_str(), b)).collect();
    let bind = program.bind_group(&device, &queue, &textures, &samplers, &buffer_map)?;

    // The quad: two triangles over the corners (0,0) (N,0) (0,N) (N,N).
    let corners = [[0.0, 0.0], [n, 0.0], [0.0, n], [n, n]];
    let mut data = Vec::new();
    for c in [0usize, 1, 2, 2, 1, 3] {
        let mut values: Vec<(&str, Vec<f64>)> = vec![("position", corners[c].to_vec())];
        for (name, per) in &verts {
            values.retain(|(n, _)| n != name);
            values.push((name.as_str(), per.get(c).cloned().unwrap_or_default()));
        }
        let refs: Vec<(&str, &[f64])> = values.iter().map(|(n, v)| (*n, v.as_slice())).collect();
        program.push_vertex(&refs, &mut data);
    }
    let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("quad"),
        size: data.len() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&vbuf, 0, &data);

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("out"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (size * size * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            // One attachment per fragment output; only location 0 is kept.
            color_attachments: &targets
                .iter()
                .map(|t| {
                    t.as_ref().map(|_| wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                })
                .collect::<Vec<_>>(),
            ..Default::default()
        });
        pass.set_pipeline(program.pipeline());
        pass.set_bind_group(0, &bind, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.draw(0..6, 0..1);
    }
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: None },
        },
        wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let px = readback.slice(..).get_mapped_range()?.to_vec();
    image::save_buffer(&out, &px, size, size, image::ColorType::Rgba8)?;
    println!("wrote {out}");
    Ok(())
}
