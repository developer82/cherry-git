//! Terminal presenters: the session's screen and the Git output tab.

use cherry_git_application::GitCommandRecord;
use cherry_git_domain::{StyledRun, TerminalColor, TerminalRow, TerminalScreen, TerminalSelection};

use crate::view_models::{
    TerminalColorView, TerminalCursorView, TerminalLine, TerminalLineKind, TerminalRowView,
    TerminalRunView, TerminalScreenViewModel,
};

/// Most lines of error output shown under a failed git command.
const MAX_ERROR_LINES: usize = 3;

/// The terminal grid for `screen`.
#[must_use]
pub fn present_terminal_screen(screen: &TerminalScreen) -> TerminalScreenViewModel {
    TerminalScreenViewModel {
        rows: screen.rows.iter().map(present_row).collect(),
        cursor: screen.cursor.map(|cursor| TerminalCursorView {
            row: cursor.row,
            column: cursor.column,
            text: screen
                .rows
                .get(usize::from(cursor.row))
                .map(|row| cell_text(row, cursor.column))
                .unwrap_or_default(),
        }),
        scrolled_back: screen.scrollback_offset > 0,
        scrollback_offset: screen.scrollback_offset,
        history_rows: screen.history_rows,
        has_selection: false,
    }
}

fn present_row(row: &TerminalRow) -> TerminalRowView {
    TerminalRowView {
        runs: row.runs.iter().map(present_run).collect(),
        selected: None,
    }
}

/// Marks the cells of `selection` on the rows of `view`, the grid of
/// `screen` (`columns` wide).
pub fn present_selection(
    view: &mut TerminalScreenViewModel,
    screen: &TerminalScreen,
    selection: Option<&TerminalSelection>,
    columns: u16,
) {
    view.has_selection = selection.is_some();
    for (index, row) in view.rows.iter_mut().enumerate() {
        row.selected =
            selection.and_then(|selection| selection.columns_on(screen.first_row + index, columns));
    }
}

fn present_run(run: &StyledRun) -> TerminalRunView {
    let style = run.style;
    let mut foreground = color(style.foreground, TerminalColorView::DefaultForeground);
    let mut background = color(style.background, TerminalColorView::DefaultBackground);
    if style.inverse {
        std::mem::swap(&mut foreground, &mut background);
    }
    TerminalRunView {
        column: run.column,
        width: run.width,
        text: run.text.clone(),
        foreground,
        background,
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        dim: style.dim,
        glyph: super::cell_glyphs::cell_glyph(&run.text),
    }
}

fn color(color: TerminalColor, default: TerminalColorView) -> TerminalColorView {
    match color {
        TerminalColor::Default => default,
        TerminalColor::Ansi(index) => TerminalColorView::Ansi(index),
        TerminalColor::Rgb(red, green, blue) => TerminalColorView::Rgb(red, green, blue),
    }
}

/// The character in `row` at `column`, or empty for a blank cell.
fn cell_text(row: &TerminalRow, column: u16) -> String {
    let Some(run) = row
        .runs
        .iter()
        .find(|run| run.column <= column && column < run.column + run.width)
    else {
        return String::new();
    };
    if run.text.is_ascii() {
        let offset = usize::from(column - run.column);
        run.text
            .get(offset..=offset)
            .filter(|text| *text != " ")
            .unwrap_or_default()
            .to_owned()
    } else {
        // A single (possibly wide) glyph.
        run.text.clone()
    }
}

/// Git output lines for `records`, oldest first: each command, then the
/// first lines of its error output if it failed.
#[must_use]
pub fn present_git_output(records: &[GitCommandRecord]) -> Vec<TerminalLine> {
    let mut lines = Vec::new();
    for record in records {
        lines.push(TerminalLine {
            kind: TerminalLineKind::Command,
            text: command_line(&record.arguments),
        });
        if !record.succeeded() {
            lines.extend(
                record
                    .error_output
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .take(MAX_ERROR_LINES)
                    .map(|line| TerminalLine {
                        kind: TerminalLineKind::Error,
                        text: line.to_owned(),
                    }),
            );
        }
    }
    lines
}

