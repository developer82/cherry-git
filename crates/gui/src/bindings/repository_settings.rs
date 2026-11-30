//! Repository settings dialog, its banner, and the tag folder dialog:
//! view models to the `RepoSettingsBridge` global.

use cherry_git_application::ConfigScope;
use cherry_git_domain::{DescriptionLinkProblem, EditorProperty, SharedGitSetting};
use slint::{ComponentHandle, SharedString};

use super::main_area::model;
use crate::presenters::setting_key_text;
use crate::ui::{
    ConfigScopeData, DescriptionLinkProblemData, DescriptionLinkRowData, DropdownItem,
    FolderDialogMode, FolderNameProblemData, LinkPreviewData, MainWindow, RepoBannerKind,
    RepoSettingId, RepoSettingRowData, RepoSettingsBridge, RepoSettingsTexts, UnreviewedKeyData,
};
use crate::view_models::{
    DescriptionLinkRow, FolderDialogKind, FolderNameProblemView, LinkDraftView, RepoBanner,
    RepoSettingKey, RepoSettingRow, RepositorySettingsView,
};

/// Loading state of the repository settings dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DialogStatus {
    pub loading: bool,
    pub failed: bool,
    pub busy: bool,
}

/// Shows `view` in the repository settings dialog.
pub(crate) fn apply_repository_settings(
    window: &MainWindow,
    view: &RepositorySettingsView,
    status: DialogStatus,
    repo_name: &str,
) {
    let bridge = window.global::<RepoSettingsBridge>();
    let texts = window.global::<RepoSettingsTexts>();
    bridge.set_loading(status.loading);
    bridge.set_failed(status.failed);
    bridge.set_busy(status.busy);
    bridge.set_repo_name(repo_name.into());
    bridge.set_enabled(view.enabled);
    bridge.set_has_gitconfig(view.has_gitconfig);
    bridge.set_applied(view.applied);
    bridge.set_command_keys(view.command_keys);
    bridge.set_editor_other_sections(super::main_area::slint_int(view.editor_other_sections));
    bridge.set_unreviewed(model(&view.unreviewed, |key| UnreviewedKeyData {
        key: key.key.as_str().into(),
        runs_commands: key.runs_commands,
    }));
    let not_set = texts.invoke_not_set();
    bridge.set_rows(model(&view.rows, |row| {
        setting_row(row, &not_set, &|value| {
            texts.invoke_recommended(value.into())
        })
    }));
}

/// Shows the saved description links.
pub(crate) fn apply_description_links(window: &MainWindow, rows: &[DescriptionLinkRow]) {
    window
        .global::<RepoSettingsBridge>()
        .set_links(model(rows, |row| DescriptionLinkRowData {
            name: row.name.as_str().into(),
            pattern: row.pattern.as_str().into(),
            url: row.url.as_str().into(),
            problem: link_problem_data(row.problem),
        }));
}

/// Shows whether the edited description link can be saved and what it
/// links in the sample text.
pub(crate) fn apply_link_draft(window: &MainWindow, draft: &LinkDraftView) {
    let bridge = window.global::<RepoSettingsBridge>();
    bridge.set_link_problem(link_problem_data(draft.problem));
    bridge.set_link_preview(model(&draft.preview, |preview| LinkPreviewData {
        text: preview.text.as_str().into(),
        url: preview.url.as_str().into(),
    }));
}

/// Closes the description link editor.
pub(crate) fn close_link_editor(window: &MainWindow) {
    window.global::<RepoSettingsBridge>().set_link_editor(-2);
}

