//! The hand: the item the player holds to build with, its direction and flip, and the rules for
//! choosing, turning and flipping it (the quickbar, pipette, rotate and flip keys), plus when a
//! held build key builds again (`Drag`). Drawing and sending are elsewhere.

use unleashed_assets::building::{BuildDb, BuildProto};

/// A main inventory slot as the world keeps it.
pub type Slot = Option<(String, u32)>;

/// What the hand holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hand {
    /// The item in the hand (None: empty).
    pub item: Option<String>,
    /// The way the hand's entity faces, 16-way.
    pub dir: u8,
    /// Flipped (the build's `m`).
    pub mirror: bool,
}

impl Hand {
    /// Quickbar key `key` (1-10) on page `page` (1-10) of `bar` (100 names): the slot's item, or an
    /// empty hand when the slot is empty, missing or holds the item already in the hand. A new item
    /// starts unflipped; the direction is kept.
    pub fn quickbar(&mut self, key: u8, page: u32, bar: &[String]) {
        let index = (page.clamp(1, 10) - 1) as usize * 10 + (key.clamp(1, 10) - 1) as usize;
        match bar.get(index) {
            Some(name) if !name.is_empty() && self.item.as_deref() != Some(name.as_str()) => {
                self.item = Some(name.clone());
                self.mirror = false;
            }
            _ => self.clear(),
        }
    }

    /// Pipette: the first of `db.placed_by[entity]` the slots hold any of, facing `dir`, unflipped.
    /// Refused (the hand unchanged) when the slots hold none of them, as the game refuses it, or when
    /// no item builds it.
    pub fn pipette(&mut self, entity: &str, dir: u8, db: &BuildDb, slots: &[Slot]) -> Pipette {
        let Some(first) = db.placed_by.get(entity).and_then(|items| items.first()) else {
            return Pipette::NothingBuildsIt;
        };
        let items = &db.placed_by[entity];
        let Some(item) = items.iter().find(|item| count(slots, item) > 0) else {
            return Pipette::NoneHeld(first.clone());
        };
        self.item = Some(item.clone());
        self.dir = dir;
        self.mirror = false;
        Pipette::Took
    }

    /// Empties the hand. The direction is kept, so the next item faces the same way.
    pub fn clear(&mut self) {
        self.item = None;
        self.mirror = false;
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

    /// Flip-horizontal / flip-vertical, only for a `flippable` entity: horizontal toggles `mirror`;
    /// vertical toggles it and turns `dir` by 8 when the entity rotates (rotation > 0).
    pub fn flip(&mut self, vertical: bool, db: &BuildDb) {
        let Some((_, proto)) = self.item.as_deref().and_then(|item| db.item_entity(item)) else { return };
        if !proto.flippable {
            return;
        }
        self.mirror = !self.mirror;
        if vertical && proto.rotation > 0 {
            self.dir = (self.dir + 8) % 16;
        }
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

    fn proto(rotation: u8, flippable: bool) -> BuildProto {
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
            flippable,
            related_underground: None,
            max_distance: 0,
        }
    }

    /// "belt" (rotation 4), "pump" (rotation 4, flippable), "chest" (no rotation); "belt-item" and
    /// "belt-a" build the belt, "pump-item" the pump, "chest-item" the chest.
    fn db() -> BuildDb {
        let mut db = BuildDb::default();
        db.entities.insert("belt".into(), proto(4, false));
        db.entities.insert("pump".into(), proto(4, true));
        db.entities.insert("chest".into(), proto(0, false));
        for (item, entity) in
            [("belt-item", "belt"), ("belt-a", "belt"), ("pump-item", "pump"), ("chest-item", "chest")]
        {
            db.places.insert(item.into(), entity.into());
        }
        db.placed_by.insert("belt".into(), vec!["belt-a".into(), "belt-item".into()]);
        db
    }

    fn slot(name: &str, n: u32) -> Slot {
        Some((name.into(), n))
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

    #[test]
    fn flip_toggles_only_flippable_entities() {
        let db = db();
        let mut hand = Hand { item: Some("pump-item".into()), dir: 4, mirror: false };
        hand.flip(true, &db);
        assert!(hand.mirror);
        assert_eq!(hand.dir, 12);

        hand.flip(false, &db);
        assert!(!hand.mirror);
        assert_eq!(hand.dir, 12, "a horizontal flip keeps the direction");

        let mut hand = Hand { item: Some("belt-item".into()), dir: 4, mirror: false };
        hand.flip(true, &db);
        assert_eq!(hand, Hand { item: Some("belt-item".into()), dir: 4, mirror: false });
    }

    #[test]
    fn pipette_takes_a_held_item_and_refuses_otherwise() {
        let db = db();
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("belt", 8, &db, &[None, slot("belt-item", 5)]), Pipette::Took);
        assert_eq!(hand.item.as_deref(), Some("belt-item"));
        assert_eq!(hand.dir, 8);
        assert!(!hand.mirror);

        // None in the inventory: refused, the hand as it was.
        let mut hand = Hand { item: Some("x".into()), dir: 2, mirror: true };
        assert_eq!(hand.pipette("belt", 8, &db, &[]), Pipette::NoneHeld("belt-a".into()));
        assert_eq!(hand, Hand { item: Some("x".into()), dir: 2, mirror: true });

        let mut hand = Hand { item: Some("x".into()), dir: 2, mirror: true };
        assert_eq!(hand.pipette("tree", 8, &db, &[]), Pipette::NothingBuildsIt);
        assert_eq!(hand, Hand { item: Some("x".into()), dir: 2, mirror: true });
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
        assert_eq!(hand.build_dir(&proto(2, false)), 4);
        assert_eq!(hand.build_dir(&proto(0, false)), 0);
    }

    #[test]
    fn a_held_pump_keeps_its_fitted_facing() {
        let pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false) };
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false };
        hand.keep_fitted(&pump, 0);
        assert_eq!(hand.dir, 0);
    }

    #[test]
    fn a_pump_that_did_not_turn_keeps_its_facing() {
        let pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false) };
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false };
        hand.keep_fitted(&pump, 4);
        assert_eq!(hand.dir, 4);
    }

    #[test]
    fn other_entities_do_not_keep_a_fitted_facing() {
        let mut hand = Hand { item: Some("p".into()), dir: 4, mirror: false };
        hand.keep_fitted(&proto(4, false), 0);
        assert_eq!(hand.dir, 4);
    }
}
