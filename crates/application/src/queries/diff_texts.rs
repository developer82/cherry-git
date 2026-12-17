//! Query reading both versions of a changed file: as text, or as images or
//! videos to preview.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{
    ChangeSide, ChangeTarget, FileComparison, MAX_PREVIEW_BYTES, MediaFile, TextDocument,
    TextDocumentError,
};
use thiserror::Error;

use crate::ports::diff_sides::{DiffSides, FileVersions};
use crate::ports::file_history::FileHistorySource;
use crate::ports::git_repository::GitError;
use crate::ports::repository_files::RepositoryFiles;
use crate::queries::file_history::{FileHistoryError, ReadFileVersion};

/// Why the versions cannot be compared as text.
#[derive(Debug, Error)]
pub enum DiffTextsError {
    /// git failed.
    #[error(transparent)]
    Git(#[from] GitError),
    /// A version could not be read.
    #[error(transparent)]
    Version(#[from] FileHistoryError),
    /// A version is binary, too large, or not UTF-8.
    #[error(transparent)]
    NotText(#[from] TextDocumentError),
}

/// Both versions of a file with `\n` line breaks; a version that does not
/// exist is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffTexts {
    /// Before the change.
    pub old: String,
    /// After the change.
    pub new: String,
}

/// One version of a file that can be previewed in another version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaVersion {
    /// An image or video.
    File(MediaFile),
    /// Something else, such as a Git LFS pointer or a format not known.
    Other,
}

/// Both versions of an image or video; `None` where the file does not
/// exist. At least one can be previewed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaVersions {
    /// Before the change (the current side of a conflict).
    pub old: Option<MediaVersion>,
    /// After the change (the incoming side of a conflict).
    pub new: Option<MediaVersion>,
}

/// Both versions of a file, as what they can be shown as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffVersions {
    /// Text to compare.
    Text(DiffTexts),
    /// Images or videos.
    Media(MediaVersions),
}

/// Reads both whole versions of a changed file.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadDiffTexts {
    sides: Arc<dyn DiffSides>,
    read: ReadFileVersion,
}

impl LoadDiffTexts {
    /// Creates the query with the injected ports.
    #[must_use]
    pub fn new(
        sides: Arc<dyn DiffSides>,
        source: Arc<dyn FileHistorySource>,
        files: Arc<dyn RepositoryFiles>,
    ) -> Self {
        Self {
            sides,
            read: ReadFileVersion::new(source, files),
        }
    }

    /// The versions of `path` that `target` compares.
    ///
    /// # Errors
    ///
    /// git fails, or a version is neither text nor media.
    pub fn changed(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
    ) -> Result<DiffVersions, DiffTextsError> {
        decode(self.sides.changed(root, target, path)?)
    }

    /// The versions of the uncommitted file `path` on `side`.
    ///
    /// # Errors
    ///
    /// git fails, or a version is neither text nor media.
    pub fn uncommitted(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
    ) -> Result<DiffVersions, DiffTextsError> {
        decode(self.sides.uncommitted(root, side, path)?)
    }

    /// Both sides of the conflicted file `path`.
    ///
    /// # Errors
    ///
    /// git fails, or a side is neither text nor media.
    pub fn conflicted(&self, root: &Path, path: &str) -> Result<DiffVersions, DiffTextsError> {
        decode(self.sides.conflicted(root, path)?)
    }

    /// The versions `comparison` names.
    ///
    /// # Errors
    ///
    /// Reading fails, or a version is neither text nor media.
    pub fn compared(
        &self,
        root: &Path,
        comparison: &FileComparison,
    ) -> Result<DiffVersions, DiffTextsError> {
        let old = match &comparison.left {
            Some(side) => self.read.bytes(root, side)?,
            None => None,
        };
        let new = self.read.bytes(root, &comparison.right)?;
        decode(FileVersions { old, new })
    }
}

