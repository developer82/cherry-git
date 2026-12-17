//! Images and videos that can be previewed, recognized by their content.

use std::fmt;
use std::sync::Arc;

/// Largest file previewed, in bytes.
pub const MAX_PREVIEW_BYTES: usize = 64 * 1024 * 1024;

/// How many leading bytes may name a WebM file's document type.
const EBML_SNIFF_BYTES: usize = 64;

/// How a previewed file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// A still or animated picture.
    Image,
    /// A video.
    Video,
}

/// A media format that can be previewed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    /// PNG image.
    Png,
    /// JPEG image.
    Jpeg,
    /// GIF image.
    Gif,
    /// WebP image.
    Webp,
    /// Windows bitmap.
    Bmp,
    /// Windows icon.
    Ico,
    /// AVIF image.
    Avif,
    /// TIFF image.
    Tiff,
    /// HEIC image.
    Heic,
    /// MP4 or QuickTime video.
    Mp4,
    /// WebM video.
    Webm,
}

impl MediaType {
    /// The format of a file with this content, or `None` when it is not one
    /// that can be previewed. The file's name plays no part, so content
    /// cannot pass for another type.
    #[must_use]
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        let at = |offset: usize, magic: &[u8]| {
            bytes
                .get(offset..)
                .is_some_and(|rest| rest.starts_with(magic))
        };
        Some(if at(0, b"\x89PNG\r\n\x1a\n") {
            Self::Png
        } else if at(0, b"\xff\xd8\xff") {
            Self::Jpeg
        } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
            Self::Gif
        } else if at(0, b"RIFF") && at(8, b"WEBP") {
            Self::Webp
        } else if at(0, b"BM") && at(6, &[0; 4]) {
            // The bytes after the file's size are reserved.
            Self::Bmp
        } else if at(0, &[0, 0, 1, 0]) && bytes.len() > 6 && !at(4, &[0, 0]) {
            // The number of pictures follows.
            Self::Ico
        } else if at(0, b"II*\0") || at(0, b"MM\0*") {
            Self::Tiff
        } else if at(0, b"\x1a\x45\xdf\xa3") {
            let header = &bytes[..bytes.len().min(EBML_SNIFF_BYTES)];
            return header
                .windows(4)
                .any(|word| word == b"webm")
                .then_some(Self::Webm);
        } else if at(4, b"ftyp") {
            return by_brand(bytes);
        } else {
            return None;
        })
    }

    /// Whether it is an image or a video.
    #[must_use]
    pub fn kind(self) -> MediaKind {
        match self {
            Self::Mp4 | Self::Webm => MediaKind::Video,
            _ => MediaKind::Image,
        }
    }

    /// The MIME type web views know it by.
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ico => "image/x-icon",
            Self::Avif => "image/avif",
            Self::Tiff => "image/tiff",
            Self::Heic => "image/heic",
            // Also for QuickTime files: Chromium refuses their own type
            // but plays the content.
            Self::Mp4 => "video/mp4",
            Self::Webm => "video/webm",
        }
    }
}

/// The type an ISO media file (MP4 and its relatives) declares: its main
/// brand, then the ones it is compatible with.
fn by_brand(bytes: &[u8]) -> Option<MediaType> {
    let size = bytes
        .first_chunk::<4>()
        .map(|size| u32::from_be_bytes(*size))
        .and_then(|size| usize::try_from(size).ok())?;
    let header = bytes.get(8..size.min(bytes.len()))?;
    let brands: Vec<&[u8]> = header
        .chunks_exact(4)
        .enumerate()
        // The second word is the main brand's version.
        .filter(|(index, _)| *index != 1)
        .map(|(_, brand)| brand)
        .collect();
    let main = *brands.first()?;
    if main == b"M4A " || main == b"M4B " {
        return None;
    }
    let any = |known: &[&[u8]]| brands.iter().any(|brand| known.contains(brand));
    if any(&[b"avif", b"avis"]) {
        Some(MediaType::Avif)
    } else if any(&[b"heic", b"heix", b"hevc", b"hevx"]) {
        Some(MediaType::Heic)
    } else if any(&[
        b"isom", b"iso2", b"iso4", b"iso5", b"iso6", b"mp41", b"mp42", b"avc1", b"M4V ", b"qt  ",
    ]) {
        Some(MediaType::Mp4)
    } else {
        None
    }
}

/// Whether `path` is named like a file that can be previewed, so reading
/// it to find out is worthwhile.
#[must_use]
pub fn is_media_path(path: &str) -> bool {
    const EXTENSIONS: [&str; 18] = [
        "png", "apng", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "ico", "cur", "avif", "tif",
        "tiff", "heic", "mp4", "m4v", "mov", "webm",
    ];
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// An image or video file's content.
#[derive(Clone, PartialEq, Eq)]
pub struct MediaFile {
    /// Its format.
    pub media_type: MediaType,
    /// The whole file.
    pub bytes: Arc<[u8]>,
}

impl MediaFile {
    /// `bytes` as a file to preview, or `None` when its format is not known
    /// or it is larger than [`MAX_PREVIEW_BYTES`].
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        if bytes.len() > MAX_PREVIEW_BYTES {
            return None;
        }
        MediaType::detect(&bytes).map(|media_type| Self {
            media_type,
            bytes: bytes.into(),
        })
    }
}

