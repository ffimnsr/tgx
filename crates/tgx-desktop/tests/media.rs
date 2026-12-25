use std::path::Path;

use tempfile::TempDir;
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Media, MediaId, MediaKind, Message, MessageId, PeerId, SendState,
};
use tgx_desktop::media::{
    cache_key, decode_thumbnail_off_thread, CollisionPolicy, DecodeError, DecodeLimits,
    ImageFormat, MediaCache, PhotoViewer, ViewerItem,
};
use tgx_desktop::{App, Screen};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::spawn_store_actor;

fn account(id: i64) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("Account {id}"),
        phone: Some("+15551234567".into()),
        user_id: None,
        is_active: true,
        sort_order: id,
    }
}

fn config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".into(),
    }
}

fn media_message(id: i32) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(10),
        sender_id: Some(PeerId(10)),
        date: i64::from(id),
        edit_date: None,
        text: String::new(),
        entities: Vec::new(),
        media: Some(Media {
            id: MediaId(format!("media-{id}")),
            kind: MediaKind::Photo,
            mime_type: Some("image/x-portable-pixmap".into()),
            size: Some(64),
            file_name: Some("photo.ppm".into()),
            width: Some(4),
            height: Some(4),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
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

fn ppm() -> Vec<u8> {
    let mut bytes = b"P6\n4 4\n255\n".to_vec();
    bytes.extend(std::iter::repeat_n(0x55, 4 * 4 * 3));
    bytes
}

#[tokio::test]
async fn app_media_cache_thumbnail_viewer_and_save_copy() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config(&config_path, &config()).unwrap();
    let mut app = App::boot(config_path, vec![account(1)], true);
    app.set_cache_root(dir.path().join("media-cache"));
    app.main.open_chat(PeerId(10));
    app.main
        .apply_cached_history(PeerId(10), vec![media_message(1), media_message(2)]);

    let account_id = app.media_cache().unwrap().account_id().to_string();
    let key = cache_key(&account_id, "media-1", 3, "v1");
    let path = app.cache_media_bytes(&key, b"abc").unwrap();
    assert!(path.exists());
    assert_eq!(app.media_cache().unwrap().len(), 1);

    let (upload_id, _) = app
        .main
        .composer
        .uploads
        .enqueue(PeerId(10), "photo.ppm")
        .unwrap();
    app.main
        .composer
        .uploads
        .mark_request(upload_id, tgx_core::api::RequestId(42));
    app.handle_event(Event::UploadFinished {
        request_id: tgx_core::api::RequestId(42),
        message: Some(media_message(3)),
    })
    .await;
    assert_eq!(
        app.main.composer.uploads.get(upload_id).unwrap().state,
        tgx_desktop::composer::UploadState::Completed
    );
    assert!(app.main.chat_pane.message(MessageId(3)).is_some());

    let thumb_path = app
        .decode_message_thumbnail(MessageId(1), ppm(), DecodeLimits::default())
        .await
        .unwrap();
    assert!(thumb_path.exists());
    assert!(app.main.chat_pane.media.get(MessageId(1)).is_some());

    assert!(app.open_photo_viewer_for_message(MessageId(1)));
    assert_eq!(
        app.viewer().unwrap().current().unwrap().message_id,
        MessageId(1)
    );
    assert!(app.viewer_next());
    assert_eq!(
        app.viewer().unwrap().current().unwrap().message_id,
        MessageId(2)
    );
    assert!(app.viewer_previous());
    assert!(app.viewer_zoom_in().unwrap() > 1.0);
    assert!(app.viewer_pan(4.0, -2.0));
    assert!(app.viewer_copy());

    // Mark downloaded path so save-copy works and never auto-opens.
    app.main
        .viewer
        .as_mut()
        .unwrap()
        .set_downloaded_path(thumb_path.to_string_lossy().into_owned());
    let saved = app
        .viewer_save_copy(
            &dir.path().join("saved"),
            "copy.bin",
            CollisionPolicy::SuffixExisting,
        )
        .unwrap();
    assert!(saved.path.exists());
    assert!(app.viewer().unwrap().saved);
    app.viewer_close();
    assert!(app.viewer().is_none());

    app.clear_media_cache().await.unwrap();
    assert!(!path.exists());
    assert!(app.media_cache().unwrap().is_empty());
}

#[tokio::test]
async fn runtime_media_download_and_upload_are_wired_with_fake_backend() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config(&config_path, &config()).unwrap();
    let store = spawn_store_actor(dir.path().join("store.db"), 16).unwrap();
    store.add_account(account(1)).await.unwrap();
    let fake = FakeBackend::new("1");
    let mut runtime_config = RuntimeConfig::new(AccountId("1".into()));
    runtime_config.media_cache_root = dir.path().join("runtime-media");
    let runtime = spawn_runtime(fake.clone(), Some(store.clone()), runtime_config);

    let mut app = App::boot(config_path, vec![account(1)], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());
    app.set_cache_root(dir.path().join("media-cache"));
    assert_eq!(app.screen, Screen::Main);

    fake.push_download(Ok(Some(3)));
    let request_id = app
        .send_command(Command::DownloadMedia {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        })
        .await
        .unwrap();
    let mut finished_path = None;
    for _ in 0..200 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_finished = matches!(&event, Event::DownloadFinished { .. });
            if let Event::DownloadFinished {
                request_id: id,
                path,
            } = &event
            {
                assert_eq!(*id, request_id);
                finished_path = path.clone();
            }
            app.handle_event(event).await;
            if is_finished {
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    let calls = fake.calls();
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::DownloadMedia { .. })));
    let target = dir.path().join("runtime-media").join("peer_10_msg_1.bin");
    assert_eq!(finished_path, Some(target.to_string_lossy().into_owned()));
    assert!(target.exists());

    fake.push_thumbnail(Ok(Some(4)));
    let _request_id = app
        .send_command(Command::DownloadThumbnail {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        })
        .await
        .unwrap();
    let mut thumbnail_path = None;
    for _ in 0..200 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_ready = matches!(&event, Event::ThumbnailReady { .. });
            if let Event::ThumbnailReady {
                peer_id,
                message_id,
                path,
                ..
            } = &event
            {
                assert_eq!(*peer_id, PeerId(10));
                assert_eq!(*message_id, MessageId(1));
                thumbnail_path = Some(path.clone());
            }
            app.handle_event(event).await;
            if is_ready {
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    let thumb_target = dir
        .path()
        .join("runtime-media")
        .join("thumbs")
        .join("peer_10_msg_1.jpg");
    assert_eq!(
        thumbnail_path,
        Some(thumb_target.to_string_lossy().into_owned())
    );
    assert!(thumb_target.exists());
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::DownloadThumbnail { .. })));

    let uploaded = media_message(7);
    fake.push_upload(Ok(uploaded.clone()));
    let request_id = app
        .send_command(Command::UploadFile {
            peer_id: PeerId(10),
            path: dir.path().join("upload.bin").to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let mut saw_upload = false;
    for _ in 0..200 {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_finished = matches!(&event, Event::UploadFinished { .. });
            if let Event::UploadFinished {
                request_id: id,
                message,
            } = &event
            {
                assert_eq!(*id, request_id);
                assert_eq!(message.as_ref().map(|m| m.id), Some(MessageId(7)));
                saw_upload = true;
            }
            app.handle_event(event).await;
            if is_finished {
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    assert!(saw_upload);
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::UploadFile { .. })));

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
}

