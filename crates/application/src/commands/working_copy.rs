//! Commands preparing and making commits: staging, unstaging, and
//! discarding files or hunks, and committing.
//!
//! Each command re-reads the working tree first, so it refuses files with
//! unresolved conflicts (those belong to the conflict resolver) even when
//! the caller's view of the changes is out of date.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{ChangeSide, CommitMessage, HunkAction, HunkId, WorkingTreeChanges};

use crate::errors::{ApplicationError, ChangesProblem};
use crate::ports::working_copy::{CommitOptions, WorkingCopy};

fn rejected(problem: ChangesProblem) -> ApplicationError {
    ApplicationError::ChangesRejected(problem)
}

/// The paths of every file listed on `side`.
fn side_paths(changes: &WorkingTreeChanges, side: ChangeSide) -> Vec<String> {
    changes.side(side).map(|entry| entry.path.clone()).collect()
}

/// Refuses an empty `paths`, and any path with unresolved conflicts.
fn check_paths(changes: &WorkingTreeChanges, paths: &[String]) -> Result<(), ApplicationError> {
    if paths.is_empty() {
        return Err(rejected(ChangesProblem::NoFiles));
    }
    match paths
        .iter()
        .find(|path| changes.entry(path).is_some_and(|entry| entry.conflicted))
    {
        Some(path) => Err(rejected(ChangesProblem::Conflicted(path.clone()))),
        None => Ok(()),
    }
}

/// What to do with whole files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    /// Stage all their changes.
    Stage,
    /// Unstage them, keeping their changes in the working tree.
    Unstage,
    /// Throw away their unstaged changes (deleting untracked files).
    Discard,
}

/// Stages, unstages, or discards whole files.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct ChangeFiles {
    working_copy: Arc<dyn WorkingCopy>,
}

impl ChangeFiles {
    /// Creates the command with injected working-copy access.
    #[must_use]
    pub fn new(working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self { working_copy }
    }

    /// Applies `action` to `paths`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::ChangesRejected`] if `paths` is empty or has a
    /// conflicted file, or [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        action: FileAction,
        paths: &[String],
    ) -> Result<(), ApplicationError> {
        let changes = self.working_copy.changes(root)?;
        check_paths(&changes, paths)?;
        match action {
            FileAction::Stage => self.working_copy.stage(root, paths)?,
            FileAction::Unstage => self.working_copy.unstage(root, paths)?,
            FileAction::Discard => self.working_copy.discard(root, paths)?,
        }
        tracing::info!(?action, files = paths.len(), "changed files");
        Ok(())
    }

    /// Applies `action` to every file listed on the side it works on
    /// (unstaged files for stage and discard, staged files for unstage).
    /// Does nothing when there are none.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute_all(&self, root: &Path, action: FileAction) -> Result<(), ApplicationError> {
        let side = match action {
            FileAction::Stage | FileAction::Discard => ChangeSide::Unstaged,
            FileAction::Unstage => ChangeSide::Staged,
        };
        let changes = self.working_copy.changes(root)?;
        let paths = side_paths(&changes, side);
        if paths.is_empty() {
            return Ok(());
        }
        match action {
            FileAction::Stage => self.working_copy.stage(root, &paths)?,
            FileAction::Unstage => self.working_copy.unstage(root, &paths)?,
            FileAction::Discard => self.working_copy.discard(root, &paths)?,
        }
        tracing::info!(?action, files = paths.len(), "changed all files");
        Ok(())
    }
}

/// Stages, unstages, or discards one hunk of a file.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct ApplyHunk {
    working_copy: Arc<dyn WorkingCopy>,
}

impl ApplyHunk {
    /// Creates the command with injected working-copy access.
    #[must_use]
    pub fn new(working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self { working_copy }
    }

    /// Applies `action` to `hunk` of the file at `path`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::ChangesRejected`] if the file has conflicts, or
    /// [`ApplicationError::Repository`] if git fails
    /// ([`GitError::HunkChanged`](crate::GitError::HunkChanged) when the
    /// hunk is out of date).
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        action: HunkAction,
        hunk: &HunkId,
    ) -> Result<(), ApplicationError> {
        let changes = self.working_copy.changes(root)?;
        check_paths(&changes, &[path.to_owned()])?;
        self.working_copy.apply_hunk(root, path, action, hunk)?;
        tracing::info!(?action, "applied hunk");
        Ok(())
    }
}

/// The result of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Committed {
    /// Abbreviated id of the new commit.
    pub short_id: String,
    /// Whether the last commit was replaced.
    pub amended: bool,
}

/// Commits the staged changes, or amends the last commit.
///
/// Blocks on git (and the repository's hooks); run it off the UI thread.
#[derive(Clone)]
pub struct CommitChanges {
    working_copy: Arc<dyn WorkingCopy>,
}

impl CommitChanges {
    /// Creates the command with injected working-copy access.
    #[must_use]
    pub fn new(working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self { working_copy }
    }

