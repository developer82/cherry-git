//! [`RepositoryOperations`] for [`GitCli`]: branches, remotes, merge, rebase, stash,
//! and unfinished operations.

use std::path::Path;

use cherry_git_application::{GitError, IntegrationResult, RepositoryOperations};
use cherry_git_domain::{BranchName, InProgressOperation, MergeMode, RemoteName, RemoteUrl};

use super::checkout::check_name;
use super::classify::classify_failure;
use super::runner::GitOutput;
use super::{GitCli, parse};
use crate::platform;

/// Merge arguments.
fn merge_args(branch: &str, mode: MergeMode, autostash: bool) -> Vec<&str> {
    let mut args = vec!["merge", "--no-edit"];
    args.extend(match mode {
        MergeMode::FastForwardIfPossible => None,
        MergeMode::NoFastForward => Some("--no-ff"),
        MergeMode::FastForwardOnly => Some("--ff-only"),
        MergeMode::Squash => Some("--squash"),
    });
    if autostash {
        args.push("--autostash");
    }
    args.push(branch);
    args
}

/// Reads a rebase's progress files: `step` / `total` names (both 0 when
/// unreadable).
fn rebase_progress(directory: &Path, step: &str, total: &str) -> InProgressOperation {
    let read = |name: &str| {
        std::fs::read_to_string(directory.join(name))
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    };
    InProgressOperation::Rebase {
        step: read(step),
        total: read(total),
    }
}

impl GitCli {
    /// The result of an operation that may stop with conflicts: conflicts
    /// if unmerged files remain, otherwise the classified failure.
    fn integration_failure(
        &self,
        root: &Path,
        command: &str,
        output: &GitOutput,
    ) -> Result<IntegrationResult, GitError> {
        if self.has_conflicts(root)? {
            Ok(IntegrationResult::Conflicts)
        } else {
            Err(classify_failure(command, &output.stderr))
        }
    }

    /// Runs a local operation for its effect.
    /// The current `stash@{n}` reference of the stash whose commit id is
    /// `id` (indexes shift as stashes are added and dropped).
    fn stash_ref(&self, root: &Path, id: &str) -> Result<String, GitError> {
        let output = self.text(root, &["stash", "list", "-z", parse::STASH_FORMAT])?;
        parse::stash_ref(&output, id).ok_or_else(|| GitError::CommandFailed {
            command: "stash".to_owned(),
            message: "the stash no longer exists".to_owned(),
        })
    }

    fn run_local(&self, root: &Path, args: &[&str]) -> Result<GitOutput, GitError> {
        let output = self.run_operation(root, args, false, None)?;
        if output.success() {
            Ok(output)
        } else {
            Err(classify_failure(
                args.first().copied().unwrap_or_default(),
                &output.stderr,
            ))
        }
    }

    /// Whether the index has staged changes against `HEAD`.
    fn has_staged_changes(&self, root: &Path) -> Result<bool, GitError> {
        let output = self
            .runner
            .run_raw(root, ["diff", "--cached", "--quiet", "--"])?;
        Ok(output.code == Some(1))
    }

    /// Paths of `names` in the git directory, in order (`rev-parse
    /// --git-path`), relative to `root` or absolute.
    fn git_paths(&self, root: &Path, names: &[&str]) -> Result<Vec<std::path::PathBuf>, GitError> {
        let mut args = vec!["rev-parse"];
        for name in names {
            args.push("--git-path");
            args.push(name);
        }
        let output = self.runner.run(root, &args)?;
        Ok(output
            .stdout
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .filter_map(|line| platform::path_from_output(line.to_vec()))
            .map(|path| root.join(path))
            .collect())
    }
}

impl RepositoryOperations for GitCli {
    fn create_branch(
        &self,
        root: &Path,
        name: &BranchName,
        base: &str,
        switch: bool,
    ) -> Result<(), GitError> {
        check_name("branch", base)?;
        let args = if switch {
            ["switch", "-c", name.as_str(), base]
        } else {
            ["branch", "--no-track", name.as_str(), base]
        };
        self.run_local(root, &args).map(|_| ())
    }

