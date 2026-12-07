//! A unified diff of two texts, made without git: for comparing versions
//! of a file that git cannot diff directly (a file on disk with a version
//! in a commit under another name, or a file missing on one side).
//!
//! Lines are the pieces between `\n` characters; a final line break ends
//! the last line rather than starting an empty one. Lines are compared as
//! they are, so a line whose ending changed from LF to CRLF is changed.

use std::time::Instant;

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline, group_diff_ops};

use crate::entities::change_details::{DiffLine, DiffLineKind};
use crate::value_objects::diff_view::DiffContext;

/// Lines of context around each change, as git shows by default.
pub const DIFF_CONTEXT_LINES: usize = 3;

/// The most lines a diff made here holds (hunk headers included); longer
/// diffs are cut off, like git's diffs in the app.
pub const MAX_TEXT_DIFF_LINES: usize = 5_000;

/// The unified diff from `old` to `new`, showing `context`: the changed
/// lines with a few around them, or the whole file. Empty when the texts
/// are equal. `deadline` bounds the work for very different large texts:
/// past it the result is coarser (larger changed runs), never wrong.
#[must_use]
pub fn text_diff(
    old: &str,
    new: &str,
    context: DiffContext,
    deadline: Option<Instant>,
) -> Vec<DiffLine> {
    let old = split(old);
    let new = split(new);
    let old_keys: Vec<&str> = old.iter().map(|line| line.raw).collect();
    let new_keys: Vec<&str> = new.iter().map(|line| line.raw).collect();
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &old_keys, &new_keys, deadline);
    if ops.iter().all(|op| matches!(op, DiffOp::Equal { .. })) {
        return Vec::new();
    }
    let around = match context {
        DiffContext::Changes => DIFF_CONTEXT_LINES,
        // Enough context to join everything into one hunk.
        DiffContext::FullFile => old.len().max(new.len()) + 1,
    };
    let mut lines = Vec::new();
    for group in group_diff_ops(ops, around) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let old_range = first.old_range().start..last.old_range().end;
        let new_range = first.new_range().start..last.new_range().end;
        lines.push(DiffLine::new(
            DiffLineKind::Hunk,
            None,
            None,
            format!(
                "@@ -{} +{} @@",
                hunk_range(&old_range),
                hunk_range(&new_range)
            ),
        ));
        for op in &group {
            let (_, old_lines, new_lines) = op.as_tag_tuple();
            match op {
                DiffOp::Equal { .. } => {
                    for (old_index, new_index) in old_lines.zip(new_lines) {
                        lines.push(line(
                            &new[new_index],
                            DiffLineKind::Context,
                            Some(old_index),
                            Some(new_index),
                        ));
                    }
                }
                DiffOp::Delete { .. } | DiffOp::Insert { .. } | DiffOp::Replace { .. } => {
                    for old_index in old_lines {
                        lines.push(line(
                            &old[old_index],
                            DiffLineKind::Deleted,
                            Some(old_index),
                            None,
                        ));
                    }
                    for new_index in new_lines {
                        lines.push(line(
                            &new[new_index],
                            DiffLineKind::Added,
                            None,
                            Some(new_index),
                        ));
                    }
                }
            }
        }
        if lines.len() >= MAX_TEXT_DIFF_LINES {
            lines.truncate(MAX_TEXT_DIFF_LINES);
            break;
        }
    }
    lines
}

/// The diff of a file that is new: every line of `text` added.
#[must_use]
pub fn added_text_diff(text: &str) -> Vec<DiffLine> {
    text_diff("", text, DiffContext::Changes, None)
}

/// A line of a text: as written (with any `\r`), and whether it ends the
/// text without a line break.
struct TextLine<'a> {
    raw: &'a str,
    last_without_newline: bool,
}

fn split(text: &str) -> Vec<TextLine<'_>> {
    if text.is_empty() {
        return Vec::new();
    }
    let body = text.strip_suffix('\n');
    let ends_with_newline = body.is_some();
    let pieces: Vec<&str> = body.unwrap_or(text).split('\n').collect();
    let count = pieces.len();
    pieces
        .into_iter()
        .enumerate()
        .map(|(index, raw)| TextLine {
            raw,
            last_without_newline: !ends_with_newline && index + 1 == count,
        })
        .collect()
}