    /// Commits with `message`, replacing the last commit when `amend` is
    /// set (amending needs no staged changes: it can only reword).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::ChangesRejected`] if the message is blank, files
    /// have conflicts, nothing is staged for a new commit, or there is no
    /// commit to amend; [`ApplicationError::Repository`] if git or a hook
    /// fails.
    pub fn execute(
        &self,
        root: &Path,
        message: &str,
        amend: bool,
    ) -> Result<Committed, ApplicationError> {
        self.commit(root, message, amend, false)
    }

    /// Commits with `message` like a new commit from [`Self::execute`], but
    /// when nothing is staged first stages every unstaged change (untracked
    /// files included). When something is staged, only that is committed.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::ChangesRejected`] if the message is blank, files
    /// have conflicts, or there are no changes at all;
    /// [`ApplicationError::Repository`] if git or a hook fails.
    pub fn execute_auto_staging(
        &self,
        root: &Path,
        message: &str,
    ) -> Result<Committed, ApplicationError> {
        self.commit(root, message, false, true)
    }

    fn commit(
        &self,
        root: &Path,
        message: &str,
        amend: bool,
        auto_stage: bool,
    ) -> Result<Committed, ApplicationError> {
        let message =
            CommitMessage::new(message).map_err(|_| rejected(ChangesProblem::EmptyMessage))?;
        let changes = self.working_copy.changes(root)?;
        if changes.has_conflicts() {
            return Err(rejected(ChangesProblem::Conflicts));
        }
        if amend {
            if self.working_copy.head_message(root)?.is_none() {
                return Err(rejected(ChangesProblem::NoCommitToAmend));
            }
        } else if changes.count(ChangeSide::Staged) == 0 {
            let unstaged = side_paths(&changes, ChangeSide::Unstaged);
            if !auto_stage || unstaged.is_empty() {
                return Err(rejected(ChangesProblem::NothingStaged));
            }
            self.working_copy.stage(root, &unstaged)?;
            tracing::info!(files = unstaged.len(), "auto-staged all changes");
        }
        let short_id = self
            .working_copy
            .commit(root, &message, CommitOptions { amend })?;
        tracing::info!(amend, "committed");
        Ok(Committed {
            short_id,
            amended: amend,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::{FakeWorkingCopy, WorkingCopyCall};
    use cherry_git_domain::{EntryState, WorkingTreeEntry};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn fake() -> Arc<FakeWorkingCopy> {
        Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::tracked("a", EntryState::Modified, EntryState::Modified),
            WorkingTreeEntry::untracked("b"),
            WorkingTreeEntry::conflict("c"),
        ]))
    }

    fn paths(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn problem(result: Result<impl std::fmt::Debug, ApplicationError>) -> ChangesProblem {
        result
            .expect_err("rejected")
            .changes_problem()
            .cloned()
            .expect("a changes problem")
    }

    #[test]
    fn file_actions_run_the_matching_git_operation() {
        let fake = fake();
        let command = ChangeFiles::new(fake.clone());
        for action in [FileAction::Stage, FileAction::Unstage, FileAction::Discard] {
            command
                .execute(root(), action, &paths(&["a", "b"]))
                .expect("ran");
        }
        assert_eq!(
            fake.calls(),
            [
                WorkingCopyCall::Stage(paths(&["a", "b"])),
                WorkingCopyCall::Unstage(paths(&["a", "b"])),
                WorkingCopyCall::Discard(paths(&["a", "b"])),
            ]
        );
    }

    #[test]
    fn file_actions_refuse_conflicted_files_and_empty_lists() {
        let fake = fake();
        let command = ChangeFiles::new(fake.clone());
        assert_eq!(
            problem(command.execute(root(), FileAction::Discard, &paths(&["a", "c"]))),
            ChangesProblem::Conflicted("c".into())
        );
        assert_eq!(
            problem(command.execute(root(), FileAction::Stage, &[])),
            ChangesProblem::NoFiles
        );
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn all_files_means_the_files_on_the_action_side() {
        let fake = fake();
        let command = ChangeFiles::new(fake.clone());
        command
            .execute_all(root(), FileAction::Stage)
            .expect("staged");
        command
            .execute_all(root(), FileAction::Unstage)
            .expect("unstaged");
        command
            .execute_all(root(), FileAction::Discard)
            .expect("discarded");
        assert_eq!(
            fake.calls(),
            [
                WorkingCopyCall::Stage(paths(&["a", "b"])),
                WorkingCopyCall::Unstage(paths(&["a"])),
                WorkingCopyCall::Discard(paths(&["a", "b"])),
            ]
        );
    }

    #[test]
    fn all_files_does_nothing_without_files() {
        let fake = Arc::new(FakeWorkingCopy::default());
        ChangeFiles::new(fake.clone())
            .execute_all(root(), FileAction::Unstage)
            .expect("nothing to do");
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn git_failures_are_reported() {
        let fake = fake();
        fake.fail_next(GitError::GitNotFound);
        let error = ChangeFiles::new(fake)
            .execute(root(), FileAction::Stage, &paths(&["a"]))
            .expect_err("failed");
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }

    #[test]
    fn hunks_are_applied_unless_the_file_is_conflicted() {
        let fake = fake();
        let command = ApplyHunk::new(fake.clone());
        let hunk = HunkId {
            header: "@@ -1 +1 @@".into(),
            body: "-a\n+b\n".into(),
        };
        command
            .execute(root(), "a", HunkAction::Unstage, &hunk)
            .expect("applied");
        assert_eq!(
            problem(command.execute(root(), "c", HunkAction::Stage, &hunk)),
            ChangesProblem::Conflicted("c".into())
        );
        assert_eq!(
            fake.calls(),
            [WorkingCopyCall::Hunk("a".into(), HunkAction::Unstage, hunk)]
        );
    }

    #[test]
    fn stale_hunks_are_reported_as_changed() {
        let fake = fake();
        fake.fail_next(GitError::HunkChanged);
        let hunk = HunkId {
            header: "@@ -1 +1 @@".into(),
            body: String::new(),
        };
        let error = ApplyHunk::new(fake)
            .execute(root(), "a", HunkAction::Stage, &hunk)
            .expect_err("stale");
        assert!(matches!(error.git_error(), Some(GitError::HunkChanged)));
    }

    fn staged_only() -> Arc<FakeWorkingCopy> {
        Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::tracked("a", EntryState::Added, EntryState::Unchanged),
            WorkingTreeEntry::untracked("b"),
        ]))
    }

