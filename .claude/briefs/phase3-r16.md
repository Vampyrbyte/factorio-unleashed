# Phase 3, round 16 briefs: look.py notes (look/20261214-131510)

Evidence (2026-12-14, captures in the session scratchpad, factorio-tester under the capture lock):
- play-build-pipe-pair: the client draws a blue two-way fluid arrow on a held pipe-to-ground; the game draws none
  (user confirmed: no blue arrows on held pipe-to-ground, nor on pipes). In base 2.1.25 `hide_connection_info` is set
  on each pipe connection (pipe, pipe-to-ground, storage-tank, the pump's input), not on the fluid box; the client
  reads it only from the fluid box (`assets/src/fluid.rs:98`).
- play-build-pipe-pair: a held pipe-to-ground's shadow darkens an overlapping placed pipe-to-ground in the client, not
  in the game (F2).
- play-bulk-inserter-1: for a 180° belt (north) to chest (south) swing the game's hand goes out via the west side and
  returns the same way; the client's swings pass the east side (F3).

---

## F1 (client): per-connection hide_connection_info hides a held entity's fluid arrows

Goal: a build preview draws no fluid indication arrow for a pipe connection whose own `hide_connection_info` is true
(pipe, pipe-to-ground, storage tank, the pump's input), as the game does.

Repo: /home/jim/repos/Factorio-Unleashed, branch `f1-conn-hide-info` from `phase3` (9942205 or later) in your own
worktree (`git worktree add ../FU-f1 -b f1-conn-hide-info phase3`), build with `CARGO_TARGET_DIR=target-f1`. Never
`git checkout` in the main checkout.

Files: `client/crates/assets/src/fluid.rs`, `client/crates/app/src/graphics.rs`.

Context:
- `fluid.rs` `struct FluidConn` (~line 15) has `pub hide_info: bool`, set in `fn read_box(bx: &Value, out: &mut
  Vec<FluidConn>)` (~95) from the fluid box only:
  `let hide_info = bx.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);`
- `hide_info` is used in two places in `graphics.rs`:
  - ~677 in `fluid_layers`: `None => !c.hide_info,` (whether a preview draws the connection's cover). Leave this
    behaviour exactly as it is.
  - ~719 in `place_fluid_arrows`: `for c in boxes.conns.iter().filter(|c| !c.underground && !c.hide_info) {`
- Base 2.1.25 data: pipe-to-ground `fluid_box.pipe_connections` =
  `[{"direction":0,"position":[0,0],"hide_connection_info":true},
    {"connection_type":"underground","direction":8,"position":[0,0],"max_underground_distance":10,"hide_connection_info":true}]`;
  pump = `[{"direction":0,"position":[0,-0.5],"flow_direction":"output"},
           {"direction":8,"position":[0,0.5],"flow_direction":"input","hide_connection_info":true}]`.
- Every `FluidConn { .. }` literal in fluid.rs tests (~205, ~229) lists all fields.

Interfaces: add one field to `FluidConn`, after `hide_info`:
```rust
    /// No flow arrow for this connection in a build preview: its own `hide_connection_info` or its fluid box's.
    pub hide_arrow: bool,
```

Steps:
1. `read_box`: per connection, `let own = c.get("hide_connection_info").and_then(Value::as_bool).unwrap_or(false);`
   and set `hide_arrow: hide_info || own`. `hide_info` stays the box-level value, unchanged; change its doc
   comment's last line to `/// a build preview draws no cover for it (arrows: see `hide_arrow`).`
2. Add `hide_arrow: false` to every `FluidConn` literal in the tests (and anywhere else the compiler asks).
3. `graphics.rs` `place_fluid_arrows`: change the filter to `!c.underground && !c.hide_arrow`. Change nothing else.

Out of scope: covers (`fluid_layers`), the `off_without_recipe` rule, arrow sprites, keys and placement.

Acceptance (in `fluid.rs` tests, `cargo test -p unleashed-assets` passes, and `cargo test --no-run` for the
workspace builds):
- New test `hide_arrow_is_read_per_connection`: dump
  `{"pump":{"p":{"fluid_box":{"pipe_connections":[
     {"flow_direction":"output","direction":0,"position":[0,-0.5]},
     {"flow_direction":"input","direction":8,"position":[0,0.5],"hide_connection_info":true}]}}}}`
  → `conns[0].hide_arrow == false`, `conns[1].hide_arrow == true`, and both `hide_info == false`.
- The existing `hide_connection_info_is_read_from_the_fluid_box` also asserts `db.by_name["p"].conns[0].hide_arrow`
  is true and `db.by_name["m"].conns[0].hide_arrow` is false.
