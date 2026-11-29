//! Commit bookmarks: named shortcuts to commits the user wants to find
//! again, kept by the app per repository (not stored in git).

use std::fmt;

/// Longest bookmark name, in characters.
pub const MAX_BOOKMARK_NAME_CHARS: usize = 100;

/// Why a text cannot be a bookmark name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkNameProblem {
    /// The name is empty or only whitespace.
    Empty,
    /// The name has a control character.
    InvalidCharacter,
    /// The name is longer than [`MAX_BOOKMARK_NAME_CHARS`].
    TooLong,
}

impl fmt::Display for BookmarkNameProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "bookmark name is empty",
            Self::InvalidCharacter => "bookmark name contains a control character",
            Self::TooLong => "bookmark name is too long",
        })
    }
}

impl std::error::Error for BookmarkNameProblem {}

/// Trims `text` and checks it as a bookmark name.
///
/// # Errors
///
/// The first rule the trimmed text breaks.
pub fn bookmark_name(text: &str) -> Result<String, BookmarkNameProblem> {
    let name = text.trim();
    if name.is_empty() {
        return Err(BookmarkNameProblem::Empty);
    }
    if name.chars().any(char::is_control) {
        return Err(BookmarkNameProblem::InvalidCharacter);
    }
    if name.chars().count() > MAX_BOOKMARK_NAME_CHARS {
        return Err(BookmarkNameProblem::TooLong);
    }
    Ok(name.to_owned())
}

/// One bookmarked commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// What the user called it.
    pub name: String,
    /// Full commit id.
    pub commit_id: String,
}

/// A repository's bookmarks, in the order they were added. A commit has
/// at most one bookmark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bookmarks {
    entries: Vec<Bookmark>,
}

impl Bookmarks {
    /// Bookmarks read back from storage. Entries with an invalid name or
    /// an empty commit id are dropped, and a later bookmark of the same
    /// commit replaces an earlier one.
    #[must_use]
    pub fn from_entries(entries: impl IntoIterator<Item = Bookmark>) -> Self {
        let mut bookmarks = Self::default();
        for entry in entries {
            // Invalid stored entries are skipped, not fatal.
            let _ = bookmarks.set(&entry.name, &entry.commit_id);
        }
        bookmarks
    }

    /// Bookmarks `commit_id` as `name` (trimmed). A commit already
    /// bookmarked keeps its place and takes the new name.
    ///
    /// # Errors
    ///
    /// When `name` is not a valid bookmark name, or `commit_id` is empty.
    pub fn set(&mut self, name: &str, commit_id: &str) -> Result<(), BookmarkNameProblem> {
        let name = bookmark_name(name)?;
        let commit_id = commit_id.trim();
        if commit_id.is_empty() {
            return Err(BookmarkNameProblem::Empty);
        }
        match self
            .entries
            .iter_mut()
            .find(|entry| entry.commit_id == commit_id)
        {
            Some(existing) => existing.name = name,
            None => self.entries.push(Bookmark {
                name,
                commit_id: commit_id.to_owned(),
            }),
        }
        Ok(())
    }

    /// Removes the bookmark of `commit_id`. Returns whether there was one.
    pub fn remove(&mut self, commit_id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.commit_id != commit_id);
        self.entries.len() != before
    }

    /// The bookmark of `commit_id`, if any.
    #[must_use]
    pub fn get(&self, commit_id: &str) -> Option<&Bookmark> {
        self.entries
            .iter()
            .find(|entry| entry.commit_id == commit_id)
    }

    /// Every bookmark, oldest first.
    #[must_use]
    pub fn entries(&self) -> &[Bookmark] {
        &self.entries
    }

    /// Whether there are no bookmarks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(name: &str, id: &str) -> Bookmark {
        Bookmark {
            name: name.to_owned(),
            commit_id: id.to_owned(),
        }
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(bookmark_name("  Release  "), Ok("Release".to_owned()));
        assert_eq!(bookmark_name("   "), Err(BookmarkNameProblem::Empty));
        assert_eq!(
            bookmark_name("a\tb"),
            Err(BookmarkNameProblem::InvalidCharacter)
        );
        let long = "x".repeat(MAX_BOOKMARK_NAME_CHARS + 1);
        assert_eq!(bookmark_name(&long), Err(BookmarkNameProblem::TooLong));
        let longest = "é".repeat(MAX_BOOKMARK_NAME_CHARS);
        assert_eq!(bookmark_name(&longest), Ok(longest.clone()));
        assert_eq!(
            BookmarkNameProblem::TooLong.to_string(),
            "bookmark name is too long"
        );
    }

    #[test]
    fn setting_a_bookmarked_commit_renames_it_in_place() {
        let mut bookmarks = Bookmarks::default();
        assert!(bookmarks.is_empty());
        bookmarks.set("First", "aaa").unwrap();
        bookmarks.set("Second", "bbb").unwrap();
        bookmarks.set(" Renamed ", "aaa").unwrap();
        assert_eq!(
            bookmarks.entries(),
            &[bookmark("Renamed", "aaa"), bookmark("Second", "bbb")]
        );
        assert_eq!(bookmarks.get("bbb"), Some(&bookmark("Second", "bbb")));
        assert_eq!(bookmarks.get("ccc"), None);
    }

    #[test]
    fn invalid_bookmarks_are_refused() {
        let mut bookmarks = Bookmarks::default();
        assert_eq!(bookmarks.set("", "aaa"), Err(BookmarkNameProblem::Empty));
        assert_eq!(bookmarks.set("Name", " "), Err(BookmarkNameProblem::Empty));
        assert!(bookmarks.is_empty());
    }

    #[test]
    fn removing_reports_whether_anything_was_removed() {
        let mut bookmarks = Bookmarks::from_entries([bookmark("A", "aaa")]);
        assert!(bookmarks.remove("aaa"));
        assert!(!bookmarks.remove("aaa"));
        assert!(bookmarks.is_empty());
    }

    #[test]
    fn stored_entries_are_cleaned_up() {
        let bookmarks = Bookmarks::from_entries([
            bookmark("A", "aaa"),
            bookmark("", "bbb"),
            bookmark("B", ""),
            bookmark("A2", "aaa"),
        ]);
        assert_eq!(bookmarks.entries(), &[bookmark("A2", "aaa")]);
    }
}
