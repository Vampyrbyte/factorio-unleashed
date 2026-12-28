# Quality of what is held and carried (phase 4, step 3i)

Two parts: QL0 in the bridge (branch `auto/quality` from `auto/logistics`), then QL1 in the client and capture tools (branch `auto/quality`). Build on `hand.rs`, `inventory.rs`, `quickbar.rs`, `chest.rs`, `inventory.md`, `chests.md` and `quickbar.md`; every rule there still holds unless this brief says otherwise.

**The problem, measured:** the bridge sends a stack's quality (`[item, count, quality]` in `slots` and `gui`), the client drops it (`slot_list` in `protocol/src/messages.rs`). So with the Quality mod two stacks that differ only in quality look alike, are counted together, and the quickbar mixes them. In the bridge, `set_inserter` writes filters as bare names, so changing one filter resets the quality and comparator of all others, and the quickbar carries names only.

Not here (next step): choosing a quality in the pickers and in "Set request", the quality of entities in the world (the dots in Alt mode, the pipette, the box of an entity), quality's effect on the figures in item boxes, recipes with a quality, `quality` for grid equipment.

## Measured

In the game with Space Age, hidden, 1856x1016, interface scale 1.

**The mark.** An item of a quality other than normal has the quality's icon over the bottom left of its own icon: a square of 10.67 with its top left at (1.25, 19.33) in the icon's 32 box, over the icon, under the count. The same in the character's slots, chest slots, the quickbar (filled or out of items) and at the mouse. The normal quality has none (its prototype has `draw_sprite_by_default` = false; the default is true).

**Filters.** An inserter's filter with a quality and the comparator "=" has the mark at the same place. With another comparator the sign (">") stands at the bottom left and the mark is 10 further right. The sign is `default-game`-like count text, left aligned at x 1 of the 32 box, on the count's line.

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

1. `entity_ui.lua` `set_inserter`: an entry of `f` may be a name (as now) or `[item, quality, comparator]`. A bare name that the slot already has keeps the slot's quality and comparator; a bare name that is new gives normal and "=". Unknown quality or comparator: normal and "=". The state gets `fq`, sent only when a filter isn't normal and "=": a list as long as `f` with `[quality, comparator]` or 0. An any-quality filter (no quality) is sent as `["", ""]` and kept the same way.
2. The splitter's filter the same: state `fq` `[quality, comparator]` only when not normal and "="; `set_splitter`'s `f` a name or such a list.
3. Quickbar (`inventory.lua`): `qb` gets `lq`: `[[i, quality], ...]` for slots whose quality isn't normal, left out when there are none. `qb_set` takes an optional `q`. With a quickbar player `set_quick_bar_slot` gets `{name, quality}` and `player_slot` reads the filter's quality; without one the mod keeps it beside `qb.items` (old saves have none). `quickbar_sig` includes it.
4. Nothing else changes: `move`, `xfer`, `build`, `fast`, `drop` and `repair` already take `q` or `hs`. Check that `xfer`'s Ctrl kind goes by name and quality, in both directions, and fix it if it goes by name only.
5. `docs/PROTOCOL.md` and tests, with the fake extended where it needs qualities: an inserter whose second filter is changed keeps the first's quality and comparator, an any-quality filter kept, the splitter, the quickbar with and without a player, and a save without the new table, the Ctrl move.

## QL1: the client

