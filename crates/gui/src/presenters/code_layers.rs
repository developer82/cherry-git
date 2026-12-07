//! The quick editor's presentation: colored runs of the lines in view,
//! their change markers, tab titles, and indenting.
//!
//! The editor draws each line in view as one text run per syntax style it
//! uses, under a transparent text input. In a run, characters of other
//! styles before the run's last character are replaced by blanks of the
//! same width, and tabs are kept, so every run lines up exactly with the
//! edited text. Lines are drawn separately so an edit redraws only the
//! lines it changes.

use cherry_git_domain::{HighlightedLine, LineChanges, LineMark, SyntaxStyle};

use crate::view_models::{CodeLine, CodeRun, CodeView, LineChangeMark};

/// Every style, in drawing order.
pub const LAYER_STYLES: [SyntaxStyle; 14] = [
    SyntaxStyle::Plain,
    SyntaxStyle::Keyword,
    SyntaxStyle::String,
    SyntaxStyle::Comment,
    SyntaxStyle::Number,
    SyntaxStyle::Constant,
    SyntaxStyle::Type,
    SyntaxStyle::Function,
    SyntaxStyle::Operator,
    SyntaxStyle::Punctuation,
    SyntaxStyle::Attribute,
    SyntaxStyle::Tag,
    SyntaxStyle::Heading,
    SyntaxStyle::Invalid,
];

/// The last highlighting result: the lines it was made for and their
/// styles. While newer edits wait for highlighting, unchanged lines above
/// and below the edit keep their colors and changed lines are plain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightCache {
    lines: Vec<String>,
    highlights: Vec<HighlightedLine>,
    /// Whether `highlights` covers every line (not only the first ones).
    complete: bool,
}

impl HighlightCache {
    /// The highlighting of `text`, split into `\n`-separated lines.
    #[must_use]
    pub fn new(text: &str, highlights: Vec<HighlightedLine>) -> Self {
        Self {
            lines: text.split('\n').map(str::to_owned).collect(),
            highlights,
            complete: true,
        }
    }

    /// The highlighting of the first lines of `text` only (the rest is
    /// plain until the whole text is highlighted).
    #[must_use]
    pub fn partial(text: &str, highlights: Vec<HighlightedLine>) -> Self {
        Self {
            complete: false,
            ..Self::new(text, highlights)
        }
    }

    /// Whether this is the complete highlighting of exactly `lines`.
    #[must_use]
    pub fn matches(&self, lines: &[&str]) -> bool {
        self.complete
            && self.lines.len() == lines.len()
            && self.lines.iter().zip(lines).all(|(old, new)| old == new)
    }

    /// Which cached line each of `lines` is, where unchanged.
    fn align(&self, lines: &[&str]) -> Alignment {
        let old_len = self.lines.len();
        let new_len = lines.len();
        let shorter = old_len.min(new_len);
        let prefix = (0..shorter)
            .take_while(|&index| self.lines[index] == lines[index])
            .count();
        let suffix = (0..shorter - prefix)
            .take_while(|&back| self.lines[old_len - 1 - back] == lines[new_len - 1 - back])
            .count();
        Alignment {
            prefix,
            suffix,
            old_len,
            new_len,
        }
    }

    fn line(&self, index: usize) -> Option<&HighlightedLine> {
        self.highlights.get(index)
    }
}

/// Unchanged lines at the start and the end of the text.
struct Alignment {
    prefix: usize,
    suffix: usize,
    old_len: usize,
    new_len: usize,
}

impl Alignment {
    /// The cached line for new line `index`, if it did not change.
    fn old_index(&self, index: usize) -> Option<usize> {
        if index < self.prefix {
            Some(index)
        } else if index >= self.new_len - self.suffix {
            Some(index + self.old_len - self.new_len)
        } else {
            None
        }
    }
}

