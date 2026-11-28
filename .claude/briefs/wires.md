# Wires: task briefs

Copper wires between electric poles, hung from each pole's connection points and drawn
from the game's wire pictures. Branch `wires` already has the assets side
(`client/crates/assets/src/wires.rs`: `PoleWires`, `WirePictures`, `WireStyle`,
`WireLook`, `hang`, `sag_scale`; see its module doc) and the capture `wires` scene.

**Order:** W1, W2, W3 and W5 are independent and touch different files, so they can run in
parallel, each on its own branch from `wires`. W4 needs all of them merged into `wires` first.

Running cargo in a worktree: `export CARGO_TARGET_DIR=/home/jim/repos/Factorio-Unleashed/client/target`
first, so the build is shared and fast.

---

## W1: The world keeps each entity's copper wires

**Goal:** `unleashed_world::Entity` has the unit numbers of the entities its copper wires go to.

**Context:** the bridge puts an entity's copper wires in its record's `extra` object as
`"w": [unit, ...]` (unit numbers at the other ends; Unleashed-Bridge `docs/PROTOCOL.md`,
"Fluids and power"). `EntityRecord.extra` is `Option<serde_json::Value>`
(`client/crates/protocol/src/messages.rs`). Read `client/crates/world/src/lib.rs`.

**Files:** `client/crates/world/src/lib.rs`; `client/crates/world/Cargo.toml` (`serde_json.workspace = true`
under `[dev-dependencies]`, for the tests' `json!`).

**Interfaces:**
```rust
pub struct Entity {
    // ...existing fields...
    /// Unit numbers at the other end of its copper wires (`extra.w`), empty without any.
    pub copper: Vec<u64>,
}
```

**Steps:**
1. Add the `copper` field as above, after `dir`.
2. In `impl From<&EntityRecord> for Entity`, fill it from `r.extra`: take `extra["w"]`. If it is
   an array, keep each element that `as_u64()` reads, in order. Anything else (no `extra`, no
   `w`, `w` not an array) gives an empty `Vec`.
3. Fix anything else that builds an `Entity` so it compiles (there should be nothing else).

**Out of scope:** circuit wires (`r`, `g`), `upd` messages, the protocol crate.

**Acceptance:** add tests in a `#[cfg(test)] mod tests` at the end of the file, building an
`EntityRecord` directly (`unit: 1, proto: 2, x: 0, y: 0, dir: 0`):
- `extra: Some(json!({"w": [5, 9]}))` → `copper == [5, 9]`
- `extra: None` → empty
- `extra: Some(json!({"q": "rare"}))` → empty
- `extra: Some(json!({"w": "x"}))` → empty
- `extra: Some(json!({"w": [5, "x", 7]}))` → `[5, 7]`

Then `cargo fmt`, `cargo clippy --workspace --all-targets` (no warnings) and `cargo test --workspace`.

---

## W2: Which wires to draw, and where they hang from

**Goal:** a pure module in the app works out each visible pole's facing and the wire spans
between visible poles, ready to draw.

**Context:** read `client/crates/assets/src/wires.rs` (`PoleWires::facing`, `WireEnd`) and
`client/crates/app/src/belts.rs` (a similar small pure module with tests).

**Files:** create `client/crates/app/src/wires.rs`; add `mod wires;` to
`client/crates/app/src/main.rs` (alphabetical order: after `mod terrain;`).

**Interfaces:**
```rust
use std::collections::HashMap;
use unleashed_assets::PoleWires;

/// A pole in view: its unit number, position (tiles), copper wire ends, and the unit numbers
/// its copper wires go to.
pub struct PoleAt<'a> {
    pub unit: u64,
    pub pos: [f64; 2],
    pub ends: &'a PoleWires,
    pub copper: &'a [u64],
}

/// One wire to draw: where it joins each pole, and where its shadow does (tiles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireSpan {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub shadow_a: [f64; 2],
    pub shadow_b: [f64; 2],
}

/// Each pole's facing (an index into its `ends`), by unit number.
pub fn facings(poles: &[PoleAt]) -> HashMap<u64, usize>;

/// The wires between poles in `poles`, each once.
pub fn spans(poles: &[PoleAt], facings: &HashMap<u64, usize>) -> Vec<WireSpan>;

/// The 16-way direction that picks picture `facing` of `count` (pictures with a
/// `direction_count` are chosen by direction: `round(dir16 / 16 * count) % count`).
pub fn facing_dir16(facing: usize, count: usize) -> u8;
```

**Steps:**
1. Two poles are joined when **either** lists the other in `copper` and both are in `poles`.
   A pair is one wire however many times it's listed.
2. `facings`: for each pole, the directions to every pole it's joined with (other `pos` minus its
   own `pos`), passed to `ends.facing(...)`. A pole with no joined poles gets `facing` of an
   empty list (0).
