//! An open machine screen's slots as one list. A container's list is its `chest`; a machine's is its `input`,
//! `output`, `fuel`, `burnt` and `modules` slots one after another. The client's hand and clicks know that one list
//! as `Role::Chest`, and [`Parts`] turns a place in it into the bridge's role and slot, and back.

use unleashed_protocol::{Command, GuiState, ItemId, Role, SlotList};

/// The roles of a screen's joined list, in order.
pub const JOINED_ROLES: [Role; 10] = [
    Role::Chest,
    Role::Input,
    Role::Output,
    Role::Fuel,
    Role::Burnt,
    Role::Modules,
    Role::TurretAmmo,
    Role::CarAmmo,
    Role::Trunk,
    Role::VehicleTrash,
];

/// The protocol name of a joined role (`gui`'s `slots` keys).
fn key(role: Role) -> &'static str {
    role.name()
}

/// The screen's joined slot list (see the module's docs): the slots of each role of [`JOINED_ROLES`] the screen has,
/// one after another.
pub fn screen_slots(screen: &GuiState) -> SlotList {
    JOINED_ROLES.iter().flat_map(|role| role_list(screen, *role).unwrap_or(&[]).iter().cloned()).collect()
}

/// The slot list of `role` in `screen`, None when the screen has no such role.
fn role_list(screen: &GuiState, role: Role) -> Option<&[Option<(ItemId, u32)>]> {
    screen.slots.iter().find(|(name, _)| name == key(role)).map(|(_, list)| list.as_slice())
}

/// The places of a screen's joined list: each role the screen has, with its number of slots, in [`JOINED_ROLES`]
/// order. Places are numbered from 1, as the bridge numbers slots.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parts {
    /// The roles the screen has, in order, with their slot counts.
    roles: Vec<(Role, u32)>,
}

impl Parts {
    /// The places of `screen`.
    pub fn of(screen: &GuiState) -> Self {
        let roles =
            JOINED_ROLES.iter().filter_map(|role| Some((*role, role_list(screen, *role)?.len() as u32))).collect();
        Self { roles }
    }

    /// The number of places in the joined list.
    pub fn len(&self) -> u32 {
        self.roles.iter().map(|(_, n)| n).sum()
    }

    /// Whether the list has no places.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The role and slot (1-based) of the joined place `index` (1-based), None when there is no such place.
    pub fn place(&self, index: u32) -> Option<(Role, u32)> {
        let mut left = index.checked_sub(1)?;
        for (role, n) in &self.roles {
            if left < *n {
                return Some((*role, left + 1));
            }
            left -= n;
        }
        None
    }

    /// The joined place (1-based) of `role`'s slot `slot` (1-based), None when the screen has no such slot.
    pub fn index(&self, role: Role, slot: u32) -> Option<u32> {
        let mut before = 0;
        for (r, n) in &self.roles {
            if *r == role {
                return (slot >= 1 && slot <= *n).then_some(before + slot);
            }
            before += n;
        }
        None
    }

    /// `command` with its joined `Role::Chest` places turned into the bridge's role and slot: the `from` and `to` of a
    /// `Move` and the `from` of a `Transfer`, when they are `Role::Chest`. Other commands, and other roles, are left as
    /// they are; a place that isn't in the list is left as it is too.
    pub fn wire(&self, command: Command) -> Command {
        match command {
            Command::Move { from: Role::Chest, fi, to, ti, n, unit } => {
                let (from, fi) = self.real(Role::Chest, fi);
                let (to, ti) = if to == Role::Chest { self.real(Role::Chest, ti) } else { (to, ti) };
                Command::Move { from, fi, to, ti, n, unit }
            }
            Command::Move { from, fi, to: Role::Chest, ti, n, unit } => {
                let (to, ti) = self.real(Role::Chest, ti);
                Command::Move { from, fi, to, ti, n, unit }
            }
            Command::Transfer { from: Role::Chest, fi, kind, unit } => {
                let (from, fi) = self.real(Role::Chest, fi);
                Command::Transfer { from, fi, kind, unit }
            }
            other => other,
        }
    }

