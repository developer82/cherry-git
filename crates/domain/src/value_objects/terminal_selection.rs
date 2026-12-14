//! A text selection in a terminal, in absolute rows (counted from the first
//! row the terminal ever had), so it stays on the same text while output
//! scrolls and while the view moves through history.

use super::terminal_screen::TerminalRow;

/// A cell in absolute terminal coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct GridPoint {
    /// Absolute row (see [`super::terminal_screen::TerminalScreen::first_row`]).
    pub row: usize,
    /// Column (0-based).
    pub column: u16,
}

/// Selected cells from `anchor` (where the selection started) to `head`
/// (where it ends now), both included, in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSelection {
    /// Where the selection started.
    pub anchor: GridPoint,
    /// The other end, which follows the pointer.
    pub head: GridPoint,
}

impl TerminalSelection {
    /// The first selected cell.
    #[must_use]
    pub fn start(&self) -> GridPoint {
        self.anchor.min(self.head)
    }

    /// The last selected cell.
    #[must_use]
    pub fn end(&self) -> GridPoint {
        self.anchor.max(self.head)
    }

    /// The selected columns of absolute `row` in a grid `columns` wide, as
    /// a start (included) and end (excluded); `None` when the row has no
    /// selected cell.
    #[must_use]
    pub fn columns_on(&self, row: usize, columns: u16) -> Option<(u16, u16)> {
        let (start, end) = (self.start(), self.end());
        if row < start.row || row > end.row || columns == 0 {
            return None;
        }
        let first = if row == start.row { start.column } else { 0 };
        let last = if row == end.row {
            end.column
        } else {
            columns - 1
        };
        let first = first.min(columns - 1);
        let last = last.min(columns - 1);
        (first <= last).then_some((first, last + 1))
    }
}

/// The cells of `row` (`columns` wide), each with the character drawn in
/// it: `None` for blank cells and for the second half of wide characters.
fn cell_chars(row: &TerminalRow, columns: u16) -> Vec<Option<char>> {
    let mut cells = vec![None; usize::from(columns)];
    for run in &row.runs {
        let mut column = usize::from(run.column);
        if run.text.is_ascii() {
            for character in run.text.chars() {
                if let Some(cell) = cells.get_mut(column) {
                    *cell = Some(character).filter(|c| *c != ' ');
                }
                column += 1;
            }
        } else if let Some(cell) = cells.get_mut(column) {
            // A non-ASCII run is one glyph covering the whole run.
            *cell = run.text.chars().next();
        }
    }
    cells
}

/// Whether `character` belongs to a word for double-click selection
/// (letters, digits, and the punctuation of paths, URLs, and options).
fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || "-_./~:@%+=#?&$".contains(character)
}

/// The columns of the word under `column` of `row` (`columns` wide), first
/// and last included. Over blank space or punctuation, just that cell.
#[must_use]
pub fn word_at(row: &TerminalRow, column: u16, columns: u16) -> (u16, u16) {
    let cells = cell_chars(row, columns);
    let in_word = |cell: &Option<char>| cell.is_some_and(is_word_char);
    // The second half of a wide character (`None` after a non-ASCII glyph)
    // belongs to that character.
    let wide_tail =
        |i: usize| i > 0 && cells[i].is_none() && cells[i - 1].is_some_and(|c| !c.is_ascii());
    let continues = |i: usize| in_word(&cells[i]) || wide_tail(i);
    let mut index = usize::from(column);
    if index >= cells.len() || !continues(index) {
        return (column, column);
    }
    if wide_tail(index) {
        index -= 1;
    }
    let mut first = index;
    while first > 0 && continues(first - 1) {
        first -= 1;
    }
    let mut last = index;
    while last + 1 < cells.len() && continues(last + 1) {
        last += 1;
    }
    let to_column = |i: usize| u16::try_from(i).unwrap_or(u16::MAX);
    (to_column(first), to_column(last))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value_objects::terminal_screen::{CellStyle, StyledRun};

    fn point(row: usize, column: u16) -> GridPoint {
        GridPoint { row, column }
    }

    fn row(runs: &[(u16, u16, &str)]) -> TerminalRow {
        TerminalRow {
            runs: runs
                .iter()
                .map(|&(column, width, text)| StyledRun {
                    column,
                    width,
                    text: text.to_owned(),
                    style: CellStyle::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn start_and_end_are_in_reading_order() {
        let forward = TerminalSelection {
            anchor: point(3, 5),
            head: point(4, 1),
        };
        assert_eq!((forward.start(), forward.end()), (point(3, 5), point(4, 1)));
        let backward = TerminalSelection {
            anchor: point(4, 1),
            head: point(3, 5),
        };
        assert_eq!(
            (backward.start(), backward.end()),
            (point(3, 5), point(4, 1))
        );
    }

    #[test]
    fn columns_on_covers_partial_first_and_last_rows() {
        let selection = TerminalSelection {
            anchor: point(10, 4),
            head: point(12, 2),
        };
        assert_eq!(selection.columns_on(9, 20), None);
        assert_eq!(selection.columns_on(10, 20), Some((4, 20)));
        assert_eq!(selection.columns_on(11, 20), Some((0, 20)));
        assert_eq!(selection.columns_on(12, 20), Some((0, 3)));
        assert_eq!(selection.columns_on(13, 20), None);
        assert_eq!(selection.columns_on(10, 0), None);
    }

    #[test]
    fn columns_on_a_single_row_and_beyond_the_grid() {
        let one_row = TerminalSelection {
            anchor: point(2, 7),
            head: point(2, 3),
        };
        assert_eq!(one_row.columns_on(2, 20), Some((3, 8)));
        let wide = TerminalSelection {
            anchor: point(2, 30),
            head: point(2, 40),
        };
        // After a resize the columns are clamped to the grid.
        assert_eq!(wide.columns_on(2, 20), Some((19, 20)));
    }

    #[test]
    fn word_at_finds_paths_and_stops_at_spaces() {
        let line = row(&[(0, 24, "git add src/main.rs -p")]);
        assert_eq!(word_at(&line, 0, 30), (0, 2));
        assert_eq!(word_at(&line, 10, 30), (8, 18));
        assert_eq!(word_at(&line, 20, 30), (20, 21));
        // Blank space: only that cell.
        assert_eq!(word_at(&line, 3, 30), (3, 3));
        assert_eq!(word_at(&line, 27, 30), (27, 27));
    }

    #[test]
    fn word_at_joins_runs_and_wide_characters() {
        let line = row(&[(0, 3, "abc"), (3, 2, "日"), (5, 2, "de"), (8, 1, "x")]);
        assert_eq!(word_at(&line, 1, 10), (0, 6));
        assert_eq!(word_at(&line, 4, 10), (0, 6));
        assert_eq!(word_at(&line, 8, 10), (8, 8));
        // Punctuation outside words is selected alone.
        let quoted = row(&[(0, 5, "(ab) ")]);
        assert_eq!(word_at(&quoted, 0, 10), (0, 0));
        assert_eq!(word_at(&quoted, 2, 10), (1, 2));
    }
}
