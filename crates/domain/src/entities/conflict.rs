//! Merge conflicts: conflicted files and the conflict markers inside them.
//!
//! [`ConflictDocument`] splits a conflicted file's text into common parts
//! and conflict hunks, and renders the resolved text from a choice per hunk.

use std::fmt;

/// Length of git's conflict markers (`<<<<<<<`, `=======`, …).
const MARKER_LENGTH: usize = 7;

/// How a file conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// Both sides changed the content; the working file has conflict
    /// markers.
    Content,
    /// The checked-out side deleted the file; the incoming side changed it.
    DeletedByUs,
    /// The incoming side deleted the file; the checked-out side changed it.
    DeletedByThem,
    /// The content cannot be shown as text (binary, too large, or not
    /// UTF-8); only a whole side can be chosen.
    Binary,
}

impl ConflictKind {
    /// Whether the file can be resolved hunk by hunk.
    #[must_use]
    pub fn has_hunks(self) -> bool {
        self == Self::Content
    }
}

/// A file with unresolved conflicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictedFile {
    /// Path relative to the repository root.
    pub path: String,
    /// How it conflicts.
    pub kind: ConflictKind,
}

/// One conflict: the two (or, with `diff3` markers, three) versions of a
/// region. Each text keeps its line endings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictHunk {
    /// The checked-out side.
    pub ours: String,
    /// The common ancestor, when the markers include it (`diff3`).
    pub base: Option<String>,
    /// The incoming side.
    pub theirs: String,
    /// Label after `<<<<<<<` (e.g. `HEAD`).
    pub ours_label: String,
    /// Label after `>>>>>>>` (e.g. a branch name or commit).
    pub theirs_label: String,
}

/// A part of a conflicted file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictSegment {
    /// Text both sides agree on.
    Common(String),
    /// A conflict.
    Conflict(ConflictHunk),
}

/// The choice made for one hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HunkChoice {
    /// Not decided yet.
    #[default]
    Unresolved,
    /// Keep the checked-out side.
    Ours,
    /// Keep the incoming side.
    Theirs,
    /// Keep both, checked-out side first.
    OursThenTheirs,
    /// Keep both, incoming side first.
    TheirsThenOurs,
}

/// The conflict markers in a file are incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictParseError {
    /// 1-based line of the marker that was not closed.
    pub line: usize,
}

impl fmt::Display for ConflictParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "conflict starting on line {} is not closed",
            self.line
        )
    }
}

impl std::error::Error for ConflictParseError {}

/// A conflicted file's text split into common parts and hunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictDocument {
    segments: Vec<ConflictSegment>,
}

/// Which part of a conflict the parser is reading.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Ours,
    Base,
    Theirs,
}

/// If `line` is `marker` (7 times `marker`), followed by a space and a
/// label or by the end of the line, the label.
fn marker_label(line: &str, marker: char) -> Option<&str> {
    let content = line.trim_end_matches(['\n', '\r']);
    let rest = content.strip_prefix(&marker.to_string().repeat(MARKER_LENGTH))?;
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(' ')
    }
}

impl ConflictDocument {
    /// Parses `text` with git's conflict markers (`merge`, `diff3`, or
    /// `zdiff3` style).
    ///
    /// # Errors
    ///
    /// [`ConflictParseError`] if a conflict is not closed.
    pub fn parse(text: &str) -> Result<Self, ConflictParseError> {
        let mut segments = Vec::new();
        let mut common = String::new();
        let mut hunk: Option<(ConflictHunk, Part, usize)> = None;
        for (index, line) in text.split_inclusive('\n').enumerate() {
            let Some((current, part, _)) = hunk.as_mut() else {
                if let Some(label) = marker_label(line, '<') {
                    if !common.is_empty() {
                        segments.push(ConflictSegment::Common(std::mem::take(&mut common)));
                    }
                    let new = ConflictHunk {
                        ours: String::new(),
                        base: None,
                        theirs: String::new(),
                        ours_label: label.to_owned(),
                        theirs_label: String::new(),
                    };
                    hunk = Some((new, Part::Ours, index + 1));
                } else {
                    common.push_str(line);
                }
                continue;
            };
            match *part {
                Part::Ours | Part::Base if marker_label(line, '=').is_some() => {
                    *part = Part::Theirs;
                }
                Part::Ours if marker_label(line, '|').is_some() => {
                    current.base = Some(String::new());
                    *part = Part::Base;
                }
                Part::Theirs if marker_label(line, '>').is_some() => {
                    let label = marker_label(line, '>').unwrap_or_default().to_owned();
                    if let Some((mut done, _, _)) = hunk.take() {
                        done.theirs_label = label;
                        segments.push(ConflictSegment::Conflict(done));
                    }
                }
                Part::Ours => current.ours.push_str(line),
                Part::Base => {
                    if let Some(base) = current.base.as_mut() {
                        base.push_str(line);
                    }
                }
                Part::Theirs => current.theirs.push_str(line),
            }
        }
        if let Some((_, _, line)) = hunk {
            return Err(ConflictParseError { line });
        }
        if !common.is_empty() {
            segments.push(ConflictSegment::Common(common));
        }
        Ok(Self { segments })
    }

