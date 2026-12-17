//! Runs the side agent (the inspector's chat): sends messages to the AI
//! agent, runs the commands it proposes, pins history items to the
//! conversation, and keeps each repository's conversations on disk (its
//! chat history), from which the user can resume one.
//!
//! Each time the app starts, a repository opens with a new, empty
//! conversation. Switching to another repository and back during the same
//! run shows the conversation that was open there.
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
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use cherry_git_application::{
    AgentActivity, AgentError, AgentSandbox, AskSideAgent, CancellationToken, ChatHistory,
    ChatSession, ChatSessionId, ChatSessionSummary, Clipboard, CommandRunError, RunAgentCommand,
    SavedChat, SideAgentRequest,
};
use cherry_git_domain::{
    AiAgent, ChatRequest, ChatTranscript, ChatTurn, CommandResult, ContextItem, ShellKind,
    TerminalAssistSettings, describe_repository,
};

use crate::bindings::{
    apply_activity, apply_chat, apply_chat_sessions, apply_draft, apply_live_output,
    apply_mentions, focus_composer,
};
use crate::presenters::agent::{
    ChatPresentation, LinkReference, activity_view, chip_view, link_reference, mention_candidates,
    mention_query, present_chat, without_mention,
};
use crate::presenters::agent_display_name;
use crate::presenters::chat_sessions::present_chat_sessions;
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::{JobResult, RepositoryWorker};
use crate::side_agent::{ChatEffect, ChatFlow, RunMode, StepKey};
use crate::state::message_history::{MessageHistory, on_first_line, on_last_line};
use crate::terminal_controller::{TerminalController, operating_system_name};
use crate::ui::MainWindow;
use crate::view_models::{ActivityView, ChatAvailability, ChatPanelView, ChatSessionsView};

/// How often live progress is shown while the agent works or a command
/// runs.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

/// Most messages kept per repository for browsing with Up and Down.
const MAX_SENT_MESSAGES: usize = 200;

/// Use cases and capabilities of the side agent.
#[derive(Clone)]
pub struct SideAgentServices {
    /// Asks the agent (run on the side-agent worker).
    pub ask: AskSideAgent,
    /// Runs proposed commands (run on the operation worker).
    pub run_command: RunAgentCommand,
    /// Keeps each repository's conversations (run on the repository worker).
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
    /// Where the user is among the earlier messages (Up and Down in the
    /// message box).
    browsing: MessageHistory,
    /// Messages sent in each repository during this run, oldest first.
    sent: HashMap<PathBuf, Vec<String>>,
    /// Identifies the latest conversation load.
    load_generation: u64,
    /// The conversation shown, once it has been saved (`None`: nothing was
    /// said yet).
    session: Option<ChatSession>,
    /// The conversation that was shown in each repository left during this
    /// run (shown again when it is opened again).
    open_by_repository: HashMap<PathBuf, ChatSession>,
    /// The open repository's saved conversations, most recent first.
    sessions: Vec<ChatSessionSummary>,
    /// Search text of the chat history menu.
    sessions_query: String,
    /// What the chat history menu shows.
    shown_sessions: ChatSessionsView,
}

impl State {
    /// The user's messages to browse, newest first: those of the
    /// conversation shown, then others sent in the repository during this
    /// run.
    fn earlier_messages(&self) -> Vec<String> {
        let shown = self
            .flow
            .transcript()
            .turns()
            .iter()
            .rev()
            .filter_map(|turn| match turn {
                ChatTurn::User { text, .. } => Some(text),
                _ => None,
            });
        let sent = self.root.as_ref().and_then(|root| self.sent.get(root));
        shown
            .chain(sent.into_iter().flatten().rev())
            .cloned()
            .collect()
    }