fn link_problem_data(problem: Option<DescriptionLinkProblem>) -> DescriptionLinkProblemData {
    match problem {
        None => DescriptionLinkProblemData::None,
        Some(DescriptionLinkProblem::EmptyName) => DescriptionLinkProblemData::EmptyName,
        Some(DescriptionLinkProblem::InvalidName) => DescriptionLinkProblemData::InvalidName,
        Some(DescriptionLinkProblem::NameTooLong) => DescriptionLinkProblemData::NameTooLong,
        Some(DescriptionLinkProblem::DuplicateName) => DescriptionLinkProblemData::DuplicateName,
        Some(DescriptionLinkProblem::EmptyPattern) => DescriptionLinkProblemData::EmptyPattern,
        Some(DescriptionLinkProblem::PatternTooComplex) => {
            DescriptionLinkProblemData::PatternTooComplex
        }
        Some(DescriptionLinkProblem::InvalidPattern) => DescriptionLinkProblemData::InvalidPattern,
        Some(DescriptionLinkProblem::NotWebLink) => DescriptionLinkProblemData::NotWebLink,
        Some(DescriptionLinkProblem::MissingPlaceholder) => {
            DescriptionLinkProblemData::MissingPlaceholder
        }
    }
}

/// Opens or closes the repository settings dialog.
pub(crate) fn apply_repository_settings_open(window: &MainWindow, open: bool, page: Option<i32>) {
    let bridge = window.global::<RepoSettingsBridge>();
    if let Some(page) = page {
        bridge.set_page(page);
    }
    bridge.set_open(open);
}

fn setting_row(
    row: &RepoSettingRow,
    not_set: &SharedString,
    recommended: &dyn Fn(&str) -> SharedString,
) -> RepoSettingRowData {
    let mut items = vec![DropdownItem {
        label: not_set.clone(),
        enabled: true,
    }];
    items.extend(row.choices.iter().map(|choice| DropdownItem {
        label: if *choice == row.recommended {
            recommended(choice)
        } else {
            choice.as_str().into()
        },
        enabled: true,
    }));
    RepoSettingRowData {
        id: setting_id(row.key),
        page: super::main_area::slint_int(row.page),
        key: setting_key_text(row.key).into(),
        items: model(&items, Clone::clone),
        index: super::main_area::slint_int(row.index),
        text: row.text.as_str().into(),
        free_text: row.free_text,
        effective: row.effective.as_str().into(),
        scope: scope_data(row.scope),
        overridden: row.overridden,
        recommended: row.recommended.as_str().into(),
    }
}

fn scope_data(scope: Option<ConfigScope>) -> ConfigScopeData {
    match scope {
        None => ConfigScopeData::None,
        Some(ConfigScope::System) => ConfigScopeData::System,
        Some(ConfigScope::Global) => ConfigScopeData::Global,
        Some(ConfigScope::Local) => ConfigScopeData::Local,
        Some(ConfigScope::Worktree) => ConfigScopeData::Worktree,
        Some(ConfigScope::Command) => ConfigScopeData::Command,
        Some(ConfigScope::Shared) => ConfigScopeData::Shared,
    }
}

fn setting_id(key: RepoSettingKey) -> RepoSettingId {
    use RepoSettingId as Id;
    match key {
        RepoSettingKey::Git(setting) => match setting {
            SharedGitSetting::PullRebase => Id::PullRebase,
            SharedGitSetting::PullFastForward => Id::PullFf,
            SharedGitSetting::FetchPrune => Id::FetchPrune,
            SharedGitSetting::FetchPruneTags => Id::FetchPruneTags,
            SharedGitSetting::PushAutoSetupRemote => Id::PushAutoSetupRemote,
            SharedGitSetting::PushFollowTags => Id::PushFollowTags,
            SharedGitSetting::MergeFastForward => Id::MergeFf,
            SharedGitSetting::MergeConflictStyle => Id::MergeConflictStyle,
            SharedGitSetting::RebaseAutoStash => Id::RebaseAutoStash,
            SharedGitSetting::RebaseUpdateRefs => Id::RebaseUpdateRefs,
            SharedGitSetting::RerereEnabled => Id::RerereEnabled,
            SharedGitSetting::DiffAlgorithm => Id::DiffAlgorithm,
            SharedGitSetting::DiffColorMoved => Id::DiffColorMoved,
            SharedGitSetting::BlameIgnoreRevsFile => Id::BlameIgnoreRevsFile,
            SharedGitSetting::CommitTemplate => Id::CommitTemplate,
            SharedGitSetting::SubmoduleRecurse => Id::SubmoduleRecurse,
            SharedGitSetting::CoreAutocrlf => Id::CoreAutocrlf,
        },
        RepoSettingKey::Editor(property) => match property {
            EditorProperty::IndentStyle => Id::IndentStyle,
            EditorProperty::IndentSize => Id::IndentSize,
            EditorProperty::TabWidth => Id::TabWidth,
            EditorProperty::EndOfLine => Id::EndOfLine,
            EditorProperty::Charset => Id::Charset,
            EditorProperty::TrimTrailingWhitespace => Id::TrimTrailingWhitespace,
            EditorProperty::InsertFinalNewline => Id::InsertFinalNewline,
            EditorProperty::MaxLineLength => Id::MaxLineLength,
        },
    }
}

