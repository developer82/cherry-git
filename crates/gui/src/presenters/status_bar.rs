//! Status bar presenter.

use cherry_git_application::{RepositorySize, SizeMetrics};
use cherry_git_domain::RepositorySnapshot;

use super::storage::display_size;
use super::toolbar::{branch_label, commits_to_pull, commits_to_push};
use crate::view_models::{RepositorySizeViewModel, SizeMetric, StatusBarViewModel};

/// Builds the status bar for the open repository, or an empty one when no
/// repository is open. The agent is a placeholder and always ready.
#[must_use]
pub fn present_status_bar(snapshot: Option<&RepositorySnapshot>) -> StatusBarViewModel {
    let Some(snapshot) = snapshot else {
        return StatusBarViewModel {
            agent_ready: true,
            ..StatusBarViewModel::default()
        };
    };
    StatusBarViewModel {
        repository_open: true,
        branch_name: branch_label(&snapshot.head),
        ahead: commits_to_push(snapshot),
        behind: commits_to_pull(snapshot),
        changed_files: snapshot.working_tree.changed,
        staged_files: snapshot.working_tree.staged,
        agent_ready: true,
    }
}

/// Marks the sizes in `metrics` as being measured, keeping sizes already
/// known (a refresh replaces them only once measured, so they do not
/// flicker), and hides the others.
pub fn sizes_calculating(view_model: &mut RepositorySizeViewModel, metrics: SizeMetrics) {
    fn calculating(metric: &mut SizeMetric, shown: bool) {
        if !shown {
            *metric = SizeMetric::Hidden;
        } else if !matches!(metric, SizeMetric::Known(_)) {
            *metric = SizeMetric::Calculating;
        }
    }
    calculating(&mut view_model.repository, metrics.repository);
    calculating(&mut view_model.directory, metrics.directory);
}

/// Sizes for a newly shown repository: `metrics` are being measured, the
/// others hidden.
#[must_use]
pub fn sizes_for_new_repository(metrics: SizeMetrics) -> RepositorySizeViewModel {
    let mut view_model = RepositorySizeViewModel::default();
    sizes_calculating(&mut view_model, metrics);
    view_model
}

/// Shows the measured sizes; sizes not measured are left as they are.
pub fn sizes_measured(view_model: &mut RepositorySizeViewModel, size: RepositorySize) {
    if let Some(bytes) = size.repository {
        view_model.repository = SizeMetric::Known(display_size(bytes));
    }
    if let Some(bytes) = size.directory {
        view_model.directory = SizeMetric::Known(display_size(bytes));
    }
}

/// Marks the sizes in `metrics` as unavailable after a failed measurement.
pub fn sizes_failed(view_model: &mut RepositorySizeViewModel, metrics: SizeMetrics) {
    if metrics.repository {
        view_model.repository = SizeMetric::Unavailable;
    }
    if metrics.directory {
        view_model.directory = SizeMetric::Unavailable;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::{
        FIXTURE_BRANCH, FIXTURE_CHANGED_FILES, FIXTURE_STAGED_FILES, fixture_snapshot,
    };

    #[test]
    fn status_bar_shows_repository_state() {
        let view_model = present_status_bar(Some(&fixture_snapshot()));
        assert!(view_model.repository_open);
        assert_eq!(view_model.branch_name, FIXTURE_BRANCH);
        assert_eq!(view_model.ahead, 1);
        assert_eq!(view_model.behind, 0);
        assert_eq!(view_model.changed_files, FIXTURE_CHANGED_FILES);
        assert_eq!(view_model.staged_files, FIXTURE_STAGED_FILES);
        assert!(view_model.agent_ready);
    }

    #[test]
    fn without_upstream_counts_are_zero() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = None;
        let view_model = present_status_bar(Some(&snapshot));
        assert_eq!((view_model.ahead, view_model.behind), (0, 0));
    }

    #[test]
    fn without_upstream_ahead_counts_unpublished_commits() {
        // Regression: the toolbar showed the commits to push while the
        // status bar showed 0 for a branch that was never pushed.
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = None;
        snapshot.unpublished_commits = Some(3);
        let view_model = present_status_bar(Some(&snapshot));
        assert_eq!((view_model.ahead, view_model.behind), (3, 0));
    }

    #[test]
    fn behind_counts_upstream_commits_missing_locally() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = Some(cherry_git_domain::AheadBehind {
            ahead: 2,
            behind: 5,
        });
        snapshot.unpublished_commits = Some(9);
        let view_model = present_status_bar(Some(&snapshot));
        assert_eq!((view_model.ahead, view_model.behind), (2, 5));
    }

    use crate::view_models::{DisplaySize, SizeUnit};

    const BOTH: SizeMetrics = SizeMetrics {
        repository: true,
        directory: true,
    };

    fn known(value: &str, unit: SizeUnit) -> SizeMetric {
        SizeMetric::Known(DisplaySize {
            value: value.into(),
            unit,
        })
    }

    #[test]
    fn new_repository_measures_shown_sizes_and_hides_the_others() {
        let view_model = sizes_for_new_repository(SizeMetrics {
            repository: true,
            directory: false,
        });
        assert_eq!(view_model.repository, SizeMetric::Calculating);
        assert_eq!(view_model.directory, SizeMetric::Hidden);
        assert_eq!(
            sizes_for_new_repository(SizeMetrics::default()),
            RepositorySizeViewModel::default()
        );
    }

    #[test]
    fn measured_sizes_are_formatted() {
        let mut view_model = sizes_for_new_repository(BOTH);
        sizes_measured(
            &mut view_model,
            RepositorySize {
                repository: Some(42 * 1024 * 1024),
                directory: Some(3 * 1024 * 1024 * 1024 / 2),
            },
        );
        assert_eq!(view_model.repository, known("42", SizeUnit::Megabytes));
        assert_eq!(view_model.directory, known("1.5", SizeUnit::Gigabytes));
    }

    #[test]
    fn refreshing_keeps_known_sizes_until_measured() {
        let mut view_model = sizes_for_new_repository(BOTH);
        sizes_measured(
            &mut view_model,
            RepositorySize {
                repository: Some(2048),
                directory: None,
            },
        );
        sizes_calculating(&mut view_model, BOTH);
        assert_eq!(view_model.repository, known("2.0", SizeUnit::Kilobytes));
        assert_eq!(view_model.directory, SizeMetric::Calculating);
        // Turning one off hides it even when known.
        sizes_calculating(
            &mut view_model,
            SizeMetrics {
                repository: false,
                directory: true,
            },
        );
        assert_eq!(view_model.repository, SizeMetric::Hidden);
    }

    #[test]
    fn failures_mark_only_the_measured_sizes() {
        let mut view_model = sizes_for_new_repository(SizeMetrics {
            repository: false,
            directory: true,
        });
        sizes_failed(
            &mut view_model,
            SizeMetrics {
                repository: false,
                directory: true,
            },
        );
        assert_eq!(view_model.repository, SizeMetric::Hidden);
        assert_eq!(view_model.directory, SizeMetric::Unavailable);
        // A failed size is measured again on refresh.
        sizes_calculating(&mut view_model, BOTH);
        assert_eq!(view_model.directory, SizeMetric::Calculating);
    }

    #[test]
    fn without_repository_nothing_is_shown() {
        let view_model = present_status_bar(None);
        assert!(!view_model.repository_open);
        assert_eq!(view_model.branch_name, "");
        assert!(view_model.agent_ready);
    }
}
