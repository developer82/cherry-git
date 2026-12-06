//! AI agents in terminal tabs: starting them from the Agent button,
//! following what they do ([`AgentTracker`]), closing tabs, and asking
//! before busy agents are stopped.
//!
//! An agent tab is a [`Shell`] whose `agent` is set: it runs the agent's
//! program instead of the user's shell and lives with the repository's
//! other tabs (kept in the background with them). Its state comes from the
//! agent's progress reports ([`AgentHookFeed`]) and from its terminal
//! activity, polled on every change; a timer checks quiet periods while an
//! agent works. Listeners are told about each state change (for desktop
//! notifications), with whether the user is looking at the tab.
//!
//! [`AgentHookFeed`]: cherry_git_application::AgentHookFeed

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use cherry_git_application::AgentLaunch;
use cherry_git_domain::{
    AgentRunState, AgentSignal, AgentTracker, AiAgent, repository_display_name,
};

use super::{Shell, State, TerminalController};
use crate::bindings::{apply_agent_launcher, apply_agent_stop};
use crate::presenters::{
    agent_display_name, launcher_agent, present_agent_launcher, present_agent_state,
};
use crate::view_models::{
    AgentLaunchModeView, AgentStopKindView, AgentStopRowView, AgentStopView, AgentTabStateView,
    SessionTabView, TerminalStatusView, TerminalTabView,
};

/// How often quiet periods are checked while an agent works.
const TICK_INTERVAL: Duration = Duration::from_secs(1);

/// The agent a terminal tab runs.
pub(crate) struct AgentTab {
    pub(super) agent: AiAgent,
    /// The worktree it works in (`None`: the repository).
    pub(super) worktree: Option<PathBuf>,
    pub(super) tracker: AgentTracker,
    /// The next start continues the most recent conversation.
    resume: bool,
}

impl AgentTab {
    pub(super) fn new(agent: AiAgent, resume: bool, worktree: Option<PathBuf>) -> Self {
        Self {
            agent,
            worktree,
            tracker: AgentTracker::new(agent.hook_support()),
            resume,
        }
    }

    /// How to start the agent for tab `id` (which also identifies its
    /// reports).
    pub(super) fn launch(&mut self, id: u64) -> AgentLaunch {
        AgentLaunch {
            agent: self.agent,
            resume: self.resume,
            report_id: id,
        }
    }

    /// The agent is started again after it ended: it continues its
    /// conversation when it can.
    pub(super) fn restart(&mut self) {
        self.tracker = AgentTracker::new(self.agent.hook_support());
        self.resume = self.agent.resume_arguments().is_some();
    }

    /// Where the agent works, for labels: the worktree folder name, or
    /// empty for the repository.
    fn place(&self) -> String {
        self.worktree
            .as_deref()
            .map(repository_display_name)
            .unwrap_or_default()
    }
}

impl Shell {
    /// The tab as shown in the tab strip.
    pub(super) fn tab_view(&self) -> SessionTabView {
        match &self.agent {
            None => SessionTabView {
                number: self.number,
                ..SessionTabView::default()
            },
            Some(tab) => SessionTabView {
                number: self.number,
                agent: agent_display_name(tab.agent).to_owned(),
                place: tab.place(),
                state: present_agent_state(tab.tracker.state()),
                unread: tab.tracker.unread(),
            },
        }
    }

    fn stop_row(&self, repository: &Path) -> Option<AgentStopRowView> {
        let tab = self.agent.as_ref()?;
        let place = tab.worktree.as_deref().unwrap_or(repository);
        Some(AgentStopRowView {
            name: agent_display_name(tab.agent).to_owned(),
            place: repository_display_name(place),
            state: present_agent_state(tab.tracker.state()),
        })
    }

    fn agent_state(&self) -> Option<AgentRunState> {
        self.agent.as_ref().map(|tab| tab.tracker.state())
    }
}

/// A change in an agent's state, for notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentNotice {
    /// The repository the tab belongs to.
    pub repository: PathBuf,
    /// The tab.
    pub tab: u64,
    pub agent: AiAgent,
    /// Repository or worktree name.
    pub place: String,
    pub state: AgentRunState,
    /// The user is looking at the tab (window focused, tab shown).
    pub looking: bool,
}

/// Told about every agent state change.
pub(crate) type AgentListener = Box<dyn Fn(&AgentNotice)>;

