//! Desktop notifications for AI agents in terminal tabs.
//!
//! When an agent finishes or needs the user while they are not looking at
//! its tab, a notification says so (if the setting allows). Clicking it
//! brings the window to the front, opens the agent's repository and the
//! terminal panel, and shows the tab. Clicks are reported on notification
//! threads; they are queued and handled on the UI thread.
//!
//! Where the system does not report clicks, activating the window after a
//! notification was missed shows the agent that needs the user (else the
//! one that finished) instead.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};

use cherry_git_application::{NotificationClickListener, SystemNotification, SystemNotifier};
use cherry_git_domain::AgentRunState;
use slint::ComponentHandle;

use crate::bindings::agent_state_data;
use crate::presenters::{agent_display_name, present_agent_state};
use crate::repository_controller::LocalSpawner;
use crate::terminal_controller::{AgentNotice, ChangeSignal, TerminalController};
use crate::ui::{AgentTabTexts, MainWindow};

/// Notifications remembered for clicks (older ones are forgotten).
const MAX_TARGETS: usize = 64;

/// Clicks queued for the UI thread at most.
const MAX_QUEUED_CLICKS: usize = 16;

/// What the notifications act on.
pub(crate) struct AgentNotificationParts {
    pub window: slint::Weak<MainWindow>,
    pub notifier: Arc<dyn SystemNotifier>,
    pub terminal: Rc<TerminalController>,
    /// Opens a repository (switching to it).
    pub open_repository: Box<dyn Fn(PathBuf)>,
    /// Shows the terminal panel unless it is shown.
    pub show_terminal: Box<dyn Fn()>,
    /// Brings the window to the front with keyboard focus.
    pub bring_to_front: Box<dyn Fn(&slint::Window)>,
    pub spawn: LocalSpawner,
}

/// See the module documentation.
pub(crate) struct AgentNotifications {
    parts: AgentNotificationParts,
    enabled: Cell<bool>,
    focused: Cell<bool>,
    /// A notification was shown while the window was not focused and was
    /// not clicked yet.
    missed: Cell<bool>,
    next_id: Cell<u64>,
    /// Notification id → repository and tab.
    targets: RefCell<VecDeque<(u64, PathBuf, u64)>>,
    clicks: Arc<Mutex<VecDeque<u64>>>,
    signal: ChangeSignal,
}

impl AgentNotifications {
    /// Starts notifying about the agents of `parts.terminal`.
    pub(crate) fn new(parts: AgentNotificationParts, enabled: bool) -> Rc<Self> {
        let this = Rc::new(Self {
            parts,
            enabled: Cell::new(enabled),
            focused: Cell::new(true),
            missed: Cell::new(false),
            next_id: Cell::new(1),
            targets: RefCell::default(),
            clicks: Arc::default(),
            signal: ChangeSignal::default(),
        });
        let weak = Rc::downgrade(&this);
        this.parts
            .terminal
            .add_agent_listener(Box::new(move |notice| {
                if let Some(this) = weak.upgrade() {
                    this.agent_changed(notice);
                }
            }));
        this.listen();
        this
    }

