//! Raw TL adapters for channel/group administration, participant management,
//! statistics, and moderation actions (TD-417).

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::{PeerKind as SessionPeerKind, PeerRef};

use crate::api::raw_tl_contacts::{chat_contact, invite_link_from_tl, user_contact, PeerContact};
use crate::model::{
    ChatAdminRights, ChatFullInfo, ChatMember, ChatMemberRole, ChatStatistics, Peer, PeerId,
    PeerKind, StatEntry, StatMetric,
};
use crate::timeout::run_request;

const PARTICIPANT_LIMIT: i32 = 100;

/// Full chat info plus session refs discovered while loading it.
#[derive(Debug, Clone)]
pub struct AdminSnapshot {
    pub info: ChatFullInfo,
    pub refs: Vec<PeerRef>,
}

fn convert_admin_rights(raw: &tl::enums::ChatAdminRights) -> ChatAdminRights {
    let tl::enums::ChatAdminRights::Rights(rights) = raw;
    ChatAdminRights {
        change_info: rights.change_info,
        post_messages: rights.post_messages,
        edit_messages: rights.edit_messages,
        delete_messages: rights.delete_messages,
        ban_users: rights.ban_users,
        invite_users: rights.invite_users,
        pin_messages: rights.pin_messages,
        add_admins: rights.add_admins,
        anonymous: rights.anonymous,
        manage_call: rights.manage_call,
        other: rights.other,
        manage_topics: rights.manage_topics,
    }
}

fn to_tl_admin_rights(rights: &ChatAdminRights) -> tl::enums::ChatAdminRights {
    tl::enums::ChatAdminRights::Rights(tl::types::ChatAdminRights {
        change_info: rights.change_info,
        post_messages: rights.post_messages,
        edit_messages: rights.edit_messages,
        delete_messages: rights.delete_messages,
        ban_users: rights.ban_users,
        invite_users: rights.invite_users,
        pin_messages: rights.pin_messages,
        add_admins: rights.add_admins,
        anonymous: rights.anonymous,
        manage_call: rights.manage_call,
        other: rights.other,
        manage_topics: rights.manage_topics,
        post_stories: false,
        edit_stories: false,
        delete_stories: false,
        manage_direct_messages: false,
        manage_ranks: false,
        manage_linked_peers: false,
        manage_welcome_messages: false,
    })
}

fn banned_rights(banned: bool) -> tl::enums::ChatBannedRights {
    tl::enums::ChatBannedRights::Rights(tl::types::ChatBannedRights {
        view_messages: banned,
        send_messages: false,
        send_media: false,
        send_stickers: false,
        send_gifs: false,
        send_games: false,
        send_inline: false,
        embed_links: false,
        send_polls: false,
        change_info: false,
        invite_users: false,
        pin_messages: false,
        manage_topics: false,
        send_photos: false,
        send_videos: false,
        send_roundvideos: false,
        send_audios: false,
        send_voices: false,
        send_docs: false,
        send_plain: false,
        edit_rank: false,
        send_reactions: false,
        manage_linked_peers: false,
        until_date: 0,
    })
}

fn fallback_peer(id: i64) -> Peer {
    Peer {
        id: PeerId(id),
        kind: PeerKind::User,
        username: None,
        display_name: format!("User {id}"),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    }
}

fn build_user_map(
    users: impl IntoIterator<Item = tl::enums::User>,
    refs: &mut Vec<PeerRef>,
) -> HashMap<i64, Peer> {
    let mut map = HashMap::new();
    for user in users {
        if let Some(PeerContact { peer, peer_ref }) = user_contact(&user) {
            map.insert(peer.id.0, peer);
            refs.push(peer_ref);
        }
    }
    map
}

