//! Query returning the user's saved settings.

use std::sync::Arc;

use cherry_git_domain::UserSettings;

use crate::errors::ApplicationError;
use crate::ports::settings_store::SettingsStore;

/// Loads [`UserSettings`] from a [`SettingsStore`], using defaults when
/// nothing has been saved yet.
#[derive(Clone)]
pub struct LoadSettings {
    store: Arc<dyn SettingsStore>,
}

impl LoadSettings {
    /// Creates the query with an injected settings store.
    #[must_use]
    pub fn new(store: Arc<dyn SettingsStore>) -> Self {
        Self { store }
    }

    /// Executes the query.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::SettingsUnavailable`] if saved settings exist but
    /// cannot be read.
    pub fn execute(&self) -> Result<UserSettings, ApplicationError> {
        self.store
            .load()
            .map(Option::unwrap_or_default)
            .map_err(ApplicationError::SettingsUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io;

    use cherry_git_domain::ThemePreference;

    use super::*;
    use crate::ports::settings_store::SettingsStoreError;

    /// Hand-written fake returning a fixed load result.
    struct FakeStore(Result<Option<UserSettings>, io::ErrorKind>);

    impl SettingsStore for FakeStore {
        fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError> {
            self.0
                .clone()
                .map_err(|kind| Box::new(io::Error::from(kind)) as _)
        }

        fn save(&self, _: &UserSettings) -> Result<(), SettingsStoreError> {
            unreachable!("queries never save")
        }
    }

    fn query(result: Result<Option<UserSettings>, io::ErrorKind>) -> LoadSettings {
        LoadSettings::new(Arc::new(FakeStore(result)))
    }

    #[test]
    fn returns_saved_settings() {
        let saved = UserSettings::default().with_theme(ThemePreference::Light);
        assert_eq!(query(Ok(Some(saved.clone()))).execute().unwrap(), saved);
    }

    #[test]
    fn returns_defaults_when_nothing_saved() {
        assert_eq!(query(Ok(None)).execute().unwrap(), UserSettings::default());
    }

    #[test]
    fn maps_store_failure_and_preserves_cause() {
        let err = query(Err(io::ErrorKind::InvalidData))
            .execute()
            .unwrap_err();
        assert!(matches!(err, ApplicationError::SettingsUnavailable(_)));
        assert_eq!(err.to_string(), "saved settings could not be loaded");
        assert_eq!(
            err.source().expect("cause preserved").to_string(),
            io::Error::from(io::ErrorKind::InvalidData).to_string()
        );
    }
}
