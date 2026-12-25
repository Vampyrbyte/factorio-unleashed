//! The hand: the item the player holds to build with, its direction and flip, and the rules for
//! choosing, turning and flipping it (the quickbar, pipette, rotate and flip keys), plus when a
//! held build key builds again (`Drag`). Drawing and sending are elsewhere.

use unleashed_assets::building::{BuildDb, BuildProto};
use unleashed_protocol::Role;

/// A main inventory slot as the world keeps it.
pub type Slot = Option<(String, u32)>;

/// The stack the hand took from one slot of the character window: the inventory `role`, its slot (1-based) and how
/// many of the slot's items it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandStack {
    pub role: Role,
    pub slot: u32,
    pub n: u32,
}

/// What the hand holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hand {
    /// The item in the hand (None: empty).
    pub item: Option<String>,
    /// The way the hand's entity faces, 16-way.
    pub dir: u8,
    /// Flipped (the build's `m`).
    pub mirror: bool,
    /// The quickbar slot (1 to 100) the item was taken from by a click or a number key, so that placing it
    /// in an empty slot moves it. None for anything else (Q, the pipette, the inventory).
    pub from_slot: Option<u32>,
    /// The stack taken from a slot of the character window. None: the hand holds all the character has of its item.
    pub stack: Option<HandStack>,
}

impl Hand {
    /// Quickbar key `key` (1-10) on page `page` (1-10) of `bar` (100 names): the slot's item, or an
    /// empty hand when the slot is empty, missing or holds the item already in the hand. A new item
    /// starts unflipped; the direction is kept. The item remembers its slot.
    pub fn quickbar(&mut self, key: u8, page: u32, bar: &[String]) {
        let index = (page.clamp(1, 10) - 1) as usize * 10 + (key.clamp(1, 10) - 1) as usize;
        match bar.get(index) {
            Some(name) if !name.is_empty() && self.item.as_deref() != Some(name.as_str()) => {
                self.item = Some(name.clone());
                self.mirror = false;
                self.from_slot = Some(index as u32 + 1);
                self.stack = None;
            }
            _ => self.clear(),
        }
    }

    /// Pipette: the first of `db.placed_by[entity]` the slots hold any of, facing `dir`. It keeps the
    /// entity's flip (`mirror`) where the entity mirrors, else it is unflipped. Refused (the hand unchanged)
    /// when the slots hold none of them, as the game refuses it, or when no item builds it.
    pub fn pipette(&mut self, entity: &str, dir: u8, mirror: bool, db: &BuildDb, slots: &[Slot]) -> Pipette {
        let Some(first) = db.placed_by.get(entity).and_then(|items| items.first()) else {
            return Pipette::NothingBuildsIt;
        };
        let items = &db.placed_by[entity];
        let Some(item) = items.iter().find(|item| count(slots, item) > 0) else {
            return Pipette::NoneHeld(first.clone());
        };
        self.item = Some(item.clone());
        self.dir = dir;
        self.mirror = mirror && db.entities.get(entity).is_some_and(|p| p.mirrors);
        self.from_slot = None;
        self.stack = None;
        Pipette::Took
    }

    /// Takes `item` (None empties the hand) from quickbar slot `from` (1 to 100), or from nowhere. A new item
    /// starts unflipped; the same item keeps its flip, and the direction is kept.
    pub fn take(&mut self, item: Option<String>, from: Option<u32>) {
        if item.is_some() && self.item != item {
            self.mirror = false;
        }
        if item.is_none() {
            self.mirror = false;
        }
        self.item = item;
        self.from_slot = from;
        self.stack = None;
    }

    /// Empties the hand. The direction is kept, so the next item faces the same way.
    pub fn clear(&mut self) {
        self.item = None;
        self.mirror = false;
        self.from_slot = None;
        self.stack = None;
    }

    /// The stack the window shows the hand holds: `stack` when it is set, else the first main slot with the item,
    /// with that slot's whole count. None when the hand is empty or the character has none of the item.
    pub fn shown_stack(&self, main: &[Slot]) -> Option<HandStack> {
        if self.stack.is_some() {
            return self.stack;
        }
        let item = self.item.as_deref()?;
        let index = main.iter().position(|slot| matches!(slot, Some((name, n)) if name == item && *n > 0))?;
        let n = main[index].as_ref().map_or(0, |(_, n)| *n);
        Some(HandStack { role: Role::Main, slot: index as u32 + 1, n })
    }

