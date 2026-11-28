//! Readme screen presenter: README blocks as inline Markdown that Slint's
//! `StyledText` understands (it has no headings, code blocks, or tables;
//! the screen lays those out itself).

use cherry_git_domain::{ReadmeBlock, ReadmeDocument, ReadmeSpan, is_web_link};

use crate::presenters::inline_markdown::{code_span, escape};
use crate::view_models::{ReadmeBlockKind, ReadmeBlockView, ReadmeTableRowView};

/// The blocks of `document`.
#[must_use]
pub fn present_readme(document: &ReadmeDocument) -> Vec<ReadmeBlockView> {
    document.blocks.iter().map(block_view).collect()
}

fn block_view(block: &ReadmeBlock) -> ReadmeBlockView {
    let view = |kind, spans: &[ReadmeSpan]| ReadmeBlockView {
        kind,
        level: 0,
        depth: 0,
        marker: String::new(),
        markdown: spans_markdown(spans, false),
        plain: spans_plain(spans),
        rows: Vec::new(),
    };
    match block {
        ReadmeBlock::Heading { level, spans } => ReadmeBlockView {
            level: *level,
            markdown: spans_markdown(spans, true),
            ..view(ReadmeBlockKind::Heading, spans)
        },
        ReadmeBlock::Paragraph(spans) => view(ReadmeBlockKind::Paragraph, spans),
        ReadmeBlock::ListItem {
            depth,
            marker,
            spans,
        } => ReadmeBlockView {
            depth: *depth,
            marker: marker.clone(),
            ..view(ReadmeBlockKind::ListItem, spans)
        },
        ReadmeBlock::Quote(spans) => view(ReadmeBlockKind::Quote, spans),
        ReadmeBlock::Code { text, .. } => ReadmeBlockView {
            plain: text.clone(),
            ..view(ReadmeBlockKind::Code, &[])
        },
        ReadmeBlock::Rule => view(ReadmeBlockKind::Rule, &[]),
        ReadmeBlock::Table { header, rows } => {
            let columns = rows
                .iter()
                .map(Vec::len)
                .chain([header.len()])
                .max()
                .unwrap_or_default();
            let mut table = Vec::with_capacity(rows.len() + 1);
            if !header.is_empty() {
                table.push(row_view(header, columns, true));
            }
            table.extend(rows.iter().map(|row| row_view(row, columns, false)));
            ReadmeBlockView {
                rows: table,
                ..view(ReadmeBlockKind::Table, &[])
            }
        }
    }
}

fn row_view(cells: &[Vec<ReadmeSpan>], columns: usize, header: bool) -> ReadmeTableRowView {
    let mut markdown: Vec<String> = cells
        .iter()
        .map(|cell| spans_markdown(cell, header))
        .collect();
    markdown.resize(columns, String::new());
    ReadmeTableRowView {
        cells: markdown,
        plain: cells
            .iter()
            .map(|cell| spans_plain(cell))
            .collect::<Vec<_>>()
            .join(", "),
        header,
    }
}

