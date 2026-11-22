//! Classifies failed git commands from their error output.
//!
//! Commands that need this run with `LANGUAGE=en` (see
//! [`super::GitCli::operation_env`]), so git's messages are in English.
//! Locale-independent checks (exit codes, unmerged files, porcelain
//! output) are preferred where git offers them.

use cherry_git_application::GitError;

/// Phrases git, its credential helpers, and ssh write when authentication
/// fails or no credentials were given.
const AUTHENTICATION_FAILURES: &[&str] = &[
    "authentication failed",
    "could not read username",
    "could not read password",
    "permission denied (publickey",
    "terminal prompts disabled",
    "invalid username or password",
    "http basic: access denied",
    "the requested url returned error: 401",
    "the requested url returned error: 403",
    "host key verification failed",
];

/// The error for `command` failing with error output `stderr`.
pub(crate) fn classify_failure(command: &str, stderr: &str) -> GitError {
    let lower = stderr.to_lowercase();
    if AUTHENTICATION_FAILURES
        .iter()
        .any(|phrase| lower.contains(phrase))
    {
        return GitError::AuthenticationFailed {
            message: stderr.to_owned(),
        };
    }
    if lower.contains("[rejected]")
        || lower.contains("non-fast-forward")
        || lower.contains("fetch first")
        || lower.contains("stale info")
    {
        return GitError::Rejected {
            message: stderr.to_owned(),
        };
    }
    GitError::CommandFailed {
        command: command.to_owned(),
        message: stderr.to_owned(),
    }
}

/// Whether `git push --porcelain` output reports a rejected ref (a line
/// starting with `!`).
pub(crate) fn push_was_rejected(porcelain: &str) -> bool {
    porcelain.lines().any(|line| line.starts_with('!'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authentication_failures_are_recognized() {
        for stderr in [
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://x'",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "git@github.com: Permission denied (publickey).",
            "Host key verification failed.",
            "fatal: unable to access 'x': The requested URL returned error: 403",
        ] {
            assert!(
                matches!(
                    classify_failure("fetch", stderr),
                    GitError::AuthenticationFailed { .. }
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn rejected_pushes_are_recognized() {
        let stderr = " ! [rejected]        main -> main (fetch first)\nerror: failed to push";
        assert!(matches!(
            classify_failure("push", stderr),
            GitError::Rejected { .. }
        ));
        assert!(matches!(
            classify_failure("push", "! [rejected] main -> main (stale info)"),
            GitError::Rejected { .. }
        ));
    }

    #[test]
    fn other_failures_keep_the_command() {
        match classify_failure("merge", "fatal: refusing to merge unrelated histories") {
            GitError::CommandFailed { command, message } => {
                assert_eq!(command, "merge");
                assert!(message.contains("unrelated"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn porcelain_rejections_start_with_a_bang() {
        assert!(push_was_rejected(
            "To x\n!\trefs/heads/main:refs/heads/main\t[rejected] (non-fast-forward)\nDone\n"
        ));
        assert!(!push_was_rejected(
            "To x\n \trefs/heads/main:refs/heads/main\tabc..def\nDone\n"
        ));
    }
}