    /// Remembers that the user sent `text`.
    fn remember_sent(&mut self, text: &str) {
        self.browsing.end_navigation();
        let Some(root) = self.root.clone() else {
            return;
        };
        let sent = self.sent.entry(root).or_default();
        let text = text.trim();
        sent.retain(|known| known != text);
        sent.push(text.to_owned());
        if sent.len() > MAX_SENT_MESSAGES {
            sent.remove(0);
        }
    }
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
    /// conversation stops (it stays in the history); the new repository
    /// starts with a new conversation, or the one shown there earlier in
    /// this run.
    pub(crate) fn set_repository(self: &Rc<Self>, root: Option<&Path>) {
        let (generation, reopened) = {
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
            if let (Some(previous), Some(session)) = (state.root.take(), state.session.take()) {
                state.open_by_repository.insert(previous, session);
            }
            state.root = root.map(Path::to_owned);
            state.flow = ChatFlow::default().with_auto_run(state.flow.auto_run());
            state.mentions.clear();
            state.sessions.clear();
            state.sessions_query.clear();
            state.load_generation += 1;
            let reopened = root.and_then(|root| state.open_by_repository.get(root).cloned());
            (state.load_generation, reopened)
        };
        self.render();
        self.show_sessions();
        if let (Some(root), Some(session)) = (root, reopened) {
            self.load_session(root.to_owned(), session, generation);
        }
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
        {
            let mut state = self.state.borrow_mut();
            state.mentions.clear();
            state.remember_sent(text);
        }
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

    /// Starts a new conversation; the current one stays in the history.
    pub(crate) fn new_chat(self: &Rc<Self>) {
        let effects = {
            let mut state = self.state.borrow_mut();
            state.session = None;
            state.load_generation += 1;
            state.flow.new_chat()
        };
        self.perform(effects);
        self.show_sessions();
        if let Some(window) = self.parts.window.upgrade() {
            focus_composer(&window);
        }
    }

    /// Sends the user's message in turn `turn` again, at the end of the
    /// conversation. The message being written stays.
    pub(crate) fn resend(self: &Rc<Self>, turn: usize) {
        if !self.is_ready() {
            return;
        }
        let effects = {
            let mut state = self.state.borrow_mut();
            let Some(text) = state.flow.user_text(turn).map(str::to_owned) else {
                return;
            };
            state.flow.send(&text)
        };
        self.perform(effects);
    }

    /// Starts a new conversation holding what was said before the user's
    /// message in turn `turn`, with that message in the message box. The
    /// current conversation stays in the history.
    pub(crate) fn branch(self: &Rc<Self>, turn: usize) {
        let (text, effects) = {
            let mut state = self.state.borrow_mut();
            let Some(text) = state.flow.user_text(turn).map(str::to_owned) else {
                return;
            };
            state.session = None;
            state.load_generation += 1;
            state.mentions.clear();
            state.browsing.end_navigation();
            (text, state.flow.branch(turn))
        };
        self.perform(effects);
        self.show_sessions();
        if let Some(window) = self.parts.window.upgrade() {
            apply_mentions(&window, &[]);
            apply_draft(&window, &text);
            focus_composer(&window);
        }
    }

    // ── Chat history ─────────────────────────────────────────────────────

    /// The chat history menu opened: its search is empty and the history
    /// is read again.
    pub(crate) fn chats_opened(self: &Rc<Self>) {
        self.state.borrow_mut().sessions_query.clear();
        self.show_sessions();
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let history = self.parts.services.history.clone();
        let listed = {
            let root = root.clone();
            self.parts.io_worker.run(move || history.list(&root))
        };
        self.show_listed(root, listed);
    }

    /// The chat history menu's search changed to `query`.
    pub(crate) fn chats_search(&self, query: &str) {
        self.state.borrow_mut().sessions_query = query.to_owned();
        self.show_sessions();
    }

    /// Shows saved conversation `id` of the open repository, to continue
    /// it. What runs in the current one stops; it stays in the history.
    pub(crate) fn resume_chat(self: &Rc<Self>, id: &str) {
        let Some(id) = ChatSessionId::parse(id) else {
            return;
        };
        let (root, session, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            if state
                .session
                .as_ref()
                .is_some_and(|session| session.id == id)
            {
                return;
            }
            let Some(created) = state
                .sessions
                .iter()
                .find(|session| session.id == id)
                .map(|session| session.created)
            else {
                return;
            };
            state.load_generation += 1;
            (root, ChatSession { id, created }, state.load_generation)
        };
        self.load_session(root, session, generation);
    }

    /// Deletes saved conversation `id` of the open repository. Deleting
    /// the one shown starts a new conversation.
    pub(crate) fn delete_chat(self: &Rc<Self>, id: &str) {
        let Some(id) = ChatSessionId::parse(id) else {
            return;
        };
        let (root, current) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.sessions.retain(|session| session.id != id);
            state
                .open_by_repository
                .retain(|_, session| session.id != id);
            let current = state
                .session
                .as_ref()
                .is_some_and(|session| session.id == id);
            (root, current)
        };
        if current {
            self.new_chat();
        } else {
            self.show_sessions();
        }
        let history = self.parts.services.history.clone();
        let listed = {
            let root = root.clone();
            self.parts.io_worker.run(move || {
                history.delete(&root, &id);
                history.list(&root)
            })
        };
        self.show_listed(root, listed);
    }

