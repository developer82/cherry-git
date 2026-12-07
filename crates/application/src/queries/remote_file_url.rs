//! The web address of a working-tree file on a remote branch ("Copy Remote
//! File URL" in the file tree).

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{WebRef, file_web_url, file_web_url_at, split_remote_branch};
use thiserror::Error;

use crate::ports::git_repository::GitError;
use crate::ports::remote_locator::RemoteLocator;

/// Why no web address could be made.
#[derive(Debug, Error)]
pub enum RemoteFileUrlError {
    /// The checked-out branch has no upstream to link to (a branch must
    /// be picked instead).
    #[error("the checked-out branch has no upstream")]
    NoUpstream,
    /// The branch's remote is not configured, has no URL, or its host is
    /// not one web links can be made for.
    #[error("no web address is known for {0}")]
    Unsupported(String),
    /// git failed.
    #[error(transparent)]
    Git(#[from] GitError),
}

/// Where a web link to a file points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteFileTarget {
    /// The remote branch the checked-out branch tracks.
    Upstream,
    /// A remote-tracking branch, e.g. `origin/main`.
    Branch(String),
    /// A tag, on the main remote (`origin`, else the first remote).
    Tag(String),
    /// A commit (full id), on the main remote: a permanent link.
    Commit(String),
}

/// Builds web links to files on remote branches.
///
/// Runs git; call it off the UI thread.
#[derive(Clone)]
pub struct LocateRemoteFile {
    locator: Arc<dyn RemoteLocator>,
}

impl LocateRemoteFile {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(locator: Arc<dyn RemoteLocator>) -> Self {
        Self { locator }
    }

