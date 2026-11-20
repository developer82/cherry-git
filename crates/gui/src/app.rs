//! Window lifecycle and background-work coordination.
//!
//! Thread ownership: `MainWindow` and all Slint models live on the thread
//! that calls [`run`] (the UI thread). Application queries run on a worker
//! thread; results return via `slint::invoke_from_event_loop`.

use std::thread;

use cherry_git_application::GetGreeting;
use slint::ComponentHandle;
use thiserror::Error;

use crate::bindings::apply_home;
use crate::presenters::present_greeting;
use crate::ui::MainWindow;
use crate::view_models::HomeViewModel;

/// Failures starting or running the UI.
#[derive(Debug, Error)]
pub enum GuiError {
    /// The windowing backend could not be initialized or the event loop failed.
    #[error("UI platform error")]
    Platform(#[from] slint::PlatformError),
    /// A background worker thread could not be spawned.
    #[error("failed to start background worker")]
    Worker(#[source] std::io::Error),
}

/// Creates the main window, loads data in the background, and runs the
/// event loop until the window is closed.
///
/// # Errors
///
/// Returns [`GuiError`] if the window cannot be created or the event loop fails.
pub fn run(get_greeting: GetGreeting) -> Result<(), GuiError> {
    let window = MainWindow::new()?;
    apply_home(&window, &HomeViewModel::Loading);

    let weak_window = window.as_weak();
    let worker = thread::Builder::new()
        .name("greeting-loader".to_owned())
        .spawn(move || {
            let view_model = present_greeting(get_greeting.execute());
            let dispatched = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak_window.upgrade() {
                    apply_home(&window, &view_model);
                }
            });
            if let Err(error) = dispatched {
                // The event loop has already quit (e.g. window closed early).
                tracing::warn!(%error, "could not deliver greeting to UI");
            }
        })
        .map_err(GuiError::Worker)?;

    let result = window.run();

    if worker.join().is_err() {
        tracing::error!("greeting loader thread panicked");
    }
    result.map_err(GuiError::from)
}
