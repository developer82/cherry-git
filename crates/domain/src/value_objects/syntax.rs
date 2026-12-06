//! Syntax highlighting results: what each part of a line of code is
//! (keyword, string, comment…). Colors are chosen by the presentation
//! layer from these styles.

/// What a run of code is, for coloring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyntaxStyle {
    /// Anything else (identifiers, whitespace, plain text).
    #[default]
    Plain,
    /// Language keywords and storage modifiers.
    Keyword,
    /// String and character literals.
    String,
    /// Comments.
    Comment,
    /// Numeric literals.
    Number,
    /// Built-in and named constants (`true`, `None`, `MAX`).
    Constant,
    /// Type and class names.
    Type,
    /// Function and method names.
    Function,
    /// Operators.
    Operator,
    /// Punctuation and brackets.
    Punctuation,
    /// Attributes, annotations, decorators, and macros.
    Attribute,
    /// Markup tags and property names (HTML tags, JSON keys).
    Tag,
    /// Markup headings and emphasis.
    Heading,
    /// Code the grammar marks as invalid.
    Invalid,
}

/// A styled run of one line: bytes `start..end` of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxSpan {
    /// First byte of the run in the line.
    pub start: usize,
    /// Byte after the run.
    pub end: usize,
    /// What the run is.
    pub style: SyntaxStyle,
}

/// The styled runs of one line of code (without its line break). Bytes not
/// covered by a span are [`SyntaxStyle::Plain`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HighlightedLine {
    /// Non-overlapping runs in order.
    pub spans: Vec<SyntaxSpan>,
}

impl HighlightedLine {
    /// The style of byte `index` of the line.
    #[must_use]
    pub fn style_at(&self, index: usize) -> SyntaxStyle {
        self.spans
            .iter()
            .find(|span| span.start <= index && index < span.end)
            .map_or(SyntaxStyle::Plain, |span| span.style)
    }

    /// Adds a run, merging it into the previous one when they touch and
    /// share a style; plain and empty runs are skipped.
    pub fn push(&mut self, start: usize, end: usize, style: SyntaxStyle) {
        if start >= end || style == SyntaxStyle::Plain {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.end == start
            && last.style == style
        {
            last.end = end;
            return;
        }
        self.spans.push(SyntaxSpan { start, end, style });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_runs_of_one_style_merge() {
        let mut line = HighlightedLine::default();
        line.push(0, 2, SyntaxStyle::Keyword);
        line.push(2, 4, SyntaxStyle::Keyword);
        line.push(4, 5, SyntaxStyle::Plain);
        line.push(5, 5, SyntaxStyle::String);
        line.push(6, 8, SyntaxStyle::String);
        assert_eq!(
            line.spans,
            vec![
                SyntaxSpan {
                    start: 0,
                    end: 4,
                    style: SyntaxStyle::Keyword
                },
                SyntaxSpan {
                    start: 6,
                    end: 8,
                    style: SyntaxStyle::String
                },
            ]
        );
    }

    #[test]
    fn uncovered_bytes_are_plain() {
        let mut line = HighlightedLine::default();
        line.push(2, 3, SyntaxStyle::Number);
        assert_eq!(line.style_at(1), SyntaxStyle::Plain);
        assert_eq!(line.style_at(2), SyntaxStyle::Number);
        assert_eq!(line.style_at(3), SyntaxStyle::Plain);
    }
}
