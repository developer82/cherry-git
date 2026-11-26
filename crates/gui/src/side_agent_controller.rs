//! Runs the side agent (the inspector's chat): sends messages to the AI
//! agent, runs the commands it proposes, pins history items to the
//! conversation, and keeps each repository's conversation on disk.
//!
//! Decisions are made by [`ChatFlow`]; this module talks to the workers,
//! the terminal, and the window.
//!
//! Thread ownership: the [`SideAgentController`] and its state live on the
//! UI thread. Agent requests run on the `side-agent` worker; commands run
//! on the operation worker (one at a time with the toolbar's git
//! operations); loading and saving conversations and copying run on the
//! repository worker. Progress (what the agent does, command output) is
//! written by those threads into [`LiveProgress`] behind a mutex and shown
//! by a UI-thread timer; no lock is held while the window is updated.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cherry_git_application::{
    AgentActivity, AgentError, AgentSandbox, AskSideAgent, CancellationToken, ChatHistory,
    Clipboard, CommandRunError, RunAgentCommand, SavedChat, SideAgentRequest,
};
use cherry_git_domain::{
    AiAgent, ChatRequest, ChatTranscript, CommandResult, ContextItem, ShellKind,
    TerminalAssistSettings, describe_repository,
};

use crate::bindings::{
    apply_activity, apply_chat, apply_draft, apply_live_output, apply_mentions, focus_composer,
};
use crate::presenters::agent::{
    ChatPresentation, LinkReference, activity_view, chip_view, link_reference, mention_candidates,
    mention_query, present_chat, without_mention,
};
use crate::presenters::agent_display_name;
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::side_agent::{ChatEffect, ChatFlow, RunMode, StepKey};
use crate::terminal_controller::{TerminalController, operating_system_name};
use crate::ui::MainWindow;
use crate::view_models::{ActivityView, ChatAvailability, ChatPanelView};

/// How often live progress is shown while the agent works or a command
/// runs.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

/// Use cases and capabilities of the side agent.
#[derive(Clone)]
pub struct SideAgentServices {
    /// Asks the agent (run on the side-agent worker).
    pub ask: AskSideAgent,
    /// Runs proposed commands (run on the operation worker).
    pub run_command: RunAgentCommand,
    /// Keeps each repository's conversation (run on the repository worker).
    pub history: ChatHistory,
    /// Copies commands (run on the repository worker).
    pub clipboard: Arc<dyn Clipboard>,
    /// The user's shell (the commands are written for it).
    pub shell: ShellKind,
}

/// What goes with a request besides the message.
struct AskOptions {
    transcript: ChatTranscript,
    context: Vec<ContextItem>,
    access_granted: bool,
    auto_run: bool,
}

/// Progress reported by worker threads, shown by the UI timer.
#[derive(Debug, Default)]
struct LiveProgress {
    activity: Option<AgentActivity>,
    output: String,
    changed: bool,
}

/// What the controller works with.
pub(crate) struct SideAgentParts {
    pub window: slint::Weak<MainWindow>,
    pub services: SideAgentServices,
    pub repository: Rc<RepositoryController>,
    pub terminal: Rc<TerminalController>,
    /// Runs agent requests (which may take minutes).
    pub agent_worker: Rc<RepositoryWorker>,
    /// Runs commands, one at a time with other repository operations.
    pub command_worker: Rc<RepositoryWorker>,
    /// Loads and saves conversations, copies text.
    pub io_worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    /// Shows the agent panel.
    pub show_panel: Box<dyn Fn()>,
    /// Shows the terminal panel.
    pub show_terminal: Box<dyn Fn()>,
    /// Opens the settings dialog.
    pub open_settings: Box<dyn Fn()>,
}

#[derive(Default)]
struct State {
    flow: ChatFlow,
    /// The open repository's root.
    root: Option<PathBuf>,
    agent: Option<AiAgent>,
    installed: Option<BTreeSet<AiAgent>>,
    settings: TerminalAssistSettings,
    /// What the panel shows.
    shown: ChatPanelView,
    shown_activity: ActivityView,
    cancel_ask: Option<CancellationToken>,
    cancel_run: Option<CancellationToken>,
    /// Matches of the `@` mention being typed.
    mentions: Vec<ContextItem>,
    /// Identifies the latest conversation load.
    load_generation: u64,
}

/// UI-thread handle for the side agent; see the module documentation.
pub(crate) struct SideAgentController {
    parts: SideAgentParts,
    live: Arc<Mutex<LiveProgress>>,
    timer: slint::Timer,
    state: RefCell<State>,
}

