//! Application-level errors.

use cherry_git_domain::{
    BookmarkNameProblem, BranchProfileError, DescriptionLinkError, DomainError, EditorValueError,
    SharedValueError, TagFolderError,
};
use thiserror::Error;

use crate::ports::disk_usage::DiskUsageError;
use crate::ports::git_repository::GitError;
use crate::ports::icon_images::IconImageError;
use crate::ports::repository_files::RepositoryFileError;

/// Failures that can occur while running a use case or query.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// Saved user settings exist but could not be read.
    #[error("saved settings could not be loaded")]
    SettingsUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// User settings could not be saved.
    #[error("settings could not be saved")]
    SettingsNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The main window's saved geometry could not be read.
    #[error("window size and position could not be loaded")]
    WindowStateUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The main window's geometry could not be saved.
    #[error("window size and position could not be saved")]
    WindowStateNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The saved list of recent repositories could not be read.
    #[error("recent repositories could not be loaded")]
    RecentRepositoriesUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The recent repositories list could not be saved.
    #[error("recent repositories could not be saved")]
    RecentRepositoriesNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The saved commit bookmarks could not be read.
    #[error("bookmarks could not be loaded")]
    BookmarksUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The commit bookmarks could not be saved.
    #[error("bookmarks could not be saved")]
    BookmarksNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// A bookmark name was refused.
    #[error(transparent)]
    InvalidBookmark(#[from] BookmarkNameProblem),

    /// The application cache could not be read.
    #[error("cache could not be read")]
    CacheUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The application cache could not be cleared.
    #[error("cache could not be cleared")]
    CacheNotCleared(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The repository's disk usage could not be measured (or the
    /// measurement was cancelled).
    #[error(transparent)]
    DiskUsage(#[from] DiskUsageError),

    /// A repository could not be read.
    #[error("repository could not be read")]
    Repository(#[from] GitError),

    /// No remote fits to push to (none configured, or several and none
    /// chosen by configuration or named `origin`).
    #[error("no remote to push to")]
    NoPushRemote,

    /// A shared settings file in the repository could not be read or
    /// written.
    #[error(transparent)]
    RepositoryFile(#[from] RepositoryFileError),

    /// The repository has not enabled shared settings (it has neither a
    /// `.gitconfig` nor an `.editorconfig`).
    #[error("repository settings are not enabled")]
    SharedSettingsNotEnabled,

    /// A shared git setting value was rejected.
    #[error("invalid shared setting value")]
    InvalidSharedValue(#[from] SharedValueError),

    /// An EditorConfig value was rejected.
    #[error("invalid editor setting value")]
    InvalidEditorValue(#[from] EditorValueError),

    /// A tag folder change was rejected.
    #[error(transparent)]
    TagFolder(#[from] TagFolderError),

    /// A description link change was rejected.
    #[error(transparent)]
    DescriptionLink(#[from] DescriptionLinkError),

    /// A branch profile change was rejected.
    #[error(transparent)]
    BranchProfile(#[from] BranchProfileError),

    /// A picked image or saved icon could not be used.
    #[error(transparent)]
    IconImage(#[from] IconImageError),

    /// Data from a port violated a domain invariant.
    #[error("invalid domain data")]
    InvalidData(#[from] DomainError),

    /// A change to the staged or unstaged files, or a commit, was refused
    /// before running git.
    #[error("{0}")]
    ChangesRejected(ChangesProblem),
}

/// Why [`ApplicationError::ChangesRejected`] refused a request.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChangesProblem {
    /// The commit message is blank.
    #[error("the commit message is empty")]
    EmptyMessage,
    /// Nothing is staged, and the last commit is not being amended.
    #[error("nothing is staged")]
    NothingStaged,
    /// There is no commit to amend yet.
    #[error("there is no commit to amend")]
    NoCommitToAmend,
    /// Files still have unresolved conflicts.
    #[error("files have unresolved conflicts")]
    Conflicts,
    /// The file has unresolved conflicts; resolve them in the conflict
    /// resolver instead.
    #[error("{0} has unresolved conflicts")]
    Conflicted(String),
    /// No files were given.
    #[error("no files were given")]
    NoFiles,
}

impl ApplicationError {
    /// Whether this is a cancelled disk-usage measurement (not a failure).
    #[must_use]
    pub fn is_cancelled_measurement(&self) -> bool {
        matches!(self, Self::DiskUsage(DiskUsageError::Cancelled))
    }

    /// The reason a changes request was refused, if it was.
    #[must_use]
    pub fn changes_problem(&self) -> Option<&ChangesProblem> {
        match self {
            Self::ChangesRejected(problem) => Some(problem),
            _ => None,
        }
    }

    /// The git failure behind this error, if it is one.
    #[must_use]
    pub fn git_error(&self) -> Option<&GitError> {
        match self {
            Self::Repository(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_error_is_exposed_only_for_repository_failures() {
        let error = ApplicationError::from(GitError::GitNotFound);
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
        assert_eq!(error.to_string(), "repository could not be read");
        let other = ApplicationError::SettingsNotSaved("x".into());
        assert!(other.git_error().is_none());
    }

    #[test]
    fn changes_problem_is_exposed_only_for_rejected_changes() {
        let error = ApplicationError::ChangesRejected(ChangesProblem::NothingStaged);
        assert_eq!(
            error.changes_problem(),
            Some(&ChangesProblem::NothingStaged)
        );
        assert_eq!(error.to_string(), "nothing is staged");
        assert!(ApplicationError::NoPushRemote.changes_problem().is_none());
    }

    #[test]
    fn only_cancelled_measurements_count_as_cancelled() {
        assert!(ApplicationError::from(DiskUsageError::Cancelled).is_cancelled_measurement());
        assert!(!ApplicationError::from(DiskUsageError::Io("x".into())).is_cancelled_measurement());
        assert!(!ApplicationError::NoPushRemote.is_cancelled_measurement());
    }
}
