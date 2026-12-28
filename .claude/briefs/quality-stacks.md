# Quality of what is held and carried (phase 4, step 3i)

Four parts, one after the other: QL0 in the bridge (branch `auto/quality` from `auto/logistics`), then in the client (branch `auto/quality`) QL1 (stacks and the hand), QL2 (what is seen, the quickbar, filters, the cycle key) and QL3 (capture tools). One commit each. Build on `hand.rs`, `inventory.rs`, `quickbar.rs`, `chest.rs`, `inventory.md`, `chests.md` and `quickbar.md`; every rule there still holds unless this brief says otherwise.

**The problem, measured:** the bridge sends a stack's quality (`[item, count, quality]` in `slots` and `gui`), the client drops it (`slot_list` in `protocol/src/messages.rs`). So with the Quality mod two stacks that differ only in quality look alike, are counted together, and the quickbar mixes them. In the bridge, `set_inserter` writes filters as bare names, so changing one filter resets the quality and comparator of all others, and the quickbar carries names only.

Not here (next step): choosing a quality in the pickers and in "Set request", the quality of entities in the world (the dots in Alt mode, the pipette, the box of an entity), quality's effect on the figures in item boxes, recipes with a quality, the item in an inserter's hand and a turret's guns in their windows (the bridge sends no quality for them), requests for a second quality of the same item.

## Measured

In the game with Space Age, hidden, 1856x1016, interface scale 1.

**The mark.** An item of a quality other than normal has the quality's icon over the bottom left of its own icon: a square of 10.67 with its top left at (1.25, 19.33) in the icon's 32 box, over the icon, under the count. The same in the character's slots, chest slots, the quickbar (filled or out of items) and at the mouse. The normal quality has none (its prototype has `draw_sprite_by_default` = false; the default is true).

**Filters.** An inserter's filter with a quality and the comparator "=" has the mark at the same place. With another comparator the sign (">") stands at the bottom left and the mark is 10 further right. The sign is the count's font and outline, left aligned at x 1 of the 32 box, on the count's baseline, drawn as the bridge sends it (`>`, `<`, `≥`, `≤`, `≠`). A filter for any quality shows the icon alone.

**Two stacks are the same item only when name and quality are the same.** Measured:

| action | what happened |
|---|---|
| uncommon plates in the hand, left click on normal plates | the two are exchanged |
| Ctrl+click on normal plates in the character | all normal plates go into the chest, no uncommon or rare ones |
| Ctrl+click on uncommon plates in the chest | all uncommon ones come back, no others |
| hovering a slot | only stacks of the same name and quality are alike |
| the quickbar slot clicked with an uncommon inserter in the hand | takes item and quality, shows the mark and the count of the uncommon ones only |
| quickbar slot with normal belts, only rare belts carried | drawn as out of items; its key gives nothing |
| crafting counts | only normal items count (158 normal, 120 uncommon and 100 rare plates: "158" pipes) |
| sorted inventory | same item: normal, uncommon, rare, epic, legendary (the game sorts, not us) |
| left click with 18 normal plates on an empty inserter filter | the filter becomes the plate, normal, "=" |

**Changing the quality in the hand.** The controls `cycle-quality-up` and `cycle-quality-down` (Alt and the mouse wheel by default). With an item in the hand they put it back and take the item's stack of the next better (worse) quality the character has: from 9 normal plates (half a stack) one notch up gave the whole stack of 100 uncommon ones from its first slot, two notches down gave normal plates again (the second changed nothing). With an empty hand they do nothing.

**The box of an item** of another quality has the title `Iron plate (Uncommon)`: the quality's name (`quality-name`) in brackets, the whole title in the quality's `color`. The normal quality's title is unchanged.

## QL0: the bridge

