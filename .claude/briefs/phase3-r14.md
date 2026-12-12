# Phase 3, round 14 briefs: look.py play-build failures (look/20261212-165533)

Evidence and the user's rules (2026-12-12):
- **Belt drag across an obstacle with too few undergrounds** (play-build-underground-none). The user: holding belts
  and dragging across an obstacle, the game places an underground pair around it. Entrance AND exit are ghosts
  unless the inventory holds 2 or more undergrounds; no real belt is left on the entrance tile, just the ghost
  underground; the belts carry on as real builds. The client today leaves a gap (belt_drag.rs `advance`, Blocked
  arm, `left >= 2` filter; `None =>` skip branch).
- **Held inserter target boxes** (play-build-inserter-arm). Game window grab (captures/hl-both/window.png): white
  corner brackets, the same sprite as the hover box's related marks, round the selection box of the entity at the
  held inserter's pickup point and of the one at its drop point; none over open ground (captures/hl-open). The
  client draws none for a held inserter (it does for a hovered one: `highlight::secondary`).
- **Held offshore pump keeps its fitted facing** (play-build-pump-run-out). The user: in the game the held pump
  stays turned the way it last turned to fit a shore after the cursor leaves that tile; the client's turn
  (`place_spots::turn_to_fit` in `Game::preview_as`) is per frame and never stored in the hand.

Parallel: UG1 (client: belt_drag.rs, game.rs drag/build code, protocol), UB1 (bridge repo), IB1 (client:
highlight.rs, game.rs `scene` only) and PK1 (client: hand.rs, main.rs, one new game.rs method after `preview_as`) all start together. UG1, IB1 and PK1 all
change game.rs, in different functions (UG1: `drag_build`, `drag_belts`, `build_json_of` ~2094, tests ~2819;
IB1: `scene` ~1800 and ~1921; PK1: a new method after `preview_as` ~677); they merge one after the other.

Every client brief: work in your worktree with `CARGO_TARGET_DIR=target-<worktree>`; run
`cargo test -p unleashed-app` (and `-p unleashed-protocol` for UG1) from `client/`; `cargo build --release`
must compile. Write files with the Write/Edit tools, never heredocs.

---

## UG1 (client): a real belt drag with too few undergrounds puts a ghost underground pair round an obstacle

Goal: a real (non-ghost) belt drag that reaches an obstacle with fewer than 2 undergrounds in the inventory plans
the same pair it would with enough, sends both undergrounds as ghost builds with a new `take_belt` flag (so the
bridge takes back a real belt on the entrance tile), and keeps laying real belts after the exit.

Files: `client/crates/app/src/belt_drag.rs`, `client/crates/app/src/game.rs`, `client/crates/protocol/src/lib.rs`.

Context (client/crates):
- `app/src/belt_drag.rs`: `pub enum Spot { Free, Blocked, TooFar, Same }` (TooFar: a belt could go there but it is
  out of reach), `pub struct Under { pub max_distance: u32, pub have: u32 }`, `pub enum Step { Belt { tile, dir },
  Underground { tile, dir }, MoveExit { from, tile, dir } }`, `pub struct BeltDrag` (fields `head, dir, budget,
  head_exit, belts_left, head_ghost, entrance, tail, tail_entrance`; constructor `start` ~80).
  `pub fn advance(&mut self, cursor: [i64; 2], spot: impl Fn([i64; 2]) -> Spot, under: Option<Under>) -> Vec<Step>`
  (~129). Its locals: `exit_head` (from `self.head_exit`), `entrance`, `head0`, `tile(j)`, `last`, `j`, `k`, `out`.
  The `Spot::Blocked` arm (~166) first handles `moved` (an exit this drag made moving on), then:
  ```
  let left = self.budget.unwrap_or(0);
  let reach = under.filter(|_| left >= 2 && !exit_head).map(|u| u.max_distance as i64);
  let exit = reach.and_then(|r| (j + 1..=last + r).find(|&e| spot(tile(e)) == Spot::Free));
  match exit {
      Some(e) if e > k => break,
      Some(e) => { ...pushes Step::Underground at tile(last) and tile(e), budget -= 2, exit_head = true,
                   entrance = Some(tile(last)), last = e, j = e + 1 ... }
      None => match (j + 1..=k).find(|&e| spot(tile(e)) == Spot::Free) { Some(e) => j = e, None => break },
  }
  ```
  `advance_ghosts` calls `advance` with `belts_left` and `budget` taken out (so a ghost drag never has `left < 2`).
