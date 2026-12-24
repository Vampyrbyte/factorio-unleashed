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
