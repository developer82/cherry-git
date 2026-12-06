//! [`SyntaxHighlighter`] with syntect and the grammars bundled by
//! two-face (the set the `bat` tool uses).
//!
//! The grammars' TextMate scopes are mapped to the domain's few
//! [`SyntaxStyle`]s; no syntect color theme is used, so colors follow the
//! app's light and dark themes.

use std::sync::OnceLock;

use cherry_git_application::{CancellationToken, SyntaxHighlighter};
use cherry_git_domain::{HighlightedLine, SyntaxStyle};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

/// Highlights code with syntect. The grammars are loaded on first use
/// (tens of milliseconds) and shared by later calls.
#[derive(Debug, Default)]
pub struct SyntectHighlighter {
    syntaxes: OnceLock<SyntaxSet>,
}

impl SyntectHighlighter {
    /// Creates the highlighter; grammars load on first use.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn syntaxes(&self) -> &SyntaxSet {
        self.syntaxes.get_or_init(two_face::syntax::extra_newlines)
    }
}

/// The grammar for repository path `path` whose first line is
/// `first_line`, if one is known.
fn find_syntax<'a>(
    syntaxes: &'a SyntaxSet,
    path: &str,
    first_line: &str,
) -> Option<&'a SyntaxReference> {
    let name = path.rsplit('/').next().unwrap_or(path);
    syntaxes
        .find_syntax_by_extension(name)
        .or_else(|| {
            name.rsplit_once('.')
                .filter(|(stem, _)| !stem.is_empty())
                .and_then(|(_, extension)| syntaxes.find_syntax_by_extension(extension))
        })
        .or_else(|| syntaxes.find_syntax_by_first_line(first_line))
        .filter(|syntax| syntax.name != "Plain Text")
}

impl SyntaxHighlighter for SyntectHighlighter {
    fn highlight(
        &self,
        path: &str,
        text: &str,
        cancel: &CancellationToken,
    ) -> Option<Vec<HighlightedLine>> {
        let lines: Vec<&str> = text.split('\n').collect();
        let syntaxes = self.syntaxes();
        let Some(syntax) = find_syntax(syntaxes, path, lines.first().copied().unwrap_or_default())
        else {
            return Some(vec![HighlightedLine::default(); lines.len()]);
        };
        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let mut result = Vec::with_capacity(lines.len());
        let mut failed = false;
        let mut buffer = String::new();
        for line in &lines {
            if cancel.is_cancelled() {
                return None;
            }
            if failed {
                result.push(HighlightedLine::default());
                continue;
            }
            buffer.clear();
            buffer.push_str(line);
            buffer.push('\n');
            match highlight_line(&mut state, &mut stack, syntaxes, &buffer, line.len()) {
                Some(highlighted) => result.push(highlighted),
                None => {
                    // A grammar the regex engine cannot run: the rest of
                    // the file stays plain.
                    tracing::debug!(syntax = %syntax.name, "syntax highlighting stopped");
                    failed = true;
                    result.push(HighlightedLine::default());
                }
            }
        }
        Some(result)
    }
}

/// Styles one line (`buffer`, ending in `\n`; `len` bytes without it).
fn highlight_line(
    state: &mut ParseState,
    stack: &mut ScopeStack,
    syntaxes: &SyntaxSet,
    buffer: &str,
    len: usize,
) -> Option<HighlightedLine> {
    let ops = state.parse_line(buffer, syntaxes).ok()?;
    let mut line = HighlightedLine::default();
    let mut position = 0;
    for (offset, op) in ops {
        let offset = offset.min(len);
        if offset > position {
            line.push(position, offset, style_for(stack.as_slice()));
            position = offset;
        }
        stack.apply(&op).ok()?;
    }
    if len > position {
        line.push(position, len, style_for(stack.as_slice()));
    }
    Some(line)
}

/// The style of text inside `scopes` (outermost first): comments and
/// strings color everything inside them (except object keys), otherwise
/// the innermost scope with a style wins.
fn style_for(scopes: &[Scope]) -> SyntaxStyle {
    let names: Vec<String> = scopes.iter().map(|scope| scope.build_string()).collect();
    if names.iter().any(|name| name.starts_with("comment")) {
        return SyntaxStyle::Comment;
    }
    if names.iter().any(|name| {
        name.starts_with("meta.mapping.key") || name.starts_with("support.type.property-name")
    }) {
        return SyntaxStyle::Tag;
    }
    if names
        .iter()
        .any(|name| name.starts_with("string") && !name.starts_with("string.unquoted"))
    {
        return SyntaxStyle::String;
    }
    names
        .iter()
        .rev()
        .find_map(|name| scope_style(name))
        .unwrap_or(SyntaxStyle::Plain)
}

