use tempfile::TempDir;
use tgx_core::api::{Command, Event};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Dialog, InstantViewBlock, InstantViewPage, Media, MediaId, MediaKind, Message,
    MessageEntity, MessageId, Peer, PeerId, PeerKind, SendState, Sticker, StickerCatalog,
    StickerSet, StickerSetKind, TranslatedMessage,
};
use tgx_desktop::tools::PickerTab;
use tgx_desktop::App;
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig, RuntimeHandle};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::spawn_store_actor;

fn account() -> AccountRecord {
    AccountRecord {
        account_id: 1,
        label: "Account 1".into(),
        phone: Some("+15551234567".into()),
        user_id: None,
        is_active: true,
        sort_order: 1,
    }
}

fn config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".into(),
    }
}

fn chat_message(id: i32, text: &str, entities: Vec<MessageEntity>) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(10),
        sender_id: Some(PeerId(10)),
        date: 1_700_000_000,
        edit_date: None,
        text: text.into(),
        entities,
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

async fn wait_for_event(
    runtime: &RuntimeHandle,
    app: &mut App,
    predicate: impl Fn(&Event) -> bool,
) -> Event {
    for _ in 0..500 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let matched = predicate(&event);
            let _ = app.handle_event(event.clone()).await;
            if matched {
                return event;
            }
        }
        tokio::task::yield_now().await;
    }
    panic!("runtime event was not received");
}

