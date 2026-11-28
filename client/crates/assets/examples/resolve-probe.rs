//! Prints the layers an entity prototype resolves to, per direction (for debugging selection).
//!
//! Usage: cargo run --example resolve-probe -- DUMP NAME
use anyhow::Result;
use unleashed_assets::{GraphicsDb, Selector, load_dump};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let dump = load_dump(std::path::Path::new(&args.next().unwrap_or_default()))?;
    let name = args.next().unwrap_or_else(|| "inserter".into());
    let db = GraphicsDb::from_dump(&dump);
    let g = db.entities.get(&name).ok_or_else(|| anyhow::anyhow!("no {name}"))?;
    for dir16 in [0u8, 4, 8, 12] {
        let mut out = Vec::new();
        g.resolve(Selector { dir16, ..Default::default() }, &mut out);
        for l in &out {
            println!(
                "dir {dir16:2}: {:?} {} at {},{} {}x{}",
                l.kind, l.rect.file, l.rect.x, l.rect.y, l.rect.w, l.rect.h
            );
        }
    }
    Ok(())
}
