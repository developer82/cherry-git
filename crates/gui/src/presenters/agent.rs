//! Presents the side agent's conversation for the chat panel.

use cherry_git_application::AgentActivity;
use cherry_git_domain::{
    Block, ChatSignals, ChatTurn, CommandResult, ContextItem, QuickPrompt, RefLookup,
    RepositorySnapshot, Span, SpanStyle, needs_terminal, parse_markdown, quick_prompts,
};

use super::terminal_assist::risk_view;
use crate::presenters::inline_markdown::{code_span, escape};
use crate::side_agent::{ChatFailure, ChatFlow, ChatStatus, StepStatus};
use crate::view_models::{
    ActivityKind, ActivityView, ChatAvailability, ChatBlockKind, ChatBlockView, ChatEntryKind,
    ChatEntryView, ChatErrorView, ChatPanelView, ChatStatusView, ChatStepView, ChipKind, ChipView,
    StepStateView, SuggestionKind, SuggestionView,
};

/// What the panel needs besides the conversation.
pub(crate) struct ChatPresentation<'a> {
    /// Whether chatting is possible.
    pub availability: ChatAvailability,
    /// Product name of the agent.
    pub agent_name: &'a str,
    /// The agent's tools cannot be limited.
    pub limited_context: bool,
    /// The open repository (for references and quick prompts).
    pub snapshot: Option<&'a RepositorySnapshot>,
}

/// Commit ids and branch names of a repository.
pub(crate) struct SnapshotRefs<'a>(pub Option<&'a RepositorySnapshot>);

impl RefLookup for SnapshotRefs<'_> {
    fn is_commit(&self, word: &str) -> bool {
        let word = word.to_ascii_lowercase();
        self.0.is_some_and(|snapshot| {
            snapshot
                .commits
                .iter()
                .any(|commit| commit.id.starts_with(&word))
        })
    }

    fn is_branch(&self, word: &str) -> bool {
        self.0.is_some_and(|snapshot| {
            snapshot
                .local_branches
                .iter()
                .any(|branch| branch.name == word)
                || snapshot
                    .remote_branches
                    .iter()
                    .any(|branch| branch.name == word)
        })
    }
}

/// The panel for `flow`.
pub(crate) fn present_chat(flow: &ChatFlow, presentation: &ChatPresentation<'_>) -> ChatPanelView {
    let refs = SnapshotRefs(presentation.snapshot);
    let busy = flow.is_busy();
    let turns = flow.transcript().turns();
    let entries = turns
        .iter()
        .enumerate()
        .filter_map(|(index, turn)| match turn {
            ChatTurn::User { text, context } => Some(ChatEntryView {
                id: index,
                kind: ChatEntryKind::User,
                text: text.clone(),
                context: context.clone(),
                ..ChatEntryView::default()
            }),
            ChatTurn::Agent(answer) => {
                let steps: Vec<ChatStepView> = answer
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(step, suggested)| {
                        let key = (index, step);
                        step_view(
                            &suggested.command,
                            &suggested.explanation,
                            risk_view(suggested.risk),
                            &flow.step_status(key),
                            flow.is_expanded(key),
                        )
                    })
                    .collect();
                let can_run_all = steps.len() > 1
                    && steps
                        .iter()
                        .any(|step| step.state != StepStateView::Succeeded);
                Some(ChatEntryView {
                    id: index,
                    kind: ChatEntryKind::Agent,
                    text: answer.text.clone(),
                    blocks: present_blocks(&answer.text, &refs),
                    steps,
                    context: Vec::new(),
                    actionable: !busy,
                    can_run_all,
                })
            }
            // Results show on the steps they belong to.
            ChatTurn::Results(_) => None,
        })
        .collect();
    let (status, error, status_detail) = match flow.status() {
        ChatStatus::Working => (ChatStatusView::Working, ChatErrorView::None, String::new()),
        ChatStatus::AccessNeeded(reason) => (
            ChatStatusView::AccessNeeded,
            ChatErrorView::None,
            reason.clone(),
        ),
        ChatStatus::Failed(failure) => {
            let (error, detail) = error_view(failure);
            (ChatStatusView::Error, error, detail)
        }
        ChatStatus::AutoPaused => (
            ChatStatusView::AutoPaused,
            ChatErrorView::None,
            String::new(),
        ),
        ChatStatus::Idle if flow.is_running() => {
            (ChatStatusView::Running, ChatErrorView::None, String::new())
        }
        ChatStatus::Idle => (ChatStatusView::Idle, ChatErrorView::None, String::new()),
    };
    ChatPanelView {
        availability: presentation.availability,
        agent_name: presentation.agent_name.to_owned(),
        limited_context: presentation.limited_context,
        entries,
        chips: flow.context().iter().map(chip_view).collect(),
        suggestions: if busy {
            Vec::new()
        } else {
            suggestions(flow, presentation.snapshot)
        },
        status,
        error,
        status_detail,
        auto_run: flow.auto_run(),
    }
}

