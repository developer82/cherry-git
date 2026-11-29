//! Validated names for new tags.

use std::fmt;

use crate::value_objects::branch_name::{BranchName, BranchNameError};

/// A tag name git accepts, e.g. `v1.2.0`.
///
/// Tags live under `refs/tags/`, so they follow the same
/// `git check-ref-format` rules as branch names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TagName(String);

impl TagName {
    /// Checks `text` with the branch name rules (whitespace is not
    /// trimmed: a space is never valid).
    ///
    /// # Errors
    ///
    /// The first rule `text` breaks.
    pub fn parse(text: &str) -> Result<Self, BranchNameError> {
        BranchName::parse(text).map(|name| Self(name.as_str().to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TagName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_version_names() {
        for name in ["v1.2.0", "release/2026.1", "nightly-42"] {
            let tag = TagName::parse(name).unwrap();
            assert_eq!(tag.as_str(), name);
            assert_eq!(tag.to_string(), name);
        }
    }

    #[test]
    fn rejects_names_git_refuses() {
        assert_eq!(TagName::parse(""), Err(BranchNameError::Empty));
        assert_eq!(
            TagName::parse("v 1"),
            Err(BranchNameError::InvalidCharacter)
        );
        assert_eq!(TagName::parse("-v1"), Err(BranchNameError::StartsWithDash));
        assert_eq!(
            TagName::parse("v1..2"),
            Err(BranchNameError::InvalidSequence)
        );
        assert_eq!(
            TagName::parse("v1."),
            Err(BranchNameError::InvalidComponent)
        );
    }
}
