//! Hand-written fakes for application ports, shared by unit tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_domain::{
    ArchiveFormat, BranchName, ChangeDetails, ChangeTarget, ConflictSide, ConflictedFile, DiffLine,
    Head, InProgressOperation, MergeMode, PullStrategy, RecentRepositories, RemoteName, RemoteUrl,
    RepositorySnapshot, ResetMode, TagName, WorkingTreeStatus,
};

use crate::ports::app_cache::{AppCache, AppCacheError, CacheCategory};
use crate::ports::branch_checkout::BranchCheckout;
use crate::ports::cancellation::CancellationToken;
use crate::ports::conflict_resolution::ConflictResolution;
use crate::ports::disk_usage::{DiskUsageError, RepositoryDiskUsage};
use crate::ports::git_repository::{GitError, GitRepository};
use crate::ports::recent_repositories_store::{
    RecentRepositoriesStore, RecentRepositoriesStoreError,
};
use crate::ports::remote_sync::{PullConfig, PushConfig, PushDestination, RemoteSync};
use crate::ports::repository_operations::{
    BranchDeletion, IntegrationResult, RepositoryOperations,
};

/// A minimal snapshot of the repository at `root` on branch `main`.
pub(crate) fn snapshot(root: &Path) -> RepositorySnapshot {
    RepositorySnapshot {
        root: root.to_owned(),
        head: Head::Branch("main".into()),
        head_commit: None,
        upstream: None,
        unpublished_commits: None,
        unpushed_commit_ids: Vec::new(),
        local_branches: vec![],
        remote_branches: vec![],
        tags: vec![],
        stashes: vec![],
        submodules: vec![],
        worktrees: vec![],
        commits: vec![],
        working_tree: WorkingTreeStatus::default(),
        last_fetch: None,
        remote_url: None,
        remotes: vec![],
        operation: None,
    }
}

/// Fake git: knows a fixed set of repositories (directory → root).
#[derive(Default)]
pub(crate) struct FakeGit {
    /// Directory → repository root.
    pub roots: HashMap<PathBuf, PathBuf>,
    /// Repository root → checked-out branch (`None` = detached).
    pub branches: HashMap<PathBuf, Option<String>>,
    /// Repository root → time of the checked-out commit (`None` = no
    /// commits yet). Roots missing here fail like `current_branch`.
    pub commit_times: HashMap<PathBuf, Option<std::time::SystemTime>>,
    /// History limits passed to `snapshot`.
    pub snapshot_limits: Mutex<Vec<usize>>,
    /// When set, every call fails as if git were missing.
    pub missing: bool,
    /// Path → contents in `HEAD` (missing = not in `HEAD`).
    pub head_files: HashMap<String, Vec<u8>>,
}

impl FakeGit {
    /// A fake knowing one repository rooted at `root`, also reachable from
    /// `root/sub`.
    pub(crate) fn with_repository(root: &str) -> Self {
        let root = PathBuf::from(root);
        let mut git = Self::default();
        git.roots.insert(root.clone(), root.clone());
        git.roots.insert(root.join("sub"), root.clone());
        git.branches.insert(root, Some("main".into()));
        git
    }

    fn check(&self) -> Result<(), GitError> {
        if self.missing {
            Err(GitError::GitNotFound)
        } else {
            Ok(())
        }
    }
}

impl GitRepository for FakeGit {
    fn resolve_root(&self, path: &Path) -> Result<PathBuf, GitError> {
        self.check()?;
        self.roots
            .get(path)
            .cloned()
            .ok_or_else(|| GitError::NotARepository(path.to_owned()))
    }

    fn snapshot(&self, root: &Path, max_commits: usize) -> Result<RepositorySnapshot, GitError> {
        self.check()?;
        self.snapshot_limits.lock().unwrap().push(max_commits);
        Ok(snapshot(root))
    }

    fn current_branch(&self, root: &Path) -> Result<Option<String>, GitError> {
        self.check()?;
        self.branches
            .get(root)
            .cloned()
            .ok_or_else(|| GitError::NotARepository(root.to_owned()))
    }

