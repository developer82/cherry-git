//! Presenters convert application results into view models.

pub mod about;
pub mod agent;
pub mod agent_tabs;
pub mod branch_menu;
pub(crate) mod branch_profiles;
pub mod branch_tree;
pub mod cell_glyphs;
pub mod changes;
pub mod chat_sessions;
pub mod code_diff;
mod code_layers;
pub mod commit_detail;
pub mod conflicts;
pub mod dashboard;
pub(crate) mod description_links;
pub mod diff_rules;
pub mod edit_window;
pub mod file_tree;
pub mod file_view;
#[cfg(test)]
pub mod fixtures;
pub mod font;
pub mod history;
pub mod idle_train;
pub(crate) mod inline_markdown;
pub mod operations;
pub mod push_to;
pub mod readme;
pub mod recent_history;
pub mod repository_icon;
pub mod repository_settings;
pub mod settings;
pub mod settings_search;
mod shown_text;
pub mod sidebar;
pub mod split_diff;
pub mod status_bar;
pub mod storage;
pub mod tag_tree;
pub mod terminal;
pub mod terminal_assist;
pub mod title_bar;
pub mod toolbar;
pub mod update;

pub use about::{
    CheckOutcome, license_document, license_row, matching_components, present_about,
    present_about_update, present_changelog, report_language,
};
pub use agent_tabs::{launcher_agent, present_agent_launcher, present_agent_state};
pub use branch_menu::present_branch_menu;
pub use branch_profiles::{
    PROFILE_SWATCHES, ProfileDraft, present_profile_draft, present_profile_rows, profile_badge,
    profile_banner, profile_branch_choices, profile_swatches,
};
pub use branch_tree::{
    BranchRow, BranchTree, BranchTreeInput, RemoteTreeInput, branch_folders, present_branch_tree,
    present_remote_tree,
};
pub use changes::{ChangesInput, present_changes};
pub use code_diff::{hunk_lines, trailing_whitespace_lines};
pub use code_layers::{
    HighlightCache, LAYER_STYLES, indent_unit, insert_indent, mark_changes, present_code,
    tab_titles,
};
pub use commit_detail::present_change_details;
pub(crate) use conflicts::present_resolver;
pub use conflicts::{conflict_file_kind, hunk_choice, hunk_choice_view};
pub use description_links::{
    LinkDraft, linked_lines, linked_markdown, message_parts, present_description_link_rows,
    present_link_draft,
};
pub use diff_rules::{apply_editor_rules, expand_tabs};
pub use edit_window::{EditWindow, line_count, line_of, max_columns, window_lines};
pub use file_tree::{
    FileTreeInput, ancestor_folders, default_remote_branch, mark_file_tree_rows, parent_folder,
    present_file_tree,
};
pub use file_view::{
    PickerChoice, blame_labels, blame_rows, commit_choices, first_pickable, folder_files,
    history_row_of, history_rows, inside_folder, numbered_lines, picker_items, side_label,
    timeline_view,
};
pub use font::{
    FontCatalogState, applied_font_family, font_choices, font_for_index, listed_font_families,
    monospace_font_family,
};
pub use history::{commit_link, default_selection, present_repository_history, select_row};
pub use operations::{
    action_states, bookmark_name_problem, branch_name_problem, checked_out_branch, commit_label,
    operation_kind, present_add_remote, present_banner, present_commit_dialog,
    present_create_branch, present_integrate_dialog, present_stash_dialog, remote_problem,
    tag_name_problem,
};
pub use push_to::PushToForm;
pub use readme::present_readme;
pub use recent_history::{HistoryDetails, RecentHistoryInput, present_recent_history};
pub use repository_icon::{present_icon_editor, zoom_after_wheel};
pub use repository_settings::{
    EDITOR_PAGE, choice_value, folder_name_problem, present_repository_settings, repo_banner,
    setting_key_text,
};
pub use settings::{
    agent_availability, agent_choice, agent_for_choice, assist_choices, close_settings,
    is_agent_available, is_selected_agent_missing, language_choice, language_for_choice,
    open_settings, open_settings_on, preference_for_choice, repo_access_for_choice,
    settings_view_model, startup_choice, startup_for_choice, theme_choice, trigger_for_choice,
};
pub use settings_search::{is_search_active, matches_query};
pub use shown_text::{MAX_SHOWN_CHARS, diff_columns, shown_text};
pub use sidebar::{ExpandedSections, PickedRef, SidebarInput, present_sidebar, starts_expanded};
pub use split_diff::side_by_side;
pub use status_bar::{
    present_status_bar, sizes_calculating, sizes_failed, sizes_for_new_repository, sizes_measured,
};
pub use storage::{clear_scope, loading_storage, present_storage, storage_failed};
pub use tag_tree::{TagRow, TagTree, folder_target_paths, folder_targets, present_tag_tree};
pub use terminal::{present_git_output, present_selection, present_terminal_screen};
pub use terminal_assist::agent_display_name;
pub(crate) use terminal_assist::{AssistAnchor, assist_anchor, present_assist_card};
pub use title_bar::{
    initial_theme, initial_title_bar, select_layout, theme_preference, toggle_theme,
};
pub use toolbar::{
    branch_label, count_badge, enabled_actions, initial_toolbar, show_repository, toggle_agent,
    toggle_terminal,
};
pub use update::{
    check_failed_toast, download_failed_toast, install_failed_toast, present_update_status,
    up_to_date_toast,
};
