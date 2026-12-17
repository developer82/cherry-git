//! Takes a picture of a web view, so the app can draw it under its own
//! dialogs and menus (a native web view always covers them).
//!
//! wry has no capture call, and two of the three OS calls are unsafe
//! bindings, so they live in this small crate alone.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod os;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod os;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[path = "linux.rs"]
mod os;

/// A picture of a web view.
pub enum Picture {
    /// An encoded PNG file.
    Png(Vec<u8>),
    /// Uncompressed pixels, eight bits per channel, row by row.
    Rgba {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// `width * height * 4` bytes.
        pixels: Vec<u8>,
    },
}

/// Receives the picture, or `None` when it could not be taken.
pub type Done = Box<dyn FnOnce(Option<Picture>)>;

/// Takes a picture of what `webview` shows. Call on the UI thread; `done`
/// runs there later (never before this returns on macOS).
pub fn capture(webview: &wry::WebView, done: Done) {
    os::capture(webview, done);
}
