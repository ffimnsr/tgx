use crate::api::search::{GlobalPeerKind, GlobalSearchFilter};
use crate::model::{
    AccountId, CallId, ChatAdminRights, FolderId, MessageEntity, MessageId, NewsFeedType,
    NewsPosition, PeerId, ReactionKind, RequestId, SharedMediaFilter,
};
use serde::{Deserialize, Serialize};

/// Command paired with its correlation id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub request_id: RequestId,
    pub command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryDirection {
    Older,
    Newer,
}

/// Protocol-independent command set (see docs/phase-0/fake-telegram-api-contract.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    // Account
    LoadAccounts,
    StartAccount {
        account_id: AccountId,
    },
    StopAccount {
        account_id: AccountId,
    },
    LogoutAccount {
        account_id: AccountId,
    },
    SetActiveAccount {
        account_id: AccountId,
    },
    Reconnect,

    // Auth
    RequestLoginCode {
        phone: String,
    },
    SubmitLoginCode {
        code: String,
    },
    CheckPassword {
        password: String,
    },
    CancelAuth,
    SignUp {
        first_name: String,
        last_name: String,
    },
    RequestQrLogin,
    PollQrLogin,
    RequestEmailCode {
        email: String,
    },
    SubmitEmailCode {
        code: String,
    },

    // Dialogs
    LoadDialogs {
        folder_id: Option<FolderId>,
    },
    RefreshDialogs,
    LoadFolders,
    SetFolderPeer {
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    },

    // History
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
        /// Oldest loaded comment id; `None` requests the latest page.
        anchor: Option<MessageId>,
        limit: u32,
    },
    MarkRead {
        peer_id: PeerId,
        up_to_message_id: MessageId,
    },

    // Send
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
        offset: String,
    },
    SendInlineBotResult {
        peer_id: PeerId,
        query_id: i64,
        result_id: String,
        reply_to: Option<MessageId>,
    },
    PressBotCallback {
        peer_id: PeerId,
        message_id: MessageId,
        data: Vec<u8>,
    },
    SendMedia {
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    },
    SendAlbum {
        peer_id: PeerId,
        media_paths: Vec<String>,
    },
    /// Upload and send a recorded voice message with its waveform metadata.
    SendVoice {
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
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

    // Media
    DownloadMedia {
        peer_id: PeerId,
        message_id: MessageId,
    },
    /// Managed download to a user-visible destination with parallel range
    /// fetches, resumable partial state, and progress events.
    DownloadMediaFile {
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    },
    DownloadThumbnail {
        peer_id: PeerId,
        message_id: MessageId,
    },
    StreamMediaChunk {
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    },
    CancelDownload {
        request_id: RequestId,
    },
    UploadFile {
        peer_id: PeerId,
        path: String,
    },
    CancelUpload {
        request_id: RequestId,
    },

    // Tools: translation, Instant View, stickers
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

    // Reactions and custom emoji (TD-404)
    SendReaction {
        peer_id: PeerId,
        message_id: MessageId,
        /// `None` removes the account's reaction; `Some` sets it.
        reaction: Option<ReactionKind>,
        big: bool,
    },
    LoadAvailableReactions,

    // Contacts, invite links, and group creation (TD-416)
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

    // Chat administration, statistics, and moderation (TD-417)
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
    LoadSharedMedia {
        peer_id: PeerId,
        filter: SharedMediaFilter,
        offset_id: Option<MessageId>,
        limit: u32,
    },

    // Calls, group calls, screen sharing, and WebRTC (TD-405)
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
        muted: Option<bool>,
        volume: Option<i32>,
        raise_hand: Option<bool>,
        video_stopped: Option<bool>,
        video_paused: Option<bool>,
        presentation_paused: Option<bool>,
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

    // News
    LoadNewsFeed {
        feed_type: NewsFeedType,
        offset: Option<NewsPosition>,
        query: Option<String>,
        refresh: bool,
    },
    ReadNewsFeed {
        position: NewsPosition,
    },

    // Search
    SearchLocal {
        query: String,
    },
    SearchGlobal {
        query: String,
    },
    SearchInChat {
        peer_id: PeerId,
        query: String,
    },
    SearchGlobalMedia {
        query: String,
        filter: GlobalSearchFilter,
    },
    SearchGlobalPeers {
        query: String,
        kind: GlobalPeerKind,
    },
    CheckGlobalPostsSearch {
        query: String,
    },

    // Profile / settings
    LoadSelf,
    UpdateProfile {
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    },
    LoadSessions,
    TerminateSession {
        session_id: String,
    },
    UpdateFolderFilter {
        folder_id: Option<FolderId>,
    },
}

