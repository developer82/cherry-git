//! Reading the JSON event streams of agents that report their work while
//! answering: Claude (`--output-format stream-json`) and Codex
//! (`exec --json`). Unknown events are ignored, so newer CLI versions keep
//! working (with less progress shown).

use cherry_git_application::AgentActivity;
use serde_json::Value;

/// Longest detail (path, pattern, command) kept in an activity.
const MAX_DETAIL_CHARS: usize = 120;

/// What a Claude stream line says the agent is doing.
#[must_use]
pub fn claude_activity(line: &str) -> Option<AgentActivity> {
    let event: Value = serde_json::from_str(line).ok()?;
    if event.get("type")?.as_str()? != "assistant" {
        return None;
    }
    let content = event.get("message")?.get("content")?.as_array()?;
    // The last item is the newest step.
    content
        .iter()
        .rev()
        .find_map(|item| match item.get("type")?.as_str()? {
            "tool_use" => {
                let input = item.get("input");
                let field = |name: &str| {
                    input
                        .and_then(|input| input.get(name))
                        .and_then(Value::as_str)
                        .map(short)
                        .unwrap_or_default()
                };
                Some(match item.get("name")?.as_str()? {
                    "Read" => AgentActivity::Reading(field("file_path")),
                    "Grep" | "Glob" => AgentActivity::Searching(field("pattern")),
                    "Bash" => AgentActivity::Running(field("command")),
                    _ => AgentActivity::Thinking,
                })
            }
            "text" | "thinking" => Some(AgentActivity::Thinking),
            _ => None,
        })
}

/// The final answer in a Claude stream: the `result` of its last
/// `result` event, or else its assistant text.
#[must_use]
pub fn claude_answer(stream: &str) -> Option<String> {
    let mut texts: Vec<String> = Vec::new();
    for line in stream.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("result") => {
                if let Some(result) = event.get("result").and_then(Value::as_str) {
                    return Some(result.to_owned());
                }
            }
            Some("assistant") => {
                let content = event
                    .get("message")
                    .and_then(|message| message.get("content"))
                    .and_then(Value::as_array);
                for item in content.into_iter().flatten() {
                    if item.get("type").and_then(Value::as_str) == Some("text")
                        && let Some(text) = item.get("text").and_then(Value::as_str)
                    {
                        texts.push(text.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// What a Codex event line says the agent is doing.
#[must_use]
pub fn codex_activity(line: &str) -> Option<AgentActivity> {
    let event: Value = serde_json::from_str(line).ok()?;
    let kind = event.get("type")?.as_str()?;
    if kind != "item.started" && kind != "item.completed" {
        return None;
    }
    let item = event.get("item")?;
    match item.get("type")?.as_str()? {
        "command_execution" if kind == "item.started" => Some(AgentActivity::Running(short(
            item.get("command")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ))),
        "reasoning" | "agent_message" => Some(AgentActivity::Thinking),
        _ => None,
    }
}

/// `text` on one line, shortened to [`MAX_DETAIL_CHARS`].
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_DETAIL_CHARS {
        return line;
    }
    let mut shortened: String = line.chars().take(MAX_DETAIL_CHARS).collect();
    shortened.push('…');
    shortened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_tool_uses_become_activities() {
        let read = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Let me look"},{"type":"tool_use","name":"Read","input":{"file_path":"/repo/src/main.rs"}}]}}"#;
        assert_eq!(
            claude_activity(read),
            Some(AgentActivity::Reading("/repo/src/main.rs".into()))
        );
        let grep = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Grep","input":{"pattern":"fn  main"}}]}}"#;
        assert_eq!(
            claude_activity(grep),
            Some(AgentActivity::Searching("fn main".into()))
        );
        let bash = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"git log\n-3"}}]}}"#;
        assert_eq!(
            claude_activity(bash),
            Some(AgentActivity::Running("git log -3".into()))
        );
        let other = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Task","input":{}}]}}"#;
        assert_eq!(claude_activity(other), Some(AgentActivity::Thinking));
        let text = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#;
        assert_eq!(claude_activity(text), Some(AgentActivity::Thinking));
    }

    #[test]
    fn other_claude_lines_are_ignored() {
        assert_eq!(
            claude_activity(r#"{"type":"system","subtype":"init"}"#),
            None
        );
        assert_eq!(claude_activity("not json"), None);
        assert_eq!(
            claude_activity(r#"{"type":"assistant","message":{"content":[{"type":"image"}]}}"#),
            None
        );
    }

    #[test]
    fn claude_answer_prefers_the_result_event() {
        let stream = concat!(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"draft"}]}}"#,
            "\nnoise\n",
            r#"{"type":"result","subtype":"success","result":"TEXT: final"}"#,
        );
        assert_eq!(claude_answer(stream).as_deref(), Some("TEXT: final"));
        let without_result =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"only"}]}}"#;
        assert_eq!(claude_answer(without_result).as_deref(), Some("only"));
        assert_eq!(claude_answer(""), None);
    }

    #[test]
    fn codex_events_become_activities() {
        let started = r#"{"type":"item.started","item":{"id":"1","type":"command_execution","command":"git status","status":"in_progress"}}"#;
        assert_eq!(
            codex_activity(started),
            Some(AgentActivity::Running("git status".into()))
        );
        let finished = r#"{"type":"item.completed","item":{"type":"command_execution","command":"git status"}}"#;
        assert_eq!(codex_activity(finished), None);
        let reasoning = r#"{"type":"item.completed","item":{"type":"reasoning","text":"…"}}"#;
        assert_eq!(codex_activity(reasoning), Some(AgentActivity::Thinking));
        assert_eq!(codex_activity(r#"{"type":"turn.started"}"#), None);
        assert_eq!(codex_activity("{"), None);
    }

    #[test]
    fn long_details_are_shortened() {
        let long = "x".repeat(MAX_DETAIL_CHARS + 5);
        let shortened = short(&long);
        assert_eq!(shortened.chars().count(), MAX_DETAIL_CHARS + 1);
        assert!(shortened.ends_with('…'));
    }
}
