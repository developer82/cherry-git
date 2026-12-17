//! Tests of the side agent controller, with fake agent, runner, store, and
//! terminal, the inline worker, and a real window (testing backend).

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use cherry_git_application::{
    AgentQuestion, ChatStore, ChatStoreError, ClipboardError, CommandExit, CommandRunner,
    OpenTerminal, SavedSession, TerminalAssistant, TerminalChangeListener, TerminalError,
    TerminalLaunch, TerminalLauncher, TerminalSession, ToolAccess, WallClock,
};
use cherry_git_domain::{PromptState, TerminalScreen, TerminalSize};
use slint::{ComponentHandle, Model};

use super::*;
use crate::operation_controller::tests::{Harness, harness};
use crate::terminal_controller::TerminalServices;
use crate::ui::{
    AgentAvailability as SlintAvailability, AgentBridge, ChatEntryKind as SlintEntryKind,
    ChatStatus as SlintStatus, ChipKind as SlintChipKind, SuggestionKind as SlintSuggestionKind,
};

/// Answers with queued replies (the last one again when the queue runs
/// dry) and records the prompts and access.
#[derive(Default)]
struct FakeAgent {
    replies: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<(String, ToolAccess)>>,
}

impl FakeAgent {
    fn reply(&self, reply: &str) {
        self.replies.lock().unwrap().push_back(reply.to_owned());
    }

    fn prompts(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|(prompt, _)| prompt.clone())
            .collect()
    }
}

impl TerminalAssistant for FakeAgent {
    fn sandbox(&self, agent: AiAgent) -> AgentSandbox {
        if agent == AiAgent::Amp {
            AgentSandbox::Unrestricted
        } else {
            AgentSandbox::ReadOnly
        }
    }

    fn ask(
        &self,
        question: &AgentQuestion<'_>,
        _cancel: &CancellationToken,
    ) -> Result<String, AgentError> {
        self.asked
            .lock()
            .unwrap()
            .push((question.prompt.to_owned(), question.access));
        let mut replies = self.replies.lock().unwrap();
        let reply = if replies.len() > 1 {
            replies.pop_front()
        } else {
            replies.front().cloned()
        };
        reply.ok_or(AgentError::NotInstalled)
    }

    fn ask_with_progress(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
        progress: &dyn Fn(AgentActivity),
    ) -> Result<String, AgentError> {
        progress(AgentActivity::Reading("src/lib.rs".into()));
        self.ask(question, cancel)
    }
}

/// Runs nothing: records commands and answers with `exit`.
#[derive(Default)]
struct FakeRunner {
    ran: Mutex<Vec<String>>,
    exit: Mutex<Option<i32>>,
    fail: Mutex<bool>,
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        command: &str,
        _directory: &Path,
        _cancel: &CancellationToken,
        output: &dyn Fn(&str),
    ) -> Result<CommandExit, CommandRunError> {
        if *self.fail.lock().unwrap() {
            return Err(CommandRunError::Io(std::io::Error::other("no shell")));
        }
        self.ran.lock().unwrap().push(command.to_owned());
        output("working\n");
        Ok(CommandExit {
            exit_code: *self.exit.lock().unwrap(),
            output: "working\ndone\n".into(),
            stopped: false,
        })
    }
}

/// Conversations by repository and id.
#[derive(Default)]
struct FakeStore(Mutex<HashMap<(PathBuf, ChatSessionId), SavedSession>>);

impl FakeStore {
    fn insert(&self, root: &Path, id: &str, text: &str, updated: u64) {
        let chat = SavedChat {
            transcript: ChatTranscript::from_turns(vec![ChatTurn::User {
                text: text.into(),
                context: Vec::new(),
            }]),
            context: Vec::new(),
        };
        let id = ChatSessionId::parse(id).unwrap();
        self.0.lock().unwrap().insert(
            (root.to_owned(), id.clone()),
            SavedSession {
                summary: ChatSessionSummary {
                    id,
                    title: chat.transcript.title(),
                    created: UNIX_EPOCH,
                    updated: UNIX_EPOCH + Duration::from_secs(updated),
                    turns: 1,
                },
                chat,
            },
        );
    }
}

impl ChatStore for FakeStore {
    fn list(&self, repository: &Path) -> Result<Vec<ChatSessionSummary>, ChatStoreError> {
        let mut list: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|((root, _), _)| root == repository)
            .map(|(_, session)| session.summary.clone())
            .collect();
        list.sort_by_key(|session| std::cmp::Reverse(session.updated));
        Ok(list)
    }
    fn load(
        &self,
        repository: &Path,
        id: &ChatSessionId,
    ) -> Result<Option<SavedChat>, ChatStoreError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&(repository.to_owned(), id.clone()))
            .map(|session| session.chat.clone()))
    }
    fn save(&self, repository: &Path, session: &SavedSession) -> Result<(), ChatStoreError> {
        self.0.lock().unwrap().insert(
            (repository.to_owned(), session.summary.id.clone()),
            session.clone(),
        );
        Ok(())
    }
    fn delete(&self, repository: &Path, id: &ChatSessionId) -> Result<(), ChatStoreError> {
        self.0
            .lock()
            .unwrap()
            .remove(&(repository.to_owned(), id.clone()));
        Ok(())
    }
}