/// Agents waiting for the user's confirmation before they stop.
pub(super) struct PendingStop {
    /// What to do once confirmed.
    then: Box<dyn FnOnce()>,
}

/// Monotonic time for agent trackers.
pub(crate) type AgentClock = Rc<dyn Fn() -> Duration>;

/// Agent-tab parts of the controller that are not panel state.
pub(super) struct AgentRuntime {
    clock: RefCell<AgentClock>,
    timer: slint::Timer,
    ticking: Cell<bool>,
    listeners: RefCell<Vec<AgentListener>>,
    /// Told when the open repository's agents changed (status bar).
    summary_listeners: RefCell<Vec<Box<dyn Fn()>>>,
    /// Creates a worktree for an agent (set by the application).
    worktree_maker: RefCell<Option<WorktreeMaker>>,
}

/// Creates a new worktree of the repository at the path for `agent` and
/// tells the callback where it is (not called when it fails; the maker
/// reports why).
pub(crate) type WorktreeMaker = Box<dyn Fn(&Path, AiAgent, Box<dyn FnOnce(PathBuf)>)>;

impl Default for AgentRuntime {
    fn default() -> Self {
        let start = Instant::now();
        Self {
            clock: RefCell::new(Rc::new(move || start.elapsed())),
            timer: slint::Timer::default(),
            ticking: Cell::new(false),
            listeners: RefCell::default(),
            summary_listeners: RefCell::default(),
            worktree_maker: RefCell::default(),
        }
    }
}

impl AgentRuntime {
    pub(super) fn now(&self) -> Duration {
        (self.clock.borrow())()
    }
}

/// Every session of every repository: the open repository's (`shell`,
/// `parked`) and the kept ones, with the repository each belongs to.
fn all_shells_mut(state: &mut State) -> Vec<(Option<PathBuf>, &mut Shell)> {
    let open = state.repository.clone();
    let mut shells: Vec<(Option<PathBuf>, &mut Shell)> = Vec::new();
    shells.push((open.clone(), &mut state.shell));
    shells.extend(state.parked.iter_mut().map(|shell| (open.clone(), shell)));
    for (root, kept) in &mut state.kept {
        shells.push((Some(root.clone()), &mut kept.shell));
        shells.extend(
            kept.parked
                .iter_mut()
                .map(|shell| (Some(root.clone()), shell)),
        );
    }
    shells
}

fn all_shells(state: &State) -> Vec<(Option<&Path>, &Shell)> {
    let open = state.repository.as_deref();
    let mut shells: Vec<(Option<&Path>, &Shell)> = vec![(open, &state.shell)];
    shells.extend(state.parked.iter().map(|shell| (open, shell)));
    for (root, kept) in &state.kept {
        shells.push((Some(root.as_path()), &kept.shell));
        shells.extend(
            kept.parked
                .iter()
                .map(|shell| (Some(root.as_path()), shell)),
        );
    }
    shells
}

impl TerminalController {
    /// Replaces the clock agent trackers use (tests).
    #[cfg(test)]
    pub(crate) fn set_agent_clock(&self, clock: AgentClock) {
        *self.agents.clock.borrow_mut() = clock;
    }

    /// Adds a listener told about every agent state change.
    pub(crate) fn add_agent_listener(&self, listener: AgentListener) {
        self.agents.listeners.borrow_mut().push(listener);
    }

    /// Adds a listener told whenever any agent's state or tabs changed.
    pub(crate) fn add_agent_summary_listener(&self, listener: Box<dyn Fn()>) {
        self.agents.summary_listeners.borrow_mut().push(listener);
    }

    /// Sets how worktrees for agents are created.
    pub(crate) fn set_worktree_maker(&self, maker: WorktreeMaker) {
        *self.agents.worktree_maker.borrow_mut() = Some(maker);
    }

    /// The window gained or lost keyboard focus.
    pub(crate) fn set_window_focused(&self, focused: bool) {
        self.state.borrow_mut().window_focused = focused;
        if focused {
            self.mark_shown_agent_seen();
        }
    }

    /// Shows the Agent button for the installed agents, the chosen one,
    /// and the open repository.
    pub(crate) fn show_agent_launcher(&self) {
        let view = {
            let state = self.state.borrow();
            let config = &state.assist_config;
            present_agent_launcher(
                config.installed.as_ref(),
                config.agent,
                state.repository.is_some(),
            )
        };
        if let Some(window) = self.window.upgrade() {
            apply_agent_launcher(&window, &view);
        }
    }

