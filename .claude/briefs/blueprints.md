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

1. **`bp_look` {`i`}**: answers `clip` for the blueprint at `i` (main slot, or -1 the library stack; resolved with `stack_at`), made by `send_clip`, with one more field `i` in **every** part. An `i` that holds no blueprint, or an empty one, answers `{t="clip", l={}, i=i}`. A `clip` without `i` is the clipboard's, as now. Give `send_clip` a second argument for it.
2. **`copy` with `bp: 1` and `to: -1` and `new: 1`**: the blueprint goes into the library stack whatever is there, `to: -1` without `new` stays as it is ("Select new contents"). It answers with `send_clip(stack, -1)` and sends no `bp_ok`. Nothing in the area: `{t="clip", l={}, i=-1}`, the message "Nothing to copy there", and the library stack is not touched. The clipboard is **not** changed by a `copy` with `new: 1` (measured: Ctrl+V's copy is another thing). `keep: 1` with it sets `storage.f3d.lib_keep = true`, without it `nil`.
3. **`bp_put` {}**: the hand lets go of the library stack. With `lib_keep` and a stack there it moves to the main inventory's first empty slot (`set_stack`, then clear, then `puppet.send_inventory_now()`); a full inventory leaves it where it is, keeps `lib_keep`, and says "Inventory full". Without `lib_keep` the stack is cleared. Point 2 does the same as `bp_put` before it overwrites the stack; when the inventory is full it refuses the copy (the message, and the empty answer of point 2).
4. **`upgrade` with `i: 0`** (as `decon` has): an empty upgrade planner, made in `history.scratch()` and cleared after use. `cancel` and `down` work with it.
5. **Downgrade with an empty planner** (`i: 0`, or a stack without any complete mapping): `reversed` can't turn it round. Instead build the mappings from the prototypes: for each entity prototype `p` with `p.next_upgrade`, `next.name -> p.name`. Where several share one `next_upgrade`, the first by `order` then `name` wins. Only those whose `next` stands in the area are put in (a planner has a limited number of mappers), found with `surface.count_entities_filtered{area, force, name}`. Cache the whole table per load in a local.
6. Undo is `history.marks` as now for all of these.

Tests: `bp_look` on a blueprint, on an empty one, on a slot with plates, and on a blueprint of more than one part (every part has `i`); `copy` with `new` leaves the clipboard alone; `keep` then `bp_put` gives a slot with a set-up blueprint; no `keep` then `bp_put` leaves the inventory as it was; a second `copy` with `new` after a kept one keeps both; full inventory; `upgrade` with `i: 0` plain, `cancel` and `down`.

## BP1: data, wire and rules in the client

`client/crates/assets/src/building.rs`, `client/crates/assets/src/cursor.rs`, `client/crates/protocol/src/{lib,messages}.rs`, `client/crates/app/src/{area,keybinds}.rs`.

1. **`BuildDb`** gets `planners: HashMap<String, PlannerKind>`, from the item's prototype **type**: `blueprint` → `Blueprint`, `deconstruction-item` → `Deconstruction`, `upgrade-item` → `Upgrade`; and `upgrades: HashMap<String, String>`, each entity's `next_upgrade` (left out when it isn't in the dump).
2. **`AreaBorders`** gets `blueprint`, `blueprint_shift` (`select` and `alt_select` of `blueprint`/`blueprint`), `upgrade`, `upgrade_cancel`, `downgrade` (`select`, `alt_select`, `reverse_select` of `upgrade-item`/`upgrade-planner`), white when missing, as the others.
3. **Wire:** `Clip` gets `slot: Option<i32>` (the `i`). New commands `BlueprintLook { slot: i32 }` (`bp_look`), `BlueprintPut` (`bp_put`), `BlueprintNew { area, keep: bool }` (`copy` with `cut: 0`, `bp: 1`, `to: -1`, `new: 1`, and `keep: 1` when kept), `BlueprintPlace { slot: i32, at, dir, mirror, mode }` (`blueprint` with `i`, `x`, `y`, `d`, `bm`, and `m: 1` when flipped), `Upgrade { slot: i32, area, cancel: bool, down: bool }`. `Decon` gets `slot: i32` (0: everything, as now).
4. **Controls** `Blueprint` ("give-blueprint", default "ALT + B") and `Upgrade` ("give-upgrade-planner", default "ALT + U"), in `is_shortcut` with the rest.
5. **`area.rs`:**
   - `Tool` gets `Blueprint` and `Upgrade`. `Held` gets `Blueprint` (a blueprint with contents, to place). `AreaHand` gets `slot: i32` (0: a new planner or tool; -1: the library stack; above 0: the main slot the hand's item is in), `keep: bool`, and `print: Option<Clip>` beside `clip`, with the same `gathering`, for the answers that carry a `slot`.
   - `AreaDrag.cancel: bool` becomes `kind: DragKind { Plain, Shift, Reverse }`. `press` takes the same `BuildMode`; a new `press_reverse(at)` is the right button and begins a drag for `Tool::Upgrade` only. A tool takes `Shift` when it is `Deconstruct`, `Upgrade`, `Blueprint`.
   - `release`: `Blueprint` gives `BlueprintNew { keep: kind == Plain }`; `Upgrade` gives `Upgrade { slot, cancel: Shift, down: Reverse }`; `Deconstruct` passes its `slot`.
   - `answer`: a clip with a `slot` other than the hand's current one is dropped; an empty one leaves the hand as it is; otherwise it is `print`, `dir` and `mirror` reset, and with `Tool::Blueprint` in the hand and no drag going on `held` becomes `Held::Blueprint`. A clip without a `slot` does what it does today and never touches `print`.
   - The held copy's functions (`footprint`, `rotate`, `flip`, `moved`, `press`) work on a new `fn held_clip(&self) -> Option<&Clip>`: `clip` for `Held::Clip`, `print` for `Held::Blueprint`. Placing gives `BlueprintPlace` with `slot`.
   - `put_away` returns `Option<Command>`: `BlueprintPut` when `slot` was -1, else None. `take`, `take_clip` call it first and return it too. It resets `slot`, `keep` and `print`.
   - `takes`: `Blueprint` as `Copy` (cars and wagons too: its `select.mode` has no `avoid-vehicle`; the bridge copies trains with `bp: 1`), its floors as `Copy`'s. `Upgrade` takes nothing here: its boxes need the names, see BP2.

Tests for each rule above, and the wire forms.

## BP2: wiring and picture

`client/crates/app/src/{main,game,hand}.rs`.

1. The two keys take their tools as the other three do. Commands `put_away` and the takes give are sent, at **every** place that calls them.
2. **From a slot:** each frame, after the hand's changes: when `hand.item`'s name is in `BuildDb::planners` and `hand_hs()` is `Some(s)`, the area hand holds that item: `Tool::Deconstruct` or `Tool::Upgrade` with `slot: s`; for a blueprint `Tool::Blueprint` with `slot: s`, and `BlueprintLook { slot: s }` is sent **once** per take. Its answer makes it `Held::Blueprint`. The hand's item stays: the rule "an item in the hand puts the area tool away" gets the exception "unless it is a planner item". The hand's item gone or changed puts the area hand away.
3. An **empty blueprint from a slot** (the answer to the look has nothing in it): a drag does nothing. In the game it fills that very item through the window, which comes with 4b-2. One log line.
4. Q with a planner item in the hand clears the hand as for any item.
5. The right button's press and release over the world go to `press_reverse` and `release` while the upgrade tool is held; it mines nothing then.
6. **Picture:** `Held::Blueprint` is drawn by the held copy's code from `held_clip()`. The border colours by tool and `DragKind`. The tool's item hangs by the cursor (`area::item_name`), and for a planner item from a slot the hand's item itself, over the world too, but not for a `Held::Blueprint`.
7. **The upgrade tool's boxes** (`BoxKind::NotAllowed`): own entities in the area whose name is a key of `upgrades` (downgrade: a value of it); with Shift those that have the upgrade mark in the world's state. Ghosts likewise by their inner name. No floors. A planner from a slot may have its own mappings, which the client doesn't know yet: it draws **no boxes** then, rather than guess.

## BP3: cases (the planner)

In `tools/capture/cases.json`, "needs play test": new blueprint placed; Shift one gone after Q; kept one in the inventory after Q; a blueprint from a slot placed, turned and flipped; upgrade, its cancel and downgrade; a deconstruction planner from a slot; an undo of an upgrade. Then pictures beside the game's: the drag borders in each colour, the boxes of the upgrade tool, the held blueprint.

## Acceptance

`cargo fmt --check`, `cargo clippy --all-targets` without warnings, `cargo test --workspace`; the bridge's `tools/run-tests.sh` (18 known failures in `tools/mock_server/test_mock_server.py`). The `play-area-*` cases still pass.
