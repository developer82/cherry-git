//! Light Markdown for the side agent's answers: paragraphs, bullet and
//! numbered lists, headings (shown as bold paragraphs), fenced code blocks,
//! and inline `code` and **bold**. Commit ids and branch names the
//! repository knows become references the user can click.

/// How a piece of inline text is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanStyle {
    /// Normal text.
    Plain,
    /// Bold text.
    Bold,
    /// Inline code.
    Code,
    /// A commit id known to the repository.
    CommitRef,
    /// A branch name known to the repository.
    BranchRef,
}

/// A run of inline text with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The text.
    pub text: String,
    /// How it is shown.
    pub style: SpanStyle,
}

/// A block of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A paragraph (headings become bold paragraphs).
    Paragraph(Vec<Span>),
    /// A list item; `marker` is `•` or the number with its dot (`1.`).
    ListItem {
        /// Bullet or number shown before the item.
        marker: String,
        /// The item's text.
        spans: Vec<Span>,
    },
    /// A fenced code block, without the fences.
    Code(String),
}

/// Tells which words are references to the repository.
pub trait RefLookup {
    /// Whether `word` (at least 7 hex characters) is a known commit id
    /// prefix.
    fn is_commit(&self, word: &str) -> bool;
    /// Whether `word` names a known branch.
    fn is_branch(&self, word: &str) -> bool;
}

/// A lookup that knows no references.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRefs;

impl RefLookup for NoRefs {
    fn is_commit(&self, _word: &str) -> bool {
        false
    }
    fn is_branch(&self, _word: &str) -> bool {
        false
    }
}

/// Splits `text` into blocks.
#[must_use]
pub fn parse_markdown(text: &str, refs: &dyn RefLookup) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(lines) = code.as_mut() {
            if trimmed.starts_with("```") {
                blocks.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if trimmed.starts_with("```") {
            flush(&mut blocks, &mut paragraph, refs);
            code = Some(Vec::new());
        } else if trimmed.is_empty() {
            flush(&mut blocks, &mut paragraph, refs);
        } else if let Some((marker, rest)) = list_item(trimmed) {
            flush(&mut blocks, &mut paragraph, refs);
            blocks.push(Block::ListItem {
                marker,
                spans: parse_inline(rest, refs),
            });
        } else if let Some(heading) = heading(trimmed) {
            flush(&mut blocks, &mut paragraph, refs);
            blocks.push(Block::Paragraph(vec![Span {
                text: strip_markers(heading),
                style: SpanStyle::Bold,
            }]));
        } else if let (true, Some(Block::ListItem { spans, .. })) = (
            paragraph.is_empty() && line.starts_with("  "),
            blocks.last_mut(),
        ) {
            // An indented line continues the list item above.
            push(spans, " ", SpanStyle::Plain);
            for span in parse_inline(trimmed, refs) {
                push(spans, &span.text, span.style);
            }
        } else {
            paragraph.push(trimmed);
        }
    }
    if let Some(lines) = code {
        blocks.push(Block::Code(lines.join("\n")));
    }
    flush(&mut blocks, &mut paragraph, refs);
    blocks
}

fn flush(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>, refs: &dyn RefLookup) {
    if paragraph.is_empty() {
        return;
    }
    blocks.push(Block::Paragraph(parse_inline(&paragraph.join(" "), refs)));
    paragraph.clear();
}

fn list_item(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("•".to_owned(), rest.trim()));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let rest = line[digits..]
        .strip_prefix(". ")
        .or_else(|| line[digits..].strip_prefix(") "))?;
    Some((format!("{}.", &line[..digits]), rest.trim()))
}

fn heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    (1..=6)
        .contains(&hashes)
        .then(|| line[hashes..].strip_prefix(' '))
        .flatten()
        .map(str::trim)
}

fn strip_markers(text: &str) -> String {
    text.replace("**", "").replace('`', "")
}

/// Splits one line of inline Markdown into spans.
#[must_use]
pub fn parse_inline(text: &str, refs: &dyn RefLookup) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let code = rest.find('`');
        let bold = rest.find("**");
        let next = match (code, bold) {
            (Some(c), Some(b)) => Some(c.min(b)),
            (c, b) => c.or(b),
        };
        let Some(start) = next else {
            push_plain(&mut spans, rest, refs);
            break;
        };
        let (marker, style) = if code == Some(start) {
            ("`", SpanStyle::Code)
        } else {
            ("**", SpanStyle::Bold)
        };
        let after = &rest[start + marker.len()..];
        let Some(end) = after.find(marker).filter(|&end| end > 0) else {
            // No closing marker: keep the marker as text.
            push_plain(&mut spans, &rest[..start + marker.len()], refs);
            rest = after;
            continue;
        };
        push_plain(&mut spans, &rest[..start], refs);
        let inner = &after[..end];
        let style = match style {
            SpanStyle::Code => reference_style(inner, refs).unwrap_or(SpanStyle::Code),
            other => other,
        };
        push(&mut spans, inner, style);
        rest = &after[end + marker.len()..];
    }
    spans
}

