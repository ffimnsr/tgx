//! Shared media total counts through Telegram `messages.search` totals.
//!
//! Telegram Desktop requests `messages.search` with an empty query, a media
//! filter, and `limit = 0`, then reads the total from the returned slice
//! count. Grammers exposes the same call through `SearchIter::total()`.

use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::PeerRef;

use tgx_core::api::ApiError;
use tgx_core::model::{PeerId, SharedMediaCounts};

use crate::backend::BoxFuture;

use super::{invocation_error, GrammersBackend};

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
