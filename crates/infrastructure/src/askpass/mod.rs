//! In-app credential prompts for git and ssh ("askpass").
//!
//! Git and ssh ask for user names, passwords, and key passphrases by
//! running the program named in `GIT_ASKPASS` / `SSH_ASKPASS` with the
//! prompt as its argument and reading the answer from its output. Cherry
//! Git names its own executable: started that way (detected with
//! [`is_askpass_invocation`]), it runs [`client::run`], which forwards the
//! prompt over a loopback TCP connection to the [`AskpassServer`] inside
//! the running app. The server asks the user through the
//! [`CredentialPrompt`](cherry_git_application::CredentialPrompt) port.
//!
//! Security: the server listens on `127.0.0.1` only, and every request
//! must carry a random 256-bit token that only git processes started by
//! the app receive (in their environment). Answers are never logged.

pub mod client;
pub(crate) mod protocol;
mod server;

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use cherry_git_application::CredentialKind;

pub use server::AskpassServer;

/// Environment variable holding the server address (`127.0.0.1:<port>`).
pub const ENDPOINT_VARIABLE: &str = "CHERRY_GIT_ASKPASS_ENDPOINT";
/// Environment variable holding the request token.
pub const TOKEN_VARIABLE: &str = "CHERRY_GIT_ASKPASS_TOKEN";

/// Whether this process was started by git or ssh as the askpass helper.
#[must_use]
pub fn is_askpass_invocation() -> bool {
    std::env::var_os(ENDPOINT_VARIABLE).is_some()
}

/// What network git commands need in their environment to ask the app for
/// credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct AskpassEnvironment {
    /// The askpass helper: the app's own executable.
    pub program: PathBuf,
    /// Server address.
    pub endpoint: String,
    /// Request token.
    pub token: String,
}

impl fmt::Debug for AskpassEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AskpassEnvironment")
            .field("program", &self.program)
            .field("endpoint", &self.endpoint)
            .field("token", &"<hidden>")
            .finish()
    }
}

impl AskpassEnvironment {
    /// The variables to set: git's and ssh's askpass programs (ssh uses it
    /// even when started from a terminal), and the server address and
    /// token for the helper.
    #[must_use]
    pub fn variables(&self) -> Vec<(&'static str, OsString)> {
        vec![
            ("GIT_ASKPASS", self.program.clone().into_os_string()),
            ("SSH_ASKPASS", self.program.clone().into_os_string()),
            ("SSH_ASKPASS_REQUIRE", OsString::from("force")),
            (ENDPOINT_VARIABLE, OsString::from(&self.endpoint)),
            (TOKEN_VARIABLE, OsString::from(&self.token)),
        ]
    }

    /// The variables for a command that must not ask the user anything:
    /// the helper is still git's and ssh's askpass program (so neither
    /// falls back to another prompt), but with an empty server address, so
    /// it fails at once and git reports a failed authentication. The
    /// address stays set: it is what marks the process as the helper.
    #[must_use]
    pub fn denying_variables(&self) -> Vec<(&'static str, OsString)> {
        vec![
            ("GIT_ASKPASS", self.program.clone().into_os_string()),
            ("SSH_ASKPASS", self.program.clone().into_os_string()),
            ("SSH_ASKPASS_REQUIRE", OsString::from("force")),
            (ENDPOINT_VARIABLE, OsString::new()),
            (TOKEN_VARIABLE, OsString::new()),
        ]
    }
}

/// What a git or ssh prompt asks for. Unknown prompts are treated as
/// secrets.
#[must_use]
pub fn classify_prompt(prompt: &str) -> CredentialKind {
    let lower = prompt.to_lowercase();
    if lower.contains("(yes/no") || lower.contains("continue connecting") {
        CredentialKind::Confirm
    } else if lower.contains("passphrase") {
        CredentialKind::Passphrase
    } else if lower.starts_with("username") || lower.contains(" username") {
        CredentialKind::Username
    } else {
        CredentialKind::Password
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_are_classified() {
        let cases = [
            (
                "Username for 'https://github.com': ",
                CredentialKind::Username,
            ),
            (
                "Password for 'https://me@github.com': ",
                CredentialKind::Password,
            ),
            (
                "Enter passphrase for key '/home/me/.ssh/id_ed25519': ",
                CredentialKind::Passphrase,
            ),
            (
                "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
                CredentialKind::Confirm,
            ),
            ("Token: ", CredentialKind::Password),
        ];
        for (prompt, kind) in cases {
            assert_eq!(classify_prompt(prompt), kind, "{prompt}");
        }
    }

    #[test]
    fn environment_names_the_helper_and_hides_the_token() {
        let environment = AskpassEnvironment {
            program: PathBuf::from("/app/cherry-git"),
            endpoint: "127.0.0.1:5000".into(),
            token: "secret".into(),
        };
        let variables = environment.variables();
        let get = |name: &str| {
            variables
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(get("GIT_ASKPASS"), Some("/app/cherry-git".into()));
        assert_eq!(get("SSH_ASKPASS_REQUIRE"), Some("force".into()));
        assert_eq!(get(TOKEN_VARIABLE), Some("secret".into()));
        assert!(!format!("{environment:?}").contains("secret"));
    }

    #[test]
    fn denying_environment_keeps_the_helper_but_no_server() {
        let environment = AskpassEnvironment {
            program: PathBuf::from("/app/cherry-git"),
            endpoint: "127.0.0.1:5000".into(),
            token: "secret".into(),
        };
        let variables = environment.denying_variables();
        let get = |name: &str| {
            variables
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(get("GIT_ASKPASS"), Some("/app/cherry-git".into()));
        assert_eq!(get("SSH_ASKPASS"), Some("/app/cherry-git".into()));
        assert_eq!(get("SSH_ASKPASS_REQUIRE"), Some("force".into()));
        // Still set (it marks the helper process), but empty.
        assert_eq!(get(ENDPOINT_VARIABLE), Some(OsString::new()));
        assert_eq!(get(TOKEN_VARIABLE), Some(OsString::new()));
    }
}
