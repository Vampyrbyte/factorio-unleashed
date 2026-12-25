# Held pipes, two-way sheets and surface changes (look.py, 2026-12-24)

Branch `auto/held-shapes`. One coder, three commits in this order: HS1, HS2, HS3.

## Measured in the game (captures with a held item, 2026-12-24)

- A held pipe is drawn as the piece it will be once built: straight between two pipes,
  an end beside one, the lone vertical piece on open ground. It never has pipe covers. It joins real pipes, a ghost
  pipe-to-ground's open end and a storage tank's open connection.
- A held heat pipe is the same: a corner between two, an end beside one or beyond a reactor's connection, else the lone piece.
- The neighbours keep their own pieces until it is built, and the held pipe's window follows them as they are now: held in the gap of a
  long line on a tile whose x + y is even, it has a window (its neighbours are ends), though the built pipe has none there. So
  `Joints::window` with the view's joints is right as it is.
- A held wall and a held gate are drawn alone whatever stands beside them: as the client does now.
- The storage tank's sheets (ghost and built) have `frames` 2: facing north and south take the first picture, east and west the
  second. The client takes the first for all four.

---

## HS1: a sheet of two directions

**Goal:** a storage tank facing east or west takes its own picture.

**Files:** `client/crates/assets/src/graphics.rs`.

**Steps:** in `resolve_sheet`, the arm without `variation_count`: the pick is `LeafPick::Index(dir4(sel.dir16) % dirs.max(1))`,
where `dirs` is `frames` as now (default 4). Say in the function's doc comment that a sheet with two frames has one for north and
south and one for east and west.

**Tests:** a picture `{"sheets": [{"filename": "t.png", "width": 10, "height": 10, "frames": 2}]}` resolved for `dir16` 0, 4, 8, 12
gives `rect.x` 0, 10, 0, 10. The same with `frames` 4 gives 0, 10, 20, 30, and with `frames` 1 gives 0 for all.

---

## HS2: a held pipe or heat pipe takes the shape it will have

**Goal:** the build preview of a pipe or heat pipe is the piece it will be once built, without covers.

**Files:** `client/crates/assets/src/graphics.rs`, `client/crates/assets/src/fluid.rs`, `client/crates/app/src/joints.rs`,
`client/crates/app/src/game.rs`.

**Interfaces:**
- `EntityGraphics` gets `pub heat_connections: Vec<([f64; 2], u8)>`: each heat connection's tile offset and 16-way direction, the entity
  facing north. From `heat_buffer.connections`, else `energy_source.connections` when `energy_source.type` is `"heat"`, else empty.
- `joints.rs`:
  - `pub fn side_towards(d: u8) -> u8`: the side of the tile a connection leads into that the connection comes from. 0 → `S`, 4 → `W`,
    8 → `N`, 12 → `E`, anything else 0.
  - `pub fn sides_led_into(at: [f64; 2], ends: impl IntoIterator<Item = ([f64; 2], u8)>) -> u8`: the bits `side_towards(d)` of every end
    `(next, d)` whose `next` is within 0.01 of `at` on both axes, or-ed together.
- `game.rs`: `fn held_joined(w: &World, db: &GraphicsDb, kind: &str, x: i64, y: i64) -> u8`, beside `joint_looks`.

