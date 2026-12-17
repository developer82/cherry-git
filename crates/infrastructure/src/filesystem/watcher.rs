//! [`RepositoryWatcher`] backed by the OS file change notifications
//! (FSEvents on macOS, inotify on Linux, `ReadDirectoryChangesW` on
//! Windows) through the `notify` crate.
//!
//! Each watched repository has one notification watcher (on the working
//! tree, and on the git directory when it lives elsewhere) and one thread
//! that coalesces bursts of changes into single events. Both stop when the
//! [`WatchGuard`] is dropped. Changes of files git ignores (build output,
//! dependencies) are left out: nothing the app shows depends on them.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use cherry_git_application::{RepositoryWatcher, WatchError, WatchEvent, WatchGuard, WatchSink};
use notify::{EventKind, RecursiveMode, Watcher};

use super::ignored_paths::IgnoredPaths;
use crate::git::GitRunner;

/// How long the files must stay unchanged before a burst is reported.
const QUIET_PERIOD: Duration = Duration::from_millis(300);

/// Longest a burst waits to be reported while files keep changing (e.g. a
/// build writing output).
const MAX_DELAY: Duration = Duration::from_secs(2);

/// Most changed files collected before git is asked whether it ignores
/// them, so a burst of any size takes little memory.
const MAX_UNCHECKED: usize = 500;

/// Files in the git directory whose change means the history (or an
/// operation's state) may have changed.
const REPOSITORY_FILES: &[&str] = &[
    "HEAD",
    "packed-refs",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "REBASE_HEAD",
    "FETCH_HEAD",
];

/// Folders in the git directory whose contents mean the same.
const REPOSITORY_FOLDERS: &[&str] = &["refs", "rebase-merge", "rebase-apply", "sequencer"];

/// Watches repositories with the OS file change notifications.
#[derive(Debug, Clone, Copy, Default)]
pub struct NotifyRepositoryWatcher;

impl NotifyRepositoryWatcher {
    /// Creates the watcher.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

/// Where a repository's files are.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout {
    root: PathBuf,
    /// The git directory, and the common one of a linked worktree.
    git_dirs: Vec<PathBuf>,
}

impl RepositoryWatcher for NotifyRepositoryWatcher {
    fn watch(&self, root: &Path, sink: WatchSink) -> Result<WatchGuard, WatchError> {
        let layout = layout(root).map_err(|error| WatchError(error.to_string()))?;
        let (sender, receiver) = mpsc::channel();
        let classify_layout = layout.clone();
        let mut watcher = notify::recommended_watcher(
            move |result: notify::Result<notify::Event>| match result {
                Ok(event) => forward(&classify_layout, &event, &sender),
                Err(error) => tracing::debug!(%error, "file change notification failed"),
            },
        )
        .map_err(|error| WatchError(error.to_string()))?;
        watcher
            .watch(&layout.root, RecursiveMode::Recursive)
            .map_err(|error| WatchError(error.to_string()))?;
        for git_dir in &layout.git_dirs {
            if !git_dir.starts_with(&layout.root) {
                watcher
                    .watch(git_dir, RecursiveMode::Recursive)
                    .map_err(|error| WatchError(error.to_string()))?;
            }
        }
        let mut ignored = IgnoredPaths::new(GitRunner::new("git".into()), layout.root.clone());
        std::thread::Builder::new()
            .name("repository-watcher".into())
            .spawn(move || coalesce(&receiver, &sink, &mut ignored, QUIET_PERIOD, MAX_DELAY))
            .map_err(|error| WatchError(error.to_string()))?;
        tracing::debug!("watching the repository for changes");
        // Dropping the notification watcher drops its sender, which ends the
        // coalescing thread.
        Ok(WatchGuard::new(watcher))
    }
}

