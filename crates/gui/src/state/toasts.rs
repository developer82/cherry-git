//! The toasts on screen, newest last.
//!
//! Closing is two steps so the exit animation can play: [`ToastQueue::dismiss`]
//! marks a toast as leaving, and [`ToastQueue::remove`] drops it once the
//! animation has finished. Each operation reports how the list changed so
//! the UI model can be updated in place (rebuilding it would restart every
//! toast's animation).

use crate::view_models::ToastViewModel;

/// Most toasts shown at once. When more arrive, the oldest toast without
/// actions is dismissed (toasts with actions wait for the user).
pub(crate) const MAX_VISIBLE_TOASTS: usize = 4;

/// How the toast list changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastChange {
    /// A toast was added at the end.
    Pushed,
    /// The toast at this index changed.
    Updated(usize),
    /// The toast at this index was removed.
    Removed(usize),
}

/// Toasts on screen; see the module documentation.
#[derive(Debug, Default)]
pub(crate) struct ToastQueue {
    toasts: Vec<ToastViewModel>,
    next_id: u64,
}

impl ToastQueue {
    /// The toasts, oldest first.
    pub fn toasts(&self) -> &[ToastViewModel] {
        &self.toasts
    }

    /// Shows `toast` and returns its id and the changes (the push, and the
    /// dismissal of an old toast when too many are shown).
    pub fn push(&mut self, mut toast: ToastViewModel) -> (u64, Vec<ToastChange>) {
        self.next_id += 1;
        toast.id = self.next_id;
        toast.leaving = false;
        self.toasts.push(toast);
        let mut changes = vec![ToastChange::Pushed];
        let showing = self.toasts.iter().filter(|toast| !toast.leaving).count();
        if showing > MAX_VISIBLE_TOASTS {
            let oldest = self
                .toasts
                .iter()
                .position(|toast| !toast.leaving && toast.actions.is_empty());
            if let Some(index) = oldest {
                self.toasts[index].leaving = true;
                changes.push(ToastChange::Updated(index));
            }
        }
        (self.next_id, changes)
    }

    /// Starts closing toast `id`. Returns the change, or `None` when it is
    /// unknown or already closing.
    pub fn dismiss(&mut self, id: u64) -> Option<ToastChange> {
        let index = self.index(id)?;
        let toast = &mut self.toasts[index];
        if toast.leaving {
            return None;
        }
        toast.leaving = true;
        Some(ToastChange::Updated(index))
    }

    /// Drops toast `id` (its exit animation finished). Returns the change,
    /// or `None` when it is unknown.
    pub fn remove(&mut self, id: u64) -> Option<ToastChange> {
        let index = self.index(id)?;
        self.toasts.remove(index);
        Some(ToastChange::Removed(index))
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.toasts.iter().position(|toast| toast.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::{ToastActionKind, ToastIcon, ToastMessage};

    fn toast() -> ToastViewModel {
        ToastViewModel::new(ToastMessage::BranchSwitched, "dev", ToastIcon::Success)
    }

    #[test]
    fn pushed_toasts_get_increasing_ids() {
        let mut queue = ToastQueue::default();
        let (first, changes) = queue.push(toast());
        let (second, _) = queue.push(toast());
        assert!(second > first);
        assert_eq!(changes, vec![ToastChange::Pushed]);
        assert_eq!(queue.toasts().len(), 2);
        assert_eq!(queue.toasts()[1].id, second);
    }

    #[test]
    fn dismiss_marks_leaving_once_and_remove_drops() {
        let mut queue = ToastQueue::default();
        let (_, _) = queue.push(toast());
        let (id, _) = queue.push(toast());
        assert_eq!(queue.dismiss(id), Some(ToastChange::Updated(1)));
        assert!(queue.toasts()[1].leaving);
        assert_eq!(queue.dismiss(id), None);
        assert_eq!(queue.remove(id), Some(ToastChange::Removed(1)));
        assert_eq!(queue.remove(id), None);
        assert_eq!(queue.dismiss(99), None);
        assert_eq!(queue.toasts().len(), 1);
    }

    #[test]
    fn too_many_toasts_dismiss_the_oldest_one_without_actions() {
        let mut queue = ToastQueue::default();
        let (with_actions, _) = queue.push(toast().with_actions(vec![ToastActionKind::Dismiss]));
        for _ in 1..MAX_VISIBLE_TOASTS {
            queue.push(toast());
        }
        let (_, changes) = queue.push(toast());
        assert_eq!(changes, vec![ToastChange::Pushed, ToastChange::Updated(1)]);
        assert!(
            !queue.toasts()[0].leaving,
            "{with_actions} waits for the user"
        );
        assert!(queue.toasts()[1].leaving);
    }

    #[test]
    fn toasts_with_actions_are_never_dismissed_for_space() {
        let mut queue = ToastQueue::default();
        for _ in 0..=MAX_VISIBLE_TOASTS {
            let (_, changes) = queue.push(toast().with_actions(vec![ToastActionKind::Retry]));
            assert_eq!(changes, vec![ToastChange::Pushed]);
        }
        assert!(queue.toasts().iter().all(|toast| !toast.leaving));
    }
}