    /// The parts of the file, in order.
    #[must_use]
    pub fn segments(&self) -> &[ConflictSegment] {
        &self.segments
    }

    /// The conflicts, in order.
    pub fn hunks(&self) -> impl Iterator<Item = &ConflictHunk> {
        self.segments.iter().filter_map(|segment| match segment {
            ConflictSegment::Conflict(hunk) => Some(hunk),
            ConflictSegment::Common(_) => None,
        })
    }

    /// Number of conflicts.
    #[must_use]
    pub fn hunk_count(&self) -> usize {
        self.hunks().count()
    }

    /// The resolved text with `choices[i]` applied to hunk `i`, or `None`
    /// while a hunk is unresolved (missing choices count as unresolved).
    #[must_use]
    pub fn render(&self, choices: &[HunkChoice]) -> Option<String> {
        let mut text = String::new();
        let mut hunk_index = 0;
        for segment in &self.segments {
            match segment {
                ConflictSegment::Common(common) => text.push_str(common),
                ConflictSegment::Conflict(hunk) => {
                    let choice = choices.get(hunk_index).copied().unwrap_or_default();
                    hunk_index += 1;
                    match choice {
                        HunkChoice::Unresolved => return None,
                        HunkChoice::Ours => text.push_str(&hunk.ours),
                        HunkChoice::Theirs => text.push_str(&hunk.theirs),
                        HunkChoice::OursThenTheirs => {
                            push_joined(&mut text, &hunk.ours, &hunk.theirs);
                        }
                        HunkChoice::TheirsThenOurs => {
                            push_joined(&mut text, &hunk.theirs, &hunk.ours);
                        }
                    }
                }
            }
        }
        Some(text)
    }

    /// The text with every hunk still marked, choosing `choices[i]` where
    /// made: a preview of the result while some hunks are unresolved.
    #[must_use]
    pub fn render_partial(&self, choices: &[HunkChoice]) -> String {
        let mut text = String::new();
        let mut hunk_index = 0;
        for segment in &self.segments {
            match segment {
                ConflictSegment::Common(common) => text.push_str(common),
                ConflictSegment::Conflict(hunk) => {
                    let choice = choices.get(hunk_index).copied().unwrap_or_default();
                    hunk_index += 1;
                    let single = [choice];
                    match Self::single(hunk).render(&single) {
                        Some(resolved) => text.push_str(&resolved),
                        None => push_markers(&mut text, hunk),
                    }
                }
            }
        }
        text
    }

    fn single(hunk: &ConflictHunk) -> Self {
        Self {
            segments: vec![ConflictSegment::Conflict(hunk.clone())],
        }
    }
}

/// Appends `first` then `second`, adding a line break between them when
/// `first` does not end with one.
fn push_joined(text: &mut String, first: &str, second: &str) {
    text.push_str(first);
    if !first.is_empty() && !first.ends_with('\n') && !second.is_empty() {
        text.push('\n');
    }
    text.push_str(second);
}

/// Writes `hunk` back with merge-style markers.
fn push_markers(text: &mut String, hunk: &ConflictHunk) {
    let line = |text: &mut String, marker: char, label: &str| {
        text.push_str(&marker.to_string().repeat(MARKER_LENGTH));
        if !label.is_empty() {
            text.push(' ');
            text.push_str(label);
        }
        text.push('\n');
    };
    let ensure_newline = |text: &mut String| {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
    };
    line(text, '<', &hunk.ours_label);
    text.push_str(&hunk.ours);
    ensure_newline(text);
    line(text, '=', "");
    text.push_str(&hunk.theirs);
    ensure_newline(text);
    line(text, '>', &hunk.theirs_label);
}

#[cfg(test)]
mod tests {
    use super::*;

    const MERGE_STYLE: &str = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\nb\n";

