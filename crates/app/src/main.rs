//! Cherry Git entry point.

// Hide the console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

use cherry_git::{bootstrap, lifecycle};

fn main() -> ExitCode {
    bootstrap::init_logging();
    let services = bootstrap::build_services();
    // A tiny synchronous read: the saved theme must apply before the first
    // frame to avoid flashing the wrong color scheme.
    let settings = bootstrap::initial_settings(&services.load_settings);
    let recent = bootstrap::initial_recent_repositories(&services.load_recent_repositories);
    let frame = match bootstrap::install_window_backend() {
        Ok(frame) => frame,
        Err(error) => return lifecycle::exit_code(Err(error)),
    };
    lifecycle::exit_code(cherry_git_gui::run(
        settings,
        recent,
        services.into_gui_services(),
        frame,
        bootstrap::window_activation_source(),
    ))
}
