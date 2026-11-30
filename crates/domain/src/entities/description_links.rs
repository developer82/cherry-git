//! Description links: rules, shared through the repository's `.gitconfig`,
//! that turn text in commit messages (such as `ABC-123`) into web links.
//!
//! Stored as (in list order):
//!
//! ```ini
//! [cherrygit-link "JIRA"]
//!     pattern = "\\b[A-Z][A-Z0-9]+-\\d+\\b"
//!     url = "https://jira.example.com/browse/{value}"
//! ```
//!
//! `{value}` in the link is replaced by the pattern's first capture group
//! when it has one, otherwise by the whole match, percent-encoded. Only
//! `http`/`https` links are made. Patterns use the `regex` crate, which
//! matches in linear time, so a pattern from a shared file cannot hang the
//! application.

use std::fmt;
use std::ops::Range;

use regex::{Regex, RegexBuilder};
use thiserror::Error;

use crate::services::gitconfig_text::{quote, replace_sections, strip_prefix_ignore_case};
use crate::services::readme::is_web_link;

/// Section (with the rule name as subsection) holding one rule.
pub const DESCRIPTION_LINK_SECTION: &str = "cherrygit-link";
/// What a link template's placeholder looks like.
pub const LINK_VALUE_PLACEHOLDER: &str = "{value}";
/// Longest rule name, in characters.
pub const MAX_LINK_NAME_CHARS: usize = 100;
/// Longest pattern, in characters.
pub const MAX_LINK_PATTERN_CHARS: usize = 1000;
/// Longest link template, in characters.
pub const MAX_LINK_URL_CHARS: usize = 2000;
/// Most links made in one text; later matches stay plain text.
pub const MAX_LINKS_PER_TEXT: usize = 500;
/// Most memory a compiled pattern may take.
const PATTERN_SIZE_LIMIT: usize = 256 * 1024;

/// Why a rule is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DescriptionLinkProblem {
    /// The name is empty.
    #[error("link name is empty")]
    EmptyName,
    /// The name has `"`, `\` or a control character, or surrounding spaces.
    #[error("link name contains \", \\, a control character, or surrounding spaces")]
    InvalidName,
    /// The name is longer than [`MAX_LINK_NAME_CHARS`].
    #[error("link name is too long")]
    NameTooLong,
    /// Another rule has the same name (ignoring case).
    #[error("another link has this name")]
    DuplicateName,
    /// The pattern is empty.
    #[error("pattern is empty")]
    EmptyPattern,
    /// The pattern is longer than [`MAX_LINK_PATTERN_CHARS`] or compiles
    /// to more than the size limit.
    #[error("pattern is too long or complex")]
    PatternTooComplex,
    /// The pattern is not a valid regular expression.
    #[error("pattern is not a valid regular expression")]
    InvalidPattern,
    /// The link is not an `http`/`https` address (or is too long).
    #[error("link is not a web address")]
    NotWebLink,
    /// The link has no [`LINK_VALUE_PLACEHOLDER`].
    #[error("link has no {{value}} placeholder")]
    MissingPlaceholder,
}

/// Why a change to the rules failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DescriptionLinkError {
    /// The new or changed rule is not valid.
    #[error(transparent)]
    Invalid(#[from] DescriptionLinkProblem),
    /// No rule at that position.
    #[error("no link at that position")]
    NotFound,
}

/// One rule: a name, a pattern, and a link template.
#[derive(Clone)]
pub struct DescriptionLink {
    name: String,
    pattern: String,
    url: String,
    /// The compiled pattern, or why the rule is not valid (`DuplicateName`
    /// is decided by the list, not here).
    compiled: Result<Regex, DescriptionLinkProblem>,
}

impl DescriptionLink {
    /// A valid rule.
    ///
    /// # Errors
    ///
    /// The first problem of the name, then the pattern, then the link.
    pub fn new(name: &str, pattern: &str, url: &str) -> Result<Self, DescriptionLinkProblem> {
        let link = Self::unchecked(name, pattern, url);
        match link.compiled {
            Ok(_) => Ok(link),
            Err(problem) => Err(problem),
        }
    }

    /// A rule as read from a file, kept even when not valid.
    fn unchecked(name: &str, pattern: &str, url: &str) -> Self {
        // Name, then pattern, then link problems.
        let compiled = check_name(name)
            .and_then(|()| compile(pattern))
            .and_then(|regex| check_url(url).map(|()| regex));
        Self {
            name: name.to_owned(),
            pattern: pattern.to_owned(),
            url: url.to_owned(),
            compiled,
        }
    }

