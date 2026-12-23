//! Bidirectional sliding-window pagination for long multi-year chat histories.
//!
//! Mirrors Telegram Desktop's `HistoryView::ListWidget` viewer slicing:
//! - Target loaded window: `6x` the viewport height.
//! - Preload trigger: halfway through the loaded window (`3x` viewport height
//!   from the top or bottom boundary).
//! - Automatic far-end trimming once loaded height exceeds `8x` viewport height
//!   (2x hysteresis avoids thrashing around the halfway boundary), keeping active
//!   memory, `VirtualList`, and `MessageListItem` count permanently O(window).

use tgx_core::api::{Command, HistoryDirection};
use tgx_core::model::{MessageId, PeerId};

use super::{MessageListState, VirtualList, DEFAULT_MESSAGE_ESTIMATE};

/// Target height of the loaded message window in multiples of viewport height.
pub const WINDOW_VIEWPORT_MULTIPLIER: f32 = 6.0;
/// Preload next partial page when remaining buffer on an edge drops below
/// `1.5x` viewport height (half of a 3x side buffer, leaving a `1.5x` deadband
/// against the `3.0x` trim margin so trimming can never re-trigger preloading).
pub const PRELOAD_HALFWAY_MULTIPLIER: f32 = 1.5;
/// Trim the far opposite end once loaded height exceeds `9x` viewport height.
pub const TRIM_VIEWPORT_MULTIPLIER: f32 = 9.0;
/// Minimum buffer margin (in viewports) preserved on each side of the visible
/// viewport when trimming; strictly larger than [`PRELOAD_HALFWAY_MULTIPLIER`].
pub const TRIM_KEEP_MARGIN_MULTIPLIER: f32 = 3.0;

const MIN_PAGE_LIMIT: u32 = 20;
const MAX_PAGE_LIMIT: u32 = 50;
const MIN_INITIAL_LIMIT: u32 = 30;
const MAX_INITIAL_LIMIT: u32 = 80;
const MIN_TRIM_ITEMS: usize = 16;

/// Number of items to prune from the head (older) and tail (newer) of the
/// virtual list to maintain the `6x` viewport sliding window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowTrimPlan {
    pub trim_head: usize,
    pub trim_tail: usize,
}

impl WindowTrimPlan {
    pub fn is_empty(self) -> bool {
        self.trim_head == 0 && self.trim_tail == 0
    }
}

/// Estimate average rendered row height from the current virtual list.
pub fn average_row_height(list: &VirtualList) -> f32 {
    if list.item_count() == 0 {
        return DEFAULT_MESSAGE_ESTIMATE;
    }
    (list.total_height() / list.item_count() as f32).clamp(48.0, 280.0)
}

/// Initial page size targeting `~6x` viewport height on first chat open.
pub fn initial_window_limit(viewport_height: f32) -> u32 {
    let viewport = viewport_height.max(120.0);
    let estimated = ((viewport * WINDOW_VIEWPORT_MULTIPLIER) / DEFAULT_MESSAGE_ESTIMATE).ceil();
    (estimated as u32).clamp(MIN_INITIAL_LIMIT, MAX_INITIAL_LIMIT)
}

/// Incremental partial page size targeting half a `6x` window (`~3x` viewport height).
pub fn partial_page_limit(viewport_height: f32, avg_row_height: f32) -> u32 {
    let viewport = viewport_height.max(120.0);
    let avg = avg_row_height.clamp(48.0, 280.0);
    let estimated = ((viewport * (WINDOW_VIEWPORT_MULTIPLIER * 0.5)) / avg).ceil();
    (estimated as u32).clamp(MIN_PAGE_LIMIT, MAX_PAGE_LIMIT)
}

/// True when the user scrolled into the outer half of the top buffer
/// (`<= 1.5x` viewport from top).
pub fn should_preload_older(scroll_offset: f32, viewport_height: f32) -> bool {
    let threshold = (viewport_height.max(120.0) * PRELOAD_HALFWAY_MULTIPLIER).max(120.0);
    scroll_offset <= threshold
}

/// True when the user scrolled into the outer half of the bottom buffer
/// (`<= 1.5x` viewport remaining below the viewport).
pub fn should_preload_newer(scroll_offset: f32, total_height: f32, viewport_height: f32) -> bool {
    let viewport = viewport_height.max(120.0);
    let remaining_below = (total_height - (scroll_offset + viewport)).max(0.0);
    remaining_below <= viewport * PRELOAD_HALFWAY_MULTIPLIER
}

