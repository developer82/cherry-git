//! Applies the main window's starting geometry.

use cherry_git_domain::WindowGeometry;

/// Slint window values derived from a [`WindowGeometry`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct SlintGeometry {
    /// Logical, so the size follows the display's scaling.
    size: slint::LogicalSize,
    /// Physical desktop coordinates, as the platform reports them; `None`
    /// leaves the placement to the platform.
    position: Option<slint::PhysicalPosition>,
    maximized: bool,
}

impl From<&WindowGeometry> for SlintGeometry {
    fn from(geometry: &WindowGeometry) -> Self {
        Self {
            size: slint::LogicalSize::new(geometry.width as f32, geometry.height as f32),
            position: geometry
                .position
                .map(|position| slint::PhysicalPosition::new(position.x, position.y)),
            maximized: geometry.maximized,
        }
    }
}

/// Gives `window` the size, position, and maximized state of `geometry`.
/// Called before the window first appears, so it opens in place.
pub(crate) fn apply_window_geometry(window: &slint::Window, geometry: &WindowGeometry) {
    let values = SlintGeometry::from(geometry);
    window.set_size(values.size);
    if let Some(position) = values.position {
        window.set_position(position);
    }
    window.set_maximized(values.maximized);
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::ScreenPoint;
    use slint::ComponentHandle;

    use super::*;
    use crate::ui::MainWindow;

    fn geometry(position: Option<(i32, i32)>, maximized: bool) -> WindowGeometry {
        WindowGeometry {
            position: position.map(|(x, y)| ScreenPoint { x, y }),
            width: 1000,
            height: 700,
            maximized,
        }
    }

    #[test]
    fn geometry_maps_to_logical_size_and_physical_position() {
        assert_eq!(
            SlintGeometry::from(&geometry(Some((120, -40)), true)),
            SlintGeometry {
                size: slint::LogicalSize::new(1000.0, 700.0),
                position: Some(slint::PhysicalPosition::new(120, -40)),
                maximized: true,
            }
        );
        assert_eq!(SlintGeometry::from(&geometry(None, false)).position, None);
    }

    #[test]
    fn window_takes_the_size_and_maximized_state() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        apply_window_geometry(window.window(), &geometry(Some((120, -40)), true));
        let scale = window.window().scale_factor();
        assert_eq!(
            window.window().size(),
            slint::LogicalSize::new(1000.0, 700.0).to_physical(scale)
        );
        assert!(window.window().is_maximized());
        apply_window_geometry(window.window(), &geometry(None, false));
        assert!(!window.window().is_maximized());
    }
}
