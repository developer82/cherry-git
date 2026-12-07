//! Diff view options (`DiffOptionsBridge`): whether diffs show the whole
//! file, and their layout.

use cherry_git_domain::{DiffContext, DiffLayout, DiffViewPreference};
use slint::ComponentHandle;

use crate::ui::{DiffLayoutChoice, DiffOptionsBridge, MainWindow};

/// Shows `diff_view` in the diff panes' options.
pub(crate) fn apply_diff_view(window: &MainWindow, diff_view: DiffViewPreference) {
    let bridge = window.global::<DiffOptionsBridge>();
    bridge.set_full_file(diff_view.context == DiffContext::FullFile);
    bridge.set_layout(match diff_view.layout {
        DiffLayout::Unified => DiffLayoutChoice::Unified,
        DiffLayout::SideBySide => DiffLayoutChoice::SideBySide,
    });
}

/// `current` with "Full file" turned `on` or off.
#[must_use]
pub(crate) fn with_full_file(current: DiffViewPreference, on: bool) -> DiffViewPreference {
    DiffViewPreference {
        context: if on {
            DiffContext::FullFile
        } else {
            DiffContext::Changes
        },
        ..current
    }
}

/// `current` with the layout picked in the UI.
#[must_use]
pub(crate) fn with_layout(
    current: DiffViewPreference,
    choice: DiffLayoutChoice,
) -> DiffViewPreference {
    DiffViewPreference {
        layout: match choice {
            DiffLayoutChoice::Unified => DiffLayout::Unified,
            DiffLayoutChoice::SideBySide => DiffLayout::SideBySide,
        },
        ..current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_change_only_their_own_part() {
        let side_by_side = with_layout(DiffViewPreference::default(), DiffLayoutChoice::SideBySide);
        assert_eq!(side_by_side.layout, DiffLayout::SideBySide);
        assert_eq!(side_by_side.context, DiffContext::Changes);
        let full = with_full_file(side_by_side, true);
        assert_eq!(
            full,
            DiffViewPreference {
                context: DiffContext::FullFile,
                layout: DiffLayout::SideBySide,
            }
        );
        assert_eq!(with_full_file(full, false).context, DiffContext::Changes);
        assert_eq!(
            with_layout(full, DiffLayoutChoice::Unified).layout,
            DiffLayout::Unified
        );
    }
}
