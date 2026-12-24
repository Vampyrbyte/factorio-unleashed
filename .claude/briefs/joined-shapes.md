# Joined pipes, walls, heat pipes and gates

Now the client draws every pipe, wall and heat pipe as a lone piece, and every gate across. The game picks the piece
from what stands beside it. JS1 (bridge) sends the joined sides; JS2 (client) picks the pieces. They touch different
repositories and can be built in parallel. JS2 is three steps built one after another, a commit each: JS2a, JS2b, JS2c.

## Measured in the game (capture scene `joined-shapes`, 2026-12-24)

- **Pipes** (also infinity pipes and ghosts): the piece follows from the joined sides. An end piece is named after the side
  it joins (`ending_left` joins west). No side: `straight_vertical_single`.
- **Pipe windows**: a straight pipe (exactly N+S or E+W) has a window when its tile's x + y is odd, or when either
  thing it joins isn't itself a straight pipe (an end, corner, tee, cross, pipe-to-ground or machine). Ghosts too, and
  a ghost and a real pipe count alike.
- **Heat pipes** (and ghosts): the piece follows from the joined sides; none: `single`. Reactors and heat exchangers count.
- **Walls** (and ghosts): only joined WALLS count, never gates, and the north side changes nothing. E, S, W joined:
  none `single`; S `straight_vertical`; E `ending_right`; W `ending_left`; E+W `straight_horizontal`;
  E+S `corner_right_down`; W+S `corner_left_down`; E+S+W `t_up`.
