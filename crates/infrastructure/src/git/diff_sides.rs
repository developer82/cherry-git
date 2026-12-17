//! [`DiffSides`] for [`GitCli`]: both whole versions of a changed file.

use std::path::Path;

use cherry_git_application::{DiffSides, FileVersions, GitError, WorkingCopy};
use cherry_git_domain::{ChangeSide, ChangeTarget};

use super::GitCli;

impl GitCli {
    /// The content of `path` in `tree` (a commit id, `HEAD`, or empty for
    /// the index); `None` when it is not there.
    fn object(&self, root: &Path, tree: &str, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        // `./` makes the path relative to `root`.
        let object = format!("{tree}:./{path}");
        let found = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", object.as_str()])?;
        if !found.success() {
            return Ok(None);
        }
        let id = found.text();
        let blob = self.runner.run(root, ["cat-file", "blob", id.trim()])?;
        Ok(Some(blob.stdout))
    }
}

/// The content of `path` in the working tree, or `None` when it does not
/// exist. A symbolic link's content is its target, as in git; it is never
/// followed, so a link cannot show a file outside the repository.
fn working_file(root: &Path, path: &str) -> Result<Option<Vec<u8>>, GitError> {
    let full = root.join(path);
    let metadata = match std::fs::symlink_metadata(&full) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(GitError::Io(error)),
    };
    if metadata.is_symlink() {
        let target = std::fs::read_link(&full).map_err(GitError::Io)?;
        return Ok(Some(target.to_string_lossy().into_owned().into_bytes()));
    }
    std::fs::read(&full).map(Some).map_err(GitError::Io)
}

impl DiffSides for GitCli {
    fn changed(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
    ) -> Result<FileVersions, GitError> {
        let old_path = self
            .change_details_old_path(root, target, path)?
            .unwrap_or_else(|| path.to_owned());
        Ok(match target {
            ChangeTarget::WorkingTree => FileVersions {
                old: self.object(root, "HEAD", &old_path)?,
                new: working_file(root, path)?,
            },
            ChangeTarget::Comparison(id) => FileVersions {
                old: self.object(root, id, &old_path)?,
                new: working_file(root, path)?,
            },
            ChangeTarget::Commit(id) => FileVersions {
                old: match self.first_parent(root, id)? {
                    Some(parent) => self.object(root, &parent, &old_path)?,
                    None => None,
                },
                new: self.object(root, id, path)?,
            },
            ChangeTarget::Stash(id) => {
                let parents = self.parents(root, id)?;
                let old = match parents.first() {
                    Some(base) => self.object(root, base, &old_path)?,
                    None => None,
                };
                let new = match (self.object(root, id, path)?, parents.get(2)) {
                    // An untracked file the stash saved is in its third
                    // parent only.
                    (None, Some(untracked)) => self.object(root, untracked, path)?,
                    (new, _) => new,
                };
                FileVersions { old, new }
            }
        })
    }

    fn uncommitted(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
    ) -> Result<FileVersions, GitError> {
        Ok(match side {
            ChangeSide::Unstaged => FileVersions {
                old: self.object(root, "", path)?,
                new: working_file(root, path)?,
            },
            ChangeSide::Staged => {
                let old_path = self
                    .changes(root)?
                    .entry(path)
                    .and_then(|entry| entry.old_path.clone())
                    .unwrap_or_else(|| path.to_owned());
                FileVersions {
                    old: self.object(root, "HEAD", &old_path)?,
                    new: self.object(root, "", path)?,
                }
            }
        })
    }

    fn conflicted(&self, root: &Path, path: &str) -> Result<FileVersions, GitError> {
        // The index keeps the current side as stage 2, the incoming as 3.
        Ok(FileVersions {
            old: self.object(root, ":2", path)?,
            new: self.object(root, ":3", path)?,
        })
    }
}
