//! Focused desktop download-manager integration tests.

use tgx_core::api::{Event, RequestId};
use tgx_core::model::{
    Media, MediaId, MediaKind, Message as CoreMessage, MessageId, PeerId, SendState,
};
use tgx_desktop::download_manager::DownloadStatus;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{MediaPhase, MessageContextAction};
use tgx_desktop::Screen;

use super::*;

fn media_message(peer_id: PeerId, message_id: MessageId) -> CoreMessage {
    CoreMessage {
        id: message_id,
        peer_id,
        sender_id: Some(peer_id),
        date: 1_700_000_000,
        edit_date: None,
        text: "attachment".into(),
        entities: Vec::new(),
        media: Some(Media {
            id: MediaId("doc:1".into()),
            kind: MediaKind::Document,
            mime_type: Some("application/pdf".into()),
            size: Some(100),
            file_name: Some("report.pdf".into()),
            width: None,
            height: None,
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

pub(super) fn test_desktop(
    dir: &tempfile::TempDir,
    peer_id: PeerId,
    message: CoreMessage,
) -> Desktop {
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    app.storage
        .set_download_dir(dir.path().join("downloads").to_string_lossy().into_owned());
    app.main.chat_pane.select(peer_id);
    let message_id = message.id;
    let _ = app
        .main
        .chat_pane
        .apply_history_page_has_more(peer_id, vec![message], false);
    app.main.chat_pane.media.seed(
        &app.main
            .chat_pane
            .messages
            .iter()
            .filter(|message| message.id == message_id)
            .cloned()
            .collect::<Vec<_>>(),
    );
    Desktop {
        app: Some(app),
        paths: DesktopPaths {
            config_path: dir.path().join("config.toml"),
            db_path: dir.path().join("store.db"),
            session_path: dir.path().join("session"),
            cache_root: None,
        },
        message_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        message_items: Vec::new(),
        message_index: HashMap::new(),
        comment_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        comment_items: Vec::new(),
        last_comment_revision: 0,
        last_comment_origin: None,
        last_comment_peers_revision: 0,
        applied_comment_scroll_offset: 0.0,
        comment_scroll_targets: Vec::new(),
        comment_stick_bottom: true,
        last_render_revision: 0,
        last_non_append_revision: 0,
        last_peers_revision: 0,
        cached_message_count: 0,
        applied_scroll_offset: 0.0,
        programmatic_scroll_targets: Vec::new(),
        scroll_thumb_deadline: None,
        shimmer_frame: 0,
        last_chat: None,
        last_first_message: None,
        last_screen: None,
        window_height: INITIAL_WINDOW_HEIGHT,
        runtime_starting: false,
        status_error: None,
        closing: false,
        drawer_accounts_open: false,
        settings_home: false,
        info_tab: InfoTab::Media,
        player: tgx_desktop::media::MediaPlaybackController::new(),
        voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
        call_rtc: Default::default(),
        media_viewer_open: false,
        video_frame_handle: None,
        selectable_text: Default::default(),
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    }
}

#[test]
fn context_menu_download_enqueues_manager_and_completion_updates_media_bubble() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerId(77);
    let message_id = MessageId(4);
    let mut desktop = test_desktop(&dir, peer, media_message(peer, message_id));

    let _ = desktop.update(Message::RunMessageContextAction(
        message_id,
        MessageContextAction::Download,
    ));
    let manager = &desktop.app().unwrap().main.downloads.manager;
    assert_eq!(manager.items().len(), 1);
    let item = manager.items()[0].clone();
    assert_eq!(item.status, DownloadStatus::Queued);
    assert_eq!(item.file_name, "report.pdf");
    assert_eq!(
        item.target_path.parent(),
        Some(dir.path().join("downloads").as_path())
    );
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .active_media_state(message_id)
            .unwrap()
            .phase,
        MediaPhase::Placeholder
    );

    let request_id = RequestId(41);
    {
        let app = desktop.app.as_mut().unwrap();
        assert!(app.main.downloads.manager.note_started(item.id, request_id));
        app.main
            .note_active_download_request(request_id, message_id);
    }
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .active_media_state(message_id)
            .unwrap()
            .phase,
        MediaPhase::Downloading {
            downloaded: 0,
            total: Some(100)
        }
    );
    let _ = desktop.handle_download_manager_runtime_events(&[Event::DownloadProgress {
        request_id,
        peer_id: peer,
        message_id,
        downloaded: 60,
        total: Some(100),
    }]);
    let updated = desktop
        .app()
        .unwrap()
        .main
        .downloads
        .manager
        .get(item.id)
        .unwrap()
        .clone();
    assert_eq!(updated.downloaded_bytes, 60);

    std::fs::create_dir_all(item.target_path.parent().unwrap()).unwrap();
    std::fs::write(&item.target_path, vec![3u8; 100]).unwrap();
    let _ = desktop.handle_download_manager_runtime_events(&[Event::DownloadFinished {
        request_id,
        path: Some(item.target_path.to_string_lossy().into_owned()),
    }]);
    let app = desktop.app().unwrap();
    assert_eq!(
        app.main.downloads.manager.get(item.id).unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(
        app.main.active_media_state(message_id).unwrap().phase,
        MediaPhase::Downloaded {
            path: item.target_path.to_string_lossy().into_owned()
        }
    );
}

#[test]
fn download_click_pushes_feedback_toast_and_syncs_message_bubble() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerId(96);
    let message_id = MessageId(16);
    let mut desktop = test_desktop(&dir, peer, media_message(peer, message_id));
    assert!(desktop.message_items().is_empty());

    let _ = desktop.update(Message::DownloadMedia(message_id));
    let app = desktop.app().unwrap();
    assert_eq!(
        app.main.downloads.manager.items()[0].status,
        DownloadStatus::Queued
    );
    assert!(app.toasts.toasts().any(|toast| {
        toast.message == tgx_desktop::toast::ToastMessage::Key(MessageKey::MainMediaDownloadQueued)
    }));
    assert!(!desktop.message_items().is_empty());

    let id = app.main.downloads.manager.items()[0].id;
    let app = desktop.app.as_mut().unwrap();
    assert!(app.main.downloads.manager.note_started(id, RequestId(81)));
    let _ = desktop.update(Message::DownloadMedia(message_id));
    assert!(desktop.app().unwrap().toasts.toasts().any(|toast| {
        toast.message
            == tgx_desktop::toast::ToastMessage::Key(MessageKey::MainMediaDownloadInProgress)
    }));
}

#[test]
fn pause_stop_and_resume_sequence_updates_manager_statuses() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerId(88);
    let message_id = MessageId(9);
    let mut desktop = test_desktop(&dir, peer, media_message(peer, message_id));
    let _ = desktop.update(Message::DownloadMedia(message_id));
    let id = desktop.app().unwrap().main.downloads.manager.items()[0].id;
    let request_id = RequestId(55);
    {
        let app = desktop.app.as_mut().unwrap();
        assert!(app.main.downloads.manager.note_started(id, request_id));
    }
    let _ = desktop.handle_download_manager_message(Message::DownloadPause(id));
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .downloads
            .manager
            .get(id)
            .unwrap()
            .status,
        DownloadStatus::Stopping
    );
    let _ =
        desktop.handle_download_manager_runtime_events(&[Event::DownloadStopped { request_id }]);
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .downloads
            .manager
            .get(id)
            .unwrap()
            .status,
        DownloadStatus::Paused
    );
    let _ = desktop.handle_download_manager_message(Message::DownloadStart(id));
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .downloads
            .manager
            .get(id)
            .unwrap()
            .status,
        DownloadStatus::Queued
    );
}