3. `spans`: one `WireSpan` per joined pair, with `a` the pole with the **lower** unit number.
   `a = pos + ends.ends[facing].wire`, `shadow_a = pos + ends.ends[facing].shadow` (the
   `[f32; 2]` offsets converted to `f64`), and the same for `b`. Look up each pole's facing in
   `facings`, using 0 if it's missing. Sort the result by `(unit a, unit b)` so the output is
   stable.
4. `facing_dir16`: `(facing as f64 * 16.0 / count.max(1) as f64).round() as u8` (rounded, not floored:
   flooring loses a step for counts above 8).
5. Doc comments on the module and on each public item. Use a `HashMap<u64, usize>` from unit
   to index in `poles` for lookups.

**Out of scope:** drawing, the game loop, the assets crate.

**Acceptance:** tests in the new file, using
`PoleWires { ends: vec![WireEnd { wire: [0.0, -2.5], shadow: [2.0, 0.0] }; 4] }`
(`WireEnd` is `unleashed_assets::wires::WireEnd`):
- Poles 1 at (0,0) listing [2], and 2 at (5,0) listing [] → one span, `a == [0.0, -2.5]`,
  `b == [5.0, -2.5]`, `shadow_a == [2.0, 0.0]`, `shadow_b == [7.0, 0.0]`.
- Both listing each other → still one span.
- Pole 1 listing 3, where 3 isn't in `poles` → no spans.
- Pole 7 at (0,0) and pole 3 at (5,0), joined → `a` is pole 3's end (`[5.0, -2.5]`).
- Facings: a pole joined east-west gets 2, north-south gets 0 (matching the assets tests).
- `facing_dir16(f, 4)` is `4 * f`, and for every `count` in 1..=16 and `f < count`,
  `((facing_dir16(f, count) as f32 / 16.0 * count as f32).round() as usize) % count == f`.

Then `cargo fmt`, `cargo clippy --workspace --all-targets` (no warnings; `dead_code` warnings
are expected until W4, so add `#![allow(dead_code)]` at the top of the new file with the comment
`// Used by the game loop from the next change.`) and `cargo test --workspace`.

---

## W3: Graphics loads the wire pictures and draws wire spans

**Goal:** `Graphics` measures the wire pictures when it makes its database, and can add a
wire's sprites (wire and shadow) for a list of spans.

**Context:** read `client/crates/app/src/graphics.rs` in full (`prepare`, `push_layer`,
`place`, `SHADOW_PASS`), and `client/crates/assets/src/wires.rs` (`WirePictures::measure`,
`WireStyle`, `WireLook::strip` and `thickness`, `hang`, `sag_scale`, `WirePiece`).

**Files:** `client/crates/app/src/graphics.rs` only.