    /// The rule's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The regular expression, as written.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// The link template, as written.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Why the rule is not valid on its own; `None` when it is.
    #[must_use]
    pub fn problem(&self) -> Option<DescriptionLinkProblem> {
        self.compiled.as_ref().err().copied()
    }

    /// The link for `value` (the matched text), or `None` when the result
    /// is not a web address.
    #[must_use]
    pub fn link_for(&self, value: &str) -> Option<String> {
        let url = self
            .url
            .replace(LINK_VALUE_PLACEHOLDER, &percent_encode(value));
        is_web_link(&url).then_some(url)
    }
}

impl fmt::Debug for DescriptionLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DescriptionLink")
            .field("name", &self.name)
            .field("pattern", &self.pattern)
            .field("url", &self.url)
            .field("problem", &self.problem())
            .finish()
    }
}

impl PartialEq for DescriptionLink {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.pattern == other.pattern && self.url == other.url
    }
}

impl Eq for DescriptionLink {}

/// A link found in a text: the byte range of the matched text and where it
/// points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpan {
    /// Byte range of the linked text.
    pub range: Range<usize>,
    /// The web address.
    pub url: String,
}

/// The repository's rules, in order (earlier rules win on overlaps).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DescriptionLinks {
    links: Vec<DescriptionLink>,
}

impl DescriptionLinks {
    /// The rules, in order.
    #[must_use]
    pub fn links(&self) -> &[DescriptionLink] {
        &self.links
    }

