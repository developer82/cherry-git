//! The main window's remembered size, position, and maximized state, and
//! the displays it can be placed on.

/// A point on the desktop in physical pixels. Desktop coordinates start at
/// the primary display's top-left corner; displays to its left or above it
/// have negative coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenPoint {
    /// Horizontal position, growing to the right.
    pub x: i32,
    /// Vertical position, growing downwards.
    pub y: i32,
}

/// A rectangle on the desktop in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    /// Top-left corner.
    pub origin: ScreenPoint,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl ScreenRect {
    /// Width and height of the area shared with `other` (zero when they do
    /// not overlap).
    #[must_use]
    pub fn overlap(&self, other: &Self) -> (u64, u64) {
        fn span(start: i32, length: u32, other_start: i32, other_length: u32) -> u64 {
            let end = i64::from(start) + i64::from(length);
            let other_end = i64::from(other_start) + i64::from(other_length);
            let shared = end.min(other_end) - i64::from(start).max(i64::from(other_start));
            u64::try_from(shared).unwrap_or(0)
        }
        (
            span(self.origin.x, self.width, other.origin.x, other.width),
            span(self.origin.y, self.height, other.origin.y, other.height),
        )
    }
}

/// A connected display (monitor).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    /// The display's area on the desktop.
    pub bounds: ScreenRect,
    /// Physical pixels per logical pixel (for example, 2.0 on a Retina
    /// display).
    pub scale_factor: f64,
}

impl Display {
    /// The display's width and height in logical pixels.
    #[must_use]
    pub fn logical_size(&self) -> (u32, u32) {
        (
            to_logical(self.bounds.width, self.scale_factor),
            to_logical(self.bounds.height, self.scale_factor),
        )
    }

    /// `length` logical pixels in this display's physical pixels.
    #[must_use]
    pub fn to_physical(&self, length: u32) -> u32 {
        scale(length, self.scale_factor)
    }
}

/// Converts physical pixels to logical pixels, rounding.
fn to_logical(length: u32, scale_factor: f64) -> u32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale(length, 1.0 / scale_factor)
    } else {
        length
    }
}

/// `length * factor`, rounded and kept within `u32`.
fn scale(length: u32, factor: f64) -> u32 {
    let factor = if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    };
    let scaled = (f64::from(length) * factor).round();
    if scaled >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        // Non-negative, whole, and below `u32::MAX`: the cast is exact.
        scaled as u32
    }
}

/// The main window's geometry, remembered between sessions.
///
/// The position and size describe the window when it is not maximized, so
/// a window that was maximized is restored to its earlier size when the
/// user un-maximizes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowGeometry {
    /// Top-left corner of the window frame, or `None` where the platform
    /// does not let apps read or choose window positions (Wayland).
    pub position: Option<ScreenPoint>,
    /// Width of the window content in logical pixels.
    pub width: u32,
    /// Height of the window content in logical pixels.
    pub height: u32,
    /// Whether the window fills its display (maximized or zoomed).
    pub maximized: bool,
}

impl WindowGeometry {
    /// Whether the geometry describes a window that can be shown (it has a
    /// size).
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// The geometry to remember after observing the window as `observed`,
    /// given the geometry remembered so far.
    ///
    /// A minimized, full-screen, or zero-sized window keeps the previous
    /// geometry. A maximized window keeps the previous position and size and
    /// only records that it is maximized.
    #[must_use]
    pub fn remember(previous: Option<Self>, observed: &WindowObservation) -> Option<Self> {
        if observed.minimized || observed.fullscreen || observed.width == 0 || observed.height == 0
        {
            return previous;
        }
        if observed.maximized {
            let base = previous.unwrap_or(Self {
                position: observed.position,
                width: observed.width,
                height: observed.height,
                maximized: true,
            });
            return Some(Self {
                maximized: true,
                ..base
            });
        }
        Some(Self {
            position: observed.position,
            width: observed.width,
            height: observed.height,
            maximized: false,
        })
    }
}

