# Items lying on the ground

One brief, in the client and the capture tools, on branch `auto/ground-items` (from `auto/tiles-laid`). The bridge already sends what is needed.

## Measured in the game (2026-12-24, 100 items on `lab-white` at zoom 2, some beside a chest, a belt and a pole)

- An item on the ground is drawn as on a belt: the same pictures, half a tile wide, centred on its position.
- It has a shadow: the picture's own shape in black at half strength, 1/32 tile to the right and 1/32 tile down, under the item. Best fit of 108 tried (offsets of 0 to 5 px, strengths 0.4, 0.5 and 0.6) for a gear, a circuit
  and uranium; the plate's best is one pixel lower, by a hair. Without it the mean difference is 4.62 to 10.23, with it 0.76 to 5.10.
- Items lie over belts and under everything that stands (a chest, a pole's tower); shadows of buildings darken them.
- Of two items that overlap, the one further south is on top, whichever was dropped first.
- The picture variation (coal has 4) is the same when the same scene is built again, but changes when other things are created first: it follows the order of creation, which the bridge doesn't send. So the client
  picks one by the item's id and position. It stays the same while the item lies there, but isn't the game's.

## What the bridge sends

- `gi`: `{"t":"gi","k":TICK,"part":1,"parts":2,"l":[item id, x, y, ...]}`, x and y in 1/256 tile: every item on the ground round the focus, every 30 ticks, faster while the character picks up. Not reliable: a part may be lost.
  Parts of one update share `k`. Each update replaces the last; an empty one means none. Item ids are those of `iprotos`.
- `pku` (already read by the client): what F picked up; a record with `key` 0 was on the ground, `item` its id and `at` where it lay, 1/256 tile. It comes at once.

## GI1 (client and capture tools): draw them

**Files:** `client/crates/protocol/src/messages.rs`, `client/crates/world/src/lib.rs`, `client/crates/app/src/graphics.rs`, `client/crates/app/src/game.rs`, `tools/capture/unleashed-capture/control.lua`, `tools/capture/cases.json`.

**Steps:**
1. `messages.rs`: `pub struct GroundItem { pub item: u32, pub at: [i64; 2] }` (Clone, Copy, Debug, PartialEq) and `ServerMsg::GroundItems { part: u32, parts: u32, items: Vec<GroundItem> }`, decoded beside `"dec"` with
   `records::<3>(array(&v, "l"))`; `part` and `parts` default to 1.
2. `world/src/lib.rs`: `pub ground_items: Vec<GroundItem>` and two private fields: `gi_tick: u64`, the tick of the newest update or pickup used, and `gi_round: (u64, HashMap<u32, Vec<GroundItem>>)`, the parts of the update being collected.
   - `ServerMsg::GroundItems`: the message's tick is `tick.unwrap_or(self.tick)`. Ignore it when it is older than `gi_tick` or than
     `gi_round.0`. When it is newer than `gi_round.0`, start a new round (the unfinished one is dropped: a lost part loses its update). Store
     the part; when `parts` parts are in, `ground_items` becomes all of them in part order, and `gi_tick` the tick.
   - `ServerMsg::PickedUp(p)`: for each record with `key == 0 && left == 0` (with `left` over 0 part of the stack still lies there), remove the first ground item with the same id and `at`. If one was removed, `gi_tick = gi_tick.max(p.tick)`, so an older update can't bring it back. (`PickedUp` is in the
     list of messages the world ignores today; take it out.) Leave the belt part in `game.rs` as it is; only its comment "ground items aren't drawn yet" goes.
   - `clear_world` empties `ground_items` and the round and sets `gi_tick` to 0.
3. `graphics.rs`, beside `place_item`:
   ```rust
   /// Adds an item lying on the ground, centred on `centre` (tiles): its shadow, then its picture.
   pub fn place_ground_item(&mut self, name: &str, variation: u32, centre: (f64, f64), out: &mut Vec<(SortKey, SpriteInstance)>) -> bool
   ```
   The key is `(0, RenderLayer::Item, row, column, sub)` with row and column `(y * 256.0) as i64` and `(x * 256.0) as i64`, as belt items have. Sub 0 is the shadow: the variation's **first** layer only (more layers would darken
   twice), taken from `self.item_layers(name, variation)`: `push_frame(layer, 0.0, c, layer.size_tiles(), [0.0, 0.0, 0.0, GROUND_SHADOW_ALPHA], key, None, out)` with `c` = `centre` + `layer.shift` +
   `GROUND_SHADOW_SHIFT` on both axes. Then `place_item` with sub 1, whose result is returned. Constants, with the measurement in their comments:
   `const GROUND_SHADOW_ALPHA: f32 = 0.5;` and `const GROUND_SHADOW_SHIFT: f64 = 1.0 / 32.0;`. The shadow stays in pass 0, not in the shadow pass: it lies under its own item and over the item to the north.
