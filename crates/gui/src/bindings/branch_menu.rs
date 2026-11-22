//! Branch menu and switch-branch dialog ⇄ Slint properties.

use slint::{ModelRc, SharedString, VecModel};

use crate::ui::{
    BranchMenuRowData, BranchMenuRowKind as SlintRowKind, MainWindow, SwitchBranchPromptData,
};
use crate::view_models::{BranchMenuRow, BranchMenuRowKind, BranchMenuViewModel};

/// Most blocked files listed in the switch-branch dialog; the rest are
/// counted.
pub(crate) const MAX_LISTED_BLOCKED_FILES: usize = 5;

fn row_data(row: &BranchMenuRow) -> BranchMenuRowData {
    BranchMenuRowData {
        kind: match row.kind {
            BranchMenuRowKind::LocalHeader => SlintRowKind::LocalHeader,
            BranchMenuRowKind::RemoteHeader => SlintRowKind::RemoteHeader,
            BranchMenuRowKind::Local => SlintRowKind::Local,
            BranchMenuRowKind::Remote => SlintRowKind::Remote,
            BranchMenuRowKind::NoMatches => SlintRowKind::NoMatches,
            BranchMenuRowKind::NoBranches => SlintRowKind::NoBranches,
        },
        label: row.label.as_str().into(),
        meta: row.meta.as_str().into(),
        current: row.current,
    }
}

/// Shows `menu` in the branch menu. Must be called on the Slint event loop
/// thread.
pub(crate) fn apply_branch_menu(window: &MainWindow, menu: &BranchMenuViewModel) {
    let rows: Vec<_> = menu.rows.iter().map(row_data).collect();
    window.set_branch_rows(ModelRc::new(VecModel::from(rows)));
}

/// What the switch-branch dialog asks about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SwitchPrompt {
    /// Branch being switched to.
    pub branch: String,
    /// Number of changed files.
    pub changed_files: usize,
    /// Changed files that block a plain switch, sorted.
    pub blocked_files: Vec<String>,
}

fn prompt_data(prompt: &SwitchPrompt) -> SwitchBranchPromptData {
    let listed: Vec<SharedString> = prompt
        .blocked_files
        .iter()
        .take(MAX_LISTED_BLOCKED_FILES)
        .map(|file| file.as_str().into())
        .collect();
    SwitchBranchPromptData {
        branch: prompt.branch.as_str().into(),
        changed_files: i32::try_from(prompt.changed_files).unwrap_or(i32::MAX),
        blocked_files: ModelRc::new(VecModel::from(listed)),
        blocked_count: i32::try_from(prompt.blocked_files.len()).unwrap_or(i32::MAX),
    }
}

/// Shows the switch-branch dialog for `prompt`, or closes it (keeping the
/// last contents so the dismiss animation shows them). Must be called on the
/// Slint event loop thread.
pub(crate) fn apply_switch_prompt(window: &MainWindow, prompt: Option<&SwitchPrompt>) {
    if let Some(prompt) = prompt {
        window.set_switch_prompt(prompt_data(prompt));
    }
    window.set_switch_prompt_open(prompt.is_some());
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn every_row_kind_maps() {
        let kinds = [
            (BranchMenuRowKind::LocalHeader, SlintRowKind::LocalHeader),
            (BranchMenuRowKind::RemoteHeader, SlintRowKind::RemoteHeader),
            (BranchMenuRowKind::Local, SlintRowKind::Local),
            (BranchMenuRowKind::Remote, SlintRowKind::Remote),
            (BranchMenuRowKind::NoMatches, SlintRowKind::NoMatches),
            (BranchMenuRowKind::NoBranches, SlintRowKind::NoBranches),
        ];
        for (kind, expected) in kinds {
            let data = row_data(&BranchMenuRow {
                kind,
                label: "main".into(),
                meta: "↑1".into(),
                current: true,
            });
            assert_eq!(data.kind, expected);
            assert_eq!(data.label, "main");
            assert_eq!(data.meta, "↑1");
            assert!(data.current);
        }
    }

    #[test]
    fn prompt_lists_a_few_blocked_files_and_counts_all() {
        let prompt = SwitchPrompt {
            branch: "dev".into(),
            changed_files: 9,
            blocked_files: (0..7).map(|index| format!("file{index}")).collect(),
        };
        let data = prompt_data(&prompt);
        assert_eq!(data.branch, "dev");
        assert_eq!(data.changed_files, 9);
        assert_eq!(data.blocked_count, 7);
        assert_eq!(data.blocked_files.row_count(), MAX_LISTED_BLOCKED_FILES);
        assert_eq!(data.blocked_files.row_data(0).unwrap(), "file0");
    }
}
