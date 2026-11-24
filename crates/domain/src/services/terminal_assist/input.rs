//! Reading what the user typed at the shell prompt.

use crate::value_objects::terminal_assist::AssistTrigger;
use crate::value_objects::terminal_screen::{PromptPhase, TerminalRow, TerminalScreen};

/// Spaces in a row that separate typed input from a right-aligned prompt
/// (zsh `RPROMPT`).
const RIGHT_PROMPT_GAP: &str = "   ";

/// The text typed at the shell prompt, read from the screen: from the
/// input-start mark to the cursor row, with a right-aligned prompt after
/// the cursor left out. `None` when the shell is not waiting for input (no
/// shell integration, a command or full-screen program is running, or the
/// view is scrolled into history).
#[must_use]
pub fn typed_input(screen: &TerminalScreen) -> Option<String> {
    if screen.alternate_screen || screen.scrollback_offset > 0 {
        return None;
    }
    let PromptPhase::Input { start: Some(start) } = screen.prompt.phase else {
        return None;
    };
    let cursor = screen.cursor?;
    if (cursor.row, cursor.column) < (start.row, start.column) {
        return None;
    }
    let mut cells: Vec<(u16, u16, char)> = Vec::new();
    for row_index in start.row..=cursor.row {
        let row = screen.rows.get(usize::from(row_index))?;
        let from = if row_index == start.row {
            start.column
        } else {
            0
        };
        cells.extend(
            row_cells(row)
                .into_iter()
                .filter(|&(column, _)| column >= from)
                .map(|(column, character)| (row_index, column, character)),
        );
    }
    let text: String = cells.iter().map(|&(_, _, character)| character).collect();
    // The right prompt starts after a wide gap at or after the cursor.
    let at_cursor = cells
        .iter()
        .position(|&(row, column, _)| row == cursor.row && column >= cursor.column)
        .unwrap_or(cells.len());
    let byte_at_cursor: usize = cells[..at_cursor]
        .iter()
        .map(|&(_, _, character)| character.len_utf8())
        .sum();
    let end = text[byte_at_cursor..]
        .find(RIGHT_PROMPT_GAP)
        .map_or(text.len(), |offset| byte_at_cursor + offset);
    Some(text[..end].trim_end().to_owned())
}

/// Each character of `row` with the column it starts at (gaps between runs
/// become spaces).
fn row_cells(row: &TerminalRow) -> Vec<(u16, char)> {
    let mut cells = Vec::new();
    let mut column = 0;
    for run in &row.runs {
        while column < run.column {
            cells.push((column, ' '));
            column += 1;
        }
        if run.text.is_ascii() {
            for (offset, character) in (0u16..).zip(run.text.chars()) {
                cells.push((run.column + offset, character));
            }
        } else {
            // A non-ASCII run is one glyph (possibly two cells wide).
            cells.extend(run.text.chars().map(|character| (run.column, character)));
        }
        column = run.column + run.width;
    }
    cells
}

