//! Measuring the disk space used by file trees.
//!
//! Sizes are apparent sizes (file lengths), summed without following
//! symbolic links, so a link to a large folder elsewhere counts as the link
//! only. Hard-linked files are counted once per link.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cherry_git_application::{CancellationToken, DiskUsageError, RepositoryDiskUsage};

/// Entries visited between two checks of the cancellation token.
const CANCEL_CHECK_INTERVAL: usize = 512;

/// Why a tree walk stopped.
#[derive(Debug)]
pub(crate) enum WalkError {
    /// The cancellation token was set.
    Cancelled,
    /// The tree could not be read.
    Io(io::Error),
}

impl From<WalkError> for DiskUsageError {
    fn from(error: WalkError) -> Self {
        match error {
            WalkError::Cancelled => Self::Cancelled,
            WalkError::Io(error) => Self::Io(Box::new(error)),
        }
    }
}

/// Whether a failure on an entry inside the tree is skipped rather than
/// failing the whole walk: folders the user may not read (common in
/// dependency and build folders) and files deleted while walking.
fn skippable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
    )
}

/// Total size of the files under `path` (or of `path` itself when it is a
/// file), without following symbolic links; 0 if it does not exist.
///
/// Walks iteratively, so deep trees cannot overflow the stack. Unreadable
/// or vanished entries inside the tree are skipped; an unreadable `path`
/// is an error.
pub(crate) fn tree_size(path: &Path, cancel: &CancellationToken) -> Result<u64, WalkError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(WalkError::Io(error)),
    };
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }
    let mut total = 0_u64;
    let mut visited = 0_usize;
    let mut pending: Vec<PathBuf> = vec![path.to_owned()];
    while let Some(dir) = pending.pop() {
        if cancel.is_cancelled() {
            return Err(WalkError::Cancelled);
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if dir != path && skippable(&error) => continue,
            Err(error) => return Err(WalkError::Io(error)),
        };
        for entry in entries {
            visited += 1;
            if visited.is_multiple_of(CANCEL_CHECK_INTERVAL) && cancel.is_cancelled() {
                return Err(WalkError::Cancelled);
            }
            // `DirEntry::metadata` does not follow symbolic links.
            let found = entry.and_then(|entry| Ok((entry.path(), entry.metadata()?)));
            let (entry_path, metadata) = match found {
                Ok(found) => found,
                Err(error) if skippable(&error) => continue,
                Err(error) => return Err(WalkError::Io(error)),
            };
            if metadata.is_dir() {
                pending.push(entry_path);
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

/// The git directory of the working directory `root`: `root/.git`, or,
/// when `.git` is a file (linked worktrees, submodules), the folder it
/// points to. For a linked worktree this is the shared repository folder
/// (named by its `commondir` file), where the history is stored. `None`
/// if `root` has no `.git`.
fn git_dir(root: &Path) -> io::Result<Option<PathBuf>> {
    let dot_git = root.join(".git");
    let metadata = match fs::symlink_metadata(&dot_git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Ok(Some(dot_git));
    }
    let contents = fs::read_to_string(&dot_git)?;
    let Some(target) = contents
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))
        .map(str::trim)
        .filter(|target| !target.is_empty())
    else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "`.git` file names no git directory",
        ));
    };
    let linked = root.join(target);
    match fs::read_to_string(linked.join("commondir")) {
        Ok(common) => Ok(Some(linked.join(common.trim()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Some(linked)),
        Err(error) => Err(error),
    }
}

/// Measures repositories on the local file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsRepositoryDiskUsage;

impl RepositoryDiskUsage for FsRepositoryDiskUsage {
    fn git_dir_size(&self, root: &Path, cancel: &CancellationToken) -> Result<u64, DiskUsageError> {
        match git_dir(root).map_err(|error| DiskUsageError::Io(Box::new(error)))? {
            Some(dir) => Ok(tree_size(&dir, cancel)?),
            None => Ok(0),
        }
    }

    fn directory_size(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<u64, DiskUsageError> {
        Ok(tree_size(root, cancel)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0_u8; bytes]).unwrap();
    }

    fn never() -> CancellationToken {
        CancellationToken::new()
    }

    #[test]
    fn tree_size_sums_nested_files() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("a"), 10);
        write(&temp.path().join("sub/b"), 20);
        write(&temp.path().join("sub/deeper/c"), 30);
        assert_eq!(tree_size(temp.path(), &never()).unwrap(), 60);
    }

    #[test]
    fn tree_size_of_a_file_or_missing_path() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("file"), 7);
        assert_eq!(tree_size(&temp.path().join("file"), &never()).unwrap(), 7);
        assert_eq!(
            tree_size(&temp.path().join("missing"), &never()).unwrap(),
            0
        );
    }

    #[test]
    fn deep_trees_do_not_overflow() {
        let temp = tempfile::tempdir().unwrap();
        let mut path = temp.path().to_owned();
        for _ in 0..200 {
            path.push("d");
        }
        write(&path.join("leaf"), 3);
        assert_eq!(tree_size(temp.path(), &never()).unwrap(), 3);
    }

    #[test]
    fn cancelled_walks_stop() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("a"), 1);
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(matches!(
            tree_size(temp.path(), &cancel),
            Err(WalkError::Cancelled)
        ));
        assert!(matches!(
            FsRepositoryDiskUsage.directory_size(temp.path(), &cancel),
            Err(DiskUsageError::Cancelled)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_followed() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("outside/big"), 1000);
        let tree = temp.path().join("tree");
        write(&tree.join("small"), 5);
        std::os::unix::fs::symlink(temp.path().join("outside"), tree.join("link")).unwrap();
        assert!(tree_size(&tree, &never()).unwrap() < 1000);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folders_inside_the_tree_are_skipped() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("readable"), 4);
        let locked = temp.path().join("locked");
        write(&locked.join("hidden"), 100);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let size = tree_size(temp.path(), &never());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        // Running as root can read anyway; then everything counts.
        assert!(matches!(size.unwrap(), 4 | 104));
    }

    #[test]
    fn repository_sizes_measure_git_dir_and_whole_directory() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join(".git/objects/pack/p"), 50);
        write(&temp.path().join("src/main.rs"), 8);
        write(&temp.path().join("target/debug/app"), 400);
        let disk = FsRepositoryDiskUsage;
        assert_eq!(disk.git_dir_size(temp.path(), &never()).unwrap(), 50);
        assert_eq!(disk.directory_size(temp.path(), &never()).unwrap(), 458);
    }

    #[test]
    fn missing_git_dir_is_empty() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            FsRepositoryDiskUsage
                .git_dir_size(temp.path(), &never())
                .unwrap(),
            0
        );
    }

    #[test]
    fn git_file_pointing_to_a_submodule_git_dir() {
        let temp = tempfile::tempdir().unwrap();
        let module = temp.path().join("super/.git/modules/lib");
        write(&module.join("objects/o"), 30);
        let root = temp.path().join("super/lib");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(".git"), "gitdir: ../.git/modules/lib\n").unwrap();
        assert_eq!(
            FsRepositoryDiskUsage.git_dir_size(&root, &never()).unwrap(),
            30
        );
    }

    #[test]
    fn linked_worktree_measures_the_shared_repository() {
        let temp = tempfile::tempdir().unwrap();
        let main_git = temp.path().join("main/.git");
        write(&main_git.join("objects/o"), 70);
        let linked = main_git.join("worktrees/feature");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("commondir"), "../..\n").unwrap();
        let root = temp.path().join("feature");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(".git"), format!("gitdir: {}\n", linked.display())).unwrap();
        assert_eq!(
            FsRepositoryDiskUsage.git_dir_size(&root, &never()).unwrap(),
            70 + "../..\n".len() as u64
        );
    }

    #[test]
    fn git_file_without_target_is_an_error() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join(".git"), "nonsense").unwrap();
        assert!(matches!(
            FsRepositoryDiskUsage.git_dir_size(temp.path(), &never()),
            Err(DiskUsageError::Io(_))
        ));
    }
}