**Interfaces:**
```rust
/// A wire to draw, in tiles: the ends of the wire, and of its shadow.
pub struct WireEnds {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub shadow_a: [f64; 2],
    pub shadow_b: [f64; 2],
}

impl Graphics {
    /// Adds the sprites of hanging copper wires and their shadows to `out`.
    pub fn place_wires(&mut self, wires: &[WireEnds], out: &mut Vec<(SortKey, SpriteInstance)>);
}
```
(W2 has its own `WireSpan` with the same fields. W4 converts one to the other, so the two
briefs don't depend on each other.)

**Steps:**
1. In `prepare`'s thread, after `GraphicsDb::from_dump(...)`, make `db` mutable and measure the
   wire pictures:
   ```rust
   match db.wire_pictures.as_ref().map(|p| p.measure(&install)) {
       Some(Ok(style)) => db.wires = Some(style),
       Some(Err(e)) => log::warn!("wires not drawn: {e:#}"),
       None => log::warn!("wires not drawn: no wire pictures in the data"),
   }
   ```
2. `place_wires`: return at once if there's no `db` or no `db.wires`. Clone the `WireStyle`
   first (it's small), so `self` can be borrowed mutably for `push_layer`. Then, for each wire:
   - `length` = the distance from `a` to `b`; `scale = sag_scale(length)`.
   - The wire: `hang(a, b, [0.0, 1.0], &style.copper, scale, &mut pieces)` (it hangs down on
     screen).
   - The shadow: `hang(shadow_a, shadow_b, [-1.0, 0.0], &style.shadow, scale, &mut pieces)` (it
     hangs west), using the **same** `scale`.
   - Each piece: `push_layer(&look.strip, (piece.centre[0], piece.centre[1]),
     [piece.length as f32 + 1.0 / 32.0, look.thickness()], piece.angle as f32, look.strip.tint,
     key, out)`. The 1/32 tile overlap hides the seams between pieces. The key is
     `(pass, RenderLayer::Wires, (piece.centre[1] * 256.0) as i64, (piece.centre[0] * 256.0) as i64, i)`,
     where `pass` is `2` for the wire and `SHADOW_PASS` for its shadow, and `i` is the piece's
     index in its wire (`u16`).
   - Reuse one `Vec<WirePiece>`, cleared for each wire and each shadow.
3. Add `#[allow(dead_code)]` with the comment `// Called by the game loop from the next change.`
   on `place_wires` and `WireEnds`, as W4 adds the caller.

**Out of scope:** `place`, the game loop, the assets crate. Don't change `push_layer`.

**Acceptance:** `cargo fmt`, `cargo clippy --workspace --all-targets` (no warnings) and
`cargo test --workspace`. There's no unit test for this one; it's checked visually after W4.

---

## W5: A harness case for wires

**Goal:** `harness.py` paints the wires scene and checks two wire views.

**Context:** read `tools/capture/cases.json` and the `wires_scene` function in
`tools/capture/unleashed-capture/control.lua` (it paints 72 x 48 tiles of sand around its
centre, with pole pairs from x -30 to 30 and y -19 to 16 relative to it).

**Files:** `tools/capture/cases.json` only.

**Steps:**
1. Add `{"name": "wires", "at": "100,0"}` at the end of `scenes` (x 64..136 is clear of the
   other scenes).
2. Add these cases at the end of `cases`:
   - `{"name": "wires", "at": "100,0", "size": "2304x1536"}`: the whole scene at zoom 1.
   - `{"name": "small-wires", "at": "88,-16", "zoom": 2, "size": "1536x512"}`: three small-pole
     pairs, close up.
3. Keep the file's formatting: one case per line, one-space JSON indentation.

**Out of scope:** `baseline.json` (the first harness run gives the baseline), the Lua mod, the
Python scripts.

**Acceptance:** `python3 -c "import json; json.load(open('tools/capture/cases.json'))"` succeeds,
and `git diff` shows only the added lines.

---

## W4: Draw the wires in the game loop

**Needs:** W1, W2, W3 and W5 merged into `wires`.

**Goal:** the client draws copper wires between visible poles, and turns each pole's picture
to face its wires.

**Context:** read `client/crates/app/src/game.rs` (`scene`), `client/crates/app/src/wires.rs`
(W2), `Graphics::place_wires` and `WireEnds` (W3), and `GraphicsDb::poles`
(`client/crates/assets/src/lib.rs`).

**Files:** `client/crates/app/src/game.rs`; remove the `allow(dead_code)` lines W2 and W3 added in
`client/crates/app/src/wires.rs` and `client/crates/app/src/graphics.rs`.

**Steps:**
1. In `scene`, before `let mut graphics = ...` (so only shared borrows are live), collect the
   poles. Go over the same chunk range as the belts loop (`lo - 1 ..= hi + 1`, which is wide
   enough for the longest vanilla wire). For each entity whose prototype name is in
   `db.poles` (with `db` from `self.graphics.as_ref().and_then(|g| g.db.as_ref())`), push
   `wires::PoleAt { unit: e.unit, pos: [e.x as f64 / 256.0, e.y as f64 / 256.0], ends, copper: &e.copper }`.
   Skip entities with `unit == 0`.
2. Compute `let facing = wires::facings(&poles);` and `let spans = wires::spans(&poles, &facing);`.
   Also build `let pole_dir: HashMap<u64, u8>` from unit to `wires::facing_dir16(f, pole.ends.ends.len())`.
   Then drop `poles`, so the borrow of the database ends before `graphics` is borrowed mutably.
   Without a database, both are empty.
3. In the chunk entity loop, pass `pole_dir.get(&e.unit).copied().unwrap_or(e.dir)` as the
   direction instead of `e.dir`.
4. After the character is drawn and before `g.flush()`, convert each `WireSpan` to a
   `graphics::WireEnds` with the same fields and call `g.place_wires(&ends, &mut self.sorted)`
   (only when `self.graphics` is `Some`).
5. Remove the `allow(dead_code)` attributes and their comments from W2 and W3.

**Out of scope:** movers (poles don't move), the protocol, the assets crate, the renderer.

**Acceptance:** `cargo fmt`, `cargo clippy --workspace --all-targets` (no warnings),
`cargo test --workspace`, and `cargo build --release`. The visual check is done afterwards by
the factorio-tester (harness `--only wires small-wires`).
