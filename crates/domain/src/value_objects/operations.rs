//! Options and states of repository operations started from the toolbar
//! (pull, push, merge, rebase, stash).

/// How a branch is merged into the checked-out one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MergeMode {
    /// Fast-forward when possible, otherwise create a merge commit (git's
    /// default).
    #[default]
    FastForwardIfPossible,
    /// Always create a merge commit (`--no-ff`).
    NoFastForward,
    /// Only fast-forward; refuse otherwise (`--ff-only`).
    FastForwardOnly,
    /// Put the combined changes in the index without committing
    /// (`--squash`).
    Squash,
}

/// How a pull integrates the upstream changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullStrategy {
    /// Plain `git pull`: the user's `pull.rebase` / `pull.ff` configuration
    /// decides.
    FromConfig,
    /// Only fast-forward (`--ff-only`).
    FastForwardOnly,
    /// Merge the upstream (`--no-rebase`).
    Merge,
    /// Rebase onto the upstream (`--rebase`).
    Rebase,
}

impl PullStrategy {
    /// The strategy for a toolbar Pull: the user's configuration when they
    /// set `pull.rebase` or `pull.ff`, otherwise fast-forward only (the
    /// caller offers merge or rebase when the branches diverged).
    #[must_use]
    pub fn for_config(pull_rebase: Option<&str>, pull_ff: Option<&str>) -> Self {
        if pull_rebase.is_some() || pull_ff.is_some() {
            Self::FromConfig
        } else {
            Self::FastForwardOnly
        }
    }
}

/// A multi-step operation git has started and not finished, usually
/// because of conflicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InProgressOperation {
    /// A merge (`MERGE_HEAD` exists).
    Merge,
    /// A rebase, at `step` of `total` (both 0 when unknown).
    Rebase {
        /// Commit being applied, 1-based.
        step: u32,
        /// Commits to apply.
        total: u32,
    },
    /// A cherry-pick (`CHERRY_PICK_HEAD` exists).
    CherryPick,
    /// A revert (`REVERT_HEAD` exists).
    Revert,
    /// Applying a stash left conflicts (unmerged files without any of the
    /// operations above).
    StashApply,
}

/// The version of a conflicted file to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    /// The checked-out side (`--ours`).
    Ours,
    /// The incoming side (`--theirs`).
    Theirs,
    /// Delete the file.
    Delete,
}

/// The remote a branch is pushed to: the branch's `pushRemote`, then
/// `remote.pushDefault`, then the branch's `remote`, then `origin`, then
/// the only remote. `None` when nothing fits.
#[must_use]
pub fn choose_push_remote<'a>(
    branch_push_remote: Option<&'a str>,
    push_default: Option<&'a str>,
    branch_remote: Option<&'a str>,
    remotes: &'a [String],
) -> Option<&'a str> {
    let configured = [branch_push_remote, push_default, branch_remote]
        .into_iter()
        .flatten()
        // `.` means the local repository: not a remote to push to.
        .find(|remote| remotes.iter().any(|name| name == remote));
    configured
        .or_else(|| {
            remotes
                .iter()
                .find(|name| *name == "origin")
                .map(String::as_str)
        })
        .or(match remotes {
            [only] => Some(only.as_str()),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_follows_config_only_when_set() {
        assert_eq!(
            PullStrategy::for_config(None, None),
            PullStrategy::FastForwardOnly
        );
        assert_eq!(
            PullStrategy::for_config(Some("true"), None),
            PullStrategy::FromConfig
        );
        assert_eq!(
            PullStrategy::for_config(None, Some("only")),
            PullStrategy::FromConfig
        );
        assert_eq!(MergeMode::default(), MergeMode::FastForwardIfPossible);
    }

    fn remotes(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn push_remote_prefers_configuration_then_origin_then_only_remote() {
        let all = remotes(&["fork", "origin", "upstream"]);
        assert_eq!(
            choose_push_remote(Some("fork"), Some("upstream"), None, &all),
            Some("fork")
        );
        assert_eq!(
            choose_push_remote(None, Some("upstream"), Some("fork"), &all),
            Some("upstream")
        );
        assert_eq!(
            choose_push_remote(None, None, Some("fork"), &all),
            Some("fork")
        );
        assert_eq!(choose_push_remote(None, None, None, &all), Some("origin"));
        // Configured names that are not remotes are skipped.
        assert_eq!(
            choose_push_remote(Some("gone"), None, Some("."), &all),
            Some("origin")
        );
        let single = remotes(&["github"]);
        assert_eq!(
            choose_push_remote(None, None, None, &single),
            Some("github")
        );
        let two = remotes(&["a", "b"]);
        assert_eq!(choose_push_remote(None, None, None, &two), None);
        assert_eq!(choose_push_remote(None, None, None, &[]), None);
    }
}