    /// Starts agent `index` of the Agent button's list (see
    /// [`present_agent_launcher`]) in a new tab.
    pub(crate) fn launch_agent(self: &Rc<Self>, index: usize, mode: AgentLaunchModeView) {
        let (agent, root) = {
            let state = self.state.borrow();
            let agent = launcher_agent(state.assist_config.installed.as_ref(), index);
            (agent, state.repository.clone())
        };
        let (Some(agent), Some(root)) = (agent, root) else {
            return;
        };
        match mode {
            AgentLaunchModeView::NewSession => {
                self.open_agent_tab(AgentTab::new(agent, false, None))
            }
            AgentLaunchModeView::Resume => self.open_agent_tab(AgentTab::new(agent, true, None)),
            AgentLaunchModeView::Worktree => {
                let maker = self.agents.worktree_maker.borrow();
                let Some(maker) = maker.as_ref() else {
                    return;
                };
                let weak = Rc::downgrade(self);
                let expected = root.clone();
                maker(
                    &root,
                    agent,
                    Box::new(move |worktree| {
                        let Some(this) = weak.upgrade() else {
                            return;
                        };
                        // The tab belongs to the repository it was asked in.
                        if this.state.borrow().repository.as_deref() == Some(expected.as_path()) {
                            this.open_agent_tab(AgentTab::new(agent, false, Some(worktree)));
                        }
                    }),
                );
            }
        }
    }

    /// Opens `tab` after the existing tabs, shows it, and starts it.
    fn open_agent_tab(self: &Rc<Self>, tab: AgentTab) {
        {
            let mut state = self.state.borrow_mut();
            if state.repository.is_none() {
                return;
            }
            let shell = state.new_tab(Some(tab));
            let previous = std::mem::replace(&mut state.shell, shell);
            state.parked.push(previous);
        }
        self.select_tab(TerminalTabView::Shell);
        self.show_sessions();
        self.show_shell();
        self.ensure_session();
        self.agents_changed();
    }

    /// Shows a shell tab (the first one, or a new one when only agents
    /// run), so commands from the agent chat do not go to an agent.
    pub(super) fn show_a_shell_tab(self: &Rc<Self>) {
        let index = {
            let state = self.state.borrow();
            if state.shell.agent.is_none() {
                return;
            }
            state.tabs().iter().position(|shell| shell.agent.is_none())
        };
        match index {
            Some(index) => self.select_session(index),
            None => self.new_session(),
        }
    }

    /// Applies `signal` to the agent in the shown tab.
    pub(super) fn agent_signal_shown(&self, signal: AgentSignal) {
        let now = self.agents.now();
        let notice = {
            let mut state = self.state.borrow_mut();
            let repository = state.repository.clone();
            let shell = &mut state.shell;
            let id = shell.id;
            let Some(tab) = shell.agent.as_mut() else {
                return;
            };
            tab.tracker
                .signal(signal, now)
                .zip(repository)
                .map(|(new_state, repository)| (repository, id, tab.agent, tab.place(), new_state))
        };
        if let Some((repository, tab, agent, place, state)) = notice {
            self.notify_agent(repository, tab, agent, place, state);
            self.after_agent_changes();
        }
    }

    /// Takes the agents' progress reports and terminal activity and
    /// updates their states.
    pub(super) fn poll_agents(&self) {
        let reports = self.services.agent_reports.take();
        let now = self.agents.now();
        let mut notices = Vec::new();
        {
            let mut state = self.state.borrow_mut();
            for (repository, shell) in all_shells_mut(&mut state) {
                let id = shell.id;
                let Some(tab) = shell.agent.as_mut() else {
                    continue;
                };
                let mut signals: Vec<AgentSignal> = reports
                    .iter()
                    .filter(|report| report.report_id == id)
                    .map(|report| AgentSignal::Hook(report.event))
                    .collect();
                if let Some(session) = shell.session.as_mut() {
                    let activity = session.take_activity();
                    if activity.output {
                        signals.push(AgentSignal::Output);
                    }
                    if activity.alert {
                        signals.push(AgentSignal::Alert);
                    }
                    if let Some(code) = activity.exit_code {
                        signals.push(AgentSignal::Exited(code));
                        if shell.status == TerminalStatusView::Running {
                            shell.status = TerminalStatusView::Exited(code);
                        }
                    }
                }
                for signal in signals {
                    if let Some(new_state) = tab.tracker.signal(signal, now)
                        && let Some(repository) = repository.clone()
                    {
                        notices.push((repository, id, tab.agent, tab.place(), new_state));
                    }
                }
            }
        }
        if notices.is_empty() {
            self.schedule_ticks();
            return;
        }
        for (repository, tab, agent, place, state) in notices {
            self.notify_agent(repository, tab, agent, place, state);
        }
        self.after_agent_changes();
    }

