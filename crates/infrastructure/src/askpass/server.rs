//! The app side of askpass: a loopback server answering helper requests.
//!
//! Thread ownership: one `askpass-server` thread owns the listener and
//! handles one request at a time (git asks one question at a time). The
//! prompt port is called on that thread and blocks until the user answers.

use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use cherry_git_application::{CredentialPrompt, CredentialRequest};

use super::protocol::{read_frame, write_frame};
use super::{AskpassEnvironment, classify_prompt};

/// How long a helper may take to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Bytes of randomness in a token.
const TOKEN_BYTES: usize = 32;

/// Answers askpass helper requests; see the module documentation. Stops
/// when dropped.
pub struct AskpassServer {
    address: SocketAddr,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for AskpassServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AskpassServer")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// A random token as hex.
fn new_token() -> io::Result<String> {
    let mut bytes = [0; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Compares in time independent of where the texts differ.
fn same_token(expected: &str, actual: &str) -> bool {
    expected.len() == actual.len()
        && expected
            .bytes()
            .zip(actual.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// Reads one request from `stream`, asks `prompt`, and replies.
fn handle(mut stream: TcpStream, token: &str, prompt: &dyn CredentialPrompt) -> io::Result<()> {
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    let sent_token = read_frame(&mut stream)?;
    let text = read_frame(&mut stream)?;
    let answer = if same_token(token, &sent_token) {
        let request = CredentialRequest {
            kind: classify_prompt(&text),
            prompt: text,
        };
        prompt.ask(&request)
    } else {
        tracing::warn!("askpass request with a wrong token refused");
        None
    };
    stream.write_all(&[u8::from(answer.is_some())])?;
    write_frame(&mut stream, answer.as_deref().unwrap_or_default())?;
    stream.flush()
}

impl AskpassServer {
    /// Starts listening on a free loopback port. `program` is the helper
    /// executable git runs (the app itself).
    ///
    /// # Errors
    ///
    /// An I/O error if no port or randomness is available, or the thread
    /// cannot start.
    pub fn start(
        prompt: Arc<dyn CredentialPrompt>,
        program: PathBuf,
    ) -> io::Result<(Self, AskpassEnvironment)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let token = new_token()?;
        let stopping = Arc::new(AtomicBool::new(false));
        let thread_stopping = Arc::clone(&stopping);
        let thread_token = token.clone();
        let thread = std::thread::Builder::new()
            .name("askpass-server".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if thread_stopping.load(Ordering::Relaxed) {
                        break;
                    }
                    let result =
                        stream.and_then(|stream| handle(stream, &thread_token, prompt.as_ref()));
                    if let Err(error) = result {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "askpass request failed"
                        );
                    }
                }
            })?;
        let environment = AskpassEnvironment {
            program,
            endpoint: address.to_string(),
            token,
        };
        Ok((
            Self {
                address,
                stopping,
                thread: Some(thread),
            },
            environment,
        ))
    }

    /// Stops the server and waits for its thread.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        // Wakes the blocking accept; failing means it already stopped.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for AskpassServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::Mutex;

    use cherry_git_application::CredentialKind;

    use super::super::client::request;
    use super::*;

    #[derive(Default)]
    struct FakePrompt {
        answer: Option<String>,
        asked: Mutex<Vec<CredentialRequest>>,
    }

    impl CredentialPrompt for FakePrompt {
        fn ask(&self, request: &CredentialRequest) -> Option<String> {
            self.asked.lock().unwrap().push(request.clone());
            self.answer.clone()
        }
    }

    fn start(answer: Option<&str>) -> (AskpassServer, AskpassEnvironment, Arc<FakePrompt>) {
        let prompt = Arc::new(FakePrompt {
            answer: answer.map(str::to_owned),
            ..FakePrompt::default()
        });
        let (server, environment) =
            AskpassServer::start(prompt.clone(), PathBuf::from("cherry-git")).unwrap();
        (server, environment, prompt)
    }

    #[test]
    fn answers_requests_with_the_users_answer() {
        let (mut server, environment, prompt) = start(Some("hunter2"));
        assert_eq!(environment.token.len(), TOKEN_BYTES * 2);
        assert!(format!("{server:?}").contains("127.0.0.1"));
        let answer = request(
            &environment.endpoint,
            &environment.token,
            "Password for 'https://x': ",
        )
        .unwrap();
        assert_eq!(answer.as_deref(), Some("hunter2"));
        let asked = prompt.asked.lock().unwrap().clone();
        assert_eq!(asked[0].kind, CredentialKind::Password);
        server.stop();
        server.stop();
    }

    #[test]
    fn cancelled_prompts_answer_nothing() {
        let (_server, environment, _) = start(None);
        let answer = request(&environment.endpoint, &environment.token, "Username: ").unwrap();
        assert_eq!(answer, None);
    }

    #[test]
    fn wrong_tokens_are_refused_without_asking() {
        let (_server, environment, prompt) = start(Some("secret"));
        let answer = request(&environment.endpoint, "wrong", "Password: ").unwrap();
        assert_eq!(answer, None);
        assert!(prompt.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn malformed_requests_are_dropped_and_the_server_continues() {
        let (_server, environment, _) = start(Some("ok"));
        let mut stream = TcpStream::connect(&environment.endpoint).unwrap();
        stream.write_all(&u32::MAX.to_be_bytes()).unwrap();
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        assert!(reply.is_empty());
        let answer = request(&environment.endpoint, &environment.token, "Password: ").unwrap();
        assert_eq!(answer.as_deref(), Some("ok"));
    }

    #[test]
    fn tokens_compare_exactly() {
        assert!(same_token("abc", "abc"));
        assert!(!same_token("abc", "abd"));
        assert!(!same_token("abc", "ab"));
        assert_ne!(new_token().unwrap(), new_token().unwrap());
    }
}
