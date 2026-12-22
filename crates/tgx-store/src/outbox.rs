//! Durable offline outbox for optimistic text sends.

use rusqlite::{params, Connection};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRecord {
    pub local_id: String,
    pub peer_id: i64,
    pub text: String,
    pub reply_to_message_id: Option<i64>,
    pub state: String,
    pub attempts: u32,
    pub error: Option<String>,
    pub created_at: i64,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn upsert_outbox(conn: &Connection, record: &OutboxRecord) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO outbox
            (local_id, peer_id, text, reply_to_message_id, state, attempts, error,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(local_id) DO UPDATE SET
            peer_id = excluded.peer_id,
            text = excluded.text,
            reply_to_message_id = excluded.reply_to_message_id,
            state = excluded.state,
            attempts = excluded.attempts,
            error = excluded.error,
            updated_at = excluded.updated_at",
        params![
            record.local_id,
            record.peer_id,
            record.text,
            record.reply_to_message_id,
            record.state,
            record.attempts,
            record.error,
            record.created_at,
            now_unix()
        ],
    )?;
    Ok(())
}

pub fn list_outbox(conn: &Connection) -> StoreResult<Vec<OutboxRecord>> {
    let mut stmt = conn.prepare(
        "SELECT local_id, peer_id, text, reply_to_message_id, state, attempts, error,
                created_at
         FROM outbox
         ORDER BY created_at ASC, local_id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(OutboxRecord {
            local_id: row.get(0)?,
            peer_id: row.get(1)?,
            text: row.get(2)?,
            reply_to_message_id: row.get(3)?,
            state: row.get(4)?,
            attempts: row.get::<_, i64>(5)?.max(0) as u32,
            error: row.get(6)?,
            created_at: row.get(7)?,
        })
    })?;
    let mut records = Vec::new();
    for row in rows {
        records.push(row?);
    }
    Ok(records)
}

pub fn delete_outbox(conn: &Connection, local_id: &str) -> StoreResult<bool> {
    Ok(conn.execute("DELETE FROM outbox WHERE local_id = ?1", params![local_id])? > 0)
}

pub fn clear_outbox(conn: &Connection) -> StoreResult<usize> {
    Ok(conn.execute("DELETE FROM outbox", [])?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn outbox_roundtrip_and_clear() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let record = OutboxRecord {
            local_id: "outbox-1".into(),
            peer_id: 10,
            text: "hello".into(),
            reply_to_message_id: Some(2),
            state: "pending".into(),
            attempts: 0,
            error: None,
            created_at: 100,
        };
        upsert_outbox(conn, &record).unwrap();
        assert_eq!(list_outbox(conn).unwrap(), vec![record.clone()]);
        let failed = OutboxRecord {
            state: "failed".into(),
            attempts: 1,
            error: Some("offline".into()),
            ..record
        };
        upsert_outbox(conn, &failed).unwrap();
        assert_eq!(list_outbox(conn).unwrap(), vec![failed]);
        assert!(delete_outbox(conn, "outbox-1").unwrap());
        assert!(list_outbox(conn).unwrap().is_empty());
        upsert_outbox(
            conn,
            &OutboxRecord {
                local_id: "outbox-2".into(),
                peer_id: 10,
                text: "again".into(),
                reply_to_message_id: None,
                state: "failed".into(),
                attempts: 1,
                error: Some("offline".into()),
                created_at: 101,
            },
        )
        .unwrap();
        assert_eq!(clear_outbox(conn).unwrap(), 1);
    }
}