fn channel_member(
    participant: &tl::enums::ChannelParticipant,
    users: &HashMap<i64, Peer>,
) -> Option<ChatMember> {
    let (user_id, role, rank, rights) = match participant {
        tl::enums::ChannelParticipant::Participant(item) => (
            item.user_id,
            ChatMemberRole::Member,
            item.rank.clone(),
            None,
        ),
        tl::enums::ChannelParticipant::ParticipantSelf(item) => (
            item.user_id,
            ChatMemberRole::Member,
            item.rank.clone(),
            None,
        ),
        tl::enums::ChannelParticipant::Creator(item) => (
            item.user_id,
            ChatMemberRole::Owner,
            item.rank.clone(),
            Some(convert_admin_rights(&item.admin_rights)),
        ),
        tl::enums::ChannelParticipant::Admin(item) => (
            item.user_id,
            ChatMemberRole::Administrator,
            item.rank.clone(),
            Some(convert_admin_rights(&item.admin_rights)),
        ),
        tl::enums::ChannelParticipant::Banned(item) => {
            let id = tl_peer_id(&item.peer)?;
            (id, ChatMemberRole::Banned, item.rank.clone(), None)
        }
        tl::enums::ChannelParticipant::Left(_) => return None,
    };
    Some(ChatMember {
        user: users
            .get(&user_id)
            .cloned()
            .unwrap_or_else(|| fallback_peer(user_id)),
        role,
        rank,
        admin_rights: rights,
    })
}

fn tl_peer_id(peer: &tl::enums::Peer) -> Option<i64> {
    Some(match peer {
        tl::enums::Peer::User(user) => user.user_id,
        tl::enums::Peer::Chat(chat) => chat.chat_id,
        tl::enums::Peer::Channel(channel) => channel.channel_id,
    })
}

fn chat_member(participant: &tl::enums::ChatParticipant, users: &HashMap<i64, Peer>) -> ChatMember {
    let (user_id, role, rank, rights) = match participant {
        tl::enums::ChatParticipant::Participant(item) => (
            item.user_id,
            ChatMemberRole::Member,
            item.rank.clone(),
            None,
        ),
        tl::enums::ChatParticipant::Admin(item) => (
            item.user_id,
            ChatMemberRole::Administrator,
            item.rank.clone(),
            Some(ChatAdminRights::moderator()),
        ),
        tl::enums::ChatParticipant::Creator(item) => (
            item.user_id,
            ChatMemberRole::Owner,
            item.rank.clone(),
            Some(ChatAdminRights::moderator()),
        ),
    };
    ChatMember {
        user: users
            .get(&user_id)
            .cloned()
            .unwrap_or_else(|| fallback_peer(user_id)),
        role,
        rank,
        admin_rights: rights,
    }
}

/// Load full chat/channel info and participants for the admin panel.
pub async fn load_chat_admin(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<AdminSnapshot> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        load_channel_admin(client, peer_ref, timeout).await
    } else {
        load_basic_chat_admin(client, peer_ref, timeout).await
    }
}

