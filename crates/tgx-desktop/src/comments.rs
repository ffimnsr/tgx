//! Channel post comment-thread state.
//!
//! Comments live in the linked discussion supergroup. The thread state keeps an
//! independent [`MessageListState`] keyed by that discussion peer while the
//! original chat pane remains mounted underneath.

use tgx_core::api::{Command, Event, HistoryDirection, RequestId};
use tgx_core::model::{Message, MessageId, PeerId};

use crate::chat_list::ChatListState;
use crate::main_state::MainState;
use crate::message_list::{MediaTracker, MediaViewState, MessageListItem, MessageListState};

/// Page size used when loading the latest comments or an older page.
pub const COMMENTS_PAGE_LIMIT: u32 = 50;

#[derive(Debug, Clone, PartialEq)]
pub struct CommentsThreadState {
    pub origin_peer_id: PeerId,
    pub origin_message_id: MessageId,
    pub discussion_peer_id: Option<PeerId>,
    pub discussion_root_id: Option<MessageId>,
    pub list: MessageListState,
    pub total_count: u32,
    pub loading: bool,
    pub loading_older: bool,
    pub loaded: bool,
    pub failed: bool,
    pub has_more: bool,
    pub request_id: Option<RequestId>,
}

impl CommentsThreadState {
    pub fn new(
        origin_peer_id: PeerId,
        origin_message_id: MessageId,
        comment_count: u32,
        self_peer_id: Option<PeerId>,
    ) -> Self {
        let mut list = MessageListState::new();
        if let Some(peer_id) = self_peer_id {
            list.set_self_peer_id(peer_id);
        }
        Self {
            origin_peer_id,
            origin_message_id,
            discussion_peer_id: None,
            discussion_root_id: None,
            list,
            total_count: comment_count,
            loading: true,
            loading_older: false,
            loaded: false,
            failed: false,
            has_more: false,
            request_id: None,
        }
    }

    pub fn initial_command(&self) -> Command {
        Command::LoadComments {
            peer_id: self.origin_peer_id,
            message_id: self.origin_message_id,
            anchor: None,
            limit: COMMENTS_PAGE_LIMIT,
        }
    }

    pub fn retry(&mut self) -> Command {
        self.loading = true;
        self.failed = false;
        self.initial_command()
    }

    pub fn older_command(&mut self) -> Option<Command> {
        if self.loading || self.loading_older || !self.loaded || !self.has_more {
            return None;
        }
        let anchor = self.list.messages.first()?.id;
        self.loading_older = true;
        self.list.begin_history_page(HistoryDirection::Older);
        Some(Command::LoadComments {
            peer_id: self.origin_peer_id,
            message_id: self.origin_message_id,
            anchor: Some(anchor),
            limit: COMMENTS_PAGE_LIMIT,
        })
    }

    /// Apply one comment page. Returns true when this completed the initial
    /// load so the view can scroll to the newest comment.
    pub fn apply_loaded(
        &mut self,
        discussion_peer_id: Option<PeerId>,
        discussion_root_id: Option<MessageId>,
        comments: &[Message],
        total_count: Option<u32>,
        has_more: bool,
    ) -> bool {
        let initial = !self.loaded;
        if let Some(peer_id) = discussion_peer_id {
            self.discussion_peer_id = Some(peer_id);
        }
        if let Some(root_id) = discussion_root_id {
            self.discussion_root_id = Some(root_id);
        }
        self.total_count = self
            .total_count
            .max(total_count.unwrap_or(0))
            .max(comments.len() as u32);

        let target_peer = self
            .discussion_peer_id
            .or(Some(self.origin_peer_id))
            .unwrap_or(self.origin_peer_id);
        if self.list.peer_id != Some(target_peer) {
            self.list.select(target_peer);
        } else {
            self.list.begin_history_page(HistoryDirection::Older);
        }
        let mut page = comments.to_vec();
        page.sort_by_key(|message| (message.date, message.id));
        let outcome = self
            .list
            .apply_history_page_has_more(target_peer, page, has_more);
        self.has_more = outcome.has_more;
        self.loading = false;
        self.loading_older = false;
        self.loaded = true;
        self.failed = false;
        initial
    }

    pub fn apply_failed(&mut self) {
        self.loading = false;
        self.loading_older = false;
        self.failed = self.list.messages.is_empty();
    }

    pub fn is_discussion_peer(&self, peer_id: PeerId) -> bool {
        self.discussion_peer_id == Some(peer_id)
    }

    pub fn has_message(&self, message_id: MessageId) -> bool {
        self.list.message(message_id).is_some()
    }