    /// Turns notifications on or off (the setting).
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.enabled.set(enabled);
    }

    /// The window gained or lost focus. Gaining it after a notification
    /// was missed shows the agent that needs the user.
    pub(crate) fn set_window_focused(&self, focused: bool) {
        self.focused.set(focused);
        if focused
            && self.missed.take()
            && let Some((repository, tab)) = self.parts.terminal.agent_to_focus()
        {
            self.show(&repository, tab);
        }
    }

    fn listen(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        let signal = self.signal.clone();
        (self.parts.spawn)(Box::pin(async move {
            loop {
                signal.changed().await;
                let Some(this) = weak.upgrade() else {
                    break;
                };
                this.handle_clicks();
            }
        }));
    }

    fn agent_changed(&self, notice: &AgentNotice) {
        let wanted = matches!(
            notice.state,
            AgentRunState::Done | AgentRunState::NeedsAttention
        );
        if !wanted || notice.looking || !self.enabled.get() {
            return;
        }
        let Some(window) = self.parts.window.upgrade() else {
            return;
        };
        let texts = window.global::<AgentTabTexts>();
        let title = texts.invoke_notification_title(
            agent_display_name(notice.agent).into(),
            agent_state_data(present_agent_state(notice.state)),
        );
        let body = texts.invoke_notification_body(notice.place.as_str().into());
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        {
            let mut targets = self.targets.borrow_mut();
            if targets.len() == MAX_TARGETS {
                targets.pop_front();
            }
            targets.push_back((id, notice.repository.clone(), notice.tab));
        }
        if !self.focused.get() {
            self.missed.set(true);
        }
        self.parts.notifier.notify(
            SystemNotification {
                id,
                title: title.into(),
                body: body.into(),
            },
            self.click_listener(),
        );
    }

    /// Queues clicks (from any thread) and wakes the UI thread.
    fn click_listener(&self) -> NotificationClickListener {
        let clicks = Arc::clone(&self.clicks);
        let wake = self.signal.notifier();
        Arc::new(move |id| {
            {
                let mut clicks = clicks.lock().unwrap_or_else(PoisonError::into_inner);
                if clicks.len() == MAX_QUEUED_CLICKS {
                    clicks.pop_front();
                }
                clicks.push_back(id);
            }
            wake();
        })
    }

    /// Shows the tab of the most recent click.
    fn handle_clicks(&self) {
        let last = {
            let mut clicks = self.clicks.lock().unwrap_or_else(PoisonError::into_inner);
            let last = clicks.pop_back();
            clicks.clear();
            last
        };
        let Some(id) = last else {
            return;
        };
        let target = self
            .targets
            .borrow()
            .iter()
            .find(|(known, _, _)| *known == id)
            .map(|(_, repository, tab)| (repository.clone(), *tab));
        if let Some((repository, tab)) = target {
            self.missed.set(false);
            self.show(&repository, tab);
        }
    }

    /// Shows the agent that needs the user (else one that finished and was
    /// not seen), if any (the status bar's agent summary).
    pub(crate) fn show_most_urgent(&self) {
        if let Some((repository, tab)) = self.parts.terminal.agent_to_focus() {
            self.show(&repository, tab);
        }
    }

    /// Brings the window forward and shows tab `tab` of `repository`,
    /// opening the repository first when another one is open.
    fn show(&self, repository: &Path, tab: u64) {
        if let Some(window) = self.parts.window.upgrade() {
            (self.parts.bring_to_front)(window.window());
        }
        (self.parts.show_terminal)();
        if !self.parts.terminal.focus_tab(repository, tab) {
            (self.parts.open_repository)(repository.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_controller::tests::fake_terminal;
    use cherry_git_domain::AiAgent;

    #[derive(Default)]
    struct FakeNotifier {
        shown: Mutex<Vec<(SystemNotification, NotificationClickListener)>>,
    }

    impl SystemNotifier for FakeNotifier {
        fn notify(&self, notification: SystemNotification, on_click: NotificationClickListener) {
            self.shown.lock().unwrap().push((notification, on_click));
        }
    }

    impl FakeNotifier {
        fn titles(&self) -> Vec<(String, String)> {
            self.shown
                .lock()
                .unwrap()
                .iter()
                .map(|(shown, _)| (shown.title.clone(), shown.body.clone()))
                .collect()
        }

        fn click(&self, index: usize) {
            let shown = self.shown.lock().unwrap();
            let (notification, on_click) = &shown[index];
            on_click(notification.id);
        }
    }

    struct Fixture {
        notifications: Rc<AgentNotifications>,
        notifier: Arc<FakeNotifier>,
        opened: Rc<RefCell<Vec<PathBuf>>>,
        panel_shown: Rc<Cell<usize>>,
        fronted: Rc<Cell<usize>>,
        _window: MainWindow,
    }

    fn fixture(enabled: bool) -> Fixture {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (terminal, _) = fake_terminal(&window);
        let notifier = Arc::new(FakeNotifier::default());
        let opened = Rc::new(RefCell::new(Vec::new()));
        let panel_shown = Rc::new(Cell::new(0));
        let fronted = Rc::new(Cell::new(0));
        let notifications = AgentNotifications::new(
            AgentNotificationParts {
                window: window.as_weak(),
                notifier: Arc::clone(&notifier) as _,
                terminal,
                open_repository: {
                    let opened = Rc::clone(&opened);
                    Box::new(move |path| opened.borrow_mut().push(path))
                },
                show_terminal: {
                    let panel_shown = Rc::clone(&panel_shown);
                    Box::new(move || panel_shown.set(panel_shown.get() + 1))
                },
                bring_to_front: {
                    let fronted = Rc::clone(&fronted);
                    Box::new(move |_| fronted.set(fronted.get() + 1))
                },
                spawn: Rc::new(|_| {}),
            },
            enabled,
        );
        Fixture {
            notifications,
            notifier,
            opened,
            panel_shown,
            fronted,
            _window: window,
        }
    }

    fn notice(state: AgentRunState, looking: bool) -> AgentNotice {
        AgentNotice {
            repository: PathBuf::from("/repos/orbit"),
            tab: 7,
            agent: AiAgent::Claude,
            place: "orbit".to_owned(),
            state,
            looking,
        }
    }

    #[test]
    fn finished_and_waiting_agents_notify_when_not_looked_at() {
        let fixture = fixture(true);
        fixture
            .notifications
            .agent_changed(&notice(AgentRunState::Done, false));
        fixture
            .notifications
            .agent_changed(&notice(AgentRunState::NeedsAttention, false));
        assert_eq!(
            fixture.notifier.titles(),
            vec![
                ("Claude finished".to_owned(), "In orbit".to_owned()),
                ("Claude needs your input".to_owned(), "In orbit".to_owned()),
            ]
        );
    }

    #[test]
    fn nothing_is_shown_while_looking_when_off_or_for_other_states() {
        let fixture = fixture(true);
        let notifications = &fixture.notifications;
        notifications.agent_changed(&notice(AgentRunState::Done, true));
        notifications.agent_changed(&notice(AgentRunState::Working, false));
        notifications.agent_changed(&notice(AgentRunState::Exited(1), false));
        notifications.set_enabled(false);
        notifications.agent_changed(&notice(AgentRunState::Done, false));
        assert!(fixture.notifier.titles().is_empty());
        notifications.set_enabled(true);
        notifications.agent_changed(&notice(AgentRunState::Done, false));
        assert_eq!(fixture.notifier.titles().len(), 1);
    }

    #[test]
    fn clicking_opens_the_agents_repository_and_the_panel() {
        let fixture = fixture(true);
        fixture
            .notifications
            .agent_changed(&notice(AgentRunState::Done, false));
        fixture.notifications.handle_clicks();
        assert!(fixture.opened.borrow().is_empty(), "nothing was clicked");
        fixture.notifier.click(0);
        fixture.notifications.handle_clicks();
        assert_eq!(fixture.fronted.get(), 1);
        assert_eq!(fixture.panel_shown.get(), 1);
        assert_eq!(
            *fixture.opened.borrow(),
            vec![PathBuf::from("/repos/orbit")]
        );
    }

    #[test]
    fn unknown_clicks_are_ignored() {
        let fixture = fixture(true);
        let listener = fixture.notifications.click_listener();
        for id in 100..100 + MAX_QUEUED_CLICKS as u64 + 3 {
            listener(id);
        }
        assert_eq!(
            fixture.notifications.clicks.lock().unwrap().len(),
            MAX_QUEUED_CLICKS
        );
        fixture.notifications.handle_clicks();
        assert!(fixture.opened.borrow().is_empty());
        assert_eq!(fixture.fronted.get(), 0);
    }

    #[test]
    fn only_recent_notifications_are_remembered() {
        let fixture = fixture(true);
        for _ in 0..MAX_TARGETS + 2 {
            fixture
                .notifications
                .agent_changed(&notice(AgentRunState::Done, false));
        }
        assert_eq!(fixture.notifications.targets.borrow().len(), MAX_TARGETS);
        fixture.notifier.click(0);
        fixture.notifications.handle_clicks();
        assert!(
            fixture.opened.borrow().is_empty(),
            "the first was forgotten"
        );
    }

    #[test]
    fn a_missed_notification_is_remembered_until_the_window_is_focused() {
        let fixture = fixture(true);
        let notifications = &fixture.notifications;
        notifications.set_window_focused(false);
        notifications.agent_changed(&notice(AgentRunState::Done, false));
        assert!(notifications.missed.get());
        // No agent of the (fake) terminal needs the user: nothing to show.
        notifications.set_window_focused(true);
        assert!(!notifications.missed.get());
        assert_eq!(fixture.fronted.get(), 0);
        // A click clears it as well.
        notifications.set_window_focused(false);
        notifications.agent_changed(&notice(AgentRunState::Done, false));
        fixture.notifier.click(1);
        notifications.handle_clicks();
        assert!(!notifications.missed.get());
    }
}
