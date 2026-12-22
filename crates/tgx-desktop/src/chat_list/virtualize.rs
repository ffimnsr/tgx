//! Chat list virtualization range math.

pub const DEFAULT_ROW_HEIGHT: f32 = 72.0;
pub const DEFAULT_OVERSCAN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleRange {
    pub start: usize,
    pub end: usize,
}

impl VisibleRange {
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }
}

/// Compute the bounded row range for a fixed-height virtualized chat list.
///
/// Returns an empty range for invalid geometry or an empty list.
pub fn visible_range(
    total: usize,
    row_height: f32,
    viewport_height: f32,
    scroll_offset: f32,
    overscan: usize,
) -> VisibleRange {
    if total == 0 || !row_height.is_finite() || row_height <= 0.0 {
        return VisibleRange { start: 0, end: 0 };
    }
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return VisibleRange { start: 0, end: 0 };
    }
    let offset = if scroll_offset.is_finite() {
        scroll_offset.max(0.0)
    } else {
        0.0
    };
    let first = (offset / row_height).floor() as usize;
    let visible_count = (viewport_height / row_height).ceil().max(1.0) as usize;
    let start = first.saturating_sub(overscan).min(total);
    let end = first
        .saturating_add(visible_count)
        .saturating_add(overscan)
        .min(total);
    VisibleRange { start, end }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_thousand_dialogs_render_bounded_rows() {
        let range = visible_range(10_000, DEFAULT_ROW_HEIGHT, 720.0, 0.0, DEFAULT_OVERSCAN);
        assert_eq!(range.start, 0);
        assert_eq!(range.end, 14);
        assert!(range.len() <= 20);

        let middle = visible_range(
            10_000,
            DEFAULT_ROW_HEIGHT,
            720.0,
            DEFAULT_ROW_HEIGHT * 5000.0,
            DEFAULT_OVERSCAN,
        );
        assert_eq!(middle.start, 4996);
        assert_eq!(middle.end, 5014);
        assert_eq!(middle.len(), 18);

        let end = visible_range(
            10_000,
            DEFAULT_ROW_HEIGHT,
            720.0,
            DEFAULT_ROW_HEIGHT * 9999.0,
            DEFAULT_OVERSCAN,
        );
        assert_eq!(end.end, 10_000);
        assert!(end.len() <= 20);
    }

    #[test]
    fn invalid_geometry_and_empty_list_are_safe() {
        assert!(visible_range(0, 72.0, 720.0, 0.0, 4).is_empty());
        assert!(visible_range(10, 0.0, 720.0, 0.0, 4).is_empty());
        assert!(visible_range(10, 72.0, 0.0, 0.0, 4).is_empty());
        let range = visible_range(10, 72.0, 720.0, f32::NAN, 4);
        assert_eq!(range.start, 0);
        assert_eq!(range.end, 10);
    }
}
