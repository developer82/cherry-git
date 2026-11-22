//! Hand-written fakes for application ports, shared by unit tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_domain::{
    ChangeDetails, ChangeTarget, DiffLine, Head, RecentRepositories, RepositorySnapshot,
    WorkingTreeStatus,
};

use crate::ports::app_cache::{AppCache, AppCacheError, CacheCategory};
use crate::ports::branch_checkout::BranchCheckout;
use crate::ports::git_repository::{GitError, GitRepository};
use crate::ports::recent_repositories_store::{
    RecentRepositoriesStore, RecentRepositoriesStoreError,
};

/// A minimal snapshot of the repository at `root` on branch `main`.
pub(crate) fn snapshot(root: &Path) -> RepositorySnapshot {
    RepositorySnapshot {
        root: root.to_owned(),
        head: Head::Branch("main".into()),
        head_commit: None,
        upstream: None,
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
    }
}

/// Fake git: knows a fixed set of repositories (directory → root).
#[derive(Default)]
pub(crate) struct FakeGit {
    /// Directory → repository root.
    pub roots: HashMap<PathBuf, PathBuf>,
    /// Repository root → checked-out branch (`None` = detached).
    pub branches: HashMap<PathBuf, Option<String>>,
    /// History limits passed to `snapshot`.
    pub snapshot_limits: Mutex<Vec<usize>>,
    /// When set, every call fails as if git were missing.
    pub missing: bool,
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
            author: String::new(),
            author_email: String::new(),
            date: String::new(),
            parent_count: 1,
            files: vec![],
        })
    }

    fn file_diff(
        &self,
        _root: &Path,
        _target: &ChangeTarget,
        path: &str,
    ) -> Result<Vec<DiffLine>, GitError> {
        self.check()?;
        Ok(vec![DiffLine {
            kind: cherry_git_domain::DiffLineKind::Hunk,
            old_line: None,
            new_line: None,
            text: path.to_owned(),
        }])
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

    fn stash_all(&self, _: &Path, message: &str) -> Result<(), GitError> {
        self.record("stash", format!("stash {message}"))
    }
}
