//! Bounded in-app toast queue with timed dismissal and optional action.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::i18n::MessageKey;

pub const DEFAULT_TOAST_CAPACITY: usize = 5;
pub const DEFAULT_TOAST_TTL: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastAction {
    Retry,
    OpenSettings,
    ClearCache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastMessage {
    Key(MessageKey),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub message: ToastMessage,
    pub action: Option<ToastAction>,
    pub created_at: Instant,
    pub ttl: Duration,
}

impl Toast {
    pub fn is_expired(&self, now: Instant) -> bool {
        now.duration_since(self.created_at) >= self.ttl
    }
}

#[derive(Debug, Clone)]
pub struct ToastQueue {
    capacity: usize,
    default_ttl: Duration,
    next_id: u64,
    toasts: VecDeque<Toast>,
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new(DEFAULT_TOAST_CAPACITY, DEFAULT_TOAST_TTL)
    }
}

impl ToastQueue {
    pub fn new(capacity: usize, default_ttl: Duration) -> Self {
        Self {
            capacity: capacity.max(1),
            default_ttl,
            next_id: 0,
            toasts: VecDeque::new(),
        }
    }

    pub fn push(&mut self, message: MessageKey, action: Option<ToastAction>, now: Instant) -> u64 {
        self.push_message(ToastMessage::Key(message), action, now, self.default_ttl)
    }

    pub fn push_text(
        &mut self,
        text: impl Into<String>,
        action: Option<ToastAction>,
        now: Instant,
    ) -> u64 {
        self.push_message(
            ToastMessage::Text(text.into()),
            action,
            now,
            self.default_ttl,
        )
    }

    pub fn push_with_ttl(
        &mut self,
        message: MessageKey,
        action: Option<ToastAction>,
        now: Instant,
        ttl: Duration,
    ) -> u64 {
        self.push_message(ToastMessage::Key(message), action, now, ttl)
    }

    fn push_message(
        &mut self,
        message: ToastMessage,
        action: Option<ToastAction>,
        now: Instant,
        ttl: Duration,
    ) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        while self.toasts.len() >= self.capacity {
            self.toasts.pop_front();
        }
        self.toasts.push_back(Toast {
            id,
            message,
            action,
            created_at: now,
            ttl,
        });
        id
    }

    pub fn len(&self) -> usize {
        self.toasts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.toasts.is_empty()
    }

    pub fn toasts(&self) -> impl Iterator<Item = &Toast> {
        self.toasts.iter()
    }

    pub fn get(&self, id: u64) -> Option<&Toast> {
        self.toasts.iter().find(|toast| toast.id == id)
    }

    pub fn dismiss(&mut self, id: u64) -> Option<Toast> {
        let index = self.toasts.iter().position(|toast| toast.id == id)?;
        self.toasts.remove(index)
    }

    pub fn take_action(&mut self, id: u64) -> Option<ToastAction> {
        let toast = self.dismiss(id)?;
        toast.action
    }

    /// Remove expired toasts and return their ids in queue order.
    pub fn tick(&mut self, now: Instant) -> Vec<u64> {
        let mut expired = Vec::new();
        let mut retained = VecDeque::with_capacity(self.toasts.len());
        while let Some(toast) = self.toasts.pop_front() {
            if toast.is_expired(now) {
                expired.push(toast.id);
            } else {
                retained.push_back(toast);
            }
        }
        self.toasts = retained;
        expired
    }

    pub fn clear(&mut self) {
        self.toasts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_queue_is_bounded_ordered_timed_and_actionable() {
        let start = Instant::now();
        let mut queue = ToastQueue::new(2, Duration::from_secs(3));
        let first = queue.push(MessageKey::SettingsSaved, None, start);
        let second = queue.push(
            MessageKey::SettingsCacheCleared,
            Some(ToastAction::OpenSettings),
            start,
        );
        let third = queue.push(MessageKey::MainErrorTitle, Some(ToastAction::Retry), start);
        assert_eq!(queue.len(), 2);
        assert!(queue.get(first).is_none());
        assert_eq!(
            queue.toasts().map(|toast| toast.id).collect::<Vec<_>>(),
            vec![second, third]
        );
        let later = start + Duration::from_secs(3);
        let expired = queue.tick(later);
        assert_eq!(expired, vec![second, third]);
        assert!(queue.is_empty());

        let fourth = queue.push(
            MessageKey::SettingsSaved,
            Some(ToastAction::ClearCache),
            later,
        );
        assert_eq!(queue.take_action(fourth), Some(ToastAction::ClearCache));
        assert!(queue.is_empty());
        let fifth = queue.push(MessageKey::MainErrorTitle, None, later);
        assert_eq!(queue.dismiss(fifth).map(|toast| toast.id), Some(fifth));
        let sixth = queue.push_text("Bookmark added", None, later);
        assert_eq!(
            queue.get(sixth).map(|toast| &toast.message),
            Some(&ToastMessage::Text("Bookmark added".to_string()))
        );
    }
}
