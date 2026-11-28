//! A repository's README: its Markdown split into blocks the Readme
//! screen can show.
//!
//! The text is parsed as CommonMark with the GitHub extensions READMEs
//! commonly use (tables, strikethrough, task lists). Each block carries
//! its inline text as styled spans. Images show their alternative text,
//! HTML is reduced to its text, and only web links (`http`/`https`) are
//! meant to be followed (see [`is_web_link`]).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// Largest README read, in bytes; longer ones are cut (at a character
/// boundary) and marked [`ReadmeDocument::truncated`].
pub const MAX_README_BYTES: usize = 512 * 1024;

/// File names (lowercase) recognized as a repository's README, in order of
/// preference.
pub const README_FILE_NAMES: [&str; 1] = ["readme.md"];

/// How a run of inline text is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadmeSpanStyle {
    /// Strong emphasis.
    pub bold: bool,
    /// Emphasis.
    pub italic: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// Inline code.
    pub code: bool,
    /// Target of the link the text belongs to, if any.
    pub link: Option<String>,
}

/// A run of inline text with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadmeSpan {
    /// The text; `'\n'` is a line break.
    pub text: String,
    /// How it is shown.
    pub style: ReadmeSpanStyle,
}

/// The inline content of a block or table cell.
pub type ReadmeInline = Vec<ReadmeSpan>;

/// One block of a README.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadmeBlock {
    /// A heading of `level` 1 (largest) to 6.
    Heading {
        /// Heading level, 1 to 6.
        level: u8,
        /// The heading text.
        spans: ReadmeInline,
    },
    /// A paragraph.
    Paragraph(ReadmeInline),
    /// A list item (or a later paragraph of one, with an empty marker).
    ListItem {
        /// Nesting depth; 0 for a top-level list.
        depth: usize,
        /// `•`, the number with its dot (`3.`), `☐`/`☑` for tasks, or empty
        /// for a continuation.
        marker: String,
        /// The item's text.
        spans: ReadmeInline,
    },
    /// A paragraph of a block quote.
    Quote(ReadmeInline),
    /// A code block.
    Code {
        /// The language named on a fenced block, if any.
        language: Option<String>,
        /// The code, without a trailing line break.
        text: String,
    },
    /// A thematic break.
    Rule,
    /// A table.
    Table {
        /// The header cells.
        header: Vec<ReadmeInline>,
        /// The body rows' cells.
        rows: Vec<Vec<ReadmeInline>>,
    },
}

/// A parsed README.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadmeDocument {
    /// The blocks, in reading order.
    pub blocks: Vec<ReadmeBlock>,
    /// Whether the text was longer than [`MAX_README_BYTES`] and only its
    /// beginning was parsed.
    pub truncated: bool,
}

