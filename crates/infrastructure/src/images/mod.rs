//! Repository icon images, implementing the application's [`IconImages`]
//! port with the `image` crate.
//!
//! Picked files and committed icons are untrusted: they are decoded with
//! size limits, and only clean RGBA pixels or a freshly encoded PNG leave
//! this module.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use cherry_git_application::{IconImageError, IconImages, SourceImage};
use cherry_git_domain::{AvatarPhoto, CropRect, REPOSITORY_ICON_SIZE};
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// Largest picked file read, in bytes.
const MAX_SOURCE_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Largest picked image dimension accepted for decoding (a 33-megapixel
/// camera photo fits).
const MAX_SOURCE_DIMENSION: u32 = 8192;

/// Most memory the decoder may allocate for a picked image.
const MAX_SOURCE_ALLOCATION: u64 = 320 * 1024 * 1024;

/// Largest dimension of a saved icon accepted for decoding (one placed in
/// the repository by hand may be larger than Cherry Git writes).
const MAX_ICON_DIMENSION: u32 = 2048;

/// Most memory the decoder may allocate for a saved icon.
const MAX_ICON_ALLOCATION: u64 = 32 * 1024 * 1024;

/// Longest side of the on-screen framing preview, in pixels.
pub const PREVIEW_SIZE: u32 = 1024;

/// Decodes picked images and renders repository icons as PNG files.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageIconImages;

impl ImageIconImages {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

/// Decodes `bytes` within the given limits, turned upright by its EXIF
/// orientation (photos are often stored sideways).
fn decode(
    bytes: &[u8],
    max_dimension: u32,
    max_alloc: u64,
) -> Result<DynamicImage, IconImageError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| IconImageError::Unreadable)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dimension);
    limits.max_image_height = Some(max_dimension);
    limits.max_alloc = Some(max_alloc);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| IconImageError::Unreadable)?;
    let orientation = decoder
        .orientation()
        .map_err(|_| IconImageError::Unreadable)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| IconImageError::Unreadable)?;
    image.apply_orientation(orientation);
    if image.width() == 0 || image.height() == 0 {
        return Err(IconImageError::Unreadable);
    }
    Ok(image)
}

/// Reads and decodes the picked image at `path`.
fn decode_source(path: &Path) -> Result<DynamicImage, IconImageError> {
    let size = fs::metadata(path).map_err(IconImageError::Io)?.len();
    if size > MAX_SOURCE_FILE_BYTES {
        return Err(IconImageError::Unreadable);
    }
    let bytes = fs::read(path).map_err(IconImageError::Io)?;
    decode(&bytes, MAX_SOURCE_DIMENSION, MAX_SOURCE_ALLOCATION)
}

/// `image` as an [`AvatarPhoto`] (RGBA pixels).
fn photo(image: &DynamicImage) -> Result<AvatarPhoto, IconImageError> {
    let rgba = image.to_rgba8();
    AvatarPhoto::new(rgba.width(), rgba.height(), rgba.into_raw())
        .map_err(|_| IconImageError::Unreadable)
}

/// `crop` limited to `image`'s bounds (at least one pixel).
fn clamp_crop(image: &DynamicImage, crop: CropRect) -> CropRect {
    let (width, height) = (image.width(), image.height());
    let side = crop.side.clamp(1, width.min(height));
    CropRect {
        x: crop.x.min(width - side),
        y: crop.y.min(height - side),
        side,
    }
}

impl IconImages for ImageIconImages {
    fn load_source(&self, path: &Path) -> Result<SourceImage, IconImageError> {
        let image = decode_source(path)?;
        let (width, height) = (image.width(), image.height());
        let preview = if width.max(height) > PREVIEW_SIZE {
            image.resize(PREVIEW_SIZE, PREVIEW_SIZE, FilterType::Triangle)
        } else {
            image
        };
        Ok(SourceImage {
            width,
            height,
            preview: photo(&preview)?,
        })
    }

    fn render_icon(&self, path: &Path, crop: CropRect) -> Result<Vec<u8>, IconImageError> {
        let image = decode_source(path)?;
        let crop = clamp_crop(&image, crop);
        let icon = image
            .crop_imm(crop.x, crop.y, crop.side, crop.side)
            .resize_exact(
                REPOSITORY_ICON_SIZE,
                REPOSITORY_ICON_SIZE,
                FilterType::Lanczos3,
            )
            .to_rgba8();
        let mut png = Cursor::new(Vec::new());
        icon.write_to(&mut png, ImageFormat::Png)
            .map_err(|_| IconImageError::Unreadable)?;
        Ok(png.into_inner())
    }

    fn decode_icon(&self, bytes: &[u8]) -> Result<AvatarPhoto, IconImageError> {
        let image = decode(bytes, MAX_ICON_DIMENSION, MAX_ICON_ALLOCATION)?;
        let (width, height) = (image.width(), image.height());
        if width == height && width <= REPOSITORY_ICON_SIZE {
            return photo(&image);
        }
        // A hand-placed icon: center square, scaled to the icon size.
        let side = width.min(height);
        let square = image.crop_imm((width - side) / 2, (height - side) / 2, side, side);
        let size = side.min(REPOSITORY_ICON_SIZE);
        photo(&square.resize_exact(size, size, FilterType::Triangle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use tempfile::TempDir;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);

    /// A `width` × `height` image whose left half is red and right half
    /// blue, encoded as `format`.
    fn halves(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image =
            RgbaImage::from_fn(width, height, |x, _| if x < width / 2 { RED } else { BLUE });
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, format)
            .expect("encode");
        bytes.into_inner()
    }

    fn file(dir: &TempDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).expect("write");
        path
    }

