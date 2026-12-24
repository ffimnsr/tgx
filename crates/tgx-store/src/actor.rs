//! Single-writer store actor with bounded backpressure.
//!
//! The actor owns one SQLite connection on a dedicated OS thread. Callers send
//! requests over a bounded channel and await a oneshot reply, so the async/UI
//! runtime never blocks on SQLite. Writes are executed in transactions by the
//! single writer thread.

use std::path::Path;

use tokio::sync::{mpsc, oneshot};

use crate::accounts::{self, AccountRecord, LocalDataReport};
use crate::actor_reader::{spawn_reader_actor, ReadOp, ReaderHandle};
use crate::cache::{self, CleanupReport};
use crate::chats::{self, DialogRecord, FolderRecord, PeerRecord};
use crate::drafts::{self, DraftRecord};
use crate::error::{StoreError, StoreResult};
use crate::maintenance::{self, MaintenanceReport};
use crate::messages::{self, MessageRecord, NewMessage, PageDirection};
use crate::outbox::{self, OutboxRecord};
use crate::search::SearchHit;
use crate::state::{self, DownloadRecord, MediaCacheEntry};
use crate::store::Store;

pub const DEFAULT_CAPACITY: usize = 64;

type Reply<T> = oneshot::Sender<StoreResult<T>>;

/// Coalesced background cache writes executed in one transaction.
#[derive(Debug, Clone, Default)]
pub struct PersistBatch {
    pub peers: Vec<PeerRecord>,
    pub dialogs: Vec<DialogRecord>,
    pub messages: Vec<NewMessage>,
    pub deleted_messages: Vec<(i64, i64)>,
}

enum ActorOp {
    UpsertMessage {
        message: NewMessage,
        reply: Reply<()>,
    },
    EditMessage {
        peer_id: i64,
        message_id: i64,
        text: String,
        entities_json: String,
        media_json: Option<String>,
        edited_at: i64,
        reply: Reply<bool>,
    },
    DeleteMessage {
        peer_id: i64,
        message_id: i64,
        reply: Reply<bool>,
    },
    UpsertPeer {
        peer: PeerRecord,
        reply: Reply<()>,
    },
    UpsertFolder {
        folder: FolderRecord,
        reply: Reply<()>,
    },
    RemoveAccount {
        account_id: i64,
        reply: Reply<bool>,
    },
    ReorderAccounts {
        ordered_ids: Vec<i64>,
        reply: Reply<()>,
    },
    DeleteLocalData {
        remove_accounts: bool,
        reply: Reply<LocalDataReport>,
    },
    UpsertDraft {
        draft: DraftRecord,
        reply: Reply<()>,
    },
    DeleteDraft {
        peer_id: i64,
        reply: Reply<bool>,
    },
    UpsertOutbox {
        record: OutboxRecord,
        reply: Reply<()>,
    },
    DeleteOutbox {
        local_id: String,
        reply: Reply<bool>,
    },
    AddAccount {
        account: AccountRecord,
        reply: Reply<()>,
    },
    ActivateAccount {
        account_id: i64,
        reply: Reply<()>,
    },
    UpsertDialog {
        dialog: DialogRecord,
        reply: Reply<()>,
    },
    SetSyncState {
        key: String,
        value_json: String,
        reply: Reply<()>,
    },
    SetSettingJson {
        key: String,
        value_json: String,
        reply: Reply<u32>,
    },
    UpsertDownload {
        record: DownloadRecord,
        reply: Reply<i64>,
    },
    RemoveDownload {
        id: i64,
        reply: Reply<bool>,
    },
    UpsertMediaCache {
        entry: MediaCacheEntry,
        reply: Reply<()>,
    },
    Maintenance {
        reply: Reply<MaintenanceReport>,
    },
    ClearCache {
        cache_root: std::path::PathBuf,
        reply: Reply<CleanupReport>,
    },
    EnforceCacheLimit {
        cache_root: std::path::PathBuf,
        limit_bytes: u64,
        reply: Reply<CleanupReport>,
    },
    PersistBatch {
        batch: PersistBatch,
        reply: Reply<()>,
    },
    Shutdown {
        reply: Reply<()>,
    },
}