    fn last_commit_time(&self, root: &Path) -> Result<Option<std::time::SystemTime>, GitError> {
        self.check()?;
        self.commit_times
            .get(root)
            .copied()
            .ok_or_else(|| GitError::NotARepository(root.to_owned()))
    }

    fn change_details(
        &self,
        _root: &Path,
        target: &ChangeTarget,
    ) -> Result<ChangeDetails, GitError> {
        self.check()?;
        Ok(ChangeDetails {
            target: target.clone(),
            short_id: String::new(),
            subject: "subject".into(),
            body: String::new(),
            author: String::new(),
            author_email: String::new(),
            date: String::new(),
            parent_count: 1,
            files: vec![],
        })
    }

    fn commit_message(&self, _root: &Path, id: &str) -> Result<String, GitError> {
        self.check()?;
        Ok(format!("message of {id}\n\nbody"))
    }

    fn file_diff(
        &self,
        _root: &Path,
        _target: &ChangeTarget,
        path: &str,
        _context: cherry_git_domain::DiffContext,
    ) -> Result<Vec<DiffLine>, GitError> {
        self.check()?;
        Ok(vec![DiffLine {
            kind: cherry_git_domain::DiffLineKind::Hunk,
            old_line: None,
            new_line: None,
            text: path.to_owned(),
            crlf: false,
            missing_newline: false,
        }])
    }

    fn file_at_head(&self, _root: &Path, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        self.check()?;
        Ok(self.head_files.get(path).cloned())
    }
}

/// Fake recent-repositories store recording saves; loads and saves can be
/// made to fail.
#[derive(Default)]
pub(crate) struct FakeRecentStore {
    pub saved: Mutex<Option<RecentRepositories>>,
    pub fail_load: bool,
    pub fail_save: bool,
}

impl FakeRecentStore {
    /// A store whose saved list is `paths`.
    pub(crate) fn with(paths: &[&str]) -> Self {
        Self {
            saved: Mutex::new(Some(RecentRepositories::from_paths(
                paths.iter().map(PathBuf::from),
            ))),
            ..Self::default()
        }
    }

    /// The saved list, if any.
    pub(crate) fn saved(&self) -> Option<RecentRepositories> {
        self.saved.lock().unwrap().clone()
    }
}

impl RecentRepositoriesStore for FakeRecentStore {
    fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError> {
        if self.fail_load {
            return Err("unreadable".into());
        }
        Ok(self.saved().unwrap_or_default())
    }

    fn save(&self, recent: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError> {
        if self.fail_save {
            return Err("disk full".into());
        }
        *self.saved.lock().unwrap() = Some(recent.clone());
        Ok(())
    }
}

/// Fake cache directory with a fixed size per category, recording clears.
#[derive(Default)]
pub(crate) struct FakeAppCache {
    pub size: u64,
    pub fail: bool,
    pub cleared: Mutex<Vec<&'static str>>,
}

impl FakeAppCache {
    /// A cache whose every category uses `size` bytes.
    pub(crate) fn with_size(size: u64) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// What was cleared, in order (`"all"` or a category name).
    pub(crate) fn cleared(&self) -> Vec<&'static str> {
        self.cleared.lock().unwrap().clone()
    }

    fn check(&self) -> Result<(), AppCacheError> {
        if self.fail {
            Err("permission denied".into())
        } else {
            Ok(())
        }
    }
}

impl AppCache for FakeAppCache {
    fn size(&self, _: CacheCategory) -> Result<u64, AppCacheError> {
        self.check().map(|()| self.size)
    }

    fn clear(&self, category: CacheCategory) -> Result<(), AppCacheError> {
        self.check()?;
        let name = match category {
            CacheCategory::AuthorPhotos => "author-photos",
        };
        self.cleared.lock().unwrap().push(name);
        Ok(())
    }

    fn clear_all(&self) -> Result<(), AppCacheError> {
        self.check()?;
        self.cleared.lock().unwrap().push("all");
        Ok(())
    }
}

/// Fake branch checkout recording calls; one operation can be made to fail.
#[derive(Default)]
pub(crate) struct FakeCheckout {
    /// Returned by `changed_paths`.
    pub changed: Vec<String>,
    /// Returned by `paths_differing_from_head`.
    pub differing: Vec<String>,
    /// Operation that fails: `status`, `diff`, `switch`, `track`, or `stash`.
    pub fail: Option<&'static str>,
    /// Calls made, e.g. `switch dev` (`changed_paths` is not recorded).
    pub calls: Mutex<Vec<String>>,
}

