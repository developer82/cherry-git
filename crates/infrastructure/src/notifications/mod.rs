//! Desktop notifications with `notify-rust`: `NSUserNotificationCenter` on
//! macOS, toasts on Windows, and the freedesktop notification service
//! (D-Bus) on Linux. OS-specific preparation lives in
//! [`platform::prepare_notification`].
//!
//! Thread ownership: each notification gets a short-lived
//! `notification` thread that shows it and waits for the user to click or
//! dismiss it (the notification APIs block while waiting). At most
//! [`MAX_WAITING`] wait at once; later notifications are shown without
//! waiting for clicks.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cherry_git_application::{NotificationClickListener, SystemNotification, SystemNotifier};

use crate::platform;

/// Most notifications waiting for a click at once.
pub const MAX_WAITING: usize = 32;

/// The action `notify-rust` reports when a notification closes unclicked.
const CLOSED_ACTION: &str = "__closed";

/// Shows notifications in the OS notification center; see the module
/// documentation.
#[derive(Debug, Default, Clone)]
pub struct DesktopNotifier {
    waiting: Arc<AtomicUsize>,
}

impl DesktopNotifier {
    /// A notifier with nothing shown yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// Whether `action` (as reported by `notify-rust`) is a click.
fn is_click(action: &str) -> bool {
    action != CLOSED_ACTION
}

/// Releases a waiting slot when the waiting thread ends.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl SystemNotifier for DesktopNotifier {
    fn notify(&self, notification: SystemNotification, on_click: NotificationClickListener) {
        let waits = self.waiting.fetch_add(1, Ordering::AcqRel) < MAX_WAITING;
        let slot = Slot(Arc::clone(&self.waiting));
        let started = std::thread::Builder::new()
            .name("notification".to_owned())
            .spawn(move || {
                let _slot = slot;
                let mut shown = notify_rust::Notification::new();
                shown
                    .summary(&notification.title)
                    .body(&notification.body)
                    .appname(cherry_git_shared::constants::APP_NAME);
                platform::prepare_notification(&mut shown);
                let handle = match shown.show() {
                    Ok(handle) => handle,
                    Err(error) => {
                        tracing::warn!(%error, "could not show a notification");
                        return;
                    }
                };
                if !waits {
                    return;
                }
                let id = notification.id;
                handle.wait_for_action(|action| {
                    if is_click(action) {
                        on_click(id);
                    }
                });
            });
        if let Err(error) = started {
            tracing::warn!(%error, "could not start a notification thread");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_closing_is_not_a_click() {
        assert!(is_click("default"));
        assert!(is_click("open"));
        assert!(!is_click(CLOSED_ACTION));
    }

    #[test]
    fn waiting_slots_are_released() {
        let waiting = Arc::new(AtomicUsize::new(1));
        drop(Slot(Arc::clone(&waiting)));
        assert_eq!(waiting.load(Ordering::Acquire), 0);
    }
}