#[test]
fn stopping_or_removing_active_download_resets_chat_media_bubble() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerId(91);
    let message_id = MessageId(12);
    let mut desktop = test_desktop(&dir, peer, media_message(peer, message_id));
    let _ = desktop.update(Message::DownloadMedia(message_id));
    let id = desktop.app().unwrap().main.downloads.manager.items()[0].id;
    let request_id = RequestId(77);
    {
        let app = desktop.app.as_mut().unwrap();
        assert!(app.main.downloads.manager.note_started(id, request_id));
        app.main
            .note_active_download_request(request_id, message_id);
    }
    assert!(desktop
        .app()
        .unwrap()
        .main
        .active_media_state(message_id)
        .unwrap()
        .is_downloading());

    let _ = desktop.handle_download_manager_message(Message::DownloadPause(id));
    let _ =
        desktop.handle_download_manager_runtime_events(&[Event::DownloadStopped { request_id }]);
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .active_media_state(message_id)
            .unwrap()
            .phase,
        MediaPhase::Placeholder
    );

    // Restart and remove while downloading — bubble must reset immediately.
    let _ = desktop.handle_download_manager_message(Message::DownloadStart(id));
    let request_id_2 = RequestId(78);
    {
        let app = desktop.app.as_mut().unwrap();
        assert!(app.main.downloads.manager.note_started(id, request_id_2));
        app.main
            .note_active_download_request(request_id_2, message_id);
    }
    let _ = desktop.handle_download_manager_message(Message::DownloadRemove(id));
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .active_media_state(message_id)
            .unwrap()
            .phase,
        MediaPhase::Placeholder
    );
}

#[test]
fn filter_bulk_actions_and_location_reset_messages_update_state() {
    let dir = tempfile::tempdir().unwrap();
    let peer = PeerId(95);
    let message_id = MessageId(15);
    let mut desktop = test_desktop(&dir, peer, media_message(peer, message_id));
    let _ = desktop.update(Message::DownloadMedia(message_id));
    let id = desktop.app().unwrap().main.downloads.manager.items()[0].id;

    let _ = desktop.handle_download_manager_message(Message::DownloadSetFilter(
        tgx_desktop::download_manager::DownloadFilter::Active,
    ));
    assert_eq!(
        desktop.app().unwrap().main.downloads.filter,
        tgx_desktop::download_manager::DownloadFilter::Active
    );

    let _ = desktop.handle_download_manager_message(Message::DownloadPauseAll);
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .downloads
            .manager
            .get(id)
            .unwrap()
            .status,
        DownloadStatus::Paused
    );

    let _ = desktop.handle_download_manager_message(Message::DownloadResumeAll);
    assert_eq!(
        desktop
            .app()
            .unwrap()
            .main
            .downloads
            .manager
            .get(id)
            .unwrap()
            .status,
        DownloadStatus::Queued
    );

    let _ = desktop.handle_download_manager_message(Message::DownloadChangeDefaultLocation);
    let _ = desktop.handle_download_manager_message(Message::DownloadResetDefaultLocation);
    let editor = desktop
        .app()
        .unwrap()
        .main
        .downloads
        .location_editor
        .as_ref()
        .unwrap();
    assert_eq!(
        editor.value,
        tgx_desktop::download_manager::default_download_dir()
            .to_string_lossy()
            .as_ref()
    );
}
