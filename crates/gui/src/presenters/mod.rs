//! Presenters convert application results into view models.

pub mod agent;
pub mod branch_menu;
pub mod commit_detail;
#[cfg(test)]
pub mod fixtures;
pub mod history;
pub mod settings;
pub mod sidebar;
pub mod status_bar;
pub mod storage;
pub mod terminal;
pub mod title_bar;
pub mod toolbar;

pub use agent::mock_agent;
pub use branch_menu::present_branch_menu;
pub use commit_detail::present_change_details;
pub use history::{default_selection, present_repository_history, select_row};
pub use settings::{
    agent_availability, agent_choice, agent_for_choice, close_settings, is_agent_available,
    is_selected_agent_missing, language_choice, language_for_choice, open_settings,
    preference_for_choice, settings_view_model, startup_choice, startup_for_choice, theme_choice,
};
pub use sidebar::{ExpandedSections, SidebarInput, present_sidebar};
pub use status_bar::present_status_bar;
pub use storage::{clear_scope, loading_storage, present_storage, storage_failed};
pub use terminal::{present_git_output, present_terminal_screen};
pub use title_bar::{
    initial_theme, initial_title_bar, select_layout, theme_preference, toggle_theme,
};
pub use toolbar::{
    handle_action, initial_toolbar, push_badge, show_repository, toggle_agent, toggle_terminal,
};
