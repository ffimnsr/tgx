//! Raw TL adapters for message reactions and available reaction catalogs
//! (TD-404).

use std::time::Duration;

use anyhow::{Context, Result};
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::PeerRef;

use crate::model::{AvailableReaction, MessageReaction, ReactionKind};
use crate::timeout::run_request;

/// Convert TL `MessageReactions` into the normalized model list.
pub fn convert_message_reactions(reactions: &tl::enums::MessageReactions) -> Vec<MessageReaction> {
    let tl::enums::MessageReactions::Reactions(raw) = reactions;
    raw.results
        .iter()
        .filter_map(|entry| {
            let tl::enums::ReactionCount::Count(count) = entry;
            let reaction = convert_reaction(&count.reaction)?;
            Some(MessageReaction {
                reaction,
                count: count.count.max(0) as u32,
                chosen: count.chosen_order.is_some(),
            })
        })
        .collect()
}

fn convert_reaction(reaction: &tl::enums::Reaction) -> Option<ReactionKind> {
    match reaction {
        tl::enums::Reaction::Emoji(emoji) => Some(ReactionKind::Emoji {
            emoticon: emoji.emoticon.clone(),
        }),
        tl::enums::Reaction::CustomEmoji(emoji) => Some(ReactionKind::CustomEmoji {
            document_id: emoji.document_id,
        }),
        tl::enums::Reaction::Empty | tl::enums::Reaction::Paid => None,
    }
}

fn to_tl_reaction(reaction: &ReactionKind) -> tl::enums::Reaction {
    match reaction {
        ReactionKind::Emoji { emoticon } => tl::enums::Reaction::Emoji(tl::types::ReactionEmoji {
            emoticon: emoticon.clone(),
        }),
        ReactionKind::CustomEmoji { document_id } => {
            tl::enums::Reaction::CustomEmoji(tl::types::ReactionCustomEmoji {
                document_id: *document_id,
            })
        }
    }
}

/// Set or clear the account reaction on one message.
pub async fn send_reaction(
    client: &Client,
    peer_ref: PeerRef,
    message_id: i32,
    reaction: Option<&ReactionKind>,
    big: bool,
    timeout: Option<Duration>,
) -> Result<()> {
    let reaction = reaction.map(|reaction| vec![to_tl_reaction(reaction)]);
    run_request(
        timeout,
        "Send reaction timed out",
        client.invoke(&tl::functions::messages::SendReaction {
            big,
            add_to_recent: true,
            peer: peer_ref.into(),
            msg_id: message_id,
            reaction,
        }),
    )
    .await
    .context("Failed to send reaction")??;
    Ok(())
}

/// Load Telegram's available reactions list.
pub async fn get_available_reactions(
    client: &Client,
    timeout: Option<Duration>,
) -> Result<Vec<AvailableReaction>> {
    let response = run_request(
        timeout,
        "Available reactions request timed out",
        client.invoke(&tl::functions::messages::GetAvailableReactions { hash: 0 }),
    )
    .await
    .context("Failed to fetch available reactions")??;
    match response {
        tl::enums::messages::AvailableReactions::Reactions(reactions) => Ok(reactions
            .reactions
            .into_iter()
            .map(|raw| {
                let tl::enums::AvailableReaction::Reaction(item) = raw;
                AvailableReaction {
                    emoji: item.reaction,
                    title: item.title,
                    premium: item.premium,
                    inactive: item.inactive,
                }
            })
            .collect()),
        tl::enums::messages::AvailableReactions::NotModified => Ok(Vec::new()),
    }
}
