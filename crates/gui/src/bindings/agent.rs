//! Agent chat view models → the Slint `AgentBridge` global, and Slint
//! values back to view-model types.
//!
//! Rows of the conversation, chips, and quick prompts are updated in place
//! (rows that did not change keep their views, new rows are appended), so
//! their animations run once and are not restarted by every update.

use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, StyledText, VecModel};

use super::main_area::{model, slint_int};
use super::terminal::step_risk_data;
use crate::side_agent::RunMode;
use crate::ui::{
    AgentActivityKind as SlintActivity, AgentAvailability as SlintAvailability, AgentBridge,
    ChatAgeUnit as SlintAgeUnit, ChatBlockData, ChatBlockKind as SlintBlockKind, ChatEntryData,
    ChatEntryKind as SlintEntryKind, ChatError as SlintError, ChatSessionData,
    ChatStatus as SlintStatus, ChatStepData, ChatStepState as SlintStepState, ChipData,
    ChipKind as SlintChipKind, MainWindow, RunMode as SlintRunMode, SuggestionData,
    SuggestionKind as SlintSuggestionKind,
};
use crate::view_models::{
    ActivityKind, ActivityView, ChatAge, ChatAvailability, ChatBlockKind, ChatBlockView,
    ChatEntryKind, ChatEntryView, ChatErrorView, ChatPanelView, ChatSessionRowView,
    ChatSessionsView, ChatStatusView, ChatStepView, ChipKind, ChipView, StepStateView,
    SuggestionKind, SuggestionView,
};

/// Shows `view`, replacing `previous` (what is currently shown). Must be
/// called on the Slint event loop thread.
pub(crate) fn apply_chat(window: &MainWindow, view: &ChatPanelView, previous: &ChatPanelView) {
    let bridge = window.global::<AgentBridge>();
    bridge.set_availability(match view.availability {
        ChatAvailability::Ready => SlintAvailability::Ready,
        ChatAvailability::NoAgent => SlintAvailability::NoAgent,
        ChatAvailability::NotInstalled => SlintAvailability::NotInstalled,
        ChatAvailability::NoRepository => SlintAvailability::NoRepository,
    });
    bridge.set_agent_name(view.agent_name.as_str().into());
    bridge.set_limited_context(view.limited_context);
    sync(
        bridge.get_entries(),
        |rows| bridge.set_entries(rows),
        &view.entries,
        &previous.entries,
        entry_data,
    );
    sync(
        bridge.get_chips(),
        |rows| bridge.set_chips(rows),
        &view.chips,
        &previous.chips,
        chip_data,
    );
    // Bubbles are replaced together so a new set animates in again.
    if view.suggestions != previous.suggestions || bridge.get_suggestions().row_count() == 0 {
        bridge.set_suggestions(model(&view.suggestions, suggestion_data));
    }
    bridge.set_status(match view.status {
        ChatStatusView::Idle => SlintStatus::Idle,
        ChatStatusView::Working => SlintStatus::Working,
        ChatStatusView::Running => SlintStatus::Running,
        ChatStatusView::AccessNeeded => SlintStatus::AccessNeeded,
        ChatStatusView::Error => SlintStatus::Error,
        ChatStatusView::AutoPaused => SlintStatus::AutoPaused,
    });
    bridge.set_auto_run(view.auto_run);
    bridge.set_error(match view.error {
        ChatErrorView::None => SlintError::None,
        ChatErrorView::NotInstalled => SlintError::NotInstalled,
        ChatErrorView::TimedOut => SlintError::TimedOut,
        ChatErrorView::Failed => SlintError::Failed,
        ChatErrorView::NoAnswer => SlintError::NoAnswer,
        ChatErrorView::AccessDisabled => SlintError::AccessDisabled,
        ChatErrorView::AccessUnsupported => SlintError::AccessUnsupported,
        ChatErrorView::Stopped => SlintError::Stopped,
    });
    bridge.set_status_detail(view.status_detail.as_str().into());
}

/// Shows the chat history menu's rows (`view`, replacing `previous`),
/// updated in place. Must be called on the Slint event loop thread.
pub(crate) fn apply_chat_sessions(
    window: &MainWindow,
    view: &ChatSessionsView,
    previous: &ChatSessionsView,
) {
    let bridge = window.global::<AgentBridge>();
    bridge.set_has_chat_sessions(view.any);
    sync(
        bridge.get_chat_sessions(),
        |rows| bridge.set_chat_sessions(rows),
        &view.rows,
        &previous.rows,
        chat_session_data,
    );
}

