//! Which lines of a text differ from an earlier version of it, for change
//! markers beside the lines (as in the quick file editor's gutter).
//!
//! Lines are the pieces between `\n` characters, so a text ending in a line
//! break has an empty last line (as the editor counts them). A `\r` before
//! the break is ignored, so a file checked in with CRLF line endings and
//! opened with LF ones is not marked as changed throughout.

use std::collections::BTreeSet;
use std::time::Instant;

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

/// How a line differs from the earlier version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMark {
    /// The line is new.
    Added,
    /// The line replaces one or more earlier lines.
    Modified,
}

/// The changed lines of a text compared with an earlier version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineChanges {
    /// One entry per line of the current text; `None` when unchanged. Empty
    /// when no line is marked.
    marks: Vec<Option<LineMark>>,
    /// Lines that earlier lines were deleted just above (0-based). A value
    /// equal to the current line count means after the last line.
    deleted_above: BTreeSet<usize>,
}

impl LineChanges {
    /// Every line of `text` marked as added (a file that is new).
    #[must_use]
    pub fn all_added(text: &str) -> Self {
        Self {
            marks: vec![Some(LineMark::Added); text.split('\n').count()],
            deleted_above: BTreeSet::new(),
        }
    }

    /// How line `index` (0-based) changed, if it did.
    #[must_use]
    pub fn mark(&self, index: usize) -> Option<LineMark> {
        self.marks.get(index).copied().flatten()
    }

    /// Whether earlier lines were deleted just above line `index` (0-based;
    /// the line count means after the last line).
    #[must_use]
    pub fn deleted_above(&self, index: usize) -> bool {
        self.deleted_above.contains(&index)
    }

    /// Whether no line is marked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.deleted_above.is_empty() && self.marks.iter().all(Option::is_none)
    }
}

/// Compares `current` with `base` line by line.
///
/// A run of changed lines that replaces earlier lines is marked modified,
/// up to as many lines as it replaced; lines beyond that are added, and
/// earlier lines beyond that are deleted above the line after the run.
/// `deadline` bounds the work for very different large texts: past it the
/// result is coarser (larger changed runs), never wrong about unchanged
/// lines being changed.
#[must_use]
pub fn line_changes(base: &str, current: &str, deadline: Option<Instant>) -> LineChanges {
    let old = split_lines(base);
    let new = split_lines(current);
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &old, &new, deadline);

    let mut changes = LineChanges::default();
    for op in ops {
        match op {
            DiffOp::Equal { .. } => {}
            DiffOp::Insert {
                new_index, new_len, ..
            } => changes.set(new_index..new_index + new_len, LineMark::Added),
            DiffOp::Delete { new_index, .. } => {
                changes.deleted_above.insert(new_index);
            }
            DiffOp::Replace {
                old_len,
                new_index,
                new_len,
                ..
            } => {
                let modified = old_len.min(new_len);
                changes.set(new_index..new_index + modified, LineMark::Modified);
                changes.set(new_index + modified..new_index + new_len, LineMark::Added);
                if old_len > new_len {
                    changes.deleted_above.insert(new_index + new_len);
                }
            }
        }
    }
    if !changes.marks.is_empty() {
        changes.marks.resize(new.len(), None);
    }
    changes
}

impl LineChanges {
    fn set(&mut self, lines: std::ops::Range<usize>, mark: LineMark) {
        if lines.is_empty() {
            return;
        }
        if self.marks.len() < lines.end {
            self.marks.resize(lines.end, None);
        }
        for line in lines {
            self.marks[line] = Some(mark);
        }
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(changes: &LineChanges, lines: usize) -> Vec<Option<LineMark>> {
        (0..lines).map(|line| changes.mark(line)).collect()
    }

    const A: Option<LineMark> = Some(LineMark::Added);
    const M: Option<LineMark> = Some(LineMark::Modified);

    #[test]
    fn identical_texts_have_no_changes() {
        let changes = line_changes("a\nb\n", "a\nb\n", None);
        assert!(changes.is_empty());
        assert_eq!(changes, LineChanges::default());
    }

    #[test]
    fn inserted_lines_are_added() {
        let changes = line_changes("a\nb\n", "a\nx\ny\nb\n", None);
        assert_eq!(marks(&changes, 5), vec![None, A, A, None, None]);
        assert!(!changes.deleted_above(1));
        assert!(!changes.is_empty());
    }

    #[test]
    fn deleted_lines_mark_the_line_below() {
        let changes = line_changes("a\nx\ny\nb", "a\nb", None);
        assert_eq!(marks(&changes, 2), vec![None, None]);
        assert!(changes.deleted_above(1));
        assert!(!changes.deleted_above(0));
        assert!(!changes.is_empty());
    }

    #[test]
    fn lines_deleted_at_the_end_are_after_the_last_line() {
        let changes = line_changes("a\nb\nc", "a", None);
        assert!(changes.deleted_above(1));
        assert_eq!(changes.mark(0), None);
    }

    #[test]
    fn replaced_lines_are_modified() {
        let changes = line_changes("a\nb\nc", "a\nB\nc", None);
        assert_eq!(marks(&changes, 3), vec![None, M, None]);
        assert!(!changes.deleted_above(2));
    }

    #[test]
    fn a_longer_replacement_adds_the_extra_lines() {
        let changes = line_changes("a\nb\nc", "a\nB1\nB2\nB3\nc", None);
        assert_eq!(marks(&changes, 5), vec![None, M, A, A, None]);
    }

    #[test]
    fn a_shorter_replacement_deletes_the_extra_lines() {
        let changes = line_changes("a\nb1\nb2\nb3\nc", "a\nB\nc", None);
        assert_eq!(marks(&changes, 3), vec![None, M, None]);
        assert!(changes.deleted_above(2));
    }

    #[test]
    fn carriage_returns_are_ignored() {
        let changes = line_changes("a\r\nb\r\n", "a\nb\n", None);
        assert!(changes.is_empty());
    }

    #[test]
    fn an_empty_base_marks_the_new_lines() {
        let changes = line_changes("", "a\nb", None);
        // The empty base has one empty line, which `a` replaces.
        assert_eq!(marks(&changes, 2), vec![M, A]);
    }

    #[test]
    fn emptying_the_text_deletes_its_lines() {
        let changes = line_changes("a\nb\nc", "", None);
        assert_eq!(changes.mark(0), Some(LineMark::Modified));
        assert!(changes.deleted_above(1));
    }

    #[test]
    fn all_added_marks_every_line() {
        let changes = LineChanges::all_added("a\nb\n");
        assert_eq!(marks(&changes, 3), vec![A, A, A]);
        assert_eq!(changes.mark(3), None);
        assert!(!changes.deleted_above(0));
    }

    #[test]
    fn marks_beyond_the_last_change_are_unchanged() {
        let changes = line_changes("a\nb\nc\nd", "x\nb\nc\nd", None);
        assert_eq!(marks(&changes, 4), vec![M, None, None, None]);
        assert_eq!(changes.mark(100), None);
    }
}