    /// Whether there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.links.is_empty()
    }

    /// Why the rule at `index` is not valid (including a name used by an
    /// earlier rule); `None` when it is valid or does not exist.
    #[must_use]
    pub fn problem(&self, index: usize) -> Option<DescriptionLinkProblem> {
        let link = self.links.get(index)?;
        link.problem().or_else(|| {
            self.links[..index]
                .iter()
                .any(|earlier| earlier.name.eq_ignore_ascii_case(&link.name))
                .then_some(DescriptionLinkProblem::DuplicateName)
        })
    }

    /// Appends `link`.
    ///
    /// # Errors
    ///
    /// Another rule has the same name.
    pub fn add(&mut self, link: DescriptionLink) -> Result<(), DescriptionLinkError> {
        self.check_unique(&link.name, None)?;
        self.links.push(link);
        Ok(())
    }

    /// Replaces the rule at `index` with `link`.
    ///
    /// # Errors
    ///
    /// No rule at `index`, or another rule has the same name.
    pub fn update(
        &mut self,
        index: usize,
        link: DescriptionLink,
    ) -> Result<(), DescriptionLinkError> {
        if index >= self.links.len() {
            return Err(DescriptionLinkError::NotFound);
        }
        self.check_unique(&link.name, Some(index))?;
        self.links[index] = link;
        Ok(())
    }

    /// Removes the rule at `index`.
    ///
    /// # Errors
    ///
    /// No rule at `index`.
    pub fn remove(&mut self, index: usize) -> Result<DescriptionLink, DescriptionLinkError> {
        if index >= self.links.len() {
            return Err(DescriptionLinkError::NotFound);
        }
        Ok(self.links.remove(index))
    }

    /// Moves the rule at `from` to position `to`.
    ///
    /// # Errors
    ///
    /// No rule at `from` or `to`.
    pub fn move_link(&mut self, from: usize, to: usize) -> Result<(), DescriptionLinkError> {
        if from >= self.links.len() || to >= self.links.len() {
            return Err(DescriptionLinkError::NotFound);
        }
        let link = self.links.remove(from);
        self.links.insert(to, link);
        Ok(())
    }

    fn check_unique(&self, name: &str, skip: Option<usize>) -> Result<(), DescriptionLinkProblem> {
        let taken = self
            .links
            .iter()
            .enumerate()
            .any(|(index, link)| Some(index) != skip && link.name.eq_ignore_ascii_case(name));
        if taken {
            Err(DescriptionLinkProblem::DuplicateName)
        } else {
            Ok(())
        }
    }

    /// The links in `text`: matches of every valid rule, in text order,
    /// without overlaps (the earliest match wins, then the longest, then
    /// the earlier rule), at most [`MAX_LINKS_PER_TEXT`].
    #[must_use]
    pub fn find_links(&self, text: &str) -> Vec<LinkSpan> {
        let mut found: Vec<(usize, LinkSpan)> = Vec::new();
        for (order, link) in self.links.iter().enumerate() {
            if self.problem(order).is_some() {
                continue;
            }
            let Ok(regex) = &link.compiled else {
                continue;
            };
            let with_group = regex.captures_len() > 1;
            let mut made = 0;
            for captures in regex.captures_iter(text) {
                if made == MAX_LINKS_PER_TEXT {
                    break;
                }
                let Some(whole) = captures.get(0) else {
                    continue;
                };
                if whole.is_empty() {
                    continue;
                }
                let value = if with_group {
                    captures.get(1).map_or("", |group| group.as_str())
                } else {
                    whole.as_str()
                };
                if value.is_empty() {
                    continue;
                }
                if let Some(url) = link.link_for(value) {
                    found.push((
                        order,
                        LinkSpan {
                            range: whole.range(),
                            url,
                        },
                    ));
                    made += 1;
                }
            }
        }
        found.sort_by(|(order_a, a), (order_b, b)| {
            a.range
                .start
                .cmp(&b.range.start)
                .then(b.range.end.cmp(&a.range.end))
                .then(order_a.cmp(order_b))
        });
        let mut spans: Vec<LinkSpan> = Vec::new();
        for (_, span) in found {
            if spans.len() == MAX_LINKS_PER_TEXT {
                break;
            }
            if spans
                .last()
                .is_none_or(|last| span.range.start >= last.range.end)
            {
                spans.push(span);
            }
        }
        spans
    }

    /// Reads the rules from `git config --list` entries (keys such as
    /// `cherrygit-link.JIRA.pattern`), in the order rules first appear.
    /// Rules that are not valid are kept so they can be fixed.
    pub fn from_config_entries<'a, I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let prefix = format!("{DESCRIPTION_LINK_SECTION}.");
        let mut raw: Vec<(String, String, String)> = Vec::new();
        for (key, value) in entries {
            let Some(rest) = strip_prefix_ignore_case(key, &prefix) else {
                continue;
            };
            let Some((name, field)) = rest.rsplit_once('.') else {
                continue;
            };
            let index = match raw.iter().position(|(existing, _, _)| existing == name) {
                Some(index) => index,
                None => {
                    raw.push((name.to_owned(), String::new(), String::new()));
                    raw.len() - 1
                }
            };
            match field.to_ascii_lowercase().as_str() {
                "pattern" => value.clone_into(&mut raw[index].1),
                "url" => value.clone_into(&mut raw[index].2),
                _ => {}
            }
        }
        Self {
            links: raw
                .iter()
                .map(|(name, pattern, url)| DescriptionLink::unchecked(name, pattern, url))
                .collect(),
        }
    }

    /// The `.gitconfig` text for the rules, empty when there are none.
    #[must_use]
    pub fn to_config_text(&self) -> String {
        let mut text = String::new();
        for link in &self.links {
            text.push_str(&format!(
                "[{DESCRIPTION_LINK_SECTION} {}]\n\tpattern = {}\n\turl = {}\n",
                quote(&link.name),
                quote(&link.pattern),
                quote(&link.url),
            ));
        }
        text
    }

    /// `gitconfig` (the text of a shared `.gitconfig`) with its
    /// description-link sections replaced by these rules. Every other line
    /// is kept as written; the rules go at the end.
    #[must_use]
    pub fn write_into(&self, gitconfig: &str) -> String {
        replace_sections(
            gitconfig,
            &[DESCRIPTION_LINK_SECTION],
            &self.to_config_text(),
        )
    }
}

fn check_name(name: &str) -> Result<(), DescriptionLinkProblem> {
    if name.is_empty() {
        return Err(DescriptionLinkProblem::EmptyName);
    }
    if name.trim() != name
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\\'))
    {
        return Err(DescriptionLinkProblem::InvalidName);
    }
    if name.chars().count() > MAX_LINK_NAME_CHARS {
        return Err(DescriptionLinkProblem::NameTooLong);
    }
    Ok(())
}