impl Command {
    /// True for one-to-one call and group-call commands (TD-405).
    pub fn is_call_command(&self) -> bool {
        matches!(
            self,
            Self::StartCall { .. }
                | Self::AcceptCall { .. }
                | Self::DeclineCall { .. }
                | Self::EndCall { .. }
                | Self::SendCallSignaling { .. }
                | Self::LoadGroupCall { .. }
                | Self::StartGroupCall { .. }
                | Self::JoinGroupCall { .. }
                | Self::LeaveGroupCall { .. }
                | Self::EndGroupCall { .. }
                | Self::InviteToGroupCall { .. }
                | Self::EditGroupCallParticipant { .. }
                | Self::SetGroupCallScreenShare { .. }
                | Self::SetGroupCallJoinMuted { .. }
        )
    }

    /// Commands explicitly deferred in the MVP contract.
    pub fn is_deferred_mvp(&self) -> bool {
        matches!(self, Self::SignUp { .. } | Self::UpdateFolderFilter { .. })
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::LoadAccounts => "LoadAccounts",
            Self::StartAccount { .. } => "StartAccount",
            Self::StopAccount { .. } => "StopAccount",
            Self::LogoutAccount { .. } => "LogoutAccount",
            Self::SetActiveAccount { .. } => "SetActiveAccount",
            Self::Reconnect => "Reconnect",
            Self::RequestLoginCode { .. } => "RequestLoginCode",
            Self::SubmitLoginCode { .. } => "SubmitLoginCode",
            Self::CheckPassword { .. } => "CheckPassword",
            Self::CancelAuth => "CancelAuth",
            Self::SignUp { .. } => "SignUp",
            Self::RequestQrLogin => "RequestQrLogin",
            Self::PollQrLogin => "PollQrLogin",
            Self::RequestEmailCode { .. } => "RequestEmailCode",
            Self::SubmitEmailCode { .. } => "SubmitEmailCode",
            Self::LoadDialogs { .. } => "LoadDialogs",
            Self::RefreshDialogs => "RefreshDialogs",
            Self::LoadFolders => "LoadFolders",
            Self::SetFolderPeer { .. } => "SetFolderPeer",
            Self::LoadHistory { .. } => "LoadHistory",
            Self::LoadMessage { .. } => "LoadMessage",
            Self::LoadComments { .. } => "LoadComments",
            Self::MarkRead { .. } => "MarkRead",
            Self::SendText { .. } => "SendText",
            Self::SendFormattedText { .. } => "SendFormattedText",
            Self::LoadScheduledMessages { .. } => "LoadScheduledMessages",
            Self::SendScheduledNow { .. } => "SendScheduledNow",
            Self::DeleteScheduledMessages { .. } => "DeleteScheduledMessages",
            Self::LoadBotCommands { .. } => "LoadBotCommands",
            Self::QueryInlineBot { .. } => "QueryInlineBot",
            Self::SendInlineBotResult { .. } => "SendInlineBotResult",
            Self::PressBotCallback { .. } => "PressBotCallback",
            Self::SendMedia { .. } => "SendMedia",
            Self::SendAlbum { .. } => "SendAlbum",
            Self::SendVoice { .. } => "SendVoice",
            Self::EditMessage { .. } => "EditMessage",
            Self::DeleteMessages { .. } => "DeleteMessages",
            Self::ForwardMessages { .. } => "ForwardMessages",
            Self::SendTyping { .. } => "SendTyping",
            Self::DownloadMedia { .. } => "DownloadMedia",
            Self::DownloadMediaFile { .. } => "DownloadMediaFile",
            Self::DownloadThumbnail { .. } => "DownloadThumbnail",
            Self::StreamMediaChunk { .. } => "StreamMediaChunk",
            Self::CancelDownload { .. } => "CancelDownload",
            Self::UploadFile { .. } => "UploadFile",
            Self::CancelUpload { .. } => "CancelUpload",
            Self::TranslateMessages { .. } => "TranslateMessages",
            Self::LoadInstantView { .. } => "LoadInstantView",
            Self::LoadStickerSets => "LoadStickerSets",
            Self::SendSticker { .. } => "SendSticker",
            Self::SendReaction { .. } => "SendReaction",
            Self::LoadAvailableReactions => "LoadAvailableReactions",
            Self::LoadContacts => "LoadContacts",
            Self::SearchContacts { .. } => "SearchContacts",
            Self::ResolveUsername { .. } => "ResolveUsername",
            Self::AddContact { .. } => "AddContact",
            Self::DeleteContact { .. } => "DeleteContact",
            Self::LoadBlockedPeers => "LoadBlockedPeers",
            Self::BlockPeer { .. } => "BlockPeer",
            Self::UnblockPeer { .. } => "UnblockPeer",
            Self::CreateGroup { .. } => "CreateGroup",
            Self::ExportInviteLink { .. } => "ExportInviteLink",
            Self::CheckInviteLink { .. } => "CheckInviteLink",
            Self::ImportInviteLink { .. } => "ImportInviteLink",
            Self::JoinChannel { .. } => "JoinChannel",
            Self::LoadChatAdmin { .. } => "LoadChatAdmin",
            Self::EditAdmin { .. } => "EditAdmin",
            Self::BanMember { .. } => "BanMember",
            Self::UnbanMember { .. } => "UnbanMember",
            Self::InviteMembers { .. } => "InviteMembers",
            Self::LeaveChat { .. } => "LeaveChat",
            Self::EditChatTitle { .. } => "EditChatTitle",
            Self::LoadChatStatistics { .. } => "LoadChatStatistics",
            Self::LoadSharedMediaCounts { .. } => "LoadSharedMediaCounts",
            Self::LoadSharedMedia { .. } => "LoadSharedMedia",
            Self::StartCall { .. } => "StartCall",
            Self::AcceptCall { .. } => "AcceptCall",
            Self::DeclineCall { .. } => "DeclineCall",
            Self::EndCall { .. } => "EndCall",
            Self::SendCallSignaling { .. } => "SendCallSignaling",
            Self::LoadGroupCall { .. } => "LoadGroupCall",
            Self::StartGroupCall { .. } => "StartGroupCall",
            Self::JoinGroupCall { .. } => "JoinGroupCall",
            Self::LeaveGroupCall { .. } => "LeaveGroupCall",
            Self::EndGroupCall { .. } => "EndGroupCall",
            Self::InviteToGroupCall { .. } => "InviteToGroupCall",
            Self::EditGroupCallParticipant { .. } => "EditGroupCallParticipant",
            Self::SetGroupCallScreenShare { .. } => "SetGroupCallScreenShare",
            Self::SetGroupCallJoinMuted { .. } => "SetGroupCallJoinMuted",
            Self::LoadNewsFeed { .. } => "LoadNewsFeed",
            Self::ReadNewsFeed { .. } => "ReadNewsFeed",
            Self::SearchLocal { .. } => "SearchLocal",
            Self::SearchGlobal { .. } => "SearchGlobal",
            Self::SearchInChat { .. } => "SearchInChat",
            Self::SearchGlobalMedia { .. } => "SearchGlobalMedia",
            Self::SearchGlobalPeers { .. } => "SearchGlobalPeers",
            Self::CheckGlobalPostsSearch { .. } => "CheckGlobalPostsSearch",
            Self::LoadSelf => "LoadSelf",
            Self::UpdateProfile { .. } => "UpdateProfile",
            Self::LoadSessions => "LoadSessions",
            Self::TerminateSession { .. } => "TerminateSession",
            Self::UpdateFolderFilter { .. } => "UpdateFolderFilter",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_serialization_roundtrip() {
        let command = Command::LoadHistory {
            peer_id: PeerId(42),
            anchor: Some(MessageId(10)),
            limit: 50,
            direction: HistoryDirection::Older,
        };
        let json = serde_json::to_string(&command).unwrap();
        let decoded: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, command);
    }

    #[test]
    fn test_shared_media_command_roundtrip() {
        let command = Command::LoadSharedMedia {
            peer_id: PeerId(42),
            filter: SharedMediaFilter::Photos,
            offset_id: Some(MessageId(10)),
            limit: 50,
        };
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
    }

    #[test]
    fn test_deferred_mvp_commands_are_marked() {
        assert!(Command::SignUp {
            first_name: "a".into(),
            last_name: "b".into()
        }
        .is_deferred_mvp());
        assert!(!Command::RequestQrLogin.is_deferred_mvp());
        assert!(!Command::PollQrLogin.is_deferred_mvp());
        assert!(Command::UpdateFolderFilter { folder_id: None }.is_deferred_mvp());
        assert!(!Command::LoadDialogs { folder_id: None }.is_deferred_mvp());
    }
}
