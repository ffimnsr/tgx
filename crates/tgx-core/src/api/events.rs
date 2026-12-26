use crate::api::search::{GlobalPeerKind, GlobalSearchFilter, PostsSearchFlood};
use crate::api::ApiError;
use crate::model::{
    AccountId, AccountInfo, AvailableReaction, BotCallbackAnswer, BotCommand, CallId, CallSession,
    ChatFullInfo, ChatStatistics, Dialog, Folder, GroupCallInfo, GroupCallParticipant,
    InlineBotResults, InstantViewPage, InviteInfo, InviteLink, LocalMessageId, Message, MessageId,
    MessageReaction, NewsFeedPage, NewsPosition, Peer, PeerId, ReplyMarkup, RequestId,
    SharedMediaCounts, SharedMediaFilter, SharedMediaPage, StickerCatalog, TranslatedMessage,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    LoggedOut,
    WaitingForCode,
    WaitingForPassword,
    Authorized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
}

/// Normalized events emitted by the Telegram runtime or deterministic fakes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    // Auth
    AuthStateChanged {
        request_id: RequestId,
        state: AuthState,
    },
    CodeSent {
        request_id: RequestId,
        phone: String,
    },
    PasswordRequired {
        request_id: RequestId,
        hint: Option<String>,
    },
    QrLoginToken {
        request_id: RequestId,
        url: String,
        expires_unix: i64,
    },
    EmailRequired {
        request_id: RequestId,
        email_pattern: Option<String>,
    },
    EmailCodeSent {
        request_id: RequestId,
        email_pattern: String,
        length: usize,
    },
    EmailVerified {
        request_id: RequestId,
        email: String,
    },
    LoginCompleted {
        request_id: RequestId,
        account_id: AccountId,
    },
    AuthFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // Accounts
    AccountsLoaded {
        request_id: RequestId,
        accounts: Vec<AccountInfo>,
    },

    // Connection
    ConnectionChanged {
        state: ConnectionState,
    },
    FloodWaitStarted {
        request_id: RequestId,
        seconds: u64,
    },
    Reconnected {
        request_id: RequestId,
    },
    SessionRevoked {
        error: ApiError,
    },

    // Dialogs / history
    DialogsLoaded {
        request_id: RequestId,
        dialogs: Vec<Dialog>,
        #[serde(default)]
        peers: Vec<Peer>,
    },
    FolderListLoaded {
        request_id: RequestId,
        folders: Vec<Folder>,
    },
    HistoryPageLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        messages: Vec<Message>,
        has_more: bool,
    },
    HistoryGapDetected {
        request_id: RequestId,
        peer_id: PeerId,
    },

    // Comments
    CommentsLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        discussion_peer_id: Option<PeerId>,
        discussion_root_id: Option<MessageId>,
        comments: Vec<Message>,
        total_count: Option<u32>,
        has_more: bool,
    },
    CommentsFailed {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        error: ApiError,
    },

    // Messages
    MessageUpserted {
        message: Message,
    },
    MessageEdited {
        message: Message,
    },
    MessageDeleted {
        peer_id: PeerId,
        message_id: MessageId,
    },
    MessageSendAcked {
        local_id: LocalMessageId,
        message: Message,
    },
    MessageSendFailed {
        local_id: LocalMessageId,
        error: ApiError,
    },
    ScheduledMessagesLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        messages: Vec<Message>,
    },
    ScheduledMessagesDeleted {
        request_id: RequestId,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    BotCommandsLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        commands: Vec<BotCommand>,
    },
    InlineBotResultsLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        results: InlineBotResults,
    },
    BotCallbackAnswered {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        answer: BotCallbackAnswer,
    },
    MessageMarkupUpdated {
        peer_id: PeerId,
        message_id: MessageId,
        markup: ReplyMarkup,
    },

    // Presence / read
    UnreadChanged {
        peer_id: PeerId,
        unread_count: u32,
    },
    TypingChanged {
        peer_id: PeerId,
        typing: bool,
    },
    PresenceChanged {
        peer_id: PeerId,
        online: bool,
    },
    ReadReceiptChanged {
        peer_id: PeerId,
        up_to_message_id: MessageId,
    },

    // Media
    DownloadProgress {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        downloaded: u64,
        total: Option<u64>,
    },
    DownloadFinished {
        request_id: RequestId,
        path: Option<String>,
    },
    /// A runtime-cancelled managed download stopped and kept its partial file.
    DownloadStopped {
        request_id: RequestId,
    },
    MediaChunkLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        bytes: Vec<u8>,
        total_size: Option<u64>,
        eof: bool,
    },
    UploadProgress {
        request_id: RequestId,
        uploaded: u64,
        total: u64,
    },
    UploadFinished {
        request_id: RequestId,
        message: Option<Message>,
    },
    ThumbnailReady {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    },
    ThumbnailFailed {
        request_id: RequestId,
        peer_id: PeerId,
        message_id: MessageId,
        retryable: bool,
    },

    // Tools: translation, Instant View, stickers
    MessagesTranslated {
        request_id: RequestId,
        peer_id: PeerId,
        translations: Vec<TranslatedMessage>,
    },
    MessageTranslationFailed {
        request_id: RequestId,
        peer_id: PeerId,
        error: ApiError,
    },
    InstantViewLoaded {
        request_id: RequestId,
        page: InstantViewPage,
    },
    InstantViewFailed {
        request_id: RequestId,
        error: ApiError,
    },
    StickerCatalogLoaded {
        request_id: RequestId,
        catalog: StickerCatalog,
    },
    StickerCatalogFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // Reactions (TD-404)
    MessageReactionsUpdated {
        peer_id: PeerId,
        message_id: MessageId,
        reactions: Vec<MessageReaction>,
    },
    AvailableReactionsLoaded {
        request_id: RequestId,
        reactions: Vec<AvailableReaction>,
    },
    AvailableReactionsFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // Contacts, invite links, group creation (TD-416)
    ContactsLoaded {
        request_id: RequestId,
        contacts: Vec<Peer>,
    },
    PeerResolved {
        request_id: RequestId,
        username: String,
        peer: Option<Peer>,
    },
    BlockedPeersLoaded {
        request_id: RequestId,
        peers: Vec<Peer>,
    },
    ContactsFailed {
        request_id: RequestId,
        error: ApiError,
    },
    ChatCreated {
        request_id: RequestId,
        peer: Peer,
    },
    InviteLinkExported {
        request_id: RequestId,
        peer_id: PeerId,
        link: InviteLink,
    },
    InviteLinkChecked {
        request_id: RequestId,
        info: InviteInfo,
    },
    InviteLinkJoined {
        request_id: RequestId,
        info: InviteInfo,
    },
    InviteLinkFailed {
        request_id: RequestId,
        error: ApiError,
    },
    ChatJoined {
        request_id: RequestId,
        peer_id: PeerId,
        as_news: bool,
    },
    ChatJoinFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // Chat administration, statistics, moderation (TD-417)
    ChatAdminLoaded {
        request_id: RequestId,
        info: ChatFullInfo,
    },
    ChatAdminUpdated {
        request_id: RequestId,
        info: ChatFullInfo,
    },
    ChatAdminFailed {
        request_id: RequestId,
        error: ApiError,
    },
    ChatStatisticsLoaded {
        request_id: RequestId,
        statistics: ChatStatistics,
    },
    ChatStatisticsFailed {
        request_id: RequestId,
        error: ApiError,
    },
    SharedMediaCountsLoaded {
        request_id: RequestId,
        counts: SharedMediaCounts,
    },
    SharedMediaCountsFailed {
        request_id: RequestId,
        error: ApiError,
    },
    SharedMediaLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        page: SharedMediaPage,
    },
    SharedMediaFailed {
        request_id: RequestId,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        error: ApiError,
    },
    ChatLeft {
        request_id: RequestId,
        peer_id: PeerId,
    },

    // Calls, group calls, screen sharing, and WebRTC (TD-405)
    CallUpdated {
        call: CallSession,
    },
    CallSignalingData {
        call_id: CallId,
        data: Vec<u8>,
    },
    CallFailed {
        #[serde(default)]
        request_id: Option<RequestId>,
        #[serde(default)]
        call_id: Option<CallId>,
        error: ApiError,
    },
    GroupCallLoaded {
        request_id: RequestId,
        peer_id: PeerId,
        call: Option<GroupCallInfo>,
        participants: Vec<GroupCallParticipant>,
    },
    GroupCallUpdated {
        peer_id: PeerId,
        call: GroupCallInfo,
    },
    GroupCallParticipantsUpdated {
        peer_id: PeerId,
        participants: Vec<GroupCallParticipant>,
        version: i32,
    },
    GroupCallConnectionUpdated {
        peer_id: PeerId,
        presentation: bool,
        params: String,
    },
    GroupCallJoined {
        request_id: RequestId,
        peer_id: PeerId,
        params: Option<String>,
    },
    GroupCallLeft {
        request_id: RequestId,
        peer_id: PeerId,
    },
    GroupCallFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // News
    NewsFeedLoaded {
        request_id: RequestId,
        page: NewsFeedPage,
    },
    NewsReadMarked {
        request_id: RequestId,
        position: NewsPosition,
    },
    NewsFeedFailed {
        request_id: RequestId,
        error: ApiError,
    },

    // Other
    SearchResults {
        request_id: RequestId,
        query: String,
        messages: Vec<Message>,
    },
    GlobalSearchResults {
        request_id: RequestId,
        query: String,
        filter: GlobalSearchFilter,
        messages: Vec<Message>,
        peers: Vec<Peer>,
    },
    GlobalPeersLoaded {
        request_id: RequestId,
        query: String,
        kind: GlobalPeerKind,
        peers: Vec<Peer>,
    },
    GlobalPostsSearchState {
        request_id: RequestId,
        query: String,
        state: Option<PostsSearchFlood>,
    },
    SelfUpdated {
        peer: Peer,
    },
    PeerUpdated {
        peer: Peer,
    },
    DialogPreviewUpdated {
        peer_id: PeerId,
        preview: String,
    },
    SessionListUpdated {
        request_id: RequestId,
        session_ids: Vec<String>,
    },
    Error {
        request_id: Option<RequestId>,
        error: ApiError,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_event_serialization_roundtrip() {
        let event = Event::HistoryPageLoaded {
            request_id: RequestId(1),
            peer_id: PeerId(2),
            messages: Vec::new(),
            has_more: true,
        };
        let json = serde_json::to_string(&event).unwrap();
        let decoded: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, event);
    }

    #[test]
    fn test_connection_event_roundtrip() {
        let event = Event::ConnectionChanged {
            state: ConnectionState::Reconnecting,
        };
        let json = serde_json::to_string(&event).unwrap();
        let decoded: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, event);
    }

    #[test]
    fn test_shared_media_event_roundtrip() {
        let event = Event::SharedMediaLoaded {
            request_id: RequestId(1),
            peer_id: PeerId(2),
            filter: SharedMediaFilter::Videos,
            page: SharedMediaPage {
                messages: Vec::new(),
                total: 12,
                next_offset_id: Some(MessageId(7)),
            },
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), event);
    }
}
