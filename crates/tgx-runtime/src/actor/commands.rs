use super::support::{
    account_info, message_from_record, message_id_query, reconnect_with_backoff, search_kind,
    search_local,
};
use super::*;

const STREAM_CHUNK_MAX_RETRIES: u32 = 2;
const STREAM_CHUNK_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(100);

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) async fn handle_command(&mut self, envelope: CommandEnvelope) {
        let CommandEnvelope {
            request_id,
            command,
        } = envelope;
        tracing::debug!(
            account = %self.config.account_id,
            request_id = %request_id,
            command = command.name(),
            "runtime command"
        );
        let now = Instant::now();
        if let Some(seconds) = self.state.flood_wait_remaining(now) {
            if !matches!(
                command,
                Command::CancelAuth | Command::CancelDownload { .. } | Command::CancelUpload { .. }
            ) {
                self.emit_error(
                    Some(request_id),
                    ApiError::Network(format!("FLOOD_WAIT_{}", seconds)),
                )
                .await;
                return;
            }
        }

        match command {
            Command::RequestLoginCode { phone } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                let phone_for_call = phone.clone();
                self.spawn_request(request_id, RequestKind::RequestLoginCode, async move {
                    backend.request_login_code(phone_for_call).await?;
                    Ok(ActorReply::LoginCodeSent { phone })
                });
            }
            Command::SubmitLoginCode { code } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SubmitLoginCode, async move {
                    let outcome = backend.submit_login_code(code).await?;
                    Ok(ActorReply::SignIn(outcome))
                });
            }
            Command::CheckPassword { password } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::CheckPassword, async move {
                    let outcome = backend.check_password(password).await?;
                    Ok(ActorReply::Password(outcome))
                });
            }
            Command::SignUp {
                first_name,
                last_name,
            } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SignUp, async move {
                    let outcome = backend.sign_up(first_name, last_name).await?;
                    Ok(ActorReply::SignIn(outcome))
                });
            }
            Command::RequestQrLogin | Command::PollQrLogin => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::RequestQrLogin, async move {
                    let outcome = backend.request_qr_login().await?;
                    Ok(ActorReply::QrLogin(outcome))
                });
            }
            Command::RequestEmailCode { email } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::RequestEmailCode, async move {
                    let info = backend.request_email_code(email).await?;
                    Ok(ActorReply::EmailCode(info))
                });
            }
            Command::SubmitEmailCode { code } => {
                self.auth_request = Some(request_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SubmitEmailCode, async move {
                    let email = backend.verify_email_code(code).await?;
                    Ok(ActorReply::EmailVerified(email))
                });
            }
            Command::CancelAuth => {
                if let Some(auth_id) = self.auth_request.take() {
                    self.cancel_request(auth_id);
                }
                self.state.auth_attempt = None;
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::CancelAuth, async move {
                    backend.cancel_auth().await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::LoadDialogs { folder_id } => {
                self.state.active_folder = folder_id;
                if self.state.dialogs_exhausted && !self.state.dialogs.is_empty() {
                    let dialogs = self.state.sorted_dialogs(folder_id);
                    let peers = dialogs
                        .iter()
                        .filter_map(|dialog| self.state.peers.get(&dialog.peer_id).cloned())
                        .collect();
                    self.emit(Event::DialogsLoaded {
                        request_id,
                        dialogs,
                        peers,
                    })
                    .await;
                    return;
                }
                if self.dialogs_in_flight {
                    return;
                }
                self.dialogs_in_flight = true;
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadDialogs, async move {
                    let page = backend.load_dialogs(folder_id, None, 100).await?;
                    Ok(ActorReply::Dialogs(page))
                });
            }
            Command::LoadNewsFeed {
                feed_type,
                offset,
                query,
                refresh,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadNewsFeed, async move {
                    let page = backend
                        .load_news_feed(feed_type, offset, query, refresh, 30)
                        .await?;
                    Ok(ActorReply::NewsFeed(page))
                });
            }
            Command::ReadNewsFeed { position } => {
                let backend = self.backend.clone();
                let requested = position.clone();
                self.spawn_request(request_id, RequestKind::ReadNewsFeed, async move {
                    backend.read_news_feed(position).await?;
                    Ok(ActorReply::NewsRead {
                        position: requested,
                    })
                });
            }
            Command::TranslateMessages {
                peer_id,
                message_ids,
                to_lang,
            } => {
                self.translation_peers.insert(request_id, peer_id);
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::TranslateMessages, async move {
                    let translations = backend
                        .translate_messages(peer_id, message_ids, to_lang)
                        .await?;
                    Ok(ActorReply::Translations {
                        peer_id,
                        translations,
                    })
                });
            }
            Command::LoadInstantView { url } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadInstantView, async move {
                    let page = backend.load_instant_view(url).await?;
                    Ok(ActorReply::InstantView(page))
                });
            }
            Command::LoadStickerSets => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadStickerSets, async move {
                    let catalog = backend.load_sticker_catalog().await?;
                    Ok(ActorReply::StickerCatalog(catalog))
                });
            }
            Command::SendSticker {
                peer_id,
                sticker_id,
                reply_to,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendSticker, async move {
                    let sent = backend.send_sticker(peer_id, sticker_id, reply_to).await?;
                    Ok(ActorReply::Sent(sent))
                });
            }
            Command::SendReaction { .. }
            | Command::LoadAvailableReactions
            | Command::LoadContacts
            | Command::SearchContacts { .. }
            | Command::ResolveUsername { .. }
            | Command::AddContact { .. }
            | Command::DeleteContact { .. }
            | Command::LoadBlockedPeers
            | Command::BlockPeer { .. }
            | Command::UnblockPeer { .. }
            | Command::CreateGroup { .. }
            | Command::ExportInviteLink { .. }
            | Command::CheckInviteLink { .. }
            | Command::ImportInviteLink { .. }
            | Command::JoinChannel { .. }
            | Command::LoadChatAdmin { .. }
            | Command::EditAdmin { .. }
            | Command::BanMember { .. }
            | Command::UnbanMember { .. }
            | Command::InviteMembers { .. }
            | Command::LeaveChat { .. }
            | Command::EditChatTitle { .. }
            | Command::LoadChatStatistics { .. }
            | Command::LoadSharedMediaCounts { .. } => {
                self.handle_community_command(request_id, command);
            }
            Command::RefreshDialogs => {
                if self.dialogs_in_flight {
                    return;
                }
                self.dialogs_in_flight = true;
                let folder_id = self.state.active_folder;
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadDialogs, async move {
                    let page = backend.load_dialogs(folder_id, None, 100).await?;
                    Ok(ActorReply::Dialogs(page))
                });
            }
            Command::LoadFolders => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadFolders, async move {
                    let folders = backend.load_folders().await?;
                    Ok(ActorReply::Folders(folders))
                });
            }
            Command::SetFolderPeer {
                folder_id,
                peer_id,
                include,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SetFolderPeer, async move {
                    let folders = backend.set_folder_peer(folder_id, peer_id, include).await?;
                    Ok(ActorReply::Folders(folders))
                });
            }
            Command::LoadHistory {
                peer_id,
                anchor,
                limit,
                direction,
            } => {
                let switched_peer = self.state.active_peer != Some(peer_id);
                self.state.active_peer = Some(peer_id);
                let anchored = anchor.is_some();
                if !anchored {
                    if let Some((prev_peer, prev_req)) = self.active_initial_history.take() {
                        if prev_peer != peer_id {
                            self.cancel_request(prev_req);
                        }
                    }
                    self.active_initial_history = Some((peer_id, request_id));
                }
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadHistory, async move {
                    let page = backend
                        .load_history(peer_id, anchor, limit, direction)
                        .await?;
                    Ok(ActorReply::History {
                        peer_id,
                        anchored,
                        switched_peer,
                        page,
                    })
                });
            }
            Command::LoadMessage {
                peer_id,
                message_id,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadMessage, async move {
                    let message = backend.load_message(peer_id, message_id).await?;
                    Ok(ActorReply::Message(message))
                });
            }
            Command::LoadComments {
                peer_id,
                message_id,
                anchor,
                limit,
            } => {
                self.pending_comments
                    .insert(request_id, (peer_id, message_id));
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadComments, async move {
                    let page = backend
                        .load_comments(peer_id, message_id, anchor, limit)
                        .await?;
                    Ok(ActorReply::Comments(page))
                });
            }
            Command::MarkRead {
                peer_id,
                up_to_message_id,
            } => {
                self.state.active_peer = Some(peer_id);
                let existing = self
                    .state
                    .pending_reads
                    .get(&peer_id)
                    .map(|pending| pending.up_to)
                    .unwrap_or(MessageId(0));
                let up_to = existing.max(up_to_message_id);
                let deadline = now + self.config.read_receipt_debounce;
                self.state
                    .pending_reads
                    .insert(peer_id, PendingRead { up_to, deadline });
                if self.state.update_unread(peer_id, 0) {
                    self.emit(Event::UnreadChanged {
                        peer_id,
                        unread_count: 0,
                    })
                    .await;
                    self.enqueue_unread_persist(peer_id);
                }
            }
            Command::SendText {
                peer_id,
                text,
                reply_to,
            } => {
                let (local_id, message) = self.state.new_local_message(peer_id, text, reply_to);
                self.state.pending_sends.insert(
                    local_id.clone(),
                    PendingSend {
                        request_id,
                        message: message.clone(),
                        attempts: 0,
                    },
                );
                self.send_requests.insert(request_id, local_id.clone());
                self.emit(Event::MessageUpserted {
                    message: message.clone(),
                })
                .await;
                let backend = self.backend.clone();
                let text = message.text.clone();
                self.spawn_request(request_id, RequestKind::SendText, async move {
                    let sent = backend.send_text(peer_id, text, reply_to).await?;
                    Ok(ActorReply::Sent(sent))
                });
            }
            Command::SendFormattedText {
                peer_id,
                text,
                entities,
                reply_to,
                schedule_date,
            } => {
                if schedule_date.is_some() {
                    let backend = self.backend.clone();
                    self.spawn_request(request_id, RequestKind::SendFormattedText, async move {
                        let sent = backend
                            .send_formatted_text(peer_id, text, entities, reply_to, schedule_date)
                            .await?;
                        Ok(ActorReply::ScheduledSent {
                            peer_id,
                            message: sent,
                        })
                    });
                } else {
                    let (local_id, mut message) =
                        self.state.new_local_message(peer_id, text, reply_to);
                    message.entities = entities.clone();
                    self.state.pending_sends.insert(
                        local_id.clone(),
                        PendingSend {
                            request_id,
                            message: message.clone(),
                            attempts: 0,
                        },
                    );
                    self.send_requests.insert(request_id, local_id.clone());
                    self.emit(Event::MessageUpserted {
                        message: message.clone(),
                    })
                    .await;
                    let backend = self.backend.clone();
                    let text = message.text.clone();
                    self.spawn_request(request_id, RequestKind::SendFormattedText, async move {
                        let sent = backend
                            .send_formatted_text(peer_id, text, entities, reply_to, None)
                            .await?;
                        Ok(ActorReply::Sent(sent))
                    });
                }
            }
            Command::LoadScheduledMessages { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadScheduledMessages, async move {
                    let messages = backend.load_scheduled_messages(peer_id).await?;
                    Ok(ActorReply::ScheduledLoaded { peer_id, messages })
                });
            }
            Command::SendScheduledNow {
                peer_id,
                message_ids,
            } => {
                let backend = self.backend.clone();
                let ids_for_call = message_ids.clone();
                self.spawn_request(request_id, RequestKind::SendScheduledNow, async move {
                    backend.send_scheduled_now(peer_id, ids_for_call).await?;
                    Ok(ActorReply::ScheduledDeleted {
                        peer_id,
                        message_ids,
                    })
                });
            }
            Command::DeleteScheduledMessages {
                peer_id,
                message_ids,
            } => {
                let backend = self.backend.clone();
                let ids_for_call = message_ids.clone();
                self.spawn_request(
                    request_id,
                    RequestKind::DeleteScheduledMessages,
                    async move {
                        backend
                            .delete_scheduled_messages(peer_id, ids_for_call)
                            .await?;
                        Ok(ActorReply::ScheduledDeleted {
                            peer_id,
                            message_ids,
                        })
                    },
                );
            }
            Command::LoadBotCommands { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadBotCommands, async move {
                    let commands = backend.load_bot_commands(peer_id).await?;
                    Ok(ActorReply::BotCommands { peer_id, commands })
                });
            }
            Command::QueryInlineBot {
                peer_id,
                bot_username,
                query,
                offset,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::QueryInlineBot, async move {
                    let results = backend
                        .query_inline_bot(peer_id, bot_username, query, offset)
                        .await?;
                    Ok(ActorReply::InlineBotResults { peer_id, results })
                });
            }
            Command::SendInlineBotResult {
                peer_id,
                query_id,
                result_id,
                reply_to,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendInlineBotResult, async move {
                    backend
                        .send_inline_bot_result(peer_id, query_id, result_id, reply_to)
                        .await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::PressBotCallback {
                peer_id,
                message_id,
                data,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::PressBotCallback, async move {
                    let answer = backend
                        .press_bot_callback(peer_id, message_id, data)
                        .await?;
                    Ok(ActorReply::BotCallback {
                        peer_id,
                        message_id,
                        answer,
                    })
                });
            }
            Command::SendMedia {
                peer_id,
                media_path,
                caption,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendMedia, async move {
                    let sent = backend.send_media(peer_id, media_path, caption).await?;
                    Ok(ActorReply::Sent(sent))
                });
            }
            Command::SendAlbum {
                peer_id,
                media_paths,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendAlbum, async move {
                    let sent = backend.send_album(peer_id, media_paths).await?;
                    Ok(ActorReply::SentMany(sent))
                });
            }
            Command::EditMessage {
                peer_id,
                message_id,
                text,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::EditMessage, async move {
                    let edited = backend.edit_message(peer_id, message_id, text).await?;
                    Ok(ActorReply::Sent(edited))
                });
            }
            Command::DeleteMessages {
                peer_id,
                message_ids,
            } => {
                let backend = self.backend.clone();
                let ids_for_call = message_ids.clone();
                self.spawn_request(request_id, RequestKind::DeleteMessages, async move {
                    backend.delete_messages(peer_id, ids_for_call).await?;
                    Ok(ActorReply::Deleted {
                        peer_id,
                        message_ids,
                    })
                });
            }
            Command::ForwardMessages {
                from_peer,
                to_peer,
                message_ids,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::ForwardMessages, async move {
                    let sent = backend
                        .forward_messages(from_peer, to_peer, message_ids)
                        .await?;
                    Ok(ActorReply::SentMany(sent))
                });
            }
            Command::SendTyping { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendTyping, async move {
                    backend.send_typing(peer_id).await?;
                    Ok(ActorReply::Typing { peer_id })
                });
            }
            Command::StreamMediaChunk {
                peer_id,
                message_id,
                offset,
                limit,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::StreamMediaChunk, async move {
                    let mut retries = 0u32;
                    let chunk = loop {
                        match backend
                            .stream_media_chunk(peer_id, message_id, offset, limit)
                            .await
                        {
                            Ok(chunk) => break chunk,
                            Err(error)
                                if retries < STREAM_CHUNK_MAX_RETRIES
                                    && matches!(error, ApiError::Network(_)) =>
                            {
                                retries += 1;
                                tokio::time::sleep(STREAM_CHUNK_RETRY_DELAY * retries).await;
                            }
                            Err(error) => return Err(error),
                        }
                    };
                    Ok(ActorReply::StreamChunk {
                        peer_id,
                        message_id,
                        chunk,
                    })
                });
            }
            Command::DownloadMedia {
                peer_id,
                message_id,
            } => {
                let backend = self.backend.clone();
                let target_path = self
                    .config
                    .media_cache_root
                    .join(format!("peer_{}_msg_{}.bin", peer_id.0, message_id.0));
                let target_for_reply = target_path.clone();
                self.spawn_request(request_id, RequestKind::DownloadMedia, async move {
                    let target_str = target_path.to_string_lossy().into_owned();
                    let bytes = backend
                        .download_media(peer_id, message_id, target_str)
                        .await?;
                    Ok(ActorReply::Downloaded {
                        peer_id,
                        message_id,
                        path: target_for_reply.to_string_lossy().into_owned(),
                        bytes,
                    })
                });
            }
            Command::DownloadMediaFile {
                peer_id,
                message_id,
                target_path,
            } => {
                let backend = self.backend.clone();
                let event_tx = self.event_tx.clone();
                let target_for_reply = target_path.clone();
                let progress: crate::backend::DownloadProgressCallback =
                    Arc::new(move |downloaded, total| {
                        let _ = event_tx.try_send(Event::DownloadProgress {
                            request_id,
                            peer_id,
                            message_id,
                            downloaded,
                            total,
                        });
                    });
                self.spawn_request(request_id, RequestKind::DownloadMediaFile, async move {
                    let bytes = backend
                        .download_media_file(peer_id, message_id, target_path, progress)
                        .await?;
                    Ok(ActorReply::Downloaded {
                        peer_id,
                        message_id,
                        path: target_for_reply,
                        bytes,
                    })
                });
            }
            Command::DownloadThumbnail {
                peer_id,
                message_id,
            } => {
                let target_path = self
                    .config
                    .media_cache_root
                    .join("thumbs")
                    .join(format!("peer_{}_msg_{}.jpg", peer_id.0, message_id.0));
                if crate::thumbnail_cache::usable_cached_thumbnail_size(&target_path)
                    .await
                    .is_some()
                {
                    self.emit(Event::ThumbnailReady {
                        request_id,
                        peer_id,
                        message_id,
                        path: target_path.to_string_lossy().into_owned(),
                    })
                    .await;
                    return;
                }
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::DownloadThumbnail, async move {
                    let target_str = target_path.to_string_lossy().into_owned();
                    match backend
                        .download_media_thumbnail(peer_id, message_id, target_str.clone())
                        .await
                    {
                        Ok(size) => Ok(ActorReply::Thumbnail {
                            peer_id,
                            message_id,
                            path: size.map(|_| target_str),
                        }),
                        Err(error) => {
                            tracing::debug!(
                                error = %error,
                                "thumbnail download failed"
                            );
                            let retryable = !matches!(
                                error,
                                ApiError::Auth(_)
                                    | ApiError::Permission(_)
                                    | ApiError::NotFound(_)
                                    | ApiError::Unsupported(_)
                            );
                            Ok(ActorReply::ThumbnailFailed {
                                peer_id,
                                message_id,
                                retryable,
                            })
                        }
                    }
                });
            }
            Command::UploadFile { peer_id, path } => {
                let total = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                self.emit(Event::UploadProgress {
                    request_id,
                    uploaded: 0,
                    total,
                })
                .await;
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::UploadFile, async move {
                    let message = backend.upload_file(peer_id, path).await?;
                    Ok(ActorReply::Sent(message))
                });
            }
            Command::CancelDownload { request_id: id }
            | Command::CancelUpload { request_id: id } => {
                self.cancel_request(id);
            }
            Command::SearchLocal { query } => {
                self.spawn_search(request_id, SearchScope::Local, query, now);
            }
            Command::SearchGlobal { query } => {
                self.spawn_search(request_id, SearchScope::Global, query, now);
            }
            Command::SearchInChat { peer_id, query } => {
                self.spawn_search(request_id, SearchScope::Chat(peer_id), query, now);
            }
            Command::LoadSelf => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadSelf, async move {
                    let peer = backend.load_self().await?;
                    Ok(ActorReply::Peer(peer))
                });
            }
            Command::UpdateProfile {
                first_name,
                last_name,
                bio,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::UpdateProfile, async move {
                    backend.update_profile(first_name, last_name, bio).await?;
                    let peer = backend.load_self().await?;
                    Ok(ActorReply::Peer(peer))
                });
            }
            Command::LoadSessions => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadSessions, async move {
                    let sessions = backend.load_sessions().await?;
                    Ok(ActorReply::Sessions(sessions))
                });
            }
            Command::TerminateSession { session_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::TerminateSession, async move {
                    backend.terminate_session(session_id).await?;
                    let sessions = backend.load_sessions().await?;
                    Ok(ActorReply::Sessions(sessions))
                });
            }
            Command::LoadAccounts => {
                let accounts = match &self.store {
                    Some(store) => match store.list_accounts().await {
                        Ok(records) => records.into_iter().map(account_info).collect(),
                        Err(error) => {
                            self.emit_error(Some(request_id), ApiError::Storage(error.to_string()))
                                .await;
                            return;
                        }
                    },
                    None => Vec::new(),
                };
                self.emit(Event::AccountsLoaded {
                    request_id,
                    accounts,
                })
                .await;
            }
            Command::StartAccount { account_id } => {
                if account_id != self.config.account_id {
                    self.emit_error(
                        Some(request_id),
                        ApiError::NotFound(format!("account {} not found", account_id)),
                    )
                    .await;
                    return;
                }
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::StartAccount, async move {
                    backend.start().await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::StopAccount { account_id } => {
                if account_id != self.config.account_id {
                    self.emit_error(
                        Some(request_id),
                        ApiError::NotFound(format!("account {} not found", account_id)),
                    )
                    .await;
                    return;
                }
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::StopAccount, async move {
                    backend.stop().await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::LogoutAccount { account_id } => {
                if account_id != self.config.account_id {
                    self.emit_error(
                        Some(request_id),
                        ApiError::NotFound(format!("account {} not found", account_id)),
                    )
                    .await;
                    return;
                }
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LogoutAccount, async move {
                    backend.logout().await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::SetActiveAccount { account_id } => {
                if account_id == self.config.account_id {
                    self.state.active = true;
                } else {
                    self.emit_error(
                        Some(request_id),
                        ApiError::NotFound(format!("account {} not found", account_id)),
                    )
                    .await;
                }
            }
            Command::Reconnect => {
                self.spawn_reconnect(Some(request_id));
            }
            Command::UpdateFolderFilter { .. } => {
                self.emit_error(
                    Some(request_id),
                    ApiError::unsupported("folder editing is deferred"),
                )
                .await;
            }
        }
    }

    pub(super) fn spawn_search(
        &mut self,
        request_id: RequestId,
        scope: SearchScope,
        query: String,
        now: Instant,
    ) {
        if let Some(previous) = self.latest_search.insert(scope, request_id) {
            self.cancel_request(previous);
        }
        self.search_scopes.insert(request_id, scope);
        let backend = self.backend.clone();
        let store = self.store.clone();
        let debounce = self.config.search_debounce;
        let snapshot: Vec<Message> = self.state.messages.values().cloned().collect();
        let query_for_call = query.clone();
        let token = CancellationToken::new();
        self.tokens.insert(request_id, token.clone());
        let span = tracing::info_span!(
            "runtime.search",
            account = %self.config.account_id,
            request_id = %request_id,
            scope = ?scope
        );
        let _ = now;
        self.tasks.spawn(
            async move {
                if !debounce.is_zero() {
                    tokio::select! {
                        _ = tokio::time::sleep(debounce) => {}
                        _ = token.cancelled() => {
                            return Completion::Cancelled {
                                request_id,
                                kind: search_kind(scope),
                            };
                        }
                    }
                }
                let result =
                    match scope {
                        SearchScope::Local => {
                            match search_local(store.as_ref(), &snapshot, &query_for_call).await {
                                Ok(messages) => Ok(ActorReply::SearchResults {
                                    query: query_for_call,
                                    messages,
                                }),
                                Err(error) => Err(error),
                            }
                        }
                        SearchScope::Global => backend
                            .search_global(query_for_call.clone())
                            .await
                            .map(|messages| ActorReply::SearchResults {
                                query: query_for_call,
                                messages,
                            }),
                        SearchScope::Chat(peer_id) => {
                            if let Some(message_id) = message_id_query(&query_for_call) {
                                let mut found = snapshot
                                    .iter()
                                    .find(|message| {
                                        message.peer_id == peer_id && message.id == message_id
                                    })
                                    .cloned();
                                if found.is_none() {
                                    if let Some(store) = store.as_ref() {
                                        if let Ok(Some(record)) = store
                                            .get_message(peer_id.0, i64::from(message_id.0))
                                            .await
                                        {
                                            found = Some(message_from_record(record));
                                        }
                                    }
                                }
                                match found {
                                    Some(message) => Ok(ActorReply::SearchResults {
                                        query: query_for_call,
                                        messages: vec![message],
                                    }),
                                    None => backend.load_message(peer_id, message_id).await.map(
                                        |message| ActorReply::SearchResults {
                                            query: query_for_call,
                                            messages: message.into_iter().collect(),
                                        },
                                    ),
                                }
                            } else {
                                backend
                                    .search_in_chat(peer_id, query_for_call.clone())
                                    .await
                                    .map(|messages| ActorReply::SearchResults {
                                        query: query_for_call,
                                        messages,
                                    })
                            }
                        }
                    };
                Completion::Command {
                    request_id,
                    kind: search_kind(scope),
                    result: Box::new(result),
                }
            }
            .instrument(span),
        );
    }

    pub(super) fn spawn_reconnect(&mut self, request_id: Option<RequestId>) {
        if self.reconnect_in_progress {
            return;
        }
        self.reconnect_in_progress = true;
        let backend = self.backend.clone();
        let config = self.config.clone();
        let span = tracing::info_span!(
            "runtime.reconnect",
            account = %self.config.account_id,
            request_id = ?request_id
        );
        self.tasks.spawn(
            async move {
                let result = reconnect_with_backoff(&backend, &config).await;
                Completion::Reconnect { request_id, result }
            }
            .instrument(span),
        );
    }
}
