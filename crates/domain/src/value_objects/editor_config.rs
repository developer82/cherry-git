//! `.editorconfig` files (<https://editorconfig.org>): parsing, resolving
//! the rules for a file, and editing the catch-all `[*]` section while
//! keeping every other line as written.

use std::fmt;

use super::glob::Glob;

/// The file name EditorConfig looks for.
pub const EDITOR_CONFIG_FILE_NAME: &str = ".editorconfig";

/// The `.editorconfig` Cherry Git writes when a repository enables shared
/// settings and has none yet.
pub const DEFAULT_EDITOR_CONFIG: &str = "\
# EditorConfig: shared editor settings (https://editorconfig.org).
# Managed by Cherry Git repository settings; safe to edit by hand.
root = true

[*]
charset = utf-8
insert_final_newline = true
trim_trailing_whitespace = true

[*.md]
# Two trailing spaces are a line break in Markdown.
trim_trailing_whitespace = false
";

/// A property Cherry Git can edit and honor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorProperty {
    /// `indent_style`: `tab` or `space`.
    IndentStyle,
    /// `indent_size`: a width or `tab`.
    IndentSize,
    /// `tab_width`: columns per tab.
    TabWidth,
    /// `end_of_line`: `lf`, `crlf`, or `cr`.
    EndOfLine,
    /// `charset`.
    Charset,
    /// `trim_trailing_whitespace`.
    TrimTrailingWhitespace,
    /// `insert_final_newline`.
    InsertFinalNewline,
    /// `max_line_length`: a width or `off`.
    MaxLineLength,
}

/// Why a value cannot be stored for an [`EditorProperty`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorValueError {
    /// Not one of the property's values.
    UnknownChoice,
    /// Not a whole number in the allowed range.
    InvalidNumber,
}

impl fmt::Display for EditorValueError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnknownChoice => "value is not one of the allowed choices",
            Self::InvalidNumber => "value must be a whole number from 1 to 400",
        })
    }
}

impl std::error::Error for EditorValueError {}

/// Largest width accepted for sizes and line lengths.
const MAX_WIDTH: u16 = 400;

impl EditorProperty {
    /// Every editable property, in display order.
    pub const ALL: [Self; 8] = [
        Self::IndentStyle,
        Self::IndentSize,
        Self::TabWidth,
        Self::EndOfLine,
        Self::Charset,
        Self::TrimTrailingWhitespace,
        Self::InsertFinalNewline,
        Self::MaxLineLength,
    ];

    /// The property name as written in the file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::IndentStyle => "indent_style",
            Self::IndentSize => "indent_size",
            Self::TabWidth => "tab_width",
            Self::EndOfLine => "end_of_line",
            Self::Charset => "charset",
            Self::TrimTrailingWhitespace => "trim_trailing_whitespace",
            Self::InsertFinalNewline => "insert_final_newline",
            Self::MaxLineLength => "max_line_length",
        }
    }

    /// The fixed values the property accepts; empty for numeric properties
    /// that take any width (`indent_size` also takes `tab`,
    /// `max_line_length` also takes `off`).
    #[must_use]
    pub const fn choices(self) -> &'static [&'static str] {
        match self {
            Self::IndentStyle => &["space", "tab"],
            Self::EndOfLine => &["lf", "crlf", "cr"],
            Self::Charset => &["utf-8", "utf-8-bom", "utf-16be", "utf-16le", "latin1"],
            Self::TrimTrailingWhitespace | Self::InsertFinalNewline => &["true", "false"],
            Self::IndentSize => &["tab"],
            Self::MaxLineLength => &["off"],
            Self::TabWidth => &[],
        }
    }

    /// Whether the property takes a width.
    #[must_use]
    pub const fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::IndentSize | Self::TabWidth | Self::MaxLineLength
        )
    }

    /// Checks `value` and returns it lowercased.
    ///
    /// # Errors
    ///
    /// The value is not a choice nor (for numeric properties) a width.
    pub fn normalize(self, value: &str) -> Result<String, EditorValueError> {
        let lower = value.trim().to_ascii_lowercase();
        if self.choices().contains(&lower.as_str()) {
            return Ok(lower);
        }
        if self.is_numeric() {
            return match lower.parse::<u16>() {
                Ok(width) if (1..=MAX_WIDTH).contains(&width) => Ok(width.to_string()),
                _ => Err(EditorValueError::InvalidNumber),
            };
        }
        Err(EditorValueError::UnknownChoice)
    }
}

