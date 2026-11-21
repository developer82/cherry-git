//! Welcome screen greeting: the part of the day and the user's name.
//!
//! Thread ownership: the window and greeting state live on the UI thread.
//! The name lookup (which starts git and queries the OS) runs on the
//! repository worker; reading the local clock is cheap and runs on the UI
//! thread.

use slint::ComponentHandle;

use cherry_git_application::{CurrentDayPeriod, LoadUserDisplayName};

use crate::bindings::{apply_greeting_name, apply_greeting_period};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::ui::MainWindow;

/// Application queries behind the Welcome screen greeting.
#[derive(Clone)]
pub struct GreetingServices {
    /// Finds the name to greet the user with (blocks; worker thread only).
    pub user_display_name: LoadUserDisplayName,
    /// Reads the current part of the day (cheap; UI thread).
    pub day_period: CurrentDayPeriod,
}

/// Sets the greeting for the current part of the day and starts looking up
/// the user's name; the greeting shows once the lookup finishes. Returns a
/// function that updates the part of the day (call it when the window
/// becomes active, so a window left open overnight greets correctly).
pub(crate) fn wire_greeting(
    window: &MainWindow,
    services: GreetingServices,
    worker: &RepositoryWorker,
    spawn: &LocalSpawner,
) -> impl Fn() + 'static {
    let refresh = {
        let weak = window.as_weak();
        let day_period = services.day_period;
        move || {
            if let Some(window) = weak.upgrade() {
                apply_greeting_period(&window, day_period.execute());
            }
        }
    };
    refresh();

    let display_name = services.user_display_name;
    let lookup = worker.run(move || display_name.execute());
    let weak = window.as_weak();
    spawn(Box::pin(async move {
        // `None`: the lookup could not run; greet without a name.
        let name = lookup.await.flatten();
        if let Some(window) = weak.upgrade() {
            apply_greeting_name(&window, name.as_deref());
        }
    }));
    refresh
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering};

    use cherry_git_application::{LocalClock, UserIdentity};

    use std::rc::Rc;

    use super::*;
    use crate::repository_controller::tests::immediate_spawner;
    use crate::ui::GreetingPeriod;

    /// Clock at an hour the test can change.
    #[derive(Default)]
    pub(crate) struct FakeClock(pub(crate) AtomicU8);

    impl LocalClock for FakeClock {
        fn local_hour(&self) -> u8 {
            self.0.load(Ordering::Relaxed)
        }
    }

    /// Identity whose OS login name is the only source of a name.
    pub(crate) struct FakeIdentity(pub(crate) Option<&'static str>);

    impl UserIdentity for FakeIdentity {
        fn git_user_name(&self) -> Option<String> {
            None
        }
        fn os_full_name(&self) -> Option<String> {
            None
        }
        fn os_user_name(&self) -> Option<String> {
            self.0.map(str::to_owned)
        }
    }

    pub(crate) fn greeting_services(
        name: Option<&'static str>,
        clock: Arc<FakeClock>,
    ) -> GreetingServices {
        GreetingServices {
            user_display_name: LoadUserDisplayName::new(Arc::new(FakeIdentity(name))),
            day_period: CurrentDayPeriod::new(clock),
        }
    }

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    #[test]
    fn greeting_has_the_period_and_name_once_the_lookup_finishes() {
        let window = window();
        let clock = Arc::new(FakeClock(AtomicU8::new(9)));
        let _refresh = wire_greeting(
            &window,
            greeting_services(Some("ada"), clock),
            &RepositoryWorker::inline(),
            &immediate_spawner(),
        );
        let greeting = window.get_greeting();
        assert_eq!(greeting.period, GreetingPeriod::Morning);
        assert_eq!(greeting.user_name, "ada");
        assert!(greeting.ready);
    }

    #[test]
    fn greeting_is_not_shown_while_the_name_is_looked_up() {
        let window = window();
        let clock = Arc::new(FakeClock(AtomicU8::new(22)));
        let polled = Rc::new(Cell::new(false));
        let deferred: LocalSpawner = {
            let polled = Rc::clone(&polled);
            Rc::new(move |_| polled.set(true))
        };
        let _refresh = wire_greeting(
            &window,
            greeting_services(Some("ada"), clock),
            &RepositoryWorker::inline(),
            &deferred,
        );
        assert!(polled.get());
        let greeting = window.get_greeting();
        assert_eq!(greeting.period, GreetingPeriod::Night);
        assert!(!greeting.ready);
        assert_eq!(greeting.user_name, "");
    }

    #[test]
    fn greeting_without_a_name_is_still_shown() {
        let window = window();
        let clock = Arc::new(FakeClock(AtomicU8::new(18)));
        let _refresh = wire_greeting(
            &window,
            greeting_services(None, clock),
            &RepositoryWorker::inline(),
            &immediate_spawner(),
        );
        let greeting = window.get_greeting();
        assert_eq!(greeting.period, GreetingPeriod::Evening);
        assert_eq!(greeting.user_name, "");
        assert!(greeting.ready);
    }

    #[test]
    fn refresh_follows_the_clock_and_keeps_the_name() {
        let window = window();
        let clock = Arc::new(FakeClock(AtomicU8::new(11)));
        let refresh = wire_greeting(
            &window,
            greeting_services(Some("ada"), Arc::clone(&clock)),
            &RepositoryWorker::inline(),
            &immediate_spawner(),
        );
        clock.0.store(13, Ordering::Relaxed);
        refresh();
        let greeting = window.get_greeting();
        assert_eq!(greeting.period, GreetingPeriod::Afternoon);
        assert_eq!(greeting.user_name, "ada");
    }
}