    /// Checks quiet periods of working agents.
    fn tick_agents(&self) {
        let now = self.agents.now();
        let notices: Vec<_> = {
            let mut state = self.state.borrow_mut();
            all_shells_mut(&mut state)
                .into_iter()
                .filter_map(|(repository, shell)| {
                    let id = shell.id;
                    let tab = shell.agent.as_mut()?;
                    let new_state = tab.tracker.tick(now)?;
                    Some((repository?, id, tab.agent, tab.place(), new_state))
                })
                .collect()
        };
        if notices.is_empty() {
            self.schedule_ticks();
            return;
        }
        for (repository, tab, agent, place, state) in notices {
            self.notify_agent(repository, tab, agent, place, state);
        }
        self.after_agent_changes();
    }

    /// Runs the quiet-period timer while any agent needs it.
    fn schedule_ticks(&self) {
        let needed = all_shells(&self.state.borrow()).iter().any(|(_, shell)| {
            shell
                .agent
                .as_ref()
                .is_some_and(|tab| tab.tracker.needs_ticks())
        });
        if needed == self.agents.ticking.get() {
            return;
        }
        self.agents.ticking.set(needed);
        if !needed {
            self.agents.timer.stop();
            return;
        }
        let weak = self.self_weak();
        self.agents
            .timer
            .start(slint::TimerMode::Repeated, TICK_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.tick_agents();
                }
            });
    }

    /// Checks quiet periods now (tests; the timer does it otherwise).
    #[cfg(test)]
    pub(crate) fn tick_agents_now(&self) {
        self.tick_agents();
    }

    /// Whether the quiet-period timer runs (tests).
    #[cfg(test)]
    pub(crate) fn agent_ticks_running(&self) -> bool {
        self.agents.ticking.get()
    }

    /// Tells the listeners about a state change.
    fn notify_agent(
        &self,
        repository: PathBuf,
        tab: u64,
        agent: AiAgent,
        place: String,
        state: AgentRunState,
    ) {
        let looking = self.is_looking_at(&repository, tab);
        let place = if place.is_empty() {
            repository_display_name(&repository)
        } else {
            place
        };
        let notice = AgentNotice {
            repository,
            tab,
            agent,
            place,
            state,
            looking,
        };
        for listener in self.agents.listeners.borrow().iter() {
            listener(&notice);
        }
    }

    /// Whether the user sees tab `tab` of `repository` now.
    fn is_looking_at(&self, repository: &Path, tab: u64) -> bool {
        let state = self.state.borrow();
        state.window_focused
            && state.panel_open
            && state.tab == TerminalTabView::Shell
            && state.shell.id == tab
            && state.repository.as_deref() == Some(repository)
    }

    /// Redraws what agent states affect, after any change.
    fn after_agent_changes(&self) {
        self.mark_shown_agent_seen_quietly();
        self.show_sessions();
        self.schedule_ticks();
        self.agents_changed();
    }

    /// Tells the summary listeners that agents changed.
    pub(super) fn agents_changed(&self) {
        for listener in self.agents.summary_listeners.borrow().iter() {
            listener();
        }
    }

    /// The shown agent's news is seen while the user looks at it.
    pub(super) fn mark_shown_agent_seen(&self) {
        if self.mark_shown_agent_seen_quietly() {
            self.show_sessions();
            self.agents_changed();
        }
    }

    fn mark_shown_agent_seen_quietly(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let looking =
            state.window_focused && state.panel_open && state.tab == TerminalTabView::Shell;
        match state.shell.agent.as_mut() {
            Some(tab) if looking && tab.tracker.unread() => {
                tab.tracker.seen();
                true
            }
            _ => false,
        }
    }

    /// Counts of agents working and needing the user, in every repository.
    pub(crate) fn agent_counts(&self) -> (usize, usize) {
        let state = self.state.borrow();
        let states: Vec<AgentRunState> = all_shells(&state)
            .iter()
            .filter_map(|(_, shell)| shell.agent_state())
            .collect();
        let working = states
            .iter()
            .filter(|state| **state == AgentRunState::Working)
            .count();
        let attention = states
            .iter()
            .filter(|state| **state == AgentRunState::NeedsAttention)
            .count();
        (working, attention)
    }

    /// What the agents of each repository with agents are doing, for
    /// badges: the most urgent state (needing the user, then finished and
    /// unread, then working).
    pub(crate) fn repository_agent_states(&self) -> Vec<(PathBuf, AgentTabStateView)> {
        let state = self.state.borrow();
        let mut found: Vec<(PathBuf, AgentTabStateView)> = Vec::new();
        for (repository, shell) in all_shells(&state) {
            let (Some(repository), Some(tab)) = (repository, shell.agent.as_ref()) else {
                continue;
            };
            let view = match tab.tracker.state() {
                AgentRunState::NeedsAttention => AgentTabStateView::Attention,
                AgentRunState::Done if tab.tracker.unread() => AgentTabStateView::Done,
                AgentRunState::Working => AgentTabStateView::Working,
                _ => continue,
            };
            let rank = |view: AgentTabStateView| match view {
                AgentTabStateView::Attention => 3,
                AgentTabStateView::Done => 2,
                _ => 1,
            };
            match found.iter_mut().find(|(root, _)| root == repository) {
                Some((_, current)) if rank(view) > rank(*current) => *current = view,
                Some(_) => {}
                None => found.push((repository.to_owned(), view)),
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    /// The tab of the first agent needing the user (else finished and
    /// unread) in any repository.
    pub(crate) fn agent_to_focus(&self) -> Option<(PathBuf, u64)> {
        let state = self.state.borrow();
        let shells = all_shells(&state);
        let find = |wanted: &dyn Fn(&AgentTab) -> bool| {
            shells.iter().find_map(|(repository, shell)| {
                let tab = shell.agent.as_ref()?;
                let repository = (*repository)?;
                wanted(tab).then(|| (repository.to_owned(), shell.id))
            })
        };
        find(&|tab| tab.tracker.state() == AgentRunState::NeedsAttention)
            .or_else(|| find(&|tab| tab.tracker.unread()))
    }

    /// Shows tab `tab` of `repository` once that repository is open (at
    /// once when it is). Returns whether it is open now.
    pub(crate) fn focus_tab(self: &Rc<Self>, repository: &Path, tab: u64) -> bool {
        self.state.borrow_mut().pending_focus = Some((repository.to_owned(), tab));
        let open = self.state.borrow().repository.as_deref() == Some(repository);
        if open {
            self.focus_pending_tab();
        }
        open
    }

    /// Shows the tab a notification asked for, if its repository is open.
    pub(super) fn focus_pending_tab(self: &Rc<Self>) {
        let index = {
            let mut state = self.state.borrow_mut();
            let Some((repository, tab)) = state.pending_focus.clone() else {
                return;
            };
            if state.repository.as_deref() != Some(repository.as_path()) {
                return;
            }
            state.pending_focus = None;
            state.tabs().iter().position(|shell| shell.id == tab)
        };
        if let Some(index) = index {
            self.select_session(index);
        }
    }

    /// Closes the session tab at `index` (in tab order), asking first when
    /// an agent there is busy. The last tab is replaced by a new shell.
    pub(crate) fn close_session(self: &Rc<Self>, index: usize) {
        let (id, row) = {
            let state = self.state.borrow();
            let Some(repository) = state.repository.clone() else {
                return;
            };
            let Some(shell) = state.tabs().get(index).copied() else {
                return;
            };
            let busy = shell.agent_state().is_some_and(AgentRunState::is_busy);
            (
                shell.id,
                busy.then(|| shell.stop_row(&repository)).flatten(),
            )
        };
        match row {
            Some(row) => {
                let weak = Rc::downgrade(self);
                self.ask_before_stopping(
                    AgentStopKindView::CloseTab,
                    vec![row],
                    Box::new(move || {
                        if let Some(this) = weak.upgrade() {
                            this.close_tab(id);
                        }
                    }),
                );
            }
            None => self.close_tab(id),
        }
    }

    /// Ends and removes tab `id` of the open repository.
    fn close_tab(self: &Rc<Self>, id: u64) {
        let (removed, shown_changed) = {
            let mut state = self.state.borrow_mut();
            if state.shell.id == id {
                // Show the tab after it, else the one before.
                let tabs: Vec<u64> = state.tabs().iter().map(|shell| shell.id).collect();
                let position = tabs.iter().position(|tab| *tab == id).unwrap_or(0);
                let next = tabs
                    .get(position + 1)
                    .or_else(|| position.checked_sub(1).and_then(|before| tabs.get(before)))
                    .copied();
                let replacement = match next
                    .and_then(|next| state.parked.iter().position(|shell| shell.id == next))
                {
                    Some(parked) => state.parked.remove(parked),
                    None => state.new_shell(),
                };
                (Some(std::mem::replace(&mut state.shell, replacement)), true)
            } else {
                let position = state.parked.iter().position(|shell| shell.id == id);
                (
                    position.map(|position| state.parked.remove(position)),
                    false,
                )
            }
        };
        if let Some(shell) = removed {
            shell.end();
        }
        self.show_sessions();
        if shown_changed {
            self.select_tab(TerminalTabView::Shell);
            self.show_shell();
            self.ensure_session();
        }
        self.agents_changed();
    }

    /// Before another repository opens: with sessions not kept, asks
    /// whether to stop the open repository's running agents. Runs `then`
    /// at once when there is nothing to ask, or once confirmed.
    pub(crate) fn guard_repository_switch(&self, then: Box<dyn FnOnce()>) {
        let rows = {
            let state = self.state.borrow();
            match (&state.repository, state.keep_sessions) {
                (Some(repository), false) => state
                    .parked
                    .iter()
                    .chain(std::iter::once(&state.shell))
                    .filter(|shell| shell.agent_state().is_some_and(AgentRunState::is_running))
                    .filter_map(|shell| shell.stop_row(repository))
                    .collect(),
                _ => Vec::new(),
            }
        };
        self.guard(AgentStopKindView::SwitchRepository, rows, then);
    }

    /// Before quitting: asks whether to stop agents that are working or
    /// waiting for the user, in any repository. Runs `then` at once when
    /// there is nothing to ask, or once confirmed.
    pub(crate) fn guard_quit(&self, then: Box<dyn FnOnce()>) {
        let rows = {
            let state = self.state.borrow();
            all_shells(&state)
                .into_iter()
                .filter(|(_, shell)| shell.agent_state().is_some_and(AgentRunState::is_busy))
                .filter_map(|(repository, shell)| shell.stop_row(repository?))
                .collect()
        };
        self.guard(AgentStopKindView::Quit, rows, then);
    }

    fn guard(&self, kind: AgentStopKindView, rows: Vec<AgentStopRowView>, then: Box<dyn FnOnce()>) {
        if rows.is_empty() {
            then();
            return;
        }
        self.ask_before_stopping(kind, rows, then);
    }

    fn ask_before_stopping(
        &self,
        kind: AgentStopKindView,
        agents: Vec<AgentStopRowView>,
        then: Box<dyn FnOnce()>,
    ) {
        // A newer question replaces one still open.
        self.state.borrow_mut().stop = Some(PendingStop { then });
        if let Some(window) = self.window.upgrade() {
            apply_agent_stop(
                &window,
                &AgentStopView {
                    open: true,
                    kind,
                    agents,
                },
            );
        }
    }

    /// The user confirmed stopping the agents.
    pub(crate) fn stop_confirmed(&self) {
        let pending = self.close_stop();
        if let Some(pending) = pending {
            (pending.then)();
        }
    }

    /// The user kept the agents running.
    pub(crate) fn stop_cancelled(&self) {
        drop(self.close_stop());
    }

    /// What the open stop confirmation asks about (tests).
    #[cfg(test)]
    pub(crate) fn stop_asked(&self) -> Option<crate::ui::AgentStopKind> {
        let window = self.window.upgrade()?;
        let bridge = slint::ComponentHandle::global::<crate::ui::TerminalBridge>(&window);
        (self.state.borrow().stop.is_some() && bridge.get_stop_open())
            .then(|| bridge.get_stop_kind())
    }

    fn close_stop(&self) -> Option<PendingStop> {
        let pending = self.state.borrow_mut().stop.take();
        if let Some(window) = self.window.upgrade() {
            apply_agent_stop(&window, &AgentStopView::default());
        }
        pending
    }

    fn self_weak(&self) -> std::rc::Weak<Self> {
        self.weak_self.borrow().clone()
    }
}
