//! Application-wide constants.

/// Stable, machine-readable application identifier.
///
/// Used for log targets and, later, for per-user data/config directory names.
pub const APP_ID: &str = "cherry-git";

#[cfg(test)]
mod tests {
    use super::*;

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
