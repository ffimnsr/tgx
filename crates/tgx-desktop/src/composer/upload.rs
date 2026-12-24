//! Upload queue with progress, cancel, retry, and failure states.

use tgx_core::api::{Command, Event, RequestId};
use tgx_core::model::{Message, PeerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadState {
    Queued,
    Uploading,
    Cancelled,
    Failed,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadItem {
    pub id: u64,
    pub peer_id: PeerId,
    pub path: String,
    pub request_id: Option<RequestId>,
    pub uploaded: u64,
    pub total: u64,
    pub state: UploadState,
    pub attempts: u32,
    pub error: Option<String>,
}

impl UploadItem {
    pub fn progress(&self) -> Option<f32> {
        if self.total == 0 {
            None
        } else {
            Some((self.uploaded as f32 / self.total as f32).clamp(0.0, 1.0))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UploadQueue {
    next_id: u64,
    items: Vec<UploadItem>,
}

impl UploadQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[UploadItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&UploadItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn enqueue(&mut self, peer_id: PeerId, path: impl Into<String>) -> Option<(u64, Command)> {
        let path = path.into();
        if path.is_empty() || path.contains('\0') {
            return None;
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        self.items.push(UploadItem {
            id,
            peer_id,
            path: path.clone(),
            request_id: None,
            uploaded: 0,
            total: 0,
            state: UploadState::Queued,
            attempts: 0,
            error: None,
        });
        Some((id, Command::UploadFile { peer_id, path }))
    }

    pub fn enqueue_paths(
        &mut self,
        peer_id: PeerId,
        paths: impl IntoIterator<Item = String>,
    ) -> Vec<(u64, Command)> {
        paths
            .into_iter()
            .filter_map(|path| self.enqueue(peer_id, path))
            .collect()
    }

    pub fn mark_request(&mut self, id: u64, request_id: RequestId) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.request_id = Some(request_id);
        item.state = UploadState::Uploading;
        item.error = None;
        true
    }

    pub fn on_progress(&mut self, request_id: RequestId, uploaded: u64, total: u64) -> usize {
        let mut updated = 0;
        for item in &mut self.items {
            if item.request_id == Some(request_id)
                && !matches!(
                    item.state,
                    UploadState::Cancelled | UploadState::Completed | UploadState::Failed
                )
            {
                item.uploaded = uploaded;
                item.total = total;
                item.state = UploadState::Uploading;
                updated += 1;
            }
        }
        updated
    }

    pub fn on_finished(&mut self, request_id: RequestId, message: Option<&Message>) -> Vec<u64> {
        let success = message.is_some();
        let mut finished = Vec::new();
        for item in &mut self.items {
            if item.request_id != Some(request_id)
                || matches!(item.state, UploadState::Cancelled | UploadState::Completed)
            {
                continue;
            }
            if success {
                item.state = UploadState::Completed;
                item.uploaded = item.total.max(item.uploaded);
                item.error = None;
            } else {
                item.state = UploadState::Failed;
                item.error = Some("upload finished without message".to_string());
            }
            finished.push(item.id);
        }
        finished
    }

    pub fn on_error(&mut self, request_id: RequestId, error: &str) -> Vec<u64> {
        let mut failed = Vec::new();
        for item in &mut self.items {
            if item.request_id == Some(request_id)
                && !matches!(item.state, UploadState::Cancelled | UploadState::Completed)
            {
                item.state = UploadState::Failed;
                item.error = Some(error.to_string());
                failed.push(item.id);
            }
        }
        failed
    }

    pub fn cancel(&mut self, id: u64) -> Option<Command> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        if matches!(
            item.state,
            UploadState::Completed | UploadState::Cancelled | UploadState::Failed
        ) {
            return None;
        }
        item.state = UploadState::Cancelled;
        item.request_id
            .map(|request_id| Command::CancelUpload { request_id })
    }

    pub fn retry(&mut self, id: u64) -> Option<Command> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        if !matches!(item.state, UploadState::Failed | UploadState::Cancelled) {
            return None;
        }
        item.state = UploadState::Queued;
        item.request_id = None;
        item.uploaded = 0;
        item.total = 0;
        item.error = None;
        item.attempts = item.attempts.saturating_add(1);
        Some(Command::UploadFile {
            peer_id: item.peer_id,
            path: item.path.clone(),
        })
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let Some(index) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        self.items.remove(index);
        true
    }

    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::UploadProgress {
                request_id,
                uploaded,
                total,
            } => {
                self.on_progress(*request_id, *uploaded, *total);
            }
            Event::UploadFinished {
                request_id,
                message,
            } => {
                self.on_finished(*request_id, message.as_ref());
            }
            Event::Error {
                request_id: Some(request_id),
                error,
            } => {
                self.on_error(*request_id, &error.to_string());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_progress_failure_cancel_and_retry() {
        let mut queue = UploadQueue::new();
        let (id, command) = queue.enqueue(PeerId(10), "/tmp/a.png").unwrap();
        assert_eq!(
            command,
            Command::UploadFile {
                peer_id: PeerId(10),
                path: "/tmp/a.png".into()
            }
        );
        assert_eq!(queue.get(id).unwrap().state, UploadState::Queued);
        assert!(queue.mark_request(id, RequestId(5)));
        assert_eq!(queue.get(id).unwrap().state, UploadState::Uploading);
        assert_eq!(queue.on_progress(RequestId(5), 50, 100), 1);
        assert_eq!(queue.get(id).unwrap().progress(), Some(0.5));
        let ids = queue.on_error(RequestId(5), "network");
        assert_eq!(ids, vec![id]);
        assert_eq!(queue.get(id).unwrap().state, UploadState::Failed);
        assert_eq!(
            queue.retry(id),
            Some(Command::UploadFile {
                peer_id: PeerId(10),
                path: "/tmp/a.png".into()
            })
        );
        assert_eq!(queue.get(id).unwrap().attempts, 1);
        assert_eq!(queue.get(id).unwrap().state, UploadState::Queued);
        assert!(queue.mark_request(id, RequestId(6)));
        assert_eq!(
            queue.cancel(id),
            Some(Command::CancelUpload {
                request_id: RequestId(6)
            })
        );
        assert_eq!(queue.get(id).unwrap().state, UploadState::Cancelled);
        assert_eq!(queue.cancel(id), None);
    }

    #[test]
    fn upload_finished_without_message_marks_failed_and_with_message_completes() {
        let mut queue = UploadQueue::new();
        let (id, _) = queue.enqueue(PeerId(10), "/tmp/a.png").unwrap();
        queue.mark_request(id, RequestId(7));
        assert_eq!(queue.on_finished(RequestId(7), None), vec![id]);
        assert_eq!(queue.get(id).unwrap().state, UploadState::Failed);

        queue.retry(id);
        queue.mark_request(id, RequestId(8));
        let message = Message {
            id: tgx_core::model::MessageId(1),
            peer_id: PeerId(10),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: "ok".into(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: tgx_core::model::SendState::Sent,
            local_id: None,
        };
        assert_eq!(queue.on_finished(RequestId(8), Some(&message)), vec![id]);
        assert_eq!(queue.get(id).unwrap().state, UploadState::Completed);
        assert!(queue.remove(id));
        assert!(queue.is_empty());
    }

    #[test]
    fn invalid_upload_path_is_rejected() {
        let mut queue = UploadQueue::new();
        assert!(queue.enqueue(PeerId(10), "").is_none());
        assert!(queue.enqueue(PeerId(10), "bad\0path").is_none());
    }
}