impl fmt::Debug for MediaFile {
    /// Without the content, which would fill a log.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MediaFile")
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(brands: &[&[u8; 4]]) -> Vec<u8> {
        let mut bytes = u32::try_from(12 + brands.len() * 4)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        bytes.extend_from_slice(b"ftyp");
        bytes.extend_from_slice(brands[0]);
        bytes.extend_from_slice(&[0; 4]);
        for brand in &brands[1..] {
            bytes.extend_from_slice(*brand);
        }
        bytes.extend_from_slice(b"mdatmp42");
        bytes
    }

    #[test]
    fn formats_are_recognized_by_content() {
        let cases: [(&[u8], MediaType, &str); 11] = [
            (b"\x89PNG\r\n\x1a\n....", MediaType::Png, "image/png"),
            (b"\xff\xd8\xff\xe0", MediaType::Jpeg, "image/jpeg"),
            (b"GIF87a", MediaType::Gif, "image/gif"),
            (b"GIF89a", MediaType::Gif, "image/gif"),
            (
                b"RIFF\x01\x02\x03\x04WEBPVP8 ",
                MediaType::Webp,
                "image/webp",
            ),
            (
                b"BM\x10\x00\x00\x00\x00\x00\x00\x00\x36",
                MediaType::Bmp,
                "image/bmp",
            ),
            (b"\0\0\x01\0\x02\0\x10", MediaType::Ico, "image/x-icon"),
            (b"II*\0\x08", MediaType::Tiff, "image/tiff"),
            (b"MM\0*\x08", MediaType::Tiff, "image/tiff"),
            (
                b"\x1a\x45\xdf\xa3\x9f\x42\x82\x84webm",
                MediaType::Webm,
                "video/webm",
            ),
            (b"\xff\xd8\xff\xdb", MediaType::Jpeg, "image/jpeg"),
        ];
        for (bytes, expected, mime) in cases {
            assert_eq!(MediaType::detect(bytes), Some(expected));
            assert_eq!(expected.mime(), mime);
        }
        assert_eq!(MediaType::Png.kind(), MediaKind::Image);
        assert_eq!(MediaType::Webm.kind(), MediaKind::Video);
    }

    #[test]
    fn iso_files_are_told_apart_by_brand() {
        let cases = [
            (iso(&[b"isom", b"mp42"]), Some(MediaType::Mp4)),
            (iso(&[b"qt  "]), Some(MediaType::Mp4)),
            (iso(&[b"mif1", b"avif"]), Some(MediaType::Avif)),
            (iso(&[b"mif1", b"heic"]), Some(MediaType::Heic)),
            (iso(&[b"M4A ", b"mp42"]), None),
            (iso(&[b"crx "]), None),
        ];
        for (bytes, expected) in cases {
            assert_eq!(MediaType::detect(&bytes), expected);
        }
        assert_eq!(MediaType::Avif.mime(), "image/avif");
        assert_eq!(MediaType::Heic.mime(), "image/heic");
        assert_eq!(MediaType::Mp4.mime(), "video/mp4");
        assert_eq!(MediaType::Mp4.kind(), MediaKind::Video);
    }

    #[test]
    fn other_and_truncated_content_is_not_media() {
        let cases: [&[u8]; 11] = [
            b"",
            b"\x89PNG",
            b"GIF",
            b"RIFF\x01\x02\x03\x04WAVE",
            b"BM is how this text starts",
            b"\0\0\x01\0\0\0\0",
            b"\x1a\x45\xdf\xa3matroska",
            b"\0\0\0\x18ftyp",
            b"\0\0\0\x01ftypmp42",
            b"<svg xmlns='http://www.w3.org/2000/svg'/>",
            b"version https://git-lfs.github.com/spec/v1\n",
        ];
        for bytes in cases {
            assert_eq!(MediaType::detect(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn media_paths_are_known_by_extension() {
        for path in ["a.png", "dir.d/B.JPG", "x.y.webm", "m.MoV"] {
            assert!(is_media_path(path), "{path}");
        }
        for path in ["png", "a.svg", "a.png/readme", "a.mkv", "", "a."] {
            assert!(!is_media_path(path), "{path}");
        }
    }

    #[test]
    fn files_keep_their_content_out_of_logs_and_have_a_size_limit() {
        let file = MediaFile::new(b"GIF89a-content".to_vec()).unwrap();
        assert_eq!(
            format!("{file:?}"),
            "MediaFile { media_type: Gif, bytes: 14 }"
        );
        assert_eq!(MediaFile::new(b"text".to_vec()), None);
        let mut large = b"GIF89a".to_vec();
        large.resize(MAX_PREVIEW_BYTES, 0);
        assert!(MediaFile::new(large.clone()).is_some());
        large.push(0);
        assert_eq!(MediaFile::new(large), None);
    }
}
