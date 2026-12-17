//! Presentation layer: Slint UI, presenters, and view models.
//!
//! Depends on `application` and `domain` only — never on concrete
//! infrastructure. Business logic stays in the application layer.

mod about_controller;
mod agent_detection;
mod agent_notifications;
mod app;
mod auto_fetch_controller;
mod avatar_loader;
mod bindings;
mod branch_switch_controller;
mod changes_controller;
mod clone_controller;
mod code_surface_controller;
#[cfg(test)]
mod commit_graph_cell_tests;
mod conflict_controller;
mod credential_prompt;
mod dashboard_controller;
mod file_editor_controller;
mod file_explorer_controller;
mod file_view_controller;
mod folder_reveal_controller;
mod font_controller;
mod greeting;
mod idle_train_controller;
#[cfg(test)]
mod idle_train_tests;
mod operation_controller;
pub mod presenters;
mod readme_controller;
mod recent_history_controller;
mod repo_icon_controller;
mod repo_settings_controller;
mod repository_controller;
mod repository_size_controller;
mod repository_worker;
mod settings_writer;
mod side_agent;
mod side_agent_controller;
mod state;
mod storage_controller;
mod terminal_assist;
mod terminal_controller;
mod toast_controller;
mod update_controller;
pub mod view_models;
mod watch_controller;

pub use about_controller::AboutServices;
pub use app::{
    ActivationListener, ActivationSource, GuiError, GuiServices, NotificationServices,
    PlacementListener, PlacementSource, RunOutcome, run,
};
pub use changes_controller::ChangesServices;
pub use code_surface_controller::{CodeServices, CodeSurfaceSource};
pub use conflict_controller::ConflictServices;
pub use credential_prompt::GuiCredentialPrompt;
pub use dashboard_controller::DashboardServices;
pub use file_editor_controller::FileEditorServices;
pub use file_explorer_controller::FilesServices;
pub use file_view_controller::FileViewServices;
pub use greeting::GreetingServices;
pub use operation_controller::OperationServices;
pub use readme_controller::ReadmeServices;
pub use recent_history_controller::RecentHistoryServices;
pub use repo_icon_controller::RepoIconServices;
pub use repo_settings_controller::RepoSettingsServices;
pub use repository_controller::RepositoryServices;
pub use side_agent_controller::SideAgentServices;
pub use storage_controller::StorageServices;
pub use terminal_controller::TerminalServices;
pub use update_controller::UpdateServices;
pub use view_models::{MenuBarPlacement, WindowFrame};

// Generated Slint code. Kept private; exposed only through `bindings`.
mod ui {
    slint::include_modules!();
}
