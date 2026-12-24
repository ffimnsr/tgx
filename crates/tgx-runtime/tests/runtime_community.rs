mod support;

use support::{message, peer, recv_matching};
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{
    AccountId, AvailableReaction, ChatAdminRights, ChatFullInfo, ChatMember, ChatMemberRole,
    ChatSendPermissions, ChatStatistics, InviteInfo, InviteLink, MessageId, MessageReaction,
    PeerId, PeerKind, PeerMembership, ReactionKind, StatEntry, StatMetric,
};
use tgx_runtime::backend::{BackendUpdate, UpdateEnvelope};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

fn config() -> RuntimeConfig {
    RuntimeConfig::new(AccountId("1".into()))
}

#[tokio::test]
async fn reactions_send_toggle_availability_and_stream_updates() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let original = message(10, 1, "hello");
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(original),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;

    let like = ReactionKind::Emoji {
        emoticon: "👍".into(),
    };
    handle
        .send(Command::SendReaction {
            peer_id: PeerId(10),
            message_id: MessageId(1),
            reaction: Some(like.clone()),
            big: true,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageReactionsUpdated { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::MessageReactionsUpdated { reactions, .. }
            if reactions.len() == 1
                && reactions[0].chosen
                && reactions[0].reaction == like
                && reactions[0].count == 1
    ));

    handle
        .send(Command::SendReaction {
            peer_id: PeerId(10),
            message_id: MessageId(1),
            reaction: None,
            big: false,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageReactionsUpdated { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::MessageReactionsUpdated { reactions, .. } if reactions.is_empty()
    ));

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageReactions {
            peer_id: PeerId(10),
            message_id: MessageId(1),
            reactions: vec![MessageReaction {
                reaction: ReactionKind::Emoji {
                    emoticon: "🔥".into(),
                },
                count: 4,
                chosen: false,
            }],
        },
    })
    .await
    .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageReactionsUpdated { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::MessageReactionsUpdated { reactions, .. }
            if reactions.len() == 1 && reactions[0].count == 4
    ));

    fake.push_available_reactions(Ok(vec![AvailableReaction {
        emoji: "👍".into(),
        title: "Like".into(),
        premium: false,
        inactive: false,
    }]));
    handle.send(Command::LoadAvailableReactions).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::AvailableReactionsLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::AvailableReactionsLoaded { reactions, .. } if reactions.len() == 1
    ));

    fake.push_available_reactions(Err(ApiError::Network("offline".into())));
    handle.send(Command::LoadAvailableReactions).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::AvailableReactionsFailed { .. })
    })
    .await;

    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::SendReaction { big: true, .. })));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn contacts_blocked_groups_and_invite_links_flow_through_runtime() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let alice = peer(20, "Alice");

    fake.push_contacts(Ok(vec![alice.clone()]));
    handle.send(Command::LoadContacts).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::ContactsLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::ContactsLoaded { contacts, .. } if contacts == vec![alice.clone()]
    ));

    fake.push_contacts(Ok(vec![alice.clone()]));
    handle
        .send(Command::SearchContacts {
            query: "ali".into(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ContactsLoaded { .. })
    })
    .await;

    fake.push_resolved_username(Ok(Some(alice.clone())));
    handle
        .send(Command::ResolveUsername {
            username: "alice".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::PeerResolved { .. })).await;
    assert!(matches!(
        event,
        Event::PeerResolved { username, peer: Some(peer), .. }
            if username == "alice" && peer == alice
    ));

    fake.push_contacts(Ok(vec![alice.clone()]));
    handle
        .send(Command::AddContact {
            peer_id: None,
            username: Some("alice".into()),
            phone: None,
            first_name: "Alice".into(),
            last_name: String::new(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ContactsLoaded { .. })
    })
    .await;

    fake.push_contacts(Ok(Vec::new()));
    handle
        .send(Command::DeleteContact {
            peer_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ContactsLoaded { .. })
    })
    .await;

    fake.push_blocked(Ok(vec![alice.clone()]));
    handle.send(Command::LoadBlockedPeers).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::BlockedPeersLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::BlockedPeersLoaded { peers, .. } if peers == vec![alice.clone()]
    ));

    fake.push_blocked(Ok(vec![alice.clone()]));
    handle
        .send(Command::BlockPeer {
            peer_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::BlockedPeersLoaded { .. })
    })
    .await;

    fake.push_blocked(Ok(Vec::new()));
    handle
        .send(Command::UnblockPeer {
            peer_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::BlockedPeersLoaded { .. })
    })
    .await;

    let group = tgx_core::model::Peer {
        id: PeerId(900),
        kind: PeerKind::Group,
        username: None,
        display_name: "Team".into(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    };
    fake.push_create_group(Ok(group.clone()));
    handle
        .send(Command::CreateGroup {
            title: "Team".into(),
            member_ids: vec![PeerId(20)],
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::ChatCreated { .. })).await;
    assert!(matches!(
        event,
        Event::ChatCreated { peer, .. } if peer == group
    ));

    let link = InviteLink {
        link: "https://t.me/+abc".into(),
        permanent: true,
        ..InviteLink::default()
    };
    fake.push_invite_export(Ok(link.clone()));
    handle
        .send(Command::ExportInviteLink {
            peer_id: PeerId(900),
            request_needed: false,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::InviteLinkExported { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::InviteLinkExported { link: exported, .. } if exported == link
    ));

    let info = InviteInfo {
        title: "Team".into(),
        member_count: Some(3),
        ..InviteInfo::default()
    };
    fake.push_invite_check(Ok(info.clone()));
    handle
        .send(Command::CheckInviteLink {
            link: "https://t.me/+abc".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::InviteLinkChecked { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::InviteLinkChecked { info: checked, .. } if checked == info
    ));

    fake.push_invite_join(Ok(InviteInfo {
        title: "Team".into(),
        already_member: true,
        peer_id: Some(PeerId(900)),
        ..InviteInfo::default()
    }));
    handle
        .send(Command::ImportInviteLink {
            link: "https://t.me/+abc".into(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::InviteLinkJoined { .. })
    })
    .await;

    // Failure mapping
    fake.push_contacts(Err(ApiError::Network("offline".into())));
    handle.send(Command::LoadContacts).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ContactsFailed { .. })
    })
    .await;
    fake.push_invite_check(Err(ApiError::NotFound("bad link".into())));
    handle
        .send(Command::CheckInviteLink { link: "bad".into() })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::InviteLinkFailed { .. })
    })
    .await;

    let calls = fake.calls();
    for expected in [
        FakeCall::LoadContacts,
        FakeCall::SearchContacts {
            query: "ali".into(),
        },
        FakeCall::LoadBlockedPeers,
        FakeCall::BlockPeer {
            peer_id: PeerId(20),
        },
        FakeCall::UnblockPeer {
            peer_id: PeerId(20),
        },
        FakeCall::CreateGroup {
            title: "Team".into(),
            member_ids: vec![PeerId(20)],
        },
        FakeCall::CheckInviteLink {
            link: "https://t.me/+abc".into(),
        },
    ] {
        assert!(calls.contains(&expected), "missing call {expected:?}");
    }
    handle.shutdown().await.unwrap();
}