/// Compute how many leading/trailing items can be pruned safely outside the
/// visible range + overscan while keeping at least [`TRIM_KEEP_MARGIN_MULTIPLIER`]
/// viewports buffered on both sides so trimming never re-triggers preloading.
pub fn compute_trim_plan(list: &VirtualList, at_bottom: bool) -> WindowTrimPlan {
    let count = list.item_count();
    let viewport = list.viewport_height().max(120.0);
    let total = list.total_height();
    if count <= 60 || total <= viewport * TRIM_VIEWPORT_MULTIPLIER {
        return WindowTrimPlan::default();
    }

    let visible = list.visible_range();
    let safe_start = visible.start;
    let safe_end = visible.end;

    let (keep_top, keep_bottom) = if at_bottom {
        (
            (total - viewport * WINDOW_VIEWPORT_MULTIPLIER).max(0.0),
            total,
        )
    } else {
        // Keep >= 3x viewport above and >= 3x viewport below (strictly greater
        // than the 1.5x preload trigger so trim never causes a reload loop).
        let margin = viewport * TRIM_KEEP_MARGIN_MULTIPLIER;
        let top = (list.scroll_offset() - margin).max(0.0);
        let bottom = (list.scroll_offset() + viewport + margin).min(total);
        (top, bottom)
    };

    let mut trim_head = 0usize;
    while trim_head < safe_start && list.offset_for(trim_head + 1) < keep_top {
        trim_head += 1;
    }
    if trim_head < MIN_TRIM_ITEMS {
        trim_head = 0;
    }

    let mut trim_tail = 0usize;
    if !at_bottom {
        while count.saturating_sub(trim_tail) > safe_end
            && list.offset_for(count - trim_tail - 1) > keep_bottom
        {
            trim_tail += 1;
        }
        if trim_tail < MIN_TRIM_ITEMS {
            trim_tail = 0;
        }
    }

    WindowTrimPlan {
        trim_head,
        trim_tail,
    }
}

impl MessageListState {
    /// Build an older/newer partial page command with an explicit dynamic limit.
    pub fn history_page_command_with_limit(
        &mut self,
        direction: HistoryDirection,
        limit: u32,
    ) -> Option<Command> {
        let peer_id = self.peer_id?;
        let limit = limit.clamp(MIN_PAGE_LIMIT, MAX_INITIAL_LIMIT);
        match direction {
            HistoryDirection::Older => {
                if self.loading_older || (self.history_loaded && !self.has_more_older) {
                    return None;
                }
                self.loading_older = true;
                self.pending_page = Some(direction);
                Some(Command::LoadHistory {
                    peer_id,
                    anchor: self.oldest_positive_id(),
                    limit,
                    direction,
                })
            }
            HistoryDirection::Newer => {
                if self.loading_newer || !self.has_more_newer {
                    return None;
                }
                self.loading_newer = true;
                self.pending_page = Some(direction);
                Some(Command::LoadHistory {
                    peer_id,
                    anchor: self.newest_positive_id(),
                    limit,
                    direction,
                })
            }
        }
    }

    /// Invalidate index-keyed row height callbacks after the visible item
    /// window is trimmed or remapped in place.
    pub fn invalidate_row_measurements(&mut self) {
        self.touch_structural();
    }

    /// Prune messages outside `[min_keep_id, max_keep_id]` in lockstep with the
    /// UI sliding window, updating `has_more_older` / `has_more_newer` without
    /// bumping structural revisions (the caller trims `message_items` in place).
    pub fn trim_to_message_bounds(
        &mut self,
        min_keep_id: Option<MessageId>,
        max_keep_id: Option<MessageId>,
    ) -> (usize, usize) {
        let mut removed_older = 0usize;
        let mut removed_newer = 0usize;
        let mut removed_ids = Vec::new();

        self.messages.retain(|msg| {
            // Preserve optimistic local sends (id <= 0) when the tail is not trimmed.
            if msg.id.0 <= 0 {
                return max_keep_id.is_none();
            }
            if let Some(min_id) = min_keep_id {
                if msg.id < min_id {
                    removed_older += 1;
                    removed_ids.push(msg.id);
                    return false;
                }
            }
            if let Some(max_id) = max_keep_id {
                if msg.id > max_id {
                    removed_newer += 1;
                    removed_ids.push(msg.id);
                    return false;
                }
            }
            true
        });

        if removed_older > 0 {
            self.has_more_older = true;
        }
        if removed_newer > 0 {
            self.has_more_newer = true;
        }
        if !removed_ids.is_empty() {
            for id in removed_ids {
                self.media.remove(id);
            }
            self.accessibility.rebuild(&self.messages);
            self.scroll.set_item_count(self.messages.len());
        }
        (removed_older, removed_newer)
    }

