//! Held input turned into the commands the bridge wants: walk, mine and pick up, each sent when it
//! changes and repeated while held (the bridge drops one 0.5 s after the last).

use std::time::{Duration, Instant};

use unleashed_assets::CapsuleLook;
use unleashed_protocol::{Command, ItemId, ShootMode, Target};

use crate::belt_drag::BeltDrag;
use crate::hand::Drag;
use crate::keybinds::{Control, Input, Keybinds, Mods};
use crate::placement::Verdict;
use crate::pole_drag::PoleDrag;
use crate::underground_drag::UndergroundDrag;

/// How a held build key builds: a Shift press ghosts, Ctrl+Shift super-forces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    Normal,
    Ghost,
    SuperForced,
}

/// Whether two targets name the same entity: the same non-zero unit (a moving car's position changes), else equal in
/// full (an entity with no unit is its prototype and position).
pub fn same_entity(a: &Target, b: &Target) -> bool {
    (a.unit != 0 && a.unit == b.unit) || a == b
}

/// The entities a held key acts on as the cursor comes to them, each once until another one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EachEntity {
    /// The entity last acted on.
    last: Option<Target>,
}

impl EachEntity {
    /// The entity to act on now: `target` when it isn't the last one (see [`same_entity`]), which it then becomes. The
    /// cursor over nothing changes nothing.
    pub fn due(&mut self, target: Option<Target>) -> Option<Target> {
        let target = target?;
        if self.last.as_ref().is_some_and(|last| same_entity(last, &target)) {
            return None;
        }
        self.last = Some(target);
        Some(target)
    }
}

/// How often a held repair is sent again to the same building: 150 ms (the bridge's repair lasts 30 ticks).
pub const REPAIR_EVERY: Duration = Duration::from_millis(150);

/// A repair held down: the build key with a repair tool in the hand, over a damaged building.
#[derive(Default)]
pub struct RepairHold {
    /// The building the last repair was sent for, and when it was sent.
    last: Option<(Target, Instant)>,
}

impl RepairHold {
    /// The repair to send now for `target` (the building under the cursor, None over nothing). `Some(Some(t))`
    /// when `t` isn't the last one or `REPAIR_EVERY` has passed since it was sent; `Some(None)` once, when there
    /// is no target now and there was one (the stop); else None.
    pub fn due(&mut self, now: Instant, target: Option<Target>) -> Option<Option<Target>> {
        match (target, self.last) {
            (Some(t), Some((last, sent)))
                if same_entity(&last, &t) && now.saturating_duration_since(sent) < REPAIR_EVERY =>
            {
                None
            }
            (Some(t), _) => {
                self.last = Some((t, now));
                Some(Some(t))
            }
            (None, Some(_)) => {
                self.last = None;
                Some(None)
            }
            (None, None) => None,
        }
    }
}

/// A fast transfer held down: Ctrl + click, dragged from entity to entity.
#[derive(Debug, Clone, PartialEq)]
pub struct FastDrag {
    pub half: bool,
    /// The item the hand held at the press: it is put in. None: the hand was empty, and items are taken out.
    pub item: Option<ItemId>,
    /// Whether an entity was sent yet: the first one names the stack's size.
    pub started: bool,
    /// The entities sent, so each is sent once as the cursor comes to it.
    each: EachEntity,
}

impl FastDrag {
    /// A drag that has sent nothing yet.
    pub fn start(half: bool, item: Option<ItemId>) -> Self {
        Self { half, item, started: false, each: EachEntity::default() }
    }

    /// The entity to transfer with now (see `EachEntity::due`).
    pub fn due(&mut self, target: Option<Target>) -> Option<Target> {
        self.each.due(target)
    }
}

/// The fast transfer a press of `input` with `mods` starts: Some(half). None when it isn't one of its
/// controls.
pub fn fast_mode(kb: &Keybinds, input: Input, mods: Mods) -> Option<bool> {
    if kb.pressed(Control::FastTransfer, input, mods) {
        Some(false)
    } else if kb.pressed(Control::FastSplit, input, mods) {
        Some(true)
    } else {
        None
    }
}

/// Whether a press of `input` with `mods` starts mining: the mine control whatever the modifiers, but
/// not a fast transfer (Ctrl + right mouse button is both) nor a copy of settings (Shift + right mouse
/// button by default).
pub fn mines(kb: &Keybinds, input: Input, mods: Mods) -> bool {
    kb.held(Control::Mine, input)
        && fast_mode(kb, input, mods).is_none()
        && !kb.pressed(Control::CopySettings, input, mods)
}

/// Whether a press of `input` with `mods` starts a use of the hand's capsule (`UseHold::press`): with a capsule in
/// the hand (`capsule`), the use-item control with its modifiers. Such a press doesn't start mining.
pub fn starts_use(kb: &Keybinds, input: Input, mods: Mods, capsule: bool) -> bool {
    capsule && kb.pressed(Control::UseItem, input, mods)
}

/// Whether a press of `input` with `mods` starts mining, with a capsule in the hand (`capsule`) or not: the
/// mine control, but not a use of the capsule (`starts_use`). The right button is both by default.
pub fn mines_now(kb: &Keybinds, input: Input, mods: Mods, capsule: bool) -> bool {
    mines(kb, input, mods) && !starts_use(kb, input, mods, capsule)
}

/// Whether the hand builds now: always for a press, whatever the preview says; else where the
/// preview is buildable and the drag is due at `fp`.
pub fn build_due(pressed: bool, verdict: Verdict, drag: &Drag, fp: [f64; 4]) -> bool {
    pressed || (verdict == Verdict::Buildable && drag.due(fp))
}

/// The build mode a press of `input` with `mods` starts, by the keybinds: super-forced, ghost, or
/// normal, in that order. None when the press isn't a build key.
pub fn build_mode(kb: &Keybinds, input: Input, mods: Mods) -> Option<BuildMode> {
    if kb.pressed(Control::SuperForcedBuild, input, mods) {
        Some(BuildMode::SuperForced)
    } else if kb.pressed(Control::BuildGhost, input, mods) {
        Some(BuildMode::Ghost)
    } else if kb.pressed(Control::Build, input, mods) {
        Some(BuildMode::Normal)
    } else {
        None
    }
}

/// Whether builds are ghosts this frame: with a build key held, when its mode is a ghost mode
/// (Ghost, SuperForced) or Shift is held now; with none held, when Shift is held now. Shift is read
/// every frame, so letting go of it mid-drag makes the rest of the drag real builds.
pub fn ghost_builds(build: Option<BuildMode>, shift_now: bool) -> bool {
    match build {
        Some(m) => m != BuildMode::Normal || shift_now,
        None => shift_now,
    }
}

/// Whether a rotate key's turn mid-drag builds ghosts: Shift at the key press or a ghost build mode
/// (`ghost_builds`), or a preview that is already a ghost, e.g. a hand whose item the inventory has
/// none of. The preview was made the frame before, so it can't see a Shift pressed with the key.
pub fn turn_ghost(build: Option<BuildMode>, shift_now: bool, preview_ghost: bool) -> bool {
    ghost_builds(build, shift_now) || preview_ghost
}

/// Whether two mining targets are the same: both none, or the same entity (see `same_entity`).
fn same_mine(a: Option<Target>, b: Option<Target>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_entity(&a, &b),
        (None, None) => true,
        _ => false,
    }
}

