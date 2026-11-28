//! Who contributed: commits and lines per author.

use std::collections::HashMap;

use super::ReportWindow;
use crate::entities::insights::{Identity, InsightData};

/// One author's contributions in the report window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contributor {
    /// The author (as named in their newest commit).
    pub identity: Identity,
    /// Commits in the window.
    pub commits: u32,
    /// Lines added in the window.
    pub lines_added: u64,
    /// Lines deleted in the window.
    pub lines_deleted: u64,
    /// Their first loaded commit (Unix seconds), at any time.
    pub first_commit: i64,
    /// Their newest commit (Unix seconds), at any time.
    pub last_commit: i64,
}

/// Contributors in the report window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Contributors {
    /// Authors with commits in the window, most commits first.
    pub ranked: Vec<Contributor>,
    /// Distinct authors in the whole loaded history.
    pub all_time: usize,
    /// Authors with commits in the window.
    pub active: usize,
    /// Authors whose first commit is in the window.
    pub newcomers: usize,
    /// Commits in the window whose committer is not their author
    /// (rebased, cherry-picked, or applied by someone else).
    pub committed_by_others: u32,
}

#[derive(Default)]
struct Tally {
    identity: Identity,
    commits: u32,
    lines_added: u64,
    lines_deleted: u64,
    first_commit: i64,
    last_commit: i64,
    first_in_window: bool,
}

/// Summarizes who made the commits.
#[must_use]
pub fn contributors(data: &InsightData, window: &ReportWindow) -> Contributors {
    let mut tallies: HashMap<String, Tally> = HashMap::new();
    let mut committed_by_others = 0_u32;
    for commit in &data.commits {
        let tally = tallies.entry(commit.author.key()).or_insert_with(|| Tally {
            identity: commit.author.clone(),
            first_commit: commit.authored.unix,
            last_commit: commit.authored.unix,
            ..Tally::default()
        });
        if commit.authored.unix > tally.last_commit {
            tally.last_commit = commit.authored.unix;
            tally.identity = commit.author.clone();
        }
        if commit.authored.unix <= tally.first_commit {
            tally.first_commit = commit.authored.unix;
            tally.first_in_window = window.contains(commit);
        }
        if !window.contains(commit) {
            continue;
        }
        tally.commits += 1;
        tally.lines_added += commit.lines_added();
        tally.lines_deleted += commit.lines_deleted();
        if !commit
            .committer_email
            .trim()
            .eq_ignore_ascii_case(commit.author.email.trim())
        {
            committed_by_others += 1;
        }
    }

    let all_time = tallies.len();
    let newcomers = tallies
        .values()
        .filter(|tally| tally.first_in_window)
        .count();
    let mut ranked: Vec<Contributor> = tallies
        .into_values()
        .filter(|tally| tally.commits > 0)
        .map(|tally| Contributor {
            identity: tally.identity,
            commits: tally.commits,
            lines_added: tally.lines_added,
            lines_deleted: tally.lines_deleted,
            first_commit: tally.first_commit,
            last_commit: tally.last_commit,
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.commits
            .cmp(&a.commits)
            .then_with(|| (b.lines_added + b.lines_deleted).cmp(&(a.lines_added + a.lines_deleted)))
            .then_with(|| a.identity.name.cmp(&b.identity.name))
    });
    Contributors {
        active: ranked.len(),
        ranked,
        all_time,
        newcomers,
        committed_by_others,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::test_support::{commit, days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    fn data() -> InsightData {
        let mut rebased = commit("bob@x", days_ago(2), "rebased", &[("b.rs", 1, 1)]);
        rebased.committer_email = "ada@x".to_owned();
        InsightData {
            commits: vec![
                commit("ADA@x", days_ago(1), "a", &[("a.rs", 10, 2)]),
                rebased,
                commit("ada@x", days_ago(3), "b", &[("a.rs", 5, 5)]),
                commit("bob@x", days_ago(100), "old", &[("b.rs", 50, 0)]),
                commit("cy@x", days_ago(200), "gone", &[]),
            ],
            ..InsightData::default()
        }
    }

    #[test]
    fn ranks_authors_by_commits_in_the_window() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let result = contributors(&data, &window);
        assert_eq!(result.all_time, 3);
        assert_eq!(result.active, 2);
        let ada = &result.ranked[0];
        assert_eq!(ada.identity.email, "ADA@x");
        assert_eq!(ada.commits, 2);
        assert_eq!(ada.lines_added, 15);
        assert_eq!(ada.lines_deleted, 7);
        assert_eq!(result.ranked[1].identity.email, "bob@x");
        assert_eq!(result.ranked[1].first_commit, days_ago(100));
        assert_eq!(result.ranked[1].last_commit, days_ago(2));
    }

    #[test]
    fn counts_newcomers_and_commits_applied_by_others() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let result = contributors(&data, &window);
        // Ada's first commit is in the window; Bob's is not.
        assert_eq!(result.newcomers, 1);
        assert_eq!(result.committed_by_others, 1);
    }

    #[test]
    fn an_empty_history_has_no_contributors() {
        let data = InsightData::default();
        let window = ReportWindow::new(InsightRange::All, now(), &data);
        assert_eq!(contributors(&data, &window), Contributors::default());
    }
}