fn error_view(failure: &ChatFailure) -> (ChatErrorView, String) {
    match failure {
        ChatFailure::NotInstalled => (ChatErrorView::NotInstalled, String::new()),
        ChatFailure::TimedOut => (ChatErrorView::TimedOut, String::new()),
        ChatFailure::Failed(line) => (ChatErrorView::Failed, line.clone()),
        ChatFailure::NoAnswer => (ChatErrorView::NoAnswer, String::new()),
        ChatFailure::AccessDisabled => (ChatErrorView::AccessDisabled, String::new()),
        ChatFailure::AccessUnsupported => (ChatErrorView::AccessUnsupported, String::new()),
        ChatFailure::Stopped => (ChatErrorView::Stopped, String::new()),
    }
}

fn step_view(
    command: &str,
    explanation: &str,
    risk: crate::view_models::StepRiskView,
    status: &StepStatus,
    expanded: bool,
) -> ChatStepView {
    let (state, output, exit_code) = match status {
        StepStatus::Idle => (StepStateView::Idle, String::new(), 0),
        StepStatus::Confirm => (StepStateView::Confirm, String::new(), 0),
        StepStatus::Queued => (StepStateView::Queued, String::new(), 0),
        StepStatus::Running => (StepStateView::Running, String::new(), 0),
        StepStatus::InTerminal => (StepStateView::InTerminal, String::new(), 0),
        StepStatus::Done(result) => finished_state(result),
    };
    ChatStepView {
        command: command.to_owned(),
        explanation: explanation.to_owned(),
        risk,
        state,
        output,
        expanded,
        exit_code,
        needs_terminal: needs_terminal(command),
    }
}

fn finished_state(result: &CommandResult) -> (StepStateView, String, i32) {
    let state = if result.stopped {
        StepStateView::Stopped
    } else {
        match result.exit_code {
            Some(0) => StepStateView::Succeeded,
            Some(_) => StepStateView::Failed,
            None => StepStateView::Unknown,
        }
    };
    (
        state,
        result.output.trim_end().to_owned(),
        result.exit_code.unwrap_or_default(),
    )
}

/// The chip of a pinned item.
pub(crate) fn chip_view(item: &ContextItem) -> ChipView {
    match item {
        ContextItem::Commit {
            short_id, subject, ..
        } => ChipView {
            kind: ChipKind::Commit,
            label: short_id.clone(),
            detail: subject.clone(),
        },
        ContextItem::WorkingTree => ChipView {
            kind: ChipKind::WorkingTree,
            ..ChipView::default()
        },
        ContextItem::Branch(name) => ChipView {
            kind: ChipKind::Branch,
            label: name.clone(),
            detail: String::new(),
        },
        ContextItem::File(path) => ChipView {
            kind: ChipKind::File,
            label: path.clone(),
            detail: String::new(),
        },
        ContextItem::Conflicts => ChipView {
            kind: ChipKind::Conflicts,
            ..ChipView::default()
        },
        ContextItem::OperationError(text) => ChipView {
            kind: ChipKind::Error,
            label: String::new(),
            detail: text.clone(),
        },
    }
}

