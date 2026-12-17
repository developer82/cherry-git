//! The part of a file the quick editor's text input holds.
//!
//! Laying out text costs time in proportion to its length, and the text
//! input lays out all of its text on every key press. So it holds only the
//! lines around the view (the window); the controller keeps the whole file,
//! puts each edit of the window back into it, and moves the window as the
//! view scrolls.

/// Lines kept above and below the view in the text input.
pub const WINDOW_MARGIN: usize = 200;

/// How close the view may come to the window's edge before it moves.
pub const WINDOW_SLACK: usize = 50;

/// Columns a tab takes at most (for the scrollable width only).
pub(crate) const TAB_COLUMNS: usize = 8;

/// Lines `first_line..first_line + lines` of a text: bytes `start..end`,
/// without the line break after the last line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EditWindow {
    /// First line held (0-based).
    pub first_line: usize,
    /// Lines held (at least 1).
    pub lines: usize,
    /// Byte offset of the first line's start.
    pub start: usize,
    /// Byte offset of the last line's end.
    pub end: usize,
}

impl EditWindow {
    /// The window holding lines `first..end` of `text` (clamped to it).
    #[must_use]
    pub fn of(text: &str, first: usize, end: usize) -> Self {
        let line_count = line_count(text);
        let first_line = first.min(line_count - 1);
        let last = end.clamp(first_line + 1, line_count) - 1;
        Self {
            first_line,
            lines: last - first_line + 1,
            start: line_start(text, first_line),
            end: line_end(text, last),
        }
    }

    /// One past the last line held.
    #[must_use]
    pub fn end_line(&self) -> usize {
        self.first_line + self.lines
    }

    /// The window's text.
    #[must_use]
    pub fn slice<'a>(&self, text: &'a str) -> &'a str {
        text.get(self.start..self.end).unwrap_or_default()
    }

    /// Replaces the window's text in `text` with `edited`.
    pub fn splice(&mut self, text: &mut String, edited: &str) {
        text.replace_range(self.start..self.end, edited);
        self.end = self.start + edited.len();
        self.lines = line_count(edited);
    }

    /// Whether the window holds lines `first..first + count` with
    /// [`WINDOW_SLACK`] lines to spare on each side (where the text has
    /// them).
    #[must_use]
    pub fn covers(&self, first: usize, count: usize, line_count: usize) -> bool {
        let wanted_first = first.saturating_sub(WINDOW_SLACK);
        let wanted_end = (first + count + WINDOW_SLACK).min(line_count);
        self.first_line <= wanted_first && wanted_end <= self.end_line()
    }

    /// A byte offset in the window → in the whole text.
    #[must_use]
    pub fn to_text(&self, offset: usize) -> usize {
        (self.start + offset).min(self.end)
    }

    /// A byte offset in the whole text → in the window, if it holds it.
    #[must_use]
    pub fn to_window(&self, offset: usize) -> Option<usize> {
        (self.start..=self.end)
            .contains(&offset)
            .then(|| offset - self.start)
    }
}

/// The lines the window should hold for the view at lines
/// `first..first + count`: [`WINDOW_MARGIN`] lines around it.
#[must_use]
pub fn window_lines(first: usize, count: usize, line_count: usize) -> (usize, usize) {
    let start = first.saturating_sub(WINDOW_MARGIN);
    let end = (first + count + WINDOW_MARGIN).min(line_count);
    (start, end.max(start + 1))
}

/// Lines in `text` (one more than its line breaks).
#[must_use]
pub fn line_count(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count() + 1
}

/// The line holding byte `offset` of `text`.
#[must_use]
pub fn line_of(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset.min(text.len())]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
}

/// The widest line's width in columns (a tab counts as a whole tab stop).
#[must_use]
pub fn max_columns(text: &str) -> usize {
    text.split('\n')
        .map(|line| {
            line.chars()
                .map(|character| if character == '\t' { TAB_COLUMNS } else { 1 })
                .sum::<usize>()
        })
        .max()
        .unwrap_or_default()
}

/// Byte offset where line `line` starts (the text's end past the last).
fn line_start(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    text.match_indices('\n')
        .nth(line - 1)
        .map_or(text.len(), |(index, _)| index + 1)
}

/// Byte offset where line `line` ends, before its line break.
fn line_end(text: &str, line: usize) -> usize {
    text.match_indices('\n')
        .nth(line)
        .map_or(text.len(), |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "zero\none\ntwo\nthree";

    #[test]
    fn windows_hold_whole_lines_without_the_last_break() {
        let window = EditWindow::of(TEXT, 1, 3);
        assert_eq!(window.slice(TEXT), "one\ntwo");
        assert_eq!((window.first_line, window.lines), (1, 2));
        assert_eq!(window.end_line(), 3);
        let all = EditWindow::of(TEXT, 0, 99);
        assert_eq!(all.slice(TEXT), TEXT);
        // Past the end: the last line.
        let last = EditWindow::of(TEXT, 9, 12);
        assert_eq!(last.slice(TEXT), "three");
        assert_eq!(EditWindow::of("", 0, 5).slice(""), "");
        // A text ending in a line break has an empty last line.
        let trailing = EditWindow::of("a\n", 1, 2);
        assert_eq!((trailing.start, trailing.end), (2, 2));
    }

    #[test]
    fn edits_go_back_into_the_text() {
        let mut text = TEXT.to_owned();
        let mut window = EditWindow::of(&text, 1, 3);
        window.splice(&mut text, "one!\nnew\ntwo");
        assert_eq!(text, "zero\none!\nnew\ntwo\nthree");
        assert_eq!(window.lines, 3);
        assert_eq!(window.slice(&text), "one!\nnew\ntwo");
        assert_eq!(window.end_line(), 4);
    }

    #[test]
    fn offsets_convert_between_window_and_text() {
        let window = EditWindow::of(TEXT, 1, 3);
        assert_eq!(window.to_text(0), 5);
        assert_eq!(window.to_text(99), window.end);
        assert_eq!(window.to_window(6), Some(1));
        assert_eq!(window.to_window(0), None);
        assert_eq!(window.to_window(window.end), Some(7));
    }

    #[test]
    fn the_window_must_hold_the_view_with_slack() {
        let window = EditWindow {
            first_line: 100,
            lines: 300,
            start: 0,
            end: 0,
        };
        assert!(window.covers(150, 40, 1000));
        assert!(!window.covers(120, 40, 1000));
        assert!(!window.covers(340, 40, 1000));
        // At the text's end no slack is needed.
        assert!(window.covers(350, 40, 400));
    }

    #[test]
    fn the_window_holds_the_lines_around_the_view() {
        assert_eq!(window_lines(500, 40, 5000), (300, 740));
        assert_eq!(window_lines(0, 40, 30), (0, 30));
        assert_eq!(window_lines(4990, 40, 5000), (4790, 5000));
    }

    #[test]
    fn lines_and_columns_are_counted() {
        assert_eq!(line_count(TEXT), 4);
        assert_eq!(line_count(""), 1);
        assert_eq!(line_of(TEXT, 0), 0);
        assert_eq!(line_of(TEXT, 5), 1);
        assert_eq!(line_of(TEXT, 999), 3);
        assert_eq!(max_columns("ab\n\tc\nxyz"), TAB_COLUMNS + 1);
        assert_eq!(max_columns(""), 0);
    }
}
