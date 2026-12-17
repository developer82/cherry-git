//! What the embedded code editor needs to know about a diff besides the
//! two texts: where its hunks start, and which lines end in whitespace.

use cherry_git_domain::{DiffLine, DiffLineKind};

/// For each hunk of `diff`, its first changed line in the new version
/// (1-based). A hunk that only deletes gives the line after the deletion.
#[must_use]
pub fn hunk_lines(diff: &[DiffLine]) -> Vec<usize> {
    let mut hunks: Vec<(usize, bool)> = Vec::new();
    for line in diff {
        match (line.kind, hunks.last_mut()) {
            (DiffLineKind::Hunk, _) => hunks.push((new_start(&line.text), false)),
            (_, Some((next, changed))) if !*changed => match (line.kind, line.new_line) {
                (DiffLineKind::Context, Some(number)) => *next = number as usize + 1,
                (DiffLineKind::Added, Some(number)) => {
                    *next = number as usize;
                    *changed = true;
                }
                (DiffLineKind::Deleted, _) => *changed = true,
                _ => {}
            },
            _ => {}
        }
    }
    hunks.into_iter().map(|(line, _)| line).collect()
}

/// The line the new version continues at in the hunk header `header`
/// (`@@ -1,2 +3,4 @@`). With no lines in the new version, git names the
/// line before the hunk.
fn new_start(header: &str) -> usize {
    let range = header
        .split_whitespace()
        .find_map(|word| word.strip_prefix('+'))
        .unwrap_or("1");
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    start.parse::<usize>().unwrap_or(1) + usize::from(count == "0")
}

/// Added lines of `diff` (1-based, new version) that end in whitespace.
#[must_use]
pub fn trailing_whitespace_lines(diff: &[DiffLine]) -> Vec<usize> {
    diff.iter()
        .filter(|line| line.kind == DiffLineKind::Added && line.text.ends_with([' ', '\t']))
        .filter_map(|line| line.new_line.map(|number| number as usize))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: DiffLineKind, new: Option<u32>, text: &str) -> DiffLine {
        DiffLine::new(kind, None, new, text)
    }

    #[test]
    fn hunks_start_at_their_first_change() {
        let diff = [
            line(DiffLineKind::Hunk, None, "@@ -1,3 +1,4 @@ fn main"),
            line(DiffLineKind::Context, Some(1), "a"),
            line(DiffLineKind::Added, Some(2), "b"),
            line(DiffLineKind::Context, Some(3), "c"),
            line(DiffLineKind::Hunk, None, "@@ -10,2 +11,1 @@"),
            line(DiffLineKind::Context, Some(11), "d"),
            line(DiffLineKind::Deleted, None, "e"),
            line(DiffLineKind::Hunk, None, "@@ -20 +20 @@"),
            line(DiffLineKind::Deleted, None, "f"),
            line(DiffLineKind::Added, Some(20), "g"),
        ];
        assert_eq!(hunk_lines(&diff), [2, 12, 20]);
    }

    #[test]
    fn a_file_emptied_or_without_context_still_has_a_place() {
        let emptied = [
            line(DiffLineKind::Hunk, None, "@@ -1,2 +0,0 @@"),
            line(DiffLineKind::Deleted, None, "a"),
        ];
        assert_eq!(hunk_lines(&emptied), [1]);
        assert_eq!(hunk_lines(&[line(DiffLineKind::Hunk, None, "odd")]), [1]);
        assert!(hunk_lines(&[]).is_empty());
    }

    #[test]
    fn only_added_lines_are_marked_for_trailing_whitespace() {
        let diff = [
            line(DiffLineKind::Added, Some(4), "a \t"),
            line(DiffLineKind::Added, Some(5), "b"),
            line(DiffLineKind::Context, Some(6), "c "),
            line(DiffLineKind::Deleted, None, "d "),
        ];
        assert_eq!(trailing_whitespace_lines(&diff), [4]);
    }
}
