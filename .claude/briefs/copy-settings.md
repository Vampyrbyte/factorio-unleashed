# Copying and pasting an entity's settings

One brief, client and capture tools, on branch `auto/copy-settings` (from `auto/drop`). The bridge has the command (`paste_settings`); no change there.

## What the game does

- `copy-entity-settings` (default Shift + right mouse button): "Copies settings from the selected entity. Note that for pasting to work, the source entity must still exist."
- `paste-entity-settings` (default Shift + left mouse button): "Pastes settings from the previously copied entity."
- The bridge does the pasting with the game's own `copy_settings`: recipes, filters, circuit settings, whatever the two entities have in common. The client only names the two entities.
- With an item in the hand, Shift + left mouse button builds a ghost. So a paste needs an empty hand.
- **Assumed:** held and dragged, a paste goes on with each entity the cursor comes to; Shift + right mouse button copies and doesn't mine.

## CS1

**Files:** `client/crates/protocol/src/lib.rs`, `client/crates/app/src/keybinds.rs`, `control.rs`, `game.rs`, `main.rs`, `tools/capture/unleashed-capture/control.lua`, `tools/capture/auto.py`, `tools/capture/cases.json`.

**Steps:**
1. `keybinds.rs`: `Control::CopySettings` ("copy-entity-settings", default `SHIFT + mouse-button-2`) and `Control::PasteSettings` ("paste-entity-settings", default `SHIFT + mouse-button-1`), in `ALL` and `DEFAULTS` (33 each).
2. `protocol/src/lib.rs`: `Command::PasteSettings { source: Target, target: Target }`, sent as `{"t":"paste_settings","f":[u,p,x,y],"u","p","x","y"}`, `f` being the source.
3. `control.rs`: the "each entity once as the cursor comes to it" rule of `FastDrag` moves into a type of its own, which `FastDrag` then uses:
   ```rust
   /// The entities a held key acts on as the cursor comes to them, each once until another one.
   #[derive(Debug, Clone, Default, PartialEq)]
   pub struct EachEntity { last: Option<Target> }
   impl EachEntity {
       /// The entity to act on now: `target` when it isn't the last one, which it then becomes. The cursor over nothing changes nothing.
       pub fn due(&mut self, target: Option<Target>) -> Option<Target>;
   }
   ```
   `Controls` gets `pub paste: Option<EachEntity>`; `release_all` clears it. `mines` is also false for a press of the copy control.
4. `game.rs`: `copied: Option<Target>`, the entity whose settings were copied.
   - `pub fn copy_settings(&mut self)`: with `fast_target()` Some, `copied` becomes it, and `settings: copied from NAME` is logged at info, NAME being the prototype name from `target_entity(&self.world, &t)`. Otherwise nothing changes.
   - `pub fn paste_command(&self, target: Target) -> Option<Command>`: None without `copied`, or when `target` is `copied`.
   - `copied` is cleared on `Welcome` and `Surface`.
   - `fast_target` now serves both; rename it `building_target`, and `holds_items` `is_building`, with comments that say so ("whether the entity under `t` is something built, or a corpse with items, as far as its type says"). No other change in them.
5. `main.rs`, `App::input`, not while spectating, outside the map view and with a game:
   - a press of the copy control calls `copy_settings`;
   - a press of the paste control **with an empty hand** sets `controls.paste` and starts no build. With an item in the hand it is not a paste, and the build press goes on as today;
   - letting go of the paste control's input (`kb.held`, whatever the modifiers) clears `controls.paste`, as does the map view key.
6. `main.rs`, `redraw`, beside `fast_with_hand`: with `controls.paste` Some and the hand still empty, `due` for `building_target()`, and `paste_command`'s result is sent. The branch that isn't playing clears `controls.paste`.
7. `control.lua`: a `place` entry takes `"recipe": NAME`, set with `e.set_recipe`; one that can't be set goes into `missing` as "recipe NAME". `state` gives an entity's `recipe` (its name) when it has one: `e.get_recipe()` in a `pcall`, as it raises for
   entities without recipes. Document both.
8. `auto.py`: `recipe` joins the keys compared only where the expected entry has them, `null` meaning none. `describe` shows it. Checked in `--self-test`.
9. `cases.json`, all `"exact": false`, "needs play test", `at` `-200,-280`, `clear` 12, `research` true. The machines are `assembling-machine-2` (3 by 3 tiles) in a row at dy -4: dx -5, 0 and 5; the first has the recipe `iron-gear-wheel`.
   - `play-settings-paste`: Auto: mouse on the first, wait 500, tap `copy-entity-settings`, wait 300, mouse on the second, wait 300, press `paste-entity-settings`, wait 500, mouse on the third, wait 500, release, wait 500. Expect all three standing with
     recipe `iron-gear-wheel`. Controls: both. Title: "Your copy settings key takes a machine's recipe, and your paste settings key gives it to the machines you drag over". Steps: "In our window, with nothing in your hand, press your copy entity settings key
     over the left of the three machines north of you. Then hold your paste entity settings key over the middle one, keep holding it, move to the right one, and let go." and "In Factorio's own window, hold the mouse over each machine: all three make iron gear
     wheels."
   - `play-settings-hand`: the first and second machine only, and 10 wooden chests on quickbar 1. Auto: mouse on the first, wait 500, tap `copy-entity-settings`, wait 300, tap quickbar 1, mouse on the second, wait 300, tap `paste-entity-settings`, wait 500. Expect
     the first with recipe `iron-gear-wheel`, the second with recipe `null`, and `"log": ["settings: copied from assembling-machine-2"]`, so that the case fails when nothing was copied. Controls: quickbar 1 and both. Title: "With an item in the hand, your paste settings key pastes nothing". Steps: "In our window, press your copy entity settings key over the left of the two machines north of you, press your
     quickbar-1 key, and press your paste entity settings key over the right machine." and "In Factorio's own window, hold the mouse over the right machine: it still has no recipe."

**Tests:** the command's JSON; the two defaults; `EachEntity::due` (the existing `FastDrag` tests keep passing); `mines` for Shift + right (now false; change the existing assertion), plain right (true) and, with `Keybinds::parse("[controls]\nmine=G\n")`, G with Shift (still true);
`is_building` as `holds_items` was tested.

**Out of scope:** undo of a paste, the yellow flash the game shows on the copied entity, sounds, and pasting onto ghosts.

**Acceptance:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --check` clean; `auto.py --self-test` and a JSON parse pass. I then run all automatic cases.
