//! View models for the repository settings dialog, its banner, and the tag
//! folder dialog.

use cherry_git_application::ConfigScope;
use cherry_git_domain::{EditorProperty, SharedGitSetting};

/// Which setting a row edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoSettingKey {
    /// A git setting in the shared `.gitconfig`.
    Git(SharedGitSetting),
    /// An EditorConfig property in `[*]` of `.editorconfig`.
    Editor(EditorProperty),
}

/// One row of the repository settings dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSettingRow {
    /// The setting.
    pub key: RepoSettingKey,
    /// Page: 1 sync, 2 merge & rebase, 3 diff & blame, 4 commit & other,
    /// 5 editor.
    pub page: usize,
    /// Value choices (raw values); "Not set" is shown before them.
    pub choices: Vec<String>,
    /// Position of the shared value: 0 for "Not set", else `choices` + 1.
    pub index: usize,
    /// For free-text settings (paths), the shared value.
    pub text: String,
    /// The row takes free text.
    pub free_text: bool,
    /// The value git uses here (git settings).
    pub effective: String,
    /// Where `effective` is set; `None` when unset or not a git setting.
    pub scope: Option<ConfigScope>,
    /// A value outside the shared settings wins.
    pub overridden: bool,
    /// Cherry Git's suggested value, or empty.
    pub recommended: String,
}

/// A key of the shared `.gitconfig` Cherry Git does not manage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreviewedKeyView {
    /// The key.
    pub key: String,
    /// The key can make git run programs.
    pub runs_commands: bool,
}

/// What the repository settings dialog shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepositorySettingsView {
    /// `.gitconfig` or `.editorconfig` exists.
    pub enabled: bool,
    /// `.gitconfig` exists.
    pub has_gitconfig: bool,
    /// This clone includes the shared `.gitconfig`.
    pub applied: bool,
    /// Keys to review.
    pub unreviewed: Vec<UnreviewedKeyView>,
    /// Some key in `unreviewed` can run programs.
    pub command_keys: bool,
    /// Every row, git settings first.
    pub rows: Vec<RepoSettingRow>,
    /// `.editorconfig` sections besides `[*]`.
    pub editor_other_sections: usize,
}

/// Banner about the shared settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepoBanner {
    /// Nothing to say.
    #[default]
    None,
    /// Shared settings exist but this clone does not apply them.
    Review,
    /// Applied shared settings contain keys that can run programs.
    UnsafeKeys,
}

/// Why a typed folder name cannot be used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FolderNameProblemView {
    /// It can be used.
    #[default]
    None,
    /// Empty.
    Empty,
    /// Has `/`, `"`, `\` or a control character.
    InvalidCharacter,
    /// Starts or ends with whitespace.
    SurroundingSpace,
    /// Too long.
    TooLong,
    /// A sibling has that name.
    Exists,
}

/// What the tag folder dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderDialogKind {
    /// Turn on repository settings first.
    Enable,
    /// New folder name and pattern.
    Create,
    /// New name.
    Rename,
    /// Pattern.
    Pattern,
}