    /// Loads `session` of `root` and shows it, unless another load or
    /// conversation started since (`generation`). A conversation that is
    /// gone is dropped from the history menu.
    fn load_session(self: &Rc<Self>, root: PathBuf, session: ChatSession, generation: u64) {
        let history = self.parts.services.history.clone();
        let loaded = {
            let root = root.clone();
            let id = session.id.clone();
            self.parts.io_worker.run(move || history.load(&root, &id))
        };
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let Some(loaded) = loaded.await else {
                return;
            };
            let effects = {
                let mut state = this.state.borrow_mut();
                if state.load_generation != generation || state.root.as_ref() != Some(&root) {
                    return;
                }
                let Some(saved) = loaded else {
                    state.sessions.retain(|known| known.id != session.id);
                    state.open_by_repository.remove(&root);
                    drop(state);
                    this.show_sessions();
                    return;
                };
                state.session = Some(session);
                state.mentions.clear();
                state.flow.resume(saved.transcript, saved.context)
            };
            this.perform(effects);
            this.show_sessions();
        }));
    }

    /// Shows the history of `root` once `listed` has been read (unless
    /// another repository is open by then).
    fn show_listed(self: &Rc<Self>, root: PathBuf, listed: JobResult<Vec<ChatSessionSummary>>) {
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let Some(sessions) = listed.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.root.as_ref() != Some(&root) {
                    return;
                }
                state.sessions = sessions;
            }
            this.show_sessions();
        }));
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

    /// Starts a new conversation with only `items` pinned, shows the
    /// panel, and sends `prompt` ("AI: Explain changes" in the file tree).
    pub(crate) fn ask_in_new_chat(self: &Rc<Self>, items: Vec<ContextItem>, prompt: &str) {
        self.new_chat();
        let effects = self.state.borrow_mut().flow.replace_context(items);
        self.perform(effects);
        (self.parts.show_panel)();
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
        {
            let mut state = self.state.borrow_mut();
            state.mentions = mentions;
            // The text is the user's own from here on.
            state.browsing.end_navigation();
        }
        if let Some(window) = self.parts.window.upgrade() {
            apply_mentions(&window, &chips);
        }
    }

    /// Up (`older`) or Down in the message box with the caret at byte
    /// offset `cursor` of `text`: from the first or last line, shows an
    /// earlier message of the user, or the text being written again.
    /// Returns whether the text changed (the key is then used up).
    pub(crate) fn history_step(&self, older: bool, text: &str, cursor: usize) -> bool {
        let at_edge = if older {
            on_first_line(text, cursor)
        } else {
            on_last_line(text, cursor)
        };
        if !at_edge {
            return false;
        }
        let message = {
            let mut state = self.state.borrow_mut();
            let messages = state.earlier_messages();
            state.browsing.set_entries(messages);
            if older {
                state.browsing.older(text).map(str::to_owned)
            } else {
                state.browsing.newer()
            }
        };
        let (Some(message), Some(window)) = (message, self.parts.window.upgrade()) else {
            return false;
        };
        apply_draft(&window, &message);
        true
    }

    /// Mention `index` was picked: it is pinned and its `@` text removed.
    pub(crate) fn mention_picked(self: &Rc<Self>, index: usize, draft: &str) {
        let item = {
            let mut state = self.state.borrow_mut();
            let item = state.mentions.get(index).cloned();
            state.mentions.clear();
            state.browsing.end_navigation();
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

    /// Saves the conversation in the history (a new entry the first time
    /// something was said in it).
    fn save(&self) {
        let (root, session, chat, first) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            if state.flow.transcript().is_empty() {
                return;
            }
            let first = state.session.is_none();
            let session = state
                .session
                .get_or_insert_with(|| self.parts.services.history.start())
                .clone();
            (
                root,
                session,
                SavedChat {
                    transcript: state.flow.transcript().clone(),
                    context: state.flow.context().to_vec(),
                },
                first,
            )
        };
        let history = self.parts.services.history.clone();
        // Saved in order on the worker; nothing waits for it.
        let _saved = self
            .parts
            .io_worker
            .run(move || history.save(&root, &session, &chat));
        if first {
            self.show_sessions();
        }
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

    /// Shows the history menu's rows.
    fn show_sessions(&self) {
        let view = {
            let state = self.state.borrow();
            present_chat_sessions(
                &state.sessions,
                &state.sessions_query,
                state.session.as_ref().map(|session| &session.id),
                SystemTime::now(),
            )
        };
        let previous = std::mem::replace(&mut self.state.borrow_mut().shown_sessions, view.clone());
        if previous == view && previous != ChatSessionsView::default() {
            return;
        }
        if let Some(window) = self.parts.window.upgrade() {
            apply_chat_sessions(&window, &view, &previous);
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