**Steps:**
1. `heat_connections`: read `position` with the file's `vec2` (f32: cast to f64) and `direction` as a number (absent: 0).
2. `held_joined`: `kind` other than `"pipe"`, `"infinity-pipe"` and `"heat-pipe"` returns 0. Otherwise look at the entities, real and ghost, of
   the 3x3 chunks round the chunk of (x, y), each by the prototype it stands for (`e.ghost.unwrap_or(e.proto)`), at its position in tiles, and
   collect the ends of its connections:
   - Held pipes: the prototype's boxes in `db.fluid.by_name`, each connection that isn't `underground`, through `fluid::placed(c, pos, e.dir,
     e.mirror)`: `(next, d)`. For an entity whose kind is not `pipe` or `infinity-pipe`, only when `e.fluid_open` or `e.fluid_joined` contains the
     offset `((next - pos) * 256).round()` (as `fluid_layers` in the app's `graphics.rs` measures it): the bridge says which connections are in use.
   - Held heat pipes: the prototype's `heat_connections`, turned as `fluid::placed` turns a connection. Reuse `placed` by splitting its geometry out:
     in `client/crates/assets/src/fluid.rs`, `pub fn placed_at(pos: [f64; 2], dir: u8, at: [f64; 2], dir16: u8, mirror: bool) -> ([f64; 2], [f64; 2], u8)`,
     (`pos`, `dir`: the connection's offset and direction; `at`, `dir16`, `mirror`: the entity's); `placed` becomes
     `placed_at(c.pos, c.dir16, at, dir16, mirror)`.
   - Skip an entity more than 16 tiles from (x, y) on either axis before looking its prototype up.
   - An entity on the held tile itself has no end leading into its own tile, so it needs no special case.
   `x`, `y` are the held position in 1/256 tiles, as the preview code has them; an entity's position in tiles is `e.x as f64 / 256.0` likewise.
   Return `sides_led_into([x as f64 / 256.0, y as f64 / 256.0], ends)`.
3. The build preview (`// A held pipe or wall is drawn alone`): `joined = held_joined(..)`, and `joint_looks(&kind, x, y, p.dir, joined, &self.joints)` for
   those three kinds. Every other kind keeps `0` and `Joints::default()`. Replace the comment with one that says what is drawn and
   that the neighbours keep their own pieces.
4. The preview's `fluid` is `Fluid::None` for the kinds `pipe` and `infinity-pipe`, else as now.
   Work out `joined` before `self.graphics` is borrowed mutably if the borrow checker needs it.

**Out of scope:** held walls, gates and other fluid entities; whether the pipe can be built there; the neighbours' looks; the bridge.

**Tests:**
- `assets`: `heat_connections` of a reactor-like prototype (two connections, one with a position object), of one with a heat `energy_source`, and of
  one with an electric `energy_source` that has `connections` (empty).
- `assets`: `placed`'s existing tests stay as they are and pass.
- `joints.rs`: `side_towards` for 0, 4, 8, 12 and 2; `sides_led_into` with ends from the west and the east into the tile (`E | W`), one a tile away
  (ignored), and none (0).
- `game.rs`: `held_joined` in a small world: a pipe west of the tile and one east give `E | W`; a ghost pipe to the north gives `N`; a machine whose
  connection leads into the tile counts only when that offset is in `fluid_open`; a held `"wall"` gives 0; a held heat pipe beside a
  heat pipe and beyond a connection of an entity turned east. Build the database with
  `GraphicsDb::from_dump`: each prototype under its type, with `"collision_box": [[-0.4, -0.4], [0.4, 0.4]]`. A prototype whose
  `heat_connections` are read (here and in the `assets` test) also needs `"type"` and
  `"picture": {"filename": "t.png", "width": 32, "height": 32}`, or it gets no `EntityGraphics`.
- `game.rs` or `joints.rs`: a held pipe between two pipe ends has the piece `straight_horizontal_window` on an even tile.

---

## HS3: a surface change forgets the old smoke and wind

**Goal:** after travelling, no smoke of the old surface is drawn, and plumes are filled in with the new surface's wind.

**Files:** `client/crates/world/src/lib.rs`, `client/crates/app/src/game.rs`.

**Steps:**
1. `World::apply`, the `Surface` arm: `self.wind = None;`. The bridge sends the wind again after a surface change. The `wind` field's doc: cleared when
   the surface changes and on a new session.
2. `game.rs`: the arm for `ServerMsg::Welcome(_) | ServerMsg::Surface(_)` (it clears `tracks`) also calls `self.smoke.clear()`; the call in the `Welcome`
   arm goes.

**Tests:** `wind_is_kept_across_a_surface_change_and_cleared_by_welcome` becomes `wind_is_cleared_by_a_surface_change_and_by_welcome`: None after the
surface message; set again, None after the welcome.

---

**Acceptance (every commit):** `cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`. Afterwards a tester repeats the
held-item captures and captures tanks in all four directions.

---

## HS4 (client): a real pipe that meets a ghost keeps its cover

Found by the user in look.py (`play-ghost-pipe-cover-joins`), measured 2026-12-24 with 26 pairs of real and ghost pipes, pipes-to-ground, a pump, walls, heat pipes and machines:

- The game's connections join a real pipe and a ghost, and the bridge's `fk` and `pc` say so. The pieces drawn are the joined ones, as now. But the **real** one's cover on that side is drawn
  too, on the ghost's tile. A ghost to the south or east is drawn over that cover (it shows through); over a ghost to the north or west the cover is drawn on top.
- A ghost's own cover towards a real pipe isn't drawn, nor are covers between two ghosts or two real ones. Walls and heat pipes look the same in both already.

Ours takes the cover off, and as a pipe-to-ground's own picture ends at the tile's edge, the ghost looks cut off flat.

**Goal:** a real pipe, pipe-to-ground or machine shows its cover where it is joined to a ghost, under a ghost to the south or east and over one to the north or west.

**Files:** `client/crates/app/src/joints.rs`, `client/crates/app/src/game.rs`, `client/crates/app/src/graphics.rs`,
`client/crates/render/src/lib.rs`.

**Interfaces:**
- `Joints` gets `ghost_ends: HashSet<(i64, i64)>`: the tiles where a ghost has a pipe connection of its own (normal ones, not underground), emptied by `clear`.
  `pub fn add_ghost_end(&mut self, at: [f64; 2])` (tiles; stores the tile it is in, as `(at[0].floor() as i64, at[1].floor() as i64)`; `meets_ghost` floors the same way) and `pub fn meets_ghost(&self, next: [f64; 2]) -> bool`.
- `Placed` gets `pub ghost_ends: &'a [[i64; 2]]`: the joined connections that lead to a ghost, as offsets of the neighbouring tile from the entity (1/256 tiles, like `Fluid::World`'s).
  Empty for ghosts, previews and everything else.

**Steps:**
1. `game.rs`, where `self.joints` is filled each frame: before that loop, `let db = self.graphics.as_ref().and_then(|g| g.db.as_ref());` (a different field from `self.joints`, so it
   borrows fine). Inside it, for a ghost (`e.ghost.is_some()`), with `p` its prototype as there, and `db.and_then(|db| db.fluid.by_name.get(&p.name))`: for each connection `c`
   that isn't `underground`, `self.joints.add_ghost_end(fluid::placed(c, [e.x as f64 / 256.0, e.y as f64 / 256.0], e.dir, e.mirror).0)`.
2. `game.rs`: add `fn cover_ends(e: &Entity, kind: &str, joints: &Joints) -> Vec<[i64; 2]>`. A ghost (`e.ghost.is_some()`) gives an empty list. The joined offsets are, for `pipe` and
   `infinity-pipe`, `[0, -256]`, `[256, 0]`, `[0, 256]`, `[-256, 0]` for each of the bits `N`, `E`, `S`, `W` set in `e.joined`, and `e.fluid_joined` for every other kind. It returns
   those `o` with `joints.meets_ghost([(e.x + o[0]) as f64 / 256.0, (e.y + o[1]) as f64 / 256.0])`. `EntityLooks` gets `ghost_ends: &'a [[i64; 2]]` (`&[]` in
   `EntityLooks::NONE`). The real-entity loop computes `let ghost_ends = cover_ends(e, kind, joints);` (kind from `w.entity_protos.get(&e.proto)`, `""` when unknown) before the
   `draw` call and passes `&ghost_ends`. `draw` sets `Placed::ghost_ends: looks.ghost_ends`. The `Placed` literals without `..` elsewhere get `&[]` (`game.rs` decoratives and
   `tinted`; `graphics.rs` `inserter_placed` and `fluid_placed`).
3. `graphics.rs`, `fluid_layers`: in the `cover` match, right after the `None` arm, add `Some(_) if e.ghost_ends.contains(&offset) => true,` (before the `open` and `joined` arms). The
   result gets a fourth field, `under_ghost: bool`, true only for a layer list that is a cover (`is_cover`), of a connection in `e.ghost_ends`, whose `d` is 4 or 8.
4. `graphics.rs`, drawing them: such a cover (not its shadow) that leads south or east gets the pass `PLACED_GHOST_PASS` and `RenderLayer::Decals`, without ghost flags, so it is drawn just before the
   ghosts. All others keep their key.
5. `render/src/lib.rs`, `encode`: sprites without ghost flags may now sit just before the placed ghosts (after the shadows and supply areas), and must be drawn; today nothing draws that range.
   Add `fn before_ghosts(shadows: u32, areas: Option<(u32, u32)>, under: (u32, u32)) -> Range<u32>`: `let start = shadows.max(areas.map_or(0, |a| a.1)); start..under.0.max(start)`.
   After the supply areas are drawn and before `draw_ghost_layer(.., "placed ghosts", ..)`, if that range isn't empty, draw it with `self.sprites.draw` in
   `begin(&mut encoder, "before ghosts", &target, false, 1)`. The main "sprites" pass stays as it is. Say in `draw`'s doc comment that such sprites may come before the placed ghosts.

**Out of scope:** a ghost's open cover over a real entity north or west of it (ghosts are drawn before all real entities); the ghosts' brightness; the bridge.

**Tests:**
- `joints.rs`: `meets_ghost` is true for any point in a tile added, false for the next tile and after `clear`.
- `graphics.rs` (the `stub` of `fluid_graphics`, whose connection leads south): joined and in `ghost_ends`: the picture and the cover, the cover's key in `PLACED_GHOST_PASS` with no
  `SPRITE_GHOST` flag, sorting before a placed ghost's; joined alone: the picture only, as now.
- `render`: `before_ghosts(3, None, (5, 9))` is `3..5`; `before_ghosts(3, Some((3, 4)), (5, 9))` is `4..5`; `before_ghosts(3, None, (0, 0))` is empty; `before_ghosts(5, None, (5, 9))` is empty.
- `game.rs`: `cover_ends` (with `add_ghost_end`): the offsets for a real pipe with a ghost pipe south (joined bit south): `[[0, 256]]`; with a real pipe there: none; for a real pipe-to-ground facing a ghost
  pipe-to-ground (`fluid_joined` `[[0, 256]]`): `[[0, 256]]`; a ghost gives none.

**Acceptance:** as HS1 to HS3. A tester then captures the pairs again.

---

## HS5 (client): sprites blend in display values; placed ghosts are see-through and sort among the objects

HS4 draws the cover, but our ghosts hide it. Measured 2026-12-24 with the same ghosts over dark, white and grass ground, beside real ones:

- The game's ghosts let 0.37 of what is under them through, the same in all three channels **in display values** (0.42/0.40/0.36 over a pipe cover too), so they are 0.63 opaque; the
  data's `utility-constants.default.ghost_shimmer_settings.tint` has alpha 0.629. Overlapping layers of ghosts add up (an assembling machine 2's upper half lets 0.14 = 0.37 squared through). Ours: one
  layer, 0.9 opaque, blended in linear light.
- A ghost sorts among real entities as a real one does, by row, then column: a ghost pole covers the real chest behind it, a real pole covers the ghost chest behind it. That also gives HS4's rule for covers (under a ghost to the south or east, over one to the north or west). Ours are all under the objects.
- A ghost's colour, in display values, is the game's ghost tint (147, 168, 255) times `LIFT + GAIN * s`, with `s` halfway between the picture's grey luminance and its own colour (both in
  display values), LIFT (-0.02, 0.26, 0.26), GAIN (0.55, 1.17, 1.11).
