//! A size-limited log file for the application's diagnostic log.
//!
//! Logs go to `<log dir>/cherry-git.log` (see [`crate::platform::log_dir`]).
//! When the file grows past its limit it is renamed to `cherry-git.1.log`,
//! replacing the previous one, and a new file is started; so at most two
//! files, about twice the limit, are kept. Nothing is ever uploaded.
//!
//! Thread ownership: [`RotatingLogFile`] is shared by every thread that
//! logs. Each write takes a short lock that covers only the file write
//! (and, rarely, the rename).

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// File name of the current log.
pub const LOG_FILE_NAME: &str = "cherry-git.log";

/// File name of the previous log, kept after rotation.
pub const PREVIOUS_LOG_FILE_NAME: &str = "cherry-git.1.log";

/// Size after which the log is rotated.
pub const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

struct LogState {
    folder: PathBuf,
    file: File,
    written: u64,
    max_bytes: u64,
}

/// An append-only log file that is rotated by size; clones write to the
/// same file.
#[derive(Clone)]
pub struct RotatingLogFile {
    state: Arc<Mutex<LogState>>,
}

impl std::fmt::Debug for RotatingLogFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RotatingLogFile")
            .finish_non_exhaustive()
    }
}

impl RotatingLogFile {
    /// Opens (creating `folder` if needed) the log in `folder`, appending
    /// to it; it is rotated once it holds more than `max_bytes`.
    ///
    /// # Errors
    ///
    /// The folder or file could not be created or opened.
    pub fn open(folder: &Path, max_bytes: u64) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let file = open_append(&folder.join(LOG_FILE_NAME))?;
        let written = file.metadata()?.len();
        Ok(Self {
            state: Arc::new(Mutex::new(LogState {
                folder: folder.to_owned(),
                file,
                written,
                max_bytes: max_bytes.max(1),
            })),
        })
    }

    /// The folder holding the log files.
    #[must_use]
    pub fn folder(&self) -> PathBuf {
        self.lock().folder.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LogState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl LogState {
    /// Moves the current file aside and starts a new one.
    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        let current = self.folder.join(LOG_FILE_NAME);
        let previous = self.folder.join(PREVIOUS_LOG_FILE_NAME);
        // Windows cannot rename onto an existing file.
        match std::fs::remove_file(&previous) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        std::fs::rename(&current, &previous)?;
        self.file = open_append(&current)?;
        self.written = 0;
        Ok(())
    }
}

impl Write for RotatingLogFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut state = self.lock();
        if state.written > 0 && state.written + buffer.len() as u64 > state.max_bytes {
            // A failed rotation keeps writing to the current file.
            if let Err(error) = state.rotate() {
                let _ = writeln!(io::stderr(), "log rotation failed: {error}");
                state.written = 0;
            }
        }
        let count = state.file.write(buffer)?;
        state.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.lock().file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    #[test]
    fn creates_the_folder_and_appends() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("nested").join("logs");
        let mut log = RotatingLogFile::open(&folder, 1024).unwrap();
        assert_eq!(log.folder(), folder);
        log.write_all(b"one\n").unwrap();
        drop(log);
        let mut log = RotatingLogFile::open(&folder, 1024).unwrap();
        log.write_all(b"two\n").unwrap();
        log.flush().unwrap();
        assert_eq!(read(&folder, LOG_FILE_NAME), "one\ntwo\n");
    }

    #[test]
    fn rotates_when_the_limit_is_passed_and_keeps_one_previous_file() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let mut log = RotatingLogFile::open(folder, 10).unwrap();
        log.write_all(b"12345678\n").unwrap();
        log.write_all(b"abc\n").unwrap();
        assert_eq!(read(folder, PREVIOUS_LOG_FILE_NAME), "12345678\n");
        assert_eq!(read(folder, LOG_FILE_NAME), "abc\n");
        log.write_all(b"defghij\n").unwrap();
        assert_eq!(read(folder, PREVIOUS_LOG_FILE_NAME), "abc\n");
        assert_eq!(read(folder, LOG_FILE_NAME), "defghij\n");
        let files = std::fs::read_dir(folder).unwrap().count();
        assert_eq!(files, 2);
    }

    #[test]
    fn a_write_larger_than_the_limit_goes_into_an_empty_file() {
        let temp = tempfile::tempdir().unwrap();
        let mut log = RotatingLogFile::open(temp.path(), 4).unwrap();
        log.write_all(b"a long line\n").unwrap();
        assert_eq!(read(temp.path(), LOG_FILE_NAME), "a long line\n");
        assert_eq!(read(temp.path(), PREVIOUS_LOG_FILE_NAME), "");
    }

    #[test]
    fn existing_content_counts_toward_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join(LOG_FILE_NAME), "old content\n").unwrap();
        let mut log = RotatingLogFile::open(temp.path(), 16).unwrap();
        log.write_all(b"new line\n").unwrap();
        assert_eq!(read(temp.path(), PREVIOUS_LOG_FILE_NAME), "old content\n");
        assert_eq!(read(temp.path(), LOG_FILE_NAME), "new line\n");
    }

    #[test]
    fn clones_share_the_file() {
        let temp = tempfile::tempdir().unwrap();
        let mut first = RotatingLogFile::open(temp.path(), 1024).unwrap();
        let mut second = first.clone();
        first.write_all(b"a\n").unwrap();
        second.write_all(b"b\n").unwrap();
        assert_eq!(read(temp.path(), LOG_FILE_NAME), "a\nb\n");
        assert!(format!("{first:?}").contains("RotatingLogFile"));
    }

    #[test]
    fn opening_fails_when_the_folder_cannot_be_created() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = temp.path().join("file");
        std::fs::write(&blocker, "").unwrap();
        assert!(RotatingLogFile::open(&blocker.join("logs"), 10).is_err());
    }
}
