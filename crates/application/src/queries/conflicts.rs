//! Queries reading conflicted files for the conflict resolver.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{ConflictDocument, ConflictKind, ConflictedFile};

use crate::errors::ApplicationError;
use crate::ports::conflict_resolution::ConflictResolution;

/// Lists the conflicted files.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadConflicts {
    conflicts: Arc<dyn ConflictResolution>,
}

impl LoadConflicts {
    /// Creates the query with injected conflict access.
    #[must_use]
    pub fn new(conflicts: Arc<dyn ConflictResolution>) -> Self {
        Self { conflicts }
    }

    /// Conflicted files in the repository at `root`, sorted by path.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(&self, root: &Path) -> Result<Vec<ConflictedFile>, ApplicationError> {
        Ok(self.conflicts.conflicted_files(root)?)
    }
}

/// A conflicted file opened in the resolver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictFileContent {
    /// The text split into hunks.
    Hunks(ConflictDocument),
    /// The file has no usable conflict markers (binary, deleted on one
    /// side, or markers broken by hand); only whole sides can be chosen.
    /// Holds the working-tree text when there is one.
    WholeFile(Option<String>),
}

/// Reads one conflicted file.
///
/// Blocks on file access; run it off the UI thread.
#[derive(Clone)]
pub struct LoadConflictFile {
    conflicts: Arc<dyn ConflictResolution>,
}

impl LoadConflictFile {
    /// Creates the query with injected conflict access.
    #[must_use]
    pub fn new(conflicts: Arc<dyn ConflictResolution>) -> Self {
        Self { conflicts }
    }

    /// Reads `file`. Only content conflicts are read and parsed.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if a content conflict cannot be
    /// read.
    pub fn execute(
        &self,
        root: &Path,
        file: &ConflictedFile,
    ) -> Result<ConflictFileContent, ApplicationError> {
        if file.kind != ConflictKind::Content {
            return Ok(ConflictFileContent::WholeFile(None));
        }
        let text = self.conflicts.read_conflict(root, &file.path)?;
        Ok(match ConflictDocument::parse(&text) {
            Ok(document) if document.hunk_count() > 0 => ConflictFileContent::Hunks(document),
            _ => ConflictFileContent::WholeFile(Some(text)),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeOperations;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn file(kind: ConflictKind) -> ConflictedFile {
        ConflictedFile {
            path: "a.txt".into(),
            kind,
        }
    }

    #[test]
    fn lists_conflicts() {
        let fake = Arc::new(FakeOperations {
            conflicted: vec![file(ConflictKind::Content)],
            ..FakeOperations::default()
        });
        assert_eq!(LoadConflicts::new(fake).execute(root()).unwrap().len(), 1);
        let failing = Arc::new(FakeOperations::failing("conflicts", GitError::GitNotFound));
        assert!(LoadConflicts::new(failing).execute(root()).is_err());
    }

    #[test]
    fn content_conflicts_are_parsed_into_hunks() {
        let fake = Arc::new(FakeOperations {
            conflict_text: Mutex::new("<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n".into()),
            ..FakeOperations::default()
        });
        let content = LoadConflictFile::new(fake)
            .execute(root(), &file(ConflictKind::Content))
            .unwrap();
        assert!(matches!(content, ConflictFileContent::Hunks(doc) if doc.hunk_count() == 1));
    }

    #[test]
    fn files_without_markers_are_whole_file_conflicts() {
        let fake = Arc::new(FakeOperations {
            conflict_text: Mutex::new("no markers\n".into()),
            ..FakeOperations::default()
        });
        let query = LoadConflictFile::new(fake.clone());
        assert_eq!(
            query.execute(root(), &file(ConflictKind::Content)).unwrap(),
            ConflictFileContent::WholeFile(Some("no markers\n".into()))
        );
        *fake.conflict_text.lock().unwrap() = "<<<<<<< x\nopen\n".into();
        assert!(matches!(
            query.execute(root(), &file(ConflictKind::Content)).unwrap(),
            ConflictFileContent::WholeFile(Some(_))
        ));
        assert_eq!(
            query.execute(root(), &file(ConflictKind::Binary)).unwrap(),
            ConflictFileContent::WholeFile(None)
        );
        let failing = Arc::new(FakeOperations::failing("read", GitError::GitNotFound));
        assert!(
            LoadConflictFile::new(failing)
                .execute(root(), &file(ConflictKind::Content))
                .is_err()
        );
    }
}