/// Shows what the agent is doing.
pub(crate) fn apply_activity(window: &MainWindow, activity: &ActivityView) {
    let bridge = window.global::<AgentBridge>();
    bridge.set_activity(match activity.kind {
        ActivityKind::Thinking => SlintActivity::Thinking,
        ActivityKind::Reading => SlintActivity::Reading,
        ActivityKind::Searching => SlintActivity::Searching,
        ActivityKind::Running => SlintActivity::Running,
    });
    bridge.set_activity_detail(activity.detail.as_str().into());
}

/// Shows the output of the step `step` of entry `entry` running in the
/// background (`None`: nothing runs).
pub(crate) fn apply_live_output(window: &MainWindow, step: Option<(usize, usize)>, output: &str) {
    let bridge = window.global::<AgentBridge>();
    let (entry, index) = step.map_or((-1, -1), |(entry, index)| {
        (slint_int(entry), slint_int(index))
    });
    bridge.set_live_entry(entry);
    bridge.set_live_step(index);
    bridge.set_live_output(output.into());
}

/// Shows the matches of an `@` mention (empty: the popup closes).
pub(crate) fn apply_mentions(window: &MainWindow, mentions: &[ChipView]) {
    window
        .global::<AgentBridge>()
        .set_mentions(model(mentions, chip_data));
}

/// Replaces the message being written.
pub(crate) fn apply_draft(window: &MainWindow, draft: &str) {
    window.global::<AgentBridge>().set_draft(draft.into());
}

/// Moves the keyboard focus to the message box.
pub(crate) fn focus_composer(window: &MainWindow) {
    let bridge = window.global::<AgentBridge>();
    bridge.set_focus_request(bridge.get_focus_request().wrapping_add(1));
}

/// The run mode for a Slint value.
pub(crate) fn run_mode_from_slint(mode: SlintRunMode) -> RunMode {
    match mode {
        SlintRunMode::Background => RunMode::Background,
        SlintRunMode::Terminal => RunMode::Terminal,
        SlintRunMode::Insert => RunMode::Insert,
        SlintRunMode::Copy => RunMode::Copy,
    }
}

/// Updates `current` to show `next` (was `previous`): changed rows are
/// replaced in place, new rows appended, and removed rows dropped; a model
/// that is not a [`VecModel`] is replaced.
fn sync<V: PartialEq, T: Clone + 'static>(
    current: ModelRc<T>,
    replace: impl FnOnce(ModelRc<T>),
    next: &[V],
    previous: &[V],
    convert: impl Fn(&V) -> T,
) {
    let Some(rows) = current.as_any().downcast_ref::<VecModel<T>>() else {
        replace(ModelRc::from(Rc::new(VecModel::from(
            next.iter().map(&convert).collect::<Vec<_>>(),
        ))));
        return;
    };
    // Rows shown may not match `previous` (first update): compare counts.
    let known = previous.len() == rows.row_count();
    for (index, row) in next.iter().enumerate() {
        if index < rows.row_count() {
            if !known || previous.get(index) != Some(row) {
                rows.set_row_data(index, convert(row));
            }
        } else {
            rows.push(convert(row));
        }
    }
    while rows.row_count() > next.len() {
        rows.remove(rows.row_count() - 1);
    }
}

/// The Slint unit and count of `age`.
pub(crate) fn chat_age_data(age: ChatAge) -> (SlintAgeUnit, i32) {
    let (unit, count) = match age {
        ChatAge::JustNow => (SlintAgeUnit::JustNow, 0),
        ChatAge::Minutes(n) => (SlintAgeUnit::Minutes, n),
        ChatAge::Hours(n) => (SlintAgeUnit::Hours, n),
        ChatAge::Days(n) => (SlintAgeUnit::Days, n),
        ChatAge::Weeks(n) => (SlintAgeUnit::Weeks, n),
        ChatAge::Months(n) => (SlintAgeUnit::Months, n),
        ChatAge::Years(n) => (SlintAgeUnit::Years, n),
    };
    (unit, i32::try_from(count).unwrap_or(i32::MAX))
}

fn chat_session_data(row: &ChatSessionRowView) -> ChatSessionData {
    let (age_unit, age_count) = chat_age_data(row.age);
    ChatSessionData {
        id: row.id.as_str().into(),
        title: row.title.as_str().into(),
        age_unit,
        age_count,
        current: row.current,
    }
}

fn entry_data(entry: &ChatEntryView) -> ChatEntryData {
    ChatEntryData {
        id: slint_int(entry.id),
        kind: match entry.kind {
            ChatEntryKind::User => SlintEntryKind::User,
            ChatEntryKind::Agent => SlintEntryKind::Agent,
        },
        text: entry.text.as_str().into(),
        blocks: model(&entry.blocks, block_data),
        steps: model(&entry.steps, step_data),
        context: model(&entry.context, |label| SharedString::from(label.as_str())),
        actionable: entry.actionable,
        can_run_all: entry.can_run_all,
    }
}

