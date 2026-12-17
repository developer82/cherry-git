//! [`RemoteSync`] and [`RepositoryCloner`] for [`GitCli`]: fetch, pull,
//! push, and clone.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use cherry_git_application::{
    CancellationToken, GitError, IntegrationResult, PullConfig, PushConfig, PushDestination,
    RemoteSync, RepositoryCloner,
};
use cherry_git_domain::{PullStrategy, RemoteUrl, TagName};

use super::GitCli;
use super::checkout::check_name;
use super::classify::{classify_failure, push_was_rejected};
use super::runner::RunOptions;

/// Pull arguments for `strategy`.
fn pull_args(strategy: PullStrategy, autostash: bool) -> Vec<&'static str> {
    let mut args = vec!["pull"];
    args.extend(match strategy {
        PullStrategy::FromConfig => None,
        PullStrategy::FastForwardOnly => Some("--ff-only"),
        PullStrategy::Merge => Some("--no-rebase"),
        PullStrategy::Rebase => Some("--rebase"),
    });
    if autostash {
        args.push("--autostash");
    }
    args
}

/// Push arguments for `destination`.
fn push_args(source: &str, destination: &PushDestination, force: bool) -> Vec<String> {
    let mut args = vec!["push".to_owned(), "--porcelain".to_owned()];
    if destination.set_upstream {
        args.push("--set-upstream".to_owned());
    }
    if force {
        args.push("--force-with-lease".to_owned());
        args.push("--force-if-includes".to_owned());
    }
    args.push(destination.remote.clone());
    // The branch by name, not `HEAD`: another branch may have been checked
    // out since the user chose to push (e.g. before a Retry).
    args.push(format!(
        "refs/heads/{source}:refs/heads/{}",
        destination.branch
    ));
    args
}

/// Arguments deleting `branch` on `remote`.
fn delete_remote_branch_args(remote: &str, branch: &str) -> Vec<String> {
    vec![
        "push".to_owned(),
        "--porcelain".to_owned(),
        remote.to_owned(),
        "--delete".to_owned(),
        format!("refs/heads/{branch}"),
    ]
}

/// Fetches every remote, pruning deleted branches and fetching tags.
const FETCH_ALL_ARGS: [&str; 4] = ["fetch", "--all", "--prune", "--tags"];

impl GitCli {
    /// Ahead/behind counts of `HEAD` against its upstream, if it has one.
    fn upstream_divergence(&self, root: &Path) -> Option<(u32, u32)> {
        let output = self
            .text(
                root,
                &[
                    "rev-list",
                    "--left-right",
                    "--count",
                    "HEAD...@{upstream}",
                    "--",
                ],
            )
            .ok()?;
        let mut counts = output.split_whitespace().map(str::parse::<u32>);
        Some((counts.next()?.ok()?, counts.next()?.ok()?))
    }
}

impl RemoteSync for GitCli {
    fn fetch_all(&self, root: &Path, cancel: &CancellationToken) -> Result<(), GitError> {
        let output = self.run_operation(root, &FETCH_ALL_ARGS, true, Some(cancel))?;
        if output.success() {
            Ok(())
        } else {
            Err(classify_failure("fetch", &output.stderr))
        }
    }

    fn fetch_all_unattended(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        let output = self.run_unattended(root, &FETCH_ALL_ARGS, cancel)?;
        if output.success() {
            Ok(())
        } else {
            Err(classify_failure("fetch", &output.stderr))
        }
    }

    fn pull_config(&self, root: &Path) -> Result<PullConfig, GitError> {
        Ok(PullConfig {
            rebase: self.config_value(root, "pull.rebase")?,
            fast_forward: self.config_value(root, "pull.ff")?,
        })
    }

    fn pull(
        &self,
        root: &Path,
        strategy: PullStrategy,
        autostash: bool,
        cancel: &CancellationToken,
    ) -> Result<IntegrationResult, GitError> {
        let before = self.head_id(root);
        let output =
            self.run_operation(root, &pull_args(strategy, autostash), true, Some(cancel))?;
        if output.success() {
            return self.success_result(root, before.as_deref());
        }
        if self.has_conflicts(root)? {
            return Ok(IntegrationResult::Conflicts);
        }
        let error = classify_failure("pull", &output.stderr);
        if matches!(error, GitError::CommandFailed { .. })
            && let Some((ahead, behind)) = self.upstream_divergence(root)
            && ahead > 0
            && behind > 0
        {
            return Err(GitError::Diverged);
        }
        Err(error)
    }

    fn push_config(&self, root: &Path, branch: &str) -> Result<PushConfig, GitError> {
        check_name("push", branch)?;
        Ok(PushConfig {
            remotes: self.remotes(root)?,
            branch_push_remote: self.config_value(root, &format!("branch.{branch}.pushRemote"))?,
            push_default: self.config_value(root, "remote.pushDefault")?,
            branch_remote: self.config_value(root, &format!("branch.{branch}.remote"))?,
            branch_merge: self.config_value(root, &format!("branch.{branch}.merge"))?,
        })
    }

