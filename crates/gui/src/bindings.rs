//! Rust ⇄ Slint boundary: converts view models into Slint properties.

use slint::SharedString;

use crate::ui::{LoadState, MainWindow};
use crate::view_models::HomeViewModel;

/// Slint property values derived from a [`HomeViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HomeProperties {
    pub state: LoadState,
    pub greeting: SharedString,
}

impl From<&HomeViewModel> for HomeProperties {
    fn from(view_model: &HomeViewModel) -> Self {
        match view_model {
            HomeViewModel::Loading => Self {
                state: LoadState::Loading,
                greeting: SharedString::new(),
            },
            HomeViewModel::Ready { greeting } => Self {
                state: LoadState::Ready,
                greeting: greeting.as_str().into(),
            },
            HomeViewModel::Failed => Self {
                state: LoadState::Failed,
                greeting: SharedString::new(),
            },
        }
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_home(window: &MainWindow, view_model: &HomeViewModel) {
    let properties = HomeProperties::from(view_model);
    window.set_state(properties.state);
    window.set_greeting(properties.greeting);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_maps_to_loading_state_without_text() {
        let properties = HomeProperties::from(&HomeViewModel::Loading);
        assert_eq!(properties.state, LoadState::Loading);
        assert!(properties.greeting.is_empty());
    }

    #[test]
    fn ready_maps_to_ready_state_with_text() {
        let properties = HomeProperties::from(&HomeViewModel::Ready {
            greeting: "Hello World!".to_owned(),
        });
        assert_eq!(properties.state, LoadState::Ready);
        assert_eq!(properties.greeting, "Hello World!");
    }

    #[test]
    fn failed_maps_to_failed_state_without_text() {
        let properties = HomeProperties::from(&HomeViewModel::Failed);
        assert_eq!(properties.state, LoadState::Failed);
        assert!(properties.greeting.is_empty());
    }
}
