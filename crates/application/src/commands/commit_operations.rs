//! Commands acting on one commit picked in the history: tag, reset the
//! checked-out branch to it, revert it, cherry-pick it, and export it as an
//! archive or a patch.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cherry_git_domain::{
    AiAgent, ArchiveFormat, ResetMode, TagName, choose_push_remote, repository_display_name,
};

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;
use crate::ports::remote_sync::RemoteSync;
use crate::ports::repository_operations::{IntegrationResult, RepositoryOperations};

/// Tags a commit.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct CreateTag {
    operations: Arc<dyn RepositoryOperations>,
}

impl CreateTag {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Tags `commit` as `name`. A `message` that is blank after trimming
    /// gives a lightweight tag; otherwise the tag is annotated with it.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        name: &TagName,
        commit: &str,
        message: &str,
    ) -> Result<(), ApplicationError> {
        let message = Some(message.trim()).filter(|text| !text.is_empty());
        self.operations.create_tag(root, name, commit, message)?;
        tracing::info!(annotated = message.is_some(), "created tag");
        Ok(())
    }
}

/// Result of pushing a tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushTagOutcome {
    /// Pushed to the named remote.
    Pushed(String),
    /// The remote already has a different tag of that name.
    Rejected,
}

/// Pushes a tag to the remote the checked-out branch pushes to.
///
/// Blocks on git and the network; run it off the UI thread.
#[derive(Clone)]
pub struct PushTag {
    remote: Arc<dyn RemoteSync>,
}

impl PushTag {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Pushes `tag` to the push remote of `branch` (the checked-out branch;
    /// `None` when detached, which uses the repository's defaults).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::NoPushRemote`] if no remote fits, or
    /// [`ApplicationError::Repository`] if git fails or is cancelled.
    pub fn execute(
        &self,
        root: &Path,
        branch: Option<&str>,
        tag: &TagName,
        cancel: &CancellationToken,
    ) -> Result<PushTagOutcome, ApplicationError> {
        let config = self.remote.push_config(root, branch.unwrap_or("HEAD"))?;
        let remote = choose_push_remote(
            config.branch_push_remote.as_deref(),
            config.push_default.as_deref(),
            config.branch_remote.as_deref(),
            &config.remotes,
        )
        .ok_or(ApplicationError::NoPushRemote)?
        .to_owned();
        match self.remote.push_tag(root, &remote, tag, cancel) {
            Ok(()) => {
                tracing::info!("pushed tag");
                Ok(PushTagOutcome::Pushed(remote))
            }
            Err(GitError::Rejected { .. }) => Ok(PushTagOutcome::Rejected),
            Err(error) => Err(error.into()),
        }
    }
}

/// Moves the checked-out branch to a commit.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct ResetBranch {
    operations: Arc<dyn RepositoryOperations>,
}

impl ResetBranch {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Resets the checked-out branch to `commit` with `mode`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
        mode: ResetMode,
    ) -> Result<(), ApplicationError> {
        self.operations.reset(root, commit, mode)?;
        tracing::info!(?mode, "reset branch");
        Ok(())
    }
}

/// Undoes a commit with a new one.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct RevertCommit {
    operations: Arc<dyn RepositoryOperations>,
}

impl RevertCommit {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Reverts `commit`; with `no_commit`, only stages the undo.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
        no_commit: bool,
    ) -> Result<IntegrationResult, ApplicationError> {
        let result = self.operations.revert(root, commit, no_commit)?;
        tracing::info!(no_commit, ?result, "reverted commit");
        Ok(result)
    }
}

/// Applies a commit on top of the checked-out branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct CherryPick {
    operations: Arc<dyn RepositoryOperations>,
}

impl CherryPick {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Cherry-picks `commit`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
    ) -> Result<IntegrationResult, ApplicationError> {
        let result = self.operations.cherry_pick(root, commit)?;
        tracing::info!(?result, "cherry-picked commit");
        Ok(result)
    }
}

/// Saves the files of a commit as an archive.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ArchiveCommit {
    operations: Arc<dyn RepositoryOperations>,
}

impl ArchiveCommit {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Writes `commit` to `destination`, as a tarball when its name ends in
    /// `.tar.gz` or `.tgz`, otherwise as a zip. Returns the format used.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
        destination: &Path,
    ) -> Result<ArchiveFormat, ApplicationError> {
        let name = destination
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let format = ArchiveFormat::from_file_name(&name);
        self.operations.archive(root, commit, destination, format)?;
        tracing::info!(?format, "archived commit");
        Ok(format)
    }
}

/// Saves a commit as a patch file.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct CreatePatch {
    operations: Arc<dyn RepositoryOperations>,
}