/// A clock one second further on every reading (from a recent date, so
/// ages shown are small).
struct TickingClock(Mutex<SystemTime>);

impl Default for TickingClock {
    fn default() -> Self {
        Self(Mutex::new(SystemTime::now()))
    }
}

impl WallClock for TickingClock {
    fn now(&self) -> SystemTime {
        let mut now = self.0.lock().unwrap();
        *now += Duration::from_secs(1);
        *now
    }
}

#[derive(Default)]
struct FakeClipboard(Mutex<Vec<String>>);

impl Clipboard for FakeClipboard {
    fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }
    fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        self.0.lock().unwrap().push(text.to_owned());
        Ok(())
    }
}

/// A terminal session recording what is typed; its screen is shared.
struct FakeSession {
    writes: Arc<Mutex<Vec<u8>>>,
    screen: Arc<Mutex<TerminalScreen>>,
}

impl TerminalSession for FakeSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
        self.writes.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }
    fn resize(&mut self, _size: TerminalSize) -> Result<(), TerminalError> {
        Ok(())
    }
    fn scroll(&mut self, _rows: i32) {}
    fn scroll_to_bottom(&mut self) {}
    fn clear(&mut self) {}
    fn screen(&self) -> TerminalScreen {
        self.screen.lock().unwrap().clone()
    }
    fn terminate(&mut self) {}
}

#[derive(Default)]
struct FakeLauncher {
    writes: Arc<Mutex<Vec<u8>>>,
    screen: Arc<Mutex<TerminalScreen>>,
}

impl TerminalLauncher for FakeLauncher {
    fn shell_name(&self) -> String {
        "zsh".into()
    }
    fn launch(
        &self,
        _launch: &TerminalLaunch,
        _on_change: TerminalChangeListener,
    ) -> Result<Box<dyn TerminalSession>, TerminalError> {
        Ok(Box::new(FakeSession {
            writes: Arc::clone(&self.writes),
            screen: Arc::clone(&self.screen),
        }))
    }
}

/// Polls each future once; one still pending (the terminal's change
/// listener, which never ends) is dropped.
fn lenient_spawner() -> LocalSpawner {
    Rc::new(|mut future| {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let _ = future.as_mut().poll(&mut context);
    })
}

struct Fixture {
    harness: Harness,
    agent: Arc<FakeAgent>,
    runner: Arc<FakeRunner>,
    store: Arc<FakeStore>,
    clipboard: Arc<FakeClipboard>,
    launcher: Arc<FakeLauncher>,
    terminal: Rc<TerminalController>,
    controller: Rc<SideAgentController>,
    panel_shown: Rc<std::cell::Cell<u32>>,
    terminal_shown: Rc<std::cell::Cell<u32>>,
    settings_opened: Rc<std::cell::Cell<u32>>,
    /// The terminal's working directory (it must exist).
    shell_directory: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let harness = harness();
    let agent = Arc::new(FakeAgent::default());
    let runner = Arc::new(FakeRunner::default());
    *runner.exit.lock().unwrap() = Some(0);
    let store = Arc::new(FakeStore::default());
    let clipboard = Arc::new(FakeClipboard::default());
    let launcher = Arc::new(FakeLauncher::default());
    let spawn = crate::repository_controller::tests::immediate_spawner();
    let terminal = TerminalController::new(
        harness.window.as_weak(),
        TerminalServices {
            open_terminal: OpenTerminal::new(Arc::clone(&launcher) as _),
            clipboard: Arc::clone(&clipboard) as _,
            git_activity: Arc::default(),
            ask_assist: cherry_git_application::AskTerminalAssist::new(Arc::clone(&agent) as _),
            agent_reports: Arc::new(cherry_git_application::AgentHookFeed::new()),
        },
        Rc::new(RepositoryWorker::inline()),
        Rc::new(RepositoryWorker::inline()),
        lenient_spawner(),
    );
    let panel_shown = Rc::new(std::cell::Cell::new(0));
    let terminal_shown = Rc::new(std::cell::Cell::new(0));
    let settings_opened = Rc::new(std::cell::Cell::new(0));
    let counter = |cell: &Rc<std::cell::Cell<u32>>| -> Box<dyn Fn()> {
        let cell = Rc::clone(cell);
        Box::new(move || cell.set(cell.get() + 1))
    };
    let shown_terminal = Rc::clone(&terminal);
    let terminal_count = Rc::clone(&terminal_shown);
    let controller = SideAgentController::new(SideAgentParts {
        window: harness.window.as_weak(),
        services: SideAgentServices {
            ask: AskSideAgent::new(Arc::clone(&agent) as _, Arc::clone(&harness.git) as _),
            run_command: RunAgentCommand::new(Arc::clone(&runner) as _),
            history: ChatHistory::new(Arc::clone(&store) as _, Arc::new(TickingClock::default())),
            clipboard: Arc::clone(&clipboard) as _,
            shell: ShellKind::Zsh,
        },
        repository: Rc::clone(&harness.repository),
        terminal: Rc::clone(&terminal),
        agent_worker: Rc::new(RepositoryWorker::inline()),
        command_worker: Rc::new(RepositoryWorker::inline()),
        io_worker: Rc::new(RepositoryWorker::inline()),
        spawn,
        show_panel: counter(&panel_shown),
        show_terminal: Box::new(move || {
            terminal_count.set(terminal_count.get() + 1);
            shown_terminal.set_panel_open(true, true);
        }),
        open_settings: counter(&settings_opened),
    });
    Fixture {
        harness,
        agent,
        runner,
        store,
        clipboard,
        launcher,
        terminal,
        controller,
        panel_shown,
        terminal_shown,
        settings_opened,
        shell_directory: tempfile::tempdir().unwrap(),
    }
}

