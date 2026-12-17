//! Query run before deleting a local branch: which remote branch it
//! tracks, so the user can delete that too.

use std::path::Path;
use std::sync::Arc;

use crate::commands::branch_operations::RemoteBranchRef;
use crate::errors::ApplicationError;
use crate::ports::remote_sync::{PushConfig, RemoteSync};

/// Finds the remote branch a local branch tracks.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct PrepareBranchDeletion {
    remote: Arc<dyn RemoteSync>,
}

impl PrepareBranchDeletion {
    /// Creates the query with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// The remote branch `branch` tracks (`branch.<name>.remote` and
    /// `branch.<name>.merge`), or `None` when it tracks nothing, tracks a
    /// local branch (remote `.`), or tracks something other than a branch.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        branch: &str,
    ) -> Result<Option<RemoteBranchRef>, ApplicationError> {
        let config = self.remote.push_config(root, branch)?;
        Ok(tracked_branch(&config))
    }
}

/// The remote branch `config`'s branch tracks, or `None` when it tracks
/// nothing, a local branch (remote `.`), or something other than a branch.
pub(crate) fn tracked_branch(config: &PushConfig) -> Option<RemoteBranchRef> {
    let remote = config
        .branch_remote
        .as_deref()
        .filter(|remote| !remote.is_empty() && *remote != ".")?;
    let branch = config
        .branch_merge
        .as_deref()?
        .strip_prefix("refs/heads/")
        .filter(|name| !name.is_empty())?;
    Some(RemoteBranchRef {
        remote: remote.to_owned(),
        branch: branch.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeOperations;

    fn upstream(remote: Option<&str>, merge: Option<&str>) -> Option<RemoteBranchRef> {
        let fake = FakeOperations {
            push_config: PushConfig {
                branch_remote: remote.map(str::to_owned),
                branch_merge: merge.map(str::to_owned),
                ..PushConfig::default()
            },
            ..FakeOperations::default()
        };
        PrepareBranchDeletion::new(Arc::new(fake))
            .execute(Path::new("/repo"), "topic")
            .unwrap()
    }

    #[test]
    fn finds_the_tracked_remote_branch() {
        assert_eq!(
            upstream(Some("origin"), Some("refs/heads/feature/x")),
            Some(RemoteBranchRef {
                remote: "origin".into(),
                branch: "feature/x".into(),
            })
        );
    }

    #[test]
    fn ignores_missing_local_or_non_branch_upstreams() {
        assert_eq!(upstream(None, None), None);
        assert_eq!(upstream(Some("origin"), None), None);
        assert_eq!(upstream(None, Some("refs/heads/main")), None);
        assert_eq!(upstream(Some("."), Some("refs/heads/main")), None);
        assert_eq!(upstream(Some(""), Some("refs/heads/main")), None);
        assert_eq!(upstream(Some("origin"), Some("refs/tags/v1")), None);
        assert_eq!(upstream(Some("origin"), Some("refs/heads/")), None);
    }

    #[test]
    fn reports_git_failures() {
        let fake = FakeOperations::failing("push-config", GitError::GitNotFound);
        assert!(
            PrepareBranchDeletion::new(Arc::new(fake))
                .execute(Path::new("/repo"), "topic")
                .is_err()
        );
    }
}
