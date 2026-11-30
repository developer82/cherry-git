//! What the user puts "in context" for the side agent, and how it is
//! described in the prompt.

use std::fmt::Write as _;

use crate::entities::change_details::{
    ChangeDetails, ChangeKind, ChangeTarget, DiffLine, DiffLineKind,
};

/// Most diff lines sent for one commit (or the working tree).
pub const MAX_DIFF_LINES_PER_ITEM: usize = 400;

/// Most diff lines sent with one message over all context items.
pub const MAX_DIFF_LINES_TOTAL: usize = 1_500;

/// Something the user pinned to the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ContextItem {
    /// A commit.
    Commit {
        /// Full commit id.
        id: String,
        /// Abbreviated id, shown on the chip.
        short_id: String,
        /// Commit subject, for the chip's tooltip.
        subject: String,
    },
    /// The uncommitted changes.
    WorkingTree,
    /// A branch (local or remote-tracking), by name.
    Branch(String),
    /// A file, by path relative to the repository root.
    File(String),
    /// The conflicts of an unfinished merge, rebase, or cherry-pick.
    Conflicts,
    /// A failed operation's error message.
    OperationError(String),
}

impl ContextItem {
    /// A short English label used in prompts and the transcript
    /// (the GUI shows its own, translated labels).
    #[must_use]
    pub fn prompt_label(&self) -> String {
        match self {
            Self::Commit { short_id, .. } => format!("commit {short_id}"),
            Self::WorkingTree => "uncommitted changes".to_owned(),
            Self::Branch(name) => format!("branch {name}"),
            Self::File(path) => format!("file {path}"),
            Self::Conflicts => "merge conflicts".to_owned(),
            Self::OperationError(_) => "failed operation".to_owned(),
        }
    }
}

/// A diff of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// Path relative to the repository root.
    pub path: String,
    /// The diff lines.
    pub lines: Vec<DiffLine>,
}

/// The material gathered for a commit or the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeMaterial {
    /// Summary and changed files.
    pub details: ChangeDetails,
    /// Full commit message (subject and body); empty for the working tree.
    pub message: String,
    /// Diffs of the changed files, in file order (may be partial).
    pub diffs: Vec<FileDiff>,
}

/// Turns the material of each context item into prompt text, capping the
/// diffs with [`MAX_DIFF_LINES_PER_ITEM`] and [`MAX_DIFF_LINES_TOTAL`].
#[derive(Debug)]
pub struct ContextRenderer {
    remaining_lines: usize,
}

impl Default for ContextRenderer {
    fn default() -> Self {
        Self {
            remaining_lines: MAX_DIFF_LINES_TOTAL,
        }
    }
}