    fn push(
        &self,
        root: &Path,
        branch: &str,
        destination: &PushDestination,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        check_name("push", branch)?;
        check_name("push", &destination.remote)?;
        check_name("push", &destination.branch)?;
        let args = push_args(branch, destination, force);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = self.run_operation(root, &args, true, Some(cancel))?;
        if output.success() {
            return Ok(());
        }
        if push_was_rejected(&output.text()) {
            return Err(GitError::Rejected {
                message: output.stderr,
            });
        }
        Err(classify_failure("push", &output.stderr))
    }

    fn push_tag(
        &self,
        root: &Path,
        remote: &str,
        tag: &TagName,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        check_name("push", remote)?;
        let refspec = format!("refs/tags/{tag}");
        let args = ["push", "--porcelain", remote, refspec.as_str()];
        let output = self.run_operation(root, &args, true, Some(cancel))?;
        if output.success() {
            return Ok(());
        }
        if push_was_rejected(&output.text()) {
            return Err(GitError::Rejected {
                message: output.stderr,
            });
        }
        Err(classify_failure("push", &output.stderr))
    }

    fn delete_remote_branch(
        &self,
        root: &Path,
        remote: &str,
        branch: &str,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        check_name("push", remote)?;
        check_name("push", branch)?;
        let args = delete_remote_branch_args(remote, branch);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = self.run_operation(root, &args, true, Some(cancel))?;
        if output.success() {
            return Ok(());
        }
        if push_was_rejected(&output.text()) {
            return Err(GitError::Rejected {
                message: output.stderr,
            });
        }
        Err(classify_failure("push", &output.stderr))
    }
}

/// Clone arguments for `url` into folder `folder` (of the folder git runs
/// in). `--` keeps git from reading either as an option.
fn clone_args(url: &RemoteUrl, folder: &OsStr) -> Vec<OsString> {
    vec![
        "clone".into(),
        "--".into(),
        url.as_str().into(),
        folder.to_owned(),
    ]
}

impl RepositoryCloner for GitCli {
    fn clone_repository(
        &self,
        url: &RemoteUrl,
        destination: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        let parent = match destination.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let folder = destination.file_name().unwrap_or(destination.as_os_str());
        // Only a folder this clone creates is removed when it fails.
        let existed = destination.symlink_metadata().is_ok();
        let env = self.operation_env(true);
        let result = self.runner.run_raw_with(
            parent,
            clone_args(url, folder),
            RunOptions {
                env: &env,
                cancel: Some(cancel),
                input: None,
            },
        );
        let result = match result {
            Ok(output) if output.success() => return Ok(()),
            Ok(output) => Err(classify_failure("clone", &output.stderr)),
            Err(error) => Err(error),
        };
        // Git removes its partial clone when it fails, but not when it is
        // stopped (cancelled).
        if !existed
            && destination.symlink_metadata().is_ok()
            && let Err(error) = std::fs::remove_dir_all(destination)
        {
            tracing::warn!(%error, "could not remove an unfinished clone");
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_arguments_end_options_before_the_url() {
        let url = RemoteUrl::parse("https://example.com/r.git").unwrap();
        assert_eq!(
            clone_args(&url, OsStr::new("dest")),
            ["clone", "--", "https://example.com/r.git", "dest"].map(OsString::from)
        );
    }

    #[test]
    fn pull_arguments_follow_the_strategy() {
        assert_eq!(pull_args(PullStrategy::FromConfig, false), ["pull"]);
        assert_eq!(
            pull_args(PullStrategy::FastForwardOnly, true),
            ["pull", "--ff-only", "--autostash"]
        );
        assert_eq!(
            pull_args(PullStrategy::Merge, false),
            ["pull", "--no-rebase"]
        );
        assert_eq!(pull_args(PullStrategy::Rebase, false), ["pull", "--rebase"]);
    }

    #[test]
    fn delete_remote_branch_arguments_name_the_full_ref() {
        assert_eq!(
            delete_remote_branch_args("origin", "feature/x"),
            [
                "push",
                "--porcelain",
                "origin",
                "--delete",
                "refs/heads/feature/x"
            ]
        );
    }

    #[test]
    fn push_arguments_set_upstream_and_force_with_lease() {
        let destination = PushDestination {
            remote: "origin".into(),
            branch: "feature".into(),
            set_upstream: true,
        };
        assert_eq!(
            push_args("topic", &destination, true),
            [
                "push",
                "--porcelain",
                "--set-upstream",
                "--force-with-lease",
                "--force-if-includes",
                "origin",
                "refs/heads/topic:refs/heads/feature"
            ]
        );
        let plain = PushDestination {
            set_upstream: false,
            ..destination
        };
        assert_eq!(
            push_args("topic", &plain, false),
            [
                "push",
                "--porcelain",
                "origin",
                "refs/heads/topic:refs/heads/feature"
            ]
        );
    }

    #[test]
    fn option_like_push_names_are_rejected_without_running_git() {
        let git = GitCli::with_program("cherry-git-no-such-git-binary");
        let destination = PushDestination {
            remote: "-o".into(),
            branch: "x".into(),
            set_upstream: false,
        };
        let result = git.push(
            Path::new("."),
            "x",
            &destination,
            false,
            &CancellationToken::new(),
        );
        assert!(matches!(result, Err(GitError::CommandFailed { .. })));
        assert!(matches!(
            git.push_config(Path::new("."), "--all"),
            Err(GitError::CommandFailed { .. })
        ));
    }
}
