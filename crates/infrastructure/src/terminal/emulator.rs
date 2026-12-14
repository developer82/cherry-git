//! Terminal screen emulation: turns the bytes a program writes into a grid
//! of styled cells (with the `vt100` crate) and converts it to the domain
//! [`TerminalScreen`].

use std::num::NonZeroU16;

use cherry_git_domain::{
    CellStyle, CursorPosition, GridPoint, MouseEncoding, MouseReporting, MouseTracking,
    PromptPhase, PromptState, StyledRun, TerminalColor, TerminalRow, TerminalScreen, TerminalSize,
};

/// Rows of history kept above the live screen.
pub(crate) const SCROLLBACK_ROWS: usize = 5_000;

/// Answers the queries programs send to the terminal (they wait for a
/// reply), collecting the replies to be written back to the program, and
/// follows shell integration marks.
#[derive(Default)]
struct Replies {
    pending: Vec<u8>,
    marks: PromptMarks,
    /// The program rang the bell or asked for a desktop notification
    /// since the last [`Vt100Screen::take_alert`].
    alert: bool,
}

/// Whether OSC `params` ask the terminal for a desktop notification:
/// `OSC 9 ; text` (iTerm2; `OSC 9 ; 4 ; …` is a progress report instead)
/// or `OSC 777 ; notify ; title ; body` (rxvt, used by many programs).
fn is_notification(params: &[&[u8]]) -> bool {
    match params {
        [b"9", rest @ ..] => !matches!(rest.first(), Some(&b"4")),
        [b"777", b"notify", ..] => true,
        _ => false,
    }
}

/// Shell integration (OSC 133) state. Rows are counted from the first row
/// the terminal ever had ("absolute" rows), so they stay right while
/// output scrolls.
#[derive(Debug, Default)]
struct PromptMarks {
    phase: MarkPhase,
    prompts_shown: u64,
    commands_finished: u64,
    last_exit_code: Option<i32>,
    /// Rows dropped from the top of a full history.
    discarded_rows: usize,
    /// Absolute row of the top visible live row, as of the last update.
    top_row: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum MarkPhase {
    #[default]
    Unknown,
    Prompt,
    /// Typed input starts at this absolute row and column; `None` once it
    /// can no longer be located (the screen was cleared).
    Input(Option<(usize, u16)>),
    Running,
}

impl PromptMarks {
    /// Handles OSC 133 `params` (`["133", "A"]`, `["133", "D", "0"]`, …).
    fn handle(&mut self, screen: &mut vt100::Screen, params: &[&[u8]]) {
        let Some((&[mark, ..], rest)) = params
            .split_first()
            .filter(|(first, _)| **first == b"133")
            .and_then(|(_, rest)| rest.split_first())
        else {
            return;
        };
        match mark {
            b'A' => {
                self.phase = MarkPhase::Prompt;
                self.prompts_shown += 1;
            }
            b'B' => {
                let _ = self.update_top_row(screen);
                let (row, column) = screen.cursor_position();
                self.phase = MarkPhase::Input(Some((self.top_row + usize::from(row), column)));
            }
            b'C' => self.phase = MarkPhase::Running,
            b'D' => {
                self.commands_finished += 1;
                self.last_exit_code = rest
                    .first()
                    .and_then(|code| std::str::from_utf8(code).ok())
                    .and_then(|code| code.trim().parse().ok());
            }
            _ => {}
        }
    }

    /// Recomputes the absolute row of the top visible live row.
    /// Returns the number of history rows.
    fn update_top_row(&mut self, screen: &mut vt100::Screen) -> usize {
        let history = history_rows(screen);
        self.top_row = self.discarded_rows + history;
        history
    }