impl FakeCheckout {
    /// Recorded calls, in order.
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, operation: &'static str, call: String) -> Result<(), GitError> {
        self.calls.lock().unwrap().push(call);
        self.check(operation)
    }

    fn check(&self, operation: &'static str) -> Result<(), GitError> {
        if self.fail == Some(operation) {
            Err(GitError::CommandFailed {
                command: operation.to_owned(),
                message: "refused".to_owned(),
            })
        } else {
            Ok(())
        }
    }
}

impl BranchCheckout for FakeCheckout {
    fn changed_paths(&self, _: &Path) -> Result<Vec<String>, GitError> {
        self.check("status")?;
        Ok(self.changed.clone())
    }

    fn paths_differing_from_head(&self, _: &Path, target: &str) -> Result<Vec<String>, GitError> {
        self.record("diff", format!("diff {target}"))?;
        Ok(self.differing.clone())
    }

    fn switch_to(&self, _: &Path, name: &str) -> Result<(), GitError> {
        self.record("switch", format!("switch {name}"))
    }

    fn create_tracking(&self, _: &Path, remote: &str, local: &str) -> Result<(), GitError> {
        self.record("track", format!("track {remote} {local}"))
    }

    fn detach_at(&self, _: &Path, commit: &str) -> Result<(), GitError> {
        self.record("detach", format!("detach {commit}"))
    }

    fn stash_all(&self, _: &Path, message: &str) -> Result<(), GitError> {
        self.record("stash", format!("stash {message}"))
    }
}

/// Fake remote sync, repository operations, and conflict resolution,
/// recording calls. One operation can be made to fail with a chosen error.
#[derive(Default)]
pub(crate) struct FakeOperations {
    /// Returned by `pull_config`.
    pub pull_config: PullConfig,
    /// Returned by `push_config`.
    pub push_config: PushConfig,
    /// Result of pull, merge, rebase, pop, and continue (default
    /// `Completed`).
    pub integration: Mutex<Option<Result<IntegrationResult, GitError>>>,
    /// Whether `delete_branch` without `force` reports an unmerged branch.
    pub unmerged: bool,
    /// Returned by `conflicted_files`.
    pub conflicted: Vec<ConflictedFile>,
    /// Returned by `read_conflict`.
    pub conflict_text: Mutex<String>,
    /// Operation that fails, and how.
    pub fail: Option<(&'static str, Mutex<Option<GitError>>)>,
    /// Calls made (queries such as `pull_config` are not recorded).
    pub calls: Mutex<Vec<String>>,
}

impl FakeOperations {
    /// A fake whose `operation` fails with `error` (once).
    pub(crate) fn failing(operation: &'static str, error: GitError) -> Self {
        Self {
            fail: Some((operation, Mutex::new(Some(error)))),
            ..Self::default()
        }
    }

    /// Recorded calls, in order.
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn check(&self, operation: &'static str) -> Result<(), GitError> {
        match &self.fail {
            Some((failing, error)) if *failing == operation => Err(error
                .lock()
                .unwrap()
                .take()
                .unwrap_or(GitError::GitNotFound)),
            _ => Ok(()),
        }
    }

    fn record(&self, operation: &'static str, call: String) -> Result<(), GitError> {
        self.calls.lock().unwrap().push(call);
        self.check(operation)
    }

    fn integration(&self) -> Result<IntegrationResult, GitError> {
        self.integration
            .lock()
            .unwrap()
            .take()
            .unwrap_or(Ok(IntegrationResult::Completed))
    }
}

impl RemoteSync for FakeOperations {
    fn fetch_all(&self, _: &Path, _: &CancellationToken) -> Result<(), GitError> {
        self.record("fetch", "fetch".into())
    }

    fn fetch_all_unattended(&self, _: &Path, _: &CancellationToken) -> Result<(), GitError> {
        self.record("fetch", "fetch unattended".into())
    }

    fn pull_config(&self, _: &Path) -> Result<PullConfig, GitError> {
        self.check("config")?;
        Ok(self.pull_config.clone())
    }

