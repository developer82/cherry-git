//! The Push to… dialog's form: which remote branch a push goes to. Plain
//! values only; the operation controller owns the form and shows its
//! [`PushToViewModel`] after each change.

use cherry_git_application::{PushDestination, PushTargets, RemoteBranchRef};
use cherry_git_domain::RepositorySnapshot;

use crate::presenters::operations::branch_name_problem;
use crate::view_models::{BranchNameProblem, PushToViewModel};

/// What the user has entered in the Push to… dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushToForm {
    branch: String,
    remotes: Vec<String>,
    /// Remote branches known as of the last fetch.
    known: Vec<RemoteBranchRef>,
    upstream: Option<RemoteBranchRef>,
    remote_index: usize,
    name: String,
    /// The user typed a name, so it filters the list (the proposed or
    /// picked name does not: the other branches stay in view).
    filtering: bool,
    /// Whether to track the destination, once the user chose.
    track: Option<bool>,
}

/// The branches `snapshot` knows on its remotes, without the symbolic
/// `<remote>/HEAD` entries.
fn known_branches(snapshot: &RepositorySnapshot) -> Vec<RemoteBranchRef> {
    snapshot
        .remote_branches
        .iter()
        .filter_map(|branch| RemoteBranchRef::from_tracking_name(&branch.name, &snapshot.remotes))
        .filter(|branch| branch.branch != "HEAD")
        .collect()
}

impl PushToForm {
    /// The form for pushing local branch `branch`, proposing the default of
    /// `targets` (else the first remote and the branch's own name). `None`
    /// without a remote.
    #[must_use]
    pub fn new(snapshot: &RepositorySnapshot, branch: &str, targets: PushTargets) -> Option<Self> {
        let first = snapshot.remotes.first()?;
        let proposed = targets.default.unwrap_or_else(|| RemoteBranchRef {
            remote: first.clone(),
            branch: branch.to_owned(),
        });
        let remote_index = snapshot
            .remotes
            .iter()
            .position(|remote| *remote == proposed.remote)
            .unwrap_or_default();
        Some(Self {
            branch: branch.to_owned(),
            remotes: snapshot.remotes.clone(),
            known: known_branches(snapshot),
            upstream: targets.upstream,
            remote_index,
            name: proposed.branch,
            filtering: false,
            track: None,
        })
    }

    /// The local branch to push.
    #[must_use]
    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// Takes over the remote branches of a newer `snapshot`.
    pub fn refresh(&mut self, snapshot: &RepositorySnapshot) {
        self.known = known_branches(snapshot);
    }

    /// The user picked the remote at `index`; the name is kept.
    pub fn select_remote(&mut self, index: usize) {
        if index < self.remotes.len() {
            self.remote_index = index;
            self.filtering = false;
        }
    }

    /// The user typed `name`.
    pub fn edit_name(&mut self, name: &str) {
        name.clone_into(&mut self.name);
        self.filtering = true;
    }

    /// The user picked the branch at `row` of the list.
    pub fn pick(&mut self, row: usize) {
        if let Some(name) = self.rows().into_iter().nth(row) {
            self.name = name;
            self.filtering = false;
        }
    }

    /// The user chose whether to track the destination.
    pub fn set_track(&mut self, track: bool) {
        self.track = Some(track);
    }

    fn target(&self) -> RemoteBranchRef {
        RemoteBranchRef {
            remote: self.remotes[self.remote_index].clone(),
            branch: self.name.clone(),
        }
    }

    /// Names of the branches on the chosen remote.
    fn on_remote(&self) -> impl Iterator<Item = &str> {
        let remote = self.remotes[self.remote_index].as_str();
        self.known
            .iter()
            .filter(move |branch| branch.remote == remote)
            .map(|branch| branch.branch.as_str())
    }

    /// The branches listed: those containing the typed text, ignoring case.
    fn rows(&self) -> Vec<String> {
        let wanted = if self.filtering {
            self.name.to_lowercase()
        } else {
            String::new()
        };
        self.on_remote()
            .filter(|name| name.to_lowercase().contains(&wanted))
            .map(str::to_owned)
            .collect()
    }

