//! Port for desktop notifications (the operating system's notification
//! center).

use std::sync::Arc;

/// A desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotification {
    /// Identifies the notification in click reports.
    pub id: u64,
    /// The first line, e.g. "Claude finished".
    pub title: String,
    /// More detail, e.g. the repository's name.
    pub body: String,
}

/// Called (from any thread) with a notification's id when the user clicks
/// it.
pub type NotificationClickListener = Arc<dyn Fn(u64) + Send + Sync>;

/// Shows desktop notifications.
pub trait SystemNotifier: Send + Sync {
    /// Shows `notification` without blocking; `on_click` is told when the
    /// user clicks it (where the system reports clicks). Failures are
    /// logged: a notification is a courtesy, never required.
    fn notify(&self, notification: SystemNotification, on_click: NotificationClickListener);
}