/// The bubbles: the agent's last suggestions, or (in a new conversation,
/// or when it suggested nothing) Cherry Git's own for the repository state.
fn suggestions(flow: &ChatFlow, snapshot: Option<&RepositorySnapshot>) -> Vec<SuggestionView> {
    if let Some(answer) = flow.transcript().last_answer()
        && !answer.suggestions.is_empty()
        && matches!(flow.transcript().turns().last(), Some(ChatTurn::Agent(_)))
    {
        return answer
            .suggestions
            .iter()
            .map(|text| SuggestionView {
                kind: SuggestionKind::Agent,
                text: text.clone(),
            })
            .collect();
    }
    let commit_in_context = flow
        .context()
        .iter()
        .any(|item| matches!(item, ContextItem::Commit { .. }));
    let signals = snapshot.map_or(
        ChatSignals {
            commit_in_context,
            ..ChatSignals::default()
        },
        |snapshot| ChatSignals::from_snapshot(snapshot, commit_in_context),
    );
    quick_prompts(signals)
        .into_iter()
        .map(|prompt| SuggestionView {
            kind: match prompt {
                QuickPrompt::ResolveConflicts => SuggestionKind::ResolveConflicts,
                QuickPrompt::ExplainCommit => SuggestionKind::ExplainCommit,
                QuickPrompt::ReviewCommit => SuggestionKind::ReviewCommit,
                QuickPrompt::ReviewChanges => SuggestionKind::ReviewChanges,
                QuickPrompt::WriteCommitMessage => SuggestionKind::WriteCommitMessage,
                QuickPrompt::SyncWithUpstream => SuggestionKind::SyncWithUpstream,
                QuickPrompt::LeaveDetachedHead => SuggestionKind::LeaveDetachedHead,
                QuickPrompt::SummarizeBranch => SuggestionKind::SummarizeBranch,
                QuickPrompt::WhatChangedRecently => SuggestionKind::WhatChangedRecently,
            },
            text: String::new(),
        })
        .collect()
}

/// The live activity line for `activity`.
pub(crate) fn activity_view(activity: &AgentActivity) -> ActivityView {
    let (kind, detail) = match activity {
        AgentActivity::Thinking => (ActivityKind::Thinking, String::new()),
        AgentActivity::Reading(path) => (ActivityKind::Reading, path.clone()),
        AgentActivity::Searching(pattern) => (ActivityKind::Searching, pattern.clone()),
        AgentActivity::Running(command) => (ActivityKind::Running, command.clone()),
    };
    ActivityView { kind, detail }
}

/// The blocks of an answer's text. Adjacent paragraphs and list items form
/// one block: a selection cannot leave the element it started in.
pub(crate) fn present_blocks(text: &str, refs: &dyn RefLookup) -> Vec<ChatBlockView> {
    let mut blocks: Vec<ChatBlockView> = Vec::new();
    let mut after_list_item = false;
    for block in parse_markdown(text, refs) {
        let (marker, spans) = match block {
            Block::Code(code) => {
                blocks.push(ChatBlockView {
                    kind: ChatBlockKind::Code,
                    markdown: String::new(),
                    plain: code,
                });
                continue;
            }
            Block::Paragraph(spans) => (None, spans),
            Block::ListItem { marker, spans } => (Some(marker), spans),
        };
        let list_item = marker.is_some();
        let marker = marker.map_or_else(String::new, |marker| format!("{marker} "));
        let markdown = escape(&marker) + &spans_markdown(&spans);
        let plain = marker + &spans_plain(&spans);
        match blocks.last_mut() {
            Some(last) if last.kind == ChatBlockKind::Text => {
                // Items of a list follow each other; a blank line sets
                // everything else apart.
                let breaks = if list_item && after_list_item { 1 } else { 2 };
                last.markdown.push_str(&HARD_BREAK.repeat(breaks));
                last.markdown.push_str(&markdown);
                last.plain.push_str(&"\n".repeat(breaks));
                last.plain.push_str(&plain);
            }
            _ => blocks.push(ChatBlockView {
                kind: ChatBlockKind::Text,
                markdown,
                plain,
            }),
        }
        after_list_item = list_item;
    }
    blocks
}

/// A line break in Markdown.
const HARD_BREAK: &str = "\\\n";

