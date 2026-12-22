//! Peers, dialogs, and folders repositories.

use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRecord {
    pub peer_id: i64,
    pub kind: String,
    pub access_hash: Option<i64>,
    pub username: Option<String>,
    pub title: Option<String>,
    pub phone: Option<String>,
}

pub fn upsert_peer(conn: &Connection, peer: &PeerRecord) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO peers (peer_id, kind, access_hash, username, title, phone, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(peer_id) DO UPDATE SET
            kind = excluded.kind,
            access_hash = excluded.access_hash,
            username = excluded.username,
            title = excluded.title,
            phone = excluded.phone,
            updated_at = excluded.updated_at",
        params![
            peer.peer_id,
            peer.kind,
            peer.access_hash,
            peer.username,
            peer.title,
            peer.phone,
            now_unix()
        ],
    )?;
    Ok(())
}

pub fn get_peer(conn: &Connection, peer_id: i64) -> StoreResult<Option<PeerRecord>> {
    conn.query_row(
        "SELECT peer_id, kind, access_hash, username, title, phone
         FROM peers WHERE peer_id = ?1",
        params![peer_id],
        |row| {
            Ok(PeerRecord {
                peer_id: row.get(0)?,
                kind: row.get(1)?,
                access_hash: row.get(2)?,
                username: row.get(3)?,
                title: row.get(4)?,
                phone: row.get(5)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn list_peers(conn: &Connection) -> StoreResult<Vec<PeerRecord>> {
    let mut stmt = conn.prepare(
        "SELECT peer_id, kind, access_hash, username, title, phone
         FROM peers ORDER BY peer_id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(PeerRecord {
            peer_id: row.get(0)?,
            kind: row.get(1)?,
            access_hash: row.get(2)?,
            username: row.get(3)?,
            title: row.get(4)?,
            phone: row.get(5)?,
        })
    })?;
    let mut peers = Vec::new();
    for row in rows {
        peers.push(row?);
    }
    Ok(peers)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogRecord {
    pub peer_id: i64,
    pub folder_id: i64,
    pub pinned: bool,
    pub order_key: i64,
    pub unread_count: i64,
    pub unread_mention_count: i64,
    pub unread_reactions_count: i64,
    pub last_message_id: Option<i64>,
    pub last_message_preview: Option<String>,
}

pub fn upsert_dialog(conn: &Connection, dialog: &DialogRecord) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO dialogs
            (peer_id, folder_id, pinned, order_key, unread_count, unread_mention_count,
             unread_reactions_count, last_message_id, last_message_preview, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(peer_id) DO UPDATE SET
            folder_id = excluded.folder_id,
            pinned = excluded.pinned,
            order_key = excluded.order_key,
            unread_count = excluded.unread_count,
            unread_mention_count = excluded.unread_mention_count,
            unread_reactions_count = excluded.unread_reactions_count,
            last_message_id = excluded.last_message_id,
            last_message_preview = excluded.last_message_preview,
            updated_at = excluded.updated_at",
        params![
            dialog.peer_id,
            dialog.folder_id,
            i64::from(dialog.pinned),
            dialog.order_key,
            dialog.unread_count,
            dialog.unread_mention_count,
            dialog.unread_reactions_count,
            dialog.last_message_id,
            dialog.last_message_preview,
            now_unix()
        ],
    )?;
    Ok(())
}

pub fn delete_dialog(conn: &Connection, peer_id: i64) -> StoreResult<bool> {
    Ok(conn.execute("DELETE FROM dialogs WHERE peer_id = ?1", params![peer_id])? > 0)
}

/// Chat list ordered by pinned, then explicit order key, then recency.
pub fn list_dialogs(conn: &Connection, folder_id: Option<i64>) -> StoreResult<Vec<DialogRecord>> {
    let sql = "SELECT peer_id, folder_id, pinned, order_key, unread_count,
                      unread_mention_count, unread_reactions_count,
                      last_message_id, last_message_preview
               FROM dialogs
               WHERE (?1 IS NULL OR folder_id = ?1)
               ORDER BY pinned DESC, order_key ASC, updated_at DESC, peer_id ASC";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![folder_id], |row| {
        Ok(DialogRecord {
            peer_id: row.get(0)?,
            folder_id: row.get(1)?,
            pinned: row.get::<_, i64>(2)? != 0,
            order_key: row.get(3)?,
            unread_count: row.get(4)?,
            unread_mention_count: row.get(5)?,
            unread_reactions_count: row.get(6)?,
            last_message_id: row.get(7)?,
            last_message_preview: row.get(8)?,
        })
    })?;
    let mut dialogs = Vec::new();
    for row in rows {
        dialogs.push(row?);
    }
    Ok(dialogs)
}

/// Dialogs with unread messages, highest unread first.
pub fn list_unread_dialogs(conn: &Connection) -> StoreResult<Vec<DialogRecord>> {
    let mut stmt = conn.prepare(
        "SELECT peer_id, folder_id, pinned, order_key, unread_count,
                unread_mention_count, unread_reactions_count,
                last_message_id, last_message_preview
         FROM dialogs
         WHERE unread_count > 0
         ORDER BY unread_count DESC, updated_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(DialogRecord {
            peer_id: row.get(0)?,
            folder_id: row.get(1)?,
            pinned: row.get::<_, i64>(2)? != 0,
            order_key: row.get(3)?,
            unread_count: row.get(4)?,
            unread_mention_count: row.get(5)?,
            unread_reactions_count: row.get(6)?,
            last_message_id: row.get(7)?,
            last_message_preview: row.get(8)?,
        })
    })?;
    let mut dialogs = Vec::new();
    for row in rows {
        dialogs.push(row?);
    }
    Ok(dialogs)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRecord {
    pub folder_id: i64,
    pub title: String,
    pub kind: String,
    pub sort_order: i64,
    pub rules_json: String,
}

pub fn upsert_folder(conn: &Connection, folder: &FolderRecord) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO folders (folder_id, title, kind, sort_order, rules_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(folder_id) DO UPDATE SET
            title = excluded.title,
            kind = excluded.kind,
            sort_order = excluded.sort_order,
            rules_json = excluded.rules_json,
            updated_at = excluded.updated_at",
        params![
            folder.folder_id,
            folder.title,
            folder.kind,
            folder.sort_order,
            folder.rules_json,
            now_unix()
        ],
    )?;
    Ok(())
}

pub fn list_folders(conn: &Connection) -> StoreResult<Vec<FolderRecord>> {
    let mut stmt = conn.prepare(
        "SELECT folder_id, title, kind, sort_order, rules_json
         FROM folders ORDER BY sort_order ASC, folder_id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(FolderRecord {
            folder_id: row.get(0)?,
            title: row.get(1)?,
            kind: row.get(2)?,
            sort_order: row.get(3)?,
            rules_json: row.get(4)?,
        })
    })?;
    let mut folders = Vec::new();
    for row in rows {
        folders.push(row?);
    }
    Ok(folders)
}