/// The main window as the platform reports it at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowObservation {
    /// Top-left corner of the window frame, if the platform reports it.
    pub position: Option<ScreenPoint>,
    /// Current width of the window content in logical pixels.
    pub width: u32,
    /// Current height of the window content in logical pixels.
    pub height: u32,
    /// Whether the window is maximized.
    pub maximized: bool,
    /// Whether the window is minimized (iconified).
    pub minimized: bool,
    /// Whether the window is full screen.
    pub fullscreen: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(x: i32, y: i32, width: u32, height: u32) -> WindowObservation {
        WindowObservation {
            position: Some(ScreenPoint { x, y }),
            width,
            height,
            maximized: false,
            minimized: false,
            fullscreen: false,
        }
    }

    fn geometry(x: i32, y: i32, width: u32, height: u32) -> WindowGeometry {
        WindowGeometry {
            position: Some(ScreenPoint { x, y }),
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn normal_window_is_remembered_as_observed() {
        assert_eq!(
            WindowGeometry::remember(Some(geometry(0, 0, 900, 500)), &observed(10, 20, 1000, 700)),
            Some(geometry(10, 20, 1000, 700))
        );
        assert_eq!(
            WindowGeometry::remember(None, &observed(10, 20, 1000, 700)),
            Some(geometry(10, 20, 1000, 700))
        );
    }

    #[test]
    fn maximized_window_keeps_its_earlier_size_and_position() {
        let maximized = WindowObservation {
            maximized: true,
            ..observed(0, 0, 2560, 1400)
        };
        assert_eq!(
            WindowGeometry::remember(Some(geometry(10, 20, 1000, 700)), &maximized),
            Some(WindowGeometry {
                maximized: true,
                ..geometry(10, 20, 1000, 700)
            })
        );
    }

    #[test]
    fn first_observation_of_a_maximized_window_uses_its_size() {
        let maximized = WindowObservation {
            maximized: true,
            ..observed(0, 0, 2560, 1400)
        };
        assert_eq!(
            WindowGeometry::remember(None, &maximized),
            Some(WindowGeometry {
                maximized: true,
                ..geometry(0, 0, 2560, 1400)
            })
        );
    }

    #[test]
    fn un_maximizing_records_the_restored_geometry() {
        let previous = WindowGeometry {
            maximized: true,
            ..geometry(10, 20, 1000, 700)
        };
        assert_eq!(
            WindowGeometry::remember(Some(previous), &observed(10, 20, 1000, 700)),
            Some(geometry(10, 20, 1000, 700))
        );
    }

    #[test]
    fn minimized_full_screen_and_empty_windows_are_ignored() {
        let previous = Some(geometry(10, 20, 1000, 700));
        let ignored = [
            WindowObservation {
                minimized: true,
                ..observed(-32000, -32000, 160, 28)
            },
            WindowObservation {
                fullscreen: true,
                ..observed(0, 0, 2560, 1440)
            },
            observed(0, 0, 0, 700),
            observed(0, 0, 1000, 0),
        ];
        for observation in ignored {
            assert_eq!(
                WindowGeometry::remember(previous, &observation),
                previous,
                "{observation:?}"
            );
        }
        assert_eq!(WindowGeometry::remember(None, &ignored[0]), None);
    }

    #[test]
    fn windows_without_a_position_are_remembered_by_size() {
        let observation = WindowObservation {
            position: None,
            ..observed(0, 0, 1000, 700)
        };
        assert_eq!(
            WindowGeometry::remember(None, &observation),
            Some(WindowGeometry {
                position: None,
                width: 1000,
                height: 700,
                maximized: false,
            })
        );
    }

    #[test]
    fn usable_geometry_has_a_size() {
        assert!(geometry(0, 0, 1, 1).is_usable());
        assert!(!geometry(0, 0, 0, 1).is_usable());
        assert!(!geometry(0, 0, 1, 0).is_usable());
    }

    #[test]
    fn overlap_measures_the_shared_area() {
        let a = ScreenRect {
            origin: ScreenPoint { x: 0, y: 0 },
            width: 100,
            height: 50,
        };
        let b = ScreenRect {
            origin: ScreenPoint { x: 80, y: -10 },
            width: 100,
            height: 30,
        };
        assert_eq!(a.overlap(&b), (20, 20));
        let apart = ScreenRect {
            origin: ScreenPoint { x: 500, y: 500 },
            ..b
        };
        assert_eq!(a.overlap(&apart), (0, 0));
    }

    #[test]
    fn display_converts_between_logical_and_physical_pixels() {
        let display = Display {
            bounds: ScreenRect {
                origin: ScreenPoint { x: 0, y: 0 },
                width: 2880,
                height: 1800,
            },
            scale_factor: 2.0,
        };
        assert_eq!(display.logical_size(), (1440, 900));
        assert_eq!(display.to_physical(100), 200);
    }

    #[test]
    fn invalid_scale_factors_count_as_one() {
        for scale_factor in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let display = Display {
                bounds: ScreenRect {
                    origin: ScreenPoint { x: 0, y: 0 },
                    width: 1920,
                    height: 1080,
                },
                scale_factor,
            };
            assert_eq!(display.logical_size(), (1920, 1080));
            assert_eq!(display.to_physical(100), 100);
        }
    }

    #[test]
    fn huge_lengths_saturate() {
        assert_eq!(scale(u32::MAX, 4.0), u32::MAX);
    }
}
