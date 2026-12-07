//! How diffs are shown: the [`DiffContext`], [`DiffLayout`], and the
//! [`DiffViewPreference`] that combines them.

/// Which lines of a changed file a diff shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffContext {
    /// Only the changed parts, with a few unchanged lines around them.
    #[default]
    Changes,
    /// The whole file, with its changes marked.
    FullFile,
}

/// How the two sides of a diff are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffLayout {
    /// One column: deleted lines above the added lines that replace them.
    #[default]
    Unified,
    /// Two columns: the old file on one side, the new file on the other.
    SideBySide,
}

/// How the user prefers diffs to be shown (in every diff pane).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffViewPreference {
    /// Which lines are shown.
    pub context: DiffContext,
    /// How the sides are laid out.
    pub layout: DiffLayout,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_changes_only_in_one_column() {
        assert_eq!(
            DiffViewPreference::default(),
            DiffViewPreference {
                context: DiffContext::Changes,
                layout: DiffLayout::Unified,
            }
        );
    }
}
