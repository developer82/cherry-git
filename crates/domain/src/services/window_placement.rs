//! Where the main window appears when the app starts.

use crate::value_objects::window_geometry::{Display, ScreenPoint, ScreenRect, WindowGeometry};

/// Share of the display's width and height a window without remembered
/// geometry covers.
pub const DEFAULT_DISPLAY_FRACTION: f64 = 0.8;

/// How much of the top of a remembered window (physical pixels, across and
/// down) must still be on a display for the window to return to its
/// remembered position. Otherwise the user could not reach the title bar
/// (for example, after unplugging the display the window was on).
pub const MIN_VISIBLE_TITLE_AREA: (u32, u32) = (100, 40);

/// The geometry the main window starts with.
///
/// `displays` are the connected displays, the primary display first.
/// Without remembered geometry the window covers
/// [`DEFAULT_DISPLAY_FRACTION`] of the primary display, centered on it. A
/// remembered window returns to its position when enough of its top is on
/// a display ([`MIN_VISIBLE_TITLE_AREA`]); otherwise it keeps its size and
/// is centered on the primary display. The size never exceeds the display
/// the window goes on.
///
/// Returns `saved` unchanged when no display is known, and `None` when
/// neither is known (the window then uses its preferred size).
#[must_use]
pub fn initial_window_geometry(
    saved: Option<WindowGeometry>,
    displays: &[Display],
) -> Option<WindowGeometry> {
    let saved = saved.filter(WindowGeometry::is_usable);
    let Some(primary) = displays.first() else {
        return saved;
    };
    let Some(saved) = saved else {
        let (width, height) = primary.logical_size();
        return Some(centered_on(
            primary,
            fraction(width),
            fraction(height),
            false,
        ));
    };
    let Some(position) = saved.position else {
        // The platform places the window; only its size can be restored.
        let (width, height) = fit(primary, saved.width, saved.height);
        return Some(WindowGeometry {
            width,
            height,
            ..saved
        });
    };
    match displays
        .iter()
        .find(|display| shows_title_area(display, position, saved.width))
    {
        Some(display) => {
            let (width, height) = fit(display, saved.width, saved.height);
            Some(WindowGeometry {
                width,
                height,
                ..saved
            })
        }
        None => {
            let (width, height) = fit(primary, saved.width, saved.height);
            Some(centered_on(primary, width, height, saved.maximized))
        }
    }
}

/// [`DEFAULT_DISPLAY_FRACTION`] of a logical length, at least one pixel.
fn fraction(length: u32) -> u32 {
    let scaled = (f64::from(length) * DEFAULT_DISPLAY_FRACTION).round();
    // At most `length`, so it fits in `u32`.
    (scaled as u32).max(1)
}

/// The logical size limited to the display's logical size.
fn fit(display: &Display, width: u32, height: u32) -> (u32, u32) {
    let (max_width, max_height) = display.logical_size();
    (width.min(max_width.max(1)), height.min(max_height.max(1)))
}

/// Whether enough of the top of a window at `position`, `width` logical
/// pixels wide, is on `display`.
fn shows_title_area(display: &Display, position: ScreenPoint, width: u32) -> bool {
    let (min_width, min_height) = MIN_VISIBLE_TITLE_AREA;
    let title_area = ScreenRect {
        origin: position,
        width: display.to_physical(width),
        height: min_height,
    };
    let (across, down) = title_area.overlap(&display.bounds);
    across >= u64::from(min_width.min(title_area.width)) && down >= u64::from(min_height)
}

