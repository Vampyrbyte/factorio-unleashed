# Dying and respawning, and the character's own health bar

The briefs, in this order:
- **DR1** (bridge): branch `auto/respawn`, worktree `/home/jim/repos/Unleashed-Bridge-rs` (from `auto/shoot`).
- **DR2** (client: health bar and being dead) , **DR3a** (client: the overlay pass), **DR3b** (client: the death screen) and **DR3c** (capture mod and cases): branch `auto/respawn`, worktree `/home/jim/repos/Factorio-Unleashed/.claude/worktrees/rs` (from `auto/throw`), `CARGO_TARGET_DIR=client/target-rs` (already filled). One commit each.

DR1 and the client's briefs touch different repositories.

## Measured in the game (2.1, 2026-12-25, hidden capture game)

- In single-player the game stands still behind its "You have been defeated" window from `on_player_died` on: no ticks, so no bridge.
- With `player.set_controller{type = defines.controllers.spectator}` in `on_pre_player_died` there is no window and no `on_player_died`. The order in that tick is `on_pre_player_died`, `on_entity_died`, then the corpse exists with everything the character carried. The game runs on and `player.character` is nil. The corpse's `character_corpse_player_index` is then 65536 (nobody's); the attribute can be written.
- From that spectator, `player.ticks_to_respawn = nil` does nothing. `player.ticks_to_respawn = N` (N >= 1) starts the game's own respawn: N ticks later the player has a new character at the force's spawn point, full health, `on_player_respawned` is raised (freeplay gives its pistol and 10 magazines there), and the controller is the character's again.
- The game shows a hurt character's health bar as it does a damaged building's: from the bottom left corner of the selection box (-0.4..0.4, so 3 pips), `floor(ratio * 3)` lit, same colours and thresholds. 125/250: 1 yellow, 180: 2 green, 240: 2 green, 60: none lit (3 grey), 20: none lit. Full health: no bar.
- The client draws a `character-corpse` already (the bridge sends it).

## DR1: the bridge starts the game's respawn (one commit)

`mod/scripts/puppet.lua`, section "Death and respawn":

