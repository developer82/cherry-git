//! Starts a terminal session in a repository.

use std::sync::Arc;

use cherry_git_domain::ShellKind;

use crate::ports::terminal::{
    TerminalChangeListener, TerminalError, TerminalLaunch, TerminalLauncher, TerminalSession,
};

/// Starts the user's shell in a pseudo-terminal at a given directory.
///
/// Starts a process; run it off the UI thread.
#[derive(Clone)]
pub struct OpenTerminal {
    launcher: Arc<dyn TerminalLauncher>,
}

impl OpenTerminal {
    /// Creates the command with an injected launcher.
    #[must_use]
    pub fn new(launcher: Arc<dyn TerminalLauncher>) -> Self {
        Self { launcher }
    }

    /// Short name of the shell, e.g. `zsh`.
    #[must_use]
    pub fn shell_name(&self) -> String {
        self.launcher.shell_name()
    }

    /// Family of the shell, e.g. [`ShellKind::Zsh`].
    #[must_use]
    pub fn shell_kind(&self) -> ShellKind {
        self.launcher.shell_kind()
    }

    /// Starts a session as described by `launch`.
    ///
    /// # Errors
    ///
    /// [`TerminalError::MissingDirectory`] if the working directory does not
    /// exist (for example, the repository was moved), or the launcher's
    /// error.
    pub fn execute(
        &self,
        launch: &TerminalLaunch,
        on_change: TerminalChangeListener,
    ) -> Result<Box<dyn TerminalSession>, TerminalError> {
        if !launch.working_directory.is_dir() {
            return Err(TerminalError::MissingDirectory(
                launch.working_directory.clone(),
            ));
        }
        self.launcher.launch(launch, on_change)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use cherry_git_domain::{TerminalScreen, TerminalSize};

    use super::*;

    struct NullSession;

    impl TerminalSession for NullSession {
        fn write(&mut self, _bytes: &[u8]) -> Result<(), TerminalError> {
            Ok(())
        }
        fn resize(&mut self, _size: TerminalSize) -> Result<(), TerminalError> {
            Ok(())
        }
        fn scroll(&mut self, _rows: i32) {}
        fn scroll_to_bottom(&mut self) {}
        fn clear(&mut self) {}
        fn screen(&self) -> TerminalScreen {
            TerminalScreen::default()
        }
        fn terminate(&mut self) {}
    }

    #[derive(Default)]
    struct RecordingLauncher {
        launched: Mutex<Vec<TerminalLaunch>>,
    }

    impl TerminalLauncher for RecordingLauncher {
        fn shell_name(&self) -> String {
            "zsh".into()
        }
        fn launch(
            &self,
            launch: &TerminalLaunch,
            _on_change: TerminalChangeListener,
        ) -> Result<Box<dyn TerminalSession>, TerminalError> {
            self.launched.lock().unwrap().push(launch.clone());
            Ok(Box::new(NullSession))
        }
    }

    fn launch_in(directory: PathBuf) -> TerminalLaunch {
        TerminalLaunch {
            working_directory: directory,
            size: TerminalSize::default(),
            program: crate::ports::terminal::TerminalProgram::Shell,
        }
    }

    #[test]
    fn shell_kind_follows_the_shell_name() {
        let command = OpenTerminal::new(Arc::new(RecordingLauncher::default()));
        assert_eq!(command.shell_name(), "zsh");
        assert_eq!(command.shell_kind(), ShellKind::Zsh);
    }

    #[test]
    fn launches_in_an_existing_directory() {
        let launcher = Arc::new(RecordingLauncher::default());
        let command = OpenTerminal::new(launcher.clone());
        let directory = std::env::temp_dir();
        let session = command.execute(&launch_in(directory.clone()), Arc::new(|| {}));
        assert!(session.is_ok());
        assert_eq!(
            launcher.launched.lock().unwrap()[0].working_directory,
            directory
        );
        assert_eq!(command.shell_name(), "zsh");
    }

    #[test]
    fn missing_directory_is_rejected_without_launching() {
        let launcher = Arc::new(RecordingLauncher::default());
        let command = OpenTerminal::new(launcher.clone());
        let missing = std::env::temp_dir().join("cherry-git-no-such-directory-42");
        let error = command
            .execute(&launch_in(missing.clone()), Arc::new(|| {}))
            .err()
            .unwrap();
        assert!(matches!(error, TerminalError::MissingDirectory(path) if path == missing));
        assert!(launcher.launched.lock().unwrap().is_empty());
    }
}
