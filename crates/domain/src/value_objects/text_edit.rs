//! Changes to a text reported by an editor that counts in UTF-16 units.

/// Replaces part of a text. Offsets count UTF-16 code units, as web-based
/// editors do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// Where the replaced part starts.
    pub offset: usize,
    /// Length of the replaced part.
    pub length: usize,
    /// What replaces it.
    pub text: String,
}

/// Length of `text` in UTF-16 code units.
#[must_use]
pub fn utf16_length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text` with `edits` applied, each relative to the text before all of
/// them. `None` when an edit does not fit the text (it is out of range,
/// splits a character, or overlaps another edit) or the result is not
/// `expected` UTF-16 units long: the editor's text and ours differ then, and
/// the whole text must be read again.
#[must_use]
pub fn apply_text_edits(text: &str, edits: &[TextEdit], expected: usize) -> Option<String> {
    let mut ordered: Vec<&TextEdit> = edits.iter().collect();
    ordered.sort_by_key(|edit| edit.offset);
    let added: usize = edits.iter().map(|edit| edit.text.len()).sum();
    let mut result = String::with_capacity(text.len() + added);
    // How far the text was copied, in bytes and in UTF-16 units.
    let (mut byte, mut unit) = (0, 0);
    for edit in ordered {
        let start = advance(text, byte, edit.offset.checked_sub(unit)?)?;
        result.push_str(&text[byte..start]);
        result.push_str(&edit.text);
        byte = advance(text, start, edit.length)?;
        unit = edit.offset + edit.length;
    }
    result.push_str(&text[byte..]);
    (utf16_length(&result) == expected).then_some(result)
}

/// The byte offset `units` UTF-16 units after byte offset `from`, or `None`
/// past the end or inside a character.
fn advance(text: &str, from: usize, units: usize) -> Option<usize> {
    let mut left = units;
    let mut byte = from;
    for character in text[from..].chars() {
        if left == 0 {
            break;
        }
        left = left.checked_sub(character.len_utf16())?;
        byte += character.len_utf8();
    }
    (left == 0).then_some(byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(offset: usize, length: usize, text: &str) -> TextEdit {
        TextEdit {
            offset,
            length,
            text: text.into(),
        }
    }

    #[test]
    fn inserts_replaces_and_deletes() {
        assert_eq!(
            apply_text_edits("abc", &[edit(1, 0, "X")], 4).as_deref(),
            Some("aXbc")
        );
        assert_eq!(
            apply_text_edits("abc", &[edit(0, 3, "")], 0).as_deref(),
            Some("")
        );
        assert_eq!(
            apply_text_edits("abc", &[edit(3, 0, "d")], 4).as_deref(),
            Some("abcd")
        );
    }

    #[test]
    fn several_edits_refer_to_the_original_text_in_any_order() {
        let edits = [edit(4, 1, "YY"), edit(0, 1, "X")];
        assert_eq!(
            apply_text_edits("a b c", &edits, 6).as_deref(),
            Some("X b YY")
        );
    }

    #[test]
    fn offsets_count_utf16_units() {
        // The emoji is two units and four bytes; "é" one unit, two bytes.
        assert_eq!(utf16_length("é😀x"), 4);
        assert_eq!(
            apply_text_edits("é😀x", &[edit(3, 1, "y")], 4).as_deref(),
            Some("é😀y")
        );
    }

    #[test]
    fn edits_that_do_not_fit_are_refused() {
        // Past the end, inside a character, overlapping.
        assert_eq!(apply_text_edits("abc", &[edit(4, 0, "x")], 4), None);
        assert_eq!(apply_text_edits("😀", &[edit(1, 0, "x")], 3), None);
        let overlapping = [edit(0, 2, ""), edit(1, 1, "")];
        assert_eq!(apply_text_edits("abc", &overlapping, 1), None);
    }

    #[test]
    fn a_different_length_is_refused() {
        assert_eq!(apply_text_edits("abc", &[edit(0, 0, "x")], 9), None);
    }
}
