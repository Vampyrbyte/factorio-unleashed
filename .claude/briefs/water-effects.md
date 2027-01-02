# WE1: each water tile is drawn with its own tile effect

Branch `auto/space-age-water` (from `auto/play-answers`), client only.

## Why

`Graphics::enable_water` takes the first `tile-effect` whose `shader` is `"water"` from a `HashMap`. The base game has one. Space Age adds more (lava, wetlands, oil and others), all with `shader` `"water"`, so ordinary water is drawn with any of them, a different one from run to run.

The data says which is which:
- A tile names its effect: `TileGraphics::effect`, a name in `GraphicsDb::tile_effects`.
- An effect's parameters (`TileEffect::params`) may have `shader_variation`: `"water"` (the default when it isn't there), `"lava"`, `"wetland-water"` or `"oil"`. The game draws each variation with a shader of its own. We only know how to feed the `"water"` one.

So: every effect of the `water` variation gets its own parameters, and a tile is drawn with its own effect. A tile whose effect is another variation stays as its picture, as when the shader is off (a later brief adds those).
No prototype names in the code: only `shader` and `shader_variation`.

## Files

`client/crates/assets/src/tiles.rs`, `client/crates/render/src/water_pass.rs`, `client/crates/render/src/lib.rs`, `client/crates/app/src/graphics.rs`, `client/crates/app/src/terrain.rs`, `client/crates/app/src/game.rs`.

## Steps

1. `tiles.rs`: `impl TileEffect { /// Whether the game's plain water shader draws it: a "water" effect of the "water" variation (the default). pub fn is_plain_water(&self) -> bool }`.
2. `water_pass.rs`:
   - `WaterEffect<'a>` gets `pub name: &'a str` (the tile effect's name).
   - `WaterTile` gets `pub effect: u16`, the place of its effect in the list the renderer was given. It stays `Copy`.
   - `WaterPass` stays the drawing of ONE effect. Nothing else in it changes, except that its chunks hold only its own tiles.
3. `lib.rs`:
   - `water: Vec<WaterPass>` in place of the `Option` (empty: off), in the order of the effects given.
   - `enable_water(&mut self, vert, frag, effects: &[WaterEffect]) -> Result<()>`: one pass for each. When one fails, none is kept and the error is returned. An empty list is an error ("no water effects").
   - `ensure_water_mask` binds the one mask to every pass. `clear`, `remove_chunk`, `prepare`, `draw` and the `has_chunks` checks go over all of them. `begin(..., w.outputs)`: one render pass for each `WaterPass` that has chunks.
   - `set_chunk_water(chunk, tiles, effects)`: gives each pass its own tiles (those with its number), an empty list too, so that a chunk whose water went is removed. The split is `fn split_by_effect(tiles: &[WaterTile], passes: usize) -> Vec<Vec<WaterTile>>` in `water_pass.rs`.
   - `water_enabled` as now.
4. `graphics.rs`:
   - `enable_water` gives the renderer every effect with `is_plain_water()`, **sorted by name**, so that the numbers don't depend on the map's order. An effect without a noise texture, or whose texture can't be read, is left out with a warning that names it. None left: the error of today.
   - The numbering must be the same where the tiles are made: `GraphicsDb` isn't changed by this, so keep the names that were really turned on in `Graphics` (`water_effects: Vec<String>`, set by `enable_water`, which may then need `&mut self`), and pass them to the terrain. In `game.rs` `build_terrain`, `tile_region` borrows all of `g` while `build_chunk` runs: so next to `let db = g.db.take()` write `let names = g.water_effects.clone();`, before the loop, and pass `names: &names` in `WaterOut`.
   - The log line names them: `water: the game's water shader (NAME, NAME)`.
5. `terrain.rs`: `WaterOut` gets `pub names: &'a [String]`. In `build_chunk`, a tile is water when its `effect` is in `names`, and its `WaterTile::effect` is that place in the list. The `water_effect` closure becomes `let place = |g: &TileGraphics| -> Option<u16>`, which searches `names` for `g.effect` (the list has a few entries: no cache); every use of the old closure takes `place(..).is_some()`. `names` is empty without `water`.
   Shoreline effect maps: as they are now.
6. Where `water_tried` is reset (new data), nothing changes: `enable_water` runs again and replaces the list.

## Tests

- `is_plain_water`: true without a `shader_variation` and with `"water"`; false with `"lava"`; false for `shader` `"puddle"`.
- The split of a chunk's tiles by effect: each pass gets its own, and one without tiles gets an empty list.
- `build_chunk` with two plain water effects and one lava effect: each water tile has its own effect's number, and the lava tile isn't in the water list and is drawn as its picture.

## Acceptance

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. With the base game alone the pictures must not change: the planner runs the harness, and compares lakes with Space Age on and off.
