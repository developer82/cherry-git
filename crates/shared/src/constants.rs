//! Application-wide constants.

/// Stable, machine-readable application identifier.
///
/// Used for log targets and, later, for per-user data/config directory names.
pub const APP_ID: &str = "cherry-git";

/// The GitHub repository (`owner/name`) whose releases update the
/// application.
pub const RELEASES_REPOSITORY: &str = "developer82/cherry-git";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_repository_is_owner_and_name() {
        let (owner, name) = RELEASES_REPOSITORY.split_once('/').unwrap();
        assert!(!owner.is_empty() && !name.is_empty() && !name.contains('/'));
    }

    #[test]
    fn app_id_is_lowercase_kebab_case() {
        assert!(!APP_ID.is_empty());
        assert!(
            APP_ID
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit())
        );
    }
}
