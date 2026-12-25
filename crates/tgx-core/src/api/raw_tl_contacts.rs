//! Raw TL adapters for contacts, blocked peers, invite links, and group
//! creation (TD-416).

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::{PeerAuth, PeerId as SessionPeerId, PeerRef};

use crate::api::raw_tl_permissions;
use crate::model::{InviteInfo, InviteLink, Peer, PeerId, PeerKind};
use crate::timeout::run_request;

/// Normalized peer plus the session reference required for follow-up calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerContact {
    pub peer: Peer,
    pub peer_ref: PeerRef,
}

fn join_name(first: Option<&str>, last: Option<&str>) -> String {
    let mut name = first.unwrap_or_default().to_string();
    if let Some(last) = last.filter(|value| !value.is_empty()) {
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(last);
    }
    name
}

fn primary_username(user: &tl::types::User) -> Option<String> {
    user.username.clone().or_else(|| {
        user.usernames.as_ref().and_then(|usernames| {
            usernames
                .iter()
                .map(|entry| {
                    let tl::enums::Username::Username(value) = entry;
                    value.username.clone()
                })
                .next()
        })
    })
}

pub(crate) fn user_contact(raw: &tl::enums::User) -> Option<PeerContact> {
    let tl::enums::User::User(user) = raw else {
        return None;
    };
    let session_id = SessionPeerId::user(user.id)?;
    let auth = user
        .access_hash
        .map(PeerAuth::from_hash)
        .unwrap_or_default();
    Some(PeerContact {
        peer: Peer {
            id: PeerId(user.id),
            kind: if user.bot {
                PeerKind::Bot
            } else {
                PeerKind::User
            },
            username: primary_username(user),
            display_name: join_name(user.first_name.as_deref(), user.last_name.as_deref()),
            phone: user.phone.clone(),
            avatar_ref: None,
            send_permissions: None,
        },
        peer_ref: PeerRef {
            id: session_id,
            auth,
        },
    })
}

pub(crate) fn chat_contact(raw: &tl::enums::Chat) -> Option<PeerContact> {
    let send_permissions = match raw {
        tl::enums::Chat::Channel(channel) if channel.min => None,
        _ => Some(raw_tl_permissions::chat_send_permissions(raw)),
    };
    match raw {
        tl::enums::Chat::Chat(chat) => Some(PeerContact {
            peer: Peer {
                id: PeerId(chat.id),
                kind: PeerKind::Group,
                username: None,
                display_name: chat.title.clone(),
                phone: None,
                avatar_ref: None,
                send_permissions,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::chat(chat.id)?,
                auth: PeerAuth::default(),
            },
        }),
        tl::enums::Chat::Forbidden(chat) => Some(PeerContact {
            peer: Peer {
                id: PeerId(chat.id),
                kind: PeerKind::Group,
                username: None,
                display_name: chat.title.clone(),
                phone: None,
                avatar_ref: None,
                send_permissions,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::chat(chat.id)?,
                auth: PeerAuth::default(),
            },
        }),
        tl::enums::Chat::Channel(channel) => {
            let session_id = SessionPeerId::channel(channel.id)?;
            let auth = channel
                .access_hash
                .map(PeerAuth::from_hash)
                .unwrap_or_default();
            Some(PeerContact {
                peer: Peer {
                    id: PeerId(channel.id),
                    kind: if channel.broadcast {
                        PeerKind::Channel
                    } else {
                        PeerKind::Supergroup
                    },
                    username: channel.username.clone(),
                    display_name: channel.title.clone(),
                    phone: None,
                    avatar_ref: None,
                    send_permissions,
                },
                peer_ref: PeerRef {
                    id: session_id,
                    auth,
                },
            })
        }
        tl::enums::Chat::ChannelForbidden(channel) => Some(PeerContact {
            peer: Peer {
                id: PeerId(channel.id),
                kind: if channel.broadcast {
                    PeerKind::Channel
                } else {
                    PeerKind::Supergroup
                },
                username: None,
                display_name: channel.title.clone(),
                phone: None,
                avatar_ref: None,
                send_permissions,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::channel(channel.id)?,
                auth: PeerAuth::from_hash(channel.access_hash),
            },
        }),
        tl::enums::Chat::Community(community) => Some(PeerContact {
            peer: Peer {
                id: PeerId(community.id),
                kind: PeerKind::Channel,
                username: None,
                display_name: community.title.clone(),
                phone: None,
                avatar_ref: None,
                send_permissions,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::channel(community.id)?,
                auth: community
                    .access_hash
                    .map(PeerAuth::from_hash)
                    .unwrap_or_default(),
            },
        }),
        tl::enums::Chat::CommunityForbidden(community) => Some(PeerContact {
            peer: Peer {
                id: PeerId(community.id),
                kind: PeerKind::Channel,
                username: None,
                display_name: community.title.clone(),
                phone: None,
                avatar_ref: None,
                send_permissions,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::channel(community.id)?,
                auth: community
                    .access_hash
                    .map(PeerAuth::from_hash)
                    .unwrap_or_default(),
            },
        }),
        tl::enums::Chat::Empty(_) => None,
    }
}

