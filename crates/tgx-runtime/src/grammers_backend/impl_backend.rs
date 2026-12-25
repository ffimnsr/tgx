use super::*;
use crate::backend::GroupCallSnapshot;

impl RuntimeBackend for GrammersBackend {
    fn subscribe_updates(&self) -> BoxFuture<Result<mpsc::Receiver<UpdateEnvelope>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let resilient = backend.resilient().await?;
            let client = resilient.client().await;
            let updates = resilient
                .take_updates()
                .await
                .ok_or_else(|| ApiError::Internal("update receiver already taken".to_string()))?;
            let rx = backend
                .inner
                .updates_rx
                .lock()
                .await
                .take()
                .ok_or_else(|| {
                    ApiError::Internal("update receiver already subscribed".to_string())
                })?;
            backend.spawn_update_stream(client, updates).await;
            Ok(rx)
        })
    }

    fn start(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend.client().await?;
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let mut guard = backend.inner.resilient.lock().await;
            *guard = None;
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            {
                let mut auth = backend.inner.auth.lock().await;
                auth.login_token = None;
                auth.password_token = None;
                auth.phone_number = None;
            }
            let mut guard = backend.inner.resilient.lock().await;
            *guard = None;
            Ok(())
        })
    }

    fn reconnect(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let resilient = backend.resilient().await?;
            resilient.reconnect().await.map_err(anyhow_error)?;
            if let Some(updates) = resilient.take_updates().await {
                let client = resilient.client().await;
                backend.spawn_update_stream(client, updates).await;
            }
            Ok(())
        })
    }

    fn is_authorized(&self) -> BoxFuture<Result<bool, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            client.is_authorized().await.map_err(invocation_error)
        })
    }

    fn request_login_code(&self, phone: String) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = client
                .request_login_code(&phone, &backend.inner.api_hash)
                .await
                .map_err(invocation_error)?;
            let mut auth = backend.inner.auth.lock().await;
            auth.login_token = Some(token);
            auth.phone_number = Some(phone);
            Ok(())
        })
    }

    fn submit_login_code(&self, code: String) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = backend
                .inner
                .auth
                .lock()
                .await
                .login_token
                .take()
                .ok_or_else(|| ApiError::Auth("phone_code_required".to_string()))?;
            match client.sign_in(&token, &code).await {
                Ok(user) => Ok(SignInOutcome::Authorized {
                    account_id: account_id_from_user(&user),
                }),
                Err(grammers_client::SignInError::PasswordRequired(password_token)) => {
                    let hint = password_token.hint().map(str::to_string);
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(SignInOutcome::PasswordRequired { hint })
                }
                Err(grammers_client::SignInError::SignUpRequired) => {
                    Ok(SignInOutcome::SignUpRequired)
                }
                Err(grammers_client::SignInError::InvalidCode) => Ok(SignInOutcome::InvalidCode),
                Err(grammers_client::SignInError::InvalidPassword(password_token)) => {
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(SignInOutcome::InvalidCode)
                }
                Err(grammers_client::SignInError::Other(error)) => {
                    let message = error.to_string();
                    if message.to_ascii_lowercase().contains("expired") {
                        Ok(SignInOutcome::Expired)
                    } else {
                        Err(invocation_error(error))
                    }
                }
            }
        })
    }

    fn check_password(&self, password: String) -> BoxFuture<Result<PasswordOutcome, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = backend
                .inner
                .auth
                .lock()
                .await
                .password_token
                .take()
                .ok_or_else(|| ApiError::Auth("password_required".to_string()))?;
            match client.check_password(token, password.as_bytes()).await {
                Ok(user) => Ok(PasswordOutcome::Authorized {
                    account_id: account_id_from_user(&user),
                }),
                Err(grammers_client::SignInError::InvalidPassword(password_token)) => {
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(PasswordOutcome::InvalidPassword)
                }
                Err(error) => Err(invocation_error(error)),
            }
        })
    }

    fn sign_up(
        &self,
        _first_name: String,
        _last_name: String,
    ) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        Box::pin(async move {
            Err(ApiError::unsupported(
                "sign-up requires an official Telegram client",
            ))
        })
    }

    fn request_qr_login(&self) -> BoxFuture<Result<QrLoginOutcome, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let (session, sender) = backend.resilient().await?.session_and_sender().await;
            let outcome = tgx_core::api::raw_tl_auth::export_login_token(
                &client,
                session.as_ref(),
                &sender,
                backend.inner.api_id,
                &backend.inner.api_hash,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)?;
            Ok(match outcome {
                tgx_core::api::raw_tl_auth::QrExportOutcome::Token { url, expires_unix } => {
                    QrLoginOutcome::Token { url, expires_unix }
                }
                tgx_core::api::raw_tl_auth::QrExportOutcome::Authorized { account_id } => {
                    QrLoginOutcome::Authorized { account_id }
                }
                tgx_core::api::raw_tl_auth::QrExportOutcome::PasswordRequired(password_token) => {
                    let hint = password_token.hint().map(str::to_string);
                    backend.inner.auth.lock().await.password_token = Some(*password_token);
                    QrLoginOutcome::PasswordRequired { hint }
                }
            })
        })
    }

    fn request_email_code(&self, email: String) -> BoxFuture<Result<EmailCodeInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let phone = backend
                .inner
                .auth
                .lock()
                .await
                .phone_number
                .clone()
                .unwrap_or_default();
            let sent = tgx_core::api::raw_tl_auth::send_verify_email_code(
                &client,
                &phone,
                "",
                &email,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)?;
            Ok(EmailCodeInfo {
                email_pattern: sent.email_pattern,
                length: sent.length,
            })
        })
    }

    fn verify_email_code(&self, code: String) -> BoxFuture<Result<String, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let phone = backend
                .inner
                .auth
                .lock()
                .await
                .phone_number
                .clone()
                .unwrap_or_default();
            let verified = tgx_core::api::raw_tl_auth::verify_email_code(
                &client,
                &phone,
                "",
                &code,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)?;
            Ok(verified.email)
        })
    }

    fn cancel_auth(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let mut auth = backend.inner.auth.lock().await;
            auth.login_token = None;
            auth.password_token = None;
            auth.phone_number = None;
            Ok(())
        })
    }

    fn logout(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            {
                let mut auth = backend.inner.auth.lock().await;
                auth.login_token = None;
                auth.password_token = None;
                auth.phone_number = None;
            }
            let client = backend.client().await?;
            client.sign_out().await.map_err(invocation_error)?;
            Ok(())
        })
    }

    fn load_dialogs(
        &self,
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.load_dialogs_impl(folder_id, cursor, limit).await })
    }

    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .load_history_impl(peer_id, anchor, limit, direction)
                .await
        })
    }

    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.load_message_impl(peer_id, message_id).await })
    }

    fn load_comments(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        anchor: Option<MessageId>,
        limit: u32,
    ) -> BoxFuture<Result<CommentPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .load_comments_impl(peer_id, message_id, anchor, limit)
                .await
        })
    }

    fn mark_read(
        &self,
        peer_id: PeerId,
        up_to_message_id: MessageId,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl::read_history(
                &client,
                peer_ref,
                up_to_message_id.0,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn load_news_feed(
        &self,
        feed_type: tgx_core::model::NewsFeedType,
        offset: Option<tgx_core::model::NewsPosition>,
        query: Option<String>,
        refresh: bool,
        limit: u32,
    ) -> BoxFuture<Result<tgx_core::model::NewsFeedPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .fetch_news_feed(feed_type, offset, query, refresh, limit)
                .await
        })
    }

    fn read_news_feed(
        &self,
        position: tgx_core::model::NewsPosition,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.mark_news_read(position).await })
    }

    fn send_text(
        &self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        self.send_formatted_text(peer_id, text, Vec::new(), reply_to, None)
    }

    fn send_formatted_text(
        &self,
        peer_id: PeerId,
        text: String,
        entities: Vec<tgx_core::model::MessageEntity>,
        reply_to: Option<MessageId>,
        schedule_date: Option<i64>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut input = InputMessage::new()
                .text(text)
                .link_preview(false)
                .reply_to(reply_to.map(|id| id.0));
            let tl_entities = tgx_core::api::raw_tl_scheduled::to_tl_entities(&entities);
            if !tl_entities.is_empty() {
                input = input.fmt_entities(tl_entities);
            }
            if let Some(ts) = schedule_date {
                input =
                    input.schedule_date(tgx_core::api::raw_tl_scheduled::schedule_system_time(ts));
            }
            let message = client
                .send_message(peer_ref, input)
                .await
                .map_err(invocation_error)?;
            Ok(convert_message(&message))
        })
    }

    fn load_scheduled_messages(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_scheduled::get_scheduled_history(
                &client,
                peer_id,
                peer_ref,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn send_scheduled_now(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_scheduled::send_scheduled_messages(
                &client,
                peer_ref,
                &message_ids,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn delete_scheduled_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_scheduled::delete_scheduled_messages(
                &client,
                peer_ref,
                &message_ids,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn send_media(
        &self,
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.send_media_impl(peer_id, media_path, caption).await })
    }

    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.upload_file_impl(peer_id, path).await })
    }

    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .download_media_impl(peer_id, message_id, target_path)
                .await
        })
    }

    fn download_media_file(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
        progress: DownloadProgressCallback,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .download_media_file_impl(peer_id, message_id, target_path, progress)
                .await
        })
    }

    fn download_media_thumbnail(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .download_media_thumbnail_impl(peer_id, message_id, target_path)
                .await
        })
    }

    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.send_album_impl(peer_id, media_paths).await })
    }

    fn send_voice(
        &self,
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .send_voice_impl(peer_id, path, duration_secs, waveform)
                .await
        })
    }

    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.edit_message_impl(peer_id, message_id, text).await })
    }

    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.delete_messages_impl(peer_id, message_ids).await })
    }

    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .forward_messages_impl(from_peer, to_peer, message_ids)
                .await
        })
    }

    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.send_typing_impl(peer_id).await })
    }

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.load_folders_impl().await })
    }

    fn set_folder_peer(
        &self,
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    ) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .set_folder_peer_impl(folder_id, peer_id, include)
                .await
        })
    }

    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.search_global_impl(query).await })
    }

    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.search_in_chat_impl(peer_id, query).await })
    }

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.load_self_impl().await })
    }

    fn update_profile(
        &self,
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .update_profile_impl(first_name, last_name, bio)
                .await
        })
    }

    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.load_sessions_impl().await })
    }

    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.terminate_session_impl(session_id).await })
    }

    fn load_bot_commands(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<tgx_core::model::BotCommand>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_bots::get_bot_commands(&client, peer_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    fn query_inline_bot(
        &self,
        peer_id: PeerId,
        bot_username: String,
        query: String,
        offset: String,
    ) -> BoxFuture<Result<tgx_core::model::InlineBotResults, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_bots::get_inline_bot_results(
                &client,
                &bot_username,
                peer_ref,
                &query,
                &offset,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn send_inline_bot_result(
        &self,
        peer_id: PeerId,
        query_id: i64,
        result_id: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_bots::send_inline_bot_result(
                &client,
                peer_ref,
                query_id,
                &result_id,
                reply_to,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn press_bot_callback(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        data: Vec<u8>,
    ) -> BoxFuture<Result<tgx_core::model::BotCallbackAnswer, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_bots::get_bot_callback_answer(
                &client,
                peer_ref,
                message_id,
                data,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn stream_media_chunk(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    ) -> BoxFuture<Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .stream_media_chunk_impl(peer_id, message_id, offset, limit)
                .await
        })
    }

    fn translate_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: String,
    ) -> BoxFuture<Result<Vec<tgx_core::model::TranslatedMessage>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .fetch_translations(peer_id, message_ids, to_lang)
                .await
        })
    }

    fn load_instant_view(
        &self,
        url: String,
    ) -> BoxFuture<Result<tgx_core::model::InstantViewPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.fetch_instant_view(url).await })
    }

    fn load_sticker_catalog(&self) -> BoxFuture<Result<tgx_core::model::StickerCatalog, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.fetch_sticker_catalog().await })
    }

    fn send_sticker(
        &self,
        peer_id: PeerId,
        sticker_id: i64,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend
                .send_sticker_message(peer_id, sticker_id, reply_to)
                .await
        })
    }
    fn send_reaction(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<tgx_core::model::ReactionKind>,
        big: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        self.send_reaction_impl(peer_id, message_id, reaction, big)
    }

    fn load_available_reactions(
        &self,
    ) -> BoxFuture<Result<Vec<tgx_core::model::AvailableReaction>, ApiError>> {
        self.load_available_reactions_impl()
    }

    fn load_contacts(&self) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.load_contacts_impl()
    }

    fn search_contacts(
        &self,
        query: String,
    ) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.search_contacts_impl(query)
    }

    fn resolve_username(
        &self,
        username: String,
    ) -> BoxFuture<Result<Option<tgx_core::model::Peer>, ApiError>> {
        self.resolve_username_impl(username)
    }

    fn add_contact(
        &self,
        peer_id: Option<PeerId>,
        username: Option<String>,
        phone: Option<String>,
        first_name: String,
        last_name: String,
    ) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.add_contact_impl(peer_id, username, phone, first_name, last_name)
    }

    fn delete_contact(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.delete_contact_impl(peer_id)
    }

    fn load_blocked_peers(&self) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.load_blocked_peers_impl()
    }

    fn block_peer(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.block_peer_impl(peer_id)
    }

    fn unblock_peer(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<tgx_core::model::Peer>, ApiError>> {
        self.unblock_peer_impl(peer_id)
    }

    fn create_group(
        &self,
        title: String,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<tgx_core::model::Peer, ApiError>> {
        self.create_group_impl(title, member_ids)
    }

    fn export_invite_link(
        &self,
        peer_id: PeerId,
        request_needed: bool,
    ) -> BoxFuture<Result<tgx_core::model::InviteLink, ApiError>> {
        self.export_invite_link_impl(peer_id, request_needed)
    }

    fn check_invite_link(
        &self,
        link: String,
    ) -> BoxFuture<Result<tgx_core::model::InviteInfo, ApiError>> {
        self.check_invite_link_impl(link)
    }

    fn import_invite_link(
        &self,
        link: String,
    ) -> BoxFuture<Result<tgx_core::model::InviteInfo, ApiError>> {
        self.import_invite_link_impl(link)
    }

    fn join_channel(&self, peer_id: PeerId, as_news: bool) -> BoxFuture<Result<(), ApiError>> {
        self.join_channel_impl(peer_id, as_news)
    }

    fn load_chat_admin(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.load_chat_admin_impl(peer_id)
    }

    fn edit_admin(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        rights: tgx_core::model::ChatAdminRights,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.edit_admin_impl(peer_id, member_id, rights)
    }

    fn ban_member(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.ban_member_impl(peer_id, member_id)
    }

    fn unban_member(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.unban_member_impl(peer_id, member_id)
    }

    fn invite_members(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.invite_members_impl(peer_id, member_ids)
    }

    fn leave_chat(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        self.leave_chat_impl(peer_id)
    }

    fn edit_chat_title(
        &self,
        peer_id: PeerId,
        title: String,
    ) -> BoxFuture<Result<tgx_core::model::ChatFullInfo, ApiError>> {
        self.edit_chat_title_impl(peer_id, title)
    }

    fn load_chat_statistics(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<tgx_core::model::ChatStatistics, ApiError>> {
        self.load_chat_statistics_impl(peer_id)
    }

    fn load_shared_media_counts(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<tgx_core::model::SharedMediaCounts, ApiError>> {
        self.load_shared_media_counts_impl(peer_id)
    }
    grammers_call_methods!();
}
