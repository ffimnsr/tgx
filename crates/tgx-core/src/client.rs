use anyhow::Result;
use grammers_client::Client;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::auth::{build_client, AppClient, SessionOptions};
use crate::pacing::Pacer;
use crate::session_store::PersistentSession;
use grammers_client::sender::SenderPoolHandle;
use grammers_session::updates::UpdatesLike;
use grammers_session::Session;
use tokio::sync::mpsc::UnboundedReceiver;

/// Cloneable cancellation token used by long-running client operations.
#[derive(Clone)]
pub struct CancellationToken {
    tx: Arc<tokio::sync::watch::Sender<bool>>,
}

impl CancellationToken {
    pub fn new() -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(false);
        Self { tx: Arc::new(tx) }
    }

    pub fn cancel(&self) {
        self.tx.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }

    pub async fn cancelled(&self) {
        let mut rx = self.tx.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = rx.changed().await;
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

/// Client lifecycle wrapper with reconnect, pacing, session lock, and cancellation.
pub struct ResilientClient {
    pub api_id: i32,
    pub session_path: PathBuf,
    inner: tokio::sync::Mutex<AppClient>,
    pacing: Pacer,
    cancellation: CancellationToken,
}

impl ResilientClient {
    pub async fn new(
        api_id: i32,
        session_path: PathBuf,
        session_options: SessionOptions,
    ) -> Result<Self> {
        let inner = build_client(api_id, &session_path, session_options).await?;
        Ok(Self {
            api_id,
            session_path,
            inner: tokio::sync::Mutex::new(inner),
            pacing: Pacer::new(),
            cancellation: CancellationToken::new(),
        })
    }

    pub async fn client(&self) -> Client {
        self.inner.lock().await.client()
    }

    pub async fn session_and_sender(&self) -> (Arc<PersistentSession>, SenderPoolHandle) {
        let guard = self.inner.lock().await;
        (Arc::clone(guard.session()), guard.sender())
    }

    /// Take the current sender-pool update receiver, if not already taken.
    pub async fn take_updates(&self) -> Option<UnboundedReceiver<UpdatesLike>> {
        self.inner.lock().await.take_updates()
    }

    /// Resolve a bare peer id against the session peer cache.
    pub async fn peer_ref(
        &self,
        peer_id: grammers_session::types::PeerId,
    ) -> Option<grammers_session::types::PeerRef> {
        let guard = self.inner.lock().await;
        guard.session().peer_ref(peer_id).await
    }

    pub async fn reconnect(&self) -> Result<()> {
        let mut guard = self.inner.lock().await;
        guard.reconnect(self.api_id, &self.session_path).await
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    pub async fn wait_for_pacing(&self) {
        if self.cancellation.is_cancelled() {
            return;
        }
        tokio::select! {
            _ = self.pacing.wait() => {}
            _ = self.cancellation.cancelled() => {}
        }
    }

    pub async fn apply_pacing(&self, delay: Duration) {
        self.pacing.apply(delay).await;
    }

    pub async fn clear_pacing_if_elapsed(&self) {
        self.pacing.clear_if_elapsed().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_cancellation_token_is_observable() {
        let token = CancellationToken::new();
        assert!(!token.is_cancelled());

        let waiter = {
            let token = token.clone();
            tokio::spawn(async move {
                token.cancelled().await;
            })
        };
        tokio::task::yield_now().await;
        token.cancel();
        assert!(token.is_cancelled());
        waiter.await.unwrap();

        // Already-cancelled tokens resolve immediately.
        token.cancelled().await;
    }

    #[tokio::test(start_paused = true)]
    async fn test_cancelled_client_skips_pacing_wait() {
        let dir = tempfile::tempdir().unwrap();
        let session_path = dir.path().join("session");
        let client = ResilientClient::new(12345, session_path, SessionOptions::default())
            .await
            .unwrap();
        client.apply_pacing(Duration::from_secs(600)).await;
        client.cancel();

        tokio::time::timeout(Duration::from_millis(10), client.wait_for_pacing())
            .await
            .expect("cancelled client must not wait for pacing");
    }
}