fn block_data(block: &ChatBlockView) -> ChatBlockData {
    ChatBlockData {
        kind: match block.kind {
            ChatBlockKind::Paragraph => SlintBlockKind::Paragraph,
            ChatBlockKind::ListItem => SlintBlockKind::ListItem,
            ChatBlockKind::Code => SlintBlockKind::Code,
        },
        marker: block.marker.as_str().into(),
        text: styled(block),
        plain: block.plain.as_str().into(),
    }
}

/// The styled text of a block; its plain text when the Markdown is not
/// understood.
fn styled(block: &ChatBlockView) -> StyledText {
    if block.kind == ChatBlockKind::Code {
        return StyledText::default();
    }
    StyledText::from_markdown(&block.markdown).unwrap_or_else(|error| {
        tracing::debug!(%error, "answer text shown without formatting");
        StyledText::from_plain_text(&block.plain)
    })
}

fn step_data(step: &ChatStepView) -> ChatStepData {
    ChatStepData {
        command: step.command.as_str().into(),
        explanation: step.explanation.as_str().into(),
        risk: step_risk_data(step.risk),
        state: match step.state {
            StepStateView::Idle => SlintStepState::Idle,
            StepStateView::Confirm => SlintStepState::Confirm,
            StepStateView::Queued => SlintStepState::Queued,
            StepStateView::Running => SlintStepState::Running,
            StepStateView::InTerminal => SlintStepState::InTerminal,
            StepStateView::Succeeded => SlintStepState::Succeeded,
            StepStateView::Failed => SlintStepState::Failed,
            StepStateView::Stopped => SlintStepState::Stopped,
            StepStateView::Unknown => SlintStepState::Unknown,
        },
        output: step.output.as_str().into(),
        expanded: step.expanded,
        exit_code: step.exit_code,
        needs_terminal: step.needs_terminal,
    }
}

fn chip_data(chip: &ChipView) -> ChipData {
    ChipData {
        kind: match chip.kind {
            ChipKind::Commit => SlintChipKind::Commit,
            ChipKind::WorkingTree => SlintChipKind::WorkingTree,
            ChipKind::Branch => SlintChipKind::Branch,
            ChipKind::File => SlintChipKind::File,
            ChipKind::Conflicts => SlintChipKind::Conflicts,
            ChipKind::Error => SlintChipKind::Error,
        },
        label: chip.label.as_str().into(),
        detail: chip.detail.as_str().into(),
    }
}

