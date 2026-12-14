//! Bottom panel (terminal and Git output) view models → the Slint
//! `TerminalBridge` global, and Slint values back to view-model types.

use std::rc::Rc;

use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};

use super::main_area::{model, slint_int};
use crate::ui::{
    AgentChoiceData, AgentKind as SlintAgentKind, AgentLaunchMode as SlintLaunchMode,
    AgentStopKind as SlintStopKind, AgentStopRowData, AgentTabState as SlintAgentState,
    AgentUnavailable as SlintUnavailable, AssistCardData, AssistCardKind as SlintCardKind,
    AssistError as SlintAssistError, AssistStepData, MainWindow, StepRisk as SlintStepRisk,
    TerminalBridge, TerminalColorData, TerminalColorKind as SlintColorKind, TerminalLineData,
    TerminalLineKind as SlintLineKind, TerminalMouseAction as SlintMouseAction,
    TerminalMouseButton as SlintMouseButton, TerminalRowData, TerminalRunData, TerminalSessionData,
    TerminalStatus as SlintStatus, TerminalTab as SlintTab,
};
use crate::view_models::{
    AgentLaunchModeView, AgentLauncherView, AgentStopKindView, AgentStopView, AgentTabStateView,
    AgentUnavailableView, AssistCardKind, AssistCardView, AssistErrorView, AssistHintView,
    AssistStepView, PointerAction, SessionTabView, StepRiskView, TerminalColorView, TerminalLine,
    TerminalLineKind, TerminalRowView, TerminalRunView, TerminalScreenViewModel,
    TerminalStatusView, TerminalTabView,
};
use cherry_git_domain::MouseButton;

/// Shows `screen`, replacing `previous` (what is currently shown). Rows
/// that did not change keep their views. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_terminal_screen(
    window: &MainWindow,
    screen: &TerminalScreenViewModel,
    previous: &TerminalScreenViewModel,
) {
    let bridge = window.global::<TerminalBridge>();
    let current = bridge.get_rows();
    let in_place = current
        .as_any()
        .downcast_ref::<VecModel<TerminalRowData>>()
        .filter(|rows| rows.row_count() == screen.rows.len());
    match in_place {
        Some(rows) => {
            for (index, row) in screen.rows.iter().enumerate() {
                if previous.rows.get(index) != Some(row) {
                    rows.set_row_data(index, row_data(row));
                }
            }
        }
        None => bridge.set_rows(ModelRc::from(Rc::new(VecModel::from(
            screen.rows.iter().map(row_data).collect::<Vec<_>>(),
        )))),
    }
    match &screen.cursor {
        Some(cursor) => {
            bridge.set_cursor_row(i32::from(cursor.row));
            bridge.set_cursor_column(i32::from(cursor.column));
            bridge.set_cursor_text(cursor.text.as_str().into());
            bridge.set_cursor_visible(true);
        }
        None => bridge.set_cursor_visible(false),
    }
    bridge.set_scrolled_back(screen.scrolled_back);
    bridge.set_scrollback_offset(slint_int(screen.scrollback_offset));
    bridge.set_history_rows(slint_int(screen.history_rows));
    bridge.set_has_selection(screen.has_selection);
}

/// The terminal pointer action for a Slint mouse `action` with `button`,
/// or `None` for buttons terminal programs are not told about.
pub(crate) fn pointer_action_from_slint(
    action: SlintMouseAction,
    button: SlintMouseButton,
) -> Option<PointerAction> {
    let button = match button {
        SlintMouseButton::Left => Some(MouseButton::Left),
        SlintMouseButton::Middle => Some(MouseButton::Middle),
        SlintMouseButton::Right => Some(MouseButton::Right),
        SlintMouseButton::None => None,
    };
    match action {
        SlintMouseAction::Press => button.map(PointerAction::Press),
        SlintMouseAction::Release => button.map(PointerAction::Release),
        SlintMouseAction::Motion => Some(PointerAction::Move),
        SlintMouseAction::Cancel => Some(PointerAction::Cancel),
    }
}