/// Cloneable handle to the store actor (writer + dedicated WAL reader).
#[derive(Clone)]
pub struct StoreHandle {
    tx: mpsc::Sender<ActorOp>,
    reader: ReaderHandle,
}

/// Spawn a store actor for `db_path` with bounded queue `capacity`.
pub fn spawn_store_actor(db_path: impl AsRef<Path>, capacity: usize) -> StoreResult<StoreHandle> {
    let capacity = capacity.max(1);
    let path = db_path.as_ref();
    let store = Store::open(path)?;
    let reader = spawn_reader_actor(path, capacity)?;
    let (tx, mut rx) = mpsc::channel::<ActorOp>(capacity);
    std::thread::Builder::new()
        .name("tgx-store-actor".into())
        .spawn(move || {
            while let Some(op) = rx.blocking_recv() {
                if handle_op(&store, op) {
                    break;
                }
            }
        })
        .map_err(|e| StoreError::io("tgx-store-actor", e))?;
    Ok(StoreHandle { tx, reader })
}

fn handle_op(store: &Store, op: ActorOp) -> bool {
    let conn = store.connection();
    match op {
        ActorOp::UpsertMessage { message, reply } => {
            let result = in_tx(conn, |tx| messages::upsert_message(tx, &message));
            let _ = reply.send(result);
        }
        ActorOp::EditMessage {
            peer_id,
            message_id,
            text,
            entities_json,
            media_json,
            edited_at,
            reply,
        } => {
            let result = in_tx(conn, |tx| {
                messages::edit_message(
                    tx,
                    peer_id,
                    message_id,
                    &text,
                    &entities_json,
                    media_json.as_deref(),
                    edited_at,
                )
            });
            let _ = reply.send(result);
        }
        ActorOp::DeleteMessage {
            peer_id,
            message_id,
            reply,
        } => {
            let result = in_tx(conn, |tx| messages::delete_message(tx, peer_id, message_id));
            let _ = reply.send(result);
        }
        ActorOp::UpsertPeer { peer, reply } => {
            let result = in_tx(conn, |tx| chats::upsert_peer(tx, &peer));
            let _ = reply.send(result);
        }
        ActorOp::UpsertFolder { folder, reply } => {
            let result = in_tx(conn, |tx| chats::upsert_folder(tx, &folder));
            let _ = reply.send(result);
        }
        ActorOp::RemoveAccount { account_id, reply } => {
            let result = in_tx(conn, |tx| accounts::remove_account(tx, account_id));
            let _ = reply.send(result);
        }
        ActorOp::ReorderAccounts { ordered_ids, reply } => {
            let result = in_tx(conn, |tx| accounts::reorder_accounts(tx, &ordered_ids));
            let _ = reply.send(result);
        }
        ActorOp::DeleteLocalData {
            remove_accounts,
            reply,
        } => {
            let result = in_tx(conn, |tx| accounts::delete_local_data(tx, remove_accounts));
            let _ = reply.send(result);
        }
        ActorOp::UpsertDraft { draft, reply } => {
            let result = in_tx(conn, |tx| drafts::upsert_draft(tx, &draft));
            let _ = reply.send(result);
        }
        ActorOp::DeleteDraft { peer_id, reply } => {
            let result = in_tx(conn, |tx| drafts::delete_draft(tx, peer_id));
            let _ = reply.send(result);
        }
        ActorOp::UpsertOutbox { record, reply } => {
            let result = in_tx(conn, |tx| outbox::upsert_outbox(tx, &record));
            let _ = reply.send(result);
        }
        ActorOp::DeleteOutbox { local_id, reply } => {
            let result = in_tx(conn, |tx| outbox::delete_outbox(tx, &local_id));
            let _ = reply.send(result);
        }
        ActorOp::AddAccount { account, reply } => {
            let result = in_tx(conn, |tx| accounts::add_account(tx, &account));
            let _ = reply.send(result);
        }
        ActorOp::ActivateAccount { account_id, reply } => {
            let result = in_tx(conn, |tx| accounts::activate_account(tx, account_id));
            let _ = reply.send(result);
        }
        ActorOp::UpsertDialog { dialog, reply } => {
            let result = in_tx(conn, |tx| chats::upsert_dialog(tx, &dialog));
            let _ = reply.send(result);
        }
        ActorOp::SetSyncState {
            key,
            value_json,
            reply,
        } => {
            let result = in_tx(conn, |tx| state::set_sync_state(tx, &key, &value_json));
            let _ = reply.send(result);
        }
        ActorOp::SetSettingJson {
            key,
            value_json,
            reply,
        } => {
            let result = in_tx(conn, |tx| state::set_setting_json(tx, &key, &value_json));
            let _ = reply.send(result);
        }
        ActorOp::UpsertDownload { record, reply } => {
            let result = in_tx(conn, |tx| state::upsert_download(tx, &record));
            let _ = reply.send(result);
        }
        ActorOp::RemoveDownload { id, reply } => {
            let result = in_tx(conn, |tx| state::remove_download(tx, id));
            let _ = reply.send(result);
        }
        ActorOp::UpsertMediaCache { entry, reply } => {
            let result = in_tx(conn, |tx| state::upsert_media_cache(tx, &entry));
            let _ = reply.send(result);
        }
        ActorOp::Maintenance { reply } => {
            let result = maintenance::run_maintenance(conn);
            let _ = reply.send(result);
        }
        ActorOp::ClearCache { cache_root, reply } => {
            let result = in_tx(conn, |tx| cache::clear_cache(tx, &cache_root));
            let _ = reply.send(result);
        }
        ActorOp::EnforceCacheLimit {
            cache_root,
            limit_bytes,
            reply,
        } => {
            let result = in_tx(conn, |tx| {
                cache::enforce_cache_limit(tx, &cache_root, limit_bytes)
            });
            let _ = reply.send(result);
        }
        ActorOp::PersistBatch { batch, reply } => {
            let result = in_tx(conn, |tx| {
                for peer in &batch.peers {
                    chats::upsert_peer(tx, peer)?;
                }
                for dialog in &batch.dialogs {
                    chats::upsert_dialog(tx, dialog)?;
                }
                for message in &batch.messages {
                    messages::upsert_message(tx, message)?;
                }
                for (peer_id, message_id) in &batch.deleted_messages {
                    messages::delete_message(tx, *peer_id, *message_id)?;
                }
                Ok(())
            });
            let _ = reply.send(result);
        }
        ActorOp::Shutdown { reply } => {
            let _ = reply.send(Ok(()));
            return true;
        }
    }
    false
}