/// A window of the given logical size centered on `display`.
fn centered_on(display: &Display, width: u32, height: u32, maximized: bool) -> WindowGeometry {
    let offset = |start: i32, available: u32, length: u32| {
        let free = i64::from(available) - i64::from(display.to_physical(length));
        let centered = i64::from(start) + free / 2;
        i32::try_from(centered).unwrap_or(start)
    };
    WindowGeometry {
        position: Some(ScreenPoint {
            x: offset(display.bounds.origin.x, display.bounds.width, width),
            y: offset(display.bounds.origin.y, display.bounds.height, height),
        }),
        width,
        height,
        maximized,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(x: i32, y: i32, width: u32, height: u32, scale_factor: f64) -> Display {
        Display {
            bounds: ScreenRect {
                origin: ScreenPoint { x, y },
                width,
                height,
            },
            scale_factor,
        }
    }

    fn saved(x: i32, y: i32, width: u32, height: u32) -> WindowGeometry {
        WindowGeometry {
            position: Some(ScreenPoint { x, y }),
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn first_start_covers_most_of_the_primary_display_centered() {
        let geometry = initial_window_geometry(None, &[display(0, 0, 1920, 1080, 1.0)]).unwrap();
        assert_eq!(geometry, saved(192, 108, 1536, 864));
    }

    #[test]
    fn first_start_sizes_in_logical_pixels_on_high_dpi_displays() {
        let geometry = initial_window_geometry(None, &[display(0, 0, 2880, 1800, 2.0)]).unwrap();
        // 80% of 1440x900 logical; centered in physical pixels.
        assert_eq!(geometry, saved(288, 180, 1152, 720));
    }

    #[test]
    fn first_start_uses_the_primary_display_even_when_it_is_not_at_the_origin() {
        let displays = [
            display(-1920, 0, 1920, 1080, 1.0),
            display(0, 0, 2560, 1440, 1.0),
        ];
        let geometry = initial_window_geometry(None, &displays).unwrap();
        assert_eq!(geometry, saved(-1920 + 192, 108, 1536, 864));
    }

    #[test]
    fn remembered_window_returns_to_its_place() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        let remembered = saved(40, 60, 1200, 800);
        assert_eq!(
            initial_window_geometry(Some(remembered), &displays),
            Some(remembered)
        );
        let maximized = WindowGeometry {
            maximized: true,
            ..remembered
        };
        assert_eq!(
            initial_window_geometry(Some(maximized), &displays),
            Some(maximized)
        );
    }

    #[test]
    fn remembered_window_on_a_secondary_display_stays_there() {
        let displays = [
            display(0, 0, 1920, 1080, 1.0),
            display(1920, -200, 2560, 1440, 1.0),
        ];
        let remembered = saved(2000, -100, 1600, 1000);
        assert_eq!(
            initial_window_geometry(Some(remembered), &displays),
            Some(remembered)
        );
    }

    #[test]
    fn window_partly_off_screen_with_a_reachable_top_keeps_its_place() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        let remembered = saved(1700, 900, 1200, 800);
        assert_eq!(
            initial_window_geometry(Some(remembered), &displays),
            Some(remembered)
        );
    }

    #[test]
    fn window_on_a_disconnected_display_is_centered_on_the_primary_one() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        let maximized = WindowGeometry {
            maximized: true,
            ..saved(3000, 100, 1000, 600)
        };
        assert_eq!(
            initial_window_geometry(Some(maximized), &displays),
            Some(WindowGeometry {
                maximized: true,
                ..saved(460, 240, 1000, 600)
            })
        );
    }

    #[test]
    fn window_whose_title_bar_is_above_the_display_is_moved() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        let geometry = initial_window_geometry(Some(saved(100, -500, 1000, 600)), &displays);
        assert_eq!(geometry, Some(saved(460, 240, 1000, 600)));
        let barely = initial_window_geometry(Some(saved(1850, 100, 1000, 600)), &displays);
        assert_eq!(
            barely,
            Some(saved(460, 240, 1000, 600)),
            "only 70px visible"
        );
    }

    #[test]
    fn remembered_size_is_limited_to_the_display() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        assert_eq!(
            initial_window_geometry(Some(saved(0, 0, 4000, 3000)), &displays),
            Some(saved(0, 0, 1920, 1080))
        );
    }

    #[test]
    fn window_without_a_position_restores_only_its_size() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        let remembered = WindowGeometry {
            position: None,
            width: 2500,
            height: 700,
            maximized: true,
        };
        assert_eq!(
            initial_window_geometry(Some(remembered), &displays),
            Some(WindowGeometry {
                width: 1920,
                ..remembered
            })
        );
    }

    #[test]
    fn without_displays_the_remembered_geometry_is_used_as_is() {
        let remembered = saved(-5000, 0, 800, 600);
        assert_eq!(
            initial_window_geometry(Some(remembered), &[]),
            Some(remembered)
        );
        assert_eq!(initial_window_geometry(None, &[]), None);
    }

    #[test]
    fn unusable_remembered_geometry_is_ignored() {
        let displays = [display(0, 0, 1920, 1080, 1.0)];
        assert_eq!(
            initial_window_geometry(Some(saved(10, 10, 0, 600)), &displays),
            initial_window_geometry(None, &displays)
        );
        assert_eq!(
            initial_window_geometry(Some(saved(10, 10, 0, 600)), &[]),
            None
        );
    }

    #[test]
    fn tiny_displays_still_get_a_window() {
        let geometry = initial_window_geometry(None, &[display(0, 0, 1, 1, 1.0)]).unwrap();
        assert_eq!((geometry.width, geometry.height), (1, 1));
        let fitted =
            initial_window_geometry(Some(saved(0, 0, 50, 50)), &[display(0, 0, 0, 0, 1.0)]);
        assert_eq!(
            fitted.map(|geometry| (geometry.width, geometry.height)),
            Some((1, 1))
        );
    }
}
