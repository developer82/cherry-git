//! Glob patterns with EditorConfig semantics, used for `.editorconfig`
//! sections and for tag-folder patterns.
//!
//! Supported syntax:
//!
//! | Pattern        | Matches                                              |
//! |----------------|------------------------------------------------------|
//! | `*`            | any characters except `/`                            |
//! | `**`           | any characters, including `/`                        |
//! | `?`            | one character except `/`                             |
//! | `[abc]`, `[a-z]` | one character in the set (`[!…]` negates)          |
//! | `{one,two}`    | any of the comma-separated alternatives (nestable)   |
//! | `{1..10}`      | an integer in the range (inclusive, may be negative) |
//! | `\c`           | the literal character `c`                            |
//!
//! A `{` without a matching `}` or a `[` without a matching `]` is literal.

/// Upper bound on the number of brace alternatives a pattern may expand to,
/// so a hostile `.editorconfig` cannot make matching explode.
const MAX_ALTERNATIVES: usize = 256;

/// A compiled glob pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob {
    /// Brace-free alternatives; the glob matches if any one does.
    alternatives: Vec<Vec<Token>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(char),
    /// `?`
    AnyChar,
    /// `*`
    Star,
    /// `**`
    GlobStar,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Range {
        low: i64,
        high: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ClassItem {
    Char(char),
    Span(char, char),
}

impl Glob {
    /// Compiles `pattern`. Every text is a valid pattern: malformed syntax
    /// is matched literally.
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        let chars: Vec<char> = pattern.chars().collect();
        let alternatives = expand(&chars)
            .into_iter()
            .take(MAX_ALTERNATIVES)
            .map(|alternative| tokenize(&alternative))
            .collect();
        Self { alternatives }
    }

    /// Whether `text` matches the whole pattern.
    #[must_use]
    pub fn matches(&self, text: &str) -> bool {
        let text: Vec<char> = text.chars().collect();
        self.alternatives
            .iter()
            .any(|tokens| match_tokens(tokens, &text))
    }
}

/// One piece of a pattern before brace expansion.
#[derive(Debug, Clone)]
enum Piece {
    Char(char),
    /// An escaped character, kept escaped so tokenizing reads it literally.
    Escaped(char),
    /// A numeric range `{low..high}`, kept as a marker for the tokenizer.
    Range(i64, i64),
}

/// Expands `{a,b}` alternatives into brace-free piece lists.
fn expand(chars: &[char]) -> Vec<Vec<Piece>> {
    let mut results: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '\\' && index + 1 < chars.len() {
            for result in &mut results {
                result.push(Piece::Escaped(chars[index + 1]));
            }
            index += 2;
            continue;
        }
        if c == '['
            && let Some(end) = class_end(chars, index)
        {
            // Copy a character class through untouched so a `,` or `{`
            // inside it is not read as brace syntax.
            for result in &mut results {
                result.extend(chars[index..=end].iter().map(|&c| Piece::Char(c)));
            }
            index = end + 1;
            continue;
        }
        if c == '{'
            && let Some(end) = brace_end(chars, index)
        {
            let inner = &chars[index + 1..end];
            if let Some((low, high)) = numeric_range(inner) {
                for result in &mut results {
                    result.push(Piece::Range(low, high));
                }
            } else {
                let options = split_alternatives(inner);
                if options.len() < 2 {
                    // `{single}` or `{}` is literal in EditorConfig.
                    for result in &mut results {
                        result.extend(chars[index..=end].iter().map(|&c| Piece::Char(c)));
                    }
                } else {
                    let expanded: Vec<Vec<Piece>> =
                        options.iter().flat_map(|option| expand(option)).collect();
                    let mut next = Vec::new();
                    'outer: for result in &results {
                        for option in &expanded {
                            if next.len() >= MAX_ALTERNATIVES {
                                break 'outer;
                            }
                            let mut combined = result.clone();
                            combined.extend(option.iter().cloned());
                            next.push(combined);
                        }
                    }
                    results = next;
                }
            }
            index = end + 1;
            continue;
        }
        for result in &mut results {
            result.push(Piece::Char(c));
        }
        index += 1;
    }
    results
}

