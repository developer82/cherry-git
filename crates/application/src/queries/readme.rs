//! Queries for a repository's README: whether it has one, and its parsed
//! text.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{README_FILE_NAMES, ReadmeDocument, parse_readme};

use crate::errors::ApplicationError;
use crate::ports::repository_files::RepositoryFiles;

/// Finds the README at the top of a working tree (its name in any case).
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct FindReadme {
    files: Arc<dyn RepositoryFiles>,
}

impl FindReadme {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>) -> Self {
        Self { files }
    }

    /// The README's file name in the repository at `root`, or `None` when
    /// it has none.
    ///
    /// # Errors
    ///
    /// The working tree cannot be listed.
    pub fn execute(&self, root: &Path) -> Result<Option<String>, ApplicationError> {
        Ok(self.files.find_root_file(root, &README_FILE_NAMES)?)
    }
}

/// Reads and parses a repository's README.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadReadme {
    files: Arc<dyn RepositoryFiles>,
}

impl LoadReadme {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>) -> Self {
        Self { files }
    }

    /// The README of the repository at `root`, or `None` when it has none
    /// (it may have been deleted since it was found).
    ///
    /// # Errors
    ///
    /// The working tree cannot be listed or the file cannot be read.
    pub fn execute(&self, root: &Path) -> Result<Option<ReadmeDocument>, ApplicationError> {
        let Some(name) = self.files.find_root_file(root, &README_FILE_NAMES)? else {
            return Ok(None);
        };
        Ok(self
            .files
            .read_text(root, &name)?
            .map(|text| parse_readme(&text)))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Mutex;

    use cherry_git_domain::ReadmeBlock;

    use super::*;
    use crate::ports::repository_files::RepositoryFileError;

    /// Files by name; names match case-insensitively like on macOS.
    #[derive(Default)]
    struct Files {
        files: Mutex<BTreeMap<String, String>>,
        fail: bool,
    }

    impl Files {
        fn with(name: &str, text: &str) -> Self {
            let files = Self::default();
            files
                .files
                .lock()
                .unwrap()
                .insert(name.to_owned(), text.to_owned());
            files
        }

        fn error(path: &str) -> RepositoryFileError {
            RepositoryFileError::Io {
                path: path.to_owned(),
                source: std::io::Error::other("fail"),
            }
        }
    }

    impl RepositoryFiles for Files {
        fn read_text(
            &self,
            _: &Path,
            relative: &str,
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(self.files.lock().unwrap().get(relative).cloned())
        }
        fn write_text(&self, _: &Path, _: &str, _: &str) -> Result<(), RepositoryFileError> {
            Ok(())
        }
        fn read_bytes(&self, _: &Path, _: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(None)
        }
        fn write_bytes(&self, _: &Path, _: &str, _: &[u8]) -> Result<(), RepositoryFileError> {
            Ok(())
        }
        fn find_root_file(
            &self,
            _: &Path,
            names: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            if self.fail {
                return Err(Self::error("."));
            }
            Ok(self
                .files
                .lock()
                .unwrap()
                .keys()
                .find(|name| names.contains(&name.to_lowercase().as_str()))
                .cloned())
        }
        fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
            Ok(())
        }
    }

    #[test]
    fn finds_the_readme_in_any_case() {
        let files = Arc::new(Files::with("ReadMe.MD", "# Hi"));
        let find = FindReadme::new(files);
        assert_eq!(
            find.execute(Path::new("/repo")).unwrap().as_deref(),
            Some("ReadMe.MD")
        );
    }

    #[test]
    fn no_readme_is_none() {
        let files = Arc::new(Files::with("README.txt", "x"));
        assert_eq!(
            FindReadme::new(files.clone())
                .execute(Path::new("/r"))
                .unwrap(),
            None
        );
        assert_eq!(
            LoadReadme::new(files).execute(Path::new("/r")).unwrap(),
            None
        );
    }

    #[test]
    fn loads_and_parses_the_readme() {
        let files = Arc::new(Files::with("readme.md", "# Project\n\nText"));
        let document = LoadReadme::new(files)
            .execute(Path::new("/repo"))
            .unwrap()
            .expect("a readme");
        assert_eq!(document.blocks.len(), 2);
        assert!(matches!(
            document.blocks[0],
            ReadmeBlock::Heading { level: 1, .. }
        ));
    }

    #[test]
    fn listing_failures_are_errors() {
        let files = Arc::new(Files {
            fail: true,
            ..Files::default()
        });
        assert!(matches!(
            FindReadme::new(files.clone()).execute(Path::new("/r")),
            Err(ApplicationError::RepositoryFile(_))
        ));
        assert!(LoadReadme::new(files).execute(Path::new("/r")).is_err());
    }
}
