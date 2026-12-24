# Ghost smear: placed ghosts wobble row by row

One brief, in the client, on branch `auto/ghost-smear` (which starts from `auto/cliffs`).

## Measured in the game (2026-12-24, 120 screenshots a tick apart, columns of ghost chests on `lab-white`)

- Each thin row of a ghost is shifted sideways by its own amount. Ghosts on the same world row shift alike (r = 0.99).
- The rows belong to the world, not the screen: in two runs, at zoom 1 and zoom 2, the same world rows shift alike (r = 0.80; by screen row 0.01), by the same distance in tiles.
- It follows the game tick and doesn't travel up or down.
- Sizes, in 1/64 tile, relative to each row's median over time: 50 % of shifts are under 0.46, 75 % under 0.99, 90 % under 1.98, 97 % under 2.99, 99 % under 4.00, the largest 7.68.
- Correlation over time: 0.99, 0.88, 0.67, 0.34, 0.03 at 1, 5, 10, 20, 40 ticks. Between rows: 0.91, 0.80, 0.59, 0.35, 0.13 at 1, 2, 4, 8, 16 rows of 1/64 tile.
- The preview of a building held in the hand that can be built there doesn't do it (window grab).

The game's shader takes the shifts from a table that the engine fills while running; it isn't in the game's files. So the client uses **its own noise, tuned to the numbers above**: 50/75/90/97/99 % under
0.43/0.91/1.62/2.87/4.22; over time 1.00/0.94/0.77/0.30/-0.29; between rows 0.95/0.84/0.59/0.34/0.08. No game code is read or copied.

## GS1 (client): the wobble

**Goal:** every sprite with `FLAG_GHOST_PLACED` is drawn with its rows shifted sideways by the noise. Every other sprite's pixels stay exactly as they are.

**Files:** `client/crates/render/src/sprite.wgsl`, `client/crates/render/src/lib.rs`, `client/crates/render/src/world.wgsl` and `grid.wgsl` (the renamed field only), `client/crates/render/src/sprite_pass.rs` (tests only).

**Steps:**
1. `lib.rs`: `CameraUniform._pad` becomes `ticks: f32`, "the game time in ticks, wrapped at `SMEAR_WRAP`". `encode` fills it with `view.ticks.rem_euclid(SMEAR_WRAP) as f32`; `const SMEAR_WRAP: f64 = 65536.0;`.
   Rename the field in the `Camera` struct of `sprite.wgsl`, `world.wgsl` and `grid.wgsl`.
2. `sprite.wgsl`, constants, with a comment giving the measurement:
   ```
   const SMEAR_ROWS: f32 = 64.0;        // rows per tile
   const SMEAR_MAX: f32 = 0.125;        // the largest shift, tiles
   const SMEAR_WRAP: u32 = 65536u;      // ticks (lib.rs SMEAR_WRAP); a multiple of the time cells
   ```
3. `sprite.wgsl`, the noise. `lattice` is a hash of row cell, time cell and seed, in -1..1.
   ```
   fn lattice(row: i32, time: u32, seed: u32) -> f32 {
       var h = (u32(row) * 0x9E3779B1u) ^ (time * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
       h ^= h >> 16u; h *= 0x7FEB352Du; h ^= h >> 15u; h *= 0x846CA68Bu; h ^= h >> 16u;
       return f32(h >> 8u) / 8388607.5 - 1.0;
   }
   // Smooth noise: rows in cells of `rows`, ticks in cells of `ticks`, wrapped at SMEAR_WRAP.
   fn smear_noise(row: i32, rows: i32, ticks: u32, seed: u32) -> f32
   // The sideways shift of world row `row`, in tiles.
   fn smear(row: i32) -> f32 {
       let n = 0.42 * smear_noise(row, 4, 32u, 1u) + 0.58 * smear_noise(row, 16, 32u, 2u);
       let e = abs(smear_noise(row, 16, 64u, 3u));
       return clamp(n * (1.96 + 12.7 * e * e * e) / SMEAR_ROWS, -SMEAR_MAX, SMEAR_MAX);
   }
   ```
   `smear_noise` reads the time from `cam.ticks` as f32, with its fraction, so it glides at display rate like the other animations: `let t = cam.ticks / f32(ticks);`, time cell `u32(floor(t))`, fraction
   `fract(t)`, both cells (`cell` and `cell + 1u`) taken modulo `SMEAR_WRAP / ticks`. It interpolates the four lattice values around the point with weights `f * f * (3 - 2 * f)` in both directions. The row cell is a floored division (rows are negative north of the origin).
   The wrap has no jump.
