//! View model for the toolbar's branch switcher menu.

/// What a row of the branch menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchMenuRowKind {
    /// "Local branches" section title.
    LocalHeader,
    /// "Remote branches" section title.
    RemoteHeader,
    /// A local branch; can be picked.
    Local,
    /// A remote-tracking branch; can be picked.
    Remote,
    /// The search matched no branch.
    NoMatches,
    /// The repository has no branches.
    NoBranches,
}

impl BranchMenuRowKind {
    /// Whether the row is a branch the user can pick.
    #[must_use]
    pub fn is_branch(self) -> bool {
        matches!(self, Self::Local | Self::Remote)
    }
}

/// One row of the branch menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMenuRow {
    /// What the row is.
    pub kind: BranchMenuRowKind,
    /// Branch name (empty for titles and notes).
    pub label: String,
    /// Short secondary text, e.g. ahead/behind counts; may be empty.
    pub meta: String,
    /// Whether this is the checked-out branch.
    pub current: bool,
}

/// What the branch menu shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchMenuViewModel {
    /// Rows in display order.
    pub rows: Vec<BranchMenuRow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_branch_rows_can_be_picked() {
        assert!(BranchMenuRowKind::Local.is_branch());
        assert!(BranchMenuRowKind::Remote.is_branch());
        assert!(!BranchMenuRowKind::LocalHeader.is_branch());
        assert!(!BranchMenuRowKind::NoMatches.is_branch());
    }
}