    /// The domain view, for a screen whose top live row is `top_row` and
    /// that is scrolled back `scrollback_offset` rows.
    fn state(&self, rows: u16, scrollback_offset: usize) -> PromptState {
        let phase = match self.phase {
            MarkPhase::Unknown => PromptPhase::Unknown,
            MarkPhase::Prompt => PromptPhase::Prompt,
            MarkPhase::Running => PromptPhase::Running,
            MarkPhase::Input(start) => PromptPhase::Input {
                start: start
                    .filter(|_| scrollback_offset == 0)
                    .and_then(|(row, column)| {
                        let visible = row.checked_sub(self.top_row)?;
                        let visible = u16::try_from(visible).ok().filter(|row| *row < rows)?;
                        Some(CursorPosition {
                            row: visible,
                            column,
                        })
                    }),
            },
        };
        PromptState {
            phase,
            prompts_shown: self.prompts_shown,
            commands_finished: self.commands_finished,
            last_exit_code: self.last_exit_code,
        }
    }
}

/// Number of rows in the history above the live screen.
fn history_rows(screen: &mut vt100::Screen) -> usize {
    let view = screen.scrollback();
    // Clamped to the history length by vt100.
    screen.set_scrollback(usize::MAX);
    let rows = screen.scrollback();
    screen.set_scrollback(view);
    rows
}

impl vt100::Callbacks for Replies {
    fn unhandled_osc(&mut self, screen: &mut vt100::Screen, params: &[&[u8]]) {
        if is_notification(params) {
            self.alert = true;
        }
        self.marks.handle(screen, params);
    }

    fn audible_bell(&mut self, _screen: &mut vt100::Screen) {
        self.alert = true;
    }

    fn on_scroll(&mut self, _contents: vt100::capture::RowContents<'_>, alternate_screen: bool) {
        if !alternate_screen {
            self.marks.discarded_rows += 1;
        }
    }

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
    /// Rows of history above the live screen, as of the last change.
    history_rows: usize,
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
            history_rows: 0,
        }
    }

    /// Applies program output; returns replies to send back to the program
    /// (empty when there are none).
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.process(bytes);
        self.update_top_row();
        std::mem::take(&mut self.parser.callbacks_mut().pending)
    }

    /// Changes the grid size.
    pub fn resize(&mut self, size: TerminalSize) {
        let (rows, cols) = dimensions(size);
        self.parser.set_size(rows, cols);
        self.update_top_row();
    }

    fn update_top_row(&mut self) {
        let (screen, callbacks) = self.parser.screen_and_callbacks_mut();
        self.history_rows = callbacks.marks.update_top_row(screen);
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

    /// Absolute index of the first visible row (see
    /// `TerminalScreen::first_row`).
    fn first_visible_row(&self) -> usize {
        let screen = self.parser.screen();
        if screen.alternate_screen() {
            return 0;
        }
        self.parser
            .callbacks()
            .marks
            .top_row
            .saturating_sub(screen.scrollback())
    }

    /// The text of the cells from `start` to `end` (both included, in
    /// absolute rows), wherever they are: on the screen or in the history.
    /// Rows end with a line break unless the text wrapped onto the next
    /// row; trailing blanks and trailing line breaks are dropped. Rows no
    /// longer kept are skipped.
    pub fn text_between(&mut self, start: GridPoint, end: GridPoint) -> String {
        let alternate = self.parser.screen().alternate_screen();
        let top_row = self.parser.callbacks().marks.top_row;
        let screen = self.parser.screen_mut();
        let (rows, columns) = screen.size();
        let (rows, columns) = (usize::from(rows.get()), columns.get());
        let view = screen.scrollback();
        let mut text = String::new();
        for row in start.row..=end.row {
            // The scrollback offset that shows `row`, and its visible index.
            let (offset, visible) = if alternate || row >= top_row {
                (0, row - if alternate { 0 } else { top_row })
            } else {
                (top_row - row, 0)
            };
            screen.set_scrollback(offset);
            // Clamped to the history length by vt100: the row is gone.
            if screen.scrollback() != offset || visible >= rows {
                continue;
            }
            let first = if row == start.row { start.column } else { 0 };
            let last = if row == end.row {
                end.column.saturating_add(1).min(columns)
            } else {
                columns
            };
            let line = screen
                .rows(first, last.saturating_sub(first))
                .nth(visible)
                .unwrap_or_default();
            let visible = u16::try_from(visible).unwrap_or(u16::MAX);
            let wrapped = screen.row_wrapped(visible) && last == columns;
            if wrapped {
                text.push_str(&line);
            } else {
                text.push_str(line.trim_end());
            }
            if row != end.row && !wrapped {
                text.push('\n');
            }
        }
        screen.set_scrollback(view);
        // Blank rows at the end of the selection add nothing.
        let kept = text.trim_end_matches('\n').len();
        text.truncate(kept);
        text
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
        // Typed input can no longer be located; the shell redraws its
        // prompt (with new marks).
        let marks = &mut self.parser.callbacks_mut().marks;
        if let MarkPhase::Input(_) = marks.phase {
            marks.phase = MarkPhase::Input(None);
        }
        self.update_top_row();
    }

    /// Whether the program rang the bell or asked for a desktop
    /// notification since the last call.
    pub fn take_alert(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().alert)
    }

    /// The program's exit code, once it ended.
    pub fn exit_code(&self) -> Option<u32> {
        self.exit_code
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
            mouse_reporting: mouse_reporting(screen),
            scrollback_offset,
            history_rows: self.history_rows,
            first_row: self.first_visible_row(),
            exit_code: self.exit_code,
            prompt: self
                .parser
                .callbacks()
                .marks
                .state(rows.get(), scrollback_offset),
        }
    }
}

