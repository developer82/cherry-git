//! The text of a file opened in the quick editor: which files can be
//! edited (UTF-8 text, not too large), and how their line endings and
//! byte-order mark are kept when the edited text is saved.

use thiserror::Error;

/// Largest file the quick editor opens, in bytes.
pub const MAX_EDITABLE_BYTES: usize = 2 * 1024 * 1024;

/// How many leading bytes are checked for a NUL byte (a binary file).
const BINARY_SNIFF_BYTES: usize = 8 * 1024;

const BOM: &str = "\u{feff}";

/// Why a file cannot be edited as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TextDocumentError {
    /// The file is larger than [`MAX_EDITABLE_BYTES`].
    #[error("the file is too large to edit ({0} bytes)")]
    TooLarge(usize),
    /// The file looks binary (it has a NUL byte).
    #[error("the file is binary")]
    Binary,
    /// The file is not valid UTF-8.
    #[error("the file is not UTF-8 text")]
    NotUtf8,
}

/// The line ending a file uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    /// `\n` (or mixed endings, kept exactly as they are).
    #[default]
    Lf,
    /// Every line ends with `\r\n`.
    CrLf,
}

/// A text file prepared for editing: `text` uses `\n` line endings when
/// the file consistently used `\r\n`, and has no byte-order mark; both are
/// put back by [`TextDocument::encode`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextDocument {
    /// The text to edit.
    pub text: String,
    /// The file's line ending.
    pub line_ending: LineEnding,
    /// Whether the file starts with a UTF-8 byte-order mark.
    pub bom: bool,
}

impl TextDocument {
    /// Reads `bytes` as an editable text file.
    ///
    /// # Errors
    ///
    /// The file is too large, binary, or not UTF-8.
    pub fn decode(bytes: &[u8]) -> Result<Self, TextDocumentError> {
        if bytes.len() > MAX_EDITABLE_BYTES {
            return Err(TextDocumentError::TooLarge(bytes.len()));
        }
        let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)];
        if sniff.contains(&0) {
            return Err(TextDocumentError::Binary);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| TextDocumentError::NotUtf8)?;
        let (bom, text) = match text.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let line_ending = detect_line_ending(text);
        let text = match line_ending {
            LineEnding::CrLf => text.replace("\r\n", "\n"),
            LineEnding::Lf => text.to_owned(),
        };
        Ok(Self {
            text,
            line_ending,
            bom,
        })
    }

    /// The file content for the edited `text`, with this document's line
    /// ending and byte-order mark.
    #[must_use]
    pub fn encode(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + BOM.len());
        if self.bom {
            out.push_str(BOM);
        }
        match self.line_ending {
            LineEnding::CrLf => out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n")),
            LineEnding::Lf => out.push_str(text),
        }
        out
    }
}

/// `CrLf` only when there is a line break and every `\n` follows a `\r`:
/// mixed files are kept byte for byte.
fn detect_line_ending(text: &str) -> LineEnding {
    let bytes = text.as_bytes();
    let mut breaks = 0usize;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            if index == 0 || bytes[index - 1] != b'\r' {
                return LineEnding::Lf;
            }
            breaks += 1;
        }
    }
    if breaks > 0 {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_round_trips() {
        let document = TextDocument::decode(b"fn main() {}\n").unwrap();
        assert_eq!(document.text, "fn main() {}\n");
        assert_eq!(document.line_ending, LineEnding::Lf);
        assert!(!document.bom);
        assert_eq!(document.encode(&document.text), "fn main() {}\n");
    }

    #[test]
    fn crlf_is_normalized_and_restored() {
        let document = TextDocument::decode(b"a\r\nb\r\n").unwrap();
        assert_eq!(document.text, "a\nb\n");
        assert_eq!(document.line_ending, LineEnding::CrLf);
        assert_eq!(document.encode("a\nb\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn mixed_line_endings_are_kept_as_they_are() {
        let document = TextDocument::decode(b"a\r\nb\nc").unwrap();
        assert_eq!(document.line_ending, LineEnding::Lf);
        assert_eq!(document.text, "a\r\nb\nc");
        assert_eq!(document.encode(&document.text), "a\r\nb\nc");
    }

    #[test]
    fn text_without_line_breaks_is_lf() {
        assert_eq!(
            TextDocument::decode(b"one line").unwrap().line_ending,
            LineEnding::Lf
        );
        assert_eq!(TextDocument::decode(b"").unwrap().text, "");
    }

    #[test]
    fn byte_order_mark_is_hidden_and_restored() {
        let document = TextDocument::decode("\u{feff}hi\r\n".as_bytes()).unwrap();
        assert!(document.bom);
        assert_eq!(document.text, "hi\n");
        assert_eq!(document.encode("hi!\n"), "\u{feff}hi!\r\n");
    }

    #[test]
    fn binary_files_are_refused() {
        assert_eq!(
            TextDocument::decode(b"PNG\0\x01"),
            Err(TextDocumentError::Binary)
        );
    }

    #[test]
    fn invalid_utf8_is_refused() {
        assert_eq!(
            TextDocument::decode(&[0x66, 0xff, 0x66]),
            Err(TextDocumentError::NotUtf8)
        );
    }

    #[test]
    fn large_files_are_refused() {
        let bytes = vec![b'a'; MAX_EDITABLE_BYTES + 1];
        assert_eq!(
            TextDocument::decode(&bytes),
            Err(TextDocumentError::TooLarge(MAX_EDITABLE_BYTES + 1))
        );
        assert!(TextDocument::decode(&bytes[..MAX_EDITABLE_BYTES]).is_ok());
    }
}