/// The runs of lines `first..first + count` (clamped to the text).
#[must_use]
pub fn present_code(text: &str, cache: &HighlightCache, first: usize, count: usize) -> CodeView {
    let lines: Vec<&str> = text.split('\n').collect();
    let line_count = lines.len();
    let first = first.min(line_count.saturating_sub(1));
    let end = first.saturating_add(count).min(line_count);
    let alignment = cache.align(&lines);
    let plain = HighlightedLine::default();
    let lines = lines[first..end]
        .iter()
        .enumerate()
        .map(|(offset, line)| {
            let index = first + offset;
            let highlight = alignment
                .old_index(index)
                .and_then(|old| cache.line(old))
                .unwrap_or(&plain);
            CodeLine {
                index,
                runs: line_runs(line, highlight),
                mark: LineChangeMark::None,
                deleted_above: false,
                deleted_below: false,
            }
        })
        .collect();
    CodeView {
        first_line: first,
        lines,
        line_count,
    }
}

/// Puts the change markers of `changes` on the lines of `view`.
pub fn mark_changes(view: &mut CodeView, changes: &LineChanges) {
    let last = view.line_count.saturating_sub(1);
    for line in &mut view.lines {
        line.mark = match changes.mark(line.index) {
            Some(LineMark::Added) => LineChangeMark::Added,
            Some(LineMark::Modified) => LineChangeMark::Modified,
            None => LineChangeMark::None,
        };
        line.deleted_above = changes.deleted_above(line.index);
        line.deleted_below = line.index == last && changes.deleted_above(view.line_count);
    }
}

/// One run per style used in `line`, in [`LAYER_STYLES`] order.
fn line_runs(line: &str, highlight: &HighlightedLine) -> Vec<CodeRun> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let styles: Vec<(char, SyntaxStyle)> = line
        .char_indices()
        .map(|(byte, character)| (character, highlight.style_at(byte)))
        .collect();
    LAYER_STYLES
        .iter()
        .filter_map(|style| {
            let last = styles.iter().rposition(|(_, own)| own == style)?;
            let text = styles[..=last]
                .iter()
                .filter_map(|(character, own)| {
                    if own == style {
                        Some(*character)
                    } else {
                        blank_for(*character)
                    }
                })
                .collect();
            Some(CodeRun {
                style: *style,
                text,
            })
        })
        .collect()
}

/// What stands in for `character` in the layers of other styles: a blank
/// of the same width, the character itself for tabs and carriage returns
/// (so they lay out the same), and nothing for zero-width marks.
fn blank_for(character: char) -> Option<char> {
    match character {
        '\t' | '\r' => Some(character),
        _ if character.is_ascii() => Some(' '),
        _ if is_zero_width(character) => None,
        _ if is_wide(character) => Some('\u{3000}'),
        _ => Some(' '),
    }
}

/// Combining marks and other characters drawn on the previous one.
fn is_zero_width(character: char) -> bool {
    matches!(
        u32::from(character),
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x200B..=0x200F
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
    )
}

/// East Asian wide and full-width characters, and emoji.
fn is_wide(character: char) -> bool {
    matches!(
        u32::from(character),
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    )
}

/// Tab titles for `paths`: the file name, followed by its folder when
/// another open file has the same name.
#[must_use]
pub fn tab_titles(paths: &[&str]) -> Vec<String> {
    let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
    paths
        .iter()
        .map(|path| {
            let own = name(path);
            let shared = paths.iter().filter(|other| name(other) == own).count() > 1;
            match path.rsplit_once('/') {
                Some((folder, _)) if shared => format!("{own} — {folder}"),
                _ => own,
            }
        })
        .collect()
}

/// The indent the file uses: a tab when its first indented line starts
/// with one, otherwise four spaces.
#[must_use]
pub fn indent_unit(text: &str) -> &'static str {
    let first_indented = text
        .split('\n')
        .find(|line| line.starts_with(' ') || line.starts_with('\t'));
    match first_indented {
        Some(line) if line.starts_with('\t') => "\t",
        _ => "    ",
    }
}