/// The repository's working tree and git directories, with symbolic links
/// resolved (notifications report resolved paths).
fn layout(root: &Path) -> std::io::Result<Layout> {
    let root = std::fs::canonicalize(root)?;
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        // A linked worktree or submodule: `.git` is a file naming the
        // git directory.
        let content = std::fs::read_to_string(&dot_git)?;
        let target = content
            .lines()
            .find_map(|line| line.strip_prefix("gitdir:"))
            .map(str::trim)
            .ok_or_else(|| std::io::Error::other("no gitdir line in .git"))?;
        std::fs::canonicalize(root.join(target))?
    };
    let mut git_dirs = vec![git_dir.clone()];
    if let Ok(common) = std::fs::read_to_string(git_dir.join("commondir")) {
        let common = std::fs::canonicalize(git_dir.join(common.trim()))?;
        if common != git_dir {
            git_dirs.push(common);
        }
    }
    Ok(Layout { root, git_dirs })
}

/// A change reported to the coalescing thread.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    /// A file or folder of the working tree; git may ignore it.
    File(PathBuf),
    /// One that certainly matters.
    Certain(WatchEvent),
}

/// Sends what `event` means for the repository, if anything.
fn forward(layout: &Layout, event: &notify::Event, sender: &Sender<Change>) {
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    for path in &event.paths {
        if let Some(change) = classify(layout, path) {
            // The receiver is gone only while the watch is being dropped.
            let _ = sender.send(change);
        }
    }
}

/// What a change of `path` means: `None` for files git keeps for itself
/// (objects, logs, lock files) and paths outside the repository.
fn classify(layout: &Layout, path: &Path) -> Option<Change> {
    if path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with(".lock"))
    {
        return None;
    }
    for git_dir in &layout.git_dirs {
        if let Ok(relative) = path.strip_prefix(git_dir) {
            return classify_git_file(relative).map(Change::Certain);
        }
    }
    if path == layout.root {
        return Some(Change::Certain(WatchEvent::WorkingTree));
    }
    path.starts_with(&layout.root)
        .then(|| Change::File(path.to_owned()))
}

fn classify_git_file(relative: &Path) -> Option<WatchEvent> {
    let mut components = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        });
    let first = components.next()?;
    // `info/exclude` changes which files are ignored.
    if relative == Path::new("index") || relative == Path::new("info/exclude") {
        Some(WatchEvent::WorkingTree)
    } else if REPOSITORY_FOLDERS.contains(&first)
        || (REPOSITORY_FILES.contains(&first) && components.next().is_none())
    {
        Some(WatchEvent::Repository)
    } else {
        None
    }
}

/// What the changes of one burst mean so far.
#[derive(Default)]
struct Burst {
    /// A change that certainly matters was seen.
    event: Option<WatchEvent>,
    /// Files changed, not yet checked for being ignored.
    files: HashSet<PathBuf>,
}

impl Burst {
    fn add(&mut self, change: Change, ignored: &mut IgnoredPaths) {
        match change {
            Change::Certain(event) => {
                // A change of the index, the patterns, or the checked-out
                // commit can change what is ignored.
                ignored.forget();
                if self.event != Some(WatchEvent::Repository) {
                    self.event = Some(event);
                }
            }
            Change::File(path) => {
                if path.file_name().is_some_and(|name| name == ".gitignore") {
                    ignored.forget();
                }
                // Once something matters, more files change nothing.
                if self.event.is_none() {
                    self.files.insert(path);
                    if self.files.len() >= MAX_UNCHECKED {
                        self.check(ignored);
                    }
                }
            }
        }
    }

    /// Finds out whether the files collected matter.
    fn check(&mut self, ignored: &mut IgnoredPaths) {
        let files = std::mem::take(&mut self.files);
        if self.event.is_none() && !files.is_empty() && !ignored.all_ignored(&files) {
            self.event = Some(WatchEvent::WorkingTree);
        }
    }
}