    #[test]
    fn commit_uses_the_trimmed_message() {
        let fake = staged_only();
        let committed = CommitChanges::new(fake.clone())
            .execute(root(), "  Add a\n", false)
            .expect("committed");
        assert_eq!(
            committed,
            Committed {
                short_id: "abc1234".into(),
                amended: false
            }
        );
        assert_eq!(
            fake.calls(),
            [WorkingCopyCall::Commit("Add a".into(), false)]
        );
    }

    #[test]
    fn commit_needs_a_message_staged_files_and_no_conflicts() {
        let command = CommitChanges::new(staged_only());
        assert_eq!(
            problem(command.execute(root(), " ", false)),
            ChangesProblem::EmptyMessage
        );
        let unstaged = Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::untracked("b"),
        ]));
        assert_eq!(
            problem(CommitChanges::new(unstaged).execute(root(), "x", false)),
            ChangesProblem::NothingStaged
        );
        assert_eq!(
            problem(CommitChanges::new(fake()).execute(root(), "x", false)),
            ChangesProblem::Conflicts
        );
    }

    #[test]
    fn amend_needs_a_commit_but_no_staged_files() {
        let fake = Arc::new(FakeWorkingCopy::default());
        let command = CommitChanges::new(fake.clone());
        assert_eq!(
            problem(command.execute(root(), "x", true)),
            ChangesProblem::NoCommitToAmend
        );
        fake.set_head_message(Some("Old"));
        let committed = command.execute(root(), "New", true).expect("amended");
        assert!(committed.amended);
        assert_eq!(fake.calls(), [WorkingCopyCall::Commit("New".into(), true)]);
    }

    #[test]
    fn auto_staging_stages_every_change_when_nothing_is_staged() {
        let fake = Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::tracked("a", EntryState::Unchanged, EntryState::Modified),
            WorkingTreeEntry::untracked("b"),
        ]));
        let committed = CommitChanges::new(fake.clone())
            .execute_auto_staging(root(), "All")
            .expect("committed");
        assert!(!committed.amended);
        assert_eq!(
            fake.calls(),
            [
                WorkingCopyCall::Stage(paths(&["a", "b"])),
                WorkingCopyCall::Commit("All".into(), false),
            ]
        );
    }

    #[test]
    fn auto_staging_commits_only_the_staged_files_when_some_are_staged() {
        let fake = staged_only();
        CommitChanges::new(fake.clone())
            .execute_auto_staging(root(), "Only a")
            .expect("committed");
        assert_eq!(
            fake.calls(),
            [WorkingCopyCall::Commit("Only a".into(), false)]
        );
    }

    #[test]
    fn auto_staging_still_needs_changes_a_message_and_no_conflicts() {
        let empty = Arc::new(FakeWorkingCopy::default());
        let command = CommitChanges::new(empty.clone());
        assert_eq!(
            problem(command.execute_auto_staging(root(), "x")),
            ChangesProblem::NothingStaged
        );
        assert!(empty.calls().is_empty());
        let unstaged = Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::untracked("b"),
        ]));
        let command = CommitChanges::new(unstaged.clone());
        assert_eq!(
            problem(command.execute_auto_staging(root(), " ")),
            ChangesProblem::EmptyMessage
        );
        assert!(unstaged.calls().is_empty());
        assert_eq!(
            problem(CommitChanges::new(fake()).execute_auto_staging(root(), "x")),
            ChangesProblem::Conflicts
        );
    }
}
