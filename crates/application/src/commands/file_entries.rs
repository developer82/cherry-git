//! Renaming, pasting (copying or moving), and trashing files and folders
//! from the file tree.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{
    EntryNameProblem, check_entry_name, copy_destination, entry_name, is_same_or_inside,
    join_entry, parent_folder, same_name_ignoring_case,
};
use thiserror::Error;

use crate::ports::file_entries::FileEntries;
use crate::ports::repository_files::RepositoryFileError;

/// How pasted entries arrive in their new folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    /// Copy them (after "Copy"); the originals stay.
    Copy,
    /// Move them (after "Cut").
    Move,
}

/// One file or folder to paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteSource {
    /// Repository-relative path.
    pub path: String,
    /// Whether it is a folder.
    pub folder: bool,
}

/// A file tree operation was refused or failed.
#[derive(Debug, Error)]
pub enum FileEntryError {
    /// The new name breaks a naming rule or is taken.
    #[error("the name is not allowed: {0:?}")]
    Name(EntryNameProblem),
    /// A folder cannot be moved into itself or one of its subfolders.
    #[error("a folder cannot be moved into itself")]
    MoveIntoItself,
    /// The file system failed.
    #[error(transparent)]
    Files(#[from] RepositoryFileError),
}

/// Renames, pastes, and trashes working-tree entries.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ManageFileEntries {
    entries: Arc<dyn FileEntries>,
}

impl ManageFileEntries {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(entries: Arc<dyn FileEntries>) -> Self {
        Self { entries }
    }

    /// Renames `path` to `new_name` in the same folder; returns the new
    /// path (the old one when the name did not change).
    ///
    /// # Errors
    ///
    /// The name breaks a rule or is taken, or renaming fails.
    pub fn rename(
        &self,
        root: &Path,
        path: &str,
        new_name: &str,
    ) -> Result<String, FileEntryError> {
        check_entry_name(new_name).map_err(FileEntryError::Name)?;
        let old_name = entry_name(path);
        if new_name == old_name {
            return Ok(path.to_owned());
        }
        let target = join_entry(parent_folder(path), new_name);
        // Changing only the letter case is a rename of the same entry on a
        // case-insensitive file system, not a clash.
        if !same_name_ignoring_case(old_name, new_name) && self.entries.exists(root, &target)? {
            return Err(FileEntryError::Name(EntryNameProblem::Taken));
        }
        self.entries.rename(root, path, &target)?;
        Ok(target)
    }

    /// Pastes `sources` into `folder` (`""`: the repository root); returns
    /// the new paths. Copies get a free name ("name copy"); a moved entry
    /// already in `folder` stays where it is.
    ///
    /// # Errors
    ///
    /// A folder would move into itself, a moved entry's name is taken in
    /// `folder`, or the file system failed (entries before the failing one
    /// were already pasted).
    pub fn paste(
        &self,
        root: &Path,
        sources: &[PasteSource],
        folder: &str,
        mode: PasteMode,
    ) -> Result<Vec<String>, FileEntryError> {
        if mode == PasteMode::Move
            && sources
                .iter()
                .any(|source| source.folder && is_same_or_inside(folder, &source.path))
        {
            return Err(FileEntryError::MoveIntoItself);
        }
        let mut pasted = Vec::with_capacity(sources.len());
        for source in sources {
            let target = match mode {
                PasteMode::Copy => {
                    if source.folder && is_same_or_inside(folder, &source.path) {
                        return Err(FileEntryError::MoveIntoItself);
                    }
                    // A failed lookup ends the search (the name counts as
                    // free); the failure is reported instead of copying.
                    let mut failure = None;
                    let target = copy_destination(&source.path, source.folder, folder, |path| {
                        self.entries.exists(root, path).unwrap_or_else(|error| {
                            failure.get_or_insert(error);
                            false
                        })
                    });
                    if let Some(error) = failure {
                        return Err(error.into());
                    }
                    self.entries.copy(root, &source.path, &target)?;
                    target
                }
                PasteMode::Move => {
                    let target = join_entry(folder, entry_name(&source.path));
                    if target != source.path {
                        if self.entries.exists(root, &target)? {
                            return Err(FileEntryError::Name(EntryNameProblem::Taken));
                        }
                        self.entries.rename(root, &source.path, &target)?;
                    }
                    target
                }
            };
            pasted.push(target);
        }
        Ok(pasted)
    }