fn spans_plain(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// Inline Markdown for `spans`: text is escaped so only the markup made
/// here is interpreted (no HTML, headings, or links from the agent).
fn spans_markdown(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|span| match span.style {
            SpanStyle::Plain => escape(&span.text),
            SpanStyle::Bold => format!("**{}**", escape(span.text.trim())),
            SpanStyle::Code => code_span(&span.text),
            SpanStyle::CommitRef => format!(
                "[{}](commit:{})",
                escape(&span.text),
                link_target(&span.text)
            ),
            SpanStyle::BranchRef => format!(
                "[{}](branch:{})",
                escape(&span.text),
                link_target(&span.text)
            ),
        })
        .collect()
}

/// A link target: only characters that need no escaping are kept as is;
/// others are percent-encoded.
fn link_target(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_./".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The commit id or branch name a link points at.
pub(crate) fn link_reference(link: &str) -> Option<LinkReference> {
    let decode = |text: &str| {
        let bytes = text.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%'
                && let Some(value) = text
                    .get(index + 1..index + 3)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                decoded.push(value);
                index += 3;
            } else {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
        String::from_utf8(decoded).ok()
    };
    if let Some(id) = link.strip_prefix("commit:") {
        return decode(id).map(LinkReference::Commit);
    }
    link.strip_prefix("branch:")
        .and_then(decode)
        .map(LinkReference::Branch)
}

/// What a link in an answer points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkReference {
    /// A commit id (prefix).
    Commit(String),
    /// A branch name.
    Branch(String),
}

/// Most matches shown for an `@` mention.
pub(crate) const MAX_MENTIONS: usize = 8;

