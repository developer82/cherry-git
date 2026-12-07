//! How the file history screen shows a commit's version of a file, and
//! how far back its timeline reaches: the user's last choices.

use crate::services::file_timeline::TimelineRange;

/// What the file history screen shows for the selected commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileHistoryView {
    /// What the commit changed in the file.
    #[default]
    Diff,
    /// The whole file as it was after the commit.
    File,
    /// Who last changed each line, as of the commit.
    Blame,
}

/// The file history screen's remembered choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileHistoryPreference {
    /// What is shown for the selected commit.
    pub view: FileHistoryView,
    /// How far back the timeline reaches.
    pub timeline_range: TimelineRange,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_the_diff_and_the_whole_history() {
        let preference = FileHistoryPreference::default();
        assert_eq!(preference.view, FileHistoryView::Diff);
        assert_eq!(preference.timeline_range, TimelineRange::All);
    }
}
