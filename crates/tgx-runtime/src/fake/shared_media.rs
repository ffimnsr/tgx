//! Fake shared media counts and paged media responses.

use super::*;

impl FakeBackend {
    pub(super) fn load_shared_media_counts_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<SharedMediaCounts, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard
                .calls
                .push(FakeCall::LoadSharedMediaCounts { peer_id });
            if guard.shared_media_counts_results.is_empty() {
                Ok(SharedMediaCounts::new(peer_id, 0, 0, 0, 0))
            } else {
                pop(
                    &mut guard.shared_media_counts_results,
                    "LoadSharedMediaCounts",
                )
            }
        })
    }

    pub(super) fn load_shared_media_impl(
        &self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        offset_id: Option<MessageId>,
        limit: u32,
    ) -> BoxFuture<Result<SharedMediaPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadSharedMedia {
                peer_id,
                filter,
                offset_id,
                limit,
            });
            if guard.shared_media_results.is_empty() {
                Ok(SharedMediaPage::default())
            } else {
                pop(&mut guard.shared_media_results, "LoadSharedMedia")
            }
        })
    }

    pub fn push_shared_media_counts(&self, result: Result<SharedMediaCounts, ApiError>) {
        lock_push(&self.state, |state| {
            state.shared_media_counts_results.push_back(result)
        });
    }

    pub fn push_shared_media(&self, result: Result<SharedMediaPage, ApiError>) {
        lock_push(&self.state, |state| {
            state.shared_media_results.push_back(result)
        });
    }
}
