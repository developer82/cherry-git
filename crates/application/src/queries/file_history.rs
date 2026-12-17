//! Queries over a file's past for the file view: its history, two of its
//! versions compared, its content in a commit, and its blame.
//!
//! Every query blocks on git or the file system; run them off the UI
//! thread.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cherry_git_domain::{
    BlameLine, DiffContext, DiffLine, FileComparison, FileHistoryEntry, FileRevision, FileSide,
    TextDocument, TextDocumentError, previous_revision, text_diff,
};
use thiserror::Error;

use crate::ports::cancellation::CancellationToken;
use crate::ports::file_history::FileHistorySource;
use crate::ports::git_repository::GitError;
use crate::ports::repository_files::{RepositoryFileError, RepositoryFiles};

/// How long comparing two very different large versions may take before
/// the diff gets coarser.
pub const COMPARE_DEADLINE: Duration = Duration::from_millis(500);

/// Commits loaded per page of a file's history.
pub const FILE_HISTORY_PAGE: usize = 500;

/// Why a file's versions could not be read or compared.
#[derive(Debug, Error)]
pub enum FileHistoryError {
    /// git failed (or was cancelled).
    #[error(transparent)]
    Git(#[from] GitError),
    /// The file on disk could not be read.
    #[error(transparent)]
    Files(#[from] RepositoryFileError),
    /// A version is not text that can be shown (binary, too large, or not
    /// UTF-8).
    #[error(transparent)]
    NotText(#[from] TextDocumentError),
    /// A revision is not a safe git argument.
    #[error("revision {0:?} is not usable")]
    BadRevision(String),
    /// Neither version exists.
    #[error("the file does not exist in either version")]
    Missing,
}

/// Reads the commits that changed a file or a folder.
#[derive(Clone)]
pub struct LoadFileHistory {
    source: Arc<dyn FileHistorySource>,
}

impl LoadFileHistory {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(source: Arc<dyn FileHistorySource>) -> Self {
        Self { source }
    }

    /// Commits that changed `path` (a folder when `folder`), newest first:
    /// page `page` (from 0) of [`FILE_HISTORY_PAGE`] commits.
    ///
    /// # Errors
    ///
    /// git fails or the work was cancelled.
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        folder: bool,
        page: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<FileHistoryEntry>, FileHistoryError> {
        Ok(self.source.file_history(
            root,
            path,
            folder,
            page.saturating_mul(FILE_HISTORY_PAGE),
            FILE_HISTORY_PAGE,
            cancel,
        )?)
    }
}

/// Finds the two versions "Open Changes with Previous Revision" compares.
#[derive(Clone)]
pub struct ResolvePreviousRevision {
    source: Arc<dyn FileHistorySource>,
}

impl ResolvePreviousRevision {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(source: Arc<dyn FileHistorySource>) -> Self {
        Self { source }
    }

    /// The comparison for the file at `path`, given whether it has
    /// uncommitted changes (`dirty`); `None` when it was never committed.
    ///
    /// # Errors
    ///
    /// git fails.
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        dirty: bool,
    ) -> Result<Option<FileComparison>, FileHistoryError> {
        let history =
            self.source
                .file_history(root, path, false, 0, 2, &CancellationToken::new())?;
        Ok(previous_revision(path, dirty, &history))
    }
}

/// Reads a file as text, on disk or in a commit.
#[derive(Clone)]
pub struct ReadFileVersion {
    source: Arc<dyn FileHistorySource>,
    files: Arc<dyn RepositoryFiles>,
}

impl ReadFileVersion {
    /// Creates the query with the injected ports.
    #[must_use]
    pub fn new(source: Arc<dyn FileHistorySource>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { source, files }
    }

    /// The text of the file `side` names (with `\n` line breaks), or `None`
    /// when that version does not exist.
    ///
    /// # Errors
    ///
    /// The revision is unsafe, git or the file system fails, or the
    /// version is not text.
    pub fn execute(
        &self,
        root: &Path,
        side: &FileSide,
    ) -> Result<Option<String>, FileHistoryError> {
        match self.bytes(root, side)? {
            Some(bytes) => Ok(Some(TextDocument::decode(&bytes)?.text)),
            None => Ok(None),
        }
    }

    /// The content of the file `side` names, or `None` when that version
    /// does not exist.
    ///
    /// # Errors
    ///
    /// The revision is unsafe, or git or the file system fails.
    pub fn bytes(&self, root: &Path, side: &FileSide) -> Result<Option<Vec<u8>>, FileHistoryError> {
        match &side.revision {
            FileRevision::Working => Ok(self.files.read_bytes(root, &side.path)?),
            FileRevision::Commit(revision) => {
                if !side.revision.is_safe() {
                    return Err(FileHistoryError::BadRevision(revision.clone()));
                }
                Ok(self.source.file_at(root, revision, &side.path)?)
            }
        }
    }
}

/// Compares two versions of a file.
#[derive(Clone)]
pub struct CompareFile {
    read: ReadFileVersion,
}

impl CompareFile {
    /// Creates the query with the injected ports.
    #[must_use]
    pub fn new(source: Arc<dyn FileHistorySource>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self {
            read: ReadFileVersion::new(source, files),
        }
    }

    /// The diff from `comparison`'s left version to its right one, showing
    /// `context`. A version missing on one side (the file was added or
    /// deleted, or a branch does not have it) counts as empty. Empty when
    /// the versions are equal.
    ///
    /// # Errors
    ///
    /// Neither version exists, a version is not text, or reading fails.
    pub fn execute(
        &self,
        root: &Path,
        comparison: &FileComparison,
        context: DiffContext,
    ) -> Result<Vec<DiffLine>, FileHistoryError> {
        let left = match &comparison.left {
            Some(side) => self.read.execute(root, side)?,
            None => None,
        };
        let right = self.read.execute(root, &comparison.right)?;
        if left.is_none() && right.is_none() {
            return Err(FileHistoryError::Missing);
        }
        Ok(text_diff(
            left.as_deref().unwrap_or_default(),
            right.as_deref().unwrap_or_default(),
            context,
            Some(Instant::now() + COMPARE_DEADLINE),
        ))
    }
}

/// Reads who last changed each line of a file.
#[derive(Clone)]
pub struct LoadFileBlame {
    source: Arc<dyn FileHistorySource>,
}

impl LoadFileBlame {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(source: Arc<dyn FileHistorySource>) -> Self {
        Self { source }
    }

    /// The blame of the file `side` names.
    ///
    /// # Errors
    ///
    /// The revision is unsafe, or git fails or was cancelled.
    pub fn execute(
        &self,
        root: &Path,
        side: &FileSide,
        cancel: &CancellationToken,
    ) -> Result<Vec<BlameLine>, FileHistoryError> {
        let revision = match &side.revision {
            FileRevision::Working => None,
            FileRevision::Commit(revision) => {
                if !side.revision.is_safe() {
                    return Err(FileHistoryError::BadRevision(revision.clone()));
                }
                Some(revision.as_str())
            }
        };
        Ok(self.source.blame(root, revision, &side.path, cancel)?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use cherry_git_domain::{ChangeKind, DiffLineKind, Identity, LocalTime};

    use super::*;

    #[derive(Default)]
    struct Source {
        history: Vec<FileHistoryEntry>,
        /// `revision:path` → content.
        blobs: HashMap<String, Vec<u8>>,
        calls: Mutex<Vec<(usize, usize)>>,
        blamed: Mutex<Vec<Option<String>>>,
        fail: bool,
    }

    impl FileHistorySource for Source {
        fn file_history(
            &self,
            _: &Path,
            _: &str,
            _: bool,
            skip: usize,
            limit: usize,
            _: &CancellationToken,
        ) -> Result<Vec<FileHistoryEntry>, GitError> {
            if self.fail {
                return Err(GitError::GitNotFound);
            }
            self.calls.lock().unwrap().push((skip, limit));
            Ok(self
                .history
                .iter()
                .skip(skip)
                .take(limit)
                .cloned()
                .collect())
        }

        fn file_at(
            &self,
            _: &Path,
            revision: &str,
            path: &str,
        ) -> Result<Option<Vec<u8>>, GitError> {
            if self.fail {
                return Err(GitError::GitNotFound);
            }
            Ok(self.blobs.get(&format!("{revision}:{path}")).cloned())
        }

        fn blame(
            &self,
            _: &Path,
            revision: Option<&str>,
            _: &str,
            _: &CancellationToken,
        ) -> Result<Vec<BlameLine>, GitError> {
            self.blamed
                .lock()
                .unwrap()
                .push(revision.map(str::to_owned));
            Ok(Vec::new())
        }
    }

    #[derive(Default)]
    struct Files {
        content: HashMap<String, Vec<u8>>,
    }

    impl RepositoryFiles for Files {
        fn read_text(&self, _: &Path, _: &str) -> Result<Option<String>, RepositoryFileError> {
            unimplemented!()
        }
        fn write_text(&self, _: &Path, _: &str, _: &str) -> Result<(), RepositoryFileError> {
            unimplemented!()
        }
        fn read_bytes(
            &self,
            _: &Path,
            relative: &str,
        ) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(self.content.get(relative).cloned())
        }
        fn write_bytes(&self, _: &Path, _: &str, _: &[u8]) -> Result<(), RepositoryFileError> {
            unimplemented!()
        }
        fn find_root_file(
            &self,
            _: &Path,
            _: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            unimplemented!()
        }
        fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
            unimplemented!()
        }
    }

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn entry(id: &str, change: ChangeKind) -> FileHistoryEntry {
        FileHistoryEntry {
            id: id.into(),
            short_id: id.into(),
            subject: String::new(),
            author: Identity::new("A", "a@x"),
            authored: LocalTime::new(0, 0),
            path: "a.rs".into(),
            old_path: None,
            change,
            additions: 1,
            deletions: 0,
        }
    }

    fn source() -> Source {
        Source {
            history: vec![
                entry("b", ChangeKind::Modified),
                entry("a", ChangeKind::Added),
            ],
            blobs: HashMap::from([
                ("a:a.rs".to_owned(), b"one\n".to_vec()),
                ("b:a.rs".to_owned(), b"one\ntwo\n".to_vec()),
                ("bin:a.rs".to_owned(), b"\0\0".to_vec()),
            ]),
            ..Source::default()
        }
    }

    fn files() -> Files {
        Files {
            content: HashMap::from([("a.rs".to_owned(), b"one\r\ntwo\r\nthree\r\n".to_vec())]),
        }
    }

    fn compare(source: Source) -> CompareFile {
        CompareFile::new(Arc::new(source), Arc::new(files()))
    }

    #[test]
    fn history_is_read_a_page_at_a_time() {
        let source = Arc::new(source());
        let load = LoadFileHistory::new(Arc::clone(&source) as _);
        let first = load
            .execute(root(), "a.rs", false, 0, &CancellationToken::new())
            .unwrap();
        assert_eq!(first.len(), 2);
        load.execute(root(), "a.rs", false, 2, &CancellationToken::new())
            .unwrap();
        assert_eq!(
            *source.calls.lock().unwrap(),
            [
                (0, FILE_HISTORY_PAGE),
                (2 * FILE_HISTORY_PAGE, FILE_HISTORY_PAGE)
            ]
        );
    }

    #[test]
    fn previous_revision_reads_the_last_two_commits() {
        let source = Arc::new(source());
        let resolve = ResolvePreviousRevision::new(Arc::clone(&source) as _);
        let comparison = resolve.execute(root(), "a.rs", false).unwrap().unwrap();
        assert_eq!(comparison.left, Some(FileSide::commit("a", "a.rs")));
        assert_eq!(*source.calls.lock().unwrap(), [(0, 2)]);
        let dirty = resolve.execute(root(), "a.rs", true).unwrap().unwrap();
        assert_eq!(dirty.right, FileSide::working("a.rs"));
    }

    #[test]
    fn commits_are_compared_line_by_line() {
        let comparison =
            FileComparison::new(FileSide::commit("a", "a.rs"), FileSide::commit("b", "a.rs"));
        let lines = compare(source())
            .execute(root(), &comparison, DiffContext::Changes)
            .unwrap();
        assert_eq!(lines[0].kind, DiffLineKind::Hunk);
        assert_eq!(lines.last().unwrap().kind, DiffLineKind::Added);
        assert_eq!(lines.last().unwrap().text, "two");
    }

    #[test]
    fn the_disk_version_is_read_with_its_line_endings_normalised() {
        let comparison =
            FileComparison::new(FileSide::commit("b", "a.rs"), FileSide::working("a.rs"));
        let lines = compare(source())
            .execute(root(), &comparison, DiffContext::Changes)
            .unwrap();
        let added: Vec<&str> = lines
            .iter()
            .filter(|line| line.kind == DiffLineKind::Added)
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(added, ["three"]);
    }

    #[test]
    fn a_missing_side_counts_as_empty() {
        let added = FileComparison {
            left: None,
            right: FileSide::commit("a", "a.rs"),
        };
        let lines = compare(source())
            .execute(root(), &added, DiffContext::Changes)
            .unwrap();
        assert_eq!(lines.len(), 2);
        let other_branch =
            FileComparison::new(FileSide::commit("gone", "a.rs"), FileSide::working("a.rs"));
        let lines = compare(source())
            .execute(root(), &other_branch, DiffContext::Changes)
            .unwrap();
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn nothing_on_either_side_is_missing() {
        let comparison =
            FileComparison::new(FileSide::commit("x", "a.rs"), FileSide::working("b.rs"));
        assert!(matches!(
            compare(source()).execute(root(), &comparison, DiffContext::Changes),
            Err(FileHistoryError::Missing)
        ));
    }

    #[test]
    fn binary_versions_and_unsafe_revisions_are_refused() {
        let binary =
            FileComparison::new(FileSide::commit("bin", "a.rs"), FileSide::working("a.rs"));
        assert!(matches!(
            compare(source()).execute(root(), &binary, DiffContext::Changes),
            Err(FileHistoryError::NotText(TextDocumentError::Binary))
        ));
        let unsafe_revision = FileComparison::new(
            FileSide::commit("--output=x", "a.rs"),
            FileSide::working("a.rs"),
        );
        assert!(matches!(
            compare(source()).execute(root(), &unsafe_revision, DiffContext::Changes),
            Err(FileHistoryError::BadRevision(_))
        ));
    }

    #[test]
    fn git_failures_are_reported() {
        let failing = Source {
            fail: true,
            ..Source::default()
        };
        let comparison =
            FileComparison::new(FileSide::commit("a", "a.rs"), FileSide::working("a.rs"));
        assert!(matches!(
            compare(failing).execute(root(), &comparison, DiffContext::Changes),
            Err(FileHistoryError::Git(_))
        ));
    }

    #[test]
    fn blame_reads_a_commit_or_the_disk() {
        let source = Arc::new(source());
        let blame = LoadFileBlame::new(Arc::clone(&source) as _);
        let cancel = CancellationToken::new();
        blame
            .execute(root(), &FileSide::commit("b", "a.rs"), &cancel)
            .unwrap();
        blame
            .execute(root(), &FileSide::working("a.rs"), &cancel)
            .unwrap();
        assert!(matches!(
            blame.execute(root(), &FileSide::commit("-x", "a.rs"), &cancel),
            Err(FileHistoryError::BadRevision(_))
        ));
        assert_eq!(*source.blamed.lock().unwrap(), [Some("b".to_owned()), None]);
    }
}