    /// The web address of `path` (a folder when `folder`) on remote-tracking
    /// branch `branch` (e.g. `origin/main`), or on the checked-out branch's
    /// upstream when `branch` is `None`.
    ///
    /// # Errors
    ///
    /// No upstream (with `branch` `None`), an unknown remote or host, or a
    /// git failure.
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        folder: bool,
        branch: Option<&str>,
    ) -> Result<String, RemoteFileUrlError> {
        let target = match branch {
            Some(branch) => RemoteFileTarget::Branch(branch.to_owned()),
            None => RemoteFileTarget::Upstream,
        };
        self.locate(root, path, folder, &target)
    }

    /// The web address of `path` (a folder when `folder`) at `target`.
    ///
    /// # Errors
    ///
    /// No upstream (for [`RemoteFileTarget::Upstream`]), no remote, an
    /// unknown remote or host, or a git failure.
    pub fn locate(
        &self,
        root: &Path,
        path: &str,
        folder: bool,
        target: &RemoteFileTarget,
    ) -> Result<String, RemoteFileUrlError> {
        let (tag, commit) = match target {
            RemoteFileTarget::Tag(tag) => (Some(tag), None),
            RemoteFileTarget::Commit(commit) => (None, Some(commit)),
            RemoteFileTarget::Upstream | RemoteFileTarget::Branch(_) => (None, None),
        };
        if let Some(name) = tag.or(commit) {
            let unsupported = || RemoteFileUrlError::Unsupported(name.clone());
            let remotes = self.locator.remotes(root)?;
            let remote = remotes
                .iter()
                .find(|remote| *remote == "origin")
                .or_else(|| remotes.first())
                .ok_or_else(unsupported)?;
            let url = self
                .locator
                .remote_url(root, remote)?
                .ok_or_else(unsupported)?;
            let at = match commit {
                Some(commit) => WebRef::Commit(commit),
                None => WebRef::Tag(name),
            };
            return file_web_url_at(&url, at, path, folder).ok_or_else(unsupported);
        }
        let branch = match target {
            RemoteFileTarget::Branch(branch) => branch.clone(),
            _ => self
                .locator
                .head_upstream(root)?
                .ok_or(RemoteFileUrlError::NoUpstream)?,
        };
        let unsupported = || RemoteFileUrlError::Unsupported(branch.clone());
        let remotes = self.locator.remotes(root)?;
        let (remote, name) = split_remote_branch(&branch, &remotes).ok_or_else(unsupported)?;
        let url = self
            .locator
            .remote_url(root, remote)?
            .ok_or_else(unsupported)?;
        file_web_url(&url, name, path, folder).ok_or_else(unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Locator {
        upstream: Option<String>,
        fail: bool,
    }

    impl RemoteLocator for Locator {
        fn remotes(&self, _: &Path) -> Result<Vec<String>, GitError> {
            if self.fail {
                return Err(GitError::GitNotFound);
            }
            Ok(vec!["origin".to_owned(), "local".to_owned()])
        }
        fn remote_url(&self, _: &Path, remote: &str) -> Result<Option<String>, GitError> {
            Ok(match remote {
                "origin" => Some("git@github.com:octo/repo.git".to_owned()),
                _ => Some("/srv/git/repo.git".to_owned()),
            })
        }
        fn head_upstream(&self, _: &Path) -> Result<Option<String>, GitError> {
            Ok(self.upstream.clone())
        }
    }

    fn locate(upstream: Option<&str>) -> LocateRemoteFile {
        LocateRemoteFile::new(Arc::new(Locator {
            upstream: upstream.map(str::to_owned),
            fail: false,
        }))
    }

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn links_to_the_upstream_branch_by_default() {
        let url = locate(Some("origin/feature/x"))
            .execute(root(), "src/a.rs", false, None)
            .unwrap();
        assert_eq!(url, "https://github.com/octo/repo/blob/feature/x/src/a.rs");
    }

    #[test]
    fn links_to_a_picked_branch() {
        let url = locate(None)
            .execute(root(), "docs", true, Some("origin/main"))
            .unwrap();
        assert_eq!(url, "https://github.com/octo/repo/tree/main/docs");
    }

    #[test]
    fn without_an_upstream_a_branch_must_be_picked() {
        assert!(matches!(
            locate(None).execute(root(), "a", false, None),
            Err(RemoteFileUrlError::NoUpstream)
        ));
    }

    #[test]
    fn unknown_remotes_and_hosts_are_unsupported() {
        for branch in ["gone/main", "local/main"] {
            assert!(
                matches!(
                    locate(None).execute(root(), "a", false, Some(branch)),
                    Err(RemoteFileUrlError::Unsupported(_))
                ),
                "{branch}"
            );
        }
    }

    #[test]
    fn git_failures_are_reported() {
        let locate = LocateRemoteFile::new(Arc::new(Locator {
            upstream: None,
            fail: true,
        }));
        assert!(matches!(
            locate.execute(root(), "a", false, Some("origin/main")),
            Err(RemoteFileUrlError::Git(_))
        ));
    }

    #[test]
    fn tags_and_commits_link_through_the_main_remote() {
        let locate = locate(None);
        assert_eq!(
            locate
                .locate(root(), "a.rs", false, &RemoteFileTarget::Tag("v1".into()))
                .unwrap(),
            "https://github.com/octo/repo/blob/v1/a.rs"
        );
        assert_eq!(
            locate
                .locate(
                    root(),
                    "src",
                    true,
                    &RemoteFileTarget::Commit("abc1".into())
                )
                .unwrap(),
            "https://github.com/octo/repo/tree/abc1/src"
        );
        assert!(matches!(
            locate.locate(root(), "a", false, &RemoteFileTarget::Commit("zz".into())),
            Err(RemoteFileUrlError::Unsupported(_))
        ));
    }

    #[test]
    fn without_remotes_tags_cannot_be_linked() {
        struct NoRemotes;
        impl RemoteLocator for NoRemotes {
            fn remotes(&self, _: &Path) -> Result<Vec<String>, GitError> {
                Ok(Vec::new())
            }
            fn remote_url(&self, _: &Path, _: &str) -> Result<Option<String>, GitError> {
                Ok(None)
            }
            fn head_upstream(&self, _: &Path) -> Result<Option<String>, GitError> {
                Ok(None)
            }
        }
        let locate = LocateRemoteFile::new(Arc::new(NoRemotes));
        assert!(matches!(
            locate.locate(root(), "a", false, &RemoteFileTarget::Tag("v1".into())),
            Err(RemoteFileUrlError::Unsupported(_))
        ));
    }
}
