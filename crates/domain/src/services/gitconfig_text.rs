//! Small helpers for Cherry Git's own sections of a shared `.gitconfig`:
//! reading section headers, quoting values, and replacing whole sections
//! while keeping every other line as written.

/// The lowercase section name if `line` is a section header
/// (`[section]`, `[section "sub"]`, or the old `[section.sub]`).
pub(crate) fn section_name(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix('[')?;
    let end = rest.find([']', ' ', '\t', '"', '.'])?;
    Some(rest[..end].to_ascii_lowercase())
}

/// `text` without `prefix`, compared ignoring ASCII case.
pub(crate) fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// A git config value in double quotes, escaping `"` and `\`, so `#`, `;`
/// and surrounding spaces survive.
pub(crate) fn quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// `gitconfig` with every section named in `sections` (lowercase) removed
/// and `replacement` appended. Other lines are kept as written; trailing
/// blank lines before the replacement are dropped.
pub(crate) fn replace_sections(gitconfig: &str, sections: &[&str], replacement: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut dropping = false;
    for line in gitconfig.lines() {
        if let Some(section) = section_name(line) {
            dropping = sections.contains(&section.as_str());
        }
        if !dropping {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(replacement);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_names_are_lowercased_without_subsections() {
        assert_eq!(section_name("[Pull]").as_deref(), Some("pull"));
        assert_eq!(
            section_name("  [cherrygit-link \"JIRA\"]").as_deref(),
            Some("cherrygit-link")
        );
        assert_eq!(section_name("[branch.main]").as_deref(), Some("branch"));
        assert_eq!(section_name("\trebase = true"), None);
        assert_eq!(section_name("[unterminated"), None);
    }

    #[test]
    fn prefixes_match_ignoring_case() {
        assert_eq!(
            strip_prefix_ignore_case("CherryGit.x", "cherrygit."),
            Some("x")
        );
        assert_eq!(strip_prefix_ignore_case("other.x", "cherrygit."), None);
        assert_eq!(strip_prefix_ignore_case("c", "cherrygit."), None);
    }

    #[test]
    fn quoting_escapes_quotes_backslashes_and_controls() {
        assert_eq!(quote("a\"b\\c\nd\te"), "\"a\\\"b\\\\c\\nd\\te\"");
        assert_eq!(quote("# not a comment"), "\"# not a comment\"");
    }

    #[test]
    fn replacing_keeps_other_sections_and_appends() {
        let original = "[pull]\n\trebase = true\n[Old \"x\"]\n\tk = v\n[keep]\n\tk = v\n\n";
        assert_eq!(
            replace_sections(original, &["old"], "[old \"y\"]\n\tk = w\n"),
            "[pull]\n\trebase = true\n[keep]\n\tk = v\n[old \"y\"]\n\tk = w\n"
        );
        assert_eq!(replace_sections("[old]\n\tk = v\n", &["old"], ""), "");
    }
}