fn compile(pattern: &str) -> Result<Regex, DescriptionLinkProblem> {
    if pattern.trim().is_empty() {
        return Err(DescriptionLinkProblem::EmptyPattern);
    }
    if pattern.chars().count() > MAX_LINK_PATTERN_CHARS {
        return Err(DescriptionLinkProblem::PatternTooComplex);
    }
    RegexBuilder::new(pattern)
        .size_limit(PATTERN_SIZE_LIMIT)
        .dfa_size_limit(PATTERN_SIZE_LIMIT)
        .build()
        .map_err(|error| match error {
            regex::Error::CompiledTooBig(_) => DescriptionLinkProblem::PatternTooComplex,
            _ => DescriptionLinkProblem::InvalidPattern,
        })
}

fn check_url(url: &str) -> Result<(), DescriptionLinkProblem> {
    if url.chars().count() > MAX_LINK_URL_CHARS {
        return Err(DescriptionLinkProblem::NotWebLink);
    }
    if !url.contains(LINK_VALUE_PLACEHOLDER) {
        return Err(if is_web_link(url) {
            DescriptionLinkProblem::MissingPlaceholder
        } else {
            DescriptionLinkProblem::NotWebLink
        });
    }
    if is_web_link(&url.replace(LINK_VALUE_PLACEHOLDER, "x")) {
        Ok(())
    } else {
        Err(DescriptionLinkProblem::NotWebLink)
    }
}

