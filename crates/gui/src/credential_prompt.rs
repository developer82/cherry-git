//! The credential prompt shown in the window when git or ssh asks for a
//! user name, password, passphrase, or host confirmation.
//!
//! Thread ownership: [`GuiCredentialPrompt::ask`] runs on the askpass
//! server thread and blocks on a channel; the dialog is shown and answered
//! on the UI thread. The two share only the "show" function and the
//! pending answer channel, each behind a small mutex never held while
//! waiting or showing.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cherry_git_application::{CredentialKind, CredentialPrompt, CredentialRequest};
use slint::ComponentHandle;

use crate::bindings::apply_credential;
use crate::ui::MainWindow;
use crate::view_models::{CredentialPromptKind, CredentialViewModel};

/// How long a prompt waits for the user before giving up (git then
/// reports a failed authentication).
pub const CREDENTIAL_PROMPT_TIMEOUT: Duration = Duration::from_secs(300);

/// Shows (`Some`) or closes (`None`) the dialog; called from any thread.
type ShowPrompt = Arc<dyn Fn(Option<CredentialViewModel>) + Send + Sync>;

/// The dialog's view of a request.
#[must_use]
pub fn credential_view(request: &CredentialRequest) -> CredentialViewModel {
    CredentialViewModel {
        kind: match request.kind {
            CredentialKind::Username => CredentialPromptKind::Username,
            CredentialKind::Password => CredentialPromptKind::Password,
            CredentialKind::Passphrase => CredentialPromptKind::Passphrase,
            CredentialKind::Confirm => CredentialPromptKind::Confirm,
        },
        prompt: request.prompt.clone(),
    }
}

/// [`CredentialPrompt`] answered through the main window; see the module
/// documentation. Created before the window (the askpass server needs it at
/// startup) and attached to the window once it exists; until then, and
/// after the window closes, every prompt is answered with `None`.
pub struct GuiCredentialPrompt {
    show: Mutex<Option<ShowPrompt>>,
    pending: Mutex<Option<Sender<Option<String>>>>,
    timeout: Duration,
}

impl std::fmt::Debug for GuiCredentialPrompt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GuiCredentialPrompt")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl GuiCredentialPrompt {
    /// A prompt not yet attached to a window.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Self::with_timeout(CREDENTIAL_PROMPT_TIMEOUT)
    }

    fn with_timeout(timeout: Duration) -> Arc<Self> {
        Arc::new(Self {
            show: Mutex::new(None),
            pending: Mutex::new(None),
            timeout,
        })
    }

    fn set_show(&self, show: Option<ShowPrompt>) {
        *self.show.lock().unwrap_or_else(PoisonError::into_inner) = show;
    }

    /// Shows prompts in `window` from now on.
    pub(crate) fn attach(&self, window: &MainWindow) {
        let weak = window.as_weak();
        self.set_show(Some(Arc::new(move |view: Option<CredentialViewModel>| {
            // Fails only when the event loop has ended: nothing to show.
            let _ = weak.upgrade_in_event_loop(move |window| {
                apply_credential(&window, view.as_ref());
            });
        })));
    }

    /// Stops showing prompts (the window is closing) and cancels a pending
    /// one.
    pub(crate) fn detach(&self) {
        self.set_show(None);
        self.answer(None);
    }

    /// The user answered (`None`: cancelled). Called on the UI thread.
    pub(crate) fn answer(&self, answer: Option<String>) {
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(sender) = pending {
            // The asking thread may have timed out already.
            let _ = sender.send(answer);
        }
    }
}

impl CredentialPrompt for GuiCredentialPrompt {
    fn ask(&self, request: &CredentialRequest) -> Option<String> {
        let show = self
            .show
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        let (sender, receiver) = mpsc::channel();
        let previous = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(sender);
        if let Some(previous) = previous {
            let _ = previous.send(None);
        }
        show(Some(credential_view(request)));
        let answer = receiver.recv_timeout(self.timeout).ok().flatten();
        if answer.is_none() {
            // Timed out or cancelled: make sure the dialog is closed.
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            show(None);
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: CredentialKind) -> CredentialRequest {
        CredentialRequest {
            kind,
            prompt: "Password for 'https://x': ".into(),
        }
    }

    #[test]
    fn requests_map_to_dialog_kinds() {
        for (kind, expected) in [
            (CredentialKind::Username, CredentialPromptKind::Username),
            (CredentialKind::Password, CredentialPromptKind::Password),
            (CredentialKind::Passphrase, CredentialPromptKind::Passphrase),
            (CredentialKind::Confirm, CredentialPromptKind::Confirm),
        ] {
            let view = credential_view(&request(kind));
            assert_eq!(view.kind, expected);
            assert!(view.prompt.starts_with("Password"));
        }
    }

    #[test]
    fn unattached_prompts_answer_nothing() {
        let prompt = GuiCredentialPrompt::new();
        assert_eq!(prompt.ask(&request(CredentialKind::Password)), None);
        assert!(format!("{prompt:?}").contains("timeout"));
    }

    /// Attaches a "window" that records what is shown and answers on
    /// another thread with `answer`.
    fn answering(
        prompt: &Arc<GuiCredentialPrompt>,
        answer: Option<&'static str>,
    ) -> Arc<Mutex<Vec<bool>>> {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&shown);
        let weak = Arc::downgrade(prompt);
        prompt.set_show(Some(Arc::new(move |view: Option<CredentialViewModel>| {
            record.lock().unwrap().push(view.is_some());
            if view.is_some()
                && let Some(prompt) = weak.upgrade()
            {
                std::thread::spawn(move || prompt.answer(answer.map(str::to_owned)));
            }
        })));
        shown
    }

    #[test]
    fn answers_come_back_from_the_dialog() {
        let prompt = GuiCredentialPrompt::new();
        let shown = answering(&prompt, Some("hunter2"));
        assert_eq!(
            prompt.ask(&request(CredentialKind::Password)).as_deref(),
            Some("hunter2")
        );
        assert_eq!(*shown.lock().unwrap(), vec![true]);
    }

    #[test]
    fn cancelled_prompts_close_the_dialog() {
        let prompt = GuiCredentialPrompt::new();
        let shown = answering(&prompt, None);
        assert_eq!(prompt.ask(&request(CredentialKind::Username)), None);
        assert_eq!(*shown.lock().unwrap(), vec![true, false]);
    }

    #[test]
    fn unanswered_prompts_time_out() {
        let prompt = GuiCredentialPrompt::with_timeout(Duration::from_millis(20));
        prompt.set_show(Some(Arc::new(|_| {})));
        assert_eq!(prompt.ask(&request(CredentialKind::Passphrase)), None);
        prompt.detach();
        assert_eq!(prompt.ask(&request(CredentialKind::Passphrase)), None);
    }
}