/// `text` with the bytes between `anchor` and `focus` replaced by `unit`,
/// and the cursor offset after it. Offsets are clamped to the text and to
/// character boundaries.
#[must_use]
pub fn insert_indent(text: &str, anchor: usize, focus: usize, unit: &str) -> (String, usize) {
    let start = floor_boundary(text, anchor.min(focus));
    let end = floor_boundary(text, anchor.max(focus));
    let mut edited = String::with_capacity(text.len() + unit.len());
    edited.push_str(&text[..start]);
    edited.push_str(unit);
    edited.push_str(&text[end..]);
    (edited, start + unit.len())
}

fn floor_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(spans: &[(usize, usize, SyntaxStyle)]) -> HighlightedLine {
        let mut line = HighlightedLine::default();
        for (start, end, style) in spans {
            line.push(*start, *end, *style);
        }
        line
    }

    /// The run of `style` on line `index`, or "" when the line has none.
    fn run(view: &CodeView, index: usize, style: SyntaxStyle) -> &str {
        view.lines
            .iter()
            .find(|line| line.index == index)
            .and_then(|line| line.runs.iter().find(|run| run.style == style))
            .map_or("", |run| run.text.as_str())
    }

    #[test]
    fn change_markers_follow_the_lines_in_view() {
        let base = "a\nb\nc\nd\ne";
        let text = "a\nB\nnew\nd";
        let changes = cherry_git_domain::line_changes(base, text, None);
        let mut view = present_code(text, &HighlightCache::default(), 1, 10);
        mark_changes(&mut view, &changes);
        let marks: Vec<_> = view
            .lines
            .iter()
            .map(|line| {
                (
                    line.index,
                    line.mark,
                    line.deleted_above,
                    line.deleted_below,
                )
            })
            .collect();
        assert_eq!(
            marks,
            [
                (1, LineChangeMark::Modified, false, false),
                (2, LineChangeMark::Modified, false, false),
                // `e` deleted after the last line.
                (3, LineChangeMark::None, false, true),
            ]
        );
    }

    #[test]
    fn deletions_above_a_line_are_marked_on_it() {
        let changes = cherry_git_domain::line_changes("a\nx\nb", "a\nb", None);
        let mut view = present_code("a\nb", &HighlightCache::default(), 0, 10);
        mark_changes(&mut view, &changes);
        assert!(!view.lines[0].deleted_above);
        assert!(view.lines[1].deleted_above);
        assert!(!view.lines[1].deleted_below);
        assert_eq!(view.lines[1].mark, LineChangeMark::None);
    }

    #[test]
    fn new_files_mark_every_line_added() {
        let text = "a\nb";
        let mut view = present_code(text, &HighlightCache::default(), 0, 10);
        mark_changes(&mut view, &LineChanges::all_added(text));
        assert!(
            view.lines
                .iter()
                .all(|line| line.mark == LineChangeMark::Added)
        );
    }

    #[test]
    fn runs_keep_only_their_style_and_line_up() {
        let text = "fn main\n\tx = 1\r\nlet";
        let cache = HighlightCache::new(
            text,
            vec![
                line(&[(0, 2, SyntaxStyle::Keyword)]),
                line(&[(5, 6, SyntaxStyle::Number)]),
                HighlightedLine::default(),
            ],
        );
        let view = present_code(text, &cache, 0, 10);
        assert_eq!(run(&view, 0, SyntaxStyle::Keyword), "fn");
        assert_eq!(run(&view, 0, SyntaxStyle::Plain), "   main");
        assert_eq!(run(&view, 1, SyntaxStyle::Plain), "\tx = ");
        assert_eq!(run(&view, 1, SyntaxStyle::Number), "\t    1");
        // Only styles a line uses get a run; the carriage return is dropped.
        assert_eq!(view.lines[0].runs.len(), 2);
        assert_eq!(view.lines[1].runs.len(), 2);
        assert_eq!(run(&view, 2, SyntaxStyle::Plain), "let");
        assert_eq!(view.line_count, 3);
        assert_eq!(view.first_line, 0);
    }

    #[test]
    fn empty_lines_have_no_runs() {
        let view = present_code("a\n\nb", &HighlightCache::default(), 0, 10);
        assert_eq!(view.lines.len(), 3);
        assert!(view.lines[1].runs.is_empty());
    }

    #[test]
    fn only_the_requested_lines_are_drawn() {
        let text = "a\nb\nc\nd";
        let view = present_code(text, &HighlightCache::default(), 1, 2);
        let indexes: Vec<usize> = view.lines.iter().map(|line| line.index).collect();
        assert_eq!(indexes, [1, 2]);
        assert_eq!(run(&view, 1, SyntaxStyle::Plain), "b");
        assert_eq!(view.first_line, 1);
        // Past the end: clamped to the last line.
        let view = present_code(text, &HighlightCache::default(), 9, 5);
        assert_eq!(view.first_line, 3);
        assert_eq!(view.lines.len(), 1);
    }

    #[test]
    fn edited_lines_are_plain_until_highlighted_again() {
        let old = "let a\nlet b\nlet c";
        let keyword = line(&[(0, 3, SyntaxStyle::Keyword)]);
        let cache = HighlightCache::new(old, vec![keyword.clone(), keyword.clone(), keyword]);
        // A line inserted in the middle: lines above and below keep colors.
        let new = "let a\nnew\nlet b\nlet c";
        let view = present_code(new, &cache, 0, 10);
        let keywords: Vec<&str> = (0..4)
            .map(|index| run(&view, index, SyntaxStyle::Keyword))
            .collect();
        assert_eq!(keywords, ["let", "", "let", "let"]);
        assert_eq!(run(&view, 1, SyntaxStyle::Plain), "new");
        assert!(cache.matches(&old.split('\n').collect::<Vec<_>>()));
        assert!(!cache.matches(&new.split('\n').collect::<Vec<_>>()));
    }

    #[test]
    fn partial_highlighting_colors_the_first_lines_only() {
        let text = "let a\nlet b";
        let keyword = line(&[(0, 3, SyntaxStyle::Keyword)]);
        let cache = HighlightCache::partial(text, vec![keyword]);
        let view = present_code(text, &cache, 0, 10);
        assert_eq!(run(&view, 0, SyntaxStyle::Keyword), "let");
        assert_eq!(run(&view, 1, SyntaxStyle::Keyword), "");
        assert!(!cache.matches(&text.split('\n').collect::<Vec<_>>()));
    }

    #[test]
    fn wide_and_combining_characters_keep_their_width() {
        assert_eq!(blank_for('漢'), Some('\u{3000}'));
        assert_eq!(blank_for('é'), Some(' '));
        assert_eq!(blank_for('\u{0301}'), None);
        assert_eq!(blank_for('\t'), Some('\t'));
        assert_eq!(blank_for('x'), Some(' '));
    }

    #[test]
    fn duplicate_names_get_their_folder() {
        assert_eq!(
            tab_titles(&["src/mod.rs", "ui/mod.rs", "README.md"]),
            vec!["mod.rs — src", "mod.rs — ui", "README.md"]
        );
        assert_eq!(
            tab_titles(&["mod.rs", "a/mod.rs"]),
            vec!["mod.rs", "mod.rs — a"]
        );
    }

    #[test]
    fn indent_follows_the_file() {
        assert_eq!(indent_unit("fn a() {\n\tb();\n}"), "\t");
        assert_eq!(indent_unit("fn a() {\n  b();\n}"), "    ");
        assert_eq!(indent_unit(""), "    ");
    }

    #[test]
    fn indent_replaces_the_selection() {
        assert_eq!(insert_indent("abcd", 1, 3, "\t"), ("a\td".to_owned(), 2));
        assert_eq!(insert_indent("abcd", 3, 1, "  "), ("a  d".to_owned(), 3));
        assert_eq!(insert_indent("ab", 9, 9, "\t"), ("ab\t".to_owned(), 3));
        // Inside a multi-byte character: moved to its start.
        assert_eq!(insert_indent("é", 1, 1, "\t"), ("\té".to_owned(), 1));
    }
}
