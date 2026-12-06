//! The sizes the user gave the main window's resizable panels.

/// Largest panel size kept, in logical pixels. Larger values (for example
/// from a hand-edited settings file) are treated as "not resized".
pub const MAX_PANEL_SIZE: u32 = 16_384;

/// Denominator of [`PanelSizes::stacked_agent_share`]: shares are stored in
/// thousandths of the inspector height.
pub const PANEL_SHARE_SCALE: u16 = 1_000;

/// Sizes, in logical pixels, the user dragged the main window's panels to.
///
/// `None` means the panel was never resized (or was reset with a
/// double-click) and keeps its automatic size. The UI still keeps each size
/// within the limits the current window size allows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanelSizes {
    /// Width of the sidebar.
    pub sidebar_width: Option<u32>,
    /// Width of the inspector (commit details and agent).
    pub inspector_width: Option<u32>,
    /// Height of the bottom panel (terminal).
    pub bottom_panel_height: Option<u32>,
    /// Width of the Changes screen's file list.
    pub changes_list_width: Option<u32>,
    /// Stacked inspector layout: the agent's share of the inspector height,
    /// in thousandths ([`PANEL_SHARE_SCALE`]), so it scales with the window.
    pub stacked_agent_share: Option<u16>,
}

impl PanelSizes {
    /// A panel size, or `None` when `size` is zero or above
    /// [`MAX_PANEL_SIZE`].
    #[must_use]
    pub fn size(size: u32) -> Option<u32> {
        (1..=MAX_PANEL_SIZE).contains(&size).then_some(size)
    }

    /// A share in thousandths, or `None` unless strictly between 0 and
    /// [`PANEL_SHARE_SCALE`].
    #[must_use]
    pub fn share(share: u16) -> Option<u16> {
        (1..PANEL_SHARE_SCALE).contains(&share).then_some(share)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sizes_are_automatic() {
        assert_eq!(
            PanelSizes::default(),
            PanelSizes {
                sidebar_width: None,
                inspector_width: None,
                bottom_panel_height: None,
                changes_list_width: None,
                stacked_agent_share: None,
            }
        );
    }

    #[test]
    fn sizes_must_be_positive_and_bounded() {
        assert_eq!(PanelSizes::size(0), None);
        assert_eq!(PanelSizes::size(1), Some(1));
        assert_eq!(PanelSizes::size(MAX_PANEL_SIZE), Some(MAX_PANEL_SIZE));
        assert_eq!(PanelSizes::size(MAX_PANEL_SIZE + 1), None);
    }

    #[test]
    fn shares_must_be_strictly_between_none_and_all() {
        assert_eq!(PanelSizes::share(0), None);
        assert_eq!(PanelSizes::share(1), Some(1));
        assert_eq!(PanelSizes::share(520), Some(520));
        assert_eq!(PanelSizes::share(999), Some(999));
        assert_eq!(PanelSizes::share(PANEL_SHARE_SCALE), None);
    }
}