    /// Sets the direction (16ths), as a belt drag turns it towards the cursor.
    pub fn set_dir(&mut self, dir: u8) {
        self.dir = dir % 16;
    }

    /// Rotate (or reverse) with an item in the hand: turns `dir` by its entity's `rotation` step
    /// (not at all for 0 or an item that builds nothing). True when the hand holds an item (the key
    /// is the hand's), false when empty (the caller rotates the hovered entity).
    pub fn rotate(&mut self, reverse: bool, db: &BuildDb) -> bool {
        let Some(item) = &self.item else { return false };
        let step = db.item_entity(item).map_or(0, |(_, proto)| proto.rotation);
        if step > 0 {
            self.dir = if reverse { (self.dir + 16 - step) % 16 } else { (self.dir + step) % 16 };
        }
        true
    }

    /// Flip the hand's entity as the game does (flip-vertical or flip-horizontal). Where it mirrors, `mirror`
    /// toggles. An entity that rotates (rotation > 0) has its direction reflected: vertically `8 - dir`,
    /// horizontally `16 - dir` (mod 16). A storage tank with `chiral_half` faces 4 when it faced 0 or 8, else 0,
    /// for either flip. An entity that doesn't rotate keeps its direction. True when the hand holds an item
    /// (also one that builds nothing, where nothing changes); false when it is empty.
    pub fn flip(&mut self, vertical: bool, db: &BuildDb) -> bool {
        let Some(item) = &self.item else { return false };
        let Some((_, proto)) = db.item_entity(item) else { return true };
        if proto.mirrors {
            self.mirror = !self.mirror;
        }
        if proto.rotation > 0 {
            self.dir = if proto.chiral_half {
                if self.dir.is_multiple_of(8) { 4 } else { 0 }
            } else if vertical {
                (24 - self.dir) % 16
            } else {
                (16 - self.dir) % 16
            };
        }
        true
    }

    /// The direction to build facing: 0 for an entity that doesn't rotate, else `dir` rounded down
    /// to a multiple of its rotation step.
    pub fn build_dir(&self, proto: &BuildProto) -> u8 {
        if proto.rotation == 0 { 0 } else { self.dir - self.dir % proto.rotation }
    }

    /// A held offshore pump keeps the facing its preview turned to (`fitted`, 16-way) to fit a shore, as the
    /// game's cursor does; anything else is left as it is.
    pub fn keep_fitted(&mut self, proto: &BuildProto, fitted: u8) {
        if proto.kind == "offshore-pump" && fitted != self.build_dir(proto) {
            self.set_dir(fitted);
        }
    }
}

/// What a pipette did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pipette {
    /// The hand took the item.
    Took,
    /// Refused: the inventory holds none of the items that build it (the first of them named).
    NoneHeld(String),
    /// Refused: no item builds it (a tree, ore...).
    NothingBuildsIt,
}

/// How many of `item` the slots hold.
pub fn count(slots: &[Slot], item: &str) -> u32 {
    slots.iter().flatten().filter(|(name, _)| name.as_str() == item).map(|(_, n)| *n).sum()
}

/// The first slot (1-based) holding `item`: the stack the hand takes from (the build's `hs`).
pub fn held_slot(slots: &[Slot], item: &str) -> Option<u32> {
    slots.iter().position(|slot| matches!(slot, Some((name, _)) if name.as_str() == item)).map(|i| i as u32 + 1)
}

/// The tiles an entity of turned size `size` covers at `pos`: [x1, y1, x2, y2].
pub fn footprint(pos: [f64; 2], size: [u32; 2]) -> [f64; 4] {
    let (w, h) = (size[0] as f64 / 2.0, size[1] as f64 / 2.0);
    [pos[0] - w, pos[1] - h, pos[0] + w, pos[1] + h]
}

/// Whether two footprints overlap. Touching edges don't count.
fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// A held build key: where it last built.
#[derive(Debug, Clone, Default)]
pub struct Drag {
    last: Option<[f64; 4]>,
}

impl Drag {
    /// Remembers a build's footprint.
    pub fn built(&mut self, fp: [f64; 4]) {
        self.last = Some(fp);
    }