1. **Inserter filters** (`entity_ui.lua`). The state gets `fq` when a filter isn't normal and "=": a list as long as `f`, each `[quality, comparator]`, or 0 for normal and "=" and for an empty slot. A filter without a quality ("any") is `["", ""]`. `set_inserter`'s entries in `f` are a name or `[item, quality, comparator]`:
   - a bare name the slot already has keeps the slot's filter untouched; a bare name that is new gives normal and "=";
   - quality `""` is tested first and means any quality: `{name = item}` alone;
   - an unknown quality or comparator (`circuit_settings.lua` has the valid ones) gives normal and "=".
   Read `quality` as a string or a prototype, as `filter_name` does for `name`.
2. **The splitter's filter** by exactly the same rules: state `fq` is one `[quality, comparator]`, `set_splitter`'s `f` a name or such a list.
3. **Quickbar** (`inventory.lua`): `qb` gets `lq`: `[[i, quality], ...]` for slots that aren't normal, left out when there are none. `qb_set` takes `q` (unknown: normal). With a quickbar player `set_quick_bar_slot` gets `{name, quality}` and `player_slot` reads it; without one it is `qb.quality[i]` (nil: normal), made in `quickbar()` when it is missing (old saves). `quickbar_sig` includes it at both callers. `takeover.lua` `copy_quickbar` passes the quality on.
4. **Inventory filters:** `slots`' `fl` rows get a third field, the quality, when it isn't normal; the command that sets a slot's filter from the client takes `q` and sets `{name, quality, comparator = "="}`.
5. **Ghosts:** in `building.lua`, with `ghost` 1 the quality is `q` when it is known, else normal: never what the character happens to hold. Without `ghost` as now.
6. `xfer`'s Ctrl kind already goes by name and quality (`same_item`): only a test.
7. `docs/PROTOCOL.md` and tests; the fake's quickbar, inserter and splitter filters keep qualities. Tests: the second filter changed, the first keeps quality and comparator; an any-quality filter read and kept; a normal filter set over a rare one of the same item with the triple; the splitter; the quickbar with and without a player and from an old save; a takeover; an uncommon ghost with none held and a normal ghost with only rare held; Ctrl both ways.

## QL1: stacks and the hand

1. **`ItemId`** in the protocol crate: `{ name: String, quality: Option<String> }`, None for normal ("" and "normal" read as None). `Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord`; `new(name, quality)`, `normal(name)`, `name()`, `is_normal()`, `quality() -> Option<&str>`. `Display`: the name, and `name (quality)` when not normal.
2. **Slots:** `SlotList` and `hand::Slot` become `Option<(ItemId, u32)>`, read from the third field; the world crate's slots, trash and screen slots with them. `fl` becomes `(u32, ItemId)`: a filtered slot fits only that `ItemId`.
3. **Every field that names a stack** becomes `ItemId`, none of them may go through `.name()` in a comparison: `Hand.item`; `count`, `held_slot`, `count_at`, `slot_of` take `&ItemId`; `hand_seen`, `ran_out_step`, `ran_out`, `fast_emptied`, `Pending.want_item` (`hand.rs`); `hand_left`, `fast_item`, `fast_left`, `drag_count` (`game.rs`); `FastDrag.item` (`control.rs`); the equipment drag's `item` (`main.rs`) and `equipment::InHand.item`; `HandAfter::Holds.item`, `Facts.here` and `held` (`inventory.rs`); `Preview.item`, `BeltDrag.item`, `FloorItem.item`. `.name()` is for icons, words, stack sizes, prototype data and what an item builds.
4. **From a name:** the pipette and the client's other starts from a prototype take `ItemId::normal`. None of it held: today's rules.
5. **Equipment:** `Equipped` gets `quality` (index 5 of the row), and taking a piece gives the hand that `ItemId`.
6. **Commands:** `HeldStack`, `Build` and `Repair` get `quality: Option<String>`, sent as `q` only when it isn't normal; `Build` for ghosts too. Where a command names a slot from `slot_of` and falls back to 0 or nothing (`Throw`, `equip_put`, `Drop`), a non-normal item without a slot sends nothing.
7. **Counts:** `counts_of` (`tooltip.rs`) counts normal items only. `craftable` is the bridge's and stays. A request's satisfaction (`logistics.rs`) counts its own quality; `Request.quality` keeps `""` for any, which counts all. `conflict_slot` compares a new pick, which is normal, with the others' quality; `""` conflicts with every quality.
8. The quickbar keeps names in this part (it gives and takes normal items; an uncommon item in the hand clicked on it does nothing yet).