    fn pull(
        &self,
        _: &Path,
        strategy: PullStrategy,
        autostash: bool,
        _: &CancellationToken,
    ) -> Result<IntegrationResult, GitError> {
        self.record("pull", format!("pull {strategy:?} {autostash}"))?;
        self.integration()
    }

    fn push_config(&self, _: &Path, _: &str) -> Result<PushConfig, GitError> {
        self.check("push-config")?;
        Ok(self.push_config.clone())
    }

    fn push(
        &self,
        _: &Path,
        source: &str,
        destination: &PushDestination,
        force: bool,
        _: &CancellationToken,
    ) -> Result<(), GitError> {
        let PushDestination {
            remote,
            branch,
            set_upstream,
        } = destination;
        self.record(
            "push",
            format!("push {source} {remote} {branch} {set_upstream} {force}"),
        )
    }

    fn push_tag(
        &self,
        _: &Path,
        remote: &str,
        tag: &TagName,
        _: &CancellationToken,
    ) -> Result<(), GitError> {
        self.record("push-tag", format!("push-tag {remote} {tag}"))
    }

    fn delete_remote_branch(
        &self,
        _: &Path,
        remote: &str,
        branch: &str,
        _: &CancellationToken,
    ) -> Result<(), GitError> {
        self.record("delete-remote", format!("delete-remote {remote} {branch}"))
    }
}

impl RepositoryOperations for FakeOperations {
    fn create_branch(
        &self,
        _: &Path,
        name: &BranchName,
        base: &str,
        switch: bool,
    ) -> Result<(), GitError> {
        self.record("branch", format!("branch {name} {base} {switch}"))
    }

    fn delete_branch(
        &self,
        _: &Path,
        name: &BranchName,
        force: bool,
    ) -> Result<BranchDeletion, GitError> {
        self.record("delete-branch", format!("delete-branch {name} {force}"))?;
        Ok(if self.unmerged && !force {
            BranchDeletion::NotFullyMerged
        } else {
            BranchDeletion::Deleted
        })
    }

    fn add_remote(&self, _: &Path, name: &RemoteName, url: &RemoteUrl) -> Result<(), GitError> {
        self.record("remote", format!("remote {name} {}", url.as_str()))
    }

    fn merge(
        &self,
        _: &Path,
        branch: &str,
        mode: MergeMode,
        autostash: bool,
    ) -> Result<IntegrationResult, GitError> {
        self.record("merge", format!("merge {branch} {mode:?} {autostash}"))?;
        self.integration()
    }

    fn rebase(&self, _: &Path, onto: &str, autostash: bool) -> Result<IntegrationResult, GitError> {
        self.record("rebase", format!("rebase {onto} {autostash}"))?;
        self.integration()
    }

