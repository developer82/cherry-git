//! Tag folders: a user-made, nested grouping of tags shared through the
//! repository's `.gitconfig`.
//!
//! Stored as:
//!
//! ```ini
//! [cherrygit-tags]
//!     folder = "Releases"
//!     folder = "Releases/2026"
//! [cherrygit-tag-folder "Releases/2026"]
//!     tag = "v2026.1"
//!     pattern = "v2026.*"
//! ```
//!
//! A tag is shown in the folder it was explicitly put in. Otherwise it goes
//! to the deepest folder whose pattern matches it (earliest folder on a
//! tie), otherwise it stays at the top of the Tags section. Entries for tags
//! this clone does not have are kept: another clone may have them.

use std::collections::HashSet;
use std::fmt;

use crate::value_objects::glob::Glob;

/// Section listing every folder, so empty folders exist.
pub const TAG_FOLDERS_SECTION: &str = "cherrygit-tags";
/// Section (with the folder path as subsection) holding a folder's tags.
pub const TAG_FOLDER_SECTION: &str = "cherrygit-tag-folder";
/// Longest folder name, in characters.
pub const MAX_FOLDER_NAME_CHARS: usize = 100;
/// Deepest nesting allowed.
pub const MAX_FOLDER_DEPTH: usize = 8;

/// Why a text cannot be a folder name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderNameProblem {
    /// The name is empty.
    Empty,
    /// The name has a `/`, `"`, `\`, or control character.
    InvalidCharacter,
    /// The name starts or ends with whitespace.
    SurroundingSpace,
    /// The name is longer than [`MAX_FOLDER_NAME_CHARS`].
    TooLong,
}

impl fmt::Display for FolderNameProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "folder name is empty",
            Self::InvalidCharacter => "folder name contains /, \", \\ or a control character",
            Self::SurroundingSpace => "folder name starts or ends with a space",
            Self::TooLong => "folder name is too long",
        })
    }
}

impl std::error::Error for FolderNameProblem {}

/// Checks a single folder name (one path segment).
///
/// # Errors
///
/// The first rule `name` breaks.
pub fn validate_folder_name(name: &str) -> Result<(), FolderNameProblem> {
    if name.is_empty() {
        return Err(FolderNameProblem::Empty);
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '"' | '\\'))
    {
        return Err(FolderNameProblem::InvalidCharacter);
    }
    if name.trim() != name {
        return Err(FolderNameProblem::SurroundingSpace);
    }
    if name.chars().count() > MAX_FOLDER_NAME_CHARS {
        return Err(FolderNameProblem::TooLong);
    }
    Ok(())
}

/// Why a folder operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagFolderError {
    /// The new name is not valid.
    InvalidName(FolderNameProblem),
    /// The folder (or the target parent) does not exist.
    NotFound,
    /// A sibling already has that name.
    AlreadyExists,
    /// A folder cannot move into itself or one of its subfolders.
    IntoItself,
    /// The folder would be nested deeper than [`MAX_FOLDER_DEPTH`].
    TooDeep,
}

impl fmt::Display for TagFolderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(problem) => problem.fmt(formatter),
            Self::NotFound => formatter.write_str("folder not found"),
            Self::AlreadyExists => formatter.write_str("a folder with that name already exists"),
            Self::IntoItself => {
                formatter.write_str("a folder cannot move into itself or its subfolders")
            }
            Self::TooDeep => formatter.write_str("folders are nested too deeply"),
        }
    }
}

impl std::error::Error for TagFolderError {}

impl From<FolderNameProblem> for TagFolderError {
    fn from(problem: FolderNameProblem) -> Self {
        Self::InvalidName(problem)
    }
}

/// A folder's location: its names from the top, e.g. `["Releases", "2026"]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FolderPath(Vec<String>);

impl FolderPath {
    /// A path from already-validated segments.
    ///
    /// # Errors
    ///
    /// A segment is not a valid folder name, or there are none.
    pub fn new(segments: Vec<String>) -> Result<Self, FolderNameProblem> {
        if segments.is_empty() {
            return Err(FolderNameProblem::Empty);
        }
        for segment in &segments {
            validate_folder_name(segment)?;
        }
        Ok(Self(segments))
    }

    /// Parses `a/b/c`.
    ///
    /// # Errors
    ///
    /// A segment is not a valid folder name.
    pub fn parse(text: &str) -> Result<Self, FolderNameProblem> {
        Self::new(text.split('/').map(str::to_owned).collect())
    }

