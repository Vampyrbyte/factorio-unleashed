//! The hand: the item the player holds to build with, its direction and flip, and the rules for
//! choosing, turning and flipping it (the quickbar, pipette, rotate and flip keys), plus when a
//! held build key builds again (`Drag`). Drawing and sending are elsewhere.

use std::time::{Duration, Instant};

use unleashed_assets::building::{BuildDb, BuildProto};
use unleashed_protocol::{Command, ItemId, Role};

/// A main inventory slot as the world keeps it.
pub type Slot = Option<(ItemId, u32)>;

/// The slots a hand stack can be in: the character's main inventory and trash, and the open chest (`chest` empty when
/// no chest window is open).
#[derive(Debug, Clone, Copy)]
pub struct Slots<'a> {
    pub main: &'a [Slot],
    pub trash: &'a [Slot],
    pub chest: &'a [Slot],
    /// Whether `chest` is a machine's joined slots: a stack from one stays on its own slot (see `settle_slots`).
    pub machine: bool,
}

impl<'a> Slots<'a> {
    /// The slots of `role`.
    pub fn get(&self, role: Role) -> &'a [Slot] {
        match role {
            Role::Main => self.main,
            Role::Trash => self.trash,
            Role::Chest => self.chest,
            // The machine roles are for the wire only: they have no slots of their own here.
            Role::Input
            | Role::VehicleTrash
            | Role::Output
            | Role::Fuel
            | Role::Burnt
            | Role::Modules
            | Role::TurretAmmo
            | Role::CarAmmo
            | Role::Trunk => &[],
        }
    }
}

/// The stack the hand took from one slot of the character window: the inventory `role`, its slot (1-based) and how
/// many of the slot's items it holds.
#[derive(Debug, Clone, Copy)]
pub struct HandStack {
    pub role: Role,
    pub slot: u32,
    pub n: u32,
    /// The slot's count, and the total of the item in the role, as the last `slots` (or click) saw them. A fall of
    /// both is a use of the hand's items (see `settle`). 0 until they are taken.
    pub held: u32,
    pub total: u32,
}

impl HandStack {
    /// A stack of `n` from slot `slot` of `role`, with no counts seen yet.
    pub fn new(role: Role, slot: u32, n: u32) -> Self {
        Self { role, slot, n, held: 0, total: 0 }
    }
}

/// Two stacks are the same when they are the same `n` from the same slot: the counts seen are no part of what the
/// hand holds.
impl PartialEq for HandStack {
    fn eq(&self, other: &Self) -> bool {
        self.role == other.role && self.slot == other.slot && self.n == other.n
    }
}

impl Eq for HandStack {}

/// What the hand holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hand {
    /// The item in the hand, its name and quality (None: empty).
    pub item: Option<ItemId>,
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
    /// Quickbar key `key` (1-10) on page `page` (1-10) of `bar` (100 slots): the slot's item, or an
    /// empty hand when the slot is empty, missing or holds the item already in the hand (the same quality
    /// too). A new item starts unflipped; the direction is kept. The item remembers its slot.
    pub fn quickbar(&mut self, key: u8, page: u32, bar: &[Option<ItemId>]) {
        let index = (page.clamp(1, 10) - 1) as usize * 10 + (key.clamp(1, 10) - 1) as usize;
        match bar.get(index) {
            Some(Some(item)) if self.item.as_ref() != Some(item) => {
                self.item = Some(item.clone());
                self.mirror = false;
                self.from_slot = Some(index as u32 + 1);
                self.stack = None;
            }
            _ => self.clear(),
        }
    }

    /// Pipette: the first of `db.placed_by[entity]` the slots hold any of in `quality` (None: normal), facing
    /// `dir`. The item takes that quality, as the game's pipette does. It keeps the entity's flip (`mirror`)
    /// where the entity mirrors, else it is unflipped. Refused (the hand unchanged) when the slots hold none of
    /// them in that quality, as the game refuses it, or when no item builds it.
    pub fn pipette(
        &mut self,
        entity: &str,
        quality: Option<&str>,
        dir: u8,
        mirror: bool,
        db: &BuildDb,
        slots: &[Slot],
    ) -> Pipette {
        let Some(first) = db.placed_by.get(entity).and_then(|items| items.first()) else {
            return Pipette::NothingBuildsIt;
        };
        let quality = quality.unwrap_or("normal");
        let items = &db.placed_by[entity];
        let Some(item) = items.iter().map(|name| ItemId::new(name, quality)).find(|item| count(slots, item) > 0) else {
            return Pipette::NoneHeld(ItemId::new(first, quality));
        };
        self.item = Some(item);
        self.dir = dir;
        self.mirror = mirror && db.entities.get(entity).is_some_and(|p| p.mirrors);
        self.from_slot = None;
        self.stack = None;
        Pipette::Took
    }

    /// Takes `item` (None empties the hand) from quickbar slot `from` (1 to 100), or from nowhere. A new item
    /// starts unflipped; the same item keeps its flip, and the direction is kept.
    pub fn take(&mut self, item: Option<ItemId>, from: Option<u32>) {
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
        let item = self.item.as_ref()?;
        let index = main.iter().position(|slot| matches!(slot, Some((name, n)) if name == item && *n > 0))?;
        let n = main[index].as_ref().map_or(0, |(_, n)| *n);
        Some(HandStack::new(Role::Main, index as u32 + 1, n))
    }

    /// Holds `item` taken from a slot of the character window: `stack` is where it came from and how much of it.
    /// Taking it forgets the quickbar slot it came from, as any take does.
    pub fn hold(&mut self, item: ItemId, stack: HandStack) {
        self.take(Some(item), None);
        self.stack = Some(stack);
    }

    /// While the window is open, a hand without a stack takes the one the window shows (the first main slot with
    /// its item, all of it). Nothing for an item the character has none of.
    pub fn fix_stack(&mut self, main: &[Slot]) {
        if self.stack.is_none() {
            self.stack = self.shown_stack(main);
            self.remember_counts(main, &[]);
        }
    }

    /// The window stack after a fast transfer: `left` of `item` remain of it, as the bridge says.
    pub fn left_by_drag(&mut self, item: &ItemId, left: u32) {
        if self.item.as_ref() == Some(item)
            && let Some(stack) = self.stack.as_mut()
        {
            stack.n = left;
        }
    }

    /// Forgets the counts the stack remembers, so that the next `slots` takes them anew and counts no use: after a
    /// fast transfer's answer, whose items the slots may still show.
    pub fn forget_counts(&mut self) {
        if let Some(stack) = self.stack.as_mut() {
            (stack.held, stack.total) = (0, 0);
        }
    }

    /// Takes the counts the stack's slot and its item's total have now, as the stack's `held` and `total`. Called
    /// wherever the hand's stack is set from the inventory as it is: a click's take, and a client's own move (so that
    /// its falls are not counted as use).
    pub fn remember_counts(&mut self, main: &[Slot], trash: &[Slot]) {
        self.remember_slots(&Slots { main, trash, chest: &[], machine: false });
    }

    /// As `remember_counts`, with the open chest's slots too.
    pub fn remember_slots(&mut self, slots: &Slots) {
        let (Some(stack), Some(item)) = (self.stack, self.item.clone()) else { return };
        let own = slots.get(stack.role);
        self.stack = Some(HandStack { held: count_at(own, stack.slot, &item), total: count(own, &item), ..stack });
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
        let step = db.item_entity(item.name()).map_or(0, |(_, proto)| proto.rotation);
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
        let Some((_, proto)) = db.item_entity(item.name()) else { return true };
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
    /// Refused: the inventory holds none of the items that build it, in its quality (the first of them named).
    NoneHeld(ItemId),
    /// Refused: no item builds it (a tree, ore...).
    NothingBuildsIt,
}

/// How many of `item` the slots hold.
pub fn count(slots: &[Slot], item: &ItemId) -> u32 {
    slots.iter().flatten().filter(|(name, _)| name == item).map(|(_, n)| *n).sum()
}

/// The first slot (1-based) holding `item`: the stack the hand takes from (the build's `hs`).
pub fn held_slot(slots: &[Slot], item: &ItemId) -> Option<u32> {
    slots.iter().position(|slot| matches!(slot, Some((name, _)) if name == item)).map(|i| i as u32 + 1)
}

/// How many of `item` the slot `slot` (1-based) of `slots` holds: 0 when it holds another item, or there is no slot.
fn count_at(slots: &[Slot], slot: u32, item: &ItemId) -> u32 {
    slot.checked_sub(1)
        .and_then(|i| slots.get(i as usize))
        .and_then(Option::as_ref)
        .filter(|(name, _)| name == item)
        .map_or(0, |(_, n)| *n)
}

/// The main inventory slot (1-based) a build or drop of the item `item` takes from (the `hs` of the command). When
/// `item` is the hand's, the window stack's slot counts, as long as that slot still holds the item; else the first
/// slot holding `item`.
pub fn slot_of(hand: &Hand, slots: &[Slot], item: &ItemId) -> Option<u32> {
    match hand.stack {
        // A chest's stack names no main slot: the build takes the item from where the bridge finds it.
        Some(stack) if hand.item.as_ref() == Some(item) && stack.role == Role::Chest => None,
        Some(stack)
            if hand.item.as_ref() == Some(item)
                && stack.role == Role::Main
                && count_at(slots, stack.slot, item) > 0 =>
        {
            Some(stack.slot)
        }
        _ => held_slot(slots, item),
    }
}

/// The main inventory slot (1-based) of a planner item the hand holds, for a planner from a slot (see `slot_of`). Only a
/// stack taken from the main inventory has one: a planner from trash or a chest is held as a plain item, so None, even
/// when the main inventory holds the same item too.
pub fn planner_main_slot(hand: &Hand, slots: &[Slot], item: &ItemId) -> Option<u32> {
    match hand.stack {
        Some(stack) if stack.role != Role::Main => None,
        _ => slot_of(hand, slots, item),
    }
}

