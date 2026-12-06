//! Port for syntax highlighting the text of a file.

use cherry_git_domain::HighlightedLine;

use crate::ports::cancellation::CancellationToken;

/// Finds the language of a file and splits its lines into styled runs.
///
/// Implementations are CPU bound and may take a while on large files; run
/// them off the UI thread.
pub trait SyntaxHighlighter: Send + Sync {
    /// One highlighted line for each `\n`-separated line of `text` (the
    /// file at repository path `path`), or `None` when `cancel` was
    /// cancelled first. A file whose language is not recognized gets plain
    /// lines.
    fn highlight(
        &self,
        path: &str,
        text: &str,
        cancel: &CancellationToken,
    ) -> Option<Vec<HighlightedLine>>;
}