impl SideAgentController {
    pub(crate) fn new(parts: SideAgentParts) -> Rc<Self> {
        let controller = Rc::new(Self {
            parts,
            live: Arc::default(),
            timer: slint::Timer::default(),
            state: RefCell::default(),
        });
        controller.render();
        controller
    }

    /// The chosen agent or its settings changed.
    pub(crate) fn set_agent(&self, agent: Option<AiAgent>, settings: TerminalAssistSettings) {
        {
            let mut state = self.state.borrow_mut();
            state.agent = agent;
            state.settings = settings;
        }
        self.render();
    }

    /// Agent detection finished with `installed`.
    pub(crate) fn set_installed_agents(&self, installed: &BTreeSet<AiAgent>) {
        self.state.borrow_mut().installed = Some(installed.clone());
        self.render();
    }

    /// The open repository changed (`None`: none is open). The previous
    /// conversation stops; the new repository's saved one is loaded.
    pub(crate) fn set_repository(self: &Rc<Self>, root: Option<&Path>) {
        let generation = {
            let mut state = self.state.borrow_mut();
            if state.root.as_deref() == root {
                return;
            }
            if let Some(cancel) = state.cancel_ask.take() {
                cancel.cancel();
            }
            if let Some(cancel) = state.cancel_run.take() {
                cancel.cancel();
            }
            state.root = root.map(Path::to_owned);
            state.flow = ChatFlow::default().with_auto_run(state.flow.auto_run());
            state.mentions.clear();
            state.load_generation += 1;
            state.load_generation
        };
        self.render();
        let Some(root) = root.map(Path::to_owned) else {
            return;
        };
        let history = self.parts.services.history.clone();
        let loaded = self.parts.io_worker.run(move || history.load(&root));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let Some(saved) = loaded.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.load_generation != generation {
                    return;
                }
                let auto_run = state.flow.auto_run();
                state.flow =
                    ChatFlow::restore(saved.transcript, saved.context).with_auto_run(auto_run);
            }
            this.render();
        }));
    }

    /// The repository was reloaded (new commits, refs): references and
    /// quick prompts may change.
    pub(crate) fn repository_changed(&self) {
        self.render();
    }

    // ── User actions ─────────────────────────────────────────────────────

    /// Sends `text`; the message box is emptied when it was accepted.
    pub(crate) fn send(self: &Rc<Self>, text: &str) {
        if !self.is_ready() {
            return;
        }
        let effects = self.state.borrow_mut().flow.send(text);
        if effects.is_empty() {
            return;
        }
        self.state.borrow_mut().mentions.clear();
        if let Some(window) = self.parts.window.upgrade() {
            apply_draft(&window, "");
            apply_mentions(&window, &[]);
        }
        self.perform(effects);
    }

    pub(crate) fn stop(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().flow.stop();
        self.perform(effects);
    }

    pub(crate) fn new_chat(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().flow.new_chat();
        self.perform(effects);
        if let Some(window) = self.parts.window.upgrade() {
            focus_composer(&window);
        }
    }

    pub(crate) fn run_step(self: &Rc<Self>, key: StepKey, mode: RunMode) {
        let effects = self.state.borrow_mut().flow.run_step(key, mode);
        self.perform(effects);
    }

    pub(crate) fn run_anyway(self: &Rc<Self>, key: StepKey) {
        let effects = self.state.borrow_mut().flow.run_anyway(key);
        self.perform(effects);
    }

    pub(crate) fn cancel_confirm(self: &Rc<Self>, key: StepKey) {
        let effects = self.state.borrow_mut().flow.cancel_confirm(key);
        self.perform(effects);
    }

    pub(crate) fn run_all(self: &Rc<Self>, turn: usize) {
        let effects = self.state.borrow_mut().flow.run_all(turn);
        self.perform(effects);
    }

    pub(crate) fn toggle_output(&self, key: StepKey) {
        self.state.borrow_mut().flow.toggle_output(key);
        self.render();
    }

    pub(crate) fn allow_access(self: &Rc<Self>, for_conversation: bool) {
        let effects = self.state.borrow_mut().flow.allow_access(for_conversation);
        self.perform(effects);
    }

    pub(crate) fn deny_access(&self) {
        self.state.borrow_mut().flow.deny_access();
        self.render();
    }

    /// Turns auto-run on or off (from the settings or the panel's switch).
    pub(crate) fn set_auto_run(self: &Rc<Self>, enabled: bool) {
        if self.state.borrow().flow.auto_run() == enabled {
            return;
        }
        let effects = self.state.borrow_mut().flow.set_auto_run(enabled);
        self.perform(effects);
    }

    /// Continues auto-run after it paused.
    pub(crate) fn resume_auto(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().flow.resume_auto();
        self.perform(effects);
    }

    pub(crate) fn retry(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().flow.retry();
        self.perform(effects);
    }

    pub(crate) fn dismiss_error(&self) {
        self.state.borrow_mut().flow.dismiss_error();
        self.render();
    }

    pub(crate) fn remove_chip(self: &Rc<Self>, index: usize) {
        let effects = self.state.borrow_mut().flow.remove_context(index);
        self.perform(effects);
    }

    pub(crate) fn copy_text(self: &Rc<Self>, text: String) {
        self.perform(vec![ChatEffect::Copy(text)]);
    }

    pub(crate) fn open_settings(&self) {
        (self.parts.open_settings)();
    }

    /// Pins `items`, shows the panel, and focuses the message box.
    pub(crate) fn add_context(self: &Rc<Self>, items: Vec<ContextItem>) {
        if items.is_empty() {
            return;
        }
        (self.parts.show_panel)();
        let effects = self.state.borrow_mut().flow.add_context(items);
        self.perform(effects);
        if let Some(window) = self.parts.window.upgrade() {
            focus_composer(&window);
        }
    }

    /// Pins `items`, shows the panel, and sends `prompt` (when nothing else
    /// is running).
    pub(crate) fn ask_about(self: &Rc<Self>, items: Vec<ContextItem>, prompt: &str) {
        (self.parts.show_panel)();
        let effects = self.state.borrow_mut().flow.add_context(items);
        self.perform(effects);
        self.send(prompt);
    }

    /// Shows the panel and focuses the message box (⌘I / Ctrl+I).
    pub(crate) fn focus(&self) {
        (self.parts.show_panel)();
        if let Some(window) = self.parts.window.upgrade() {
            focus_composer(&window);
        }
    }

    /// The message box text changed: shows the matches of an `@` mention
    /// typed at its end.
    pub(crate) fn draft_edited(&self, draft: &str) {
        let mentions = match mention_query(draft) {
            Some((_, query)) => self.parts.repository.with_snapshot(|snapshot| {
                snapshot.map_or_else(Vec::new, |snapshot| mention_candidates(snapshot, query))
            }),
            None => Vec::new(),
        };
        let chips: Vec<_> = mentions.iter().map(chip_view).collect();
        self.state.borrow_mut().mentions = mentions;
        if let Some(window) = self.parts.window.upgrade() {
            apply_mentions(&window, &chips);
        }
    }

    /// Mention `index` was picked: it is pinned and its `@` text removed.
    pub(crate) fn mention_picked(self: &Rc<Self>, index: usize, draft: &str) {
        let item = {
            let mut state = self.state.borrow_mut();
            let item = state.mentions.get(index).cloned();
            state.mentions.clear();
            item
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_mentions(&window, &[]);
            if item.is_some() {
                apply_draft(&window, &without_mention(draft));
            }
        }
        if let Some(item) = item {
            let effects = self.state.borrow_mut().flow.add_context(vec![item]);
            self.perform(effects);
        }
    }

    /// A link in an answer was clicked: selects the commit or branch tip.
    pub(crate) fn link_clicked(self: &Rc<Self>, link: &str) {
        let target = match link_reference(link) {
            Some(LinkReference::Commit(id)) => Some(id),
            Some(LinkReference::Branch(name)) => self.parts.repository.with_snapshot(|snapshot| {
                snapshot.and_then(|snapshot| {
                    snapshot
                        .local_branches
                        .iter()
                        .find(|branch| branch.name == name)
                        .map(|branch| branch.tip.clone())
                        .or_else(|| {
                            snapshot
                                .remote_branches
                                .iter()
                                .find(|branch| branch.name == name)
                                .map(|branch| branch.tip.clone())
                        })
                })
            }),
            None => None,
        };
        if let Some(id) = target
            && !self.parts.repository.select_commit(&id)
        {
            tracing::debug!("linked commit is not in the loaded history");
        }
    }

    // ── Effects ──────────────────────────────────────────────────────────

    fn perform(self: &Rc<Self>, effects: Vec<ChatEffect>) {
        for effect in effects {
            match effect {
                ChatEffect::Ask {
                    request,
                    transcript,
                    context,
                    access_granted,
                    auto_run,
                    generation,
                } => self.ask(
                    request,
                    AskOptions {
                        transcript,
                        context,
                        access_granted,
                        auto_run,
                    },
                    generation,
                ),
                ChatEffect::CancelAsk => {
                    if let Some(cancel) = self.state.borrow_mut().cancel_ask.take() {
                        cancel.cancel();
                    }
                }
                ChatEffect::RunBackground { key, command } => self.run_background(key, command),
                ChatEffect::StopRun => {
                    if let Some(cancel) = self.state.borrow().cancel_run.as_ref() {
                        cancel.cancel();
                    }
                }
                ChatEffect::RunInTerminal { key, command } => self.run_in_terminal(key, command),
                ChatEffect::InsertInTerminal(command) => {
                    (self.parts.show_terminal)();
                    self.parts.terminal.insert_for_agent(&command);
                }
                ChatEffect::Copy(text) => self.copy(text),
                ChatEffect::Save => self.save(),
                ChatEffect::Reload => {
                    let root = self.state.borrow().root.clone();
                    if let Some(root) = root {
                        self.parts.repository.open(root);
                    }
                }
            }
        }
        self.render();
    }

    fn ask(self: &Rc<Self>, request: ChatRequest, options: AskOptions, generation: u64) {
        let AskOptions {
            transcript,
            context,
            access_granted,
            auto_run,
        } = options;
        let repository_state = self
            .parts
            .repository
            .with_snapshot(|snapshot| snapshot.map(describe_repository));
        let (side_request, cancel) = {
            let mut state = self.state.borrow_mut();
            let (Some(agent), Some(root)) = (state.agent, state.root.clone()) else {
                drop(state);
                self.finish_ask(generation, Err(AgentError::NotInstalled));
                return;
            };
            if let Some(previous) = state.cancel_ask.take() {
                previous.cancel();
            }
            let cancel = CancellationToken::new();
            state.cancel_ask = Some(cancel.clone());
            (
                SideAgentRequest {
                    agent,
                    request,
                    shell: self.parts.services.shell,
                    operating_system: operating_system_name().to_owned(),
                    repository_root: root,
                    repository_state,
                    context,
                    transcript,
                    settings: state.settings,
                    access_granted,
                    auto_run,
                },
                cancel,
            )
        };
        self.reset_live();
        let ask = self.parts.services.ask.clone();
        let live = Arc::clone(&self.live);
        let result = self.parts.agent_worker.run(move || {
            ask.execute(&side_request, &cancel, &|activity| {
                let mut live = live.lock().unwrap_or_else(PoisonError::into_inner);
                live.activity = Some(activity);
                live.changed = true;
            })
        });
        self.start_progress();
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let result = result.await.unwrap_or_else(|| {
                tracing::error!("agent request did not finish");
                Err(AgentError::Failed(String::new()))
            });
            this.finish_ask(generation, result);
        }));
    }

    fn finish_ask(
        self: &Rc<Self>,
        generation: u64,
        result: Result<cherry_git_application::SideAgentOutcome, AgentError>,
    ) {
        if let Err(error) = &result {
            tracing::info!(%error, "agent chat request ended without an answer");
        }
        let effects = self.state.borrow_mut().flow.finished(generation, result);
        self.perform(effects);
        self.show_progress();
    }

    fn run_background(self: &Rc<Self>, key: StepKey, command: String) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let cancel = CancellationToken::new();
        let redact = self.state.borrow().settings.redact_secrets;
        self.state.borrow_mut().cancel_run = Some(cancel.clone());
        self.reset_live();
        let run = self.parts.services.run_command.clone();
        let live = Arc::clone(&self.live);
        let line = command.clone();
        let result = self.parts.command_worker.run(move || {
            run.execute(&line, &root, redact, &cancel, &|text| {
                let mut live = live.lock().unwrap_or_else(PoisonError::into_inner);
                live.output.push_str(text);
                live.changed = true;
            })
        });
        self.start_progress();
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let result = match result.await {
                Some(Ok(result)) => result,
                Some(Err(CommandRunError::Io(error))) => {
                    tracing::warn!(%error, "could not run the command");
                    CommandResult {
                        command,
                        exit_code: None,
                        output: error.to_string(),
                        stopped: false,
                    }
                }
                None => CommandResult {
                    command,
                    exit_code: None,
                    output: String::new(),
                    stopped: true,
                },
            };
            this.state.borrow_mut().cancel_run = None;
            this.step_finished(key, result);
        }));
    }

    fn run_in_terminal(self: &Rc<Self>, key: StepKey, command: String) {
        (self.parts.show_terminal)();
        let weak: Weak<Self> = Rc::downgrade(self);
        let line = command.clone();
        self.parts.terminal.run_for_agent(
            &command,
            Box::new(move |exit_code| {
                if let Some(this) = weak.upgrade() {
                    this.step_finished(
                        key,
                        CommandResult {
                            command: line,
                            exit_code,
                            output: String::new(),
                            stopped: false,
                        },
                    );
                }
            }),
        );
    }

    fn step_finished(self: &Rc<Self>, key: StepKey, result: CommandResult) {
        let effects = self.state.borrow_mut().flow.step_finished(key, result);
        self.perform(effects);
        self.show_progress();
    }

    fn copy(self: &Rc<Self>, text: String) {
        let clipboard = Arc::clone(&self.parts.services.clipboard);
        let written = self
            .parts
            .io_worker
            .run(move || clipboard.write_text(&text));
        (self.parts.spawn)(Box::pin(async move {
            if let Some(Err(error)) = written.await {
                tracing::warn!(%error, "could not copy from the agent chat");
            }
        }));
    }

    fn save(&self) {
        let (root, chat) = {
            let state = self.state.borrow();
            let Some(root) = state.root.clone() else {
                return;
            };
            (
                root,
                SavedChat {
                    transcript: state.flow.transcript().clone(),
                    context: state.flow.context().to_vec(),
                },
            )
        };
        let history = self.parts.services.history.clone();
        // Saved in order on the worker; nothing waits for it.
        let _saved = self.parts.io_worker.run(move || history.save(&root, &chat));
    }

    /// Stops the request and command in flight (the window is closing).
    pub(crate) fn finish(&self) {
        let state = self.state.borrow();
        if let Some(cancel) = &state.cancel_ask {
            cancel.cancel();
        }
        if let Some(cancel) = &state.cancel_run {
            cancel.cancel();
        }
        self.timer.stop();
    }

    // ── Showing ──────────────────────────────────────────────────────────

    fn availability(&self) -> (ChatAvailability, String, bool) {
        let state = self.state.borrow();
        let name = state.agent.map(agent_display_name).unwrap_or_default();
        let limited = state.agent.is_some_and(|agent| {
            self.parts.services.ask.sandbox(agent) == AgentSandbox::Unrestricted
        });
        let availability = match state.agent {
            None => ChatAvailability::NoAgent,
            Some(agent)
                if state
                    .installed
                    .as_ref()
                    .is_some_and(|installed| !installed.contains(&agent)) =>
            {
                ChatAvailability::NotInstalled
            }
            Some(_) if state.root.is_none() => ChatAvailability::NoRepository,
            Some(_) => ChatAvailability::Ready,
        };
        (availability, name.to_owned(), limited)
    }

    fn is_ready(&self) -> bool {
        self.availability().0 == ChatAvailability::Ready
    }

    /// Shows the conversation.
    pub(crate) fn render(&self) {
        let (availability, agent_name, limited_context) = self.availability();
        let view = {
            let state = self.state.borrow();
            self.parts.repository.with_snapshot(|snapshot| {
                present_chat(
                    &state.flow,
                    &ChatPresentation {
                        availability,
                        agent_name: &agent_name,
                        limited_context,
                        snapshot,
                    },
                )
            })
        };
        let previous = std::mem::replace(&mut self.state.borrow_mut().shown, view.clone());
        if previous == view && previous != ChatPanelView::default() {
            return;
        }
        if let Some(window) = self.parts.window.upgrade() {
            apply_chat(&window, &view, &previous);
        }
    }

    fn reset_live(&self) {
        *self.live.lock().unwrap_or_else(PoisonError::into_inner) = LiveProgress {
            changed: true,
            ..LiveProgress::default()
        };
    }

    /// Shows live progress until nothing runs any more.
    fn start_progress(self: &Rc<Self>) {
        self.show_progress();
        if self.timer.running() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.timer
            .start(slint::TimerMode::Repeated, PROGRESS_INTERVAL, move || {
                if let Some(this) = weak.upgrade() {
                    this.show_progress();
                }
            });
    }

    /// Shows what the agent does and the running command's output.
    fn show_progress(&self) {
        let (activity, output, changed) = {
            let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
            let changed = std::mem::take(&mut live.changed);
            (live.activity.clone(), live.output.clone(), changed)
        };
        let (busy, running_step) = {
            let state = self.state.borrow();
            (state.flow.is_busy(), state.flow.running_step())
        };
        if !busy {
            self.timer.stop();
        }
        if !changed && busy {
            return;
        }
        let activity = activity.as_ref().map(activity_view).unwrap_or_default();
        let Some(window) = self.parts.window.upgrade() else {
            return;
        };
        if self.state.borrow().shown_activity != activity {
            apply_activity(&window, &activity);
            self.state.borrow_mut().shown_activity = activity;
        }
        apply_live_output(&window, running_step, &output);
    }
}

#[cfg(test)]
mod tests;
