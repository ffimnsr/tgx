use std::collections::HashMap;
use std::path::PathBuf;

use tgx_core::api::{ApiError, Command};
use tgx_core::model::AccountId;
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::StoreHandle;

use crate::actor::{spawn_runtime, RuntimeConfig};
use crate::backend::RuntimeBackend;
use crate::channel::RuntimeHandle;

pub const DEFAULT_MAX_ACCOUNTS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountEntryInfo {
    pub account_id: AccountId,
    pub label: String,
    pub active: bool,
    pub session_path: PathBuf,
}

struct AccountEntry {
    runtime: RuntimeHandle,
    store: StoreHandle,
    info: AccountEntryInfo,
}

/// Owns per-account runtimes and stores, enforcing the local account limit and
/// keeping session/store/event isolation across switches.
pub struct AccountManager {
    max_accounts: usize,
    entries: HashMap<AccountId, AccountEntry>,
    active: Option<AccountId>,
}

impl AccountManager {
    pub fn new(max_accounts: usize) -> Self {
        Self {
            max_accounts: max_accounts.max(1),
            entries: HashMap::new(),
            active: None,
        }
    }

    pub fn active_account(&self) -> Option<&AccountId> {
        self.active.as_ref()
    }

    pub fn account_count(&self) -> usize {
        self.entries.len()
    }

    pub fn list_accounts(&self) -> Vec<AccountEntryInfo> {
        let mut accounts: Vec<AccountEntryInfo> = self
            .entries
            .values()
            .map(|entry| entry.info.clone())
            .collect();
        accounts.sort_by(|a, b| a.account_id.cmp(&b.account_id));
        accounts
    }

    pub fn runtime(&self, account_id: &AccountId) -> Option<RuntimeHandle> {
        self.entries
            .get(account_id)
            .map(|entry| entry.runtime.clone())
    }

    pub fn store(&self, account_id: &AccountId) -> Option<StoreHandle> {
        self.entries
            .get(account_id)
            .map(|entry| entry.store.clone())
    }

    pub fn session_path(&self, account_id: &AccountId) -> Option<PathBuf> {
        self.entries
            .get(account_id)
            .map(|entry| entry.info.session_path.clone())
    }

    pub async fn add_account<B: RuntimeBackend>(
        &mut self,
        record: AccountRecord,
        backend: B,
        store: StoreHandle,
        session_path: PathBuf,
        config: RuntimeConfig,
    ) -> Result<AccountId, ApiError> {
        let account_id = AccountId(record.account_id.to_string());
        if self.entries.contains_key(&account_id) {
            return Err(ApiError::Internal(format!(
                "account {} is already registered",
                account_id
            )));
        }
        if self.entries.len() >= self.max_accounts {
            return Err(ApiError::Permission(format!(
                "maximum of {} accounts reached",
                self.max_accounts
            )));
        }
        store
            .add_account(record.clone())
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;

        let mut config = config;
        config.account_id = account_id.clone();
        let runtime = spawn_runtime(backend, Some(store.clone()), config);
        let make_active = self.active.is_none();
        let info = AccountEntryInfo {
            account_id: account_id.clone(),
            label: record.label.clone(),
            active: make_active,
            session_path,
        };
        self.entries.insert(
            account_id.clone(),
            AccountEntry {
                runtime,
                store,
                info,
            },
        );
        if make_active {
            self.active = Some(account_id.clone());
            let entry = self
                .entries
                .get(&account_id)
                .ok_or_else(|| ApiError::Internal("account insert failed".to_string()))?;
            entry
                .store
                .activate_account(record.account_id)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        }
        Ok(account_id)
    }

    pub async fn switch_account(&mut self, account_id: &AccountId) -> Result<(), ApiError> {
        let numeric_id = parse_account_id(account_id)?;
        let runtime = {
            let Some(entry) = self.entries.get(account_id) else {
                return Err(ApiError::NotFound(format!(
                    "account {} not found",
                    account_id
                )));
            };
            entry
                .store
                .activate_account(numeric_id)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
            entry.runtime.clone()
        };
        for (id, entry) in self.entries.iter_mut() {
            entry.info.active = id == account_id;
        }
        self.active = Some(account_id.clone());
        runtime
            .send(Command::SetActiveAccount {
                account_id: account_id.clone(),
            })
            .await?;
        Ok(())
    }

    pub async fn remove_account(&mut self, account_id: &AccountId) -> Result<(), ApiError> {
        let Some(entry) = self.entries.remove(account_id) else {
            return Err(ApiError::NotFound(format!(
                "account {} not found",
                account_id
            )));
        };
        let numeric_id = parse_account_id(account_id)?;
        let session_path = entry.info.session_path.clone();
        let _ = entry.store.remove_account(numeric_id).await;
        let shutdown = entry.runtime.shutdown().await;
        if session_path.exists() {
            let _ = std::fs::remove_file(&session_path);
        }
        let lock_path = session_path.with_extension("lock");
        if lock_path.exists() {
            let _ = std::fs::remove_file(lock_path);
        }
        if self.active.as_ref() == Some(account_id) {
            let next_active = self.entries.keys().min().cloned();
            self.active = next_active.clone();
            if let Some(next) = next_active {
                if let Some(next_entry) = self.entries.get_mut(&next) {
                    next_entry.info.active = true;
                    if let Ok(id) = parse_account_id(&next) {
                        let _ = next_entry.store.activate_account(id).await;
                    }
                }
            }
        }
        shutdown
    }

    pub async fn shutdown_all(&mut self) {
        let entries: Vec<AccountEntry> = self.entries.drain().map(|(_, entry)| entry).collect();
        for entry in entries {
            let _ = entry.runtime.shutdown().await;
        }
        self.active = None;
    }
}

fn parse_account_id(account_id: &AccountId) -> Result<i64, ApiError> {
    account_id
        .0
        .parse::<i64>()
        .map_err(|_| ApiError::Internal(format!("account id {} is not numeric", account_id)))
}