pub fn delete_folder(conn: &Connection, folder_id: i64) -> StoreResult<bool> {
    Ok(conn.execute(
        "DELETE FROM folders WHERE folder_id = ?1",
        params![folder_id],
    )? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn peer(id: i64) -> PeerRecord {
        PeerRecord {
            peer_id: id,
            kind: "user".into(),
            access_hash: Some(7),
            username: Some(format!("user{id}")),
            title: None,
            phone: None,
        }
    }

    fn dialog(id: i64, folder: i64, pinned: bool, order: i64, unread: i64) -> DialogRecord {
        DialogRecord {
            peer_id: id,
            folder_id: folder,
            pinned,
            order_key: order,
            unread_count: unread,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(id * 10),
            last_message_preview: Some("hi".into()),
        }
    }

    #[test]
    fn test_peer_and_dialog_ordering() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        upsert_peer(conn, &peer(1)).unwrap();
        upsert_peer(conn, &peer(2)).unwrap();
        upsert_peer(conn, &peer(3)).unwrap();
        upsert_dialog(conn, &dialog(1, 0, false, 5, 0)).unwrap();
        upsert_dialog(conn, &dialog(2, 0, true, 9, 2)).unwrap();
        upsert_dialog(conn, &dialog(3, 0, false, 1, 4)).unwrap();

        let ordered: Vec<i64> = list_dialogs(conn, Some(0))
            .unwrap()
            .into_iter()
            .map(|d| d.peer_id)
            .collect();
        assert_eq!(ordered, vec![2, 3, 1]);

        let unread: Vec<i64> = list_unread_dialogs(conn)
            .unwrap()
            .into_iter()
            .map(|d| d.peer_id)
            .collect();
        assert_eq!(unread, vec![3, 2]);
        assert_eq!(
            get_peer(conn, 1).unwrap().unwrap().username.as_deref(),
            Some("user1")
        );
        assert!(delete_dialog(conn, 1).unwrap());
    }

    #[test]
    fn test_folders_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        upsert_folder(
            conn,
            &FolderRecord {
                folder_id: 2,
                title: "Work".into(),
                kind: "custom".into(),
                sort_order: 1,
                rules_json: "[]".into(),
            },
        )
        .unwrap();
        upsert_folder(
            conn,
            &FolderRecord {
                folder_id: 1,
                title: "All".into(),
                kind: "system".into(),
                sort_order: 0,
                rules_json: "[]".into(),
            },
        )
        .unwrap();
        let ids: Vec<i64> = list_folders(conn)
            .unwrap()
            .into_iter()
            .map(|f| f.folder_id)
            .collect();
        assert_eq!(ids, vec![1, 2]);
        assert!(delete_folder(conn, 1).unwrap());
        assert!(!delete_folder(conn, 1).unwrap());
    }
}
