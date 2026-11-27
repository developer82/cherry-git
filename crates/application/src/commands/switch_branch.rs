//! Command switching the checked-out branch (or checking out a commit).

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{SwitchKind, SwitchMode};

use crate::errors::ApplicationError;
use crate::ports::branch_checkout::BranchCheckout;

/// Result of a successful switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchOutcome {
    /// The branch now checked out (the abbreviated id for a commit).
    pub branch: String,
    /// Whether uncommitted changes were stashed first.
    pub stashed: bool,
}

/// Switches a repository to a branch, optionally stashing uncommitted
/// changes first.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct SwitchBranch {
    checkout: Arc<dyn BranchCheckout>,
}

impl SwitchBranch {
    /// Creates the command with injected branch checkout access.
    #[must_use]
    pub fn new(checkout: Arc<dyn BranchCheckout>) -> Self {
        Self { checkout }
    }

    /// Performs `kind` in the repository at `root`. With
    /// [`SwitchMode::StashFirst`] all changes are stashed before switching;
    /// if stashing fails nothing is switched.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        kind: &SwitchKind,
        mode: SwitchMode,
    ) -> Result<SwitchOutcome, ApplicationError> {
        let stashed = mode == SwitchMode::StashFirst;
        if stashed {
            let message = format!("Before switching to {}", kind.branch_name());
            self.checkout.stash_all(root, &message)?;
        }
        match kind {
            SwitchKind::Existing(name) => self.checkout.switch_to(root, name)?,
            SwitchKind::Track { remote, local } => {
                self.checkout.create_tracking(root, remote, local)?;
            }
            SwitchKind::Detach { commit, .. } => self.checkout.detach_at(root, commit)?,
        }
        tracing::info!(branch = kind.branch_name(), stashed, "switched branch");
        Ok(SwitchOutcome {
            branch: kind.branch_name().to_owned(),
            stashed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeCheckout;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn switches_to_an_existing_branch() {
        let checkout = Arc::new(FakeCheckout::default());
        let outcome = SwitchBranch::new(checkout.clone())
            .execute(
                root(),
                &SwitchKind::Existing("dev".into()),
                SwitchMode::Plain,
            )
            .unwrap();
        assert_eq!(
            outcome,
            SwitchOutcome {
                branch: "dev".into(),
                stashed: false
            }
        );
        assert_eq!(checkout.calls(), vec!["switch dev"]);
    }

    #[test]
    fn creates_a_tracking_branch_for_a_remote_one() {
        let checkout = Arc::new(FakeCheckout::default());
        let kind = SwitchKind::Track {
            remote: "origin/x".into(),
            local: "x".into(),
        };
        let outcome = SwitchBranch::new(checkout.clone())
            .execute(root(), &kind, SwitchMode::Plain)
            .unwrap();
        assert_eq!(outcome.branch, "x");
        assert_eq!(checkout.calls(), vec!["track origin/x x"]);
    }

    #[test]
    fn checks_out_a_commit_detached() {
        let checkout = Arc::new(FakeCheckout::default());
        let kind = SwitchKind::Detach {
            commit: "5d02e7a0000000000000000000000000000000ab".into(),
            short_id: "5d02e7a".into(),
        };
        let outcome = SwitchBranch::new(checkout.clone())
            .execute(root(), &kind, SwitchMode::StashFirst)
            .unwrap();
        assert_eq!(
            outcome,
            SwitchOutcome {
                branch: "5d02e7a".into(),
                stashed: true
            }
        );
        assert_eq!(
            checkout.calls(),
            vec![
                "stash Before switching to 5d02e7a",
                "detach 5d02e7a0000000000000000000000000000000ab"
            ]
        );
    }

    #[test]
    fn stashes_before_switching() {
        let checkout = Arc::new(FakeCheckout::default());
        let outcome = SwitchBranch::new(checkout.clone())
            .execute(
                root(),
                &SwitchKind::Existing("dev".into()),
                SwitchMode::StashFirst,
            )
            .unwrap();
        assert!(outcome.stashed);
        assert_eq!(
            checkout.calls(),
            vec!["stash Before switching to dev", "switch dev"]
        );
    }

    #[test]
    fn failed_stash_switches_nothing() {
        let checkout = Arc::new(FakeCheckout {
            fail: Some("stash"),
            ..FakeCheckout::default()
        });
        let result = SwitchBranch::new(checkout.clone()).execute(
            root(),
            &SwitchKind::Existing("dev".into()),
            SwitchMode::StashFirst,
        );
        assert!(result.unwrap_err().git_error().is_some());
        assert_eq!(checkout.calls(), vec!["stash Before switching to dev"]);
    }

    #[test]
    fn refused_switch_is_an_error() {
        let checkout = Arc::new(FakeCheckout {
            fail: Some("switch"),
            ..FakeCheckout::default()
        });
        let result = SwitchBranch::new(checkout).execute(
            root(),
            &SwitchKind::Existing("dev".into()),
            SwitchMode::Plain,
        );
        assert!(result.is_err());
    }
}