    /// Apply runtime updates that belong to the open comment thread.
    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::MessageUpserted { message } => {
                if self.is_discussion_peer(message.peer_id)
                    && (self.has_message(message.id)
                        || self
                            .discussion_root_id
                            .is_some_and(|root| message.reply_to_message_id == Some(root)))
                {
                    self.list.upsert_message(message.clone());
                    self.total_count = self.total_count.max(self.list.messages.len() as u32);
                }
            }
            Event::MessageEdited { message } => {
                if self.is_discussion_peer(message.peer_id) && self.has_message(message.id) {
                    self.list.upsert_message(message.clone());
                }
            }
            Event::MessageSendAcked { message, .. } if self.is_discussion_peer(message.peer_id) => {
                let _ = self.list.apply_event(event);
                self.total_count = self.total_count.max(self.list.messages.len() as u32);
            }
            Event::MessageSendFailed { .. }
            | Event::MessageReactionsUpdated { .. }
            | Event::MessageDeleted { .. }
            | Event::DownloadProgress { .. }
            | Event::DownloadFinished { .. }
            | Event::ThumbnailReady { .. }
            | Event::ThumbnailFailed { .. }
            | Event::SelfUpdated { .. } => {
                let _ = self.list.apply_event(event);
            }
            _ => {}
        }
    }

    pub fn items(&self, peers: &ChatListState) -> Vec<MessageListItem> {
        self.list.items(peers)
    }
}

/// Human-readable label for a comment action/button.
pub fn comments_label(count: u32) -> String {
    match count {
        0 => "Comments".to_string(),
        1 => "1 comment".to_string(),
        count => format!("{count} comments"),
    }
}

impl MainState {
    /// Open the comment thread for one channel post and return the initial
    /// load command. The original post must be present in the active history.
    pub fn open_comments(&mut self, message_id: MessageId) -> Option<Command> {
        let peer_id = self.chat_pane.peer_id?;
        let message = self.chat_pane.message(message_id)?;
        let comment_count = message.comments.as_ref()?.count;
        let self_peer_id = self.chat_pane.self_peer_id;
        let thread = CommentsThreadState::new(peer_id, message_id, comment_count, self_peer_id);
        let command = thread.initial_command();
        self.comments = Some(thread);
        self.chat_pane.close_context_menu();
        Some(command)
    }

    pub fn close_comments(&mut self) {
        self.comments = None;
    }

    pub fn load_older_comments(&mut self) -> Option<Command> {
        self.comments.as_mut()?.older_command()
    }

    pub fn retry_comments(&mut self) -> Option<Command> {
        Some(self.comments.as_mut()?.retry())
    }

    pub fn comment_items(&self) -> Vec<MessageListItem> {
        self.comments
            .as_ref()
            .map(|thread| thread.items(&self.chat_list))
            .unwrap_or_default()
    }

    /// Message resolved from the visible comments thread when open, otherwise
    /// from the active chat history.
    pub fn active_messages(&self) -> &[Message] {
        if let Some(thread) = &self.comments {
            return &thread.list.messages;
        }
        &self.chat_pane.messages
    }

    pub fn active_message(&self, message_id: MessageId) -> Option<&Message> {
        if let Some(thread) = &self.comments {
            if let Some(message) = thread.list.message(message_id) {
                return Some(message);
            }
            return self.shared_media.pages.message(message_id);
        }
        self.chat_pane
            .message(message_id)
            .or_else(|| self.shared_media.pages.message(message_id))
    }

    pub fn active_message_peer(&self, message_id: MessageId) -> Option<PeerId> {
        if let Some(thread) = &self.comments {
            if thread.has_message(message_id) {
                return thread
                    .discussion_peer_id
                    .or(thread.list.peer_id)
                    .or(Some(thread.origin_peer_id));
            }
            return self.shared_media.pages.message_peer(message_id);
        }
        if let Some(peer_id) = self.shared_media.pages.message_peer(message_id) {
            return Some(peer_id);
        }
        self.chat_pane.peer_id
    }

    pub fn active_media_tracker(&mut self) -> &mut MediaTracker {
        if let Some(thread) = self.comments.as_mut() {
            return &mut thread.list.media;
        }
        &mut self.chat_pane.media
    }

    pub fn active_media_state(&self, message_id: MessageId) -> Option<&MediaViewState> {
        if let Some(thread) = &self.comments {
            if let Some(state) = thread.list.media.get(message_id) {
                return Some(state);
            }
            return self.shared_media.pages.media_state(message_id);
        }
        self.chat_pane
            .media
            .get(message_id)
            .or_else(|| self.shared_media.pages.media_state(message_id))
    }

    pub fn active_media_download_command(&self, message_id: MessageId) -> Option<Command> {
        let peer_id = self.active_message_peer(message_id)?;
        if let Some(thread) = &self.comments {
            if thread.has_message(message_id) {
                return thread.list.media_download_command(peer_id, message_id);
            }
        }
        self.chat_pane
            .media_download_command(peer_id, message_id)
            .or_else(|| {
                self.shared_media
                    .pages
                    .download_command(peer_id, message_id)
            })
    }