    /// The folder's own name.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.last().map_or("", String::as_str)
    }

    /// The names from the top.
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.0
    }

    /// Nesting level: 0 for a top-level folder.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.0.len() - 1
    }

    /// The containing folder, or `None` at the top level.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        (self.0.len() > 1).then(|| Self(self.0[..self.0.len() - 1].to_vec()))
    }

    /// The subfolder `name` of this folder (`name` must be valid).
    #[must_use]
    pub fn child(&self, name: &str) -> Self {
        let mut segments = self.0.clone();
        segments.push(name.to_owned());
        Self(segments)
    }

    /// Whether `self` is `other` or inside it.
    #[must_use]
    pub fn is_within(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }

    fn top(name: &str) -> Self {
        Self(vec![name.to_owned()])
    }

    /// `self` with the prefix `from` replaced by `to` (or dropped when `to`
    /// is `None`).
    fn rebase(&self, from: &Self, to: Option<&Self>) -> Self {
        let mut segments = to.map(|to| to.0.clone()).unwrap_or_default();
        segments.extend_from_slice(&self.0[from.0.len()..]);
        Self(segments)
    }
}

impl fmt::Display for FolderPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.join("/"))
    }
}

/// One folder and what it holds directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagFolder {
    /// Where the folder is.
    pub path: FolderPath,
    /// Tags whose names match this glob go here unless explicitly filed.
    pub pattern: Option<String>,
    /// Tags explicitly filed here, in the order they were added.
    pub tags: Vec<String>,
}

impl TagFolder {
    fn new(path: FolderPath) -> Self {
        Self {
            path,
            pattern: None,
            tags: Vec::new(),
        }
    }
}

/// Every tag folder of a repository. Parents always exist and always come
/// before their children.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFolderTree {
    folders: Vec<TagFolder>,
}

impl TagFolderTree {
    /// The folders, parents before children.
    #[must_use]
    pub fn folders(&self) -> &[TagFolder] {
        &self.folders
    }

    /// Whether there are no folders.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// The folder at `path`.
    #[must_use]
    pub fn folder(&self, path: &FolderPath) -> Option<&TagFolder> {
        self.folders.iter().find(|folder| &folder.path == path)
    }

    fn index(&self, path: &FolderPath) -> Option<usize> {
        self.folders.iter().position(|folder| &folder.path == path)
    }

    /// The folders directly inside `parent` (`None`: top level), in order.
    #[must_use]
    pub fn children(&self, parent: Option<&FolderPath>) -> Vec<&TagFolder> {
        self.folders
            .iter()
            .filter(|folder| folder.path.parent().as_ref() == parent)
            .collect()
    }

    /// Creates folder `name` inside `parent` (`None`: top level).
    ///
    /// # Errors
    ///
    /// Invalid name, missing parent, duplicate sibling, or too deep.
    pub fn create(
        &mut self,
        parent: Option<&FolderPath>,
        name: &str,
    ) -> Result<FolderPath, TagFolderError> {
        validate_folder_name(name)?;
        let path = match parent {
            Some(parent) => {
                if self.index(parent).is_none() {
                    return Err(TagFolderError::NotFound);
                }
                parent.child(name)
            }
            None => FolderPath::top(name),
        };
        if path.depth() >= MAX_FOLDER_DEPTH {
            return Err(TagFolderError::TooDeep);
        }
        if self.index(&path).is_some() {
            return Err(TagFolderError::AlreadyExists);
        }
        self.folders.push(TagFolder::new(path.clone()));
        Ok(path)
    }

    /// Renames the folder at `path`; its subfolders follow.
    ///
    /// # Errors
    ///
    /// Invalid name, missing folder, or a sibling already has `name`.
    pub fn rename(&mut self, path: &FolderPath, name: &str) -> Result<FolderPath, TagFolderError> {
        validate_folder_name(name)?;
        if self.index(path).is_none() {
            return Err(TagFolderError::NotFound);
        }
        let renamed = match path.parent() {
            Some(parent) => parent.child(name),
            None => FolderPath::top(name),
        };
        if &renamed == path {
            return Ok(renamed);
        }
        if self.index(&renamed).is_some() {
            return Err(TagFolderError::AlreadyExists);
        }
        for folder in &mut self.folders {
            if folder.path.is_within(path) {
                folder.path = folder.path.rebase(path, Some(&renamed));
            }
        }
        Ok(renamed)
    }