    #[test]
    fn parses_merge_style_markers() {
        let document = ConflictDocument::parse(MERGE_STYLE).unwrap();
        assert_eq!(document.hunk_count(), 1);
        let hunk = document.hunks().next().unwrap();
        assert_eq!(hunk.ours, "ours\n");
        assert_eq!(hunk.theirs, "theirs\n");
        assert_eq!(hunk.base, None);
        assert_eq!(hunk.ours_label, "HEAD");
        assert_eq!(hunk.theirs_label, "feature");
        assert_eq!(
            document.segments().first(),
            Some(&ConflictSegment::Common("a\n".into()))
        );
    }

    #[test]
    fn parses_diff3_markers_with_base() {
        let text = "<<<<<<< ours\nx\n||||||| base\no\n=======\ny\n>>>>>>> theirs\n";
        let document = ConflictDocument::parse(text).unwrap();
        let hunk = document.hunks().next().unwrap();
        assert_eq!(hunk.base.as_deref(), Some("o\n"));
        assert_eq!((hunk.ours.as_str(), hunk.theirs.as_str()), ("x\n", "y\n"));
        assert_eq!(document.segments().len(), 1);
    }

    #[test]
    fn renders_each_choice() {
        let document = ConflictDocument::parse(MERGE_STYLE).unwrap();
        let render = |choice| document.render(&[choice]);
        assert_eq!(render(HunkChoice::Unresolved), None);
        assert_eq!(render(HunkChoice::Ours).unwrap(), "a\nours\nb\n");
        assert_eq!(render(HunkChoice::Theirs).unwrap(), "a\ntheirs\nb\n");
        assert_eq!(
            render(HunkChoice::OursThenTheirs).unwrap(),
            "a\nours\ntheirs\nb\n"
        );
        assert_eq!(
            render(HunkChoice::TheirsThenOurs).unwrap(),
            "a\ntheirs\nours\nb\n"
        );
        assert_eq!(document.render(&[]), None);
    }

    #[test]
    fn multiple_hunks_take_their_own_choices() {
        let text = format!("{MERGE_STYLE}{MERGE_STYLE}");
        let document = ConflictDocument::parse(&text).unwrap();
        assert_eq!(document.hunk_count(), 2);
        assert_eq!(
            document
                .render(&[HunkChoice::Ours, HunkChoice::Theirs])
                .unwrap(),
            "a\nours\nb\na\ntheirs\nb\n"
        );
        assert_eq!(
            document.render_partial(&[HunkChoice::Ours]),
            "a\nours\nb\na\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\nb\n"
        );
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let text = "<<<<<<< HEAD\r\nx\r\n=======\r\ny\r\n>>>>>>> b\r\nz\r\n";
        let document = ConflictDocument::parse(text).unwrap();
        assert_eq!(
            document.render(&[HunkChoice::Theirs]).unwrap(),
            "y\r\nz\r\n"
        );
        assert_eq!(document.hunks().next().unwrap().theirs_label, "b");
    }

    #[test]
    fn joins_sides_without_trailing_newline() {
        let text = "<<<<<<<\nx\n=======\ny\n>>>>>>>";
        let document = ConflictDocument::parse(text).unwrap();
        let hunk = document.hunks().next().unwrap();
        assert_eq!(
            (hunk.ours_label.as_str(), hunk.theirs_label.as_str()),
            ("", "")
        );
        let mut joined = String::new();
        push_joined(&mut joined, "x", "y");
        assert_eq!(joined, "x\ny");
        assert_eq!(
            document.render_partial(&[]),
            "<<<<<<<\nx\n=======\ny\n>>>>>>>\n"
        );
    }

    #[test]
    fn marker_like_lines_are_not_markers() {
        let text = "<<<<<<<< eight\n======= x\n<<<<<<<x\n";
        let document = ConflictDocument::parse(text).unwrap();
        assert_eq!(document.hunk_count(), 0);
        assert_eq!(document.render(&[]).unwrap(), text);
    }

    #[test]
    fn unclosed_conflict_is_an_error() {
        let error = ConflictDocument::parse("a\n<<<<<<< HEAD\nx\n=======\n").unwrap_err();
        assert_eq!(error, ConflictParseError { line: 2 });
        assert!(error.to_string().contains("line 2"));
    }

    #[test]
    fn only_content_conflicts_have_hunks() {
        assert!(ConflictKind::Content.has_hunks());
        for kind in [
            ConflictKind::DeletedByUs,
            ConflictKind::DeletedByThem,
            ConflictKind::Binary,
        ] {
            assert!(!kind.has_hunks());
        }
    }
}
