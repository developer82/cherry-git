//! What the platform reports about the main window's use: focus changes,
//! visibility changes, and user input.

/// One window activity event, delivered on the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowActivity {
    /// The window became (`true`) or stopped being (`false`) the active,
    /// focused window.
    Focused(bool),
    /// The window became fully hidden (`true`, e.g. covered or on another
    /// workspace) or visible again (`false`). Not reported by every
    /// platform; a window is assumed visible until told otherwise.
    Occluded(bool),
    /// The user moved the pointer over the window, clicked, scrolled,
    /// touched, or typed.
    Input,
}
