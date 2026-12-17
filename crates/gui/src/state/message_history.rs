//! Browsing earlier messages in the commit box and the agent chat's message
//! box, like a shell's command history: Up shows older messages, Down newer
//! ones, and going down past the newest brings back what the user had typed.
//!
//! Pure state; the controllers feed the messages in (commit messages from
//! git, chat messages from the conversation).

/// Past messages and where the user is in them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct MessageHistory {
    /// Messages, newest first, each once.
    entries: Vec<String>,
    /// Index of the entry shown; `None` while not browsing.
    position: Option<usize>,
    /// What the user had typed before browsing started.
    draft: String,
}

impl MessageHistory {
    /// Replaces the messages (newest first). Repeated messages are kept
    /// once, at their newest place. If they changed, browsing ends and the
    /// text shown stays as it is.
    pub fn set_entries(&mut self, messages: Vec<String>) {
        let mut entries: Vec<String> = Vec::with_capacity(messages.len());
        for message in messages {
            if !entries.contains(&message) {
                entries.push(message);
            }
        }
        if entries != self.entries {
            self.entries = entries;
            self.end_navigation();
        }
    }

    /// Whether an older message is shown instead of the user's own text.
    #[cfg(test)]
    pub fn is_navigating(&self) -> bool {
        self.position.is_some()
    }

    /// Stops browsing (the user edited the text, or it was replaced); the
    /// text shown becomes the user's own.
    pub fn end_navigation(&mut self) {
        self.position = None;
        self.draft.clear();
    }

    /// Steps to the next older message; `current` is the text shown, kept
    /// as the draft when browsing starts. `None` when there is no older
    /// message.
    pub fn older(&mut self, current: &str) -> Option<&str> {
        let next = match self.position {
            None => 0,
            Some(position) => position + 1,
        };
        let entry = self.entries.get(next)?;
        if self.position.is_none() {
            current.clone_into(&mut self.draft);
        }
        self.position = Some(next);
        Some(entry)
    }

    /// Steps to the next newer message, or past the newest back to the
    /// user's draft (which ends browsing). `None` while not browsing.
    pub fn newer(&mut self) -> Option<String> {
        match self.position? {
            0 => {
                let draft = std::mem::take(&mut self.draft);
                self.position = None;
                Some(draft)
            }
            position => {
                self.position = Some(position - 1);
                self.entries.get(position - 1).cloned()
            }
        }
    }
}

/// Byte offset `cursor` moved back to the nearest character boundary of
/// `text` (and into its range).
fn boundary(text: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

/// Whether the caret at byte offset `cursor` is on the first line of
/// `text` (Up then leaves the text rather than moving the caret).
pub(crate) fn on_first_line(text: &str, cursor: usize) -> bool {
    !text[..boundary(text, cursor)].contains('\n')
}

/// Whether the caret at byte offset `cursor` is on the last line of `text`.
pub(crate) fn on_last_line(text: &str, cursor: usize) -> bool {
    !text[boundary(text, cursor)..].contains('\n')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(messages: &[&str]) -> MessageHistory {
        let mut history = MessageHistory::default();
        history.set_entries(
            messages
                .iter()
                .map(|message| (*message).to_owned())
                .collect(),
        );
        history
    }

    #[test]
    fn up_walks_older_and_down_returns_to_the_draft() {
        let mut history = history(&["Third", "Second", "First"]);
        assert_eq!(history.older("typed"), Some("Third"));
        assert!(history.is_navigating());
        assert_eq!(history.older("Third"), Some("Second"));
        assert_eq!(history.older("Second"), Some("First"));
        assert_eq!(history.newer().as_deref(), Some("Second"));
        assert_eq!(history.newer().as_deref(), Some("Third"));
        assert_eq!(history.newer().as_deref(), Some("typed"));
        assert!(!history.is_navigating());
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn an_empty_draft_comes_back_empty() {
        let mut history = history(&["Only"]);
        assert_eq!(history.older(""), Some("Only"));
        assert_eq!(history.newer().as_deref(), Some(""));
    }

    #[test]
    fn the_oldest_message_is_the_end() {
        let mut history = history(&["Only"]);
        assert_eq!(history.older("draft"), Some("Only"));
        assert_eq!(history.older("Only"), None);
        // Still on the oldest; the draft is kept.
        assert_eq!(history.newer().as_deref(), Some("draft"));
    }

    #[test]
    fn without_messages_nothing_happens() {
        let mut history = MessageHistory::default();
        assert_eq!(history.older("draft"), None);
        assert!(!history.is_navigating());
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn ending_navigation_forgets_the_draft() {
        let mut history = history(&["Second", "First"]);
        history.older("draft");
        history.end_navigation();
        assert!(!history.is_navigating());
        assert_eq!(history.newer(), None);
        // Browsing again starts from the newest, keeping the new text.
        assert_eq!(history.older("edited"), Some("Second"));
        assert_eq!(history.newer().as_deref(), Some("edited"));
    }

    #[test]
    fn repeated_messages_are_listed_once() {
        let mut history = history(&["Fix", "Feature", "Fix", "Docs"]);
        assert_eq!(history.older(""), Some("Fix"));
        assert_eq!(history.older(""), Some("Feature"));
        assert_eq!(history.older(""), Some("Docs"));
        assert_eq!(history.older(""), None);
    }

    #[test]
    fn new_messages_end_navigation_but_the_same_ones_do_not() {
        let mut history = history(&["Second", "First"]);
        history.older("draft");
        history.set_entries(vec!["Second".into(), "First".into()]);
        assert!(history.is_navigating());
        history.set_entries(vec!["Third".into(), "Second".into(), "First".into()]);
        assert!(!history.is_navigating());
        assert_eq!(history.older("x"), Some("Third"));
    }

    #[test]
    fn caret_lines_follow_line_breaks() {
        let text = "one\ntwo\nthree";
        assert!(on_first_line(text, 0));
        assert!(on_first_line(text, 3));
        assert!(!on_first_line(text, 4));
        assert!(!on_last_line(text, 3));
        assert!(on_last_line(text, 8));
        assert!(on_last_line(text, text.len()));
        assert!(on_first_line("", 0) && on_last_line("", 0));
    }

    #[test]
    fn caret_offsets_inside_characters_or_past_the_end_are_safe() {
        let text = "שלום\nעולם";
        // Offset 1 is inside the first (two-byte) letter.
        assert!(on_first_line(text, 1));
        assert!(!on_last_line(text, 1));
        assert!(on_last_line(text, 1000));
        assert!(!on_first_line(text, 1000));
    }
}