- **Wall filling**: where four walls make a 2x2 block, one `filling` picture, centred half a tile west of the block's top
  right wall (then the picture's own shift), over the top two walls and under the bottom two.
- **Wall beside a gate** (the gate's line leads into the wall): over the wall's piece, `pictures.gate_connection_patch`
  and over that `wall_diode_red`, each the frame of the gate's side (0 north, 1 east, 2 south, 3 west), at the wall's
  centre plus the picture's shift. (Green is for an open gate. The client draws every gate closed for now: the
  bridge sends gates' state in `st`, but the client doesn't read it yet.)
- **Gates**: `vertical_animation` facing north or south, `horizontal_animation` facing east or west. A vertical gate
  with a wall to its south also draws its own `wall_patch`, over the gate and under that wall.
- `LuaEntity.wall_neighbours` on a real wall or gate gives `{north=, east=, south=, west=}`: walls, gates and ghosts of them
  (a gate also lists ITSELF on its two flat sides, and a wall at a gate's flat side isn't listed, nor the gate by that
  wall). On a ghost it is an error. `heat_neighbours` is a plain list, works
  on ghosts and lists ghosts; it has no sides.

---

## JS1: the bridge says which sides are joined

**Repository:** the bridge, worktree `/home/jim/repos/Unleashed-Bridge-js`, branch `auto/joined-shapes`. Read `AGENTS.md` or
`CLAUDE.md` there if present.

**Files:** `mod/scripts/world_chunk.lua`, `mod/scripts/tracker.lua`, `mod/scripts/registry.lua`, `docs/PROTOCOL.md`,
`tests/fake_factorio.lua`, `tests/world/03_research_circuits_map.py`.

**Record fields** (in `extra_of_type`, `world_chunk.lua`):

- `pc` as now, and also on ghosts of `pipe`, `infinity-pipe` and `pipe-to-ground` (`pipe_mask` works on a ghost as it is).
  A pipe-to-ground ghost keeps its `fk` / `fo` as well.
- New `jn`, a bitmask, omitted when 0:
  - on a `wall`, a `gate` and ghosts of them: 1, 2, 4, 8 = a wall (or its ghost) joined north, east, south, west; 16, 32,
    64, 128 = a gate (or its ghost) joined north, east, south, west;
  - on a `heat-pipe` and its ghost: 1, 2, 4, 8 = joined north, east, south, west.

**Steps**

1. `registry.lua`: `M.is_wall(type)` (true for "wall" and "gate") and `M.is_joined(type)`: true for the types whose
   neighbours' records depend on them: `is_fluid(type)`, a heat type, or `is_wall(type)`. Add
   `M.joined_types()`, the list of all of them that exist in this game (built once, like `fluid_types`, without
   duplicates; "reactor" is in two lists).
   Remove `ghost_has_ends` from the refresh loop (step 4); keep it for `fk` / `fo` in `extra_of_type`.
2. `world_chunk.lua`, `wall_sides(entity)`:
   - a real wall or gate: from `entity.wall_neighbours`; skip an entry that is the entity itself (same `unit_number`);
     an entry's kind is `ghost_type` for an "entity-ghost", else `type`; its bit is the side's bit, times 16 for a gate;
   - a ghost: look at each of the four tiles beside it with `surface.find_entities_filtered{position = <that tile's centre>,
     type = {"wall", "gate", "entity-ghost"}}` and take the first that is a wall or gate or a ghost of one. A wall
     counts on every side. A gate counts only when its line leads along that side: direction north or south for the
     north and south sides, east or west for the east and west ones. A gate ghost itself has only the two sides along
     its own line.
   Bits only, never a list.
3. `world_chunk.lua`, `heat_sides(entity)`: for each of `entity.heat_neighbours`, the side is the one whose adjacent tile
   centre (the entity's position plus one tile north, east, south or west) lies inside the neighbour's
   `bounding_box` rounded outwards to whole tiles. A neighbour on no side is skipped.
   Call both through `pcall`, as `pipe_mask` is (an error leaves the field out).
4. `tracker.lua`: the neighbour refresh covers all joined types, not only fluid ones.
   - `refresh_entry` tests `registry.is_joined(<type or ghost_type>)`. Rename `fluid_type_of` and
     `fluid_neighbours_changed` to match (`joined_type_of`, `neighbours_joined_changed`), and `refresh_pipes_near` to
     `refresh_joined_near`; `storage.f3d.pipe_refresh` keeps its name (it is in saves).
   - The entry also carries `wall = true` when the changed thing is a wall or gate. `refresh_joined_near` re-sends walls and
     gates (and their ghosts) for such an entry, and every other joined type (and ghosts) for the rest: a wall beside a
     pipe is not re-sent.
   - `refresh_joined_near(surface, box, except, wall, sent)`: the direct call passes
     `registry.is_wall(joined_type_of(entity))` and no `sent`.
   - **A ghost built or changed queues its look for the next tick** (`later`) instead of looking at once. Real entities
     stay as they are.
   - In `tick`, one `sent` set (by `unit_number`) for the whole pass over `pipe_refresh`, so each entity or ghost gets at
     most one `upd` from it per tick, however many neighbours changed.
   - `M.deconstructing`: as now, for all joined types.
5. `PROTOCOL.md`: `pc` on ghosts, `jn`, and that neighbours are re-sent (in the entity record section that describes `pc`,
   `fk`, `fo`; correct the sentence saying plain pipes' ghosts have neither, which stays true for `fk` / `fo` only).
6. `tests/fake_factorio.lua`: `wall_neighbours` (an error on ghosts; a gate lists itself on its flat sides; a gate
   is listed, and lists walls, only along its line), `heat_neighbours`
   for heat pipes, a reactor and ghosts, as measured above.

**Tests** (`03_research_circuits_map.py`; spots inside chunk (0,0))

- A lone wall has no `jn`; with a wall east and a gate (facing east) west: `jn` = 2 + 128; removing the east wall re-sends it
  with 128.
- A gate facing north between a wall north and a wall south: `jn` = 1 + 4, without its own bits.
- A ghost wall beside a real wall: each has the other's side. A ghost wall beside the flat side of a gate: no bit.
- Heat pipes in an L: the corner has both sides; a heat pipe at a reactor's edge has the reactor's side.
- A ghost pipe beside a real pipe: both have `pc`.
- 20 ghost pipes in a block built in one tick: 20 `add` and at most 20 `upd` for them. This replaces the check that
  they get no `upd`.
- A wall built beside a pipe re-sends no pipe.

**Checks:** `PYTHONPATH=/tmp/claude-1000/s/766660735125/scratchpad/pylibs PYTHON=python3 tools/run-tests.sh`.
`tools/mock_server/test_mock_server.py` fails 18 checks before this change too; nothing else may fail.

---

## JS2: the client picks the pieces

**Repository:** worktree `/home/jim/repos/Factorio-Unleashed/.claude/worktrees/js`, branch `auto/joined-shapes`,
`CARGO_TARGET_DIR=/home/jim/repos/Factorio-Unleashed/.claude/worktrees/js/client/target-js`.

**Files:** `client/crates/world/src/lib.rs`, `client/crates/assets/src/graphics.rs`, `client/crates/assets/src/fluid.rs`, `client/crates/app/src/joints.rs` (new),
`client/crates/app/src/game.rs`, `client/crates/app/src/graphics.rs`, `client/crates/app/src/main.rs` (module list), and the
files with `Entity {` literals the compiler names (`place_spots.rs`, `pick.rs`, `highlight.rs`, `ground.rs`, `placement.rs`).

**JS2a** is steps 1 to 6 (with `WallExtras` filled in but not drawn), **JS2b** steps 7 and 8, **JS2c** steps 9 and 10.

**Steps**

1. `world`: `Entity` gets `pub joined: u8`: `extra.pc` if present, else `extra.jn`, else 0. (Never both on one entity.)
   Existing literals of `Entity` get `joined: 0`.
2. `assets/graphics.rs`: `Selector` gets `pub piece: Option<&'static str>`. In `resolve`, in the `Value::Object` arm, right
   before the `ALTERNATIVES` line: when `piece` names a key of the object, resolve that key's value and return the result; else go
   on as now. So a mod's prototype without the piece still draws as today.
   Also: a leaf with `variation_count` > 1 and no `direction_count` > 1 uses frame `variation % variation_count` times its
   `frame_count` as its base (now always 0). Wall pieces and the filling are such leaves. Their shadows have `repeat_count`
   instead, and stay at frame 0.
3. `app/joints.rs`, pure functions with tests:

   ```rust
   pub const N: u8 = 1; pub const E: u8 = 2; pub const S: u8 = 4; pub const W: u8 = 8;
   /// `window`: see `Pipes::window`.
   pub fn pipe_piece(sides: u8, window: bool) -> &'static str;
   pub fn heat_pipe_piece(sides: u8) -> &'static str;
   /// `joined` as the bridge's `jn`; gates (the high bits) and the north side don't count.
   pub fn wall_piece(joined: u8) -> &'static str;
   ```

   | Sides | Pipe | Heat pipe |
   |---|---|---|
   | none | `straight_vertical_single` | `single` |
   | N+S | `straight_vertical`, `straight_vertical_window` with a window | `straight_vertical` |
   | E+W | `straight_horizontal`, `straight_horizontal_window` with a window | `straight_horizontal` |
   | N+E, N+W, S+E, S+W | `corner_up_right`, `corner_up_left`, `corner_down_right`, `corner_down_left` | `corner_right_up`, `corner_left_up`, `corner_right_down`, `corner_left_down` |
   | all but S, all but N, all but W, all but E | `t_up`, `t_down`, `t_right`, `t_left` | the same |
   | all | `cross` | `cross` |
   | N, S, E, W alone | `ending_up`, `ending_down`, `ending_right`, `ending_left` | the same |

   Walls: as measured above.

   `pub struct Joints`: two maps by tile (`x.div_euclid(256)`, `y.div_euclid(256)`): pipes (types "pipe" and
   "infinity-pipe") and walls (type "wall"), each to its `joined`. All its functions take `x`, `y` in 1/256 tiles: `clear`, `add(kind, x, y, joined)`,
   `window(x, y, sides) -> bool` (the measured rule; a neighbour that isn't in the pipe map isn't a straight pipe; false
   unless `sides` is exactly N+S or E+W; odd is `(x.div_euclid(256) + y.div_euclid(256)).rem_euclid(2) == 1`) and
   `filled(x, y, joined) -> bool`: whether this wall is the top right one of a 2x2 block (its W and S walls joined, and
   the wall to its west has its S wall joined).
   Fill one `Joints` with real entities AND ghosts (a ghost by its `ghost` prototype's kind) in the loop that fills
   `self.belts` (game.rs ~1163).
4. `app/graphics.rs`: `Placed` gets `pub piece: Option<&'static str>` and `pub wall: WallExtras`
   (`#[derive(Clone, Copy, Default)] pub struct WallExtras { pub gates: u8, pub filling: bool, pub patch: bool }`:
   `gates` N/E/S/W bits of a wall's joined gates; `filling` draw the block's filling; `patch` a vertical gate with a wall
   to its south). All other `Placed` literals get `None` and the default. `place_inner` passes `piece` to the `Selector`.
5. `app/game.rs`: one function `fn joint_looks(kind: &str, x, y, dir16, joined: u8, joints: &Joints) ->
   (Option<&'static str>, WallExtras)`, used for real entities (through `EntityLooks`) and for ghosts:
   pipe and infinity-pipe → `pipe_piece`; heat-pipe → `heat_pipe_piece`; wall → `wall_piece` with its extras
   (`gates = joined >> 4`); gate → `Some("vertical_animation")` for `belts::dir4` 0 and 2, `Some("horizontal_animation")`
   for 1 and 3, `patch` when vertical and `joined & S != 0`; anything else `(None, default)`.
   Held-item previews keep a lone piece, but a held gate takes its direction's picture.
   Ghosts' `variation` for these kinds is `position_variation(x, y)`, as for real ones.
6. Gates: `EntityGraphics` holds only `horizontal_animation` as `source`. For type "gate", make `source` an object
   with the prototype's `horizontal_animation` and `vertical_animation` under those names, built before the `Self` literal. Add
   `"horizontal_animation"` as the last entry of `ALTERNATIVES`, so `Selector::default()` (no piece) resolves the horizontal
   one and the probe in `from_prototype` passes.
7. Extra pictures. `EntityGraphics` gets, for type "wall": `gate_patch` (`pictures.gate_connection_patch`), `diode`
   (`wall_diode_red`), `filling` (`pictures.filling`); for "gate": `wall_patch`. All `pub`, `Option<Value>`. They are resolved
   with the existing `resolve`: the patch and diode sheets hold one frame per side, so `Selector { dir16: side * 4 }`; the filling
   with the wall's variation; `wall_patch` at its first frame. Cache them by (name, which, selector) as
   `fluid_pictures` does.
   In `place_inner`, draw them after the main layers with pass `pass(layer.kind == LayerKind::Shadow)` as the pipe connections do, the
   entity's render layer, row and column, and sub-keys from 200 counting up in draw order: for sides N, E, S, W the patch then the
   diode, then the filling half a tile west; the gate's `wall_patch` also from 200. A wall's extras are part of the wall for tint and ghosts. The gate's `wall_patch` goes over the gate.
8. Pipe windows: under a window piece draw `vertical_window_background` or `horizontal_window_background` from the same
   `pictures`, if there: push it before the main layers with the same pass, render layer, row and column and sub-key 0 (the
   sort is stable, so push order keeps it underneath). The fluid itself isn't drawn yet.
9. Pipe covers. In the game a cover belongs to the tile it covers: a north one lies behind the machine, a south one in
   front. In the loop that pushes `fluid_layers` (~1121) a cover's key row is `(next[1] * 256.0).round() as i64` instead of
   `e.y`; its column stays `e.x`. So `fluid_layers` must also say whether an entry is a cover. Only when `!ground`:
   pipes-to-ground (on `Floor`) keep their keys.
   A `pipe_picture` keeps the row `e.y`, except where its fluid box gives that direction a negative draw order
   (`secondary_draw_orders.<north|east|south|west>`, else `secondary_draw_order`, else 1; the direction the pipe leads as
   placed): the game draws it under the machine, so it takes the same row as a cover would. `FluidConn` gets
   `pub draw_orders: [i32; 4]`. In vanilla that is only assembling machines 2 and 3, to the north. The picture is pushed before
   its cover, so it stays under it.
10. Infinity pipes draw over shadows and on the same layer as pipes (they have the same pictures): add the type where
    "pipe" is matched for `over_shadows` and `default_for`.

**Tests**

- `joints.rs`: every row of the tables above; `window` for a run of six pipes starting on an even and on an odd tile, and
  beside something that isn't a pipe; `filled` for the four walls of a block (only the top right one) and for an L of three.
- `assets`: `resolve` takes the named piece, and falls back when the object lacks it; a gate resolves both animations.
- `game.rs`: `joint_looks` for each kind.
- `world`: `joined` from `pc` and from `jn`.
- `graphics.rs`: a north cover's key sorts before its machine's body, a south one's after; a picture with a negative draw order
  sorts before the body and before its cover; a wall's patch and diode come after its piece, and their shadow is in the shadow pass.
- `fluid.rs`: `draw_orders` from `secondary_draw_orders`, from `secondary_draw_order`, and the default.

**Checks:** `cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`,
`cargo build --release`, all with the target dir above. No captures: a tester does those.

---

## Acceptance (tester, not the coders)

- `joined-shapes` before MAE 13.27, >32 19.3 %: clearly better after, every piece the same as the game's by eye.
- All 18 harness cases within tolerance, and none worse by more than its run-to-run variation.
- With the old bridge, real pipes join (it already sends their `pc`); pipe ghosts, walls and heat pipes draw as lone pieces;
  gates turn.
