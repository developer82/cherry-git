//! Rust ⇄ Slint boundary: converts view models into Slint properties and
//! Slint values back into view-model types.

mod about;
mod agent;
mod branch_menu;
mod branch_profiles;
mod changes;
mod dashboard;
mod diff_options;
mod file_editor;
mod file_explorer;
mod file_view;
mod locale;
mod main_area;
mod operations;
mod panel_layout;
mod readme;
mod recent_history;
mod repository_icon;
mod repository_settings;
mod settings;
mod status_bar;
mod storage;
mod terminal;
mod title_bar;
mod toast;
mod toolbar;
mod update;
mod welcome;
mod window_frame;
mod window_geometry;

pub(crate) use about::{
    LicensesView, apply_about, apply_about_status, apply_about_update, apply_changelog,
    apply_license_selection, apply_licenses,
};
pub(crate) use agent::{
    apply_activity, apply_chat, apply_chat_sessions, apply_draft, apply_live_output,
    apply_mentions, focus_composer, run_mode_from_slint,
};
pub(crate) use branch_menu::{SwitchPrompt, apply_branch_menu, apply_switch_prompt};
pub(crate) use branch_profiles::{
    apply_profile_banner, apply_profile_draft, apply_profile_rows, apply_push_confirm,
    close_profile_editor, open_profile_editor,
};
pub(crate) use changes::{
    active_view_from_slint, apply_active_view, apply_changes, apply_commit_message,
    change_list_from_slint, commit_kind_from_slint, hunk_action_from_slint,
};
#[cfg(test)]
pub(crate) use dashboard::habit_choice_count;
pub(crate) use dashboard::{apply_dashboard, range_from_slint};
pub(crate) use diff_options::{apply_diff_view, with_full_file, with_layout};
pub(crate) use file_editor::{
    apply_code_view, apply_file_editor, clear_code_view, replace_editor_text, set_content_columns,
    set_editor_text_and_selection, show_window_text,
};
pub(crate) use file_explorer::{apply_file_explorer, file_tree_action};
pub(crate) use file_view::{apply_file_view, history_view_from_slint, timeline_range_from_slint};
pub(crate) use locale::apply_language;
pub(crate) use main_area::{
    StaleViews, apply_author_photo, apply_repository_views, history_filter, reveal_commit,
    section_kind_from_slint,
};
#[cfg(test)]
pub(crate) use operations::resolver_hunk_count;
pub(crate) use operations::{
    apply_add_remote, apply_banner, apply_branch_name_problem, apply_commit_dialog,
    apply_commit_name_problem, apply_confirm, apply_create_branch, apply_credential,
    apply_integrate_dialog, apply_push_to, apply_push_to_create, apply_remote_problem,
    apply_resolver, apply_stash_dialog, commit_action_from_slint, commit_dialog_values,
    hunk_choice_from_slint, merge_mode_from_slint,
};
pub(crate) use panel_layout::{apply_panel_sizes, panel_sizes};
pub(crate) use readme::apply_readme;
pub(crate) use recent_history::apply_recent_history;
pub(crate) use repository_icon::{
    apply_icon_editor_source, apply_icon_editor_view, apply_repo_icon, close_icon_editor,
};
pub(crate) use repository_settings::{
    DialogStatus, FolderDialogView, apply_description_links, apply_folder_dialog,
    apply_folder_name_problem, apply_link_draft, apply_repo_banner, apply_repository_settings,
    apply_repository_settings_open, close_link_editor,
};
pub(crate) use settings::{
    agent_choice_from_slint, apply_font_family, apply_font_list, apply_mono_font_family,
    apply_settings, branch_layout_from_slint, language_choice_from_slint, repo_access_from_slint,
    startup_choice_from_slint, theme_choice_from_slint,
};
pub(crate) use status_bar::{apply_repository_size, apply_status_bar};
pub(crate) use storage::{apply_storage, cache_kind_from_slint};
pub(crate) use terminal::{
    agent_launch_mode_from_slint, agent_state_data, apply_agent_counts, apply_agent_launcher,
    apply_agent_stop, apply_assist_card, apply_assist_hint, apply_assist_row, apply_git_output,
    apply_terminal_autofocus, apply_terminal_header, apply_terminal_screen,
    apply_terminal_sessions, apply_terminal_status, apply_terminal_tab, pointer_action_from_slint,
    terminal_tab_from_slint,
};
pub(crate) use title_bar::{apply_title_bar, layout_from_slint, perform_window_action};
pub(crate) use toast::{toast_action_from_slint, toast_data};
pub(crate) use toolbar::{apply_toolbar, toolbar_action_from_slint};
pub(crate) use update::apply_update_status;
pub(crate) use welcome::{apply_app_version, apply_greeting_name, apply_greeting_period};
pub(crate) use window_frame::{apply_menu_bar_placement, apply_window_frame};
pub(crate) use window_geometry::apply_window_geometry;