/// The `@` mention being typed at the end of `draft`: where its `@` is (a
/// byte index) and the text after it. An `@` inside a word (an email
/// address) does not start a mention.
pub(crate) fn mention_query(draft: &str) -> Option<(usize, &str)> {
    let at = draft.rfind('@')?;
    let query = &draft[at + 1..];
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    let starts_word = draft[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    starts_word.then_some((at, query))
}

/// What an `@` mention of `query` may pin: the uncommitted changes, the
/// conflicts, branches, and commits of `snapshot` that match (ignoring
/// case), at most [`MAX_MENTIONS`].
pub(crate) fn mention_candidates(snapshot: &RepositorySnapshot, query: &str) -> Vec<ContextItem> {
    let query = query.to_lowercase();
    let matches = |text: &str| text.to_lowercase().contains(&query);
    let mut items = Vec::new();
    if !snapshot.working_tree.is_clean()
        && (matches("uncommitted changes") || matches("working tree"))
    {
        items.push(ContextItem::WorkingTree);
    }
    if (snapshot.operation.is_some() || snapshot.working_tree.conflicted > 0)
        && matches("conflicts")
    {
        items.push(ContextItem::Conflicts);
    }
    let branches = snapshot
        .local_branches
        .iter()
        .map(|branch| branch.name.as_str())
        .chain(
            snapshot
                .remote_branches
                .iter()
                .map(|branch| branch.name.as_str()),
        )
        .filter(|name| matches(name))
        .take(3)
        .map(|name| ContextItem::Branch(name.to_owned()));
    items.extend(branches);
    let commits = snapshot
        .commits
        .iter()
        .filter(|commit| commit.short_id.starts_with(&query) || matches(&commit.subject))
        .map(|commit| ContextItem::Commit {
            id: commit.id.clone(),
            short_id: commit.short_id.clone(),
            subject: commit.subject.clone(),
        });
    items.extend(commits);
    items.truncate(MAX_MENTIONS);
    items
}

/// `draft` without the `@` mention typed at its end.
pub(crate) fn without_mention(draft: &str) -> String {
    match mention_query(draft) {
        Some((at, _)) => draft[..at].to_owned(),
        None => draft.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_application::SideAgentOutcome;
    use cherry_git_domain::{
        ChatAnswer, ChatTranscript, Commit, Head, LocalBranch, RemoteBranch, SuggestedStep,
        UpstreamState, WorkingTreeStatus, classify_risk,
    };

    use super::*;
    use crate::side_agent::RunMode;
    use crate::view_models::StepRiskView;

    fn snapshot() -> RepositorySnapshot {
        RepositorySnapshot {
            root: "/repo".into(),
            head: Head::Branch("main".into()),
            head_commit: None,
            upstream: None,
            unpublished_commits: None,
            unpushed_commit_ids: Vec::new(),
            local_branches: vec![LocalBranch {
                name: "main".into(),
                tip: "5d02e7a91".into(),
                upstream: UpstreamState::None,
            }],
            remote_branches: vec![RemoteBranch {
                name: "origin/main".into(),
                tip: "5d02e7a91".into(),
            }],
            tags: vec![],
            stashes: vec![],
            submodules: vec![],
            worktrees: vec![],
            commits: vec![Commit {
                id: "5d02e7a91".into(),
                short_id: "5d02e7a".into(),
                parents: vec![],
                author: "a".into(),
                author_email: String::new(),
                date: String::new(),
                subject: "s".into(),
            }],
            working_tree: WorkingTreeStatus {
                changed: 1,
                ..WorkingTreeStatus::default()
            },
            last_fetch: None,
            remote_url: None,
            remotes: vec![],
            operation: None,
        }
    }

    fn presentation(snapshot: Option<&RepositorySnapshot>) -> ChatPresentation<'_> {
        ChatPresentation {
            availability: ChatAvailability::Ready,
            agent_name: "Claude",
            limited_context: false,
            snapshot,
        }
    }

    fn step(command: &str) -> SuggestedStep {
        SuggestedStep {
            command: command.into(),
            explanation: "does it".into(),
            risk: classify_risk(command),
        }
    }

    #[test]
    fn markdown_is_escaped_with_reference_links() {
        let snapshot = snapshot();
        let refs = SnapshotRefs(Some(&snapshot));
        let blocks = present_blocks(
            "Merged **5D02E7A** into main <u>x</u> `a`b`\n\n- origin/main\n```\nls\n```",
            &refs,
        );
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[0].markdown,
            "Merged **5D02E7A** into [main](branch:main) \\<u\\>x\\<\\/u\\> `a`b\\`\\\n\\\n\
             • [origin\\/main](branch:origin/main)"
        );
        assert_eq!(
            blocks[0].plain,
            "Merged 5D02E7A into main <u>x</u> ab`\n\n• origin/main"
        );
        assert_eq!(blocks[1].kind, ChatBlockKind::Code);
        assert_eq!(blocks[1].plain, "ls");
        let commit = present_blocks("See 5d02e7a.", &refs);
        assert_eq!(commit[0].markdown, "See [5d02e7a](commit:5d02e7a)\\.");
        assert!(!SnapshotRefs(None).is_commit("5d02e7a"));
        assert!(!SnapshotRefs(None).is_branch("main"));
    }

    /// Regression: each paragraph and list item was a block (and element) of
    /// its own, so a selection could not go past it.
    #[test]
    fn text_between_code_blocks_is_one_block() {
        let blocks = present_blocks(
            "# Title\nIntro\n\n1. one\n2. **two**\n\nEnd\n```\nls\n```\n- a\n- `b`",
            &SnapshotRefs(None),
        );
        let plain: Vec<&str> = blocks.iter().map(|block| block.plain.as_str()).collect();
        assert_eq!(
            plain,
            ["Title\n\nIntro\n\n1. one\n2. two\n\nEnd", "ls", "• a\n• b"]
        );
        // Slint reads the same lines, with nothing taken for a list or an
        // unsupported element.
        let styled = slint::StyledText::from_markdown(&blocks[0].markdown).unwrap();
        let shown = format!("{styled:?}");
        for line in ["Title", "Intro", "1. one", "2. two", "End"] {
            assert!(shown.contains(&format!("text: \"{line}\"")), "{shown}");
        }
        assert_eq!(shown.matches("text: \"\"").count(), 3, "{shown}");
    }

    #[test]
    fn code_spans_and_links_are_safe() {
        assert_eq!(code_span("a`b"), "``a`b``");
        assert_eq!(code_span("`x"), "`` `x ``");
        assert_eq!(link_target("feat/a b"), "feat/a%20b");
        assert_eq!(
            link_reference("branch:feat/a%20b"),
            Some(LinkReference::Branch("feat/a b".into()))
        );
        assert_eq!(
            link_reference("commit:abc1234"),
            Some(LinkReference::Commit("abc1234".into()))
        );
        assert_eq!(
            link_reference("branch:%zz"),
            Some(LinkReference::Branch("%zz".into()))
        );
        assert_eq!(link_reference("https://example.com"), None);
        assert_eq!(link_reference("branch:%ff"), None);
    }

    #[test]
    fn conversation_entries_steps_and_bubbles() {
        let snapshot = snapshot();
        let mut flow = ChatFlow::default();
        let presented = present_chat(&flow, &presentation(Some(&snapshot)));
        assert!(presented.entries.is_empty());
        assert_eq!(
            presented
                .suggestions
                .iter()
                .map(|suggestion| suggestion.kind)
                .collect::<Vec<_>>(),
            [
                SuggestionKind::ReviewChanges,
                SuggestionKind::WriteCommitMessage,
                SuggestionKind::SummarizeBranch,
                SuggestionKind::WhatChangedRecently
            ]
        );
        let effects = flow.send("Clean up");
        let working = present_chat(&flow, &presentation(Some(&snapshot)));
        assert_eq!(working.status, ChatStatusView::Working);
        assert!(working.suggestions.is_empty());
        assert_eq!(working.entries[0].kind, ChatEntryKind::User);
        let crate::side_agent::ChatEffect::Ask { generation, .. } = effects[0] else {
            panic!("expected Ask");
        };
        flow.finished(
            generation,
            Ok(SideAgentOutcome::Answered(ChatAnswer {
                text: "Done in 5d02e7a".into(),
                steps: vec![step("git rm a"), step("git commit")],
                suggestions: vec!["Push it".into()],
                needs_access: None,
            })),
        );
        let answered = present_chat(&flow, &presentation(Some(&snapshot)));
        let entry = &answered.entries[1];
        assert_eq!(entry.kind, ChatEntryKind::Agent);
        assert!(entry.actionable);
        assert!(entry.can_run_all);
        assert_eq!(entry.steps[0].risk, StepRiskView::DeletesFiles);
        assert!(entry.steps[1].needs_terminal);
        assert_eq!(
            answered.suggestions,
            [SuggestionView {
                kind: SuggestionKind::Agent,
                text: "Push it".into()
            }]
        );
        flow.run_step((1, 0), RunMode::Background);
        let confirming = present_chat(&flow, &presentation(Some(&snapshot)));
        assert_eq!(confirming.entries[1].steps[0].state, StepStateView::Confirm);
        assert_eq!(confirming.status, ChatStatusView::Running);
        assert!(!confirming.entries[1].actionable);
    }

    #[test]
    fn finished_steps_show_their_outcome() {
        let result = |exit_code, stopped| CommandResult {
            command: "x".into(),
            exit_code,
            output: "out\n".into(),
            stopped,
        };
        assert_eq!(
            finished_state(&result(Some(0), false)),
            (StepStateView::Succeeded, "out".into(), 0)
        );
        assert_eq!(
            finished_state(&result(Some(2), false)).0,
            StepStateView::Failed
        );
        assert_eq!(
            finished_state(&result(None, false)).0,
            StepStateView::Unknown
        );
        assert_eq!(
            finished_state(&result(None, true)).0,
            StepStateView::Stopped
        );
        for (status, state) in [
            (StepStatus::Idle, StepStateView::Idle),
            (StepStatus::Queued, StepStateView::Queued),
            (StepStatus::Running, StepStateView::Running),
            (StepStatus::InTerminal, StepStateView::InTerminal),
        ] {
            assert_eq!(
                step_view("ls", "", StepRiskView::None, &status, false).state,
                state
            );
        }
    }

    #[test]
    fn statuses_and_errors_are_presented() {
        let failures = [
            (ChatFailure::NotInstalled, ChatErrorView::NotInstalled),
            (ChatFailure::TimedOut, ChatErrorView::TimedOut),
            (ChatFailure::NoAnswer, ChatErrorView::NoAnswer),
            (ChatFailure::AccessDisabled, ChatErrorView::AccessDisabled),
            (
                ChatFailure::AccessUnsupported,
                ChatErrorView::AccessUnsupported,
            ),
            (ChatFailure::Stopped, ChatErrorView::Stopped),
        ];
        for (failure, view) in failures {
            assert_eq!(error_view(&failure), (view, String::new()));
        }
        assert_eq!(
            error_view(&ChatFailure::Failed("auth".into())),
            (ChatErrorView::Failed, "auth".into())
        );
        let mut flow = ChatFlow::default();
        let effects = flow.send("x");
        let crate::side_agent::ChatEffect::Ask { generation, .. } = effects[0] else {
            panic!("expected Ask");
        };
        flow.finished(generation, Ok(SideAgentOutcome::AccessNeeded("why".into())));
        let view = present_chat(&flow, &presentation(None));
        assert_eq!(view.status, ChatStatusView::AccessNeeded);
        assert_eq!(view.status_detail, "why");
        flow.deny_access();
        flow.send("y");
        flow.stop();
        let stopped = present_chat(&flow, &presentation(None));
        assert_eq!(stopped.status, ChatStatusView::Error);
        assert_eq!(stopped.error, ChatErrorView::Stopped);
    }

    #[test]
    fn chips_and_quick_prompts_follow_the_context() {
        let items = [
            ContextItem::Commit {
                id: "abcdef".into(),
                short_id: "abc".into(),
                subject: "Fix".into(),
            },
            ContextItem::WorkingTree,
            ContextItem::Branch("main".into()),
            ContextItem::File("a.rs".into()),
            ContextItem::Conflicts,
            ContextItem::OperationError("fatal".into()),
        ];
        let kinds: Vec<ChipKind> = items.iter().map(|item| chip_view(item).kind).collect();
        assert_eq!(
            kinds,
            [
                ChipKind::Commit,
                ChipKind::WorkingTree,
                ChipKind::Branch,
                ChipKind::File,
                ChipKind::Conflicts,
                ChipKind::Error
            ]
        );
        assert_eq!(chip_view(&items[0]).detail, "Fix");
        let flow = ChatFlow::restore(ChatTranscript::default(), items.to_vec());
        let view = present_chat(&flow, &presentation(None));
        assert_eq!(view.chips.len(), 6);
        assert_eq!(view.suggestions[0].kind, SuggestionKind::ExplainCommit);
    }

    #[test]
    fn activities_are_presented() {
        assert_eq!(
            activity_view(&AgentActivity::Reading("a.rs".into())),
            ActivityView {
                kind: ActivityKind::Reading,
                detail: "a.rs".into()
            }
        );
        assert_eq!(
            activity_view(&AgentActivity::Searching("x".into())).kind,
            ActivityKind::Searching
        );
        assert_eq!(
            activity_view(&AgentActivity::Running("git log".into())).kind,
            ActivityKind::Running
        );
        assert_eq!(
            activity_view(&AgentActivity::Thinking).kind,
            ActivityKind::Thinking
        );
    }

    #[test]
    fn mentions_are_found_at_the_end_of_words() {
        assert_eq!(mention_query("explain @5d0"), Some((8, "5d0")));
        assert_eq!(mention_query("@"), Some((0, "")));
        assert_eq!(mention_query("mail me@host"), None);
        assert_eq!(mention_query("@main and more"), None);
        assert_eq!(mention_query("none"), None);
        assert_eq!(without_mention("explain @5d0"), "explain ");
        assert_eq!(without_mention("plain"), "plain");
    }

    #[test]
    fn mention_candidates_match_changes_branches_and_commits() {
        let mut snapshot = snapshot();
        snapshot.operation = Some(cherry_git_domain::InProgressOperation::Merge);
        let all = mention_candidates(&snapshot, "");
        assert_eq!(all[0], ContextItem::WorkingTree);
        assert_eq!(all[1], ContextItem::Conflicts);
        assert_eq!(all[2], ContextItem::Branch("main".into()));
        assert_eq!(all[3], ContextItem::Branch("origin/main".into()));
        assert!(matches!(all[4], ContextItem::Commit { .. }));
        assert_eq!(mention_candidates(&snapshot, "5D02").len(), 1);
        assert_eq!(
            mention_candidates(&snapshot, "ORIGIN"),
            [ContextItem::Branch("origin/main".into())]
        );
        assert_eq!(
            mention_candidates(&snapshot, "chang"),
            [ContextItem::WorkingTree]
        );
    }
}
