//! Phase 0 virtual-list range/anchor math prototype.
//!
//! The iced widget benchmark remains blocked on `iced` availability; this test
//! locks the pure range and scroll-anchor invariants for 10,000 rows.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VirtualList {
    row_height: usize,
    viewport_height: usize,
    scroll_offset: usize,
}

impl VirtualList {
    fn visible_range(&self, total_rows: usize, overscan: usize) -> Range<usize> {
        if total_rows == 0 || self.row_height == 0 || self.viewport_height == 0 {
            return 0..0;
        }
        let first = self.scroll_offset / self.row_height;
        let visible_count = self.viewport_height.div_ceil(self.row_height);
        let start = first.saturating_sub(overscan).min(total_rows);
        let end = first
            .saturating_add(visible_count)
            .saturating_add(overscan)
            .min(total_rows);
        start..end
    }

    fn anchor(&self) -> (usize, usize) {
        if self.row_height == 0 {
            return (0, 0);
        }
        (
            self.scroll_offset / self.row_height,
            self.scroll_offset % self.row_height,
        )
    }

    fn preserve_anchor_after_prepend(&mut self, inserted_rows: usize) -> (usize, usize) {
        let (row, offset) = self.anchor();
        self.scroll_offset = self
            .scroll_offset
            .saturating_add(inserted_rows.saturating_mul(self.row_height));
        let (new_row, new_offset) = self.anchor();
        assert_eq!(new_row, row + inserted_rows);
        assert_eq!(new_offset, offset);
        (new_row, new_offset)
    }
}

#[test]
fn visible_range_is_bounded_for_ten_thousand_rows() {
    let list = VirtualList {
        row_height: 24,
        viewport_height: 600,
        scroll_offset: 0,
    };
    let top = list.visible_range(10_000, 5);
    assert_eq!(top, 0..30);

    let middle = VirtualList {
        scroll_offset: 500 * 24 + 12,
        ..list
    }
    .visible_range(10_000, 5);
    assert_eq!(middle, 495..530);

    let bottom = VirtualList {
        scroll_offset: 9_990 * 24,
        ..list
    }
    .visible_range(10_000, 5);
    assert_eq!(bottom, 9_985..10_000);
}

#[test]
fn empty_and_invalid_inputs_return_empty_range() {
    let list = VirtualList {
        row_height: 24,
        viewport_height: 600,
        scroll_offset: 0,
    };
    assert_eq!(list.visible_range(0, 5), 0..0);

    let zero_height = VirtualList {
        row_height: 0,
        ..list
    };
    assert_eq!(zero_height.visible_range(10_000, 5), 0..0);
}

#[test]
fn prepending_preserves_anchor_row_and_pixel_offset() {
    let mut list = VirtualList {
        row_height: 24,
        viewport_height: 600,
        scroll_offset: 500 * 24 + 12,
    };
    assert_eq!(list.anchor(), (500, 12));

    let (new_row, new_offset) = list.preserve_anchor_after_prepend(100);
    assert_eq!(new_row, 600);
    assert_eq!(new_offset, 12);
    assert_eq!(list.anchor(), (600, 12));

    // The same message row that was visible before the prepend is still at the
    // same viewport position after scroll correction.
    let visible_before = 500usize;
    let visible_after = visible_before + 100;
    assert_eq!(visible_after, new_row);
}
