//! Presenters convert application results into view models.

pub mod home;
pub mod status_bar;
pub mod title_bar;
pub mod toolbar;

pub use home::present_greeting;
pub use status_bar::mock_status_bar;
pub use title_bar::{initial_theme, mock_title_bar, select_layout, theme_preference, toggle_theme};
pub use toolbar::{handle_mock_action, mock_toolbar, push_badge, toggle_agent, toggle_terminal};