/// `indent_style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    /// Indent with spaces.
    Space,
    /// Indent with tabs.
    Tab,
}

/// `end_of_line`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndOfLine {
    /// `\n`
    Lf,
    /// `\r\n`
    CrLf,
    /// `\r`
    Cr,
}

/// `charset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    /// UTF-8 without a byte-order mark.
    Utf8,
    /// UTF-8 with a byte-order mark.
    Utf8Bom,
    /// UTF-16 big endian.
    Utf16Be,
    /// UTF-16 little endian.
    Utf16Le,
    /// ISO-8859-1.
    Latin1,
}

/// The EditorConfig rules that apply to one file. `None` means unset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorRules {
    /// `indent_style`.
    pub indent_style: Option<IndentStyle>,
    /// `indent_size` as a width (`tab` resolves to the tab width).
    pub indent_size: Option<u16>,
    /// `tab_width`.
    pub tab_width: Option<u16>,
    /// `end_of_line`.
    pub end_of_line: Option<EndOfLine>,
    /// `charset`.
    pub charset: Option<Charset>,
    /// `trim_trailing_whitespace`.
    pub trim_trailing_whitespace: Option<bool>,
    /// `insert_final_newline`.
    pub insert_final_newline: Option<bool>,
    /// `max_line_length` (`off` is `None`).
    pub max_line_length: Option<u16>,
}

/// Tab width used when no rule sets one.
pub const DEFAULT_TAB_WIDTH: u16 = 4;

impl EditorRules {
    /// Columns a tab advances to: `tab_width`, else a numeric
    /// `indent_size`, else [`DEFAULT_TAB_WIDTH`].
    #[must_use]
    pub fn effective_tab_width(&self) -> u16 {
        self.tab_width
            .or(self.indent_size)
            .unwrap_or(DEFAULT_TAB_WIDTH)
    }

    fn apply(&mut self, key: &str, value: &str) {
        let unset = value == "unset";
        match key {
            "indent_style" => {
                self.indent_style = match value {
                    "space" => Some(IndentStyle::Space),
                    "tab" => Some(IndentStyle::Tab),
                    _ if unset => None,
                    _ => self.indent_style,
                }
            }
            "indent_size" => {
                self.indent_size = if value == "tab" {
                    self.tab_width.or(Some(DEFAULT_TAB_WIDTH))
                } else if unset {
                    None
                } else {
                    width(value).or(self.indent_size)
                }
            }
            "tab_width" => {
                self.tab_width = if unset {
                    None
                } else {
                    width(value).or(self.tab_width)
                }
            }
            "end_of_line" => {
                self.end_of_line = match value {
                    "lf" => Some(EndOfLine::Lf),
                    "crlf" => Some(EndOfLine::CrLf),
                    "cr" => Some(EndOfLine::Cr),
                    _ if unset => None,
                    _ => self.end_of_line,
                }
            }
            "charset" => {
                self.charset = match value {
                    "utf-8" => Some(Charset::Utf8),
                    "utf-8-bom" => Some(Charset::Utf8Bom),
                    "utf-16be" => Some(Charset::Utf16Be),
                    "utf-16le" => Some(Charset::Utf16Le),
                    "latin1" => Some(Charset::Latin1),
                    _ if unset => None,
                    _ => self.charset,
                }
            }
            "trim_trailing_whitespace" => {
                self.trim_trailing_whitespace = flag(value, unset, self.trim_trailing_whitespace);
            }
            "insert_final_newline" => {
                self.insert_final_newline = flag(value, unset, self.insert_final_newline);
            }
            "max_line_length" => {
                self.max_line_length = if unset || value == "off" {
                    None
                } else {
                    width(value).or(self.max_line_length)
                }
            }
            _ => {}
        }
    }
}