/// Reports bursts of changes from `receiver` to `sink`: once the changes
/// have paused for `quiet` (or kept coming for `max_delay`), one
/// `Repository` event if any change was one, otherwise one `WorkingTree`
/// event, or none when git ignores every changed file. Returns when the
/// sender is gone.
fn coalesce(
    receiver: &Receiver<Change>,
    sink: &WatchSink,
    ignored: &mut IgnoredPaths,
    quiet: Duration,
    max_delay: Duration,
) {
    let matters = |change: &Change, ignored: &IgnoredPaths| match change {
        Change::File(path) => !ignored.is_known(path),
        Change::Certain(_) => true,
    };
    while let Ok(first) = receiver.recv() {
        if !matters(&first, ignored) {
            continue;
        }
        let started = Instant::now();
        let mut burst = Burst::default();
        burst.add(first, ignored);
        let mut last = Instant::now();
        let finished = loop {
            // Ignored files that keep changing do not prolong the burst.
            let wait = quiet
                .saturating_sub(last.elapsed())
                .min(max_delay.saturating_sub(started.elapsed()));
            if wait.is_zero() {
                break false;
            }
            match receiver.recv_timeout(wait) {
                Ok(change) if matters(&change, ignored) => {
                    burst.add(change, ignored);
                    last = Instant::now();
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break false,
                Err(RecvTimeoutError::Disconnected) => break true,
            }
        };
        burst.check(ignored);
        if let Some(event) = burst.event {
            sink(event);
        }
        if finished {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn sample_layout() -> Layout {
        Layout {
            root: PathBuf::from("/work/repo"),
            git_dirs: vec![PathBuf::from("/work/repo/.git")],
        }
    }

    #[test]
    fn working_tree_files_and_the_index_are_working_tree_changes() {
        let layout = sample_layout();
        let classify = |path: &str| classify(&layout, Path::new(path));
        assert_eq!(
            classify("/work/repo/src/a.rs"),
            Some(Change::File("/work/repo/src/a.rs".into()))
        );
        assert_eq!(
            classify("/work/repo/.git/index"),
            Some(Change::Certain(WatchEvent::WorkingTree))
        );
        assert_eq!(
            classify("/work/repo/.git/info/exclude"),
            Some(Change::Certain(WatchEvent::WorkingTree))
        );
        assert_eq!(
            classify("/work/repo"),
            Some(Change::Certain(WatchEvent::WorkingTree))
        );
    }

    #[test]
    fn refs_head_and_operation_state_are_repository_changes() {
        let layout = sample_layout();
        let classify = |path: &str| classify(&layout, Path::new(path));
        for path in [
            "/work/repo/.git/HEAD",
            "/work/repo/.git/packed-refs",
            "/work/repo/.git/refs/heads/main",
            "/work/repo/.git/refs/tags/v1",
            "/work/repo/.git/MERGE_HEAD",
            "/work/repo/.git/rebase-merge/done",
        ] {
            assert_eq!(
                classify(path),
                Some(Change::Certain(WatchEvent::Repository)),
                "{path}"
            );
        }
    }

    #[test]
    fn git_internals_locks_and_outside_paths_are_ignored() {
        let layout = sample_layout();
        let classify = |path: &str| classify(&layout, Path::new(path));
        for path in [
            "/work/repo/.git/objects/ab/cdef",
            "/work/repo/.git/logs/HEAD",
            "/work/repo/.git/index.lock",
            "/work/repo/.git/refs/heads/main.lock",
            "/work/repo/.git/config",
            "/work/repo/.git/HEAD/odd",
            "/work/repo/.git",
            "/elsewhere/file",
            "/work/repo/src/a.rs.lock",
        ] {
            assert_eq!(classify(path), None, "{path}");
        }
    }

    #[test]
    fn linked_worktrees_use_both_git_directories() {
        let layout = Layout {
            root: PathBuf::from("/work/feature"),
            git_dirs: vec![
                PathBuf::from("/work/repo/.git/worktrees/feature"),
                PathBuf::from("/work/repo/.git"),
            ],
        };
        assert_eq!(
            classify(&layout, Path::new("/work/repo/.git/worktrees/feature/HEAD")),
            Some(Change::Certain(WatchEvent::Repository))
        );
        assert_eq!(
            classify(&layout, Path::new("/work/repo/.git/refs/heads/x")),
            Some(Change::Certain(WatchEvent::Repository))
        );
    }

    fn recorded() -> (Arc<Mutex<Vec<WatchEvent>>>, WatchSink) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = Arc::clone(&events);
        let sink: WatchSink = Box::new(move |event| sink_events.lock().unwrap().push(event));
        (events, sink)
    }

    /// Git cannot tell here, so every change matters.
    fn no_repository() -> IgnoredPaths {
        IgnoredPaths::new(
            GitRunner::new("cherry-git-no-such-git-binary".into()),
            "/work/repo".into(),
        )
    }

    /// What is reported for `files` changing in a repository that ignores
    /// `target/`, as one burst.
    fn reported(files: &[String]) -> Vec<WatchEvent> {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let git = GitRunner::new("git".into());
        assert!(git.run_raw(&root, ["init", "-q"]).unwrap().success());
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir(root.join("target")).unwrap();
        let (events, sink) = recorded();
        let (sender, receiver) = mpsc::channel();
        for file in files {
            sender.send(Change::File(root.join(file))).unwrap();
        }
        drop(sender);
        let minute = Duration::from_secs(60);
        coalesce(
            &receiver,
            &sink,
            &mut IgnoredPaths::new(git, root),
            minute,
            minute,
        );
        events.lock().unwrap().clone()
    }

    #[test]
    fn changes_of_ignored_files_are_not_reported() {
        let build: Vec<_> = (0..MAX_UNCHECKED * 3)
            .map(|index| format!("target/{index}.o"))
            .collect();
        assert_eq!(reported(&build), []);
        let mut with_source = build;
        with_source.push("src/a.rs".to_owned());
        assert_eq!(reported(&with_source), [WatchEvent::WorkingTree]);
        assert_eq!(
            reported(&[".gitignore".to_owned()]),
            [WatchEvent::WorkingTree]
        );
    }

    #[test]
    fn bursts_are_reported_once_repository_first() {
        let (events, sink) = recorded();
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Change::Certain(WatchEvent::WorkingTree))
            .unwrap();
        sender
            .send(Change::Certain(WatchEvent::Repository))
            .unwrap();
        sender
            .send(Change::Certain(WatchEvent::WorkingTree))
            .unwrap();
        drop(sender);
        // Long periods: only the closed channel ends the burst.
        coalesce(
            &receiver,
            &sink,
            &mut no_repository(),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        assert_eq!(*events.lock().unwrap(), [WatchEvent::Repository]);
    }

    #[test]
    fn working_tree_bursts_and_nothing_at_all() {
        let (events, sink) = recorded();
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Change::Certain(WatchEvent::WorkingTree))
            .unwrap();
        drop(sender);
        coalesce(
            &receiver,
            &sink,
            &mut no_repository(),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        let (sender, receiver) = mpsc::channel::<Change>();
        drop(sender);
        coalesce(
            &receiver,
            &sink,
            &mut no_repository(),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        assert_eq!(*events.lock().unwrap(), [WatchEvent::WorkingTree]);
    }

    #[test]
    fn a_pause_ends_a_burst() {
        let (events, sink) = recorded();
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Change::Certain(WatchEvent::WorkingTree))
            .unwrap();
        // Zero periods: each event is its own burst; the sender stays, so
        // the bursts end by the timeout, not the closed channel.
        let thread = std::thread::spawn(move || {
            coalesce(
                &receiver,
                &sink,
                &mut no_repository(),
                Duration::ZERO,
                Duration::ZERO,
            );
        });
        // Wait for the first report before sending the second event.
        let deadline = Instant::now() + Duration::from_secs(10);
        while events.lock().unwrap().is_empty() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        sender
            .send(Change::Certain(WatchEvent::Repository))
            .unwrap();
        drop(sender);
        thread.join().unwrap();
        assert_eq!(
            *events.lock().unwrap(),
            [WatchEvent::WorkingTree, WatchEvent::Repository]
        );
    }

    #[test]
    fn layout_reads_git_files_of_linked_worktrees() {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let main_git = base.join("main/.git");
        let worktree_git = main_git.join("worktrees/feature");
        std::fs::create_dir_all(&worktree_git).unwrap();
        std::fs::write(worktree_git.join("commondir"), "../..\n").unwrap();
        let worktree = base.join("feature");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", worktree_git.display()),
        )
        .unwrap();
        let layout = layout(&worktree).unwrap();
        assert_eq!(layout.root, worktree);
        assert_eq!(layout.git_dirs, [worktree_git, main_git]);

        std::fs::write(worktree.join(".git"), "nonsense\n").unwrap();
        assert!(layout_error(&worktree));
        assert!(layout_error(&base.join("missing")));
    }

    fn layout_error(root: &Path) -> bool {
        layout(root).is_err()
    }
}
