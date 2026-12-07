//! Readable text on a colored background, using the WCAG contrast ratio.

use crate::entities::branch_profiles::ProfileColor;

/// Which text color reads best on a background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTone {
    /// Near-black text.
    Dark,
    /// White text.
    Light,
}

/// Relative luminance (WCAG 2) of an sRGB color: 0 for black, 1 for white.
#[must_use]
pub fn relative_luminance(color: ProfileColor) -> f64 {
    let channel = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.red()) + 0.7152 * channel(color.green()) + 0.0722 * channel(color.blue())
}

/// WCAG contrast ratio between two luminances (1 to 21).
#[must_use]
pub fn contrast_ratio(first: f64, second: f64) -> f64 {
    let (light, dark) = (first.max(second), first.min(second));
    (light + 0.05) / (dark + 0.05)
}

/// The text tone with the higher contrast on `background`: black text
/// against its luminance, or white text against it.
#[must_use]
pub fn readable_text_tone(background: ProfileColor) -> TextTone {
    let luminance = relative_luminance(background);
    if contrast_ratio(luminance, 0.0) >= contrast_ratio(luminance, 1.0) {
        TextTone::Dark
    } else {
        TextTone::Light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_spans_black_to_white() {
        assert!(relative_luminance(ProfileColor::rgb(0, 0, 0)).abs() < 1e-9);
        assert!((relative_luminance(ProfileColor::rgb(255, 255, 255)) - 1.0).abs() < 1e-9);
        assert!((contrast_ratio(1.0, 0.0) - 21.0).abs() < 1e-9);
        assert!((contrast_ratio(0.0, 1.0) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn light_backgrounds_get_dark_text() {
        for color in [
            ProfileColor::rgb(255, 255, 255),
            ProfileColor::rgb(255, 235, 59),  // yellow
            ProfileColor::rgb(129, 199, 132), // light green
            ProfileColor::rgb(255, 152, 0),   // orange
        ] {
            assert_eq!(readable_text_tone(color), TextTone::Dark, "{color}");
        }
    }

    #[test]
    fn dark_backgrounds_get_light_text() {
        for color in [
            ProfileColor::rgb(0, 0, 0),
            ProfileColor::rgb(26, 35, 126),  // navy
            ProfileColor::rgb(183, 28, 28),  // dark red
            ProfileColor::rgb(106, 27, 154), // purple
        ] {
            assert_eq!(readable_text_tone(color), TextTone::Light, "{color}");
        }
    }

    #[test]
    fn the_chosen_tone_always_reaches_large_text_contrast() {
        for value in (0..=255u8).step_by(15) {
            for color in [
                ProfileColor::rgb(value, value, value),
                ProfileColor::rgb(value, 0, 255 - value),
                ProfileColor::rgb(255 - value, value, 0),
            ] {
                let luminance = relative_luminance(color);
                let text = match readable_text_tone(color) {
                    TextTone::Dark => 0.0,
                    TextTone::Light => 1.0,
                };
                assert!(contrast_ratio(luminance, text) >= 4.5, "{color}");
            }
        }
    }
}