impl Fixture {
    fn bridge(&self) -> AgentBridge<'_> {
        self.harness.window.global::<AgentBridge>()
    }

    fn root(&self) -> PathBuf {
        self.harness.repository.repository_root().expect("open")
    }

    /// Claude chosen and installed, with the fixture repository open.
    fn ready(&self) {
        self.controller
            .set_agent(Some(AiAgent::Claude), TerminalAssistSettings::default());
        self.controller
            .set_installed_agents(&[AiAgent::Claude, AiAgent::Amp].into());
        self.controller.set_repository(Some(&self.root()));
        self.terminal
            .set_repository(Some(self.shell_directory.path()));
    }

    fn entries(&self) -> Vec<crate::ui::ChatEntryData> {
        self.bridge().get_entries().iter().collect()
    }

    /// The most recently saved conversation of the repository.
    fn saved(&self) -> SavedChat {
        let root = self.root();
        self.store
            .list(&root)
            .unwrap()
            .first()
            .and_then(|latest| self.store.load(&root, &latest.id).unwrap())
            .unwrap_or_default()
    }

    fn sessions(&self) -> Vec<crate::ui::ChatSessionData> {
        self.bridge().get_chat_sessions().iter().collect()
    }
}

#[test]
fn availability_follows_agent_installation_and_repository() {
    let fixture = fixture();
    assert_eq!(
        fixture.bridge().get_availability(),
        SlintAvailability::NoAgent
    );
    fixture
        .controller
        .set_agent(Some(AiAgent::Claude), TerminalAssistSettings::default());
    fixture.controller.set_installed_agents(&BTreeSet::new());
    assert_eq!(
        fixture.bridge().get_availability(),
        SlintAvailability::NotInstalled
    );
    assert_eq!(fixture.bridge().get_agent_name(), "Claude");
    fixture
        .controller
        .set_installed_agents(&[AiAgent::Claude].into());
    assert_eq!(
        fixture.bridge().get_availability(),
        SlintAvailability::NoRepository
    );
    fixture.controller.send("ignored");
    assert!(fixture.agent.prompts().is_empty());
    fixture.ready();
    assert_eq!(
        fixture.bridge().get_availability(),
        SlintAvailability::Ready
    );
    assert!(!fixture.bridge().get_limited_context());
    fixture
        .controller
        .set_agent(Some(AiAgent::Amp), TerminalAssistSettings::default());
    assert!(fixture.bridge().get_limited_context());
    fixture.controller.open_settings();
    assert_eq!(fixture.settings_opened.get(), 1);
}

#[test]
fn a_message_is_answered_saved_and_suggests_follow_ups() {
    let fixture = fixture();
    fixture.ready();
    assert!(
        fixture.bridge().get_suggestions().row_count() > 0,
        "local prompts"
    );
    fixture
        .agent
        .reply("TEXT: It is **fine**.\nSUGGEST: Push it");
    fixture.bridge().set_draft("Is it ok?".into());
    fixture.controller.send("Is it ok?");
    assert_eq!(fixture.bridge().get_draft(), "");
    let entries = fixture.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].kind, SlintEntryKind::User);
    assert_eq!(entries[1].kind, SlintEntryKind::Agent);
    assert_eq!(entries[1].text, "It is **fine**.");
    let suggestions: Vec<_> = fixture.bridge().get_suggestions().iter().collect();
    assert_eq!(suggestions[0].kind, SlintSuggestionKind::Agent);
    assert_eq!(suggestions[0].text, "Push it");
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    assert_eq!(fixture.saved().transcript.turns().len(), 2);
    let prompt = &fixture.agent.prompts()[0];
    assert!(prompt.contains("User's message: Is it ok?"));
    assert!(prompt.contains("Shell: zsh"));
    assert!(prompt.contains("Repository state:"));
}

#[test]
fn background_steps_show_output_and_the_agent_continues() {
    let fixture = fixture();
    fixture.ready();
    fixture
        .agent
        .reply("TEXT: Fetch first.\nCOMMAND: git fetch\nEXPLAIN: Get news");
    fixture.agent.reply("TEXT: Fetched.");
    fixture.controller.send("Update");
    fixture.controller.run_step((1, 0), RunMode::Background);
    assert_eq!(*fixture.runner.ran.lock().unwrap(), ["git fetch"]);
    let prompts = fixture.agent.prompts();
    assert_eq!(prompts.len(), 2);
    assert!(
        prompts[1].contains("$ git fetch (exit code 0)"),
        "{}",
        prompts[1]
    );
    assert!(prompts[1].contains("The commands above were just run"));
    let entries = fixture.entries();
    assert_eq!(entries.len(), 3);
    let step = entries[1].steps.row_data(0).unwrap();
    assert_eq!(step.state, crate::ui::ChatStepState::Succeeded);
    assert_eq!(step.output, "working\ndone");
    assert_eq!(fixture.bridge().get_live_entry(), -1);
    assert!(matches!(
        fixture.saved().transcript.turns()[2],
        ChatTurn::Results(_)
    ));
}

