//! Fake backend media and bot helper methods.

use super::*;

impl FakeBackend {
    pub(super) fn load_folders_impl(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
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

    pub(super) fn set_folder_peer_impl(
        &self,
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    ) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SetFolderPeer {
                folder_id,
                peer_id,
                include,
            });
            pop(&mut guard.folder_update_results, "SetFolderPeer")
        })
    }

    pub(super) fn send_media_impl(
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

    pub(super) fn upload_file_impl(
        &self,
        peer_id: PeerId,
        path: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UploadFile { peer_id, path });
            pop(&mut guard.upload_results, "UploadFile")
        })
    }

    pub(super) fn download_media_impl(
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

    pub(super) fn download_media_file_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
        progress: DownloadProgressCallback,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let (result, delay) = {
                let mut guard = state
                    .lock()
                    .map_err(|_| ApiError::Internal("fake lock".into()))?;
                guard.calls.push(FakeCall::DownloadMediaFile {
                    peer_id,
                    message_id,
                    path: target_path.clone(),
                });
                let result = pop(&mut guard.download_results, "DownloadMediaFile");
                (result, guard.media_download_delay)
            };
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
            if let Ok(size) = &result {
                let bytes = size.unwrap_or(0);
                progress(0, Some(bytes));
                if let Some(parent) = Path::new(&target_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&target_path, vec![0u8; bytes as usize]);
                progress(bytes, Some(bytes));
            }
            result
        })
    }

    pub(super) fn download_media_thumbnail_impl(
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

    pub(super) fn send_album_impl(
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

    pub(super) fn send_voice_impl(
        &self,
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendVoice {
                peer_id,
                path,
                duration_secs,
                waveform,
            });
            pop(&mut guard.voice_results, "SendVoice")
        })
    }

    pub(super) fn edit_message_impl(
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

    pub(super) fn delete_messages_impl(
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

    pub(super) fn forward_messages_impl(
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

    pub(super) fn load_bot_commands_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<BotCommand>, ApiError>> {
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

    pub(super) fn query_inline_bot_impl(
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

    pub(super) fn send_inline_bot_result_impl(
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

    pub(super) fn press_bot_callback_impl(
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
}
