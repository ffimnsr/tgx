//! Message history state: reducer, pagination, selection, media, read
//! receipts, virtualization, and accessibility.

pub mod accessibility;
pub mod actions;
pub mod header;
pub mod media;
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
use tgx_core::model::{LocalMessageId, Message, MessageId, PeerId, SendState};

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
        self.messages = messages;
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

    pub fn jump_to_bottom(&mut self) -> Option<MessageId> {
        self.scroll.scroll_to_bottom();
        self.at_bottom = true;
        self.unread_divider = None;
        let target = self.messages.last().map(|message| message.id);
        if let Some(target) = target {
            self.accessibility.focus(target);
        } else {
            self.accessibility.focus_last();
        }
        self.jump_target = target;
        target
    }

    pub fn jump_to_message(&mut self, message_id: MessageId) -> bool {
        let Some(index) = self
            .messages
            .iter()
            .position(|message| message.id == message_id)
        else {
            return false;
        };
        self.scroll.scroll_to_index(index);
        self.at_bottom = self.scroll.is_at_bottom();
        self.accessibility.focus(message_id);
        self.jump_target = Some(message_id);
        true
    }

    pub fn jump_to_unread(&mut self) -> Option<MessageId> {
        let index = self.unread_divider_index()?;
        let message_id = self.messages.get(index)?.id;
        self.scroll.scroll_to_index(index);
        self.at_bottom = self.scroll.is_at_bottom();
        self.accessibility.focus(message_id);
        self.jump_target = Some(message_id);
        Some(message_id)
    }

    pub fn visible_range(&self) -> crate::chat_list::VisibleRange {
        self.scroll.visible_range()
    }

    pub fn visible_message_ids(&self) -> Vec<MessageId> {
        let range = self.scroll.visible_range();
        self.messages[range.start..range.end]
            .iter()
            .map(|message| message.id)
            .collect()
    }

    pub fn visible_messages(&self) -> Vec<&Message> {
        let range = self.scroll.visible_range();
        self.messages[range.start..range.end].iter().collect()
    }

    pub fn update_visible_read(&mut self, now: Instant) -> bool {
        let Some(peer_id) = self.peer_id else {
            return false;
        };
        let ids = self.visible_message_ids();
        self.read.on_visible(peer_id, ids, now)
    }

    pub fn tick_read(&mut self, now: Instant) -> Option<Command> {
        self.read.tick(now)
    }

    pub fn set_viewport_height(&mut self, height: f32) {
        self.scroll.set_viewport_height(height);
        self.at_bottom = self.scroll.is_at_bottom();
    }

    pub fn scroll_by(&mut self, delta: f32) {
        self.scroll
            .set_scroll_offset(self.scroll.scroll_offset() + delta);
        self.at_bottom = self.scroll.is_at_bottom();
    }

    pub fn items(&self, peers: &ChatListState) -> Vec<MessageListItem> {
        build_items(
            &self.messages,
            peers,
            self.self_peer_id,
            &self.media,
            &self.send_errors,
        )
    }

    pub fn media_download_command(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Option<Command> {
        let message = self.message(message_id)?;
        self.media.download_command(peer_id, message)
    }

    pub fn note_download_request(
        &mut self,
        request_id: tgx_core::api::RequestId,
        message_id: MessageId,
    ) {
        self.media.begin_download(request_id, message_id);
        self.queue_media_update(message_id);
    }

    pub fn open_context_menu(&mut self, message_id: MessageId) -> Option<MessageContextMenu> {
        let message = self.message(message_id)?.clone();
        let menu = context_menu(&message);
        self.context_menu = Some(menu.clone());
        Some(menu)
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu = None;
    }

    pub fn perform_action(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        action: MessageContextAction,
        forward_to: Option<PeerId>,
    ) -> MessageActionOutcome {
        let Some(message) = self.message(message_id).cloned() else {
            return MessageActionOutcome::Error(MessageKey::MainMessageNotFound);
        };
        match action {
            MessageContextAction::Copy => {
                if message.text.trim().is_empty() {
                    MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable)
                } else {
                    MessageActionOutcome::Copy(copy_text(&message))
                }
            }
            MessageContextAction::Select => {
                self.selection.enter(message_id);
                MessageActionOutcome::Selected(message_id)
            }
            MessageContextAction::Reply => {
                if message_id.0 <= 0 || message.service.is_some() {
                    return MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable);
                }
                self.reply_target = Some(message_id);
                MessageActionOutcome::Reply { message_id }
            }
            MessageContextAction::Edit => {
                if !message.outbound
                    || message_id.0 <= 0
                    || message.service.is_some()
                    || message.text.trim().is_empty()
                {
                    return MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable);
                }
                self.edit_target = Some(message_id);
                MessageActionOutcome::Edit {
                    message_id,
                    text: message.text.clone(),
                }
            }
            MessageContextAction::Forward => {
                if message_id.0 <= 0 || message.service.is_some() {
                    return MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable);
                }
                match forward_to {
                    Some(to_peer) => MessageActionOutcome::Command(Command::ForwardMessages {
                        from_peer: peer_id,
                        to_peer,
                        message_ids: vec![message_id],
                    }),
                    None => MessageActionOutcome::NeedsForwardTarget(vec![message_id]),
                }
            }
            MessageContextAction::Delete => {
                if message_id.0 <= 0 {
                    return MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable);
                }
                let message_ids = vec![message_id];
                self.pending_delete = Some(PendingDelete {
                    peer_id,
                    message_ids: message_ids.clone(),
                });
                MessageActionOutcome::Confirmation {
                    action: MessageContextAction::Delete,
                    message_ids,
                    message: MessageKey::MainDeleteConfirm,
                }
            }
            MessageContextAction::Download => {
                match self.media_download_command(peer_id, message_id) {
                    Some(command) => MessageActionOutcome::Command(command),
                    None => MessageActionOutcome::Disabled(MessageKey::MainActionUnavailable),
                }
            }
        }
    }

    pub fn confirm_pending_delete(&mut self) -> Option<Command> {
        let pending = self.pending_delete.take()?;
        Some(Command::DeleteMessages {
            peer_id: pending.peer_id,
            message_ids: pending.message_ids,
        })
    }

    pub fn cancel_pending_delete(&mut self) {
        self.pending_delete = None;
    }

    pub fn selected_copy_text(&self) -> String {
        self.selection.copy_selected_text(&self.messages)
    }

    pub fn handle_history_key(&mut self, key: HistoryKey) -> HistoryKeyOutcome {
        match key {
            HistoryKey::Next => self.focus_move(true),
            HistoryKey::Previous => self.focus_move(false),
            HistoryKey::Home => {
                let focused = self.accessibility.focus_first();
                if let Some(id) = focused {
                    self.jump_to_message(id);
                }
                HistoryKeyOutcome::Focus(focused)
            }
            HistoryKey::End => {
                let focused = self.jump_to_bottom();
                HistoryKeyOutcome::Focus(focused)
            }
            HistoryKey::PageDown => {
                self.scroll_by(self.scroll.viewport_height() * 0.9);
                HistoryKeyOutcome::Scrolled
            }
            HistoryKey::PageUp => {
                self.scroll_by(-self.scroll.viewport_height() * 0.9);
                HistoryKeyOutcome::Scrolled
            }
            HistoryKey::Copy => {
                let Some(focused) = self.accessibility.focused else {
                    return HistoryKeyOutcome::Ignored;
                };
                let Some(message) = self.message(focused) else {
                    return HistoryKeyOutcome::Ignored;
                };
                HistoryKeyOutcome::Copy(copy_text(message))
            }
            HistoryKey::ContextMenu => {
                let Some(focused) = self.accessibility.focused else {
                    return HistoryKeyOutcome::Ignored;
                };
                if self.open_context_menu(focused).is_some() {
                    HistoryKeyOutcome::ContextMenu(focused)
                } else {
                    HistoryKeyOutcome::Ignored
                }
            }
            HistoryKey::ToggleSelection => {
                let Some(focused) = self.accessibility.focused else {
                    return HistoryKeyOutcome::Ignored;
                };
                self.selection.toggle(focused);
                HistoryKeyOutcome::SelectionToggled(focused)
            }
            HistoryKey::Escape => {
                if self.selection.active {
                    self.selection.exit();
                    HistoryKeyOutcome::SelectionCleared
                } else if self.context_menu.is_some() {
                    self.close_context_menu();
                    HistoryKeyOutcome::Ignored
                } else {
                    HistoryKeyOutcome::Ignored
                }
            }
        }
    }

    pub fn accessibility_checklist(&self) -> HistoryAccessibilityChecklist {
        self.accessibility.checklist(&self.messages)
    }

    fn focus_move(&mut self, forward: bool) -> HistoryKeyOutcome {
        let focused = if forward {
            self.accessibility.focus_next()
        } else {
            self.accessibility.focus_previous()
        };
        if let Some(id) = focused {
            self.jump_to_message(id);
        }
        HistoryKeyOutcome::Focus(focused)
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
