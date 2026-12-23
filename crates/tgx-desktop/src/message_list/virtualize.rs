//! Virtualized message window with fixed/estimated heights, overscan, and
//! scroll-anchor preservation when older messages are prepended.

use crate::chat_list::VisibleRange;

pub const DEFAULT_MESSAGE_HEIGHT: f32 = 64.0;
pub const DEFAULT_MESSAGE_ESTIMATE: f32 = 72.0;
pub const DEFAULT_MESSAGE_OVERSCAN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollAnchor {
    pub index: usize,
    pub offset: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VirtualList {
    item_count: usize,
    fixed_height: Option<f32>,
    estimated_height: f32,
    heights: Vec<f32>,
    prefix: Vec<f32>,
    viewport_height: f32,
    scroll_offset: f32,
    overscan: usize,
}

impl Default for VirtualList {
    fn default() -> Self {
        Self {
            item_count: 0,
            fixed_height: None,
            estimated_height: DEFAULT_MESSAGE_ESTIMATE,
            heights: Vec::new(),
            prefix: vec![0.0],
            viewport_height: 720.0,
            scroll_offset: 0.0,
            overscan: DEFAULT_MESSAGE_OVERSCAN,
        }
    }
}

impl VirtualList {
    pub fn fixed(item_count: usize, height: f32, viewport_height: f32, overscan: usize) -> Self {
        let height = valid_height(height, DEFAULT_MESSAGE_HEIGHT);
        let mut list = Self {
            item_count,
            fixed_height: Some(height),
            estimated_height: height,
            heights: Vec::new(),
            prefix: Vec::new(),
            viewport_height: valid_viewport(viewport_height),
            scroll_offset: 0.0,
            overscan,
        };
        list.rebuild_prefix();
        list
    }

    pub fn estimated(
        item_count: usize,
        estimate: f32,
        viewport_height: f32,
        overscan: usize,
    ) -> Self {
        let estimate = valid_height(estimate, DEFAULT_MESSAGE_ESTIMATE);
        let mut list = Self {
            item_count,
            fixed_height: None,
            estimated_height: estimate,
            heights: vec![estimate; item_count],
            prefix: Vec::new(),
            viewport_height: valid_viewport(viewport_height),
            scroll_offset: 0.0,
            overscan,
        };
        list.rebuild_prefix();
        list
    }

    pub fn with_heights(
        heights: Vec<f32>,
        estimate: f32,
        viewport_height: f32,
        overscan: usize,
    ) -> Self {
        let estimate = valid_height(estimate, DEFAULT_MESSAGE_ESTIMATE);
        let heights: Vec<f32> = heights
            .into_iter()
            .map(|height| valid_height(height, estimate))
            .collect();
        let item_count = heights.len();
        let mut list = Self {
            item_count,
            fixed_height: None,
            estimated_height: estimate,
            heights,
            prefix: Vec::new(),
            viewport_height: valid_viewport(viewport_height),
            scroll_offset: 0.0,
            overscan,
        };
        list.rebuild_prefix();
        list
    }

    pub fn item_count(&self) -> usize {
        self.item_count
    }

    pub fn viewport_height(&self) -> f32 {
        self.viewport_height
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll_offset
    }

    pub fn overscan(&self) -> usize {
        self.overscan
    }

    pub fn fixed_height(&self) -> Option<f32> {
        self.fixed_height
    }

    pub fn estimated_height(&self) -> f32 {
        self.estimated_height
    }

    pub fn total_height(&self) -> f32 {
        if let Some(height) = self.fixed_height {
            return self.item_count as f32 * height;
        }
        self.prefix.last().copied().unwrap_or(0.0)
    }

    pub fn max_scroll_offset(&self) -> f32 {
        (self.total_height() - self.viewport_height).max(0.0)
    }

    pub fn set_viewport_height(&mut self, height: f32) {
        self.viewport_height = valid_viewport(height);
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    pub fn set_overscan(&mut self, overscan: usize) {
        self.overscan = overscan;
    }

    pub fn set_scroll_offset(&mut self, offset: f32) {
        let offset = if offset.is_finite() {
            offset.max(0.0)
        } else {
            0.0
        };
        self.scroll_offset = offset.min(self.max_scroll_offset());
    }

    pub fn scroll_to_top(&mut self) {
        self.scroll_offset = 0.0;
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = self.max_scroll_offset();
    }

    pub fn scroll_to_index(&mut self, index: usize) {
        if self.item_count == 0 {
            self.scroll_offset = 0.0;
            return;
        }
        let index = index.min(self.item_count - 1);
        self.scroll_offset = self.prefix[index].min(self.max_scroll_offset());
    }

    pub fn is_at_bottom(&self) -> bool {
        (self.scroll_offset - self.max_scroll_offset()).abs() <= 1.0
    }

    pub fn set_item_count(&mut self, count: usize) {
        let previous = self.item_count;
        if self.fixed_height.is_some() {
            self.item_count = count;
            self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
            return;
        }
        if count < self.heights.len() {
            self.heights.truncate(count);
        } else {
            self.heights.resize(count, self.estimated_height);
        }
        self.item_count = count;
        if count >= previous && self.prefix.len() == previous + 1 {
            // Live appends are the common chat-room path; extend the prefix
            // instead of recomputing every loaded row.
            for index in previous..count {
                let next = self.total_height() + self.height_for(index);
                self.prefix.push(next);
            }
        } else if count < previous && self.prefix.len() > count {
            self.prefix.truncate(count + 1);
        } else {
            self.rebuild_prefix();
        }
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    pub fn set_heights(&mut self, heights: Vec<f32>) {
        self.fixed_height = None;
        self.item_count = heights.len();
        self.heights = heights
            .into_iter()
            .map(|height| valid_height(height, self.estimated_height))
            .collect();
        self.rebuild_prefix();
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    /// Append explicit row heights while extending the prefix incrementally.
    pub fn push_heights(&mut self, heights: &[f32]) {
        if heights.is_empty() {
            return;
        }
        if let Some(height) = self.fixed_height.take() {
            self.heights = vec![height; self.item_count];
            self.rebuild_prefix();
        }
        if self.heights.len() < self.item_count {
            self.heights.resize(self.item_count, self.estimated_height);
        } else if self.heights.len() > self.item_count {
            self.heights.truncate(self.item_count);
        }
        if self.prefix.len() != self.item_count + 1 {
            self.rebuild_prefix();
        }
        for height in heights {
            let height = valid_height(*height, self.estimated_height);
            self.heights.push(height);
            let previous = self.prefix.last().copied().unwrap_or(0.0);
            self.prefix.push(previous + height);
            self.item_count += 1;
        }
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    pub fn set_fixed_height(&mut self, height: Option<f32>) {
        self.fixed_height = height.map(|value| valid_height(value, DEFAULT_MESSAGE_HEIGHT));
        if self.fixed_height.is_some() {
            self.heights.clear();
        } else {
            self.heights = vec![self.estimated_height; self.item_count];
        }
        self.rebuild_prefix();
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    pub fn set_estimated_height(&mut self, height: f32) {
        self.estimated_height = valid_height(height, DEFAULT_MESSAGE_ESTIMATE);
        if self.fixed_height.is_none() {
            self.heights = vec![self.estimated_height; self.item_count];
            self.rebuild_prefix();
            self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
        }
    }

    pub fn update_height(&mut self, index: usize, height: f32) {
        if index >= self.item_count || self.fixed_height.is_some() {
            return;
        }
        let height = valid_height(height, self.estimated_height);
        let previous = self.heights[index];
        if (height - previous).abs() <= f32::EPSILON {
            return;
        }
        self.heights[index] = height;
        if self.prefix.len() == self.item_count + 1 {
            let delta = height - previous;
            for entry in &mut self.prefix[index + 1..] {
                *entry += delta;
            }
        } else {
            self.rebuild_prefix();
        }
        self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
    }

    pub fn height_for(&self, index: usize) -> f32 {
        if let Some(height) = self.fixed_height {
            return height;
        }
        self.heights
            .get(index)
            .copied()
            .filter(|height| height.is_finite() && *height > 0.0)
            .unwrap_or(self.estimated_height)
    }

    /// Apply a height measured from the rendered widget while preserving the
    /// visible anchor, or pin the list to the bottom when it was already there.
    pub fn update_measured_height(&mut self, index: usize, height: f32) -> bool {
        if index >= self.item_count || self.fixed_height.is_some() {
            return false;
        }
        let height = valid_height(height, self.estimated_height);
        let previous = self.heights[index];
        if (height - previous).abs() <= MEASURE_EPSILON {
            return false;
        }
        let was_at_bottom = self.is_at_bottom();
        let anchor = self.anchor();
        self.heights[index] = height;
        let delta = height - previous;
        if self.prefix.len() == self.item_count + 1 {
            for entry in &mut self.prefix[index + 1..] {
                *entry += delta;
            }
        } else {
            self.rebuild_prefix();
        }
        if was_at_bottom || index < anchor.index {
            self.restore_anchor(was_at_bottom, anchor);
        } else {
            self.scroll_offset = self.scroll_offset.min(self.max_scroll_offset());
        }
        true
    }

    /// Apply the actual viewport height reported by the rendered scrollable.
    pub fn set_measured_viewport(&mut self, height: f32) -> bool {
        let height = valid_viewport(height);
        if (height - self.viewport_height).abs() <= MEASURE_EPSILON {
            return false;
        }
        let was_at_bottom = self.is_at_bottom();
        let anchor = self.anchor();
        self.viewport_height = height;
        self.restore_anchor(was_at_bottom, anchor);
        true
    }

    fn restore_anchor(&mut self, was_at_bottom: bool, anchor: ScrollAnchor) {
        if was_at_bottom {
            self.scroll_offset = self.max_scroll_offset();
            return;
        }
        let base = self.offset_for(anchor.index);
        self.scroll_offset = (base + anchor.offset).min(self.max_scroll_offset());
    }

    /// Vertical offset of `index` from the top of the list.
    pub fn offset_for(&self, index: usize) -> f32 {
        if let Some(height) = self.fixed_height {
            return index.min(self.item_count) as f32 * height;
        }
        self.prefix
            .get(index.min(self.item_count))
            .copied()
            .unwrap_or_else(|| self.total_height())
    }

    pub fn visible_range(&self) -> VisibleRange {
        if self.item_count == 0 || !self.viewport_height.is_finite() || self.viewport_height <= 0.0
        {
            return VisibleRange { start: 0, end: 0 };
        }
        let first = self.first_visible_index();
        let bottom = self.scroll_offset + self.viewport_height;
        let last = if let Some(height) = self.fixed_height {
            ((bottom / height).ceil() as usize)
                .max(first + 1)
                .min(self.item_count)
        } else {
            let mut last = first + 1;
            while last < self.item_count && self.prefix[last] < bottom {
                last += 1;
            }
            last
        };
        let start = first.saturating_sub(self.overscan).min(self.item_count);
        let end = last.saturating_add(self.overscan).min(self.item_count);
        VisibleRange { start, end }
    }

    pub fn anchor(&self) -> ScrollAnchor {
        if self.item_count == 0 {
            return ScrollAnchor {
                index: 0,
                offset: 0.0,
            };
        }
        let index = self.first_visible_index();
        let base = self.offset_for(index);
        let offset = (self.scroll_offset - base).max(0.0);
        ScrollAnchor { index, offset }
    }

    /// Insert `count` rows above the current window and adjust scroll offset so
    /// the same anchored row stays at the same viewport position.
    pub fn prepend(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let anchor = self.anchor();
        let inserted = if let Some(height) = self.fixed_height {
            vec![height; count]
        } else {
            vec![self.estimated_height; count]
        };
        self.prepend_with_heights(anchor, &inserted);
    }

    /// Insert rows with explicit heights above the current window while
    /// preserving the anchored row.
    pub fn prepend_heights(&mut self, heights: &[f32]) {
        if heights.is_empty() {
            return;
        }
        let anchor = self.anchor();
        let inserted: Vec<f32> = heights
            .iter()
            .map(|height| valid_height(*height, self.estimated_height))
            .collect();
        self.prepend_with_heights(anchor, &inserted);
    }

    fn prepend_with_heights(&mut self, anchor: ScrollAnchor, inserted: &[f32]) {
        let count = inserted.len();
        self.item_count += count;
        if let Some(height) = self.fixed_height {
            self.scroll_offset =
                (self.scroll_offset + count as f32 * height).min(self.max_scroll_offset());
            return;
        }
        self.heights.splice(0..0, inserted.iter().copied());
        self.rebuild_prefix();
        let new_index = anchor.index + count;
        let base = self.prefix.get(new_index).copied().unwrap_or(0.0);
        self.scroll_offset = (base + anchor.offset).min(self.max_scroll_offset());
    }

    /// Remove `trim_head` items from the front and `trim_tail` items from the
    /// back while preserving remaining measured heights and adjusting
    /// `scroll_offset` by the exact trimmed leading height so the viewport
    /// does not jump. Returns the exact pixel height removed from the head.
    pub fn trim_range(&mut self, trim_head: usize, trim_tail: usize) -> f32 {
        if trim_head == 0 && trim_tail == 0 {
            return 0.0;
        }
        let head = trim_head.min(self.item_count);
        let tail = trim_tail.min(self.item_count.saturating_sub(head));
        let removed_head_height = self.offset_for(head);
        let new_count = self.item_count - head - tail;
        if let Some(height) = self.fixed_height {
            self.item_count = new_count;
            self.scroll_offset = (self.scroll_offset - removed_head_height)
                .max(0.0)
                .min(self.max_scroll_offset());
            let _ = height;
            return removed_head_height;
        }
        if tail > 0 {
            self.heights.truncate(self.item_count - tail);
        }
        if head > 0 {
            self.heights.drain(0..head);
        }
        self.item_count = self.heights.len();
        self.rebuild_prefix();
        self.scroll_offset = (self.scroll_offset - removed_head_height)
            .max(0.0)
            .min(self.max_scroll_offset());
        removed_head_height
    }

    pub fn append(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.set_item_count(self.item_count + count);
    }

    fn first_visible_index(&self) -> usize {
        if let Some(height) = self.fixed_height {
            return ((self.scroll_offset / height).floor() as usize)
                .min(self.item_count.saturating_sub(1));
        }
        let index = self
            .prefix
            .partition_point(|prefix| *prefix <= self.scroll_offset);
        index
            .saturating_sub(1)
            .min(self.item_count.saturating_sub(1))
    }

    fn rebuild_prefix(&mut self) {
        if self.fixed_height.is_some() {
            self.prefix.clear();
            self.prefix.push(0.0);
            return;
        }
        self.prefix.clear();
        self.prefix.reserve(self.item_count + 1);
        self.prefix.push(0.0);
        let mut total = 0.0_f32;
        for index in 0..self.item_count {
            total += self.height_for(index);
            self.prefix.push(total);
        }
    }
}

const MEASURE_EPSILON: f32 = 0.5;

fn valid_height(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

fn valid_viewport(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        720.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_thousand_message_window_is_bounded() {
        let list = VirtualList::fixed(
            10_000,
            DEFAULT_MESSAGE_HEIGHT,
            720.0,
            DEFAULT_MESSAGE_OVERSCAN,
        );
        let top = list.visible_range();
        assert_eq!(top.start, 0);
        assert_eq!(top.end, 16);

        let mut middle = list.clone();
        middle.set_scroll_offset(DEFAULT_MESSAGE_HEIGHT * 5000.0);
        let range = middle.visible_range();
        assert_eq!(range.start, 4996);
        assert_eq!(range.end, 5016);
        assert!(range.len() <= 24);

        let mut bottom = list.clone();
        bottom.scroll_to_bottom();
        let range = bottom.visible_range();
        assert_eq!(range.end, 10_000);
        assert!(range.len() <= 24);
        assert!(bottom.is_at_bottom());
    }

    #[test]
    fn fixed_height_lists_avoid_linear_prefix_storage() {
        let mut list = VirtualList::fixed(100_000, 64.0, 720.0, 4);
        assert!(list.prefix.len() <= 1);
        assert_eq!(list.offset_for(50_000), 64.0 * 50_000.0);
        list.set_item_count(100_001);
        assert_eq!(list.item_count(), 100_001);
        assert_eq!(list.total_height(), 64.0 * 100_001.0);
        list.append(10);
        assert_eq!(list.item_count(), 100_011);
    }

    #[test]
    fn estimated_heights_and_scroll_anchor_survive_prepend() {
        let mut list = VirtualList::estimated(1000, 72.0, 600.0, 4);
        list.set_scroll_offset(72.0 * 500.0 + 12.0);
        let before = list.anchor();
        assert_eq!(before.index, 500);
        assert!((before.offset - 12.0).abs() < 0.01);

        let inserted: Vec<f32> = (0..100).map(|_| 72.0).collect();
        list.prepend_heights(&inserted);
        let after = list.anchor();
        assert_eq!(after.index, 600);
        assert!((after.offset - 12.0).abs() < 0.01);
        assert_eq!(list.item_count(), 1100);
    }

    #[test]
    fn fixed_height_prepend_preserves_anchor_and_append_keeps_offset() {
        let mut list = VirtualList::fixed(500, 40.0, 400.0, 2);
        list.set_scroll_offset(40.0 * 100.0 + 7.0);
        let before = list.anchor();
        list.prepend(25);
        let after = list.anchor();
        assert_eq!(after.index, before.index + 25);
        assert!((after.offset - before.offset).abs() < 0.01);
        let offset_before_append = list.scroll_offset();
        list.append(10);
        assert_eq!(list.scroll_offset(), offset_before_append);
        assert_eq!(list.item_count(), 535);
    }

    #[test]
    fn explicit_heights_append_incrementally_and_keep_offset() {
        let mut list = VirtualList::estimated(2, 72.0, 100.0, 1);
        list.set_scroll_offset(30.0);
        list.push_heights(&[100.0, 80.0]);
        assert_eq!(list.item_count(), 4);
        assert_eq!(list.total_height(), 72.0 * 2.0 + 180.0);
        assert_eq!(list.scroll_offset(), 30.0);
        list.update_height(0, 120.0);
        assert_eq!(list.total_height(), 120.0 + 72.0 + 180.0);
        assert_eq!(list.offset_for(2), 192.0);
    }

    #[test]
    fn measured_heights_preserve_anchor_and_bottom_pin() {
        let mut anchored = VirtualList::estimated(10, 72.0, 200.0, 2);
        anchored.set_scroll_offset(72.0 * 4.0 + 10.0);
        let before = anchored.anchor();
        assert!(anchored.update_measured_height(1, 120.0));
        let after = anchored.anchor();
        assert_eq!(after.index, before.index);
        assert!((after.offset - before.offset).abs() < 0.01);
        assert!(!anchored.update_measured_height(1, 120.01));

        let mut pinned = VirtualList::with_heights(vec![72.0; 5], 72.0, 144.0, 1);
        pinned.scroll_to_bottom();
        assert!(pinned.update_measured_height(3, 120.0));
        assert!(pinned.is_at_bottom());
        assert_eq!(pinned.scroll_offset(), pinned.max_scroll_offset());

        assert!(pinned.set_measured_viewport(300.0));
        assert!(pinned.is_at_bottom());
        assert!(!pinned.set_measured_viewport(300.01));
    }

    #[test]
    fn trim_range_preserves_remaining_heights_and_scroll_anchor() {
        let mut heights = vec![72.0; 20];
        heights[10] = 150.0;
        let mut list = VirtualList::with_heights(heights, 72.0, 200.0, 2);
        list.set_scroll_offset(list.offset_for(10) + 12.0);
        let removed_px = list.trim_range(4, 3);
        assert_eq!(removed_px, 4.0 * 72.0);
        assert_eq!(list.item_count(), 13);
        assert_eq!(list.height_for(6), 150.0);
        assert!((list.scroll_offset() - (list.offset_for(6) + 12.0)).abs() < 0.01);
    }

    #[test]
    fn empty_and_invalid_geometry_are_safe() {
        let mut list = VirtualList::fixed(0, 64.0, 720.0, 4);
        assert!(list.visible_range().is_empty());
        list.set_viewport_height(0.0);
        list.set_scroll_offset(f32::NAN);
        assert!(list.visible_range().is_empty());
        let list = VirtualList::with_heights(vec![10.0, f32::NAN, -1.0], 50.0, 100.0, 1);
        assert_eq!(list.height_for(0), 10.0);
        assert_eq!(list.height_for(1), 50.0);
        assert_eq!(list.height_for(2), 50.0);
    }
}