#[test]
fn failed_runs_stay_open_and_start_errors_are_reported() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("COMMAND: git push");
    fixture.controller.send("Push");
    *fixture.runner.fail.lock().unwrap() = true;
    fixture.controller.run_step((1, 0), RunMode::Background);
    let step = fixture.entries()[1].steps.row_data(0).unwrap();
    assert_eq!(step.state, crate::ui::ChatStepState::Unknown);
    assert_eq!(step.output, "no shell");
    assert!(step.expanded);
    fixture.controller.toggle_output((1, 0));
    assert!(!fixture.entries()[1].steps.row_data(0).unwrap().expanded);
}

#[test]
fn destructive_steps_wait_for_confirmation() {
    let fixture = fixture();
    fixture.ready();
    fixture
        .agent
        .reply("COMMAND: git reset --hard\nCOMMAND: git status");
    fixture.controller.send("Reset");
    fixture.controller.run_step((1, 0), RunMode::Background);
    assert!(fixture.runner.ran.lock().unwrap().is_empty());
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Running);
    fixture.controller.cancel_confirm((1, 0));
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    fixture.controller.run_all(1);
    fixture.controller.run_anyway((1, 0));
    assert_eq!(
        *fixture.runner.ran.lock().unwrap(),
        ["git reset --hard", "git status"]
    );
}

#[test]
fn terminal_modes_go_to_the_terminal_and_copy_to_the_clipboard() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("COMMAND: git log\nCOMMAND: git commit");
    fixture.controller.send("Log");
    fixture.controller.run_step((1, 0), RunMode::Copy);
    assert_eq!(*fixture.clipboard.0.lock().unwrap(), ["git log"]);
    fixture.controller.copy_text("code".into());
    assert_eq!(fixture.clipboard.0.lock().unwrap().len(), 2);
    fixture.controller.run_step((1, 0), RunMode::Insert);
    assert_eq!(fixture.terminal_shown.get(), 1);
    assert_eq!(*fixture.launcher.writes.lock().unwrap(), b"git log");
    // At a prompt with integration, the run waits for the next prompt.
    *fixture.launcher.screen.lock().unwrap() = TerminalScreen {
        prompt: PromptState {
            prompts_shown: 1,
            ..PromptState::default()
        },
        ..TerminalScreen::default()
    };
    fixture.terminal.refresh();
    fixture.agent.reply("TEXT: Committed.");
    fixture.controller.run_step((1, 1), RunMode::Background);
    let step = fixture.entries()[1].steps.row_data(1).unwrap();
    assert_eq!(step.state, crate::ui::ChatStepState::InTerminal);
    *fixture.launcher.screen.lock().unwrap() = TerminalScreen {
        prompt: PromptState {
            prompts_shown: 2,
            last_exit_code: Some(0),
            ..PromptState::default()
        },
        ..TerminalScreen::default()
    };
    fixture.terminal.refresh();
    let step = fixture.entries()[1].steps.row_data(1).unwrap();
    assert_eq!(step.state, crate::ui::ChatStepState::Succeeded);
    assert_eq!(fixture.agent.prompts().len(), 2, "continued");
}

#[test]
fn access_requests_errors_and_new_chats() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("NEEDS_ACCESS: read the code");
    fixture.controller.send("Why?");
    assert_eq!(fixture.bridge().get_status(), SlintStatus::AccessNeeded);
    assert_eq!(fixture.bridge().get_status_detail(), "read the code");
    fixture.controller.deny_access();
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    fixture.controller.send("Why again?");
    fixture.agent.replies.lock().unwrap().clear();
    fixture.agent.reply("TEXT: Because.");
    fixture.controller.allow_access(true);
    assert_eq!(
        fixture.agent.asked.lock().unwrap().last().unwrap().1,
        ToolAccess::ReadOnlyGit
    );
    fixture.agent.replies.lock().unwrap().clear();
    fixture.controller.send("Fail now");
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Error);
    fixture.controller.dismiss_error();
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    fixture.controller.send("Fail again");
    fixture.agent.reply("TEXT: Recovered.");
    fixture.controller.retry();
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    fixture.controller.stop();
    fixture.controller.new_chat();
    assert!(fixture.entries().is_empty());
    assert!(
        !fixture.saved().transcript.is_empty(),
        "the old conversation stays in the history"
    );
}

