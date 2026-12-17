//! Commands exchanging commits with remotes: fetch, pull, and push.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{PullStrategy, choose_push_remote};

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;
use crate::ports::remote_sync::{PushConfig, PushDestination, RemoteSync};
use crate::ports::repository_operations::IntegrationResult;

/// Fetches every remote (pruning deleted branches, with tags).
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct Fetch {
    remote: Arc<dyn RemoteSync>,
}

impl Fetch {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Fetches into the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails or is cancelled.
    pub fn execute(&self, root: &Path, cancel: &CancellationToken) -> Result<(), ApplicationError> {
        self.remote.fetch_all(root, cancel)?;
        tracing::info!("fetched all remotes");
        Ok(())
    }
}

/// Fetches every remote without asking the user for credentials: the
/// automatic fetch the application runs on its own.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct BackgroundFetch {
    remote: Arc<dyn RemoteSync>,
}

impl BackgroundFetch {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Fetches into the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails, would need
    /// credentials, or is cancelled.
    pub fn execute(&self, root: &Path, cancel: &CancellationToken) -> Result<(), ApplicationError> {
        self.remote.fetch_all_unattended(root, cancel)?;
        tracing::debug!("fetched all remotes in the background");
        Ok(())
    }
}

/// Result of a pull.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullOutcome {
    /// Already up to date.
    UpToDate,
    /// New commits were integrated.
    Updated,
    /// Stopped with conflicts.
    Conflicts,
    /// The branches diverged and no strategy was configured: the user must
    /// choose merge or rebase.
    Diverged,
}

/// Pulls the checked-out branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct Pull {
    remote: Arc<dyn RemoteSync>,
}

impl Pull {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Pulls with `strategy`, or, when `None`, with the user's configured
    /// strategy (fast-forward only if they configured none). With
    /// `autostash`, uncommitted changes are stashed around the pull.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails or is cancelled.
    pub fn execute(
        &self,
        root: &Path,
        strategy: Option<PullStrategy>,
        autostash: bool,
        cancel: &CancellationToken,
    ) -> Result<PullOutcome, ApplicationError> {
        let strategy = match strategy {
            Some(strategy) => strategy,
            None => {
                let config = self.remote.pull_config(root)?;
                PullStrategy::for_config(config.rebase.as_deref(), config.fast_forward.as_deref())
            }
        };
        let outcome = match self.remote.pull(root, strategy, autostash, cancel) {
            Ok(IntegrationResult::UpToDate) => PullOutcome::UpToDate,
            Ok(IntegrationResult::Completed) => PullOutcome::Updated,
            Ok(IntegrationResult::Conflicts) => PullOutcome::Conflicts,
            Err(GitError::Diverged) => PullOutcome::Diverged,
            Err(error) => return Err(error.into()),
        };
        tracing::info!(?strategy, ?outcome, "pulled");
        Ok(outcome)
    }
}

/// Result of a push.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// Pushed to `destination`.
    Pushed(PushDestination),
    /// The remote has commits the local branch lacks.
    Rejected,
}

/// Where a branch with `config` is pushed: its upstream when that is on the
/// push remote, otherwise a branch of the same name, made the upstream.
/// `None` if no remote fits.
pub(crate) fn push_destination(config: &PushConfig, branch: &str) -> Option<PushDestination> {
    let remote = choose_push_remote(
        config.branch_push_remote.as_deref(),
        config.push_default.as_deref(),
        config.branch_remote.as_deref(),
        &config.remotes,
    )?;
    let upstream = config
        .branch_merge
        .as_deref()
        .and_then(|merge| merge.strip_prefix("refs/heads/"))
        .filter(|_| config.branch_remote.as_deref() == Some(remote));
    Some(PushDestination {
        remote: remote.to_owned(),
        branch: upstream.unwrap_or(branch).to_owned(),
        set_upstream: upstream.is_none(),
    })
}

/// Pushes a local branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct Push {
    remote: Arc<dyn RemoteSync>,
}

