//! Commit hygiene: message conventions, commit sizes, merges, and
//! signatures.

use std::collections::BTreeMap;

use super::ReportWindow;
use crate::entities::insights::{InsightData, SignatureState};

/// Upper bounds (inclusive) of the commit-size buckets, in changed lines;
/// a last bucket holds larger commits.
pub const COMMIT_SIZE_BUCKETS: [u64; 5] = [10, 50, 200, 500, 1_000];
/// Subjects longer than this are hard to read in one-line logs.
const SUBJECT_LIMIT: usize = 72;
/// Large commits kept in the list.
const TOP_LARGE: usize = 5;

/// Type of a Conventional Commits subject (`type(scope)!: summary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommitType {
    /// A new feature.
    Feat,
    /// A bug fix.
    Fix,
    /// Documentation.
    Docs,
    /// Formatting and style.
    Style,
    /// Restructuring without behavior change.
    Refactor,
    /// Performance.
    Perf,
    /// Tests.
    Test,
    /// Build system and dependencies.
    Build,
    /// Continuous integration.
    Ci,
    /// Maintenance.
    Chore,
    /// A revert.
    Revert,
}

/// The Conventional Commits type of `subject`, if it follows the
/// convention.
#[must_use]
pub fn commit_type_of(subject: &str) -> Option<CommitType> {
    let (head, _) = subject.split_once(':')?;
    let head = head.trim_end_matches('!');
    let kind = match head.split_once('(') {
        Some((kind, scope)) if scope.ends_with(')') => kind,
        Some(_) => return None,
        None => head,
    };
    Some(match kind.to_ascii_lowercase().as_str() {
        "feat" | "feature" => CommitType::Feat,
        "fix" | "bugfix" | "hotfix" => CommitType::Fix,
        "docs" | "doc" => CommitType::Docs,
        "style" => CommitType::Style,
        "refactor" => CommitType::Refactor,
        "perf" => CommitType::Perf,
        "test" | "tests" => CommitType::Test,
        "build" | "deps" => CommitType::Build,
        "ci" => CommitType::Ci,
        "chore" => CommitType::Chore,
        "revert" => CommitType::Revert,
        _ => return None,
    })
}

/// A commit that changed many lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LargeCommit {
    /// Full commit id.
    pub id: String,
    /// Subject line.
    pub subject: String,
    /// Lines added plus lines deleted.
    pub lines: u64,
}

/// Signature states of the newest commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SignatureSummary {
    /// Commits checked.
    pub sampled: u32,
    /// Good signatures.
    pub good: u32,
    /// Signed but not verifiable.
    pub unverified: u32,
    /// Bad signatures.
    pub bad: u32,
}

impl SignatureSummary {
    /// Commits with any signature.
    #[must_use]
    pub fn signed(&self) -> u32 {
        self.good + self.unverified + self.bad
    }
}

/// Commit hygiene in the report window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitQuality {
    /// Non-merge commits.
    pub commits: u32,
    /// Merge commits.
    pub merges: u32,
    /// Conventional commit types, most used first.
    pub types: Vec<(CommitType, u32)>,
    /// Commits following the Conventional Commits convention.
    pub conventional: u32,
    /// Commits per size bucket (see [`COMMIT_SIZE_BUCKETS`]).
    pub size_buckets: [u32; 6],
    /// Median changed lines per commit.
    pub median_lines: u64,
    /// Largest commits (over the last size bucket's bound), largest first.
    pub large_commits: Vec<LargeCommit>,
    /// Subjects longer than 72 characters.
    pub long_subjects: u32,
    /// Revert commits.
    pub reverts: u32,
    /// Work-in-progress and fixup commits (`wip`, `fixup!`, `squash!`).
    pub unfinished: u32,
    /// Signature states of the newest commits (any time).
    pub signatures: SignatureSummary,
}

impl CommitQuality {
    /// Commits of `kind`.
    #[must_use]
    pub fn count(&self, kind: CommitType) -> u32 {
        self.types
            .iter()
            .find(|(each, _)| *each == kind)
            .map_or(0, |(_, count)| *count)
    }
}

fn is_unfinished(subject: &str) -> bool {
    let lower = subject.trim_start().to_lowercase();
    lower.starts_with("fixup!")
        || lower.starts_with("squash!")
        || lower.starts_with("amend!")
        || lower == "wip"
        || lower.starts_with("wip ")
        || lower.starts_with("wip:")
        || lower.starts_with("[wip]")
}

fn bucket_of(lines: u64) -> usize {
    COMMIT_SIZE_BUCKETS
        .iter()
        .position(|&bound| lines <= bound)
        .unwrap_or(COMMIT_SIZE_BUCKETS.len())
}

