use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tgx_core::api::{
    ApiError, GlobalPeerKind, GlobalSearchFilter, HistoryDirection, PostsSearchFlood, SearchPage,
};
use tgx_core::model::{
    AccountId, AvailableReaction, BotCallbackAnswer, BotCommand, CallId, CallSession,
    ChatAdminRights, ChatFullInfo, ChatStatistics, Dialog, Folder, FolderId, GroupCallConnection,
    GroupCallInfo, GroupCallParticipant, GroupCallParticipantEdit, InlineBotResults,
    InstantViewPage, InviteInfo, InviteLink, Message, MessageEntity, MessageId, MessageReaction,
    NewsFeedPage, NewsFeedType, NewsPosition, Peer, PeerId, ReactionKind, ReplyMarkup,
    SharedMediaCounts, SharedMediaFilter, SharedMediaPage, StickerCatalog, TranslatedMessage,
};
use tokio::sync::mpsc;

/// Boxed future used by the backend trait so both real and fake backends stay
/// object-free while remaining `Send + 'static` for actor tasks.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Group-call metadata paired with its currently known participant list.
pub type GroupCallSnapshot = (GroupCallInfo, Vec<GroupCallParticipant>);

/// Throttled byte-progress callback for a managed file download.
pub type DownloadProgressCallback = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogPage {
    pub dialogs: Vec<Dialog>,
    pub peers: Vec<Peer>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub has_more: bool,
}