    /// Whether to build at `fp`: nothing built yet, or `fp` doesn't overlap the last (touching
    /// edges don't overlap).
    pub fn due(&self, fp: [f64; 4]) -> bool {
        self.last.is_none_or(|last| !overlaps(last, fp))
    }

    /// The key was let go: the next build is due wherever it is.
    pub fn stop(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn proto(rotation: u8, mirrors: bool, chiral_half: bool) -> BuildProto {
        BuildProto {
            kind: "test".into(),
            size: [1, 1],
            grid: 1,
            rotation,
            fast_replace: None,
            collision_box: [[-0.4, -0.4], [0.4, 0.4]],
            layers: HashSet::new(),
            tiles_only: false,
            not_self: false,
            tile_rules: Vec::new(),
            mirrors,
            chiral_half,
            related_underground: None,
            max_distance: 0,
        }
    }

    /// "belt" (rotation 4), "chem" (rotation 4, mirrors), "tank" (rotation 4, chiral half), "chest" (no
    /// rotation); "belt-item" and "belt-a" build the belt, "chem-item", "tank-item" and "chest-item" the rest.
    fn db() -> BuildDb {
        let mut db = BuildDb::default();
        db.entities.insert("belt".into(), proto(4, false, false));
        db.entities.insert("chem".into(), proto(4, true, false));
        db.entities.insert("tank".into(), proto(4, false, true));
        db.entities.insert("chest".into(), proto(0, false, false));
        for (item, entity) in [
            ("belt-item", "belt"),
            ("belt-a", "belt"),
            ("chem-item", "chem"),
            ("tank-item", "tank"),
            ("chest-item", "chest"),
        ] {
            db.places.insert(item.into(), entity.into());
        }
        db.placed_by.insert("belt".into(), vec!["belt-a".into(), "belt-item".into()]);
        db.placed_by.insert("chem".into(), vec!["chem-item".into()]);
        db
    }

    fn slot(name: &str, n: u32) -> Slot {
        Some((name.into(), n))
    }

    #[test]
    fn an_item_remembers_its_quickbar_slot_until_it_is_taken_another_way() {
        let bar: Vec<String> = (0..100).map(|i| if i == 12 { "belt".to_string() } else { String::new() }).collect();
        let mut hand = Hand::default();
        // Slot 13 is key 3 of page 2.
        hand.quickbar(3, 2, &bar);
        assert_eq!((hand.item.as_deref(), hand.from_slot), (Some("belt"), Some(13)));
        hand.take(Some("belt".into()), None);
        assert_eq!(hand.from_slot, None, "a take with no slot (Q) forgets it");
        hand.clear();
        hand.quickbar(3, 2, &bar);
        hand.clear();
        assert_eq!(hand.from_slot, None, "clearing forgets it");
        hand.quickbar(3, 2, &bar);
        hand.take(Some("belt".into()), Some(13));
        assert_eq!(hand.from_slot, Some(13), "a take from a slot keeps it");
    }

    #[test]
    fn quickbar_picks_clears_and_keeps_direction() {
        let mut bar = vec![String::new(); 100];
        bar[12] = "belt-item".into();
        let mut hand = Hand { dir: 8, mirror: true, ..Hand::default() };

        hand.quickbar(3, 2, &bar);
        assert_eq!(hand.item.as_deref(), Some("belt-item"));
        assert!(!hand.mirror, "a new item starts unflipped");
        assert_eq!(hand.dir, 8, "the direction is kept");

        hand.quickbar(3, 2, &bar);
        assert_eq!(hand.item, None, "the same key again empties the hand");

        hand.quickbar(4, 2, &bar);
        assert_eq!(hand.item, None, "an empty slot empties the hand");
    }

    #[test]
    fn rotate_turns_by_the_entity_step() {
        let db = db();
        let mut hand = Hand { item: Some("belt-item".into()), ..Hand::default() };
        assert!(hand.rotate(false, &db));
        assert_eq!(hand.dir, 4);

        let mut hand = Hand { item: Some("belt-item".into()), ..Hand::default() };
        assert!(hand.rotate(true, &db));
        assert_eq!(hand.dir, 12);

        let mut hand = Hand { item: Some("chest-item".into()), ..Hand::default() };
        assert!(hand.rotate(false, &db));
        assert_eq!(hand.dir, 0, "an entity that doesn't rotate keeps its direction");

        let mut hand = Hand::default();
        assert!(!hand.rotate(false, &db), "an empty hand doesn't rotate");
    }

    /// One flip of `item` facing `dir` from an unflipped hand: (direction, mirror) after it.
    fn after_flip(item: &str, dir: u8, vertical: bool) -> (u8, bool) {
        let db = db();
        let mut hand = Hand { item: Some(item.into()), dir, mirror: false, from_slot: None, stack: None };
        assert!(hand.flip(vertical, &db));
        (hand.dir, hand.mirror)
    }

    #[test]
    fn a_mirroring_entity_turns_the_opposite_way_and_toggles_mirror() {
        // Vertical: 0 and 8 swap, 4 and 12 stay. Horizontal: 4 and 12 swap, 0 and 8 stay.
        assert_eq!(after_flip("chem-item", 0, true), (8, true));
        assert_eq!(after_flip("chem-item", 8, true), (0, true));
        assert_eq!(after_flip("chem-item", 4, true), (4, true));
        assert_eq!(after_flip("chem-item", 12, true), (12, true));
        assert_eq!(after_flip("chem-item", 0, false), (0, true));
        assert_eq!(after_flip("chem-item", 4, false), (12, true));
        assert_eq!(after_flip("chem-item", 12, false), (4, true));
        // Mirror toggles at every flip.
        let db = db();
        let mut hand = Hand { item: Some("chem-item".into()), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.flip(false, &db);
        assert!(hand.mirror);
        hand.flip(true, &db);
        assert!(!hand.mirror);
    }

    #[test]
    fn a_belt_turns_the_same_way_and_never_mirrors() {
        assert_eq!(after_flip("belt-item", 0, true), (8, false));
        assert_eq!(after_flip("belt-item", 4, true), (4, false));
        assert_eq!(after_flip("belt-item", 0, false), (0, false));
        assert_eq!(after_flip("belt-item", 4, false), (12, false));
    }

    #[test]
    fn a_storage_tank_swaps_0_and_4_for_either_flip() {
        for vertical in [true, false] {
            assert_eq!(after_flip("tank-item", 0, vertical), (4, false));
            assert_eq!(after_flip("tank-item", 4, vertical), (0, false));
            assert_eq!(after_flip("tank-item", 8, vertical), (4, false));
            assert_eq!(after_flip("tank-item", 12, vertical), (0, false));
        }
    }

    #[test]
    fn an_entity_that_does_not_rotate_keeps_its_direction() {
        assert_eq!(after_flip("chest-item", 4, true), (4, false));
        assert_eq!(after_flip("chest-item", 12, false), (12, false));
    }

    #[test]
    fn flip_needs_an_item_and_an_item_that_builds_nothing_changes_nothing() {
        let db = db();
        let mut hand = Hand { item: None, dir: 4, mirror: false, from_slot: None, stack: None };
        assert!(!hand.flip(true, &db), "an empty hand doesn't flip");
        assert_eq!(hand, Hand { item: None, dir: 4, mirror: false, from_slot: None, stack: None });
        let mut hand = Hand { item: Some("iron-plate".into()), dir: 4, mirror: false, from_slot: None, stack: None };
        assert!(hand.flip(true, &db), "any item in the hand counts");
        assert_eq!(hand, Hand { item: Some("iron-plate".into()), dir: 4, mirror: false, from_slot: None, stack: None });
    }

    #[test]
    fn pipette_takes_a_held_item_and_refuses_otherwise() {
        let db = db();
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("belt", 8, false, &db, &[None, slot("belt-item", 5)]), Pipette::Took);
        assert_eq!(hand.item.as_deref(), Some("belt-item"));
        assert_eq!(hand.dir, 8);
        assert!(!hand.mirror);

        // None in the inventory: refused, the hand as it was.
        let mut hand = Hand { item: Some("x".into()), dir: 2, mirror: true, from_slot: None, stack: None };
        assert_eq!(hand.pipette("belt", 8, false, &db, &[]), Pipette::NoneHeld("belt-a".into()));
        assert_eq!(hand, Hand { item: Some("x".into()), dir: 2, mirror: true, from_slot: None, stack: None });

        let mut hand = Hand { item: Some("x".into()), dir: 2, mirror: true, from_slot: None, stack: None };
        assert_eq!(hand.pipette("tree", 8, false, &db, &[]), Pipette::NothingBuildsIt);
        assert_eq!(hand, Hand { item: Some("x".into()), dir: 2, mirror: true, from_slot: None, stack: None });
    }

    #[test]
    fn pipette_keeps_the_flip_of_a_mirroring_entity_only() {
        let db = db();
        let chem = [slot("chem-item", 1)];
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("chem", 4, true, &db, &chem), Pipette::Took);
        assert_eq!((hand.dir, hand.mirror), (4, true), "a mirrored chemical plant is pipetted mirrored");
        assert_eq!(hand.pipette("chem", 4, false, &db, &chem), Pipette::Took);
        assert!(!hand.mirror, "an unflipped one is not");
        let belt = [slot("belt-item", 1)];
        assert_eq!(hand.pipette("belt", 8, true, &db, &belt), Pipette::Took);
        assert!(!hand.mirror, "a belt never mirrors");
    }

