//! [`BranchCheckout`] for [`GitCli`]: switching branches, checking out
//! commits, and stashing.

use std::path::Path;

use cherry_git_application::{BranchCheckout, GitError};

use super::GitCli;

impl GitCli {
    /// Runs `git <args>` for its effect, discarding the output.
    fn run_quiet(&self, root: &Path, args: &[&str]) -> Result<(), GitError> {
        self.runner.run(root, args).map(|_| ())
    }
}

/// Paths in NUL-separated (`-z`) output.
fn nul_paths(output: &str) -> Vec<String> {
    output
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Rejects names git would read as an option.
pub(crate) fn check_name(command: &str, name: &str) -> Result<(), GitError> {
    if name.is_empty() || name.starts_with('-') {
        return Err(GitError::CommandFailed {
            command: command.to_owned(),
            message: format!("invalid branch name {name:?}"),
        });
    }
    Ok(())
}

impl BranchCheckout for GitCli {
    fn changed_paths(&self, root: &Path) -> Result<Vec<String>, GitError> {
        let mut args = vec!["diff", "--name-only", "--no-renames", "-z"];
        args.extend(self.working_tree_base(root)?);
        args.push("--");
        let mut paths = nul_paths(&self.text(root, &args)?);
        paths.extend(self.untracked_files(root, None)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    fn paths_differing_from_head(
        &self,
        root: &Path,
        target_ref: &str,
    ) -> Result<Vec<String>, GitError> {
        check_name("diff", target_ref)?;
        let has_head = self.working_tree_base(root)? == ["HEAD"];
        let output = if has_head {
            self.text(
                root,
                &[
                    "diff",
                    "--name-only",
                    "--no-renames",
                    "-z",
                    "HEAD",
                    target_ref,
                    "--",
                ],
            )?
        } else {
            self.text(
                root,
                &["ls-tree", "-r", "--name-only", "-z", target_ref, "--"],
            )?
        };
        Ok(nul_paths(&output))
    }

    fn switch_to(&self, root: &Path, name: &str) -> Result<(), GitError> {
        check_name("switch", name)?;
        self.run_quiet(root, &["switch", "--no-guess", "--", name])
    }

    fn create_tracking(&self, root: &Path, remote: &str, local: &str) -> Result<(), GitError> {
        check_name("switch", remote)?;
        check_name("switch", local)?;
        self.run_quiet(root, &["switch", "--track", "-c", local, "--", remote])
    }

    fn detach_at(&self, root: &Path, commit: &str) -> Result<(), GitError> {
        check_name("switch", commit)?;
        self.run_quiet(root, &["switch", "--detach", commit])
    }

    fn stash_all(&self, root: &Path, message: &str) -> Result<(), GitError> {
        // The explicit `.` pathspec is needed: with `--literal-pathspecs`
        // (always set by the runner) and no pathspec, git leaves untracked
        // files in place.
        self.run_quiet(
            root,
            &[
                "stash",
                "push",
                "--include-untracked",
                "--message",
                message,
                "--",
                ".",
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_paths_skip_the_empty_trailer() {
        assert_eq!(nul_paths("a\0b c\0"), vec!["a", "b c"]);
        assert!(nul_paths("").is_empty());
    }

    #[test]
    fn option_like_names_are_rejected_without_running_git() {
        let git = GitCli::with_program("cherry-git-no-such-git-binary");
        let root = Path::new(".");
        for result in [
            git.switch_to(root, "--force"),
            git.switch_to(root, ""),
            git.create_tracking(root, "-x", "x"),
            git.create_tracking(root, "origin/x", "-x"),
            git.detach_at(root, "--orphan"),
            git.detach_at(root, ""),
        ] {
            assert!(matches!(result, Err(GitError::CommandFailed { .. })));
        }
        assert!(matches!(
            git.paths_differing_from_head(root, "-p"),
            Err(GitError::CommandFailed { .. })
        ));
    }
}
