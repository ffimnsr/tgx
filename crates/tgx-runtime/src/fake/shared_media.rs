//! Fake shared media count responses.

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
}
