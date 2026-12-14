//! Runs the bottom panel: the terminal session in the open repository and
//! the Git output tab.
//!
//! Thread ownership: the [`TerminalController`] and its session handle live
//! on the UI thread. Starting a session and reading the clipboard run on
//! the [`RepositoryWorker`]. Session output and git activity are reported
//! from other threads through a [`ChangeSignal`], which wakes one future on
//! the UI thread; it then takes a snapshot and updates the window. No lock
//! is held while the window is updated.
//!
//! Each repository has its own terminal tabs. With the keep-sessions
//! setting on, the tabs of a repository that is no longer open keep
//! running in memory (`State::kept`) and come back when it opens again;
//! nothing is kept across restarts. With it off, they end.
//!
//! Terminal AI assist (see the `assist` child module) asks the agent on the
//! `terminal-assist` worker; its results come back to the UI thread the
//! same way, through a future run with the local spawner.

mod agents;
mod assist;

pub(crate) use agents::{AgentNotice, AgentTab};
pub(crate) use assist::operating_system_name;

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

use cherry_git_application::{
    AgentHookFeed, AskTerminalAssist, CancellationToken, Clipboard, GitActivityFeed, OpenTerminal,
    TerminalChangeListener, TerminalError, TerminalLaunch, TerminalProgram, TerminalSession,
};
use cherry_git_domain::{
    AgentSignal, CursorPosition, GridPoint, KeyModifiers, MouseAction, MouseButton, MouseInput,
    MouseReporting, PromptState, ShellKind, TerminalKey, TerminalScreen, TerminalSelection,
    TerminalSize, WheelDirection, encode_key, encode_mouse, encode_paste, repository_display_name,
    word_at,
};

use crate::bindings::{
    apply_git_output, apply_terminal_autofocus, apply_terminal_header, apply_terminal_screen,
    apply_terminal_sessions, apply_terminal_status, apply_terminal_tab,
};
use crate::presenters::{
    AssistAnchor, present_git_output, present_selection, present_terminal_screen,
};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::terminal_assist::AssistFlow;
use crate::ui::MainWindow;
use crate::view_models::{
    AssistCardView, AssistHintView, PointerAction, SessionTabView, TerminalScreenViewModel,
    TerminalStatusView, TerminalTabView,
};

/// Most arrow-key presses or wheel reports one wheel movement sends to a
/// program.
const MAX_WHEEL_STEPS: u32 = 10;

/// Terminal use cases and capabilities.
#[derive(Clone)]
pub struct TerminalServices {
    /// Starts the user's shell in a pseudo-terminal (run on a worker).
    pub open_terminal: OpenTerminal,
    /// Reads text to paste (run on a worker).
    pub clipboard: Arc<dyn Clipboard>,
    /// Git commands the application ran.
    pub git_activity: Arc<GitActivityFeed>,
    /// Asks the AI agent about terminal requests (run on a worker).
    pub ask_assist: AskTerminalAssist,
    /// Progress reports of agents running in terminal tabs.
    pub agent_reports: Arc<AgentHookFeed>,
}

/// Terminal modes that affect input, from the latest snapshot.
#[derive(Debug, Default, Clone, Copy)]
struct Modes {
    application_cursor: bool,
    bracketed_paste: bool,
    alternate_screen: bool,
    mouse_reporting: Option<MouseReporting>,
}

impl Modes {
    fn of(screen: &TerminalScreen) -> Self {
        Self {
            application_cursor: screen.application_cursor,
            bracketed_paste: screen.bracketed_paste,
            alternate_screen: screen.alternate_screen,
            mouse_reporting: screen.mouse_reporting,
        }
    }
}

/// The bottom panel's state. The terminal sessions are `shell` (the one
/// shown) and `parked` (the other tabs); the rest belongs to the panel and
/// to what the window shows.
#[derive(Default)]
struct State {
    panel_open: bool,
    repository: Option<PathBuf>,
    /// Numbers start requests; a result whose number no session waits for
    /// is stale and discarded.
    generation: u64,
    /// Identifies the next session (unique for the controller's lifetime).
    next_id: u64,
    size: TerminalSize,
    /// The screen the window shows (that of `shell`).
    shown: TerminalScreenViewModel,
    tab: TerminalTabView,
    git_version: Option<u64>,
    assist_config: assist::AssistConfig,
    /// What the assist card and hint currently show.
    assist_card: AssistCardView,
    assist_hint: AssistHintView,
    /// The session shown in the terminal.
    shell: Shell,
    /// The other sessions, in no particular order (tabs are in `id` order).
    parked: Vec<Shell>,
    /// Whether switching repositories keeps the sessions of the one left.
    keep_sessions: bool,
    /// Sessions of repositories that are not open, by repository root.
    kept: HashMap<PathBuf, RepositorySessions>,
    /// The window has keyboard focus (the user may be looking at it).
    window_focused: bool,
    /// Agents waiting for the user's confirmation before they stop.
    stop: Option<agents::PendingStop>,
    /// A tab to show once its repository opens (after a notification
    /// was clicked): the repository root and the tab id.
    pending_focus: Option<(PathBuf, u64)>,
    /// The mouse button held over the terminal, if any.
    mouse_held: Option<MouseButton>,
    /// Selected text of the shown session, if any.
    selection: Option<TerminalSelection>,
    /// Where a selecting drag started, while the left button is held.
    selection_anchor: Option<GridPoint>,
    /// The screen last shown (to place and redraw the selection).
    screen: TerminalScreen,
    /// The cell the pointer was last reported over (motion is reported
    /// only when it reaches another cell).
    mouse_cell: Option<CursorPosition>,
}

impl State {
    /// The absolute cell for `position` on the shown screen.
    fn grid_point(&self, position: CursorPosition) -> GridPoint {
        GridPoint {
            row: self.screen.first_row + usize::from(position.row),
            column: position.column,
        }
    }

    /// Whether clicks select text: the program did not ask for mouse
    /// events, or Shift is held.
    fn selects(&self, shift: bool) -> bool {
        shift
            || self.shell.modes.mouse_reporting.is_none()
            || self.shell.status != TerminalStatusView::Running
    }
}

/// The terminal tabs of a repository that is not open (`shell` was shown).
struct RepositorySessions {
    shell: Shell,
    parked: Vec<Shell>,
}

impl RepositorySessions {
    fn into_shells(self) -> impl Iterator<Item = Shell> {
        std::iter::once(self.shell).chain(self.parked)
    }
}

impl State {
    /// A new shell tab numbered after the existing shell tabs.
    fn new_shell(&mut self) -> Shell {
        self.new_tab(None)
    }

    /// A new tab running `agent` (`None`: the shell), numbered after the
    /// existing tabs of the same kind.
    fn new_tab(&mut self, agent: Option<AgentTab>) -> Shell {
        self.next_id += 1;
        let kind = agent.as_ref().map(|tab| tab.agent);
        let number = self
            .parked
            .iter()
            .chain(std::iter::once(&self.shell))
            .filter(|shell| shell.agent.as_ref().map(|tab| tab.agent) == kind)
            .map(|shell| shell.number)
            .max()
            .unwrap_or(0)
            + 1;
        Shell {
            id: self.next_id,
            number,
            agent,
            ..Shell::default()
        }
    }

    /// The sessions in tab order.
    fn tabs(&self) -> Vec<&Shell> {
        let mut tabs: Vec<&Shell> = self
            .parked
            .iter()
            .chain(std::iter::once(&self.shell))
            .collect();
        tabs.sort_by_key(|shell| shell.id);
        tabs
    }

    /// The session waiting for start request `generation`.
    fn starting_mut(&mut self, generation: u64) -> Option<&mut Shell> {
        let wanted = Some(generation);
        if self.shell.starting == wanted {
            return Some(&mut self.shell);
        }
        self.parked
            .iter_mut()
            .find(|shell| shell.starting == wanted)
    }

    /// The session with `id`.
    fn shell_mut(&mut self, id: u64) -> Option<&mut Shell> {
        if self.shell.id == id {
            return Some(&mut self.shell);
        }
        self.parked.iter_mut().find(|shell| shell.id == id)
    }

    /// Every session, shown or not.
    fn shells_mut(&mut self) -> impl Iterator<Item = &mut Shell> {
        std::iter::once(&mut self.shell).chain(self.parked.iter_mut())
    }
}

/// One terminal session tab.
#[derive(Default)]
struct Shell {
    /// Unique for the controller's lifetime.
    id: u64,
    /// Shown after the tab label from 2 on.
    number: u32,
    session: Option<Box<dyn TerminalSession>>,
    status: TerminalStatusView,
    /// The start request this tab waits for.
    starting: Option<u64>,
    modes: Modes,
    /// Shell integration state from the latest snapshot.
    prompt: PromptState,
    /// `prompts_shown` when Enter last went to the shell: until a newer
    /// prompt appears, a command may be running and reading input.
    awaiting_prompt: Option<u64>,
    /// Terminal AI assist.
    assist: AssistFlow,
    /// Cancels the agent request in flight.
    assist_cancel: Option<CancellationToken>,
    /// The prompt line the assist box sits under.
    assist_anchor: AssistAnchor,
    /// A command from the agent chat waiting for the shell to start.
    agent_input: Option<AgentInput>,
    /// A command from the agent chat running in the shell: `prompts_shown`
    /// when it was sent, and who to tell its exit code.
    agent_run: Option<(u64, AgentRunFinished)>,
    /// The AI agent the tab runs (`None`: the user's shell).
    agent: Option<AgentTab>,
}

impl Shell {
    /// Puts the tab away while its repository is not open, keeping the
    /// session running. Its work is cancelled: agent requests (the assist
    /// state is forgotten), agent commands (reported with an unknown exit
    /// code), and a start in progress (started again when shown).
    fn suspend(&mut self) {
        // The only effect of a reset is cancelling, done below.
        let _ = self.assist.reset();
        if let Some(cancel) = self.assist_cancel.take() {
            cancel.cancel();
        }
        self.awaiting_prompt = None;
        self.assist_anchor = AssistAnchor::default();
        if self.starting.take().is_some() {
            self.status = TerminalStatusView::Idle;
        }
        if let Some(AgentInput {
            finished: Some(finished),
            ..
        }) = self.agent_input.take()
        {
            finished(None);
        }
        if let Some((_, finished)) = self.agent_run.take() {
            finished(None);
        }
    }

    /// Ends the session and cancels its work (see [`Self::suspend`]).
    fn end(mut self) {
        self.suspend();
        if let Some(mut session) = self.session.take() {
            session.terminate();
        }
    }
}

/// Told the exit code of a command the agent chat ran in the terminal
/// (`None`: unknown).
pub(crate) type AgentRunFinished = Box<dyn FnOnce(Option<i32>)>;

/// A command from the agent chat for the terminal.
struct AgentInput {
    command: String,
    /// Run it (else only type it).
    finished: Option<AgentRunFinished>,
}

/// UI-thread handle for the bottom panel; see the module documentation.
pub(crate) struct TerminalController {
    window: slint::Weak<MainWindow>,
    services: TerminalServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    /// Runs agent requests (which may take a minute) apart from other work.
    assist_worker: Rc<RepositoryWorker>,
    signal: ChangeSignal,
    shell_name: String,
    shell_kind: ShellKind,
    /// Describes the open repository for the agent.
    describe_repository: RefCell<Option<assist::RepositoryDescriber>>,
    state: RefCell<State>,
    /// Agent tabs: the clock, quiet-period checks, and who is told about
    /// state changes.
    agents: agents::AgentRuntime,
    /// The controller itself, for timer callbacks.
    weak_self: RefCell<Weak<Self>>,
}

