//! Terminal AI assist state → [`AssistCardView`].

use cherry_git_domain::{AiAgent, CommandRisk, DestructiveReason, SuggestedStep, TerminalScreen};

use crate::terminal_assist::{AssistErrorKind, AssistPhase, StepStage};
use crate::view_models::{
    AssistCardKind, AssistCardView, AssistErrorView, AssistStepView, StepRiskView,
};

/// Product name of `agent` (shown untranslated).
#[must_use]
pub fn agent_display_name(agent: AiAgent) -> &'static str {
    match agent {
        AiAgent::Claude => "Claude",
        AiAgent::Codex => "Codex",
        AiAgent::Gemini => "Gemini",
        AiAgent::Copilot => "Copilot",
        AiAgent::OpenCode => "OpenCode",
        AiAgent::Qwen => "Qwen",
        AiAgent::Amp => "Amp",
        AiAgent::Crush => "Crush",
        AiAgent::Hermes => "Hermes",
        AiAgent::Kimi => "Kimi",
        AiAgent::Cline => "Cline",
    }
}

/// The card for `phase`, asked of `agent`.
pub(crate) fn present_assist_card(phase: &AssistPhase, agent: Option<AiAgent>) -> AssistCardView {
    let agent_name = agent.map(agent_display_name).unwrap_or_default().to_owned();
    let card = |kind, request: &str| AssistCardView {
        kind,
        agent_name: agent_name.clone(),
        request: request.to_owned(),
        ..AssistCardView::default()
    };
    match phase {
        AssistPhase::Idle => AssistCardView::default(),
        AssistPhase::Thinking { request } => card(AssistCardKind::Thinking, request),
        AssistPhase::NeedsAccess { request, reason } => AssistCardView {
            message: reason.clone(),
            ..card(AssistCardKind::NeedsAccess, request)
        },
        AssistPhase::Info { request, text } => AssistCardView {
            message: text.clone(),
            ..card(AssistCardKind::Info, request)
        },
        AssistPhase::Error { request, kind } => {
            let (error, message) = match kind {
                AssistErrorKind::NotInstalled => (AssistErrorView::NotInstalled, String::new()),
                AssistErrorKind::TimedOut => (AssistErrorView::TimedOut, String::new()),
                AssistErrorKind::Failed(detail) => (AssistErrorView::Failed, detail.clone()),
                AssistErrorKind::NoAnswer => (AssistErrorView::NoAnswer, String::new()),
                AssistErrorKind::AccessDisabled => (AssistErrorView::AccessDisabled, String::new()),
                AssistErrorKind::AccessUnsupported => {
                    (AssistErrorView::AccessUnsupported, String::new())
                }
            };
            AssistCardView {
                error,
                message,
                ..card(AssistCardKind::Error, request)
            }
        }
        AssistPhase::Steps {
            request,
            steps,
            current,
            stage,
        } => {
            let (kind, confirm_destructive, exit_code) = match stage {
                StepStage::Ready => (AssistCardKind::Step, false, 0),
                StepStage::ConfirmDestructive => (AssistCardKind::Step, true, 0),
                StepStage::Running { .. } => (AssistCardKind::StepRunning, false, 0),
                StepStage::Failed(code) => (AssistCardKind::StepFailed, false, *code),
            };
            AssistCardView {
                steps: steps.iter().map(step_view).collect(),
                current_step: *current,
                confirm_destructive,
                exit_code,
                ..card(kind, request)
            }
        }
    }
}

/// Where the assist box goes: under the prompt line, like terminal output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AssistAnchor {
    /// Row of the prompt line on the live screen, remembered while the
    /// cursor is hidden (a command is running) or scrolled out of view.
    pub live_row: Option<u16>,
    /// Row of the prompt line in the view, or `None` when it is not visible
    /// (scrolled out of view, or a full-screen program is running).
    pub view_row: Option<u16>,
}

