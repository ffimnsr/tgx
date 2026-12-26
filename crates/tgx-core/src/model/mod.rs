pub mod account;
pub mod bots;
pub mod call;
pub mod community;
pub mod dialog;
pub mod folder;
pub mod ids;
pub mod media;
pub mod message;
pub mod news;
pub mod peer;
pub mod shared_media;
pub mod tools;
pub mod voice;

pub use account::AccountInfo;
pub use bots::{
    BotCallbackAnswer, BotCommand, InlineBotResult, InlineBotResults, KeyboardButton, ReplyMarkup,
};
pub use call::{
    CallConnection, CallDirection, CallDiscardReason, CallMediaKind, CallProtocol, CallSession,
    CallState, GroupCallConnection, GroupCallInfo, GroupCallParticipant, GroupCallParticipantEdit,
    GroupCallRef,
};
pub use community::{
    apply_reaction_choice, AvailableReaction, ChatAdminRights, ChatFullInfo, ChatMember,
    ChatMemberRole, ChatStatistics, InviteInfo, InviteLink, MessageReaction, ReactionKind,
    StatEntry, StatMetric,
};
pub use dialog::Dialog;
pub use folder::{dialog_matches_folder, is_archive_folder, Folder, FolderRule};
pub use ids::{AccountId, CallId, FolderId, LocalMessageId, MediaId, MessageId, PeerId, RequestId};
pub use media::{Media, MediaKind};
pub use message::{Message, MessageComments, MessageEntity, SendState};
pub use news::{NewsFeedPage, NewsFeedType, NewsPosition, NewsPost};
pub use peer::{ChatSendPermissions, Peer, PeerKind, PeerMembership};
pub use shared_media::{SharedMediaCounts, SharedMediaFilter, SharedMediaPage};
pub use tools::{
    InstantViewArticle, InstantViewBlock, InstantViewPage, Sticker, StickerCatalog, StickerSet,
    StickerSetKind, TranslatedMessage,
};
pub use voice::{pcm_s16_le_peaks, VoiceWaveform, MAX_WAVEFORM_BARS, MAX_WAVEFORM_VALUE};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_peer_serialization_roundtrip() {
        let peer = Peer {
            id: PeerId(100),
            kind: PeerKind::User,
            username: Some("alice".to_string()),
            display_name: "Alice".to_string(),
            phone: None,
            avatar_ref: Some("avatar-1".to_string()),
            send_permissions: None,
        };
        let json = serde_json::to_string(&peer).unwrap();
        let decoded: Peer = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, peer);
    }

    #[test]
    fn test_dialog_serialization_roundtrip() {
        let dialog = Dialog {
            peer_id: PeerId(42),
            folder_id: Some(FolderId(1)),
            pinned: true,
            unread_count: 3,
            read_inbox_max_id: 10,
            read_outbox_max_id: 9,
            last_message_id: Some(MessageId(11)),
            last_message_date: Some(1_700_000_000),
            mute_until: None,
            sort_key: 11,
        };
        let json = serde_json::to_string(&dialog).unwrap();
        let decoded: Dialog = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, dialog);
    }

    #[test]
    fn test_message_media_folder_serialization_roundtrip() {
        let message = Message {
            id: MessageId(7),
            peer_id: PeerId(42),
            sender_id: Some(PeerId(100)),
            date: 1_700_000_000,
            edit_date: Some(1_700_000_100),
            text: "hello".to_string(),
            entities: vec![MessageEntity {
                kind: "bold".to_string(),
                offset: 0,
                length: 5,
                url: None,
                document_id: None,
            }],
            media: Some(Media {
                id: MediaId("m-1".to_string()),
                kind: MediaKind::Photo,
                mime_type: Some("image/jpeg".to_string()),
                size: Some(1024),
                file_name: Some("photo.jpg".to_string()),
                width: Some(640),
                height: Some(480),
                duration: None,
                downloadable: true,
                waveform: None,
            }),
            reply_to_message_id: Some(MessageId(5)),
            grouped_id: Some(77),
            forward_from: Some("Channel".to_string()),
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Pending,
            local_id: Some(LocalMessageId("local-1".to_string())),
        };
        let json = serde_json::to_string(&message).unwrap();
        let decoded: Message = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, message);

        let folder = Folder {
            id: FolderId(2),
            title: "Work".to_string(),
            emoticon: Some("💼".to_string()),
            order: 1,
            rules: vec![FolderRule {
                kind: "peer".to_string(),
                value: "42".to_string(),
                include: true,
            }],
        };
        let json = serde_json::to_string(&folder).unwrap();
        let decoded: Folder = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, folder);
    }

    #[test]
    fn test_defaults_for_missing_optional_fields() {
        let peer: Peer = serde_json::from_str(r#"{"id":1,"display_name":"x"}"#).unwrap();
        assert_eq!(peer.kind, PeerKind::Unknown);
        let message: Message = serde_json::from_str(r#"{"id":1,"peer_id":2,"date":3}"#).unwrap();
        assert_eq!(message.send_state, SendState::Sent);
        assert!(message.entities.is_empty());
    }

    #[test]
    fn effective_send_permissions_are_fail_closed_for_channels() {
        let mut peer = Peer {
            id: PeerId(1),
            kind: PeerKind::Channel,
            username: None,
            display_name: "News".to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        assert_eq!(
            peer.effective_send_permissions(),
            ChatSendPermissions::none()
        );
        peer.send_permissions = Some(ChatSendPermissions::allow_all());
        assert_eq!(
            peer.effective_send_permissions(),
            ChatSendPermissions::allow_all()
        );

        peer.kind = PeerKind::Supergroup;
        peer.send_permissions = None;
        assert_eq!(
            peer.effective_send_permissions(),
            ChatSendPermissions::allow_all()
        );
        peer.send_permissions = Some(ChatSendPermissions::none());
        assert_eq!(
            peer.effective_send_permissions(),
            ChatSendPermissions::none()
        );
    }

    #[test]
    fn test_request_id_serialization() {
        let id = RequestId(9);
        assert_eq!(serde_json::to_string(&id).unwrap(), "9");
        let decoded: RequestId = serde_json::from_str("9").unwrap();
        assert_eq!(decoded, id);
    }
}