- Blending **all** entity sprites in display values, with the tint multiplied as written, scores better on nearly every harness scene: mean difference, before -> trial: entities 7.66 -> 7.50, belts 5.40 -> 4.99
  (>32: 1.18 % -> 0.25 %), belt-ends 6.19 -> 5.63, inserters 12.65 -> 11.96, natural 13.80 -> 13.64, ghosts 9.65 -> 9.47; steam-engine 8.38 -> 8.49 and splitters 12.85 -> 12.90
  (both within their noise); terrain and water unchanged.

**Goal:** that, in the client. The trial is `/tmp/claude-1000/s/766660735125/scratchpad/display-ghosts.diff` (rough: it hard-codes the ghost colours and leaves dead code).

**Files:** `client/crates/render/src/sprite.wgsl`, `sprite_pass.rs`, `lib.rs`, `ghost.wgsl`; `client/crates/app/src/graphics.rs`, `game.rs`, `joints.rs`, `particles.rs`; `client/crates/assets/src/building.rs`.

**Steps:**
1. `sprite.wgsl`, `sprite_pass.rs`: `fs_sprite` gives display values: `a = texel.a * tint.a`, colour `srgb_encode(texel.rgb) * tint.rgb * a` (not clamped: smoke and the too-far tint have factors over 1), alpha `a`, or 0 for
   an additive sprite. Its pipeline targets `format.remove_srgb_suffix()`. The chunks' terrain keeps today's shading and format: a second entry point `fs_terrain` (today's `fs_sprite` body) and `terrain_pipeline`, used by
   `draw_chunks` only.
2. `render/src/lib.rs`, `encode`: the passes "ground sprites" and "sprites" draw through `raw`. The boxes get a pass of their own on `target`, right after "sprites".
3. Placed ghosts are ordinary sprites of the frame with one flag. `SPRITE_GHOST_UNDER` becomes `SPRITE_GHOST_PLACED` (same bit), set **without** `SPRITE_GHOST`. In `fs_sprite`, before the ordinary path:
   ```
   if ((in.flags & FLAG_GHOST_PLACED) != 0u) {
       let d = srgb_encode(texel.rgb);
       let s = mix(vec3<f32>(dot(d, vec3<f32>(0.2126, 0.7152, 0.0722))), d, 0.5);
       let c = clamp(in.tint.rgb * (PLACED_GHOST_LIFT + PLACED_GHOST_GAIN * s), vec3<f32>(0.0), vec3<f32>(1.0));
       let a = texel.a * in.tint.a;
       return vec4<f32>(c * a, a);
   }
   ```
   with `const FLAG_GHOST_PLACED: u32 = 32u;`, `PLACED_GHOST_LIFT = vec3<f32>(-0.02, 0.26, 0.26)`, `PLACED_GHOST_GAIN = vec3<f32>(0.55, 1.17, 1.11)`, and a comment on how they were measured.
4. `building.rs`, `tints`: `ghost`'s alpha is `ghost_shimmer_settings.tint`'s fourth value (default 0.629) instead of 1. Held ghost previews don't use the alpha (`fs_ghost`), so they stay as they are.
   `PreviewTints::default().ghost` has alpha 0.629 too, and the field's and `tints`' doc comments no longer say opaque. Read the fourth value as the raw number at index 3 (the dump has
   `[0.225995, 0.412745, 0.465686, 0.629]`), not through `colour`.
5. `graphics.rs`, `ghost_placed`: a placed ghost keeps the pass and layer its sprites have (no `PLACED_GHOST_PASS`); only the flag is set. Remove what is then unused: `PLACED_GHOST_PASS`, HS4 step 4's `PLACED_GHOST_PASS` key,
   `before_ghosts` and its pass (HS4 step 5), and the "placed ghosts" layer. Held previews keep their pass over everything.
   - `ghost_runs` becomes `fn ghost_runs(sprites: &[SpriteInstance], lights: u32) -> (u32, u32)`: the run with `SPRITE_GHOST` before `lights`, `(lights, lights)` when there is none. In `encode`, `first`
     becomes `over.0`, and the "sprites" range is `shadows.max(areas.map_or(0, |a| a.1))..display.map_or(over.0, |d| d.0)`.
   - `under_ghost` stays: in the drawing, `let row = if under_ghost && !ground { row - 1 } else { row };`, and every cover takes the ordinary key `(pass(shadow), layer.render_layer.unwrap_or(render_layer), row,
     e.x, k)`, so a machine's cover to a ghost on the south or east sorts just before that ghost's row.
   - A placed ghost's sprites take column `key.3 - 1` in `ghost_placed`, so on a real entity's spot the whole ghost sorts before it on each layer, instead of interleaving by the last key part.
6. `joints.rs`: `pub fn has_ghost_ends(&self) -> bool { !self.ghost_ends.is_empty() }`. `game.rs`, the real-entity loop: `let ghost_ends = if joints.has_ghost_ends() { let kind = ...; cover_ends(e, kind, joints) } else
   { Vec::new() };`, with `kind` looked up as now. `cover_ends` itself is unchanged.
7. Update the doc comments that say ghosts go under the objects, are laid over once, or that sprites blend in linear light (`draw`, the flags, `encode`, `ghost.wgsl`, `ghost_placed`).
8. `particles.rs`: `FOOTPRINT_STRENGTH` becomes 1.0 (2.0 was set by eye for blending in linear light); its comment says the picture is drawn as it is now that sprites blend in display values.

**Out of scope:** the held ghost preview's look, the ghosts' animated smear, their fainter shadows; terrain blending; the bridge.

**Tests:**
- `graphics.rs`: a placed ghost's sprites have the same pass, layer and row as the real entity's, the `SPRITE_GHOST_PLACED` flag, not `SPRITE_GHOST`, and no shadows; sorted, a ghost `fluid_placed("pump", Fluid::None, ..)` comes before a real one a tile south of it, after one a tile north, and before one on its own spot (on the same layer).
  HS4's test, with the ghost `stub` one tile further the way the connection leads (`y: 4 * 256 + 128`): the real cover sorts before all that ghost's sprites. With the real one at `dir16: 8`, `joined` and
  `ghost_ends` `[[0, -256]]` and the ghost at `y: 2 * 256 + 128`, the cover sorts after them.
- `building.rs`: the alpha is read from `ghost_shimmer_settings`; without it, 0.629. `the_default_tints_are_the_games` and the dump test expect 0.629.
- `render`: the shader still validates; `ghost_runs` finds the previews' run.
- Tests about the placed ghosts' pass that no longer hold are changed to the new rule, not deleted (except `before_ghosts`'s test, which goes with the function).

**Acceptance:** as HS1 to HS3. A tester then repeats the ghost captures, the harness and the automatic play tests.
