//! Dialog and history loading for the grammers backend.

use std::collections::HashSet;

use tgx_core::api::{ApiError, HistoryDirection};

use super::*;
use crate::avatars::{
    avatar_cache_dir, avatar_file_path, chat_photo_for_ref, peer_photo_id,
    scan_cached_avatar_files, spawn_avatar_downloads, AvatarDownloadJob,
};
use crate::backend::{BackendUpdate, DialogPage, HistoryPage, UpdateEnvelope};
use crate::convert::{
    convert_dialog, convert_message, convert_peer, dialog_preview, message_peers,
};

const DIALOG_BATCH_SIZE: usize = 25;

impl GrammersBackend {
    pub(super) async fn load_dialogs_impl(
        &self,
        _folder_id: Option<FolderId>,
        _cursor: Option<String>,
        _limit: u32,
    ) -> Result<DialogPage, ApiError> {
        let client = self.client().await?;
        let mut iter = client.iter_dialogs();
        let mut dialogs = Vec::new();
        let mut peers = Vec::new();
        let mut avatar_jobs = Vec::new();
        let mut batch_dialogs = Vec::new();
        let mut batch_peers = Vec::new();
        let mut batch_previews = Vec::new();
        let avatar_dir = avatar_cache_dir();
        let scan_dir = avatar_dir.clone();
        let (cached_exact, cached_fallbacks) = tokio::task::spawn_blocking(move || {
            let exact = scan_cached_avatar_files(&scan_dir);
            let fallbacks = tgx_store::avatars::scan_cached_avatars_in_dir(&scan_dir);
            (exact, fallbacks)
        })
        .await
        .unwrap_or_default();
        let updates_tx = self.inner.updates_tx.clone();
        while let Some(dialog) = iter.next().await.map_err(invocation_error)? {
            let mut model_peer = convert_peer(dialog.peer());
            let peer_id = model_peer.id;
            let peer_ref = dialog.peer_ref();
            self.cache_peer_ref(peer_id, peer_ref);

            let photo_id = peer_photo_id(dialog.peer());
            let exact_path = photo_id.map(|pid| avatar_file_path(&avatar_dir, peer_id, pid));
            if let Some(path) = exact_path.as_ref().filter(|p| cached_exact.contains(*p)) {
                model_peer.avatar_ref = Some(path.to_string_lossy().into_owned());
            } else {
                if let Some(cached) = cached_fallbacks.get(&peer_id.0) {
                    model_peer.avatar_ref = Some(cached.clone());
                }
                if let (Some(pid), Some(target)) = (photo_id, exact_path) {
                    avatar_jobs.push(AvatarDownloadJob {
                        peer: model_peer.clone(),
                        photo: chat_photo_for_ref(peer_ref, pid, false),
                        target,
                    });
                }
            }

            if let Some(preview) = dialog_preview(&dialog) {
                batch_previews.push((peer_id, preview));
            }
            let dialog_model = convert_dialog(&dialog);
            peers.push(model_peer.clone());
            dialogs.push(dialog_model.clone());
            batch_peers.push(model_peer);
            batch_dialogs.push(dialog_model);
            if batch_dialogs.len() >= DIALOG_BATCH_SIZE {
                let payload = BackendUpdate::DialogsChunk {
                    dialogs: std::mem::take(&mut batch_dialogs),
                    peers: std::mem::take(&mut batch_peers),
                    previews: std::mem::take(&mut batch_previews),
                };
                if updates_tx
                    .send(UpdateEnvelope {
                        cursor: None,
                        payload,
                    })
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
        if !batch_dialogs.is_empty() {
            let payload = BackendUpdate::DialogsChunk {
                dialogs: batch_dialogs,
                peers: batch_peers,
                previews: batch_previews,
            };
            let _ = updates_tx
                .send(UpdateEnvelope {
                    cursor: None,
                    payload,
                })
                .await;
        }
        spawn_avatar_downloads(
            client,
            self.inner.updates_tx.clone(),
            self.inner.avatar_in_flight.clone(),
            avatar_jobs,
        );
        Ok(DialogPage {
            dialogs,
            peers,
            next_cursor: None,
            has_more: false,
        })
    }

    pub(super) async fn load_history_impl(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    ) -> Result<HistoryPage, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let limit = limit.max(1) as usize;
        let mut iter = client.iter_messages(peer_ref).limit(limit + 1);
        if direction == HistoryDirection::Newer {
            iter = iter.reverse(true);
        }
        if let Some(anchor) = anchor {
            iter = iter.offset_id(anchor.0);
        }
        let mut messages = Vec::new();
        let mut known_peers = HashSet::new();
        while let Some(message) = iter.next().await.map_err(invocation_error)? {
            if crate::grammers_backend::is_empty_message(&message) {
                self.notify_message_deleted(peer_id, MessageId(message.id()));
                continue;
            }
            let converted = convert_message(&message);
            self.cache_message_thumbnail(converted.peer_id, &message);
            for peer in message_peers(&message) {
                if known_peers.insert(peer.id) {
                    let _ = self.inner.updates_tx.try_send(UpdateEnvelope {
                        cursor: None,
                        payload: BackendUpdate::PeerUpdated(peer),
                    });
                }
            }
            if let Some(raw_markup) = message.reply_markup() {
                let markup = tgx_core::api::raw_tl_bots::convert_reply_markup(&raw_markup);
                let _ = self.inner.updates_tx.try_send(UpdateEnvelope {
                    cursor: None,
                    payload: BackendUpdate::MessageMarkup {
                        peer_id: converted.peer_id,
                        message_id: converted.id,
                        markup,
                    },
                });
            }
            messages.push(converted);
            if messages.len() > limit {
                break;
            }
        }
        let has_more = messages.len() > limit;
        if has_more {
            messages.truncate(limit);
        }
        Ok(HistoryPage { messages, has_more })
    }

    pub(super) async fn load_message_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Result<Option<Message>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let messages = client
            .get_messages_by_id(peer_ref, &[message_id.0])
            .await
            .map_err(invocation_error)?;
        let mut found = None;
        for message in messages.into_iter().flatten() {
            if crate::grammers_backend::is_empty_message(&message) {
                self.notify_message_deleted(peer_id, MessageId(message.id()));
                continue;
            }
            for peer in message_peers(&message) {
                let _ = self.inner.updates_tx.try_send(UpdateEnvelope {
                    cursor: None,
                    payload: BackendUpdate::PeerUpdated(peer),
                });
            }
            let converted = convert_message(&message);
            self.cache_message_thumbnail(converted.peer_id, &message);
            if converted.id == message_id {
                found = Some(converted);
            }
        }
        Ok(found)
    }
}
