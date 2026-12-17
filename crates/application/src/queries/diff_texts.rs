//! Query reading both versions of a changed file as text.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{
    ChangeSide, ChangeTarget, FileComparison, TextDocument, TextDocumentError,
};
use thiserror::Error;

use crate::ports::diff_sides::{DiffSides, FileVersions};
use crate::ports::file_history::FileHistorySource;
use crate::ports::git_repository::GitError;
use crate::ports::repository_files::RepositoryFiles;
use crate::queries::file_history::{FileHistoryError, ReadFileVersion};

/// Why the versions cannot be compared as text.
#[derive(Debug, Error)]
pub enum DiffTextsError {
    /// git failed.
    #[error(transparent)]
    Git(#[from] GitError),
    /// A version could not be read.
    #[error(transparent)]
    Version(#[from] FileHistoryError),
    /// A version is binary, too large, or not UTF-8.
    #[error(transparent)]
    NotText(#[from] TextDocumentError),
}

/// Both versions of a file with `\n` line breaks; a version that does not
/// exist is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffTexts {
    /// Before the change.
    pub old: String,
    /// After the change.
    pub new: String,
}

/// Reads both whole versions of a changed file.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadDiffTexts {
    sides: Arc<dyn DiffSides>,
    read: ReadFileVersion,
}

impl LoadDiffTexts {
    /// Creates the query with the injected ports.
    #[must_use]
    pub fn new(
        sides: Arc<dyn DiffSides>,
        source: Arc<dyn FileHistorySource>,
        files: Arc<dyn RepositoryFiles>,
    ) -> Self {
        Self {
            sides,
            read: ReadFileVersion::new(source, files),
        }
    }

    /// The versions of `path` that `target` compares.
    ///
    /// # Errors
    ///
    /// git fails, or a version is not text.
    pub fn changed(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
    ) -> Result<DiffTexts, DiffTextsError> {
        decode(&self.sides.changed(root, target, path)?)
    }

    /// The versions of the uncommitted file `path` on `side`.
    ///
    /// # Errors
    ///
    /// git fails, or a version is not text.
    pub fn uncommitted(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
    ) -> Result<DiffTexts, DiffTextsError> {
        decode(&self.sides.uncommitted(root, side, path)?)
    }

    /// The versions `comparison` names.
    ///
    /// # Errors
    ///
    /// Reading fails, or a version is not text.
    pub fn compared(
        &self,
        root: &Path,
        comparison: &FileComparison,
    ) -> Result<DiffTexts, DiffTextsError> {
        let old = match &comparison.left {
            Some(side) => self.read.execute(root, side)?,
            None => None,
        };
        Ok(DiffTexts {
            old: old.unwrap_or_default(),
            new: self
                .read
                .execute(root, &comparison.right)?
                .unwrap_or_default(),
        })
    }
}

fn decode(versions: &FileVersions) -> Result<DiffTexts, DiffTextsError> {
    let text = |bytes: &Option<Vec<u8>>| match bytes {
        Some(bytes) => TextDocument::decode(bytes).map(|document| document.text),
        None => Ok(String::new()),
    };
    Ok(DiffTexts {
        old: text(&versions.old)?,
        new: text(&versions.new)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_decoded_with_line_feeds() {
        let texts = decode(&FileVersions {
            old: Some(b"a\r\nb\r\n".to_vec()),
            new: Some(b"a\n".to_vec()),
        })
        .unwrap();
        assert_eq!(texts.old, "a\nb\n");
        assert_eq!(texts.new, "a\n");
    }

    #[test]
    fn a_missing_version_is_empty() {
        let texts = decode(&FileVersions {
            old: None,
            new: Some(b"new".to_vec()),
        })
        .unwrap();
        assert_eq!(texts.old, "");
        assert_eq!(texts.new, "new");
    }

    #[test]
    fn binary_versions_are_refused() {
        let binary = FileVersions {
            old: None,
            new: Some(vec![0, 1, 2]),
        };
        assert!(matches!(
            decode(&binary),
            Err(DiffTextsError::NotText(TextDocumentError::Binary))
        ));
    }
}
