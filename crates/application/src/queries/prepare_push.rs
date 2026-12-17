//! Query run before choosing where to push: the destination a plain push
//! would use, and the remote branch the local branch tracks.

use std::path::Path;
use std::sync::Arc;

use crate::commands::branch_operations::RemoteBranchRef;
use crate::commands::sync::push_destination;
use crate::errors::ApplicationError;
use crate::ports::remote_sync::RemoteSync;
use crate::queries::prepare_branch_deletion::tracked_branch;

/// Where a branch goes by default, and what it tracks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushTargets {
    /// The destination [`crate::Push`] would use; `None` when no remote
    /// fits (several remotes and none configured).
    pub default: Option<RemoteBranchRef>,
    /// The remote branch the local branch tracks, if any.
    pub upstream: Option<RemoteBranchRef>,
}

/// Finds the push destinations to propose for a branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct PreparePush {
    remote: Arc<dyn RemoteSync>,
}

impl PreparePush {
    /// Creates the query with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// The push targets of `branch` in the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(&self, root: &Path, branch: &str) -> Result<PushTargets, ApplicationError> {
        let config = self.remote.push_config(root, branch)?;
        Ok(PushTargets {
            default: push_destination(&config, branch).map(|destination| RemoteBranchRef {
                remote: destination.remote,
                branch: destination.branch,
            }),
            upstream: tracked_branch(&config),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::ports::remote_sync::PushConfig;
    use crate::test_support::FakeOperations;

    fn targets(config: PushConfig) -> PushTargets {
        let fake = FakeOperations {
            push_config: config,
            ..FakeOperations::default()
        };
        PreparePush::new(Arc::new(fake))
            .execute(Path::new("/repo"), "topic")
            .unwrap()
    }

    fn target(remote: &str, branch: &str) -> Option<RemoteBranchRef> {
        Some(RemoteBranchRef {
            remote: remote.into(),
            branch: branch.into(),
        })
    }

    #[test]
    fn a_branch_without_upstream_defaults_to_its_own_name() {
        assert_eq!(
            targets(PushConfig {
                remotes: vec!["origin".into()],
                ..PushConfig::default()
            }),
            PushTargets {
                default: target("origin", "topic"),
                upstream: None,
            }
        );
    }

    #[test]
    fn a_tracked_branch_is_the_default() {
        assert_eq!(
            targets(PushConfig {
                remotes: vec!["origin".into()],
                branch_remote: Some("origin".into()),
                branch_merge: Some("refs/heads/shared".into()),
                ..PushConfig::default()
            }),
            PushTargets {
                default: target("origin", "shared"),
                upstream: target("origin", "shared"),
            }
        );
    }

    #[test]
    fn the_default_may_differ_from_the_upstream() {
        assert_eq!(
            targets(PushConfig {
                remotes: vec!["fork".into(), "origin".into()],
                push_default: Some("fork".into()),
                branch_remote: Some("origin".into()),
                branch_merge: Some("refs/heads/main".into()),
                ..PushConfig::default()
            }),
            PushTargets {
                default: target("fork", "topic"),
                upstream: target("origin", "main"),
            }
        );
    }

    #[test]
    fn several_remotes_without_configuration_have_no_default() {
        assert_eq!(
            targets(PushConfig {
                remotes: vec!["one".into(), "two".into()],
                ..PushConfig::default()
            }),
            PushTargets::default()
        );
    }

    #[test]
    fn reports_git_failures() {
        let fake = FakeOperations::failing("push-config", GitError::GitNotFound);
        assert!(
            PreparePush::new(Arc::new(fake))
                .execute(Path::new("/repo"), "topic")
                .is_err()
        );
    }
}
