//! Validated names for new local branches.

use std::fmt;

/// Why a text cannot be used as a branch name (the rules of
/// `git check-ref-format --branch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchNameError {
    /// The name is empty.
    Empty,
    /// The name contains a space, a control character, or one of
    /// `~ ^ : ? * [ \`.
    InvalidCharacter,
    /// The name starts with `-` (git would read it as an option).
    StartsWithDash,
    /// The name contains `..`, `@{`, or `//`, or is `@`.
    InvalidSequence,
    /// The name, or one of its `/`-separated parts, starts with `.` or ends
    /// with `.lock`; or the name ends with `/` or `.`.
    InvalidComponent,
}

impl fmt::Display for BranchNameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "branch name is empty",
            Self::InvalidCharacter => "branch name contains a character git does not allow",
            Self::StartsWithDash => "branch name starts with '-'",
            Self::InvalidSequence => "branch name contains '..', '@{' or '//'",
            Self::InvalidComponent => "branch name has a part git does not allow",
        })
    }
}

impl std::error::Error for BranchNameError {}

/// A branch name git accepts, e.g. `feature/login`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BranchName(String);

impl BranchName {
    /// Checks `text` (surrounding whitespace is not trimmed: a space is
    /// never valid).
    ///
    /// # Errors
    ///
    /// The first rule `text` breaks.
    pub fn parse(text: &str) -> Result<Self, BranchNameError> {
        if text.is_empty() {
            return Err(BranchNameError::Empty);
        }
        if text
            .chars()
            .any(|c| c.is_ascii_control() || c == ' ' || "~^:?*[\\".contains(c))
        {
            return Err(BranchNameError::InvalidCharacter);
        }
        if text.starts_with('-') {
            return Err(BranchNameError::StartsWithDash);
        }
        if text == "@" || text.contains("..") || text.contains("@{") || text.contains("//") {
            return Err(BranchNameError::InvalidSequence);
        }
        if text.ends_with('/')
            || text.ends_with('.')
            || text
                .split('/')
                .any(|part| part.starts_with('.') || part.ends_with(".lock"))
        {
            return Err(BranchNameError::InvalidComponent);
        }
        Ok(Self(text.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BranchName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        for name in [
            "main",
            "feature/login",
            "fix-42",
            "release/2.4",
            "a.b",
            "über",
        ] {
            assert_eq!(BranchName::parse(name).unwrap().as_str(), name);
        }
        assert_eq!(BranchName::parse("x/y").unwrap().to_string(), "x/y");
    }

    #[test]
    fn rejects_names_git_refuses() {
        let cases = [
            ("", BranchNameError::Empty),
            ("a b", BranchNameError::InvalidCharacter),
            ("a~1", BranchNameError::InvalidCharacter),
            ("a^", BranchNameError::InvalidCharacter),
            ("a:b", BranchNameError::InvalidCharacter),
            ("a?", BranchNameError::InvalidCharacter),
            ("a*", BranchNameError::InvalidCharacter),
            ("a[b", BranchNameError::InvalidCharacter),
            ("a\\b", BranchNameError::InvalidCharacter),
            ("a\tb", BranchNameError::InvalidCharacter),
            ("-x", BranchNameError::StartsWithDash),
            ("@", BranchNameError::InvalidSequence),
            ("a..b", BranchNameError::InvalidSequence),
            ("a@{1}", BranchNameError::InvalidSequence),
            ("a//b", BranchNameError::InvalidSequence),
            ("a/", BranchNameError::InvalidComponent),
            ("a.", BranchNameError::InvalidComponent),
            (".a", BranchNameError::InvalidComponent),
            ("a/.b", BranchNameError::InvalidComponent),
            ("a.lock", BranchNameError::InvalidComponent),
            ("a.lock/b", BranchNameError::InvalidComponent),
        ];
        for (name, error) in cases {
            assert_eq!(BranchName::parse(name), Err(error), "{name:?}");
            assert!(!error.to_string().is_empty());
        }
    }
}