/// The slot the blueprint, planner or book of main slot `slot` is in after the inventory was sorted: its number in
/// `before` looked up in `after` (both (slot, number)). None when it has no number, is gone or stayed.
pub fn sorted_slot(slot: u32, before: &[(u32, u64)], after: &[(u32, u64)]) -> Option<u32> {
    let (_, number) = before.iter().find(|(s, _)| *s == slot)?;
    after.iter().find(|(_, n)| n == number).map(|(s, _)| *s).filter(|now| *now != slot)
}

/// The slot a command names for `item` (see `slot_of`), or 0 for a normal item with none: the bridge then finds it by
/// name. None for another quality with no slot, as the bridge can't find that one: the command is not sent.
pub fn command_slot(hand: &Hand, slots: &[Slot], item: &ItemId) -> Option<u32> {
    slot_of(hand, slots, item).or_else(|| item.is_normal().then_some(0))
}

/// The main slot (1-based) a chest stack goes to when the chest window closes with it in the hand: the first empty
/// slot that has no filter, or whose filter is the hand's item. None when there is none.
pub fn home_slot(hand: &Hand, main: &[Slot], filters: &[(u32, ItemId)]) -> Option<u32> {
    let item = hand.item.as_ref()?;
    (1..=main.len() as u32).find(|&slot| {
        let filter = filters.iter().find(|(s, _)| *s == slot).map(|(_, name)| name);
        slot_empty(main, slot) && filter.is_none_or(|name| name == item)
    })
}

/// What closing the chest window does with the hand (see `chest_home`).
#[derive(Debug)]
pub struct HomePlan {
    /// The `move` that puts a chest stack in the character's inventory, when one is sent.
    pub send: Option<Command>,
    /// The hand after the close, as far as it is known now.
    pub hand: Hand,
    /// A wait for the character's slots that the hand takes over, when one is still needed.
    pub pending: Option<Pending>,
}

/// What closing the chest window does with the hand, given the click waiting for the bridge (`waiting`, whose `after`
/// is the hand the click leaves). A chest stack goes to its home slot (`home_slot`), with a `move` of its own count,
/// and the hand holds it there once the slots show it; without a home it empties. A waiting click that needs the slots
/// keeps waiting for them, with the hand it leaves; one that didn't touch the character's slots, or whose slots have come
/// already, gives its hand at once.
pub fn chest_home(
    waiting: Option<&Pending>,
    hand: &Hand,
    main: &[Slot],
    filters: &[(u32, ItemId)],
    unit: u64,
    now: Instant,
) -> HomePlan {
    let base = waiting.map_or_else(|| hand.clone(), |p| p.after.clone());
    if let (Some(stack), Some(item)) = (base.stack.filter(|s| s.role == Role::Chest), base.item.clone()) {
        let mut gone = hand.clone();
        gone.clear();
        let Some(target) = home_slot(&base, main, filters) else {
            return HomePlan { send: None, hand: gone, pending: None };
        };
        let mut landed = gone.clone();
        landed.hold(item, HandStack::new(Role::Main, target, stack.n));
        let send = Command::Move {
            from: Role::Chest,
            fi: stack.slot,
            to: Role::Main,
            ti: target,
            n: stack.n,
            unit: Some(unit),
        };
        return HomePlan { send: Some(send), hand: gone, pending: Some(Pending::new(landed, now, true, None)) };
    }
    match waiting {
        Some(p) if p.need_slots && !p.slots_came => HomePlan {
            send: None,
            hand: hand.clone(),
            pending: Some(Pending::new(p.after.clone(), p.since, true, None)),
        },
        Some(p) => HomePlan { send: None, hand: p.after.clone(), pending: None },
        None => HomePlan { send: None, hand: hand.clone(), pending: None },
    }
}

/// Whether the slot `slot` (1-based) of `slots` is empty (or there is no such slot).
fn slot_empty(slots: &[Slot], slot: u32) -> bool {
    entry(slots, slot).is_none_or(Option::is_none)
}

/// The count a fast drag from the window stack starts with: the stack's `n`, as far as its slot (`in_slot`) still has it.
pub fn window_drag_count(stack: &HandStack, in_slot: u32) -> u32 {
    stack.n.min(in_slot)
}

/// How long a click's command may wait for the bridge's `slots` before the hand stays as it was.
pub const PENDING_WAIT: Duration = Duration::from_secs(1);

/// A hand change waiting for the bridge: the hand as the click leaves it, and when its command was sent. A click with
/// a part in the character's slots needs their `slots` (`need_slots`); one with a part in the open chest needs the
/// chest's list to change from `chest_before` (the list when it was sent: a `gui` sent before the bridge saw the
/// click has it unchanged). The hand takes `after` once every answer it needs has come (see `answered`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub after: Hand,
    pub since: Instant,
    pub need_slots: bool,
    pub chest_before: Option<Vec<Slot>>,
    /// The chest slot (1-based) the command names, when it is a move: only its change answers the wait. None (a
    /// transfer, which may change any slot): any change of the list does.
    pub chest_slot: Option<u32>,
    /// The item the named chest slot must hold for the list to answer (a module put of the hand's item). None: any
    /// change of the named slot answers.
    pub want_item: Option<ItemId>,
    slots_came: bool,
    chest_came: bool,
}

impl Pending {
    /// A wait for `after`, from a command sent at `since`, that needs the slots when `need_slots` and the chest's list
    /// to change when `chest_before` is Some.
    pub fn new(after: Hand, since: Instant, need_slots: bool, chest_before: Option<Vec<Slot>>) -> Self {
        Self {
            after,
            since,
            need_slots,
            chest_before,
            chest_slot: None,
            want_item: None,
            slots_came: false,
            chest_came: false,
        }
    }

    /// The same wait, naming the chest slot `slot` of the command (see `chest_slot`).
    pub fn naming(mut self, slot: Option<u32>) -> Self {
        self.chest_slot = slot;
        self
    }

    /// The same wait, where the list answers only once the named slot holds `item` (see `want_item`).
    pub fn wanting(mut self, item: Option<ItemId>) -> Self {
        self.want_item = item;
        self
    }

    /// Whether every answer the wait needs has come.
    fn met(&self) -> bool {
        (!self.need_slots || self.slots_came) && (self.chest_before.is_none() || self.chest_came)
    }
}

/// Whether the chest's list `now` differs from `before` in the slot `slot` (1-based) when one is named, else anywhere.
fn changed(before: &[Slot], now: &[Slot], slot: Option<u32>) -> bool {
    match slot {
        Some(slot) => entry(before, slot) != entry(now, slot),
        None => before != now,
    }
}

/// What the bridge sent that a waiting click may need.
#[derive(Debug, Clone, Copy)]
pub enum Answer<'a> {
    /// The character's slots (a `slots` message).
    Slots,
    /// The open chest's list, as its `gui` has it now.
    Chest(&'a [Slot]),
}

/// The slot `slot` (1-based) of `slots`, when there is such a slot.
fn entry(slots: &[Slot], slot: u32) -> Option<&Slot> {
    slot.checked_sub(1).and_then(|i| slots.get(i as usize))
}

/// How many of the hand's items the stack used up since the slots it remembers: the smaller of the fall of its slot's
/// count and the fall of the item's total in its role, when both fell. The stack's own slot must still hold the item,
/// or be empty now: a stack that a re-sort moved is no use. None otherwise.
fn used_since(stack: HandStack, own: &[Slot], item: &ItemId) -> Option<u32> {
    let kept = match entry(own, stack.slot)? {
        None => true,
        Some((name, _)) => name == item,
    };
    let held_now = count_at(own, stack.slot, item);
    let total_now = count(own, item);
    let fell_slot = stack.held.checked_sub(held_now).filter(|f| *f > 0)?;
    let fell_total = stack.total.checked_sub(total_now).filter(|f| *f > 0)?;
    kept.then_some(fell_slot.min(fell_total))
}

/// The first main slot with `item`, the whole of its count: the stack the hand refills with.
fn first_whole(main: &[Slot], item: &ItemId) -> Option<HandStack> {
    main.iter().enumerate().find_map(|(i, slot)| match slot {
        Some((name, c)) if name == item && *c > 0 => Some(HandStack::new(Role::Main, i as u32 + 1, *c)),
        _ => None,
    })
}

/// The finding rule: the window stack follows its item when the slots change. A use (`used_since`) takes its fall off
/// `n`; at 0 the hand refills with the first main slot's whole stack, or empties when there is none. Else the stack
/// stays when its own slot still holds at least `n` of the item; else the first slot of its role with the item and at
/// least `n`; else the first with the item, with `n` cut to its count; else the same in the other role; else the hand
/// empties. The counts seen are taken again afterwards.
#[cfg(test)]
fn settle(hand: &mut Hand, main: &[Slot], trash: &[Slot]) {
    settle_slots(hand, &Slots { main, trash, chest: &[], machine: false });
}

