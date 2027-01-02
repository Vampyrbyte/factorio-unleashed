//! The order of the actions the bridge remembers for undo and redo, by their ids (`hist`). The bridge
//! keeps the newest 100; this keeps the same count, so the two agree on what there is to undo.

/// How many actions are kept, as the bridge keeps them.
const KEPT: usize = 100;

/// The order of the actions the bridge remembers, newest last: what undo and redo act on.
#[derive(Debug, Default)]
pub struct UndoOrder {
    /// The actions that can be undone, oldest first.
    done: Vec<u32>,
    /// The actions that were undone and can be redone, the one to redo last.
    undone: Vec<u32>,
}

impl UndoOrder {
    /// A new action: it can be undone, and what was undone before can't be redone any more. Keeps the newest
    /// `KEPT`, as the bridge does.
    pub fn remember(&mut self, id: u32) {
        self.undone.clear();
        self.done.push(id);
        if self.done.len() > KEPT {
            self.done.remove(0);
        }
    }

    /// The action to undo now, which can then be redone.
    pub fn undo(&mut self) -> Option<u32> {
        let id = self.done.pop()?;
        self.undone.push(id);
        Some(id)
    }

    /// The action to redo now, which can then be undone.
    pub fn redo(&mut self) -> Option<u32> {
        let id = self.undone.pop()?;
        self.done.push(id);
        Some(id)
    }

    /// Whether there is an action to undo.
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Whether there is an undone action to redo.
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Forgets every action (a new session has its own).
    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_go_back_and_forth_over_the_newest() {
        let mut o = UndoOrder::default();
        o.remember(1);
        o.remember(2);
        assert_eq!(o.undo(), Some(2));
        assert_eq!(o.undo(), Some(1));
        assert_eq!(o.undo(), None, "nothing left to undo");
        assert_eq!(o.redo(), Some(1));
        assert_eq!(o.redo(), Some(2));
        assert_eq!(o.redo(), None, "nothing left to redo");
        assert_eq!(o.undo(), Some(2), "the redone action can be undone again");
    }

    #[test]
    fn a_new_action_after_an_undo_ends_the_redo() {
        let mut o = UndoOrder::default();
        o.remember(1);
        o.remember(2);
        assert_eq!(o.undo(), Some(2));
        o.remember(3);
        assert_eq!(o.redo(), None, "2 can't be redone after 3 was done");
        assert_eq!(o.undo(), Some(3));
        assert_eq!(o.undo(), Some(1));
    }

    #[test]
    fn only_the_newest_hundred_are_kept() {
        let mut o = UndoOrder::default();
        for id in 1..=101 {
            o.remember(id);
        }
        let undone: Vec<u32> = std::iter::from_fn(|| o.undo()).collect();
        assert_eq!(undone.len(), 100);
        assert_eq!(undone.first(), Some(&101));
        assert_eq!(undone.last(), Some(&2), "1 is forgotten");
    }

    #[test]
    fn an_empty_order_has_nothing_to_undo_or_redo() {
        let mut o = UndoOrder::default();
        assert_eq!(o.undo(), None);
        assert_eq!(o.redo(), None);
    }

    #[test]
    fn can_undo_and_can_redo_follow_the_two_lists() {
        let mut o = UndoOrder::default();
        assert!(!o.can_undo() && !o.can_redo());
        o.remember(1);
        assert!(o.can_undo() && !o.can_redo());
        o.undo();
        assert!(!o.can_undo() && o.can_redo());
        o.redo();
        assert!(o.can_undo() && !o.can_redo());
    }

    #[test]
    fn clear_forgets_both_ways() {
        let mut o = UndoOrder::default();
        o.remember(1);
        o.remember(2);
        o.undo();
        o.clear();
        assert_eq!(o.undo(), None);
        assert_eq!(o.redo(), None);
    }
}
