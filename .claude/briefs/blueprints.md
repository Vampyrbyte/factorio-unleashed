# Blueprints and planners as items (phase 4, step 4b)

Two PRs. **4b-1, this brief:** taking and using them. **4b-2, later:** their windows ("Set up new blueprint", "Blueprint item", the two planners' windows with filters and mappings).

Parts of 4b-1, one commit each, on `auto/blueprints` in both repos (from `auto/area-tools`): BP0 in the bridge; in the client BP1 (data, wire, rules), then BP2 (wiring, picture), then BP3 (cases, by the planner). BP0 and BP1 may run side by side.

Not here: every window; books, the library, exchange strings (4c); the shortcut bar (4d); right click on a slot with one of these items (it opens a window in the game, so it stays as it is now); item counts by the cursor during a drag; snapping to a grid; boxes that follow a planner's own filters and mappings (BP2 says what is drawn instead).

## Measured

In the game without mods, hidden, at zoom 2.

**New ones from a key.** Alt+B (`give-blueprint`), Alt+U (`give-upgrade-planner`), Alt+D (`give-deconstruction-planner`) put a new, empty one in the hand. It is temporary (`cursor_stack_temporary`): Q destroys it and nothing reaches the inventory.

| in the hand | drag with | does |
|---|---|---|
| empty blueprint | left | opens "Set up new blueprint". E confirms: the blueprint is in the hand, no longer temporary, and Q puts it in the inventory's first empty slot. Escape throws it away |
| empty blueprint | Shift+left | no window: the blueprint is in the hand at once and still temporary, Q destroys it |
| empty blueprint, nothing in the area | left | nothing; the empty blueprint stays in the hand |
| copy tool | Shift+left | opens the same window; after E the blueprint is in the hand, temporary |
| upgrade planner | left | marks for upgrade, border green (`select`) |
| upgrade planner | Shift+left | takes upgrade marks off (`alt_select`) |
| upgrade planner | right | marks for downgrade, border yellow (`reverse_select`) |
| deconstruction planner | right | nothing |

- The planners stay in the hand after a drag. One undo takes a whole upgrade drag back.
- **An empty upgrade planner** upgrades each entity to its prototype's `next_upgrade`; what has none (an iron chest) is left alone and gets no box. The other way round it downgrades: fast belts became belts, a fast inserter an inserter. Its boxes are `not_allowed`, orange-red, on what it takes only.
- `LuaSurface.upgrade_area` with an empty planner does the same upgrade from a script, and `cancel_upgrade_area` takes it off. An empty planner has no mapper to read: `get_mapper` raises "Index out of bounds". So the bridge's `reversed()` gives an empty planner for an empty one, and `down` with it would **upgrade**: a bug for BP0.

**From the inventory.** A left click takes a blueprint or planner into the hand like any stack. Then:
- A blueprint with something in it hangs at the cursor as a copy does (green, inserter arrows). A left click in the world places its ghosts, and it stays in the hand. Q puts it back in its slot, with its contents.
- An upgrade planner drags areas as a new one does, and Q puts it back in its slot.
- Shift+click and middle click on them in the inventory do nothing without another inventory open.
- In a slot a blueprint shows its own icons over the blue square. The bridge sends them already (`slots`' `ic`).

## BP0: the bridge

`mod/scripts/planners.lua`, `mod/scripts/ui_actions.lua`, `mod/scripts/session.lua`, `tools/protocol.py`, `docs/PROTOCOL.md`, tests beside the existing ones for `blueprint`, `upgrade` and `copy`.

1. **`bp_look` {`i`}**: answers `clip` for the blueprint at `i` (main slot, or -1 the library stack; resolved with `stack_at`), made by `send_clip`, with one more field `i` in **every** part. An `i` that holds no blueprint, or an empty one, answers `{t="clip", l={}, i=i}`. A `clip` without `i` is the clipboard's, as now. Give `send_clip` a second argument `i` for it and export it (`M.send_clip = send_clip` in ui_actions.lua); `bp_look` and `bp_put` live in planners.lua (which requires ui_actions, not the other way round), with their handlers in session.lua.
2. **`copy` with `bp: 1` and `to: -1` and `new: 1`**: the blueprint goes into the library stack whatever is there, `to: -1` without `new` stays as it is ("Select new contents"). It answers with `send_clip(stack, -1)` and sends no `bp_ok`. Nothing in the area: `{t="clip", l={}, i=-1}`, the message "Nothing to copy there", and the library stack is not touched. An area that is too big answers with `i=-1` as well. `copy` gets the stack with `M.blueprint_stack(c, -1, true)`. The clipboard is **not** changed by a `copy` with `new: 1` (measured: Ctrl+V's copy is another thing). `keep: 1` with it sets `storage.f3d.lib_keep = true`, without it `nil`.
3. **`bp_put` {}**: the hand lets go of the library stack. With `lib_keep` and a stack there it moves to the main inventory's first empty slot (`set_stack`, then clear, then `puppet.send_inventory_now()`); a full inventory leaves it where it is, keeps `lib_keep`, and says "Inventory full". Without `lib_keep` the stack is cleared. `lib_keep` is set to nil whenever the stack was moved or cleared, and in `import_into` when `i == -1` (a library record isn't a kept one); it is added to session.lua's `KEPT_ACROSS_VERSIONS` beside `lib_cursor`. Point 2 does the same as `bp_put` before it overwrites the stack (exported as `ui_actions.blueprint_put`, as `blueprint_stack` is); when the inventory is full it refuses the copy (the message, and the empty answer of point 2).
4. **`upgrade` with `i: 0`** (as `decon` has): an empty upgrade planner, made in `history.scratch()` and cleared after use. `cancel` and `down` work with it.
5. **Downgrade with an empty planner** (`i: 0`, or a stack without any complete mapping): `reversed` can't turn it round. Instead build the mappings from the prototypes: for each entity prototype `p` with `p.next_upgrade`, `next.name -> p.name`. Where several share one `next_upgrade`, the first by `order` then `name` wins. Only those whose `next` stands in the area are put in, as an entity (`count_entities_filtered{area, force, name}`) or as a ghost (`ghost_name`). Sorted by `next.name`; each `set_mapper(n, "from"/"to", {type = "entity", name = ...})` under `pcall`, stopping at the first failure with one log line (the docs give no limit, only "reasonable bounds"). Cache the whole table per load in a local.
6. Undo is `history.marks` as now for all of these.

Tests: `bp_look` on a blueprint, on an empty one, on a slot with plates, and on a blueprint of more than one part (every part has `i`); `copy` with `new` leaves the clipboard alone; `keep` then `bp_put` gives a slot with a set-up blueprint; no `keep` then `bp_put` leaves the inventory as it was; a second `copy` with `new` after a kept one keeps both; full inventory; a record put into the library stack after a kept one was moved is not moved by `bp_put`; `upgrade` with `i: 0` plain, `cancel` and `down`, and `down` over an area with only ghosts.

### BP0, second commit: after its review

1. **A downgrade must never upgrade:** `down` over an area with nothing to downgrade leaves the made planner empty, and an empty one upgrades. In the `down` branch `upgrade_area` runs only when `has_complete_mapping(spec.item)`; the scratch stack is cleared either way. Test: `down` over plain belts only marks nothing, with `i: 0` and with a slot planner without a whole mapping.
2. **A kept blueprint isn't overwritten:** `import_into` with `i == -1` and `lib_keep` set does `put_away(c)` first and refuses the import when that fails ("Inventory full"). Test with a full inventory.
3. `bp_del` with `i: -1` sets `lib_keep` to nil.

## BP1: data, wire and rules in the client

`client/crates/assets/src/building.rs`, `client/crates/assets/src/cursor.rs`, `client/crates/protocol/src/{lib,messages}.rs`, `client/crates/app/src/{area,keybinds}.rs`, and the least that keeps `game.rs` and `main.rs` compiling (point 6). Two commits: BP1a points 1 to 4, BP1b points 5 and 6.

1. **`BuildDb`** gets `planners: HashMap<String, PlannerKind>`, from the item's prototype **type**: `blueprint` → `Blueprint`, `deconstruction-item` → `Deconstruction`, `upgrade-item` → `Upgrade`; and `upgrades: HashMap<String, String>`, each entity's `next_upgrade` (left out when it isn't in the dump).
2. **`AreaBorders`** gets `blueprint`, `blueprint_shift` (`select` and `alt_select` of `blueprint`/`blueprint`), `upgrade`, `upgrade_cancel`, `downgrade` (`select`, `alt_select`, `reverse_select` of `upgrade-item`/`upgrade-planner`), white when missing, as the others.
3. **Wire:** `Clip` gets `slot: Option<i32>` (the `i`). New commands `BlueprintLook { slot: i32 }` (`bp_look`), `BlueprintPut` (`bp_put`), `BlueprintNew { area, keep: bool }` (`copy` with `cut: 0`, `bp: 1`, `to: -1`, `new: 1`, and `keep: 1` when kept), `BlueprintPlace { slot: i32, at, dir, mirror, mode }` (`blueprint` with `i`, `x`, `y`, `d`, `bm`, and `m: 1` when flipped), `Upgrade { slot: i32, area, cancel: bool, down: bool }`. `Decon` gets `slot: i32` (0: everything, as now).
4. **Controls** `Blueprint` ("give-blueprint", default "ALT + B") and `Upgrade` ("give-upgrade-planner", default "ALT + U"), in `is_shortcut` and in `PASS` (area.rs) with the rest; `Control::ALL` and `DEFAULTS` grow by two.
5. **`area.rs`:**
   - `Tool` gets `Blueprint` and `Upgrade`. `Held` gets `Blueprint` (a blueprint with contents, to place). `AreaHand` gets `slot: i32` (0: a new planner or tool; -1: the library stack; above 0: the main slot the hand's item is in), `keep: bool`, and `print: Option<Clip>` beside `clip`, with the same `gathering`, for the answers that carry a `slot`.
   - `AreaDrag.cancel: bool` becomes `kind: DragKind { Plain, Shift, Reverse }`. `press` takes the same `BuildMode`; a new `press_reverse(at)` is the right button and begins a drag for `Tool::Upgrade` only. A tool takes `Shift` when it is `Deconstruct`, `Upgrade`, `Blueprint`. With `Tool::Blueprint` and `slot > 0` (an empty blueprint from the inventory, or one whose answer isn't here yet) `press` begins no drag.
   - `DragView.kind: DragKind` replaces `cancel`, and `border_colour(borders, tool, kind)`: Upgrade gives `upgrade`, `upgrade_cancel` (Shift), `downgrade` (Reverse); Blueprint `blueprint`, `blueprint_shift`; the others as now.
   - `release`: `Blueprint` sets `self.slot = -1` and `self.keep = (kind == Plain)`, then gives `BlueprintNew { keep }`. When the answer is empty, `slot` goes back to 0 and the tool stays in the hand; `Upgrade` gives `Upgrade { slot, cancel: Shift, down: Reverse }`; `Deconstruct` passes its `slot`.
   - `answer`: a clip with a `slot` other than the hand's current one is dropped; an empty one changes nothing but the `slot` (see `release`); otherwise it is `print`, `dir` and `mirror` reset, and with `Tool::Blueprint` in the hand and no drag going on `held` becomes `Held::Blueprint`. A clip without a `slot` does what it does today and never touches `print`.
   - The held copy's functions (`footprint`, `rotate`, `flip`, `moved`, `press`) work on a new `pub fn held_clip(&self) -> Option<&Clip>`: `clip` for `Held::Clip`, `print` for `Held::Blueprint`; `holds_clip()` is true for both. Placing gives `BlueprintPlace` with `slot`.
   - `put_away(&mut self) -> Option<Command>`: `BlueprintPut` when `slot` was -1, else None. It resets `slot`, `keep` and `print`. `take(tool) -> Option<Command>` calls it first and returns its command. `take_clip(&mut self) -> (bool, Option<Command>)` puts away only when there is a clip to take.
   - `take_slot(&mut self, tool: Tool, slot: i32) -> Vec<Command>`: `put_away`'s command if any, then `held` and `slot` set, then `BlueprintLook { slot }` for `Tool::Blueprint`.
   - `takes`: `Blueprint` takes everything `player_made`, cars and rolling stock included (its `select.mode` has no `avoid-vehicle`), and its floors are as `Copy`'s. `Upgrade` gives nothing from `takes` and `floor_boxes`, ghosts included (asked before the "ghosts always" rule): its boxes need the names, see BP2.
6. **To compile:** game.rs `drag_boxes` (`match drag.tool`): Blueprint the `Copy` box, Upgrade `NotAllowed`; the test's `Clip { .. }` in game.rs gets `slot: None`; main.rs: the paste key's `take_clip`, `view.cancel` → `view.kind`. Commands returned at the other callers are sent in BP2.

Tests for each rule above, and the wire forms.

### BP1c: after its review

`area.rs`, one commit before BP2.

1. **Turns of their own:** the copy (`clip`) and the blueprint (`print`) each keep their own `dir` and `mirror` (one small struct `Turn { dir, mirror }`, two fields). `rotate`, `flip`, `footprint`, the paste and the drawing use the held one's, through one accessor. An answer resets only its own. `put_away` leaves the copy's as it was. Tests: the copy turned, a blueprint taken, answered, turned and put away, and the copy comes back with its own turn; a late clipboard answer leaves a held blueprint's turn.
2. **No second drag while an answer is out:** `press` begins no drag for `Tool::Blueprint` unless `slot == 0`. Q and taking a tool still reset it. Test: a second press after a release begins nothing until the answer is there; after an empty answer it does again.
3. `gather` drops a part whose `slot` isn't the gathered copy's, and what was gathered with it.
4. `command_line` gets lines for `BlueprintNew`, `BlueprintPlace`, `BlueprintLook`, `BlueprintPut` and `Upgrade`, in the style of the others.

Left as it is: a drag, Alt+B again and another drag, all within one round trip, takes the first answer for the second's.

## BP2: wiring and picture

`client/crates/app/src/{main,game}.rs`.

1. The two keys take their tools as the other three do. Commands `put_away` and the takes give are sent, at **every** place that calls them.
2. **From a slot:** each frame, after the hand's changes, `want = Some((tool, s))` when the character isn't dead, the client isn't spectating or in the map view, `hand.item`'s name is in `BuildDb::planners` and `hand_hs()` is `Some(s)`; the kind gives the tool. The area hand's own `(tool, slot)` counts as held for `Held::Blueprint` too (its tool is `Blueprint`).
   - `want` is Some and differs from what is held: `take_slot`, and its commands are sent. Never otherwise: it drops a drag and asks again.
   - `want` is None and `slot > 0`: `put_away`. A new tool (`slot` 0 or -1, the hand empty) is not touched by this.
   - Both places that put the area hand away because `hand.item` is some (the end of `hand_keys`, and the frame's rule) leave out a planner item with `hand_hs()` Some. The frame's rule keeps its dead, spectate and map conditions.
   - A planner item without a main slot (a chest's stack) is held as a plain item and does nothing in the world.
3. An **empty blueprint from a slot** (the answer to the look has nothing in it): a drag does nothing. In the game it fills that very item through the window, which comes with 4b-2. One log line.
4. Q (clear or pipette) only puts the area hand away while `slot <= 0`. With `slot > 0` it goes on to `clear_or_pipette` as for any item, and point 2 puts the area hand away.
5. **The right button** (`Input::Mouse(MouseButton::Right)`) over the world with `Held::Tool(Upgrade)`: in `area_press`, before the build mode is asked, it calls `press_reverse` and returns true, so nothing is mined. `area_release` also takes this button's release when the drag's kind is `Reverse`; a build key's release doesn't end such a drag, and the right button's doesn't end another.
6. **Picture:** `Held::Blueprint` is drawn by the held copy's code from `held_clip()` (game.rs, where `self.area.clip` is read now, and main.rs's `copying`, which matches both). The border colours by tool and `DragKind`. The tool's item hangs by the cursor (`area::item_name`), and for a planner item from a slot the hand's item itself, over the world too, but not for a `Held::Blueprint`.
7. **The upgrade tool's boxes** (`BoxKind::NotAllowed`): a new `fn upgrade_shapes(world, building, rect, view, kind) -> Vec<[f64; 4]>` in game.rs, walking the chunks as `drag_things` does: `player_made` entities by the name of `e.ghost.unwrap_or(e.proto)`. Plain: the name is a key of `building.upgrades`. Reverse: it is a value of it. Shift: the entity has its upgrade mark. At most `MAX_BOXES`, no floors.
8. **A planner from a slot** (upgrade or deconstruction) may have its own filters or mappings, which the client doesn't know yet: `drag_boxes` gives no boxes for `slot > 0` with those two tools, rather than guess. The border is drawn.

### BP2, fix to go with its review

A new surface keeps what the hand holds, as the game does: only the drag and a held paste end there, as before BP2 (no `put_away`). A new session still starts with an empty hand.

The same commit fixes the review's findings:

1. **One drag at a time:** while `area.drag` is set, neither `press` nor `press_reverse` starts another; the drag in progress goes on unchanged. The press still counts as taken (`press_reverse` returns true), so nothing is mined, built or opened. What the game does with the second button isn't measured; ignoring it is the choice that marks nothing by mistake.
2. **Which release ends which drag** is decided by a function in `area.rs` that `App` calls: the left button's ends every drag but `Reverse`, the right button's only `Reverse`. Tests: left drag, right press and release, left release sends the left drag's command over its whole area; the same the other way round.
3. An empty answer for a slot (`clip.slot > 0`) logs one `log::info!` line.
4. `planner_slot` returns None when the hand's stack has a role other than `Main` (a planner from a trash slot is held as a plain item). Test: one blueprint in trash, one in the main inventory, the trash one in the hand.
5. The doc comment of `upgrade_shapes`: a plain drag takes those that have a `next_upgrade`.
6. The rule that a planner from a slot (`slot > 0`) gets no boxes has a test, if it can be reached without a window; else move that decision into a small pure function and test it.

## BP3: cases (the planner)

In `tools/capture/cases.json`, "needs play test": new blueprint placed; Shift one gone after Q; kept one in the inventory after Q; a blueprint from a slot placed, turned and flipped; upgrade, its cancel and downgrade; a deconstruction planner from a slot; an undo of an upgrade. Then pictures beside the game's: the drag borders in each colour, the boxes of the upgrade tool, the held blueprint.

### BP3b: what the pictures showed

Measured beside the game: borders, boxes, held blueprint and marks agree, but for two things.

1. **The border is two screen pixels wide** at interface scale 1, at zoom 1 and at zoom 2 (the one pixel in the brief for step 4a was wrong). `WIDTH` in `area_border.rs` is 2.0; its tests follow.
2. **Blueprints and planners show no count**, in a slot or at the cursor. Everything else that stacks to one does show its 1 (rocket silo, nuclear fuel, submachine gun, heavy armour), so the rule is the prototype type, not `stack_size`. `GuiDb` gets `uncounted: HashSet<String>`: the names of all prototypes of the types `blueprint`, `blueprint-book`, `deconstruction-item` and `upgrade-item` (the book isn't measured; it is of the same kind). `Ui::item_in_slot` gets the item's name (`name: &str`, before `layers`) and draws no count for one in `uncounted`; `HandItem::update` does the same. A slot with `count` 0 is still faint. Fluids and recipes that callers pass keep their own name: they are never in the set. Tests: the set from a small dump with one of each type and an armour of stack size 1.

### BP0, third commit: a downgrade keeps the quality

Measured with Space Age: the game's right drag with an empty planner marks a normal, an uncommon and a rare fast belt for a belt of the same quality each. Ours marks all three for a **normal** belt: a mapping whose names have no quality takes every quality and gives normal. With one mapping per quality, `from = {type = "entity", name, quality = Q, comparator = "="}` and `to = {type = "entity", name, quality = Q}`, the game keeps each. A `from` with a quality and no `comparator` is an error.

In `planners.lua`, `fill_from_prototypes`: for each pair, one mapping for each quality that stands in the area under that name (entities and ghosts; `find_entities_filtered` in place of the two counts), in the order of the qualities' `level` and then name. Stopping at the first mapping refused stays. The planner's own mappings turned round (`reversed`) stay as they are. Test: a normal and an uncommon fast belt, `down` with `i: 0`, and each one's target has its own quality; and the same for a ghost of an uncommon one. The tests' existing downgrade checks still pass.

For step 4b-2, with the upgrade planner's window (that is where a player sets mappings), from the review:

- `reversed()` passes a planner's `to` on as `from` unchanged. With a quality in it there is no `comparator`, which the game refuses, so a right drag with such a planner marks nothing. Measure what the game's own right drag does with it first; then `comparator = "="` for a `to` with a quality, and a test.
- The order of the qualities in `fill_from_prototypes` has no test that would catch a wrong one: add a rare belt, placed first.

For step 4c, from the last review: `import_into` in the bridge calls `put_away` for `i == -1` even without `lib_keep`, so a refused string loses a temporary blueprint; check `lib_keep` first.

## Acceptance

`cargo fmt --check`, `cargo clippy --all-targets` without warnings, `cargo test --workspace`; the bridge's `tools/run-tests.sh` (18 known failures in `tools/mock_server/test_mock_server.py`). The `play-area-*` cases still pass.
