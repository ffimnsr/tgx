use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tracing::Instrument;

use tgx_core::api::{
    ApiError, AuthState, Command, CommandEnvelope, ConnectionState, Event, GlobalPeerKind,
    GlobalSearchFilter, HistoryDirection, PostsSearchFlood, RequestId, SearchPage,
};
use tgx_core::client::CancellationToken;
use tgx_core::model::{
    AccountId, AccountInfo, AvailableReaction, BotCallbackAnswer, BotCommand, CallSession,
    ChatFullInfo, ChatStatistics, Dialog, Folder, GroupCallConnection, InlineBotResults,
    InstantViewPage, InviteInfo, InviteLink, LocalMessageId, Message, MessageId, NewsFeedPage,
    NewsPosition, Peer, PeerId, ReactionKind, SendState, SharedMediaCounts, SharedMediaFilter,
    SharedMediaPage, StickerCatalog, TranslatedMessage,
};
use tgx_core::retry::{flood_wait_seconds, is_invalid_session_error};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::StoreHandle;
use tgx_store::chats::{DialogRecord, FolderRecord, PeerRecord};
use tgx_store::messages::NewMessage;

use crate::backend::{
    BackendUpdate, CommentPage, DialogPage, EmailCodeInfo, GroupCallSnapshot, HistoryPage,
    PasswordOutcome, QrLoginOutcome, RuntimeBackend, SessionInfo, SignInOutcome, UpdateEnvelope,
};
use crate::channel::{RuntimeHandle, RuntimeMessage};
use crate::state::{PendingRead, PendingSend, RuntimeState};

#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub account_id: AccountId,
    pub command_capacity: usize,
    pub event_capacity: usize,
    pub read_receipt_debounce: Duration,
    pub typing_ttl: Duration,
    pub search_debounce: Duration,
    pub reconnect_initial_delay: Duration,
    pub reconnect_max_delay: Duration,
    pub reconnect_max_attempts: u32,
    pub history_reconcile_limit: u32,
    pub media_cache_root: std::path::PathBuf,
}

impl RuntimeConfig {
    pub fn new(account_id: AccountId) -> Self {
        Self {
            account_id,
            command_capacity: tgx_core::api::COMMAND_CHANNEL_CAPACITY,
            event_capacity: tgx_core::api::EVENT_CHANNEL_CAPACITY,
            read_receipt_debounce: Duration::from_millis(300),
            typing_ttl: Duration::from_secs(5),
            search_debounce: Duration::from_millis(120),
            reconnect_initial_delay: Duration::from_millis(200),
            reconnect_max_delay: Duration::from_secs(30),
            reconnect_max_attempts: 5,
            history_reconcile_limit: 50,
            media_cache_root: std::env::temp_dir().join("tgx-media"),
        }
    }
}