    /// Moves the folder at `path` into `new_parent` (`None`: top level).
    ///
    /// # Errors
    ///
    /// Missing folder or parent, moving into itself, a sibling with the same
    /// name, or too deep.
    pub fn move_folder(
        &mut self,
        path: &FolderPath,
        new_parent: Option<&FolderPath>,
    ) -> Result<FolderPath, TagFolderError> {
        if self.index(path).is_none() {
            return Err(TagFolderError::NotFound);
        }
        if let Some(parent) = new_parent {
            if parent.is_within(path) {
                return Err(TagFolderError::IntoItself);
            }
            if self.index(parent).is_none() {
                return Err(TagFolderError::NotFound);
            }
        }
        let moved = match new_parent {
            Some(parent) => parent.child(path.name()),
            None => FolderPath::top(path.name()),
        };
        if &moved == path {
            return Ok(moved);
        }
        if self.index(&moved).is_some() {
            return Err(TagFolderError::AlreadyExists);
        }
        let deepest = self
            .folders
            .iter()
            .filter(|folder| folder.path.is_within(path))
            .map(|folder| folder.path.depth() - path.depth())
            .max()
            .unwrap_or(0);
        if moved.depth() + deepest >= MAX_FOLDER_DEPTH {
            return Err(TagFolderError::TooDeep);
        }
        for folder in &mut self.folders {
            if folder.path.is_within(path) {
                folder.path = folder.path.rebase(path, Some(&moved));
            }
        }
        self.restore_parent_order();
        Ok(moved)
    }

    /// Deletes the folder at `path`. Its tags and subfolders move up to its
    /// parent (tags at the top level are simply unfiled); a subfolder whose
    /// name is taken there is merged into the existing one. Never deletes a
    /// git tag.
    ///
    /// # Errors
    ///
    /// The folder does not exist.
    pub fn delete(&mut self, path: &FolderPath) -> Result<(), TagFolderError> {
        let index = self.index(path).ok_or(TagFolderError::NotFound)?;
        let removed = self.folders.remove(index);
        let parent = path.parent();
        if let Some(parent) = &parent
            && let Some(parent_index) = self.index(parent)
        {
            let tags = &mut self.folders[parent_index].tags;
            for tag in removed.tags {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        let descendants: Vec<TagFolder> = {
            let (inside, outside): (Vec<_>, Vec<_>) = std::mem::take(&mut self.folders)
                .into_iter()
                .partition(|folder| folder.path.is_within(path));
            self.folders = outside;
            inside
        };
        for mut folder in descendants {
            folder.path = folder.path.rebase(path, parent.as_ref());
            if let Some(existing) = self.index(&folder.path) {
                let target = &mut self.folders[existing];
                for tag in folder.tags {
                    if !target.tags.contains(&tag) {
                        target.tags.push(tag);
                    }
                }
                if target.pattern.is_none() {
                    target.pattern = folder.pattern;
                }
            } else {
                self.folders.push(folder);
            }
        }
        self.restore_parent_order();
        Ok(())
    }

    /// Files `tag` explicitly into `folder`, or unfiles it (`None`) so it
    /// returns to the top level (or to a matching pattern folder).
    ///
    /// # Errors
    ///
    /// The folder does not exist.
    pub fn file_tag(
        &mut self,
        tag: &str,
        folder: Option<&FolderPath>,
    ) -> Result<(), TagFolderError> {
        let target = match folder {
            Some(path) => Some(self.index(path).ok_or(TagFolderError::NotFound)?),
            None => None,
        };
        for folder in &mut self.folders {
            folder.tags.retain(|name| name != tag);
        }
        if let Some(index) = target {
            self.folders[index].tags.push(tag.to_owned());
        }
        Ok(())
    }

    /// Sets or clears the folder's pattern (blank text clears it).
    ///
    /// # Errors
    ///
    /// The folder does not exist.
    pub fn set_pattern(
        &mut self,
        path: &FolderPath,
        pattern: Option<&str>,
    ) -> Result<(), TagFolderError> {
        let index = self.index(path).ok_or(TagFolderError::NotFound)?;
        self.folders[index].pattern = pattern
            .map(str::trim)
            .filter(|pattern| !pattern.is_empty())
            .map(str::to_owned);
        Ok(())
    }

    /// Where each of `tags` is shown: its folder, or `None` for the top
    /// level.
    #[must_use]
    pub fn resolve<'a>(&self, tags: &[&'a str]) -> Vec<(&'a str, Option<FolderPath>)> {
        let patterns: Vec<(usize, &FolderPath, Glob)> = self
            .folders
            .iter()
            .enumerate()
            .filter_map(|(order, folder)| {
                folder
                    .pattern
                    .as_deref()
                    .map(|pattern| (order, &folder.path, Glob::new(pattern)))
            })
            .collect();
        tags.iter()
            .map(|&tag| {
                let explicit = self
                    .folders
                    .iter()
                    .find(|folder| folder.tags.iter().any(|name| name == tag))
                    .map(|folder| folder.path.clone());
                let folder = explicit.or_else(|| {
                    patterns
                        .iter()
                        .filter(|(_, _, glob)| glob.matches(tag))
                        // Deepest wins; on a tie the earliest folder.
                        .max_by_key(|(order, path, _)| (path.depth(), std::cmp::Reverse(*order)))
                        .map(|(_, path, _)| (*path).clone())
                });
                (tag, folder)
            })
            .collect()
    }

