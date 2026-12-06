//! Characters the terminal draws itself instead of taking them from a font.
//!
//! Block elements (`▐▛▜▌█░`) and Powerline separators (U+E0B0–U+E0BF) must fill
//! their cell edge to edge so neighbouring cells join, and Powerline glyphs
//! are in no standard font at all. Like other terminals (iTerm2, WezTerm,
//! Ghostty), Cherry Git draws them as shapes; a few symbols agent programs
//! print that common monospace fonts lack (`⏵`, `⎿`) are drawn too.
//!
//! Shapes are SVG path commands in a cell box 8 units wide and 8 high,
//! stretched to the cell (so an eighth of a block is one unit).

use crate::view_models::CellGlyph;

/// A filled shape.
const fn filled(path: &'static str) -> CellGlyph {
    CellGlyph {
        path,
        stroked: false,
        opacity_percent: 100,
    }
}

/// An outline drawn with a thin line.
const fn stroked(path: &'static str) -> CellGlyph {
    CellGlyph {
        path,
        stroked: true,
        opacity_percent: 100,
    }
}

/// The whole cell, partly transparent (shade characters).
const fn shade(opacity_percent: u8) -> CellGlyph {
    CellGlyph {
        path: FULL,
        stroked: false,
        opacity_percent,
    }
}

const FULL: &str = "M0 0H8V8H0Z";
const UPPER_LEFT: &str = "M0 0H4V4H0Z";
const UPPER_RIGHT: &str = "M4 0H8V4H4Z";
const LOWER_LEFT: &str = "M0 4H4V8H0Z";
const LOWER_RIGHT: &str = "M4 4H8V8H4Z";

/// Lower `n` eighths (`▁` … `▇`), indexed by `n - 1`.
const LOWER_EIGHTHS: [&str; 7] = [
    "M0 7H8V8H0Z",
    "M0 6H8V8H0Z",
    "M0 5H8V8H0Z",
    "M0 4H8V8H0Z",
    "M0 3H8V8H0Z",
    "M0 2H8V8H0Z",
    "M0 1H8V8H0Z",
];

/// Left `n` eighths (`▉` 7/8 … `▏` 1/8), indexed by `8 - n - 1`.
const LEFT_EIGHTHS: [&str; 7] = [
    "M0 0H7V8H0Z",
    "M0 0H6V8H0Z",
    "M0 0H5V8H0Z",
    "M0 0H4V8H0Z",
    "M0 0H3V8H0Z",
    "M0 0H2V8H0Z",
    "M0 0H1V8H0Z",
];

/// The shape that draws `text` (one terminal cell), or `None` when the
/// font draws it.
#[must_use]
pub fn cell_glyph(text: &str) -> Option<CellGlyph> {
    let mut chars = text.chars();
    let character = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let glyph = match character {
        // Block elements.
        '▀' => filled("M0 0H8V4H0Z"),
        '▁'..='▇' => filled(LOWER_EIGHTHS[usize::from(eighths(character, '▁'))]),
        '█' => filled(FULL),
        '▉'..='▏' => filled(LEFT_EIGHTHS[usize::from(eighths(character, '▉'))]),
        '▐' => filled("M4 0H8V8H4Z"),
        '░' => shade(25),
        '▒' => shade(50),
        '▓' => shade(75),
        '▔' => filled("M0 0H8V1H0Z"),
        '▕' => filled("M7 0H8V8H7Z"),
        '▖' => filled(LOWER_LEFT),
        '▗' => filled(LOWER_RIGHT),
        '▘' => filled(UPPER_LEFT),
        '▙' => filled("M0 0H4V4H8V8H0Z"),
        '▚' => filled("M0 0H4V4H0Z M4 4H8V8H4Z"),
        '▛' => filled("M0 0H8V4H4V8H0Z"),
        '▜' => filled("M0 0H8V8H4V4H0Z"),
        '▝' => filled(UPPER_RIGHT),
        '▞' => filled("M4 0H8V4H4Z M0 4H4V8H0Z"),
        '▟' => filled("M4 0H8V8H0V4H4Z"),
        // Powerline separators.
        '\u{E0B0}' => filled("M0 0L8 4L0 8Z"),
        '\u{E0B1}' => stroked("M0 0L8 4L0 8"),
        '\u{E0B2}' => filled("M8 0L0 4L8 8Z"),
        '\u{E0B3}' => stroked("M8 0L0 4L8 8"),
        '\u{E0B4}' => filled("M0 0A8 4 0 0 1 0 8Z"),
        '\u{E0B5}' => stroked("M0 0A8 4 0 0 1 0 8"),
        '\u{E0B6}' => filled("M8 0A8 4 0 0 0 8 8Z"),
        '\u{E0B7}' => stroked("M8 0A8 4 0 0 0 8 8"),
        // Powerline Extra slants (status line caps and separators).
        '\u{E0B8}' => filled("M0 0L8 8H0Z"),
        '\u{E0B9}' | '\u{E0BF}' => stroked("M0 0L8 8"),
        '\u{E0BA}' => filled("M8 0V8H0Z"),
        '\u{E0BB}' | '\u{E0BD}' => stroked("M8 0L0 8"),
        '\u{E0BC}' => filled("M0 0H8L0 8Z"),
        '\u{E0BE}' => filled("M0 0H8V8Z"),
        // Symbols agents print that common monospace fonts lack.
        '⏵' => filled("M1.5 2.75L6.5 4L1.5 5.25Z"),
        '⏴' => filled("M6.5 2.75L1.5 4L6.5 5.25Z"),
        '⎿' => stroked("M2 0V5H8"),
        _ => return None,
    };
    Some(glyph)
}

