//! [`RemoteLocator`] for [`GitCli`].

use std::path::Path;

use cherry_git_application::{GitError, RemoteLocator};

use super::GitCli;

impl RemoteLocator for GitCli {
    fn remotes(&self, root: &Path) -> Result<Vec<String>, GitError> {
        let output = self.text(root, &["remote"])?;
        Ok(output
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn remote_url(&self, root: &Path, remote: &str) -> Result<Option<String>, GitError> {
        match self.text(root, &["remote", "get-url", "--", remote]) {
            Ok(url) => {
                let url = url.trim();
                Ok((!url.is_empty()).then(|| url.to_owned()))
            }
            // No such remote.
            Err(GitError::CommandFailed { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn head_upstream(&self, root: &Path) -> Result<Option<String>, GitError> {
        match self.text(
            root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
        ) {
            Ok(upstream) => {
                let upstream = upstream.trim();
                Ok((!upstream.is_empty()).then(|| upstream.to_owned()))
            }
            // No upstream configured, or `HEAD` is detached.
            Err(GitError::CommandFailed { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
