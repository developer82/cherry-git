//! Presenters convert application results into view models.

pub mod agent;
pub mod commit_detail;
pub mod history;
pub mod mock_data;
pub mod settings;
pub mod sidebar;
pub mod status_bar;
pub mod terminal;
pub mod title_bar;
pub mod toolbar;

pub use agent::mock_agent;
pub use commit_detail::mock_commit_detail;
pub use history::mock_history;
pub use settings::{
    close_settings, language_choice, language_for_choice, open_settings, preference_for_choice,
    settings_view_model, theme_choice,
};
pub use sidebar::mock_sidebar;
pub use status_bar::mock_status_bar;
pub use terminal::mock_terminal;
pub use title_bar::{initial_theme, mock_title_bar, select_layout, theme_preference, toggle_theme};
pub use toolbar::{handle_mock_action, mock_toolbar, push_badge, toggle_agent, toggle_terminal};