/// How often held input is repeated to the bridge (it drops a walk 0.5 s after the last).
pub const REPEAT: Duration = Duration::from_millis(150);

/// The 16-way direction of the held movement keys (None: none, or they cancel out).
pub fn walk_dir(up: bool, down: bool, left: bool, right: bool) -> Option<u8> {
    let dx = right as i32 - left as i32;
    let dy = down as i32 - up as i32;
    match (dx, dy) {
        (0, -1) => Some(0),
        (1, -1) => Some(2),
        (1, 0) => Some(4),
        (1, 1) => Some(6),
        (0, 1) => Some(8),
        (-1, 1) => Some(10),
        (-1, 0) => Some(12),
        (-1, -1) => Some(14),
        _ => None,
    }
}

/// The time between two drops while the drop key is held: 10 ticks (measured in the game).
pub const DROP_EVERY: Duration = Duration::from_micros(166_667);

/// Ticks a second, as the game counts its cooldowns.
const TICKS_PER_SECOND: f64 = 60.0;

/// The use-item key held down with a capsule in the hand: a capsule is thrown at once, then again every
/// cooldown while the key is held (once it is back in range); a fish is eaten once per press.
#[derive(Default)]
pub struct UseHold {
    /// The input that started it, while it is held.
    held: Option<Input>,
    /// This press has used one already.
    used: bool,
    /// When the last one was used, over all presses.
    last: Option<Instant>,
    /// Let go before `due` saw the press: the next `due` still decides, once, and then forgets the hold.
    let_go: bool,
    /// Pressed, and `due` hasn't seen it yet.
    unseen: bool,
}

impl UseHold {
    /// The use-item input pressed. A wheel turn is never let go, so it is ignored, as is a press while another
    /// press (or the same key again) holds it.
    pub fn press(&mut self, input: Input) {
        if matches!(input, Input::WheelUp | Input::WheelDown) || (self.held.is_some() && !self.let_go) {
            return;
        }
        self.held = Some(input);
        self.used = false;
        self.let_go = false;
        self.unseen = true;
    }

    /// The use-item input let go. Only the input that started the hold ends it.
    pub fn release(&mut self, input: Input) {
        if self.held != Some(input) {
            return;
        }
        if self.unseen {
            self.let_go = true;
        } else {
            self.held = None;
        }
    }

    /// Forgets the hold (the window lost focus, the map view opened, nothing to use). The last use is kept, so the
    /// cooldown still counts.
    pub fn stop(&mut self) {
        self.held = None;
        self.let_go = false;
        self.unseen = false;
    }

    /// Nothing can be thrown now (out of range, or the cursor is outside the window). That is a pause, not a late
    /// frame: the pace starts again with the next throw. A fish stays eaten for this press.
    fn pause(&mut self, capsule: CapsuleLook) {
        if !capsule.on_self {
            self.used = false;
        }
    }

    /// The cursor is outside the window with `capsule` in the hand: a pause, and a press already let go is forgotten,
    /// so it isn't used when the cursor comes back.
    pub fn outside(&mut self, capsule: CapsuleLook) {
        self.pause(capsule);
        self.unseen = false;
        if self.let_go {
            self.held = None;
            self.let_go = false;
        }
    }

    /// Whether a use is due at `now` with `capsule` in the hand, `distance` tiles from the character to the cursor.
    /// False when not held; a fish only once per press; a thrown one only within its range and after its cooldown.
    pub fn due(&mut self, now: Instant, capsule: CapsuleLook, distance: f64) -> bool {
        self.unseen = false;
        let cooldown = Duration::from_secs_f64(capsule.cooldown.max(0.0) / TICKS_PER_SECOND);
        let in_reach = if capsule.on_self { !self.used } else { distance <= capsule.range };
        if !in_reach {
            self.pause(capsule);
        }
        let cooled = self.last.is_none_or(|last| now.saturating_duration_since(last) >= cooldown);
        let throw = self.held.is_some() && in_reach && cooled;
        if throw {
            // Late frames keep the pace: when this press has used one, the next is counted from when this one was
            // due, unless a whole further cooldown has passed (as `Controls::drop_due`).
            self.last = Some(match self.last {
                Some(last) if self.used && now.saturating_duration_since(last + cooldown) < cooldown => last + cooldown,
                _ => now,
            });
            self.used = true;
        }
        if self.let_go {
            self.held = None;
            self.let_go = false;
        }
        throw
    }
}

/// Held input, and what was last sent for it.
#[derive(Default)]
pub struct Controls {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub mine: bool,
    pub pick: bool,
    /// The map view: the movement keys pan the camera, the character stands.
    pub map: bool,
    /// The build key held, and how it was pressed.
    pub build: Option<BuildMode>,
    /// The build key was just pressed: build once at the next frame whatever the preview says.
    pub build_pressed: bool,
    /// Where the held build key last built, so a drag builds once per spot.
    pub drag: Drag,
    /// A belt drag in progress (the build key held with belts).
    pub belt_drag: Option<BeltDrag>,
    /// A pole drag in progress (the build key held with power poles in the hand).
    pub pole_drag: Option<PoleDrag>,
    /// An underground belt drag in progress (the build key held with underground belts in the hand).
    pub under_drag: Option<UndergroundDrag>,
    /// A fast transfer held down (Ctrl + click), see `FastDrag`.
    pub fast: Option<FastDrag>,
    /// A repair held down (the build key with a repair tool over a damaged building), see `RepairHold`.
    pub repair: RepairHold,
    /// The use-item key held down with a capsule in the hand, see `UseHold`.
    pub use_hold: UseHold,
    /// A paste of settings held down with an empty hand (Shift + click), see `EachEntity`.
    pub paste: Option<EachEntity>,
    /// A shoot held down: the mode it asks for and the input that started it. Set by `shoot_input`.
    pub shoot: Option<(ShootMode, Input)>,
    /// A rotate key was pressed mid-drag with belts in the hand: the turn is made in the frame, where
    /// the preview and the character's position are known. The value is whether its builds are ghosts.
    pub turn_pending: Option<bool>,
    /// The floor brush last laid (its north-west tile) while the build key is held (see `floor_brush::laid`).
    pub floor_drag: Option<[i64; 2]>,
    /// A floor drag the quickbar cut off: the next floor press lays its brush (see `bar_cuts_floor`, `floor_press`).
    pub floor_resume: bool,
    /// The floor brush last taken up (its north-west tile) while the mine key is held over a floor.
    pub floor_mine: Option<[i64; 2]>,
    /// The mine key takes up floors this frame, not ore: `due` sends no `Mine` then.
    pub floor_mining: bool,
    /// When the held drop key last dropped (see `drop_due`).
    pub drop: Option<Instant>,
    /// The last key press number given (see `next_press`), from 0.
    pub press: u32,
    /// The number of the build key press the held build's builds belong to: the bridge makes one undo of them.
    pub build_press: u32,
    /// The number of the mine key press the mining belongs to (sent with every `Mine`).
    pub mine_press: u32,
    sent_walk: Option<(Option<u8>, Instant)>,
    sent_mine: Option<(Option<Target>, Instant)>,
    /// Whether the mine last sent was for a car (see `due`): its mining is stopped once the cursor leaves it.
    sent_mine_car: bool,
    sent_pick: Option<Instant>,
    /// The shoot last sent (its mode and when), for the repeats and the one stop after it ends.
    sent_shoot: Option<(ShootMode, Instant)>,
}

