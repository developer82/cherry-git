//! Commit message text with the repository's description links: inline
//! Markdown for Slint's `StyledText` where matches of the rules become
//! links and everything else shows literally.

use cherry_git_domain::{DescriptionLink, DescriptionLinks};

use super::inline_markdown::escape;
use crate::view_models::{DescriptionLinkRow, LinkDraftView, LinkPreview, MessagePart};

/// The saved rules, in order, with why each makes no links.
#[must_use]
pub fn present_description_link_rows(links: &DescriptionLinks) -> Vec<DescriptionLinkRow> {
    links
        .links()
        .iter()
        .enumerate()
        .map(|(index, link)| DescriptionLinkRow {
            name: link.name().to_owned(),
            pattern: link.pattern().to_owned(),
            url: link.url().to_owned(),
            problem: links.problem(index),
        })
        .collect()
}

/// Checks the rule being edited (replacing rule `editing`, or new when
/// `None`) against `links`, and finds what it links in `sample`.
#[must_use]
pub fn present_link_draft(
    links: &DescriptionLinks,
    editing: Option<usize>,
    draft: &LinkDraft<'_>,
) -> LinkDraftView {
    let checked = DescriptionLink::new(draft.name, draft.pattern, draft.url).and_then(|link| {
        let mut others = links.clone();
        let result = match editing {
            Some(index) if index < others.links().len() => others.update(index, link.clone()),
            _ => others.add(link.clone()),
        };
        result.map(|()| link).map_err(|error| match error {
            cherry_git_domain::DescriptionLinkError::Invalid(problem) => problem,
            // Not reached: `update` only runs for an existing index.
            cherry_git_domain::DescriptionLinkError::NotFound => {
                cherry_git_domain::DescriptionLinkProblem::DuplicateName
            }
        })
    });
    match checked {
        Ok(link) => {
            let mut only = DescriptionLinks::default();
            let preview = match only.add(link) {
                Ok(()) => only
                    .find_links(draft.sample)
                    .into_iter()
                    .map(|span| LinkPreview {
                        text: draft.sample[span.range].to_owned(),
                        url: span.url,
                    })
                    .collect(),
                Err(_) => Vec::new(),
            };
            LinkDraftView {
                problem: None,
                preview,
            }
        }
        Err(problem) => LinkDraftView {
            problem: Some(problem),
            preview: Vec::new(),
        },
    }
}

/// The fields of the description link editor.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinkDraft<'a> {
    /// The rule's name.
    pub name: &'a str,
    /// Its regular expression.
    pub pattern: &'a str,
    /// Its link template.
    pub url: &'a str,
    /// Text to try it on.
    pub sample: &'a str,
}

/// `text` (one line) as inline Markdown, with every description link made
/// a link and all other characters shown as written.
#[must_use]
pub fn linked_markdown(text: &str, links: &DescriptionLinks) -> String {
    let mut markdown = String::with_capacity(text.len());
    let mut shown = 0;
    for span in links.find_links(text) {
        markdown.push_str(&literal(&text[shown..span.range.start], shown == 0));
        markdown.push_str(&format!(
            "[{}](<{}>)",
            literal(&text[span.range.clone()], span.range.start == 0),
            span.url
        ));
        shown = span.range.end;
    }
    markdown.push_str(&literal(&text[shown..], shown == 0));
    markdown
}

/// `text` cut into plain parts and description links, in order; empty
/// when it has no links.
#[must_use]
pub fn message_parts(text: &str, links: &DescriptionLinks) -> Vec<MessagePart> {
    let spans = links.find_links(text);
    if spans.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::with_capacity(spans.len() * 2 + 1);
    let mut shown = 0;
    for span in spans {
        if span.range.start > shown {
            parts.push(MessagePart {
                text: text[shown..span.range.start].to_owned(),
                url: None,
            });
        }
        parts.push(MessagePart {
            text: text[span.range.clone()].to_owned(),
            url: Some(span.url),
        });
        shown = span.range.end;
    }
    if shown < text.len() {
        parts.push(MessagePart {
            text: text[shown..].to_owned(),
            url: None,
        });
    }
    parts
}

/// The lines of a commit message body as inline Markdown (see
/// [`linked_markdown`]); blank lines stay empty strings.
#[must_use]
pub fn linked_lines(body: &str, links: &DescriptionLinks) -> Vec<String> {
    if body.is_empty() {
        return Vec::new();
    }
    body.lines()
        .map(|line| linked_markdown(line.trim_end(), links))
        .collect()
}

