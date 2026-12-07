//! [`FileEntries`] on the local file system and the system Trash.
//!
//! Every path is checked to be a plain repository-relative path whose
//! folder resolves inside the repository. The entry itself may be a
//! symbolic link: it is copied, renamed, or trashed as a link, never
//! followed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cherry_git_application::{FileEntries, RepositoryFileError};

use super::repository_files::{ensure_inside, io_error, resolve};
use crate::platform;

/// Copies, renames, and trashes working-tree entries.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsFileEntries;

impl FsFileEntries {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

/// `relative` inside `root`, checked to live in a folder inside the
/// repository (the entry itself is not followed).
fn entry_path(root: &Path, relative: &str) -> Result<PathBuf, RepositoryFileError> {
    let path = resolve(root, relative)?;
    if let Some(parent) = path.parent() {
        ensure_inside(root, parent, relative)?;
    }
    Ok(path)
}

/// Whether anything (including a dangling link) exists at `path`.
fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn already_exists(relative: &str) -> RepositoryFileError {
    io_error(
        relative,
        io::Error::new(io::ErrorKind::AlreadyExists, "the target already exists"),
    )
}

/// Copies `from` to `to`: files byte for byte, folders recursively, links
/// as links.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let file_type = fs::symlink_metadata(from)?.file_type();
    if file_type.is_symlink() {
        platform::copy_link(from, to)
    } else if file_type.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

impl FileEntries for FsFileEntries {
    fn exists(&self, root: &Path, relative: &str) -> Result<bool, RepositoryFileError> {
        Ok(present(&entry_path(root, relative)?))
    }

    fn copy(&self, root: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
        let source = entry_path(root, from)?;
        let target = entry_path(root, to)?;
        if present(&target) {
            return Err(already_exists(to));
        }
        copy_tree(&source, &target).map_err(|error| {
            // Leave nothing half-copied behind; the copy failure is the
            // error worth reporting.
            if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.is_dir()) {
                let _ = fs::remove_dir_all(&target);
            } else {
                let _ = fs::remove_file(&target);
            }
            io_error(from, error)
        })
    }

    fn rename(&self, root: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
        let source = entry_path(root, from)?;
        let target = entry_path(root, to)?;
        let case_only = from.to_lowercase() == to.to_lowercase();
        if !case_only && present(&target) {
            return Err(already_exists(to));
        }
        fs::rename(&source, &target).map_err(|error| io_error(from, error))
    }

    fn trash(&self, root: &Path, paths: &[String]) -> Result<(), RepositoryFileError> {
        let absolute = paths
            .iter()
            .map(|relative| entry_path(root, relative))
            .collect::<Result<Vec<_>, _>>()?;
        platform::move_to_trash(&absolute).map_err(|error| {
            io_error(
                paths.first().map_or("", String::as_str),
                io::Error::other(error.to_string()),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn tree() -> TempDir {
        let dir = TempDir::new().expect("temp dir");
        fs::create_dir_all(dir.path().join("src/ui")).expect("dirs");
        fs::write(dir.path().join("src/main.rs"), "fn main() {}").expect("write");
        fs::write(
            dir.path().join("src/ui/app.slint"),
            "export component App {}",
        )
        .expect("write");
        fs::write(dir.path().join("README.md"), "# Hi").expect("write");
        dir
    }

    #[test]
    fn exists_sees_files_and_folders() {
        let dir = tree();
        let entries = FsFileEntries::new();
        assert!(entries.exists(dir.path(), "src").unwrap());
        assert!(entries.exists(dir.path(), "src/main.rs").unwrap());
        assert!(!entries.exists(dir.path(), "src/lib.rs").unwrap());
    }

    #[test]
    fn files_and_folders_copy_with_their_contents() {
        let dir = tree();
        let entries = FsFileEntries::new();
        entries
            .copy(dir.path(), "README.md", "src/README.md")
            .unwrap();
        entries.copy(dir.path(), "src", "src copy").unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("src copy/ui/app.slint")).unwrap(),
            "export component App {}"
        );
        assert!(dir.path().join("src copy/README.md").is_file());
        assert!(dir.path().join("README.md").is_file());
    }

    #[test]
    fn copying_onto_an_existing_entry_is_refused() {
        let dir = tree();
        let entries = FsFileEntries::new();
        assert!(
            entries
                .copy(dir.path(), "README.md", "src/main.rs")
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("src/main.rs")).unwrap(),
            "fn main() {}"
        );
    }

    #[test]
    fn copying_a_missing_entry_fails() {
        let dir = tree();
        assert!(
            FsFileEntries::new()
                .copy(dir.path(), "missing", "found")
                .is_err()
        );
        assert!(!dir.path().join("found").exists());
    }

    #[test]
    fn rename_moves_entries_and_refuses_existing_targets() {
        let dir = tree();
        let entries = FsFileEntries::new();
        entries.rename(dir.path(), "src/ui", "ui").unwrap();
        assert!(dir.path().join("ui/app.slint").is_file());
        assert!(!dir.path().join("src/ui").exists());
        assert!(
            entries
                .rename(dir.path(), "README.md", "src/main.rs")
                .is_err()
        );
        assert!(entries.rename(dir.path(), "missing", "other").is_err());
    }

    #[test]
    fn rename_allows_changing_only_the_letter_case() {
        let dir = tree();
        let entries = FsFileEntries::new();
        entries
            .rename(dir.path(), "README.md", "Readme.md")
            .unwrap();
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"Readme.md".to_owned()), "{names:?}");
    }

    #[test]
    fn paths_leaving_the_repository_are_refused() {
        let dir = tree();
        let entries = FsFileEntries::new();
        for path in ["../outside", "/etc/passwd", ""] {
            assert!(matches!(
                entries.exists(dir.path(), path),
                Err(RepositoryFileError::OutsideRepository(_))
            ));
            assert!(matches!(
                entries.rename(dir.path(), "README.md", path),
                Err(RepositoryFileError::OutsideRepository(_))
            ));
            assert!(matches!(
                entries.trash(dir.path(), &[path.to_owned()]),
                Err(RepositoryFileError::OutsideRepository(_))
            ));
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_copied_as_links() {
        let dir = tree();
        std::os::unix::fs::symlink("main.rs", dir.path().join("src/link.rs")).expect("symlink");
        FsFileEntries::new()
            .copy(dir.path(), "src", "copy")
            .unwrap();
        let link = dir.path().join("copy/link.rs");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_link(link).unwrap(), Path::new("main.rs"));
    }

    #[cfg(unix)]
    #[test]
    fn folders_linked_out_of_the_repository_are_refused() {
        let dir = tree();
        let outside = TempDir::new().expect("temp dir");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).expect("symlink");
        assert!(matches!(
            FsFileEntries::new().copy(dir.path(), "README.md", "linked/README.md"),
            Err(RepositoryFileError::OutsideRepository(_))
        ));
    }

    /// Uses the real Trash, so it only runs on request
    /// (`cargo test -- --ignored`) on a desktop session.
    #[test]
    #[ignore = "moves a temporary file to the user's real Trash"]
    fn trash_removes_the_entry() {
        let dir = tree();
        FsFileEntries::new()
            .trash(dir.path(), &["README.md".to_owned()])
            .unwrap();
        assert!(!dir.path().join("README.md").exists());
    }
}
