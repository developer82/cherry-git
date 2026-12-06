//! Wire format between helper processes (askpass, agent reports) and
//! their servers in the app: length-prefixed
//! UTF-8 frames (4-byte big-endian length, then the bytes).
//!
//! Request: token frame, prompt frame. Response: one byte (1 = answered,
//! 0 = cancelled or refused), then an answer frame.

use std::io::{self, Read, Write};

/// Bytes of randomness in a token.
pub(crate) const TOKEN_BYTES: usize = 32;

/// A random token as hex.
pub(crate) fn new_token() -> io::Result<String> {
    let mut bytes = [0; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Compares in time independent of where the texts differ.
pub(crate) fn same_token(expected: &str, actual: &str) -> bool {
    expected.len() == actual.len()
        && expected
            .bytes()
            .zip(actual.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// Largest frame accepted (prompts and answers are short).
pub(crate) const MAX_FRAME_BYTES: u32 = 8 * 1024;

/// Writes `text` as one frame.
pub(crate) fn write_frame(writer: &mut impl Write, text: &str) -> io::Result<()> {
    let length = u32::try_from(text.len())
        .ok()
        .filter(|length| *length <= MAX_FRAME_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(text.as_bytes())
}

/// Reads one frame; rejects oversized frames and invalid UTF-8.
pub(crate) fn read_frame(reader: &mut impl Read) -> io::Result<String> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length);
    if length > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut bytes = vec![0; length as usize];
    reader.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, "héllo").unwrap();
        write_frame(&mut buffer, "").unwrap();
        let mut reader = buffer.as_slice();
        assert_eq!(read_frame(&mut reader).unwrap(), "héllo");
        assert_eq!(read_frame(&mut reader).unwrap(), "");
        assert!(read_frame(&mut reader).is_err());
    }

    #[test]
    fn oversized_and_invalid_frames_are_rejected() {
        let big = "x".repeat(MAX_FRAME_BYTES as usize + 1);
        assert!(write_frame(&mut Vec::new(), &big).is_err());
        let mut header = (MAX_FRAME_BYTES + 1).to_be_bytes().to_vec();
        header.extend([0; 4]);
        assert!(read_frame(&mut header.as_slice()).is_err());
        let invalid = [0, 0, 0, 1, 0xff];
        assert!(read_frame(&mut invalid.as_slice()).is_err());
    }
}
