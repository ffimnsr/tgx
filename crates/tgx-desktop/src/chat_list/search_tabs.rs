//! Search category tabs mirroring Telegram Desktop's dialog search suggestions.

use tgx_core::api::{GlobalPeerKind, GlobalSearchFilter};
use tgx_core::model::{MediaKind, Message, Peer, PeerKind};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatSearchTab {
    Chats,
    Channels,
    Apps,
    Posts,
    Photos,
    Videos,
    Downloads,
    Links,
    Files,
    Music,
    Voice,
}

impl ChatSearchTab {
    pub const ALL: &'static [ChatSearchTab] = &[
        Self::Chats,
        Self::Channels,
        Self::Apps,
        Self::Posts,
        Self::Photos,
        Self::Videos,
        Self::Downloads,
        Self::Links,
        Self::Files,
        Self::Music,
        Self::Voice,
    ];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Chats => MessageKey::MainSearchTabChats,
            Self::Channels => MessageKey::MainSearchTabChannels,
            Self::Apps => MessageKey::MainSearchTabApps,
            Self::Posts => MessageKey::MainSearchTabPosts,
            Self::Photos => MessageKey::MainSearchTabPhotos,
            Self::Videos => MessageKey::MainSearchTabVideos,
            Self::Downloads => MessageKey::MainSearchTabDownloads,
            Self::Links => MessageKey::MainSearchTabLinks,
            Self::Files => MessageKey::MainSearchTabFiles,
            Self::Music => MessageKey::MainSearchTabMusic,
            Self::Voice => MessageKey::MainSearchTabVoice,
        }
    }

    /// Tabs backed by matching chat/dialog rows instead of message hits.
    pub fn is_dialog_tab(self) -> bool {
        matches!(self, Self::Chats | Self::Channels | Self::Apps)
    }

    /// Tabs backed by message search hits (posts, media, files, etc.).
    pub fn is_message_tab(self) -> bool {
        !self.is_dialog_tab()
    }
}

/// Whether a dialog row belongs to the selected search category.
pub fn dialog_matches_search_tab(tab: ChatSearchTab, peer: Option<&Peer>) -> bool {
    match tab {
        ChatSearchTab::Chats => true,
        ChatSearchTab::Channels => matches!(peer.map(|peer| peer.kind), Some(PeerKind::Channel)),
        ChatSearchTab::Apps => matches!(peer.map(|peer| peer.kind), Some(PeerKind::Bot)),
        _ => false,
    }
}

/// Global peer search family used by the selected tab.
pub fn global_peer_kind_for_tab(tab: ChatSearchTab) -> Option<GlobalPeerKind> {
    match tab {
        ChatSearchTab::Chats => Some(GlobalPeerKind::All),
        ChatSearchTab::Channels => Some(GlobalPeerKind::Channels),
        ChatSearchTab::Apps => Some(GlobalPeerKind::Bots),
        _ => None,
    }
}

/// Global message filter used by the selected tab.
pub fn global_message_filter_for_tab(tab: ChatSearchTab) -> Option<GlobalSearchFilter> {
    match tab {
        ChatSearchTab::Chats => Some(GlobalSearchFilter::All),
        ChatSearchTab::Channels => Some(GlobalSearchFilter::BroadcastsOnly),
        ChatSearchTab::Posts => Some(GlobalSearchFilter::Posts),
        ChatSearchTab::Photos => Some(GlobalSearchFilter::Photos),
        ChatSearchTab::Videos => Some(GlobalSearchFilter::Videos),
        ChatSearchTab::Links => Some(GlobalSearchFilter::Links),
        ChatSearchTab::Files => Some(GlobalSearchFilter::Files),
        ChatSearchTab::Music => Some(GlobalSearchFilter::Music),
        ChatSearchTab::Voice => Some(GlobalSearchFilter::Voice),
        ChatSearchTab::Apps | ChatSearchTab::Downloads => None,
    }
}

/// Whether a message search hit belongs to the selected search category.
pub fn message_matches_search_tab(
    tab: ChatSearchTab,
    message: &Message,
    peer: Option<&Peer>,
) -> bool {
    let media_kind = message.media.as_ref().map(|media| media.kind);
    match tab {
        ChatSearchTab::Chats => true,
        ChatSearchTab::Channels | ChatSearchTab::Posts => {
            matches!(peer.map(|peer| peer.kind), Some(PeerKind::Channel))
        }
        ChatSearchTab::Apps => matches!(peer.map(|peer| peer.kind), Some(PeerKind::Bot)),
        ChatSearchTab::Photos => media_kind == Some(MediaKind::Photo),
        ChatSearchTab::Videos => matches!(
            media_kind,
            Some(MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote)
        ),
        ChatSearchTab::Downloads => message
            .media
            .as_ref()
            .is_some_and(|media| media.downloadable),
        ChatSearchTab::Links => media_kind == Some(MediaKind::Link) || message_has_link(message),
        ChatSearchTab::Files => media_kind == Some(MediaKind::Document),
        ChatSearchTab::Music => media_kind == Some(MediaKind::Audio),
        ChatSearchTab::Voice => matches!(media_kind, Some(MediaKind::Voice | MediaKind::VideoNote)),
    }
}