/// Adds plain text, turning known commit ids and branch names into
/// references.
fn push_plain(spans: &mut Vec<Span>, text: &str, refs: &dyn RefLookup) {
    let mut plain_start = 0;
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        let word_len = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | ';' | '"' | '\''))
            .unwrap_or(rest.len());
        if word_len == 0 {
            index += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let word = rest[..word_len].trim_end_matches(['.', ':', '!', '?']);
        if let Some(style) = reference_style(word, refs) {
            push(spans, &text[plain_start..index], SpanStyle::Plain);
            push(spans, word, style);
            plain_start = index + word.len();
        }
        index += word_len;
    }
    push(spans, &text[plain_start..], SpanStyle::Plain);
}

fn reference_style(word: &str, refs: &dyn RefLookup) -> Option<SpanStyle> {
    if word.len() >= 7 && word.chars().all(|c| c.is_ascii_hexdigit()) && refs.is_commit(word) {
        Some(SpanStyle::CommitRef)
    } else if !word.is_empty() && refs.is_branch(word) {
        Some(SpanStyle::BranchRef)
    } else {
        None
    }
}

fn push(spans: &mut Vec<Span>, text: &str, style: SpanStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
        last.text.push_str(text);
    } else {
        spans.push(Span {
            text: text.to_owned(),
            style,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Refs;

    impl RefLookup for Refs {
        fn is_commit(&self, word: &str) -> bool {
            "5d02e7a91".starts_with(word)
        }
        fn is_branch(&self, word: &str) -> bool {
            word == "main" || word == "feature/x"
        }
    }

    fn span(text: &str, style: SpanStyle) -> Span {
        Span {
            text: text.into(),
            style,
        }
    }

    #[test]
    fn paragraphs_lists_and_code_are_split() {
        let blocks = parse_markdown(
            "First line\nsame paragraph.\n\n- one\n  continued\n2. two\n```sh\ngit status\n  indented\n```\n# Title\nend",
            &NoRefs,
        );
        assert_eq!(
            blocks,
            vec![
                Block::Paragraph(vec![span("First line same paragraph.", SpanStyle::Plain)]),
                Block::ListItem {
                    marker: "•".into(),
                    spans: vec![span("one continued", SpanStyle::Plain)],
                },
                Block::ListItem {
                    marker: "2.".into(),
                    spans: vec![span("two", SpanStyle::Plain)],
                },
                Block::Code("git status\n  indented".into()),
                Block::Paragraph(vec![span("Title", SpanStyle::Bold)]),
                Block::Paragraph(vec![span("end", SpanStyle::Plain)]),
            ]
        );
    }

    #[test]
    fn unclosed_code_block_is_kept() {
        assert_eq!(
            parse_markdown("```\nls", &NoRefs),
            vec![Block::Code("ls".into())]
        );
    }

    #[test]
    fn inline_styles_are_read() {
        assert_eq!(
            parse_inline("Use `git log` and **care**.", &NoRefs),
            vec![
                span("Use ", SpanStyle::Plain),
                span("git log", SpanStyle::Code),
                span(" and ", SpanStyle::Plain),
                span("care", SpanStyle::Bold),
                span(".", SpanStyle::Plain),
            ]
        );
    }

    #[test]
    fn unclosed_markers_stay_text() {
        assert_eq!(
            parse_inline("a ** b ` c", &NoRefs),
            vec![span("a ** b ` c", SpanStyle::Plain)]
        );
        assert_eq!(
            parse_inline("````", &NoRefs),
            vec![span("````", SpanStyle::Plain)]
        );
    }

    #[test]
    fn known_refs_become_links() {
        assert_eq!(
            parse_inline(
                "Merged 5d02e7a into main. Not abcdef1, see `feature/x`.",
                &Refs
            ),
            vec![
                span("Merged ", SpanStyle::Plain),
                span("5d02e7a", SpanStyle::CommitRef),
                span(" into ", SpanStyle::Plain),
                span("main", SpanStyle::BranchRef),
                span(". Not abcdef1, see ", SpanStyle::Plain),
                span("feature/x", SpanStyle::BranchRef),
                span(".", SpanStyle::Plain),
            ]
        );
    }

    #[test]
    fn short_hex_words_are_not_commits() {
        assert_eq!(
            parse_inline("5d02e7", &Refs),
            vec![span("5d02e7", SpanStyle::Plain)]
        );
    }

    #[test]
    fn non_list_numbers_and_hashes_are_text() {
        assert_eq!(
            parse_markdown("2026 was\n#tag", &NoRefs),
            vec![Block::Paragraph(vec![span(
                "2026 was #tag",
                SpanStyle::Plain
            )])]
        );
        assert_eq!(
            parse_markdown("1) a", &NoRefs),
            vec![Block::ListItem {
                marker: "1.".into(),
                spans: vec![span("a", SpanStyle::Plain)]
            }]
        );
    }

    #[test]
    fn no_refs_knows_nothing() {
        assert!(!NoRefs.is_commit("abc"));
        assert!(!NoRefs.is_branch("main"));
    }
}
