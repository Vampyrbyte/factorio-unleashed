//! Reports graphics coverage for a data dump: how many entity prototypes resolve to a drawable
//! picture, which don't (by type), and whether every image file they use exists.
//!
//! Usage: asset-report [DUMP] [--factorio PATH]
//!   DUMP defaults to <install>/script-output/data-raw-dump.json.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use naga::ShaderStage;
use unleashed_assets::shaders::GameShaders;
use unleashed_assets::{GraphicsDb, Install, PieceKind, PieceSet, Selector, load_dump};

fn main() -> Result<()> {
    env_logger::init();
    let mut dump_path = None;
    let mut factorio = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--factorio" => factorio = args.next().map(Into::into),
            _ => dump_path = Some(std::path::PathBuf::from(a)),
        }
    }
    let install = Install::find(factorio)?;
    let dump_path = dump_path.unwrap_or_else(|| install.root.join("script-output/data-raw-dump.json"));
    let dump = load_dump(&dump_path)?;
    let db = GraphicsDb::from_dump(&dump);

    let missing: usize = db.missing.values().map(Vec::len).sum();
    let total = db.entities.len() + missing;
    println!(
        "entity prototypes with a picture: {}/{} ({:.1}%)",
        db.entities.len(),
        total,
        100.0 * db.entities.len() as f64 / total.max(1) as f64
    );
    let mut by_key: BTreeMap<&str, usize> = BTreeMap::new();
    let mut files = BTreeSet::new();
    let mut layers = Vec::new();
    for g in db.entities.values() {
        *by_key.entry(g.key).or_default() += 1;
        for dir16 in [0u8, 4, 8, 12] {
            layers.clear();
            g.resolve(Selector { dir16, ..Default::default() }, &mut layers);
            files.extend(layers.iter().map(|l| l.rect.file.clone()));
        }
    }
    println!("\npicture found under:");
    for (k, n) in &by_key {
        println!("  {k:40} {n}");
    }
    println!("\nno picture found ({missing}):");
    for (kind, names) in &db.missing {
        let shown: Vec<&str> = names.iter().take(6).map(String::as_str).collect();
        let more = if names.len() > 6 { format!(" (+{} more)", names.len() - 6) } else { String::new() };
        println!("  {kind:28} {}{more}", shown.join(", "));
    }
    // Tile transitions: every piece's last variant and direction must lie inside its sheet.
    let kinds = [
        PieceKind::InnerCorner,
        PieceKind::OuterCorner,
        PieceKind::Side,
        PieceKind::DoubleSide,
        PieceKind::U,
        PieceKind::O,
    ];
    let mut with_transition = 0;
    let mut out_of_sheet = Vec::new();
    let mut sizes: BTreeMap<std::sync::Arc<str>, Option<(u32, u32)>> = BTreeMap::new();
    let mut check = |tile: &str, layer: &str, set: &PieceSet| {
        for kind in kinds {
            let Some(p) = set.get(kind) else { continue };
            let size = *sizes
                .entry(p.file.clone())
                .or_insert_with(|| install.resolve(&p.file).ok().and_then(|path| image::image_dimensions(path).ok()));
            let Some((w, h)) = size else { continue };
            let r = p.rect(3, p.count - 1);
            if r.x + r.w > w || r.y + r.h > h {
                out_of_sheet.push(format!("{tile} {layer} {kind:?}: {}x{} at {},{} in {w}x{h}", r.w, r.h, r.x, r.y));
            }
        }
    };
    let mut special = 0;
    for (name, t) in &db.tiles {
        if let Some(tr) = &t.transition {
            with_transition += 1;
            check(name, "mask", &tr.mask);
            if let Some(o) = &tr.overlay {
                check(name, "overlay", o);
            }
        }
        for s in &t.special {
            let Some(tr) = &s.transition else { continue };
            special += 1;
            let to = s.to_tiles.first().map_or("?", String::as_str);
            check(name, &format!("mask to {to}"), &tr.mask);
            if let Some(o) = &tr.overlay {
                check(name, &format!("overlay to {to}"), o);
            }
        }
    }
    files.extend(sizes.keys().cloned());
    println!("\ntiles with a ground transition: {with_transition}/{}; special transitions: {special}", db.tiles.len());
    println!("transition pieces outside their sheet: {}", out_of_sheet.len());
    for l in out_of_sheet.iter().take(10) {
        println!("  {l}");
    }
    shader_report(&install)?;

    let absent: Vec<_> = files.iter().filter(|f| install.resolve(f).is_err()).collect();
    println!("\nimage files used: {}, missing on disk: {}", files.len(), absent.len());
    for f in absent.iter().take(10) {
        println!("  {f}");
    }
    Ok(())
}

/// How many of the game's shaders convert and compile, and why the rest don't.
fn shader_report(install: &Install) -> Result<()> {
    let shaders = GameShaders::new(install)?;
    let mut stems: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for entry in std::fs::read_dir(shaders.dir())? {
        let path = entry?.path();
        let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else { continue };
        let e = stems.entry(stem.to_string_lossy().into_owned()).or_default();
        match ext.to_str() {
            Some("vert") => e.0 = true,
            Some("frag") => e.1 = true,
            _ => {}
        }
    }
    let (mut ok, mut total) = (0, 0);
    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (stem, (vert, frag)) in &stems {
        let mut outputs = None;
        if *vert {
            total += 1;
            match shaders.stage(stem, ShaderStage::Vertex, None, 0) {
                Ok(v) => {
                    ok += 1;
                    let after = v.interface.bindings.iter().map(|b| b.binding + 1).max().unwrap_or(0);
                    outputs = Some((v.interface.outputs, after));
                }
                Err(e) => failures.entry(reason(&e)).or_default().push(format!("{stem}.vert")),
            }
        }
        if *frag {
            total += 1;
            // Paired with the same-named vertex shader when there is one that compiled.
            let (varyings, after) = match &outputs {
                Some((o, after)) => (Some(o.as_slice()), *after),
                None => (None, 0),
            };
            match shaders.stage(stem, ShaderStage::Fragment, varyings, after) {
                Ok(_) => ok += 1,
                Err(e) => failures.entry(reason(&e)).or_default().push(format!("{stem}.frag")),
            }
        }
    }
    println!("\ngame shaders converted and compiled: {ok}/{total}");
    for (why, names) in &failures {
        let shown: Vec<&str> = names.iter().take(4).map(String::as_str).collect();
        let more = if names.len() > 4 { format!(" (+{} more)", names.len() - 4) } else { String::new() };
        println!("  {why}: {}{more}", shown.join(", "));
    }
    Ok(())
}

/// The innermost error, shortened, as a grouping key.
fn reason(e: &anyhow::Error) -> String {
    let root = e.root_cause().to_string();
    root.chars().take(90).collect()
}
