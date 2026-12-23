//! Messages repository: upsert, edit, delete, dedupe, pagination, search sync.

use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;
use crate::search;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    pub peer_id: i64,
    pub message_id: i64,
    pub sender_id: Option<i64>,
    pub date: i64,
    pub edited_at: Option<i64>,
    pub text: String,
    pub service: Option<String>,
    pub grouped_id: Option<i64>,
    pub entities_json: String,
    pub media_json: Option<String>,
    pub reply_to_message_id: Option<i64>,
    pub forward_json: Option<String>,
    pub dedupe_key: Option<String>,
    pub outbound: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRecord {
    pub peer_id: i64,
    pub message_id: i64,
    pub sender_id: Option<i64>,
    pub date: i64,
    pub edited_at: Option<i64>,
    pub text: String,
    pub service: Option<String>,
    pub grouped_id: Option<i64>,
    pub entities_json: String,
    pub media_json: Option<String>,
    pub reply_to_message_id: Option<i64>,
    pub forward_json: Option<String>,
    pub dedupe_key: Option<String>,
    pub outbound: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageDirection {
    Older,
    Newer,
}

/// Insert or update a message. Upsert dedupes on `(peer_id, message_id)` and,
/// when present, on the unique `dedupe_key`.
pub fn upsert_message(conn: &Connection, message: &NewMessage) -> StoreResult<()> {
    let now = now_unix();
    let search_text = message.text.to_ascii_lowercase();
    let existing: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT rowid, search_text, deleted FROM messages WHERE peer_id = ?1 AND message_id = ?2",
            params![message.peer_id, message.message_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    conn.execute(
        "INSERT INTO messages
            (peer_id, message_id, sender_id, date, edited_at, text, search_text,
             entities_json, media_json, reply_to_message_id, forward_json,
             dedupe_key, outbound, service, grouped_id, deleted, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, ?16)
         ON CONFLICT(peer_id, message_id) DO UPDATE SET
            sender_id = excluded.sender_id,
            date = excluded.date,
            edited_at = excluded.edited_at,
            text = excluded.text,
            search_text = excluded.search_text,
            entities_json = excluded.entities_json,
            media_json = excluded.media_json,
            reply_to_message_id = excluded.reply_to_message_id,
            forward_json = excluded.forward_json,
            dedupe_key = excluded.dedupe_key,
            outbound = excluded.outbound,
            service = excluded.service,
            grouped_id = excluded.grouped_id,
            deleted = 0,
            updated_at = excluded.updated_at",
        params![
            message.peer_id,
            message.message_id,
            message.sender_id,
            message.date,
            message.edited_at,
            message.text,
            search_text,
            message.entities_json,
            message.media_json,
            message.reply_to_message_id,
            message.forward_json,
            message.dedupe_key,
            if message.outbound { 1i64 } else { 0i64 },
            message.service.as_deref(),
            message.grouped_id,
            now
        ],
    )?;
    let needs_fts_update = match &existing {
        Some((_, prev_text, prev_deleted)) => *prev_deleted != 0 || *prev_text != search_text,
        None => true,
    };
    if needs_fts_update {
        let rowid = existing
            .map(|(id, _, _)| id)
            .unwrap_or_else(|| conn.last_insert_rowid());
        search::index_message_by_rowid(
            conn,
            rowid,
            message.peer_id,
            message.message_id,
            &search_text,
            false,
        )?;
    }
    Ok(())
}

/// Edit an existing message's text/entities/media, updating `edited_at`.
pub fn edit_message(
    conn: &Connection,
    peer_id: i64,
    message_id: i64,
    text: &str,
    entities_json: &str,
    media_json: Option<&str>,
    edited_at: i64,
) -> StoreResult<bool> {
    let search_text = text.to_ascii_lowercase();
    let changed = conn.execute(
        "UPDATE messages
         SET text = ?1, search_text = ?2, entities_json = ?3, media_json = ?4,
             edited_at = ?5, updated_at = ?6
         WHERE peer_id = ?7 AND message_id = ?8",
        params![
            text,
            search_text,
            entities_json,
            media_json,
            edited_at,
            now_unix(),
            peer_id,
            message_id
        ],
    )?;
    if changed > 0 {
        search::index_message(conn, peer_id, message_id, &search_text, false)?;
    }
    Ok(changed > 0)
}

/// Soft-delete a message and remove it from the search index.
pub fn delete_message(conn: &Connection, peer_id: i64, message_id: i64) -> StoreResult<bool> {
    let changed = conn.execute(
        "UPDATE messages SET deleted = 1, updated_at = ?1
         WHERE peer_id = ?2 AND message_id = ?3",
        params![now_unix(), peer_id, message_id],
    )?;
    if changed > 0 {
        search::index_message(conn, peer_id, message_id, "", true)?;
    }
    Ok(changed > 0)
}

pub fn get_message(
    conn: &Connection,
    peer_id: i64,
    message_id: i64,
) -> StoreResult<Option<MessageRecord>> {
    conn.query_row(
        "SELECT peer_id, message_id, sender_id, date, edited_at, text, entities_json,
                media_json, reply_to_message_id, forward_json, dedupe_key, outbound, deleted,
                service, grouped_id
         FROM messages WHERE peer_id = ?1 AND message_id = ?2",
        params![peer_id, message_id],
        map_message,
    )
    .optional()
    .map_err(Into::into)
}

/// Keyset pagination around a message id. `Older` returns messages with
/// `message_id < anchor` newest-first; `Newer` returns `message_id > anchor`
/// oldest-first. Pass `anchor = None` for the newest page.
pub fn page_messages(
    conn: &Connection,
    peer_id: i64,
    anchor: Option<i64>,
    direction: PageDirection,
    limit: usize,
) -> StoreResult<Vec<MessageRecord>> {
    let limit = limit as i64;
    match direction {
        PageDirection::Older => {
            let anchor = anchor.unwrap_or(i64::MAX);
            let mut stmt = conn.prepare(
                "SELECT peer_id, message_id, sender_id, date, edited_at, text, entities_json,
                        media_json, reply_to_message_id, forward_json, dedupe_key, outbound, deleted,
                        service, grouped_id
                 FROM messages
                 WHERE peer_id = ?1 AND deleted = 0 AND message_id < ?2
                 ORDER BY message_id DESC LIMIT ?3",
            )?;
            collect_messages(&mut stmt, params![peer_id, anchor, limit])
        }
        PageDirection::Newer => {
            let anchor = anchor.unwrap_or(-1);
            let mut stmt = conn.prepare(
                "SELECT peer_id, message_id, sender_id, date, edited_at, text, entities_json,
                        media_json, reply_to_message_id, forward_json, dedupe_key, outbound, deleted,
                        service, grouped_id
                 FROM messages
                 WHERE peer_id = ?1 AND deleted = 0 AND message_id > ?2
                 ORDER BY message_id ASC LIMIT ?3",
            )?;
            collect_messages(&mut stmt, params![peer_id, anchor, limit])
        }
    }
}

fn collect_messages(
    stmt: &mut rusqlite::Statement<'_>,
    params: impl rusqlite::Params,
) -> StoreResult<Vec<MessageRecord>> {
    let rows = stmt.query_map(params, map_message)?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

fn map_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    Ok(MessageRecord {
        peer_id: row.get(0)?,
        message_id: row.get(1)?,
        sender_id: row.get(2)?,
        date: row.get(3)?,
        edited_at: row.get(4)?,
        text: row.get(5)?,
        entities_json: row.get(6)?,
        media_json: row.get(7)?,
        reply_to_message_id: row.get(8)?,
        forward_json: row.get(9)?,
        dedupe_key: row.get(10)?,
        outbound: row.get::<_, i64>(11)? != 0,
        deleted: row.get::<_, i64>(12)? != 0,
        service: row.get(13)?,
        grouped_id: row.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn msg(id: i64, text: &str) -> NewMessage {
        NewMessage {
            peer_id: 10,
            message_id: id,
            sender_id: Some(1),
            date: id * 100,
            edited_at: None,
            text: text.into(),
            service: None,
            grouped_id: None,
            entities_json: r#"[{"type":"bold"}]"#.into(),
            media_json: Some(r#"{"kind":"photo"}"#.into()),
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        }
    }

    #[test]
    fn test_upsert_edit_delete_and_dedupe() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let mut first = msg(1, "original");
        first.dedupe_key = Some("peer10:remote5".into());
        upsert_message(conn, &first).unwrap();
        // Same dedupe key on a different local id must fail (unique index).
        let mut conflict = msg(2, "dup");
        conflict.dedupe_key = Some("peer10:remote5".into());
        assert!(upsert_message(conn, &conflict).is_err());

        // Re-upsert same key updates instead of failing.
        upsert_message(conn, &first).unwrap();
        assert!(edit_message(conn, 10, 1, "edited", "[]", None, 555).unwrap());
        let record = get_message(conn, 10, 1).unwrap().unwrap();
        assert_eq!(record.text, "edited");
        assert_eq!(record.edited_at, Some(555));
        assert_eq!(record.entities_json, "[]");

        assert!(delete_message(conn, 10, 1).unwrap());
        assert!(get_message(conn, 10, 1).unwrap().unwrap().deleted);
        assert!(page_messages(conn, 10, None, PageDirection::Older, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn test_pagination_older_and_newer() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        for id in 1..=10 {
            upsert_message(conn, &msg(id, &format!("m{id}"))).unwrap();
        }
        let older: Vec<i64> = page_messages(conn, 10, None, PageDirection::Older, 3)
            .unwrap()
            .into_iter()
            .map(|m| m.message_id)
            .collect();
        assert_eq!(older, vec![10, 9, 8]);

        let next: Vec<i64> = page_messages(conn, 10, Some(8), PageDirection::Older, 3)
            .unwrap()
            .into_iter()
            .map(|m| m.message_id)
            .collect();
        assert_eq!(next, vec![7, 6, 5]);

        let newer: Vec<i64> = page_messages(conn, 10, Some(5), PageDirection::Newer, 2)
            .unwrap()
            .into_iter()
            .map(|m| m.message_id)
            .collect();
        assert_eq!(newer, vec![6, 7]);
    }

    #[test]
    fn test_service_message_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let mut service = msg(1, "");
        service.service = Some("Alice joined the group via invite link".into());
        service.grouped_id = Some(77);
        upsert_message(conn, &service).unwrap();
        let record = get_message(conn, 10, 1).unwrap().unwrap();
        assert_eq!(
            record.service.as_deref(),
            Some("Alice joined the group via invite link")
        );
        assert_eq!(record.grouped_id, Some(77));
        let page = page_messages(conn, 10, None, PageDirection::Older, 10).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(
            page[0].service.as_deref(),
            Some("Alice joined the group via invite link")
        );
        assert_eq!(page[0].grouped_id, Some(77));
    }
}
