use tempfile::TempDir;
use tgx_core::api::{Command, Event};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Message, MessageId, NewsFeedPage, NewsFeedType, NewsPosition, NewsPost, Peer,
    PeerId, PeerKind, SendState,
};
use tgx_desktop::App;
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};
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

fn news_page() -> NewsFeedPage {
    let peer_id = PeerId(100);
    NewsFeedPage {
        feed_type: NewsFeedType::Added,
        posts: vec![NewsPost {
            peer: Peer {
                id: peer_id,
                kind: PeerKind::Channel,
                username: Some("news".into()),
                display_name: "News Channel".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            message: Message {
                id: MessageId(9),
                peer_id,
                sender_id: Some(peer_id),
                date: 1_700_000_000,
                edit_date: None,
                text: "Hello **news** 😀".into(),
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
            },
        }],
        next_position: Some(NewsPosition {
            date: 1_700_000_000,
            peer_id,
            message_id: MessageId(9),
        }),
        read_max_position: None,
        has_more: true,
        replace: true,
        recommendation_id: None,
    }
}

#[tokio::test]
async fn runtime_news_feed_loads_and_marks_read() {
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

    let page = news_page();
    fake.push_news_feed(Ok(page.clone()));
    app.main.news.select_tab(NewsFeedType::Added);
    let command = app.main.open_news().expect("news load command");
    assert!(matches!(
        command,
        Command::LoadNewsFeed {
            feed_type: NewsFeedType::Added,
            ..
        }
    ));
    app.send_command(command).await.unwrap();

    let mut saw_loaded = false;
    let mut read_command = None;
    for _ in 0..200 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_loaded = matches!(&event, Event::NewsFeedLoaded { .. });
            if is_loaded {
                saw_loaded = true;
            }
            let commands = app.handle_event(event).await;
            if is_loaded {
                read_command = commands
                    .into_iter()
                    .find(|command| matches!(command, Command::ReadNewsFeed { .. }));
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    assert!(saw_loaded);
    assert_eq!(app.main.news.added.posts.len(), 1);
    assert_eq!(app.main.news.added.posts[0].post.peer.id, PeerId(100));
    let read_command = read_command.expect("read frontier command");
    assert_eq!(
        read_command,
        Command::ReadNewsFeed {
            position: NewsPosition {
                date: 1_700_000_000,
                peer_id: PeerId(100),
                message_id: MessageId(9),
            },
        }
    );

    fake.push_news_read(Ok(()));
    app.send_command(read_command).await.unwrap();
    let mut saw_read = false;
    for _ in 0..200 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_read = matches!(&event, Event::NewsReadMarked { .. });
            let _ = app.handle_event(event).await;
            if is_read {
                saw_read = true;
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    assert!(saw_read);
    assert_eq!(
        app.main.news.read_marked,
        Some(NewsPosition {
            date: 1_700_000_000,
            peer_id: PeerId(100),
            message_id: MessageId(9),
        })
    );
    let calls = fake.calls();
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::ReadNewsFeed { .. })));
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::LoadNewsFeed { .. })));

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
}