impl ContextRenderer {
    /// Describes a commit or the working tree, with as much of the diff as
    /// the limits allow.
    pub fn render_change(&mut self, material: &ChangeMaterial) -> String {
        let details = &material.details;
        let mut text = String::new();
        match &details.target {
            ChangeTarget::Commit(id) => {
                let _ = writeln!(text, "<commit id=\"{id}\">");
                let _ = writeln!(
                    text,
                    "Author: {} <{}>",
                    details.author, details.author_email
                );
                let _ = writeln!(text, "Date: {}", details.date);
                if details.is_merge() {
                    let _ = writeln!(
                        text,
                        "Merge commit ({} parents; diff against the first parent)",
                        details.parent_count
                    );
                }
                let message = if material.message.trim().is_empty() {
                    details.subject.as_str()
                } else {
                    material.message.trim()
                };
                let _ = writeln!(text, "Message:\n{message}");
            }
            ChangeTarget::WorkingTree => {
                let _ = writeln!(text, "<uncommitted-changes>");
            }
            ChangeTarget::Comparison(id) => {
                let _ = writeln!(text, "<working-directory-comparison commit=\"{id}\">");
                let _ = writeln!(
                    text,
                    "Working directory (with untracked files) compared with commit {}: {}",
                    details.short_id, details.subject
                );
            }
            ChangeTarget::Stash(id) => {
                let _ = writeln!(text, "<stash id=\"{id}\">");
                let _ = writeln!(text, "Date: {}", details.date);
                let _ = writeln!(text, "Message: {}", details.subject);
            }
        }
        let _ = writeln!(
            text,
            "Changed files ({}, +{} -{}):",
            details.files.len(),
            details.additions(),
            details.deletions()
        );
        for file in &details.files {
            let kind = match file.kind {
                ChangeKind::Added => 'A',
                ChangeKind::Modified => 'M',
                ChangeKind::Deleted => 'D',
                ChangeKind::Renamed => 'R',
            };
            let _ = write!(text, "{kind} {}", file.path);
            if let Some(old) = &file.old_path {
                let _ = write!(text, " (from {old})");
            }
            let _ = writeln!(text, " +{} -{}", file.additions, file.deletions);
        }
        self.render_diffs(&mut text, &material.diffs);
        let close = match details.target {
            ChangeTarget::Commit(_) => "</commit>",
            ChangeTarget::WorkingTree => "</uncommitted-changes>",
            ChangeTarget::Stash(_) => "</stash>",
            ChangeTarget::Comparison(_) => "</working-directory-comparison>",
        };
        let _ = writeln!(text, "{close}");
        text
    }

