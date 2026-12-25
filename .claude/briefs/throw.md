# Throwing capsules and eating fish

Branch `auto/throw`, worktree `th` (from `auto/shoot-effects`), `CARGO_TARGET_DIR=client/target-th`. No bridge change: the bridge has `throw` (docs/PROTOCOL.md, "`throw`": `item`, `x`, `y` in 1/256 tiles, `hs` the main inventory slot).

## Measured in the game (2.1, 2026-12-24/25, real mouse input)

- `use-item` is the right mouse button by default, the same button as `mine`.
- With both on the right button and a capsule in the hand (grenade, raw fish, cliff explosives without a cliff near), holding it on a chest in reach uses the capsule and never mines; with iron plates in the hand it mines the chest. With `mine` on another key (G), that key mines the chest as ever with a capsule in the hand. What is under the cursor stays selected in all of these.
- Thrown capsules: one at the press, then one every `cooldown` ticks while held. The cursor out of `range`: nothing; still held and back in range: thrown at once. The character doesn't turn.
- Raw fish (`use-on-self`): one per press, also when held, also at full health.
- The last of a stack: the hand is refilled from the inventory, as with everything else.
- The range circle, whenever a thrown capsule is in the hand, wherever the cursor is: one even, hard-edged disc round the character's position, radius = `range` (15 tiles for a grenade, 10 for cliff explosives, 20 for a defender capsule). Its colour is `utility-constants.default.capsule_range_visualization_color` (0.05, 0.1, 0.05, 0.15), premultiplied, blended in display values (27,26,27 becomes 35,47,35). It lies on the ground: shadows, buildings and the character are drawn over it. No circle with a fish.

## TH1: use the capsule (one commit)

1. `client/crates/assets/src/lib.rs`: `pub capsules: HashMap<String, CapsuleLook>` on `GraphicsDb`, from every prototype (any type, as items are) with a `capsule_action`:
   ```rust
   /// What an item used from the hand does (`capsule_action`).
   #[derive(Debug, Clone, Copy, PartialEq)]
   pub struct CapsuleLook {
       /// Used on the character itself (`use-on-self`: a fish), not thrown.
       pub on_self: bool,
       /// How far it can be thrown, in tiles (`attack_parameters.range`; 0 for `on_self`).
       pub range: f64,
       /// Ticks between two uses (`attack_parameters.cooldown`).
       pub cooldown: f64,
   }
   ```
   Kept: action types `use-on-self` (`on_self`), `throw` and `destroy-cliffs`. `use-on-self` keeps its `attack_parameters` in the same place. An action of another type (remotes), or without `attack_parameters`, is not kept. A missing `cooldown` is 0 and a missing `range` is 0.
   Also `pub capsule_range_colour: [f32; 4]`, from the utility constant above, `[0.05, 0.1, 0.05, 0.15]` when missing (the documented default). It is kept as written (premultiplied).