/// Whether `link` is a web address the user may open: `http` or `https`,
/// with a host, and no whitespace, control characters, or characters that
/// are never left unencoded in a URL (`"`, `<`, `>`, `\\`, `` ` ``).
#[must_use]
pub fn is_web_link(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    match rest {
        Some(rest) => {
            !rest.is_empty()
                && !rest.starts_with('/')
                && !link.chars().any(|c| {
                    c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\' | '`')
                })
        }
        None => false,
    }
}

/// Parses README Markdown into blocks.
#[must_use]
pub fn parse_readme(text: &str) -> ReadmeDocument {
    let truncated = text.len() > MAX_README_BYTES;
    let text = if truncated {
        &text[..floor_char_boundary(text, MAX_README_BYTES)]
    } else {
        text
    };
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut builder = Builder::default();
    for event in Parser::new_ext(text, options) {
        builder.event(event);
    }
    builder.flush();
    ReadmeDocument {
        blocks: builder.blocks,
        truncated,
    }
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    (0..=index)
        .rev()
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(0)
}

/// A list being read: the next number of an ordered list.
struct List {
    next: Option<u64>,
}

/// A table being read.
#[derive(Default)]
struct Table {
    header: Vec<ReadmeInline>,
    rows: Vec<Vec<ReadmeInline>>,
    row: Vec<ReadmeInline>,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<ReadmeBlock>,
    spans: ReadmeInline,
    bold: usize,
    italic: usize,
    strikethrough: usize,
    links: Vec<String>,
    heading: Option<u8>,
    quote_depth: usize,
    lists: Vec<List>,
    /// Marker of the list item whose first text is not out yet.
    marker: Option<String>,
    code: Option<(Option<String>, String)>,
    table: Option<Table>,
    html: String,
}

impl Builder {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some((_, code)) = self.code.as_mut() {
                    code.push_str(&text);
                } else {
                    self.push(&text, false);
                }
            }
            Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.push(&text, true);
            }
            Event::Html(html) => self.html.push_str(&html),
            Event::InlineHtml(html) => {
                if is_line_break_tag(&html) {
                    self.push("\n", false);
                }
            }
            Event::SoftBreak => self.push(" ", false),
            Event::HardBreak => self.push("\n", false),
            Event::Rule => {
                self.flush();
                self.blocks.push(ReadmeBlock::Rule);
            }
            Event::TaskListMarker(done) => {
                self.marker = Some(if done { "☑" } else { "☐" }.to_owned());
            }
            Event::FootnoteReference(label) => self.push(&format!("[{label}]"), false),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote_depth += 1;
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|language| !language.is_empty())
                        .map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
                self.code = Some((language, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.html.clear();
            }
            Tag::List(first) => {
                self.flush();
                self.lists.push(List { next: first });
            }
            Tag::Item => {
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(List { next: Some(number) }) => {
                        let marker = format!("{number}.");
                        *number += 1;
                        marker
                    }
                    _ => "•".to_owned(),
                };
                self.marker = Some(marker);
            }
            Tag::Table(_) => {
                self.flush();
                self.table = Some(Table::default());
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = self.table.as_mut() {
                    table.row.clear();
                }
            }
            Tag::TableCell => self.spans.clear(),
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strikethrough += 1,
            Tag::Link { dest_url, .. } => self.links.push(dest_url.into_string()),
            Tag::Paragraph
            | Tag::Image { .. }
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph
            | TagEnd::Item
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::FootnoteDefinition => self.flush(),
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut text)) = self.code.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    self.blocks.push(ReadmeBlock::Code { language, text });
                }
            }
            TagEnd::HtmlBlock => {
                let text = html_text(&std::mem::take(&mut self.html));
                if !text.trim().is_empty() {
                    self.push(text.trim(), false);
                    self.flush();
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.spans);
                if let Some(table) = self.table.as_mut() {
                    table.row.push(cell);
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.header = std::mem::take(&mut table.row);
                }
            }
            TagEnd::TableRow => {
                if let Some(table) = self.table.as_mut() {
                    let row = std::mem::take(&mut table.row);
                    table.rows.push(row);
                }
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.blocks.push(ReadmeBlock::Table {
                        header: table.header,
                        rows: table.rows,
                    });
                }
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strikethrough = self.strikethrough.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image
            | TagEnd::DefinitionList
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    fn push(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        let style = ReadmeSpanStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strikethrough: self.strikethrough > 0,
            code,
            link: self.links.last().cloned(),
        };
        if let Some(last) = self.spans.last_mut().filter(|last| last.style == style) {
            last.text.push_str(text);
        } else {
            self.spans.push(ReadmeSpan {
                text: text.to_owned(),
                style,
            });
        }
    }

    /// Ends the inline text read so far as a block of the current context.
    fn flush(&mut self) {
        if self.table.is_some() {
            return;
        }
        trim_spans(&mut self.spans);
        if self.spans.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let block = if let Some(level) = self.heading {
            ReadmeBlock::Heading { level, spans }
        } else if !self.lists.is_empty() {
            ReadmeBlock::ListItem {
                depth: self.lists.len() - 1,
                marker: self.marker.take().unwrap_or_default(),
                spans,
            }
        } else if self.quote_depth > 0 {
            ReadmeBlock::Quote(spans)
        } else {
            ReadmeBlock::Paragraph(spans)
        };
        self.blocks.push(block);
    }
}

/// Removes whitespace at the start and end of `spans`.
fn trim_spans(spans: &mut ReadmeInline) {
    while let Some(first) = spans.first_mut() {
        let trimmed = first.text.trim_start();
        if trimmed.is_empty() {
            spans.remove(0);
        } else {
            first.text = trimmed.to_owned();
            break;
        }
    }
    while let Some(last) = spans.last_mut() {
        let trimmed = last.text.trim_end();
        if trimmed.is_empty() {
            spans.pop();
        } else {
            last.text = trimmed.to_owned();
            break;
        }
    }
}

fn is_line_break_tag(html: &str) -> bool {
    let name: String = html
        .trim_start_matches('<')
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect();
    name.eq_ignore_ascii_case("br")
}

/// The text of an HTML fragment: tags removed (`<br>` and block ends
/// become line breaks) and common entities decoded.
fn html_text(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            rest = "";
            break;
        };
        let tag = &rest[start..start + end + 1];
        if is_line_break_tag(tag) || tag.starts_with("</p") || tag.starts_with("</div") {
            text.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    let decoded = decode_entities(&text);
    decoded
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> ReadmeSpan {
        ReadmeSpan {
            text: text.to_owned(),
            style: ReadmeSpanStyle::default(),
        }
    }

    fn blocks(text: &str) -> Vec<ReadmeBlock> {
        parse_readme(text).blocks
    }

    #[test]
    fn empty_text_has_no_blocks() {
        assert_eq!(parse_readme(""), ReadmeDocument::default());
        assert!(blocks("   \n\n").is_empty());
    }

    #[test]
    fn headings_keep_their_level() {
        assert_eq!(
            blocks("# Title\n\n### Part"),
            [
                ReadmeBlock::Heading {
                    level: 1,
                    spans: vec![plain("Title")]
                },
                ReadmeBlock::Heading {
                    level: 3,
                    spans: vec![plain("Part")]
                },
            ]
        );
        assert_eq!(
            blocks("Setext\n======"),
            [ReadmeBlock::Heading {
                level: 1,
                spans: vec![plain("Setext")]
            }]
        );
    }

    #[test]
    fn soft_breaks_join_lines_and_hard_breaks_keep_them() {
        assert_eq!(
            blocks("one\ntwo  \nthree"),
            [ReadmeBlock::Paragraph(vec![plain("one two\nthree")])]
        );
    }

    #[test]
    fn inline_styles_become_spans() {
        let [ReadmeBlock::Paragraph(spans)] = &blocks("a **b** *c* ~~d~~ `e`")[..] else {
            panic!("one paragraph");
        };
        let styles: Vec<_> = spans
            .iter()
            .map(|span| (span.text.as_str(), span.style.clone()))
            .collect();
        assert_eq!(styles[0], ("a ", ReadmeSpanStyle::default()));
        assert!(styles[1].1.bold && styles[1].0 == "b");
        assert!(styles[3].1.italic && styles[3].0 == "c");
        assert!(styles[5].1.strikethrough && styles[5].0 == "d");
        assert!(styles[7].1.code && styles[7].0 == "e");
    }

    #[test]
    fn nested_emphasis_combines() {
        let [ReadmeBlock::Paragraph(spans)] = &blocks("***both***")[..] else {
            panic!("one paragraph");
        };
        assert!(spans[0].style.bold && spans[0].style.italic);
    }

    #[test]
    fn links_carry_their_target_and_images_their_alt_text() {
        let [ReadmeBlock::Paragraph(spans)] = &blocks(
            "[site](https://example.com) [![CI](badge.svg)](https://ci.example) ![logo](x.png)",
        )[..] else {
            panic!("one paragraph");
        };
        assert_eq!(spans[0].text, "site");
        assert_eq!(spans[0].style.link.as_deref(), Some("https://example.com"));
        assert_eq!(spans[2].text, "CI");
        assert_eq!(spans[2].style.link.as_deref(), Some("https://ci.example"));
        assert_eq!(spans[3], plain(" logo"));
    }

    #[test]
    fn lists_number_and_nest() {
        assert_eq!(
            blocks("- a\n  - b\n- c\n\n3. x\n4. y"),
            [
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: "•".into(),
                    spans: vec![plain("a")]
                },
                ReadmeBlock::ListItem {
                    depth: 1,
                    marker: "•".into(),
                    spans: vec![plain("b")]
                },
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: "•".into(),
                    spans: vec![plain("c")]
                },
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: "3.".into(),
                    spans: vec![plain("x")]
                },
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: "4.".into(),
                    spans: vec![plain("y")]
                },
            ]
        );
    }

    #[test]
    fn loose_list_items_continue_without_a_marker() {
        assert_eq!(
            blocks("- first\n\n  more\n"),
            [
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: "•".into(),
                    spans: vec![plain("first")]
                },
                ReadmeBlock::ListItem {
                    depth: 0,
                    marker: String::new(),
                    spans: vec![plain("more")]
                },
            ]
        );
    }

    #[test]
    fn task_list_items_show_their_state() {
        let markers: Vec<_> = blocks("- [ ] todo\n- [x] done")
            .into_iter()
            .map(|block| match block {
                ReadmeBlock::ListItem { marker, .. } => marker,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(markers, ["☐", "☑"]);
    }

    #[test]
    fn quotes_code_and_rules() {
        assert_eq!(
            blocks("> said\n\n```rust title\nfn main() {}\n```\n\n---\n\n    indented"),
            [
                ReadmeBlock::Quote(vec![plain("said")]),
                ReadmeBlock::Code {
                    language: Some("rust".into()),
                    text: "fn main() {}".into()
                },
                ReadmeBlock::Rule,
                ReadmeBlock::Code {
                    language: None,
                    text: "indented".into()
                },
            ]
        );
    }

    #[test]
    fn code_blocks_keep_markup_as_text() {
        assert_eq!(
            blocks("```\n# not a heading\n**x**\n```"),
            [ReadmeBlock::Code {
                language: None,
                text: "# not a heading\n**x**".into()
            }]
        );
    }

    #[test]
    fn tables_have_header_and_rows() {
        assert_eq!(
            blocks("| a | b |\n|---|---|\n| 1 | **2** |"),
            [ReadmeBlock::Table {
                header: vec![vec![plain("a")], vec![plain("b")]],
                rows: vec![vec![
                    vec![plain("1")],
                    vec![ReadmeSpan {
                        text: "2".into(),
                        style: ReadmeSpanStyle {
                            bold: true,
                            ..ReadmeSpanStyle::default()
                        }
                    }]
                ]],
            }]
        );
    }

    #[test]
    fn html_is_reduced_to_text() {
        assert_eq!(
            blocks("<p align=\"center\">\n  <b>Fast</b> &amp; small<br>tool\n</p>\n\nafter"),
            [
                ReadmeBlock::Paragraph(vec![plain("Fast & small\ntool")]),
                ReadmeBlock::Paragraph(vec![plain("after")]),
            ]
        );
        assert!(blocks("<img src=\"logo.png\">").is_empty());
        assert_eq!(
            blocks("a<br/>b <span>c</span>"),
            [ReadmeBlock::Paragraph(vec![plain("a\nb c")])]
        );
    }

    #[test]
    fn footnote_references_show_their_label() {
        let parsed = blocks("text[^1]\n\n[^1]: note");
        assert_eq!(parsed[0], ReadmeBlock::Paragraph(vec![plain("text[1]")]));
        assert_eq!(parsed[1], ReadmeBlock::Paragraph(vec![plain("note")]));
    }

    #[test]
    fn long_text_is_truncated_at_a_character_boundary() {
        let text = "é".repeat(MAX_README_BYTES);
        let parsed = parse_readme(&text);
        assert!(parsed.truncated);
        let [ReadmeBlock::Paragraph(spans)] = &parsed.blocks[..] else {
            panic!("one paragraph");
        };
        assert_eq!(spans[0].text.len(), MAX_README_BYTES);
        assert!(!parse_readme("short").truncated);
    }

    #[test]
    fn web_links_are_http_or_https_with_a_host() {
        for link in ["https://example.com", "HTTP://example.com/a?b=c#d"] {
            assert!(is_web_link(link), "{link}");
        }
        for link in [
            "",
            "https://",
            "https:///path",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "docs/guide.md",
            "#install",
            "mailto:a@b.c",
            "https://exa mple.com",
            "https://example.com/\n",
            "https://example.com/\"&calc",
            "https://example.com\\x",
        ] {
            assert!(!is_web_link(link), "{link:?}");
        }
    }
}
