//! Messages to and from the editor page, as JSON. Keep in step with
//! `web/editor/src/protocol.ts`.

use cherry_git_application::{
    CodeContent, CodeDocument, CodeMedia, CodeSurfaceCommand, CodeSurfaceEvent, EditCommand,
    MediaRole, SurfaceShortcut,
};
use cherry_git_domain::{HunkAction, HunkChoice, LineChanges, LineMark, MediaKind, TextEdit};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::media::MediaStore;

/// What the page sent: an event for the app, or a clipboard request the
/// adapter answers itself.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PageMessage {
    Event(CodeSurfaceEvent),
    Copy(String),
    PasteRequest,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Incoming {
    Ready,
    Failed {
        message: String,
    },
    Edited {
        key: String,
        revision: u64,
        edits: Vec<IncomingEdit>,
        length: usize,
    },
    Text {
        key: String,
        revision: u64,
        text: String,
    },
    Selection {
        any: bool,
    },
    Shortcut {
        name: String,
    },
    Hunk {
        revision: u64,
        index: usize,
        action: String,
    },
    BlameRow {
        row: usize,
    },
    Conflict {
        index: usize,
        choice: String,
    },
    ResetConflicts,
    Copy {
        text: String,
    },
    PasteRequest,
}

#[derive(Deserialize)]
struct IncomingEdit {
    offset: usize,
    length: usize,
    text: String,
}

/// The message in `json`, or `None` when it is not one the app knows.
pub(super) fn parse(json: &str) -> Option<PageMessage> {
    let event = match serde_json::from_str(json).ok()? {
        Incoming::Copy { text } => return Some(PageMessage::Copy(text)),
        Incoming::PasteRequest => return Some(PageMessage::PasteRequest),
        Incoming::Ready => CodeSurfaceEvent::Ready,
        Incoming::Failed { message } => CodeSurfaceEvent::Failed(message),
        Incoming::Edited {
            key,
            revision,
            edits,
            length,
        } => CodeSurfaceEvent::Edited {
            key,
            revision,
            edits: edits
                .into_iter()
                .map(|edit| TextEdit {
                    offset: edit.offset,
                    length: edit.length,
                    text: edit.text,
                })
                .collect(),
            length,
        },
        Incoming::Text {
            key,
            revision,
            text,
        } => CodeSurfaceEvent::Text {
            key,
            revision,
            text,
        },
        Incoming::Selection { any } => CodeSurfaceEvent::Selection(any),
        Incoming::Shortcut { name } => CodeSurfaceEvent::Shortcut(shortcut(&name)?),
        Incoming::Hunk {
            revision,
            index,
            action,
        } => CodeSurfaceEvent::Hunk {
            revision,
            index,
            action: [HunkAction::Stage, HunkAction::Unstage, HunkAction::Discard]
                .into_iter()
                .find(|known| action_name(*known) == action)?,
        },
        Incoming::BlameRow { row } => CodeSurfaceEvent::BlameRow(row),
        Incoming::Conflict { index, choice } => CodeSurfaceEvent::Conflict {
            index,
            choice: [
                HunkChoice::Ours,
                HunkChoice::Theirs,
                HunkChoice::OursThenTheirs,
                HunkChoice::TheirsThenOurs,
            ]
            .into_iter()
            .find(|known| choice_name(*known) == choice)?,
        },
        Incoming::ResetConflicts => CodeSurfaceEvent::ResetConflicts,
    };
    Some(PageMessage::Event(event))
}

fn shortcut(name: &str) -> Option<SurfaceShortcut> {
    Some(match name {
        "save" => SurfaceShortcut::Save,
        "closeTab" => SurfaceShortcut::CloseTab,
        "nextTab" => SurfaceShortcut::NextTab,
        "previousTab" => SurfaceShortcut::PreviousTab,
        "escape" => SurfaceShortcut::Escape,
        "agent" => SurfaceShortcut::Agent,
        "terminal" => SurfaceShortcut::Terminal,
        "train" => SurfaceShortcut::Train,
        "repositorySettings" => SurfaceShortcut::RepositorySettings,
        _ => return None,
    })
}

fn action_name(action: HunkAction) -> &'static str {
    match action {
        HunkAction::Stage => "stage",
        HunkAction::Unstage => "unstage",
        HunkAction::Discard => "discard",
    }
}

