//! The [`Greeting`] value object.

use std::fmt;

use crate::errors::DomainError;

/// A greeting shown to the user.
///
/// Invariant: the text is non-empty after trimming surrounding whitespace,
/// and is stored trimmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting(String);

impl Greeting {
    /// Creates a greeting, trimming surrounding whitespace.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::EmptyGreeting`] if the text is empty or only
    /// whitespace.
    pub fn new(text: impl AsRef<str>) -> Result<Self, DomainError> {
        let trimmed = text.as_ref().trim();
        if trimmed.is_empty() {
            return Err(DomainError::EmptyGreeting);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Returns the greeting text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Greeting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_non_empty_text() {
        let greeting = Greeting::new("Hello World!").unwrap();
        assert_eq!(greeting.as_str(), "Hello World!");
    }

    #[test]
    fn trims_surrounding_whitespace() {
        let greeting = Greeting::new("  Hello World!\n").unwrap();
        assert_eq!(greeting.as_str(), "Hello World!");
    }

    #[test]
    fn rejects_empty_text() {
        assert_eq!(Greeting::new(""), Err(DomainError::EmptyGreeting));
    }

    #[test]
    fn rejects_whitespace_only_text() {
        assert_eq!(Greeting::new(" \t\n "), Err(DomainError::EmptyGreeting));
    }

    #[test]
    fn displays_as_its_text() {
        let greeting = Greeting::new("Hi").unwrap();
        assert_eq!(greeting.to_string(), "Hi");
    }

    #[test]
    fn error_has_readable_message() {
        assert_eq!(
            DomainError::EmptyGreeting.to_string(),
            "greeting text must not be empty"
        );
    }
}