/// One page of channel-post comments represented in the discussion peer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentPage {
    pub discussion_peer_id: Option<PeerId>,
    pub discussion_root_id: Option<MessageId>,
    pub comments: Vec<Message>,
    pub total_count: Option<u32>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrLoginOutcome {
    Token { url: String, expires_unix: i64 },
    Authorized { account_id: AccountId },
    PasswordRequired { hint: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailCodeInfo {
    pub email_pattern: String,
    pub length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInOutcome {
    Authorized { account_id: AccountId },
    PasswordRequired { hint: Option<String> },
    EmailRequired { email_pattern: Option<String> },
    SignUpRequired,
    InvalidCode,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordOutcome {
    Authorized { account_id: AccountId },
    InvalidPassword,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub current: bool,
    pub device: String,
    pub platform: String,
}

/// Telegram update cursor used for gap detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdateCursor {
    pub pts: i64,
    pub seq: i64,
    pub date: i64,
}

/// Normalized update payloads; no grammers types cross this boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendUpdate {
    MessageUpsert(Message),
    MessageEdited(Message),
    MessageDeleted {
        peer_id: PeerId,
        message_id: MessageId,
    },
    ReadInbox {
        peer_id: PeerId,
        max_message_id: MessageId,
        unread_count: Option<u32>,
    },
    Typing {
        peer_id: PeerId,
        typing: bool,
    },
    Presence {
        peer_id: PeerId,
        online: bool,
    },
    Connection(tgx_core::api::ConnectionState),
    FloodWait {
        seconds: u64,
    },
    SessionRevoked(ApiError),
    PeerUpdated(Peer),
    DialogPreview {
        peer_id: PeerId,
        preview: String,
    },
    DialogsChunk {
        dialogs: Vec<Dialog>,
        peers: Vec<Peer>,
        previews: Vec<(PeerId, String)>,
    },
    MessageMarkup {
        peer_id: PeerId,
        message_id: MessageId,
        markup: ReplyMarkup,
    },
    /// Server-authoritative reaction update for one message.
    MessageReactions {
        peer_id: PeerId,
        message_id: MessageId,
        reactions: Vec<MessageReaction>,
    },
    /// Normalized one-to-one call state transition.
    CallUpdated(CallSession),
    /// Incoming opaque WebRTC signaling payload for an active call.
    CallSignalingData {
        call_id: CallId,
        data: Vec<u8>,
    },
    /// Incoming call-specific error (for example fingerprint mismatch).
    CallFailed {
        call_id: CallId,
        error: ApiError,
    },
    /// Group-call metadata/participant/connection update.
    GroupCallUpdate(GroupCallUpdate),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupCallUpdate {
    Call {
        peer_id: Option<PeerId>,
        call: GroupCallInfo,
    },
    Participants {
        call_id: i64,
        participants: Vec<GroupCallParticipant>,
        version: i32,
    },
    Connection {
        presentation: bool,
        params: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateEnvelope {
    pub cursor: Option<UpdateCursor>,
    pub payload: BackendUpdate,
}

/// Transport boundary implemented by the live grammers backend and fakes.
/// Global search capabilities used by Telegram Desktop-style search tabs.
pub trait GlobalSearchBackend: Send + Sync + 'static {
    fn search_global_media(
        &self,
        query: String,
        filter: GlobalSearchFilter,
    ) -> BoxFuture<Result<SearchPage, ApiError>>;
    fn search_global_peers(
        &self,
        query: String,
        kind: GlobalPeerKind,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn check_global_posts_search(
        &self,
        query: String,
    ) -> BoxFuture<Result<PostsSearchFlood, ApiError>>;
}

pub trait RuntimeBackend: GlobalSearchBackend + Clone + Send + Sync + 'static {
    fn subscribe_updates(&self) -> BoxFuture<Result<mpsc::Receiver<UpdateEnvelope>, ApiError>>;
    fn start(&self) -> BoxFuture<Result<(), ApiError>>;
    fn stop(&self) -> BoxFuture<Result<(), ApiError>>;
    fn shutdown(&self) -> BoxFuture<Result<(), ApiError>>;
    fn reconnect(&self) -> BoxFuture<Result<(), ApiError>>;
    fn is_authorized(&self) -> BoxFuture<Result<bool, ApiError>>;

    fn request_login_code(&self, phone: String) -> BoxFuture<Result<(), ApiError>>;
    fn submit_login_code(&self, code: String) -> BoxFuture<Result<SignInOutcome, ApiError>>;
    fn check_password(&self, password: String) -> BoxFuture<Result<PasswordOutcome, ApiError>>;
    fn sign_up(
        &self,
        first_name: String,
        last_name: String,
    ) -> BoxFuture<Result<SignInOutcome, ApiError>>;
    fn request_qr_login(&self) -> BoxFuture<Result<QrLoginOutcome, ApiError>>;
    fn request_email_code(&self, email: String) -> BoxFuture<Result<EmailCodeInfo, ApiError>>;
    fn verify_email_code(&self, code: String) -> BoxFuture<Result<String, ApiError>>;
    fn cancel_auth(&self) -> BoxFuture<Result<(), ApiError>>;
    fn logout(&self) -> BoxFuture<Result<(), ApiError>>;

    fn load_dialogs(
        &self,
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>>;
    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>>;
    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>>;
    fn load_comments(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        anchor: Option<MessageId>,
        limit: u32,
    ) -> BoxFuture<Result<CommentPage, ApiError>>;
    fn mark_read(
        &self,
        peer_id: PeerId,
        up_to_message_id: MessageId,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn load_news_feed(
        &self,
        feed_type: NewsFeedType,
        offset: Option<NewsPosition>,
        query: Option<String>,
        refresh: bool,
        limit: u32,
    ) -> BoxFuture<Result<NewsFeedPage, ApiError>>;
    fn read_news_feed(&self, position: NewsPosition) -> BoxFuture<Result<(), ApiError>>;

    fn send_text(
        &self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>>;
    fn send_formatted_text(
        &self,
        peer_id: PeerId,
        text: String,
        entities: Vec<MessageEntity>,
        reply_to: Option<MessageId>,
        schedule_date: Option<i64>,
    ) -> BoxFuture<Result<Message, ApiError>>;
    fn load_scheduled_messages(&self, peer_id: PeerId)
        -> BoxFuture<Result<Vec<Message>, ApiError>>;
    fn send_scheduled_now(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn delete_scheduled_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn send_media(
        &self,
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    ) -> BoxFuture<Result<Message, ApiError>>;
    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>>;
    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>>;
    /// Download a message attachment to `target_path` using parallel range
    /// fetches with resumable partial state and throttled progress updates.
    fn download_media_file(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
        progress: DownloadProgressCallback,
    ) -> BoxFuture<Result<Option<u64>, ApiError>>;
    fn download_media_thumbnail(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>>;
    fn stream_media_chunk(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    ) -> BoxFuture<Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError>>;
    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>>;
    fn send_voice(
        &self,
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
    ) -> BoxFuture<Result<Message, ApiError>>;
    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>>;
    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>>;
    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>>;

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>>;
    fn set_folder_peer(
        &self,
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    ) -> BoxFuture<Result<Vec<Folder>, ApiError>>;
    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>>;
    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>>;

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>>;
    fn update_profile(
        &self,
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>>;
    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>>;

    fn translate_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: String,
    ) -> BoxFuture<Result<Vec<TranslatedMessage>, ApiError>>;
    fn load_instant_view(&self, url: String) -> BoxFuture<Result<InstantViewPage, ApiError>>;
    fn load_sticker_catalog(&self) -> BoxFuture<Result<StickerCatalog, ApiError>>;
    fn send_sticker(
        &self,
        peer_id: PeerId,
        sticker_id: i64,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>>;

    fn load_bot_commands(&self, peer_id: PeerId) -> BoxFuture<Result<Vec<BotCommand>, ApiError>>;
    fn query_inline_bot(
        &self,
        peer_id: PeerId,
        bot_username: String,
        query: String,
        offset: String,
    ) -> BoxFuture<Result<InlineBotResults, ApiError>>;
    fn send_inline_bot_result(
        &self,
        peer_id: PeerId,
        query_id: i64,
        result_id: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn press_bot_callback(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        data: Vec<u8>,
    ) -> BoxFuture<Result<BotCallbackAnswer, ApiError>>;

    // Reactions (TD-404)
    fn send_reaction(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<ReactionKind>,
        big: bool,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn load_available_reactions(&self) -> BoxFuture<Result<Vec<AvailableReaction>, ApiError>>;

    // Contacts, invite links, group creation (TD-416)
    fn load_contacts(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn search_contacts(&self, query: String) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn resolve_username(&self, username: String) -> BoxFuture<Result<Option<Peer>, ApiError>>;
    fn add_contact(
        &self,
        peer_id: Option<PeerId>,
        username: Option<String>,
        phone: Option<String>,
        first_name: String,
        last_name: String,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn delete_contact(&self, peer_id: PeerId) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn load_blocked_peers(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn block_peer(&self, peer_id: PeerId) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn unblock_peer(&self, peer_id: PeerId) -> BoxFuture<Result<Vec<Peer>, ApiError>>;
    fn create_group(
        &self,
        title: String,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<Peer, ApiError>>;
    fn export_invite_link(
        &self,
        peer_id: PeerId,
        request_needed: bool,
    ) -> BoxFuture<Result<InviteLink, ApiError>>;
    fn check_invite_link(&self, link: String) -> BoxFuture<Result<InviteInfo, ApiError>>;
    fn import_invite_link(&self, link: String) -> BoxFuture<Result<InviteInfo, ApiError>>;
    fn join_channel(&self, peer_id: PeerId, as_news: bool) -> BoxFuture<Result<(), ApiError>>;

    // Chat administration, statistics, moderation (TD-417)
    fn load_chat_admin(&self, peer_id: PeerId) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn edit_admin(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        rights: ChatAdminRights,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn ban_member(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn unban_member(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn invite_members(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn leave_chat(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>>;
    fn edit_chat_title(
        &self,
        peer_id: PeerId,
        title: String,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>>;
    fn load_chat_statistics(&self, peer_id: PeerId) -> BoxFuture<Result<ChatStatistics, ApiError>>;
    fn load_shared_media_counts(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<SharedMediaCounts, ApiError>>;
    fn load_shared_media(
        &self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        offset_id: Option<MessageId>,
        limit: u32,
    ) -> BoxFuture<Result<SharedMediaPage, ApiError>>;

    // Calls, group calls, screen sharing, and WebRTC (TD-405)
    fn start_call(&self, peer_id: PeerId, video: bool) -> BoxFuture<Result<CallSession, ApiError>>;
    fn accept_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>>;
    fn decline_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>>;
    fn end_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>>;
    fn send_call_signaling(
        &self,
        call_id: CallId,
        data: Vec<u8>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn load_group_call(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Option<GroupCallSnapshot>, ApiError>>;
    fn start_group_call(
        &self,
        peer_id: PeerId,
        title: Option<String>,
    ) -> BoxFuture<Result<GroupCallSnapshot, ApiError>>;
    fn join_group_call(
        &self,
        peer_id: PeerId,
        muted: bool,
        params: String,
    ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>>;
    fn leave_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>>;
    fn end_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>>;
    fn invite_to_group_call(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn edit_group_call_participant(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        edit: GroupCallParticipantEdit,
    ) -> BoxFuture<Result<(), ApiError>>;
    fn set_group_call_screen_share(
        &self,
        peer_id: PeerId,
        enabled: bool,
        params: String,
    ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>>;
    fn set_group_call_join_muted(
        &self,
        peer_id: PeerId,
        join_muted: bool,
    ) -> BoxFuture<Result<(), ApiError>>;
}
