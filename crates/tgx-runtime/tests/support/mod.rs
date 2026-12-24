#![allow(dead_code)]

use std::path::PathBuf;

use tgx_core::api::Event;
use tgx_core::model::{
    Dialog, Folder, FolderId, FolderRule, Message, MessageId, Peer, PeerId, PeerKind, SendState,
};
use tgx_runtime::RuntimeHandle;
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::{spawn_store_actor, StoreHandle};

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

pub fn dialog(peer_id: i64, unread: u32, last_message_id: i32) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: None,
        pinned: false,
        unread_count: unread,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: Some(MessageId(last_message_id)),
        last_message_date: Some(100),
        mute_until: None,
        sort_key: 100,
    }
}

pub fn message(peer_id: i64, id: i32, text: &str) -> Message {
    message_at(peer_id, id, id as i64, text)
}

pub fn message_at(peer_id: i64, id: i32, date: i64, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(peer_id),
        sender_id: Some(PeerId(peer_id)),
        date,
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

pub fn folder(id: i32, title: &str, peer_ids: &[i64]) -> Folder {
    Folder {
        id: FolderId(id),
        title: title.to_string(),
        emoticon: None,
        order: 0,
        rules: peer_ids
            .iter()
            .map(|peer_id| FolderRule {
                kind: "peer".to_string(),
                value: peer_id.to_string(),
                include: true,
            })
            .collect(),
    }
}

pub fn account_record(account_id: i64, label: &str) -> AccountRecord {
    AccountRecord {
        account_id,
        label: label.to_string(),
        phone: None,
        user_id: Some(account_id),
        is_active: false,
        sort_order: account_id,
    }
}

pub fn temp_store(dir: &std::path::Path, name: &str) -> StoreHandle {
    let path: PathBuf = dir.join(format!("{}.db", name));
    spawn_store_actor(path, 32).expect("store actor")
}

pub async fn recv_matching(handle: &RuntimeHandle, predicate: impl Fn(&Event) -> bool) -> Event {
    loop {
        let event = handle.recv_event().await.expect("runtime event");
        if predicate(&event) {
            return event;
        }
    }
}
