//! Cherry Git entry point.

// Hide the console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

use cherry_git::{bootstrap, lifecycle};

fn main() -> ExitCode {
    bootstrap::init_logging();
    let services = bootstrap::build_services();
    let frame = match bootstrap::install_window_backend() {
        Ok(frame) => frame,
        Err(error) => return lifecycle::exit_code(Err(error)),
    };
    lifecycle::exit_code(cherry_git_gui::run(
        services.get_greeting,
        frame,
        bootstrap::window_activation_source(),
    ))
}
