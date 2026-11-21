//! The [`AvatarPhoto`] value object.

use crate::errors::DomainError;

/// Bytes per pixel of an [`AvatarPhoto`] (red, green, blue, alpha).
const BYTES_PER_PIXEL: usize = 4;

/// A decoded profile photo: `width` × `height` pixels, 8-bit RGBA, rows top
/// to bottom with no padding.
#[derive(Clone, PartialEq, Eq)]
pub struct AvatarPhoto {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl AvatarPhoto {
    /// Creates a photo from its pixels.
    ///
    /// # Errors
    ///
    /// [`DomainError::InvalidAvatarPhoto`] if a dimension is zero or `rgba`
    /// does not hold exactly `width * height` RGBA pixels.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, DomainError> {
        let expected = usize::try_from(width)
            .ok()
            .zip(usize::try_from(height).ok())
            .and_then(|(width, height)| width.checked_mul(height))
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL));
        if width == 0 || height == 0 || expected != Some(rgba.len()) {
            return Err(DomainError::InvalidAvatarPhoto { width, height });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// RGBA pixel data, `width * height * 4` bytes.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

impl std::fmt::Debug for AvatarPhoto {
    // Pixel data is not useful in logs or test failures.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AvatarPhoto")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_keeps_its_pixels() {
        let photo = AvatarPhoto::new(2, 1, vec![1; 8]).unwrap();
        assert_eq!((photo.width(), photo.height()), (2, 1));
        assert_eq!(photo.rgba(), &[1; 8]);
    }

    #[test]
    fn pixel_data_must_match_the_size() {
        assert_eq!(
            AvatarPhoto::new(2, 2, vec![0; 15]),
            Err(DomainError::InvalidAvatarPhoto {
                width: 2,
                height: 2
            })
        );
        assert!(AvatarPhoto::new(2, 2, vec![0; 17]).is_err());
    }

    #[test]
    fn empty_photos_are_rejected() {
        assert!(AvatarPhoto::new(0, 4, Vec::new()).is_err());
        assert!(AvatarPhoto::new(4, 0, Vec::new()).is_err());
    }

    #[test]
    fn debug_output_omits_pixels() {
        let photo = AvatarPhoto::new(1, 1, vec![0; 4]).unwrap();
        assert_eq!(
            format!("{photo:?}"),
            "AvatarPhoto { width: 1, height: 1, .. }"
        );
    }
}
