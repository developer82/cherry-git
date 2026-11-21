//! Terminal screen emulation: turns the bytes a program writes into a grid
//! of styled cells (with the `vt100` crate) and converts it to the domain
//! [`TerminalScreen`].

use std::num::NonZeroU16;

use cherry_git_domain::{
    CellStyle, CursorPosition, StyledRun, TerminalColor, TerminalRow, TerminalScreen, TerminalSize,
};

/// Rows of history kept above the live screen.
pub(crate) const SCROLLBACK_ROWS: usize = 5_000;

/// Answers the queries programs send to the terminal (they wait for a
/// reply), collecting the replies to be written back to the program.
#[derive(Default)]
struct Replies {
    pending: Vec<u8>,
}

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first_intermediate: Option<u8>,
        _second_intermediate: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        let first_param = params.first().and_then(|param| param.first()).copied();
        match (first_intermediate, command, first_param) {
            // Device status report: "terminal OK".
            (None, 'n', Some(5)) => self.pending.extend_from_slice(b"\x1b[0n"),
            // Cursor position report (1-based).
            (None, 'n', Some(6)) => {
                let (row, column) = screen.cursor_position();
                self.pending
                    .extend_from_slice(format!("\x1b[{};{}R", row + 1, column + 1).as_bytes());
            }
            // Primary device attributes: a VT220-class terminal.
            (None, 'c', None | Some(0)) => self.pending.extend_from_slice(b"\x1b[?62;22c"),
            _ => {}
        }
    }
}

/// The emulated screen of one terminal session.
pub(crate) struct Vt100Screen {
    parser: vt100::Parser<Replies>,
    exit_code: Option<u32>,
}

impl Vt100Screen {
    /// A blank screen of `size` with [`SCROLLBACK_ROWS`] rows of history.
    pub fn new(size: TerminalSize) -> Self {
        let (rows, cols) = dimensions(size);
        Self {
            parser: vt100::Parser::new_with_callbacks(
                rows,
                cols,
                SCROLLBACK_ROWS,
                Replies::default(),
            ),
            exit_code: None,
        }
    }

    /// Applies program output; returns replies to send back to the program
    /// (empty when there are none).
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.process(bytes);
        std::mem::take(&mut self.parser.callbacks_mut().pending)
    }

    /// Changes the grid size.
    pub fn resize(&mut self, size: TerminalSize) {
        let (rows, cols) = dimensions(size);
        self.parser.set_size(rows, cols);
    }

    /// Scrolls the view `rows` rows back into history (negative: towards
    /// the live screen), stopping at both ends.
    pub fn scroll(&mut self, rows: i32) {
        let screen = self.parser.screen_mut();
        let current = screen.scrollback();
        let magnitude = usize::try_from(rows.unsigned_abs()).unwrap_or(usize::MAX);
        let target = if rows >= 0 {
            current.saturating_add(magnitude)
        } else {
            current.saturating_sub(magnitude)
        };
        // Clamped to the history length by vt100.
        screen.set_scrollback(target);
    }

    /// Returns the view to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.parser.screen_mut().set_scrollback(0);
    }

    /// Erases the visible screen and the history (cursor to the top). Does
    /// nothing while a full-screen program uses the alternate screen.
    pub fn clear(&mut self) {
        if self.parser.screen().alternate_screen() {
            return;
        }
        self.parser.process(b"\x1b[H\x1b[2J");
        self.parser.screen_mut().clear_scrollback();
    }

    /// Records that the shell exited with `code`.
    pub fn set_exit_code(&mut self, code: u32) {
        self.exit_code = Some(code);
    }

    /// What the terminal currently shows.
    pub fn snapshot(&self) -> TerminalScreen {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let scrollback_offset = screen.scrollback();
        let cursor = (scrollback_offset == 0 && !screen.hide_cursor()).then(|| {
            let (row, column) = screen.cursor_position();
            CursorPosition { row, column }
        });
        TerminalScreen {
            rows: (0..rows.get())
                .map(|row| row_runs(screen, row, cols.get()))
                .collect(),
            cursor,
            application_cursor: screen.application_cursor(),
            bracketed_paste: screen.bracketed_paste(),
            alternate_screen: screen.alternate_screen(),
            mouse_reporting: screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None,
            scrollback_offset,
            exit_code: self.exit_code,
        }
    }
}

fn dimensions(size: TerminalSize) -> (NonZeroU16, NonZeroU16) {
    // `TerminalSize` keeps both dimensions above zero.
    (
        NonZeroU16::new(size.rows()).unwrap_or(NonZeroU16::MIN),
        NonZeroU16::new(size.cols()).unwrap_or(NonZeroU16::MIN),
    )
}

