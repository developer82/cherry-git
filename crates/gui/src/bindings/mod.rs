//! Rust ⇄ Slint boundary: converts view models into Slint properties and
//! Slint values back into view-model types.

mod locale;
mod main_area;
mod settings;
mod status_bar;
mod storage;
mod terminal;
mod title_bar;
mod toolbar;
mod welcome;
mod window_frame;

pub(crate) use locale::apply_language;
pub(crate) use main_area::{
    apply_agent, apply_author_photo, apply_repository_views, section_kind_from_slint,
};
pub(crate) use settings::{
    apply_settings, language_choice_from_slint, startup_choice_from_slint, theme_choice_from_slint,
};
pub(crate) use status_bar::apply_status_bar;
pub(crate) use storage::{apply_storage, cache_kind_from_slint};
pub(crate) use terminal::{
    apply_git_output, apply_terminal_autofocus, apply_terminal_header, apply_terminal_screen,
    apply_terminal_status, apply_terminal_tab, terminal_tab_from_slint,
};
pub(crate) use title_bar::{apply_title_bar, layout_from_slint, perform_window_action};
pub(crate) use toolbar::{apply_toolbar, toolbar_action_from_slint};
pub(crate) use welcome::{apply_app_version, apply_greeting_name, apply_greeting_period};
pub(crate) use window_frame::apply_window_frame;
