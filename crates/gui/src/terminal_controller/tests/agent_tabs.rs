//! Agent tabs: launching, state tracking, closing, and the guards that ask
//! before busy agents stop.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::time::Duration;

use cherry_git_application::{AgentLaunch, AgentReport, TerminalActivity, TerminalProgram};
use cherry_git_domain::{
    AGENT_QUIET_AFTER, AgentHookEvent, AgentRunState, AiAgent, TerminalAssistSettings,
};

use super::*;
use crate::terminal_controller::AgentNotice;
use crate::ui::{AgentStopKind, AgentTabState, AgentUnavailable};
use crate::view_models::{AgentLaunchModeView, AgentTabStateView};

/// A clock the test moves forward.
fn manual_clock(fixture: &Fixture) -> Rc<Cell<Duration>> {
    let now = Rc::new(Cell::new(Duration::ZERO));
    let read = Rc::clone(&now);
    fixture
        .controller
        .set_agent_clock(Rc::new(move || read.get()));
    now
}

/// Every agent notice the controller sends.
fn notices(fixture: &Fixture) -> Rc<RefCell<Vec<AgentNotice>>> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    fixture
        .controller
        .add_agent_listener(Box::new(move |notice| {
            sink.borrow_mut().push(notice.clone())
        }));
    seen
}

impl Fixture {
    /// Claude and Gemini installed, Claude chosen, the panel open on the
    /// fixture repository with its shell tab.
    fn with_agents(&self) {
        let installed: BTreeSet<_> = [AiAgent::Claude, AiAgent::Gemini].into();
        self.controller.set_installed_agents(&installed);
        self.controller
            .set_assist_settings(Some(AiAgent::Claude), TerminalAssistSettings::default());
        self.running();
    }

    /// Launches agent `index` of the menu; returns its session's log.
    fn launch(&self, index: usize, mode: AgentLaunchModeView) -> Arc<Mutex<SessionLog>> {
        self.controller.launch_agent(index, mode);
        self.launcher.session(self.launcher.count() - 1)
    }

    fn launched_program(&self, index: usize) -> TerminalProgram {
        self.launcher.launched.lock().unwrap()[index].0.program
    }

    fn tab_states(&self) -> Vec<(String, AgentTabState, bool)> {
        self.bridge()
            .get_sessions()
            .iter()
            .map(|tab| (tab.agent.to_string(), tab.state, tab.unread))
            .collect()
    }

    /// Sets what `log`'s session reports next, then lets the UI react.
    fn activity(&self, log: &Arc<Mutex<SessionLog>>, activity: TerminalActivity) {
        log.lock().unwrap().activity = activity;
        self.changed();
    }
}

fn agent_id(fixture: &Fixture, index: usize) -> u64 {
    match fixture.launched_program(index) {
        TerminalProgram::Agent(AgentLaunch { report_id, .. }) => report_id,
        TerminalProgram::Shell => panic!("session {index} is a shell"),
    }
}

#[test]
fn the_agent_button_offers_installed_agents_once_a_repository_is_open() {
    let fixture = fixture();
    let installed: BTreeSet<_> = [AiAgent::Gemini, AiAgent::Claude].into();
    fixture.controller.set_installed_agents(&installed);
    let bridge = fixture.bridge();
    assert_eq!(
        bridge.get_agent_unavailable(),
        AgentUnavailable::NoRepository
    );
    let names: Vec<String> = bridge
        .get_agent_choices()
        .iter()
        .map(|choice| choice.name.to_string())
        .collect();
    assert_eq!(names, ["Claude", "Gemini"]);
    assert_eq!(bridge.get_agent_default(), 0, "the first installed one");

    fixture
        .controller
        .set_assist_settings(Some(AiAgent::Gemini), TerminalAssistSettings::default());
    assert_eq!(fixture.bridge().get_agent_default(), 1, "the chosen one");
    fixture.running();
    assert_eq!(
        fixture.bridge().get_agent_unavailable(),
        AgentUnavailable::None
    );

    // Launching does nothing without a repository.
    fixture.controller.set_repository(None);
    let before = fixture.launcher.count();
    fixture
        .controller
        .launch_agent(0, AgentLaunchModeView::NewSession);
    assert_eq!(fixture.launcher.count(), before);
}

