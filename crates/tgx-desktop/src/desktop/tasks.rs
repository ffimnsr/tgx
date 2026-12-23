//! Async bootstrap, runtime spawning, and recovery helpers bridging `Desktop`
//! UI actions to `App` / `RuntimeHandle` / `StoreHandle`.

use std::path::PathBuf;

use tgx_core::api::{Command, ConnectionState};
use tgx_core::config::{load_effective_config, AppConfig};
use tgx_core::model::AccountId;
use tgx_core::session::SessionOptions;
use tgx_runtime::{spawn_runtime, GrammersBackend, RuntimeConfig, RuntimeHandle};
use tgx_store::actor::{spawn_store_actor, StoreHandle, DEFAULT_CAPACITY};

use tgx_desktop::error_boundary::{RecoveryAction, StartupFailure};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::{App, Screen};

use super::DesktopPaths;

pub(crate) async fn bootstrap(mut app: Box<App>, paths: DesktopPaths) -> Box<App> {
    app.set_session_path(paths.session_path.clone());
    if let Some(cache_root) = paths.cache_root.clone() {
        app.set_cache_root(cache_root);
    }

    let store = match spawn_store_actor(&paths.db_path, DEFAULT_CAPACITY) {
        Ok(store) => store,
        Err(error) => {
            app.complete_boot(Vec::new(), false);
            app.enter_recovery(StartupFailure::StoreOpen {
                detail: error.to_string(),
            });
            return app;
        }
    };
    app.attach_store(store.clone());
    let accounts = match store.list_accounts().await {
        Ok(accounts) => accounts,
        Err(error) => {
            app.complete_boot(Vec::new(), false);
            app.enter_recovery(StartupFailure::StoreOpen {
                detail: error.to_string(),
            });
            return app;
        }
    };
    let config_result = load_effective_config(&paths.config_path);
    let config = config_result.as_ref().ok().and_then(|value| value.clone());
    let active_id = accounts
        .iter()
        .find(|account| account.is_active)
        .map(|account| AccountId(account.account_id.to_string()));
    let authorized = config.is_some() && active_id.is_some() && paths.session_path.exists();
    app.complete_boot_with_config(accounts, authorized, config_result);
    app.sync_account_switcher();

    if let Some(config) = config {
        let account_id = active_id.unwrap_or_else(|| AccountId("0".to_string()));
        let runtime = spawn_grammers_runtime(
            &config,
            account_id,
            paths.session_path.clone(),
            Some(store.clone()),
            paths.cache_root.clone(),
        );
        app.attach_runtime(runtime);
    }

    if app.screen == Screen::Main {
        let _ = app.load_cached_chat_list().await;
        if app.runtime.is_some() {
            app.main.banner.on_connection(ConnectionState::Connecting);
            app.main
                .chat_list
                .set_connection(ConnectionState::Connecting);
        }
        let mut commands = Vec::new();
        if let Some(account_id) = app.active_account.clone() {
            commands.push(Command::StartAccount { account_id });
        }
        commands.extend(app.initialize_main());
        commands.push(Command::LoadSelf);
        for command in commands {
            let _ = app.send_command(command).await;
        }
    }
    app
}

pub(crate) fn spawn_grammers_runtime(
    config: &AppConfig,
    account_id: AccountId,
    session_path: PathBuf,
    store: Option<StoreHandle>,
    media_cache_root: Option<PathBuf>,
) -> RuntimeHandle {
    let backend = GrammersBackend::new(
        account_id.clone(),
        config.telegram_api_id,
        config.telegram_api_hash.clone(),
        session_path,
        SessionOptions::default(),
    );
    let mut runtime_config = RuntimeConfig::new(account_id);
    if let Some(cache_root) = media_cache_root {
        runtime_config.media_cache_root = cache_root;
    }
    spawn_runtime(backend, store, runtime_config)
}

pub(crate) async fn clear_cache_recovery(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    let error = app
        .recover(RecoveryAction::ClearCache)
        .await
        .err()
        .map(|_| MessageKey::MainErrorTitle);
    (app, error)
}