/// Summarizes commit hygiene.
#[must_use]
pub fn commit_quality(data: &InsightData, window: &ReportWindow) -> CommitQuality {
    let mut quality = CommitQuality::default();
    let mut types: BTreeMap<CommitType, u32> = BTreeMap::new();
    let mut sizes = Vec::new();
    let mut large = Vec::new();
    for commit in window.commits(data) {
        if commit.is_merge() {
            quality.merges += 1;
            continue;
        }
        quality.commits += 1;
        let subject = commit.subject.as_str();
        let kind = commit_type_of(subject);
        if let Some(kind) = kind {
            quality.conventional += 1;
            *types.entry(kind).or_default() += 1;
        }
        if kind == Some(CommitType::Revert) || subject.starts_with("Revert \"") {
            quality.reverts += 1;
        }
        if subject.chars().count() > SUBJECT_LIMIT {
            quality.long_subjects += 1;
        }
        if is_unfinished(subject) {
            quality.unfinished += 1;
        }
        let lines = commit.lines_changed();
        quality.size_buckets[bucket_of(lines)] += 1;
        sizes.push(lines);
        if lines > COMMIT_SIZE_BUCKETS[COMMIT_SIZE_BUCKETS.len() - 1] {
            large.push(LargeCommit {
                id: commit.id.clone(),
                subject: commit.subject.clone(),
                lines,
            });
        }
    }
    sizes.sort_unstable();
    quality.median_lines = sizes
        .get(sizes.len().saturating_sub(1) / 2)
        .copied()
        .unwrap_or(0);
    large.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.id.cmp(&b.id)));
    large.truncate(TOP_LARGE);
    quality.large_commits = large;
    quality.types = types.into_iter().collect();
    quality
        .types
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    quality.signatures = signatures(&data.signatures);
    quality
}

fn signatures(states: &[SignatureState]) -> SignatureSummary {
    let mut summary = SignatureSummary {
        sampled: u32::try_from(states.len()).unwrap_or(u32::MAX),
        ..SignatureSummary::default()
    };
    for state in states {
        match state {
            SignatureState::Good => summary.good += 1,
            SignatureState::Unverified => summary.unverified += 1,
            SignatureState::Bad => summary.bad += 1,
            SignatureState::Unsigned => {}
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::test_support::{commit, days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    #[test]
    fn parses_conventional_commit_types() {
        assert_eq!(
            commit_type_of("feat: add dashboard"),
            Some(CommitType::Feat)
        );
        assert_eq!(
            commit_type_of("fix(git)!: parse dates"),
            Some(CommitType::Fix)
        );
        assert_eq!(commit_type_of("Docs: readme"), Some(CommitType::Docs));
        assert_eq!(
            commit_type_of("refactor!: drop api"),
            Some(CommitType::Refactor)
        );
        assert_eq!(commit_type_of("Add a feature"), None);
        assert_eq!(commit_type_of("note: something"), None);
        assert_eq!(commit_type_of("feat(broken: x"), None);
    }

    #[test]
    fn recognizes_unfinished_commits() {
        assert!(is_unfinished("fixup! feat: a"));
        assert!(is_unfinished("WIP"));
        assert!(is_unfinished("wip: trying"));
        assert!(is_unfinished("[WIP] parser"));
        assert!(!is_unfinished("wipe the cache"));
    }

    #[test]
    fn buckets_commits_by_changed_lines() {
        assert_eq!(bucket_of(0), 0);
        assert_eq!(bucket_of(10), 0);
        assert_eq!(bucket_of(11), 1);
        assert_eq!(bucket_of(1_000), 4);
        assert_eq!(bucket_of(1_001), 5);
    }

    #[test]
    fn summarizes_messages_sizes_and_merges() {
        let mut merge = commit("a@x", days_ago(1), "Merge branch 'x'", &[]);
        merge.parent_count = 2;
        let long = "x".repeat(80);
        let data = InsightData {
            commits: vec![
                merge,
                commit("a@x", days_ago(1), "feat: a", &[("a", 5, 0)]),
                commit("a@x", days_ago(2), "feat: b", &[("a", 30, 0)]),
                commit("a@x", days_ago(3), "fix: c", &[("a", 2000, 0)]),
                commit("a@x", days_ago(4), "Revert \"feat: b\"", &[("a", 0, 30)]),
                commit("a@x", days_ago(5), &long, &[("a", 1, 0)]),
                commit("a@x", days_ago(6), "fixup! feat: a", &[("a", 1, 1)]),
                commit("a@x", days_ago(300), "feat: old", &[]),
            ],
            signatures: vec![
                SignatureState::Good,
                SignatureState::Unverified,
                SignatureState::Unsigned,
                SignatureState::Bad,
            ],
            ..InsightData::default()
        };
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let quality = commit_quality(&data, &window);
        assert_eq!(quality.commits, 6);
        assert_eq!(quality.merges, 1);
        assert_eq!(quality.conventional, 3);
        assert_eq!(quality.count(CommitType::Feat), 2);
        assert_eq!(quality.count(CommitType::Fix), 1);
        assert_eq!(quality.count(CommitType::Docs), 0);
        assert_eq!(quality.types[0], (CommitType::Feat, 2));
        assert_eq!(quality.reverts, 1);
        assert_eq!(quality.long_subjects, 1);
        assert_eq!(quality.unfinished, 1);
        assert_eq!(quality.size_buckets, [3, 2, 0, 0, 0, 1]);
        assert_eq!(quality.median_lines, 5);
        assert_eq!(quality.large_commits.len(), 1);
        assert_eq!(quality.large_commits[0].lines, 2000);
        assert_eq!(quality.signatures.sampled, 4);
        assert_eq!(quality.signatures.signed(), 3);
        assert_eq!(quality.signatures.good, 1);
    }

    #[test]
    fn an_empty_window_has_no_median() {
        let data = InsightData::default();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let quality = commit_quality(&data, &window);
        assert_eq!(quality.median_lines, 0);
        assert_eq!(quality.commits, 0);
    }
}