/// The anchor for `screen`, given the `previous` one.
pub(crate) fn assist_anchor(screen: &TerminalScreen, previous: AssistAnchor) -> AssistAnchor {
    let live_row = match screen.cursor {
        Some(cursor) if screen.scrollback_offset == 0 => Some(cursor.row),
        _ => previous.live_row,
    };
    let view_row = live_row
        .filter(|_| !screen.alternate_screen)
        .and_then(|row| {
            let row = usize::from(row).checked_add(screen.scrollback_offset)?;
            (row < screen.rows.len())
                .then(|| u16::try_from(row).ok())
                .flatten()
        });
    AssistAnchor { live_row, view_row }
}

fn step_view(step: &SuggestedStep) -> AssistStepView {
    AssistStepView {
        command: step.command.clone(),
        explanation: step.explanation.clone(),
        risk: risk_view(step.risk),
    }
}

/// How the risk of a suggested command is shown.
pub(crate) fn risk_view(risk: CommandRisk) -> StepRiskView {
    match risk {
        CommandRisk::Normal => StepRiskView::None,
        CommandRisk::Destructive(DestructiveReason::DeletesFiles) => StepRiskView::DeletesFiles,
        CommandRisk::Destructive(DestructiveReason::DiscardsChanges) => {
            StepRiskView::DiscardsChanges
        }
        CommandRisk::Destructive(DestructiveReason::ForcePush) => StepRiskView::ForcePush,
        CommandRisk::Destructive(DestructiveReason::DeletesReferences) => {
            StepRiskView::DeletesReferences
        }
        CommandRisk::Destructive(DestructiveReason::System) => StepRiskView::System,
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::classify_risk;

    use super::*;

    fn step(command: &str) -> SuggestedStep {
        SuggestedStep {
            command: command.into(),
            explanation: format!("explain {command}"),
            risk: classify_risk(command),
        }
    }

    #[test]
    fn every_agent_has_a_display_name() {
        let names: std::collections::BTreeSet<_> =
            AiAgent::ALL.into_iter().map(agent_display_name).collect();
        assert_eq!(names.len(), AiAgent::ALL.len());
        assert_eq!(agent_display_name(AiAgent::OpenCode), "OpenCode");
    }

    #[test]
    fn idle_hides_the_card() {
        assert_eq!(
            present_assist_card(&AssistPhase::Idle, Some(AiAgent::Claude)),
            AssistCardView::default()
        );
    }

    #[test]
    fn thinking_names_the_agent_and_request() {
        let view = present_assist_card(
            &AssistPhase::Thinking {
                request: "list branches".into(),
            },
            Some(AiAgent::Codex),
        );
        assert_eq!(view.kind, AssistCardKind::Thinking);
        assert_eq!(view.agent_name, "Codex");
        assert_eq!(view.request, "list branches");
    }

    #[test]
    fn access_info_and_errors_carry_their_message() {
        let access = present_assist_card(
            &AssistPhase::NeedsAccess {
                request: "r".into(),
                reason: "read Makefile".into(),
            },
            None,
        );
        assert_eq!(
            (
                access.kind,
                access.message.as_str(),
                access.agent_name.as_str()
            ),
            (AssistCardKind::NeedsAccess, "read Makefile", "")
        );
        let info = present_assist_card(
            &AssistPhase::Info {
                request: "r".into(),
                text: "HEAD".into(),
            },
            None,
        );
        assert_eq!(
            (info.kind, info.message.as_str()),
            (AssistCardKind::Info, "HEAD")
        );
        let cases = [
            (
                AssistErrorKind::NotInstalled,
                AssistErrorView::NotInstalled,
                "",
            ),
            (AssistErrorKind::TimedOut, AssistErrorView::TimedOut, ""),
            (
                AssistErrorKind::Failed("auth".into()),
                AssistErrorView::Failed,
                "auth",
            ),
            (AssistErrorKind::NoAnswer, AssistErrorView::NoAnswer, ""),
            (
                AssistErrorKind::AccessDisabled,
                AssistErrorView::AccessDisabled,
                "",
            ),
            (
                AssistErrorKind::AccessUnsupported,
                AssistErrorView::AccessUnsupported,
                "",
            ),
        ];
        for (kind, error, message) in cases {
            let view = present_assist_card(
                &AssistPhase::Error {
                    request: "r".into(),
                    kind,
                },
                None,
            );
            assert_eq!(view.kind, AssistCardKind::Error);
            assert_eq!((view.error, view.message.as_str()), (error, message));
        }
    }

    #[test]
    fn steps_show_their_stage_and_risk() {
        let steps = vec![
            step("git status"),
            step("rm -rf x"),
            step("git checkout ."),
            step("git push -f"),
            step("git tag -d v1"),
            step("shutdown now"),
        ];
        let phase = |stage| AssistPhase::Steps {
            request: "r".into(),
            steps: steps.clone(),
            current: 1,
            stage,
        };
        let ready = present_assist_card(&phase(StepStage::Ready), Some(AiAgent::Claude));
        assert_eq!(ready.kind, AssistCardKind::Step);
        assert_eq!(ready.current_step, 1);
        assert!(!ready.confirm_destructive);
        assert_eq!(
            ready.steps.iter().map(|step| step.risk).collect::<Vec<_>>(),
            [
                StepRiskView::None,
                StepRiskView::DeletesFiles,
                StepRiskView::DiscardsChanges,
                StepRiskView::ForcePush,
                StepRiskView::DeletesReferences,
                StepRiskView::System,
            ]
        );
        assert_eq!(ready.steps[0].explanation, "explain git status");
        assert!(
            present_assist_card(&phase(StepStage::ConfirmDestructive), None).confirm_destructive
        );
        assert_eq!(
            present_assist_card(
                &phase(StepStage::Running {
                    prompts_shown: 1,
                    commands_finished: 0
                }),
                None
            )
            .kind,
            AssistCardKind::StepRunning
        );
        let failed = present_assist_card(&phase(StepStage::Failed(2)), None);
        assert_eq!(
            (failed.kind, failed.exit_code),
            (AssistCardKind::StepFailed, 2)
        );
    }

    fn screen(cursor: Option<u16>, scrollback_offset: usize) -> TerminalScreen {
        TerminalScreen {
            rows: vec![cherry_git_domain::TerminalRow::default(); 10],
            cursor: cursor.map(|row| cherry_git_domain::CursorPosition { row, column: 2 }),
            scrollback_offset,
            ..TerminalScreen::default()
        }
    }

    #[test]
    fn the_anchor_follows_the_live_cursor() {
        let anchor = assist_anchor(&screen(Some(4), 0), AssistAnchor::default());
        assert_eq!(
            anchor,
            AssistAnchor {
                live_row: Some(4),
                view_row: Some(4)
            }
        );
        let moved = assist_anchor(&screen(Some(6), 0), anchor);
        assert_eq!(moved.view_row, Some(6));
    }

    #[test]
    fn a_hidden_cursor_keeps_the_last_row() {
        let anchor = assist_anchor(&screen(Some(4), 0), AssistAnchor::default());
        assert_eq!(assist_anchor(&screen(None, 0), anchor), anchor);
    }

    #[test]
    fn scrolling_back_moves_the_anchor_down_until_it_leaves_the_view() {
        let anchor = assist_anchor(&screen(Some(4), 0), AssistAnchor::default());
        let back = assist_anchor(&screen(None, 3), anchor);
        assert_eq!(
            back,
            AssistAnchor {
                live_row: Some(4),
                view_row: Some(7)
            }
        );
        let gone = assist_anchor(&screen(None, 6), anchor);
        assert_eq!(gone.view_row, None);
        assert_eq!(gone.live_row, Some(4), "still remembered");
        // A cursor shown while scrolled back is not the live row.
        assert_eq!(assist_anchor(&screen(Some(9), 2), anchor).live_row, Some(4));
    }

    #[test]
    fn no_anchor_without_a_cursor_or_on_the_alternate_screen() {
        assert_eq!(
            assist_anchor(&screen(None, 0), AssistAnchor::default()),
            AssistAnchor::default()
        );
        let full_screen = TerminalScreen {
            alternate_screen: true,
            ..screen(Some(4), 0)
        };
        assert_eq!(
            assist_anchor(&full_screen, AssistAnchor::default()).view_row,
            None
        );
    }
}
