//! Rules for naming, copying, and moving files and folders of a working
//! tree (the file tree's Rename, Copy, Cut, and Paste).
//!
//! Paths are repository-relative and `/`-separated, without a leading or
//! trailing slash; the repository root is the empty string.

/// Why a new file or folder name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryNameProblem {
    /// The name is empty or only whitespace.
    Empty,
    /// The name contains a path separator (`/` or `\`) or a NUL character.
    InvalidCharacter,
    /// The name is `.` or `..`.
    Reserved,
    /// Another file or folder in the same folder already has that name.
    Taken,
}

/// Checks a new name for a file or folder (whitespace is kept as typed).
///
/// # Errors
///
/// The first rule `name` breaks; [`EntryNameProblem::Taken`] is never
/// returned here, because it needs the file system.
pub fn check_entry_name(name: &str) -> Result<(), EntryNameProblem> {
    if name.trim().is_empty() {
        return Err(EntryNameProblem::Empty);
    }
    if name.contains(['/', '\\', '\0']) {
        return Err(EntryNameProblem::InvalidCharacter);
    }
    if name == "." || name == ".." {
        return Err(EntryNameProblem::Reserved);
    }
    Ok(())
}

/// The last part of `path` (`src/main.rs` → `main.rs`).
#[must_use]
pub fn entry_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The folder holding `path` (`src/main.rs` → `src`; `README.md` → `""`).
#[must_use]
pub fn parent_folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// `name` inside `folder` (`""` is the repository root).
#[must_use]
pub fn join_entry(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// Whether `path` is `folder` itself or lies anywhere inside it.
#[must_use]
pub fn is_same_or_inside(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether two names differ only in letter case (a rename that a
/// case-insensitive file system reports as "already exists").
#[must_use]
pub fn same_name_ignoring_case(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The name of the `attempt`-th copy of `name` (starting at 1), keeping a
/// file's extension at the end: `notes.txt` → `notes copy.txt`, then
/// `notes copy 2.txt`; folders and dot files have no extension
/// (`.env` → `.env copy`).
#[must_use]
pub fn copy_name(name: &str, folder: bool, attempt: usize) -> String {
    let suffix = if attempt <= 1 {
        " copy".to_owned()
    } else {
        format!(" copy {attempt}")
    };
    let split = if folder {
        None
    } else {
        name.rfind('.').filter(|&dot| dot > 0)
    };
    match split {
        Some(dot) => format!("{}{suffix}{}", &name[..dot], &name[dot..]),
        None => format!("{name}{suffix}"),
    }
}

/// Where a copy of `source` pasted into `folder` goes: the same name when
/// it is free, else the first free [`copy_name`].
pub fn copy_destination(
    source: &str,
    folder: bool,
    destination_folder: &str,
    mut taken: impl FnMut(&str) -> bool,
) -> String {
    let name = entry_name(source);
    let plain = join_entry(destination_folder, name);
    if !taken(&plain) {
        return plain;
    }
    (1..)
        .map(|attempt| join_entry(destination_folder, &copy_name(name, folder, attempt)))
        .find(|candidate| !taken(candidate))
        .unwrap_or(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_are_accepted() {
        for name in ["main.rs", ".env", "my notes", "..hidden", "ünïcode"] {
            assert_eq!(check_entry_name(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn empty_separator_and_reserved_names_are_refused() {
        assert_eq!(check_entry_name(""), Err(EntryNameProblem::Empty));
        assert_eq!(check_entry_name("   "), Err(EntryNameProblem::Empty));
        for name in ["a/b", "a\\b", "nul\0"] {
            assert_eq!(
                check_entry_name(name),
                Err(EntryNameProblem::InvalidCharacter),
                "{name}"
            );
        }
        assert_eq!(check_entry_name("."), Err(EntryNameProblem::Reserved));
        assert_eq!(check_entry_name(".."), Err(EntryNameProblem::Reserved));
    }

    #[test]
    fn names_and_parents_split_at_the_last_slash() {
        assert_eq!(entry_name("src/ui/app.rs"), "app.rs");
        assert_eq!(entry_name("README.md"), "README.md");
        assert_eq!(parent_folder("src/ui/app.rs"), "src/ui");
        assert_eq!(parent_folder("README.md"), "");
        assert_eq!(join_entry("", "a.txt"), "a.txt");
        assert_eq!(join_entry("src", "a.txt"), "src/a.txt");
    }

    #[test]
    fn inside_means_the_folder_or_below_it() {
        assert!(is_same_or_inside("src", "src"));
        assert!(is_same_or_inside("src/a/b.rs", "src"));
        assert!(!is_same_or_inside("srcs/b.rs", "src"));
        assert!(!is_same_or_inside("src", "src/a"));
    }

    #[test]
    fn case_only_differences_are_detected() {
        assert!(same_name_ignoring_case("Readme.md", "README.md"));
        assert!(!same_name_ignoring_case("Readme.md", "Readme.txt"));
    }

    #[test]
    fn copy_names_keep_the_extension_last() {
        assert_eq!(copy_name("notes.txt", false, 1), "notes copy.txt");
        assert_eq!(copy_name("notes.txt", false, 2), "notes copy 2.txt");
        assert_eq!(copy_name("archive.tar.gz", false, 1), "archive.tar copy.gz");
        assert_eq!(copy_name(".env", false, 1), ".env copy");
        assert_eq!(copy_name("Makefile", false, 3), "Makefile copy 3");
        assert_eq!(copy_name("src.d", true, 1), "src.d copy");
    }

    #[test]
    fn copy_destination_takes_the_first_free_name() {
        let taken = ["docs/a.txt", "docs/a copy.txt"];
        assert_eq!(
            copy_destination("src/a.txt", false, "docs", |path| taken.contains(&path)),
            "docs/a copy 2.txt"
        );
        assert_eq!(
            copy_destination("src/b.txt", false, "docs", |path| taken.contains(&path)),
            "docs/b.txt"
        );
        assert_eq!(
            copy_destination("lib", true, "", |path| path == "lib"),
            "lib copy"
        );
    }
}