#[test]
fn context_mentions_links_and_entry_points() {
    let fixture = fixture();
    fixture.ready();
    fixture.controller.draft_edited("explain @origin/ma");
    let mentions: Vec<_> = fixture.bridge().get_mentions().iter().collect();
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].kind, SlintChipKind::Branch);
    fixture.controller.mention_picked(0, "explain @origin/ma");
    assert_eq!(fixture.bridge().get_draft(), "explain ");
    assert_eq!(fixture.bridge().get_mentions().row_count(), 0);
    assert_eq!(fixture.bridge().get_chips().row_count(), 1);
    fixture.controller.mention_picked(5, "x");
    fixture.controller.draft_edited("no mention");
    assert_eq!(fixture.bridge().get_mentions().row_count(), 0);
    fixture.controller.remove_chip(0);
    assert_eq!(fixture.bridge().get_chips().row_count(), 0);

    fixture.harness.repository.mark_row(2, false);
    fixture.harness.repository.mark_row(4, true);
    assert_eq!(fixture.harness.repository.marked_count(), 3);
    let items = fixture.harness.repository.context_items(None);
    fixture.controller.add_context(items);
    assert_eq!(fixture.bridge().get_chips().row_count(), 3);
    assert_eq!(fixture.panel_shown.get(), 1);
    fixture.harness.repository.clear_marks();
    fixture.controller.add_context(Vec::new());

    fixture.agent.reply("TEXT: See 5d02e7a on main.");
    fixture.controller.ask_about(
        fixture.harness.repository.selected_context(),
        "Explain this commit",
    );
    assert_eq!(fixture.entries().len(), 2);
    fixture
        .controller
        .link_clicked("branch:fix/rebase-conflict");
    fixture.controller.link_clicked("commit:5d02e7a");
    assert_eq!(
        fixture.harness.repository.selected_commit().as_deref(),
        Some("5d02e7a")
    );
    fixture.controller.link_clicked("commit:0000000");
    fixture.controller.link_clicked("https://example.com");
    fixture.controller.focus();
    assert_eq!(fixture.panel_shown.get(), 3);
    fixture.controller.repository_changed();
}

#[test]
fn asking_about_one_history_row_pins_it_alone_and_sends_the_prompt() {
    let fixture = fixture();
    fixture.ready();
    fixture.harness.repository.mark_row(1, false);
    fixture.harness.repository.mark_row(3, false);
    fixture.agent.reply("TEXT: It fixes the rebase.");
    fixture.controller.ask_about(
        fixture.harness.repository.row_context(2),
        "Summarize this commit",
    );
    assert_eq!(fixture.panel_shown.get(), 1, "the panel opens");
    let entries = fixture.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].text, "Summarize this commit");
    assert_eq!(
        entries[0].context.row_count(),
        1,
        "only the row, not the marks"
    );
    assert_eq!(
        fixture.harness.repository.marked_count(),
        2,
        "the marks stay for a later add"
    );
    assert!(fixture.harness.repository.row_context(500).is_empty());
}

#[test]
fn conversations_are_kept_per_repository() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("Hi");
    let root = fixture.root();
    fixture.controller.set_repository(None);
    assert!(fixture.entries().is_empty());
    assert_eq!(
        fixture.bridge().get_availability(),
        SlintAvailability::NoRepository
    );
    fixture.controller.set_repository(Some(&root));
    fixture.controller.set_repository(Some(&root));
    assert_eq!(fixture.entries().len(), 2);
    fixture.controller.finish();
}

#[test]
fn the_app_starts_with_a_new_conversation_and_lists_saved_ones() {
    let fixture = fixture();
    let root = fixture.root();
    fixture.store.insert(&root, "old", "Earlier question", 10);
    fixture.ready();
    assert!(fixture.entries().is_empty(), "saved chats are not reopened");
    assert!(fixture.sessions().is_empty());
    assert!(!fixture.bridge().get_has_chat_sessions());

    fixture.controller.chats_opened();
    let sessions = fixture.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "old");
    assert_eq!(sessions[0].title, "Earlier question");
    assert!(!sessions[0].current);
    assert!(fixture.bridge().get_has_chat_sessions());

    fixture.controller.resume_chat("old");
    assert_eq!(fixture.entries().len(), 1);
    assert_eq!(fixture.entries()[0].text, "Earlier question");
    assert!(fixture.sessions()[0].current);

    // Continuing it saves into the same conversation.
    fixture.agent.reply("TEXT: Answer.");
    fixture.controller.send("Follow-up");
    let saved = fixture.store.list(&root).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].turns, 3);
    assert_eq!(saved[0].title, "Earlier question");
}

#[test]
fn new_chats_keep_the_old_ones_in_the_history() {
    let fixture = fixture();
    fixture.ready();
    let root = fixture.root();
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("First chat");
    assert!(fixture.sessions().is_empty(), "listed when the menu opens");
    fixture.controller.new_chat();
    assert!(fixture.entries().is_empty());
    assert_eq!(fixture.store.list(&root).unwrap().len(), 1);
    fixture.controller.new_chat();
    assert_eq!(
        fixture.store.list(&root).unwrap().len(),
        1,
        "empty chats are not kept"
    );
    fixture.controller.send("Second chat");
    fixture.controller.chats_opened();
    let sessions = fixture.sessions();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].title, "Second chat");
    assert!(sessions[0].current);
    assert_eq!(sessions[1].title, "First chat");

    fixture.controller.chats_search("first");
    assert_eq!(fixture.sessions().len(), 1);
    fixture.controller.chats_search("");
    assert_eq!(fixture.sessions().len(), 2);

    let first = sessions[1].id.to_string();
    fixture.controller.resume_chat(&first);
    assert_eq!(fixture.entries()[0].text, "First chat");
    // Resuming the one shown, an unknown, or an invalid id does nothing.
    fixture.controller.resume_chat(&first);
    fixture.controller.resume_chat("unknown");
    fixture.controller.resume_chat("../bad");
    assert_eq!(fixture.entries()[0].text, "First chat");
}

