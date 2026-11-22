//! Toast view models ⇄ Slint values.

use slint::{ModelRc, VecModel};

use crate::ui::{
    ToastActionKind as SlintToastActionKind, ToastData, ToastIcon as SlintToastIcon,
    ToastMessage as SlintToastMessage,
};
use crate::view_models::{ToastActionKind, ToastIcon, ToastMessage, ToastViewModel};

/// The Slint row for `toast`.
pub(crate) fn toast_data(toast: &ToastViewModel) -> ToastData {
    ToastData {
        id: i32::try_from(toast.id).unwrap_or(i32::MAX),
        message: match toast.message {
            ToastMessage::BranchSwitched => SlintToastMessage::BranchSwitched,
            ToastMessage::BranchSwitchedAfterStash => SlintToastMessage::BranchSwitchedAfterStash,
            ToastMessage::BranchSwitchFailed => SlintToastMessage::BranchSwitchFailed,
            ToastMessage::BranchCheckFailed => SlintToastMessage::BranchCheckFailed,
        },
        arg: toast.arg.as_str().into(),
        icon: match toast.icon {
            ToastIcon::None => SlintToastIcon::None,
            ToastIcon::Info => SlintToastIcon::Info,
            ToastIcon::Success => SlintToastIcon::Success,
            ToastIcon::Warning => SlintToastIcon::Warning,
            ToastIcon::Error => SlintToastIcon::Error,
        },
        auto_dismiss: toast.auto_dismiss,
        actions: ModelRc::new(VecModel::from(
            toast
                .actions
                .iter()
                .map(|action| match action {
                    ToastActionKind::Retry => SlintToastActionKind::Retry,
                    ToastActionKind::Dismiss => SlintToastActionKind::Dismiss,
                })
                .collect::<Vec<_>>(),
        )),
        leaving: toast.leaving,
    }
}

/// Converts an action picked in the UI into the view-model type.
pub(crate) fn toast_action_from_slint(action: SlintToastActionKind) -> ToastActionKind {
    match action {
        SlintToastActionKind::Retry => ToastActionKind::Retry,
        SlintToastActionKind::Dismiss => ToastActionKind::Dismiss,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn toast_maps_to_slint_data() {
        let toast = ToastViewModel {
            id: 7,
            ..ToastViewModel::new(ToastMessage::BranchSwitchFailed, "dev", ToastIcon::Error)
                .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss])
        };
        let data = toast_data(&toast);
        assert_eq!(data.id, 7);
        assert_eq!(data.message, SlintToastMessage::BranchSwitchFailed);
        assert_eq!(data.arg, "dev");
        assert_eq!(data.icon, SlintToastIcon::Error);
        assert!(!data.auto_dismiss);
        assert!(!data.leaving);
        assert_eq!(
            data.actions.iter().collect::<Vec<_>>(),
            vec![SlintToastActionKind::Retry, SlintToastActionKind::Dismiss]
        );
    }

    #[test]
    fn every_message_and_icon_maps() {
        let messages = [
            (
                ToastMessage::BranchSwitched,
                SlintToastMessage::BranchSwitched,
            ),
            (
                ToastMessage::BranchSwitchedAfterStash,
                SlintToastMessage::BranchSwitchedAfterStash,
            ),
            (
                ToastMessage::BranchCheckFailed,
                SlintToastMessage::BranchCheckFailed,
            ),
        ];
        for (message, expected) in messages {
            let data = toast_data(&ToastViewModel::new(message, "", ToastIcon::None));
            assert_eq!(data.message, expected);
        }
        let icons = [
            (ToastIcon::None, SlintToastIcon::None),
            (ToastIcon::Info, SlintToastIcon::Info),
            (ToastIcon::Success, SlintToastIcon::Success),
            (ToastIcon::Warning, SlintToastIcon::Warning),
        ];
        for (icon, expected) in icons {
            let data = toast_data(
                &ToastViewModel::new(ToastMessage::BranchSwitched, "", icon).dismissable(),
            );
            assert_eq!(data.icon, expected);
            assert!(data.auto_dismiss);
        }
    }

    #[test]
    fn slint_actions_map_back() {
        assert_eq!(
            toast_action_from_slint(SlintToastActionKind::Retry),
            ToastActionKind::Retry
        );
        assert_eq!(
            toast_action_from_slint(SlintToastActionKind::Dismiss),
            ToastActionKind::Dismiss
        );
    }
}
