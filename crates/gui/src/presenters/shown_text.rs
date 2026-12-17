//! How much of a line of code the app's own code views show.
//!
//! Laying out text costs time in proportion to its length, on the UI
//! thread. Minified files have lines of hundreds of thousands of
//! characters, which nobody reads there, so only the start of such a line
//! is shown. Widths are counted in columns, so a view knows how far it
//! scrolls sideways without laying out every line.

use std::borrow::Cow;

use crate::presenters::edit_window::TAB_COLUMNS;
use crate::view_models::DiffLine;

/// Most characters of a line that are shown.
pub const MAX_SHOWN_CHARS: usize = 2_000;

/// `text`, or its first [`MAX_SHOWN_CHARS`] characters and "…" when it is
/// longer.
#[must_use]
pub fn shown_text(text: &str) -> Cow<'_, str> {
    match text.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((end, _)) => Cow::Owned(format!("{}…", &text[..end])),
        None => Cow::Borrowed(text),
    }
}

/// Columns the widest of `lines` takes as shown.
#[must_use]
pub fn diff_columns(lines: &[DiffLine]) -> usize {
    lines
        .iter()
        .map(|line| shown_text(&line.text).chars().map(char_columns).sum())
        .max()
        .unwrap_or_default()
}

/// Columns `character` takes at most. Characters from Hangul on may be as
/// wide as two Latin ones (East Asian scripts, emoji).
fn char_columns(character: char) -> usize {
    match character {
        '\t' => TAB_COLUMNS,
        '…' => 1,
        '\u{1100}'.. => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::DiffLineKind;

    fn line(text: &str) -> DiffLine {
        DiffLine {
            kind: DiffLineKind::Context,
            old_line: None,
            new_line: None,
            text: text.to_owned(),
            trailing_whitespace: false,
        }
    }

    #[test]
    fn lines_up_to_the_limit_are_shown_whole() {
        assert_eq!(shown_text(""), "");
        let longest = "é".repeat(MAX_SHOWN_CHARS);
        assert_eq!(shown_text(&longest), longest);
    }

    #[test]
    fn longer_lines_are_cut_between_characters() {
        let text = "é".repeat(MAX_SHOWN_CHARS + 1);
        let shown = shown_text(&text);
        assert_eq!(shown.chars().count(), MAX_SHOWN_CHARS + 1);
        assert!(shown.ends_with("é…"));
    }

    #[test]
    fn columns_are_those_of_the_widest_shown_line() {
        assert_eq!(diff_columns(&[]), 0);
        assert_eq!(diff_columns(&[line("ab"), line("abcd"), line("")]), 4);
        assert_eq!(diff_columns(&[line("\tx")]), TAB_COLUMNS + 1);
        assert_eq!(diff_columns(&[line("漢字")]), 4);
        let minified = line(&"x".repeat(1_000_000));
        assert_eq!(diff_columns(&[minified]), MAX_SHOWN_CHARS + 1);
    }
}