impl Controls {
    /// The walk to ask for now: the held direction, None in the map view.
    pub fn walk(&self) -> Option<u8> {
        if self.map { None } else { walk_dir(self.up, self.down, self.left, self.right) }
    }

    /// Lets go of every held control (the window lost focus). What was sent is kept, so the next
    /// `due` sends the stops.
    pub fn release_all(&mut self) {
        self.up = false;
        self.down = false;
        self.left = false;
        self.right = false;
        self.mine = false;
        self.pick = false;
        self.fast = None;
        self.paste = None;
        self.shoot = None;
        self.floor_mine = None;
        self.floor_mining = false;
        self.drop = None;
        self.use_hold.stop();
        self.stop_building();
    }

    /// A shoot key pressed or let go. A press takes the mode of the shoot control it is bound to: the aim
    /// point with shoot-selected (Shift + Space), else the enemies with shoot-enemy (any modifiers). Nothing
    /// is taken while another shoot is held or in the map view. Letting go of the input that started it
    /// ends the shoot; letting go of any other input changes nothing. A wheel turn starts no shoot: it is never
    /// let go, so the shoot would never end (as the drop key does).
    pub fn shoot_input(&mut self, kb: &Keybinds, input: Input, mods: Mods, pressed: bool) {
        if !pressed {
            if self.shoot.is_some_and(|(_, started)| started == input) {
                self.shoot = None;
            }
            return;
        }
        if self.map || self.shoot.is_some() || matches!(input, Input::WheelUp | Input::WheelDown) {
            return;
        }
        if kb.pressed(Control::ShootSelected, input, mods) {
            self.shoot = Some((ShootMode::Aim, input));
        } else if kb.held(Control::ShootEnemy, input) {
            self.shoot = Some((ShootMode::Enemies, input));
        }
    }

    /// Whether a held drop is due at `now`. Then the next one is counted from when this one was due, so a late
    /// frame doesn't slow the drops. Once the drop after it is due as well (a stall), it drops one, and counts on
    /// from `now`.
    pub fn drop_due(&mut self, now: Instant) -> bool {
        let Some(last) = self.drop else { return false };
        if now.saturating_duration_since(last) < DROP_EVERY {
            return false;
        }
        let due = last + DROP_EVERY;
        let behind = now.saturating_duration_since(due);
        self.drop = Some(if behind >= DROP_EVERY { now } else { due });
        true
    }

    /// The number of a new key press: one more than the last one given.
    pub fn next_press(&mut self) -> u32 {
        self.press = self.press.wrapping_add(1);
        self.press
    }

    /// Undo or redo was pressed: a build key still held goes on as a new press. The bridge would add its next
    /// builds to the action just undone otherwise, and they couldn't be undone.
    pub fn split_build_press(&mut self) {
        if self.build.is_some() {
            self.build_press = self.next_press();
        }
    }

    /// Lets go of the build key: no build is held, and a drag's next build is due wherever it is.
    pub fn stop_building(&mut self) {
        self.build = None;
        self.build_pressed = false;
        self.drag.stop();
        self.belt_drag = None;
        self.pole_drag = None;
        self.under_drag = None;
        self.turn_pending = None;
        self.floor_drag = None;
        self.floor_resume = false;
    }

    /// The quickbar took the mouse (`over_bar`): a floor drag is forgotten, so nothing is joined across the bar.
    /// The mouse's way back in, with the build key still held, lays the floor's brush as a press does (see
    /// `floor_press`). A floor mine taken up under the mine key is forgotten too, whether or not a drag was, so
    /// the way back in takes only its own brush.
    pub fn bar_cuts_floor(&mut self, over_bar: bool) {
        if !over_bar {
            return;
        }
        if self.floor_drag.take().is_some() {
            self.floor_resume = true;
        }
        self.floor_mine = None;
    }

    /// Whether the floor brush is laid as a press this frame: the build key was just pressed, or the bar cut off
    /// a floor drag (`bar_cuts_floor`). Both are used up.
    pub fn floor_press(&mut self) -> bool {
        let pressed = std::mem::take(&mut self.build_pressed);
        let resumed = std::mem::take(&mut self.floor_resume);
        pressed || resumed
    }

    /// A build input pressed or let go (not in the map view: the map view has no building). A press
    /// starts the build mode its modifiers name; a release of any build key stops building.
    pub fn build_input(&mut self, kb: &Keybinds, input: Input, mods: Mods, pressed: bool) {
        if !pressed {
            let held =
                [Control::Build, Control::BuildGhost, Control::SuperForcedBuild].into_iter().any(|c| kb.held(c, input));
            if held {
                self.stop_building();
            }
        } else if !self.map
            && let Some(mode) = build_mode(kb, input, mods)
        {
            self.build = Some(mode);
            self.build_pressed = true;
            self.build_press = self.next_press();
        }
    }