/// Shows the session state. Must be called on the Slint event loop thread.
pub(crate) fn apply_terminal_status(window: &MainWindow, status: &TerminalStatusView) {
    let bridge = window.global::<TerminalBridge>();
    let (slint_status, exit_code, detail) = match status {
        TerminalStatusView::Idle => (SlintStatus::Idle, 0, ""),
        TerminalStatusView::Starting => (SlintStatus::Starting, 0, ""),
        TerminalStatusView::Running => (SlintStatus::Running, 0, ""),
        TerminalStatusView::Exited(code) => (SlintStatus::Exited, slint_int(*code), ""),
        TerminalStatusView::Failed(detail) => (SlintStatus::Failed, 0, detail.as_str()),
    };
    bridge.set_status(slint_status);
    bridge.set_exit_code(exit_code);
    bridge.set_error_detail(detail.into());
}

/// Shows the session tab label parts.
pub(crate) fn apply_terminal_header(window: &MainWindow, shell: &str, repo_name: &str) {
    let bridge = window.global::<TerminalBridge>();
    bridge.set_shell(shell.into());
    bridge.set_repo_name(repo_name.into());
}

/// Shows the terminal session tabs (in tab order) and the index of the
/// one shown. Rows are updated in place, so existing tabs (and their
/// animations) are not rebuilt.
pub(crate) fn apply_terminal_sessions(window: &MainWindow, tabs: &[SessionTabView], active: usize) {
    let bridge = window.global::<TerminalBridge>();
    let rows: Vec<TerminalSessionData> = tabs.iter().map(session_data).collect();
    update_rows(&bridge.get_sessions(), rows, |rows| {
        bridge.set_sessions(rows)
    });
    bridge.set_active_session(i32::try_from(active).unwrap_or(i32::MAX));
}

/// Replaces the rows of `current` with `rows` in place when it is a
/// `VecModel` (else sets a new model with `set`).
fn update_rows<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
    set: impl FnOnce(ModelRc<T>),
) {
    match current.as_any().downcast_ref::<VecModel<T>>() {
        Some(model) => {
            while model.row_count() > rows.len() {
                model.remove(model.row_count() - 1);
            }
            for (index, row) in rows.into_iter().enumerate() {
                if index < model.row_count() {
                    if model.row_data(index).as_ref() != Some(&row) {
                        model.set_row_data(index, row);
                    }
                } else {
                    model.push(row);
                }
            }
        }
        None => set(ModelRc::from(Rc::new(VecModel::from(rows)))),
    }
}

fn session_data(tab: &SessionTabView) -> TerminalSessionData {
    TerminalSessionData {
        number: i32::try_from(tab.number).unwrap_or(i32::MAX),
        agent: tab.agent.as_str().into(),
        place: tab.place.as_str().into(),
        state: agent_state_data(tab.state),
        unread: tab.unread,
    }
}

/// The Slint value for an agent tab state.
pub(crate) fn agent_state_data(state: AgentTabStateView) -> SlintAgentState {
    match state {
        AgentTabStateView::None => SlintAgentState::None,
        AgentTabStateView::Starting => SlintAgentState::Starting,
        AgentTabStateView::Idle => SlintAgentState::Idle,
        AgentTabStateView::Working => SlintAgentState::Working,
        AgentTabStateView::Attention => SlintAgentState::Attention,
        AgentTabStateView::Done => SlintAgentState::Done,
        AgentTabStateView::Exited => SlintAgentState::Exited,
    }
}

/// Shows the Agent button and its menu.
pub(crate) fn apply_agent_launcher(window: &MainWindow, launcher: &AgentLauncherView) {
    let bridge = window.global::<TerminalBridge>();
    let choices: Vec<AgentChoiceData> = launcher
        .choices
        .iter()
        .map(|choice| AgentChoiceData {
            kind: agent_kind(choice.agent),
            name: choice.name.as_str().into(),
            is_default: choice.is_default,
            can_resume: choice.can_resume,
        })
        .collect();
    update_rows(&bridge.get_agent_choices(), choices, |rows| {
        bridge.set_agent_choices(rows);
    });
    bridge.set_agent_default(launcher.default.map_or(-1, slint_int));
    bridge.set_agent_unavailable(match launcher.unavailable {
        AgentUnavailableView::None => SlintUnavailable::None,
        AgentUnavailableView::NoRepository => SlintUnavailable::NoRepository,
        AgentUnavailableView::NoAgents => SlintUnavailable::NoAgents,
    });
}

