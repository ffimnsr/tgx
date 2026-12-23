use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use futures_core::future::BoxFuture;
use grammers_session::types::{
    ChannelKind, ChannelState, DcOption, PeerAuth, PeerId, PeerInfo, PeerKind, UpdateState,
    UpdatesState,
};
use grammers_session::Session;
use rusqlite::{params, Connection, OptionalExtension};

const VERSION: i64 = 1;
const DEFAULT_DC: i32 = 2;

struct Cache {
    home_dc: i32,
    dc_options: HashMap<i32, DcOption>,
    /// In-memory mirror of `peer_info` (`bot_api_dialog_id -> (hash, subtype)`)
    /// so peer lookups and unchanged `cache_peer` calls avoid SQLite I/O.
    peers: HashMap<i64, (Option<i64>, Option<i64>)>,
    self_peer_id: Option<i64>,
}

/// SQLite-backed grammers session compatible with the grammers `SqliteSession`
/// schema, implemented with `rusqlite` so the workspace uses one SQLite build.
pub struct PersistentSession {
    connection: Mutex<Connection>,
    cache: Mutex<Cache>,
}

impl PersistentSession {
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)
            .with_context(|| format!("Failed to open session at '{}'", path.display()))?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        init_schema(&connection)?;

        let home_dc = connection
            .query_row("SELECT dc_id FROM dc_home LIMIT 1", [], |row| {
                row.get::<_, i32>(0)
            })
            .optional()?
            .unwrap_or(DEFAULT_DC);

        let mut dc_options = HashMap::new();
        {
            let mut statement =
                connection.prepare("SELECT dc_id, ipv4, ipv6, auth_key FROM dc_option")?;
            let rows = statement.query_map([], |row| {
                let id: i32 = row.get(0)?;
                let ipv4: String = row.get(1)?;
                let ipv6: String = row.get(2)?;
                let auth_key: Option<Vec<u8>> = row.get(3)?;
                Ok((id, ipv4, ipv6, auth_key))
            })?;
            for row in rows {
                let (id, ipv4, ipv6, auth_key) = row?;
                let Ok(ipv4) = ipv4.parse::<SocketAddrV4>() else {
                    continue;
                };
                let Ok(ipv6) = ipv6.parse::<SocketAddrV6>() else {
                    continue;
                };
                let auth_key = auth_key.and_then(|bytes| bytes.try_into().ok());
                dc_options.insert(
                    id,
                    DcOption {
                        id,
                        ipv4,
                        ipv6,
                        auth_key,
                    },
                );
            }
        }

        let mut peers = HashMap::new();
        let mut self_peer_id = None;
        {
            let mut statement =
                connection.prepare("SELECT peer_id, hash, subtype FROM peer_info")?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            })?;
            for row in rows {
                let (peer_id, hash, subtype) = row?;
                if subtype.is_some_and(|s| s & 1 != 0) && self_peer_id.is_none() {
                    self_peer_id = Some(peer_id);
                }
                peers.insert(peer_id, (hash, subtype));
            }
        }

        Ok(Self {
            connection: Mutex::new(connection),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
                peers,
                self_peer_id,
            }),
        })
    }
}

fn init_schema(connection: &Connection) -> Result<()> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version >= VERSION {
        return Ok(());
    }
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS dc_home (
            dc_id INTEGER NOT NULL,
            PRIMARY KEY(dc_id));
        CREATE TABLE IF NOT EXISTS dc_option (
            dc_id INTEGER NOT NULL,
            ipv4 TEXT NOT NULL,
            ipv6 TEXT NOT NULL,
            auth_key BLOB,
            PRIMARY KEY (dc_id));
        CREATE TABLE IF NOT EXISTS peer_info (
            peer_id INTEGER NOT NULL,
            hash INTEGER,
            subtype INTEGER,
            PRIMARY KEY (peer_id));
        CREATE TABLE IF NOT EXISTS update_state (
            pts INTEGER NOT NULL,
            qts INTEGER NOT NULL,
            date INTEGER NOT NULL,
            seq INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS channel_state (
            peer_id INTEGER NOT NULL,
            pts INTEGER NOT NULL,
            PRIMARY KEY (peer_id));
        PRAGMA user_version = 1;",
    )?;
    Ok(())
}