/// `git` and its arguments as typed in a shell (arguments with spaces or
/// that are empty are quoted).
fn command_line(arguments: &[String]) -> String {
    let mut line = String::from("git");
    for argument in arguments {
        line.push(' ');
        if argument.is_empty() || argument.contains(char::is_whitespace) {
            line.push('\'');
            line.push_str(&argument.replace('\'', "'\\''"));
            line.push('\'');
        } else {
            line.push_str(argument);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use cherry_git_domain::{CellStyle, CursorPosition};

    use super::*;

    fn run(column: u16, text: &str, style: CellStyle) -> StyledRun {
        StyledRun {
            column,
            width: u16::try_from(text.chars().count()).unwrap(),
            text: text.to_owned(),
            style,
        }
    }

    fn screen(rows: Vec<TerminalRow>, cursor: Option<CursorPosition>) -> TerminalScreen {
        TerminalScreen {
            rows,
            cursor,
            ..TerminalScreen::default()
        }
    }

    #[test]
    fn runs_keep_position_text_and_attributes() {
        let style = CellStyle {
            foreground: TerminalColor::Ansi(2),
            background: TerminalColor::Rgb(1, 2, 3),
            bold: true,
            italic: true,
            underline: true,
            dim: true,
            inverse: false,
        };
        let view = present_terminal_screen(&screen(
            vec![TerminalRow {
                runs: vec![run(4, "ok", style)],
            }],
            None,
        ));
        let run = &view.rows[0].runs[0];
        assert_eq!((run.column, run.width, run.text.as_str()), (4, 2, "ok"));
        assert_eq!(run.foreground, TerminalColorView::Ansi(2));
        assert_eq!(run.background, TerminalColorView::Rgb(1, 2, 3));
        assert!(run.bold && run.italic && run.underline && run.dim);
        assert!(run.has_background());
        assert_eq!(view.cursor, None);
        assert!(!view.scrolled_back);
    }

    #[test]
    fn block_and_powerline_characters_are_drawn_as_shapes() {
        let block = present_run(&run(0, "▐", CellStyle::default()));
        assert_eq!(block.glyph, super::super::cell_glyphs::cell_glyph("▐"));
        assert!(block.glyph.is_some());
        let separator = present_run(&run(1, "\u{E0B0}", CellStyle::default()));
        assert!(separator.glyph.is_some());
        assert_eq!(present_run(&run(2, "ok", CellStyle::default())).glyph, None);
    }

    #[test]
    fn default_colors_map_to_theme_colors_and_inverse_swaps_them() {
        let plain = present_run(&run(0, "a", CellStyle::default()));
        assert_eq!(plain.foreground, TerminalColorView::DefaultForeground);
        assert_eq!(plain.background, TerminalColorView::DefaultBackground);
        assert!(!plain.has_background());
        let inverse = present_run(&run(
            0,
            "a",
            CellStyle {
                inverse: true,
                ..CellStyle::default()
            },
        ));
        assert_eq!(inverse.foreground, TerminalColorView::DefaultBackground);
        assert_eq!(inverse.background, TerminalColorView::DefaultForeground);
        assert!(inverse.has_background());
    }

    #[test]
    fn cursor_shows_the_character_under_it() {
        let rows = vec![TerminalRow {
            runs: vec![
                run(0, "ab c", CellStyle::default()),
                StyledRun {
                    column: 4,
                    width: 2,
                    text: "界".into(),
                    style: CellStyle::default(),
                },
            ],
        }];
        let at = |column| {
            present_terminal_screen(&screen(
                rows.clone(),
                Some(CursorPosition { row: 0, column }),
            ))
            .cursor
            .unwrap()
            .text
        };
        assert_eq!(at(1), "b");
        assert_eq!(at(2), "");
        assert_eq!(at(5), "界");
        assert_eq!(at(9), "");
        let off_grid =
            present_terminal_screen(&screen(vec![], Some(CursorPosition { row: 3, column: 0 })));
        assert_eq!(off_grid.cursor.unwrap().text, "");
    }

    #[test]
    fn selection_marks_the_selected_columns_of_visible_rows() {
        use cherry_git_domain::GridPoint;
        let screen = TerminalScreen {
            rows: vec![TerminalRow::default(); 3],
            first_row: 10,
            ..TerminalScreen::default()
        };
        let mut view = present_terminal_screen(&screen);
        let selection = TerminalSelection {
            anchor: GridPoint { row: 11, column: 2 },
            head: GridPoint { row: 9, column: 4 },
        };
        present_selection(&mut view, &screen, Some(&selection), 8);
        let selected: Vec<_> = view.rows.iter().map(|row| row.selected).collect();
        assert_eq!(selected, [Some((0, 8)), Some((0, 3)), None]);
        assert!(view.has_selection);
        present_selection(&mut view, &screen, None, 8);
        assert!(!view.has_selection);
        assert!(view.rows.iter().all(|row| row.selected.is_none()));
    }

    #[test]
    fn scrolled_back_follows_the_offset() {
        let view = present_terminal_screen(&TerminalScreen {
            scrollback_offset: 2,
            history_rows: 40,
            ..TerminalScreen::default()
        });
        assert!(view.scrolled_back);
        assert_eq!(view.scrollback_offset, 2);
        assert_eq!(view.history_rows, 40);
    }

    fn record(arguments: &[&str], exit_code: Option<i32>, error_output: &str) -> GitCommandRecord {
        GitCommandRecord {
            arguments: arguments.iter().map(|&a| a.to_owned()).collect(),
            exit_code,
            duration: Duration::from_millis(1),
            error_output: error_output.to_owned(),
        }
    }

    #[test]
    fn git_output_lists_commands_and_errors_of_failures() {
        let lines = present_git_output(&[
            record(&["status", "-z"], Some(0), "ignored warning"),
            record(
                &["log", "--format=%H %s", ""],
                Some(128),
                "fatal: bad\n\none\ntwo\nthree",
            ),
            record(&["fetch"], None, ""),
        ]);
        let shown: Vec<_> = lines
            .iter()
            .map(|line| (line.kind, line.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (TerminalLineKind::Command, "git status -z"),
                (TerminalLineKind::Command, "git log '--format=%H %s' ''"),
                (TerminalLineKind::Error, "fatal: bad"),
                (TerminalLineKind::Error, "one"),
                (TerminalLineKind::Error, "two"),
                (TerminalLineKind::Command, "git fetch"),
            ]
        );
    }

    #[test]
    fn quotes_inside_arguments_are_escaped() {
        assert_eq!(command_line(&["it's here".into()]), r"git 'it'\''s here'");
        assert!(present_git_output(&[]).is_empty());
    }
}
