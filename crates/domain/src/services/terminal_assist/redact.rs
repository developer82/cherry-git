//! Masking likely secrets in text before it leaves the computer.

/// What replaces a masked secret.
pub const REDACTED: &str = "[REDACTED]";

/// Prefixes of well-known access token formats.
const TOKEN_PREFIXES: [&str; 13] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "sk-",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "ASIA",
    "AIza",
];

/// Characters a token needs after its prefix to count as one.
const MIN_TOKEN_TAIL: usize = 16;

/// Words that mark the value after `=` or `:` as secret.
const SECRET_KEYS: [&str; 8] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "private_key",
];

/// `text` with likely secrets replaced by [`REDACTED`]: access tokens,
/// values of password/secret/token settings, bearer credentials, passwords
/// in URLs, and private key blocks.
#[must_use]
pub fn redact_secrets(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut in_private_key = false;
    for line in text.split_inclusive('\n') {
        if line.contains("-----BEGIN") && line.contains("PRIVATE KEY") {
            in_private_key = true;
            output.push_str(REDACTED);
            if line.ends_with('\n') {
                output.push('\n');
            }
            continue;
        }
        if in_private_key {
            if line.contains("-----END") {
                in_private_key = false;
            }
            continue;
        }
        output.push_str(&redact_line(line));
    }
    output
}

/// Masks the secrets of one line (whitespace is kept as is).
fn redact_line(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut previous_word = "";
    let mut rest = line;
    while !rest.is_empty() {
        let space_end = rest
            .find(|character: char| !character.is_whitespace())
            .unwrap_or(rest.len());
        output.push_str(&rest[..space_end]);
        rest = &rest[space_end..];
        if rest.is_empty() {
            break;
        }
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..word_end];
        if previous_word.eq_ignore_ascii_case("bearer")
            || previous_word.eq_ignore_ascii_case("basic")
        {
            output.push_str(REDACTED);
        } else {
            output.push_str(&redact_word(word));
        }
        previous_word = word;
        rest = &rest[word_end..];
    }
    output
}

/// Masks a secret inside one whitespace-free word.
fn redact_word(word: &str) -> String {
    if let Some(masked) = redact_assignment(word) {
        return masked;
    }
    if let Some(masked) = redact_url_password(word) {
        return masked;
    }
    redact_tokens(word)
}

/// `key=value` or `key:value` where the key names a secret.
fn redact_assignment(word: &str) -> Option<String> {
    let separator = word.find(['=', ':'])?;
    let key = word[..separator]
        .trim_start_matches(['-', '"', '\''])
        .trim_end_matches(['"', '\''])
        .to_ascii_lowercase();
    let value = &word[separator + 1..];
    let is_secret = SECRET_KEYS.iter().any(|secret| key.ends_with(secret));
    if !is_secret || value.trim_matches(['"', '\'']).is_empty() || value.starts_with("//") {
        return None;
    }
    Some(format!("{}{REDACTED}", &word[..=separator]))
}

/// `scheme://user:password@host…`.
fn redact_url_password(word: &str) -> Option<String> {
    let scheme_end = word.find("://")? + 3;
    let authority = &word[scheme_end..];
    let at = authority.find('@')?;
    let colon = authority[..at].find(':')?;
    if authority[..at].contains('/') {
        return None;
    }
    let password_start = scheme_end + colon + 1;
    let password_end = scheme_end + at;
    Some(format!(
        "{}{REDACTED}{}",
        &word[..password_start],
        &word[password_end..]
    ))
}

/// Replaces well-known token formats anywhere in `word`.
fn redact_tokens(word: &str) -> String {
    let mut output = String::with_capacity(word.len());
    let mut index = 0;
    while index < word.len() {
        let rest = &word[index..];
        let at_boundary = word[..index]
            .chars()
            .next_back()
            .is_none_or(|before| !is_token_char(before));
        let token_length = at_boundary
            .then(|| {
                TOKEN_PREFIXES.iter().find_map(|prefix| {
                    let tail = rest.strip_prefix(prefix)?;
                    let tail_length = tail
                        .find(|character: char| !is_token_char(character))
                        .unwrap_or(tail.len());
                    (tail_length >= MIN_TOKEN_TAIL).then_some(prefix.len() + tail_length)
                })
            })
            .flatten();
        if let Some(length) = token_length {
            output.push_str(REDACTED);
            index += length;
        } else if let Some(character) = rest.chars().next() {
            output.push(character);
            index += character.len_utf8();
        }
    }
    output
}

fn is_token_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || character == '-'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_text_is_unchanged() {
        let text = "On branch main\nYour branch is up to date with 'origin/main'.\n  modified: src/lib.rs\n";
        assert_eq!(redact_secrets(text), text);
    }

    #[test]
    fn access_tokens_are_masked() {
        assert_eq!(
            redact_secrets("token ghp_abcdefghijklmnopqrstuvwxyz0123 used"),
            "token [REDACTED] used"
        );
        assert_eq!(
            redact_secrets("export KEY=sk-ant-api03-abcdefghijklmnopqrstuv"),
            "export KEY=[REDACTED]"
        );
        assert_eq!(redact_secrets("aws AKIAABCDEFGHIJKLMNOP"), "aws [REDACTED]");
    }

    #[test]
    fn short_or_embedded_prefixes_are_not_tokens() {
        assert_eq!(redact_secrets("sk-short"), "sk-short");
        assert_eq!(
            redact_secrets("task-abcdefghijklmnopqrstu"),
            "task-abcdefghijklmnopqrstu"
        );
    }

    #[test]
    fn secret_assignments_are_masked() {
        assert_eq!(
            redact_secrets("DB_PASSWORD=hunter2 PORT=5432"),
            "DB_PASSWORD=[REDACTED] PORT=5432"
        );
        assert_eq!(redact_secrets("--api_key=abc123"), "--api_key=[REDACTED]");
        assert_eq!(redact_secrets("token:\"abc\""), "token:[REDACTED]");
        assert_eq!(redact_secrets("password="), "password=");
    }

    #[test]
    fn bearer_credentials_are_masked() {
        assert_eq!(
            redact_secrets("Authorization: Bearer abc.def.ghi"),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            redact_secrets("Authorization: Basic dXNlcjpwYXNz"),
            "Authorization: Basic [REDACTED]"
        );
    }

    #[test]
    fn url_passwords_are_masked() {
        assert_eq!(
            redact_secrets("remote https://me:s3cret@github.com/a/b.git"),
            "remote https://me:[REDACTED]@github.com/a/b.git"
        );
        assert_eq!(
            redact_secrets("https://github.com/a/b.git"),
            "https://github.com/a/b.git"
        );
        assert_eq!(
            redact_secrets("ssh://git@host/a:b@c"),
            "ssh://git@host/a:b@c"
        );
    }

    #[test]
    fn private_key_blocks_are_masked() {
        let text = "before\n-----BEGIN OPENSSH PRIVATE KEY-----\nabc\ndef\n-----END OPENSSH PRIVATE KEY-----\nafter\n";
        assert_eq!(redact_secrets(text), "before\n[REDACTED]\nafter\n");
    }

    #[test]
    fn whitespace_is_preserved() {
        assert_eq!(redact_secrets("  a\t b  "), "  a\t b  ");
        assert_eq!(redact_secrets(""), "");
    }
}