fn spans_plain(spans: &[ReadmeSpan]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// Inline Markdown for `spans` (all bold when `bold`). Consecutive spans
/// of one link become one link; links other than web addresses show as
/// plain text.
fn spans_markdown(spans: &[ReadmeSpan], bold: bool) -> String {
    let mut markdown = String::new();
    let mut index = 0;
    while index < spans.len() {
        let link = spans[index].style.link.as_deref();
        let end = spans[index..]
            .iter()
            .position(|span| span.style.link.as_deref() != link)
            .map_or(spans.len(), |offset| index + offset);
        let inner: String = spans[index..end]
            .iter()
            .map(|span| span_markdown(span, bold))
            .collect();
        match link.filter(|link| is_web_link(link)) {
            Some(link) if !inner.trim().is_empty() => {
                markdown.push_str(&format!("[{inner}](<{link}>)"));
            }
            _ => markdown.push_str(&inner),
        }
        index = end;
    }
    markdown
}

/// One span's Markdown. Emphasis markers only work next to non-space
/// characters, so whitespace at either end stays outside them.
fn span_markdown(span: &ReadmeSpan, bold: bool) -> String {
    let style = &span.style;
    if style.code {
        let code = code_span(&span.text);
        return if bold || style.bold {
            format!("**{code}**")
        } else {
            code
        };
    }
    let core = span.text.trim();
    if core.is_empty() {
        return escape(&span.text);
    }
    let start = span.text.len() - span.text.trim_start().len();
    let lead = &span.text[..start];
    let trail = &span.text[start + core.len()..];
    let mut text = escape(core);
    if style.strikethrough {
        text = format!("~~{text}~~");
    }
    if style.italic {
        text = format!("*{text}*");
    }
    if bold || style.bold {
        text = format!("**{text}**");
    }
    format!("{lead}{text}{trail}")
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{ReadmeSpanStyle, parse_readme};

    use super::*;

    fn blocks(text: &str) -> Vec<ReadmeBlockView> {
        present_readme(&parse_readme(text))
    }

    #[test]
    fn text_is_escaped_so_only_presenter_markup_applies() {
        let view = &blocks("a \\*literal\\* <b>tag</b> [x]")[0];
        assert_eq!(view.kind, ReadmeBlockKind::Paragraph);
        assert_eq!(view.plain, "a *literal* tag [x]");
        assert_eq!(view.markdown, "a \\*literal\\* tag \\[x\\]");
    }

    #[test]
    fn headings_are_bold_and_keep_their_level() {
        let view = &blocks("## Get *started*")[0];
        assert_eq!(view.kind, ReadmeBlockKind::Heading);
        assert_eq!(view.level, 2);
        assert_eq!(view.markdown, "**Get** ***started***");
        assert_eq!(view.plain, "Get started");
    }

    #[test]
    fn styles_wrap_the_text_but_not_its_spaces() {
        let span = ReadmeSpan {
            text: " both ".into(),
            style: ReadmeSpanStyle {
                bold: true,
                italic: true,
                strikethrough: true,
                ..ReadmeSpanStyle::default()
            },
        };
        assert_eq!(span_markdown(&span, false), " ***~~both~~*** ");
        let code = ReadmeSpan {
            text: "a`b".into(),
            style: ReadmeSpanStyle {
                code: true,
                ..ReadmeSpanStyle::default()
            },
        };
        assert_eq!(span_markdown(&code, false), "``a`b``");
        assert_eq!(span_markdown(&code, true), "**``a`b``**");
    }

    #[test]
    fn only_web_links_stay_links() {
        let view = &blocks(
            "[site](https://example.com/a_(b)) [**bold** link](https://x.io) [docs](docs/a.md) [bad](javascript:alert(1))",
        )[0];
        assert_eq!(
            view.markdown,
            "[site](<https://example.com/a_(b)>) [**bold** link](<https://x.io>) docs bad"
        );
    }

    #[test]
    fn list_items_quotes_code_and_rules_map_to_kinds() {
        let views = blocks("- [x] done\n  1. nested\n\n> quoted\n\n```sh\nmake\n```\n\n***");
        let kinds: Vec<_> = views.iter().map(|view| view.kind).collect();
        assert_eq!(
            kinds,
            [
                ReadmeBlockKind::ListItem,
                ReadmeBlockKind::ListItem,
                ReadmeBlockKind::Quote,
                ReadmeBlockKind::Code,
                ReadmeBlockKind::Rule,
            ]
        );
        assert_eq!(views[0].marker, "☑");
        assert_eq!((views[1].depth, views[1].marker.as_str()), (1, "1."));
        assert_eq!(views[3].plain, "make");
        assert!(views[3].markdown.is_empty());
    }

    #[test]
    fn tables_have_a_bold_header_and_equal_rows() {
        let views = blocks("| Name | Use |\n|---|---|\n| `cargo` | build |\n| x |");
        let [table] = &views[..] else {
            panic!("one table");
        };
        assert_eq!(table.kind, ReadmeBlockKind::Table);
        assert_eq!(table.rows.len(), 3);
        assert!(table.rows[0].header);
        assert_eq!(table.rows[0].cells, ["**Name**", "**Use**"]);
        assert_eq!(table.rows[0].plain, "Name, Use");
        assert_eq!(table.rows[1].cells, ["`cargo`", "build"]);
        assert_eq!(table.rows[2].cells.len(), 2);
        assert!(!table.rows[2].header);
    }

    #[test]
    fn line_breaks_are_kept() {
        assert_eq!(blocks("a  \nb")[0].markdown, "a\nb");
    }
}