pub fn spawn_runtime<B: RuntimeBackend>(
    backend: B,
    store: Option<StoreHandle>,
    config: RuntimeConfig,
) -> RuntimeHandle {
    let account_id = config.account_id.clone();
    let command_capacity = config.command_capacity.max(1);
    let event_capacity = config.event_capacity.max(1);
    let (command_tx, command_rx) = mpsc::channel(command_capacity);
    let (event_tx, event_rx) = mpsc::channel(event_capacity);
    let actor = RuntimeActor::new(backend, store, config, command_rx, event_tx);
    let join = tokio::spawn(actor.run());
    RuntimeHandle::new(account_id, command_tx, event_rx, join)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SearchScope {
    Local,
    Global,
    Chat(PeerId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestKind {
    RequestLoginCode,
    SubmitLoginCode,
    CheckPassword,
    SignUp,
    RequestQrLogin,
    RequestEmailCode,
    SubmitEmailCode,
    CancelAuth,
    LoadDialogs,
    LoadFolders,
    SetFolderPeer,
    LoadHistory,
    LoadMessage,
    LoadComments,
    LoadNewsFeed,
    ReadNewsFeed,
    TranslateMessages,
    LoadInstantView,
    LoadStickerSets,
    SendSticker,
    SendReaction,
    LoadAvailableReactions,
    LoadContacts,
    SearchContacts,
    ResolveUsername,
    AddContact,
    DeleteContact,
    LoadBlockedPeers,
    BlockPeer,
    UnblockPeer,
    CreateGroup,
    ExportInviteLink,
    CheckInviteLink,
    ImportInviteLink,
    JoinChannel,
    LoadChatAdmin,
    EditAdmin,
    BanMember,
    UnbanMember,
    InviteMembers,
    LeaveChat,
    EditChatTitle,
    LoadChatStatistics,
    LoadSharedMediaCounts,
    LoadSharedMedia,
    SendText,
    SendFormattedText,
    LoadScheduledMessages,
    SendScheduledNow,
    DeleteScheduledMessages,
    LoadBotCommands,
    QueryInlineBot,
    SendInlineBotResult,
    PressBotCallback,
    SendMedia,
    SendAlbum,
    SendVoice,
    UploadFile,
    DownloadMedia,
    DownloadMediaFile,
    DownloadThumbnail,
    StreamMediaChunk,
    EditMessage,
    DeleteMessages,
    ForwardMessages,
    SendTyping,
    SearchLocal,
    SearchGlobal,
    SearchInChat,
    SearchGlobalMedia,
    SearchGlobalPeers,
    CheckGlobalPostsSearch,
    LoadSelf,
    UpdateProfile,
    LoadSessions,
    TerminateSession,
    StartAccount,
    StopAccount,
    LogoutAccount,
    Reconnect,
    StartCall,
    AcceptCall,
    DeclineCall,
    EndCall,
    SendCallSignaling,
    LoadGroupCall,
    StartGroupCall,
    JoinGroupCall,
    LeaveGroupCall,
    EndGroupCall,
    InviteToGroupCall,
    EditGroupCallParticipant,
    SetGroupCallScreenShare,
    SetGroupCallJoinMuted,
}

enum ActorReply {
    Unit,
    LoginCodeSent {
        phone: String,
    },
    SignIn(SignInOutcome),
    Password(PasswordOutcome),
    QrLogin(QrLoginOutcome),
    EmailCode(EmailCodeInfo),
    EmailVerified(String),
    Dialogs(DialogPage),
    History {
        peer_id: PeerId,
        anchored: bool,
        switched_peer: bool,
        page: HistoryPage,
    },
    NewsFeed(NewsFeedPage),
    NewsRead {
        position: NewsPosition,
    },
    Translations {
        peer_id: PeerId,
        translations: Vec<TranslatedMessage>,
    },
    InstantView(InstantViewPage),
    StickerCatalog(StickerCatalog),
    ReactionSent {
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<ReactionKind>,
    },
    AvailableReactions(Vec<AvailableReaction>),
    Contacts(Vec<Peer>),
    ResolvedPeer {
        username: String,
        peer: Option<Peer>,
    },
    BlockedPeers(Vec<Peer>),
    GroupCreated(Peer),
    InviteLinkExported {
        peer_id: PeerId,
        link: InviteLink,
    },
    InviteChecked(InviteInfo),
    InviteJoined(InviteInfo),
    ChatJoined {
        peer_id: PeerId,
        as_news: bool,
    },
    ChatAdmin(ChatFullInfo),
    ChatAdminUpdated(ChatFullInfo),
    ChatStatistics(ChatStatistics),
    SharedMediaCounts(SharedMediaCounts),
    SharedMediaPage {
        peer_id: PeerId,
        filter: SharedMediaFilter,
        page: SharedMediaPage,
    },
    ChatLeft {
        peer_id: PeerId,
    },
    Message(Option<Message>),
    Comments(CommentPage),
    Sent(Message),
    ScheduledSent {
        peer_id: PeerId,
        message: Message,
    },
    ScheduledLoaded {
        peer_id: PeerId,
        messages: Vec<Message>,
    },
    ScheduledDeleted {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    BotCommands {
        peer_id: PeerId,
        commands: Vec<BotCommand>,
    },
    InlineBotResults {
        peer_id: PeerId,
        results: InlineBotResults,
    },
    BotCallback {
        peer_id: PeerId,
        message_id: MessageId,
        answer: BotCallbackAnswer,
    },
    SentMany(Vec<Message>),
    Downloaded {
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
        bytes: Option<u64>,
    },
    Thumbnail {
        peer_id: PeerId,
        message_id: MessageId,
        path: Option<String>,
    },
    ThumbnailFailed {
        peer_id: PeerId,
        message_id: MessageId,
        retryable: bool,
    },
    StreamChunk {
        peer_id: PeerId,
        message_id: MessageId,
        chunk: tgx_core::api::raw_tl_stream::StreamChunk,
    },
    Deleted {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    Typing {
        peer_id: PeerId,
    },
    Folders(Vec<Folder>),
    SearchResults {
        query: String,
        messages: Vec<Message>,
    },
    GlobalSearchPage {
        query: String,
        filter: GlobalSearchFilter,
        page: SearchPage,
    },
    GlobalPeers {
        query: String,
        kind: GlobalPeerKind,
        peers: Vec<Peer>,
    },
    GlobalPostsState {
        query: String,
        state: Option<PostsSearchFlood>,
    },
    Peer(Peer),
    Sessions(Vec<SessionInfo>),
    Call(CallSession),
    GroupCallLoaded {
        peer_id: PeerId,
        call: Option<GroupCallSnapshot>,
    },
    GroupCallStarted {
        peer_id: PeerId,
        call: GroupCallSnapshot,
    },
    GroupCallJoined {
        peer_id: PeerId,
        connection: Option<GroupCallConnection>,
    },
    GroupCallLeft {
        peer_id: PeerId,
    },
    GroupCallScreenShare {
        peer_id: PeerId,
        connection: Option<GroupCallConnection>,
    },
}

enum Completion {
    Command {
        request_id: RequestId,
        kind: RequestKind,
        result: Box<Result<ActorReply, ApiError>>,
    },
    Cancelled {
        request_id: RequestId,
        kind: RequestKind,
    },
    ReadFlush {
        peer_id: PeerId,
        up_to: MessageId,
        result: Result<(), ApiError>,
    },
    Reconnect {
        request_id: Option<RequestId>,
        result: Result<(), ApiError>,
    },
    UpdateReconcile {
        request_id: RequestId,
        peer_id: PeerId,
        result: Result<HistoryPage, ApiError>,
    },
}

struct RuntimeActor<B: RuntimeBackend> {
    backend: B,
    store: Option<StoreHandle>,
    persist: persistence::PersistQueue,
    config: RuntimeConfig,
    command_rx: mpsc::Receiver<RuntimeMessage>,
    event_tx: mpsc::Sender<Event>,
    updates_rx: Option<mpsc::Receiver<UpdateEnvelope>>,
    tasks: JoinSet<Completion>,
    tokens: HashMap<RequestId, CancellationToken>,
    latest_search: HashMap<SearchScope, RequestId>,
    search_scopes: HashMap<RequestId, SearchScope>,
    translation_peers: HashMap<RequestId, PeerId>,
    pending_comments: HashMap<RequestId, (PeerId, MessageId)>,
    pending_usernames: HashMap<RequestId, String>,
    pending_shared_media: HashMap<RequestId, (PeerId, SharedMediaFilter)>,
    send_requests: HashMap<RequestId, LocalMessageId>,
    state: RuntimeState,
    shutdown: CancellationToken,
    reconnect_in_progress: bool,
    dialogs_in_flight: bool,
    active_initial_history: Option<(PeerId, RequestId)>,
    auth_request: Option<RequestId>,
}

impl<B: RuntimeBackend> RuntimeActor<B> {
    fn new(
        backend: B,
        store: Option<StoreHandle>,
        config: RuntimeConfig,
        command_rx: mpsc::Receiver<RuntimeMessage>,
        event_tx: mpsc::Sender<Event>,
    ) -> Self {
        let persist = persistence::PersistQueue::new(store.clone());
        Self {
            backend,
            store,
            persist,
            config,
            command_rx,
            event_tx,
            updates_rx: None,
            tasks: JoinSet::new(),
            tokens: HashMap::new(),
            latest_search: HashMap::new(),
            search_scopes: HashMap::new(),
            translation_peers: HashMap::new(),
            pending_comments: HashMap::new(),
            pending_usernames: HashMap::new(),
            pending_shared_media: HashMap::new(),
            send_requests: HashMap::new(),
            state: RuntimeState::new(),
            shutdown: CancellationToken::new(),
            reconnect_in_progress: false,
            dialogs_in_flight: false,
            active_initial_history: None,
            auth_request: None,
        }
    }

    async fn run(mut self) {
        match self.backend.subscribe_updates().await {
            Ok(rx) => self.updates_rx = Some(rx),
            Err(error) => self.emit_error(None, error).await,
        }
        match self.backend.is_authorized().await {
            Ok(true) => {
                self.state.auth_state = AuthState::Authorized;
                self.state.connection = ConnectionState::Connected;
                self.emit(Event::AuthStateChanged {
                    request_id: RequestId(0),
                    state: AuthState::Authorized,
                })
                .await;
                self.emit(Event::ConnectionChanged {
                    state: ConnectionState::Connected,
                })
                .await;
            }
            Ok(false) => {}
            Err(error) => self.emit_error(None, error).await,
        }

        loop {
            let next_deadline = self.state.next_deadline();
            tokio::select! {
                biased;
                message = self.command_rx.recv() => {
                    match message {
                        Some(RuntimeMessage::Command(envelope)) => self.handle_command(envelope).await,
                        Some(RuntimeMessage::CancelRequest(request_id)) => self.cancel_request(request_id),
                        Some(RuntimeMessage::Barrier(reply)) => {
                            let _ = reply.send(());
                        }
                        Some(RuntimeMessage::Shutdown(reply)) => {
                            let result = self.shutdown_actor().await;
                            let _ = reply.send(result);
                            break;
                        }
                        None => {
                            let _ = self.shutdown_actor().await;
                            break;
                        }
                    }
                }
                update = recv_update(&mut self.updates_rx) => {
                    match update {
                        Some(envelope) => self.handle_update(envelope).await,
                        None => self.updates_rx = None,
                    }
                }
                joined = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    if let Some(Ok(completion)) = joined {
                        self.handle_completion(completion).await;
                    }
                }
                _ = wait_deadline(next_deadline) => {
                    self.flush_deadlines().await;
                }
            }
        }
    }

    async fn shutdown_actor(&mut self) -> Result<(), ApiError> {
        self.shutdown.cancel();
        for token in self.tokens.values() {
            token.cancel();
        }
        self.tokens.clear();
        while let Some(joined) = self.tasks.join_next().await {
            let _ = joined;
        }
        self.persist.close().await;
        let backend_result = self.backend.shutdown().await;
        if let Some(store) = &self.store {
            let _ = store.shutdown().await;
        }
        backend_result
    }

    fn emit(&self, event: Event) -> impl Future<Output = ()> + '_ {
        let tx = self.event_tx.clone();
        async move {
            let _ = tx.send(event).await;
        }
    }

    async fn emit_error(&self, request_id: Option<RequestId>, error: ApiError) {
        self.emit(Event::Error { request_id, error }).await;
    }

    fn cancel_request(&mut self, request_id: RequestId) {
        if let Some(token) = self.tokens.remove(&request_id) {
            token.cancel();
        }
        self.latest_search.retain(|_, id| *id != request_id);
        self.search_scopes.remove(&request_id);
        self.translation_peers.remove(&request_id);
        self.pending_shared_media.remove(&request_id);
    }

    fn spawn_request<F>(&mut self, request_id: RequestId, kind: RequestKind, future: F)
    where
        F: Future<Output = Result<ActorReply, ApiError>> + Send + 'static,
    {
        let token = CancellationToken::new();
        self.tokens.insert(request_id, token.clone());
        let span = tracing::info_span!(
            "runtime.request",
            account = %self.config.account_id,
            request_id = %request_id,
            command = ?kind
        );
        self.tasks.spawn(
            async move {
                tokio::select! {
                    result = future => Completion::Command { request_id, kind, result: Box::new(result) },
                    _ = token.cancelled() => Completion::Cancelled { request_id, kind },
                }
            }
            .instrument(span),
        );
    }
}

mod calls;
mod commands;
mod community;
mod community_events;
mod events;
mod persistence;
mod search;
mod support;
use support::{recv_update, wait_deadline};
