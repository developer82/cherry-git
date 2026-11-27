//! Port for decoding images and rendering repository icons.

use std::path::Path;

use cherry_git_domain::{AvatarPhoto, CropRect};
use thiserror::Error;

/// An image could not be used as a repository icon.
#[derive(Debug, Error)]
pub enum IconImageError {
    /// The file could not be read.
    #[error("image file could not be read")]
    Io(#[source] std::io::Error),
    /// The data is not a supported image, or is too large to decode.
    #[error("not a readable image")]
    Unreadable,
}

/// A picked image, ready to frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceImage {
    /// Width of the full image, in pixels.
    pub width: u32,
    /// Height of the full image, in pixels.
    pub height: u32,
    /// The image scaled down for on-screen framing (same aspect ratio).
    pub preview: AvatarPhoto,
}

/// Decodes images and renders repository icons.
///
/// Implementations block on decoding and the file system; call them off the
/// UI thread.
pub trait IconImages: Send + Sync {
    /// Reads and decodes the image at `path`.
    ///
    /// # Errors
    ///
    /// The file cannot be read or is not a usable image.
    fn load_source(&self, path: &Path) -> Result<SourceImage, IconImageError>;

    /// Crops `crop` (in the full image's pixels) out of the image at `path`
    /// and encodes it as a square PNG of
    /// [`REPOSITORY_ICON_SIZE`](cherry_git_domain::REPOSITORY_ICON_SIZE).
    ///
    /// # Errors
    ///
    /// The file cannot be read or is not a usable image.
    fn render_icon(&self, path: &Path, crop: CropRect) -> Result<Vec<u8>, IconImageError>;

    /// Decodes a saved icon.
    ///
    /// # Errors
    ///
    /// The bytes are not a usable image.
    fn decode_icon(&self, bytes: &[u8]) -> Result<AvatarPhoto, IconImageError>;
}
