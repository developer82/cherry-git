//! Query reading a file as it is in the `HEAD` commit, for the quick
//! editor's change markers.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{TextDocument, TextDocumentError};
use thiserror::Error;

use crate::ports::git_repository::{GitError, GitRepository};

/// Why the `HEAD` version of a file could not be read.
#[derive(Debug, Error)]
pub enum HeadFileError {
    /// git failed.
    #[error(transparent)]
    Git(#[from] GitError),
    /// The `HEAD` version is not editable text (binary, too large, not UTF-8).
    #[error(transparent)]
    NotText(#[from] TextDocumentError),
}

/// Reads the text of a file in the `HEAD` commit.
///
/// Runs git; run it off the UI thread.
#[derive(Clone)]
pub struct HeadFile {
    git: Arc<dyn GitRepository>,
}

impl HeadFile {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>) -> Self {
        Self { git }
    }

    /// The text of `path` (relative to `root`) in `HEAD`, with `\n` line
    /// breaks; `None` when `HEAD` has no such file (it is new).
    ///
    /// # Errors
    ///
    /// git fails, or the `HEAD` version is not editable text.
    pub fn execute(&self, root: &Path, path: &str) -> Result<Option<String>, HeadFileError> {
        match self.git.file_at_head(root, path)? {
            Some(bytes) => Ok(Some(TextDocument::decode(&bytes)?.text)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeGit;

    fn query(git: FakeGit) -> HeadFile {
        HeadFile::new(Arc::new(git))
    }

    #[test]
    fn reads_the_head_text_with_line_feeds() {
        let mut git = FakeGit::default();
        git.head_files
            .insert("a.txt".into(), b"one\r\ntwo\r\n".to_vec());
        let text = query(git).execute(Path::new("/repo"), "a.txt").unwrap();
        assert_eq!(text.as_deref(), Some("one\ntwo\n"));
    }

    #[test]
    fn a_new_file_has_no_head_text() {
        let text = query(FakeGit::default())
            .execute(Path::new("/repo"), "new.txt")
            .unwrap();
        assert_eq!(text, None);
    }

    #[test]
    fn a_binary_head_version_is_not_text() {
        let mut git = FakeGit::default();
        git.head_files.insert("a.bin".into(), vec![0, 1, 2]);
        let error = query(git).execute(Path::new("/repo"), "a.bin").unwrap_err();
        assert!(matches!(error, HeadFileError::NotText(_)));
    }

    #[test]
    fn git_failures_are_reported() {
        let git = FakeGit {
            missing: true,
            ..FakeGit::default()
        };
        let error = query(git).execute(Path::new("/repo"), "a.txt").unwrap_err();
        assert!(matches!(error, HeadFileError::Git(GitError::GitNotFound)));
    }
}