    /// How many filed tag names are not in `existing`.
    #[must_use]
    pub fn missing_tag_count(&self, existing: &HashSet<&str>) -> usize {
        self.folders
            .iter()
            .flat_map(|folder| &folder.tags)
            .filter(|tag| !existing.contains(tag.as_str()))
            .count()
    }

    /// Removes filed tag names that are not in `existing` (inside `scope`
    /// and its subfolders, or everywhere for `None`); returns how many.
    pub fn prune_missing(&mut self, existing: &HashSet<&str>, scope: Option<&FolderPath>) -> usize {
        let mut removed = 0;
        for folder in &mut self.folders {
            if scope.is_some_and(|scope| !folder.path.is_within(scope)) {
                continue;
            }
            let before = folder.tags.len();
            folder.tags.retain(|tag| existing.contains(tag.as_str()));
            removed += before - folder.tags.len();
        }
        removed
    }

    /// Stable order that keeps every parent before its children while
    /// otherwise preserving the current order.
    fn restore_parent_order(&mut self) {
        let mut ordered: Vec<TagFolder> = Vec::with_capacity(self.folders.len());
        let mut remaining = std::mem::take(&mut self.folders);
        while !remaining.is_empty() {
            let before = remaining.len();
            let mut index = 0;
            while index < remaining.len() {
                let ready = remaining[index]
                    .path
                    .parent()
                    .is_none_or(|parent| ordered.iter().any(|folder| folder.path == parent));
                if ready {
                    ordered.push(remaining.remove(index));
                } else {
                    index += 1;
                }
            }
            if remaining.len() == before {
                // Orphans cannot happen through the API; keep them anyway.
                ordered.append(&mut remaining);
            }
        }
        self.folders = ordered;
    }

    /// Reads the tree from `.gitconfig` entries as `git config --list`
    /// prints them (`section.subsection.name`, section and name lowercase).
    /// Invalid folder paths are skipped; missing parents are created.
    #[must_use]
    pub fn from_config_entries<'a, I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let mut tree = Self::default();
        let folder_key = format!("{TAG_FOLDERS_SECTION}.folder");
        let folder_prefix = format!("{TAG_FOLDER_SECTION}.");
        for (key, value) in entries {
            if key.eq_ignore_ascii_case(&folder_key) {
                if let Ok(path) = FolderPath::parse(value) {
                    tree.ensure(&path);
                }
            } else if let Some(rest) = strip_prefix_ignore_case(key, &folder_prefix)
                && let Some((subsection, name)) = rest.rsplit_once('.')
                && let Ok(path) = FolderPath::parse(subsection)
            {
                let Some(index) = tree.ensure(&path) else {
                    continue;
                };
                let folder = &mut tree.folders[index];
                match name.to_ascii_lowercase().as_str() {
                    "tag" if !value.is_empty() && !folder.tags.iter().any(|t| t == value) => {
                        folder.tags.push(value.to_owned());
                    }
                    "pattern" if !value.trim().is_empty() => {
                        folder.pattern = Some(value.trim().to_owned());
                    }
                    _ => {}
                }
            }
        }
        // A tag filed in more than one folder stays in the first only.
        let mut seen = HashSet::new();
        for folder in &mut tree.folders {
            folder.tags.retain(|tag| seen.insert(tag.clone()));
        }
        tree
    }

    /// Creates `path` and its missing ancestors; returns its index.
    fn ensure(&mut self, path: &FolderPath) -> Option<usize> {
        if path.depth() >= MAX_FOLDER_DEPTH {
            return None;
        }
        for length in 1..=path.segments().len() {
            let prefix = FolderPath(path.segments()[..length].to_vec());
            if self.index(&prefix).is_none() {
                self.folders.push(TagFolder::new(prefix));
            }
        }
        self.index(path)
    }

    /// The `.gitconfig` text for the tree (sections in tree order), empty
    /// when there are no folders.
    #[must_use]
    pub fn to_config_text(&self) -> String {
        if self.folders.is_empty() {
            return String::new();
        }
        let mut text = format!("[{TAG_FOLDERS_SECTION}]\n");
        for folder in &self.folders {
            text.push_str(&format!("\tfolder = {}\n", quote(&folder.path.to_string())));
        }
        for folder in &self.folders {
            if folder.tags.is_empty() && folder.pattern.is_none() {
                continue;
            }
            // Folder names cannot contain `"` or `\`, so no escaping needed.
            text.push_str(&format!("[{TAG_FOLDER_SECTION} \"{}\"]\n", folder.path));
            if let Some(pattern) = &folder.pattern {
                text.push_str(&format!("\tpattern = {}\n", quote(pattern)));
            }
            for tag in &folder.tags {
                text.push_str(&format!("\ttag = {}\n", quote(tag)));
            }
        }
        text
    }

    /// `gitconfig` (the text of a shared `.gitconfig`) with its tag-folder
    /// sections replaced by this tree. Every other line is kept as written;
    /// the tree's sections go at the end.
    #[must_use]
    pub fn write_into(&self, gitconfig: &str) -> String {
        let mut kept: Vec<&str> = Vec::new();
        let mut dropping = false;
        for line in gitconfig.lines() {
            if let Some(section) = section_name(line) {
                dropping = section == TAG_FOLDERS_SECTION || section == TAG_FOLDER_SECTION;
            }
            if !dropping {
                kept.push(line);
            }
        }
        while kept.last().is_some_and(|line| line.trim().is_empty()) {
            kept.pop();
        }
        let mut text = kept.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&self.to_config_text());
        text
    }
}