/// The finding rule over `slots` (see `settle`). A chest's stack has no use: machines use a chest's items, not the
/// hand's, so only the character's stacks count their falls.
fn settle_slots(hand: &mut Hand, slots: &Slots) {
    let Some(stack) = hand.stack else { return };
    let Some(item) = hand.item.clone() else {
        hand.stack = None;
        return;
    };
    if stack.role == Role::Chest && slots.machine {
        // A machine's slot changes by itself: the stack stays on its own slot with what is there, or the hand empties.
        let held = count_at(slots.chest, stack.slot, &item);
        match held {
            0 => hand.clear(),
            _ => hand.stack = Some(HandStack { n: stack.n.min(held), ..stack }),
        }
        hand.remember_slots(slots);
        return;
    }
    let main = slots.main;
    let own = slots.get(stack.role);
    let other = slots.get(other_role(stack.role));
    let used = if stack.role == Role::Chest { None } else { used_since(stack, own, &item) };
    let n = used.map_or(stack.n, |fell| stack.n.saturating_sub(fell));
    let held_here = count_at(own, stack.slot, &item);
    let found = if used.is_some() && n == 0 {
        first_whole(main, &item)
    } else if held_here > 0 && held_here >= n {
        Some(HandStack { n, ..stack })
    } else {
        let first = |slots: &[Slot], role: Role, full: bool| -> Option<HandStack> {
            slots.iter().enumerate().find_map(|(i, slot)| match slot {
                Some((name, c)) if name == &item && *c > 0 && (!full || *c >= n) => {
                    Some(HandStack::new(role, i as u32 + 1, if full { n } else { n.min(*c) }))
                }
                _ => None,
            })
        };
        let roles = [(stack.role, own), (other_role(stack.role), other)];
        roles
            .iter()
            .find_map(|(role, slots)| first(slots, *role, true))
            .or_else(|| roles.iter().find_map(|(role, slots)| first(slots, *role, false)))
    };
    match found {
        Some(stack) => hand.stack = Some(stack),
        None => hand.clear(),
    }
    hand.remember_slots(slots);
}

/// The other inventory role.
fn other_role(role: Role) -> Role {
    match role {
        Role::Main => Role::Trash,
        Role::Trash
        | Role::Chest
        | Role::VehicleTrash
        | Role::Input
        | Role::Output
        | Role::Fuel
        | Role::Burnt
        | Role::Modules
        | Role::TurretAmmo
        | Role::CarAmmo
        | Role::Trunk => Role::Main,
    }
}

/// Applies a waiting hand when the bridge's `slots` come at `now`: the hand's item, stack and quickbar slot become what
/// the click left, if it came within `PENDING_WAIT` (later, the hand stays as it was). Its direction and flip are the
/// hand's own and stay. The counts are then taken again, as the click's move is the client's own, not a use; then the
/// finding rule.
#[cfg(test)]
fn slots_arrived(hand: &mut Hand, pending: &mut Option<Pending>, main: &[Slot], trash: &[Slot], now: Instant) {
    answered(hand, pending, &Slots { main, trash, chest: &[], machine: false }, Answer::Slots, now);
}

/// Lets a `slots` or a chest `gui` (`answer`) that came at `now` settle the hand, with the slots as they now are. A
/// waiting click takes what it left once every answer it needs has come within `PENDING_WAIT`; until then nothing
/// settles, and a wait that has run out is dropped. Without a waiting click the window stack settles (see `settle`).
pub fn answered(hand: &mut Hand, pending: &mut Option<Pending>, slots: &Slots, answer: Answer, now: Instant) {
    if let Some(p) = pending.as_mut()
        && now.saturating_duration_since(p.since) <= PENDING_WAIT
    {
        match answer {
            Answer::Slots => p.slots_came = true,
            Answer::Chest(list) => {
                let holds = |list: &[Slot]| {
                    p.want_item.as_ref().is_none_or(|want| {
                        entry(list, p.chest_slot.unwrap_or(0))
                            .is_some_and(|s| s.as_ref().is_some_and(|(n, _)| n == want))
                    })
                };
                if p.chest_before.as_deref().is_some_and(|before| changed(before, list, p.chest_slot)) && holds(list) {
                    p.chest_came = true;
                }
            }
        }
        if !p.met() {
            return;
        }
        let after = p.after.clone();
        *pending = None;
        hand.item = after.item;
        hand.stack = after.stack;
        hand.from_slot = after.from_slot;
        if hand.item.is_none() {
            hand.mirror = false;
        }
        hand.remember_slots(slots);
    } else {
        *pending = None;
    }
    settle_slots(hand, slots);
}

/// Drops a waiting hand when no `slots` came within `PENDING_WAIT` of its command: the hand stays as it was.
pub fn expire_pending(pending: &mut Option<Pending>, now: Instant) {
    if pending.as_ref().is_some_and(|p| now.saturating_duration_since(p.since) > PENDING_WAIT) {
        *pending = None;
    }
}

/// Drops a waiting hand because the player changed the hand another way (a number key, a bar click, Q or the
/// pipette). Its `after` is then older than the hand, so the `slots` that come later must not put it back.
pub fn cancel_pending(pending: &mut Option<Pending>) {
    *pending = None;
}

/// The `fst` answer that the stack has all gone in (see `Game::apply_fast_left`): the hand keeps its item but forgets
/// the window stack it named, so that it refills from the first main slot with the item (see `slot_of`). `seen` is
/// set to the item's count in `main` as they are now (at least 1), so that `ran_out_step` sees the count fall to 0
/// once the slots show it, even when they come in the same update.
pub fn fast_emptied(hand: &mut Hand, seen: &mut Option<(ItemId, u32)>, main: &[Slot]) {
    hand.stack = None;
    *seen = hand.item.clone().map(|item| {
        let n = count(main, &item).max(1);
        (item, n)
    });
}

/// The hand after a page went out of main slot `slot` into a book (`BookPut` from a slot): the hand holds what the slot
/// holds then, as its stack of that slot, when it is a planner (`is_planner`); else it is empty. The stack names its
/// slot, so that `settle` takes nothing from another slot that holds the same item.
pub fn hold_slot(hand: &mut Hand, main: &[Slot], slot: u32, is_planner: impl Fn(&ItemId) -> bool) {
    let held = slot
        .checked_sub(1)
        .and_then(|i| main.get(i as usize))
        .and_then(Option::as_ref)
        .filter(|(item, n)| *n > 0 && is_planner(item))
        .cloned();
    match held {
        Some((item, n)) => {
            let stack = HandStack {
                held: count_at(main, slot, &item),
                total: count(main, &item),
                ..HandStack::new(Role::Main, slot, n)
            };
            hand.item = Some(item);
            hand.stack = Some(stack);
        }
        None => hand.clear(),
    }
}

/// Whether the hand's item has just run out, and the step that looks for it (see `Game::hand_ran_out`). A stack the
/// window took is settled by its slots (`settle_slots`) instead. Else the hand's item and its count in `main` are
/// compared with `seen`, which is then set to them; the hand empties when the count fell from some to none.
pub fn ran_out_step(hand: &mut Hand, seen: &mut Option<(ItemId, u32)>, main: &[Slot]) -> bool {
    if hand.stack.is_some() {
        *seen = None;
        return false;
    }
    let now = hand.item.as_ref().map(|item| (item.clone(), count(main, item)));
    let before = std::mem::replace(seen, now.clone());
    let ran_out = ran_out(before.as_ref(), now.as_ref());
    if ran_out {
        hand.clear();
        *seen = None;
    }
    ran_out
}