#[test]
fn launching_opens_a_tab_running_the_agent_in_the_repository() {
    let fixture = fixture();
    fixture.with_agents();
    fixture.launch(0, AgentLaunchModeView::NewSession);
    let launched = fixture.launcher.launched.lock().unwrap()[1].0.clone();
    assert_eq!(launched.working_directory, fixture.repository.path());
    let TerminalProgram::Agent(launch) = launched.program else {
        panic!("not an agent");
    };
    assert_eq!(launch.agent, AiAgent::Claude);
    assert!(!launch.resume);
    assert_eq!(fixture.bridge().get_active_session(), 1);
    assert_eq!(
        fixture.tab_states(),
        vec![
            (String::new(), AgentTabState::None, false),
            ("Claude".to_owned(), AgentTabState::Idle, false),
        ]
    );

    // Resume asks the agent to continue; agents are numbered per kind.
    fixture.launch(0, AgentLaunchModeView::Resume);
    let TerminalProgram::Agent(launch) = fixture.launched_program(2) else {
        panic!("not an agent");
    };
    assert!(launch.resume);
    assert_ne!(launch.report_id, agent_id(&fixture, 1));
    let numbers: Vec<i32> = fixture
        .bridge()
        .get_sessions()
        .iter()
        .map(|tab| tab.number)
        .collect();
    assert_eq!(numbers, [1, 1, 2]);
}

#[test]
fn worktree_agents_start_in_the_new_worktree() {
    let fixture = fixture();
    fixture.with_agents();
    let worktree = tempfile::tempdir().unwrap();
    let made = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&made);
    let path = worktree.path().to_owned();
    fixture
        .controller
        .set_worktree_maker(Box::new(move |root, agent, created| {
            record.borrow_mut().push((root.to_owned(), agent));
            created(path.clone());
        }));
    fixture.launch(1, AgentLaunchModeView::Worktree);
    assert_eq!(
        *made.borrow(),
        vec![(fixture.repository.path().to_owned(), AiAgent::Gemini)]
    );
    let launched = fixture.launcher.launched.lock().unwrap()[1].0.clone();
    assert_eq!(launched.working_directory, worktree.path());
    let place = fixture
        .bridge()
        .get_sessions()
        .row_data(1)
        .map(|tab| tab.place.to_string())
        .unwrap_or_default();
    assert_eq!(
        place,
        cherry_git_domain::repository_display_name(worktree.path())
    );
}

#[test]
fn a_worktree_made_after_switching_repositories_opens_no_tab() {
    let fixture = fixture();
    fixture.with_agents();
    let pending = Rc::new(RefCell::new(None));
    let keep = Rc::clone(&pending);
    fixture
        .controller
        .set_worktree_maker(Box::new(move |_, _, created| {
            *keep.borrow_mut() = Some(created);
        }));
    fixture
        .controller
        .launch_agent(0, AgentLaunchModeView::Worktree);
    let other = tempfile::tempdir().unwrap();
    fixture.controller.set_repository(Some(other.path()));
    let before = fixture.launcher.count();
    let created = pending.borrow_mut().take().unwrap();
    created(other.path().join("wt"));
    assert_eq!(fixture.launcher.count(), before);
}

#[test]
fn heuristics_follow_a_turn_until_the_agent_goes_quiet() {
    let fixture = fixture();
    let now = manual_clock(&fixture);
    let seen = notices(&fixture);
    fixture.with_agents();
    let log = fixture.launch(1, AgentLaunchModeView::NewSession); // Gemini
    fixture.controller.set_window_focused(false);

    fixture.key("\n");
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Working);
    assert!(fixture.controller.agent_ticks_running());
    assert_eq!(fixture.controller.agent_counts(), (1, 0));

    now.set(Duration::from_secs(5));
    fixture.activity(
        &log,
        TerminalActivity {
            output: true,
            ..TerminalActivity::default()
        },
    );
    now.set(Duration::from_secs(5) + AGENT_QUIET_AFTER - Duration::from_millis(1));
    fixture.controller.tick_agents_now();
    assert_eq!(
        fixture.tab_states()[1].1,
        AgentTabState::Working,
        "output moved the deadline"
    );

    now.set(Duration::from_secs(5) + AGENT_QUIET_AFTER);
    fixture.controller.tick_agents_now();
    assert_eq!(
        fixture.tab_states()[1],
        ("Gemini".to_owned(), AgentTabState::Done, true),
        "finished while the window was in the background"
    );
    assert!(!fixture.controller.agent_ticks_running());
    let last = seen.borrow().last().cloned().unwrap();
    assert_eq!(last.state, AgentRunState::Done);
    assert_eq!(last.agent, AiAgent::Gemini);
    assert!(!last.looking);
    assert_eq!(
        fixture.controller.repository_agent_states(),
        vec![(
            fixture.repository.path().to_owned(),
            AgentTabStateView::Done
        )]
    );

    // Seen once the window is focused on it.
    fixture.controller.set_window_focused(true);
    assert!(!fixture.tab_states()[1].2);
    assert!(fixture.controller.repository_agent_states().is_empty());
}

