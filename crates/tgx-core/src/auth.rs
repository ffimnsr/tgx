use anyhow::{Context, Result};
use grammers_client::sender::SenderPoolHandle;
use grammers_client::{Client, SenderPool};
use grammers_session::updates::UpdatesLike;
use grammers_session::Session;
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::mpsc::Receiver;

pub use crate::session::SessionOptions;
use crate::session::{ensure_parent_dir, SessionLock};
use crate::session_store::PersistentSession;

/// Build a Telegram `Client` connected to the network, loading or creating a
/// session at `session_path`.
///
/// Also spawns the network runner task on the Tokio runtime (a background task
/// that processes all low-level MTProto I/O).
pub async fn build_client(
    api_id: i32,
    session_path: &Path,
    session_options: SessionOptions,
) -> Result<AppClient> {
    ensure_parent_dir(session_path)?;
    let session_lock = SessionLock::acquire(session_path, session_options)?;
    build_client_with_lock(api_id, session_path, session_lock)
        .await
        .map_err(|(err, _lock)| err)
}

/// Build a client while the caller transfers ownership of an already-acquired
/// session lock. Reconnecting uses this to avoid tripping over its own lock file.
async fn build_client_with_lock(
    api_id: i32,
    session_path: &Path,
    session_lock: SessionLock,
) -> std::result::Result<AppClient, (anyhow::Error, SessionLock)> {
    let session = match PersistentSession::open(session_path)
        .with_context(|| format!("Failed to open session at '{}'", session_path.display()))
    {
        Ok(session) => Arc::new(session),
        Err(error) => return Err((error, session_lock)),
    };

    let SenderPool {
        runner,
        handle,
        updates,
    } = SenderPool::new(Arc::clone(&session), api_id);
    let sender = handle.thin.clone();
    let client = Client::new(handle);

    // Spawn the sender-pool runner; it shuts down automatically when all Client clones are
    // dropped or when the Tokio runtime exits.
    tokio::spawn(runner.run());

    Ok(AppClient {
        client,
        session,
        sender,
        session_lock: Some(session_lock),
        updates: Some(updates),
    })
}

/// Drop auth keys cached for secondary datacenters.
///
/// Exported per-DC authorizations are tied to the account's login session. After
/// Telegram revokes a session (for example from another device or via support),
/// the keys cached for other DCs are dead while the home DC may still work. Media
/// requests then fail with `SESSION_REVOKED`. Clearing the cached keys makes
/// grammers export a fresh authorization the next time that DC is used.
pub async fn discard_stale_dc_auth_keys<S: Session>(session: &S) -> usize {
    let Ok(home_dc) = session.home_dc_id() else {
        return 0;
    };
    let mut cleared = 0;

    for dc_id in 1..=5 {
        if dc_id == home_dc {
            continue;
        }
        let Ok(Some(mut option)) = session.dc_option(dc_id) else {
            continue;
        };
        if option.auth_key.is_none() {
            continue;
        }
        option.auth_key = None;
        let _ = session.set_dc_option(&option).await;
        cleared += 1;
    }

    cleared
}

pub struct AppClient {
    client: Client,
    session: Arc<PersistentSession>,
    sender: SenderPoolHandle,
    session_lock: Option<SessionLock>,
    updates: Option<Receiver<UpdatesLike>>,
}

impl AppClient {
    pub fn client(&self) -> Client {
        self.client.clone()
    }

    pub fn session(&self) -> &Arc<PersistentSession> {
        &self.session
    }

    pub fn sender(&self) -> SenderPoolHandle {
        self.sender.clone()
    }

    /// Take the sender-pool update receiver once; the update stream consumes it.
    pub fn take_updates(&mut self) -> Option<Receiver<UpdatesLike>> {
        self.updates.take()
    }

    /// Replace the underlying client with a fresh connection while keeping the
    /// existing session lock. The old sender pool is dropped once the swap is done.
    pub async fn reconnect(&mut self, api_id: i32, session_path: &Path) -> Result<()> {
        let session_lock = self
            .session_lock
            .take()
            .context("Session lock was already released")?;

        match build_client_with_lock(api_id, session_path, session_lock).await {
            Ok(mut rebuilt) => {
                std::mem::swap(self, &mut rebuilt);
                Ok(())
            }
            Err((error, session_lock)) => {
                // Restore the lock so future reconnect attempts can retry.
                self.session_lock = Some(session_lock);
                Err(error)
            }
        }
    }
}

impl Deref for AppClient {
    type Target = Client;

    fn deref(&self) -> &Self::Target {
        &self.client
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::storages::MemorySession;
    use grammers_session::types::DcOption;

    fn dc_option(id: i32) -> DcOption {
        DcOption {
            id,
            ipv4: "149.154.167.92:443".parse().unwrap(),
            ipv6: "[2001:67c:4e8:f004::a]:443".parse().unwrap(),
            auth_key: Some([7u8; 256]),
        }
    }

    #[tokio::test]
    async fn test_discard_stale_dc_auth_keys_keeps_home_dc() {
        let session = MemorySession::default();
        session.set_home_dc_id(5).await.unwrap();
        session.set_dc_option(&dc_option(4)).await.unwrap();
        session.set_dc_option(&dc_option(5)).await.unwrap();

        let cleared = discard_stale_dc_auth_keys(&session).await;

        assert_eq!(cleared, 1);
        assert!(session.dc_option(4).unwrap().unwrap().auth_key.is_none());
        assert!(session.dc_option(5).unwrap().unwrap().auth_key.is_some());
    }

    #[tokio::test]
    async fn test_discard_stale_dc_auth_keys_is_idempotent() {
        let session = MemorySession::default();
        session.set_home_dc_id(5).await.unwrap();
        session.set_dc_option(&dc_option(4)).await.unwrap();

        assert_eq!(discard_stale_dc_auth_keys(&session).await, 1);
        assert_eq!(discard_stale_dc_auth_keys(&session).await, 0);
    }

    #[tokio::test]
    async fn test_reconnect_reuses_session_lock() {
        let dir = tempfile::tempdir().unwrap();
        let session_path = dir.path().join("session");
        let lock_path = session_path.with_extension("lock");

        let mut client = build_client(12345, &session_path, SessionOptions::default())
            .await
            .unwrap();
        assert!(lock_path.exists());

        client.reconnect(12345, &session_path).await.unwrap();
        assert!(lock_path.exists());

        drop(client);
        assert!(!lock_path.exists());
    }
}
