//! Terminal AI assist in the terminal controller: recognizing a request
//! typed at the prompt, asking the agent in the background, showing the
//! card and the prompt hint, and carrying out what the user chooses.
//!
//! Decisions are made by [`AssistFlow`](crate::terminal_assist::AssistFlow);
//! this module reads the screen, talks to the session and the worker, and
//! updates the window. Everything here runs on the UI thread.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use cherry_git_application::{AgentError, AssistRequest, CancellationToken};
use cherry_git_domain::{
    AiAgent, KeyModifiers, PromptPhase, TerminalAssistSettings, TerminalKey, TerminalRow,
    TerminalScreen, assist_request, encode_key, encode_paste, typed_input,
};

use super::{AssistAnchor, TerminalController};
use crate::bindings::{apply_assist_card, apply_assist_hint, apply_assist_row};
use crate::presenters::{assist_anchor, present_assist_card};
use crate::terminal_assist::{AssistEffect, AssistKey};
use crate::view_models::AssistHintView;

/// Describes the open repository for the agent (`None`: none is open).
pub(crate) type RepositoryDescriber = Box<dyn Fn() -> Option<String>>;

/// What decides whether assist is offered.
#[derive(Debug, Clone, Default)]
pub(super) struct AssistConfig {
    /// The agent chosen in the settings.
    pub(super) agent: Option<AiAgent>,
    /// Installed agents, once detection has finished.
    pub(super) installed: Option<BTreeSet<AiAgent>>,
    settings: TerminalAssistSettings,
}

/// Name of the operating system for the agent.
pub(crate) fn operating_system_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

impl TerminalController {
    /// The user's agent and assist preferences changed.
    pub(crate) fn set_assist_settings(
        &self,
        agent: Option<AiAgent>,
        settings: TerminalAssistSettings,
    ) {
        {
            let mut state = self.state.borrow_mut();
            state.assist_config.agent = agent;
            state.assist_config.settings = settings;
        }
        self.refresh_hint();
        self.show_agent_launcher();
    }

    /// Agent detection finished with `installed`.
    pub(crate) fn set_installed_agents(&self, installed: &BTreeSet<AiAgent>) {
        self.state.borrow_mut().assist_config.installed = Some(installed.clone());
        self.refresh_hint();
        self.show_agent_launcher();
    }

    /// Sets how the open repository is described to the agent.
    pub(crate) fn set_repository_describer(&self, describer: RepositoryDescriber) {
        *self.describe_repository.borrow_mut() = Some(describer);
    }

    /// Whether `#` requests are recognized: assist is on, the chosen agent
    /// is installed, and the shell supports integration.
    fn assist_available(&self) -> bool {
        let state = self.state.borrow();
        let config = &state.assist_config;
        // Agent tabs take every key themselves.
        state.shell.agent.is_none()
            && config.settings.enabled
            && self.shell_kind.supports_integration()
            && config.agent.is_some_and(|agent| {
                config
                    .installed
                    .as_ref()
                    .is_some_and(|installed| installed.contains(&agent))
            })
    }

    /// Handles `key` for assist. Returns whether it should still go to the
    /// shell. `modified`: Control or Alt is held.
    pub(super) fn assist_key(self: &Rc<Self>, key: &TerminalKey, modified: bool) -> bool {
        if self.state.borrow().shell.assist.is_active() {
            let assist_key = match key {
                TerminalKey::Enter if !modified => AssistKey::Enter,
                TerminalKey::Tab if !modified => AssistKey::Tab,
                TerminalKey::Escape => AssistKey::Escape,
                _ => AssistKey::Other,
            };
            let prompt = self.state.borrow().shell.prompt;
            let effects = self
                .state
                .borrow_mut()
                .shell
                .assist
                .key(assist_key, &prompt);
            let pass = effects.contains(&AssistEffect::PassKey);
            self.perform(effects);
            self.show_assist();
            if !pass {
                return false;
            }
        }
        !(*key == TerminalKey::Enter && !modified && self.start_assist_from_prompt())
    }

