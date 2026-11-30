//! [`RemoteSync`] for [`GitCli`]: fetch, pull, and push.

use std::path::Path;

use cherry_git_application::{
    CancellationToken, GitError, IntegrationResult, PullConfig, PushConfig, PushDestination,
    RemoteSync,
};
use cherry_git_domain::{PullStrategy, TagName};

use super::GitCli;
use super::checkout::check_name;
use super::classify::{classify_failure, push_was_rejected};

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
fn push_args(destination: &PushDestination, force: bool) -> Vec<String> {
    let mut args = vec!["push".to_owned(), "--porcelain".to_owned()];
    if destination.set_upstream {
        args.push("--set-upstream".to_owned());
    }
    if force {
        args.push("--force-with-lease".to_owned());
        args.push("--force-if-includes".to_owned());
    }
    args.push(destination.remote.clone());
    args.push(format!("HEAD:refs/heads/{}", destination.branch));
    args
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
        let output = self.run_operation(
            root,
            &FETCH_ALL_ARGS,
            true,
            Some(cancel),
        )?;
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
        destination: &PushDestination,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<(), GitError> {
        check_name("push", &destination.remote)?;
        check_name("push", &destination.branch)?;
        let args = push_args(destination, force);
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn push_arguments_set_upstream_and_force_with_lease() {
        let destination = PushDestination {
            remote: "origin".into(),
            branch: "feature".into(),
            set_upstream: true,
        };
        assert_eq!(
            push_args(&destination, true),
            [
                "push",
                "--porcelain",
                "--set-upstream",
                "--force-with-lease",
                "--force-if-includes",
                "origin",
                "HEAD:refs/heads/feature"
            ]
        );
        let plain = PushDestination {
            set_upstream: false,
            ..destination
        };
        assert_eq!(
            push_args(&plain, false),
            ["push", "--porcelain", "origin", "HEAD:refs/heads/feature"]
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
