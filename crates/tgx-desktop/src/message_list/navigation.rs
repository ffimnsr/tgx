//! Message-list scroll, context-menu, selection, and keyboard navigation.

use super::*;

impl MessageListState {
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

    pub fn mark_media_downloaded(&mut self, message_id: MessageId, path: String) -> bool {
        let changed = self.media.mark_downloaded(message_id, path);
        if changed {
            self.queue_media_update(message_id);
        }
        changed
    }

    pub fn mark_media_failed(&mut self, message_id: MessageId, error: String) -> bool {
        let changed = self.media.mark_failed(message_id, error);
        if changed {
            self.queue_media_update(message_id);
        }
        changed
    }

    pub fn mark_media_stopped(&mut self, message_id: MessageId) -> bool {
        let changed = self.media.mark_stopped(message_id);
        if changed {
            self.queue_media_update(message_id);
        }
        changed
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
}