#[tokio::test]
async fn desktop_tools_flow_translates_opens_instant_view_and_uses_picker() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config(&config_path, &config()).unwrap();
    let store = spawn_store_actor(dir.path().join("store.db"), 16).unwrap();
    store.add_account(account()).await.unwrap();
    let fake = FakeBackend::new("1");
    let mut runtime_config = RuntimeConfig::new(AccountId("1".into()));
    runtime_config.media_cache_root = dir.path().join("runtime-media");
    let runtime = spawn_runtime(fake.clone(), Some(store.clone()), runtime_config);

    let mut app = App::boot(config_path, vec![account()], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());
    assert_eq!(app.screen, tgx_desktop::Screen::Main);

    app.main.chat_list.apply_dialogs(
        vec![Dialog {
            peer_id: PeerId(10),
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(5)),
            last_message_date: Some(1_700_000_000),
            mute_until: None,
            sort_key: 1,
        }],
        vec![Peer {
            id: PeerId(10),
            kind: PeerKind::User,
            username: Some("alice".into()),
            display_name: "Alice".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }],
    );
    app.main.open_chat(PeerId(10));
    app.main
        .chat_pane
        .upsert_message(chat_message(5, "see https://example.com/story", Vec::new()));

    // Translation command and state update.
    fake.push_translation(Ok(vec![TranslatedMessage {
        message_id: MessageId(5),
        text: "mira https://example.com/story".into(),
        entities: Vec::new(),
    }]));
    let command = app
        .main
        .perform_translation(MessageId(5), "es")
        .expect("translate command");
    assert_eq!(
        command,
        Command::TranslateMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(5)],
            to_lang: "es".into(),
        }
    );
    app.send_command(command).await.unwrap();
    wait_for_event(&runtime, &mut app, |event| {
        matches!(event, Event::MessagesTranslated { .. })
    })
    .await;
    let entry = app
        .main
        .tools
        .translation(PeerId(10), MessageId(5))
        .expect("translation entry");
    assert_eq!(entry.text, "mira https://example.com/story");
    app.main.toggle_translation(MessageId(5));
    assert!(
        !app.main
            .tools
            .translation(PeerId(10), MessageId(5))
            .unwrap()
            .show_translation
    );

    // Instant View from message URL.
    let page = InstantViewPage {
        url: "https://example.com/story".into(),
        display_url: Some("example.com/story".into()),
        site_name: Some("Example".into()),
        title: Some("Story".into()),
        subtitle: None,
        description: Some("Summary".into()),
        author: Some("Author".into()),
        published_date: None,
        blocks: vec![InstantViewBlock::Paragraph {
            text: "Full article".into(),
        }],
    };
    fake.push_instant_view(Ok(page.clone()));
    let command = app
        .main
        .open_instant_view_for_message(MessageId(5))
        .expect("instant view command");
    assert_eq!(
        command,
        Command::LoadInstantView {
            url: "https://example.com/story".into(),
        }
    );
    app.send_command(command).await.unwrap();
    wait_for_event(&runtime, &mut app, |event| {
        matches!(event, Event::InstantViewLoaded { .. })
    })
    .await;
    assert_eq!(app.main.tools.instant_view.page.as_ref(), Some(&page));
    assert!(app.main.tools.instant_view.open);
    app.main.close_instant_view();
    assert!(!app.main.tools.instant_view.open);

    // Sticker catalog load and send.
    let catalog = StickerCatalog {
        sets: vec![StickerSet {
            id: 11,
            access_hash: 22,
            title: "Cats".into(),
            short_name: "cats".into(),
            kind: StickerSetKind::Regular,
            count: 1,
            stickers: vec![Sticker {
                id: 99,
                emoji: Some("🐱".into()),
                mime_type: Some("image/webp".into()),
                size: Some(42),
                width: Some(512),
                height: Some(512),
                animated: false,
            }],
        }],
        recent: Vec::new(),
    };
    app.main.open_picker();
    let command = app
        .main
        .select_picker_tab(PickerTab::Stickers)
        .expect("sticker load command");
    assert_eq!(command, Command::LoadStickerSets);
    fake.push_sticker_catalog(Ok(catalog.clone()));
    app.send_command(command).await.unwrap();
    wait_for_event(&runtime, &mut app, |event| {
        matches!(event, Event::StickerCatalogLoaded { .. })
    })
    .await;
    assert_eq!(app.main.tools.active_stickers().len(), 1);

    let sent = Message {
        id: MessageId(8),
        peer_id: PeerId(10),
        sender_id: None,
        date: 1_700_000_100,
        edit_date: None,
        text: "🐱".into(),
        entities: Vec::new(),
        media: Some(Media {
            id: MediaId("sticker:99".into()),
            kind: MediaKind::Sticker,
            mime_type: Some("image/webp".into()),
            size: Some(42),
            file_name: None,
            width: Some(512),
            height: Some(512),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: true,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    };
    let command = app
        .main
        .send_sticker_command(99)
        .expect("send sticker command");
    assert_eq!(
        command,
        Command::SendSticker {
            peer_id: PeerId(10),
            sticker_id: 99,
            reply_to: None,
        }
    );
    fake.push_sticker_send(Ok(sent.clone()));
    app.send_command(command).await.unwrap();
    wait_for_event(
        &runtime,
        &mut app,
        |event| matches!(event, Event::MessageUpserted { message } if message.id == MessageId(8)),
    )
    .await;
    assert!(app.main.chat_pane.message(MessageId(8)).is_some());

    // Emoji insertion and autocomplete (mention) from composer text.
    app.main.insert_emoji("😀", std::time::Instant::now());
    assert!(app.main.composer.text.contains('😀'));
    assert_eq!(
        app.main
            .tools
            .picker
            .recent_emojis
            .first()
            .map(String::as_str),
        Some("😀")
    );

    app.set_composer_text("@al", std::time::Instant::now());
    app.main.refresh_autocomplete();
    assert!(app.main.tools.autocomplete.is_open());
    assert_eq!(app.main.tools.autocomplete.items[0].label, "@alice");
    app.main.accept_autocomplete(std::time::Instant::now());
    assert_eq!(app.main.composer.text, "@alice ");

    let calls = fake.calls();
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::TranslateMessages { .. })));
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::LoadInstantView { .. })));
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::LoadStickerSets)));
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::SendSticker { .. })));

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
}