fn choice_name(choice: HunkChoice) -> &'static str {
    match choice {
        HunkChoice::Unresolved => "unresolved",
        HunkChoice::Ours => "ours",
        HunkChoice::Theirs => "theirs",
        HunkChoice::OursThenTheirs => "ours-theirs",
        HunkChoice::TheirsThenOurs => "theirs-ours",
    }
}

/// The JSON of `command`. The files of a preview go to `store`, in place of
/// the ones shown before, for the page to fetch.
pub(super) fn command(command: &CodeSurfaceCommand, store: &MediaStore) -> Value {
    match command {
        CodeSurfaceCommand::Show(shown) => {
            store.show(match shown.as_ref() {
                CodeContent::Media(media) => Some(media.key.as_str()),
                _ => None,
            });
            json!({ "type": "show", "content": content(shown, store) })
        }
        CodeSurfaceCommand::Forget(key) => {
            store.forget(key);
            json!({ "type": "forget", "key": key })
        }
        CodeSurfaceCommand::MarkChanges {
            key,
            lines,
            changes,
        } => marks(key, *lines, changes),
        CodeSurfaceCommand::Theme(theme) => json!({
            "type": "theme",
            "dark": theme.dark,
            "colors": object(&theme.colors),
            "fontFamily": theme.font_family,
            "fontSize": theme.font_size,
        }),
        CodeSurfaceCommand::Labels(labels) => {
            json!({ "type": "labels", "labels": object(labels) })
        }
        CodeSurfaceCommand::Edit(edit) => json!({
            "type": "edit",
            "command": match edit {
                EditCommand::Undo => "undo",
                EditCommand::Redo => "redo",
                EditCommand::Cut => "cut",
                EditCommand::Copy => "copy",
                EditCommand::Paste => "paste",
            },
        }),
        CodeSurfaceCommand::SendText(key) => json!({ "type": "sendText", "key": key }),
    }
}

/// Clipboard text for the page to insert.
pub(super) fn paste(text: &str) -> Value {
    json!({ "type": "paste", "text": text })
}

/// Asks the page to put the cursor in its editor.
pub(super) fn focus() -> Value {
    json!({ "type": "focus" })
}

/// Stops a playing video.
pub(super) fn pause() -> Value {
    json!({ "type": "pause" })
}

fn object(pairs: &[(String, String)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
            .collect::<Map<_, _>>(),
    )
}

/// The marked lines, counted from 1.
fn marks(key: &str, lines: usize, changes: &LineChanges) -> Value {
    let marked = |wanted: LineMark| -> Vec<usize> {
        (0..lines)
            .filter(|&line| changes.mark(line) == Some(wanted))
            .map(|line| line + 1)
            .collect()
    };
    let deleted: Vec<usize> = (0..=lines)
        .filter(|&line| changes.deleted_above(line))
        .map(|line| line + 1)
        .collect();
    json!({
        "type": "marks",
        "key": key,
        "added": marked(LineMark::Added),
        "modified": marked(LineMark::Modified),
        "deleted": deleted,
    })
}

fn document(document: &CodeDocument) -> Value {
    json!({
        "key": document.key,
        "revision": document.revision,
        "path": document.path,
        "text": document.text,
        "readOnly": document.read_only,
    })
}

fn media(media: &CodeMedia, store: &MediaStore) -> Value {
    let sides: Vec<Value> = media
        .sides
        .iter()
        .map(|side| {
            let (role, name) = match &side.role {
                MediaRole::Only => ("only", ""),
                MediaRole::Before => ("before", ""),
                MediaRole::After => ("after", ""),
                MediaRole::Current(name) => ("current", name.as_str()),
                MediaRole::Incoming(name) => ("incoming", name.as_str()),
            };
            let file = side.file.as_ref().map(|file| {
                json!({
                    "id": store.add(file.clone()),
                    "video": file.media_type.kind() == MediaKind::Video,
                    "size": file.bytes.len(),
                })
            });
            json!({ "role": role, "name": name, "file": file })
        })
        .collect();
    json!({ "kind": "media", "key": media.key, "path": media.path, "sides": sides })
}