/// The style of one scope name, if it has one. Earlier prefixes win.
fn scope_style(name: &str) -> Option<SyntaxStyle> {
    const RULES: &[(&str, SyntaxStyle)] = &[
        ("invalid.illegal", SyntaxStyle::Invalid),
        ("constant.numeric", SyntaxStyle::Number),
        ("constant.character.escape", SyntaxStyle::String),
        ("constant", SyntaxStyle::Constant),
        ("support.constant", SyntaxStyle::Constant),
        ("variable.language", SyntaxStyle::Keyword),
        ("variable.other.constant", SyntaxStyle::Constant),
        ("keyword.operator.word", SyntaxStyle::Keyword),
        ("keyword.operator", SyntaxStyle::Operator),
        ("keyword", SyntaxStyle::Keyword),
        ("storage", SyntaxStyle::Keyword),
        ("entity.name.tag", SyntaxStyle::Tag),
        ("entity.other.attribute-name", SyntaxStyle::Attribute),
        ("meta.attribute", SyntaxStyle::Attribute),
        ("meta.annotation", SyntaxStyle::Attribute),
        ("meta.decorator", SyntaxStyle::Attribute),
        ("support.macro", SyntaxStyle::Attribute),
        ("entity.name.function.macro", SyntaxStyle::Attribute),
        ("entity.name.macro", SyntaxStyle::Attribute),
        ("entity.name.function", SyntaxStyle::Function),
        ("support.function", SyntaxStyle::Function),
        ("variable.function", SyntaxStyle::Function),
        ("entity.name", SyntaxStyle::Type),
        ("entity.other.inherited-class", SyntaxStyle::Type),
        ("support.type", SyntaxStyle::Type),
        ("support.class", SyntaxStyle::Type),
        ("markup.heading", SyntaxStyle::Heading),
        ("markup.bold", SyntaxStyle::Heading),
        ("markup.italic", SyntaxStyle::Heading),
        ("markup.raw", SyntaxStyle::String),
        ("markup.underline.link", SyntaxStyle::Function),
        ("markup.inserted", SyntaxStyle::String),
        ("markup.deleted", SyntaxStyle::Invalid),
        ("punctuation", SyntaxStyle::Punctuation),
    ];
    RULES
        .iter()
        .find(|(prefix, _)| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .map(|&(_, style)| style)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(path: &str, text: &str) -> Vec<Vec<(String, SyntaxStyle)>> {
        let highlighter = SyntectHighlighter::new();
        let lines = highlighter
            .highlight(path, text, &CancellationToken::new())
            .expect("not cancelled");
        lines
            .iter()
            .zip(text.split('\n'))
            .map(|(line, source)| {
                line.spans
                    .iter()
                    .map(|span| (source[span.start..span.end].to_owned(), span.style))
                    .collect()
            })
            .collect()
    }

    fn has(lines: &[Vec<(String, SyntaxStyle)>], text: &str, style: SyntaxStyle) -> bool {
        lines
            .iter()
            .flatten()
            .any(|(run, run_style)| run.contains(text) && *run_style == style)
    }

    #[test]
    fn rust_keywords_strings_and_comments_are_styled() {
        let lines = styles(
            "src/main.rs",
            "// hello\nfn main() {\n    let x = \"text\";\n    let n = 42;\n}\n",
        );
        assert_eq!(lines.len(), 6);
        assert!(has(&lines, "// hello", SyntaxStyle::Comment));
        assert!(has(&lines, "fn", SyntaxStyle::Keyword));
        assert!(has(&lines, "main", SyntaxStyle::Function));
        assert!(has(&lines, "\"text\"", SyntaxStyle::String));
        assert!(has(&lines, "42", SyntaxStyle::Number));
        assert!(lines[5].is_empty());
    }

    #[test]
    fn extra_grammars_are_available() {
        let toml = styles("Cargo.toml", "[package]\nname = \"x\"\n");
        assert!(has(&toml, "\"x\"", SyntaxStyle::String));
        let typescript = styles("app.ts", "const a: number = 1;\n");
        assert!(has(&typescript, "const", SyntaxStyle::Keyword));
    }

    #[test]
    fn json_keys_are_tags() {
        let lines = styles("a.json", "{\"key\": \"value\"}");
        assert!(has(&lines, "key", SyntaxStyle::Tag));
        assert!(has(&lines, "value", SyntaxStyle::String));
    }

    #[test]
    fn files_are_recognized_by_first_line() {
        let lines = styles("bin/run", "#!/bin/sh\necho hi # note\n");
        assert!(has(&lines, "# note", SyntaxStyle::Comment));
    }

    #[test]
    fn unknown_files_are_plain() {
        let lines = styles("notes.unknownext", "just text\nmore");
        assert_eq!(lines, vec![Vec::new(), Vec::new()]);
    }

    #[test]
    fn spans_never_cover_the_line_break() {
        let text = "let a = 1;\r\nlet b = 2;";
        let highlighter = SyntectHighlighter::new();
        let lines = highlighter
            .highlight("x.js", text, &CancellationToken::new())
            .expect("not cancelled");
        for (line, source) in lines.iter().zip(text.split('\n')) {
            assert!(line.spans.iter().all(|span| span.end <= source.len()));
        }
    }

    #[test]
    fn cancelled_highlighting_returns_nothing() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(
            SyntectHighlighter::new()
                .highlight("a.rs", "fn a() {}", &cancel)
                .is_none()
        );
    }

    #[test]
    fn scope_prefixes_match_whole_atoms() {
        assert_eq!(
            scope_style("keyword.control.rust"),
            Some(SyntaxStyle::Keyword)
        );
        assert_eq!(
            scope_style("keyword.operator.rust"),
            Some(SyntaxStyle::Operator)
        );
        assert_eq!(scope_style("constantly"), None);
        assert_eq!(scope_style("source.rust"), None);
    }
}