#[test]
fn a_bell_means_the_agent_waits_for_the_user() {
    let fixture = fixture();
    fixture.with_agents();
    let log = fixture.launch(1, AgentLaunchModeView::NewSession);
    fixture.key("\n");
    fixture.activity(
        &log,
        TerminalActivity {
            alert: true,
            ..TerminalActivity::default()
        },
    );
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Attention);
    assert_eq!(fixture.controller.agent_counts(), (0, 1));
    // The user is looking: nothing stays unread.
    assert!(!fixture.tab_states()[1].2);
}

#[test]
fn hook_reports_drive_agents_that_send_them() {
    let fixture = fixture();
    let seen = notices(&fixture);
    fixture.with_agents();
    fixture.launch(0, AgentLaunchModeView::NewSession); // Claude
    let id = agent_id(&fixture, 1);
    // Another tab shows: the agent is not looked at.
    fixture.controller.select_session(0);
    let report = |event| {
        fixture.reports.report(AgentReport {
            report_id: id,
            event,
        });
        fixture.changed();
    };
    report(AgentHookEvent::PromptSubmitted);
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Working);
    report(AgentHookEvent::NeedsInput);
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Attention);
    assert!(fixture.tab_states()[1].2);
    assert_eq!(
        fixture.controller.agent_to_focus(),
        Some((fixture.repository.path().to_owned(), id))
    );
    report(AgentHookEvent::TurnEnded);
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Done);
    assert!(seen.borrow().iter().all(|notice| !notice.looking));

    // Reports for other sessions change nothing.
    fixture.reports.report(AgentReport {
        report_id: id + 100,
        event: AgentHookEvent::PromptSubmitted,
    });
    fixture.changed();
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Done);

    // Showing the tab marks it seen.
    fixture.controller.select_session(1);
    assert!(!fixture.tab_states()[1].2);
    assert_eq!(fixture.controller.agent_to_focus(), None);
}

#[test]
fn an_agent_that_exits_keeps_its_tab_and_continues_on_enter() {
    let fixture = fixture();
    fixture.with_agents();
    let log = fixture.launch(0, AgentLaunchModeView::NewSession);
    fixture.activity(
        &log,
        TerminalActivity {
            exit_code: Some(2),
            ..TerminalActivity::default()
        },
    );
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Exited);
    assert_eq!(fixture.bridge().get_sessions().row_count(), 2);

    fixture.key("\n");
    assert!(log.lock().unwrap().terminated);
    assert_eq!(fixture.launcher.count(), 3);
    assert!(
        matches!(
            fixture.launched_program(2),
            TerminalProgram::Agent(AgentLaunch {
                agent: AiAgent::Claude,
                resume: true,
                ..
            })
        ),
        "the restarted agent continues its conversation"
    );
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Idle);
}

#[test]
fn closing_a_busy_agent_asks_first() {
    let fixture = fixture();
    fixture.with_agents();
    let log = fixture.launch(0, AgentLaunchModeView::NewSession);
    fixture.key("\n");

    fixture.controller.close_session(1);
    assert_eq!(
        fixture.controller.stop_asked(),
        Some(AgentStopKind::CloseTab)
    );
    let rows = fixture.bridge().get_stop_agents();
    assert_eq!(rows.row_count(), 1);
    assert_eq!(rows.row_data(0).unwrap().name, "Claude");
    fixture.controller.stop_cancelled();
    assert_eq!(fixture.controller.stop_asked(), None);
    assert!(!log.lock().unwrap().terminated);
    assert_eq!(fixture.bridge().get_sessions().row_count(), 2);

    fixture.controller.close_session(1);
    fixture.controller.stop_confirmed();
    assert!(log.lock().unwrap().terminated);
    assert_eq!(fixture.bridge().get_sessions().row_count(), 1);
    assert_eq!(fixture.controller.agent_counts(), (0, 0));
}