/// Shows or hides the confirmation before agents are stopped.
pub(crate) fn apply_agent_stop(window: &MainWindow, stop: &AgentStopView) {
    let bridge = window.global::<TerminalBridge>();
    if stop.open {
        bridge.set_stop_kind(match stop.kind {
            AgentStopKindView::CloseTab => SlintStopKind::CloseTab,
            AgentStopKindView::SwitchRepository => SlintStopKind::SwitchRepository,
            AgentStopKindView::Quit => SlintStopKind::Quit,
        });
        bridge.set_stop_agents(model(&stop.agents, |row| AgentStopRowData {
            name: row.name.as_str().into(),
            place: row.place.as_str().into(),
            state: agent_state_data(row.state),
        }));
    }
    bridge.set_stop_open(stop.open);
}

/// The Slint value naming `agent` (for its logo).
pub(crate) fn agent_kind(agent: cherry_git_domain::AiAgent) -> SlintAgentKind {
    use cherry_git_domain::AiAgent;
    match agent {
        AiAgent::Claude => SlintAgentKind::Claude,
        AiAgent::Codex => SlintAgentKind::Codex,
        AiAgent::Gemini => SlintAgentKind::Gemini,
        AiAgent::Copilot => SlintAgentKind::Copilot,
        AiAgent::OpenCode => SlintAgentKind::Opencode,
        AiAgent::Qwen => SlintAgentKind::Qwen,
        AiAgent::Amp => SlintAgentKind::Amp,
        AiAgent::Crush => SlintAgentKind::Crush,
        AiAgent::Hermes => SlintAgentKind::Hermes,
        AiAgent::Kimi => SlintAgentKind::Kimi,
        AiAgent::Cline => SlintAgentKind::Cline,
    }
}

/// Shows how many agents (in every repository) are working and waiting
/// for the user in the status bar.
pub(crate) fn apply_agent_counts(window: &MainWindow, working: usize, attention: usize) {
    let bridge = window.global::<TerminalBridge>();
    bridge.set_agents_working(i32::try_from(working).unwrap_or(i32::MAX));
    bridge.set_agents_attention(i32::try_from(attention).unwrap_or(i32::MAX));
}

/// The agent launch mode for a Slint value.
pub(crate) fn agent_launch_mode_from_slint(mode: SlintLaunchMode) -> AgentLaunchModeView {
    match mode {
        SlintLaunchMode::NewSession => AgentLaunchModeView::NewSession,
        SlintLaunchMode::Resume => AgentLaunchModeView::Resume,
        SlintLaunchMode::Worktree => AgentLaunchModeView::Worktree,
    }
}

/// Selects the panel tab.
pub(crate) fn apply_terminal_tab(window: &MainWindow, tab: TerminalTabView) {
    window.global::<TerminalBridge>().set_active_tab(match tab {
        TerminalTabView::Shell => SlintTab::Shell,
        TerminalTabView::GitOutput => SlintTab::GitOutput,
    });
}

/// Lets the terminal take focus when it next appears.
pub(crate) fn apply_terminal_autofocus(window: &MainWindow) {
    window.global::<TerminalBridge>().set_autofocus(true);
}

/// Shows the Git output lines.
pub(crate) fn apply_git_output(window: &MainWindow, lines: &[TerminalLine]) {
    window
        .global::<TerminalBridge>()
        .set_git_lines(model(lines, line_data));
}

/// Shows the terminal AI assist card. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_assist_card(window: &MainWindow, card: &AssistCardView) {
    window
        .global::<TerminalBridge>()
        .set_assist(AssistCardData {
            kind: match card.kind {
                AssistCardKind::Hidden => SlintCardKind::Hidden,
                AssistCardKind::Thinking => SlintCardKind::Thinking,
                AssistCardKind::NeedsAccess => SlintCardKind::NeedsAccess,
                AssistCardKind::Step => SlintCardKind::Step,
                AssistCardKind::StepRunning => SlintCardKind::StepRunning,
                AssistCardKind::StepFailed => SlintCardKind::StepFailed,
                AssistCardKind::Info => SlintCardKind::Info,
                AssistCardKind::Error => SlintCardKind::Error,
            },
            agent_name: card.agent_name.as_str().into(),
            request: card.request.as_str().into(),
            message: card.message.as_str().into(),
            error: match card.error {
                AssistErrorView::None => SlintAssistError::None,
                AssistErrorView::NotInstalled => SlintAssistError::NotInstalled,
                AssistErrorView::TimedOut => SlintAssistError::TimedOut,
                AssistErrorView::Failed => SlintAssistError::Failed,
                AssistErrorView::NoAnswer => SlintAssistError::NoAnswer,
                AssistErrorView::AccessDisabled => SlintAssistError::AccessDisabled,
                AssistErrorView::AccessUnsupported => SlintAssistError::AccessUnsupported,
            },
            steps: model(&card.steps, step_data),
            current_step: slint_int(card.current_step),
            confirm_destructive: card.confirm_destructive,
            exit_code: card.exit_code,
        });
}