fn in_tx<T>(
    conn: &rusqlite::Connection,
    f: impl FnOnce(&rusqlite::Connection) -> StoreResult<T>,
) -> StoreResult<T> {
    let tx = conn.unchecked_transaction()?;
    let value = f(&tx)?;
    tx.commit()?;
    Ok(value)
}

impl StoreHandle {
    async fn request<T>(&self, build: impl FnOnce(Reply<T>) -> ActorOp) -> StoreResult<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(build(tx))
            .await
            .map_err(|_| StoreError::ActorClosed)?;
        rx.await.map_err(|_| StoreError::ActorClosed)?
    }

    pub async fn upsert_message(&self, message: NewMessage) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertMessage { message, reply })
            .await
    }

    pub async fn edit_message(
        &self,
        peer_id: i64,
        message_id: i64,
        text: String,
        entities_json: String,
        media_json: Option<String>,
        edited_at: i64,
    ) -> StoreResult<bool> {
        self.request(|reply| ActorOp::EditMessage {
            peer_id,
            message_id,
            text,
            entities_json,
            media_json,
            edited_at,
            reply,
        })
        .await
    }

    pub async fn delete_message(&self, peer_id: i64, message_id: i64) -> StoreResult<bool> {
        self.request(|reply| ActorOp::DeleteMessage {
            peer_id,
            message_id,
            reply,
        })
        .await
    }

    pub async fn get_message(
        &self,
        peer_id: i64,
        message_id: i64,
    ) -> StoreResult<Option<MessageRecord>> {
        self.reader
            .request(|reply| ReadOp::GetMessage {
                peer_id,
                message_id,
                reply,
            })
            .await
    }

    pub async fn upsert_peer(&self, peer: PeerRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertPeer { peer, reply })
            .await
    }

    pub async fn upsert_folder(&self, folder: FolderRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertFolder { folder, reply })
            .await
    }

    pub async fn list_folders(&self) -> StoreResult<Vec<FolderRecord>> {
        self.reader
            .request(|reply| ReadOp::ListFolders { reply })
            .await
    }

    pub async fn list_peers(&self) -> StoreResult<Vec<PeerRecord>> {
        self.reader
            .request(|reply| ReadOp::ListPeers { reply })
            .await
    }

    pub async fn remove_account(&self, account_id: i64) -> StoreResult<bool> {
        self.request(|reply| ActorOp::RemoveAccount { account_id, reply })
            .await
    }

    pub async fn reorder_accounts(&self, ordered_ids: Vec<i64>) -> StoreResult<()> {
        self.request(|reply| ActorOp::ReorderAccounts { ordered_ids, reply })
            .await
    }

    pub async fn delete_local_data(&self, remove_accounts: bool) -> StoreResult<LocalDataReport> {
        self.request(|reply| ActorOp::DeleteLocalData {
            remove_accounts,
            reply,
        })
        .await
    }

    pub async fn upsert_draft(&self, draft: DraftRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertDraft { draft, reply })
            .await
    }

    pub async fn get_draft(&self, peer_id: i64) -> StoreResult<Option<DraftRecord>> {
        self.reader
            .request(|reply| ReadOp::GetDraft { peer_id, reply })
            .await
    }

    pub async fn delete_draft(&self, peer_id: i64) -> StoreResult<bool> {
        self.request(|reply| ActorOp::DeleteDraft { peer_id, reply })
            .await
    }

    pub async fn upsert_outbox(&self, record: OutboxRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertOutbox { record, reply })
            .await
    }

    pub async fn list_outbox(&self) -> StoreResult<Vec<OutboxRecord>> {
        self.reader
            .request(|reply| ReadOp::ListOutbox { reply })
            .await
    }

    pub async fn delete_outbox(&self, local_id: String) -> StoreResult<bool> {
        self.request(|reply| ActorOp::DeleteOutbox { local_id, reply })
            .await
    }

    pub async fn page_messages(
        &self,
        peer_id: i64,
        anchor: Option<i64>,
        direction: PageDirection,
        limit: usize,
    ) -> StoreResult<Vec<MessageRecord>> {
        self.reader
            .request(|reply| ReadOp::PageMessages {
                peer_id,
                anchor,
                direction,
                limit,
                reply,
            })
            .await
    }

    /// Fetch the latest `limit` cached messages for multiple peers in one
    /// non-blocking WAL reader roundtrip (used to pre-warm top chats on boot).
    pub async fn page_messages_batch(
        &self,
        peer_ids: Vec<i64>,
        limit: usize,
    ) -> StoreResult<Vec<(i64, Vec<MessageRecord>)>> {
        if peer_ids.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        self.reader
            .request(|reply| ReadOp::PageMessagesBatch {
                peer_ids,
                limit,
                reply,
            })
            .await
    }

    pub async fn search_messages(
        &self,
        query: impl Into<String>,
        limit: usize,
    ) -> StoreResult<Vec<SearchHit>> {
        self.search_messages_page(query, 0, limit).await
    }

    pub async fn search_messages_page(
        &self,
        query: impl Into<String>,
        offset: usize,
        limit: usize,
    ) -> StoreResult<Vec<SearchHit>> {
        self.reader
            .request(|reply| ReadOp::SearchMessages {
                query: query.into(),
                offset,
                limit,
                reply,
            })
            .await
    }

    pub async fn add_account(&self, account: AccountRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::AddAccount { account, reply })
            .await
    }

    pub async fn list_accounts(&self) -> StoreResult<Vec<AccountRecord>> {
        self.reader
            .request(|reply| ReadOp::ListAccounts { reply })
            .await
    }

    pub async fn activate_account(&self, account_id: i64) -> StoreResult<()> {
        self.request(|reply| ActorOp::ActivateAccount { account_id, reply })
            .await
    }

    pub async fn upsert_dialog(&self, dialog: DialogRecord) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertDialog { dialog, reply })
            .await
    }

    pub async fn list_dialogs(&self, folder_id: Option<i64>) -> StoreResult<Vec<DialogRecord>> {
        self.reader
            .request(|reply| ReadOp::ListDialogs { folder_id, reply })
            .await
    }

    pub async fn set_sync_state(
        &self,
        key: impl Into<String>,
        value_json: impl Into<String>,
    ) -> StoreResult<()> {
        self.request(|reply| ActorOp::SetSyncState {
            key: key.into(),
            value_json: value_json.into(),
            reply,
        })
        .await
    }

    pub async fn get_sync_state(&self, key: impl Into<String>) -> StoreResult<Option<String>> {
        self.reader
            .request(|reply| ReadOp::GetSyncState {
                key: key.into(),
                reply,
            })
            .await
    }

    pub async fn set_setting_json(
        &self,
        key: impl Into<String>,
        value_json: impl Into<String>,
    ) -> StoreResult<u32> {
        self.request(|reply| ActorOp::SetSettingJson {
            key: key.into(),
            value_json: value_json.into(),
            reply,
        })
        .await
    }

    pub async fn get_setting_json(
        &self,
        key: impl Into<String>,
    ) -> StoreResult<Option<(String, u32)>> {
        self.reader
            .request(|reply| ReadOp::GetSettingJson {
                key: key.into(),
                reply,
            })
            .await
    }

    pub async fn upsert_download(&self, record: DownloadRecord) -> StoreResult<i64> {
        self.request(|reply| ActorOp::UpsertDownload { record, reply })
            .await
    }

    pub async fn remove_download(&self, id: i64) -> StoreResult<bool> {
        self.request(|reply| ActorOp::RemoveDownload { id, reply })
            .await
    }

    pub async fn list_downloads(&self, status: Option<String>) -> StoreResult<Vec<DownloadRecord>> {
        self.reader
            .request(|reply| ReadOp::ListDownloads { status, reply })
            .await
    }

    pub async fn upsert_media_cache(&self, entry: MediaCacheEntry) -> StoreResult<()> {
        self.request(|reply| ActorOp::UpsertMediaCache { entry, reply })
            .await
    }

    pub async fn get_media_cache(
        &self,
        key: impl Into<String>,
    ) -> StoreResult<Option<MediaCacheEntry>> {
        self.reader
            .request(|reply| ReadOp::GetMediaCache {
                key: key.into(),
                reply,
            })
            .await
    }

    pub async fn run_maintenance(&self) -> StoreResult<MaintenanceReport> {
        self.request(|reply| ActorOp::Maintenance { reply }).await
    }

    pub async fn clear_cache(
        &self,
        cache_root: impl Into<std::path::PathBuf>,
    ) -> StoreResult<CleanupReport> {
        self.request(|reply| ActorOp::ClearCache {
            cache_root: cache_root.into(),
            reply,
        })
        .await
    }

    pub async fn enforce_cache_limit(
        &self,
        cache_root: impl Into<std::path::PathBuf>,
        limit_bytes: u64,
    ) -> StoreResult<CleanupReport> {
        self.request(|reply| ActorOp::EnforceCacheLimit {
            cache_root: cache_root.into(),
            limit_bytes,
            reply,
        })
        .await
    }

    pub async fn media_cache_usage(&self) -> StoreResult<(u64, u64)> {
        self.reader
            .request(|reply| ReadOp::MediaCacheUsage { reply })
            .await
    }

    /// Apply coalesced background cache writes in one transaction.
    pub async fn persist_batch(&self, batch: PersistBatch) -> StoreResult<()> {
        self.request(|reply| ActorOp::PersistBatch { batch, reply })
            .await
    }

    /// Flush and stop both reader and writer actor threads.
    pub async fn shutdown(&self) -> StoreResult<()> {
        let reader_res = self.reader.shutdown().await;
        let writer_res = self.request(|reply| ActorOp::Shutdown { reply }).await;
        writer_res.and(reader_res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::NewMessage;
    use std::time::Duration;

    fn message(id: i64) -> NewMessage {
        NewMessage {
            peer_id: 1,
            message_id: id,
            sender_id: None,
            date: id,
            edited_at: None,
            text: format!("msg {id}"),
            service: None,
            grouped_id: None,
            entities_json: "[]".into(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        }
    }

    #[tokio::test]
    async fn test_actor_concurrent_requests_are_serialized() {
        let dir = tempfile::tempdir().unwrap();
        let handle = spawn_store_actor(dir.path().join("store.db"), 4).unwrap();

        let mut tasks = Vec::new();
        for id in 1..=32 {
            let handle = handle.clone();
            tasks.push(tokio::spawn(async move {
                handle.upsert_message(message(id)).await.unwrap();
                handle
                    .set_sync_state(format!("k{id}"), format!("{id}"))
                    .await
                    .unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        let page = handle
            .page_messages(1, None, PageDirection::Older, 100)
            .await
            .unwrap();
        assert_eq!(page.len(), 32);
        assert_eq!(
            handle.get_sync_state("k7").await.unwrap().as_deref(),
            Some("7")
        );
        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_actor_reports_errors_and_backpressure() {
        let dir = tempfile::tempdir().unwrap();
        let handle = spawn_store_actor(dir.path().join("store.db"), 1).unwrap();

        // Duplicate account id surfaces a typed sqlite error through the actor.
        let account = AccountRecord {
            account_id: 1,
            label: "a".into(),
            phone: None,
            user_id: None,
            is_active: false,
            sort_order: 0,
        };
        handle.add_account(account.clone()).await.unwrap();
        assert!(handle.add_account(account).await.is_err());

        // Fill the queue faster than the actor can process; sends await instead of failing.
        let many = async {
            for id in 0..20 {
                handle.set_sync_state(format!("b{id}"), "x").await.unwrap();
            }
        };
        tokio::time::timeout(Duration::from_secs(5), many)
            .await
            .expect("bounded channel must drain");
        handle.shutdown().await.unwrap();
        // After shutdown, new requests fail closed.
        assert!(matches!(
            handle.list_accounts().await,
            Err(StoreError::ActorClosed)
        ));
    }

    #[tokio::test]
    async fn test_wal_reader_batch_and_read_after_write() {
        let dir = tempfile::tempdir().unwrap();
        let handle = spawn_store_actor(dir.path().join("store.db"), 8).unwrap();

        let mut batch = PersistBatch::default();
        for peer in 1..=3 {
            for id in 1..=5 {
                let mut m = message(id);
                m.peer_id = peer;
                batch.messages.push(m);
            }
        }
        handle.persist_batch(batch).await.unwrap();

        let pages = handle
            .page_messages_batch(vec![1, 2, 999], 3)
            .await
            .unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].0, 1);
        assert_eq!(pages[0].1.len(), 3);
        assert_eq!(pages[0].1[0].message_id, 5);
        assert_eq!(pages[1].0, 2);
        assert_eq!(pages[1].1.len(), 3);
        handle.shutdown().await.unwrap();
    }
}
