//! Saves user settings on a background thread.
//!
//! Thread ownership: the [`SettingsWriter`] handle lives on the UI thread;
//! the `settings-writer` thread owns the [`SaveSettings`] command and does
//! all settings I/O. UI callbacks only enqueue values, so they never block.

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use cherry_git_application::SaveSettings;
use cherry_git_domain::UserSettings;

/// Queues settings to be saved by a dedicated worker thread.
///
/// When several saves are queued faster than they can be written, only the
/// most recent settings are saved.
pub(crate) struct SettingsWriter {
    sender: RefCell<Option<Sender<UserSettings>>>,
    worker: RefCell<Option<JoinHandle<()>>>,
}

impl SettingsWriter {
    /// Starts the worker thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot be spawned.
    pub(crate) fn spawn(save_settings: SaveSettings) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("settings-writer".to_owned())
            .spawn(move || save_latest(&receiver, &save_settings))?;
        Ok(Self {
            sender: RefCell::new(Some(sender)),
            worker: RefCell::new(Some(worker)),
        })
    }

    /// Queues `settings` to be saved. Never blocks.
    pub(crate) fn save(&self, settings: UserSettings) {
        let sent = self
            .sender
            .borrow()
            .as_ref()
            .is_some_and(|sender| sender.send(settings).is_ok());
        if !sent {
            tracing::warn!("settings writer stopped; settings not saved");
        }
    }

    /// Stops accepting settings, writes anything still queued, and waits for
    /// the worker to exit. Later calls do nothing.
    pub(crate) fn finish(&self) {
        drop(self.sender.borrow_mut().take());
        let worker = self.worker.borrow_mut().take();
        if let Some(worker) = worker
            && worker.join().is_err()
        {
            tracing::error!("settings writer thread panicked");
        }
    }
}

impl Drop for SettingsWriter {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Worker loop: saves the newest queued settings until the channel closes.
fn save_latest(receiver: &Receiver<UserSettings>, save_settings: &SaveSettings) {
    while let Ok(mut latest) = receiver.recv() {
        while let Ok(newer) = receiver.try_recv() {
            latest = newer;
        }
        if let Err(error) = save_settings.execute(&latest) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not save settings"
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{SettingsStore, SettingsStoreError};
    use cherry_git_domain::ThemePreference;

    use super::*;

    /// Settings store fake recording every save; can be made to fail.
    #[derive(Default)]
    pub(crate) struct RecordingStore {
        pub saved: Mutex<Vec<UserSettings>>,
        pub fail: bool,
    }

    impl SettingsStore for RecordingStore {
        fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError> {
            Ok(self.saved.lock().unwrap().last().cloned())
        }

        fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError> {
            if self.fail {
                return Err("disk full".into());
            }
            self.saved.lock().unwrap().push(settings.clone());
            Ok(())
        }
    }

    /// A writer saving into a fresh [`RecordingStore`].
    pub(crate) fn recording_writer() -> (SettingsWriter, Arc<RecordingStore>) {
        let store = Arc::new(RecordingStore::default());
        let writer = SettingsWriter::spawn(SaveSettings::new(Arc::clone(&store) as _)).unwrap();
        (writer, store)
    }

    fn settings(theme: ThemePreference) -> UserSettings {
        UserSettings::default().with_theme(theme)
    }

    #[test]
    fn finish_flushes_queued_settings_with_latest_last() {
        let (writer, store) = recording_writer();
        writer.save(settings(ThemePreference::Dark));
        writer.save(settings(ThemePreference::Light));
        writer.finish();
        let saved = store.saved.lock().unwrap();
        assert!(!saved.is_empty() && saved.len() <= 2);
        assert_eq!(saved.last(), Some(&settings(ThemePreference::Light)));
    }

    #[test]
    fn coalesces_queued_settings_to_the_latest() {
        let (sender, receiver) = mpsc::channel();
        for theme in [ThemePreference::Dark, ThemePreference::Light] {
            sender.send(settings(theme)).unwrap();
        }
        drop(sender);
        let store = Arc::new(RecordingStore::default());
        save_latest(&receiver, &SaveSettings::new(Arc::clone(&store) as _));
        assert_eq!(
            *store.saved.lock().unwrap(),
            vec![settings(ThemePreference::Light)]
        );
    }

    #[test]
    fn save_failures_do_not_stop_the_worker() {
        let store = Arc::new(RecordingStore {
            fail: true,
            ..RecordingStore::default()
        });
        let writer = SettingsWriter::spawn(SaveSettings::new(store)).unwrap();
        writer.save(settings(ThemePreference::Dark));
        writer.finish();
    }

    #[test]
    fn saving_after_finish_is_ignored() {
        let (writer, store) = recording_writer();
        writer.finish();
        writer.save(settings(ThemePreference::Dark));
        writer.finish();
        assert!(store.saved.lock().unwrap().is_empty());
    }
}
