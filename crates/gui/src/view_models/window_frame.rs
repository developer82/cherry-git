//! How the main window is framed on the current OS.

/// Window frame mode, chosen by the composition root from platform support.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowFrame {
    /// Native window with a transparent title bar overlaid by the app's
    /// title bar (the OS rounds corners and animates maximize).
    NativeOverlay {
        /// Height in logical pixels of the native title-bar strip, where the
        /// OS handles double-clicks itself.
        native_title_bar_height: f32,
    },
    /// Undecorated window; the app draws all chrome.
    Frameless {
        /// Whether the app clips rounded corners itself.
        round_corners: bool,
    },
}
