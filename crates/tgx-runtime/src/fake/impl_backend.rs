use super::*;

impl RuntimeBackend for FakeBackend {
    fn subscribe_updates(&self) -> BoxFuture<Result<mpsc::Receiver<UpdateEnvelope>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake backend lock poisoned".into()))?;
            guard.updates_rx.take().map(Ok).unwrap_or_else(|| {
                Err(ApiError::Internal("fake updates already subscribed".into()))
            })
        })
    }

    fn start(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Start);
            pop_or_ok(&mut guard.start_results)
        })
    }

    fn stop(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Stop);
            pop_or_ok(&mut guard.stop_results)
        })
    }

    fn shutdown(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Shutdown);
            guard.shutdown_called = true;
            guard.session_lock = None;
            Ok(())
        })
    }

    fn reconnect(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Reconnect);
            pop_or_ok(&mut guard.reconnect_results)
        })
    }

    fn is_authorized(&self) -> BoxFuture<Result<bool, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            Ok(guard.authorized)
        })
    }

    fn request_login_code(&self, phone: String) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::RequestLoginCode);
            let result = pop(&mut guard.login_code_results, "RequestLoginCode");
            if result.is_ok() {
                guard.auth_token = Some(format!("login-token:{}", phone.len()));
            }
            result
        })
    }

    fn submit_login_code(&self, code: String) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SubmitLoginCode);
            let result = pop(&mut guard.sign_in_results, "SubmitLoginCode");
            match &result {
                Ok(SignInOutcome::Authorized { .. }) => {
                    guard.authorized = true;
                    guard.auth_token = None;
                    guard.password_token = None;
                }
                Ok(SignInOutcome::PasswordRequired { .. }) => {
                    guard.auth_token = None;
                    guard.password_token = Some("password-token".into());
                }
                Ok(SignInOutcome::SignUpRequired) | Ok(SignInOutcome::Expired) => {
                    guard.auth_token = None;
                }
                Ok(SignInOutcome::InvalidCode) | Ok(SignInOutcome::EmailRequired { .. }) => {}
                Err(_) => {}
            }
            if code.is_empty() {
                return Err(ApiError::Auth("phone_code_invalid".into()));
            }
            result
        })
    }

    fn check_password(&self, password: String) -> BoxFuture<Result<PasswordOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CheckPassword);
            if guard.password_token.is_none() {
                return Err(ApiError::Auth("password_required".into()));
            }
            let result = pop(&mut guard.password_results, "CheckPassword");
            match &result {
                Ok(PasswordOutcome::Authorized { .. }) => {
                    guard.authorized = true;
                    guard.auth_token = None;
                    guard.password_token = None;
                }
                Ok(PasswordOutcome::InvalidPassword) => {}
                Err(_) => {}
            }
            if matches!(result, Ok(PasswordOutcome::InvalidPassword)) {
                guard.password_token = Some("password-token".into());
            }
            if password.is_empty() {
                return Err(ApiError::Auth("password_hash_invalid".into()));
            }
            result
        })
    }

    fn sign_up(
        &self,
        _first_name: String,
        _last_name: String,
    ) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SignUp);
            if guard.sign_up_results.is_empty() {
                Err(ApiError::unsupported(
                    "sign-up requires an official Telegram client",
                ))
            } else {
                pop(&mut guard.sign_up_results, "SignUp")
            }
        })
    }

    fn request_qr_login(&self) -> BoxFuture<Result<QrLoginOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::RequestQrLogin);
            let result = if guard.qr_results.is_empty() {
                Ok(QrLoginOutcome::Token {
                    url: "tg://login?token=ZmFrZS1xci10b2tlbg".to_string(),
                    expires_unix: tgx_core::session::unix_timestamp() as i64 + 30,
                })
            } else {
                pop(&mut guard.qr_results, "RequestQrLogin")
            };
            match &result {
                Ok(QrLoginOutcome::PasswordRequired { .. }) => {
                    guard.auth_token = None;
                    guard.password_token = Some("password-token".into());
                }
                Ok(QrLoginOutcome::Authorized { .. }) => {
                    guard.authorized = true;
                    guard.auth_token = None;
                    guard.password_token = None;
                }
                _ => {}
            }
            result
        })
    }

    fn request_email_code(&self, email: String) -> BoxFuture<Result<EmailCodeInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::RequestEmailCode);
            if guard.email_code_results.is_empty() {
                Ok(EmailCodeInfo {
                    email_pattern: email,
                    length: 6,
                })
            } else {
                pop(&mut guard.email_code_results, "RequestEmailCode")
            }
        })
    }

    fn verify_email_code(&self, _code: String) -> BoxFuture<Result<String, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::VerifyEmailCode);
            if guard.email_verify_results.is_empty() {
                Ok("verified@example.com".to_string())
            } else {
                pop(&mut guard.email_verify_results, "VerifyEmailCode")
            }
        })
    }

    fn cancel_auth(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CancelAuth);
            guard.auth_token = None;
            guard.password_token = None;
            pop_or_ok(&mut guard.cancel_auth_results)
        })
    }

    fn logout(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Logout);
            guard.authorized = false;
            guard.auth_token = None;
            guard.password_token = None;
            pop_or_ok(&mut guard.logout_results)
        })
    }

    fn load_dialogs(
        &self,
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadDialogs {
                folder_id,
                cursor,
                limit,
            });
            if guard.dialogs_results.is_empty() {
                return Ok(DialogPage {
                    dialogs: Vec::new(),
                    peers: Vec::new(),
                    next_cursor: None,
                    has_more: false,
                });
            }
            pop(&mut guard.dialogs_results, "LoadDialogs")
        })
    }

    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadHistory {
                peer_id,
                anchor,
                limit,
                direction,
            });
            if guard.history_results.is_empty() {
                return Ok(HistoryPage {
                    messages: Vec::new(),
                    has_more: false,
                });
            }
            pop(&mut guard.history_results, "LoadHistory")
        })
    }

    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadMessage {
                peer_id,
                message_id,
            });
            if guard.message_results.is_empty() {
                return Ok(None);
            }
            pop(&mut guard.message_results, "LoadMessage")
        })
    }

    fn mark_read(
        &self,
        peer_id: PeerId,
        up_to_message_id: MessageId,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::MarkRead {
                peer_id,
                up_to: up_to_message_id,
            });
            pop_or_ok(&mut guard.mark_read_results)
        })
    }

    fn load_news_feed(
        &self,
        feed_type: NewsFeedType,
        offset: Option<NewsPosition>,
        query: Option<String>,
        refresh: bool,
        limit: u32,
    ) -> BoxFuture<Result<NewsFeedPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadNewsFeed {
                feed_type,
                offset,
                query,
                refresh,
                limit,
            });
            pop(&mut guard.news_feed_results, "LoadNewsFeed")
        })
    }

    fn read_news_feed(&self, position: NewsPosition) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ReadNewsFeed { position });
            pop(&mut guard.news_read_results, "ReadNewsFeed")
        })
    }

    fn send_text(
        &self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendText {
                peer_id,
                text,
                reply_to,
            });
            pop(&mut guard.send_results, "SendText")
        })
    }

    fn send_formatted_text(
        &self,
        peer_id: PeerId,
        text: String,
        entities: Vec<MessageEntity>,
        reply_to: Option<MessageId>,
        schedule_date: Option<i64>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendFormattedText {
                peer_id,
                text: text.clone(),
                entities: entities.clone(),
                reply_to,
                schedule_date,
            });
            if !guard.send_results.is_empty() {
                return pop(&mut guard.send_results, "SendFormattedText");
            }
            Ok(Message {
                id: MessageId(9000),
                peer_id,
                sender_id: None,
                date: schedule_date.unwrap_or(1_700_000_000),
                edit_date: None,
                text,
                entities,
                media: None,
                reply_to_message_id: reply_to,
                grouped_id: None,
                forward_from: None,
                outbound: true,
                service: None,
                send_state: if schedule_date.is_some() {
                    tgx_core::model::SendState::Pending
                } else {
                    tgx_core::model::SendState::Sent
                },
                local_id: None,
            })
        })
    }

    fn load_scheduled_messages(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard
                .calls
                .push(FakeCall::LoadScheduledMessages { peer_id });
            if guard.scheduled_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.scheduled_results, "LoadScheduledMessages")
        })
    }

    fn send_scheduled_now(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendScheduledNow {
                peer_id,
                message_ids,
            });
            pop_or_ok(&mut guard.scheduled_action_results)
        })
    }

    fn delete_scheduled_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DeleteScheduledMessages {
                peer_id,
                message_ids,
            });
            pop_or_ok(&mut guard.scheduled_action_results)
        })
    }

    fn send_media(
        &self,
        peer_id: PeerId,
        media_path: String,
        _caption: Option<String>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendMedia {
                peer_id,
                path: media_path,
            });
            pop(&mut guard.media_results, "SendMedia")
        })
    }

    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UploadFile { peer_id, path });
            pop(&mut guard.upload_results, "UploadFile")
        })
    }

    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DownloadMedia {
                peer_id,
                message_id,
                path: target_path.clone(),
            });
            let result = pop(&mut guard.download_results, "DownloadMedia");
            drop(guard);
            if let Ok(size) = &result {
                if let Some(parent) = Path::new(&target_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&target_path, vec![0u8; size.unwrap_or(0) as usize]);
            }
            result
        })
    }

    fn download_media_thumbnail(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DownloadThumbnail {
                peer_id,
                message_id,
                path: target_path.clone(),
            });
            let result = pop(&mut guard.thumbnail_results, "DownloadThumbnail");
            drop(guard);
            if let Ok(Some(size)) = &result {
                if let Some(parent) = Path::new(&target_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let bytes = if *size == 0 {
                    Vec::new()
                } else {
                    vec![0u8; *size as usize]
                };
                let _ = std::fs::write(&target_path, bytes);
            }
            result
        })
    }

    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendAlbum {
                peer_id,
                paths: media_paths,
            });
            pop(&mut guard.album_results, "SendAlbum")
        })
    }

    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EditMessage {
                peer_id,
                message_id,
                text,
            });
            pop(&mut guard.edit_results, "EditMessage")
        })
    }

    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DeleteMessages {
                peer_id,
                message_ids,
            });
            pop(&mut guard.delete_results, "DeleteMessages")
        })
    }

    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ForwardMessages {
                from_peer,
                to_peer,
                message_ids,
            });
            pop(&mut guard.forward_results, "ForwardMessages")
        })
    }

    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendTyping { peer_id });
            pop_or_ok(&mut guard.typing_results)
        })
    }

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadFolders);
            if guard.folders_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.folders_results, "LoadFolders")
        })
    }

    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchGlobal {
                query: query.clone(),
            });
            if guard.global_search_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.global_search_results, "SearchGlobal")
        })
    }

    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchInChat {
                peer_id,
                query: query.clone(),
            });
            if guard.chat_search_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.chat_search_results, "SearchInChat")
        })
    }

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadSelf);
            pop(&mut guard.self_results, "LoadSelf")
        })
    }

    fn update_profile(
        &self,
        _first_name: Option<String>,
        _last_name: Option<String>,
        _bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UpdateProfile);
            pop(&mut guard.update_profile_results, "UpdateProfile")
        })
    }

    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadSessions);
            if guard.sessions_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.sessions_results, "LoadSessions")
        })
    }

    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::TerminateSession { session_id });
            pop(&mut guard.terminate_results, "TerminateSession")
        })
    }

    fn translate_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
        to_lang: String,
    ) -> BoxFuture<Result<Vec<TranslatedMessage>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::TranslateMessages {
                peer_id,
                message_ids,
                to_lang,
            });
            pop(&mut guard.translation_results, "TranslateMessages")
        })
    }

    fn load_instant_view(&self, url: String) -> BoxFuture<Result<InstantViewPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadInstantView { url });
            pop(&mut guard.instant_view_results, "LoadInstantView")
        })
    }

    fn load_sticker_catalog(&self) -> BoxFuture<Result<StickerCatalog, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadStickerSets);
            pop(&mut guard.sticker_catalog_results, "LoadStickerSets")
        })
    }

    fn send_sticker(
        &self,
        peer_id: PeerId,
        sticker_id: i64,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendSticker {
                peer_id,
                sticker_id,
                reply_to,
            });
            pop(&mut guard.sticker_send_results, "SendSticker")
        })
    }

    fn load_bot_commands(&self, peer_id: PeerId) -> BoxFuture<Result<Vec<BotCommand>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadBotCommands { peer_id });
            if guard.bot_commands_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.bot_commands_results, "LoadBotCommands")
        })
    }

    fn query_inline_bot(
        &self,
        peer_id: PeerId,
        bot_username: String,
        query: String,
        _offset: String,
    ) -> BoxFuture<Result<InlineBotResults, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::QueryInlineBot {
                peer_id,
                bot_username: bot_username.clone(),
                query: query.clone(),
            });
            if guard.inline_bot_results.is_empty() {
                return Ok(InlineBotResults {
                    query_id: 1,
                    bot_username,
                    query,
                    results: Vec::new(),
                    next_offset: None,
                    switch_pm_text: None,
                });
            }
            pop(&mut guard.inline_bot_results, "QueryInlineBot")
        })
    }

    fn send_inline_bot_result(
        &self,
        peer_id: PeerId,
        query_id: i64,
        result_id: String,
        _reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendInlineBotResult {
                peer_id,
                query_id,
                result_id,
            });
            pop_or_ok(&mut guard.inline_send_results)
        })
    }

    fn press_bot_callback(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        data: Vec<u8>,
    ) -> BoxFuture<Result<BotCallbackAnswer, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::PressBotCallback {
                peer_id,
                message_id,
                data,
            });
            if guard.bot_callback_results.is_empty() {
                return Ok(BotCallbackAnswer {
                    message: None,
                    alert: false,
                    url: None,
                });
            }
            pop(&mut guard.bot_callback_results, "PressBotCallback")
        })
    }

    fn stream_media_chunk(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    ) -> BoxFuture<Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::StreamMediaChunk {
                peer_id,
                message_id,
                offset,
                limit,
            });
            if guard.stream_chunk_results.is_empty() {
                return Ok(tgx_core::api::raw_tl_stream::StreamChunk {
                    offset,
                    bytes: Vec::new(),
                    total_size: Some(offset),
                    eof: true,
                });
            }
            pop(&mut guard.stream_chunk_results, "StreamMediaChunk")
        })
    }
}
