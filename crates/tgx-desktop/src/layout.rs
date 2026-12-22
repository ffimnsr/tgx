//! Responsive main-shell layout breakpoints.
//!
//! Breakpoints follow the plan: wide >= 1100px, medium 760..1099px, narrow
//! below 760px. The functions here are pure so layout tests never need a
//! windowing backend.

pub const WIDE_MIN_WIDTH: u32 = 1100;
pub const MEDIUM_MIN_WIDTH: u32 = 760;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Wide,
    Medium,
    Narrow,
}

impl LayoutMode {
    pub fn for_width(width: u32) -> Self {
        if width >= WIDE_MIN_WIDTH {
            Self::Wide
        } else if width >= MEDIUM_MIN_WIDTH {
            Self::Medium
        } else {
            Self::Narrow
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderRailPlacement {
    /// Wide: full rail next to the chat list.
    Side,
    /// Medium: compact selector above the chat list.
    CompactTop,
    /// Narrow: hidden; folder selector lives in the chat list header.
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoPanelPlacement {
    /// Wide: docked side panel.
    Side,
    /// Medium: overlays the chat pane.
    Overlay,
    /// Narrow: separate pane in the back stack.
    NarrowPane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutPlan {
    pub mode: LayoutMode,
    pub folder_rail: FolderRailPlacement,
    pub info_panel: InfoPanelPlacement,
    /// True when chat list and chat pane are visible simultaneously.
    pub split_view: bool,
}

impl LayoutPlan {
    pub fn for_width(width: u32) -> Self {
        match LayoutMode::for_width(width) {
            LayoutMode::Wide => Self {
                mode: LayoutMode::Wide,
                folder_rail: FolderRailPlacement::Side,
                info_panel: InfoPanelPlacement::Side,
                split_view: true,
            },
            LayoutMode::Medium => Self {
                mode: LayoutMode::Medium,
                folder_rail: FolderRailPlacement::CompactTop,
                info_panel: InfoPanelPlacement::Overlay,
                split_view: true,
            },
            LayoutMode::Narrow => Self {
                mode: LayoutMode::Narrow,
                folder_rail: FolderRailPlacement::Hidden,
                info_panel: InfoPanelPlacement::NarrowPane,
                split_view: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_select_expected_layouts() {
        assert_eq!(LayoutMode::for_width(1099), LayoutMode::Medium);
        assert_eq!(LayoutMode::for_width(1100), LayoutMode::Wide);
        assert_eq!(LayoutMode::for_width(759), LayoutMode::Narrow);
        assert_eq!(LayoutMode::for_width(760), LayoutMode::Medium);
        assert_eq!(LayoutMode::for_width(1600), LayoutMode::Wide);
    }

    #[test]
    fn each_layout_places_panes_per_plan() {
        let wide = LayoutPlan::for_width(1400);
        assert_eq!(wide.folder_rail, FolderRailPlacement::Side);
        assert_eq!(wide.info_panel, InfoPanelPlacement::Side);
        assert!(wide.split_view);

        let medium = LayoutPlan::for_width(900);
        assert_eq!(medium.folder_rail, FolderRailPlacement::CompactTop);
        assert_eq!(medium.info_panel, InfoPanelPlacement::Overlay);
        assert!(medium.split_view);

        let narrow = LayoutPlan::for_width(600);
        assert_eq!(narrow.folder_rail, FolderRailPlacement::Hidden);
        assert_eq!(narrow.info_panel, InfoPanelPlacement::NarrowPane);
        assert!(!narrow.split_view);
    }
}