4. `game.rs`, `scene`: a loop of its own after the belt items' block, inside `if let Some(g) = graphics.as_mut()`: for each of `world.ground_items` in view (with a margin of half a tile), its name from `item_protos` (skip an
   unknown id), `place_ground_item` with the variation from
   ```rust
   /// Which picture an item on the ground shows. The game's follows the order of creation, which isn't sent: this one is fixed by the item and its spot.
   fn ground_variation(item: u32, at: [i64; 2]) -> u32 {
       let mut v = item.wrapping_mul(0x9E37_79B1);
       v ^= (at[0] as u32).wrapping_mul(0x85EB_CA6B);
       v ^= v >> 13;
       v ^= (at[1] as u32).wrapping_mul(0xC2B2_AE35);
       v ^= v >> 16;
       v = v.wrapping_mul(0x27D4_EB2F);
       v ^ (v >> 15)
   }
   ```
5. `control.lua`: a `place` entry with `stack` (an item name) and `dx`, `dy` lays one of that item on the ground at that spot: `surface.create_entity{ name = "item-on-ground", position = ..., stack = { name = ..., count = 1 } }`.
   `dx`, `dy` count as for the other entries. Such an entry needs no `name`; an unknown item goes into `missing` as "place item NAME". Document it in the comment above `play_setup` and in the `_doc` text on `place` in `cases.json`.
6. `cases.json`: a case `play-ground-items`, status "needs play test", `at` `-200,-280`, zoom left out, `setup` with `clear` 12, `research` true and `place`: iron plates at dx -4, -3.6 and -3.2, dy -3; coal at dx -1 to 2 in steps of 1, dy -3;
   a gear at dx 4, dy -3 and an iron plate at dx 4.2, dy -3.1; a steel chest at dx -4, dy 3 with an iron plate at dx -3.4, dy 3; a transport belt at dx 0, dy 3, dir 4, with a gear at dx 0, dy 3.2.
   - No `auto`: picking up already works in the bridge, so an automatic check of the inventory would pass without this change.
   - `controls` `["move-up", "move-down", "move-left", "move-right", "pick-items"]`, title "Items on the ground are drawn, and go when you pick them up", two `play` steps: look at the items north and south of you (same places and sizes in
     both windows, a small shadow at the lower right of each; the plate by the chest is partly behind it, the gear lies on the belt; which of its pictures a piece of coal shows may differ); then walk to the items north of you and hold
     your pick-up control: each item goes in both windows as you pick it up.

**Out of scope:** mining a single item on the ground with the cursor (`mine` with `gi`), dropping items (step 3 of the plan), and the pick-up's flying animation.

**Tests:**
- `messages.rs`: a `gi` line with two items, one at negative coordinates; an empty one; missing `part` and `parts`.
- `world`: two parts make one list, in part order whichever comes first; a part missing keeps the old list, and the next full update replaces it; an empty update clears it; an older update is ignored; `pku` with key 0 removes just that
  item (one of two at the same spot), one with another key or with `left` over 0 removes nothing, a late part of an older round doesn't drop the newer one (order A1, B1, A2, B2 gives B), and an update older than the pickup doesn't bring it back; `clear_world` empties it.
- `graphics.rs`: the shadow sorts just before its item, an item further south after both, everything before `SHADOW_PASS`; the shadow's tint and shift; only one shadow for a picture with two layers.
- `game.rs`: `ground_variation` gives the same value for the same input, and all four values modulo 4 occur for item 1 at `[i * 256, 0]`, i in 0..32.

**Acceptance:** `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check` clean. The tester then captures `play-ground-items` with the build from before and with the fix: the mean difference falls, and the harness is unchanged.
