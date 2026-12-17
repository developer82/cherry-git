//! Integration tests for `NotifyRepositoryWatcher` with the real OS file
//! change notifications, in temporary repositories. Events are awaited on a
//! channel with a generous timeout (no sleeps).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use cherry_git_application::{RepositoryWatcher, WatchEvent};
use cherry_git_infrastructure::NotifyRepositoryWatcher;
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(20);

fn repository() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let status = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q", "-b", "main"])
        .status()
        .unwrap();
    assert!(status.success());
    (dir, root)
}

/// Waits for a `wanted` event (bursts from setting up the repository may
/// arrive first).
fn next_event(events: &mpsc::Receiver<WatchEvent>, wanted: WatchEvent) -> bool {
    let deadline = std::time::Instant::now() + TIMEOUT;
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match events.recv_timeout(left) {
            Ok(event) if event == wanted => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

fn watch(
    root: &Path,
) -> (
    cherry_git_application::WatchGuard,
    mpsc::Receiver<WatchEvent>,
) {
    let (sender, receiver) = mpsc::channel();
    let guard = NotifyRepositoryWatcher::new()
        .watch(
            root,
            Box::new(move |event| {
                let _ = sender.send(event);
            }),
        )
        .expect("watching starts");
    (guard, receiver)
}

#[test]
fn edited_files_are_reported_as_working_tree_changes() {
    let (_dir, root) = repository();
    let (_guard, events) = watch(&root);
    fs::write(root.join("notes.txt"), "hello\n").unwrap();
    assert!(next_event(&events, WatchEvent::WorkingTree));
}

#[test]
fn new_branches_are_reported_as_repository_changes() {
    let (_dir, root) = repository();
    let (_guard, events) = watch(&root);
    fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
    fs::write(root.join(".git/refs/heads/topic"), "0".repeat(40) + "\n").unwrap();
    assert!(next_event(&events, WatchEvent::Repository));
}

#[test]
fn dropping_the_guard_stops_reporting() {
    let (_dir, root) = repository();
    let (guard, events) = watch(&root);
    drop(guard);
    // The sink (and its sender) go with the coalescing thread.
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        match events.recv_timeout(Duration::from_millis(100)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => assert!(std::time::Instant::now() < deadline, "still watching"),
        }
    }
}

#[test]
fn folders_that_are_not_repositories_are_refused() {
    let dir = TempDir::new().unwrap();
    let result = NotifyRepositoryWatcher::new().watch(dir.path(), Box::new(|_| {}));
    assert!(result.is_err());
}

#[test]
fn ignored_files_are_not_reported() {
    let (_dir, root) = repository();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    fs::create_dir(root.join("target")).unwrap();
    let (guard, events) = watch(&root);
    // Setting up may still be reported; the file after it ends that.
    fs::write(root.join("first.txt"), "1").unwrap();
    assert!(next_event(&events, WatchEvent::WorkingTree));
    while events.recv_timeout(Duration::from_secs(1)).is_ok() {}
    for index in 0..20 {
        fs::write(root.join(format!("target/{index}.o")), "x").unwrap();
    }
    assert!(
        events.recv_timeout(Duration::from_secs(2)).is_err(),
        "build output is no change"
    );
    fs::write(root.join("second.txt"), "2").unwrap();
    assert!(next_event(&events, WatchEvent::WorkingTree));
    drop(guard);
}
