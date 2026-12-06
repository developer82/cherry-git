//! Query for the Files screen: every file of the working tree with its
//! uncommitted change.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{FileTreeEntry, annotate_files};

use crate::errors::ApplicationError;
use crate::ports::repository_listing::RepositoryListing;
use crate::ports::working_copy::WorkingCopy;

/// Lists a working tree's files (tracked, and untracked but not ignored)
/// with their uncommitted changes.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadFileTree {
    listing: Arc<dyn RepositoryListing>,
    working_copy: Arc<dyn WorkingCopy>,
}

impl LoadFileTree {
    /// Creates the query with the injected ports.
    #[must_use]
    pub fn new(listing: Arc<dyn RepositoryListing>, working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self {
            listing,
            working_copy,
        }
    }

    /// The files of the repository at `root`, sorted by path.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(&self, root: &Path) -> Result<Vec<FileTreeEntry>, ApplicationError> {
        let paths = self.listing.list_files(root)?;
        let changes = self.working_copy.changes(root)?;
        Ok(annotate_files(paths, &changes))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use cherry_git_domain::{FileTreeChange, WorkingTreeEntry};

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeWorkingCopy;

    struct Listing(Result<Vec<String>, ()>);

    impl RepositoryListing for Listing {
        fn list_files(&self, _: &Path) -> Result<Vec<String>, GitError> {
            self.0.clone().map_err(|()| GitError::GitNotFound)
        }
    }

    #[test]
    fn files_carry_their_changes() {
        let query = LoadFileTree::new(
            Arc::new(Listing(Ok(vec!["src/main.rs".into(), "notes.txt".into()]))),
            Arc::new(FakeWorkingCopy::with_changes(vec![
                WorkingTreeEntry::untracked("notes.txt"),
            ])),
        );
        let files = query.execute(Path::new("/repo")).unwrap();
        let summary: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.change)).collect();
        assert_eq!(
            summary,
            vec![
                ("notes.txt", Some(FileTreeChange::Untracked)),
                ("src/main.rs", None),
            ]
        );
    }

    #[test]
    fn listing_failures_are_reported() {
        let query = LoadFileTree::new(
            Arc::new(Listing(Err(()))),
            Arc::new(FakeWorkingCopy::default()),
        );
        assert!(matches!(
            query.execute(Path::new("/repo")),
            Err(ApplicationError::Repository(GitError::GitNotFound))
        ));
    }
}