2. `keybinds.rs`: `Control::UseItem`, name `use-item`, default mouse button 2 without modifiers, in every list the other controls are in.
3. `protocol/src/lib.rs`: `Command::Throw { item: String, x: f64, y: f64, slot: Option<u32> }` (tiles, sent as 1/256 tile with `fixed`), as `{"t": "throw", "item", "x", "y", "hs"}`, `hs` left out when None. Sent as `Command::Drop` is (same reliability and the same places in the matches).
4. `game.rs`: `pub fn held_capsule(&self) -> Option<CapsuleLook>`: the hand's item's entry, None without graphics or with an empty hand.
5. `control.rs`:
   ```rust
   /// The use-item key held down with a capsule in the hand.
   #[derive(Default)]
   pub struct UseHold {
       /// The input that started it, while it is held.
       held: Option<Input>,
       /// This press has used one already.
       used: bool,
       /// When the last one was used, over all presses.
       last: Option<Instant>,
   }
   ```
   with `press(&mut self, input: Input)` (sets `held`, clears `used`; ignored while another input holds it, and for `Input::WheelUp`/`WheelDown`, which are never released), `release(&mut self, input: Input)` (only the input that started it; when `due` hasn't been called since the press, the hold is only marked as let go, the next `due` decides once as if held and then forgets it, so a click shorter than a frame still throws), `stop(&mut self)` (forgets `held`, keeps `last`), and
   `due(&mut self, now: Instant, capsule: CapsuleLook, distance: f64) -> bool`: false when not held; false for `on_self` when `used`; false for the others when `distance > range`; false when less than `cooldown` ticks (at 60 a second) have passed since `last`; else sets `used` and `last = now` and returns true. While held and out of range `last` isn't touched, so it throws at once when back in range. To keep the pace when frames are late, `last` becomes `last + cooldown` instead of `now` when this press has used one already and less than a further whole cooldown has passed (as `drop_due` does).
   `Controls` gets `pub use_hold: UseHold`.
6. `main.rs`, input: with `game.held_capsule()` Some, not spectating and not in the map view, a press matching `Control::UseItem` with its modifiers (`kb.pressed`) calls `use_hold.press` and doesn't start mining (`c.mine` stays false), though the input is the mine control too. Every other press works as it does now, the mine control on another input included. A release of the input always calls `release`. `Controls::release_all` (the window lost the focus) and the `ToggleMap` block that clears the other held controls call `use_hold.stop()`.
7. `main.rs`, frame: `fn throw_with_hand(game: &mut Game, c: &mut Controls, me: Option<[f64; 2]>, at: Option<[f64; 2]>, now: Instant)`, called right after `repair_with_hand` with `pose.map(|p| p.pos)` and the spot under the cursor (None outside the window, as the held drop has it). Without a capsule in the hand or without `me` it calls `use_hold.stop()` and returns; without `at` it returns. When `due` with the distance from `me` to `at` (tiles), it sends `Command::Throw` with the item, `at` (for `on_self`: `me`) and `held_slot`, and calls `game.forget_hand_left()` as `drop_command` does. The branch for `!(game.playing && game.connected())`, which clears the held controls, calls `use_hold.stop()`. `game.hovered` stays as it is.
   Log one line per use, `log::info!("used {item}")`, for the automatic cases.
8. Tests: the capsule reader (throw, cliffs, on self, remote left out, without `attack_parameters`, default colour); the keybind default; the command's JSON with and without a slot; `UseHold`: throws at the press, at 30 ticks and at 60 while held; nothing out of range and at once when back in range; a second press within the cooldown waits for it; a fish once per press; a press and release before the first `due` throws one, and only one; a wheel turn is ignored; release by another input doesn't stop it; late frames keep the pace.

## TH2: the range circle (one commit)

1. `assets/src/graphics.rs`: `RenderLayer::RadiusVisualization` between `Decals` and `Resource`, parsed from `"radius-visualization"` and `"lower-radius-visualization"`.
2. `render`: `pub const SPRITE_DISC: u32 = 256` (`FLAG_DISC` in sprite.wgsl): in `fs_sprite`, a sprite with it takes no texel: inside the circle that touches its quad's sides (`uv` 0 to 1 over the quad, distance from the centre at most 0.5) the colour is the tint, straight alpha, as `vec4(tint.rgb * tint.a, tint.a)`; outside it is transparent. The derivatives in `fs_sprite` stay before the branch. Nothing else changes for sprites without the flag.
3. `app/src/graphics.rs`: `pub fn place_disc(&mut self, centre: [f64; 2], radius: f64, colour: [f32; 4], out: &mut Vec<(SortKey, SpriteInstance)>)`: one such sprite at `centre`, size `2 * radius`, `uv` 0 to 1, `layer` 0, sort key `(0, RenderLayer::RadiusVisualization, 0, 0, 0)`; `colour` is premultiplied and is turned into the straight tint with `smoke_tint(colour, 1.0)`.
4. `game.rs`: a pure helper `fn range_circle(playing: bool, capsule: Option<CapsuleLook>, me: Option<[f64; 2]>) -> Option<([f64; 2], f64)>`: the centre and radius when playing, with a character, and a capsule in the hand that isn't `on_self` and has `range > 0`. `scene` calls it with the character's drawn position and then `place_disc` with `capsule_range_colour`. The map view isn't checked.
5. Tests: the disc's instance (size, centre, tint times alpha gives the colour as written, its sort key above decals and below resources and belts); `range_circle` is None for a fish, an empty hand, a spectator and no character.

## TH3: cases (one commit)

`tools/capture/unleashed-capture/control.lua`, `fight_enemies`: beside the bullet modifiers it resets, also `game.forces.player.set_ammo_damage_modifier("grenade", 0)` (earlier cases research everything, which more than doubles a grenade's damage).

`tools/capture/cases.json`, after `play-shoot-look`, one line each, status "needs play test", `at` `-200,-280`, `clear` 12, `fight` true, layout as the lines beside them. Items go in with `items` and are taken with `quickbar` and `quick-bar-button-1` as in `play-drop-ground`. `expect.exact` false. The input script must be able to press `use-item` (check that `Control::from_name` covers it).
- `play-throw`, "A click throws one grenade": 10 grenades, an enemy gun turret at 5.5,-0.5. Auto: `{"mouse": [5.5, -0.5]}`, take the grenades, tap `use-item`, wait 1500. Expect inventory grenade -1 and the turret's health 0.9125 within 0.01 (400 health, 35 explosion damage; if the game disagrees the planner corrects it from the first run).
- `play-throw-held`, "Holding throws one grenade every half second": the same, `use-item` held for 1250 ms. Expect grenade -3 and the turret's health 0.7375 within 0.01.
- `play-throw-mines-nothing`, "With a fish in your hand the right button doesn't mine": a wooden chest at 2.5,0.5 of the player's, 10 raw fish in the hand; `{"mouse": [2.5, 0.5]}`, hold `use-item` for 1500 ms. (The capture game has `mine` on G, so only the play test covers the shared button; a unit test covers it in the input code: with a capsule in the hand a right button press on default keys starts `use_hold` and not `mine`, with other items it mines. Put that decision in a pure function in `control.rs` so it can be tested.) Expect the chest still there and raw-fish -1.
- `play-eat-fish`, "One fish per press": 10 raw fish, tap `use-item` twice, 700 ms apart. Expect raw-fish -2.
- `play-throw-range`, "A green circle shows how far you can throw" (no auto): 10 grenades and 10 cliff explosives on quick bar slots 1 and 2. Play: take the grenades: a pale green circle shows round your character; take the cliff explosives: it gets smaller; walk: it moves with you.
Play texts for the others: 1 or 2 steps, naming the control ("your use-item button"), what to look at, and no coordinates. `controls` lists the controls used.

## Rules

CLAUDE.md applies. No code from the game's source or shaders. By prototype fields, never by item name. `cargo fmt`, `cargo clippy --workspace --all-targets` without warnings, `cargo test --workspace`, `cargo build --release`; `python3 -B tools/capture/auto.py --self-test`. No Factorio, no captures. Nothing pushed.
