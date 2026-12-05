//! Application-wide constants.

/// Stable, machine-readable application identifier.
///
/// Used for log targets and, later, for per-user data/config directory names.
pub const APP_ID: &str = "cherry-git";

/// The product name shown to users.
pub const APP_NAME: &str = "Cherry Git";

/// The GitHub repository (`owner/name`) whose releases update the
/// application. Its issue tracker takes bug reports and feature requests.
pub const RELEASES_REPOSITORY: &str = "developer82/cherry-git";

/// The official website.
pub const WEBSITE_URL: &str = "http://cherrygit.susita.com";

/// The copyright holder (developer) named in the About dialog and the
/// license.
pub const COPYRIGHT_HOLDER: &str = "Ophir Oren";

/// The year(s) of the copyright notice.
pub const COPYRIGHT_YEAR: &str = "2026";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_repository_is_owner_and_name() {
        let (owner, name) = RELEASES_REPOSITORY.split_once('/').unwrap();
        assert!(!owner.is_empty() && !name.is_empty() && !name.contains('/'));
    }

    #[test]
    fn about_metadata_is_present() {
        assert!(!APP_NAME.is_empty());
        assert!(WEBSITE_URL.starts_with("http"));
        assert!(!COPYRIGHT_HOLDER.is_empty());
        assert_eq!(COPYRIGHT_YEAR.len(), 4);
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