    /// The commands due at `now` given the walk, the hovered target, the cursor's offset from the
    /// character and the aim point (tiles), updating what was sent. `over_bar`: the mouse is over the quickbar,
    /// so the mine waits (a mine sent before is stopped once, and the held key starts it again after the bar).
    /// `car`: whether the target is a car (by its prototype's type). The bridge goes on mining a car when the mine
    /// is repeated without it, so when the cursor leaves the car being mined, one stop is sent and the press goes on.
    /// The bridge gets the held walk even while mining: it goes on once mining stops, as in Factorio.
    pub fn due(
        &mut self,
        now: Instant,
        target: Option<Target>,
        offset: [f64; 2],
        aim: [f64; 2],
        over_bar: bool,
        car: bool,
    ) -> Vec<Command> {
        let w = self.walk();
        let mut out = Vec::new();
        let repeat = |t: Instant| now.saturating_duration_since(t) >= REPEAT;

        match self.sent_walk {
            Some((last, t)) if last == w => {
                if w.is_some() && repeat(t) {
                    out.push(Command::Walk { dir: w });
                    self.sent_walk = Some((w, now));
                }
            }
            None if w.is_none() => {}
            _ => {
                out.push(Command::Walk { dir: w });
                self.sent_walk = Some((w, now));
            }
        }

        if self.mine && !self.floor_mining && !over_bar {
            let last = self.sent_mine.and_then(|(last, _)| last);
            if self.sent_mine_car && !same_mine(last, target) {
                out.push(Command::MineStop);
                self.sent_mine = None;
            }
            let due = match self.sent_mine {
                Some((last, t)) => !same_mine(last, target) || repeat(t),
                None => true,
            };
            if due {
                out.push(Command::Mine { target, offset, press: self.mine_press });
                self.sent_mine = Some((target, now));
                self.sent_mine_car = car;
            }
        } else if self.sent_mine.take().is_some() {
            self.sent_mine_car = false;
            out.push(Command::MineStop);
        }

        if self.pick {
            if self.sent_pick.is_none_or(repeat) {
                out.push(Command::Pickup);
                self.sent_pick = Some(now);
            }
        } else if self.sent_pick.take().is_some() {
            out.push(Command::PickupStop);
        }

        // A new mode is sent at once, the same one again every REPEAT; letting go sends one stop.
        match (self.shoot.map(|(mode, _)| mode), self.sent_shoot) {
            (Some(mode), Some((last, t))) if last == mode => {
                if repeat(t) {
                    out.push(Command::Shoot { mode: Some(mode), x: aim[0], y: aim[1] });
                    self.sent_shoot = Some((mode, now));
                }
            }
            (Some(mode), _) => {
                out.push(Command::Shoot { mode: Some(mode), x: aim[0], y: aim[1] });
                self.sent_shoot = Some((mode, now));
            }
            (None, Some(_)) => {
                out.push(Command::Shoot { mode: None, x: aim[0], y: aim[1] });
                self.sent_shoot = None;
            }
            (None, None) => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::MouseButton;
    use winit::keyboard::KeyCode;

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    fn tgt(unit: u64) -> Target {
        Target { unit, proto: 1, x: 0, y: 0 }
    }

    #[test]
    fn a_fast_drag_sends_each_entity_once_as_the_cursor_comes_to_it() {
        let mut d = FastDrag::start(false, Some(ItemId::normal("explosives")));
        assert_eq!(d.due(Some(tgt(1))), Some(tgt(1)));
        assert_eq!(d.due(Some(tgt(1))), None, "still on the same entity");
        assert_eq!(d.due(None), None, "over nothing changes nothing");
        assert_eq!(d.due(Some(tgt(1))), None, "still the same entity after nothing");
        assert_eq!(d.due(Some(tgt(2))), Some(tgt(2)));
        assert_eq!(d.due(Some(tgt(1))), Some(tgt(1)), "back on an entity after another one");
        assert!(!d.started, "nothing sent yet: the caller sets it");
    }

    #[test]
    fn a_held_repair_is_sent_for_a_new_building_and_again_every_150_ms() {
        let t0 = Instant::now();
        let mut r = RepairHold::default();
        assert_eq!(r.due(t0, Some(tgt(1))), Some(Some(tgt(1))), "a new building at once");
        assert_eq!(r.due(ms(t0, 100), Some(tgt(1))), None, "the same one, before 150 ms");
        assert_eq!(r.due(ms(t0, 150), Some(tgt(1))), Some(Some(tgt(1))), "again at 150 ms");
        assert_eq!(r.due(ms(t0, 160), Some(tgt(2))), Some(Some(tgt(2))), "another building at once");
        assert_eq!(r.due(ms(t0, 170), Some(tgt(1))), Some(Some(tgt(1))), "and back to the first at once");
    }

    #[test]
    fn letting_go_or_leaving_the_building_stops_once() {
        let t0 = Instant::now();
        let mut r = RepairHold::default();
        assert_eq!(r.due(t0, None), None, "nothing held, nothing to stop");
        r.due(t0, Some(tgt(1)));
        assert_eq!(r.due(ms(t0, 10), None), Some(None), "the stop, once");
        assert_eq!(r.due(ms(t0, 20), None), None);
        assert_eq!(r.due(ms(t0, 30), Some(tgt(1))), Some(Some(tgt(1))), "a new repair after a stop");
    }

    #[test]
    fn fast_mode_tells_transfer_from_split_and_a_plain_click() {
        let kb = Keybinds::parse("");
        let ctrl = Mods { control: true, ..Mods::default() };
        let right = Input::Mouse(MouseButton::Right);
        assert_eq!(fast_mode(&kb, left(), ctrl), Some(false));
        assert_eq!(fast_mode(&kb, right, ctrl), Some(true));
        assert_eq!(fast_mode(&kb, left(), Mods::default()), None);
        assert_eq!(fast_mode(&kb, right, Mods::default()), None);
    }

    #[test]
    fn a_held_drop_is_due_every_ten_ticks() {
        let t0 = Instant::now();
        let us = |n: u64| t0 + Duration::from_micros(n);
        let mut c = Controls { drop: Some(t0), ..Default::default() };
        assert!(!c.drop_due(us(166_666)), "not before 10 ticks");
        assert!(c.drop_due(us(166_667)), "once at 10 ticks");
        assert!(!c.drop_due(us(166_668)), "the next is 10 ticks on");
    }

    #[test]
    fn a_held_drop_gives_six_a_second_at_sixty_frames() {
        let t0 = Instant::now();
        let mut c = Controls { drop: Some(t0), ..Default::default() };
        // The press dropped at t0; the frames after it, 60 a second.
        let drops = (1..=60).filter(|&i| c.drop_due(t0 + Duration::from_micros(16_667 * i))).count();
        assert_eq!(drops, 6);
    }

    #[test]
    fn a_stall_drops_one_item_and_counts_on_from_it() {
        let t0 = Instant::now();
        let mut c = Controls { drop: Some(t0), ..Default::default() };
        for stall in [Duration::from_millis(450), Duration::from_secs(1)] {
            let late = t0 + stall;
            c.drop = Some(t0);
            assert!(c.drop_due(late));
            assert!(!c.drop_due(late), "one drop for the stall");
            assert!(!c.drop_due(late + Duration::from_micros(166_666)));
            assert!(c.drop_due(late + Duration::from_micros(166_667)));
        }
    }

    #[test]
    fn release_all_stops_a_held_drop() {
        let t0 = Instant::now();
        let mut c = Controls { drop: Some(t0), ..Default::default() };
        c.release_all();
        assert!(!c.drop_due(t0 + Duration::from_secs(1)));
        assert_eq!(c.drop, None);
    }

    #[test]
    fn stop_building_and_release_all_clear_the_floor_drags() {
        let drags = || Controls {
            build: Some(BuildMode::Normal),
            floor_drag: Some([1, 2]),
            floor_mine: Some([3, 4]),
            floor_mining: true,
            ..Default::default()
        };
        let mut c = drags();
        c.stop_building();
        assert_eq!(c.floor_drag, None);
        assert_eq!((c.floor_mine, c.floor_mining), (Some([3, 4]), true), "the mine drag is the mine key's");
        let mut c = drags();
        c.release_all();
        assert_eq!((c.floor_drag, c.floor_mine, c.floor_mining), (None, None, false));
    }

    #[test]
    fn a_floor_under_the_mine_key_sends_no_mine_and_stops_one_sent_before() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, floor_mining: true, ..Default::default() };
        assert!(c.due(t0, Some(tgt(1)), [0.0, 0.0], [0.0; 2], false, false).is_empty(), "no mine for a floor");
        c.floor_mining = false;
        let sent = c.due(ms(t0, 10), Some(tgt(1)), [0.0, 0.0], [0.0; 2], false, false);
        assert!(matches!(sent.as_slice(), [Command::Mine { .. }]));
        c.floor_mining = true;
        let sent = c.due(ms(t0, 20), Some(tgt(1)), [0.0, 0.0], [0.0; 2], false, false);
        assert!(matches!(sent.as_slice(), [Command::MineStop]), "the mine before is stopped");
        assert!(c.due(ms(t0, 30), Some(tgt(1)), [0.0, 0.0], [0.0; 2], false, false).is_empty());
    }

    #[test]
    fn mines_is_the_mine_control_except_for_a_fast_transfer() {
        let kb = Keybinds::parse("");
        let right = Input::Mouse(MouseButton::Right);
        let ctrl = Mods { control: true, ..Mods::default() };
        assert!(mines(&kb, right, Mods::default()), "a plain right click mines");
        assert!(!mines(&kb, right, shift()), "Shift + right click copies settings, it doesn't mine");
        assert!(!mines(&kb, right, ctrl), "Ctrl + right click is a split");
        assert!(!mines(&kb, left(), Mods::default()));
    }

