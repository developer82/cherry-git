//! Atomic file replacement shared by the persistence adapters.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Temporary file written next to `path` before replacing it.
pub(crate) fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Replaces the file at `path` with `bytes`: writes a synced temporary file
/// and renames it over the target, creating parent directories as needed.
/// The temporary file is removed if anything fails.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp_path = temp_path_for(path);
    let written = write_synced(&temp_path, bytes).and_then(|()| fs::rename(&temp_path, path));
    if written.is_err() {
        // Best effort: do not leave a stray temporary file behind.
        let _ = fs::remove_file(&temp_path);
    }
    written
}

/// Writes `bytes` to a new file at `path` and flushes it to disk.
fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_file_sits_next_to_target() {
        assert_eq!(
            temp_path_for(Path::new("dir").join("a.toml").as_path()),
            Path::new("dir").join("a.toml.tmp")
        );
    }
}