#[test]
fn chats_can_be_deleted_from_the_history() {
    let fixture = fixture();
    let root = fixture.root();
    fixture.store.insert(&root, "a", "Alpha", 10);
    fixture.store.insert(&root, "b", "Beta", 20);
    fixture.ready();
    fixture.controller.chats_opened();
    fixture.controller.resume_chat("a");
    fixture.controller.delete_chat("b");
    let sessions = fixture.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "a");
    assert_eq!(fixture.entries()[0].text, "Alpha", "still shown");

    fixture.controller.delete_chat("a");
    assert!(fixture.entries().is_empty(), "a new chat starts");
    assert!(fixture.sessions().is_empty());
    assert!(!fixture.bridge().get_has_chat_sessions());
    assert!(fixture.store.list(&root).unwrap().is_empty());
    fixture.controller.delete_chat("../bad");
}

#[test]
fn a_chat_deleted_elsewhere_is_dropped_when_resumed() {
    let fixture = fixture();
    let root = fixture.root();
    fixture.store.insert(&root, "gone", "Gone", 10);
    fixture.ready();
    fixture.controller.chats_opened();
    fixture.store.0.lock().unwrap().clear();
    fixture.controller.resume_chat("gone");
    assert!(fixture.entries().is_empty());
    assert!(fixture.sessions().is_empty());
}

#[test]
fn auto_run_lets_the_agent_work_until_it_is_done() {
    let fixture = fixture();
    fixture.ready();
    fixture.controller.set_auto_run(true);
    fixture.controller.set_auto_run(true);
    assert!(fixture.bridge().get_auto_run());
    fixture
        .agent
        .reply("TEXT: Checking.\nCOMMAND: git branch --merged");
    fixture
        .agent
        .reply("TEXT: Pruning.\nCOMMAND: git fetch --prune");
    fixture.agent.reply("TEXT: Done: pruned.");
    fixture.controller.send("Delete merged branches");
    assert_eq!(
        *fixture.runner.ran.lock().unwrap(),
        ["git branch --merged", "git fetch --prune"]
    );
    let prompts = fixture.agent.prompts();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[0].contains("Commands you propose are run automatically"));
    assert_eq!(fixture.bridge().get_status(), SlintStatus::Idle);
    assert_eq!(fixture.entries().last().unwrap().text, "Done: pruned.");
    fixture.controller.resume_auto();
    fixture.controller.set_auto_run(false);
    assert!(!fixture.bridge().get_auto_run());
}

/// Regression: opening the menu with chats in it panicked ("Recursion
/// detected", a binding loop in the row layout).
#[test]
fn the_chat_history_menu_opens_and_resumes_a_chat() {
    use i_slint_backend_testing::ElementHandle;

    let fixture = fixture();
    let root = fixture.root();
    fixture.store.insert(&root, "a", "Alpha", 10);
    fixture.store.insert(&root, "b", "Beta", 20);
    fixture.ready();
    let window = &fixture.harness.window;
    let bridge = fixture.bridge();
    let agent = Rc::clone(&fixture.controller);
    bridge.on_chats_opened(move || agent.chats_opened());
    let agent = Rc::clone(&fixture.controller);
    bridge.on_resume_chat(move |id| agent.resume_chat(&id));
    // The agent panel starts closed; open it as the user would.
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    // Let the inspector finish sliding in.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    slint::platform::update_timers_and_animations();

    ElementHandle::find_by_accessible_label(window, "Chat history")
        .next()
        .expect("chat history button")
        .invoke_accessible_default_action();
    assert_eq!(fixture.sessions().len(), 2);
    let years = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / (365 * 24 * 60 * 60);
    let row = ElementHandle::find_by_accessible_label(window, &format!("Alpha, {years} years ago"))
        .next()
        .expect("the Alpha row");
    row.invoke_accessible_default_action();
    assert_eq!(fixture.entries()[0].text, "Alpha");
    assert!(
        ElementHandle::find_by_accessible_label(window, &format!("Beta, {years} years ago"))
            .next()
            .is_none(),
        "the menu closed"
    );
}

#[test]
fn a_ribbon_circles_the_message_box_while_the_agent_works() {
    use i_slint_backend_testing::ElementHandle;

    let fixture = fixture();
    fixture.ready();
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let advance = |millis: u64| {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
        slint::platform::update_timers_and_animations();
    };
    advance(1000);
    let ribbon = || ElementHandle::find_by_element_id(window, "Composer::ribbon").next();
    assert!(ribbon().is_none(), "no ribbon while idle");

    let bridge = fixture.bridge();
    bridge.set_status(crate::ui::ChatStatus::Working);
    advance(100);
    let fading_in = ribbon().expect("the ribbon fades in").computed_opacity();
    assert!(
        fading_in > 0.05 && fading_in < 0.95,
        "mid-fade: {fading_in}"
    );
    advance(1000);
    let shown = ribbon().expect("the ribbon circles the box");
    assert!(shown.computed_opacity() > 0.99);
    let input = ElementHandle::find_by_accessible_label(window, "Message to the agent")
        .next()
        .expect("the message input");
    assert!(
        shown.size().width > input.size().width,
        "it follows the box border"
    );

    bridge.set_status(crate::ui::ChatStatus::Running);
    advance(1000);
    assert!(ribbon().is_some(), "kept while the agent's commands run");

    bridge.set_status(crate::ui::ChatStatus::Idle);
    advance(1000);
    assert!(ribbon().is_none(), "gone once the agent is done");
}

