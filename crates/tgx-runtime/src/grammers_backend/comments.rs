//! Channel post comment-thread loading for the grammers backend.

use std::collections::HashSet;

use tgx_core::api::raw_tl;
use tgx_core::model::{MessageId, PeerId};

use super::*;
use crate::backend::{BackendUpdate, CommentPage, UpdateEnvelope};
use crate::convert::{convert_message, message_peers, session_peer_bare};

impl GrammersBackend {
    pub(super) async fn load_comments_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        anchor: Option<MessageId>,
        limit: u32,
    ) -> Result<CommentPage, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let Some(discussion) =
            raw_tl::get_discussion_info(&client, peer_ref, message_id.0, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?
        else {
            return Ok(CommentPage::default());
        };

        let discussion_peer_id = PeerId(session_peer_bare(discussion.peer_ref.id));
        self.cache_peer_ref(discussion_peer_id, discussion.peer_ref);

        let limit = limit.clamp(1, 100) as i32;
        let page = raw_tl::get_reply_page(
            &client,
            discussion.peer_ref,
            discussion.root_id,
            anchor.map(|id| id.0).unwrap_or(0),
            0,
            limit,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?;

        let mut ids = page.ids;
        ids.retain(|id| *id != discussion.root_id);
        ids.sort_unstable();
        ids.dedup();
        let has_more = match (anchor, page.total) {
            (None, Some(total)) => (ids.len() as u32) < total,
            _ => ids.len() >= limit as usize,
        };

        let mut comments = Vec::with_capacity(ids.len());
        let mut known_peers = HashSet::new();
        for chunk in ids.chunks(100) {
            let batch = client
                .get_messages_by_id(discussion.peer_ref, chunk)
                .await
                .map_err(invocation_error)?;
            for message in batch.into_iter().flatten() {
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
                comments.push(converted);
            }
        }
        comments.sort_by_key(|message| (message.date, message.id));
        comments.dedup_by_key(|message| message.id);

        let total_count = page
            .total
            .map(|total| total.max(comments.len() as u32))
            .or_else(|| (!comments.is_empty()).then_some(comments.len() as u32));
        Ok(CommentPage {
            discussion_peer_id: Some(discussion_peer_id),
            discussion_root_id: Some(MessageId(discussion.root_id)),
            comments,
            total_count,
            has_more,
        })
    }
}