    /// Reset a trimmed historical window back to the live bottom when the user
    /// presses Jump-to-Bottom while viewing an older slice (`has_more_newer`).
    pub fn reset_to_live_bottom(&mut self, limit: u32) -> Option<(PeerId, Command)> {
        let peer_id = self.peer_id?;
        if !self.has_more_newer {
            return None;
        }
        self.messages.clear();
        self.media = super::MediaTracker::new();
        self.accessibility.rebuild(&self.messages);
        self.has_more_newer = false;
        self.has_more_older = true;
        self.loading_newer = false;
        self.loading_older = true;
        self.pending_page = Some(HistoryDirection::Older);
        self.at_bottom = true;
        self.scroll.set_item_count(0);
        self.bump_structural_for_window_reset();
        let command = Command::LoadHistory {
            peer_id,
            anchor: None,
            limit: limit.clamp(MIN_INITIAL_LIMIT, MAX_INITIAL_LIMIT),
            direction: HistoryDirection::Older,
        };
        Some((peer_id, command))
    }

    /// Clear in-flight history loading flags after a runtime error so the chat
    /// pane never stays stuck in a loading state.
    pub fn clear_loading_on_error(&mut self) {
        self.loading_history = false;
        self.loading_older = false;
        self.loading_newer = false;
        self.pending_page = None;
    }

    fn oldest_positive_id(&self) -> Option<MessageId> {
        self.messages
            .iter()
            .find(|message| message.id.0 > 0)
            .map(|message| message.id)
    }

    fn newest_positive_id(&self) -> Option<MessageId> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.id.0 > 0)
            .map(|message| message.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_and_halfway_preload_follow_six_viewport_window() {
        assert_eq!(initial_window_limit(720.0), 60);
        assert_eq!(partial_page_limit(720.0, 72.0), 30);
        assert_eq!(partial_page_limit(720.0, 240.0), 20);

        // Preload trigger = 1.5x viewport = 1080px (deadband vs 3.0x trim margin).
        assert!(should_preload_older(1080.0, 720.0));
        assert!(!should_preload_older(1200.0, 720.0));

        // Remaining below = 4320 - (2520 + 720) = 1080 <= 1080 -> preload newer.
        assert!(should_preload_newer(2520.0, 4320.0, 720.0));
        assert!(!should_preload_newer(2000.0, 4320.0, 720.0));
    }

    #[test]
    fn trim_plan_leaves_deadband_so_trim_never_retriggers_preload() {
        // 160 items * 72px = 11520px = 16x viewport (720px) > 9x trim threshold.
        let mut list = VirtualList::estimated(160, 72.0, 720.0, 5);
        // User scrolled near top (offset 1080px).
        list.set_scroll_offset(1080.0);
        let visible = list.visible_range();
        let plan = compute_trim_plan(&list, false);
        assert_eq!(plan.trim_head, 0);
        assert!(plan.trim_tail >= 30);
        assert!(160 - plan.trim_tail >= visible.end);

        // After trimming, remaining height below viewport MUST exceed preload threshold!
        list.trim_range(plan.trim_head, plan.trim_tail);
        assert!(
            !should_preload_newer(
                list.scroll_offset(),
                list.total_height(),
                list.viewport_height()
            ),
            "trimming tail must never immediately re-trigger newer preload"
        );

        // User pinned at bottom -> trims older head items only, leaving >= 3x above.
        let mut bottom_list = VirtualList::estimated(160, 72.0, 720.0, 5);
        bottom_list.scroll_to_bottom();
        let visible_bottom = bottom_list.visible_range();
        let plan_bottom = compute_trim_plan(&bottom_list, true);
        assert!(plan_bottom.trim_head >= 30);
        assert_eq!(plan_bottom.trim_tail, 0);
        assert!(plan_bottom.trim_head <= visible_bottom.start);
        bottom_list.trim_range(plan_bottom.trim_head, plan_bottom.trim_tail);
        assert!(
            !should_preload_older(bottom_list.scroll_offset(), bottom_list.viewport_height()),
            "trimming head must never immediately re-trigger older preload"
        );
    }
}