/// `versions` as text, else as media, else why they are not text.
fn decode(versions: FileVersions) -> Result<DiffVersions, DiffTextsError> {
    let not_text = match texts(&versions) {
        Ok(texts) => return Ok(DiffVersions::Text(texts)),
        Err(error) => error,
    };
    let too_large = |bytes: &Option<Vec<u8>>| {
        bytes
            .as_ref()
            .is_some_and(|bytes| bytes.len() > MAX_PREVIEW_BYTES)
    };
    if too_large(&versions.old) || too_large(&versions.new) {
        return Err(not_text.into());
    }
    let media = |bytes: Option<Vec<u8>>| {
        bytes.map(|bytes| MediaFile::new(bytes).map_or(MediaVersion::Other, MediaVersion::File))
    };
    let versions = MediaVersions {
        old: media(versions.old),
        new: media(versions.new),
    };
    if [&versions.old, &versions.new]
        .into_iter()
        .any(|version| matches!(version, Some(MediaVersion::File(_))))
    {
        Ok(DiffVersions::Media(versions))
    } else {
        Err(not_text.into())
    }
}

fn texts(versions: &FileVersions) -> Result<DiffTexts, TextDocumentError> {
    let text = |bytes: &Option<Vec<u8>>| match bytes {
        Some(bytes) => TextDocument::decode(bytes).map(|document| document.text),
        None => Ok(String::new()),
    };
    Ok(DiffTexts {
        old: text(&versions.old)?,
        new: text(&versions.new)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIF: &[u8] = b"GIF89a\0\xff";

    fn text_of(versions: FileVersions) -> Result<DiffTexts, DiffTextsError> {
        match decode(versions)? {
            DiffVersions::Text(texts) => Ok(texts),
            DiffVersions::Media(media) => panic!("not text: {media:?}"),
        }
    }

    fn gif() -> MediaVersion {
        MediaVersion::File(MediaFile::new(GIF.to_vec()).unwrap())
    }

    #[test]
    fn images_are_media_and_a_missing_version_stays_missing() {
        let added = decode(FileVersions {
            old: None,
            new: Some(GIF.to_vec()),
        });
        assert_eq!(
            added.unwrap(),
            DiffVersions::Media(MediaVersions {
                old: None,
                new: Some(gif()),
            })
        );
    }

    #[test]
    fn a_version_that_is_not_media_is_told_apart() {
        let pointer = decode(FileVersions {
            old: Some(b"version https://git-lfs.github.com/spec/v1\n".to_vec()),
            new: Some(GIF.to_vec()),
        });
        assert_eq!(
            pointer.unwrap(),
            DiffVersions::Media(MediaVersions {
                old: Some(MediaVersion::Other),
                new: Some(gif()),
            })
        );
    }

    #[test]
    fn media_over_the_limit_is_refused() {
        let mut large = GIF.to_vec();
        large.resize(MAX_PREVIEW_BYTES + 1, 0);
        assert!(matches!(
            decode(FileVersions {
                old: Some(GIF.to_vec()),
                new: Some(large),
            }),
            Err(DiffTextsError::NotText(_))
        ));
    }

    #[test]
    fn versions_are_decoded_with_line_feeds() {
        let texts = text_of(FileVersions {
            old: Some(b"a\r\nb\r\n".to_vec()),
            new: Some(b"a\n".to_vec()),
        })
        .unwrap();
        assert_eq!(texts.old, "a\nb\n");
        assert_eq!(texts.new, "a\n");
    }

    #[test]
    fn a_missing_version_is_empty() {
        let texts = text_of(FileVersions {
            old: None,
            new: Some(b"new".to_vec()),
        })
        .unwrap();
        assert_eq!(texts.old, "");
        assert_eq!(texts.new, "new");
    }

    #[test]
    fn binary_versions_are_refused() {
        let binary = FileVersions {
            old: None,
            new: Some(vec![0, 1, 2]),
        };
        assert!(matches!(
            decode(binary),
            Err(DiffTextsError::NotText(TextDocumentError::Binary))
        ));
    }
}
