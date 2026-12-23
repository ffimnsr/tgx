//! Dedicated WAL read-only SQLite actor so interactive UI reads (opening chats,
//! hydrating drafts, searching) never queue behind background `PersistBatch`
//! write transactions.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use tokio::sync::{mpsc, oneshot};

use crate::accounts::{self, AccountRecord};
use crate::cache;
use crate::chats::{self, DialogRecord, FolderRecord, PeerRecord};
use crate::drafts::{self, DraftRecord};
use crate::error::{StoreError, StoreResult};
use crate::messages::{self, MessageRecord, PageDirection};
use crate::outbox::{self, OutboxRecord};
use crate::search::{self, SearchHit};
use crate::state::{self, DownloadRecord, MediaCacheEntry};

type Reply<T> = oneshot::Sender<StoreResult<T>>;

pub(crate) enum ReadOp {
    GetMessage {
        peer_id: i64,
        message_id: i64,
        reply: Reply<Option<MessageRecord>>,
    },
    ListFolders {
        reply: Reply<Vec<FolderRecord>>,
    },
    ListPeers {
        reply: Reply<Vec<PeerRecord>>,
    },
    GetDraft {
        peer_id: i64,
        reply: Reply<Option<DraftRecord>>,
    },
    ListOutbox {
        reply: Reply<Vec<OutboxRecord>>,
    },
    PageMessages {
        peer_id: i64,
        anchor: Option<i64>,
        direction: PageDirection,
        limit: usize,
        reply: Reply<Vec<MessageRecord>>,
    },
    PageMessagesBatch {
        peer_ids: Vec<i64>,
        limit: usize,
        reply: Reply<Vec<(i64, Vec<MessageRecord>)>>,
    },
    SearchMessages {
        query: String,
        offset: usize,
        limit: usize,
        reply: Reply<Vec<SearchHit>>,
    },
    ListAccounts {
        reply: Reply<Vec<AccountRecord>>,
    },
    ListDialogs {
        folder_id: Option<i64>,
        reply: Reply<Vec<DialogRecord>>,
    },
    GetSyncState {
        key: String,
        reply: Reply<Option<String>>,
    },
    GetSettingJson {
        key: String,
        reply: Reply<Option<(String, u32)>>,
    },
    ListDownloads {
        status: Option<String>,
        reply: Reply<Vec<DownloadRecord>>,
    },
    GetMediaCache {
        key: String,
        reply: Reply<Option<MediaCacheEntry>>,
    },
    MediaCacheUsage {
        reply: Reply<(u64, u64)>,
    },
    Shutdown {
        reply: Reply<()>,
    },
}

#[derive(Clone)]
pub(crate) struct ReaderHandle {
    tx: mpsc::Sender<ReadOp>,
}

impl ReaderHandle {
    pub(crate) async fn request<T>(
        &self,
        build: impl FnOnce(Reply<T>) -> ReadOp,
    ) -> StoreResult<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(build(tx))
            .await
            .map_err(|_| StoreError::ActorClosed)?;
        rx.await.map_err(|_| StoreError::ActorClosed)?
    }

    pub(crate) async fn shutdown(&self) -> StoreResult<()> {
        self.request(|reply| ReadOp::Shutdown { reply }).await
    }
}

/// Spawn a read-only WAL reader thread paired with the single-writer actor.
pub(crate) fn spawn_reader_actor(
    db_path: impl AsRef<Path>,
    capacity: usize,
) -> StoreResult<ReaderHandle> {
    let capacity = capacity.max(1);
    let conn = Connection::open_with_flags(
        db_path.as_ref(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "query_only", "ON")?;
    let (tx, mut rx) = mpsc::channel::<ReadOp>(capacity);
    std::thread::Builder::new()
        .name("tgx-store-reader".into())
        .spawn(move || {
            while let Some(op) = rx.blocking_recv() {
                if handle_read_op(&conn, op) {
                    break;
                }
            }
        })
        .map_err(|e| StoreError::io("tgx-store-reader", e))?;
    Ok(ReaderHandle { tx })
}

fn handle_read_op(conn: &Connection, op: ReadOp) -> bool {
    match op {
        ReadOp::GetMessage {
            peer_id,
            message_id,
            reply,
        } => {
            let _ = reply.send(messages::get_message(conn, peer_id, message_id));
        }
        ReadOp::ListFolders { reply } => {
            let _ = reply.send(chats::list_folders(conn));
        }
        ReadOp::ListPeers { reply } => {
            let _ = reply.send(chats::list_peers(conn));
        }
        ReadOp::GetDraft { peer_id, reply } => {
            let _ = reply.send(drafts::get_draft(conn, peer_id));
        }
        ReadOp::ListOutbox { reply } => {
            let _ = reply.send(outbox::list_outbox(conn));
        }
        ReadOp::PageMessages {
            peer_id,
            anchor,
            direction,
            limit,
            reply,
        } => {
            let _ = reply.send(messages::page_messages(
                conn, peer_id, anchor, direction, limit,
            ));
        }
        ReadOp::PageMessagesBatch {
            peer_ids,
            limit,
            reply,
        } => {
            let mut out = Vec::with_capacity(peer_ids.len());
            let mut err = None;
            for peer_id in peer_ids {
                match messages::page_messages(conn, peer_id, None, PageDirection::Older, limit) {
                    Ok(records) => {
                        if !records.is_empty() {
                            out.push((peer_id, records));
                        }
                    }
                    Err(e) => {
                        err = Some(e);
                        break;
                    }
                }
            }
            let _ = reply.send(match err {
                Some(e) => Err(e),
                None => Ok(out),
            });
        }
        ReadOp::SearchMessages {
            query,
            offset,
            limit,
            reply,
        } => {
            let _ = reply.send(search::search_messages_page(conn, &query, offset, limit));
        }
        ReadOp::ListAccounts { reply } => {
            let _ = reply.send(accounts::list_accounts(conn));
        }
        ReadOp::ListDialogs { folder_id, reply } => {
            let _ = reply.send(chats::list_dialogs(conn, folder_id));
        }
        ReadOp::GetSyncState { key, reply } => {
            let _ = reply.send(state::get_sync_state(conn, &key));
        }
        ReadOp::GetSettingJson { key, reply } => {
            let _ = reply.send(state::get_setting_json(conn, &key));
        }
        ReadOp::ListDownloads { status, reply } => {
            let _ = reply.send(state::list_downloads(conn, status.as_deref()));
        }
        ReadOp::GetMediaCache { key, reply } => {
            let _ = reply.send(state::get_media_cache(conn, &key));
        }
        ReadOp::MediaCacheUsage { reply } => {
            let _ = reply.send(cache::media_cache_usage(conn));
        }
        ReadOp::Shutdown { reply } => {
            let _ = reply.send(Ok(()));
            return true;
        }
    }
    false
}
