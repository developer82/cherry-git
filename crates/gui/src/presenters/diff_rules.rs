//! Applies the repository's EditorConfig rules to the shown diff: tabs are
//! expanded to the tab width, and whitespace, line-ending, final-newline,
//! and charset problems in the change are flagged.

use cherry_git_domain::{
    Charset, DiffLine as DomainDiffLine, DiffLineKind, EditorRules, EndOfLine,
};

use crate::view_models::{CommitDetailViewModel, DiffEditorNotes};

/// Byte-order mark at the start of a UTF-8 file.
const BOM: char = '\u{feff}';

/// Expands tabs in `text` to the next multiple of `width` columns.
#[must_use]
pub fn expand_tabs(text: &str, width: u16) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let width = usize::from(width.max(1));
    let mut expanded = String::with_capacity(text.len() + width);
    let mut column = 0;
    for c in text.chars() {
        if c == '\t' {
            let spaces = width - column % width;
            expanded.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            expanded.push(c);
            column += 1;
        }
    }
    expanded
}

/// Updates `view` (built from `diff`) for `rules`.
pub fn apply_editor_rules(
    view: &mut CommitDetailViewModel,
    diff: &[DomainDiffLine],
    rules: &EditorRules,
) {
    let tab_width = rules.effective_tab_width();
    let trim = rules.trim_trailing_whitespace == Some(true);
    for (shown, line) in view.diff.iter_mut().zip(diff) {
        if line.kind != DiffLineKind::Hunk {
            shown.text = expand_tabs(&line.text, tab_width);
        }
        shown.trailing_whitespace =
            trim && line.kind == DiffLineKind::Added && line.text.ends_with([' ', '\t']);
    }
    let added = || diff.iter().filter(|line| line.kind == DiffLineKind::Added);
    let line_ending_mismatch = match rules.end_of_line {
        Some(EndOfLine::Lf) => added().any(|line| line.crlf),
        Some(EndOfLine::CrLf) => added().any(|line| !line.crlf && !line.missing_newline),
        Some(EndOfLine::Cr) | None => false,
    };
    let missing_final_newline = rules.insert_final_newline == Some(true)
        && diff
            .iter()
            .any(|line| line.missing_newline && line.kind != DiffLineKind::Deleted);
    let first_added = added().find(|line| line.new_line == Some(1));
    let charset_mismatch = first_added.is_some_and(|line| match rules.charset {
        Some(Charset::Utf8) => line.text.starts_with(BOM),
        Some(Charset::Utf8Bom) => !line.text.starts_with(BOM),
        _ => false,
    });
    view.editor = DiffEditorNotes {
        guide_column: rules.max_line_length,
        line_ending_mismatch,
        missing_final_newline,
        charset_mismatch,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_details;
    use crate::presenters::present_change_details;

    fn line(kind: DiffLineKind, new_line: Option<u32>, text: &str) -> DomainDiffLine {
        DomainDiffLine::new(kind, None, new_line, text)
    }

    fn view(diff: &[DomainDiffLine], rules: &EditorRules) -> CommitDetailViewModel {
        let mut view = present_change_details(
            &fixture_details(),
            Some(0),
            diff,
            &cherry_git_domain::DescriptionLinks::default(),
        );
        apply_editor_rules(&mut view, diff, rules);
        view
    }

    #[test]
    fn tabs_expand_to_the_next_stop() {
        assert_eq!(expand_tabs("a\tb", 4), "a   b");
        assert_eq!(expand_tabs("\t\tx", 2), "    x");
        assert_eq!(expand_tabs("abcd\te", 4), "abcd    e");
        assert_eq!(expand_tabs("none", 4), "none");
        assert_eq!(expand_tabs("\t", 0), " ");
    }

    #[test]
    fn rules_expand_tabs_and_flag_trailing_whitespace_on_added_lines() {
        let diff = [
            line(DiffLineKind::Hunk, None, "@@\t@@"),
            line(DiffLineKind::Added, Some(1), "\tx "),
            line(DiffLineKind::Context, Some(2), "y "),
        ];
        let rules = EditorRules {
            tab_width: Some(2),
            trim_trailing_whitespace: Some(true),
            max_line_length: Some(80),
            ..EditorRules::default()
        };
        let view = view(&diff, &rules);
        assert_eq!(view.diff[0].text, "@@\t@@");
        assert_eq!(view.diff[1].text, "  x ");
        assert!(view.diff[1].trailing_whitespace);
        assert!(!view.diff[2].trailing_whitespace);
        assert_eq!(view.editor.guide_column, Some(80));
        assert!(!view.editor.line_ending_mismatch);
    }

    #[test]
    fn line_endings_final_newline_and_bom_are_flagged() {
        let mut crlf = line(DiffLineKind::Added, Some(1), "\u{feff}x");
        crlf.crlf = true;
        let mut last = line(DiffLineKind::Context, Some(2), "end");
        last.missing_newline = true;
        let diff = [crlf, last];
        let rules = EditorRules {
            end_of_line: Some(EndOfLine::Lf),
            insert_final_newline: Some(true),
            charset: Some(Charset::Utf8),
            ..EditorRules::default()
        };
        let notes = view(&diff, &rules).editor;
        assert!(notes.line_ending_mismatch);
        assert!(notes.missing_final_newline);
        assert!(notes.charset_mismatch);

        let crlf_rules = EditorRules {
            end_of_line: Some(EndOfLine::CrLf),
            charset: Some(Charset::Utf8Bom),
            ..EditorRules::default()
        };
        let plain = [line(DiffLineKind::Added, Some(1), "x")];
        let notes = view(&plain, &crlf_rules).editor;
        assert!(notes.line_ending_mismatch);
        assert!(notes.charset_mismatch);
        assert!(!notes.missing_final_newline);

        let notes = view(&plain, &EditorRules::default()).editor;
        assert_eq!(notes, DiffEditorNotes::default());
    }
}