    fn stash_push(
        &self,
        _: &Path,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<(), GitError> {
        self.record("stash", format!("stash {message:?} {include_untracked}"))
    }

    fn stash_pop(&self, _: &Path) -> Result<IntegrationResult, GitError> {
        self.record("pop", "pop".into())?;
        self.integration()
    }

    fn stash_apply(&self, _: &Path, id: &str, pop: bool) -> Result<IntegrationResult, GitError> {
        self.record("apply", format!("apply {id} {pop}"))?;
        self.integration()
    }

    fn stash_drop(&self, _: &Path, id: &str) -> Result<(), GitError> {
        self.record("drop", format!("drop {id}"))
    }

    fn unstage_all(&self, _: &Path) -> Result<(), GitError> {
        self.record("unstage", "unstage".into())
    }

    fn in_progress(&self, _: &Path) -> Result<Option<InProgressOperation>, GitError> {
        Ok(None)
    }

    fn continue_operation(
        &self,
        _: &Path,
        operation: &InProgressOperation,
    ) -> Result<IntegrationResult, GitError> {
        self.record("continue", format!("continue {operation:?}"))?;
        self.integration()
    }

    fn abort_operation(&self, _: &Path, operation: &InProgressOperation) -> Result<(), GitError> {
        self.record("abort", format!("abort {operation:?}"))
    }

    fn create_tag(
        &self,
        _: &Path,
        name: &TagName,
        commit: &str,
        message: Option<&str>,
    ) -> Result<(), GitError> {
        self.record("tag", format!("tag {name} {commit} {message:?}"))
    }

    fn reset(&self, _: &Path, commit: &str, mode: ResetMode) -> Result<(), GitError> {
        self.record("reset", format!("reset {commit} {mode:?}"))
    }

    fn revert(
        &self,
        _: &Path,
        commit: &str,
        no_commit: bool,
    ) -> Result<IntegrationResult, GitError> {
        self.record("revert", format!("revert {commit} {no_commit}"))?;
        self.integration()
    }

    fn cherry_pick(&self, _: &Path, commit: &str) -> Result<IntegrationResult, GitError> {
        self.record("cherry-pick", format!("cherry-pick {commit}"))?;
        self.integration()
    }

    fn archive(
        &self,
        _: &Path,
        commit: &str,
        destination: &Path,
        format: ArchiveFormat,
    ) -> Result<(), GitError> {
        self.record(
            "archive",
            format!("archive {commit} {} {format:?}", destination.display()),
        )
    }

    fn create_patch(&self, _: &Path, commit: &str, destination: &Path) -> Result<(), GitError> {
        self.record("patch", format!("patch {commit} {}", destination.display()))
    }

    fn add_worktree(&self, _: &Path, commit: &str, destination: &Path) -> Result<(), GitError> {
        self.record(
            "worktree",
            format!("worktree {commit} {}", destination.display()),
        )
    }

    fn add_worktree_on_new_branch(
        &self,
        _: &Path,
        branch: &str,
        destination: &Path,
    ) -> Result<(), GitError> {
        self.record(
            "worktree-branch",
            format!("worktree-branch {branch} {}", destination.display()),
        )
    }

    fn remove_worktree(&self, _: &Path, path: &Path) -> Result<(), GitError> {
        self.record(
            "remove-worktree",
            format!("remove-worktree {}", path.display()),
        )
    }
}

impl ConflictResolution for FakeOperations {
    fn conflicted_files(&self, _: &Path) -> Result<Vec<ConflictedFile>, GitError> {
        self.check("conflicts")?;
        Ok(self.conflicted.clone())
    }

    fn read_conflict(&self, _: &Path, _: &str) -> Result<String, GitError> {
        self.check("read")?;
        Ok(self.conflict_text.lock().unwrap().clone())
    }

    fn resolve_with_text(&self, _: &Path, path: &str, _: &str) -> Result<(), GitError> {
        self.record("resolve", format!("resolve {path} text"))
    }

    fn resolve_with_side(&self, _: &Path, path: &str, side: ConflictSide) -> Result<(), GitError> {
        self.record("resolve", format!("resolve {path} {side:?}"))
    }
}

/// Fake disk-usage port reporting fixed sizes and recording calls.
#[derive(Default)]
pub(crate) struct FakeDiskUsage {
    pub git_bytes: u64,
    pub directory_bytes: u64,
    pub fail: bool,
    pub calls: Mutex<Vec<String>>,
}

impl FakeDiskUsage {
    /// Reports `git_bytes` for the git directory and `directory_bytes` for
    /// the working directory.
    pub(crate) fn with_sizes(git_bytes: u64, directory_bytes: u64) -> Self {
        Self {
            git_bytes,
            directory_bytes,
            ..Self::default()
        }
    }

    /// Measurements made, in order (`"git <root>"` or `"directory <root>"`).
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn measure(
        &self,
        kind: &str,
        root: &Path,
        cancel: &CancellationToken,
        bytes: u64,
    ) -> Result<u64, DiskUsageError> {
        if cancel.is_cancelled() {
            return Err(DiskUsageError::Cancelled);
        }
        if self.fail {
            return Err(DiskUsageError::Io("permission denied".into()));
        }
        self.calls
            .lock()
            .unwrap()
            .push(format!("{kind} {}", root.display()));
        Ok(bytes)
    }
}

impl RepositoryDiskUsage for FakeDiskUsage {
    fn git_dir_size(&self, root: &Path, cancel: &CancellationToken) -> Result<u64, DiskUsageError> {
        self.measure("git", root, cancel, self.git_bytes)
    }

