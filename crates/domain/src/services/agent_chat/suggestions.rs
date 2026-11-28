//! Quick prompts offered before the agent has suggested any (a new chat),
//! chosen from the repository's state. The GUI shows them translated.

use crate::entities::repository::{Head, RepositorySnapshot};

/// Most quick prompts offered at once.
pub const MAX_QUICK_PROMPTS: usize = 4;

/// A quick prompt chosen by Cherry Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickPrompt {
    /// Help finishing an unfinished merge, rebase, or cherry-pick.
    ResolveConflicts,
    /// Explain the commit(s) in context.
    ExplainCommit,
    /// Review the commit(s) in context.
    ReviewCommit,
    /// Review the uncommitted changes.
    ReviewChanges,
    /// Write a commit message for the uncommitted changes.
    WriteCommitMessage,
    /// Bring in commits the upstream has.
    SyncWithUpstream,
    /// Get off a detached `HEAD`.
    LeaveDetachedHead,
    /// Summarize the current branch.
    SummarizeBranch,
    /// Summarize recent activity.
    WhatChangedRecently,
}

/// What the quick prompts are chosen from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChatSignals {
    /// An operation is unfinished or files are conflicted.
    pub conflicts: bool,
    /// Uncommitted changes exist.
    pub dirty: bool,
    /// Upstream commits not on the branch.
    pub behind: u32,
    /// `HEAD` is detached.
    pub detached: bool,
    /// At least one commit is in context.
    pub commit_in_context: bool,
}

impl ChatSignals {
    /// The signals of `snapshot`, with whether a commit is in context.
    #[must_use]
    pub fn from_snapshot(snapshot: &RepositorySnapshot, commit_in_context: bool) -> Self {
        Self {
            conflicts: snapshot.operation.is_some() || snapshot.working_tree.conflicted > 0,
            dirty: !snapshot.working_tree.is_clean(),
            behind: snapshot.upstream.map_or(0, |upstream| upstream.behind),
            detached: matches!(snapshot.head, Head::Detached(_)),
            commit_in_context,
        }
    }
}

/// The quick prompts for `signals`, most useful first.
#[must_use]
pub fn quick_prompts(signals: ChatSignals) -> Vec<QuickPrompt> {
    let mut prompts = Vec::new();
    if signals.conflicts {
        prompts.push(QuickPrompt::ResolveConflicts);
    }
    if signals.commit_in_context {
        prompts.push(QuickPrompt::ExplainCommit);
        prompts.push(QuickPrompt::ReviewCommit);
    }
    if signals.dirty && !signals.conflicts {
        prompts.push(QuickPrompt::ReviewChanges);
        prompts.push(QuickPrompt::WriteCommitMessage);
    }
    if signals.detached {
        prompts.push(QuickPrompt::LeaveDetachedHead);
    }
    if signals.behind > 0 {
        prompts.push(QuickPrompt::SyncWithUpstream);
    }
    prompts.push(QuickPrompt::SummarizeBranch);
    prompts.push(QuickPrompt::WhatChangedRecently);
    prompts.truncate(MAX_QUICK_PROMPTS);
    prompts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::repository::{AheadBehind, WorkingTreeStatus};
    use crate::value_objects::operations::InProgressOperation;

    #[test]
    fn quiet_repository_offers_summaries() {
        assert_eq!(
            quick_prompts(ChatSignals::default()),
            [
                QuickPrompt::SummarizeBranch,
                QuickPrompt::WhatChangedRecently
            ]
        );
    }

    #[test]
    fn conflicts_and_commits_come_first_and_list_is_capped() {
        let prompts = quick_prompts(ChatSignals {
            conflicts: true,
            dirty: true,
            behind: 2,
            detached: true,
            commit_in_context: true,
        });
        assert_eq!(
            prompts,
            [
                QuickPrompt::ResolveConflicts,
                QuickPrompt::ExplainCommit,
                QuickPrompt::ReviewCommit,
                QuickPrompt::LeaveDetachedHead,
            ]
        );
    }

    #[test]
    fn dirty_tree_offers_review_and_message() {
        assert_eq!(
            quick_prompts(ChatSignals {
                dirty: true,
                behind: 1,
                ..ChatSignals::default()
            }),
            [
                QuickPrompt::ReviewChanges,
                QuickPrompt::WriteCommitMessage,
                QuickPrompt::SyncWithUpstream,
                QuickPrompt::SummarizeBranch,
            ]
        );
    }

    #[test]
    fn signals_come_from_the_snapshot() {
        let snapshot = RepositorySnapshot {
            root: "/repo".into(),
            head: Head::Detached("abc".into()),
            head_commit: None,
            upstream: Some(AheadBehind {
                ahead: 0,
                behind: 3,
            }),
            unpublished_commits: None,
            unpushed_commit_ids: Vec::new(),
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
            stashes: Vec::new(),
            submodules: Vec::new(),
            worktrees: Vec::new(),
            commits: Vec::new(),
            working_tree: WorkingTreeStatus {
                changed: 1,
                ..WorkingTreeStatus::default()
            },
            last_fetch: None,
            remote_url: None,
            remotes: Vec::new(),
            operation: Some(InProgressOperation::Merge),
        };
        assert_eq!(
            ChatSignals::from_snapshot(&snapshot, true),
            ChatSignals {
                conflicts: true,
                dirty: true,
                behind: 3,
                detached: true,
                commit_in_context: true,
            }
        );
    }
}