impl Push {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Where `branch` is pushed: its upstream when that is on the push
    /// remote, otherwise a branch of the same name, made the upstream.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::NoPushRemote`] if no remote fits, or
    /// [`ApplicationError::Repository`] if git fails.
    pub fn destination(
        &self,
        root: &Path,
        branch: &str,
    ) -> Result<PushDestination, ApplicationError> {
        let config = self.remote.push_config(root, branch)?;
        push_destination(&config, branch).ok_or(ApplicationError::NoPushRemote)
    }

    /// Pushes `branch` of the repository at `root` to its default
    /// destination. With `force`, overwrites the remote branch if it is
    /// where it was last fetched.
    ///
    /// # Errors
    ///
    /// As [`Self::destination`], or [`ApplicationError::Repository`] if git
    /// fails or is cancelled.
    pub fn execute(
        &self,
        root: &Path,
        branch: &str,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<PushOutcome, ApplicationError> {
        let destination = self.destination(root, branch)?;
        self.execute_to(root, branch, destination, force, cancel)
    }

    /// Pushes `branch` to `destination`, creating the remote branch if it
    /// does not exist. `force` is as in [`Self::execute`].
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails or is cancelled.
    pub fn execute_to(
        &self,
        root: &Path,
        branch: &str,
        destination: PushDestination,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<PushOutcome, ApplicationError> {
        match self.remote.push(root, branch, &destination, force, cancel) {
            Ok(()) => {
                tracing::info!(force, set_upstream = destination.set_upstream, "pushed");
                Ok(PushOutcome::Pushed(destination))
            }
            Err(GitError::Rejected { .. }) => Ok(PushOutcome::Rejected),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::remote_sync::PullConfig;
    use crate::test_support::FakeOperations;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn token() -> CancellationToken {
        CancellationToken::new()
    }

    #[test]
    fn fetch_calls_the_port() {
        let fake = Arc::new(FakeOperations::default());
        Fetch::new(fake.clone()).execute(root(), &token()).unwrap();
        assert_eq!(fake.calls(), vec!["fetch"]);
        let failing = Arc::new(FakeOperations::failing("fetch", GitError::Cancelled));
        let error = Fetch::new(failing).execute(root(), &token()).unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
    }

    #[test]
    fn background_fetch_calls_the_unattended_port() {
        let fake = Arc::new(FakeOperations::default());
        BackgroundFetch::new(fake.clone())
            .execute(root(), &token())
            .unwrap();
        assert_eq!(fake.calls(), vec!["fetch unattended"]);
    }

    #[test]
    fn background_fetch_reports_git_errors() {
        let failing = Arc::new(FakeOperations::failing(
            "fetch",
            GitError::AuthenticationFailed {
                message: "no credentials".into(),
            },
        ));
        let error = BackgroundFetch::new(failing)
            .execute(root(), &token())
            .unwrap_err();
        assert!(matches!(
            error.git_error(),
            Some(GitError::AuthenticationFailed { .. })
        ));
        let cancelled = Arc::new(FakeOperations::failing("fetch", GitError::Cancelled));
        let error = BackgroundFetch::new(cancelled)
            .execute(root(), &token())
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
    }

    #[test]
    fn pull_without_config_only_fast_forwards() {
        let fake = Arc::new(FakeOperations::default());
        let outcome = Pull::new(fake.clone())
            .execute(root(), None, false, &token())
            .unwrap();
        assert_eq!(outcome, PullOutcome::Updated);
        assert_eq!(fake.calls(), vec!["pull FastForwardOnly false"]);
    }

    #[test]
    fn pull_with_config_lets_git_decide() {
        let fake = Arc::new(FakeOperations {
            pull_config: PullConfig {
                rebase: Some("true".into()),
                fast_forward: None,
            },
            ..FakeOperations::default()
        });
        Pull::new(fake.clone())
            .execute(root(), None, true, &token())
            .unwrap();
        assert_eq!(fake.calls(), vec!["pull FromConfig true"]);
    }

    #[test]
    fn pull_with_explicit_strategy_skips_config() {
        let fake = Arc::new(FakeOperations::default());
        Pull::new(fake.clone())
            .execute(root(), Some(PullStrategy::Rebase), false, &token())
            .unwrap();
        assert_eq!(fake.calls(), vec!["pull Rebase false"]);
    }

    #[test]
    fn pull_maps_results() {
        let cases = [
            (Ok(IntegrationResult::UpToDate), PullOutcome::UpToDate),
            (Ok(IntegrationResult::Conflicts), PullOutcome::Conflicts),
            (Err(GitError::Diverged), PullOutcome::Diverged),
        ];
        for (result, expected) in cases {
            let fake = Arc::new(FakeOperations::default());
            *fake.integration.lock().unwrap() = Some(result);
            let outcome = Pull::new(fake).execute(root(), None, false, &token());
            assert_eq!(outcome.unwrap(), expected);
        }
        let failing = Arc::new(FakeOperations::failing("pull", GitError::GitNotFound));
        assert!(
            Pull::new(failing)
                .execute(root(), None, false, &token())
                .is_err()
        );
        let failing = Arc::new(FakeOperations::failing("config", GitError::GitNotFound));
        assert!(
            Pull::new(failing)
                .execute(root(), None, false, &token())
                .is_err()
        );
    }

    fn push_with(config: PushConfig) -> Arc<FakeOperations> {
        Arc::new(FakeOperations {
            push_config: config,
            ..FakeOperations::default()
        })
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn push_without_upstream_sets_it_on_origin() {
        let fake = push_with(PushConfig {
            remotes: names(&["origin"]),
            ..PushConfig::default()
        });
        let outcome = Push::new(fake.clone())
            .execute(root(), "feature", false, &token())
            .unwrap();
        let destination = PushDestination {
            remote: "origin".into(),
            branch: "feature".into(),
            set_upstream: true,
        };
        assert_eq!(outcome, PushOutcome::Pushed(destination));
        assert_eq!(fake.calls(), vec!["push feature origin feature true false"]);
    }

    #[test]
    fn push_with_upstream_uses_its_branch() {
        let fake = push_with(PushConfig {
            remotes: names(&["origin"]),
            branch_remote: Some("origin".into()),
            branch_merge: Some("refs/heads/main".into()),
            ..PushConfig::default()
        });
        Push::new(fake.clone())
            .execute(root(), "local-main", true, &token())
            .unwrap();
        assert_eq!(fake.calls(), vec!["push local-main origin main false true"]);
    }

    #[test]
    fn push_to_another_remote_than_the_upstream_sets_no_upstream_branch() {
        let fake = push_with(PushConfig {
            remotes: names(&["fork", "origin"]),
            push_default: Some("fork".into()),
            branch_remote: Some("origin".into()),
            branch_merge: Some("refs/heads/main".into()),
            ..PushConfig::default()
        });
        let destination = Push::new(fake).destination(root(), "main").unwrap();
        assert_eq!(destination.remote, "fork");
        assert!(destination.set_upstream);
    }

    #[test]
    fn push_to_a_chosen_destination_ignores_the_configuration() {
        let fake = push_with(PushConfig {
            remotes: names(&["origin"]),
            branch_remote: Some("origin".into()),
            branch_merge: Some("refs/heads/main".into()),
            ..PushConfig::default()
        });
        let destination = PushDestination {
            remote: "fork".into(),
            branch: "release/1.2".into(),
            set_upstream: false,
        };
        let outcome = Push::new(fake.clone())
            .execute_to(root(), "main", destination.clone(), false, &token())
            .unwrap();
        assert_eq!(outcome, PushOutcome::Pushed(destination));
        assert_eq!(fake.calls(), vec!["push main fork release/1.2 false false"]);
    }

    #[test]
    fn push_without_remote_is_an_error() {
        let fake = push_with(PushConfig::default());
        let error = Push::new(fake.clone())
            .execute(root(), "main", false, &token())
            .unwrap_err();
        assert!(matches!(error, ApplicationError::NoPushRemote));
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn rejected_push_is_an_outcome() {
        let mut fake = FakeOperations::failing(
            "push",
            GitError::Rejected {
                message: "non-fast-forward".into(),
            },
        );
        fake.push_config.remotes = names(&["origin"]);
        let outcome = Push::new(Arc::new(fake))
            .execute(root(), "main", false, &token())
            .unwrap();
        assert_eq!(outcome, PushOutcome::Rejected);
        let mut fake = FakeOperations::failing("push", GitError::Cancelled);
        fake.push_config.remotes = names(&["origin"]);
        assert!(
            Push::new(Arc::new(fake))
                .execute(root(), "main", false, &token())
                .is_err()
        );
    }
}