fn line(
    text: &TextLine<'_>,
    kind: DiffLineKind,
    old_index: Option<usize>,
    new_index: Option<usize>,
) -> DiffLine {
    let (body, crlf) = match text.raw.strip_suffix('\r') {
        Some(body) => (body, true),
        None => (text.raw, false),
    };
    let mut line = DiffLine::new(kind, old_index.map(number), new_index.map(number), body);
    line.crlf = crlf;
    line.missing_newline = text.last_without_newline;
    line
}

/// Line number (from 1) of the line at `index` (from 0).
fn number(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

/// A hunk header's `start,count` for lines `range` (0-based), as git
/// writes it: an empty range starts at the line before it.
fn hunk_range(range: &std::ops::Range<usize>) -> String {
    let count = range.len();
    if count == 0 {
        format!("{},0", range.start)
    } else {
        format!("{},{count}", range.start + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lines: &[DiffLine]) -> Vec<DiffLineKind> {
        lines.iter().map(|line| line.kind).collect()
    }

    fn texts(lines: &[DiffLine]) -> Vec<&str> {
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn equal_texts_have_no_diff() {
        assert!(text_diff("a\nb\n", "a\nb\n", DiffContext::Changes, None).is_empty());
        assert!(text_diff("", "", DiffContext::FullFile, None).is_empty());
    }

    #[test]
    fn a_changed_line_shows_with_context_and_numbers() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n";
        let lines = text_diff(old, new, DiffContext::Changes, None);
        assert_eq!(lines[0].text, "@@ -2,7 +2,7 @@");
        assert_eq!(
            texts(&lines[1..]),
            ["2", "3", "4", "5", "five", "6", "7", "8"]
        );
        let deleted = &lines[4];
        assert_eq!(deleted.kind, DiffLineKind::Deleted);
        assert_eq!((deleted.old_line, deleted.new_line), (Some(5), None));
        let added = &lines[5];
        assert_eq!(added.kind, DiffLineKind::Added);
        assert_eq!((added.old_line, added.new_line), (None, Some(5)));
        assert_eq!((lines[1].old_line, lines[1].new_line), (Some(2), Some(2)));
    }

    #[test]
    fn distant_changes_make_separate_hunks() {
        let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
        let new: String = (1..=20)
            .map(|n| match n {
                2 => "two\n".to_owned(),
                19 => "nineteen\n".to_owned(),
                n => format!("{n}\n"),
            })
            .collect();
        let lines = text_diff(&old, &new, DiffContext::Changes, None);
        let hunks = lines
            .iter()
            .filter(|line| line.kind == DiffLineKind::Hunk)
            .count();
        assert_eq!(hunks, 2);
    }

    #[test]
    fn full_file_shows_every_line_in_one_hunk() {
        let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
        let new: String = (1..=20)
            .map(|n| match n {
                2 => "two\n".to_owned(),
                19 => "nineteen\n".to_owned(),
                n => format!("{n}\n"),
            })
            .collect();
        let lines = text_diff(&old, &new, DiffContext::FullFile, None);
        assert_eq!(lines[0].text, "@@ -1,20 +1,20 @@");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.kind == DiffLineKind::Hunk)
                .count(),
            1
        );
        assert_eq!(lines.len(), 1 + 18 + 2 * 2);
    }

    #[test]
    fn an_added_file_is_all_added() {
        let lines = added_text_diff("a\nb");
        assert_eq!(lines[0].text, "@@ -0,0 +1,2 @@");
        assert_eq!(
            kinds(&lines[1..]),
            [DiffLineKind::Added, DiffLineKind::Added]
        );
        assert!(!lines[1].missing_newline);
        assert!(lines[2].missing_newline);
        assert!(added_text_diff("").is_empty());
    }

    #[test]
    fn a_deleted_file_is_all_deleted() {
        let lines = text_diff("a\nb\n", "", DiffContext::Changes, None);
        assert_eq!(lines[0].text, "@@ -1,2 +0,0 @@");
        assert_eq!(
            kinds(&lines[1..]),
            [DiffLineKind::Deleted, DiffLineKind::Deleted]
        );
    }

    #[test]
    fn line_endings_are_kept_and_count_as_changes() {
        let lines = text_diff("a\n", "a\r\n", DiffContext::Changes, None);
        assert_eq!(texts(&lines[1..]), ["a", "a"]);
        assert!(!lines[1].crlf);
        assert!(lines[2].crlf);
    }

    #[test]
    fn long_diffs_are_cut_off() {
        let new: String = (0..MAX_TEXT_DIFF_LINES + 10)
            .map(|n| format!("{n}\n"))
            .collect();
        assert_eq!(added_text_diff(&new).len(), MAX_TEXT_DIFF_LINES);
    }
}