const fn ipv4(a: u8, b: u8, c: u8, d: u8) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), 443)
}

fn ipv6(parts: [u16; 8]) -> SocketAddrV6 {
    let [a, b, c, d, e, f, g, h] = parts;
    SocketAddrV6::new(Ipv6Addr::new(a, b, c, d, e, f, g, h), 443, 0, 0)
}

fn known_dc_option(dc_id: i32) -> Option<DcOption> {
    let option = match dc_id {
        1 => DcOption {
            id: 1,
            ipv4: ipv4(149, 154, 175, 53),
            ipv6: ipv6([0x2001, 0xb28, 0xf23d, 0xf001, 0, 0, 0, 0xa]),
            auth_key: None,
        },
        2 => DcOption {
            id: 2,
            ipv4: ipv4(149, 154, 167, 41),
            ipv6: ipv6([0x2001, 0x67c, 0x4e8, 0xf002, 0, 0, 0, 0xa]),
            auth_key: None,
        },
        3 => DcOption {
            id: 3,
            ipv4: ipv4(149, 154, 175, 100),
            ipv6: ipv6([0x2001, 0xb28, 0xf23d, 0xf003, 0, 0, 0, 0xa]),
            auth_key: None,
        },
        4 => DcOption {
            id: 4,
            ipv4: ipv4(149, 154, 167, 92),
            ipv6: ipv6([0x2001, 0x67c, 0x4e8, 0xf004, 0, 0, 0, 0xa]),
            auth_key: None,
        },
        5 => DcOption {
            id: 5,
            ipv4: ipv4(91, 108, 56, 104),
            ipv6: ipv6([0x2001, 0xb28, 0xf23f, 0xf005, 0, 0, 0, 0xa]),
            auth_key: None,
        },
        _ => return None,
    };
    Some(option)
}

fn subtype_for_peer(peer: &PeerInfo) -> Option<i64> {
    match peer {
        PeerInfo::User { bot, is_self, .. } => {
            let bot = bot.unwrap_or(false);
            let is_self = is_self.unwrap_or(false);
            if bot || is_self {
                Some((if bot { 2 } else { 0 }) | (if is_self { 1 } else { 0 }))
            } else {
                None
            }
        }
        PeerInfo::Chat { .. } => None,
        PeerInfo::Channel { kind, .. } => kind.map(|kind| match kind {
            ChannelKind::Broadcast => 8,
            ChannelKind::Megagroup => 4,
            ChannelKind::Gigagroup => 12,
            ChannelKind::Community => 16,
        }),
    }
}

fn channel_kind_from_subtype(subtype: Option<i64>) -> Option<ChannelKind> {
    let subtype = subtype?;
    if subtype & 16 != 0 {
        Some(ChannelKind::Community)
    } else if subtype & 12 == 12 {
        Some(ChannelKind::Gigagroup)
    } else if subtype & 8 != 0 {
        Some(ChannelKind::Broadcast)
    } else if subtype & 4 != 0 {
        Some(ChannelKind::Megagroup)
    } else {
        None
    }
}