fn width(value: &str) -> Option<u16> {
    value
        .parse::<u16>()
        .ok()
        .filter(|width| (1..=MAX_WIDTH).contains(width))
}

fn flag(value: &str, unset: bool, current: Option<bool>) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ if unset => None,
        _ => current,
    }
}

/// One line of an `.editorconfig`, kept as written.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// Blank, comment, or unparseable: copied through.
    Other(String),
    /// `[glob]`.
    Section { raw: String, glob: String },
    /// `key = value` (key and value lowercased per the specification,
    /// except the glob-sensitive raw text kept for writing).
    Pair {
        raw: String,
        key: String,
        value: String,
    },
}

/// A parsed `.editorconfig` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditorConfigFile {
    lines: Vec<Line>,
    /// Whether the original text ended with a newline.
    trailing_newline: bool,
}

impl EditorConfigFile {
    /// Parses `text`. Every text parses: lines that are neither sections nor
    /// pairs are kept and ignored.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let lines = text.lines().map(parse_line).collect();
        Self {
            lines,
            trailing_newline: text.is_empty() || text.ends_with('\n'),
        }
    }

    /// The file's text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = self
            .lines
            .iter()
            .map(|line| match line {
                Line::Other(raw) | Line::Section { raw, .. } | Line::Pair { raw, .. } => {
                    raw.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.trailing_newline && !text.is_empty() {
            text.push('\n');
        }
        text
    }

    /// Whether the preamble declares `root = true`, stopping the search for
    /// files in parent directories.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.lines
            .iter()
            .take_while(|line| !matches!(line, Line::Section { .. }))
            .any(|line| matches!(line, Line::Pair { key, value, .. } if key == "root" && value == "true"))
    }

    /// The value of `property` in the `[*]` section, if set there.
    #[must_use]
    pub fn global(&self, property: EditorProperty) -> Option<&str> {
        let mut in_global = false;
        let mut found = None;
        for line in &self.lines {
            match line {
                Line::Section { glob, .. } => in_global = glob == "*",
                Line::Pair { key, value, .. } if in_global && key == property.key() => {
                    found = Some(value.as_str());
                }
                _ => {}
            }
        }
        found
    }

    /// How many sections other than `[*]` the file has (shown as "edit the
    /// file for more").
    #[must_use]
    pub fn other_section_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| matches!(line, Line::Section { glob, .. } if glob != "*"))
            .count()
    }

    /// Sets (`Some`) or removes (`None`) `property` in the first `[*]`
    /// section, creating the section after the preamble when missing.
    /// Every other line is kept.
    pub fn set_global(&mut self, property: EditorProperty, value: Option<&str>) {
        let key = property.key();
        let new_pair = value.map(|value| Line::Pair {
            raw: format!("{key} = {value}"),
            key: key.to_owned(),
            value: value.to_owned(),
        });
        let Some(start) = self
            .lines
            .iter()
            .position(|line| matches!(line, Line::Section { glob, .. } if glob == "*"))
        else {
            if let Some(pair) = new_pair {
                self.append_global_section(pair);
            }
            return;
        };
        let end = self.lines[start + 1..]
            .iter()
            .position(|line| matches!(line, Line::Section { .. }))
            .map_or(self.lines.len(), |offset| start + 1 + offset);
        let existing: Vec<usize> = (start + 1..end)
            .filter(|&index| matches!(&self.lines[index], Line::Pair { key: k, .. } if k == key))
            .collect();
        // Remove all but the first occurrence, back to front.
        for &index in existing.iter().skip(1).rev() {
            self.lines.remove(index);
        }
        match (existing.first(), new_pair) {
            (Some(&index), Some(pair)) => self.lines[index] = pair,
            (Some(&index), None) => {
                self.lines.remove(index);
            }
            (None, Some(pair)) => {
                // Insert after the section's last pair, before trailing blanks.
                let mut insert_at = end;
                while insert_at > start + 1
                    && matches!(&self.lines[insert_at - 1], Line::Other(raw) if raw.trim().is_empty())
                {
                    insert_at -= 1;
                }
                self.lines.insert(insert_at, pair);
            }
            (None, None) => {}
        }
    }

    fn append_global_section(&mut self, pair: Line) {
        // Place `[*]` before the first section so more specific sections,
        // which come later, still win.
        let first_section = self
            .lines
            .iter()
            .position(|line| matches!(line, Line::Section { .. }));
        let block = [
            Line::Section {
                raw: "[*]".to_owned(),
                glob: "*".to_owned(),
            },
            pair,
            Line::Other(String::new()),
        ];
        match first_section {
            Some(index) => {
                for (offset, line) in block.into_iter().enumerate() {
                    self.lines.insert(index + offset, line);
                }
            }
            None => {
                if self
                    .lines
                    .last()
                    .is_some_and(|line| !matches!(line, Line::Other(raw) if raw.trim().is_empty()))
                {
                    self.lines.push(Line::Other(String::new()));
                }
                self.lines.extend(block.into_iter().take(2));
            }
        }
        self.trailing_newline = true;
    }

    /// Applies this file's matching sections to `rules`, in file order.
    /// `relative_path` uses `/` and is relative to this file's directory.
    fn apply_to(&self, relative_path: &str, rules: &mut EditorRules) {
        let mut matching = false;
        for line in &self.lines {
            match line {
                Line::Section { glob, .. } => matching = section_matches(glob, relative_path),
                Line::Pair { key, value, .. } if matching => rules.apply(key, value),
                _ => {}
            }
        }
    }
}

