//! [`RepositoryFiles`] on the local file system.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use cherry_git_application::{RepositoryFileError, RepositoryFiles};

use crate::persistence::write_atomically;

/// Reads, atomically replaces, and removes small files in a working tree.
/// Paths that would leave the repository (`..`, absolute paths, or a
/// symbolic link pointing outside) are refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsRepositoryFiles;

impl FsRepositoryFiles {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

/// `root` joined with the `/`-separated `relative`, refusing anything but
/// plain names.
fn resolve(root: &Path, relative: &str) -> Result<PathBuf, RepositoryFileError> {
    let outside = || RepositoryFileError::OutsideRepository(relative.to_owned());
    if relative.is_empty() {
        return Err(outside());
    }
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        let mut components = Path::new(part).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) => path.push(name),
            _ => return Err(outside()),
        }
    }
    Ok(path)
}

/// Refuses a path whose existing target resolves outside `root`.
fn ensure_inside(root: &Path, path: &Path, relative: &str) -> Result<(), RepositoryFileError> {
    let Ok(target) = fs::canonicalize(path) else {
        return Ok(());
    };
    let root = fs::canonicalize(root).map_err(|source| io_error(relative, source))?;
    if target.starts_with(&root) {
        Ok(())
    } else {
        Err(RepositoryFileError::OutsideRepository(relative.to_owned()))
    }
}

fn io_error(relative: &str, source: io::Error) -> RepositoryFileError {
    RepositoryFileError::Io {
        path: relative.to_owned(),
        source,
    }
}

impl RepositoryFiles for FsRepositoryFiles {
    fn read_text(
        &self,
        root: &Path,
        relative: &str,
    ) -> Result<Option<String>, RepositoryFileError> {
        Ok(self
            .read_bytes(root, relative)?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn write_text(
        &self,
        root: &Path,
        relative: &str,
        text: &str,
    ) -> Result<(), RepositoryFileError> {
        self.write_bytes(root, relative, text.as_bytes())
    }

    fn read_bytes(
        &self,
        root: &Path,
        relative: &str,
    ) -> Result<Option<Vec<u8>>, RepositoryFileError> {
        let path = resolve(root, relative)?;
        ensure_inside(root, &path, relative)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            // A directory with that name: treat as absent.
            Err(_) if path.is_dir() => Ok(None),
            Err(error) => Err(io_error(relative, error)),
        }
    }

    fn write_bytes(
        &self,
        root: &Path,
        relative: &str,
        bytes: &[u8],
    ) -> Result<(), RepositoryFileError> {
        let path = resolve(root, relative)?;
        if let Some(parent) = path.parent() {
            ensure_inside(root, parent, relative)?;
        }
        write_atomically(&path, bytes).map_err(|source| io_error(relative, source))
    }

    fn remove(&self, root: &Path, relative: &str) -> Result<(), RepositoryFileError> {
        let path = resolve(root, relative)?;
        ensure_inside(root, &path, relative)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error(relative, error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn missing_files_read_as_none_and_writes_round_trip() {
        let dir = TempDir::new().expect("temp dir");
        let files = FsRepositoryFiles::new();
        assert_eq!(
            files.read_text(dir.path(), ".gitconfig").expect("read"),
            None
        );
        files
            .write_text(dir.path(), "sub/.editorconfig", "root = true\n")
            .expect("write");
        assert_eq!(
            files
                .read_text(dir.path(), "sub/.editorconfig")
                .expect("read")
                .as_deref(),
            Some("root = true\n")
        );
    }

    #[test]
    fn binary_files_round_trip_and_can_be_removed() {
        let dir = TempDir::new().expect("temp dir");
        let bytes = [0_u8, 159, 146, 150, 255];
        FsRepositoryFiles
            .write_bytes(dir.path(), "icon.gitcherry.png", &bytes)
            .expect("write");
        assert_eq!(
            FsRepositoryFiles
                .read_bytes(dir.path(), "icon.gitcherry.png")
                .expect("read"),
            Some(bytes.to_vec())
        );
        FsRepositoryFiles
            .remove(dir.path(), "icon.gitcherry.png")
            .expect("remove");
        assert!(!dir.path().join("icon.gitcherry.png").exists());
        // Removing a missing file is fine.
        FsRepositoryFiles
            .remove(dir.path(), "icon.gitcherry.png")
            .expect("remove missing");
    }

    #[test]
    fn removing_a_directory_reports_an_io_error() {
        let dir = TempDir::new().expect("temp dir");
        fs::create_dir(dir.path().join("icon.gitcherry.png")).expect("mkdir");
        assert!(matches!(
            FsRepositoryFiles.remove(dir.path(), "icon.gitcherry.png"),
            Err(RepositoryFileError::Io { .. })
        ));
    }

    #[test]
    fn directories_read_as_absent() {
        let dir = TempDir::new().expect("temp dir");
        fs::create_dir(dir.path().join(".editorconfig")).expect("mkdir");
        assert_eq!(
            FsRepositoryFiles
                .read_text(dir.path(), ".editorconfig")
                .expect("read"),
            None
        );
    }

    #[test]
    fn paths_leaving_the_repository_are_refused() {
        let dir = TempDir::new().expect("temp dir");
        for bad in ["", "../x", "a/../x", "/etc/passwd", "a//b", "./x"] {
            assert!(
                matches!(
                    FsRepositoryFiles.read_text(dir.path(), bad),
                    Err(RepositoryFileError::OutsideRepository(_))
                ),
                "{bad}"
            );
            assert!(
                FsRepositoryFiles.write_text(dir.path(), bad, "x").is_err(),
                "{bad}"
            );
            assert!(FsRepositoryFiles.remove(dir.path(), bad).is_err(), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_out_of_the_repository_are_refused() {
        let outside = TempDir::new().expect("temp dir");
        fs::write(outside.path().join("secret"), "s").expect("write");
        let dir = TempDir::new().expect("temp dir");
        std::os::unix::fs::symlink(outside.path().join("secret"), dir.path().join(".gitconfig"))
            .expect("symlink");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).expect("symlink");
        assert!(matches!(
            FsRepositoryFiles.read_text(dir.path(), ".gitconfig"),
            Err(RepositoryFileError::OutsideRepository(_))
        ));
        assert!(matches!(
            FsRepositoryFiles.write_text(dir.path(), "linked/.editorconfig", "x"),
            Err(RepositoryFileError::OutsideRepository(_))
        ));
        assert!(matches!(
            FsRepositoryFiles.remove(dir.path(), ".gitconfig"),
            Err(RepositoryFileError::OutsideRepository(_))
        ));
        assert!(outside.path().join("secret").exists());
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_files_report_io_errors() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join(".gitconfig");
        fs::write(&path, "x").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod");
        let result = FsRepositoryFiles.read_text(dir.path(), ".gitconfig");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
        // Running as root can still read the file; only check when refused.
        if let Err(error) = result {
            assert!(matches!(error, RepositoryFileError::Io { .. }));
        }
    }
}
