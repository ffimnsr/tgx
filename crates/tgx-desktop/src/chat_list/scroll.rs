//! Scroll-offset helpers for chat-list view transitions.

use super::ChatListState;

impl ChatListState {
    /// Jump back to the top when the visible list changes identity (folder
    /// switch or search query change). Leaving a stale pixel offset makes the
    /// virtual window start past the new, shorter row list and renders as an
    /// empty chat list.
    pub fn reset_scroll(&mut self) {
        self.scroll_offset = 0.0;
    }
}