    /// Moves `paths` to the system Trash.
    ///
    /// # Errors
    ///
    /// The Trash refused them.
    pub fn trash(&self, root: &Path, paths: &[String]) -> Result<(), FileEntryError> {
        if paths.is_empty() {
            return Ok(());
        }
        self.entries.trash(root, paths)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use super::*;

    /// A working tree as a set of paths (folders hold their children by
    /// prefix).
    #[derive(Default)]
    struct Tree {
        paths: Mutex<BTreeSet<String>>,
        fail: bool,
    }

    impl Tree {
        fn with(paths: &[&str]) -> Arc<Self> {
            Arc::new(Self {
                paths: Mutex::new(paths.iter().map(|path| (*path).to_owned()).collect()),
                fail: false,
            })
        }

        fn failing() -> Arc<Self> {
            Arc::new(Self {
                fail: true,
                ..Self::default()
            })
        }

        fn paths(&self) -> Vec<String> {
            self.paths.lock().unwrap().iter().cloned().collect()
        }

        fn broken(path: &str) -> RepositoryFileError {
            RepositoryFileError::Io {
                path: path.to_owned(),
                source: std::io::Error::other("disk full"),
            }
        }

        fn moved(&self, from: &str, to: &str, keep: bool) {
            let mut paths = self.paths.lock().unwrap();
            let affected: Vec<String> = paths
                .iter()
                .filter(|path| is_same_or_inside(path, from))
                .cloned()
                .collect();
            for path in affected {
                if !keep {
                    paths.remove(&path);
                }
                paths.insert(format!("{to}{}", &path[from.len()..]));
            }
        }
    }

    impl FileEntries for Tree {
        fn exists(&self, _: &Path, relative: &str) -> Result<bool, RepositoryFileError> {
            if self.fail {
                return Err(Self::broken(relative));
            }
            Ok(self.paths.lock().unwrap().contains(relative))
        }

        fn copy(&self, _: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
            self.moved(from, to, true);
            Ok(())
        }

        fn rename(&self, _: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
            if self.fail {
                return Err(Self::broken(from));
            }
            self.moved(from, to, false);
            Ok(())
        }

        fn trash(&self, _: &Path, paths: &[String]) -> Result<(), RepositoryFileError> {
            if self.fail {
                return Err(Self::broken(&paths[0]));
            }
            for path in paths {
                self.paths
                    .lock()
                    .unwrap()
                    .retain(|existing| !is_same_or_inside(existing, path));
            }
            Ok(())
        }
    }

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn file(path: &str) -> PasteSource {
        PasteSource {
            path: path.to_owned(),
            folder: false,
        }
    }

    fn folder(path: &str) -> PasteSource {
        PasteSource {
            path: path.to_owned(),
            folder: true,
        }
    }

    #[test]
    fn rename_moves_the_entry_within_its_folder() {
        let tree = Tree::with(&["src", "src/main.rs"]);
        let manage = ManageFileEntries::new(tree.clone());
        assert_eq!(
            manage.rename(root(), "src/main.rs", "lib.rs").unwrap(),
            "src/lib.rs"
        );
        assert_eq!(tree.paths(), ["src", "src/lib.rs"]);
    }

    #[test]
    fn rename_to_the_same_name_does_nothing() {
        let tree = Tree::failing();
        let manage = ManageFileEntries::new(tree);
        assert_eq!(manage.rename(root(), "a.txt", "a.txt").unwrap(), "a.txt");
    }

    #[test]
    fn rename_refuses_bad_and_taken_names() {
        let tree = Tree::with(&["a.txt", "b.txt"]);
        let manage = ManageFileEntries::new(tree.clone());
        for (name, problem) in [
            ("", EntryNameProblem::Empty),
            ("x/y", EntryNameProblem::InvalidCharacter),
            ("..", EntryNameProblem::Reserved),
            ("b.txt", EntryNameProblem::Taken),
        ] {
            assert!(
                matches!(manage.rename(root(), "a.txt", name), Err(FileEntryError::Name(found)) if found == problem),
                "{name}"
            );
        }
        assert_eq!(tree.paths(), ["a.txt", "b.txt"]);
    }

    #[test]
    fn rename_allows_a_case_only_change() {
        // A case-insensitive file system says "README.md" exists already.
        let tree = Tree::with(&["Readme.md", "README.md"]);
        let manage = ManageFileEntries::new(tree.clone());
        assert_eq!(
            manage.rename(root(), "Readme.md", "README.md").unwrap(),
            "README.md"
        );
    }

    #[test]
    fn rename_failures_are_reported() {
        let manage = ManageFileEntries::new(Tree::failing());
        assert!(matches!(
            manage.rename(root(), "a.txt", "b.txt"),
            Err(FileEntryError::Files(_))
        ));
    }

    #[test]
    fn copy_paste_picks_free_names() {
        let tree = Tree::with(&["a.txt", "docs", "docs/a.txt"]);
        let manage = ManageFileEntries::new(tree.clone());
        let pasted = manage
            .paste(root(), &[file("a.txt")], "docs", PasteMode::Copy)
            .unwrap();
        assert_eq!(pasted, ["docs/a copy.txt"]);
        let pasted = manage
            .paste(root(), &[file("a.txt")], "", PasteMode::Copy)
            .unwrap();
        assert_eq!(pasted, ["a copy.txt"]);
        assert!(tree.paths().contains(&"a.txt".to_owned()));
    }

    #[test]
    fn copy_paste_copies_folders_with_their_contents() {
        let tree = Tree::with(&["lib", "lib/x.rs", "out"]);
        let manage = ManageFileEntries::new(tree.clone());
        let pasted = manage
            .paste(root(), &[folder("lib")], "out", PasteMode::Copy)
            .unwrap();
        assert_eq!(pasted, ["out/lib"]);
        assert!(tree.paths().contains(&"out/lib/x.rs".to_owned()));
    }

    #[test]
    fn copy_paste_of_a_folder_into_itself_is_refused() {
        let tree = Tree::with(&["lib", "lib/sub"]);
        let manage = ManageFileEntries::new(tree);
        assert!(matches!(
            manage.paste(root(), &[folder("lib")], "lib/sub", PasteMode::Copy),
            Err(FileEntryError::MoveIntoItself)
        ));
    }

    #[test]
    fn copy_paste_reports_lookup_failures() {
        let manage = ManageFileEntries::new(Tree::failing());
        assert!(matches!(
            manage.paste(root(), &[file("a.txt")], "docs", PasteMode::Copy),
            Err(FileEntryError::Files(_))
        ));
    }

    #[test]
    fn move_paste_moves_and_skips_entries_already_there() {
        let tree = Tree::with(&["a.txt", "docs", "docs/b.txt"]);
        let manage = ManageFileEntries::new(tree.clone());
        let pasted = manage
            .paste(
                root(),
                &[file("a.txt"), file("docs/b.txt")],
                "docs",
                PasteMode::Move,
            )
            .unwrap();
        assert_eq!(pasted, ["docs/a.txt", "docs/b.txt"]);
        assert_eq!(tree.paths(), ["docs", "docs/a.txt", "docs/b.txt"]);
    }

    #[test]
    fn move_paste_refuses_taken_names_and_moves_into_itself() {
        let tree = Tree::with(&["a.txt", "docs", "docs/a.txt", "lib", "lib/sub"]);
        let manage = ManageFileEntries::new(tree.clone());
        assert!(matches!(
            manage.paste(root(), &[file("a.txt")], "docs", PasteMode::Move),
            Err(FileEntryError::Name(EntryNameProblem::Taken))
        ));
        assert!(matches!(
            manage.paste(root(), &[folder("lib")], "lib/sub", PasteMode::Move),
            Err(FileEntryError::MoveIntoItself)
        ));
        assert!(matches!(
            manage.paste(root(), &[folder("lib")], "lib", PasteMode::Move),
            Err(FileEntryError::MoveIntoItself)
        ));
        assert!(tree.paths().contains(&"a.txt".to_owned()));
    }

    #[test]
    fn trash_removes_entries_and_skips_empty_lists() {
        let tree = Tree::with(&["a.txt", "lib", "lib/x.rs"]);
        let manage = ManageFileEntries::new(tree.clone());
        manage.trash(root(), &[]).unwrap();
        manage.trash(root(), &["lib".to_owned()]).unwrap();
        assert_eq!(tree.paths(), ["a.txt"]);
        assert!(matches!(
            ManageFileEntries::new(Tree::failing()).trash(root(), &["a.txt".to_owned()]),
            Err(FileEntryError::Files(_))
        ));
    }
}
