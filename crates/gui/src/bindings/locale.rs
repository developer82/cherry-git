//! Interface language ⇄ Slint translations and layout direction.

use cherry_git_domain::{Language, TextDirection};
use slint::ComponentHandle;

use crate::ui::{Locale, MainWindow};

/// Translation bundled into the UI for `language`, as named by its folder
/// under `crates/gui/translations`. English (US) is the source language of
/// the `@tr` strings, selected with an empty name.
fn bundled_translation(language: Language) -> &'static str {
    match language {
        Language::EnglishUs => "",
        Language::Hebrew => "he",
    }
}

/// Shows the window in `language`: selects its bundled translation (every
/// `@tr` string updates live) and lays the interface out in the language's
/// direction. Must be called on the Slint event loop thread, after the
/// window was created.
///
/// If the translation cannot be selected, the interface falls back to
/// English (US) and a warning is logged.
pub(crate) fn apply_language(window: &MainWindow, language: Language) {
    let applied = match slint::select_bundled_translation(bundled_translation(language)) {
        Ok(()) => language,
        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                language = language.code(),
                "could not select translation; using English (US)"
            );
            if let Err(error) = slint::select_bundled_translation("") {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not select default translation"
                );
            }
            Language::EnglishUs
        }
    };
    window
        .global::<Locale>()
        .set_rtl(applied.direction() == TextDirection::RightToLeft);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_uses_the_source_strings() {
        assert_eq!(bundled_translation(Language::EnglishUs), "");
    }

    #[test]
    fn every_other_language_names_a_bundled_translation_folder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("translations");
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::EnglishUs)
        {
            let po = root
                .join(bundled_translation(language))
                .join("LC_MESSAGES")
                .join(concat!(env!("CARGO_PKG_NAME"), ".po"));
            assert!(po.is_file(), "missing translation {}", po.display());
        }
    }

    /// One gettext catalog entry: context and message id, plus every
    /// translation (`msgstr` or `msgstr[n]`).
    #[derive(Debug)]
    struct Entry {
        key: (String, String),
        translations: Vec<String>,
    }

    /// Value of a quoted gettext field line such as `msgid "Text"`.
    fn quoted(line: &str) -> String {
        let start = line.find('"').map_or(line.len(), |index| index + 1);
        let end = line.rfind('"').unwrap_or(line.len()).max(start);
        line[start..end].to_owned()
    }

    /// Parses the entries of a `.po`/`.pot` catalog, skipping its header.
    /// Only single-line fields are used in this project's catalogs.
    fn entries(catalog: &str) -> Vec<Entry> {
        catalog
            .split("\n\n")
            .filter_map(|block| {
                let mut context = String::new();
                let mut id = None;
                let mut translations = Vec::new();
                for line in block.lines() {
                    if line.starts_with("msgctxt ") {
                        context = quoted(line);
                    } else if line.starts_with("msgid ") {
                        id = Some(quoted(line));
                    } else if line.starts_with("msgstr") {
                        translations.push(quoted(line));
                    }
                }
                id.filter(|id| !id.is_empty()).map(|id| Entry {
                    key: (context, id),
                    translations,
                })
            })
            .collect()
    }

    const TEMPLATE: &str = include_str!("../../translations/cherry-git-gui.pot");
    const HEBREW: &str = include_str!("../../translations/he/LC_MESSAGES/cherry-git-gui.po");

    #[test]
    fn hebrew_translates_every_template_string() {
        let template: std::collections::BTreeSet<_> = entries(TEMPLATE)
            .into_iter()
            .map(|entry| entry.key)
            .collect();
        let hebrew = entries(HEBREW);
        let translated: std::collections::BTreeSet<_> =
            hebrew.iter().map(|entry| entry.key.clone()).collect();
        assert!(!template.is_empty());
        assert_eq!(
            template.difference(&translated).collect::<Vec<_>>(),
            Vec::<&(String, String)>::new(),
            "untranslated strings; regenerate the template and update the Hebrew catalog"
        );
        assert_eq!(
            translated.difference(&template).collect::<Vec<_>>(),
            Vec::<&(String, String)>::new(),
            "obsolete Hebrew strings"
        );
        for entry in &hebrew {
            assert!(
                !entry.translations.is_empty()
                    && entry.translations.iter().all(|text| !text.is_empty()),
                "empty translation for {:?}",
                entry.key
            );
        }
    }

    #[test]
    fn hebrew_catalog_declares_its_language_and_plural_forms() {
        assert!(HEBREW.contains("\"Language: he\\n\""));
        assert!(HEBREW.contains("\"Plural-Forms: nplurals=2; plural=(n != 1);\\n\""));
    }

    #[test]
    fn catalog_parser_reads_context_id_and_plural_translations() {
        let parsed = entries(
            "msgid \"\"\nmsgstr \"header\"\n\nmsgctxt \"C\"\nmsgid \"{n} a\"\nmsgid_plural \"{n} b\"\nmsgstr[0] \"x\"\nmsgstr[1] \"y\"\n",
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].key, ("C".to_owned(), "{n} a".to_owned()));
        assert_eq!(parsed[0].translations, ["x", "y"]);
    }
}
