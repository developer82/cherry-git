//! Presenters convert application results into view models.

pub mod agent;
pub mod branch_menu;
pub mod chat_sessions;
pub mod commit_detail;
pub mod conflicts;
#[cfg(test)]
pub mod fixtures;
pub mod font;
pub mod history;
pub mod operations;
pub mod settings;
pub mod settings_search;
pub mod sidebar;
pub mod status_bar;
pub mod storage;
pub mod terminal;
pub mod terminal_assist;
pub mod title_bar;
pub mod toolbar;

pub use branch_menu::present_branch_menu;
pub use commit_detail::present_change_details;
pub(crate) use conflicts::present_resolver;
pub use conflicts::{conflict_file_kind, hunk_choice, hunk_choice_view};
pub use font::{
    FontCatalogState, applied_font_family, font_choices, font_for_index, listed_font_families,
    monospace_font_family,
};
pub use history::{default_selection, present_repository_history, select_row};
pub use operations::{
    action_states, branch_name_problem, checked_out_branch, operation_kind, present_banner,
    present_create_branch, present_integrate_dialog, present_stash_dialog,
};
pub use settings::{
    agent_availability, agent_choice, agent_for_choice, assist_choices, close_settings,
    is_agent_available, is_selected_agent_missing, language_choice, language_for_choice,
    open_settings, preference_for_choice, repo_access_for_choice, settings_view_model,
    startup_choice, startup_for_choice, theme_choice, trigger_for_choice,
};
pub use settings_search::{is_search_active, matches_query};
pub use sidebar::{ExpandedSections, SidebarInput, present_sidebar};
pub use status_bar::{
    present_status_bar, sizes_calculating, sizes_failed, sizes_for_new_repository, sizes_measured,
};
pub use storage::{clear_scope, loading_storage, present_storage, storage_failed};
pub use terminal::{present_git_output, present_terminal_screen};
pub use terminal_assist::agent_display_name;
pub(crate) use terminal_assist::{AssistAnchor, assist_anchor, present_assist_card};
pub use title_bar::{
    initial_theme, initial_title_bar, select_layout, theme_preference, toggle_theme,
};
pub use toolbar::{
    branch_label, enabled_actions, initial_toolbar, push_badge, show_repository, toggle_agent,
    toggle_terminal,
};