fn contacts_from_users(users: &[tl::enums::User]) -> Vec<PeerContact> {
    users.iter().filter_map(user_contact).collect()
}

fn contacts_from_chats(chats: &[tl::enums::Chat]) -> Vec<PeerContact> {
    chats.iter().filter_map(chat_contact).collect()
}

pub(crate) fn peer_from_updates(updates: &tl::enums::Updates) -> Option<PeerContact> {
    match updates {
        tl::enums::Updates::Updates(value) => value
            .chats
            .iter()
            .find_map(chat_contact)
            .or_else(|| value.users.iter().find_map(user_contact)),
        tl::enums::Updates::Combined(value) => value
            .chats
            .iter()
            .find_map(chat_contact)
            .or_else(|| value.users.iter().find_map(user_contact)),
        tl::enums::Updates::UpdateShortChatMessage(message) => Some(PeerContact {
            peer: Peer {
                id: PeerId(message.chat_id),
                kind: PeerKind::Group,
                username: None,
                display_name: format!("Chat {}", message.chat_id),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            peer_ref: PeerRef {
                id: SessionPeerId::chat(message.chat_id)?,
                auth: PeerAuth::default(),
            },
        }),
        tl::enums::Updates::UpdateShortMessage(message) => {
            let session_id = SessionPeerId::user(message.user_id)?;
            Some(PeerContact {
                peer: Peer {
                    id: PeerId(message.user_id),
                    kind: PeerKind::User,
                    username: None,
                    display_name: format!("User {}", message.user_id),
                    phone: None,
                    avatar_ref: None,
                    send_permissions: None,
                },
                peer_ref: PeerRef {
                    id: session_id,
                    auth: PeerAuth::default(),
                },
            })
        }
        _ => None,
    }
}

/// Load the current account's contact list.
pub async fn get_contacts(client: &Client, timeout: Option<Duration>) -> Result<Vec<PeerContact>> {
    let response = run_request(
        timeout,
        "Contacts request timed out",
        client.invoke(&tl::functions::contacts::GetContacts { hash: 0 }),
    )
    .await
    .context("Failed to fetch contacts")??;
    match response {
        tl::enums::contacts::Contacts::Contacts(contacts) => {
            Ok(contacts_from_users(&contacts.users))
        }
        tl::enums::contacts::Contacts::NotModified => Ok(Vec::new()),
    }
}

/// Search contacts and global peers by name or username.
pub async fn search_contacts(
    client: &Client,
    query: String,
    timeout: Option<Duration>,
) -> Result<Vec<PeerContact>> {
    let response = run_request(
        timeout,
        "Contact search timed out",
        client.invoke(&tl::functions::contacts::Search {
            broadcasts: true,
            bots: false,
            q: query,
            limit: 20,
        }),
    )
    .await
    .context("Failed to search contacts")??;
    let tl::enums::contacts::Found::Found(found) = response;
    let mut contacts = contacts_from_users(&found.users);
    for contact in contacts_from_chats(&found.chats) {
        if !contacts
            .iter()
            .any(|existing| existing.peer.id == contact.peer.id)
        {
            contacts.push(contact);
        }
    }
    Ok(contacts)
}

/// Search global peers with Telegram's broadcasts/bots flags, preserving
/// server relevance order (`my_results` then `results`).
pub async fn search_peers_by_kind(
    client: &Client,
    query: String,
    kind: crate::api::search::GlobalPeerKind,
    timeout: Option<Duration>,
) -> Result<Vec<PeerContact>> {
    use crate::api::search::GlobalPeerKind;

    let (broadcasts, bots) = match kind {
        GlobalPeerKind::All => (false, false),
        GlobalPeerKind::Channels => (true, false),
        GlobalPeerKind::Bots => (false, true),
    };
    let response = run_request(
        timeout,
        "Peer search timed out",
        client.invoke(&tl::functions::contacts::Search {
            broadcasts,
            bots,
            q: query,
            limit: 30,
        }),
    )
    .await
    .context("Failed to search peers")??;
    let tl::enums::contacts::Found::Found(found) = response;
    let mut contacts = contacts_from_users(&found.users);
    for contact in contacts_from_chats(&found.chats) {
        if !contacts
            .iter()
            .any(|existing| existing.peer.id == contact.peer.id)
        {
            contacts.push(contact);
        }
    }
    let mut ordered = Vec::new();
    for raw in found.my_results.iter().chain(found.results.iter()) {
        let Some(id) = tl_peer_id(raw) else {
            continue;
        };
        if let Some(contact) = contacts.iter().find(|contact| contact.peer.id.0 == id) {
            if !ordered
                .iter()
                .any(|existing: &PeerContact| existing.peer.id == contact.peer.id)
            {
                ordered.push(contact.clone());
            }
        }
    }
    for contact in contacts {
        if !ordered
            .iter()
            .any(|existing| existing.peer.id == contact.peer.id)
        {
            ordered.push(contact);
        }
    }
    Ok(ordered)
}

fn tl_peer_id(peer: &tl::enums::Peer) -> Option<i64> {
    match peer {
        tl::enums::Peer::User(user) => Some(user.user_id),
        tl::enums::Peer::Chat(chat) => Some(chat.chat_id),
        tl::enums::Peer::Channel(channel) => Some(channel.channel_id),
    }
}

/// Resolve a username to a peer contact.
pub async fn resolve_username_contact(
    client: &Client,
    username: &str,
    timeout: Option<Duration>,
) -> Result<Option<PeerContact>> {
    let clean = username.trim().trim_start_matches('@');
    let response = run_request(
        timeout,
        "Username lookup timed out",
        client.invoke(&tl::functions::contacts::ResolveUsername {
            username: clean.to_string(),
            referer: None,
        }),
    )
    .await
    .context("Failed to resolve username")??;
    let tl::enums::contacts::ResolvedPeer::Peer(resolved) = response;
    let target = SessionPeerId::from(&resolved.peer).bare_id();
    if let Some(contact) = contacts_from_users(&resolved.users)
        .into_iter()
        .find(|contact| Some(contact.peer.id.0) == target)
    {
        return Ok(Some(contact));
    }
    Ok(contacts_from_chats(&resolved.chats)
        .into_iter()
        .find(|contact| Some(contact.peer.id.0) == target))
}

/// Add an existing resolved user to contacts.
pub async fn add_contact(
    client: &Client,
    peer_ref: PeerRef,
    first_name: String,
    last_name: String,
    phone: String,
    timeout: Option<Duration>,
) -> Result<()> {
    let input_user: tl::enums::InputUser = peer_ref.into();
    if matches!(input_user, tl::enums::InputUser::Empty) {
        return Err(anyhow!("contact target is not a user"));
    }
    run_request(
        timeout,
        "Add contact timed out",
        client.invoke(&tl::functions::contacts::AddContact {
            add_phone_privacy_exception: false,
            id: input_user,
            first_name,
            last_name,
            phone,
            note: None,
        }),
    )
    .await
    .context("Failed to add contact")??;
    Ok(())
}

/// Import a phone number as a contact, letting Telegram resolve the user.
pub async fn import_contact(
    client: &Client,
    phone: String,
    first_name: String,
    last_name: String,
    timeout: Option<Duration>,
) -> Result<()> {
    let contact = tl::enums::InputContact::InputPhoneContact(tl::types::InputPhoneContact {
        client_id: 0,
        phone,
        first_name,
        last_name,
        note: None,
    });
    run_request(
        timeout,
        "Import contact timed out",
        client.invoke(&tl::functions::contacts::ImportContacts {
            contacts: vec![contact],
        }),
    )
    .await
    .context("Failed to import contact")??;
    Ok(())
}

/// Delete one or more contacts.
pub async fn delete_contacts(
    client: &Client,
    peer_refs: Vec<PeerRef>,
    timeout: Option<Duration>,
) -> Result<()> {
    let users: Vec<tl::enums::InputUser> = peer_refs
        .into_iter()
        .map(tl::enums::InputUser::from)
        .filter(|user| !matches!(user, tl::enums::InputUser::Empty))
        .collect();
    if users.is_empty() {
        return Ok(());
    }
    run_request(
        timeout,
        "Delete contacts timed out",
        client.invoke(&tl::functions::contacts::DeleteContacts { id: users }),
    )
    .await
    .context("Failed to delete contacts")??;
    Ok(())
}

/// Load blocked peers.
pub async fn get_blocked(client: &Client, timeout: Option<Duration>) -> Result<Vec<PeerContact>> {
    let response = run_request(
        timeout,
        "Blocked peers request timed out",
        client.invoke(&tl::functions::contacts::GetBlocked {
            my_stories_from: false,
            offset: 0,
            limit: 100,
        }),
    )
    .await
    .context("Failed to fetch blocked peers")??;
    let (blocked, users, chats) = match response {
        tl::enums::contacts::Blocked::Blocked(value) => (value.blocked, value.users, value.chats),
        tl::enums::contacts::Blocked::Slice(value) => (value.blocked, value.users, value.chats),
    };
    let mut contacts = contacts_from_users(&users);
    contacts.extend(contacts_from_chats(&chats));
    let mut result = Vec::new();
    for entry in blocked {
        let tl::enums::PeerBlocked::Blocked(item) = entry;
        let target = SessionPeerId::from(&item.peer_id).bare_id();
        if let Some(contact) = contacts
            .iter()
            .find(|contact| Some(contact.peer.id.0) == target)
            .cloned()
        {
            result.push(contact);
            continue;
        }
        let (id, kind) = match &item.peer_id {
            tl::enums::Peer::User(user) => (user.user_id, PeerKind::User),
            tl::enums::Peer::Chat(chat) => (chat.chat_id, PeerKind::Group),
            tl::enums::Peer::Channel(channel) => (channel.channel_id, PeerKind::Channel),
        };
        let Some(session_id) = (match kind {
            PeerKind::User => SessionPeerId::user(id),
            PeerKind::Group => SessionPeerId::chat(id),
            _ => SessionPeerId::channel(id),
        }) else {
            continue;
        };
        result.push(PeerContact {
            peer: Peer {
                id: PeerId(id),
                kind,
                username: None,
                display_name: format!("Peer {}", id),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            peer_ref: PeerRef {
                id: session_id,
                auth: PeerAuth::default(),
            },
        });
    }
    Ok(result)
}

pub async fn block_peer(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Block request timed out",
        client.invoke(&tl::functions::contacts::Block {
            my_stories_from: false,
            id: peer_ref.into(),
        }),
    )
    .await
    .context("Failed to block peer")??;
    Ok(())
}

pub async fn unblock_peer(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Unblock request timed out",
        client.invoke(&tl::functions::contacts::Unblock {
            my_stories_from: false,
            id: peer_ref.into(),
        }),
    )
    .await
    .context("Failed to unblock peer")??;
    Ok(())
}

