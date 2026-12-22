//! Desktop notification settings, dispatch rules, grouping, and fake backend.
//!
//! `notify-rust` is not present in the offline crate cache, so the OS adapter
//! is deferred (see `docs/adr/0009-desktop-platform-deferrals.md`). The
//! dispatcher and fake backend cover active-chat suppression, mute, previews,
//! sound, grouping, and click-to-focus behavior headlessly.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use tgx_core::model::{MessageId, PeerId};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub previews: bool,
    pub sound: bool,
    pub muted: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            previews: true,
            sound: true,
            muted: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRequest<'a> {
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub title: &'a str,
    pub body: &'a str,
    pub chat_muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopNotification {
    pub id: u64,
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub title: String,
    pub body: String,
    pub group_key: String,
    pub group_count: u32,
    pub sound: bool,
}

pub trait NotificationBackend {
    fn show(&mut self, notification: &DesktopNotification);
    fn focus(&mut self, peer_id: PeerId, message_id: Option<MessageId>);
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeNotificationBackend {
    shown: Vec<DesktopNotification>,
    focused: Vec<(PeerId, Option<MessageId>)>,
    pending_clicks: VecDeque<(PeerId, Option<MessageId>)>,
}

impl FakeNotificationBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn shown(&self) -> &[DesktopNotification] {
        &self.shown
    }

    pub fn focused(&self) -> &[(PeerId, Option<MessageId>)] {
        &self.focused
    }

    pub fn queue_click(&mut self, peer_id: PeerId, message_id: Option<MessageId>) {
        self.pending_clicks.push_back((peer_id, message_id));
    }
}

impl NotificationBackend for FakeNotificationBackend {
    fn show(&mut self, notification: &DesktopNotification) {
        self.shown.push(notification.clone());
    }

    fn focus(&mut self, peer_id: PeerId, message_id: Option<MessageId>) {
        self.focused.push((peer_id, message_id));
    }
}

/// Headless platform fallback: no OS notification is displayed.
#[derive(Debug, Clone, Default)]
pub struct UnsupportedNotificationBackend;

impl NotificationBackend for UnsupportedNotificationBackend {
    fn show(&mut self, _notification: &DesktopNotification) {}
    fn focus(&mut self, _peer_id: PeerId, _message_id: Option<MessageId>) {}
}

#[derive(Debug, Clone)]
pub struct NotificationDispatcher<B: NotificationBackend = FakeNotificationBackend> {
    settings: NotificationSettings,
    backend: B,
    next_id: u64,
    groups: HashMap<String, u32>,
}

impl<B: NotificationBackend> NotificationDispatcher<B> {
    pub fn new(settings: NotificationSettings, backend: B) -> Self {
        Self {
            settings,
            backend,
            next_id: 0,
            groups: HashMap::new(),
        }
    }

    pub fn settings(&self) -> &NotificationSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: NotificationSettings) {
        self.settings = settings;
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Dispatch an incoming message notification unless disabled, muted,
    /// actively viewed, or explicitly suppressed by a chat mute.
    pub fn dispatch(
        &mut self,
        active_peer: Option<PeerId>,
        request: NotificationRequest<'_>,
    ) -> Option<DesktopNotification> {
        if !self.settings.enabled || self.settings.muted || request.chat_muted {
            return None;
        }
        if active_peer == Some(request.peer_id) {
            return None;
        }
        self.next_id = self.next_id.saturating_add(1);
        let group_key = format!("peer:{}", request.peer_id.0);
        let group_count = self.groups.entry(group_key.clone()).or_insert(0);
        *group_count = group_count.saturating_add(1);
        let body = if self.settings.previews {
            request.body.to_string()
        } else {
            "New message".to_string()
        };
        let notification = DesktopNotification {
            id: self.next_id,
            peer_id: request.peer_id,
            message_id: request.message_id,
            title: request.title.to_string(),
            body,
            group_key,
            group_count: *group_count,
            sound: self.settings.sound,
        };
        self.backend.show(&notification);
        Some(notification)
    }

    /// Preview respects enable/mute but ignores active-chat suppression.
    pub fn preview(&mut self) -> Option<DesktopNotification> {
        if !self.settings.enabled || self.settings.muted {
            return None;
        }
        self.next_id = self.next_id.saturating_add(1);
        let notification = DesktopNotification {
            id: self.next_id,
            peer_id: PeerId(0),
            message_id: MessageId(0),
            title: MessageKey::NotificationPreviewTitle.english().to_string(),
            body: if self.settings.previews {
                MessageKey::NotificationPreviewBody.english().to_string()
            } else {
                "New message".to_string()
            },
            group_key: "preview".into(),
            group_count: 1,
            sound: self.settings.sound,
        };
        self.backend.show(&notification);
        Some(notification)
    }

    pub fn on_notification_clicked(&mut self, notification: &DesktopNotification) {
        self.backend
            .focus(notification.peer_id, Some(notification.message_id));
    }

    pub fn clear_groups(&mut self) {
        self.groups.clear();
    }
}