/// Shows the shared settings banner.
pub(crate) fn apply_repo_banner(window: &MainWindow, banner: RepoBanner) {
    window
        .global::<RepoSettingsBridge>()
        .set_banner(match banner {
            RepoBanner::None => RepoBannerKind::None,
            RepoBanner::Review => RepoBannerKind::Review,
            RepoBanner::UnsafeKeys => RepoBannerKind::UnsafeKeys,
        });
}

/// What the tag folder dialog shows when it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderDialogView {
    pub kind: FolderDialogKind,
    /// The folder concerned, "Parent / Child"; empty at the top level.
    pub folder: String,
    pub name: String,
    pub pattern: String,
    pub problem: FolderNameProblemView,
}

/// Opens the tag folder dialog with `view`, or closes it for `None`.
pub(crate) fn apply_folder_dialog(window: &MainWindow, view: Option<&FolderDialogView>) {
    let bridge = window.global::<RepoSettingsBridge>();
    let Some(view) = view else {
        bridge.set_folder_dialog_open(false);
        return;
    };
    bridge.set_folder_dialog_mode(match view.kind {
        FolderDialogKind::Enable => FolderDialogMode::Enable,
        FolderDialogKind::Create => FolderDialogMode::Create,
        FolderDialogKind::Rename => FolderDialogMode::Rename,
        FolderDialogKind::Pattern => FolderDialogMode::Pattern,
    });
    bridge.set_folder_dialog_folder(view.folder.as_str().into());
    bridge.set_folder_dialog_name(view.name.as_str().into());
    bridge.set_folder_dialog_pattern(view.pattern.as_str().into());
    apply_folder_name_problem(window, view.problem);
    bridge.set_folder_dialog_open(true);
}

