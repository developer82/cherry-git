//! Port for finding out who the user is.

/// Sources of the user's name, from most to least preferred.
///
/// Implementations may block (they can start processes or query the OS), so
/// callers must not invoke them on the UI thread. Each method returns
/// `None` when that source has no name; failures are reported the same way
/// (and logged by the implementation), since a missing name is never fatal.
pub trait UserIdentity: Send + Sync {
    /// The name in the user's git configuration (`user.name`).
    fn git_user_name(&self) -> Option<String>;

    /// The full name of the user's operating-system account.
    fn os_full_name(&self) -> Option<String>;

    /// The login name of the user's operating-system account.
    fn os_user_name(&self) -> Option<String>;
}
