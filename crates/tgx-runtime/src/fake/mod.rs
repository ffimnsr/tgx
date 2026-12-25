mod community;
#[macro_use]
mod calls;
mod impl_backend;
mod methods;
mod shared_media;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use tgx_core::api::{ApiError, HistoryDirection};
use tgx_core::model::{
    AccountId, AvailableReaction, BotCallbackAnswer, BotCommand, CallId, CallSession,
    ChatAdminRights, ChatFullInfo, ChatStatistics, Folder, FolderId, GroupCallConnection,
    GroupCallParticipantEdit, InlineBotResults, InstantViewPage, InviteInfo, InviteLink, Message,
    MessageEntity, MessageId, NewsFeedPage, NewsFeedType, NewsPosition, Peer, PeerId, ReactionKind,
    SharedMediaCounts, StickerCatalog, TranslatedMessage,
};
use tgx_core::session::{SessionLock, SessionOptions};

use crate::backend::{
    BoxFuture, CommentPage, DialogPage, DownloadProgressCallback, EmailCodeInfo, GroupCallSnapshot,
    HistoryPage, PasswordOutcome, QrLoginOutcome, RuntimeBackend, SessionInfo, SignInOutcome,
    UpdateEnvelope,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeCall {
    RequestLoginCode,
    SubmitLoginCode,
    CheckPassword,
    SignUp,
    RequestQrLogin,
    RequestEmailCode,
    VerifyEmailCode,
    CancelAuth,
    LoadDialogs {
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    },
    LoadHistory {
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    },
    LoadMessage {
        peer_id: PeerId,
        message_id: MessageId,
    },
    LoadComments {
        peer_id: PeerId,
        message_id: MessageId,
        anchor: Option<MessageId>,
        limit: u32,
    },
    MarkRead {
        peer_id: PeerId,
        up_to: MessageId,
    },
    LoadNewsFeed {
        feed_type: NewsFeedType,
        offset: Option<NewsPosition>,
        query: Option<String>,
        refresh: bool,
        limit: u32,
    },
    ReadNewsFeed {
        position: NewsPosition,
    },
    TranslateMessages {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: String,
    },
    LoadInstantView {
        url: String,
    },
    LoadStickerSets,
    SendSticker {
        peer_id: PeerId,
        sticker_id: i64,
        reply_to: Option<MessageId>,
    },
    SendText {
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    },
    SendFormattedText {
        peer_id: PeerId,
        text: String,
        entities: Vec<MessageEntity>,
        reply_to: Option<MessageId>,
        schedule_date: Option<i64>,
    },
    LoadScheduledMessages {
        peer_id: PeerId,
    },
    SendScheduledNow {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    DeleteScheduledMessages {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    LoadBotCommands {
        peer_id: PeerId,
    },
    QueryInlineBot {
        peer_id: PeerId,
        bot_username: String,
        query: String,
    },
    SendInlineBotResult {
        peer_id: PeerId,
        query_id: i64,
        result_id: String,
    },
    PressBotCallback {
        peer_id: PeerId,
        message_id: MessageId,
        data: Vec<u8>,
    },
    SendMedia {
        peer_id: PeerId,
        path: String,
    },
    SendAlbum {
        peer_id: PeerId,
        paths: Vec<String>,
    },
    SendVoice {
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
    },
    UploadFile {
        peer_id: PeerId,
        path: String,
    },
    DownloadMedia {
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    },
    DownloadMediaFile {
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    },
    DownloadThumbnail {
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    },
    StreamMediaChunk {
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    },
    EditMessage {
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    },
    DeleteMessages {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    ForwardMessages {
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    },
    SendTyping {
        peer_id: PeerId,
    },
    LoadFolders,
    SetFolderPeer {
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    },
    SearchGlobal {
        query: String,
    },
    CheckGlobalPostsSearch {
        query: String,
    },
    SearchInChat {
        peer_id: PeerId,
        query: String,
    },
    LoadSelf,
    UpdateProfile,
    LoadSessions,
    TerminateSession {
        session_id: String,
    },
    Start,
    Stop,
    Shutdown,
    Reconnect,
    Logout,
    SendReaction {
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<ReactionKind>,
        big: bool,
    },
    LoadAvailableReactions,
    LoadContacts,
    SearchContacts {
        query: String,
    },
    ResolveUsername {
        username: String,
    },
    AddContact {
        peer_id: Option<PeerId>,
        username: Option<String>,
        phone: Option<String>,
        first_name: String,
        last_name: String,
    },
    DeleteContact {
        peer_id: PeerId,
    },
    LoadBlockedPeers,
    BlockPeer {
        peer_id: PeerId,
    },
    UnblockPeer {
        peer_id: PeerId,
    },
    CreateGroup {
        title: String,
        member_ids: Vec<PeerId>,
    },
    ExportInviteLink {
        peer_id: PeerId,
        request_needed: bool,
    },
    CheckInviteLink {
        link: String,
    },
    ImportInviteLink {
        link: String,
    },
    JoinChannel {
        peer_id: PeerId,
        as_news: bool,
    },
    LoadChatAdmin {
        peer_id: PeerId,
    },
    EditAdmin {
        peer_id: PeerId,
        member_id: PeerId,
        rights: ChatAdminRights,
    },
    BanMember {
        peer_id: PeerId,
        member_id: PeerId,
    },
    UnbanMember {
        peer_id: PeerId,
        member_id: PeerId,
    },
    InviteMembers {
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    },
    LeaveChat {
        peer_id: PeerId,
    },
    EditChatTitle {
        peer_id: PeerId,
        title: String,
    },
    LoadChatStatistics {
        peer_id: PeerId,
    },
    LoadSharedMediaCounts {
        peer_id: PeerId,
    },
    StartCall {
        peer_id: PeerId,
        video: bool,
    },
    AcceptCall {
        call_id: CallId,
    },
    DeclineCall {
        call_id: CallId,
    },
    EndCall {
        call_id: CallId,
    },
    SendCallSignaling {
        call_id: CallId,
        data: Vec<u8>,
    },
    LoadGroupCall {
        peer_id: PeerId,
    },
    StartGroupCall {
        peer_id: PeerId,
        title: Option<String>,
    },
    JoinGroupCall {
        peer_id: PeerId,
        muted: bool,
        params: String,
    },
    LeaveGroupCall {
        peer_id: PeerId,
    },
    EndGroupCall {
        peer_id: PeerId,
    },
    InviteToGroupCall {
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    },
    EditGroupCallParticipant {
        peer_id: PeerId,
        member_id: PeerId,
        edit: GroupCallParticipantEdit,
    },
    SetGroupCallScreenShare {
        peer_id: PeerId,
        enabled: bool,
        params: String,
    },
    SetGroupCallJoinMuted {
        peer_id: PeerId,
        join_muted: bool,
    },
}

struct FakeState {
    authorized: bool,
    auth_token: Option<String>,
    password_token: Option<String>,
    login_code_results: VecDeque<Result<(), ApiError>>,
    sign_in_results: VecDeque<Result<SignInOutcome, ApiError>>,
    password_results: VecDeque<Result<PasswordOutcome, ApiError>>,
    sign_up_results: VecDeque<Result<SignInOutcome, ApiError>>,
    qr_results: VecDeque<Result<QrLoginOutcome, ApiError>>,
    email_code_results: VecDeque<Result<EmailCodeInfo, ApiError>>,
    email_verify_results: VecDeque<Result<String, ApiError>>,
    cancel_auth_results: VecDeque<Result<(), ApiError>>,
    dialogs_results: VecDeque<Result<DialogPage, ApiError>>,
    history_results: VecDeque<Result<HistoryPage, ApiError>>,
    message_results: VecDeque<Result<Option<Message>, ApiError>>,
    comments_results: VecDeque<Result<CommentPage, ApiError>>,
    mark_read_results: VecDeque<Result<(), ApiError>>,
    news_feed_results: VecDeque<Result<NewsFeedPage, ApiError>>,
    news_read_results: VecDeque<Result<(), ApiError>>,
    translation_results: VecDeque<Result<Vec<TranslatedMessage>, ApiError>>,
    instant_view_results: VecDeque<Result<InstantViewPage, ApiError>>,
    sticker_catalog_results: VecDeque<Result<StickerCatalog, ApiError>>,
    sticker_send_results: VecDeque<Result<Message, ApiError>>,
    send_results: VecDeque<Result<Message, ApiError>>,
    scheduled_results: VecDeque<Result<Vec<Message>, ApiError>>,
    scheduled_action_results: VecDeque<Result<(), ApiError>>,
    bot_commands_results: VecDeque<Result<Vec<BotCommand>, ApiError>>,
    inline_bot_results: VecDeque<Result<InlineBotResults, ApiError>>,
    inline_send_results: VecDeque<Result<(), ApiError>>,
    bot_callback_results: VecDeque<Result<BotCallbackAnswer, ApiError>>,
    media_results: VecDeque<Result<Message, ApiError>>,
    upload_results: VecDeque<Result<Message, ApiError>>,
    download_results: VecDeque<Result<Option<u64>, ApiError>>,
    media_download_delay: Option<std::time::Duration>,
    thumbnail_results: VecDeque<Result<Option<u64>, ApiError>>,
    stream_chunk_results: VecDeque<Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError>>,
    album_results: VecDeque<Result<Vec<Message>, ApiError>>,
    voice_results: VecDeque<Result<Message, ApiError>>,
    edit_results: VecDeque<Result<Message, ApiError>>,
    delete_results: VecDeque<Result<(), ApiError>>,
    forward_results: VecDeque<Result<Vec<Message>, ApiError>>,
    typing_results: VecDeque<Result<(), ApiError>>,
    folders_results: VecDeque<Result<Vec<Folder>, ApiError>>,
    folder_update_results: VecDeque<Result<Vec<Folder>, ApiError>>,
    global_search_results: VecDeque<Result<Vec<Message>, ApiError>>,
    chat_search_results: VecDeque<Result<Vec<Message>, ApiError>>,
    self_results: VecDeque<Result<Peer, ApiError>>,
    update_profile_results: VecDeque<Result<(), ApiError>>,
    sessions_results: VecDeque<Result<Vec<SessionInfo>, ApiError>>,
    terminate_results: VecDeque<Result<(), ApiError>>,
    start_results: VecDeque<Result<(), ApiError>>,
    stop_results: VecDeque<Result<(), ApiError>>,
    logout_results: VecDeque<Result<(), ApiError>>,
    reconnect_results: VecDeque<Result<(), ApiError>>,
    send_reaction_results: VecDeque<Result<(), ApiError>>,
    available_reactions_results: VecDeque<Result<Vec<AvailableReaction>, ApiError>>,
    contacts_results: VecDeque<Result<Vec<Peer>, ApiError>>,
    resolved_username_results: VecDeque<Result<Option<Peer>, ApiError>>,
    blocked_results: VecDeque<Result<Vec<Peer>, ApiError>>,
    create_group_results: VecDeque<Result<Peer, ApiError>>,
    invite_export_results: VecDeque<Result<InviteLink, ApiError>>,
    invite_check_results: VecDeque<Result<InviteInfo, ApiError>>,
    invite_join_results: VecDeque<Result<InviteInfo, ApiError>>,
    join_channel_results: VecDeque<Result<(), ApiError>>,
    chat_admin_results: VecDeque<Result<ChatFullInfo, ApiError>>,
    chat_stats_results: VecDeque<Result<ChatStatistics, ApiError>>,
    shared_media_counts_results: VecDeque<Result<SharedMediaCounts, ApiError>>,
    leave_chat_results: VecDeque<Result<(), ApiError>>,
    call_start_results: VecDeque<Result<CallSession, ApiError>>,
    call_accept_results: VecDeque<Result<CallSession, ApiError>>,
    call_decline_results: VecDeque<Result<CallSession, ApiError>>,
    call_end_results: VecDeque<Result<CallSession, ApiError>>,
    call_signaling_results: VecDeque<Result<(), ApiError>>,
    group_call_load_results: VecDeque<Result<Option<GroupCallSnapshot>, ApiError>>,
    group_call_start_results: VecDeque<Result<GroupCallSnapshot, ApiError>>,
    group_call_join_results: VecDeque<Result<Option<GroupCallConnection>, ApiError>>,
    group_call_leave_results: VecDeque<Result<(), ApiError>>,
    group_call_end_results: VecDeque<Result<(), ApiError>>,
    group_call_invite_results: VecDeque<Result<(), ApiError>>,
    group_call_edit_results: VecDeque<Result<(), ApiError>>,
    group_call_screen_results: VecDeque<Result<Option<GroupCallConnection>, ApiError>>,
    group_call_join_muted_results: VecDeque<Result<(), ApiError>>,
    calls: Vec<FakeCall>,
    session_lock: Option<SessionLock>,
    shutdown_called: bool,
    updates_rx: Option<mpsc::Receiver<UpdateEnvelope>>,
}

/// Deterministic in-process backend used by runtime and UI tests.
#[derive(Clone)]
pub struct FakeBackend {
    account_id: AccountId,
    state: Arc<Mutex<FakeState>>,
    updates_tx: mpsc::Sender<UpdateEnvelope>,
}

impl FakeBackend {
    pub fn new(account_id: impl Into<AccountId>) -> Self {
        let (updates_tx, updates_rx) = mpsc::channel(64);
        let state = FakeState {
            authorized: false,
            auth_token: None,
            password_token: None,
            login_code_results: VecDeque::new(),
            sign_in_results: VecDeque::new(),
            password_results: VecDeque::new(),
            sign_up_results: VecDeque::new(),
            qr_results: VecDeque::new(),
            email_code_results: VecDeque::new(),
            email_verify_results: VecDeque::new(),
            cancel_auth_results: VecDeque::new(),
            dialogs_results: VecDeque::new(),
            history_results: VecDeque::new(),
            message_results: VecDeque::new(),
            comments_results: VecDeque::new(),
            mark_read_results: VecDeque::new(),
            news_feed_results: VecDeque::new(),
            news_read_results: VecDeque::new(),
            translation_results: VecDeque::new(),
            instant_view_results: VecDeque::new(),
            sticker_catalog_results: VecDeque::new(),
            sticker_send_results: VecDeque::new(),
            send_results: VecDeque::new(),
            scheduled_results: VecDeque::new(),
            scheduled_action_results: VecDeque::new(),
            bot_commands_results: VecDeque::new(),
            inline_bot_results: VecDeque::new(),
            inline_send_results: VecDeque::new(),
            bot_callback_results: VecDeque::new(),
            media_results: VecDeque::new(),
            upload_results: VecDeque::new(),
            download_results: VecDeque::new(),
            media_download_delay: None,
            thumbnail_results: VecDeque::new(),
            stream_chunk_results: VecDeque::new(),
            album_results: VecDeque::new(),
            voice_results: VecDeque::new(),
            edit_results: VecDeque::new(),
            delete_results: VecDeque::new(),
            forward_results: VecDeque::new(),
            typing_results: VecDeque::new(),
            folders_results: VecDeque::new(),
            folder_update_results: VecDeque::new(),
            global_search_results: VecDeque::new(),
            chat_search_results: VecDeque::new(),
            self_results: VecDeque::new(),
            update_profile_results: VecDeque::new(),
            sessions_results: VecDeque::new(),
            terminate_results: VecDeque::new(),
            start_results: VecDeque::new(),
            stop_results: VecDeque::new(),
            logout_results: VecDeque::new(),
            reconnect_results: VecDeque::new(),
            send_reaction_results: VecDeque::new(),
            available_reactions_results: VecDeque::new(),
            contacts_results: VecDeque::new(),
            resolved_username_results: VecDeque::new(),
            blocked_results: VecDeque::new(),
            create_group_results: VecDeque::new(),
            invite_export_results: VecDeque::new(),
            invite_check_results: VecDeque::new(),
            invite_join_results: VecDeque::new(),
            join_channel_results: VecDeque::new(),
            chat_admin_results: VecDeque::new(),
            chat_stats_results: VecDeque::new(),
            shared_media_counts_results: VecDeque::new(),
            leave_chat_results: VecDeque::new(),
            call_start_results: VecDeque::new(),
            call_accept_results: VecDeque::new(),
            call_decline_results: VecDeque::new(),
            call_end_results: VecDeque::new(),
            call_signaling_results: VecDeque::new(),
            group_call_load_results: VecDeque::new(),
            group_call_start_results: VecDeque::new(),
            group_call_join_results: VecDeque::new(),
            group_call_leave_results: VecDeque::new(),
            group_call_end_results: VecDeque::new(),
            group_call_invite_results: VecDeque::new(),
            group_call_edit_results: VecDeque::new(),
            group_call_screen_results: VecDeque::new(),
            group_call_join_muted_results: VecDeque::new(),
            calls: Vec::new(),
            session_lock: None,
            shutdown_called: false,
            updates_rx: Some(updates_rx),
        };
        Self {
            account_id: account_id.into(),
            state: Arc::new(Mutex::new(state)),
            updates_tx,
        }
    }

    pub fn with_session_lock(
        account_id: impl Into<AccountId>,
        session_path: &Path,
        options: SessionOptions,
    ) -> Result<Self, ApiError> {
        let lock = SessionLock::acquire(session_path, options)
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let backend = Self::new(account_id);
        backend
            .state
            .lock()
            .map_err(|_| ApiError::Internal("fake backend lock poisoned".into()))?
            .session_lock = Some(lock);
        Ok(backend)
    }

    pub fn account_id(&self) -> &AccountId {
        &self.account_id
    }

    pub fn set_authorized(&self, authorized: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.authorized = authorized;
        }
    }

    pub fn has_auth_token(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.auth_token.is_some() || state.password_token.is_some())
            .unwrap_or(false)
    }

    pub fn shutdown_called(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.shutdown_called)
            .unwrap_or(false)
    }

    pub fn lock_held(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.session_lock.is_some())
            .unwrap_or(false)
    }

    pub fn push_update(&self, update: UpdateEnvelope) -> Result<(), ApiError> {
        self.updates_tx
            .try_send(update)
            .map_err(|_| ApiError::Internal("fake update channel is full or closed".into()))
    }

    pub async fn send_update(&self, update: UpdateEnvelope) -> Result<(), ApiError> {
        self.updates_tx
            .send(update)
            .await
            .map_err(|_| ApiError::Internal("fake update channel is closed".into()))
    }

    pub fn push_login_code(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.login_code_results.push_back(result)
        });
    }

    pub fn push_sign_in(&self, result: Result<SignInOutcome, ApiError>) {
        lock_push(&self.state, |state| state.sign_in_results.push_back(result));
    }

    pub fn push_password(&self, result: Result<PasswordOutcome, ApiError>) {
        lock_push(&self.state, |state| {
            state.password_results.push_back(result)
        });
    }

    pub fn push_sign_up(&self, result: Result<SignInOutcome, ApiError>) {
        lock_push(&self.state, |state| state.sign_up_results.push_back(result));
    }

    pub fn push_qr(&self, result: Result<QrLoginOutcome, ApiError>) {
        lock_push(&self.state, |state| state.qr_results.push_back(result));
    }

    pub fn push_email_code(&self, result: Result<EmailCodeInfo, ApiError>) {
        lock_push(&self.state, |state| {
            state.email_code_results.push_back(result)
        });
    }

    pub fn push_email_verify(&self, result: Result<String, ApiError>) {
        lock_push(&self.state, |state| {
            state.email_verify_results.push_back(result)
        });
    }

    pub fn push_cancel_auth(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.cancel_auth_results.push_back(result)
        });
    }

    pub fn push_dialogs(&self, result: Result<DialogPage, ApiError>) {
        lock_push(&self.state, |state| state.dialogs_results.push_back(result));
    }

    pub fn push_history(&self, result: Result<HistoryPage, ApiError>) {
        lock_push(&self.state, |state| state.history_results.push_back(result));
    }

    pub fn push_message(&self, result: Result<Option<Message>, ApiError>) {
        lock_push(&self.state, |state| state.message_results.push_back(result));
    }

    pub fn push_comments(&self, result: Result<CommentPage, ApiError>) {
        lock_push(&self.state, |state| {
            state.comments_results.push_back(result)
        });
    }

    pub fn push_mark_read(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.mark_read_results.push_back(result)
        });
    }

    pub fn push_send(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.send_results.push_back(result));
    }

    pub fn push_scheduled(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| {
            state.scheduled_results.push_back(result)
        });
    }

    pub fn push_scheduled_action(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.scheduled_action_results.push_back(result)
        });
    }

    pub fn push_news_feed(&self, result: Result<NewsFeedPage, ApiError>) {
        lock_push(&self.state, |state| {
            state.news_feed_results.push_back(result)
        });
    }

    pub fn push_news_read(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.news_read_results.push_back(result)
        });
    }

    pub fn push_translation(&self, result: Result<Vec<TranslatedMessage>, ApiError>) {
        lock_push(&self.state, |state| {
            state.translation_results.push_back(result)
        });
    }

    pub fn push_instant_view(&self, result: Result<InstantViewPage, ApiError>) {
        lock_push(&self.state, |state| {
            state.instant_view_results.push_back(result)
        });
    }

    pub fn push_sticker_catalog(&self, result: Result<StickerCatalog, ApiError>) {
        lock_push(&self.state, |state| {
            state.sticker_catalog_results.push_back(result)
        });
    }

    pub fn push_sticker_send(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| {
            state.sticker_send_results.push_back(result)
        });
    }

    pub fn push_bot_commands(&self, result: Result<Vec<BotCommand>, ApiError>) {
        lock_push(&self.state, |state| {
            state.bot_commands_results.push_back(result)
        });
    }

    pub fn push_inline_bot_results(&self, result: Result<InlineBotResults, ApiError>) {
        lock_push(&self.state, |state| {
            state.inline_bot_results.push_back(result)
        });
    }

    pub fn push_inline_send(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.inline_send_results.push_back(result)
        });
    }

    pub fn push_bot_callback(&self, result: Result<BotCallbackAnswer, ApiError>) {
        lock_push(&self.state, |state| {
            state.bot_callback_results.push_back(result)
        });
    }

    pub fn push_media(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.media_results.push_back(result));
    }

    pub fn push_upload(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.upload_results.push_back(result));
    }

    pub fn push_download(&self, result: Result<Option<u64>, ApiError>) {
        lock_push(&self.state, |state| {
            state.download_results.push_back(result)
        });
    }

    /// Slow down managed file downloads so cancellation/pause tests can
    /// observe an in-flight transfer deterministically.
    pub fn set_media_download_delay(&self, delay: std::time::Duration) {
        lock_push(&self.state, |state| {
            state.media_download_delay = Some(delay)
        });
    }

    pub fn push_thumbnail(&self, result: Result<Option<u64>, ApiError>) {
        lock_push(&self.state, |state| {
            state.thumbnail_results.push_back(result)
        });
    }

    pub fn push_stream_chunk(
        &self,
        result: Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError>,
    ) {
        lock_push(&self.state, |state| {
            state.stream_chunk_results.push_back(result)
        });
    }

    pub fn push_album(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| state.album_results.push_back(result));
    }

    pub fn push_send_voice(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.voice_results.push_back(result));
    }

    pub fn push_edit(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.edit_results.push_back(result));
    }

    pub fn push_delete(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.delete_results.push_back(result));
    }

    pub fn push_forward(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| state.forward_results.push_back(result));
    }

    pub fn push_typing(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.typing_results.push_back(result));
    }

    pub fn push_folders(&self, result: Result<Vec<Folder>, ApiError>) {
        lock_push(&self.state, |state| state.folders_results.push_back(result));
    }

    pub fn push_folder_update(&self, result: Result<Vec<Folder>, ApiError>) {
        lock_push(&self.state, |state| {
            state.folder_update_results.push_back(result)
        });
    }

    pub fn push_search_global(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| {
            state.global_search_results.push_back(result)
        });
    }

    pub fn push_search_chat(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_search_results.push_back(result)
        });
    }

    pub fn push_self(&self, result: Result<Peer, ApiError>) {
        lock_push(&self.state, |state| state.self_results.push_back(result));
    }

    pub fn push_update_profile(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.update_profile_results.push_back(result)
        });
    }

    pub fn push_sessions(&self, result: Result<Vec<SessionInfo>, ApiError>) {
        lock_push(&self.state, |state| {
            state.sessions_results.push_back(result)
        });
    }

    pub fn push_terminate(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.terminate_results.push_back(result)
        });
    }

    pub fn push_start(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.start_results.push_back(result));
    }

    pub fn push_stop(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.stop_results.push_back(result));
    }

    pub fn push_logout(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.logout_results.push_back(result));
    }

    pub fn push_reconnect(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.reconnect_results.push_back(result)
        });
    }

    pub fn push_send_reaction(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.send_reaction_results.push_back(result)
        });
    }

    pub fn push_available_reactions(&self, result: Result<Vec<AvailableReaction>, ApiError>) {
        lock_push(&self.state, |state| {
            state.available_reactions_results.push_back(result)
        });
    }

    pub fn push_contacts(&self, result: Result<Vec<Peer>, ApiError>) {
        lock_push(&self.state, |state| {
            state.contacts_results.push_back(result)
        });
    }

    pub fn push_resolved_username(&self, result: Result<Option<Peer>, ApiError>) {
        lock_push(&self.state, |state| {
            state.resolved_username_results.push_back(result)
        });
    }

    pub fn push_blocked(&self, result: Result<Vec<Peer>, ApiError>) {
        lock_push(&self.state, |state| state.blocked_results.push_back(result));
    }

    pub fn push_create_group(&self, result: Result<Peer, ApiError>) {
        lock_push(&self.state, |state| {
            state.create_group_results.push_back(result)
        });
    }

    pub fn push_invite_export(&self, result: Result<InviteLink, ApiError>) {
        lock_push(&self.state, |state| {
            state.invite_export_results.push_back(result)
        });
    }

    pub fn push_invite_check(&self, result: Result<InviteInfo, ApiError>) {
        lock_push(&self.state, |state| {
            state.invite_check_results.push_back(result)
        });
    }

    pub fn push_invite_join(&self, result: Result<InviteInfo, ApiError>) {
        lock_push(&self.state, |state| {
            state.invite_join_results.push_back(result)
        });
    }

    pub fn push_join_channel(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.join_channel_results.push_back(result)
        });
    }

    pub fn push_chat_admin(&self, result: Result<ChatFullInfo, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_admin_results.push_back(result)
        });
    }

    pub fn push_chat_stats(&self, result: Result<ChatStatistics, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_stats_results.push_back(result)
        });
    }

    pub fn push_shared_media_counts(&self, result: Result<SharedMediaCounts, ApiError>) {
        lock_push(&self.state, |state| {
            state.shared_media_counts_results.push_back(result)
        });
    }

    pub fn push_leave_chat(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.leave_chat_results.push_back(result)
        });
    }
}

fn lock_push(state: &Arc<Mutex<FakeState>>, push: impl FnOnce(&mut FakeState)) {
    if let Ok(mut guard) = state.lock() {
        push(&mut guard);
    }
}

fn pop<T>(queue: &mut VecDeque<Result<T, ApiError>>, label: &str) -> Result<T, ApiError> {
    queue.pop_front().unwrap_or_else(|| {
        Err(ApiError::Internal(format!(
            "fake backend: no scripted response for {label}"
        )))
    })
}

fn pop_or_ok(queue: &mut VecDeque<Result<(), ApiError>>) -> Result<(), ApiError> {
    queue.pop_front().unwrap_or(Ok(()))
}
