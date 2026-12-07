//! Lays a unified diff out side by side: the old file's lines on one side,
//! the new file's on the other, with each run of deleted lines next to the
//! added lines that replace it.

use crate::view_models::{DiffLine, DiffLineKind, SplitDiffCell, SplitDiffRow};

/// The rows of `lines` side by side. Hunk headers span both sides;
/// unchanged lines show on both; a run of deleted lines and the run of added
/// lines after it are paired row by row, the shorter run leaving its side
/// empty below it.
#[must_use]
pub fn side_by_side(lines: &[DiffLine]) -> Vec<SplitDiffRow> {
    let mut rows = Vec::with_capacity(lines.len());
    let mut deleted: Vec<SplitDiffCell> = Vec::new();
    let mut added: Vec<SplitDiffCell> = Vec::new();
    let mut hunks = 0usize;
    for line in lines {
        match line.kind {
            DiffLineKind::Deleted => {
                // Deletions after additions start a new change.
                if !added.is_empty() {
                    pair(&mut rows, &mut deleted, &mut added);
                }
                deleted.push(cell(line, line.old_line));
            }
            DiffLineKind::Added => added.push(cell(line, line.new_line)),
            DiffLineKind::Context => {
                pair(&mut rows, &mut deleted, &mut added);
                rows.push(SplitDiffRow::Lines {
                    old: Some(cell(line, line.old_line)),
                    new: Some(cell(line, line.new_line)),
                });
            }
            DiffLineKind::Hunk => {
                pair(&mut rows, &mut deleted, &mut added);
                rows.push(SplitDiffRow::Hunk {
                    text: line.text.clone(),
                    ordinal: hunks,
                });
                hunks += 1;
            }
        }
    }
    pair(&mut rows, &mut deleted, &mut added);
    rows
}

/// Adds rows pairing the pending `deleted` and `added` lines, emptying both.
fn pair(
    rows: &mut Vec<SplitDiffRow>,
    deleted: &mut Vec<SplitDiffCell>,
    added: &mut Vec<SplitDiffCell>,
) {
    let count = deleted.len().max(added.len());
    let mut old = deleted.drain(..);
    let mut new = added.drain(..);
    for _ in 0..count {
        rows.push(SplitDiffRow::Lines {
            old: old.next(),
            new: new.next(),
        });
    }
}

fn cell(line: &DiffLine, number: Option<u32>) -> SplitDiffCell {
    SplitDiffCell {
        kind: line.kind,
        line: number,
        text: line.text.clone(),
        trailing_whitespace: line.trailing_whitespace,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: DiffLineKind, old: Option<u32>, new: Option<u32>, text: &str) -> DiffLine {
        DiffLine {
            kind,
            old_line: old,
            new_line: new,
            text: text.to_owned(),
            trailing_whitespace: false,
        }
    }

    fn hunk(text: &str) -> DiffLine {
        line(DiffLineKind::Hunk, None, None, text)
    }

    fn deleted(number: u32, text: &str) -> DiffLine {
        line(DiffLineKind::Deleted, Some(number), None, text)
    }

    fn added(number: u32, text: &str) -> DiffLine {
        line(DiffLineKind::Added, None, Some(number), text)
    }

    /// Each row as (old text, new text); "" for an empty side, "@" + text
    /// for a hunk header.
    fn texts(rows: &[SplitDiffRow]) -> Vec<(String, String)> {
        rows.iter()
            .map(|row| match row {
                SplitDiffRow::Hunk { text, .. } => (format!("@{text}"), format!("@{text}")),
                SplitDiffRow::Lines { old, new } => (
                    old.as_ref()
                        .map(|cell| cell.text.clone())
                        .unwrap_or_default(),
                    new.as_ref()
                        .map(|cell| cell.text.clone())
                        .unwrap_or_default(),
                ),
            })
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(old, new)| ((*old).to_owned(), (*new).to_owned()))
            .collect()
    }

    #[test]
    fn context_lines_show_on_both_sides_with_their_numbers() {
        let rows = side_by_side(&[line(DiffLineKind::Context, Some(4), Some(6), "same")]);
        let SplitDiffRow::Lines {
            old: Some(old),
            new: Some(new),
        } = &rows[0]
        else {
            panic!("a line row: {rows:?}");
        };
        assert_eq!((old.line, new.line), (Some(4), Some(6)));
        assert_eq!(
            (old.kind, new.kind),
            (DiffLineKind::Context, DiffLineKind::Context)
        );
    }

    #[test]
    fn replaced_lines_are_paired_and_the_shorter_side_is_padded() {
        let lines = [
            hunk("@@ -1,3 +1,2 @@"),
            deleted(1, "a"),
            deleted(2, "b"),
            deleted(3, "c"),
            added(1, "A"),
            added(2, "B"),
            line(DiffLineKind::Context, Some(4), Some(3), "d"),
            added(4, "new"),
        ];
        assert_eq!(
            texts(&side_by_side(&lines)),
            pairs(&[
                ("@@@ -1,3 +1,2 @@", "@@@ -1,3 +1,2 @@"),
                ("a", "A"),
                ("b", "B"),
                ("c", ""),
                ("d", "d"),
                ("", "new"),
            ])
        );
    }

    #[test]
    fn deletions_after_additions_start_a_new_pairing() {
        let lines = [added(1, "x"), deleted(1, "y"), added(2, "z")];
        assert_eq!(
            texts(&side_by_side(&lines)),
            pairs(&[("", "x"), ("y", "z")])
        );
    }

    #[test]
    fn hunk_headers_are_numbered_in_order() {
        let mut flagged = added(1, "x ");
        flagged.trailing_whitespace = true;
        let rows = side_by_side(&[hunk("one"), flagged, hunk("two"), deleted(9, "y")]);
        let ordinals: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                SplitDiffRow::Hunk { ordinal, .. } => Some(*ordinal),
                SplitDiffRow::Lines { .. } => None,
            })
            .collect();
        assert_eq!(ordinals, [0, 1]);
        let SplitDiffRow::Lines {
            old: None,
            new: Some(new),
        } = &rows[1]
        else {
            panic!("an added line: {rows:?}");
        };
        assert!(new.trailing_whitespace);
        assert!(side_by_side(&[]).is_empty());
    }
}