async fn load_channel_admin(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<AdminSnapshot> {
    let channel: tl::enums::InputChannel = peer_ref.into();
    if matches!(channel, tl::enums::InputChannel::Empty) {
        return Err(anyhow!("peer is not a channel"));
    }
    let response = run_request(
        timeout,
        "Channel info request timed out",
        client.invoke(&tl::functions::channels::GetFullChannel {
            channel: channel.clone(),
        }),
    )
    .await
    .context("Failed to fetch channel info")??;
    let tl::enums::messages::ChatFull::Full(content) = response;
    let tl::enums::ChatFull::ChannelFull(full) = content.full_chat else {
        return Err(anyhow!("channel full info was missing"));
    };
    let mut refs = Vec::new();
    let mut users = build_user_map(content.users, &mut refs);
    let mut members = Vec::new();
    let participants = run_request(
        timeout,
        "Participants request timed out",
        client.invoke(&tl::functions::channels::GetParticipants {
            channel: channel.clone(),
            filter: tl::enums::ChannelParticipantsFilter::ChannelParticipantsRecent,
            offset: 0,
            limit: PARTICIPANT_LIMIT,
            hash: 0,
        }),
    )
    .await;
    if let Ok(Ok(tl::enums::channels::ChannelParticipants::Participants(page))) = participants {
        users.extend(build_user_map(page.users, &mut refs));
        for participant in &page.participants {
            if let Some(member) = channel_member(participant, &users) {
                members.push(member);
            }
        }
    }
    let info = ChatFullInfo {
        peer_id: PeerId(full.id),
        title: content
            .chats
            .iter()
            .filter_map(chat_contact)
            .find(|contact| contact.peer.id == PeerId(full.id))
            .map(|contact| contact.peer.display_name)
            .unwrap_or_default(),
        about: (!full.about.trim().is_empty()).then_some(full.about.clone()),
        member_count: full
            .participants_count
            .map(|count| count.max(0) as u32)
            .or(Some(members.len() as u32)),
        members,
        can_view_stats: full.can_view_stats,
        invite_link: full.exported_invite.as_ref().map(invite_link_from_tl),
    };
    Ok(AdminSnapshot { info, refs })
}

async fn load_basic_chat_admin(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<AdminSnapshot> {
    let chat_id: i64 = peer_ref.into();
    if chat_id == 0 {
        return Err(anyhow!("peer is not a group chat"));
    }
    let response = run_request(
        timeout,
        "Group info request timed out",
        client.invoke(&tl::functions::messages::GetFullChat { chat_id }),
    )
    .await
    .context("Failed to fetch group info")??;
    let tl::enums::messages::ChatFull::Full(content) = response;
    let tl::enums::ChatFull::Full(full) = content.full_chat else {
        return Err(anyhow!("group full info was missing"));
    };
    let mut refs = Vec::new();
    let users = build_user_map(content.users, &mut refs);
    let mut members = Vec::new();
    if let tl::enums::ChatParticipants::Participants(page) = full.participants {
        for participant in &page.participants {
            members.push(chat_member(participant, &users));
        }
    }
    let info = ChatFullInfo {
        peer_id: PeerId(full.id),
        title: content
            .chats
            .iter()
            .filter_map(chat_contact)
            .find(|contact| contact.peer.id == PeerId(full.id))
            .map(|contact| contact.peer.display_name)
            .unwrap_or_default(),
        about: (!full.about.trim().is_empty()).then_some(full.about.clone()),
        member_count: Some(members.len() as u32),
        members,
        can_view_stats: false,
        invite_link: full.exported_invite.as_ref().map(invite_link_from_tl),
    };
    Ok(AdminSnapshot { info, refs })
}

pub async fn edit_admin(
    client: &Client,
    peer_ref: PeerRef,
    member_ref: PeerRef,
    rights: &ChatAdminRights,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        let channel: tl::enums::InputChannel = peer_ref.into();
        let user_id: tl::enums::InputUser = member_ref.into();
        run_request(
            timeout,
            "Update admin rights timed out",
            client.invoke(&tl::functions::channels::EditAdmin {
                channel,
                user_id,
                admin_rights: to_tl_admin_rights(rights),
                rank: None,
            }),
        )
        .await
        .context("Failed to update admin rights")??;
    } else {
        let chat_id: i64 = peer_ref.into();
        let user_id: tl::enums::InputUser = member_ref.into();
        run_request(
            timeout,
            "Update admin rights timed out",
            client.invoke(&tl::functions::messages::EditChatAdmin {
                chat_id,
                user_id,
                is_admin: rights.has_any(),
            }),
        )
        .await
        .context("Failed to update admin rights")??;
    }
    Ok(())
}

pub async fn set_banned(
    client: &Client,
    peer_ref: PeerRef,
    member_ref: PeerRef,
    banned: bool,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        let channel: tl::enums::InputChannel = peer_ref.into();
        run_request(
            timeout,
            "Ban request timed out",
            client.invoke(&tl::functions::channels::EditBanned {
                channel,
                participant: member_ref.into(),
                banned_rights: banned_rights(banned),
            }),
        )
        .await
        .context("Failed to update member ban")??;
    } else {
        let chat_id: i64 = peer_ref.into();
        let user_id: tl::enums::InputUser = member_ref.into();
        if banned {
            run_request(
                timeout,
                "Ban request timed out",
                client.invoke(&tl::functions::messages::DeleteChatUser {
                    revoke_history: false,
                    chat_id,
                    user_id,
                }),
            )
            .await
            .context("Failed to remove member")??;
        } else {
            run_request(
                timeout,
                "Unban request timed out",
                client.invoke(&tl::functions::messages::AddChatUser {
                    chat_id,
                    user_id,
                    fwd_limit: 0,
                }),
            )
            .await
            .context("Failed to add member back")??;
        }
    }
    Ok(())
}

