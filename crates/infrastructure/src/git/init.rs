//! [`RepositoryInitializer`] for [`GitCli`]: `git init`.

use std::path::Path;

use cherry_git_application::{GitError, RepositoryInitializer};

use super::GitCli;
use super::runner::RunOptions;

impl RepositoryInitializer for GitCli {
    fn initialize_repository(&self, folder: &Path) -> Result<(), GitError> {
        if !folder.is_dir() {
            return Err(GitError::MissingDirectory(folder.to_owned()));
        }
        let env = self.operation_env(false);
        self.runner.run_with(
            folder,
            ["init"],
            RunOptions {
                env: &env,
                ..RunOptions::default()
            },
        )?;
        Ok(())
    }
}
