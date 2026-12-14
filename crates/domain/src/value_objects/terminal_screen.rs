//! What a terminal shows: a grid of styled text, the cursor, and the modes
//! that affect how input is encoded.

/// A text or background color in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalColor {
    /// The terminal's default foreground or background (from the theme).
    #[default]
    Default,
    /// One of the 16 ANSI colors (0–7 normal, 8–15 bright), from the theme.
    Ansi(u8),
    /// An exact color.
    Rgb(u8, u8, u8),
}

/// Levels of the 6 × 6 × 6 color cube in the xterm 256-color palette.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

impl TerminalColor {
    /// The color for xterm palette index `index`: 0–15 are the themed ANSI
    /// colors, 16–231 the color cube, and 232–255 the gray ramp.
    #[must_use]
    pub fn from_indexed(index: u8) -> Self {
        match index {
            0..=15 => Self::Ansi(index),
            16..=231 => {
                let cube = index - 16;
                Self::Rgb(
                    CUBE_LEVELS[usize::from(cube / 36)],
                    CUBE_LEVELS[usize::from(cube / 6 % 6)],
                    CUBE_LEVELS[usize::from(cube % 6)],
                )
            }
            232..=255 => {
                let level = 8 + (index - 232) * 10;
                Self::Rgb(level, level, level)
            }
        }
    }
}

/// How a run of cells is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)] // Independent SGR attributes.
pub struct CellStyle {
    /// Text color.
    pub foreground: TerminalColor,
    /// Background color.
    pub background: TerminalColor,
    /// Bold (increased intensity).
    pub bold: bool,
    /// Dim (decreased intensity).
    pub dim: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Foreground and background swapped.
    pub inverse: bool,
}

/// Adjacent cells of one row that share a style. A run holds either ASCII
/// text only or a single non-ASCII glyph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledRun {
    /// Column of the first cell (0-based).
    pub column: u16,
    /// Number of cells covered (wide characters take two).
    pub width: u16,
    /// Text of the cells (blank cells are spaces).
    pub text: String,
    /// Style of every cell in the run.
    pub style: CellStyle,
}

/// One row of the visible grid.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalRow {
    /// Styled runs, left to right, not overlapping. Trailing blank cells
    /// with the default style are omitted.
    pub runs: Vec<StyledRun>,
}

impl TerminalRow {
    /// The row's text, with gaps between runs filled with spaces.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut column = 0;
        for run in &self.runs {
            for _ in column..run.column {
                text.push(' ');
            }
            text.push_str(&run.text);
            column = run.column + run.width;
        }
        text
    }
}

/// Position of the cursor on the visible grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPosition {
    /// Row (0-based, from the top of the visible grid).
    pub row: u16,
    /// Column (0-based).
    pub column: u16,
}

/// How mouse events are encoded for the program (the xterm mouse protocol
/// it selected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseEncoding {
    /// `ESC [ M` followed by three bytes (coordinates up to 223).
    #[default]
    Default,
    /// Like [`MouseEncoding::Default`], with coordinates as UTF-8 characters
    /// (up to 2015).
    Utf8,
    /// `ESC [ < button ; column ; row M` (any coordinate).
    Sgr,
}

/// Which mouse events the program asked for (xterm tracking modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseTracking {
    /// Button presses only, without modifiers (X10, mode 9).
    Press,
    /// Presses and releases (mode 1000).
    #[default]
    PressRelease,
    /// Also motion while a button is held (mode 1002).
    ButtonMotion,
    /// Also motion with no button held (mode 1003).
    AnyMotion,
}

/// The mouse events a program asked for, and how to encode them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseReporting {
    /// Which events to report.
    pub tracking: MouseTracking,
    /// How to encode them.
    pub encoding: MouseEncoding,
}

