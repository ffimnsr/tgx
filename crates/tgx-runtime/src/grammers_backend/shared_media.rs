//! Shared media totals and paged chat-scoped media search through
//! Telegram `messages.search` with media filters.

use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::PeerRef;

use tgx_core::api::ApiError;
use tgx_core::model::{MessageId, PeerId, SharedMediaCounts, SharedMediaFilter, SharedMediaPage};

use crate::backend::BoxFuture;

use super::{anyhow_error, invocation_error, GrammersBackend, REQUEST_TIMEOUT};

const SHARED_MEDIA_MAX_LIMIT: u32 = 100;

impl GrammersBackend {
    pub(super) fn load_shared_media_counts_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<SharedMediaCounts, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let (photos, videos, files, links) = tokio::join!(
                shared_media_total(
                    &client,
                    peer_ref,
                    tl::enums::MessagesFilter::InputMessagesFilterPhotos,
                ),
                shared_media_total(
                    &client,
                    peer_ref,
                    tl::enums::MessagesFilter::InputMessagesFilterVideo,
                ),
                shared_media_total(
                    &client,
                    peer_ref,
                    tl::enums::MessagesFilter::InputMessagesFilterDocument,
                ),
                shared_media_total(
                    &client,
                    peer_ref,
                    tl::enums::MessagesFilter::InputMessagesFilterUrl,
                ),
            );
            Ok(SharedMediaCounts::new(
                peer_id, photos?, videos?, files?, links?,
            ))
        })
    }

    pub(super) async fn load_shared_media_impl(
        &self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        offset_id: Option<MessageId>,
        limit: u32,
    ) -> Result<SharedMediaPage, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let limit = limit.clamp(1, SHARED_MEDIA_MAX_LIMIT) as i32;
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Shared media request timed out",
            client.invoke(&tl::functions::messages::Search {
                peer: peer_ref.into(),
                q: String::new(),
                from_id: None,
                saved_peer_id: None,
                saved_reaction: None,
                top_msg_id: None,
                filter: shared_media_filter(filter),
                min_date: 0,
                max_date: 0,
                offset_id: offset_id.map(|id| id.0).unwrap_or(0),
                add_offset: 0,
                limit,
                max_id: 0,
                min_id: 0,
                hash: 0,
            }),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        let page = self.convert_raw_messages_page(&client, response, limit as usize);
        let next_offset_id = page.messages.last().map(|message| message.id);
        Ok(SharedMediaPage {
            messages: page.messages,
            total: page.total,
            next_offset_id,
        })
    }
}

fn shared_media_filter(filter: SharedMediaFilter) -> tl::enums::MessagesFilter {
    match filter {
        SharedMediaFilter::Photos => tl::enums::MessagesFilter::InputMessagesFilterPhotos,
        SharedMediaFilter::Videos => tl::enums::MessagesFilter::InputMessagesFilterVideo,
        SharedMediaFilter::Files => tl::enums::MessagesFilter::InputMessagesFilterDocument,
        SharedMediaFilter::Links => tl::enums::MessagesFilter::InputMessagesFilterUrl,
    }
}

async fn shared_media_total(
    client: &Client,
    peer_ref: PeerRef,
    filter: tl::enums::MessagesFilter,
) -> Result<u32, ApiError> {
    let mut search = client.search_messages(peer_ref).filter(filter);
    let total = search.total().await.map_err(invocation_error)?;
    Ok(u32::try_from(total).unwrap_or(u32::MAX))
}