fn parse_line(raw: &str) -> Line {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
        return Line::Other(raw.to_owned());
    }
    if let Some(inner) = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return Line::Section {
            raw: raw.to_owned(),
            glob: inner.to_owned(),
        };
    }
    if let Some((key, value)) = trimmed.split_once('=') {
        let key = key.trim();
        if !key.is_empty() {
            return Line::Pair {
                raw: raw.to_owned(),
                key: key.to_ascii_lowercase(),
                value: value.trim().to_ascii_lowercase(),
            };
        }
    }
    Line::Other(raw.to_owned())
}

/// Whether a section glob matches `path` (relative to the file's directory).
/// A glob without `/` matches the file name in any directory.
fn section_matches(glob: &str, path: &str) -> bool {
    let pattern = if glob.contains('/') {
        glob.strip_prefix('/').unwrap_or(glob).to_owned()
    } else {
        format!("**/{glob}")
    };
    let glob = Glob::new(&pattern);
    // `**/name` must also match `name` at the top level.
    glob.matches(path) || (!path.contains('/') && glob.matches(&format!("/{path}")))
}

/// An `.editorconfig` together with the directory it sits in, relative to
/// the repository root (`""` for the root, otherwise `dir/sub`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedEditorConfig {
    /// Directory of the file, `/`-separated, relative to the repository.
    pub directory: String,
    /// The parsed file.
    pub file: EditorConfigFile,
}

