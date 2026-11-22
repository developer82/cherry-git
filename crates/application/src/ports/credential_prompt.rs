//! Port asking the user for credentials git or ssh needs.

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    /// A user name (shown while typed).
    Username,
    /// A password or access token (hidden while typed).
    Password,
    /// The passphrase of an SSH key (hidden while typed).
    Passphrase,
    /// A yes/no question, e.g. trusting an unknown SSH host key.
    Confirm,
}

impl CredentialKind {
    /// Whether the answer must be hidden while typed.
    #[must_use]
    pub fn is_secret(self) -> bool {
        matches!(self, Self::Password | Self::Passphrase)
    }
}

/// A question from git or ssh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialRequest {
    /// What is asked.
    pub kind: CredentialKind,
    /// The prompt text git or ssh wrote (e.g. `Password for
    /// 'https://host': `); shown to the user as is.
    pub prompt: String,
}

/// Asks the user and waits for the answer.
///
/// Called from a background thread while git runs; implementations block
/// until the user answers. Answers must never be logged.
pub trait CredentialPrompt: Send + Sync {
    /// The user's answer, or `None` if they cancelled. For
    /// [`CredentialKind::Confirm`] the answer is `yes` or `no`.
    fn ask(&self, request: &CredentialRequest) -> Option<String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_and_passphrases_are_secret() {
        assert!(CredentialKind::Password.is_secret());
        assert!(CredentialKind::Passphrase.is_secret());
        assert!(!CredentialKind::Username.is_secret());
        assert!(!CredentialKind::Confirm.is_secret());
    }
}
