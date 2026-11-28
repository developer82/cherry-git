//! The [`BranchLayout`] value object.

/// How the sidebar lists local branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BranchLayout {
    /// One row per branch with its full name (e.g. `feature/help`).
    #[default]
    Flat,
    /// Names split at `/` into nested folders (`feature` holding `help`).
    Folders,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_flat() {
        assert_eq!(BranchLayout::default(), BranchLayout::Flat);
    }
}