/// The index of the `]` closing the class that opens at `start`.
fn class_end(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start + 1;
    if chars.get(index) == Some(&'!') {
        index += 1;
    }
    // A `]` right after `[` or `[!` is a member, not the end.
    if chars.get(index) == Some(&']') {
        index += 1;
    }
    while index < chars.len() {
        match chars[index] {
            '\\' => index += 2,
            ']' => return Some(index),
            '/' => return None,
            _ => index += 1,
        }
    }
    None
}

/// The index of the `}` closing the brace that opens at `start`.
fn brace_end(chars: &[char], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut index = start;
    while index < chars.len() {
        match chars[index] {
            '\\' => index += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// Splits brace contents on top-level commas.
fn split_alternatives(inner: &[char]) -> Vec<Vec<char>> {
    let mut options = vec![Vec::new()];
    let mut depth = 0usize;
    let mut index = 0;
    while index < inner.len() {
        let c = inner[index];
        match c {
            '\\' if index + 1 < inner.len() => {
                if let Some(last) = options.last_mut() {
                    last.push(c);
                    last.push(inner[index + 1]);
                }
                index += 2;
                continue;
            }
            '[' => {
                if let Some(end) = class_end(inner, index) {
                    if let Some(last) = options.last_mut() {
                        last.extend_from_slice(&inner[index..=end]);
                    }
                    index = end + 1;
                    continue;
                }
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                options.push(Vec::new());
                index += 1;
                continue;
            }
            _ => {}
        }
        if let Some(last) = options.last_mut() {
            last.push(c);
        }
        index += 1;
    }
    options
}

/// Parses `low..high` (integers, either may be negative).
fn numeric_range(inner: &[char]) -> Option<(i64, i64)> {
    let text: String = inner.iter().collect();
    let (low, high) = text.split_once("..")?;
    let low: i64 = low.parse().ok()?;
    let high: i64 = high.parse().ok()?;
    Some((low.min(high), low.max(high)))
}

fn tokenize(pieces: &[Piece]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < pieces.len() {
        match pieces[index] {
            Piece::Escaped(c) => tokens.push(Token::Literal(c)),
            Piece::Range(low, high) => tokens.push(Token::Range { low, high }),
            Piece::Char('*') => {
                if matches!(pieces.get(index + 1), Some(Piece::Char('*'))) {
                    tokens.push(Token::GlobStar);
                    index += 1;
                } else {
                    tokens.push(Token::Star);
                }
            }
            Piece::Char('?') => tokens.push(Token::AnyChar),
            Piece::Char('[') => {
                if let Some((token, consumed)) = class_token(&pieces[index..]) {
                    tokens.push(token);
                    index += consumed;
                    continue;
                }
                tokens.push(Token::Literal('['));
            }
            Piece::Char(c) => tokens.push(Token::Literal(c)),
        }
        index += 1;
    }
    tokens
}

/// Reads a character class starting at `pieces[0] == '['`; returns the token
/// and how many pieces it used.
fn class_token(pieces: &[Piece]) -> Option<(Token, usize)> {
    let chars: Vec<char> = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Char(c) | Piece::Escaped(c) => *c,
            Piece::Range(..) => '\0',
        })
        .collect();
    let end = class_end(&chars, 0)?;
    let mut index = 1;
    let negated = chars.get(1) == Some(&'!');
    if negated {
        index += 1;
    }
    let mut items = Vec::new();
    while index < end {
        let mut c = chars[index];
        if c == '\\' && index + 1 < end {
            index += 1;
            c = chars[index];
        }
        if chars.get(index + 1) == Some(&'-') && index + 2 < end {
            items.push(ClassItem::Span(c, chars[index + 2]));
            index += 3;
        } else {
            items.push(ClassItem::Char(c));
            index += 1;
        }
    }
    Some((Token::Class { negated, items }, end + 1))
}

fn class_contains(items: &[ClassItem], c: char) -> bool {
    items.iter().any(|item| match *item {
        ClassItem::Char(member) => member == c,
        ClassItem::Span(low, high) => low <= c && c <= high,
    })
}

/// Backtracking match of `tokens` against all of `text`.
fn match_tokens(tokens: &[Token], text: &[char]) -> bool {
    let Some((first, rest)) = tokens.split_first() else {
        return text.is_empty();
    };
    match first {
        Token::Literal(c) => text.first() == Some(c) && match_tokens(rest, &text[1..]),
        Token::AnyChar => text.first().is_some_and(|&c| c != '/') && match_tokens(rest, &text[1..]),
        Token::Class { negated, items } => text.first().is_some_and(|&c| {
            c != '/' && class_contains(items, c) != *negated && match_tokens(rest, &text[1..])
        }),
        Token::Star => {
            let limit = text.iter().position(|&c| c == '/').unwrap_or(text.len());
            (0..=limit).any(|taken| match_tokens(rest, &text[taken..]))
        }
        Token::GlobStar => (0..=text.len()).any(|taken| match_tokens(rest, &text[taken..])),
        Token::Range { low, high } => {
            let sign = usize::from(text.first() == Some(&'-'));
            let digits = text[sign..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            (1..=digits).any(|length| {
                let number: String = text[..sign + length].iter().collect();
                number
                    .parse::<i64>()
                    .is_ok_and(|value| *low <= value && value <= *high)
                    && match_tokens(rest, &text[sign + length..])
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> bool {
        Glob::new(pattern).matches(text)
    }

    #[test]
    fn literal_patterns_match_only_themselves() {
        assert!(matches("Makefile", "Makefile"));
        assert!(!matches("Makefile", "makefile"));
        assert!(!matches("Makefile", "Makefile.am"));
        assert!(matches("", ""));
        assert!(!matches("", "a"));
    }

    #[test]
    fn star_stays_within_one_path_segment() {
        assert!(matches("*.rs", "main.rs"));
        assert!(matches("*.rs", ".rs"));
        assert!(!matches("*.rs", "src/main.rs"));
        assert!(matches("v1.*", "v1.2.3"));
        assert!(!matches("v1.*", "v2.0"));
    }

    #[test]
    fn globstar_crosses_segments() {
        assert!(matches("**.rs", "src/deep/main.rs"));
        assert!(matches("src/**/mod.rs", "src/a/b/mod.rs"));
        assert!(matches("release/**", "release/2026/v1"));
    }

    #[test]
    fn question_mark_matches_one_non_separator_char() {
        assert!(matches("v?", "v1"));
        assert!(!matches("v?", "v12"));
        assert!(!matches("a?b", "a/b"));
    }

    #[test]
    fn classes_match_sets_ranges_and_negation() {
        assert!(matches("[abc].txt", "b.txt"));
        assert!(!matches("[abc].txt", "d.txt"));
        assert!(matches("v[0-9]", "v7"));
        assert!(!matches("v[!0-9]", "v7"));
        assert!(matches("v[!0-9]", "vx"));
        assert!(matches("[]]", "]"));
        assert!(matches("[a\\-z]", "-"));
    }

    #[test]
    fn unclosed_class_is_literal() {
        assert!(matches("[abc", "[abc"));
        assert!(!matches("[abc", "a"));
    }

    #[test]
    fn braces_expand_alternatives_including_nested() {
        let glob = Glob::new("*.{js,ts,{c,h}pp}");
        assert!(glob.matches("a.js"));
        assert!(glob.matches("a.ts"));
        assert!(glob.matches("a.cpp"));
        assert!(glob.matches("a.hpp"));
        assert!(!glob.matches("a.rs"));
    }

    #[test]
    fn single_or_empty_braces_are_literal() {
        assert!(matches("{single}", "{single}"));
        assert!(matches("a{}", "a{}"));
        assert!(matches("{unclosed", "{unclosed"));
    }

    #[test]
    fn numeric_ranges_match_integers_in_range() {
        assert!(matches("v{1..12}", "v1"));
        assert!(matches("v{1..12}", "v12"));
        assert!(!matches("v{1..12}", "v13"));
        assert!(!matches("v{1..12}", "v0"));
        assert!(matches("x{-3..3}", "x-2"));
        assert!(matches("x{5..1}", "x3"));
        assert!(matches("v{1..9}.0", "v4.0"));
    }

    #[test]
    fn escapes_make_special_characters_literal() {
        assert!(matches("\\*.rs", "*.rs"));
        assert!(!matches("\\*.rs", "a.rs"));
        assert!(matches("a\\{b,c\\}", "a{b,c}"));
    }

    #[test]
    fn commas_inside_classes_are_not_alternatives() {
        assert!(matches("{[,a],b}", ","));
        assert!(matches("{[,a],b}", "b"));
    }

    #[test]
    fn alternative_explosion_is_bounded() {
        let pattern = "{a,b}".repeat(20);
        let glob = Glob::new(&pattern);
        assert!(glob.alternatives.len() <= MAX_ALTERNATIVES);
    }
}