    #[test]
    fn mining_with_another_key_keeps_shift() {
        let kb = Keybinds::parse("[controls]\nmine=G\n");
        let g = Input::Key(KeyCode::KeyG);
        assert!(mines(&kb, g, shift()), "Shift + G still mines");
        assert!(mines(&kb, g, Mods::default()));
    }

    #[test]
    fn each_entity_is_due_once_as_the_cursor_comes_to_it() {
        let mut each = EachEntity::default();
        assert_eq!(each.due(Some(tgt(1))), Some(tgt(1)));
        assert_eq!(each.due(Some(tgt(1))), None, "still on the same entity");
        assert_eq!(each.due(None), None, "over nothing changes nothing");
        assert_eq!(each.due(Some(tgt(1))), None, "still the same entity after nothing");
        assert_eq!(each.due(Some(tgt(2))), Some(tgt(2)));
        assert_eq!(each.due(Some(tgt(1))), Some(tgt(1)), "back on an entity after another one");
    }

    #[test]
    fn a_moving_entity_with_the_same_unit_is_due_once() {
        let at = |unit, x| Target { unit, proto: 1, x, y: 0 };
        let mut each = EachEntity::default();
        assert_eq!(each.due(Some(at(7, 0))), Some(at(7, 0)));
        assert_eq!(each.due(Some(at(7, 5))), None, "the same car, moved on");
        assert_eq!(each.due(Some(at(8, 5))), Some(at(8, 5)), "another one");
        let mut unitless = EachEntity::default();
        assert_eq!(unitless.due(Some(at(0, 0))), Some(at(0, 0)));
        assert_eq!(unitless.due(Some(at(0, 5))), Some(at(0, 5)), "without a unit, another place is another entity");
    }

