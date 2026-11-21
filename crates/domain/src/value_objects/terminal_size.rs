//! Size of a terminal grid in character cells.

/// Fewest rows a terminal is given, however small its panel.
pub const MIN_TERMINAL_ROWS: u16 = 2;
/// Fewest columns a terminal is given, however narrow its panel.
pub const MIN_TERMINAL_COLS: u16 = 10;
/// Most rows a terminal is given, however tall its panel.
pub const MAX_TERMINAL_ROWS: u16 = 500;
/// Most columns a terminal is given, however wide its panel.
pub const MAX_TERMINAL_COLS: u16 = 1000;

/// Number of rows and columns of a terminal.
///
/// Invariant: both dimensions are within the `MIN_`/`MAX_` limits above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    rows: u16,
    cols: u16,
}

impl TerminalSize {
    /// A size of `rows` × `cols`, clamped to the supported limits.
    #[must_use]
    pub fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows: rows.clamp(MIN_TERMINAL_ROWS, MAX_TERMINAL_ROWS),
            cols: cols.clamp(MIN_TERMINAL_COLS, MAX_TERMINAL_COLS),
        }
    }

    /// The grid that fits an area of `width` × `height` (in any unit) with
    /// cells of `cell_width` × `cell_height` (same unit), clamped to the
    /// supported limits. `None` when a cell dimension is not positive (for
    /// example, before the font has been measured) or the area is not a
    /// finite size.
    #[must_use]
    pub fn fit(width: f32, height: f32, cell_width: f32, cell_height: f32) -> Option<Self> {
        let valid = |value: f32| value.is_finite() && value >= 0.0;
        if !(valid(width) && valid(height) && cell_width > 0.0 && cell_height > 0.0) {
            return None;
        }
        Some(Self::new(
            cells(height / cell_height),
            cells(width / cell_width),
        ))
    }

    /// Number of rows.
    #[must_use]
    pub fn rows(self) -> u16 {
        self.rows
    }

    /// Number of columns.
    #[must_use]
    pub fn cols(self) -> u16 {
        self.cols
    }
}

impl Default for TerminalSize {
    /// The classic 24 × 80 terminal.
    fn default() -> Self {
        Self::new(24, 80)
    }
}

/// Whole cells in `count` (rounded down, saturating at `u16::MAX`).
fn cells(count: f32) -> u16 {
    let whole = count.floor();
    if whole >= f32::from(u16::MAX) {
        u16::MAX
    } else if whole <= 0.0 {
        0
    } else {
        // In range and whole: the conversion is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let value = whole as u16;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_clamps_to_limits() {
        assert_eq!(TerminalSize::new(0, 0), TerminalSize::new(2, 10));
        let huge = TerminalSize::new(u16::MAX, u16::MAX);
        assert_eq!(huge.rows(), MAX_TERMINAL_ROWS);
        assert_eq!(huge.cols(), MAX_TERMINAL_COLS);
        let normal = TerminalSize::new(30, 120);
        assert_eq!((normal.rows(), normal.cols()), (30, 120));
    }

    #[test]
    fn fit_counts_whole_cells() {
        let size = TerminalSize::fit(805.0, 199.0, 8.0, 19.0).unwrap();
        assert_eq!((size.rows(), size.cols()), (10, 100));
    }

    #[test]
    fn fit_clamps_tiny_and_huge_areas() {
        let tiny = TerminalSize::fit(1.0, 1.0, 8.0, 19.0).unwrap();
        assert_eq!(
            (tiny.rows(), tiny.cols()),
            (MIN_TERMINAL_ROWS, MIN_TERMINAL_COLS)
        );
        let huge = TerminalSize::fit(1.0e9, 1.0e9, 1.0, 1.0).unwrap();
        assert_eq!(
            (huge.rows(), huge.cols()),
            (MAX_TERMINAL_ROWS, MAX_TERMINAL_COLS)
        );
    }

    #[test]
    fn fit_rejects_unmeasured_cells_and_invalid_areas() {
        assert_eq!(TerminalSize::fit(800.0, 200.0, 0.0, 19.0), None);
        assert_eq!(TerminalSize::fit(800.0, 200.0, 8.0, -1.0), None);
        assert_eq!(TerminalSize::fit(f32::NAN, 200.0, 8.0, 19.0), None);
        assert_eq!(TerminalSize::fit(800.0, -5.0, 8.0, 19.0), None);
        assert_eq!(TerminalSize::fit(800.0, 200.0, f32::NAN, 19.0), None);
    }

    #[test]
    fn default_is_24_by_80() {
        let size = TerminalSize::default();
        assert_eq!((size.rows(), size.cols()), (24, 80));
    }
}