Tests, each with two stacks that differ only in quality: count, held slot, slot of the hand, home slot with a filter of either quality, exchange instead of merge on a click, the refill after Ctrl+click, running out while the other quality is left, `counts_of`, satisfaction for one quality and for any, the wire of `Build` with and without `q`. And: with no third field anywhere, all present tests pass unchanged apart from types.

## QL2: what is seen, the quickbar, filters, the cycle key

1. **Data:** `GuiDb.qualities: HashMap<String, Quality>`, `Quality { icon: Vec<Layer>, colour: [f32; 4], level: u32, order: String, draws_mark: bool }`, from the dump's `quality` prototypes (`graphics::colour`; `draw_sprite_by_default`, default true). Words: `"quality"` joins the kinds in `install.rs`, `Words.qualities`; caches without it are made again.
2. **The mark:** one helper in `ui.rs`, from the icon's top left corner: x 1.25, y 19.33, side 32/3, times the scale; test within 0.01. Used by `item_in_slot`, the quickbar, the hand at the mouse, filters and requests. No mark when `draws_mark` is false or the quality is unknown. A building's preview has none.
3. **Boxes:** `item_tip(&ItemId, words, stack_sizes, qualities)` and `request_tip` the same: `Part::Title` gets an optional colour, the quality's; the text is the item's name and the quality's in brackets. The subjects of slots, the quickbar, filters and requests carry an `ItemId`.
4. **Quickbar:** `World.quickbar: Vec<Option<ItemId>>` from `l` and `lq`; `Hand::quickbar(.., bar: &[Option<ItemId>])`, `Target.item: Option<&ItemId>`, `Action::Take` and `SetSlot { item: ItemId }`, `Command::QuickbarSet { slot, item, quality }`. Counts and keys by `ItemId`.
5. **Filters:** `InserterSettings.filter_quality: Vec<Option<(String, String)>>`, `SplitterSettings.filter_quality: Option<(String, String)>`, None for normal and "=". `SetInserter.filters: Option<Vec<Filter>>` and the splitter's likewise, `Filter { item: String, spec: Option<(String, String)> }`, a bare name without `spec`. `settings::set_filter` takes a `Filter`. A click with an item in the hand always sends the full triple, also `"normal", "="`. An item picked in the picker is a bare name (so the same item keeps its quality). The other slots are sent as bare names. A middle click that sets an inventory slot's filter sends the stack's `q`.
6. **The cycle key:** `Control::CycleQualityUp` and `CycleQualityDown` in `keybinds.rs` (names `cycle-quality-up`, `cycle-quality-down`; defaults `ALT + mouse-wheel-up` and `-down`; modified wheel bindings are supported already and zoom has none with Alt). Handled in `App::input` before the windows, only with an item in the hand and not while spectating; the notch is taken even when nothing changes, there is no wrap. The next quality is by (`level`, `order`) among those the main inventory holds of the hand's item name; the hand becomes `Hand::hold` of the first such slot, with `cancel_hand_pending` and `forget_hand_left`, as a click on that slot does. A test for up, down, none left, and an item from a chest.

## QL2b: fixes from the review of QL0 to QL2

Bridge first, then client. One commit in each repo.

