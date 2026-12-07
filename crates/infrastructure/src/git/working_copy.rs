//! [`WorkingCopy`] for [`GitCli`]: staging, unstaging, discarding, hunk
//! application, and committing with the git command-line client.

use std::path::Path;

use cherry_git_application::{CommitOptions, GitError, WorkingCopy};
use cherry_git_domain::{
    ChangeSide, CommitMessage, DiffContext, HunkAction, HunkId, WorkingDiff, WorkingTreeChanges,
};

use super::runner::{GitOutput, RunOptions};
use super::{GitCli, parse};

impl GitCli {
    /// Raw diff of one side of the tracked file `path` (with `old_path`
    /// for a staged rename), with full context for
    /// [`DiffContext::FullFile`].
    fn side_diff(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
        old_path: Option<&str>,
        context: DiffContext,
    ) -> Result<String, GitError> {
        let mut args = vec!["diff", "--no-ext-diff", "--no-color"];
        if context == DiffContext::FullFile {
            args.push(parse::FULL_FILE_CONTEXT);
        }
        if side == ChangeSide::Staged {
            // Before the first commit this compares with the empty tree.
            args.extend(["--cached", "-M"]);
        }
        args.extend(["--", path]);
        args.extend(old_path);
        self.text(root, &args)
    }

    /// Previous path of `path` if it is a rename staged in the index.
    fn staged_old_path(&self, root: &Path, path: &str) -> Result<Option<String>, GitError> {
        Ok(self
            .changes(root)?
            .entry(path)
            .and_then(|entry| entry.old_path.clone()))
    }

    /// Runs a command that changes the index or working tree, failing with
    /// git's error output (and any hook output) if it fails.
    fn change(&self, root: &Path, args: &[&str], input: Option<&[u8]>) -> Result<(), GitError> {
        let env = self.operation_env(false);
        let output = self.runner.run_raw_with(
            root,
            args,
            RunOptions {
                env: &env,
                cancel: None,
                input,
            },
        )?;
        if output.success() {
            Ok(())
        } else {
            Err(failure(args, &output))
        }
    }

    /// Runs `args` followed by `--` and `paths`.
    fn change_paths(&self, root: &Path, args: &[&str], paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut full: Vec<&str> = args.to_vec();
        full.push("--");
        full.extend(paths.iter().map(String::as_str));
        self.change(root, &full, None)
    }
}

/// A failed command's error, with what git (or a hook) printed: hooks often
/// write to standard output.
fn failure(args: &[&str], output: &GitOutput) -> GitError {
    let stdout = output.text();
    let message = [output.stderr.as_str(), stdout.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    GitError::CommandFailed {
        command: args.first().copied().unwrap_or_default().to_owned(),
        message,
    }
}

impl WorkingCopy for GitCli {
    fn changes(&self, root: &Path) -> Result<WorkingTreeChanges, GitError> {
        Ok(self.status(root)?.changes)
    }

    fn diff(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
        context: DiffContext,
    ) -> Result<WorkingDiff, GitError> {
        if side == ChangeSide::Unstaged && !self.untracked_files(root, Some(path))?.is_empty() {
            // git has no diff for untracked files; they are staged whole.
            let content = std::fs::read(root.join(path)).map_err(GitError::Io)?;
            return Ok(WorkingDiff {
                lines: parse::added_file_diff(&content),
                hunks: Vec::new(),
            });
        }
        let old_path = match side {
            ChangeSide::Staged => self.staged_old_path(root, path)?,
            ChangeSide::Unstaged => None,
        };
        let output = self.side_diff(root, side, path, old_path.as_deref(), DiffContext::Changes)?;
        if context == DiffContext::FullFile {
            let full = self.side_diff(root, side, path, old_path.as_deref(), context)?;
            return Ok(parse::full_file_diff(&output, &full));
        }
        Ok(WorkingDiff {
            lines: parse::parse_unified_diff(&output),
            hunks: parse::complete_hunks(&parse::split_hunks(&output)),
        })
    }

    fn stage(&self, root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.change_paths(root, &["add", "-A"], paths)
    }

    fn unstage(&self, root: &Path, paths: &[String]) -> Result<(), GitError> {
        // Unstaging a rename also unstages the deletion of its old path.
        let changes = self.changes(root)?;
        let mut all: Vec<String> = paths.to_vec();
        all.extend(
            paths
                .iter()
                .filter_map(|path| changes.entry(path)?.old_path.clone()),
        );
        if self.head_id(root).is_some() {
            self.change_paths(root, &["restore", "--staged"], &all)
        } else {
            // Before the first commit there is nothing to restore from.
            self.change_paths(root, &["rm", "--cached", "-q", "-r"], &all)
        }
    }

    fn discard(&self, root: &Path, paths: &[String]) -> Result<(), GitError> {
        let changes = self.changes(root)?;
        let (untracked, tracked): (Vec<String>, Vec<String>) =
            paths.iter().cloned().partition(|path| {
                changes
                    .entry(path)
                    .is_some_and(cherry_git_domain::WorkingTreeEntry::is_untracked)
            });
        self.change_paths(root, &["restore", "--worktree"], &tracked)?;
        // Only the named files: no `-d` (directories) or `-x` (ignored).
        self.change_paths(root, &["clean", "-f", "-q"], &untracked)
    }

    fn apply_hunk(
        &self,
        root: &Path,
        path: &str,
        action: HunkAction,
        hunk: &HunkId,
    ) -> Result<(), GitError> {
        let side = action.side();
        let old_path = match side {
            ChangeSide::Staged => self.staged_old_path(root, path)?,
            ChangeSide::Unstaged => None,
        };
        let diff = parse::split_hunks(&self.side_diff(
            root,
            side,
            path,
            old_path.as_deref(),
            DiffContext::Changes,
        )?);
        let current = diff
            .hunks
            .iter()
            .find(|candidate| *candidate == hunk)
            .ok_or(GitError::HunkChanged)?;
        let patch = diff.patch(current);
        let args: &[&str] = match action {
            HunkAction::Stage => &["apply", "--cached", "--whitespace=nowarn", "-"],
            HunkAction::Unstage => &["apply", "--cached", "-R", "--whitespace=nowarn", "-"],
            HunkAction::Discard => &["apply", "-R", "--whitespace=nowarn", "-"],
        };
        self.change(root, args, Some(patch.as_bytes()))
    }

    fn commit(
        &self,
        root: &Path,
        message: &CommitMessage,
        options: CommitOptions,
    ) -> Result<String, GitError> {
        let mut args = vec!["commit", "-q", "-F", "-"];
        if options.amend {
            args.push("--amend");
        }
        self.change(root, &args, Some(message.as_str().as_bytes()))?;
        Ok(self
            .text(root, &["rev-parse", "--short", "HEAD"])?
            .trim()
            .to_owned())
    }

    fn head_message(&self, root: &Path) -> Result<Option<String>, GitError> {
        match self.head_id(root) {
            Some(id) => {
                cherry_git_application::GitRepository::commit_message(self, root, &id).map(Some)
            }
            None => Ok(None),
        }
    }

    fn recent_messages(&self, root: &Path, limit: usize) -> Result<Vec<String>, GitError> {
        if limit == 0 || self.head_id(root).is_none() {
            return Ok(Vec::new());
        }
        let count = format!("-n{limit}");
        let output = self.text(
            root,
            &[
                "log",
                "--no-merges",
                "-z",
                "--format=%B",
                &count,
                "HEAD",
                "--",
            ],
        )?;
        Ok(parse::parse_messages(&output))
    }
}