    /// Enter was pressed: when the typed line starts with the trigger,
    /// erases it and asks the agent. Returns whether it did.
    fn start_assist_from_prompt(self: &Rc<Self>) -> bool {
        if !self.assist_available() {
            return false;
        }
        let screen = match &self.state.borrow().shell.session {
            Some(session) => session.screen(),
            None => return false,
        };
        let (trigger, awaiting) = {
            let state = self.state.borrow();
            (
                state.assist_config.settings.trigger,
                state.shell.awaiting_prompt,
            )
        };
        // A command may still be running and reading this line.
        if awaiting.is_some_and(|prompts| screen.prompt.prompts_shown <= prompts) {
            return false;
        }
        let Some(typed) = typed_input(&screen) else {
            return false;
        };
        let Some(request) = assist_request(&typed, trigger).map(str::to_owned) else {
            return false;
        };
        self.erase_input(&typed);
        if request.is_empty() {
            return true;
        }
        let effects = self.state.borrow_mut().shell.assist.start(&request);
        self.perform(effects);
        self.show_assist();
        self.show_hint(AssistHintView::default());
        true
    }

    /// Erases the typed line the way any line editor understands: End,
    /// then one Backspace per character (no key bindings are needed).
    fn erase_input(&self, typed: &str) {
        let application_cursor = self.state.borrow().shell.modes.application_cursor;
        let plain = KeyModifiers::default();
        let mut bytes = encode_key(&TerminalKey::End, plain, application_cursor);
        for _ in typed.chars() {
            bytes.extend(encode_key(
                &TerminalKey::Backspace,
                plain,
                application_cursor,
            ));
        }
        self.send(&bytes);
    }

    /// Carries out `effects` (see [`AssistEffect`]).
    fn perform(self: &Rc<Self>, effects: Vec<AssistEffect>) {
        for effect in effects {
            match effect {
                AssistEffect::Ask {
                    request,
                    access_granted,
                    generation,
                } => self.ask(request, access_granted, generation),
                AssistEffect::Cancel => {
                    if let Some(cancel) = self.state.borrow_mut().shell.assist_cancel.take() {
                        cancel.cancel();
                    }
                }
                AssistEffect::Run(command) => {
                    let bracketed = self.state.borrow().shell.modes.bracketed_paste;
                    let mut bytes = encode_paste(&command, bracketed);
                    bytes.push(b'\r');
                    self.send(&bytes);
                    let mut state = self.state.borrow_mut();
                    state.shell.awaiting_prompt = Some(state.shell.prompt.prompts_shown);
                }
                AssistEffect::Insert(command) => {
                    let bracketed = self.state.borrow().shell.modes.bracketed_paste;
                    self.send(&encode_paste(&command, bracketed));
                }
                AssistEffect::Copy(text) => self.copy(text),
                AssistEffect::PassKey => {}
            }
        }
    }

