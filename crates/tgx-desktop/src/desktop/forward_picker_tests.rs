use tgx_core::model::{AccountId, Dialog, MessageId, Peer, PeerId, PeerKind};
use tgx_desktop::forward_picker::SAVED_MESSAGES_TITLE;
use tgx_desktop::Screen;
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

use super::*;

fn peer(peer_id: i64, name: &str) -> Peer {
    Peer {
        id: PeerId(peer_id),
        kind: PeerKind::User,
        username: None,
        display_name: name.to_string(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    }
}

fn dialog(peer_id: i64, sort_key: i64) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: None,
        pinned: false,
        unread_count: 0,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: None,
        last_message_date: None,
        mute_until: None,
        sort_key,
    }
}

#[tokio::test]
async fn forward_picker_opens_filters_and_forwards_to_saved_messages() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("config.toml"));
    app.screen = Screen::Main;
    app.self_peer = Some(peer(777, "Me"));
    app.main.chat_pane.select(PeerId(10));
    app.main.chat_pane.selection.enter(MessageId(5));
    let mut dialogs = vec![dialog(10, 100), dialog(11, 90)];
    let mut peers = vec![peer(10, "Alice"), peer(11, "Bob")];
    for id in 12..60 {
        dialogs.push(dialog(id, 100 - id));
        peers.push(peer(id, &format!("Chat {id}")));
    }
    app.main.chat_list.apply_dialogs(dialogs, peers);

    let fake = FakeBackend::new("777");
    fake.push_forward(Ok(Vec::new()));
    let handle = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("777".into())),
    );
    app.attach_runtime(handle.clone());
    let paths = DesktopPaths {
        config_path: dir.path().join("config.toml"),
        db_path: dir.path().join("store.db"),
        session_path: dir.path().join("session"),
        cache_root: None,
    };
    let mut desktop = Desktop::new_detached(app, paths, 720);

    let _ = desktop.update(Message::ForwardSelectedMessages);
    {
        let picker = desktop.forward_picker.as_ref().expect("picker opened");
        assert_eq!(picker.message_count(), 1);
        let app = desktop.app().unwrap();
        let targets = picker.targets(
            &app.main.chat_list,
            app.self_peer.as_ref(),
            app.main.chat_pane.self_peer_id,
        );
        assert_eq!(targets.len(), 51);
        assert!(targets[0].is_saved_messages);
        assert_eq!(targets[0].title, SAVED_MESSAGES_TITLE);
    }

    let _ = desktop.update(Message::ForwardPickerScrolled(120.0));
    assert_eq!(
        desktop.forward_picker.as_ref().unwrap().scroll_offset(),
        120.0
    );
    let _ = desktop.update(Message::ForwardPickerQuery("saved".to_string()));
    {
        let picker = desktop.forward_picker.as_ref().unwrap();
        assert_eq!(picker.query(), "saved");
        assert_eq!(picker.scroll_offset(), 0.0);
    }

    let _ = desktop.update(Message::ConfirmForwardTo(PeerId(777)));
    handle.barrier().await.unwrap();

    assert!(desktop.forward_picker.is_none());
    assert!(!desktop.app().unwrap().main.chat_pane.selection.active);
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::ForwardMessages {
            from_peer: PeerId(10),
            to_peer: PeerId(777),
            message_ids,
        } if message_ids == &vec![MessageId(5)]
    )));
    handle.shutdown().await.unwrap();
}