    /// The existing branch that keeps the name from being created: git
    /// cannot have both `a` and `a/b`.
    fn clash(&self) -> Option<&str> {
        let inside = |inner: &str, outer: &str| {
            inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        self.on_remote()
            .find(|name| inside(name, &self.name) || inside(&self.name, name))
    }

    /// Whether the chosen remote branch exists, as of the last fetch.
    fn exists(&self) -> bool {
        self.on_remote().any(|name| name == self.name)
    }

    fn problem(&self) -> BranchNameProblem {
        match branch_name_problem(&self.name, None) {
            BranchNameProblem::None if !self.exists() && self.clash().is_some() => {
                BranchNameProblem::Clashes
            }
            problem => problem,
        }
    }

    /// Whether the destination is the branch already tracked.
    #[must_use]
    pub fn is_upstream(&self) -> bool {
        self.upstream.as_ref() == Some(&self.target())
    }

    /// Whether tracking the destination is asked for. Unless the user
    /// chose, only a branch that tracks nothing starts tracking, so a
    /// one-off push does not redirect later ones.
    fn tracks(&self) -> bool {
        self.track.unwrap_or(self.upstream.is_none())
    }

    /// Where to push, or `None` while the name cannot be used.
    #[must_use]
    pub fn destination(&self) -> Option<PushDestination> {
        (self.problem() == BranchNameProblem::None).then(|| {
            let target = self.target();
            PushDestination {
                remote: target.remote,
                branch: target.branch,
                set_upstream: !self.is_upstream() && self.tracks(),
            }
        })
    }

    /// Whether pushing creates the remote branch.
    #[must_use]
    pub fn creates(&self) -> bool {
        self.problem() == BranchNameProblem::None && !self.exists()
    }

    /// What the dialog shows.
    #[must_use]
    pub fn view(&self) -> PushToViewModel {
        PushToViewModel {
            branch: self.branch.clone(),
            remotes: self.remotes.clone(),
            remote_index: self.remote_index,
            name: self.name.clone(),
            rows: self.rows(),
            branch_count: self.on_remote().count(),
            problem: self.problem(),
            clash: self.clash().unwrap_or_default().to_owned(),
            target: self.target().display_name(),
            creates: self.creates(),
            can_track: !self.is_upstream(),
            track: self.tracks(),
        }
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::RemoteBranch;

    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;

    fn target(remote: &str, branch: &str) -> RemoteBranchRef {
        RemoteBranchRef {
            remote: remote.into(),
            branch: branch.into(),
        }
    }

    /// Remotes `origin` and `team/fork` (a name containing `/`).
    fn snapshot() -> RepositorySnapshot {
        let mut snapshot = fixture_snapshot();
        snapshot.remotes = vec!["origin".into(), "team/fork".into()];
        for name in ["origin/HEAD", "team/fork/main", "team/fork/release/1.1"] {
            snapshot.remote_branches.push(RemoteBranch {
                name: name.into(),
                tip: "1".into(),
            });
        }
        snapshot
    }

    /// `main`, tracking `origin/main`.
    fn tracking() -> PushToForm {
        let upstream = Some(target("origin", "main"));
        PushToForm::new(
            &snapshot(),
            "main",
            PushTargets {
                default: upstream.clone(),
                upstream,
            },
        )
        .unwrap()
    }

    #[test]
    fn proposes_the_default_and_lists_every_branch_of_its_remote() {
        let view = tracking().view();
        assert_eq!(view.remotes, ["origin", "team/fork"]);
        assert_eq!((view.remote_index, view.name.as_str()), (0, "main"));
        // Not filtered by the proposed name, and without `origin/HEAD`.
        assert_eq!(view.rows, ["develop", "feature/agent-panel", "main"]);
        assert_eq!(view.target, "origin/main");
        assert!(!view.creates);
        assert!(!view.can_track, "already tracked");
        assert_eq!(view.problem, BranchNameProblem::None);
    }

    #[test]
    fn without_a_default_the_first_remote_and_own_name_are_proposed() {
        let form = PushToForm::new(&snapshot(), "topic", PushTargets::default()).unwrap();
        assert_eq!(form.branch(), "topic");
        let view = form.view();
        assert_eq!(view.target, "origin/topic");
        assert!(view.creates && view.can_track && view.track);
        let mut none = snapshot();
        none.remotes.clear();
        assert_eq!(
            PushToForm::new(&none, "topic", PushTargets::default()),
            None
        );
    }

    #[test]
    fn typing_filters_and_picking_shows_every_branch_again() {
        let mut form = tracking();
        form.edit_name("DEV");
        assert_eq!(form.view().rows, ["develop"]);
        form.pick(7);
        assert_eq!(form.view().name, "DEV", "no such row");
        form.pick(0);
        let view = form.view();
        assert_eq!(view.name, "develop");
        assert_eq!(view.rows.len(), 3);
        assert_eq!(view.branch_count, 3);
    }

    #[test]
    fn changing_the_remote_keeps_the_name() {
        let mut form = tracking();
        form.select_remote(9);
        assert_eq!(form.view().remote_index, 0);
        form.select_remote(1);
        let view = form.view();
        assert_eq!(view.target, "team/fork/main");
        assert_eq!(view.rows, ["main", "release/1.1"]);
        assert!(!view.creates);
        assert!(view.can_track);
    }

    #[test]
    fn tracking_changes_only_when_asked_or_when_nothing_is_tracked() {
        let mut form = tracking();
        assert!(!form.destination().unwrap().set_upstream);
        form.edit_name("release/2");
        assert!(!form.destination().unwrap().set_upstream);
        form.set_track(true);
        assert!(form.destination().unwrap().set_upstream);
        // The choice stays, but the upstream itself is never set again.
        form.edit_name("main");
        assert!(!form.destination().unwrap().set_upstream);

        let mut fresh = PushToForm::new(&snapshot(), "topic", PushTargets::default()).unwrap();
        assert!(fresh.destination().unwrap().set_upstream);
        fresh.set_track(false);
        fresh.edit_name("other");
        assert!(!fresh.destination().unwrap().set_upstream);
    }

    #[test]
    fn unusable_names_have_no_destination() {
        let mut form = tracking();
        for (name, problem) in [
            ("", BranchNameProblem::Empty),
            ("a b", BranchNameProblem::InvalidCharacter),
            ("develop/x", BranchNameProblem::Clashes),
            ("feature", BranchNameProblem::Clashes),
        ] {
            form.edit_name(name);
            assert_eq!(form.view().problem, problem, "{name:?}");
            assert_eq!(form.destination(), None);
            assert!(!form.creates());
        }
        assert_eq!(form.view().clash, "feature/agent-panel");
        form.edit_name("features");
        assert!(form.creates(), "only whole folder names clash");
    }

    #[test]
    fn a_newer_snapshot_updates_the_known_branches() {
        let mut form = tracking();
        form.edit_name("new");
        assert!(form.creates());
        let mut newer = snapshot();
        newer.remote_branches.push(RemoteBranch {
            name: "origin/new".into(),
            tip: "1".into(),
        });
        form.refresh(&newer);
        assert!(!form.creates());
    }
}
