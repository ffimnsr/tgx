//! Runtime search command handling: local/in-chat/global message search and
//! Telegram Desktop-style global media/peer search tabs.

use super::support::{message_from_record, message_id_query, search_kind, search_local};
use super::*;

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) fn handle_search_command(&mut self, request_id: RequestId, command: Command) {
        match command {
            Command::SearchLocal { query } => {
                self.spawn_search(request_id, SearchScope::Local, query, Instant::now());
            }
            Command::SearchGlobal { query } => {
                self.spawn_search(request_id, SearchScope::Global, query, Instant::now());
            }
            Command::SearchInChat { peer_id, query } => {
                self.spawn_search(
                    request_id,
                    SearchScope::Chat(peer_id),
                    query,
                    Instant::now(),
                );
            }
            Command::SearchGlobalMedia { query, filter } => {
                let backend = self.backend.clone();
                let query_for_reply = query.clone();
                self.spawn_request(request_id, RequestKind::SearchGlobalMedia, async move {
                    let page = backend
                        .search_global_media(query, filter)
                        .await
                        .unwrap_or_default();
                    Ok(ActorReply::GlobalSearchPage {
                        query: query_for_reply,
                        filter,
                        page,
                    })
                });
            }
            Command::SearchGlobalPeers { query, kind } => {
                let backend = self.backend.clone();
                let query_for_reply = query.clone();
                self.spawn_request(request_id, RequestKind::SearchGlobalPeers, async move {
                    let peers = backend
                        .search_global_peers(query, kind)
                        .await
                        .unwrap_or_default();
                    Ok(ActorReply::GlobalPeers {
                        query: query_for_reply,
                        kind,
                        peers,
                    })
                });
            }
            Command::CheckGlobalPostsSearch { query } => {
                let backend = self.backend.clone();
                let query_for_reply = query.clone();
                self.spawn_request(
                    request_id,
                    RequestKind::CheckGlobalPostsSearch,
                    async move {
                        let state = backend.check_global_posts_search(query).await.ok();
                        Ok(ActorReply::GlobalPostsState {
                            query: query_for_reply,
                            state,
                        })
                    },
                );
            }
            _ => {}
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
}
