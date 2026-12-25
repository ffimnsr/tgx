//! Raw TL adapter boundary.
//!
//! Capabilities that are missing from grammers high-level APIs are isolated
//! here. Callers receive normalized values (message ids, peer refs) and never
//! import `grammers_client::tl` types themselves.

use anyhow::{anyhow, Context, Result};
use grammers_client::peer::Peer;
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::{PeerKind, PeerRef};
use std::time::Duration;

use crate::model::{Folder, FolderId, FolderRule, PeerId};
use crate::timeout::run_request;

/// Normalized authorization/session entry returned by the raw TL adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSession {
    pub hash: i64,
    pub current: bool,
    pub device_model: String,
    pub platform: String,
    pub system_version: String,
    pub app_name: String,
    pub app_version: String,
    pub date_created: i32,
    pub date_active: i32,
}

impl RawSession {
    pub fn id(&self) -> String {
        self.hash.to_string()
    }
}

/// One page of comment reply message ids plus the server-reported thread size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawReplyPage {
    pub ids: Vec<i32>,
    pub total: Option<u32>,
}

/// Discussion peer and root message for a channel post's comment thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawDiscussionInfo {
    pub peer_ref: PeerRef,
    pub root_id: i32,
}

/// Fetch one page of comment reply message ids for a channel post.
pub async fn get_reply_ids(
    client: &Client,
    peer_ref: PeerRef,
    msg_id: i32,
    offset_id: i32,
    offset_date: i32,
    limit: i32,
    timeout: Option<Duration>,
) -> Result<Vec<i32>> {
    Ok(get_reply_page(
        client,
        peer_ref,
        msg_id,
        offset_id,
        offset_date,
        limit,
        timeout,
    )
    .await?
    .ids)
}

/// Fetch one page of comment reply ids and the total thread count when supplied.
pub async fn get_reply_page(
    client: &Client,
    peer_ref: PeerRef,
    msg_id: i32,
    offset_id: i32,
    offset_date: i32,
    limit: i32,
    timeout: Option<Duration>,
) -> Result<RawReplyPage> {
    let response = run_request(
        timeout,
        "Comment thread request timed out",
        client.invoke(&tl::functions::messages::GetReplies {
            peer: peer_ref.into(),
            msg_id,
            offset_id,
            offset_date,
            add_offset: 0,
            limit,
            max_id: 0,
            min_id: 0,
            hash: 0,
        }),
    )
    .await
    .with_context(|| format!("Failed to fetch comments for message id={}", msg_id))??;

    let total = match &response {
        tl::enums::messages::Messages::Slice(result) => Some(result.count.max(0) as u32),
        tl::enums::messages::Messages::ChannelMessages(result) => Some(result.count.max(0) as u32),
        _ => None,
    };
    Ok(RawReplyPage {
        ids: raw_message_ids(response),
        total,
    })
}

/// Resolve the discussion peer and root message for a channel post's comments.
pub async fn get_discussion_info(
    client: &Client,
    peer_ref: PeerRef,
    msg_id: i32,
    timeout: Option<Duration>,
) -> Result<Option<RawDiscussionInfo>> {
    let response = run_request(
        timeout,
        "Discussion lookup timed out",
        client.invoke(&tl::functions::messages::GetDiscussionMessage {
            peer: peer_ref.into(),
            msg_id,
        }),
    )
    .await
    .with_context(|| format!("Failed to resolve discussion for message id={}", msg_id))??;

    let tl::enums::messages::DiscussionMessage::Message(discussion) = response;
    let root_id = discussion
        .messages
        .iter()
        .find_map(|message| match message {
            tl::enums::Message::Message(message) => Some(message.id),
            tl::enums::Message::Service(message) => Some(message.id),
            tl::enums::Message::Empty(_) => None,
        });
    let mut discussion_peer = None;
    for chat in discussion.chats {
        let peer = Peer::from_raw(client, chat);
        if let Ok(Some(reply_peer_ref)) = peer.to_ref().await {
            if reply_peer_ref.id != peer_ref.id {
                discussion_peer = Some(reply_peer_ref);
                break;
            }
        }
    }

    Ok(match (discussion_peer, root_id) {
        (Some(peer_ref), Some(root_id)) => Some(RawDiscussionInfo { peer_ref, root_id }),
        _ => None,
    })
}