/// Everything needed to draw a terminal and encode input for it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)] // Independent terminal modes.
pub struct TerminalScreen {
    /// Visible rows, top to bottom.
    pub rows: Vec<TerminalRow>,
    /// Where the cursor is, or `None` when it is hidden or scrolled out of
    /// view.
    pub cursor: Option<CursorPosition>,
    /// Arrow keys use application mode (`ESC O A` instead of `ESC [ A`).
    pub application_cursor: bool,
    /// Pasted text must be wrapped in bracketed-paste markers.
    pub bracketed_paste: bool,
    /// A full-screen program (pager, editor) is using the alternate screen.
    pub alternate_screen: bool,
    /// The mouse events the running program asked for (`None`: it did not).
    pub mouse_reporting: Option<MouseReporting>,
    /// How many rows the view is scrolled back from the live screen.
    pub scrollback_offset: usize,
    /// Rows of history above the live screen (none on the alternate screen).
    pub history_rows: usize,
    /// Absolute index of the first visible row: rows are counted from the
    /// first row the terminal ever had, so a row keeps its index while
    /// output scrolls. On the alternate screen, its first row is 0.
    pub first_row: usize,
    /// Exit code of the shell once it has exited.
    pub exit_code: Option<u32>,
    /// What shell integration (semantic prompt marks) reported.
    pub prompt: PromptState,
}

/// Where the shell is in its prompt / command cycle, as reported by shell
/// integration marks (OSC 133).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PromptPhase {
    /// No mark was seen yet, or the shell stopped sending them.
    #[default]
    Unknown,
    /// The shell is drawing its prompt.
    Prompt,
    /// The shell waits for the user to type a command. `start` is the cell
    /// where typed input begins on the visible live screen, `None` when it
    /// is out of view (scrolled away or the view is in history).
    Input {
        /// First cell of the typed input.
        start: Option<CursorPosition>,
    },
    /// A command is running.
    Running,
}

/// Shell integration state of a terminal session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PromptState {
    /// Current phase.
    pub phase: PromptPhase,
    /// Number of prompts the shell has shown (start-of-prompt marks).
    pub prompts_shown: u64,
    /// Number of commands that finished (end-of-command marks).
    pub commands_finished: u64,
    /// Exit code of the last finished command, when the shell reported it.
    pub last_exit_code: Option<i32>,
}

impl PromptState {
    /// Whether shell integration marks were received in this session.
    #[must_use]
    pub fn is_integrated(&self) -> bool {
        self.prompts_shown > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integration_is_reported_once_a_prompt_was_shown() {
        let mut state = PromptState::default();
        assert!(!state.is_integrated());
        assert_eq!(state.phase, PromptPhase::Unknown);
        state.prompts_shown = 1;
        assert!(state.is_integrated());
    }

    #[test]
    fn indexed_colors_map_to_ansi_cube_and_gray_ramp() {
        assert_eq!(TerminalColor::from_indexed(0), TerminalColor::Ansi(0));
        assert_eq!(TerminalColor::from_indexed(15), TerminalColor::Ansi(15));
        assert_eq!(TerminalColor::from_indexed(16), TerminalColor::Rgb(0, 0, 0));
        assert_eq!(
            TerminalColor::from_indexed(196),
            TerminalColor::Rgb(255, 0, 0)
        );
        assert_eq!(
            TerminalColor::from_indexed(110),
            TerminalColor::Rgb(135, 175, 215)
        );
        assert_eq!(
            TerminalColor::from_indexed(231),
            TerminalColor::Rgb(255, 255, 255)
        );
        assert_eq!(
            TerminalColor::from_indexed(232),
            TerminalColor::Rgb(8, 8, 8)
        );
        assert_eq!(
            TerminalColor::from_indexed(255),
            TerminalColor::Rgb(238, 238, 238)
        );
    }

    #[test]
    fn row_text_fills_gaps_between_runs() {
        let run = |column, text: &str| StyledRun {
            column,
            width: u16::try_from(text.len()).unwrap(),
            text: text.to_owned(),
            style: CellStyle::default(),
        };
        let row = TerminalRow {
            runs: vec![run(0, "ab"), run(4, "cd")],
        };
        assert_eq!(row.text(), "ab  cd");
        assert_eq!(TerminalRow::default().text(), "");
    }
}