/// Resolves the rules for `path` (relative to the repository, `/`-separated)
/// from the `.editorconfig` files in its directory and its ancestors.
/// Files closer to `path` win; a `root = true` file hides those above it.
#[must_use]
pub fn resolve_rules(files: &[LocatedEditorConfig], path: &str) -> EditorRules {
    let mut applicable: Vec<&LocatedEditorConfig> = files
        .iter()
        .filter(|located| is_ancestor(&located.directory, path))
        .collect();
    // Deepest first, to find the nearest root.
    applicable.sort_by_key(|located| std::cmp::Reverse(depth(&located.directory)));
    if let Some(root) = applicable.iter().position(|located| located.file.is_root()) {
        applicable.truncate(root + 1);
    }
    let mut rules = EditorRules::default();
    for located in applicable.iter().rev() {
        let relative = if located.directory.is_empty() {
            path
        } else {
            &path[located.directory.len() + 1..]
        };
        located.file.apply_to(relative, &mut rules);
    }
    rules
}

fn depth(directory: &str) -> usize {
    if directory.is_empty() {
        0
    } else {
        directory.split('/').count()
    }
}

fn is_ancestor(directory: &str, path: &str) -> bool {
    directory.is_empty()
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_file(text: &str) -> Vec<LocatedEditorConfig> {
        vec![LocatedEditorConfig {
            directory: String::new(),
            file: EditorConfigFile::parse(text),
        }]
    }

    #[test]
    fn default_file_is_root_and_resolves_expected_rules() {
        let files = root_file(DEFAULT_EDITOR_CONFIG);
        assert!(files[0].file.is_root());
        let rules = resolve_rules(&files, "src/main.rs");
        assert_eq!(rules.charset, Some(Charset::Utf8));
        assert_eq!(rules.trim_trailing_whitespace, Some(true));
        assert_eq!(rules.insert_final_newline, Some(true));
        let markdown = resolve_rules(&files, "docs/readme.md");
        assert_eq!(markdown.trim_trailing_whitespace, Some(false));
    }

    #[test]
    fn later_sections_override_earlier_ones() {
        let files = root_file("[*]\nindent_size = 4\n[*.py]\nindent_size = 2\n");
        assert_eq!(resolve_rules(&files, "a.py").indent_size, Some(2));
        assert_eq!(resolve_rules(&files, "a.rs").indent_size, Some(4));
    }

    #[test]
    fn globs_with_slash_are_anchored_to_the_file_directory() {
        let files =
            root_file("[lib/**.js]\nindent_style = tab\n[/top.txt]\nmax_line_length = 80\n");
        assert_eq!(
            resolve_rules(&files, "lib/a/b.js").indent_style,
            Some(IndentStyle::Tab)
        );
        assert_eq!(resolve_rules(&files, "src/lib/b.js").indent_style, None);
        assert_eq!(resolve_rules(&files, "top.txt").max_line_length, Some(80));
        assert_eq!(resolve_rules(&files, "x/top.txt").max_line_length, None);
    }

    #[test]
    fn nested_files_override_and_root_stops_the_search() {
        let files = vec![
            LocatedEditorConfig {
                directory: String::new(),
                file: EditorConfigFile::parse("root = true\n[*]\nindent_size = 4\ntab_width = 8\n"),
            },
            LocatedEditorConfig {
                directory: "web".to_owned(),
                file: EditorConfigFile::parse("[*]\nindent_size = 2\n"),
            },
            LocatedEditorConfig {
                directory: "vendor".to_owned(),
                file: EditorConfigFile::parse("root = true\n[*.c]\nindent_style = tab\n"),
            },
        ];
        let web = resolve_rules(&files, "web/app.js");
        assert_eq!(web.indent_size, Some(2));
        assert_eq!(web.tab_width, Some(8));
        let vendor = resolve_rules(&files, "vendor/x.c");
        assert_eq!(vendor.indent_style, Some(IndentStyle::Tab));
        assert_eq!(
            vendor.tab_width, None,
            "root file hides the repository root"
        );
        // `webby/` is not inside `web/`.
        assert_eq!(resolve_rules(&files, "webby/a.js").indent_size, Some(4));
    }

    #[test]
    fn unset_and_off_clear_values() {
        let files = root_file(
            "[*]\nmax_line_length = 100\ncharset = latin1\n[*.txt]\nmax_line_length = off\ncharset = unset\n",
        );
        let rules = resolve_rules(&files, "a.txt");
        assert_eq!(rules.max_line_length, None);
        assert_eq!(rules.charset, None);
    }

    #[test]
    fn all_values_are_understood() {
        let files = root_file(
            "[*]\nindent_style = space\nend_of_line = crlf\ncharset = utf-8-bom\n[*.a]\nend_of_line = cr\ncharset = utf-16be\n[*.b]\nend_of_line = lf\ncharset = utf-16le\nindent_style = unset\nend_of_line = unset\ntrim_trailing_whitespace = unset\n",
        );
        let any = resolve_rules(&files, "x");
        assert_eq!(any.indent_style, Some(IndentStyle::Space));
        assert_eq!(any.end_of_line, Some(EndOfLine::CrLf));
        assert_eq!(any.charset, Some(Charset::Utf8Bom));
        let a = resolve_rules(&files, "x.a");
        assert_eq!(a.end_of_line, Some(EndOfLine::Cr));
        assert_eq!(a.charset, Some(Charset::Utf16Be));
        let b = resolve_rules(&files, "x.b");
        assert_eq!(b.charset, Some(Charset::Utf16Le));
        assert_eq!(b.indent_style, None);
        assert_eq!(b.end_of_line, None);
    }

    #[test]
    fn invalid_values_keep_the_previous_value() {
        let files = root_file(
            "[*]\nindent_size = 2\nend_of_line = lf\n[*.x]\nindent_size = huge\nend_of_line = weird\ninsert_final_newline = maybe\n",
        );
        let rules = resolve_rules(&files, "a.x");
        assert_eq!(rules.indent_size, Some(2));
        assert_eq!(rules.end_of_line, Some(EndOfLine::Lf));
        assert_eq!(rules.insert_final_newline, None);
    }

    #[test]
    fn tab_width_falls_back_to_indent_size_then_default() {
        let mut rules = EditorRules::default();
        assert_eq!(rules.effective_tab_width(), DEFAULT_TAB_WIDTH);
        rules.indent_size = Some(2);
        assert_eq!(rules.effective_tab_width(), 2);
        rules.tab_width = Some(8);
        assert_eq!(rules.effective_tab_width(), 8);
    }

    #[test]
    fn indent_size_tab_uses_tab_width() {
        let files = root_file("[*]\ntab_width = 3\nindent_size = tab\n");
        assert_eq!(resolve_rules(&files, "a").indent_size, Some(3));
    }

    #[test]
    fn keys_and_values_are_case_insensitive_and_comments_ignored() {
        let files = root_file(
            "; comment\n# another\nROOT = TRUE\n[*]\nIndent_Style = TAB\nnot a pair\n= nokey\n",
        );
        assert!(files[0].file.is_root());
        assert_eq!(
            resolve_rules(&files, "a").indent_style,
            Some(IndentStyle::Tab)
        );
    }

    #[test]
    fn root_after_a_section_does_not_count() {
        let file = EditorConfigFile::parse("[*]\nroot = true\n");
        assert!(!file.is_root());
    }

    #[test]
    fn text_round_trips_unchanged() {
        for text in [DEFAULT_EDITOR_CONFIG, "", "[*]\n  indent_size=2  ", "a\n\n"] {
            assert_eq!(EditorConfigFile::parse(text).to_text(), text);
        }
    }

    #[test]
    fn bom_is_dropped() {
        let file = EditorConfigFile::parse("\u{feff}root = true\n");
        assert!(file.is_root());
        assert_eq!(file.to_text(), "root = true\n");
    }

    #[test]
    fn set_global_replaces_in_place_and_keeps_comments() {
        let mut file = EditorConfigFile::parse(DEFAULT_EDITOR_CONFIG);
        file.set_global(EditorProperty::Charset, Some("latin1"));
        let text = file.to_text();
        assert!(text.contains("charset = latin1\ninsert_final_newline"));
        assert!(text.contains("# Two trailing spaces"));
        assert_eq!(file.global(EditorProperty::Charset), Some("latin1"));
    }

    #[test]
    fn set_global_appends_new_keys_before_blank_lines() {
        let mut file = EditorConfigFile::parse(DEFAULT_EDITOR_CONFIG);
        file.set_global(EditorProperty::IndentSize, Some("2"));
        let text = file.to_text();
        assert!(
            text.contains("trim_trailing_whitespace = true\nindent_size = 2\n\n[*.md]"),
            "{text}"
        );
    }

    #[test]
    fn set_global_removes_keys_and_duplicates() {
        let mut file =
            EditorConfigFile::parse("[*]\ncharset = utf-8\ncharset = latin1\nindent_size = 2\n");
        file.set_global(EditorProperty::Charset, Some("utf-16le"));
        assert_eq!(file.to_text(), "[*]\ncharset = utf-16le\nindent_size = 2\n");
        file.set_global(EditorProperty::Charset, None);
        assert_eq!(file.to_text(), "[*]\nindent_size = 2\n");
        file.set_global(EditorProperty::TabWidth, None);
        assert_eq!(file.to_text(), "[*]\nindent_size = 2\n");
    }

    #[test]
    fn set_global_creates_the_section_before_other_sections() {
        let mut file = EditorConfigFile::parse("root = true\n\n[*.md]\nindent_size = 2\n");
        file.set_global(EditorProperty::IndentSize, Some("4"));
        assert_eq!(
            file.to_text(),
            "root = true\n\n[*]\nindent_size = 4\n\n[*.md]\nindent_size = 2\n"
        );
        let rules = resolve_rules(
            &[LocatedEditorConfig {
                directory: String::new(),
                file,
            }],
            "a.md",
        );
        assert_eq!(rules.indent_size, Some(2));
    }

    #[test]
    fn set_global_creates_the_section_in_an_empty_file() {
        let mut file = EditorConfigFile::parse("root = true");
        file.set_global(EditorProperty::EndOfLine, Some("lf"));
        assert_eq!(file.to_text(), "root = true\n\n[*]\nend_of_line = lf\n");
        let mut empty = EditorConfigFile::parse("");
        empty.set_global(EditorProperty::EndOfLine, None);
        assert_eq!(empty.to_text(), "");
        empty.set_global(EditorProperty::EndOfLine, Some("lf"));
        assert_eq!(empty.to_text(), "[*]\nend_of_line = lf\n");
    }

    #[test]
    fn other_sections_are_counted() {
        let file = EditorConfigFile::parse(DEFAULT_EDITOR_CONFIG);
        assert_eq!(file.other_section_count(), 1);
    }

    #[test]
    fn property_values_are_validated() {
        assert_eq!(
            EditorProperty::IndentStyle.normalize("TAB").as_deref(),
            Ok("tab")
        );
        assert_eq!(
            EditorProperty::IndentStyle.normalize("4"),
            Err(EditorValueError::UnknownChoice)
        );
        assert_eq!(
            EditorProperty::IndentSize.normalize("tab").as_deref(),
            Ok("tab")
        );
        assert_eq!(
            EditorProperty::IndentSize.normalize(" 02 ").as_deref(),
            Ok("2")
        );
        assert_eq!(
            EditorProperty::TabWidth.normalize("0"),
            Err(EditorValueError::InvalidNumber)
        );
        assert_eq!(
            EditorProperty::MaxLineLength.normalize("off").as_deref(),
            Ok("off")
        );
        assert_eq!(
            EditorProperty::MaxLineLength.normalize("1000"),
            Err(EditorValueError::InvalidNumber)
        );
        for property in EditorProperty::ALL {
            assert!(!property.key().is_empty());
        }
        assert!(!EditorValueError::InvalidNumber.to_string().is_empty());
        assert!(!EditorValueError::UnknownChoice.to_string().is_empty());
    }
}
