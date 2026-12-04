//! Startup / shutdown orchestration.

use std::process::ExitCode;

use cherry_git_gui::RunOutcome;
use cherry_git_shared::constants::APP_ID;

/// Ends a UI run: when an update was installed, starts the new version
/// with `relaunch` (a failure is logged; the update is installed either
/// way and starts next time). Returns the run's own result.
pub fn finish_run<E, R: std::fmt::Display>(
    result: Result<RunOutcome, E>,
    relaunch: impl FnOnce() -> Result<(), R>,
) -> Result<(), E> {
    if matches!(result, Ok(RunOutcome::Relaunch)) {
        tracing::info!(app = APP_ID, "restarting into the installed update");
        if let Err(error) = relaunch() {
            tracing::error!(%error, "the updated application could not be started");
        }
    }
    result.map(|_| ())
}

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
    fn relaunches_only_after_an_installed_update() {
        let mut started = 0;
        let ok: Result<RunOutcome, std::io::Error> = Ok(RunOutcome::Exit);
        assert!(
            finish_run(ok, || -> Result<(), String> {
                started += 1;
                Ok(())
            })
            .is_ok()
        );
        assert_eq!(started, 0);

        let relaunch: Result<RunOutcome, std::io::Error> = Ok(RunOutcome::Relaunch);
        assert!(
            finish_run(relaunch, || -> Result<(), String> {
                started += 1;
                Err("gone".into())
            })
            .is_ok(),
            "a failed restart does not fail the run"
        );
        assert_eq!(started, 1);

        let failed: Result<RunOutcome, std::io::Error> = Err(std::io::Error::other("boom"));
        assert!(finish_run(failed, || -> Result<(), String> { Ok(()) }).is_err());
    }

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
