use super::*;

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) async fn handle_completion(&mut self, completion: Completion) {
        match completion {
            Completion::Cancelled { request_id, kind } => {
                self.tokens.remove(&request_id);
                self.translation_peers.remove(&request_id);
                self.pending_comments.remove(&request_id);
                self.pending_usernames.remove(&request_id);
                if kind == RequestKind::LoadDialogs {
                    self.dialogs_in_flight = false;
                }
                if self
                    .active_initial_history
                    .is_some_and(|(_, id)| id == request_id)
                {
                    self.active_initial_history = None;
                }
                if kind == RequestKind::DownloadMediaFile {
                    self.emit(Event::DownloadStopped { request_id }).await;
                }
                if matches!(kind, RequestKind::SendText | RequestKind::SendFormattedText) {
                    if let Some(local_id) = self.send_requests.remove(&request_id) {
                        self.state.mark_send_failed(&local_id);
                        self.emit(Event::MessageSendFailed {
                            local_id,
                            error: ApiError::Network("request cancelled".to_string()),
                        })
                        .await;
                    }
                }
            }
            Completion::Command {
                request_id,
                kind,
                result,
            } => {
                self.tokens.remove(&request_id);
                if kind == RequestKind::LoadDialogs {
                    self.dialogs_in_flight = false;
                }
                if self
                    .active_initial_history
                    .is_some_and(|(_, id)| id == request_id)
                {
                    self.active_initial_history = None;
                }
                if !matches!(kind, RequestKind::TranslateMessages) {
                    self.translation_peers.remove(&request_id);
                }
                if !matches!(kind, RequestKind::LoadComments) {
                    self.pending_comments.remove(&request_id);
                }
                match *result {
                    Ok(reply) => self.handle_reply(request_id, kind, reply).await,
                    Err(error) => {
                        self.search_scopes.remove(&request_id);
                        self.handle_request_error(request_id, kind, error).await
                    }
                }
            }
            Completion::ReadFlush {
                peer_id,
                up_to,
                result,
            } => match result {
                Ok(()) => {
                    self.emit(Event::ReadReceiptChanged {
                        peer_id,
                        up_to_message_id: up_to,
                    })
                    .await;
                }
                Err(error) => {
                    tracing::warn!(error = %error, "mark-read flush failed");
                }
            },
            Completion::Reconnect { request_id, result } => {
                self.reconnect_in_progress = false;
                match result {
                    Ok(()) => {
                        self.state.connection = ConnectionState::Connected;
                        self.emit(Event::Reconnected {
                            request_id: request_id.unwrap_or(RequestId(0)),
                        })
                        .await;
                        self.emit(Event::ConnectionChanged {
                            state: ConnectionState::Connected,
                        })
                        .await;
                    }
                    Err(error) => {
                        self.handle_request_error(
                            request_id.unwrap_or(RequestId(0)),
                            RequestKind::Reconnect,
                            error,
                        )
                        .await;
                    }
                }
            }
            Completion::UpdateReconcile {
                request_id,
                peer_id,
                result,
            } => match result {
                Ok(page) => {
                    let changed = self.state.merge_messages(&page.messages);
                    self.persist_messages_batch(&changed).await;
                    self.emit(Event::HistoryPageLoaded {
                        request_id,
                        peer_id,
                        messages: changed,
                        has_more: page.has_more,
                    })
                    .await;
                }
                Err(error) => {
                    self.emit_error(Some(request_id), error).await;
                }
            },
        }
    }

    pub(super) async fn handle_reply(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        reply: ActorReply,
    ) {
        match (kind, reply) {
            (RequestKind::RequestLoginCode, ActorReply::LoginCodeSent { phone }) => {
                self.state.auth_state = AuthState::WaitingForCode;
                self.state.auth_attempt = Some(request_id.0);
                self.emit(Event::CodeSent { request_id, phone }).await;
                self.emit(Event::AuthStateChanged {
                    request_id,
                    state: AuthState::WaitingForCode,
                })
                .await;
            }
            (RequestKind::SubmitLoginCode, ActorReply::SignIn(outcome)) => {
                self.handle_sign_in_outcome(request_id, outcome).await;
            }
            (RequestKind::CheckPassword, ActorReply::Password(outcome)) => match outcome {
                PasswordOutcome::Authorized { account_id } => {
                    self.complete_login(request_id, account_id).await;
                }
                PasswordOutcome::InvalidPassword => {
                    self.emit(Event::AuthFailed {
                        request_id,
                        error: ApiError::Auth("password_hash_invalid".to_string()),
                    })
                    .await;
                }
            },
            (RequestKind::SignUp, ActorReply::SignIn(outcome)) => {
                self.handle_sign_in_outcome(request_id, outcome).await;
            }
            (RequestKind::RequestQrLogin, ActorReply::QrLogin(outcome)) => match outcome {
                QrLoginOutcome::Token { url, expires_unix } => {
                    self.state.auth_state = AuthState::WaitingForCode;
                    self.emit(Event::QrLoginToken {
                        request_id,
                        url,
                        expires_unix,
                    })
                    .await;
                }
                QrLoginOutcome::Authorized { account_id } => {
                    self.complete_login(request_id, account_id).await;
                }
                QrLoginOutcome::PasswordRequired { hint } => {
                    self.state.auth_state = AuthState::WaitingForPassword;
                    self.emit(Event::PasswordRequired { request_id, hint })
                        .await;
                    self.emit(Event::AuthStateChanged {
                        request_id,
                        state: AuthState::WaitingForPassword,
                    })
                    .await;
                }
            },
            (RequestKind::RequestEmailCode, ActorReply::EmailCode(info)) => {
                self.emit(Event::EmailCodeSent {
                    request_id,
                    email_pattern: info.email_pattern,
                    length: info.length,
                })
                .await;
            }
            (RequestKind::SubmitEmailCode, ActorReply::EmailVerified(email)) => {
                self.emit(Event::EmailVerified { request_id, email }).await;
            }
            (RequestKind::CancelAuth, ActorReply::Unit) => {
                self.state.auth_state = AuthState::LoggedOut;
                self.state.auth_attempt = None;
                self.emit(Event::AuthStateChanged {
                    request_id,
                    state: AuthState::LoggedOut,
                })
                .await;
            }
            (RequestKind::LoadDialogs, ActorReply::Dialogs(page)) => {
                self.mark_connected_if_needed().await;
                self.state.dialogs_exhausted = !page.has_more && page.next_cursor.is_none();
                let changed_peers = self.state.merge_peers(&page.peers);
                let changed_dialogs = self.state.merge_dialogs(&page.dialogs);
                self.persist_dialogs_and_peers(&changed_peers, &changed_dialogs)
                    .await;
                let dialogs = self.state.sorted_dialogs(self.state.active_folder);
                let peers: Vec<Peer> = dialogs
                    .iter()
                    .filter_map(|dialog| self.state.peers.get(&dialog.peer_id).cloned())
                    .collect();
                self.emit(Event::DialogsLoaded {
                    request_id,
                    dialogs,
                    peers,
                })
                .await;
            }
            (RequestKind::LoadFolders, ActorReply::Folders(folders)) => {
                self.mark_connected_if_needed().await;
                self.state.folders = folders.clone();
                for folder in &folders {
                    self.persist_folder(folder).await;
                }
                self.emit(Event::FolderListLoaded {
                    request_id,
                    folders,
                })
                .await;
            }
            (
                RequestKind::LoadHistory,
                ActorReply::History {
                    peer_id,
                    anchored,
                    switched_peer,
                    page,
                },
            ) => {
                let changed = self.state.merge_messages(&page.messages);
                self.persist_messages_batch(&changed).await;
                let emitted = if anchored || switched_peer {
                    page.messages
                } else {
                    changed
                };
                self.emit(Event::HistoryPageLoaded {
                    request_id,
                    peer_id,
                    messages: emitted,
                    has_more: page.has_more,
                })
                .await;
            }
            (RequestKind::LoadMessage, ActorReply::Message(Some(message))) => {
                let changed = self.state.upsert_message(message.clone());
                if changed {
                    self.persist_message(&message).await;
                }
                self.emit(Event::MessageUpserted { message }).await;
            }
            (RequestKind::LoadComments, ActorReply::Comments(page)) => {
                let (peer_id, message_id) = self
                    .pending_comments
                    .remove(&request_id)
                    .unwrap_or((PeerId(0), MessageId(0)));
                self.emit(Event::CommentsLoaded {
                    request_id,
                    peer_id,
                    message_id,
                    discussion_peer_id: page.discussion_peer_id,
                    discussion_root_id: page.discussion_root_id,
                    comments: page.comments,
                    total_count: page.total_count,
                    has_more: page.has_more,
                })
                .await;
            }
            (RequestKind::LoadNewsFeed, ActorReply::NewsFeed(page)) => {
                self.emit(Event::NewsFeedLoaded { request_id, page }).await;
            }
            (RequestKind::ReadNewsFeed, ActorReply::NewsRead { position }) => {
                self.emit(Event::NewsReadMarked {
                    request_id,
                    position,
                })
                .await;
            }
            (
                RequestKind::TranslateMessages,
                ActorReply::Translations {
                    peer_id,
                    translations,
                },
            ) => {
                self.translation_peers.remove(&request_id);
                self.emit(Event::MessagesTranslated {
                    request_id,
                    peer_id,
                    translations,
                })
                .await;
            }
            (RequestKind::LoadInstantView, ActorReply::InstantView(page)) => {
                self.emit(Event::InstantViewLoaded { request_id, page })
                    .await;
            }
            (RequestKind::LoadStickerSets, ActorReply::StickerCatalog(catalog)) => {
                self.emit(Event::StickerCatalogLoaded {
                    request_id,
                    catalog,
                })
                .await;
            }
            (RequestKind::SendSticker, ActorReply::Sent(message)) => {
                self.state.upsert_message(message.clone());
                self.persist_message(&message).await;
                self.emit(Event::MessageUpserted { message }).await;
            }
            (RequestKind::LoadMessage, ActorReply::Message(None)) => {
                self.emit_error(
                    Some(request_id),
                    ApiError::NotFound("message not found".to_string()),
                )
                .await;
            }
            (
                RequestKind::SendText | RequestKind::SendFormattedText,
                ActorReply::Sent(mut message),
            ) => {
                let local_id = self.send_requests.remove(&request_id).or_else(|| {
                    self.state
                        .pending_sends
                        .values()
                        .find(|pending| pending.request_id == request_id)
                        .and_then(|pending| pending.message.local_id.clone())
                });
                if let Some(local_id) = local_id {
                    self.state.pending_sends.remove(&local_id);
                    message.send_state = SendState::Sent;
                    message.local_id = Some(local_id.clone());
                    self.state.upsert_message(message.clone());
                    self.persist_message(&message).await;
                    self.emit(Event::MessageSendAcked { local_id, message })
                        .await;
                } else {
                    self.state.upsert_message(message.clone());
                    self.persist_message(&message).await;
                    self.emit(Event::MessageUpserted { message }).await;
                }
            }
            (RequestKind::SendFormattedText, ActorReply::ScheduledSent { peer_id, message }) => {
                self.emit(Event::ScheduledMessagesLoaded {
                    request_id,
                    peer_id,
                    messages: vec![message],
                })
                .await;
            }
            (
                RequestKind::LoadScheduledMessages,
                ActorReply::ScheduledLoaded { peer_id, messages },
            ) => {
                self.emit(Event::ScheduledMessagesLoaded {
                    request_id,
                    peer_id,
                    messages,
                })
                .await;
            }
            (
                RequestKind::SendScheduledNow | RequestKind::DeleteScheduledMessages,
                ActorReply::ScheduledDeleted {
                    peer_id,
                    message_ids,
                },
            ) => {
                self.emit(Event::ScheduledMessagesDeleted {
                    request_id,
                    peer_id,
                    message_ids,
                })
                .await;
            }
            (RequestKind::LoadBotCommands, ActorReply::BotCommands { peer_id, commands }) => {
                self.emit(Event::BotCommandsLoaded {
                    request_id,
                    peer_id,
                    commands,
                })
                .await;
            }
            (RequestKind::QueryInlineBot, ActorReply::InlineBotResults { peer_id, results }) => {
                self.emit(Event::InlineBotResultsLoaded {
                    request_id,
                    peer_id,
                    results,
                })
                .await;
            }
            (RequestKind::SendInlineBotResult, ActorReply::Unit) => {}
            (
                RequestKind::PressBotCallback,
                ActorReply::BotCallback {
                    peer_id,
                    message_id,
                    answer,
                },
            ) => {
                self.emit(Event::BotCallbackAnswered {
                    request_id,
                    peer_id,
                    message_id,
                    answer,
                })
                .await;
            }
            (
                RequestKind::StreamMediaChunk,
                ActorReply::StreamChunk {
                    peer_id,
                    message_id,
                    chunk,
                },
            ) => {
                self.emit(Event::MediaChunkLoaded {
                    request_id,
                    peer_id,
                    message_id,
                    offset: chunk.offset,
                    bytes: chunk.bytes,
                    total_size: chunk.total_size,
                    eof: chunk.eof,
                })
                .await;
            }
            (
                RequestKind::DownloadThumbnail,
                ActorReply::Thumbnail {
                    peer_id,
                    message_id,
                    path: Some(path),
                },
            ) => {
                self.emit(Event::ThumbnailReady {
                    request_id,
                    peer_id,
                    message_id,
                    path,
                })
                .await;
            }
            (
                RequestKind::DownloadThumbnail,
                ActorReply::Thumbnail {
                    peer_id,
                    message_id,
                    path: None,
                },
            ) => {
                self.emit(Event::ThumbnailFailed {
                    request_id,
                    peer_id,
                    message_id,
                    retryable: false,
                })
                .await;
            }
            (
                RequestKind::DownloadThumbnail,
                ActorReply::ThumbnailFailed {
                    peer_id,
                    message_id,
                    retryable,
                },
            ) => {
                self.emit(Event::ThumbnailFailed {
                    request_id,
                    peer_id,
                    message_id,
                    retryable,
                })
                .await;
            }
            (RequestKind::SendMedia, ActorReply::Sent(message)) => {
                self.state.upsert_message(message.clone());
                self.persist_message(&message).await;
                self.emit(Event::MessageUpserted { message }).await;
            }
            (RequestKind::UploadFile, ActorReply::Sent(message)) => {
                self.state.upsert_message(message.clone());
                self.persist_message(&message).await;
                self.emit(Event::UploadFinished {
                    request_id,
                    message: Some(message.clone()),
                })
                .await;
                self.emit(Event::MessageUpserted { message }).await;
            }
            (
                RequestKind::DownloadMedia | RequestKind::DownloadMediaFile,
                ActorReply::Downloaded {
                    peer_id,
                    message_id,
                    path,
                    bytes,
                },
            ) => {
                self.emit(Event::DownloadProgress {
                    request_id,
                    peer_id,
                    message_id,
                    downloaded: bytes.unwrap_or(0),
                    total: bytes,
                })
                .await;
                self.emit(Event::DownloadFinished {
                    request_id,
                    path: Some(path),
                })
                .await;
            }
            (RequestKind::SendAlbum, ActorReply::SentMany(messages))
            | (RequestKind::ForwardMessages, ActorReply::SentMany(messages)) => {
                for message in messages {
                    self.state.upsert_message(message.clone());
                    self.persist_message(&message).await;
                    self.emit(Event::MessageUpserted { message }).await;
                }
            }
            (RequestKind::EditMessage, ActorReply::Sent(message)) => {
                self.state.upsert_message(message.clone());
                self.persist_message(&message).await;
                self.emit(Event::MessageEdited { message }).await;
            }
            (
                RequestKind::DeleteMessages,
                ActorReply::Deleted {
                    peer_id,
                    message_ids,
                },
            ) => {
                for message_id in message_ids {
                    self.state.delete_message(peer_id, message_id);
                    if let Some(store) = &self.store {
                        let _ = store.delete_message(peer_id.0, message_id.0 as i64).await;
                    }
                    self.emit_deleted_message(peer_id, message_id).await;
                }
            }
            (RequestKind::SendTyping, ActorReply::Typing { peer_id }) => {
                self.emit(Event::TypingChanged {
                    peer_id,
                    typing: true,
                })
                .await;
                let deadline = Instant::now() + self.config.typing_ttl;
                self.state.schedule_typing(peer_id, deadline);
            }
            (RequestKind::SearchLocal, ActorReply::SearchResults { query, messages })
            | (RequestKind::SearchGlobal, ActorReply::SearchResults { query, messages })
            | (RequestKind::SearchInChat, ActorReply::SearchResults { query, messages }) => {
                let scope = self
                    .search_scopes
                    .remove(&request_id)
                    .unwrap_or(match kind {
                        RequestKind::SearchLocal => SearchScope::Local,
                        RequestKind::SearchGlobal => SearchScope::Global,
                        RequestKind::SearchInChat => self
                            .state
                            .active_peer
                            .map(SearchScope::Chat)
                            .unwrap_or(SearchScope::Global),
                        _ => SearchScope::Global,
                    });
                if self.latest_search.get(&scope) == Some(&request_id) {
                    self.emit(Event::SearchResults {
                        request_id,
                        query,
                        messages,
                    })
                    .await;
                }
            }
            (RequestKind::LoadSelf, ActorReply::Peer(peer))
            | (RequestKind::UpdateProfile, ActorReply::Peer(peer)) => {
                self.mark_connected_if_needed().await;
                self.state.peers.insert(peer.id, peer.clone());
                self.emit(Event::SelfUpdated { peer }).await;
            }
            (RequestKind::LoadSessions, ActorReply::Sessions(sessions))
            | (RequestKind::TerminateSession, ActorReply::Sessions(sessions)) => {
                let session_ids = sessions.into_iter().map(|session| session.id).collect();
                self.emit(Event::SessionListUpdated {
                    request_id,
                    session_ids,
                })
                .await;
            }
            (RequestKind::StartAccount, ActorReply::Unit) => {
                self.state.connection = ConnectionState::Connected;
                self.emit(Event::ConnectionChanged {
                    state: ConnectionState::Connected,
                })
                .await;
            }
            (RequestKind::StopAccount, ActorReply::Unit) => {
                self.state.connection = ConnectionState::Disconnected;
                self.emit(Event::ConnectionChanged {
                    state: ConnectionState::Disconnected,
                })
                .await;
            }
            (RequestKind::LogoutAccount, ActorReply::Unit) => {
                self.state.auth_state = AuthState::LoggedOut;
                self.state.connection = ConnectionState::Disconnected;
                self.emit(Event::AuthStateChanged {
                    request_id,
                    state: AuthState::LoggedOut,
                })
                .await;
                if let (Some(store), Ok(account_id)) =
                    (&self.store, self.config.account_id.0.parse::<i64>())
                {
                    let _ = store.remove_account(account_id).await;
                }
            }
            (
                RequestKind::SendReaction,
                ActorReply::ReactionSent {
                    peer_id,
                    message_id,
                    reaction,
                },
            ) => {
                let reactions =
                    self.state
                        .messages
                        .get_mut(&(peer_id, message_id))
                        .map(|message| {
                            tgx_core::model::apply_reaction_choice(
                                &mut message.reactions,
                                reaction.as_ref(),
                            );
                            message.reactions.clone()
                        });
                if let Some(reactions) = reactions {
                    self.emit(Event::MessageReactionsUpdated {
                        peer_id,
                        message_id,
                        reactions,
                    })
                    .await;
                }
            }
            (RequestKind::LoadAvailableReactions, ActorReply::AvailableReactions(reactions)) => {
                self.emit(Event::AvailableReactionsLoaded {
                    request_id,
                    reactions,
                })
                .await;
            }
            (
                RequestKind::LoadContacts
                | RequestKind::SearchContacts
                | RequestKind::AddContact
                | RequestKind::DeleteContact,
                ActorReply::Contacts(contacts),
            ) => {
                self.emit(Event::ContactsLoaded {
                    request_id,
                    contacts,
                })
                .await;
            }
            (RequestKind::ResolveUsername, ActorReply::ResolvedPeer { username, peer }) => {
                self.pending_usernames.remove(&request_id);
                let mut resolved = peer;
                if let Some(peer) = resolved.as_ref() {
                    let changed = self.state.merge_peers(std::slice::from_ref(peer));
                    let merged = self
                        .state
                        .peers
                        .get(&peer.id)
                        .cloned()
                        .unwrap_or_else(|| peer.clone());
                    if let Some(updated) = changed.into_iter().next() {
                        self.persist.enqueue_peer(&updated);
                        self.emit(Event::PeerUpdated {
                            peer: updated.clone(),
                        })
                        .await;
                    }
                    resolved = Some(merged);
                }
                self.emit(Event::PeerResolved {
                    request_id,
                    username,
                    peer: resolved,
                })
                .await;
            }
            (
                RequestKind::LoadBlockedPeers | RequestKind::BlockPeer | RequestKind::UnblockPeer,
                ActorReply::BlockedPeers(peers),
            ) => {
                self.emit(Event::BlockedPeersLoaded { request_id, peers })
                    .await;
            }
            (RequestKind::CreateGroup, ActorReply::GroupCreated(peer)) => {
                self.state.peers.insert(peer.id, peer.clone());
                self.emit(Event::ChatCreated { request_id, peer }).await;
            }
            (RequestKind::ExportInviteLink, ActorReply::InviteLinkExported { peer_id, link }) => {
                self.emit(Event::InviteLinkExported {
                    request_id,
                    peer_id,
                    link,
                })
                .await;
            }
            (RequestKind::CheckInviteLink, ActorReply::InviteChecked(info)) => {
                self.emit(Event::InviteLinkChecked { request_id, info })
                    .await;
            }
            (RequestKind::ImportInviteLink, ActorReply::InviteJoined(info)) => {
                self.emit(Event::InviteLinkJoined { request_id, info })
                    .await;
            }
            (RequestKind::JoinChannel, ActorReply::ChatJoined { peer_id, as_news }) => {
                if let Some(peer) = self.state.peers.get_mut(&peer_id) {
                    peer.apply_channel_join(as_news);
                    let updated = peer.clone();
                    self.persist.enqueue_peer(&updated);
                }
                self.emit(Event::ChatJoined {
                    request_id,
                    peer_id,
                    as_news,
                })
                .await;
            }
            (RequestKind::LoadChatAdmin, ActorReply::ChatAdmin(info)) => {
                self.emit(Event::ChatAdminLoaded { request_id, info }).await;
            }
            (
                RequestKind::EditAdmin
                | RequestKind::BanMember
                | RequestKind::UnbanMember
                | RequestKind::InviteMembers
                | RequestKind::EditChatTitle,
                ActorReply::ChatAdminUpdated(info),
            ) => {
                self.emit(Event::ChatAdminUpdated { request_id, info })
                    .await;
            }
            (RequestKind::LoadChatStatistics, ActorReply::ChatStatistics(statistics)) => {
                self.emit(Event::ChatStatisticsLoaded {
                    request_id,
                    statistics,
                })
                .await;
            }
            (RequestKind::LeaveChat, ActorReply::ChatLeft { peer_id }) => {
                self.emit(Event::ChatLeft {
                    request_id,
                    peer_id,
                })
                .await;
            }
            _ => {
                self.emit_error(
                    Some(request_id),
                    ApiError::Internal("unexpected runtime reply".to_string()),
                )
                .await;
            }
        }
    }

    pub(super) async fn handle_sign_in_outcome(
        &mut self,
        request_id: RequestId,
        outcome: SignInOutcome,
    ) {
        match outcome {
            SignInOutcome::Authorized { account_id } => {
                self.complete_login(request_id, account_id).await;
            }
            SignInOutcome::PasswordRequired { hint } => {
                self.state.auth_state = AuthState::WaitingForPassword;
                self.emit(Event::PasswordRequired { request_id, hint })
                    .await;
                self.emit(Event::AuthStateChanged {
                    request_id,
                    state: AuthState::WaitingForPassword,
                })
                .await;
            }
            SignInOutcome::EmailRequired { email_pattern } => {
                self.emit(Event::EmailRequired {
                    request_id,
                    email_pattern,
                })
                .await;
            }
            SignInOutcome::SignUpRequired => {
                self.state.auth_state = AuthState::LoggedOut;
                self.state.auth_attempt = None;
                self.emit(Event::AuthFailed {
                    request_id,
                    error: ApiError::Auth("sign_up_required".to_string()),
                })
                .await;
            }
            SignInOutcome::InvalidCode => {
                self.emit(Event::AuthFailed {
                    request_id,
                    error: ApiError::Auth("phone_code_invalid".to_string()),
                })
                .await;
            }
            SignInOutcome::Expired => {
                self.state.auth_state = AuthState::LoggedOut;
                self.state.auth_attempt = None;
                self.emit(Event::AuthFailed {
                    request_id,
                    error: ApiError::Auth("phone_code_expired".to_string()),
                })
                .await;
            }
        }
    }

    pub(super) async fn mark_connected_if_needed(&mut self) {
        if self.state.connection != ConnectionState::Connected {
            self.state.connection = ConnectionState::Connected;
            self.emit(Event::ConnectionChanged {
                state: ConnectionState::Connected,
            })
            .await;
        }
    }

    pub(super) async fn complete_login(&mut self, request_id: RequestId, account_id: AccountId) {
        self.config.account_id = account_id.clone();
        self.state.auth_state = AuthState::Authorized;
        self.state.auth_attempt = None;
        self.auth_request = None;
        self.emit(Event::LoginCompleted {
            request_id,
            account_id,
        })
        .await;
        self.emit(Event::AuthStateChanged {
            request_id,
            state: AuthState::Authorized,
        })
        .await;
        self.mark_connected_if_needed().await;
    }

    pub(super) async fn handle_request_error(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        error: ApiError,
    ) {
        if let Some(seconds) = flood_wait_seconds(&error.to_string()) {
            self.state.set_flood_wait(Instant::now(), seconds);
            self.emit(Event::FloodWaitStarted {
                request_id,
                seconds,
            })
            .await;
        }
        let is_auth_request = matches!(
            kind,
            RequestKind::RequestLoginCode
                | RequestKind::SubmitLoginCode
                | RequestKind::CheckPassword
                | RequestKind::SignUp
                | RequestKind::RequestQrLogin
                | RequestKind::RequestEmailCode
                | RequestKind::SubmitEmailCode
                | RequestKind::CancelAuth
        );
        if !is_auth_request && is_invalid_session_error(&error.to_string()) {
            self.state.auth_state = AuthState::LoggedOut;
            self.state.connection = ConnectionState::Disconnected;
            self.emit(Event::SessionRevoked {
                error: error.clone(),
            })
            .await;
            self.emit(Event::AuthStateChanged {
                request_id,
                state: AuthState::LoggedOut,
            })
            .await;
        }

        match kind {
            RequestKind::SendText => {
                if let Some(local_id) = self.send_requests.remove(&request_id) {
                    self.state.mark_send_failed(&local_id);
                    self.emit(Event::MessageSendFailed { local_id, error })
                        .await;
                } else {
                    self.emit_error(Some(request_id), error).await;
                }
            }
            RequestKind::RequestLoginCode
            | RequestKind::SubmitLoginCode
            | RequestKind::CheckPassword
            | RequestKind::SignUp
            | RequestKind::RequestQrLogin
            | RequestKind::RequestEmailCode
            | RequestKind::SubmitEmailCode
            | RequestKind::CancelAuth => {
                self.emit(Event::AuthFailed { request_id, error }).await;
            }
            RequestKind::Reconnect => {
                if !is_invalid_session_error(&error.to_string()) {
                    self.state.connection = ConnectionState::Disconnected;
                    self.emit(Event::ConnectionChanged {
                        state: ConnectionState::Disconnected,
                    })
                    .await;
                }
                self.emit_error(Some(request_id), error).await;
            }
            RequestKind::LoadNewsFeed => {
                self.emit(Event::NewsFeedFailed { request_id, error }).await;
            }
            RequestKind::ReadNewsFeed => {
                tracing::warn!(error = %error, "news read frontier update failed");
            }
            RequestKind::TranslateMessages => {
                if let Some(peer_id) = self.translation_peers.remove(&request_id) {
                    self.emit(Event::MessageTranslationFailed {
                        request_id,
                        peer_id,
                        error,
                    })
                    .await;
                } else {
                    self.emit_error(Some(request_id), error).await;
                }
            }
            RequestKind::LoadInstantView => {
                self.emit(Event::InstantViewFailed { request_id, error })
                    .await;
            }
            RequestKind::LoadStickerSets => {
                self.emit(Event::StickerCatalogFailed { request_id, error })
                    .await;
            }
            RequestKind::LoadAvailableReactions => {
                self.emit(Event::AvailableReactionsFailed { request_id, error })
                    .await;
            }
            RequestKind::ResolveUsername => {
                let username = self
                    .pending_usernames
                    .remove(&request_id)
                    .unwrap_or_default();
                self.emit(Event::PeerResolved {
                    request_id,
                    username,
                    peer: None,
                })
                .await;
            }
            RequestKind::LoadContacts
            | RequestKind::SearchContacts
            | RequestKind::AddContact
            | RequestKind::DeleteContact
            | RequestKind::LoadBlockedPeers
            | RequestKind::BlockPeer
            | RequestKind::UnblockPeer
            | RequestKind::CreateGroup => {
                self.emit(Event::ContactsFailed { request_id, error }).await;
            }
            RequestKind::ExportInviteLink
            | RequestKind::CheckInviteLink
            | RequestKind::ImportInviteLink => {
                self.emit(Event::InviteLinkFailed { request_id, error })
                    .await;
            }
            RequestKind::JoinChannel => {
                self.emit(Event::ChatJoinFailed { request_id, error }).await;
            }
            RequestKind::LoadChatAdmin
            | RequestKind::EditAdmin
            | RequestKind::BanMember
            | RequestKind::UnbanMember
            | RequestKind::InviteMembers
            | RequestKind::EditChatTitle => {
                self.emit(Event::ChatAdminFailed { request_id, error })
                    .await;
            }
            RequestKind::LoadChatStatistics => {
                self.emit(Event::ChatStatisticsFailed { request_id, error })
                    .await;
            }
            RequestKind::LoadComments => {
                let (peer_id, message_id) = self
                    .pending_comments
                    .remove(&request_id)
                    .unwrap_or((PeerId(0), MessageId(0)));
                self.emit(Event::CommentsFailed {
                    request_id,
                    peer_id,
                    message_id,
                    error,
                })
                .await;
            }
            // Thumbnails are best-effort decoration; failures must not surface as user errors.
            RequestKind::DownloadThumbnail => {}
            _ => {
                self.emit_error(Some(request_id), error).await;
            }
        }
    }
}