1. **Z with a non-normal item** (`mod/scripts/ui_actions.lua`, `M.drop`). `get_item_count` with a bare name counts normal quality only. Work out `hs` and `quality` (`puppet.held_quality`, else normal) before the "You have no" check, and count `{ name = item, quality = quality }`.
2. **The fake counts as the game does** (`tests/fake_factorio.lua`, `make_inventory`'s `get_item_count`): a string counts normal quality only. If other tests then fail, find out whether the bridge code has the same fault as 1 (fix it there) or the test only relied on the old count (fix the test). Say which in the report.
3. **A real build uses the hand's quality or nothing** (`mod/scripts/building.lua`, `build_now` and `pick_quality`). Without `ghost`, the quality wanted is `cmd.q`, else `puppet.held_quality(...)`, else `"normal"`. When the main inventory has none of the item in that quality, the answer is the present "You have no ..." and nothing is built or taken: no fallback to normal or to another quality. `pick_quality` goes if nothing else uses it. Ghosts stay as they are. An unknown `cmd.q` counts as none held.
4. **Equipment put** (`mod/scripts/equipment.lua`, `slot_for`; `Command::EquipPut` in `client/crates/protocol/src/lib.rs`). The command gets `q` (left out when normal, by `with_quality`). In the bridge: with `q`, slot `fi` counts only when it holds the item in that quality; without `q`, slot `fi` counts when it holds the item, as now. The search over the other slots takes only the item in `q`, or in normal without it. The client sends the hand's quality, and sends nothing when the hand's item has a count of 0 in the main inventory (`hand::count`). `docs/PROTOCOL.md` and `tools/protocol.py` get the field.
5. **Boxes** (`client/crates/app/src/main.rs`). The box over an inserter's or splitter's filter slot takes the filter's quality for its `ItemId`; any quality (`""`) stays a plain normal box. The box over a piece in the equipment grid takes `piece.quality`.
6. **Cycle keys log the hand** (`client/crates/app/src/main.rs`, the Alt+wheel branch): keep the hand from before `cycle_quality`, and log `hand_line` when it gives a line, as the other hand changes do.

Tests, in `tests/world/22_quality_stacks.py`: Z with 10 uncommon and no normal plates drops an uncommon one; Z with only uncommon plates and no `hs` drops nothing; a build with `q` of a quality that has run out builds and takes nothing though normal ones are held; a build without `q` or a held stack builds nothing when only rare ones are held; an equipment put without `q` and with slot 0 leaves a rare piece alone, and with its `q` puts it. Client unit tests: the wire form of `EquipPut` with and without `q`; the filter slot's `ItemId` for a rare, a normal and an any-quality filter (as a small pure function).

## QL3: capture tools

1. **One rule for names:** wherever a case or a reply names an item with a count or a filter (`expect.inventory`, `expect.machine_slots`, `expect.hand`, the quickbar, the cursor, `trash`, filters), the name is `name (quality)` when it isn't normal. A filter with another comparator is `name (> quality)`, any quality `name (any)`. `client_hand` in `auto.py` cuts at the last ` (`.
2. `items` entries and `insert` pairs may have a third field, the quality. A `place` entry for an inserter may have `"filters"`: a list of 0, a name, or `[item, quality, comparator]`.
3. `control.lua`: the character's and machines' counts by that rule; the clean-up before a case removes every quality of an item.
4. `"needs": "quality"` in a case: the `setup_done` and `state` replies carry `"quality": 1` with the quality mod active; without it `auto.py` prints `SKIP NAME (needs quality)`, writes `"status": "skipped"`, counts it apart, and doesn't fail.
5. `--space-age` in `add_session_args`: instance folder `capture-sa`, the four mods (`elevated-rails`, `quality`, `recycler`, `space-age`) enabled. The first script step waits until the client has shown its first view if it doesn't already (with Space Age, or when a cache is made anew, the data takes longer to load, and early keys were lost). "Shown" is the `first view shown` point in `game.rs`, and the quickbar must have arrived too. The wait has a limit of 60 s, then the script goes on and logs that it did.
6. No new wheel step: `{"tap": "cycle-quality-up"}` does it. `auto.py --self-test` covers all of this.

## Acceptance

Bridge: `tools/run-tests.sh` with a Python that has `lupa` (given by whoever starts the coder) has no failure that `auto/logistics` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no case in `cases.json` is changed. No Factorio runs by the coder. Rules go by prototype type and fields, never by name; "normal" is the game API's own default and may be named.