impl TerminalController {
    /// Creates the controller and starts listening for changes.
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        services: TerminalServices,
        worker: Rc<RepositoryWorker>,
        assist_worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
    ) -> Rc<Self> {
        let shell_name = services.open_terminal.shell_name();
        let shell_kind = services.open_terminal.shell_kind();
        let controller = Rc::new(Self {
            window,
            services,
            worker,
            spawn,
            assist_worker,
            signal: ChangeSignal::default(),
            shell_name,
            shell_kind,
            describe_repository: RefCell::new(None),
            state: RefCell::default(),
            agents: agents::AgentRuntime::default(),
            weak_self: RefCell::new(Weak::new()),
        });
        *controller.weak_self.borrow_mut() = Rc::downgrade(&controller);
        controller
            .services
            .git_activity
            .set_listener(controller.signal.notifier());
        controller
            .services
            .agent_reports
            .set_listener(controller.signal.notifier());
        {
            let mut state = controller.state.borrow_mut();
            state.keep_sessions = true;
            state.window_focused = true;
            state.shell = state.new_shell();
        }
        controller.listen();
        controller.show_header();
        controller.show_sessions();
        controller.refresh_git_output();
        controller
    }

    /// Refreshes the panel whenever the session or git activity changes,
    /// for as long as the controller exists.
    fn listen(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        let signal = self.signal.clone();
        (self.spawn)(Box::pin(async move {
            loop {
                signal.changed().await;
                let Some(controller) = weak.upgrade() else {
                    break;
                };
                controller.poll_agents();
                controller.refresh();
                controller.refresh_git_output();
            }
        }));
    }

    /// The panel was shown or hidden; `by_user` when the user did it (the
    /// terminal then takes focus when it appears). A session starts when
    /// the panel is shown with a repository open.
    pub(crate) fn set_panel_open(self: &Rc<Self>, open: bool, by_user: bool) {
        if open
            && by_user
            && let Some(window) = self.window.upgrade()
        {
            apply_terminal_autofocus(&window);
        }
        self.state.borrow_mut().panel_open = open;
        if open {
            self.ensure_session();
            self.mark_shown_agent_seen();
        }
    }

    /// The open repository changed (`None`: none is open). The sessions of
    /// the repository left are kept (see [`Self::set_keep_sessions`]) or
    /// end; those kept for the new repository come back, or one starts
    /// there when the panel is shown.
    pub(crate) fn set_repository(self: &Rc<Self>, root: Option<&Path>) {
        let ended = {
            let mut state = self.state.borrow_mut();
            if state.repository.as_deref() == root {
                return;
            }
            let left = std::mem::replace(&mut state.repository, root.map(Path::to_owned));
            let mut old = RepositorySessions {
                shell: std::mem::take(&mut state.shell),
                parked: std::mem::take(&mut state.parked),
            };
            // Numbered after the tabs now in place (none), so from 1.
            (state.shell, state.parked) = match root.and_then(|root| state.kept.remove(root)) {
                Some(kept) => (kept.shell, kept.parked),
                None => (state.new_shell(), Vec::new()),
            };
            // The terminal area may have changed size while they were away.
            let size = state.size;
            for shell in state.shells_mut() {
                if let Some(session) = shell.session.as_mut()
                    && let Err(error) = session.resize(size)
                {
                    tracing::warn!(%error, "could not resize the terminal");
                }
            }
            match left {
                Some(left) if state.keep_sessions => {
                    old.shell.suspend();
                    old.parked.iter_mut().for_each(Shell::suspend);
                    state.kept.insert(left, old);
                    None
                }
                _ => Some(old),
            }
        };
        for shell in ended.into_iter().flat_map(RepositorySessions::into_shells) {
            shell.end();
        }
        self.show_shell();
        self.show_header();
        self.show_sessions();
        self.ensure_session();
        self.show_agent_launcher();
        self.focus_pending_tab();
        self.agents_changed();
    }

    /// Whether switching repositories keeps the sessions of the repository
    /// left (on at first). Turning it off ends those kept for repositories
    /// not open.
    pub(crate) fn set_keep_sessions(&self, keep: bool) {
        let ended: Vec<RepositorySessions> = {
            let mut state = self.state.borrow_mut();
            state.keep_sessions = keep;
            if keep {
                return;
            }
            state.kept.drain().map(|(_, kept)| kept).collect()
        };
        for shell in ended.into_iter().flat_map(RepositorySessions::into_shells) {
            shell.end();
        }
    }

    fn ensure_session(self: &Rc<Self>) {
        let start = {
            let state = self.state.borrow();
            state.panel_open
                && state.repository.is_some()
                && state.shell.session.is_none()
                && state.shell.status == TerminalStatusView::Idle
        };
        if start {
            self.start_session();
        }
    }

    fn start_session(self: &Rc<Self>) {
        let (launch, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.repository.clone() else {
                return;
            };
            state.generation += 1;
            let generation = state.generation;
            state.shell.starting = Some(generation);
            state.shell.status = TerminalStatusView::Starting;
            let id = state.shell.id;
            let (working_directory, program) = match &mut state.shell.agent {
                Some(tab) => (
                    tab.worktree.clone().unwrap_or(root),
                    TerminalProgram::Agent(tab.launch(id)),
                ),
                None => (root, TerminalProgram::Shell),
            };
            (
                TerminalLaunch {
                    working_directory,
                    size: state.size,
                    program,
                },
                generation,
            )
        };
        self.show_status();
        let open = self.services.open_terminal.clone();
        let notify = self.signal.notifier();
        let result = self.worker.run(move || open.execute(&launch, notify));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.finish_start(generation, result);
        }));
    }

    fn finish_start(
        &self,
        generation: u64,
        result: Option<Result<Box<dyn TerminalSession>, TerminalError>>,
    ) {
        let mut state = self.state.borrow_mut();
        let size = state.size;
        let Some(shell) = state.starting_mut(generation) else {
            drop(state);
            if let Some(Ok(mut session)) = result {
                session.terminate();
            }
            return;
        };
        shell.starting = None;
        let shown = shell.id;
        match result {
            Some(Ok(mut session)) => {
                if let Err(error) = session.resize(size) {
                    tracing::warn!(%error, "could not size the terminal");
                }
                shell.session = Some(session);
                shell.status = TerminalStatusView::Running;
                if let Some(tab) = shell.agent.as_mut() {
                    tab.tracker.signal(AgentSignal::Started, self.agents.now());
                }
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "could not start the terminal");
                shell.status = TerminalStatusView::Failed(error.to_string());
            }
            None => {
                tracing::error!("terminal start did not finish");
                shell.status = TerminalStatusView::Idle;
            }
        }
        let running = shell.status == TerminalStatusView::Running;
        let shown = state.shell.id == shown;
        drop(state);
        self.show_sessions();
        if !shown {
            return;
        }
        if running {
            self.refresh();
            self.send_agent_input();
        } else {
            self.show_status();
        }
    }

    /// Ends the session and starts a new one.
    fn restart(self: &Rc<Self>) {
        let old_session = {
            let mut state = self.state.borrow_mut();
            state.shell.status = TerminalStatusView::Idle;
            if let Some(tab) = state.shell.agent.as_mut() {
                tab.restart();
            }
            state.shell.session.take()
        };
        if let Some(mut session) = old_session {
            session.terminate();
        }
        self.reset_assist();
        self.abandon_agent_run();
        self.start_session();
    }

    /// The shell ended: an agent command waiting for its prompt is
    /// reported with an unknown exit code.
    fn abandon_agent_run(&self) {
        let finished = self.state.borrow_mut().shell.agent_run.take();
        if let Some((_, finished)) = finished {
            finished(None);
        }
    }

    /// Shows the session's current screen, and tells the agent chat about
    /// its commands that finished in other tabs.
    pub(crate) fn refresh(&self) {
        self.refresh_parked();
        let screen = match &self.state.borrow().shell.session {
            Some(session) => session.screen(),
            None => return,
        };
        let mut view = present_terminal_screen(&screen);
        {
            let mut state = self.state.borrow_mut();
            // Rows are counted differently on the other screen.
            if state.screen.alternate_screen != screen.alternate_screen {
                state.selection = None;
                state.selection_anchor = None;
            }
            present_selection(
                &mut view,
                &screen,
                state.selection.as_ref(),
                state.size.cols(),
            );
            state.shell.modes = Modes::of(&screen);
            if let (Some(code), TerminalStatusView::Running) =
                (screen.exit_code, &state.shell.status)
            {
                state.shell.status = TerminalStatusView::Exited(code);
            }
        }
        self.show_screen(view);
        self.show_status();
        self.assist_screen_changed(&screen);
        self.agent_screen_changed(&screen);
        self.state.borrow_mut().screen = screen;
    }

    /// Reports agent commands that finished in tabs not shown (the rest of
    /// their state is brought up to date when they are shown).
    fn refresh_parked(&self) {
        let finished: Vec<(AgentRunFinished, Option<i32>)> = {
            let mut state = self.state.borrow_mut();
            state
                .parked
                .iter_mut()
                .filter_map(|shell| {
                    let (shown, _) = shell.agent_run.as_ref()?;
                    let screen = shell.session.as_ref()?.screen();
                    if screen.prompt.prompts_shown <= *shown {
                        return None;
                    }
                    let (_, finished) = shell.agent_run.take()?;
                    Some((finished, screen.prompt.last_exit_code))
                })
                .collect()
        };
        for (finished, exit_code) in finished {
            finished(exit_code);
        }
    }

    /// Shows the Git output if it changed.
    pub(crate) fn refresh_git_output(&self) {
        let feed = &self.services.git_activity;
        if self.state.borrow().git_version == Some(feed.version()) {
            return;
        }
        let (records, version) = feed.records();
        self.state.borrow_mut().git_version = Some(version);
        if let Some(window) = self.window.upgrade() {
            apply_git_output(&window, &present_git_output(&records));
        }
    }

    /// A key was pressed in the terminal (see `TerminalBridge.key-pressed`).
    pub(crate) fn key_pressed(
        self: &Rc<Self>,
        text: &str,
        control: bool,
        alt: bool,
        shift: bool,
        alt_composes: bool,
    ) {
        let Some(key) = terminal_key(text) else {
            return;
        };
        let status = self.state.borrow().shell.status.clone();
        match status {
            TerminalStatusView::Running => {}
            TerminalStatusView::Exited(_) | TerminalStatusView::Failed(_) => {
                if key == TerminalKey::Enter {
                    self.restart();
                }
                return;
            }
            TerminalStatusView::Idle | TerminalStatusView::Starting => return,
        }
        if !self.assist_key(&key, control || alt) {
            return;
        }
        if shift {
            let page = i32::from(self.state.borrow().size.rows().saturating_sub(1)).max(1);
            match key {
                TerminalKey::PageUp => return self.scroll_view(page),
                TerminalKey::PageDown => return self.scroll_view(-page),
                TerminalKey::Insert => return self.paste(),
                _ => {}
            }
        }
        let modifiers = KeyModifiers {
            control,
            // Option types characters on macOS; it only modifies other keys.
            alt: alt && !(alt_composes && matches!(key, TerminalKey::Text(_))),
            shift,
        };
        let application_cursor = self.state.borrow().shell.modes.application_cursor;
        let bytes = encode_key(&key, modifiers, application_cursor);
        self.send(&bytes);
        if key == TerminalKey::Enter {
            let mut state = self.state.borrow_mut();
            state.shell.awaiting_prompt = Some(state.shell.prompt.prompts_shown);
            if state.shell.agent.is_some() {
                drop(state);
                self.agent_signal_shown(AgentSignal::Submitted);
            }
        }
    }

    /// Sends `bytes` to the shell, returning the view to the live screen.
    fn send(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut state = self.state.borrow_mut();
        let scrolled_back = state.shown.scrolled_back;
        let Some(session) = state.shell.session.as_mut() else {
            return;
        };
        if scrolled_back {
            session.scroll_to_bottom();
        }
        if let Err(error) = session.write(bytes) {
            tracing::warn!(%error, "could not send input to the terminal");
        }
    }

    /// Pastes the clipboard text into the terminal.
    pub(crate) fn paste(self: &Rc<Self>) {
        let clipboard = Arc::clone(&self.services.clipboard);
        let text = self.worker.run(move || clipboard.read_text());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            match text.await {
                Some(Ok(Some(text))) if !text.is_empty() => {
                    let bracketed = this.state.borrow().shell.modes.bracketed_paste;
                    this.send(&encode_paste(&text, bracketed));
                }
                Some(Err(error)) => tracing::warn!(%error, "could not read the clipboard"),
                _ => {}
            }
        }));
    }

    /// The terminal area changed size (see `TerminalBridge.resized`).
    pub(crate) fn resized(&self, width: f32, height: f32, cell_width: f32, cell_height: f32) {
        let Some(size) = TerminalSize::fit(width, height, cell_width, cell_height) else {
            return;
        };
        let mut state = self.state.borrow_mut();
        if state.size == size {
            return;
        }
        state.size = size;
        // Rows are laid out again at the new width.
        state.selection = None;
        state.selection_anchor = None;
        // Every tab shares the terminal area.
        for shell in state.shells_mut() {
            if let Some(session) = shell.session.as_mut()
                && let Err(error) = session.resize(size)
            {
                tracing::warn!(%error, "could not resize the terminal");
            }
        }
    }

    /// The wheel moved `rows` rows (positive: back into history) over the
    /// cell at `column`, `row` of the visible grid.
    ///
    /// Programs that asked for mouse events (such as AI agent CLIs) get wheel
    /// reports; pagers and editors on the alternate screen get arrow keys;
    /// otherwise the view scrolls through history. With `history` (Shift
    /// held) the view always scrolls through history.
    pub(crate) fn scrolled(&self, rows: i32, column: i32, row: i32, history: bool) {
        if rows == 0 {
            return;
        }
        let (modes, size) = {
            let state = self.state.borrow();
            (state.shell.modes, state.size)
        };
        if history {
            self.scroll_view(rows);
            return;
        }
        let steps = rows.unsigned_abs().min(MAX_WHEEL_STEPS);
        if let Some(reporting) = modes.mouse_reporting {
            let direction = if rows > 0 {
                WheelDirection::Up
            } else {
                WheelDirection::Down
            };
            let input = MouseInput {
                action: MouseAction::Wheel(direction),
                modifiers: KeyModifiers::default(),
                position: grid_position(column, row, size),
            };
            if let Some(bytes) = encode_mouse(input, reporting) {
                for _ in 0..steps {
                    self.send(&bytes);
                }
            }
            return;
        }
        if !modes.alternate_screen {
            self.scroll_view(rows);
            return;
        }
        let key = if rows > 0 {
            TerminalKey::Up
        } else {
            TerminalKey::Down
        };
        let bytes = encode_key(&key, KeyModifiers::default(), modes.application_cursor);
        for _ in 0..steps {
            self.send(&bytes);
        }
    }

    /// The pointer pressed, released, or moved over the cell at `column`,
    /// `row` of the visible grid.
    ///
    /// Programs that asked for mouse events get them (motion only when it
    /// reaches another cell). Otherwise, or with Shift held, dragging with
    /// the left button selects text and a press clears the selection.
    pub(crate) fn mouse_input(
        &self,
        action: PointerAction,
        column: i32,
        row: i32,
        modifiers: KeyModifiers,
    ) {
        let outcome = {
            let mut state = self.state.borrow_mut();
            let position = grid_position(column, row, state.size);
            let point = state.grid_point(position);
            let moved = state.mouse_cell != Some(position);
            state.mouse_cell = Some(position);
            // Shift bypasses the program's mouse reporting (to select).
            let reporting =
                state.shell.modes.mouse_reporting.filter(|_| {
                    !modifiers.shift && state.shell.status == TerminalStatusView::Running
                });
            match action {
                PointerAction::Press(button) => {
                    state.mouse_held = Some(button);
                    match reporting {
                        Some(reporting) => {
                            MouseOutcome::Report(MouseAction::Press(button), reporting)
                        }
                        None if button == MouseButton::Left => {
                            state.selection_anchor = Some(point);
                            MouseOutcome::Selection(state.selection.take().is_some())
                        }
                        None => MouseOutcome::Selection(false),
                    }
                }
                PointerAction::Release(button) => {
                    if state.mouse_held == Some(button) {
                        state.mouse_held = None;
                    }
                    if button == MouseButton::Left && state.selection_anchor.take().is_some() {
                        MouseOutcome::Selection(false)
                    } else {
                        match reporting {
                            Some(reporting) => {
                                MouseOutcome::Report(MouseAction::Release(button), reporting)
                            }
                            None => MouseOutcome::Selection(false),
                        }
                    }
                }
                PointerAction::Cancel => {
                    let held = state.mouse_held.take();
                    if state.selection_anchor.take().is_some() {
                        MouseOutcome::Selection(false)
                    } else {
                        match (held, reporting) {
                            (Some(button), Some(reporting)) => {
                                MouseOutcome::Report(MouseAction::Release(button), reporting)
                            }
                            _ => MouseOutcome::Selection(false),
                        }
                    }
                }
                PointerAction::Move if !moved => MouseOutcome::Selection(false),
                PointerAction::Move => {
                    if let Some(anchor) = state.selection_anchor {
                        state.selection = Some(TerminalSelection {
                            anchor,
                            head: point,
                        });
                        MouseOutcome::Selection(true)
                    } else {
                        match reporting {
                            Some(reporting) => {
                                MouseOutcome::Report(MouseAction::Move(state.mouse_held), reporting)
                            }
                            None => MouseOutcome::Selection(false),
                        }
                    }
                }
            }
            .with_position(position)
        };
        match outcome {
            (MouseOutcome::Selection(true), _) => self.show_selection(),
            (MouseOutcome::Selection(false), _) => {}
            (MouseOutcome::Report(action, reporting), position) => {
                let input = MouseInput {
                    action,
                    modifiers,
                    position,
                };
                if let Some(bytes) = encode_mouse(input, reporting) {
                    self.send(&bytes);
                }
            }
        }
    }

    /// Selects the word under the cell at `column`, `row` of the visible
    /// grid (a double click). Ignored when the click went to a program that
    /// asked for mouse events (unless Shift was held).
    pub(crate) fn select_word(&self, column: i32, row: i32, shift: bool) {
        {
            let mut state = self.state.borrow_mut();
            if !state.selects(shift) {
                return;
            }
            let position = grid_position(column, row, state.size);
            let columns = state.size.cols();
            let (first, last) = state
                .screen
                .rows
                .get(usize::from(position.row))
                .map_or((position.column, position.column), |line| {
                    word_at(line, position.column, columns)
                });
            let point = state.grid_point(position);
            state.selection_anchor = None;
            state.selection = Some(TerminalSelection {
                anchor: GridPoint {
                    column: first,
                    ..point
                },
                head: GridPoint {
                    column: last,
                    ..point
                },
            });
        }
        self.show_selection();
    }

    /// Selects the whole row `row` of the visible grid (a triple click);
    /// ignored like [`Self::select_word`].
    pub(crate) fn select_line(&self, row: i32, shift: bool) {
        {
            let mut state = self.state.borrow_mut();
            if !state.selects(shift) {
                return;
            }
            let point = state.grid_point(grid_position(0, row, state.size));
            let last = state.size.cols().saturating_sub(1);
            state.selection_anchor = None;
            state.selection = Some(TerminalSelection {
                anchor: point,
                head: GridPoint {
                    column: last,
                    ..point
                },
            });
        }
        self.show_selection();
    }

    /// Copies the selected text to the clipboard (nothing without a
    /// selection).
    pub(crate) fn copy_selection(self: &Rc<Self>) {
        let text = {
            let mut state = self.state.borrow_mut();
            let Some(selection) = state.selection else {
                return;
            };
            match state.shell.session.as_mut() {
                Some(session) => session.text_between(selection.start(), selection.end()),
                None => return,
            }
        };
        if text.is_empty() {
            return;
        }
        let clipboard = Arc::clone(&self.services.clipboard);
        let written = self.worker.run(move || clipboard.write_text(&text));
        (self.spawn)(Box::pin(async move {
            if let Some(Err(error)) = written.await {
                tracing::warn!(%error, "could not copy the terminal selection");
            }
        }));
    }

    /// Removes the selection (and its highlight).
    fn clear_selection(&self) {
        let had = {
            let mut state = self.state.borrow_mut();
            state.selection_anchor = None;
            state.selection.take().is_some()
        };
        if had {
            self.show_selection();
        }
    }

    /// Redraws the shown screen with the current selection.
    fn show_selection(&self) {
        let view = {
            let state = self.state.borrow();
            let mut view = present_terminal_screen(&state.screen);
            present_selection(
                &mut view,
                &state.screen,
                state.selection.as_ref(),
                state.size.cols(),
            );
            view
        };
        self.show_screen(view);
    }

    /// The user moved the history scrollbar: shows the view `offset` rows
    /// back from the live screen (clamped to the history).
    pub(crate) fn scroll_history_to(&self, offset: i32) {
        let (current, history) = {
            let state = self.state.borrow();
            (state.shown.scrollback_offset, state.shown.history_rows)
        };
        let target = usize::try_from(offset.max(0)).unwrap_or(0).min(history);
        let delta = if target >= current {
            i32::try_from(target - current).unwrap_or(i32::MAX)
        } else {
            -i32::try_from(current - target).unwrap_or(i32::MAX)
        };
        if delta != 0 {
            self.scroll_view(delta);
        }
    }

    fn scroll_view(&self, rows: i32) {
        if let Some(session) = self.state.borrow_mut().shell.session.as_mut() {
            session.scroll(rows);
        }
    }

    /// The user picked a panel tab.
    pub(crate) fn select_tab(&self, tab: TerminalTabView) {
        self.state.borrow_mut().tab = tab;
        if let Some(window) = self.window.upgrade() {
            apply_terminal_autofocus(&window);
            apply_terminal_tab(&window, tab);
        }
        self.mark_shown_agent_seen();
    }

    /// The user picked the terminal session tab at `index` (in tab order).
    pub(crate) fn select_session(self: &Rc<Self>, index: usize) {
        let switched = {
            let mut state = self.state.borrow_mut();
            let Some(id) = state.tabs().get(index).map(|shell| shell.id) else {
                return;
            };
            match state.parked.iter().position(|shell| shell.id == id) {
                Some(position) => {
                    let state = &mut *state;
                    std::mem::swap(&mut state.shell, &mut state.parked[position]);
                    true
                }
                None => false,
            }
        };
        self.select_tab(TerminalTabView::Shell);
        if switched {
            self.show_sessions();
            self.show_shell();
            self.ensure_session();
        }
    }

    /// Opens another terminal session tab and shows it (the "+" button).
    /// Needs an open repository.
    pub(crate) fn new_session(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            if state.repository.is_none() {
                return;
            }
            let shell = state.new_shell();
            let previous = std::mem::replace(&mut state.shell, shell);
            state.parked.push(previous);
        }
        self.select_tab(TerminalTabView::Shell);
        self.show_sessions();
        self.show_shell();
        self.ensure_session();
    }

    /// Clears the active tab: the terminal screen and history, or the Git
    /// output.
    pub(crate) fn clear(&self) {
        let tab = self.state.borrow().tab;
        match tab {
            TerminalTabView::Shell => {
                if let Some(session) = self.state.borrow_mut().shell.session.as_mut() {
                    session.clear();
                }
                self.clear_selection();
            }
            TerminalTabView::GitOutput => self.services.git_activity.clear(),
        }
    }

    /// Runs `command` from the agent chat in the shell (once it runs) and
    /// tells `finished` its exit code when the shell's next prompt appears
    /// (at once, as unknown, when the shell reports no prompts). The panel
    /// must be shown by the caller.
    pub(crate) fn run_for_agent(self: &Rc<Self>, command: &str, finished: AgentRunFinished) {
        self.queue_agent_input(AgentInput {
            command: command.to_owned(),
            finished: Some(finished),
        });
    }

    /// Types `command` from the agent chat at the shell prompt without
    /// running it.
    pub(crate) fn insert_for_agent(self: &Rc<Self>, command: &str) {
        self.queue_agent_input(AgentInput {
            command: command.to_owned(),
            finished: None,
        });
    }

    fn queue_agent_input(self: &Rc<Self>, input: AgentInput) {
        self.show_a_shell_tab();
        let replaced = self.state.borrow_mut().shell.agent_input.replace(input);
        if let Some(AgentInput {
            finished: Some(finished),
            ..
        }) = replaced
        {
            finished(None);
        }
        if let Some(window) = self.window.upgrade() {
            apply_terminal_autofocus(&window);
        }
        self.select_tab(TerminalTabView::Shell);
        self.send_agent_input();
    }

    /// Sends the queued agent command once the session runs.
    fn send_agent_input(&self) {
        let input = {
            let mut state = self.state.borrow_mut();
            if state.shell.session.is_none() || state.shell.status != TerminalStatusView::Running {
                return;
            }
            state.shell.agent_input.take()
        };
        let Some(input) = input else {
            return;
        };
        let bracketed = self.state.borrow().shell.modes.bracketed_paste;
        let mut bytes = encode_paste(&input.command, bracketed);
        let Some(finished) = input.finished else {
            self.send(&bytes);
            return;
        };
        bytes.push(b'\r');
        self.send(&bytes);
        let mut state = self.state.borrow_mut();
        let shown = state.shell.prompt.prompts_shown;
        state.shell.awaiting_prompt = Some(shown);
        if self.shell_kind.supports_integration() && state.shell.prompt.prompts_shown > 0 {
            if let Some((_, previous)) = state.shell.agent_run.replace((shown, finished)) {
                drop(state);
                previous(None);
            }
        } else {
            drop(state);
            finished(None);
        }
    }

    /// Tells the agent chat its command finished once a newer prompt shows.
    fn agent_screen_changed(&self, screen: &TerminalScreen) {
        let finished = {
            let mut state = self.state.borrow_mut();
            match &state.shell.agent_run {
                Some((shown, _)) if screen.prompt.prompts_shown > *shown => {
                    state.shell.agent_run.take()
                }
                _ => None,
            }
        };
        if let Some((_, finished)) = finished {
            finished(screen.prompt.last_exit_code);
        }
    }

    /// Ends every session, kept ones included (at shutdown).
    pub(crate) fn finish(&self) {
        let shells = {
            let mut state = self.state.borrow_mut();
            let mut shells = std::mem::take(&mut state.parked);
            shells.push(std::mem::take(&mut state.shell));
            for (_, kept) in state.kept.drain() {
                shells.extend(kept.into_shells());
            }
            shells
        };
        for shell in shells {
            shell.end();
        }
    }

    fn show_screen(&self, view: TerminalScreenViewModel) {
        let previous = std::mem::take(&mut self.state.borrow_mut().shown);
        if let Some(window) = self.window.upgrade() {
            apply_terminal_screen(&window, &view, &previous);
        }
        self.state.borrow_mut().shown = view;
    }

    /// Shows the session now in `shell` (after a tab switch or a reset):
    /// its screen, status, and assist state.
    fn show_shell(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.selection = None;
            state.selection_anchor = None;
            state.screen = TerminalScreen::default();
        }
        let has_session = self.state.borrow().shell.session.is_some();
        if has_session {
            self.refresh();
        } else {
            self.show_screen(TerminalScreenViewModel::default());
            self.show_status();
        }
        self.show_shell_assist();
    }

    /// Shows the session tabs.
    fn show_sessions(&self) {
        let (tabs, active) = {
            let state = self.state.borrow();
            let tabs = state.tabs();
            let views: Vec<SessionTabView> = tabs.iter().map(|shell| shell.tab_view()).collect();
            let active = tabs
                .iter()
                .position(|shell| shell.id == state.shell.id)
                .unwrap_or(0);
            (views, active)
        };
        if let Some(window) = self.window.upgrade() {
            apply_terminal_sessions(&window, &tabs, active);
        }
    }

    fn show_status(&self) {
        let status = self.state.borrow().shell.status.clone();
        if let Some(window) = self.window.upgrade() {
            apply_terminal_status(&window, &status);
        }
    }

    fn show_header(&self) {
        let repo_name = self
            .state
            .borrow()
            .repository
            .as_deref()
            .map(repository_display_name)
            .unwrap_or_default();
        if let Some(window) = self.window.upgrade() {
            apply_terminal_header(&window, &self.shell_name, &repo_name);
        }
    }
}

