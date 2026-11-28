//! Code ownership from `git blame`: who last changed the current lines,
//! the bus factor, and the main owner of each top-level directory.

use std::collections::HashMap;

use crate::entities::insights::{BlameRecord, Identity};

/// Directories and authors kept in the lists.
const TOP: usize = 10;

/// The author owning most lines of a directory.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectoryOwner {
    /// Top-level directory (empty for files at the root).
    pub directory: String,
    /// Main owner.
    pub owner: Identity,
    /// Owner's share of the directory's lines, 0 to 1.
    pub share: f64,
    /// Lines in the directory.
    pub lines: u64,
}

/// Code ownership of the blamed files.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ownership {
    /// Files blamed.
    pub files: usize,
    /// Lines blamed.
    pub lines: u64,
    /// Authors and the lines they own, most first.
    pub authors: Vec<(Identity, u64)>,
    /// Fewest authors owning more than half of the lines (0 without lines).
    pub bus_factor: u32,
    /// Main owner of each top-level directory, biggest directories first.
    pub directories: Vec<DirectoryOwner>,
}

#[derive(Default)]
struct Lines {
    by_author: HashMap<String, (Identity, u64)>,
    total: u64,
}

impl Lines {
    fn add(&mut self, identity: &Identity, lines: u64) {
        self.total += lines;
        self.by_author
            .entry(identity.key())
            .or_insert_with(|| (identity.clone(), 0))
            .1 += lines;
    }

    fn ranked(self) -> Vec<(Identity, u64)> {
        let mut ranked: Vec<(Identity, u64)> = self.by_author.into_values().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
        ranked
    }
}

/// Summarizes who owns the lines of `blames`.
#[must_use]
pub fn ownership(blames: &[BlameRecord]) -> Ownership {
    let mut all = Lines::default();
    let mut directories: HashMap<String, Lines> = HashMap::new();
    for blame in blames {
        let directory = blame
            .path
            .split_once('/')
            .map_or(String::new(), |(first, _)| first.to_owned());
        let lines = directories.entry(directory).or_default();
        for (identity, count) in &blame.authors {
            all.add(identity, u64::from(*count));
            lines.add(identity, u64::from(*count));
        }
    }

    let total = all.total;
    let authors = all.ranked();
    let mut covered = 0_u64;
    let mut bus_factor = 0_u32;
    for (_, lines) in &authors {
        if covered * 2 > total {
            break;
        }
        covered += lines;
        bus_factor += 1;
    }

    let mut owners: Vec<DirectoryOwner> = directories
        .into_iter()
        .filter_map(|(directory, lines)| {
            let total = lines.total;
            let (owner, owned) = lines.ranked().into_iter().next()?;
            // Precision loss only matters beyond 2^52 lines.
            #[allow(clippy::cast_precision_loss)]
            let share = owned as f64 / total.max(1) as f64;
            Some(DirectoryOwner {
                directory,
                owner,
                share,
                lines: total,
            })
        })
        .collect();
    owners.sort_by(|a, b| {
        b.lines
            .cmp(&a.lines)
            .then_with(|| a.directory.cmp(&b.directory))
    });
    owners.truncate(TOP);

    Ownership {
        files: blames.len(),
        lines: total,
        authors: authors.into_iter().take(TOP).collect(),
        bus_factor,
        directories: owners,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blame(path: &str, authors: &[(&str, u32)]) -> BlameRecord {
        BlameRecord {
            path: path.to_owned(),
            authors: authors
                .iter()
                .map(|(email, lines)| (Identity::new(*email, *email), *lines))
                .collect(),
        }
    }

    #[test]
    fn ranks_owners_and_finds_the_bus_factor() {
        let blames = [
            blame("src/a.rs", &[("ada", 40), ("bob", 10)]),
            blame("src/b.rs", &[("bob", 30)]),
            blame("docs/x.md", &[("cy", 20)]),
            blame("README.md", &[("ada", 5)]),
        ];
        let ownership = ownership(&blames);
        assert_eq!(ownership.files, 4);
        assert_eq!(ownership.lines, 105);
        assert_eq!(ownership.authors[0], (Identity::new("ada", "ada"), 45));
        assert_eq!(ownership.authors[1], (Identity::new("bob", "bob"), 40));
        // Ada (45) alone is not more than half of 105; with Bob it is.
        assert_eq!(ownership.bus_factor, 2);
        let src = &ownership.directories[0];
        assert_eq!(src.directory, "src");
        assert_eq!(src.owner.name, "ada");
        assert_eq!(src.lines, 80);
        assert!((src.share - 0.5).abs() < 1e-9);
        assert_eq!(
            ownership.directories.last().map(|d| d.directory.as_str()),
            Some("")
        );
    }

    #[test]
    fn one_dominant_author_is_a_bus_factor_of_one() {
        let ownership = ownership(&[blame("a.rs", &[("ada", 90), ("bob", 10)])]);
        assert_eq!(ownership.bus_factor, 1);
    }

    #[test]
    fn nothing_blamed_has_no_owners() {
        let ownership = ownership(&[]);
        assert_eq!(ownership.bus_factor, 0);
        assert!(ownership.authors.is_empty());
        assert!(ownership.directories.is_empty());
    }
}