- `app/src/game.rs:789` `fn drag_build(&self, item: &str, tile: [i64; 2], dir: u8, ghost: bool, super_forced: bool)
  -> Command`; `game.rs:839` `pub fn drag_belts(...) -> Vec<Command>`, whose step loop maps `Step::Belt`,
  `Step::Underground` (with `under_item?`) and `Step::MoveExit` (sets `replace_exit`) to commands.
- `protocol/src/lib.rs:~110` `Command::Build { item, x, y, dir, ghost, super_forced, mirror, slot, replace_exit,
  force_exit }`; JSON at ~455, where `force_exit` adds `"ex": 1` (~473). Constructors: lib.rs tests ~557, ~577,
  ~596, ~613; game.rs ~791 (`drag_build`), ~2094 (`build_json_of`); a full destructuring pattern at game.rs ~2819.

Interfaces:
```rust
// protocol/src/lib.rs, Command::Build gains, after force_exit:
    /// `take_belt`: a real transport belt on the build's tile is taken back into the character first (`tb`);
    /// a belt drag sends it with the ghost underground pair it puts round an obstacle.
    take_belt: bool,

// belt_drag.rs, Step gains:
    /// An underground of the pair round an obstacle, built as a ghost because the inventory has fewer
    /// than 2 (the game's rule); a real belt on its tile is taken back.
    GhostUnderground { tile: [i64; 2], dir: u8 },

// belt_drag.rs, BeltDrag gains a private field, initialised false in `start`:
    /// The head exit is a ghost of a ghost pair (`Step::GhostUnderground`): it is not moved on.
    head_exit_ghost: bool,
```

Steps:
1. protocol: add `take_belt` as above. Add `take_belt` to the destructuring pattern
   `Command::Build { item, x, y, dir, ghost, super_forced, mirror, slot, replace_exit, force_exit } =>` at
   lib.rs ~455, and in that arm add `"tb": 1` when `take_belt` is true, in the same way
   `force_exit` adds `"ex": 1`; nothing when false. Add `take_belt: false` to every existing constructor (lib.rs
   tests, game.rs ~791 and ~2094) and `take_belt` to the full pattern at game.rs ~2819 (bind it as `_` or check
   `false` there, matching how that test treats `force_exit`).
2. belt_drag.rs: add the `Step::GhostUnderground` variant and the `head_exit_ghost` field.
3. In `advance`: add a local `let mut ghost_exit = self.head_exit_ghost;`. Set `ghost_exit = false` wherever the
   function sets `exit_head = false` (the Same and Free arms) and in the existing real-pair `Some(e)` branch;
   store `self.head_exit_ghost = ghost_exit;` next to `self.head_exit = exit_head;` at the end.
   In the `moved` computation change `.filter(|_| exit_head)` to `.filter(|_| exit_head && !ghost_exit)`.
4. In the Blocked arm, after `let exit = ...;` and before the existing `match exit`, insert this block; the
   existing `match exit { ... }` follows it unchanged:
   ```
   // The game's rule: with fewer than 2 undergrounds the pair is still placed, both ends as ghosts.
   if exit.is_none() && !exit_head && left < 2 && let Some(u) = under {
       let r = u.max_distance as i64;
       match (j + 1..=last + r).find(|&e| matches!(spot(tile(e)), Spot::Free | Spot::TooFar)) {
           Some(e) if e > k => break,
           Some(e) => {
               if matches!(out.last(), Some(Step::Belt { tile: t, .. }) if *t == tile(last)) {
                   out.pop();
                   if let Some(n) = self.belts_left {
                       self.belts_left = Some(n + 1);
                   }
               }
               out.push(Step::GhostUnderground { tile: tile(last), dir });
               out.push(Step::GhostUnderground { tile: tile(e), dir });
               if last == 0 && self.tail == head0 {
                   self.tail_entrance = true;
               }
               exit_head = true;
               ghost_exit = true;
               entrance = Some(tile(last));
               last = e;
               j = e + 1;
               continue;
           }
           None => {} // falls on to the existing `match exit`, whose `None` arm skips to the next free tile
       }
   }
   ```
   `self.budget` is not changed by a ghost pair. When `left >= 2`, `under` is None or `exit_head`, the block does
   nothing and behaviour is as today.