/// Regression: in a widened panel the Auto-run switch grew with the
/// header, sharing the spare room with the subtitle.
#[test]
fn the_auto_run_switch_keeps_its_width_in_a_wide_panel() {
    use i_slint_backend_testing::ElementHandle;

    let fixture = fixture();
    fixture.ready();
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(2400.0, 900.0));
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
        slint::platform::update_timers_and_animations();
    };
    settle();
    let switch_width = || {
        ElementHandle::find_by_accessible_label(window, "Run commands automatically")
            .next()
            .expect("the Auto-run switch")
            .size()
            .width
    };
    let before = switch_width();
    // Widen the panel to its maximum as the user would with the splitter.
    let splitter = ElementHandle::find_by_accessible_label(window, "Resize inspector")
        .next()
        .expect("the inspector splitter");
    for _ in 0..100 {
        splitter.invoke_accessible_increment_action();
    }
    settle();
    let after = switch_width();
    assert!((before - after).abs() < 0.5, "{before} vs {after}");
    assert!(after < 120.0, "fits its content: {after}");
}

#[test]
fn a_message_is_sent_again_and_the_draft_stays() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("hi");
    fixture.bridge().set_draft("unsent".into());

    fixture.controller.resend(1);
    assert_eq!(fixture.entries().len(), 2, "an answer is not resent");
    fixture.controller.resend(0);
    let entries = fixture.entries();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[2].kind, SlintEntryKind::User);
    assert_eq!(entries[2].text, "hi");
    assert_eq!(fixture.bridge().get_draft(), "unsent");
    assert_eq!(fixture.agent.prompts().len(), 2);

    fixture
        .controller
        .set_agent(None, TerminalAssistSettings::default());
    fixture.controller.resend(0);
    assert_eq!(fixture.agent.prompts().len(), 2, "no agent to ask");
}

#[test]
fn branching_starts_a_new_chat_and_keeps_the_original() {
    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("first");
    fixture.controller.send("second");
    let root = fixture.root();
    let original = fixture.store.list(&root).unwrap()[0].id.clone();

    fixture.controller.branch(1);
    assert_eq!(fixture.entries().len(), 4, "an answer is no branch point");
    fixture.controller.branch(2);
    assert_eq!(fixture.entries().len(), 2);
    assert_eq!(fixture.bridge().get_draft(), "second");
    assert_eq!(fixture.agent.prompts().len(), 2, "nothing is sent");
    assert_eq!(fixture.store.list(&root).unwrap().len(), 2);
    let turns = |id: &ChatSessionId| {
        let saved = fixture.store.load(&root, id).unwrap().unwrap();
        saved.transcript.turns().len()
    };
    assert_eq!(turns(&original), 4);

    fixture.controller.send("other");
    assert_eq!(fixture.saved().transcript.turns().len(), 4);
    assert_eq!(turns(&original), 4, "the original is not changed");

    // Nothing comes before the first message: an empty chat, not saved.
    fixture.controller.branch(0);
    assert!(fixture.entries().is_empty());
    assert_eq!(fixture.bridge().get_draft(), "first");
    assert_eq!(fixture.store.list(&root).unwrap().len(), 2);
}

#[test]
fn right_clicking_the_users_message_offers_copy_resend_and_branch() {
    use i_slint_backend_testing::ElementHandle;
    use slint::platform::{PointerEventButton, WindowEvent};

    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("hi\nthere");
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    slint::platform::update_timers_and_animations();

    let find = |label: &str| ElementHandle::find_by_accessible_label(window, label).next();
    let bubble = find("You: hi\nthere").expect("the user's message");
    let (origin, size) = (bubble.absolute_position(), bubble.size());
    let position =
        slint::LogicalPosition::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0);
    assert!(find("Resend").is_none(), "menu closed at first");
    let button = PointerEventButton::Right;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        window.window().dispatch_event(event);
    }
    for label in ["Copy", "Resend", "Branch"] {
        assert!(find(label).is_some(), "{label} is offered");
    }
}