impl CreatePatch {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Writes `commit` as a patch to `destination`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
        destination: &Path,
    ) -> Result<(), ApplicationError> {
        self.operations.create_patch(root, commit, destination)?;
        tracing::info!("created patch");
        Ok(())
    }
}

/// Adds a linked worktree with a commit checked out.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct CreateWorktree {
    operations: Arc<dyn RepositoryOperations>,
}

impl CreateWorktree {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Adds a worktree at `destination` with `commit` checked out
    /// (detached HEAD).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        commit: &str,
        destination: &Path,
    ) -> Result<(), ApplicationError> {
        self.operations.add_worktree(root, commit, destination)?;
        tracing::info!("created worktree");
        Ok(())
    }
    /// Adds a worktree for `agent` beside the repository at `root`, in
    /// `<repository>.worktrees/<agent>-<n>` on a new branch
    /// `agent/<agent>-<n>` started at the checked-out commit, with the
    /// first `n` that is free. Returns the worktree's folder.
    ///
    /// Numbers whose folder exists are skipped; when git refuses one (e.g.
    /// its branch is left from a deleted worktree), the next few are tried.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses every try.
    pub fn execute_for_agent(
        &self,
        root: &Path,
        agent: AiAgent,
    ) -> Result<PathBuf, ApplicationError> {
        let parent = root.parent().unwrap_or(root);
        let folder = parent.join(format!("{}.worktrees", repository_display_name(root)));
        let mut refused = None;
        let mut tries = 0;
        for number in 1..=MAX_AGENT_WORKTREES {
            let name = format!("{}-{number}", agent.slug());
            let destination = folder.join(&name);
            if destination.exists() {
                continue;
            }
            let branch = format!("agent/{name}");
            match self
                .operations
                .add_worktree_on_new_branch(root, &branch, &destination)
            {
                Ok(()) => {
                    tracing::info!("created agent worktree");
                    return Ok(destination);
                }
                Err(error) => {
                    refused.get_or_insert(error);
                    tries += 1;
                    if tries >= AGENT_WORKTREE_TRIES {
                        break;
                    }
                }
            }
        }
        Err(refused
            .unwrap_or_else(|| GitError::CommandFailed {
                command: "worktree".to_owned(),
                message: "no free worktree folder".to_owned(),
            })
            .into())
    }
}

/// Most agent worktrees numbered for one agent and repository.
const MAX_AGENT_WORKTREES: u32 = 999;

/// Most numbers tried after git refuses one.
const AGENT_WORKTREE_TRIES: u32 = 5;

/// Deletes a linked worktree.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct RemoveWorktree {
    operations: Arc<dyn RepositoryOperations>,
}