    /// Asks the agent on the assist worker; the result is shown on the UI
    /// thread unless a newer request replaced it.
    fn ask(self: &Rc<Self>, request: String, access_granted: bool, generation: u64) {
        let screen = self
            .state
            .borrow()
            .shell
            .session
            .as_ref()
            .map(|session| session.screen())
            .unwrap_or_default();
        let repository_state = self
            .describe_repository
            .borrow()
            .as_ref()
            .and_then(|describe| describe());
        let (shell_id, agent, assist_request, cancel) = {
            let mut state = self.state.borrow_mut();
            let shell_id = state.shell.id;
            let agent = state.assist_config.agent;
            let assist_request = agent.map(|agent| AssistRequest {
                agent,
                request,
                shell: self.shell_kind,
                operating_system: operating_system_name().to_owned(),
                working_directory: state.repository.clone().unwrap_or_default(),
                repository_state,
                terminal_output: screen
                    .rows
                    .iter()
                    .map(TerminalRow::text)
                    .collect::<Vec<_>>()
                    .join("\n"),
                settings: state.assist_config.settings,
                access_granted,
                previous: state.shell.assist.previous().cloned(),
            });
            if let Some(previous) = state.shell.assist_cancel.take() {
                previous.cancel();
            }
            let cancel = CancellationToken::new();
            state.shell.assist_cancel = Some(cancel.clone());
            (shell_id, agent, assist_request, cancel)
        };
        let Some(assist_request) = assist_request else {
            tracing::warn!(?agent, "terminal assist without an agent");
            self.state
                .borrow_mut()
                .shell
                .assist
                .finished(generation, Err(AgentError::NotInstalled));
            self.show_assist();
            return;
        };
        let ask = self.services.ask_assist.clone();
        let result = self
            .assist_worker
            .run(move || ask.execute(&assist_request, &cancel));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await.unwrap_or_else(|| {
                tracing::error!("terminal assist request did not finish");
                Err(AgentError::Failed(String::new()))
            });
            if let Err(error) = &result {
                tracing::info!(%error, "terminal assist request ended without an answer");
            }
            // The tab may have been switched or closed meanwhile.
            let shown = {
                let mut state = this.state.borrow_mut();
                let active = state.shell.id == shell_id;
                state
                    .shell_mut(shell_id)
                    .is_some_and(|shell| shell.assist.finished(generation, result))
                    && active
            };
            if shown {
                this.show_assist();
                this.refresh_hint();
            }
        }));
    }

    /// Copies `text` to the clipboard (on the worker).
    fn copy(self: &Rc<Self>, text: String) {
        let clipboard = Arc::clone(&self.services.clipboard);
        let result = self.worker.run(move || clipboard.write_text(&text));
        (self.spawn)(Box::pin(async move {
            if let Some(Err(error)) = result.await {
                tracing::warn!(%error, "could not copy the suggested command");
            }
        }));
    }

    /// The card's Run button.
    pub(crate) fn assist_run(self: &Rc<Self>) {
        let prompt = self.state.borrow().shell.prompt;
        let effects = self.state.borrow_mut().shell.assist.run(&prompt);
        self.after_action(effects);
    }

    /// The card's Run anyway button (destructive steps).
    pub(crate) fn assist_run_anyway(self: &Rc<Self>) {
        let prompt = self.state.borrow().shell.prompt;
        let effects = self.state.borrow_mut().shell.assist.run_anyway(&prompt);
        self.after_action(effects);
    }

    /// The card's Insert button.
    pub(crate) fn assist_insert(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().shell.assist.insert();
        self.after_action(effects);
    }

    /// The card's Copy button.
    pub(crate) fn assist_copy(self: &Rc<Self>) {
        let effects = self.state.borrow().shell.assist.copy();
        self.after_action(effects);
    }

    /// The card's Dismiss / Cancel / Deny button.
    pub(crate) fn assist_dismiss(self: &Rc<Self>) {
        let effects = self.state.borrow_mut().shell.assist.dismiss();
        self.after_action(effects);
    }

    /// The card's Allow buttons.
    pub(crate) fn assist_allow(self: &Rc<Self>, for_session: bool) {
        let effects = self.state.borrow_mut().shell.assist.allow(for_session);
        self.after_action(effects);
    }

    fn after_action(self: &Rc<Self>, effects: Vec<AssistEffect>) {
        self.perform(effects);
        self.show_assist();
        self.refresh_hint();
    }

    /// A new screen snapshot: follows the prompt cycle (a running step may
    /// have finished) and updates the hint.
    pub(super) fn assist_screen_changed(&self, screen: &TerminalScreen) {
        let changed = {
            let mut state = self.state.borrow_mut();
            state.shell.prompt = screen.prompt;
            if state
                .shell
                .awaiting_prompt
                .is_some_and(|prompts| screen.prompt.prompts_shown > prompts)
            {
                state.shell.awaiting_prompt = None;
            }
            let prompt = state.shell.prompt;
            state.shell.assist.prompt_changed(&prompt)
        };
        if changed {
            self.show_assist();
        }
        let anchor = assist_anchor(screen, self.state.borrow().shell.assist_anchor);
        self.show_anchor(anchor);
        self.show_hint(self.hint_for(screen));
    }

    /// Places the assist box under the prompt line of `anchor`.
    fn show_anchor(&self, anchor: AssistAnchor) {
        let previous = std::mem::replace(&mut self.state.borrow_mut().shell.assist_anchor, anchor);
        if previous.view_row == anchor.view_row {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            apply_assist_row(&window, anchor.view_row);
        }
    }

    /// Shows the assist card, box position, and hint of the session now
    /// shown (another tab was picked).
    pub(super) fn show_shell_assist(&self) {
        self.show_assist();
        let anchor = self.state.borrow().shell.assist_anchor;
        if let Some(window) = self.window.upgrade() {
            apply_assist_row(&window, anchor.view_row);
        }
        let screen = self
            .state
            .borrow()
            .shell
            .session
            .as_ref()
            .map(|session| session.screen());
        match screen {
            Some(screen) => self.show_hint(self.hint_for(&screen)),
            None => self.show_hint(AssistHintView::default()),
        }
    }

    /// Forgets the assist session (a new shell started or the repository
    /// changed), cancelling a request in flight.
    pub(super) fn reset_assist(&self) {
        {
            let mut state = self.state.borrow_mut();
            // The only effect of a reset is cancelling.
            let _ = state.shell.assist.reset();
            if let Some(cancel) = state.shell.assist_cancel.take() {
                cancel.cancel();
            }
            state.shell.awaiting_prompt = None;
            state.shell.prompt = cherry_git_domain::PromptState::default();
        }
        self.show_assist();
        self.show_anchor(AssistAnchor::default());
        self.show_hint(AssistHintView::default());
    }

    fn refresh_hint(&self) {
        let screen = match &self.state.borrow().shell.session {
            Some(session) => session.screen(),
            None => return,
        };
        self.show_hint(self.hint_for(&screen));
    }

    /// The hint for `screen`: shown at an empty, idle prompt while assist
    /// is available and no card is open.
    fn hint_for(&self, screen: &TerminalScreen) -> AssistHintView {
        let available = self.assist_available();
        let state = self.state.borrow();
        let trigger = state.assist_config.settings.trigger.character().to_string();
        let at_empty_prompt = match (screen.prompt.phase, screen.cursor) {
            (PromptPhase::Input { start: Some(start) }, Some(cursor)) => {
                start == cursor && typed_input(screen).as_deref() == Some("")
            }
            _ => false,
        };
        match screen.cursor {
            Some(cursor)
                if available
                    && at_empty_prompt
                    && !state.shell.assist.is_active()
                    && state.shell.awaiting_prompt.is_none() =>
            {
                AssistHintView {
                    visible: true,
                    row: cursor.row,
                    column: cursor.column,
                    trigger,
                }
            }
            _ => AssistHintView {
                trigger,
                ..AssistHintView::default()
            },
        }
    }

    fn show_hint(&self, hint: AssistHintView) {
        if self.state.borrow().assist_hint == hint {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            apply_assist_hint(&window, &hint);
        }
        self.state.borrow_mut().assist_hint = hint;
    }

    fn show_assist(&self) {
        let card = {
            let state = self.state.borrow();
            present_assist_card(state.shell.assist.phase(), state.assist_config.agent)
        };
        if self.state.borrow().assist_card == card {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            apply_assist_card(&window, &card);
        }
        self.state.borrow_mut().assist_card = card;
    }
}
