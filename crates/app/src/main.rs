//! Cherry Git entry point.

// Hide the console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

use cherry_git::{bootstrap, lifecycle};
use cherry_git_infrastructure::{agents, askpass};

fn main() -> ExitCode {
    // Started by an agent's hook to report its progress: forward the event
    // to the running app and exit, before any logging or UI.
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    if let Some(event) = agents::reports::is_report_invocation(&arguments) {
        return agents::reports::run(event);
    }
    // Started by git or ssh to ask for credentials: forward the prompt to
    // the running app and exit, before any logging or UI.
    if askpass::is_askpass_invocation() {
        let prompt = std::env::args().nth(1).unwrap_or_default();
        return askpass::client::run(&prompt);
    }
    let log_folder = bootstrap::init_logging();
    let mut services = bootstrap::build_services(log_folder);
    // Kept alive until the window closes.
    let askpass_server = services.askpass.take();
    let agent_report_server = services.agent_reports.take();
    // A tiny synchronous read: the saved theme must apply before the first
    // frame to avoid flashing the wrong color scheme.
    let settings = bootstrap::initial_settings(&services.load_settings);
    let recent = bootstrap::initial_recent_repositories(&services.load_recent_repositories);
    // Also a tiny synchronous read: the window must open in place.
    let window_state = bootstrap::window_state();
    // Starts the new version after an update was installed.
    let install_update = services.updates.install.clone();
    let backend = match bootstrap::install_window_backend(bootstrap::window_events(&window_state)) {
        Ok(backend) => backend,
        Err(error) => return lifecycle::exit_code(Err(error)),
    };
    let result = cherry_git_gui::run(
        settings,
        recent,
        services.into_gui_services(),
        backend.frame,
        backend.menu_bar,
        bootstrap::window_activation_source(),
        bootstrap::window_placement_source(backend.displays, window_state),
    );
    drop(askpass_server);
    drop(agent_report_server);
    lifecycle::exit_code(lifecycle::finish_run(result, || install_update.relaunch()))
}
