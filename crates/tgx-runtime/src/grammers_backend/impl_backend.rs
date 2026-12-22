use super::*;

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
        _folder_id: Option<FolderId>,
        _cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let mut iter = client.iter_dialogs();
            let mut dialogs = Vec::new();
            let mut peers = Vec::new();
            let mut avatar_jobs = Vec::new();
            let avatar_dir = avatar_cache_dir();
            let limit = limit.max(1) as usize;
            while let Some(dialog) = iter.next().await.map_err(invocation_error)? {
                if dialogs.len() >= limit {
                    break;
                }
                let mut model_peer = convert_peer(dialog.peer());
                let peer_id = model_peer.id;
                backend.cache_peer_ref(peer_id, dialog.peer_ref());

                let photo_id = peer_photo_id(dialog.peer());
                if let Some(cached) = cached_avatar_path(&avatar_dir, peer_id, photo_id) {
                    model_peer.avatar_ref = Some(cached);
                } else if let Some(pid) = photo_id {
                    if let Some(chat_photo) = dialog.peer().photo(false).await {
                        avatar_jobs.push(AvatarDownloadJob {
                            peer: model_peer.clone(),
                            photo: chat_photo,
                            target: avatar_file_path(&avatar_dir, peer_id, pid),
                        });
                    }
                }

                if let Some(preview) = dialog_preview(&dialog) {
                    let _ = backend.inner.updates_tx.try_send(UpdateEnvelope {
                        cursor: None,
                        payload: BackendUpdate::DialogPreview { peer_id, preview },
                    });
                }

                peers.push(model_peer);
                dialogs.push(convert_dialog(&dialog));
            }
            spawn_avatar_downloads(client, backend.inner.updates_tx.clone(), avatar_jobs);
            Ok(DialogPage {
                dialogs,
                peers,
                next_cursor: None,
                has_more: false,
            })
        })
    }

    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        _direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut iter = client.iter_messages(peer_ref);
            if let Some(anchor) = anchor {
                iter = iter.offset_id(anchor.0);
            }
            let limit = limit.max(1) as usize;
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                let converted = convert_message(&message);
                if let Some(raw_markup) = message.reply_markup() {
                    let markup = tgx_core::api::raw_tl_bots::convert_reply_markup(&raw_markup);
                    let _ = backend.inner.updates_tx.try_send(UpdateEnvelope {
                        cursor: None,
                        payload: BackendUpdate::MessageMarkup {
                            peer_id: converted.peer_id,
                            message_id: converted.id,
                            markup,
                        },
                    });
                }
                messages.push(converted);
                if messages.len() > limit {
                    break;
                }
            }
            let has_more = messages.len() > limit;
            if has_more {
                messages.truncate(limit);
            }
            Ok(HistoryPage { messages, has_more })
        })
    }

    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message)))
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
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let uploaded = client
                .upload_file(&media_path)
                .await
                .map_err(|error| ApiError::Media(error.to_string()))?;
            let mut media = InputMedia::new().document(uploaded);
            if let Some(caption) = caption {
                media = media.caption(caption);
            }
            let messages = client
                .send_album(peer_ref, vec![media])
                .await
                .map_err(invocation_error)?;
            messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message))
                .ok_or_else(|| ApiError::Media("server returned no message".to_string()))
        })
    }

    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>> {
        self.send_media(peer_id, path, None)
    }

    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            if let Some(parent) = std::path::Path::new(&target_path).parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|error| ApiError::Media(error.to_string()))?;
            }
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            let message = messages
                .into_iter()
                .flatten()
                .next()
                .ok_or_else(|| ApiError::NotFound("message not found".to_string()))?;
            message
                .download_media(&target_path)
                .await
                .map_err(|error| ApiError::Media(error.to_string()))?;
            let size = std::fs::metadata(&target_path).ok().map(|meta| meta.len());
            Ok(size)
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
                .fetch_media_thumbnail(peer_id, message_id, &target_path)
                .await
        })
    }

    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut medias = Vec::new();
            for path in media_paths {
                let uploaded = client
                    .upload_file(&path)
                    .await
                    .map_err(|error| ApiError::Media(error.to_string()))?;
                medias.push(InputMedia::new().document(uploaded));
            }
            let messages = client
                .send_album(peer_ref, medias)
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .map(|message| convert_message(&message))
                .collect())
        })
    }

    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            client
                .edit_message(peer_ref, message_id.0, InputMessage::new().text(text))
                .await
                .map_err(invocation_error)?;
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message))
                .ok_or_else(|| ApiError::NotFound("message not found".to_string()))
        })
    }

    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let ids: Vec<i32> = message_ids.into_iter().map(|id| id.0).collect();
            client
                .delete_messages(peer_ref, &ids)
                .await
                .map_err(invocation_error)?;
            Ok(())
        })
    }

    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let from_ref = backend.resolve_peer_ref(from_peer).await?;
            let to_ref = backend.resolve_peer_ref(to_peer).await?;
            let ids: Vec<i32> = message_ids.into_iter().map(|id| id.0).collect();
            let messages = client
                .forward_messages(to_ref, &ids, from_ref)
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .map(|message| convert_message(&message))
                .collect())
        })
    }

    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            client
                .action(peer_ref)
                .oneshot(grammers_client::tl::types::SendMessageTypingAction {})
                .await
                .map_err(invocation_error)?;
            Ok(())
        })
    }

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            tgx_core::api::raw_tl::get_folders(&client, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let mut iter = client.search_all_messages().query(&query);
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                messages.push(convert_message(&message));
                if messages.len() >= 50 {
                    break;
                }
            }
            Ok(messages)
        })
    }

    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut iter = client.search_messages(peer_ref).query(&query);
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                messages.push(convert_message(&message));
                if messages.len() >= 50 {
                    break;
                }
            }
            Ok(messages)
        })
    }

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let me = client.get_me().await.map_err(invocation_error)?;
            let mut peer = convert_user(&me);
            let avatar_dir = avatar_cache_dir();
            let photo_id = user_photo_id(&me);
            if let Some(cached) = cached_avatar_path(&avatar_dir, peer.id, photo_id) {
                peer.avatar_ref = Some(cached);
            } else if let Some(pid) = photo_id {
                let target = avatar_file_path(&avatar_dir, peer.id, pid);
                let grammers_peer = GrammersPeer::User(me);
                if let Some(chat_photo) = grammers_peer.photo(false).await {
                    spawn_avatar_downloads(
                        client,
                        backend.inner.updates_tx.clone(),
                        vec![AvatarDownloadJob {
                            peer: peer.clone(),
                            photo: chat_photo,
                            target,
                        }],
                    );
                }
            }
            Ok(peer)
        })
    }

    fn update_profile(
        &self,
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            tgx_core::api::raw_tl::update_profile(
                &client,
                first_name,
                last_name,
                bio,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let sessions = tgx_core::api::raw_tl::get_sessions(&client, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            Ok(sessions
                .into_iter()
                .map(|session| SessionInfo {
                    id: session.id(),
                    current: session.current,
                    device: session.device_model,
                    platform: session.platform,
                })
                .collect())
        })
    }

    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let hash = session_id
                .parse::<i64>()
                .map_err(|_| ApiError::NotFound("session not found".to_string()))?;
            let client = backend.client().await?;
            tgx_core::api::raw_tl::reset_authorization(&client, hash, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            Ok(())
        })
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
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl_stream::fetch_media_chunk(
                &client,
                peer_ref,
                message_id,
                offset,
                limit as usize,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }
}
