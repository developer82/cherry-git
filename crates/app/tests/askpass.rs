//! End to end: git asks the `cherry-git` executable (as `GIT_ASKPASS`) for
//! credentials, and the helper gets them from the app's askpass server.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use cherry_git_application::{CredentialKind, CredentialPrompt, CredentialRequest};
use cherry_git_infrastructure::AskpassServer;

/// Answers user names with `ann` and passwords with `s3cret`, recording
/// what was asked.
#[derive(Default)]
struct FakePrompt(Mutex<Vec<CredentialRequest>>);

impl CredentialPrompt for FakePrompt {
    fn ask(&self, request: &CredentialRequest) -> Option<String> {
        self.0.lock().unwrap().push(request.clone());
        Some(match request.kind {
            CredentialKind::Username => "ann".to_owned(),
            _ => "s3cret".to_owned(),
        })
    }
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

#[test]
fn git_gets_credentials_from_the_app() {
    let prompt = Arc::new(FakePrompt::default());
    let helper = PathBuf::from(env!("CARGO_BIN_EXE_cherry-git"));
    let (_server, environment) = AskpassServer::start(Arc::clone(&prompt) as _, helper).unwrap();
    let mut command = Command::new("git");
    command
        .args(["credential", "fill"])
        // No credential helpers: git must ask.
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in environment.variables() {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("git runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"protocol=https\nhost=example.com\n\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "git failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("username=ann"), "{stdout}");
    assert!(stdout.contains("password=s3cret"), "{stdout}");
    let asked: Vec<CredentialKind> = prompt.0.lock().unwrap().iter().map(|r| r.kind).collect();
    assert_eq!(asked, [CredentialKind::Username, CredentialKind::Password]);
}
