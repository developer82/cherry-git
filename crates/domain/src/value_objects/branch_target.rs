//! What the user asked to switch to (a branch or a commit), and how the
//! switch is carried out.

use crate::entities::repository::LocalBranch;

/// A branch picked in the branch switcher, or a commit picked for checkout
/// in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchTarget {
    /// A local branch, by short name (e.g. `feature/x`).
    Local(String),
    /// A remote-tracking branch, by short name including the remote
    /// (e.g. `origin/feature/x`).
    Remote(String),
    /// A commit, checked out directly (detached `HEAD`).
    Commit {
        /// Full commit id.
        id: String,
        /// Abbreviated id, as shown to the user.
        short_id: String,
    },
}

impl BranchTarget {
    /// Name of the local branch that is checked out after switching (the
    /// abbreviated id for a commit).
    ///
    /// For a remote branch this drops the remote (the part before the first
    /// `/`); remote names containing `/` are not supported.
    #[must_use]
    pub fn local_name(&self) -> &str {
        match self {
            Self::Local(name) => name,
            Self::Remote(name) => name.split_once('/').map_or(name.as_str(), |(_, rest)| rest),
            Self::Commit { short_id, .. } => short_id,
        }
    }

    /// How to switch, given the repository's local branches: a remote
    /// branch whose local counterpart already exists switches to that local
    /// branch; otherwise a local branch tracking it is created.
    #[must_use]
    pub fn resolve(&self, local_branches: &[LocalBranch]) -> SwitchKind {
        match self {
            Self::Local(name) => SwitchKind::Existing(name.clone()),
            Self::Remote(remote) => {
                let local = self.local_name();
                if local_branches.iter().any(|branch| branch.name == local) {
                    SwitchKind::Existing(local.to_owned())
                } else {
                    SwitchKind::Track {
                        remote: remote.clone(),
                        local: local.to_owned(),
                    }
                }
            }
            Self::Commit { id, short_id } => SwitchKind::Detach {
                commit: id.clone(),
                short_id: short_id.clone(),
            },
        }
    }
}

/// The git operation that switches to a [`BranchTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchKind {
    /// Switch to an existing local branch.
    Existing(String),
    /// Create local branch `local` tracking remote branch `remote`, and
    /// switch to it.
    Track {
        /// Remote-tracking branch, e.g. `origin/feature`.
        remote: String,
        /// New local branch, e.g. `feature`.
        local: String,
    },
    /// Check out commit `commit` directly (detached `HEAD`).
    Detach {
        /// Full commit id.
        commit: String,
        /// Abbreviated id, as shown to the user.
        short_id: String,
    },
}

impl SwitchKind {
    /// Full ref (or, for a commit, the full id) of the commit that is
    /// checked out after switching.
    #[must_use]
    pub fn target_ref(&self) -> String {
        match self {
            Self::Existing(name) => format!("refs/heads/{name}"),
            Self::Track { remote, .. } => format!("refs/remotes/{remote}"),
            Self::Detach { commit, .. } => commit.clone(),
        }
    }

    /// Name of the branch checked out after switching; for a commit, its
    /// abbreviated id.
    #[must_use]
    pub fn branch_name(&self) -> &str {
        match self {
            Self::Existing(name) | Self::Track { local: name, .. } => name,
            Self::Detach { short_id, .. } => short_id,
        }
    }
}

/// What to do with uncommitted changes when switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchMode {
    /// Switch and carry the changes over (git refuses when they conflict).
    Plain,
    /// Stash all changes (including untracked files) first, then switch.
    StashFirst,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::repository::UpstreamState;

    fn local(name: &str) -> LocalBranch {
        LocalBranch {
            name: name.to_owned(),
            tip: "abc".to_owned(),
            upstream: UpstreamState::None,
        }
    }

    #[test]
    fn local_name_drops_only_the_remote() {
        assert_eq!(
            BranchTarget::Local("feature/x".into()).local_name(),
            "feature/x"
        );
        assert_eq!(
            BranchTarget::Remote("origin/feature/x".into()).local_name(),
            "feature/x"
        );
        assert_eq!(BranchTarget::Remote("odd".into()).local_name(), "odd");
    }

    #[test]
    fn local_target_switches_to_itself() {
        let kind = BranchTarget::Local("dev".into()).resolve(&[]);
        assert_eq!(kind, SwitchKind::Existing("dev".into()));
        assert_eq!(kind.target_ref(), "refs/heads/dev");
        assert_eq!(kind.branch_name(), "dev");
    }

    #[test]
    fn remote_target_reuses_an_existing_local_branch() {
        let kind = BranchTarget::Remote("origin/main".into()).resolve(&[local("main")]);
        assert_eq!(kind, SwitchKind::Existing("main".into()));
    }

    #[test]
    fn remote_target_without_local_branch_creates_a_tracking_one() {
        let kind = BranchTarget::Remote("origin/feature/x".into()).resolve(&[local("main")]);
        assert_eq!(
            kind,
            SwitchKind::Track {
                remote: "origin/feature/x".into(),
                local: "feature/x".into(),
            }
        );
        assert_eq!(kind.target_ref(), "refs/remotes/origin/feature/x");
        assert_eq!(kind.branch_name(), "feature/x");
    }

    #[test]
    fn commit_target_detaches_at_the_commit() {
        let target = BranchTarget::Commit {
            id: "5d02e7a0000000000000000000000000000000ab".into(),
            short_id: "5d02e7a".into(),
        };
        assert_eq!(target.local_name(), "5d02e7a");
        let kind = target.resolve(&[local("main")]);
        assert_eq!(
            kind,
            SwitchKind::Detach {
                commit: "5d02e7a0000000000000000000000000000000ab".into(),
                short_id: "5d02e7a".into(),
            }
        );
        assert_eq!(
            kind.target_ref(),
            "5d02e7a0000000000000000000000000000000ab"
        );
        assert_eq!(kind.branch_name(), "5d02e7a");
    }
}
