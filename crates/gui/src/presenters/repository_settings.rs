//! Repository settings presenter: the dialog rows, the banner, and folder
//! name checks.

use cherry_git_application::RepositorySettingsSnapshot;
use cherry_git_domain::{
    EditorProperty, FolderNameProblem, FolderPath, SettingGroup, SettingKind, TagFolderTree,
    validate_folder_name,
};

use crate::view_models::{
    FolderNameProblemView, RepoBanner, RepoSettingKey, RepoSettingRow, RepositorySettingsView,
    UnreviewedKeyView,
};

/// Dialog page of the EditorConfig rows.
pub const EDITOR_PAGE: usize = 5;

fn page(group: SettingGroup) -> usize {
    match group {
        SettingGroup::Sync => 1,
        SettingGroup::MergeRebase => 2,
        SettingGroup::DiffBlame => 3,
        SettingGroup::CommitMisc => 4,
    }
}

/// Choices offered for an EditorConfig property (numeric properties offer
/// common widths).
fn editor_choices(property: EditorProperty) -> Vec<String> {
    let numbers: &[&str] = match property {
        EditorProperty::IndentSize | EditorProperty::TabWidth => &["2", "4", "8"],
        EditorProperty::MaxLineLength => &["80", "100", "120"],
        _ => &[],
    };
    property
        .choices()
        .iter()
        .chain(numbers)
        .map(|choice| (*choice).to_owned())
        .collect()
}

/// Index of `value` in `choices` shifted for "Not set" (0). A value that is
/// not a choice is added to the choices so it still shows.
fn choice_index(choices: &mut Vec<String>, value: Option<&str>) -> usize {
    let Some(value) = value else { return 0 };
    let value = value.to_ascii_lowercase();
    if let Some(position) = choices.iter().position(|choice| *choice == value) {
        return position + 1;
    }
    choices.push(value);
    choices.len()
}

/// The dialog contents for `snapshot`.
#[must_use]
pub fn present_repository_settings(
    snapshot: &RepositorySettingsSnapshot,
) -> RepositorySettingsView {
    let mut rows: Vec<RepoSettingRow> = snapshot
        .git_settings
        .iter()
        .map(|state| {
            let setting = state.setting;
            let (mut choices, free_text) = match setting.kind() {
                SettingKind::Bool => (vec!["true".to_owned(), "false".to_owned()], false),
                SettingKind::Choice(choices) => {
                    (choices.iter().map(|c| (*c).to_owned()).collect(), false)
                }
                SettingKind::RepoPath => (Vec::new(), true),
            };
            let shared = state.shared.as_deref().map(|value| {
                setting
                    .normalize(value)
                    .unwrap_or_else(|_| value.to_owned())
            });
            let index = if free_text {
                0
            } else {
                choice_index(&mut choices, shared.as_deref())
            };
            RepoSettingRow {
                key: RepoSettingKey::Git(setting),
                page: page(setting.group()),
                choices,
                index,
                text: if free_text {
                    shared.unwrap_or_default()
                } else {
                    String::new()
                },
                free_text,
                effective: state.effective.clone().unwrap_or_default(),
                scope: state.effective_scope,
                overridden: state.overridden,
                recommended: setting.recommended().unwrap_or_default().to_owned(),
            }
        })
        .collect();
    rows.extend(snapshot.editor.iter().map(|state| {
        let mut choices = editor_choices(state.property);
        let index = choice_index(&mut choices, state.value.as_deref());
        RepoSettingRow {
            key: RepoSettingKey::Editor(state.property),
            page: EDITOR_PAGE,
            choices,
            index,
            text: String::new(),
            free_text: false,
            effective: String::new(),
            scope: None,
            overridden: false,
            recommended: String::new(),
        }
    }));
    RepositorySettingsView {
        enabled: snapshot.files.enabled(),
        has_gitconfig: snapshot.files.gitconfig,
        applied: snapshot.applied,
        unreviewed: snapshot
            .unreviewed_keys
            .iter()
            .map(|key| UnreviewedKeyView {
                key: key.key.clone(),
                runs_commands: key.runs_commands,
            })
            .collect(),
        command_keys: snapshot.has_command_keys(),
        rows,
        editor_other_sections: snapshot.editor_other_sections,
    }
}

