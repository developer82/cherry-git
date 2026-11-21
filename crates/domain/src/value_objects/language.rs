//! The [`Language`] value object.

/// Direction in which a language's text and layout flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDirection {
    /// Text flows from left to right (e.g. English).
    LeftToRight,
    /// Text flows from right to left (e.g. Hebrew); layouts are mirrored.
    RightToLeft,
}

/// The language the user interface is displayed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// English (United States). The default and source language.
    #[default]
    EnglishUs,
    /// Hebrew, written right to left.
    Hebrew,
}

impl Language {
    /// Every supported language, default first.
    pub const ALL: [Self; 2] = [Self::EnglishUs, Self::Hebrew];

    /// BCP 47 language tag identifying this language.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::EnglishUs => "en-US",
            Self::Hebrew => "he",
        }
    }

    /// The language identified by the BCP 47 tag `code`, if supported.
    /// Matching ignores ASCII case.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code().eq_ignore_ascii_case(code))
    }

    /// Direction in which this language is written.
    #[must_use]
    pub fn direction(self) -> TextDirection {
        match self {
            Self::EnglishUs => TextDirection::LeftToRight,
            Self::Hebrew => TextDirection::RightToLeft,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_english_us() {
        assert_eq!(Language::default(), Language::EnglishUs);
        assert_eq!(Language::ALL[0], Language::default());
    }

    #[test]
    fn codes_round_trip() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
    }

    #[test]
    fn codes_match_ignoring_case() {
        assert_eq!(Language::from_code("EN-us"), Some(Language::EnglishUs));
        assert_eq!(Language::from_code("HE"), Some(Language::Hebrew));
    }

    #[test]
    fn unknown_or_empty_codes_are_not_supported() {
        assert_eq!(Language::from_code("fr"), None);
        assert_eq!(Language::from_code(""), None);
    }

    #[test]
    fn only_hebrew_is_right_to_left() {
        assert_eq!(Language::EnglishUs.direction(), TextDirection::LeftToRight);
        assert_eq!(Language::Hebrew.direction(), TextDirection::RightToLeft);
    }
}