    #[test]
    fn counts_and_finds_stacks() {
        let slots = [slot("a", 5), None, slot("a", 7)];
        assert_eq!(count(&slots, "a"), 12);
        assert_eq!(held_slot(&slots, "a"), Some(1));
        assert_eq!(count(&slots, "b"), 0);
        assert_eq!(held_slot(&slots, "b"), None);
    }

    #[test]
    fn footprint_is_centred_on_pos() {
        assert_eq!(footprint([0.5, 0.5], [1, 1]), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(footprint([2.0, 3.0], [2, 4]), [1.0, 1.0, 3.0, 5.0]);
    }

    #[test]
    fn drag_builds_once_per_footprint() {
        let mut drag = Drag::default();
        assert!(drag.due([0.0, 0.0, 1.0, 1.0]), "nothing built yet");

        drag.built([0.0, 0.0, 1.0, 1.0]);
        assert!(drag.due([1.0, 0.0, 2.0, 1.0]), "touching edges don't overlap");
        assert!(!drag.due([0.5, 0.0, 1.5, 1.0]), "an overlapping footprint waits");

        drag.stop();
        assert!(drag.due([0.5, 0.0, 1.5, 1.0]), "after stop, anything is due");
    }

    #[test]
    fn build_dir_snaps_to_the_rotation_step() {
        let hand = Hand { dir: 5, ..Hand::default() };
        assert_eq!(hand.build_dir(&proto(2, false, false)), 4);
        assert_eq!(hand.build_dir(&proto(0, false, false)), 0);
    }

    #[test]
    fn a_held_pump_keeps_its_fitted_facing() {
        let pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false, false) };
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&pump, 0);
        assert_eq!(hand.dir, 0);
    }

    #[test]
    fn a_pump_that_did_not_turn_keeps_its_facing() {
        let pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false, false) };
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&pump, 4);
        assert_eq!(hand.dir, 4);
    }

    #[test]
    fn other_entities_do_not_keep_a_fitted_facing() {
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&proto(4, false, false), 0);
        assert_eq!(hand.dir, 4);
    }

    #[test]
    fn the_shown_stack_is_the_first_slot_with_the_item_and_its_whole_count() {
        let main: Vec<Slot> = vec![None, Some(("iron-plate".into(), 30)), Some(("iron-plate".into(), 50))];
        let mut hand = Hand { item: Some("iron-plate".into()), ..Hand::default() };
        assert_eq!(hand.shown_stack(&main), Some(HandStack { role: Role::Main, slot: 2, n: 30 }));
        hand.stack = Some(HandStack { role: Role::Main, slot: 3, n: 7 });
        assert_eq!(hand.shown_stack(&main), Some(HandStack { role: Role::Main, slot: 3, n: 7 }), "a set stack is kept");
        hand.item = Some("copper-plate".into());
        hand.stack = None;
        assert_eq!(hand.shown_stack(&main), None, "an item the character has none of");
        hand.item = None;
        assert_eq!(hand.shown_stack(&main), None, "an empty hand");
    }

    #[test]
    fn taking_from_anywhere_else_forgets_the_window_stack() {
        let mut hand = Hand {
            item: Some("iron-plate".into()),
            stack: Some(HandStack { role: Role::Trash, slot: 1, n: 5 }),
            ..Hand::default()
        };
        hand.take(Some("stone".into()), None);
        assert_eq!(hand.stack, None);
        hand.stack = Some(HandStack { role: Role::Main, slot: 4, n: 1 });
        hand.clear();
        assert_eq!(hand.stack, None);
    }
}