fn suggestion_data(suggestion: &SuggestionView) -> SuggestionData {
    SuggestionData {
        kind: match suggestion.kind {
            SuggestionKind::Agent => SlintSuggestionKind::Agent,
            SuggestionKind::ResolveConflicts => SlintSuggestionKind::ResolveConflicts,
            SuggestionKind::ExplainCommit => SlintSuggestionKind::ExplainCommit,
            SuggestionKind::ReviewCommit => SlintSuggestionKind::ReviewCommit,
            SuggestionKind::ReviewChanges => SlintSuggestionKind::ReviewChanges,
            SuggestionKind::WriteCommitMessage => SlintSuggestionKind::WriteCommitMessage,
            SuggestionKind::SyncWithUpstream => SlintSuggestionKind::SyncWithUpstream,
            SuggestionKind::LeaveDetachedHead => SlintSuggestionKind::LeaveDetachedHead,
            SuggestionKind::SummarizeBranch => SlintSuggestionKind::SummarizeBranch,
            SuggestionKind::WhatChangedRecently => SlintSuggestionKind::WhatChangedRecently,
        },
        text: suggestion.text.as_str().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::StepRiskView;

    fn entry(id: usize, text: &str) -> ChatEntryView {
        ChatEntryView {
            id,
            kind: ChatEntryKind::Agent,
            text: text.into(),
            blocks: vec![
                ChatBlockView {
                    kind: ChatBlockKind::Paragraph,
                    marker: String::new(),
                    markdown: format!("**{text}**"),
                    plain: text.into(),
                },
                ChatBlockView {
                    kind: ChatBlockKind::Code,
                    marker: String::new(),
                    markdown: String::new(),
                    plain: "ls".into(),
                },
            ],
            steps: vec![ChatStepView {
                command: "git push --force".into(),
                risk: StepRiskView::ForcePush,
                state: StepStateView::Failed,
                exit_code: 1,
                ..ChatStepView::default()
            }],
            context: vec!["commit abc".into()],
            actionable: true,
            can_run_all: false,
        }
    }

    #[test]
    fn rows_are_updated_in_place_appended_and_removed() {
        let rows = Rc::new(VecModel::from(vec![0, 0]));
        let current = ModelRc::from(Rc::clone(&rows));
        let replaced = std::cell::Cell::new(false);
        sync(
            current.clone(),
            |_| replaced.set(true),
            &[1, 2, 3],
            &[1, 0],
            |value| *value,
        );
        assert_eq!(
            rows.iter().collect::<Vec<_>>(),
            [0, 2, 3],
            "unchanged rows kept"
        );
        sync(
            current.clone(),
            |_| replaced.set(true),
            &[5],
            &[1, 2, 3],
            |value| *value,
        );
        assert_eq!(rows.iter().collect::<Vec<_>>(), [5]);
        // Unknown contents: every row is written.
        sync(current, |_| replaced.set(true), &[7], &[], |value| *value);
        assert_eq!(rows.iter().collect::<Vec<_>>(), [7]);
        assert!(!replaced.get());
        let other: ModelRc<i32> =
            ModelRc::new(slint::FilterModel::new(VecModel::from(vec![1, 2]), |_| {
                true
            }));
        sync(other, |_| replaced.set(true), &[1], &[], |value| *value);
        assert!(replaced.get());
    }

    #[test]
    fn entries_map_blocks_steps_and_context() {
        let data = entry_data(&entry(3, "hi"));
        assert_eq!(data.id, 3);
        assert_eq!(data.kind, SlintEntryKind::Agent);
        let blocks: Vec<ChatBlockData> = data.blocks.iter().collect();
        assert_eq!(blocks[0].kind, SlintBlockKind::Paragraph);
        assert_eq!(blocks[1].kind, SlintBlockKind::Code);
        assert_eq!(blocks[1].plain, "ls");
        let steps: Vec<ChatStepData> = data.steps.iter().collect();
        assert_eq!(steps[0].state, SlintStepState::Failed);
        assert_eq!(steps[0].exit_code, 1);
        assert_eq!(data.context.row_count(), 1);
    }

    #[test]
    fn unsupported_markdown_falls_back_to_plain_text() {
        let block = ChatBlockView {
            kind: ChatBlockKind::Paragraph,
            marker: String::new(),
            markdown: "# heading".into(),
            plain: "heading".into(),
        };
        assert_eq!(styled(&block), StyledText::from_plain_text("heading"));
    }

    #[test]
    fn every_state_and_kind_maps() {
        for state in [
            StepStateView::Idle,
            StepStateView::Confirm,
            StepStateView::Queued,
            StepStateView::Running,
            StepStateView::InTerminal,
            StepStateView::Succeeded,
            StepStateView::Stopped,
            StepStateView::Unknown,
        ] {
            let data = step_data(&ChatStepView {
                state,
                ..ChatStepView::default()
            });
            assert_ne!(data.state, SlintStepState::Failed);
        }
        for kind in [
            ChipKind::Commit,
            ChipKind::WorkingTree,
            ChipKind::Branch,
            ChipKind::File,
            ChipKind::Conflicts,
            ChipKind::Error,
        ] {
            chip_data(&ChipView {
                kind,
                ..ChipView::default()
            });
        }
        for mode in [
            SlintRunMode::Background,
            SlintRunMode::Terminal,
            SlintRunMode::Insert,
            SlintRunMode::Copy,
        ] {
            run_mode_from_slint(mode);
        }
        assert_eq!(run_mode_from_slint(SlintRunMode::Copy), RunMode::Copy);
    }

    #[test]
    fn chat_history_rows_map_every_age() {
        let ages = [
            (ChatAge::JustNow, SlintAgeUnit::JustNow, 0),
            (ChatAge::Minutes(5), SlintAgeUnit::Minutes, 5),
            (ChatAge::Hours(2), SlintAgeUnit::Hours, 2),
            (ChatAge::Days(3), SlintAgeUnit::Days, 3),
            (ChatAge::Weeks(1), SlintAgeUnit::Weeks, 1),
            (ChatAge::Months(4), SlintAgeUnit::Months, 4),
            (ChatAge::Years(u64::MAX), SlintAgeUnit::Years, i32::MAX),
        ];
        for (age, unit, count) in ages {
            let data = chat_session_data(&ChatSessionRowView {
                id: "a1".into(),
                title: "Title".into(),
                age,
                current: true,
            });
            assert_eq!(data.age_unit, unit);
            assert_eq!(data.age_count, count);
            assert_eq!(data.id, "a1");
            assert_eq!(data.title, "Title");
            assert!(data.current);
        }
    }
}