impl Session for PersistentSession {
    type Error = std::convert::Infallible;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self
            .cache
            .lock()
            .map(|cache| cache.home_dc)
            .unwrap_or(DEFAULT_DC))
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        if let Ok(mut cache) = self.cache.lock() {
            cache.home_dc = dc_id;
        }
        Box::pin(async move {
            if let Ok(connection) = self.connection.lock() {
                let _ = connection.execute("DELETE FROM dc_home", []);
                let _ =
                    connection.execute("INSERT INTO dc_home (dc_id) VALUES (?1)", params![dc_id]);
            }
            Ok(())
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        if let Ok(cache) = self.cache.lock() {
            if let Some(option) = cache.dc_options.get(&dc_id) {
                return Ok(Some(option.clone()));
            }
        }
        Ok(known_dc_option(dc_id))
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        if let Ok(mut cache) = self.cache.lock() {
            cache.dc_options.insert(dc_option.id, dc_option.clone());
        }
        let option = dc_option.clone();
        Box::pin(async move {
            if let Ok(connection) = self.connection.lock() {
                let _ = connection.execute(
                    "INSERT OR REPLACE INTO dc_option (dc_id, ipv4, ipv6, auth_key) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        option.id,
                        option.ipv4.to_string(),
                        option.ipv6.to_string(),
                        option.auth_key.map(|key| key.to_vec()),
                    ],
                );
            }
            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move {
            let is_self = peer == PeerId::self_user();
            let row = {
                let Ok(cache) = self.cache.lock() else {
                    return Ok(None);
                };
                if is_self {
                    cache.self_peer_id.and_then(|id| {
                        cache
                            .peers
                            .get(&id)
                            .map(|&(hash, subtype)| (id, hash, subtype))
                    })
                } else {
                    let Some(peer_id) = peer.bot_api_dialog_id() else {
                        return Ok(None);
                    };
                    cache
                        .peers
                        .get(&peer_id)
                        .map(|&(hash, subtype)| (peer_id, hash, subtype))
                }
            };
            let Some((stored_id, hash, subtype)) = row else {
                return Ok(None);
            };
            let auth = hash.map(PeerAuth::from_hash);
            let info = match peer.kind() {
                PeerKind::User => PeerInfo::User {
                    id: if is_self {
                        stored_id
                    } else {
                        peer.bare_id().unwrap_or(stored_id)
                    },
                    auth,
                    bot: subtype.map(|subtype| subtype & 2 != 0),
                    is_self: subtype.map(|subtype| subtype & 1 != 0),
                },
                PeerKind::Chat => PeerInfo::Chat {
                    id: peer.bare_id().unwrap_or_default(),
                },
                PeerKind::Channel => PeerInfo::Channel {
                    id: peer.bare_id().unwrap_or_default(),
                    auth,
                    kind: channel_kind_from_subtype(subtype),
                },
            };
            Ok(Some(info))
        })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let Some(peer_id) = peer.id().bot_api_dialog_id() else {
                return Ok(());
            };
            let hash = peer.auth().map(|auth| auth.hash());
            let subtype = subtype_for_peer(&peer);
            let changed = {
                let Ok(mut cache) = self.cache.lock() else {
                    return Ok(());
                };
                if cache.peers.get(&peer_id) == Some(&(hash, subtype)) {
                    false
                } else {
                    if subtype.is_some_and(|s| s & 1 != 0) {
                        cache.self_peer_id = Some(peer_id);
                    }
                    cache.peers.insert(peer_id, (hash, subtype));
                    true
                }
            };
            if !changed {
                return Ok(());
            }
            if let Ok(connection) = self.connection.lock() {
                let _ = connection.execute(
                    "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                    params![peer_id, hash, subtype],
                );
            }
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move {
            let Ok(connection) = self.connection.lock() else {
                return Ok(UpdatesState::default());
            };
            let mut state = connection
                .query_row(
                    "SELECT pts, qts, date, seq FROM update_state LIMIT 1",
                    [],
                    |row| {
                        Ok(UpdatesState {
                            pts: row.get(0)?,
                            qts: row.get(1)?,
                            date: row.get(2)?,
                            seq: row.get(3)?,
                            channels: Vec::new(),
                        })
                    },
                )
                .optional()
                .ok()
                .flatten()
                .unwrap_or_default();
            if let Ok(mut statement) = connection.prepare("SELECT peer_id, pts FROM channel_state")
            {
                if let Ok(rows) = statement.query_map([], |row| {
                    Ok(ChannelState {
                        id: row.get(0)?,
                        pts: row.get(1)?,
                    })
                }) {
                    state.channels = rows.filter_map(Result::ok).collect();
                }
            }
            Ok(state)
        })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let Ok(mut connection) = self.connection.lock() else {
                return Ok(());
            };
            let Ok(transaction) = connection.transaction() else {
                return Ok(());
            };
            let result = match update {
                UpdateState::All(state) => {
                    let _ = transaction.execute("DELETE FROM update_state", []);
                    let _ = transaction.execute(
                        "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, ?2, ?3, ?4)",
                        params![state.pts, state.qts, state.date, state.seq],
                    );
                    // Keep channel states seeded by `iter_dialogs` that the
                    // update message box has not observed yet. Deleting them
                    // would lose catch-up checkpoints for every channel that
                    // has not produced a live update since startup.
                    for channel in state.channels {
                        let _ = transaction.execute(
                            "INSERT OR REPLACE INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                            params![channel.id, channel.pts],
                        );
                    }
                    Ok(())
                }
                UpdateState::Primary { pts, date, seq } => {
                    let exists: bool = transaction
                        .query_row("SELECT 1 FROM update_state LIMIT 1", [], |_| Ok(true))
                        .optional()
                        .unwrap_or(None)
                        .unwrap_or(false);
                    if exists {
                        transaction
                            .execute(
                                "UPDATE update_state SET pts = ?1, date = ?2, seq = ?3",
                                params![pts, date, seq],
                            )
                            .map(|_| ())
                    } else {
                        transaction
                            .execute(
                                "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, 0, ?2, ?3)",
                                params![pts, date, seq],
                            )
                            .map(|_| ())
                    }
                }
                UpdateState::Secondary { qts } => {
                    let exists: bool = transaction
                        .query_row("SELECT 1 FROM update_state LIMIT 1", [], |_| Ok(true))
                        .optional()
                        .unwrap_or(None)
                        .unwrap_or(false);
                    if exists {
                        transaction
                            .execute("UPDATE update_state SET qts = ?1", params![qts])
                            .map(|_| ())
                    } else {
                        transaction
                            .execute(
                                "INSERT INTO update_state (pts, qts, date, seq) VALUES (0, ?1, 0, 0)",
                                params![qts],
                            )
                            .map(|_| ())
                    }
                }
                UpdateState::Channel { id, pts } => transaction
                    .execute(
                        "INSERT OR REPLACE INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                        params![id, pts],
                    )
                    .map(|_| ()),
            };
            if result.is_ok() {
                let _ = transaction.commit();
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sync_all_preserves_channel_states_seeded_by_dialogs() {
        let dir = tempfile::tempdir().unwrap();
        let session = PersistentSession::open(&dir.path().join("session")).unwrap();
        session
            .set_update_state(UpdateState::Channel { id: 42, pts: 7 })
            .await
            .unwrap();
        session
            .set_update_state(UpdateState::All(UpdatesState {
                pts: 100,
                qts: 1,
                date: 5,
                seq: 2,
                channels: vec![ChannelState { id: 99, pts: 3 }],
            }))
            .await
            .unwrap();
        let state = session.updates_state().await.unwrap();
        assert_eq!(state.pts, 100);
        assert!(state.channels.contains(&ChannelState { id: 42, pts: 7 }));
        assert!(state.channels.contains(&ChannelState { id: 99, pts: 3 }));
    }

    #[tokio::test]
    async fn cache_peer_is_in_memory_and_skips_unchanged_sqlite_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session");
        let session = PersistentSession::open(&path).unwrap();
        let peer = PeerInfo::User {
            id: 777,
            auth: Some(PeerAuth::from_hash(12345)),
            bot: Some(false),
            is_self: Some(true),
        };
        session.cache_peer(peer.clone()).await.unwrap();
        let before: i64 = session
            .connection
            .lock()
            .unwrap()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        // Caching identical peer again must not touch SQLite.
        session.cache_peer(peer.clone()).await.unwrap();
        let after: i64 = session
            .connection
            .lock()
            .unwrap()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        assert_eq!(before, after);

        // Reopening loads peer_info into memory and serves both by id and self_user.
        drop(session);
        let reopened = PersistentSession::open(&path).unwrap();
        assert_eq!(
            reopened.peer(PeerId::self_user()).await.unwrap(),
            Some(peer.clone())
        );
        assert_eq!(
            reopened.peer(PeerId::user(777).unwrap()).await.unwrap(),
            Some(peer)
        );
    }
}