#[test]
fn closing_idle_tabs_needs_no_answer_and_the_last_becomes_a_new_shell() {
    let fixture = fixture();
    fixture.with_agents();
    let shell = fixture.launcher.session(0);
    let agent = fixture.launch(1, AgentLaunchModeView::NewSession);
    fixture.controller.close_session(1);
    assert_eq!(fixture.controller.stop_asked(), None);
    assert!(agent.lock().unwrap().terminated);

    fixture.controller.close_session(0);
    assert!(shell.lock().unwrap().terminated);
    assert_eq!(fixture.bridge().get_sessions().row_count(), 1);
    assert_eq!(fixture.launcher.count(), 3, "a new shell started");
    assert!(matches!(
        fixture.launched_program(2),
        TerminalProgram::Shell
    ));

    // Out-of-range indexes do nothing.
    fixture.controller.close_session(5);
    assert_eq!(fixture.launcher.count(), 3);
}

#[test]
fn quitting_asks_while_agents_work_or_wait() {
    let fixture = fixture();
    fixture.with_agents();
    let quit = Rc::new(Cell::new(0));
    let count = || {
        let quit = Rc::clone(&quit);
        Box::new(move || quit.set(quit.get() + 1)) as Box<dyn FnOnce()>
    };
    fixture.controller.guard_quit(count());
    assert_eq!(quit.get(), 1, "no agents: at once");

    fixture.launch(0, AgentLaunchModeView::NewSession);
    fixture.controller.guard_quit(count());
    assert_eq!(quit.get(), 2, "an idle agent does not ask");

    fixture.key("\n");
    fixture.controller.guard_quit(count());
    assert_eq!(fixture.controller.stop_asked(), Some(AgentStopKind::Quit));
    fixture.controller.stop_cancelled();
    assert_eq!(quit.get(), 2);
    fixture.controller.guard_quit(count());
    fixture.controller.stop_confirmed();
    assert_eq!(quit.get(), 3);
}

#[test]
fn switching_repositories_asks_only_when_sessions_are_not_kept() {
    let fixture = fixture();
    fixture.with_agents();
    fixture.launch(0, AgentLaunchModeView::NewSession);
    let switched = Rc::new(Cell::new(false));
    let mark = || {
        let switched = Rc::clone(&switched);
        Box::new(move || switched.set(true)) as Box<dyn FnOnce()>
    };
    fixture.controller.guard_repository_switch(mark());
    assert!(switched.get(), "kept sessions keep running");

    switched.set(false);
    fixture.controller.set_keep_sessions(false);
    fixture.controller.guard_repository_switch(mark());
    assert_eq!(
        fixture.controller.stop_asked(),
        Some(AgentStopKind::SwitchRepository),
        "an idle agent still stops"
    );
    assert!(!switched.get());
    fixture.controller.stop_confirmed();
    assert!(switched.get());
}

#[test]
fn agents_in_other_repositories_are_counted_and_focused() {
    let fixture = fixture();
    fixture.with_agents();
    fixture.launch(0, AgentLaunchModeView::NewSession);
    let id = agent_id(&fixture, 1);
    let other = tempfile::tempdir().unwrap();
    fixture.controller.set_repository(Some(other.path()));
    for event in [AgentHookEvent::PromptSubmitted, AgentHookEvent::NeedsInput] {
        fixture.reports.report(AgentReport {
            report_id: id,
            event,
        });
    }
    fixture.changed();
    assert_eq!(fixture.controller.agent_counts(), (0, 1));
    assert_eq!(
        fixture.controller.repository_agent_states(),
        vec![(
            fixture.repository.path().to_owned(),
            AgentTabStateView::Attention
        )]
    );

    let (repository, tab) = fixture.controller.agent_to_focus().unwrap();
    assert!(!fixture.controller.focus_tab(&repository, tab), "not open");
    fixture.controller.set_repository(Some(&repository));
    assert_eq!(fixture.bridge().get_active_session(), 1);
    assert_eq!(fixture.tab_states()[1].1, AgentTabState::Attention);
    assert!(fixture.controller.focus_tab(&repository, tab), "open now");
}
