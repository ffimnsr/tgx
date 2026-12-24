//! End-to-end store integration tests using `tempfile::TempDir`.
//!
//! No fixed shared paths: every test owns its directory and closes/drops the
//! store before reopening.

use std::fs;
use std::time::Duration;

use rusqlite::Connection;
use tempfile::TempDir;

use tgx_store::accounts::{self, AccountRecord};
use tgx_store::actor::{spawn_store_actor, StoreHandle};
use tgx_store::cache;
use tgx_store::chats::{self, DialogRecord, FolderRecord, PeerRecord};
use tgx_store::compat::{self, CompatPaths, SessionStatus};
use tgx_store::drafts::{self, DraftRecord};
use tgx_store::maintenance;
use tgx_store::messages::{self, NewMessage, PageDirection};
use tgx_store::migrations;
use tgx_store::paths;
use tgx_store::recovery::{self, RecoveryState};
use tgx_store::settings::{AppSettings, SettingsStore};
use tgx_store::state::{self, DownloadRecord, MediaCacheEntry};
use tgx_store::Store;

fn message(peer_id: i64, message_id: i64, text: &str) -> NewMessage {
    NewMessage {
        peer_id,
        message_id,
        sender_id: Some(7),
        date: message_id * 10,
        edited_at: None,
        text: text.to_string(),
        service: None,
        grouped_id: None,
        entities_json: r#"[{"type":"bold"}]"#.to_string(),
        media_json: Some(r#"{"kind":"document"}"#.to_string()),
        reply_to_message_id: None,
        forward_json: None,
        dedupe_key: None,
        outbound: false,
    }
}

fn account(id: i64) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("account-{id}"),
        phone: Some(format!("+100000{id}")),
        user_id: Some(id),
        is_active: false,
        sort_order: id,
    }
}