/// Regression: a selection stopped at the end of a paragraph or list item.
#[test]
fn dragging_selects_across_the_lines_of_a_message() {
    use i_slint_backend_testing::ElementHandle;
    use slint::platform::{Key, PointerEventButton, WindowEvent};

    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply(
        "TEXT: Intro\n\n- one\n- two\n\nEnd\n```\nfn *a*() {\n    b\n}\n```\n\
         COMMAND: git push\nEXPLAIN: Pushes",
    );
    fixture.controller.send("hi\nthere");
    // The output shows on the card (a failed step's stays open).
    *fixture.runner.exit.lock().unwrap() = Some(1);
    fixture.agent.reply("TEXT: It failed.");
    fixture.agent.replies.lock().unwrap().pop_front();
    fixture.controller.run_step((1, 0), RunMode::Background);
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    slint::platform::update_timers_and_animations();

    // Copies with the keyboard, then pastes into the message box.
    let chord = |key: &str| {
        for event in [
            WindowEvent::KeyPressed {
                text: Key::Control.into(),
            },
            WindowEvent::KeyPressed { text: key.into() },
            WindowEvent::KeyReleased { text: key.into() },
            WindowEvent::KeyReleased {
                text: Key::Control.into(),
            },
        ] {
            window.window().dispatch_event(event);
        }
    };
    let button = PointerEventButton::Left;
    for (label, inset, expected) in [
        (
            "Intro\n\n• one\n• two\n\nEnd",
            1.0,
            "Intro\n\n• one\n• two\n\nEnd",
        ),
        ("You: hi\nthere", 12.0, "hi\nthere"),
        ("Code: fn *a*() {\n    b\n}", 9.0, "fn *a*() {\n    b\n}"),
        ("Output: working\ndone", 7.0, "working\ndone"),
    ] {
        let element = ElementHandle::find_by_accessible_label(window, label)
            .next()
            .expect("the message");
        let (origin, size) = (element.absolute_position(), element.size());
        let start = slint::LogicalPosition::new(origin.x + inset, origin.y + inset);
        let end = slint::LogicalPosition::new(
            origin.x + size.width - 1.0,
            origin.y + size.height - inset,
        );
        for event in [
            WindowEvent::PointerMoved { position: start },
            WindowEvent::PointerPressed {
                position: start,
                button,
            },
            WindowEvent::PointerMoved { position: end },
            WindowEvent::PointerReleased {
                position: end,
                button,
            },
        ] {
            window.window().dispatch_event(event);
        }
        chord("c");
        fixture.bridge().set_draft("".into());
        focus_composer(window);
        slint::platform::update_timers_and_animations();
        chord("v");
        assert_eq!(fixture.bridge().get_draft(), expected);
    }
}

#[test]
fn the_users_bubble_fits_short_messages_and_wraps_long_ones() {
    use i_slint_backend_testing::ElementHandle;

    let fixture = fixture();
    fixture.ready();
    fixture.agent.reply("TEXT: Hello.");
    let long = "several words ".repeat(20).trim_end().to_owned();
    fixture.controller.send("hi");
    fixture.controller.send(&long);
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    slint::platform::update_timers_and_animations();

    let size = |label: &str| {
        ElementHandle::find_by_accessible_label(window, label)
            .next()
            .expect("the bubble")
            .size()
    };
    let panel = size("Agent panel");
    let short = size("You: hi");
    let wrapped = size(&format!("You: {long}"));
    assert!(short.width < 80.0, "fits its text: {short:?}");
    assert!(
        wrapped.width > panel.width / 2.0 && wrapped.width < panel.width * 0.86,
        "{wrapped:?} in {panel:?}"
    );
    assert!(
        wrapped.height > short.height * 2.0,
        "every line shows: {wrapped:?} vs {short:?}"
    );
}

#[test]
fn up_and_down_browse_earlier_messages() {
    use slint::platform::{Key, WindowEvent};

    let fixture = fixture();
    fixture.ready();
    let bridge = fixture.bridge();
    let agent = Rc::clone(&fixture.controller);
    bridge.on_history_step(move |older, text, cursor| {
        agent.history_step(older, &text, usize::try_from(cursor).unwrap())
    });
    let agent = Rc::clone(&fixture.controller);
    bridge.on_mention_query(move |text| agent.draft_edited(&text));
    fixture.agent.reply("TEXT: Hello.");
    fixture.controller.send("first");
    fixture.controller.send("second\nline");
    let window = &fixture.harness.window;
    window.set_agent_open(true);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    slint::platform::update_timers_and_animations();
    focus_composer(window);
    slint::platform::update_timers_and_animations();

    let press = |text: slint::SharedString| {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        bridge.get_draft()
    };
    let up = || press(Key::UpArrow.into());
    let down = || press(Key::DownArrow.into());
    press("x".into());
    assert_eq!(up(), "second\nline");
    assert_eq!(up(), "first");
    assert_eq!(up(), "first", "the oldest");
    assert_eq!(down(), "second\nline");
    assert_eq!(down(), "x", "the text being written comes back");
    assert_eq!(down(), "x");

    // An edited message is the user's own text.
    up();
    up();
    assert_eq!(press("!".into()), "!first");
    assert_eq!(down(), "!first");

    // Messages of this run stay within reach in a new conversation, and
    // those of the conversation shown come first.
    fixture.controller.new_chat();
    fixture.controller.send("third");
    slint::platform::update_timers_and_animations();
    assert_eq!(up(), "third");
    assert_eq!(up(), "second\nline");
    assert_eq!(up(), "first");

    // Sending ends browsing.
    fixture.controller.send("first");
    assert_eq!(bridge.get_draft(), "");
    assert_eq!(down(), "");
    assert_eq!(up(), "first");
    assert_eq!(up(), "third");
}