pub async fn invite_members(
    client: &Client,
    peer_ref: PeerRef,
    member_refs: Vec<PeerRef>,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        let channel: tl::enums::InputChannel = peer_ref.into();
        let users: Vec<tl::enums::InputUser> = member_refs
            .into_iter()
            .map(tl::enums::InputUser::from)
            .filter(|user| !matches!(user, tl::enums::InputUser::Empty))
            .collect();
        if users.is_empty() {
            return Ok(());
        }
        run_request(
            timeout,
            "Invite request timed out",
            client.invoke(&tl::functions::channels::InviteToChannel { channel, users }),
        )
        .await
        .context("Failed to invite members")??;
    } else {
        let chat_id: i64 = peer_ref.into();
        for member_ref in member_refs {
            let user_id: tl::enums::InputUser = member_ref.into();
            if matches!(user_id, tl::enums::InputUser::Empty) {
                continue;
            }
            run_request(
                timeout,
                "Invite request timed out",
                client.invoke(&tl::functions::messages::AddChatUser {
                    chat_id,
                    user_id,
                    fwd_limit: 0,
                }),
            )
            .await
            .context("Failed to invite member")??;
        }
    }
    Ok(())
}

pub async fn leave_chat(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        let channel: tl::enums::InputChannel = peer_ref.into();
        run_request(
            timeout,
            "Leave chat timed out",
            client.invoke(&tl::functions::channels::LeaveChannel { channel }),
        )
        .await
        .context("Failed to leave chat")??;
    } else {
        let chat_id: i64 = peer_ref.into();
        run_request(
            timeout,
            "Leave chat timed out",
            client.invoke(&tl::functions::messages::DeleteChatUser {
                revoke_history: false,
                chat_id,
                user_id: tl::enums::InputUser::UserSelf,
            }),
        )
        .await
        .context("Failed to leave chat")??;
    }
    Ok(())
}

pub async fn edit_title(
    client: &Client,
    peer_ref: PeerRef,
    title: String,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == SessionPeerKind::Channel {
        let channel: tl::enums::InputChannel = peer_ref.into();
        run_request(
            timeout,
            "Edit title timed out",
            client.invoke(&tl::functions::channels::EditTitle { channel, title }),
        )
        .await
        .context("Failed to edit chat title")??;
    } else {
        let chat_id: i64 = peer_ref.into();
        run_request(
            timeout,
            "Edit title timed out",
            client.invoke(&tl::functions::messages::EditChatTitle { chat_id, title }),
        )
        .await
        .context("Failed to edit chat title")??;
    }
    Ok(())
}

fn format_value(value: f64) -> String {
    if value.fract().abs() < 0.000_001 {
        format!("{}", value as i64)
    } else {
        format!("{value:.1}")
    }
}

fn metric(label: &str, raw: &tl::enums::StatsAbsValueAndPrev) -> StatMetric {
    let tl::enums::StatsAbsValueAndPrev::Prev(value) = raw;
    StatMetric {
        label: label.to_string(),
        current: format_value(value.current),
        previous: Some(format_value(value.previous)),
    }
}

fn period_label(raw: &tl::enums::StatsDateRangeDays) -> String {
    let tl::enums::StatsDateRangeDays::Days(range) = raw;
    let days = ((range.max_date - range.min_date).max(0)) / 86_400;
    format!("{days} days")
}

fn user_names(users: &[tl::enums::User]) -> HashMap<i64, String> {
    users
        .iter()
        .filter_map(user_contact)
        .map(|contact| (contact.peer.id.0, contact.peer.display_name))
        .collect()
}

fn name_for(names: &HashMap<i64, String>, id: i64) -> String {
    names
        .get(&id)
        .cloned()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| format!("User {id}"))
}

