//! Message history state: reducer, pagination, selection, media, read
//! receipts, virtualization, and accessibility.

pub mod accessibility;
pub mod actions;
pub mod header;
pub mod media;
pub mod navigation;
pub mod perf;
pub mod read;
pub mod rich_text;
pub mod rows;
pub mod virtualize;
pub mod window;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Instant;

use tgx_core::api::{Command, Event, HistoryDirection};
use tgx_core::model::{LocalMessageId, MediaKind, Message, MessageId, PeerId, SendState};

use crate::chat_list::ChatListState;
use crate::i18n::MessageKey;

pub use accessibility::{
    HistoryAccessibility, HistoryAccessibilityChecklist, HistoryKey, HistoryKeyOutcome,
};
pub use actions::{
    context_menu, copy_text, ContextMenuItem, MessageContextAction, MessageContextMenu,
    PendingDelete, SelectionState,
};
pub use header::{ChatHeaderState, ChatStatus};
pub use media::{MediaPhase, MediaTracker, MediaViewState};
pub use perf::{measure_fixture, MessageListPerfFixture, PERF_MESSAGE_COUNT};
pub use read::{ReadScheduler, READ_RECEIPT_DEBOUNCE};
pub use rich_text::{render, LinkTarget, RichLink, RichSpan, RichText, TextStyle};
pub use rows::{
    append_items, build_items, estimated_item_height, format_date, ForwardHeader, MessageBubble,
    MessageHeader, MessageListItem, ReplyHeader,
};
pub use virtualize::{
    ScrollAnchor, VirtualList, DEFAULT_MESSAGE_ESTIMATE, DEFAULT_MESSAGE_HEIGHT,
    DEFAULT_MESSAGE_OVERSCAN,
};
pub use window::{
    average_row_height, compute_trim_plan, initial_window_limit, partial_page_limit,
    should_preload_newer, should_preload_older, WindowTrimPlan, PRELOAD_HALFWAY_MULTIPLIER,
    TRIM_VIEWPORT_MULTIPLIER, WINDOW_VIEWPORT_MULTIPLIER,
};

pub const DEFAULT_HISTORY_LIMIT: u32 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryApplyOutcome {
    pub peer_id: PeerId,
    pub direction: HistoryDirection,
    pub added: usize,
    pub prepended: usize,
    pub has_more: bool,
    pub ignored: bool,
}