5. `advance_back` is not changed (a backwards drag keeps today's behaviour; out of scope).
6. game.rs `drag_belts` step loop: add
   `Step::GhostUnderground { tile, dir } => { let mut build = self.drag_build(under_item?, tile, dir, true,
   super_forced); if let Command::Build { take_belt, .. } = &mut build { *take_belt = true; } Some(build) }`.
   Any other `match` on `Step` in the crate (search `Step::Underground`) gets the same arm treatment so it compiles:
   treat `GhostUnderground` like `Underground` there.
7. Update the two tests that encode the gap, with their comments:
   - `a_ghost_underground_does_not_set_the_real_budget`: the second assertion becomes
     `assert_eq!(d.advance([9, 0], line(&[7, 8], &[], &[]), none), vec![gunder(6), gunder(9)]);` with the comment
     "The real drag has none to use: the pair is ghosts, and the belt on the entrance tile is not built."
   - `a_real_underground_does_not_limit_the_ghost_budget`: the first assertion becomes
     `vec![gunder(1), gunder(4), belt(5)]`; the second stays `vec![belt(6), under(6), under(9)]`.
   - `too_few_undergrounds_leave_a_gap` (~453): its first assertion (`have: 1`) becomes
     `vec![gunder(1), gunder(4), belt(5)]` and the test is renamed `too_few_undergrounds_make_a_ghost_pair`; its
     second half (`under` = None) stays a gap, unchanged.
   Add the helper `fn gunder(x: i64) -> Step { Step::GhostUnderground { tile: [x, 0], dir: 1 } }` beside `under`.

Out of scope: `advance_back`, ghost drags (`advance_ghosts`), the bridge (UB1), the preview, cases.json.

Acceptance (belt_drag.rs tests, start `BeltDrag::start([0, 0], 1)`, `none = Some(Under { max_distance: 5, have: 0 })`,
`one = Some(Under { max_distance: 5, have: 1 })`):
- `a_real_drag_with_one_underground_makes_a_ghost_pair`: `d.advance([5, 0], line(&[2, 3], &[], &[]), one)` ==
  `vec![gunder(1), gunder(4), belt(5)]`; then `d.advance([9, 0], line(&[2, 3, 7, 8], &[], &[]), one)` ==
  `vec![gunder(6), gunder(9)]` (belt(6) is popped in the same call; the budget stays 1, so the second pair is
  ghosts too).
- `a_ghost_pair_takes_the_head_belt_built_earlier`: `d.advance([1, 0], line(&[2, 3], &[], &[]), none)` ==
  `vec![belt(1)]`; then `d.advance([4, 0], line(&[2, 3], &[], &[]), none)` == `vec![gunder(1), gunder(4)]`.
- `a_ghost_pair_waits_for_the_cursor_to_reach_its_exit`: `d.advance([3, 0], line(&[2, 3], &[], &[]), none)` ==
  `vec![belt(1)]` (exit 4 is past the cursor: break before the pair, the belt at 1 stays).
- `a_ghost_exit_may_be_out_of_reach`: `d.advance([5, 0], line(&[2, 3], &[4], &[]), none)` ==
  `vec![gunder(1), gunder(4), belt(5)]`.
- `a_ghost_pair_gives_its_entrance_belt_back`: `d.limit_belts(2)`; `d.advance([5, 0], line(&[2, 3], &[], &[]), none)`
  == `vec![gunder(1), gunder(4), belt(5)]`; then `d.advance([7, 0], line(&[2, 3], &[], &[]), none)` ==
  `vec![belt(6)]` (2 belts: belt(1) given back, belt(5), belt(6); none left for 7).
- `a_ghost_exit_is_not_moved_on`: `d.advance([4, 0], line(&[2, 3, 5], &[], &[]), none)` ==
  `vec![gunder(1), gunder(4)]`; then `d.advance([7, 0], line(&[2, 3, 5], &[], &[]), none)` == `vec![belt(6), belt(7)]`
  (the head is a ghost exit: no `MoveExit` and no second pair from it, so the obstacle at 5 is skipped).
- protocol test `build_take_belt_sends_tb`: a `Command::Build` with `ghost: true, take_belt: true` serialises with
  `"tb": 1` and `"ghost": 1`; with `take_belt: false` it has no `tb` key.
- `cargo test -p unleashed-app -p unleashed-protocol` passes; `cargo build --release` compiles.

---

## UB1 (bridge): a ghost underground build with `tb` = 1 takes back a real belt on its tile first

Goal: a `build` command with `ghost` = 1, `tb` = 1 for an `underground-belt` item mines any real transport belt
of the player's force on the build's tile into the character before the ghost is created.

Repo: /home/jim/repos/Unleashed-Bridge, branch from `main` in your own worktree.

Files: `mod/scripts/building.lua`, `docs/PROTOCOL.md`.

Context:
- `mod/scripts/building.lua` `function M.build(cmd)` (~524). It computes `position` (snapped), `surface =
  puppet.surface(c)`, then ~576:
  ```
  if cmd.ghost == 1 then
    return build_ghost(c, proto, position, direction, cmd.m == 1, cmd.sf == 1, old, cmd.ex == 1)
  ```
- `puppet.mine_for_build(c, entities)` mines a list of entities into the character as a build's own removal
  (used by `remove_old_exit`, building.lua ~194), sending the removals.
- docs/PROTOCOL.md line ~180, the `build` row, lists the optional fields (`ex` is the last one described).

Steps:
1. Just before `if cmd.ghost == 1 then` add:
   ```
   -- UB1: a belt drag's ghost underground pair round an obstacle takes back the real belt on the entrance tile, as the
   -- game leaves none there.
   if cmd.ghost == 1 and cmd.tb == 1 and proto.type == "underground-belt" then
     local belts = surface.find_entities_filtered{
       area = { { position.x - 0.4, position.y - 0.4 }, { position.x + 0.4, position.y + 0.4 } },
       type = "transport-belt", force = c.force }
     if #belts > 0 then
       puppet.mine_for_build(c, belts)
     end
   end
   ```
2. PROTOCOL.md `build` row: add `tb` (1: with `ghost`, for an underground belt: a real transport belt on the tile is
   mined into the character first; the client's belt drag sends it with the ghost pair it puts round an obstacle when
   the inventory has fewer than 2 undergrounds) to the field list, and one sentence saying the same in the
   description after the `ex` sentence.

The belt is mined before `build_ghost`'s own checks because the game won't place the underground over it; if the
ghost is then refused the belt stays in the inventory (accepted).

Out of scope: real builds, other entity types, the client.

Acceptance: `luac -p mod/scripts/building.lua` (or `luac5.2`/`luac5.4`, whichever exists) is clean;
`tools/run-tests.sh` passes all suites as before. (The live check is the tester's, after merge.)

---

## IB1 (client): a held inserter boxes the entities at its pickup and drop points

Goal: while an inserter is held, the entities at its pickup and drop points get the white related box, as for a
hovered inserter.

Files: `client/crates/app/src/highlight.rs`, `client/crates/app/src/game.rs` (`scene` only).

Context (client/crates/app/src):
- highlight.rs: `pub trait Facts { fn arm(&self, name: &str) -> Option<([f32; 2], [f32; 2])>; ... }` (implemented for
  `GraphicsDb`), `pub fn turn_quarter(v: [f64; 2], dir4: u8) -> [f64; 2]`, private `fn is_resource(world: &World,
  t: &Target) -> bool`, `use crate::belts::dir4;`, `use crate::pick::{Picked, pick, turn_box};`.
  `secondary` (~65) boxes a hovered inserter's targets like this:
  ```
  for p in [pickup, drop] {
      let Some(hit) = pick(world, p) else { continue };
      if hit.target == hovered.target || is_resource(world, &hit.target) { continue; }
      let key = (hit.target.unit, hit.target.x, hit.target.y);
      if !white.iter().any(|(k, _)| *k == key) { white.push((key, hit.sel)); }
  }
  ```
  Tests (~220+): fixtures `world()` (protos 10 wooden-chest/container, 20 inserter, 30 pole, 40 iron-ore/resource;
  selection [-0.5,-0.5,0.5,0.5]), `place(&mut w, proto, x, y, dir, unit)`, `TestFacts` (inserter arm: pickup
  [0, -1], drop [0, 1.2]).
- game.rs `scene`: ~1800 `let ghost_boxes: Vec<[f64; 4]> = match (&self.preview, building_of(self.graphics.as_ref()))
  {...}` is computed before `if let Some(g) = self.graphics.as_mut() {` (~1816). The preview block draws, ~1921:
  `if kind == "inserter" { g.place_inserter_marks(&p.entity, x, y, p.dir, &mut self.sorted); }`. Hovered related
  boxes use `g.place_cursor_box_kind(BoxKind::Related, sel, 10 + 4 * boxes, &mut self.sorted)`. `Preview.pos` is
  `[f64; 2]` in tiles, `Preview.dir` 16-way.

Interfaces:
```rust
// highlight.rs
/// The selection boxes of the entities a held inserter `name` at `pos` (tiles) facing `dir16` would take from and
/// put into: pickup first, then drop; none for open ground or a resource, one box for one entity at both; empty if
/// `name` is not an inserter.
pub fn held_inserter_targets(world: &World, facts: &impl Facts, name: &str, pos: [f64; 2], dir16: u8) -> Vec<[f64; 4]>
```

Steps:
1. highlight.rs: implement `held_inserter_targets`: `let Some((pickup, drop)) = facts.arm(name) else { return
   Vec::new() };` turn each point with `turn_quarter([px as f64, py as f64], dir4(dir16))` and add `pos`; for each
   point (pickup, then drop): `pick(world, p)`; skip None and `is_resource`; skip a target already in the list
   (same `(unit, x, y)`); push `hit.sel`.
2. game.rs `scene`: next to `ghost_boxes` (before `self.graphics.as_mut()`), add
   ```
   // A held inserter boxes what it would take from and put into, as the game does.
   let inserter_boxes: Vec<[f64; 4]> = match (&self.preview, self.graphics.as_ref().and_then(|g| g.db.as_ref())) {
       (Some(p), Some(db)) => highlight::held_inserter_targets(&self.world, db, &p.entity, p.pos, p.dir),
       _ => Vec::new(),
   };
   ```
   and inside `if kind == "inserter" {`, after `place_inserter_marks`:
   ```
   for (i, sel) in inserter_boxes.iter().enumerate() {
       g.place_cursor_box_kind(BoxKind::Related, *sel, 10 + 4 * i as u16, &mut self.sorted);
   }
   ```
   (If `self.graphics.as_ref().and_then(|g| g.db.as_ref())` doesn't give a `&GraphicsDb` that implements `Facts`,
   use exactly the expression line ~1781 passes to `highlight::secondary`.)

Out of scope: the hovered marks, `place_inserter_marks`, constants, other previews.

Acceptance (highlight.rs tests, `w = world()`):
- `held_inserter_boxes_its_pickup_and_drop`: place chest 10 at (0.5, 0.5) unit 1 and chest 10 at (0.5, 2.5) unit 3;
  `held_inserter_targets(&w, &TestFacts, "inserter", [0.5, 1.5], 0)` == `vec![[0.0, 0.0, 1.0, 1.0], [0.0, 2.0, 1.0, 3.0]]`.
- `held_inserter_turned_round_swaps_them`: same world, dir16 8 → `vec![[0.0, 2.0, 1.0, 3.0], [0.0, 0.0, 1.0, 1.0]]`.
- `held_inserter_over_open_ground_boxes_nothing`: same world, pos [5.5, 1.5], dir 0 → empty.
- `held_inserter_does_not_box_ore`: place ore 40 at (0.5, 5.5) unit 5 only; pos [0.5, 4.5], dir 0 → empty.
- `a_held_non_inserter_boxes_nothing`: chests as in the first test, name "wooden-chest", pos [0.5, 1.5] → empty.
- `cargo test -p unleashed-app` passes; `cargo build --release` compiles.

---

## PK1 (client): a held offshore pump keeps the facing it turned to fit a shore

Goal: once a held offshore pump's preview turns to fit a shore, the hand keeps that facing, so the preview stays
turned after the cursor leaves the tile, as in the game.

Files: `client/crates/app/src/hand.rs`, `client/crates/app/src/game.rs` (one new method after `preview_as`),
`client/crates/app/src/main.rs`.

Context (client/crates/app/src):
- hand.rs `pub struct Hand { pub item: Option<String>, pub dir: u8, pub mirror: bool }`, `pub fn set_dir(&mut self,
  dir: u8)` (~60), `pub fn build_dir(&self, proto: &BuildProto) -> u8` (~91). Tests (~153): `fn proto(rotation: u8,
  flippable: bool) -> BuildProto` (kind "test").
- game.rs `preview_as` (~634): for `proto.kind == "offshore-pump"`, `dir = place_spots::turn_to_fit(...)` (returns
  the hand's dir when nothing fits); the result is `Preview.dir`. `Preview.item` is the held item;
  `building_of(self.graphics.as_ref())` gives the `BuildDb`; `db.item_entity(item) -> Option<(&str, &BuildProto)>`.
- main.rs ~759, once per frame with `game: &mut Game`:
  `game.preview = if self.controls.map { None } else { game.work_out_preview(at.into(), pose.map(|p| p.pos), shift) };`

Interfaces:
```rust
// hand.rs, impl Hand
/// A held offshore pump keeps the facing its preview turned to (`fitted`, 16-way) to fit a shore, as the game's
/// cursor does; anything else is left as it is.
pub fn keep_fitted(&mut self, proto: &BuildProto, fitted: u8)
```

Steps:
1. hand.rs: `keep_fitted`: `if proto.kind == "offshore-pump" && fitted != self.build_dir(proto) { self.set_dir(fitted); }`.
2. game.rs, `impl Game`, right after `preview_as` (`graphics` is a private field and `building_of` a private fn of
   game.rs, so this lives there):
   ```
   /// A held offshore pump keeps the facing its preview turned to fit the shore (by type, as the game does).
   pub fn keep_fitted_dir(&mut self) {
       let Some(p) = &self.preview else { return };
       let Some(db) = building_of(self.graphics.as_ref()) else { return };
       let Some((_, proto)) = db.item_entity(&p.item) else { return };
       let (proto, dir) = (proto.clone(), p.dir);
       self.hand.keep_fitted(&proto, dir);
   }
   ```
3. main.rs, on the line right after `game.preview = if self.controls.map { ... };` (~759): `game.keep_fitted_dir();`.

Out of scope: `turn_to_fit`, `preview_as`, rotation keys.

Acceptance (hand.rs tests; `pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false) }`):
- `a_held_pump_keeps_its_fitted_facing`: `Hand { item: Some("p".into()), dir: 4, mirror: false }`;
  `keep_fitted(&pump, 0)` → `dir == 0`.
- `a_pump_that_did_not_turn_keeps_its_facing`: dir 4, `keep_fitted(&pump, 4)` → `dir == 4`.
- `other_entities_do_not_keep_a_fitted_facing`: `proto(4, false)` (kind "test"), dir 4, `keep_fitted(.., 0)` → `dir == 4`.
- `cargo test -p unleashed-app` passes; `cargo build --release` compiles.