fn full_info(peer_id: i64, title: &str) -> ChatFullInfo {
    ChatFullInfo {
        peer_id: PeerId(peer_id),
        title: title.into(),
        about: Some("About".into()),
        member_count: Some(2),
        members: vec![ChatMember {
            user: peer(20, "Alice"),
            role: ChatMemberRole::Administrator,
            rank: Some("Mod".into()),
            admin_rights: Some(ChatAdminRights::moderator()),
        }],
        can_view_stats: true,
        invite_link: None,
    }
}

#[tokio::test]
async fn chat_admin_stats_and_moderation_events_work() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let info = full_info(10, "Team");
    fake.push_chat_admin(Ok(info.clone()));
    handle
        .send(Command::LoadChatAdmin {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::ChatAdminLoaded { info: loaded, .. } if loaded == info
    ));

    fake.push_chat_admin(Ok(info.clone()));
    handle
        .send(Command::EditAdmin {
            peer_id: PeerId(10),
            member_id: PeerId(20),
            rights: ChatAdminRights::moderator(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminUpdated { .. })
    })
    .await;

    fake.push_chat_admin(Ok(info.clone()));
    handle
        .send(Command::BanMember {
            peer_id: PeerId(10),
            member_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminUpdated { .. })
    })
    .await;

    fake.push_chat_admin(Ok(info.clone()));
    handle
        .send(Command::UnbanMember {
            peer_id: PeerId(10),
            member_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminUpdated { .. })
    })
    .await;

    fake.push_chat_admin(Ok(info.clone()));
    handle
        .send(Command::InviteMembers {
            peer_id: PeerId(10),
            member_ids: vec![PeerId(21)],
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminUpdated { .. })
    })
    .await;

    fake.push_chat_admin(Ok(full_info(10, "Renamed")));
    handle
        .send(Command::EditChatTitle {
            peer_id: PeerId(10),
            title: "Renamed".into(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminUpdated { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::ChatAdminUpdated { info, .. } if info.title == "Renamed"
    ));

    fake.push_leave_chat(Ok(()));
    handle
        .send(Command::LeaveChat {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::ChatLeft { .. })).await;
    assert!(matches!(
        event,
        Event::ChatLeft { peer_id, .. } if peer_id == PeerId(10)
    ));

    let stats = ChatStatistics {
        peer_id: PeerId(10),
        is_channel: false,
        period: Some("7 days".into()),
        metrics: vec![StatMetric {
            label: "Members".into(),
            current: "10".into(),
            previous: Some("8".into()),
        }],
        top_entries: vec![StatEntry {
            title: "Top poster: Alice".into(),
            detail: "5 messages".into(),
        }],
    };
    fake.push_chat_stats(Ok(stats.clone()));
    handle
        .send(Command::LoadChatStatistics {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::ChatStatisticsLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::ChatStatisticsLoaded { statistics, .. } if statistics == stats
    ));

    fake.push_chat_admin(Err(ApiError::Permission("admin required".into())));
    handle
        .send(Command::LoadChatAdmin {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatAdminFailed { .. })
    })
    .await;
    fake.push_chat_stats(Err(ApiError::Permission("stats hidden".into())));
    handle
        .send(Command::LoadChatStatistics {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatStatisticsFailed { .. })
    })
    .await;

    let mut channel = peer(30, "News Channel");
    channel.kind = PeerKind::Channel;
    channel.username = Some("news_channel".into());
    channel.send_permissions = Some(ChatSendPermissions {
        membership: PeerMembership {
            joined: false,
            in_news: false,
            join_request: false,
        },
        ..Default::default()
    });
    fake.push_resolved_username(Ok(Some(channel.clone())));
    handle
        .send(Command::ResolveUsername {
            username: "news_channel".into(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::PeerResolved { .. })).await;
    fake.push_join_channel(Ok(()));
    handle
        .send(Command::JoinChannel {
            peer_id: PeerId(30),
            as_news: true,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::ChatJoined { .. })).await;
    assert!(matches!(
        event,
        Event::ChatJoined {
            peer_id: PeerId(30),
            as_news: true,
            ..
        }
    ));
    fake.push_join_channel(Err(ApiError::Permission("private".into())));
    handle
        .send(Command::JoinChannel {
            peer_id: PeerId(30),
            as_news: false,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::ChatJoinFailed { .. })
    })
    .await;

    let calls = fake.calls();
    assert!(calls.iter().any(|call| matches!(
        call,
        FakeCall::JoinChannel {
            peer_id: PeerId(30),
            as_news: true,
        }
    )));
    assert!(calls.iter().any(|call| matches!(
        call,
        FakeCall::EditAdmin {
            peer_id: PeerId(10),
            member_id: PeerId(20),
            ..
        }
    )));
    assert!(calls.iter().any(|call| matches!(
        call,
        FakeCall::EditChatTitle { title, .. } if title == "Renamed"
    )));
    handle.shutdown().await.unwrap();
}