fn content(content: &CodeContent, store: &MediaStore) -> Value {
    match content {
        CodeContent::Media(shown) => media(shown, store),
        CodeContent::Document(doc) => json!({ "kind": "document", "doc": document(doc) }),
        CodeContent::Diff(diff) => json!({
            "kind": "diff",
            "key": diff.key,
            "revision": diff.revision,
            "path": diff.path,
            "original": diff.original,
            "modified": diff.modified,
            "sideBySide": diff.side_by_side,
            "fullFile": diff.full_file,
            "hunks": diff.hunks.iter()
                .map(|hunk| json!({ "index": hunk.index, "line": hunk.line }))
                .collect::<Vec<_>>(),
            "actions": diff.actions.iter().map(|&action| action_name(action)).collect::<Vec<_>>(),
            "guideColumn": diff.guide_column,
            "trailingWhitespace": diff.trailing_whitespace,
        }),
        CodeContent::Blame(doc, lines) => json!({
            "kind": "blame",
            "doc": document(doc),
            "lines": lines.iter().map(|line| json!({
                "label": line.label,
                "row": line.row,
                "age": line.age,
                "uncommitted": line.uncommitted,
            })).collect::<Vec<_>>(),
        }),
        CodeContent::Conflicts(conflicts) => json!({
            "kind": "conflicts",
            "doc": document(&conflicts.result),
            "conflicts": conflicts.conflicts.iter().map(|conflict| json!({
                "ours": conflict.ours,
                "theirs": conflict.theirs,
                "choice": choice_name(conflict.choice),
            })).collect::<Vec<_>>(),
            "oursLabel": conflicts.ours_label,
            "theirsLabel": conflicts.theirs_label,
            "locked": conflicts.locked,
            "edited": conflicts.edited,
        }),
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_application::{
        CodeConflicts, CodeDiff, MediaSide, SurfaceBlameLine, SurfaceConflict, SurfaceHunk,
        SurfaceTheme,
    };

    use cherry_git_domain::MediaFile;

    use super::*;

    fn shown_as(shown: &CodeContent) -> Value {
        content(shown, &MediaStore::default())
    }

    fn encode(shown: &CodeSurfaceCommand) -> Value {
        command(shown, &MediaStore::default())
    }

    #[test]
    fn previews_send_numbers_and_keep_the_files_for_the_page() {
        let gif = MediaFile::new(b"GIF89a".to_vec()).unwrap();
        let show = CodeSurfaceCommand::Show(Box::new(CodeContent::Media(CodeMedia {
            key: "k".into(),
            path: "a.gif".into(),
            sides: vec![
                MediaSide {
                    role: MediaRole::Current("main".into()),
                    file: None,
                },
                MediaSide {
                    role: MediaRole::Incoming("dev".into()),
                    file: Some(gif.clone()),
                },
            ],
        })));
        let store = MediaStore::default();
        assert_eq!(
            command(&show, &store)["content"],
            json!({ "kind": "media", "key": "k", "path": "a.gif", "sides": [
                { "role": "current", "name": "main", "file": null },
                { "role": "incoming", "name": "dev",
                  "file": { "id": 1, "video": false, "size": 6 } },
            ] })
        );
        assert_eq!(store.at("/media/1"), Some(gif));
        assert_eq!(store.at("/media/x"), None);
        // Shown again, it has a new number and the old one is gone.
        command(&show, &store);
        assert_eq!(store.at("/media/1"), None);
        assert!(store.at("/media/2").is_some());
        command(&CodeSurfaceCommand::Forget("other".into()), &store);
        assert!(store.at("/media/2").is_some());
        command(&CodeSurfaceCommand::Forget("k".into()), &store);
        assert_eq!(store.at("/media/2"), None);
        command(&show, &store);
        command(
            &CodeSurfaceCommand::Show(Box::new(CodeContent::Document(doc()))),
            &store,
        );
        assert_eq!(store.at("/media/3"), None);
        assert_eq!(pause(), json!({ "type": "pause" }));
    }

    fn event(json: &str) -> CodeSurfaceEvent {
        match parse(json) {
            Some(PageMessage::Event(event)) => event,
            other => panic!("not an event: {other:?}"),
        }
    }

    fn doc() -> CodeDocument {
        CodeDocument {
            key: "k".into(),
            revision: 1,
            path: "a.rs".into(),
            text: "</script>\u{2028}\"x\"".into(),
            read_only: true,
        }
    }

    #[test]
    fn edits_are_read() {
        assert_eq!(
            event(
                r#"{"type":"edited","key":"k","revision":2,"edits":[{"offset":1,"length":2,"text":"x"}],"length":9}"#
            ),
            CodeSurfaceEvent::Edited {
                key: "k".into(),
                revision: 2,
                edits: vec![TextEdit {
                    offset: 1,
                    length: 2,
                    text: "x".into()
                }],
                length: 9,
            }
        );
    }

    #[test]
    fn simple_events_are_read() {
        assert_eq!(event(r#"{"type":"ready"}"#), CodeSurfaceEvent::Ready);
        assert_eq!(
            event(r#"{"type":"failed","message":"m"}"#),
            CodeSurfaceEvent::Failed("m".into())
        );
        assert_eq!(
            event(r#"{"type":"text","key":"k","revision":3,"text":"t"}"#),
            CodeSurfaceEvent::Text {
                key: "k".into(),
                revision: 3,
                text: "t".into()
            }
        );
        assert_eq!(
            event(r#"{"type":"selection","any":true}"#),
            CodeSurfaceEvent::Selection(true)
        );
        assert_eq!(
            event(r#"{"type":"blameRow","row":3}"#),
            CodeSurfaceEvent::BlameRow(3)
        );
        assert_eq!(
            event(r#"{"type":"resetConflicts"}"#),
            CodeSurfaceEvent::ResetConflicts
        );
    }

    #[test]
    fn named_values_round_trip() {
        for action in [HunkAction::Stage, HunkAction::Unstage, HunkAction::Discard] {
            let json =
                json!({ "type": "hunk", "revision": 4, "index": 2, "action": action_name(action) });
            assert_eq!(
                event(&json.to_string()),
                CodeSurfaceEvent::Hunk {
                    revision: 4,
                    index: 2,
                    action
                }
            );
        }
        for choice in [
            HunkChoice::Ours,
            HunkChoice::Theirs,
            HunkChoice::OursThenTheirs,
            HunkChoice::TheirsThenOurs,
        ] {
            let json = json!({ "type": "conflict", "index": 0, "choice": choice_name(choice) });
            assert_eq!(
                event(&json.to_string()),
                CodeSurfaceEvent::Conflict { index: 0, choice }
            );
        }
    }

    #[test]
    fn shortcuts_are_read() {
        for (name, expected) in [
            ("save", SurfaceShortcut::Save),
            ("closeTab", SurfaceShortcut::CloseTab),
            ("nextTab", SurfaceShortcut::NextTab),
            ("previousTab", SurfaceShortcut::PreviousTab),
            ("escape", SurfaceShortcut::Escape),
            ("agent", SurfaceShortcut::Agent),
            ("terminal", SurfaceShortcut::Terminal),
            ("train", SurfaceShortcut::Train),
            ("repositorySettings", SurfaceShortcut::RepositorySettings),
        ] {
            let json = json!({ "type": "shortcut", "name": name });
            assert_eq!(
                event(&json.to_string()),
                CodeSurfaceEvent::Shortcut(expected)
            );
        }
    }

    #[test]
    fn clipboard_requests_are_not_app_events() {
        assert_eq!(
            parse(r#"{"type":"copy","text":"t"}"#),
            Some(PageMessage::Copy("t".into()))
        );
        assert_eq!(
            parse(r#"{"type":"pasteRequest"}"#),
            Some(PageMessage::PasteRequest)
        );
    }

    #[test]
    fn unknown_messages_are_dropped() {
        for json in [
            "",
            "{}",
            r#"{"type":"quit"}"#,
            r#"{"type":"hunk","revision":1,"index":0,"action":"delete"}"#,
            r#"{"type":"hunk","revision":1,"index":-1,"action":"stage"}"#,
            r#"{"type":"shortcut","name":"x"}"#,
            r#"{"type":"conflict","index":0,"choice":"unresolved"}"#,
        ] {
            assert_eq!(parse(json), None, "{json}");
        }
    }

    #[test]
    fn text_survives_as_data() {
        let shown = encode(&CodeSurfaceCommand::Show(Box::new(CodeContent::Document(
            doc(),
        ))));
        assert_eq!(shown["content"]["kind"], "document");
        let back: Value = serde_json::from_str(&shown.to_string()).unwrap();
        assert_eq!(back["content"]["doc"]["text"], doc().text);
        assert_eq!(back["content"]["doc"]["readOnly"], true);
    }

    #[test]
    fn diffs_carry_their_hunks_and_options() {
        let shown = shown_as(&CodeContent::Diff(CodeDiff {
            key: "k".into(),
            revision: 1,
            path: "a.rs".into(),
            original: "a".into(),
            modified: "b".into(),
            side_by_side: true,
            full_file: false,
            hunks: vec![SurfaceHunk { index: 1, line: 7 }],
            actions: vec![HunkAction::Stage, HunkAction::Discard],
            guide_column: Some(80),
            trailing_whitespace: vec![3],
        }));
        assert_eq!(shown["sideBySide"], true);
        assert_eq!(shown["fullFile"], false);
        assert_eq!(shown["hunks"], json!([{ "index": 1, "line": 7 }]));
        assert_eq!(shown["actions"], json!(["stage", "discard"]));
        assert_eq!(shown["guideColumn"], 80);
        assert_eq!(shown["trailingWhitespace"], json!([3]));
    }

    #[test]
    fn blame_and_conflicts_are_written() {
        let blame = shown_as(&CodeContent::Blame(
            doc(),
            vec![SurfaceBlameLine {
                label: "abc Ann".into(),
                row: None,
                age: 4,
                uncommitted: false,
            }],
        ));
        assert_eq!(
            blame["lines"],
            json!([{ "label": "abc Ann", "row": null, "age": 4, "uncommitted": false }])
        );
        let conflicts = shown_as(&CodeContent::Conflicts(CodeConflicts {
            result: doc(),
            conflicts: vec![SurfaceConflict {
                ours: "a".into(),
                theirs: "b".into(),
                choice: HunkChoice::Unresolved,
            }],
            ours_label: "main".into(),
            theirs_label: "topic".into(),
            locked: false,
            edited: true,
        }));
        assert_eq!(conflicts["conflicts"][0]["choice"], "unresolved");
        assert_eq!(conflicts["oursLabel"], "main");
        assert_eq!(conflicts["edited"], true);
    }

    #[test]
    fn change_marks_count_lines_from_one() {
        let changes = cherry_git_domain::line_changes("a\nb\nc\n", "a\nB\nc\nd\n", None);
        let sent = encode(&CodeSurfaceCommand::MarkChanges {
            key: "k".into(),
            lines: 5,
            changes,
        });
        assert_eq!(sent["modified"], json!([2]));
        assert_eq!(sent["added"], json!([4]));
        assert_eq!(sent["deleted"], json!([]));
    }

    #[test]
    fn other_commands_are_written() {
        let theme = encode(&CodeSurfaceCommand::Theme(SurfaceTheme {
            dark: true,
            colors: vec![("fg".into(), "#ffffffff".into())],
            font_family: "Menlo".into(),
            font_size: 12.0,
        }));
        assert_eq!(theme["colors"], json!({ "fg": "#ffffffff" }));
        assert_eq!(theme["fontFamily"], "Menlo");
        let labels = encode(&CodeSurfaceCommand::Labels(vec![(
            "stage".into(),
            "Stage".into(),
        )]));
        assert_eq!(labels["labels"]["stage"], "Stage");
        for (edit, name) in [
            (EditCommand::Undo, "undo"),
            (EditCommand::Redo, "redo"),
            (EditCommand::Cut, "cut"),
            (EditCommand::Copy, "copy"),
            (EditCommand::Paste, "paste"),
        ] {
            assert_eq!(encode(&CodeSurfaceCommand::Edit(edit))["command"], name);
        }
        assert_eq!(
            encode(&CodeSurfaceCommand::Forget("k".into())),
            json!({ "type": "forget", "key": "k" })
        );
        assert_eq!(
            encode(&CodeSurfaceCommand::SendText("k".into())),
            json!({ "type": "sendText", "key": "k" })
        );
        assert_eq!(paste("x"), json!({ "type": "paste", "text": "x" }));
        assert_eq!(focus(), json!({ "type": "focus" }));
    }
}
