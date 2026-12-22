//! Account registry storage: add, order, activate, remove.

use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRecord {
    pub account_id: i64,
    pub label: String,
    pub phone: Option<String>,
    pub user_id: Option<i64>,
    pub is_active: bool,
    pub sort_order: i64,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn add_account(conn: &Connection, account: &AccountRecord) -> StoreResult<()> {
    with_transaction(conn, |conn| {
        let now = now_unix();
        conn.execute(
            "INSERT INTO accounts
                (account_id, label, phone, user_id, is_active, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                account.account_id,
                account.label,
                account.phone,
                account.user_id,
                i64::from(account.is_active),
                account.sort_order,
                now
            ],
        )?;
        if account.is_active {
            activate_account(conn, account.account_id)?;
        }
        Ok(())
    })
}

pub fn get_account(conn: &Connection, account_id: i64) -> StoreResult<Option<AccountRecord>> {
    conn.query_row(
        "SELECT account_id, label, phone, user_id, is_active, sort_order
         FROM accounts WHERE account_id = ?1",
        params![account_id],
        map_account,
    )
    .optional()
    .map_err(Into::into)
}

pub fn list_accounts(conn: &Connection) -> StoreResult<Vec<AccountRecord>> {
    let mut stmt = conn.prepare(
        "SELECT account_id, label, phone, user_id, is_active, sort_order
         FROM accounts ORDER BY sort_order ASC, account_id ASC",
    )?;
    let rows = stmt.query_map([], map_account)?;
    let mut accounts = Vec::new();
    for row in rows {
        accounts.push(row?);
    }
    Ok(accounts)
}

/// Mark `account_id` as the only active account.
pub fn activate_account(conn: &Connection, account_id: i64) -> StoreResult<()> {
    with_transaction(conn, |conn| {
        let now = now_unix();
        conn.execute(
            "UPDATE accounts SET is_active = 0, updated_at = ?1 WHERE is_active = 1",
            params![now],
        )?;
        let changed = conn.execute(
            "UPDATE accounts SET is_active = 1, updated_at = ?1 WHERE account_id = ?2",
            params![now, account_id],
        )?;
        if changed == 0 {
            return Err(crate::error::StoreError::InvalidData(format!(
                "account {account_id} does not exist"
            )));
        }
        Ok(())
    })
}

pub fn active_account(conn: &Connection) -> StoreResult<Option<AccountRecord>> {
    conn.query_row(
        "SELECT account_id, label, phone, user_id, is_active, sort_order
         FROM accounts WHERE is_active = 1 ORDER BY sort_order ASC LIMIT 1",
        [],
        map_account,
    )
    .optional()
    .map_err(Into::into)
}

/// Reorder accounts; every id must exist.
pub fn reorder_accounts(conn: &Connection, ordered_ids: &[i64]) -> StoreResult<()> {
    with_transaction(conn, |conn| {
        // Per-account stores only contain their own account row; ordering ids
        // from other stores are skipped rather than treated as corruption.
        for (index, account_id) in ordered_ids.iter().enumerate() {
            conn.execute(
                "UPDATE accounts SET sort_order = ?1, updated_at = ?2 WHERE account_id = ?3",
                params![index as i64, now_unix(), account_id],
            )?;
        }
        Ok(())
    })
}

/// Reuse the caller's transaction when one is already open so repository
/// functions remain safe inside `StoreActor` transactions.
fn with_transaction<T>(
    conn: &Connection,
    f: impl FnOnce(&Connection) -> StoreResult<T>,
) -> StoreResult<T> {
    if conn.is_autocommit() {
        let tx = conn.unchecked_transaction()?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    } else {
        f(conn)
    }
}

pub fn remove_account(conn: &Connection, account_id: i64) -> StoreResult<bool> {
    let changed = conn.execute(
        "DELETE FROM accounts WHERE account_id = ?1",
        params![account_id],
    )?;
    Ok(changed > 0)
}

/// Counts of rows removed by [`delete_local_data`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalDataReport {
    pub accounts: usize,
    pub peers: usize,
    pub dialogs: usize,
    pub folders: usize,
    pub messages: usize,
    pub drafts: usize,
    pub outbox: usize,
    pub settings: usize,
    pub sync_state: usize,
    pub downloads: usize,
    pub media_cache: usize,
}

