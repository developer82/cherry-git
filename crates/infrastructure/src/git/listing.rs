//! [`RepositoryListing`] for [`GitCli`].

use std::collections::BTreeSet;
use std::path::Path;

use cherry_git_application::{GitError, RepositoryListing};

use super::GitCli;

impl RepositoryListing for GitCli {
    fn list_files(&self, root: &Path) -> Result<Vec<String>, GitError> {
        let output = self.text(
            root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        )?;
        Ok(parse_listing(&output))
    }
}

/// The NUL-separated paths of `git ls-files -z`, once each (a file with
/// conflicts is listed once per stage).
fn parse_listing(output: &str) -> Vec<String> {
    output
        .split('\0')
        .filter(|path| !path.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_is_split_and_deduplicated() {
        assert_eq!(
            parse_listing("b.rs\0a b.txt\0b.rs\0\0"),
            vec!["a b.txt".to_owned(), "b.rs".to_owned()]
        );
        assert!(parse_listing("").is_empty());
    }
}