/// The request in `line` when it starts with `trigger` (spaces before the
/// trigger are allowed): the rest of the line, trimmed. `None` when the line
/// is an ordinary command.
#[must_use]
pub fn assist_request(line: &str, trigger: AssistTrigger) -> Option<&str> {
    line.trim_start()
        .strip_prefix(trigger.character())
        .map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value_objects::terminal_screen::{
        CellStyle, CursorPosition, PromptState, StyledRun,
    };

    fn row(runs: &[(u16, &str)]) -> TerminalRow {
        TerminalRow {
            runs: runs
                .iter()
                .map(|&(column, text)| StyledRun {
                    column,
                    width: u16::try_from(text.chars().count()).unwrap()
                        * if text.is_ascii() { 1 } else { 2 },
                    text: text.to_owned(),
                    style: CellStyle::default(),
                })
                .collect(),
        }
    }

    fn screen(rows: Vec<TerminalRow>, start: (u16, u16), cursor: (u16, u16)) -> TerminalScreen {
        TerminalScreen {
            rows,
            cursor: Some(CursorPosition {
                row: cursor.0,
                column: cursor.1,
            }),
            prompt: PromptState {
                phase: PromptPhase::Input {
                    start: Some(CursorPosition {
                        row: start.0,
                        column: start.1,
                    }),
                },
                prompts_shown: 1,
                ..PromptState::default()
            },
            ..TerminalScreen::default()
        }
    }

    #[test]
    fn reads_the_text_after_the_prompt() {
        let screen = screen(
            vec![row(&[(0, "~/repo $ # list branches")])],
            (0, 9),
            (0, 24),
        );
        assert_eq!(typed_input(&screen).as_deref(), Some("# list branches"));
    }

    #[test]
    fn empty_input_is_an_empty_string() {
        let screen = screen(vec![row(&[(0, "~/repo $")])], (0, 9), (0, 9));
        assert_eq!(typed_input(&screen).as_deref(), Some(""));
    }

    #[test]
    fn wrapped_input_spans_rows() {
        let screen = screen(
            vec![row(&[(0, "$ # undo the")]), row(&[(0, "last commit")])],
            (0, 2),
            (1, 11),
        );
        assert_eq!(
            typed_input(&screen).as_deref(),
            Some("# undo thelast commit")
        );
    }

    #[test]
    fn right_prompt_after_the_cursor_is_left_out() {
        let screen = screen(
            vec![row(&[(0, "$ # status"), (30, "main 10:32")])],
            (0, 2),
            (0, 10),
        );
        assert_eq!(typed_input(&screen).as_deref(), Some("# status"));
    }

    #[test]
    fn text_after_the_cursor_is_kept_when_there_is_no_gap() {
        let screen = screen(vec![row(&[(0, "$ # show log")])], (0, 2), (0, 5));
        assert_eq!(typed_input(&screen).as_deref(), Some("# show log"));
    }

    #[test]
    fn wide_characters_are_read_once() {
        let screen = screen(
            vec![row(&[(0, "$ # "), (4, "日"), (6, "本")])],
            (0, 2),
            (0, 8),
        );
        assert_eq!(typed_input(&screen).as_deref(), Some("# 日本"));
    }

    #[test]
    fn nothing_is_read_without_an_input_phase() {
        let mut screen = screen(vec![row(&[(0, "$ #")])], (0, 2), (0, 3));
        screen.prompt.phase = PromptPhase::Running;
        assert_eq!(typed_input(&screen), None);
        screen.prompt.phase = PromptPhase::Input { start: None };
        assert_eq!(typed_input(&screen), None);
    }

    #[test]
    fn nothing_is_read_on_the_alternate_screen_or_in_history() {
        let mut alternate = screen(vec![row(&[(0, "$ #")])], (0, 2), (0, 3));
        alternate.alternate_screen = true;
        assert_eq!(typed_input(&alternate), None);
        let mut history = screen(vec![row(&[(0, "$ #")])], (0, 2), (0, 3));
        history.scrollback_offset = 3;
        assert_eq!(typed_input(&history), None);
    }

    #[test]
    fn nothing_is_read_when_the_cursor_is_before_the_input_or_hidden() {
        let before = screen(vec![row(&[(0, "$ #")])], (0, 2), (0, 1));
        assert_eq!(typed_input(&before), None);
        let mut hidden = screen(vec![row(&[(0, "$ #")])], (0, 2), (0, 3));
        hidden.cursor = None;
        assert_eq!(typed_input(&hidden), None);
        let off_grid = screen(vec![row(&[(0, "$ #")])], (0, 2), (4, 0));
        assert_eq!(typed_input(&off_grid), None);
    }

    #[test]
    fn requests_start_with_the_trigger() {
        let hash = AssistTrigger::DEFAULT;
        assert_eq!(
            assist_request("# list branches ", hash),
            Some("list branches")
        );
        assert_eq!(assist_request("  #why", hash), Some("why"));
        assert_eq!(assist_request("#", hash), Some(""));
        assert_eq!(assist_request("git status # note", hash), None);
        assert_eq!(assist_request("", hash), None);
        let question = AssistTrigger::new('?').unwrap();
        assert_eq!(assist_request("? help", question), Some("help"));
        assert_eq!(assist_request("# help", question), None);
    }
}