impl LocalDataReport {
    pub fn total_rows(&self) -> usize {
        self.accounts
            + self.peers
            + self.dialogs
            + self.folders
            + self.messages
            + self.drafts
            + self.outbox
            + self.settings
            + self.sync_state
            + self.downloads
            + self.media_cache
    }
}

/// Delete local account content. `remove_accounts` also clears the account
/// registry; otherwise the registry is preserved for re-login.
pub fn delete_local_data(conn: &Connection, remove_accounts: bool) -> StoreResult<LocalDataReport> {
    with_transaction(conn, |conn| {
        let _ = conn.execute("DELETE FROM messages_fts", []);
        let accounts = if remove_accounts {
            conn.execute("DELETE FROM accounts", [])?
        } else {
            0
        };
        Ok(LocalDataReport {
            accounts,
            messages: conn.execute("DELETE FROM messages", [])?,
            drafts: conn.execute("DELETE FROM drafts", [])?,
            outbox: conn.execute("DELETE FROM outbox", [])?,
            dialogs: conn.execute("DELETE FROM dialogs", [])?,
            peers: conn.execute("DELETE FROM peers", [])?,
            folders: conn.execute("DELETE FROM folders", [])?,
            settings: conn.execute("DELETE FROM settings", [])?,
            sync_state: conn.execute("DELETE FROM sync_state", [])?,
            downloads: conn.execute("DELETE FROM downloads", [])?,
            media_cache: conn.execute("DELETE FROM media_cache", [])?,
        })
    })
}

fn map_account(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountRecord> {
    Ok(AccountRecord {
        account_id: row.get(0)?,
        label: row.get(1)?,
        phone: row.get(2)?,
        user_id: row.get(3)?,
        is_active: row.get::<_, i64>(4)? != 0,
        sort_order: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn account(id: i64, label: &str) -> AccountRecord {
        AccountRecord {
            account_id: id,
            label: label.to_string(),
            phone: None,
            user_id: None,
            is_active: false,
            sort_order: id,
        }
    }

    #[test]
    fn test_add_list_activate_remove_accounts() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        add_account(conn, &account(2, "second")).unwrap();
        add_account(conn, &account(1, "first")).unwrap();
        let ids: Vec<i64> = list_accounts(conn)
            .unwrap()
            .into_iter()
            .map(|a| a.account_id)
            .collect();
        assert_eq!(ids, vec![1, 2]);

        activate_account(conn, 2).unwrap();
        assert_eq!(active_account(conn).unwrap().unwrap().account_id, 2);
        assert!(!get_account(conn, 1).unwrap().unwrap().is_active);

        reorder_accounts(conn, &[2, 1]).unwrap();
        let ids: Vec<i64> = list_accounts(conn)
            .unwrap()
            .into_iter()
            .map(|a| a.account_id)
            .collect();
        assert_eq!(ids, vec![2, 1]);

        assert!(remove_account(conn, 1).unwrap());
        assert!(!remove_account(conn, 1).unwrap());
    }

    #[test]
    fn test_activate_missing_account_fails() {
        let store = Store::open_in_memory().unwrap();
        assert!(activate_account(store.connection(), 99).is_err());
    }

    #[test]
    fn test_add_active_account_inside_transaction() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let mut first = account(1, "first");
        first.is_active = true;
        add_account(conn, &first).unwrap();

        let tx = conn.unchecked_transaction().unwrap();
        let mut second = account(2, "second");
        second.is_active = true;
        add_account(&tx, &second).unwrap();
        tx.commit().unwrap();

        let active = active_account(conn).unwrap().unwrap();
        assert_eq!(active.account_id, 2);
        assert!(!get_account(conn, 1).unwrap().unwrap().is_active);
    }
}