impl RemoveWorktree {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Deletes the worktree at `path` of the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses (the worktree has
    /// uncommitted changes or is locked) or fails.
    pub fn execute(&self, root: &Path, path: &Path) -> Result<(), ApplicationError> {
        self.operations.remove_worktree(root, path)?;
        tracing::info!("removed worktree");
        Ok(())
    }
}

/// A folder name for a worktree of the commit `short_id` of the repository
/// called `repository`: `<repository>-<short_id>`.
#[must_use]
pub fn worktree_folder_name(repository: &str, short_id: &str) -> String {
    let repository = repository.trim();
    if repository.is_empty() {
        short_id.to_owned()
    } else {
        format!("{repository}-{short_id}")
    }
}

/// A file name for a patch of the commit `short_id` with `subject`, like
/// `git format-patch` would choose: `<short_id>-<slug>.patch`.
#[must_use]
pub fn patch_file_name(short_id: &str, subject: &str) -> String {
    let mut slug = String::new();
    for c in subject.chars() {
        if c.is_alphanumeric() || c == '.' || c == '_' {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.chars().count() >= 52 {
            break;
        }
    }
    let slug = slug.trim_matches(|c| c == '-' || c == '.');
    if slug.is_empty() {
        format!("{short_id}.patch")
    } else {
        format!("{short_id}-{slug}.patch")
    }
}

/// A file name for an archive of the commit `short_id` of the repository
/// called `repository`: `<repository>-<short_id>.<extension>`.
#[must_use]
pub fn archive_file_name(repository: &str, short_id: &str, format: ArchiveFormat) -> String {
    let repository = repository.trim();
    if repository.is_empty() {
        format!("{short_id}.{}", format.extension())
    } else {
        format!("{repository}-{short_id}.{}", format.extension())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::remote_sync::PushConfig;
    use crate::test_support::FakeOperations;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn tag() -> TagName {
        TagName::parse("v1.0").unwrap()
    }

    #[test]
    fn blank_messages_make_lightweight_tags() {
        let fake = Arc::new(FakeOperations::default());
        let command = CreateTag::new(fake.clone());
        command.execute(root(), &tag(), "abc", "  ").unwrap();
        command
            .execute(root(), &tag(), "abc", " Release\n")
            .unwrap();
        assert_eq!(
            fake.calls(),
            vec!["tag v1.0 abc None", "tag v1.0 abc Some(\"Release\")"]
        );
        let failing = Arc::new(FakeOperations::failing("tag", GitError::GitNotFound));
        assert!(
            CreateTag::new(failing)
                .execute(root(), &tag(), "abc", "")
                .is_err()
        );
    }

    fn push_with(remotes: &[&str]) -> FakeOperations {
        FakeOperations {
            push_config: PushConfig {
                remotes: remotes.iter().map(|name| (*name).to_owned()).collect(),
                ..PushConfig::default()
            },
            ..FakeOperations::default()
        }
    }

    #[test]
    fn tags_are_pushed_to_the_push_remote() {
        let fake = Arc::new(push_with(&["origin", "fork"]));
        let outcome = PushTag::new(fake.clone())
            .execute(root(), Some("main"), &tag(), &CancellationToken::new())
            .unwrap();
        assert_eq!(outcome, PushTagOutcome::Pushed("origin".into()));
        assert_eq!(fake.calls(), vec!["push-tag origin v1.0"]);
    }

    #[test]
    fn pushing_a_tag_needs_a_remote_and_reports_rejection() {
        let none = Arc::new(push_with(&[]));
        assert!(matches!(
            PushTag::new(none).execute(root(), None, &tag(), &CancellationToken::new()),
            Err(ApplicationError::NoPushRemote)
        ));
        let mut rejected = push_with(&["origin"]);
        rejected.fail = Some((
            "push-tag",
            std::sync::Mutex::new(Some(GitError::Rejected {
                message: String::new(),
            })),
        ));
        assert_eq!(
            PushTag::new(Arc::new(rejected))
                .execute(root(), None, &tag(), &CancellationToken::new())
                .unwrap(),
            PushTagOutcome::Rejected
        );
        let mut cancelled = push_with(&["origin"]);
        cancelled.fail = Some(("push-tag", std::sync::Mutex::new(Some(GitError::Cancelled))));
        assert!(
            PushTag::new(Arc::new(cancelled))
                .execute(root(), None, &tag(), &CancellationToken::new())
                .is_err()
        );
    }

    #[test]
    fn reset_revert_and_cherry_pick_pass_their_arguments() {
        let fake = Arc::new(FakeOperations::default());
        ResetBranch::new(fake.clone())
            .execute(root(), "abc", ResetMode::Hard)
            .unwrap();
        assert_eq!(
            RevertCommit::new(fake.clone())
                .execute(root(), "abc", true)
                .unwrap(),
            IntegrationResult::Completed
        );
        *fake.integration.lock().unwrap() = Some(Ok(IntegrationResult::Conflicts));
        assert_eq!(
            CherryPick::new(fake.clone())
                .execute(root(), "def")
                .unwrap(),
            IntegrationResult::Conflicts
        );
        assert_eq!(
            fake.calls(),
            vec!["reset abc Hard", "revert abc true", "cherry-pick def"]
        );
    }

    #[test]
    fn reset_revert_and_cherry_pick_report_failures() {
        for (operation, run) in [
            (
                "reset",
                Box::new(|fake: Arc<FakeOperations>| {
                    ResetBranch::new(fake)
                        .execute(root(), "abc", ResetMode::Mixed)
                        .is_err()
                }) as Box<dyn Fn(Arc<FakeOperations>) -> bool>,
            ),
            (
                "revert",
                Box::new(|fake: Arc<FakeOperations>| {
                    RevertCommit::new(fake)
                        .execute(root(), "abc", false)
                        .is_err()
                }),
            ),
            (
                "cherry-pick",
                Box::new(|fake: Arc<FakeOperations>| {
                    CherryPick::new(fake).execute(root(), "abc").is_err()
                }),
            ),
            (
                "archive",
                Box::new(|fake: Arc<FakeOperations>| {
                    ArchiveCommit::new(fake)
                        .execute(root(), "abc", Path::new("/out/a.zip"))
                        .is_err()
                }),
            ),
            (
                "patch",
                Box::new(|fake: Arc<FakeOperations>| {
                    CreatePatch::new(fake)
                        .execute(root(), "abc", Path::new("/out/a.patch"))
                        .is_err()
                }),
            ),
            (
                "worktree",
                Box::new(|fake: Arc<FakeOperations>| {
                    CreateWorktree::new(fake)
                        .execute(root(), "abc", Path::new("/out/wt"))
                        .is_err()
                }),
            ),
            (
                "remove-worktree",
                Box::new(|fake: Arc<FakeOperations>| {
                    RemoveWorktree::new(fake)
                        .execute(root(), Path::new("/out/wt"))
                        .is_err()
                }),
            ),
        ] {
            let fake = Arc::new(FakeOperations::failing(operation, GitError::GitNotFound));
            assert!(run(fake), "{operation} should fail");
        }
    }

    #[test]
    fn archives_take_their_format_from_the_file_name() {
        let fake = Arc::new(FakeOperations::default());
        let command = ArchiveCommit::new(fake.clone());
        assert_eq!(
            command
                .execute(root(), "abc", Path::new("/out/repo.tar.gz"))
                .unwrap(),
            ArchiveFormat::TarGz
        );
        assert_eq!(
            command
                .execute(root(), "abc", Path::new("/out/repo"))
                .unwrap(),
            ArchiveFormat::Zip
        );
        CreatePatch::new(fake.clone())
            .execute(root(), "abc", Path::new("/out/x.patch"))
            .unwrap();
        assert_eq!(
            fake.calls(),
            vec![
                "archive abc /out/repo.tar.gz TarGz",
                "archive abc /out/repo Zip",
                "patch abc /out/x.patch"
            ]
        );
    }

    #[test]
    fn patch_names_follow_format_patch() {
        assert_eq!(
            patch_file_name("1a2b3c4", "Fix: the login (again)!"),
            "1a2b3c4-Fix-the-login-again.patch"
        );
        assert_eq!(patch_file_name("1a2b3c4", "  ...  "), "1a2b3c4.patch");
        assert_eq!(patch_file_name("1a2b3c4", ""), "1a2b3c4.patch");
        let long = patch_file_name("1a2b3c4", &"word ".repeat(40));
        assert!(long.len() <= "1a2b3c4-".len() + 52 + ".patch".len());
        assert!(long.ends_with(".patch") && !long.contains("-.patch"));
    }

    #[test]
    fn worktrees_check_out_the_commit_at_the_destination() {
        let fake = Arc::new(FakeOperations::default());
        CreateWorktree::new(fake.clone())
            .execute(root(), "abc", Path::new("/out/repo-abc"))
            .unwrap();
        assert_eq!(fake.calls(), vec!["worktree abc /out/repo-abc"]);
        RemoveWorktree::new(fake.clone())
            .execute(root(), Path::new("/out/repo-abc"))
            .unwrap();
        assert_eq!(fake.calls()[1], "remove-worktree /out/repo-abc");
    }

    #[test]
    fn agent_worktrees_go_beside_the_repository_on_a_new_branch() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("orbit");
        let taken = parent.path().join("orbit.worktrees").join("claude-1");
        std::fs::create_dir_all(&taken).unwrap();
        let fake = Arc::new(FakeOperations::default());
        let created = CreateWorktree::new(fake.clone())
            .execute_for_agent(&root, AiAgent::Claude)
            .unwrap();
        let expected = parent.path().join("orbit.worktrees").join("claude-2");
        assert_eq!(created, expected);
        assert_eq!(
            fake.calls(),
            vec![format!(
                "worktree-branch agent/claude-2 {}",
                expected.display()
            )]
        );
    }

    #[test]
    fn agent_worktrees_try_a_few_numbers_when_git_refuses() {
        let parent = tempfile::tempdir().unwrap();
        let fake = Arc::new(FakeOperations::failing(
            "worktree-branch",
            GitError::GitNotFound,
        ));
        let result = CreateWorktree::new(fake.clone())
            .execute_for_agent(&parent.path().join("orbit"), AiAgent::Codex);
        assert!(result.is_err());
        assert_eq!(fake.calls().len(), AGENT_WORKTREE_TRIES as usize);
        assert!(fake.calls()[1].starts_with("worktree-branch agent/codex-2 "));
    }

    #[test]
    fn worktree_names_use_the_repository_and_commit() {
        assert_eq!(worktree_folder_name("cherry", "1a2b3c4"), "cherry-1a2b3c4");
        assert_eq!(worktree_folder_name(" ", "1a2b3c4"), "1a2b3c4");
    }

    #[test]
    fn archive_names_use_the_repository_and_commit() {
        assert_eq!(
            archive_file_name("cherry", "1a2b3c4", ArchiveFormat::Zip),
            "cherry-1a2b3c4.zip"
        );
        assert_eq!(
            archive_file_name(" ", "1a2b3c4", ArchiveFormat::TarGz),
            "1a2b3c4.tar.gz"
        );
    }
}