/// Shows or hides the prompt hint. Must be called on the Slint event loop
/// thread.
pub(crate) fn apply_assist_hint(window: &MainWindow, hint: &AssistHintView) {
    let bridge = window.global::<TerminalBridge>();
    if hint.visible {
        bridge.set_assist_hint_row(i32::from(hint.row));
        bridge.set_assist_hint_column(i32::from(hint.column));
        bridge.set_assist_trigger(hint.trigger.as_str().into());
    }
    bridge.set_assist_hint_visible(hint.visible);
}

/// Puts the assist box under view row `row` (`None`: the prompt line is
/// not in view).
pub(crate) fn apply_assist_row(window: &MainWindow, row: Option<u16>) {
    window
        .global::<TerminalBridge>()
        .set_assist_row(row.map_or(-1, i32::from));
}

fn step_data(step: &AssistStepView) -> AssistStepData {
    AssistStepData {
        command: step.command.as_str().into(),
        explanation: step.explanation.as_str().into(),
        risk: step_risk_data(step.risk),
    }
}

/// The Slint value for a step's risk.
pub(crate) fn step_risk_data(risk: StepRiskView) -> SlintStepRisk {
    match risk {
        StepRiskView::None => SlintStepRisk::None,
        StepRiskView::DeletesFiles => SlintStepRisk::DeletesFiles,
        StepRiskView::DiscardsChanges => SlintStepRisk::DiscardsChanges,
        StepRiskView::ForcePush => SlintStepRisk::ForcePush,
        StepRiskView::DeletesReferences => SlintStepRisk::DeletesReferences,
        StepRiskView::System => SlintStepRisk::System,
    }
}

/// The panel tab for a Slint tab value.
pub(crate) fn terminal_tab_from_slint(tab: SlintTab) -> TerminalTabView {
    match tab {
        SlintTab::Shell => TerminalTabView::Shell,
        SlintTab::GitOutput => TerminalTabView::GitOutput,
    }
}

fn row_data(row: &TerminalRowView) -> TerminalRowData {
    let (selection_start, selection_end) = row.selected.unwrap_or_default();
    TerminalRowData {
        runs: model(&row.runs, run_data),
        selection_start: i32::from(selection_start),
        selection_end: i32::from(selection_end),
    }
}

fn run_data(run: &TerminalRunView) -> TerminalRunData {
    TerminalRunData {
        column: i32::from(run.column),
        width: i32::from(run.width),
        text: run.text.as_str().into(),
        foreground: color_data(run.foreground),
        background: color_data(run.background),
        has_background: run.has_background(),
        bold: run.bold,
        italic: run.italic,
        underline: run.underline,
        dim: run.dim,
        shape: run.glyph.map(|glyph| glyph.path).unwrap_or_default().into(),
        shape_stroked: run.glyph.is_some_and(|glyph| glyph.stroked),
        shape_opacity: run
            .glyph
            .map_or(1.0, |glyph| f32::from(glyph.opacity_percent) / 100.0),
    }
}

fn color_data(color: TerminalColorView) -> TerminalColorData {
    let (kind, index, rgb) = match color {
        TerminalColorView::DefaultForeground => {
            (SlintColorKind::DefaultForeground, 0, Color::default())
        }
        TerminalColorView::DefaultBackground => {
            (SlintColorKind::DefaultBackground, 0, Color::default())
        }
        TerminalColorView::Ansi(index) => {
            (SlintColorKind::Ansi, i32::from(index), Color::default())
        }
        TerminalColorView::Rgb(red, green, blue) => {
            (SlintColorKind::Rgb, 0, Color::from_rgb_u8(red, green, blue))
        }
    };
    TerminalColorData { kind, index, rgb }
}