/// The mouse events the program asked for, or `None` when it did not.
fn mouse_reporting(screen: &vt100::Screen) -> Option<MouseReporting> {
    let tracking = match screen.mouse_protocol_mode() {
        vt100::MouseProtocolMode::None => return None,
        vt100::MouseProtocolMode::Press => MouseTracking::Press,
        vt100::MouseProtocolMode::PressRelease => MouseTracking::PressRelease,
        vt100::MouseProtocolMode::ButtonMotion => MouseTracking::ButtonMotion,
        vt100::MouseProtocolMode::AnyMotion => MouseTracking::AnyMotion,
    };
    let encoding = match screen.mouse_protocol_encoding() {
        vt100::MouseProtocolEncoding::Default => MouseEncoding::Default,
        vt100::MouseProtocolEncoding::Utf8 => MouseEncoding::Utf8,
        vt100::MouseProtocolEncoding::Sgr => MouseEncoding::Sgr,
    };
    Some(MouseReporting { tracking, encoding })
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
        let reporting = |tracking, encoding| Some(MouseReporting { tracking, encoding });
        assert_eq!(
            snapshot.mouse_reporting,
            reporting(MouseTracking::PressRelease, MouseEncoding::Default)
        );
        assert!(!snapshot.alternate_screen);
        let sgr = screen_with(b"\x1b[?1002h\x1b[?1006h");
        assert_eq!(
            sgr.snapshot().mouse_reporting,
            reporting(MouseTracking::ButtonMotion, MouseEncoding::Sgr)
        );
        let utf8 = screen_with(b"\x1b[?1003h\x1b[?1005h");
        assert_eq!(
            utf8.snapshot().mouse_reporting,
            reporting(MouseTracking::AnyMotion, MouseEncoding::Utf8)
        );
        let x10 = screen_with(b"\x1b[?9h");
        assert_eq!(
            x10.snapshot().mouse_reporting,
            reporting(MouseTracking::Press, MouseEncoding::Default)
        );
        assert_eq!(screen_with(b"").snapshot().mouse_reporting, None);
        let alternate = screen_with(b"\x1b[?1049h");
        assert!(alternate.snapshot().alternate_screen);
    }

    #[test]
    fn scrollback_moves_the_view_and_hides_the_cursor() {
        let mut screen = screen_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        assert_eq!(row_text(&screen, 0), "3");
        assert_eq!(screen.snapshot().history_rows, 2);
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
        // The alternate screen has no history; leaving it restores it.
        screen.feed(b"\x1b[?1049h");
        assert_eq!(screen.snapshot().history_rows, 0);
        screen.feed(b"\x1b[?1049l");
        assert_eq!(screen.snapshot().history_rows, 2);
    }

    fn point(row: usize, column: u16) -> GridPoint {
        GridPoint { row, column }
    }

    #[test]
    fn first_row_counts_rows_since_the_start() {
        let mut screen = screen_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        // Four visible rows; two scrolled into history.
        assert_eq!(screen.snapshot().first_row, 2);
        screen.scroll(1);
        assert_eq!(screen.snapshot().first_row, 1);
        screen.scroll_to_bottom();
        screen.feed(b"\x1b[?1049h");
        assert_eq!(screen.snapshot().first_row, 0);
    }

    #[test]
    fn text_between_reads_the_screen_and_the_history() {
        let mut screen = screen_with(b"one   \r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
        // Rows 0-1 are in history ("one", "two"); 2-5 visible.
        assert_eq!(
            screen.text_between(point(0, 0), point(5, 1)),
            "one\ntwo\nthree\nfour\nfive\nsi"
        );
        assert_eq!(screen.text_between(point(1, 1), point(2, 2)), "wo\nthr");
        assert_eq!(screen.text_between(point(4, 2), point(4, 2)), "v");
        // The view is left where it was.
        screen.scroll(1);
        let _ = screen.text_between(point(0, 0), point(5, 0));
        assert_eq!(screen.snapshot().scrollback_offset, 1);
        // Rows past the end are skipped.
        assert_eq!(screen.text_between(point(5, 0), point(9, 5)), "six");
    }

    #[test]
    fn text_between_joins_wrapped_rows() {
        // Ten columns: the first line wraps onto the second row.
        let mut screen = Vt100Screen::new(TerminalSize::new(4, 10));
        screen.feed(b"abcdefghijkl\r\nxy");
        assert_eq!(
            screen.text_between(point(0, 0), point(2, 9)),
            "abcdefghijkl\nxy"
        );
        assert_eq!(screen.text_between(point(0, 8), point(1, 0)), "ijk");
    }

    #[test]
    fn text_between_reads_the_alternate_screen() {
        let mut screen = screen_with(b"main\x1b[?1049h\x1b[Hfull");
        assert_eq!(screen.text_between(point(0, 0), point(0, 3)), "full");
    }

    #[test]
    fn clear_erases_screen_and_history() {
        let mut screen = screen_with(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        screen.clear();
        let snapshot = screen.snapshot();
        assert_eq!(snapshot.history_rows, 0);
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

    fn prompt(screen: &Vt100Screen) -> PromptState {
        screen.snapshot().prompt
    }

    fn input_start(screen: &Vt100Screen) -> Option<(u16, u16)> {
        match prompt(screen).phase {
            PromptPhase::Input { start } => start.map(|start| (start.row, start.column)),
            _ => None,
        }
    }

    #[test]
    fn without_marks_the_phase_is_unknown() {
        let screen = screen_with(b"$ ");
        assert_eq!(prompt(&screen), PromptState::default());
        assert!(!prompt(&screen).is_integrated());
    }

    #[test]
    fn prompt_marks_locate_the_typed_input() {
        let screen = screen_with(b"\x1b]133;A\x07~/repo $ \x1b]133;B\x07");
        assert!(prompt(&screen).is_integrated());
        assert_eq!(prompt(&screen).prompts_shown, 1);
        assert_eq!(input_start(&screen), Some((0, 9)));
    }

    #[test]
    fn st_terminated_marks_are_understood() {
        let screen = screen_with(b"\x1b]133;A\x1b\\C:\\>\x1b]133;B\x1b\\");
        assert_eq!(input_start(&screen), Some((0, 4)));
    }

    #[test]
    fn commands_run_and_finish_with_exit_codes() {
        let mut screen = screen_with(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        screen.feed(b"false\r\n\x1b]133;C\x07");
        assert_eq!(prompt(&screen).phase, PromptPhase::Running);
        screen.feed(b"\x1b]133;D;1\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        let state = prompt(&screen);
        assert_eq!(state.commands_finished, 1);
        assert_eq!(state.last_exit_code, Some(1));
        assert_eq!(state.prompts_shown, 2);
        assert_eq!(input_start(&screen), Some((1, 2)));
        // cmd reports no exit code.
        screen.feed(b"\x1b]133;D\x07");
        assert_eq!(prompt(&screen).commands_finished, 2);
        assert_eq!(prompt(&screen).last_exit_code, None);
    }

    #[test]
    fn the_input_start_follows_scrolling() {
        // Four rows: the prompt on the last row, then output scrolls it up.
        let mut screen = screen_with(b"\r\n\r\n\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(input_start(&screen), Some((3, 2)));
        screen.feed(b"\r\n");
        assert_eq!(input_start(&screen), Some((2, 2)));
        screen.feed(b"\r\n\r\n\r\n");
        // Scrolled off the top: no longer locatable.
        assert_eq!(input_start(&screen), None);
    }

    #[test]
    fn the_input_start_survives_a_full_history() {
        let mut screen = Vt100Screen::new(TerminalSize::new(2, 10));
        for _ in 0..SCROLLBACK_ROWS + 5 {
            screen.feed(b"x\r\n");
        }
        screen.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(input_start(&screen), Some((1, 2)));
        screen.feed(b"\r\n");
        assert_eq!(input_start(&screen), Some((0, 2)));
    }

    #[test]
    fn the_input_start_is_hidden_while_viewing_history() {
        let mut screen = screen_with(b"a\r\nb\r\nc\r\nd\r\ne\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        screen.scroll(1);
        assert_eq!(prompt(&screen).phase, PromptPhase::Input { start: None });
        screen.scroll_to_bottom();
        assert!(input_start(&screen).is_some());
    }

    #[test]
    fn clearing_forgets_the_input_start_until_the_next_prompt() {
        let mut screen = screen_with(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        screen.clear();
        assert_eq!(prompt(&screen).phase, PromptPhase::Input { start: None });
        screen.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(input_start(&screen), Some((0, 2)));
    }

    #[test]
    fn other_osc_sequences_are_ignored() {
        let screen = screen_with(b"\x1b]7;file:///tmp\x07\x1b]133\x07\x1b]133;Z\x07");
        assert_eq!(prompt(&screen), PromptState::default());
    }

    #[test]
    fn the_bell_and_notifications_are_alerts_taken_once() {
        let mut screen = Vt100Screen::new(TerminalSize::new(4, 20));
        screen.feed(b"working");
        assert!(!screen.take_alert());
        screen.feed(b"\x07");
        assert!(screen.take_alert());
        assert!(!screen.take_alert());
        screen.feed(b"\x1b]9;Claude needs your permission\x07");
        assert!(screen.take_alert());
        screen.feed(b"\x1b]777;notify;Codex;Done\x1b\\");
        assert!(screen.take_alert());
    }

    #[test]
    fn progress_reports_and_titles_are_not_alerts() {
        let mut screen = Vt100Screen::new(TerminalSize::new(4, 20));
        screen.feed(b"\x1b]9;4;1;50\x07\x1b]0;title\x07\x1b]777;other\x07");
        assert!(!screen.take_alert());
    }

    #[test]
    fn the_exit_code_is_kept() {
        let mut screen = Vt100Screen::new(TerminalSize::new(4, 20));
        assert_eq!(screen.exit_code(), None);
        screen.set_exit_code(3);
        assert_eq!(screen.exit_code(), Some(3));
    }
}