/// Resolve the discussion peer for a channel post, falling back to `peer_ref`.
pub async fn get_discussion_peer_ref(
    client: &Client,
    peer_ref: PeerRef,
    msg_id: i32,
    timeout: Option<Duration>,
) -> Result<PeerRef> {
    Ok(get_discussion_info(client, peer_ref, msg_id, timeout)
        .await?
        .map(|info| info.peer_ref)
        .unwrap_or(peer_ref))
}

/// Load dialog folders (chat filters).
pub async fn get_folders(client: &Client, timeout: Option<Duration>) -> Result<Vec<Folder>> {
    let response = run_request(
        timeout,
        "Folder list request timed out",
        client.invoke(&tl::functions::messages::GetDialogFilters {}),
    )
    .await
    .context("Failed to fetch dialog folders")??;

    let tl::enums::messages::DialogFilters::Filters(filters) = response;
    Ok(filters
        .filters
        .into_iter()
        .enumerate()
        .filter_map(|(index, filter)| convert_folder(index, filter))
        .collect())
}

/// Add or remove `peer_id` from an existing dialog folder, persisting the
/// updated filter on the server and returning the refreshed folder list.
pub async fn set_folder_peer(
    client: &Client,
    folder_id: FolderId,
    peer_id: PeerId,
    peer_ref: PeerRef,
    include: bool,
    timeout: Option<Duration>,
) -> Result<Vec<Folder>> {
    let response = run_request(
        timeout,
        "Folder list request timed out",
        client.invoke(&tl::functions::messages::GetDialogFilters {}),
    )
    .await
    .context("Failed to fetch dialog folders")??;
    let tl::enums::messages::DialogFilters::Filters(mut filters) = response;
    let index = filters
        .filters
        .iter()
        .position(|filter| dialog_filter_id(filter) == Some(folder_id.0))
        .ok_or_else(|| anyhow!("folder {} not found", folder_id.0))?;
    let input_peer = tl::enums::InputPeer::from(peer_ref);
    if !update_filter_peer(&mut filters.filters[index], peer_id, &input_peer, include) {
        return Err(anyhow!("folder {} not found", folder_id.0));
    }
    let updated = filters.filters[index].clone();
    let accepted = run_request(
        timeout,
        "Folder update request timed out",
        client.invoke(&tl::functions::messages::UpdateDialogFilter {
            id: folder_id.0,
            filter: Some(updated),
        }),
    )
    .await
    .context("Failed to update dialog folder")??;
    if !accepted {
        return Err(anyhow!("Telegram rejected folder update"));
    }
    Ok(filters
        .filters
        .into_iter()
        .enumerate()
        .filter_map(|(index, filter)| convert_folder(index, filter))
        .collect())
}

fn dialog_filter_id(filter: &tl::enums::DialogFilter) -> Option<i32> {
    match filter {
        tl::enums::DialogFilter::Filter(filter) => Some(filter.id),
        tl::enums::DialogFilter::Chatlist(filter) => Some(filter.id),
        tl::enums::DialogFilter::Default => None,
    }
}

fn update_filter_peer(
    filter: &mut tl::enums::DialogFilter,
    peer_id: PeerId,
    input_peer: &tl::enums::InputPeer,
    include: bool,
) -> bool {
    let target = peer_id.0.to_string();
    let matches =
        |peer: &tl::enums::InputPeer| input_peer_id(peer).as_deref() == Some(target.as_str());
    match filter {
        tl::enums::DialogFilter::Filter(filter) => {
            let present =
                filter.pinned_peers.iter().any(matches) || filter.include_peers.iter().any(matches);
            if include {
                filter.exclude_peers.retain(|peer| !matches(peer));
                if !present {
                    filter.include_peers.push(input_peer.clone());
                }
            } else {
                filter.pinned_peers.retain(|peer| !matches(peer));
                filter.include_peers.retain(|peer| !matches(peer));
                if !filter.exclude_peers.iter().any(matches) {
                    filter.exclude_peers.push(input_peer.clone());
                }
            }
            true
        }
        tl::enums::DialogFilter::Chatlist(filter) => {
            if include {
                let present = filter.pinned_peers.iter().any(matches)
                    || filter.include_peers.iter().any(matches);
                if !present {
                    filter.include_peers.push(input_peer.clone());
                }
            } else {
                filter.pinned_peers.retain(|peer| !matches(peer));
                filter.include_peers.retain(|peer| !matches(peer));
            }
            true
        }
        tl::enums::DialogFilter::Default => false,
    }
}

