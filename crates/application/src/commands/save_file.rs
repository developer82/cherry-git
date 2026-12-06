//! Command saving text edited in the quick editor.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::TextDocument;

use crate::ports::repository_files::RepositoryFiles;
use crate::queries::open_file::FileEditError;

/// Writes edited text back to a working-tree file, unless the file changed
/// on disk since it was opened.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct SaveFile {
    files: Arc<dyn RepositoryFiles>,
}

impl SaveFile {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>) -> Self {
        Self { files }
    }

    /// Saves `text` to `path`, keeping the line ending and byte-order mark
    /// of `opened` (the document as it was opened or last saved). Unless
    /// `overwrite`, refuses when the file on disk is no longer `opened`.
    /// Returns the document as saved.
    ///
    /// # Errors
    ///
    /// [`FileEditError::ChangedOnDisk`] when the file changed (or was
    /// deleted) since it was opened, or a read or write failure.
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        opened: &TextDocument,
        text: &str,
        overwrite: bool,
    ) -> Result<TextDocument, FileEditError> {
        if !overwrite {
            let current = self.files.read_bytes(root, path)?;
            let expected = opened.encode(&opened.text);
            if current.as_deref() != Some(expected.as_bytes()) {
                return Err(FileEditError::ChangedOnDisk);
            }
        }
        self.files.write_text(root, path, &opened.encode(text))?;
        Ok(TextDocument {
            text: text.to_owned(),
            ..opened.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use cherry_git_domain::{LineEnding, TextDocumentError};

    use super::*;
    use crate::ports::repository_files::RepositoryFileError;
    use crate::queries::open_file::OpenFile;

    #[derive(Default)]
    struct Files {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        fail_writes: bool,
    }

    impl Files {
        fn with(path: &str, bytes: &[u8]) -> Arc<Self> {
            let files = Self::default();
            files
                .files
                .lock()
                .unwrap()
                .insert(path.to_owned(), bytes.to_vec());
            Arc::new(files)
        }

        fn get(&self, path: &str) -> Option<Vec<u8>> {
            self.files.lock().unwrap().get(path).cloned()
        }

        fn set(&self, path: &str, bytes: &[u8]) {
            self.files
                .lock()
                .unwrap()
                .insert(path.to_owned(), bytes.to_vec());
        }
    }

    impl RepositoryFiles for Files {
        fn read_text(&self, _: &Path, _: &str) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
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
            _: &Path,
            relative: &str,
        ) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(self.get(relative))
        }
        fn write_bytes(
            &self,
            _: &Path,
            relative: &str,
            bytes: &[u8],
        ) -> Result<(), RepositoryFileError> {
            if self.fail_writes {
                return Err(RepositoryFileError::OutsideRepository(relative.to_owned()));
            }
            self.set(relative, bytes);
            Ok(())
        }
        fn find_root_file(
            &self,
            _: &Path,
            _: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
        }
        fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
            Ok(())
        }
    }

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn opening_decodes_the_file() {
        let files = Files::with("a.txt", b"x\r\ny\r\n");
        let document = OpenFile::new(files).execute(root(), "a.txt").unwrap();
        assert_eq!(document.text, "x\ny\n");
        assert_eq!(document.line_ending, LineEnding::CrLf);
    }

    #[test]
    fn opening_reports_missing_and_binary_files() {
        let files = Files::with("bin", b"\0\0");
        let open = OpenFile::new(files);
        assert!(matches!(
            open.execute(root(), "nope"),
            Err(FileEditError::Missing)
        ));
        assert!(matches!(
            open.execute(root(), "bin"),
            Err(FileEditError::NotText(TextDocumentError::Binary))
        ));
    }

    #[test]
    fn saving_keeps_line_endings() {
        let files = Files::with("a.txt", b"x\r\n");
        let opened = OpenFile::new(files.clone())
            .execute(root(), "a.txt")
            .unwrap();
        let saved = SaveFile::new(files.clone())
            .execute(root(), "a.txt", &opened, "x\ny\n", false)
            .unwrap();
        assert_eq!(files.get("a.txt").unwrap(), b"x\r\ny\r\n");
        assert_eq!(saved.text, "x\ny\n");
        assert_eq!(saved.line_ending, LineEnding::CrLf);
    }

    #[test]
    fn saving_refuses_a_file_changed_on_disk_unless_overwriting() {
        let files = Files::with("a.txt", b"one");
        let opened = OpenFile::new(files.clone())
            .execute(root(), "a.txt")
            .unwrap();
        files.set("a.txt", b"someone else");
        let save = SaveFile::new(files.clone());
        assert!(matches!(
            save.execute(root(), "a.txt", &opened, "mine", false),
            Err(FileEditError::ChangedOnDisk)
        ));
        assert_eq!(files.get("a.txt").unwrap(), b"someone else");
        save.execute(root(), "a.txt", &opened, "mine", true)
            .unwrap();
        assert_eq!(files.get("a.txt").unwrap(), b"mine");
    }

    #[test]
    fn saving_a_deleted_file_counts_as_changed_on_disk() {
        let files = Arc::new(Files::default());
        let opened = TextDocument::default();
        assert!(matches!(
            SaveFile::new(files).execute(root(), "gone", &opened, "x", false),
            Err(FileEditError::ChangedOnDisk)
        ));
    }

    #[test]
    fn write_failures_are_reported() {
        let files = Arc::new(Files {
            fail_writes: true,
            ..Files::default()
        });
        files.set("a", b"");
        let opened = TextDocument::default();
        assert!(matches!(
            SaveFile::new(files).execute(root(), "a", &opened, "x", false),
            Err(FileEditError::File(_))
        ));
    }
}