#[test]
fn migrations_and_restart_persistence() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("nested").join("store.db");

    {
        let store = Store::open(&db_path).unwrap();
        assert_eq!(
            migrations::current_version(store.connection()).unwrap(),
            migrations::latest_version()
        );
        assert_eq!(
            migrations::applied_versions(store.connection()).unwrap(),
            migrations::MIGRATIONS
                .iter()
                .map(|m| m.version)
                .collect::<Vec<_>>()
        );

        let conn = store.connection();
        accounts::add_account(conn, &account(2)).unwrap();
        accounts::add_account(conn, &account(1)).unwrap();
        accounts::activate_account(conn, 2).unwrap();
        chats::upsert_peer(
            conn,
            &PeerRecord {
                peer_id: 10,
                kind: "channel".into(),
                access_hash: Some(99),
                username: Some("tgx".into()),
                title: Some("tgx channel".into()),
                phone: None,
            },
        )
        .unwrap();
        chats::upsert_dialog(
            conn,
            &DialogRecord {
                peer_id: 10,
                folder_id: 0,
                pinned: true,
                order_key: 1,
                unread_count: 3,
                unread_mention_count: 1,
                unread_reactions_count: 0,
                last_message_id: Some(5),
                last_message_preview: Some("hello".into()),
            },
        )
        .unwrap();
        chats::upsert_folder(
            conn,
            &FolderRecord {
                folder_id: 1,
                title: "Work".into(),
                kind: "custom".into(),
                sort_order: 0,
                rules_json: "[]".into(),
            },
        )
        .unwrap();
        messages::upsert_message(conn, &message(10, 5, "hello world")).unwrap();
        drafts::upsert_draft(
            conn,
            &DraftRecord {
                peer_id: 10,
                text: "draft".into(),
                reply_to_message_id: Some(5),
                entities_json: "[]".into(),
            },
        )
        .unwrap();
        state::set_sync_state(conn, "dialogs", r#"{"offset":5}"#).unwrap();
        state::upsert_download(
            conn,
            &DownloadRecord {
                id: None,
                peer_id: 10,
                message_id: 5,
                file_name: "file.bin".into(),
                target_path: dir.path().join("file.bin").to_string_lossy().into(),
                total_bytes: 10,
                downloaded_bytes: 10,
                status: "done".into(),
                error: None,
                priority: 0,
            },
        )
        .unwrap();
        state::upsert_media_cache(
            conn,
            &MediaCacheEntry {
                cache_key: "cache-key".into(),
                peer_id: Some(10),
                message_id: Some(5),
                path: dir.path().join("file.bin").to_string_lossy().into(),
                size_bytes: 10,
                mime_type: Some("application/octet-stream".into()),
            },
        )
        .unwrap();
        assert_eq!(store.quick_check().unwrap(), None);
    }

    // Reopen after drop: WAL data and schema survive restart.
    let reopened = Store::open(&db_path).unwrap();
    let conn = reopened.connection();
    assert_eq!(
        accounts::active_account(conn).unwrap().unwrap().account_id,
        2
    );
    assert_eq!(
        chats::list_dialogs(conn, Some(0)).unwrap()[0].unread_count,
        3
    );
    assert_eq!(chats::list_folders(conn).unwrap().len(), 1);
    assert_eq!(
        messages::get_message(conn, 10, 5).unwrap().unwrap().text,
        "hello world"
    );
    assert_eq!(drafts::get_draft(conn, 10).unwrap().unwrap().text, "draft");
    assert_eq!(
        state::get_sync_state(conn, "dialogs").unwrap().as_deref(),
        Some(r#"{"offset":5}"#)
    );
    assert_eq!(state::list_downloads(conn, Some("done")).unwrap().len(), 1);
    assert_eq!(
        state::get_media_cache(conn, "cache-key")
            .unwrap()
            .unwrap()
            .size_bytes,
        10
    );

    #[cfg(unix)]
    {
        assert_eq!(paths::mode_bits(&db_path).unwrap(), Some(0o600));
        assert_eq!(
            paths::mode_bits(db_path.parent().unwrap()).unwrap(),
            Some(0o700)
        );
    }
}

#[test]
fn upgrade_from_every_previous_schema_version() {
    for target in 0..migrations::latest_version() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("store.db");
        let mut conn = Connection::open(&db_path).unwrap();
        migrations::migrate_to(&mut conn, target).unwrap();
        if target >= 1 {
            conn.execute(
                "INSERT INTO messages (peer_id, message_id, date, text, updated_at)
                 VALUES (1, 2, 3, 'kept', 4)",
                [],
            )
            .unwrap();
        }
        assert_eq!(
            migrations::migrate(&mut conn).unwrap(),
            migrations::latest_version()
        );
        if target >= 1 {
            let text: String = conn
                .query_row(
                    "SELECT text FROM messages WHERE peer_id = 1 AND message_id = 2",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(text, "kept");
        }
        drop(conn);
        // Store::open runs migrations idempotently on the upgraded file.
        drop(Store::open(&db_path).unwrap());
    }
}

#[tokio::test]
async fn actor_concurrent_requests_and_restart() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("store.db");
    let handle: StoreHandle = spawn_store_actor(&db_path, 8).unwrap();

    let mut tasks = Vec::new();
    for id in 1..=40 {
        let handle = handle.clone();
        tasks.push(tokio::spawn(async move {
            handle
                .upsert_message(message(1, id, &format!("message {id}")))
                .await
                .unwrap();
            handle
                .set_sync_state(format!("k{id}"), format!("v{id}"))
                .await
                .unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }

    let page = handle
        .page_messages(1, None, PageDirection::Older, 100)
        .await
        .unwrap();
    assert_eq!(page.len(), 40);
    let hits = handle.search_messages("message 40", 10).await.unwrap();
    assert!(hits.iter().any(|hit| hit.message_id == 40));
    let report = handle.run_maintenance().await.unwrap();
    assert!(!report.wal_checkpoint_busy);
    handle.shutdown().await.unwrap();

    let reopened = Store::open(&db_path).unwrap();
    let conn = reopened.connection();
    assert_eq!(
        messages::page_messages(conn, 1, None, PageDirection::Older, 100)
            .unwrap()
            .len(),
        40
    );
    assert_eq!(
        state::get_sync_state(conn, "k40").unwrap().as_deref(),
        Some("v40")
    );
}

#[tokio::test]
async fn actor_backpressure_and_error_propagation() {
    let dir = TempDir::new().unwrap();
    let handle = spawn_store_actor(dir.path().join("store.db"), 1).unwrap();
    handle.add_account(account(1)).await.unwrap();
    // Duplicate primary key surfaces as a typed error from the actor thread.
    let error = handle.add_account(account(1)).await.unwrap_err();
    assert!(matches!(error, tgx_store::StoreError::Sqlite(_)));

    let send_many = async {
        for id in 0..50 {
            handle.set_sync_state(format!("b{id}"), "x").await.unwrap();
        }
    };
    tokio::time::timeout(Duration::from_secs(5), send_many)
        .await
        .expect("bounded actor queue must drain");
    handle.shutdown().await.unwrap();
    assert!(handle.list_accounts().await.is_err());
}

#[test]
fn settings_atomic_forward_compatible_and_private() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config").join("settings.json");
    let store = SettingsStore::new(&path);
    assert_eq!(store.load().unwrap(), AppSettings::default());

    let saved = store
        .update(|settings| {
            settings.theme = "dark".into();
            settings.cache_limit_bytes = 1024;
        })
        .unwrap();
    assert_eq!(saved.version, tgx_store::SETTINGS_VERSION);
    assert_eq!(store.load().unwrap().theme, "dark");

    // Missing fields default; unknown future fields are ignored.
    fs::write(
        &path,
        r#"{"version":1,"theme":"light","unknown_future_field":{"x":1}}"#,
    )
    .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.theme, "light");
    assert_eq!(loaded.locale, AppSettings::default().locale);
    assert_eq!(
        loaded.cache_limit_bytes,
        AppSettings::default().cache_limit_bytes
    );

    #[cfg(unix)]
    {
        assert_eq!(paths::mode_bits(&path).unwrap(), Some(0o600));
    }
}

#[test]
fn cache_cleanup_retention_and_maintenance_size() {
    let dir = TempDir::new().unwrap();
    let cache_root = dir.path().join("cache");
    fs::create_dir_all(&cache_root).unwrap();
    let old_file = cache_root.join("old.bin");
    fs::write(&old_file, b"0123456789").unwrap();
    let part_file = cache_root.join("partial.part");
    fs::write(&part_file, b"abc").unwrap();

    let store = Store::open(dir.path().join("store.db")).unwrap();
    let conn = store.connection();
    state::upsert_media_cache(
        conn,
        &MediaCacheEntry {
            cache_key: "old".into(),
            peer_id: None,
            message_id: None,
            path: old_file.to_string_lossy().into(),
            size_bytes: 10,
            mime_type: None,
        },
    )
    .unwrap();
    conn.execute(
        "UPDATE media_cache SET last_accessed_at = 1 WHERE cache_key = 'old'",
        [],
    )
    .unwrap();

    let report = cache::enforce_media_retention(conn, &cache_root, 60, 10_000).unwrap();
    assert_eq!(report.removed_media_rows, 1);
    assert!(!old_file.exists());

    let future = std::time::SystemTime::now() + Duration::from_secs(3600);
    let part_report = cache::cleanup_stale_parts(&cache_root, 60, future).unwrap();
    assert_eq!(part_report.removed_part_files, 1);
    assert!(!part_file.exists());

    fs::write(cache_root.join("keep.bin"), b"keep").unwrap();
    assert_eq!(maintenance::cache_size_bytes(&cache_root).unwrap(), 4);
    let cleared = cache::clear_cache(conn, &cache_root).unwrap();
    assert!(cleared.removed_files >= 1);
    assert_eq!(maintenance::cache_size_bytes(&cache_root).unwrap(), 0);

    let maintenance_report = maintenance::run_maintenance_with_policy(conn, 0.0).unwrap();
    assert!(!maintenance_report.wal_checkpoint_busy);
}

#[test]
fn cli_compat_reuses_session_and_reports_lock_conflict() {
    let dir = TempDir::new().unwrap();
    let session_path = dir.path().join("session");
    let config_path = dir.path().join("config.toml");
    fs::write(&session_path, b"session").unwrap();
    fs::write(
        &config_path,
        "telegram_api_id = 1\ntelegram_api_hash = \"x\"\n",
    )
    .unwrap();

    let paths = CompatPaths {
        session_path: session_path.clone(),
        config_path,
    };
    let report = compat::detect(&paths, 1800, 10_000).unwrap();
    assert_eq!(report.session, SessionStatus::Reusable);
    assert!(report.config_present);
    assert!(report.reuse_session_without_login);
    compat::ensure_session_unlocked(&session_path, 1800, 10_000).unwrap();

    let lock_path = session_path.with_extension("lock");
    fs::write(&lock_path, b"{}").unwrap();
    let mtime = fs::metadata(&lock_path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let report = compat::detect(&paths, 1800, mtime).unwrap();
    assert!(matches!(
        report.session,
        SessionStatus::Locked { stale: false, .. }
    ));
    assert!(!report.reuse_session_without_login);
    let error = compat::ensure_session_unlocked(&session_path, 1800, mtime).unwrap_err();
    assert!(error.to_string().contains("--force-unlock"));
    assert!(error
        .to_string()
        .contains("already in use by another tgx process"));
}

#[test]
fn corrupt_cache_recovers_without_deleting_session() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("store.db");
    let session_path = dir.path().join("session");
    fs::write(&db_path, b"definitely not a sqlite database").unwrap();
    fs::write(&session_path, b"session-bytes").unwrap();

    assert!(recovery::detect_corruption(&db_path).unwrap().is_some());
    let (store, report) = recovery::open_or_recover(&db_path, Some(&session_path)).unwrap();
    match report.state {
        RecoveryState::Recovered {
            backup_path,
            needs_rebuild_from_server,
            session_preserved,
        } => {
            assert!(backup_path.exists());
            assert!(needs_rebuild_from_server);
            assert!(session_preserved);
        }
        RecoveryState::Healthy => panic!("corrupt database must be recovered"),
    }
    assert!(report.user_message.contains("re-synced from the server"));
    assert_eq!(store.quick_check().unwrap(), None);
    assert_eq!(fs::read(&session_path).unwrap(), b"session-bytes");
}