fn convert_folder(index: usize, filter: tl::enums::DialogFilter) -> Option<Folder> {
    let (id, title, emoticon, rules) = match filter {
        tl::enums::DialogFilter::Filter(filter) => {
            let mut rules = Vec::new();
            push_flag_rule(&mut rules, "contacts", filter.contacts);
            push_flag_rule(&mut rules, "non_contacts", filter.non_contacts);
            push_flag_rule(&mut rules, "groups", filter.groups);
            push_flag_rule(&mut rules, "broadcasts", filter.broadcasts);
            push_flag_rule(&mut rules, "bots", filter.bots);
            push_flag_rule(&mut rules, "exclude_muted", filter.exclude_muted);
            push_flag_rule(&mut rules, "exclude_read", filter.exclude_read);
            push_flag_rule(&mut rules, "exclude_archived", filter.exclude_archived);
            for peer in filter
                .pinned_peers
                .iter()
                .chain(filter.include_peers.iter())
            {
                push_peer_rule(&mut rules, peer, true);
            }
            for peer in &filter.exclude_peers {
                push_peer_rule(&mut rules, peer, false);
            }
            (
                filter.id,
                text_with_entities(filter.title),
                filter.emoticon,
                rules,
            )
        }
        tl::enums::DialogFilter::Chatlist(filter) => {
            let mut rules = Vec::new();
            for peer in filter
                .pinned_peers
                .iter()
                .chain(filter.include_peers.iter())
            {
                push_peer_rule(&mut rules, peer, true);
            }
            (
                filter.id,
                text_with_entities(filter.title),
                filter.emoticon,
                rules,
            )
        }
        tl::enums::DialogFilter::Default => return None,
    };

    Some(Folder {
        id: FolderId(id),
        title,
        emoticon,
        order: index as i32,
        rules,
    })
}

fn text_with_entities(value: tl::enums::TextWithEntities) -> String {
    match value {
        tl::enums::TextWithEntities::Entities(text) => text.text,
    }
}

fn push_flag_rule(rules: &mut Vec<FolderRule>, kind: &str, enabled: bool) {
    if enabled {
        rules.push(FolderRule {
            kind: kind.to_string(),
            value: "true".to_string(),
            include: true,
        });
    }
}

fn push_peer_rule(rules: &mut Vec<FolderRule>, peer: &tl::enums::InputPeer, include: bool) {
    if let Some(id) = input_peer_id(peer) {
        rules.push(FolderRule {
            kind: "peer".to_string(),
            value: id,
            include,
        });
    }
}

fn input_peer_id(peer: &tl::enums::InputPeer) -> Option<String> {
    match peer {
        tl::enums::InputPeer::Chat(chat) => Some(chat.chat_id.to_string()),
        tl::enums::InputPeer::User(user) => Some(user.user_id.to_string()),
        tl::enums::InputPeer::Channel(channel) => Some(channel.channel_id.to_string()),
        tl::enums::InputPeer::UserFromMessage(user) => Some(user.user_id.to_string()),
        tl::enums::InputPeer::ChannelFromMessage(channel) => Some(channel.channel_id.to_string()),
        tl::enums::InputPeer::Empty | tl::enums::InputPeer::PeerSelf => None,
    }
}

/// List active account authorizations (sessions).
pub async fn get_sessions(client: &Client, timeout: Option<Duration>) -> Result<Vec<RawSession>> {
    let response = run_request(
        timeout,
        "Session list request timed out",
        client.invoke(&tl::functions::account::GetAuthorizations {}),
    )
    .await
    .context("Failed to fetch account authorizations")??;

    let tl::enums::account::Authorizations::Authorizations(authorizations) = response;
    Ok(authorizations
        .authorizations
        .into_iter()
        .map(|entry| {
            let tl::enums::Authorization::Authorization(auth) = entry;
            RawSession {
                hash: auth.hash,
                current: auth.current,
                device_model: auth.device_model,
                platform: auth.platform,
                system_version: auth.system_version,
                app_name: auth.app_name,
                app_version: auth.app_version,
                date_created: auth.date_created,
                date_active: auth.date_active,
            }
        })
        .collect())
}