/// `value` with every byte but RFC 3986 unreserved characters
/// (`A-Z a-z 0-9 - . _ ~`) percent-encoded, so a match cannot add path
/// segments, queries, or fragments to the link.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    const JIRA_PATTERN: &str = r"\b[A-Z][A-Z0-9]+-\d+\b";
    const JIRA_URL: &str = "https://jira.example.com/browse/{value}";

    fn jira() -> DescriptionLink {
        DescriptionLink::new("JIRA", JIRA_PATTERN, JIRA_URL).expect("valid")
    }

    fn rules(links: Vec<DescriptionLink>) -> DescriptionLinks {
        let mut list = DescriptionLinks::default();
        for link in links {
            list.add(link).expect("add");
        }
        list
    }

    #[test]
    fn valid_rules_keep_their_text() {
        let link = jira();
        assert_eq!(link.name(), "JIRA");
        assert_eq!(link.pattern(), JIRA_PATTERN);
        assert_eq!(link.url(), JIRA_URL);
        assert_eq!(link.problem(), None);
        assert!(format!("{link:?}").contains("JIRA"));
    }

    #[test]
    fn names_are_checked() {
        let check = |name: &str| DescriptionLink::new(name, "x", JIRA_URL).err();
        assert_eq!(check(""), Some(DescriptionLinkProblem::EmptyName));
        assert_eq!(check(" a"), Some(DescriptionLinkProblem::InvalidName));
        assert_eq!(check("a\"b"), Some(DescriptionLinkProblem::InvalidName));
        assert_eq!(check("a\\b"), Some(DescriptionLinkProblem::InvalidName));
        assert_eq!(check("a\nb"), Some(DescriptionLinkProblem::InvalidName));
        assert_eq!(
            check(&"n".repeat(MAX_LINK_NAME_CHARS + 1)),
            Some(DescriptionLinkProblem::NameTooLong)
        );
        assert_eq!(check("Issue tracker (v2)"), None);
    }

    #[test]
    fn patterns_are_checked() {
        let check = |pattern: &str| DescriptionLink::new("a", pattern, JIRA_URL).err();
        assert_eq!(check(" "), Some(DescriptionLinkProblem::EmptyPattern));
        assert_eq!(
            check("(unclosed"),
            Some(DescriptionLinkProblem::InvalidPattern)
        );
        assert_eq!(
            check(&"a".repeat(MAX_LINK_PATTERN_CHARS + 1)),
            Some(DescriptionLinkProblem::PatternTooComplex)
        );
        assert_eq!(
            check(r"\w{1000}\w{1000}"),
            Some(DescriptionLinkProblem::PatternTooComplex)
        );
    }

    #[test]
    fn links_are_checked() {
        let check = |url: &str| DescriptionLink::new("a", "x", url).err();
        assert_eq!(
            check("https://example.com/"),
            Some(DescriptionLinkProblem::MissingPlaceholder)
        );
        assert_eq!(
            check("file:///{value}"),
            Some(DescriptionLinkProblem::NotWebLink)
        );
        assert_eq!(
            check("javascript:{value}"),
            Some(DescriptionLinkProblem::NotWebLink)
        );
        assert_eq!(check("https://{value}"), None);
        assert_eq!(
            check("https://example.com/a b/{value}"),
            Some(DescriptionLinkProblem::NotWebLink)
        );
        assert_eq!(check("no link"), Some(DescriptionLinkProblem::NotWebLink));
        let long = format!(
            "https://example.com/{}{{value}}",
            "a".repeat(MAX_LINK_URL_CHARS)
        );
        assert_eq!(check(&long), Some(DescriptionLinkProblem::NotWebLink));
    }

    #[test]
    fn name_problems_come_before_pattern_and_link_problems() {
        assert_eq!(
            DescriptionLink::new("", "(", "x").err(),
            Some(DescriptionLinkProblem::EmptyName)
        );
        assert_eq!(
            DescriptionLink::new("a", "(", "x").err(),
            Some(DescriptionLinkProblem::InvalidPattern)
        );
    }

    #[test]
    fn whole_matches_fill_the_placeholder() {
        let links = rules(vec![jira()]);
        let text = "Fix ABC-123 and XY-7, not abc-1";
        let spans = links.find_links(text);
        assert_eq!(
            spans,
            vec![
                LinkSpan {
                    range: 4..11,
                    url: "https://jira.example.com/browse/ABC-123".into(),
                },
                LinkSpan {
                    range: 16..20,
                    url: "https://jira.example.com/browse/XY-7".into(),
                },
            ]
        );
    }

    #[test]
    fn the_first_capture_group_fills_the_placeholder() {
        let issue = DescriptionLink::new("Issue", r"#(\d+)", "https://example.com/issues/{value}")
            .expect("valid");
        let spans = rules(vec![issue]).find_links("Closes #42.");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].range, 7..10);
        assert_eq!(spans[0].url, "https://example.com/issues/42");
    }

    #[test]
    fn matches_without_a_value_are_skipped() {
        let optional =
            DescriptionLink::new("Opt", r"x(\d+)?", "https://e.com/{value}").expect("valid");
        let empty = DescriptionLink::new("Empty", r"\d*", "https://e.com/{value}").expect("valid");
        assert!(rules(vec![optional, empty]).find_links("x y").is_empty());
    }

    #[test]
    fn values_are_percent_encoded() {
        let any =
            DescriptionLink::new("Any", r"\[(.+?)\]", "https://e.com/q/{value}").expect("valid");
        let spans = rules(vec![any]).find_links("[a/b?c#d é]");
        assert_eq!(spans[0].url, "https://e.com/q/a%2Fb%3Fc%23d%20%C3%A9");
    }

    #[test]
    fn overlaps_keep_the_earliest_then_longest_then_first_rule() {
        let short = DescriptionLink::new("Short", "AB", "https://s.com/{value}").expect("valid");
        let long = DescriptionLink::new("Long", "ABC", "https://l.com/{value}").expect("valid");
        let same = DescriptionLink::new("Same", "ABC", "https://x.com/{value}").expect("valid");
        let later = DescriptionLink::new("Later", "BCD", "https://b.com/{value}").expect("valid");
        let spans = rules(vec![short, long, same, later]).find_links("ABCD BCD");
        let urls: Vec<&str> = spans.iter().map(|span| span.url.as_str()).collect();
        assert_eq!(urls, ["https://l.com/ABC", "https://b.com/BCD"]);
    }

    #[test]
    fn invalid_and_duplicate_rules_make_no_links() {
        let entries = [
            ("cherrygit-link.Bad.pattern", "("),
            ("cherrygit-link.Bad.url", JIRA_URL),
            ("cherrygit-link.JIRA.pattern", JIRA_PATTERN),
            ("cherrygit-link.JIRA.url", JIRA_URL),
            ("cherrygit-link.jira.pattern", "A+"),
            ("cherrygit-link.jira.url", "https://other.com/{value}"),
        ];
        let links = DescriptionLinks::from_config_entries(entries);
        assert_eq!(links.links().len(), 3);
        assert_eq!(
            links.problem(0),
            Some(DescriptionLinkProblem::InvalidPattern)
        );
        assert_eq!(links.problem(1), None);
        assert_eq!(
            links.problem(2),
            Some(DescriptionLinkProblem::DuplicateName)
        );
        assert_eq!(links.problem(3), None);
        let spans = links.find_links("AAA-1");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].url, "https://jira.example.com/browse/AAA-1");
    }

    #[test]
    fn link_count_is_capped() {
        let digit = DescriptionLink::new("D", r"\d", "https://e.com/{value}").expect("valid");
        let text = "1 ".repeat(MAX_LINKS_PER_TEXT + 10);
        assert_eq!(
            rules(vec![digit]).find_links(&text).len(),
            MAX_LINKS_PER_TEXT
        );
    }

    #[test]
    fn rules_are_added_updated_moved_and_removed() {
        let mut links = rules(vec![jira()]);
        assert_eq!(
            links.add(DescriptionLink::new("jira", "x", JIRA_URL).expect("valid")),
            Err(DescriptionLinkError::Invalid(
                DescriptionLinkProblem::DuplicateName
            ))
        );
        let issue = DescriptionLink::new("Issue", r"#\d+", JIRA_URL).expect("valid");
        links.add(issue.clone()).expect("add");
        assert_eq!(
            links.update(
                1,
                DescriptionLink::new("JIRA", "y", JIRA_URL).expect("valid")
            ),
            Err(DescriptionLinkError::Invalid(
                DescriptionLinkProblem::DuplicateName
            ))
        );
        let renamed = DescriptionLink::new("jira", "y", JIRA_URL).expect("valid");
        links
            .update(0, renamed.clone())
            .expect("same rule may change case");
        assert_eq!(links.update(5, jira()), Err(DescriptionLinkError::NotFound));
        links.move_link(1, 0).expect("move");
        assert_eq!(links.links(), [issue.clone(), renamed]);
        assert_eq!(links.move_link(0, 2), Err(DescriptionLinkError::NotFound));
        assert_eq!(
            links.remove(1).map(|link| link.name().to_owned()),
            Ok("jira".into())
        );
        assert_eq!(links.remove(1), Err(DescriptionLinkError::NotFound));
        assert_eq!(links.links(), [issue]);
        assert!(!links.is_empty());
        assert_eq!(links.problem(9), None);
    }

    #[test]
    fn config_text_round_trips() {
        let issue = DescriptionLink::new("Issue \u{23}1", r#"#(\d+) "q""#, "https://e.com/{value}")
            .expect("valid");
        let links = rules(vec![jira(), issue]);
        let text = links.to_config_text();
        assert_eq!(
            text,
            "[cherrygit-link \"JIRA\"]\n\tpattern = \"\\\\b[A-Z][A-Z0-9]+-\\\\d+\\\\b\"\n\turl = \"https://jira.example.com/browse/{value}\"\n[cherrygit-link \"Issue #1\"]\n\tpattern = \"#(\\\\d+) \\\"q\\\"\"\n\turl = \"https://e.com/{value}\"\n"
        );
        // What `git config --list` returns for that text.
        let entries = [
            ("cherrygit-link.JIRA.pattern", JIRA_PATTERN),
            ("cherrygit-link.JIRA.url", JIRA_URL),
            ("CherryGit-Link.Issue #1.Pattern", r#"#(\d+) "q""#),
            ("cherrygit-link.Issue #1.url", "https://e.com/{value}"),
            ("cherrygit-link.Issue #1.other", "ignored"),
            ("cherrygit-link.nodot", "ignored"),
            ("pull.rebase", "true"),
        ];
        assert_eq!(DescriptionLinks::from_config_entries(entries), links);
        assert_eq!(DescriptionLinks::default().to_config_text(), "");
    }

    #[test]
    fn write_into_replaces_only_link_sections() {
        let original = "[pull]\n\trebase = true\n[Cherrygit-Link \"Old\"]\n\tpattern = x\n[cherrygit-tags]\n\tfolder = \"A\"\n";
        let text = rules(vec![jira()]).write_into(original);
        assert_eq!(
            text,
            format!(
                "[pull]\n\trebase = true\n[cherrygit-tags]\n\tfolder = \"A\"\n{}",
                rules(vec![jira()]).to_config_text()
            )
        );
        assert_eq!(
            DescriptionLinks::default().write_into("[cherrygit-link \"A\"]\n\turl = x\n"),
            ""
        );
    }

    #[test]
    fn errors_describe_themselves() {
        assert_eq!(
            DescriptionLinkProblem::MissingPlaceholder.to_string(),
            "link has no {value} placeholder"
        );
        assert_eq!(
            DescriptionLinkError::from(DescriptionLinkProblem::EmptyName).to_string(),
            "link name is empty"
        );
        assert_eq!(
            DescriptionLinkError::NotFound.to_string(),
            "no link at that position"
        );
    }
}