    fn add_remote(&self, root: &Path, name: &RemoteName, url: &RemoteUrl) -> Result<(), GitError> {
        // `--` keeps both values from being read as options.
        self.run_local(root, &["remote", "add", "--", name.as_str(), url.as_str()])
            .map(|_| ())
    }

    fn merge(
        &self,
        root: &Path,
        branch: &str,
        mode: MergeMode,
        autostash: bool,
    ) -> Result<IntegrationResult, GitError> {
        check_name("merge", branch)?;
        let before = self.head_id(root);
        let output = self.run_operation(root, &merge_args(branch, mode, autostash), false, None)?;
        if !output.success() {
            return self.integration_failure(root, "merge", &output);
        }
        if mode == MergeMode::Squash {
            return Ok(if self.has_staged_changes(root)? {
                IntegrationResult::Completed
            } else {
                IntegrationResult::UpToDate
            });
        }
        self.success_result(root, before.as_deref())
    }

    fn rebase(
        &self,
        root: &Path,
        onto: &str,
        autostash: bool,
    ) -> Result<IntegrationResult, GitError> {
        check_name("rebase", onto)?;
        let before = self.head_id(root);
        let mut args = vec!["rebase"];
        if autostash {
            args.push("--autostash");
        }
        args.push(onto);
        let output = self.run_operation(root, &args, false, None)?;
        if !output.success() {
            return self.integration_failure(root, "rebase", &output);
        }
        self.success_result(root, before.as_deref())
    }

