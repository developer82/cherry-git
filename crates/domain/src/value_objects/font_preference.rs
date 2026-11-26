//! The user's choice of user interface font.

use std::fmt;

/// Longest font family name accepted, in characters.
pub const MAX_FONT_FAMILY_CHARS: usize = 256;

/// Why a text cannot be used as a font family name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFamilyNameError {
    /// The name is empty or only whitespace.
    Empty,
    /// The name is longer than [`MAX_FONT_FAMILY_CHARS`].
    TooLong,
    /// The name contains a control character.
    ControlCharacter,
}

impl fmt::Display for FontFamilyNameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "font family name is empty",
            Self::TooLong => "font family name is too long",
            Self::ControlCharacter => "font family name contains a control character",
        })
    }
}

impl std::error::Error for FontFamilyNameError {}

/// A font family name, e.g. `JetBrains Mono`: trimmed, not empty, at most
/// [`MAX_FONT_FAMILY_CHARS`] characters, and free of control characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontFamilyName(String);

impl FontFamilyName {
    /// Checks `text` after trimming surrounding whitespace.
    ///
    /// # Errors
    ///
    /// The first rule the trimmed `text` breaks.
    pub fn parse(text: &str) -> Result<Self, FontFamilyNameError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(FontFamilyNameError::Empty);
        }
        if trimmed.chars().count() > MAX_FONT_FAMILY_CHARS {
            return Err(FontFamilyNameError::TooLong);
        }
        if trimmed.chars().any(char::is_control) {
            return Err(FontFamilyNameError::ControlCharacter);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FontFamilyName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Which font the user interface is displayed in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum FontPreference {
    /// The system's interface font (for example SF Pro on macOS or Segoe
    /// UI on Windows).
    #[default]
    Default,
    /// A font family the user picked.
    Family(FontFamilyName),
}

impl FontPreference {
    /// The picked family, or `None` for the platform default.
    #[must_use]
    pub fn family(&self) -> Option<&FontFamilyName> {
        match self {
            Self::Default => None,
            Self::Family(name) => Some(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_trims_surrounding_whitespace() {
        let name = FontFamilyName::parse("  JetBrains Mono \t").unwrap();
        assert_eq!(name.as_str(), "JetBrains Mono");
        assert_eq!(name.to_string(), "JetBrains Mono");
    }

    #[test]
    fn parse_rejects_empty_and_blank_names() {
        assert_eq!(FontFamilyName::parse(""), Err(FontFamilyNameError::Empty));
        assert_eq!(
            FontFamilyName::parse("   "),
            Err(FontFamilyNameError::Empty)
        );
    }

    #[test]
    fn parse_accepts_the_longest_name_and_rejects_longer_ones() {
        let longest = "a".repeat(MAX_FONT_FAMILY_CHARS);
        assert!(FontFamilyName::parse(&longest).is_ok());
        let longer = "a".repeat(MAX_FONT_FAMILY_CHARS + 1);
        assert_eq!(
            FontFamilyName::parse(&longer),
            Err(FontFamilyNameError::TooLong)
        );
    }

    #[test]
    fn parse_counts_characters_not_bytes() {
        let longest = "字".repeat(MAX_FONT_FAMILY_CHARS);
        assert!(FontFamilyName::parse(&longest).is_ok());
    }

    #[test]
    fn parse_rejects_control_characters() {
        assert_eq!(
            FontFamilyName::parse("Mono\nspace"),
            Err(FontFamilyNameError::ControlCharacter)
        );
        assert_eq!(
            FontFamilyName::parse("Mono\u{7}"),
            Err(FontFamilyNameError::ControlCharacter)
        );
    }

    #[test]
    fn errors_describe_the_rule() {
        assert_eq!(
            FontFamilyNameError::Empty.to_string(),
            "font family name is empty"
        );
        assert_eq!(
            FontFamilyNameError::TooLong.to_string(),
            "font family name is too long"
        );
        assert_eq!(
            FontFamilyNameError::ControlCharacter.to_string(),
            "font family name contains a control character"
        );
    }

    #[test]
    fn default_preference_has_no_family() {
        assert_eq!(FontPreference::default(), FontPreference::Default);
        assert_eq!(FontPreference::default().family(), None);
    }

    #[test]
    fn family_preference_exposes_its_family() {
        let name = FontFamilyName::parse("Fira Code").unwrap();
        let preference = FontPreference::Family(name.clone());
        assert_eq!(preference.family(), Some(&name));
    }
}