impl Default for HistoryApplyOutcome {
    fn default() -> Self {
        Self {
            peer_id: PeerId(0),
            direction: HistoryDirection::Older,
            added: 0,
            prepended: 0,
            has_more: false,
            ignored: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageActionOutcome {
    Copy(String),
    Reply {
        message_id: MessageId,
    },
    Edit {
        message_id: MessageId,
        text: String,
    },
    Command(Command),
    Confirmation {
        action: MessageContextAction,
        message_ids: Vec<MessageId>,
        message: MessageKey,
    },
    NeedsForwardTarget(Vec<MessageId>),
    Selected(MessageId),
    Disabled(MessageKey),
    Error(MessageKey),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MessageListState {
    pub peer_id: Option<PeerId>,
    pub messages: Vec<Message>,
    pub cached_loaded: bool,
    pub history_loaded: bool,
    pub loading_history: bool,
    pub loading_older: bool,
    pub loading_newer: bool,
    pub has_more_older: bool,
    pub has_more_newer: bool,
    pub gap_detected: bool,
    pub pending_page: Option<HistoryDirection>,
    pub unread_divider: Option<MessageId>,
    pub unread_count: u32,
    pub selection: SelectionState,
    pub media: MediaTracker,
    pub read: ReadScheduler,
    pub scroll: VirtualList,
    pub accessibility: HistoryAccessibility,
    pub context_menu: Option<MessageContextMenu>,
    pub pending_delete: Option<PendingDelete>,
    pub reply_target: Option<MessageId>,
    pub edit_target: Option<MessageId>,
    pub send_errors: HashMap<LocalMessageId, String>,
    pub jump_target: Option<MessageId>,
    pub at_bottom: bool,
    pub last_error: Option<MessageKey>,
    pub self_peer_id: Option<PeerId>,
    pub full_sorts: u32,
    pub incremental_updates: u32,
    render_revision: u64,
    non_append_revision: u64,
    media_changed: Vec<MessageId>,
}

impl MessageListState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select(&mut self, peer_id: PeerId) {
        let self_peer_id = self.self_peer_id;
        *self = Self {
            peer_id: Some(peer_id),
            loading_history: true,
            pending_page: Some(HistoryDirection::Older),
            at_bottom: true,
            self_peer_id,
            render_revision: 1,
            non_append_revision: 1,
            ..Self::default()
        };
        self.read.reset(peer_id);
    }

    pub fn render_revision(&self) -> u64 {
        self.render_revision
    }

    pub fn non_append_revision(&self) -> u64 {
        self.non_append_revision
    }

    fn touch_append(&mut self) {
        self.render_revision = self.render_revision.wrapping_add(1);
    }

    pub(crate) fn bump_structural_for_window_reset(&mut self) {
        self.touch_structural();
    }

    fn touch_structural(&mut self) {
        self.render_revision = self.render_revision.wrapping_add(1);
        self.non_append_revision = self.non_append_revision.wrapping_add(1);
    }

    fn queue_media_update(&mut self, message_id: MessageId) {
        if !self.media_changed.contains(&message_id) {
            self.media_changed.push(message_id);
        }
    }

    /// Drain message ids whose media state changed without invalidating
    /// message structure or text layout. Callers patch cached bubbles in place.
    pub fn take_media_updates(&mut self) -> Vec<MessageId> {
        std::mem::take(&mut self.media_changed)
    }

    pub fn set_self_peer_id(&mut self, peer_id: PeerId) {
        if self.self_peer_id != Some(peer_id) {
            self.self_peer_id = Some(peer_id);
            self.touch_structural();
        }
    }

    pub fn message(&self, message_id: MessageId) -> Option<&Message> {
        self.messages
            .iter()
            .find(|message| message.id == message_id)
    }

    pub fn message_mut(&mut self, message_id: MessageId) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .find(|message| message.id == message_id)
    }

    pub fn apply_cached(&mut self, peer_id: PeerId, messages: Vec<Message>) {
        if self.peer_id != Some(peer_id) {
            return;
        }
        let mut messages = messages;
        if !messages
            .windows(2)
            .all(|pair| cmp_message(&pair[0], &pair[1]) != Ordering::Greater)
        {
            messages.sort_by(cmp_message);
        }
        self.messages = messages.into_iter().map(normalize_message).collect();
        self.cached_loaded = !self.messages.is_empty();
        self.scroll.set_item_count(self.messages.len());
        self.scroll.scroll_to_bottom();
        self.at_bottom = true;
        self.full_sorts = self.full_sorts.saturating_add(1);
        self.sync_derived();
        self.touch_structural();
    }

    pub fn apply_history_page(&mut self, peer_id: PeerId, messages: Vec<Message>) {
        let _ = self.apply_history_page_has_more(peer_id, messages, false);
    }

    pub fn apply_history_page_has_more(
        &mut self,
        peer_id: PeerId,
        messages: Vec<Message>,
        has_more: bool,
    ) -> HistoryApplyOutcome {
        if self.peer_id != Some(peer_id) {
            return HistoryApplyOutcome::default();
        }
        let previous_len = self.messages.len();
        let previous_oldest = self.oldest_message_key();
        let old_scroll_offset = self.scroll.scroll_offset();
        let old_anchor = self.scroll.anchor();
        let was_initial = previous_len == 0;
        let direction = self
            .pending_page
            .unwrap_or_else(|| infer_direction(&self.messages, &messages));
        let mut added = 0;
        for message in messages {
            let change = self.upsert_internal(message);
            if let UpsertChange::Inserted { index } | UpsertChange::Replaced { index, .. } = change
            {
                added += 1;
                let updated = &self.messages[index];
                self.media.sync_message(updated);
            }
        }
        self.scroll.set_item_count(self.messages.len());
        let prepended = if previous_len > 0 && direction == HistoryDirection::Older {
            previous_oldest
                .as_ref()
                .and_then(|key| {
                    self.messages
                        .iter()
                        .position(|message| message_key(message) == *key)
                })
                .unwrap_or(0)
        } else {
            0
        };
        if prepended > 0 {
            let shift: f32 = (0..prepended)
                .map(|index| self.scroll.height_for(index))
                .sum();
            self.scroll.set_scroll_offset(old_scroll_offset + shift);
            let _ = old_anchor;
        } else if was_initial && !self.messages.is_empty() {
            self.scroll.scroll_to_bottom();
        }
        match direction {
            HistoryDirection::Older => {
                self.has_more_older = has_more;
                self.loading_older = false;
            }
            HistoryDirection::Newer => {
                self.has_more_newer = has_more;
                self.loading_newer = false;
            }
        }
        self.loading_history = false;
        self.history_loaded = true;
        self.gap_detected = false;
        self.pending_page = None;
        self.at_bottom = self.scroll.is_at_bottom();
        self.full_sorts = self.full_sorts.saturating_add(1);
        self.accessibility.rebuild(&self.messages);
        self.ensure_unread_divider();
        self.touch_structural();
        HistoryApplyOutcome {
            peer_id,
            direction,
            added,
            prepended,
            has_more,
            ignored: false,
        }
    }

    pub fn begin_history_page(&mut self, direction: HistoryDirection) {
        self.pending_page = Some(direction);
        match direction {
            HistoryDirection::Older => {
                self.loading_older = true;
                if !self.history_loaded {
                    self.loading_history = true;
                }
            }
            HistoryDirection::Newer => self.loading_newer = true,
        }
    }

    /// Build an older/newer page request when one is not already in flight and
    /// the current page reports more data.
    pub fn history_page_command(&mut self, direction: HistoryDirection) -> Option<Command> {
        let peer_id = self.peer_id?;
        match direction {
            HistoryDirection::Older => {
                if self.loading_older || (self.history_loaded && !self.has_more_older) {
                    return None;
                }
                self.loading_older = true;
                self.pending_page = Some(direction);
                Some(Command::LoadHistory {
                    peer_id,
                    anchor: self.oldest_message_id(),
                    limit: DEFAULT_HISTORY_LIMIT,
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
                    anchor: self.newest_message_id(),
                    limit: DEFAULT_HISTORY_LIMIT,
                    direction,
                })
            }
        }
    }

    pub fn recover_gap_command(&mut self) -> Option<Command> {
        let peer_id = self.peer_id?;
        if !self.gap_detected {
            return None;
        }
        self.pending_page = Some(HistoryDirection::Older);
        self.loading_older = true;
        Some(Command::LoadHistory {
            peer_id,
            anchor: None,
            limit: DEFAULT_HISTORY_LIMIT,
            direction: HistoryDirection::Older,
        })
    }

    pub fn upsert_message(&mut self, message: Message) -> bool {
        let was_at_bottom = self.at_bottom || self.scroll.is_at_bottom();
        let change = self.upsert_internal(message);
        let changed = !matches!(change, UpsertChange::Unchanged);
        if changed {
            self.scroll.set_item_count(self.messages.len());
            if was_at_bottom {
                self.scroll.scroll_to_bottom();
            }
            self.at_bottom = self.scroll.is_at_bottom();
            self.incremental_updates = self.incremental_updates.saturating_add(1);
            match change {
                UpsertChange::Inserted { index } if index + 1 == self.messages.len() => {
                    let inserted = &self.messages[index];
                    self.media.sync_message(inserted);
                    self.accessibility.push_back(inserted.id);
                    self.ensure_unread_divider();
                    self.touch_append();
                }
                UpsertChange::Replaced {
                    index,
                    previous_id,
                    previous_index,
                } => {
                    let replaced = &self.messages[index];
                    self.media.sync_message(replaced);
                    if index != previous_index || replaced.id != previous_id {
                        self.accessibility.rebuild(&self.messages);
                    }
                    self.ensure_unread_divider();
                    self.touch_structural();
                }
                UpsertChange::Inserted { .. } | UpsertChange::Unchanged => {
                    if changed {
                        self.sync_derived();
                        self.touch_structural();
                    }
                }
            }
        }
        changed
    }

    pub fn remove_local_id(&mut self, local_id: &LocalMessageId) -> bool {
        let Some(index) = self
            .messages
            .iter()
            .position(|message| message.local_id.as_ref() == Some(local_id))
        else {
            return false;
        };
        let was_at_bottom = self.at_bottom || self.scroll.is_at_bottom();
        let removed = self.messages.remove(index);
        self.scroll.set_item_count(self.messages.len());
        if was_at_bottom {
            self.scroll.scroll_to_bottom();
        }
        self.media.remove(removed.id);
        self.accessibility.remove(removed.id);
        self.at_bottom = self.scroll.is_at_bottom();
        self.send_errors.remove(local_id);
        self.ensure_unread_divider();
        self.touch_structural();
        true
    }

    pub fn remove_message(&mut self, message_id: MessageId) -> bool {
        let Some(index) = self
            .messages
            .iter()
            .position(|message| message.id == message_id)
        else {
            return false;
        };
        let was_at_bottom = self.at_bottom || self.scroll.is_at_bottom();
        self.messages.remove(index);
        self.scroll.set_item_count(self.messages.len());
        if was_at_bottom {
            self.scroll.scroll_to_bottom();
        }
        self.at_bottom = self.scroll.is_at_bottom();
        self.selection.toggle_if_selected(message_id);
        self.media.remove(message_id);
        if self.reply_target == Some(message_id) {
            self.reply_target = None;
        }
        if self.edit_target == Some(message_id) {
            self.edit_target = None;
        }
        if self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.message_id == message_id)
        {
            self.context_menu = None;
        }
        if self.unread_divider == Some(message_id) {
            self.refresh_unread_divider();
        }
        self.accessibility.remove(message_id);
        self.incremental_updates = self.incremental_updates.saturating_add(1);
        self.touch_structural();
        true
    }

    pub fn apply_event(&mut self, event: &Event) -> Vec<Command> {
        match event {
            Event::SelfUpdated { peer } => {
                self.set_self_peer_id(peer.id);
                return Vec::new();
            }
            Event::HistoryPageLoaded {
                peer_id,
                messages,
                has_more,
                ..
            } => {
                let _ = self.apply_history_page_has_more(*peer_id, messages.clone(), *has_more);
                return Vec::new();
            }
            Event::HistoryGapDetected { peer_id, .. } => {
                if self.peer_id == Some(*peer_id) {
                    self.gap_detected = true;
                    return self.recover_gap_command().into_iter().collect();
                }
                return Vec::new();
            }
            Event::MessageUpserted { message } => {
                if self.peer_id == Some(message.peer_id) {
                    self.upsert_message(message.clone());
                }
            }
            Event::MessageSendAcked { local_id, message } => {
                if self.peer_id == Some(message.peer_id) {
                    self.remove_by_local_id(local_id);
                    self.send_errors.remove(local_id);
                    self.upsert_message(message.clone());
                }
            }
            Event::MessageSendFailed { local_id, error } => {
                if let Some(message) = self
                    .messages
                    .iter_mut()
                    .find(|message| message.local_id.as_ref() == Some(local_id))
                {
                    message.send_state = SendState::Failed;
                    self.send_errors.insert(local_id.clone(), error.to_string());
                    self.incremental_updates = self.incremental_updates.saturating_add(1);
                    self.touch_structural();
                }
            }
            Event::MessageEdited { message } => {
                if self.peer_id == Some(message.peer_id) {
                    self.upsert_message(message.clone());
                }
            }
            Event::MessageReactionsUpdated {
                peer_id,
                message_id,
                reactions,
            } => {
                if self.peer_id == Some(*peer_id) {
                    let changed = self.message_mut(*message_id).is_some_and(|message| {
                        if message.reactions == *reactions {
                            false
                        } else {
                            message.reactions = reactions.clone();
                            true
                        }
                    });
                    if changed {
                        self.incremental_updates = self.incremental_updates.saturating_add(1);
                        self.touch_structural();
                    }
                }
            }
            Event::UploadFinished {
                message: Some(message),
                ..
            } => {
                if self.peer_id == Some(message.peer_id) {
                    self.upsert_message(message.clone());
                }
            }
            Event::MessageDeleted {
                peer_id,
                message_id,
            } => {
                if self.peer_id == Some(*peer_id) {
                    self.remove_message(*message_id);
                }
            }
            Event::DownloadProgress {
                peer_id,
                message_id,
                downloaded,
                total,
                ..
            } => {
                if self.peer_id == Some(*peer_id)
                    && self
                        .media
                        .on_progress(*peer_id, *message_id, *downloaded, *total)
                {
                    self.queue_media_update(*message_id);
                }
            }
            Event::DownloadFinished { request_id, path } => {
                if let Some(message_id) = self.media.on_finished(*request_id, path.clone()) {
                    self.queue_media_update(message_id);
                }
            }
            Event::DownloadStopped { request_id } => {
                if let Some(message_id) = self.media.on_stopped(*request_id) {
                    self.queue_media_update(message_id);
                }
            }
            Event::ThumbnailReady {
                peer_id,
                message_id,
                path,
                ..
            } if self.peer_id == Some(*peer_id) => {
                if self.media.on_thumbnail(*message_id, path.clone()) {
                    self.queue_media_update(*message_id);
                }
            }
            Event::ThumbnailFailed {
                request_id,
                peer_id,
                message_id,
                retryable,
            } if self.peer_id == Some(*peer_id) => {
                if self.media.on_thumbnail_failed(
                    *message_id,
                    Some(*request_id),
                    *retryable,
                    Instant::now(),
                ) {
                    self.queue_media_update(*message_id);
                }
            }
            Event::Error {
                request_id: Some(request_id),
                error,
            } => {
                if let Some(message_id) = self.media.on_error(*request_id, error) {
                    self.queue_media_update(message_id);
                }
            }
            Event::ReadReceiptChanged {
                peer_id,
                up_to_message_id,
            } => {
                self.read.on_receipt(*peer_id, *up_to_message_id);
            }
            Event::UnreadChanged {
                peer_id,
                unread_count,
            } if self.peer_id == Some(*peer_id) => {
                self.set_unread_count(*unread_count);
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn set_unread_count(&mut self, unread_count: u32) {
        self.unread_count = unread_count;
        if unread_count == 0 {
            self.unread_divider = None;
        } else if self.unread_divider.is_none() {
            self.refresh_unread_divider();
        }
    }

    pub fn clear_unread_divider(&mut self) {
        self.unread_divider = None;
    }

    pub fn unread_divider_index(&self) -> Option<usize> {
        let divider = self.unread_divider?;
        self.messages
            .iter()
            .position(|message| message.id == divider)
    }

    fn refresh_unread_divider(&mut self) {
        if self.unread_count == 0 {
            self.unread_divider = None;
            return;
        }
        let len = self.messages.len();
        if len == 0 {
            self.unread_divider = None;
            return;
        }
        let index = len.saturating_sub(self.unread_count as usize);
        self.unread_divider = self
            .messages
            .get(index)
            .map(|message| message.id)
            .filter(|id| id.0 > 0);
    }

    fn ensure_unread_divider(&mut self) {
        if self.unread_count == 0 {
            self.unread_divider = None;
            return;
        }
        if let Some(divider) = self.unread_divider {
            if self.messages.iter().any(|message| message.id == divider) {
                return;
            }
        }
        self.refresh_unread_divider();
    }

    fn sync_derived(&mut self) {
        self.media.seed(&self.messages);
        self.accessibility.rebuild(&self.messages);
        self.ensure_unread_divider();
    }

    fn upsert_internal(&mut self, message: Message) -> UpsertChange {
        let message = normalize_message(message);
        let existing_index = if let Some(local_id) = &message.local_id {
            self.messages.iter().position(|existing| {
                existing.local_id.as_ref() == Some(local_id)
                    || (message.id.0 > 0 && existing.id == message.id)
            })
        } else if message.id.0 > 0 {
            let key = (message.date, message.id);
            let index = self
                .messages
                .partition_point(|existing| (existing.date, existing.id) < key);
            self.messages
                .get(index)
                .filter(|existing| existing.id == message.id)
                .map(|_| index)
        } else {
            None
        };
        if let Some(previous_index) = existing_index {
            let previous_id = self.messages[previous_index].id;
            if self.messages[previous_index] == message {
                return UpsertChange::Unchanged;
            }
            self.messages.remove(previous_index);
            let index = self
                .messages
                .partition_point(|existing| cmp_message(existing, &message) == Ordering::Less);
            self.messages.insert(index, message);
            return UpsertChange::Replaced {
                index,
                previous_id,
                previous_index,
            };
        }
        let index = self
            .messages
            .partition_point(|existing| cmp_message(existing, &message) == Ordering::Less);
        self.messages.insert(index, message);
        UpsertChange::Inserted { index }
    }

    fn remove_by_local_id(&mut self, local_id: &LocalMessageId) -> bool {
        let Some(index) = self
            .messages
            .iter()
            .position(|message| message.local_id.as_ref() == Some(local_id))
        else {
            return false;
        };
        self.messages.remove(index);
        true
    }

    fn oldest_message_id(&self) -> Option<MessageId> {
        self.messages
            .iter()
            .find(|message| message.id.0 > 0)
            .map(|message| message.id)
    }

    fn newest_message_id(&self) -> Option<MessageId> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.id.0 > 0)
            .map(|message| message.id)
    }

    fn oldest_message_key(&self) -> Option<MessageSortKey> {
        self.messages.first().map(message_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct MessageSortKey {
    date: i64,
    id: i32,
    local: String,
}

fn message_key(message: &Message) -> MessageSortKey {
    MessageSortKey {
        date: message.date,
        id: message.id.0,
        local: message
            .local_id
            .as_ref()
            .map(|local| local.0.clone())
            .unwrap_or_default(),
    }
}

enum UpsertChange {
    Unchanged,
    Replaced {
        index: usize,
        previous_id: MessageId,
        previous_index: usize,
    },
    Inserted {
        index: usize,
    },
}

fn cmp_message(a: &Message, b: &Message) -> Ordering {
    a.date
        .cmp(&b.date)
        .then_with(|| a.id.cmp(&b.id))
        .then_with(|| {
            a.local_id
                .as_ref()
                .map(|local| local.0.as_str())
                .cmp(&b.local_id.as_ref().map(|local| local.0.as_str()))
        })
}

/// Legacy cached messages may still carry the old WebPage preview media kind.
/// Strip it so links render as plain text with no preview card or download.
fn normalize_message(mut message: Message) -> Message {
    if message
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Link)
    {
        message.media = None;
    }
    message
}

fn infer_direction(existing: &[Message], incoming: &[Message]) -> HistoryDirection {
    let Some(existing_oldest) = existing.first() else {
        return HistoryDirection::Older;
    };
    let existing_newest = existing.last().unwrap_or(existing_oldest);
    let incoming_older = incoming
        .iter()
        .any(|message| cmp_message(message, existing_oldest) == Ordering::Less);
    let incoming_newer = incoming
        .iter()
        .any(|message| cmp_message(message, existing_newest) == Ordering::Greater);
    if incoming_newer && !incoming_older {
        HistoryDirection::Newer
    } else {
        HistoryDirection::Older
    }
}

#[cfg(test)]
mod tests;