4. `vs_main`: for a sprite with `FLAG_GHOST_PLACED`, the quad grows by `SMEAR_MAX` tiles on every side: `c` becomes `(c - 0.5) * (1 + 2 * SMEAR_MAX / size) + 0.5` before `local`, `uv` and `mask_uv` are worked out,
   so the picture stays the same size and place. Three new outputs:
   - `@location(8) world_row: f32` (linear): `(rel.y + cam.frac.y) * SMEAR_ROWS`, the row relative to `cam.tile.y`. Fragment: `i32(floor(in.world_row)) + cam.tile.y * 64`.
   - `@location(9) @interpolate(flat) uv_per_tile: vec2<f32>` and `@location(10) @interpolate(flat) mask_per_tile: vec2<f32>`: how far the uv moves for one tile to the right in the world. With the local
     `per_tile = vec2(cs, -sn) / size` (the sprite's own size, not the grown one), they are `per_tile * (uv_max - uv_min)` and the same with the mask's corners. They keep the sign of a flipped picture.
   For other sprites `c` is unchanged.
5. `fs_sprite`, in this order (derivatives and `textureSample` need uniform control flow; naga does not check it in fragment shaders, so no test catches a mistake):
   - `let plain = masked_texel(in);`, unconditionally, as now.
   - The footprints `fwidth(in.uv * dims)` and `fwidth(in.mask_uv * dims)`, also before any branch (`dims` as in `sharp`).
   - Only inside the placed ghost branch, the texel is `smeared_texel(in, footprint_uv, footprint_mask)`. The other path uses `plain`.
   In `smeared_texel`:
   - `shift = smear(row)`; `uv = in.uv - shift * in.uv_per_tile`, and the mask likewise. The picture moves right for a positive shift.
   - If `uv` is outside `in.uv_rect`, alpha is 0: the grown edge must not repeat the picture's last texels.
   - `sharp` decides on `fwidth(uv)`. The shifted uv jumps between rows, so the decision uses the **unshifted** uv: split `sharp` into `sharp(uv)`, which calls `sharp_at(uv, fwidth(uv * dims))`, and `sharp_at(uv, footprint)`.
   - Sample with `textureSampleLevel(..., 0.0)`: the atlas has one mip level, and this is allowed inside a branch.
   `masked_texel` and the other entry points don't change.
6. Correct the comments that say what `_pad` is, and the placed ghost's comment in `fs_sprite`.

**Already committed in this branch (fc69e27), not to be touched:** `game_shader.rs` (`set` takes arrays of vec4) and `game-shader-probe.rs` (`--set name=@file`), used for the experiments.

**Out of scope:** the ghosts' colours; the held previews; the bridge.

**Tests:**
- `sprite_pass.rs`: `sprite.wgsl` still parses and validates (the existing `validate`).
- `sprite_pass.rs`: the shader's `SMEAR_WRAP` is `lib.rs`'s, and a multiple of both time cells (32 and 64).
- `world.wgsl` and `grid.wgsl` validate with the renamed field, if they have such a test already; add none.

**Acceptance:** `cargo test`, `cargo clippy --all-targets` and `cargo fmt --check` clean. Then a tester checks, in captures of the same ghost columns:
- the shifts' sizes and row correlation are near the noise's numbers above, and columns on the same rows shift alike;
- scenes without ghosts are pixel for pixel as before;
- in scene `ghosts` a still can't match the game's wobble at that moment, so its MAE may rise slightly: report it before and after, and don't hide it.