/// Terminate one other session by its authorization hash.
pub async fn reset_authorization(
    client: &Client,
    session_hash: i64,
    timeout: Option<Duration>,
) -> Result<bool> {
    let result = run_request(
        timeout,
        "Terminate session request timed out",
        client.invoke(&tl::functions::account::ResetAuthorization { hash: session_hash }),
    )
    .await
    .context("Failed to terminate account session")??;
    Ok(result)
}

/// Update the current user's profile fields.
pub async fn update_profile(
    client: &Client,
    first_name: Option<String>,
    last_name: Option<String>,
    bio: Option<String>,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Profile update request timed out",
        client.invoke(&tl::functions::account::UpdateProfile {
            first_name,
            last_name,
            about: bio,
        }),
    )
    .await
    .context("Failed to update profile")??;
    Ok(())
}

/// Mark history read up to `max_id` for a peer.
pub async fn read_history(
    client: &Client,
    peer_ref: PeerRef,
    max_id: i32,
    timeout: Option<Duration>,
) -> Result<()> {
    if peer_ref.id.kind() == PeerKind::Channel {
        run_request(
            timeout,
            "Mark-read request timed out",
            client.invoke(&tl::functions::channels::ReadHistory {
                channel: peer_ref.into(),
                max_id,
            }),
        )
        .await
        .context("Failed to mark history read")??;
    } else {
        run_request(
            timeout,
            "Mark-read request timed out",
            client.invoke(&tl::functions::messages::ReadHistory {
                peer: peer_ref.into(),
                max_id,
            }),
        )
        .await
        .context("Failed to mark history read")??;
    }
    Ok(())
}

fn raw_message_ids(messages: tl::enums::messages::Messages) -> Vec<i32> {
    use tl::enums::messages::Messages;

    let messages = match messages {
        Messages::Messages(result) => result.messages,
        Messages::Slice(result) => result.messages,
        Messages::ChannelMessages(result) => result.messages,
        Messages::NotModified(_) => Vec::new(),
    };

    messages
        .into_iter()
        .filter_map(|message| match message {
            tl::enums::Message::Empty(_) => None,
            tl::enums::Message::Message(message) => Some(message.id),
            tl::enums::Message::Service(message) => Some(message.id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(id: i32) -> tl::enums::DialogFilter {
        tl::enums::DialogFilter::Filter(tl::types::DialogFilter {
            contacts: false,
            non_contacts: false,
            groups: true,
            broadcasts: false,
            bots: false,
            exclude_muted: false,
            exclude_read: false,
            exclude_archived: false,
            title_noanimate: false,
            id,
            title: tl::enums::TextWithEntities::Entities(tl::types::TextWithEntities {
                text: "Work".to_string(),
                entities: Vec::new(),
            }),
            emoticon: None,
            color: None,
            pinned_peers: Vec::new(),
            include_peers: Vec::new(),
            exclude_peers: Vec::new(),
        })
    }

    fn input_user(id: i64) -> tl::enums::InputPeer {
        tl::enums::InputPeer::User(tl::types::InputPeerUser {
            user_id: id,
            access_hash: 0,
        })
    }

    #[test]
    fn update_filter_peer_toggles_explicit_membership() {
        let mut filter = filter(2);
        assert!(update_filter_peer(
            &mut filter,
            PeerId(10),
            &input_user(10),
            true
        ));
        let tl::enums::DialogFilter::Filter(updated) = &filter else {
            panic!("expected filter");
        };
        assert_eq!(updated.include_peers.len(), 1);
        assert_eq!(
            input_peer_id(&updated.include_peers[0]).as_deref(),
            Some("10")
        );
        assert!(updated.exclude_peers.is_empty());

        assert!(update_filter_peer(
            &mut filter,
            PeerId(10),
            &input_user(10),
            false
        ));
        let tl::enums::DialogFilter::Filter(updated) = &filter else {
            panic!("expected filter");
        };
        assert!(updated.include_peers.is_empty());
        assert_eq!(updated.exclude_peers.len(), 1);

        assert!(update_filter_peer(
            &mut filter,
            PeerId(10),
            &input_user(10),
            true
        ));
        let tl::enums::DialogFilter::Filter(updated) = &filter else {
            panic!("expected filter");
        };
        assert_eq!(updated.include_peers.len(), 1);
        assert!(updated.exclude_peers.is_empty());
    }
}