fn line_data(line: &TerminalLine) -> TerminalLineData {
    TerminalLineData {
        kind: match line.kind {
            TerminalLineKind::Command => SlintLineKind::Command,
            TerminalLineKind::Output => SlintLineKind::Output,
            TerminalLineKind::Success => SlintLineKind::Success,
            TerminalLineKind::Error => SlintLineKind::Error,
        },
        text: line.text.as_str().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::TerminalCursorView;

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    fn run(text: &str, foreground: TerminalColorView) -> TerminalRunView {
        TerminalRunView {
            column: 1,
            width: 2,
            text: text.into(),
            foreground,
            background: TerminalColorView::DefaultBackground,
            bold: true,
            italic: false,
            underline: true,
            dim: false,
            glyph: None,
        }
    }

    fn screen(texts: &[&str]) -> TerminalScreenViewModel {
        TerminalScreenViewModel {
            rows: texts
                .iter()
                .map(|text| TerminalRowView {
                    runs: vec![run(text, TerminalColorView::DefaultForeground)],
                    selected: None,
                })
                .collect(),
            cursor: Some(TerminalCursorView {
                row: 1,
                column: 3,
                text: "x".into(),
            }),
            scrolled_back: true,
            scrollback_offset: 4,
            history_rows: 30,
            has_selection: true,
        }
    }

    fn row_texts(window: &MainWindow) -> Vec<String> {
        window
            .global::<TerminalBridge>()
            .get_rows()
            .iter()
            .map(|row| row.runs.row_data(0).unwrap().text.to_string())
            .collect()
    }

    #[test]
    fn screen_rows_are_updated_in_place_when_the_size_is_unchanged() {
        let window = window();
        let first = screen(&["a", "b"]);
        apply_terminal_screen(&window, &first, &TerminalScreenViewModel::default());
        let bridge = window.global::<TerminalBridge>();
        let model = bridge.get_rows();
        assert_eq!(row_texts(&window), ["a", "b"]);
        assert!(bridge.get_cursor_visible());
        assert_eq!(bridge.get_cursor_row(), 1);
        assert_eq!(bridge.get_cursor_column(), 3);
        assert_eq!(bridge.get_cursor_text(), "x");
        assert!(bridge.get_scrolled_back());
        assert_eq!(bridge.get_scrollback_offset(), 4);
        assert_eq!(bridge.get_history_rows(), 30);
        assert!(bridge.get_has_selection());

        let mut second = screen(&["a", "c"]);
        second.cursor = None;
        apply_terminal_screen(&window, &second, &first);
        assert_eq!(bridge.get_rows(), model, "same model kept");
        assert_eq!(row_texts(&window), ["a", "c"]);
        assert!(!bridge.get_cursor_visible());

        apply_terminal_screen(&window, &screen(&["d"]), &second);
        assert_ne!(bridge.get_rows(), model, "row count changed: new model");
        assert_eq!(row_texts(&window), ["d"]);
    }

    #[test]
    fn selected_columns_reach_the_row_data() {
        let mut row = TerminalRowView::default();
        assert_eq!(
            (row_data(&row).selection_start, row_data(&row).selection_end),
            (0, 0)
        );
        row.selected = Some((3, 9));
        let data = row_data(&row);
        assert_eq!((data.selection_start, data.selection_end), (3, 9));
    }

    #[test]
    fn drawn_characters_carry_their_shape() {
        let mut shade = run("▒", TerminalColorView::DefaultForeground);
        shade.glyph = crate::presenters::cell_glyphs::cell_glyph("▒");
        let data = run_data(&shade);
        assert_eq!(data.shape.as_str(), "M0 0H8V8H0Z");
        assert!(!data.shape_stroked);
        assert!((data.shape_opacity - 0.5).abs() < f32::EPSILON);
        let mut thin = run("\u{E0B1}", TerminalColorView::DefaultForeground);
        thin.glyph = crate::presenters::cell_glyphs::cell_glyph("\u{E0B1}");
        assert!(run_data(&thin).shape_stroked);
    }

    #[test]
    fn runs_map_colors_and_attributes() {
        let data = run_data(&run("ab", TerminalColorView::Ansi(9)));
        assert_eq!((data.column, data.width, data.text.as_str()), (1, 2, "ab"));
        assert_eq!(data.foreground.kind, SlintColorKind::Ansi);
        assert_eq!(data.foreground.index, 9);
        assert_eq!(data.background.kind, SlintColorKind::DefaultBackground);
        assert!(!data.has_background && data.bold && data.underline);
        assert_eq!(data.shape.as_str(), "");
        assert!((data.shape_opacity - 1.0).abs() < f32::EPSILON);
        let rgb = color_data(TerminalColorView::Rgb(1, 2, 3));
        assert_eq!(rgb.kind, SlintColorKind::Rgb);
        assert_eq!(rgb.rgb, Color::from_rgb_u8(1, 2, 3));
        assert_eq!(
            color_data(TerminalColorView::DefaultForeground).kind,
            SlintColorKind::DefaultForeground
        );
    }

    #[test]
    fn status_header_tab_and_git_output_are_applied() {
        let window = window();
        let bridge = window.global::<TerminalBridge>();
        apply_terminal_status(&window, &TerminalStatusView::Exited(3));
        assert_eq!(bridge.get_status(), SlintStatus::Exited);
        assert_eq!(bridge.get_exit_code(), 3);
        apply_terminal_status(&window, &TerminalStatusView::Failed("no pty".into()));
        assert_eq!(bridge.get_status(), SlintStatus::Failed);
        assert_eq!(bridge.get_error_detail(), "no pty");
        for (status, expected) in [
            (TerminalStatusView::Idle, SlintStatus::Idle),
            (TerminalStatusView::Starting, SlintStatus::Starting),
            (TerminalStatusView::Running, SlintStatus::Running),
        ] {
            apply_terminal_status(&window, &status);
            assert_eq!(bridge.get_status(), expected);
            assert_eq!(bridge.get_error_detail(), "");
        }

        apply_terminal_header(&window, "zsh", "orbit-api");
        assert_eq!(bridge.get_shell(), "zsh");
        assert_eq!(bridge.get_repo_name(), "orbit-api");

        apply_terminal_tab(&window, TerminalTabView::GitOutput);
        assert_eq!(bridge.get_active_tab(), SlintTab::GitOutput);
        apply_terminal_tab(&window, TerminalTabView::Shell);
        assert_eq!(bridge.get_active_tab(), SlintTab::Shell);
        assert_eq!(
            terminal_tab_from_slint(SlintTab::GitOutput),
            TerminalTabView::GitOutput
        );
        assert_eq!(
            terminal_tab_from_slint(SlintTab::Shell),
            TerminalTabView::Shell
        );

        assert!(!bridge.get_autofocus());
        apply_terminal_autofocus(&window);
        assert!(bridge.get_autofocus());

        let kinds = [
            TerminalLineKind::Command,
            TerminalLineKind::Output,
            TerminalLineKind::Success,
            TerminalLineKind::Error,
        ];
        let lines: Vec<_> = kinds
            .iter()
            .map(|&kind| TerminalLine {
                kind,
                text: "x".into(),
            })
            .collect();
        apply_git_output(&window, &lines);
        let shown: Vec<_> = bridge
            .get_git_lines()
            .iter()
            .map(|line| line.kind)
            .collect();
        assert_eq!(
            shown,
            [
                SlintLineKind::Command,
                SlintLineKind::Output,
                SlintLineKind::Success,
                SlintLineKind::Error
            ]
        );
    }

    #[test]
    fn pointer_actions_map_from_slint() {
        use SlintMouseAction as Action;
        use SlintMouseButton as Button;
        let map = pointer_action_from_slint;
        assert_eq!(
            map(Action::Press, Button::Left),
            Some(PointerAction::Press(MouseButton::Left))
        );
        assert_eq!(
            map(Action::Release, Button::Right),
            Some(PointerAction::Release(MouseButton::Right))
        );
        assert_eq!(
            map(Action::Press, Button::Middle),
            Some(PointerAction::Press(MouseButton::Middle))
        );
        assert_eq!(map(Action::Press, Button::None), None);
        assert_eq!(map(Action::Release, Button::None), None);
        assert_eq!(map(Action::Motion, Button::None), Some(PointerAction::Move));
        assert_eq!(
            map(Action::Cancel, Button::Left),
            Some(PointerAction::Cancel)
        );
    }
}
