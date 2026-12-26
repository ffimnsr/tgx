//! Community, chat-info, and shared-media actor replies.

use super::*;

impl<B: RuntimeBackend> RuntimeActor<B> {
    /// Handle community/admin/shared-media replies, returning the pair
    /// untouched when it belongs to another request family.
    pub(super) async fn handle_shared_media_request_error(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        error: ApiError,
    ) {
        match kind {
            RequestKind::LoadSharedMediaCounts => {
                self.emit(Event::SharedMediaCountsFailed { request_id, error })
                    .await;
            }
            RequestKind::LoadSharedMedia => {
                if let Some((peer_id, filter)) = self.pending_shared_media.remove(&request_id) {
                    self.emit(Event::SharedMediaFailed {
                        request_id,
                        peer_id,
                        filter,
                        error,
                    })
                    .await;
                }
            }
            _ => {}
        }
    }

    pub(super) async fn handle_community_reply(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        reply: ActorReply,
    ) -> Option<(RequestKind, ActorReply)> {
        match kind {
            RequestKind::SearchGlobalMedia => match reply {
                ActorReply::GlobalSearchPage {
                    query,
                    filter,
                    page,
                } => {
                    self.emit(Event::GlobalSearchResults {
                        request_id,
                        query,
                        filter,
                        messages: page.messages,
                        peers: page.peers,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::SearchGlobalPeers => match reply {
                ActorReply::GlobalPeers { query, kind, peers } => {
                    self.emit(Event::GlobalPeersLoaded {
                        request_id,
                        query,
                        kind,
                        peers,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::CheckGlobalPostsSearch => match reply {
                ActorReply::GlobalPostsState { query, state } => {
                    self.emit(Event::GlobalPostsSearchState {
                        request_id,
                        query,
                        state,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::LoadChatAdmin => match reply {
                ActorReply::ChatAdmin(info) => {
                    self.emit(Event::ChatAdminLoaded { request_id, info }).await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::EditAdmin
            | RequestKind::BanMember
            | RequestKind::UnbanMember
            | RequestKind::InviteMembers
            | RequestKind::EditChatTitle => match reply {
                ActorReply::ChatAdminUpdated(info) => {
                    self.emit(Event::ChatAdminUpdated { request_id, info })
                        .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::LoadChatStatistics => match reply {
                ActorReply::ChatStatistics(statistics) => {
                    self.emit(Event::ChatStatisticsLoaded {
                        request_id,
                        statistics,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::LoadSharedMediaCounts => match reply {
                ActorReply::SharedMediaCounts(counts) => {
                    self.emit(Event::SharedMediaCountsLoaded { request_id, counts })
                        .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::LoadSharedMedia => match reply {
                ActorReply::SharedMediaPage {
                    peer_id,
                    filter,
                    page,
                } => {
                    self.pending_shared_media.remove(&request_id);
                    self.emit(Event::SharedMediaLoaded {
                        request_id,
                        peer_id,
                        filter,
                        page,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::LeaveChat => match reply {
                ActorReply::ChatLeft { peer_id } => {
                    self.emit(Event::ChatLeft {
                        request_id,
                        peer_id,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::ExportInviteLink => match reply {
                ActorReply::InviteLinkExported { peer_id, link } => {
                    self.emit(Event::InviteLinkExported {
                        request_id,
                        peer_id,
                        link,
                    })
                    .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::CheckInviteLink => match reply {
                ActorReply::InviteChecked(info) => {
                    self.emit(Event::InviteLinkChecked { request_id, info })
                        .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::ImportInviteLink => match reply {
                ActorReply::InviteJoined(info) => {
                    self.emit(Event::InviteLinkJoined { request_id, info })
                        .await;
                }
                other => return Some((kind, other)),
            },
            RequestKind::JoinChannel => match reply {
                ActorReply::ChatJoined { peer_id, as_news } => {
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
                other => return Some((kind, other)),
            },
            _ => return Some((kind, reply)),
        }
        None
    }
}