    fn pixel(photo: &AvatarPhoto, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * photo.width() + x) * 4) as usize;
        photo.rgba()[index..index + 4].try_into().expect("pixel")
    }

    #[test]
    fn sources_keep_their_size_and_get_a_bounded_preview() {
        let dir = TempDir::new().expect("temp dir");
        let small = file(&dir, "small.png", &halves(40, 20, ImageFormat::Png));
        let source = ImageIconImages.load_source(&small).expect("source");
        assert_eq!((source.width, source.height), (40, 20));
        assert_eq!((source.preview.width(), source.preview.height()), (40, 20));

        let large = file(&dir, "large.png", &halves(2048, 1024, ImageFormat::Png));
        let source = ImageIconImages.load_source(&large).expect("source");
        assert_eq!((source.width, source.height), (2048, 1024));
        assert_eq!(
            (source.preview.width(), source.preview.height()),
            (1024, 512)
        );
    }

    #[test]
    fn jpeg_sources_are_read() {
        let dir = TempDir::new().expect("temp dir");
        let path = file(&dir, "photo.jpg", &halves(64, 32, ImageFormat::Jpeg));
        let source = ImageIconImages.load_source(&path).expect("source");
        assert_eq!((source.width, source.height), (64, 32));
    }

    #[test]
    fn garbage_and_missing_files_are_rejected() {
        let dir = TempDir::new().expect("temp dir");
        let garbage = file(&dir, "notes.png", b"not an image");
        assert!(matches!(
            ImageIconImages.load_source(&garbage),
            Err(IconImageError::Unreadable)
        ));
        assert!(matches!(
            ImageIconImages.load_source(&dir.path().join("missing.png")),
            Err(IconImageError::Io(_))
        ));
        assert!(matches!(
            ImageIconImages.render_icon(
                &garbage,
                CropRect {
                    x: 0,
                    y: 0,
                    side: 1
                }
            ),
            Err(IconImageError::Unreadable)
        ));
        assert!(ImageIconImages.decode_icon(b"junk").is_err());
    }

    #[test]
    fn oversized_images_are_rejected() {
        let dir = TempDir::new().expect("temp dir");
        let wide = file(
            &dir,
            "wide.png",
            &halves(MAX_SOURCE_DIMENSION + 1, 1, ImageFormat::Png),
        );
        assert!(matches!(
            ImageIconImages.load_source(&wide),
            Err(IconImageError::Unreadable)
        ));
        let icon = halves(MAX_ICON_DIMENSION + 1, 1, ImageFormat::Png);
        assert!(ImageIconImages.decode_icon(&icon).is_err());
    }

    #[test]
    fn icons_are_the_cropped_square_as_a_small_png() {
        let dir = TempDir::new().expect("temp dir");
        let path = file(&dir, "wide.png", &halves(400, 200, ImageFormat::Png));
        // The right square: all blue.
        let png = ImageIconImages
            .render_icon(
                &path,
                CropRect {
                    x: 200,
                    y: 0,
                    side: 200,
                },
            )
            .expect("render");
        assert_eq!(image::guess_format(&png).expect("format"), ImageFormat::Png);
        let icon = ImageIconImages.decode_icon(&png).expect("decode");
        assert_eq!(
            (icon.width(), icon.height()),
            (REPOSITORY_ICON_SIZE, REPOSITORY_ICON_SIZE)
        );
        assert_eq!(pixel(&icon, 0, 0), BLUE.0);
        assert_eq!(pixel(&icon, 127, 127), BLUE.0);
        assert!(png.len() < 16 * 1024, "{} bytes", png.len());

        // The centered square: red on the left, blue on the right.
        let png = ImageIconImages
            .render_icon(
                &path,
                CropRect {
                    x: 100,
                    y: 0,
                    side: 200,
                },
            )
            .expect("render");
        let icon = ImageIconImages.decode_icon(&png).expect("decode");
        assert_eq!(pixel(&icon, 2, 64), RED.0);
        assert_eq!(pixel(&icon, 125, 64), BLUE.0);
    }

    #[test]
    fn crops_outside_the_image_are_pulled_inside() {
        let dir = TempDir::new().expect("temp dir");
        let path = file(&dir, "wide.png", &halves(400, 200, ImageFormat::Png));
        let png = ImageIconImages
            .render_icon(
                &path,
                CropRect {
                    x: 999,
                    y: 999,
                    side: 999,
                },
            )
            .expect("render");
        let icon = ImageIconImages.decode_icon(&png).expect("decode");
        assert_eq!(pixel(&icon, 64, 64), BLUE.0);
    }

    #[test]
    fn hand_placed_icons_are_squared_and_scaled_down() {
        let icon = ImageIconImages
            .decode_icon(&halves(600, 300, ImageFormat::Png))
            .expect("decode");
        assert_eq!(
            (icon.width(), icon.height()),
            (REPOSITORY_ICON_SIZE, REPOSITORY_ICON_SIZE)
        );
        let small = ImageIconImages
            .decode_icon(&halves(40, 30, ImageFormat::Png))
            .expect("decode");
        assert_eq!((small.width(), small.height()), (30, 30));
        let exact = ImageIconImages
            .decode_icon(&halves(64, 64, ImageFormat::Png))
            .expect("decode");
        assert_eq!((exact.width(), exact.height()), (64, 64));
    }
}