    fn directory_size(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<u64, DiskUsageError> {
        self.measure("directory", root, cancel, self.directory_bytes)
    }
}

/// A call recorded by [`FakeWorkingCopy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkingCopyCall {
    Stage(Vec<String>),
    Unstage(Vec<String>),
    Discard(Vec<String>),
    Hunk(
        String,
        cherry_git_domain::HunkAction,
        cherry_git_domain::HunkId,
    ),
    /// Message and whether it amended.
    Commit(String, bool),
}

/// Fake working copy: fixed changes, recorded calls, and an optional
/// failure for the next call.
#[derive(Default)]
pub(crate) struct FakeWorkingCopy {
    changes: cherry_git_domain::WorkingTreeChanges,
    head_message: Mutex<Option<String>>,
    recent_messages: Mutex<Vec<String>>,
    calls: Mutex<Vec<WorkingCopyCall>>,
    fail: Mutex<Option<GitError>>,
}

impl FakeWorkingCopy {
    pub fn with_changes(entries: Vec<cherry_git_domain::WorkingTreeEntry>) -> Self {
        Self {
            changes: cherry_git_domain::WorkingTreeChanges::new(entries),
            ..Self::default()
        }
    }

    pub fn set_head_message(&self, message: Option<&str>) {
        *self.head_message.lock().expect("lock") = message.map(str::to_owned);
    }

    pub fn set_recent_messages(&self, messages: &[&str]) {
        *self.recent_messages.lock().expect("lock") = messages
            .iter()
            .map(|message| (*message).to_owned())
            .collect();
    }

    pub fn fail_next(&self, error: GitError) {
        *self.fail.lock().expect("lock") = Some(error);
    }

    pub fn calls(&self) -> Vec<WorkingCopyCall> {
        self.calls.lock().expect("lock").clone()
    }

    fn check(&self) -> Result<(), GitError> {
        self.fail.lock().expect("lock").take().map_or(Ok(()), Err)
    }

    fn record(&self, call: WorkingCopyCall) -> Result<(), GitError> {
        self.check()?;
        self.calls.lock().expect("lock").push(call);
        Ok(())
    }
}

impl crate::ports::working_copy::WorkingCopy for FakeWorkingCopy {
    fn changes(&self, _root: &Path) -> Result<cherry_git_domain::WorkingTreeChanges, GitError> {
        // Never fails: a queued failure is meant for the operation that
        // follows the commands' re-read of the changes.
        Ok(self.changes.clone())
    }

    fn diff(
        &self,
        _root: &Path,
        _side: cherry_git_domain::ChangeSide,
        _path: &str,
        _context: cherry_git_domain::DiffContext,
    ) -> Result<cherry_git_domain::WorkingDiff, GitError> {
        self.check()?;
        Ok(cherry_git_domain::WorkingDiff::default())
    }

    fn stage(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.record(WorkingCopyCall::Stage(paths.to_vec()))
    }

    fn unstage(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.record(WorkingCopyCall::Unstage(paths.to_vec()))
    }

    fn discard(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.record(WorkingCopyCall::Discard(paths.to_vec()))
    }

    fn apply_hunk(
        &self,
        _root: &Path,
        path: &str,
        action: cherry_git_domain::HunkAction,
        hunk: &cherry_git_domain::HunkId,
    ) -> Result<(), GitError> {
        self.record(WorkingCopyCall::Hunk(path.to_owned(), action, hunk.clone()))
    }

    fn commit(
        &self,
        _root: &Path,
        message: &cherry_git_domain::CommitMessage,
        options: crate::ports::working_copy::CommitOptions,
    ) -> Result<String, GitError> {
        self.record(WorkingCopyCall::Commit(
            message.as_str().to_owned(),
            options.amend,
        ))?;
        Ok("abc1234".to_owned())
    }

    fn head_message(&self, _root: &Path) -> Result<Option<String>, GitError> {
        self.check()?;
        Ok(self.head_message.lock().expect("lock").clone())
    }

    fn recent_messages(&self, _root: &Path, limit: usize) -> Result<Vec<String>, GitError> {
        self.check()?;
        let messages = self.recent_messages.lock().expect("lock");
        Ok(messages.iter().take(limit).cloned().collect())
    }
}