/// Whether the hand's item ran out between two looks (item and inventory count): the same item, some
/// before and none now.
fn ran_out(before: Option<&(ItemId, u32)>, now: Option<&(ItemId, u32)>) -> bool {
    matches!((before, now), (Some((a, n)), Some((b, 0))) if a == b && *n > 0)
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

    use unleashed_protocol::ItemId;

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
            two_directions: chiral_half,
            related_underground: None,
            max_distance: 0,
            quality_mark: 1.0,
            player_made: false,
            minable: false,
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
        Some((ItemId::normal(name), n))
    }

    #[test]
    fn a_held_planner_is_found_again_when_the_inventory_is_sorted() {
        let before = [(1, 50), (3, 77)];
        assert_eq!(sorted_slot(3, &before, &[(1, 50), (3, 60), (4, 77)]), Some(4));
        assert_eq!(sorted_slot(3, &before, &[(1, 50), (3, 77)]), None, "it stayed");
        assert_eq!(sorted_slot(3, &before, &[(1, 50)]), None, "it is gone");
        assert_eq!(sorted_slot(2, &before, &[(2, 50)]), None, "an item without a number");
    }

    #[test]
    fn an_item_remembers_its_quickbar_slot_until_it_is_taken_another_way() {
        let bar: Vec<Option<ItemId>> = (0..100).map(|i| (i == 12).then(|| ItemId::normal("belt"))).collect();
        let mut hand = Hand::default();
        // Slot 13 is key 3 of page 2.
        hand.quickbar(3, 2, &bar);
        assert_eq!((hand.item.as_ref().map(ItemId::name), hand.from_slot), (Some("belt"), Some(13)));
        hand.take(Some(ItemId::normal("belt")), None);
        assert_eq!(hand.from_slot, None, "a take with no slot (Q) forgets it");
        hand.clear();
        hand.quickbar(3, 2, &bar);
        hand.clear();
        assert_eq!(hand.from_slot, None, "clearing forgets it");
        hand.quickbar(3, 2, &bar);
        hand.take(Some(ItemId::normal("belt")), Some(13));
        assert_eq!(hand.from_slot, Some(13), "a take from a slot keeps it");
    }

    #[test]
    fn quickbar_picks_clears_and_keeps_direction() {
        let mut bar = vec![None; 100];
        bar[12] = Some(ItemId::normal("belt-item"));
        let mut hand = Hand { dir: 8, mirror: true, ..Hand::default() };

        hand.quickbar(3, 2, &bar);
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("belt-item"));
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
        let mut hand = Hand { item: Some(ItemId::normal("belt-item")), ..Hand::default() };
        assert!(hand.rotate(false, &db));
        assert_eq!(hand.dir, 4);

        let mut hand = Hand { item: Some(ItemId::normal("belt-item")), ..Hand::default() };
        assert!(hand.rotate(true, &db));
        assert_eq!(hand.dir, 12);

        let mut hand = Hand { item: Some(ItemId::normal("chest-item")), ..Hand::default() };
        assert!(hand.rotate(false, &db));
        assert_eq!(hand.dir, 0, "an entity that doesn't rotate keeps its direction");

        let mut hand = Hand::default();
        assert!(!hand.rotate(false, &db), "an empty hand doesn't rotate");
    }

    /// One flip of `item` facing `dir` from an unflipped hand: (direction, mirror) after it.
    fn after_flip(item: &str, dir: u8, vertical: bool) -> (u8, bool) {
        let db = db();
        let mut hand = Hand { item: Some(ItemId::normal(item)), dir, mirror: false, from_slot: None, stack: None };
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
        let mut hand =
            Hand { item: Some(ItemId::normal("chem-item")), dir: 4, mirror: false, from_slot: None, stack: None };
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
        let mut hand =
            Hand { item: Some(ItemId::normal("iron-plate")), dir: 4, mirror: false, from_slot: None, stack: None };
        assert!(hand.flip(true, &db), "any item in the hand counts");
        assert_eq!(
            hand,
            Hand { item: Some(ItemId::normal("iron-plate")), dir: 4, mirror: false, from_slot: None, stack: None }
        );
    }

    /// A slot of `n` of the item `name` in `quality`.
    fn quality_slot(name: &str, quality: &str, n: u32) -> Slot {
        Some((ItemId::new(name, quality), n))
    }

    #[test]
    fn pipette_takes_a_held_item_and_refuses_otherwise() {
        let db = db();
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("belt", None, 8, false, &db, &[None, slot("belt-item", 5)]), Pipette::Took);
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("belt-item"));
        assert_eq!(hand.dir, 8);
        assert!(!hand.mirror);

        // None in the inventory: refused, the hand as it was.
        let mut hand = Hand { item: Some(ItemId::normal("x")), dir: 2, mirror: true, from_slot: None, stack: None };
        assert_eq!(hand.pipette("belt", None, 8, false, &db, &[]), Pipette::NoneHeld(ItemId::normal("belt-a")));
        assert_eq!(hand, Hand { item: Some(ItemId::normal("x")), dir: 2, mirror: true, from_slot: None, stack: None });

        let mut hand = Hand { item: Some(ItemId::normal("x")), dir: 2, mirror: true, from_slot: None, stack: None };
        assert_eq!(hand.pipette("tree", None, 8, false, &db, &[]), Pipette::NothingBuildsIt);
        assert_eq!(hand, Hand { item: Some(ItemId::normal("x")), dir: 2, mirror: true, from_slot: None, stack: None });
    }

    #[test]
    fn pipette_takes_the_building_quality_only() {
        let db = db();
        let rare_belt = [quality_slot("belt-item", "rare", 3), slot("belt-item", 9)];
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("belt", Some("rare"), 4, false, &db, &rare_belt), Pipette::Took);
        assert_eq!(hand.item, Some(ItemId::new("belt-item", "rare")), "the item takes the building's quality");

        // A normal belt takes the normal item, even with rare ones in the inventory.
        assert_eq!(hand.pipette("belt", None, 4, false, &db, &rare_belt), Pipette::Took);
        assert_eq!(hand.item, Some(ItemId::normal("belt-item")));

        // Only normal ones held: a rare belt is refused, the hand unchanged, the log names the rare item.
        let normal_only = [slot("belt-item", 9)];
        let mut hand = Hand { item: Some(ItemId::normal("x")), dir: 2, mirror: false, from_slot: None, stack: None };
        assert_eq!(
            hand.pipette("belt", Some("rare"), 4, false, &db, &normal_only),
            Pipette::NoneHeld(ItemId::new("belt-a", "rare"))
        );
        assert_eq!(hand.item, Some(ItemId::normal("x")));

        // "normal" is the game's own name for it.
        assert_eq!(hand.pipette("belt", Some("normal"), 4, false, &db, &normal_only), Pipette::Took);
    }

    #[test]
    fn pipette_keeps_the_flip_of_a_mirroring_entity_only() {
        let db = db();
        let chem = [slot("chem-item", 1)];
        let mut hand = Hand::default();
        assert_eq!(hand.pipette("chem", None, 4, true, &db, &chem), Pipette::Took);
        assert_eq!((hand.dir, hand.mirror), (4, true), "a mirrored chemical plant is pipetted mirrored");
        assert_eq!(hand.pipette("chem", None, 4, false, &db, &chem), Pipette::Took);
        assert!(!hand.mirror, "an unflipped one is not");
        let belt = [slot("belt-item", 1)];
        assert_eq!(hand.pipette("belt", None, 8, true, &db, &belt), Pipette::Took);
        assert!(!hand.mirror, "a belt never mirrors");
    }

    #[test]
    fn counts_and_finds_stacks() {
        let slots = [slot("a", 5), None, slot("a", 7)];
        assert_eq!(count(&slots, &ItemId::normal("a")), 12);
        assert_eq!(held_slot(&slots, &ItemId::normal("a")), Some(1));
        assert_eq!(count(&slots, &ItemId::normal("b")), 0);
        assert_eq!(held_slot(&slots, &ItemId::normal("b")), None);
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
        let mut hand = Hand { item: Some(ItemId::normal("p")), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&pump, 0);
        assert_eq!(hand.dir, 0);
    }

    #[test]
    fn a_pump_that_did_not_turn_keeps_its_facing() {
        let pump = BuildProto { kind: "offshore-pump".into(), ..proto(4, false, false) };
        let mut hand = Hand { item: Some(ItemId::normal("p")), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&pump, 4);
        assert_eq!(hand.dir, 4);
    }

    #[test]
    fn other_entities_do_not_keep_a_fitted_facing() {
        let mut hand = Hand { item: Some(ItemId::normal("p")), dir: 4, mirror: false, from_slot: None, stack: None };
        hand.keep_fitted(&proto(4, false, false), 0);
        assert_eq!(hand.dir, 4);
    }

    #[test]
    fn the_shown_stack_is_the_first_slot_with_the_item_and_its_whole_count() {
        let main: Vec<Slot> =
            vec![None, Some((ItemId::normal("iron-plate"), 30)), Some((ItemId::normal("iron-plate"), 50))];
        let mut hand = Hand { item: Some(ItemId::normal("iron-plate")), ..Hand::default() };
        assert_eq!(hand.shown_stack(&main), Some(HandStack::new(Role::Main, 2, 30)));
        hand.stack = Some(HandStack::new(Role::Main, 3, 7));
        assert_eq!(hand.shown_stack(&main), Some(HandStack::new(Role::Main, 3, 7)), "a set stack is kept");
        hand.item = Some(ItemId::normal("copper-plate"));
        hand.stack = None;
        assert_eq!(hand.shown_stack(&main), None, "an item the character has none of");
        hand.item = None;
        assert_eq!(hand.shown_stack(&main), None, "an empty hand");
    }

    #[test]
    fn taking_from_anywhere_else_forgets_the_window_stack() {
        let mut hand = Hand {
            item: Some(ItemId::normal("iron-plate")),
            stack: Some(HandStack::new(Role::Trash, 1, 5)),
            ..Hand::default()
        };
        hand.take(Some(ItemId::normal("stone")), None);
        assert_eq!(hand.stack, None);
        hand.stack = Some(HandStack::new(Role::Main, 4, 1));
        hand.clear();
        assert_eq!(hand.stack, None);
    }

    #[test]
    fn a_planner_from_trash_has_no_main_slot_even_when_the_main_inventory_holds_one() {
        let main = [slot("blueprint", 1)];
        let item = ItemId::normal("blueprint");
        let from_trash =
            Hand { item: Some(item.clone()), stack: Some(HandStack::new(Role::Trash, 1, 1)), ..Hand::default() };
        assert_eq!(planner_main_slot(&from_trash, &main, &item), None, "held as a plain item");
        let from_main =
            Hand { item: Some(item.clone()), stack: Some(HandStack::new(Role::Main, 1, 1)), ..Hand::default() };
        assert_eq!(planner_main_slot(&from_main, &main, &item), Some(1));
    }

    fn held(item: &str, slot: u32, n: u32) -> Hand {
        Hand { item: Some(ItemId::normal(item)), stack: Some(HandStack::new(Role::Main, slot, n)), ..Hand::default() }
    }

    #[test]
    fn the_stack_stays_while_its_slot_still_holds_its_count() {
        let main = [slot("a", 30), slot("b", 4), slot("a", 9)];
        let mut hand = held("a", 1, 12);
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, 12)), "30 in the slot: 12 still held");
        // The part held of a slot shows the same after it grows.
        let mut hand = held("a", 3, 9);
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 3, 9)));
    }

    #[test]
    fn a_sorted_stack_follows_its_item_to_the_first_slot_with_enough() {
        // The game re-sorted: the plates moved on, and slot 2 holds only 3 of them now.
        let main = [slot("b", 4), slot("a", 3), slot("a", 30)];
        let mut hand = held("a", 2, 7);
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 3, 7)), "slot 2 has only 3: the first with 7");
        let mut hand = held("a", 1, 7);
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 3, 7)), "slot 1 holds belts now");
    }

    #[test]
    fn a_stack_too_big_for_every_slot_is_cut_to_the_first_slot_s_count() {
        let main = [slot("a", 10), None, slot("a", 5)];
        let mut hand = held("a", 3, 40);
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, 10)));
    }

    #[test]
    fn a_stack_looks_in_the_other_role_before_the_hand_empties() {
        // The trash slot is gone, the item is in the main inventory.
        let main = [None, slot("a", 3)];
        let mut hand =
            Hand { item: Some(ItemId::normal("a")), stack: Some(HandStack::new(Role::Trash, 1, 5)), ..Hand::default() };
        settle(&mut hand, &main, &[None]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 3)));
        // Nothing holds the item any more: the hand empties.
        let mut hand = held("a", 1, 5);
        settle(&mut hand, &[None], &[]);
        assert_eq!(hand.item, None);
        assert_eq!(hand.stack, None);
    }

    #[test]
    fn settling_without_a_stack_changes_nothing() {
        let mut hand = Hand { item: Some(ItemId::normal("a")), ..Hand::default() };
        settle(&mut hand, &[slot("a", 5)], &[]);
        assert_eq!(hand, Hand { item: Some(ItemId::normal("a")), ..Hand::default() });
    }

    #[test]
    fn the_hand_s_slot_is_the_window_stack_s_while_it_holds_the_item() {
        let main = [slot("b", 1), slot("a", 4), slot("a", 9)];
        let hand = held("a", 3, 9);
        assert_eq!(slot_of(&hand, &main, &ItemId::normal("a")), Some(3), "the stack's slot holds the item");
        let gone = held("a", 1, 9);
        assert_eq!(
            slot_of(&gone, &main, &ItemId::normal("a")),
            Some(2),
            "its slot holds another item: the first with the item"
        );
        assert_eq!(slot_of(&hand, &main, &ItemId::normal("b")), Some(1), "another item: the first slot with it");
        let no_stack = Hand { item: Some(ItemId::normal("a")), ..Hand::default() };
        assert_eq!(slot_of(&no_stack, &main, &ItemId::normal("a")), Some(2));
    }

    #[test]
    fn holding_from_the_window_forgets_the_quickbar_slot() {
        let mut hand = Hand { item: Some(ItemId::normal("a")), from_slot: Some(4), ..Hand::default() };
        hand.hold(ItemId::normal("a"), HandStack::new(Role::Main, 2, 6));
        assert_eq!(hand.from_slot, None);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 6)));
    }

    #[test]
    fn fixing_the_stack_takes_the_first_main_slot_of_the_item_only_when_there_is_one() {
        let main = [None, slot("a", 12), slot("a", 3)];
        let mut hand = Hand { item: Some(ItemId::normal("a")), ..Hand::default() };
        hand.fix_stack(&main);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 12)));
        let mut hand = Hand { item: Some(ItemId::normal("z")), ..Hand::default() };
        hand.fix_stack(&main);
        assert_eq!(hand.stack, None, "an item the character has none of stays without a stack");
    }

    #[test]
    fn a_waiting_hand_is_applied_by_slots_that_come_in_time() {
        let t0 = Instant::now();
        let mut hand = held("a", 1, 5);
        let mut pending = Some(Pending::new(Hand::default(), t0, true, None));
        // The click left the hand empty: the slots that come in time make it so.
        slots_arrived(&mut hand, &mut pending, &[slot("a", 5)], &[], t0 + Duration::from_millis(200));
        assert_eq!(pending, None);
        assert_eq!(hand, Hand::default(), "the click's hand, then the finding rule has nothing to do");
    }

    #[test]
    fn a_chest_stack_has_no_use_so_it_finds_the_character_in_full() {
        // The chest's 4 fell to 2 (a machine used them). A character's stack would count that fall as a use and keep 2
        // in the chest; a chest's stack has no use, so it looks for 4 in the character's slots and finds them.
        let chest = [slot("a", 2)];
        let main = [slot("a", 10)];
        let mut hand =
            Hand { item: Some(ItemId::normal("a")), stack: Some(HandStack::new(Role::Chest, 1, 4)), ..Hand::default() };
        settle_slots(&mut hand, &Slots { main: &main, trash: &[], chest: &chest, machine: false });
        assert_eq!(hand.stack.map(|s| (s.role, s.slot, s.n)), Some((Role::Main, 1, 4)));
    }

    #[test]
    fn a_click_into_the_chest_waits_for_the_slots_and_the_chests_list_whichever_comes_first() {
        let t0 = Instant::now();
        let after =
            Hand { item: Some(ItemId::normal("a")), stack: Some(HandStack::new(Role::Chest, 1, 4)), ..Hand::default() };
        let before = [slot("a", 4)];
        let changed = [slot("a", 2)];
        let main = [slot("a", 6)];
        let at = |ms| t0 + Duration::from_millis(ms);
        fn window<'a>(main: &'a [Slot], chest: &'a [Slot]) -> Slots<'a> {
            Slots { main, trash: &[], chest, machine: false }
        }
        // An unchanged chest list (sent before the bridge saw the click) and the slots leave the hand waiting.
        let mut hand = Hand::default();
        let mut pending = Some(Pending::new(after.clone(), t0, true, Some(before.to_vec())));
        answered(&mut hand, &mut pending, &window(&main, &before), Answer::Chest(&before), at(100));
        answered(&mut hand, &mut pending, &window(&main, &before), Answer::Slots, at(200));
        assert!(pending.is_some() && hand.item.is_none(), "the chest list has not changed: still waiting");
        // The slots first, then the changed list: the hand takes what the click left once both came.
        let mut hand = Hand::default();
        let mut pending = Some(Pending::new(after.clone(), t0, true, Some(before.to_vec())));
        answered(&mut hand, &mut pending, &window(&main, &changed), Answer::Slots, at(100));
        assert!(pending.is_some() && hand.item.is_none(), "the slots came, the chest's list hasn't");
        answered(&mut hand, &mut pending, &window(&main, &changed), Answer::Chest(&changed), at(200));
        assert!(pending.is_none(), "both came");
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("a"));
        // The changed list first, then the slots: the same result.
        let mut hand = Hand::default();
        let mut pending = Some(Pending::new(after, t0, true, Some(before.to_vec())));
        answered(&mut hand, &mut pending, &window(&main, &changed), Answer::Chest(&changed), at(100));
        assert!(pending.is_some(), "the list came, the slots haven't");
        answered(&mut hand, &mut pending, &window(&main, &changed), Answer::Slots, at(200));
        assert!(pending.is_none());
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("a"));
    }

    #[test]
    fn closing_after_a_swap_moves_the_chest_stack_home_by_its_own_count_and_waits_for_the_slots() {
        let t0 = Instant::now();
        let main = [slot("c", 4), None];
        let old =
            Hand { item: Some(ItemId::normal("c")), stack: Some(HandStack::new(Role::Main, 1, 4)), ..Hand::default() };
        // The swap left the chest's 30 iron in the hand: they go to the first empty slot, 2, and the hand waits for it.
        let after = Hand {
            item: Some(ItemId::normal("iron")),
            stack: Some(HandStack::new(Role::Chest, 1, 30)),
            ..Hand::default()
        };
        let waiting = Pending::new(after, t0, true, Some(vec![slot("iron", 30), None]));
        let plan = chest_home(Some(&waiting), &old, &main, &[], 7, t0);
        assert_eq!(
            format!("{:?}", plan.send),
            "Some(Move { from: Chest, fi: 1, to: Main, ti: 2, n: 30, unit: Some(7) })"
        );
        assert!(plan.hand.item.is_none(), "the hand is empty until the slots show the stack");
        let pending = plan.pending.expect("it waits for the slots");
        assert!(pending.need_slots && pending.chest_before.is_none());
        assert_eq!(pending.after.stack.map(|s| (s.role, s.slot, s.n)), Some((Role::Main, 2, 30)));
    }

    #[test]
    fn closing_after_a_put_into_the_character_keeps_waiting_for_the_slots_with_its_hand() {
        let t0 = Instant::now();
        let main = [None, None];
        let old = Hand::default();
        let after = Hand {
            item: Some(ItemId::normal("iron")),
            stack: Some(HandStack::new(Role::Main, 1, 20)),
            ..Hand::default()
        };
        let waiting = Pending::new(after.clone(), t0, true, Some(vec![slot("iron", 20)]));
        let plan = chest_home(Some(&waiting), &old, &main, &[], 7, t0);
        assert!(plan.send.is_none(), "a main stack goes nowhere on the close");
        assert_eq!(plan.hand, old, "the hand stays as it was until the slots come");
        let pending = plan.pending.expect("the wait for the slots is taken over");
        assert_eq!(pending.after, after);
        assert!(pending.need_slots && pending.chest_before.is_none());
    }

    #[test]
    fn closing_with_a_main_stack_in_the_hand_and_nothing_waiting_changes_nothing() {
        let t0 = Instant::now();
        let main = [slot("c", 4), None];
        let hand =
            Hand { item: Some(ItemId::normal("c")), stack: Some(HandStack::new(Role::Main, 1, 4)), ..Hand::default() };
        let plan = chest_home(None, &hand, &main, &[], 7, t0);
        assert!(plan.send.is_none() && plan.hand == hand && plan.pending.is_none());
        // A wait that touched no character slot (a chest-only click) hands over its hand at once.
        let after =
            Hand { item: Some(ItemId::normal("c")), stack: Some(HandStack::new(Role::Main, 1, 4)), ..Hand::default() };
        let waiting = Pending::new(after.clone(), t0, false, Some(vec![None]));
        let plan = chest_home(Some(&waiting), &hand, &main, &[], 7, t0);
        assert!(plan.send.is_none() && plan.hand == after && plan.pending.is_none());
        // The slots came before the close, the chest's list didn't: nothing more comes, so the hand is the click's.
        let mut waiting = Pending::new(Hand::default(), t0, true, Some(vec![None]));
        waiting.slots_came = true;
        let plan = chest_home(Some(&waiting), &hand, &main, &[], 7, t0);
        assert!(plan.send.is_none() && plan.pending.is_none());
        assert_eq!(plan.hand, Hand::default());
    }

    #[test]
    fn closing_with_no_free_main_slot_empties_the_chest_stack_out_of_the_hand() {
        let t0 = Instant::now();
        let main = [slot("c", 4)];
        let hand = Hand {
            item: Some(ItemId::normal("iron")),
            stack: Some(HandStack::new(Role::Chest, 1, 30)),
            ..Hand::default()
        };
        let plan = chest_home(None, &hand, &main, &[], 7, t0);
        assert!(plan.send.is_none());
        assert!(plan.hand.item.is_none() && plan.pending.is_none());
    }

    #[test]
    fn a_move_names_its_chest_slot_and_only_that_slot_answers_its_wait() {
        let t0 = Instant::now();
        let before = [slot("iron", 10), None];
        // The inserter took from slot 1 and left the named slot 2 as it was: that is no answer to a move of slot 2.
        let other_changed = [slot("iron", 4), None];
        let named_changed = [slot("iron", 10), slot("copper", 1)];
        let main = [slot("a", 1)];
        let after = Hand {
            item: Some(ItemId::normal("copper")),
            stack: Some(HandStack::new(Role::Chest, 2, 1)),
            ..Hand::default()
        };
        let mut hand = Hand::default();
        let mut pending = Some(Pending::new(after, t0, false, Some(before.to_vec())).naming(Some(2)));
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &other_changed, machine: true },
            Answer::Chest(&other_changed),
            t0,
        );
        assert!(pending.is_some(), "another slot changed: the move is not answered");
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &named_changed, machine: true },
            Answer::Chest(&named_changed),
            t0,
        );
        assert!(pending.is_none(), "the named slot changed: answered");
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("copper"));
    }

    #[test]
    fn a_home_slot_is_the_first_empty_slot_with_no_filter_or_the_items_filter() {
        let held = Hand { item: Some(ItemId::normal("a")), ..Hand::default() };
        let main = [slot("b", 1), None, None];
        // Slot 2 is empty but filtered to another item: the first empty slot without a filter is slot 3.
        assert_eq!(home_slot(&held, &main, &[(2, ItemId::normal("c"))]), Some(3));
        // A filter to the hand's item makes slot 2 the home.
        assert_eq!(home_slot(&held, &main, &[(2, ItemId::normal("a"))]), Some(2));
        assert_eq!(home_slot(&held, &[slot("b", 1)], &[]), None, "no empty slot: none");
        // A chest stack's slot names no main slot to build from.
        let chest = Hand { stack: Some(HandStack::new(Role::Chest, 1, 4)), ..held };
        assert_eq!(slot_of(&chest, &main, &ItemId::normal("a")), None);
    }

    #[test]
    fn slots_that_come_late_leave_the_waiting_hand_out_but_still_settle() {
        let t0 = Instant::now();
        let before = held("a", 1, 5);
        let mut hand = before.clone();
        let mut pending = Some(Pending::new(Hand::default(), t0, true, None));
        slots_arrived(&mut hand, &mut pending, &[slot("a", 9)], &[], t0 + Duration::from_millis(1500));
        assert_eq!(pending, None);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, 5)), "the hand stays as it was");
    }

    #[test]
    fn a_refused_command_sends_no_slots_and_the_hand_stays_as_it_was() {
        let t0 = Instant::now();
        let hand = held("a", 1, 5);
        let mut pending = Some(Pending::new(Hand::default(), t0, true, None));
        expire_pending(&mut pending, t0 + Duration::from_millis(900));
        assert!(pending.is_some(), "not yet a second");
        expire_pending(&mut pending, t0 + Duration::from_millis(1001));
        assert_eq!(pending, None);
        assert_eq!(hand, held("a", 1, 5), "nothing was applied");
    }

    #[test]
    fn a_cancelled_wait_does_not_put_back_the_clicks_hand() {
        let t0 = Instant::now();
        // A window click left the hand empty and waits; a number key then takes another item into the hand.
        let mut pending = Some(Pending::new(Hand::default(), t0, true, None));
        let mut hand = Hand { item: Some(ItemId::normal("b")), ..Hand::default() };
        cancel_pending(&mut pending);
        assert_eq!(pending, None);
        // The slots that come in time find the newer hand and keep it; the old `after` is gone.
        slots_arrived(&mut hand, &mut pending, &[slot("b", 4)], &[], t0 + Duration::from_millis(200));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("b"));
        assert_eq!(hand.stack, None, "the newer hand had no stack, and none is made up from the old one");
    }

    #[test]
    fn a_cancel_after_the_wait_has_ended_does_nothing_more_to_the_hand() {
        let t0 = Instant::now();
        let mut pending = None;
        cancel_pending(&mut pending);
        assert_eq!(pending, None);
        let mut hand = held("a", 1, 5);
        slots_arrived(&mut hand, &mut pending, &[slot("a", 5)], &[], t0);
        assert_eq!(hand, held("a", 1, 5));
    }

    /// A hand holding `n` of the item from slot `slot`, having seen `held` in that slot and `total` in all.
    fn seen(item: &str, slot: u32, n: u32, held: u32, total: u32) -> Hand {
        let stack = HandStack { held, total, ..HandStack::new(Role::Main, slot, n) };
        Hand { item: Some(ItemId::normal(item)), stack: Some(stack), ..Hand::default() }
    }

    #[test]
    fn five_of_nine_held_are_used_one_by_one_and_the_hand_refills_at_zero() {
        // The hand holds 5 of the 9 in slot 1. Each build takes one from the slot and one from the total.
        let mut hand = seen("a", 1, 5, 9, 9);
        let mut seen_stacks = Vec::new();
        for left in (4..=8).rev() {
            settle(&mut hand, &[slot("a", left)], &[]);
            seen_stacks.push(hand.stack.map(|s| (s.slot, s.n)));
        }
        // 4, 3, 2 and 1 are left in the hand; the fifth build leaves the hand none, and the slot's 4 are refilled.
        assert_eq!(
            seen_stacks,
            vec![Some((1, 4)), Some((1, 3)), Some((1, 2)), Some((1, 1)), Some((1, 4))],
            "the hand follows its slot down, and refills with the whole of the slot at zero"
        );
    }

    #[test]
    fn a_stack_of_fifty_built_once_is_forty_nine_in_the_same_slot_and_refills_from_the_next() {
        let mut hand = seen("a", 1, 50, 50, 150);
        let main = [slot("a", 49), slot("a", 50), slot("a", 50)];
        settle(&mut hand, &main, &[]);
        assert_eq!(
            hand.stack,
            Some(HandStack::new(Role::Main, 1, 49)),
            "one built: 49, never a jump to the next stack"
        );
        // Built down to the last of the first stack: the hand stays in slot 1 with what is left.
        for left in (1..=48).rev() {
            let main = [slot("a", left), slot("a", 50), slot("a", 50)];
            settle(&mut hand, &main, &[]);
            assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, left)), "{left} left in slot 1");
        }
        // The last one goes: slot 1 is empty, so the hand refills with the second stack, all of its 50.
        let main = [None, slot("a", 50), slot("a", 50)];
        settle(&mut hand, &main, &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 50)));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("a"));
    }

    #[test]
    fn a_use_and_a_re_sort_in_the_same_slots_is_no_use_but_the_finding_rule() {
        // Two stacks of 50 in slots 1 and 2; the hand holds slot 1's. Two are used, and a re-sort moves the stack: the
        // slot 1 now holds another item, so the stack isn't followed as a use. The finding rule takes what slot 2 holds.
        let mut hand = seen("a", 1, 50, 50, 100);
        settle(&mut hand, &[slot("b", 10), slot("a", 45), slot("a", 33)], &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 45)));
    }

    #[test]
    fn a_fast_drag_leaves_what_the_bridge_says_over_several_chests() {
        // 25 of a slot's 50 are held. The first chest takes 10 and the second 5; the bridge says 15, then 10 left.
        // Its `slots` come before or after its answers: the hand is at what the bridge said either way.
        let stack = HandStack::new(Role::Main, 1, 25);
        assert_eq!(window_drag_count(&stack, 50), 25, "sent: the half held");
        for slots_first in [true, false] {
            let mut hand = seen("a", 1, 25, 50, 50);
            for (left, in_slot) in [(15, 40), (10, 35)] {
                if !slots_first {
                    hand.left_by_drag(&ItemId::normal("a"), left);
                    hand.forget_counts();
                }
                settle(&mut hand, &[slot("a", in_slot)], &[]);
                hand.left_by_drag(&ItemId::normal("a"), left);
                assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, left)), "slots first: {slots_first}");
            }
            // What is used in the world afterwards comes off that.
            settle(&mut hand, &[slot("a", 34)], &[]);
            assert_eq!(hand.stack.map(|s| s.n), Some(9));
        }
    }

    #[test]
    fn a_drag_that_uses_most_of_the_held_part_stays_at_its_own_slot() {
        // 25 of slot 2's 50 are held, slot 1 has 30 more. A chest takes 15: the answer comes before the slots.
        let mut hand = seen("a", 2, 25, 50, 80);
        hand.left_by_drag(&ItemId::normal("a"), 10);
        hand.forget_counts();
        settle(&mut hand, &[slot("a", 30), slot("a", 35)], &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 10)), "no jump to slot 1");
        // The counts were taken anew: one built afterwards is counted.
        settle(&mut hand, &[slot("a", 30), slot("a", 34)], &[]);
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 9)));
    }

    #[test]
    fn what_a_drag_left_of_another_item_says_nothing_about_the_hand() {
        let mut hand = seen("a", 1, 25, 50, 50);
        hand.left_by_drag(&ItemId::normal("b"), 3);
        assert_eq!(hand.stack.map(|s| s.n), Some(25));
    }

    #[test]
    fn a_hand_whose_last_item_is_used_with_none_left_in_the_slots_empties() {
        let mut hand = seen("a", 1, 1, 1, 1);
        settle(&mut hand, &[None, slot("b", 3)], &[]);
        assert_eq!(hand.item, None, "the last of its item went: the hand is empty");
        assert_eq!(hand.stack, None);
    }

    #[test]
    fn a_turned_hand_keeps_its_direction_when_a_waiting_click_is_applied() {
        let t0 = Instant::now();
        let mut hand = held("a", 1, 5);
        hand.dir = 6;
        hand.mirror = true;
        let after =
            Hand { item: Some(ItemId::normal("b")), stack: Some(HandStack::new(Role::Main, 2, 3)), ..Hand::default() };
        let mut pending = Some(Pending::new(after, t0, true, None));
        slots_arrived(&mut hand, &mut pending, &[None, slot("b", 3)], &[], t0 + Duration::from_millis(200));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("b"));
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 2, 3)));
        assert_eq!(hand.dir, 6, "the turn made while waiting is the hand's own");
        assert!(hand.mirror, "a flip made while waiting stays too");
    }

    #[test]
    fn a_client_move_is_not_a_use_when_its_slots_come() {
        // The click moved 1 of the 50 out of slot 1 (the hand's n goes to 49): the slots show the same fall, which is
        // the move itself, not a second use.
        let t0 = Instant::now();
        let mut hand = seen("a", 1, 50, 50, 50);
        let after =
            Hand { item: Some(ItemId::normal("a")), stack: Some(HandStack::new(Role::Main, 1, 49)), ..Hand::default() };
        let mut pending = Some(Pending::new(after, t0, true, None));
        slots_arrived(&mut hand, &mut pending, &[slot("a", 49)], &[], t0 + Duration::from_millis(200));
        assert_eq!(hand.stack, Some(HandStack::new(Role::Main, 1, 49)));
        let stack = hand.stack.expect("the stack stays");
        assert_eq!((stack.held, stack.total), (49, 49), "the counts are taken again after the move");
    }

    #[test]
    fn a_machine_stack_stays_on_its_own_slot_and_empties_when_that_slot_is_empty() {
        let main = [slot("iron-plate", 50)];
        let mut hand = Hand {
            item: Some(ItemId::normal("iron-plate")),
            stack: Some(HandStack::new(Role::Chest, 2, 10)),
            ..Hand::default()
        };
        let chest = [slot("iron-plate", 30), slot("iron-plate", 4)];
        settle_slots(&mut hand, &Slots { main: &main, trash: &[], chest: &chest, machine: true });
        assert_eq!(
            hand.stack.map(|s| (s.role, s.slot, s.n)),
            Some((Role::Chest, 2, 4)),
            "cut to what the slot holds, and not moved to the slot with more"
        );
        // A product that is made while the hand holds some keeps the hand's count.
        let grown = [slot("iron-plate", 30), slot("iron-plate", 9)];
        settle_slots(&mut hand, &Slots { main: &main, trash: &[], chest: &grown, machine: true });
        assert_eq!(hand.stack.map(|s| s.n), Some(4), "more made does not change the hand's count");
        // The machine used up its items: the hand empties, though the character has the item too.
        let used = [slot("iron-plate", 30), None];
        settle_slots(&mut hand, &Slots { main: &main, trash: &[], chest: &used, machine: true });
        assert_eq!(hand.stack, None, "an empty slot empties the hand");
        assert_eq!(hand.item, None);
    }

    #[test]
    fn a_module_swap_waits_until_the_list_shows_the_item_it_puts_in() {
        let t0 = Instant::now();
        let after = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 2)),
            ..Hand::default()
        };
        let before = [slot("productivity-module", 1), None];
        let mut pending = Some(
            Pending::new(after, t0, false, Some(before.to_vec()))
                .naming(Some(1))
                .wanting(Some(ItemId::normal("speed-module"))),
        );
        let mut hand = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 3)),
            ..Hand::default()
        };
        // The hand's two modules are still in the character's slot, as the swap has them.
        let main = [slot("speed-module", 2)];
        // The slot changed, but not to the item the swap puts in: the wait goes on.
        let cleared = [None, None];
        let slots = Slots { main: &main, trash: &[], chest: &cleared, machine: true };
        answered(&mut hand, &mut pending, &slots, Answer::Chest(&cleared), t0);
        assert!(pending.is_some(), "a list without the item does not answer");
        // The item is there: the wait ends and the hand keeps the swap's count.
        let put = [slot("speed-module", 1), None];
        let slots = Slots { main: &main, trash: &[], chest: &put, machine: true };
        answered(&mut hand, &mut pending, &slots, Answer::Chest(&put), t0);
        assert!(pending.is_none(), "the list shows the item: the wait ends");
        assert_eq!(hand.stack.map(|s| s.n), Some(2));
    }

    /// A module swap's messages (the slots and the list) in either order, with a list that first shows the wrong item:
    /// the wait ends once both have come and the list holds the item.
    #[test]
    fn a_module_swap_ends_with_either_message_last() {
        let t0 = Instant::now();
        let after = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 2)),
            ..Hand::default()
        };
        let before = [slot("productivity-module", 1), None];
        let main = [slot("speed-module", 2)];
        let wrong = [None, None];
        let right = [slot("speed-module", 1), None];
        let swap = || {
            Some(
                Pending::new(after.clone(), t0, true, Some(before.to_vec()))
                    .naming(Some(1))
                    .wanting(Some(ItemId::normal("speed-module"))),
            )
        };
        let held = || Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 3)),
            ..Hand::default()
        };
        let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
        // Slots first, then the list with the wrong item, then the right one.
        let (mut hand, mut pending) = (held(), swap());
        let slots = Slots { main: &main, trash: &[], chest: &wrong, machine: true };
        answered(&mut hand, &mut pending, &slots, Answer::Slots, at(10));
        assert!(pending.is_some(), "the slots alone do not end the swap");
        answered(&mut hand, &mut pending, &slots, Answer::Chest(&wrong), at(20));
        assert!(pending.is_some(), "a list with the wrong item does not");
        let slots = Slots { main: &main, trash: &[], chest: &right, machine: true };
        answered(&mut hand, &mut pending, &slots, Answer::Chest(&right), at(30));
        assert!(pending.is_none(), "slots, then the right list, end it");
        // The right list first, then the slots.
        let (mut hand, mut pending) = (held(), swap());
        answered(&mut hand, &mut pending, &slots, Answer::Chest(&right), at(10));
        assert!(pending.is_some(), "the list alone does not end it");
        answered(&mut hand, &mut pending, &slots, Answer::Slots, at(20));
        assert!(pending.is_none(), "the list, then the slots, end it");
        assert_eq!(hand.stack.map(|s| s.n), Some(2));
    }

    /// A machine-to-machine move's wait: a `gui` that still shows the list before the move (stale) leaves the hand as it
    /// was, and the wait ends only when the list changes at the named slot.
    #[test]
    fn a_stale_list_does_not_settle_a_machine_to_machine_move() {
        let t0 = Instant::now();
        let before = [slot("speed-module", 1), slot("productivity-module", 1)];
        let after = Hand {
            item: Some(ItemId::normal("productivity-module")),
            stack: Some(HandStack::new(Role::Chest, 2, 1)),
            ..Hand::default()
        };
        let mut hand = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Chest, 1, 1)),
            ..Hand::default()
        };
        let mut pending = Some(Pending::new(after, t0, false, Some(before.to_vec())).naming(Some(2)));
        let stale = Slots { main: &[], trash: &[], chest: &before, machine: true };
        answered(&mut hand, &mut pending, &stale, Answer::Chest(&before), t0);
        assert!(pending.is_some(), "the stale list does not end the wait");
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("speed-module"), "and the hand keeps its module");
        let moved = [None, slot("speed-module", 1)];
        let changed = Slots { main: &[], trash: &[], chest: &moved, machine: true };
        answered(&mut hand, &mut pending, &changed, Answer::Chest(&moved), t0);
        assert!(pending.is_none(), "the list changed at the named slot: the wait ends");
    }

    /// A module swap's messages in the order slots(1), gui(1), slots(2), gui(2): the first `slots` does not settle the
    /// hand, and the module is counted once.
    #[test]
    fn a_swap_in_four_messages_settles_once_with_the_last_gui() {
        let t0 = Instant::now();
        let after = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 2)),
            ..Hand::default()
        };
        let before = [slot("productivity-module", 1), None];
        let mut pending = Some(
            Pending::new(after, t0, true, Some(before.to_vec()))
                .naming(Some(1))
                .wanting(Some(ItemId::normal("speed-module"))),
        );
        let mut hand = Hand {
            item: Some(ItemId::normal("speed-module")),
            stack: Some(HandStack::new(Role::Main, 1, 3)),
            ..Hand::default()
        };
        let main = [slot("speed-module", 2)];
        let intermediate = [None, None];
        let done = [slot("speed-module", 1), None];
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &intermediate, machine: true },
            Answer::Slots,
            at(1),
        );
        assert!(pending.is_some(), "the first slots alone settles nothing");
        assert_eq!(hand.stack.map(|s| s.n), Some(3), "and the hand keeps its count");
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &intermediate, machine: true },
            Answer::Chest(&intermediate),
            at(2),
        );
        assert!(pending.is_some(), "a list without the item does not end it");
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &done, machine: true },
            Answer::Slots,
            at(3),
        );
        assert!(pending.is_some(), "the second slots comes before the list with the item");
        answered(
            &mut hand,
            &mut pending,
            &Slots { main: &main, trash: &[], chest: &done, machine: true },
            Answer::Chest(&done),
            at(4),
        );
        assert!(pending.is_none(), "the list with the item ends the wait");
        assert_eq!(hand.stack.map(|s| s.n), Some(2), "the module counted once");
    }

    /// Closing with a fuel stack in the hand: the stack goes home from the fuel slot it came from (`from: fuel`), as
    /// the bridge names the machine's own slot.
    #[test]
    fn closing_with_a_fuel_stack_sends_it_home_from_fuel() {
        use unleashed_protocol::{Command, GuiState, Role};
        use unleashed_world::Parts;
        let screen = GuiState { slots: vec![("fuel".into(), vec![slot("coal", 5)])], ..Default::default() };
        let mut hand = Hand {
            item: Some(ItemId::normal("coal")),
            stack: Some(HandStack::new(Role::Chest, 1, 5)),
            ..Hand::default()
        };
        hand.remember_slots(&Slots { main: &[], trash: &[], chest: &[], machine: false });
        let plan = chest_home(None, &hand, &[None], &[], 7, Instant::now());
        let send = plan.send.expect("the stack goes home");
        assert!(matches!(send, Command::Move { from: Role::Chest, .. }), "the client names the chest place");
        let wired = Parts::of(&screen).wire(send);
        assert_eq!(
            wired,
            Command::Move { from: Role::Fuel, fi: 1, to: Role::Main, ti: 1, n: 5, unit: Some(7) },
            "the bridge gets the fuel slot"
        );
    }

    /// A hand holding the window stack of `old`'s first slot (of 50 explosives), as a click on that slot leaves it.
    fn window_stack_hand(old: &[Slot]) -> Hand {
        let mut hand = Hand::default();
        hand.hold(ItemId::normal("explosives"), HandStack::new(Role::Main, 1, 50));
        hand.remember_counts(old, &[]);
        hand
    }

    #[test]
    fn the_hand_runs_out_only_when_its_count_drops_to_none() {
        let belt = |n: u32| Some((ItemId::normal("transport-belt"), n));
        assert!(ran_out(belt(1).as_ref(), belt(0).as_ref()));
        assert!(!ran_out(belt(2).as_ref(), belt(1).as_ref()));
        // Taken with none to hand (a ghost cursor): it stays.
        assert!(!ran_out(belt(0).as_ref(), belt(0).as_ref()));
        assert!(!ran_out(None, belt(0).as_ref()));
        // Another item with none of it isn't this one running out.
        assert!(!ran_out(Some((ItemId::normal("inserter"), 3)).as_ref(), belt(0).as_ref()));
    }

    #[test]
    fn a_stack_put_in_refills_the_hand_when_the_slots_come_in_the_same_update() {
        // fst (left 0) and then the slots, with no frame between: the hand refills from slot 2, or empties.
        let old = [slot("explosives", 50), slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        let now = [None, slot("explosives", 50)];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &now, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(!ran_out_step(&mut hand, &mut seen, &now));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("explosives"), "the hand refills from slot 2");
        assert_eq!(slot_of(&hand, &now, &ItemId::normal("explosives")), Some(2));

        let old = [slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        let none = [None];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &none, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(ran_out_step(&mut hand, &mut seen, &none));
        assert_eq!(hand.item, None, "no stack left: the hand is empty");
    }

    #[test]
    fn a_stack_put_in_refills_the_hand_after_a_frame_with_the_window_open() {
        // fst, a frame with the window open (fix_stack on the old slots), then the slots.
        let old = [slot("explosives", 50), slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        hand.fix_stack(&old);
        assert!(!ran_out_step(&mut hand, &mut seen, &old), "the window's stack is settled by its slots");
        let now = [None, slot("explosives", 50)];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &now, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(!ran_out_step(&mut hand, &mut seen, &now));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("explosives"), "the hand refills from slot 2");
        assert_eq!(slot_of(&hand, &now, &ItemId::normal("explosives")), Some(2));

        let old = [slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        hand.fix_stack(&old);
        assert!(!ran_out_step(&mut hand, &mut seen, &old));
        let none = [None];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &none, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(!ran_out_step(&mut hand, &mut seen, &none), "settled already: the hand emptied in the slots' answer");
        assert_eq!(hand.item, None, "no stack left: the hand is empty");
    }

    #[test]
    fn a_stack_put_in_refills_the_hand_after_a_frame_with_the_window_closed() {
        // fst, a frame with the window closed (no fix_stack), then the slots.
        let old = [slot("explosives", 50), slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        assert!(!ran_out_step(&mut hand, &mut seen, &old));
        let now = [None, slot("explosives", 50)];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &now, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(!ran_out_step(&mut hand, &mut seen, &now));
        assert_eq!(hand.item.as_ref().map(ItemId::name), Some("explosives"), "the hand keeps the item from slot 2");

        let old = [slot("explosives", 50)];
        let mut hand = window_stack_hand(&old);
        let mut seen = None;
        fast_emptied(&mut hand, &mut seen, &old);
        assert!(!ran_out_step(&mut hand, &mut seen, &old));
        let none = [None];
        answered(
            &mut hand,
            &mut None,
            &Slots { main: &none, trash: &[], chest: &[], machine: false },
            Answer::Slots,
            Instant::now(),
        );
        assert!(ran_out_step(&mut hand, &mut seen, &none), "the count fell from 50 to none: the hand empties");
        assert_eq!(hand.item, None);
    }

    #[test]
    fn two_qualities_are_two_items_in_counts_slots_and_the_hand() {
        let normal = ItemId::normal("plate");
        let uncommon = ItemId::new("plate", "uncommon");
        let main = [Some((normal.clone(), 5)), Some((uncommon.clone(), 7)), Some((uncommon.clone(), 3))];
        assert_eq!(count(&main, &normal), 5);
        assert_eq!(count(&main, &uncommon), 10);
        assert_eq!(held_slot(&main, &uncommon), Some(2), "the first slot of its own quality");
        let hand = Hand { item: Some(uncommon.clone()), ..Hand::default() };
        assert_eq!(slot_of(&hand, &main, &uncommon), Some(2));
        let held =
            Hand { item: Some(uncommon.clone()), stack: Some(HandStack::new(Role::Main, 3, 3)), ..Hand::default() };
        assert_eq!(slot_of(&held, &main, &uncommon), Some(3), "the stack's slot holds this quality");
    }

    #[test]
    fn a_home_slot_filter_takes_only_its_own_quality() {
        let normal = ItemId::normal("plate");
        let uncommon = ItemId::new("plate", "uncommon");
        let main = [None, None, None];
        let filters = [(1, uncommon.clone()), (2, normal.clone())];
        let held_uncommon = Hand { item: Some(uncommon), ..Hand::default() };
        assert_eq!(home_slot(&held_uncommon, &main, &filters), Some(1));
        let held_normal = Hand { item: Some(normal), ..Hand::default() };
        assert_eq!(home_slot(&held_normal, &main, &filters), Some(2));
        let rare = Hand { item: Some(ItemId::new("plate", "rare")), ..Hand::default() };
        assert_eq!(home_slot(&rare, &main, &filters), Some(3), "a filter of another quality is no home");
    }

    #[test]
    fn a_hand_runs_out_of_one_quality_while_the_other_is_left() {
        let normal = ItemId::normal("plate");
        let uncommon = ItemId::new("plate", "uncommon");
        let main = [Some((uncommon.clone(), 9))];
        let mut hand = Hand { item: Some(normal.clone()), ..Hand::default() };
        let mut seen = Some((normal, 5));
        assert!(ran_out_step(&mut hand, &mut seen, &main), "the normal plates ran out");
        assert_eq!(hand.item, None);
        let mut hand = Hand { item: Some(uncommon.clone()), ..Hand::default() };
        let mut seen = Some((uncommon, 9));
        assert!(!ran_out_step(&mut hand, &mut seen, &main), "the uncommon ones are all still there");
        assert!(hand.item.is_some());
    }

    #[test]
    fn a_refill_takes_the_first_slot_of_the_same_quality() {
        let uncommon = ItemId::new("plate", "uncommon");
        let main = [Some((ItemId::normal("plate"), 50)), Some((uncommon.clone(), 30))];
        let mut hand = Hand { item: Some(uncommon), ..Hand::default() };
        hand.fix_stack(&main);
        assert_eq!(hand.stack.map(|s| (s.slot, s.n)), Some((2, 30)));
    }

    #[test]
    fn a_page_put_out_of_a_slot_leaves_the_hand_what_the_slot_holds_then() {
        let book = ItemId::normal("blueprint-book");
        let planner = |item: &ItemId| item.name() == "blueprint-book";
        // Slot 2 now holds a book (its page came back), and slot 5 holds another book of the same item.
        let main = vec![None, Some((book.clone(), 1)), None, None, Some((book.clone(), 1))];
        let mut hand = Hand { item: Some(ItemId::normal("iron-plate")), ..Hand::default() };
        hold_slot(&mut hand, &main, 2, planner);
        assert_eq!(hand.item, Some(book.clone()));
        let stack = hand.stack.expect("the slot's stack");
        assert_eq!((stack.role, stack.slot, stack.n), (Role::Main, 2, 1), "the hand's own slot, not slot 5");
        assert_eq!((stack.held, stack.total), (1, 2));
    }

    #[test]
    fn a_page_put_out_of_a_slot_empties_the_hand_for_anything_else_or_an_empty_slot() {
        let planner = |item: &ItemId| item.name() == "blueprint";
        let main = vec![Some((ItemId::normal("iron-plate"), 50)), Some((ItemId::normal("blueprint"), 1)), None];
        for slot in [0, 1, 2, 9] {
            let mut hand = Hand { item: Some(ItemId::normal("blueprint")), ..Hand::default() };
            hand.stack = Some(HandStack::new(Role::Main, 2, 1));
            hold_slot(&mut hand, &main, slot, planner);
            let expected = if slot == 2 { Some(ItemId::normal("blueprint")) } else { None };
            assert_eq!(hand.item, expected, "slot {slot}");
        }
        let mut hand = Hand { item: Some(ItemId::normal("blueprint")), ..Hand::default() };
        hold_slot(&mut hand, &main, 1, planner);
        assert_eq!((hand.item.clone(), hand.stack), (None, None), "an iron plate empties the hand");
    }
}
