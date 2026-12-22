//! Drafts repository.

use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRecord {
    pub peer_id: i64,
    pub text: String,
    pub reply_to_message_id: Option<i64>,
    pub entities_json: String,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn upsert_draft(conn: &Connection, draft: &DraftRecord) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO drafts (peer_id, text, reply_to_message_id, entities_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(peer_id) DO UPDATE SET
            text = excluded.text,
            reply_to_message_id = excluded.reply_to_message_id,
            entities_json = excluded.entities_json,
            updated_at = excluded.updated_at",
        params![
            draft.peer_id,
            draft.text,
            draft.reply_to_message_id,
            draft.entities_json,
            now_unix()
        ],
    )?;
    Ok(())
}

pub fn get_draft(conn: &Connection, peer_id: i64) -> StoreResult<Option<DraftRecord>> {
    conn.query_row(
        "SELECT peer_id, text, reply_to_message_id, entities_json
         FROM drafts WHERE peer_id = ?1",
        params![peer_id],
        |row| {
            Ok(DraftRecord {
                peer_id: row.get(0)?,
                text: row.get(1)?,
                reply_to_message_id: row.get(2)?,
                entities_json: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn delete_draft(conn: &Connection, peer_id: i64) -> StoreResult<bool> {
    Ok(conn.execute("DELETE FROM drafts WHERE peer_id = ?1", params![peer_id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn test_draft_upsert_get_delete() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let draft = DraftRecord {
            peer_id: 7,
            text: "hello".into(),
            reply_to_message_id: Some(3),
            entities_json: "[]".into(),
        };
        upsert_draft(conn, &draft).unwrap();
        assert_eq!(get_draft(conn, 7).unwrap().unwrap(), draft);

        let edited = DraftRecord {
            text: "edited".into(),
            ..draft
        };
        upsert_draft(conn, &edited).unwrap();
        assert_eq!(get_draft(conn, 7).unwrap().unwrap().text, "edited");
        assert!(delete_draft(conn, 7).unwrap());
        assert!(get_draft(conn, 7).unwrap().is_none());
    }
}