/// The styled runs of visible row `row`, with trailing blank cells in the
/// default style left out.
fn row_runs(screen: &vt100::Screen, row: u16, cols: u16) -> TerminalRow {
    let mut runs: Vec<StyledRun> = Vec::new();
    for column in 0..cols {
        let Some(cell) = screen.cell(row, column) else {
            break;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let style = cell_style(cell);
        let width = if cell.is_wide() { 2 } else { 1 };
        let text = if cell.has_contents() {
            cell.contents()
        } else {
            " "
        };
        match runs.last_mut() {
            // Runs never mix ASCII and other text: each non-ASCII glyph
            // gets its own run, so it is placed exactly on its cell even
            // when the font draws it wider or narrower.
            Some(run)
                if run.style == style
                    && run.column + run.width == column
                    && text.is_ascii()
                    && run.text.is_ascii() =>
            {
                run.text.push_str(text);
                run.width += width;
            }
            _ => runs.push(StyledRun {
                column,
                width,
                text: text.to_owned(),
                style,
            }),
        }
    }
    trim_trailing_blanks(&mut runs);
    TerminalRow { runs }
}

/// Removes blank cells at the end of the row that draw nothing.
fn trim_trailing_blanks(runs: &mut Vec<StyledRun>) {
    while let Some(run) = runs.last_mut() {
        if !draws_blank_as_nothing(&run.style) {
            return;
        }
        let trimmed = run.text.trim_end_matches(' ');
        let removed = run.text.len() - trimmed.len();
        if removed == 0 {
            return;
        }
        if trimmed.is_empty() {
            runs.pop();
        } else {
            run.text.truncate(trimmed.len());
            // Spaces are one byte and one cell each.
            run.width -= u16::try_from(removed).unwrap_or(run.width);
            return;
        }
    }
}

/// Whether a blank cell in `style` looks the same as no cell at all.
fn draws_blank_as_nothing(style: &CellStyle) -> bool {
    style.background == TerminalColor::Default && !style.inverse && !style.underline
}

fn cell_style(cell: &vt100::Cell) -> CellStyle {
    CellStyle {
        foreground: color(cell.fgcolor()),
        background: color(cell.bgcolor()),
        bold: cell.bold(),
        dim: cell.dim(),
        italic: cell.italic(),
        underline: cell.underline(),
        inverse: cell.inverse(),
    }
}

fn color(color: vt100::Color) -> TerminalColor {
    match color {
        vt100::Color::Default => TerminalColor::Default,
        vt100::Color::Idx(index) => TerminalColor::from_indexed(index),
        vt100::Color::Rgb(red, green, blue) => TerminalColor::Rgb(red, green, blue),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen_with(bytes: &[u8]) -> Vt100Screen {
        let mut screen = Vt100Screen::new(TerminalSize::new(4, 20));
        screen.feed(bytes);
        screen
    }

    fn row_text(screen: &Vt100Screen, row: usize) -> String {
        screen.snapshot().rows[row].text()
    }

    #[test]
    fn plain_text_becomes_one_default_run_per_row() {
        let screen = screen_with(b"hello\r\nworld");
        let snapshot = screen.snapshot();
        assert_eq!(snapshot.rows.len(), 4);
        assert_eq!(snapshot.rows[0].runs.len(), 1);
        assert_eq!(snapshot.rows[0].runs[0].text, "hello");
        assert_eq!(snapshot.rows[0].runs[0].style, CellStyle::default());
        assert_eq!(row_text(&screen, 1), "world");
        assert!(snapshot.rows[2].runs.is_empty());
        assert_eq!(snapshot.cursor, Some(CursorPosition { row: 1, column: 5 }));
    }

    #[test]
    fn colors_and_attributes_split_runs() {
        let screen = screen_with(b"a\x1b[1;31mbc\x1b[0;4;38;5;196;48;2;1;2;3md\x1b[m");
        let runs = &screen.snapshot().rows[0].runs;
        assert_eq!(runs.len(), 3);
        assert_eq!(
            (runs[1].column, runs[1].width, runs[1].text.as_str()),
            (1, 2, "bc")
        );
        assert!(runs[1].style.bold);
        assert_eq!(runs[1].style.foreground, TerminalColor::Ansi(1));
        assert_eq!(runs[2].style.foreground, TerminalColor::Rgb(255, 0, 0));
        assert_eq!(runs[2].style.background, TerminalColor::Rgb(1, 2, 3));
        assert!(runs[2].style.underline);
    }

    #[test]
    fn dim_italic_and_inverse_are_reported() {
        let screen = screen_with(b"\x1b[2;3;7mx");
        let style = screen.snapshot().rows[0].runs[0].style;
        assert!(style.dim && style.italic && style.inverse);
    }

    #[test]
    fn gaps_start_new_runs_and_colored_blanks_are_kept() {
        let screen = screen_with(b"ab\x1b[1;6Hc\x1b[44m  \x1b[m   ");
        let runs = &screen.snapshot().rows[0].runs;
        // "ab" + gap of default blanks + "c", then a blue background run;
        // trailing default blanks are dropped.
        assert_eq!(runs[0].text, "ab   c");
        assert_eq!(runs[1].text, "  ");
        assert_eq!(runs[1].style.background, TerminalColor::Ansi(4));
        assert_eq!(runs.len(), 2);
    }

    #[test]
    fn wide_and_other_non_ascii_characters_get_their_own_runs() {
        let screen = screen_with("a界é─xy".as_bytes());
        let runs: Vec<_> = screen.snapshot().rows[0]
            .runs
            .iter()
            .map(|run| (run.column, run.width, run.text.clone()))
            .collect();
        assert_eq!(
            runs,
            [
                (0, 1, "a".to_owned()),
                (1, 2, "界".to_owned()),
                (3, 1, "é".to_owned()),
                (4, 1, "─".to_owned()),
                (5, 2, "xy".to_owned()),
            ]
        );
    }

    #[test]
    fn hidden_cursor_and_terminal_modes_are_reported() {
        let screen = screen_with(b"\x1b[?25l\x1b[?1h\x1b[?2004h\x1b[?1000h");
        let snapshot = screen.snapshot();
        assert_eq!(snapshot.cursor, None);
        assert!(snapshot.application_cursor);
        assert!(snapshot.bracketed_paste);
        assert!(snapshot.mouse_reporting);
        assert!(!snapshot.alternate_screen);
        let alternate = screen_with(b"\x1b[?1049h");
        assert!(alternate.snapshot().alternate_screen);
    }

    #[test]
    fn scrollback_moves_the_view_and_hides_the_cursor() {
        let mut screen = screen_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        assert_eq!(row_text(&screen, 0), "3");
        screen.scroll(1);
        let snapshot = screen.snapshot();
        assert_eq!(snapshot.scrollback_offset, 1);
        assert_eq!(snapshot.rows[0].text(), "2");
        assert_eq!(snapshot.cursor, None);
        screen.scroll(100);
        assert_eq!(screen.snapshot().scrollback_offset, 2);
        screen.scroll(-1);
        assert_eq!(screen.snapshot().scrollback_offset, 1);
        screen.scroll(-100);
        assert_eq!(screen.snapshot().scrollback_offset, 0);
        screen.scroll(2);
        screen.scroll_to_bottom();
        assert_eq!(screen.snapshot().scrollback_offset, 0);
    }

    #[test]
    fn clear_erases_screen_and_history() {
        let mut screen = screen_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        screen.clear();
        let snapshot = screen.snapshot();
        assert!(snapshot.rows.iter().all(|row| row.runs.is_empty()));
        assert_eq!(snapshot.cursor, Some(CursorPosition { row: 0, column: 0 }));
        screen.scroll(5);
        assert_eq!(screen.snapshot().scrollback_offset, 0);
    }

    #[test]
    fn clear_leaves_full_screen_programs_alone() {
        let mut screen = screen_with(b"\x1b[?1049hvim");
        screen.clear();
        assert_eq!(row_text(&screen, 0), "vim");
    }

    #[test]
    fn resize_changes_the_grid() {
        let mut screen = screen_with(b"");
        screen.resize(TerminalSize::new(6, 30));
        assert_eq!(screen.snapshot().rows.len(), 6);
        screen.feed(&[b'x'; 25]);
        assert_eq!(row_text(&screen, 0).len(), 25);
    }

    #[test]
    fn status_queries_are_answered() {
        let mut screen = screen_with(b"ab");
        assert_eq!(screen.feed(b"\x1b[6n"), b"\x1b[1;3R");
        assert_eq!(screen.feed(b"\x1b[5n"), b"\x1b[0n");
        assert_eq!(screen.feed(b"\x1b[c"), b"\x1b[?62;22c");
        assert_eq!(screen.feed(b"\x1b[0c"), b"\x1b[?62;22c");
        assert!(screen.feed(b"\x1b[>c").is_empty());
        assert!(screen.feed(b"plain").is_empty());
    }

    #[test]
    fn exit_code_is_reported() {
        let mut screen = screen_with(b"");
        assert_eq!(screen.snapshot().exit_code, None);
        screen.set_exit_code(3);
        assert_eq!(screen.snapshot().exit_code, Some(3));
    }
}