fn message_has_link(message: &Message) -> bool {
    if message
        .entities
        .iter()
        .any(|entity| entity.kind == "text_link" || entity.kind == "url" || entity.url.is_some())
    {
        return true;
    }
    message.text.split_whitespace().any(looks_like_url)
}

fn looks_like_url(word: &str) -> bool {
    let trimmed = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("t.me/")
        || lower.starts_with("www.t.me/")
        || lower.starts_with("telegram.me/")
        || lower.starts_with("telegram.dog/")
        || lower.starts_with("tg://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Media, MediaId, MessageEntity, MessageId, PeerId, SendState};

    fn peer(kind: PeerKind) -> Peer {
        Peer {
            id: PeerId(1),
            kind,
            username: None,
            display_name: "Peer".to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn message(media: Option<MediaKind>, detectable: bool, text: &str) -> Message {
        Message {
            id: MessageId(1),
            peer_id: PeerId(1),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: media.map(|kind| Media {
                id: MediaId("media:1".to_string()),
                kind,
                mime_type: None,
                size: None,
                file_name: None,
                width: None,
                height: None,
                duration: None,
                downloadable: detectable,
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

    #[test]
    fn dialog_tabs_filter_by_peer_kind() {
        assert!(dialog_matches_search_tab(ChatSearchTab::Chats, None));
        assert!(dialog_matches_search_tab(
            ChatSearchTab::Chats,
            Some(&peer(PeerKind::User))
        ));
        assert!(dialog_matches_search_tab(
            ChatSearchTab::Channels,
            Some(&peer(PeerKind::Channel))
        ));
        assert!(!dialog_matches_search_tab(
            ChatSearchTab::Channels,
            Some(&peer(PeerKind::Supergroup))
        ));
        assert!(dialog_matches_search_tab(
            ChatSearchTab::Apps,
            Some(&peer(PeerKind::Bot))
        ));
        assert!(!dialog_matches_search_tab(
            ChatSearchTab::Apps,
            Some(&peer(PeerKind::User))
        ));
        // Content tabs never render dialog rows.
        assert!(!dialog_matches_search_tab(
            ChatSearchTab::Photos,
            Some(&peer(PeerKind::Channel))
        ));
    }

    #[test]
    fn message_tabs_filter_by_media_kind_and_links() {
        let channel = peer(PeerKind::Channel);
        let user = peer(PeerKind::User);

        assert!(message_matches_search_tab(
            ChatSearchTab::Posts,
            &message(None, false, "post"),
            Some(&channel)
        ));
        assert!(!message_matches_search_tab(
            ChatSearchTab::Posts,
            &message(None, false, "post"),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Photos,
            &message(Some(MediaKind::Photo), true, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Videos,
            &message(Some(MediaKind::VideoNote), false, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Downloads,
            &message(Some(MediaKind::Document), true, ""),
            Some(&user)
        ));
        assert!(!message_matches_search_tab(
            ChatSearchTab::Downloads,
            &message(Some(MediaKind::Document), false, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Files,
            &message(Some(MediaKind::Document), false, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Music,
            &message(Some(MediaKind::Audio), false, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Voice,
            &message(Some(MediaKind::Voice), false, ""),
            Some(&user)
        ));
        assert!(message_matches_search_tab(
            ChatSearchTab::Links,
            &message(None, false, "see https://t.me/alice/42"),
            Some(&user)
        ));
        assert!(!message_matches_search_tab(
            ChatSearchTab::Links,
            &message(None, false, "no link here"),
            Some(&user)
        ));

        let mut entity_link = message(None, false, "click");
        entity_link.entities = vec![MessageEntity {
            kind: "text_link".to_string(),
            offset: 0,
            length: 5,
            url: Some("https://example.com".to_string()),
            document_id: None,
        }];
        assert!(message_matches_search_tab(
            ChatSearchTab::Links,
            &entity_link,
            Some(&user)
        ));
    }

    #[test]
    fn every_tab_has_distinct_label_and_all_tab_order_mirrors_tdesktop() {
        let mut keys = std::collections::HashSet::new();
        for tab in ChatSearchTab::ALL {
            assert!(keys.insert(tab.label_key()));
        }
        assert_eq!(ChatSearchTab::ALL.len(), 11);
        assert_eq!(ChatSearchTab::ALL[0], ChatSearchTab::Chats);
        assert_eq!(ChatSearchTab::ALL[10], ChatSearchTab::Voice);
    }
}
