//! Command saving the user's settings.

use std::sync::Arc;

use cherry_git_domain::UserSettings;

use crate::errors::ApplicationError;
use crate::ports::settings_store::SettingsStore;

/// Saves [`UserSettings`] to a [`SettingsStore`].
///
/// May block on I/O; run it off the UI thread.
#[derive(Clone)]
pub struct SaveSettings {
    store: Arc<dyn SettingsStore>,
}

impl SaveSettings {
    /// Creates the command with an injected settings store.
    #[must_use]
    pub fn new(store: Arc<dyn SettingsStore>) -> Self {
        Self { store }
    }

    /// Executes the command.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::SettingsNotSaved`] if the store fails.
    pub fn execute(&self, settings: &UserSettings) -> Result<(), ApplicationError> {
        self.store
            .save(settings)
            .map_err(ApplicationError::SettingsNotSaved)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io;
    use std::sync::Mutex;

    use cherry_git_domain::ThemePreference;

    use super::*;
    use crate::ports::settings_store::SettingsStoreError;

    /// Hand-written fake recording saves, or failing them.
    #[derive(Default)]
    struct FakeStore {
        saved: Mutex<Vec<UserSettings>>,
        fail: bool,
    }

    impl SettingsStore for FakeStore {
        fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError> {
            unreachable!("commands never load")
        }

        fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError> {
            if self.fail {
                return Err(Box::new(io::Error::from(io::ErrorKind::PermissionDenied)));
            }
            self.saved.lock().unwrap().push(settings.clone());
            Ok(())
        }
    }

    #[test]
    fn saves_settings_to_store() {
        let store = Arc::new(FakeStore::default());
        let settings = UserSettings::default().with_theme(ThemePreference::Dark);
        SaveSettings::new(Arc::clone(&store) as _)
            .execute(&settings)
            .unwrap();
        assert_eq!(*store.saved.lock().unwrap(), vec![settings]);
    }

    #[test]
    fn maps_store_failure_and_preserves_cause() {
        let store = Arc::new(FakeStore {
            fail: true,
            ..FakeStore::default()
        });
        let err = SaveSettings::new(store)
            .execute(&UserSettings::default())
            .unwrap_err();
        assert!(matches!(err, ApplicationError::SettingsNotSaved(_)));
        assert_eq!(err.to_string(), "settings could not be saved");
        assert_eq!(
            err.source().expect("cause preserved").to_string(),
            io::Error::from(io::ErrorKind::PermissionDenied).to_string()
        );
    }
}
