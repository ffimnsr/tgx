//! App wiring for desktop multi-account switching, ordering, adding, and
//! removal with scoped local-data cleanup.

use std::path::{Path, PathBuf};

use tgx_core::api::{ApiError, Command};
use tgx_core::model::AccountId;
use tgx_runtime::{AccountManager, RuntimeBackend, RuntimeConfig, RuntimeHandle};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::StoreHandle;

use crate::accounts::{AccountRow, MAX_DESKTOP_ACCOUNTS};
use crate::app::{App, Screen};
use crate::i18n::MessageKey;
use crate::main_state::MainState;
use crate::overlay::{OverlayFocus, OverlayKind};

impl App {
    pub fn sync_account_switcher(&mut self) {
        self.account_switcher
            .sync(self.accounts.clone(), self.active_account.clone());
    }

    pub fn account_rows(&self) -> Vec<AccountRow> {
        self.account_switcher.rows()
    }

    pub fn open_account_switcher(&mut self) {
        self.sync_account_switcher();
        let opener = self.main.focus.overlay_focus();
        self.main
            .overlays
            .push(OverlayKind::AccountSwitcher, opener);
    }

    pub fn attach_account_manager(&mut self, manager: AccountManager) {
        self.account_manager = Some(manager);
        self.sync_account_switcher();
    }

    pub fn begin_add_account(&mut self) -> bool {
        if self.config.is_none() || !self.account_switcher.can_add() {
            self.account_switcher.error = Some(MessageKey::MainErrorTitle);
            return false;
        }
        if !self.account_switcher.begin_add() {
            return false;
        }
        self.auth = crate::auth::AuthFlow::new();
        self.screen = Screen::Intro;
        true
    }

    pub fn cancel_add_account(&mut self) {
        self.account_switcher.cancel_add();
        self.screen = if self.active_account.is_some() {
            Screen::Main
        } else {
            Screen::Intro
        };
    }

    /// Register an account that completed auth while the add-account flow is
    /// active and switch to it.
    pub async fn complete_add_account(
        &mut self,
        record: AccountRecord,
    ) -> Result<Vec<Command>, MessageKey> {
        if !self.account_switcher.adding {
            return Err(MessageKey::MainErrorTitle);
        }
        if self.accounts.len() >= MAX_DESKTOP_ACCOUNTS
            && !self
                .accounts
                .iter()
                .any(|existing| existing.account_id == record.account_id)
        {
            return Err(MessageKey::MainErrorTitle);
        }
        if let Some(store) = self.store.clone() {
            if !self
                .accounts
                .iter()
                .any(|existing| existing.account_id == record.account_id)
            {
                store
                    .add_account(record.clone())
                    .await
                    .map_err(|_| MessageKey::MainErrorTitle)?;
            }
        }
        if !self
            .accounts
            .iter()
            .any(|existing| existing.account_id == record.account_id)
        {
            self.accounts.push(record.clone());
        }
        self.account_switcher.cancel_add();
        self.sync_account_switcher();
        self.switch_account(AccountId(record.account_id.to_string()))
            .await
    }

    /// Add an account through the runtime account manager with a fresh backend,
    /// store, and session path.
    pub async fn add_account_with_backend<B: RuntimeBackend>(
        &mut self,
        record: AccountRecord,
        backend: B,
        store: StoreHandle,
        session_path: PathBuf,
        config: RuntimeConfig,
    ) -> Result<Vec<Command>, ApiError> {
        let Some(manager) = self.account_manager.as_mut() else {
            return Err(ApiError::Internal(
                "account manager is not attached".to_string(),
            ));
        };
        let account_id = manager
            .add_account(record, backend, store.clone(), session_path, config)
            .await?;
        self.accounts = store
            .list_accounts()
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        self.sync_account_switcher();
        self.switch_account(account_id)
            .await
            .map_err(|_| ApiError::Internal("failed to switch to new account".to_string()))
    }

