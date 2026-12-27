# Shooting: the keys

Two briefs, on `auto/shoot` in the client worktree `sh` (from `auto/repair`), one after the other: SH1 (client, three commits: SH1a messages, steps 2 and 3; SH1b the shoot keys, steps 1 and 4; SH1c next weapon and walking, steps 5 and 6) and SH2 (capture tools and cases). The planner makes one small bridge change beside them: `me`'s `sh` stays 1 between slow shots (for the gun's cooldown). What the shots look like (muzzle flash, hits, shells, rockets, blood, which way the character faces while it walks and fires) is the next set of briefs.

## What the game does

Measured 2026-12-24 in the hidden game (2.1) with the default keys, by pressing them and logging `shooting_state`, `selected_gun_index`, `render_mode`, positions and ammo:

- Space sets `shooting_enemies` for as long as it is held; Ctrl + Space and Alt + Space do the same. Shift + Space sets `shooting_selected`. C goes to the next gun (slot 1 to 2). Tab and M are both the map, as we have them. (`PROTOCOL.md` says C shoots at the aim point; that is not 2.1's default.)
- `shooting_enemies` with bullets fires only at an enemy it can hurt: none at an indestructible one or under a cease-fire. (The capture tools' `calm_enemies` sets a cease-fire.)
- While a gun fires, the walking speed is `character_running_speed * (1 - movement_slow_down_factor)` of the gun's `attack_parameters`: 0.15 becomes 0.045 with the submachine gun (0.7), 0.03 with the rocket launcher (0.8), and stays 0.15 with the shotgun (none). It lasts between the shots of a slow gun (rocket launcher, 60 ticks). With the key held and nothing to fire at it stays 0.15.
- The submachine gun fires every 6 ticks, 5 damage a round with a firearm magazine.

## SH1: client

**Files:** `client/crates/protocol/src/{lib,messages}.rs`, `world/src/lib.rs`, `assets/src/lib.rs`, `app/src/{keybinds,control,game,main}.rs`.

1. `Control::ShootEnemy` ("shoot-enemy", `SPACE`), `Control::ShootSelected` ("shoot-selected", `SHIFT + SPACE`), `Control::NextWeapon` ("next-weapon", `C`), before `QuickBar`; in `ALL`, `name` and `DEFAULTS` (40 each). A test of the defaults, like undo's.
2. `pub enum ShootMode { Enemies, Aim }` (protocol). `Command::Shoot { mode: Option<ShootMode>, x: f64, y: f64 }` → `{"t":"shoot","m":0|1|-1,"x","y"}`: 0 enemies, 1 aim, -1 for None; `x`, `y` the aim point in tiles, sent as whole 1/256 tiles (always there: the bridge stops without them). `Command::Gun { slot: u32 }` → `{"t":"gun","i":slot}`. Both in the list of plain commands in `fn command` and in `fn command_json`.
3. `ServerMsg::Guns(Guns)` from `guns`: `pub struct Guns { pub selected: u32, pub slots: Vec<GunSlot>, pub vehicle: Option<u64> }`, `pub struct GunSlot { pub gun: String, pub ammo: String, pub magazines: u32, pub rounds: u32, pub magazine_size: u32 }` from `sel`, `l` rows `[gun, ammo, magazines, rounds, size]` (the last two 0 when missing) and `v`. `World.guns: Option<Guns>`, None after the welcome.
4. `Controls`:
   - `pub shoot: Option<(ShootMode, Input)>`: the mode and the input that started it, set by `pub fn shoot_input(&mut self, kb: &Keybinds, input: Input, mods: Mods, pressed: bool)`, called in `App::input` next to `build_input`, inside `!spectate` and before `if !pressed { return; }`. On a press (none taken while `self.map`; one of another control changes nothing): `kb.pressed(ShootSelected, …)` gives `Aim`; else `kb.held(ShootEnemy, input)` (any modifiers) gives `Enemies`. On the release of that input it becomes None. `release_all`, the map toggle and the branch of `redraw` where the game isn't playing or connected clear it.
   - `due` gets a fourth parameter `aim: [f64; 2]` (the cursor in world tiles; `main.rs` passes `at.into()`) and sends `Shoot { mode: Some(m), .. }` at once when the mode is new and every `REPEAT` while it is held, and `Shoot { mode: None, .. }` once after it ended (private `sent_shoot: Option<(ShootMode, Instant)>`). Every caller and test of `due` is updated.
   - Tests: a press sends at once and again after `REPEAT`, not before; the release sends one stop; Shift + Space aims, Ctrl + Space shoots at enemies; letting go of Shift first while Space is held changes nothing until Space is let go; `release_all` leads to one stop.
5. `NextWeapon` in `hand_keys`: `game.next_weapon()` sends `Command::Gun` for the next slot after the selected one, round to the first, whose `gun` isn't empty; nothing when there is no other. A pure function `next_gun(guns: &Guns, from: u32) -> Option<u32>` with tests. `from` is the slot last asked for while no `guns` has come since (`Game.gun_asked: Option<u32>`, cleared by each `ServerMsg::Guns`), else `selected`, so that two quick presses go two on.
   The selected gun's name is kept from before `world.apply` (None without `guns`); when it differs after a `ServerMsg::Guns`, the first one too, `gun: NAME (AMMO xN)` is logged, N the magazines; `gun: NAME (no ammo)` when the ammo is empty, `gun: none` for an empty slot.
6. Walking: `GraphicsDb.gun_slow_down: HashMap<String, f32>` from the dump's `gun.*.attack_parameters.movement_slow_down_factor` (missing: 0, not kept). `fn gun_factor(slow_down: &HashMap<String, f32>, guns: Option<&Guns>, shooting: bool) -> f64` in `game.rs`: `1 - factor` of the gun in slot `selected`, 1 when not shooting, without `guns` or for a gun not in the table. `Game::walker` passes `self.world.run_factor() * gun_factor(…)`; `walker_of` stays as it is. Test: 0.15 times it is 0.045, 0.03 and 0.15 for the three guns, within 1e-6.

**Out of scope:** guns of vehicles (the bridge sends them, `v`: `next_weapon` works on them as they come, nothing more), a weapon display, sounds, dying.

## SH2: capture tools and cases

**Files:** `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

1. A case's `setup` may have:
   - `"guns": [["submachine-gun", "firearm-magazine", 10], …]`: the gun and ammo slots are emptied and then filled slot by slot with `set_stack` (one gun; that many of the ammo), slot 1 selected. One that can't be set is `missing`. Without `guns` nothing changes.
   - `"fight": true`: after `calm_enemies` the cease-fires between player and enemy are off. It also calls `game.forces.player.set_ammo_damage_modifier("bullet", 0)` and `set_gun_speed_modifier("bullet", 0)`, as an earlier case may have researched everything. Every setup without it sets the cease-fires on, as now.
   A `place` entry may have `"force": "enemy"`.
2. `state` gives `"gun"`, the name of the character's selected gun (none: not there), and `"force"` for an entity that isn't the player's. `auto.py` compares `expect.gun` with it when the case gives one, and an entry's `force` when it is given. `state` searches `force = { "player", "enemy" }`. A reply without `force` counts as "player". Self-tests for these.
3. Cases (inserted after the repair ones, one line each, status "needs play test", `at` `-200,-280`, `clear` 12, no `research`, `fight` true, `expect` with `exact` false, guns: the submachine gun with 10 firearm magazines, then the shotgun with 10 shotgun shells). The targets are gun turrets of the enemy without ammo: they stand still, don't shoot, have 400 health and no resistances. They are 2 x 2, so their places are given at half tiles, in `place` and in `expect` alike.
   - `play-shoot-enemy`, "Holding the shoot key fires at the nearest enemy": a gun-turret at 5.5,-0.5 (force enemy), `controls` `["shoot-enemy"]`. Auto: mouse `[0, -5]`, wait 300, press `shoot-enemy`, wait 1000, release, wait 1500. About 10 rounds of 5: expect its health 0.87 with `health_within` 0.03 (9 to 12 rounds; without the stop it is 14 or 15). Play: "In our window, hold your shoot-enemy key for a second: the turret to your right takes damage, and it stops when you let go."
   - `play-shoot-selected`, "Shoot selected fires at what you point at": turrets at 3.5,-0.5 and at -8.5,-0.5, `controls` `["shoot-selected"]`. Auto: mouse `[-8, 0]`, wait 300, press `shoot-selected`, wait 1000, release, wait 1500. Expect the one at -8.5,-0.5 at 0.87 within 0.03 and the one at 3.5,-0.5 at health 1. Play: "In our window, point at the turret on your left, further away, and hold your shoot-selected key: that one takes damage, the nearer one doesn't."
   - `play-next-weapon`, "Next weapon switches guns": no turret. Auto: wait 300, tap `next-weapon`, wait 800. Expect `gun` "shotgun". Play: "In our window, press your next-weapon key once, then shoot: the shots are the shotgun's." A turret at 5.5,-0.5 stands there for the play test; the case doesn't expect anything of it. `controls` `["next-weapon", "shoot-enemy"]`.
   The input script (`input_script.rs`) knows a control by its `config.ini` name; Shift for `shoot-selected` comes from its binding, as for the paste.

Checks: `python3 -B tools/capture/auto.py --self-test`, `cases.json` parses, and the Lua is read once more line by line (there is no interpreter).
