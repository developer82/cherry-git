//! Checks what switching to a branch would do to uncommitted changes.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{BranchTarget, LocalBranch, SwitchKind};

use crate::errors::ApplicationError;
use crate::ports::branch_checkout::BranchCheckout;

/// What switching to a branch involves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchCheck {
    /// The git operation that performs the switch.
    pub kind: SwitchKind,
    /// Number of paths with uncommitted changes.
    pub changed_files: usize,
    /// Changed paths that the target branch also changes; git refuses a
    /// plain switch while there are any. Sorted.
    pub blocked_files: Vec<String>,
}

impl SwitchCheck {
    /// Whether there are no uncommitted changes (switching needs no
    /// decision from the user).
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.changed_files == 0
    }

    /// Whether a plain switch (carrying the changes over) is possible.
    #[must_use]
    pub fn can_switch_without_stash(&self) -> bool {
        self.blocked_files.is_empty()
    }
}

/// Resolves a [`BranchTarget`] and finds uncommitted changes that would get
/// in the way of switching to it.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct PrepareBranchSwitch {
    checkout: Arc<dyn BranchCheckout>,
}

impl PrepareBranchSwitch {
    /// Creates the query with injected branch checkout access.
    #[must_use]
    pub fn new(checkout: Arc<dyn BranchCheckout>) -> Self {
        Self { checkout }
    }

    /// Checks switching the repository at `root` to `target`, given its
    /// `local_branches`. The target branch is only compared when there are
    /// uncommitted changes.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        target: &BranchTarget,
        local_branches: &[LocalBranch],
    ) -> Result<SwitchCheck, ApplicationError> {
        let kind = target.resolve(local_branches);
        let changed = self.checkout.changed_paths(root)?;
        let blocked_files = if changed.is_empty() {
            Vec::new()
        } else {
            let differing: HashSet<String> = self
                .checkout
                .paths_differing_from_head(root, &kind.target_ref())?
                .into_iter()
                .collect();
            let mut blocked: Vec<String> = changed
                .iter()
                .filter(|path| differing.contains(*path))
                .cloned()
                .collect();
            blocked.sort();
            blocked.dedup();
            blocked
        };
        Ok(SwitchCheck {
            kind,
            changed_files: changed.len(),
            blocked_files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeCheckout;
    use cherry_git_domain::UpstreamState;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn clean_tree_does_not_compare_the_target() {
        let checkout = Arc::new(FakeCheckout::default());
        let query = PrepareBranchSwitch::new(checkout.clone());
        let check = query
            .execute(root(), &BranchTarget::Local("dev".into()), &[])
            .unwrap();
        assert!(check.is_clean());
        assert!(check.can_switch_without_stash());
        assert_eq!(check.kind, SwitchKind::Existing("dev".into()));
        assert!(checkout.calls().is_empty());
    }

    #[test]
    fn changes_also_changed_by_the_target_block_a_plain_switch() {
        let checkout = Arc::new(FakeCheckout {
            changed: vec!["b.txt".into(), "a.txt".into(), "c.txt".into()],
            differing: vec!["c.txt".into(), "a.txt".into(), "z.txt".into()],
            ..FakeCheckout::default()
        });
        let query = PrepareBranchSwitch::new(checkout);
        let check = query
            .execute(root(), &BranchTarget::Remote("origin/x".into()), &[])
            .unwrap();
        assert!(!check.is_clean());
        assert_eq!(check.changed_files, 3);
        assert_eq!(check.blocked_files, vec!["a.txt", "c.txt"]);
        assert!(!check.can_switch_without_stash());
    }

    #[test]
    fn unrelated_changes_can_be_carried_over() {
        let checkout = Arc::new(FakeCheckout {
            changed: vec!["notes.md".into()],
            differing: vec!["src/lib.rs".into()],
            ..FakeCheckout::default()
        });
        let local = LocalBranch {
            name: "x".into(),
            tip: "1".into(),
            upstream: UpstreamState::None,
        };
        let query = PrepareBranchSwitch::new(checkout.clone());
        let check = query
            .execute(root(), &BranchTarget::Remote("origin/x".into()), &[local])
            .unwrap();
        assert!(!check.is_clean());
        assert!(check.can_switch_without_stash());
        // The existing local branch is compared, not the remote one.
        assert_eq!(checkout.calls(), vec!["diff refs/heads/x"]);
    }

    #[test]
    fn git_failures_are_repository_errors() {
        let checkout = Arc::new(FakeCheckout {
            fail: Some("status"),
            ..FakeCheckout::default()
        });
        let error = PrepareBranchSwitch::new(checkout)
            .execute(root(), &BranchTarget::Local("dev".into()), &[])
            .unwrap_err();
        assert!(matches!(
            error.git_error(),
            Some(GitError::CommandFailed { .. })
        ));
    }
}