/// Slint key codes (`Key` namespace) the terminal understands.
mod slint_keys {
    pub const BACKSPACE: char = '\u{8}';
    pub const TAB: char = '\u{9}';
    pub const RETURN: char = '\u{a}';
    pub const ESCAPE: char = '\u{1b}';
    pub const BACKTAB: char = '\u{19}';
    pub const DELETE: char = '\u{7f}';
    pub const UP: char = '\u{F700}';
    pub const DOWN: char = '\u{F701}';
    pub const LEFT: char = '\u{F702}';
    pub const RIGHT: char = '\u{F703}';
    pub const F1: char = '\u{F704}';
    pub const F12: char = '\u{F70F}';
    pub const INSERT: char = '\u{F727}';
    pub const HOME: char = '\u{F729}';
    pub const END: char = '\u{F72B}';
    pub const PAGE_UP: char = '\u{F72C}';
    pub const PAGE_DOWN: char = '\u{F72D}';
}

/// The terminal key for Slint key text, or `None` for keys with no
/// terminal meaning (modifiers alone, unsupported special keys).
/// What a pointer event leads to.
enum MouseOutcome {
    /// Handled here; `true` when the selection changed.
    Selection(bool),
    /// Reported to the program.
    Report(MouseAction, MouseReporting),
}

