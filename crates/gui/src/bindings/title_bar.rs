//! Title bar view model ⇄ Slint properties, and window-control actions.

use slint::{ComponentHandle, SharedString};

use crate::ui::{LayoutMode as SlintLayoutMode, MainWindow, Theme};
use crate::view_models::{LayoutMode, TitleBarViewModel, WindowAction};

/// Slint property values derived from a [`TitleBarViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TitleBarProperties {
    pub repo_name: SharedString,
    pub layout_mode: SlintLayoutMode,
    pub dark_theme: bool,
}

impl From<&TitleBarViewModel> for TitleBarProperties {
    fn from(view_model: &TitleBarViewModel) -> Self {
        Self {
            repo_name: view_model.repo_name.as_str().into(),
            layout_mode: layout_to_slint(view_model.layout),
            dark_theme: view_model.theme.is_dark(),
        }
    }
}

fn layout_to_slint(layout: LayoutMode) -> SlintLayoutMode {
    match layout {
        LayoutMode::Tabs => SlintLayoutMode::Tabs,
        LayoutMode::Stacked => SlintLayoutMode::Stacked,
        LayoutMode::Floating => SlintLayoutMode::Floating,
    }
}

/// Converts a layout selected in the UI into the view-model type.
pub(crate) fn layout_from_slint(layout: SlintLayoutMode) -> LayoutMode {
    match layout {
        SlintLayoutMode::Tabs => LayoutMode::Tabs,
        SlintLayoutMode::Stacked => LayoutMode::Stacked,
        SlintLayoutMode::Floating => LayoutMode::Floating,
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_title_bar(window: &MainWindow, view_model: &TitleBarViewModel) {
    let properties = TitleBarProperties::from(view_model);
    window.set_repo_name(properties.repo_name);
    window.set_layout_mode(properties.layout_mode);
    // Only override the scheme when it differs, so the window keeps following
    // the OS scheme until the user toggles the theme.
    if window.global::<Theme>().get_dark() != properties.dark_theme {
        window.invoke_set_color_scheme(properties.dark_theme);
    }
}

/// Performs a window-management action. Must be called on the Slint event loop thread.
pub(crate) fn perform_window_action(window: &MainWindow, action: WindowAction) {
    tracing::debug!(?action, "window action");
    match action {
        WindowAction::Close => {
            // Hiding the last window ends the event loop.
            if let Err(error) = window.hide() {
                tracing::error!(%error, "could not close window");
            }
        }
        WindowAction::Minimize => window.window().set_minimized(true),
        WindowAction::ToggleMaximize => {
            let slint_window = window.window();
            slint_window.set_maximized(!slint_window.is_maximized());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::ThemeMode;

    fn view_model(layout: LayoutMode, theme: ThemeMode) -> TitleBarViewModel {
        TitleBarViewModel {
            repo_name: "orbit-api".to_owned(),
            layout,
            theme,
        }
    }

    #[test]
    fn dark_view_model_maps_to_dark_properties() {
        let properties = TitleBarProperties::from(&view_model(LayoutMode::Tabs, ThemeMode::Dark));
        assert_eq!(properties.repo_name, "orbit-api");
        assert_eq!(properties.layout_mode, SlintLayoutMode::Tabs);
        assert!(properties.dark_theme);
    }

    #[test]
    fn light_view_model_maps_to_light_properties() {
        let properties =
            TitleBarProperties::from(&view_model(LayoutMode::Stacked, ThemeMode::Light));
        assert_eq!(properties.layout_mode, SlintLayoutMode::Stacked);
        assert!(!properties.dark_theme);
    }

    #[test]
    fn layout_round_trips_through_slint() {
        for layout in [LayoutMode::Tabs, LayoutMode::Stacked, LayoutMode::Floating] {
            assert_eq!(layout_from_slint(layout_to_slint(layout)), layout);
        }
    }
}
