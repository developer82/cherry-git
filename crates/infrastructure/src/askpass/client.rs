//! The askpass helper side: runs in a short-lived process started by git
//! or ssh and forwards the prompt to the app.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::time::Duration;

use super::protocol::{read_frame, write_frame};
use super::{ENDPOINT_VARIABLE, TOKEN_VARIABLE};

/// How long to wait for the app to accept the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends `prompt` to the server at `endpoint` and returns the answer, or
/// `None` if the user cancelled.
///
/// # Errors
///
/// An I/O error if the server cannot be reached or answers malformed data.
pub fn request(endpoint: &str, token: &str, prompt: &str) -> io::Result<Option<String>> {
    let address = endpoint
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
    write_frame(&mut stream, token)?;
    write_frame(&mut stream, prompt)?;
    stream.flush()?;
    let mut answered = [0];
    stream.read_exact(&mut answered)?;
    let answer = read_frame(&mut stream)?;
    Ok((answered[0] == 1).then_some(answer))
}

/// Entry point of the helper: asks the app the prompt passed by git or ssh
/// (`prompt`, the first argument) and prints the answer. Exits with 1 when
/// cancelled or when the app cannot be reached, so git reports a failed
/// authentication instead of using an empty answer.
#[must_use]
pub fn run(prompt: &str) -> ExitCode {
    let endpoint = std::env::var(ENDPOINT_VARIABLE).unwrap_or_default();
    let token = std::env::var(TOKEN_VARIABLE).unwrap_or_default();
    if answer(&endpoint, &token, prompt, &mut io::stdout().lock()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Asks the server and writes the answer as one line to `output`; `false`
/// when cancelled, unreachable, or the answer cannot be written.
fn answer(endpoint: &str, token: &str, prompt: &str, output: &mut impl Write) -> bool {
    match request(endpoint, token, prompt) {
        Ok(Some(answer)) => writeln!(output, "{answer}")
            .and_then(|()| output.flush())
            .is_ok(),
        Ok(None) | Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use cherry_git_application::{CredentialPrompt, CredentialRequest};

    use crate::askpass::AskpassServer;

    struct Answer(Option<&'static str>);

    impl CredentialPrompt for Answer {
        fn ask(&self, _: &CredentialRequest) -> Option<String> {
            self.0.map(str::to_owned)
        }
    }

    #[test]
    fn unreachable_or_invalid_endpoints_fail() {
        assert!(request("not an address", "t", "p").is_err());
        let mut output = Vec::new();
        assert!(!answer("not an address", "t", "p", &mut output));
        assert!(output.is_empty());
    }

    #[test]
    fn answers_are_written_as_one_line() {
        let (_server, environment) =
            AskpassServer::start(Arc::new(Answer(Some("s3cret"))), "x".into()).unwrap();
        let mut output = Vec::new();
        assert!(answer(
            &environment.endpoint,
            &environment.token,
            "Password: ",
            &mut output
        ));
        assert_eq!(output, b"s3cret\n");
        let (_server, environment) =
            AskpassServer::start(Arc::new(Answer(None)), "x".into()).unwrap();
        let mut output = Vec::new();
        assert!(!answer(
            &environment.endpoint,
            &environment.token,
            "Username: ",
            &mut output
        ));
        assert!(output.is_empty());
    }
}