1. `storage.f3d_fallen` (shared, not in `storage.f3d`): nil, or `{ index = player index, tick = the tick it died, asked = true once the respawn was asked for }`.
2. `M.on_pre_player_died(event)`: only when `not game.is_multiplayer()`, `event.player_index == 1` and the connected client has a Respawn button (`storage.f3d.client` is set and its hello said `rs` 1). A client that only watches, an offscreen one or an older one doesn't say so, and the game then shows its own window. `pcall(player.set_controller, { type = defines.controllers.spectator })`; when that worked, set `storage.f3d_fallen`. Otherwise nothing changes, and the game shows its own window as before. Registered in `M.register`.
3. `M.on_died`: does not set `s.respawn` when `storage.f3d_fallen` was set this tick (`tick == game.tick`): the character has no player any more by then, and the game does the respawning. The rest of the function stays.
4. The corpse gets its player back: `M.own_corpse(event)`, for `on_post_entity_died`, called in tracker.lua's handler. puppet.lua requires tracker.lua, so tracker.lua can't require it back: `tracker.lua` gets `function M.bind_corpse_owner(fn)`, puppet.lua calls `tracker.bind_corpse_owner(M.own_corpse)` as it loads, and the `on_post_entity_died` handler calls it, when set, right before `corpses.on_post_entity_died`, in its own pcall, logged as that one is. When `storage.f3d_fallen` was set this tick and `event.prototype.type == "character"`: every `character-corpse` within 2 tiles of `event.position` on `event.surface_index` whose `character_corpse_tick_of_death == game.tick` gets `character_corpse_player_index = storage.f3d_fallen.index`.
5. A local `ask_respawn()`: with `storage.f3d_fallen` set and not `asked`, sets the player's `ticks_to_respawn = 1` (pcall) and `asked = true`.
6. `M.respawn()` (the client's command): when `storage.f3d_fallen` is set, `ask_respawn()` and return. The rest stays.
7. `M.respawn_left()`: returns 0 while `storage.f3d_fallen` is set and its player has no character. The rest stays.
8. `M.fallen_tick()`, called every tick in control.lua's `on_tick` through `barrier.call("fallen", ...)` after the clients are served: returns at once without `storage.f3d_fallen`. With the player gone or having a character again: clears it. Else, when no client with a Respawn button is connected (as in step 2) or the game is multiplayer now: `ask_respawn()`, so nobody is left a spectator when our client goes away (it counts as gone after its 600-tick timeout or its goodbye) or the save is opened without it.
9. `M.tick()`: `dead` is sent on the first tick without a character as well as on every `DEAD_INTERVAL`th tick, so the client knows at once. `send_dead` returns true when it sent. Without a character: `if not s.dead_said or game.tick % DEAD_INTERVAL == 0 then if send_dead(s) then s.dead_said = true end end`. `dead_said` is cleared once there is a character and in `M.reset`.
   `world.surface()` (world.lua): with no valid puppet and `storage.f3d.death` set, the surface `storage.f3d.death.surface` when it exists, before the setting's: the client stays on the planet it died on.
10. `docs/PROTOCOL.md`: the `respawn` and `dead` rows and the paragraph after "When the client's character dies": in single-player with a client connected the game's window is skipped, the player waits as a spectator until `respawn`, the game then respawns them by its own rules; without a client they respawn by themselves; `on_player_died` isn't raised for other mods in that case, `on_player_respawned` is.
11. Tests in `tests/test_bridge.py`, with what the fake needs in `tests/fake_factorio.lua` (spectator for `set_controller`, `ticks_to_respawn` as measured above, the corpse attributes): dying with a client: spectator, `dead` with `left` 0 and the place on the next tick and not before, no bridge-made character, however long it takes; `respawn` gives one new character by `ticks_to_respawn = 1`, a new `welcome` with its unit follows, `f3d_fallen` is cleared; two `respawn`s ask once; dying on a second surface: a client that connects then gets a welcome with that surface, and `dead` with the place; the corpse is the player's; without a client `on_pre_player_died` does nothing; a client that goes away while dead: the player respawns; multiplayer: `on_pre_player_died` does nothing and the existing respawn tests pass.

Run all suites: `PYTHON=/usr/bin/python3 tools/run-tests.sh` with `PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=/tmp/claude-1000/s/766660735125/scratchpad/pylibs` (18 failures in `tools/mock_server/test_mock_server.py` are known).

Added after the first review: the hello's `rs` (1: the client shows a Respawn button while its character is dead), read where the hello's other fields are and documented in PROTOCOL.md's hello.

After the bridge's review, in place of `asked` (steps 1, 5, 6 and 8):
- `storage.f3d_fallen` is `{ index, tick }`. From the first `fallen_tick` after the death, the game's own countdown runs as a safety net: while the player has no character and `ticks_to_respawn` is nil, it is set to `FALLEN_TICKS` = 36000 (10 minutes). So the player also comes back in a save opened without this mod, and after a while with nobody at the button.
- `ask_respawn()`: sets `ticks_to_respawn = 1` while there is no character and it is nil or above 1. Nothing remembers that it was asked: the button or the next tick asks again when it failed. A failed write is logged once per death.
- `dead`'s `left` stays 0 all the while (the button works), whatever the countdown says.
- The same-tick guard in `on_pre_player_died` goes.
- Tests: a refused write is asked again and works later; the countdown is there on the tick after the death, `left` stays 0, the button brings it to 1, two presses respawn once; it runs out by itself: one respawn; the multiplayer test's hello says `rs` 1.

## DR2: the client knows it is dead, and shows its own health (one commit)

1. `protocol/src/messages.rs`: the `me` message gains `hp: Option<u32>` and `mhp: Option<u32>`; `"dead"` parses to `ServerMsg::Dead { left: u32, at: Option<[i64; 2]> }` (`left` missing: 0; `at` from `x` and `y`, 1/256 tiles, None unless both are there). `protocol/src/lib.rs`: `Command::Respawn`, `{"t": "respawn"}`, sent as `Command::Gun` is and listed where it is.
2. `world/src/lib.rs`:
   ```rust
   /// The character is dead: ticks until it respawns by itself (0: it waits for the Respawn button).
   #[derive(Debug, Clone, Copy, PartialEq)]
   pub struct Dead {
       pub left: u32,
       /// The latest tick that said so.
       pub tick: u64,
   }
   ```
   `World::dead: Option<Dead>`. `ServerMsg::Dead` sets it (tick: the message's, or `self.tick`), and sets `player` to None and `player_state` to its default. `Me` is ignored entirely when `dead` is set and the message's tick is not later than `dead.tick` (packets can come late); otherwise it clears `dead` and is applied as now (one without a tick is ignored while dead). `dead` isn't sent reliably and can come late too: `World` keeps `alive_tick`, the latest tick of an applied `Me` or of a `Welcome` with a character (`u != 0`), and a `Dead` with an earlier tick is ignored. A `Welcome` with a character clears `dead`; one with `u == 0` (no character) keeps it, with its tick set to 0 so that a new session's lower ticks count, and sets `player` to None instead of a character at 0, 0. Check every use of `world.player` that a welcome fills today still works with None (the camera jump: item 3).
   `PlayerState::health: Option<f32>`: `hp / mhp` when both are there and `mhp > 0` and `hp < mhp`, else None (full or unknown).
3. `app/src/game.rs`, `update`: on `ServerMsg::Dead` when the world wasn't dead before it: `predicted.clear()`, `walk.clear()`, and `jump_to` is its place in tiles when it has one, so the camera is at the corpse also when the client connects while dead. Nothing draws the character while `world.player` is None; check `scene`.
4. `app/src/main.rs`:
   - `redraw`: the block for `game.playing && game.connected()` also needs `game.world.dead.is_none()`; so the other branch lets go of the held controls every frame while dead, as it does when not connected. Entering death also calls `self.controls.release_all()` and closes the map view (`controls.map = false`, `dragging = false`), then `sync_pan()` (else held pan keys keep the camera moving), and empties the hand (`game.hand.clear()`), once.
   - `input`: while dead, presses do nothing (DR3 adds the button) and releases work as now. F10, F11 and Ctrl+Q work as now.
   - Log once each: `log::info!("died")` on entering, `log::info!("respawned")` when `dead` ends with a character. `App::was_dead: bool`, compared each frame after `game.update`; `respawned` when it goes from true to false and `world.player` is Some.
5. The health bar: in `scene`, when `player_state.health` is Some, there is a player pose and the character isn't in a vehicle (`player_state.vehicle` None), one more entry in `bars`: the corner at the drawn position plus the character prototype's `selection` left and bottom (find the prototype as `player_look` does), its width, and the ratio. Make the corner and width a small pure helper shared with the buildings' if theirs is inline and it fits; don't change theirs otherwise.
6. Tests: the parse of `me` with and without `hp`/`mhp`, of `dead` with and without a place; the command's JSON; the world: `dead` empties the player, a late `me` doesn't bring it back, a later one does, a `dead` older than the last `me` or welcome is ignored, a welcome with a character does, a welcome with `u` 0 has no player; `health` None at full; the bar's corner and width for the character's box.

7. The hello says `rs: 1` when the client plays (not `--spectate`, not offscreen). While spectating, death changes nothing in the input or the camera: no released controls, no ignored presses, no jump.

## DR3a: the overlay pass (one commit)

1. `render`: a new `overlay_pass.rs` with `overlay.wgsl`.
   ```rust
   /// A picture laid over the finished frame, in the window's pixels (not lit, not zoomed).
   pub struct Overlay {
       /// How much the frame under it is darkened, 0 to 1.
       pub dim: f32,
       pub size: (u32, u32),
       /// The picture's top left corner in the window.
       pub at: (i32, i32),
       /// Straight-alpha sRGB, RGBA8, `size` pixels.
       pub rgba: Vec<u8>,
   }
   ```
   `Renderer::set_overlay(&mut self, overlay: Option<&Overlay>)` uploads it (kept until the next call; None draws nothing and costs nothing). `encode` draws it last, after the `if night` block, onto `frame` (not `drawn`), so `draw` and `capture` both have it: first black with alpha `dim` over the whole frame, then the picture, blended in display values (the frame's non-sRGB view, as the display previews are).
   Test with the offscreen renderer as the existing render tests do: a `dim` of 0.5 over a known picture gives half the undimmed capture's values within 1, the overlay's opaque pixels are exact, pixels outside unchanged by the picture; by night too.
## DR3b: the death screen (one commit)

A plain window of our own, not a copy of the game's: the view darkened, a dark panel in the middle with the title and a Respawn button. The words and the font are the game's, read from the install at run time. English only for now.

2. `client/Cargo.toml` `[workspace.dependencies]` and `app/Cargo.toml`: `ab_glyph` (latest 0.2) for the glyphs.
3. `assets`: `pub struct DeathWords { pub title: String, pub respawn: String }` and a loader from `core/locale/en/core.cfg`, section `[gui-game-finished]`, keys `lost` and `respawn` (write a small reader for `[section]` and `key=value` lines): `pub fn death_words(install: &Install) -> Result<DeathWords>`; a font finder `pub fn death_fonts(install: &Install) -> Result<(PathBuf, PathBuf)>` (bold, semibold): `core/locale/en/info.json`, `font."default-bold"` and `font."default-semibold"`, the first file of each, `__core__/` being the install's `data/core/`. Missing files: an `Err`, and the client logs a warning once and uses the words "You have been defeated" and "Respawn" with no text drawn if there is no font; the button works all the same.
4. `app/src/death_screen.rs`, pure functions with tests. `pub struct Rect { pub x: i32, pub y: i32, pub w: u32, pub h: u32 }`; `pub struct Fonts { pub bold: ab_glyph::FontVec, pub semibold: ab_glyph::FontVec }`:
   - `Layout::new(viewport: (u32, u32), scale: f64) -> Layout { panel: Rect, title_y: i32, button: Rect }` in whole pixels: panel 420 by 170, button 180 by 44, both times `scale` (the window's scale factor), the panel centred in the window, the button centred across the panel with its centre 32 (times `scale`) below the panel's centre, the title centred across with its middle 36 above the panel's centre. A window smaller than the panel: the same, clipped by the window.
   - `picture(layout: &Layout, words: &DeathWords, fonts: Option<&Fonts>, scale: f64, state: State) -> Overlay`: the panel only (`size` the panel's size, `at` its corner); `dim` 0.5; panel fill (49, 48, 49), 1-pixel lighter edge (90, 88, 90) at the top and left and darker (25, 24, 25) at the bottom and right; button fill (142, 142, 142), hovered (240, 190, 110), pressed (200, 140, 60), disabled (80, 80, 80), text black; title in bold 26 px, (255, 230, 192); button in semibold 20 px. The glyphs are blended by coverage in straight sRGB values.
   - State: `Normal`, `Hovered`, `Pressed`, `Waiting(seconds)`. `Waiting` when `dead.left > 0`: the button is disabled and reads "Respawn (N)", N the seconds left rounded up. The picture is made again only when the layout or state changes.
5. `main.rs`: while dead (and the frame is shown), work out the state from the cursor, call `set_overlay` when it changed, and None once when no longer dead; before the script's shot and `draw`. In `input`: `Input::Mouse(MouseButton::Left)` pressed on the button arms it; let go on it while armed sends `Command::Respawn` and logs `respawn asked`; let go elsewhere disarms. Not in `Waiting`. The mouse button is the plain left one, whatever the keybinds. In `--spectate`, no screen and no button.
## DR3c: the capture mod and the cases (one commit)

6. The capture mod's setup (`tools/capture/unleashed-capture/control.lua`), documented where the other setup fields are: `"character_health": N` keeps the character's health at most N while it stands within 0.5 tiles of where it stood when the setup ran (checked in the existing `on_tick` handler), and stops when it moved, died or another setup runs. No character: `character_health` is missing. Every setup first gives the character its full health back. `play_setup` without a character (an earlier case failed while dead) sets `player.ticks_to_respawn = 1` and answers with an error saying so.
7. `tools/capture/auto.py`, `expect`: `"respawned": true`: the player's character is another one after the script than before (`state` gains `character`, its unit number, 0 for none), and has one. Self-test both ways. A respawned character doesn't stand at `at`; whatever a run needs for the next case (capture.py `move_player`) already moves it, check.
8. Cases, at `-200,-280` with `"clear": 12, "fight": true`, "needs play test", in the file's own layout:
   - `play-own-health-bar`, "Your own health bar shows when you're hurt": `character_health` 125. Play: a three-square bar under your character, one square yellow; walk away: it fills up in about 15 seconds and goes away when you're healed. `controls`: the move keys. No `auto`.
   - `play-die-respawn`, "You die, and respawn from our window": `character_health` 20, `items` grenade 10, `quickbar` grenade. `auto`: `{"tap":"quick-bar-button-1"}, {"wait_ms":300}, {"mouse":[1,0]}, {"wait_ms":500}, {"tap":"use-item"}, {"wait_ms":3000}, {"shot":"dead.png"}, {"mouse":[-0.5,0.5]}, {"wait_ms":500}, {"tap":"build"}, {"wait_ms":3000}, {"shot":"alive.png"}` (`[-0.5, 0.5]` from the case's tile centre is the button's centre at zoom 1; the waits let the cursor move before a tap). `expect`: `exact` false, `respawned` true, `log` "died", "respawn asked", "respawned". Play: throw a grenade right next to you. Our window darkens and says you've been defeated; Factorio's own window doesn't show its defeat screen. Your body lies there. Click Respawn: you're back at the start with a pistol.
9. `README.md`: a line where it lists what the client can do, if it does.

## Checks for DR2, DR3a, DR3b and DR3c

`cargo fmt --check`, `cargo clippy --all-targets` without warnings, `cargo test`, `auto.py --self-test`. No Factorio run: the planner does those.