    #[test]
    fn a_car_being_mined_is_stopped_once_when_the_cursor_leaves_it() {
        let t0 = Instant::now();
        let at = |unit, x| Target { unit, proto: 1, x, y: 0 };
        let mut c = Controls { mine: true, ..Default::default() };
        let v = c.due(t0, Some(at(5, 0)), [0.0; 2], [0.0; 2], false, true);
        assert!(matches!(v[..], [Command::Mine { target: Some(t), .. }] if t.unit == 5));
        assert!(c.due(ms(t0, 10), Some(at(5, 0)), [0.0; 2], [0.0; 2], false, true).is_empty());
        assert!(c.due(ms(t0, 20), Some(at(5, 40)), [0.0; 2], [0.0; 2], false, true).is_empty(), "the car, moved on");
        let v = c.due(ms(t0, 30), None, [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(v[..], [Command::MineStop, Command::Mine { target: None, .. }]), "one stop, then the press");
        assert!(c.due(ms(t0, 40), None, [0.0; 2], [0.0; 2], false, false).is_empty(), "no more stops");
    }

    #[test]
    fn a_car_being_mined_is_stopped_for_another_car_and_a_building_is_not() {
        let t0 = Instant::now();
        let at = |unit| Target { unit, proto: 1, x: 0, y: 0 };
        let mut c = Controls { mine: true, ..Default::default() };
        c.due(t0, Some(at(5)), [0.0; 2], [0.0; 2], false, true);
        let v = c.due(ms(t0, 10), Some(at(6)), [0.0; 2], [0.0; 2], false, true);
        assert!(matches!(v[..], [Command::MineStop, Command::Mine { target: Some(t), .. }] if t.unit == 6));
        let mut b = Controls { mine: true, ..Default::default() };
        b.due(t0, Some(at(1)), [0.0; 2], [0.0; 2], false, false);
        let v = b.due(ms(t0, 10), None, [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(v[..], [Command::Mine { target: None, .. }]), "a building left: as before, no stop");
    }

    #[test]
    fn a_held_mine_on_a_moving_car_repeats_at_repeat_and_sends_the_newest_place() {
        let t0 = Instant::now();
        let at = |x| Target { unit: 5, proto: 1, x, y: 0 };
        let mut c = Controls { mine: true, ..Default::default() };
        c.due(t0, Some(at(0)), [0.0; 2], [0.0; 2], false, true);
        assert!(c.due(ms(t0, 50), Some(at(100)), [0.0; 2], [0.0; 2], false, true).is_empty(), "same car: not due");
        let v = c.due(ms(t0, 160), Some(at(200)), [0.0; 2], [0.0; 2], false, true);
        assert!(matches!(v[..], [Command::Mine { target: Some(t), .. }] if t.x == 200), "at REPEAT, the newest place");
    }

    #[test]
    fn release_all_lets_go_of_a_paste() {
        let mut c = Controls { paste: Some(EachEntity::default()), ..Default::default() };
        c.release_all();
        assert!(c.paste.is_none());
    }

    #[test]
    fn release_all_lets_go_of_a_fast_drag() {
        let mut c = Controls { fast: Some(FastDrag::start(true, None)), ..Default::default() };
        c.release_all();
        assert!(c.fast.is_none());
    }

    #[test]
    fn directions() {
        assert_eq!(walk_dir(true, false, false, false), Some(0));
        assert_eq!(walk_dir(true, false, false, true), Some(2));
        assert_eq!(walk_dir(false, true, true, false), Some(10));
        assert_eq!(walk_dir(true, true, false, false), None);
        assert_eq!(walk_dir(false, false, true, false), Some(12));
    }

    #[test]
    fn walk_is_sent_on_change_and_repeated() {
        let t0 = Instant::now();
        let mut c = Controls { up: true, ..Default::default() };
        let walk = |d| vec![Command::Walk { dir: d }];
        let got = |v: Vec<Command>| format!("{v:?}");
        assert_eq!(got(c.due(t0, None, [0.0; 2], [0.0; 2], false, false)), got(walk(Some(0))));
        assert!(c.due(ms(t0, 100), None, [0.0; 2], [0.0; 2], false, false).is_empty());
        assert_eq!(got(c.due(ms(t0, 160), None, [0.0; 2], [0.0; 2], false, false)), got(walk(Some(0))));
        c.up = false;
        assert_eq!(got(c.due(ms(t0, 200), None, [0.0; 2], [0.0; 2], false, false)), got(walk(None)));
        assert!(c.due(ms(t0, 400), None, [0.0; 2], [0.0; 2], false, false).is_empty());
    }

    #[test]
    fn map_view_stands_still() {
        let t0 = Instant::now();
        let mut c = Controls { up: true, ..Default::default() };
        assert_eq!(c.due(t0, None, [0.0; 2], [0.0; 2], false, false).len(), 1);
        c.map = true;
        assert_eq!(c.walk(), None);
        let v = c.due(ms(t0, 10), None, [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(v[..], [Command::Walk { dir: None }]));
        assert!(c.due(ms(t0, 500), None, [0.0; 2], [0.0; 2], false, false).is_empty());
    }

    #[test]
    fn mine_follows_the_target_and_stops() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, ..Default::default() };
        let v = c.due(t0, Some(tgt(1)), [1.0, 2.0], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { target: Some(t), .. }] if t.unit == 1));
        assert!(c.due(ms(t0, 20), Some(tgt(1)), [1.0, 2.0], [0.0; 2], false, false).is_empty());
        let v = c.due(ms(t0, 50), Some(tgt(2)), [1.0, 2.0], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { target: Some(t), .. }] if t.unit == 2));
        c.mine = false;
        let v = c.due(ms(t0, 60), None, [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(v[..], [Command::MineStop]));
        assert!(c.due(ms(t0, 70), None, [0.0; 2], [0.0; 2], false, false).is_empty());
    }

    #[test]
    fn pick_repeats_and_stops() {
        let t0 = Instant::now();
        let mut c = Controls { pick: true, ..Default::default() };
        assert!(matches!(c.due(t0, None, [0.0; 2], [0.0; 2], false, false)[..], [Command::Pickup]));
        assert!(c.due(ms(t0, 100), None, [0.0; 2], [0.0; 2], false, false).is_empty());
        assert!(matches!(c.due(ms(t0, 150), None, [0.0; 2], [0.0; 2], false, false)[..], [Command::Pickup]));
        c.pick = false;
        assert!(matches!(c.due(ms(t0, 160), None, [0.0; 2], [0.0; 2], false, false)[..], [Command::PickupStop]));
        assert!(c.due(ms(t0, 200), None, [0.0; 2], [0.0; 2], false, false).is_empty());
    }

    fn left() -> Input {
        Input::Mouse(MouseButton::Left)
    }

    fn shift() -> Mods {
        Mods { shift: true, ..Mods::default() }
    }

    fn ctrl_shift() -> Mods {
        Mods { shift: true, control: true, alt: false }
    }

    #[test]
    fn build_mode_follows_the_modifiers() {
        let kb = Keybinds::parse("");
        assert_eq!(build_mode(&kb, left(), ctrl_shift()), Some(BuildMode::SuperForced));
        assert_eq!(build_mode(&kb, left(), shift()), Some(BuildMode::Ghost));
        assert_eq!(build_mode(&kb, left(), Mods::default()), Some(BuildMode::Normal));
        assert_eq!(build_mode(&kb, Input::Mouse(MouseButton::Right), Mods::default()), None);
    }

    #[test]
    fn ghost_builds_follows_the_mode_and_shift() {
        assert!(!ghost_builds(None, false));
        assert!(ghost_builds(None, true));
        assert!(!ghost_builds(Some(BuildMode::Normal), false));
        assert!(ghost_builds(Some(BuildMode::Normal), true));
        assert!(ghost_builds(Some(BuildMode::Ghost), false));
        assert!(ghost_builds(Some(BuildMode::SuperForced), false));
    }

    #[test]
    fn a_turn_is_ghosts_with_shift_at_the_press_or_a_ghost_preview() {
        assert!(!turn_ghost(Some(BuildMode::Normal), false, false));
        assert!(turn_ghost(Some(BuildMode::Normal), true, false), "Shift pressed with the key");
        assert!(turn_ghost(Some(BuildMode::Normal), false, true), "no items: the preview is a ghost");
        assert!(turn_ghost(Some(BuildMode::Ghost), false, false));
    }

    #[test]
    fn a_press_starts_building_and_a_release_stops_it() {
        let kb = Keybinds::parse("");
        let mut c = Controls::default();
        c.build_input(&kb, left(), Mods::default(), true);
        assert_eq!(c.build, Some(BuildMode::Normal));
        assert!(c.build_pressed);

        c.build_pressed = false;
        c.drag.built([0.0, 0.0, 1.0, 1.0]);
        c.build_input(&kb, left(), Mods::default(), false);
        assert_eq!(c.build, None);
        assert!(!c.build_pressed);
        assert!(c.drag.due([0.0, 0.0, 1.0, 1.0]), "the drag starts again after a release");
    }

    #[test]
    fn an_undo_mid_drag_gives_the_rest_of_the_drag_a_new_number() {
        let mut c = Controls { build: Some(BuildMode::Normal), press: 4, build_press: 4, ..Default::default() };
        c.split_build_press();
        assert_eq!(c.build_press, 5);
        assert!(c.build.is_some(), "the drag goes on");
        c.stop_building();
        c.split_build_press();
        assert_eq!(c.build_press, 5, "nothing held, nothing to split");
    }

    #[test]
    fn a_build_press_numbers_its_drag_and_the_next_press_another() {
        let kb = Keybinds::parse("");
        let mut c = Controls::default();
        c.build_input(&kb, left(), Mods::default(), true);
        let first = c.build_press;
        assert_ne!(first, 0);
        c.build_input(&kb, left(), Mods::default(), false);
        assert_eq!(c.build_press, first, "the release keeps the drag's number");
        c.build_input(&kb, left(), Mods::default(), true);
        assert_ne!(c.build_press, first, "the next press has another");
    }

    #[test]
    fn over_the_bar_a_held_mine_stops_once_and_starts_again_after() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, mine_press: 3, ..Default::default() };
        let v = c.due(t0, Some(tgt(1)), [1.0, 0.0], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { press: 3, .. }]));
        // Over the bar: the mine is stopped once, and no mine goes while the mouse is there.
        let v = c.due(ms(t0, 10), None, [0.0; 2], [0.0; 2], true, false);
        assert!(matches!(&v[..], [Command::MineStop]));
        assert!(c.due(ms(t0, 20), None, [0.0; 2], [0.0; 2], true, false).is_empty());
        assert!(
            c.due(ms(t0, 2000), None, [0.0; 2], [0.0; 2], true, false).is_empty(),
            "not even after the repeat time"
        );
        assert!(c.mine, "the mine key is still held");
        // Off the bar, with the key still held: mining starts again, with the same press.
        let v = c.due(ms(t0, 2010), Some(tgt(1)), [1.0, 0.0], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { press: 3, .. }]));
    }

    #[test]
    fn a_mine_never_sent_over_the_bar_sends_no_stop() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, ..Default::default() };
        assert!(c.due(t0, None, [0.0; 2], [0.0; 2], true, false).is_empty());
    }

    #[test]
    fn a_floor_drag_cut_off_by_the_bar_lays_as_a_press_when_the_mouse_is_back() {
        let mut c = Controls { build: Some(BuildMode::Normal), floor_drag: Some([1, 2]), ..Default::default() };
        c.bar_cuts_floor(false);
        assert_eq!(c.floor_drag, Some([1, 2]), "off the bar nothing changes");
        assert!(!c.floor_resume);
        c.bar_cuts_floor(true);
        assert_eq!(c.floor_drag, None, "the drag is forgotten, so nothing is joined across the bar");
        assert!(c.floor_press(), "back on the ground the brush is laid as a press");
        assert!(!c.floor_press(), "used up");
    }

    #[test]
    fn the_bar_forgets_a_floor_mine_so_the_way_back_in_takes_only_its_own_brush() {
        // A floor mine with no laying drag: the bar still forgets it, and nothing is resumed.
        let mut c = Controls { floor_mine: Some([3, 4]), mine: true, ..Default::default() };
        c.bar_cuts_floor(false);
        assert_eq!(c.floor_mine, Some([3, 4]), "off the bar nothing changes");
        c.bar_cuts_floor(true);
        assert_eq!(c.floor_mine, None);
        assert!(!c.floor_press(), "no laying drag, so no resume");
        assert!(c.mine, "the mine key is still held");
    }

    #[test]
    fn a_floor_press_is_the_build_press_or_the_resume_and_letting_go_forgets_the_resume() {
        let mut c = Controls { build_pressed: true, ..Default::default() };
        assert!(c.floor_press());
        assert!(!c.floor_press());
        let mut c = Controls {
            build: Some(BuildMode::Normal),
            floor_drag: Some([0, 0]),
            floor_resume: true,
            ..Default::default()
        };
        c.stop_building();
        assert!(!c.floor_press(), "letting go of the build key forgets a cut-off drag");
    }

    #[test]
    fn every_mine_carries_the_mine_press() {
        let t0 = Instant::now();
        let mut c = Controls { mine: true, mine_press: 5, ..Default::default() };
        let v = c.due(t0, Some(tgt(1)), [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { press: 5, .. }]));
        let mut c = Controls { mine: true, mine_press: 6, ..Default::default() };
        let v = c.due(t0, None, [0.0; 2], [0.0; 2], false, false);
        assert!(matches!(&v[..], [Command::Mine { press: 6, target: None, .. }]));
    }

    #[test]
    fn the_map_view_does_not_build_and_release_all_stops() {
        let kb = Keybinds::parse("");
        let mut c = Controls { map: true, ..Default::default() };
        c.build_input(&kb, left(), Mods::default(), true);
        assert_eq!(c.build, None);

        let mut c = Controls::default();
        c.build_input(&kb, left(), shift(), true);
        assert_eq!(c.build, Some(BuildMode::Ghost));
        c.release_all();
        assert_eq!(c.build, None);
        assert!(!c.build_pressed);
    }

    #[test]
    fn a_held_build_key_is_released_whatever_the_modifiers() {
        let kb = Keybinds::parse("");
        let mut c = Controls::default();
        c.build_input(&kb, left(), ctrl_shift(), true);
        assert_eq!(c.build, Some(BuildMode::SuperForced));
        c.build_input(&kb, left(), Mods::default(), false);
        assert_eq!(c.build, None, "the release counts without the modifiers");
    }

    #[test]
    fn a_press_builds_whatever_the_verdict() {
        let drag = Drag::default();
        let fp = [0.0, 0.0, 1.0, 1.0];
        assert!(build_due(true, Verdict::Blocked, &drag, fp));
        assert!(build_due(true, Verdict::TooFar, &drag, fp));
        assert!(build_due(true, Verdict::Buildable, &drag, fp));
    }

    #[test]
    fn a_drag_builds_only_where_buildable() {
        let drag = Drag::default();
        let fp = [0.0, 0.0, 1.0, 1.0];
        assert!(!build_due(false, Verdict::Blocked, &drag, fp));
        assert!(!build_due(false, Verdict::TooFar, &drag, fp));
        assert!(build_due(false, Verdict::Buildable, &drag, fp), "nothing built yet");
    }

    #[test]
    fn a_drag_waits_on_overlap_and_goes_on_when_touching() {
        let mut drag = Drag::default();
        drag.built([0.0, 0.0, 1.0, 1.0]);
        assert!(!build_due(false, Verdict::Buildable, &drag, [0.5, 0.0, 1.5, 1.0]), "overlaps the last");
        assert!(build_due(false, Verdict::Buildable, &drag, [1.0, 0.0, 2.0, 1.0]), "only touches the last");
    }

    fn space() -> Input {
        Input::Key(KeyCode::Space)
    }

    fn ctrl_only() -> Mods {
        Mods { control: true, ..Mods::default() }
    }

    /// The modes of the `shoot` commands in `v`, in order (None for a stop).
    fn shots(v: &[Command]) -> Vec<Option<ShootMode>> {
        v.iter()
            .filter_map(|c| match c {
                Command::Shoot { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_shoot_press_sends_at_once_and_again_after_repeat_then_one_stop() {
        let kb = Keybinds::parse("");
        let mut c = Controls::default();
        let t0 = Instant::now();
        c.shoot_input(&kb, space(), Mods::default(), true);
        assert_eq!(shots(&c.due(t0, None, [0.0; 2], [0.0; 2], false, false)), [Some(ShootMode::Enemies)]);
        assert!(shots(&c.due(ms(t0, 100), None, [0.0; 2], [0.0; 2], false, false)).is_empty(), "not before REPEAT");
        assert_eq!(shots(&c.due(ms(t0, 150), None, [0.0; 2], [0.0; 2], false, false)), [Some(ShootMode::Enemies)]);
        c.shoot_input(&kb, space(), Mods::default(), false);
        assert_eq!(shots(&c.due(ms(t0, 160), None, [0.0; 2], [0.0; 2], false, false)), [None]);
        assert!(shots(&c.due(ms(t0, 300), None, [0.0; 2], [0.0; 2], false, false)).is_empty(), "one stop only");
    }

    #[test]
    fn shift_space_aims_at_the_cursor_and_ctrl_space_shoots_at_enemies() {
        let kb = Keybinds::parse("");
        let t0 = Instant::now();
        let mut c = Controls::default();
        c.shoot_input(&kb, space(), Mods { shift: true, ..Mods::default() }, true);
        let v = c.due(t0, None, [0.0; 2], [-8.5, 0.25], false, false);
        assert!(matches!(&v[..], [Command::Shoot { mode: Some(ShootMode::Aim), x, y }] if *x == -8.5 && *y == 0.25));
        let mut c = Controls::default();
        c.shoot_input(&kb, space(), ctrl_only(), true);
        assert_eq!(shots(&c.due(t0, None, [0.0; 2], [0.0; 2], false, false)), [Some(ShootMode::Enemies)]);
    }

    #[test]
    fn a_wheel_turn_starts_no_shoot_even_when_bound_to_one() {
        let kb = Keybinds::parse("[controls]\nshoot-enemy=mouse-wheel-up\n");
        let mut c = Controls::default();
        c.shoot_input(&kb, Input::WheelUp, Mods::default(), true);
        assert_eq!(c.shoot, None, "a wheel is never let go, so it starts nothing");
        assert!(shots(&c.due(Instant::now(), None, [0.0; 2], [0.0; 2], false, false)).is_empty());
    }

    #[test]
    fn letting_go_of_shift_mid_hold_changes_nothing_until_space_is_let_go() {
        let kb = Keybinds::parse("");
        let t0 = Instant::now();
        let mut c = Controls::default();
        c.shoot_input(&kb, space(), Mods { shift: true, ..Mods::default() }, true);
        c.shoot_input(&kb, Input::Key(KeyCode::ShiftLeft), Mods::default(), false);
        assert_eq!(c.shoot, Some((ShootMode::Aim, space())));
        assert_eq!(shots(&c.due(t0, None, [0.0; 2], [0.0; 2], false, false)), [Some(ShootMode::Aim)]);
        c.shoot_input(&kb, space(), Mods::default(), false);
        assert_eq!(c.shoot, None);
        assert_eq!(shots(&c.due(ms(t0, 10), None, [0.0; 2], [0.0; 2], false, false)), [None]);
    }

    #[test]
    fn a_shoot_press_in_the_map_view_or_during_another_shoot_takes_nothing() {
        let kb = Keybinds::parse("");
        let mut c = Controls { map: true, ..Default::default() };
        c.shoot_input(&kb, space(), Mods::default(), true);
        assert_eq!(c.shoot, None);
        c.map = false;
        c.shoot_input(&kb, space(), Mods::default(), true);
        c.shoot_input(&kb, space(), Mods { shift: true, ..Mods::default() }, true);
        assert_eq!(c.shoot, Some((ShootMode::Enemies, space())));
    }

    fn grenade() -> CapsuleLook {
        CapsuleLook { on_self: false, range: 15.0, cooldown: 30.0 }
    }

    fn fish() -> CapsuleLook {
        CapsuleLook { on_self: true, range: 0.0, cooldown: 30.0 }
    }

    #[test]
    fn a_held_capsule_is_thrown_at_the_press_then_every_cooldown() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0), "at the press");
        assert!(!h.due(ms(t0, 16), g, 5.0), "not before the cooldown");
        assert!(h.due(ms(t0, 500), g, 5.0), "at 30 ticks");
        assert!(!h.due(ms(t0, 700), g, 5.0));
        assert!(h.due(ms(t0, 1000), g, 5.0), "at 60 ticks");
    }

    #[test]
    fn nothing_is_thrown_out_of_range_and_one_is_thrown_at_once_back_in_range() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0));
        assert!(!h.due(ms(t0, 100), g, 16.0), "out of range");
        assert!(!h.due(ms(t0, 800), g, 16.0));
        assert!(h.due(ms(t0, 900), g, 15.0), "back in range (15 is in) at once, the cooldown passed");
        assert!(h.due(ms(t0, 1400), g, 5.0), "and held on");
    }

    #[test]
    fn after_a_pause_out_of_range_the_next_throw_waits_a_whole_cooldown() {
        let t0 = Instant::now();
        let mut h = UseHold::default();
        let g = CapsuleLook { on_self: false, range: 15.0, cooldown: 30.0 };
        h.press(Input::Mouse(MouseButton::Right));
        assert!(h.due(ms(t0, 0), g, 5.0));
        assert!(!h.due(ms(t0, 850), g, 16.0), "out of range");
        assert!(h.due(ms(t0, 900), g, 5.0), "at once back in range");
        assert!(!h.due(ms(t0, 1300), g, 5.0), "not a catch-up throw");
        assert!(h.due(ms(t0, 1400), g, 5.0));
    }

    #[test]
    fn a_cursor_outside_the_window_pauses_and_drops_a_press_let_go_there() {
        let t0 = Instant::now();
        let right = Input::Mouse(MouseButton::Right);
        let grenade = CapsuleLook { on_self: false, range: 15.0, cooldown: 30.0 };
        let fish = CapsuleLook { on_self: true, range: 0.0, cooldown: 30.0 };
        let mut h = UseHold::default();
        h.press(right);
        assert!(h.due(ms(t0, 0), grenade, 5.0));
        h.outside(grenade);
        assert!(h.due(ms(t0, 850), grenade, 5.0), "back in the window, still held");
        assert!(!h.due(ms(t0, 1300), grenade, 5.0), "not a catch-up throw");
        assert!(h.due(ms(t0, 1350), grenade, 5.0));
        let mut h = UseHold::default();
        h.press(right);
        h.release(right);
        h.outside(grenade);
        assert!(!h.due(ms(t0, 3000), grenade, 5.0), "let go outside: forgotten");
        let mut h = UseHold::default();
        h.press(right);
        assert!(h.due(ms(t0, 0), fish, 0.0));
        h.outside(fish);
        assert!(!h.due(ms(t0, 2000), fish, 0.0), "one fish a press");
    }

    #[test]
    fn a_press_within_the_cooldown_of_the_last_throw_waits_for_it() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0));
        h.release(left());
        h.press(left());
        assert!(!h.due(ms(t0, 100), g, 5.0), "second press waits");
        assert!(h.due(ms(t0, 500), g, 5.0));
    }

    #[test]
    fn a_fish_is_eaten_once_per_press_even_held() {
        let t0 = Instant::now();
        let f = fish();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, f, 0.0));
        assert!(!h.due(ms(t0, 600), f, 0.0), "held: no second fish");
        h.release(left());
        h.press(left());
        assert!(h.due(ms(t0, 700), f, 0.0), "a new press eats one");
        assert!(!h.due(ms(t0, 1400), f, 0.0));
    }

    #[test]
    fn a_press_and_release_before_the_first_due_throws_one() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        h.release(left());
        assert!(h.due(t0, g, 5.0), "a click shorter than a frame still throws");
        assert!(!h.due(ms(t0, 1000), g, 5.0), "only one");
        let f = fish();
        let mut h = UseHold::default();
        h.press(left());
        h.release(left());
        assert!(h.due(t0, f, 0.0));
        assert!(!h.due(ms(t0, 1000), f, 0.0));
    }

    #[test]
    fn a_wheel_turn_is_ignored() {
        let t0 = Instant::now();
        let mut h = UseHold::default();
        h.press(Input::WheelUp);
        assert!(!h.due(t0, grenade(), 5.0));
        h.press(Input::WheelDown);
        assert!(!h.due(ms(t0, 100), grenade(), 5.0));
    }

    #[test]
    fn letting_go_by_another_input_does_not_stop_the_hold() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0));
        h.release(Input::Key(KeyCode::KeyG));
        assert!(h.due(ms(t0, 500), g, 5.0));
        h.release(left());
        assert!(!h.due(ms(t0, 1000), g, 5.0), "the input that started it stops it");
    }

    #[test]
    fn a_stop_ends_the_hold_but_keeps_the_cooldown() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0));
        h.stop();
        assert!(!h.due(ms(t0, 1000), g, 5.0), "stopped: nothing");
        h.press(left());
        assert!(!h.due(ms(t0, 100), g, 5.0), "the cooldown of the last throw still counts");
        assert!(h.due(ms(t0, 500), g, 5.0));
    }

    #[test]
    fn late_frames_keep_the_pace_and_a_long_stall_counts_on_from_it() {
        let t0 = Instant::now();
        let g = grenade();
        let mut h = UseHold::default();
        h.press(left());
        assert!(h.due(t0, g, 5.0));
        assert!(h.due(ms(t0, 560), g, 5.0), "a late frame still throws");
        assert!(h.due(ms(t0, 1000), g, 5.0), "the next is due at 1000, counted from when the late one was due");
        assert!(h.due(ms(t0, 2600), g, 5.0), "a stall throws one");
        assert!(!h.due(ms(t0, 3000), g, 5.0), "and counts on from the stall");
        assert!(h.due(ms(t0, 3100), g, 5.0));
    }

    #[test]
    fn with_a_capsule_the_use_key_uses_it_and_does_not_mine() {
        let kb = Keybinds::parse("");
        let right = Input::Mouse(MouseButton::Right);
        assert!(starts_use(&kb, right, Mods::default(), true));
        assert!(!mines_now(&kb, right, Mods::default(), true), "a capsule in the hand: no mining");
        assert!(mines_now(&kb, right, Mods::default(), false), "other items mine as ever");
        assert!(!starts_use(&kb, right, Mods::default(), false));
        assert!(!starts_use(&kb, right, shift(), true), "Shift + right is a copy of settings, not a use");
        let moved = Keybinds::parse("[controls]\nmine=G\n");
        assert!(mines_now(&moved, Input::Key(KeyCode::KeyG), Mods::default(), true), "mine on another key still mines");
        assert!(starts_use(&moved, right, Mods::default(), true), "and the right button uses");
    }

    #[test]
    fn release_all_leads_to_one_stop() {
        let kb = Keybinds::parse("");
        let t0 = Instant::now();
        let mut c = Controls::default();
        c.shoot_input(&kb, space(), Mods::default(), true);
        assert_eq!(shots(&c.due(t0, None, [0.0; 2], [0.0; 2], false, false)), [Some(ShootMode::Enemies)]);
        c.release_all();
        assert_eq!(shots(&c.due(ms(t0, 10), None, [0.0; 2], [0.0; 2], false, false)), [None]);
        assert!(shots(&c.due(ms(t0, 300), None, [0.0; 2], [0.0; 2], false, false)).is_empty());
    }
}