#[tokio::test]
async fn thumbnail_failures_emit_retryable_and_permanent_events() {
    let dir = TempDir::new().unwrap();
    let fake = FakeBackend::new("1");
    let mut runtime_config = RuntimeConfig::new(AccountId("1".into()));
    runtime_config.media_cache_root = dir.path().join("runtime-media");
    let runtime = spawn_runtime(fake.clone(), None, runtime_config);

    fake.push_thumbnail(Err(ApiError::Network("offline".into())));
    runtime
        .send(Command::DownloadThumbnail {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        })
        .await
        .unwrap();
    let mut retryable = None;
    for _ in 0..400 {
        if let Some(Event::ThumbnailFailed {
            peer_id,
            message_id,
            retryable: value,
            ..
        }) = runtime.try_recv_event().await.unwrap()
        {
            if message_id == MessageId(1) {
                assert_eq!(peer_id, PeerId(10));
                retryable = Some(value);
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(retryable, Some(true));

    fake.push_thumbnail(Ok(None));
    runtime
        .send(Command::DownloadThumbnail {
            peer_id: PeerId(10),
            message_id: MessageId(2),
        })
        .await
        .unwrap();
    let mut retryable = None;
    for _ in 0..400 {
        if let Some(Event::ThumbnailFailed {
            message_id,
            retryable: value,
            ..
        }) = runtime.try_recv_event().await.unwrap()
        {
            if message_id == MessageId(2) {
                retryable = Some(value);
                break;
            }
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(retryable, Some(false));

    runtime.shutdown().await.unwrap();
}

#[test]
fn media_units_cover_decode_limits_and_viewer_navigation() {
    assert!(matches!(
        tgx_desktop::media::parse_image_header(b"bad", &DecodeLimits::default()),
        Err(DecodeError::Unsupported(_))
    ));
    let limits = DecodeLimits {
        max_thumbnail_dimension: 2,
        ..DecodeLimits::default()
    };
    let thumb = tgx_desktop::media::decode_thumbnail(&ppm(), &limits).unwrap();
    assert_eq!(thumb.format, ImageFormat::Ppm);
    assert_eq!((thumb.width, thumb.height), (2, 2));
    let mut viewer = PhotoViewer::open(
        vec![
            ViewerItem {
                message_id: MessageId(1),
                media_id: MediaId("a".into()),
                path: None,
            },
            ViewerItem {
                message_id: MessageId(2),
                media_id: MediaId("b".into()),
                path: Some("/tmp/b".into()),
            },
        ],
        0,
    );
    assert!(viewer.next_item());
    assert!(viewer.can_save());
    assert_eq!(viewer.save_path(), Some("/tmp/b"));
    let _ = decode_thumbnail_off_thread;
    let _ = MediaCache::new(Path::new("/tmp/cache"), "acct", 1024);
}
