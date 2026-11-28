//! Prints what a pair of the game's shaders expects bound (names and types only).
//!
//! Usage: cargo run --example shader-interface -- VERT_STEM FRAG_STEM

use anyhow::Result;
use unleashed_assets::Install;
use unleashed_assets::shaders::GameShaders;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let vert = args.next().unwrap_or_else(|| "tiles-water-effect".into());
    let frag = args.next().unwrap_or_else(|| vert.clone());
    let shaders = GameShaders::new(&Install::find(None)?)?;
    let (v, f) = shaders.pair(&vert, &frag)?;
    for (stage, c) in [("vertex", &v), ("fragment", &f)] {
        println!("{stage}:");
        for (n, ty, l) in &c.interface.inputs {
            println!("  in  {l}: {ty} {n}");
        }
        for (n, ty, l) in &c.interface.outputs {
            println!("  out {l}: {ty} {n}");
        }
        for b in &c.interface.bindings {
            println!("  binding {}: {} {:?}", b.binding, b.name, b.kind);
        }
    }
    Ok(())
}