/// Shows why the typed folder name cannot be used.
pub(crate) fn apply_folder_name_problem(window: &MainWindow, problem: FolderNameProblemView) {
    window
        .global::<RepoSettingsBridge>()
        .set_folder_name_problem(match problem {
            FolderNameProblemView::None => FolderNameProblemData::None,
            FolderNameProblemView::Empty => FolderNameProblemData::Empty,
            FolderNameProblemView::InvalidCharacter => FolderNameProblemData::InvalidCharacter,
            FolderNameProblemView::SurroundingSpace => FolderNameProblemData::SurroundingSpace,
            FolderNameProblemView::TooLong => FolderNameProblemData::TooLong,
            FolderNameProblemView::Exists => FolderNameProblemData::Exists,
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().expect("window")
    }

    fn row(key: RepoSettingKey) -> RepoSettingRow {
        RepoSettingRow {
            key,
            page: 1,
            choices: vec!["true".to_owned(), "false".to_owned()],
            index: 1,
            text: String::new(),
            free_text: false,
            effective: "true".to_owned(),
            scope: Some(ConfigScope::Shared),
            overridden: false,
            recommended: "true".to_owned(),
        }
    }

    #[test]
    fn settings_rows_map_with_not_set_and_recommended_labels() {
        let window = window();
        let view = RepositorySettingsView {
            enabled: true,
            has_gitconfig: true,
            applied: true,
            unreviewed: vec![crate::view_models::UnreviewedKeyView {
                key: "core.fsmonitor".to_owned(),
                runs_commands: true,
            }],
            command_keys: true,
            rows: vec![row(RepoSettingKey::Git(SharedGitSetting::FetchPrune))],
            editor_other_sections: 1,
        };
        apply_repository_settings(&window, &view, DialogStatus::default(), "repo");
        let bridge = window.global::<RepoSettingsBridge>();
        let data = bridge.get_rows().row_data(0).expect("row");
        assert_eq!(data.id, RepoSettingId::FetchPrune);
        assert_eq!(data.key, "fetch.prune");
        assert_eq!(data.scope, ConfigScopeData::Shared);
        let labels: Vec<String> = data
            .items
            .iter()
            .map(|item| item.label.to_string())
            .collect();
        assert_eq!(labels, ["Not set", "true (recommended)", "false"]);
        assert!(bridge.get_command_keys());
        assert_eq!(bridge.get_repo_name(), "repo");
        assert_eq!(bridge.get_unreviewed().row_count(), 1);
    }

    #[test]
    fn every_setting_and_scope_maps() {
        for setting in SharedGitSetting::ALL {
            let _ = setting_id(RepoSettingKey::Git(setting));
        }
        for property in EditorProperty::ALL {
            let _ = setting_id(RepoSettingKey::Editor(property));
        }
        assert_eq!(
            setting_id(RepoSettingKey::Editor(EditorProperty::MaxLineLength)),
            RepoSettingId::MaxLineLength
        );
        let scopes = [
            (None, ConfigScopeData::None),
            (Some(ConfigScope::System), ConfigScopeData::System),
            (Some(ConfigScope::Global), ConfigScopeData::Global),
            (Some(ConfigScope::Local), ConfigScopeData::Local),
            (Some(ConfigScope::Worktree), ConfigScopeData::Worktree),
            (Some(ConfigScope::Command), ConfigScopeData::Command),
            (Some(ConfigScope::Shared), ConfigScopeData::Shared),
        ];
        for (scope, expected) in scopes {
            assert_eq!(scope_data(scope), expected);
        }
    }

    #[test]
    fn banner_and_folder_dialog_map() {
        let window = window();
        let bridge = window.global::<RepoSettingsBridge>();
        for (banner, expected) in [
            (RepoBanner::Review, RepoBannerKind::Review),
            (RepoBanner::UnsafeKeys, RepoBannerKind::UnsafeKeys),
            (RepoBanner::None, RepoBannerKind::None),
        ] {
            apply_repo_banner(&window, banner);
            assert_eq!(bridge.get_banner(), expected);
        }
        for (kind, mode) in [
            (FolderDialogKind::Enable, FolderDialogMode::Enable),
            (FolderDialogKind::Create, FolderDialogMode::Create),
            (FolderDialogKind::Rename, FolderDialogMode::Rename),
            (FolderDialogKind::Pattern, FolderDialogMode::Pattern),
        ] {
            apply_folder_dialog(
                &window,
                Some(&FolderDialogView {
                    kind,
                    folder: "A".to_owned(),
                    name: "n".to_owned(),
                    pattern: "p".to_owned(),
                    problem: FolderNameProblemView::None,
                }),
            );
            assert_eq!(bridge.get_folder_dialog_mode(), mode);
            assert!(bridge.get_folder_dialog_open());
        }
        assert_eq!(bridge.get_folder_dialog_name(), "n");
        for (problem, expected) in [
            (FolderNameProblemView::Empty, FolderNameProblemData::Empty),
            (
                FolderNameProblemView::InvalidCharacter,
                FolderNameProblemData::InvalidCharacter,
            ),
            (
                FolderNameProblemView::SurroundingSpace,
                FolderNameProblemData::SurroundingSpace,
            ),
            (
                FolderNameProblemView::TooLong,
                FolderNameProblemData::TooLong,
            ),
            (FolderNameProblemView::Exists, FolderNameProblemData::Exists),
            (FolderNameProblemView::None, FolderNameProblemData::None),
        ] {
            apply_folder_name_problem(&window, problem);
            assert_eq!(bridge.get_folder_name_problem(), expected);
        }
        apply_folder_dialog(&window, None);
        assert!(!bridge.get_folder_dialog_open());
        apply_repository_settings_open(&window, true, Some(2));
        assert!(bridge.get_open());
        assert_eq!(bridge.get_page(), 2);
    }
}
