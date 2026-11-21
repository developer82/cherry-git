//! OS-specific window integration for the Slint (winit) backend.
//!
//! Each OS module provides `FRAME_SUPPORT` and a `window_attributes` hook that
//! adjusts the native window before it is created.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as os;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod linux;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use linux as os;

/// How the operating system frames the main window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowFrameSupport {
    /// A native window whose title bar is transparent and overlaid by app
    /// content, with the native window buttons hidden. The OS draws rounded
    /// corners and the shadow, and animates maximize (zoom).
    NativeOverlay {
        /// Height in logical pixels of the native title-bar strip at the top
        /// of the window. The OS handles double-clicks there itself (zoom or
        /// minimize, per the user's system setting), so the app must not.
        title_bar_height: f32,
    },
    /// An undecorated window; the app draws all chrome.
    Frameless {
        /// Whether the app must round the window corners itself (the OS
        /// does not).
        app_rounds_corners: bool,
    },
}

/// Selects the winit backend with this OS's window adjustments.
///
/// Call once, before creating any window.
///
/// # Errors
///
/// Returns [`slint::PlatformError`] if the backend cannot be initialized
/// (for example, no display is available).
pub fn install_window_backend() -> Result<WindowFrameSupport, slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".to_owned())
        .with_winit_window_attributes_hook(os::window_attributes)
        .select()?;
    Ok(os::FRAME_SUPPORT)
}

/// Calls `listener` with `true`/`false` whenever `window` gains or loses
/// OS focus (becomes the active window or not). Events are delivered on the
/// UI thread. Does nothing if the window is not backed by winit.
pub fn observe_window_activation(window: &slint::Window, listener: impl Fn(bool) + 'static) {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};

    window.on_winit_window_event(move |_, event| {
        if let WindowEvent::Focused(active) = event {
            listener(*active);
        }
        EventResult::Propagate
    });
}

/// Adjusts a command for running a background tool such as git (for
/// example, so no console window appears on Windows).
pub fn configure_background_command(command: &mut std::process::Command) {
    os::configure_background_command(command);
}

/// Converts a path printed by a command (without the trailing newline) to a
/// [`std::path::PathBuf`]; `None` if the bytes are not a valid path on this
/// OS.
#[must_use]
pub fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    os::path_from_output(bytes)
}