1. **`ItemId`** in the protocol crate: `{ name: String, quality: Option<String> }`, `quality` None for normal (an empty or "normal" name reads as None). `PartialEq`, `Eq`, `Hash`, `Ord`, `Clone`, `Debug`; `ItemId::normal(name)`, `name()`, `is_normal()`, `wire_quality() -> Option<&str>`. `Display` is the name, and `name (quality)` when not normal, so today's log lines don't change.
2. **Slots:** `SlotList` and `hand::Slot` become `Option<(ItemId, u32)>`, read from the third field. The compiler then names every use: comparisons between stacks, counting and finding (`count`, `held_slot`, `count_at`, `slot_of`, `home_slot`, `settle`, the merging and exchanging of stacks) go by the whole `ItemId`; look-ups of icons, words, stack sizes, what an item builds and prototype data go by `name()`. A slot's inventory filter (`fl`) stays a name and fits every quality.
3. **Hand:** `Hand.item: Option<ItemId>`. Q, the pipette, a number key, the quickbar and clicks all keep the quality. The pipette and anything else that starts from a name takes the normal item. If there is none of it, today's rules for "none held" apply.
4. **Commands** carry the hand's quality as `q` when it isn't normal, where the bridge takes it: `Build` (also for ghosts, which have no `hs` then), `Fast`, `Repair`. The others name a slot already.
5. **Counts:** crafting (`counts_of` in `tooltip.rs`, makeable counts) use normal items only. Requests' satisfaction in `logistics.rs` counts the request's own quality; a request with no quality ("any") counts all.
6. **Quickbar:** items become `Option<ItemId>` or the present empty form with a quality; `lq` read, `q` sent. The count and the key go by `ItemId`.
7. **Inserter and splitter filters:** `filters` keeps names; a parallel `filter_quality` from `fq`. The client sends the whole list with `[item, quality, comparator]` for each entry that has one. A click with an item in the hand gives its quality and "=". A filter picked in the picker: normal and "=", but the same item as before keeps what it had.
8. **Data:** `GuiDb.qualities: HashMap<String, Quality { icon: Vec<Layer>, colour, order/level, draws_mark: bool }>` from the dump's `quality` prototypes (`draw_sprite_by_default`, default true; colours come as 0 to 1 or 0 to 255, use the present colour reader). Prototype data only, no names in the code apart from "normal", which the game's API fixes as the default.
9. **Drawing:** one helper in `ui.rs` draws the mark; `item_in_slot`, the quickbar, the hand at the mouse, filters and requests use it. A preview of a building in the hand has no mark.
10. **Boxes:** `item_tip` takes an `&ItemId`; the title as measured. Words: `quality-name`.
11. **`cycle-quality-up` / `-down`** in `keybinds.rs`, read from the running game's config like the other keys (they are wheel controls with a modifier; use the way the zoom or other wheel controls are read, and if the wheel with a modifier isn't supported there yet, add it: with Alt held the wheel doesn't zoom when this control takes it). The next quality is by `level` among those the main inventory holds of the hand's item. The hand then holds the first such stack, as a click on that slot does. Over a window it works the same. No item in the hand: nothing, and the wheel does what it did before.
12. **Log:** the present `hand: ` lines with `ItemId`'s `Display`. `expect.hand` compares that text.
13. **Script and capture:** `items` entries and `insert` pairs may have a third field, the quality; a `place` entry may have `"filters": [[ITEM, QUALITY, COMPARATOR] or 0, ...]` for an inserter; `expect.inventory` keys may be `name (quality)`, where a bare name means the normal one (`control.lua`'s counts give both; without the Quality mod nothing changes); `machine_slots` and `machine_settings` likewise; `{"wheel": N, "with": "alt"}` if there is no wheel step with a modifier. A case may have `"needs": "quality"`: `auto.py` skips it, and says so, when the game it started has no such quality (the capture mod's hello or a reply tells). `--space-age` for `capture.py`, `auto.py` and `harness.py`: an own instance folder (`capture-sa`) with the four Space Age mods enabled; without it everything is as now. `auto.py --self-test` covers these.

Unit tests for each row of the table above, the mark's place, the title, both `fq` directions, the cycle key's choice, and that without any quality in the data every message and drawing is the same as before.

## Acceptance

Bridge: `tools/run-tests.sh` has no failure that `auto/logistics` doesn't have. Client: `cargo fmt --check`, clippy without warnings, all tests and `auto.py --self-test` pass; no case in `cases.json` is changed. One commit each for QL0 and QL1. No Factorio runs by the coder.