/// How far `character` is after `first` in its range (0 for `first`).
fn eighths(character: char, first: char) -> u8 {
    u8::try_from(u32::from(character) - u32::from(first)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_longer_text_use_the_font() {
        assert_eq!(cell_glyph("a"), None);
        assert_eq!(cell_glyph("❯"), None);
        assert_eq!(cell_glyph(""), None);
        assert_eq!(cell_glyph("██"), None);
    }

    #[test]
    fn block_elements_fill_their_part_of_the_cell() {
        assert_eq!(cell_glyph("█"), Some(filled(FULL)));
        assert_eq!(cell_glyph("▀"), Some(filled("M0 0H8V4H0Z")));
        assert_eq!(cell_glyph("▐"), Some(filled("M4 0H8V8H4Z")));
        assert_eq!(cell_glyph("▘"), Some(filled(UPPER_LEFT)));
        assert_eq!(cell_glyph("▝"), Some(filled(UPPER_RIGHT)));
        assert_eq!(cell_glyph("▛"), Some(filled("M0 0H8V4H4V8H0Z")));
    }

    #[test]
    fn eighth_blocks_grow_one_unit_per_character() {
        assert_eq!(cell_glyph("▁"), Some(filled("M0 7H8V8H0Z")));
        assert_eq!(cell_glyph("▄"), Some(filled("M0 4H8V8H0Z")));
        assert_eq!(cell_glyph("▇"), Some(filled("M0 1H8V8H0Z")));
        assert_eq!(cell_glyph("▉"), Some(filled("M0 0H7V8H0Z")));
        assert_eq!(cell_glyph("▌"), Some(filled("M0 0H4V8H0Z")));
        assert_eq!(cell_glyph("▏"), Some(filled("M0 0H1V8H0Z")));
    }

    #[test]
    fn every_block_element_is_drawn() {
        for code in 0x2580..=0x259F {
            let character = char::from_u32(code).unwrap();
            assert!(
                cell_glyph(&character.to_string()).is_some(),
                "{character:?}"
            );
        }
    }

    #[test]
    fn shades_cover_the_cell_partly_transparent() {
        assert_eq!(cell_glyph("░"), Some(shade(25)));
        assert_eq!(cell_glyph("▒"), Some(shade(50)));
        assert_eq!(cell_glyph("▓"), Some(shade(75)));
    }

    #[test]
    fn powerline_separators_are_solid_or_thin() {
        assert_eq!(cell_glyph("\u{E0B0}"), Some(filled("M0 0L8 4L0 8Z")));
        assert_eq!(cell_glyph("\u{E0B1}"), Some(stroked("M0 0L8 4L0 8")));
        assert_eq!(cell_glyph("\u{E0B6}"), Some(filled("M8 0A8 4 0 0 0 8 8Z")));
        assert!(cell_glyph("\u{E0B7}").is_some_and(|glyph| glyph.stroked));
        assert_eq!(cell_glyph("\u{E0C0}"), None);
    }

    #[test]
    fn powerline_extra_slants_fill_a_triangle_or_draw_a_diagonal() {
        assert_eq!(cell_glyph("\u{E0B8}"), Some(filled("M0 0L8 8H0Z")));
        assert_eq!(cell_glyph("\u{E0BA}"), Some(filled("M8 0V8H0Z")));
        assert_eq!(cell_glyph("\u{E0BC}"), Some(filled("M0 0H8L0 8Z")));
        assert_eq!(cell_glyph("\u{E0BE}"), Some(filled("M0 0H8V8Z")));
        for thin in ['\u{E0B9}', '\u{E0BB}', '\u{E0BD}', '\u{E0BF}'] {
            assert!(cell_glyph(&thin.to_string()).is_some_and(|glyph| glyph.stroked));
        }
    }

    #[test]
    fn agent_symbols_missing_from_fonts_are_drawn() {
        assert!(cell_glyph("⏵").is_some_and(|glyph| !glyph.stroked));
        assert!(cell_glyph("⏴").is_some());
        assert!(cell_glyph("⎿").is_some_and(|glyph| glyph.stroked));
    }
}