fn convert_broadcast_stats(
    peer_id: PeerId,
    response: tl::enums::stats::BroadcastStats,
) -> ChatStatistics {
    let tl::enums::stats::BroadcastStats::Stats(stats) = response;
    let mut metrics = vec![
        metric("Followers", &stats.followers),
        metric("Views per post", &stats.views_per_post),
        metric("Shares per post", &stats.shares_per_post),
        metric("Reactions per post", &stats.reactions_per_post),
    ];
    let tl::enums::StatsPercentValue::Value(percent) = stats.enabled_notifications;
    let pct = if percent.total > 0.0 {
        percent.part / percent.total * 100.0
    } else {
        0.0
    };
    metrics.push(StatMetric {
        label: "Enabled notifications".to_string(),
        current: format!("{pct:.1}%"),
        previous: None,
    });
    let mut top_entries = Vec::new();
    for counter in stats.recent_posts_interactions {
        match counter {
            tl::enums::PostInteractionCounters::Message(item) => top_entries.push(StatEntry {
                title: format!("Post #{}", item.msg_id),
                detail: format!(
                    "{} views · {} forwards · {} reactions",
                    item.views, item.forwards, item.reactions
                ),
            }),
            tl::enums::PostInteractionCounters::Story(item) => top_entries.push(StatEntry {
                title: format!("Story #{}", item.story_id),
                detail: format!(
                    "{} views · {} forwards · {} reactions",
                    item.views, item.forwards, item.reactions
                ),
            }),
        }
    }
    ChatStatistics {
        peer_id,
        is_channel: true,
        period: Some(period_label(&stats.period)),
        metrics,
        top_entries,
    }
}

fn convert_megagroup_stats(
    peer_id: PeerId,
    response: tl::enums::stats::MegagroupStats,
) -> ChatStatistics {
    let tl::enums::stats::MegagroupStats::Stats(stats) = response;
    let names = user_names(&stats.users);
    let metrics = vec![
        metric("Members", &stats.members),
        metric("Messages", &stats.messages),
        metric("Viewers", &stats.viewers),
        metric("Posters", &stats.posters),
    ];
    let mut top_entries = Vec::new();
    for poster in stats.top_posters {
        let tl::enums::StatsGroupTopPoster::Poster(poster) = poster;
        top_entries.push(StatEntry {
            title: format!("Top poster: {}", name_for(&names, poster.user_id)),
            detail: format!(
                "{} messages (avg {} chars)",
                poster.messages, poster.avg_chars
            ),
        });
    }
    for admin in stats.top_admins {
        let tl::enums::StatsGroupTopAdmin::Admin(admin) = admin;
        top_entries.push(StatEntry {
            title: format!("Top admin: {}", name_for(&names, admin.user_id)),
            detail: format!(
                "{} deleted · {} removed · {} banned",
                admin.deleted, admin.kicked, admin.banned
            ),
        });
    }
    for inviter in stats.top_inviters {
        let tl::enums::StatsGroupTopInviter::Inviter(inviter) = inviter;
        top_entries.push(StatEntry {
            title: format!("Top inviter: {}", name_for(&names, inviter.user_id)),
            detail: format!("{} invited", inviter.invitations),
        });
    }
    ChatStatistics {
        peer_id,
        is_channel: false,
        period: Some(period_label(&stats.period)),
        metrics,
        top_entries,
    }
}

/// Load channel or supergroup statistics.
pub async fn load_chat_statistics(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<ChatStatistics> {
    let channel: tl::enums::InputChannel = peer_ref.into();
    if matches!(channel, tl::enums::InputChannel::Empty) {
        return Err(anyhow!(
            "statistics are only available for channels and supergroups"
        ));
    }
    let broadcast = run_request(
        timeout,
        "Channel statistics timed out",
        client.invoke(&tl::functions::stats::GetBroadcastStats {
            dark: false,
            channel: channel.clone(),
        }),
    )
    .await;
    if let Ok(Ok(response)) = broadcast {
        return Ok(convert_broadcast_stats(
            PeerId(peer_ref.id.bare_id().unwrap_or_default()),
            response,
        ));
    }
    let megagroup = run_request(
        timeout,
        "Group statistics timed out",
        client.invoke(&tl::functions::stats::GetMegagroupStats {
            dark: false,
            channel,
        }),
    )
    .await
    .context("Failed to fetch chat statistics")??;
    Ok(convert_megagroup_stats(
        PeerId(peer_ref.id.bare_id().unwrap_or_default()),
        megagroup,
    ))
}
