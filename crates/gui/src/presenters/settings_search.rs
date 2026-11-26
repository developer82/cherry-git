//! Matching for the settings dialog's search.
//!
//! A setting matches when every word of the query appears somewhere in its
//! searchable text (category, section, title, caption, and option names),
//! ignoring case. Words may appear in any order and may be parts of longer
//! words, so "photo" finds "Show author photos" and typing is incremental.

/// Whether `query` filters the settings: it has text other than whitespace.
#[must_use]
pub fn is_search_active(query: &str) -> bool {
    !query.trim().is_empty()
}

/// Whether a setting described by `text` matches `query`.
///
/// An empty or whitespace-only query matches every setting.
#[must_use]
pub fn matches_query(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str =
        "General\nAPPEARANCE\nTheme\nSystem follows your OS appearance.\nSystem\nLight\nDark";

    #[test]
    fn empty_or_blank_query_is_not_a_search_and_matches_everything() {
        for query in ["", " ", "\t \n"] {
            assert!(!is_search_active(query), "{query:?}");
            assert!(matches_query(query, THEME), "{query:?}");
        }
        assert!(matches_query("", ""));
    }

    #[test]
    fn text_is_a_search() {
        assert!(is_search_active("dark"));
        assert!(is_search_active("  dark "));
    }

    #[test]
    fn matching_ignores_case() {
        assert!(matches_query("THEME", THEME));
        assert!(matches_query("appearance", THEME));
        assert!(matches_query("dArK", THEME));
    }

    #[test]
    fn words_match_parts_of_longer_words() {
        assert!(matches_query("appear", THEME));
        assert!(matches_query("th", THEME));
    }

    #[test]
    fn every_word_must_match_in_any_order() {
        assert!(matches_query("dark theme", THEME));
        assert!(matches_query("theme dark", THEME));
        assert!(matches_query("  dark   theme  ", THEME));
        assert!(!matches_query("dark terminal", THEME));
    }

    #[test]
    fn unrelated_query_does_not_match() {
        assert!(!matches_query("photos", THEME));
        assert!(!matches_query("photos", ""));
    }

    #[test]
    fn non_latin_scripts_match() {
        assert!(matches_query("тема", "Общие\nТема\nСистемная"));
        assert!(matches_query("ТЕМА", "Общие\nтема"));
        assert!(matches_query("ערכת", "כללי\nערכת נושא"));
        assert!(matches_query("语言", "通用\n界面语言"));
        assert!(matches_query("भाषा", "सामान्य\nभाषा"));
        assert!(!matches_query("тема", "Язык"));
    }
}