impl MouseOutcome {
    fn with_position(self, position: CursorPosition) -> (Self, CursorPosition) {
        (self, position)
    }
}

/// The cell at `column`, `row`, clamped to a grid of `size`.
fn grid_position(column: i32, row: i32, size: TerminalSize) -> CursorPosition {
    CursorPosition {
        row: grid_index(row, size.rows()),
        column: grid_index(column, size.cols()),
    }
}

/// `index` clamped to a grid dimension of `count` cells (0-based).
fn grid_index(index: i32, count: u16) -> u16 {
    let last = i32::from(count.saturating_sub(1));
    u16::try_from(index.clamp(0, last)).unwrap_or(0)
}

fn terminal_key(text: &str) -> Option<TerminalKey> {
    use slint_keys::*;

    let mut chars = text.chars();
    let first = chars.next()?;
    if chars.next().is_some() {
        return Some(TerminalKey::Text(text.to_owned()));
    }
    let key = match first {
        BACKSPACE => TerminalKey::Backspace,
        TAB => TerminalKey::Tab,
        RETURN | '\r' => TerminalKey::Enter,
        ESCAPE => TerminalKey::Escape,
        // Slint reports Shift+Tab as Backtab; the shift flag makes it ESC [ Z.
        BACKTAB => TerminalKey::Tab,
        DELETE => TerminalKey::Delete,
        UP => TerminalKey::Up,
        DOWN => TerminalKey::Down,
        LEFT => TerminalKey::Left,
        RIGHT => TerminalKey::Right,
        INSERT => TerminalKey::Insert,
        HOME => TerminalKey::Home,
        END => TerminalKey::End,
        PAGE_UP => TerminalKey::PageUp,
        PAGE_DOWN => TerminalKey::PageDown,
        F1..=F12 => {
            let number = u32::from(first) - u32::from(F1) + 1;
            TerminalKey::Function(u8::try_from(number).ok()?)
        }
        // Modifier keys alone (Shift, Control, Alt, AltGr, CapsLock, Meta…).
        '\u{10}'..='\u{18}' => return None,
        // Other special keys (F13+, Pause, Menu…).
        '\u{F700}'..='\u{F8FF}' => return None,
        _ => TerminalKey::Text(text.to_owned()),
    };
    Some(key)
}

/// Wakes one waiting future on the UI thread when any thread reports a
/// change. Reports made before the future waits are not lost; several
/// reports wake it once.
#[derive(Clone, Default)]
pub(crate) struct ChangeSignal {
    inner: Arc<Mutex<SignalState>>,
}

#[derive(Default)]
struct SignalState {
    pending: bool,
    waker: Option<Waker>,
}

impl ChangeSignal {
    /// A function that reports a change (callable from any thread).
    pub(crate) fn notifier(&self) -> TerminalChangeListener {
        let inner = Arc::clone(&self.inner);
        Arc::new(move || {
            let waker = {
                let mut state = inner.lock().unwrap_or_else(PoisonError::into_inner);
                state.pending = true;
                state.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        })
    }

    /// Resolves once a change was reported since the last time it resolved.
    pub(crate) fn changed(&self) -> Changed {
        Changed {
            inner: Arc::clone(&self.inner),
        }
    }
}

pub(crate) struct Changed {
    inner: Arc<Mutex<SignalState>>,
}

impl Future for Changed {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if state.pending {
            state.pending = false;
            Poll::Ready(())
        } else {
            state.waker = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    mod agent_tabs;

    use std::sync::atomic::{AtomicUsize, Ordering};

    use cherry_git_application::{
        AgentError, AgentQuestion, AgentSandbox, ClipboardError, GitActivityObserver,
        GitCommandRecord, TerminalAssistant, TerminalLauncher, ToolAccess,
    };
    use cherry_git_domain::AiAgent;
    use cherry_git_domain::{
        CellStyle, CursorPosition, GridPoint, MouseEncoding, MouseTracking, StyledRun, TerminalRow,
    };
    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::ui::{TerminalBridge, TerminalStatus as SlintStatus, TerminalTab as SlintTab};

    /// What a fake session recorded, and the screen it reports.
    #[derive(Default)]
    struct SessionLog {
        writes: Vec<Vec<u8>>,
        sizes: Vec<TerminalSize>,
        scrolls: Vec<i32>,
        to_bottom: usize,
        clears: usize,
        terminated: bool,
        screen: TerminalScreen,
        /// Reported (and cleared) by `take_activity`.
        activity: cherry_git_application::TerminalActivity,
        /// Ranges asked for by `text_between`.
        text_requests: Vec<(GridPoint, GridPoint)>,
    }

    struct FakeSession(Arc<Mutex<SessionLog>>);

    impl TerminalSession for FakeSession {
        fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
            self.0.lock().unwrap().writes.push(bytes.to_vec());
            Ok(())
        }
        fn resize(&mut self, size: TerminalSize) -> Result<(), TerminalError> {
            self.0.lock().unwrap().sizes.push(size);
            Ok(())
        }
        fn scroll(&mut self, rows: i32) {
            self.0.lock().unwrap().scrolls.push(rows);
        }
        fn scroll_to_bottom(&mut self) {
            self.0.lock().unwrap().to_bottom += 1;
        }
        fn clear(&mut self) {
            self.0.lock().unwrap().clears += 1;
        }
        fn screen(&self) -> TerminalScreen {
            self.0.lock().unwrap().screen.clone()
        }
        fn text_between(&mut self, start: GridPoint, end: GridPoint) -> String {
            self.0.lock().unwrap().text_requests.push((start, end));
            format!(
                "text {}:{}-{}:{}",
                start.row, start.column, end.row, end.column
            )
        }
        fn terminate(&mut self) {
            self.0.lock().unwrap().terminated = true;
        }
        fn take_activity(&mut self) -> cherry_git_application::TerminalActivity {
            std::mem::take(&mut self.0.lock().unwrap().activity)
        }
    }

    /// Launches fake sessions; keeps their logs and change listeners.
    #[derive(Default)]
    struct FakeLauncher {
        launched: Mutex<Vec<(TerminalLaunch, Arc<Mutex<SessionLog>>)>>,
        listeners: Mutex<Vec<TerminalChangeListener>>,
        fail: Mutex<bool>,
    }

    impl FakeLauncher {
        fn session(&self, index: usize) -> Arc<Mutex<SessionLog>> {
            Arc::clone(&self.launched.lock().unwrap()[index].1)
        }
        fn count(&self) -> usize {
            self.launched.lock().unwrap().len()
        }
        fn notify(&self) {
            let listeners = self.listeners.lock().unwrap().clone();
            for listener in listeners {
                listener();
            }
        }
    }

    impl TerminalLauncher for FakeLauncher {
        fn shell_name(&self) -> String {
            "zsh".into()
        }
        fn launch(
            &self,
            launch: &TerminalLaunch,
            on_change: TerminalChangeListener,
        ) -> Result<Box<dyn TerminalSession>, TerminalError> {
            if *self.fail.lock().unwrap() {
                return Err(TerminalError::Spawn("no pty".into()));
            }
            let log = Arc::new(Mutex::new(SessionLog::default()));
            self.launched
                .lock()
                .unwrap()
                .push((launch.clone(), Arc::clone(&log)));
            self.listeners.lock().unwrap().push(on_change);
            Ok(Box::new(FakeSession(log)))
        }
    }

    /// Reads a fixed text; records what is written.
    struct FakeClipboard(Result<Option<String>, String>, Mutex<Vec<String>>);

    impl Clipboard for FakeClipboard {
        fn read_text(&self) -> Result<Option<String>, ClipboardError> {
            self.0.clone().map_err(ClipboardError)
        }

        fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
            self.1.lock().unwrap().push(text.to_owned());
            Ok(())
        }
    }

    /// Answers terminal assist questions with a fixed reply; records them.
    #[derive(Default)]
    struct FakeAssistant {
        reply: Mutex<String>,
        questions: Mutex<Vec<(String, ToolAccess)>>,
    }

    impl TerminalAssistant for FakeAssistant {
        fn sandbox(&self, _agent: AiAgent) -> AgentSandbox {
            AgentSandbox::ReadOnly
        }

        fn ask(
            &self,
            question: &AgentQuestion<'_>,
            _cancel: &CancellationToken,
        ) -> Result<String, AgentError> {
            self.questions
                .lock()
                .unwrap()
                .push((question.prompt.to_owned(), question.access));
            Ok(self.reply.lock().unwrap().clone())
        }
    }

    type LocalFuture = Pin<Box<dyn Future<Output = ()>>>;

    /// Polls futures when spawned and again on `pump`, keeping pending ones.
    #[derive(Clone, Default)]
    struct PollingSpawner(Rc<RefCell<Vec<LocalFuture>>>);

    impl PollingSpawner {
        fn spawner(&self) -> LocalSpawner {
            let this = self.clone();
            Rc::new(move |future| {
                this.0.borrow_mut().push(future);
                this.pump();
            })
        }

        fn pump(&self) {
            let futures = std::mem::take(&mut *self.0.borrow_mut());
            let mut context = Context::from_waker(Waker::noop());
            for mut future in futures {
                if future.as_mut().poll(&mut context).is_pending() {
                    self.0.borrow_mut().push(future);
                }
            }
        }
    }

    struct Fixture {
        window: MainWindow,
        launcher: Arc<FakeLauncher>,
        feed: Arc<GitActivityFeed>,
        spawner: PollingSpawner,
        assistant: Arc<FakeAssistant>,
        controller: Rc<TerminalController>,
        repository: tempfile::TempDir,
        reports: Arc<cherry_git_application::AgentHookFeed>,
        clipboard: Arc<FakeClipboard>,
    }

    fn fixture_with_clipboard(clipboard: Result<Option<String>, String>) -> Fixture {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let launcher = Arc::new(FakeLauncher::default());
        let feed = Arc::new(GitActivityFeed::default());
        let spawner = PollingSpawner::default();
        let assistant = Arc::new(FakeAssistant::default());
        let reports = Arc::new(cherry_git_application::AgentHookFeed::new());
        let clipboard = Arc::new(FakeClipboard(clipboard, Mutex::default()));
        let controller = TerminalController::new(
            window.as_weak(),
            TerminalServices {
                open_terminal: OpenTerminal::new(launcher.clone()),
                clipboard: Arc::clone(&clipboard) as _,
                git_activity: Arc::clone(&feed),
                ask_assist: AskTerminalAssist::new(Arc::clone(&assistant) as _),
                agent_reports: Arc::clone(&reports),
            },
            Rc::new(RepositoryWorker::inline()),
            Rc::new(RepositoryWorker::inline()),
            spawner.spawner(),
        );
        Fixture {
            window,
            launcher,
            feed,
            spawner,
            assistant,
            controller,
            repository: tempfile::tempdir().unwrap(),
            reports,
            clipboard,
        }
    }

    fn fixture() -> Fixture {
        fixture_with_clipboard(Ok(None))
    }

    /// A terminal controller for `window` with fake sessions, for other
    /// modules' tests; tells how many sessions started and ended.
    pub(crate) fn fake_terminal(
        window: &MainWindow,
    ) -> (Rc<TerminalController>, impl Fn() -> (usize, usize)) {
        let launcher = Arc::new(FakeLauncher::default());
        let controller = TerminalController::new(
            window.as_weak(),
            TerminalServices {
                open_terminal: OpenTerminal::new(launcher.clone()),
                clipboard: Arc::new(FakeClipboard(Ok(None), Mutex::default())),
                git_activity: Arc::default(),
                ask_assist: AskTerminalAssist::new(Arc::new(FakeAssistant::default())),
                agent_reports: Arc::new(cherry_git_application::AgentHookFeed::new()),
            },
            Rc::new(RepositoryWorker::inline()),
            Rc::new(RepositoryWorker::inline()),
            PollingSpawner::default().spawner(),
        );
        let counts = move || {
            let launched = launcher.launched.lock().unwrap();
            let ended = launched
                .iter()
                .filter(|(_, log)| log.lock().unwrap().terminated)
                .count();
            (launched.len(), ended)
        };
        (controller, counts)
    }