    fn stash_push(
        &self,
        root: &Path,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<(), GitError> {
        let mut args = vec!["stash", "push"];
        if include_untracked {
            args.push("--include-untracked");
        }
        if let Some(message) = message {
            args.extend(["--message", message]);
        }
        // The explicit `.` is needed for untracked files with
        // `--literal-pathspecs` (see `stash_all`).
        args.extend(["--", "."]);
        self.run_local(root, &args).map(|_| ())
    }

    fn stash_pop(&self, root: &Path) -> Result<IntegrationResult, GitError> {
        let output = self.run_operation(root, &["stash", "pop"], false, None)?;
        if output.success() {
            Ok(IntegrationResult::Completed)
        } else {
            self.integration_failure(root, "stash", &output)
        }
    }

    fn stash_apply(&self, root: &Path, id: &str, pop: bool) -> Result<IntegrationResult, GitError> {
        let reference = self.stash_ref(root, id)?;
        let action = if pop { "pop" } else { "apply" };
        let output = self.run_operation(root, &["stash", action, &reference], false, None)?;
        if output.success() {
            Ok(IntegrationResult::Completed)
        } else {
            self.integration_failure(root, "stash", &output)
        }
    }

    fn stash_drop(&self, root: &Path, id: &str) -> Result<(), GitError> {
        let reference = self.stash_ref(root, id)?;
        self.run_local(root, &["stash", "drop", &reference])
            .map(|_| ())
    }

    fn unstage_all(&self, root: &Path) -> Result<(), GitError> {
        self.run_local(root, &["reset", "-q"]).map(|_| ())
    }

    fn in_progress(&self, root: &Path) -> Result<Option<InProgressOperation>, GitError> {
        let paths = self.git_paths(
            root,
            &[
                "MERGE_HEAD",
                "rebase-merge",
                "rebase-apply",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
            ],
        )?;
        let exists = |index: usize| paths.get(index).is_some_and(|path| path.exists());
        let operation = if exists(1) {
            Some(rebase_progress(&paths[1], "msgnum", "end"))
        } else if exists(2) {
            Some(rebase_progress(&paths[2], "next", "last"))
        } else if exists(0) {
            Some(InProgressOperation::Merge)
        } else if exists(3) {
            Some(InProgressOperation::CherryPick)
        } else if exists(4) {
            Some(InProgressOperation::Revert)
        } else if self.has_conflicts(root)? {
            Some(InProgressOperation::StashApply)
        } else {
            None
        };
        Ok(operation)
    }

    fn continue_operation(
        &self,
        root: &Path,
        operation: &InProgressOperation,
    ) -> Result<IntegrationResult, GitError> {
        let (command, args): (&str, &[&str]) = match operation {
            InProgressOperation::Merge => ("commit", &["commit", "--no-edit"]),
            InProgressOperation::Rebase { .. } => ("rebase", &["rebase", "--continue"]),
            InProgressOperation::CherryPick => ("cherry-pick", &["cherry-pick", "--continue"]),
            InProgressOperation::Revert => ("revert", &["revert", "--continue"]),
            InProgressOperation::StashApply => return Ok(IntegrationResult::Completed),
        };
        let output = self.run_operation(root, args, false, None)?;
        if output.success() {
            return Ok(IntegrationResult::Completed);
        }
        // A rebase commit whose changes the resolution dropped entirely has
        // nothing to commit: skip it, as `git status` advises.
        if matches!(operation, InProgressOperation::Rebase { .. })
            && !self.has_conflicts(root)?
            && !self.has_staged_changes(root)?
        {
            let skipped = self.run_operation(root, &["rebase", "--skip"], false, None)?;
            if skipped.success() {
                return Ok(IntegrationResult::Completed);
            }
            return self.integration_failure(root, "rebase", &skipped);
        }
        self.integration_failure(root, command, &output)
    }

    fn abort_operation(
        &self,
        root: &Path,
        operation: &InProgressOperation,
    ) -> Result<(), GitError> {
        let args: &[&str] = match operation {
            InProgressOperation::Merge => &["merge", "--abort"],
            InProgressOperation::Rebase { .. } => &["rebase", "--abort"],
            InProgressOperation::CherryPick => &["cherry-pick", "--abort"],
            InProgressOperation::Revert => &["revert", "--abort"],
            InProgressOperation::StashApply => &["reset", "--merge"],
        };
        self.run_local(root, args).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_arguments_follow_the_mode() {
        assert_eq!(
            merge_args("dev", MergeMode::FastForwardIfPossible, false),
            ["merge", "--no-edit", "dev"]
        );
        assert_eq!(
            merge_args("dev", MergeMode::NoFastForward, true),
            ["merge", "--no-edit", "--no-ff", "--autostash", "dev"]
        );
        assert_eq!(
            merge_args("dev", MergeMode::FastForwardOnly, false),
            ["merge", "--no-edit", "--ff-only", "dev"]
        );
        assert_eq!(
            merge_args("dev", MergeMode::Squash, false),
            ["merge", "--no-edit", "--squash", "dev"]
        );
    }

    #[test]
    fn rebase_progress_reads_step_files() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("msgnum"), "2\n").unwrap();
        std::fs::write(directory.path().join("end"), "5\n").unwrap();
        assert_eq!(
            rebase_progress(directory.path(), "msgnum", "end"),
            InProgressOperation::Rebase { step: 2, total: 5 }
        );
        assert_eq!(
            rebase_progress(directory.path(), "next", "last"),
            InProgressOperation::Rebase { step: 0, total: 0 }
        );
    }

    #[test]
    fn option_like_names_are_rejected_without_running_git() {
        let git = GitCli::with_program("cherry-git-no-such-git-binary");
        let root = Path::new(".");
        let name = BranchName::parse("x").unwrap();
        assert!(matches!(
            git.create_branch(root, &name, "-f", true),
            Err(GitError::CommandFailed { .. })
        ));
        assert!(matches!(
            git.merge(root, "--abort", MergeMode::default(), false),
            Err(GitError::CommandFailed { .. })
        ));
        assert!(matches!(
            git.rebase(root, "-i", false),
            Err(GitError::CommandFailed { .. })
        ));
    }
}