    fn render_diffs(&mut self, text: &mut String, diffs: &[FileDiff]) {
        let total: usize = diffs.iter().map(|diff| diff.lines.len()).sum();
        if total == 0 {
            return;
        }
        let mut allowed = self.remaining_lines.min(MAX_DIFF_LINES_PER_ITEM);
        if allowed == 0 {
            let _ = writeln!(text, "(diff left out: size limit reached)");
            return;
        }
        let _ = writeln!(text, "Diff:");
        let mut sent = 0;
        for diff in diffs {
            if allowed == 0 {
                break;
            }
            let _ = writeln!(text, "--- {}", diff.path);
            for line in diff.lines.iter().take(allowed) {
                let marker = match line.kind {
                    DiffLineKind::Hunk => "",
                    DiffLineKind::Context => " ",
                    DiffLineKind::Added => "+",
                    DiffLineKind::Deleted => "-",
                };
                let _ = writeln!(text, "{marker}{}", line.text);
            }
            let used = diff.lines.len().min(allowed);
            allowed -= used;
            sent += used;
            self.remaining_lines -= used;
        }
        if sent < total {
            let _ = writeln!(text, "(diff cut off; read the repository for the rest)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::change_details::FileChange;

    fn line(kind: DiffLineKind, text: &str) -> DiffLine {
        DiffLine {
            kind,
            old_line: None,
            new_line: None,
            text: text.into(),
            crlf: false,
            missing_newline: false,
        }
    }

    fn material(target: ChangeTarget, lines: usize) -> ChangeMaterial {
        ChangeMaterial {
            details: ChangeDetails {
                target,
                short_id: "abc1234".into(),
                subject: "Fix it".into(),
                body: String::new(),
                author: "Ann".into(),
                author_email: "ann@example.com".into(),
                date: "2026-01-02".into(),
                parent_count: 1,
                files: vec![FileChange {
                    path: "src/new.rs".into(),
                    old_path: Some("src/old.rs".into()),
                    kind: ChangeKind::Renamed,
                    additions: 2,
                    deletions: 1,
                }],
            },
            message: String::new(),
            diffs: vec![FileDiff {
                path: "src/new.rs".into(),
                lines: (0..lines)
                    .map(|index| line(DiffLineKind::Added, &index.to_string()))
                    .collect(),
            }],
        }
    }

    #[test]
    fn labels_name_each_item() {
        let commit = ContextItem::Commit {
            id: "abcdef".into(),
            short_id: "abc".into(),
            subject: "s".into(),
        };
        assert_eq!(commit.prompt_label(), "commit abc");
        assert_eq!(
            ContextItem::WorkingTree.prompt_label(),
            "uncommitted changes"
        );
        assert_eq!(
            ContextItem::Branch("main".into()).prompt_label(),
            "branch main"
        );
        assert_eq!(ContextItem::File("a.rs".into()).prompt_label(), "file a.rs");
        assert_eq!(ContextItem::Conflicts.prompt_label(), "merge conflicts");
        assert_eq!(
            ContextItem::OperationError("x".into()).prompt_label(),
            "failed operation"
        );
    }

    #[test]
    fn commit_is_described_with_its_diff() {
        let mut material = material(ChangeTarget::Commit("abcdef0".into()), 0);
        material.details.parent_count = 2;
        material.message = "Fix it\n\nLonger body.".into();
        material.diffs[0].lines = vec![
            line(DiffLineKind::Hunk, "@@ -1 +1 @@"),
            line(DiffLineKind::Context, "same"),
            line(DiffLineKind::Deleted, "old"),
            line(DiffLineKind::Added, "new"),
        ];
        let text = ContextRenderer::default().render_change(&material);
        assert_eq!(
            text,
            "<commit id=\"abcdef0\">\nAuthor: Ann <ann@example.com>\nDate: 2026-01-02\n\
             Merge commit (2 parents; diff against the first parent)\n\
             Message:\nFix it\n\nLonger body.\nChanged files (1, +2 -1):\n\
             R src/new.rs (from src/old.rs) +2 -1\nDiff:\n--- src/new.rs\n@@ -1 +1 @@\n same\n-old\n+new\n</commit>\n"
        );
    }

    #[test]
    fn subject_is_used_without_message_and_working_tree_is_tagged() {
        let commit = ContextRenderer::default()
            .render_change(&material(ChangeTarget::Commit("c".into()), 0));
        assert!(commit.contains("Message:\nFix it\n"));
        assert!(!commit.contains("Diff:"));
        let tree =
            ContextRenderer::default().render_change(&material(ChangeTarget::WorkingTree, 1));
        assert!(tree.starts_with("<uncommitted-changes>\n"));
        assert!(tree.ends_with("</uncommitted-changes>\n"));
    }

    #[test]
    fn stash_is_tagged_with_its_message() {
        let stash = ContextRenderer::default()
            .render_change(&material(ChangeTarget::Stash("5ta5h".into()), 0));
        assert!(stash.starts_with("<stash id=\"5ta5h\">\nDate: 2026-01-02\nMessage: Fix it\n"));
        assert!(stash.ends_with("</stash>\n"));
    }

    #[test]
    fn comparison_names_the_commit_compared_with() {
        let comparison = ContextRenderer::default()
            .render_change(&material(ChangeTarget::Comparison("abc1234ff".into()), 0));
        assert!(comparison.starts_with(
            "<working-directory-comparison commit=\"abc1234ff\">\n\
             Working directory (with untracked files) compared with commit abc1234: Fix it\n"
        ));
        assert!(comparison.ends_with("</working-directory-comparison>\n"));
    }

    #[test]
    fn diffs_are_capped_per_item_and_in_total() {
        let mut renderer = ContextRenderer::default();
        let first = renderer.render_change(&material(ChangeTarget::WorkingTree, 1_000));
        assert_eq!(first.matches("\n+").count(), MAX_DIFF_LINES_PER_ITEM);
        assert!(first.contains("(diff cut off"));
        for _ in 0..2 {
            renderer.render_change(&material(ChangeTarget::WorkingTree, 1_000));
        }
        let fourth = renderer.render_change(&material(ChangeTarget::WorkingTree, 1_000));
        assert_eq!(
            fourth.matches("\n+").count(),
            MAX_DIFF_LINES_TOTAL - 3 * MAX_DIFF_LINES_PER_ITEM
        );
        let fifth = renderer.render_change(&material(ChangeTarget::WorkingTree, 10));
        assert!(fifth.contains("(diff left out: size limit reached)"));
    }
}
