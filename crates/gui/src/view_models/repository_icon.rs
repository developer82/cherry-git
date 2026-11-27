//! The repository icon editor's framing, for the `RepoIconBridge` global.

/// Where the picked image lies relative to the icon circle's bounding
/// square (in widths of that square), and the zoom slider's state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconEditorView {
    /// Left edge of the image.
    pub x: f32,
    /// Top edge of the image.
    pub y: f32,
    /// Width of the image.
    pub width: f32,
    /// Height of the image.
    pub height: f32,
    /// The zoom factor (1 is "cover").
    pub zoom: f32,
    /// The slider's largest zoom.
    pub max_zoom: f32,
}

impl Default for IconEditorView {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            zoom: 1.0,
            max_zoom: 1.0,
        }
    }
}
