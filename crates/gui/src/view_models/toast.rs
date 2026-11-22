//! View model for toast notifications.
//!
//! A toast's texts are not stored as strings: [`ToastMessage`] and
//! [`ToastActionKind`] name them, and the Slint side picks the translated
//! text (with `arg` filled in), so every message stays translatable.

/// Which text a toast shows (header and body).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastMessage {
    /// Switched to branch `arg`.
    BranchSwitched,
    /// Stashed the changes and switched to branch `arg`.
    BranchSwitchedAfterStash,
    /// git could not switch to branch `arg`.
    BranchSwitchFailed,
    /// The uncommitted changes could not be checked before switching to `arg`.
    BranchCheckFailed,
}

/// Icon shown at the reading start of a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastIcon {
    /// No icon.
    None,
    /// Neutral information.
    Info,
    /// Something finished successfully.
    Success,
    /// Something needs attention.
    Warning,
    /// Something failed.
    Error,
}

/// A button on a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastActionKind {
    /// Try the failed operation again.
    Retry,
    /// Close the toast without doing anything.
    Dismiss,
}

/// One toast notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastViewModel {
    /// Identifies the toast while it is shown (assigned when shown).
    pub id: u64,
    /// Which text to show.
    pub message: ToastMessage,
    /// Value inserted into the text, e.g. a branch name; may be empty.
    pub arg: String,
    /// Icon at the reading start.
    pub icon: ToastIcon,
    /// Whether the toast closes on its own after a while. Never set when
    /// the toast has actions.
    pub auto_dismiss: bool,
    /// Buttons; the user must pick one to close the toast.
    pub actions: Vec<ToastActionKind>,
    /// Whether the toast is playing its exit animation.
    pub leaving: bool,
}

impl ToastViewModel {
    /// A toast showing `message` with `arg`. `dismissable` toasts close on
    /// their own; others stay until the user closes them.
    #[must_use]
    pub fn new(message: ToastMessage, arg: impl Into<String>, icon: ToastIcon) -> Self {
        Self {
            id: 0,
            message,
            arg: arg.into(),
            icon,
            auto_dismiss: false,
            actions: Vec::new(),
            leaving: false,
        }
    }

    /// Makes the toast close on its own (ignored when it has actions).
    #[must_use]
    pub fn dismissable(mut self) -> Self {
        self.auto_dismiss = self.actions.is_empty();
        self
    }

    /// Adds buttons. A toast with actions never closes on its own.
    #[must_use]
    pub fn with_actions(mut self, actions: Vec<ToastActionKind>) -> Self {
        if !actions.is_empty() {
            self.auto_dismiss = false;
        }
        self.actions = actions;
        self
    }

    /// Whether the toast shows a close button (only toasts without actions;
    /// with actions, the user closes it by picking one).
    #[must_use]
    pub fn has_close_button(&self) -> bool {
        self.actions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_stay_until_closed_by_default() {
        let toast = ToastViewModel::new(ToastMessage::BranchSwitched, "dev", ToastIcon::Success);
        assert!(!toast.auto_dismiss);
        assert!(toast.has_close_button());
        assert_eq!(toast.arg, "dev");
    }

    #[test]
    fn dismissable_toasts_close_on_their_own() {
        let toast =
            ToastViewModel::new(ToastMessage::BranchSwitched, "", ToastIcon::None).dismissable();
        assert!(toast.auto_dismiss);
    }

    #[test]
    fn toasts_with_actions_never_close_on_their_own() {
        let actions = vec![ToastActionKind::Retry, ToastActionKind::Dismiss];
        let before = ToastViewModel::new(ToastMessage::BranchSwitchFailed, "", ToastIcon::Error)
            .dismissable()
            .with_actions(actions.clone());
        let after = ToastViewModel::new(ToastMessage::BranchSwitchFailed, "", ToastIcon::Error)
            .with_actions(actions)
            .dismissable();
        for toast in [before, after] {
            assert!(!toast.auto_dismiss);
            assert!(!toast.has_close_button());
        }
    }
}
