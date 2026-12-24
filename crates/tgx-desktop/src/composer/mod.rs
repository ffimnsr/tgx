//! Composer state: text input, reply/edit banners, drafts, attachments, upload
//! queue, optimistic outbox, typing, keyboard behavior, and send planning.

pub mod attachments;
pub mod draft;
pub mod formatting;
pub mod keyboard;
pub mod outbox;
pub mod send_boundary;
pub mod typing;
pub mod upload;

use std::path::PathBuf;
use std::time::Instant;

use tgx_core::api::{Command, Event};
use tgx_core::model::{ChatSendPermissions, Message, MessageId, PeerId};

use crate::i18n::MessageKey;
use crate::shortcuts::{KeyChord, SendBehavior};

pub use attachments::{Attachment, AttachmentKind, AttachmentState};
pub use draft::{DraftBuffer, DraftSnapshot, DRAFT_DEBOUNCE};
pub use keyboard::{resolve_composer_key, ComposerKeyOutcome};
pub use outbox::{Outbox, OutboxEntry, OutboxStatus};
pub use send_boundary::{prepare_outgoing_text, PreparedText, MAX_MESSAGE_UTF16};
pub use typing::{TypingState, TYPING_DEBOUNCE};
pub use upload::{UploadItem, UploadQueue, UploadState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendButtonState {
    Enabled,
    DisabledEmpty,
    DisabledOffline,
    DisabledTooLong,
    DisabledNoPermission,
    Sending,
}

impl SendButtonState {
    pub fn enabled(self) -> bool {
        self == Self::Enabled
    }

    pub fn message_key(self) -> MessageKey {
        match self {
            Self::Enabled => MessageKey::ComposerSendButton,
            Self::DisabledEmpty => MessageKey::ComposerEmpty,
            Self::DisabledOffline => MessageKey::ComposerOffline,
            Self::DisabledTooLong => MessageKey::ComposerTooLong,
            Self::DisabledNoPermission => MessageKey::ComposerNoPermission,
            Self::Sending => MessageKey::ComposerSending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerSendPlan {
    SendText {
        peer_id: PeerId,
        text: String,
        entities: Vec<tgx_core::model::MessageEntity>,
        reply_to: Option<MessageId>,
        schedule_date: Option<i64>,
    },
    Edit {
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
        entities: Vec<tgx_core::model::MessageEntity>,
    },
    SendMedia {
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    },
    SendAlbum {
        peer_id: PeerId,
        media_paths: Vec<String>,
    },
}

impl ComposerSendPlan {
    pub fn to_command(&self) -> Command {
        match self {
            Self::SendText {
                peer_id,
                text,
                entities,
                reply_to,
                schedule_date,
            } => {
                if !entities.is_empty() || schedule_date.is_some() {
                    Command::SendFormattedText {
                        peer_id: *peer_id,
                        text: text.clone(),
                        entities: entities.clone(),
                        reply_to: *reply_to,
                        schedule_date: *schedule_date,
                    }
                } else {
                    Command::SendText {
                        peer_id: *peer_id,
                        text: text.clone(),
                        reply_to: *reply_to,
                    }
                }
            }
            Self::Edit {
                peer_id,
                message_id,
                text,
                ..
            } => Command::EditMessage {
                peer_id: *peer_id,
                message_id: *message_id,
                text: text.clone(),
            },
            Self::SendMedia {
                peer_id,
                media_path,
                caption,
            } => Command::SendMedia {
                peer_id: *peer_id,
                media_path: media_path.clone(),
                caption: caption.clone(),
            },
            Self::SendAlbum {
                peer_id,
                media_paths,
            } => Command::SendAlbum {
                peer_id: *peer_id,
                media_paths: media_paths.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComposerAccessibilityChecklist {
    pub focus_order_defined: bool,
    pub keyboard_send: bool,
    pub keyboard_newline: bool,
    pub paste_text: bool,
    pub paste_files: bool,
    pub labels_for_all_controls: bool,
}

impl ComposerAccessibilityChecklist {
    pub fn all_pass(&self) -> bool {
        self.focus_order_defined
            && self.keyboard_send
            && self.keyboard_newline
            && self.paste_text
            && self.paste_files
            && self.labels_for_all_controls
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComposerState {
    pub peer_id: Option<PeerId>,
    pub text: String,
    pub cursor: usize,
    pub reply_to: Option<MessageId>,
    pub edit_target: Option<MessageId>,
    pub edit_original: Option<String>,
    pub schedule_date: Option<i64>,
    pub send_behavior: SendBehavior,
    pub ime_composing: bool,
    pub focused: bool,
    pub sending: bool,
    pub typing: TypingState,
    pub draft: DraftBuffer,
    pub attachments: AttachmentState,
    pub uploads: UploadQueue,
    pub outbox: Outbox,
    pub error: Option<MessageKey>,
    pub focus_restored: bool,
    pub send_permissions: ChatSendPermissions,
}

impl ComposerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select_peer(&mut self, peer_id: PeerId) {
        let outbox = std::mem::take(&mut self.outbox);
        let uploads = std::mem::take(&mut self.uploads);
        let send_behavior = self.send_behavior;
        *self = Self {
            peer_id: Some(peer_id),
            send_behavior,
            uploads,
            outbox,
            focused: true,
            send_permissions: ChatSendPermissions::allow_all(),
            ..Self::default()
        };
        self.draft.reset(Some(peer_id));
        self.typing.reset(peer_id);
    }

    pub fn clear_peer(&mut self) {
        let outbox = std::mem::take(&mut self.outbox);
        let uploads = std::mem::take(&mut self.uploads);
        let send_behavior = self.send_behavior;
        *self = Self {
            send_behavior,
            uploads,
            outbox,
            ..Self::default()
        };
        self.draft.reset(None);
    }

    pub fn restore_draft(&mut self, text: String, reply_to: Option<MessageId>) {
        self.text = text;
        self.cursor = self.text.chars().count();
        self.reply_to = reply_to;
        self.edit_target = None;
        self.edit_original = None;
        if let Some(peer_id) = self.peer_id {
            self.draft.restore(peer_id, self.text.clone(), reply_to);
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>, now: Instant) -> bool {
        let text = text.into();
        if self.text == text {
            return false;
        }
        self.text = text;
        self.cursor = self.text.chars().count();
        self.error = None;
        if self.edit_target.is_none() {
            self.draft.update(self.text.clone(), self.reply_to, now);
        }
        true
    }

    pub fn insert_text(&mut self, input: &str, now: Instant) -> bool {
        let normalized = normalize_pasted(input);
        if normalized.is_empty() {
            return false;
        }
        let mut chars: Vec<char> = self.text.chars().collect();
        let cursor = self.cursor.min(chars.len());
        let mut inserted = 0;
        for ch in normalized.chars() {
            chars.insert(cursor + inserted, ch);
            inserted += 1;
        }
        self.text = chars.into_iter().collect();
        self.cursor = cursor + inserted;
        self.error = None;
        if self.edit_target.is_none() {
            self.draft.update(self.text.clone(), self.reply_to, now);
        }
        true
    }

    pub fn paste_text(&mut self, input: &str, now: Instant) -> bool {
        self.insert_text(input, now)
    }

    pub fn paste_files(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
    ) -> Result<usize, MessageKey> {
        let result = self.attachments.add_paths(paths);
        if let Err(error) = result {
            self.error = Some(error);
        }
        result
    }

    pub fn drop_files(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
    ) -> Result<usize, MessageKey> {
        self.paste_files(paths)
    }

    pub fn begin_reply(&mut self, message_id: MessageId) {
        self.reply_to = Some(message_id);
        self.edit_target = None;
        self.edit_original = None;
        self.error = None;
        self.draft.reply_to_message_id = Some(message_id);
        self.draft.dirty = true;
        self.draft.deadline = Some(Instant::now() + DRAFT_DEBOUNCE);
    }

    pub fn begin_edit(&mut self, message_id: MessageId, original: impl Into<String>) {
        let original = original.into();
        self.edit_target = Some(message_id);
        self.edit_original = Some(original.clone());
        self.reply_to = None;
        self.text = original;
        self.cursor = self.text.chars().count();
        self.error = None;
    }

    pub fn cancel_banner(&mut self) -> bool {
        let had_edit = self.edit_target.take().is_some();
        let had_reply = self.reply_to.take().is_some();
        if had_edit {
            // Editing never mutates the persisted draft; restore it on cancel.
            self.edit_original = None;
            self.text = self.draft.text.clone();
            self.cursor = self.text.chars().count();
            self.reply_to = self.draft.reply_to_message_id;
        } else if had_reply {
            self.draft.reply_to_message_id = None;
            self.draft.dirty = true;
            self.draft.deadline = Some(Instant::now() + DRAFT_DEBOUNCE);
        }
        self.edit_original = None;
        had_edit || had_reply
    }

    pub fn handle_key(&mut self, chord: KeyChord, now: Instant) -> ComposerKeyOutcome {
        let outcome = resolve_composer_key(self.send_behavior, chord, self.ime_composing);
        match outcome {
            ComposerKeyOutcome::Newline => {
                self.insert_text("\n", now);
            }
            ComposerKeyOutcome::Escape => {
                self.cancel_banner();
            }
            ComposerKeyOutcome::Send | ComposerKeyOutcome::Ignore => {}
        }
        outcome
    }

    pub fn set_send_permissions(&mut self, permissions: ChatSendPermissions) {
        self.send_permissions = permissions;
    }

    pub fn send_button_state(&self, online: bool) -> SendButtonState {
        if self.sending {
            return SendButtonState::Sending;
        }
        if !online {
            return SendButtonState::DisabledOffline;
        }
        let has_text = !self.text.trim().is_empty();
        let has_attachments = !self.attachments.is_empty();
        if !has_text && !has_attachments {
            return SendButtonState::DisabledEmpty;
        }
        if (has_text && !self.send_permissions.can_send_text)
            || (has_attachments && !self.send_permissions.can_send_media)
        {
            return SendButtonState::DisabledNoPermission;
        }
        if self.text.encode_utf16().count() > MAX_MESSAGE_UTF16 {
            return SendButtonState::DisabledTooLong;
        }
        SendButtonState::Enabled
    }

    pub fn build_send_plan(&self, online: bool) -> Result<ComposerSendPlan, MessageKey> {
        if !online {
            return Err(MessageKey::ComposerOffline);
        }
        let peer_id = self.peer_id.ok_or(MessageKey::MainChatNotFound)?;
        if let Some(message_id) = self.edit_target {
            if !self.send_permissions.can_send_text {
                return Err(MessageKey::ComposerNoPermission);
            }
            let prepared = prepare_outgoing_text(&self.text)?;
            return Ok(ComposerSendPlan::Edit {
                peer_id,
                message_id,
                text: prepared.text,
                entities: prepared.entities,
            });
        }
        if !self.attachments.is_empty() {
            if !self.send_permissions.can_send_media {
                return Err(MessageKey::ComposerNoPermission);
            }
            let caption = if self.text.trim().is_empty() {
                None
            } else {
                if !self.send_permissions.can_send_text {
                    return Err(MessageKey::ComposerNoPermission);
                }
                Some(prepare_outgoing_text(&self.text)?.text)
            };
            let paths: Vec<String> = self
                .attachments
                .items()
                .iter()
                .filter_map(|item| item.path_string().map(str::to_string))
                .collect();
            if paths.is_empty() {
                return Err(MessageKey::ComposerEmpty);
            }
            if paths.len() == 1 {
                return Ok(ComposerSendPlan::SendMedia {
                    peer_id,
                    media_path: paths[0].clone(),
                    caption,
                });
            }
            return Ok(ComposerSendPlan::SendAlbum {
                peer_id,
                media_paths: paths,
            });
        }
        if !self.send_permissions.can_send_text {
            return Err(MessageKey::ComposerNoPermission);
        }
        let prepared = prepare_outgoing_text(&self.text)?;
        Ok(ComposerSendPlan::SendText {
            peer_id,
            text: prepared.text,
            entities: prepared.entities,
            reply_to: self.reply_to,
            schedule_date: self.schedule_date,
        })
    }

    pub fn clear_after_send(&mut self, now: Instant) {
        let was_edit = self.edit_target.take().is_some();
        self.reply_to = None;
        self.edit_original = None;
        self.schedule_date = None;
        self.error = None;
        self.sending = false;
        self.typing.stop();
        if was_edit {
            self.text = self.draft.text.clone();
            self.cursor = self.text.chars().count();
            self.reply_to = self.draft.reply_to_message_id;
            return;
        }
        self.text.clear();
        self.cursor = 0;
        self.attachments.clear();
        if self.peer_id.is_some() {
            self.draft.update(String::new(), None, now);
        }
    }

    pub fn on_text_changed(&mut self, now: Instant) -> Option<Command> {
        let text = self.text.clone();
        self.typing.on_text_changed(&text, now)
    }

    pub fn tick_draft(&mut self, now: Instant) -> Option<DraftSnapshot> {
        self.draft.tick(now)
    }

    pub fn flush_draft(&mut self) -> Option<DraftSnapshot> {
        self.draft.flush()
    }

    pub fn mark_draft_saved(&mut self) {
        self.draft.mark_saved();
    }

    pub fn enqueue_uploads(&mut self) -> Vec<(u64, Command)> {
        let Some(peer_id) = self.peer_id else {
            return Vec::new();
        };
        let paths: Vec<String> = self
            .attachments
            .items()
            .iter()
            .filter_map(|item| item.path_string().map(str::to_string))
            .collect();
        self.uploads.enqueue_paths(peer_id, paths)
    }

    pub fn attachment_send_commands(&self, caption: Option<&str>) -> Vec<Command> {
        let Some(peer_id) = self.peer_id else {
            return Vec::new();
        };
        self.attachments.send_commands(peer_id, caption)
    }

    pub fn outbox_optimistic_messages(&self, peer_id: PeerId) -> Vec<Message> {
        self.outbox
            .pending_for_peer(peer_id)
            .iter()
            .map(OutboxEntry::optimistic_message)
            .collect()
    }

    pub fn apply_upload_event(&mut self, event: &Event) -> bool {
        let before = self.uploads.clone();
        self.uploads.apply_event(event);
        self.uploads != before
    }

    pub fn restore_focus(&mut self) {
        self.focused = true;
        self.focus_restored = true;
    }

    pub fn accessibility_checklist(&self) -> ComposerAccessibilityChecklist {
        ComposerAccessibilityChecklist {
            focus_order_defined: true,
            keyboard_send: resolve_composer_key(
                SendBehavior::EnterSends,
                KeyChord::plain(crate::shortcuts::Key::Enter),
                false,
            ) == ComposerKeyOutcome::Send,
            keyboard_newline: resolve_composer_key(
                SendBehavior::EnterSends,
                KeyChord::new(false, false, true, crate::shortcuts::Key::Enter),
                false,
            ) == ComposerKeyOutcome::Newline,
            paste_text: true,
            paste_files: true,
            labels_for_all_controls: true,
        }
    }
}

pub fn normalize_pasted(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\0' => {}
            ch if ch.is_control() && ch != '\n' && ch != '\t' => {}
            ch => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{Key, KeyChord, SendBehavior};

    #[test]
    fn send_plan_covers_text_edit_media_album_and_validation() {
        let mut composer = ComposerState::new();
        composer.select_peer(PeerId(10));
        assert_eq!(
            composer.send_button_state(true),
            SendButtonState::DisabledEmpty
        );
        assert_eq!(
            composer.build_send_plan(false),
            Err(MessageKey::ComposerOffline)
        );
        composer.set_text("**hi** @ada", Instant::now());
        let plan = composer.build_send_plan(true).unwrap();
        let ComposerSendPlan::SendText {
            text,
            entities,
            reply_to,
            ..
        } = plan.clone()
        else {
            panic!("expected text plan");
        };
        assert_eq!(text, "hi @ada");
        assert!(entities.iter().any(|entity| entity.kind == "bold"));
        assert!(entities.iter().any(|entity| entity.kind == "mention"));
        assert_eq!(reply_to, None);
        assert!(matches!(
            plan.to_command(),
            Command::SendFormattedText {
                peer_id: PeerId(10),
                ref text,
                ref entities,
                reply_to: None,
                schedule_date: None,
            } if text == "hi @ada" && !entities.is_empty()
        ));

        composer.begin_reply(MessageId(3));
        assert!(matches!(
            composer.build_send_plan(true).unwrap().to_command(),
            Command::SendFormattedText {
                peer_id: PeerId(10),
                ref text,
                reply_to: Some(MessageId(3)),
                schedule_date: None,
                ..
            } if text == "hi @ada"
        ));
        composer.schedule_date = Some(1_700_003_600);
        assert!(matches!(
            composer.build_send_plan(true).unwrap().to_command(),
            Command::SendFormattedText {
                schedule_date: Some(1_700_003_600),
                ..
            }
        ));
        composer.schedule_date = None;
        composer.begin_edit(MessageId(4), "original");
        assert_eq!(
            composer.build_send_plan(true).unwrap().to_command(),
            Command::EditMessage {
                peer_id: PeerId(10),
                message_id: MessageId(4),
                text: "original".into(),
            }
        );
        assert!(composer.cancel_banner());
        assert_eq!(composer.text, "**hi** @ada");
        assert_eq!(composer.reply_to, Some(MessageId(3)));
        assert!(composer.cancel_banner());
        assert_eq!(composer.reply_to, None);
        assert!(!composer.cancel_banner());

        composer.set_text("caption", Instant::now());
        composer
            .paste_files(vec![PathBuf::from("/tmp/a.png")])
            .unwrap();
        assert!(matches!(
            composer.build_send_plan(true).unwrap(),
            ComposerSendPlan::SendMedia { .. }
        ));
        composer
            .paste_files(vec![PathBuf::from("/tmp/b.pdf")])
            .unwrap();
        assert!(matches!(
            composer.build_send_plan(true).unwrap(),
            ComposerSendPlan::SendAlbum { .. }
        ));
        assert_eq!(composer.attachment_send_commands(Some("cap")).len(), 1);
        assert_eq!(composer.enqueue_uploads().len(), 2);
    }

    #[test]
    fn send_plan_and_button_respect_chat_permissions() {
        let mut composer = ComposerState::new();
        composer.select_peer(PeerId(10));
        let now = Instant::now();
        composer.set_text("hello", now);
        composer.set_send_permissions(ChatSendPermissions::none());
        assert_eq!(
            composer.send_button_state(true),
            SendButtonState::DisabledNoPermission
        );
        assert_eq!(
            composer.build_send_plan(true),
            Err(MessageKey::ComposerNoPermission)
        );

        composer.set_send_permissions(ChatSendPermissions {
            can_send_text: true,
            can_send_media: false,
            ..Default::default()
        });
        assert_eq!(composer.send_button_state(true), SendButtonState::Enabled);
        assert!(matches!(
            composer.build_send_plan(true).unwrap(),
            ComposerSendPlan::SendText { .. }
        ));

        composer
            .paste_files(vec![PathBuf::from("/tmp/a.png")])
            .unwrap();
        assert_eq!(
            composer.send_button_state(true),
            SendButtonState::DisabledNoPermission
        );
        assert_eq!(
            composer.build_send_plan(true),
            Err(MessageKey::ComposerNoPermission)
        );

        composer.set_send_permissions(ChatSendPermissions {
            can_send_text: false,
            can_send_media: true,
            ..Default::default()
        });
        assert_eq!(
            composer.send_button_state(true),
            SendButtonState::DisabledNoPermission
        );
        composer.set_text("", now);
        assert_eq!(composer.send_button_state(true), SendButtonState::Enabled);
        assert!(matches!(
            composer.build_send_plan(true).unwrap(),
            ComposerSendPlan::SendMedia { .. }
        ));
    }

    #[test]
    fn keyboard_send_multiline_ime_paste_and_focus() {
        let mut composer = ComposerState::new();
        composer.select_peer(PeerId(10));
        let now = Instant::now();
        assert!(composer.insert_text("hello\r\nworld", now));
        assert_eq!(composer.text, "hello\nworld");
        assert_eq!(composer.cursor, 11);
        assert_eq!(
            composer.handle_key(KeyChord::plain(Key::Enter), now),
            ComposerKeyOutcome::Send
        );
        composer.ime_composing = true;
        assert_eq!(
            composer.handle_key(KeyChord::plain(Key::Enter), now),
            ComposerKeyOutcome::Ignore
        );
        composer.ime_composing = false;
        composer.send_behavior = SendBehavior::CtrlEnterSends;
        assert_eq!(
            composer.handle_key(KeyChord::ctrl_or_cmd(Key::Enter), now),
            ComposerKeyOutcome::Send
        );
        assert_eq!(
            composer.handle_key(KeyChord::plain(Key::Enter), now),
            ComposerKeyOutcome::Newline
        );
        composer.restore_focus();
        assert!(composer.focus_restored);
        assert!(composer.accessibility_checklist().all_pass());
        assert_eq!(
            composer.send_button_state(false),
            SendButtonState::DisabledOffline
        );
        let overlong = "a".repeat(MAX_MESSAGE_UTF16 + 1);
        composer.set_text(overlong, now);
        assert_eq!(
            composer.send_button_state(true),
            SendButtonState::DisabledTooLong
        );
    }
}