/// The value row `row` stores for choice `choice` (0: none).
#[must_use]
pub fn choice_value(row: &RepoSettingRow, choice: usize) -> Option<String> {
    choice
        .checked_sub(1)
        .and_then(|index| row.choices.get(index))
        .cloned()
}

/// The git key or EditorConfig property a row edits.
#[must_use]
pub fn setting_key_text(key: RepoSettingKey) -> &'static str {
    match key {
        RepoSettingKey::Git(setting) => setting.key(),
        RepoSettingKey::Editor(property) => property.key(),
    }
}

/// The banner for `snapshot`, unless the user dismissed it.
#[must_use]
pub fn repo_banner(snapshot: &RepositorySettingsSnapshot, dismissed: bool) -> RepoBanner {
    if dismissed || !snapshot.files.gitconfig {
        RepoBanner::None
    } else if !snapshot.applied {
        RepoBanner::Review
    } else if snapshot.has_command_keys() {
        RepoBanner::UnsafeKeys
    } else {
        RepoBanner::None
    }
}

/// Whether `name` can name a folder in `parent` (`current` is the folder
/// being renamed, which may keep its name).
#[must_use]
pub fn folder_name_problem(
    tree: &TagFolderTree,
    parent: Option<&FolderPath>,
    name: &str,
    current: Option<&FolderPath>,
) -> FolderNameProblemView {
    match validate_folder_name(name) {
        Err(FolderNameProblem::Empty) => FolderNameProblemView::Empty,
        Err(FolderNameProblem::InvalidCharacter) => FolderNameProblemView::InvalidCharacter,
        Err(FolderNameProblem::SurroundingSpace) => FolderNameProblemView::SurroundingSpace,
        Err(FolderNameProblem::TooLong) => FolderNameProblemView::TooLong,
        Ok(()) => {
            let taken = tree
                .children(parent)
                .iter()
                .any(|folder| folder.path.name() == name && Some(&folder.path) != current);
            if taken {
                FolderNameProblemView::Exists
            } else {
                FolderNameProblemView::None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_application::{
        ConfigScope, EditorPropertyState, GitSettingState, SharedFiles, UnreviewedKey,
    };
    use cherry_git_domain::SharedGitSetting;

    fn snapshot() -> RepositorySettingsSnapshot {
        RepositorySettingsSnapshot {
            files: SharedFiles {
                gitconfig: true,
                editorconfig: true,
            },
            applied: true,
            unreviewed_keys: vec![UnreviewedKey {
                key: "color.ui".to_owned(),
                runs_commands: false,
            }],
            git_settings: SharedGitSetting::ALL
                .into_iter()
                .map(|setting| GitSettingState {
                    setting,
                    shared: None,
                    effective: None,
                    effective_scope: None,
                    overridden: false,
                })
                .collect(),
            editor: EditorProperty::ALL
                .into_iter()
                .map(|property| EditorPropertyState {
                    property,
                    value: None,
                })
                .collect(),
            editor_other_sections: 2,
        }
    }

    fn row(view: &RepositorySettingsView, key: RepoSettingKey) -> &RepoSettingRow {
        view.rows.iter().find(|row| row.key == key).expect("row")
    }

    #[test]
    fn every_setting_gets_a_row_on_its_page() {
        let view = present_repository_settings(&snapshot());
        assert_eq!(
            view.rows.len(),
            SharedGitSetting::ALL.len() + EditorProperty::ALL.len()
        );
        assert!(
            view.rows
                .iter()
                .all(|row| (1..=EDITOR_PAGE).contains(&row.page))
        );
        assert!(view.enabled && view.has_gitconfig && view.applied);
        assert!(!view.command_keys);
        assert_eq!(view.unreviewed.len(), 1);
        assert_eq!(view.editor_other_sections, 2);
    }

    #[test]
    fn shared_values_select_their_choice_and_show_where_git_reads_them() {
        let mut snapshot = snapshot();
        snapshot.git_settings[0] = GitSettingState {
            setting: SharedGitSetting::PullRebase,
            shared: Some("yes".to_owned()),
            effective: Some("false".to_owned()),
            effective_scope: Some(ConfigScope::Local),
            overridden: true,
        };
        let view = present_repository_settings(&snapshot);
        let pull = row(&view, RepoSettingKey::Git(SharedGitSetting::PullRebase));
        assert_eq!(pull.choices, ["false", "true", "merges"]);
        assert_eq!(pull.index, 2);
        assert_eq!(choice_value(pull, pull.index).as_deref(), Some("true"));
        assert_eq!(choice_value(pull, 0), None);
        assert_eq!(pull.scope, Some(ConfigScope::Local));
        assert!(pull.overridden);
        assert_eq!(pull.recommended, "true");
        assert_eq!(pull.page, 1);
    }

    #[test]
    fn unknown_values_are_kept_as_an_extra_choice() {
        let mut snapshot = snapshot();
        snapshot.editor[2].value = Some("3".to_owned());
        let view = present_repository_settings(&snapshot);
        let tab = row(&view, RepoSettingKey::Editor(EditorProperty::TabWidth));
        assert_eq!(tab.choices, ["2", "4", "8", "3"]);
        assert_eq!(tab.index, 4);
    }

    #[test]
    fn paths_are_free_text() {
        let mut snapshot = snapshot();
        let index = SharedGitSetting::ALL
            .iter()
            .position(|s| *s == SharedGitSetting::CommitTemplate)
            .expect("index");
        snapshot.git_settings[index].shared = Some(".gitmessage".to_owned());
        let view = present_repository_settings(&snapshot);
        let template = row(&view, RepoSettingKey::Git(SharedGitSetting::CommitTemplate));
        assert!(template.free_text);
        assert_eq!(template.text, ".gitmessage");
        assert_eq!(setting_key_text(template.key), "commit.template");
        assert_eq!(
            setting_key_text(RepoSettingKey::Editor(EditorProperty::Charset)),
            "charset"
        );
    }

    #[test]
    fn banner_depends_on_applying_and_command_keys() {
        let mut snapshot = snapshot();
        assert_eq!(repo_banner(&snapshot, false), RepoBanner::None);
        snapshot.applied = false;
        assert_eq!(repo_banner(&snapshot, false), RepoBanner::Review);
        assert_eq!(repo_banner(&snapshot, true), RepoBanner::None);
        snapshot.applied = true;
        snapshot.unreviewed_keys[0].runs_commands = true;
        assert_eq!(repo_banner(&snapshot, false), RepoBanner::UnsafeKeys);
        snapshot.files.gitconfig = false;
        assert_eq!(repo_banner(&snapshot, false), RepoBanner::None);
    }

    #[test]
    fn folder_names_are_checked_against_siblings() {
        let mut tree = TagFolderTree::default();
        let releases = tree.create(None, "Releases").expect("create");
        tree.create(Some(&releases), "2026").expect("create");
        let check = |parent, name, current| folder_name_problem(&tree, parent, name, current);
        assert_eq!(check(None, "", None), FolderNameProblemView::Empty);
        assert_eq!(
            check(None, "a/b", None),
            FolderNameProblemView::InvalidCharacter
        );
        assert_eq!(
            check(None, " a", None),
            FolderNameProblemView::SurroundingSpace
        );
        let long = "x".repeat(200);
        assert_eq!(check(None, &long, None), FolderNameProblemView::TooLong);
        assert_eq!(check(None, "Releases", None), FolderNameProblemView::Exists);
        assert_eq!(
            check(None, "Releases", Some(&releases)),
            FolderNameProblemView::None
        );
        assert_eq!(
            check(Some(&releases), "Releases", None),
            FolderNameProblemView::None
        );
        assert_eq!(
            check(Some(&releases), "2026", None),
            FolderNameProblemView::Exists
        );
    }
}