    /// The bridge's role and slot for the joined place `slot` of `role` (`Role::Chest` only); other places as they are.
    fn real(&self, role: Role, slot: u32) -> (Role, u32) {
        match self.place(slot) {
            Some(place) if role == Role::Chest => place,
            _ => (role, slot),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(roles: Vec<(&str, usize)>) -> GuiState {
        let slots = roles
            .into_iter()
            .map(|(name, n)| {
                (name.to_string(), (0..n).map(|i| Some((ItemId::normal(&format!("{name}{i}")), 1))).collect())
            })
            .collect();
        GuiState { slots, ..Default::default() }
    }

    #[test]
    fn a_container_is_its_chest_and_a_machine_is_its_roles_in_order() {
        let chest = screen(vec![("chest", 3)]);
        assert_eq!(screen_slots(&chest).len(), 3);
        let machine = screen(vec![("modules", 1), ("input", 2), ("output", 1), ("fuel", 1)]);
        let names: Vec<String> = screen_slots(&machine).into_iter().flatten().map(|(n, _)| n.to_string()).collect();
        assert_eq!(names, ["input0", "input1", "output0", "fuel0", "modules0"], "input, output, fuel, burnt, modules");
    }

    #[test]
    fn places_go_both_ways_through_the_roles() {
        let parts = Parts::of(&screen(vec![("input", 2), ("output", 1), ("fuel", 1), ("modules", 2)]));
        assert_eq!(parts.len(), 6);
        assert_eq!(parts.place(1), Some((Role::Input, 1)));
        assert_eq!(parts.place(3), Some((Role::Output, 1)));
        assert_eq!(parts.place(4), Some((Role::Fuel, 1)));
        assert_eq!(parts.place(6), Some((Role::Modules, 2)));
        assert_eq!(parts.place(7), None);
        assert_eq!(parts.place(0), None);
        assert_eq!(parts.index(Role::Output, 1), Some(3));
        assert_eq!(parts.index(Role::Modules, 2), Some(6));
        assert_eq!(parts.index(Role::Modules, 3), None, "no such slot");
        assert_eq!(parts.index(Role::Burnt, 1), None, "the screen has no burnt slots");
        for index in 1..=6 {
            let (role, slot) = parts.place(index).unwrap();
            assert_eq!(parts.index(role, slot), Some(index), "the round trip of {index}");
        }
    }

    #[test]
    fn a_car_s_places_are_its_fuel_its_ammo_and_its_trunk() {
        let car = Parts::of(&screen(vec![("trunk", 80), ("fuel", 1), ("car_ammo", 1)]));
        assert_eq!(car.len(), 82);
        assert_eq!(car.place(1), Some((Role::Fuel, 1)));
        assert_eq!(car.place(2), Some((Role::CarAmmo, 1)));
        assert_eq!(car.place(3), Some((Role::Trunk, 1)));
        assert_eq!(car.place(82), Some((Role::Trunk, 80)));
        let from_trunk = Command::Move { from: Role::Chest, fi: 3, to: Role::Main, ti: 1, n: 0, unit: None };
        assert_eq!(
            car.wire(from_trunk),
            Command::Move { from: Role::Trunk, fi: 1, to: Role::Main, ti: 1, n: 0, unit: None },
            "a joined place 3 is the trunk's slot 1"
        );
    }

    #[test]
    fn a_chest_place_is_the_chest_slot_and_a_machine_one_its_role() {
        let chest = Parts::of(&screen(vec![("chest", 4)]));
        assert_eq!(chest.place(2), Some((Role::Chest, 2)));
        let machine = Parts::of(&screen(vec![("input", 2), ("fuel", 1)]));
        let c = Command::Move { from: Role::Chest, fi: 3, to: Role::Main, ti: 1, n: 0, unit: Some(5) };
        assert_eq!(
            machine.wire(c),
            Command::Move { from: Role::Fuel, fi: 1, to: Role::Main, ti: 1, n: 0, unit: Some(5) }
        );
        let into = Command::Move { from: Role::Main, fi: 2, to: Role::Chest, ti: 2, n: 4, unit: None };
        assert_eq!(
            machine.wire(into),
            Command::Move { from: Role::Main, fi: 2, to: Role::Input, ti: 2, n: 4, unit: None }
        );
        let take = Command::Transfer {
            from: Role::Chest,
            fi: 1,
            kind: unleashed_protocol::TransferKind::Stack,
            unit: Some(5),
        };
        assert_eq!(
            machine.wire(take.clone()),
            Command::Transfer {
                from: Role::Input,
                fi: 1,
                kind: unleashed_protocol::TransferKind::Stack,
                unit: Some(5)
            }
        );
        let other = Command::Move { from: Role::Main, fi: 1, to: Role::Trash, ti: 1, n: 0, unit: None };
        assert_eq!(machine.wire(other.clone()), other, "other roles are left as they are");
        assert_eq!(chest.wire(take.clone()), take.clone(), "a chest's places are the same");
    }
}