impl NotificationDispatcher<FakeNotificationBackend> {
    pub fn click_queued(&mut self) -> Option<(PeerId, Option<MessageId>)> {
        let (peer_id, message_id) = self.backend.pending_clicks.pop_front()?;
        self.backend.focus(peer_id, message_id);
        Some((peer_id, message_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_dispatch_respects_suppression_mute_previews_grouping_and_click() {
        let mut dispatcher = NotificationDispatcher::new(
            NotificationSettings::default(),
            FakeNotificationBackend::new(),
        );
        let request = |peer_id, message_id, title, body, chat_muted| NotificationRequest {
            peer_id,
            message_id,
            title,
            body,
            chat_muted,
        };
        // Active chat is suppressed.
        assert!(dispatcher
            .dispatch(
                Some(PeerId(10)),
                request(PeerId(10), MessageId(1), "Alice", "hi", false)
            )
            .is_none());
        // Muted chat is suppressed.
        assert!(dispatcher
            .dispatch(
                Some(PeerId(20)),
                request(PeerId(10), MessageId(1), "Alice", "hi", true)
            )
            .is_none());
        let first = dispatcher
            .dispatch(
                None,
                request(PeerId(10), MessageId(1), "Alice", "hello", false),
            )
            .unwrap();
        assert_eq!(first.group_count, 1);
        assert!(first.sound);
        let second = dispatcher
            .dispatch(
                None,
                request(PeerId(10), MessageId(2), "Alice", "again", false),
            )
            .unwrap();
        assert_eq!(second.group_count, 2);
        assert_eq!(dispatcher.backend().shown().len(), 2);

        let settings = NotificationSettings {
            previews: false,
            sound: false,
            ..NotificationSettings::default()
        };
        dispatcher.set_settings(settings);
        let hidden = dispatcher
            .dispatch(
                None,
                request(PeerId(11), MessageId(3), "Bob", "secret", false),
            )
            .unwrap();
        assert_eq!(hidden.body, "New message");
        assert!(!hidden.sound);

        dispatcher.on_notification_clicked(&second);
        assert_eq!(
            dispatcher.backend().focused(),
            &[(PeerId(10), Some(MessageId(2)))]
        );
        dispatcher.backend_mut().queue_click(PeerId(11), None);
        assert_eq!(dispatcher.click_queued(), Some((PeerId(11), None)));
        assert_eq!(
            dispatcher.backend().focused().last(),
            Some(&(PeerId(11), None))
        );

        let disabled = NotificationSettings {
            enabled: false,
            ..NotificationSettings::default()
        };
        dispatcher.set_settings(disabled.clone());
        assert!(dispatcher
            .dispatch(None, request(PeerId(12), MessageId(4), "Carol", "x", false))
            .is_none());
        assert!(dispatcher.preview().is_none());
        dispatcher.set_settings(NotificationSettings {
            enabled: true,
            muted: true,
            ..NotificationSettings::default()
        });
        assert!(dispatcher
            .dispatch(None, request(PeerId(12), MessageId(4), "Carol", "x", false))
            .is_none());
    }
}