    pub fn note_active_download_request(
        &mut self,
        request_id: tgx_core::api::RequestId,
        message_id: MessageId,
    ) {
        if let Some(thread) = self.comments.as_mut() {
            if thread.has_message(message_id) {
                thread.list.note_download_request(request_id, message_id);
            }
        }
        self.chat_pane.note_download_request(request_id, message_id);
        self.shared_media
            .pages
            .note_download_request(request_id, message_id);
    }

    pub fn mark_active_media_downloaded(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    ) -> bool {
        if self.active_message_peer(message_id) != Some(peer_id) {
            return false;
        }
        let mut changed = false;
        if let Some(thread) = self.comments.as_mut() {
            if thread.has_message(message_id) {
                changed |= thread.list.mark_media_downloaded(message_id, path.clone());
            }
        }
        changed |= self
            .chat_pane
            .mark_media_downloaded(message_id, path.clone());
        changed |= self.shared_media.pages.mark_downloaded(message_id, path);
        changed
    }

    pub fn mark_active_media_failed(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        error: String,
    ) -> bool {
        if self.active_message_peer(message_id) != Some(peer_id) {
            return false;
        }
        let mut changed = false;
        if let Some(thread) = self.comments.as_mut() {
            if thread.has_message(message_id) {
                changed |= thread.list.mark_media_failed(message_id, error.clone());
            }
        }
        changed |= self.chat_pane.mark_media_failed(message_id, error.clone());
        changed |= self.shared_media.pages.mark_failed(message_id, error);
        changed
    }

    pub fn mark_active_media_stopped(&mut self, peer_id: PeerId, message_id: MessageId) -> bool {
        if self.active_message_peer(message_id) != Some(peer_id) {
            return false;
        }
        let mut changed = false;
        if let Some(thread) = self.comments.as_mut() {
            if thread.has_message(message_id) {
                changed |= thread.list.mark_media_stopped(message_id);
            }
        }
        changed |= self.chat_pane.mark_media_stopped(message_id);
        changed |= self.shared_media.pages.mark_stopped(message_id);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::SendState;

    fn message(id: i32, peer_id: i64, text: &str) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(peer_id),
            sender_id: Some(PeerId(100)),
            date: i64::from(id),
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn comments_load_and_page_older_in_discussion_peer() {
        let mut thread = CommentsThreadState::new(PeerId(10), MessageId(5), 3, Some(PeerId(1)));
        assert_eq!(
            thread.initial_command(),
            Command::LoadComments {
                peer_id: PeerId(10),
                message_id: MessageId(5),
                anchor: None,
                limit: COMMENTS_PAGE_LIMIT,
            }
        );
        let initial = thread.apply_loaded(
            Some(PeerId(20)),
            Some(MessageId(900)),
            &[message(2, 20, "second"), message(1, 20, "first")],
            Some(3),
            true,
        );
        assert!(initial);
        assert_eq!(thread.discussion_peer_id, Some(PeerId(20)));
        assert_eq!(thread.discussion_root_id, Some(MessageId(900)));
        assert_eq!(thread.list.peer_id, Some(PeerId(20)));
        assert_eq!(
            thread
                .list
                .messages
                .iter()
                .map(|message| message.id)
                .collect::<Vec<_>>(),
            vec![MessageId(1), MessageId(2)]
        );
        assert!(thread.has_more);

        let older = thread.older_command().expect("older page command");
        assert_eq!(
            older,
            Command::LoadComments {
                peer_id: PeerId(10),
                message_id: MessageId(5),
                anchor: Some(MessageId(1)),
                limit: COMMENTS_PAGE_LIMIT,
            }
        );
        assert!(thread.loading_older);
        assert!(thread.older_command().is_none());

        let initial = thread.apply_loaded(
            Some(PeerId(20)),
            Some(MessageId(900)),
            &[message(0, 20, "older")],
            Some(3),
            false,
        );
        assert!(!initial);
        assert_eq!(thread.list.messages.len(), 3);
        assert!(!thread.loading_older);
        assert!(!thread.has_more);
    }

    #[test]
    fn comments_failure_marks_empty_thread_failed_and_retries() {
        let mut thread = CommentsThreadState::new(PeerId(10), MessageId(5), 2, None);
        thread.apply_failed();
        assert!(thread.failed);
        assert!(!thread.loading);
        let command = thread.retry();
        assert_eq!(
            command,
            Command::LoadComments {
                peer_id: PeerId(10),
                message_id: MessageId(5),
                anchor: None,
                limit: COMMENTS_PAGE_LIMIT,
            }
        );
        assert!(thread.loading);
        assert!(!thread.failed);
    }

    #[test]
    fn comments_label_pluralizes_counts() {
        assert_eq!(comments_label(0), "Comments");
        assert_eq!(comments_label(1), "1 comment");
        assert_eq!(comments_label(28), "28 comments");
    }
}