/// `text` escaped; at the start of a line, its indentation becomes
/// no-break spaces so Markdown neither drops it nor makes a code block.
fn literal(text: &str, line_start: bool) -> String {
    if !line_start {
        return escape(text);
    }
    let body = text.trim_start_matches([' ', '\t']);
    let indent: String = text[..text.len() - body.len()]
        .chars()
        .map(|c| {
            if c == '\t' {
                "\u{a0}".repeat(4)
            } else {
                "\u{a0}".to_owned()
            }
        })
        .collect();
    indent + &escape(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jira() -> DescriptionLinks {
        DescriptionLinks::from_config_entries([
            ("cherrygit-link.JIRA.pattern", r"\b[A-Z]+-\d+\b"),
            (
                "cherrygit-link.JIRA.url",
                "https://j.example.com/browse/{value}",
            ),
        ])
    }

    #[test]
    fn matches_become_links_and_the_rest_is_escaped() {
        assert_eq!(
            linked_markdown("fix(ui): ABC-1 *and* [XY-22]", &jira()),
            "fix\\(ui\\)\\: [ABC\\-1](<https://j.example.com/browse/ABC-1>) \\*and\\* \\[[XY\\-22](<https://j.example.com/browse/XY-22>)\\]"
        );
    }

    #[test]
    fn without_links_text_is_only_escaped() {
        let none = DescriptionLinks::default();
        assert_eq!(linked_markdown("a_b ABC-1", &none), "a\\_b ABC\\-1");
        assert_eq!(linked_markdown("", &none), "");
    }

    #[test]
    fn a_link_at_the_start_keeps_the_line_intact() {
        assert_eq!(
            linked_markdown("ABC-1", &jira()),
            "[ABC\\-1](<https://j.example.com/browse/ABC-1>)"
        );
    }

    #[test]
    fn body_lines_keep_blank_lines_and_indentation() {
        let lines = linked_lines("First ABC-1\n\n  - item  \n\tcode", &jira());
        assert_eq!(
            lines,
            [
                "First [ABC\\-1](<https://j.example.com/browse/ABC-1>)",
                "",
                "\u{a0}\u{a0}\\- item",
                "\u{a0}\u{a0}\u{a0}\u{a0}code",
            ]
        );
        assert!(linked_lines("", &jira()).is_empty());
    }

    #[test]
    fn subjects_are_cut_into_plain_parts_and_links() {
        let part = |text: &str, url: Option<&str>| MessagePart {
            text: text.to_owned(),
            url: url.map(str::to_owned),
        };
        assert_eq!(
            message_parts("Fix ABC-1 and XY-2 now", &jira()),
            [
                part("Fix ", None),
                part("ABC-1", Some("https://j.example.com/browse/ABC-1")),
                part(" and ", None),
                part("XY-2", Some("https://j.example.com/browse/XY-2")),
                part(" now", None),
            ]
        );
        assert_eq!(
            message_parts("ABC-1", &jira()),
            [part("ABC-1", Some("https://j.example.com/browse/ABC-1"))]
        );
        assert!(message_parts("no links", &jira()).is_empty());
        assert!(message_parts("ABC-1", &DescriptionLinks::default()).is_empty());
    }

    #[test]
    fn rows_show_each_rule_and_its_problem() {
        let links = DescriptionLinks::from_config_entries([
            ("cherrygit-link.JIRA.pattern", "[A-Z]+-[0-9]+"),
            ("cherrygit-link.JIRA.url", "https://j.example.com/{value}"),
            ("cherrygit-link.Bad.pattern", "("),
            ("cherrygit-link.Bad.url", "https://j.example.com/{value}"),
        ]);
        let rows = present_description_link_rows(&links);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "JIRA");
        assert_eq!(rows[0].pattern, "[A-Z]+-[0-9]+");
        assert_eq!(rows[0].url, "https://j.example.com/{value}");
        assert_eq!(rows[0].problem, None);
        assert_eq!(
            rows[1].problem,
            Some(cherry_git_domain::DescriptionLinkProblem::InvalidPattern)
        );
    }

    #[test]
    fn drafts_are_checked_and_previewed() {
        use cherry_git_domain::DescriptionLinkProblem;
        let links = jira();
        let draft = LinkDraft {
            name: "Issue",
            pattern: "#([0-9]+)",
            url: "https://e.com/{value}",
            sample: "Fixes #4 and #10",
        };
        let view = present_link_draft(&links, None, &draft);
        assert_eq!(view.problem, None);
        assert_eq!(
            view.preview,
            [
                LinkPreview {
                    text: "#4".into(),
                    url: "https://e.com/4".into()
                },
                LinkPreview {
                    text: "#10".into(),
                    url: "https://e.com/10".into()
                },
            ]
        );
        let duplicate = LinkDraft {
            name: "jira",
            ..draft
        };
        assert_eq!(
            present_link_draft(&links, None, &duplicate).problem,
            Some(DescriptionLinkProblem::DuplicateName)
        );
        // Editing the rule itself keeps its name available.
        assert_eq!(
            present_link_draft(&links, Some(0), &duplicate).problem,
            None
        );
        assert_eq!(
            present_link_draft(&links, Some(7), &duplicate).problem,
            Some(DescriptionLinkProblem::DuplicateName)
        );
        let invalid = LinkDraft {
            url: "https://e.com/",
            ..draft
        };
        let view = present_link_draft(&links, None, &invalid);
        assert_eq!(
            view.problem,
            Some(DescriptionLinkProblem::MissingPlaceholder)
        );
        assert!(view.preview.is_empty());
    }

    #[test]
    fn slint_understands_the_markdown() {
        for markdown in linked_lines("ABC-1 `x` <b> **y**\n\n    1. z ABC-2", &jira()) {
            assert!(
                slint::StyledText::from_markdown(&markdown).is_ok(),
                "{markdown:?}"
            );
        }
    }
}
