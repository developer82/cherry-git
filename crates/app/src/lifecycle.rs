//! Startup / shutdown orchestration.

use std::process::ExitCode;

use cherry_git_shared::constants::APP_ID;

/// Converts the outcome of running the UI into a process exit code,
/// logging failures with their full error chain.
#[must_use]
pub fn exit_code<E: std::error::Error + 'static>(result: Result<(), E>) -> ExitCode {
    match result {
        Ok(()) => {
            tracing::info!(app = APP_ID, "shut down cleanly");
            ExitCode::SUCCESS
        }
        Err(error) => {
            tracing::error!(
                app = APP_ID,
                error = &error as &dyn std::error::Error,
                "fatal error"
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_maps_to_success_code() {
        assert_eq!(exit_code::<std::io::Error>(Ok(())), ExitCode::SUCCESS);
    }

    #[test]
    fn error_maps_to_failure_code() {
        let result: Result<(), _> = Err(std::io::Error::other("boom"));
        assert_eq!(exit_code(result), ExitCode::FAILURE);
    }
}
