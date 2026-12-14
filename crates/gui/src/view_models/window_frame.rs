//! How the main window is framed on the current OS.

/// Window frame mode, chosen by the composition root from platform support.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowFrame {
    /// Native window with a transparent title bar overlaid by the app's
    /// title bar (the OS rounds corners and animates maximize). macOS only:
    /// the title bar draws macOS traffic lights.
    NativeOverlay {
        /// Height in logical pixels of the native title-bar strip, where the
        /// OS handles double-clicks itself.
        native_title_bar_height: f32,
    },
    /// Undecorated window; the app draws all chrome, with Windows-style
    /// caption buttons (Windows and Linux).
    Frameless {
        /// Whether the app clips rounded corners itself.
        round_corners: bool,
    },
}

/// Where the application menus are shown, chosen by the composition root
/// from platform support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuBarPlacement {
    /// In the app's title bar.
    #[default]
    InWindow,
    /// In the OS menu bar (macOS); the title bar leaves the menus out.
    Native,
}