/// The lowercase section name if `line` is a section header
/// (`[section]`, `[section "sub"]`, or the old `[section.sub]`).
fn section_name(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix('[')?;
    let end = rest.find([']', ' ', '\t', '"', '.'])?;
    Some(rest[..end].to_ascii_lowercase())
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// A git config value in double quotes, escaping `"` and `\`, so `#`, `;`
/// and surrounding spaces survive.
fn quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> FolderPath {
        FolderPath::parse(text).expect("valid path")
    }

    fn paths(tree: &TagFolderTree) -> Vec<String> {
        tree.folders().iter().map(|f| f.path.to_string()).collect()
    }

    fn sample() -> TagFolderTree {
        let mut tree = TagFolderTree::default();
        let releases = tree.create(None, "Releases").expect("create");
        let year = tree.create(Some(&releases), "2026").expect("create");
        tree.create(Some(&year), "Q1").expect("create");
        tree.create(None, "Experiments").expect("create");
        tree.file_tag("v1.0", Some(&releases)).expect("file");
        tree.file_tag("v2026.1", Some(&year)).expect("file");
        tree
    }

    #[test]
    fn names_are_validated() {
        assert_eq!(validate_folder_name(""), Err(FolderNameProblem::Empty));
        for bad in ["a/b", "a\"b", "a\\b", "a\nb"] {
            assert_eq!(
                validate_folder_name(bad),
                Err(FolderNameProblem::InvalidCharacter),
                "{bad:?}"
            );
        }
        assert_eq!(
            validate_folder_name(" a"),
            Err(FolderNameProblem::SurroundingSpace)
        );
        assert_eq!(
            validate_folder_name(&"x".repeat(MAX_FOLDER_NAME_CHARS + 1)),
            Err(FolderNameProblem::TooLong)
        );
        assert_eq!(validate_folder_name("Releases 2026 #1; ok"), Ok(()));
        assert_eq!(validate_folder_name("שחרורים"), Ok(()));
    }

    #[test]
    fn paths_parse_and_navigate() {
        let p = path("Releases/2026");
        assert_eq!(p.name(), "2026");
        assert_eq!(p.depth(), 1);
        assert_eq!(p.parent(), Some(path("Releases")));
        assert_eq!(path("Releases").parent(), None);
        assert!(p.is_within(&path("Releases")));
        assert!(!path("Releases2").is_within(&path("Releases")));
        assert_eq!(FolderPath::parse("a//b"), Err(FolderNameProblem::Empty));
        assert_eq!(FolderPath::new(Vec::new()), Err(FolderNameProblem::Empty));
    }

    #[test]
    fn create_builds_nested_folders_and_rejects_bad_requests() {
        let mut tree = sample();
        assert_eq!(
            paths(&tree),
            [
                "Releases",
                "Releases/2026",
                "Releases/2026/Q1",
                "Experiments"
            ]
        );
        assert_eq!(
            tree.create(None, "Releases"),
            Err(TagFolderError::AlreadyExists)
        );
        assert_eq!(
            tree.create(Some(&path("Nope")), "x"),
            Err(TagFolderError::NotFound)
        );
        assert_eq!(
            tree.create(None, ""),
            Err(TagFolderError::InvalidName(FolderNameProblem::Empty))
        );
        assert_eq!(tree.children(None).len(), 2);
        assert_eq!(tree.children(Some(&path("Releases"))).len(), 1);
    }

    #[test]
    fn create_limits_depth() {
        let mut tree = TagFolderTree::default();
        let mut parent: Option<FolderPath> = None;
        for level in 0..MAX_FOLDER_DEPTH {
            parent = Some(
                tree.create(parent.as_ref(), &level.to_string())
                    .expect("create"),
            );
        }
        assert_eq!(
            tree.create(parent.as_ref(), "deep"),
            Err(TagFolderError::TooDeep)
        );
    }

    #[test]
    fn rename_moves_subfolders_along() {
        let mut tree = sample();
        let renamed = tree.rename(&path("Releases"), "Shipped").expect("rename");
        assert_eq!(renamed, path("Shipped"));
        assert_eq!(
            paths(&tree),
            ["Shipped", "Shipped/2026", "Shipped/2026/Q1", "Experiments"]
        );
        assert_eq!(
            tree.folder(&path("Shipped/2026")).map(|f| f.tags.clone()),
            Some(vec!["v2026.1".to_owned()])
        );
        assert_eq!(
            tree.rename(&path("Shipped"), "Experiments"),
            Err(TagFolderError::AlreadyExists)
        );
        assert_eq!(
            tree.rename(&path("Shipped"), "Shipped"),
            Ok(path("Shipped"))
        );
        assert_eq!(
            tree.rename(&path("Nope"), "x"),
            Err(TagFolderError::NotFound)
        );
        assert_eq!(
            tree.rename(&path("Shipped/2026"), "Q/1"),
            Err(TagFolderError::InvalidName(
                FolderNameProblem::InvalidCharacter
            ))
        );
    }

    #[test]
    fn move_folder_relocates_subtree_and_rejects_cycles() {
        let mut tree = sample();
        let moved = tree
            .move_folder(&path("Releases/2026"), Some(&path("Experiments")))
            .expect("move");
        assert_eq!(moved, path("Experiments/2026"));
        assert_eq!(
            paths(&tree),
            [
                "Releases",
                "Experiments",
                "Experiments/2026",
                "Experiments/2026/Q1"
            ]
        );
        assert_eq!(
            tree.move_folder(&path("Experiments"), Some(&path("Experiments/2026"))),
            Err(TagFolderError::IntoItself)
        );
        assert_eq!(
            tree.move_folder(&path("Experiments"), Some(&path("Experiments"))),
            Err(TagFolderError::IntoItself)
        );
        let top = tree
            .move_folder(&path("Experiments/2026"), None)
            .expect("move to top");
        assert_eq!(top, path("2026"));
        assert_eq!(tree.move_folder(&top, None), Ok(path("2026")));
        assert_eq!(
            tree.move_folder(&path("Nope"), None),
            Err(TagFolderError::NotFound)
        );
        assert_eq!(
            tree.move_folder(&path("Releases"), Some(&path("Nope"))),
            Err(TagFolderError::NotFound)
        );
        tree.create(Some(&path("Releases")), "2026")
            .expect("create");
        assert_eq!(
            tree.move_folder(&path("2026"), Some(&path("Releases"))),
            Err(TagFolderError::AlreadyExists)
        );
    }

    #[test]
    fn move_folder_limits_depth_of_the_whole_subtree() {
        let mut tree = TagFolderTree::default();
        let mut parent: Option<FolderPath> = None;
        for level in 0..MAX_FOLDER_DEPTH {
            parent = Some(
                tree.create(parent.as_ref(), &level.to_string())
                    .expect("create"),
            );
        }
        let other = tree.create(None, "other").expect("create");
        tree.create(Some(&other), "child").expect("create");
        assert_eq!(
            tree.move_folder(&other, Some(&path("0/1/2/3/4/5/6"))),
            Err(TagFolderError::TooDeep)
        );
    }

    #[test]
    fn delete_moves_contents_up_and_merges_name_clashes() {
        let mut tree = sample();
        tree.create(Some(&path("Releases")), "Q1").expect("create");
        tree.file_tag("v-q1", Some(&path("Releases/2026/Q1")))
            .expect("file");
        tree.delete(&path("Releases/2026")).expect("delete");
        assert_eq!(paths(&tree), ["Releases", "Experiments", "Releases/Q1"]);
        let releases = tree.folder(&path("Releases")).expect("folder");
        assert_eq!(releases.tags, ["v1.0", "v2026.1"]);
        assert_eq!(
            tree.folder(&path("Releases/Q1")).map(|f| f.tags.clone()),
            Some(vec!["v-q1".to_owned()])
        );
        assert_eq!(tree.delete(&path("Nope")), Err(TagFolderError::NotFound));
    }

    #[test]
    fn delete_at_top_level_unfiles_tags_and_promotes_subfolders() {
        let mut tree = sample();
        tree.delete(&path("Releases")).expect("delete");
        assert_eq!(paths(&tree), ["Experiments", "2026", "2026/Q1"]);
        let resolved = tree.resolve(&["v1.0"]);
        assert_eq!(resolved, [("v1.0", None)]);
    }

    #[test]
    fn delete_merge_adopts_pattern_when_target_has_none() {
        let mut tree = sample();
        tree.create(Some(&path("Releases")), "Q1").expect("create");
        tree.set_pattern(&path("Releases/2026/Q1"), Some("q1-*"))
            .expect("pattern");
        tree.delete(&path("Releases/2026")).expect("delete");
        assert_eq!(
            tree.folder(&path("Releases/Q1"))
                .and_then(|f| f.pattern.clone()),
            Some("q1-*".to_owned())
        );
    }

    #[test]
    fn filing_a_tag_moves_it_between_folders() {
        let mut tree = sample();
        tree.file_tag("v1.0", Some(&path("Experiments")))
            .expect("file");
        assert!(tree.folder(&path("Releases")).expect("f").tags.is_empty());
        assert_eq!(
            tree.resolve(&["v1.0"]),
            [("v1.0", Some(path("Experiments")))]
        );
        tree.file_tag("v1.0", None).expect("unfile");
        assert_eq!(tree.resolve(&["v1.0"]), [("v1.0", None)]);
        assert_eq!(
            tree.file_tag("v1.0", Some(&path("Nope"))),
            Err(TagFolderError::NotFound)
        );
    }

    #[test]
    fn explicit_filing_beats_patterns_and_deepest_pattern_wins() {
        let mut tree = sample();
        tree.set_pattern(&path("Releases"), Some("v*")).expect("p");
        tree.set_pattern(&path("Releases/2026"), Some("v2026.*"))
            .expect("p");
        tree.set_pattern(&path("Experiments"), Some("v2026.*"))
            .expect("p");
        tree.file_tag("v2026.9", Some(&path("Experiments")))
            .expect("file");
        let resolved = tree.resolve(&["v3.0", "v2026.5", "v2026.9", "other"]);
        assert_eq!(
            resolved,
            [
                ("v3.0", Some(path("Releases"))),
                ("v2026.5", Some(path("Releases/2026"))),
                ("v2026.9", Some(path("Experiments"))),
                ("other", None),
            ]
        );
    }

    #[test]
    fn pattern_ties_go_to_the_earliest_folder() {
        let mut tree = TagFolderTree::default();
        let a = tree.create(None, "A").expect("a");
        let b = tree.create(None, "B").expect("b");
        tree.set_pattern(&b, Some("x*")).expect("p");
        tree.set_pattern(&a, Some("x*")).expect("p");
        assert_eq!(tree.resolve(&["x1"]), [("x1", Some(a))]);
    }

    #[test]
    fn blank_pattern_clears_it() {
        let mut tree = sample();
        tree.set_pattern(&path("Releases"), Some(" v* "))
            .expect("p");
        assert_eq!(
            tree.folder(&path("Releases"))
                .and_then(|f| f.pattern.clone()),
            Some("v*".to_owned())
        );
        tree.set_pattern(&path("Releases"), Some("  ")).expect("p");
        assert_eq!(
            tree.folder(&path("Releases"))
                .and_then(|f| f.pattern.clone()),
            None
        );
        assert_eq!(
            tree.set_pattern(&path("Nope"), None),
            Err(TagFolderError::NotFound)
        );
    }

    #[test]
    fn missing_tags_are_counted_and_pruned_by_scope() {
        let mut tree = sample();
        tree.file_tag("gone", Some(&path("Experiments")))
            .expect("file");
        let existing: HashSet<&str> = ["v1.0"].into_iter().collect();
        assert_eq!(tree.missing_tag_count(&existing), 2);
        assert_eq!(tree.prune_missing(&existing, Some(&path("Experiments"))), 1);
        assert_eq!(tree.missing_tag_count(&existing), 1);
        assert_eq!(tree.prune_missing(&existing, None), 1);
        assert_eq!(tree.missing_tag_count(&existing), 0);
    }

    #[test]
    fn config_text_round_trips() {
        let mut tree = sample();
        tree.set_pattern(&path("Releases/2026"), Some("v2026.*; #x"))
            .expect("p");
        tree.file_tag("we\"ird\\", Some(&path("Experiments")))
            .expect("file");
        let text = tree.to_config_text();
        assert!(text.starts_with("[cherrygit-tags]\n\tfolder = \"Releases\"\n"));
        assert!(text.contains("[cherrygit-tag-folder \"Releases/2026\"]\n\tpattern = \"v2026.*; #x\"\n\ttag = \"v2026.1\"\n"));
        assert!(text.contains("\ttag = \"we\\\"ird\\\\\"\n"));
        assert!(!text.contains("Q1\"]"), "empty folders get no section");

        // As `git config --list` would print it (values unescaped).
        let entries = vec![
            ("cherrygit-tags.folder", "Releases"),
            ("cherrygit-tags.folder", "Releases/2026"),
            ("cherrygit-tags.folder", "Releases/2026/Q1"),
            ("cherrygit-tags.folder", "Experiments"),
            ("cherrygit-tag-folder.Releases.tag", "v1.0"),
            ("cherrygit-tag-folder.Releases/2026.pattern", "v2026.*; #x"),
            ("cherrygit-tag-folder.Releases/2026.tag", "v2026.1"),
            ("cherrygit-tag-folder.Experiments.tag", "we\"ird\\"),
        ];
        assert_eq!(TagFolderTree::from_config_entries(entries), tree);
    }

    #[test]
    fn write_into_replaces_only_tag_folder_sections() {
        let original = "# shared settings\n[pull]\n\trebase = true\n[cherrygit-tags]\n\tfolder = \"Old\"\n[Cherrygit-Tag-Folder \"Old\"]\n\ttag = \"x\"\n[cherrygit]\n\tversion = 1\n\n";
        let mut tree = TagFolderTree::default();
        tree.create(None, "New").expect("create");
        let text = tree.write_into(original);
        assert_eq!(
            text,
            "# shared settings\n[pull]\n\trebase = true\n[cherrygit]\n\tversion = 1\n[cherrygit-tags]\n\tfolder = \"New\"\n"
        );
        assert_eq!(TagFolderTree::default().write_into(""), "");
        assert_eq!(
            TagFolderTree::default().write_into("[cherrygit-tags]\n\tfolder = A\n"),
            ""
        );
        assert_eq!(
            TagFolderTree::default().write_into("[core.x]\n[ bad"),
            "[core.x]\n[ bad\n"
        );
    }

    #[test]
    fn empty_tree_has_no_config_text() {
        assert_eq!(TagFolderTree::default().to_config_text(), "");
        assert!(TagFolderTree::default().is_empty());
    }

    #[test]
    fn reading_tolerates_damage() {
        let entries = vec![
            ("pull.rebase", "true"),
            ("cherrygit-tags.folder", "bad//path"),
            // Section names are case-insensitive; parents get created.
            ("CHERRYGIT-TAG-FOLDER.A/B.Tag", "t1"),
            ("cherrygit-tag-folder.A.tag", "t1"),
            ("cherrygit-tag-folder.A.tag", ""),
            ("cherrygit-tag-folder.A.pattern", "  "),
            ("cherrygit-tag-folder.A.unknown", "x"),
            ("cherrygit-tag-folder.noname", "x"),
            ("cherrygit-tag-folder.A.B.dotted.tag", "t2"),
            ("cherrygit-tag-folder.0/1/2/3/4/5/6/7/8.tag", "deep"),
        ];
        let tree = TagFolderTree::from_config_entries(entries);
        assert_eq!(paths(&tree), ["A", "A/B", "A.B.dotted"]);
        // `t1` was filed twice; the folder that comes first keeps it.
        assert_eq!(tree.folder(&path("A")).expect("f").tags, ["t1"]);
        assert!(tree.folder(&path("A/B")).expect("f").tags.is_empty());
        assert_eq!(tree.folder(&path("A")).expect("f").pattern, None);
    }

    #[test]
    fn errors_describe_themselves() {
        for error in [
            TagFolderError::InvalidName(FolderNameProblem::Empty),
            TagFolderError::NotFound,
            TagFolderError::AlreadyExists,
            TagFolderError::IntoItself,
            TagFolderError::TooDeep,
        ] {
            assert!(!error.to_string().is_empty());
        }
        for problem in [
            FolderNameProblem::InvalidCharacter,
            FolderNameProblem::SurroundingSpace,
            FolderNameProblem::TooLong,
        ] {
            assert_eq!(
                TagFolderError::from(problem),
                TagFolderError::InvalidName(problem)
            );
            assert!(!problem.to_string().is_empty());
        }
    }
}
