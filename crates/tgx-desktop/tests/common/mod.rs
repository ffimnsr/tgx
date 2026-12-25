//! Shared integration-test helpers for desktop history/composer tests.

use std::path::Path;

use tempfile::TempDir;
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Dialog, Media, MediaId, MediaKind, Message, MessageId, Peer, PeerId, PeerKind,
    SendState,
};
use tgx_desktop::App;
use tgx_runtime::{
    spawn_runtime, BackendUpdate, DialogPage, FakeBackend, HistoryPage, RuntimeConfig,
    UpdateEnvelope,
};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::{spawn_store_actor, StoreHandle};
use tgx_store::chats::{DialogRecord, PeerRecord};

pub fn test_config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".to_string(),
    }
}

pub fn write_config_file(path: &Path) {
    write_config(path, &test_config()).unwrap();
}

pub fn account(id: i64, active: bool) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("Account {id}"),
        phone: Some("+15551234567".to_string()),
        user_id: None,
        is_active: active,
        sort_order: id,
    }
}

pub async fn store_with_account(dir: &TempDir, record: AccountRecord) -> StoreHandle {
    let store = spawn_store_actor(dir.path().join("store.db"), 16).unwrap();
    store.add_account(record).await.unwrap();
    store
}

pub fn peer(id: i64, name: &str) -> Peer {
    Peer {
        id: PeerId(id),
        kind: PeerKind::User,
        username: None,
        display_name: name.to_string(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    }
}

pub fn dialog(peer_id: i64, unread: u32, sort_key: i64) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: None,
        pinned: false,
        unread_count: unread,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: Some(MessageId(sort_key as i32)),
        last_message_date: Some(100),
        mute_until: None,
        sort_key,
    }
}

pub fn message(peer_id: i64, id: i32, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(peer_id),
        sender_id: Some(PeerId(peer_id)),
        date: 1_700_000_000 + i64::from(id),
        edit_date: None,
        text: text.to_string(),
        entities: Vec::new(),
        media: None,
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: false,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    }
}

pub fn photo_message(peer_id: i64, id: i32) -> Message {
    let mut msg = message(peer_id, id, "");
    msg.media = Some(Media {
        id: MediaId(format!("media-{id}")),
        kind: MediaKind::Photo,
        mime_type: Some("image/jpeg".into()),
        size: Some(1000),
        file_name: Some("photo.jpg".into()),
        width: Some(640),
        height: Some(480),
        duration: None,
        downloadable: true,
        waveform: None,
    });
    msg
}

pub async fn seed_chat_store(store: &StoreHandle) {
    store
        .upsert_peer(PeerRecord {
            peer_id: 10,
            kind: "user".into(),
            access_hash: None,
            username: Some("alice".into()),
            title: Some("Alice".into()),
            phone: None,
        })
        .await
        .unwrap();
    store
        .upsert_peer(PeerRecord {
            peer_id: 11,
            kind: "user".into(),
            access_hash: None,
            username: Some("bob".into()),
            title: Some("Bob".into()),
            phone: None,
        })
        .await
        .unwrap();
    store
        .upsert_dialog(DialogRecord {
            peer_id: 10,
            folder_id: 0,
            pinned: true,
            order_key: 100,
            unread_count: 0,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(5),
            last_message_preview: Some("hello".into()),
        })
        .await
        .unwrap();
    store
        .upsert_dialog(DialogRecord {
            peer_id: 11,
            folder_id: 0,
            pinned: false,
            order_key: 90,
            unread_count: 0,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(4),
            last_message_preview: Some("other".into()),
        })
        .await
        .unwrap();
}

pub fn script_initial_pages(fake: &FakeBackend, history: Vec<Message>, has_more: bool) {
    fake.push_folders(Ok(Vec::new()));
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 0, 5), dialog(11, 0, 4)],
        peers: vec![peer(10, "Alice"), peer(11, "Bob")],
        next_cursor: None,
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: history,
        has_more,
    }));
}

pub async fn boot_main(dir: &TempDir, store: StoreHandle, fake: &FakeBackend) -> App {
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let runtime = spawn_runtime(
        fake.clone(),
        Some(store.clone()),
        RuntimeConfig::new(AccountId("1".to_string())),
    );
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store);
    app.attach_runtime(runtime);
    app.load_cached_chat_list().await.unwrap();
    for command in app.initialize_main() {
        let _ = app.send_command(command).await;
    }
    app
}

pub async fn pump_until(app: &mut App, predicate: impl Fn(&App) -> bool) {
    for _ in 0..800 {
        if predicate(app) {
            return;
        }
        let runtime = app.runtime.clone().expect("runtime attached");
        if let Ok(Some(event)) = runtime.try_recv_event().await {
            let commands = app.handle_event(event).await;
            for command in commands {
                let _ = app.send_command(command).await;
            }
        } else {
            tokio::task::yield_now().await;
        }
    }
    panic!(
        "condition not reached; screen={:?} rows={} msgs={}",
        app.screen,
        app.main.chat_list.row_count(),
        app.main.chat_pane.messages.len()
    );
}

pub fn push_typing(fake: &FakeBackend, peer_id: i64, typing: bool) {
    fake.push_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Typing {
            peer_id: PeerId(peer_id),
            typing,
        },
    })
    .unwrap();
}
