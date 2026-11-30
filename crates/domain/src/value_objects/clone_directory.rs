//! The folder a repository is cloned into.

use std::fmt;

/// Characters no folder name may contain on any supported system (path
/// separators, and the characters Windows reserves).
const FORBIDDEN_CHARACTERS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// Why a text cannot name the folder a repository is cloned into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneDirectoryNameError {
    /// The name is empty.
    Empty,
    /// The name contains a path separator, a character Windows does not
    /// allow (`: * ? " < > |`), or a control character.
    InvalidCharacter,
    /// The name is `.` or `..`, starts or ends with a space, or ends with a
    /// dot (Windows drops trailing dots and spaces).
    InvalidForm,
}

impl fmt::Display for CloneDirectoryNameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "folder name is empty",
            Self::InvalidCharacter => "folder name contains a character that is not allowed",
            Self::InvalidForm => "folder name is not a usable folder name",
        })
    }
}

impl std::error::Error for CloneDirectoryNameError {}

/// The name of a single new folder (not a path) to clone a repository into,
/// valid on every supported operating system.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CloneDirectoryName(String);

impl CloneDirectoryName {
    /// Checks `text` as is (surrounding spaces are not trimmed: they are
    /// an error).
    ///
    /// # Errors
    ///
    /// The first rule `text` breaks.
    pub fn parse(text: &str) -> Result<Self, CloneDirectoryNameError> {
        if text.is_empty() {
            return Err(CloneDirectoryNameError::Empty);
        }
        if text
            .chars()
            .any(|c| c.is_control() || FORBIDDEN_CHARACTERS.contains(&c))
        {
            return Err(CloneDirectoryNameError::InvalidCharacter);
        }
        if text == "."
            || text == ".."
            || text.starts_with(char::is_whitespace)
            || text.ends_with(char::is_whitespace)
            || text.ends_with('.')
        {
            return Err(CloneDirectoryNameError::InvalidForm);
        }
        Ok(Self(text.to_owned()))
    }

    /// The folder name git would choose for a clone of `url`: the last part
    /// of its path without a `.git` suffix (`repo` for
    /// `https://host/user/repo.git` or `git@host:user/repo.git`). `None`
    /// when that part is not a usable folder name.
    #[must_use]
    pub fn from_url(url: &str) -> Option<Self> {
        let trimmed = url
            .trim()
            .trim_end_matches(['/', '\\'])
            .trim_end_matches("/.git")
            .trim_end_matches(['/', '\\']);
        let last = trimmed.rsplit(['/', '\\', ':']).next().unwrap_or(trimmed);
        let name = last.strip_suffix(".git").unwrap_or(last);
        Self::parse(name).ok()
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CloneDirectoryName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_are_accepted() {
        for name in ["repo", "my repo", "cherry-git", ".config", "a.b"] {
            let parsed = CloneDirectoryName::parse(name).unwrap();
            assert_eq!(parsed.as_str(), name);
            assert_eq!(parsed.to_string(), name);
        }
    }

    #[test]
    fn empty_names_are_rejected() {
        assert_eq!(
            CloneDirectoryName::parse(""),
            Err(CloneDirectoryNameError::Empty)
        );
    }

    #[test]
    fn separators_reserved_and_control_characters_are_rejected() {
        for name in ["a/b", "a\\b", "c:", "a*", "a?", "a\"", "<a>", "a|b", "a\tb"] {
            assert_eq!(
                CloneDirectoryName::parse(name),
                Err(CloneDirectoryNameError::InvalidCharacter),
                "{name}"
            );
        }
    }

    #[test]
    fn dot_names_and_surrounding_spaces_are_rejected() {
        for name in [".", "..", " repo", "repo ", "repo."] {
            assert_eq!(
                CloneDirectoryName::parse(name),
                Err(CloneDirectoryNameError::InvalidForm),
                "{name}"
            );
        }
    }

    #[test]
    fn errors_describe_themselves() {
        assert_eq!(
            CloneDirectoryNameError::Empty.to_string(),
            "folder name is empty"
        );
        assert!(
            CloneDirectoryNameError::InvalidCharacter
                .to_string()
                .contains("character")
        );
        assert!(
            CloneDirectoryNameError::InvalidForm
                .to_string()
                .contains("usable")
        );
    }

    #[test]
    fn names_come_from_the_last_part_of_a_url() {
        for (url, expected) in [
            ("https://example.com/user/repo.git", "repo"),
            ("https://example.com/user/repo", "repo"),
            ("https://example.com/user/repo/", "repo"),
            ("https://example.com/user/repo/.git", "repo"),
            ("  git@github.com:user/tool.git  ", "tool"),
            ("git@host:tool.git", "tool"),
            ("ssh://git@host:22/team/app.git", "app"),
            ("/srv/git/project.git", "project"),
            ("C:\\repos\\local", "local"),
            ("file:///srv/git/shared", "shared"),
        ] {
            assert_eq!(
                CloneDirectoryName::from_url(url).map(|name| name.0),
                Some(expected.to_owned()),
                "{url}"
            );
        }
    }

    #[test]
    fn urls_without_a_usable_name_give_none() {
        for url in ["", "   ", "https://", "/", ".git", "host:"] {
            assert_eq!(CloneDirectoryName::from_url(url), None, "{url}");
        }
    }
}
