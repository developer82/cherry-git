//! Choosing the platform's default font among the installed ones.

use std::collections::BTreeSet;

/// The first of `candidates` (in order of preference) that is among the
/// `installed` font families, compared without regard to case. Returns the
/// installed family's own spelling; `None` when no candidate is installed.
#[must_use]
pub fn choose_default_font<'a>(
    candidates: &[String],
    installed: &'a BTreeSet<String>,
) -> Option<&'a str> {
    candidates.iter().find_map(|candidate| {
        installed
            .iter()
            .find(|family| family.to_lowercase() == candidate.to_lowercase())
            .map(String::as_str)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn installed(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn picks_the_first_candidate_when_installed() {
        let fonts = installed(&["Arial", "Menlo", "Monaco"]);
        assert_eq!(
            choose_default_font(&strings(&["Monaco", "Menlo"]), &fonts),
            Some("Monaco")
        );
    }

    #[test]
    fn falls_back_to_a_later_candidate() {
        let fonts = installed(&["Arial", "Courier New"]);
        assert_eq!(
            choose_default_font(&strings(&["Consolas", "Courier New"]), &fonts),
            Some("Courier New")
        );
    }

    #[test]
    fn returns_none_when_no_candidate_is_installed() {
        let fonts = installed(&["Arial"]);
        assert_eq!(
            choose_default_font(&strings(&["Consolas", "Courier New"]), &fonts),
            None
        );
        assert_eq!(choose_default_font(&[], &fonts), None);
    }

    #[test]
    fn matches_without_regard_to_case_and_keeps_the_installed_spelling() {
        let fonts = installed(&["DejaVu Sans Mono"]);
        assert_eq!(
            choose_default_font(&strings(&["dejavu sans MONO"]), &fonts),
            Some("DejaVu Sans Mono")
        );
    }
}