/// Create a basic group with the invited users.
pub async fn create_group(
    client: &Client,
    title: String,
    member_refs: Vec<PeerRef>,
    timeout: Option<Duration>,
) -> Result<PeerContact> {
    let users: Vec<tl::enums::InputUser> = member_refs
        .into_iter()
        .map(tl::enums::InputUser::from)
        .filter(|user| !matches!(user, tl::enums::InputUser::Empty))
        .collect();
    let response = run_request(
        timeout,
        "Create group timed out",
        client.invoke(&tl::functions::messages::CreateChat {
            users,
            title,
            ttl_period: None,
        }),
    )
    .await
    .context("Failed to create group")??;
    let tl::enums::messages::InvitedUsers::Users(invited) = response;
    peer_from_updates(&invited.updates).ok_or_else(|| anyhow!("created group was not returned"))
}

fn invite_hash(link: &str) -> Result<String> {
    let trimmed = link.trim();
    if let Some(hash) = trimmed.strip_prefix("https://t.me/+") {
        return Ok(hash.trim_end_matches('/').to_string());
    }
    if let Some(hash) = trimmed.strip_prefix("http://t.me/+") {
        return Ok(hash.trim_end_matches('/').to_string());
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://t.me/joinchat/")
        .or_else(|| trimmed.strip_prefix("http://t.me/joinchat/"))
        .or_else(|| trimmed.strip_prefix("t.me/joinchat/"))
    {
        return Ok(rest.trim_end_matches('/').to_string());
    }
    if let Some(rest) = trimmed
        .strip_prefix("t.me/+")
        .or_else(|| trimmed.strip_prefix("telegram.me/+"))
    {
        return Ok(rest.trim_end_matches('/').to_string());
    }
    if !trimmed.is_empty() && !trimmed.contains('/') {
        return Ok(trimmed.to_string());
    }
    Err(anyhow!("invalid invite link"))
}

pub(crate) fn invite_link_from_tl(raw: &tl::enums::ExportedChatInvite) -> InviteLink {
    match raw {
        tl::enums::ExportedChatInvite::ChatInviteExported(invite) => InviteLink {
            link: invite.link.clone(),
            title: invite.title.clone(),
            request_needed: invite.request_needed,
            permanent: invite.permanent,
            revoked: invite.revoked,
            usage: invite.usage.map(|value| value.max(0) as u32),
            usage_limit: invite.usage_limit.map(|value| value.max(0) as u32),
            expire_date: invite.expire_date.map(i64::from),
        },
        tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests => InviteLink {
            request_needed: true,
            permanent: true,
            ..InviteLink::default()
        },
    }
}

/// Export an invite link for a peer.
pub async fn export_invite_link(
    client: &Client,
    peer_ref: PeerRef,
    request_needed: bool,
    timeout: Option<Duration>,
) -> Result<InviteLink> {
    let response = run_request(
        timeout,
        "Export invite link timed out",
        client.invoke(&tl::functions::messages::ExportChatInvite {
            legacy_revoke_permanent: false,
            request_needed,
            peer: peer_ref.into(),
            expire_date: None,
            usage_limit: None,
            title: None,
            subscription_pricing: None,
        }),
    )
    .await
    .context("Failed to export invite link")??;
    Ok(invite_link_from_tl(&response))
}

fn chat_from_invite(invite: &tl::enums::ChatInvite) -> InviteInfo {
    match invite {
        tl::enums::ChatInvite::Already(already) => {
            let contact = chat_contact(&already.chat);
            let peer_id = contact.as_ref().map(|contact| contact.peer.id);
            let title = contact
                .map(|contact| contact.peer.display_name)
                .unwrap_or_default();
            InviteInfo {
                title,
                peer_id,
                already_member: true,
                member_count: chat_member_count(&already.chat),
                ..InviteInfo::default()
            }
        }
        tl::enums::ChatInvite::Invite(value) => InviteInfo {
            title: value.title.clone(),
            about: value.about.clone(),
            member_count: Some(value.participants_count.max(0) as u32),
            request_needed: value.request_needed,
            already_member: false,
            public: value.public,
            peer_id: None,
        },
        tl::enums::ChatInvite::Peek(value) => {
            let contact = chat_contact(&value.chat);
            let peer_id = contact.as_ref().map(|contact| contact.peer.id);
            let title = contact
                .map(|contact| contact.peer.display_name)
                .unwrap_or_default();
            InviteInfo {
                title,
                peer_id,
                already_member: false,
                member_count: chat_member_count(&value.chat),
                ..InviteInfo::default()
            }
        }
    }
}

fn chat_member_count(chat: &tl::enums::Chat) -> Option<u32> {
    match chat {
        tl::enums::Chat::Chat(value) => Some(value.participants_count.max(0) as u32),
        tl::enums::Chat::Channel(value) => {
            Some(value.participants_count.unwrap_or_default().max(0) as u32)
        }
        _ => None,
    }
}

/// Preview an invite link without joining.
pub async fn check_invite_link(
    client: &Client,
    link: String,
    timeout: Option<Duration>,
) -> Result<InviteInfo> {
    let hash = invite_hash(&link)?;
    let response = run_request(
        timeout,
        "Invite link check timed out",
        client.invoke(&tl::functions::messages::CheckChatInvite { hash }),
    )
    .await
    .context("Failed to check invite link")??;
    Ok(chat_from_invite(&response))
}

/// Join a chat via invite link.
/// Join a public channel or supergroup, optionally subscribing it to News.
pub async fn join_channel(
    client: &Client,
    peer_ref: PeerRef,
    as_news: bool,
    timeout: Option<Duration>,
) -> Result<()> {
    let channel: tl::enums::InputChannel = peer_ref.into();
    if matches!(channel, tl::enums::InputChannel::Empty) {
        return Err(anyhow!(
            "joining is only available for channels and supergroups"
        ));
    }
    let response = run_request(
        timeout,
        "Join chat timed out",
        client.invoke(&tl::functions::channels::JoinChannel {
            for_news: as_news,
            channel,
        }),
    )
    .await
    .context("Failed to join chat")??;
    match response {
        tl::enums::messages::ChatInviteJoinResult::Ok(_) => Ok(()),
        tl::enums::messages::ChatInviteJoinResult::WebView(_) => {
            Err(anyhow!("joining chat requires confirmation in Telegram"))
        }
    }
}

pub async fn import_invite_link(
    client: &Client,
    link: String,
    timeout: Option<Duration>,
) -> Result<InviteInfo> {
    let hash = invite_hash(&link)?;
    let response = run_request(
        timeout,
        "Join chat timed out",
        client.invoke(&tl::functions::messages::ImportChatInvite { hash }),
    )
    .await
    .context("Failed to join chat")??;
    match response {
        tl::enums::messages::ChatInviteJoinResult::Ok(ok) => {
            let contact = peer_from_updates(&ok.updates)
                .ok_or_else(|| anyhow!("joined chat was not returned"))?;
            Ok(InviteInfo {
                title: contact.peer.display_name,
                about: None,
                member_count: None,
                request_needed: false,
                already_member: true,
                public: false,
                peer_id: Some(contact.peer.id),
            })
        }
        tl::enums::messages::ChatInviteJoinResult::WebView(_) => {
            Err(anyhow!("invite link requires confirmation in Telegram"))
        }
    }
}