    pub async fn move_account(
        &mut self,
        account_id: &AccountId,
        up: bool,
    ) -> Result<bool, MessageKey> {
        self.sync_account_switcher();
        if !self.account_switcher.move_account(account_id, up) {
            return Ok(false);
        }
        let ordered = self.account_switcher.accounts.clone();
        if let Some(store) = self.store.clone() {
            store
                .reorder_accounts(self.account_switcher.ordered_ids())
                .await
                .map_err(|_| MessageKey::MainErrorTitle)?;
        }
        self.accounts = ordered;
        self.sync_account_switcher();
        Ok(true)
    }

    pub async fn switch_account(
        &mut self,
        account_id: AccountId,
    ) -> Result<Vec<Command>, MessageKey> {
        if self.active_account.as_ref() == Some(&account_id) {
            if let Some(manager) = self.account_manager.as_ref() {
                if let Some(runtime) = manager.runtime(&account_id) {
                    self.runtime = Some(runtime);
                }
                if let Some(store) = manager.store(&account_id) {
                    self.store = Some(store);
                }
            }
            self.close_account_switcher();
            return Ok(Vec::new());
        }
        if !self
            .accounts
            .iter()
            .any(|record| record.account_id.to_string() == account_id.0)
        {
            return Err(MessageKey::MainErrorTitle);
        }
        if let Some(manager) = self.account_manager.as_mut() {
            manager
                .switch_account(&account_id)
                .await
                .map_err(|_| MessageKey::MainErrorTitle)?;
        } else if let Some(store) = self.store.clone() {
            if let Ok(numeric) = account_id.0.parse::<i64>() {
                store
                    .activate_account(numeric)
                    .await
                    .map_err(|_| MessageKey::MainErrorTitle)?;
            }
        }
        let runtime = self
            .account_manager
            .as_ref()
            .and_then(|manager| manager.runtime(&account_id))
            .or_else(|| self.runtime.clone());
        let store = self
            .account_manager
            .as_ref()
            .and_then(|manager| manager.store(&account_id))
            .or_else(|| self.store.clone());
        self.apply_active_account(account_id, runtime, store).await
    }

    async fn apply_active_account(
        &mut self,
        account_id: AccountId,
        runtime: Option<RuntimeHandle>,
        store: Option<StoreHandle>,
    ) -> Result<Vec<Command>, MessageKey> {
        self.active_account = Some(account_id.clone());
        for record in &mut self.accounts {
            record.is_active = record.account_id.to_string() == account_id.0;
        }
        self.runtime = runtime;
        self.store = store;
        self.sessions.clear();
        self.profile = crate::settings::ProfileEditorState::default();
        self.toasts = crate::toast::ToastQueue::default();
        let width = self.main.width;
        self.main = MainState::new(width);
        self.main.apply_width(self.window.width);
        self.main
            .chat_list
            .set_connection(tgx_core::api::ConnectionState::Disconnected);
        self.sync_local_folders_to_chat_list();
        self.screen = Screen::Main;
        self.close_account_switcher();
        self.init_media_cache();
        self.sync_media_cache_cipher();
        let _ = self.load_cached_chat_list().await;
        self.sync_account_switcher();
        let mut commands = vec![Command::LoadSelf];
        commands.extend(self.initialize_main());
        Ok(commands)
    }

    fn close_account_switcher(&mut self) {
        if self
            .main
            .overlays
            .top()
            .is_some_and(|entry| entry.kind == OverlayKind::AccountSwitcher)
        {
            self.main.overlays.close_top();
        }
    }

    pub fn request_remove_account(&mut self, account_id: AccountId) -> bool {
        self.sync_account_switcher();
        self.account_switcher.begin_remove(account_id)
    }

    pub fn cancel_remove_account(&mut self) {
        self.account_switcher.cancel_remove();
    }

