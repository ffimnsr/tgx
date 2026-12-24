use super::*;

pub(super) fn dialog_record(dialog: &Dialog, preview: Option<&str>) -> DialogRecord {
    DialogRecord {
        peer_id: dialog.peer_id.0,
        folder_id: dialog.folder_id.map(|id| id.0 as i64).unwrap_or(0),
        pinned: dialog.pinned,
        order_key: dialog.sort_key,
        unread_count: dialog.unread_count as i64,
        unread_mention_count: 0,
        unread_reactions_count: 0,
        last_message_id: dialog.last_message_id.map(|id| id.0 as i64),
        last_message_preview: preview.map(str::to_string),
    }
}

pub(super) fn message_from_record(record: tgx_store::messages::MessageRecord) -> Message {
    let entities: Vec<tgx_core::model::MessageEntity> =
        serde_json::from_str(&record.entities_json).unwrap_or_default();
    let media: Option<tgx_core::model::Media> = record
        .media_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok());
    Message {
        id: MessageId(record.message_id as i32),
        peer_id: PeerId(record.peer_id),
        sender_id: record.sender_id.map(PeerId),
        date: record.date,
        edit_date: record.edited_at,
        text: record.text,
        entities,
        media,
        reply_to_message_id: record.reply_to_message_id.map(|id| MessageId(id as i32)),
        grouped_id: record.grouped_id,
        forward_from: record
            .forward_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok()),
        outbound: record.outbound,
        service: record.service,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    }
}

pub(super) fn account_info(record: AccountRecord) -> AccountInfo {
    AccountInfo {
        id: AccountId(record.account_id.to_string()),
        label: record.label,
        phone: record.phone,
        user_id: record.user_id,
        active: record.is_active,
    }
}

pub(super) fn search_kind(scope: SearchScope) -> RequestKind {
    match scope {
        SearchScope::Local => RequestKind::SearchLocal,
        SearchScope::Global => RequestKind::SearchGlobal,
        SearchScope::Chat(_) => RequestKind::SearchInChat,
    }
}

pub(super) fn message_id_query(query: &str) -> Option<MessageId> {
    let trimmed = query.trim();
    let digits = trimmed
        .strip_prefix("id:")
        .or_else(|| trimmed.strip_prefix('#'))
        .unwrap_or(trimmed)
        .trim();
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0)
        .map(MessageId)
}

pub(super) async fn search_local(
    store: Option<&StoreHandle>,
    snapshot: &[Message],
    query: &str,
) -> Result<Vec<Message>, ApiError> {
    if let Some(store) = store {
        let hits = store
            .search_messages(query.to_string(), 200)
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let mut messages = Vec::with_capacity(hits.len());
        for hit in hits {
            if let Some(message) = snapshot
                .iter()
                .find(|message| {
                    message.peer_id.0 == hit.peer_id && message.id.0 as i64 == hit.message_id
                })
                .cloned()
            {
                messages.push(message);
                continue;
            }
            if let Ok(Some(record)) = store.get_message(hit.peer_id, hit.message_id).await {
                messages.push(message_from_record(record));
            }
        }
        return Ok(messages);
    }
    let needle = query.to_ascii_lowercase();
    Ok(snapshot
        .iter()
        .filter(|message| message.text.to_ascii_lowercase().contains(&needle))
        .cloned()
        .collect())
}

pub(super) async fn reconnect_with_backoff<B: RuntimeBackend>(
    backend: &B,
    config: &RuntimeConfig,
) -> Result<(), ApiError> {
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        match backend.reconnect().await {
            Ok(()) => return Ok(()),
            Err(error) if is_invalid_session_error(&error.to_string()) => return Err(error),
            Err(error) => {
                if attempt >= config.reconnect_max_attempts {
                    return Err(error);
                }
                let factor = 2u32.saturating_pow(attempt.saturating_sub(1));
                let delay = config
                    .reconnect_initial_delay
                    .saturating_mul(factor)
                    .min(config.reconnect_max_delay);
                tokio::time::sleep(delay).await;
            }
        }
    }
}

pub(super) async fn recv_update(
    rx: &mut Option<mpsc::Receiver<UpdateEnvelope>>,
) -> Option<UpdateEnvelope> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn wait_deadline(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}