    impl Fixture {
        fn bridge(&self) -> TerminalBridge<'_> {
            self.window.global::<TerminalBridge>()
        }

        /// Opens the panel on the fixture repository.
        fn running(&self) -> Arc<Mutex<SessionLog>> {
            self.controller.set_repository(Some(self.repository.path()));
            self.controller.set_panel_open(true, true);
            self.launcher.session(self.launcher.count() - 1)
        }

        fn key(&self, text: &str) {
            self.controller
                .key_pressed(text, false, false, false, false);
        }

        /// Reports a change from the "session" and lets the UI react.
        fn changed(&self) {
            self.launcher.notify();
            self.spawner.pump();
        }
    }

    fn screen_with(text: &str) -> TerminalScreen {
        TerminalScreen {
            rows: vec![TerminalRow {
                runs: vec![StyledRun {
                    column: 0,
                    width: u16::try_from(text.len()).unwrap(),
                    text: text.into(),
                    style: CellStyle::default(),
                }],
            }],
            cursor: Some(CursorPosition { row: 0, column: 1 }),
            ..TerminalScreen::default()
        }
    }

    #[test]
    fn session_starts_in_the_repository_when_the_panel_is_open() {
        let fixture = fixture();
        assert_eq!(fixture.bridge().get_shell(), "zsh");
        fixture.controller.set_panel_open(true, false);
        assert_eq!(fixture.launcher.count(), 0, "no repository yet");
        assert!(!fixture.bridge().get_autofocus(), "not opened by the user");

        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert_eq!(fixture.launcher.count(), 1);
        let launched = fixture.launcher.launched.lock().unwrap()[0].0.clone();
        assert_eq!(launched.working_directory, fixture.repository.path());
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
        assert_eq!(
            fixture.bridge().get_repo_name(),
            repository_display_name(fixture.repository.path())
        );
        // The same repository again changes nothing.
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        fixture.controller.set_panel_open(true, true);
        assert_eq!(fixture.launcher.count(), 1);
        assert!(fixture.bridge().get_autofocus());
    }

    #[test]
    fn closed_panel_starts_no_session_until_opened() {
        let fixture = fixture();
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert_eq!(fixture.launcher.count(), 0);
        fixture.controller.set_panel_open(false, true);
        assert_eq!(fixture.launcher.count(), 0);
        fixture.controller.set_panel_open(true, true);
        assert_eq!(fixture.launcher.count(), 1);
    }

    #[test]
    fn switching_repository_ends_the_old_session_and_starts_a_new_one() {
        let fixture = fixture();
        fixture.controller.set_keep_sessions(false);
        let first = fixture.running();
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        assert!(first.lock().unwrap().terminated);
        assert_eq!(fixture.launcher.count(), 2);
        let launched = fixture.launcher.launched.lock().unwrap()[1].0.clone();
        assert_eq!(launched.working_directory, other.path());

        fixture.controller.set_repository(None);
        assert!(fixture.launcher.session(1).lock().unwrap().terminated);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
        assert_eq!(fixture.bridge().get_repo_name(), "");
    }

    #[test]
    fn missing_repository_directory_shows_the_failure_and_enter_retries() {
        let fixture = fixture();
        let missing = fixture.repository.path().join("gone");
        fixture.controller.set_repository(Some(&missing));
        fixture.controller.set_panel_open(true, true);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Failed);
        assert!(fixture.bridge().get_error_detail().contains("gone"));
        std::fs::create_dir(&missing).unwrap();
        fixture.key("x");
        assert_eq!(fixture.launcher.count(), 0, "only Enter retries");
        fixture.key("\n");
        assert_eq!(fixture.launcher.count(), 1);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
    }

    #[test]
    fn launch_errors_are_shown() {
        let fixture = fixture();
        *fixture.launcher.fail.lock().unwrap() = true;
        fixture.running_without_session();
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Failed);
        assert!(fixture.bridge().get_error_detail().contains("no pty"));
    }

    impl Fixture {
        fn running_without_session(&self) {
            self.controller.set_repository(Some(self.repository.path()));
            self.controller.set_panel_open(true, true);
        }
    }

    #[test]
    fn output_changes_update_the_screen_and_exit_allows_restart() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen = screen_with("hello");
        fixture.changed();
        let rows = fixture.bridge().get_rows();
        assert_eq!(rows.row_count(), 1);
        assert_eq!(
            rows.row_data(0).unwrap().runs.row_data(0).unwrap().text,
            "hello"
        );
        assert!(fixture.bridge().get_cursor_visible());
        assert_eq!(fixture.bridge().get_cursor_text(), "e");

        session.lock().unwrap().screen.exit_code = Some(2);
        fixture.changed();
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Exited);
        assert_eq!(fixture.bridge().get_exit_code(), 2);
        fixture.key("a");
        assert!(
            session.lock().unwrap().writes.is_empty(),
            "exited: no input"
        );
        fixture.key("\n");
        assert!(session.lock().unwrap().terminated);
        assert_eq!(fixture.launcher.count(), 2);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
    }

    #[test]
    fn keys_are_encoded_for_the_shell() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.key("l");
        fixture.key("\n");
        fixture
            .controller
            .key_pressed("c", true, false, false, false);
        fixture.key("\u{F700}");
        // Option composes text on macOS but still modifies special keys.
        fixture
            .controller
            .key_pressed("ƒ", false, true, false, true);
        fixture
            .controller
            .key_pressed("\u{F702}", false, true, false, true);
        fixture
            .controller
            .key_pressed("b", false, true, false, false);
        // Modifier keys alone send nothing.
        fixture.key("\u{10}");
        fixture.key("");
        let writes = session.lock().unwrap().writes.clone();
        assert_eq!(
            writes,
            [
                b"l".to_vec(),
                b"\r".to_vec(),
                vec![3],
                b"\x1b[A".to_vec(),
                "ƒ".as_bytes().to_vec(),
                b"\x1b[1;3D".to_vec(),
                b"\x1bb".to_vec(),
            ]
        );
    }

    #[test]
    fn application_cursor_mode_changes_arrow_keys() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen.application_cursor = true;
        fixture.changed();
        fixture.key("\u{F700}");
        assert_eq!(session.lock().unwrap().writes, [b"\x1bOA".to_vec()]);
    }

    #[test]
    fn typing_while_scrolled_back_returns_to_the_live_screen() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen.scrollback_offset = 3;
        fixture.changed();
        fixture.key("a");
        assert_eq!(session.lock().unwrap().to_bottom, 1);
    }

    #[test]
    fn shift_page_keys_scroll_history() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.controller.resized(800.0, 190.0, 8.0, 19.0);
        fixture
            .controller
            .key_pressed("\u{F72C}", false, false, true, false);
        fixture
            .controller
            .key_pressed("\u{F72D}", false, false, true, false);
        assert_eq!(session.lock().unwrap().scrolls, [9, -9]);
        assert!(session.lock().unwrap().writes.is_empty());
    }

    #[test]
    fn wheel_scrolls_history_or_sends_arrows_to_full_screen_programs() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.controller.scrolled(3, 0, 0, false);
        fixture.controller.scrolled(0, 0, 0, false);
        assert_eq!(session.lock().unwrap().scrolls, [3]);

        session.lock().unwrap().screen.alternate_screen = true;
        fixture.changed();
        fixture.controller.scrolled(2, 0, 0, false);
        fixture.controller.scrolled(-1, 0, 0, false);
        fixture.controller.scrolled(50, 0, 0, false);
        let writes = session.lock().unwrap().writes.clone();
        assert_eq!(writes.len(), 2 + 1 + 10);
        assert_eq!(writes[0], b"\x1b[A");
        assert_eq!(writes[2], b"\x1b[B");
    }

    #[test]
    fn wheel_is_reported_to_programs_that_asked_for_mouse_events() {
        let fixture = fixture();
        let session = fixture.running();
        // An agent CLI on the alternate screen with SGR mouse reporting.
        session.lock().unwrap().screen.alternate_screen = true;
        session.lock().unwrap().screen.mouse_reporting = Some(SGR_CLICKS);
        fixture.changed();
        fixture.controller.scrolled(2, 4, 1, false);
        fixture.controller.scrolled(-1, 4, 1, false);
        // Outside the grid: clamped to its edge.
        fixture.controller.scrolled(1, -5, 10_000, false);
        let writes = session.lock().unwrap().writes.clone();
        assert_eq!(writes[0], b"\x1b[<64;5;2M");
        assert_eq!(writes[1], b"\x1b[<64;5;2M");
        assert_eq!(writes[2], b"\x1b[<65;5;2M");
        let size = fixture.controller.state.borrow().size;
        let edge = format!("\x1b[<64;1;{}M", size.rows());
        assert_eq!(writes[3], edge.as_bytes());
        assert_eq!(writes.len(), 4);

        // On the main screen too: the program, not the history, scrolls.
        session.lock().unwrap().screen.alternate_screen = false;
        fixture.changed();
        fixture.controller.scrolled(50, 0, 0, false);
        assert_eq!(session.lock().unwrap().writes.len(), 4 + 10);
        assert!(session.lock().unwrap().scrolls.is_empty());
    }

    const SGR_CLICKS: MouseReporting = MouseReporting {
        tracking: MouseTracking::PressRelease,
        encoding: MouseEncoding::Sgr,
    };

    const CTRL: KeyModifiers = KeyModifiers {
        control: true,
        alt: false,
        shift: false,
    };

    #[test]
    fn clicks_are_reported_to_programs_that_asked_for_mouse_events() {
        let fixture = fixture();
        let session = fixture.running();
        let none = KeyModifiers::default();
        // Without mouse reporting, clicks send nothing.
        fixture
            .controller
            .mouse_input(PointerAction::Press(MouseButton::Left), 1, 1, none);
        fixture
            .controller
            .mouse_input(PointerAction::Release(MouseButton::Left), 1, 1, none);
        assert!(session.lock().unwrap().writes.is_empty());

        session.lock().unwrap().screen.mouse_reporting = Some(MouseReporting {
            tracking: MouseTracking::ButtonMotion,
            encoding: MouseEncoding::Sgr,
        });
        fixture.changed();
        let controller = &fixture.controller;
        controller.mouse_input(PointerAction::Press(MouseButton::Left), 2, 0, CTRL);
        // Motion within the same cell is not reported again.
        controller.mouse_input(PointerAction::Move, 2, 0, none);
        controller.mouse_input(PointerAction::Move, 3, 0, none);
        controller.mouse_input(PointerAction::Move, 3, 0, none);
        controller.mouse_input(PointerAction::Release(MouseButton::Left), 3, 0, none);
        // Hover motion (no button) is not part of button-motion tracking.
        controller.mouse_input(PointerAction::Move, 4, 0, none);
        let writes = session.lock().unwrap().writes.clone();
        let texts: Vec<_> = writes
            .iter()
            .map(|w| String::from_utf8_lossy(w).into_owned())
            .collect();
        assert_eq!(texts, ["\x1b[<16;3;1M", "\x1b[<32;4;1M", "\x1b[<0;4;1m"],);
    }

    #[test]
    fn a_cancelled_drag_releases_the_held_button() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen.mouse_reporting = Some(SGR_CLICKS);
        fixture.changed();
        let none = KeyModifiers::default();
        fixture
            .controller
            .mouse_input(PointerAction::Cancel, 0, 0, none);
        assert!(session.lock().unwrap().writes.is_empty(), "nothing held");
        fixture
            .controller
            .mouse_input(PointerAction::Press(MouseButton::Right), 0, 0, none);
        fixture
            .controller
            .mouse_input(PointerAction::Cancel, 0, 0, none);
        fixture
            .controller
            .mouse_input(PointerAction::Cancel, 0, 0, none);
        let writes = session.lock().unwrap().writes.clone();
        assert_eq!(writes, [b"\x1b[<2;1;1M".to_vec(), b"\x1b[<2;1;1m".to_vec()]);
    }

    #[test]
    fn clicks_are_not_sent_once_the_shell_exited() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen.mouse_reporting = Some(SGR_CLICKS);
        fixture.changed();
        fixture.controller.state.borrow_mut().shell.status = TerminalStatusView::Exited(0);
        let none = KeyModifiers::default();
        fixture
            .controller
            .mouse_input(PointerAction::Press(MouseButton::Left), 0, 0, none);
        assert!(session.lock().unwrap().writes.is_empty());
    }

    #[test]
    fn the_scrollbar_scrolls_to_an_offset_within_the_history() {
        let fixture = fixture();
        let session = fixture.running();
        {
            let mut state = fixture.controller.state.borrow_mut();
            state.shown.history_rows = 100;
            state.shown.scrollback_offset = 10;
        }
        fixture.controller.scroll_history_to(25);
        fixture.controller.scroll_history_to(10);
        fixture.controller.scroll_history_to(0);
        fixture.controller.scroll_history_to(-5);
        fixture.controller.scroll_history_to(500);
        assert_eq!(session.lock().unwrap().scrolls, [15, -10, -10, 90]);
    }

    /// The selected columns of each shown row, from the window.
    fn highlighted(fixture: &Fixture) -> Vec<(i32, i32)> {
        fixture
            .window
            .global::<TerminalBridge>()
            .get_rows()
            .iter()
            .map(|row| (row.selection_start, row.selection_end))
            .collect()
    }

    /// A running session showing three rows, the first being absolute
    /// row 100.
    fn selectable(fixture: &Fixture) -> Arc<Mutex<SessionLog>> {
        let session = fixture.running();
        {
            let mut log = session.lock().unwrap();
            log.screen.rows = vec![
                screen_with("git add src/main.rs").rows[0].clone(),
                TerminalRow::default(),
                TerminalRow::default(),
            ];
            log.screen.first_row = 100;
        }
        fixture.changed();
        session
    }

    fn point(row: usize, column: u16) -> GridPoint {
        GridPoint { row, column }
    }

    #[test]
    fn dragging_selects_text_and_copy_puts_it_on_the_clipboard() {
        let fixture = fixture();
        let session = selectable(&fixture);
        let controller = &fixture.controller;
        let none = KeyModifiers::default();
        let columns = i32::from(controller.state.borrow().size.cols());
        controller.mouse_input(PointerAction::Press(MouseButton::Left), 4, 0, none);
        // A press alone selects nothing.
        assert_eq!(highlighted(&fixture), [(0, 0); 3]);
        controller.mouse_input(PointerAction::Move, 2, 1, none);
        assert_eq!(highlighted(&fixture), [(4, columns), (0, 3), (0, 0)]);
        assert!(
            fixture
                .window
                .global::<TerminalBridge>()
                .get_has_selection()
        );
        controller.mouse_input(PointerAction::Release(MouseButton::Left), 2, 1, none);
        // Nothing reached the program.
        assert!(session.lock().unwrap().writes.is_empty());

        controller.copy_selection();
        fixture.spawner.pump();
        assert_eq!(
            session.lock().unwrap().text_requests,
            [(point(100, 4), point(101, 2))]
        );
        assert_eq!(*fixture.clipboard.1.lock().unwrap(), ["text 100:4-101:2"]);

        // The highlight survives a redraw; a new press clears it.
        fixture.changed();
        assert_eq!(highlighted(&fixture)[1], (0, 3));
        controller.mouse_input(PointerAction::Press(MouseButton::Left), 0, 2, none);
        assert_eq!(highlighted(&fixture), [(0, 0); 3]);
        assert!(
            !fixture
                .window
                .global::<TerminalBridge>()
                .get_has_selection()
        );
        controller.copy_selection();
        assert_eq!(
            fixture.clipboard.1.lock().unwrap().len(),
            1,
            "nothing to copy"
        );
    }

    #[test]
    fn the_selection_follows_its_text_as_the_view_scrolls() {
        let fixture = fixture();
        let session = selectable(&fixture);
        let controller = &fixture.controller;
        let none = KeyModifiers::default();
        controller.mouse_input(PointerAction::Press(MouseButton::Left), 0, 1, none);
        controller.mouse_input(PointerAction::Move, 3, 1, none);
        controller.mouse_input(PointerAction::Release(MouseButton::Left), 3, 1, none);
        assert_eq!(highlighted(&fixture)[1], (0, 4));
        // Output scrolled the rows up by one.
        session.lock().unwrap().screen.first_row = 101;
        fixture.changed();
        assert_eq!(highlighted(&fixture), [(0, 4), (0, 0), (0, 0)]);
    }

    #[test]
    fn shift_selects_text_in_programs_that_use_the_mouse() {
        let fixture = fixture();
        let session = selectable(&fixture);
        session.lock().unwrap().screen.mouse_reporting = Some(SGR_CLICKS);
        fixture.changed();
        let controller = &fixture.controller;
        let shift = KeyModifiers {
            shift: true,
            ..KeyModifiers::default()
        };
        controller.mouse_input(PointerAction::Press(MouseButton::Left), 1, 0, shift);
        controller.mouse_input(PointerAction::Move, 5, 0, shift);
        controller.mouse_input(PointerAction::Release(MouseButton::Left), 5, 0, shift);
        assert!(session.lock().unwrap().writes.is_empty());
        assert_eq!(highlighted(&fixture)[0], (1, 6));
        // A double click without Shift belongs to the program.
        controller.select_word(9, 0, false);
        assert_eq!(highlighted(&fixture)[0], (1, 6));
        controller.select_word(9, 0, true);
        assert_eq!(highlighted(&fixture)[0], (8, 19));
    }

    #[test]
    fn double_and_triple_clicks_select_a_word_and_a_row() {
        let fixture = fixture();
        let _session = selectable(&fixture);
        let controller = &fixture.controller;
        let columns = i32::from(controller.state.borrow().size.cols());
        controller.select_word(10, 0, false);
        assert_eq!(highlighted(&fixture)[0], (8, 19));
        controller.select_line(1, false);
        assert_eq!(highlighted(&fixture), [(0, 0), (0, columns), (0, 0)]);
        controller.copy_selection();
        fixture.spawner.pump();
        let last = columns - 1;
        assert_eq!(
            *fixture.clipboard.1.lock().unwrap(),
            [format!("text 101:0-101:{last}")]
        );
    }

    #[test]
    fn clearing_resizing_and_switching_screens_drop_the_selection() {
        let fixture = fixture();
        let session = selectable(&fixture);
        let controller = &fixture.controller;
        controller.select_word(0, 0, false);
        controller.clear();
        assert_eq!(highlighted(&fixture), [(0, 0); 3]);

        controller.select_word(0, 0, false);
        session.lock().unwrap().screen.alternate_screen = true;
        fixture.changed();
        assert_eq!(highlighted(&fixture), [(0, 0); 3]);

        controller.select_word(0, 0, false);
        controller.resized(808.0, 199.0, 8.0, 19.0);
        fixture.changed();
        assert_eq!(highlighted(&fixture), [(0, 0); 3]);
    }

    #[test]
    fn shift_wheel_always_scrolls_history() {
        let fixture = fixture();
        let session = fixture.running();
        session.lock().unwrap().screen.mouse_reporting = Some(SGR_CLICKS);
        fixture.changed();
        fixture.controller.scrolled(3, 0, 0, true);
        fixture.controller.scrolled(-2, 0, 0, true);
        assert_eq!(session.lock().unwrap().scrolls, [3, -2]);
        assert!(session.lock().unwrap().writes.is_empty());
    }

    #[test]
    fn grid_index_clamps_to_the_grid() {
        assert_eq!(grid_index(-1, 24), 0);
        assert_eq!(grid_index(5, 24), 5);
        assert_eq!(grid_index(99, 24), 23);
        assert_eq!(grid_index(3, 0), 0);
    }

    #[test]
    fn resizing_fits_the_grid_and_skips_unchanged_sizes() {
        let fixture = fixture();
        fixture.controller.resized(808.0, 199.0, 8.0, 19.0);
        let session = fixture.running();
        // The session is sized when it starts.
        assert_eq!(session.lock().unwrap().sizes, [TerminalSize::new(10, 101)]);
        fixture.controller.resized(808.0, 199.0, 8.0, 19.0);
        fixture.controller.resized(800.0, 100.0, 0.0, 19.0);
        fixture.controller.resized(400.0, 100.0, 8.0, 20.0);
        assert_eq!(
            session.lock().unwrap().sizes,
            [TerminalSize::new(10, 101), TerminalSize::new(5, 50)]
        );
    }

    #[test]
    fn paste_sends_clipboard_text_bracketed_when_asked() {
        let fixture = fixture_with_clipboard(Ok(Some("ls\n".into())));
        let session = fixture.running();
        fixture.controller.paste();
        session.lock().unwrap().screen.bracketed_paste = true;
        fixture.changed();
        // Shift+Insert pastes too.
        fixture
            .controller
            .key_pressed("\u{F727}", false, false, true, false);
        assert_eq!(
            session.lock().unwrap().writes,
            [b"ls\r".to_vec(), b"\x1b[200~ls\r\x1b[201~".to_vec()]
        );
    }

    fn assert_paste_sends_nothing(clipboard: Result<Option<String>, String>) {
        let fixture = fixture_with_clipboard(clipboard);
        let session = fixture.running();
        fixture.controller.paste();
        assert!(session.lock().unwrap().writes.is_empty());
    }

    #[test]
    fn empty_clipboard_sends_nothing() {
        assert_paste_sends_nothing(Ok(None));
    }

    #[test]
    fn empty_clipboard_text_sends_nothing() {
        assert_paste_sends_nothing(Ok(Some(String::new())));
    }

    #[test]
    fn unreadable_clipboard_sends_nothing() {
        assert_paste_sends_nothing(Err("denied".to_owned()));
    }

    #[test]
    fn clear_and_tabs() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.controller.clear();
        assert_eq!(session.lock().unwrap().clears, 1);

        fixture.feed.record(GitCommandRecord {
            arguments: vec!["status".into()],
            exit_code: Some(0),
            duration: std::time::Duration::ZERO,
            error_output: String::new(),
        });
        fixture.spawner.pump();
        assert_eq!(fixture.bridge().get_git_lines().row_count(), 1);

        fixture.controller.select_tab(TerminalTabView::GitOutput);
        assert_eq!(fixture.bridge().get_active_tab(), SlintTab::GitOutput);
        fixture.controller.clear();
        fixture.spawner.pump();
        assert_eq!(fixture.bridge().get_git_lines().row_count(), 0);
        assert_eq!(session.lock().unwrap().clears, 1);
    }

    #[test]
    fn finish_terminates_the_session() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.controller.finish();
        assert!(session.lock().unwrap().terminated);
        fixture.controller.finish();
        // Without a session, input and refreshes do nothing.
        fixture.controller.refresh();
        fixture.controller.scrolled(1, 0, 0, false);
        fixture.controller.clear();
    }

    #[test]
    fn stale_start_results_are_discarded() {
        let fixture = fixture();
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        fixture.controller.state.borrow_mut().panel_open = true;
        // A start result for an older generation ends its session.
        let log = Arc::new(Mutex::new(SessionLog::default()));
        fixture
            .controller
            .finish_start(0, Some(Ok(Box::new(FakeSession(Arc::clone(&log))))));
        assert!(log.lock().unwrap().terminated);
        fixture.controller.finish_start(0, None);
        fixture
            .controller
            .finish_start(0, Some(Err(TerminalError::Spawn("x".into()))));
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
        // A start that did not finish leaves the terminal idle.
        let generation = fixture.controller.state.borrow().generation;
        fixture.controller.finish_start(generation, None);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    }

    #[test]
    fn controller_stops_listening_once_dropped() {
        let fixture = fixture();
        let session = fixture.running();
        let Fixture {
            controller,
            launcher,
            spawner,
            ..
        } = fixture;
        drop(controller);
        launcher.notify();
        spawner.pump();
        assert!(spawner.0.borrow().is_empty(), "listener future ended");
        drop(session);
    }

    #[test]
    fn slint_key_codes_map_to_terminal_keys() {
        use slint::platform::Key;
        let code = |key: Key| String::from(char::from(key));
        assert_eq!(
            terminal_key(&code(Key::Backspace)),
            Some(TerminalKey::Backspace)
        );
        assert_eq!(terminal_key(&code(Key::Tab)), Some(TerminalKey::Tab));
        assert_eq!(terminal_key(&code(Key::Backtab)), Some(TerminalKey::Tab));
        assert_eq!(terminal_key(&code(Key::Return)), Some(TerminalKey::Enter));
        assert_eq!(terminal_key("\r"), Some(TerminalKey::Enter));
        assert_eq!(terminal_key(&code(Key::Escape)), Some(TerminalKey::Escape));
        assert_eq!(terminal_key(&code(Key::Delete)), Some(TerminalKey::Delete));
        assert_eq!(terminal_key(&code(Key::UpArrow)), Some(TerminalKey::Up));
        assert_eq!(terminal_key(&code(Key::DownArrow)), Some(TerminalKey::Down));
        assert_eq!(terminal_key(&code(Key::LeftArrow)), Some(TerminalKey::Left));
        assert_eq!(
            terminal_key(&code(Key::RightArrow)),
            Some(TerminalKey::Right)
        );
        assert_eq!(terminal_key(&code(Key::Insert)), Some(TerminalKey::Insert));
        assert_eq!(terminal_key(&code(Key::Home)), Some(TerminalKey::Home));
        assert_eq!(terminal_key(&code(Key::End)), Some(TerminalKey::End));
        assert_eq!(terminal_key(&code(Key::PageUp)), Some(TerminalKey::PageUp));
        assert_eq!(
            terminal_key(&code(Key::PageDown)),
            Some(TerminalKey::PageDown)
        );
        assert_eq!(terminal_key(&code(Key::F1)), Some(TerminalKey::Function(1)));
        assert_eq!(
            terminal_key(&code(Key::F12)),
            Some(TerminalKey::Function(12))
        );
        assert_eq!(terminal_key(&code(Key::F13)), None);
        assert_eq!(terminal_key(&code(Key::Shift)), None);
        assert_eq!(terminal_key(&code(Key::MetaR)), None);
        assert_eq!(
            terminal_key(&code(Key::Space)),
            Some(TerminalKey::Text(" ".into()))
        );
        assert_eq!(terminal_key("ab"), Some(TerminalKey::Text("ab".into())));
        assert_eq!(terminal_key(""), None);
    }

    #[test]
    fn change_signal_wakes_once_for_several_reports() {
        let signal = ChangeSignal::default();
        let notify = signal.notifier();
        let woken = Arc::new(AtomicUsize::new(0));
        struct CountingWaker(Arc<AtomicUsize>);
        impl std::task::Wake for CountingWaker {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let waker = Waker::from(Arc::new(CountingWaker(Arc::clone(&woken))));
        let mut context = Context::from_waker(&waker);
        let mut changed = std::pin::pin!(signal.changed());
        assert!(changed.as_mut().poll(&mut context).is_pending());
        notify();
        notify();
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        assert!(changed.as_mut().poll(&mut context).is_ready());
        // A report made before waiting is kept.
        notify();
        assert!(
            std::pin::pin!(signal.changed())
                .poll(&mut context)
                .is_ready()
        );
    }

    /// A screen at a shell prompt (`$ ` then `typed`), as integration
    /// reports it, after `prompts` prompts.
    fn prompt_screen(typed: &str, prompts: u64) -> TerminalScreen {
        let line = format!("$ {typed}");
        let width = u16::try_from(line.len()).unwrap();
        TerminalScreen {
            rows: vec![TerminalRow {
                runs: vec![StyledRun {
                    column: 0,
                    width,
                    text: line,
                    style: CellStyle::default(),
                }],
            }],
            cursor: Some(CursorPosition {
                row: 0,
                column: width,
            }),
            prompt: PromptState {
                phase: cherry_git_domain::PromptPhase::Input {
                    start: Some(CursorPosition { row: 0, column: 2 }),
                },
                prompts_shown: prompts,
                commands_finished: prompts.saturating_sub(1),
                last_exit_code: Some(0),
            },
            ..TerminalScreen::default()
        }
    }

    impl Fixture {
        /// A running session with Claude selected and installed.
        fn assisted(&self) -> Arc<Mutex<SessionLog>> {
            self.controller.set_assist_settings(
                Some(AiAgent::Claude),
                cherry_git_domain::TerminalAssistSettings::default(),
            );
            self.controller
                .set_installed_agents(&[AiAgent::Claude].into());
            let session = self.running();
            self.show(&session, prompt_screen("", 1));
            session
        }

        fn show(&self, session: &Arc<Mutex<SessionLog>>, screen: TerminalScreen) {
            session.lock().unwrap().screen = screen;
            self.changed();
        }
    }

    fn written(session: &Arc<Mutex<SessionLog>>) -> Vec<u8> {
        std::mem::take(&mut session.lock().unwrap().writes).concat()
    }

    #[test]
    fn the_hint_shows_at_an_empty_prompt_only_when_assist_is_available() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.show(&session, prompt_screen("", 1));
        assert!(
            !fixture.bridge().get_assist_hint_visible(),
            "no agent chosen"
        );

        fixture.controller.set_assist_settings(
            Some(AiAgent::Claude),
            cherry_git_domain::TerminalAssistSettings::default(),
        );
        assert!(
            !fixture.bridge().get_assist_hint_visible(),
            "not detected yet"
        );
        fixture
            .controller
            .set_installed_agents(&[AiAgent::Claude].into());
        assert!(fixture.bridge().get_assist_hint_visible());
        assert_eq!(fixture.bridge().get_assist_hint_column(), 2);
        assert_eq!(fixture.bridge().get_assist_trigger(), "#");

        fixture.show(&session, prompt_screen("git", 1));
        assert!(!fixture.bridge().get_assist_hint_visible(), "text typed");

        fixture.show(&session, prompt_screen("", 1));
        fixture.controller.set_assist_settings(
            Some(AiAgent::Claude),
            cherry_git_domain::TerminalAssistSettings {
                enabled: false,
                ..cherry_git_domain::TerminalAssistSettings::default()
            },
        );
        assert!(!fixture.bridge().get_assist_hint_visible(), "turned off");
    }

    #[test]
    fn the_assist_box_follows_the_prompt_line() {
        let fixture = fixture();
        assert_eq!(fixture.bridge().get_assist_row(), -1);
        let session = fixture.running();
        let mut screen = prompt_screen("", 1);
        screen.rows.extend(vec![TerminalRow::default(); 5]);
        fixture.show(&session, screen.clone());
        assert_eq!(fixture.bridge().get_assist_row(), 0);

        screen.cursor = Some(CursorPosition { row: 3, column: 2 });
        fixture.show(&session, screen.clone());
        assert_eq!(fixture.bridge().get_assist_row(), 3);

        // A running command hides the cursor: the box stays.
        screen.cursor = None;
        fixture.show(&session, screen.clone());
        assert_eq!(fixture.bridge().get_assist_row(), 3);

        // Scrolled back, the prompt line moves down with the content.
        screen.scrollback_offset = 2;
        fixture.show(&session, screen.clone());
        assert_eq!(fixture.bridge().get_assist_row(), 5);
        screen.scrollback_offset = 3;
        fixture.show(&session, screen.clone());
        assert_eq!(fixture.bridge().get_assist_row(), -1, "out of view");

        screen.scrollback_offset = 0;
        screen.alternate_screen = true;
        fixture.show(&session, screen);
        assert_eq!(fixture.bridge().get_assist_row(), -1, "full-screen program");
    }

    #[test]
    fn a_trigger_line_asks_the_agent_and_its_command_runs_after_approval() {
        let fixture = fixture();
        *fixture.assistant.reply.lock().unwrap() =
            "COMMAND: git branch -a\nEXPLAIN: List all branches".into();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("# list branches", 1));
        fixture.key("\n");

        // Enter was swallowed and the line erased: End, then one Backspace
        // per character.
        let mut erase = encode_key(&TerminalKey::End, KeyModifiers::default(), false);
        for _ in "# list branches".chars() {
            erase.extend(encode_key(
                &TerminalKey::Backspace,
                KeyModifiers::default(),
                false,
            ));
        }
        assert_eq!(written(&session), erase);
        let (prompt, access) = fixture.assistant.questions.lock().unwrap()[0].clone();
        assert!(prompt.ends_with("Request: list branches\n"));
        assert!(prompt.contains("Shell: zsh"));
        assert_eq!(access, ToolAccess::None);

        let card = fixture.bridge().get_assist();
        assert_eq!(card.kind, crate::ui::AssistCardKind::Step);
        assert_eq!(card.agent_name, "Claude");
        assert_eq!(card.steps.row_data(0).unwrap().command, "git branch -a");
        assert!(!fixture.bridge().get_assist_hint_visible());

        // Enter runs it.
        fixture.key("\n");
        assert_eq!(written(&session), b"git branch -a\r");
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::StepRunning
        );
        // Its prompt comes back: the card closes.
        fixture.show(&session, prompt_screen("", 2));
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Hidden
        );
        assert!(fixture.bridge().get_assist_hint_visible());
    }

    #[test]
    fn trigger_lines_reach_the_shell_when_assist_is_unavailable() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.show(&session, prompt_screen("# note", 1));
        fixture.key("\n");
        assert_eq!(written(&session), b"\r", "no agent: a shell comment");
    }

    #[test]
    fn ordinary_lines_reach_the_shell() {
        let fixture = fixture();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("git status", 1));
        fixture.key("\n");
        assert_eq!(written(&session), b"\r");
        assert!(fixture.assistant.questions.lock().unwrap().is_empty());
    }

    #[test]
    fn lines_typed_while_a_command_runs_are_not_intercepted() {
        let fixture = fixture();
        let session = fixture.assisted();
        fixture.key("\n");
        written(&session);
        // Same prompt count: the command started by Enter is still running.
        fixture.show(&session, prompt_screen("# not for the agent", 1));
        assert!(!fixture.bridge().get_assist_hint_visible());
        fixture.key("\n");
        assert_eq!(written(&session), b"\r");
        assert!(fixture.assistant.questions.lock().unwrap().is_empty());
    }

    #[test]
    fn an_empty_request_only_clears_the_line() {
        let fixture = fixture();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("#", 1));
        fixture.key("\n");
        assert!(!written(&session).contains(&b'\r'));
        assert!(fixture.assistant.questions.lock().unwrap().is_empty());
    }

    #[test]
    fn card_buttons_insert_copy_and_dismiss() {
        let fixture = fixture();
        *fixture.assistant.reply.lock().unwrap() = "COMMAND: git log -1".into();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("# last commit", 1));
        fixture.key("\n");
        written(&session);

        fixture.controller.assist_copy();
        fixture.controller.assist_insert();
        assert_eq!(written(&session), b"git log -1");
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Hidden
        );

        *fixture.assistant.reply.lock().unwrap() = "INFO: HEAD is your current commit.".into();
        fixture.show(&session, prompt_screen("# what is HEAD", 2));
        fixture.key("\n");
        let card = fixture.bridge().get_assist();
        assert_eq!(card.kind, crate::ui::AssistCardKind::Info);
        assert_eq!(card.message, "HEAD is your current commit.");
        // The previous exchange goes with the next request.
        assert!(
            fixture.assistant.questions.lock().unwrap()[1]
                .0
                .contains("Previous request: last commit")
        );
        fixture.controller.assist_dismiss();
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Hidden
        );
    }

    #[test]
    fn access_requests_rerun_with_read_access_when_allowed() {
        let fixture = fixture();
        *fixture.assistant.reply.lock().unwrap() = "NEEDS_ACCESS: read the Makefile".into();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("# how do I build", 1));
        fixture.key("\n");
        let card = fixture.bridge().get_assist();
        assert_eq!(card.kind, crate::ui::AssistCardKind::NeedsAccess);
        assert_eq!(card.message, "read the Makefile");

        *fixture.assistant.reply.lock().unwrap() = "COMMAND: make".into();
        fixture.controller.assist_allow(true);
        let questions = fixture.assistant.questions.lock().unwrap().clone();
        assert_eq!(questions[1].1, ToolAccess::ReadOnly);
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Step
        );
        // A destructive suggestion asks twice; Run anyway runs it.
        *fixture.assistant.reply.lock().unwrap() = "COMMAND: git clean -fdx".into();
        fixture.key("\u{1b}");
        fixture.show(&session, prompt_screen("# clean everything", 2));
        fixture.key("\n");
        assert!(
            fixture
                .bridge()
                .get_assist()
                .steps
                .row_data(0)
                .unwrap()
                .risk
                == crate::ui::StepRisk::DeletesFiles
        );
        written(&session);
        fixture.key("\n");
        assert!(fixture.bridge().get_assist().confirm_destructive);
        assert_eq!(written(&session), b"");
        fixture.controller.assist_run_anyway();
        assert_eq!(written(&session), b"git clean -fdx\r");
        // Session access carried over: no new question about access.
        assert_eq!(
            fixture.assistant.questions.lock().unwrap()[2].1,
            ToolAccess::ReadOnly
        );
    }

    #[test]
    fn single_file_deletions_are_flagged_and_need_a_second_enter() {
        let fixture = fixture();
        let session = fixture.assisted();
        for command in ["rm notes.txt", "git rm src/old.rs"] {
            *fixture.assistant.reply.lock().unwrap() = format!("COMMAND: {command}");
            fixture.show(&session, prompt_screen("# delete it", 1));
            fixture.key("\n");
            let card = fixture.bridge().get_assist();
            assert_eq!(
                card.steps.row_data(0).unwrap().risk,
                crate::ui::StepRisk::DeletesFiles,
                "{command}"
            );
            written(&session);
            fixture.key("\n");
            assert!(
                fixture.bridge().get_assist().confirm_destructive,
                "{command}"
            );
            assert_eq!(written(&session), b"", "{command}: not run yet");
            fixture.key("\u{1b}");
        }
    }

    #[test]
    fn a_new_repository_forgets_the_assist_session() {
        let fixture = fixture();
        *fixture.assistant.reply.lock().unwrap() = "INFO: ok".into();
        let session = fixture.assisted();
        fixture.show(&session, prompt_screen("# hi", 1));
        fixture.key("\n");
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Info
        );
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        assert_eq!(
            fixture.bridge().get_assist().kind,
            crate::ui::AssistCardKind::Hidden
        );
        assert!(!fixture.bridge().get_assist_hint_visible());
    }

    #[test]
    fn agent_commands_wait_for_the_shell_and_report_the_exit_code() {
        let fixture = fixture();
        let exit: Rc<RefCell<Option<Option<i32>>>> = Rc::default();
        let reported = Rc::clone(&exit);
        // Queued until a session runs.
        fixture.controller.run_for_agent(
            "git status",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        let session = fixture.running();
        fixture.show(&session, prompt_screen("", 1));
        // The prompt shown before sending does not count: sent again.
        let reported = Rc::clone(&exit);
        fixture.controller.run_for_agent(
            "git log",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        assert_eq!(
            *exit.borrow(),
            Some(None),
            "the replaced command is abandoned"
        );
        exit.borrow_mut().take();
        let sent = String::from_utf8(written(&session)).unwrap();
        assert!(sent.ends_with("git log\r"), "{sent:?}");
        fixture.show(&session, prompt_screen("", 1));
        assert_eq!(*exit.borrow(), None, "still running");
        let mut done = prompt_screen("", 2);
        done.prompt.last_exit_code = Some(3);
        fixture.show(&session, done);
        assert_eq!(*exit.borrow(), Some(Some(3)));
    }

    #[test]
    fn agent_inserts_type_without_running_and_runs_end_with_the_shell() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.controller.insert_for_agent("git add -p");
        assert_eq!(written(&session), b"git add -p");
        // Without prompt marks the exit code is unknown at once.
        let exit: Rc<RefCell<Option<Option<i32>>>> = Rc::default();
        let reported = Rc::clone(&exit);
        fixture.controller.run_for_agent(
            "ls",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        assert_eq!(*exit.borrow(), Some(None));
        // A command waiting for its prompt is abandoned when the
        // repository changes.
        fixture.show(&session, prompt_screen("", 1));
        exit.borrow_mut().take();
        let reported = Rc::clone(&exit);
        fixture.controller.run_for_agent(
            "sleep 9",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        fixture.controller.set_repository(None);
        assert_eq!(*exit.borrow(), Some(None));
    }

    impl Fixture {
        /// Text of the first visible terminal row.
        fn first_row(&self) -> String {
            self.bridge()
                .get_rows()
                .row_data(0)
                .and_then(|row| row.runs.row_data(0))
                .map(|run| run.text.to_string())
                .unwrap_or_default()
        }

        /// The tab numbers shown.
        fn sessions(&self) -> Vec<i32> {
            self.bridge()
                .get_sessions()
                .iter()
                .map(|session| session.number)
                .collect()
        }
    }

    #[test]
    fn new_session_opens_another_tab_and_shows_it() {
        let fixture = fixture();
        let first = fixture.running();
        assert_eq!(fixture.sessions(), [1]);
        first.lock().unwrap().screen = screen_with("one");
        fixture.changed();
        fixture.controller.select_tab(TerminalTabView::GitOutput);

        fixture.controller.new_session();
        assert_eq!(fixture.launcher.count(), 2);
        let launched = fixture.launcher.launched.lock().unwrap()[1].0.clone();
        assert_eq!(launched.working_directory, fixture.repository.path());
        assert_eq!(fixture.sessions(), [1, 2]);
        assert_eq!(fixture.bridge().get_active_session(), 1);
        assert_eq!(fixture.bridge().get_active_tab(), SlintTab::Shell);
        assert!(fixture.bridge().get_autofocus());
        assert_eq!(fixture.first_row(), "", "the new session's empty screen");
        assert!(
            !first.lock().unwrap().terminated,
            "the first one keeps running"
        );

        let second = fixture.launcher.session(1);
        fixture.key("x");
        assert_eq!(written(&second), b"x");
        assert!(written(&first).is_empty());
    }

    #[test]
    fn selecting_a_session_tab_shows_its_screen_and_sends_keys_to_it() {
        let fixture = fixture();
        let first = fixture.running();
        first.lock().unwrap().screen = screen_with("one");
        fixture.controller.new_session();
        let second = fixture.launcher.session(1);
        second.lock().unwrap().screen = screen_with("two");
        fixture.changed();
        assert_eq!(fixture.first_row(), "two");

        fixture.controller.select_tab(TerminalTabView::GitOutput);
        fixture.controller.select_session(0);
        assert_eq!(fixture.bridge().get_active_tab(), SlintTab::Shell);
        assert_eq!(fixture.bridge().get_active_session(), 0);
        assert_eq!(fixture.first_row(), "one");
        fixture.key("a");
        assert_eq!(written(&first), b"a");
        assert!(written(&second).is_empty());

        // Out of range and the shown tab change nothing.
        fixture.controller.select_session(7);
        fixture.controller.select_session(0);
        assert_eq!(fixture.bridge().get_active_session(), 0);
        assert_eq!(fixture.launcher.count(), 2);
    }

    #[test]
    fn a_session_tab_shows_its_own_status() {
        let fixture = fixture();
        let first = fixture.running();
        first.lock().unwrap().screen.exit_code = Some(1);
        fixture.changed();
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Exited);
        fixture.controller.new_session();
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
        fixture.controller.select_session(0);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Exited);
        // Enter restarts only this tab's session.
        fixture.key("\n");
        assert_eq!(fixture.launcher.count(), 3);
        assert!(first.lock().unwrap().terminated);
        assert!(!fixture.launcher.session(1).lock().unwrap().terminated);
        assert_eq!(fixture.sessions(), [1, 2]);
        assert_eq!(fixture.bridge().get_active_session(), 0);
    }

    #[test]
    fn new_session_needs_an_open_repository() {
        let fixture = fixture();
        fixture.controller.set_panel_open(true, true);
        fixture.controller.new_session();
        assert_eq!(fixture.sessions(), [1]);
        assert_eq!(fixture.launcher.count(), 0);
    }

    #[test]
    fn a_session_opened_with_the_panel_closed_starts_when_it_opens() {
        let fixture = fixture();
        fixture.running();
        fixture.controller.set_panel_open(false, false);
        fixture.controller.new_session();
        assert_eq!(fixture.launcher.count(), 1);
        fixture.controller.set_panel_open(true, true);
        assert_eq!(fixture.launcher.count(), 2);
    }

    #[test]
    fn switching_repository_ends_every_session_and_keeps_one_tab() {
        let fixture = fixture();
        fixture.controller.set_keep_sessions(false);
        let first = fixture.running();
        fixture.controller.new_session();
        fixture.controller.new_session();
        assert_eq!(fixture.sessions(), [1, 2, 3]);
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        assert!(first.lock().unwrap().terminated);
        assert!(fixture.launcher.session(1).lock().unwrap().terminated);
        assert!(fixture.launcher.session(2).lock().unwrap().terminated);
        assert_eq!(fixture.sessions(), [1]);
        assert_eq!(fixture.bridge().get_active_session(), 0);
        assert_eq!(fixture.launcher.count(), 4);
    }

    #[test]
    fn resizing_resizes_every_session() {
        let fixture = fixture();
        let first = fixture.running();
        fixture.controller.new_session();
        let second = fixture.launcher.session(1);
        fixture.controller.resized(800.0, 200.0, 8.0, 20.0);
        let size = TerminalSize::fit(800.0, 200.0, 8.0, 20.0).unwrap();
        assert_eq!(first.lock().unwrap().sizes.last(), Some(&size));
        assert_eq!(second.lock().unwrap().sizes.last(), Some(&size));
    }

    #[test]
    fn a_start_finishing_after_its_tab_is_hidden_is_kept_for_the_tab() {
        let fixture = fixture();
        fixture.running();
        let shell = fixture.controller.state.borrow_mut().new_shell();
        let generation = {
            let mut state = fixture.controller.state.borrow_mut();
            state.generation += 1;
            let mut shell = shell;
            shell.starting = Some(state.generation);
            state.parked.push(shell);
            state.generation
        };
        let session = Arc::new(Mutex::new(SessionLog::default()));
        fixture.controller.finish_start(
            generation,
            Some(Ok(Box::new(FakeSession(Arc::clone(&session))))),
        );
        assert!(!session.lock().unwrap().terminated);
        let state = fixture.controller.state.borrow();
        assert_eq!(state.parked[0].status, TerminalStatusView::Running);
        assert!(state.parked[0].session.is_some());
        drop(state);
        // A result nobody waits for is ended.
        let stale = Arc::new(Mutex::new(SessionLog::default()));
        fixture.controller.finish_start(
            generation,
            Some(Ok(Box::new(FakeSession(Arc::clone(&stale))))),
        );
        assert!(stale.lock().unwrap().terminated);
    }

    #[test]
    fn agent_command_finishing_in_a_hidden_tab_is_reported() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.show(&session, prompt_screen("", 1));
        let exit: Rc<RefCell<Option<Option<i32>>>> = Rc::default();
        let reported = Rc::clone(&exit);
        fixture.controller.run_for_agent(
            "make",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        fixture.controller.new_session();
        let mut done = prompt_screen("", 2);
        done.prompt.last_exit_code = Some(0);
        session.lock().unwrap().screen = done;
        fixture.changed();
        assert_eq!(*exit.borrow(), Some(Some(0)));
    }

    #[test]
    fn finish_ends_every_session() {
        let fixture = fixture();
        let first = fixture.running();
        fixture.controller.new_session();
        fixture.controller.finish();
        assert!(first.lock().unwrap().terminated);
        assert!(fixture.launcher.session(1).lock().unwrap().terminated);
    }

    #[test]
    fn switching_repository_keeps_its_sessions_and_restores_them_on_return() {
        let fixture = fixture();
        let first = fixture.running();
        first.lock().unwrap().screen = screen_with("one");
        fixture.controller.new_session();
        let second = fixture.launcher.session(1);
        fixture.controller.select_session(0);
        fixture.changed();
        assert_eq!(fixture.first_row(), "one");

        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        assert!(!first.lock().unwrap().terminated);
        assert!(!second.lock().unwrap().terminated);
        assert_eq!(fixture.launcher.count(), 3, "a new session for the other");
        let launched = fixture.launcher.launched.lock().unwrap()[2].0.clone();
        assert_eq!(launched.working_directory, other.path());
        assert_eq!(fixture.sessions(), [1]);
        assert_eq!(fixture.first_row(), "");
        let third = fixture.launcher.session(2);

        // Back: the same tabs, the same tab shown, nothing launched.
        fixture.controller.resized(800.0, 200.0, 8.0, 20.0);
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert_eq!(fixture.launcher.count(), 3);
        assert_eq!(fixture.sessions(), [1, 2]);
        assert_eq!(fixture.bridge().get_active_session(), 0);
        assert_eq!(fixture.first_row(), "one");
        assert_eq!(
            fixture.bridge().get_repo_name(),
            repository_display_name(fixture.repository.path())
        );
        let size = TerminalSize::fit(800.0, 200.0, 8.0, 20.0).unwrap();
        assert_eq!(first.lock().unwrap().sizes.last(), Some(&size));
        assert_eq!(second.lock().unwrap().sizes.last(), Some(&size));
        fixture.key("a");
        assert_eq!(written(&first), b"a");
        assert!(!third.lock().unwrap().terminated, "kept for the other");

        // Closing the repository keeps its sessions too.
        fixture.controller.set_repository(None);
        assert!(!first.lock().unwrap().terminated);
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    }

    #[test]
    fn a_session_that_ended_while_away_shows_as_exited() {
        let fixture = fixture();
        let first = fixture.running();
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        first.lock().unwrap().screen.exit_code = Some(2);
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Exited);
        fixture.key("\n");
        assert!(first.lock().unwrap().terminated);
        assert_eq!(fixture.launcher.count(), 3, "Enter starts a new one");
    }

    #[test]
    fn turning_keep_sessions_off_ends_the_sessions_of_other_repositories() {
        let fixture = fixture();
        let first = fixture.running();
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        let shown = fixture.launcher.session(1);
        fixture.controller.set_keep_sessions(true);
        assert!(!first.lock().unwrap().terminated);
        fixture.controller.set_keep_sessions(false);
        assert!(first.lock().unwrap().terminated);
        assert!(!shown.lock().unwrap().terminated, "the open one stays");
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert!(shown.lock().unwrap().terminated);
        assert_eq!(fixture.launcher.count(), 3, "a new session");
    }

    #[test]
    fn finish_ends_the_sessions_kept_for_other_repositories() {
        let fixture = fixture();
        let first = fixture.running();
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        fixture.controller.finish();
        assert!(first.lock().unwrap().terminated);
        assert!(fixture.launcher.session(1).lock().unwrap().terminated);
    }

    #[test]
    fn a_session_starting_when_its_repository_is_left_starts_again_on_return() {
        let fixture = fixture();
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        let generation = {
            let mut state = fixture.controller.state.borrow_mut();
            state.generation += 1;
            state.shell.starting = Some(state.generation);
            state.shell.status = TerminalStatusView::Starting;
            state.generation
        };
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        // Its result arrives while away: nobody waits for it.
        let stale = Arc::new(Mutex::new(SessionLog::default()));
        fixture.controller.finish_start(
            generation,
            Some(Ok(Box::new(FakeSession(Arc::clone(&stale))))),
        );
        assert!(stale.lock().unwrap().terminated);
        fixture.controller.set_panel_open(true, false);
        assert_eq!(fixture.launcher.count(), 1, "the other repository's");
        fixture
            .controller
            .set_repository(Some(fixture.repository.path()));
        assert_eq!(fixture.launcher.count(), 2);
        let launched = fixture.launcher.launched.lock().unwrap()[1].0.clone();
        assert_eq!(launched.working_directory, fixture.repository.path());
        assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
    }

    #[test]
    fn leaving_a_repository_abandons_agent_commands_in_its_sessions() {
        let fixture = fixture();
        let session = fixture.running();
        fixture.show(&session, prompt_screen("", 1));
        let exit: Rc<RefCell<Option<Option<i32>>>> = Rc::default();
        let reported = Rc::clone(&exit);
        fixture.controller.run_for_agent(
            "make",
            Box::new(move |code| *reported.borrow_mut() = Some(code)),
        );
        let other = tempfile::tempdir().unwrap();
        fixture.controller.set_repository(Some(other.path()));
        assert_eq!(*exit.borrow(), Some(None));
        assert!(!session.lock().unwrap().terminated);
    }
}