    pub async fn confirm_remove_account(
        &mut self,
        delete_local_data: bool,
    ) -> Result<Vec<Command>, MessageKey> {
        let Some(account_id) = self.account_switcher.take_pending_remove() else {
            return Err(MessageKey::MainErrorTitle);
        };
        let numeric = account_id
            .0
            .parse::<i64>()
            .map_err(|_| MessageKey::MainErrorTitle)?;
        let was_active = self.active_account.as_ref() == Some(&account_id);

        if delete_local_data {
            if let Some(store) = self
                .account_manager
                .as_ref()
                .and_then(|manager| manager.store(&account_id))
                .or_else(|| self.store.clone())
            {
                let _ = store.delete_local_data(false).await;
                if let Some(root) = self.cache_root.clone() {
                    let _ = store.clear_cache(root).await;
                }
            }
            if let Some(cache) = &mut self.media_cache {
                cache.clear();
                let account_dir = cache.root().join(account_id.0.clone());
                let _ = std::fs::remove_dir_all(account_dir);
            }
        }

        if let Some(manager) = self.account_manager.as_mut() {
            manager
                .remove_account(&account_id)
                .await
                .map_err(|_| MessageKey::MainErrorTitle)?;
        } else {
            if let Some(store) = self.store.clone() {
                let _ = store.remove_account(numeric).await;
            }
            if was_active {
                if let Some(path) = &self.session_path {
                    let _ = tgx_core::session::clear_session(Path::new(path));
                }
            }
        }
        self.accounts.retain(|record| record.account_id != numeric);
        self.sync_account_switcher();

        if was_active {
            let next = self
                .account_manager
                .as_ref()
                .and_then(|manager| manager.active_account().cloned())
                .or_else(|| {
                    self.accounts
                        .first()
                        .map(|record| AccountId(record.account_id.to_string()))
                });
            if let Some(next) = next {
                let runtime = self
                    .account_manager
                    .as_ref()
                    .and_then(|manager| manager.runtime(&next));
                let store = self
                    .account_manager
                    .as_ref()
                    .and_then(|manager| manager.store(&next))
                    .or_else(|| self.store.clone());
                return self.apply_active_account(next, runtime, store).await;
            }
            self.active_account = None;
            self.runtime = None;
            self.store = None;
            self.session_path = None;
            let width = self.main.width;
            self.main = MainState::new(width);
            self.main.apply_width(self.window.width);
            self.screen = Screen::Intro;
            self.auth = crate::auth::AuthFlow::new();
            self.init_media_cache();
            self.sync_media_cache_cipher();
            self.sync_account_switcher();
        }
        Ok(Vec::new())
    }

    /// Remove the active account's session and optionally all local data.
    pub async fn logout_active_account(&mut self, delete_local_data: bool) -> Result<(), ApiError> {
        let Some(account_id) = self.active_account.clone() else {
            return Ok(());
        };
        if delete_local_data {
            if let Some(store) = self.store.clone() {
                let _ = store.delete_local_data(true).await;
                if let Some(root) = self.cache_root.clone() {
                    let _ = store.clear_cache(root).await;
                }
            }
            if let Some(cache) = &mut self.media_cache {
                cache.clear();
            }
        }
        if let Some(manager) = self.account_manager.as_mut() {
            manager.remove_account(&account_id).await?;
        } else if let Some(store) = self.store.clone() {
            if let Ok(numeric) = account_id.0.parse::<i64>() {
                let _ = store.remove_account(numeric).await;
            }
        }
        if let Some(runtime) = self.runtime.clone() {
            let _ = runtime.shutdown().await;
        }
        if let Some(path) = &self.session_path {
            let _ = tgx_core::session::clear_session(Path::new(path));
        }
        self.runtime = None;
        self.store = None;
        self.active_account = None;
        self.session_path = None;
        if delete_local_data {
            if let Ok(numeric) = account_id.0.parse::<i64>() {
                self.accounts.retain(|record| record.account_id != numeric);
            }
        }
        self.sync_account_switcher();
        self.screen = Screen::Intro;
        self.auth = crate::auth::AuthFlow::new();
        let width = self.main.width;
        self.main = MainState::new(width);
        self.main.apply_width(self.window.width);
        Ok(())
    }

    pub fn close_account_overlay(&mut self) {
        self.close_account_switcher();
    }

    pub fn open_account_overlay(&mut self) {
        self.sync_account_switcher();
        let opener = OverlayFocus::List;
        self.main
            .overlays
            .push(OverlayKind::AccountSwitcher, opener);
    }
}
